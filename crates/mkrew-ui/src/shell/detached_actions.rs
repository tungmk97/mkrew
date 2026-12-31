//! Moving terminal tabs between windows and the keys of a detached window (ADR 0096).

use crate::shell::detached_view::DetachedWindow;
use crate::shell::hosts::HostUi;
use crate::*;

impl Shell {
    /// Shift+F4, the tab menu, the palette, or a drop outside every window (`at` = release
    /// point): `tab` gets a window of its own.
    pub(crate) fn move_tab_to_new_window(
        &mut self,
        tab: DockTab,
        at: Option<Point<Pixels>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let source = self.host_of(window);
        let ui = self.hosts.entry(source).or_default();
        let (near, size) = (ui.bounds, ui.content.get());
        let displays: Vec<Bounds<Pixels>> =
            cx.displays().iter().map(|d| d.visible_bounds()).collect();
        let bounds = mkrew_ui::window_place::new_window_bounds(at, size, near, &displays);
        let DockTab::Terminal { project, tab_id } = tab;
        let from = self.terminal_host(project, tab_id).unwrap_or(source);
        let emptied = self.detached.move_tab(tab, None, None);
        let key = self.detached.open(tab);
        self.after_move(emptied, cx);
        self.open_os_window(key, bounds, Placement::Windowed, from, window, cx);
    }

    /// Opens the OS window of `key` (its tabs are in the model already; `origin` is the window
    /// they came from, where they go back if the open fails). Off the current update: the new
    /// window draws `Shell`, which is busy until this update ends.
    pub(crate) fn open_os_window(
        &mut self,
        key: WindowKey,
        bounds: Bounds<Pixels>,
        placement: Placement,
        origin: HostId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // The bounds are known: a save before `window_opened` writes them, never zeros.
        let ui = HostUi {
            bounds,
            restore: bounds,
            placement,
            ..HostUi::default()
        };
        self.hosts.insert(HostId::Detached(key), ui);
        self.windows_dirty = true;
        self.sync_panes_if_alive(window, cx);
        let shell = cx.entity();
        let mode = cx.theme().mode;
        let ui_size = cx.global::<theme::Fonts>().ui_size;
        let title = window_title(TitleOf::App, self.machine_name());
        cx.spawn(async move |this, cx| {
            let options = WindowOptions {
                window_bounds: Some(placement.window_bounds(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some(title.into()),
                    appears_transparent: CUSTOM_TITLE_BAR,
                    traffic_light_position: theme::traffic_light_pos(Os::CURRENT, ui_size)
                        .map(|(x, y)| point(px(x), px(y))),
                }),
                window_min_size: Some(size(
                    px(theme::DETACHED_MIN_WIDTH),
                    px(theme::DETACHED_MIN_HEIGHT),
                )),
                app_owns_titlebar_drag: cfg!(target_os = "macos"),
                ..Default::default()
            };
            let opened = cx.open_window(options, |window, cx| {
                theme::refresh(mode, window, cx);
                cx.new(|cx| DetachedWindow::new(shell, key, window, cx))
            });
            match opened {
                Ok(handle) => {
                    let handle: gpui::AnyWindowHandle = handle.into();
                    let _ = handle.update(cx, |_, window, cx| {
                        let _ = this.update(cx, |shell, cx| {
                            shell.window_opened(key, handle, window, cx);
                        });
                    });
                }
                Err(error) => {
                    let _ = this.update(cx, |shell, cx| {
                        tracing::warn!("cannot open a window: {error:#}");
                        // The tabs go back where they came from: that window if it is still
                        // open, else the Space window.
                        let back = (shell.detached.still_open(origin))
                            .unwrap_or_else(|| shell.primary_host());
                        for tab in shell.detached.remove_window(key) {
                            shell.detached.move_tab(tab, back.detached(), None);
                        }
                        shell.hosts.remove(&HostId::Detached(key));
                        shell.windows_dirty = true;
                        shell.in_window(back, cx, |shell, window, cx| shell.sync_panes(window, cx));
                        shell.toast_error(format!("Cannot open a window: {error:#}"), cx);
                    });
                }
            }
        })
        .detach();
    }

    /// The OS window of `key` exists: its panes move in, its pane gets the keyboard.
    pub(crate) fn window_opened(
        &mut self,
        key: WindowKey,
        handle: gpui::AnyWindowHandle,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.windows.insert(handle, key);
        self.window_handles.insert(key, handle);
        self.activated(HostId::Detached(key));
        self.record_bounds(HostId::Detached(key), window);
        self.rehost_window(key, window, cx);
        // After the handle is known: a pane of this window is built in it (`in_window`).
        self.sync_panes(window, cx);
        cx.notify();
    }

    /// `window` is still one of ours: not a detached window that `close_os_window` just let
    /// go (it is gone once the current update ends, and `host_of` reads it as a Space one).
    fn sync_panes_if_alive(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let handle = window.window_handle();
        if self.spaces.contains_key(&handle) || self.windows.contains_key(&handle) {
            self.sync_panes(window, cx);
        }
    }

    /// Every attached pane of `key`'s tabs now lives in `window`.
    fn rehost_window(&mut self, key: WindowKey, window: &mut Window, cx: &mut Context<'_, Self>) {
        for tab in self.detached.tabs_of(key) {
            self.rehost_tab(tab, window, cx);
        }
    }

    /// The attached panes of `tab` moved to `window`: they draw there.
    pub(crate) fn rehost_tab(
        &mut self,
        tab: DockTab,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let DockTab::Terminal { project, tab_id } = tab;
        let sessions = (self.tabs.get(&project))
            .and_then(|tabs| tabs.tab(tab_id))
            .map(Tab::sessions)
            .unwrap_or_default();
        for session in sessions {
            let Some(pane) = self.panes.get(&session).cloned() else {
                continue;
            };
            pane.update(cx, |pane, cx| pane.rehost(window, cx));
        }
    }

    /// Moves `tab` to `to` (strip `index`, else the end): its panes follow, `to` shows it and
    /// takes the keyboard. A Space window also switches to the tab's workspace; in mode 2 a
    /// Space window of another workspace gives way to the tab's own (opened if needed).
    pub(crate) fn move_tab_to(
        &mut self,
        tab: DockTab,
        to: HostId,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let DockTab::Terminal { project, tab_id } = tab;
        let mut to = to;
        if to.space().is_some()
            && self.window_mode == WindowMode::PerWorkspace
            && self.workspace_of(to).is_some_and(|shown| shown != project)
        {
            match self.space_of(project) {
                Some(key) => to = HostId::Space(key),
                None => return self.move_tab_to_new_space(tab, window, cx),
            }
        }
        let emptied = self.detached.move_tab(tab, to.detached(), index);
        self.after_move(emptied, cx);
        if to.space().is_some() {
            // The strip shows the shown workspace's tabs: a drop between its chips lands
            // there; a tab of another workspace keeps its place.
            let params = index
                .filter(|_| self.workspace_in(window) == Some(project))
                .and_then(|at| {
                    let tabs = self.tabs.get(&project)?;
                    let anchor = (tabs.tabs().iter())
                        .filter(|other| {
                            other.id != tab_id
                                && !tabs.folded(other)
                                && !self.is_detached_tab(project, other.id)
                        })
                        .nth(at)
                        .map(|other| other.id);
                    tabs.move_tab_before(tab_id, anchor)
                });
            if let Some(tabs) = self.tabs.get_mut(&project) {
                tabs.activate(tab_id);
            }
            self.terminals_by_hand(project, window, cx);
            if let Some(params) = params {
                self.arrange_tabs(params, "Cannot move the tab", window, cx);
            }
        }
        self.windows_dirty = true;
        self.in_window(to, cx, move |shell, window, cx| {
            shell.rehost_tab(tab, window, cx);
            if to.space().is_some() {
                shell.activate_workspace(shell.space_host(window), project, window, cx);
            }
            shell.sync_panes(window, cx);
            window.activate_window();
            cx.notify();
        });
        self.sync_panes_if_alive(window, cx);
        cx.notify();
    }

    /// Mode 2: `tab` goes back to its workspace, which has no Space window yet: one opens
    /// with it.
    fn move_tab_to_new_space(
        &mut self,
        tab: DockTab,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let DockTab::Terminal { project, tab_id } = tab;
        let emptied = self.detached.move_tab(tab, None, None);
        self.after_move(emptied, cx);
        if let Some(tabs) = self.tabs.get_mut(&project) {
            tabs.activate(tab_id);
        }
        self.terminals_by_hand(project, window, cx);
        self.windows_dirty = true;
        self.in_workspace(project, window, cx, move |shell, window, cx| {
            shell.rehost_tab(tab, window, cx);
            shell.sync_panes(window, cx);
            cx.notify();
        });
        self.sync_panes_if_alive(window, cx);
        cx.notify();
    }

    /// "Move all back": every tab of `key` returns to the Space window, in strip order (mode
    /// 2: each to its workspace's window).
    pub(crate) fn move_all_back(
        &mut self,
        key: WindowKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let tabs = self.detached.tabs_of(key);
        if self.window_mode == WindowMode::PerWorkspace {
            for tab in tabs {
                self.move_tab_to(tab, self.primary_host(), None, window, cx);
            }
            return;
        }
        let last = tabs.last().copied();
        for tab in &tabs {
            let emptied = self.detached.move_tab(*tab, None, None);
            self.after_move(emptied, cx);
        }
        let Some(last) = last else {
            return;
        };
        // The last one is shown; the others wait in the Space strip, their panes with them.
        self.in_window(self.primary_host(), cx, move |shell, window, cx| {
            for tab in tabs {
                shell.rehost_tab(tab, window, cx);
            }
        });
        self.move_tab_to(last, self.primary_host(), None, window, cx);
    }

    /// A move left a window empty: its OS window goes.
    fn after_move(&mut self, emptied: Option<WindowKey>, cx: &mut Context<'_, Self>) {
        if let Some(key) = emptied {
            self.close_os_window(key, cx);
        }
    }

    /// The moves a tab menu offers (spec §4.3): back to its Space window (from a detached one), to a
    /// new window (not for the only tab of a detached window) and to every other detached
    /// window, numbered as the windows are.
    pub(crate) fn move_rows(&self, tab: DockTab) -> Rows {
        let host = self.menu_host;
        let move_to = |label: String, to: HostId| {
            MenuItem::new(
                label,
                act(move |shell, window, cx| shell.move_tab_to(tab, to, None, window, cx)),
            )
        };
        let mut rows: Rows = Vec::new();
        if host.space().is_none() {
            rows.push(move_to("Move back".into(), self.primary_host()).row());
        }
        let alone = matches!(host, HostId::Detached(key) if self.detached.tabs_of(key).len() < 2);
        rows.push(
            MenuItem::new(
                "Move to new window",
                act(move |shell, window, cx| {
                    shell.move_tab_to_new_window(tab, None, window, cx);
                }),
            )
            .keys(self.keymap.label(Command::MoveTabToNewWindow))
            .enabled(!alone)
            .row(),
        );
        for (at, other) in self.detached.windows().iter().enumerate() {
            let to = HostId::Detached(other.key);
            if to != host {
                // Named by the tab that window shows, so the row says where the tab goes.
                let shown = self.detached.active(other.key);
                let title = shown.and_then(|DockTab::Terminal { project, tab_id }| {
                    self.tab_title(project, tab_id)
                });
                let label = match title {
                    Some(title) => format!("Move to window: {title}"),
                    None => format!("Move to window {}", at + 1),
                };
                rows.push(move_to(label, to).row());
            }
        }
        rows
    }

    /// The ✕ of a detached window (spec §5.4): its tabs close for real (one question for the
    /// running agents, ADR 0041). The window goes once its last tab did (`prune_detached`).
    pub(crate) fn detached_should_close(
        &mut self,
        key: WindowKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let tabs: Vec<(Ulid, Ulid)> = (self.detached.tabs_of(key).into_iter())
            .map(|DockTab::Terminal { project, tab_id }| (project, tab_id))
            .collect();
        // Just after a reconnect the tabs of a workspace are not loaded yet: `close_tabs`
        // would see no sessions, skip the running-agent question and close them (ADR 0041).
        // The window stays until they are.
        if tabs
            .iter()
            .any(|(project, _)| !self.tabs.contains_key(project))
        {
            return false;
        }
        self.close_tabs(tabs, window, cx);
        false
    }

    /// The keys of a detached window: only [`detached::handles`]' commands act, on this
    /// window's tab; the rest do nothing here (spec §4.2). Settings (the macOS menu has it in
    /// every window) opens in the primary Space window.
    pub(crate) fn run_detached(
        &mut self,
        key: WindowKey,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Another window shows a dialog: it comes forward instead of the key doing nothing.
        if self.raise_modal(window, cx) {
            return;
        }
        if command == Command::OpenSettings {
            // The Space window's own guards: no Settings over another dialog or the palette
            // (the key goes on, as in the rest of this function), none while reconnecting.
            if self.modal_open() {
                cx.propagate();
            } else if !self.reconnecting() {
                self.in_window(self.primary_host(), cx, |shell, window, cx| {
                    window.activate_window();
                    shell.open_settings_dialog(window, cx);
                });
            }
            return;
        }
        if !detached::handles(command) || (self.reconnecting() && !self.modal_open()) {
            return;
        }
        let menu_was_open = self.menu_open();
        self.dismiss_menus(window, cx);
        self.finish_rename(true, window, cx);
        if command == Command::CommandPalette && self.palette.is_some() {
            return self.close_palette(window, cx);
        }
        if self.modal_open() {
            cx.propagate();
            return;
        }
        if self.review_typing(window) {
            cx.propagate();
            return;
        }
        // The composer keeps its keys (Ctrl+Shift+Enter would read as Ctrl+Enter: send), except
        // the Chat switch.
        if self.composer_focus.is_focused(window)
            && self.composer_session(window).is_some()
            && command != Command::ToggleChat
        {
            if command != Command::OpenComposer {
                cx.propagate();
            }
            return;
        }
        let Some((project, tab_id)) = self.tab_scope(window) else {
            return;
        };
        let tab = DockTab::Terminal { project, tab_id };
        match command {
            Command::NextTab => self.detached.cycle(key, true),
            Command::PreviousTab => self.detached.cycle(key, false),
            Command::Tab(n) => {
                self.detached.select(key, usize::from(n) - 1);
            }
            Command::MoveTabLeft | Command::MoveTabRight => {
                let tabs = self.detached.tabs_of(key);
                if let Some(at) = tabs.iter().position(|t| *t == tab) {
                    let to = if command == Command::MoveTabLeft {
                        at.checked_sub(1)
                    } else {
                        (at + 1 < tabs.len()).then_some(at + 1)
                    };
                    if let Some(to) = to {
                        self.detached.move_within(key, at, to);
                    }
                }
            }
            Command::CloseTab => self.close_tabs(vec![(project, tab_id)], window, cx),
            Command::SplitRight => self.split(Axis::Vertical, window, cx),
            Command::SplitDown => self.split(Axis::Horizontal, window, cx),
            Command::SplitAgent => self.new_pane(SessionKind::Agent, Axis::Vertical, window, cx),
            Command::SplitShell => self.new_pane(SessionKind::Shell, Axis::Vertical, window, cx),
            Command::SplitBrowser => self.split_browser(window, cx),
            Command::BrowserAddress
            | Command::BrowserBack
            | Command::BrowserForward
            | Command::BrowserReload
            | Command::BrowserOpenExternal => self.browser_command(command, window, cx),
            Command::DbNewConnection
            | Command::DbWrite
            | Command::DbRevert
            | Command::DbExecute
            | Command::DbExecuteLine
            | Command::DbStop
            | Command::DbFilter
            | Command::DbRefresh
            | Command::DbShowBrowse
            | Command::DbShowExecute => self.db_command(command, window, cx),
            Command::PrNextHunk
            | Command::PrPreviousHunk
            | Command::PrToggleViewed
            | Command::PrToggleDiffMode
            | Command::PrToggleWrap
            | Command::PrNextThread
            | Command::PrPreviousThread
            | Command::PrComment => self.pr_command(command, window, cx),
            Command::PrSubmit => self.pr_submit_command(window, cx),
            Command::PrReply | Command::PrResolve | Command::PrReopen | Command::PrFoldThread => {
                self.pr_thread_command(command, window, cx);
            }
            Command::PrDraftAdd
            | Command::PrDraftSend
            | Command::PrDraftContinue
            | Command::PrDraftDiscard
            | Command::PrDraftPlace => {
                self.pr_draft_command(command, window, cx);
            }
            Command::PrMerge
            | Command::PrCheckout
            | Command::PrRemoveWorktree
            | Command::PrOpenBrowser
            | Command::PrUnlock
            | Command::PrRefresh
            | Command::PrSinceReview
            | Command::PrOverview
            | Command::PrFiles
            | Command::PrCommits
            | Command::PrShowDiff
            | Command::PrShowAllChanges => {
                self.pr_action_command(command, window, cx);
            }
            Command::MeetingOpen
            | Command::MeetingToggle
            | Command::MeetingStamp
            | Command::MeetingKeywords
            | Command::MeetingFloat => self.meeting_command(command, window, cx),
            Command::E2eOpen | Command::E2eSmoke | Command::E2eRerunFailed | Command::E2eStop => {
                self.e2e_command(command, window, cx);
            }
            Command::ToolsOpen | Command::ToolsCopy => {
                self.tools_command(command, window, cx);
            }
            Command::Layout(preset) => self.apply_layout(preset, window, cx),
            Command::EqualizePanes | Command::Resize(_) => {
                let write = match command {
                    Command::Resize(direction) => {
                        self.with_tab(window, |tabs| tabs.resize_focused(direction))
                    }
                    _ => self.with_tab(window, Tabs::equalize_active),
                };
                if let Some(write) = write.flatten() {
                    self.save_layout(project, write, window, cx);
                }
            }
            Command::ZoomPane => {
                self.with_tab(window, Tabs::toggle_zoom);
            }
            Command::Focus(direction) => {
                self.with_tab(window, |tabs| tabs.focus_neighbour(direction));
            }
            Command::ClosePane => self.close_focused_pane(window, cx),
            Command::RenamePane => {
                if let Some(session) = self.focused_session(window) {
                    self.start_pane_rename(session, window, cx);
                }
            }
            Command::RenameTab => self.start_rename(window, cx),
            Command::OpenComposer => self.open_composer(window, cx),
            Command::ToggleChat => {
                if let Some(session) = self.focused_agent(window) {
                    self.toggle_view(session, window, cx);
                }
            }
            Command::CommandPalette => self.open_palette(window, cx),
            Command::ContextMenu => {
                if !menu_was_open && let Some(session) = self.focused_session(window) {
                    let at = self.menu_anchor(&Anchor::Pane(session), window, cx);
                    self.open_pane_menu(session, at, window, cx);
                }
            }
            Command::ToggleFullScreen => window.toggle_fullscreen(),
            // Already alone: nothing to do.
            Command::MoveTabToNewWindow if self.detached.tabs_of(key).len() > 1 => {
                self.move_tab_to_new_window(tab, None, window, cx);
            }
            _ => {}
        }
        self.windows_dirty = true;
        self.sync_panes_if_alive(window, cx);
        cx.notify();
    }
}
