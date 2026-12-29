//! The right panel's pull requests tab: the filter, repository chips, account notes, the groups
//! and their rows.

use mkrew_core::forge::host_of;
use mkrew_protocol::{CiState, ForgeKind, ForgeLinkParams, ForgeRepo, PrList, PrSummary, RepoRef};
use mkrew_ui::git_history;
use mkrew_ui::pr_view::list::{self, NoteAction, Pick, Row as PrRow};
use mkrew_ui::pr_view::number;

use crate::shell::pr::PrView;
use crate::shell::pr_connect::address_of;
use crate::*;

/// The open "Remote and account" menu of a workspace's repositories.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PrRepoMenu {
    pub(crate) project_id: Ulid,
    pub(crate) position: Point<Pixels>,
}

/// One row of a list of pull requests: number and title, then author and age, with the CI mark
/// and the open threads at the right.
pub(crate) fn pr_row(
    id: SharedString,
    pr: &PrSummary,
    kind: ForgeKind,
    selected: bool,
    now: i64,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let ci = match pr.ci {
        CiState::None => None,
        CiState::Passed => Some((Icon::CircleCheck, theme.success_text, "Checks passed")),
        CiState::Failed => Some((Icon::CircleAlert, theme.danger_text, "Checks failed")),
        CiState::Running => Some((
            Icon::LoaderCircle,
            theme.status_needs_input,
            "Checks running",
        )),
    };
    let title = div()
        .id(SharedString::from(format!("{id}-title")))
        .min_w_0()
        .truncate()
        .child(pr.title.clone())
        .tooltip(tooltip(theme, &pr.title, ""));
    let age = git_history::age(pr.updated_at, now);
    let meta = match &pr.author {
        Some(author) => format!("{author} · {age}"),
        None => age,
    };
    let text = div()
        .flex_1()
        .min_w_0()
        .when(pr.draft, |el| el.opacity(opacity::DIMMED))
        .child(
            div()
                .flex()
                .gap(px(space::XS))
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(theme.text_muted))
                        .child(number(kind, pr.pr.number)),
                )
                .child(title),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::XS))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_size(font_size::META)
                .text_color(rgb(theme.text_muted))
                .child(div().min_w_0().truncate().child(meta))
                .when(pr.draft, |el| {
                    el.child("·")
                        .child(icon_svg(
                            Icon::GitPullRequestDraft,
                            theme::ICON_SIZE_SMALL,
                            theme.text_muted,
                        ))
                        .child(div().flex_none().child("Draft"))
                }),
        );
    let marks = SharedString::from(format!("{id}-ci"));
    list_row(id, selected, theme)
        .size_full()
        .pl(px(space::S))
        .pr(px(space::S))
        .child(text)
        .children(ci.map(|(icon, color, words)| {
            div()
                .id(marks)
                .flex_none()
                .child(icon_svg(icon, theme::ICON_SIZE_SMALL, color))
                .tooltip(tooltip(theme, words, ""))
        }))
        .children(pr.open_threads.filter(|n| *n > 0).map(|n| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::XS))
                .text_size(font_size::META)
                .text_color(rgb(theme.text_muted))
                .child(icon_svg(
                    Icon::MessageSquare,
                    theme::ICON_SIZE_SMALL,
                    theme.text_muted,
                ))
                .child(n.to_string())
        }))
}

/// A list line in the height of its `uniform_list`.
fn line(row: impl IntoElement) -> gpui::AnyElement {
    div()
        .w_full()
        .h(theme::rems_px(theme::PR_ROW_HEIGHT))
        .px(px(space::XS))
        .child(row)
        .into_any_element()
}

/// `14:20`, local time, of Unix ms.
fn clock(at: i64) -> String {
    let mut time = mkrew_ui::chat::clock_hms(at / 1000, &crate::shell::limits::local_offset);
    time.truncate(5);
    time
}

impl Shell {
    /// The repository chip in use: the chosen one while it is still listed.
    fn pr_repo_chip(&self, project_id: Ulid) -> Option<&str> {
        let chosen = self.pr_views.get(&project_id)?.repo.as_deref()?;
        let repos = self.prs.repos.get(&project_id)?;
        (repos.iter().any(|r| r.at.repo == chosen)).then_some(chosen)
    }

    fn pr_lists(&self, project_id: Ulid) -> Vec<&PrList> {
        let chip = self.pr_repo_chip(project_id);
        let mut lists = self.prs.lists_of(project_id);
        lists.retain(|list| chip.is_none_or(|repo| list.at.repo == repo));
        lists
    }

    /// The lines of the list as drawn.
    fn pr_rows(&self, project_id: Ulid) -> Vec<PrRow<'_>> {
        let view = self.pr_views.get(&project_id);
        list::rows(
            &self.pr_lists(project_id),
            view.map_or("", |v| v.filter.as_str()),
            view.is_some_and(|v| v.others_open),
        )
    }

    /// The line the keyboard is on: the picked one while it is listed, else the first while the
    /// list has the keyboard.
    fn pr_at(&self, rows: &[PrRow<'_>], project_id: Ulid, focused: bool) -> Option<Pick> {
        let picked = self
            .pr_views
            .get(&project_id)
            .and_then(|v| v.picked.clone());
        picked
            .filter(|at| rows.iter().any(|row| row.pick().as_ref() == Some(at)))
            .or_else(|| {
                let first = list::step(rows, None, true).filter(|_| focused)?;
                rows[first].pick()
            })
    }

    fn pr_activate(
        &mut self,
        project_id: Ulid,
        at: Pick,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let view = self.pr_views.entry(project_id).or_default();
        view.picked = Some(at.clone());
        match at {
            Pick::Others => view.others_open = !view.others_open,
            Pick::Pr(pr) => {
                let repo: Option<RepoRef> = (self.pr_lists(project_id).iter())
                    .find(|list| list.prs.iter().any(|p| p.pr == pr))
                    .map(|list| list.at.clone());
                if let Some(repo) = repo {
                    self.open_pr(repo, pr, None, window, cx);
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn pr_field_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(project_id) = self.workspace_in(window) {
            self.pr_key_down(project_id, event, window, cx);
        }
    }

    /// ↑ ↓ and `j` `k` move, Enter opens, `/` goes to the filter, Esc clears it, Tab walks the
    /// buttons.
    fn pr_key_down(
        &mut self,
        project_id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let plain = !modifiers.modified();
        // Keys also bubble up from the tab's buttons: those keep Enter and Space.
        let on_root = self.pr_focus.is_focused(window);
        let view = self.pr_views.entry(project_id).or_default();
        let typing = view.typing && on_root;
        match key {
            "tab" if !(modifiers.control || modifiers.alt || modifiers.platform) => {
                view.typing = false;
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            "up" | "down" | "j" | "k" if plain && !(typing && matches!(key, "j" | "k")) => {
                let down = matches!(key, "down" | "j");
                let rows = self.pr_rows(project_id);
                let at = self.pr_at(&rows, project_id, on_root);
                let next = list::step(&rows, at.as_ref(), down);
                let picked = next.and_then(|i| rows[i].pick());
                if let (Some(next), Some(view)) = (next, self.pr_views.get_mut(&project_id)) {
                    view.picked = picked;
                    view.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
                }
            }
            "enter" if plain && on_root => {
                let rows = self.pr_rows(project_id);
                let Some(at) = self.pr_at(&rows, project_id, true) else {
                    return;
                };
                self.pr_activate(project_id, at, window, cx);
            }
            "escape" if plain && (typing || !view.filter.as_str().is_empty()) => {
                view.filter.clear();
                view.typing = false;
            }
            "/" if plain && on_root && !typing => view.typing = true,
            _ if typing => match field_edit(&event.keystroke, cx) {
                Some(edit) => edit.apply(&mut view.filter, cx),
                None => return,
            },
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn render_pr_panel(
        &self,
        project_id: Ulid,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let empty = PrView::default();
        let view = self.pr_views.get(&project_id).unwrap_or(&empty);
        let focused = self.pr_focus.is_focused(window);
        let typing = view.typing && focused;
        let field = caret_field_bare(
            "pr-filter",
            &view.filter,
            "Filter pull requests",
            typing,
            theme,
            cx,
            move |shell, caret| {
                let view = shell.pr_views.entry(project_id).or_default();
                view.typing = true;
                view.filter.click(caret.at, caret.extend, caret.clicks);
            },
        )
        .when(typing, |el| {
            el.child(self.typing(&self.pr_focus, Self::pr_field_key, cx))
        });
        let refresh = if self.prs.refreshing.contains(&project_id) {
            disabled_icon_button("pr-refresh", Icon::RotateCw, theme.text_subtle, theme)
                .tooltip(tooltip(theme, "Refreshing…", ""))
        } else {
            icon_button("pr-refresh", Icon::RotateCw, theme)
                .focus_stop(theme)
                .tooltip(tooltip(theme, "Refresh", ""))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.pr_came_on_screen(project_id, window, cx);
                }))
        };
        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .px(px(space::M))
            .pt(px(space::S))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(search_box(field, None, typing, theme)),
            )
            .child(refresh);
        div()
            .id("pr-panel")
            .size_full()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .track_focus(&self.pr_focus)
            .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                shell.pr_key_down(project_id, event, window, cx);
            }))
            .child(header)
            .children(self.pr_repo_row(project_id, theme, cx))
            .children(self.pr_notes(project_id, theme, cx))
            .child(self.pr_body(project_id, now, focused, theme, cx))
            .into_any_element()
    }

    /// "All" and one chip per repository when there are several, and the menu that picks a
    /// repository's remote and account when there is a choice.
    fn pr_repo_row(
        &self,
        project_id: Ulid,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Div> {
        let repos = self.prs.repos.get(&project_id)?;
        let hosted: Vec<&ForgeRepo> = repos.iter().filter(|r| r.remote.is_some()).collect();
        let choice = hosted
            .iter()
            .any(|r| r.remotes.len() > 1 || r.accounts.len() > 1);
        if hosted.len() < 2 && !choice {
            return None;
        }
        let chips = (hosted.len() > 1).then(|| {
            let shown = self.pr_repo_chip(project_id);
            let workspace = self.workspace_name(project_id);
            let mut chips = vec![Chip {
                id: "pr-repo-all".into(),
                label: "All".into(),
                tip: "Every repository of the workspace".to_owned(),
                active: shown.is_none(),
                pick: None,
            }];
            chips.extend(hosted.iter().map(|repo| {
                let name = repo.at.repo.as_str();
                let label = if name.is_empty() { workspace } else { name };
                Chip {
                    id: SharedString::from(format!("pr-repo-{name}")),
                    label: label.to_owned().into(),
                    tip: format!("Only {label}"),
                    active: shown == Some(name),
                    pick: Some(name.to_owned()),
                }
            }));
            Self::chip_row(
                "Repo",
                chips,
                false,
                theme,
                move |shell, repo, window, cx| {
                    window.focus(&shell.pr_focus, cx);
                    shell.pr_views.entry(project_id).or_default().repo = repo;
                    cx.notify();
                },
                cx,
            )
        });
        let menu = choice.then(|| {
            icon_button("pr-repo-menu", Icon::Ellipsis, theme)
                .focus_stop(theme)
                .tooltip(tooltip(theme, "Remote and account", ""))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.open_pr_repo_menu(project_id, window, cx);
                }))
        });
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::XS))
                .px(px(space::M))
                .child(div().flex_1().min_w_0().children(chips))
                .children(menu),
        )
    }

    fn open_pr_repo_menu(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let position = if window.last_input_was_keyboard() {
            self.menu_anchor(&Anchor::RightPanel, window, cx)
        } else {
            window.mouse_position()
        };
        self.begin_menu(window, cx);
        self.pr_menu = Some(PrRepoMenu {
            project_id,
            position,
        });
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    /// For each repository: its remotes, then the accounts of the remote in use; the ones in
    /// use are checked.
    pub(crate) fn pr_repo_menu_rows(&self, menu: PrRepoMenu) -> Rows {
        let mut rows: Rows = Vec::new();
        let repos = self.prs.repos.get(&menu.project_id);
        let hosted: Vec<&ForgeRepo> = (repos.into_iter().flatten())
            .filter(|r| r.remote.is_some())
            .collect();
        for repo in &hosted {
            if !rows.is_empty() {
                rows.push(MenuRow::Separator);
            }
            // With several repositories each heading names its own.
            let heading = |what: &str| {
                let name = repo.at.repo.as_str();
                let name = if name.is_empty() {
                    self.workspace_name(menu.project_id)
                } else {
                    name
                };
                let text = if hosted.len() > 1 {
                    format!("{name}: {what}")
                } else {
                    what.to_owned()
                };
                MenuRow::Note(text.into())
            };
            rows.push(heading("Remote"));
            for remote in &repo.remotes {
                let (at, name) = (repo.at.clone(), remote.name.clone());
                rows.push(
                    MenuItem::new(
                        remote.name.clone(),
                        act(move |shell, window, cx| {
                            let link = ForgeLinkParams {
                                at: at.clone(),
                                remote: Some(name.clone()),
                                account_id: None,
                            };
                            shell.link_pr_repo(link, window, cx);
                        }),
                    )
                    .checked(repo.remote.as_deref() == Some(remote.name.as_str()))
                    .detail(remote.path.clone())
                    .tip(format!("{}/{}", remote.host, remote.path))
                    .row(),
                );
            }
            rows.push(heading("Account"));
            for account in (repo.accounts.iter())
                .filter_map(|id| self.prs.accounts.iter().find(|a| a.id == *id))
            {
                let (at, id) = (repo.at.clone(), account.id);
                rows.push(
                    MenuItem::new(
                        account.login.clone(),
                        act(move |shell, window, cx| {
                            let link = ForgeLinkParams {
                                at: at.clone(),
                                remote: None,
                                account_id: Some(id),
                            };
                            shell.link_pr_repo(link, window, cx);
                        }),
                    )
                    .checked(repo.account_id == Some(account.id))
                    .detail(host_of(&account.base_url).to_owned())
                    .row(),
                );
            }
        }
        rows
    }

    pub(crate) fn render_pr_repo_menu(
        &self,
        menu: PrRepoMenu,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        render_menu(
            self.menu_state(),
            "pr-repo-panel",
            self.pr_repo_menu_rows(menu),
            None,
            Place::At(menu.position),
            theme,
            cx,
        )
    }

    /// `forge.link`; its answer is shown, since no event follows.
    fn link_pr_repo(
        &mut self,
        link: ForgeLinkParams,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let project_id = link.at.project_id;
        self.forge_request::<ForgeRepo>(
            Request::ForgeLink(link),
            move |shell, reply, window, cx| match reply {
                Ok(linked) => {
                    let repos = shell.prs.repos.entry(project_id).or_default();
                    if let Some(repo) = repos.iter_mut().find(|r| r.at == linked.at) {
                        *repo = linked;
                    }
                    shell.refresh_pr_lists(Some(project_id), false, window, cx);
                    cx.notify();
                }
                Err(error) => {
                    shell.toast_error(format!("Cannot change the repository: {error}"), cx);
                }
            },
            window,
            cx,
        );
    }

    /// The accounts of the shown repositories that do not answer: why, and what to do.
    fn pr_notes(
        &self,
        project_id: Ulid,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::Div> {
        let chip = self.pr_repo_chip(project_id);
        let mut used: Vec<Ulid> = (self.prs.repos.get(&project_id).into_iter().flatten())
            .filter(|r| chip.is_none_or(|repo| r.at.repo == repo))
            .flat_map(|r| match &r.account_id {
                Some(id) => std::slice::from_ref(id),
                None => r.accounts.as_slice(),
            })
            .copied()
            .collect();
        used.sort_unstable();
        used.dedup();
        used.into_iter()
            .filter_map(|id| self.prs.accounts.iter().find(|a| a.id == id))
            .filter_map(|account| Some((account, list::note(account, clock)?)))
            .map(|(account, note)| {
                let action = note.action.map(|action| {
                    let (label, kind) = (account.id, account.kind);
                    let host = address_of(account);
                    let words = match action {
                        NoteAction::Retry => "Retry",
                        NoteAction::SignIn => "Sign in again",
                    };
                    row_action(SharedString::from(format!("pr-note-{label}")), words, theme)
                        .text_color(rgb(theme.accent_text))
                        .focus_stop(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| match action {
                            NoteAction::Retry => shell.pr_came_on_screen(project_id, window, cx),
                            NoteAction::SignIn => {
                                shell.open_connect_forge(Some((host.clone(), kind)), window, cx);
                            }
                        }))
                });
                div()
                    .flex_none()
                    .flex()
                    .items_start()
                    .gap(px(space::S))
                    .px(px(space::M))
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_muted))
                    .child(icon_svg(
                        Icon::TriangleAlert,
                        theme::ICON_SIZE_SMALL,
                        theme.status_needs_input,
                    ))
                    .child(div().flex_1().min_w_0().child(note.text))
                    .children(action)
            })
            .collect()
    }

    /// The list, or the one sentence that says why there is none.
    fn pr_body(
        &self,
        project_id: Ulid,
        now: i64,
        focused: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let state = |sentence: SharedString| {
            empty_state(theme, Some(Icon::GitPullRequest), None, sentence, None).flex_1()
        };
        let retry = |cx: &mut Context<'_, Self>| {
            secondary_button("pr-retry", "Try again", theme)
                .mt(px(space::XS))
                .focusable_bordered(theme)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.pr_came_on_screen(project_id, window, cx);
                }))
        };
        let error = self.prs.errors.get(&project_id);
        let Some(repos) = self.prs.repos.get(&project_id) else {
            return match error {
                Some(error) => state(error.clone().into())
                    .child(retry(cx))
                    .into_any_element(),
                None => message(theme, None, "Loading…".into(), None)
                    .flex_1()
                    .into_any_element(),
            };
        };
        let chip = self.pr_repo_chip(project_id);
        let shown = || (repos.iter()).filter(|r| chip.is_none_or(|repo| r.at.repo == repo));
        // The remote in use of a repository.
        let picked = |repo: &ForgeRepo| {
            let name = repo.remote.as_ref()?;
            repo.remotes
                .iter()
                .find(|r| &r.name == name)
                .map(|r| r.host.clone())
        };
        if shown().all(|r| r.remote.is_none()) {
            return state("This workspace has no remote on GitHub or GitLab.".into())
                .into_any_element();
        }
        if shown().all(|r| r.account_id.is_none()) {
            let unknown = shown().filter(|r| r.accounts.is_empty()).find_map(picked);
            return match unknown {
                Some(host) => {
                    let sentence = format!("Connect {host} to see its pull requests.");
                    let kind = if host == "github.com" {
                        ForgeKind::Github
                    } else {
                        ForgeKind::Gitlab
                    };
                    state(sentence.into())
                        .child(
                            primary_button("pr-connect", "Connect", None, theme)
                                .mt(px(space::XS))
                                .focus_stop_filled(theme)
                                .on_click(cx.listener(move |shell, _, window, cx| {
                                    let host = Some((host.clone(), kind));
                                    shell.open_connect_forge(host, window, cx);
                                })),
                        )
                        .into_any_element()
                }
                None => {
                    let host = shown().find_map(picked).unwrap_or_default();
                    state(format!("Cannot read this repository on {host}.").into())
                        .child(retry(cx))
                        .into_any_element()
                }
            };
        }
        if self.pr_lists(project_id).is_empty() {
            return match error {
                Some(error) => state(error.clone().into())
                    .child(retry(cx))
                    .into_any_element(),
                None if self.prs.busy(project_id) => message(theme, None, "Loading…".into(), None)
                    .flex_1()
                    .into_any_element(),
                None => state("Could not load the pull requests.".into())
                    .child(retry(cx))
                    .into_any_element(),
            };
        }
        let count = self.pr_rows(project_id).len();
        if count == 0 {
            let filtered = (self.pr_views.get(&project_id))
                .is_some_and(|v| !v.filter.as_str().trim().is_empty());
            let sentence = if filtered {
                "Nothing matches."
            } else {
                "No open pull requests."
            };
            return state(sentence.into()).into_any_element();
        }
        let scroll = (self.pr_views.get(&project_id))
            .map(|v| v.scroll.clone())
            .unwrap_or_default();
        uniform_list(
            "pr-list",
            count,
            cx.processor(move |shell, range: std::ops::Range<usize>, _, cx| {
                let theme = cx.theme();
                let rows = shell.pr_rows(project_id);
                let at = shell.pr_at(&rows, project_id, focused);
                range
                    .filter_map(|i| rows.get(i))
                    .map(|row| {
                        let selected = at.is_some() && row.pick() == at;
                        shell.pr_line(project_id, *row, selected, now, theme, cx)
                    })
                    .collect()
            }),
        )
        .track_scroll(&scroll)
        .flex_1()
        .min_h_0()
        .into_any_element()
    }

    fn pr_line(
        &self,
        project_id: Ulid,
        row: PrRow<'_>,
        selected: bool,
        now: i64,
        theme: &Theme,
        cx: &Context<'_, Self>,
    ) -> gpui::AnyElement {
        let pick = row.pick();
        let press = cx.listener(move |shell: &mut Shell, _: &gpui::ClickEvent, window, cx| {
            if let Some(at) = pick.clone() {
                shell.pr_views.entry(project_id).or_default().typing = false;
                shell.pr_activate(project_id, at, window, cx);
            }
        });
        match row {
            PrRow::Pr(pr) => {
                let kind = (self.prs.accounts.iter())
                    .find(|a| a.id == pr.pr.account_id)
                    .map_or(ForgeKind::Github, |a| a.kind);
                let id = format!("pr-{}-{}-{}", pr.pr.account_id, pr.pr.path, pr.pr.number);
                line(pr_row(id.into(), pr, kind, selected, now, theme).on_click(press))
            }
            PrRow::Heading { group, count, open } => {
                let words = format!("{} {count}", group.title());
                if group != list::Group::Others {
                    return line(
                        div()
                            .size_full()
                            .flex()
                            .items_end()
                            .px(px(space::S))
                            .pb(px(space::XS))
                            .child(overline(&words, theme)),
                    );
                }
                let chevron = if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                };
                // At the bottom of its line like the other headings, its fill only as high as
                // its text.
                let heading = list_row("pr-others", selected, theme)
                    .w_full()
                    .pl(px(space::S))
                    .gap(px(space::XS))
                    .child(overline(&words, theme))
                    .child(icon_svg(
                        chevron,
                        theme::ICON_SIZE_SMALL,
                        theme.chevron_color(),
                    ))
                    .on_click(press);
                line(div().size_full().flex().items_end().child(heading))
            }
        }
    }
}
