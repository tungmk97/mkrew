//! Startup and the daemon link: `Shell::new`, refresh, loads, incoming-frame dispatch.

use std::io::Write;

use mkrew_ui::connect::{MachineError, close_gone};

use crate::*;
use mkrew_ui::pr_view::reply;

impl Shell {
    pub(crate) fn new(
        launched: Instant,
        paths: Paths,
        keymap: Keymap,
        keymap_errors: &[KeymapError],
        opening: Opening,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let Opening { target, id, jump } = opening;
        // A machine window never hides to a tray: it has none, and closing it ends it (the
        // agents keep running on the other computer).
        let local = !target.is_machine();
        let keymap_file = paths.keymap_file();
        let settings_file = paths.settings_file();
        // A broken settings file keeps the defaults, like the other reads here.
        let settings = mkrew_core::settings::load(&settings_file).unwrap_or_default();
        let notify = settings.notify;
        // A machine window shows the OS notifications of the other computer's sessions here
        // (its daemon shows them there); this computer's daemon notifies for the local window.
        let machine_notices = match &target {
            Target::Machine(machine) => Some(MachineNotices::new(
                machine.name.clone(),
                mkrew_daemon::from_env(),
            )),
            Target::Local | Target::Missing { .. } => None,
        };
        let features = settings.features;
        let jira_on = !settings.jira.site.trim().is_empty();
        let jira_mine = settings.jira.mine;
        let jira_layout = settings.jira.layout;
        let hide_from_sharing = settings.meeting.hide_from_sharing;
        let ui = settings.ui;
        let diff_mode = ui.diff_mode;
        let diff_wrap = ui.diff_wrap;
        let close_to_tray = attention::close_to_tray_for(ui.close_to_tray, local);
        let reading_default = ui.reading_width;
        let chat_default = ui.chat_default;
        let board_all = ui.board_all_workspaces;
        let (md_mode, md_split) = (ui.md_mode, files_view::md_split_share(ui.md_split));
        let inspector_width = inspector::saved_width(ui.inspector_width);
        let sidebar_width = sidebar::saved_width(ui.sidebar_width);
        let sidebar_mode = ui.sidebar;
        let right_panel = inspector::RightPanel::from_mode(ui.right_panel);
        let panel_side = ui.panel_side;
        let run_button = ui.run_button;
        let (window_mode, open_pref) = (ui.window_mode, ui.open_workspace);
        let prompts_dir = paths.prompts_dir();
        let themes_dir = paths.themes_dir();
        let config_dir = paths.config_dir.clone();
        // The first Space window (ADR 0115): the window this Shell is created in.
        let first_space = window.window_handle();
        let first = HostId::Space(SpaceKey(0));
        let (page_events, page_inbox) = async_channel::unbounded();
        cx.spawn(async move |this, cx| {
            while let Ok((id, event)) = page_inbox.recv().await {
                if Shell::with_primary(&this, cx, |shell, window, cx| {
                    shell.page_event(id, event, window, cx)
                })
                .await
                .is_none()
                {
                    break;
                }
            }
        })
        .detach();
        // The tray icon (Windows): its clicks arrive here from the tray thread. A machine
        // window keeps the hidden tray window (the single-instance target) but shows no icon.
        let (mut desktop, tray_events) = Desktop::new(&id, local);
        desktop.attach(window);
        cx.spawn(async move |this, cx| {
            while let Ok(event) = tray_events.recv().await {
                let handled = Shell::with_primary(&this, cx, |shell, window, cx| {
                    shell.tray_event(event, window, cx)
                })
                .await;
                if handled.is_none() {
                    return;
                }
            }
        })
        .detach();
        // A machine window started by the launcher reads `quit` lines on its stdin (Quit, update
        // install and Remove of this computer's window): its own quit path asks about unsaved
        // changes. Nothing on stdin (a window started by hand) or its end does nothing.
        if matches!(target, Target::Machine(_)) {
            let (commands, commands_rx) = async_channel::unbounded();
            let reader = std::thread::Builder::new()
                .name("mkrew-launcher-commands".into())
                .spawn(move || {
                    for command in mkrew_ui::launcher::read_commands(std::io::stdin().lock()) {
                        if commands.send_blocking(command).is_err() {
                            return;
                        }
                    }
                });
            if let Err(error) = reader {
                tracing::warn!("cannot read the launcher's commands: {error}");
            }
            cx.spawn(async move |this, cx| {
                while let Ok(mkrew_ui::launcher::Command::Quit) = commands_rx.recv().await {
                    let quit = Shell::with_primary(&this, cx, |shell, window, cx| {
                        shell.quit_ui(window, cx)
                    })
                    .await;
                    if quit.is_none() {
                        return;
                    }
                }
            })
            .detach();
        }
        // Elapsed/idle times and the loading marks move on their own (§11).
        cx.spawn(async move |this, cx| {
            let mut last = status::now_ms();
            loop {
                cx.background_executor().timer(theme::STATUS_TICK).await;
                let now = status::now_ms();
                let ticked = Shell::with_primary(&this, cx, |shell, window, cx| {
                    shell.poll_config_files(cx);
                    // Toasts hide here, within one tick of their time (SPEC §14).
                    if shell.toasts.expire(Instant::now()) {
                        shell.toasts_left(cx);
                        cx.notify();
                    }
                    shell.warn_running_sessions(cx);
                    if shell.windows_dirty {
                        shell.save_windows(cx);
                    }
                    shell.sync_thread(cx);
                    shell.sync_tsps(cx);
                    shell.poll_machines(cx);
                    shell.meeting_tick(window, cx);
                    // Clicks of this window's own notifications where they come back on a
                    // channel (not Windows: there the toast's link starts `mkrew`).
                    let clicked = (shell.machine_notices.as_mut())
                        .map(MachineNotices::take_clicks)
                        .unwrap_or_default();
                    for (session, project) in clicked {
                        shell.notification_clicked(session, project, window, cx);
                    }
                    // Pull requests on screen ask the host again every minute (spec §7).
                    if now / 60_000 != last / 60_000 {
                        shell.refresh_prs_shown(window, cx);
                        shell.poll_pr_panes(window, cx);
                    }
                    let sessions = shell.sidebar.sessions();
                    let board_due = shell.spaces_shown().any(|(key, project)| {
                        project.is_some_and(|project_id| {
                            shell.view(HostId::Space(key)) == View::Board
                                && (shell.board).redraw_due(
                                    shell.board_scope(project_id),
                                    sessions,
                                    last,
                                    now,
                                )
                        })
                    });
                    // The recording meter has its own faster redraw (`toggle_voice`).
                    let transcribing = matches!(shell.voice, voice::State::Transcribing);
                    let jira_busy = shell.jira.values().any(JiraView::busy);
                    // The Files tree's mark while ignored files load.
                    let files_busy = shell.files.values().any(FilesView::revealing);
                    let db_busy = (shell.dbs.values()).any(|ui| {
                        ui.page_pending
                            || matches!(ui.model.conn, mkrew_ui::db_view::ConnState::Connecting)
                    });
                    // A running E2E run's elapsed time and mark.
                    let e2e_busy = !shell.e2es.is_empty()
                        && (shell.keys_on_screen().iter()).any(|key| {
                            matches!(key, PaneKey::E2e(id)
                                if shell.e2es.get(id).is_some_and(|ui| ui.model.running().is_some()))
                        });
                    let second = now / 1_000 != last / 1_000;
                    let tick = redraw::Tick {
                        tab_runs: shell.tab_runs(),
                        // The live meeting's running time, in the pane and the title bar.
                        meeting_clock: second && shell.live.live().is_some(),
                        ages: status::redraw_due(sessions, last, now),
                        // "in 5m", "2h ago": panels and panes of any kind draw them.
                        minute: now / 60_000 != last / 60_000,
                        board: board_due,
                        // A scan's running time.
                        scan: second && shell.scan_on_screen(),
                        starting_pane: shell.starting_pane.is_some(),
                        transcribing,
                        jira: jira_busy,
                        files: files_busy,
                        db: db_busy,
                        e2e: e2e_busy,
                        prs: shell.pr_loading_on_screen(),
                        pending: !shell.run_pending.is_empty() || !shell.run_now_pending.is_empty(),
                    };
                    match redraw::tick_redraw(&tick, window.is_visible()) {
                        redraw::TickRedraw::Shell => cx.notify(),
                        redraw => {
                            if redraw == redraw::TickRedraw::Chrome {
                                shell.chrome_tick.update(cx, |_, cx| cx.notify());
                            }
                            // A pane's own spinner, elapsed or dots: that pane only (ADR 0118).
                            let mut moving = shell.tsp_animating();
                            moving.extend(shell.chat_animating());
                            for session in moving {
                                shell.notify_session_panes(session, cx);
                            }
                            if tick.meeting_clock {
                                shell.notify_meeting_panes_where(cx, |_| true);
                            }
                        }
                    }
                })
                .await;
                last = now;
                if ticked.is_none() {
                    return;
                }
            }
        })
        .detach();
        // Phone access and the in-app update belong to this computer's window.
        if local {
            // The title bar's phone icon follows `daemon.status.web`: read every `PHONE_POLL_IDLE`,
            // and on every tick while the Phone access dialog is open (ADR 0053).
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(theme::PHONE_TICK).await;
                    let ticked = Shell::with_primary(&this, cx, |shell, window, cx| {
                        if shell.phone.due(Instant::now(), shell.phone_open) {
                            shell.poll_phone(window, cx);
                        }
                    })
                    .await;
                    if ticked.is_none() {
                        return;
                    }
                }
            })
            .detach();
            // In-app update (SPEC §20K): ask GitHub now and every `CHECK_EVERY`; clear what a
            // previous macOS update left beside the app.
            cx.background_executor()
                .spawn(async {
                    mkrew_ui::update::clean_leftovers(&mkrew_ui::update::current_install());
                })
                .detach();
            cx.spawn(async move |this, cx| {
                loop {
                    let checked = Shell::with_primary(&this, cx, |shell, window, cx| {
                        shell.check_updates(false, window, cx)
                    })
                    .await;
                    if checked.is_none() {
                        return;
                    }
                    cx.background_executor()
                        .timer(mkrew_ui::update::CHECK_EVERY)
                        .await;
                }
            })
            .detach();
        }
        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);
        let rename_focus = cx.focus_handle();
        let follow_up_focus = cx.focus_handle();
        let (painted, painted_rx) = async_channel::bounded(1);
        // What the user saw before this start (A2): a corrupt or missing file is empty. A
        // machine window has its own file: it knows none of this computer's sessions.
        let viewed = Viewed::load(
            paths
                .data_dir
                .join(inbox::viewed_file((!local).then_some(id.as_str()))),
        );
        let windows_path = paths
            .data_dir
            .join(detached::windows_file((!local).then_some(id.as_str())));
        let replies_path = paths
            .data_dir
            .join(reply::file_name((!local).then_some(id.as_str())));
        let mut prs = mkrew_ui::pr_view::data::PrData::default();
        let replies_file = reply::Unsent::open(replies_path, &mut prs);
        let legacy_main_path = paths
            .data_dir
            .join(detached::main_file((!local).then_some(id.as_str())));
        // Mode 2 (ADR 0115): the saved Space windows open after the first listing, the first
        // window showing the workspace of the one used last.
        let layout = detached::load_layout(&windows_path, &legacy_main_path);
        let float_saved = layout.meeting_float;
        let saved_spaces: Vec<detached::SavedSpace> = if ui.window_mode == WindowMode::PerWorkspace
        {
            (layout.spaces.into_iter())
                .filter(|saved| !saved.workspace.is_nil())
                .collect()
        } else {
            Vec::new()
        };
        let first_workspace = saved_spaces.last().map(|saved| saved.workspace);
        // This computer's window is the launcher of the machine windows (spec §4.5); the list
        // is read here, once, and again before each change made on the Machines page.
        let machines = if local {
            Machines::load(&config_dir)
        } else {
            Ok(Machines::default())
        };
        let launcher = local
            .then(|| {
                std::env::current_exe()
                    .inspect_err(|error| tracing::warn!("cannot start machine windows: {error}"))
                    .ok()
            })
            .flatten()
            .map(Launcher::new);
        let mut shell = Self {
            status: match &target {
                Target::Missing { text, .. } => Status::NoMachine(text.clone()),
                _ => Status::Connecting,
            },
            connection: None,
            update: None,
            updating: false,
            leaving: false,
            sidebar: Sidebar::default(),
            refreshing: false,
            refresh_again: false,
            tabs: HashMap::new(),
            loading_tabs: HashSet::new(),
            early_tab_events: Vec::new(),
            reveal: None,
            running_warned: HashSet::new(),
            starting_pane: None,
            handed_off: Cell::new(None),
            router: Router::default(),
            panes: HashMap::new(),
            attach_errors: HashMap::new(),
            painted,
            painted_rx,
            paths,
            target,
            machine_state: None,
            machines,
            launcher,
            machine_states: HashMap::new(),
            machine_dialog: None,
            machine_reopen: Vec::new(),
            connect_gen: 0,
            reconnect_attempts: 0,
            was_connected: false,
            reconnect_in: None,
            kept_workspace: None,
            kept_tabs: HashMap::new(),
            focus_handle,
            renaming: None,
            rename_focus,
            keymap,
            keymap_error: keymap::notice(keymap_errors),
            keymap_errors: keymap_errors.to_vec(),
            keymap_file,
            settings_modified: None,
            // The folder as the startup load saw it: the poll reloads only on a change.
            themes_stamp: ThemesStamp::read(&themes_dir),
            themes_dir,
            settings_error: None,
            settings_file,
            prompts_dir,
            config_dir,
            phone: Phone::default(),
            phone_open: false,
            ports_dialog: None,
            settings_dialog: None,
            settings_from_composer: false,
            settings_scroll: ScrollHandle::new(),
            prompts_scroll: ScrollHandle::new(),
            prompts_body_scroll: ScrollHandle::new(),
            workspace_menu: None,
            file_menu: None,
            tab_menu: None,
            group_menu: None,
            card_menu: None,
            menu_focus: cx.focus_handle(),
            menu_return: None,
            menu_selected: None,
            menu_swatch: 0,
            menu_pending: None,
            reorder: None,
            layout_menu: None,
            pane_menu: None,
            share_menu: None,
            run_setup: None,
            run_setup_scroll: ScrollHandle::new(),
            run_picker_scroll: ScrollHandle::new(),
            run_setup_drag: scrollbar::Drag::default(),
            run_menu: None,
            workspace_switcher: false,
            need_you_menu: false,
            new_menu: false,
            plus: Reveals::default(),
            plus_focus: cx.focus_handle(),
            empty_workspaces_open: false,
            folded_runs: HashSet::new(),
            side_list: SideList::default(),
            agent_wanted: None,
            reading_default,
            reading_width: HashMap::new(),
            chat_default,
            run_reveal: None,
            ports: Ports::default(),
            agent_icons: HashMap::new(),
            agent_profiles: Vec::new(),
            broadcast: None,
            broadcast_drafts: HashMap::new(),
            ask: None,
            ask_web: false,
            viewed,
            desktop,
            attention: Tracker::default(),
            close_to_tray,
            notify,
            machine_notices,
            turns: Turns::default(),
            usages: Usages::default(),
            plans: Plans::default(),
            plan_error: None,
            sidebar_layout: sidebar::Layout::from_mode(sidebar_mode),
            panel_side,
            run_button,
            window_mode,
            open_pref,
            open_ask: None,
            modal_host: None,
            split_picker: None,
            reads: HashMap::new(),
            chats: HashMap::new(),
            tsps: HashMap::new(),
            threads: HashMap::new(),
            inspector_width,
            inspector_dragging: false,
            sidebar_width,
            sidebar_dragging: false,
            pane_dragging: false,
            board: Board::default(),
            board_error: None,
            conflicts: Conflicts::default(),
            card_error: None,
            jira: HashMap::new(),
            jira_on,
            jira_mine,
            jira_layout,
            jira_keys_focus: cx.focus_handle(),
            jira_filter_focus: cx.focus_handle(),
            board_all,
            limits: mkrew_ui::limits::Limits::default(),
            selected_card: None,
            starting: HashSet::new(),
            run_with: None,
            fan_out: None,
            follow_up: None,
            follow_up_focus,
            follow_up_scroll: ScrollHandle::new(),
            composers: Composers::default(),
            relaunching: HashSet::new(),
            drop_hover: None,
            pane_drop: None,
            composer_focus: cx.focus_handle(),
            chat_focus: cx.focus_handle(),
            done_more_focus: cx.focus_handle().tab_stop(true),
            ime_marked: Rc::default(),
            typing_target: Rc::default(),
            voice: voice::State::default(),
            composer_scroll: ScrollHandle::new(),
            composer_reveal: Rc::default(),
            views: HashMap::new(),
            docs: HashMap::new(),
            comment_focus: cx.focus_handle(),
            documents: HashMap::new(),
            browsers: HashMap::new(),
            browser_fallback_told: false,
            browser_to_focus: None,
            page_events,
            dbs: HashMap::new(),
            db_flushes: Vec::new(),
            meeting_outbox: Default::default(),
            notes_closing: false,
            held_notes: Default::default(),
            held_pr: Default::default(),
            meetings: HashMap::new(),
            e2es: HashMap::new(),
            tools: HashMap::new(),
            e2e_harness: HashMap::new(),
            e2e_menu: None,
            security_menu: None,
            meeting_setup: None,
            keywords: None,
            keyword_counts: HashMap::new(),
            meeting_ending: None,
            meeting_key_refused: None,
            meeting_reveal: None,
            meeting_float: None,
            float_serial: 0,
            hide_from_sharing,
            meeting_menu: None,
            review: shell::review::ReviewUi::new(cx),
            live: Default::default(),
            db_connections: None,
            db_cell_menu: None,
            db_menu: None,
            schedule_menu: None,
            schedule_dialog: None,
            schedule_repeat_menu: false,
            schedule_dialog_scroll: ScrollHandle::new(),
            schedule_dialog_drag: scrollbar::Drag::default(),
            schedule_prompt_scroll: ScrollHandle::new(),
            db_picker: None,
            db_dialog: None,
            db_dialog_then: None,
            db_dialog_scroll: ScrollHandle::new(),
            db_dialog_drag: scrollbar::Drag::default(),
            doc_views: HashMap::new(),
            media: mkrew_ui::media::Cache::new(mkrew_ui::media::CACHE_BUDGET),
            media_panes: HashMap::new(),
            media_hover: None,
            media_hover_tick: 0,
            media_card: None,
            text_card: None,
            files: HashMap::new(),
            files_focus: cx.focus_handle(),
            docs_filter_focus: cx.focus_handle(),
            files_after_save: Vec::new(),
            md_mode,
            md_split,
            md_split_dragging: false,
            git: HashMap::new(),
            git_repos: HashMap::new(),
            git_repos_asked: Default::default(),
            watch_needs: watches::Needs::default(),
            git_focus: cx.focus_handle(),
            git_commit_focus: cx.focus_handle(),
            git_filter_focus: cx.focus_handle(),
            git_menu: None,
            git_repo_query: Input::default(),
            git_repo_query_focus: cx.focus_handle(),
            diff_views: HashMap::new(),
            diff_mode,
            diff_wrap,
            features,
            git_discard: None,
            git_base: None,
            plan_dialog: None,
            add_workspace: None,
            task_dialog: None,
            undo_dialog: None,
            worktree_dialog: None,
            compare: None,
            turns_dialog: None,
            turns_return: None,
            follow: Follow::default(),
            history: None,
            history_pane: None,
            doc_dialog: None,
            fix_dialog: None,
            diagram_dialog: None,
            floating: None,
            palette: None,
            palette_scroll: ScrollHandle::new(),
            palette_recent: Vec::new(),
            palette_return: None,
            theme_pick: None,
            gallery_preview: None,
            gallery_reveal: Default::default(),
            prompt_picker: None,
            prompt_picker_scroll: ScrollHandle::new(),
            slash_picker: None,
            slash_picker_scroll: ScrollHandle::new(),
            slash_cache: HashMap::new(),
            peek: None,
            peek_drafts: peek::Drafts::default(),
            peek_hover: peek::Hover::default(),
            peek_focus: cx.focus_handle(),
            filter_focus: cx.focus_handle(),
            peek_return: None,
            dialog_focus: cx.focus_handle(),
            prompt_scroll: ScrollHandle::new(),
            dialog_serial: 0,
            launched: Some(launched),
            first_frame_logged: false,
            pane_views: RefCell::default(),
            chrome_tick: cx.new(|_| shell::chrome_tick::ChromeTick),
            config_polling: false,
            toasts: Toasts::default(),
            detached: Detached::new(),
            spaces: HashMap::from([(first_space, SpaceKey(0))]),
            space_handles: HashMap::from([(SpaceKey(0), first_space)]),
            next_space: 1,
            windows: HashMap::new(),
            window_handles: HashMap::new(),
            hosts: HashMap::from([(
                first,
                shell::hosts::HostUi {
                    visible: true,
                    right_panel,
                    workspace: first_workspace,
                    ..Default::default()
                },
            )]),
            panel_default: right_panel,
            no_view: shell::hosts::HostView::default(),
            git_summaries: HashMap::new(),
            schedules: HashMap::new(),
            run_pending: Default::default(),
            run_now_pending: Default::default(),
            schedules_focus: cx.focus_handle(),
            security: HashMap::new(),
            security_status: None,
            security_focus: cx.focus_handle(),
            prs,
            replies_file,
            replies_dirty: false,
            replies_timer: false,
            pr_draft_edits: 0,
            pr_draft_edits_sent: 0,
            pr_focus: cx.focus_handle(),
            pr_page_focus: cx.focus_handle(),
            pr_reveal: None,
            workspace_used: HashMap::new(),
            pr_menu: None,
            pr_file_menu: None,
            pr_connect: None,
            pr_submit: None,
            pr_merge: None,
            pr_merging: Default::default(),
            pr_checking_out: Default::default(),
            scan_after_install: None,
            findings: HashMap::new(),
            pr_panes: HashMap::new(),
            pr_opening: Default::default(),
            pr_viewing: Default::default(),
            arrivals: Arrivals::default(),
            edits: Edits::default(),
            menu_host: first,
            palette_host: first,
            picker_host: first,
            activation: vec![first],
            drop_hint: None,
            tab_drag: false,
            windows_dirty: false,
            restore: None,
            restored_once: false,
            float_saved,
            windows_path,
            windows_save_failed: false,
            legacy_main_path,
            saved_spaces,
            // The serial of a new `Intent`: nothing was asked for yet.
            pending_jump: jump.map(|jump| (0, jump)),
            intent: Default::default(),
        };
        if let Status::NoMachine(text) = &shell.status {
            // The launcher would show "Connecting…" for ever without a line.
            let reason = MachineState::Unreachable(text.clone());
            shell.report_machine_state(reason);
        } else {
            // Not `connect`: the status starts as Connecting and that one refuses then.
            shell.start_connect(cx);
        }
        shell.start_machines();
        shell
    }

    /// The user's Connect / Retry / Reconnect (and startup): connects now and restarts the
    /// automatic retry backoff.
    pub(crate) fn connect(&mut self, cx: &mut Context<'_, Self>) {
        // One attempt at a time: a second one would install a second connection.
        if matches!(self.status, Status::Connecting) {
            return;
        }
        self.reconnect_attempts = 0;
        self.start_connect(cx);
    }

    /// A machine window's state changed: kept for the title bar chip and written to stdout, one
    /// line, for the window that started this one (spec §4.5). Only changes are written; nobody
    /// may be reading (a window started by hand), so write errors are ignored.
    fn report_machine_state(&mut self, state: MachineState) {
        if !self.target.is_machine() || self.machine_state.as_ref() == Some(&state) {
            return;
        }
        self.was_connected |= state == MachineState::Connected;
        let mut out = std::io::stdout().lock();
        let _ = writeln!(out, "{}", state.line());
        let _ = out.flush();
        self.machine_state = Some(state);
    }

    /// Waits [`mkrew_ui::connect::backoff`] after a failed or lost connect, then connects
    /// again. One timer per failure (no per-frame work); a newer attempt (`connect_gen`, e.g.
    /// the user's Reconnect) makes a pending timer a no-op, so attempts never overlap.
    fn schedule_reconnect(&mut self, cx: &mut Context<'_, Self>) {
        let delay = mkrew_ui::connect::backoff(self.reconnect_attempts);
        self.reconnect_attempts = self.reconnect_attempts.saturating_add(1);
        self.reconnect_in = Some(delay);
        let generation = self.connect_gen;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |shell, cx| {
                // An update stops the daemon on its way out: starting one now would start the
                // old version under the new app (ADR 0071).
                if shell.connect_gen == generation
                    && !shell.updating
                    && matches!(
                        shell.status,
                        Status::Failed(_) | Status::Unreachable { .. } | Status::Disconnected
                    )
                {
                    shell.start_connect(cx);
                }
            });
        })
        .detach();
    }

    /// Connects to the daemon (starting it if needed) or, in a machine window, to the machine's
    /// daemon over ssh, off the UI thread; then feeds its frames until the connection closes,
    /// then schedules an automatic retry (never after a version mismatch: nothing changes
    /// until the user updates).
    fn start_connect(&mut self, cx: &mut Context<'_, Self>) {
        if self.leaving {
            return;
        }
        let machine = match &self.target {
            Target::Local => None,
            Target::Machine(machine) => Some(machine.clone()),
            // Nothing to connect to.
            Target::Missing { .. } => return,
        };
        self.connect_gen += 1;
        // Every completion below acts only while no newer attempt has started.
        let generation = self.connect_gen;
        self.reconnect_in = None;
        self.status = Status::Connecting;
        // Before the first good connect the last "Not reachable" stays between the attempts.
        if let Some(state) =
            MachineState::when_connecting(self.reconnect_attempts, self.was_connected)
        {
            self.report_machine_state(state);
        }
        cx.notify();
        let paths = self.paths.clone();
        let painted_rx = self.painted_rx.clone();
        cx.spawn(async move |this, cx| {
            // Blocking (polls a starting daemon for up to 10 s, or waits for ssh): off the UI
            // thread.
            let connected = cx
                .background_executor()
                .spawn(async move {
                    match machine {
                        None => mkrew_ui::connect::connect(&paths)
                            .map_err(|error| Status::Failed(format!("{error:#}"))),
                        Some(machine) => {
                            mkrew_ui::connect::connect_machine(&machine).map_err(|error| {
                                match error {
                                    MachineError::Unreachable { reason, hint, .. } => {
                                        Status::Unreachable { reason, hint }
                                    }
                                    MachineError::Version(message) => Status::Version(message),
                                }
                            })
                        }
                    }
                })
                .await;
            let connection = match connected {
                Ok(connection) => Rc::new(connection),
                Err(status) => {
                    let _ = this.update(cx, |shell, cx| {
                        if shell.connect_gen != generation {
                            return;
                        }
                        match &status {
                            Status::Unreachable { reason, .. } => {
                                shell.report_machine_state(MachineState::Unreachable(
                                    reason.clone(),
                                ));
                            }
                            Status::Version(message) => {
                                shell.report_machine_state(MachineState::Version(message.clone()));
                            }
                            _ => {}
                        }
                        let retry = !matches!(status, Status::Version(_));
                        shell.status = status;
                        if retry {
                            shell.schedule_reconnect(cx);
                        }
                        cx.notify();
                    });
                    return;
                }
            };
            let incoming = connection.incoming();
            tracing::info!(
                daemon_version = %connection.hello().daemon_version,
                "connected to the daemon"
            );
            let loaded = Shell::with_primary(&this, cx, |shell, window, cx| {
                // A newer attempt started meanwhile: this connection is dropped, not installed.
                if shell.connect_gen != generation {
                    return false;
                }
                shell.reconnect_attempts = 0;
                shell.connection = Some(connection);
                shell.tsp_reconnected();
                shell.load_dialog_choices(window, cx);
                shell.report_machine_state(MachineState::Connected);
                shell.refresh(cx);
                if !shell.target.is_machine() {
                    shell.poll_phone(window, cx);
                }
                true
            }).await;
            if loaded != Some(true) {
                return;
            }
            // Drain at once when frames arrive (low key latency); after feeding output, wait
            // until that frame is painted and `OUTPUT_FRAME` has passed, so a flood is fed once
            // per frame and at most ~60 times a second whatever the display rate.
            while let Ok(first) = incoming.recv().await {
                // A paint from an earlier frame must not end the wait below.
                let _ = painted_rx.try_recv();
                let mut batch = vec![first];
                while batch.len() < DRAIN_BATCH
                    && let Ok(next) = incoming.try_recv()
                {
                    batch.push(next);
                }
                let started = Instant::now();
                let fed = Shell::with_primary(&this, cx, |shell, window, cx| {
                    (shell.connect_gen == generation).then(|| shell.dispatch(batch, window, cx))
                }).await;
                match fed {
                    Some(Some(true)) => {
                        let painted = async {
                            let _ = painted_rx.recv().await;
                        };
                        let timeout = cx.background_executor().timer(PAINT_TIMEOUT);
                        futures_lite::future::or(painted, timeout).await;
                        if let Some(rest) = OUTPUT_FRAME.checked_sub(started.elapsed()) {
                            cx.background_executor().timer(rest).await;
                        }
                    }
                    Some(Some(false)) => {}
                    Some(None) | None => return,
                }
            }
            let _ = Shell::with_primary(&this, cx, |shell, window, cx| {
                if shell.connect_gen != generation {
                    return;
                }
                shell.status = Status::Disconnected;
                shell.report_machine_state(MachineState::Reconnecting);
                shell.connection = None;
                // Kept with its draft: `save_task` / `delete_task` do nothing without a
                // connection, and an in-flight save is not waited for.
                if let Some(dialog) = shell.task_dialog.as_mut() {
                    dialog.busy = false;
                }
                shell.abandon_rewrites();
                shell.keep_typed_dialogs();
                shell.run_pending.disconnected();
                shell.run_now_pending.clear();
                // Kept with its typed text (it cannot send without a connection); a clone in
                // flight will never report back, so it stops waiting.
                if let Some(dialog) = shell.add_workspace.as_mut()
                    && dialog.cloning.take().is_some()
                {
                    dialog.error = Some(
                        "The connection closed while cloning; check the workspace list once it is back."
                            .into(),
                    );
                }
                match shell.workspace_in(window) {
                    // The last screen stays, input off, until the new connection's lists
                    // arrive (`refresh`); only what acts on the daemon closes now.
                    Some(shown) => {
                        shell.kept_workspace = Some(shown);
                        shell.close_popups(window, cx);
                    }
                    None => shell.reset_connection_state(window, cx),
                }
                shell.schedule_reconnect(cx);
                cx.notify();
            }).await;
        })
        .detach();
    }

    /// The window keeps its last screen while a lost connection is down (spec §6.3): a banner
    /// shows, panes, sidebar and title bar ignore the keyboard and the mouse.
    pub(crate) fn reconnecting(&self) -> bool {
        self.kept_workspace.is_some()
    }

    /// Whether the window shows its panes: connected, or keeping the last screen.
    pub(crate) fn shows_workspaces(&self) -> bool {
        self.connection.is_some() || self.reconnecting()
    }

    /// The connection for a dialog's send / save. Without one (the daemon is away) the pressed
    /// button shows why as a toast and the dialog stays as it is.
    pub(crate) fn connected_or_toast(
        &mut self,
        cx: &mut Context<'_, Self>,
    ) -> Option<Rc<Connection>> {
        if self.connection.is_none() {
            let what = self.machine_name().unwrap_or("the daemon");
            self.toast_error(format!("Not connected to {what}. Reconnecting…"), cx);
        }
        self.connection.clone()
    }

    /// What the last connect attempt said (shown under the banner): the reason and hint, the
    /// error, or the version message.
    pub(crate) fn attempt_detail(&self) -> Option<String> {
        match &self.status {
            Status::Unreachable { reason, hint } => Some(
                std::iter::once(reason.as_str())
                    .chain(hint.as_deref())
                    .collect::<Vec<_>>()
                    .join(" "),
            ),
            Status::Failed(error) => Some(error.clone()),
            Status::Version(message) => {
                Some(format!("{message} Update Mkrew on the older computer."))
            }
            _ => None,
        }
    }

    /// Closes what is open over the window and acts on the daemon: menus, palette,
    /// the peek and the prompt picker; the keyboard goes back to the window.
    fn close_popups(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.close_menus();
        self.restore_theme_pick(window, cx);
        self.palette = None;
        self.palette_host = self.primary_host();
        self.picker_host = self.primary_host();
        self.prompt_picker = None;
        self.slash_picker = None;
        self.palette_return = None;
        self.put_peek_away();
        self.peek_return = None;
        self.open_ask = None;
        self.split_picker = None;
        // An open confirmation keeps the keyboard; it hands focus back when answered.
        // A kept dialog (typed text survives) keeps it too.
        // So do the meeting notes being typed, and a reply or draft of a pull request: they are
        // kept until the daemon is back.
        if !window.has_active_prompt()
            && self.task_dialog.is_none()
            && self.add_workspace.is_none()
            && self.keywords.is_none()
            && self.pr_connect.is_none()
            && self.pr_submit.is_none()
            && self.pr_merge.is_none()
            && self.run_setup.is_none()
            && self.db_dialog.is_none()
            && self.schedule_dialog.is_none()
            && self.broadcast.is_none()
            && self.ask.is_none()
            && self.git_base.is_none()
            && self.plan_dialog.is_none()
            && !self.typing_meeting_notes(window)
            && self.focused_pr_field(window).is_none()
        {
            window.focus(&self.focus_handle, cx);
        }
    }

    /// The typed dialogs stay over a lost connection (spec 4.1): nothing of theirs is in flight
    /// any more, and `dialog_serial` moves on so a late reply is not taken for theirs.
    fn keep_typed_dialogs(&mut self) {
        let mut kept = false;
        if let Some(dialog) = self.run_setup.as_mut() {
            dialog.disconnected();
            kept = true;
        }
        if let Some(dialog) = self.db_dialog.as_mut() {
            dialog.disconnected();
            kept = true;
        }
        if let Some(dialog) = self.schedule_dialog.as_mut() {
            dialog.disconnected();
            kept = true;
        }
        if let Some(dialog) = self.broadcast.as_mut() {
            dialog.disconnected();
            kept = true;
        }
        if let Some(dialog) = self.ask.as_mut() {
            dialog.disconnected();
            kept = true;
        }
        if let Some(dialog) = self.git_base.as_mut() {
            dialog.disconnected();
            kept = true;
        }
        if let Some(dialog) = self.plan_dialog.as_mut() {
            dialog.disconnected();
            kept = true;
        }
        if kept {
            self.dialog_serial += 1;
        }
    }

    /// The new connection's agents (and repositories) for a dialog kept over the lost one.
    fn load_dialog_choices(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.ask.is_some() {
            self.load_ask_agents(window, cx);
        }
        if let Some(project_id) = self.schedule_dialog.as_ref().map(|d| d.project_id) {
            self.load_schedule_choices(project_id, window, cx);
        }
    }

    /// Clears everything bound to the lost connection: the new connection's lists are about to
    /// replace it (or, with nothing shown, at once).
    fn reset_connection_state(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        // Asked before the tabs go: without them no pane has the focus.
        let focused = self.focused_meeting(window);
        self.hold_meeting_notes(window, cx);
        self.hold_pr_fields(window, cx);
        let held = self.held_notes.borrow().pane(self.host_of(window));
        // Notes that were left for another field do not get the keyboard back with the pane.
        if held != focused
            && let Some(ui) = focused.and_then(|id| self.meetings.get_mut(&id))
            && ui.field == mkrew_ui::meeting_view::Focus::Notes
        {
            ui.field = mkrew_ui::meeting_view::Focus::None;
        }
        self.drop_floating_if(|_| true, window, cx);
        mkrew_ui::tabs::keep_active(&mut self.kept_tabs, &self.tabs);
        self.tabs.clear();
        self.loading_tabs.clear();
        self.early_tab_events.clear();
        self.reveal = None;
        self.pr_reveal = None;
        self.agent_wanted = None;
        self.running_warned.clear();
        self.router.clear();
        self.panes.clear();
        self.attach_errors.clear();
        self.renaming = None;
        self.restart_db_panes();
        self.restart_e2es();
        self.reset_keywords();
        self.restart_meetings();
        self.review.reset();
        self.meeting_reveal = None;
        self.meeting_ending = None;
        self.db_picker = None;
        self.run_reveal = None;
        self.ports = Ports::default();
        self.plans = Plans::default();
        self.plan_error = None;
        self.undo_dialog = None;
        self.worktree_dialog = None;
        self.compare = None;
        self.turns_dialog = None;
        self.turns_return = None;
        self.git_discard = None;
        self.phone_open = false;
        self.ports_dialog = None;
        self.phone = Phone::default();
        self.history = None;
        self.history_pane = None;
        self.doc_dialog = None;
        self.fix_dialog = None;
        self.diagram_dialog = None;
        self.slash_cache.clear();
        // Typed drafts outlive the connection too (spec §8): a card's follow-up, a Docs comment
        // and a commit message stay; everything else of those views is read again.
        self.follow_up = self.follow_up.take().and_then(FollowUp::into_draft);
        self.docs = std::mem::take(&mut self.docs)
            .into_iter()
            .filter_map(|(id, docs)| Some((id, docs.into_draft()?)))
            .collect();
        // Unsaved file text outlives the connection: Save writes it with the old hash (§8).
        self.documents = std::mem::take(&mut self.documents)
            .into_iter()
            .filter_map(|(id, docs)| Some((id, docs.into_unsaved()?)))
            .collect();
        self.doc_views.clear();
        // Files may have changed while away, and a read cut by the loss is no verdict.
        self.media.mark_all_stale();
        // The tree is read again.
        self.files.clear();
        self.git = std::mem::take(&mut self.git)
            .into_iter()
            .filter_map(|(id, view)| Some((id, view.into_commit_draft()?)))
            .collect();
        self.git_summaries.clear();
        (self.schedules.values_mut()).for_each(SchedulesView::forget);
        self.security.clear();
        self.security_status = None;
        self.prs.reset();
        for ui in self.pr_panes.values_mut() {
            ui.model.reset();
        }
        self.pr_opening.clear();
        // Its review is asked again once the new connection's lists are there.
        if let Some(dialog) = self.pr_submit.as_mut() {
            dialog.reconnected();
        }
        // A merge that is on its way says in its pane that the connection was cut.
        self.pr_merge = None;
        // The new connection has not been told.
        self.pr_viewing = Default::default();
        self.sidebar.set_reviews(HashMap::new());
        self.scan_after_install = None;
        self.edits.clear();
        self.arrivals.clear();
        self.limits.clear();
        self.close_popups(window, cx);
    }

    /// Re-reads workspaces and sessions. The first time, shows the workspace of the most
    /// recently started live session.
    pub(crate) fn refresh(&mut self, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        if self.refreshing {
            self.refresh_again = true;
            return;
        }
        self.refreshing = true;
        self.sidebar.begin_load();
        self.board.begin_load();
        let projects = connection.call::<Vec<Project>>(Request::ProjectList);
        let sessions =
            connection.call::<Vec<Session>>(Request::SessionList(SessionListParams::default()));
        let tasks = connection.call::<Vec<Task>>(Request::TaskList(TaskListParams::default()));
        let profiles = connection.call::<AgentProfilesResult>(Request::AgentProfiles);
        // The answer runs in the primary Space window: the asking window may close meanwhile,
        // and `refreshing` must still clear.
        cx.spawn(async move |this, cx| {
            let listed = match (projects.await, sessions.await) {
                (Ok(projects), Ok(sessions)) => Ok((projects, sessions)),
                (Err(error), _) | (_, Err(error)) => Err(error),
            };
            let tasks = tasks.await;
            let profiles = profiles.await;
            let _ = Shell::with_primary(&this, cx, |shell, window, cx| {
                shell.refreshing = false;
                match profiles {
                    Ok(listed) => {
                        shell.agent_icons = listed
                            .profiles
                            .iter()
                            .filter_map(|p| Some((p.id.clone(), p.icon.clone()?)))
                            .collect();
                        shell.agent_profiles = listed.profiles;
                    }
                    // Badges fall back to letters; the listing below is unaffected.
                    Err(error) => tracing::warn!("agent.profiles failed: {error:#}"),
                }
                match tasks {
                    Ok(tasks) => {
                        shell.board.load(tasks);
                        shell.reapply_edits();
                        shell.drop_gone_targets(window, cx);
                        shell.board_error = None;
                    }
                    Err(error) => {
                        tracing::warn!("task.list failed: {error:#}");
                        shell.board.cancel_load();
                        shell.board_error = Some(format!("{error:#}"));
                    }
                }
                // The first answer of a new connection after a lost one: the kept screen made
                // way for what the daemon says now, showing the workspace that was shown.
                let kept = if shell.connection.is_some() {
                    shell.kept_workspace.take()
                } else {
                    None
                };
                if kept.is_some() {
                    shell.reset_connection_state(window, cx);
                }
                match listed {
                    Ok((projects, sessions)) => {
                        shell.sidebar.load(projects, sessions);
                        shell.reapply_edits();
                        let listed: HashSet<Ulid> = (shell.sidebar.projects().iter())
                            .map(|project| project.id)
                            .collect();
                        let known = |id: &Ulid| listed.contains(id);
                        // A removed workspace (a reconnect, or a list while connected) takes
                        // its preview, its decoded images and its views with it.
                        shell.drop_floating_if(|f| !known(&f.project_id), window, cx);
                        let freed = shell.media.retain(|(id, _)| known(id));
                        shell.free_images(freed, window, cx);
                        let gone: Vec<_> = (shell.media_panes.keys())
                            .filter(|slot| !known(&slot.project_id))
                            .cloned()
                            .collect();
                        for slot in gone {
                            shell.drop_media_pane(&slot, window, cx);
                        }
                        // After a reconnect, kept drafts and unsaved files of a workspace the
                        // daemon no longer lists cannot be saved anywhere.
                        if kept.is_some() {
                            let had_dialog = shell.modal_open();
                            shell.files.retain(|id, _| known(id));
                            let dropped: Vec<Ulid> = (shell.dbs.iter())
                                .filter(|(_, ui)| !known(&ui.project))
                                .map(|(id, _)| *id)
                                .collect();
                            for id in dropped {
                                shell.dbs.remove(&id);
                                shell.send_db_close(id, false, cx);
                            }
                            shell.documents.retain(|id, _| known(id));
                            shell.doc_views.retain(|(id, _), _| known(id));
                            shell.docs.retain(|id, _| known(id));
                            shell.git.retain(|id, _| known(id));
                            // The last words typed there go out before the panes do.
                            shell.resend_meeting_notes(cx);
                            shell.meetings.retain(|_, ui| known(&ui.project));
                            shell.e2es.retain(|_, ui| known(&ui.project));
                            shell.tools.retain(|_, ui| known(&ui.project));
                            shell.schedules.retain(|id, _| known(id));
                            shell.security.retain(|id, _| known(id));
                            shell.prs.retain_views(known);
                            shell.findings.retain(|id, _| known(id));
                            shell.pr_panes.retain(|_, ui| known(&ui.project));
                            close_gone(&mut shell.run_setup, |d| d.project_id, known);
                            close_gone(&mut shell.db_dialog, |d| d.project_id, known);
                            close_gone(&mut shell.schedule_dialog, |d| d.project_id, known);
                            close_gone(&mut shell.broadcast, |d| d.project_id, known);
                            close_gone(&mut shell.git_base, |d| d.project_id, known);
                            let plan_gone = (shell.plan_dialog.as_ref()).is_some_and(|d| {
                                (shell.project_of(d.session_id)).is_none_or(|id| !known(&id))
                            });
                            if plan_gone {
                                shell.plan_dialog = None;
                            }
                            if shell.db_dialog.is_none() {
                                shell.db_dialog_then = None;
                            }
                            // A composition in a dialog that went must not erase text of the
                            // next one: they share `dialog_focus`.
                            if had_dialog && !shell.modal_open() {
                                shell.ime_marked.forget();
                            }
                        }
                        if let Some(dialog) = shell.broadcast.as_mut() {
                            dialog.follow(shell.sidebar.sessions());
                        }
                        shell.sync_attention(cx);
                        shell.refresh_db_connections(window, cx);
                        shell.reload_prs(window, cx);
                        shell.send_pr_drafts(window, cx);
                        shell.ask_pr_submit_review(true, window, cx);
                        shell.refresh_meeting_status(window, cx);
                        shell.resend_meeting_notes(cx);
                        shell.load_usage(window, cx);
                        shell.load_ports(window, cx);
                        shell.load_plans(window, cx);
                        shell.load_limits(window, cx);
                        shell.status = Status::Connected;
                        // The first listing, or a new connection's: each window shows its
                        // workspace as if it just switched to it (tabs, Git, Files load).
                        let fresh = kept.is_some() || !shell.restored_once;
                        let kept =
                            mkrew_ui::connect::reconnect_workspace(kept, shell.sidebar.projects());
                        // Each Space window keeps its workspace while it is listed, else
                        // shows the kept one, the default one, or the empty state. Mode 2
                        // closes a window whose workspace went, but the last one.
                        let here = shell.host_of(window);
                        let closed = shell.prune_spaces(cx);
                        for (key, current) in shell.spaces_shown() {
                            if closed.contains(&key) {
                                continue;
                            }
                            let host = HostId::Space(key);
                            let listed =
                                |id: &Ulid| shell.sidebar.projects().iter().any(|p| p.id == *id);
                            let shown = (current.filter(listed))
                                .or(kept)
                                .or_else(|| shell.initial_workspace());
                            let show =
                                move |shell: &mut Shell,
                                      window: &mut Window,
                                      cx: &mut Context<'_, Shell>| {
                                    if fresh {
                                        shell.hosts.entry(host).or_default().workspace = None;
                                    }
                                    shell.keep_schedules_focus(window, cx, |shell, window, cx| {
                                        shell.show_in_space(host, shown, window, cx);
                                    });
                                };
                            if host == here {
                                show(shell, window, cx);
                            } else {
                                shell.in_window(host, cx, show);
                            }
                        }
                        // After the default workspace, so the pane a toast asked for wins.
                        if let Some((serial, jump)) = shell.pending_jump.take()
                            && shell.intent.due(serial, true) == mkrew_ui::launch::Due::Now
                        {
                            // `jump` checks the workspace itself, and says so when it is gone.
                            shell.jump(jump, window, cx);
                        }
                        // The saved windows open once, after the first listing.
                        if !shell.restored_once {
                            shell.restored_once = true;
                            shell.start_restore(window, cx);
                        }
                        // Tabs come back with `tab.list`: a detached window's workspace (or a
                        // restore still waiting) loads again after a reconnect.
                        shell.reload_detached_tabs(cx);
                    }
                    Err(error) => {
                        tracing::warn!("listing workspaces failed: {error:#}");
                        shell.sidebar.cancel_load();
                        shell.list_failed(format!("{error:#}"));
                    }
                }
                // Tasks or sessions may have moved on while the lists were read.
                shell
                    .conflicts
                    .prune(&shell.board, shell.sidebar.sessions());
                if shell.peek.is_some() {
                    shell.update_peek(false, window, cx);
                }
                shell.drop_gone_peek_drafts();
                cx.notify();
                if std::mem::take(&mut shell.refresh_again) {
                    shell.refresh(cx);
                }
            })
            .await;
        })
        .detach();
    }

    /// Looks on the background executor whether `settings.toml` or the themes folder changed,
    /// and applies what did. One read at a time: a slow disk delays the next one.
    // ponytail: mtime poll on the 500 ms tick; a file watcher (`notify`) if it ever shows in a
    // profile (a themes folder costs one stat per `*.toml` file each tick).
    fn poll_config_files(&mut self, cx: &mut Context<'_, Self>) {
        if std::mem::replace(&mut self.config_polling, true) {
            return;
        }
        let (settings, themes) = (self.settings_file.clone(), self.themes_dir.clone());
        let known = self.settings_modified;
        let read = cx.background_executor().spawn(async move {
            let modified = std::fs::metadata(&settings).and_then(|m| m.modified()).ok();
            (modified, ThemesStamp::read(&themes))
        });
        cx.spawn(async move |this, cx| {
            let (modified, themes) = read.await;
            let applied = Shell::with_primary(&this, cx, |shell, window, cx| {
                shell.config_polling = false;
                // A write of this window recorded itself while the read ran: it is newer.
                if modified != shell.settings_modified && known == shell.settings_modified {
                    shell.settings_modified = modified;
                    shell.apply_settings_file(window, cx);
                }
                if themes != shell.themes_stamp {
                    shell.themes_stamp = themes;
                    shell.apply_themes_dir(window, cx);
                }
            })
            .await;
            // No window to apply it in now: the next tick reads again.
            if applied.is_none() {
                let _ = this.update(cx, |shell, _| shell.config_polling = false);
            }
        })
        .detach();
    }

    /// Re-reads `settings.toml` and applies what the UI reads from it: fonts, theme, diff
    /// layout and wrap, tray, taskbar flash, Jira, reading width, Option as Meta, features
    /// (§20.0). A file that does not parse keeps the last good settings; the palette lists why.
    pub(crate) fn apply_settings_file(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let installed = cx.text_system().all_font_names();
        let last = cx.global::<theme::Fonts>().clone();
        let mode = cx.theme().mode;
        let names = cx.global::<theme::ThemeNames>().clone();
        match theme::reload(&self.settings_file, &installed, &last, mode, &names) {
            Ok(changed) => {
                self.settings_error = None;
                if let Some((fonts, mode, names)) = changed {
                    cx.set_global(fonts);
                    cx.set_global(names);
                    theme::refresh(mode, window, cx);
                    cx.refresh_windows();
                }
                // `theme::reload` only returns fonts, theme mode and names; a hand edit of
                // `diff_mode` / `diff_wrap` / `[features]` applies too (the file
                // just parsed, so this second read only happens when it changed).
                if let Ok(settings) = mkrew_core::settings::load(&self.settings_file) {
                    self.close_to_tray = attention::close_to_tray_for(
                        settings.ui.close_to_tray,
                        !self.target.is_machine(),
                    );
                    // Every pane reads it on its next key press: no restart.
                    cx.set_global(mkrew_ui::terminal::input::KeyEnv::current(
                        settings.terminal.option_as_meta,
                    ));
                    self.notify = settings.notify;
                    self.apply_hide_from_sharing(settings.meeting.hide_from_sharing, cx);
                    if !self.notify.flash_taskbar {
                        self.desktop.flash(false);
                    }
                    self.apply_diff_mode(settings.ui.diff_mode);
                    self.diff_wrap = settings.ui.diff_wrap;
                    self.jira_on = !settings.jira.site.trim().is_empty();
                    self.jira_layout = settings.jira.layout;
                    // A hand edit of `[jira] mine` searches the shown list again.
                    if self.apply_jira_mine(settings.jira.mine)
                        && self.jira_side_shown(self.space_host(window))
                        && let Some(project_id) = self.workspace_in(window)
                    {
                        self.load_jira(project_id, window, cx);
                    }
                    self.reading_default = settings.ui.reading_width;
                    self.chat_default = settings.ui.chat_default;
                    self.board_all = settings.ui.board_all_workspaces;
                    self.panel_side = settings.ui.panel_side;
                    self.run_button = settings.ui.run_button;
                    self.open_pref = settings.ui.open_workspace;
                    // A hand edit of `window_mode` (ADR 0115): to `per_workspace` the open
                    // windows become the windows of their workspaces (no picker); to `single`
                    // they combine into the one used last.
                    if settings.ui.window_mode != self.window_mode {
                        match settings.ui.window_mode {
                            WindowMode::PerWorkspace => {
                                self.window_mode = WindowMode::PerWorkspace;
                                self.windows_dirty = true;
                                cx.notify();
                            }
                            WindowMode::Single => {
                                self.in_window(self.primary_host(), cx, |shell, window, cx| {
                                    shell.combine_windows(window, cx);
                                });
                            }
                        }
                    }
                    self.follow_md_mode(settings.ui.md_mode);
                    if !self.md_split_dragging {
                        self.md_split = files_view::md_split_share(settings.ui.md_split);
                    }
                    if self.features != settings.features {
                        // `view()` may now map Docs to Terminals.
                        self.features = settings.features;
                        self.sync_panes(window, cx);
                    }
                }
            }
            // The last good settings stay; the palette lists why (§20.0).
            Err(error) => self.settings_error = Some(error),
        }
        if let Some(dialog) = &mut self.settings_dialog {
            dialog.reload(
                mkrew_core::settings::load(&self.settings_file).map_err(|error| error.to_string()),
            );
        }
        cx.notify();
    }

    /// The badge before `agent`'s name (ADR 0025).
    pub(crate) fn agent_badge(&self, agent: &str) -> sidebar::Badge {
        sidebar::agent_badge(self.agent_icons.get(agent).map(String::as_str), agent)
    }

    /// Reads the token usage of each listed workspace not read yet (SPEC §20E.3); events keep
    /// it live afterwards.
    pub(crate) fn load_usage(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let projects = self.sidebar.projects().iter().map(|project| project.id);
        for project_id in self.usages.to_request(projects.collect::<Vec<_>>()) {
            let listed = connection
                .call::<Vec<SessionUsageEvent>>(Request::SessionUsage(ProjectRef { project_id }));
            cx.spawn_in(window, async move |this, cx| {
                let listed = listed.await;
                let _ = this.update(cx, |shell, cx| match listed {
                    Ok(listed) => {
                        if shell.usages.load(listed) {
                            cx.notify();
                        }
                    }
                    Err(error) => {
                        tracing::warn!("session.usage failed: {error:#}");
                        // Asked again on the next refresh.
                        shell.usages.request_failed(project_id);
                    }
                });
            })
            .detach();
        }
    }

    /// Reads the ports of each listed workspace not read yet (SPEC §10); events keep them live.
    pub(crate) fn load_ports(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let projects = self.sidebar.projects().iter().map(|project| project.id);
        for project_id in self.ports.to_request(projects.collect::<Vec<_>>()) {
            let listed = connection
                .call::<Vec<SessionPortsEvent>>(Request::SessionPorts(ProjectRef { project_id }));
            cx.spawn_in(window, async move |this, cx| {
                let listed = listed.await;
                let _ = this.update(cx, |shell, cx| match listed {
                    Ok(listed) => {
                        if shell.ports.load(listed) {
                            cx.notify();
                        }
                    }
                    Err(error) => {
                        tracing::warn!("session.ports failed: {error:#}");
                        // Asked again on the next refresh.
                        shell.ports.request_failed(project_id);
                    }
                });
            })
            .detach();
        }
    }

    /// Reads the plans of each listed workspace not read yet (ADR 0039); events keep them live.
    pub(crate) fn load_plans(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let projects = self.sidebar.projects().iter().map(|project| project.id);
        for project_id in self.plans.to_request(projects.collect::<Vec<_>>()) {
            let listed = connection
                .call::<Vec<SessionPlanEvent>>(Request::SessionPlan(ProjectRef { project_id }));
            cx.spawn_in(window, async move |this, cx| {
                let listed = listed.await;
                let _ = this.update(cx, |shell, cx| match listed {
                    Ok(listed) => {
                        if shell.plans.load(listed) {
                            cx.notify();
                        }
                    }
                    Err(error) => {
                        tracing::warn!("session.plan failed: {error:#}");
                        // Asked again on the next refresh.
                        shell.plans.request_failed(project_id);
                    }
                });
            })
            .detach();
        }
    }

    /// A list failed; ignored once disconnected (that status says more).
    pub(crate) fn list_failed(&mut self, error: String) {
        if self.connection.is_some() {
            self.status = Status::ListFailed(error);
        }
    }

    /// What every Space window draws now, for [`redraw::event_needs_redraw`]: `window`'s own
    /// first (with its focused pane), then the others of mode 2, so an event any of them shows
    /// redraws.
    pub(crate) fn shown(&self, window: &Window) -> Vec<redraw::Shown> {
        let here = self.space_host(window);
        let panes: Vec<Ulid> = (self.hosted_sessions().into_iter())
            .map(|(_, session)| session)
            .collect();
        let others = (self.spaces_shown())
            .map(|(key, _)| HostId::Space(key))
            .filter(|host| *host != here)
            .map(|host| (host, None));
        (std::iter::once((here, self.focused_session(window))).chain(others))
            .map(|(host, focused)| redraw::Shown {
                workspace: self.workspace_of(host),
                view: self.view(host),
                panes: panes.clone(),
                focused,
                panel: self.panel_shown(host).then(|| self.panel_tab(host)),
                panel_session: self.panel_session(host),
                sidebar: self.sidebar_layout.mode(),
                modal: self.modal_open(),
                all_board: self.all_board_shown(host),
                diff: self.diff_on_screen(host),
                review: self.leaf_on_screen(host, &PaneKey::Review),
            })
            .collect()
    }

    /// [`Self::shown`], built at most once per batch: an output-only batch (up to ~60/s) never
    /// asks, so it allocates nothing. A batch that switches workspace or view (a notification
    /// click) notifies on its own and the render after it reads every model, so a stale value
    /// can only cost one redraw, never a stale screen.
    fn batch_shown<'a>(
        &self,
        slot: &'a mut Option<Vec<redraw::Shown>>,
        window: &Window,
    ) -> &'a [redraw::Shown] {
        slot.get_or_insert_with(|| self.shown(window))
    }

    /// Whether `event` changes what some Space window draws.
    fn event_shown(
        &self,
        event: &Event,
        slot: &mut Option<Vec<redraw::Shown>>,
        window: &Window,
    ) -> bool {
        let sessions = self.sidebar.sessions();
        (self.batch_shown(slot, window).iter())
            .any(|shown| redraw::event_needs_redraw(event, shown, sessions))
    }

    /// Routes a batch of incoming frames; returns whether a pane got new content.
    pub(crate) fn dispatch(
        &mut self,
        batch: Vec<Incoming>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let mut fed: Vec<Entity<TerminalPane>> = Vec::new();
        let mut layout_changed = false;
        let mut peek_changed = false;
        // An event that writes a field edits may be pending on, or adds a row.
        let mut listed = false;
        let mut shown_now: Option<Vec<redraw::Shown>> = None;
        for incoming in batch {
            if let Incoming::Event(event) = &incoming {
                listed |= matches!(
                    event,
                    Event::SessionUpdated(_)
                        | Event::ProjectUpdated(_)
                        | Event::TabUpdated(_)
                        | Event::TaskUpdated(_)
                        | Event::TaskDeleted(_)
                        | Event::CommentUpdated(_)
                );
                // Every model keeps its data; the root only redraws what the window draws.
                // `|=` (not `||`): each model must see the event.
                let mut data_changed = false;
                if self.board.apply(event) {
                    self.drop_gone_targets(window, cx);
                    data_changed = true;
                }
                data_changed |= self.turns.apply(event);
                data_changed |= self.usages.apply(event);
                data_changed |= self.plans.apply(event);
                data_changed |= self.ports.apply(event);
                data_changed |= self.limits.apply(event);
                data_changed |= self.composers.apply(event);
                if data_changed && self.event_shown(event, &mut shown_now, window) {
                    cx.notify();
                }
                self.session_files_event(event, window, cx);
                if let Some(wait) = self.follow.apply(event) {
                    self.follow_wait(wait, window, cx);
                }
                if let Event::SessionState(state) = event {
                    peek_changed |= self
                        .peek
                        .as_ref()
                        .is_some_and(|peek| peek.session_id == state.session_id);
                }
                // Before the sidebar applies it: `viewed` and the flash read the previous state.
                if self.notify.flash_taskbar
                    && !self.any_window_active(cx)
                    && attention::entered_needs_input(event, self.sidebar.sessions())
                {
                    self.desktop.flash(true);
                    mkrew_ui::desktop::request_attention(window);
                }
                if let Some(notices) = self.machine_notices.as_mut() {
                    notices.on_event(
                        event,
                        &self.notify,
                        self.sidebar.sessions(),
                        self.sidebar.projects(),
                        Instant::now(),
                    );
                }
                self.viewed.apply(event, self.sidebar.sessions());
                // The session's TSP state before the sidebar applies the new one (fallback toast).
                let tsp_before = match event {
                    Event::SessionUpdated(updated) => (self.sidebar.sessions().iter())
                        .find(|s| s.id == updated.id)
                        .map(|s| s.tsp),
                    _ => None,
                };
                match self.sidebar.apply(event) {
                    Change::None => {}
                    Change::Redraw => {
                        cx.notify();
                        self.sync_attention(cx);
                    }
                    // A new session (e.g. spawned by `mk`): re-list.
                    Change::Refresh => self.refresh(cx),
                }
                // A command that is gone is no longer "Stopping…".
                if matches!(event, Event::SessionExited(_) | Event::SessionState(_)) {
                    self.run_pending.exited(self.sidebar.sessions());
                }
                // Mode 2: a removed workspace's window closes (`prune_spaces`, after a re-list).
                if self.window_mode == WindowMode::PerWorkspace
                    && let Event::ProjectUpdated(project) = event
                    && project.archived
                    && self.space_of(project.id).is_some()
                {
                    self.refresh(cx);
                }
                if let Event::SessionUpdated(updated) = event
                    && mkrew_ui::tsp::enters_fallback(tsp_before, updated.tsp)
                {
                    // Asks the daemon for the reason, then toasts it.
                    self.toast_fallback(updated.id, cx);
                }
                // After the board and sidebar, so a task leaving Running clears its warning.
                let detected = self.conflicts.apply(event);
                // `prune` runs on every event; only its notify is gated.
                let pruned = self.conflicts.prune(&self.board, self.sidebar.sessions());
                if (pruned || detected)
                    && (self.batch_shown(&mut shown_now, window).iter())
                        .any(redraw::conflicts_need_redraw)
                {
                    cx.notify();
                }
                for tabs in self.tabs.values_mut() {
                    layout_changed |= tabs.apply(event);
                }
                if let Event::TabUpdated(tab) = event
                    && self.loading_tabs.contains(&tab.project_id)
                {
                    self.early_tab_events.push(event.clone());
                }
                if let Event::TabUpdated(tab) = event
                    && self.run_reveal == Some(tab.id)
                {
                    self.reveal_run_tab(tab.project_id, window, cx);
                }
                if let Event::NotificationClicked(clicked) = event {
                    self.notification_clicked(clicked.session_id, clicked.project_id, window, cx);
                }
                // Placed by the daemon, so its tab came just before; the sidebar may not list
                // the session yet.
                if let Event::SessionForked(forked) = event {
                    self.open_session_of(forked.project_id, forked.session_id, window, cx);
                }
                if matches!(event, Event::DocChanged(_) | Event::CommentUpdated(_)) {
                    self.doc_event(event, window, cx);
                }
                if let Event::CommentUpdated(comment) = event {
                    for view in self.git.values_mut() {
                        view.comments.apply_event(view.project_id, comment);
                    }
                    if self.event_shown(event, &mut shown_now, window) {
                        cx.notify();
                    }
                }
                if matches!(event, Event::GitChanged(_)) {
                    self.files_event(event, window, cx);
                    self.git_event(event, window, cx);
                    if let Event::GitChanged(changed) = event
                        && changed.worktree_task_id.is_none()
                        && self.on_screen_workspaces().contains(&changed.project_id)
                    {
                        self.load_git_summary(changed.project_id, cx);
                    }
                }
                if event.is_e2e() || matches!(event, Event::GitChanged(_)) {
                    self.e2e_event(event, window, cx);
                }
                if event.is_meeting() {
                    self.meeting_event(event, window, cx);
                }
                if let Event::AgentReviewChanged(changed) = event {
                    self.review_event(changed, window, cx);
                    if self.event_shown(event, &mut shown_now, window) {
                        cx.notify();
                    }
                }
                if matches!(event, Event::SecurityChanged(_) | Event::GitChanged(_)) {
                    self.security_event(event, window, cx);
                }
                if event.is_forge() {
                    self.forge_event(event, window, cx);
                }
                if let Event::ScheduleChanged(changed) = event {
                    self.schedules_event(changed.project_id, window, cx);
                }
                if let Event::AiGenerated(done) = event {
                    let result = ai_result(done);
                    for view in self.git.values_mut() {
                        view.commit.generated(done.generation_id, result.clone());
                    }
                    if let Some(dialog) = self.ask.as_mut() {
                        dialog.answered(done.generation_id, result.clone());
                    }
                    self.prompt_enhanced(done.generation_id, result);
                    if self.event_shown(event, &mut shown_now, window) {
                        cx.notify();
                    }
                }
                if let Event::TspUpdate(update) = event {
                    self.tsp_update(update, cx);
                    // Only the session's panes draw its surface (ADR 0118); peek shows a notice
                    // for an omp session, never the surface.
                    if self.event_shown(event, &mut shown_now, window) {
                        self.notify_session_panes(update.session_id, cx);
                    }
                }
                if let Event::ProjectCloned(done) = event {
                    self.workspace_cloned(done, window, cx);
                }
            }
            let Some(delivery) = self.router.route(incoming) else {
                continue;
            };
            let session = delivery.session_id();
            let Some(pane) = self.panes.get(&session).cloned() else {
                continue;
            };
            pane.update(cx, |pane, _| match delivery {
                Delivery::Output { data, .. } => pane.feed(&data),
                Delivery::Snapshot { snapshot, .. } => pane.load_snapshot(&snapshot),
                Delivery::Exited { exit_code, .. } => pane.set_exited(exit_code),
            });
            // A pane in Chat mode, or showing a TSP surface, is not painted: it is no content to
            // wait a frame for.
            if !self.chat_session(session)
                && !self.tsp_covers(session)
                && !fed.iter().any(|p| p.entity_id() == pane.entity_id())
            {
                fed.push(pane);
            }
        }
        if listed {
            self.reapply_edits();
        }
        if layout_changed {
            self.keep_schedules_focus(window, cx, |shell, window, cx| {
                shell.sync_panes(window, cx);
            });
            cx.notify();
        }
        if self.peek.is_some() {
            self.update_peek(peek_changed, window, cx);
        }
        // After `update_peek`, which puts away the reply of a peek whose session just ended.
        self.drop_gone_peek_drafts();
        for pane in &fed {
            pane.update(cx, |_, cx| cx.notify());
        }
        !fed.is_empty()
    }

    /// The machine this window shows; `None` in this computer's window.
    pub(crate) fn machine_name(&self) -> Option<&str> {
        match &self.target {
            Target::Machine(Machine { name, .. }) | Target::Missing { name, .. } => Some(name),
            Target::Local => None,
        }
    }

    /// One short sentence, plus optional detail shown smaller below it.
    pub(crate) fn status_line(&self) -> (SharedString, Option<SharedString>) {
        let what = self.machine_name().unwrap_or("the daemon");
        match &self.status {
            Status::Connecting if self.reconnect_attempts > 0 => {
                (format!("Reconnecting to {what}…").into(), None)
            }
            Status::Connecting => (format!("Connecting to {what}…").into(), None),
            Status::Connected if self.sidebar.is_empty() => (
                "No workspaces yet.".into(),
                Some("Add a project folder or clone a repository to get started.".into()),
            ),
            Status::Connected => ("Opening the workspace…".into(), None),
            Status::Disconnected => (
                match self.machine_name() {
                    Some(name) => format!("The connection to {name} closed."),
                    None => "The daemon connection closed.".to_owned(),
                }
                .into(),
                self.retry_note().map(Into::into),
            ),
            Status::Unreachable { reason, hint } => (
                format!("Cannot reach {what}.").into(),
                Some(
                    std::iter::once(reason.clone())
                        .chain(hint.clone())
                        .chain(self.retry_note())
                        .collect::<Vec<_>>()
                        .join("\n")
                        .into(),
                ),
            ),
            Status::Version(message) => (
                format!("{what} runs another version of Mkrew.").into(),
                Some(format!("{message} Update Mkrew on the older computer.").into()),
            ),
            Status::NoMachine(text) => (text.clone().into(), None),
            Status::Failed(error) => (
                "Cannot reach the daemon.".into(),
                Some(
                    match self.retry_note() {
                        Some(note) => format!("{error}\n{note}"),
                        None => error.clone(),
                    }
                    .into(),
                ),
            ),
            Status::ListFailed(error) => (
                "Cannot load the workspace.".into(),
                Some(error.clone().into()),
            ),
        }
    }

    /// "Reconnecting automatically in 5 s…" while an automatic retry is pending (set once per
    /// attempt, so the text is static and nothing repaints while waiting).
    fn retry_note(&self) -> Option<String> {
        let wait = self.reconnect_in?;
        Some(format!(
            "Reconnecting automatically in {} s…",
            wait.as_secs()
        ))
    }

    /// The one action under the status line: Add workspace when there is none, Reconnect /
    /// Retry (**Try now** in a machine window) after a failure; `None` while connecting or
    /// opening.
    pub(crate) fn status_action(
        &self,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::AnyElement> {
        let machine = self.target.is_machine();
        let retry = |id: &'static str, label: &'static str| {
            let label = if machine { "Try now" } else { label };
            button(id, label, theme, true).on_click(cx.listener(
                |shell, _, _, cx| match shell.status {
                    Status::ListFailed(_) => shell.refresh(cx),
                    _ => shell.connect(cx),
                },
            ))
        };
        let action = match &self.status {
            Status::Connected if self.sidebar.is_empty() => {
                button("status-add-workspace", "Add workspace", theme, true)
                    .child(kbd(self.keymap.label(Command::AddWorkspace), theme, true))
                    .on_click(cx.listener(|shell, _, window, cx| shell.add_workspace(window, cx)))
            }
            Status::Disconnected => retry("status-reconnect", "Reconnect"),
            Status::Failed(_)
            | Status::Unreachable { .. }
            | Status::Version(_)
            | Status::ListFailed(_) => retry("status-retry", "Retry"),
            Status::Connecting | Status::Connected | Status::NoMachine(_) => return None,
        };
        Some(action.into_any_element())
    }
}
