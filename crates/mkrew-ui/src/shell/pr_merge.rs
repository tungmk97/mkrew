//! Merge and Checkout of a pull request: `forge.merge`, `forge.checkout`, what is asked again
//! after them, and the worktree of a checkout. The Merge dialog is drawn in `shell::pr_dialogs`;
//! what decides it is in `mkrew_ui::pr_view`. Also the palette actions of the pane that have no
//! place of their own.

use mkrew_protocol::files::{Commit, GitLogParams};
use mkrew_protocol::{AccountState, ForgeCheckoutParams, ForgeKind, PrRef, PrState, Task};
use mkrew_ui::pr_view::list;
use mkrew_ui::pr_view::pane::{self, CheckoutButton, Section, Since, Target};
use mkrew_ui::pr_view::submit::{self, AfterMerge, MergeDialog};
use mkrew_ui::worktree_dialog;
use serde::de::IgnoredAny;

use super::pr_files::{ACCOUNT_GONE, NOT_CONNECTED};
use super::pr_list::clock;
use super::pr_pane::{PrPaneUi, web};
use crate::*;

/// The daemon's words (`server/forge.rs`): a child repository has no checkout.
pub(super) const WORKSPACE_REPO_ONLY: &str =
    "Checkout works for the repository of the workspace folder only.";
pub(super) const MERGING: &str = "Merging…";
pub(super) const CHECKING_OUT: &str = "Checking out…";
const NO_WORKTREE: &str = "This pull request has no worktree.";
const NOTHING_CLOSED: &str =
    "No diff is closed here. Only the diff of a file marked as viewed is, in Files.";

impl Shell {
    /// The palette actions of the focused pane: merge, checkout, worktree, browser, refresh,
    /// unlock and the changes since the last review.
    pub(crate) fn pr_action_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(PaneKey::Pr(id)) = self.focused_key(window) else {
            return;
        };
        match command {
            Command::PrMerge => match self.pr_merge_blocked(id) {
                Some(why) => self.toast_info(why, cx),
                None => self.open_pr_merge(id, window, cx),
            },
            Command::PrCheckout => self.press_pr_checkout(id, window, cx),
            Command::PrRemoveWorktree => self.remove_pr_worktree(id, window, cx),
            Command::PrOpenBrowser => self.open_pr_in_browser(id, cx),
            Command::PrRefresh => self.refresh_pr_pane(id, window, cx),
            Command::PrSinceReview => self.show_pr_since_review(id, window, cx),
            Command::PrUnlock => self.unlock_pr_of_pane(id, window, cx),
            Command::PrOverview => self.set_pr_section(id, Section::Overview, window, cx),
            Command::PrFiles => self.set_pr_section(id, Section::Files, window, cx),
            Command::PrCommits => self.set_pr_section(id, Section::Commits, window, cx),
            Command::PrShowDiff => self.show_pr_diff(id, window, cx),
            Command::PrShowAllChanges => {
                let why = (self.pr_panes.get(&id)).map_or(Some(pane::NOT_LOADED), |ui| {
                    if self.prs.account_gone(ui.model.pr.account_id) {
                        Some(ACCOUNT_GONE)
                    } else {
                        ui.model.show_all_refused()
                    }
                });
                match why {
                    Some(why) => self.toast_info(why, cx),
                    None => self.show_pr_target(id, Target::Whole, window, cx),
                }
            }
            _ => {}
        }
    }

    /// "Show diff" of a viewed file, from the button or the palette.
    pub(super) fn show_pr_diff(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        if ui.model.section != Section::Files || !ui.model.collapsed() {
            return self.toast_info(NOTHING_CLOSED, cx);
        }
        ui.model.unfold();
        // The button goes away with the keyboard on it.
        window.focus(&ui.focus, cx);
        cx.notify();
    }

    fn open_pr_in_browser(&mut self, id: Ulid, cx: &mut Context<'_, Self>) {
        let Some(url) = (self.pr_loaded(id))
            .and_then(|ui| ui.model.detail())
            .map(|detail| detail.summary.url.clone())
        else {
            return;
        };
        if web(&url) {
            cx.open_url(&url);
        } else {
            self.toast_info("The host gave no web address for this pull request.", cx);
        }
    }

    /// Asks the host again for what the pane shows.
    fn refresh_pr_pane(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(account) = self.pr_loaded(id).map(|ui| ui.model.pr.account_id) else {
            return;
        };
        if self.connection.is_none() {
            return self.toast_info(NOT_CONNECTED, cx);
        }
        // A signed-out account refreshes nothing until the user signs in (spec §9).
        let signed_out = (self.prs.account(account))
            .filter(|a| a.state == AccountState::SignedOut)
            .and_then(|a| list::note(a, clock));
        if let Some(note) = signed_out {
            return self.toast_info(note.text, cx);
        }
        self.load_pr_pane(id, window, cx);
    }

    /// "Changes since my last review".
    fn show_pr_since_review(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.pr_loaded(id) else {
            return;
        };
        let Some(detail) = ui.model.detail() else {
            return;
        };
        match pane::since(detail) {
            Since::Hidden if detail.reviewed_head.is_none() => {
                self.toast_info("You have not reviewed this pull request yet.", cx);
            }
            Since::Hidden => self.toast_info("Nothing changed since your last review.", cx),
            Since::Offer(_) if ui.model.rewritten() => self.toast_info(pane::REWRITTEN, cx),
            Since::Offer(head) => self.show_pr_target(id, Target::Since(head), window, cx),
        }
    }

    /// Whether the palette lists the actions of the pane with the keyboard.
    pub(crate) fn pr_action_offered(&self, window: &Window) -> bool {
        matches!(self.focused_key(window), Some(PaneKey::Pr(id)) if self.pr_loaded(id).is_some())
    }

    /// The pane, when its pull request is loaded and its account is still connected.
    pub(super) fn pr_loaded(&self, id: Ulid) -> Option<&PrPaneUi> {
        (self.pr_panes.get(&id)).filter(|ui| {
            ui.model.detail().is_some() && !self.prs.account_gone(ui.model.pr.account_id)
        })
    }

    /// Why Merge of the pane `id` cannot be pressed.
    pub(super) fn pr_merge_blocked(&self, id: Ulid) -> Option<String> {
        let ui = self.pr_loaded(id)?;
        if self.pr_merging.running(&ui.model.pr) {
            return Some(MERGING.to_owned());
        }
        let limits = &ui.model.detail()?.limits;
        self.pr_write_blocked(&ui.model.pr)
            .or_else(|| submit::merge_refused(limits).map(str::to_owned))
    }

    pub(super) fn open_pr_merge(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Dialogs are drawn by the primary Space window only.
        if self.host_of(window) != self.primary_host() {
            return self.in_window(self.primary_host(), cx, move |shell, window, cx| {
                window.activate_window();
                shell.open_pr_merge(id, window, cx);
            });
        }
        if self.modal_open() || self.pr_merge_blocked(id).is_some() {
            return;
        }
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        let Some(detail) = ui.model.detail() else {
            return;
        };
        let summary = &detail.summary;
        let (head, target) = (summary.head.clone(), summary.target_branch.clone());
        let Some(dialog) = MergeDialog::new(head, target, &detail.limits) else {
            return;
        };
        ui.notice = None;
        self.close_menus();
        self.pr_merge = Some((id, dialog));
        self.dialog_serial += 1;
        window.focus(&self.dialog_focus, cx);
        // After the dialog is there: with no daemon the answer comes within the call. The
        // pane may not have asked yet, it does so only after the host's refresh.
        self.load_pr_review(id, window, cx);
        cx.notify();
    }

    pub(super) fn close_pr_merge(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.pr_merge.take().is_some() {
            self.focus_pane(window, cx);
            cx.notify();
        }
    }

    /// The kind of the account, for names only; a removed one keeps a name to show.
    pub(super) fn pr_kind(&self, id: Ulid) -> ForgeKind {
        (self.pr_panes.get(&id))
            .and_then(|ui| self.prs.account(ui.model.pr.account_id))
            .map_or(ForgeKind::Github, |account| account.kind)
    }

    /// Why Merge of the open dialog cannot be pressed.
    pub(super) fn pr_merge_dialog_blocked(&self, id: Ulid, dialog: &MergeDialog) -> Option<String> {
        let ui = self.pr_panes.get(&id)?;
        let detail = ui.model.detail()?;
        let down = self.pr_write_blocked(&ui.model.pr);
        let summary = &detail.summary;
        dialog.blocked(
            &summary.head,
            &summary.target_branch,
            &detail.limits,
            down.as_deref(),
        )
    }

    /// One press, one `forge.merge`; nothing of it is sent again by itself.
    pub(super) fn press_pr_merge(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((id, dialog)) = self.pr_merge.as_ref() else {
            return;
        };
        let id = *id;
        if self.pr_merge_dialog_blocked(id, dialog).is_some() {
            return;
        }
        let Some(pr) = self.pr_panes.get(&id).map(|ui| ui.model.pr.clone()) else {
            return;
        };
        let Some((_, dialog)) = self.pr_merge.as_mut() else {
            return;
        };
        if !self.pr_merging.begin(&pr) {
            return;
        }
        let Some(params) = dialog.begin(&pr) else {
            return self.pr_merging.end(&pr);
        };
        // The button is off now: the keyboard goes back to the dialog.
        window.focus(&self.dialog_focus, cx);
        cx.notify();
        let head = params.head.clone();
        self.forge_request::<IgnoredAny>(
            Request::ForgeMerge(params),
            move |shell, got, window, cx| {
                shell.pr_merging.end(&pr);
                shell.pr_merged(id, &head, got.map(drop), window, cx);
                cx.notify();
            },
            window,
            cx,
        );
    }

    /// The answer of `forge.merge` of the pane `id`.
    fn pr_merged(
        &mut self,
        id: Ulid,
        head: &str,
        got: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let open = (self.pr_merge.as_ref()).is_some_and(|(pane, d)| *pane == id && d.sending());
        let kind = self.pr_kind(id);
        if let Err(error) = &got {
            tracing::warn!("forge.merge failed: {error}");
        }
        let after = submit::after_merge(got, open, kind);
        if open && !matches!(after, AfterMerge::InDialog(_)) {
            self.close_pr_merge(window, cx);
        }
        // What the pane says afterwards; `None` = the dialog says it, or nothing is wrong.
        let notice = match after {
            AfterMerge::Done => {
                self.toast_info("Merged", cx);
                None
            }
            AfterMerge::NewCommits(notice) => {
                if let Some(ui) = self.pr_panes.get_mut(&id) {
                    ui.model.head_moved(head);
                }
                Some(notice)
            }
            AfterMerge::InDialog(error) => {
                if let Some((_, dialog)) = self.pr_merge.as_mut() {
                    dialog.failed(error);
                }
                None
            }
            AfterMerge::Cut(notice) | AfterMerge::InPane(notice) => Some(notice),
        };
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            if let Some(notice) = notice {
                self.toast_error(format!("Cannot merge: {notice}"), cx);
            }
            return;
        };
        ui.notice = notice;
        // With no daemon the reconnect loads it.
        if self.connection.is_none() {
            return;
        }
        // The state, the head and the limits as they are now.
        self.ask_pr_detail(
            id,
            true,
            move |shell, window, cx| shell.load_pr_review(id, window, cx),
            window,
            cx,
        );
    }

    /// What the Checkout button of the pane is.
    pub(super) fn pr_checkout_button(&self, ui: &PrPaneUi) -> CheckoutButton {
        let task = ui.model.detail().and_then(|d| d.checkout_task);
        let running = self.pr_checking_out.running(&ui.model.pr);
        pane::checkout_button(running, task, self.board.tasks())
    }

    /// "Checkout" or "Open worktree": one request per pull request, none for a worktree that
    /// is there.
    pub(super) fn press_pr_checkout(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_loaded(id) else {
            return;
        };
        match self.pr_checkout_button(ui) {
            // Only the palette gets here: the button is off.
            CheckoutButton::Running => return self.toast_info(CHECKING_OUT, cx),
            CheckoutButton::Open { task, project } => {
                return self.open_worktree_git(project, task, window, cx);
            }
            CheckoutButton::Checkout => {}
        }
        if !ui.model.at.repo.is_empty() {
            return self.toast_info(WORKSPACE_REPO_ONLY, cx);
        }
        let pr = ui.model.pr.clone();
        let params = ForgeCheckoutParams {
            at: ui.model.at.clone(),
            pr: pr.clone(),
        };
        if !self.pr_checking_out.begin(&pr) {
            return;
        }
        if let Some(ui) = self.pr_panes.get_mut(&id) {
            ui.notice = None;
            // The button goes away with the keyboard on it.
            window.focus(&ui.focus, cx);
        }
        cx.notify();
        self.forge_request::<Task>(
            Request::ForgeCheckout(params),
            move |shell, got, window, cx| shell.pr_checked_out(id, &pr, got, window, cx),
            window,
            cx,
        );
    }

    fn pr_checked_out(
        &mut self,
        id: Ulid,
        pr: &PrRef,
        got: Result<Task, String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A checkout can take long: the worktree opens only over the pane that still has the
        // keyboard of the active window, and not while a field there is being typed in.
        let waited_for = window.is_window_active()
            && self.focused_pr_field(window).is_none()
            && self.prs_on_screen().contains(&id)
            && (self.pr_panes.get(&id)).is_some_and(|ui| ui.focus.contains_focused(window, cx));
        self.pr_checking_out.end(pr);
        cx.notify();
        match got {
            Ok(task) => {
                let (project_id, task_id) = (task.project_id, task.id);
                // Its event may come after the answer: the views look the task up.
                self.board.apply(&Event::TaskUpdated(task));
                // The answer names no pull request: its panes ask which task it checked out.
                if self.connection.is_some() {
                    let panes: Vec<Ulid> = (self.pr_panes.iter())
                        .filter(|(_, ui)| ui.model.pr == *pr)
                        .map(|(pane, _)| *pane)
                        .collect();
                    for pane in panes {
                        self.ask_pr_detail(pane, false, |_, _, _| {}, window, cx);
                    }
                }
                if waited_for {
                    self.open_worktree_git(project_id, task_id, window, cx);
                } else {
                    self.toast_info("The worktree is ready", cx);
                }
            }
            Err(error) => {
                tracing::warn!("forge.checkout failed: {error}");
                let error = pane::checkout_failed(error);
                match self.pr_panes.get_mut(&id) {
                    Some(ui) => ui.notice = Some(error),
                    None => self.toast_error(format!("Cannot check out: {error}"), cx),
                }
            }
        }
    }

    /// Asks the history of the checkout's worktree, to say when it lacks the head.
    pub(super) fn check_pr_checkout(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_loaded(id) else {
            return;
        };
        // The worktree is the task's, in whichever workspace it was made.
        let CheckoutButton::Open { task, project } = self.pr_checkout_button(ui) else {
            return;
        };
        let Some(detail) = ui.model.detail() else {
            return;
        };
        // A merged or closed one needs no newer commit.
        if detail.summary.state != PrState::Open {
            return;
        }
        let head = detail.summary.head.clone();
        let params = GitLogParams {
            project_id: project,
            worktree_task_id: Some(task),
            repo: None,
            limit: GitLogParams::DEFAULT_LIMIT,
            path: None,
        };
        self.forge_request::<Vec<Commit>>(
            Request::GitLog(params),
            move |shell, got, _, cx| {
                let Some(ui) = shell.pr_panes.get_mut(&id) else {
                    return;
                };
                // Another head by now: its own answer follows.
                let detail = ui.model.detail().filter(|d| d.summary.head == head);
                let Some(commits) = detail.map(|d| d.commits.as_slice()) else {
                    return;
                };
                match got {
                    Ok(log) => {
                        let limit = GitLogParams::DEFAULT_LIMIT;
                        let older = pane::older_checkout(&head, &log, limit, commits);
                        let older = older.then_some(task);
                        if ui.older_checkout != older {
                            ui.older_checkout = older;
                            cx.notify();
                        }
                    }
                    Err(error) => tracing::warn!("git.log of a checkout failed: {error}"),
                }
            },
            window,
            cx,
        );
    }

    /// The existing removal of a task's worktree, with its own questions.
    pub(super) fn remove_pr_worktree(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.host_of(window) != self.primary_host() {
            return self.in_window(self.primary_host(), cx, move |shell, window, cx| {
                window.activate_window();
                shell.remove_pr_worktree(id, window, cx);
            });
        }
        if self.modal_open() {
            return;
        }
        let Some(ui) = self.pr_loaded(id) else {
            return;
        };
        let CheckoutButton::Open { task, .. } = self.pr_checkout_button(ui) else {
            return self.toast_info(NO_WORKTREE, cx);
        };
        self.open_worktree_dialog(worktree_dialog::Kind::Remove, task, window, cx);
    }

    /// Why nothing is written to `pr` any more: the newest of its panes knows its state.
    pub(super) fn pr_over(&self, pr: &PrRef) -> Option<String> {
        let detail = (self.pr_panes.values())
            .filter(|ui| ui.model.pr == *pr)
            .filter_map(|ui| ui.model.detail())
            .max_by_key(|detail| detail.loaded_at)?;
        let kind = self.prs.account(pr.account_id)?.kind;
        submit::over(detail.summary.state, kind)
    }
}
