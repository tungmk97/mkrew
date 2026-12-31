//! Pull requests: what the daemon says about accounts, repositories and lists, when it is asked
//! again, and the commands that open the tab.

use mkrew_core::link::PrLink;
use mkrew_protocol::files::ProjectRef;
use mkrew_protocol::{ForgeAccount, ForgeListParams, ForgeRepo, PrList};
use mkrew_ui::pr_view::data::{Change, Screen};
use mkrew_ui::settings_dialog::Tab;
use serde::de::DeserializeOwned;

use crate::*;

impl Shell {
    /// The right panel on the pull requests tab, whose list gets the keyboard; from a view
    /// without the panel, Terminals first. The first step of `Ctrl+Shift+9` (`pr_shortcut`).
    pub(crate) fn show_pr_panel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(project_id) = self.workspace_in(window) else {
            return;
        };
        if !self.panel_view(self.space_host(window)) {
            self.show_view(View::Terminals, window, cx);
        }
        self.show_panel_tab(PanelTab::PullRequests, window, cx);
        // Without loaded tabs the Terminals view draws no panel: nothing to focus.
        if self.tabs.contains_key(&project_id) {
            window.focus(&self.pr_focus, cx);
        }
    }

    /// The right panel of `host` shows the pull requests tab.
    pub(crate) fn pr_shown(&self, host: HostId) -> bool {
        self.panel_shown(host) && self.panel(host).tab == PanelTab::PullRequests
    }

    /// The tab of `project_id` came on screen: asked at once (spec §7).
    pub(crate) fn pr_came_on_screen(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.load_pr_repos(project_id, window, cx);
        self.refresh_pr_lists(Some(project_id), true, window, cx);
    }

    /// The PRs tabs and the page of every window that is not minimized or hidden ask the host
    /// again (spec §7).
    pub(crate) fn refresh_prs_shown(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let mut page = false;
        for (key, project) in self.spaces_shown() {
            let host = HostId::Space(key);
            if !self.space_visible(host) {
                continue;
            }
            page |= self.view(host) == View::PullRequests;
            if let Some(project_id) = project.filter(|_| self.pr_shown(host)) {
                self.refresh_pr_lists(Some(project_id), true, window, cx);
            }
        }
        if page {
            self.refresh_pr_lists(None, true, window, cx);
        }
    }

    /// Sends a `forge.*` request; `done` always gets an answer.
    pub(crate) fn forge_request<T: DeserializeOwned + 'static>(
        &mut self,
        request: Request,
        done: impl FnOnce(&mut Shell, Result<T, String>, &mut Window, &mut Context<'_, Shell>) + 'static,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return done(self, Err("Not connected to the daemon.".into()), window, cx);
        };
        let call = connection.call::<T>(request);
        cx.spawn_in(window, async move |this, cx| {
            let reply = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                done(shell, reply, window, cx);
            });
        })
        .detach();
    }

    /// What of the pull requests the windows draw now.
    fn pr_screen(&self) -> Screen {
        let mut screen = Screen {
            full_sidebar: self.sidebar_layout.mode() == mkrew_core::settings::SidebarMode::Full,
            settings: (self.settings_dialog.as_ref()).is_some_and(|d| d.tab == Tab::PullRequests),
            ..Screen::default()
        };
        screen.panes = !self.pr_panes.is_empty() && !self.prs_on_screen().is_empty();
        screen.page = (self.spaces_shown())
            .any(|(key, _)| self.view(HostId::Space(key)) == View::PullRequests);
        for (key, project) in self.spaces_shown() {
            let (host, Some(project_id)) = (HostId::Space(key), project) else {
                continue;
            };
            if self.panel_shown(host) {
                screen.panels.push(project_id);
            }
            if self.pr_shown(host) {
                screen.tabs.push(project_id);
            }
        }
        screen
    }

    /// The counts follow; the windows redraw only when they show something else.
    pub(crate) fn pr_apply(&mut self, change: Change, cx: &mut Context<'_, Self>) {
        if change.counts() {
            self.sidebar.set_reviews(self.prs.all_reviews().clone());
        }
        if change.visible(&self.pr_screen()) {
            cx.notify();
        }
    }

    /// The accounts, then (with one) the cached lists of every workspace: after a connect of the
    /// socket and on `forge.changed`. One round runs at a time, and one more follows it when
    /// asked meanwhile.
    pub(crate) fn reload_prs(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.connection.is_none() {
            return;
        }
        let Some(stamp) = self.prs.begin_round() else {
            return;
        };
        self.forge_request::<Vec<ForgeAccount>>(
            Request::ForgeAccounts,
            move |shell, reply, window, cx| {
                if !shell.prs.current(stamp) {
                    return;
                }
                let mut arrived = false;
                match reply {
                    Ok(accounts) => {
                        let (change, first) = shell.prs.set_accounts(accounts);
                        arrived = first;
                        shell.pr_apply(change, cx);
                    }
                    Err(error) => tracing::warn!("forge.accounts failed: {error}"),
                }
                if shell.prs.accounts().is_empty() {
                    return shell.prs_reloaded(false, window, cx);
                }
                let all = ForgeListParams {
                    project_id: None,
                    refresh: false,
                };
                let stamp = shell.prs.stamp();
                shell.forge_request::<Vec<PrList>>(
                    Request::ForgeList(all),
                    move |shell, reply, window, cx| {
                        if !shell.prs.current(stamp) {
                            return;
                        }
                        let change = match reply {
                            Ok(lists) => shell.prs.set_lists(None, lists, stamp),
                            // Under the nil id: the page says it.
                            Err(error) => {
                                tracing::warn!("forge.list failed: {error}");
                                shell.prs.list_failed(Ulid::nil(), error, stamp)
                            }
                        };
                        shell.pr_apply(change, cx);
                        shell.prs_reloaded(arrived, window, cx);
                    },
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    /// `arrived`: the first accounts since the start or the reconnect.
    fn prs_reloaded(&mut self, arrived: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let again = self.prs.end_round();
        self.retitle_pr_panes(cx);
        // An account may have come or gone: the repositories on screen link again.
        let shown = self.pr_screen().tabs;
        self.prs.retain_repos(&shown);
        for &project_id in &shown {
            self.load_pr_repos(project_id, window, cx);
        }
        // The tab came on screen before there was an account to ask (spec §7).
        if arrived {
            self.refresh_prs_shown(window, cx);
        }
        // The round is over: a tab without a list says so instead of "Loading…".
        if (shown.iter()).any(|&id| self.prs.shown_lists(id).next().is_none()) {
            cx.notify();
        }
        if again {
            self.reload_prs(window, cx);
        }
    }

    fn load_pr_repos(&mut self, project_id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.connection.is_none() {
            return;
        }
        let stamp = self.prs.stamp();
        self.forge_request::<Vec<ForgeRepo>>(
            Request::ForgeRepos(ProjectRef { project_id }),
            move |shell, reply, window, cx| match shell.prs.set_repos(project_id, reply, stamp) {
                Some(change) => shell.pr_apply(change, cx),
                None => shell.load_pr_repos(project_id, window, cx),
            },
            window,
            cx,
        );
    }

    /// `forge.list` of one workspace or of all; `refresh` asks the host (the daemon answers from
    /// its cache while that is younger than 10 s). Without an account nothing is asked.
    pub(crate) fn refresh_pr_lists(
        &mut self,
        project: Option<Ulid>,
        refresh: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.connection.is_none() || self.prs.accounts().is_empty() {
            return;
        }
        let Some((stamp, change)) = self.prs.begin_list(project, refresh) else {
            return;
        };
        self.pr_apply(change, cx);
        let params = ForgeListParams {
            project_id: project,
            refresh,
        };
        self.forge_request::<Vec<PrList>>(
            Request::ForgeList(params),
            move |shell, reply, _, cx| {
                let change = shell.prs.end_list(project, refresh, stamp);
                shell.pr_apply(change, cx);
                let change = match (reply, project) {
                    (Ok(lists), _) => shell.prs.set_lists(project, lists, stamp),
                    (Err(error), Some(project_id)) => {
                        shell.prs.list_failed(project_id, error, stamp)
                    }
                    // Under the nil id: the page's.
                    (Err(error), None) => shell.prs.list_failed(Ulid::nil(), error, stamp),
                };
                shell.pr_apply(change, cx);
            },
            window,
            cx,
        );
    }

    pub(crate) fn forge_event(
        &mut self,
        event: &Event,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Event::ForgeClicked(clicked) = event {
            let link = PrLink {
                project: clicked.project_id,
                pr: clicked.pr.clone(),
                thread: clicked.thread.clone(),
            };
            self.jump_to_pr(link, window, cx);
        }
        if let Event::ForgeChanged(changed) = event {
            if changed.pr.is_none() {
                self.reload_prs(window, cx);
            }
            self.pr_panes_changed(changed.account_id, changed.pr.as_ref(), window, cx);
        }
    }
}
