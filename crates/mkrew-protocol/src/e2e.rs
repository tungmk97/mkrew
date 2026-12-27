//! Params and results of the E2E pane's `e2e.*` requests (spec 2026-12-26).

use serde::{Deserialize, Serialize};
use ulid::Ulid;

/// The folder a pane works on: the project's, or a task worktree's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct E2eTarget {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eRunsParams {
    #[serde(flatten)]
    pub target: E2eTarget,
    /// Only whether the harness exists: reads no report and starts no watch.
    #[serde(default)]
    pub brief: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eRunParams {
    #[serde(flatten)]
    pub target: E2eTarget,
    /// The run's folder name.
    pub run: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eFileParams {
    #[serde(flatten)]
    pub target: E2eTarget,
    pub run: String,
    /// A `.png` under `shots/`, relative to the run's folder.
    pub path: String,
    pub offset: u64,
    /// At most `FS_READ_BYTES_MAX`.
    pub len: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eStartParams {
    #[serde(flatten)]
    pub target: E2eTarget,
    /// `smoke`, `all`, features or case IDs.
    pub scope: Vec<String>,
    /// Without the harness's reset of the test data.
    #[serde(default)]
    pub keep_data: bool,
    /// Every viewport of the harness instead of its first one.
    #[serde(default)]
    pub all_viewports: bool,
    pub cols: u16,
    pub rows: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eStarted {
    pub session_id: Ulid,
}

/// Answer of `e2e.runs`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eRuns {
    /// `e2e/e2e.config.ts` exists.
    pub harness: bool,
    /// `e2e/node_modules` exists.
    pub installed: bool,
    /// The target's branch without `refs/heads/`; `None` when detached or outside git.
    pub branch: Option<String>,
    /// The target's commit, 7 characters.
    pub head: Option<String>,
    pub features: Vec<String>,
    /// Newest first.
    pub runs: Vec<E2eRunRow>,
    pub active: Option<E2eActive>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eRunRow {
    pub run: String,
    /// `passed`, `failed` or `interrupted`, as the kit wrote it.
    pub status: String,
    pub scope: Vec<String>,
    /// Unix ms; 0 when the report's time cannot be read.
    pub started_at: i64,
    pub duration_ms: u64,
    /// The kit's status words with their counts, in the kit's order.
    pub counts: Vec<(String, u32)>,
    pub branch: Option<String>,
    pub sha: Option<String>,
    pub dirty: bool,
    /// The other repositories the run tested; `branch`, `sha` and `dirty` are those of `e2e/`.
    #[serde(default)]
    pub repos: Vec<E2eRepo>,
    /// Why the report cannot be shown.
    pub problem: Option<String>,
}

/// A repository under test, as the report recorded it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eRepo {
    pub name: String,
    pub branch: Option<String>,
    pub sha: Option<String>,
    pub dirty: bool,
}

/// Answer of `e2e.env`: what a run from this target would use. No command, account or password.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eEnvironment {
    /// URLs come without user, password and query.
    pub base_url: String,
    pub repos: Vec<E2eEnvRepo>,
    pub services: Vec<E2eService>,
    /// A run resets the test data first.
    pub reset: bool,
    pub browser: String,
    pub viewports: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eEnvRepo {
    pub name: String,
    pub path: String,
    /// `None` when detached or outside git.
    #[serde(default)]
    pub branch: Option<String>,
    /// 7 characters.
    #[serde(default)]
    pub sha: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eService {
    pub name: String,
    pub path: String,
    pub ready: String,
}

/// A run Mkrew started: it goes on, or it ended without a report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eActive {
    pub session_id: Ulid,
    pub scope: Vec<String>,
    pub started_at: i64,
    /// `None` while it runs, else the terminal's last lines.
    pub ended: Option<Vec<String>>,
}

/// Answer of `e2e.run`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eRun {
    pub row: E2eRunRow,
    /// The run's folder, absolute, on the daemon's machine.
    pub dir: String,
    pub errors: Vec<String>,
    pub cases: Vec<E2eCase>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eCase {
    pub id: String,
    pub title: String,
    pub feature: String,
    pub persona: String,
    /// The kit's status word, unchanged.
    pub result: String,
    pub note: String,
    pub lines: Vec<E2eLine>,
    /// Viewport and its status word.
    pub viewports: Vec<(String, String)>,
    /// The viewport the marks of `lines` are about; `None` when the report does not say.
    pub marks_viewport: Option<String>,
    pub shots: Vec<E2eShot>,
    pub failed_step: Option<String>,
    pub error: Option<String>,
    pub trace: Option<String>,
    pub diagnostics: Vec<String>,
    /// The spec file relative to the workspace, when it exists.
    pub spec: Option<String>,
    /// The feature's case file when it is not `e2e/cases/<feature>.yaml`: the kit reads
    /// `.yml` too.
    #[serde(default)]
    pub cases_file: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eLine {
    pub text: String,
    pub mark: E2eMark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum E2eMark {
    Passed,
    Failed,
    NotChecked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct E2eShot {
    pub viewport: String,
    /// The expected line it proves, from 1; `None` for another screenshot.
    pub line: Option<u32>,
    pub path: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::message::{Event, Message, Request};
    use serde_json::json;

    fn target() -> E2eTarget {
        E2eTarget {
            project_id: Ulid::from_parts(1_700_000_000_000, 1),
            worktree_task_id: None,
        }
    }

    #[test]
    fn every_e2e_request_has_its_wire_name() {
        let target = target();
        let requests = [
            (
                Request::E2eRuns(E2eRunsParams {
                    target,
                    brief: true,
                }),
                "e2e.runs",
            ),
            (
                Request::E2eRun(E2eRunParams {
                    target,
                    run: "r".into(),
                }),
                "e2e.run",
            ),
            (
                Request::E2eFile(E2eFileParams {
                    target,
                    run: "r".into(),
                    path: "shots/a.png".into(),
                    offset: 0,
                    len: 8,
                }),
                "e2e.file",
            ),
            (
                Request::E2eStart(E2eStartParams {
                    target,
                    scope: vec!["smoke".into()],
                    keep_data: true,
                    all_viewports: false,
                    cols: 120,
                    rows: 30,
                }),
                "e2e.start",
            ),
            (Request::E2eEnv(target), "e2e.env"),
            (Request::E2eStop(target), "e2e.stop"),
            (Request::E2eRelease(target), "e2e.release"),
        ];
        for (request, method) in requests {
            assert!(request.is_e2e(), "{method}");
            let message = Message::Request { id: 7, request };
            let value = serde_json::to_value(&message).unwrap();
            assert_eq!(value["method"], method);
            // Flattened: the target's fields are the params' own.
            assert_eq!(value["params"]["project_id"], json!(target.project_id));
            assert_eq!(serde_json::from_value::<Message>(value).unwrap(), message);
        }
        assert!(!Request::DaemonStatus.is_e2e());
    }

    #[test]
    fn the_changed_event_names_its_target() {
        let event = Event::E2eChanged(target());
        assert!(event.is_e2e());
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value["event"], "e2e.changed");
        assert_eq!(serde_json::from_value::<Event>(value).unwrap(), event);
    }
}
