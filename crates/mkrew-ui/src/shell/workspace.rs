//! Workspaces and tabs: activate, load, place sessions, save layout, views.

use crate::*;

impl Shell {
    /// The listed workspace of the most recently started live session, else the first one.
    /// Sessions of an archived workspace may still be live (stopping), so they do not count.
    pub(crate) fn initial_workspace(&self) -> Option<Ulid> {
        let projects = self.sidebar.projects();
        self.sidebar
            .sessions()
            .iter()
            .filter(|session| session.state != SessionState::Exited)
            .filter(|session| projects.iter().any(|p| p.id == session.project_id))
            .max_by_key(|session| session.started_at)
            .map(|session| session.project_id)
            .or_else(|| projects.first().map(|project| project.id))
    }

    /// Space window `host` shows `project` (a new session, e.g. spawned by `mk`, fills an empty
    /// tab first), or the empty state for `None`.
    pub(crate) fn show_in_space(
        &mut self,
        host: HostId,
        project: Option<Ulid>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match project {
            Some(project_id) => {
                self.fill_empty_tab(project_id, window, cx);
                self.show_workspace(host, project_id, window, cx);
            }
            None => {
                self.hosts.entry(host).or_default().workspace = None;
                self.sync_panes(window, cx);
            }
        }
    }

    /// The user switches `host` to `project_id`: what still waits to be shown is void. A step of
    /// something already asked for calls [`Self::show_workspace`].
    pub(crate) fn activate_workspace(
        &mut self,
        host: HostId,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.intent.raise();
        self.show_workspace(host, project_id, window, cx);
    }

    /// `project_id` was just looked at: a repository of several workspaces opens there.
    pub(crate) fn mark_used(&mut self, project_id: Ulid) {
        let used = self.workspace_used.values().max().map_or(1, |at| at + 1);
        self.workspace_used.insert(project_id, used);
    }

    /// Shows the tabs of `project_id` in Space window `host`, loading them the first time.
    pub(crate) fn show_workspace(
        &mut self,
        host: HostId,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let before = self.workspace_of(host);
        let switched = before != Some(project_id);
        self.hosts.entry(host).or_default().workspace = Some(project_id);
        self.mark_used(project_id);
        self.workspace_switcher = false;
        // The preview shows a file of the workspace that left this window.
        let closed = switched
            && self
                .drop_floating_if(|f| f.host == host, window, cx)
                .is_some();
        if switched {
            // A handed-off composer lets go of the keyboard with its workspace.
            self.handed_off.set(None);
            if self.menu_host == host {
                self.close_menus();
            }
            self.end_inspector_drag(cx);
        }
        // First: the daemon takes one connection's requests in order and does part of some of
        // the loads below before it reads the next (git.status resolves and watches its folder),
        // so the attach goes ahead of them.
        self.sync_panes(window, cx);
        if closed {
            // The window updating now focuses at once; another window's focus waits for this
            // update to end.
            if self.host_of(window) == host {
                self.focus_pane(window, cx);
            } else {
                self.in_window(host, cx, |shell, window, cx| shell.focus_pane(window, cx));
            }
        }
        if switched || self.git_summary(project_id).is_none() {
            self.load_git_summary(project_id, cx);
        }
        if !self.tabs.contains_key(&project_id) {
            self.load_tabs(project_id, cx);
        }
        if switched && self.view(host) == View::Docs {
            self.load_docs(project_id, window, cx);
        }
        if switched && self.files_on_screen(host) {
            self.refresh_files(project_id, window, cx);
        }
        if switched && self.git_shown(host) {
            self.refresh_git(project_id, window, cx);
        }
        if switched && self.schedules_shown(host) {
            self.refresh_schedules(project_id, window, cx);
        }
        if switched && self.pr_shown(host) {
            self.pr_came_on_screen(project_id, window, cx);
        }
        if switched && self.view(host) == View::PullRequests {
            self.pr_page_came_on_screen(window, cx);
        }
        self.sync_watches(cx);
        cx.notify();
    }

    /// `tab.list` for a workspace; a workspace without tabs gets one.
    pub(crate) fn load_tabs(&mut self, project_id: Ulid, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        if !self.loading_tabs.insert(project_id) {
            return;
        }
        let listed =
            connection.call::<Vec<TerminalTab>>(Request::TabList(TabListParams { project_id }));
        // The answer runs in the primary Space window: the asking window may have closed
        // meanwhile, and `loading_tabs` must not keep the workspace for ever.
        cx.spawn(async move |this, cx| {
            let listed = listed.await;
            let _ = Shell::with_primary(&this, cx, |shell, window, cx| match listed {
                Ok(list) if list.is_empty() => shell.create_tab(project_id, None, window, cx),
                Ok(list) => {
                    let active = shell.kept_tabs.remove(&project_id);
                    let mut tabs = Tabs::reopened(project_id, active);
                    tabs.load(list);
                    shell.tabs.insert(project_id, tabs);
                    shell.tabs_loaded(project_id, window, cx);
                }
                Err(error) => {
                    tracing::warn!(%project_id, "tab.list failed: {error:#}");
                    shell.tabs_load_failed(project_id, cx);
                    if shell.project_of_reveal() == Some(project_id) {
                        shell.reveal = None;
                    }
                    shell.list_failed(format!("{error:#}"));
                    cx.notify();
                }
            })
            .await;
        })
        .detach();
    }

    /// Adds a tab to a workspace and activates it; `start` (a kind, and an agent profile or
    /// the workspace's default of that kind) then spawns a session into it.
    pub(crate) fn create_tab(
        &mut self,
        project_id: Ulid,
        start: Option<(SessionKind, Option<String>)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some((kind, None)) = &start
            && self.ask_for_default(project_id, *kind, window, cx)
        {
            return;
        }
        // Right after the active tab (`None` while the workspace has no tab: the first one).
        let position = (self.tabs.get(&project_id)).and_then(Tabs::position_after_active);
        self.create_tab_then(
            project_id,
            position,
            move |shell, _tab_id, window, cx| {
                if let Some((kind, profile)) = start
                    && shell.workspace_in(window) == Some(project_id)
                {
                    shell.new_pane_with(kind, profile, Axis::Vertical, window, cx);
                }
            },
            window,
            cx,
        );
    }

    /// `tab.create` at `position` (`None`: last), the tab applied and activated, then `then`
    /// with its id. A failure toasts (or fails the workspace's first load) and `then` never
    /// runs.
    pub(crate) fn create_tab_then(
        &mut self,
        project_id: Ulid,
        position: Option<f64>,
        then: impl FnOnce(&mut Shell, Ulid, &mut Window, &mut Context<'_, Shell>) + 'static,
        window: &mut Window,
        cx: &mut Context<'_, Shell>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let count = self
            .tabs
            .get(&project_id)
            .map_or(0, |tabs| tabs.tabs().len());
        let title = match count {
            0 => FIRST_TAB_TITLE.to_owned(),
            count => format!("{FIRST_TAB_TITLE} {}", count + 1),
        };
        let created = connection.call::<TerminalTab>(Request::TabCreate(TabCreateParams {
            project_id,
            title,
            position,
        }));
        cx.spawn_in(window, async move |this, cx| {
            let created = created.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let first = shell.loading_tabs.contains(&project_id);
                match created {
                    Ok(tab) => {
                        let tab_id = tab.id;
                        let tabs = shell
                            .tabs
                            .entry(project_id)
                            .or_insert_with(|| Tabs::new(project_id));
                        // Its `tab.updated` echo is then a no-op.
                        tabs.apply(&Event::TabUpdated(tab));
                        tabs.activate(tab_id);
                        if first {
                            shell.tabs_loaded(project_id, window, cx);
                        } else {
                            shell.sync_panes(window, cx);
                        }
                        then(shell, tab_id, window, cx);
                    }
                    Err(error) => {
                        tracing::warn!(%project_id, "tab.create failed: {error:#}");
                        shell.pr_opening.failed(project_id);
                        let error = format!("{error:#}");
                        if first {
                            shell.tabs_load_failed(project_id, cx);
                            shell.list_failed(error);
                        } else {
                            shell.float_return_failed(project_id);
                            shell.toast_error(format!("Cannot add a tab: {error}"), cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The tabs of a workspace arrived: show the session waiting for them, else fill an empty
    /// first tab, and attach what is on screen.
    pub(crate) fn tabs_loaded(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.loading_tabs.remove(&project_id);
        let (early, rest) = std::mem::take(&mut self.early_tab_events)
            .into_iter()
            .partition(
                |event| matches!(event, Event::TabUpdated(tab) if tab.project_id == project_id),
            );
        self.early_tab_events = rest;
        if let Some(tabs) = self.tabs.get_mut(&project_id) {
            for event in early {
                tabs.apply(&event);
            }
        }
        self.reapply_edits();
        self.restore_held_notes(project_id, cx);
        self.restore_held_pr_fields(project_id, window, cx);
        if let Some(session) = self.reveal
            && self.project_of(session) == Some(project_id)
        {
            self.reveal = None;
            self.place_session(project_id, session, None, Axis::Vertical, window, cx);
        }
        self.fill_empty_tab(project_id, window, cx);
        self.sync_panes(window, cx);
        if let Some((serial, at, pr, thread)) =
            (self.pr_reveal).take_if(|(_, at, ..)| at.project_id == project_id)
            && self.intent.due(serial, self.listed(project_id)) == mkrew_ui::launch::Due::Now
        {
            self.open_pr(at, pr, thread, window, cx);
        }
        if self.agent_wanted.take_if(|id| *id == project_id).is_some()
            && self.workspace_in(window) == Some(project_id)
        {
            self.start_agent_tab(project_id, window, cx);
        }
        if let Some((_, meeting)) = self.meeting_reveal.take_if(|(at, _)| *at == project_id) {
            self.open_meeting_of(project_id, meeting, window, cx);
        }
        self.restore_progress(window, cx);
        cx.notify();
    }

    /// `project_id`'s tabs failed to load: it stops loading and its buffered `tab.updated`
    /// events go (other workspaces still loading keep theirs). A restore keeps waiting for it
    /// (the next listing loads it again): only an answer may decide which saved tabs are gone.
    pub(crate) fn tabs_load_failed(&mut self, project_id: Ulid, cx: &mut Context<'_, Self>) {
        self.loading_tabs.remove(&project_id);
        self.pr_reveal
            .take_if(|(_, at, ..)| at.project_id == project_id);
        if self.float_return_failed(project_id) {
            let said = "Cannot show the meeting: the tabs of its workspace did not load.";
            self.toast_error(said, cx);
        }
        // `+` on a sidebar header does not wait for a later load.
        self.agent_wanted.take_if(|id| *id == project_id);
        // A click on the meeting chip does not wait for a later load.
        self.meeting_reveal.take_if(|(at, _)| *at == project_id);
        self.early_tab_events.retain(
            |event| !matches!(event, Event::TabUpdated(tab) if tab.project_id == project_id),
        );
    }

    pub(crate) fn project_of(&self, session: Ulid) -> Option<Ulid> {
        self.sidebar
            .sessions()
            .iter()
            .find(|s| s.id == session)
            .map(|s| s.project_id)
    }

    pub(crate) fn project_of_reveal(&self) -> Option<Ulid> {
        self.reveal.and_then(|session| self.project_of(session))
    }

    pub(crate) fn is_exited(&self, session: Ulid) -> bool {
        self.sidebar
            .sessions()
            .iter()
            .any(|s| s.id == session && s.state == SessionState::Exited)
    }

    /// Shows a session picked in the sidebar, the palette or a notification. A pane in a
    /// detached window comes forward there (its tab is selected, its window activated).
    /// Otherwise its workspace opens the way the window mode says (`route_workspace`), and
    /// its pane is focused there, or placed next to the focused pane of the active tab.
    pub(crate) fn open_session(
        &mut self,
        session: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(project_id) = self.project_of(session) {
            self.open_session_of(project_id, session, window, cx);
        }
    }

    /// [`Shell::open_session`] for a session of `project_id` the sidebar may not list yet.
    pub(crate) fn open_session_of(
        &mut self,
        project_id: Ulid,
        session: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.intent.raise();
        let held = self.tab_of_session(session);
        if let Some((project, tab_id)) = held
            && let Some(host @ HostId::Detached(key)) = self.terminal_host(project, tab_id)
        {
            let dock = DockTab::Terminal { project, tab_id };
            if let Some(at) = self.detached.tabs_of(key).iter().position(|t| *t == dock) {
                self.detached.select(key, at);
            }
            self.focus_session_pane(session);
            self.windows_dirty = true;
            self.in_window(host, cx, move |shell, window, cx| {
                window.activate_window();
                shell.sync_panes(window, cx);
                cx.notify();
            });
            cx.notify();
            return;
        }
        self.route_workspace(project_id, Then::Session(session), false, None, window, cx);
    }

    /// An OS notification was clicked (§7): raises the window (showing it again if it was hidden
    /// to the tray, restoring it if minimized) and shows the session's pane, or at least its workspace if the session is not listed yet.
    pub(crate) fn notification_clicked(
        &mut self,
        session: Ulid,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.restore_window(window, cx);
        self.intent.raise();
        let (projects, sessions) = (self.sidebar.projects(), self.sidebar.sessions());
        match inbox::jump(projects, sessions, session, project_id) {
            Some(Jump::Session(session)) => self.open_session(session, window, cx),
            Some(Jump::Workspace(project_id)) => {
                self.route_workspace(project_id, Then::Nothing, false, None, window, cx)
            }
            None => {}
        }
    }

    /// Focuses the pane of `session` (activating its tab) or splits the focused pane along
    /// `axis` to show it: in `tab` when that is shown in a detached window (a split started
    /// there must not land in the Space window's tab, spec §4.2), else in the workspace's
    /// active tab.
    pub(crate) fn place_session(
        &mut self,
        project_id: Ulid,
        session: Ulid,
        tab: Option<Ulid>,
        axis: Axis,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let held = (self.tabs.get(&project_id))
            .and_then(|tabs| tabs.tab_of(session))
            .map(|tab| tab.id);
        if let Some(tab_id) = held
            && self.is_detached_tab(project_id, tab_id)
        {
            if let Some(tabs) = self.tabs.get_mut(&project_id) {
                tabs.focus_pane(tab_id, &PaneKey::Session(session));
            }
            return;
        }
        let detached = tab.filter(|id| self.is_detached_tab(project_id, *id));
        // A new agent pane is born with the default of the moment (ADR 0105), so a later
        // change of `[ui] chat_default` never flips it.
        let chat = self.born_chat(session);
        let Some(tabs) = self.tabs.get_mut(&project_id) else {
            return;
        };
        if tabs.focus(&PaneKey::Session(session)) {
            return;
        }
        let write = match detached {
            Some(tab_id) => (tabs
                .with_active(tab_id, |tabs| tabs.split_focused_chat(axis, session, chat)))
            .flatten(),
            None => tabs.split_focused_chat(axis, session, chat),
        };
        if let Some(write) = write {
            self.save_layout(project_id, write, window, cx);
        }
    }

    /// The saved mode a new pane of `session` is born with: an agent gets the default of the
    /// moment (ADR 0105), so a later change of `[ui] chat_default` never flips it.
    fn born_chat(&self, session: Ulid) -> Option<bool> {
        (self.sidebar.sessions().iter())
            .any(|s| s.id == session && s.kind == SessionKind::Agent)
            .then_some(self.chat_default)
    }

    /// The tab of workspace `project_id` that holds the pane `key` (any window).
    pub(crate) fn tab_holding(&self, project_id: Ulid, key: &PaneKey) -> Option<Ulid> {
        (self.tabs.get(&project_id)?.tab_with(key)).map(|tab| tab.id)
    }

    /// Shows `session` on `edge` of `target`'s pane in tab `tab_id` of `project_id` (a drop
    /// from the `+` row).
    /// A session the daemon or an echo placed already stays; when `target` left the tab while
    /// the session started, it lands beside the focused pane like any new pane.
    pub(crate) fn place_session_at(
        &mut self,
        (project_id, tab_id): (Ulid, Ulid),
        session: Ulid,
        target: &PaneKey,
        edge: Edge,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let chat = self.born_chat(session);
        let Some(tabs) = self.tabs.get_mut(&project_id) else {
            return;
        };
        if tabs.tab_of(session).is_some() {
            return;
        }
        let leaf = Leaf::Session {
            session,
            chat,
            tsp: None,
        };
        let write = tabs.insert_leaf(tab_id, Some(target), edge, leaf);
        match write {
            Some(write) => self.save_layout(project_id, write, window, cx),
            None => self.place_session(
                project_id,
                session,
                Some(tab_id),
                Axis::Vertical,
                window,
                cx,
            ),
        }
    }

    /// An active tab without panes shows the workspace's newest live session not in any tab.
    pub(crate) fn fill_empty_tab(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let newest = self
            .tabs
            .get(&project_id)
            .and_then(|tabs| newest_unplaced(tabs, self.sidebar.sessions()));
        if let Some(session) = newest {
            self.place_session(project_id, session, None, Axis::Vertical, window, cx);
        }
    }

    /// `+` on a workspace's sidebar header: shows it and starts its default agent in a new tab,
    /// after its tabs are loaded.
    pub(crate) fn new_agent_in(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.sidebar.set_expanded(project_id, true);
        self.route_workspace(project_id, Then::Agent, false, None, window, cx);
    }

    /// `window` shows `project_id` and starts its default agent, once its tabs are loaded.
    pub(crate) fn start_agent_here(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.views.insert(project_id, View::Terminals);
        let loaded = self.tabs.contains_key(&project_id);
        if !loaded {
            self.agent_wanted = Some(project_id);
        }
        self.activate_workspace(self.space_host(window), project_id, window, cx);
        if loaded {
            self.start_agent_tab(project_id, window, cx);
        }
    }

    /// The default agent of the shown workspace in a new tab, or in its only tab while that is
    /// empty (a workspace opened for the first time has one).
    fn start_agent_tab(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let blank = (self.tabs.get(&project_id))
            .is_some_and(|tabs| matches!(tabs.tabs(), [tab] if tab.layout().is_none()));
        if blank {
            self.new_pane(SessionKind::Agent, Axis::Vertical, window, cx);
        } else {
            self.create_tab(project_id, Some((SessionKind::Agent, None)), window, cx);
        }
    }

    /// Persists a layout change (`tab.set_layout`).
    pub(crate) fn save_layout(
        &mut self,
        project_id: Ulid,
        write: TabSetLayoutParams,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let saved = connection.call::<()>(Request::TabSetLayout(write.clone()));
        cx.spawn_in(window, async move |this, cx| {
            if let Err(error) = saved.await {
                tracing::warn!(tab_id = %write.tab_id, "tab.set_layout failed: {error:#}");
                let _ = this.update(cx, |shell, cx| {
                    if let Some(tabs) = shell.tabs.get_mut(&project_id) {
                        tabs.write_failed(&write);
                    }
                    shell.toast_error(format!("Cannot save the layout: {error:#}"), cx);
                });
            }
        })
        .detach();
    }

    /// The tabs of the workspace `window` shows.
    pub(crate) fn active_tabs_mut(&mut self, window: &Window) -> Option<&mut Tabs> {
        let project = self.workspace_in(window)?;
        self.tabs.get_mut(&project)
    }

    /// The view of the workspace `host` shows; Docs reads as Terminals while `[features] docs`
    /// is off (ADR 0046).
    pub(crate) fn view(&self, host: HostId) -> View {
        let Some(id) = self.workspace_of(host) else {
            return View::default();
        };
        self.views
            .get(&id)
            .copied()
            .filter(|&view| match view {
                View::Docs => self.features.docs,
                View::Board | View::Terminals | View::PullRequests => true,
            })
            .unwrap_or_default()
    }

    /// Switches the workspace `window` shows to `view`; leaving Terminals detaches its panes.
    /// Showing Docs re-lists its files (agents may have written new ones); Git (the panel's
    /// tab) coming on screen refreshes its changes (a diff pane does it in `sync_panes`).
    pub(crate) fn show_view(
        &mut self,
        view: View,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.intent.raise();
        let host = self.space_host(window);
        let Some(project_id) = self.workspace_of(host) else {
            return;
        };
        if view == View::Docs && !self.features.docs {
            return;
        }
        self.close_menus();
        // The preview belongs to this window's Terminals view; the new view takes the keyboard.
        if view != View::Terminals {
            self.drop_floating_if(|floating| floating.host == host, window, cx);
        }
        let before = self.panel_now(host);
        let shown = self.views.insert(project_id, view).unwrap_or_default();
        if !self.panel_view(host) {
            // The panel (and its grip) leaves with the views that draw it: end a drag in progress.
            self.end_inspector_drag(cx);
        }
        if view == View::Docs && shown != View::Docs {
            self.load_docs(project_id, window, cx);
        }
        if view == View::PullRequests && shown != view {
            self.pr_page_came_on_screen(window, cx);
        }
        self.panel_came_on_screen(host, project_id, before, window, cx);
        self.sync_watches(cx);
        if shown != view {
            self.sync_panes(window, cx);
            cx.notify();
        }
    }

    /// Which tabs of the right panel of `host` are on screen: Files, Git, Schedules, PRs.
    fn panel_now(&self, host: HostId) -> [bool; 4] {
        [
            self.files_on_screen(host),
            self.git_panel_shown(host),
            self.schedules_shown(host),
            self.pr_shown(host),
        ]
    }

    /// Loads what of the right panel is on screen now and was not `before`.
    fn panel_came_on_screen(
        &mut self,
        host: HostId,
        project_id: Ulid,
        before: [bool; 4],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let [files, git, schedules, pr] = self.panel_now(host);
        if files && !before[0] {
            self.refresh_files(project_id, window, cx);
        }
        if git && !before[1] {
            self.refresh_git(project_id, window, cx);
        }
        if schedules && !before[2] {
            self.refresh_schedules(project_id, window, cx);
        }
        if pr && !before[3] {
            self.pr_came_on_screen(project_id, window, cx);
        }
    }

    /// The terminals of `project_id` come up by hand, before the window switches to it or in
    /// the one it shows: the user acted all the same, and the right panel they bring back
    /// loads. [`Self::show_view`] acts on the workspace the window shows already.
    pub(crate) fn terminals_by_hand(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.intent.raise();
        let host = self.space_host(window);
        let before = (self.workspace_of(host) == Some(project_id)).then(|| self.panel_now(host));
        self.views.insert(project_id, View::Terminals);
        if let Some(before) = before {
            self.panel_came_on_screen(host, project_id, before, window, cx);
        }
        self.sync_watches(cx);
    }

    /// Gives the daemon back the file watchers no window shows anything for any more
    /// (`watch.release`, [`watches`]). Cheap: it compares two small sets.
    pub(crate) fn sync_watches(&mut self, cx: &mut Context<'_, Self>) {
        // Every file leaf of every workspace, in any tab or window, shown or not.
        let mut needs = watches::Needs::of(None, None, None, documents::open_worktrees(&self.tabs));
        for (key, project) in self.spaces_shown() {
            let host = HostId::Space(key);
            let files = (self.files_on_screen(host))
                .then(|| project.and_then(|id| self.files.get(&id)))
                .flatten()
                .and_then(|view| view.worktree_task_id);
            let git = (self.git_shown(host))
                .then(|| project.and_then(|id| self.git.get(&id)))
                .flatten()
                .and_then(|view| view.worktree_task_id);
            needs = needs.union(watches::Needs::of(project, files, git, []));
        }
        // Nothing is kept for a workspace that no window shows any more, and its trailing
        // summary read is not sent (the timer goes with its slot).
        let shown = self.on_screen_workspaces();
        self.git_summaries.retain(|id, _| shown.contains(id));
        let released = self.watch_needs.released(&needs);
        self.watch_needs = needs;
        let Some(connection) = self.connection.clone() else {
            return;
        };
        for params in released {
            let project_id = params.project_id;
            let reply = connection.request(Request::WatchRelease(params));
            cx.spawn(async move |_, _| match reply.await {
                Ok(Outcome::Result(_)) => {}
                Ok(Outcome::Error(body)) => {
                    tracing::warn!(%project_id, "watch.release failed: {}", body.message);
                }
                Err(error) => tracing::warn!(%project_id, "watch.release failed: {error:#}"),
            })
            .detach();
        }
    }
}
