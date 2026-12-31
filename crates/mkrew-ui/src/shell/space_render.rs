//! A Space window's content (ADR 0115): the title bar, the sidebar, the main area and what
//! opens over them, for the workspace that window shows. `SpaceWindow` draws it.

use crate::*;

impl Shell {
    pub(crate) fn render_space(
        &mut self,
        key: SpaceKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        self.ensure_diff_views();
        let host = HostId::Space(key);
        self.prepare_browsers(host, window, cx);
        let theme = cx.theme().clone();
        // A menu closed behind the keyboard's back (workspace switched, dialog opened, daemon
        // event) must not leave it on the hidden menu: give it back to the pane. A menu whose
        // owner went away (no rows) draws nothing: close it the same way.
        if self.menu_open() && self.open_menu_rows(window).is_none() {
            self.dismiss_menus(window, cx);
        }
        if !self.menu_open() && self.menu_focus.contains_focused(window, cx) {
            self.focus_pane(window, cx);
        }
        // Voice input types into the field whose typing canvas registers again during this
        // frame's paint (§20G); a field that is gone from the screen is no target. That field
        // paints the listening ring. A cached view's field stays the target while the view
        // reuses its paint; that view clears it when it renders again (`forget_typing_of`).
        let cached = (self.typing_target.owner.get()).is_some_and(|owner| {
            (self.pane_views.borrow().values()).any(|view| view.entity_id() == owner)
                || self.hosts.iter().any(|(&host, ui)| {
                    (ui.sidebar_view.as_ref()).is_some_and(|view| view.entity_id() == owner)
                        || (self.panel_shown(host)
                            && (ui.panel_view.as_ref())
                                .is_some_and(|view| view.entity_id() == owner))
                })
        });
        if !cached {
            self.typing_target.field.replace(None);
        }
        // Menus opened from the keyboard hang from what this frame lays out.
        cx.global::<MenuAnchors>()
            .clear(window.window_handle().window_id());
        self.typing_target.ring.set(self.voice_ring(&theme, cx));
        window.set_rem_size(px(cx.global::<theme::Fonts>().ui_size));
        self.sync_traffic_lights(host, window, cx.global::<theme::Fonts>().ui_size);
        // The shared dialogs draw in one Space window: the one used last when one opened
        // (mode 2 has several; ADR 0115).
        if !self.modal_open() {
            self.modal_host = None;
        } else if self.modal_host.is_none() {
            self.modal_host = Some(self.primary_host());
        }
        let dialogs = self.modal_host.is_none_or(|shown| shown == host);
        // A menu opened here is not drawn while another window shows a dialog: show the dialog.
        if self.menu_open() && self.menu_host == host && self.raise_modal(window, cx) {
            self.dismiss_menus(window, cx);
        }
        let dialog_shown = self.modal_window() == Some(host);
        let ui = self.hosts.entry(host).or_default();
        // The invisible scrim stays until the next dialog: nothing redraws to drop it.
        ui.scrim_leaving = !dialog_shown && (ui.scrim_leaving || ui.dialog_shown);
        ui.dialog_shown = dialog_shown;
        let scrim_leaving = ui.scrim_leaving;
        // A dialog control that vanished while focused (a button swapped for its disabled twin
        // while saving, the next step of a dialog) would leave the keyboard on nothing and Esc
        // would miss the dialog: the dialog itself takes the keyboard back.
        if self.modal_window() == Some(host)
            && !window.has_active_prompt()
            && !self.dialog_focus.contains_focused(window, cx)
            // The schedule dialog's dropdown holds the keyboard before this frame draws it.
            && !self.schedule_repeat_menu
        {
            window.focus(&self.dialog_focus, cx);
        }
        if let Some(launched) = self.launched {
            if !self.first_frame_logged {
                self.first_frame_logged = true;
                tracing::info!(ms = launched.elapsed().as_millis(), "first frame");
            }
            if matches!(self.status, Status::Connected) {
                self.launched = None;
                tracing::info!(ms = launched.elapsed().as_millis(), "first connected frame");
            }
        }
        // One clock reading per frame, so every spinner and time agrees.
        let now = status::now_ms();
        // Rendering is what marks the focused pane of the active window viewed (its done leaves
        // the Inbox): every state change and window activation re-renders. A change in what
        // needs the user also reaches the badge and the tray.
        let mut viewed_changed = false;
        if window.is_window_active()
            && let Some(id) = self.focused_session(window)
            && let Some(session) = self.sidebar.sessions().iter().find(|s| s.id == id)
        {
            viewed_changed = self.viewed.view(session);
        }
        if viewed_changed {
            self.sync_attention(cx);
        }
        self.sync_pr_viewing(window);
        // Mode 2 (ADR 0115): no sidebar; the workspace's name in the OS title, so its taskbar
        // button and Alt+Tab say which workspace it is. Every title names the computer.
        let per_workspace = self.window_mode == WindowMode::PerWorkspace;
        let shown = (self.workspace_of(host))
            .and_then(|id| self.sidebar.projects().iter().find(|p| p.id == id));
        let title = window_title(
            match shown {
                Some(project) if per_workspace => TitleOf::Workspace(&project.name),
                _ => TitleOf::App,
            },
            self.machine_name(),
        );
        if let Some(ui) = self.hosts.get_mut(&host)
            && ui.title != title
        {
            window.set_window_title(&title);
            ui.title = title;
        }
        // Its own cached view: a pane printing or the arc turning does not lay it out again
        // (`RightPanelView`).
        let panel = self.panel_shown(host).then(|| {
            let shell = cx.entity().downgrade();
            (self.hosts.entry(host).or_default().panel_view)
                .get_or_insert_with(|| {
                    cx.new(|cx| shell::right_panel_view::RightPanelView::new(shell, cx))
                })
                .clone()
                .cached(
                    gpui::StyleRefinement::default()
                        .flex_none()
                        .h_full()
                        .w(px(self.inspector_width)),
                )
                .into_any_element()
        });
        if panel.is_none() {
            cx.global::<MenuAnchors>()
                .clear_panel(window.window_handle().window_id());
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .relative()
            .bg(rgb(theme.bg))
            .font_family(theme.ui_font_family.clone())
            .line_height(gpui::relative(theme::UI_LINE_HEIGHT))
            .track_focus(&self.focus_handle)
            .when(self.view(self.space_host(window)) == View::Board, |el| {
                el.key_context(BOARD_CONTEXT)
            })
            .when(self.view(self.space_host(window)) == View::Docs, |el| {
                el.key_context(DOCS_CONTEXT)
            })
            .on_modifiers_changed(cx.listener(Self::drop_keys_changed))
            .on_action(cx.listener(Self::run))
            .on_action(cx.listener(Self::expand_diagram))
            .on_action(cx.listener(Self::open_preview_link))
            .on_action(cx.listener(Self::toggle_preview_task))
            .on_action(cx.listener(Self::copy_preview_code))
            .on_action(cx.listener(Self::open_chat_path))
            // A key press (collapse, hide, scroll to an end) ends the hover card.
            .capture_key_down(
                cx.listener(|shell, _: &KeyDownEvent, _, cx| shell.end_media_hover(cx)),
            )
            // `/` focuses the sidebar filter while nothing else has the keyboard (a terminal or
            // a field keeps its `/`).
            .on_key_down(cx.listener(|shell, event: &KeyDownEvent, window, cx| {
                if shell.focus_handle.is_focused(window)
                    && (shell.held_notes_key(event, window, cx)
                        || shell.held_pr_key(event, window, cx))
                {
                    return;
                }
                if shell.reconnecting() && !shell.modal_open() {
                    return;
                }
                shell.docs_key_down(event, window, cx);
                let filter_shown = shell.sidebar_drawn()
                    && !shell.sidebar_layout.compact()
                    && !shell.sidebar.is_empty();
                if event.keystroke.key == "/"
                    && !event.keystroke.modifiers.modified()
                    && filter_shown
                    && !shell.modal_open()
                    && shell.focus_handle.is_focused(window)
                {
                    cx.stop_propagation();
                    shell.sidebar.end_browse();
                    window.focus(&shell.filter_focus, cx);
                    cx.notify();
                }
            }))
            .children(
                (self.held_notes.borrow().pane(self.host_of(window)))
                    .map(|_| self.typing(&self.focus_handle, Self::held_notes_typed, cx)),
            )
            .children(self.held_pr_typing(window, cx))
            .child(tear_off_catcher(cx))
            .child(self.render_title_bar(host, now, &theme, window, cx))
            .children(self.render_reconnect_banner(&theme, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .relative()
                    // Hidden: not built at all (nothing to lay out or paint). Its own cached
                    // view: a pane printing does not lay it out again (`SidebarView`).
                    .children(self.sidebar_drawn().then(|| {
                        let style = gpui::StyleRefinement::default().flex_none().h_full();
                        let style = if self.sidebar_layout.compact() {
                            style.w(theme::rems_px(theme::COMPACT_SIDEBAR_WIDTH))
                        } else {
                            style.w(px(self.sidebar_width))
                        };
                        let shell = cx.entity().downgrade();
                        let chrome = &self.chrome_tick;
                        (self.hosts.entry(host).or_default().sidebar_view)
                            .get_or_insert_with(|| {
                                cx.new(|cx| {
                                    shell::sidebar_view::SidebarView::new(shell, chrome, cx)
                                })
                            })
                            .clone()
                            .cached(style)
                    }))
                    .child(self.render_main(now, panel, &theme, window, cx))
                    .children(self.render_media_card(host, &theme, cx))
                    .children(self.render_floating(host, &theme, window, cx))
                    // Over the sidebar, the main area and the preview, under the dialogs: no
                    // mouse input reaches them while the connection is down.
                    .children(self.reconnecting().then(inert_layer))
                    .children(scrim_leaving.then(|| {
                        let scrim = div().absolute().inset_0().bg(gpui::rgba(theme.scrim));
                        leave("scrim-leaving", scrim)
                    }))
                    .children(
                        self.task_dialog
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_task_dialog(dialog, window, &theme, cx)),
                    )
                    .children(
                        self.undo_dialog
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_undo_dialog(dialog, &theme, cx)),
                    )
                    .children(
                        self.worktree_dialog
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_worktree_dialog(dialog, &theme, cx)),
                    )
                    .children(
                        self.compare
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|compare| self.render_compare(compare, now, &theme, cx)),
                    )
                    .children(
                        self.turns_dialog
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_turns_dialog(dialog, now, &theme, cx)),
                    )
                    .children(
                        self.git_discard
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_git_discard(dialog, &theme, cx)),
                    )
                    .children(
                        self.git_base
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_git_base(dialog, window, &theme, cx)),
                    )
                    .children(
                        self.add_workspace
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_add_workspace(dialog, window, &theme, cx)),
                    )
                    .children(
                        self.plan_dialog
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_plan_path(dialog, window, &theme, cx)),
                    )
                    .children(
                        self.machine_dialog
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_machine_dialog(dialog, window, &theme, cx)),
                    )
                    .children(
                        (self.phone_open && dialogs).then(|| self.render_phone_access(&theme, cx)),
                    )
                    .children(
                        (self.ports_dialog.is_some() && dialogs)
                            .then(|| self.render_ports(&theme, cx)),
                    )
                    .children(
                        self.settings_dialog
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_settings_dialog(dialog, window, &theme, cx)),
                    )
                    .children(
                        self.pr_connect
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_connect_forge(dialog, window, &theme, cx)),
                    )
                    .children(
                        self.pr_submit
                            .as_ref()
                            .filter(|_| dialogs)
                            .and_then(|dialog| self.render_pr_submit(dialog, window, &theme, cx)),
                    )
                    .children(
                        self.pr_merge
                            .as_ref()
                            .filter(|_| dialogs)
                            .and_then(|(id, dialog)| self.render_pr_merge(*id, dialog, &theme, cx)),
                    )
                    .children(
                        self.run_setup
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|setup| self.render_run_setup(setup, window, &theme, cx)),
                    )
                    .children(
                        self.db_dialog
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_db_dialog(dialog, window, &theme, cx)),
                    )
                    .children(
                        self.schedule_dialog
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_schedule_dialog(dialog, window, &theme, cx)),
                    )
                    .children(
                        self.keywords
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|open| self.render_keywords_dialog(open, window, &theme, cx)),
                    )
                    .children(
                        self.broadcast
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_broadcast(dialog, window, &theme, cx)),
                    )
                    .children(
                        self.ask
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_ask(dialog, window, &theme, cx)),
                    )
                    .children(
                        self.history
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_history(dialog, now, &theme, cx)),
                    )
                    .children(self.doc_dialog.as_ref().filter(|_| dialogs).map(
                        |dialog| match dialog {
                            DocDialog::Send(dialog) => {
                                self.render_send_dialog(dialog, now, &theme, cx)
                            }
                            DocDialog::Changes(changes) => self.render_changes(changes, &theme, cx),
                        },
                    ))
                    .children(
                        (self.fix_dialog.as_ref().filter(|_| dialogs))
                            .map(|dialog| self.render_fix(dialog, &theme, cx)),
                    )
                    .children(
                        self.diagram_dialog
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|diagram| self.render_diagram_dialog(diagram, &theme, cx)),
                    )
                    .children(
                        self.split_picker
                            .as_ref()
                            .filter(|_| self.palette_host == host)
                            .map(|picker| self.render_split_picker(picker, window, &theme, cx)),
                    )
                    .children(
                        self.open_ask
                            .filter(|ask| ask.host == host)
                            .map(|ask| self.render_open_ask(&ask, &theme, cx)),
                    )
                    .children(
                        self.palette
                            .as_ref()
                            .filter(|_| self.palette_host == host)
                            .map(|palette| self.render_palette(palette, &theme, cx)),
                    )
                    .children(
                        self.prompt_picker
                            .as_ref()
                            .filter(|_| self.picker_host == host)
                            .map(|picker| self.render_prompt_picker(picker, &theme, cx)),
                    )
                    .children(
                        self.slash_picker
                            .as_ref()
                            .filter(|_| self.picker_host == host)
                            .map(|picker| self.render_slash_picker(picker, &theme, cx)),
                    )
                    .children(
                        self.workspace_menu
                            .as_ref()
                            .filter(|_| !self.modal_open() && self.menu_host == host)
                            .map(|menu| self.render_workspace_menu(menu, &theme, cx)),
                    )
                    .children(
                        self.tab_menu
                            .as_ref()
                            .filter(|_| {
                                self.view(self.space_host(window)) == View::Terminals
                                    && !self.modal_open()
                                    && self.menu_host == host
                            })
                            .map(|menu| self.render_tab_menu(menu, window, &theme, cx)),
                    )
                    .children(
                        self.group_menu
                            .filter(|_| {
                                self.view(self.space_host(window)) == View::Terminals
                                    && !self.modal_open()
                                    && self.menu_host == host
                            })
                            .and_then(|menu| self.render_group_menu(menu, &theme, cx)),
                    )
                    .children(
                        self.layout_menu
                            .as_ref()
                            .filter(|_| {
                                self.view(self.space_host(window)) == View::Terminals
                                    && !self.modal_open()
                                    && self.menu_host == host
                            })
                            .map(|menu| self.render_layout_menu(menu, &theme, cx)),
                    )
                    .children(
                        self.pane_menu
                            .as_ref()
                            .filter(|_| {
                                self.view(self.space_host(window)) == View::Terminals
                                    && !self.modal_open()
                                    && self.menu_host == host
                            })
                            .and_then(|menu| self.render_pane_menu(menu, &theme, cx)),
                    )
                    .children(
                        self.share_menu
                            .as_ref()
                            .filter(|_| {
                                self.view(self.space_host(window)) == View::Terminals
                                    && !self.modal_open()
                                    && self.menu_host == host
                            })
                            .map(|menu| self.render_share_menu(menu, &theme, cx)),
                    )
                    .children(
                        self.pr_menu
                            .filter(|menu| {
                                self.workspace_in(window) == Some(menu.project_id)
                                    && self.pr_shown(self.space_host(window))
                                    && !self.modal_open()
                            })
                            .map(|menu| self.render_pr_repo_menu(menu, &theme, cx)),
                    )
                    .children(
                        self.db_picker
                            .as_ref()
                            .filter(|_| {
                                self.view(self.space_host(window)) == View::Terminals
                                    && !self.modal_open()
                                    && self.menu_host == host
                            })
                            .map(|picker| self.render_db_picker(picker, &theme, cx)),
                    )
                    .children(
                        (self.file_menu.as_ref())
                            .filter(|menu| {
                                self.workspace_in(window) == Some(menu.project_id)
                                    && self.file_tree_shown(self.space_host(window))
                                    && !self.modal_open()
                                    && self.menu_host == host
                            })
                            .map(|menu| self.render_file_menu(menu, &theme, cx)),
                    )
                    .children(
                        self.card_menu
                            .as_ref()
                            .filter(|_| {
                                self.view(self.space_host(window)) == View::Board
                                    && !self.modal_open()
                                    && self.menu_host == host
                            })
                            .map(|menu| self.render_card_menu(menu, &theme, cx)),
                    )
                    .children(
                        self.render_toasts(self.pr_footer_shown(host), &theme, cx)
                            .filter(|_| self.toast_host() == host),
                    )
                    // One microphone: its pill shows once, where the toasts do.
                    .children(
                        self.render_voice_pill(&theme, cx)
                            .filter(|_| self.toast_host() == host),
                    ),
            )
            .into_any_element()
    }
}
