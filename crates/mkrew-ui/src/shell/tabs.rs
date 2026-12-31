//! Tabs and panes: switch, split, rename, pin, color, close, kill.

use serde::de::IgnoredAny;

use crate::*;

impl Shell {
    pub(crate) fn cycle_workspace(
        &mut self,
        offset: isize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let order = self.shown_workspaces(self.space_host(window));
        if let Some(project_id) =
            sidebar::workspace_at_offset(&order, self.workspace_in(window), offset)
        {
            self.route_workspace(project_id, Then::Nothing, false, None, window, cx);
        }
    }

    /// Changes the active tab of the shown workspace; `change` is told which tabs a detached
    /// window shows (the strip has no place for them).
    pub(crate) fn switch_tab(
        &mut self,
        change: impl FnOnce(&mut Tabs, &dyn Fn(Ulid) -> bool),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project) = self.workspace_in(window) else {
            return;
        };
        let detached = &self.detached;
        let hidden = |tab_id| detached.is_detached(&DockTab::Terminal { project, tab_id });
        if let Some(tabs) = self.tabs.get_mut(&project) {
            change(tabs, &hidden);
            self.sync_panes(window, cx);
            cx.notify();
        }
    }

    /// A new tab in the shown workspace with the default agent or shell in it.
    pub(crate) fn new_tab(
        &mut self,
        kind: SessionKind,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(project_id) = self.workspace_in(window)
            && self.tabs.contains_key(&project_id)
        {
            self.create_tab(project_id, Some((kind, None)), window, cx);
        }
    }

    /// A row of the `+ ▾` menu: a new tab in the shown workspace (`None` = an empty one,
    /// else a kind and an agent profile), and Terminals shows it.
    pub(crate) fn open_new_tab(
        &mut self,
        start: Option<(SessionKind, Option<String>)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(project_id) = self.workspace_in(window)
            && self.tabs.contains_key(&project_id)
        {
            self.show_view(View::Terminals, window, cx);
            self.create_tab(project_id, start, window, cx);
        }
    }

    /// Splits the focused pane with a new session of the same kind.
    pub(crate) fn split(&mut self, axis: Axis, window: &mut Window, cx: &mut Context<'_, Self>) {
        let focused = self
            .focused_session(window)
            .and_then(|id| self.sidebar.sessions().iter().find(|s| s.id == id));
        let kind = lifecycle::split_kind(focused);
        self.new_pane(kind, axis, window, cx);
    }

    /// Lays the active tab out as `preset` (SPEC §10): its panes stay, the missing ones start
    /// sessions of the focused pane's kind (as Split right) one after another, then the
    /// layout is written once. If a start fails, or the tab changed meanwhile, the sessions
    /// that did start are placed like Split right.
    pub(crate) fn apply_layout(
        &mut self,
        preset: Preset,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some((project_id, tab_id)) = self.tab_scope(window) else {
            return;
        };
        let Some(have) = (self.tabs.get(&project_id))
            .and_then(|tabs| tabs.tab(tab_id))
            .map(|tab| tab.keys().len())
        else {
            return;
        };
        if have > preset.panes() {
            self.toast_error(
                format!(
                    "This tab has {have} panes; the {} layout holds {}. Close panes first.",
                    preset.label(),
                    preset.panes()
                ),
                cx,
            );
            return;
        }
        let missing = preset.panes() - have;
        if missing == 0 {
            let write =
                (self.tabs.get_mut(&project_id)).and_then(|tabs| tabs.arrange(tab_id, preset, &[]));
            if let Some(write) = write {
                self.save_layout(project_id, write, window, cx);
                self.sync_panes(window, cx);
            }
            cx.notify();
            return;
        }
        let focused = (self.focused_session(window))
            .and_then(|id| self.sidebar.sessions().iter().find(|s| s.id == id));
        let kind = lifecycle::split_kind(focused);
        if self.still_starting(cx) || self.ask_for_default(project_id, kind, window, cx) {
            return;
        }
        self.starting_pane = Some(kind);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let mut started = Vec::new();
            let mut failed = None;
            for _ in 0..missing {
                let params = lifecycle::spawn_params(project_id, Some(tab_id), kind, None);
                match connection
                    .call::<SessionSpawnResult>(Request::SessionSpawn(params))
                    .await
                {
                    Ok(spawned) => started.push(spawned.session_id),
                    Err(error) => {
                        failed = Some(format!("{error:#}"));
                        break;
                    }
                }
            }
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                shell.starting_pane = None;
                let write = (shell.tabs.get_mut(&project_id))
                    .and_then(|tabs| tabs.arrange(tab_id, preset, &started));
                match write {
                    Some(write) => shell.save_layout(project_id, write, window, cx),
                    None => {
                        // `place_session` focuses a session a tab shows already (the one the
                        // daemon placed in an empty tab, or one a snapshot brought in), so
                        // none is placed twice.
                        for session in started {
                            shell.place_session(
                                project_id,
                                session,
                                Some(tab_id),
                                Axis::Vertical,
                                window,
                                cx,
                            );
                        }
                    }
                }
                if let Some(error) = failed {
                    tracing::warn!(%project_id, "session.spawn failed: {error}");
                    let what = lifecycle::kind_noun(kind);
                    shell.toast_error(format!("Cannot start {what}: {error}"), cx);
                }
                shell.sync_panes(window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Starts editing the active tab's title inline, starting from the current one.
    pub(crate) fn start_rename(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((project, tab_id)) = self.tab_scope(window) else {
            return;
        };
        let Some(tab) = self.tabs.get(&project).and_then(|tabs| tabs.tab(tab_id)) else {
            return;
        };
        self.renaming = Some(Renaming {
            target: RenameTarget::Tab(tab.id),
            draft: tab.title.clone().into(),
        });
        window.focus(&self.rename_focus, cx);
        cx.notify();
    }

    /// Opens the menu of `tab_id` at `position`: the tab becomes the active one of its window
    /// first, because Split and Rename act on the window's tab. A detached tab leaves the main
    /// window's active tab alone.
    pub(crate) fn open_tab_menu(
        &mut self,
        tab_id: Ulid,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let host =
            (self.terminal_project(tab_id)).and_then(|project| self.terminal_host(project, tab_id));
        match host {
            Some(HostId::Space(_)) | None => {
                if let Some(tabs) = self.active_tabs_mut(window) {
                    tabs.activate(tab_id);
                }
            }
            Some(HostId::Detached(key)) => {
                let at = (self.detached.tabs_of(key).iter()).position(
                    |tab| matches!(tab, DockTab::Terminal { tab_id: id, .. } if *id == tab_id),
                );
                if let Some(at) = at {
                    self.detached.select(key, at);
                }
            }
        }
        self.sync_panes(window, cx);
        // After the tab switch: the keyboard goes back to the pane that is on screen now.
        self.begin_menu(window, cx);
        self.tab_menu = Some(TabMenu { tab_id, position });
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    /// Opens the split button's menu for the active tab at `position` (SPEC §10).
    pub(crate) fn open_layout_menu(
        &mut self,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((_, tab_id)) = self.tab_scope(window) else {
            return;
        };
        self.begin_menu(window, cx);
        self.layout_menu = Some(LayoutMenu { tab_id, position });
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    /// A divider between panes was released: saves the active tab's layout (one write per drag).
    pub(crate) fn end_pane_drag(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !std::mem::take(&mut self.pane_dragging) {
            return;
        }
        let Some((project_id, _)) = self.tab_scope(window) else {
            return;
        };
        if let Some(write) = self.with_tab(window, Tabs::write_active).flatten() {
            self.save_layout(project_id, write, window, cx);
        }
    }

    /// Starts editing `session_id`'s title inline in its tab's chip (F2, double-click), from
    /// the user's own title. Run sessions are named by their command: left alone.
    pub(crate) fn start_pane_rename(
        &mut self,
        session_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(session) = self.sidebar.sessions().iter().find(|s| s.id == session_id) else {
            return;
        };
        if mkrew_core::run::command_name(session).is_some() {
            return;
        }
        self.renaming = Some(Renaming {
            target: RenameTarget::Session(session_id),
            draft: session.title.clone().unwrap_or_default().into(),
        });
        window.focus(&self.rename_focus, cx);
        cx.notify();
    }

    /// Ends the inline edit: `commit` sends `tab.rename` / `session.rename` (or creates the
    /// Files tree's new entry); the reply shows at once, the `tab.updated` / `session.updated`
    /// event tells other clients. Unchanged drafts and blank tab titles are dropped (a blank
    /// pane title clears it). Focus goes back to the pane (the tree for a new entry).
    pub(crate) fn finish_rename(
        &mut self,
        commit: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(Renaming { target, draft }) = self.renaming.take() else {
            return;
        };
        let files = matches!(target, RenameTarget::NewEntry(_));
        if commit {
            match target {
                RenameTarget::Tab(tab_id) => self.rename_tab(tab_id, &draft, window, cx),
                RenameTarget::Session(session_id) => {
                    self.rename_session(session_id, &draft, window, cx);
                }
                RenameTarget::NewEntry(entry) => self.create_entry(entry, &draft, window, cx),
                RenameTarget::Group(project_id, group) => {
                    let name = draft.as_str().trim().to_owned();
                    let rename = |group: &mut TabGroup| group.name.clone_from(&name);
                    self.edit_tab_group(project_id, group, rename, window, cx);
                }
            }
        }
        if self.rename_focus.is_focused(window) {
            if files {
                window.focus(&self.files_focus, cx);
            } else {
                self.focus_pane(window, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn rename_tab(
        &mut self,
        tab_id: Ulid,
        draft: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Any workspace: switching workspaces mid-edit commits through the blur.
        let params = self
            .tabs
            .values()
            .find_map(|tabs| tabs.tab(tab_id))
            .and_then(|tab| rename_params(tab, draft));
        if let Some(params) = params {
            self.send_edit(
                vec![Edit::TabTitle(params.tab_id, params.title.clone())],
                Request::TabRename(params),
                "Cannot rename the tab",
                window,
                cx,
            );
        }
    }

    pub(crate) fn rename_session(
        &mut self,
        session_id: Ulid,
        draft: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let session = (self.sidebar.sessions().iter()).find(|s| s.id == session_id);
        // The pane may have exited while its rename field was open.
        if session.is_some_and(|s| s.state == SessionState::Exited) {
            return;
        }
        let params = session.and_then(|session| lifecycle::session_rename_params(session, draft));
        if let Some(params) = params {
            self.send_edit(
                vec![Edit::SessionTitle(session_id, params.title.clone())],
                Request::SessionRename(params),
                "Cannot rename the pane",
                window,
                cx,
            );
        }
    }

    /// "Pin" / "Unpin" of a session (sidebar row or pane menu): `session.pin`; the row moves at
    /// once.
    pub(crate) fn pin_session(
        &mut self,
        session_id: Ulid,
        pinned: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.pane_menu = None;
        let params = SessionPinParams { session_id, pinned };
        self.send_edit(
            vec![Edit::SessionPinned(session_id, pinned)],
            Request::SessionPin(params),
            "Cannot pin the pane",
            window,
            cx,
        );
    }

    /// Whether "Mark unread" applies to `session_id` (a finished agent not already in Needs you).
    pub(crate) fn can_mark_unread(&self, session_id: Ulid) -> bool {
        (self.sidebar.sessions().iter())
            .find(|s| s.id == session_id)
            .is_some_and(|session| inbox::can_mark_unread(session, &self.viewed))
    }

    /// "Mark unread" (pane menu, palette): the finished agent session is back in Needs you until
    /// its pane is focused again (ADR 0064). UI memory only, like "viewed".
    pub(crate) fn mark_unread(&mut self, session_id: Ulid, cx: &mut Context<'_, Self>) {
        if let Some(session) = (self.sidebar.sessions().iter())
            .find(|s| s.id == session_id)
            .filter(|session| inbox::can_mark_unread(session, &self.viewed))
            .cloned()
        {
            self.viewed.mark_unread(&session);
            self.sync_attention(cx);
        }
        cx.notify();
    }

    /// The preview file of tab `tab_id` becomes a kept one: a pin or a tear-off is a decision to
    /// keep it, so the next single click in the tree does not replace it.
    pub(crate) fn keep_tab_files(
        &mut self,
        tab_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let files: Vec<(Ulid, FileKey)> = (self.tabs.iter())
            .filter_map(|(project, tabs)| Some((*project, tabs.tab(tab_id)?.keys())))
            .flat_map(|(project, keys)| keys.into_iter().map(move |key| (project, key)))
            .filter_map(|(project, key)| match key {
                PaneKey::File(file) => Some((project, file)),
                _ => None,
            })
            .collect();
        for (project, file) in files {
            self.keep_leaf(project, &file, window, cx);
        }
    }

    /// "Pin" / "Unpin" of a tab (tab menu): `tab.pin`; the tab moves at once.
    pub(crate) fn pin_tab(
        &mut self,
        tab_id: Ulid,
        pinned: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.tab_menu = None;
        // A pinned tab keeps its preview file (a pin is a decision to keep it).
        if pinned {
            self.keep_tab_files(tab_id, window, cx);
        }
        let params = TabPinParams { tab_id, pinned };
        self.send_edit(
            vec![Edit::TabPinned(tab_id, pinned)],
            Request::TabPin(params),
            "Cannot pin the tab",
            window,
            cx,
        );
    }

    /// Sets (or clears) the color of `session_id`'s pane from its menu.
    pub(crate) fn set_pane_color(
        &mut self,
        session_id: Ulid,
        color: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.pane_menu = None;
        let params = (self.sidebar.sessions().iter())
            .find(|s| s.id == session_id)
            .and_then(|session| lifecycle::session_color_params(session, color));
        if let Some(params) = params {
            self.send_edit(
                vec![Edit::SessionColor(session_id, params.color.clone())],
                Request::SessionSetColor(params),
                "Cannot change the pane color",
                window,
                cx,
            );
        }
        cx.notify();
    }

    /// Opens the menu of `session_id`'s pane at `position`, focusing the pane.
    pub(crate) fn open_pane_menu(
        &mut self,
        session_id: Ulid,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.focus_session_pane(session_id);
        // Keyboard focus follows the highlighted pane (typed keys, F2, Ctrl+W).
        self.focus_pane(window, cx);
        self.begin_menu(window, cx);
        self.pane_menu = Some(PaneMenu {
            session_id,
            position,
        });
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    /// Shows `edits` at once and sends `request`, which saves them; a refusal puts the daemon's
    /// values back and toasts after `failure` (SPEC §14).
    pub(crate) fn send_edit(
        &mut self,
        edits: Vec<Edit>,
        request: Request,
        failure: &'static str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let mut sent = Vec::with_capacity(edits.len());
        for edit in edits {
            // Not listed any more: nothing to show, the daemon decides.
            if let Some(before) = self.swap_edit(edit.clone()) {
                sent.push((self.edits.begin(before, edit.clone()), edit));
            }
        }
        self.note_arrivals();
        cx.notify();
        let answer = connection.call::<IgnoredAny>(request);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |shell, cx| {
                for (token, edit) in &sent {
                    if let Some(back) = shell.edits.answered(*token, edit, answer.is_ok()) {
                        match back {
                            Edit::TaskPlace(..) => shell.board.put_back(back),
                            _ => drop(shell.swap_edit(back)),
                        }
                    }
                }
                if let Err(error) = answer {
                    tracing::warn!("{failure}: {error:#}");
                    shell.toast_error(format!("{failure}: {error:#}"), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Writes `edit` into the model that holds its field; returns the value it replaced.
    fn swap_edit(&mut self, edit: Edit) -> Option<Edit> {
        match edit {
            Edit::TabTitle(..) | Edit::TabPinned(..) | Edit::TabPlace(..) => {
                (self.tabs.values_mut()).find_map(|tabs| tabs.swap(edit.clone()))
            }
            Edit::TaskPlace(..) => self.board.swap(edit),
            Edit::CommentStatus(..) => (self.docs.values_mut())
                .map(|docs| &mut docs.comments)
                .chain(self.git.values_mut().map(|view| &mut view.comments))
                .find_map(|comments| comments.swap(edit.clone())),
            Edit::ScheduleEnabled(..) => {
                (self.schedules.values_mut()).find_map(|view| view.swap(edit.clone()))
            }
            _ => self.sidebar.swap(edit),
        }
    }

    /// Tells `arrivals` what every list holds now, so what was just added fades in.
    pub(crate) fn note_arrivals(&mut self) {
        let now = Instant::now();
        let arrivals = &mut self.arrivals;
        let sessions = self.sidebar.sessions().iter();
        arrivals.list("sessions", sessions.map(|s| ("session", s.id)), now);
        let cards = self.board.tasks().iter();
        arrivals.list("cards", cards.map(|t| ("card", t.id, t.status)), now);
        for (project, tabs) in &self.tabs {
            let ids = tabs.tabs().iter().map(|tab| ("tab", tab.id));
            arrivals.list(("tabs", project), ids, now);
        }
        for (project, view) in &self.schedules {
            if let Some(Ok(list)) = &view.list {
                let ids = list.iter().map(|s| ("schedule", s.id));
                arrivals.list(("schedules", project), ids, now);
            }
        }
        for (project, view) in &self.files {
            let folders = view.open_folders().map(|dir| ("folder", project, dir));
            arrivals.list(("folders", project, view.worktree_task_id), folders, now);
        }
        let docs = (self.docs.iter()).map(|(project, docs)| (project, "docs", &docs.comments));
        let diffs = (self.git.iter()).map(|(project, view)| (project, "diff", &view.comments));
        for (project, place, comments) in docs.chain(diffs) {
            if let comments::List::Loaded(list) = &comments.list {
                let ids = list.iter().map(|comment| ("comment", comment.id.0));
                arrivals.list((place, project, &comments.file_path), ids, now);
            }
        }
        for (project, view) in &self.git {
            if let git_view::Status::Loaded(status) = &view.status {
                let since = view.since.as_ref().map(|since| &since.checkpoint);
                let base = match since {
                    Some(_) => git_view::Group::Since,
                    None => git_view::Group::Base,
                };
                let files = [
                    (git_view::Group::Staged, &status.staged),
                    (git_view::Group::Unstaged, &status.unstaged),
                    (git_view::Group::Untracked, &status.untracked),
                    (base, &status.against_base),
                ]
                .into_iter()
                .flat_map(|(group, files)| {
                    (files.iter()).map(move |file| ("file", *project, group, file.path.as_str()))
                });
                let at = (view.worktree_task_id, view.repo.clone());
                arrivals.list(("git", project, at, view.mode, since), files, now);
            }
        }
    }

    /// Shows the unanswered edits over values the daemon just sent (events, a fresh list).
    pub(crate) fn reapply_edits(&mut self) {
        let mut edits = std::mem::take(&mut self.edits);
        edits.reapply(|edit| self.swap_edit(edit));
        self.edits = edits;
        self.note_arrivals();
    }

    /// Keys typed while renaming edit the draft; Enter commits, Esc cancels.
    pub(crate) fn rename_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        let Some(key) = find_key(&event.keystroke) else {
            return;
        };
        let Some(renaming) = self.renaming.as_mut() else {
            return;
        };
        match key {
            FindKey::Close => self.finish_rename(false, window, cx),
            FindKey::Older | FindKey::Newer => self.finish_rename(true, window, cx),
            FindKey::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    renaming.draft.insert(&text.replace(['\r', '\n'], " "));
                    cx.notify();
                }
            }
            FindKey::Insert(text) => {
                renaming.draft.insert(&text);
                cx.notify();
            }
            // Editing and caret keys; Ctrl+C / Ctrl+X copy the selection first.
            FindKey::Edit(key) => {
                copy_selection(&key, &renaming.draft, cx);
                renaming.draft.edit(&key);
                cx.notify();
            }
        }
    }

    /// Keys typed in the sidebar's filter box edit it; Esc clears it and gives the keyboard
    /// back to the pane. ↑/↓ move the highlight over the matching rows and Enter opens the
    /// highlighted one (the first match by default); with nothing typed Enter just gives the
    /// keyboard back.
    pub(crate) fn filter_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        match event.keystroke.key.as_str() {
            step @ ("up" | "down") => {
                if self.sidebar.filter().trim().is_empty() && !self.sidebar.browsing() {
                    // The first press in an empty box starts at the shown row.
                    self.browse_sidebar(window);
                } else {
                    let rows = self.side_rows(window);
                    self.sidebar
                        .move_highlight(&rows, if step == "up" { -1 } else { 1 });
                    self.side_list.reveal(self.sidebar.highlighted(&rows));
                }
                cx.notify();
                return;
            }
            // Tab / Shift+Tab walk the All / Working / Needs you chips (never typed). Ctrl+Tab
            // stays the tab switch.
            "tab" if !event.keystroke.modifiers.control && !event.keystroke.modifiers.alt => {
                let by = if event.keystroke.modifiers.shift {
                    -1
                } else {
                    1
                };
                self.sidebar.set_chip(self.sidebar.chip().step(by));
                let rows = self.side_rows(window);
                self.side_list.reveal(self.sidebar.highlighted(&rows));
                cx.notify();
                return;
            }
            // With an empty box ← / → have no caret to move: they fold / unfold the
            // highlighted row's workspace. With text they stay the caret's.
            side @ ("left" | "right")
                if self.sidebar.filter().is_empty()
                    && !self.sidebar.filtering()
                    && !event.keystroke.modifiers.modified() =>
            {
                let rows = self.side_rows(window);
                let project_id = match self.sidebar.highlighted(&rows) {
                    Some(sidebar::Target::Workspace(id)) => Some(id),
                    Some(sidebar::Target::Session(id)) => self.project_of(id),
                    None => None,
                };
                if let Some(project_id) = project_id {
                    self.sidebar.set_expanded(project_id, side == "right");
                    self.arrivals
                        .open(("workspace", project_id), Instant::now());
                    // The highlight stays on the workspace (its sessions may have gone).
                    let rows = self.side_rows(window);
                    self.sidebar.browse_from(&rows, None, Some(project_id));
                    self.side_list
                        .reveal(Some(sidebar::Target::Workspace(project_id)));
                }
                cx.notify();
                return;
            }
            _ => {}
        }
        let Some(key) = find_key(&event.keystroke) else {
            return;
        };
        match key {
            FindKey::Close => {
                self.sidebar.filter_mut().clear();
                self.focus_pane(window, cx);
            }
            FindKey::Older | FindKey::Newer => {
                let target = self.sidebar.highlighted(&self.side_rows(window));
                self.sidebar.end_browse();
                match target {
                    Some(sidebar::Target::Session(id)) => self.open_session(id, window, cx),
                    Some(sidebar::Target::Workspace(id)) => {
                        self.route_workspace(id, Then::Nothing, false, None, window, cx);
                    }
                    None => self.focus_pane(window, cx),
                }
            }
            FindKey::Paste => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    self.sidebar
                        .filter_mut()
                        .insert(&text.replace(['\r', '\n'], " "));
                }
            }
            FindKey::Insert(text) => {
                self.sidebar.filter_mut().insert(&text);
            }
            FindKey::Edit(key) => {
                copy_selection(&key, self.sidebar.filter(), cx);
                self.sidebar.filter_mut().edit(&key);
            }
        }
        // New text starts at the first match again.
        if self.sidebar.filtering() {
            let rows = self.side_rows(window);
            self.side_list.reveal(self.sidebar.highlighted(&rows));
        }
        cx.notify();
    }

    /// `tab.close` for `tab_id` of `project_id` (the active one, or any tab's ✕).
    pub(crate) fn close_tab(
        &mut self,
        project_id: Ulid,
        tab_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.close_tabs(vec![(project_id, tab_id)], window, cx);
    }

    /// `tab.close` for each (workspace, tab) of `tabs`. Files with unsaved text, then database
    /// panes with unwritten edits, ask first. The daemon removes the sessions
    /// of their panes too (ADR 0041), so a running agent among them asks once first (also across
    /// workspaces); closing the last tab of a workspace leaves a fresh empty one.
    pub(crate) fn close_tabs(
        &mut self,
        tabs: Vec<(Ulid, Ulid)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A file with unsaved text in a tab being closed asks first; the question runs this
        // close again once every one was answered (a Cancel stops it).
        let asked = (tabs.iter()).find_map(|&(project, _)| {
            let ids: Vec<Ulid> = (tabs.iter())
                .filter(|(other, _)| *other == project)
                .map(|&(_, tab_id)| tab_id)
                .collect();
            let dirty = self.dirty_on_close(project, &ids, &[]);
            (!dirty.is_empty()).then_some((project, dirty))
        });
        if let Some((project_id, dirty)) = asked {
            let again: AfterSave =
                Box::new(move |shell, window, cx| shell.close_tabs(tabs, window, cx));
            return self.leave_documents(project_id, dirty, again, window, cx);
        }
        // Database panes with unwritten edits ask once for all the tabs, after the documents.
        // Discard goes straight to `close_tabs_confirmed`, so the question is not asked again.
        self.commit_db_editors_in(&tabs, cx);
        let pending = self.pending_db_edits_in(&tabs);
        if pending > 0 {
            return self.confirm_discard_db(
                pending,
                None,
                |_| true,
                // A tab that went while the question was open is skipped: the others close.
                Box::new(move |shell, window, cx| {
                    let alive: Vec<(Ulid, Ulid)> = (tabs.into_iter())
                        .filter(|&(project, tab_id)| {
                            (shell.tabs.get(&project)).is_some_and(|t| t.tab(tab_id).is_some())
                        })
                        .collect();
                    if !alive.is_empty() {
                        shell.close_tabs_confirmed(alive, window, cx);
                    }
                }),
                window,
                cx,
            );
        }
        self.close_tabs_confirmed(tabs, window, cx);
    }

    /// Commits the open cell editors of the database panes of `tabs`, so their text counts as pending.
    pub(crate) fn commit_db_editors_in(
        &mut self,
        tabs: &[(Ulid, Ulid)],
        cx: &mut Context<'_, Self>,
    ) {
        let ids: Vec<Ulid> = tabs
            .iter()
            .filter_map(|&(project, tab_id)| self.tabs.get(&project)?.tab(tab_id))
            .flat_map(|tab| db_ids(&tab.keys()))
            .collect();
        for id in ids {
            self.commit_db_edit(id, cx);
        }
    }

    /// Unwritten cell edits in the database panes of the tabs `tabs` (workspace, tab).
    pub(crate) fn pending_db_edits_in(&self, tabs: &[(Ulid, Ulid)]) -> usize {
        tabs.iter()
            .filter_map(|&(project, tab_id)| self.tabs.get(&project)?.tab(tab_id))
            .flat_map(|tab| db_ids(&tab.keys()))
            .filter_map(|id| self.dbs.get(&id))
            .map(|ui| ui.model.pending_count())
            .sum()
    }

    /// The rest of [`Self::close_tabs`], once every question was answered.
    fn close_tabs_confirmed(
        &mut self,
        tabs: Vec<(Ulid, Ulid)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let closing: Vec<(Ulid, Ulid, Vec<Ulid>)> = (tabs.into_iter())
            .map(|(project_id, tab_id)| {
                let sessions = (self.tabs.get(&project_id))
                    .and_then(|tabs| tabs.tab(tab_id))
                    .map(Tab::sessions)
                    .unwrap_or_default();
                (project_id, tab_id, sessions)
            })
            .collect();
        let running_agent = (closing.iter())
            .flat_map(|(_, _, sessions)| sessions)
            .any(|id| {
                let known = self.sidebar.sessions().iter().find(|s| s.id == *id);
                lifecycle::close_action(known) == CloseAction::Ask
            });
        let answer = running_agent.then(|| {
            window.prompt(
                PromptLevel::Critical,
                if closing.len() == 1 {
                    "This tab has a running agent."
                } else {
                    "A tab being closed has a running agent."
                },
                Some("Closing stops the sessions in the tabs and removes them from the sidebar."),
                &workspace_menu::REMOVE_ANSWERS,
                cx,
            )
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Some(answer) = answer
                && !task_dialog::confirms_delete(answer.await.ok())
            {
                return;
            }
            for (project_id, tab_id, sessions) in closing {
                let closed = connection
                    .call::<()>(Request::TabClose(TabRef { tab_id }))
                    .await;
                let shown = Shell::answer(&this, cx, |shell, window, cx| {
                    match closed {
                        Ok(()) => {
                            for session in &sessions {
                                shell.sidebar.remove_session(*session);
                            }
                            let Some(tabs) = shell.tabs.get_mut(&project_id) else {
                                return;
                            };
                            tabs.remove(tab_id);
                            if tabs.is_empty() {
                                shell.create_tab(project_id, None, window, cx);
                            }
                            shell.sync_panes(window, cx);
                        }
                        Err(error) => {
                            tracing::warn!(%tab_id, "tab.close failed: {error:#}");
                            shell.toast_error(format!("Cannot close the tab: {error:#}"), cx);
                        }
                    }
                    cx.notify();
                });
                if shown.is_none() {
                    return;
                }
            }
        })
        .detach();
    }

    /// "Close others" / "Close tabs to the right" of `tab_id`'s menu: it becomes the active tab
    /// and the unpinned tabs besides it (or after it) close.
    pub(crate) fn close_other_tabs(
        &mut self,
        tab_id: Ulid,
        right_only: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.tab_menu = None;
        let Some(project_id) = self.workspace_in(window) else {
            return;
        };
        // Only the tabs of the same window: those in another one are not on this strip.
        let targets = (self.tabs.get(&project_id).into_iter())
            .flat_map(|tabs| {
                tabs.close_targets(tab_id, right_only, self.same_window(project_id, tab_id))
            })
            .map(|target| (project_id, target))
            .collect();
        if let Some(tabs) = self.active_tabs_mut(window) {
            tabs.activate(tab_id);
        }
        self.sync_panes(window, cx);
        self.close_tabs(targets, window, cx);
        cx.notify();
    }

    pub(crate) fn close_focused_pane(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        match self.focused_key(window) {
            Some(PaneKey::Session(session)) => self.close_pane(session, window, cx),
            Some(PaneKey::File(file)) => {
                if let Some((project_id, _)) = self.tab_scope(window) {
                    self.close_file_pane(project_id, file, window, cx);
                }
            }
            Some(PaneKey::Diff) => {
                if let Some((project_id, _)) = self.tab_scope(window) {
                    self.close_git_diff(project_id, window, cx);
                }
            }
            Some(PaneKey::Web(id)) => self.close_web_pane(id, window, cx),
            Some(PaneKey::Db(id)) => self.close_db_pane(id, window, cx),
            Some(PaneKey::Meeting(id)) => self.close_meeting_pane(id, window, cx),
            Some(PaneKey::Review) => {
                if let Some((project_id, _)) = self.tab_scope(window) {
                    self.remove_leaf(project_id, PaneKey::Review, window, cx);
                }
            }
            Some(key @ (PaneKey::E2e(_) | PaneKey::Pr(_))) => {
                self.close_keyed_pane(&key, window, cx)
            }
            Some(PaneKey::Tools(id)) => self.close_tools_pane(id, window, cx),
            Some(PaneKey::Finding) => {
                if let Some((project_id, _)) = self.tab_scope(window) {
                    self.remove_leaf(project_id, PaneKey::Finding, window, cx);
                }
            }
            None => {}
        }
    }

    /// Closes the pane of `session`: an exited session's pane just goes, a shell is killed,
    /// a running agent asks whether to kill it or only hide the pane (SPEC §10).
    pub(crate) fn close_pane(
        &mut self,
        session: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let known = self.sidebar.sessions().iter().find(|s| s.id == session);
        match lifecycle::close_action(known) {
            CloseAction::Remove => self.remove_pane(session, window, cx),
            CloseAction::Kill => {
                self.remove_pane(session, window, cx);
                self.kill(session, window, cx);
            }
            CloseAction::Ask => {
                let answer = window.prompt(
                    PromptLevel::Critical,
                    "This session is still running.",
                    Some("Kill it, or hide the pane and keep it running in the sidebar."),
                    &CloseChoice::ANSWERS,
                    cx,
                );
                cx.spawn_in(window, async move |this, cx| {
                    let choice = CloseChoice::from_answer(answer.await.ok());
                    let _ = Shell::answer(&this, cx, |shell, window, cx| match choice {
                        CloseChoice::Kill => {
                            shell.remove_pane(session, window, cx);
                            // It may have exited while the dialog was open.
                            if !shell.is_exited(session) {
                                shell.kill(session, window, cx);
                            }
                        }
                        CloseChoice::Hide => shell.remove_pane(session, window, cx),
                        CloseChoice::Cancel => {}
                    });
                })
                .detach();
            }
        }
    }

    /// Closes a pane whose key names one leaf, in whatever workspace it is.
    pub(crate) fn close_keyed_pane(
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

    /// Takes the pane of `key` out of its tab's layout in workspace `project_id` (a session
    /// itself is untouched; file keys are workspace-relative, so the workspace is needed). A
    /// tab of the shown workspace left without panes closes too. No question: a caller that
    /// closes (rather than moves) a file asks first (`close_file_pane`, `close_tabs`).
    pub(crate) fn remove_leaf(
        &mut self,
        project_id: Ulid,
        key: PaneKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let closed = (self.tabs.get_mut(&project_id))
            .and_then(|tabs| tabs.close_leaf(&key))
            .map(|write| (project_id, write));
        if let Some((project_id, write)) = closed {
            let emptied = write.layout.is_null().then_some(write.tab_id);
            // Saved first: requests go out in call order, so `tab.close` sees no panes and
            // leaves a hidden session alive.
            self.save_layout(project_id, write, window, cx);
            // A tab in a detached window closes too, whichever workspace a Space window shows.
            if let Some(tab_id) = emptied
                && (self.workspace_in(window) == Some(project_id)
                    || self.is_detached_tab(project_id, tab_id))
            {
                self.close_tab(project_id, tab_id, window, cx);
            }
        }
        self.sync_panes(window, cx);
        cx.notify();
    }

    /// Takes the pane of `session` out of its tab's layout (the session itself is untouched).
    pub(crate) fn remove_pane(
        &mut self,
        session: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some((project_id, _)) = self.tab_of_session(session) {
            self.remove_leaf(project_id, PaneKey::Session(session), window, cx);
        }
    }

    /// The files of `project_id` that would be lost, with unsaved text, if the tabs `tab_ids`
    /// and the leaves `keys` closed (moves leave them open and are not asked about).
    pub(crate) fn dirty_on_close(
        &self,
        project_id: Ulid,
        tab_ids: &[Ulid],
        keys: &[PaneKey],
    ) -> Vec<FileKey> {
        let (Some(tabs), Some(docs)) =
            (self.tabs.get(&project_id), self.documents.get(&project_id))
        else {
            return Vec::new();
        };
        documents::needs_save_question(
            &documents::open_files(tabs),
            &documents::open_files_without(tabs, tab_ids, keys),
            docs,
        )
    }

    /// Closes the pane of `file` (its ✕, Ctrl+W, the "removed" Close): unsaved text asks
    /// Save / Don't save / Cancel first.
    pub(crate) fn close_file_pane(
        &mut self,
        project_id: Ulid,
        file: FileKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = PaneKey::File(file);
        let dirty = self.dirty_on_close(project_id, &[], std::slice::from_ref(&key));
        let then: AfterSave =
            Box::new(move |shell, window, cx| shell.remove_leaf(project_id, key, window, cx));
        self.leave_documents(project_id, dirty, then, window, cx);
    }

    /// `session.kill`; a failure toasts.
    pub(crate) fn kill(
        &mut self,
        session_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let killed = connection.call::<()>(Request::SessionKill(SessionKillParams {
            session_id,
            force: false,
        }));
        cx.spawn_in(window, async move |this, cx| {
            if let Err(error) = killed.await {
                tracing::warn!(%session_id, "session.kill failed: {error:#}");
                let _ = this.update(cx, |shell, cx| {
                    shell.toast_error(format!("Cannot kill the session: {error:#}"), cx);
                });
            }
        })
        .detach();
    }

    /// ✕ on a sidebar session: a running one asks first (removing stops it); then
    /// `session.remove` hides it for good and its pane closes. Its log stays on disk.
    pub(crate) fn remove_session(
        &mut self,
        session_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let answer = (!self.is_exited(session_id)).then(|| {
            window.prompt(
                PromptLevel::Critical,
                "This session is still running.",
                Some("Removing it from the sidebar stops it."),
                &workspace_menu::REMOVE_ANSWERS,
                cx,
            )
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Some(answer) = answer
                && !task_dialog::confirms_delete(answer.await.ok())
            {
                return;
            }
            let removed = connection
                .call::<()>(Request::SessionRemove(SessionRef { session_id }))
                .await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| match removed {
                Ok(()) => {
                    shell.sidebar.remove_session(session_id);
                    shell.remove_pane(session_id, window, cx);
                }
                Err(error) => {
                    tracing::warn!(%session_id, "session.remove failed: {error:#}");
                    shell.toast_error(format!("Cannot remove the session: {error:#}"), cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// ⌫ in the sidebar header: after one confirmation, `session.remove` each idle agent and
    /// terminal (which stops it) and close its pane, like [`Shell::remove_session`].
    pub(crate) fn remove_idle_agents(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let ids = self.sidebar.idle_agents_and_terminals();
        if ids.is_empty() {
            return;
        }
        let answer = window.prompt(
            PromptLevel::Critical,
            &format!("Remove {} idle agents and terminals?", ids.len()),
            Some("They are stopped and their panes close."),
            &workspace_menu::REMOVE_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if !task_dialog::confirms_delete(answer.await.ok()) {
                return;
            }
            for session_id in ids {
                let removed = connection
                    .call::<()>(Request::SessionRemove(SessionRef { session_id }))
                    .await;
                let _ = Shell::answer(&this, cx, |shell, window, cx| match removed {
                    Ok(()) => {
                        shell.sidebar.remove_session(session_id);
                        shell.remove_pane(session_id, window, cx);
                    }
                    Err(error) => {
                        tracing::warn!(%session_id, "session.remove failed: {error:#}");
                        shell.toast_error(format!("Cannot remove the session: {error:#}"), cx);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }
}
