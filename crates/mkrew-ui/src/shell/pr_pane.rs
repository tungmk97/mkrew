//! The pull request pane: its state per leaf, what it asks the daemon, and how it is drawn.
//! The rules are in `mkrew_ui::pr_view::pane`.

use mkrew_protocol::{
    AccountState, CiState, ForgeDiffTarget, ForgeKind, ForgePrParams, ForgeViewingParams, PrDetail,
    PrFiles, PrRef, PrReview, PrState, PrThread, RepoRef, ReviewState,
};
use mkrew_ui::db_view;
use mkrew_ui::git_history;
use mkrew_ui::pr_view::list::{self, NoteAction};
use mkrew_ui::pr_view::pane::{self, PrPane, Section, Since, Target};
use mkrew_ui::pr_view::{noun, number};
use mkrew_ui::preview::{self, Flavor};

use super::pr_list::{clock, note_line};
use super::widgets::DialogControl;
use crate::shell::pr_connect::ConnectTo;
use crate::*;

const NOT_YET: &str = "Not available yet.";

pub(crate) struct PrPaneUi {
    pub(crate) project: Ulid,
    pub(crate) model: PrPane,
    pub(crate) focus: FocusHandle,
    overview: ScrollHandle,
    files: UniformListScrollHandle,
    commits: UniformListScrollHandle,
    /// What the tab says: number and title.
    title: String,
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
fn web(url: &str) -> bool {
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
        let open = (self.tabs.get(&project_id)).and_then(|tabs| {
            tabs.tabs().iter().find_map(|tab| {
                let layout = tab.layout()?;
                (tab.keys().into_iter()).find_map(|key| match layout.leaf_of(&key) {
                    Some(Leaf::Pr { pr: shown, id, .. }) if *shown == pr => Some(*id),
                    _ => None,
                })
            })
        });
        if let Some(id) = open {
            if let Some(ui) = self.pr_panes.get_mut(&id) {
                // Asked again as it comes on screen, also when it is there already (spec §7).
                ui.model.on_screen(false);
                if let Some(thread) = thread {
                    ui.model.open_thread(thread);
                    self.pr_show(id, window, cx);
                }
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
        self.pr_panes.retain(|id, ui| {
            !db_view::pane_is_gone(
                leaves.contains(id),
                tabs.contains_key(&ui.project),
                loading.contains(&ui.project),
            )
        });
        let added = !new.is_empty();
        for (id, pr, at) in new {
            let kind = (self.prs.account(pr.account_id)).map_or(ForgeKind::Github, |a| a.kind);
            let thread = self.pr_opening.arrived(at.project_id, &pr);
            let mut ui = PrPaneUi {
                project: at.project_id,
                title: pane_title(kind, &pr, None),
                model: PrPane::new(pr, at),
                focus: cx.focus_handle(),
                overview: ScrollHandle::new(),
                files: UniformListScrollHandle::new(),
                commits: UniformListScrollHandle::new(),
            };
            if let Some(thread) = thread {
                ui.model.open_thread(thread);
            }
            if self.focused_key(window) == Some(PaneKey::Pr(id)) {
                window.focus(&ui.focus, cx);
            }
            self.pr_panes.insert(id, ui);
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
    fn load_pr_pane(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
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

    fn ask_pr_detail(
        &mut self,
        id: Ulid,
        refresh: bool,
        then: impl FnOnce(&mut Shell, &mut Window, &mut Context<'_, Shell>) + 'static,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Nobody can be asked for a pull request of a removed account.
        let Some(ui) =
            (self.pr_panes.get(&id)).filter(|ui| !self.prs.account_gone(ui.model.pr.account_id))
        else {
            return;
        };
        let (pr, epoch) = (ui.model.pr.clone(), ui.model.epoch());
        self.forge_request::<PrDetail>(
            Request::ForgePr(ForgePrParams { pr, refresh }),
            move |shell, reply, window, cx| {
                let Some(ui) = (shell.pr_panes.get_mut(&id)).filter(|ui| ui.model.epoch() == epoch)
                else {
                    return;
                };
                if ui.model.detail_loaded(reply) {
                    shell.pr_detail_changed(id, cx);
                }
                shell.pr_show(id, window, cx);
                then(shell, window, cx);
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
    fn pr_show(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        if let Some(thread) = ui.model.take_reveal()
            && ui.model.section == Section::Overview
            && let Some(detail) = ui.model.detail()
            && let Some(at) = pane::conversation(detail)
                .iter()
                .position(|t| t.id == thread)
        {
            // The description, the reviewers and checks when there are any, the heading.
            let before = 2
                + usize::from(!detail.reviewers.is_empty())
                + usize::from(!detail.jobs.is_empty());
            ui.overview.scroll_to_item(before + at);
            cx.notify();
        }
        if ui.model.files_due() {
            self.load_pr_files(id, window, cx);
        }
    }

    fn load_pr_files(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.connection.is_none() {
            return;
        }
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        let serial = ui.model.ask_files();
        cx.notify();
        let (since, commit) = match ui.model.target() {
            Target::Whole => (None, None),
            Target::Since(sha) => (Some(sha.clone()), None),
            Target::Commit(sha) => (None, Some(sha.clone())),
        };
        let target = ForgeDiffTarget {
            at: ui.model.at.clone(),
            pr: ui.model.pr.clone(),
            since,
            commit,
        };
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

    fn load_pr_review(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        let (pr, serial) = (ui.model.pr.clone(), ui.model.ask_review());
        self.forge_request::<PrReview>(
            Request::ForgeReview(pr),
            move |shell, reply, _, cx| match reply {
                Ok(review) => {
                    if (shell.pr_panes.get_mut(&id))
                        .is_some_and(|ui| ui.model.review_loaded(serial, review))
                    {
                        cx.notify();
                    }
                }
                Err(error) => tracing::warn!("forge.review failed: {error}"),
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

    fn set_pr_section(
        &mut self,
        id: Ulid,
        section: Section,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.pr_panes.get_mut(&id) {
            ui.model.section = section;
            window.focus(&ui.focus, cx);
            cx.notify();
        }
    }

    /// Compares `target` in the Files section.
    fn show_pr_target(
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

    fn pr_pane_key(
        &mut self,
        id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let modifiers = event.keystroke.modifiers;
        if event.keystroke.key != "tab" || modifiers.control || modifiers.alt || modifiers.platform
        {
            return;
        }
        let Some(ui) = self.pr_panes.get(&id) else {
            return;
        };
        if modifiers.shift {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        if !ui.focus.contains_focused(window, cx) {
            window.focus(&ui.focus, cx);
        }
        cx.stop_propagation();
    }

    pub(crate) fn render_pr_pane(
        &self,
        id: Ulid,
        width: f32,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(ui) = self.pr_panes.get(&id) else {
            return message(theme, None, "Opening the pull request…".into(), None)
                .size_full()
                .into_any_element();
        };
        let pane = div()
            .id(SharedString::from(format!("pr-pane-{id}")))
            .size_full()
            .flex()
            .flex_col()
            .font_family(theme.ui_font_family.clone())
            .text_size(font_size::BODY)
            .text_color(rgb(theme.text))
            .bg(rgb(theme.surface))
            .track_focus(&ui.focus)
            .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                shell.pr_pane_key(id, event, window, cx);
            }));
        let account = self.prs.account(ui.model.pr.account_id);
        if self.prs.account_gone(ui.model.pr.account_id) {
            return pane
                .child(
                    empty_state(
                        theme,
                        Some(Icon::GitPullRequest),
                        None,
                        "This account is not connected any more.".into(),
                        None,
                    )
                    .size_full()
                    .child(
                        primary_button("pr-pane-connect", "Connect", None, theme)
                            .mt(px(space::XS))
                            .focus_stop_filled(theme)
                            .on_click(cx.listener(|shell, _, window, cx| {
                                shell.open_connect_forge(ConnectTo::Any, window, cx);
                            })),
                    ),
                )
                .into_any_element();
        }
        let Some(detail) = ui.model.detail() else {
            let Some(error) = ui.model.detail_error() else {
                return pane
                    .child(message(theme, None, "Loading…".into(), None).size_full())
                    .into_any_element();
            };
            // A signed-out account refreshes nothing until the user signs in (spec §9).
            let button = match account.filter(|a| a.state == AccountState::SignedOut) {
                Some(account) => {
                    let account_id = account.id;
                    primary_button("pr-pane-sign-in", "Sign in again", None, theme)
                        .focus_stop_filled(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            let to = ConnectTo::Account(account_id);
                            shell.open_connect_forge(to, window, cx);
                        }))
                }
                None => secondary_button("pr-pane-retry", "Try again", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.load_pr_pane(id, window, cx);
                    })),
            };
            return pane
                .child(
                    empty_state(
                        theme,
                        Some(Icon::GitPullRequest),
                        None,
                        error.to_owned().into(),
                        None,
                    )
                    .size_full()
                    .child(button.mt(px(space::XS))),
                )
                .into_any_element();
        };
        let kind = account.map_or(ForgeKind::Github, |a| a.kind);
        let now = status::now_ms();
        let retry = |cx: &mut Context<'_, Self>| {
            row_action("pr-pane-note-retry".into(), "Retry", theme)
                .text_color(rgb(theme.accent_text))
                .focus_stop(theme)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.load_pr_pane(id, window, cx);
                }))
        };
        // Why what is shown may be old: the account's state, else the failed load.
        let note = match account.and_then(|a| Some((a.id, list::note(a, clock)?))) {
            Some((account_id, note)) => {
                let action = note.action.map(|action| match action {
                    NoteAction::Retry => retry(cx),
                    NoteAction::SignIn => {
                        row_action("pr-pane-sign-in".into(), "Sign in again", theme)
                            .text_color(rgb(theme.accent_text))
                            .focus_stop(theme)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                let to = ConnectTo::Account(account_id);
                                shell.open_connect_forge(to, window, cx);
                            }))
                    }
                });
                Some(note_line(note.text, action, theme))
            }
            None => (ui.model.detail_error())
                .map(|error| note_line(error.to_owned(), Some(retry(cx)), theme)),
        };
        let body = match ui.model.section {
            Section::Overview => pr_overview(ui, detail, now, theme, cx),
            Section::Files => self.pr_files(id, ui, detail, theme, cx),
            Section::Commits => self.pr_commits(id, ui, detail, now, theme, cx),
        };
        pane.child(pr_header(
            id,
            detail,
            kind,
            width < theme::PR_NARROW_WIDTH,
            now,
            theme,
            cx,
        ))
        .children(note.map(|note| note.pb(px(space::S))))
        .child(pr_sections(id, ui, detail, theme, cx))
        .child(div().flex_1().min_h_0().flex().flex_col().child(body))
        .child(pr_footer(ui, theme))
        .into_any_element()
    }

    /// What is compared, then the changed files.
    fn pr_files(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        detail: &PrDetail,
        theme: &Theme,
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
                None => message(theme, None, "Loading…".into(), None)
                    .flex_1()
                    .into_any_element(),
            },
            Some([]) => message(theme, None, "No changed files.".into(), None)
                .flex_1()
                .into_any_element(),
            Some(files) => uniform_list(
                "pr-files",
                files.len(),
                cx.processor(move |shell, range: std::ops::Range<usize>, _, cx| {
                    let theme = cx.theme();
                    let Some(ui) = shell.pr_panes.get(&id) else {
                        return Vec::new();
                    };
                    let selected = ui.model.selected();
                    (ui.model.files().unwrap_or_default().iter())
                        .enumerate()
                        .skip(range.start)
                        .take(range.len())
                        .map(|(at, file)| {
                            let path = file.path.clone();
                            let picked = selected == Some(file.path.as_str());
                            let count = |sign: &str, n: Option<u32>, color: u32| {
                                n.filter(|n| *n > 0).map(|n| {
                                    div()
                                        .flex_none()
                                        .text_size(font_size::META)
                                        .text_color(rgb(color))
                                        .child(format!("{sign}{n}"))
                                })
                            };
                            let row = list_row(("pr-file", at), picked, theme)
                                .size_full()
                                .focus_stop(theme)
                                .child(div().flex_1().min_w_0().truncate().child(file.path.clone()))
                                .children(count("+", file.added, theme.success_text))
                                .children(count("−", file.removed, theme.danger_text))
                                .on_click(cx.listener(move |shell, _, _, cx| {
                                    if let Some(ui) = shell.pr_panes.get_mut(&id) {
                                        ui.model.select(&path);
                                        cx.notify();
                                    }
                                }));
                            div()
                                .w_full()
                                .h(theme::rems_px(theme::GIT_FILE_ROW_HEIGHT))
                                .px(px(space::XS))
                                .child(row)
                        })
                        .collect()
                }),
            )
            .track_scroll(&ui.files)
            .flex_1()
            .min_h_0()
            .mt(px(space::S))
            .into_any_element(),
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

    fn pr_commits(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        detail: &PrDetail,
        now: i64,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        if detail.commits.is_empty() {
            return message(theme, None, "No commits.".into(), None)
                .size_full()
                .into_any_element();
        }
        uniform_list(
            "pr-commits",
            detail.commits.len(),
            cx.processor(move |shell, range: std::ops::Range<usize>, _, cx| {
                let theme = cx.theme();
                let detail = (shell.pr_panes.get(&id)).and_then(|ui| ui.model.detail());
                (detail.map_or(&[][..], |d| &d.commits).iter())
                    .enumerate()
                    .skip(range.start)
                    .take(range.len())
                    .map(|(at, commit)| {
                        let sha = commit.sha.clone();
                        let meta = format!(
                            "{} · {} · {}",
                            git_history::short_hash(&commit.sha),
                            commit.author,
                            git_history::age(commit.created_at, now),
                        );
                        let row = list_row(("pr-commit", at), false, theme)
                            .size_full()
                            .focus_stop(theme)
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(div().truncate().child(commit.title.clone()))
                                    .child(
                                        div()
                                            .truncate()
                                            .text_size(font_size::META)
                                            .text_color(rgb(theme.text_muted))
                                            .child(meta),
                                    ),
                            )
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                let commit = Target::Commit(sha.clone());
                                shell.show_pr_target(id, commit, window, cx);
                            }));
                        div()
                            .w_full()
                            .h(theme::rems_px(theme::PR_ROW_HEIGHT))
                            .px(px(space::XS))
                            .child(row)
                    })
                    .collect()
            }),
        )
        .track_scroll(&ui.commits)
        .size_full()
        .pt(px(space::XS))
        .into_any_element()
    }
}

fn ci_look(ci: CiState, theme: &Theme) -> Option<(Icon, u32, &'static str)> {
    match ci {
        CiState::None => None,
        CiState::Passed => Some((Icon::CircleCheck, theme.success_text, "Passed")),
        CiState::Failed => Some((Icon::CircleAlert, theme.danger_text, "Failed")),
        CiState::Running => Some((Icon::LoaderCircle, theme.status_needs_input, "Running")),
    }
}

/// Number and title with the actions, then author, branches, age and checks.
fn pr_header(
    id: Ulid,
    detail: &PrDetail,
    kind: ForgeKind,
    narrow: bool,
    now: i64,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::Div {
    let summary = &detail.summary;
    let action = |name: &'static str, label: &'static str, glyph: Icon| {
        let button = if narrow {
            disabled_icon_button(name, glyph, theme.text_disabled, theme)
        } else {
            disabled_button(name, label, theme, false)
        };
        let tip = if narrow {
            format!("{label}: {NOT_YET}")
        } else {
            NOT_YET.to_owned()
        };
        button.tooltip(tooltip(theme, &tip, ""))
    };
    let url = summary.url.clone();
    let title = div()
        .id(SharedString::from(format!("pr-title-{id}")))
        .flex_1()
        .min_w_0()
        .flex()
        .gap(px(space::S))
        .text_size(font_size::EMPTY_TITLE)
        .font_weight(FontWeight(weight::SEMIBOLD))
        .child(
            div()
                .flex_none()
                .text_color(rgb(theme.text_muted))
                .child(number(kind, summary.pr.number)),
        )
        .child(div().min_w_0().truncate().child(summary.title.clone()))
        .tooltip(tooltip(theme, &summary.title, ""));
    let mut who = String::new();
    if let Some(author) = &summary.author {
        who.push_str(author);
        who.push_str(" · ");
    }
    who.push_str(&summary.source_branch);
    who.push_str(" → ");
    who.push_str(&summary.target_branch);
    let state = match (summary.state, summary.draft) {
        (PrState::Merged, _) => Some((Icon::GitMerge, "Merged")),
        (PrState::Closed, _) => Some((Icon::X, "Closed")),
        (PrState::Open, true) => Some((Icon::GitPullRequestDraft, "Draft")),
        (PrState::Open, false) => None,
    };
    let meta = div()
        .flex()
        .items_center()
        .gap(px(space::XS))
        .text_size(font_size::META)
        .text_color(rgb(theme.text_muted))
        .whitespace_nowrap()
        .overflow_hidden()
        .child(div().min_w_0().truncate().child(who))
        .child(
            div()
                .flex_none()
                .child(format!("· {}", git_history::age(summary.updated_at, now))),
        )
        .children(state.map(|(glyph, word)| {
            icon_text(glyph, word, theme.text_muted)
                .flex_none()
                .ml(px(space::S))
        }))
        .children(ci_look(summary.ci, theme).map(|(glyph, color, word)| {
            icon_text(glyph, format!("Checks {}", word.to_lowercase()), color)
                .flex_none()
                .ml(px(space::S))
        }));
    div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .px(px(space::L))
        .py(px(space::M))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .child(title)
                .child(action("pr-checkout", "Checkout", Icon::GitBranch))
                .child(action("pr-merge", "Merge", Icon::GitMerge))
                .child(
                    icon_button("pr-web", Icon::ExternalLink, theme)
                        .tooltip(tooltip(theme, "Open in browser", ""))
                        .focus_stop(theme)
                        .on_click(cx.listener(move |_, _, _, cx| {
                            if web(&url) {
                                cx.open_url(&url);
                            }
                        })),
                ),
        )
        .child(meta)
}

/// Overview, Files and Commits, with their counts once known.
fn pr_sections(
    id: Ulid,
    ui: &PrPaneUi,
    detail: &PrDetail,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::Div {
    let files = match ui.model.file_count() {
        Some(count) => format!("Files {count}"),
        None => "Files".to_owned(),
    };
    let all = [
        ("pr-overview-tab", "Overview".to_owned(), Section::Overview),
        ("pr-files-tab", files, Section::Files),
        (
            "pr-commits-tab",
            format!("Commits {}", detail.commits.len()),
            Section::Commits,
        ),
    ];
    let tabs = all.map(|(name, label, section)| {
        segment(name, ui.model.section == section, theme)
            .child(div().child(label))
            .focusable_bordered(theme)
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.set_pr_section(id, section, window, cx);
            }))
    });
    div()
        .flex_none()
        .flex()
        .px(px(space::L))
        .pb(px(space::S))
        .border_b(px(theme::BORDER_WIDTH))
        .border_color(rgb(theme.divider))
        .child(segmented(theme).children(tabs))
}

/// Description, reviewers, checks and the conversation, as one column.
fn pr_overview(
    ui: &PrPaneUi,
    detail: &PrDetail,
    now: i64,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::AnyElement {
    let block = || {
        div()
            .flex_none()
            .w_full()
            .max_w(px(theme::PR_TEXT_WIDTH))
            .flex()
            .flex_col()
            .gap(px(space::S))
    };
    // A text is parsed off the UI thread: its source shows until then.
    let text = |id: &str, source: &str| -> Vec<gpui::AnyElement> {
        match ui.model.text(id) {
            Some(shown) => preview::blocks(&shown.blocks, shown, Flavor::Doc, theme),
            None => vec![div().child(source.to_owned()).into_any_element()],
        }
    };
    // `pr_show` counts these to scroll to a thread.
    let description = if detail.description.trim().is_empty() {
        block().child(meta_line(theme, "No description.".into()))
    } else {
        block().children(text(pane::DESCRIPTION, &detail.description))
    };
    let mut column = vec![description];
    if !detail.reviewers.is_empty() {
        let reviewers = detail.reviewers.iter().map(|reviewer| {
            let (glyph, color, word) = match reviewer.state {
                ReviewState::Waiting => (Icon::Clock, theme.text_muted, "Waiting"),
                ReviewState::Commented => (Icon::MessageSquare, theme.text_muted, "Commented"),
                ReviewState::Approved => (Icon::CircleCheck, theme.success_text, "Approved"),
                ReviewState::ChangesRequested => {
                    (Icon::CircleAlert, theme.danger_text, "Changes requested")
                }
            };
            div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .child(div().child(reviewer.login.clone()))
                .child(icon_text(glyph, word, color).text_color(rgb(color)))
        });
        column.push(
            block().child(overline("Reviewers", theme)).child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(space::XL))
                    .gap_y(px(space::XS))
                    .children(reviewers),
            ),
        );
    }
    if !detail.jobs.is_empty() {
        let jobs = detail.jobs.iter().enumerate().map(|(at, job)| {
            let url = job.url.clone().filter(|url| web(url));
            div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .child(div().min_w_0().truncate().child(job.name.clone()))
                .children(ci_look(job.state, theme).map(|(glyph, color, word)| {
                    icon_text(glyph, word, color)
                        .flex_none()
                        .text_color(rgb(color))
                }))
                .children(url.map(|url| {
                    row_action(SharedString::from(format!("pr-job-{at}")), "open", theme)
                        .text_color(rgb(theme.accent_text))
                        .focus_stop(theme)
                        .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url)))
                }))
        });
        column.push(block().child(overline("Checks", theme)).children(jobs));
    }
    let threads = pane::conversation(detail);
    let heading = block().child(overline("Conversation", theme));
    column.push(if threads.is_empty() {
        heading.child(meta_line(theme, "No comments yet.".into()))
    } else {
        heading
    });
    column.extend(
        (threads.into_iter()).map(|thread| block().child(pr_thread(thread, now, theme, &text))),
    );
    div()
        .id("pr-overview")
        .size_full()
        .overflow_y_scroll()
        .track_scroll(&ui.overview)
        .flex()
        .flex_col()
        .gap(px(space::L))
        .p(px(space::L))
        .children(column)
        .into_any_element()
}

/// A general comment with its replies as a card; what the host wrote as one muted line.
fn pr_thread(
    thread: &PrThread,
    now: i64,
    theme: &Theme,
    text: &impl Fn(&str, &str) -> Vec<gpui::AnyElement>,
) -> gpui::Div {
    let system_only = thread.comments.iter().all(|c| c.system);
    let comments = thread.comments.iter().map(|comment| {
        let author = comment.author.as_deref().unwrap_or("Unknown user");
        let age = git_history::age(comment.created_at, now);
        if comment.system {
            let first = comment.body.lines().next().unwrap_or_default();
            return meta_line(theme, format!("{author} {first} · {age}").into()).truncate();
        }
        div()
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .child(meta_line(theme, format!("{author} · {age}").into()))
            .children(text(&comment.id, &comment.body))
    });
    div()
        .flex()
        .flex_col()
        .gap(px(space::M))
        .when(!system_only, |el| {
            el.p(px(space::M))
                .rounded(px(radius::MEDIUM))
                .border(px(theme::BORDER_WIDTH))
                .border_color(rgb(theme.divider))
        })
        .children(comments)
}

/// The unsent review and Submit.
fn pr_footer(ui: &PrPaneUi, theme: &Theme) -> gpui::Div {
    let drafts = ui.model.review().map_or(0, |review| review.drafts.len());
    let unsent = match drafts {
        0 => None,
        1 => Some("1 draft, not sent".to_owned()),
        n => Some(format!("{n} drafts, not sent")),
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(space::S))
        .px(px(space::L))
        .py(px(space::S))
        .border_t(px(theme::BORDER_WIDTH))
        .border_color(rgb(theme.divider))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(rgb(theme.text_muted))
                .children(unsent),
        )
        .child(
            disabled_button("pr-submit", "Submit review", theme, true)
                .tooltip(tooltip(theme, NOT_YET, "")),
        )
}
