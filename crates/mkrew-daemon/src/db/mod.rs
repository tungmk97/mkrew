//! The Database pane's backend (ADR 0123): connection resolution, secrets and the engines.

pub mod engine;
mod hub;
pub mod postgres;
pub mod secret;
pub mod sqlite;

use std::path::{Path, PathBuf};
use std::str::FromStr;

use mkrew_core::db::{BuildError, redact_url};
use mkrew_core::run;
use mkrew_protocol::{DbConnection, DbKind, DbSecret, DbSsl, ErrorCode, Secret};
use tokio_postgres::Config;
use tokio_postgres::config::SslMode;

pub use hub::DbHub;
use secret::{SecretStore, db_account};

/// Why a database request failed. The message is user copy: it never holds a secret.
#[derive(Debug, thiserror::Error)]
pub enum DbError {
    /// A secret or an environment variable is missing.
    #[error("{0}")]
    Missing(String),
    #[error("{0}")]
    FileNotFound(String),
    #[error("{0}")]
    Connect(String),
    #[error("{0}")]
    Query(String),
    #[error("timed out")]
    Timeout,
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Build(#[from] BuildError),
    #[error("{0}")]
    Internal(String),
}

impl DbError {
    /// The wire code of this error (contract decision 7).
    pub fn code(&self) -> ErrorCode {
        match self {
            DbError::Missing(_) => ErrorCode::NotFound,
            DbError::FileNotFound(_) | DbError::Query(_) | DbError::Build(_) => {
                ErrorCode::InvalidRequest
            }
            DbError::Connect(_) | DbError::Cancelled => ErrorCode::InvalidState,
            DbError::Timeout => ErrorCode::Timeout,
            DbError::Internal(_) => ErrorCode::Internal,
        }
    }
}

/// What a connection needs once secrets and env are resolved. `Debug` is safe:
/// `tokio_postgres::Config` prints a password as `_`.
#[derive(Debug, Clone)]
// ponytail: one short-lived value per request; boxing `Config` would only add noise.
#[allow(clippy::large_enum_variant)]
pub enum Resolved {
    Sqlite {
        path: PathBuf,
        read_only: bool,
    },
    Postgres {
        config: Config,
        ssl: DbSsl,
        read_only: bool,
    },
}

/// `ssl` of a connection parsed from a URL.
pub(crate) fn ssl_of(mode: SslMode) -> DbSsl {
    match mode {
        SslMode::Disable => DbSsl::Disable,
        SslMode::Require => DbSsl::Require,
        _ => DbSsl::Prefer,
    }
}

/// Resolves `connection` to what an engine connects with. `typed` is a password typed in the
/// dialog (`db.test` before saving): it wins over the keyring and the env file.
/// Reads the env file synchronously, like `server/run.rs` `prepare` does.
pub fn resolve(
    connection: &DbConnection,
    project_dir: &Path,
    secrets: &dyn SecretStore,
    typed: Option<&Secret>,
) -> Result<Resolved, DbError> {
    match connection.kind {
        DbKind::Sqlite => resolve_sqlite(connection, project_dir),
        DbKind::Postgres => resolve_postgres(connection, project_dir, secrets, typed),
    }
}

fn resolve_sqlite(connection: &DbConnection, project_dir: &Path) -> Result<Resolved, DbError> {
    let given = connection
        .path
        .as_deref()
        .map(str::trim)
        .unwrap_or_default();
    // `join` keeps an absolute `given` as it is.
    let path = project_dir.join(given);
    if !path.is_file() {
        return Err(DbError::FileNotFound(format!(
            "File not found: {}",
            path.display()
        )));
    }
    Ok(Resolved::Sqlite {
        path,
        read_only: connection.read_only,
    })
}

fn resolve_postgres(
    connection: &DbConnection,
    project_dir: &Path,
    secrets: &dyn SecretStore,
    typed: Option<&Secret>,
) -> Result<Resolved, DbError> {
    let (config, ssl) = if connection.secret == DbSecret::EnvUrl {
        let key = env_key(connection)?;
        let url = env_value(connection, project_dir, key)?;
        // The parse error text is dropped: only the redacted URL is shown.
        let config = Config::from_str(&url).map_err(|_| {
            DbError::Connect(format!(
                "{key} is not a valid PostgreSQL URL: {}",
                redact_url(&url)
            ))
        })?;
        let ssl = ssl_of(config.get_ssl_mode());
        (config, ssl)
    } else {
        let mut config = Config::new();
        if let Some(host) = non_empty(&connection.host) {
            config.host(host);
        }
        config.port(connection.port.unwrap_or(5432));
        if let Some(database) = non_empty(&connection.database) {
            config.dbname(database);
        }
        if let Some(user) = non_empty(&connection.user) {
            config.user(user);
        }
        let password = match typed.filter(|p| !p.0.is_empty()) {
            Some(typed) => Some(typed.0.clone()),
            None => match connection.secret {
                DbSecret::Keyring => {
                    let stored = secrets.get(&db_account(connection.id))?;
                    Some(stored.map(|s| s.0).ok_or_else(|| {
                        DbError::Missing(format!(
                            "The password of {} is not in the OS keyring.",
                            connection.name
                        ))
                    })?)
                }
                DbSecret::EnvPassword => {
                    let key = env_key(connection)?;
                    Some(env_value(connection, project_dir, key)?)
                }
                DbSecret::None | DbSecret::EnvUrl => None,
            },
        };
        if let Some(password) = password {
            config.password(password);
        }
        (config, connection.ssl)
    };
    if config.get_hosts().is_empty() {
        return Err(DbError::Connect("The connection has no host.".into()));
    }
    if config.get_user().is_none() {
        return Err(DbError::Connect("The connection has no user name.".into()));
    }
    Ok(Resolved::Postgres {
        config,
        ssl,
        read_only: connection.read_only,
    })
}

fn non_empty(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

fn env_key(connection: &DbConnection) -> Result<&str, DbError> {
    non_empty(&connection.env_key)
        .ok_or_else(|| DbError::Missing("The connection names no environment variable.".into()))
}

/// `key` from the connection's env file (relative to the project folder, ADR 0049; the last
/// definition wins) or, with no env file, from the daemon's environment.
fn env_value(connection: &DbConnection, project_dir: &Path, key: &str) -> Result<String, DbError> {
    let value = match non_empty(&connection.env_file) {
        Some(file) => {
            if !run::inside(file) {
                return Err(DbError::FileNotFound(
                    "The env file must be a relative path inside the project.".into(),
                ));
            }
            let path = project_dir.join(file);
            let text = std::fs::read_to_string(&path)
                .map_err(|e| DbError::Missing(format!("Cannot read {}: {e}", path.display())))?;
            let vars = run::parse_env(&text)
                .map_err(|e| DbError::Missing(format!("{}: {e}", path.display())))?;
            vars.into_iter()
                .rev()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v)
        }
        None => std::env::var(key).ok(),
    };
    value
        .filter(|v| !v.is_empty())
        .ok_or_else(|| DbError::Missing(format!("{key} is not set.")))
}

#[cfg(test)]
mod resolve_tests {
    use std::path::Path;

    use mkrew_core::db::BuildError;
    use mkrew_protocol::{DbConnection, DbKind, DbSecret, DbSsl, ErrorCode, Secret};
    use ulid::Ulid;

    use super::secret::{MemoryStore, SecretStore, db_account};
    use super::{DbError, Resolved, resolve};

    fn postgres(secret: DbSecret) -> DbConnection {
        DbConnection {
            id: Ulid::new(),
            project_id: Ulid::new(),
            name: "shop".into(),
            kind: DbKind::Postgres,
            path: None,
            host: Some("db.local".into()),
            port: Some(6543),
            database: Some("shop".into()),
            user: Some("app".into()),
            ssl: DbSsl::Require,
            read_only: true,
            secret,
            env_file: None,
            env_key: None,
            has_password: false,
        }
    }

    fn sqlite(path: &str) -> DbConnection {
        DbConnection {
            kind: DbKind::Sqlite,
            path: Some(path.into()),
            host: None,
            port: None,
            database: None,
            user: None,
            ssl: DbSsl::Prefer,
            ..postgres(DbSecret::None)
        }
    }

    fn pg(resolved: Resolved) -> (tokio_postgres::Config, DbSsl, bool) {
        match resolved {
            Resolved::Postgres {
                config,
                ssl,
                read_only,
            } => (config, ssl, read_only),
            other => panic!("not PostgreSQL: {other:?}"),
        }
    }

    #[test]
    fn sqlite_paths_resolve_against_the_project_folder_and_must_exist() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("app.db"), b"").unwrap();
        let secrets = MemoryStore::default();

        let mut relative = sqlite("app.db");
        relative.read_only = true;
        match resolve(&relative, dir.path(), &secrets, None).unwrap() {
            Resolved::Sqlite { path, read_only } => {
                assert_eq!(path, dir.path().join("app.db"));
                assert!(read_only);
            }
            other => panic!("{other:?}"),
        }

        // An absolute path ignores the project folder.
        let absolute = dir.path().join("app.db");
        let c = sqlite(absolute.to_str().unwrap());
        let elsewhere = Path::new("no-such-folder");
        assert!(matches!(
            resolve(&c, elsewhere, &secrets, None),
            Ok(Resolved::Sqlite { .. })
        ));

        let error = resolve(&sqlite("gone.db"), dir.path(), &secrets, None).unwrap_err();
        assert!(matches!(error, DbError::FileNotFound(_)));
        assert_eq!(
            error.to_string(),
            format!("File not found: {}", dir.path().join("gone.db").display())
        );
        assert_eq!(error.code(), ErrorCode::InvalidRequest);
    }

    #[test]
    fn a_keyring_password_is_read_and_a_typed_one_wins() {
        let dir = tempfile::tempdir().unwrap();
        let c = postgres(DbSecret::Keyring);
        let secrets = MemoryStore::default();

        let error = resolve(&c, dir.path(), &secrets, None).unwrap_err();
        assert!(matches!(error, DbError::Missing(_)));
        assert_eq!(error.code(), ErrorCode::NotFound);

        secrets
            .set(&db_account(c.id), &Secret("stored".into()))
            .unwrap();
        let (config, ssl, read_only) = pg(resolve(&c, dir.path(), &secrets, None).unwrap());
        assert_eq!(config.get_password(), Some(&b"stored"[..]));
        assert_eq!(config.get_user(), Some("app"));
        assert_eq!(config.get_dbname(), Some("shop"));
        assert_eq!(config.get_ports(), &[6543u16][..]);
        assert_eq!(
            config.get_hosts(),
            [tokio_postgres::config::Host::Tcp("db.local".into())]
        );
        assert_eq!((ssl, read_only), (DbSsl::Require, true));

        // `db.test` sends what the user typed before saving: it beats the stored one.
        let typed = Secret("typed".into());
        let (config, ..) = pg(resolve(&c, dir.path(), &secrets, Some(&typed)).unwrap());
        assert_eq!(config.get_password(), Some(&b"typed"[..]));
    }

    #[test]
    fn env_password_reads_the_env_file_relative_to_the_project() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("config")).unwrap();
        std::fs::write(
            dir.path().join("config/.env"),
            "# database\nexport PGPASSWORD=\"from file\"\nOTHER=1\n",
        )
        .unwrap();
        let mut c = postgres(DbSecret::EnvPassword);
        c.env_file = Some("config/.env".into());
        c.env_key = Some("PGPASSWORD".into());
        let secrets = MemoryStore::default();

        let (config, ..) = pg(resolve(&c, dir.path(), &secrets, None).unwrap());
        assert_eq!(config.get_password(), Some(&b"from file"[..]));

        c.env_key = Some("NOT_IN_THE_FILE".into());
        let error = resolve(&c, dir.path(), &secrets, None).unwrap_err();
        assert!(
            matches!(&error, DbError::Missing(m) if m.contains("NOT_IN_THE_FILE")),
            "{error}"
        );
        assert_eq!(error.code(), ErrorCode::NotFound);
    }

    #[test]
    fn an_empty_env_file_reads_the_daemon_environment() {
        // `cargo test` always sets CARGO_PKG_NAME; the process environment cannot be changed
        // here (`unsafe_code = "deny"`).
        let dir = tempfile::tempdir().unwrap();
        let mut c = postgres(DbSecret::EnvPassword);
        c.env_file = Some(String::new());
        c.env_key = Some("CARGO_PKG_NAME".into());
        let secrets = MemoryStore::default();
        let (config, ..) = pg(resolve(&c, dir.path(), &secrets, None).unwrap());
        assert_eq!(config.get_password(), Some(&b"mkrew-daemon"[..]));

        c.env_key = Some("MKREW_DB_TEST_UNSET_VARIABLE".into());
        assert!(matches!(
            resolve(&c, dir.path(), &secrets, None),
            Err(DbError::Missing(_))
        ));
    }

    #[test]
    fn a_missing_or_broken_env_file_is_missing() {
        let dir = tempfile::tempdir().unwrap();
        let mut c = postgres(DbSecret::EnvPassword);
        c.env_key = Some("PGPASSWORD".into());
        let secrets = MemoryStore::default();

        c.env_file = Some("absent.env".into());
        assert!(matches!(
            resolve(&c, dir.path(), &secrets, None),
            Err(DbError::Missing(_))
        ));

        std::fs::write(dir.path().join("bad.env"), "just words\n").unwrap();
        c.env_file = Some("bad.env".into());
        assert!(matches!(
            resolve(&c, dir.path(), &secrets, None),
            Err(DbError::Missing(_))
        ));
    }

    #[test]
    fn an_env_file_outside_the_project_is_refused_unread() {
        let dir = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        std::fs::write(elsewhere.path().join("x.env"), "PGPASSWORD=leaked\n").unwrap();
        let mut c = postgres(DbSecret::EnvPassword);
        c.env_key = Some("PGPASSWORD".into());
        let secrets = MemoryStore::default();

        let absolute = elsewhere.path().join("x.env");
        for file in [absolute.to_str().unwrap(), "../x.env", "a/../../x.env"] {
            c.env_file = Some(file.into());
            let error = resolve(&c, dir.path(), &secrets, None).unwrap_err();
            assert!(matches!(error, DbError::FileNotFound(_)), "{file}: {error}");
            assert_eq!(
                error.to_string(),
                "The env file must be a relative path inside the project."
            );
            assert_eq!(error.code(), ErrorCode::InvalidRequest);
        }
    }

    #[test]
    fn env_url_replaces_the_connection_fields() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join(".env"),
            "DATABASE_URL=postgres://owner:s3cret@db.example:6000/orders?sslmode=disable\n",
        )
        .unwrap();
        let mut c = postgres(DbSecret::EnvUrl);
        c.env_file = Some(".env".into());
        c.env_key = Some("DATABASE_URL".into());
        c.host = Some("ignored".into());

        let (config, ssl, read_only) =
            pg(resolve(&c, dir.path(), &MemoryStore::default(), None).unwrap());
        assert_eq!(
            config.get_hosts(),
            [tokio_postgres::config::Host::Tcp("db.example".into())]
        );
        assert_eq!(config.get_ports(), &[6000u16][..]);
        assert_eq!(config.get_dbname(), Some("orders"));
        assert_eq!(config.get_user(), Some("owner"));
        assert_eq!(config.get_password(), Some(&b"s3cret"[..]));
        // SSL comes from the URL; read-only stays the connection's own flag.
        assert_eq!((ssl, read_only), (DbSsl::Disable, true));
    }

    #[test]
    fn secrets_stay_out_of_debug_output_and_error_text() {
        let dir = tempfile::tempdir().unwrap();
        let c = postgres(DbSecret::Keyring);
        let secrets = MemoryStore::default();
        secrets
            .set(&db_account(c.id), &Secret("hunter2".into()))
            .unwrap();
        let shown = format!("{:?}", resolve(&c, dir.path(), &secrets, None).unwrap());
        assert!(!shown.contains("hunter2"), "{shown}");
        assert!(shown.contains("db.local"), "{shown}");

        std::fs::write(
            dir.path().join(".env"),
            "DATABASE_URL=postgres://app:s3cret@db.local:notaport/shop\n",
        )
        .unwrap();
        let mut c = postgres(DbSecret::EnvUrl);
        c.env_file = Some(".env".into());
        c.env_key = Some("DATABASE_URL".into());
        let error = resolve(&c, dir.path(), &secrets, None).unwrap_err();
        let text = error.to_string();
        assert!(matches!(error, DbError::Connect(_)));
        assert!(!text.contains("s3cret"), "{text}");
        assert!(text.contains("***"), "{text}");
    }

    #[test]
    fn every_error_maps_to_its_code() {
        for (error, code) in [
            (DbError::Missing("x".into()), ErrorCode::NotFound),
            (DbError::FileNotFound("x".into()), ErrorCode::InvalidRequest),
            (DbError::Connect("x".into()), ErrorCode::InvalidState),
            (DbError::Query("x".into()), ErrorCode::InvalidRequest),
            (DbError::Timeout, ErrorCode::Timeout),
            (DbError::Cancelled, ErrorCode::InvalidState),
            (
                DbError::Build(BuildError::NotEditable),
                ErrorCode::InvalidRequest,
            ),
            (DbError::Internal("x".into()), ErrorCode::Internal),
        ] {
            assert_eq!(error.code(), code, "{error}");
        }
        assert_eq!(DbError::Cancelled.to_string(), "cancelled");
    }
}

#[cfg(test)]
mod tests;
