//! E2E panes (spec 2026-12-26): their state, requests and actions.

use crate::*;
use mkrew_protocol::{
    E2eEnvironment, E2eRun, E2eRunParams, E2eRunRow, E2eRuns, E2eRunsParams, E2eStartParams,
    E2eStarted, E2eTarget,
};
use mkrew_ui::composer;
use mkrew_ui::db_view;
use mkrew_ui::e2e_view::{E2ePane, shot_key};
use mkrew_ui::media;
use std::borrow::Cow;

/// One E2E pane, keyed by its leaf id in `Shell.e2es`.
pub(crate) struct E2eUi {
    pub(crate) project: Ulid,
    /// The task worktree the leaf names.
    pub(crate) task: Option<Ulid>,
    pub(crate) model: E2ePane,
    pub(crate) focus: FocusHandle,
    /// The keys go to the filter field.
    pub(crate) typing: bool,
    /// The last drawing had the case list (a narrow pane shows one side), for Tab.
    pub(crate) list_drawn: Cell<bool>,
    /// The shown case's diagnostics are unfolded.
    pub(crate) diagnostics_open: bool,
    pub(crate) list_scroll: UniformListScrollHandle,
    pub(crate) case_scroll: ScrollHandle,
    /// The daemon connection was replaced: ask again.
    pub(crate) restart: bool,
    /// The folder changed while the pane was not on screen: ask when it is shown.
    pub(crate) stale: bool,
    /// Runs of this pane leave the test data as it is.
    pub(crate) keep_data: bool,
    /// Runs of this pane take every viewport.
    pub(crate) all_viewports: bool,
    /// The environment is shown under the header.
    pub(crate) env: Option<E2eEnv>,
}

/// What `e2e.env` said.
pub(crate) enum E2eEnv {
    Loading,
    Got(Result<E2eEnvironment, String>),
}

impl E2eUi {
    pub(crate) fn target(&self) -> E2eTarget {
        E2eTarget {
            project_id: self.project,
            worktree_task_id: self.task,
        }
    }
}

/// A popover of the pane; the payload is the pane id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum E2eMenu {
    Runs(Ulid),
    Scope(Ulid),
    Target(Ulid),
    /// Fix with agent.
    Agent(Ulid),
    /// Set up with agent, without a harness.
    Setup(Ulid),
}

/// What the draft is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum E2eFix {
    Case,
    All,
    /// No failure: the workspace has no harness yet.
    Setup,
}

impl Shell {
    /// The live agents that work in the pane's folder, the last active first.
    fn e2e_agents(&self, ui: &E2eUi) -> Vec<&Session> {
        let mut agents: Vec<&Session> = (self.sidebar.sessions().iter())
            .filter(|s| s.project_id == ui.project && s.kind == SessionKind::Agent)
            .filter(|s| s.state != SessionState::Exited)
            .filter(|s| self.session_worktree(s).map(|(task, _)| task) == ui.task)
            .collect();
        agents.sort_by_key(|s| std::cmp::Reverse(s.state_changed_at));
        agents
    }

    /// The menu rows that hand `fixes` to an agent: the case's menu, the header's "More" and
    /// the setup of a harness.
    fn e2e_fix_rows(&self, id: Ulid, ui: &E2eUi, fixes: &[(&'static str, E2eFix)]) -> Rows {
        let agents = self.e2e_agents(ui);
        // A new session starts in the project folder, so not for a worktree.
        if ui.task.is_some() && agents.is_empty() {
            let note = MenuRow::Note("No agent works in this worktree".into());
            // "More" has other rows below: the note needs to say what it is about.
            return match fixes {
                [(heading, _)] => vec![MenuRow::Heading((*heading).into()), note],
                _ => vec![note],
            };
        }
        let names: Vec<String> = (agents.iter())
            .map(|s| mkrew_ui::history::label(s))
            .collect();
        let now = status::now_ms();
        let mut rows: Rows = Vec::new();
        for &(heading, fix) in fixes {
            if fix == E2eFix::All && ui.model.failed() < 2 {
                continue;
            }
            if !rows.is_empty() {
                rows.push(MenuRow::Separator);
            }
            rows.push(MenuRow::Heading(heading.into()));
            rows.extend(agents.iter().zip(&names).map(|(agent, name)| {
                let session = agent.id;
                let label = if names.iter().filter(|other| *other == name).count() > 1 {
                    // Numbered by start, so a number stays with its agent; two can be of one
                    // age. The age, not the state: two waiting agents have the same state.
                    let since = (agent.started_at, agent.id);
                    let nth = 1
                        + (agents.iter().zip(&names))
                            .filter(|(a, other)| *other == name && (a.started_at, a.id) < since)
                            .count();
                    let age = status::format_duration(now - agent.started_at);
                    format!("{name} ({nth}) · {age} old")
                } else {
                    name.clone()
                };
                MenuItem::new(
                    label,
                    act(move |shell, window, cx| shell.e2e_draft(id, fix, session, window, cx)),
                )
                .row()
            }));
            if ui.task.is_none() {
                rows.push(
                    MenuItem::new(
                        "New agent session",
                        act(move |shell, window, cx| shell.e2e_new_agent(id, fix, window, cx)),
                    )
                    .lead(Lead::Icon(Icon::Plus))
                    .row(),
                );
            }
        }
        rows
    }

    /// The draft for the shown run, without the control characters a report may carry, or the
    /// one that sets up a harness.
    fn e2e_prompt(&self, id: Ulid, fix: E2eFix) -> Option<String> {
        let model = &self.e2es.get(&id)?.model;
        if fix == E2eFix::Setup {
            return Some(mkrew_core::e2e::BOOTSTRAP_PROMPT.to_owned());
        }
        let run = model.report()?;
        Some(composer::plain(match fix {
            E2eFix::Case => mkrew_core::e2e::fix_prompt(
                run,
                model.case()?,
                model.viewport().unwrap_or("default"),
            ),
            // `Setup` returned above.
            E2eFix::All | E2eFix::Setup => mkrew_core::e2e::fix_all_prompt(run),
        }))
    }

    /// Puts the prompt in `session`'s draft; the user sends it.
    fn e2e_draft(
        &mut self,
        id: Ulid,
        fix: E2eFix,
        session: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (Some(project), Some(text)) = (
            self.e2es.get(&id).map(|ui| ui.project),
            self.e2e_prompt(id, fix),
        ) else {
            return;
        };
        // The menu or button was drawn before: the session may have ended or been removed.
        let live = (self.sidebar.sessions().iter())
            .any(|s| s.id == session && s.state != SessionState::Exited);
        if !live {
            self.toast_error("That agent session has ended", cx);
            // "More" is always drawn; the case's button is not for every selection.
            let menu = match fix {
                E2eFix::Case => E2eMenu::Agent(id),
                E2eFix::All => E2eMenu::Scope(id),
                E2eFix::Setup => E2eMenu::Setup(id),
            };
            return self.open_e2e_menu(menu, window, cx);
        }
        self.open_session_of(project, session, window, cx);
        // Into omp's own field while Mkrew edits it, else into the composer; never into a
        // terminal, where a line break would send it.
        if self.composers.shown(session).is_none() {
            let gap = self.tsp_start_block(session);
            let typed = if gap.is_empty() {
                Cow::Borrowed(text.as_str())
            } else {
                Cow::Owned(format!("{gap}{text}"))
            };
            if self.tsp_type_in_field(session, &typed, cx) {
                return cx.notify();
            }
        }
        self.e2e_compose(session, &text, window, cx);
    }

    /// Adds `text` to `session`'s composer draft, and gives the composer the keyboard in the
    /// window that shows the session's pane.
    fn e2e_compose(
        &mut self,
        session: Ulid,
        text: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.composers.append(session, text);
        self.composer_reveal.set(true);
        self.handed_off.set(Some(session));
        let host = (self.tab_of_session(session))
            .and_then(|(project, tab)| self.terminal_host(project, tab));
        if let Some(host) = host {
            self.in_host(host, window, cx, move |shell, window, cx| {
                if shell.focused_session(window) == Some(session) && !shell.modal_open() {
                    window.focus(&shell.composer_focus, cx);
                }
            });
        }
        cx.notify();
    }

    /// Starts the workspace's default agent beside the pane and leaves it the draft.
    fn e2e_new_agent(
        &mut self,
        id: Ulid,
        fix: E2eFix,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = PaneKey::E2e(id);
        let Some(project) = self.e2es.get(&id).map(|ui| ui.project) else {
            return;
        };
        let (Some(text), Some(tab)) = (self.e2e_prompt(id, fix), self.tab_holding(project, &key))
        else {
            return;
        };
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        if self.still_starting(cx) || self.ask_for_default(project, SessionKind::Agent, window, cx)
        {
            return;
        }
        self.starting_pane = Some(SessionKind::Agent);
        let params = lifecycle::spawn_params(project, Some(tab), SessionKind::Agent, None);
        let call = connection.call::<SessionSpawnResult>(Request::SessionSpawn(params));
        // Where the keyboard is now: it follows the new pane only if it is still there.
        let at_click = (window.focused(cx), self.focused_key(window));
        // The filter shares the pane's focus handle: typing there shows only in `typing`.
        if let Some(ui) = self.e2es.get_mut(&id) {
            ui.typing = false;
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let spawned = call.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                shell.starting_pane = None;
                match spawned {
                    Ok(spawned) => {
                        let session = spawned.session_id;
                        let now = (window.focused(cx), shell.focused_key(window));
                        let typing = shell.e2es.get(&id).is_some_and(|ui| ui.typing);
                        let moved = keyboard_moved(&at_click, &now, typing);
                        shell.place_session_at(
                            (project, tab),
                            session,
                            &key,
                            Edge::Right,
                            window,
                            cx,
                        );
                        shell.sync_panes(window, cx);
                        // The agent is still starting: the draft waits in the composer.
                        if !moved {
                            shell.e2e_compose(session, &text, window, cx);
                        } else {
                            shell.composers.append(session, &text);
                            // Placing the pane took the keyboard: it goes back.
                            let (focus, pane) = now;
                            if let (Some(pane), Some((shown, _))) = (pane, shell.tab_scope(window))
                            {
                                shell.focus_pane_key(shown, &pane);
                                shell.sync_panes(window, cx);
                            }
                            if let Some(focus) = focus {
                                window.focus(&focus, cx);
                            }
                        }
                    }
                    Err(error) => shell.toast_error(format!("Cannot start agent: {error:#}"), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// With one agent the button uses it and the arrow, which names it, opens the menu. Not a
    /// primary button ("Run smoke" is the view's one): a border sets it apart as the case's
    /// main action.
    pub(crate) fn e2e_fix_button(
        &self,
        id: Ulid,
        ui: &E2eUi,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let agents = self.e2e_agents(ui);
        let framed = div()
            .flex()
            .flex_none()
            .items_center()
            .rounded(px(radius::MEDIUM))
            .border_1()
            .border_color(rgb(theme.border));
        let [agent] = agents.as_slice() else {
            return framed.child(self.e2e_dropdown(
                "e2e-fix",
                "Fix with agent".into(),
                E2eMenu::Agent(id),
                theme,
                cx,
            ));
        };
        let (session, name) = (agent.id, mkrew_ui::history::label(agent));
        let tip = format!("Put the failure in the composer of {name}");
        framed
            .child(
                button("e2e-fix-one", "Fix with agent", theme, false)
                    .focus_stop(theme)
                    .tooltip(tooltip(theme, &tip, ""))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.e2e_draft(id, E2eFix::Case, session, window, cx);
                    })),
            )
            .child(self.e2e_dropdown("e2e-fix", name, E2eMenu::Agent(id), theme, cx))
    }

    /// Opens the E2E pane of a target: on an edge of a pane, else a new tab.
    pub(crate) fn open_e2e(
        &mut self,
        task: Option<Ulid>,
        at: Option<(Ulid, PaneKey, Edge)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // The project as `place_new_leaf` picks it, but a task's pane goes to the task's.
        let Some(project_id) = (at.as_ref().map(|(project, ..)| *project))
            .or_else(|| task.and_then(|id| self.board.task(id).map(|task| task.project_id)))
            .or_else(|| self.e2e_project(window))
        else {
            return;
        };
        if at.is_none() {
            let open = (self.e2es.iter())
                .find(|(_, ui)| (ui.project, ui.task) == (project_id, task))
                .map(|(id, _)| PaneKey::E2e(*id));
            if let Some(key) = open {
                return self.show_pane_in_workspace(project_id, key, window, cx);
            }
        }
        self.place_new_leaf(Leaf::e2e(task), at, Some(project_id), window, cx);
    }

    /// The workspace of the window's tab, else the shown one (as `place_new_leaf`).
    fn e2e_project(&self, window: &Window) -> Option<Ulid> {
        (self.tab_scope(window).map(|(project, _)| project)).or_else(|| self.workspace_in(window))
    }

    pub(crate) fn close_e2e_pane(
        &mut self,
        key: &PaneKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let project = (self.tabs.iter())
            .find(|(_, tabs)| tabs.tab_with(key).is_some())
            .map(|(project, _)| *project);
        if let Some(project_id) = project {
            self.remove_leaf(project_id, key.clone(), window, cx);
        }
    }

    pub(crate) fn e2e_target(&self, id: Ulid) -> Option<E2eTarget> {
        self.e2es.get(&id).map(E2eUi::target)
    }

    /// Every E2E leaf has its state and only those (like `sync_meetings`); a target without a
    /// pane is released.
    pub(crate) fn sync_e2es(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let mut shown = self.on_screen_workspaces();
        shown.extend(
            (self.detached.visible_tabs().into_iter())
                .map(|DockTab::Terminal { project, .. }| project),
        );
        for project in shown {
            self.ask_harness(project, window, cx);
        }
        let mut leaves: HashMap<Ulid, (Ulid, Option<Ulid>)> = HashMap::new();
        for (project, tabs) in &self.tabs {
            // Tabs still loading list no leaves yet: their panes keep their state.
            if self.loading_tabs.contains(project) {
                continue;
            }
            for tab in tabs.tabs() {
                let Some(layout) = tab.layout() else { continue };
                for key in tab.keys() {
                    if let (PaneKey::E2e(id), Some(Leaf::E2e { e2e, .. })) =
                        (&key, layout.leaf_of(&key))
                    {
                        leaves.insert(*id, (*project, *e2e));
                    }
                }
            }
        }
        let before: HashSet<E2eTarget> = self.e2es.values().map(E2eUi::target).collect();
        let (tabs, loading) = (&self.tabs, &self.loading_tabs);
        self.e2es.retain(|id, ui| {
            !db_view::pane_is_gone(
                leaves.contains_key(id),
                tabs.contains_key(&ui.project),
                loading.contains(&ui.project),
            )
        });
        let on_screen = self.keys_on_screen();
        for (id, (project, task)) in leaves {
            if let Some(ui) = self.e2es.get_mut(&id)
                && (ui.project, ui.task) == (project, task)
            {
                // Kept until there is a connection to ask.
                let shown = ui.stale && on_screen.contains(&PaneKey::E2e(id));
                if self.connection.is_some() && (std::mem::take(&mut ui.restart) || shown) {
                    self.load_e2e_runs(id, window, cx);
                }
                continue;
            }
            // New, or on another target: nothing of the old one stays.
            // Only the run options do: losing "Keep data" would reset data the user keeps.
            let (model, focus, keep_data, all_viewports) = match self.e2es.remove(&id) {
                Some(old) => (
                    old.model.retargeted(),
                    old.focus,
                    old.keep_data,
                    old.all_viewports,
                ),
                None => (E2ePane::default(), cx.focus_handle(), false, false),
            };
            self.e2es.insert(
                id,
                E2eUi {
                    project,
                    task,
                    model,
                    focus,
                    typing: false,
                    list_drawn: Cell::new(true),
                    diagnostics_open: false,
                    list_scroll: UniformListScrollHandle::new(),
                    case_scroll: ScrollHandle::new(),
                    restart: false,
                    stale: false,
                    keep_data,
                    all_viewports,
                    env: None,
                },
            );
            self.load_e2e_runs(id, window, cx);
        }
        // Panes that came on screen read their screenshots; nothing is asked twice.
        for (project, file) in self.e2e_shots_shown() {
            self.want_media(project, &file, window, cx);
        }
        let now: HashSet<E2eTarget> = self.e2es.values().map(E2eUi::target).collect();
        if let Some(connection) = &self.connection {
            for target in before.difference(&now) {
                let released = connection.request(Request::E2eRelease(*target));
                cx.background_executor()
                    .spawn(async move { drop(released.await) })
                    .detach();
            }
        }
    }

    /// The palette offers the commands that run tests.
    pub(crate) fn has_harness(&self, project: Ulid) -> bool {
        self.e2e_harness.get(&project) == Some(&Some(true))
    }

    /// Whether `sent` is still the connection: a lost one fails its calls, which says nothing.
    fn still_connected(&self, sent: &Rc<Connection>) -> bool {
        (self.connection.as_ref()).is_some_and(|connection| Rc::ptr_eq(connection, sent))
    }

    /// Asks once whether a workspace has a harness; a failed request is asked again at the
    /// next sync.
    fn ask_harness(&mut self, project_id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        if self.e2e_harness.contains_key(&project_id) {
            return;
        }
        // `None` while the answer is out.
        self.e2e_harness.insert(project_id, None);
        let call = connection.call::<E2eRuns>(Request::E2eRuns(E2eRunsParams {
            target: E2eTarget {
                project_id,
                worktree_task_id: None,
            },
            brief: true,
        }));
        cx.spawn_in(window, async move |this, cx| {
            let got = call.await;
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                if !shell.still_connected(&connection) {
                    return;
                }
                match got {
                    Ok(runs) => {
                        shell.e2e_harness.insert(project_id, Some(runs.harness));
                        if runs.harness {
                            cx.notify();
                        }
                    }
                    // No redraw and no sync here, so a failing daemon is not asked in a loop.
                    Err(error) => {
                        tracing::warn!("e2e.runs failed: {error:#}");
                        shell.e2e_harness.remove(&project_id);
                    }
                }
            });
        })
        .detach();
    }

    pub(crate) fn load_e2e_runs(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(ui) = self.e2es.get_mut(&id) else {
            return;
        };
        ui.stale = false;
        let target = ui.target();
        let Some(serial) = ui.model.ask() else {
            return;
        };
        let params = E2eRunsParams {
            target,
            brief: false,
        };
        let call = connection.call::<E2eRuns>(Request::E2eRuns(params));
        cx.spawn_in(window, async move |this, cx| {
            let got = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if !shell.still_connected(&connection) {
                    return;
                }
                // The pane may show another target by now.
                let Some(ui) = (shell.e2es.get_mut(&id)).filter(|ui| ui.target() == target) else {
                    return;
                };
                if let (Ok(runs), None) = (&got, target.worktree_task_id) {
                    (shell.e2e_harness).insert(target.project_id, Some(runs.harness));
                }
                let run = ui.model.runs_loaded(serial, got);
                let again = ui.model.take_again();
                if let Some(run) = run {
                    shell.load_e2e_run(id, run, window, cx);
                }
                if again {
                    shell.load_e2e_runs(id, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn load_e2e_run(
        &mut self,
        id: Ulid,
        run: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (Some(connection), Some(target)) = (self.connection.clone(), self.e2e_target(id))
        else {
            return;
        };
        let params = E2eRunParams {
            target,
            run: run.clone(),
        };
        let call = connection.call::<E2eRun>(Request::E2eRun(params));
        cx.spawn_in(window, async move |this, cx| {
            let got = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if !shell.still_connected(&connection) {
                    return;
                }
                let Some(ui) = (shell.e2es.get_mut(&id)).filter(|ui| ui.target() == target) else {
                    return;
                };
                ui.model.run_loaded(&run, got);
                shell.reread_e2e_shots(id, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The screenshots of the case each visible E2E pane shows.
    pub(crate) fn e2e_shots_shown(&self) -> Vec<media::Key> {
        if self.e2es.is_empty() {
            return Vec::new();
        }
        let shown = self.keys_on_screen();
        (self.e2es.iter())
            .filter(|(id, _)| shown.contains(&PaneKey::E2e(**id)))
            .flat_map(|(_, ui)| e2e_shot_keys(ui))
            .collect()
    }

    /// The case was picked or its run loaded: a screenshot that failed is read again.
    pub(crate) fn reread_e2e_shots(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        for key in self.e2es.get(&id).map(e2e_shot_keys).unwrap_or_default() {
            self.media.retry(&key);
        }
        self.want_e2e_shots(id, window, cx);
    }

    /// Reads them once the selection rests on its case: the cases a held ↓ passes are skipped.
    pub(crate) fn want_e2e_shots_at_rest(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(case) = (self.e2es.get(&id)).and_then(|ui| Some(ui.model.case()?.id.clone()))
        else {
            return;
        };
        let rest = cx.background_executor().timer(theme::E2E_SHOT_REST);
        cx.spawn_in(window, async move |this, cx| {
            rest.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let here = (shell.e2es.get(&id))
                    .and_then(|ui| ui.model.case())
                    .is_some_and(|shown| shown.id == case);
                if here {
                    shell.reread_e2e_shots(id, window, cx);
                }
            });
        })
        .detach();
    }

    /// Reads the screenshots of the case a pane on screen shows. `window` is the one that
    /// asked, not always the pane's: it only spawns the reads.
    // ponytail: all shots of one case and viewport at once (one per expected line); read them by
    // scroll position if cases with dozens of lines appear.
    pub(crate) fn want_e2e_shots(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.keys_on_screen().contains(&PaneKey::E2e(id)) {
            return;
        }
        let keys = self.e2es.get(&id).map(e2e_shot_keys).unwrap_or_default();
        for (project, file) in keys {
            self.want_media(project, &file, window, cx);
        }
    }

    /// `e2e.changed`, or `git.changed` in a target's folder.
    pub(crate) fn e2e_event(
        &mut self,
        event: &Event,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match event {
            Event::E2eChanged(target) => {
                let panes: Vec<Ulid> = (self.e2es.iter())
                    .filter(|(_, ui)| ui.target() == *target)
                    .map(|(id, _)| *id)
                    .collect();
                for id in panes {
                    self.load_e2e_runs(id, window, cx);
                }
            }
            Event::GitChanged(changed) => {
                // A harness may have been added.
                if self.e2e_harness.get(&changed.project_id) == Some(&Some(false)) {
                    self.e2e_harness.remove(&changed.project_id);
                    self.ask_harness(changed.project_id, window, cx);
                }
                // The branch or the commit may be another one. A hidden pane asks when it
                // is shown.
                let on_screen = self.keys_on_screen();
                let mut load = Vec::new();
                for (id, ui) in &mut self.e2es {
                    if (ui.project, ui.task) != (changed.project_id, changed.worktree_task_id) {
                        continue;
                    }
                    if changed.files {
                        ui.model.edited_at = Some(status::now_ms());
                        cx.notify();
                    }
                    if on_screen.contains(&PaneKey::E2e(*id)) {
                        load.push(*id);
                    } else {
                        ui.stale = true;
                    }
                }
                for id in load {
                    self.load_e2e_runs(id, window, cx);
                }
            }
            _ => {}
        }
    }

    /// A new daemon connection: results stay, answers of the old one are dropped (`ask`).
    pub(crate) fn restart_e2es(&mut self) {
        self.e2e_harness.clear();
        for ui in self.e2es.values_mut() {
            ui.model.drop_answers();
            ui.env = None;
            ui.restart = true;
        }
    }

    /// Asks what a run would use. It runs the workspace's config, so only a click gets here.
    pub(crate) fn load_e2e_env(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let Some(ui) = self.e2es.get_mut(&id) else {
            return;
        };
        if matches!(ui.env, Some(E2eEnv::Loading)) {
            return;
        }
        let target = ui.target();
        ui.env = Some(E2eEnv::Loading);
        cx.notify();
        let call = connection.call::<E2eEnvironment>(Request::E2eEnv(target));
        cx.spawn_in(window, async move |this, cx| {
            let got = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                // Closed or on another target by now: nothing waits for this answer.
                let waiting = (shell.e2es.get_mut(&id))
                    .filter(|ui| ui.target() == target && matches!(ui.env, Some(E2eEnv::Loading)));
                if let Some(ui) = waiting {
                    ui.env = Some(E2eEnv::Got(got));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Starts a run of `scope`; `pane` is the one that asked, which then selects its result.
    pub(crate) fn start_e2e(
        &mut self,
        pane: Option<Ulid>,
        target: E2eTarget,
        scope: Vec<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        if scope.is_empty() {
            return;
        }
        let ui = pane.and_then(|id| self.e2es.get(&id));
        let call = connection.call::<E2eStarted>(Request::E2eStart(E2eStartParams {
            target,
            scope,
            keep_data: ui.is_some_and(|ui| ui.keep_data),
            all_viewports: ui.is_some_and(|ui| ui.all_viewports),
            cols: mkrew_protocol::DEFAULT_COLS,
            rows: mkrew_protocol::DEFAULT_ROWS,
        }));
        let picks = ui.map(|ui| ui.model.picks());
        cx.spawn_in(window, async move |this, cx| {
            let started = call.await;
            let _ = Shell::answer(&this, cx, |shell, _, cx| match started {
                Ok(started) => {
                    // The pane may show another target by now.
                    let ui = (pane.and_then(|id| shell.e2es.get_mut(&id)))
                        .filter(|ui| ui.target() == target);
                    if let (Some(ui), Some(picks)) = (ui, picks) {
                        ui.model.started(picks, started.session_id);
                    }
                }
                Err(error) => shell.toast_error(format!("Cannot run E2E: {error:#}"), cx),
            });
        })
        .detach();
    }

    pub(crate) fn stop_e2e(&mut self, target: E2eTarget, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let call = connection.call::<()>(Request::E2eStop(target));
        cx.spawn(async move |this, cx| {
            if let Err(error) = call.await {
                let _ = this.update(cx, |shell: &mut Shell, cx| {
                    shell.toast_error(format!("Cannot stop the run: {error:#}"), cx);
                });
            }
        })
        .detach();
    }

    /// The pane the commands act on: the focused one, else the workspace's oldest.
    fn e2e_pane_here(&self, window: &Window) -> Option<Ulid> {
        if let Some(PaneKey::E2e(id)) = self.focused_key(window) {
            return Some(id);
        }
        let project = self.e2e_project(window)?;
        (self.e2es.iter())
            .filter(|(_, ui)| ui.project == project)
            .map(|(id, _)| *id)
            .min()
    }

    pub(crate) fn e2e_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let pane = self.e2e_pane_here(window);
        let target = pane.and_then(|id| self.e2e_target(id));
        match (command, pane, target) {
            (Command::E2eOpen, Some(id), Some(target)) => {
                self.show_pane_in_workspace(target.project_id, PaneKey::E2e(id), window, cx);
            }
            (Command::E2eOpen, ..) => self.open_e2e(None, None, window, cx),
            (Command::E2eSmoke, _, Some(target)) => {
                self.start_e2e(pane, target, vec!["smoke".into()], window, cx);
            }
            (Command::E2eSmoke, ..) => {
                let Some(project_id) = self.e2e_project(window) else {
                    return;
                };
                self.open_e2e(None, None, window, cx);
                let target = E2eTarget {
                    project_id,
                    worktree_task_id: None,
                };
                // The new pane has no picked run: it follows the newest by itself.
                self.start_e2e(None, target, vec!["smoke".into()], window, cx);
            }
            (Command::E2eRerunFailed, Some(id), Some(target)) => {
                let Some(ui) = self.e2es.get(&id) else {
                    return;
                };
                let scope = match ui.model.rerun_or_why() {
                    Ok(scope) => scope,
                    Err(why) => return self.toast_info(why, cx),
                };
                self.start_e2e(Some(id), target, scope, window, cx);
            }
            (Command::E2eRerunFailed, ..) => self.open_e2e(None, None, window, cx),
            (Command::E2eStop, _, Some(target)) => self.stop_e2e(target, cx),
            _ => {}
        }
    }

    pub(crate) fn open_e2e_menu(
        &mut self,
        menu: E2eMenu,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.begin_menu(window, cx);
        self.e2e_menu = Some(menu);
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    pub(crate) fn e2e_menu_rows(&self, menu: E2eMenu) -> Rows {
        let (E2eMenu::Runs(id)
        | E2eMenu::Scope(id)
        | E2eMenu::Target(id)
        | E2eMenu::Agent(id)
        | E2eMenu::Setup(id)) = menu;
        let Some(ui) = self.e2es.get(&id) else {
            return vec![MenuRow::Note("This pane is gone.".into())];
        };
        let target = ui.target();
        match menu {
            E2eMenu::Runs(_) => {
                let mut rows: Rows = (ui.model.rows().into_iter())
                    .map(|row| {
                        let run = row.run.clone();
                        let mut label = e2e_run_label(row);
                        if ui.model.all_branches
                            && let Some(branch) = &row.branch
                        {
                            label = format!("{label} · {branch}");
                        }
                        MenuItem::new(
                            label,
                            act(move |shell, window, cx| {
                                let Some(ui) = shell.e2es.get_mut(&id) else {
                                    return;
                                };
                                ui.model.pick_run(&run);
                                // The shown run keeps a good report.
                                if ui.model.report().is_none() {
                                    shell.load_e2e_run(id, run.clone(), window, cx);
                                }
                                cx.notify();
                            }),
                        )
                        .checked(ui.model.run.as_ref() == Some(&row.run))
                        .row()
                    })
                    .collect();
                if !rows.is_empty() {
                    rows.push(MenuRow::Separator);
                }
                rows.push(
                    MenuItem::new(
                        "All branches",
                        act(move |shell, window, cx| {
                            let next = shell
                                .e2es
                                .get_mut(&id)
                                .and_then(|ui| ui.model.set_all_branches(!ui.model.all_branches));
                            if let Some(run) = next {
                                shell.load_e2e_run(id, run, window, cx);
                            }
                            cx.notify();
                        }),
                    )
                    .checked(ui.model.all_branches)
                    .row(),
                );
                rows
            }
            E2eMenu::Scope(_) => {
                // A fix needs no run: it stays usable while the run rows cannot.
                let why = ui.model.cannot_run();
                let run = |label: &str, scope: Vec<String>| {
                    MenuItem::new(
                        label.to_owned(),
                        act(move |shell, window, cx| {
                            shell.start_e2e(Some(id), target, scope.clone(), window, cx);
                        }),
                    )
                    .enabled(why.is_none())
                    .row()
                };
                let mut rows: Rows = Vec::new();
                if ui.model.failed() >= 2 {
                    rows = self.e2e_fix_rows(id, ui, &[("FIX ALL FAILED", E2eFix::All)]);
                    rows.push(MenuRow::Separator);
                }
                if let Some(why) = why {
                    rows.push(MenuRow::Note(why.into()));
                }
                rows.push(run("Run all", vec!["all".into()]));
                rows.push(MenuRow::Separator);
                rows.push(MenuRow::Heading("FOR THE NEXT RUNS".into()));
                rows.push(
                    MenuItem::new(
                        "Keep data",
                        act(move |shell, _, cx| {
                            if let Some(ui) = shell.e2es.get_mut(&id) {
                                ui.keep_data = !ui.keep_data;
                                cx.notify();
                            }
                        }),
                    )
                    .checked(ui.keep_data)
                    .row(),
                );
                rows.push(
                    MenuItem::new(
                        "All viewports",
                        act(move |shell, _, cx| {
                            if let Some(ui) = shell.e2es.get_mut(&id) {
                                ui.all_viewports = !ui.all_viewports;
                                cx.notify();
                            }
                        }),
                    )
                    .checked(ui.all_viewports)
                    .row(),
                );
                rows.push(MenuRow::Separator);
                rows.push(
                    MenuItem::new(
                        "Show environment",
                        act(move |shell, window, cx| shell.load_e2e_env(id, window, cx)),
                    )
                    .row(),
                );
                let features = ui
                    .model
                    .runs
                    .as_ref()
                    .map_or(&[][..], |runs| &runs.features);
                if !features.is_empty() {
                    rows.push(MenuRow::Separator);
                    rows.push(MenuRow::Heading("RUN A FEATURE".into()));
                    rows.extend(features.iter().map(|name| run(name, vec![name.clone()])));
                }
                rows
            }
            E2eMenu::Target(_) => {
                let pick = |label: String, task: Option<Ulid>| {
                    MenuItem::new(
                        label,
                        act(move |shell, window, cx| shell.set_e2e_task(id, task, window, cx)),
                    )
                    .checked(ui.task == task)
                    .row()
                };
                let mut rows: Rows = vec![pick("Project".into(), None)];
                rows.extend(
                    (self.board.tasks().iter())
                        .filter(|task| {
                            task.project_id == ui.project && task.worktree_path.is_some()
                        })
                        .map(|task| pick(task.title.clone(), Some(task.id))),
                );
                rows
            }
            E2eMenu::Agent(_) => self.e2e_fix_rows(
                id,
                ui,
                &[("THIS CASE", E2eFix::Case), ("FIX ALL FAILED", E2eFix::All)],
            ),
            E2eMenu::Setup(_) => self.e2e_fix_rows(id, ui, &[("SET UP WITH", E2eFix::Setup)]),
        }
    }

    /// Points the pane at another folder: its leaf changes, `sync_e2es` starts it over.
    fn set_e2e_task(
        &mut self,
        id: Ulid,
        task: Option<Ulid>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project_id) = self.e2es.get(&id).map(|ui| ui.project) else {
            return;
        };
        let write = (self.tabs.get_mut(&project_id)).and_then(|tabs| {
            tabs.update_leaf(&PaneKey::E2e(id), |leaf| {
                if let Leaf::E2e { e2e, .. } = leaf {
                    *e2e = task;
                }
            })
        });
        if let Some(write) = write {
            self.save_layout(project_id, write, window, cx);
            self.sync_panes(window, cx);
        }
    }
}

/// The user went elsewhere since the click, or into the pane's filter.
fn keyboard_moved<T: PartialEq>(at_click: &T, now: &T, typing: bool) -> bool {
    typing || at_click != now
}

fn e2e_shot_keys(ui: &E2eUi) -> Vec<media::Key> {
    let Some(run) = ui.model.run.as_deref() else {
        return Vec::new();
    };
    (ui.model.shots().iter())
        .map(|shot| (ui.project, shot_key(run, &shot.path, ui.task)))
        .collect()
}

/// `12-26 14:02 smoke`, in the kit's local time (the run folder's stamp).
pub(crate) fn e2e_run_label(row: &E2eRunRow) -> String {
    let part = |range| row.run.get(range);
    let stamp = match (part(5..10), part(11..13), part(13..15)) {
        (Some(day), Some(hour), Some(minute)) => format!("{day} {hour}:{minute}"),
        _ => row.run.clone(),
    };
    let scope = mkrew_core::e2e::scope_label(&row.scope);
    let label = if scope.is_empty() {
        stamp
    } else {
        format!("{stamp} {scope}")
    };
    // A report that cannot be shown must not look like a normal run.
    match row.problem {
        Some(_) => format!("{label} (broken)"),
        None => label,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_filter_keeps_the_keyboard_from_a_new_agent() {
        assert!(!keyboard_moved(&1, &1, false));
        assert!(keyboard_moved(&1, &1, true), "same focus, in the filter");
        assert!(keyboard_moved(&1, &2, false));
    }

    #[test]
    fn a_run_label_is_its_day_time_and_scope() {
        let label = |run: &str, scope: &[&str]| {
            e2e_run_label(&E2eRunRow {
                run: run.into(),
                scope: scope.iter().map(|name| (*name).to_owned()).collect(),
                ..E2eRunRow::default()
            })
        };
        let run = "2026-12-26-140203-smoke";
        assert_eq!(label(run, &["smoke"]), "12-26 14:02 smoke");
        assert_eq!(
            label(run, &["a", "b", "c", "d", "e"]),
            "12-26 14:02 a b c +2"
        );
        assert_eq!(label(run, &[]), "12-26 14:02");
        // A folder without the stamp keeps its name.
        assert_eq!(label("adhoc", &["smoke"]), "adhoc smoke");
        let broken = E2eRunRow {
            run: run.into(),
            problem: Some("Cannot read this report".into()),
            ..E2eRunRow::default()
        };
        assert_eq!(e2e_run_label(&broken), "12-26 14:02 (broken)");
    }
}
