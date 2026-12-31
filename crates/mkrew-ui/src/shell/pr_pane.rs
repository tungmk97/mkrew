//! The pull request pane: its state per leaf, what it asks the daemon, and how it is drawn.
//! The rules are in `mkrew_ui::pr_view::pane`.

use mkrew_protocol::{
    ForgeKind, ForgePrParams, ForgeViewingParams, PrDetail, PrRef, PrReview, RepoRef,
};
use mkrew_ui::db_view;
use mkrew_ui::pr_view::pane::{self, OverviewItem, PrPane, Section, Target};
use mkrew_ui::pr_view::{noun, number};

use super::pr_drafts::DraftCard;
use super::pr_files::{ACCOUNT_GONE, PrFilesUi};
use super::pr_threads::{CardUi, Overview};
use crate::*;
use mkrew_ui::pr_view::reply::PrField;

pub(crate) struct PrPaneUi {
    pub(crate) project: Ulid,
    pub(crate) model: PrPane,
    pub(crate) focus: FocusHandle,
    pub(super) overview: Overview,
    /// The keyboard of each thread's reply field.
    pub(super) cards: HashMap<String, CardUi>,
    /// The keyboard of each draft's field.
    pub(super) draft_cards: HashMap<Ulid, DraftCard>,
    /// The draft whose field had the keyboard last.
    pub(super) last_draft: Option<Ulid>,
    /// The thread "Fold or open" acted on last: the next press goes on from it.
    pub(super) last_fold: Option<String>,
    pub(crate) files: PrFilesUi,
    pub(super) commits: UniformListScrollHandle,
    /// What the tab says: number and title.
    title: String,
    /// The task whose worktree lacks the head of the pull request.
    pub(super) older_checkout: Option<Ulid>,
    /// Why the last merge or checkout did not happen, where no dialog says it.
    pub(super) notice: Option<String>,
}

/// `#12 Add retry`, or `PR #12` before the title is known.
fn pane_title(kind: ForgeKind, pr: &PrRef, title: Option<&str>) -> String {
    let at = number(kind, pr.number);
    match title {
        Some(title) => format!("{at} {title}"),
        None => format!("{} {at}", noun(kind)),
    }
}

/// Host text is untrusted: only web links open.
pub(crate) fn web(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

impl Shell {
    /// Opens a pull request: its pane in the workspace of `at`, the one it has already if any;
    /// `thread` is shown in it.
    pub(crate) fn open_pr(
        &mut self,
        at: RepoRef,
        pr: PrRef,
        thread: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let project_id = at.project_id;
        self.intent.raise();
        // A workspace whose tabs are not there yet: they come first.
        if !self.tabs.contains_key(&project_id) {
            self.in_workspace(project_id, window, cx, |_, _, _| {});
            // After its own step there, which counts as the user's.
            self.pr_reveal = Some((self.intent.raise(), at, pr, thread));
            return self.load_tabs(project_id, cx);
        }
        if let Some(id) = self.pr_leaf(project_id, &pr) {
            if let Some(ui) = self.pr_panes.get_mut(&id) {
                // Asked again as it comes on screen, also when it is there already (spec §7).
                ui.model.on_screen(false);
                if let Some(thread) = thread {
                    ui.model.open_thread(thread);
                    self.pr_show(id, window, cx);
                }
            } else {
                self.pr_opening.keep(project_id, &pr, thread);
            }
            return self.show_pane_in_workspace(project_id, PaneKey::Pr(id), window, cx);
        }
        if !self.pr_opening.begin(project_id, &pr, thread) {
            return;
        }
        let leaf = Leaf::Pr {
            pr,
            repo: at.repo,
            id: Ulid::new(),
        };
        self.place_new_leaf(leaf, None, Some(project_id), window, cx);
    }

    /// The pane of `pr` in the workspace.
    fn pr_leaf(&self, project_id: Ulid, pr: &PrRef) -> Option<Ulid> {
        self.tabs.get(&project_id)?.tabs().iter().find_map(|tab| {
            let layout = tab.layout()?;
            (tab.keys().into_iter()).find_map(|key| match layout.leaf_of(&key) {
                Some(Leaf::Pr { pr: shown, id, .. }) if shown == pr => Some(*id),
                _ => None,
            })
        })
    }

    /// "Open again" of pane `id`, whose account is gone: the same tab shows `pr`, the pull
    /// request under the new account. A pane that already shows it is gone to instead, and
    /// one with typed replies stays as it is, so that they can still be read.
    pub(super) fn reopen_pr(
        &mut self,
        id: Ulid,
        pr: PrRef,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get(&id) else {
            return;
        };
        let (project, at) = (ui.project, ui.model.at.clone());
        if !self.prs.replies_of(&ui.model.pr).is_empty() || self.pr_leaf(project, &pr).is_some() {
            return self.open_pr(at, pr, None, window, cx);
        }
        let write = self.tabs.get_mut(&project).and_then(|tabs| {
            tabs.update_leaf(&PaneKey::Pr(id), |leaf| {
                if let Leaf::Pr { pr: shown, .. } = leaf {
                    *shown = pr;
                }
            })
        });
        let Some(write) = write else {
            return;
        };
        self.pr_panes.remove(&id);
        self.save_layout(project, write, window, cx);
        self.sync_prs(window, cx);
        cx.notify();
    }

    /// Every pull request leaf has its state and only those; one that came on screen loads.
    pub(crate) fn sync_prs(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let mut leaves = HashSet::new();
        let mut new = Vec::new();
        for (project, tabs) in &self.tabs {
            // Tabs still loading list no leaves yet: their panes keep their state.
            if self.loading_tabs.contains(project) {
                continue;
            }
            for tab in tabs.tabs() {
                let Some(layout) = tab.layout() else { continue };
                for key in tab.keys() {
                    if let Some(Leaf::Pr { pr, repo, id }) = layout.leaf_of(&key) {
                        leaves.insert(*id);
                        if !self.pr_panes.contains_key(id) {
                            let at = RepoRef {
                                project_id: *project,
                                repo: repo.clone(),
                            };
                            new.push((*id, pr.clone(), at));
                        }
                    }
                }
            }
        }
        let (tabs, loading) = (&self.tabs, &self.loading_tabs);
        let open = self.pr_panes.len();
        self.pr_panes.retain(|id, ui| {
            !db_view::pane_is_gone(
                leaves.contains(id),
                tabs.contains_key(&ui.project),
                loading.contains(&ui.project),
            )
        });
        // A dialog of a pane that is gone would keep the keyboard with nothing drawn.
        if (self.pr_submit.as_ref()).is_some_and(|d| !self.pr_panes.contains_key(&d.pane)) {
            self.close_pr_submit(window, cx);
        }
        if (self.pr_merge.as_ref()).is_some_and(|(id, _)| !self.pr_panes.contains_key(id)) {
            self.close_pr_merge(window, cx);
        }
        // A pane closed: what was typed in it is on the disk.
        if self.pr_panes.len() < open {
            self.send_pr_drafts(window, cx);
            self.save_replies();
        }
        let added = !new.is_empty();
        for (id, pr, at) in new {
            let kind = (self.prs.account(pr.account_id)).map_or(ForgeKind::Github, |a| a.kind);
            let thread = self.pr_opening.arrived(at.project_id, &pr);
            let mut ui = PrPaneUi {
                project: at.project_id,
                title: pane_title(kind, &pr, None),
                model: PrPane::new(pr, at),
                focus: cx.focus_handle(),
                overview: Overview::new(cx),
                cards: HashMap::new(),
                draft_cards: HashMap::new(),
                last_draft: None,
                last_fold: None,
                files: PrFilesUi::new(),
                commits: UniformListScrollHandle::new(),
                older_checkout: None,
                notice: None,
            };
            if let Some(thread) = thread {
                ui.model.open_thread(thread);
            }
            if self.focused_key(window) == Some(PaneKey::Pr(id)) {
                self.focus_unless_dialog(&ui.focus, window, cx);
            }
            let pr = ui.model.pr.clone();
            self.pr_panes.insert(id, ui);
            // Drafts typed before the pane was there.
            self.sync_pr_drafts(&pr, window, cx);
        }
        if added {
            self.retitle_pr_panes(cx);
        }
        if self.pr_panes.is_empty() || self.connection.is_none() {
            return;
        }
        let shown = self.prs_on_screen();
        let arrived: Vec<Ulid> = (self.pr_panes.iter_mut())
            .filter_map(|(id, ui)| ui.model.on_screen(shown.contains(id)).then_some(*id))
            .collect();
        for id in arrived {
            self.load_pr_pane(id, window, cx);
        }
    }

    /// The tabs say number and title once the pull request or its list is known. Without its
    /// account a tab keeps what it says.
    pub(crate) fn retitle_pr_panes(&mut self, cx: &mut Context<'_, Self>) {
        for ui in self.pr_panes.values_mut() {
            let pr = &ui.model.pr;
            let Some(account) = self.prs.account(pr.account_id) else {
                continue;
            };
            let listed = || {
                (self.prs.lists().iter())
                    .flat_map(|list| &list.prs)
                    .find(|summary| summary.pr == *pr)
            };
            let title = (ui.model.detail().map(|d| d.summary.title.as_str()))
                .or_else(|| listed().map(|s| s.title.as_str()));
            let title = pane_title(account.kind, pr, title);
            if ui.title != title {
                ui.title = title;
                cx.notify();
            }
        }
    }

    pub(crate) fn prs_on_screen(&self) -> Vec<Ulid> {
        (self.keys_on_screen().into_iter())
            .filter_map(|key| match key {
                PaneKey::Pr(id) => Some(id),
                _ => None,
            })
            .collect()
    }

    /// The cached pull request, drawn at once, then the host's, then the unsent review.
    pub(super) fn load_pr_pane(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.pr_panes.get_mut(&id) {
            ui.model.retry_files();
        }
        self.ask_pr_detail(
            id,
            false,
            move |shell, window, cx| {
                shell.ask_pr_detail(
                    id,
                    true,
                    move |shell, window, cx| shell.load_pr_review(id, window, cx),
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    pub(super) fn ask_pr_detail(
        &mut self,
        id: Ulid,
        refresh: bool,
        then: impl FnOnce(&mut Shell, &mut Window, &mut Context<'_, Shell>) + 'static,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get(&id) else {
            return;
        };
        // Nobody can be asked for a pull request of a removed account.
        if self.prs.account_gone(ui.model.pr.account_id) {
            return self.pr_submit_heard(id, Err(ACCOUNT_GONE.to_owned()), cx);
        }
        let (pr, epoch) = (ui.model.pr.clone(), ui.model.epoch());
        let Some(serial) = self.pr_panes.get_mut(&id).map(|ui| ui.model.ask_detail()) else {
            return;
        };
        self.forge_request::<PrDetail>(
            Request::ForgePr(ForgePrParams { pr, refresh }),
            move |shell, reply, window, cx| {
                let Some(ui) = (shell.pr_panes.get_mut(&id)).filter(|ui| ui.model.epoch() == epoch)
                else {
                    return;
                };
                if ui.model.detail_answered(serial, reply) {
                    shell.pr_detail_changed(id, cx);
                }
                // First: what it asks for, `pr_show` does not ask a second time.
                then(shell, window, cx);
                shell.pr_show(id, window, cx);
                shell.check_pr_checkout(id, window, cx);
            },
            window,
            cx,
        );
    }

    /// The title follows, and new texts are parsed off the UI thread.
    fn pr_detail_changed(&mut self, id: Ulid, cx: &mut Context<'_, Self>) {
        cx.notify();
        self.retitle_pr_panes(cx);
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        let Some(detail) = ui.model.detail() else {
            return;
        };
        let page = detail.summary.url.clone();
        for thread in &detail.threads {
            if !ui.cards.contains_key(&thread.id) {
                let handle = cx.focus_handle().tab_stop(true);
                ui.cards.insert(thread.id.clone(), CardUi::new(handle));
            }
        }
        let due = ui.model.unparsed();
        if due.is_empty() {
            return;
        }
        let work = cx.background_executor().spawn(async move {
            (due.into_iter())
                .map(|(text, body)| {
                    let shown = pane::parse(&page, &body);
                    (text, body, shown)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let parsed = work.await;
            let _ = this.update(cx, |shell, cx| {
                let Some(ui) = shell.pr_panes.get_mut(&id) else {
                    return;
                };
                for (text, body, shown) in parsed {
                    if ui.model.parsed(&text, &body, shown) {
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// Reads the files when they are due, and scrolls to a thread that was asked for.
    pub(crate) fn pr_show(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        if let Some(thread) = ui.model.take_reveal()
            && ui.model.section == Section::Overview
        {
            ui.overview.show(OverviewItem::Thread(thread));
            cx.notify();
        }
        if ui.model.files_due() {
            self.load_pr_files(id, window, cx);
        }
        self.load_pr_diff(id, window, cx);
        self.pr_settle(id);
    }

    pub(super) fn load_pr_review(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        let (pr, serial, epoch) = (ui.model.pr.clone(), ui.model.ask_review(), ui.model.epoch());
        let asked = self.prs.tick();
        self.forge_request::<PrReview>(
            Request::ForgeReview(pr.clone()),
            move |shell, reply, window, cx| {
                if let Err(error) = &reply {
                    tracing::warn!("forge.review failed: {error}");
                }
                // An older answer brings no old text and no removed draft back, and one asked
                // before "Open again" is not for the pane opened again.
                if (shell.pr_panes.get(&id))
                    .is_some_and(|ui| ui.model.epoch() != epoch || !ui.model.review_current(serial))
                {
                    return;
                }
                match reply {
                    Ok(review) => {
                        (shell.prs).merge_review(&pr, &review.drafts, review.state, asked);
                        shell.prs.review_box_mut(&pr).adopt(&review, asked);
                        shell.pr_submit_heard(id, Ok(()), cx);
                        if (shell.pr_panes.get_mut(&id))
                            .is_some_and(|ui| ui.model.review_loaded(serial, review))
                        {
                            cx.notify();
                        }
                        shell.sync_pr_drafts(&pr, window, cx);
                        // What the file kept goes out; what the daemon has leaves it.
                        shell.send_pr_drafts(window, cx);
                        shell.save_replies_now();
                        shell.show_focused_pr_draft(window, cx);
                    }
                    Err(error) => shell.pr_submit_heard(id, Err(error), cx),
                }
            },
            window,
            cx,
        );
    }

    /// `forge.changed`: a PR on screen is asked from the daemon's cache (another one is asked
    /// when it comes on screen). A change of the account retries what could not be loaded.
    pub(crate) fn pr_panes_changed(
        &mut self,
        account_id: Ulid,
        pr: Option<&PrRef>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.pr_panes.is_empty() {
            return;
        }
        let shown = self.prs_on_screen();
        let hit: Vec<Ulid> = (self.pr_panes.iter())
            .filter(|(_, ui)| match pr {
                Some(pr) => ui.model.pr == *pr,
                None => {
                    ui.model.pr.account_id == account_id
                        && (ui.model.detail().is_none()
                            || ui.model.detail_error().is_some()
                            || ui.model.files_error().is_some())
                }
            })
            .map(|(id, _)| *id)
            .collect();
        for id in hit {
            if !shown.contains(&id) {
                continue;
            }
            if pr.is_some() {
                self.ask_pr_detail(
                    id,
                    false,
                    move |shell, window, cx| shell.load_pr_review(id, window, cx),
                    window,
                    cx,
                );
            } else {
                self.load_pr_pane(id, window, cx);
            }
        }
    }

    /// The minute's poll of the pull requests on screen (spec §7).
    pub(crate) fn poll_pr_panes(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.pr_panes.is_empty() {
            return;
        }
        for id in self.prs_on_screen() {
            self.ask_pr_detail(id, true, |_, _, _| {}, window, cx);
        }
    }

    /// A window closed: the pull request it had focused is not looked at any more.
    pub(crate) fn pr_window_closed(&mut self, window: gpui::AnyWindowHandle) {
        let sent = self.pr_viewing.closed(window.window_id().as_u64());
        self.send_pr_viewing(sent);
    }

    fn send_pr_viewing(&self, changed: Option<Option<PrRef>>) {
        if let (Some(connection), Some(pr)) = (&self.connection, changed) {
            // Sent in call order; the answer says nothing.
            drop(connection.request(Request::ForgeViewing(ForgeViewingParams { pr })));
        }
    }

    /// Tells the daemon which pull request the user looks at, when that changed.
    pub(crate) fn sync_pr_viewing(&mut self, window: &Window) {
        if self.connection.is_none() {
            return;
        }
        let host = self.host_of(window);
        let detached = matches!(host, HostId::Detached(_));
        let focused = match self.focused_key(window) {
            Some(PaneKey::Pr(id)) if detached || self.view(host) == View::Terminals => {
                self.pr_panes.get(&id).map(|ui| &ui.model.pr)
            }
            _ => None,
        };
        let window_id = window.window_handle().window_id().as_u64();
        let changed = (self.pr_viewing).update(window_id, window.is_window_active(), focused);
        self.send_pr_viewing(changed);
    }

    pub(crate) fn pr_title(&self, id: Ulid) -> &str {
        self.pr_panes
            .get(&id)
            .map_or("Pull request", |ui| &ui.title)
    }

    pub(super) fn set_pr_section(
        &mut self,
        id: Ulid,
        section: Section,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.pr_panes.get_mut(&id) {
            ui.model.set_section(section);
            window.focus(&ui.focus, cx);
            self.load_pr_diff(id, window, cx);
            cx.notify();
        }
    }

    /// Compares `target` in the Files section.
    pub(crate) fn show_pr_target(
        &mut self,
        id: Ulid,
        target: Target,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.pr_panes.get_mut(&id) {
            ui.model.section = Section::Files;
            ui.model.show(target);
            window.focus(&ui.focus, cx);
            self.pr_show(id, window, cx);
            cx.notify();
        }
    }

    pub(super) fn pr_pane_key(
        &mut self,
        id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        // Escape ends placing a draft, then drops the picked lines.
        if event.keystroke.key == "escape" {
            if let Some(ui) = self.pr_panes.get_mut(&id)
                && (ui.model.placing.take().is_some() || ui.model.pick().is_some())
            {
                ui.model.clear_pick();
                cx.stop_propagation();
                cx.notify();
            }
            return;
        }
        // Enter places the draft on the picked line.
        if event.keystroke.key == "enter"
            && !modifiers.shift
            && (self.pr_panes.get(&id))
                .is_some_and(|ui| ui.model.placing.is_some() && ui.focus.is_focused(window))
        {
            self.place_picked_pr_draft(id, window, cx);
            cx.stop_propagation();
            return;
        }
        // ↓ / ↑ pick a line of the diff while the pane itself has the keyboard.
        if matches!(event.keystroke.key.as_str(), "down" | "up") {
            let mode = self.diff_mode;
            if let Some(ui) = self.pr_panes.get_mut(&id)
                && ui.model.section == Section::Files
                && ui.focus.is_focused(window)
            {
                let down = event.keystroke.key == "down";
                if let Some(row) = ui.model.step_pick(down, modifiers.shift, mode) {
                    ui.files.diff.reveal(&row);
                    cx.notify();
                }
                cx.stop_propagation();
            }
            return;
        }
        if event.keystroke.key != "tab" {
            return;
        }
        let Some(ui) = self.pr_panes.get(&id) else {
            return;
        };
        // Loading, a failed load and a removed account draw no list.
        let drawn = ui.model.section == Section::Overview
            && ui.model.detail().is_some()
            && !self.prs.account_gone(ui.model.pr.account_id);
        if drawn {
            // A resolved card has its "Hide" at the top.
            let threads = ui.model.detail().map_or(&[][..], |d| &d.threads);
            let at_top = |block: &OverviewItem| {
                matches!(block, OverviewItem::Thread(id)
                    if threads.iter().any(|t| t.id == *id && t.resolved))
            };
            let home = ui.focus.clone();
            ui.overview.tab(modifiers.shift, home, at_top, window, cx);
        } else {
            if modifiers.shift {
                window.focus_prev(cx);
            } else {
                window.focus_next(cx);
            }
            if !ui.focus.contains_focused(window, cx) {
                window.focus(&ui.focus, cx);
            }
        }
        cx.stop_propagation();
    }

    /// The reply or draft field that has the keyboard of `window`, and its pane.
    pub(crate) fn focused_pr_field(&self, window: &Window) -> Option<(Ulid, PrField)> {
        (self.focused_pr_reply(window))
            .map(|(pane, thread)| (pane, PrField::Reply(thread)))
            .or_else(|| {
                (self.focused_pr_draft(window)).map(|(pane, draft)| (pane, PrField::Draft(draft)))
            })
    }

    /// Before the tabs of a new connection replace these: remembers, for every window, the
    /// field being typed in there, so that it gets the keyboard back with its pane.
    /// The keyboard of such a window goes to the window itself meanwhile: the field is not
    /// drawn, and [`Shell::held_pr_key`] takes its keys from there.
    pub(crate) fn hold_pr_fields(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let mut typed = Vec::new();
        if let Some(field) = self.focused_pr_field(window) {
            typed.push((self.host_of(window), field));
            window.focus(&self.focus_handle, cx);
        }
        for &host in self.hosts.keys() {
            let Some(handle) = self.handle_of(host) else {
                continue;
            };
            if handle != window.window_handle()
                && let Ok(Some(field)) = handle.update(cx, |_, window, cx| {
                    let field = self.focused_pr_field(window);
                    if field.is_some() {
                        window.focus(&self.focus_handle, cx);
                    }
                    field
                })
            {
                typed.push((host, field));
            }
        }
        let held = self.held_pr.get_mut();
        for (host, (pane, field)) in typed {
            held.hold(host, pane, field);
        }
    }

    /// The tabs of `project` are here again: each held pane is the focused one of its tab.
    /// `window` gets its keyboard from the [`Shell::sync_panes`] that follows.
    pub(crate) fn restore_held_pr_fields(
        &mut self,
        project: Ulid,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let here = self.host_of(window);
        let (tabs, detached) = (&mut self.tabs, &self.detached);
        let Some(tabs) = tabs.get_mut(&project) else {
            return;
        };
        let restored = self.held_pr.borrow().restore(|pane| {
            tabs.restore_focus(&PaneKey::Pr(pane), |tab_id| {
                detached.is_detached(&DockTab::Terminal { project, tab_id })
            })
        });
        for host in restored.into_iter().filter(|host| *host != here) {
            self.in_window(host, cx, |shell, window, cx| shell.focus_pane(window, cx));
        }
    }

    /// A key while a new connection has taken the pane off the screen: it still goes into the
    /// field that had the keyboard.
    pub(crate) fn held_pr_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let host = self.host_of(window);
        let focused = match self.focused_key(window) {
            Some(PaneKey::Pr(id)) => Some(id),
            _ => None,
        };
        let held = self.held_pr.borrow().takes_key(host, focused);
        let Some((pane, field)) = held else {
            return false;
        };
        match field {
            PrField::Reply(thread) => self.pr_reply_key(pane, thread, event, window, cx),
            PrField::Draft(draft) => self.pr_draft_key(pane, draft, event, window, cx),
        }
        // Closed or added: the field gave the keyboard away, to a pane that is not drawn.
        if !self.focus_handle.is_focused(window) {
            self.held_pr.borrow_mut().release(host);
            window.focus(&self.focus_handle, cx);
        }
        cx.stop_propagation();
        true
    }

    /// The text input of the platform for the held field of `window`.
    pub(crate) fn held_pr_typing(
        &self,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Option<impl IntoElement + use<>> {
        let held = self.held_pr.borrow();
        let typed = |shell: &mut Shell,
                     event: &KeyDownEvent,
                     window: &mut Window,
                     cx: &mut Context<'_, Shell>| {
            shell.held_pr_key(event, window, cx);
        };
        (held.get(self.host_of(window))).map(|_| self.typing(&self.focus_handle, typed, cx))
    }
}
