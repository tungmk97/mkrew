//! The changed files of a pull request: the tree beside the diff, and the menu that stands in for
//! it in a narrow pane.

use mkrew_protocol::PrDetail;
use mkrew_protocol::files::ChangedFile;
use mkrew_ui::pr_view::pane::{TreeKey, TreeRow};

use super::pr_pane::PrPaneUi;
use super::widgets::DialogControl;
use crate::*;

/// Payload of a drag of the tree's right edge: the pane.
#[derive(Clone)]
struct PrTreeGrip(Ulid);

impl Shell {
    /// The wide layout: the tree, its resize grip and the diff.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pr_tree_and_diff(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        detail: &PrDetail,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let most = theme::PR_TREE_MAX_WIDTH.min(width / 2.0);
        let tree_width = ui.files.tree_width.min(most);
        let grip = grip_hover(div().id(("pr-tree-grip", id.0 as u64)), theme)
            .flex_none()
            .w(px(theme::GRIP_WIDTH))
            .h_full()
            .flex()
            .justify_center()
            .cursor(CursorStyle::ResizeLeftRight)
            .child(
                div()
                    .w(px(theme::BORDER_WIDTH))
                    .h_full()
                    .bg(rgb(theme.divider)),
            )
            .on_drag(PrTreeGrip(id), |_, _, _, cx| cx.new(|_| EmptyView));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .pt(px(space::S))
            .on_drag_move(cx.listener(
                move |shell, event: &DragMoveEvent<PrTreeGrip>, window, cx| {
                    if event.drag(cx).0 != id {
                        return;
                    }
                    cx.set_active_drag_cursor_style(CursorStyle::ResizeLeftRight, window);
                    let at = f32::from(event.event.position.x - event.bounds.origin.x);
                    if let Some(ui) = shell.pr_panes.get_mut(&id) {
                        ui.files.tree_width = at.clamp(theme::PR_TREE_MIN_WIDTH, most);
                        cx.notify();
                    }
                },
            ))
            .child(
                div()
                    .flex_none()
                    .w(px(tree_width))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(self.pr_tree(id, ui, false, cx).flex_1().min_h_0()),
            )
            .child(grip)
            .child(self.pr_diff(
                id,
                ui,
                detail,
                width - tree_width - theme::GRIP_WIDTH,
                theme,
                window,
                cx,
            ))
            .into_any_element()
    }

    /// The rows of the tree, in the pane or (`menu`) in the menu of a narrow pane.
    fn pr_tree(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        menu: bool,
        cx: &mut Context<'_, Self>,
    ) -> gpui::UniformList {
        let (name, scroll) = if menu {
            ("pr-tree-menu", &ui.files.menu_tree)
        } else {
            ("pr-tree", &ui.files.tree)
        };
        uniform_list(
            name,
            ui.model.tree_rows().len(),
            cx.processor(move |shell, range: std::ops::Range<usize>, _, cx| {
                let theme = cx.theme().clone();
                let Some(ui) = shell.pr_panes.get(&id) else {
                    return Vec::new();
                };
                let files = ui.model.files().unwrap_or_default();
                let detail = ui.model.detail();
                (ui.model.tree_rows().iter())
                    .enumerate()
                    .skip(range.start)
                    .take(range.len())
                    .map(|(at, row)| {
                        let row = match row {
                            TreeRow::Folder {
                                path,
                                name,
                                depth,
                                open,
                            } => {
                                let on = menu && at == ui.files.menu_at;
                                shell.pr_folder_row(
                                    id, at, path, name, *depth, *open, on, &theme, cx,
                                )
                            }
                            TreeRow::File { index, name, depth } => {
                                let file = &files[*index];
                                let threads = detail.map_or(0, |d| open_threads(d, &file.path));
                                shell.pr_file_row(
                                    id, at, ui, file, name, *depth, threads, menu, &theme, cx,
                                )
                            }
                        };
                        div()
                            .w_full()
                            .h(theme::rems_px(theme::GIT_FILE_ROW_HEIGHT))
                            .px(px(space::XS))
                            .child(row)
                    })
                    .collect()
            }),
        )
        .track_scroll(scroll)
    }

    #[allow(clippy::too_many_arguments)]
    fn pr_folder_row(
        &self,
        id: Ulid,
        at: usize,
        path: &str,
        name: &str,
        depth: usize,
        open: bool,
        on: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let path = path.to_owned();
        let chevron = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        list_row(("pr-folder", at), on, theme)
            .size_full()
            .gap(px(space::XS))
            .pl(px(space::S + depth as f32 * theme::FILE_TREE_INDENT))
            .focus_stop(theme)
            .child(icon_svg(chevron, theme::ICON_SIZE_SMALL, theme.text_subtle))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(theme.text_muted))
                    .child(name.to_owned()),
            )
            .tooltip(tooltip(theme, &path, ""))
            .on_click(cx.listener(move |shell, _, _, cx| {
                if let Some(ui) = shell.pr_panes.get_mut(&id) {
                    ui.model.toggle_folder(&path);
                    cx.notify();
                }
            }))
    }

    /// Change chip, name, open threads, counts and the viewed box.
    #[allow(clippy::too_many_arguments)]
    fn pr_file_row(
        &self,
        id: Ulid,
        at: usize,
        ui: &PrPaneUi,
        file: &ChangedFile,
        name: &str,
        depth: usize,
        threads: usize,
        menu: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        // The menu marks the row its keys are on.
        let picked = if menu {
            at == ui.files.menu_at
        } else {
            ui.model.selected() == Some(file.path.as_str())
        };
        let marks = ui.model.target().takes_comments();
        let viewed = ui.model.viewed(&file.path);
        let blocked = self.pr_viewed_blocked(ui);
        // A viewed row steps back; the selected one stays readable.
        let dim = viewed && !picked;
        let tip = match &file.old_path {
            Some(old) => format!("{old} → {}", file.path),
            None => file.path.clone(),
        };
        let path = file.path.clone();
        let chip = git_view::change_chip(file.kind, theme);
        list_row(("pr-file", at), picked, theme)
            .size_full()
            .gap(px(space::XS))
            .pl(px(space::S + depth as f32 * theme::FILE_TREE_INDENT))
            .pr(px(space::XS))
            .focus_stop(theme)
            .child(
                status_chip(("pr-file-kind", at), chip, theme)
                    .when(dim, |el| el.opacity(opacity::VIEWED)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(dim, |el| el.opacity(opacity::VIEWED))
                    .child(name.to_owned()),
            )
            .when(threads > 0, |el| {
                el.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(space::XS))
                        .child(icon_svg(
                            Icon::MessageSquare,
                            theme::ICON_SIZE_SMALL,
                            theme.text_muted,
                        ))
                        .child(count_chip(threads, theme)),
                )
            })
            .children(git_view::counts(file).map(|(added, removed)| {
                change_counts(added, removed, theme).when(dim, |el| el.opacity(opacity::VIEWED))
            }))
            .when(marks, |el| {
                let path = path.clone();
                el.child(
                    div()
                        .id(("pr-file-viewed", at))
                        .flex_none()
                        .p(px(space::XS))
                        .rounded(px(radius::SMALL))
                        .pressable(Look::Raised, blocked.is_none(), theme)
                        .tooltip({
                            let (tip, keys) = match blocked {
                                Some(reason) => (reason, String::new()),
                                None if viewed => (
                                    "Viewed (click to clear the mark)",
                                    self.keymap.label(Command::PrToggleViewed),
                                ),
                                None => {
                                    ("Mark as viewed", self.keymap.label(Command::PrToggleViewed))
                                }
                            };
                            tooltip(theme, tip, keys)
                        })
                        .on_press(
                            blocked.is_none(),
                            cx.listener(move |shell, _, window, cx| {
                                // Not the row's own press.
                                cx.stop_propagation();
                                shell.toggle_pr_viewed(id, &path, window, cx);
                            }),
                        )
                        .child(check_box("box", viewed, theme)),
                )
            })
            .tooltip(tooltip(theme, &tip, ""))
            .on_click(cx.listener(move |shell, _, window, cx| {
                let Some(ui) = shell.pr_panes.get_mut(&id) else {
                    return;
                };
                ui.model.select(&path);
                // The keys go on working when the row scrolls out of the list.
                let focus = ui.focus.clone();
                if menu {
                    shell.dismiss_menus(window, cx);
                }
                window.focus(&focus, cx);
                shell.pr_file_changed(id, window, cx);
            }))
    }

    /// Arrows walk and fold the rows, Enter and Space open a folder or take the file, Escape
    /// closes. Tab closes too and goes on to the pane; every other key passes.
    fn pr_file_menu_key(
        &mut self,
        id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = event.keystroke.key.as_str();
        if key == "tab" {
            return self.dismiss_menus(window, cx);
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        let tree_key = match key {
            "up" => Some(TreeKey::Up),
            "down" => Some(TreeKey::Down),
            "left" => Some(TreeKey::Left),
            "right" => Some(TreeKey::Right),
            "enter" | "space" | "escape" => None,
            _ => return,
        };
        cx.stop_propagation();
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        let at = ui.files.menu_at;
        let Some(tree_key) = tree_key else {
            match ui.model.tree_rows().get(at) {
                Some(TreeRow::Folder { path, .. }) if key != "escape" => {
                    let path = path.clone();
                    ui.model.toggle_folder(&path);
                    cx.notify();
                }
                _ => self.dismiss_menus(window, cx),
            }
            return;
        };
        let selected = ui.model.selected_row();
        let to = ui.model.tree_key(at, tree_key);
        ui.files.menu_at = to;
        ui.files
            .menu_tree
            .scroll_to_item(to, ScrollStrategy::Nearest);
        let moved = ui.model.selected_row() != selected
            && matches!(ui.model.tree_rows().get(to), Some(TreeRow::File { .. }));
        cx.notify();
        if moved {
            self.pr_file_changed(id, window, cx);
        }
    }

    /// The narrow layout's stand-in for the tree: previous, the menu of files, next.
    pub(crate) fn pr_file_bar(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        width: f32,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let open = self.pr_file_menu == Some(id);
        let step = |name: &'static str, glyph: Icon, tip: &'static str, at_end, forward| {
            if ui.model.can_step(forward) {
                icon_button(name, glyph, theme)
                    .flex_none()
                    .tooltip(tooltip(theme, tip, ""))
                    .focus_stop(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.step_pr_file(id, forward, window, cx);
                    }))
            } else {
                disabled_icon_button(name, glyph, theme.text_disabled, theme)
                    .flex_none()
                    .tooltip(tooltip(theme, at_end, ""))
            }
        };
        let previous = step(
            "pr-file-previous",
            Icon::ChevronLeft,
            "Previous file",
            "This is the first file.",
            false,
        );
        let next = step(
            "pr-file-next",
            Icon::ChevronRight,
            "Next file",
            "This is the last file.",
            true,
        );
        let files = ui.model.files().unwrap_or_default().len();
        let at = ui.model.selected_file().map_or(0, |(at, _)| at + 1);
        let name = (ui.model.selected())
            .map(|path| path.rsplit('/').next().unwrap_or(path).to_owned())
            .unwrap_or_default();
        let trigger = dropdown_trigger(
            "pr-file-menu-trigger",
            div().min_w_0().truncate().child(name),
            open,
            true,
            theme,
        )
        .w_full()
        .focus_stop(theme)
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.begin_menu(window, cx);
            shell.pr_file_menu = Some(id);
            if let Some(ui) = shell.pr_panes.get_mut(&id) {
                let row = ui.model.selected_row().unwrap_or(0);
                ui.files.menu_at = row;
                ui.files
                    .menu_tree
                    .scroll_to_item(row, ScrollStrategy::Center);
            }
            shell.finish_menu(false, window, cx);
        }));
        let menu = open.then(|| {
            // A virtual list has no height of its own.
            let rows = ui.model.tree_rows().len() as f32;
            let height = (rows * theme::GIT_FILE_ROW_HEIGHT).min(theme::PR_FILE_MENU_HEIGHT);
            let panel = menu_panel("pr-file-menu", theme)
                .w(px(theme::PR_FILE_MENU_WIDTH.min(width - space::XL)))
                .px(px(space::XS))
                .track_focus(&self.menu_focus)
                .key_context(MENU_CONTEXT)
                .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                    shell.pr_file_menu_key(id, event, window, cx);
                }))
                .on_mouse_down_out(
                    cx.listener(|shell, _, window, cx| shell.dismiss_menus(window, cx)),
                )
                .child(
                    self.pr_tree(id, ui, true, cx)
                        .h(theme::rems_px(height))
                        .w_full(),
                );
            deferred(
                anchored()
                    .snap_to_window_with_margin(px(space::S))
                    .child(div().pt(px(space::XS)).child(panel)),
            )
        });
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .px(px(space::M))
            .pt(px(space::S))
            .child(previous)
            .child(div().flex_1().min_w_0().child(trigger).children(menu))
            .child(next)
            .child(
                div()
                    .flex_none()
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_subtle))
                    .child(format!("{at} / {files}")),
            )
    }
}

/// The threads on lines of `path` that are not resolved.
fn open_threads(detail: &PrDetail, path: &str) -> usize {
    (detail.threads.iter())
        .filter(|t| !t.resolved && t.anchor.as_ref().is_some_and(|a| a.new_path == path))
        .count()
}
