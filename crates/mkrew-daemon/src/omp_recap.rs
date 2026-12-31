//! The newest recap omp wrote for a session (ADR 0105): `session_recaps` of
//! `<omp root>/history.db`, opened with `SQLITE_OPEN_READ_ONLY`. On a WAL database SQLite may
//! create `history.db-wal` / `-shm` beside it when no omp process holds it; omp tolerates them.
//! Anything unexpected (no file, no table, another shape, a lock that does not clear in time)
//! is no recap, never an error.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use mkrew_core::profile::UsageFormat;
use mkrew_protocol::Recap;
use rusqlite::{Connection, OpenFlags, OptionalExtension};

/// How long a locked database is waited for.
const BUSY: Duration = Duration::from_millis(200);

/// Change time and size of `history.db` and of its `-wal`.
type Stamp = [Option<(SystemTime, u64)>; 2];

fn stamp(root: &Path) -> Stamp {
    ["history.db", "history.db-wal"].map(|name| {
        let meta = std::fs::metadata(root.join(name)).ok()?;
        Some((meta.modified().ok()?, meta.len()))
    })
}

/// The recaps read so far by native session id, each with the files' [`Stamp`] of that read.
#[derive(Default)]
pub struct Cache(Mutex<HashMap<String, (Stamp, Option<Recap>)>>);

impl Cache {
    /// The newest recap of the omp session `native` in `root`'s `history.db`; `None` for the
    /// other agents' formats and for anything missing or unreadable (logged at `debug`). The
    /// database is queried only when it or its `-wal` changed.
    pub fn latest(&self, format: &UsageFormat, root: &Path, native: &str) -> Option<Recap> {
        if !matches!(format, UsageFormat::OmpJsonl) {
            return None;
        }
        // Taken before the query: a write during it is read at the next poll.
        let now = stamp(root);
        let seen = || self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((_, recap)) = seen().get(native).filter(|(then, _)| *then == now) {
            return recap.clone();
        }
        match query(&root.join("history.db"), native) {
            Ok(recap) => {
                seen().insert(native.to_owned(), (now, recap.clone()));
                recap
            }
            Err(error) => {
                // Not kept: a lock clears without the files changing.
                tracing::debug!("omp recap not read: {error}");
                None
            }
        }
    }
}

fn query(path: &Path, native: &str) -> rusqlite::Result<Option<Recap>> {
    if !path.is_file() {
        return Ok(None);
    }
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.busy_timeout(BUSY)?;
    db.query_row(
        "SELECT recap, created_at FROM session_recaps WHERE session_id = ?1 \
         ORDER BY created_at DESC LIMIT 1",
        [native],
        |row| {
            Ok(Recap {
                text: row.get(0)?,
                at: row.get(1)?,
            })
        },
    )
    .optional()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn omp() -> UsageFormat {
        UsageFormat::OmpJsonl
    }

    fn latest(format: &UsageFormat, root: &Path, native: &str) -> Option<Recap> {
        Cache::default().latest(format, root, native)
    }

    #[test]
    fn the_recap_is_queried_again_only_when_the_database_or_its_wal_changed() {
        let dir = tempfile::tempdir().unwrap();
        history(dir.path(), &[("s1", 100, "old")]);
        let path = dir.path().join("history.db");
        let cache = Cache::default();
        let text = || cache.latest(&omp(), dir.path(), "s1").map(|r| r.text);
        assert_eq!(text().as_deref(), Some("old"));

        // Same size and time: the file is not read again.
        let at = std::fs::metadata(&path).unwrap().modified().unwrap();
        let touch = |at| {
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(at).unwrap();
        };
        let db = Connection::open(&path).unwrap();
        db.execute("UPDATE session_recaps SET recap = 'new'", [])
            .unwrap();
        drop(db);
        touch(at);
        assert_eq!(text().as_deref(), Some("old"));
        touch(at + Duration::from_secs(1));
        assert_eq!(text().as_deref(), Some("new"));

        // omp writes in WAL mode: only `history.db-wal` changes until a checkpoint.
        let db = Connection::open(&path).unwrap();
        db.pragma_update(None, "journal_mode", "WAL").unwrap();
        assert_eq!(text().as_deref(), Some("new"));
        db.execute("UPDATE session_recaps SET recap = 'in the wal'", [])
            .unwrap();
        assert_eq!(text().as_deref(), Some("in the wal"));
    }

    /// A `history.db` in `dir` with omp's table and `rows` (session, created_at, recap).
    fn history(dir: &Path, rows: &[(&str, i64, &str)]) {
        let db = Connection::open(dir.join("history.db")).unwrap();
        db.execute(
            "CREATE TABLE session_recaps (session_id TEXT, cwd TEXT, created_at INTEGER, recap TEXT)",
            [],
        )
        .unwrap();
        for (session, at, recap) in rows {
            db.execute(
                "INSERT INTO session_recaps (session_id, cwd, created_at, recap) VALUES (?1, 'c', ?2, ?3)",
                rusqlite::params![session, at, recap],
            )
            .unwrap();
        }
    }

    #[test]
    fn the_newest_recap_of_the_session_wins() {
        let dir = tempfile::tempdir().unwrap();
        history(
            dir.path(),
            &[("s1", 100, "old"), ("s1", 200, "new"), ("s2", 300, "other")],
        );
        assert_eq!(
            latest(&omp(), dir.path(), "s1"),
            Some(Recap {
                text: "new".into(),
                at: 200
            })
        );
        assert_eq!(latest(&omp(), dir.path(), "unknown"), None);
    }

    #[test]
    fn no_file_no_table_or_another_shape_is_no_recap() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(latest(&omp(), dir.path(), "s1"), None, "no file");
        let db = Connection::open(dir.path().join("history.db")).unwrap();
        db.execute("CREATE TABLE other (x TEXT)", []).unwrap();
        drop(db);
        assert_eq!(latest(&omp(), dir.path(), "s1"), None, "no table");
    }

    #[test]
    fn a_foreign_history_db_gives_no_recap() {
        let dir = tempfile::tempdir().unwrap();
        // The table exists with other columns: the query fails, the answer is None.
        let db = Connection::open(dir.path().join("history.db")).unwrap();
        db.execute("CREATE TABLE session_recaps (id INTEGER, body BLOB)", [])
            .unwrap();
        drop(db);
        assert_eq!(latest(&omp(), dir.path(), "s1"), None, "another shape");
        // Not a database at all.
        std::fs::write(dir.path().join("history.db"), b"not sqlite").unwrap();
        assert_eq!(latest(&omp(), dir.path(), "s1"), None, "garbage file");
    }

    #[test]
    fn other_agents_never_have_a_recap() {
        let dir = tempfile::tempdir().unwrap();
        history(dir.path(), &[("s1", 100, "recap")]);
        for format in [UsageFormat::ClaudeJsonl, UsageFormat::CodexJsonl] {
            assert_eq!(latest(&format, dir.path(), "s1"), None, "{format:?}");
        }
    }
}
