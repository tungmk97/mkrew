//! The right panel's Security tab: loading, scans, the scanner download and rendering (SPEC §20Q,
//! ADR 0138). The open finding is in `finding_pane.rs`.

use gpui::{ScrollStrategy, uniform_list};
use mkrew_protocol::security::{
    Category, Finding, Impact, InstallProgress, Scan, ScanParams, SecurityList, SecurityStatus,
    SecurityTarget, Severity,
};
use mkrew_ui::security_view::{self, Body, Row, SecurityView, Show};
use serde::de::{DeserializeOwned, IgnoredAny};

use super::e2e_pane::chevron_label;
use super::widgets::DialogControl;
use crate::*;

/// File names listed under a scan that is not complete.
const UNREAD_SHOWN: usize = 50;

pub(crate) struct SecurityUi {
    pub(crate) view: SecurityView,
    /// The filter has the keyboard; it shares `security_focus` with the list.
    typing: bool,
    scroll: UniformListScrollHandle,
}

/// The two menus with categories, by workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SecurityMenu {
    /// What the next scan looks for.
    Scan(Ulid),
    /// What the list shows.
    List(Ulid),
}

/// The icon and color of how bad a finding is; the word is always drawn too.
pub(crate) fn severity_look(f: &Finding, theme: &Theme) -> (Icon, u32) {
    let icon = match f.severity {
        _ if !f.rated => return (Icon::CircleHelp, theme.text_muted),
        Severity::Low => Icon::Info,
        Severity::Medium => Icon::CircleAlert,
        Severity::High => Icon::TriangleAlert,
        Severity::Critical => Icon::OctagonAlert,
    };
    (icon, theme.severity[f.severity as usize])
}

fn target(project_id: Ulid) -> SecurityTarget {
    SecurityTarget {
        project_id,
        task_id: None,
    }
}

impl Shell {
    /// Ctrl+Shift+8: the right panel on the Security tab, whose list gets the keyboard; from a
    /// view without the panel, Terminals first.
    pub(crate) fn show_security_panel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(project_id) = self.workspace_in(window) else {
            return;
        };
        if !self.panel_view(self.space_host(window)) {
            self.show_view(View::Terminals, window, cx);
        }
        self.show_panel_tab(PanelTab::Security, window, cx);
        // Without loaded tabs the Terminals view draws no panel: nothing to focus.
        if self.tabs.contains_key(&project_id) {
            window.focus(&self.security_focus, cx);
        }
    }

    pub(crate) fn security_command(
        &mut self,
        scan: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project_id) = self.workspace_in(window) else {
            return;
        };
        self.show_security_panel(window, cx);
        if scan {
            self.scan_security(project_id, window, cx);
        } else {
            self.stop_security_scan(project_id, window, cx);
        }
    }

    /// Workspaces whose findings something on screen shows: the count on the panel's tab button
    /// needs them also while the tab is not open.
    fn security_workspaces(&self) -> Vec<Ulid> {
        let mut shown = self.on_screen_workspaces();
        shown.extend(
            (self.detached.visible_tabs().into_iter())
                .map(|DockTab::Terminal { project, .. }| project),
        );
        shown
    }

    /// With every change of what is on screen (`sync_panes`): workspaces that came on screen are
    /// asked once, and the Finding panes follow the layouts.
    pub(crate) fn sync_security(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.connection.is_some() {
            if self.security_status.is_none() {
                self.security_status = Some(SecurityStatus::default());
                self.refresh_security_status(window, cx);
            }
            for project_id in self.security_workspaces() {
                if !self.security.contains_key(&project_id) {
                    self.refresh_security(project_id, window, cx);
                }
            }
        }
        self.sync_findings(window, cx);
    }

    fn refresh_security(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        // Before the answer, so nothing asks twice.
        self.security
            .entry(project_id)
            .or_insert_with(|| SecurityUi {
                view: SecurityView::new(project_id),
                typing: false,
                scroll: UniformListScrollHandle::new(),
            });
        let call = connection.call::<SecurityList>(Request::SecurityList(target(project_id)));
        cx.spawn_in(window, async move |this, cx| {
            let list = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let Some(ui) = shell.security.get_mut(&project_id) else {
                    return;
                };
                if let Err(error) = ui.view.loaded(list) {
                    shell.toast_error(format!("Cannot read the findings: {error}"), cx);
                }
                shell.read_finding_code(project_id, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks about the scanners; the scan of "Download and scan" starts when they are all there.
    fn refresh_security_status(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let call = connection.call::<SecurityStatus>(Request::SecurityStatus);
        cx.spawn_in(window, async move |this, cx| {
            let status = call.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                match status {
                    Ok(status) => {
                        let ended = status.installing.is_none();
                        let complete = !security_view::missing_scanners(&status);
                        shell.security_status = Some(status);
                        if ended
                            && let Some(project_id) = shell.scan_after_install.take()
                            && complete
                        {
                            shell.scan_security(project_id, window, cx);
                        }
                    }
                    Err(error) => tracing::warn!("security.status failed: {error:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn security_event(
        &mut self,
        event: &Event,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match event {
            Event::SecurityChanged(changed) => match changed.project_id {
                None => self.refresh_security_status(window, cx),
                Some(project_id) if self.security_workspaces().contains(&project_id) => {
                    self.refresh_security(project_id, window, cx);
                }
                // Asked again when it comes on screen.
                Some(project_id) => {
                    self.security.remove(&project_id);
                }
            },
            Event::GitChanged(changed) if changed.worktree_task_id.is_none() && changed.files => {
                if let Some(ui) = self.security.get_mut(&changed.project_id) {
                    ui.view.git_changed();
                    self.read_finding_code(changed.project_id, window, cx);
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// Sends a `security.*` request; an error is a toast. What it changes comes back as
    /// `security.changed`.
    pub(crate) fn security_request<T: DeserializeOwned + 'static>(
        &mut self,
        request: Request,
        failed: &'static str,
        done: impl FnOnce(&mut Shell, &mut Window, &mut Context<'_, Shell>) + 'static,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let call = connection.call::<T>(request);
        cx.spawn_in(window, async move |this, cx| {
            let reply = call.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| match reply {
                Ok(_) => done(shell, window, cx),
                Err(error) => shell.toast_error(format!("{failed}: {error:#}"), cx),
            });
        })
        .detach();
    }

    fn no_scanner(&self) -> bool {
        (self.security_status.as_ref()).is_some_and(security_view::no_scanner)
    }

    /// Starts a scan; without a scanner it shows the tab, which offers the download.
    pub(crate) fn scan_security(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.scan_security_for(project_id, None, window, cx);
    }

    /// As [`Self::scan_security`], but never without `also`: the category of a finding that the
    /// user wants to see checked again.
    pub(crate) fn scan_security_for(
        &mut self,
        project_id: Ulid,
        also: Option<Category>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.no_scanner() {
            return self.show_security_panel(window, cx);
        }
        let ui = self.security.get(&project_id);
        let mut categories = ui.map_or_else(Vec::new, |ui| ui.view.scan_for().to_vec());
        if !categories.is_empty() {
            categories.extend(also);
        }
        self.security_request::<Scan>(
            Request::SecurityScan(ScanParams {
                target: target(project_id),
                categories,
            }),
            "Cannot start the scan",
            |_, _, _| {},
            window,
            cx,
        );
    }

    fn open_security_menu(
        &mut self,
        menu: SecurityMenu,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.begin_menu(window, cx);
        self.security_menu = Some(menu);
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    /// All categories, then each one; the menu stays open for several.
    pub(crate) fn security_menu_rows(&self, menu: SecurityMenu) -> Rows {
        let (SecurityMenu::Scan(id) | SecurityMenu::List(id)) = menu;
        let Some(view) = self.security.get(&id).map(|ui| &ui.view) else {
            return vec![MenuRow::Note("Loading…".into())];
        };
        let choose = move |category: Option<Category>| {
            act(move |shell, _, cx| {
                let Some(ui) = shell.security.get_mut(&id) else {
                    return;
                };
                match menu {
                    SecurityMenu::Scan(_) => ui.view.choose_scan(category),
                    SecurityMenu::List(_) => {
                        ui.view.choose_only(category);
                        ui.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    }
                }
                cx.notify();
            })
        };
        let (chosen, categories) = match menu {
            SecurityMenu::Scan(_) => {
                let all = Category::ALL.into_iter().map(|category| (category, None));
                (view.scan_for(), all.collect::<Vec<_>>())
            }
            SecurityMenu::List(_) => {
                let found = view.categories().into_iter();
                (&view.only[..], found.map(|(c, n)| (c, Some(n))).collect())
            }
        };
        let all = MenuItem::new(security_view::categories_label(&[]), choose(None))
            .checked(chosen.is_empty())
            .toggle()
            .row();
        let mut rows = vec![all, MenuRow::Separator];
        rows.extend(categories.into_iter().map(|(category, count)| {
            let mut item = MenuItem::new(category.label(), choose(Some(category)))
                .checked(chosen.contains(&category))
                .toggle();
            if let Some(count) = count {
                item = item.detail(count.to_string());
            }
            item.row()
        }));
        rows
    }

    /// A button that names the chosen categories, with its menu under it.
    fn category_dropdown(
        &self,
        name: &'static str,
        tip: &str,
        chosen: &[Category],
        menu: SecurityMenu,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let label = chevron_label(security_view::categories_label(chosen), theme);
        let open = self.security_menu == Some(menu);
        div()
            .flex_none()
            .child(
                quiet_button(name, label, theme)
                    .focus_stop(theme)
                    // It would cover the menu.
                    .when(!open, |el| el.tooltip(tooltip(theme, tip, "")))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.open_security_menu(menu, window, cx);
                    })),
            )
            .when(open, |el| {
                el.child(render_menu(
                    self.menu_state(),
                    "security-menu",
                    self.security_menu_rows(menu),
                    None,
                    Place::Dropdown,
                    theme,
                    cx,
                ))
            })
    }

    /// What the next scan looks for.
    fn scan_dropdown(
        &self,
        project_id: Ulid,
        view: &SecurityView,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        self.category_dropdown(
            "security-scan-for",
            "What to scan for",
            view.scan_for(),
            SecurityMenu::Scan(project_id),
            theme,
            cx,
        )
    }

    fn stop_security_scan(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.security_request::<IgnoredAny>(
            Request::SecurityCancel(target(project_id)),
            "Cannot stop the scan",
            |_, _, _| {},
            window,
            cx,
        );
    }

    /// Downloads the missing scanners, then scans `project_id`.
    fn download_and_scan(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.security_request::<IgnoredAny>(
            Request::SecurityInstall,
            "Cannot download the scanners",
            move |shell, window, cx| {
                // Only now: a status asked before the download must not start the scan.
                shell.scan_after_install = Some(project_id);
                shell.refresh_security_status(window, cx);
            },
            window,
            cx,
        );
    }

    fn cancel_scanner_download(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.security_request::<IgnoredAny>(
            Request::SecurityCancelInstall,
            "Cannot stop the download",
            |_, _, _| {},
            window,
            cx,
        );
    }

    /// The Security tab of a workspace that is scanned now is on screen.
    pub(crate) fn scan_on_screen(&self) -> bool {
        self.spaces_shown().any(|(key, project)| {
            self.security_shown(HostId::Space(key))
                && project
                    .and_then(|id| self.security.get(&id)?.view.found())
                    .is_some_and(|list| list.active.is_some())
        })
    }

    /// Text input (IME) for the filter.
    fn security_field_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(project_id) = self.workspace_in(window) {
            self.security_key_down(project_id, event, window, cx);
        }
    }

    /// ↑ ↓ move, Enter opens, `/` goes to the filter, Tab walks the buttons.
    fn security_key_down(
        &mut self,
        project_id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.security.get_mut(&project_id) else {
            return;
        };
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let plain = !modifiers.modified();
        // Keys also bubble up from the tab's buttons: those keep Enter and Space.
        let on_root = self.security_focus.is_focused(window);
        let typing = ui.typing && on_root;
        match key {
            "tab" if !(modifiers.control || modifiers.alt || modifiers.platform) => {
                ui.typing = false;
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            "up" | "down" if plain => {
                if let Some(row) = ui.view.step(key == "down") {
                    ui.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                }
            }
            "enter" if plain && on_root => {
                let Some(id) = ui.view.picked() else { return };
                self.open_finding(project_id, id, window, cx);
            }
            "escape" if plain && typing => ui.typing = false,
            "/" if plain && on_root && !typing => ui.typing = true,
            "space" if plain && on_root && !typing => ui.view.toggle_selected(),
            "a" if modifiers.secondary() && on_root && !typing => ui.view.mark_shown(None),
            _ if typing => match field_edit(&event.keystroke, cx) {
                Some(edit) => edit.apply(&mut ui.view.filter, cx),
                None => return,
            },
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn render_security_panel(
        &self,
        project_id: Ulid,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let panel = div()
            .id("security-panel")
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.security_focus)
            .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                shell.security_key_down(project_id, event, window, cx);
            }));
        let Some(ui) = self.security.get(&project_id) else {
            return panel
                .child(message(theme, None, "Loading…".into(), None))
                .into_any_element();
        };
        let status = self.security_status.as_ref();
        let installing = status.and_then(|status| status.installing);
        let install_error = status.and_then(|status| status.install_error.clone());
        let title = Some(Icon::ShieldCheck);
        let body = match ui.view.body(status) {
            Body::Loading => message(theme, None, "Loading…".into(), None).into_any_element(),
            Body::Failed(error) => empty_state(
                theme,
                title,
                Some("Cannot read the findings"),
                error.to_owned().into(),
                None,
            )
            .child(
                primary_button("security-reload", "Try again", None, theme)
                    .mt(px(space::XS))
                    .focus_stop_filled(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.refresh_security(project_id, window, cx);
                    })),
            )
            .into_any_element(),
            Body::Install => empty_state(
                theme,
                title,
                Some("Find security problems"),
                "Checks code, packages and secrets.".into(),
                None,
            )
            .child(self.scanner_list(theme))
            .child(self.scan_dropdown(project_id, &ui.view, theme, cx))
            .map(|el| match installing {
                Some(progress) => el.child(self.download_block(progress, theme, cx)),
                None => el
                    .children(install_error.map(|error| error_note(error, theme)))
                    .child(self.download_button(project_id, theme, cx))
                    // One download that fails does not keep the others from working.
                    .when(!self.no_scanner(), |el| {
                        el.child(
                            button("security-without", "Scan without them", theme, false)
                                .focus_stop(theme)
                                .on_click(cx.listener(move |shell, _, window, cx| {
                                    shell.scan_security(project_id, window, cx);
                                })),
                        )
                    }),
            })
            .child(
                meta_line(theme, "Package names are sent to osv.dev.".into())
                    .text_center()
                    .text_color(rgb(theme.text_subtle)),
            )
            .into_any_element(),
            Body::NeverScanned => empty_state(
                theme,
                title,
                Some("Find security problems"),
                "Checks code, packages and secrets.".into(),
                Some("Package names are sent to osv.dev.".into()),
            )
            .child(self.scan_dropdown(project_id, &ui.view, theme, cx))
            .child(
                primary_button("security-first", "Scan", None, theme)
                    .mt(px(space::XS))
                    .focus_stop_filled(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.scan_security(project_id, window, cx);
                    })),
            )
            .into_any_element(),
            Body::FirstScan(scan) => div()
                .flex()
                .flex_col()
                .child(self.security_header(project_id, ui, now, theme, cx))
                .child(scan_progress(scan, theme))
                .into_any_element(),
            Body::List => self
                .security_list(project_id, ui, installing, now, theme, window, cx)
                .into_any_element(),
        };
        panel.child(body).into_any_element()
    }

    fn download_button(
        &self,
        project_id: Ulid,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        primary_button("security-download", "Download and scan", None, theme)
            .focus_stop_filled(theme)
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.download_and_scan(project_id, window, cx);
            }))
    }

    /// The scanners to download, with version and size.
    fn scanner_list(&self, theme: &Theme) -> gpui::Div {
        let scanners = (self.security_status.iter()).flat_map(|status| &status.scanners);
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .children(scanners.map(|info| {
                let state = match (&info.download, info.installed) {
                    (_, true) => "Installed".to_owned(),
                    (Some(file), false) => format!("{} · {}", file.version, size_label(file.size)),
                    (None, false) => "Not available".to_owned(),
                };
                pair(security_view::area(info.scanner), state, theme)
            }))
    }

    fn download_block(
        &self,
        progress: InstallProgress,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let done = progress.done as f32 / progress.total.max(1) as f32;
        let text = format!(
            "{} of {}",
            size_label(progress.done),
            size_label(progress.total)
        );
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .child(pair(
                &format!("Downloading: {}", security_view::area(progress.scanner)),
                text,
                theme,
            ))
            .child(progress_bar(done.min(1.0), space::XS, theme))
            .child(
                div().flex().justify_center().child(
                    button("security-cancel-download", "Cancel", theme, false)
                        .focus_stop(theme)
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.cancel_scanner_download(window, cx);
                        })),
                ),
            )
    }

    /// Scan or Stop, and how old the findings are.
    fn security_header(
        &self,
        project_id: Ulid,
        ui: &SecurityUi,
        now: i64,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let list = ui.view.found();
        let active = list.and_then(|list| list.active.as_ref());
        let last = list.and_then(|list| list.last.as_ref());
        let ended = last.and_then(|scan| scan.ended_at);
        let mut words = match (active, ended) {
            (Some(scan), _) => format!(
                "Scanning · {}",
                security_view::elapsed(scan.started_at, now)
            ),
            (None, Some(at)) => match git_history::age(at, now).as_str() {
                "now" => "Scanned just now".to_owned(),
                age => format!("Scanned {age} ago"),
            },
            (None, None) => String::new(),
        };
        if let Some(scan) = active.or(last) {
            words.push_str(&security_view::limited(scan));
        }
        let action = if active.is_some() {
            secondary_button("security-stop", "Stop", theme)
                .tooltip(tooltip(
                    theme,
                    "Stop the scan",
                    self.keymap.label(Command::SecurityStop),
                ))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.stop_security_scan(project_id, window, cx);
                }))
        } else if (self.security_status.as_ref()).is_some_and(|s| s.installing.is_some()) {
            disabled_button("security-downloading", "Downloading…", theme, false)
        } else if self.no_scanner() {
            secondary_button("security-get", "Download and scan", theme)
                .tooltip(tooltip(theme, "The scanners are not installed", ""))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.download_and_scan(project_id, window, cx);
                }))
        } else {
            secondary_button("security-scan", "Scan", theme)
                .tooltip(tooltip(
                    theme,
                    "Scan this workspace",
                    self.keymap.label(Command::SecurityScan),
                ))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.scan_security(project_id, window, cx);
                }))
        };
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .px(px(space::M))
            .pt(px(space::S))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(space::S))
                    .child(action.focusable_bordered(theme))
                    // Also during a scan: an open menu must not lose the button it hangs from.
                    .child(self.scan_dropdown(project_id, &ui.view, theme, cx)),
            )
            .child(meta_line(theme, words.into()))
            .when(active.is_none() && ui.view.code_changed, |el| {
                el.child(notice(theme.status_needs_input, "Code changed".into()))
            })
    }

    #[allow(clippy::too_many_arguments)] // The panel's, with its state.
    fn security_list(
        &self,
        project_id: Ulid,
        ui: &SecurityUi,
        installing: Option<InstallProgress>,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let view = &ui.view;
        let list = view.found();
        let typing = ui.typing && self.security_focus.is_focused(window);
        let field = caret_field_bare(
            "security-filter",
            &view.filter,
            "Filter",
            typing,
            theme,
            cx,
            move |shell, caret| {
                if let Some(ui) = shell.security.get_mut(&project_id) {
                    ui.typing = true;
                    ui.view.filter.click(caret.at, caret.extend, caret.clicks);
                }
            },
        )
        .when(typing, |el| {
            el.child(self.typing(&self.security_focus, Self::security_field_key, cx))
        });
        let rows = Rc::new(view.rows());
        let content = if rows.is_empty() {
            let covers = view.coverage().map(Into::into);
            message(theme, None, view.nothing().into(), covers)
                .flex_1()
                .into_any_element()
        } else {
            uniform_list(
                "security-list",
                rows.len(),
                cx.processor(move |shell, range: std::ops::Range<usize>, _, cx| {
                    let theme = cx.theme();
                    let Some(view) = shell.security.get(&project_id).map(|ui| &ui.view) else {
                        return Vec::new();
                    };
                    let found = view.found().map_or(&[][..], |list| &list.findings);
                    range
                        .filter_map(|at| match *rows.get(at)? {
                            Row::Heading(title, n) => {
                                let mark =
                                    (view.show == Show::Open).then(|| view.group_marked(title));
                                Some(group_row(project_id, title, n, mark, theme, cx))
                            }
                            Row::Finding(f) => {
                                let f = found.get(f)?;
                                let picked = view.selected == Some(f.id);
                                let open = view.show == Show::Open;
                                let mark = open.then(|| view.marked.contains(&f.id));
                                let fix = (f.fix.as_ref().filter(|_| open))
                                    .map(|fix| security_view::fix_word(fix, shell.fix_runs(fix)));
                                Some(finding_row(project_id, f, picked, mark, fix, theme, cx))
                            }
                        })
                        .collect()
                }),
            )
            .track_scroll(&ui.scroll)
            .flex_1()
            .min_h_0()
            .into_any_element()
        };
        let gaps = (list.and_then(|list| list.last.as_ref()))
            .filter(|_| list.is_some_and(|list| list.active.is_none()))
            .map(|scan| (scan, security_view::gaps(scan)))
            .filter(|(_, gaps)| !gaps.is_empty());
        let last = list.and_then(|list| list.last.as_ref());
        let install_error = (self.security_status.as_ref())
            .filter(|status| installing.is_none() && security_view::missing_scanners(status))
            .and_then(|status| status.install_error.clone());
        // Also why the findings are not split into new and existing ones.
        let notes = last.into_iter().flat_map(|scan| {
            let absent = security_view::absent(scan).into_iter().map(str::to_owned);
            absent.chain(scan.base_note.clone())
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .child(self.security_header(project_id, ui, now, theme, cx))
            .children(notes.map(|line| meta_line(theme, line.into()).px(px(space::M))))
            .children(
                (list.and_then(|list| list.active.as_ref())).map(|scan| scan_progress(scan, theme)),
            )
            .children(installing.map(|progress| {
                div()
                    .px(px(space::M))
                    .child(self.download_block(progress, theme, cx))
            }))
            .children(
                install_error.map(|error| div().px(px(space::M)).child(error_note(error, theme))),
            )
            .children(
                gaps.map(|(scan, gaps)| self.gaps_note(project_id, view, scan, gaps, theme, cx)),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(space::M))
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(space::XS))
                    .child(
                        // On `bg`: a translucent fill over the frame is too dark for the
                        // placeholder.
                        search_box(field, None, typing, theme)
                            .bg(rgb(theme.bg))
                            .flex_1()
                            .min_w(px(theme::SECURITY_FILTER_MIN_WIDTH)),
                    )
                    .child(self.category_dropdown(
                        "security-only",
                        "Show only some categories",
                        &view.only,
                        SecurityMenu::List(project_id),
                        theme,
                        cx,
                    )),
            )
            .child(content)
            .children(self.pick_bar(project_id, view.marked.len(), theme, cx))
            .children(self.security_footer(project_id, view, theme, cx))
    }

    /// The last scan did not check everything: what, and Retry.
    fn gaps_note(
        &self,
        project_id: Ulid,
        view: &SecurityView,
        scan: &Scan,
        gaps: Vec<String>,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let unread: Vec<&String> = scan.scanners.iter().flat_map(|run| &run.unread).collect();
        let missing = (self.security_status.as_ref()).is_some_and(security_view::missing_scanners);
        let names = (view.details && !unread.is_empty()).then(|| {
            let more = unread.len().saturating_sub(UNREAD_SHOWN);
            div()
                .id("security-unread")
                .max_h(px(theme::E2E_MONO_MAX_HEIGHT))
                .overflow_y_scroll()
                .children(
                    (unread.iter().take(UNREAD_SHOWN))
                        .map(|path| meta_line(theme, (*path).clone().into())),
                )
                .when(more > 0, |el| {
                    el.child(meta_line(theme, format!("and {more} more").into()))
                })
        });
        let open = view.details;
        div()
            .flex_none()
            .mx(px(space::M))
            .p(px(space::M))
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .rounded(px(radius::MEDIUM))
            .bg(rgb(theme.warning_bg))
            .child(icon_text(
                Icon::TriangleAlert,
                "The scan is not complete",
                theme.status_needs_input,
            ))
            .children(gaps.into_iter().map(|gap| meta_line(theme, gap.into())))
            .children(names)
            .child(
                div()
                    // The labels start where the text above starts.
                    .ml(px(-space::M))
                    .flex()
                    .flex_wrap()
                    .gap(px(space::XS))
                    .child(if missing {
                        button("security-gap-download", "Download and scan", theme, false)
                            .focus_stop(theme)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                shell.download_and_scan(project_id, window, cx);
                            }))
                    } else {
                        button("security-retry", "Retry", theme, false)
                            .focus_stop(theme)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                shell.scan_security(project_id, window, cx);
                            }))
                    })
                    .when(!unread.is_empty(), |el| {
                        let label = if open { "Hide files" } else { "Show files" };
                        el.child(
                            button("security-details", label, theme, false)
                                .focus_stop(theme)
                                .on_click(cx.listener(move |shell, _, _, cx| {
                                    if let Some(ui) = shell.security.get_mut(&project_id) {
                                        ui.view.details = !open;
                                    }
                                    cx.notify();
                                })),
                        )
                    }),
            )
    }

    /// "4 fixed", "1 ignored": a click lists them; then the way back.
    fn security_footer(
        &self,
        project_id: Ulid,
        view: &SecurityView,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Div> {
        let link = |id: &'static str, label: String, show: Show| {
            quiet_button(id, label, theme)
                .focus_stop(theme)
                .on_click(cx.listener(move |shell, _, _, cx| {
                    if let Some(ui) = shell.security.get_mut(&project_id) {
                        ui.view.show = show;
                        ui.view.selected = None;
                        ui.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    }
                    cx.notify();
                }))
        };
        let (fixed, ignored) = (view.count(Show::Fixed), view.count(Show::Ignored));
        let row = div()
            .flex_none()
            .flex()
            .px(px(space::S))
            .py(px(space::XS))
            .border_t(px(theme::BORDER_WIDTH))
            .border_color(gpui::rgba(theme.frame_line()));
        match view.show {
            Show::Open if fixed + ignored == 0 => None,
            Show::Open => Some(
                row.when(fixed > 0, |el| {
                    el.child(link(
                        "security-fixed",
                        format!("{fixed} fixed"),
                        Show::Fixed,
                    ))
                })
                .when(ignored > 0, |el| {
                    el.child(link(
                        "security-ignored",
                        format!("{ignored} ignored"),
                        Show::Ignored,
                    ))
                }),
            ),
            Show::Fixed | Show::Ignored => {
                let back = format!("Back to open findings ({})", view.count(Show::Open));
                Some(row.child(link("security-open", back, Show::Open)))
            }
        }
    }
}

/// A name on the left and its value on the right.
fn pair(name: &str, value: String, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .justify_between()
        .gap(px(space::S))
        .text_size(font_size::META)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(rgb(theme.text))
                .child(name.to_owned()),
        )
        .child(
            div()
                .flex_none()
                .text_color(rgb(theme.text_muted))
                .child(value),
        )
}

/// What each scanner of the running scan does.
fn scan_progress(scan: &Scan, theme: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .px(px(space::M))
        .py(px(space::XS))
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .children(scan.scanners.iter().map(|run| {
            pair(
                security_view::area(run.scanner),
                security_view::state_word(run.state).to_owned(),
                theme,
            )
        }))
}

/// The check box that picks a finding, or a group of them, for a fix.
fn pick_box(
    id: String,
    on: bool,
    tip: &str,
    theme: &Theme,
    cx: &Context<'_, Shell>,
    pick: impl Fn(&mut Shell) + 'static,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(SharedString::from(id))
        .flex_none()
        .p(px(space::XS))
        .rounded(px(radius::SMALL))
        .pressable(Look::Icon, true, theme)
        .tooltip(tooltip(theme, tip, ""))
        .on_press(
            true,
            cx.listener(move |shell, _, _, cx| {
                // The row under it opens the finding.
                cx.stop_propagation();
                pick(shell);
                cx.notify();
            }),
        )
        .child(check_box("pick", on, theme))
}

/// A heading of the list. As tall as a finding (`uniform_list`), so the room above it parts the
/// groups. `mark`: whether the whole group is picked; `None` where nothing can be picked.
fn group_row(
    project_id: Ulid,
    title: &'static str,
    n: usize,
    mark: Option<bool>,
    theme: &Theme,
    cx: &Context<'_, Shell>,
) -> gpui::AnyElement {
    div()
        .h(theme::rems_px(theme::FINDING_ROW_HEIGHT))
        .flex()
        .items_end()
        .gap(px(space::S))
        .px(px(space::M))
        .pb(px(space::XS))
        .children(mark.map(|on| {
            let tip = if on {
                "Clear this group"
            } else {
                "Pick the whole group"
            };
            pick_box(format!("pick-{title}"), on, tip, theme, cx, move |shell| {
                if let Some(ui) = shell.security.get_mut(&project_id) {
                    ui.view.mark_shown(Some(title));
                }
            })
        }))
        .child(
            div()
                // Level with the check box.
                .when(mark.is_some(), |el| el.pb(px(space::XS)))
                .text_size(font_size::META)
                .font_weight(FontWeight(weight::MEDIUM))
                .text_color(rgb(theme.text_subtle))
                .child(format!("{title} · {n}")),
        )
        .into_any_element()
}

fn finding_row(
    project_id: Ulid,
    f: &Finding,
    picked: bool,
    // In the list for a fix; `None` where nothing can be picked.
    mark: Option<bool>,
    fix: Option<&'static str>,
    theme: &Theme,
    cx: &Context<'_, Shell>,
) -> gpui::AnyElement {
    let id = f.id;
    let (icon, color) = severity_look(f, theme);
    let title = security_view::explain(f).title;
    let impact = security_view::impact_word(f.impact.impact);
    let place = security_view::place_label(f);
    let part = |text: String| div().flex_none().child(text);
    let row = list_row(SharedString::from(format!("finding-{id}")), picked, theme)
        .size_full()
        // Room for the line number at the panel's default width.
        .pl(px(space::S))
        .pr(px(space::XS))
        .children(mark.map(|on| {
            let tip = "Pick for a fix (Space)";
            pick_box(format!("pick-{id}"), on, tip, theme, cx, move |shell| {
                if let Some(ui) = shell.security.get_mut(&project_id) {
                    ui.view.toggle_mark(id);
                }
            })
        }))
        .child(icon_svg(icon, theme::ICON_SIZE_SMALL, color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(title.clone()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::XS))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(font_size::META)
                        .text_color(rgb(theme.text_muted))
                        .child(
                            part(security_view::severity_word(f).to_owned()).text_color(rgb(color)),
                        )
                        .child(part("·".to_owned()))
                        .when(f.impact.impact == Impact::High, |el| {
                            el.child(icon_svg(
                                Icon::TriangleAlert,
                                theme::ICON_SIZE_SMALL,
                                theme.status_needs_input,
                            ))
                        })
                        .child(part(format!("Impact: {impact}")))
                        .child(part("·".to_owned()))
                        // Cut before severity and impact in a narrow panel; the tooltip has it.
                        .children(
                            fix.map(|word| div().min_w_0().truncate().child(format!("{word} ·"))),
                        )
                        .child(div().min_w_0().truncate().child(place)),
                ),
        )
        .tooltip(tooltip(
            theme,
            &match fix {
                Some(word) => format!("{title}\n{}\n{word}", security_view::place_path(f)),
                None => format!("{title}\n{}", security_view::place_path(f)),
            },
            "",
        ))
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.open_finding(project_id, id, window, cx);
        }));
    // As wide as the panel, not as its text: a long title ends in "…".
    div()
        .w_full()
        .h(theme::rems_px(theme::FINDING_ROW_HEIGHT))
        .px(px(space::XS))
        .child(row)
        .into_any_element()
}
