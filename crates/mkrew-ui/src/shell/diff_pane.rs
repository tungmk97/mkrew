//! The Diff leaf (spec 2026-11-23 §4.4, §5): opening it, the list state of its pane, the pane.

use crate::*;

/// The diff list of one workspace's Diff leaf: the `git_diff_*` fields `Shell` held while the
/// diff was a view of its own. One per workspace, so a diff pane in a detached window
/// and one in a Space window (two workspaces) never share it.
pub(crate) struct DiffViewState {
    /// The diff rows (a variable-height list: wrapped lines are taller).
    pub(crate) list: ListState,
    /// What `list` was last laid out for (another resets it). The diff is held, so another one
    /// never has its address.
    pub(crate) layout: RefCell<Option<(Rc<git_view::Shown>, DiffMode, git_view::DiffPlace)>>,
    /// What changes row heights in place (wrap, picked lines: remeasured).
    pub(crate) looks: Cell<Option<(bool, Option<Selection>)>>,
    /// A row to scroll to once the list is laid out for the shown diff.
    pub(crate) scroll_to: Cell<Option<usize>>,
    /// A diff row to scroll into view once the list is laid out (a keyboard pick moved).
    pub(crate) reveal: Cell<Option<usize>>,
}

impl DiffViewState {
    pub(crate) fn new() -> DiffViewState {
        DiffViewState {
            list: ListState::new(0, ListAlignment::Top, px(theme::GIT_DIFF_OVERDRAW)),
            layout: RefCell::new(None),
            looks: Cell::new(None),
            scroll_to: Cell::new(None),
            reveal: Cell::new(None),
        }
    }

    /// Brings `list` up to date with `shown` as it is drawn now: reset for another diff or mode
    /// (a changed diff of the same file in the same [`git_view::DiffPlace`] of `view` keeps its
    /// top row), remeasured when Wrap or the picked lines change, then the row that was asked
    /// for.
    pub(crate) fn sync(
        &self,
        view: &GitView,
        shown: &Rc<git_view::Shown>,
        mode: DiffMode,
        wrap: bool,
        picked: Option<Selection>,
    ) {
        let mut layout = self.layout.borrow_mut();
        let mut row = self.scroll_to.take();
        // The place only changes along with the diff: it is built when the list is laid out.
        if !matches!(&*layout, Some((laid, at, _)) if Rc::ptr_eq(laid, shown) && *at == mode) {
            let place = view.diff_place();
            let was = (layout.as_ref())
                .filter(|(_, at, was)| *at == mode && *was == place)
                .map(|(laid, ..)| (&**laid, self.list.logical_scroll_top().item_ix));
            row = Some(git_view::top_row(was, shown, mode, row));
            *layout = Some((Rc::clone(shown), mode, place));
            self.looks.set(Some((wrap, picked)));
            self.list.reset(shown.list_len(mode));
        } else if self.looks.get() != Some((wrap, picked)) {
            self.looks.set(Some((wrap, picked)));
            self.list.remeasure();
        }
        if let Some(item_ix) = row {
            self.list.scroll_to(ListOffset {
                item_ix,
                offset_in_item: px(0.),
            });
        }
        if let Some(row) = self.reveal.take() {
            self.list.scroll_to_reveal_item(row);
        }
    }
}

impl Shell {
    /// A Diff leaf of `host`'s workspace is drawn: in that Space window's tab in front, or in
    /// the tab a visible detached window shows.
    pub(crate) fn diff_on_screen(&self, host: HostId) -> bool {
        self.leaf_on_screen(host, &PaneKey::Diff)
    }

    /// [`Self::diff_on_screen`] for any leaf.
    pub(crate) fn leaf_on_screen(&self, host: HostId, key: &PaneKey) -> bool {
        let Some(project_id) = self.workspace_of(host) else {
            return false;
        };
        let Some(tabs) = self.tabs.get(&project_id) else {
            return false;
        };
        let holds = |tab: &Tab| tab.shown().contains(key);
        let in_front = self.view(host) == View::Terminals && tabs.active().is_some_and(holds);
        in_front
            || (self.detached.visible_tabs().into_iter()).any(
                |DockTab::Terminal { project, tab_id }| {
                    project == project_id && tabs.tab(tab_id).is_some_and(holds)
                },
            )
    }

    /// Gives every workspace that holds a Diff leaf its list state (a leaf restored from the
    /// saved layout never went through `open_diff`) and drops the state of one that no longer
    /// does. Called at the start of every window's render, which has `&mut self`.
    pub(crate) fn ensure_diff_views(&mut self) {
        self.diff_views.retain(|id, _| {
            self.tabs
                .get(id)
                .is_some_and(|tabs| tabs.tab_with(&PaneKey::Diff).is_some())
        });
        for (id, tabs) in &self.tabs {
            if tabs.tab_with(&PaneKey::Diff).is_some() {
                self.diff_views
                    .entry(*id)
                    .or_insert_with(DiffViewState::new);
            }
        }
    }

    /// Opens the diff of the Git panel's selection as a leaf (`place`: a new tab after the
    /// active one, or a split of a pane). One Diff leaf per workspace: when it is open
    /// already, its tab comes forward and its pane gets the focus (`place_leaf`). `project_id`
    /// is the active workspace (every opener activates it first). Git loads when the leaf
    /// comes on screen (`sync_panes`).
    pub(crate) fn open_diff(
        &mut self,
        project_id: Ulid,
        place: documents::Place,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A detached window has no Git panel: the workspace's Space window opens it.
        if !self.acts_here(project_id, window) {
            return self.in_workspace(project_id, window, cx, move |shell, window, cx| {
                shell.open_diff(project_id, place, window, cx);
            });
        }
        if self.view(self.space_host(window)) != View::Terminals {
            self.show_view(View::Terminals, window, cx);
        }
        self.place_leaf(project_id, Leaf::diff(), place, window, cx);
    }

    /// The Diff leaf's content: the selected file's diff card (toolbar, diff, comment margin).
    /// The pane carries the `"Git"` key context. While the panel's Git tab is not drawn it
    /// also holds the Git keyboard (`git_focus`); one element tracks `git_focus` per frame.
    pub(crate) fn render_diff_pane(
        &self,
        project_id: Ulid,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        // A Diff leaf of another workspace (torn off to a window while the Space window shows
        // a different one): Git and its keys belong to the active workspace only, so this
        // pane never acts on the wrong one.
        if self.workspace_in(window) != Some(project_id) {
            return message(
                theme,
                None,
                "This diff belongs to another workspace.".into(),
                Some("Switch to that workspace to review its changes.".into()),
            )
            .size_full()
            .child(
                button("diff-switch-workspace", "Switch to workspace", theme, true).on_click(
                    cx.listener(move |shell, _, window, cx| {
                        let ctrl = window.modifiers().secondary();
                        shell.route_workspace(project_id, Then::Nothing, ctrl, None, window, cx);
                    }),
                ),
            )
            .into_any_element();
        }
        let Some(view) = self.git.get(&project_id) else {
            return message(theme, None, "Loading changes…".into(), None)
                .size_full()
                .into_any_element();
        };
        let card = self
            .render_git_diff(project_id, view, theme, window, cx)
            .key_context(GIT_CONTEXT);
        let card = if self.git_panel_shown(self.space_host(window)) {
            card
        } else {
            card.track_focus(&self.git_focus)
                .on_key_down(cx.listener(Self::git_key_down))
        };
        div()
            .size_full()
            .min_w_0()
            .flex()
            .font_family(theme.ui_font_family.clone())
            .child(card)
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkrew_protocol::{ChangeKind, ChangedFile, DiffLine, DiffLineKind, GitStatus, Hunk};
    use mkrew_ui::git_view::{Group, Origin, Section, Target};

    /// A view listing `a.rs` as staged, unstaged and changed against base.
    fn loaded(view: &mut GitView) {
        assert!(view.begin_status().is_some());
        let files = vec![ChangedFile {
            path: "a.rs".into(),
            old_path: None,
            kind: ChangeKind::Modified,
            added: Some(1),
            removed: Some(0),
        }];
        view.status_loaded(Ok(GitStatus {
            staged: files.clone(),
            unstaged: files.clone(),
            against_base: files,
            ..GitStatus::default()
        }));
    }

    /// `lines` added lines of `a.rs` answer for the selected file, and the list draws them.
    fn draw(state: &DiffViewState, view: &mut GitView, lines: u32) {
        let target = view.selected.clone().expect("a selected file");
        let diff = FileDiff {
            path: "a.rs".into(),
            hunks: vec![Hunk {
                old_start: 1,
                old_lines: 0,
                new_start: 1,
                new_lines: lines,
                header: "@@".into(),
                lines: (1..=lines)
                    .map(|n| DiffLine {
                        kind: DiffLineKind::Add,
                        old_line: None,
                        new_line: Some(n),
                        text: format!("line {n}"),
                        crlf: false,
                        no_newline: false,
                    })
                    .collect(),
            }],
            ..FileDiff::default()
        };
        view.begin_diff();
        view.diff_loaded(&target, Ok(git_view::Shown::new(diff)));
        let git_view::Diff::Shown(shown) = &view.diff else {
            panic!("no diff shown");
        };
        state.sync(view, shown, DiffMode::Unified, false, None);
    }

    fn top(state: &DiffViewState) -> usize {
        state.list.logical_scroll_top().item_ix
    }

    /// The working diff of `a.rs` (unstaged) drawn and scrolled to row 12.
    fn scrolled() -> (DiffViewState, GitView) {
        let (state, mut view) = (DiffViewState::new(), GitView::new(Ulid::new(), None));
        loaded(&mut view);
        view.select(Target {
            group: Group::Unstaged,
            path: "a.rs".into(),
            commit: None,
        });
        draw(&state, &mut view, 40);
        state.list.scroll_to(ListOffset {
            item_ix: 12,
            offset_in_item: px(0.),
        });
        (state, view)
    }

    #[test]
    fn a_changed_diff_keeps_the_top_row() {
        let (state, mut view) = scrolled();
        draw(&state, &mut view, 50);
        assert_eq!(top(&state), 12);
    }

    #[test]
    fn staging_the_file_keeps_the_top_row() {
        let (state, mut view) = scrolled();
        view.select(Target {
            group: Group::Staged,
            path: "a.rs".into(),
            commit: None,
        });
        draw(&state, &mut view, 50);
        assert_eq!(top(&state), 12);
    }

    #[test]
    fn the_same_file_in_another_section_or_since_another_commit_starts_at_the_top() {
        let (state, mut view) = scrolled();
        view.show(Section::Base);
        loaded(&mut view);
        draw(&state, &mut view, 40);
        assert_eq!(top(&state), 0, "against base");
        for checkpoint in ["one", "two"] {
            state.list.scroll_to(ListOffset {
                item_ix: 12,
                offset_in_item: px(0.),
            });
            view.show_since(Since {
                origin: Origin::Task(Ulid::new()),
                label: String::new(),
                checkpoint: checkpoint.into(),
            });
            loaded(&mut view);
            draw(&state, &mut view, 40);
            assert_eq!(top(&state), 0, "since {checkpoint}");
        }
    }

    #[test]
    fn the_same_file_of_another_repository_starts_at_the_top() {
        let (state, view) = scrolled();
        let mut other = GitView::new(view.project_id, None);
        other.repo = Some("child".into());
        loaded(&mut other);
        other.select(view.selected.clone().expect("a selected file"));
        draw(&state, &mut other, 40);
        assert_eq!(top(&state), 0);
    }
}
