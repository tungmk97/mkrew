//! Tab groups on the strip (SPEC §10, ADR 0140): the label, its menu and what they do. Which
//! tab goes where is decided in `mkrew_ui::tabs`.

use crate::*;

/// The group's color; gray without one.
pub(crate) fn group_color(group: &TabGroup, theme: &Theme) -> u32 {
    (group.color.as_deref())
        .and_then(|name| theme.workspace_color(name))
        .unwrap_or(theme.text_subtle)
}

/// The line under a tab of a group. It starts in the gap before the tab, so a group's line has
/// no holes.
pub(crate) fn group_line(color: u32) -> gpui::Div {
    div()
        .absolute()
        .left(px(-space::XS - theme::BORDER_WIDTH))
        .right(px(-theme::BORDER_WIDTH))
        .bottom(px(-space::XS))
        .h(px(theme::TAB_GROUP_LINE))
        .bg(rgb(color))
}

impl Shell {
    /// The label before a group's tabs: a dot in its color and its name. Collapsed, also how
    /// many tabs it has and the most urgent state among the hidden ones. `None` while every tab
    /// of the group is in another window. `index`: its place in `Tabs::strip`.
    pub(crate) fn render_group_label(
        &self,
        project_id: Ulid,
        tabs: &Tabs,
        group: &TabGroup,
        index: usize,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::AnyElement> {
        let id = group.id;
        let here: Vec<&Tab> = (tabs.group_tabs(id).into_iter())
            .filter(|tab_id| !self.is_detached_tab(project_id, *tab_id))
            .filter_map(|tab_id| tabs.tab(tab_id))
            .collect();
        if here.is_empty() {
            return None;
        }
        if let Some(renaming) = (self.renaming.as_ref())
            .filter(|r| matches!(r.target, RenameTarget::Group(_, renamed) if renamed == id))
        {
            return Some(self.render_rename(&renaming.draft, theme, cx));
        }
        let status = most_urgent(
            (here.iter())
                .filter(|tab| tabs.folded(tab))
                .filter_map(|tab| tab_icons(tab, self.sidebar.sessions(), &self.viewed).status),
        );
        let (mark, words) = match status {
            Some(TabStatus::NeedsInput) => (
                Some(
                    icon_svg(Icon::Bell, theme::TAB_ICON_SIZE, theme.status_needs_input)
                        .into_any_element(),
                ),
                ", needs input",
            ),
            Some(TabStatus::Finished(_)) => (
                Some(
                    icon_svg(Icon::CircleCheck, theme::TAB_ICON_SIZE, theme.status_done)
                        .into_any_element(),
                ),
                ", finished, not viewed yet",
            ),
            Some(TabStatus::Failed) => (
                Some(
                    icon_svg(Icon::X, theme::TAB_ICON_SIZE, theme.status_exited).into_any_element(),
                ),
                ", failed",
            ),
            Some(TabStatus::Working) => (
                Some(status_dot(theme.status_working, false).into_any_element()),
                ", working",
            ),
            Some(TabStatus::Done | TabStatus::Idle) | None => (None, ""),
        };
        let count = here.len();
        let name = if group.name.is_empty() {
            "Unnamed group"
        } else {
            &group.name
        };
        let tip = format!(
            "{name}\n{count} {}{words}",
            if count == 1 { "tab" } else { "tabs" }
        );
        let color = group_color(group, theme);
        let (fg, fill) = theme.avatar_colors(color, theme.chrome);
        let label = div()
            .id(SharedString::from(format!("tab-group-{id}")))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .h(theme::rems_px(theme::TAB_CHIP_HEIGHT))
            .px(px(space::S))
            .rounded(px(radius::MEDIUM))
            .bg(rgb(fill))
            .text_size(font_size::META)
            .font_weight(FontWeight(weight::MEDIUM))
            .text_color(rgb(fg))
            .pressable_on(Look::Chip, fill, theme)
            .on_press(
                true,
                cx.listener(move |shell, _, window, cx| {
                    shell.toggle_tab_group(project_id, id, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |shell, event: &MouseDownEvent, window, cx| {
                    shell.open_group_menu(project_id, id, event.position, window, cx);
                }),
            )
            .tooltip(tooltip(theme, &tip, ""))
            .child(status_dot(color, false))
            .when(!group.name.is_empty(), |el| {
                el.child(
                    div()
                        .max_w(theme::rems_px(theme::TITLE_CHIP_MAX_WIDTH))
                        .pb(px(theme::TEXT_LIFT * 2.0))
                        .truncate()
                        .child(group.name.clone()),
                )
            })
            .when(group.collapsed, |el| {
                el.child(
                    div()
                        .pb(px(theme::TEXT_LIFT * 2.0))
                        .text_color(rgb(theme.text_muted))
                        .child(count.to_string()),
                )
            })
            .children(mark);
        let item = DraggedItem {
            list: ReorderList::Tabs(project_id, false),
            index,
            title: name.to_owned().into(),
        };
        Some(self.reorderable(label.into_any_element(), item, true, space::XS, theme, cx))
    }

    /// Changes a group on every tab of it, at once and in the daemon.
    pub(crate) fn edit_tab_group(
        &mut self,
        project_id: Ulid,
        group: Ulid,
        change: impl Fn(&mut TabGroup),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let params = (self.tabs.get(&project_id)).and_then(|tabs| tabs.edit_group(group, change));
        if let Some(params) = params {
            self.arrange_tabs(params, "Cannot change the group", window, cx);
        }
    }

    pub(crate) fn toggle_tab_group(
        &mut self,
        project_id: Ulid,
        group: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let flip = |group: &mut TabGroup| group.collapsed = !group.collapsed;
        self.edit_tab_group(project_id, group, flip, window, cx);
    }

    pub(crate) fn open_group_menu(
        &mut self,
        project_id: Ulid,
        group: Ulid,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.begin_menu(window, cx);
        self.group_menu = Some(GroupMenu {
            project_id,
            group,
            position,
        });
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    /// The group menu; `None` once the group is gone.
    pub(crate) fn group_menu_rows(&self, menu: GroupMenu) -> Option<Rows> {
        let GroupMenu {
            project_id, group, ..
        } = menu;
        let tabs = self.tabs.get(&project_id)?;
        let held = (tabs.groups().into_iter()).find(|held| held.id == group)?;
        Some(vec![
            MenuItem::new(
                "Rename",
                act(move |shell, window, cx| {
                    shell.start_group_rename(project_id, group, window, cx);
                }),
            )
            .row(),
            MenuItem::new(
                if held.collapsed { "Expand" } else { "Collapse" },
                act(move |shell, window, cx| {
                    shell.toggle_tab_group(project_id, group, window, cx);
                }),
            )
            .row(),
            MenuRow::Separator,
            MenuRow::Heading("Change color".into()),
            MenuRow::swatches(
                held.color.as_deref(),
                act_swatch(move |shell, color, window, cx| {
                    let recolor = |group: &mut TabGroup| group.color = color.map(str::to_owned);
                    shell.edit_tab_group(project_id, group, recolor, window, cx);
                }),
            ),
            MenuRow::Separator,
            MenuItem::new(
                "Ungroup",
                act(move |shell, window, cx| {
                    let params = (shell.tabs.get(&project_id)).and_then(|tabs| tabs.ungroup(group));
                    if let Some(params) = params {
                        shell.arrange_tabs(params, "Cannot ungroup the tabs", window, cx);
                    }
                }),
            )
            .row(),
            MenuItem::new(
                "Close group",
                act(move |shell, window, cx| {
                    shell.close_tab_group(project_id, group, window, cx);
                }),
            )
            .row(),
        ])
    }

    pub(crate) fn render_group_menu(
        &self,
        menu: GroupMenu,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::AnyElement> {
        Some(render_menu(
            self.menu_state(),
            "group-menu",
            self.group_menu_rows(menu)?,
            None,
            Place::At(menu.position),
            theme,
            cx,
        ))
    }

    /// The rows of the tab menu about groups; none for a pinned tab.
    pub(crate) fn tab_group_rows(&self, project_id: Ulid, tab_id: Ulid) -> Rows {
        let Some(tabs) = self.tabs.get(&project_id) else {
            return Vec::new();
        };
        let Some(tab) = tabs.tab(tab_id).filter(|tab| !tab.pinned) else {
            return Vec::new();
        };
        let own = tab.group().map(|group| group.id);
        let mut rows: Rows = vec![
            MenuRow::Separator,
            MenuItem::new(
                "Add to new group",
                act(move |shell, window, cx| shell.new_tab_group(project_id, tab_id, window, cx)),
            )
            .row(),
        ];
        for group in (tabs.groups().into_iter()).filter(|group| Some(group.id) != own) {
            let id = group.id;
            let name = if group.name.is_empty() {
                "Unnamed group"
            } else {
                &group.name
            };
            rows.push(
                MenuItem::new(
                    format!("Add to {name}"),
                    act(move |shell, window, cx| {
                        let params = (shell.tabs.get(&project_id))
                            .and_then(|tabs| tabs.join_group(tab_id, id));
                        if let Some(params) = params {
                            shell.arrange_tabs(params, "Cannot group the tab", window, cx);
                        }
                    }),
                )
                .row(),
            );
        }
        if own.is_some() {
            rows.push(
                MenuItem::new(
                    "Remove from group",
                    act(move |shell, window, cx| {
                        shell.leave_tab_group(project_id, tab_id, window, cx);
                    }),
                )
                .row(),
            );
        }
        rows
    }

    /// A new group of this tab, with its name being typed.
    pub(crate) fn new_tab_group(
        &mut self,
        project_id: Ulid,
        tab_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let made = (self.tabs.get(&project_id)).and_then(|tabs| tabs.new_group(tab_id));
        if let Some((group, params)) = made {
            self.arrange_tabs(params, "Cannot group the tab", window, cx);
            self.start_group_rename(project_id, group, window, cx);
        }
    }

    pub(crate) fn leave_tab_group(
        &mut self,
        project_id: Ulid,
        tab_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let params = (self.tabs.get(&project_id)).and_then(|tabs| tabs.leave_group(tab_id));
        if let Some(params) = params {
            self.arrange_tabs(params, "Cannot take the tab out of its group", window, cx);
        }
    }

    /// Edits the group's name in place of its label. Nothing without the group (not connected).
    fn start_group_rename(
        &mut self,
        project_id: Ulid,
        group: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let name = (self.tabs.get(&project_id))
            .and_then(|tabs| tabs.groups().into_iter().find(|held| held.id == group))
            .map(|held| held.name.clone());
        let Some(name) = name else {
            return;
        };
        self.renaming = Some(Renaming {
            target: RenameTarget::Group(project_id, group),
            draft: name.into(),
        });
        window.focus(&self.rename_focus, cx);
        cx.notify();
    }

    /// Closes the group's tabs in this window, with one question for running agents.
    fn close_tab_group(
        &mut self,
        project_id: Ulid,
        group: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let closing = (self.tabs.get(&project_id).into_iter())
            .flat_map(|tabs| tabs.group_tabs(group))
            .filter(|tab_id| !self.is_detached_tab(project_id, *tab_id))
            .map(|tab_id| (project_id, tab_id))
            .collect();
        self.close_tabs(closing, window, cx);
    }
}
