//! The page of all pull requests (`Ctrl+Shift+9` from the tab): every workspace's repositories,
//! one block each, and where a `mkrew://pr` link leads. The rules are in
//! `mkrew_ui::pr_view::page`.

use mkrew_core::forge::host_of;
use mkrew_core::link::PrLink;
use mkrew_protocol::files::ProjectRef;
use mkrew_protocol::{ForgeAccount, ForgeKind, ForgeRepo, PrRef};
use mkrew_ui::launch::{Due, Jump};
use mkrew_ui::pr_view::page::{self, Line, Section, Step};

use super::pr_list::{PrShown, note_line, pr_row};
use crate::shell::pr_connect::ConnectTo;
use crate::*;

const NO_WORKSPACE: &str = "Cannot open this pull request link: its workspace is not in Mkrew.";
const NO_ACCOUNT: &str =
    "Cannot open this pull request: its account is not connected to this workspace.";

impl Shell {
    /// Shows what a `mkrew://` link names. It only opens a view.
    pub(crate) fn jump(&mut self, jump: Jump, window: &mut Window, cx: &mut Context<'_, Self>) {
        match jump {
            Jump::Session { session, project } => {
                self.notification_clicked(session, project, window, cx);
            }
            Jump::Pr(link) => self.jump_to_pr(link, window, cx),
        }
    }

    /// The pull request of `link` in its workspace; without one, or when it cannot be opened,
    /// the page, then with one toast. Before the first listing it waits for it.
    pub(crate) fn jump_to_pr(
        &mut self,
        link: PrLink,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.restore_window(window, cx);
        let serial = self.intent.raise();
        if !matches!(self.status, Status::Connected) {
            self.pending_jump = Some((serial, Jump::Pr(link)));
            return;
        }
        let project_id = link.project;
        if !self.listed(project_id) {
            self.open_pr_page(window, cx);
            return self.toast_error(NO_WORKSPACE, cx);
        }
        let Some(pr) = link.pr else {
            return self.open_pr_page(window, cx);
        };
        if self.prs.listed() {
            return self.find_pr_repo(serial, project_id, pr, link.thread, None, window, cx);
        }
        // A cold start: the accounts are not read yet, and the daemon need not answer
        // `forge.repos` after a `forge.accounts` asked before it.
        self.forge_request::<Vec<ForgeAccount>>(
            Request::ForgeAccounts,
            move |shell, reply, window, cx| {
                let base_url = (reply.ok().into_iter().flatten())
                    .find(|account| account.id == pr.account_id)
                    .map(|account| account.base_url);
                shell.find_pr_repo(serial, project_id, pr, link.thread, base_url, window, cx);
            },
            window,
            cx,
        );
    }

    /// Asks which of the workspace's repositories `pr` is of, which the daemon knows before the
    /// lists are read, and opens it there. `base_url` is its account's, when it was asked for
    /// before the accounts were listed.
    #[allow(clippy::too_many_arguments)]
    fn find_pr_repo(
        &mut self,
        serial: u64,
        project_id: Ulid,
        pr: PrRef,
        thread: Option<String>,
        base_url: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.forge_request::<Vec<ForgeRepo>>(
            Request::ForgeRepos(ProjectRef { project_id }),
            move |shell, reply, window, cx| {
                let found = reply.map(|repos| {
                    let listed = shell.prs.account(pr.account_id);
                    let base_url = listed
                        .map(|a| a.base_url.as_str())
                        .or(base_url.as_deref())?;
                    page::repo_of(&repos, &pr, base_url)
                });
                let failed = match (shell.intent.due(serial, shell.listed(project_id)), found) {
                    (Due::Old, _) => return,
                    (Due::Gone, _) => NO_WORKSPACE.to_owned(),
                    (Due::Now, Ok(Some(at))) => {
                        return shell.open_pr(at, pr, thread, window, cx);
                    }
                    (Due::Now, Ok(None)) => NO_ACCOUNT.to_owned(),
                    (Due::Now, Err(error)) => format!("Cannot open the pull request: {error}"),
                };
                shell.open_pr_page(window, cx);
                shell.toast_error(failed, cx);
            },
            window,
            cx,
        );
    }

    /// The workspace is there and not archived: the sidebar lists no other.
    pub(crate) fn listed(&self, project_id: Ulid) -> bool {
        self.sidebar.projects().iter().any(|p| p.id == project_id)
    }

    /// `Ctrl+Shift+9`: the tab, then the page, then back.
    pub(crate) fn pr_shortcut(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let host = self.space_host(window);
        match page::shortcut(self.view(host), self.pr_shown(host)) {
            Step::Tab => self.show_pr_panel(window, cx),
            Step::Page => self.open_pr_page(window, cx),
            Step::Back => {
                self.show_view(View::Terminals, window, cx);
                if self.pr_shown(host) {
                    window.focus(&self.pr_focus, cx);
                } else {
                    self.focus_pane(window, cx);
                }
            }
        }
    }

    /// The page in the workspace `window` shows.
    pub(crate) fn open_pr_page(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.show_view(View::PullRequests, window, cx);
    }

    /// The page came on screen: it gets the keyboard and asks at once (spec §7).
    pub(crate) fn pr_page_came_on_screen(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        window.focus(&self.pr_page_focus, cx);
        self.refresh_pr_lists(None, true, window, cx);
    }

    /// The page is on screen in the active window.
    pub(crate) fn pr_page_active(&self, cx: &App) -> bool {
        (cx.active_window())
            .and_then(|window| self.spaces.get(&window))
            .is_some_and(|&key| self.view(HostId::Space(key)) == View::PullRequests)
    }

    /// Opens the pull request of a row in the workspace that has its repository: the one on
    /// screen, else the last used one.
    pub(super) fn pr_page_open(
        &mut self,
        pr: PrRef,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.prs.page_mut().picked = Some(pr.clone());
        let current = self.workspace_in(window);
        let used = &self.workspace_used;
        let at = page::place_of(self.prs.lists(), &pr, current, used, |id| self.listed(id));
        if let Some(at) = at {
            self.open_pr(at, pr, None, window, cx);
        }
        cx.notify();
    }

    /// The line the keyboard is on: the picked one while it is listed, else the first while the
    /// page has the keyboard.
    pub(super) fn pr_page_at(&self, focused: bool) -> Option<PrRef> {
        let view = self.prs.page();
        let listed = |at: &PrRef| {
            (view.lines().iter()).any(|line| matches!(line, Line::Pr(pr) if pr.pr == *at))
        };
        view.picked.clone().filter(listed).or_else(|| {
            let first = page::step(view.lines(), None, true).filter(|_| focused)?;
            match &view.lines()[first] {
                Line::Pr(pr) => Some(pr.pr.clone()),
                Line::Repo { .. } => None,
            }
        })
    }

    pub(crate) fn render_pr_page(
        &self,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let focused = self.pr_page_focus.is_focused(window);
        let connected = !self.prs.accounts().is_empty();
        let column = div()
            .size_full()
            .max_w(px(theme::PR_PAGE_WIDTH))
            .flex()
            .flex_col()
            .gap(px(space::S))
            .pt(px(space::M))
            .children(connected.then(|| self.pr_page_header(focused, theme, cx)))
            .children(self.pr_account_notes(PrShown::Page, self.prs.accounts().iter(), theme, cx))
            .children(self.pr_list_notes(theme, cx))
            .child(self.pr_page_body(now, focused, theme, cx));
        div()
            .id("pr-page")
            .size_full()
            .flex()
            .justify_center()
            .px(px(space::L))
            .track_focus(&self.pr_page_focus)
            .on_key_down(cx.listener(|shell, event: &KeyDownEvent, window, cx| {
                shell.pr_key_down(PrShown::Page, event, window, cx);
            }))
            .child(column)
            .into_any_element()
    }

    /// Which lists failed, above the rows of the others. With no row the page says it in
    /// their place.
    fn pr_list_notes(&self, theme: &Theme, cx: &mut Context<'_, Self>) -> Vec<gpui::Div> {
        if self.prs.page().lines().is_empty() {
            return Vec::new();
        }
        let projects = self.sidebar.projects();
        (self.prs.list_failures().into_iter())
            .filter_map(|(id, error)| {
                let text = match id {
                    None => format!("Could not load the pull requests: {error}"),
                    Some(id) => {
                        let name = &projects.iter().find(|p| p.id == id)?.name;
                        format!("Could not load the pull requests of {name}: {error}")
                    }
                };
                let name = format!("pr-page-failed-{}", id.unwrap_or_default());
                let act = Box::new(
                    |shell: &mut Shell, window: &mut Window, cx: &mut Context<'_, Shell>| {
                        shell.pr_retry(PrShown::Page, window, cx);
                    },
                );
                let retry = self.retry_action(name.into(), theme, cx, act);
                Some(note_line(text, Some(retry), theme))
            })
            .collect()
    }

    /// The segments with their counts, the filter and Refresh.
    fn pr_page_header(
        &self,
        focused: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let view = self.prs.page();
        let counts = view.counts();
        let segments = segmented(theme).children(Section::ALL.into_iter().zip(counts).map(
            |(section, count)| {
                segment(
                    ("pr-section", section as usize),
                    section == view.section,
                    theme,
                )
                .focus_stop(theme)
                .child(section.title())
                .child(
                    div()
                        .text_color(rgb(theme.text_subtle))
                        .child(count.to_string()),
                )
                .on_click(cx.listener(move |shell, _, _, cx| {
                    shell.prs.change_page(|view| view.section = section);
                    cx.notify();
                }))
            },
        ));
        let typing = view.typing && focused;
        let field = caret_field_bare(
            "pr-page-filter",
            &view.filter,
            "Filter pull requests",
            typing,
            theme,
            cx,
            |shell, caret| {
                let view = shell.prs.page_mut();
                view.typing = true;
                view.filter.click(caret.at, caret.extend, caret.clicks);
            },
        )
        .when(typing, |el| {
            el.child(self.typing(
                &self.pr_page_focus,
                |shell, event, window, cx| shell.pr_key_down(PrShown::Page, event, window, cx),
                cx,
            ))
        });
        let refresh = if self.prs.refreshing(Ulid::nil()) {
            disabled_icon_button("pr-page-refresh", Icon::RotateCw, theme.text_subtle, theme)
                .tooltip(tooltip(theme, "Refreshing…", ""))
        } else {
            icon_button("pr-page-refresh", Icon::RotateCw, theme)
                .focus_stop(theme)
                .tooltip(tooltip(theme, "Refresh", ""))
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.refresh_pr_lists(None, true, window, cx);
                }))
        };
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            // As far in as the fill of a row.
            .px(px(space::XS))
            .child(segments)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(search_box(field, None, typing, theme)),
            )
            .child(refresh)
    }

    /// The blocks, or the one sentence that says why there is none.
    fn pr_page_body(
        &self,
        now: i64,
        focused: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let state = |sentence: SharedString| {
            let glyph = Some(Icon::GitPullRequest);
            empty_state(theme, glyph, None, sentence, None).flex_1()
        };
        let loading = || {
            message(theme, None, "Loading…".into(), None)
                .flex_1()
                .into_any_element()
        };
        let busy = self.prs.busy(Ulid::nil()) || self.prs.refreshing(Ulid::nil());
        if self.prs.accounts().is_empty() {
            if busy {
                return loading();
            }
            return state("Connect GitHub or GitLab to see your pull requests.".into())
                .child(
                    primary_button("pr-page-connect", "Connect", None, theme)
                        .mt(px(space::XS))
                        .focus_stop_filled(theme)
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.open_connect_forge(ConnectTo::Any, window, cx);
                        })),
                )
                .into_any_element();
        }
        let view = self.prs.page();
        let count = view.lines().len();
        if count == 0 {
            if busy && self.prs.lists().is_empty() {
                return loading();
            }
            let filtered = !view.filter.as_str().trim().is_empty();
            // A failed list is not an empty one.
            let error =
                (self.prs.page_error()).filter(|_| !filtered || self.prs.lists().is_empty());
            if let Some(error) = error {
                return state(error.to_owned().into())
                    .child(
                        self.retry_button(
                            "pr-page-try",
                            "Try again",
                            theme,
                            cx,
                            Box::new(|shell, window, cx| shell.pr_retry(PrShown::Page, window, cx)),
                        )
                        .mt(px(space::XS)),
                    )
                    .into_any_element();
            }
            let sentence = match view.section {
                _ if filtered => "Nothing matches.",
                Section::NeedsReview => "Nothing needs your review.",
                Section::Mine => "You have no open pull requests.",
                Section::All => "No open pull requests.",
            };
            return state(sentence.into()).into_any_element();
        }
        uniform_list(
            "pr-page-list",
            count,
            cx.processor(move |shell, range: std::ops::Range<usize>, _, cx| {
                let theme = cx.theme();
                let at = shell.pr_page_at(focused);
                let lines = shell.prs.page().lines();
                range
                    .filter_map(|i| lines.get(i))
                    .map(|line| shell.pr_page_line(line, at.as_ref(), now, theme, cx))
                    .collect()
            }),
        )
        .track_scroll(&view.scroll)
        .flex_1()
        .min_h_0()
        .into_any_element()
    }

    fn pr_page_line(
        &self,
        line: &Line,
        at: Option<&PrRef>,
        now: i64,
        theme: &Theme,
        cx: &Context<'_, Self>,
    ) -> gpui::AnyElement {
        let content = match line {
            Line::Repo { account_id, path } => {
                let host = (self.prs.account(*account_id))
                    .map_or("", |account| host_of(&account.base_url));
                // The head sits at the bottom of its line, on its block.
                div()
                    .size_full()
                    .flex()
                    .items_end()
                    .gap(px(space::S))
                    .px(px(space::S))
                    .pb(px(space::XS))
                    .text_size(font_size::META)
                    .whitespace_nowrap()
                    .child(
                        div()
                            .flex_none()
                            .text_color(rgb(theme.text_muted))
                            .child(host.to_owned()),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight(weight::SEMIBOLD))
                            .text_color(rgb(theme.text))
                            .child(path.clone()),
                    )
                    .into_any_element()
            }
            Line::Pr(pr) => {
                let kind =
                    (self.prs.account(pr.pr.account_id)).map_or(ForgeKind::Github, |a| a.kind);
                let id = format!("pr-{}-{}-{}", pr.pr.account_id, pr.pr.path, pr.pr.number);
                let target = pr.pr.clone();
                pr_row(id.into(), pr, kind, at == Some(&pr.pr), now, theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.prs.page_mut().typing = false;
                        shell.pr_page_open(target.clone(), window, cx);
                    }))
                    .into_any_element()
            }
        };
        div()
            .w_full()
            .h(theme::rems_px(theme::PR_ROW_HEIGHT))
            .px(px(space::XS))
            .child(content)
            .into_any_element()
    }
}
