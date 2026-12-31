//! The model of the connection dialog (ADR 0123): which fields each kind and password source
//! shows, what a filled form turns into (`db.save`, `db.test`), and what a saved connection
//! fills back. Pure and tested headlessly; `shell/db_connect.rs` draws it.

use std::fmt;
use std::path::Path;

use mkrew_protocol::{DbConnection, DbKind, DbSecret, DbSsl, Secret};
use ulid::Ulid;

use crate::client::{CLOSED_BEFORE_REPLY, answer_lost};
use crate::text_box::Input;

/// What a password field draws in place of each char.
pub const MASK: char = '•';

/// A text field of the dialog; its place in [`ConnectDialog::fields`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Path,
    Host,
    Port,
    Database,
    User,
    Password,
    EnvFile,
    EnvKey,
}

impl Field {
    fn at(self) -> usize {
        self as usize
    }

    /// The caption over the field.
    pub fn label(self, secret: DbSecret) -> &'static str {
        match self {
            Field::Name => "Name",
            Field::Path => "Database file",
            Field::Host => "Host",
            Field::Port => "Port",
            Field::Database => "Database",
            Field::User => "User",
            Field::Password => "Password",
            Field::EnvFile => "Env file",
            Field::EnvKey if secret == DbSecret::EnvUrl => "Variable holding the URL",
            Field::EnvKey => "Variable holding the password",
        }
    }

    /// The hint inside the empty field.
    pub fn placeholder(self, secret: DbSecret) -> &'static str {
        match self {
            Field::Name => "Name of the connection",
            Field::Path => "Path of the database file",
            Field::Host => "localhost",
            Field::Port => "5432",
            Field::Database => "Database name",
            Field::User => "User name",
            Field::Password => "",
            Field::EnvFile => ".env",
            Field::EnvKey if secret == DbSecret::EnvUrl => "DATABASE_URL",
            Field::EnvKey => "PGPASSWORD",
        }
    }
}

/// The open connection dialog: new, or editing a saved connection.
#[derive(Clone, PartialEq)]
pub struct ConnectDialog {
    /// The connection being edited; `None` for a new one.
    pub editing: Option<Ulid>,
    pub project_id: Ulid,
    pub kind: DbKind,
    pub ssl: DbSsl,
    pub secret: DbSecret,
    pub read_only: bool,
    /// The text fields, indexed by [`Field`].
    pub fields: [Input; 9],
    pub focus: Field,
    /// A `db.test`, `db.save` or `db.remove` is in flight.
    pub busy: bool,
    pub error: Option<String>,
    /// The result of the last `db.test`.
    pub tested: Option<Result<(), String>>,
    /// The OS keyring can hold passwords (Windows and macOS).
    pub keyring: bool,
}

/// Prints every field but hides the typed password: an `Input`'s `Debug` shows its text and its
/// undo snapshots.
impl fmt::Debug for ConnectDialog {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let fields: Vec<&dyn fmt::Debug> = (self.fields.iter().enumerate())
            .map(|(at, input)| {
                if at == Field::Password.at() {
                    &"***" as &dyn fmt::Debug
                } else {
                    input
                }
            })
            .collect();
        f.debug_struct("ConnectDialog")
            .field("editing", &self.editing)
            .field("project_id", &self.project_id)
            .field("kind", &self.kind)
            .field("ssl", &self.ssl)
            .field("secret", &self.secret)
            .field("read_only", &self.read_only)
            .field("fields", &fields)
            .field("focus", &self.focus)
            .field("busy", &self.busy)
            .field("error", &self.error)
            .field("tested", &self.tested)
            .field("keyring", &self.keyring)
            .finish()
    }
}

impl ConnectDialog {
    /// An empty form for a SQLite file; PostgreSQL keeps its password in the keyring when there is one.
    pub fn new(project_id: Ulid, keyring: bool) -> ConnectDialog {
        ConnectDialog {
            editing: None,
            project_id,
            kind: DbKind::Sqlite,
            ssl: DbSsl::default(),
            secret: if keyring {
                DbSecret::Keyring
            } else {
                DbSecret::None
            },
            read_only: false,
            fields: std::array::from_fn(|_| Input::default()),
            focus: Field::Name,
            busy: false,
            error: None,
            tested: None,
            keyring,
        }
    }

    /// The form of a saved connection. The password field stays empty: a saved one is never read back.
    pub fn edit(connection: &DbConnection, keyring: bool) -> ConnectDialog {
        let mut dialog = ConnectDialog::new(connection.project_id, keyring);
        dialog.editing = Some(connection.id);
        dialog.kind = connection.kind;
        dialog.ssl = connection.ssl;
        dialog.secret = connection.secret;
        dialog.read_only = connection.read_only;
        let text = |value: &Option<String>| value.clone().unwrap_or_default();
        dialog.fill(Field::Name, &connection.name);
        dialog.fill(Field::Path, &text(&connection.path));
        dialog.fill(Field::Host, &text(&connection.host));
        dialog.fill(
            Field::Port,
            &connection
                .port
                .map(|port| port.to_string())
                .unwrap_or_default(),
        );
        dialog.fill(Field::Database, &text(&connection.database));
        dialog.fill(Field::User, &text(&connection.user));
        dialog.fill(Field::EnvFile, &text(&connection.env_file));
        dialog.fill(Field::EnvKey, &text(&connection.env_key));
        dialog
    }

    fn fill(&mut self, field: Field, text: &str) {
        self.fields[field.at()] = Input::from(text);
    }

    pub fn input(&self, field: Field) -> &Input {
        &self.fields[field.at()]
    }

    pub fn input_mut(&mut self, field: Field) -> &mut Input {
        &mut self.fields[field.at()]
    }

    /// The fields drawn for the current kind and password source, in Tab order.
    pub fn visible(&self) -> Vec<Field> {
        let mut fields = vec![Field::Name];
        match self.kind {
            DbKind::Sqlite => fields.push(Field::Path),
            DbKind::Postgres => {
                if self.secret != DbSecret::EnvUrl {
                    fields.extend([Field::Host, Field::Port, Field::Database, Field::User]);
                }
                match self.secret {
                    DbSecret::Keyring if self.keyring => fields.push(Field::Password),
                    DbSecret::EnvPassword | DbSecret::EnvUrl => {
                        fields.extend([Field::EnvFile, Field::EnvKey]);
                    }
                    DbSecret::Keyring | DbSecret::None => {}
                }
            }
        }
        fields
    }

    /// Whether the SSL choice is drawn: a URL carries its own sslmode.
    pub fn shows_ssl(&self) -> bool {
        self.kind == DbKind::Postgres && self.secret != DbSecret::EnvUrl
    }

    /// The password sources on offer, in the order the choice lists them.
    pub fn secrets(&self) -> Vec<DbSecret> {
        let mut secrets = Vec::with_capacity(4);
        if self.keyring {
            secrets.push(DbSecret::Keyring);
        }
        secrets.extend([DbSecret::EnvPassword, DbSecret::EnvUrl, DbSecret::None]);
        secrets
    }

    /// The caption of a password source.
    pub fn secret_label(secret: DbSecret) -> &'static str {
        match secret {
            DbSecret::Keyring => "Password",
            DbSecret::EnvPassword => "From env var",
            DbSecret::EnvUrl => "Full URL from env var",
            DbSecret::None => "None",
        }
    }

    pub fn set_kind(&mut self, kind: DbKind) {
        self.kind = kind;
        self.keep_focus_visible();
    }

    pub fn set_secret(&mut self, secret: DbSecret) {
        self.secret = secret;
        self.keep_focus_visible();
    }

    /// A choice may hide the field that had the keyboard: it goes to the name.
    fn keep_focus_visible(&mut self) {
        if !self.visible().contains(&self.focus) {
            self.focus = Field::Name;
        }
    }

    /// Types `text` (one line) into the focused field. `true` when it changed.
    pub fn insert(&mut self, text: &str) -> bool {
        let line: String = text.chars().filter(|c| *c != '\r' && *c != '\n').collect();
        let focus = self.focus;
        self.input_mut(focus).insert(&line)
    }

    /// A press on `field` at byte `at` of what the field draws (the dots, for a password).
    pub fn click(&mut self, field: Field, at: usize, extend: bool, clicks: usize) {
        self.focus = field;
        if field != Field::Password {
            self.input_mut(field).click(at, extend, clicks);
        } else if clicks >= 2 {
            // A word of dots is the whole secret: a double click selects all of it.
            self.input_mut(field).select_all();
        } else {
            let at = unmask_at(self.input(field).as_str(), at);
            self.input_mut(field).click(at, extend, clicks);
        }
    }

    /// The file picker chose `path`.
    pub fn set_path(&mut self, path: &str) {
        self.fill(Field::Path, path);
        self.focus = Field::Path;
    }

    /// Tab (`forward`) or Shift+Tab inside the fields.
    pub fn step(&mut self, forward: bool) {
        let visible = self.visible();
        let Some(at) = visible.iter().position(|field| *field == self.focus) else {
            self.focus = Field::Name;
            return;
        };
        let to = if forward {
            (at + 1) % visible.len()
        } else {
            (at + visible.len() - 1) % visible.len()
        };
        self.focus = visible[to];
    }

    /// Tab (`forward`) or Shift+Tab has no field left: the keyboard goes to the buttons.
    pub fn at_edge(&self, forward: bool) -> bool {
        let visible = self.visible();
        if forward {
            visible.last() == Some(&self.focus)
        } else {
            visible.first() == Some(&self.focus)
        }
    }

    /// The keyboard came back from the buttons: Tab lands on the first field, Shift+Tab on the last.
    pub fn enter(&mut self, forward: bool) {
        let visible = self.visible();
        let to = if forward {
            visible.first()
        } else {
            visible.last()
        };
        self.focus = to.copied().unwrap_or(Field::Name);
    }

    /// A request starts: `false` while one is in flight. The error and the test result of
    /// the last one are forgotten.
    pub fn begin(&mut self) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        self.error = None;
        self.tested = None;
        true
    }

    /// The connection was lost: the fields (a typed password too, in memory only) stay; a
    /// request on its way will not report back.
    pub fn disconnected(&mut self) {
        if self.busy {
            self.failed(CLOSED_BEFORE_REPLY.into());
        }
    }

    /// `db.test` answered.
    pub fn finish_test(&mut self, result: Result<(), String>) {
        self.busy = false;
        self.tested = Some(result);
    }

    /// `db.save` or `db.remove` was refused or its answer lost; the dialog stays open.
    pub fn failed(&mut self, error: String) {
        self.busy = false;
        self.error = Some(if answer_lost(&error) {
            "Mkrew lost its daemon before an answer. The connection may already be saved; check \
             the list before saving again."
                .into()
        } else {
            error
        });
    }

    /// The connection and the password to send. The password goes only when one was typed
    /// (never trimmed); an empty field keeps the saved one. Messages are user copy.
    pub fn build(&self) -> Result<(DbConnection, Option<Secret>), String> {
        let text = |field: Field| self.input(field).trim();
        let some = |field: Field| {
            let text = text(field);
            (!text.is_empty()).then(|| text.to_owned())
        };
        let name = text(Field::Name);
        if name.is_empty() {
            return Err("Enter a name for the connection.".into());
        }
        let mut connection = DbConnection {
            // `Ulid::default()` is the nil id, so `unwrap_or_default` would be wrong here.
            id: match self.editing {
                Some(id) => id,
                None => Ulid::new(),
            },
            project_id: self.project_id,
            name: name.to_owned(),
            kind: self.kind,
            path: None,
            host: None,
            port: None,
            database: None,
            user: None,
            ssl: DbSsl::default(),
            read_only: self.read_only,
            secret: DbSecret::None,
            env_file: None,
            env_key: None,
            has_password: false,
        };
        let mut password = None;
        match self.kind {
            DbKind::Sqlite => {
                connection.path = Some(some(Field::Path).ok_or("Choose the database file.")?);
            }
            DbKind::Postgres => {
                connection.ssl = self.ssl;
                connection.secret = self.secret;
                if self.secret != DbSecret::EnvUrl {
                    connection.host = Some(some(Field::Host).ok_or("Enter the host.")?);
                    connection.database =
                        Some(some(Field::Database).ok_or("Enter the database name.")?);
                    connection.user = Some(some(Field::User).ok_or("Enter the user name.")?);
                    connection.port = match text(Field::Port) {
                        "" => None,
                        port => Some(
                            port.parse::<u16>()
                                .ok()
                                .filter(|port| *port != 0)
                                .ok_or("The port must be a number from 1 to 65535.")?,
                        ),
                    };
                }
                match self.secret {
                    DbSecret::EnvPassword | DbSecret::EnvUrl => {
                        connection.env_key =
                            Some(some(Field::EnvKey).ok_or("Enter the name of the env var.")?);
                        connection.env_file = some(Field::EnvFile);
                    }
                    DbSecret::Keyring => {
                        let typed = self.input(Field::Password);
                        if self.keyring && !typed.is_empty() {
                            password = Some(Secret(typed.as_str().to_owned()));
                        }
                    }
                    DbSecret::None => {}
                }
            }
        }
        Ok((connection, password))
    }
}

/// What a password field draws: one [`MASK`] per char, the caret and the selection where they
/// are in the real text.
pub fn mask(input: &Input) -> Input {
    let text = input.as_str();
    let dots = |byte: usize| text[..byte].chars().count() * MASK.len_utf8();
    let mut masked = Input::from(MASK.to_string().repeat(text.chars().count()));
    match input.selection() {
        Some(range) => {
            // Press the end that is not the caret, then drag to the caret.
            let anchor = if input.cursor() == range.start {
                range.end
            } else {
                range.start
            };
            masked.click(dots(anchor), false, 1);
            masked.click(dots(input.cursor()), true, 1);
        }
        None => masked.click(dots(input.cursor()), false, 1),
    }
    masked
}

/// The byte of `text` under byte `at` of its masked drawing.
pub fn unmask_at(text: &str, at: usize) -> usize {
    text.char_indices()
        .nth(at / MASK.len_utf8())
        .map_or(text.len(), |(byte, _)| byte)
}

/// The muted text after a connection's name in the picker: the file, or `host:port/database`.
pub fn detail(connection: &DbConnection) -> String {
    match connection.kind {
        DbKind::Sqlite => connection.path.clone().unwrap_or_default(),
        DbKind::Postgres if connection.secret == DbSecret::EnvUrl => connection
            .env_key
            .as_deref()
            .map(|key| format!("URL in {key}"))
            .unwrap_or_default(),
        DbKind::Postgres => {
            let host = connection.host.as_deref().unwrap_or_default();
            let port = connection
                .port
                .map(|port| format!(":{port}"))
                .unwrap_or_default();
            let database = (connection.database.as_deref())
                .map(|database| format!("/{database}"))
                .unwrap_or_default();
            format!("{host}{port}{database}")
        }
    }
}

/// `picked` as the dialog stores it: relative to the workspace folder with `/` separators
/// when it lies inside, else as picked.
pub fn shorten_path(project_dir: Option<&Path>, picked: &Path) -> String {
    project_dir
        .and_then(|dir| picked.strip_prefix(dir).ok())
        .map(|inside| inside.to_string_lossy().replace('\\', "/"))
        .filter(|inside| !inside.is_empty())
        .unwrap_or_else(|| picked.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mkrew_protocol::{DbKind, DbSecret, DbSsl, Secret};

    use super::*;

    fn fill(dialog: &mut ConnectDialog, field: Field, text: &str) {
        *dialog.input_mut(field) = Input::from(text);
    }

    /// A PostgreSQL form with a name, a host and a database.
    fn postgres(keyring: bool) -> ConnectDialog {
        let mut dialog = ConnectDialog::new(Ulid::new(), keyring);
        dialog.set_kind(DbKind::Postgres);
        fill(&mut dialog, Field::Name, "main");
        fill(&mut dialog, Field::Host, "db.example.com");
        fill(&mut dialog, Field::Database, "app");
        fill(&mut dialog, Field::User, "ann");
        dialog
    }

    #[test]
    fn a_lost_connection_keeps_the_fields_and_the_password_and_frees_the_buttons() {
        let mut dialog = postgres(true);
        fill(&mut dialog, Field::Password, "s3cret");
        dialog.disconnected();
        assert_eq!(dialog.error, None, "nothing was lost");
        assert!(dialog.begin());
        dialog.disconnected();
        assert!(!dialog.busy);
        assert_eq!(dialog.input(Field::Password).as_str(), "s3cret");
        let error = dialog.error.clone().unwrap_or_default();
        assert!(error.contains("lost its daemon") && !error.contains("s3cret"));
    }

    #[test]
    fn a_reply_lost_before_the_disconnect_still_says_to_check() {
        let mut dialog = postgres(true);
        assert!(dialog.begin());
        dialog.failed(crate::client::CLOSED_BEFORE_REPLY.into());
        dialog.disconnected();
        assert_eq!(
            dialog.error.as_deref(),
            Some(
                "Mkrew lost its daemon before an answer. The connection may already be saved; \
                 check the list before saving again."
            )
        );
    }

    #[test]
    fn each_kind_and_password_source_shows_its_own_fields() {
        use Field::*;
        let mut dialog = ConnectDialog::new(Ulid::new(), true);
        assert_eq!(dialog.visible(), [Name, Path]);
        dialog.set_kind(DbKind::Postgres);
        dialog.set_secret(DbSecret::Keyring);
        assert_eq!(
            dialog.visible(),
            [Name, Host, Port, Database, User, Password]
        );
        assert!(dialog.shows_ssl());
        dialog.set_secret(DbSecret::EnvPassword);
        assert_eq!(
            dialog.visible(),
            [Name, Host, Port, Database, User, EnvFile, EnvKey]
        );
        dialog.set_secret(DbSecret::EnvUrl);
        assert_eq!(dialog.visible(), [Name, EnvFile, EnvKey]);
        assert!(!dialog.shows_ssl(), "a URL carries its own sslmode");
        dialog.set_secret(DbSecret::None);
        assert_eq!(dialog.visible(), [Name, Host, Port, Database, User]);
        assert_eq!(
            dialog.secrets(),
            [
                DbSecret::Keyring,
                DbSecret::EnvPassword,
                DbSecret::EnvUrl,
                DbSecret::None
            ]
        );
    }

    #[test]
    fn without_a_keyring_there_is_no_password_field_and_no_such_choice() {
        let mut dialog = ConnectDialog::new(Ulid::new(), false);
        dialog.set_kind(DbKind::Postgres);
        assert_eq!(
            dialog.secret,
            DbSecret::None,
            "the default needs no keyring"
        );
        assert!(!dialog.secrets().contains(&DbSecret::Keyring));
        // A connection saved elsewhere with a keyring password: still no field.
        dialog.set_secret(DbSecret::Keyring);
        assert!(!dialog.visible().contains(&Field::Password));
    }

    #[test]
    fn hiding_the_focused_field_moves_the_focus_to_the_name() {
        let mut dialog = postgres(true);
        dialog.focus = Field::Password;
        dialog.set_secret(DbSecret::EnvPassword);
        assert_eq!(dialog.focus, Field::Name);
        dialog.focus = Field::Host;
        dialog.set_kind(DbKind::Sqlite);
        assert_eq!(dialog.focus, Field::Name);
    }

    #[test]
    fn a_form_is_checked_before_it_is_sent() {
        let mut dialog = ConnectDialog::new(Ulid::new(), true);
        assert_eq!(
            dialog.build().unwrap_err(),
            "Enter a name for the connection."
        );
        fill(&mut dialog, Field::Name, "  notes ");
        assert_eq!(dialog.build().unwrap_err(), "Choose the database file.");
        fill(&mut dialog, Field::Path, " data/app.db ");
        let (connection, password) = dialog.build().unwrap();
        assert_eq!(connection.name, "notes");
        assert_eq!(connection.kind, DbKind::Sqlite);
        assert_eq!(connection.path.as_deref(), Some("data/app.db"));
        assert_eq!(connection.secret, DbSecret::None);
        assert_eq!(connection.host, None);
        assert!(password.is_none());
    }

    #[test]
    fn a_postgres_form_needs_a_host_and_a_database_unless_a_url_holds_them() {
        let mut dialog = ConnectDialog::new(Ulid::new(), true);
        dialog.set_kind(DbKind::Postgres);
        fill(&mut dialog, Field::Name, "main");
        assert_eq!(dialog.build().unwrap_err(), "Enter the host.");
        fill(&mut dialog, Field::Host, "db.example.com");
        assert_eq!(dialog.build().unwrap_err(), "Enter the database name.");
        fill(&mut dialog, Field::Database, "app");
        assert_eq!(dialog.build().unwrap_err(), "Enter the user name.");
        fill(&mut dialog, Field::User, " ann ");
        for bad in ["abc", "0", "70000", "54 32"] {
            fill(&mut dialog, Field::Port, bad);
            assert_eq!(
                dialog.build().unwrap_err(),
                "The port must be a number from 1 to 65535.",
                "{bad}"
            );
        }
        fill(&mut dialog, Field::Port, " 6543 ");
        let (connection, _) = dialog.build().unwrap();
        assert_eq!(connection.port, Some(6543));
        assert_eq!(connection.host.as_deref(), Some("db.example.com"));
        assert_eq!(connection.database.as_deref(), Some("app"));
        assert_eq!(connection.user.as_deref(), Some("ann"));
        fill(&mut dialog, Field::Port, "");
        assert_eq!(
            dialog.build().unwrap().0.port,
            None,
            "blank: the server default"
        );
        // An env source needs the variable name.
        dialog.set_secret(DbSecret::EnvPassword);
        assert_eq!(
            dialog.build().unwrap_err(),
            "Enter the name of the env var."
        );
        fill(&mut dialog, Field::EnvKey, "PGPASSWORD");
        fill(&mut dialog, Field::EnvFile, " .env ");
        let (connection, _) = dialog.build().unwrap();
        assert_eq!(connection.secret, DbSecret::EnvPassword);
        assert_eq!(connection.env_key.as_deref(), Some("PGPASSWORD"));
        assert_eq!(connection.env_file.as_deref(), Some(".env"));
        // A URL holds host, port and database: they are neither required nor sent.
        dialog.set_secret(DbSecret::EnvUrl);
        fill(&mut dialog, Field::Host, "");
        fill(&mut dialog, Field::Database, "");
        fill(&mut dialog, Field::Port, "oops");
        let (connection, _) = dialog.build().unwrap();
        assert_eq!(
            (connection.host, connection.database, connection.port),
            (None, None, None)
        );
        assert_eq!(connection.env_key.as_deref(), Some("PGPASSWORD"));
    }

    #[test]
    fn a_password_leaves_only_when_typed_and_is_never_trimmed() {
        let mut dialog = postgres(true);
        assert_eq!(dialog.secret, DbSecret::Keyring);
        assert_eq!(
            dialog.build().unwrap().1,
            None,
            "nothing typed: the saved one stays"
        );
        fill(&mut dialog, Field::Password, " pa ss ");
        let (connection, password) = dialog.build().unwrap();
        assert_eq!(connection.secret, DbSecret::Keyring);
        assert_eq!(password, Some(Secret(" pa ss ".into())));
        // Another source: the typed text is not sent.
        dialog.set_secret(DbSecret::None);
        assert_eq!(dialog.build().unwrap().1, None);
        // SQLite never sends one, whatever was typed before the switch.
        dialog.set_secret(DbSecret::Keyring);
        dialog.set_kind(DbKind::Sqlite);
        fill(&mut dialog, Field::Path, "x.db");
        let (connection, password) = dialog.build().unwrap();
        assert_eq!((connection.secret, password), (DbSecret::None, None));
    }

    #[test]
    fn editing_a_saved_connection_fills_the_form_and_builds_it_back() {
        let saved = DbConnection {
            id: Ulid::new(),
            project_id: Ulid::new(),
            name: "prod".into(),
            kind: DbKind::Postgres,
            path: None,
            host: Some("db.example.com".into()),
            port: Some(6543),
            database: Some("app".into()),
            user: Some("ann".into()),
            ssl: DbSsl::Require,
            read_only: true,
            secret: DbSecret::Keyring,
            env_file: None,
            env_key: None,
            has_password: true,
        };
        let dialog = ConnectDialog::edit(&saved, true);
        assert_eq!(dialog.editing, Some(saved.id));
        assert_eq!(dialog.input(Field::Port).as_str(), "6543");
        assert_eq!(
            dialog.input(Field::Password).as_str(),
            "",
            "a saved password is never shown"
        );
        let (built, password) = dialog.build().unwrap();
        // `has_password` is set by the daemon; the id stays so that Save updates the row.
        assert_eq!(
            built,
            DbConnection {
                has_password: false,
                ..saved.clone()
            }
        );
        assert_eq!(password, None);
        // A URL connection and a SQLite file come back the same way.
        let url = DbConnection {
            host: None,
            port: None,
            database: None,
            user: None,
            ssl: DbSsl::default(),
            secret: DbSecret::EnvUrl,
            env_file: Some(".env".into()),
            env_key: Some("DATABASE_URL".into()),
            has_password: false,
            ..saved.clone()
        };
        assert_eq!(ConnectDialog::edit(&url, true).build().unwrap().0, url);
        let file = DbConnection {
            kind: DbKind::Sqlite,
            path: Some("data/app.db".into()),
            host: None,
            port: None,
            database: None,
            user: None,
            ssl: DbSsl::default(),
            read_only: false,
            secret: DbSecret::None,
            has_password: false,
            ..saved
        };
        assert_eq!(ConnectDialog::edit(&file, true).build().unwrap().0, file);
        // A new form gets a fresh id each time it is built.
        let mut fresh = ConnectDialog::new(file.project_id, true);
        fill(&mut fresh, Field::Name, "a");
        fill(&mut fresh, Field::Path, "a.db");
        assert_ne!(fresh.build().unwrap().0.id, fresh.build().unwrap().0.id);
    }

    #[test]
    fn tab_walks_the_visible_fields_and_the_edges_hand_over_to_the_buttons() {
        let mut dialog = postgres(true);
        assert_eq!(dialog.focus, Field::Name);
        assert!(dialog.at_edge(false) && !dialog.at_edge(true));
        dialog.step(true);
        assert_eq!(dialog.focus, Field::Host);
        dialog.enter(false);
        assert_eq!(
            dialog.focus,
            Field::Password,
            "Shift+Tab back in lands on the last field"
        );
        assert!(dialog.at_edge(true));
        dialog.enter(true);
        assert_eq!(dialog.focus, Field::Name);
    }

    #[test]
    fn one_request_at_a_time_and_a_result_replaces_the_last() {
        let mut dialog = postgres(true);
        assert!(dialog.begin());
        assert!(
            !dialog.begin(),
            "a second click while one is in flight does nothing"
        );
        dialog.finish_test(Err("connection refused".into()));
        assert!(!dialog.busy);
        assert_eq!(dialog.tested, Some(Err("connection refused".into())));
        assert!(dialog.begin());
        assert_eq!(dialog.tested, None, "a new run forgets the old result");
        dialog.failed("name taken".into());
        assert_eq!(dialog.error.as_deref(), Some("name taken"));
        assert!(!dialog.busy);
    }

    #[test]
    fn typed_and_pasted_text_goes_into_the_focused_field_on_one_line() {
        let mut dialog = ConnectDialog::new(Ulid::new(), true);
        assert!(dialog.insert("my\r\ndb"));
        assert_eq!(dialog.input(Field::Name).as_str(), "mydb");
        dialog.set_path("data/a.db");
        assert_eq!(dialog.focus, Field::Path);
        assert_eq!(dialog.input(Field::Path).as_str(), "data/a.db");
    }

    #[test]
    fn the_password_field_draws_one_dot_per_char_and_clicks_map_back() {
        let mut input = Input::from("pässwörd");
        let dot = MASK.len_utf8();
        assert_eq!(mask(&input).as_str(), MASK.to_string().repeat(8));
        // Byte 3 is after two chars ("p" is one byte, "ä" two).
        input.click(3, false, 1);
        assert_eq!(mask(&input).cursor(), 2 * dot);
        // Bytes 1..5 hold the chars ä, s, s.
        input.click(1, false, 1);
        input.click(5, true, 1);
        assert_eq!(mask(&input).selection(), Some(dot..4 * dot));
        // A click on the dots lands on the char boundary of the real text.
        assert_eq!(unmask_at("pässwörd", 2 * dot), 3);
        assert_eq!(unmask_at("pässwörd", 99), "pässwörd".len());
        let mut dialog = ConnectDialog::new(Ulid::new(), true);
        dialog.set_kind(DbKind::Postgres);
        fill(&mut dialog, Field::Password, "pässwörd");
        dialog.click(Field::Password, 2 * dot, false, 1);
        assert_eq!(dialog.focus, Field::Password);
        assert_eq!(dialog.input(Field::Password).cursor(), 3);
    }

    #[test]
    fn a_backward_selection_keeps_the_caret_at_its_own_end_and_a_double_click_selects_all() {
        let dot = MASK.len_utf8();
        // Dragged from byte 5 back to byte 1: the caret is the start.
        let mut input = Input::from("pässwörd");
        input.click(5, false, 1);
        input.click(1, true, 1);
        let masked = mask(&input);
        assert_eq!(masked.selection(), Some(dot..4 * dot));
        assert_eq!(masked.cursor(), dot);
        let mut dialog = ConnectDialog::new(Ulid::new(), true);
        dialog.set_kind(DbKind::Postgres);
        fill(&mut dialog, Field::Password, "correct horse");
        dialog.click(Field::Password, 2 * dot, false, 2);
        assert!(dialog.input(Field::Password).all_selected());
    }

    #[test]
    fn debug_output_hides_the_typed_password() {
        let mut dialog = postgres(true);
        dialog.focus = Field::Password;
        dialog.insert("hunter2");
        dialog.insert("-swordfish");
        let shown = format!("{dialog:?}");
        assert!(!shown.contains("hunter2") && !shown.contains("swordfish"));
        assert!(shown.contains("db.example.com"), "the other fields show");
    }

    #[test]
    fn the_picker_shows_the_host_or_the_file() {
        let base = DbConnection {
            id: Ulid::new(),
            project_id: Ulid::new(),
            name: "x".into(),
            kind: DbKind::Postgres,
            path: None,
            host: Some("db.example.com".into()),
            port: Some(6543),
            database: Some("app".into()),
            user: None,
            ssl: DbSsl::default(),
            read_only: false,
            secret: DbSecret::None,
            env_file: None,
            env_key: None,
            has_password: false,
        };
        assert_eq!(detail(&base), "db.example.com:6543/app");
        assert_eq!(
            detail(&DbConnection {
                port: None,
                database: None,
                ..base.clone()
            }),
            "db.example.com"
        );
        assert_eq!(
            detail(&DbConnection {
                host: None,
                secret: DbSecret::EnvUrl,
                env_key: Some("DATABASE_URL".into()),
                ..base.clone()
            }),
            "URL in DATABASE_URL"
        );
        assert_eq!(
            detail(&DbConnection {
                kind: DbKind::Sqlite,
                path: Some("data/app.db".into()),
                ..base
            }),
            "data/app.db"
        );
    }

    #[test]
    fn a_picked_file_inside_the_workspace_is_stored_relative() {
        let dir = Path::new("/work/api");
        assert_eq!(
            shorten_path(Some(dir), Path::new("/work/api/data/app.db")),
            "data/app.db"
        );
        assert_eq!(
            shorten_path(Some(dir), Path::new("/other/app.db")),
            "/other/app.db"
        );
        assert_eq!(
            shorten_path(None, Path::new("/other/app.db")),
            "/other/app.db"
        );
    }
}
