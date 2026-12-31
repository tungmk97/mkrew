//! How the pull request pane is drawn. Its state and requests are in `pr_pane`.

use mkrew_protocol::files::ProjectRef;
use mkrew_protocol::{
    AccountState, ForgeKind, ForgeRepo, PrDetail, PrRef, PrState, RepoRef, ReviewState,
};
use mkrew_ui::git_history;
use mkrew_ui::launch::Due;
use mkrew_ui::pr_view::connect;
use mkrew_ui::pr_view::list::{self, NoteAction};
use mkrew_ui::pr_view::number;
use mkrew_ui::pr_view::pane::{self, CheckoutButton, OverviewItem, Section, Target};
use mkrew_ui::pr_view::rows;
use mkrew_ui::pr_view::submit;
use mkrew_ui::preview::{self, Flavor};

use super::pr_files::ACCOUNT_GONE;
use super::pr_list::{ci_look, clock, note_line};
use super::pr_merge::{CHECKING_OUT, MERGING, WORKSPACE_REPO_ONLY};
use super::pr_pane::{PrPaneUi, web};
use super::pr_threads::was_at;
use super::widgets::DialogControl;
use crate::shell::pr_connect::ConnectTo;
use crate::*;

const OLDER_CHECKOUT: &str = "The checkout is at an older commit.";

impl Shell {
    /// The pane, ringed while it holds the keyboard itself: after `v` or a closed dialog no
    /// button or field shows where the keys go. The ring lies over the edge and moves nothing.
    pub(crate) fn render_pr_pane(
        &self,
        id: Ulid,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let holds = window.last_input_was_keyboard()
            && (self.pr_panes.get(&id)).is_some_and(|ui| ui.focus.is_focused(window));
        div()
            .size_full()
            .relative()
            .child(self.pr_pane_body(id, width, theme, window, cx))
            .when(holds, |el| {
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .border(px(theme::BORDER_WIDTH))
                        .border_color(rgb(theme.accent)),
                )
            })
            .into_any_element()
    }

    fn pr_pane_body(
        &self,
        id: Ulid,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(ui) = self.pr_panes.get(&id) else {
            return message(theme, None, "Opening the pull request…".into(), None)
                .size_full()
                .into_any_element();
        };
        // The cards of this frame say again that they are on screen.
        for card in (ui.draft_cards.values().map(|c| &c.ui)).chain(ui.cards.values()) {
            card.seen.set(None);
        }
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
            .key_context(PR_PANE_CONTEXT)
            .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                shell.pr_pane_key(id, event, window, cx);
            }));
        let account = self.prs.account(ui.model.pr.account_id);
        if self.prs.account_gone(ui.model.pr.account_id) {
            // The host was connected again, as the one account that fits: open it there.
            let button = match self.prs.replacement(ui.model.pr.account_id) {
                Some(account_id) => {
                    let pr = PrRef {
                        account_id,
                        ..ui.model.pr.clone()
                    };
                    primary_button("pr-pane-open-again", "Open again", None, theme).on_click(
                        cx.listener(move |shell, _, window, cx| {
                            shell.reopen_pr(id, pr.clone(), window, cx);
                        }),
                    )
                }
                None => {
                    // The account is gone: the form opens for its host, or after a restart
                    // for the one host that all remotes of the repository share.
                    let (at, account_id) = (ui.model.at.clone(), ui.model.pr.account_id);
                    primary_button("pr-pane-connect", "Connect", None, theme).on_click(cx.listener(
                        move |shell, _, window, cx| {
                            shell.connect_pr_host(at.clone(), account_id, window, cx);
                        },
                    ))
                }
            };
            let gone = empty_state(
                theme,
                Some(Icon::GitPullRequest),
                None,
                ACCOUNT_GONE.into(),
                None,
            )
            .child(button.mt(px(space::XS)).focus_stop_filled(theme));
            // What was typed for it can still be read, copied and discarded.
            let pr = &ui.model.pr;
            let typed: Vec<_> = (self.prs.replies_of(pr).into_iter())
                .map(|(thread, reply)| {
                    let text = reply.text.text();
                    self.pr_gone_reply(pr, thread, text, "Unsent reply.", theme, cx)
                        .flex_none()
                        .w_full()
                        .max_w(px(theme::PR_TEXT_WIDTH))
                })
                .collect();
            if typed.is_empty() {
                return pane.child(gone.size_full()).into_any_element();
            }
            let column = div()
                .id("pr-pane-gone")
                .size_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(space::L))
                .p(px(space::L))
                .child(gone.flex_none())
                .children(typed);
            return pane.child(column).into_any_element();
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
                None => self.retry_button(
                    "pr-pane-retry",
                    "Try again",
                    theme,
                    cx,
                    Box::new(move |shell, window, cx| shell.load_pr_pane(id, window, cx)),
                ),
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
            let load = Box::new(
                move |shell: &mut Shell, window: &mut Window, cx: &mut Context<'_, Shell>| {
                    shell.load_pr_pane(id, window, cx);
                },
            );
            self.retry_action("pr-pane-note-retry".into(), theme, cx, load)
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
            Section::Overview => self.pr_overview(id, ui, detail, now, cx),
            Section::Files => self.pr_files(id, ui, detail, width, theme, window, cx),
            Section::Commits => self.pr_commits(id, ui, detail, now, theme, cx),
        };
        // A dialog opens over the button under the pointer: its tooltip, still due, would show
        // on top of it. Only in the window of the dialog: the others keep their buttons' names.
        let covered = (self.pr_merge.is_some() || self.pr_submit.is_some())
            && self.modal_window() == Some(self.host_of(window));
        let narrow = width < theme::PR_NARROW_WIDTH;
        let actions = self.pr_actions(id, ui, narrow, covered, theme, cx);
        let notice = pane::notice_shown(ui.notice.as_deref(), self.pr_checkout_button(ui));
        let notice = notice.map(str::to_owned).map(|text| {
            let dismiss = row_action("pr-pane-notice-close".into(), "Dismiss", theme)
                .text_color(rgb(theme.accent_text))
                .focus_stop(theme)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    if let Some(ui) = shell.pr_panes.get_mut(&id) {
                        ui.notice = None;
                        window.focus(&ui.focus, cx);
                        cx.notify();
                    }
                }));
            note_line(text, Some(dismiss), theme).pb(px(space::S))
        });
        let checkout = (ui.model.section == Section::Overview)
            .then(|| self.pr_checkout_strip(id, ui, detail, theme, cx))
            .flatten();
        pane.child(pr_header(id, detail, kind, actions, now, theme, cx))
            .children(note.map(|note| note.pb(px(space::S))))
            .children(notice)
            .child(pr_sections(id, ui, detail, theme, cx))
            .children(checkout)
            .child(div().flex_1().min_h_0().flex().flex_col().child(body))
            .child(self.pr_footer(id, ui, covered, theme, cx))
            .into_any_element()
    }

    /// "Connect" of a pane whose account is gone with its host: the form opens for that host
    /// ([`connect::pane_host`]). The repositories are cached only while their PRs tab shows, so
    /// else they are asked for when the account does not tell.
    fn connect_pr_host(
        &mut self,
        at: RepoRef,
        account_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let seen = self.prs.seen_host(account_id);
        let cached = self.prs.repos(at.project_id);
        if seen.is_some() || cached.is_some() {
            let found = connect::pane_host(seen, Ok(cached.unwrap_or_default()), &at);
            return self.open_pane_host(found, window, cx);
        }
        let serial = self.intent.raise();
        self.forge_request::<Vec<ForgeRepo>>(
            Request::ForgeRepos(ProjectRef {
                project_id: at.project_id,
            }),
            move |shell, reply, window, cx| {
                if shell.intent.due(serial, true) != Due::Now {
                    return;
                }
                let repos = reply.as_deref().map_err(String::as_str);
                let found = connect::pane_host(None, repos, &at);
                shell.open_pane_host(found, window, cx);
            },
            window,
            cx,
        );
    }

    fn open_pane_host(
        &mut self,
        found: Result<(String, ForgeKind), String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match found {
            Ok((host, kind)) => {
                self.open_connect_forge(ConnectTo::Host(host, kind), window, cx);
            }
            Err(why) => self.toast_error(why, cx),
        }
    }

    /// Description, reviewers, checks and the conversation, as one column: a list, so a long
    /// conversation costs a frame only what is on screen.
    fn pr_overview(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        detail: &PrDetail,
        now: i64,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let threads = pane::conversation(detail);
        // Threads on files that are not in the diff, then replies whose thread is gone.
        let orphans = ui.model.orphans();
        let pr = &ui.model.pr;
        let gone = (self.prs.replies_of(pr).into_iter())
            .map(|(thread, _)| thread)
            .filter(|thread| !detail.threads.iter().any(|t| t.id == *thread));
        // The drafts no line of the diff shows: general ones, those of a file it lost, and all of
        // them while the files are not listed.
        let listed = ui.model.whole_files();
        let drafts = (self.prs.drafts(pr))
            .filter(|draft| match (&draft.draft().anchor, listed) {
                (None, _) => true,
                (Some(anchor), Some(files)) => rows::file_of(anchor, files).is_none(),
                (Some(_), None) => true,
            })
            .map(|draft| draft.id());
        let blocks = pane::overview_blocks(
            !detail.reviewers.is_empty(),
            detail.jobs.len(),
            (threads.into_iter().chain(orphans)).map(|thread| thread.id.as_str()),
            gone,
            drafts,
        );
        let revision = (ui.model.revision(), self.prs.replies_drawn(pr));
        let (blocks, focus) = ui.overview.sync(blocks, revision, cx);
        let home = ui.focus.clone();
        let (before, after) = &ui.overview.ends;
        let painted = Rc::clone(&ui.overview.painted);
        let items = list(
            ui.overview.list.clone(),
            cx.processor(move |shell, index: usize, window, cx| {
                painted.set(true);
                let theme = cx.theme().clone();
                let (Some(block), Some((all, end))) = (blocks.get(index), focus.get(index)) else {
                    return div().into_any_element();
                };
                let home = home.clone();
                // The checks are one group.
                let gap = match block {
                    OverviewItem::Job(1..) => space::S,
                    _ => space::L,
                };
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .px(px(space::L))
                    .pt(px(gap))
                    .when(index + 1 == blocks.len(), |el| el.pb(px(space::L)))
                    .track_focus(all)
                    // A click beside the controls gives the keyboard to the pane, not to
                    // the item, which may go away.
                    .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                        if !window.default_prevented() {
                            window.focus(&home, cx);
                            window.prevent_default();
                        }
                    })
                    .children(shell.pr_overview_block(id, block, now, &theme, window, cx))
                    .child(div().track_focus(end))
                    .into_any_element()
            }),
        )
        .w_full()
        .flex_1()
        .min_h_0();
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().track_focus(before))
            .child(items)
            .child(div().track_focus(after))
            .into_any_element()
    }

    /// One item of the Overview; `None` for what went since the list was built.
    fn pr_overview_block(
        &self,
        id: Ulid,
        block: &OverviewItem,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Div> {
        let ui = self.pr_panes.get(&id)?;
        let detail = ui.model.detail()?;
        let pr = &ui.model.pr;
        let column = || {
            div()
                .flex_none()
                .w_full()
                .max_w(px(theme::PR_TEXT_WIDTH))
                .flex()
                .flex_col()
                .gap(px(space::S))
        };
        Some(match block {
            OverviewItem::Description => {
                // A text is parsed off the UI thread: its source shows until then.
                if detail.description.trim().is_empty() {
                    column().child(meta_line(theme, "No description.".into()))
                } else {
                    column().children(match ui.model.text(pane::DESCRIPTION) {
                        Some(shown) => preview::blocks(&shown.blocks, shown, Flavor::Doc, theme),
                        None => vec![div().child(detail.description.clone()).into_any_element()],
                    })
                }
            }
            OverviewItem::Reviewers => {
                let reviewers = detail.reviewers.iter().map(|reviewer| {
                    let (glyph, color, word) = match reviewer.state {
                        ReviewState::Waiting => (Icon::Clock, theme.text_muted, "Waiting"),
                        ReviewState::Commented => {
                            (Icon::MessageSquare, theme.text_muted, "Commented")
                        }
                        ReviewState::Approved => {
                            (Icon::CircleCheck, theme.success_text, "Approved")
                        }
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
                column().child(overline("Reviewers", theme)).child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_x(px(space::XL))
                        .gap_y(px(space::XS))
                        .children(reviewers),
                )
            }
            OverviewItem::Job(at) => {
                let job = detail.jobs.get(*at)?;
                let url = job.url.clone().filter(|url| web(url));
                let row = div()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .child(div().min_w_0().truncate().child(job.name.clone()))
                    .children(ci_look(job.state, theme).map(|(glyph, color, word, _)| {
                        icon_text(glyph, word, color)
                            .flex_none()
                            .text_color(rgb(color))
                    }))
                    .children(url.map(|url| {
                        row_action(SharedString::from(format!("pr-job-{at}")), "open", theme)
                            .text_color(rgb(theme.accent_text))
                            .focus_stop(theme)
                            .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url)))
                    }));
                column()
                    .children((*at == 0).then(|| overline("Checks", theme)))
                    .child(row)
            }
            OverviewItem::Heading { empty } => {
                let heading = column().child(overline("Conversation", theme));
                if *empty {
                    heading.child(meta_line(theme, "No comments yet.".into()))
                } else {
                    heading
                }
            }
            OverviewItem::Thread(thread) => {
                let thread = detail.threads.iter().find(|t| t.id == *thread)?;
                // Only a thread on a line that the diff lost says where it was.
                let at = thread.anchor.as_ref().map(|anchor| was_at(anchor, true));
                column().child(self.pr_card(id, ui, detail, thread, at, now, theme, window, cx))
            }
            OverviewItem::Gone(thread) => {
                let (_, reply) =
                    (self.prs.replies_of(pr).into_iter()).find(|(of, _)| of == thread)?;
                let why = "Unsent reply. Its thread was deleted.";
                column().child(self.pr_gone_reply(pr, thread, reply.text.text(), why, theme, cx))
            }
            OverviewItem::DraftsHeading => column().child(overline("Your draft comments", theme)),
            OverviewItem::Draft(draft) => {
                let draft = self.prs.draft(pr, *draft)?;
                let lost = draft.draft().anchor.is_some();
                column().child(self.pr_draft_card(id, ui, draft, lost, theme, window, cx))
            }
        })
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

/// Number and title with the actions, then author, branches, age and checks.
fn pr_header(
    id: Ulid,
    detail: &PrDetail,
    kind: ForgeKind,
    actions: [gpui::AnyElement; 2],
    now: i64,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::Div {
    let summary = &detail.summary;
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
        .children(ci_look(summary.ci, theme).map(|(glyph, color, _, words)| {
            icon_text(glyph, words, color).flex_none().ml(px(space::S))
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
                .children(actions)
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

impl Shell {
    /// Checkout and Merge of the header; icons in a narrow pane.
    fn pr_actions(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        narrow: bool,
        covered: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> [gpui::AnyElement; 2] {
        let off = |name: &'static str, label: &'static str, glyph: Icon, why: &str| {
            let tip = if narrow {
                format!("{label}: {why}")
            } else {
                why.to_owned()
            };
            let button = if narrow {
                disabled_icon_button(name, glyph, theme.text_disabled, theme)
            } else {
                disabled_button(name, label, theme, false)
            };
            button.tooltip(tooltip(theme, &tip, "")).into_any_element()
        };
        // An icon is named by its tooltip; `tip` says more about the press.
        let on = |name: &'static str, label: &'static str, glyph: Icon, tip: Option<&str>| {
            if narrow {
                let tip = tip.map_or_else(|| label.to_owned(), |tip| format!("{label}: {tip}"));
                icon_button(name, glyph, theme)
                    .when(!covered, |button| button.tooltip(tooltip(theme, &tip, "")))
                    .focus_stop(theme)
            } else {
                secondary_button(name, label, theme)
                    .focusable_bordered(theme)
                    .when_some(tip.filter(|_| !covered), |button, tip| {
                        button.tooltip(tooltip(theme, tip, ""))
                    })
            }
        };
        let child = !ui.model.at.repo.is_empty();
        let checkout = match self.pr_checkout_button(ui) {
            CheckoutButton::Running => off(
                "pr-checkout",
                CHECKING_OUT,
                Icon::LoaderCircle,
                CHECKING_OUT,
            ),
            CheckoutButton::Checkout if child => off(
                "pr-checkout",
                "Checkout",
                Icon::GitBranch,
                WORKSPACE_REPO_ONLY,
            ),
            state => {
                let (label, glyph, elsewhere) = match state {
                    CheckoutButton::Open { project, .. } => {
                        let names = (self.sidebar.projects().iter())
                            .map(|project| (project.id, project.name.as_str()));
                        let elsewhere = pane::opens_in(project, ui.project, names);
                        ("Open worktree", Icon::FolderOpen, elsewhere)
                    }
                    _ => ("Checkout", Icon::GitBranch, None),
                };
                on("pr-checkout", label, glyph, elsewhere.as_deref())
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.press_pr_checkout(id, window, cx);
                    }))
                    .into_any_element()
            }
        };
        let merge = match self.pr_merge_blocked(id) {
            Some(why) if why == MERGING => off("pr-merge", MERGING, Icon::LoaderCircle, MERGING),
            Some(why) => off("pr-merge", "Merge", Icon::GitMerge, &why),
            None => on("pr-merge", "Merge", Icon::GitMerge, None)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.open_pr_merge(id, window, cx);
                }))
                .into_any_element(),
        };
        [checkout, merge]
    }

    /// Above the Overview: that the checkout is behind, and after a merge or close the offer to
    /// remove its worktree.
    fn pr_checkout_strip(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        detail: &PrDetail,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Div> {
        let CheckoutButton::Open { task, .. } = self.pr_checkout_button(ui) else {
            return None;
        };
        let over = detail.summary.state != PrState::Open;
        let older = !over && ui.older_checkout == Some(task);
        let strip = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            .px(px(space::L))
            .pt(px(space::M));
        if older {
            let line = note_line(OLDER_CHECKOUT.to_owned(), None, theme).px_0();
            return Some(strip.child(line));
        }
        over.then(|| {
            strip.child(
                secondary_button("pr-remove-worktree", "Remove the worktree", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.remove_pr_worktree(id, window, cx);
                    })),
            )
        })
    }

    /// Where the unsent review is, and Submit.
    fn pr_footer(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        covered: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let state = self.prs.send_state(&ui.model.pr, ui.model.review());
        let comments = self.prs.tally(&ui.model.pr).total;
        let keys = self.keymap.label(Command::PrSubmit);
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
                    .child(submit::footer_of(state, comments)),
            )
            .child({
                let open = cx.listener(move |shell, _, window, cx| {
                    shell.open_pr_submit(id, window, cx);
                });
                match (self.pr_submit_off(id), self.pr_over(&ui.model.pr)) {
                    (Some(why), _) => disabled_button("pr-submit", "Submit review", theme, true)
                        .tooltip(tooltip(theme, &why, "")),
                    // Nothing can be sent; what was typed is still there to read and copy.
                    (None, Some(why)) => secondary_button("pr-submit", "Unsent review", theme)
                        .when(!covered, |button| button.tooltip(tooltip(theme, &why, "")))
                        .focusable_bordered(theme)
                        .on_click(open),
                    (None, None) => primary_button("pr-submit", "Submit review", None, theme)
                        .when(!covered, |button| {
                            button.tooltip(tooltip(theme, "Submit review", &keys))
                        })
                        .focus_stop_filled(theme)
                        .on_click(open),
                }
            })
    }
}
