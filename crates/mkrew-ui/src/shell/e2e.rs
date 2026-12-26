//! E2E panes (spec 2026-12-26): their state, requests and actions.

use crate::*;

impl Shell {
    /// Opens the E2E pane of a target: on an edge of a pane, else the one already open, else a
    /// new tab.
    pub(crate) fn open_e2e(
        &mut self,
        task: Option<Ulid>,
        at: Option<(Ulid, PaneKey, Edge)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project_id) = (at.as_ref().map(|(project, ..)| *project))
            .or_else(|| self.tab_scope(window).map(|(project, _)| project))
            .or(self.workspace_in(window))
        else {
            return;
        };
        let place = match at {
            Some((_, key, edge)) => documents::Place::Split(key, edge),
            None => {
                if !self.acts_here(project_id, window) {
                    return self.in_workspace(project_id, window, cx, move |shell, window, cx| {
                        shell.open_e2e(task, None, window, cx);
                    });
                }
                self.views.insert(project_id, View::Terminals);
                if self.workspace_in(window) != Some(project_id) {
                    self.activate_workspace(self.space_host(window), project_id, window, cx);
                }
                documents::Place::NewTab
            }
        };
        self.place_leaf(project_id, Leaf::e2e(task), place, window, cx);
        cx.notify();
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
