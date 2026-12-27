//! What Agent Review keeps (spec 2026-12-26 section 12): facts of transcripts, never their
//! text, and what the user did about a finding.

use mkrew_protocol::agent_review::{Answer, Group, ScanInfo, Scope, State};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::{Result, Store, corrupt};

/// The facts of one transcript, with what tells that it changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewFile {
    pub path: String,
    pub bytes: i64,
    /// Modification time, unix ms.
    pub modified: i64,
    /// The version of the rules that made the facts.
    pub rules: u32,
    /// The transcript format (`omp_jsonl`, …).
    pub format: String,
    /// The main transcript's file name without its extension.
    pub session: String,
    pub agent: Option<String>,
    /// Last activity, unix ms.
    pub end_at: i64,
    /// JSON of `mkrew_core`'s `FileFacts`.
    pub facts: String,
}

/// A finding the user or an agent dealt with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedFinding {
    pub group: Group,
    pub scope: Scope,
    /// Never `Suggested`: that is `Open` with an answer.
    pub state: State,
    pub applied_at: Option<i64>,
    /// The document of a heavy file finding when it was applied.
    pub file: Option<String>,
    pub answer: Option<Answer>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewProject {
    pub folder: String,
    pub excerpts: bool,
    pub verify: Vec<String>,
}

/// An enum value as its JSON string without quotes, or JSON for anything else.
fn text<T: Serialize>(value: &T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(text)) => text,
        Ok(other) => other.to_string(),
        Err(_) => String::new(),
    }
}

fn parse<T: DeserializeOwned>(column: &'static str, value: String) -> Result<T> {
    serde_json::from_value(serde_json::Value::String(value.clone()))
        .or_else(|_| serde_json::from_str(&value))
        .map_err(|_| corrupt(column, value))
}

impl Store {
    pub fn review_files(&self) -> Result<Vec<ReviewFile>> {
        let mut stmt = self.conn.prepare(
            "SELECT path, bytes, modified, rules, format, session, agent, end_at, facts
             FROM agent_review_file ORDER BY path",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(ReviewFile {
                path: row.get(0)?,
                bytes: row.get(1)?,
                modified: row.get(2)?,
                rules: row.get(3)?,
                format: row.get(4)?,
                session: row.get(5)?,
                agent: row.get(6)?,
                end_at: row.get(7)?,
                facts: row.get(8)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Saves a finished scan in one step, so a cancelled one leaves the old facts whole, and
    /// forgets sessions that ended before `keep_from`.
    pub fn save_review_scan(
        &mut self,
        files: &[ReviewFile],
        scan: &ScanInfo,
        keep_from: i64,
    ) -> Result<()> {
        let tx = self.conn.transaction()?;
        for file in files {
            tx.execute(
                "INSERT OR REPLACE INTO agent_review_file
                 (path, bytes, modified, rules, format, session, agent, end_at, facts)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    file.path,
                    file.bytes,
                    file.modified,
                    file.rules,
                    file.format,
                    file.session,
                    file.agent,
                    file.end_at,
                    file.facts
                ],
            )?;
        }
        tx.execute(
            "DELETE FROM agent_review_file WHERE end_at < ?1",
            [keep_from],
        )?;
        tx.execute(
            "INSERT OR REPLACE INTO agent_review_scan (id, info) VALUES (1, ?1)",
            [text(scan)],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn review_scan(&self) -> Result<Option<ScanInfo>> {
        self.conn
            .query_row(
                "SELECT info FROM agent_review_scan WHERE id = 1",
                [],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .map(|info| parse("agent_review_scan.info", info))
            .transpose()
    }

    pub fn review_findings(&self) -> Result<Vec<SavedFinding>> {
        let mut stmt = self.conn.prepare(
            "SELECT kind, scope, state, applied_at, file, answer FROM agent_review_finding",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get::<_, Option<String>>(5)?,
            ))
        })?;
        let mut found = Vec::new();
        for row in rows {
            let (group, scope, state, applied_at, file, answer) = row?;
            // A group that a later version dropped is skipped, not an error.
            let Ok(group) = parse("agent_review_finding.kind", group) else {
                continue;
            };
            found.push(SavedFinding {
                group,
                scope: parse("agent_review_finding.scope", scope)?,
                state: parse("agent_review_finding.state", state)?,
                applied_at,
                file,
                answer: answer
                    .map(|answer| parse("agent_review_finding.answer", answer))
                    .transpose()?,
            });
        }
        Ok(found)
    }

    pub fn save_review_finding(&self, finding: &SavedFinding) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO agent_review_finding
             (kind, scope, state, applied_at, file, answer) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                text(&finding.group),
                text(&finding.scope),
                text(&finding.state),
                finding.applied_at,
                finding.file,
                finding.answer.as_ref().map(text)
            ],
        )?;
        Ok(())
    }

    pub fn review_projects(&self) -> Result<Vec<ReviewProject>> {
        let mut stmt = self
            .conn
            .prepare("SELECT folder, excerpts, verify FROM agent_review_project ORDER BY folder")?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get::<_, String>(2)?))
        })?;
        rows.map(|row| {
            let (folder, excerpts, verify) = row?;
            Ok(ReviewProject {
                folder,
                excerpts,
                verify: parse("agent_review_project.verify", verify)?,
            })
        })
        .collect()
    }

    /// Saves the settings of a project and forgets the facts of `stale` transcripts, which were
    /// made with other verify commands.
    pub fn save_review_project(&mut self, project: &ReviewProject, stale: &[String]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT OR REPLACE INTO agent_review_project (folder, excerpts, verify)
             VALUES (?1, ?2, ?3)",
            params![project.folder, project.excerpts, text(&project.verify)],
        )?;
        for path in stale {
            tx.execute("DELETE FROM agent_review_file WHERE path = ?1", [path])?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn clear_review(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        for table in ["file", "scan", "finding", "project"] {
            tx.execute(&format!("DELETE FROM agent_review_{table}"), [])?;
        }
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::agent_review::Verdict;

    use super::*;

    fn store() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("m.db")).unwrap();
        (dir, store)
    }

    fn file(path: &str, end_at: i64) -> ReviewFile {
        ReviewFile {
            path: path.into(),
            bytes: 1,
            modified: 2,
            rules: 1,
            format: "omp_jsonl".into(),
            session: "s".into(),
            agent: Some("Impl".into()),
            end_at,
            facts: "{}".into(),
        }
    }

    const SCAN: ScanInfo = ScanInfo {
        at: 9,
        days: 14,
        files: 2,
        read: 1,
        unreadable: 0,
    };

    #[test]
    fn a_scan_replaces_changed_files_and_forgets_old_ones() {
        let (_dir, mut store) = store();
        assert_eq!(store.review_scan().unwrap(), None);
        store
            .save_review_scan(&[file("a", 5), file("b", 50)], &SCAN, 0)
            .unwrap();
        let newer = ReviewFile {
            bytes: 7,
            ..file("b", 60)
        };
        store
            .save_review_scan(std::slice::from_ref(&newer), &SCAN, 10)
            .unwrap();
        assert_eq!(store.review_files().unwrap(), [newer]);
        assert_eq!(store.review_scan().unwrap(), Some(SCAN));
    }

    #[test]
    fn findings_and_projects_come_back_and_can_be_cleared() {
        let (_dir, mut store) = store();
        let mut finding = SavedFinding {
            group: Group::HeavyFiles,
            scope: Scope::Project("C:/repo".into()),
            state: State::Applied,
            applied_at: Some(4),
            file: Some("P.md".into()),
            answer: Some(Answer {
                verdict: Verdict::Real,
                reason: "r".into(),
                target: None,
                change: "\"quoted\"".into(),
            }),
        };
        store.save_review_finding(&finding).unwrap();
        finding.state = State::Dismissed;
        store.save_review_finding(&finding).unwrap();
        let all = SavedFinding {
            scope: Scope::All,
            answer: None,
            ..finding.clone()
        };
        store.save_review_finding(&all).unwrap();
        let mut found = store.review_findings().unwrap();
        found.sort_by_key(|f| f.scope.clone());
        assert_eq!(found, [finding, all]);

        store.save_review_scan(&[file("a", 5)], &SCAN, 0).unwrap();
        let project = ReviewProject {
            folder: "C:/repo".into(),
            excerpts: true,
            verify: vec!["sh verify.sh".into()],
        };
        store.save_review_project(&project, &["a".into()]).unwrap();
        assert_eq!(store.review_projects().unwrap(), [project]);
        assert!(store.review_files().unwrap().is_empty());

        store.clear_review().unwrap();
        assert!(store.review_findings().unwrap().is_empty());
        assert!(store.review_projects().unwrap().is_empty());
        assert_eq!(store.review_scan().unwrap(), None);
    }
}
