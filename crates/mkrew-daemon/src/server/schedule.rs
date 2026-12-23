//! `schedule.*` requests (SPEC §7, §8, ADR 0127).

use chrono::Local;
use mkrew_core::schedule;
use mkrew_protocol::*;
use mkrew_store::Store;
use ulid::Ulid;

use super::{Daemon, now_ms, ok, store_outcome};

impl Daemon {
    pub(super) fn schedule_list(&self, p: ScheduleListParams) -> Outcome {
        let store = self.store();
        let listed = store.schedules(p.project_id).and_then(|mut all| {
            for s in &mut all {
                s.last_run = store.schedule_runs(s.id, 1)?.pop();
            }
            Ok(all)
        });
        store_outcome(listed)
    }

    pub(super) fn schedule_create(&self, p: ScheduleCreateParams) -> Outcome {
        if let Some(id) = &p.agent_profile
            && let Err(outcome) = self.check_profile_kind(id, mkrew_core::ProfileKind::Agent)
        {
            return outcome;
        }
        let now = now_ms();
        let s = Schedule {
            id: Ulid::new(),
            project_id: p.project_id,
            name: p.name.trim().to_string(),
            enabled: p.enabled,
            action: p.action,
            agent_profile: p.agent_profile,
            prompt: p.prompt,
            command: p.command,
            target: p.target,
            worktree: p.worktree,
            when: p.when,
            grace_min: p.grace_min,
            next_run_at: None,
            created_at: now,
            updated_at: now,
            last_run: None,
        };
        let saved = save_schedule(&self.store(), s, None);
        self.schedule_saved(saved)
    }

    pub(super) fn schedule_update(&self, p: ScheduleUpdateParams) -> Outcome {
        if let Some(Some(id)) = &p.agent_profile
            && let Err(outcome) = self.check_profile_kind(id, mkrew_core::ProfileKind::Agent)
        {
            return outcome;
        }
        // One lock from read to save, so a concurrent delete or edit is not undone.
        let store = self.store();
        let mut s = match store.schedule(p.id) {
            Ok(s) => s,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        let was_enabled = s.enabled;
        let same_when = p.when.as_ref().is_none_or(|when| *when == s.when);
        if let Some(name) = p.name {
            s.name = name.trim().to_string();
        }
        if let Some(action) = p.action {
            s.action = action;
        }
        if let Some(agent) = p.agent_profile {
            s.agent_profile = agent;
        }
        if let Some(prompt) = p.prompt {
            s.prompt = prompt;
        }
        if let Some(command) = p.command {
            s.command = command;
        }
        if let Some(target) = p.target {
            s.target = target;
        }
        if let Some(worktree) = p.worktree {
            s.worktree = worktree;
        }
        if let Some(grace) = p.grace_min {
            s.grace_min = grace;
        }
        let new_time = p.when.is_some();
        if let Some(when) = p.when {
            s.when = when;
        }
        s.enabled = p.enabled.unwrap_or(s.enabled || new_time);
        // An unchanged time keeps its next run, which may be due and not yet handled.
        let due = s
            .next_run_at
            .filter(|_| was_enabled && s.enabled && same_when);
        let saved = save_schedule(&store, s, due);
        drop(store);
        self.schedule_saved(saved)
    }

    fn schedule_saved(&self, saved: Result<Schedule, Outcome>) -> Outcome {
        match saved {
            Ok(saved) => {
                self.schedule_changed(saved.project_id);
                ok(&saved)
            }
            Err(outcome) => outcome,
        }
    }

    pub(super) fn schedule_delete(&self, p: ScheduleRef) -> Outcome {
        let removed = {
            let store = self.store();
            store
                .schedule(p.id)
                .and_then(|s| store.remove_schedule(p.id).map(|()| s.project_id))
        };
        match removed {
            Ok(project_id) => {
                self.schedule_changed(project_id);
                ok(&())
            }
            Err(e) => store_outcome::<()>(Err(e)),
        }
    }

    pub(super) fn schedule_runs(&self, p: ScheduleRunsParams) -> Outcome {
        let store = self.store();
        store_outcome(
            store
                .schedule(p.id)
                .and_then(|_| store.schedule_runs(p.id, p.limit)),
        )
    }

    /// Tells clients and wakes the scheduler so it re-reads the next due time.
    pub(super) fn schedule_changed(&self, project_id: Ulid) {
        let event = Event::ScheduleChanged(ScheduleChangedEvent { project_id });
        let _ = self.hub.events.send(event);
        self.schedule_wake.notify_one();
    }
}

/// Checks and saves `s`. `due` is a stored next run to keep; `None` computes it from now.
fn save_schedule(store: &Store, mut s: Schedule, due: Option<i64>) -> Result<Schedule, Outcome> {
    let now = now_ms();
    // A kept run may be past: check as of just before it.
    let as_of = due.map_or(now, |due| now.min(due - 1));
    schedule::check(&s, as_of, &Local)
        .map_err(|message| Outcome::error(ErrorCode::InvalidRequest, message))?;
    s.next_run_at = if s.enabled {
        due.or_else(|| schedule::next_due(&s.when, now, &Local))
    } else {
        None
    };
    s.updated_at = now;
    store
        .save_schedule(&s)
        .map_err(|e| store_outcome::<()>(Err(e)))
}

#[cfg(test)]
mod tests {
    use mkrew_core::Paths;

    use super::*;

    // No `serve`, so no scheduler: the due run stays unhandled.
    #[test]
    fn an_edit_keeps_a_due_run_that_is_not_handled_yet() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        let project = store.add_project(dir.path(), None).unwrap();
        let made = store
            .save_schedule(&Schedule {
                id: Ulid::new(),
                project_id: project.id,
                name: "s".into(),
                enabled: true,
                action: ScheduleAction::Agent,
                agent_profile: None,
                prompt: "p".into(),
                command: String::new(),
                target: ScheduleTarget::Session,
                worktree: false,
                when: When::Once(1),
                grace_min: 60,
                next_run_at: Some(1),
                created_at: 1,
                updated_at: 1,
                last_run: None,
            })
            .unwrap();
        let paths = Paths {
            data_dir: dir.path().into(),
            config_dir: dir.path().into(),
            socket: String::new(),
        };
        let daemon = Daemon::new(store, paths);

        let renamed: Schedule = daemon
            .schedule_update(ScheduleUpdateParams {
                id: made.id,
                name: Some("renamed".into()),
                when: Some(When::Once(1)),
                ..Default::default()
            })
            .into_result()
            .unwrap();

        assert_eq!(
            (renamed.name.as_str(), renamed.next_run_at),
            ("renamed", Some(1))
        );
    }
}
