//! Retention (SPEC §8, ADR 0060): the log files of sessions that ended more than
//! [`attachment::KEEP_MS`] ago and that no tab shows, and older `files_changed`, `hook` and
//! `edited` events, are deleted. Session rows, turns and `usage` stay (resume, usage totals).
//! Saved states of database panes that no tab shows are deleted too, and so are all but the
//! newest [`KEEP_RUNS`] runs of each schedule (ADR 0127).

use std::collections::HashSet;
use std::ops::Deref;
use std::path::Path;

use mkrew_core::schedule::KEEP_RUNS;
use mkrew_store::{Store, StoreError};
use ulid::Ulid;

use crate::forge::{diff, sync};
use crate::git::GitBackend;
use crate::{attachment, server::replace_session, session_log, tabs::layout_db_panes};

/// Event kinds pruned by age. `usage` is not: usage totals read every row (`since` = 0).
pub const PRUNED_EVENT_KINDS: [&str; 3] = ["files_changed", "hook", "edited"];

/// What one run deleted.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Purged {
    pub log_files: usize,
    pub events: usize,
    /// `db_pane` rows that no saved layout shows (the pane was closed or its tab deleted).
    pub db_panes: usize,
    pub schedule_runs: usize,
    /// Closed pull requests without an unsent review.
    pub prs: usize,
}

/// One retention pass at `now_ms`. A file that cannot be deleted is logged and retried next
/// time.
// ponytail: one fixed window (7 days, shared with attachments) and no total-size cap; add a
// `[storage]` setting or a cap if users need longer history or still run out of disk.
pub fn run(store: &Store, sessions_dir: &Path, now_ms: i64) -> Result<Purged, StoreError> {
    let before = now_ms - attachment::KEEP_MS;
    let ended = store.sessions_ended_before(before)?;
    let shown = shown_in_tabs(store, &ended)?;
    let mut purged = Purged::default();
    for id in ended.iter().filter(|id| !shown.contains(id)) {
        for file in session_log::files(&session_log::path(sessions_dir, id)) {
            match std::fs::remove_file(&file) {
                Ok(()) => purged.log_files += 1,
                Err(e) => tracing::warn!(file = %file.display(), "session log not deleted: {e}"),
            }
        }
    }
    purged.events = store.prune_session_events(before, &PRUNED_EVENT_KINDS)?;
    purged.db_panes = prune_db_panes(store)?;
    purged.schedule_runs = store.prune_schedule_runs(KEEP_RUNS)?;
    purged.prs = store.prune_prs(before)?;
    Ok(purged)
}

const PR_REFS: &str = "refs/mkrew/pr/";

/// Deletes, in the repositories of all projects, the refs under `refs/mkrew/pr/` of pull
/// requests that are not cached any more. It runs git and takes the store only between the
/// calls; what fails is tried again by the next run.
pub fn drop_pr_refs<G: Deref<Target = Store>>(git: &dyn GitBackend, store: impl Fn() -> G) {
    let projects = store().list_projects();
    let Ok(projects) = projects else {
        tracing::warn!("pull request refs not checked: the projects cannot be read");
        return;
    };
    for project in projects {
        let root = Path::new(&project.path);
        for repo in sync::repos_of(git, root) {
            let dir = root.join(&repo);
            let Ok(refs) = git.refs(&dir, PR_REFS) else {
                tracing::warn!(project_id = %project.id, "pull request refs not listed");
                continue;
            };
            // `<account>-<path>/<number>/<name>`: nothing of another shape is touched.
            let prefixes: HashSet<&str> = refs
                .iter()
                .filter(|name| {
                    (name.strip_prefix(PR_REFS)).is_some_and(|rest| rest.split('/').count() == 3)
                })
                .filter_map(|name| Some(&name[..=name.rfind('/')?]))
                .collect();
            if prefixes.is_empty() {
                continue;
            }
            // Read after the listing: a PR is cached before its refs are written.
            let cached = store().cached_prs();
            let Ok(cached) = cached else {
                tracing::warn!("pull request refs not checked: the cache cannot be read");
                return;
            };
            let kept: HashSet<String> = cached.iter().map(diff::ref_prefix).collect();
            for prefix in prefixes.into_iter().filter(|p| !kept.contains(*p)) {
                if git.delete_refs(&dir, prefix).is_err() {
                    tracing::warn!(project_id = %project.id, "pull request refs not deleted");
                }
            }
        }
    }
}

/// Those of `ids` that a tab of any project (archived ones too) still shows.
fn shown_in_tabs(store: &Store, ids: &[Ulid]) -> Result<HashSet<Ulid>, StoreError> {
    let mut shown = HashSet::new();
    for project in store.list_projects()? {
        for tab in store.list_tabs(project.id)? {
            shown.extend(
                ids.iter()
                    .filter(|id| replace_session(&tab.layout, **id, **id).is_some()),
            );
        }
    }
    Ok(shown)
}

/// Deletes the saved state of database panes that no tab of any project (archived ones too)
/// shows.
// ponytail: a pane saved a moment before its tab layout is written could be pruned by the
// daily run; it then only loses its SQL tabs. Add a grace period if that is ever seen.
fn prune_db_panes(store: &Store) -> Result<usize, StoreError> {
    let mut keep = HashSet::new();
    for project in store.list_projects()? {
        for tab in store.list_tabs(project.id)? {
            keep.extend(layout_db_panes(&tab.layout));
        }
    }
    store.prune_db_panes(&keep)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkrew_protocol::{
        CiState, ForgeAccount, ForgeKind, PrDetail, PrLimits, PrRef, PrState, PrSummary, Session,
        SessionKind, SessionState, StateSource, TokenSource, Verdict,
    };

    const DAY: i64 = 24 * 60 * 60 * 1000;
    #[test]
    fn refs_of_prs_that_are_no_longer_cached_are_deleted_and_no_others() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        std::fs::create_dir_all(repo.join("app")).unwrap();
        let git = |args: &[&str]| {
            let output = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args([
                    "-c",
                    "commit.gpgsign=false",
                    "-c",
                    "core.hooksPath=no-hooks",
                ])
                .args(args)
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .output()
                .unwrap();
            assert!(output.status.success(), "git {args:?} failed");
            String::from_utf8(output.stdout).unwrap()
        };
        git(&["init", "-q", "--template="]);
        git(&["commit", "-q", "--allow-empty", "-m", "c"]);
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        // The same repository through two projects.
        store.add_project(&repo, None).unwrap();
        store.add_project(&repo.join("app"), None).unwrap();
        let account = ForgeAccount {
            id: Ulid::new(),
            kind: ForgeKind::Gitlab,
            base_url: "https://git.example.invalid".into(),
            login: "lan".into(),
            version: None,
            source: TokenSource::Keyring,
            created_at: 1,
            state: Default::default(),
            message: None,
            synced_at: None,
        };
        store.add_forge_account(&account).unwrap();
        let [open, unsent, gone] = [1, 2, 3].map(|number| PrRef {
            account_id: account.id,
            path: "acme/shop".into(),
            number,
        });
        for (pr, state) in [(&open, PrState::Open), (&unsent, PrState::Merged)] {
            store.save_pr_detail(&detail(pr, state)).unwrap();
        }
        store
            .set_pr_review(&unsent, "not sent", Verdict::Comment)
            .unwrap();
        store
            .save_pr_detail(&detail(&gone, PrState::Merged))
            .unwrap();
        let head = |pr| format!("{}head", diff::ref_prefix(pr));
        let others = ["refs/mkrew/pr/stray", "refs/mkrew/turns/a/b"];
        for name in [head(&open), head(&unsent), head(&gone)]
            .iter()
            .map(String::as_str)
            .chain(others)
        {
            git(&["update-ref", name, "HEAD"]);
        }
        run(&store, &dir.path().join("sessions"), 100 * DAY).unwrap();

        let store = std::sync::Mutex::new(store);
        drop_pr_refs(&crate::git::GitCli, || store.lock().unwrap());

        let listed = git(&["for-each-ref", "--format=%(refname)", "refs/mkrew/"]);
        let mut left: Vec<&str> = listed.lines().collect();
        let mut expected = vec![head(&open), head(&unsent)];
        expected.extend(others.map(str::to_owned));
        left.sort_unstable();
        expected.sort_unstable();
        assert_eq!(left, expected);
    }

    fn detail(pr: &PrRef, state: PrState) -> PrDetail {
        PrDetail {
            summary: PrSummary {
                pr: pr.clone(),
                title: "T".into(),
                author: None,
                url: String::new(),
                state,
                draft: false,
                source_branch: "a".into(),
                target_branch: "main".into(),
                head: "h".into(),
                updated_at: 0,
                ci: CiState::None,
                open_threads: None,
                needs_me: false,
                mine: false,
            },
            description: String::new(),
            base_sha: "b".into(),
            start_sha: "s".into(),
            reviewers: vec![],
            jobs: vec![],
            commits: vec![],
            threads: vec![],
            limits: PrLimits::default(),
            loaded_at: 0,
            reviewed_head: None,
            checkout_task: None,
        }
    }

    #[test]
    fn run_purges_old_logs_but_keeps_live_and_tab_shown_sessions() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        let sessions_dir = dir.path().join("sessions");
        std::fs::create_dir_all(&sessions_dir).unwrap();
        let project = store.add_project(dir.path(), None).unwrap();
        let now = 100 * DAY;
        let make = |ended_at: Option<i64>| {
            let mut s = test_session(project.id);
            s.ended_at = ended_at;
            s.state = if ended_at.is_some() {
                SessionState::Exited
            } else {
                SessionState::Working
            };
            store.insert_session(&s).unwrap();
            s.id
        };
        let old = make(Some(now - 8 * DAY));
        let old_hidden = make(Some(now - 30 * DAY));
        let old_in_tab = make(Some(now - 30 * DAY));
        let recent = make(Some(now - DAY));
        let live = make(None);
        let gone = make(Some(now - 30 * DAY)); // never had a log
        store.hide_session(old_hidden).unwrap();
        let tab = store.create_tab(project.id, "T", None).unwrap();
        store
            .set_tab_layout(
                tab.id,
                &serde_json::json!({"session": old_in_tab.to_string()}),
            )
            .unwrap();
        for id in [old, old_hidden, old_in_tab, recent, live] {
            let log = session_log::path(&sessions_dir, id);
            std::fs::write(&log, "x").unwrap();
            let mut rotated = log.into_os_string();
            rotated.push(".1");
            std::fs::write(rotated, "y").unwrap();
        }
        let v = serde_json::json!({});
        store
            .insert_session_event(live, "files_changed", &v, now - 8 * DAY)
            .unwrap();
        store
            .insert_session_event(live, "usage", &v, now - 8 * DAY)
            .unwrap();

        let purged = run(&store, &sessions_dir, now).unwrap();

        let has_log = |id| !session_log::files(&session_log::path(&sessions_dir, id)).is_empty();
        assert!(!has_log(old) && !has_log(old_hidden), "old logs purged");
        assert!(
            has_log(old_in_tab) && has_log(recent) && has_log(live),
            "kept"
        );
        assert!(!has_log(gone));
        assert_eq!(
            purged.log_files, 4,
            "two files each of `old` and `old_hidden`"
        );
        assert_eq!(purged.events, 1);
        assert_eq!(store.session_events(live, "usage").unwrap().len(), 1);
        // `session.history` of a purged session: the row is still there, `files` is empty.
        assert!(store.get_session(old_hidden).is_ok());
        assert_eq!(
            run(&store, &sessions_dir, now).unwrap().log_files,
            0,
            "idempotent"
        );
    }

    #[test]
    fn run_prunes_db_pane_rows_that_no_layout_shows() {
        use mkrew_protocol::{
            DbConnection, DbKind, DbPaneState, DbSecret, DbSqlTab, DbSsl, DbTarget,
        };

        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        let project = store.add_project(dir.path(), None).unwrap();
        let connection = store
            .save_db_connection(&DbConnection {
                id: Ulid::new(),
                project_id: project.id,
                name: "main".into(),
                kind: DbKind::Sqlite,
                path: Some("a.db".into()),
                host: None,
                port: None,
                database: None,
                user: None,
                ssl: DbSsl::default(),
                read_only: false,
                secret: DbSecret::default(),
                env_file: None,
                env_key: None,
                has_password: false,
            })
            .unwrap();
        let (shown, orphan) = (Ulid::new(), Ulid::new());
        let state = DbPaneState {
            tabs: vec![DbSqlTab {
                title: "SQL 1".into(),
                sql: "select 1".into(),
            }],
            ..DbPaneState::default()
        };
        for pane in [shown, orphan] {
            store
                .save_db_pane(
                    DbTarget {
                        pane,
                        connection: connection.id,
                    },
                    &state,
                )
                .unwrap();
        }
        let tab = store.create_tab(project.id, "T", None).unwrap();
        store
            .set_tab_layout(
                tab.id,
                &serde_json::json!({"db": connection.id.to_string(), "id": shown.to_string()}),
            )
            .unwrap();

        let purged = run(&store, &dir.path().join("sessions"), 100 * DAY).unwrap();

        assert_eq!(purged.db_panes, 1);
        assert_eq!(store.db_pane(shown).unwrap(), Some(state));
        assert_eq!(store.db_pane(orphan).unwrap(), None);
        assert_eq!(
            run(&store, &dir.path().join("sessions"), 100 * DAY)
                .unwrap()
                .db_panes,
            0
        );
    }

    #[test]
    fn run_keeps_only_the_newest_runs_of_a_schedule() {
        use mkrew_protocol::{RunStatus, Schedule, ScheduleRun, When};

        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        let project = store.add_project(dir.path(), None).unwrap();
        let schedule = store
            .save_schedule(&Schedule {
                id: Ulid::new(),
                project_id: project.id,
                name: "s".into(),
                enabled: true,
                action: Default::default(),
                agent_profile: None,
                prompt: "p".into(),
                command: String::new(),
                target: Default::default(),
                worktree: false,
                when: When::Once(1),
                grace_min: 60,
                next_run_at: None,
                created_at: 1,
                updated_at: 1,
                last_run: None,
            })
            .unwrap();
        for at in 0..=KEEP_RUNS as i64 {
            store
                .add_schedule_run(&ScheduleRun {
                    id: Ulid::new(),
                    schedule_id: schedule.id,
                    due_at: at,
                    at,
                    status: RunStatus::Started,
                    manual: false,
                    session_id: None,
                    task_id: None,
                    error: None,
                })
                .unwrap();
        }

        let purged = run(&store, &dir.path().join("sessions"), 100 * DAY).unwrap();

        assert_eq!(purged.schedule_runs, 1);
        let runs = store.schedule_runs(schedule.id, u32::MAX).unwrap();
        assert_eq!(runs.len(), KEEP_RUNS);
        assert_eq!(runs.last().unwrap().at, 1, "the oldest run went");
    }

    fn test_session(project_id: Ulid) -> Session {
        Session {
            id: Ulid::new(),
            task_id: None,
            project_id,
            agent_profile: "fake".into(),
            kind: SessionKind::Agent,
            title: None,
            terminal_title: None,
            color: None,
            pinned: false,
            position: 0.0,
            native_session_id: None,
            state: SessionState::Exited,
            state_source: StateSource::Daemon,
            state_changed_at: 1,
            exit_code: None,
            cols: 80,
            rows: 24,
            started_at: 1,
            ended_at: None,
            plan_path: None,
            tsp: mkrew_protocol::TspState::Off,
        }
    }
}
