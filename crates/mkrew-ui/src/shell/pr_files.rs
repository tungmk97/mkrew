//! The Files section of a pull request pane: the tree of changed files, the diff of the selected
//! one and the viewed marks. The rules are in `mkrew_ui::pr_view::pane`.

use std::time::Instant;

use mkrew_protocol::files::{ChangedFile, FileDiff};
use mkrew_protocol::{ForgeDiffTarget, ForgeFileParams, ForgeSetViewedParams, PrDetail, PrFiles};
use mkrew_ui::pr_view::pane::{self, DiffKey, DiffState, Since, Step, Target, TreeRow};
use serde::de::IgnoredAny;

use super::git_diff::{git_split_row, span_row, unified_line, unwrapped_width};
use super::pr_list::note_line;
use super::pr_pane::{PrPaneUi, web};
use super::widgets::DialogControl;
use crate::shell::diff_pane::DiffViewState;
use crate::*;

/// What a PR pane holds for its Files section besides the model.
pub(crate) struct PrFilesUi {
    diff: DiffViewState,
    tree: UniformListScrollHandle,
    menu_tree: UniformListScrollHandle,
    tree_width: f32,
    /// When the running `forge.files` and `forge.diff` went out.
    files_asked_at: Option<Instant>,
    diff_asked_at: Option<Instant>,
}

impl PrFilesUi {
    pub(crate) fn new() -> PrFilesUi {
        PrFilesUi {
            diff: DiffViewState::new(),
            tree: UniformListScrollHandle::new(),
            menu_tree: UniformListScrollHandle::new(),
            tree_width: theme::PR_TREE_WIDTH,
            files_asked_at: None,
            diff_asked_at: None,
        }
    }
}

/// Payload of a drag of the tree's right edge: the pane.
#[derive(Clone)]
struct PrTreeGrip(Ulid);

/// Whether a request that went out at `asked` has taken long enough to say so.
fn slow(asked: Option<Instant>) -> bool {
    asked.is_some_and(|at| at.elapsed() >= theme::PR_SLOW_LOAD)
}

/// Nothing for a moment, then what is happening with the loading mark.
fn waiting(asked: Option<Instant>, text: &'static str, theme: &Theme) -> gpui::AnyElement {
    div()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::S))
        .text_color(rgb(theme.text_muted))
        .when(slow(asked), |el| {
            el.child(loading_dots(status::now_ms(), rgb(theme.text_muted)))
                .child(text)
        })
        .into_any_element()
}

fn diff_target(model: &pane::PrPane, target: &Target) -> ForgeDiffTarget {
    let (since, commit) = match target {
        Target::Whole => (None, None),
        Target::Since(sha) => (Some(sha.clone()), None),
        Target::Commit(sha) => (None, Some(sha.clone())),
    };
    ForgeDiffTarget {
        at: model.at.clone(),
        pr: model.pr.clone(),
        since,
        commit,
    }
}

impl Shell {
    /// A request of the Files section went out: the pane is drawn again once it counts as slow.
    fn pr_slow_timer(&self, cx: &mut Context<'_, Self>) {
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(theme::PR_SLOW_LOAD).await;
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// Whether a pane on screen shows the loading mark, which moves on its own.
    pub(crate) fn pr_loading_on_screen(&self) -> bool {
        !self.pr_panes.is_empty()
            && (self.prs_on_screen().iter()).any(|id| {
                self.pr_panes.get(id).is_some_and(|ui| {
                    ui.model.section == pane::Section::Files
                        && match ui.model.files() {
                            None => ui.model.files_error().is_none(),
                            // A list that could not be reloaded says so and nothing moves.
                            Some(files) => {
                                !files.is_empty()
                                    && matches!(ui.model.diff(), DiffState::Waiting)
                                    && !(ui.model.files_stale() && ui.model.files_error().is_some())
                            }
                        }
                })
            })
    }

    pub(crate) fn load_pr_files(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.connection.is_none() {
            return;
        }
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        let serial = ui.model.ask_files();
        ui.files.files_asked_at = Some(Instant::now());
        let target = diff_target(&ui.model, ui.model.target());
        self.pr_slow_timer(cx);
        self.forge_request::<PrFiles>(
            Request::ForgeFiles(target),
            move |shell, reply, window, cx| {
                let Some(ui) = shell.pr_panes.get_mut(&id) else {
                    return;
                };
                if ui.model.files_loaded(serial, reply) {
                    cx.notify();
                    // A rewritten branch goes back to the whole pull request.
                    shell.pr_show(id, window, cx);
                }
            },
            window,
            cx,
        );
    }

    /// Asks for the diff of the selected file when it is due, and lays its rows out off the UI
    /// thread.
    pub(crate) fn load_pr_diff(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.connection.is_none() {
            return;
        }
        let Some(ui) =
            (self.pr_panes.get_mut(&id)).filter(|ui| ui.model.section == pane::Section::Files)
        else {
            return;
        };
        let Some(key) = ui.model.diff_due() else {
            return;
        };
        ui.model.ask_diff(key.clone());
        ui.files.diff_asked_at = Some(Instant::now());
        let epoch = ui.model.epoch();
        let params = ForgeFileParams {
            target: diff_target(&ui.model, &key.target),
            path: key.path.clone(),
        };
        self.pr_slow_timer(cx);
        self.forge_request::<FileDiff>(
            Request::ForgeDiff(params),
            move |shell, reply, window, cx| match reply {
                Ok(diff) => {
                    let work = cx
                        .background_executor()
                        .spawn(async move { git_view::Shown::new(diff) });
                    cx.spawn_in(window, async move |this, cx| {
                        let shown = Rc::new(work.await);
                        let _ = Shell::answer(&this, cx, |shell, _, cx| {
                            shell.pr_diff_loaded(id, epoch, key, Ok(shown), cx);
                        });
                    })
                    .detach();
                }
                Err(error) => shell.pr_diff_loaded(id, epoch, key, Err(error), cx),
            },
            window,
            cx,
        );
    }

    fn pr_diff_loaded(
        &mut self,
        id: Ulid,
        epoch: u64,
        key: DiffKey,
        got: Result<Rc<git_view::Shown>, String>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = (self.pr_panes.get_mut(&id)).filter(|ui| ui.model.epoch() == epoch) else {
            return;
        };
        if ui.model.diff_loaded(key, got) {
            if let Some(hunk) = ui.model.settle_hunk() {
                self.scroll_pr_hunk(id, hunk);
            }
            cx.notify();
        }
    }

    fn scroll_pr_hunk(&mut self, id: Ulid, hunk: usize) {
        let mode = self.diff_mode;
        if let Some(ui) = self.pr_panes.get(&id)
            && let DiffState::Shown(shown) = ui.model.diff()
        {
            ui.files.diff.scroll_to.set(shown.hunk_row(hunk, mode));
        }
    }

    /// The selection moved: the tree shows it, its diff is asked for.
    fn pr_file_changed(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        if let Some((_, file)) = ui.model.selected_file()
            && let Some(row) = (ui.model.tree_rows().iter()).position(|row| {
                matches!(row, TreeRow::File { index, .. }
                    if ui.model.files().is_some_and(|f| f[*index].path == file.path))
            })
        {
            ui.files.tree.scroll_to_item(row, ScrollStrategy::Nearest);
            ui.files
                .menu_tree
                .scroll_to_item(row, ScrollStrategy::Nearest);
        }
        if let Some(hunk) = ui.model.settle_hunk() {
            self.scroll_pr_hunk(id, hunk);
        }
        self.load_pr_diff(id, window, cx);
        cx.notify();
    }

    fn step_pr_file(
        &mut self,
        id: Ulid,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if (self.pr_panes.get_mut(&id)).is_some_and(|ui| ui.model.step_file(forward)) {
            self.pr_file_changed(id, window, cx);
        }
    }

    /// Marks `path` as viewed or takes the mark away: shown at once, sent one after another.
    fn toggle_pr_viewed(
        &mut self,
        id: Ulid,
        path: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.connection.is_none() {
            return;
        }
        let Some(send) = (self.pr_panes.get_mut(&id)).map(|ui| ui.model.toggle_viewed(path)) else {
            return;
        };
        if let Some((path, on)) = send {
            self.send_pr_viewed(id, path, on, window, cx);
        }
        cx.notify();
    }

    fn send_pr_viewed(
        &mut self,
        id: Ulid,
        path: String,
        viewed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get(&id) else {
            return;
        };
        let epoch = ui.model.epoch();
        let params = ForgeSetViewedParams {
            at: ui.model.at.clone(),
            pr: ui.model.pr.clone(),
            path: path.clone(),
            viewed,
        };
        self.forge_request::<IgnoredAny>(
            Request::ForgeSetViewed(params),
            move |shell, reply, window, cx| {
                let Some(ui) = (shell.pr_panes.get_mut(&id)).filter(|ui| ui.model.epoch() == epoch)
                else {
                    return;
                };
                let got = reply.as_ref().map(|_| ()).map_err(|_| ());
                let next = ui.model.viewed_answered(&path, got);
                if let Err(error) = reply {
                    tracing::warn!("forge.set_viewed failed: {error}");
                    shell.toast_error(format!("Cannot mark {path}: {error}"), cx);
                }
                if let Some((path, on)) = next {
                    shell.send_pr_viewed(id, path, on, window, cx);
                }
                cx.notify();
            },
            window,
            cx,
        );
    }

    /// The keys and palette commands of the Files section of the focused pane.
    pub(crate) fn pr_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(id) = self.focused_pr_files(window) else {
            return;
        };
        match command {
            Command::PrNextHunk | Command::PrPreviousHunk => {
                let forward = command == Command::PrNextHunk;
                let Some(ui) = self.pr_panes.get_mut(&id) else {
                    return;
                };
                match ui.model.step_hunk(forward) {
                    Step::Stay => {}
                    Step::Hunk => {
                        if let Some(hunk) = ui.model.hunk() {
                            self.scroll_pr_hunk(id, hunk);
                            cx.notify();
                        }
                    }
                    Step::File => self.pr_file_changed(id, window, cx),
                }
            }
            Command::PrToggleViewed => {
                let Some(path) = (self.pr_panes.get(&id))
                    .and_then(|ui| ui.model.selected())
                    .map(str::to_owned)
                else {
                    return;
                };
                self.toggle_pr_viewed(id, &path, window, cx);
                if let Some(ui) = self.pr_panes.get_mut(&id) {
                    ui.model.next_unviewed(&path);
                }
                self.pr_file_changed(id, window, cx);
            }
            Command::PrToggleDiffMode => self.set_diff_mode(self.diff_mode.other(), cx),
            Command::PrToggleWrap => self.set_diff_wrap(!self.diff_wrap, cx),
            _ => {}
        }
    }

    /// The pane that has the keyboard, when it is a pull request showing its files.
    pub(crate) fn focused_pr_files(&self, window: &Window) -> Option<Ulid> {
        match self.focused_key(window)? {
            PaneKey::Pr(id) => (self.pr_panes.get(&id))
                .is_some_and(|ui| ui.model.section == pane::Section::Files)
                .then_some(id),
            _ => None,
        }
    }

    /// What is compared, then the tree and the diff of the selected file.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn pr_files(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        detail: &PrDetail,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let bar = || {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::S))
                .px(px(space::M))
                .pt(px(space::S))
        };
        let back = |cx: &mut Context<'_, Self>| {
            row_action("pr-show-all".into(), "Show all changes", theme)
                .text_color(rgb(theme.accent_text))
                .focus_stop(theme)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.show_pr_target(id, Target::Whole, window, cx);
                }))
        };
        let of = |text: String| {
            div()
                .min_w_0()
                .truncate()
                .text_size(font_size::META)
                .text_color(rgb(theme.text_muted))
                .child(text)
        };
        let toolbar = match ui.model.target() {
            Target::Commit(sha) => {
                let title = (detail.commits.iter())
                    .find(|c| c.sha == *sha)
                    .map_or(sha.as_str(), |c| c.title.as_str());
                Some(
                    bar()
                        .child(of(format!("Changes of {title}")))
                        .child(back(cx)),
                )
            }
            Target::Since(_) => Some(
                bar()
                    .child(of("Changes since your last review".into()))
                    .child(back(cx)),
            ),
            Target::Whole => match pane::since(detail) {
                Since::Hidden => None,
                Since::Offer(_) if ui.model.rewritten() => Some(
                    bar().child(
                        disabled_button("pr-since", "Changes since my last review", theme, false)
                            .tooltip(tooltip(theme, pane::REWRITTEN, "")),
                    ),
                ),
                Since::Offer(head) => Some(
                    bar().child(
                        secondary_button("pr-since", "Changes since my last review", theme)
                            .focusable_bordered(theme)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                let since = Target::Since(head.clone());
                                shell.show_pr_target(id, since, window, cx);
                            })),
                    ),
                ),
            },
        };
        // A list of an older head stays; why, and what to do about it.
        let old = "This list is of an older commit.";
        let outdated = (ui.model.files()).and_then(|_| match ui.model.files_error() {
            Some(error) => {
                let text = if ui.model.files_stale() {
                    format!("{}. {old}", error.trim_end_matches('.'))
                } else {
                    error.to_owned()
                };
                let retry = row_action("pr-files-note-retry".into(), "Retry", theme)
                    .text_color(rgb(theme.accent_text))
                    .focus_stop(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.load_pr_files(id, window, cx);
                    }));
                Some(note_line(text, Some(retry), theme))
            }
            None => (ui.model.files_stale())
                .then(|| meta_line(theme, format!("Loading… {old}").into()).px(px(space::M))),
        });
        let body = match ui.model.files() {
            None => match ui.model.files_error() {
                Some(error) => empty_state(theme, None, None, error.to_owned().into(), None)
                    .flex_1()
                    .child(
                        secondary_button("pr-files-retry", "Try again", theme)
                            .mt(px(space::XS))
                            .focusable_bordered(theme)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                shell.load_pr_files(id, window, cx);
                            })),
                    )
                    .into_any_element(),
                None => waiting(ui.files.files_asked_at, "Getting the commits...", theme),
            },
            Some([]) => message(theme, None, "No changed files.".into(), None)
                .flex_1()
                .into_any_element(),
            Some(_) if width < theme::PR_NARROW_WIDTH => div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(self.pr_file_bar(id, ui, width, theme, cx))
                .child(self.pr_diff(id, ui, detail, theme, window, cx))
                .into_any_element(),
            Some(_) => self.pr_tree_and_diff(id, ui, detail, width, theme, window, cx),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(toolbar)
            .children(outdated.map(|note| note.pt(px(space::S))))
            .child(body)
            .into_any_element()
    }

    /// The wide layout: the tree, its resize grip and the diff.
    #[allow(clippy::too_many_arguments)]
    fn pr_tree_and_diff(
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
            .child(self.pr_diff(id, ui, detail, theme, window, cx))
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
                            } => shell.pr_folder_row(id, at, path, name, *depth, *open, &theme, cx),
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
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let path = path.to_owned();
        let chevron = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        list_row(("pr-folder", at), false, theme)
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
        let picked = ui.model.selected() == Some(file.path.as_str());
        let marks = ui.model.target().takes_comments();
        let viewed = ui.model.viewed(&file.path);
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
                        .pressable(Look::Raised, true, theme)
                        .tooltip(tooltip(
                            theme,
                            if viewed {
                                "Viewed (click to clear the mark)"
                            } else {
                                "Mark as viewed"
                            },
                            self.keymap.label(Command::PrToggleViewed),
                        ))
                        .on_press(
                            true,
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

    /// The narrow layout's stand-in for the tree: previous, the menu of files, next.
    fn pr_file_bar(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        width: f32,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let open = self.pr_file_menu == Some(id);
        let step = |name: &'static str, glyph: Icon, tip: &'static str, forward: bool| {
            icon_button(name, glyph, theme)
                .flex_none()
                .tooltip(tooltip(theme, tip, ""))
                .focus_stop(theme)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.step_pr_file(id, forward, window, cx);
                }))
        };
        let previous = step(
            "pr-file-previous",
            Icon::ChevronLeft,
            "Previous file",
            false,
        );
        let next = step("pr-file-next", Icon::ChevronRight, "Next file", true);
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
            if let Some(ui) = shell.pr_panes.get(&id)
                && let Some(selected) = ui.model.selected()
                && let Some(row) = (ui.model.tree_rows().iter()).position(|row| {
                    matches!(row, TreeRow::File { index, .. }
                        if ui.model.files().is_some_and(|f| f[*index].path == selected))
                })
            {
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
                    cx.stop_propagation();
                    match event.keystroke.key.as_str() {
                        "up" => shell.step_pr_file(id, false, window, cx),
                        "down" => shell.step_pr_file(id, true, window, cx),
                        "enter" | "escape" => shell.dismiss_menus(window, cx),
                        _ => {}
                    }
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

    /// The toolbar of the selected file and its diff, or why there is none.
    fn pr_diff(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        detail: &PrDetail,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let column = div().flex_1().min_w_0().min_h_0().flex().flex_col();
        let Some((_, file)) = ui.model.selected_file() else {
            return column;
        };
        let state = ui.model.diff();
        let collapsed = ui.model.collapsed();
        let text = |sentence: &'static str| {
            message(theme, None, sentence.into(), None)
                .flex_1()
                .into_any_element()
        };
        let body = if collapsed {
            message(theme, None, "Marked as viewed.".into(), None)
                .flex_1()
                .child(
                    secondary_button("pr-viewed-show", "Show diff", theme)
                        .mt(px(space::XS))
                        .focusable_bordered(theme)
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            if let Some(ui) = shell.pr_panes.get_mut(&id) {
                                ui.model.unfold();
                                cx.notify();
                            }
                        })),
                )
                .into_any_element()
        } else {
            match &state {
                DiffState::Waiting
                    if ui.model.files_stale() && ui.model.files_error().is_some() =>
                {
                    text("Reload the list to see this file.")
                }
                DiffState::Waiting => waiting(ui.files.diff_asked_at, "Loading…", theme),
                DiffState::Failed(error) => {
                    empty_state(theme, None, None, (*error).to_owned().into(), None)
                        .flex_1()
                        .child(
                            secondary_button("pr-diff-retry", "Retry", theme)
                                .mt(px(space::XS))
                                .focusable_bordered(theme)
                                .on_click(cx.listener(move |shell, _, window, cx| {
                                    if let Some(ui) = shell.pr_panes.get_mut(&id) {
                                        ui.model.retry_diff();
                                        shell.load_pr_diff(id, window, cx);
                                    }
                                })),
                        )
                        .into_any_element()
                }
                DiffState::Shown(shown) if shown.diff.too_large => {
                    let url = detail.summary.url.clone();
                    message(theme, None, "This file is too large to show.".into(), None)
                        .flex_1()
                        .child(
                            secondary_button(
                                "pr-diff-web",
                                icon_text(Icon::ExternalLink, "Open in browser", theme.text),
                                theme,
                            )
                            .mt(px(space::XS))
                            .focusable_bordered(theme)
                            .on_click(cx.listener(
                                move |_, _, _, cx| {
                                    if web(&url) {
                                        cx.open_url(&url);
                                    }
                                },
                            )),
                        )
                        .into_any_element()
                }
                DiffState::Shown(shown) if shown.diff.binary => text("Binary file."),
                DiffState::Shown(shown) if shown.rows.is_empty() => {
                    text("No line changes to show.")
                }
                DiffState::Shown(shown) => self.pr_diff_lines(ui, shown, theme, window, cx),
            }
        };
        let shown = match state {
            DiffState::Shown(shown) => Some(shown),
            _ => None,
        };
        column
            .child(self.pr_diff_toolbar(id, ui, file, shown, collapsed, theme, cx))
            .child(body)
    }

    /// Change chip and path with counts; then Unified or Split, Wrap and Viewed.
    #[allow(clippy::too_many_arguments)]
    fn pr_diff_toolbar(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        file: &ChangedFile,
        shown: Option<&Rc<git_view::Shown>>,
        collapsed: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let (folder, name) = match file.path.rsplit_once('/') {
            Some((folder, name)) => (Some(folder), name),
            None => (None, file.path.as_str()),
        };
        let chip = git_view::change_chip(file.kind, theme);
        let path = div()
            .id("pr-diff-path")
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .tooltip(tooltip(theme, &file.path, ""))
            .children(folder.map(|folder| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(theme.text_subtle))
                    .child(format!("{folder}/"))
            }))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight(weight::SEMIBOLD))
                    .child(name.to_owned()),
            );
        let renamed = file.old_path.as_ref().map(|old| {
            meta_line(theme, format!("from {old}").into())
                .min_w_0()
                .truncate()
        });
        let counts =
            git_view::counts(file).map(|(added, removed)| change_counts(added, removed, theme));
        let has_lines = !collapsed
            && shown.is_some_and(|s| !s.diff.binary && !s.diff.too_large && !s.rows.is_empty());
        let layout = has_lines.then(|| {
            let wrap = self.diff_wrap;
            let mode_keys = SharedString::from(self.keymap.label(Command::PrToggleDiffMode));
            let mode = |index: usize, target: DiffMode, label: &'static str| {
                segment(("pr-diff-mode", index), self.diff_mode == target, theme)
                    .tooltip(tooltip(
                        theme,
                        "Unified (one column) or Split (old | new) diff",
                        mode_keys.clone(),
                    ))
                    .focusable_bordered(theme)
                    .when(self.diff_mode != target, |el| {
                        el.on_click(cx.listener(move |shell, _, _, cx| {
                            shell.set_diff_mode(target, cx);
                        }))
                    })
                    .child(label)
            };
            let button = button_frame("pr-diff-wrap", "Wrap").text_color(rgb(theme.text_muted));
            // A toggle: lit while lines wrap.
            let button = if wrap {
                button
                    .bg(rgb(theme.selected))
                    .text_color(rgb(theme.text))
                    .pressable_on(Look::Icon, theme.selected, theme)
            } else {
                button.pressable(Look::Icon, true, theme)
            };
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::S))
                .child(
                    segmented(theme)
                        .child(mode(0, DiffMode::Unified, "Unified"))
                        .child(mode(1, DiffMode::Split, "Split")),
                )
                .child(
                    button
                        .tooltip(tooltip(
                            theme,
                            if wrap {
                                "Long lines wrap (click to cut them at the edge)"
                            } else {
                                "Long lines are cut at the edge (click to wrap them)"
                            },
                            self.keymap.label(Command::PrToggleWrap),
                        ))
                        .focus_stop(theme)
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            shell.set_diff_wrap(!wrap, cx);
                        })),
                )
        });
        let viewed = ui.model.target().takes_comments().then(|| {
            let on = ui.model.viewed(&file.path);
            let path = file.path.clone();
            let total = ui.model.files().unwrap_or_default().len();
            let count = ui.model.viewed_count();
            quiet_button(
                "pr-viewed",
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::XS))
                    .child(check_box("pr-viewed-box", on, theme))
                    .child(format!("Viewed {count}/{total}")),
                theme,
            )
            .flex_none()
            .tooltip(tooltip(
                theme,
                "Mark this file as viewed",
                self.keymap.label(Command::PrToggleViewed),
            ))
            .focus_stop(theme)
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.toggle_pr_viewed(id, &path, window, cx);
            }))
        });
        div()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap(px(space::S))
            .px(px(space::M))
            .py(px(space::XS))
            .border_b(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .child(
                div()
                    .flex_1()
                    .min_w(px(theme::PR_TREE_MIN_WIDTH))
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .child(status_chip("pr-diff-status", chip, theme))
                    .child(path)
                    .children(renamed)
                    .children(counts),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .children(layout)
                    .children(viewed),
            )
    }

    /// One list item per row of the diff, drawn from its index into `shown`.
    fn pr_diff_lines(
        &self,
        ui: &PrPaneUi,
        shown: &Rc<git_view::Shown>,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let state = &ui.files.diff;
        let (mode, wrap) = (self.diff_mode, self.diff_wrap);
        let rows = shown.list_len(mode);
        let layout = (Rc::as_ptr(shown) as usize, mode, rows);
        if state.layout.get() != Some(layout) {
            state.layout.set(Some(layout));
            state.looks.set(Some((wrap, None)));
            state.list.reset(rows);
        } else if state.looks.get() != Some((wrap, None)) {
            state.looks.set(Some((wrap, None)));
            state.list.remeasure();
        }
        if let Some(row) = state.scroll_to.take() {
            state.list.scroll_to(ListOffset {
                item_ix: row,
                offset_in_item: px(0.),
            });
        }
        let width = (!wrap).then(|| unwrapped_width(shown, mode, theme, window));
        let shown = Rc::clone(shown);
        let current = ui.model.hunk();
        let project = ui.project;
        let row_theme = theme.clone();
        let list = list(
            state.list.clone(),
            cx.processor(move |_, index: usize, _, cx| {
                let theme = &row_theme;
                // Without a stage or discard action a span row does nothing with the project.
                let span = |at: usize, cx: &mut Context<'_, Shell>| {
                    span_row(&shown, at, current, None, "", None, project, theme, cx)
                };
                match mode {
                    DiffMode::Unified => match shown.rows.get(index) {
                        Some(git_view::DiffRow::Line(line)) => {
                            unified_line(&shown, index, line, None, wrap, theme)
                        }
                        Some(_) => span(index, cx),
                        None => div(),
                    },
                    DiffMode::Split => match shown.split.get(index) {
                        Some(git_view::SplitRow::Span(at)) => span(*at, cx),
                        Some(row) => git_split_row(&shown, row, None, wrap, theme, |half, _| half),
                        None => div(),
                    },
                }
                .into_any_element()
            }),
        )
        .pb(px(space::L));
        match width {
            None => list.flex_1().min_h_0().into_any_element(),
            Some(width) => div()
                .id("pr-diff-sideways")
                .flex_1()
                .min_h_0()
                .overflow_x_scroll()
                .child(list.h_full().min_w_full().w(width))
                .into_any_element(),
        }
    }
}

/// The threads on lines of `path` that are not resolved.
fn open_threads(detail: &PrDetail, path: &str) -> usize {
    (detail.threads.iter())
        .filter(|t| !t.resolved && t.anchor.as_ref().is_some_and(|a| a.new_path == path))
        .count()
}
