//! New panes, the default-agent prompt and the action dispatcher `Shell::run`.

use crate::shell::media_pane::MediaZoom;
use crate::shell::pr_connect::ConnectTo;
use crate::*;

impl Shell {
    /// Starts an agent or a shell (the workspace's default of that kind) in the workspace folder
    /// and shows it next to the focused pane of the active tab, split along `axis`.
    pub(crate) fn new_pane(
        &mut self,
        kind: SessionKind,
        axis: Axis,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.new_pane_with(kind, None, axis, window, cx);
    }

    /// [`Shell::new_pane`] with an agent profile picked (`None` = the workspace's default of
    /// `kind`, which must be set; a picked profile needs no default).
    pub(crate) fn new_pane_with(
        &mut self,
        kind: SessionKind,
        profile: Option<String>,
        axis: Axis,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.spawn_pane(kind, profile, SpawnAt::Beside(axis), window, cx);
    }

    /// Starts a session of `kind` (`profile` as in [`Shell::new_pane_with`]) and shows it where
    /// `placement` says: beside the focused pane, or on an edge of a given pane in the tab that
    /// holds it (a drop from the `+` row, which may be a tab in a detached window).
    pub(crate) fn spawn_pane(
        &mut self,
        kind: SessionKind,
        profile: Option<String>,
        placement: SpawnAt,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let scope = match &placement {
            SpawnAt::Beside(_) => self.tab_scope(window),
            SpawnAt::At(project, target, _) => self
                .tab_holding(*project, target)
                .map(|tab| (*project, tab)),
        };
        let Some((project_id, tab_id)) = scope else {
            return;
        };
        if self.still_starting(cx)
            || (profile.is_none() && self.ask_for_default(project_id, kind, window, cx))
        {
            return;
        }
        self.starting_pane = Some(kind);
        cx.notify();
        let params = lifecycle::spawn_params(project_id, Some(tab_id), kind, profile.as_deref());
        let spawned = connection.call::<SessionSpawnResult>(Request::SessionSpawn(params));
        cx.spawn_in(window, async move |this, cx| {
            let spawned = spawned.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                shell.starting_pane = None;
                match spawned {
                    Ok(spawned) => {
                        // In the tab the request came from when a detached window shows it,
                        // else next to the focused pane of the tab active now (the user may
                        // have switched tabs meanwhile), unless the daemon placed it already.
                        match placement {
                            SpawnAt::Beside(axis) => shell.place_session(
                                project_id,
                                spawned.session_id,
                                Some(tab_id),
                                axis,
                                window,
                                cx,
                            ),
                            SpawnAt::At(_, target, edge) => shell.place_session_at(
                                (project_id, tab_id),
                                spawned.session_id,
                                &target,
                                edge,
                                window,
                                cx,
                            ),
                        }
                        shell.sync_panes(window, cx);
                    }
                    Err(error) => {
                        tracing::warn!(%project_id, "session.spawn failed: {error:#}");
                        let what = lifecycle::kind_noun(kind);
                        shell.toast_error(format!("Cannot start {what}: {error:#}"), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The installed agent profiles a new pane can start with in the active workspace, its
    /// default first (the `+` menu and the palette).
    pub(crate) fn pane_agents(&self, host: HostId) -> Vec<lifecycle::PaneAgent> {
        self.pane_agents_of(self.workspace_of(host))
    }

    /// [`Shell::pane_agents`] for `project_id` (the `+` row of a detached window reads the
    /// workspace of its own tab).
    pub(crate) fn pane_agents_of(&self, project_id: Option<Ulid>) -> Vec<lifecycle::PaneAgent> {
        let default = project_id.and_then(|id| {
            let project = self.sidebar.projects().iter().find(|p| p.id == id)?;
            project.default_agent.as_deref()
        });
        lifecycle::pane_agents(&self.agent_profiles, default)
    }

    /// True (after a toast) while another pane is still starting: one `session.spawn` at a
    /// time.
    pub(crate) fn still_starting(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let Some(kind) = self.starting_pane else {
            return false;
        };
        let (still, what) = (lifecycle::STILL_STARTING, lifecycle::kind_noun(kind));
        self.toast_error(format!("{still} {what}; try again once it shows."), cx);
        true
    }

    /// True (after telling the user and opening the workspace menu) when the workspace has no
    /// default profile of `kind`; the daemon would refuse to start one.
    pub(crate) fn ask_for_default(
        &mut self,
        project_id: Ulid,
        kind: SessionKind,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let project = (self.sidebar.projects().iter()).find(|project| project.id == project_id);
        let (default, what) = match kind {
            SessionKind::Agent => (project.map(|p| &p.default_agent), "agent"),
            SessionKind::Shell => (project.map(|p| &p.default_shell), "shell"),
        };
        let missing = default.is_some_and(Option::is_none);
        if missing {
            self.toast_error(
                format!("Pick a default {what} for this workspace, then try again."),
                cx,
            );
            // The menu hangs on a Space window's title bar: not opened from a detached one.
            if self.detached_key(window).is_none() {
                self.open_workspace_menu_at_switcher(project_id, window, cx);
            }
        }
        missing
    }

    /// A shortcut (SPEC §13). Terminal commands (paste) are handled by the focused pane.
    pub(crate) fn run(
        &mut self,
        Run(command): &Run,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A detached window acts on its own tab with its own list of commands (spec §4.2).
        if let Some(key) = self.detached_key(window) {
            return self.run_detached(key, *command, window, cx);
        }
        // Shortcuts act on the daemon: off while its connection is down (dialogs keep their keys).
        if self.reconnecting() && !self.modal_open() {
            return;
        }
        // Voice input types into the field that has the keyboard, so it acts before the
        // focused-field checks below hand the key to that field, and before anything moves
        // the focus (§20G).
        if *command == Command::VoiceInput {
            return self.toggle_voice(window, cx);
        }
        // Another window shows a dialog: it comes forward instead of the key doing nothing.
        if self.raise_modal(window, cx) {
            return;
        }
        // A shortcut ends every open popover and gives the keyboard back before it acts. The
        // context menu key pressed while a menu is open only closes it.
        let menu_was_open = self.menu_open();
        self.dismiss_menus(window, cx);
        // Shortcuts still fire while a title is edited: save it first (closing its tab, …).
        self.finish_rename(true, window, cx);
        // Its own shortcut closes the palette again.
        if *command == Command::CommandPalette && self.palette.is_some() {
            return self.close_palette(window, cx);
        }
        // The context menu acts before the focused-field guards below: it must work from a
        // pane, the file tree or the sidebar filter, and never takes the key from a dialog.
        if *command == Command::ContextMenu {
            if self.modal_open() {
                cx.propagate();
            } else if !menu_was_open {
                self.context_menu(window, cx);
            }
            return;
        }
        // The dialogs are modal: bound keys go on to their key handler (e.g. Ctrl+Alt+digit
        // is AltGr on many layouts) instead of acting behind them.
        if self.modal_open() {
            cx.propagate();
            return;
        }
        // ADR 0115: no sidebar in a window per workspace.
        if self.window_mode == WindowMode::PerWorkspace
            && matches!(
                *command,
                Command::ToggleSidebar | Command::ToggleCompactSidebar | Command::FocusSidebar
            )
        {
            return;
        }
        // Alt+→ takes the keyboard from the sidebar filter back to the center; Alt+← stays.
        if self.filter_focus.is_focused(window)
            && let Command::Focus(direction @ (Direction::Left | Direction::Right)) = *command
        {
            if direction == Direction::Right {
                self.sidebar.end_browse();
                self.focus_center(window, cx);
            }
            return;
        }
        // Alt+0 acts before the field guards below: it must work from the composer, a comment
        // draft or the commit box. While the filter has the keyboard it gives it back.
        if *command == Command::FocusSidebar {
            if self.filter_focus.is_focused(window) {
                self.sidebar.end_browse();
                return self.focus_pane(window, cx);
            }
            return self.focus_sidebar(window, cx);
        }
        // Same for the follow-up field while it has the keyboard, unless its card stopped
        // showing it (session exited, card moved on): then the shortcut acts as usual.
        if self.follow_up_focus.is_focused(window) {
            if self.follow_up_shown() {
                cx.propagate();
                return;
            }
            self.follow_up = None;
            window.focus(&self.focus_handle, cx);
        }
        // Same for a Docs comment draft (Ctrl+Alt+M is AltGr+M on many layouts).
        if self.comment_focus.is_focused(window) {
            if self.comment_draft(self.space_host(window)).is_some() {
                cx.propagate();
                return;
            }
            window.focus(&self.focus_handle, cx);
        }
        // Same for the Git commit box (Esc leaves it, then shortcuts act again), unless it went
        // away (everything committed, mode switched): then the list takes the keyboard back.
        if self.git_commit_focus.is_focused(window) {
            if self.git_commit_shown(self.space_host(window)) {
                cx.propagate();
                return;
            }
            window.focus(&self.git_focus, cx);
        }
        // Same for Agent Review's verify commands.
        if self.review_typing(window) {
            cx.propagate();
            return;
        }
        // Same for a file pane's find / replace fields while they have the keyboard (Esc gives
        // it back), except the editor commands (Ctrl+S, Ctrl+F, Ctrl+H act from there).
        let field = (self.focused_doc(window)).filter(|(project_id, path)| {
            self.doc_focused(*project_id, path, DocFocus::Find, window)
                || self.doc_focused(*project_id, path, DocFocus::Replace, window)
        });
        if let Some((project_id, path)) = field {
            let open = (self.doc(project_id, &path))
                .is_some_and(|doc| doc.find.is_some() && !doc.previewing());
            let files_command = matches!(
                command,
                Command::SaveFile
                    | Command::FindInFile
                    | Command::ReplaceInFile
                    | Command::CloseFileTab
                    | Command::ToggleFilePreview
                    | Command::ToggleFileSplit
            );
            if open && !files_command {
                cx.propagate();
                return;
            }
            if !open {
                window.focus(&self.focus_handle, cx);
            }
        }
        // Same for the Docs filter while it has the keyboard.
        if self.docs_filter_focus.is_focused(window) {
            if self.view(self.space_host(window)) == View::Docs {
                cx.propagate();
                return;
            }
            window.focus(&self.focus_handle, cx);
        }
        // Board keys while a Jira field has the keyboard: the field types them (the Board
        // context is on over the Jira list too, for its arrow keys).
        if (self.jira_filter_focus.is_focused(window) || self.jira_keys_focus.is_focused(window))
            && command.context() == Some(BOARD_CONTEXT)
        {
            cx.propagate();
            return;
        }
        // Same for the sidebar filter while it has the keyboard, except the shortcuts that
        // leave it (Peek, Next Inbox entry, Toggle sidebar, Toggle compact sidebar).
        if self.filter_focus.is_focused(window) {
            if matches!(
                command,
                Command::Peek
                    | Command::NextInbox
                    | Command::ToggleSidebar
                    | Command::ToggleCompactSidebar
            ) {
                self.focus_pane(window, cx);
            } else {
                cx.propagate();
                return;
            }
        }
        // Same for the focused pane's composer (§20B.1), unless it went away. Its own shortcut
        // keeps it focused (Ctrl+Shift+Enter would read as Ctrl+Enter: send); the Chat switch
        // still acts (AltGr is Ctrl+Alt, but no layout types a char on Ctrl+Alt+T).
        if self.composer_focus.is_focused(window) {
            if self.composer_session(window).is_none() {
                self.focus_pane(window, cx);
            } else if *command != Command::ToggleChat {
                if *command != Command::OpenComposer {
                    cx.propagate();
                }
                return;
            }
        }
        // View keys (Board, Docs, ...) while the peek's reply box has the keyboard: the box types
        // them, and nothing closes the peek or acts on the view behind it.
        if self.peek_focus.is_focused(window) && command.context().is_some() {
            cx.propagate();
            return;
        }
        // A shortcut that acts ends the peek too (it restores the keyboard first, so a shortcut
        // typed in the peek still runs); its own shortcut toggles it below.
        if *command != Command::Peek {
            self.close_peek(window, cx);
        }
        if self.view(self.space_host(window)) != View::Terminals {
            match *command {
                // No page can show here: nothing happens, the view stays.
                Command::SplitBrowser if mkrew_ui::browser::available().is_err() => return,
                // Opening or picking a tab or pane shows the terminals.
                Command::NewShellTab
                | Command::NewAgentTab
                | Command::NewNote
                | Command::NextTab
                | Command::PreviousTab
                | Command::Tab(_)
                | Command::SplitRight
                | Command::SplitDown
                | Command::SplitAgent
                | Command::SplitShell
                | Command::SplitBrowser
                | Command::Layout(_) => self.show_view(View::Terminals, window, cx),
                // The rest act on panes that are not on screen.
                Command::RenameTab
                | Command::RenamePane
                | Command::CloseTab
                | Command::Focus(Direction::Up | Direction::Down)
                | Command::Resize(_)
                | Command::EqualizePanes
                | Command::ZoomPane
                | Command::MoveTabLeft
                | Command::MoveTabRight
                | Command::ToggleChat
                | Command::BrowserAddress
                | Command::BrowserBack
                | Command::BrowserForward
                | Command::BrowserReload
                | Command::BrowserOpenExternal
                | Command::DbWrite
                | Command::DbRevert
                | Command::DbExecute
                | Command::DbExecuteLine
                | Command::DbStop
                | Command::DbFilter
                | Command::DbRefresh
                | Command::DbShowBrowse
                | Command::DbShowExecute
                | Command::MeetingStamp
                | Command::MeetingKeywords
                | Command::ClosePane => return,
                _ => {}
            }
        }
        match *command {
            Command::AddWorkspace => self.add_workspace(window, cx),
            Command::Workspace(n) => {
                let nth = self
                    .shown_workspaces(self.space_host(window))
                    .get(usize::from(n) - 1)
                    .copied();
                if let Some(project_id) = nth {
                    self.route_workspace(project_id, Then::Nothing, false, None, window, cx);
                }
            }
            Command::NextWorkspace => self.cycle_workspace(1, window, cx),
            Command::PreviousWorkspace => self.cycle_workspace(-1, window, cx),
            Command::NewShellTab => self.new_tab(SessionKind::Shell, window, cx),
            Command::NewAgentTab => self.new_tab(SessionKind::Agent, window, cx),
            Command::NewNote => self.new_note(None, window, cx),
            Command::NextTab => {
                self.switch_tab(|tabs, hidden| tabs.activate_offset(1, hidden), window, cx);
            }
            Command::PreviousTab => {
                self.switch_tab(|tabs, hidden| tabs.activate_offset(-1, hidden), window, cx);
            }
            Command::Tab(n) => self.switch_tab(
                |tabs, hidden| {
                    tabs.activate_nth(usize::from(n) - 1, hidden);
                },
                window,
                cx,
            ),
            Command::RenameTab => self.start_rename(window, cx),
            Command::RenamePane => {
                if let Some(session_id) = self.focused_session(window) {
                    self.start_pane_rename(session_id, window, cx);
                }
            }
            Command::CloseTab | Command::ClosePane
                if self.focused_media(window).is_some_and(|slot| slot.floating) =>
            {
                // The preview covers the pane and tab behind it: only it closes.
                self.close_floating(window, cx);
            }
            Command::CloseTab => {
                if let Some((project_id, tab_id)) = self.tab_scope(window) {
                    self.close_tab(project_id, tab_id, window, cx);
                }
            }
            Command::SplitRight => self.split(Axis::Vertical, window, cx),
            Command::SplitDown => self.split(Axis::Horizontal, window, cx),
            // Exactly the + Agent / + Shell buttons.
            Command::SplitAgent => self.new_pane(SessionKind::Agent, Axis::Vertical, window, cx),
            Command::SplitShell => self.new_pane(SessionKind::Shell, Axis::Vertical, window, cx),
            Command::SplitBrowser => self.split_browser(window, cx),
            Command::BrowserAddress
            | Command::BrowserBack
            | Command::BrowserForward
            | Command::BrowserReload
            | Command::BrowserOpenExternal => self.browser_command(*command, window, cx),
            Command::DbNewConnection
            | Command::DbWrite
            | Command::DbRevert
            | Command::DbExecute
            | Command::DbExecuteLine
            | Command::DbStop
            | Command::DbFilter
            | Command::DbRefresh
            | Command::DbShowBrowse
            | Command::DbShowExecute => self.db_command(*command, window, cx),
            Command::MeetingOpen
            | Command::MeetingToggle
            | Command::MeetingStamp
            | Command::MeetingKeywords
            | Command::MeetingFloat => self.meeting_command(*command, window, cx),
            Command::E2eOpen | Command::E2eSmoke | Command::E2eRerunFailed | Command::E2eStop => {
                self.e2e_command(*command, window, cx);
            }
            Command::ToolsOpen | Command::ToolsCopy => {
                self.tools_command(*command, window, cx);
            }
            Command::Layout(preset) => self.apply_layout(preset, window, cx),
            Command::Focus(direction) => self.move_focus(direction, window, cx),
            Command::Resize(direction) => {
                let Some((project_id, _)) = self.tab_scope(window) else {
                    return;
                };
                let write = self
                    .with_tab(window, |tabs| tabs.resize_focused(direction))
                    .flatten();
                if let Some(write) = write {
                    self.save_layout(project_id, write, window, cx);
                    cx.notify();
                }
            }
            Command::EqualizePanes => {
                let Some((project_id, _)) = self.tab_scope(window) else {
                    return;
                };
                let write = self.with_tab(window, Tabs::equalize_active).flatten();
                if let Some(write) = write {
                    self.save_layout(project_id, write, window, cx);
                    cx.notify();
                }
            }
            Command::ZoomPane => {
                if self.with_tab(window, Tabs::toggle_zoom).unwrap_or(false) {
                    self.sync_panes(window, cx);
                    cx.notify();
                }
            }
            Command::ClosePane => self.close_focused_pane(window, cx),
            Command::OpenInZed => {
                // The pane's own workspace (a detached window may show another one).
                if let Some((project_id, file)) = self.focused_doc(window) {
                    return self.open_file_in_zed(project_id, &file, cx);
                }
                match self.workspace_in(window) {
                    // Docs open the shown file (SPEC §13 "workspace or current file").
                    Some(project_id)
                        if self.view(self.space_host(window)) == View::Docs
                            && self
                                .docs
                                .get(&project_id)
                                .is_some_and(|docs| docs.selected.is_some()) =>
                    {
                        self.open_doc_in_zed(project_id, cx);
                    }
                    // Git opens the selected changed file while the diff pane is the focused pane.
                    Some(project_id)
                        if self.focused_diff(window).is_some()
                            && self
                                .git
                                .get(&project_id)
                                .is_some_and(|view| view.selected.is_some()) =>
                    {
                        self.open_git_file_in_zed(project_id, cx);
                    }
                    Some(project_id) => self.open_in_zed(project_id, cx),
                    None => {}
                }
            }
            Command::NextInbox => self.jump_next_inbox(window, cx),
            Command::PreviousInbox => self.jump_previous_inbox(window, cx),
            // Again while it has the keyboard closes it.
            Command::Peek => {
                if self.peek.as_ref().is_some_and(|peek| peek.focused) {
                    self.close_peek(window, cx);
                } else if let Some(first) = self.inbox_entries().first() {
                    self.open_peek(first.session_id, true, window, cx);
                }
            }
            Command::OpenComposer => self.open_composer(window, cx),
            Command::ToggleChat => {
                if let Some(session) = self.focused_agent(window) {
                    self.toggle_view(session, window, cx);
                }
            }
            Command::SendSelection => self.open_selection_dialog(window, cx),
            Command::ShowBoard
                if self.view(self.space_host(window)) == View::Board && self.jira_on =>
            {
                if let Some(project_id) = self.workspace_in(window) {
                    self.toggle_board_source(project_id, window, cx);
                }
            }
            Command::ShowBoard => self.show_view(View::Board, window, cx),
            Command::ShowTerminals => self.show_view(View::Terminals, window, cx),
            Command::ShowDocs => self.show_view(View::Docs, window, cx),
            Command::ShowFileTree => self.show_file_tree(window, cx),
            Command::ShowGitPanel => self.show_git_panel(window, cx),
            Command::ShowSchedules => self.show_schedules_panel(window, cx),
            Command::ShowSecurity => self.show_security_panel(window, cx),
            Command::ShowPullRequests => self.pr_shortcut(window, cx),
            Command::ConnectForge => self.open_connect_forge(ConnectTo::Any, window, cx),
            Command::SecurityScan => self.security_command(true, window, cx),
            Command::SecurityStop => self.security_command(false, window, cx),
            Command::SecurityFix => self.fix_command(window, cx),
            Command::ShowDiff => {
                if let Some(project_id) = self.workspace_in(window) {
                    self.open_diff(project_id, documents::Place::NewTab, window, cx);
                }
            }
            Command::QuickOpen | Command::SearchInFiles => {
                let scope = palette::scope_for(*command).unwrap_or(palette::Scope::All);
                self.open_palette_on(scope, window, cx);
            }
            Command::CommandPalette => self.open_palette(window, cx),
            Command::OpenSettings => self.open_settings_dialog(window, cx),
            Command::ToggleTheme => self.toggle_theme(window, cx),
            Command::SelectTheme => self.open_theme_picker(window, cx),
            Command::ToggleFullScreen => window.toggle_fullscreen(),
            Command::ToggleSidebar => self.toggle_sidebar(window, cx),
            Command::ToggleCompactSidebar => self.toggle_compact_sidebar(window, cx),
            Command::ToggleInspector => self.toggle_inspector(window, cx),
            Command::TogglePanelSide => self.toggle_panel_side(cx),
            Command::SplitWindows => self.open_split_picker(window, cx),
            Command::CombineWindows => self.combine_windows(window, cx),
            // Handled at the top of `run`.
            Command::VoiceInput => {}
            Command::AskAi => self.open_ask(window, cx),
            Command::ReviewOpen => self.open_review(window, cx),
            // A user's key can press these anywhere; the palette lists them with the pane only.
            Command::ReviewScan
            | Command::ReviewAssess
            | Command::ReviewApply
            | Command::ReviewCopy
            | Command::ReviewApplied
            | Command::ReviewDismiss
            | Command::ReviewDeleteAnswer
            | Command::ReviewProjects
            | Command::ReviewClear => {
                if self.review_focused(window) {
                    self.run_review(*command, window, cx);
                }
            }
            Command::ContextMenu | Command::FocusSidebar => {}
            // Only bound while the Git list or diff has focus.
            Command::GitToggleMode => self.git_key(git_view::Key::ToggleMode, window, cx),
            Command::GitToggleHistory => self.git_key(git_view::Key::ToggleHistory, window, cx),
            Command::GitNextHunk => self.git_key(git_view::Key::NextHunk, window, cx),
            Command::GitPreviousHunk => self.git_key(git_view::Key::PreviousHunk, window, cx),
            Command::GitStage => {
                self.git_key(git_view::Key::Stage(git_view::Stage::Stage), window, cx);
            }
            Command::GitUnstage => {
                self.git_key(git_view::Key::Stage(git_view::Stage::Unstage), window, cx);
            }
            Command::GitFocusCommit => {
                if self.git_commit_shown(self.space_host(window)) {
                    window.focus(&self.git_commit_focus, cx);
                    cx.notify();
                }
            }
            Command::GitToggleDiffMode => self.set_diff_mode(self.diff_mode.other(), cx),
            Command::GitToggleWrap => self.set_diff_wrap(!self.diff_wrap, cx),
            Command::GitToggleViewed => self.toggle_selected_viewed(window, cx),
            Command::PrNextHunk
            | Command::PrPreviousHunk
            | Command::PrToggleViewed
            | Command::PrToggleDiffMode
            | Command::PrToggleWrap
            | Command::PrNextThread
            | Command::PrPreviousThread
            | Command::PrComment => self.pr_command(*command, window, cx),
            Command::PrSubmit => self.pr_submit_command(window, cx),
            Command::PrReply | Command::PrResolve | Command::PrReopen | Command::PrFoldThread => {
                self.pr_thread_command(*command, window, cx);
            }
            Command::PrDraftAdd
            | Command::PrDraftSend
            | Command::PrDraftContinue
            | Command::PrDraftDiscard
            | Command::PrDraftPlace => {
                self.pr_draft_command(*command, window, cx);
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
                self.pr_action_command(*command, window, cx);
            }
            Command::GitStageAll => self.git_stage_all(git_view::Stage::Stage, window, cx),
            Command::GitUnstageAll => self.git_stage_all(git_view::Stage::Unstage, window, cx),
            Command::GitDiscard => self.git_discard_selected(window, cx),
            Command::GitFetch | Command::GitPush => {
                let remote = match *command {
                    Command::GitFetch => Remote::Fetch,
                    _ => Remote::Push,
                };
                if let Some(project_id) = self.workspace_in(window) {
                    self.run_git_remote(project_id, remote, window, cx);
                }
            }
            Command::SaveFile => {
                // Only bound in a file pane (`EDITOR_CONTEXT`).
                if let Some((project_id, path)) = self.focused_doc(window) {
                    self.save_file(project_id, path, None, window, cx);
                }
            }
            Command::MediaZoomIn | Command::MediaZoomOut | Command::MediaFitToggle => {
                // Only bound in a media view (`MEDIA_CONTEXT`).
                if let Some(slot) = self.focused_media(window) {
                    let zoom = match *command {
                        Command::MediaZoomIn => MediaZoom::In,
                        Command::MediaZoomOut => MediaZoom::Out,
                        _ => MediaZoom::Fit,
                    };
                    self.zoom_media(&slot, zoom, window, cx);
                }
            }
            Command::MediaCopy => {
                if let Some(slot) = self.focused_media(window) {
                    self.copy_media(&slot, window, cx);
                }
            }
            Command::MediaOpenAsPane => {
                if self.focused_media(window).is_some_and(|slot| slot.floating) {
                    self.floating_to_pane(window, cx);
                }
            }
            Command::OpenKept => {
                // Only the tree's cursor: in the editor or a find field Alt+Enter stays theirs.
                if !(self.file_tree_shown(self.space_host(window))
                    && self.files_focus.is_focused(window))
                {
                    cx.propagate();
                    return;
                }
                if let Some(project_id) = self.workspace_in(window) {
                    let cursor = self.files_view(project_id).enter_target();
                    if let Some(cursor) = cursor {
                        self.click_file(project_id, &cursor, true, window, cx);
                    }
                }
            }
            Command::ToggleIgnored => {
                // Only bound while the tree has the keyboard.
                if let Some(project_id) = self.workspace_in(window) {
                    let requests = self.files_view(project_id).toggle_ignored();
                    self.files_requests(project_id, requests, window, cx);
                }
            }
            Command::ToggleDocSource => {
                // Only bound while Docs are shown.
                if let Some(docs) = self
                    .workspace_in(window)
                    .and_then(|id| self.docs.get_mut(&id))
                {
                    docs.toggle_mode();
                    cx.notify();
                }
            }
            Command::ToggleFilePreview => {
                // Only bound in a file pane.
                if let Some(slot) = self.focused_media(window) {
                    if media::Kind::of(&slot.file.path) == Some(media::Kind::Svg) {
                        self.edit_svg_source(&slot, window, cx);
                    }
                } else if let Some((project_id, path)) = self.focused_doc(window) {
                    self.toggle_file_preview(project_id, &path, window, cx);
                }
            }
            Command::ToggleFileSplit => {
                // Only bound in a file pane.
                if let Some((project_id, path)) = self.focused_doc(window) {
                    self.toggle_file_split(project_id, &path, window, cx);
                }
            }
            Command::AddComment => {
                // Only bound while Docs are shown or the Git list or diff has focus.
                if let (Some(project_id), Some(context)) =
                    (self.workspace_in(window), self.comment_context(window))
                {
                    self.start_comment(project_id, context, window, cx);
                }
            }
            Command::SendComments => {
                // Only bound while Docs are shown or the Git list or diff has focus.
                if let (Some(project_id), Some(context)) =
                    (self.workspace_in(window), self.comment_context(window))
                {
                    self.open_send_dialog(project_id, context, window, cx);
                }
            }
            Command::PickDown | Command::PickUp => {
                // Only bound while Docs are shown or the Git list or diff has focus; a focused text
                // field, comment draft or dialog never gets here (the guards above).
                self.pick_step(*command == Command::PickDown, window, cx);
            }
            Command::NewTask => {
                if let Some(project_id) = self.workspace_in(window) {
                    // The new card shows up on the board.
                    self.show_view(View::Board, window, cx);
                    self.open_task_dialog(TaskDialog::new(project_id), window, cx);
                }
            }
            Command::RunTask if self.jira_side_shown(self.space_host(window)) => {}
            // Only bound while Docs are shown or the Git list or diff has focus.
            Command::NextComment => self.step_comment(true, window, cx),
            Command::PreviousComment => self.step_comment(false, window, cx),
            Command::ReplyComment => self.reply_selected_comment(window, cx),
            Command::ResolveComment => self.resolve_selected_comment(window, cx),
            Command::MoveTabLeft => self.move_active_tab(-1, window, cx),
            Command::MoveTabRight => self.move_active_tab(1, window, cx),
            Command::ApproveCard if self.jira_side_shown(self.space_host(window)) => {}
            Command::Card(key) if self.jira_side_shown(self.space_host(window)) => {
                self.jira_key(key, window, cx)
            }
            Command::Card(key) => self.card_key(key, window, cx),
            Command::ApproveCard => {
                // Only bound while a board is shown; the selection may be another workspace's.
                let target = (self.workspace_in(window)).and_then(|id| {
                    (self.board).approve_target(self.selected_card, self.board_scope(id))
                });
                if let Some(task_id) = target {
                    self.approve_task(task_id, window, cx);
                }
            }
            Command::RunTask => {
                // Only bound while a board is shown; the selection may be another workspace's.
                let target = (self.workspace_in(window)).and_then(|id| {
                    (self.board).run_target(self.selected_card, self.board_scope(id))
                });
                if let Some(task_id) = target {
                    self.run_task(task_id, window, cx);
                }
            }
            Command::RunStart => {
                if let Some(project_id) = self.workspace_in(window) {
                    if self.run_summary(project_id).rows.is_empty() {
                        self.open_run_setup(project_id, true, window, cx);
                    } else {
                        self.run_action(project_id, RunAction::Start, None, window, cx);
                    }
                }
            }
            Command::RunRestart | Command::RunStop => {
                let action = match *command {
                    Command::RunRestart => RunAction::Restart,
                    _ => RunAction::Stop,
                };
                // Nothing to restart or stop: no run session lives.
                if let Some(project_id) = self
                    .workspace_in(window)
                    .filter(|id| self.run_summary(*id).any_live())
                {
                    self.run_action(project_id, action, None, window, cx);
                }
            }
            // Handled by the focused terminal pane; a TSP pane has none in the tree, so the
            // shell routes them for it.
            Command::Copy | Command::Paste | Command::PageUp | Command::PageDown => {
                self.tsp_command(*command, window, cx);
            }
            Command::CopyMode | Command::LinkHints => {}
            // A focused terminal pane handles it itself.
            Command::Find => {
                if self.focused_doc(window).is_some() {
                    self.open_file_find(false, window, cx);
                } else if self.view(self.space_host(window)) == View::Docs {
                    window.focus(&self.docs_filter_focus, cx);
                    cx.notify();
                }
            }
            Command::FindInFile => self.open_file_find(false, window, cx),
            Command::ReplaceInFile => self.open_file_find(true, window, cx),
            // Bound in a file pane only.
            Command::CloseFileTab => match self.focused_media(window) {
                // The preview covers the pane behind it: Ctrl+W closes only the preview.
                Some(slot) if slot.floating => self.close_floating(window, cx),
                _ => self.close_focused_pane(window, cx),
            },
            Command::MoveTabToNewWindow => {
                if let Some((project, tab_id)) = self.tab_scope(window) {
                    let tab = DockTab::Terminal { project, tab_id };
                    self.move_tab_to_new_window(tab, None, window, cx);
                }
            }
        }
    }
}
