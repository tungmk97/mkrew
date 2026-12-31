//! Focus, modals and attaching terminal panes.

use crate::shell::media_pane::{MediaPane, MediaSlot};
use crate::*;
use mkrew_ui::pr_view::pane::{OverviewItem, Section};
use mkrew_ui::pr_view::reply::{PrField, PrFocus};
use mkrew_ui::window_mode::{self, Cover};

impl Shell {
    /// Whether a modal dialog is open (it keeps the keyboard).
    pub(crate) fn modal_open(&self) -> bool {
        self.settings_dialog.is_some() || self.dialog_beside_settings()
    }

    /// A dialog other than Settings is open.
    pub(crate) fn dialog_beside_settings(&self) -> bool {
        self.task_dialog.is_some()
            || self.undo_dialog.is_some()
            || self.worktree_dialog.is_some()
            || self.compare.is_some()
            || self.turns_dialog.is_some()
            || self.git_discard.is_some()
            || self.git_base.is_some()
            || self.add_workspace.is_some()
            || self.plan_dialog.is_some()
            || self.machine_dialog.is_some()
            || self.phone_open
            || self.ports_dialog.is_some()
            || self.broadcast.is_some()
            || self.ask.is_some()
            || self.history.is_some()
            || self.doc_dialog.is_some()
            || self.fix_dialog.is_some()
            || self.diagram_dialog.is_some()
            || self.palette.is_some()
            || self.prompt_picker.is_some()
            || self.slash_picker.is_some()
            || self.run_setup.is_some()
            || self.db_dialog.is_some()
            || self.pr_connect.is_some()
            || self.pr_submit.is_some()
            || self.pr_merge.is_some()
            || self.schedule_dialog.is_some()
            || self.keywords.is_some()
            || self.open_ask.is_some()
            || self.split_picker.is_some()
    }

    /// The `/` picker, the prompt picker or the `@` file picker is open.
    pub(crate) fn picker_open(&self) -> bool {
        self.prompt_picker.is_some() || self.slash_picker.is_some()
    }

    /// The window that draws the open palette or picker (they can open in a detached window).
    pub(crate) fn popup_host(&self) -> Option<HostId> {
        if self.palette.is_some() {
            Some(self.palette_host)
        } else {
            self.picker_open().then_some(self.picker_host)
        }
    }

    /// The window that shows the open dialog, palette or picker; `None` with none open.
    pub(crate) fn modal_window(&self) -> Option<HostId> {
        if !self.modal_open() {
            return None;
        }
        Some(if let Some(popup) = self.popup_host() {
            popup
        } else if self.split_picker.is_some() {
            self.palette_host
        } else if let Some(ask) = &self.open_ask {
            ask.host
        } else {
            // Its first frame has not chosen yet: it will take the primary window.
            self.modal_host.unwrap_or_else(|| self.primary_host())
        })
    }

    /// Whether `host`'s controls work while a dialog is open or the connection is down.
    pub(crate) fn cover(&self, host: HostId) -> Cover {
        window_mode::cover(host, self.modal_window(), self.reconnecting())
    }

    /// Brings the window showing the open dialog forward when it is not `window`: input here
    /// waits for that dialog, and nothing else in this window says so. `false` when there is no
    /// such window.
    pub(crate) fn raise_modal(&self, window: &Window, cx: &mut Context<'_, Self>) -> bool {
        let here = self.host_of(window);
        let Some(shown) = self.modal_window().filter(|shown| *shown != here) else {
            return false;
        };
        self.in_window(shown, cx, |_, window, _| window.activate_window());
        true
    }

    /// A picker or dialog is painted over the task dialog: its Prompt box takes no OS file
    /// drop (the capture-phase drag listeners ignore the cover's occlusion).
    pub(crate) fn prompt_box_covered(&self) -> bool {
        self.prompt_picker.is_some()
            || self.slash_picker.is_some()
            || self.palette.is_some()
            || self.settings_dialog.is_some()
    }

    /// A dialog control (a button, a chip) has the keyboard, not the dialog's own text: the
    /// dialog's text fields must neither show a caret nor take keys.
    pub(crate) fn dialog_control_focused(&self, window: &Window) -> bool {
        !self.dialog_focus.is_focused(window)
    }

    /// Drops an auto-repeating Enter / Space while a control has the keyboard: gpui clicks a
    /// focused control on the release of an Enter / Space it saw pressed, so the Enter that
    /// opened a dialog, held a moment too long, must not click what has focus
    /// ([`dialog_focus::blocks_repeat`]). In the dialog's own text a held Enter is typing.
    pub(crate) fn dialog_guard(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.dialog_focus.is_focused(window)
            && dialog_focus::blocks_repeat(&event.keystroke, event.is_held)
        {
            cx.stop_propagation();
        }
    }

    /// The dialog-level keys of `event` ([`dialog_focus::nav`]): Tab / Shift+Tab move to the
    /// next / previous control and wrap inside the dialog, and a focused control takes Enter,
    /// Space and typing. `edge`: the dialog's own fields have none left in that direction. When
    /// the move lands back on the dialog's own text, `enter(self, forward)` puts its caret on the
    /// first (Tab) or last (Shift+Tab) field. `true` = handled: the dialog's own key handler
    /// must return.
    pub(crate) fn dialog_nav(
        &mut self,
        event: &KeyDownEvent,
        edge: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        enter: impl FnOnce(&mut Self, bool),
    ) -> bool {
        let on_control = !self.dialog_focus.is_focused(window);
        match dialog_focus::nav(&event.keystroke, on_control, edge) {
            Nav::Pass => false,
            Nav::Absorb => {
                cx.stop_propagation();
                true
            }
            Nav::Move(forward) => {
                cx.stop_propagation();
                if forward {
                    window.focus_next(cx);
                } else {
                    window.focus_prev(cx);
                }
                if self.dialog_focus.is_focused(window) {
                    enter(self, forward);
                }
                cx.notify();
                true
            }
        }
    }

    /// Closes every transient popover menu without moving the keyboard; see
    /// [`Self::dismiss_menus`] for the version that gives it back. Called by every bound command
    /// through `dismiss_menus`.
    pub(crate) fn close_menus(&mut self) {
        self.tab_menu = None;
        self.group_menu = None;
        self.menu_host = self.primary_host();
        self.layout_menu = None;
        self.pane_menu = None;
        self.share_menu = None;
        self.workspace_menu = None;
        self.file_menu = None;
        self.run_menu = None;
        self.workspace_switcher = false;
        self.need_you_menu = false;
        self.new_menu = false;
        self.run_with = None;
        self.fan_out = None;
        self.card_menu = None;
        self.git_menu = None;
        self.db_menu = None;
        self.meeting_menu = None;
        self.e2e_menu = None;
        self.security_menu = None;
        self.schedule_menu = None;
        self.schedule_repeat_menu = false;
        self.db_cell_menu = None;
        self.db_picker = None;
        self.pr_menu = None;
        self.pr_file_menu = None;
        self.menu_return = None;
        self.menu_selected = None;
        self.menu_swatch = 0;
        self.menu_pending = None;
    }

    /// The views the right panel is drawn next to.
    pub(crate) fn panel_view(&self, host: HostId) -> bool {
        self.view(host) == View::Terminals
    }

    /// The right panel is drawn in `host`.
    pub(crate) fn panel_shown(&self, host: HostId) -> bool {
        self.panel(host).open && self.panel_view(host)
    }

    /// The right panel's tab on screen: a kept Session tab shows Files while
    /// `[features] session` is off.
    pub(crate) fn panel_tab(&self, host: HostId) -> PanelTab {
        match self.panel(host).tab {
            PanelTab::Session if !self.features.session => PanelTab::Files,
            tab => tab,
        }
    }

    /// The right panel of `host` shows the file tree.
    pub(crate) fn file_tree_shown(&self, host: HostId) -> bool {
        self.panel_shown(host) && self.panel_tab(host) == PanelTab::Files
    }

    /// Some of `host`'s workspace's files are drawn (a file pane or the tree), so they
    /// follow `git.changed` and refresh when they come back.
    pub(crate) fn files_on_screen(&self, host: HostId) -> bool {
        self.file_tree_shown(host) || !self.visible_files().is_empty()
    }

    /// The right panel of `host` shows the Git list (header, changes or History, commit box).
    pub(crate) fn git_panel_shown(&self, host: HostId) -> bool {
        self.panel_shown(host) && self.panel(host).tab == PanelTab::Git
    }

    /// The right panel of `host` shows the Security tab.
    pub(crate) fn security_shown(&self, host: HostId) -> bool {
        self.panel_shown(host) && self.panel(host).tab == PanelTab::Security
    }

    /// The right panel of `host` shows the Schedules tab.
    pub(crate) fn schedules_shown(&self, host: HostId) -> bool {
        self.panel_shown(host) && self.panel(host).tab == PanelTab::Schedules
    }

    /// Some of `host`'s workspace's Git is drawn (the panel's list or a diff pane), so it
    /// follows `git.changed` and refreshes when it comes back (SPEC §12B).
    pub(crate) fn git_shown(&self, host: HostId) -> bool {
        self.diff_on_screen(host) || self.git_panel_shown(host)
    }

    /// The pane the Session tab of `host` describes: the active tab's focused pane, also
    /// while a file or the diff has the focus (unlike `focused_session`, which is where keys
    /// go).
    pub(crate) fn panel_session(&self, host: HostId) -> Option<Ulid> {
        let tabs = self.tabs.get(&self.workspace_of(host)?)?;
        tabs.active()?.focused_session()
    }

    /// The active tab's focused pane is the diff (like [`Self::panel_session`]: not tied to a
    /// window).
    pub(crate) fn panel_diff_focused(&self, project_id: Ulid) -> bool {
        (self.tabs.get(&project_id))
            .and_then(|tabs| tabs.active())
            .is_some_and(|tab| tab.focused() == Some(&PaneKey::Diff))
    }

    /// Every session on screen with the window that shows it: each Space window's tab (none
    /// for a hidden window or while it shows another view) and the visible detached tabs.
    pub(crate) fn hosted_sessions(&self) -> Vec<(HostId, Ulid)> {
        let mut hosted: Vec<(HostId, Ulid)> = Vec::new();
        for (key, _) in self.spaces_shown() {
            let space = HostId::Space(key);
            let tabs = (self.workspace_of(space))
                .filter(|_| self.view(space) == View::Terminals)
                .and_then(|id| self.tabs.get(&id));
            let sessions = on_screen(self.space_visible(space), tabs);
            hosted.extend(sessions.into_iter().map(|session| (space, session)));
        }
        for tab in self.detached.visible_tabs() {
            let DockTab::Terminal { project, tab_id } = tab;
            let Some(shown) = self.tabs.get(&project).and_then(|tabs| tabs.tab(tab_id)) else {
                continue;
            };
            let Some(key) = self.detached.window_of(&tab) else {
                continue;
            };
            let host = HostId::Detached(key);
            hosted.extend(
                shown
                    .shown_sessions()
                    .into_iter()
                    .map(|session| (host, session)),
            );
        }
        hosted
    }

    /// The panes on screen, by the rule of [`Self::hosted_sessions`].
    pub(crate) fn keys_on_screen(&self) -> Vec<PaneKey> {
        let spaces = (self.spaces_shown()).filter_map(|(key, _)| {
            let space = HostId::Space(key);
            (self.space_visible(space) && self.view(space) == View::Terminals)
                .then(|| self.tabs.get(&self.workspace_of(space)?)?.active())?
        });
        let detached = self.detached.visible_tabs().into_iter().filter_map(|tab| {
            let DockTab::Terminal { project, tab_id } = tab;
            self.tabs.get(&project)?.tab(tab_id)
        });
        spaces.chain(detached).flat_map(|tab| tab.shown()).collect()
    }

    /// The Meeting panes on screen.
    pub(crate) fn meetings_on_screen(&self) -> Vec<Ulid> {
        (self.keys_on_screen().into_iter())
            .filter_map(|key| match key {
                PaneKey::Meeting(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    /// Every file pane drawn now, with its leaf's Markdown mode: each shown Space window's
    /// active tab (while it shows Terminals) and the visible detached tabs.
    pub(crate) fn visible_files(&self) -> Vec<(Ulid, FileKey, Option<MdMode>)> {
        let mut shown = Vec::new();
        let mut add = |project: Ulid, tab: &Tab| {
            let Some(layout) = tab.layout() else {
                return;
            };
            for key in tab.shown() {
                if let PaneKey::File(file) = &key {
                    let md = match layout.leaf_of(&key) {
                        Some(Leaf::File { md, .. }) => *md,
                        _ => None,
                    };
                    shown.push((project, file.clone(), md));
                }
            }
        };
        for (key, project) in self.spaces_shown() {
            let space = HostId::Space(key);
            if self.space_visible(space)
                && self.view(space) == View::Terminals
                && let Some(project) = project
                && let Some(tab) = self.tabs.get(&project).and_then(Tabs::active)
            {
                add(project, tab);
            }
        }
        for dock in self.detached.visible_tabs() {
            let DockTab::Terminal { project, tab_id } = dock;
            if let Some(tab) = self.tabs.get(&project).and_then(|tabs| tabs.tab(tab_id)) {
                add(project, tab);
            }
        }
        shown
    }

    /// The docs follow the layouts: one whose leaf left every layout goes unless it has unsaved
    /// text; a file pane about to be drawn has its doc and view state, and its file is read the
    /// first time (the `Doc` is `stale` until then). A pane no longer waits for a tab strip to
    /// ask for its read.
    pub(crate) fn sync_documents(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        for (project, tabs) in &self.tabs {
            // Tabs still loading list no leaves yet: nothing may be dropped.
            if self.loading_tabs.contains(project) {
                continue;
            }
            if let Some(docs) = self.documents.get_mut(project) {
                docs.retain_open(&documents::open_files(tabs));
            }
        }
        let documents = &self.documents;
        self.doc_views.retain(|(project, path), _| {
            documents
                .get(project)
                .is_some_and(|docs| docs.get(path).is_some())
        });
        let visible = self.visible_files();
        // A Split file whose tab was left builds its page without waiting for the pause.
        let mut hidden = Vec::new();
        for (project, docs) in &mut self.documents {
            let drawn: Vec<FileKey> = (visible.iter())
                .filter(|(id, ..)| id == project)
                .map(|(_, file, _)| file.clone())
                .collect();
            hidden.extend((docs.release_hidden(&drawn).into_iter()).map(|file| (*project, file)));
        }
        for (project, file) in hidden {
            self.build_preview(project, &file, window, cx);
        }
        for (project, file, md) in visible {
            if media::shows_media(&file.path, md) {
                let slot = MediaSlot {
                    project_id: project,
                    file: file.clone(),
                    floating: false,
                };
                self.media_panes
                    .entry(slot)
                    .or_insert_with(|| MediaPane::new(cx));
                self.want_media(project, &file, window, cx);
                continue;
            }
            self.ensure_doc(project, &file, md, cx);
            if (self.doc_mut(project, &file)).is_some_and(documents::Doc::take_read) {
                self.read_file(project, file, window, cx);
            }
        }
        let tabs = &self.tabs;
        let gone: Vec<MediaSlot> = (self.media_panes.keys())
            .filter(|slot| {
                !slot.floating
                    && !(tabs.get(&slot.project_id)).is_some_and(|tabs| {
                        documents::open_files(tabs).contains(&slot.file)
                            && self.is_media_leaf(slot.project_id, &slot.file)
                    })
            })
            .cloned()
            .collect();
        for slot in gone {
            self.drop_media_pane(&slot, window, cx);
        }
        // An open file pane of a worktree, shown or not, keeps its watcher.
        self.sync_watches(cx);
    }

    /// Attaches the sessions on screen in any window (live ones, or already attached; none
    /// for a hidden window or while its Space window shows another view) and detaches all others
    /// (SPEC §10), then focuses the focused pane of `window`.
    pub(crate) fn sync_panes(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        // A hovered row whose tree is no longer drawn never gets its hover end.
        if self.media_hover.is_some() && self.media_hover_shown().is_none() {
            self.end_media_hover(cx);
        }
        self.keep_space_active_visible();
        self.prune_detached(cx);
        self.sync_documents(window, cx);
        self.sync_browsers(cx);
        self.sync_dbs(window, cx);
        self.sync_meetings(window, cx);
        self.sync_review(window, cx);
        self.sync_e2es(window, cx);
        self.sync_prs(window, cx);
        self.watch_pr_drafts(window, cx);
        self.sync_tools(window, cx);
        self.sync_security(window, cx);
        self.start_db_loads(window, cx);
        let hosted = self.hosted_sessions();
        let here = self.host_of(window);
        let visible: Vec<Ulid> = hosted.iter().map(|&(_, session)| session).collect();
        for session in self.router.wanted() {
            if visible.contains(&session) {
                continue;
            }
            if self.router.forget(session)
                && let Some(connection) = &self.connection
            {
                detach(connection, session, cx);
            }
            self.panes.remove(&session);
        }
        self.attach_errors.retain(|id, _| visible.contains(id));
        for &session in &visible {
            let skip = self.router.is_wanted(session)
                || self.attach_errors.contains_key(&session)
                || self.is_exited(session);
            if skip {
                continue;
            }
            match hosted.iter().find(|(_, s)| *s == session) {
                // A pane is built in the window that shows it.
                Some(&(host, _)) if host != here => {
                    self.in_window(host, cx, move |shell, window, cx| {
                        if !shell.router.is_wanted(session) {
                            shell.attach(session, window, cx);
                        }
                    });
                }
                _ => self.attach(session, window, cx),
            }
        }
        // A Diff leaf that came on screen (opened, restored, its tab shown) loads Git, as the
        // old Diff view did when it was shown; the Git panel's tab keeps its own Git fresh, so a
        // diff beside it must not re-request (the new diff would reset the list's scroll).
        let host = self.space_host(window);
        let drawn = self.diff_on_screen(host);
        let before = self.hosts.get_mut(&host).map(|ui| {
            let before = ui.diff_drawn;
            ui.diff_drawn = drawn;
            before
        });
        let came = drawn && before == Some(false);
        let changed = before.is_some_and(|before| before != drawn);
        if came
            && !self.git_panel_shown(self.space_host(window))
            && let Some(project_id) = self.workspace_in(window)
        {
            self.refresh_git(project_id, window, cx);
        }
        // A task-worktree watch follows what Git shows (`git_shown`).
        if changed {
            self.sync_watches(cx);
        }
        // A pane view lives while its tab, in its window, draws its leaf (a zoom drops the
        // others' views; they are made again when the zoom ends).
        let live: HashSet<super::pane_view::PaneSlot> = (self.tabs.iter())
            .flat_map(|(project_id, tabs)| {
                tabs.tabs().iter().flat_map(move |tab| {
                    tab.rects()
                        .into_iter()
                        .map(move |(key, _)| (*project_id, tab.id, key))
                })
            })
            // A tab no window draws (its workspace has no Space window) keeps no view.
            .filter_map(|(project_id, tab_id, key)| {
                Some(super::pane_view::PaneSlot {
                    host: self.terminal_host(project_id, tab_id)?,
                    project_id,
                    tab_id,
                    key,
                })
            })
            .collect();
        self.pane_views
            .get_mut()
            .retain(|slot, _| live.contains(slot));
        let drawn: HashSet<Ulid> = (self.pane_views.get_mut().keys())
            .filter_map(|slot| slot.key.session())
            .collect();
        cx.global::<MenuAnchors>()
            .retain_panes(|session| drawn.contains(&session));
        self.focus_pane(window, cx);
    }

    /// Platform text input (IME, Unikey) for the field focused by `focus`, fed to `on_key`.
    /// Put it inside the field; only the focused field's handler is registered.
    pub(crate) fn typing(
        &self,
        focus: &FocusHandle,
        on_key: ime::OnKey<Self>,
        cx: &Context<'_, Self>,
    ) -> impl IntoElement + use<> {
        typing_input(focus, on_key, &self.ime_marked, &self.typing_target, cx)
    }

    /// Gives `focus` the keyboard of `window` for something that came on screen by itself, as
    /// from a link or a notification. An open dialog or confirmation keeps the keyboard.
    pub(crate) fn focus_unless_dialog(
        &self,
        focus: &FocusHandle,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if window.has_active_prompt() || self.modal_window() == Some(self.host_of(window)) {
            // Puts it back into the dialog, should it have left.
            self.focus_pane(window, cx);
        } else {
            window.focus(focus, cx);
        }
    }

    pub(crate) fn focus_pane(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        // An open confirmation keeps the keyboard; it hands focus back when answered.
        if window.has_active_prompt() {
            return;
        }
        // A modal dialog keeps the keyboard of its window until it closes (the other windows
        // keep theirs); the history's replay pane takes it (copy, find, scrollback), its unbound
        // keys bubble to the dialog.
        let modal_here = self.modal_window() == Some(self.host_of(window));
        if modal_here
            && self.history.as_ref().is_some_and(HistoryDialog::shows_log)
            && let Some(pane) = &self.history_pane
        {
            pane.update(cx, |pane, cx| pane.focus(window, cx));
            return;
        }
        if modal_here {
            window.focus(&self.dialog_focus, cx);
            return;
        }
        // A pane is back on the screen: what was held over a new connection is done. A pull
        // request pane decides below about its held field.
        if let Some(key) = self.focused_key(window) {
            self.held_notes.borrow_mut().release(self.host_of(window));
            if !matches!(key, PaneKey::Pr(_)) {
                self.held_pr.borrow_mut().release(self.host_of(window));
            }
        }
        // The panes' connection is dead: the keyboard stays with the window until it is back.
        // But not out of the meeting notes: they are kept until the daemon is there again, and
        // the call goes on while the user types. Nor out of a field of a pull request.
        if self.reconnecting()
            && !self.typing_meeting_notes(window)
            && self.focused_pr_field(window).is_none()
        {
            window.focus(&self.focus_handle, cx);
            return;
        }
        // The page covers the panes; a button of it keeps the keyboard.
        let host = self.host_of(window);
        if host.space().is_some() && self.view(host) == View::PullRequests {
            if !self.pr_page_focus.contains_focused(window, cx) {
                window.focus(&self.pr_page_focus, cx);
            }
            return;
        }
        // A media view keeps the keyboard on its view (zoom, copy).
        if let Some(slot) = self.focused_media(window) {
            match self.media_panes.get(&slot) {
                Some(pane) => window.focus(&pane.focus, cx),
                None => window.focus(&self.focus_handle, cx),
            }
            return;
        }
        // A file pane keeps the keyboard in its editor.
        if let Some((project_id, path)) = self.focused_doc(window) {
            match self.doc_view(project_id, &path) {
                Some(view) => window.focus(&view.editor_focus, cx),
                None => window.focus(&self.focus_handle, cx),
            }
            return;
        }
        // A browser pane keeps the keyboard on its pane (the page takes it on a click).
        if let Some(PaneKey::Web(id)) = self.focused_key(window)
            && let Some(browser) = self.browsers.get(&id)
        {
            // Typing an address keeps the field's keyboard.
            if !browser.address_focus.is_focused(window) {
                window.focus(&browser.focus, cx);
            }
            return;
        }
        // A database pane keeps the keyboard on its pane; the pane's `model.focus` says which
        // of its fields the keys reach.
        if let Some(PaneKey::Db(id)) = self.focused_key(window)
            && let Some(ui) = self.dbs.get(&id)
        {
            window.focus(&ui.focus, cx);
            return;
        }
        if let Some(PaneKey::E2e(id)) = self.focused_key(window)
            && let Some(ui) = self.e2es.get(&id)
        {
            window.focus(&ui.focus, cx);
            return;
        }
        if let Some(PaneKey::Pr(id)) = self.focused_key(window)
            && let Some(ui) = self.pr_panes.get(&id)
        {
            // A field held over a new connection gets the keyboard back; a field or a button
            // of the pane that has it keeps it.
            let typing = (self.focused_pr_field(window)).is_some_and(|(pane, _)| pane == id);
            let inside = ui.focus.contains_focused(window, cx);
            let host = self.host_of(window);
            let decided = self.held_pr.borrow_mut().focus(host, id, typing, inside);
            let (card, block) = match decided {
                PrFocus::Keep => return,
                PrFocus::Field(PrField::Reply(thread)) => {
                    (ui.cards.get(&thread), Some(OverviewItem::Thread(thread)))
                }
                PrFocus::Field(PrField::Draft(draft)) => (
                    ui.draft_cards.get(&draft).map(|card| &card.ui),
                    Some(OverviewItem::Draft(draft)),
                ),
                PrFocus::Pane => (None, None),
            };
            match card {
                Some(card) => {
                    // The Overview draws only what is near the view.
                    if ui.model.section == Section::Overview
                        && card.seen.get().is_none()
                        && let Some(block) = block
                    {
                        ui.overview.show(block);
                        cx.notify();
                    }
                    card.reveal.set(true);
                    window.focus(&card.focus, cx);
                }
                None => window.focus(&ui.focus, cx),
            }
            return;
        }
        if let Some(PaneKey::Tools(id)) = self.focused_key(window)
            && let Some(ui) = self.tools.get(&id)
        {
            // A click on one of the pane's own buttons keeps the keyboard there.
            if !ui.focus.contains_focused(window, cx) {
                window.focus(&ui.focus, cx);
            }
            return;
        }
        if self.focused_key(window) == Some(PaneKey::Finding)
            && let Some((project, _)) = self.tab_scope(window)
            && let Some(ui) = self.findings.get(&project)
        {
            window.focus(&ui.focus, cx);
            return;
        }
        if let Some(PaneKey::Meeting(id)) = self.focused_key(window)
            && let Some(ui) = self.meetings.get(&id)
        {
            // A click on one of the pane's own fields keeps the keyboard there.
            if !ui.focus.contains_focused(window, cx) {
                window.focus(&ui.focus, cx);
            }
            return;
        }
        if self.review_focused(window) {
            // A click on a button or field of the pane keeps the keyboard there.
            if !self.review.focus.contains_focused(window, cx) {
                window.focus(&self.review.focus, cx);
            }
            return;
        }
        // The Git keyboard: the panel's list, or the diff pane itself while the panel's Git
        // tab is not drawn (both track `git_focus`).
        if self.focused_diff(window).is_some() {
            window.focus(&self.git_focus, cx);
            return;
        }
        // The keyboard moved to another session: the handed-off composer lets go of it. Not
        // when this window does not show that composer's pane.
        if let Some(to) = self.focused_session(window)
            && let Some(from) = self.handed_off.get()
            && from != to
            && (self.tab_of_session(from))
                .and_then(|(project, tab)| self.terminal_host(project, tab))
                == Some(self.host_of(window))
        {
            self.handed_off.set(None);
        }
        // A pane in Chat mode keeps its terminal out of the tree: the keys go to its composer.
        // So does a composer that just got a draft from outside (`handed_off`).
        if let Some(session) = self.focused_session(window)
            && (self.chat_session(session)
                || (self.handed_off.get() == Some(session)
                    && self.composer_focus.is_focused(window)))
            && self.composers.shown(session).is_some()
        {
            window.focus(&self.composer_focus, cx);
            return;
        }
        match self
            .focused_session(window)
            .and_then(|session| self.panes.get(&session))
        {
            Some(pane) => pane.update(cx, |pane, cx| pane.focus(window, cx)),
            None => window.focus(&self.focus_handle, cx),
        }
    }

    /// `session.attach`; frames arriving before the reply are buffered by the router.
    pub(crate) fn attach(
        &mut self,
        session: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(generation) = self.router.begin_attach(session) else {
            return;
        };
        let attach = connection.call::<SessionAttachResult>(Request::SessionAttach(SessionRef {
            session_id: session,
        }));
        cx.spawn_in(window, async move |this, cx| {
            let attached = attach.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let attached = match attached {
                    Ok(attached) => attached,
                    Err(error) => {
                        if shell.router.fail_attach(session, generation) {
                            tracing::warn!(%session, "session.attach failed: {error:#}");
                            shell.attach_errors.insert(session, format!("{error:#}"));
                            cx.notify();
                        }
                        return;
                    }
                };
                let Some(buffered) = shell.router.finish_attach(session, generation) else {
                    // Hidden meanwhile (and not wanted again, or the router would have kept
                    // this attach): drop the daemon's attachment.
                    if !shell.router.is_wanted(session) {
                        detach(&connection, session, cx);
                    }
                    return;
                };
                let snapshot = buffered.snapshot.unwrap_or(attached.snapshot);
                let painted = shell.painted.clone();
                // A machine window opens URLs only: the paths a session prints are on the other
                // computer, not in this computer's folders.
                let machine = shell.target.is_machine();
                let base = shell
                    .link_scope(session)
                    .map(|(_, _, dir)| dir)
                    .filter(|_| !machine);
                let pane = cx.new(|cx| {
                    let mut pane =
                        TerminalPane::new(session, &snapshot, connection, painted, window, cx);
                    pane.set_links(base);
                    if machine {
                        pane.refuse_pasted_files();
                    }
                    pane.feed(&buffered.output);
                    if let Some(exit_code) = buffered.exited {
                        pane.set_exited(exit_code);
                    }
                    pane
                });
                // Answered in the window that shows the pane now, not the one it attached in.
                cx.subscribe(&pane, move |shell, _, link: &OpenLink, cx| {
                    let link = link.clone();
                    shell.in_window(shell.session_host(session), cx, move |shell, window, cx| {
                        shell.open_terminal_link(session, &link, window, cx);
                    });
                })
                .detach();
                cx.subscribe(&pane, |shell, _, failed: &AttachFailed, cx| {
                    shell.toast_error(failed.0.clone(), cx);
                })
                .detach();
                cx.subscribe(&pane, |shell, _, _: &LocalFiles, cx| {
                    if let Some(name) = shell.machine_name().map(str::to_owned) {
                        shell.toast_info(mkrew_ui::machines::local_files_refused(&name), cx);
                    }
                })
                .detach();
                cx.subscribe(&pane, |_, _, _: &CopyModeChanged, cx| cx.notify())
                    .detach();
                cx.subscribe(&pane, |shell, _, _: &NoLinks, cx| {
                    shell.toast_info("No links on screen.", cx);
                })
                .detach();
                shell.panes.insert(session, pane);
                if shell.focused_session(window) == Some(session) {
                    shell.focus_pane(window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The shade behind a modal dialog: it blocks the window behind it (a stray click there
    /// never closes the dialog; Esc or Cancel does) and keeps the keyboard in the dialog.
    pub(crate) fn modal_shade(
        id: &'static str,
        panel: impl IntoElement,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        Self::shade(id, panel, None, cx)
    }

    /// [`Self::modal_shade`] with the panel anchored `top` px below the window's top edge
    /// (still centered horizontally), so its top stays put while its height changes.
    pub(crate) fn modal_shade_top(
        id: &'static str,
        panel: impl IntoElement,
        top: f32,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        Self::shade(id, panel, Some(top), cx)
    }

    /// The shared scrim; the panel is vertically centered unless `top` anchors it.
    fn shade(
        id: &'static str,
        panel: impl IntoElement,
        top: Option<f32>,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        div()
            .id(id)
            .absolute()
            .inset_0()
            .flex()
            .when_some(top, |el, top| el.items_start().pt(px(top)))
            .when(top.is_none(), |el| el.items_center())
            .justify_center()
            .bg(gpui::rgba(cx.theme().scrim))
            .occlude()
            // The keyboard stays in the dialog.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|shell, _, window, cx| {
                    cx.stop_propagation();
                    shell.focus_pane(window, cx);
                }),
            )
            .child(super::widgets::appear(id, panel, top.is_some()))
            .into_any_element()
    }
}
