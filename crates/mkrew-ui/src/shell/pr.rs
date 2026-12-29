//! Pull requests: what the daemon says about accounts, repositories and lists, when it is asked
//! again, and the commands that open the tab.

use mkrew_protocol::files::ProjectRef;
use mkrew_protocol::{ForgeAccount, ForgeListParams, ForgeRepo, PrList, PrRef, PrSummary, RepoRef};
use mkrew_ui::pr_view::list::{self, Group, Pick, Row as PrRow};
use serde::de::DeserializeOwned;

use crate::*;

/// What the daemon answered; read again after a reconnect.
#[derive(Default)]
pub(crate) struct PrData {
    pub(crate) accounts: Vec<ForgeAccount>,
    pub(crate) lists: Vec<PrList>,
    /// The repositories of the workspaces whose tab was on screen.
    pub(crate) repos: HashMap<Ulid, Vec<ForgeRepo>>,
    /// Why the last list or repository request of a workspace failed.
    pub(crate) errors: HashMap<Ulid, String>,
    /// Workspaces whose list is asked from the host now.
    pub(crate) refreshing: HashSet<Ulid>,
    /// Counts the reconnects: an answer of an earlier one is dropped.
    generation: u64,
    /// The accounts and cached lists are being read; `again` asks for one more round.
    loading: bool,
    again: bool,
}

impl PrData {
    /// Everything of the lost connection is gone.
    pub(crate) fn reset(&mut self) {
        *self = PrData {
            generation: self.generation + 1,
            ..PrData::default()
        };
    }

    pub(crate) fn lists_of(&self, project_id: Ulid) -> Vec<&PrList> {
        (self.lists.iter())
            .filter(|list| list.at.project_id == project_id)
            .collect()
    }

    /// Whether a list of `project_id` is on its way.
    pub(crate) fn busy(&self, project_id: Ulid) -> bool {
        self.loading || self.refreshing.contains(&project_id)
    }

    /// The count of "Needs my review" of a workspace.
    pub(crate) fn reviews(&self, project_id: Ulid) -> usize {
        let rows = list::rows(&self.lists_of(project_id), "", false);
        rows.iter()
            .find_map(|row| match row {
                PrRow::Heading {
                    group: Group::NeedsReview,
                    count,
                    ..
                } => Some(*count),
                _ => None,
            })
            .unwrap_or(0)
    }
}

/// What the user did in a workspace's tab; kept over a reconnect.
#[derive(Default)]
pub(crate) struct PrView {
    pub(crate) filter: Input,
    /// The filter has the keyboard; it shares `pr_focus` with the list.
    pub(crate) typing: bool,
    /// The repository chip; `None` shows all.
    pub(crate) repo: Option<String>,
    pub(crate) others_open: bool,
    pub(crate) picked: Option<Pick>,
    pub(crate) scroll: UniformListScrollHandle,
}

impl Shell {
    /// Ctrl+Shift+9: the right panel on the pull requests tab, whose list gets the keyboard; from
    /// a view without the panel, Terminals first.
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

    /// The workspace whose tab is on screen in the active window.
    pub(crate) fn pr_active_workspace(&self, cx: &App) -> Option<Ulid> {
        let host = HostId::Space(*self.spaces.get(&cx.active_window()?)?);
        self.pr_shown(host).then(|| self.workspace_of(host))?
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

    /// The accounts, then (with one) the cached lists of every workspace: after a connect of the
    /// socket and on `forge.changed`. One round runs at a time, and one more follows it when
    /// asked meanwhile.
    pub(crate) fn reload_prs(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.connection.is_none() {
            return;
        }
        if self.prs.loading {
            self.prs.again = true;
            return;
        }
        self.prs.loading = true;
        let generation = self.prs.generation;
        self.forge_request::<Vec<ForgeAccount>>(
            Request::ForgeAccounts,
            move |shell, reply, window, cx| {
                if shell.prs.generation != generation {
                    return;
                }
                match reply {
                    Ok(accounts) => shell.prs.accounts = accounts,
                    Err(error) => tracing::warn!("forge.accounts failed: {error}"),
                }
                if shell.prs.accounts.is_empty() {
                    shell.prs.lists.clear();
                    return shell.prs_reloaded(window, cx);
                }
                let all = ForgeListParams {
                    project_id: None,
                    refresh: false,
                };
                shell.forge_request::<Vec<PrList>>(
                    Request::ForgeList(all),
                    move |shell, reply, window, cx| {
                        if shell.prs.generation != generation {
                            return;
                        }
                        match reply {
                            Ok(lists) => shell.prs.lists = lists,
                            Err(error) => tracing::warn!("forge.list failed: {error}"),
                        }
                        shell.prs_reloaded(window, cx);
                    },
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    fn prs_reloaded(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.prs.loading = false;
        // An account may have come or gone: the repositories on screen link again.
        let shown: Vec<Ulid> = (self.spaces_shown())
            .filter(|(key, _)| self.pr_shown(HostId::Space(*key)))
            .filter_map(|(_, project)| project)
            .collect();
        self.prs.repos.retain(|id, _| shown.contains(id));
        for project_id in shown {
            self.load_pr_repos(project_id, window, cx);
        }
        self.prs_changed(cx);
        if std::mem::take(&mut self.prs.again) {
            self.reload_prs(window, cx);
        }
    }

    /// Counts follow the lists; the windows redraw.
    fn prs_changed(&mut self, cx: &mut Context<'_, Self>) {
        let reviews = (self.sidebar.projects().iter())
            .map(|project| (project.id, self.prs.reviews(project.id)))
            .filter(|(_, count)| *count > 0)
            .collect();
        self.sidebar.set_reviews(reviews);
        cx.notify();
    }

    fn load_pr_repos(&mut self, project_id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.connection.is_none() {
            return;
        }
        let generation = self.prs.generation;
        self.forge_request::<Vec<ForgeRepo>>(
            Request::ForgeRepos(ProjectRef { project_id }),
            move |shell, reply, _, cx| {
                if shell.prs.generation != generation {
                    return;
                }
                match reply {
                    Ok(repos) => {
                        shell.prs.repos.insert(project_id, repos);
                    }
                    Err(error) => {
                        shell.prs.errors.insert(project_id, error);
                    }
                }
                cx.notify();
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
        if self.connection.is_none() || self.prs.accounts.is_empty() {
            return;
        }
        let key = project.unwrap_or_default();
        if refresh && !self.prs.refreshing.insert(key) {
            return;
        }
        let generation = self.prs.generation;
        let params = ForgeListParams {
            project_id: project,
            refresh,
        };
        self.forge_request::<Vec<PrList>>(
            Request::ForgeList(params),
            move |shell, reply, _, cx| {
                if shell.prs.generation != generation {
                    return;
                }
                if refresh {
                    shell.prs.refreshing.remove(&key);
                }
                match (reply, project) {
                    (Ok(lists), Some(project_id)) => {
                        shell.prs.errors.remove(&project_id);
                        shell.prs.lists.retain(|l| l.at.project_id != project_id);
                        shell.prs.lists.extend(lists);
                    }
                    (Ok(lists), None) => {
                        shell.prs.errors.clear();
                        shell.prs.lists = lists;
                    }
                    (Err(error), Some(project_id)) => {
                        shell.prs.errors.insert(project_id, error);
                    }
                    (Err(error), None) => tracing::warn!("forge.list failed: {error}"),
                }
                shell.prs_changed(cx);
            },
            window,
            cx,
        );
        cx.notify();
    }

    pub(crate) fn forge_event(
        &mut self,
        event: &Event,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Event::ForgeChanged(changed) = event
            && changed.pr.is_none()
        {
            self.reload_prs(window, cx);
        }
    }

    /// Opens a pull request: its web page.
    pub(crate) fn open_pr(
        &mut self,
        at: RepoRef,
        pr: PrRef,
        _thread: Option<String>,
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let url = (self.prs.lists.iter())
            .filter(|list| list.at == at)
            .flat_map(|list| &list.prs)
            .find(|summary| summary.pr == pr)
            .map(|summary: &PrSummary| summary.url.as_str());
        // Host text is untrusted: only web links open.
        if let Some(url) = url.filter(|u| u.starts_with("https://") || u.starts_with("http://")) {
            cx.open_url(url);
        }
    }
}
