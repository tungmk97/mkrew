//! Security scans and their findings (SPEC §20Q, ADR 0137).

use std::collections::HashMap;

use mkrew_protocol::security::{
    Confidence, Detail, Finding, Fix, FixState, Handling, Impact, ImpactReport, Place, Scan,
    Severity,
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::{Result, Store, StoreError, corrupt, parse_ulid};

/// Scans kept for the workspace folder and for each task.
const KEEP_SCANS: u32 = 20;
/// Base commits remembered per workspace.
const KEEP_BASES: u32 = 20;

const COLUMNS: &str = "f.id, f.project_id, f.detail, f.severity, f.rated, f.impact, f.handling,
    f.ignore_reason, f.confidence, f.first_seen, f.last_seen, f.code, f.ignored_advisories";

/// A finding as one scan saw it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub fingerprint: String,
    pub detail: Detail,
    pub severity: Severity,
    pub rated: bool,
    /// The estimate from version numbers; `NotAssessed` without one.
    pub impact: Impact,
    pub code: Option<String>,
    pub place: Place,
    pub new_in_branch: Option<bool>,
}

struct Stored {
    finding: Finding,
    code: Option<String>,
    ignored_advisories: Vec<String>,
}

// Strings, numbers and enums always serialize.
#[allow(clippy::expect_used)]
fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("plain data serializes")
}

fn from_json<T: DeserializeOwned>(column: &'static str, text: String) -> Result<T> {
    serde_json::from_str(&text).map_err(|_| corrupt(column, text))
}

/// The word of a unit enum, as on the wire.
fn word<T: Serialize>(value: &T) -> String {
    json(value).trim_matches('"').to_owned()
}

fn from_word<T: DeserializeOwned>(column: &'static str, text: String) -> Result<T> {
    serde_json::from_value(text.clone().into()).map_err(|_| corrupt(column, text))
}

/// Reads [`COLUMNS`], then `path, start_line, end_line, is_new`.
fn stored(row: &Row<'_>) -> Result<Stored> {
    let text = |i: usize| row.get::<_, String>(i);
    Ok(Stored {
        finding: Finding {
            id: parse_ulid("security_finding.id", text(0)?)?,
            project_id: parse_ulid("security_finding.project_id", text(1)?)?,
            detail: from_json("security_finding.detail", text(2)?)?,
            severity: from_word("security_finding.severity", text(3)?)?,
            rated: row.get(4)?,
            impact: from_json("security_finding.impact", text(5)?)?,
            handling: from_word("security_finding.handling", text(6)?)?,
            ignore_reason: row.get(7)?,
            confidence: from_word("security_finding.confidence", text(8)?)?,
            first_seen: row.get(9)?,
            last_seen: row.get(10)?,
            place: Place {
                path: row.get(13)?,
                start_line: row.get(14)?,
                end_line: row.get(15)?,
            },
            new_in_branch: row.get(16)?,
            fix: None,
        },
        code: row.get(11)?,
        ignored_advisories: from_json("security_finding.ignored_advisories", text(12)?)?,
    })
}

fn all(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Stored>> {
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt.query(args)?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        found.push(stored(row)?);
    }
    Ok(found)
}

fn one(conn: &Connection, filter: &str, args: impl rusqlite::Params) -> Result<Option<Stored>> {
    let sql = format!(
        "SELECT {COLUMNS}, f.path, f.start_line, f.end_line, f.is_new
         FROM security_finding f WHERE {filter}"
    );
    Ok(all(conn, &sql, args)?.pop())
}

fn advisories(detail: &Detail) -> Vec<&str> {
    match detail {
        Detail::Dependency { advisories, .. } => advisories.iter().map(|a| a.id.as_str()).collect(),
        Detail::Source { .. } | Detail::Secret { .. } => Vec::new(),
    }
}

fn target(detail: &Detail) -> Option<&str> {
    match detail {
        Detail::Dependency { target, .. } => target.as_deref(),
        Detail::Source { .. } | Detail::Secret { .. } => None,
    }
}

/// What a scan makes of a known finding: of the workspace when it is saved, of a task when it is
/// listed.
fn seen_again(old: Stored, seen: &Seen, now: i64) -> Finding {
    let mut f = old.finding;
    let new_advisory = || {
        advisories(&seen.detail)
            .iter()
            .any(|id| !old.ignored_advisories.iter().any(|known| known == id))
    };
    if f.handling == Handling::Fixed || (f.handling == Handling::Ignored && new_advisory()) {
        f.handling = Handling::Open;
        f.ignore_reason = None;
    }
    let code_changed = old.code != seen.code;
    if code_changed {
        f.confidence = Confidence::Suspected;
    }
    // A report about other code or another version says nothing about this fix.
    if code_changed
        || target(&f.detail) != target(&seen.detail)
        || f.impact.impact == Impact::NotAssessed
    {
        f.impact = ImpactReport::estimated(seen.impact);
    }
    f.detail = seen.detail.clone();
    f.severity = seen.severity;
    f.rated = seen.rated;
    f.place = seen.place.clone();
    f.new_in_branch = seen.new_in_branch;
    f.last_seen = now;
    f
}

fn first_seen(project_id: Ulid, seen: &Seen, now: i64) -> Finding {
    Finding {
        id: Ulid::new(),
        project_id,
        detail: seen.detail.clone(),
        severity: seen.severity,
        rated: seen.rated,
        impact: ImpactReport::estimated(seen.impact),
        handling: Handling::Open,
        ignore_reason: None,
        confidence: Confidence::Suspected,
        place: seen.place.clone(),
        new_in_branch: seen.new_in_branch,
        first_seen: now,
        last_seen: now,
        fix: None,
    }
}

impl Store {
    /// Saves a finished scan in one transaction. `fixed` are the open findings it proves gone.
    /// A scan of a task's worktree never changes the findings of the workspace.
    pub fn save_security_scan(&self, scan: &Scan, seen: &[Seen], fixed: &[Ulid]) -> Result<()> {
        let now = scan.ended_at.unwrap_or(scan.started_at);
        let project = scan.project_id.to_string();
        let task = scan.task_id.map(|id| id.to_string());
        let workspace = task.is_none();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO security_scan (id, project_id, task_id, started_at, detail)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                scan.id.to_string(),
                project,
                task,
                scan.started_at,
                json(scan)
            ],
        )?;
        let mut present = Vec::with_capacity(seen.len());
        for s in seen {
            let known = one(
                &tx,
                "f.project_id = ?1 AND f.fingerprint = ?2",
                params![project, s.fingerprint],
            )?;
            let id = match known {
                Some(old) if !workspace => old.finding.id,
                Some(old) => {
                    // It came back: the fix before says nothing about it.
                    if old.finding.handling == Handling::Fixed {
                        tx.execute(
                            "DELETE FROM security_fix WHERE finding_id = ?1",
                            [old.finding.id.to_string()],
                        )?;
                    }
                    let f = seen_again(old, s, now);
                    write(&tx, &f, s, true)?;
                    f.id
                }
                None => {
                    let f = first_seen(scan.project_id, s, now);
                    write(&tx, &f, s, workspace)?;
                    f.id
                }
            };
            if !workspace {
                tx.execute(
                    "INSERT OR REPLACE INTO security_occurrence
                        (scan_id, finding_id, seen) VALUES (?1, ?2, ?3)",
                    params![scan.id.to_string(), id.to_string(), json(s)],
                )?;
            }
            present.push(id);
        }
        // A finding that is neither seen nor proven gone keeps the state of its fix.
        let judged = (present.iter().map(|id| (id, FixState::StillThere)))
            .chain(fixed.iter().map(|id| (id, FixState::Fixed)));
        for (id, state) in judged {
            let (id, state) = (id.to_string(), word(&state));
            if let Some(task) = &task {
                tx.execute(
                    "UPDATE security_fix SET state = ?3 WHERE finding_id = ?1 AND task_id = ?2",
                    params![id, task, state],
                )?;
            } else {
                // The code of a task with a worktree is not in this folder yet.
                tx.execute(
                    "UPDATE security_fix SET state = ?2 WHERE finding_id = ?1 AND started_at < ?3
                     AND task_id IN (SELECT id FROM task WHERE worktree_path IS NULL)",
                    params![id, state, scan.started_at],
                )?;
            }
        }
        if workspace {
            for id in fixed {
                tx.execute(
                    "UPDATE security_finding SET handling = 'fixed'
                     WHERE id = ?1 AND project_id = ?2 AND handling = 'open'",
                    params![id.to_string(), project],
                )?;
            }
        }
        tx.execute(
            "DELETE FROM security_scan WHERE project_id = ?1 AND task_id IS ?2 AND id NOT IN (
                SELECT id FROM security_scan WHERE project_id = ?1 AND task_id IS ?2
                ORDER BY started_at DESC, id DESC LIMIT ?3)",
            params![project, task, KEEP_SCANS],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The newest scan of the workspace folder, or of a task's worktree.
    pub fn last_security_scan(&self, project: Ulid, task: Option<Ulid>) -> Result<Option<Scan>> {
        let text = (self.conn)
            .query_row(
                "SELECT detail FROM security_scan WHERE project_id = ?1 AND task_id IS ?2
                 ORDER BY started_at DESC, id DESC LIMIT 1",
                params![project.to_string(), task.map(|id| id.to_string())],
                |r| r.get(0),
            )
            .optional()?;
        text.map(|t| from_json("security_scan.detail", t))
            .transpose()
    }

    /// Every finding of the workspace in any state, or what the task's newest scan saw.
    pub fn security_findings(&self, project: Ulid, task: Option<Ulid>) -> Result<Vec<Finding>> {
        let Some(task) = task else {
            let sql = format!(
                "SELECT {COLUMNS}, f.path, f.start_line, f.end_line, f.is_new
                 FROM security_finding f WHERE f.project_id = ?1 AND f.workspace
                 ORDER BY f.path, f.start_line, f.id"
            );
            let found = all(&self.conn, &sql, [project.to_string()])?;
            let mut fixes = self.security_fixes(project)?;
            return Ok((found.into_iter())
                .map(|s| Finding {
                    fix: fixes.remove(&s.finding.id),
                    ..s.finding
                })
                .collect());
        };
        let Some(scan) = self.last_security_scan(project, Some(task))? else {
            return Ok(Vec::new());
        };
        let now = scan.ended_at.unwrap_or(scan.started_at);
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {COLUMNS}, f.path, f.start_line, f.end_line, f.is_new, o.seen
             FROM security_occurrence o JOIN security_finding f ON f.id = o.finding_id
             WHERE o.scan_id = ?1"
        ))?;
        let mut rows = stmt.query([scan.id.to_string()])?;
        let mut found = Vec::new();
        while let Some(row) = rows.next()? {
            let seen: Seen = from_json("security_occurrence.seen", row.get(17)?)?;
            // Not the row alone: "fixed" there is about the code of the workspace.
            found.push(seen_again(stored(row)?, &seen, now));
        }
        found.sort_by(|a, b| {
            let key = |f: &Finding| (f.place.start_line, f.id);
            (a.place.path.cmp(&b.place.path)).then_with(|| key(a).cmp(&key(b)))
        });
        Ok(found)
    }

    /// Links `findings` to the task that fixes them. Replaces an older fix.
    pub fn start_security_fix(&self, task: Ulid, findings: &[Ulid], now: i64) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        for id in findings {
            tx.execute(
                "INSERT OR REPLACE INTO security_fix (finding_id, task_id, started_at, state)
                 VALUES (?1, ?2, ?3, ?4)",
                params![
                    id.to_string(),
                    task.to_string(),
                    now,
                    word(&FixState::Unchecked)
                ],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// The code of `task` changed: what the last scan said about it counts no more.
    pub fn uncheck_security_fix(&self, task: Ulid) -> Result<()> {
        self.conn.execute(
            "UPDATE security_fix SET state = ?2 WHERE task_id = ?1",
            params![task.to_string(), word(&FixState::Unchecked)],
        )?;
        Ok(())
    }

    pub fn is_security_fix(&self, task: Ulid) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM security_fix WHERE task_id = ?1)",
            [task.to_string()],
            |r| r.get(0),
        )?)
    }

    /// The newest fix of each finding of the workspace.
    fn security_fixes(&self, project: Ulid) -> Result<HashMap<Ulid, Fix>> {
        let mut stmt = self.conn.prepare(
            "SELECT x.finding_id, x.task_id, x.state
             FROM security_fix x JOIN security_finding f ON f.id = x.finding_id
             WHERE f.project_id = ?1",
        )?;
        let mut rows = stmt.query([project.to_string()])?;
        // One task often fixes several findings.
        let mut added: HashMap<Ulid, Vec<Place>> = HashMap::new();
        let mut fixes = HashMap::new();
        while let Some(row) = rows.next()? {
            let finding = parse_ulid("security_fix.finding_id", row.get(0)?)?;
            let task_id = parse_ulid("security_fix.task_id", row.get(1)?)?;
            let state = from_word("security_fix.state", row.get(2)?)?;
            let places = match added.get(&task_id) {
                Some(places) => places.clone(),
                None => {
                    let places = self.added_in(task_id)?;
                    added.insert(task_id, places.clone());
                    places
                }
            };
            let fix = Fix {
                task_id,
                state,
                added: places,
            };
            fixes.insert(finding, fix);
        }
        Ok(fixes)
    }

    /// Problems of the task's newest scan that no scan of the workspace has seen.
    fn added_in(&self, task: Ulid) -> Result<Vec<Place>> {
        let mut stmt = self.conn.prepare(
            "SELECT o.seen FROM security_occurrence o
             JOIN security_finding f ON f.id = o.finding_id
             WHERE NOT f.workspace AND o.scan_id = (
                SELECT id FROM security_scan WHERE task_id = ?1
                ORDER BY started_at DESC, id DESC LIMIT 1)
             ORDER BY f.path, f.start_line",
        )?;
        let rows = stmt.query_map([task.to_string()], |r| r.get::<_, String>(0))?;
        rows.map(|text| {
            let seen: Seen = from_json("security_occurrence.seen", text?)?;
            Ok(seen.place)
        })
        .collect()
    }

    /// The open findings of the workspace with their fingerprints.
    pub fn open_security_findings(&self, project: Ulid) -> Result<Vec<(String, Finding)>> {
        let mut stmt = self.conn.prepare(
            "SELECT fingerprint, id FROM security_finding
             WHERE project_id = ?1 AND workspace AND handling = 'open'",
        )?;
        let rows = stmt.query_map([project.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.map(|row| {
            let (fingerprint, id): (String, String) = row?;
            let id = parse_ulid("security_finding.id", id)?;
            Ok((fingerprint, self.security_finding(id)?))
        })
        .collect()
    }

    pub fn security_finding(&self, id: Ulid) -> Result<Finding> {
        let found = one(&self.conn, "f.id = ?1", [id.to_string()])?;
        Ok(found.ok_or(StoreError::FindingNotFound(id))?.finding)
    }

    /// The finding as the list of `task` shows it; `None` = the list of the workspace.
    pub fn listed_finding(&self, id: Ulid, task: Option<Ulid>) -> Result<Finding> {
        let known = self.security_finding(id)?;
        if task.is_none() {
            return Ok(known);
        }
        let listed = self.security_findings(known.project_id, task)?;
        let found = listed.into_iter().find(|f| f.id == id);
        found.ok_or(StoreError::FindingNotFound(id))
    }

    /// `reason` is the user's; the advisories in the list of `task` are what the user accepts.
    pub fn ignore_finding(&self, id: Ulid, task: Option<Ulid>, reason: &str) -> Result<Finding> {
        let f = self.listed_finding(id, task)?;
        self.conn.execute(
            "UPDATE security_finding SET handling = 'ignored', ignore_reason = ?2,
                ignored_advisories = ?3 WHERE id = ?1",
            params![id.to_string(), reason, json(&advisories(&f.detail))],
        )?;
        self.listed_finding(id, task)
    }

    pub fn reopen_finding(&self, id: Ulid, task: Option<Ulid>) -> Result<Finding> {
        self.listed_finding(id, task)?;
        self.conn.execute(
            "UPDATE security_finding SET handling = 'open', ignore_reason = NULL WHERE id = ?1",
            [id.to_string()],
        )?;
        self.listed_finding(id, task)
    }

    /// The fingerprints of a base commit; `key` names repo, commit, scanner and rules.
    pub fn security_base(&self, project: Ulid, key: &str) -> Result<Option<Vec<String>>> {
        let text = (self.conn)
            .query_row(
                "SELECT fingerprints FROM security_base WHERE project_id = ?1 AND key = ?2",
                params![project.to_string(), key],
                |r| r.get(0),
            )
            .optional()?;
        text.map(|t| from_json("security_base.fingerprints", t))
            .transpose()
    }

    pub fn save_security_base(
        &self,
        project: Ulid,
        key: &str,
        fingerprints: &[String],
        now: i64,
    ) -> Result<()> {
        let project = project.to_string();
        self.conn.execute(
            "INSERT OR REPLACE INTO security_base (project_id, key, fingerprints, used_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![project, key, json(&fingerprints), now],
        )?;
        self.conn.execute(
            "DELETE FROM security_base WHERE project_id = ?1 AND key NOT IN (
                SELECT key FROM security_base WHERE project_id = ?1
                ORDER BY used_at DESC, key LIMIT ?2)",
            params![project, KEEP_BASES],
        )?;
        Ok(())
    }
}

/// Inserts or updates the row of `f`. `ignored_advisories` keeps its value.
fn write(conn: &Connection, f: &Finding, seen: &Seen, workspace: bool) -> Result<()> {
    conn.execute(
        "INSERT INTO security_finding (id, project_id, fingerprint, workspace, detail, severity,
            rated, impact, handling, ignore_reason, confidence, code, path, start_line, end_line,
            is_new, first_seen, last_seen)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
         ON CONFLICT (id) DO UPDATE SET workspace = ?4, detail = ?5, severity = ?6, rated = ?7,
            impact = ?8, handling = ?9, ignore_reason = ?10, confidence = ?11, code = ?12,
            path = ?13, start_line = ?14, end_line = ?15, is_new = ?16, last_seen = ?18",
        params![
            f.id.to_string(),
            f.project_id.to_string(),
            seen.fingerprint,
            workspace,
            json(&f.detail),
            word(&f.severity),
            f.rated,
            json(&f.impact),
            word(&f.handling),
            f.ignore_reason,
            word(&f.confidence),
            seen.code,
            f.place.path,
            f.place.start_line,
            f.place.end_line,
            f.new_in_branch,
            f.first_seen,
            f.last_seen
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
