//! Merge and Checkout of a pull request: `forge.merge`, `forge.checkout`, what is asked again
//! after them, and the worktree of a checkout. The Merge dialog is drawn in `shell::pr_dialogs`;
//! what decides it is in `mkrew_ui::pr_view`.

use mkrew_protocol::files::{Commit, GitLogParams};
use mkrew_protocol::{ForgeCheckoutParams, ForgeKind, PrRef, PrState, Task};
use mkrew_ui::pr_view::long_noun;
use mkrew_ui::pr_view::pane::{self, CheckoutButton, HEAD_MOVED};
use mkrew_ui::pr_view::reply::answer_lost;
use mkrew_ui::pr_view::submit::{self, MergeDialog};
use mkrew_ui::worktree_dialog;
use serde::de::IgnoredAny;

use super::pr_pane::PrPaneUi;
use crate::*;

/// The daemon's words (`server/forge.rs`): a child repository has no checkout.
pub(super) const WORKSPACE_REPO_ONLY: &str =
    "Checkout works for the repository of the workspace folder only.";
pub(super) const MERGING: &str = "Merging…";
const NO_WORKTREE: &str = "This pull request has no worktree.";

impl Shell {
    /// "Merge", "Checkout" and "Remove the worktree" of the palette, on the focused pane.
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
            _ => {}
        }
    }

    /// Whether the palette lists the actions of the pane with the keyboard.
    pub(crate) fn pr_action_offered(&self, window: &Window) -> bool {
        matches!(self.focused_key(window), Some(PaneKey::Pr(id)) if self.pr_loaded(id).is_some())
    }

    /// The pane, when its pull request is loaded and its account is still connected.
    fn pr_loaded(&self, id: Ulid) -> Option<&PrPaneUi> {
        (self.pr_panes.get(&id)).filter(|ui| {
            ui.model.detail().is_some() && !self.prs.account_gone(ui.model.pr.account_id)
        })
    }

    /// Why Merge of the pane `id` cannot be pressed.
    pub(super) fn pr_merge_blocked(&self, id: Ulid) -> Option<String> {
        let ui = self.pr_loaded(id)?;
        if self.pr_merging.contains(&ui.model.pr) {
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
        let Some(dialog) = MergeDialog::new(detail.summary.head.clone(), &detail.limits) else {
            return;
        };
        ui.notice = None;
        self.close_menus();
        self.pr_merge = Some((id, dialog));
        self.dialog_serial += 1;
        window.focus(&self.dialog_focus, cx);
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
        dialog.blocked(&detail.summary.head, &detail.limits, down.as_deref())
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
        if self.pr_merging.contains(&pr) {
            return;
        }
        let Some((_, dialog)) = self.pr_merge.as_mut() else {
            return;
        };
        let Some(params) = dialog.begin(&pr) else {
            return;
        };
        // The button is off now: the keyboard goes back to the dialog.
        window.focus(&self.dialog_focus, cx);
        self.pr_merging.insert(pr.clone());
        cx.notify();
        let head = params.head.clone();
        self.forge_request::<IgnoredAny>(
            Request::ForgeMerge(params),
            move |shell, got, window, cx| {
                shell.pr_merging.remove(&pr);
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
        // What the pane says afterwards; `None` = the dialog keeps it, or nothing is wrong.
        let notice = match got {
            Ok(()) => {
                if open {
                    self.close_pr_merge(window, cx);
                }
                self.toast_info("Merged", cx);
                None
            }
            // The user has not seen that head.
            Err(error) if error == HEAD_MOVED => {
                if open {
                    self.close_pr_merge(window, cx);
                }
                if let Some(ui) = self.pr_panes.get_mut(&id) {
                    ui.model.head_moved(head);
                }
                Some(format!("The {} has new commits.", long_noun(kind)))
            }
            Err(error) if answer_lost(&error) => {
                if open {
                    self.close_pr_merge(window, cx);
                }
                Some(mkrew_ui::pr_view::reply::CUT.to_owned())
            }
            Err(error) => match self.pr_merge.as_mut() {
                Some((_, dialog)) if open => {
                    dialog.failed(error);
                    None
                }
                _ => Some(error),
            },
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

    /// What the Checkout button of the pane `id` is.
    pub(super) fn pr_checkout_button(&self, ui: &PrPaneUi) -> CheckoutButton {
        let task = ui.model.detail().and_then(|d| d.checkout_task);
        pane::checkout_button(ui.checking_out, task, self.board.tasks())
    }

    /// "Checkout" or "Open worktree": one request per press, none for a worktree that is there.
    pub(super) fn press_pr_checkout(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_loaded(id) else {
            return;
        };
        let project_id = ui.project;
        match self.pr_checkout_button(ui) {
            CheckoutButton::Running => return,
            CheckoutButton::Open(task_id) => {
                return self.open_worktree_git(project_id, task_id, window, cx);
            }
            CheckoutButton::Checkout => {}
        }
        if !ui.model.at.repo.is_empty() {
            return self.toast_info(WORKSPACE_REPO_ONLY, cx);
        }
        let params = ForgeCheckoutParams {
            at: ui.model.at.clone(),
            pr: ui.model.pr.clone(),
        };
        if let Some(ui) = self.pr_panes.get_mut(&id) {
            ui.checking_out = true;
            ui.notice = None;
            // The button goes away with the keyboard on it.
            window.focus(&ui.focus, cx);
        }
        cx.notify();
        self.forge_request::<Task>(
            Request::ForgeCheckout(params),
            move |shell, got, window, cx| shell.pr_checked_out(id, got, window, cx),
            window,
            cx,
        );
    }

    fn pr_checked_out(
        &mut self,
        id: Ulid,
        got: Result<Task, String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let shown = self.prs_on_screen().contains(&id);
        if let Some(ui) = self.pr_panes.get_mut(&id) {
            ui.checking_out = false;
        }
        cx.notify();
        match got {
            Ok(task) => {
                let (project_id, task_id) = (task.project_id, task.id);
                // Its event may come after the answer: the views look the task up.
                self.board.apply(&Event::TaskUpdated(task));
                // The answer names no pull request: the pane asks which task it checked out.
                if self.connection.is_some() && self.pr_panes.contains_key(&id) {
                    self.ask_pr_detail(id, false, |_, _, _| {}, window, cx);
                }
                // A checkout can take long: nobody is pulled back from somewhere else.
                if shown {
                    self.open_worktree_git(project_id, task_id, window, cx);
                } else {
                    self.toast_info("The worktree is ready", cx);
                }
            }
            Err(error) => {
                tracing::warn!("forge.checkout failed: {error}");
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
        let CheckoutButton::Open(task_id) = self.pr_checkout_button(ui) else {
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
            project_id: ui.project,
            worktree_task_id: Some(task_id),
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
                if (ui.model.detail()).is_none_or(|d| d.summary.head != head) {
                    return;
                }
                match got {
                    Ok(log) => {
                        let older = pane::older_checkout(&head, &log).then_some(task_id);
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
        let CheckoutButton::Open(task_id) = self.pr_checkout_button(ui) else {
            return self.toast_info(NO_WORKTREE, cx);
        };
        self.open_worktree_dialog(worktree_dialog::Kind::Remove, task_id, window, cx);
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
