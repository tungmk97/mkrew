//! `db.*` handlers (ADR 0123). The short ones answer inline from `handle`; `db.test`,
//! `db.tables`, `db.page`, `db.query` and `db.write` are jobs: `connection` runs them beside
//! its read loop, so a slow query never blocks the client's other requests and `db.cancel`
//! can reach it (the same shape as `fs.search`).

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;

use mkrew_core::run;
use mkrew_protocol::{
    DB_PAGE_ROWS, DbCancelParams, DbCloseParams, DbConnection, DbKind, DbListParams, DbPageParams,
    DbPaneParams, DbPaneSaveParams, DbQueryParams, DbRemoveParams, DbSaveParams, DbSecret, DbTable,
    DbTablesParams, DbTarget, DbTestParams, DbWriteParams, ErrorCode, Outcome, Request, Secret,
};
use mkrew_store::StoreError;
use serde::Serialize;
use ulid::Ulid;

use super::{Daemon, ok, store_outcome};
use crate::db::engine::Engine;
use crate::db::secret::{SecretStore, db_account};
use crate::db::{DbError, DbHub, resolve};

/// A request run beside the read loop; resolves to the reply.
pub(super) type Job = Pin<Box<dyn Future<Output = Outcome> + Send>>;

/// A connection row and its project folder, read from the store before a job is spawned.
struct Prepared {
    connection: DbConnection,
    dir: PathBuf,
}

fn db_outcome<T: Serialize>(result: Result<T, DbError>) -> Outcome {
    match result {
        Ok(value) => ok(&value),
        Err(e) => {
            if matches!(e, DbError::Internal(_)) {
                tracing::warn!("db request failed: {e}");
            }
            Outcome::error(e.code(), e.to_string())
        }
    }
}

/// What a `db.save` may hold; the messages are user copy.
fn validate(c: &DbConnection, keyring_available: bool) -> Result<(), String> {
    if c.name.is_empty() {
        return Err("Name is required.".into());
    }
    let blank = |v: &Option<String>| v.as_deref().is_none_or(|s| s.trim().is_empty());
    if c.kind == DbKind::Sqlite {
        return if blank(&c.path) {
            Err("Path is required.".into())
        } else {
            Ok(())
        };
    }
    if c.secret != DbSecret::EnvUrl && (blank(&c.host) || blank(&c.user)) {
        return Err("Host and user are required.".into());
    }
    match c.secret {
        DbSecret::Keyring if !keyring_available => {
            return Err("The OS keyring is not available on this system.".into());
        }
        DbSecret::EnvPassword | DbSecret::EnvUrl if blank(&c.env_key) => {
            return Err("The variable name is required.".into());
        }
        _ => {}
    }
    let file = c
        .env_file
        .as_deref()
        .map(str::trim)
        .filter(|f| !f.is_empty());
    if let Some(file) = file
        && !run::inside(file)
    {
        return Err("The env file must be a relative path inside the project.".into());
    }
    Ok(())
}

/// Brings the keyring in line with a saved connection; returns whether a password is stored.
/// Only a non-SQLite connection on the keyring stores one.
fn keyring_after_save(
    secrets: &dyn SecretStore,
    saved: &DbConnection,
    password: Option<&Secret>,
) -> Result<bool, DbError> {
    let id = saved.id;
    let account = db_account(id);
    if saved.secret != DbSecret::Keyring || saved.kind == DbKind::Sqlite {
        // A connection that stopped using the keyring leaves no entry behind.
        if let Err(e) = secrets.delete(&account) {
            tracing::warn!(%id, "keyring entry not deleted: {e}");
        }
        return Ok(false);
    }
    if let Some(password) = password.filter(|p| !p.0.is_empty()) {
        secrets.set(&account, password)?;
        return Ok(true);
    }
    Ok(secrets.get(&account)?.is_some())
}

/// The pane's engine. Resolving reads the env file and the keyring synchronously, like
/// `server/run.rs` `prepare`: a few milliseconds, and only when a connection is opened.
async fn engine_of(
    hub: &DbHub,
    target: DbTarget,
    prepared: &Prepared,
) -> Result<Arc<Engine>, DbError> {
    hub.engine(target, || {
        resolve(&prepared.connection, &prepared.dir, hub.secrets(), None)
    })
    .await
}

/// The tables of the pane: the cache, or a fresh read (`refresh`) that replaces it.
async fn tables_of(
    hub: &DbHub,
    target: DbTarget,
    engine: &Arc<Engine>,
    refresh: bool,
) -> Result<Arc<Vec<DbTable>>, DbError> {
    if !refresh && let Some(tables) = hub.cached_tables(target.pane) {
        return Ok(tables);
    }
    let tables = Arc::new(engine.tables().await?);
    hub.set_tables(target.pane, engine, Arc::clone(&tables));
    Ok(tables)
}

impl Daemon {
    /// The job for `request` if it is one of the long `db.*` requests, else the request back.
    // ponytail: the `Err` is the request handed back untouched; boxing it only adds noise.
    #[allow(clippy::result_large_err)]
    pub(super) fn db_job(&self, request: Request) -> Result<Job, Request> {
        match request {
            Request::DbTest(params) => Ok(self.db_test(params)),
            Request::DbTables(params) => Ok(self.db_tables(params)),
            Request::DbPage(params) => Ok(self.db_page(params)),
            Request::DbQuery(params) => Ok(self.db_query(params)),
            Request::DbWrite(params) => Ok(self.db_write(params)),
            other => Err(other),
        }
    }

    /// The connection and its project's folder; `NotFound` when either is gone.
    fn db_prepare(&self, connection: Ulid) -> Result<Prepared, Outcome> {
        let found = {
            let store = self.store();
            store.db_connection(connection).and_then(|c| {
                let project = store.get_project(c.project_id)?;
                Ok::<_, StoreError>((c, project.path))
            })
        };
        match found {
            Ok((connection, path)) => Ok(Prepared {
                connection,
                dir: PathBuf::from(path),
            }),
            Err(e) => Err(store_outcome::<()>(Err(e))),
        }
    }

    fn db_test(&self, params: DbTestParams) -> Job {
        let hub = Arc::clone(&self.db);
        let found = self.store().get_project(params.connection.project_id);
        Box::pin(async move {
            let project = match found {
                Ok(project) => project,
                Err(e) => return store_outcome::<()>(Err(e)),
            };
            db_outcome(
                async {
                    let resolved = resolve(
                        &params.connection,
                        Path::new(&project.path),
                        hub.secrets(),
                        params.password.as_ref(),
                    )?;
                    // Connecting is the test; the engine closes when it drops.
                    Engine::connect(resolved).await?;
                    Ok::<_, DbError>(())
                }
                .await,
            )
        })
    }

    fn db_tables(&self, params: DbTablesParams) -> Job {
        let hub = Arc::clone(&self.db);
        let prepared = self.db_prepare(params.target.connection);
        Box::pin(async move {
            let prepared = match prepared {
                Ok(prepared) => prepared,
                Err(outcome) => return outcome,
            };
            db_outcome(
                async {
                    let engine = engine_of(&hub, params.target, &prepared).await?;
                    let tables = tables_of(&hub, params.target, &engine, true).await?;
                    Ok::<_, DbError>((*tables).clone())
                }
                .await,
            )
        })
    }

    fn db_page(&self, params: DbPageParams) -> Job {
        let hub = Arc::clone(&self.db);
        let prepared = self.db_prepare(params.target.connection);
        Box::pin(async move {
            let prepared = match prepared {
                Ok(prepared) => prepared,
                Err(outcome) => return outcome,
            };
            if params.limit > DB_PAGE_ROWS {
                let message = format!("db.page: limit {} is over {DB_PAGE_ROWS}", params.limit);
                return Outcome::error(ErrorCode::InvalidRequest, message);
            }
            db_outcome(
                async {
                    let engine = engine_of(&hub, params.target, &prepared).await?;
                    let mut tables = tables_of(&hub, params.target, &engine, false).await?;
                    if !tables.iter().any(|t| t.table == params.table) {
                        // Created since the pane read the schema.
                        tables = tables_of(&hub, params.target, &engine, true).await?;
                    }
                    let table = tables
                        .iter()
                        .find(|t| t.table == params.table)
                        .ok_or_else(|| DbError::Query(format!("no table {}", params.table.name)))?;
                    engine.page(table, &params).await
                }
                .await,
            )
        })
    }

    fn db_query(&self, params: DbQueryParams) -> Job {
        let hub = Arc::clone(&self.db);
        let prepared = self.db_prepare(params.target.connection);
        Box::pin(async move {
            let prepared = match prepared {
                Ok(prepared) => prepared,
                Err(outcome) => return outcome,
            };
            db_outcome(
                async {
                    let engine = engine_of(&hub, params.target, &prepared).await?;
                    engine.query(&params.sql).await
                }
                .await,
            )
        })
    }

    fn db_write(&self, params: DbWriteParams) -> Job {
        let hub = Arc::clone(&self.db);
        let prepared = self.db_prepare(params.target.connection);
        Box::pin(async move {
            let prepared = match prepared {
                Ok(prepared) => prepared,
                Err(outcome) => return outcome,
            };
            db_outcome(
                async {
                    let engine = engine_of(&hub, params.target, &prepared).await?;
                    let mut tables = tables_of(&hub, params.target, &engine, false).await?;
                    if params
                        .edits
                        .iter()
                        .any(|e| !tables.iter().any(|t| t.table == e.table))
                    {
                        tables = tables_of(&hub, params.target, &engine, true).await?;
                    }
                    engine.write(&tables, &params.edits).await
                }
                .await,
            )
        })
    }

    /// The connections of one project, or of every project; `has_password` is filled from the
    /// keyring (it can be slow, so off the async threads).
    pub(super) async fn db_list(&self, params: DbListParams) -> Outcome {
        let listed = self.store().db_connections(params.project_id);
        let mut connections = match listed {
            Ok(connections) => connections,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        let hub = Arc::clone(&self.db);
        let filled = tokio::task::spawn_blocking(move || {
            for c in &mut connections {
                c.has_password = c.secret == DbSecret::Keyring
                    && match hub.secrets().get(&db_account(c.id)) {
                        Ok(password) => password.is_some(),
                        Err(e) => {
                            tracing::warn!(id = %c.id, "keyring read failed: {e}");
                            false
                        }
                    };
            }
            connections
        })
        .await;
        match filled {
            Ok(connections) => ok(&connections),
            Err(e) => Outcome::error(ErrorCode::Internal, format!("db.list failed: {e}")),
        }
    }

    pub(super) async fn db_save(&self, params: DbSaveParams) -> Outcome {
        let DbSaveParams {
            mut connection,
            password,
        } = params;
        connection.name = connection.name.trim().to_owned();
        connection.has_password = false;
        if let Err(message) = validate(&connection, self.db.secrets().available()) {
            return Outcome::error(ErrorCode::InvalidRequest, message);
        }
        // The row first: a duplicate name must not overwrite another connection's password.
        let saved = self.store().save_db_connection(&connection);
        let mut saved = match saved {
            Ok(saved) => saved,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        let hub = Arc::clone(&self.db);
        let stored_for = saved.clone();
        let stored = tokio::task::spawn_blocking(move || {
            keyring_after_save(hub.secrets(), &stored_for, password.as_ref())
        })
        .await;
        // Panes on this connection reconnect with the new settings and the stored password.
        self.db.close_connection(saved.id);
        match stored {
            Ok(Ok(has_password)) => {
                saved.has_password = has_password;
                ok(&saved)
            }
            Ok(Err(e)) => Outcome::error(
                e.code(),
                format!("The connection was saved, but its password was not: {e}"),
            ),
            Err(e) => Outcome::error(ErrorCode::Internal, format!("db.save failed: {e}")),
        }
    }

    pub(super) async fn db_remove(&self, params: DbRemoveParams) -> Outcome {
        let removed = self.store().remove_db_connection(params.id);
        if let Err(e) = removed {
            return store_outcome::<()>(Err(e));
        }
        self.db.close_connection(params.id);
        let hub = Arc::clone(&self.db);
        let id = params.id;
        match tokio::task::spawn_blocking(move || hub.secrets().delete(&db_account(id))).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => tracing::warn!(%id, "keyring entry not deleted: {e}"),
            Err(e) => tracing::warn!(%id, "keyring cleanup failed: {e}"),
        }
        ok(&())
    }

    pub(super) fn db_cancel(&self, params: DbCancelParams) -> Outcome {
        self.db.cancel(params.pane);
        ok(&())
    }

    /// A pane's saved state; the default when it has none.
    pub(super) fn db_pane(&self, params: DbPaneParams) -> Outcome {
        store_outcome(
            self.store()
                .db_pane(params.pane)
                .map(Option::unwrap_or_default),
        )
    }

    pub(super) fn db_pane_save(&self, params: DbPaneSaveParams) -> Outcome {
        store_outcome(self.store().save_db_pane(params.target, &params.state))
    }

    pub(super) fn db_close(&self, params: DbCloseParams) -> Outcome {
        self.db.close(params.pane);
        if params.forget {
            let removed = self.store().remove_db_pane(params.pane);
            if let Err(e) = removed {
                return store_outcome::<()>(Err(e));
            }
        }
        ok(&())
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{DbConnection, DbKind, DbSecret, DbSsl, Secret};
    use ulid::Ulid;

    use super::{keyring_after_save, validate};

    fn connection() -> DbConnection {
        DbConnection {
            id: Ulid::new(),
            project_id: Ulid::new(),
            name: "shop".into(),
            kind: DbKind::Postgres,
            path: None,
            host: Some("db.local".into()),
            port: None,
            database: Some("shop".into()),
            user: Some("app".into()),
            ssl: DbSsl::Prefer,
            read_only: false,
            secret: DbSecret::None,
            env_file: None,
            env_key: None,
            has_password: false,
        }
    }

    #[test]
    fn a_connection_needs_a_name_and_the_fields_of_its_kind() {
        assert_eq!(validate(&connection(), true), Ok(()));

        let mut c = connection();
        c.name.clear();
        assert_eq!(validate(&c, true), Err("Name is required.".into()));

        let mut c = connection();
        c.host = Some("  ".into());
        assert_eq!(
            validate(&c, true),
            Err("Host and user are required.".into())
        );
        c.secret = DbSecret::EnvUrl;
        c.env_key = Some("DATABASE_URL".into());
        assert_eq!(validate(&c, true), Ok(()), "a URL holds host and user");

        let mut c = connection();
        c.kind = DbKind::Sqlite;
        c.path = None;
        assert_eq!(validate(&c, true), Err("Path is required.".into()));
        c.path = Some("app.db".into());
        c.secret = DbSecret::Keyring;
        assert_eq!(validate(&c, false), Ok(()), "SQLite ignores the secret");
    }

    #[test]
    fn secret_sources_are_checked() {
        let mut c = connection();
        c.secret = DbSecret::Keyring;
        assert!(validate(&c, false).unwrap_err().contains("keyring"));
        assert_eq!(validate(&c, true), Ok(()));

        c.secret = DbSecret::EnvPassword;
        assert_eq!(
            validate(&c, true),
            Err("The variable name is required.".into())
        );
        c.env_key = Some("PGPASSWORD".into());
        assert_eq!(validate(&c, true), Ok(()));

        // The env file stays inside the project folder.
        for bad in ["../x.env", "/etc/x.env", "/x.env", "a/../../x.env"] {
            c.env_file = Some(bad.into());
            assert!(
                validate(&c, true).unwrap_err().contains("env file"),
                "{bad}"
            );
        }
        // A drive path is absolute on Windows only; on Unix it is one odd file name.
        #[cfg(windows)]
        {
            c.env_file = Some("C:\\x.env".into());
            assert!(validate(&c, true).unwrap_err().contains("env file"));
        }
        for good in ["", ".env", "config/.env"] {
            c.env_file = Some(good.into());
            assert_eq!(validate(&c, true), Ok(()), "{good:?}");
        }
    }

    #[test]
    fn a_sqlite_connection_never_stores_a_password() {
        use crate::db::secret::{MemoryStore, SecretStore, db_account};
        let store = MemoryStore::default();
        let password = Secret("hunter2".into());
        let mut c = connection();
        c.secret = DbSecret::Keyring;

        c.kind = DbKind::Sqlite;
        assert!(!keyring_after_save(&store, &c, Some(&password)).unwrap());
        assert!(store.get(&db_account(c.id)).unwrap().is_none());

        c.kind = DbKind::Postgres;
        assert!(keyring_after_save(&store, &c, Some(&password)).unwrap());
        assert!(store.get(&db_account(c.id)).unwrap().is_some());
    }
}
