//! What the full sidebar (`sidebar_list.rs`) and the compact rail share, and the rail.

use crate::*;
use mkrew_ui::window_mode::Cover;

/// Payload of a drag of the sidebar's right edge (a resize, nothing is dropped).
pub(crate) struct SidebarGrip;

/// A workspace's groups of sidebar rows; a row is dragged to a new place only inside its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowGroup {
    Agents,
    Terminal,
    Run,
}

impl Shell {
    /// Workspace ids in the order the sidebar shows them (the full sidebar draws collapsed and
    /// empty ones last, the rail keeps them in place): Alt+1…9 and Next/Previous workspace
    /// follow it.
    pub(crate) fn shown_workspaces(&self, host: HostId) -> Vec<Ulid> {
        let rows = self.sidebar.view(&self.viewed).rows;
        let full = !self.sidebar_layout.compact();
        self.sidebar
            .shown_workspaces(rows, self.workspace_of(host), full)
    }

    /// The sidebar's edge was released: saves the dragged width as `[ui] sidebar_width`.
    pub(crate) fn end_sidebar_drag(&mut self, cx: &mut Context<'_, Self>) {
        if std::mem::take(&mut self.sidebar_dragging) {
            self.save_width("sidebar_width", self.sidebar_width, cx);
        }
    }

    /// The `from`-th row of `project_id`'s `group` was dropped at index `to`: run commands are
    /// saved in the new order (`project.update`), sessions get positions `1..=n`
    /// (`session.move`, shown at once).
    pub(crate) fn drop_row(
        &mut self,
        project_id: Ulid,
        group: RowGroup,
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if group == RowGroup::Run {
            let Some(project) = self.sidebar.projects().iter().find(|p| p.id == project_id) else {
                return;
            };
            let order: Vec<usize> = (0..project.run_commands.len()).collect();
            let commands = sidebar::reordered(&order, from, to)
                .into_iter()
                .map(|(i, _)| project.run_commands[i].clone())
                .collect();
            let params = workspace_menu::set_run_commands(project_id, commands);
            self.update_project(params, "Cannot reorder the run commands", window, cx);
            return;
        }
        let order = (self.sidebar).group_order(project_id, group == RowGroup::Terminal);
        for (session_id, position) in sidebar::reordered(&order, from, to) {
            let moved = (self.sidebar.sessions().iter())
                .any(|s| s.id == session_id && s.position != position);
            if !moved {
                continue;
            }
            self.send_edit(
                vec![Edit::SessionPosition(session_id, position)],
                Request::SessionMove(SessionMoveParams {
                    session_id,
                    position,
                }),
                "Cannot move the session",
                window,
                cx,
            );
        }
        cx.notify();
    }

    /// The compact rail (Toggle compact sidebar): per workspace its avatar, per open workspace
    /// its sessions' status marks and agent chips; each row's tooltip spells out the rest. Same
    /// rows, clicks, right-click menus and keyboard peek as the full sidebar; no filter, chips
    /// or hover peek (the tooltip replaces it). Without workspaces only `+` shows.
    pub(crate) fn render_compact_sidebar(
        &self,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let shown = self.focused_session(window);
        let header = div()
            .flex_none()
            .h(theme::rems_px(theme::WORKSPACE_ROW_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .when(self.shows_workspaces(), |header| {
                header.child(
                    icon_button("add-workspace", Icon::Plus, theme)
                        .tooltip(tooltip(
                            theme,
                            "Add workspace",
                            self.keymap.label(Command::AddWorkspace),
                        ))
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.add_workspace(window, cx);
                        })),
                )
            });
        // An error is too long for the rail: its mark, with the text on hover.
        let mut list = Vec::new();
        for (i, error) in [&self.keymap_error].into_iter().enumerate() {
            if let Some(error) = error {
                list.push(
                    div()
                        .id(SharedString::from(format!("sidebar-error-{i}")))
                        .flex()
                        .justify_center()
                        .py(px(space::XS))
                        .tooltip(tooltip(theme, error, ""))
                        .child(icon_svg(
                            Icon::CircleAlert,
                            theme::ICON_SIZE_SMALL,
                            theme.danger_text,
                        ))
                        .into_any_element(),
                );
            }
        }
        let view = self.sidebar.view(&self.viewed);
        let shown_in = view.shown_in(shown);
        for row in view.rows {
            match row {
                Row::Workspace(row) => {
                    let project_id = row.project_id;
                    // Its selected session row already says it is the shown one.
                    let highlight = self.workspace_in(window) == Some(project_id)
                        && shown_in != Some(project_id);
                    list.push(compact_workspace_row(row, highlight, theme, cx));
                }
                Row::Session(row) => {
                    let session_id = row.session_id;
                    let badge = self.agent_badge(&row.agent);
                    let row =
                        compact_session_row(row, badge, shown == Some(session_id), now, theme, cx);
                    list.push(self.with_peek(row, session_id, now, theme, cx));
                }
                // The workspace's tooltip already shows it has nothing running (no summary).
                Row::NoSessions { .. } => {}
            }
        }
        div()
            .flex_none()
            .w(theme::rems_px(theme::COMPACT_SIDEBAR_WIDTH))
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(theme.sidebar))
            .font_family(theme.ui_font_family.clone())
            .child(header)
            .child(
                div()
                    .id("sidebar")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .px(px(space::XS))
                    .overflow_y_scroll()
                    .children(list),
            )
            .child(self.render_rail_footer(theme, cx))
    }

    /// The rail's footer: the Inbox (a click jumps to the next session that needs you), the
    /// voice input state while there is one, and the switch to the full sidebar. Read from
    /// state the shell keeps: it never asks the daemon and has no timer.
    fn render_rail_footer(&self, theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::Div {
        let waiting = self.inbox_entries().len();
        let inbox_color = if waiting > 0 {
            theme.status_needs_input
        } else {
            theme.text_muted
        };
        let inbox = div()
            .id("sidebar-inbox")
            .flex()
            .items_center()
            .h(theme::rems_px(theme::CONTROL_HEIGHT))
            .px(px(space::S))
            .rounded(px(radius::MEDIUM))
            .child(icon_svg(Icon::Inbox, theme::ICON_SIZE_SMALL, inbox_color))
            .tooltip(tooltip(theme, &inbox::label(waiting), ""))
            // Nothing to jump to while clear: no pointer, no hover, no click.
            .when(waiting > 0, |el| {
                el.pressable(Look::Row, true, theme).on_press(
                    true,
                    cx.listener(|shell, _, window, cx| {
                        shell.jump_next_inbox(window, cx);
                    }),
                )
            });
        // A hidden sidebar comes back as the rail.
        let expand = icon_button("toggle-compact-sidebar", Icon::PanelLeftOpen, theme)
            .tooltip(tooltip(
                theme,
                "Expand sidebar",
                self.keymap.label(Command::ToggleCompactSidebar),
            ))
            .on_click(cx.listener(|shell, _, window, cx| {
                shell.toggle_compact_sidebar(window, cx);
            }));
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .py(px(space::XS))
            .items_center()
            .overflow_hidden()
            .border_t(px(theme::BORDER_WIDTH))
            .border_color(gpui::rgba(theme.frame_line()))
            .text_size(font_size::META)
            .child(inbox)
            .children(self.voice_status(true, theme))
            .child(expand)
            // Behind a dialog the buttons do nothing, like the keys (`Shell::run`).
            // Only the single window of mode 1 has a sidebar: the primary one.
            .map(|el| match self.cover(self.primary_host()) {
                Cover::Clear => el,
                cover => el.relative().child(cover_layer(cover, cx)),
            })
    }

    /// Voice input (§20G): a steady dot while it records, the loading dots while it
    /// transcribes (the recording pill says the rest), or the last outcome; `None` while idle.
    /// `compact`: the rail, which has no room for the outcome text.
    pub(crate) fn voice_status(&self, compact: bool, theme: &Theme) -> Option<gpui::Div> {
        let row = || div().min_w_0().flex().items_center().gap(px(space::XS));
        match &self.voice {
            voice::State::Idle => None,
            voice::State::Recording { .. } => {
                Some(row().child(status_dot(theme.status_needs_input, false)))
            }
            voice::State::Transcribing => {
                Some(row().child(loading_dots(status::now_ms(), rgb(theme.text_muted))))
            }
            voice::State::Message(text) => {
                (!compact).then(|| row().child(notice(theme.text_muted, text.clone())))
            }
        }
    }
}

/// A workspace's first letter on a tint of its color (SPEC §10, ADR 0020); muted without one.
/// The letter is `text` (see [`Theme::avatar_colors`]); the tint carries the color.
pub(crate) fn workspace_avatar(name: &str, color: Option<u32>, theme: &Theme) -> gpui::Div {
    let color = color.unwrap_or(theme.text_muted);
    let (letter, _) = theme.avatar_colors(color, theme.sidebar);
    div()
        .flex_none()
        .size(theme::rems_px(theme::WORKSPACE_AVATAR_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::SMALL))
        .bg(theme.tint(color))
        .text_color(rgb(letter))
        .text_size(font_size::META)
        .font_weight(FontWeight(weight::SEMIBOLD))
        .child(
            name.chars()
                .next()
                .map(|c| c.to_uppercase().collect::<String>())
                .unwrap_or_default(),
        )
}

/// What the pointer does on a session's row: a click opens it, a right-click its menu, a hover
/// its peek.
pub(crate) fn session_actions(
    row: gpui::Stateful<gpui::Div>,
    session_id: Ulid,
    selected: bool,
    cx: &mut Context<'_, Shell>,
) -> gpui::Stateful<gpui::Div> {
    row.when(selected, |el| {
        el.child(record_bounds(Anchor::SessionRow(session_id), cx))
    })
    .on_press(
        true,
        cx.listener(move |shell, _, window, cx| {
            shell.open_session(session_id, window, cx);
        }),
    )
    .on_mouse_down(
        MouseButton::Right,
        cx.listener(move |shell, event: &MouseDownEvent, window, cx| {
            // Show the pane first: the menu's Rename edits the title in its tab chip, which
            // exists only for the pane on screen (same as a left click).
            shell.open_session(session_id, window, cx);
            shell.open_pane_menu(session_id, event.position, window, cx);
        }),
    )
    .on_hover(cx.listener(move |shell, hovered: &bool, window, cx| {
        shell.hover_row(session_id, *hovered, window, cx);
    }))
}

/// A workspace in the compact rail: its avatar, then `?` while a session needs input, else its
/// working count. Clicks as in the full sidebar; the tooltip has the name, summary and folder.
pub(crate) fn compact_workspace_row(
    row: WorkspaceRow,
    active: bool,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::AnyElement {
    let project_id = row.project_id;
    let color = row
        .color
        .as_deref()
        .and_then(|name| theme.workspace_color(name));
    let mark = if row.needs_input {
        let icon = sidebar::status_display(SessionState::NeedsInput).icon;
        Some((icon.to_owned(), theme.status_needs_input))
    } else {
        (row.working > 0).then(|| (row.working.to_string(), theme.text_muted))
    };
    with_pick(
        div()
            .id(SharedString::from(format!("workspace-{project_id}")))
            .h(theme::rems_px(theme::WORKSPACE_ROW_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(space::XS))
            .rounded(px(radius::CHIP)),
        active,
        theme,
    )
    .pressable_unless(active, Look::Row, theme)
    .when(active, |el| {
        el.child(record_bounds(Anchor::WorkspaceRow(project_id), cx))
    })
    .tooltip(tooltip(theme, &sidebar::workspace_tip(&row), ""))
    .on_press(
        true,
        cx.listener(move |shell, _, window, cx| {
            shell.click_workspace_row(project_id, window, cx);
        }),
    )
    .on_mouse_down(
        MouseButton::Right,
        cx.listener(move |shell, event: &MouseDownEvent, window, cx| {
            shell.open_workspace_menu(project_id, event.position, false, window, cx);
        }),
    )
    // The count of pull requests that wait sits on the avatar's corner: the rail has no room
    // beside it. The row's tooltip says what it counts.
    .child(
        div()
            .relative()
            .flex_none()
            .child(workspace_avatar(&row.name, color, theme))
            .when(row.reviews > 0, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(-px(space::XS))
                        .right(-px(space::S))
                        .child(tinted_chip(
                            row.reviews.to_string(),
                            theme.accent_text,
                            theme,
                        )),
                )
            }),
    )
    // A fixed-width slot, empty without a mark, so every avatar sits in one column.
    .child(
        div()
            .flex_none()
            .w(theme::rems_px(theme::STATUS_MARK_WIDTH))
            .flex()
            .justify_center()
            .children(mark.map(|(text, color)| {
                div()
                    .text_size(font_size::META)
                    .font_weight(FontWeight(weight::SEMIBOLD))
                    .text_color(rgb(color))
                    .child(text)
            })),
    )
    .into_any_element()
}

/// A session in the compact rail: its status mark and agent chip. Clicks as [`session_actions`];
/// the tooltip has `agent · full title` and the status in words. No hover peek (the tooltip
/// replaces it); the keyboard peek still hangs on this row.
pub(crate) fn compact_session_row(
    row: SessionRow,
    badge: sidebar::Badge,
    selected: bool,
    now: i64,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::AnyElement {
    let session_id = row.session_id;
    with_pick(
        div()
            .id(SharedString::from(format!("session-{session_id}")))
            .h(theme::rems_px(theme::SESSION_ROW_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(space::XS))
            .rounded(px(radius::CHIP)),
        selected,
        theme,
    )
    // A finish not yet viewed: tinted until the pane is focused (the rail has no bold title
    // to say it, ADR 0062).
    .when(row.unseen && !selected, |el| {
        el.bg(theme.tint(theme.status_done))
    })
    .pressable_unless(selected, Look::Row, theme)
    .when(selected, |el| {
        el.child(record_bounds(Anchor::SessionRow(session_id), cx))
    })
    .tooltip(tooltip(theme, &sidebar::session_tip(&row, now), ""))
    .on_press(
        true,
        cx.listener(move |shell, _, window, cx| {
            shell.open_session(session_id, window, cx);
        }),
    )
    .on_mouse_down(
        MouseButton::Right,
        cx.listener(move |shell, event: &MouseDownEvent, window, cx| {
            // As in `session_actions`: show the pane first (Rename edits its tab chip).
            shell.open_session(session_id, window, cx);
            shell.open_pane_menu(session_id, event.position, window, cx);
        }),
    )
    .child(mark_slot(row.mark(), theme))
    .child(agent_chip(badge, theme.text, theme))
    .into_any_element()
}

/// A sidebar row's state mark in a narrow fixed slot (empty without a mark), so agent chips
/// stay in one column without pushing the rows in: one still dot in the state's color while
/// working, else the state glyph.
fn mark_slot(mark: Option<SessionState>, theme: &Theme) -> gpui::AnyElement {
    let slot = div()
        .flex_none()
        .w(theme::rems_px(theme::SIDEBAR_MARK_WIDTH))
        .flex()
        .items_center()
        .justify_center();
    let Some(state) = mark else {
        return slot.into_any_element();
    };
    let color = sidebar::status_color(theme, state);
    if state == SessionState::Working {
        return slot.child(status_dot(color, false)).into_any_element();
    }
    slot.text_size(font_size::META)
        .text_color(rgb(color))
        .child(status::icon(state))
        .into_any_element()
}
