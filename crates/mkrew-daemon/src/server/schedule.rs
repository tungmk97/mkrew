//! `schedule.*` requests (SPEC §7, §8, ADR 0127).

use chrono::Local;
use mkrew_core::schedule;
use mkrew_protocol::*;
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
        let now = now_ms();
        self.save_schedule(Schedule {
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
        })
    }

    pub(super) fn schedule_update(&self, p: ScheduleUpdateParams) -> Outcome {
        let mut s = match self.store().schedule(p.id) {
            Ok(s) => s,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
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
        self.save_schedule(s)
    }

    /// Checks `s`, computes its next run from now, saves it and replies with the saved row.
    fn save_schedule(&self, mut s: Schedule) -> Outcome {
        let now = now_ms();
        if let Err(message) = schedule::check(&s, now, &Local) {
            return Outcome::error(ErrorCode::InvalidRequest, message);
        }
        if s.action == ScheduleAction::Agent
            && let Some(id) = &s.agent_profile
            && let Err(outcome) = self.check_profile_kind(id, mkrew_core::ProfileKind::Agent)
        {
            return outcome;
        }
        s.next_run_at = if s.enabled {
            schedule::next_due(&s.when, now, &Local)
        } else {
            None
        };
        s.updated_at = now;
        let saved = match self.store().save_schedule(&s) {
            Ok(saved) => saved,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        self.schedule_changed(saved.project_id);
        ok(&saved)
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
