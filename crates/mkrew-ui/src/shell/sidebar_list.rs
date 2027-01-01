//! The full sidebar (ADR 0152): search, filter tabs, one flat list and the footer. The compact
//! rail is in `sidebar.rs`.

use chrono::TimeZone as _;
use mkrew_ui::sidebar::{RowStatus, SidebarItem, Target};
use mkrew_ui::theme::side;
use mkrew_ui::tsp::{RowChange, row_changes};
use mkrew_ui::window_mode::Cover;

use crate::*;

/// Whether each workspace ends with its Runs row and run commands. Off for now (ADR 0154).
const SHOW_RUNS: bool = false;

/// The list of the full sidebar: what it shows and where it is scrolled to.
pub(crate) struct SideList {
    state: gpui::ListState,
    keys: Vec<String>,
    items: Rc<Vec<SidebarItem>>,
    /// Scrolled into view by the next render.
    reveal: Option<Target>,
    /// The font size the rows were measured at.
    rem: Pixels,
}

impl Default for SideList {
    fn default() -> Self {
        Self {
            state: gpui::ListState::new(0, gpui::ListAlignment::Top, px(side::OVERDRAW)),
            keys: Vec::new(),
            items: Rc::default(),
            reveal: None,
            rem: Pixels::ZERO,
        }
    }
}

impl SideList {
    pub(crate) fn reveal(&mut self, target: Option<Target>) {
        self.reveal = target;
    }

    /// The pinned or unpinned workspaces of one part of the list (`open`, or collapsed) from
    /// top to bottom: a header is dragged among these.
    pub(crate) fn section(&self, pinned: bool, open: bool) -> Vec<Ulid> {
        (self.items.iter())
            .take_while(|item| !matches!(item, SidebarItem::EmptyGroup { .. }))
            .filter_map(|item| match item {
                SidebarItem::WorkspaceHeader(row) if open => Some(row),
                SidebarItem::CollapsedWorkspace(row) if !open => Some(row),
                _ => None,
            })
            .filter(|row| row.pinned == pinned)
            .map(|row| row.project_id)
            .collect()
    }

    /// Whether `session`'s row is known to be scrolled out of view.
    fn scrolled_away(&self, session: Ulid) -> bool {
        let at = self.items.iter().position(
            |item| matches!(item, SidebarItem::Session(row) if row.session_id == session),
        );
        at.is_some_and(|at| {
            self.state.item_is_above_viewport(at) == Some(true)
                || self.state.item_is_below_viewport(at) == Some(true)
        })
    }

    /// Shows `items`; rows that stay keep their place on screen.
    fn sync(&mut self, items: Vec<SidebarItem>, rem: Pixels) {
        if std::mem::replace(&mut self.rem, rem) != rem {
            self.state.remeasure();
        }
        let keys: Vec<String> = items.iter().map(SidebarItem::key).collect();
        let top = self.state.logical_scroll_top();
        for change in row_changes(&self.keys, &keys, &HashSet::new()) {
            if let RowChange::Splice { range, count } = change {
                self.state.splice(range, count);
            }
        }
        // A list at its top stays there when a row comes in above.
        if top.item_ix == 0 && top.offset_in_item == Pixels::ZERO {
            self.state.scroll_to(gpui::ListOffset::default());
        }
        self.keys = keys;
        self.items = Rc::new(items);
        let Some(target) = self.reveal.take() else {
            return;
        };
        let at = self.items.iter().position(|item| match item {
            SidebarItem::Session(row) => target == Target::Session(row.session_id),
            SidebarItem::WorkspaceHeader(row) | SidebarItem::CollapsedWorkspace(row) => {
                target == Target::Workspace(row.project_id)
            }
            _ => false,
        });
        let Some(at) = at else {
            return;
        };
        // Rows further away can have unmeasured ones before them, which count as 0 px.
        let measured = self.state.viewport_bounds().bottom() + px(side::OVERDRAW);
        if at <= self.state.logical_scroll_top().item_ix {
            // The first row of a workspace brings its header along.
            let header = at > 0 && matches!(self.items[at - 1], SidebarItem::WorkspaceHeader(_));
            self.state.scroll_to_reveal_item(at - usize::from(header));
        } else if (self.state.bounds_for_item(at)).is_some_and(|row| row.bottom() <= measured) {
            self.state.scroll_to_reveal_item(at);
        } else {
            // A few rows above it on top.
            self.state.scroll_to(gpui::ListOffset {
                item_ix: at.saturating_sub(side::REVEAL_ABOVE),
                offset_in_item: Pixels::ZERO,
            });
        }
    }
}

/// What the rows of one render share.
struct Draw {
    theme: Theme,
    now: i64,
    items: Rc<Vec<SidebarItem>>,
    /// The focused session, and the workspace whose rows list it.
    shown: Option<Ulid>,
    shown_in: Option<Ulid>,
    /// The row the keyboard is on.
    highlighted: Option<Target>,
    active: Option<Ulid>,
    filtering: bool,
}

impl Shell {
    /// The full sidebar's workspaces and sessions from top to bottom: what the keyboard walks.
    pub(crate) fn side_rows(&self, window: &Window) -> Vec<Row> {
        let rows = self.sidebar.view(&self.viewed).rows;
        (self.sidebar.place(rows, self.workspace_in(window))).rows(self.empty_workspaces_open)
    }

    /// The run commands of `project_id`, then live runs whose command left the config.
    fn run_rows(&self, project_id: Ulid) -> Vec<run::Row> {
        let mut rows = self.run_summary(project_id).rows;
        let configured = rows.len();
        for session in self.sidebar.sessions() {
            let Some(name) = mkrew_core::run::command_name(session) else {
                continue;
            };
            if session.project_id == project_id
                && session.state != SessionState::Exited
                && !rows[..configured].iter().any(|row| row.name == name)
            {
                rows.push(run::Row {
                    name: name.to_owned(),
                    state: RowState::Running(session.state),
                    session_id: Some(session.id),
                    ports: self.ports.get(session.id).to_vec(),
                });
            }
        }
        rows
    }

    pub(crate) fn render_sidebar(
        &mut self,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        // Also while the last screen is kept: the layout must not jump (it is inert then).
        let connected = self.shows_workspaces();
        let empty = self.sidebar.is_empty();
        let shown = self.focused_session(window);
        let active = self.workspace_in(window);
        let filtering = self.sidebar.filtering();
        let focused = self.filter_focus.is_focused(window);
        let view = self.sidebar.view(&self.viewed);
        let (counts, shown_in) = (view.counts, view.shown_in(shown));
        let placed = self.sidebar.place(view.rows, active);
        // Browse mode (Alt+0) shows the highlight only while the box has the keyboard.
        let highlighted = (focused || filtering)
            .then(|| {
                let rows = placed.clone().rows(self.empty_workspaces_open);
                self.sidebar.highlighted(&rows)
            })
            .flatten();
        let items = placed.items(
            self.empty_workspaces_open,
            |project_id| {
                if SHOW_RUNS {
                    self.run_rows(project_id)
                } else {
                    Vec::new()
                }
            },
            &self.folded_runs,
        );
        self.side_list.sync(items, window.rem_size());
        // The popover hangs on its row, which is not drawn once scrolled away: it would keep
        // the keyboard unseen.
        if let Some(session) = (self.peek.as_ref().map(|peek| peek.session_id))
            .filter(|session| self.side_list.scrolled_away(*session))
        {
            cx.defer_in(window, move |shell, window, cx| {
                if (shell.peek.as_ref()).is_some_and(|peek| peek.session_id == session) {
                    // The row that went sends no leave.
                    shell.peek_hover.leave(session);
                    shell.close_peek(window, cx);
                }
            });
        }

        let body = if connected && empty {
            self.side_empty(theme, cx)
        } else if filtering && self.side_list.items.is_empty() {
            message(theme, None, "No sessions match.".into(), None).into_any_element()
        } else {
            let draw = Draw {
                theme: theme.clone(),
                now,
                items: self.side_list.items.clone(),
                shown,
                shown_in,
                highlighted,
                active,
                filtering,
            };
            let shell = cx.entity().downgrade();
            gpui::list(self.side_list.state.clone(), move |index, _, cx| {
                shell
                    .update(cx, |shell, cx| shell.side_item(index, &draw, cx))
                    .unwrap_or_else(|_| div().into_any_element())
            })
            .size_full()
            .into_any_element()
        };
        let error = self.keymap_error.clone().map(|error| {
            div()
                .flex_none()
                .px(px(side::PAD))
                .pb(px(space::S))
                .child(error_note(error, theme))
        });
        div()
            .flex_none()
            .w(px(self.sidebar_width))
            .relative()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(theme.side.bg))
            .font_family(theme.ui_font_family.clone())
            .when(connected && empty, |el| {
                el.child(self.side_first_header(theme, cx))
            })
            .when(connected && !empty, |el| {
                el.child(self.side_top(focused, theme, cx))
                    .child(self.side_tabs(counts, theme, cx))
            })
            .children(error)
            .child(
                div()
                    .id("sidebar")
                    .flex_1()
                    .min_h_0()
                    .px(px(side::LIST_PAD_X))
                    .pb(px(side::LIST_PAD_BOTTOM))
                    .on_drop(cx.listener(|shell, item: &DraggedItem, window, cx| {
                        shell.drop_reordered(item, window, cx);
                    }))
                    .child(body),
            )
            .child(self.side_footer(theme, cx))
            .child(self.side_grip(theme, cx))
    }

    /// Without workspaces: the title and `+` (the empty state below offers it too).
    fn side_first_header(&self, theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::Div {
        div()
            .flex_none()
            .h(theme::rems_px(side::HEADER_HEIGHT))
            .flex()
            .items_center()
            .justify_between()
            .px(px(side::PAD))
            .child(
                div()
                    .text_size(font_size::META)
                    .font_weight(FontWeight(weight::MEDIUM))
                    .text_color(rgb(theme.text_muted))
                    .child("Workspaces"),
            )
            .child(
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
    }

    /// One sentence plus the primary action with its shortcut.
    fn side_empty(&self, theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::AnyElement {
        empty_state(theme, None, None, "No workspaces yet.".into(), None)
            .child(
                button(
                    "add-first-workspace",
                    icon_text(Icon::FolderPlus, "Add workspace", button_fg(theme, true)),
                    theme,
                    true,
                )
                .child(kbd(self.keymap.label(Command::AddWorkspace), theme, true))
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
    }

    /// The search field and the New session button.
    fn side_top(&self, focused: bool, theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::Div {
        let colors = &theme.side;
        let filter = self.sidebar.filter();
        // × while it holds text; the shortcut while it does not have the keyboard.
        let trailing = if !filter.is_empty() {
            Some(
                side_action("sidebar-filter-clear".into(), Icon::X, colors.icon, theme)
                    .tooltip(tooltip(theme, "Clear search", ""))
                    .on_press(
                        true,
                        cx.listener(|shell, _, _, cx| {
                            cx.stop_propagation();
                            shell.sidebar.filter_mut().clear();
                            cx.notify();
                        }),
                    )
                    .into_any_element(),
            )
        } else {
            (!focused).then(|| {
                side_hint(
                    self.keymap.label(Command::FocusSidebar),
                    colors.muted_text,
                    theme,
                )
                .into_any_element()
            })
        };
        let field = caret_field(
            "sidebar-filter",
            filter,
            "Search sessions",
            focused,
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
        .h(theme::rems_px(side::FIELD_HEIGHT))
        .bg(rgb(colors.field_bg))
        .when(!focused, |el| el.border_color(rgb(colors.field_border)))
        .flex()
        .items_center()
        .py_0()
        // The search mark sits in the padding before the text, the trailing slot after it.
        .pl(px(space::XXL))
        .pr(px(space::XXL))
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .left(px(side::FOOTER_PAD_X))
                .flex()
                .items_center()
                .child(icon_svg(Icon::Search, side::FIELD_ICON, colors.muted_text)),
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
        .when(focused, |el| {
            el.child(self.typing(&self.filter_focus, Self::filter_key_down, cx))
        });
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(side::TOP_GAP))
            .px(px(side::PAD))
            .pt(px(side::PAD))
            .pb(px(side::TOP_BOTTOM))
            .child(field)
            .child(
                side_button(
                    "sidebar-new-session",
                    Icon::Plus,
                    side::FIELD_HEIGHT,
                    side::FIELD_ICON,
                    theme,
                )
                .bg(rgb(colors.button_bg))
                .border(px(theme::BORDER_WIDTH))
                .border_color(rgb(colors.button_border))
                .tooltip(tooltip(
                    theme,
                    "New session",
                    self.keymap.label(Command::NewAgentTab),
                ))
                .on_press(
                    true,
                    cx.listener(|shell, _, window, cx| {
                        shell.open_new_tab(Some((SessionKind::Agent, None)), window, cx);
                    }),
                ),
            )
    }

    /// All / Working / Needs you, with their counts.
    fn side_tabs(
        &self,
        counts: sidebar::Counts,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let colors = theme.side;
        let tabs = [
            ("All", counts.all, colors.icon, sidebar::Chip::All),
            (
                "Working",
                counts.working,
                colors.status_working,
                sidebar::Chip::Working,
            ),
            (
                "Needs you",
                counts.needs_you,
                colors.status_needs,
                sidebar::Chip::NeedsYou,
            ),
        ];
        div()
            .flex_none()
            .flex()
            .mx(px(side::PAD))
            .mb(px(side::TOP_BOTTOM))
            .p(px(side::TABS_PAD))
            .rounded(px(radius::MEDIUM))
            .bg(rgb(colors.tabs_bg))
            .children(tabs.map(|(label, count, color, which)| {
                let on = self.sidebar.chip() == which;
                let color = if count == 0 { colors.icon } else { color };
                let tab = div()
                    .id(label)
                    .flex_1()
                    .min_w_0()
                    .h(theme::rems_px(side::TAB_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap(px(space::XS))
                    .rounded(px(radius::CHIP))
                    .whitespace_nowrap()
                    .text_size(theme::rems_px(side::TAB_TEXT))
                    .font_weight(FontWeight(weight::MEDIUM))
                    .text_color(rgb(if on {
                        colors.title_strong
                    } else {
                        colors.title_done
                    }))
                    .when(on, |el| el.bg(rgb(colors.tab_bg)));
                let hover = if on {
                    colors.tab_bg
                } else {
                    colors.row_selected_bg
                };
                fill_press(tab, hover, theme)
                    .on_press(
                        true,
                        cx.listener(move |shell, _, _, cx| {
                            shell.sidebar.set_chip(which);
                            cx.notify();
                        }),
                    )
                    // At a large font the label gives way and the count stays.
                    .child(div().min_w_0().truncate().child(label))
                    .child(
                        div()
                            .flex_none()
                            .text_color(rgb(color))
                            .child(count.to_string()),
                    )
            }))
    }

    /// Row `index` of the list.
    fn side_item(&self, index: usize, draw: &Draw, cx: &mut Context<'_, Self>) -> gpui::AnyElement {
        let theme = &draw.theme;
        match draw.items.get(index) {
            Some(SidebarItem::WorkspaceHeader(row)) => {
                let gap = if index > 0 { side::GROUP_GAP } else { 0.0 };
                let row = self.side_workspace(row, true, draw, cx);
                div().pt(px(gap)).child(row).into_any_element()
            }
            Some(SidebarItem::CollapsedWorkspace(row)) => self.side_workspace(row, false, draw, cx),
            Some(SidebarItem::Session(row)) => {
                // Its place among the agents or the terminals of its workspace.
                let place = draw.items[..index]
                    .iter()
                    .rev()
                    .map_while(|item| match item {
                        SidebarItem::Session(above) => Some(above),
                        _ => None,
                    })
                    .filter(|above| above.shell == row.shell)
                    .count();
                self.side_session(row, place, draw, cx)
            }
            Some(SidebarItem::Runs {
                project_id,
                count,
                folded,
            }) => self
                .side_runs(*project_id, *count, *folded, theme, cx)
                .into_any_element(),
            Some(SidebarItem::Run {
                project_id,
                index,
                row,
            }) => self.side_run(*project_id, *index, row, draw, cx),
            Some(SidebarItem::Divider) => div()
                .px(px(side::ROW_PAD))
                .py(px(side::DIVIDER_MARGIN_Y))
                .child(div().h(px(theme::BORDER_WIDTH)).bg(rgb(theme.side.divider)))
                .into_any_element(),
            Some(SidebarItem::EmptyGroup { count, open }) => {
                side_empty_group(*count, *open, theme, cx).into_any_element()
            }
            None => div().into_any_element(),
        }
    }

    /// A workspace's header: chevron, avatar, name, pin; at the right what its sessions do, or
    /// its actions while the pointer is on it. The chevron only folds; elsewhere a click shows
    /// the workspace.
    fn side_workspace(
        &self,
        row: &WorkspaceRow,
        open: bool,
        draw: &Draw,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let (theme, colors) = (&draw.theme, &draw.theme.side);
        let (project_id, pinned) = (row.project_id, row.pinned);
        let active = draw.active == Some(project_id);
        // Its selected session row already says it is the shown one.
        let picked = draw.highlighted == Some(Target::Workspace(project_id))
            || (active && draw.shown_in != Some(project_id));
        let hover = if picked {
            colors.row_selected_bg
        } else {
            colors.header_hover_bg
        };
        let group = SharedString::from(format!("workspace-{project_id}"));
        let color = (row.color.as_deref()).and_then(|name| theme.workspace_color(name));
        let actions = div()
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(side::ROW_PAD))
            .pl(px(space::XS))
            .flex()
            .items_center()
            .bg(rgb(hover))
            .invisible()
            .group_hover(group.clone(), |style| style.visible())
            .child(
                side_action(
                    format!("workspace-new-{project_id}").into(),
                    Icon::Plus,
                    colors.icon,
                    theme,
                )
                .tooltip(tooltip(theme, "New session in this workspace", ""))
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        cx.stop_propagation();
                        shell.new_agent_in(project_id, window, cx);
                    }),
                ),
            )
            .child(
                side_action(
                    format!("workspace-pin-{project_id}").into(),
                    Icon::Pin,
                    colors.icon,
                    theme,
                )
                .tooltip(tooltip(theme, if pinned { "Unpin" } else { "Pin" }, ""))
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        cx.stop_propagation();
                        shell.pin_workspace(project_id, !pinned, window, cx);
                    }),
                ),
            )
            .child(
                side_action(
                    format!("workspace-menu-{project_id}").into(),
                    Icon::Ellipsis,
                    colors.icon,
                    theme,
                )
                .tooltip(tooltip(theme, "More (or right-click the row)", ""))
                .on_press(
                    true,
                    cx.listener(move |shell, event: &gpui::ClickEvent, window, cx| {
                        cx.stop_propagation();
                        shell.open_workspace_menu(project_id, event.position(), false, window, cx);
                    }),
                ),
            );
        let line = side_line(group.clone(), side::HEADER_HEIGHT)
            .group(group.clone())
            .px(px(side::ROW_PAD))
            .when(picked, |el| el.bg(rgb(hover)));
        let line = fill_press(line, hover, theme)
            .when(picked, |el| {
                el.child(record_bounds(Anchor::WorkspaceRow(project_id), cx))
            })
            // The actions cover the chips under the pointer, so the row says the reviews.
            .tooltip(tooltip(
                theme,
                &match row.reviews {
                    0 => row.path.clone(),
                    n => format!("{}\n{}", sidebar::review_words(n), row.path),
                },
                "",
            ))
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
                fill_press(
                    div()
                        .id(SharedString::from(format!(
                            "workspace-chevron-{project_id}"
                        )))
                        .flex_none()
                        .rounded(px(radius::SMALL)),
                    colors.action_hover_bg,
                    theme,
                )
                .on_press(
                    true,
                    cx.listener(move |shell, _, _, cx| {
                        cx.stop_propagation();
                        shell.sidebar.toggle(project_id);
                        (shell.arrivals).open(("workspace", project_id), Instant::now());
                        cx.notify();
                    }),
                )
                .child(side_chevron(open, theme)),
            )
            .child(side_avatar(&row.name, color, theme))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::rems_px(side::HEADER_TEXT))
                    .font_weight(FontWeight(if open {
                        weight::SEMIBOLD
                    } else {
                        weight::MEDIUM
                    }))
                    .text_color(rgb(if open {
                        colors.name
                    } else {
                        colors.name_collapsed
                    }))
                    .child(row.name.clone()),
            )
            .when(pinned, |el| {
                el.child(icon_svg(Icon::Pin, theme::PIN_ICON_SIZE, colors.muted_text))
            })
            .child(div().flex_1())
            .child(side_chips(row, draw).group_hover(group, |style| style.invisible()))
            .child(actions)
            .into_any_element();
        // Dragging reorders the whole group: off while a filter hides workspaces, and for
        // those on the "N empty workspaces" line.
        let place = (!draw.filtering && !row.parked(active, false))
            .then(|| self.side_list.section(pinned, open))
            .and_then(|order| order.iter().position(|id| *id == project_id));
        match place {
            Some(index) => {
                let item = DraggedItem {
                    list: ReorderList::Workspaces { pinned, open },
                    index,
                    title: row.name.clone().into(),
                };
                self.reorderable(line, item, false, 0.0, theme, cx)
            }
            None => line,
        }
    }

    /// A session's row: status, pin, key, title, time; × on the shown one, else under the
    /// pointer. `place` is its index among the agents or terminals of its workspace.
    fn side_session(
        &self,
        row: &SessionRow,
        place: usize,
        draw: &Draw,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let (theme, colors) = (&draw.theme, &draw.theme.side);
        let session_id = row.session_id;
        let selected =
            draw.shown == Some(session_id) || draw.highlighted == Some(Target::Session(session_id));
        let status = row.status();
        // The status mark does not say that a row is a terminal: its shell's name does.
        let full = match &row.title {
            Some(title) if row.shell => format!("{} · {title}", row.agent),
            Some(title) => title.clone(),
            None => row.agent.clone(),
        };
        let (key, title) = match history::title_badge(&full) {
            Some((key, rest)) => (Some(key.to_owned()), rest.to_owned()),
            None => (None, full.clone()),
        };
        let color = match status {
            _ if selected => colors.title_strong,
            RowStatus::NeedsYou => colors.title_strong,
            RowStatus::Working | RowStatus::Idle => colors.title,
            RowStatus::Done => colors.title_done,
        };
        let hover = if selected {
            colors.row_selected_bg
        } else {
            colors.row_hover_bg
        };
        let id = SharedString::from(format!("session-{session_id}"));
        let close = side_action(
            format!("session-remove-{session_id}").into(),
            Icon::X,
            colors.icon,
            theme,
        )
        .tooltip(tooltip(theme, "Close: stop and remove", ""))
        .on_press(
            true,
            cx.listener(move |shell, _, window, cx| {
                // Not a click on the row (which would open the session).
                cx.stop_propagation();
                shell.remove_session(session_id, window, cx);
            }),
        );
        // One lookup, for the selected row only.
        let progress = selected.then(|| self.plans.fraction(session_id)).flatten();
        let line = side_line(id.clone(), side::ROW_HEIGHT)
            .group(id.clone())
            .pl(px(side::INDENT))
            .pr(px(side::ROW_PAD))
            .when(selected, |el| el.bg(rgb(hover)));
        let line =
            session_actions(fill_press(line, hover, theme), session_id, selected, cx)
                .child(
                    status_slot(status_icon(status, draw.now, theme))
                        .id(SharedString::from(format!("session-status-{session_id}")))
                        .role(gpui::Role::Image)
                        .aria_label(status.label())
                        .tooltip(status_tooltip(
                            theme,
                            row.state,
                            row.state_source,
                            row.state_changed_at,
                        )),
                )
                .when(row.pinned, |el| {
                    el.child(icon_svg(Icon::Pin, theme::PIN_ICON_SIZE, colors.muted_text))
                })
                .children(key.map(|key| {
                    // The color of the same keyword on a tab.
                    let color = theme.tab.keyword(&key);
                    div()
                        .flex_none()
                        .font_family(theme.terminal_font_family.clone())
                        .text_size(theme::rems_px(side::KEY_TEXT))
                        .font_weight(FontWeight(weight::MEDIUM))
                        .text_color(rgb(color))
                        .child(key)
                }))
                .child(
                    div()
                        .id(SharedString::from(format!("session-title-{session_id}")))
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .tooltip(tooltip(theme, &full, ""))
                        .child(
                            div()
                                .truncate()
                                .text_size(theme::rems_px(side::ROW_TEXT))
                                .text_color(rgb(color))
                                .when(status == RowStatus::NeedsYou, |el| {
                                    el.font_weight(FontWeight(weight::SEMIBOLD))
                                })
                                .child(title.clone()),
                        )
                        .children(progress.map(|fraction| {
                            progress_bar(fraction, theme::PLAN_ROW_BAR_HEIGHT, theme)
                        })),
                );
        let time = row.age(draw.now).map(|age| {
            div()
                .id(SharedString::from(format!("session-time-{session_id}")))
                .font_family(theme.terminal_font_family.clone())
                .text_size(theme::rems_px(side::TIME_TEXT))
                .text_color(rgb(colors.muted_text))
                .tooltip(tooltip(theme, &exact_time(row.state_changed_at), ""))
                .child(age)
        });
        let end = div()
            .relative()
            .flex_none()
            .h_full()
            .flex()
            .items_center()
            .children(time);
        let line = if selected {
            line.child(end).child(close).into_any_element()
        } else {
            // Over the end of the title: it takes no room at rest.
            let close = div()
                .absolute()
                .top_0()
                .right(relative(1.0))
                .h_full()
                .px(px(space::XS))
                .flex()
                .items_center()
                .bg(rgb(hover))
                .invisible()
                .group_hover(id, |style| style.visible())
                .child(close);
            line.child(end.child(close)).into_any_element()
        };
        let line = self.with_peek(line, session_id, draw.now, theme, cx);
        // Dragging reorders the whole group: off while a filter hides rows.
        let line = if draw.filtering {
            line
        } else {
            let group = if row.shell {
                RowGroup::Terminal
            } else {
                RowGroup::Agents
            };
            let item = DraggedItem {
                list: ReorderList::Rows(row.project_id, group),
                index: place,
                title: title.into(),
            };
            self.reorderable(line, item, false, 0.0, theme, cx)
        };
        let at = Instant::now();
        let fresh = self.arrivals.fresh(("session", session_id), at)
            || self.arrivals.fresh(("workspace", row.project_id), at);
        // Outermost: the id above it names the place, which a newer row takes.
        arrive(
            SharedString::from(format!("session-arrive-{session_id}")),
            fresh,
            div().child(line),
        )
    }

    /// The head of a workspace's run commands; folded, it still says the ports (ADR 0062).
    /// Restart all / Stop all under the pointer while anything runs.
    fn side_runs(
        &self,
        project_id: Ulid,
        count: usize,
        folded: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let colors = &theme.side;
        let summary = self.run_summary(project_id);
        let id = SharedString::from(format!("runs-{project_id}"));
        let line = side_line(id.clone(), side::ROW_HEIGHT)
            .group(id.clone())
            .pl(px(side::INDENT))
            .pr(px(side::ROW_PAD))
            .text_size(theme::rems_px(side::LINE_TEXT))
            .text_color(rgb(colors.muted_text));
        fill_press(line, colors.row_hover_bg, theme)
            .tooltip(tooltip(
                theme,
                if folded {
                    "Show the runs"
                } else {
                    "Fold the runs"
                },
                "",
            ))
            .on_press(
                true,
                cx.listener(move |shell, _, _, cx| {
                    if !shell.folded_runs.remove(&project_id) {
                        shell.folded_runs.insert(project_id);
                    }
                    cx.notify();
                }),
            )
            .child(status_slot(side_chevron(!folded, theme)))
            .child("Runs")
            .child(
                div()
                    .text_color(rgb(colors.count_text))
                    .child(count.to_string()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(theme.terminal_font_family.clone())
                    .text_size(theme::rems_px(side::TIME_TEXT))
                    .text_color(rgb(colors.status_done))
                    .children(summary.ports_text().filter(|_| folded)),
            )
            .when(summary.any_live(), |el| {
                let all = [
                    (Icon::RotateCw, "Restart all", RunAction::Restart),
                    (Icon::CircleStop, "Stop all", RunAction::Stop),
                ];
                el.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .invisible()
                        .group_hover(id, |style| style.visible())
                        .children(all.map(|(glyph, tip, action)| {
                            side_action(
                                format!("run-all-{action:?}-{project_id}").into(),
                                glyph,
                                run::action_colors(action, theme).fg,
                                theme,
                            )
                            .tooltip(tooltip(theme, tip, ""))
                            .on_press(
                                true,
                                cx.listener(move |shell, _, window, cx| {
                                    cx.stop_propagation();
                                    shell.run_action(project_id, action, None, window, cx);
                                }),
                            )
                        })),
                )
            })
    }

    /// A run command: a green dot while it runs, a hollow one when stopped, × after an exit;
    /// its ports; Restart and Stop, or Start, under the pointer. A running one opens its
    /// terminal.
    fn side_run(
        &self,
        project_id: Ulid,
        index: usize,
        row: &run::Row,
        draw: &Draw,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let (theme, colors) = (&draw.theme, &draw.theme.side);
        let running = matches!(row.state, RowState::Running(_));
        let live = row.session_id.filter(|_| running);
        let selected = live.is_some() && live == draw.shown;
        // Only configured commands can start again and have a place to move to.
        let configured = (self.sidebar.projects().iter())
            .any(|project| project.id == project_id && index < project.run_commands.len());
        let (mark, color) = match row.state {
            RowState::Running(_) => (side_dot(colors.status_done), colors.title),
            RowState::Exited => (
                icon_svg(Icon::X, side::STATUS, colors.status_failed).into_any_element(),
                colors.title_failed,
            ),
            RowState::Stopped => (side_ring(colors.status_idle), colors.title_done),
        };
        let hover = if selected {
            colors.row_selected_bg
        } else {
            colors.row_hover_bg
        };
        let id = SharedString::from(format!("run-row-{project_id}-{}", row.name));
        let controls = run::controls(live.is_some(), configured);
        let actions = controls.iter().map(|&(glyph, tip, action)| {
            let name = row.name.clone();
            side_action(
                format!("run-{action:?}-{project_id}-{name}").into(),
                glyph,
                run::action_colors(action, theme).fg,
                theme,
            )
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
            .invisible()
            .group_hover(id.clone(), |style| style.visible())
            .children(actions);
        let ports: Vec<String> = row.ports.iter().map(|port| format!(":{port}")).collect();
        let line = side_line(id.clone(), side::ROW_HEIGHT)
            .group(id)
            .pl(px(side::INDENT))
            .pr(px(side::ROW_PAD))
            .when(selected, |el| el.bg(rgb(hover)))
            .tooltip(tooltip(
                theme,
                &format!("{} · {}", row.name, run::state_text(&row.state)),
                "",
            ))
            .when_some(live, |el, session_id| {
                fill_press(el, hover, theme)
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
            .child(status_slot(mark))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(theme::rems_px(side::ROW_TEXT))
                    .text_color(rgb(if selected { colors.title_strong } else { color }))
                    .child(row.name.clone()),
            )
            .when(running && !ports.is_empty(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .font_family(theme.terminal_font_family.clone())
                        .text_size(theme::rems_px(side::TIME_TEXT))
                        .text_color(rgb(colors.status_done))
                        .child(ports.join(" ")),
                )
            })
            .child(actions)
            .into_any_element();
        if !configured {
            return line;
        }
        let item = DraggedItem {
            list: ReorderList::Rows(project_id, RowGroup::Run),
            index,
            title: row.name.clone().into(),
        };
        self.reorderable(line, item, false, 0.0, theme, cx)
    }

    /// The next session that needs you (hidden without one), voice input while there is one,
    /// and the switch to the compact rail.
    fn side_footer(&self, theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::Div {
        let colors = theme.side;
        let tint = |alpha| gpui::rgba(theme::with_alpha(colors.status_needs, alpha));
        let next = (!self.inbox_entries().is_empty()).then(|| {
            let button = div()
                .id("sidebar-next")
                .flex_1()
                .min_w_0()
                .h(theme::rems_px(side::FOOTER_BUTTON))
                .flex()
                .items_center()
                .gap(px(space::S))
                .px(px(side::FOOTER_PAD_X))
                .rounded(px(side::ROW_RADIUS))
                .bg(tint(side::FOOTER_ALPHA))
                .text_size(theme::rems_px(side::LINE_TEXT))
                .font_weight(FontWeight(weight::MEDIUM))
                .text_color(rgb(colors.needs_text));
            fill_press(
                button,
                theme::mix(colors.bg, colors.status_needs, side::FOOTER_HOVER),
                theme,
            )
            .tooltip(tooltip(
                theme,
                "Open the next session that needs you",
                self.keymap.label(Command::NextInbox),
            ))
            .on_press(
                true,
                cx.listener(|shell, _, window, cx| shell.jump_next_inbox(window, cx)),
            )
            .child(
                div()
                    .flex_none()
                    .size(theme::rems_px(side::FOOTER_DOT))
                    .rounded_full()
                    .bg(rgb(colors.status_needs)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .child("Next that needs you"),
            )
            // A long shortcut would cut the label; the tooltip has it.
            .children(
                Some(self.keymap.label(Command::NextInbox))
                    .filter(|keys| keys.chars().count() <= side::FOOTER_HINT_MAX)
                    .map(|keys| side_hint(keys, colors.needs_text, theme)),
            )
        });
        let spacer = next.is_none();
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            .px(px(side::FOOTER_PAD_X))
            .py(px(space::S))
            .border_t(px(theme::BORDER_WIDTH))
            .border_color(rgb(colors.footer_border))
            .text_size(font_size::META)
            .children(next)
            .children(self.voice_status(false, theme))
            .when(spacer, |el| el.child(div().flex_1()))
            .child(
                side_button(
                    "toggle-compact-sidebar",
                    Icon::PanelLeftClose,
                    side::FOOTER_BUTTON,
                    side::FIELD_ICON,
                    theme,
                )
                .tooltip(tooltip(
                    theme,
                    "Compact sidebar",
                    self.keymap.label(Command::ToggleCompactSidebar),
                ))
                .on_press(
                    true,
                    cx.listener(|shell, _, window, cx| shell.toggle_compact_sidebar(window, cx)),
                ),
            )
            // Behind a dialog the buttons do nothing, like the keys (`Shell::run`).
            .map(|el| match self.cover(self.primary_host()) {
                Cover::Clear => el,
                cover => el.relative().child(cover_layer(cover, cx)),
            })
    }

    /// The right edge, dragged to resize the sidebar.
    fn side_grip(&self, theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::Stateful<gpui::Div> {
        grip_hover(div().id("sidebar-grip"), theme)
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
            )
    }
}

/// `9 empty workspaces`: a click lists them below.
fn side_empty_group(
    count: usize,
    open: bool,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::Stateful<gpui::Div> {
    let line = side_line("empty-workspaces".into(), side::ROW_HEIGHT)
        .px(px(side::ROW_PAD))
        .text_size(theme::rems_px(side::LINE_TEXT))
        .font_weight(FontWeight(weight::MEDIUM))
        .text_color(rgb(theme.side.muted_text));
    fill_press(line, theme.side.header_hover_bg, theme)
        .on_press(
            true,
            cx.listener(|shell, _, _, cx| {
                shell.empty_workspaces_open = !shell.empty_workspaces_open;
                cx.notify();
            }),
        )
        .child(side_chevron(open, theme))
        .child(div().flex_1().min_w_0().truncate().child(if count == 1 {
            "1 empty workspace".to_owned()
        } else {
            format!("{count} empty workspaces")
        }))
}

/// The frame every row of the list shares. `list` does not stretch its items: full width here.
fn side_line(id: SharedString, height: f32) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .w_full()
        .h(theme::rems_px(height))
        .flex()
        .items_center()
        .gap(px(space::S))
        .rounded(px(side::ROW_RADIUS))
}

/// The pull requests that wait for your review, then how many sessions of a workspace need you
/// and work, else `idle`.
fn side_chips(row: &WorkspaceRow, draw: &Draw) -> gpui::Div {
    let colors = &draw.theme.side;
    let chip = |hue, alpha, text, mark: gpui::AnyElement, count: usize| {
        div()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .h(theme::rems_px(side::CHIP_HEIGHT))
            .px(px(side::CHIP_PAD))
            .rounded(px(radius::CARD))
            .bg(gpui::rgba(theme::with_alpha(hue, alpha)))
            .font_weight(FontWeight(weight::SEMIBOLD))
            .text_color(rgb(text))
            .child(mark)
            .child(count.to_string())
    };
    let chips = div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(space::XS))
        .text_size(theme::rems_px(side::CHIP_TEXT))
        .when(row.reviews > 0, |el| {
            let color = colors.reviews;
            el.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::XS))
                    .font_weight(FontWeight(weight::SEMIBOLD))
                    .text_color(rgb(color))
                    .child(icon_svg(Icon::GitPullRequest, side::ACTION_ICON, color))
                    .child(row.reviews.to_string()),
            )
        });
    if row.needs_you == 0 && row.working == 0 {
        return chips
            .font_weight(FontWeight(weight::MEDIUM))
            .text_color(rgb(colors.muted_text))
            .child("idle");
    }
    chips
        .when(row.needs_you > 0, |el| {
            let dot = div()
                .size(theme::rems_px(side::CHIP_DOT))
                .rounded_full()
                .bg(rgb(colors.status_needs));
            el.child(chip(
                colors.status_needs,
                side::NEEDS_ALPHA,
                colors.needs_text,
                dot.into_any_element(),
                row.needs_you,
            ))
        })
        .when(row.working > 0, |el| {
            el.child(chip(
                colors.status_working,
                side::WORKING_ALPHA,
                colors.working_text,
                spinner(side::CHIP_SPINNER, colors.status_working, draw.now),
                row.working,
            ))
        })
}

/// A workspace's first letter in its color, on a tint of it: the only place the color shows.
fn side_avatar(name: &str, color: Option<u32>, theme: &Theme) -> gpui::Div {
    let color = color.unwrap_or(theme.side.icon);
    div()
        .flex_none()
        .size(theme::rems_px(theme::WORKSPACE_AVATAR_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::TAG))
        .bg(gpui::rgba(theme::with_alpha(color, side::AVATAR_ALPHA)))
        .text_color(rgb(color))
        .text_size(theme::rems_px(side::AVATAR_TEXT))
        .font_weight(FontWeight(weight::BOLD))
        .child(
            name.chars()
                .next()
                .map(|c| c.to_uppercase().collect::<String>())
                .unwrap_or_default(),
        )
}

fn side_chevron(open: bool, theme: &Theme) -> gpui::AnyElement {
    let glyph = if open {
        Icon::ChevronDown
    } else {
        Icon::ChevronRight
    };
    icon_svg(glyph, side::CHEVRON, theme.side.muted_text).into_any_element()
}

/// The slot that keeps the icons of all rows in one column.
fn status_slot(mark: impl IntoElement) -> gpui::Div {
    div()
        .flex_none()
        .size(theme::rems_px(side::STATUS))
        .flex()
        .items_center()
        .justify_center()
        .child(mark)
}

fn status_icon(status: RowStatus, now: i64, theme: &Theme) -> gpui::AnyElement {
    let colors = &theme.side;
    match status {
        RowStatus::NeedsYou => side_dot(colors.status_needs),
        RowStatus::Working => spinner(side::STATUS, colors.status_working, now),
        RowStatus::Done => {
            icon_svg(Icon::Check, side::STATUS, colors.status_done).into_any_element()
        }
        RowStatus::Idle => side_ring(colors.status_idle),
    }
}

/// The running arc: one step per status tick, not an animation (ADR 0086, ADR 0141).
fn spinner(size: f32, color: u32, now: i64) -> gpui::AnyElement {
    let turn = gpui::percentage(status::orbit_step(now) as f32 / theme::ORBIT_STEPS as f32);
    icon_svg(Icon::LoaderCircle, size, color)
        .with_transformation(gpui::Transformation::rotate(turn))
        .into_any_element()
}

fn side_dot(color: u32) -> gpui::AnyElement {
    div()
        .size(theme::rems_px(side::STATUS_DOT))
        .rounded_full()
        .bg(rgb(color))
        .into_any_element()
}

fn side_ring(color: u32) -> gpui::AnyElement {
    div()
        .size(theme::rems_px(side::STATUS_DOT))
        .rounded_full()
        .border(theme::rems_px(side::STATUS_RING))
        .border_color(rgb(color))
        .into_any_element()
}

/// A shortcut in small mono text.
fn side_hint(keys: String, color: u32, theme: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .px(px(space::XS))
        .whitespace_nowrap()
        .font_family(theme.terminal_font_family.clone())
        .text_size(theme::rems_px(side::HINT_TEXT))
        .text_color(rgb(color))
        .child(keys)
}

/// A square icon button beside the search field or in the footer.
fn side_button(
    id: &'static str,
    glyph: Icon,
    size: f32,
    icon: f32,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let button = div()
        .id(id)
        .flex_none()
        .size(theme::rems_px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::MEDIUM));
    fill_press(button, theme.side.action_hover_bg, theme).child(icon_svg(
        glyph,
        icon,
        theme.side.icon,
    ))
}

/// An icon button inside a row.
fn side_action(
    id: SharedString,
    glyph: Icon,
    color: u32,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let button = div()
        .id(id)
        .flex_none()
        .size(theme::rems_px(side::ACTION))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::TAG));
    fill_press(button, theme.side.action_hover_bg, theme).child(icon_svg(
        glyph,
        side::ACTION_ICON,
        color,
    ))
}

/// Local date and time of Unix ms `at`.
fn exact_time(at: i64) -> String {
    (chrono::Local.timestamp_millis_opt(at).single())
        .map(|time| time.format("%Y-%m-%d %H:%M:%S").to_string())
        .unwrap_or_default()
}
