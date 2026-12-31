//! Mkrew persistence: SQLite in WAL mode with hand-written numbered migrations (SPEC §5).
//!
//! Rows are returned as the `mkrew-protocol` model types so the daemon can hand them to
//! clients unchanged.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use mkrew_protocol::{
    CommentContext, CommentId, CommentStatus, DbConnection, DbKind, DbPaneState, DbSecret, DbSsl,
    DbTarget, DocComment, Project, RunCommand, RunStatus, Schedule, ScheduleAction, ScheduleRun,
    ScheduleTarget, Session, SessionKind, SessionState, StateSource, TabGroup, TabPlace, Task,
    TaskStatus, TerminalTab, Turn, TurnFile, WORKSPACE_COLORS, When,
};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use ulid::Ulid;

mod agent_review;
mod forge;
mod meeting;
mod security;

pub use security::Seen as SeenFinding;

pub use forge::{PR_LIST_CAP, SendPhase, StoredReview};

pub use agent_review::{ReviewFile, ReviewProject, SavedFinding};

/// Numbered migrations; `PRAGMA user_version` records how many have run. Append only.
const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_terminals.sql"),
    include_str!("../migrations/0003_session_state.sql"),
    include_str!("../migrations/0004_checkpoint_at.sql"),
    include_str!("../migrations/0005_doc_review.sql"),
    include_str!("../migrations/0006_files_git.sql"),
    include_str!("../migrations/0007_dev_server.sql"),
    include_str!("../migrations/0008_turns.sql"),
    include_str!("../migrations/0009_worktrees.sql"),
    include_str!("../migrations/0010_session_interrupted.sql"),
    include_str!("../migrations/0011_run_commands.sql"),
    include_str!("../migrations/0012_session_hidden.sql"),
    include_str!("../migrations/0013_project_color.sql"),
    include_str!("../migrations/0014_project_default_shell.sql"),
    include_str!("../migrations/0015_session_color.sql"),
    include_str!("../migrations/0016_pinned.sql"),
    include_str!("../migrations/0017_session_plan.sql"),
    include_str!("../migrations/0018_run_env_file_from_workspace.sql"),
    include_str!("../migrations/0019_session_position.sql"),
    include_str!("../migrations/0020_run_exit_after.sql"),
    include_str!("../migrations/0021_project_jira_keys.sql"),
    include_str!("../migrations/0022_viewed_files.sql"),
    include_str!("../migrations/0023_project_position.sql"),
    include_str!("../migrations/0024_db.sql"),
    include_str!("../migrations/0025_schedule.sql"),
    include_str!("../migrations/0026_meeting.sql"),
    include_str!("../migrations/0027_meeting_summary_recording.sql"),
    include_str!("../migrations/0028_security.sql"),
    include_str!("../migrations/0029_forge.sql"),
    include_str!("../migrations/0030_tab_group.sql"),
    include_str!("../migrations/0031_agent_review.sql"),
    include_str!("../migrations/0032_security_fix.sql"),
];

/// Columns of [`RawProject::from_row`], in its order.
const PROJECT_COLUMNS: &str = "id, name, path, default_agent, review_globs, created_at, archived, base_ref, run_autostart, color, default_shell, pinned, jira_keys, position";

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("cannot arrange the tabs: {0}")]
    TabPlace(&'static str),
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("cannot resolve project path {path}: {source}")]
    Path {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("project path is not a directory: {0}")]
    NotADirectory(PathBuf),
    #[error("a project already exists at {0}")]
    DuplicateProject(String),
    #[error("database schema version {found} is newer than this build supports ({supported})")]
    SchemaTooNew { found: usize, supported: usize },
    #[error("corrupt value in column {column}: {value:?}")]
    Corrupt { column: &'static str, value: String },
    #[error("no session with id {0}")]
    SessionNotFound(Ulid),
    #[error("project {0} not found")]
    ProjectNotFound(Ulid),
    #[error("tab {0} not found")]
    TabNotFound(Ulid),
    #[error("task {0} not found")]
    TaskNotFound(Ulid),
    #[error("task {0} still has a running session; stop it first")]
    TaskHasLiveSession(Ulid),
    #[error("comment {0} not found")]
    CommentNotFound(CommentId),
    #[error("turn {n} of session {session_id} not found")]
    TurnNotFound { session_id: Ulid, n: u32 },
    #[error("database connection {0} not found")]
    DbConnectionNotFound(Ulid),
    #[error("a database connection named {0:?} already exists in this workspace")]
    DuplicateDbName(String),
    #[error("schedule not found: {0}")]
    ScheduleNotFound(Ulid),
    #[error("security finding not found: {0}")]
    FindingNotFound(Ulid),
    #[error("meeting not found: {0}")]
    MeetingNotFound(Ulid),
    #[error("meeting {0} is still live; end it first")]
    MeetingLive(Ulid),
    #[error("forge account {0} not found")]
    ForgeAccountNotFound(Ulid),
    #[error("this review is being sent; wait until Mkrew has checked what arrived")]
    PrReviewLocked,
    #[error("draft {0} belongs to another pull request")]
    PrDraftNotFound(Ulid),
}

impl StoreError {
    /// Another connection held the database past the busy timeout ("database is locked").
    pub fn is_busy(&self) -> bool {
        matches!(self, Self::Sqlite(rusqlite::Error::SqliteFailure(e, _))
            if e.code == rusqlite::ErrorCode::DatabaseBusy)
    }
}

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

/// `Store::update_project` changes: `None` leaves a field unchanged, `Some(None)` clears it.
#[derive(Debug, Clone, Copy, Default)]
pub struct ProjectChanges<'a> {
    pub name: Option<&'a str>,
    pub default_agent: Option<Option<&'a str>>,
    /// A shell profile id (checked by the daemon); `Some(None)` clears it.
    pub default_shell: Option<Option<&'a str>>,
    /// Replaces the whole list (already checked by the caller).
    pub run_commands: Option<&'a [RunCommand]>,
    pub run_autostart: Option<bool>,
    /// A `WORKSPACE_COLORS` name (checked by the daemon); `Some(None)` clears it.
    pub color: Option<Option<&'a str>>,
    /// `Some(false)` unpins; `None` leaves it.
    pub pinned: Option<bool>,
    /// Replaces the Jira project keys; `Some(&[])` clears them.
    pub jira_keys: Option<&'a [String]>,
    /// Sidebar order inside the pinned or unpinned group (a drag).
    pub position: Option<i64>,
}

/// Whose viewed marks (ADR 0065): one repository's list of a project folder or of a task's
/// worktree.
#[derive(Debug, Clone, Copy)]
pub struct ViewedScope<'a> {
    pub project_id: Ulid,
    pub worktree_task_id: Option<Ulid>,
    /// `""` = the workspace folder's own repository.
    pub repo: &'a str,
    /// `working`, `base` or `since:<checkpoint>` (`mkrew_core::viewed::list_key`).
    pub list: &'a str,
}

pub struct Store {
    conn: Connection,
}

impl Store {
    /// Opens (creating if needed) the database at `path`, enables WAL and runs migrations.
    /// `synchronous=NORMAL`: a commit does not wait for the disk, so a power cut can lose the
    /// last ones, never the consistency of the file.
    pub fn open(path: &Path) -> Result<Self> {
        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrate(&mut conn)?;
        meeting::register_functions(&conn)?;
        Ok(Self { conn })
    }

    /// Number of migrations applied (`PRAGMA user_version`).
    pub fn schema_version(&self) -> Result<usize> {
        user_version(&self.conn)
    }

    /// Writes a consistent copy of the database to `path` (`VACUUM INTO`, safe while in use).
    /// SQLite refuses to overwrite an existing non-empty file.
    pub fn backup_to(&self, path: &Path) -> Result<()> {
        let target = path.to_str().ok_or_else(|| StoreError::Path {
            path: path.to_path_buf(),
            source: std::io::Error::new(std::io::ErrorKind::InvalidInput, "path is not UTF-8"),
        })?;
        self.conn.execute("VACUUM INTO ?1", [target])?;
        Ok(())
    }

    /// Adds a project for the directory at `path` (canonicalized with `dunce`). `name`
    /// defaults to the directory name.
    pub fn add_project(&self, path: &Path, name: Option<&str>) -> Result<Project> {
        // canonicalize returns the on-disk casing, which makes the UNIQUE path column
        // case-insensitive in effect on Windows (SPEC §17).
        let canonical = dunce::canonicalize(path).map_err(|source| StoreError::Path {
            path: path.to_path_buf(),
            source,
        })?;
        if !canonical.is_dir() {
            return Err(StoreError::NotADirectory(canonical));
        }
        let path_str = canonical.to_string_lossy().into_owned();
        let name = match name {
            Some(name) => name.to_owned(),
            None => canonical
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| path_str.clone()),
        };
        let project = Project {
            id: Ulid::new(),
            name,
            path: path_str,
            run_commands: Vec::new(),
            run_autostart: false,
            default_agent: None,
            default_shell: None,
            review_globs: None,
            created_at: now_ms(),
            archived: false,
            base_ref: None,
            color: None,
            pinned: false,
            jira_keys: Vec::new(),
            position: 0,
        };
        let inserted = self.conn.execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![
                project.id.to_string(),
                project.name,
                project.path,
                project.created_at
            ],
        );
        match inserted {
            Ok(_) => Ok(project),
            Err(rusqlite::Error::SqliteFailure(e, _))
                if e.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE =>
            {
                // A removed (archived) workspace comes back with its tasks and history.
                let revived = self.conn.execute(
                    "UPDATE project SET archived = 0 WHERE path = ?1 AND archived = 1",
                    [&project.path],
                )?;
                match self.project_at(&project.path)? {
                    Some(project) if revived > 0 => Ok(project),
                    _ => Err(StoreError::DuplicateProject(project.path)),
                }
            }
            Err(e) => Err(e.into()),
        }
    }

    /// All projects (archived ones too: clients hide them), by dragged `position`, then oldest
    /// first.
    pub fn list_projects(&self) -> Result<Vec<Project>> {
        let mut projects: Vec<Project> = {
            let mut stmt = self.conn.prepare(&format!(
                // `rowid`, not `id`: ULIDs made in the same millisecond are in random order.
                "SELECT {PROJECT_COLUMNS} FROM project ORDER BY position, created_at, rowid"
            ))?;
            let rows = stmt.query_map([], RawProject::from_row)?;
            rows.map(|r| r?.into_project()).collect::<Result<_>>()?
        };
        // One query for every project's run commands instead of one per project.
        let mut commands = std::collections::HashMap::<String, Vec<RunCommand>>::new();
        for (project_id, command) in self.run_commands_where(None)? {
            commands.entry(project_id).or_default().push(command);
        }
        for project in &mut projects {
            project.run_commands = commands.remove(&project.id.to_string()).unwrap_or_default();
        }
        Ok(projects)
    }

    pub fn get_project(&self, id: Ulid) -> Result<Project> {
        self.project_where("id = ?1", &id.to_string())?
            .ok_or(StoreError::ProjectNotFound(id))
    }

    /// The project at `path` (as stored: canonical).
    fn project_at(&self, path: &str) -> Result<Option<Project>> {
        self.project_where("path = ?1", path)
    }

    fn project_where(&self, condition: &str, value: &str) -> Result<Option<Project>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {PROJECT_COLUMNS} FROM project WHERE {condition}"
        ))?;
        let mut rows = stmt.query_map([value], RawProject::from_row)?;
        rows.next()
            .map(|row| {
                let mut project = row?.into_project()?;
                project.run_commands = self.run_commands(project.id)?;
                Ok(project)
            })
            .transpose()
    }

    /// Archives the project (SPEC §7 `project.archive`, ADR 0019): clients leave it out; its
    /// tasks, sessions and comments stay. Adding its folder again un-archives it.
    pub fn archive_project(&self, id: Ulid) -> Result<Project> {
        let mut project = self.get_project(id)?;
        project.archived = true;
        self.conn.execute(
            "UPDATE project SET archived = 1 WHERE id = ?1",
            [id.to_string()],
        )?;
        Ok(project)
    }

    /// The project's run commands, in order.
    fn run_commands(&self, project_id: Ulid) -> Result<Vec<RunCommand>> {
        Ok(self
            .run_commands_where(Some(project_id))?
            .into_iter()
            .map(|(_, command)| command)
            .collect())
    }

    /// Run commands of one project (`Some`) or of all of them, with their project id, in order.
    fn run_commands_where(&self, project_id: Option<Ulid>) -> Result<Vec<(String, RunCommand)>> {
        let mut stmt = self.conn.prepare(
            "SELECT project_id, name, dir, command, env_file, env, exit_after FROM run_command
             WHERE ?1 IS NULL OR project_id = ?1 ORDER BY project_id, position",
        )?;
        let rows = stmt.query_map([project_id.map(|id| id.to_string())], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, bool>(6)?,
            ))
        })?;
        rows.map(|row| {
            let (project_id, name, dir, command, env_file, env, exit_after) = row?;
            let env = serde_json::from_str(&env).map_err(|_| corrupt("run_command.env", env))?;
            Ok((
                project_id,
                RunCommand {
                    name,
                    dir,
                    command,
                    env_file,
                    env,
                    exit_after,
                },
            ))
        })
        .collect()
    }

    /// Applies `changes` and returns the updated project.
    pub fn update_project(&self, id: Ulid, changes: ProjectChanges<'_>) -> Result<Project> {
        let mut project = self.get_project(id)?;
        if let Some(name) = changes.name {
            project.name = name.to_owned();
        }
        if let Some(default_agent) = changes.default_agent {
            project.default_agent = default_agent.map(str::to_owned);
        }
        if let Some(default_shell) = changes.default_shell {
            project.default_shell = default_shell.map(str::to_owned);
        }
        if let Some(run_autostart) = changes.run_autostart {
            project.run_autostart = run_autostart;
        }
        if let Some(color) = changes.color {
            project.color = color.map(str::to_owned);
        }
        if let Some(pinned) = changes.pinned {
            project.pinned = pinned;
        }
        if let Some(keys) = changes.jira_keys {
            project.jira_keys = keys.to_vec();
        }
        if let Some(position) = changes.position {
            project.position = position;
        }
        // A Vec of strings always serializes.
        #[allow(clippy::expect_used)]
        let jira_keys = (!project.jira_keys.is_empty())
            .then(|| serde_json::to_string(&project.jira_keys).expect("strings serialize"));
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "UPDATE project SET name = ?2, default_agent = ?3, run_autostart = ?4, color = ?5, default_shell = ?6, pinned = ?7, jira_keys = ?8, position = ?9 WHERE id = ?1",
            params![
                id.to_string(),
                project.name,
                project.default_agent,
                project.run_autostart,
                project.color,
                project.default_shell,
                project.pinned,
                jira_keys,
                project.position
            ],
        )?;
        if let Some(commands) = changes.run_commands {
            tx.execute(
                "DELETE FROM run_command WHERE project_id = ?1",
                [id.to_string()],
            )?;
            for (position, command) in commands.iter().enumerate() {
                // A Vec of string pairs always serializes.
                #[allow(clippy::expect_used)]
                let env = serde_json::to_string(&command.env).expect("string pairs serialize");
                tx.execute(
                    "INSERT INTO run_command (project_id, position, name, dir, command, env_file, env, exit_after)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![
                        id.to_string(),
                        position as i64,
                        command.name,
                        command.dir,
                        command.command,
                        command.env_file,
                        env,
                        command.exit_after
                    ],
                )?;
            }
            project.run_commands = commands.to_vec();
        }
        tx.commit()?;
        Ok(project)
    }

    /// Sets the Git view base of a project; `None` = auto-detect (SPEC §12B).
    pub fn set_project_base(&self, id: Ulid, base_ref: Option<&str>) -> Result<Project> {
        let mut project = self.get_project(id)?;
        project.base_ref = base_ref.map(str::to_owned);
        self.conn.execute(
            "UPDATE project SET base_ref = ?2 WHERE id = ?1",
            params![id.to_string(), project.base_ref],
        )?;
        Ok(project)
    }

    /// Tabs of a project in tab-bar order.
    pub fn list_tabs(&self, project_id: Ulid) -> Result<Vec<TerminalTab>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, title, position, layout, pinned, tab_group FROM terminal_tab
             WHERE project_id = ?1 ORDER BY position, id",
        )?;
        let rows = stmt.query_map([project_id.to_string()], RawTab::from_row)?;
        rows.map(|r| r?.into_tab()).collect()
    }

    pub fn get_tab(&self, id: Ulid) -> Result<TerminalTab> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project_id, title, position, layout, pinned, tab_group FROM terminal_tab WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map([id.to_string()], RawTab::from_row)?;
        match rows.next() {
            Some(row) => row?.into_tab(),
            None => Err(StoreError::TabNotFound(id)),
        }
    }

    /// Adds a tab with a `null` layout; `position` defaults to after the project's last tab. A
    /// position between two tabs of one group puts it in that group.
    pub fn create_tab(
        &self,
        project_id: Ulid,
        title: &str,
        position: Option<f64>,
    ) -> Result<TerminalTab> {
        self.get_project(project_id)?;
        let position = match position {
            Some(position) => position,
            None => self.conn.query_row(
                "SELECT COALESCE(MAX(position) + 1, 0) FROM terminal_tab WHERE project_id = ?1",
                [project_id.to_string()],
                |row| row.get(0),
            )?,
        };
        let group = group_at(&self.list_tabs(project_id)?, position).cloned();
        let tab = TerminalTab {
            id: Ulid::new(),
            project_id,
            title: title.to_owned(),
            position,
            layout: serde_json::Value::Null,
            pinned: false,
            group,
        };
        self.conn.execute(
            "INSERT INTO terminal_tab (id, project_id, title, position, layout, tab_group)
             VALUES (?1, ?2, ?3, ?4, 'null', ?5)",
            params![
                tab.id.to_string(),
                project_id.to_string(),
                tab.title,
                tab.position,
                group_json(tab.group.as_ref())
            ],
        )?;
        Ok(tab)
    }

    pub fn rename_tab(&self, id: Ulid, title: &str) -> Result<TerminalTab> {
        self.update_tab(
            id,
            "UPDATE terminal_tab SET title = ?2 WHERE id = ?1",
            title,
        )
    }

    /// Pins or unpins the tab. A pinned tab is in no group. `position` stays, so unpinning puts
    /// the tab back in place, or right after a group formed around that place meanwhile.
    pub fn set_tab_pinned(&self, id: Ulid, pinned: bool) -> Result<TerminalTab> {
        let tab = self.get_tab(id)?;
        if tab.pinned == pinned {
            return Ok(tab);
        }
        let position = if pinned {
            tab.position
        } else {
            outside_groups(&self.list_tabs(tab.project_id)?, tab.position)
        };
        self.conn.execute(
            "UPDATE terminal_tab SET pinned = ?2, position = ?3, tab_group = NULL WHERE id = ?1",
            params![id.to_string(), pinned, position],
        )?;
        self.get_tab(id)
    }

    /// Moves tabs of a project and sets their groups, all or nothing. A group's name, color and
    /// collapsed flag go to every tab that is in it. Returns the tabs that changed.
    pub fn arrange_tabs(&self, project_id: Ulid, places: &[TabPlace]) -> Result<Vec<TerminalTab>> {
        let before = self.list_tabs(project_id)?;
        let mut after = before.clone();
        for place in places {
            let tab = (after.iter_mut().find(|tab| tab.id == place.tab_id))
                .ok_or(StoreError::TabPlace("a tab is not in this workspace"))?;
            if let Some(group) = &place.group {
                if tab.pinned {
                    return Err(StoreError::TabPlace("a pinned tab cannot be in a group"));
                }
                let known = |color: &String| WORKSPACE_COLORS.contains(&color.as_str());
                if !group.color.as_ref().is_none_or(known) {
                    return Err(StoreError::TabPlace("unknown group color"));
                }
            }
            tab.position = place.position;
            tab.group.clone_from(&place.group);
        }
        for group in places.iter().filter_map(|place| place.group.as_ref()) {
            for held in after.iter_mut().filter_map(|tab| tab.group.as_mut()) {
                if held.id == group.id {
                    held.clone_from(group);
                }
            }
        }
        let changed: Vec<TerminalTab> = (after.into_iter().zip(&before))
            .filter(|(tab, old)| tab != *old)
            .map(|(tab, _)| tab)
            .collect();
        let tx = self.conn.unchecked_transaction()?;
        for tab in &changed {
            tx.execute(
                "UPDATE terminal_tab SET position = ?2, tab_group = ?3 WHERE id = ?1",
                params![
                    tab.id.to_string(),
                    tab.position,
                    group_json(tab.group.as_ref())
                ],
            )?;
        }
        tx.commit()?;
        Ok(changed)
    }

    pub fn set_tab_layout(&self, id: Ulid, layout: &serde_json::Value) -> Result<TerminalTab> {
        let json = layout.to_string();
        self.update_tab(
            id,
            "UPDATE terminal_tab SET layout = ?2 WHERE id = ?1",
            json,
        )
    }

    /// Deletes the tab; its sessions are not touched.
    pub fn close_tab(&self, id: Ulid) -> Result<()> {
        let changed = self
            .conn
            .execute("DELETE FROM terminal_tab WHERE id = ?1", [id.to_string()])?;
        if changed == 0 {
            return Err(StoreError::TabNotFound(id));
        }
        Ok(())
    }

    /// Runs `sql` with `?1` = tab id and `?2` = `value`, then returns the updated tab.
    fn update_tab(&self, id: Ulid, sql: &str, value: impl rusqlite::ToSql) -> Result<TerminalTab> {
        if self.conn.execute(sql, params![id.to_string(), value])? == 0 {
            return Err(StoreError::TabNotFound(id));
        }
        self.get_tab(id)
    }

    /// Tasks in board order (ascending position), optionally limited to a project and/or
    /// a status column.
    pub fn list_tasks(
        &self,
        project_id: Option<Ulid>,
        status: Option<TaskStatus>,
    ) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {TASK_COLUMNS} FROM task
             WHERE (?1 IS NULL OR project_id = ?1) AND (?2 IS NULL OR status = ?2)
             ORDER BY position, id"
        ))?;
        let rows = stmt.query_map(
            params![
                project_id.map(|id| id.to_string()),
                status.map(task_status_str)
            ],
            RawTask::from_row,
        )?;
        rows.map(|r| r?.into_task()).collect()
    }

    pub fn get_task(&self, id: Ulid) -> Result<Task> {
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT {TASK_COLUMNS} FROM task WHERE id = ?1"))?;
        let mut rows = stmt.query_map([id.to_string()], RawTask::from_row)?;
        match rows.next() {
            Some(row) => row?.into_task(),
            None => Err(StoreError::TaskNotFound(id)),
        }
    }

    /// Adds a Todo task; `position` defaults to after the project's last Todo task.
    /// `agent_profile` `None` = the project's default agent at run time; `worktree` = run in a
    /// git worktree (SPEC §20E.1).
    pub fn create_task(
        &self,
        project_id: Ulid,
        title: &str,
        prompt: &str,
        agent_profile: Option<&str>,
        position: Option<f64>,
        worktree: bool,
    ) -> Result<Task> {
        self.get_project(project_id)?;
        let position = match position {
            Some(position) => position,
            None => self.conn.query_row(
                "SELECT COALESCE(MAX(position) + 1, 0) FROM task
                 WHERE project_id = ?1 AND status = 'todo'",
                [project_id.to_string()],
                |row| row.get(0),
            )?,
        };
        let now = now_ms();
        let task = Task {
            id: Ulid::new(),
            project_id,
            title: title.to_owned(),
            prompt: prompt.to_owned(),
            agent_profile: agent_profile.map(str::to_owned),
            status: TaskStatus::Todo,
            position,
            checkpoint: None,
            error_flag: false,
            worktree,
            worktree_path: None,
            branch: None,
            fanout_of: None,
            created_at: now,
            updated_at: now,
        };
        self.conn.execute(
            "INSERT INTO task (id, project_id, title, prompt, agent_profile, status, position,
                error_flag, created_at, updated_at, worktree)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, ?8, ?9)",
            params![
                task.id.to_string(),
                project_id.to_string(),
                task.title,
                task.prompt,
                agent_profile.unwrap_or(""),
                task_status_str(task.status),
                task.position,
                now,
                worktree,
            ],
        )?;
        Ok(task)
    }

    /// A worktree task that has its folder and branch from the start, so it is never seen
    /// without them; `place` names both for the new task's id.
    pub fn create_task_in_worktree(
        &self,
        project_id: Ulid,
        title: &str,
        place: impl FnOnce(Ulid) -> (String, String),
    ) -> Result<Task> {
        let tx = self.conn.unchecked_transaction()?;
        let id = self
            .create_task(project_id, title, "", None, None, true)?
            .id;
        let (path, branch) = place(id);
        let task = self.set_task_worktree(id, Some((&path, &branch)))?;
        tx.commit()?;
        Ok(task)
    }

    /// Sets the given fields; `None` leaves a field unchanged, `Some(None)` resets
    /// `agent_profile` to the project's default agent.
    pub fn update_task(
        &self,
        id: Ulid,
        title: Option<&str>,
        prompt: Option<&str>,
        agent_profile: Option<Option<&str>>,
        worktree: Option<bool>,
    ) -> Result<Task> {
        let mut task = self.get_task(id)?;
        if let Some(title) = title {
            task.title = title.to_owned();
        }
        if let Some(prompt) = prompt {
            task.prompt = prompt.to_owned();
        }
        if let Some(agent_profile) = agent_profile {
            task.agent_profile = agent_profile.map(str::to_owned);
        }
        if let Some(worktree) = worktree {
            task.worktree = worktree;
        }
        task.updated_at = now_ms();
        self.conn.execute(
            "UPDATE task SET title = ?2, prompt = ?3, agent_profile = ?4, updated_at = ?5,
                worktree = ?6
             WHERE id = ?1",
            params![
                id.to_string(),
                task.title,
                task.prompt,
                task.agent_profile.as_deref().unwrap_or(""),
                task.updated_at,
                task.worktree
            ],
        )?;
        Ok(task)
    }

    /// Records the task's created worktree folder and branch (SPEC §20E.1); `None` = removed.
    pub fn set_task_worktree(&self, id: Ulid, worktree: Option<(&str, &str)>) -> Result<Task> {
        let changed = self.conn.execute(
            "UPDATE task SET worktree_path = ?2, branch = ?3, updated_at = ?4 WHERE id = ?1",
            params![
                id.to_string(),
                worktree.map(|(path, _)| path),
                worktree.map(|(_, branch)| branch),
                now_ms()
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::TaskNotFound(id));
        }
        self.get_task(id)
    }

    /// Makes the task a fan-out child of `parent` (SPEC §20E.2).
    pub fn set_task_fanout_of(&self, id: Ulid, parent: Ulid) -> Result<Task> {
        self.get_task(parent)?;
        let changed = self.conn.execute(
            "UPDATE task SET fanout_of = ?2, updated_at = ?3 WHERE id = ?1",
            params![id.to_string(), parent.to_string(), now_ms()],
        )?;
        if changed == 0 {
            return Err(StoreError::TaskNotFound(id));
        }
        self.get_task(id)
    }

    /// The fan-out children of `parent`, oldest first (insertion order breaks a same-ms tie;
    /// a ULID's random part would not).
    pub fn list_fanout_children(&self, parent: Ulid) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {TASK_COLUMNS} FROM task WHERE fanout_of = ?1 ORDER BY created_at, rowid"
        ))?;
        let rows = stmt.query_map([parent.to_string()], RawTask::from_row)?;
        rows.map(|r| r?.into_task()).collect()
    }

    /// Puts the task into column `status` at `position`.
    pub fn move_task(&self, id: Ulid, status: TaskStatus, position: f64) -> Result<Task> {
        let changed = self.conn.execute(
            "UPDATE task SET status = ?2, position = ?3, updated_at = ?4 WHERE id = ?1",
            params![id.to_string(), task_status_str(status), position, now_ms()],
        )?;
        if changed == 0 {
            return Err(StoreError::TaskNotFound(id));
        }
        self.get_task(id)
    }

    /// Sets the status and error flag from the run lifecycle (SPEC §5); the card keeps its
    /// position.
    pub fn set_task_status(&self, id: Ulid, status: TaskStatus, error_flag: bool) -> Result<Task> {
        let changed = self.conn.execute(
            "UPDATE task SET status = ?2, error_flag = ?3, updated_at = ?4 WHERE id = ?1",
            params![
                id.to_string(),
                task_status_str(status),
                error_flag,
                now_ms()
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::TaskNotFound(id));
        }
        self.get_task(id)
    }

    /// Records the git HEAD taken before the latest run (SPEC §5) and when it was taken (Unix
    /// ms); `None` = no checkpoint.
    pub fn set_task_checkpoint(&self, id: Ulid, checkpoint: Option<&str>, at: i64) -> Result<Task> {
        let changed = self.conn.execute(
            "UPDATE task SET checkpoint = ?2, checkpoint_at = ?3, updated_at = ?4 WHERE id = ?1",
            params![id.to_string(), checkpoint, checkpoint.map(|_| at), now_ms()],
        )?;
        if changed == 0 {
            return Err(StoreError::TaskNotFound(id));
        }
        self.get_task(id)
    }

    /// When the task's checkpoint was taken (Unix ms); `None` without a checkpoint.
    pub fn task_checkpoint_at(&self, id: Ulid) -> Result<Option<i64>> {
        self.conn
            .query_row(
                "SELECT checkpoint_at FROM task WHERE id = ?1",
                [id.to_string()],
                |row| row.get(0),
            )
            .optional()?
            .ok_or(StoreError::TaskNotFound(id))
    }

    /// Deletes the task and returns it. Refused while one of its sessions has not exited;
    /// exited sessions are kept (history) and become free terminals (`task_id` = NULL).
    /// Fan-out children stay as ordinary tasks.
    pub fn delete_task(&self, id: Ulid) -> Result<Task> {
        let task = self.get_task(id)?;
        let tx = self.conn.unchecked_transaction()?;
        let live: i64 = tx.query_row(
            "SELECT COUNT(*) FROM session WHERE task_id = ?1 AND state <> 'exited'",
            [id.to_string()],
            |row| row.get(0),
        )?;
        if live > 0 {
            return Err(StoreError::TaskHasLiveSession(id));
        }
        tx.execute(
            "UPDATE session SET task_id = NULL WHERE task_id = ?1",
            [id.to_string()],
        )?;
        tx.execute(
            "UPDATE task SET fanout_of = NULL WHERE fanout_of = ?1",
            [id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM viewed_file WHERE worktree_task_id = ?1",
            [id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM security_scan WHERE task_id = ?1",
            [id.to_string()],
        )?;
        tx.execute(
            "DELETE FROM security_fix WHERE task_id = ?1",
            [id.to_string()],
        )?;
        tx.execute("DELETE FROM task WHERE id = ?1", [id.to_string()])?;
        tx.commit()?;
        Ok(task)
    }

    pub fn insert_session(&self, session: &Session) -> Result<()> {
        self.conn.execute(
            "INSERT INTO session (id, task_id, project_id, agent_profile, kind, title,
                native_session_id, state, exit_code, cols, rows, started_at, ended_at,
                state_source, state_changed_at, color, pinned, plan_path, position)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)",
            params![
                session.id.to_string(),
                session.task_id.map(|id| id.to_string()),
                session.project_id.to_string(),
                session.agent_profile,
                kind_str(session.kind),
                session.title,
                session.native_session_id,
                state_str(session.state),
                session.exit_code,
                session.cols,
                session.rows,
                session.started_at,
                session.ended_at,
                source_str(session.state_source),
                session.state_changed_at,
                session.color,
                session.pinned,
                session.plan_path,
                session.position,
            ],
        )?;
        Ok(())
    }

    /// Overwrites the mutable columns of an existing session (everything but ids,
    /// profile, kind and `started_at`).
    pub fn update_session(&self, session: &Session) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE session SET title = ?2, native_session_id = ?3, state = ?4, exit_code = ?5,
                cols = ?6, rows = ?7, ended_at = ?8, state_source = ?9, state_changed_at = ?10,
                color = ?11, pinned = ?12, plan_path = ?13, position = ?14
             WHERE id = ?1",
            params![
                session.id.to_string(),
                session.title,
                session.native_session_id,
                state_str(session.state),
                session.exit_code,
                session.cols,
                session.rows,
                session.ended_at,
                source_str(session.state_source),
                session.state_changed_at,
                session.color,
                session.pinned,
                session.plan_path,
                session.position,
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::SessionNotFound(session.id));
        }
        Ok(())
    }

    /// Marks every session not yet `exited` as exited and interrupted: no PTY survives a
    /// daemon restart, and a row still live here means a crash or reboot (SPEC §8).
    /// Returns how many rows changed.
    pub fn mark_stale_sessions_exited(&self) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE session SET state = 'exited', ended_at = COALESCE(ended_at, ?1),
                state_source = 'daemon', state_changed_at = ?1, interrupted = 1
             WHERE state <> 'exited'",
            [now_ms()],
        )?)
    }

    /// The daemon stopped while `id` ran: resumable at the next start (SPEC §8).
    pub fn mark_interrupted(&self, id: Ulid) -> Result<()> {
        self.conn.execute(
            "UPDATE session SET interrupted = 1 WHERE id = ?1",
            [id.to_string()],
        )?;
        Ok(())
    }

    /// The sessions the last daemon stop interrupted. Clears the mark, so each one is
    /// resumed at most once.
    pub fn take_interrupted_sessions(&self) -> Result<Vec<Ulid>> {
        let mut stmt = self
            .conn
            .prepare("UPDATE session SET interrupted = 0 WHERE interrupted = 1 RETURNING id")?;
        let ids = stmt.query_map([], |row| row.get::<_, String>(0))?;
        ids.map(|id| parse_ulid("session.id", id?)).collect()
    }

    /// Sessions not removed (`hidden`), oldest first, optionally limited to one project.
    pub fn list_sessions(&self, project_id: Option<Ulid>) -> Result<Vec<Session>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, task_id, project_id, agent_profile, kind, title, native_session_id,
                state, exit_code, cols, rows, started_at, ended_at, state_source, state_changed_at,
                color, pinned, plan_path, position
             FROM session WHERE (?1 IS NULL OR project_id = ?1) AND hidden = 0
             ORDER BY started_at, id",
        )?;
        let rows = stmt.query_map([project_id.map(|id| id.to_string())], RawSession::from_row)?;
        rows.map(|r| r?.into_session()).collect()
    }

    /// One session, live or exited (exited sessions are kept as history).
    pub fn get_session(&self, id: Ulid) -> Result<Session> {
        let mut stmt = self.conn.prepare(
            "SELECT id, task_id, project_id, agent_profile, kind, title, native_session_id,
                state, exit_code, cols, rows, started_at, ended_at, state_source, state_changed_at,
                color, pinned, plan_path, position
             FROM session WHERE id = ?1",
        )?;
        let mut rows = stmt.query_map([id.to_string()], RawSession::from_row)?;
        match rows.next() {
            Some(row) => row?.into_session(),
            None => Err(StoreError::SessionNotFound(id)),
        }
    }

    /// Leaves the session out of [`Store::list_sessions`] from now on (SPEC §7
    /// `session.remove`, ADR 0019); its row, turns and usage stay; its log and old events
    /// follow retention (ADR 0060).
    pub fn hide_session(&self, id: Ulid) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE session SET hidden = 1 WHERE id = ?1",
            [id.to_string()],
        )?;
        if changed == 0 {
            return Err(StoreError::SessionNotFound(id));
        }
        Ok(())
    }

    /// Sessions (hidden ones too) that ended before `before` (unix ms): retention candidates
    /// (SPEC §8, ADR 0060). Live sessions have no `ended_at` and never show up.
    pub fn sessions_ended_before(&self, before: i64) -> Result<Vec<Ulid>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id FROM session WHERE ended_at IS NOT NULL AND ended_at < ?1")?;
        let ids = stmt.query_map([before], |row| row.get::<_, String>(0))?;
        ids.map(|id| parse_ulid("session.id", id?)).collect()
    }

    /// Deletes `session_event` rows of `kinds` older than `before`; returns how many.
    pub fn prune_session_events(&self, before: i64, kinds: &[&str]) -> Result<usize> {
        let mut deleted = 0;
        for kind in kinds {
            deleted += self.conn.execute(
                "DELETE FROM session_event WHERE kind = ?1 AND at < ?2",
                params![kind, before],
            )?;
        }
        Ok(deleted)
    }

    /// Rewrites the file (`VACUUM`) when over a quarter of its pages are free (ADR 0060).
    /// Freed pages are reused by later inserts, so only a large prune (the first retention
    /// run) needs this; it runs at daemon startup, before any client connects.
    pub fn vacuum_if_sparse(&self) -> Result<bool> {
        let pages: i64 = self.conn.query_row("PRAGMA page_count", [], |r| r.get(0))?;
        let free: i64 = self
            .conn
            .query_row("PRAGMA freelist_count", [], |r| r.get(0))?;
        if free * 4 <= pages {
            return Ok(false);
        }
        // WAL mode: the rewritten pages sit in the -wal file until a checkpoint.
        self.conn
            .execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(true)
    }

    /// Appends a `session_event` row (SPEC §5); `payload` is stored as JSON text.
    pub fn insert_session_event(
        &self,
        session_id: Ulid,
        kind: &str,
        payload: &serde_json::Value,
        at: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO session_event (session_id, kind, payload, at) VALUES (?1, ?2, ?3, ?4)",
            params![session_id.to_string(), kind, payload.to_string(), at],
        )?;
        Ok(())
    }

    /// A session's events of `kind`, oldest first.
    pub fn session_events(&self, session_id: Ulid, kind: &str) -> Result<Vec<SessionEvent>> {
        let mut stmt = self.conn.prepare(
            "SELECT payload, at FROM session_event WHERE session_id = ?1 AND kind = ?2 ORDER BY id",
        )?;
        let rows = stmt.query_map(params![session_id.to_string(), kind], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        rows.map(|r| {
            let (payload, at) = r?;
            let payload = serde_json::from_str(&payload)
                .map_err(|_| corrupt("session_event.payload", payload))?;
            Ok(SessionEvent { payload, at })
        })
        .collect()
    }

    /// Events of `kind` of every session of a project at or after `since` (Unix ms), oldest
    /// first, with their session id.
    pub fn project_session_events(
        &self,
        project_id: Ulid,
        kind: &str,
        since: i64,
    ) -> Result<Vec<(Ulid, SessionEvent)>> {
        let mut stmt = self.conn.prepare(
            "SELECT e.session_id, e.payload, e.at FROM session_event e
             JOIN session s ON s.id = e.session_id
             WHERE s.project_id = ?1 AND e.kind = ?2 AND e.at >= ?3
             ORDER BY e.at, e.id",
        )?;
        let rows = stmt.query_map(params![project_id.to_string(), kind, since], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
            ))
        })?;
        rows.map(|r| {
            let (session, payload, at) = r?;
            let session = parse_ulid("session_event.session_id", session)?;
            let payload = serde_json::from_str(&payload)
                .map_err(|_| corrupt("session_event.payload", payload))?;
            Ok((session, SessionEvent { payload, at }))
        })
        .collect()
    }

    /// Records the start of turn `n` of a session (SPEC §20C.1); `start_tree` is `None`
    /// outside a git repo.
    pub fn start_turn(
        &self,
        session_id: Ulid,
        n: u32,
        started_at: i64,
        start_tree: Option<&str>,
    ) -> Result<Turn> {
        self.get_session(session_id)?;
        self.conn.execute(
            "INSERT INTO turn (session_id, n, started_at, start_tree) VALUES (?1, ?2, ?3, ?4)",
            params![session_id.to_string(), n, started_at, start_tree],
        )?;
        self.get_turn(session_id, n)
    }

    /// Records the end of turn `n` with its end snapshot and the files changed during it.
    pub fn end_turn(
        &self,
        session_id: Ulid,
        n: u32,
        ended_at: i64,
        end_tree: Option<&str>,
        files: &[TurnFile],
    ) -> Result<Turn> {
        // Infallible: `TurnFile` is plain strings and integers.
        let files = serde_json::to_string(files).unwrap_or_else(|_| "[]".to_owned());
        let changed = self.conn.execute(
            "UPDATE turn SET ended_at = ?3, end_tree = ?4, files = ?5
             WHERE session_id = ?1 AND n = ?2",
            params![session_id.to_string(), n, ended_at, end_tree, files],
        )?;
        if changed == 0 {
            return Err(StoreError::TurnNotFound { session_id, n });
        }
        self.get_turn(session_id, n)
    }

    pub fn get_turn(&self, session_id: Ulid, n: u32) -> Result<Turn> {
        self.conn
            .query_row(
                &format!("SELECT {TURN_COLUMNS} FROM turn WHERE session_id = ?1 AND n = ?2"),
                params![session_id.to_string(), n],
                RawTurn::from_row,
            )
            .optional()?
            .ok_or(StoreError::TurnNotFound { session_id, n })?
            .into_turn()
    }

    /// A session's turns, oldest first.
    pub fn list_turns(&self, session_id: Ulid) -> Result<Vec<Turn>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {TURN_COLUMNS} FROM turn WHERE session_id = ?1 ORDER BY n"
        ))?;
        let rows = stmt.query_map([session_id.to_string()], RawTurn::from_row)?;
        rows.map(|r| r?.into_turn()).collect()
    }

    /// Turns of the project's sessions that ended at or after `since` (Unix ms), with their
    /// session, oldest first (SPEC §20C.4).
    pub fn project_turns(&self, project_id: Ulid, since: i64) -> Result<Vec<(Ulid, Turn)>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {TURN_COLUMNS}, session_id FROM turn
             WHERE session_id IN (SELECT id FROM session WHERE project_id = ?1)
               AND ended_at >= ?2
             ORDER BY ended_at, session_id, n"
        ))?;
        let rows = stmt.query_map(params![project_id.to_string(), since], |row| {
            Ok((row.get::<_, String>(6)?, RawTurn::from_row(row)?))
        })?;
        rows.map(|r| {
            let (session, turn) = r?;
            Ok((parse_ulid("turn.session_id", session)?, turn.into_turn()?))
        })
        .collect()
    }

    /// Sessions that ended before `cutoff` (Unix ms) and still have turn trees, with their
    /// project: their `refs/mkrew/turns/<sid>/*` refs are due for deletion (SPEC §20C.1).
    pub fn sessions_with_expired_turns(&self, cutoff: i64) -> Result<Vec<(Ulid, Ulid)>> {
        let mut stmt = self.conn.prepare(
            "SELECT s.id, s.project_id FROM session s
             WHERE s.ended_at IS NOT NULL AND s.ended_at < ?1
               AND EXISTS (SELECT 1 FROM turn t WHERE t.session_id = s.id
                           AND (t.start_tree IS NOT NULL OR t.end_tree IS NOT NULL))
             ORDER BY s.ended_at, s.id",
        )?;
        let rows = stmt.query_map([cutoff], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        rows.map(|r| {
            let (session, project) = r?;
            Ok((
                parse_ulid("session.id", session)?,
                parse_ulid("session.project_id", project)?,
            ))
        })
        .collect()
    }

    /// Clears the trees of a session's turns once their refs are deleted (the trees may be
    /// garbage-collected); the turns stay as history and, like turns outside git, cannot be
    /// restored.
    pub fn forget_turn_trees(&self, session_id: Ulid) -> Result<()> {
        self.conn.execute(
            "UPDATE turn SET start_tree = NULL, end_tree = NULL WHERE session_id = ?1",
            [session_id.to_string()],
        )?;
        Ok(())
    }

    // ponytail: marks of old `since:` lists are never pruned; the retention pass is the upgrade path.
    /// The viewed marks of `scope` as `(path, hash)`, in path order (ADR 0065).
    pub fn viewed_marks(&self, scope: &ViewedScope<'_>) -> Result<Vec<(String, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT path, hash FROM viewed_file
             WHERE project_id = ?1 AND worktree_task_id = ?2 AND repo = ?3 AND list = ?4
             ORDER BY path, hash",
        )?;
        let rows = stmt.query_map(
            params![
                scope.project_id.to_string(),
                scope
                    .worktree_task_id
                    .map(|id| id.to_string())
                    .unwrap_or_default(),
                scope.repo,
                scope.list
            ],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Marks `path` viewed with the diff `hash` it has now; marking the same text again just
    /// refreshes the row.
    pub fn add_viewed(&self, scope: &ViewedScope<'_>, path: &str, hash: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO viewed_file
               (project_id, worktree_task_id, repo, list, path, hash, marked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                scope.project_id.to_string(),
                scope
                    .worktree_task_id
                    .map(|id| id.to_string())
                    .unwrap_or_default(),
                scope.repo,
                scope.list,
                path,
                hash,
                now_ms()
            ],
        )?;
        Ok(())
    }

    /// Clears the mark of `path` with `hash`, or (`None`) every mark of the path.
    pub fn remove_viewed(
        &self,
        scope: &ViewedScope<'_>,
        path: &str,
        hash: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            "DELETE FROM viewed_file
             WHERE project_id = ?1 AND worktree_task_id = ?2 AND repo = ?3 AND list = ?4
               AND path = ?5 AND (?6 IS NULL OR hash = ?6)",
            params![
                scope.project_id.to_string(),
                scope
                    .worktree_task_id
                    .map(|id| id.to_string())
                    .unwrap_or_default(),
                scope.repo,
                scope.list,
                path,
                hash
            ],
        )?;
        Ok(())
    }

    /// Saved database connections of `project_id` (every project when `None`), by project, then
    /// position (ADR 0123). `has_password` is always `false` here: the daemon asks the keyring.
    pub fn db_connections(&self, project_id: Option<Ulid>) -> Result<Vec<DbConnection>> {
        let sql = format!(
            "SELECT {DB_CONNECTION_COLUMNS} FROM db_connection
             WHERE ?1 IS NULL OR project_id = ?1
             ORDER BY project_id, position, id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(
            [project_id.map(|id| id.to_string())],
            RawDbConnection::from_row,
        )?;
        rows.map(|raw| raw?.into_connection()).collect()
    }

    /// One saved database connection; `DbConnectionNotFound` when absent.
    pub fn db_connection(&self, id: Ulid) -> Result<DbConnection> {
        let sql = format!("SELECT {DB_CONNECTION_COLUMNS} FROM db_connection WHERE id = ?1");
        let raw = self
            .conn
            .query_row(&sql, [id.to_string()], RawDbConnection::from_row)
            .optional()?;
        raw.ok_or(StoreError::DbConnectionNotFound(id))?
            .into_connection()
    }

    /// Inserts the connection (last in its project) or, when its id is known, updates every field
    /// but the project and the position. Returns the stored row.
    /// A name already used in the project is `DuplicateDbName`.
    pub fn save_db_connection(&self, connection: &DbConnection) -> Result<DbConnection> {
        self.get_project(connection.project_id)?;
        let id = connection.id.to_string();
        let project_id = connection.project_id.to_string();
        let port = connection.port.map(i64::from);
        let changed = self
            .conn
            .execute(
                "UPDATE db_connection
                 SET name = ?2, kind = ?3, path = ?4, host = ?5, port = ?6, database = ?7,
                     user = ?8, ssl = ?9, read_only = ?10, secret = ?11, env_file = ?12,
                     env_key = ?13
                 WHERE id = ?1",
                params![
                    id,
                    connection.name,
                    db_kind_str(connection.kind),
                    connection.path,
                    connection.host,
                    port,
                    connection.database,
                    connection.user,
                    db_ssl_str(connection.ssl),
                    connection.read_only,
                    db_secret_str(connection.secret),
                    connection.env_file,
                    connection.env_key
                ],
            )
            .map_err(|e| db_name_taken(e, &connection.name))?;
        if changed == 0 {
            self.conn
                .execute(
                    "INSERT INTO db_connection
                       (id, project_id, position, name, kind, path, host, port, database, user,
                        ssl, read_only, secret, env_file, env_key)
                     VALUES (?1, ?2,
                             (SELECT COALESCE(MAX(position) + 1, 0) FROM db_connection WHERE project_id = ?2),
                             ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                    params![
                        id,
                        project_id,
                        connection.name,
                        db_kind_str(connection.kind),
                        connection.path,
                        connection.host,
                        port,
                        connection.database,
                        connection.user,
                        db_ssl_str(connection.ssl),
                        connection.read_only,
                        db_secret_str(connection.secret),
                        connection.env_file,
                        connection.env_key
                    ],
                )
                .map_err(|e| db_name_taken(e, &connection.name))?;
        }
        self.db_connection(connection.id)
    }

    /// Deletes the connection and the saved state of its panes.
    pub fn remove_db_connection(&self, id: Ulid) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM db_pane WHERE connection_id = ?1",
            [id.to_string()],
        )?;
        let removed = tx.execute("DELETE FROM db_connection WHERE id = ?1", [id.to_string()])?;
        if removed == 0 {
            return Err(StoreError::DbConnectionNotFound(id));
        }
        tx.commit()?;
        Ok(())
    }

    pub fn schedules(&self, project_id: Option<Ulid>) -> Result<Vec<Schedule>> {
        let sql = format!(
            "SELECT {SCHEDULE_COLUMNS} FROM schedule
             WHERE ?1 IS NULL OR project_id = ?1 ORDER BY project_id, created_at, id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([project_id.map(|id| id.to_string())], RawSchedule::from_row)?;
        Ok(readable_schedules(rows))
    }

    pub fn schedule(&self, id: Ulid) -> Result<Schedule> {
        let sql = format!("SELECT {SCHEDULE_COLUMNS} FROM schedule WHERE id = ?1");
        let raw = self
            .conn
            .query_row(&sql, [id.to_string()], RawSchedule::from_row)
            .optional()?;
        raw.ok_or(StoreError::ScheduleNotFound(id))?.into_schedule()
    }

    /// Inserts `s` or replaces every column but `created_at`.
    pub fn save_schedule(&self, s: &Schedule) -> Result<Schedule> {
        self.get_project(s.project_id)?;
        let (run_at, cron) = match &s.when {
            When::Once(at) => (Some(*at), None),
            When::Cron(expr) => (None, Some(expr.as_str())),
        };
        let values = params![
            s.id.to_string(),
            s.project_id.to_string(),
            s.name,
            s.enabled,
            action_str(s.action),
            s.agent_profile,
            s.prompt,
            s.command,
            target_str(s.target),
            s.worktree,
            run_at,
            cron,
            s.grace_min,
            s.next_run_at,
            s.created_at,
            s.updated_at
        ];
        let changed = self.conn.execute(
            "UPDATE schedule SET project_id = ?2, name = ?3, enabled = ?4, action = ?5,
                agent_profile = ?6, prompt = ?7, command = ?8, target = ?9, worktree = ?10,
                run_at = ?11, cron = ?12, grace_min = ?13, next_run_at = ?14, updated_at = ?16
             WHERE id = ?1",
            values,
        )?;
        if changed == 0 {
            let sql = format!(
                "INSERT INTO schedule ({SCHEDULE_COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)"
            );
            self.conn.execute(&sql, values)?;
        }
        self.schedule(s.id)
    }

    pub fn remove_schedule(&self, id: Ulid) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM schedule_run WHERE schedule_id = ?1",
            [id.to_string()],
        )?;
        if tx.execute("DELETE FROM schedule WHERE id = ?1", [id.to_string()])? == 0 {
            return Err(StoreError::ScheduleNotFound(id));
        }
        tx.commit()?;
        Ok(())
    }

    /// Enabled schedules of non-archived workspaces due at `now`, earliest first.
    pub fn due_schedules(&self, now: i64) -> Result<Vec<Schedule>> {
        let sql = format!(
            "SELECT {SCHEDULE_COLUMNS_S} FROM schedule s JOIN project p ON p.id = s.project_id
             WHERE s.enabled = 1 AND s.next_run_at <= ?1 AND p.archived = 0
             ORDER BY s.next_run_at, s.id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([now], RawSchedule::from_row)?;
        Ok(readable_schedules(rows))
    }

    /// The earliest next run later than `after` (ms).
    pub fn next_schedule_at(&self, after: i64) -> Result<Option<i64>> {
        Ok(self.conn.query_row(
            "SELECT MIN(s.next_run_at) FROM schedule s JOIN project p ON p.id = s.project_id
             WHERE s.enabled = 1 AND p.archived = 0 AND s.next_run_at > ?1",
            [after],
            |row| row.get(0),
        )?)
    }

    pub fn set_schedule_next(&self, id: Ulid, next: Option<i64>, enabled: bool) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE schedule SET next_run_at = ?2, enabled = ?3 WHERE id = ?1",
            params![id.to_string(), next, enabled],
        )?;
        if changed == 0 {
            return Err(StoreError::ScheduleNotFound(id));
        }
        Ok(())
    }

    pub fn add_schedule_run(&self, run: &ScheduleRun) -> Result<()> {
        let sql = format!(
            "INSERT INTO schedule_run ({SCHEDULE_RUN_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
        );
        self.conn.execute(
            &sql,
            params![
                run.id.to_string(),
                run.schedule_id.to_string(),
                run.due_at,
                run.at,
                run_status_str(run.status),
                run.manual,
                run.session_id.map(|i| i.to_string()),
                run.task_id.map(|i| i.to_string()),
                run.error
            ],
        )?;
        Ok(())
    }

    /// Newest first.
    pub fn schedule_runs(&self, id: Ulid, limit: u32) -> Result<Vec<ScheduleRun>> {
        let sql = format!(
            "SELECT {SCHEDULE_RUN_COLUMNS} FROM schedule_run WHERE schedule_id = ?1
             ORDER BY at DESC, id DESC LIMIT ?2"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![id.to_string(), limit], RawScheduleRun::from_row)?;
        rows.map(|raw| raw?.into_run()).collect()
    }

    /// Keeps the newest `keep` runs of each schedule (ADR 0127).
    pub fn prune_schedule_runs(&self, keep: usize) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM schedule_run WHERE id IN (
                SELECT id FROM (
                    SELECT id, ROW_NUMBER() OVER (PARTITION BY schedule_id ORDER BY at DESC, id DESC) AS n
                    FROM schedule_run)
                WHERE n > ?1)",
            [i64::try_from(keep).unwrap_or(i64::MAX)],
        )?)
    }

    /// The saved state of a database pane; `None` when it never saved one.
    pub fn db_pane(&self, pane: Ulid) -> Result<Option<DbPaneState>> {
        let row = self
            .conn
            .query_row(
                "SELECT tabs, active_tab, browse FROM db_pane WHERE id = ?1",
                [pane.to_string()],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, i64>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?;
        row.map(|(tabs, current, browse)| {
            Ok(DbPaneState {
                tabs: serde_json::from_str(&tabs).map_err(|_| corrupt("db_pane.tabs", tabs))?,
                current: usize::try_from(current).unwrap_or(0),
                browse: serde_json::from_str(&browse)
                    .map_err(|_| corrupt("db_pane.browse", browse))?,
            })
        })
        .transpose()
    }

    /// Saves (replaces) a pane's state; the connection must exist.
    // The state is strings, numbers and enums: it always serializes.
    #[allow(clippy::expect_used)]
    pub fn save_db_pane(&self, target: DbTarget, state: &DbPaneState) -> Result<()> {
        self.db_connection(target.connection)?;
        let tabs = serde_json::to_string(&state.tabs).expect("tabs serialize");
        let browse = serde_json::to_string(&state.browse).expect("browse state serializes");
        self.conn.execute(
            "INSERT INTO db_pane (id, connection_id, tabs, active_tab, browse)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(id) DO UPDATE SET connection_id = excluded.connection_id,
               tabs = excluded.tabs, active_tab = excluded.active_tab, browse = excluded.browse",
            params![
                target.pane.to_string(),
                target.connection.to_string(),
                tabs,
                i64::try_from(state.current).unwrap_or(0),
                browse
            ],
        )?;
        Ok(())
    }

    /// Forgets a pane's saved state (none saved is fine).
    pub fn remove_db_pane(&self, pane: Ulid) -> Result<()> {
        self.conn
            .execute("DELETE FROM db_pane WHERE id = ?1", [pane.to_string()])?;
        Ok(())
    }

    /// Deletes the saved state of every pane not in `keep` (the panes some saved layout still
    /// shows); returns how many were deleted.
    pub fn prune_db_panes(&self, keep: &std::collections::HashSet<Ulid>) -> Result<usize> {
        let mut stmt = self.conn.prepare("SELECT id FROM db_pane")?;
        let ids: Vec<String> = stmt
            .query_map([], |row| row.get(0))?
            .collect::<Result<_, _>>()?;
        let mut removed = 0;
        for id in ids {
            let shown = Ulid::from_string(&id).is_ok_and(|pane| keep.contains(&pane));
            if !shown {
                removed += self
                    .conn
                    .execute("DELETE FROM db_pane WHERE id = ?1", [id])?;
            }
        }
        Ok(removed)
    }

    /// Review comments of a project, optionally of one file: thread roots and replies in the
    /// order they were written.
    pub fn list_comments(
        &self,
        project_id: Ulid,
        file_path: Option<&str>,
    ) -> Result<Vec<DocComment>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COMMENT_COLUMNS} FROM doc_comment
             WHERE project_id = ?1 AND (?2 IS NULL OR file_path = ?2)
             ORDER BY created_at, rowid"
        ))?;
        let rows = stmt.query_map(
            params![project_id.to_string(), file_path],
            RawComment::from_row,
        )?;
        rows.map(|r| r?.into_comment()).collect()
    }

    pub fn get_comment(&self, id: CommentId) -> Result<DocComment> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COMMENT_COLUMNS} FROM doc_comment WHERE id = ?1"
        ))?;
        let mut rows = stmt.query_map([id.to_string()], RawComment::from_row)?;
        match rows.next() {
            Some(row) => row?.into_comment(),
            None => Err(StoreError::CommentNotFound(id)),
        }
    }

    /// Starts an `open` thread by the user, anchored to lines `start_line..=end_line`
    /// (1-based) quoting `quote`.
    #[allow(clippy::too_many_arguments)]
    pub fn create_comment(
        &self,
        project_id: Ulid,
        file_path: &str,
        context: CommentContext,
        start_line: u32,
        end_line: u32,
        quote: &str,
        body: &str,
    ) -> Result<DocComment> {
        self.get_project(project_id)?;
        let now = now_ms();
        let comment = DocComment {
            id: CommentId::new(),
            project_id,
            file_path: file_path.to_owned(),
            context,
            parent_id: None,
            author: DocComment::USER.to_owned(),
            body: body.to_owned(),
            start_line: Some(start_line),
            end_line: Some(end_line),
            quote: Some(quote.to_owned()),
            status: CommentStatus::Open,
            sent_to: None,
            sent_snapshot: None,
            created_at: now,
            updated_at: now,
        };
        self.insert_comment(&comment)?;
        Ok(comment)
    }

    /// Adds a reply by `author` to the thread of `parent` (a reply to a reply joins the same
    /// thread). Thread statuses are left to the caller.
    pub fn reply_comment(&self, parent: CommentId, author: &str, body: &str) -> Result<DocComment> {
        let parent = self.get_comment(parent)?;
        let now = now_ms();
        let reply = DocComment {
            id: CommentId::new(),
            project_id: parent.project_id,
            file_path: parent.file_path,
            context: parent.context,
            parent_id: Some(parent.parent_id.unwrap_or(parent.id)),
            author: author.to_owned(),
            body: body.to_owned(),
            start_line: None,
            end_line: None,
            quote: None,
            status: CommentStatus::Open,
            sent_to: None,
            sent_snapshot: None,
            created_at: now,
            updated_at: now,
        };
        self.insert_comment(&reply)?;
        Ok(reply)
    }

    pub fn set_comment_status(&self, id: CommentId, status: CommentStatus) -> Result<DocComment> {
        self.update_comment(
            id,
            "UPDATE doc_comment SET status = ?2, updated_at = ?3 WHERE id = ?1",
            params![id.to_string(), comment_status_str(status), now_ms()],
        )
    }

    /// Moves a thread root's anchor to lines `start_line..=end_line` (1-based) with `status`
    /// (re-anchoring after the file changed).
    pub fn set_comment_anchor(
        &self,
        id: CommentId,
        start_line: u32,
        end_line: u32,
        status: CommentStatus,
    ) -> Result<DocComment> {
        self.update_comment(
            id,
            "UPDATE doc_comment SET start_line = ?2, end_line = ?3, status = ?4, updated_at = ?5
             WHERE id = ?1",
            params![
                id.to_string(),
                start_line,
                end_line,
                comment_status_str(status),
                now_ms()
            ],
        )
    }

    /// Marks the comment `sent` to `session_id`, keeping the file content at send time.
    pub fn mark_comment_sent(
        &self,
        id: CommentId,
        session_id: Ulid,
        snapshot: &str,
    ) -> Result<DocComment> {
        self.get_session(session_id)?;
        self.update_comment(
            id,
            "UPDATE doc_comment SET status = 'sent', sent_to = ?2, sent_snapshot = ?3,
                updated_at = ?4 WHERE id = ?1",
            params![id.to_string(), session_id.to_string(), snapshot, now_ms()],
        )
    }

    fn insert_comment(&self, c: &DocComment) -> Result<()> {
        self.conn.execute(
            &format!(
                "INSERT INTO doc_comment ({COMMENT_COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)"
            ),
            params![
                c.id.to_string(),
                c.project_id.to_string(),
                c.file_path,
                comment_context_str(c.context),
                c.parent_id.map(|id| id.to_string()),
                c.author,
                c.body,
                c.start_line,
                c.end_line,
                c.quote,
                comment_status_str(c.status),
                c.sent_to.map(|id| id.to_string()),
                c.sent_snapshot,
                c.created_at,
                c.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Runs `sql` (`?1` = comment id), then returns the updated comment.
    fn update_comment(
        &self,
        id: CommentId,
        sql: &str,
        params: impl rusqlite::Params,
    ) -> Result<DocComment> {
        if self.conn.execute(sql, params)? == 0 {
            return Err(StoreError::CommentNotFound(id));
        }
        self.get_comment(id)
    }
}

/// One `session_event` row as read back by [`Store::session_events`].
#[derive(Debug, Clone, PartialEq)]
pub struct SessionEvent {
    pub payload: serde_json::Value,
    /// Unix ms.
    pub at: i64,
}

fn user_version(conn: &Connection) -> Result<usize> {
    let v: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    Ok(usize::try_from(v).unwrap_or(0))
}

/// Runs every migration past `user_version` in one IMMEDIATE transaction, so two processes
/// opening a fresh database cannot both apply the same migration.
fn migrate(conn: &mut Connection) -> Result<()> {
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current = user_version(&tx)?;
    if current > MIGRATIONS.len() {
        return Err(StoreError::SchemaTooNew {
            found: current,
            supported: MIGRATIONS.len(),
        });
    }
    for (index, sql) in MIGRATIONS.iter().enumerate().skip(current) {
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", index as i64 + 1)?;
    }
    tx.commit()?;
    Ok(())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn kind_str(kind: SessionKind) -> &'static str {
    match kind {
        SessionKind::Agent => "agent",
        SessionKind::Shell => "shell",
    }
}

fn parse_kind(s: String) -> Result<SessionKind> {
    match s.as_str() {
        "agent" => Ok(SessionKind::Agent),
        "shell" => Ok(SessionKind::Shell),
        _ => Err(corrupt("session.kind", s)),
    }
}

fn db_kind_str(kind: DbKind) -> &'static str {
    match kind {
        DbKind::Sqlite => "sqlite",
        DbKind::Postgres => "postgres",
    }
}

fn parse_db_kind(s: String) -> Result<DbKind> {
    match s.as_str() {
        "sqlite" => Ok(DbKind::Sqlite),
        "postgres" => Ok(DbKind::Postgres),
        _ => Err(corrupt("db_connection.kind", s)),
    }
}

fn db_ssl_str(ssl: DbSsl) -> &'static str {
    match ssl {
        DbSsl::Disable => "disable",
        DbSsl::Prefer => "prefer",
        DbSsl::Require => "require",
    }
}

fn parse_db_ssl(s: String) -> Result<DbSsl> {
    match s.as_str() {
        "disable" => Ok(DbSsl::Disable),
        "prefer" => Ok(DbSsl::Prefer),
        "require" => Ok(DbSsl::Require),
        _ => Err(corrupt("db_connection.ssl", s)),
    }
}

fn db_secret_str(secret: DbSecret) -> &'static str {
    match secret {
        DbSecret::None => "none",
        DbSecret::Keyring => "keyring",
        DbSecret::EnvPassword => "env_password",
        DbSecret::EnvUrl => "env_url",
    }
}

fn parse_db_secret(s: String) -> Result<DbSecret> {
    match s.as_str() {
        "none" => Ok(DbSecret::None),
        "keyring" => Ok(DbSecret::Keyring),
        "env_password" => Ok(DbSecret::EnvPassword),
        "env_url" => Ok(DbSecret::EnvUrl),
        _ => Err(corrupt("db_connection.secret", s)),
    }
}

/// A taken `(project_id, name)` is `DuplicateDbName`; any other failure stays a database error.
fn db_name_taken(e: rusqlite::Error, name: &str) -> StoreError {
    match e {
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE =>
        {
            StoreError::DuplicateDbName(name.to_owned())
        }
        e => e.into(),
    }
}

/// Columns of [`RawDbConnection::from_row`], in its order.
const DB_CONNECTION_COLUMNS: &str = "id, project_id, name, kind, path, host, port, database, user, ssl, read_only, secret, env_file, env_key";

fn state_str(state: SessionState) -> &'static str {
    match state {
        SessionState::Starting => "starting",
        SessionState::Working => "working",
        SessionState::NeedsInput => "needs_input",
        SessionState::Idle => "idle",
        SessionState::Done => "done",
        SessionState::Exited => "exited",
        SessionState::Unknown => "unknown",
    }
}

fn parse_state(s: String) -> Result<SessionState> {
    Ok(match s.as_str() {
        "starting" => SessionState::Starting,
        "working" => SessionState::Working,
        "needs_input" => SessionState::NeedsInput,
        "idle" => SessionState::Idle,
        "done" => SessionState::Done,
        "exited" => SessionState::Exited,
        "unknown" => SessionState::Unknown,
        _ => return Err(corrupt("session.state", s)),
    })
}

fn source_str(source: StateSource) -> &'static str {
    match source {
        StateSource::Hook => "hook",
        StateSource::Screen => "screen",
        StateSource::Daemon => "daemon",
    }
}

fn parse_source(s: String) -> Result<StateSource> {
    Ok(match s.as_str() {
        "hook" => StateSource::Hook,
        "screen" => StateSource::Screen,
        "daemon" => StateSource::Daemon,
        _ => return Err(corrupt("session.state_source", s)),
    })
}

fn task_status_str(status: TaskStatus) -> &'static str {
    match status {
        TaskStatus::Todo => "todo",
        TaskStatus::Running => "running",
        TaskStatus::NeedsInput => "needs_input",
        TaskStatus::Review => "review",
        TaskStatus::Done => "done",
    }
}

fn parse_task_status(s: String) -> Result<TaskStatus> {
    Ok(match s.as_str() {
        "todo" => TaskStatus::Todo,
        "running" => TaskStatus::Running,
        "needs_input" => TaskStatus::NeedsInput,
        "review" => TaskStatus::Review,
        "done" => TaskStatus::Done,
        _ => return Err(corrupt("task.status", s)),
    })
}

fn comment_status_str(status: CommentStatus) -> &'static str {
    match status {
        CommentStatus::Open => "open",
        CommentStatus::Sent => "sent",
        CommentStatus::Addressed => "addressed",
        CommentStatus::Resolved => "resolved",
        CommentStatus::Outdated => "outdated",
    }
}

fn parse_comment_status(s: String) -> Result<CommentStatus> {
    Ok(match s.as_str() {
        "open" => CommentStatus::Open,
        "sent" => CommentStatus::Sent,
        "addressed" => CommentStatus::Addressed,
        "resolved" => CommentStatus::Resolved,
        "outdated" => CommentStatus::Outdated,
        _ => return Err(corrupt("doc_comment.status", s)),
    })
}

fn comment_context_str(context: CommentContext) -> &'static str {
    match context {
        CommentContext::Doc => "doc",
        CommentContext::Diff => "diff",
    }
}

fn parse_comment_context(s: String) -> Result<CommentContext> {
    Ok(match s.as_str() {
        "doc" => CommentContext::Doc,
        "diff" => CommentContext::Diff,
        _ => return Err(corrupt("doc_comment.context", s)),
    })
}

fn parse_comment_id(column: &'static str, s: String) -> Result<CommentId> {
    s.parse().map_err(|_| corrupt(column, s))
}

fn parse_ulid(column: &'static str, s: String) -> Result<Ulid> {
    Ulid::from_string(&s).map_err(|_| corrupt(column, s))
}

fn corrupt(column: &'static str, value: String) -> StoreError {
    StoreError::Corrupt { column, value }
}

const SCHEDULE_COLUMNS: &str = "id, project_id, name, enabled, action, agent_profile, prompt, command, \
     target, worktree, run_at, cron, grace_min, next_run_at, created_at, updated_at";
const SCHEDULE_COLUMNS_S: &str = "s.id, s.project_id, s.name, s.enabled, s.action, s.agent_profile, s.prompt, \
     s.command, s.target, s.worktree, s.run_at, s.cron, s.grace_min, s.next_run_at, s.created_at, s.updated_at";
const SCHEDULE_RUN_COLUMNS: &str =
    "id, schedule_id, due_at, at, status, manual, session_id, task_id, error";

fn action_str(a: ScheduleAction) -> &'static str {
    match a {
        ScheduleAction::Agent => "agent",
        ScheduleAction::Command => "command",
    }
}

fn parse_action(s: String) -> Result<ScheduleAction> {
    match s.as_str() {
        "agent" => Ok(ScheduleAction::Agent),
        "command" => Ok(ScheduleAction::Command),
        _ => Err(corrupt("schedule.action", s)),
    }
}

fn target_str(t: ScheduleTarget) -> &'static str {
    match t {
        ScheduleTarget::Session => "session",
        ScheduleTarget::Task => "task",
    }
}

fn parse_target(s: String) -> Result<ScheduleTarget> {
    match s.as_str() {
        "session" => Ok(ScheduleTarget::Session),
        "task" => Ok(ScheduleTarget::Task),
        _ => Err(corrupt("schedule.target", s)),
    }
}

fn run_status_str(s: RunStatus) -> &'static str {
    match s {
        RunStatus::Started => "started",
        RunStatus::Missed => "missed",
        RunStatus::SkippedBusy => "skipped_busy",
        RunStatus::Failed => "failed",
    }
}

fn parse_run_status(s: String) -> Result<RunStatus> {
    match s.as_str() {
        "started" => Ok(RunStatus::Started),
        "missed" => Ok(RunStatus::Missed),
        "skipped_busy" => Ok(RunStatus::SkippedBusy),
        "failed" => Ok(RunStatus::Failed),
        _ => Err(corrupt("schedule_run.status", s)),
    }
}

/// Skips, with a warning, a row that cannot be read: one bad row must not stop every schedule.
fn readable_schedules(rows: impl Iterator<Item = rusqlite::Result<RawSchedule>>) -> Vec<Schedule> {
    rows.filter_map(|raw| {
        raw.map_err(StoreError::from)
            .and_then(RawSchedule::into_schedule)
            .inspect_err(|e| tracing::warn!("schedule row skipped: {e}"))
            .ok()
    })
    .collect()
}

struct RawSchedule {
    id: String,
    project_id: String,
    name: String,
    enabled: bool,
    action: String,
    agent_profile: Option<String>,
    prompt: String,
    command: String,
    target: String,
    worktree: bool,
    run_at: Option<i64>,
    cron: Option<String>,
    grace_min: u32,
    next_run_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
}

impl RawSchedule {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            name: row.get(2)?,
            enabled: row.get(3)?,
            action: row.get(4)?,
            agent_profile: row.get(5)?,
            prompt: row.get(6)?,
            command: row.get(7)?,
            target: row.get(8)?,
            worktree: row.get(9)?,
            run_at: row.get(10)?,
            cron: row.get(11)?,
            grace_min: row.get(12)?,
            next_run_at: row.get(13)?,
            created_at: row.get(14)?,
            updated_at: row.get(15)?,
        })
    }

    fn into_schedule(self) -> Result<Schedule> {
        let when = match (self.run_at, self.cron) {
            (Some(at), None) => When::Once(at),
            (None, Some(expr)) => When::Cron(expr),
            _ => return Err(corrupt("schedule.run_at", self.id)),
        };
        Ok(Schedule {
            id: parse_ulid("schedule.id", self.id)?,
            project_id: parse_ulid("schedule.project_id", self.project_id)?,
            name: self.name,
            enabled: self.enabled,
            action: parse_action(self.action)?,
            agent_profile: self.agent_profile,
            prompt: self.prompt,
            command: self.command,
            target: parse_target(self.target)?,
            worktree: self.worktree,
            when,
            grace_min: self.grace_min,
            next_run_at: self.next_run_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
            last_run: None,
        })
    }
}

struct RawScheduleRun {
    id: String,
    schedule_id: String,
    due_at: i64,
    at: i64,
    status: String,
    manual: bool,
    session_id: Option<String>,
    task_id: Option<String>,
    error: Option<String>,
}

impl RawScheduleRun {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            schedule_id: row.get(1)?,
            due_at: row.get(2)?,
            at: row.get(3)?,
            status: row.get(4)?,
            manual: row.get(5)?,
            session_id: row.get(6)?,
            task_id: row.get(7)?,
            error: row.get(8)?,
        })
    }

    fn into_run(self) -> Result<ScheduleRun> {
        Ok(ScheduleRun {
            id: parse_ulid("schedule_run.id", self.id)?,
            schedule_id: parse_ulid("schedule_run.schedule_id", self.schedule_id)?,
            due_at: self.due_at,
            at: self.at,
            status: parse_run_status(self.status)?,
            manual: self.manual,
            session_id: self
                .session_id
                .map(|s| parse_ulid("schedule_run.session_id", s))
                .transpose()?,
            task_id: self
                .task_id
                .map(|s| parse_ulid("schedule_run.task_id", s))
                .transpose()?,
            error: self.error,
        })
    }
}

/// A `db_connection` row as SQLite stores it; converted outside the rusqlite callback.
struct RawDbConnection {
    id: String,
    project_id: String,
    name: String,
    kind: String,
    path: Option<String>,
    host: Option<String>,
    port: Option<i64>,
    database: Option<String>,
    user: Option<String>,
    ssl: String,
    read_only: bool,
    secret: String,
    env_file: Option<String>,
    env_key: Option<String>,
}

impl RawDbConnection {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            name: row.get(2)?,
            kind: row.get(3)?,
            path: row.get(4)?,
            host: row.get(5)?,
            port: row.get(6)?,
            database: row.get(7)?,
            user: row.get(8)?,
            ssl: row.get(9)?,
            read_only: row.get(10)?,
            secret: row.get(11)?,
            env_file: row.get(12)?,
            env_key: row.get(13)?,
        })
    }

    fn into_connection(self) -> Result<DbConnection> {
        let port = self
            .port
            .map(|port| {
                u16::try_from(port).map_err(|_| corrupt("db_connection.port", port.to_string()))
            })
            .transpose()?;
        Ok(DbConnection {
            id: parse_ulid("db_connection.id", self.id)?,
            project_id: parse_ulid("db_connection.project_id", self.project_id)?,
            name: self.name,
            kind: parse_db_kind(self.kind)?,
            path: self.path,
            host: self.host,
            port,
            database: self.database,
            user: self.user,
            ssl: parse_db_ssl(self.ssl)?,
            read_only: self.read_only,
            secret: parse_db_secret(self.secret)?,
            env_file: self.env_file,
            env_key: self.env_key,
            has_password: false,
        })
    }
}

/// Column values as SQLite stores them; converted to model types outside the rusqlite
/// row callback so conversion errors stay `StoreError`s.
struct RawProject {
    id: String,
    name: String,
    path: String,
    default_agent: Option<String>,
    review_globs: Option<String>,
    created_at: i64,
    archived: bool,
    base_ref: Option<String>,
    run_autostart: bool,
    color: Option<String>,
    default_shell: Option<String>,
    pinned: bool,
    jira_keys: Option<String>,
    position: i64,
}

impl RawProject {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            name: row.get(1)?,
            path: row.get(2)?,
            default_agent: row.get(3)?,
            review_globs: row.get(4)?,
            created_at: row.get(5)?,
            archived: row.get(6)?,
            base_ref: row.get(7)?,
            run_autostart: row.get(8)?,
            color: row.get(9)?,
            default_shell: row.get(10)?,
            pinned: row.get(11)?,
            jira_keys: row.get(12)?,
            position: row.get(13)?,
        })
    }

    fn into_project(self) -> Result<Project> {
        let jira_keys = match self.jira_keys {
            Some(json) => {
                serde_json::from_str(&json).map_err(|_| corrupt("project.jira_keys", json))?
            }
            None => Vec::new(),
        };
        let review_globs = match self.review_globs {
            Some(json) => Some(
                serde_json::from_str(&json).map_err(|_| corrupt("project.review_globs", json))?,
            ),
            None => None,
        };
        Ok(Project {
            id: parse_ulid("project.id", self.id)?,
            name: self.name,
            path: self.path,
            run_commands: Vec::new(),
            run_autostart: self.run_autostart,
            default_agent: self.default_agent,
            default_shell: self.default_shell,
            review_globs,
            created_at: self.created_at,
            archived: self.archived,
            base_ref: self.base_ref,
            color: self.color,
            pinned: self.pinned,
            jira_keys,
            position: self.position,
        })
    }
}

struct RawSession {
    id: String,
    task_id: Option<String>,
    project_id: String,
    agent_profile: String,
    kind: String,
    title: Option<String>,
    native_session_id: Option<String>,
    state: String,
    exit_code: Option<i32>,
    cols: u16,
    rows: u16,
    started_at: i64,
    ended_at: Option<i64>,
    state_source: String,
    state_changed_at: i64,
    color: Option<String>,
    pinned: bool,
    plan_path: Option<String>,
    position: f64,
}

impl RawSession {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            task_id: row.get(1)?,
            project_id: row.get(2)?,
            agent_profile: row.get(3)?,
            kind: row.get(4)?,
            title: row.get(5)?,
            native_session_id: row.get(6)?,
            state: row.get(7)?,
            exit_code: row.get(8)?,
            cols: row.get(9)?,
            rows: row.get(10)?,
            started_at: row.get(11)?,
            ended_at: row.get(12)?,
            state_source: row.get(13)?,
            state_changed_at: row.get(14)?,
            color: row.get(15)?,
            pinned: row.get(16)?,
            plan_path: row.get(17)?,
            position: row.get(18)?,
        })
    }

    fn into_session(self) -> Result<Session> {
        Ok(Session {
            id: parse_ulid("session.id", self.id)?,
            task_id: self
                .task_id
                .map(|id| parse_ulid("session.task_id", id))
                .transpose()?,
            project_id: parse_ulid("session.project_id", self.project_id)?,
            agent_profile: self.agent_profile,
            kind: parse_kind(self.kind)?,
            title: self.title,
            terminal_title: None,
            color: self.color,
            native_session_id: self.native_session_id,
            state: parse_state(self.state)?,
            state_source: parse_source(self.state_source)?,
            state_changed_at: self.state_changed_at,
            exit_code: self.exit_code,
            cols: self.cols,
            rows: self.rows,
            started_at: self.started_at,
            ended_at: self.ended_at,
            pinned: self.pinned,
            plan_path: self.plan_path,
            position: self.position,
            tsp: mkrew_protocol::TspState::Off,
        })
    }
}

/// The group an unpinned tab at `position` would split: the tabs right before and after it are
/// both in that group.
fn group_at(tabs: &[TerminalTab], position: f64) -> Option<&TabGroup> {
    let others = || tabs.iter().filter(|tab| !tab.pinned);
    let before = others()
        .filter(|tab| tab.position < position)
        .max_by(|a, b| a.position.total_cmp(&b.position))?;
    let after = others()
        .filter(|tab| tab.position > position)
        .min_by(|a, b| a.position.total_cmp(&b.position))?;
    let group = before.group.as_ref()?;
    (after.group.as_ref()?.id == group.id).then_some(group)
}

/// `position`, or right after the group it would split.
fn outside_groups(tabs: &[TerminalTab], position: f64) -> f64 {
    let Some(group) = group_at(tabs, position) else {
        return position;
    };
    let last = (tabs.iter())
        .filter(|tab| tab.group.as_ref().is_some_and(|g| g.id == group.id))
        .map(|tab| tab.position)
        .fold(position, f64::max);
    let next = (tabs.iter())
        .filter(|tab| !tab.pinned && tab.position > last)
        .map(|tab| tab.position)
        .min_by(f64::total_cmp);
    next.map_or(last + 1.0, |next| f64::midpoint(last, next))
}

fn group_json(group: Option<&TabGroup>) -> Option<String> {
    group.map(|group| serde_json::json!(group).to_string())
}

struct RawTab {
    id: String,
    project_id: String,
    title: String,
    position: f64,
    layout: String,
    pinned: bool,
    group: Option<String>,
}

impl RawTab {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            title: row.get(2)?,
            position: row.get(3)?,
            layout: row.get(4)?,
            pinned: row.get(5)?,
            group: row.get(6)?,
        })
    }

    fn into_tab(self) -> Result<TerminalTab> {
        Ok(TerminalTab {
            id: parse_ulid("terminal_tab.id", self.id)?,
            project_id: parse_ulid("terminal_tab.project_id", self.project_id)?,
            title: self.title,
            position: self.position,
            layout: serde_json::from_str(&self.layout)
                .map_err(|_| corrupt("terminal_tab.layout", self.layout))?,
            pinned: self.pinned,
            group: self.group.and_then(|json| {
                serde_json::from_str(&json)
                    .inspect_err(|e| tracing::warn!("tab group ignored: {e}"))
                    .ok()
            }),
        })
    }
}

const TASK_COLUMNS: &str = "id, project_id, title, prompt, agent_profile, status, position,
    checkpoint, error_flag, created_at, updated_at, worktree, worktree_path, branch, fanout_of";

struct RawTask {
    id: String,
    project_id: String,
    title: String,
    prompt: String,
    /// `''` = the project's default agent (the column is NOT NULL).
    agent_profile: String,
    status: String,
    position: f64,
    checkpoint: Option<String>,
    error_flag: bool,
    created_at: i64,
    updated_at: i64,
    worktree: bool,
    worktree_path: Option<String>,
    branch: Option<String>,
    fanout_of: Option<String>,
}

impl RawTask {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            title: row.get(2)?,
            prompt: row.get(3)?,
            agent_profile: row.get(4)?,
            status: row.get(5)?,
            position: row.get(6)?,
            checkpoint: row.get(7)?,
            error_flag: row.get(8)?,
            created_at: row.get(9)?,
            updated_at: row.get(10)?,
            worktree: row.get(11)?,
            worktree_path: row.get(12)?,
            branch: row.get(13)?,
            fanout_of: row.get(14)?,
        })
    }

    fn into_task(self) -> Result<Task> {
        Ok(Task {
            id: parse_ulid("task.id", self.id)?,
            project_id: parse_ulid("task.project_id", self.project_id)?,
            title: self.title,
            prompt: self.prompt,
            agent_profile: Some(self.agent_profile).filter(|p| !p.is_empty()),
            status: parse_task_status(self.status)?,
            position: self.position,
            checkpoint: self.checkpoint,
            error_flag: self.error_flag,
            worktree: self.worktree,
            worktree_path: self.worktree_path,
            branch: self.branch,
            fanout_of: self
                .fanout_of
                .map(|id| parse_ulid("task.fanout_of", id))
                .transpose()?,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

const COMMENT_COLUMNS: &str = "id, project_id, file_path, context, parent_id, author, body,
    start_line, end_line, quote, status, sent_to, sent_snapshot, created_at, updated_at";

struct RawComment {
    id: String,
    project_id: String,
    file_path: String,
    context: String,
    parent_id: Option<String>,
    author: String,
    body: String,
    start_line: Option<u32>,
    end_line: Option<u32>,
    quote: Option<String>,
    status: String,
    sent_to: Option<String>,
    sent_snapshot: Option<String>,
    created_at: i64,
    updated_at: i64,
}

impl RawComment {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            file_path: row.get(2)?,
            context: row.get(3)?,
            parent_id: row.get(4)?,
            author: row.get(5)?,
            body: row.get(6)?,
            start_line: row.get(7)?,
            end_line: row.get(8)?,
            quote: row.get(9)?,
            status: row.get(10)?,
            sent_to: row.get(11)?,
            sent_snapshot: row.get(12)?,
            created_at: row.get(13)?,
            updated_at: row.get(14)?,
        })
    }

    fn into_comment(self) -> Result<DocComment> {
        Ok(DocComment {
            id: parse_comment_id("doc_comment.id", self.id)?,
            project_id: parse_ulid("doc_comment.project_id", self.project_id)?,
            file_path: self.file_path,
            context: parse_comment_context(self.context)?,
            parent_id: self
                .parent_id
                .map(|id| parse_comment_id("doc_comment.parent_id", id))
                .transpose()?,
            author: self.author,
            body: self.body,
            start_line: self.start_line,
            end_line: self.end_line,
            quote: self.quote,
            status: parse_comment_status(self.status)?,
            sent_to: self
                .sent_to
                .map(|id| parse_ulid("doc_comment.sent_to", id))
                .transpose()?,
            sent_snapshot: self.sent_snapshot,
            created_at: self.created_at,
            updated_at: self.updated_at,
        })
    }
}

const TURN_COLUMNS: &str = "n, started_at, ended_at, start_tree, end_tree, files";

struct RawTurn {
    n: u32,
    started_at: i64,
    ended_at: Option<i64>,
    start_tree: Option<String>,
    end_tree: Option<String>,
    files: String,
}

impl RawTurn {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            n: row.get(0)?,
            started_at: row.get(1)?,
            ended_at: row.get(2)?,
            start_tree: row.get(3)?,
            end_tree: row.get(4)?,
            files: row.get(5)?,
        })
    }

    fn into_turn(self) -> Result<Turn> {
        let files =
            serde_json::from_str(&self.files).map_err(|_| corrupt("turn.files", self.files))?;
        Ok(Turn {
            n: self.n,
            started_at: self.started_at,
            ended_at: self.ended_at,
            start_tree: self.start_tree,
            end_tree: self.end_tree,
            files,
        })
    }
}

#[cfg(test)]
mod tests;
