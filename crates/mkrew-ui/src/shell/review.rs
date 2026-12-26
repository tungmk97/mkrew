//! The Agent Review pane's requests and actions (spec 2026-12-26). The state and the texts are
//! `mkrew_ui::review_view`, the drawing is `review_pane.rs`.

use mkrew_protocol::agent_review::{
    Action, ApplyParams, GetParams, Overview, Preview, PreviewParams, ScanParams, SetStateParams,
    State,
};
use mkrew_protocol::{AgentProfileInfo, SessionSpawnResult};
use mkrew_ui::dialog_focus::{self, Nav};
use mkrew_ui::review_view::{Page, Review, Turn};
use mkrew_ui::thread_view::{self, Seek};
use serde::de::{DeserializeOwned, IgnoredAny};

use crate::*;

/// One state for every Agent Review pane: they all show the same findings.
pub(crate) struct ReviewUi {
    pub(crate) state: Review,
    pub(crate) focus: FocusHandle,
    /// The verify commands of the Projects page.
    pub(crate) verify_focus: FocusHandle,
    pub(crate) list_scroll: ScrollHandle,
    pub(crate) page_scroll: ScrollHandle,
    /// A Review leaf is open and its data was asked for on this connection.
    fresh: bool,
    /// Counts the connections: an answer of an older one says nothing.
    epoch: u64,
    pub(crate) wanted: Rc<Cell<Option<Wanted>>>,
}

/// The turn a Chat pane scrolls to once it is there and has read its transcript.
#[derive(Clone, Copy)]
pub(crate) struct Wanted {
    session: Ulid,
    /// When the turn ran (epoch ms).
    at: i64,
    since: Instant,
}

impl ReviewUi {
    pub(crate) fn new(cx: &mut Context<'_, Shell>) -> Self {
        Self {
            state: Review::default(),
            focus: cx.focus_handle(),
            verify_focus: cx.focus_handle().tab_stop(true),
            list_scroll: ScrollHandle::new(),
            page_scroll: ScrollHandle::new(),
            fresh: false,
            epoch: 0,
            wanted: Rc::default(),
        }
    }

    /// The connection is gone: the pane reads again on the next one.
    pub(crate) fn reset(&mut self) {
        self.epoch += 1;
        self.fresh = false;
        self.state.reconnect();
    }
}

impl Shell {
    // ---- the pane ----

    /// The Agent Review pane of the shown workspace: opened, or focused where it is.
    pub(crate) fn open_review(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let project = (self.tab_scope(window).map(|(project, _)| project))
            .or_else(|| self.workspace_in(window));
        if let Some(project) = project {
            self.open_review_in(project, documents::Place::NewTab, window, cx);
        }
    }

    pub(crate) fn open_review_in(
        &mut self,
        project_id: Ulid,
        place: documents::Place,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.acts_here(project_id, window) {
            return self.in_workspace(project_id, window, cx, move |shell, window, cx| {
                shell.open_review_in(project_id, place, window, cx);
            });
        }
        if self.view(self.space_host(window)) != View::Terminals {
            self.show_view(View::Terminals, window, cx);
        }
        self.place_leaf(project_id, Leaf::review(), place, window, cx);
    }

    /// Reads the findings once a Review leaf is there. Called by `sync_panes`.
    pub(crate) fn sync_review(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.sync_wanted_turn(window, cx);
        let open = (self.tabs.values()).any(|tabs| tabs.tab_with(&PaneKey::Review).is_some());
        if !open {
            self.review.fresh = false;
        } else if !self.review.fresh && self.connection.is_some() {
            self.review.fresh = true;
            self.read_review(window, cx);
        }
    }

    pub(crate) fn review_focused(&self, window: &Window) -> bool {
        self.focused_key(window) == Some(PaneKey::Review)
    }

    /// The verify commands have the keyboard: shortcuts are typed there.
    pub(crate) fn review_typing(&self, window: &Window) -> bool {
        self.review.verify_focus.is_focused(window)
            && self.review.state.draft.is_some()
            && self.review_focused(window)
    }

    pub(crate) fn review_event(
        &mut self,
        event: &mkrew_protocol::agent_review::ChangedEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.review.state.changed(event) && self.review.fresh {
            self.read_review(window, cx);
        }
    }

    /// A palette command or a user's key for the focused pane.
    pub(crate) fn run_review(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let can = self.review.state.can();
        match command {
            Command::ReviewScan => self.review_scan(window, cx),
            Command::ReviewAssess if can.assess => self.review_assess(window, cx),
            Command::ReviewApply => self.review_apply(window, cx),
            Command::ReviewCopy => self.review_copy(window, cx),
            Command::ReviewApplied if can.applied => {
                self.review_set_state(Action::Applied, window, cx);
            }
            Command::ReviewDismiss => self.review_dismiss(window, cx),
            Command::ReviewDeleteAnswer if can.delete => {
                self.review_set_state(Action::DeleteAnswer, window, cx);
            }
            Command::ReviewProjects => self.review_projects(window, cx),
            Command::ReviewClear => self.review_clear(window, cx),
            _ => {}
        }
    }

    // ---- requests ----

    /// Sends `request`; `then` gets the answer unless the connection changed meanwhile.
    fn review_request<T: DeserializeOwned + Send + 'static>(
        &mut self,
        request: Request,
        then: impl FnOnce(&mut Shell, Result<T, String>, &mut Window, &mut Context<'_, Shell>) + 'static,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let epoch = self.review.epoch;
        let answer = connection.call::<T>(request);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if shell.review.epoch == epoch {
                    then(shell, answer, window, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A request whose answer comes as an event; only its error is told.
    fn review_send(
        &mut self,
        request: Request,
        failed: &'static str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.review_request(
            request,
            move |shell, answer: Result<IgnoredAny, String>, _, cx| {
                if let Err(error) = answer {
                    shell.toast_error(format!("{failed}: {error}"), cx);
                }
            },
            window,
            cx,
        );
    }

    pub(crate) fn read_review(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        // `review_request` toasts without a connection; the sync after the next one reads.
        if self.connection.is_none() || !self.review.state.start_read() {
            return;
        }
        self.review_request(
            Request::AgentReviewGet(GetParams::default()),
            |shell, answer: Result<Overview, String>, window, cx| {
                if shell.review.state.loaded(answer) {
                    shell.read_review(window, cx);
                }
            },
            window,
            cx,
        );
    }

    fn review_preview(
        &mut self,
        question: Option<(u64, PreviewParams)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((serial, params)) = question else {
            return;
        };
        self.review_request(
            Request::AgentReviewPreview(params),
            move |shell, answer: Result<Preview, String>, _, _| {
                shell.review.state.previewed(serial, answer);
            },
            window,
            cx,
        );
        cx.notify();
    }

    // ---- actions ----

    /// Scan, or cancel the running scan.
    pub(crate) fn review_scan(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let request = if self.review.state.can().cancel {
            Request::AgentReviewCancel
        } else {
            let days = self.review.state.days();
            Request::AgentReviewScan(ScanParams { days })
        };
        self.review_send(request, "Cannot scan", window, cx);
    }

    /// The agents that can assess, in profile order.
    pub(crate) fn review_agents(&self) -> Vec<&AgentProfileInfo> {
        (self.agent_profiles.iter())
            .filter(|p| p.kind == SessionKind::Agent && p.installed && p.ask)
            .collect()
    }

    /// The picked agent, else the workspace's default one, else the first.
    pub(crate) fn review_agent(&self, window: &Window) -> Option<String> {
        let agents = self.review_agents();
        let workspace = self.workspace_in(window);
        let default = (self.sidebar.projects().iter())
            .find(|project| Some(project.id) == workspace)
            .and_then(|project| project.default_agent.as_ref());
        [self.review.state.agent.as_ref(), default]
            .into_iter()
            .flatten()
            .find(|id| agents.iter().any(|agent| agent.id == **id))
            .cloned()
            .or_else(|| agents.first().map(|agent| agent.id.clone()))
    }

    /// Opens the Assess page: nothing is sent to an agent yet.
    pub(crate) fn review_assess(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let question = self.review.state.open_assess();
        self.review.page_scroll = ScrollHandle::new();
        self.review_preview(question, window, cx);
    }

    pub(crate) fn review_toggle_excerpt(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let question = self.review.state.toggle_excerpt(id);
        self.review_preview(question, window, cx);
    }

    /// Asks for the prompt again after an error.
    pub(crate) fn review_ask_again(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let question = self.review.state.ask();
        self.review_preview(question, window, cx);
    }

    /// Sends the prompt on screen to the agent.
    pub(crate) fn review_send_prompt(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let params =
            (self.review_agent(window)).and_then(|agent| self.review.state.assess_params(&agent));
        let Some(params) = params else {
            return;
        };
        let key = (params.group, params.scope.clone());
        self.review_request(
            Request::AgentReviewAssess(params),
            move |shell, answer: Result<IgnoredAny, String>, window, cx| match answer {
                Ok(_) => {
                    let assess = shell.review.state.assess.as_ref();
                    if assess.is_some_and(|assess| assess.key == key) {
                        shell.review_back(window, cx);
                    }
                }
                Err(error) => shell.toast_error(format!("Cannot ask the agent: {error}"), cx),
            },
            window,
            cx,
        );
    }

    /// Id and name of the agent that makes a change in `project`: its default one, else the
    /// one that assesses.
    pub(crate) fn review_applier(&self, project: Ulid, window: &Window) -> Option<(String, &str)> {
        let default = (self.sidebar.projects().iter())
            .find(|listed| listed.id == project)
            .and_then(|listed| listed.default_agent.clone());
        let id = default.or_else(|| self.review_agent(window))?;
        let name = (self.agent_profiles.iter())
            .find(|profile| profile.id == id)
            .map(|profile| profile.name.as_str())?;
        Some((id, name))
    }

    /// Opens a session that makes the suggested change.
    pub(crate) fn review_apply(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.review.state.can().apply {
            return;
        }
        let (Some(project_id), Some(item)) = (self.review.state.target(), self.review.state.item())
        else {
            return;
        };
        let (group, scope) = (item.group, item.scope.clone());
        let Some((agent_profile, _)) = self.review_applier(project_id, window) else {
            return self.toast_error("No installed agent can make the change", cx);
        };
        self.review_request(
            Request::AgentReviewApply(ApplyParams {
                group,
                scope,
                project_id,
                agent_profile: Some(agent_profile),
            }),
            move |shell, answer: Result<SessionSpawnResult, String>, window, cx| match answer {
                Ok(spawned) => {
                    shell.open_session_of(project_id, spawned.session_id, window, cx);
                }
                Err(error) => shell.toast_error(format!("Cannot start the session: {error}"), cx),
            },
            window,
            cx,
        );
    }

    /// Copies the suggestion. A checklist is the change itself, so copying it sets the date.
    pub(crate) fn review_copy(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.review.state.can().copy {
            return;
        }
        let Some((text, applies)) = self.review.state.copied() else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.toast_info("Copied", cx);
        if applies {
            self.review_set_state(Action::Applied, window, cx);
        }
    }

    pub(crate) fn review_set_state(
        &mut self,
        action: Action,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(item) = self.review.state.item() else {
            return;
        };
        let request = Request::AgentReviewSetState(SetStateParams {
            group: item.group,
            scope: item.scope.clone(),
            action,
        });
        self.review_send(request, "Cannot change the finding", window, cx);
    }

    /// Dismiss, or reopen what is applied or dismissed.
    pub(crate) fn review_dismiss(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let state = self.review.state.item().map(|item| item.state);
        let action = match state {
            Some(State::Applied | State::Dismissed) => Action::Reopen,
            _ => Action::Dismiss,
        };
        self.review_set_state(action, window, cx);
    }

    pub(crate) fn review_projects(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.review.state.page == Page::Projects {
            return self.review_back(window, cx);
        }
        self.review.state.open_projects();
        self.review.page_scroll = ScrollHandle::new();
        cx.notify();
    }

    pub(crate) fn review_save_project(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(params) = self.review.state.project_params() {
            let rescan = self.review.state.needs_scan(&params);
            self.review_request(
                Request::AgentReviewSetProject(params),
                move |shell, answer: Result<IgnoredAny, String>, window, cx| match answer {
                    Ok(_) if rescan && !shell.review.state.can().cancel => {
                        shell.review_scan(window, cx);
                    }
                    Ok(_) => {}
                    Err(error) => {
                        shell.toast_error(format!("Cannot save the settings: {error}"), cx);
                    }
                },
                window,
                cx,
            );
        }
    }

    /// Deletes everything the feature stored, after a question.
    pub(crate) fn review_clear(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let answer = window.prompt(
            PromptLevel::Critical,
            "Delete all Agent Review data?",
            Some(
                "Findings, suggestions, dates and project settings go. The agents' own session \
                 files stay.",
            ),
            &task_dialog::DELETE_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if !task_dialog::confirms_delete(answer.await.ok()) {
                return;
            }
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let request = Request::AgentReviewClear;
                shell.review_send(request, "Cannot delete the data", window, cx);
            });
        })
        .detach();
    }

    /// Opens the session of a turn, in its Chat view at that turn where it has one. A session
    /// Mkrew does not know is named on the clipboard.
    pub(crate) fn review_open_turn(
        &mut self,
        known: Option<Ulid>,
        turn: Turn,
        reference: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let info = known
            .and_then(|id| self.sidebar.sessions().iter().find(|s| s.id == id))
            .cloned();
        let Some(info) = info else {
            cx.write_to_clipboard(ClipboardItem::new_string(reference));
            return self.toast_info("Copied: this session is not in Mkrew", cx);
        };
        let place = mkrew_ui::review_view::turn_label(turn.n);
        if !self.chat_available(&info) {
            self.toast_info(format!("{place}: no Chat view to scroll to it"), cx);
        } else if let Some(at) = turn.at {
            // The pane can come later: another workspace loads its tabs first.
            self.review.wanted.set(Some(Wanted {
                session: info.id,
                at,
                since: Instant::now(),
            }));
        } else {
            self.toast_info(format!("{place}: its time is not known"), cx);
        }
        self.open_session(info.id, window, cx);
        self.sync_wanted_turn(window, cx);
        cx.notify();
    }

    /// The session of the wanted turn, and what its Chat pane does about it now.
    pub(crate) fn wanted_turn(&self) -> Option<(Ulid, Seek)> {
        let wanted = self.review.wanted.get()?;
        let read = self.reads.get(&wanted.session);
        let page = read.and_then(|read| read.page.as_deref());
        let whole = read.is_some_and(|read| read.reach.whole());
        let seek = thread_view::seek(page, whole, wanted.at, wanted.since.elapsed());
        Some((wanted.session, seek))
    }

    /// Shows the pane of the wanted turn as Chat, once the tab in `window` has it.
    fn sync_wanted_turn(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(session) = self.review.wanted.get().map(|wanted| wanted.session) else {
            return;
        };
        let here = self.tab_scope(window);
        if here.is_none() || here != self.tab_of_session(session) {
            return;
        }
        let terminal = (self.sidebar.sessions().iter())
            .find(|listed| listed.id == session)
            .is_some_and(|info| self.chat_available(info) && !self.chat_on(info));
        if terminal {
            cx.defer_in(window, move |shell, window, cx| {
                shell.set_chat(session, true, window, cx);
            });
        }
    }

    /// Says so when the wanted turn cannot be shown (status tick).
    pub(crate) fn give_up_wanted_turn(&mut self, cx: &mut Context<'_, Self>) {
        let text = match self.wanted_turn() {
            Some((_, Seek::Older)) => "That turn is older than the Chat view shows",
            Some((_, Seek::GiveUp)) => "Cannot read the transcript of that session",
            _ => return,
        };
        self.review.wanted.set(None);
        self.toast_info(text, cx);
    }

    /// Back from a page to the finding, from the finding to the list of a narrow pane.
    pub(crate) fn review_back(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.review.state.back();
        self.review.page_scroll = ScrollHandle::new();
        if self.review_focused(window) {
            window.focus(&self.review.focus, cx);
        }
        cx.notify();
    }

    // ---- keys ----

    pub(crate) fn review_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.review_focused(window) {
            return;
        }
        let keystroke = &event.keystroke;
        let typing = self.review.verify_focus.is_focused(window);
        let on_control = !typing && !self.review.focus.is_focused(window);
        match dialog_focus::nav(keystroke, on_control, true) {
            Nav::Move(forward) => {
                if forward {
                    window.focus_next(cx);
                } else {
                    window.focus_prev(cx);
                }
                if !self.review.focus.contains_focused(window, cx) {
                    window.focus(&self.review.focus, cx);
                }
                cx.stop_propagation();
                return cx.notify();
            }
            Nav::Absorb => return cx.stop_propagation(),
            Nav::Pass => {}
        }
        if typing {
            return self.review_verify_key(keystroke, window, cx);
        }
        if keystroke.modifiers.modified() {
            return;
        }
        let state = &mut self.review.state;
        match keystroke.key.as_str() {
            key @ ("up" | "down") if state.page == Page::Finding => {
                state.step(key == "down");
                self.review_show_selected();
                window.focus(&self.review.focus, cx);
            }
            "enter" if state.item().is_some() => state.detail = true,
            "escape" if state.page != Page::Finding || state.detail => {
                self.review_back(window, cx);
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Keeps the selected row in view.
    fn review_show_selected(&self) {
        let state = &self.review.state;
        let selected = |row: &mkrew_ui::review_view::Row| matches!(row, mkrew_ui::review_view::Row::Item(key) if state.is_selected(key));
        if let Some(at) = state.rows().iter().position(selected) {
            self.review.list_scroll.scroll_to_item(at);
        }
    }

    fn review_verify_key(
        &mut self,
        keystroke: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(key) = task_dialog::dialog_key(keystroke) else {
            return;
        };
        cx.stop_propagation();
        let paste = (key == DialogKey::Paste)
            .then(|| cx.read_from_clipboard().and_then(|item| item.text()))
            .flatten();
        let Some(draft) = self.review.state.draft.as_mut() else {
            return;
        };
        if let Some(text) = paste {
            draft.verify.insert(&text);
        }
        mkrew_ui::field::copy_selection(&key, draft.verify.input(), cx);
        match key {
            DialogKey::Cancel => return self.review_back(window, cx),
            DialogKey::Save => return self.review_save_project(window, cx),
            DialogKey::Enter | DialogKey::Insert(_) => {
                draft.verify.key(key);
            }
            DialogKey::Paste | DialogKey::Copy | DialogKey::SwitchField => {}
            key => {
                draft.verify.edit(&key);
            }
        }
        cx.notify();
    }
}
