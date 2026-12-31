//! Opening a file or any leaf in the layouts: one way in for every entry point (SPEC §6.1).

use crate::*;

impl Shell {
    /// The only way a file opens (SPEC §6.1): where `place` says, or, when the file is open
    /// already in any tab or window, only its pane is focused. `file` says which folder it is
    /// of (the project's or a task worktree's). `line` is a link's (line, column), 1-based,
    /// shown in either case. Runs in the workspace's Space window (`in_workspace` hops there).
    pub(crate) fn open_document(
        &mut self,
        project_id: Ulid,
        file: FileKey,
        line: Option<(u32, u32)>,
        place: documents::Place,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.open_document_as(project_id, file, line, place, None, window, cx);
    }

    /// [`Self::open_document`] where a new leaf starts in the Markdown mode `md` (an SVG's
    /// "Edit source": the tab is made after the server answers, so the mode cannot be set later).
    #[allow(clippy::too_many_arguments)] // open_document's, and the leaf's mode.
    pub(crate) fn open_document_as(
        &mut self,
        project_id: Ulid,
        file: FileKey,
        line: Option<(u32, u32)>,
        place: documents::Place,
        md: Option<MdMode>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.acts_here(project_id, window) {
            return self.in_workspace(project_id, window, cx, move |shell, window, cx| {
                shell.open_document_as(project_id, file, line, place, md, window, cx);
            });
        }
        let preview = place == documents::Place::Preview;
        let media = media::Kind::of(&file.path).is_some();
        if !media {
            self.ensure_doc(project_id, &file, None, cx);
            if let Some(doc) = self.doc_mut(project_id, &file) {
                doc.set_line(line);
            }
        }
        let mut leaf = Leaf::of_file(file.clone());
        if let Leaf::File {
            preview: p,
            md: leaf_md,
            ..
        } = &mut leaf
        {
            *p = preview;
            *leaf_md = md;
        }
        // Terminals show the panes: Board, Docs and the Diff give way.
        self.terminals_by_hand(project_id, window, cx);
        if self.workspace_in(window) != Some(project_id) {
            self.activate_workspace(self.space_host(window), project_id, window, cx);
        }
        self.place_leaf(project_id, leaf, place, window, cx);
        if !media {
            // Shown already: the line applies now; otherwise after the read.
            self.show_pending_line(project_id, &file);
        }
        self.focus_file_pane(project_id, &file, window, cx);
    }

    /// Puts a new pane's `leaf` on an edge of a pane (`at`), else in a new tab of `project`
    /// (`None`: the workspace of `window`), hopping to a window that shows it first.
    pub(crate) fn place_new_leaf(
        &mut self,
        leaf: Leaf,
        at: Option<(Ulid, PaneKey, Edge)>,
        project: Option<Ulid>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project_id) = (at.as_ref().map(|(project, ..)| *project))
            .or(project)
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
                        shell.place_new_leaf(leaf, None, Some(project_id), window, cx);
                    });
                }
                self.terminals_by_hand(project_id, window, cx);
                if self.workspace_in(window) != Some(project_id) {
                    self.activate_workspace(self.space_host(window), project_id, window, cx);
                }
                documents::Place::NewTab
            }
        };
        self.place_leaf(project_id, leaf, place, window, cx);
        cx.notify();
    }

    /// Puts `leaf` in the layouts as `place` resolves (`documents::resolve_place`): it is
    /// focused where it is open already, replaces the preview tab, opens a new tab right after
    /// the active one, or splits a pane at an edge. Saves the layout.
    pub(crate) fn place_leaf(
        &mut self,
        project_id: Ulid,
        leaf: Leaf,
        place: documents::Place,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = leaf.key();
        let Some(tabs) = self.tabs.get(&project_id) else {
            self.toast_error("The tabs of this workspace are still loading", cx);
            self.pr_opening.failed(project_id);
            return;
        };
        let resolution =
            documents::resolve_place(tabs, self.documents.get(&project_id), &key, &place);
        match resolution {
            Resolution::Focus(key) => self.show_pane(project_id, &key, window, cx),
            Resolution::Reuse { old } => {
                let Some(tabs) = self.tabs.get_mut(&project_id) else {
                    return;
                };
                let Some(tab_id) = tabs.tab_with(&old).map(|tab| tab.id) else {
                    return;
                };
                tabs.activate(tab_id);
                // The new leaf takes the old one's place: insert beside it, then close it.
                let writes = [
                    tabs.insert_leaf(tab_id, Some(&old), Edge::Right, leaf),
                    tabs.close_leaf(&old),
                ];
                for write in writes.into_iter().flatten() {
                    self.save_layout(project_id, write, window, cx);
                }
                self.sync_panes(window, cx);
            }
            Resolution::NewTab { position } => {
                self.create_tab_then(
                    project_id,
                    position,
                    move |shell, tab_id, window, cx| {
                        let write = (shell.tabs.get_mut(&project_id))
                            .and_then(|tabs| tabs.insert_leaf(tab_id, None, Edge::Right, leaf));
                        if let Some(write) = write {
                            shell.save_layout(project_id, write, window, cx);
                        }
                        shell.sync_panes(window, cx);
                    },
                    window,
                    cx,
                );
            }
            Resolution::Split { target, edge } => {
                let Some(tabs) = self.tabs.get_mut(&project_id) else {
                    return;
                };
                let Some(tab_id) = tabs.tab_with(&target).map(|tab| tab.id) else {
                    return;
                };
                if let Some(write) = tabs.insert_leaf(tab_id, Some(&target), edge, leaf) {
                    self.save_layout(project_id, write, window, cx);
                }
                self.sync_panes(window, cx);
            }
        }
        cx.notify();
    }

    /// Brings the pane of `key` forward: its tab is selected (in a detached window, that
    /// window is raised, as `open_session` does), the pane focused.
    pub(crate) fn show_pane(
        &mut self,
        project_id: Ulid,
        key: &PaneKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(tab_id) = (self.tabs.get(&project_id))
            .and_then(|tabs| tabs.tab_with(key))
            .map(|tab| tab.id)
        else {
            return;
        };
        self.focus_pane_key(project_id, key);
        match self.terminal_host(project_id, tab_id) {
            Some(host @ HostId::Detached(window_key)) => {
                let dock = DockTab::Terminal {
                    project: project_id,
                    tab_id,
                };
                if let Some(at) =
                    (self.detached.tabs_of(window_key).iter()).position(|t| *t == dock)
                {
                    self.detached.select(window_key, at);
                }
                self.windows_dirty = true;
                self.in_window(host, cx, move |shell, window, cx| {
                    window.activate_window();
                    shell.sync_panes(window, cx);
                    cx.notify();
                });
            }
            Some(HostId::Space(_)) | None => {
                if let Some(tabs) = self.tabs.get_mut(&project_id) {
                    tabs.activate(tab_id);
                }
                self.sync_panes(window, cx);
            }
        }
    }

    /// [`Self::show_pane`] for something asked from anywhere: a pane of a Space window brings
    /// its workspace's terminals up first (in that window, hopping to it) and takes the
    /// keyboard. A detached one is only raised.
    pub(crate) fn show_pane_in_workspace(
        &mut self,
        project_id: Ulid,
        key: PaneKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let detached = (self.tabs.get(&project_id))
            .and_then(|tabs| tabs.tab_with(&key))
            .is_some_and(|tab| self.is_detached_tab(project_id, tab.id));
        if !detached {
            if !self.acts_here(project_id, window) {
                return self.in_workspace(project_id, window, cx, move |shell, window, cx| {
                    shell.show_pane_in_workspace(project_id, key, window, cx);
                });
            }
            self.terminals_by_hand(project_id, window, cx);
            if self.workspace_in(window) != Some(project_id) {
                self.activate_workspace(self.space_host(window), project_id, window, cx);
            }
        }
        self.show_pane(project_id, &key, window, cx);
        if !detached {
            let focus = match &key {
                PaneKey::Meeting(id) => self.meetings.get(id).map(|ui| &ui.focus),
                PaneKey::E2e(id) => self.e2es.get(id).map(|ui| &ui.focus),
                PaneKey::Tools(id) => self.tools.get(id).map(|ui| &ui.focus),
                PaneKey::Finding => self.findings.get(&project_id).map(|ui| &ui.focus),
                PaneKey::Pr(id) => self.pr_panes.get(id).map(|ui| &ui.focus),
                _ => None,
            };
            if let Some(focus) = focus {
                self.focus_unless_dialog(focus, window, cx);
            }
        }
        cx.notify();
    }

    /// The pane of `file` has the keyboard in its editor (a new file, a link, a note).
    pub(crate) fn focus_file_pane(
        &mut self,
        project_id: Ulid,
        file: &FileKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.focus_pane_key(project_id, &PaneKey::File(file.clone()));
        if self.is_media_leaf(project_id, file) {
            self.focus_pane(window, cx);
        } else {
            self.focus_doc(project_id, file, DocFocus::Editor, window, cx);
        }
    }

    /// A kept leaf: an edit, a double click or a pin ends the preview tab.
    pub(crate) fn keep_leaf(
        &mut self,
        project_id: Ulid,
        file: &FileKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = PaneKey::File(file.clone());
        let write = (self.tabs.get_mut(&project_id))
            .and_then(|tabs| tabs.update_leaf(&key, documents::keep_leaf));
        if let Some(write) = write {
            self.save_layout(project_id, write, window, cx);
            cx.notify();
        }
    }
}
