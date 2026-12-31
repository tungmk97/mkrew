//! The right panel's pull requests tab: the filter, repository chips, account notes, the groups
//! and their rows.

use mkrew_core::forge::host_of;
use mkrew_protocol::{
    AccountState, CiState, ForgeAccount, ForgeKind, ForgeLinkParams, ForgeRepo, PrSummary, RepoRef,
};
use mkrew_ui::git_history;
use mkrew_ui::pr_view::data::PrView;
use mkrew_ui::pr_view::list::{self, NoteAction, Pick, Row as PrRow};
use mkrew_ui::pr_view::number;
use mkrew_ui::pr_view::page::{self, Line};
use mkrew_ui::text_box::Input;

use super::pr_files::NOT_CONNECTED;
use crate::shell::pr_connect::ConnectTo;
use crate::*;

/// A list of pull requests on screen: a workspace's tab, or the page of all.
#[derive(Debug, Clone, Copy)]
pub(crate) enum PrShown {
    Tab(Ulid),
    Page,
}

/// The open "Remote and account" menu of a workspace's repositories.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PrRepoMenu {
    pub(crate) project_id: Ulid,
    pub(crate) position: Point<Pixels>,
}

/// What a press of Retry does.
type Act = Box<dyn Fn(&mut Shell, &mut Window, &mut Context<'_, Shell>)>;

impl Shell {
    /// "Try again" as a button; without a connection it is off and says why.
    pub(super) fn retry_button(
        &self,
        id: &'static str,
        label: &'static str,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
        act: Act,
    ) -> gpui::Stateful<gpui::Div> {
        if self.connection.is_none() {
            return disabled_button(id, label, theme, false).tooltip(tooltip(
                theme,
                NOT_CONNECTED,
                "",
            ));
        }
        secondary_button(id, label, theme)
            .focusable_bordered(theme)
            .on_click(cx.listener(move |shell, _, window, cx| act(shell, window, cx)))
    }

    /// [`Shell::retry_button`] as the word at the end of a note.
    pub(super) fn retry_action(
        &self,
        id: SharedString,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
        act: Act,
    ) -> gpui::Stateful<gpui::Div> {
        if self.connection.is_none() {
            return div()
                .id(id)
                .flex_none()
                .px(px(space::XS))
                .text_size(font_size::META)
                .text_color(rgb(theme.text_disabled))
                .child("Retry")
                .tooltip(tooltip(theme, NOT_CONNECTED, ""));
        }
        row_action(id, "Retry", theme)
            .text_color(rgb(theme.accent_text))
            .focus_stop(theme)
            .on_click(cx.listener(move |shell, _, window, cx| act(shell, window, cx)))
    }
}

/// How a CI state is shown: icon, color, the word beside a job and the words for the whole.
pub(super) fn ci_look(
    ci: CiState,
    theme: &Theme,
) -> Option<(Icon, u32, &'static str, &'static str)> {
    let (glyph, color, word, words) = match ci {
        CiState::None => return None,
        CiState::Passed => (
            Icon::CircleCheck,
            theme.success_text,
            "Passed",
            "Checks passed",
        ),
        CiState::Failed => (
            Icon::CircleAlert,
            theme.danger_text,
            "Failed",
            "Checks failed",
        ),
        CiState::Running => (
            Icon::LoaderCircle,
            theme.status_needs_input,
            "Running",
            "Checks running",
        ),
    };
    Some((glyph, color, word, words))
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
        .children(ci_look(pr.ci, theme).map(|(icon, color, _, words)| {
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

/// The notes of a list, under its rows: one that comes late must not move a row away from
/// under the pointer.
pub(crate) fn notes_foot(notes: Vec<gpui::Div>) -> Option<gpui::Div> {
    (!notes.is_empty()).then(|| {
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .pb(px(space::S))
            .children(notes)
    })
}

/// Why what is shown may be old, and what to do about it.
pub(crate) fn note_line(
    text: String,
    action: Option<gpui::Stateful<gpui::Div>>,
    theme: &Theme,
) -> gpui::Div {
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
        .child(div().flex_1().min_w_0().child(text))
        .children(action)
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
pub(crate) fn clock(at: i64) -> String {
    let mut time = mkrew_ui::chat::clock_hms(at / 1000, &crate::shell::limits::local_offset);
    time.truncate(5);
    time
}

impl Shell {
    /// The line the keyboard is on: the picked one while it is listed, else the first while the
    /// list has the keyboard.
    fn pr_at(&self, rows: &[PrRow], project_id: Ulid, focused: bool) -> Option<Pick> {
        let picked = self.prs.view(project_id).and_then(|v| v.picked.clone());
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
        self.prs.view_mut(project_id).picked = Some(at.clone());
        match at {
            Pick::Others => self
                .prs
                .change_view(project_id, |view| view.others_open = !view.others_open),
            Pick::Pr(pr) => {
                let repo: Option<RepoRef> = (self.prs.shown_lists(project_id))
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
            self.pr_key_down(PrShown::Tab(project_id), event, window, cx);
        }
    }

    fn pr_typing(&mut self, on: PrShown) -> &mut bool {
        match on {
            PrShown::Tab(project_id) => &mut self.prs.view_mut(project_id).typing,
            PrShown::Page => &mut self.prs.page_mut().typing,
        }
    }

    fn pr_filter_text(&self, on: PrShown) -> &str {
        match on {
            PrShown::Tab(project_id) => {
                (self.prs.view(project_id)).map_or("", |view| view.filter.as_str())
            }
            PrShown::Page => self.prs.page().filter.as_str(),
        }
    }

    fn change_pr_filter(&mut self, on: PrShown, change: impl FnOnce(&mut Input, &mut bool)) {
        match on {
            PrShown::Tab(project_id) => (self.prs).change_view(project_id, |view| {
                change(&mut view.filter, &mut view.typing)
            }),
            PrShown::Page => {
                (self.prs).change_page(|view| change(&mut view.filter, &mut view.typing));
            }
        }
    }

    /// One row up or down from where the keyboard is.
    fn pr_step(&mut self, on: PrShown, down: bool, on_root: bool) {
        match on {
            PrShown::Tab(project_id) => {
                let rows = self.prs.rows(project_id);
                let at = self.pr_at(rows, project_id, on_root);
                if let Some(next) = list::step(rows, at.as_ref(), down) {
                    let picked = rows[next].pick();
                    let view = self.prs.view_mut(project_id);
                    view.picked = picked;
                    view.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
                }
            }
            PrShown::Page => {
                let at = self.pr_page_at(on_root);
                let view = self.prs.page_mut();
                if let Some(next) = page::step(view.lines(), at.as_ref(), down)
                    && let Line::Pr(pr) = &view.lines()[next]
                {
                    let picked = pr.pr.clone();
                    view.picked = Some(picked);
                    view.scroll.scroll_to_item(next, ScrollStrategy::Nearest);
                }
            }
        }
    }

    /// Enter on the list; `false`: it has no row.
    fn pr_enter(&mut self, on: PrShown, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        match on {
            PrShown::Tab(project_id) => {
                let at = self.pr_at(self.prs.rows(project_id), project_id, true);
                at.map(|at| self.pr_activate(project_id, at, window, cx))
                    .is_some()
            }
            PrShown::Page => (self.pr_page_at(true))
                .map(|at| self.pr_page_open(at, window, cx))
                .is_some(),
        }
    }

    /// The keys of the tab and of the page: ↑ ↓ and `j` `k` move, Enter opens, `/` goes to the
    /// filter, Esc clears it, Tab walks the buttons.
    pub(crate) fn pr_key_down(
        &mut self,
        on: PrShown,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let plain = !modifiers.modified();
        // Keys also bubble up from the buttons: those keep Enter and Space.
        let on_root = match on {
            PrShown::Tab(_) => &self.pr_focus,
            PrShown::Page => &self.pr_page_focus,
        }
        .is_focused(window);
        let typing = *self.pr_typing(on) && on_root;
        match key {
            "tab" if !(modifiers.control || modifiers.alt || modifiers.platform) => {
                *self.pr_typing(on) = false;
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            "up" | "down" | "j" | "k" if plain && !(typing && matches!(key, "j" | "k")) => {
                self.pr_step(on, matches!(key, "down" | "j"), on_root);
            }
            "enter" if plain && on_root => {
                if !self.pr_enter(on, window, cx) {
                    return;
                }
            }
            "escape" if plain && (typing || !self.pr_filter_text(on).is_empty()) => {
                self.change_pr_filter(on, |filter, typing| {
                    filter.clear();
                    *typing = false;
                });
            }
            "/" if plain && on_root && !typing => *self.pr_typing(on) = true,
            _ if typing => {
                let Some(edit) = field_edit(&event.keystroke, cx) else {
                    return;
                };
                self.change_pr_filter(on, |filter, _| edit.apply(filter, cx));
            }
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
        let view = self.prs.view(project_id).unwrap_or(&empty);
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
                let view = shell.prs.view_mut(project_id);
                view.typing = true;
                view.filter.click(caret.at, caret.extend, caret.clicks);
            },
        )
        .when(typing, |el| {
            el.child(self.typing(&self.pr_focus, Self::pr_field_key, cx))
        });
        let refresh = if self.prs.refreshing(project_id) {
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
        let all = icon_button("pr-all", Icon::Layers, theme)
            .focus_stop(theme)
            .tooltip(tooltip(
                theme,
                "All pull requests",
                self.keymap.label(Command::ShowPullRequests),
            ))
            .on_click(cx.listener(|shell, _, window, cx| shell.open_pr_page(window, cx)));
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
            .child(refresh)
            .child(all);
        div()
            .id("pr-panel")
            .size_full()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .track_focus(&self.pr_focus)
            .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                shell.pr_key_down(PrShown::Tab(project_id), event, window, cx);
            }))
            .child(header)
            .children(self.pr_repo_row(project_id, theme, cx))
            .child(self.pr_body(project_id, now, focused, theme, cx))
            .children(notes_foot(self.pr_notes(project_id, theme, cx)))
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
        let repos = self.prs.repos(project_id)?;
        let hosted: Vec<&ForgeRepo> = repos.iter().filter(|r| r.remote.is_some()).collect();
        let choice = hosted
            .iter()
            .any(|r| r.remotes.len() > 1 || r.accounts.len() > 1);
        if hosted.len() < 2 && !choice {
            return None;
        }
        let chips = (hosted.len() > 1).then(|| {
            let shown = self.prs.chip(project_id);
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
                    shell.prs.change_view(project_id, |view| view.repo = repo);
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
        let repos = self.prs.repos(menu.project_id);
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
            for account in (repo.accounts.iter()).filter_map(|id| self.prs.account(*id)) {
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
        let stamp = self.prs.stamp();
        self.forge_request::<ForgeRepo>(
            Request::ForgeLink(link),
            move |shell, reply, window, cx| match reply {
                Ok(linked) if shell.prs.current(stamp) => {
                    let change = shell.prs.linked(linked, stamp);
                    // The new choice's list is on its way before the tab draws again.
                    shell.refresh_pr_lists(Some(project_id), false, window, cx);
                    shell.pr_apply(change, cx);
                }
                Ok(_) => {}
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
        let chip = self.prs.chip(project_id);
        let mut used: Vec<Ulid> = (self.prs.repos(project_id).into_iter().flatten())
            .filter(|r| chip.is_none_or(|repo| r.at.repo == repo))
            .flat_map(|r| match &r.account_id {
                Some(id) => std::slice::from_ref(id),
                None => r.accounts.as_slice(),
            })
            .copied()
            .collect();
        used.sort_unstable();
        used.dedup();
        let accounts = used.into_iter().filter_map(|id| self.prs.account(id));
        self.pr_account_notes(PrShown::Tab(project_id), accounts, theme, cx)
    }

    /// Those of `accounts` that do not answer: why, and what to do.
    pub(crate) fn pr_account_notes<'a>(
        &self,
        on: PrShown,
        accounts: impl Iterator<Item = &'a ForgeAccount>,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::Div> {
        accounts
            .filter_map(|account| Some((account.id, list::note(account, clock)?)))
            .map(|(id, note)| {
                let action = note.action.map(|action| {
                    let name = match on {
                        PrShown::Tab(_) => format!("pr-note-{id}"),
                        PrShown::Page => format!("pr-page-note-{id}"),
                    };
                    match action {
                        NoteAction::Retry => {
                            let act: Act = Box::new(move |shell, window, cx| {
                                shell.pr_retry(on, window, cx);
                            });
                            self.retry_action(name.into(), theme, cx, act)
                        }
                        NoteAction::SignIn => {
                            row_action(SharedString::from(name), "Sign in again", theme)
                                .text_color(rgb(theme.accent_text))
                                .focus_stop(theme)
                                .on_click(cx.listener(move |shell, _, window, cx| {
                                    let to = ConnectTo::Account(id);
                                    shell.open_connect_forge(to, window, cx);
                                }))
                        }
                    }
                });
                note_line(note.text, action, theme)
            })
            .collect()
    }

    /// Retry and "Try again": the host is asked now.
    pub(crate) fn pr_retry(
        &mut self,
        on: PrShown,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match on {
            PrShown::Tab(project_id) => self.pr_came_on_screen(project_id, window, cx),
            PrShown::Page => {
                // The button goes when the answer is there: the keyboard must not go with it.
                window.focus(&self.pr_page_focus, cx);
                self.refresh_pr_lists(None, true, window, cx);
            }
        }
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
            let act: Act = Box::new(move |shell, window, cx| {
                shell.pr_came_on_screen(project_id, window, cx);
            });
            self.retry_button("pr-retry", "Try again", theme, cx, act)
                .mt(px(space::XS))
        };
        let error = self.prs.error(project_id);
        let Some(repos) = self.prs.repos(project_id) else {
            return match error {
                Some(error) => state(error.to_owned().into())
                    .child(retry(cx))
                    .into_any_element(),
                None => message(theme, None, "Loading…".into(), None)
                    .flex_1()
                    .into_any_element(),
            };
        };
        let chip = self.prs.chip(project_id);
        let shown = || (repos.iter()).filter(|r| chip.is_none_or(|repo| r.at.repo == repo));
        // The remote in use of a repository.
        let picked = |repo: &ForgeRepo| {
            let name = repo.remote.as_ref()?;
            repo.remotes
                .iter()
                .find(|r| &r.name == name)
                .map(|r| (r.host.clone(), r.address()))
        };
        if shown().all(|r| r.remote.is_none()) {
            return state("This workspace has no remote on GitHub or GitLab.".into())
                .into_any_element();
        }
        if shown().all(|r| r.account_id.is_none()) {
            let unknown = shown().filter(|r| r.accounts.is_empty()).find_map(picked);
            return match unknown {
                Some((host, address)) => {
                    let sentence = format!("Connect {address} to see its pull requests.");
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
                                    let to = ConnectTo::Host(address.clone(), kind);
                                    shell.open_connect_forge(to, window, cx);
                                })),
                        )
                        .into_any_element()
                }
                None => {
                    let (host, _) = shown().find_map(picked).unwrap_or_default();
                    state(format!("Cannot read this repository on {host}.").into())
                        .child(retry(cx))
                        .into_any_element()
                }
            };
        }
        if self.prs.shown_lists(project_id).next().is_none() {
            // A signed-out account loads nothing until the user signs in (spec §9).
            let signed_out = shown()
                .filter_map(|r| self.prs.account(r.account_id?))
                .find(|a| a.state == AccountState::SignedOut);
            if let Some(account) = signed_out
                && let Some(note) = list::note(account, clock)
            {
                let account_id = account.id;
                return state(note.text.into())
                    .child(
                        primary_button("pr-sign-in", "Sign in again", None, theme)
                            .mt(px(space::XS))
                            .focus_stop_filled(theme)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                let to = ConnectTo::Account(account_id);
                                shell.open_connect_forge(to, window, cx);
                            })),
                    )
                    .into_any_element();
            }
            return match error {
                Some(error) => state(error.to_owned().into())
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
        let count = self.prs.rows(project_id).len();
        if count == 0 {
            let filtered =
                (self.prs.view(project_id)).is_some_and(|v| !v.filter.as_str().trim().is_empty());
            let sentence = if filtered {
                "Nothing matches."
            } else {
                "No open pull requests."
            };
            return state(sentence.into()).into_any_element();
        }
        let scroll = (self.prs.view(project_id))
            .map(|v| v.scroll.clone())
            .unwrap_or_default();
        uniform_list(
            "pr-list",
            count,
            cx.processor(move |shell, range: std::ops::Range<usize>, _, cx| {
                let theme = cx.theme();
                let rows = shell.prs.rows(project_id);
                let at = shell.pr_at(rows, project_id, focused);
                range
                    .filter_map(|i| rows.get(i))
                    .map(|row| {
                        let selected = at.is_some() && row.pick() == at;
                        shell.pr_line(project_id, row, selected, now, theme, cx)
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
        row: &PrRow,
        selected: bool,
        now: i64,
        theme: &Theme,
        cx: &Context<'_, Self>,
    ) -> gpui::AnyElement {
        let pick = row.pick();
        let press = cx.listener(move |shell: &mut Shell, _: &gpui::ClickEvent, window, cx| {
            if let Some(at) = pick.clone() {
                shell.prs.view_mut(project_id).typing = false;
                shell.pr_activate(project_id, at, window, cx);
            }
        });
        match row {
            PrRow::Pr(pr) => {
                let kind =
                    (self.prs.account(pr.pr.account_id)).map_or(ForgeKind::Github, |a| a.kind);
                let id = format!("pr-{}-{}-{}", pr.pr.account_id, pr.pr.path, pr.pr.number);
                line(pr_row(id.into(), pr, kind, selected, now, theme).on_click(press))
            }
            &PrRow::Heading { group, count, open } => {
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
