//! Sidebar (full and compact) and its footer.

use crate::*;
use mkrew_ui::window_mode::Cover;

/// Payload of a drag of the sidebar's right edge (a resize, nothing is dropped).
pub(crate) struct SidebarGrip;

/// A workspace's groups of sidebar rows; a row is dragged to a new place only inside its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum RowGroup {
    Agents,
    Terminal,
    Run,
}

impl RowGroup {
    fn label(self) -> &'static str {
        match self {
            RowGroup::Agents => "AGENTS",
            RowGroup::Terminal => "TERMINAL",
            RowGroup::Run => "RUN",
        }
    }
}

impl Shell {
    /// Workspace ids in the order the sidebar shows them (the rail keeps empty ones in place,
    /// the full sidebar draws them last): Alt+1…9 and Next/Previous workspace follow it.
    pub(crate) fn shown_workspaces(&self, host: HostId) -> Vec<Ulid> {
        let rows = self.sidebar.view(&self.viewed).rows;
        let park = !self.sidebar_layout.compact();
        self.sidebar
            .shown_workspaces(&rows, self.workspace_of(host), park)
    }

    /// The sidebar's edge was released: saves the dragged width as `[ui] sidebar_width`.
    pub(crate) fn end_sidebar_drag(&mut self, cx: &mut Context<'_, Self>) {
        if std::mem::take(&mut self.sidebar_dragging) {
            self.save_width("sidebar_width", self.sidebar_width, cx);
        }
    }

    /// The RUN group under an open workspace: a small `RUN` label, then one row per run
    /// command (green dot while running, hollow gray when stopped, red after an exit), its
    /// name and its ports in green monospace; then live runs whose command left the config. A
    /// running row opens its terminal like a session row (right-click: the pane menu) and
    /// shows ↻ Restart and a red ■ Stop on hover (a stray run: Stop only); a stopped one shows
    /// ▶ on hover. Empty without run commands.
    pub(crate) fn render_run_group(
        &self,
        project_id: Ulid,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::AnyElement> {
        let summary = self.run_summary(project_id);
        let stray = self.sidebar.sessions().iter().filter_map(|session| {
            let name = mkrew_core::run::command_name(session)?;
            (session.project_id == project_id
                && session.state != SessionState::Exited
                && !summary.rows.iter().any(|row| row.name == name))
            .then(|| run::Row {
                name: name.to_owned(),
                state: RowState::Running(session.state),
                session_id: Some(session.id),
                ports: self.ports.get(session.id).to_vec(),
            })
        });
        let rows: Vec<run::Row> = summary.rows.iter().cloned().chain(stray).collect();
        if rows.is_empty() {
            return Vec::new();
        }
        let shown = self.focused_session(window);
        let collapsed = self.collapsed_groups.contains(&(project_id, RowGroup::Run));
        let mut label =
            self.group_label(project_id, RowGroup::Run, rows.len(), collapsed, theme, cx);
        // Folded, the label still says what runs: `:8082 :5180` (ADR 0062).
        if collapsed && let Some(ports) = summary.ports_text() {
            label = label.child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(theme.terminal_font_family.clone())
                    .text_size(font_size::META)
                    .font_weight(FontWeight(weight::REGULAR))
                    .text_color(rgb(theme.status_done))
                    .child(ports),
            );
        }
        // Restart all / Stop all on hover while anything runs (not a fold: they stop the click).
        if summary.any_live() {
            let group_id = group_label_id(project_id, RowGroup::Run);
            let all: [(Icon, &'static str, RunAction); 2] = [
                (Icon::RotateCw, "Restart all", RunAction::Restart),
                (Icon::CircleStop, "Stop all", RunAction::Stop),
            ];
            label = label.child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(space::XS))
                    .opacity(opacity::HIDDEN)
                    .group_hover(group_id, |style| style.opacity(opacity::FULL))
                    .children(all.map(|(glyph, tip, action)| {
                        let colors = run::action_colors(action, theme);
                        div()
                            .id(SharedString::from(format!(
                                "run-all-{action:?}-{project_id}"
                            )))
                            .flex()
                            .items_center()
                            // No vertical padding: the label keeps its height.
                            .px(px(space::XS))
                            .rounded(px(radius::SMALL))
                            .pressable(Look::Raised, true, theme)
                            .tooltip(tooltip(theme, tip, ""))
                            .on_press(
                                true,
                                cx.listener(move |shell, _, window, cx| {
                                    cx.stop_propagation();
                                    shell.run_action(project_id, action, None, window, cx);
                                }),
                            )
                            .child(icon_svg(glyph, theme::ICON_SIZE_SMALL, colors.fg))
                    })),
            );
        }
        let label = label.into_any_element();
        if collapsed {
            return vec![label];
        }
        let configured = summary.rows.len();
        let lines = rows.into_iter().enumerate().map(|(index, row)| {
            let title = row.name.clone();
            let running = matches!(row.state, RowState::Running(_));
            let (color, hollow) = match row.state {
                RowState::Running(_) => (theme.status_done, false),
                RowState::Exited => (theme.status_exited, false),
                RowState::Stopped => (theme.status_idle, true),
            };
            let id = SharedString::from(format!("run-row-{project_id}-{}", row.name));
            let live = row.session_id.filter(|_| running);
            let selected = live.is_some() && live == shown;
            let name = row.name.clone();
            let ports: Vec<String> = row.ports.iter().map(|p| format!(":{p}")).collect();
            let controls = run::controls(live.is_some(), index < configured);
            let actions = controls.iter().map(|&(glyph, tip, action)| {
                let name = name.clone();
                let colors = run::action_colors(action, theme);
                div()
                    .id(SharedString::from(format!(
                        "run-{action:?}-{project_id}-{name}"
                    )))
                    .flex_none()
                    .flex()
                    .items_center()
                    .p(px(space::XS))
                    .rounded(px(radius::SMALL))
                    .pressable(Look::Raised, true, theme)
                    .child(icon_svg(glyph, theme::ICON_SIZE_SMALL, colors.fg))
                    .tooltip(tooltip(theme, tip, ""))
                    .on_press(
                        true,
                        cx.listener(move |shell, _, window, cx| {
                            cx.stop_propagation();
                            shell.run_action(project_id, action, Some(name.clone()), window, cx);
                        }),
                    )
            });
            let actions = div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::XS))
                .children(actions)
                // Secondary actions: shown on hover only (SPEC §14).
                .opacity(opacity::HIDDEN)
                .group_hover(id.clone(), |style| style.opacity(opacity::FULL));
            let line = with_pick(
                div()
                    .id(id.clone())
                    .group(id.clone())
                    .min_h(theme::rems_px(theme::SESSION_ROW_HEIGHT))
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .px(px(space::S))
                    .rounded(px(radius::CHIP))
                    .text_color(rgb(match (running, selected) {
                        (true, true) => theme.text,
                        (true, false) => theme.text_muted,
                        (false, _) => theme.text_subtle,
                    })),
                selected,
                theme,
            )
            .tooltip(tooltip(
                theme,
                &format!("{} — {}", row.name, run::state_text(&row.state)),
                "",
            ))
            .when_some(live, |el, session_id| {
                el.pressable_unless(selected, Look::Row, theme)
                    .on_press(
                        true,
                        cx.listener(move |shell, _, window, cx| {
                            shell.open_session(session_id, window, cx);
                        }),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |shell, event: &MouseDownEvent, window, cx| {
                            shell.open_session(session_id, window, cx);
                            shell.open_pane_menu(session_id, event.position, window, cx);
                        }),
                    )
            })
            .child(status_dot(color, hollow))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(font_size::BODY)
                    .child(row.name),
            )
            .when(running && !ports.is_empty(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .text_size(font_size::META)
                        .font_family(theme.terminal_font_family.clone())
                        .text_color(rgb(theme.status_done))
                        .child(ports.join(" ")),
                )
            })
            .child(actions)
            .into_any_element();
            // Only configured commands have a place to move to (the config order).
            if index < configured {
                let item = DraggedItem {
                    list: ReorderList::Rows(project_id, RowGroup::Run),
                    index,
                    title: title.into(),
                };
                self.reorderable(line, item, false, 0.0, theme, cx)
            } else {
                line
            }
        });
        std::iter::once(label).chain(lines).collect()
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

    /// The workspaces with nothing under them, as one line at the bottom: `3 empty workspaces ▸`
    /// with their tiny avatars; a click lists them as normal rows (click, menu, right-click).
    pub(crate) fn render_empty_workspaces(
        &self,
        rows: Vec<WorkspaceRow>,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let open = self.empty_workspaces_open;
        let count = rows.len();
        let line = div()
            .id("empty-workspaces")
            .h(theme::rems_px(theme::WORKSPACE_ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(space::S))
            .px(px(space::S))
            .rounded(px(radius::CHIP))
            .text_size(font_size::META)
            .text_color(rgb(theme.text_muted))
            .pressable(Look::Row, true, theme)
            .on_press(
                true,
                cx.listener(|shell, _, _, cx| {
                    shell.empty_workspaces_open = !shell.empty_workspaces_open;
                    cx.notify();
                }),
            )
            .child(icon_svg(
                if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                theme::ICON_SIZE_SMALL,
                theme.chevron_color(),
            ))
            .child(div().flex_1().min_w_0().truncate().child(if count == 1 {
                "1 empty workspace".to_owned()
            } else {
                format!("{count} empty workspaces")
            }))
            .when(!open, |el| {
                el.child(
                    div()
                        .flex_none()
                        .flex()
                        .gap(px(space::XS))
                        .children(rows.iter().map(|row| {
                            let color =
                                (row.color.as_deref()).and_then(|name| theme.workspace_color(name));
                            workspace_avatar(&row.name, color, theme)
                                .size(theme::rems_px(theme::WORKSPACE_AVATAR_TINY))
                        })),
                )
            });
        let listed = open.then(|| {
            rows.into_iter()
                .map(|row| workspace_row(row, false, theme, cx))
        });
        div()
            .flex()
            .flex_col()
            .child(line)
            .children(listed.into_iter().flatten())
            .into_any_element()
    }

    pub(crate) fn render_sidebar(
        &self,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        let shown = self.focused_session(window);
        // Also while the last screen is kept: the layout must not jump (it is inert then).
        let connected = self.shows_workspaces();
        let add_workspace_keys = self.keymap.label(Command::AddWorkspace);
        let view = self.sidebar.view(&self.viewed);
        let shown_in = view.shown_in(shown);
        let filter_focused = self.filter_focus.is_focused(window);
        // ↑/↓ in the filter box move it; Enter opens it (`filter_key_down`). Browse mode
        // (Alt+0) shows it only while the box has the keyboard.
        let highlighted = self
            .sidebar
            .highlighted(&view.rows)
            .filter(|_| filter_focused || self.sidebar.filtering());
        // Without workspaces: the title and `+` (the empty state below offers it too).
        let header = (connected && self.sidebar.is_empty()).then(|| {
            div()
                .flex_none()
                .h(theme::rems_px(theme::WORKSPACE_ROW_HEIGHT))
                .flex()
                .items_center()
                .justify_between()
                .px(px(space::M))
                .child(
                    div()
                        .text_size(font_size::META)
                        .font_weight(FontWeight(weight::MEDIUM))
                        .text_color(rgb(theme.text_muted))
                        .child("Workspaces"),
                )
                .child(
                    icon_button("add-workspace", Icon::Plus, theme)
                        .tooltip(tooltip(theme, "Add workspace", add_workspace_keys.clone()))
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.add_workspace(window, cx);
                        })),
                )
        });
        let controls = (connected && !self.sidebar.is_empty()).then(|| {
            let filter = self.sidebar.filter();
            // Inside the field's right padding: × while it holds text.
            let trailing = (!filter.is_empty()).then(|| {
                row_action(
                    "sidebar-filter-clear".into(),
                    icon_svg(Icon::X, theme::ICON_SIZE_SMALL, theme.text_muted),
                    theme,
                )
                .tooltip(tooltip(theme, "Clear filter", ""))
                .on_click(cx.listener(|shell, _, _, cx| {
                    cx.stop_propagation();
                    shell.sidebar.filter_mut().clear();
                    cx.notify();
                }))
                .into_any_element()
            });
            let field = caret_field(
                "sidebar-filter",
                filter,
                "Filter sessions…",
                filter_focused,
                theme,
                cx,
                |shell, caret| {
                    shell
                        .sidebar
                        .filter_mut()
                        .click(caret.at, caret.extend, caret.clicks);
                },
            )
            .flex_1()
            .min_w_0()
            .h(theme::rems_px(theme::SIDEBAR_FILTER_HEIGHT))
            .min_h(theme::rems_px(theme::SIDEBAR_FILTER_HEIGHT))
            .bg(rgb(theme.well))
            .flex()
            .items_center()
            .py_0()
            // The search mark sits in the padding before the text, the trailing slot after it.
            .relative()
            .pl(px(space::XL))
            .pr(px(space::XL))
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .left(px(space::S))
                    .flex()
                    .items_center()
                    .child(icon_svg(
                        Icon::Search,
                        theme::ICON_SIZE_SMALL,
                        theme.text_subtle,
                    )),
            )
            .children(trailing.map(|trailing| {
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right(px(space::XS))
                    .flex()
                    .items_center()
                    .child(trailing)
            }))
            // A tracked element takes the keyboard on a click.
            .track_focus(&self.filter_focus)
            .on_key_down(cx.listener(Self::filter_key_down))
            .when(filter_focused, |el| {
                el.child(self.typing(&self.filter_focus, Self::filter_key_down, cx))
            });
            // All / Working / Needs you as a segmented control; a waiting count is amber.
            let chip =
                |id: &'static str, label: &'static str, count: usize, which: sidebar::Chip| {
                    let count_color = if which == sidebar::Chip::NeedsYou && count > 0 {
                        theme.status_needs_input
                    } else {
                        theme.text_subtle
                    };
                    // The segments share the row by their content; at a large font the labels
                    // give way with an ellipsis and the counts stay.
                    segment(id, self.sidebar.chip() == which, theme)
                        .flex_auto()
                        .min_w_0()
                        .px(px(space::S))
                        .child(
                            div()
                                .min_w(px(space::XL))
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(label),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_color(rgb(count_color))
                                .child(count.to_string()),
                        )
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            shell.sidebar.set_chip(which);
                            cx.notify();
                        }))
                };
            // The All / Working / Needs you control is the top of the sidebar; the filter field
            // sits above it only while it has the keyboard or holds text (Alt+0, `/`).
            div()
                .flex_none()
                .flex()
                .flex_col()
                .when(filter_focused || !self.sidebar.filter().is_empty(), |el| {
                    el.child(
                        div()
                            .flex_none()
                            .flex()
                            .px(px(space::M))
                            .pt(px(space::S))
                            .child(field),
                    )
                })
                .child(
                    segmented(theme)
                        .mx(px(space::M))
                        .my(px(space::S))
                        .child(chip("chip-all", "All", view.counts.all, sidebar::Chip::All))
                        .child(chip(
                            "chip-working",
                            "Working",
                            view.counts.working,
                            sidebar::Chip::Working,
                        ))
                        .child(chip(
                            "chip-needs-you",
                            "Needs you",
                            view.counts.needs_you,
                            sidebar::Chip::NeedsYou,
                        )),
                )
        });
        let errors = [&self.keymap_error].map(|error| {
            error.clone().map(|error| {
                div()
                    .px(px(space::S))
                    .pb(px(space::S))
                    .child(error_note(error, theme))
            })
        });
        let body = if connected && self.sidebar.is_empty() {
            // Empty state: one sentence plus the primary action with its shortcut.
            empty_state(theme, None, None, "No workspaces yet.".into(), None)
                .child(
                    button(
                        "add-first-workspace",
                        icon_text(Icon::FolderPlus, "Add workspace", button_fg(theme, true)),
                        theme,
                        true,
                    )
                    .child(kbd(add_workspace_keys, theme, true))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.add_workspace(window, cx);
                    })),
                )
                .children((!self.target.is_machine()).then(|| {
                    secondary_button("connect-computer", "Connect to a computer…", theme).on_click(
                        cx.listener(|shell, _, window, cx| {
                            shell.open_machine_dialog(None, window, cx);
                        }),
                    )
                }))
                .into_any_element()
        } else {
            let filtering = self.sidebar.filtering();
            let card_tab = theme.card_tab();
            // As on the tabs: an agent's logo says nothing while every agent is the same.
            let mut profiles = (view.rows.iter()).filter_map(|row| match row {
                Row::Session(row) if !row.shell => Some(&row.agent),
                _ => None,
            });
            let logos = (profiles.next()).is_some_and(|first| profiles.any(|p| p != first));
            let mut list = Vec::new();
            let mut agents = Vec::new();
            let mut terminals = Vec::new();
            // The workspace being gathered: its header row (with its menu), its color and, while
            // not filtering, its drag payload.
            type Card = (gpui::AnyElement, Option<u32>, Option<DraggedItem>);
            let mut card: Option<Card> = None;
            // Index among the pinned / unpinned workspaces: hidden empty ones count too.
            let orders = [false, true].map(|pinned| self.sidebar.workspace_order(pinned));
            // Its id while it is open: its RUN group closes the rows.
            let mut open: Option<Ulid> = None;
            let mut empty = Vec::new();
            // Ends the gathered workspace as one card: header, agents (never labeled), the
            // TERMINAL group (labeled only beside agents or a RUN group), the RUN group.
            let close = |list: &mut Vec<gpui::AnyElement>,
                         card: Option<Card>,
                         agents: &mut Vec<gpui::AnyElement>,
                         terminals: &mut Vec<gpui::AnyElement>,
                         open: Option<Ulid>,
                         cx: &mut Context<'_, Self>| {
                let mut rows = std::mem::take(agents);
                let Some((header, color, item)) = card else {
                    terminals.clear();
                    return;
                };
                let shown_project = open.filter(|_| !filtering);
                let run = shown_project
                    .map(|project_id| self.render_run_group(project_id, theme, window, cx))
                    .unwrap_or_default();
                // A label (and so folding) needs the workspace's own, unfiltered rows.
                let labeled = !terminals.is_empty() && (!rows.is_empty() || !run.is_empty());
                match shown_project.filter(|_| labeled) {
                    Some(project_id) => {
                        let collapsed =
                            (self.collapsed_groups).contains(&(project_id, RowGroup::Terminal));
                        let count = terminals.len();
                        rows.push(
                            self.group_label(
                                project_id,
                                RowGroup::Terminal,
                                count,
                                collapsed,
                                theme,
                                cx,
                            )
                            .into_any_element(),
                        );
                        if collapsed {
                            terminals.clear();
                        } else {
                            rows.append(terminals);
                        }
                    }
                    None => rows.append(terminals),
                }
                rows.extend(run);
                let card = workspace_card(header, color, rows, theme);
                list.push(match item {
                    Some(item) => self.reorderable(card, item, false, space::S, theme, cx),
                    None => card,
                });
            };
            for row in view.rows {
                match row {
                    Row::Workspace(row) => {
                        close(
                            &mut list,
                            card.take(),
                            &mut agents,
                            &mut terminals,
                            open.take(),
                            cx,
                        );
                        let (project_id, active) = (
                            row.project_id,
                            self.workspace_in(window) == Some(row.project_id),
                        );
                        // Its selected session row already says it is the shown one.
                        let highlight = (active && shown_in != Some(project_id))
                            || highlighted == Some(sidebar::Target::Workspace(project_id));
                        // Nothing to show under it: on the "N empty workspaces" line instead
                        // (the shown and pinned ones stay in place).
                        if row.parked(active, filtering) {
                            empty.push(row);
                            continue;
                        }
                        open = row.expanded.then_some(project_id);
                        let color =
                            (row.color.as_deref()).and_then(|name| theme.workspace_color(name));
                        let pinned = row.pinned;
                        // Dragging reorders the whole group: off while a filter hides cards.
                        let item = (orders[usize::from(pinned)].iter())
                            .position(|id| *id == project_id)
                            .filter(|_| !filtering)
                            .map(|index| DraggedItem {
                                list: ReorderList::Workspaces(pinned),
                                index,
                                title: row.name.clone().into(),
                            });
                        let header = workspace_row(row, highlight, theme, cx);
                        card = Some((header, color, item));
                    }
                    Row::Session(row) => {
                        let (selected, session_id) = (
                            shown == Some(row.session_id)
                                || highlighted == Some(sidebar::Target::Session(row.session_id)),
                            row.session_id,
                        );
                        let project_of_row = row.project_id;
                        let (group, rows_of) = if row.shell {
                            (RowGroup::Terminal, &mut terminals)
                        } else {
                            (RowGroup::Agents, &mut agents)
                        };
                        let item = DraggedItem {
                            list: ReorderList::Rows(row.project_id, group),
                            index: rows_of.len(),
                            title: row
                                .title
                                .clone()
                                .unwrap_or_else(|| row.agent.clone())
                                .into(),
                        };
                        // One lookup, for the selected row only.
                        let progress = selected.then(|| self.plans.fraction(session_id)).flatten();
                        let badge = self.agent_badge(&row.agent);
                        // Agent rows are pills, apart from each other like tabs.
                        let gap = if row.shell { 0.0 } else { space::XS };
                        let row = if row.shell {
                            shell_row(row, badge, selected, progress, theme, cx)
                        } else {
                            let badge = (logos || row.tab_status().is_none()).then_some(badge);
                            agent_row(row, badge, selected, progress, now, &card_tab, theme, cx)
                        };
                        let at = Instant::now();
                        let fresh = self.arrivals.fresh(("session", session_id), at)
                            || self.arrivals.fresh(("workspace", project_of_row), at);
                        let row = self.with_peek(row, session_id, now, theme, cx);
                        // Dragging reorders the whole group: off while a filter hides rows.
                        let row = if filtering {
                            row
                        } else {
                            self.reorderable(row, item, false, gap, theme, cx)
                        };
                        // Outermost: the id above it names the place, which a newer row takes.
                        rows_of.push(arrive(
                            SharedString::from(format!("session-arrive-{session_id}")),
                            fresh,
                            div().pt(px(gap)).child(row),
                        ));
                    }
                    // Hide what's empty: an open workspace without sessions shows nothing.
                    Row::NoSessions { .. } => {}
                }
            }
            close(
                &mut list,
                card.take(),
                &mut agents,
                &mut terminals,
                open,
                cx,
            );
            if !empty.is_empty() {
                list.push(self.render_empty_workspaces(empty, theme, cx));
            }
            if list.is_empty() && filtering {
                // A query or chip that nothing matches.
                list.push(
                    message(theme, None, "No sessions match.".into(), None).into_any_element(),
                );
            }
            // Cards apart from each other and from the sidebar edges.
            div()
                .flex()
                .flex_col()
                .gap(px(space::S))
                .p(px(space::S))
                .children(list)
                .into_any_element()
        };
        let grip = grip_hover(div().id("sidebar-grip"), theme)
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .w(px(theme::GRIP_WIDTH))
            .cursor(CursorStyle::ResizeLeftRight)
            .on_drag(SidebarGrip, |_, _, _, cx| cx.new(|_| EmptyView))
            .on_drag_move(
                cx.listener(|shell, event: &DragMoveEvent<SidebarGrip>, window, cx| {
                    cx.set_active_drag_cursor_style(CursorStyle::ResizeLeftRight, window);
                    shell.sidebar_width = sidebar::width_from_pointer(
                        f32::from(window.viewport_size().width),
                        f32::from(event.event.position.x),
                    );
                    shell.sidebar_dragging = true;
                    cx.notify();
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|shell, _, _, cx| shell.end_sidebar_drag(cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|shell, _, _, cx| shell.end_sidebar_drag(cx)),
            );
        // The header and the filter stay in view; the workspace list scrolls below them.
        div()
            .flex_none()
            .w(px(self.sidebar_width))
            .relative()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(theme.sidebar))
            .font_family(theme.ui_font_family.clone())
            .children(header)
            .children(controls)
            .child(
                div()
                    .id("sidebar")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .on_drop(cx.listener(|shell, item: &DraggedItem, window, cx| {
                        shell.drop_reordered(item, window, cx);
                    }))
                    .children(errors.into_iter().flatten())
                    .child(body),
            )
            .child(self.render_sidebar_footer(false, theme, cx))
            .child(grip)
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
            .child(self.render_sidebar_footer(true, theme, cx))
    }

    /// The sidebar's footer (was the status bar's left part): the Inbox state (`Inbox clear`,
    /// or amber `2 need you`, a click jumps to the next), the voice input state while there is
    /// one, and the compact toggle. The rail shows the same as icons, stacked. Read from state
    /// the shell keeps: it never asks the daemon and has no timer.
    pub(crate) fn render_sidebar_footer(
        &self,
        compact: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let waiting = self.inbox_entries().len();
        let inbox_color = if waiting > 0 {
            theme.status_needs_input
        } else {
            theme.text_muted
        };
        let inbox = div()
            .id("sidebar-inbox")
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(space::S))
            .h(theme::rems_px(theme::CONTROL_HEIGHT))
            .px(px(space::S))
            .rounded(px(radius::MEDIUM))
            .text_color(rgb(inbox_color))
            .child(icon_svg(Icon::Inbox, theme::ICON_SIZE_SMALL, inbox_color))
            .when(!compact, |el| {
                el.child(div().truncate().child(inbox::label(waiting)))
            })
            .when(compact, |el| {
                el.tooltip(tooltip(theme, &inbox::label(waiting), ""))
            })
            // Nothing to jump to while clear: no pointer, no hover, no click.
            .when(waiting > 0, |el| {
                el.pressable(Look::Row, true, theme)
                    .when(!compact, |el| {
                        el.tooltip(tooltip(
                            theme,
                            "Jump to next item needing attention",
                            self.keymap.label(Command::NextInbox),
                        ))
                    })
                    .on_press(
                        true,
                        cx.listener(|shell, _, window, cx| {
                            shell.jump_next_inbox(window, cx);
                        }),
                    )
            });
        // Full width ↔ compact rail (a hidden sidebar comes back as the rail).
        let compact_toggle = icon_button(
            "toggle-compact-sidebar",
            if compact {
                Icon::PanelLeftOpen
            } else {
                Icon::PanelLeftClose
            },
            theme,
        )
        .tooltip(tooltip(
            theme,
            if compact {
                "Expand sidebar"
            } else {
                "Compact sidebar"
            },
            self.keymap.label(Command::ToggleCompactSidebar),
        ))
        .on_click(cx.listener(|shell, _, window, cx| {
            shell.toggle_compact_sidebar(window, cx);
        }));
        div()
            .flex_none()
            .flex()
            .when(compact, |el| {
                el.flex_col().gap(px(space::XS)).py(px(space::XS))
            })
            .when(!compact, |el| {
                el.min_h(theme::rems_px(theme::SIDEBAR_FOOTER_HEIGHT))
                    .gap(px(space::S))
                    .px(px(space::S))
                    .py(px(space::XS))
            })
            .items_center()
            .overflow_hidden()
            .border_t(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .text_size(font_size::META)
            .child(inbox)
            .children(self.voice_status(compact, theme))
            .when(!compact, |el| el.child(div().flex_1()))
            .child(compact_toggle)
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

    /// A group label under a workspace (`⌄ TERMINAL 2`, `› RUN 2` while folded): a fold chevron,
    /// small muted caps and the row count, with room above to set the groups apart. A click
    /// folds the group to this line. Its hover group is [`group_label_id`].
    pub(crate) fn group_label(
        &self,
        project_id: Ulid,
        group: RowGroup,
        count: usize,
        collapsed: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let id = group_label_id(project_id, group);
        div()
            .id(id.clone())
            .group(id)
            .flex()
            .items_center()
            .gap(px(space::XS))
            .mt(px(space::S))
            .px(px(space::S))
            .py(px(space::XS))
            .rounded(px(radius::CHIP))
            .pressable(Look::Row, true, theme)
            .text_size(font_size::OVERLINE)
            .font_weight(FontWeight(weight::SEMIBOLD))
            .text_color(rgb(theme.text_subtle))
            .tooltip(tooltip(
                theme,
                if collapsed {
                    "Show this group"
                } else {
                    "Fold this group"
                },
                "",
            ))
            .on_press(
                true,
                cx.listener(move |shell, _, _, cx| {
                    let key = (project_id, group);
                    if !shell.collapsed_groups.remove(&key) {
                        shell.collapsed_groups.insert(key);
                    }
                    cx.notify();
                }),
            )
            .child(icon_svg(
                if collapsed {
                    Icon::ChevronRight
                } else {
                    Icon::ChevronDown
                },
                theme::GROUP_CHEVRON_SIZE,
                theme.chevron_color(),
            ))
            .child(group.label())
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight(weight::REGULAR))
                    .text_color(rgb(theme.chevron_color()))
                    .child(count.to_string()),
            )
    }
}

/// The element id and hover group of a [`Shell::group_label`].
fn group_label_id(project_id: Ulid, group: RowGroup) -> SharedString {
    SharedString::from(format!("group-{project_id}-{group:?}"))
}

/// A workspace header row (the top of its card, ADR 0062): chevron, avatar, bold name, pin; on
/// the right its status: a
/// `● 1 working` pill (pulsing dot) while an agent works, else a muted `2 idle`, plus an amber
/// `? 1` while one needs you; the ⋯ menu on hover. Tooltip: the folder. A click on the chevron
/// only expands / collapses the row; elsewhere it shows the workspace.
pub(crate) fn workspace_row(
    row: WorkspaceRow,
    active: bool,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::AnyElement {
    let project_id = row.project_id;
    let group = SharedString::from(format!("workspace-{project_id}"));
    let color = row
        .color
        .as_deref()
        .and_then(|name| theme.workspace_color(name));
    let status = if row.working > 0 {
        Some(status_pill(
            format!("{} working", row.working),
            theme.status_working,
            false,
            theme.accent_text,
            rgb(theme.accent_bg),
        ))
    } else {
        (row.idle > 0).then(|| {
            div()
                .flex_none()
                .text_size(font_size::META)
                .text_color(rgb(theme.text_muted))
                .child(format!("{} idle", row.idle))
        })
    };
    with_pick(
        div()
            .id(group.clone())
            .group(group.clone())
            .h(theme::rems_px(theme::WORKSPACE_ROW_HEIGHT))
            .flex()
            .items_center()
            .gap(px(space::S))
            .px(px(space::S))
            .rounded(px(radius::CHIP)),
        active,
        theme,
    )
    .pressable_unless(active, Look::Row, theme)
    .when(active, |el| {
        el.child(record_bounds(Anchor::WorkspaceRow(project_id), cx))
    })
    .tooltip(tooltip(theme, &row.path, ""))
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
    .child(
        div()
            .id(SharedString::from(format!(
                "workspace-chevron-{project_id}"
            )))
            .flex_none()
            .flex()
            .items_center()
            .rounded(px(radius::SMALL))
            .pressable(Look::Raised, true, theme)
            .on_press(
                true,
                cx.listener(move |shell, _, _, cx| {
                    // Only expands / collapses: not a click on the row (which shows it).
                    cx.stop_propagation();
                    shell.sidebar.toggle(project_id);
                    (shell.arrivals).open(("workspace", project_id), Instant::now());
                    cx.notify();
                }),
            )
            .child(icon_svg(
                if row.expanded {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                theme::ICON_SIZE_SMALL,
                theme.chevron_color(),
            )),
    )
    .child(workspace_avatar(&row.name, color, theme))
    .child(
        div()
            .flex_1()
            .min_w_0()
            .truncate()
            .text_size(font_size::BODY)
            .font_weight(FontWeight(weight::SEMIBOLD))
            .text_color(rgb(theme.text))
            .child(row.name),
    )
    .when(row.pinned, |el| el.child(pin_mark(theme)))
    .children(status)
    .when(row.reviews > 0, |el| {
        let words = sidebar::review_words(row.reviews);
        el.child(
            div()
                .id(SharedString::from(format!(
                    "workspace-reviews-{project_id}"
                )))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::XS))
                .text_size(font_size::META)
                .text_color(rgb(theme.accent_text))
                .tooltip(tooltip(theme, &words, ""))
                .child(icon_svg(
                    Icon::GitPullRequest,
                    theme::ICON_SIZE_SMALL,
                    theme.accent_text,
                ))
                .child(row.reviews.to_string()),
        )
    })
    .when(row.asking > 0, |el| {
        el.child(
            div()
                .flex_none()
                .text_size(font_size::META)
                .font_weight(FontWeight(weight::SEMIBOLD))
                .text_color(rgb(theme.status_needs_input))
                .child(format!(
                    "{} {}",
                    sidebar::status_display(SessionState::NeedsInput).icon,
                    row.asking
                )),
        )
    })
    .child(
        row_action(
            SharedString::from(format!("workspace-menu-{project_id}")),
            icon_svg(Icon::Ellipsis, theme::ICON_SIZE_SMALL, theme.text_muted),
            theme,
        )
        // Shown on hover (SPEC §14 progressive disclosure); right-click opens it too.
        .opacity(opacity::HIDDEN)
        .group_hover(group, |style| style.opacity(opacity::FULL))
        .tooltip(tooltip(
            theme,
            "Workspace menu (or right-click the row)",
            "",
        ))
        .on_click(
            cx.listener(move |shell, event: &gpui::ClickEvent, window, cx| {
                // Not a click on the row (which would collapse it).
                cx.stop_propagation();
                shell.open_workspace_menu(project_id, event.position(), false, window, cx);
            }),
        ),
    )
    .into_any_element()
}

/// A workspace as one card (ADR 0062): its header row, then its rows indented under it. A
/// colored workspace gets a thin stripe of its color along the card's left edge; a collapsed
/// one is just the header.
fn workspace_card(
    header: gpui::AnyElement,
    color: Option<u32>,
    rows: Vec<gpui::AnyElement>,
    theme: &Theme,
) -> gpui::AnyElement {
    div()
        .relative()
        .flex()
        .flex_col()
        .p(px(space::XS))
        .rounded(px(radius::CARD))
        .bg(rgb(theme.card))
        .children(color.map(|color| {
            div()
                .absolute()
                .left_0()
                .top(px(space::S))
                .bottom(px(space::S))
                .w(px(theme::WORKSPACE_STRIPE_WIDTH))
                .rounded(px(radius::SMALL))
                .bg(rgb(color))
        }))
        .child(header)
        .when(!rows.is_empty(), |el| {
            el.child(div().pl(px(space::L)).flex().flex_col().children(rows))
        })
        .into_any_element()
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

/// An agent's row, in the look of a tab of the title bar (ADR 0141): the status icon (its hover
/// gives the status in words), the agent's logo (`badge`, `None` while it says nothing), pin,
/// keyword, title and time; × as on a tab. `card_tab` is [`Theme::card_tab`], `progress` the plan
/// bar of the selected row, under the name line.
#[allow(clippy::too_many_arguments)]
fn agent_row(
    row: SessionRow,
    badge: Option<sidebar::Badge>,
    selected: bool,
    progress: Option<f32>,
    now: i64,
    (colors, active): &(theme::TabColors, u32),
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::AnyElement {
    let session_id = row.session_id;
    let name = row.title.as_deref().unwrap_or(&row.agent);
    let (keyword, name) = match history::title_badge(name) {
        Some((keyword, rest)) => (Some(keyword), rest),
        None => (None, name),
    };
    let row_id = SharedString::from(format!("session-{session_id}"));
    let close = tab_control(
        SharedString::from(format!("session-remove-{session_id}")),
        Icon::X,
        (theme::TAB_CLOSE_SIZE, theme::TAB_CLOSE_ICON),
        colors,
        theme,
    )
    .tooltip(tooltip(theme, "Remove from the sidebar", ""))
    .on_click(cx.listener(move |shell, _, window, cx| {
        // Not a click on the row (which would open the session).
        cx.stop_propagation();
        shell.remove_session(session_id, window, cx);
    }));
    // Always on the selected row, on hover for the others.
    let close = if selected {
        close.into_any_element()
    } else {
        tab_close_slot(row_id.clone(), close, colors).into_any_element()
    };
    let frame = div()
        .id(row_id.clone())
        .group(row_id)
        .relative()
        .min_h(theme::rems_px(theme::TAB_CHIP_HEIGHT))
        .flex()
        .items_center()
        .gap(px(space::S))
        .pl(px(theme::TAB_PADDING))
        .pr(px(if selected {
            theme::TAB_PADDING_CLOSE
        } else {
            theme::TAB_PADDING
        }))
        .when(progress.is_some(), |el| el.py(px(space::XS)));
    let frame = tab_look(frame, selected, colors, *active, theme)
        // Finished and not viewed: the icon alone looks like a viewed one's.
        .when(row.unseen, |el| {
            el.text_color(rgb(colors.title_active))
                .font_weight(FontWeight(weight::SEMIBOLD))
        });
    session_actions(frame, session_id, selected, cx)
        .child(
            div()
                .id(SharedString::from(format!("session-status-{session_id}")))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::S))
                .tooltip(status_tooltip(
                    theme,
                    row.state,
                    row.state_source,
                    row.state_changed_at,
                ))
                .children(row.tab_status().map(|state| {
                    tab_status_mark(
                        SharedString::from(format!("session-mark-{session_id}")),
                        state,
                        now,
                        colors,
                    )
                }))
                .children(badge.map(|badge| tab_agent_icon(badge, colors.control))),
        )
        .when(row.pinned, |el| el.child(pin_mark(theme)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S))
                        .children(keyword.map(|keyword| tab_keyword(keyword, colors, theme)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                // See `TEXT_LIFT`: the name reads centered in the pill.
                                .pb(px(theme::TEXT_LIFT * 2.0))
                                .truncate()
                                .child(name.to_owned()),
                        ),
                )
                .children(
                    progress
                        .map(|fraction| progress_bar(fraction, theme::PLAN_ROW_BAR_HEIGHT, theme)),
                ),
        )
        .children(row.time_text(now).map(|time| {
            div()
                .flex_none()
                .text_size(font_size::META)
                .font_weight(FontWeight(weight::REGULAR))
                .text_color(rgb(colors.title))
                .child(time)
        }))
        .child(close)
        .into_any_element()
}

/// What the pointer does on a session's row: a click opens it, a right-click its menu, a hover
/// its peek.
fn session_actions(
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

/// A terminal's row: the shell's chip (its hover gives the status in words), `powershell · title`
/// (the chip does not say which shell; ellipsized), the glyph of a waiting or finished one, and ×
/// on hover. The selected row has the accent tint and bar (`with_pick`).
fn shell_row(
    row: SessionRow,
    badge: sidebar::Badge,
    selected: bool,
    progress: Option<f32>,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::AnyElement {
    let session_id = row.session_id;
    let unseen = row.unseen;
    let mark = row.mark();
    let name = match &row.title {
        Some(title) => format!("{} · {title}", row.agent),
        None => row.agent.clone(),
    };
    let row_id = SharedString::from(format!("session-{session_id}"));
    let frame = div()
        .id(row_id.clone())
        .group(row_id.clone())
        .min_h(theme::rems_px(theme::SESSION_ROW_HEIGHT))
        .flex()
        .items_center()
        .gap(px(space::S))
        .px(px(space::S))
        .when(progress.is_some(), |el| el.py(px(space::XS)))
        .rounded(px(radius::CHIP))
        // `Look::Row` lifts this label to `text` on hover.
        .text_color(rgb(if selected || unseen {
            theme.text
        } else {
            theme.text_muted
        }));
    // The selected row is picked, not disabled: the pointer, no hover fill.
    let frame = with_pick(frame, selected, theme).pressable_unless(selected, Look::Row, theme);
    session_actions(frame, session_id, selected, cx)
        .child(
            // The glyph says what runs; its hover says the state in words and when it changed.
            div()
                .id(SharedString::from(format!("session-status-{session_id}")))
                .flex_none()
                .tooltip(status_tooltip(
                    theme,
                    row.state,
                    row.state_source,
                    row.state_changed_at,
                ))
                .child(agent_chip(badge, theme.text, theme)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .text_size(font_size::BODY)
                        .when(selected || unseen, |el| {
                            el.font_weight(FontWeight(if unseen {
                                weight::SEMIBOLD
                            } else {
                                weight::MEDIUM
                            }))
                        })
                        .child(name),
                )
                .children(
                    progress
                        .map(|fraction| progress_bar(fraction, theme::PLAN_ROW_BAR_HEIGHT, theme)),
                ),
        )
        .when(row.pinned, |el| {
            el.child(
                icon_svg(Icon::Pin, theme::PIN_ICON_SIZE, theme.text_muted)
                    .id(SharedString::from(format!("session-pin-{session_id}")))
                    .tooltip(tooltip(theme, "Pinned", "")),
            )
        })
        .children(mark.map(|state| {
            div()
                .flex_none()
                .text_size(font_size::META)
                .text_color(rgb(sidebar::status_color(theme, state)))
                .child(status::icon(state))
        }))
        .child(
            row_action(
                SharedString::from(format!("session-remove-{session_id}")),
                icon_svg(Icon::X, theme::ICON_SIZE_SMALL, theme.text_muted),
                theme,
            )
            // Shown on hover (SPEC §14 progressive disclosure).
            .opacity(opacity::HIDDEN)
            .group_hover(row_id.clone(), |style| style.opacity(opacity::FULL))
            .tooltip(tooltip(theme, "Remove from the sidebar", ""))
            .on_click(cx.listener(move |shell, _, window, cx| {
                // Not a click on the row (which would open the session).
                cx.stop_propagation();
                shell.remove_session(session_id, window, cx);
            })),
        )
        .into_any_element()
}

/// A workspace in the compact rail: its avatar, then `?` while a session needs input, else its
/// working count. Clicks as [`workspace_row`]; the tooltip has the name, summary and folder.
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
