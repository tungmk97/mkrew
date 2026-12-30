//! The Files section of a pull request pane: the tree of changed files, the diff of the selected
//! one and the viewed marks. The rules are in `mkrew_ui::pr_view::pane`.

use std::time::Instant;

use mkrew_protocol::files::{ChangedFile, DiffLine, FileDiff};
use mkrew_protocol::{
    DiffSide, ForgeDiffTarget, ForgeFileParams, ForgeSetViewedParams, LineRef, PrDetail, PrFiles,
};
use mkrew_ui::pr_view::pane::{self, DiffKey, DiffState, Jump, Since, Step, Target};
use mkrew_ui::pr_view::rows::{Inline, Row};
use serde::de::IgnoredAny;

use super::git_diff::{git_split_row, gutter_width, span_row, unified_line, unwrapped_width};
use super::pr_list::note_line;
use super::pr_pane::{PrPaneUi, web};
use super::pr_threads::DiffList;
use super::widgets::{DialogControl, line_add_button, pick_surface};
use crate::*;

/// What a PR pane holds for its Files section besides the model.
pub(crate) struct PrFilesUi {
    pub(super) diff: DiffList,
    pub(super) tree: UniformListScrollHandle,
    pub(super) menu_tree: UniformListScrollHandle,
    /// How far the unwrapped diff is scrolled sideways.
    sideways: ScrollHandle,
    pub(super) tree_width: f32,
    /// The row the menu of files is on.
    pub(super) menu_at: usize,
    /// When the running `forge.files` and `forge.diff` went out.
    files_asked_at: Option<Instant>,
    diff_asked_at: Option<Instant>,
}

impl PrFilesUi {
    pub(crate) fn new() -> PrFilesUi {
        PrFilesUi {
            diff: DiffList::new(),
            tree: UniformListScrollHandle::new(),
            menu_tree: UniformListScrollHandle::new(),
            sideways: ScrollHandle::new(),
            tree_width: theme::PR_TREE_WIDTH,
            menu_at: 0,
            files_asked_at: None,
            diff_asked_at: None,
        }
    }
}

/// Why nothing can be asked of the daemon.
pub(super) const NOT_CONNECTED: &str = "Not connected to the daemon.";
pub(super) const ACCOUNT_GONE: &str = "This account is not connected any more.";
const NOT_CONNECTED_FILES: &str = "Not connected to the daemon. The files load when it is back.";
const NOT_CONNECTED_FILE: &str = "Not connected to the daemon. The file loads when it is back.";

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

pub(super) fn diff_target(model: &pane::PrPane, target: &Target) -> ForgeDiffTarget {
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
        // Without a connection nothing is loading, whatever is missing.
        self.connection.is_some()
            && !self.pr_panes.is_empty()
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
        self.load_pr_files_then(id, |_, _, _, _| {}, window, cx);
    }

    /// [`Self::load_pr_files`], and `then` once it is answered: `None` when another request
    /// overtook this one, so that its answer says nothing.
    pub(super) fn load_pr_files_then(
        &mut self,
        id: Ulid,
        then: impl FnOnce(&mut Shell, Option<Result<(), String>>, &mut Window, &mut Context<'_, Shell>)
        + 'static,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.connection.is_none() {
            return then(self, Some(Err(NOT_CONNECTED.to_owned())), window, cx);
        }
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        let serial = ui.model.ask_files();
        let epoch = ui.model.epoch();
        ui.files.files_asked_at = Some(Instant::now());
        let target = diff_target(&ui.model, ui.model.target());
        self.pr_slow_timer(cx);
        self.forge_request::<PrFiles>(
            Request::ForgeFiles(target),
            move |shell, reply, window, cx| {
                let Some(ui) = shell.pr_panes.get_mut(&id) else {
                    return;
                };
                match ui.model.files_answer(epoch, serial) {
                    // One of a lost connection is of no interest to anyone.
                    pane::Answer::Lost => return,
                    pane::Answer::Overtaken => return then(shell, None, window, cx),
                    pane::Answer::Current => {}
                }
                let got = reply.as_ref().map(drop).map_err(String::clone);
                if ui.model.files_loaded(serial, reply) {
                    cx.notify();
                    // A rewritten branch goes back to the whole pull request.
                    shell.pr_show(id, window, cx);
                    shell.note_lost_pr_draft(id, window, cx);
                }
                then(shell, Some(got), window, cx);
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
            head: key.head.clone(),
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
                        let _ = Shell::answer(&this, cx, |shell, window, cx| {
                            shell.pr_diff_loaded(id, epoch, key, Ok(shown), window, cx);
                        });
                    })
                    .detach();
                }
                Err(error) => shell.pr_diff_loaded(id, epoch, key, Err(error), window, cx),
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
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = (self.pr_panes.get_mut(&id)).filter(|ui| ui.model.epoch() == epoch) else {
            return;
        };
        let moved = matches!(&got, Err(error) if error == pane::HEAD_MOVED);
        let whole = (key.target == Target::Whole).then(|| key.head.clone());
        if ui.model.diff_loaded(key, got) {
            self.pr_settle(id);
            if moved {
                self.pr_head_moved(id, window, cx);
            }
            if let Some(head) = whole
                && let Some(ui) = self.pr_panes.get(&id)
                && let DiffState::Shown(shown) = ui.model.diff()
            {
                let (pr, shown) = (ui.model.pr.clone(), Rc::clone(shown));
                self.follow_pr_drafts(&pr, &shown, &head, window, cx);
                self.show_focused_pr_draft(window);
            }
            cx.notify();
        }
    }

    /// The daemon has new commits: the pull request is read again, and then its files.
    fn pr_head_moved(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.ask_pr_detail(id, false, |_, _, _| {}, window, cx);
    }

    fn scroll_pr_hunk(&mut self, id: Ulid, hunk: usize) {
        let mode = self.diff_mode;
        if let Some(ui) = self.pr_panes.get(&id)
            && let DiffState::Shown(shown) = ui.model.diff()
            && let Some(at) = shown.hunk_row(hunk, mode)
        {
            ui.files.diff.scroll_to(Row::Diff(at));
        }
    }

    /// Scrolls to where `n`, `p`, `]`, `[` or a notification went, once the diff is there.
    pub(super) fn pr_settle(&mut self, id: Ulid) {
        let mode = self.diff_mode;
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        if let Some(row) = ui.model.settle_thread(mode) {
            ui.files.diff.scroll_to(row);
        }
        if let Some(hunk) = ui.model.settle_hunk() {
            self.scroll_pr_hunk(id, hunk);
        }
    }

    /// Where a card of the diff list starts: it keeps its place while long lines scroll
    /// sideways under it.
    pub(super) fn pr_card_left(&self, id: Ulid) -> gpui::Pixels {
        match self.pr_panes.get(&id) {
            Some(ui) if !self.diff_wrap => -ui.files.sideways.offset().x,
            _ => px(0.),
        }
    }

    /// The selection moved: the tree shows it, its diff is asked for.
    pub(super) fn pr_file_changed(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        if let Some(row) = ui.model.selected_row() {
            ui.files.menu_at = row;
            ui.files.tree.scroll_to_item(row, ScrollStrategy::Nearest);
            ui.files
                .menu_tree
                .scroll_to_item(row, ScrollStrategy::Nearest);
        }
        self.pr_settle(id);
        self.load_pr_diff(id, window, cx);
        cx.notify();
    }

    pub(super) fn step_pr_file(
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

    /// Why the viewed boxes of this pane cannot be used now.
    pub(super) fn pr_viewed_blocked(&self, ui: &PrPaneUi) -> Option<&'static str> {
        match self.connection {
            None => Some(NOT_CONNECTED),
            Some(_) => ui.model.viewed_blocked(),
        }
    }

    /// Whether the selected file of the focused pane can be marked now.
    pub(crate) fn pr_viewed_offered(&self, window: &Window) -> bool {
        (self.focused_pr_files(window))
            .and_then(|id| self.pr_panes.get(&id))
            .is_some_and(|ui| {
                ui.model.selected_file().is_some() && self.pr_viewed_blocked(ui).is_none()
            })
    }

    /// Marks `path` as viewed or takes the mark away: shown at once, sent one after another.
    /// Returns whether it was taken.
    pub(super) fn toggle_pr_viewed(
        &mut self,
        id: Ulid,
        path: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if (self.pr_panes.get(&id)).is_none_or(|ui| self.pr_viewed_blocked(ui).is_some()) {
            return false;
        }
        let Some(send) = (self.pr_panes.get_mut(&id)).map(|ui| ui.model.toggle_viewed(path)) else {
            return false;
        };
        if let Some((path, on)) = send {
            self.send_pr_viewed(id, path, on, window, cx);
        }
        cx.notify();
        true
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
        let head = ui.model.viewed_head().to_owned();
        let params = ForgeSetViewedParams {
            at: ui.model.at.clone(),
            pr: ui.model.pr.clone(),
            path: path.clone(),
            viewed,
            head: head.clone(),
        };
        self.forge_request::<IgnoredAny>(
            Request::ForgeSetViewed(params),
            move |shell, reply, window, cx| {
                let Some(ui) = (shell.pr_panes.get_mut(&id)).filter(|ui| ui.model.epoch() == epoch)
                else {
                    return;
                };
                let got = reply.as_ref().map(|_| ()).map_err(|_| ());
                let next = ui.model.viewed_answered(&path, &head, got);
                match reply {
                    Err(error) if error == pane::HEAD_MOVED => {
                        ui.model.head_moved(&head);
                        shell.pr_head_moved(id, window, cx);
                    }
                    Err(error) => {
                        tracing::warn!("forge.set_viewed failed: {error}");
                        shell.toast_error(format!("Cannot mark {path}: {error}"), cx);
                    }
                    Ok(_) => {}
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
            Command::PrNextThread | Command::PrPreviousThread => {
                let forward = command == Command::PrNextThread;
                let mode = self.diff_mode;
                let Some(ui) = self.pr_panes.get_mut(&id) else {
                    return;
                };
                let top = ui.files.diff.top();
                match ui.model.step_thread(forward, mode, top) {
                    Jump::Stay => return,
                    Jump::Row(row) => {
                        ui.files.diff.scroll_to(row);
                        cx.notify();
                    }
                    Jump::File => self.pr_file_changed(id, window, cx),
                }
                // A button of a card that left the screen may have had the keyboard.
                if let Some(ui) = self.pr_panes.get(&id) {
                    window.focus(&ui.focus, cx);
                }
            }
            Command::PrToggleViewed => {
                let Some(path) = (self.pr_panes.get(&id))
                    .and_then(|ui| ui.model.selected())
                    .map(str::to_owned)
                else {
                    return;
                };
                if !self.toggle_pr_viewed(id, &path, window, cx) {
                    return;
                }
                if let Some(ui) = self.pr_panes.get_mut(&id) {
                    ui.model.next_unviewed(&path);
                }
                self.pr_file_changed(id, window, cx);
            }
            Command::PrComment => self.pr_comment(id, window, cx),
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
                        .flex_wrap()
                        .child(of(format!("Changes of {title}")))
                        .child(back(cx))
                        .child(of(pane::NOT_ALL_CHANGES.into())),
                )
            }
            Target::Since(_) => Some(
                bar()
                    .flex_wrap()
                    .child(of("Changes since your last review".into()))
                    .child(back(cx))
                    .child(of(pane::NOT_ALL_CHANGES.into())),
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
                let load = Box::new(
                    move |shell: &mut Shell, window: &mut Window, cx: &mut Context<'_, Shell>| {
                        shell.load_pr_files(id, window, cx);
                    },
                );
                let retry = self.retry_action("pr-files-note-retry".into(), theme, cx, load);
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
                        self.retry_button(
                            "pr-files-retry",
                            "Try again",
                            theme,
                            cx,
                            Box::new(move |shell, window, cx| shell.load_pr_files(id, window, cx)),
                        )
                        .mt(px(space::XS)),
                    )
                    .into_any_element(),
                None if self.connection.is_none() => {
                    message(theme, None, NOT_CONNECTED_FILES.into(), None)
                        .flex_1()
                        .into_any_element()
                }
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
                .child(self.pr_diff(id, ui, detail, width, theme, window, cx))
                .into_any_element(),
            Some(_) => self.pr_tree_and_diff(id, ui, detail, width, theme, window, cx),
        };
        let placing = ui.model.placing.map(|_| {
            let cancel = row_action("pr-place-cancel".into(), "Cancel", theme)
                .text_color(rgb(theme.accent_text))
                .focus_stop(theme)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    if let Some(ui) = shell.pr_panes.get_mut(&id) {
                        ui.model.placing = None;
                        window.focus(&ui.focus, cx);
                        cx.notify();
                    }
                }));
            let text = "Click a line to place the comment.";
            note_line(text.into(), Some(cancel), theme)
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .children(toolbar)
            .children(outdated.map(|note| note.pt(px(space::S))))
            .children(placing.map(|note| note.pt(px(space::S))))
            .child(body)
            .into_any_element()
    }

    /// The toolbar of the selected file and its diff, `width` wide, or why there is none.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pr_diff(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        detail: &PrDetail,
        width: f32,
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
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            if let Some(ui) = shell.pr_panes.get_mut(&id) {
                                ui.model.unfold();
                                // The button goes away with the keyboard on it.
                                window.focus(&ui.focus, cx);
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
                DiffState::Waiting if self.connection.is_none() => text(NOT_CONNECTED_FILE),
                DiffState::Waiting => waiting(ui.files.diff_asked_at, "Loading…", theme),
                DiffState::Failed(error) => {
                    empty_state(theme, None, None, (*error).to_owned().into(), None)
                        .flex_1()
                        .child(
                            self.retry_button(
                                "pr-diff-retry",
                                "Retry",
                                theme,
                                cx,
                                Box::new(move |shell, window, cx| {
                                    if let Some(ui) = shell.pr_panes.get_mut(&id) {
                                        ui.model.retry_diff();
                                        window.focus(&ui.focus, cx);
                                        shell.load_pr_diff(id, window, cx);
                                    }
                                }),
                            )
                            .mt(px(space::XS)),
                        )
                        .into_any_element()
                }
                DiffState::Shown(shown) if shown.rows.is_empty() => {
                    let why = if shown.diff.too_large {
                        "This file is too large to show."
                    } else if shown.diff.binary {
                        "Binary file."
                    } else {
                        "No line changes to show."
                    };
                    let url = detail.summary.url.clone();
                    let open = shown.diff.too_large.then(|| {
                        secondary_button(
                            "pr-diff-web",
                            icon_text(Icon::ExternalLink, "Open in browser", theme.text),
                            theme,
                        )
                        .mt(px(space::XS))
                        .focusable_bordered(theme)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            if web(&url) {
                                cx.open_url(&url);
                            }
                        }))
                    });
                    // Threads on its lines are still read and answered here.
                    if ui.model.thread_rows(shown, self.diff_mode).is_empty() {
                        message(theme, None, why.into(), None)
                            .flex_1()
                            .children(open)
                            .into_any_element()
                    } else {
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .child(
                                meta_line(theme, why.into())
                                    .px(px(space::L))
                                    .pt(px(space::S)),
                            )
                            .child(self.pr_diff_lines(id, ui, shown, width, theme, window, cx))
                            .into_any_element()
                    }
                }
                DiffState::Shown(shown) => {
                    self.pr_diff_lines(id, ui, shown, width, theme, window, cx)
                }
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
            let keys = [Command::PrToggleDiffMode, Command::PrToggleWrap];
            self.diff_layout_toggles(["pr-diff-mode", "pr-diff-wrap"], keys, None, theme, cx)
        });
        let viewed = ui.model.target().takes_comments().then(|| {
            let on = ui.model.viewed(&file.path);
            let path = file.path.clone();
            let total = ui.model.files().unwrap_or_default().len();
            let count = ui.model.viewed_count();
            let label = div()
                .flex()
                .items_center()
                .gap(px(space::XS))
                .child(check_box("pr-viewed-box", on, theme))
                .child(format!("Viewed {count}/{total}"));
            match self.pr_viewed_blocked(ui) {
                Some(reason) => disabled_button("pr-viewed", label, theme, false)
                    .flex_none()
                    .tooltip(tooltip(theme, reason, "")),
                None => quiet_button("pr-viewed", label, theme)
                    .flex_none()
                    .tooltip(tooltip(
                        theme,
                        "Mark this file as viewed",
                        self.keymap.label(Command::PrToggleViewed),
                    ))
                    .focus_stop(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.toggle_pr_viewed(id, &path, window, cx);
                    })),
            }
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

    /// One list item per row of the diff, drawn from its index into `shown`, and one per card.
    #[allow(clippy::too_many_arguments)]
    fn pr_diff_lines(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        shown: &Rc<git_view::Shown>,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let state = &ui.files.diff;
        let (mode, wrap) = (self.diff_mode, self.diff_wrap);
        let rows = state.sync(ui, shown, mode, wrap);
        let unwrapped =
            (!wrap && !shown.rows.is_empty()).then(|| unwrapped_width(shown, mode, theme, window));
        let shown = Rc::clone(shown);
        let current = ui.model.hunk();
        let project = ui.project;
        let row_theme = theme.clone();
        let lines = !shown.rows.is_empty();
        let pick = ui.model.pick();
        let can_comment = ui.model.comment_blocked().is_none();
        let keys = self.keymap.label(Command::PrComment);
        let list = list(
            state.list.clone(),
            cx.processor(move |shell, index: usize, window, cx| {
                let theme = &row_theme;
                // Without a stage or discard action a span row does nothing with the project.
                let span = |at: usize, cx: &mut Context<'_, Shell>| {
                    span_row(&shown, at, current, None, "", None, project, theme, cx)
                };
                let picked = |side, line: &DiffLine| {
                    pick.is_some_and(|p| p.holds(side, line.old_line, line.new_line))
                };
                // A click picks the line, the "+" over its sign opens a comment at once.
                // `numbers` columns of line numbers are left of the sign.
                let pickable = |el: gpui::Div,
                                line: &DiffLine,
                                on: bool,
                                numbers: f32,
                                key: usize,
                                cx: &mut Context<'_, Shell>| {
                    if !can_comment {
                        return el;
                    }
                    let at = LineRef {
                        old: line.old_line,
                        new: line.new_line,
                    };
                    let add = line_add_button(("pr-add", key), theme)
                        .left(gutter_width(shown.number_width) * numbers)
                        .tooltip(tooltip(theme, "Comment on this line", keys.clone()))
                        // On the press: a click would reach the line under it first.
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |shell, _, window, cx| {
                                window.prevent_default();
                                cx.stop_propagation();
                                shell.pr_comment_at(id, at, window, cx);
                            }),
                        );
                    pick_surface(el.relative().group("pr-line"), on, theme.border)
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |shell, event: &gpui::MouseDownEvent, window, cx| {
                                window.prevent_default();
                                let extend = event.modifiers.shift;
                                shell.pr_click_line(id, at, extend, window, cx);
                            }),
                        )
                        .child(add)
                };
                let (card, outdated) = match rows.get(index) {
                    Some(&Row::Diff(at)) => {
                        return match mode {
                            DiffMode::Unified => match shown.rows.get(at) {
                                Some(git_view::DiffRow::Line(line)) => {
                                    let side = LineRef {
                                        old: line.old_line,
                                        new: line.new_line,
                                    }
                                    .side();
                                    // A pick of removed lines covers the unchanged ones between.
                                    let on = picked(side, line)
                                        || side == DiffSide::New && picked(DiffSide::Old, line);
                                    let row = unified_line(&shown, at, line, on, wrap, theme);
                                    pickable(row, line, on, 2.0, at, cx)
                                }
                                Some(_) => span(at, cx),
                                None => div(),
                            },
                            DiffMode::Split => match shown.split.get(at) {
                                Some(git_view::SplitRow::Span(at)) => span(*at, cx),
                                Some(row) => git_split_row(
                                    &shown,
                                    row,
                                    picked,
                                    wrap,
                                    theme,
                                    |half, side, line| match line {
                                        Some(line) => {
                                            let key = at * 2 + usize::from(side == DiffSide::New);
                                            let on = picked(side, line);
                                            pickable(half.flex_1(), line, on, 1.0, key, cx)
                                        }
                                        None => half,
                                    },
                                ),
                                None => div(),
                            },
                        }
                        .into_any_element();
                    }
                    Some(Row::Inline(card)) => (card, false),
                    Some(Row::Outdated(card)) => (card, true),
                    None => return div().into_any_element(),
                };
                match card {
                    Inline::Thread(thread) => shell
                        .pr_card_row(id, thread, outdated, lines, width, theme, window, cx)
                        .into_any_element(),
                    Inline::Draft(draft) => shell
                        .pr_draft_row(id, *draft, outdated, width, theme, window, cx)
                        .into_any_element(),
                }
            }),
        )
        .pb(px(space::L));
        match unwrapped {
            None => list.flex_1().min_h_0().into_any_element(),
            Some(width) => div()
                .id("pr-diff-sideways")
                .flex_1()
                .min_h_0()
                .overflow_x_scroll()
                .track_scroll(&ui.files.sideways)
                .child(list.h_full().min_w_full().w(width))
                .into_any_element(),
        }
    }
}
