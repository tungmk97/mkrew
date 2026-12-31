//! What a detached window shows (ADR 0096, ADR 0106): the shared title bar with its tabs, the
//! active tab.

use crate::*;

impl Shell {
    pub(crate) fn render_host(
        &mut self,
        key: WindowKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        self.ensure_diff_views();
        self.prepare_browsers(HostId::Detached(key), window, cx);
        let theme = cx.theme().clone();
        let host = HostId::Detached(key);
        // A menu closed behind the keyboard's back, or a dialog control that vanished while
        // focused, must not leave the keyboard on nothing (as `Render for Shell` does).
        if self.menu_host == host && self.menu_open() && self.open_menu_rows(window).is_none() {
            self.dismiss_menus(window, cx);
        }
        if !self.menu_open() && self.menu_focus.contains_focused(window, cx) {
            self.focus_pane(window, cx);
        }
        // A menu opened here is not drawn while another window shows a dialog: show the dialog.
        if self.menu_open() && self.menu_host == host && self.raise_modal(window, cx) {
            self.dismiss_menus(window, cx);
        }
        if self.popup_host() == Some(host)
            && !window.has_active_prompt()
            && !self.dialog_focus.contains_focused(window, cx)
        {
            window.focus(&self.dialog_focus, cx);
        }
        // Rendering marks the focused pane of the active window viewed (its done leaves the
        // Inbox), as `render_space` does for a Space window.
        let mut viewed_changed = false;
        if window.is_window_active()
            && let Some(id) = self.focused_session(window)
            && let Some(session) = self.sidebar.sessions().iter().find(|s| s.id == id)
        {
            viewed_changed = self.viewed.view(session);
        }
        if viewed_changed {
            self.sync_attention(cx);
            // The other windows draw the count too. Deferred: a notify during a render is
            // dropped. The next render finds nothing new, so this does not loop.
            cx.defer_in(window, |_, _, cx| cx.notify());
        }
        self.sync_pr_viewing(window);
        self.watch_pr_drafts(window, cx);
        let now = status::now_ms();
        window.set_rem_size(px(cx.global::<theme::Fonts>().ui_size));
        self.sync_traffic_lights(host, window, cx.global::<theme::Fonts>().ui_size);
        cx.global::<MenuAnchors>()
            .clear(window.window_handle().window_id());
        let scope = self.tab_scope(window);
        let title = scope.and_then(|(project, tab_id)| self.tab_title(project, tab_id));
        let title = window_title(
            title.as_deref().map_or(TitleOf::App, TitleOf::Tab),
            self.machine_name(),
        );
        // Only on a change: setting it is a system call, and a frame comes with every output.
        if let Some(ui) = self.hosts.get_mut(&host)
            && ui.title != title
        {
            window.set_window_title(&title);
            ui.title = title.clone();
        }
        let content = (self.hosts.get(&host))
            .map(|ui| ui.content.clone())
            .unwrap_or_default();
        let body = match scope {
            Some((project, tab_id)) => {
                let tab = self.tabs.get(&project).and_then(|tabs| tabs.tab(tab_id));
                self.render_tab(host, project, tab, now, &theme, content, cx)
                    .into_any_element()
            }
            None => message(&theme, None, "Loading…".into(), None)
                .flex_1()
                .into_any_element(),
        };
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .bg(rgb(theme.bg))
            .font_family(theme.ui_font_family.clone())
            .line_height(gpui::relative(theme::UI_LINE_HEIGHT))
            .on_modifiers_changed(cx.listener(Self::drop_keys_changed))
            // The keyboard comes here while a held pull request field is not drawn.
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|shell, event: &KeyDownEvent, window, cx| {
                if shell.focus_handle.is_focused(window) {
                    shell.held_pr_key(event, window, cx);
                }
            }))
            .children(self.held_pr_typing(window, cx))
            .child(tear_off_catcher(cx))
            .child(self.render_title_bar(host, now, &theme, window, cx))
            .children(self.render_reconnect_banner(&theme, cx))
            .child(body)
            .children(self.reconnecting().then(inert_layer))
            .children(self.detached_overlays(host, &theme, window, cx))
            .into_any_element()
    }

    /// The popovers drawn over `host`'s window: the menus, the palette and the toasts that
    /// belong to it (a Space window draws its own in `render_space`).
    fn detached_overlays(
        &self,
        host: HostId,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::AnyElement> {
        let mut overlays = Vec::new();
        if self.menu_host == host && !self.modal_open() {
            overlays.extend(
                (self.tab_menu.as_ref()).map(|menu| self.render_tab_menu(menu, window, theme, cx)),
            );
            overlays.extend(
                (self.layout_menu.as_ref()).map(|menu| self.render_layout_menu(menu, theme, cx)),
            );
            overlays.extend(
                (self.pane_menu.as_ref()).and_then(|menu| self.render_pane_menu(menu, theme, cx)),
            );
            overlays.extend(
                (self.share_menu.as_ref()).map(|menu| self.render_share_menu(menu, theme, cx)),
            );
            overlays.extend(
                (self.db_picker.as_ref()).map(|picker| self.render_db_picker(picker, theme, cx)),
            );
        }
        if self.palette_host == host {
            overlays.extend(
                (self.palette.as_ref()).map(|palette| self.render_palette(palette, theme, cx)),
            );
        }
        if self.picker_host == host {
            overlays.extend(
                (self.prompt_picker.as_ref())
                    .map(|picker| self.render_prompt_picker(picker, theme, cx)),
            );
            overlays.extend(
                (self.slash_picker.as_ref())
                    .map(|picker| self.render_slash_picker(picker, theme, cx)),
            );
        }
        if self.toast_host() == host {
            overlays.extend(self.render_toasts(self.pr_footer_shown(host), theme, cx));
        }
        overlays
    }

    /// The tab area of a detached window's title bar: a chip per tab, its workspace name in
    /// front. The `+` row has no `▾`: its items split this window's tab. The strip and chip
    /// bounds are kept in `HostUi::strip` for drops from other windows (`record_strip`).
    pub(crate) fn render_detached_tab_area(
        &self,
        key: WindowKey,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let host = HostId::Detached(key);
        let tabs = self.detached.tabs_of(key);
        let active = self.detached.active(key);
        let strip = (self.hosts.get(&host))
            .map(|ui| ui.strip.clone())
            .unwrap_or_default();
        let sessions = self.sidebar.sessions();
        let logos = several_agents(
            (tabs.iter()).filter_map(|DockTab::Terminal { project, tab_id }| {
                self.tabs.get(project)?.tab(*tab_id)
            }),
            sessions,
        );
        let chips: Vec<gpui::AnyElement> = tabs
            .iter()
            .enumerate()
            .filter_map(|(index, dock)| {
                let DockTab::Terminal { project, tab_id } = *dock;
                let tab = self.tabs.get(&project)?.tab(tab_id)?;
                // The tab's own rename field takes its place, also while its pane is renamed.
                if let Some(renaming) = self.tab_renaming(tab) {
                    return Some(self.render_rename(&renaming.draft, theme, cx));
                }
                let workspace = (self.sidebar.projects().iter())
                    .find(|p| p.id == project)
                    .map(|p| p.name.as_str());
                let file = file_label(tab, self.documents.get(&project));
                let item = DraggedItem {
                    list: ReorderList::Detached(key),
                    index,
                    title: (file.as_ref().map(|file| file.name.as_str()))
                        .or_else(|| fixed_label(tab))
                        .or_else(|| {
                            web_label(tab)
                                .and_then(|id| self.browsers.get(&id))
                                .map(|b| b.page.label())
                        })
                        .or_else(|| db_label(tab).map(|id| self.db_title(id)))
                        .or_else(|| meeting_label(tab).map(|id| self.meeting_title(id)))
                        .or_else(|| e2e_label(tab).map(|_| "E2E"))
                        .or_else(|| pr_label(tab).map(|id| self.pr_title(id)))
                        .or_else(|| tools_label(tab).map(|id| self.tools_title(id)))
                        .or_else(|| session_label(tab, sessions))
                        .unwrap_or(&tab.title)
                        .to_owned()
                        .into(),
                };
                let chip = self
                    .tab_chip(
                        project,
                        tab,
                        active == Some(*dock),
                        logos,
                        workspace,
                        move |shell: &mut Shell| {
                            shell.detached.select(key, index);
                            shell.windows_dirty = true;
                        },
                        theme,
                        cx,
                    )
                    .child(record_strip(strip.clone(), Some(index)));
                Some(self.reorderable_shrinking(
                    chip.into_any_element(),
                    item,
                    true,
                    space::XS,
                    Some(tab_min_width(active == Some(*dock))),
                    theme,
                    cx,
                ))
            })
            .collect();
        // The key is the scroll target only, as in `render_tab_area`; the index counts the
        // chips built, which skip a tab that no longer resolves.
        let active_chip = active.and_then(|DockTab::Terminal { tab_id, .. }| {
            let index = (tabs.iter())
                .filter(|DockTab::Terminal { project, tab_id }| {
                    (self.tabs.get(project)).is_some_and(|set| set.tab(*tab_id).is_some())
                })
                .position(|dock| Some(*dock) == active)?;
            Some((SharedString::from(format!("tab/{tab_id:?}")), index))
        });
        let new_row = self.render_new_tab_button(host, now, theme, window, cx);
        self.tab_area_frame(host, chips, active_chip, Some(new_row), theme, cx)
            .into_any_element()
    }
}
