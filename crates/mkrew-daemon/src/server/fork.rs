//! `session.fork` (ADR 0131): a copy of an agent session's conversation in a new pane or tab.

use mkrew_protocol::{
    ErrorCode, Event, ForkPlace, Outcome, Session, SessionForkParams, SessionForkedEvent,
    SessionKind, SessionSpawnResult, TerminalTab,
};
use mkrew_store::StoreError;
use serde_json::{Value, json};
use ulid::Ulid;

use super::{Daemon, Start, ok, store_outcome};

impl Daemon {
    /// Starts the profile's `fork` command as a new session in the source's folder and places
    /// it. The source keeps running. A task's fork is no part of the task: it would count as
    /// the task's agent and move its card.
    pub(super) async fn session_fork(&self, params: SessionForkParams) -> Outcome {
        let found = {
            let store = self.store();
            store.get_session(params.session_id).and_then(|source| {
                let task = source.task_id.map(|id| store.get_task(id)).transpose()?;
                let project = store.get_project(source.project_id)?;
                Ok((source, task, project))
            })
        };
        let (source, task, project) = match found {
            Ok(found) => found,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        if source.kind != SessionKind::Agent {
            return no_fork("only an agent session can fork");
        }
        if project.archived {
            return no_fork("the workspace was removed");
        }
        let native = (params.native_session_id.as_deref())
            .or(source.native_session_id.as_deref())
            .filter(|id| !id.trim().is_empty());
        let Some(native) = native else {
            return no_fork("the agent never reported its session id");
        };
        let profile = match self.load_profile(&source.agent_profile) {
            Ok(profile) => profile.forked(native),
            Err(outcome) => return outcome,
        };
        let Some(mut profile) = profile else {
            let id = &source.agent_profile;
            return no_fork(&format!("profile {id} has no `fork` command"));
        };
        if let Some(tsp) = self.pane_tsp(&source) {
            profile.tsp = tsp;
        }
        let dir = match self.worktree_dir(&project, task.as_ref()).await {
            Ok(dir) => dir,
            Err(e) => return no_fork(&format!("task folder: {e}")),
        };
        let project_id = project.id;
        let started = self.start_session(Start {
            project,
            profile,
            task_id: None,
            title: None,
            color: None,
            pinned: false,
            position: 0.0,
            cols: source.cols,
            rows: source.rows,
            typed: None,
            // The copy gets its own id, reported by its first hook.
            native_session_id: None,
            dir,
            banner: None,
            env: Vec::new(),
            plan_path: None,
        });
        let session_id = match started {
            Ok(id) => id,
            Err(outcome) => return outcome,
        };
        tracing::info!(source = %source.id, %session_id, "session forked");
        match self.place_fork(&source, session_id, params.place) {
            Ok(tab) => {
                let _ = self.hub.events.send(Event::TabUpdated(tab));
            }
            // The session runs and shows in the sidebar; the UI places it on `session.forked`.
            Err(e) => tracing::warn!(%session_id, "fork not placed in a tab: {e}"),
        }
        let forked = SessionForkedEvent {
            session_id,
            project_id,
        };
        let _ = self.hub.events.send(Event::SessionForked(forked));
        ok(&SessionSpawnResult { session_id })
    }

    /// Writes `new`'s pane, under one store lock so a concurrent `tab.set_layout` is not
    /// overwritten.
    fn place_fork(
        &self,
        source: &Session,
        new: Ulid,
        place: ForkPlace,
    ) -> Result<TerminalTab, StoreError> {
        let store = self.store();
        let tabs = store.list_tabs(source.project_id)?;
        let held =
            (tabs.iter()).find_map(|tab| Some((tab, split_beside(&tab.layout, source.id, new)?)));
        if place == ForkPlace::Pane
            && let Some((tab, layout)) = &held
        {
            return store.set_tab_layout(tab.id, layout);
        }
        let position = held.map(|(tab, _)| position_after(&tabs, tab));
        // The UI's default name, which gives way to the focused session's title.
        let title = format!("Terminal {}", tabs.len() + 1);
        let tab = store.create_tab(source.project_id, &title, position)?;
        store.set_tab_layout(tab.id, &json!({ "session": new.to_string() }))
    }
}

fn no_fork(reason: &str) -> Outcome {
    Outcome::error(ErrorCode::InvalidState, format!("cannot fork: {reason}"))
}

/// `layout` with `source`'s leaf split side by side, `new` on the right with the same pane
/// modes (`chat`, `tsp`); `None` if `source` is not in it.
fn split_beside(layout: &Value, source: Ulid, new: Ulid) -> Option<Value> {
    fn walk(value: &mut Value, source: &str, new: &str) -> bool {
        if value.get("session").and_then(Value::as_str) == Some(source) {
            let old = value.take();
            let mut leaf = old.clone();
            leaf["session"] = Value::String(new.to_owned());
            *value = json!({"split": "vertical", "ratio": 0.5, "children": [old, leaf]});
            return true;
        }
        (value.get_mut("children").and_then(Value::as_array_mut))
            .is_some_and(|children| children.iter_mut().any(|child| walk(child, source, new)))
    }
    let mut layout = layout.clone();
    walk(&mut layout, &source.to_string(), &new.to_string()).then_some(layout)
}

/// The position that puts an unpinned tab right after `source`: pinned tabs come first in the
/// tab bar, so after a pinned one that is before every unpinned tab.
fn position_after(tabs: &[TerminalTab], source: &TerminalTab) -> f64 {
    let next = (tabs.iter())
        .filter(|tab| !tab.pinned && (source.pinned || tab.position > source.position))
        .map(|tab| tab.position)
        .min_by(f64::total_cmp);
    match next {
        Some(next) if source.pinned => next - 1.0,
        Some(next) => f64::midpoint(source.position, next),
        None => source.position + 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fork_splits_only_its_sources_pane_and_keeps_its_modes() {
        let [a, b, new] = [Ulid::new(), Ulid::new(), Ulid::new()];
        let source = json!({"session": b.to_string(), "tsp": false});
        let layout = json!({"split": "horizontal", "ratio": 0.3, "children": [
            {"session": a.to_string()}, source
        ]});
        assert_eq!(
            split_beside(&layout, b, new),
            Some(json!({"split": "horizontal", "ratio": 0.3, "children": [
                {"session": a.to_string()},
                {"split": "vertical", "ratio": 0.5, "children": [
                    source, {"session": new.to_string(), "tsp": false}
                ]}
            ]}))
        );
        assert_eq!(split_beside(&layout, new, a), None);
        assert_eq!(split_beside(&Value::Null, a, new), None);
    }

    #[test]
    fn a_forks_tab_comes_right_after_its_sources() {
        let tab = |position: f64, pinned: bool| TerminalTab {
            id: Ulid::new(),
            project_id: Ulid::new(),
            title: String::new(),
            position,
            layout: Value::Null,
            pinned,
            group: None,
        };
        let tabs = [tab(0.0, false), tab(1.0, false), tab(5.0, true)];
        assert_eq!(position_after(&tabs, &tabs[0]), 0.5);
        assert_eq!(position_after(&tabs, &tabs[1]), 2.0);
        assert_eq!(position_after(&tabs, &tabs[2]), -1.0);
    }
}
