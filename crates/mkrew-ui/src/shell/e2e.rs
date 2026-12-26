//! E2E panes (spec 2026-12-26): their state, requests and actions.

use crate::*;

impl Shell {
    /// Opens the E2E pane of a target: on an edge of a pane, else a new tab.
    pub(crate) fn open_e2e(
        &mut self,
        task: Option<Ulid>,
        at: Option<(Ulid, PaneKey, Edge)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.place_new_leaf(Leaf::e2e(task), at, None, window, cx);
    }

    pub(crate) fn close_e2e_pane(
        &mut self,
        key: &PaneKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let project = (self.tabs.iter())
            .find(|(_, tabs)| tabs.tab_with(key).is_some())
            .map(|(project, _)| *project);
        if let Some(project_id) = project {
            self.remove_leaf(project_id, key.clone(), window, cx);
        }
    }
}
