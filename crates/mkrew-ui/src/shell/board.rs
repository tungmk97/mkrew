//! Board view actions: card drops, approve, run / run with / fan-out, follow-up.

use crate::*;

/// What a card's buttons and its menu do; both call [`Shell::card_do`], so a click and a key
/// never diverge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CardDo {
    Approve,
    Undo,
    Changes,
    Merge,
    RemoveWorktree,
    Compare,
    RunWith,
    FanOut,
}

impl Shell {
    /// A card's action (button or menu row): the card becomes the selected one first, so
    /// Ctrl+Enter and the palette act on it.
    pub(crate) fn card_do(
        &mut self,
        task_id: Ulid,
        what: CardDo,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.selected_card = Some(task_id);
        match what {
            CardDo::Approve => self.approve_task(task_id, window, cx),
            CardDo::Undo => self.open_undo_dialog(task_id, window, cx),
            CardDo::Changes => self.view_task_changes(task_id, window, cx),
            CardDo::Merge => {
                self.open_worktree_dialog(worktree_dialog::Kind::Merge, task_id, window, cx);
            }
            CardDo::RemoveWorktree => {
                self.open_worktree_dialog(worktree_dialog::Kind::Remove, task_id, window, cx);
            }
            CardDo::Compare => self.open_compare(task_id, window, cx),
            CardDo::RunWith => self.open_run_with(task_id, window, cx),
            CardDo::FanOut => self.open_fan_out(task_id, window, cx),
        }
    }

    /// What the Board shows next to `project_id` (the active workspace): its tasks, or every
    /// listed workspace's while "All workspaces" is on (SPEC §10).
    pub(crate) fn board_scope(&self, project_id: Ulid) -> board::Scope<'_> {
        let projects = self.sidebar.projects();
        if self.board_all {
            board::Scope::all(projects)
        } else {
            board::Scope::workspace(projects, project_id)
        }
    }

    /// The All workspaces board is on screen in `host` (not its Jira side).
    pub(crate) fn all_board_shown(&self, host: HostId) -> bool {
        self.board_all && self.view(host) == View::Board && !self.jira_side_shown(host)
    }

    /// Whether `task_id`'s card is on the Board of the workspace `host` shows (the selection
    /// may be another workspace's).
    pub(crate) fn on_board(&self, host: HostId, task_id: Ulid) -> bool {
        self.workspace_of(host)
            .zip(self.board.task(task_id))
            .is_some_and(|(id, task)| self.board_scope(id).contains(task.project_id))
    }

    /// The Board's `This workspace | All workspaces` switch: saves `[ui] board_all_workspaces`
    /// (a settings file that does not parse keeps the choice for this run, toast §20.0).
    pub(crate) fn set_board_all(&mut self, all: bool, cx: &mut Context<'_, Self>) {
        if self.board_all == all {
            return;
        }
        self.board_all = all;
        if let Err(error) = mkrew_core::settings::write_ui_value(
            &self.settings_file,
            "board_all_workspaces",
            &all.to_string(),
        ) {
            self.settings_write_failed("the Board's workspaces", error, cx);
        }
        cx.notify();
    }

    /// The card as the board draws it (its flags decide which actions show).
    fn card_of(&self, task_id: Ulid) -> Option<Card> {
        let project_id = self.board.task(task_id)?.project_id;
        let scope = board::Scope::workspace(self.sidebar.projects(), project_id);
        self.board
            .columns(scope, self.sidebar.sessions())
            .into_iter()
            .flat_map(|column| column.cards)
            .find(|card| card.task_id == task_id)
    }

    /// Approve, Undo…, Changes, Merge back…, Remove worktree…, Compare…, Run with…, Run with
    /// several agents…: each shown when its hover button would be.
    pub(crate) fn card_menu_rows(&self, menu: &CardMenu) -> Rows {
        let task_id = menu.task_id;
        let Some(card) = self.card_of(task_id) else {
            return vec![MenuRow::Note("This card is gone.".into())];
        };
        let idle = !self.starting.contains(&task_id);
        let row = |label: &'static str, what: CardDo| {
            MenuItem::new(
                label,
                act(move |shell, window, cx| shell.card_do(task_id, what, window, cx)),
            )
            .row()
        };
        let mut rows: Rows = Vec::new();
        if card.action() == Some(board::CardAction::Approve) {
            rows.push(row("Approve", CardDo::Approve));
        }
        if card.can_undo() {
            rows.push(row("Undo…", CardDo::Undo));
        }
        if card.can_view_changes() {
            rows.push(row("Changes", CardDo::Changes));
        }
        if card.manages_worktree() {
            rows.push(row("Merge back…", CardDo::Merge));
            rows.push(row("Remove worktree…", CardDo::RemoveWorktree));
        }
        if card.can_compare() {
            rows.push(row("Compare…", CardDo::Compare));
        }
        if card.can_run_with() && idle {
            rows.push(row("Run with…", CardDo::RunWith));
        }
        if card.can_fan_out() && idle {
            rows.push(row("Run with several agents…", CardDo::FanOut));
        }
        if rows.is_empty() {
            rows.push(MenuRow::Note("No actions for this card.".into()));
        }
        rows
    }

    pub(crate) fn render_card_menu(
        &self,
        menu: &CardMenu,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        render_menu(
            self.menu_state(),
            "card-menu",
            self.card_menu_rows(menu),
            None,
            Place::At(menu.position),
            theme,
            cx,
        )
    }

    /// Opens the menu of `task_id`'s card at `position` (its bottom-left).
    pub(crate) fn open_card_menu(
        &mut self,
        task_id: Ulid,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.begin_menu(window, cx);
        self.card_menu = Some(CardMenu { task_id, position });
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    /// A card was dropped into the `status` column right before `before` (`None` = at the
    /// end): `task.move` it (and renumber the column if its gap collapsed), shown at
    /// once.
    pub(crate) fn drop_card(
        &mut self,
        task_id: Ulid,
        status: TaskStatus,
        before: Option<Ulid>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let moves = self.board.drop_moves(task_id, status, before);
        self.move_cards(moves, "Cannot move the card", window, cx);
    }

    /// Approve on a Review card: it moves to the end of Done.
    pub(crate) fn approve_task(
        &mut self,
        task_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let moves = self.board.approve_moves(task_id);
        self.move_cards(moves, "Cannot approve the task", window, cx);
    }

    /// "Changes" on a Review card: the Git tab and Diff pane with the task's changes since its checkpoint.
    pub(crate) fn view_task_changes(
        &mut self,
        task_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(task) = self.board.task(task_id) else {
            return;
        };
        let Some(checkpoint) = task.checkpoint.clone() else {
            return;
        };
        let project_id = task.project_id;
        let since = Since::task(task_id, &task.title, checkpoint);
        // A worktree task's checkpoint is its worktree's HEAD: compared there.
        let target = task.worktree_path.is_some().then_some(task_id);
        // A card of the All workspaces board: its own workspace's window shows the changes.
        self.in_workspace(project_id, window, cx, move |shell, window, cx| {
            shell.retarget_git(project_id, target, None);
            shell.show_git_since(project_id, since, window, cx);
        });
    }

    /// The Git tab and Diff pane listing the changes since `since`'s checkpoint.
    pub(crate) fn show_git_since(
        &mut self,
        project_id: Ulid,
        since: Since,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let _ = self.git_view(project_id).show_since(since);
        self.host_view(self.space_host(window))
            .git_files_scroll
            .scroll_to_item(0, ScrollStrategy::Top);
        // `open_git` refreshes either way, asking the status `show_since` would.
        self.open_git(project_id, window, cx);
    }

    /// Sends the `task.move`s of one action: the cards move at once, a refused one goes back and
    /// `what` toasts.
    pub(crate) fn move_cards(
        &mut self,
        moves: Vec<TaskMoveParams>,
        what: &'static str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !moves.is_empty() {
            self.card_error = None;
        }
        for params in moves {
            let edit = Edit::TaskPlace(params.task_id, params.status, params.position);
            self.send_edit(vec![edit], Request::TaskMove(params), what, window, cx);
        }
    }

    /// Run on a Todo card (or Ctrl+Enter on the selected one): `task.run`. The card follows
    /// its session through `task.updated`; clicking it opens the terminal.
    pub(crate) fn run_task(
        &mut self,
        task_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(project_id) = self
            .board
            .task(task_id)
            .filter(|_| self.board.can_run(task_id) && !self.starting.contains(&task_id))
            .map(|task| task.project_id)
        else {
            return;
        };
        self.starting.insert(task_id);
        self.card_error = None;
        cx.notify();
        let ran =
            connection.call::<SessionSpawnResult>(Request::TaskRun(lifecycle::run_params(task_id)));
        cx.spawn_in(window, async move |this, cx| {
            let ran = ran.await;
            let _ = this.update(cx, |shell, cx| {
                shell.starting.remove(&task_id);
                if let Err(error) = ran {
                    tracing::warn!(%task_id, "task.run failed: {error:#}");
                    shell.card_error =
                        Some((project_id, format!("Cannot run the task: {error:#}")));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Run with…" on a card: opens its profile picker (closing any other) and lists the agent
    /// profiles for it.
    pub(crate) fn open_run_with(
        &mut self,
        task_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        self.selected_card = Some(task_id);
        self.begin_menu(window, cx);
        self.run_with = Some(RunWith::new(task_id));
        let by_keyboard = window.last_input_was_keyboard();
        self.finish_menu(by_keyboard, window, cx);
        let listed = connection.call::<AgentProfilesResult>(Request::AgentProfiles);
        cx.spawn_in(window, async move |this, cx| {
            let agents = match listed.await {
                Ok(listed) => Agents::Loaded(listed.profiles),
                Err(error) => Agents::Failed(format!("{error:#}")),
            };
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                // Unless the picker closed (or moved to another card) meanwhile.
                if let Some(menu) = shell
                    .run_with
                    .as_mut()
                    .filter(|menu| menu.task_id == task_id)
                {
                    menu.agents = agents;
                    if by_keyboard {
                        shell.menu_select_after("Run with", window);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// A profile picked in "Run with…" (SPEC §20B.6): `task.update` of the task's agent, then
    /// `task.run`; the run waits for the update, and a failure stops the sequence and shows on
    /// the board.
    pub(crate) fn run_task_with(
        &mut self,
        task_id: Ulid,
        profile: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.run_with = None;
        cx.notify();
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(task) = self
            .board
            .task(task_id)
            .filter(|_| {
                // A run may have started since the picker opened.
                self.board.can_run_with(task_id, self.sidebar.sessions())
                    && !self.starting.contains(&task_id)
            })
            .cloned()
        else {
            return;
        };
        let project_id = task.project_id;
        let requests = lifecycle::run_with_requests(&task, &profile);
        self.starting.insert(task_id);
        self.card_error = None;
        cx.spawn_in(window, async move |this, cx| {
            let mut failed = None;
            for request in requests {
                let result = match request {
                    Request::TaskUpdate(_) => match connection.call::<Task>(request).await {
                        Ok(updated) => {
                            // Shown at once, without waiting for the `task.updated` echo.
                            let _ = this.update(cx, |shell, cx| {
                                shell.board.apply(&Event::TaskUpdated(updated));
                                cx.notify();
                            });
                            Ok(())
                        }
                        Err(error) => Err(format!("Cannot change the task's agent: {error:#}")),
                    },
                    request => connection
                        .call::<SessionSpawnResult>(request)
                        .await
                        .map(|_| ())
                        .map_err(|error| format!("Cannot run the task: {error:#}")),
                };
                if let Err(error) = result {
                    failed = Some(error);
                    break;
                }
            }
            let _ = this.update(cx, |shell, cx| {
                shell.starting.remove(&task_id);
                if let Some(error) = failed {
                    tracing::warn!(%task_id, "run with {profile} failed: {error}");
                    shell.card_error = Some((project_id, error));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Run with several agents…" on a card: opens its multi-agent picker (closing any other)
    /// and lists the agent profiles for it.
    pub(crate) fn open_fan_out(
        &mut self,
        task_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        self.selected_card = Some(task_id);
        self.begin_menu(window, cx);
        self.fan_out = Some(FanOutPicker::new(task_id));
        let by_keyboard = window.last_input_was_keyboard();
        self.finish_menu(by_keyboard, window, cx);
        let listed = connection.call::<AgentProfilesResult>(Request::AgentProfiles);
        cx.spawn_in(window, async move |this, cx| {
            let agents = match listed.await {
                Ok(listed) => Agents::Loaded(listed.profiles),
                Err(error) => Agents::Failed(format!("{error:#}")),
            };
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                // Unless the picker closed (or moved to another card) meanwhile.
                if let Some(menu) = shell
                    .fan_out
                    .as_mut()
                    .filter(|menu| menu.task_id == task_id)
                {
                    menu.agents = agents;
                    if by_keyboard {
                        shell.menu_select_after("Run with several agents", window);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The picker's run row (SPEC §20E.2): `task.fanout` with the ticked agents; the daemon
    /// creates and runs one child task each, and moves the card to Running. A failure shows on
    /// the board.
    pub(crate) fn run_fan_out(
        &mut self,
        params: TaskFanoutParams,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.notify();
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let task_id = params.task_id;
        let Some(project_id) = self
            .board
            .task(task_id)
            .filter(|_| {
                // A run may have started since the picker opened.
                self.board.can_fan_out(task_id, self.sidebar.sessions())
                    && !self.starting.contains(&task_id)
            })
            .map(|task| task.project_id)
        else {
            return;
        };
        self.starting.insert(task_id);
        self.card_error = None;
        let call = connection.call::<Vec<Task>>(Request::TaskFanout(params));
        cx.spawn_in(window, async move |this, cx| {
            let result = call.await;
            let _ = this.update(cx, |shell, cx| {
                shell.starting.remove(&task_id);
                match result {
                    // Shown at once, without waiting for the `task.updated` echoes.
                    Ok(children) => {
                        for child in children {
                            shell.board.apply(&Event::TaskUpdated(child));
                        }
                    }
                    Err(error) => {
                        tracing::warn!(%task_id, "task.fanout failed: {error:#}");
                        shell.card_error = Some((
                            project_id,
                            format!("Cannot run with several agents: {error:#}"),
                        ));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A click on a card selects it and shows its session's terminal (none for Todo cards).
    pub(crate) fn card_clicked(
        &mut self,
        task_id: Ulid,
        session: Option<Ulid>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.selected_card = Some(task_id);
        // Cards take no focus: leave another card's follow-up field.
        window.focus(&self.focus_handle, cx);
        cx.notify();
        if let Some(session) = session {
            self.open_session(session, window, cx);
        }
    }

    /// A board key (bound in `BOARD_CONTEXT`, or picked in the palette): the arrows select a
    /// card, Shift+←/→ move it through the same `task.move`s as a drop, Enter opens its live
    /// session (else the edit dialog), `e` edits it.
    pub(crate) fn card_key(
        &mut self,
        key: board::CardKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project_id) = self
            .workspace_in(window)
            .filter(|_| self.view(self.space_host(window)) == View::Board)
        else {
            return;
        };
        let selected = self
            .selected_card
            .filter(|&id| self.on_board(self.space_host(window), id));
        // The "Show all" row has the keyboard: Enter presses it, any card key leaves it.
        if self.done_more_focus.is_focused(window) {
            window.focus(&self.focus_handle, cx);
            cx.notify();
            match key {
                board::CardKey::Open => return self.show_all_done(window, cx),
                // Back to the card above it.
                board::CardKey::Up => return,
                _ => {}
            }
        }
        match key {
            board::CardKey::Up
            | board::CardKey::Down
            | board::CardKey::Left
            | board::CardKey::Right => {
                let scope = self.board_scope(project_id);
                // With no next card the key still brings the selection into view.
                let next = self.board.select_step(scope, selected, key);
                if next.is_none()
                    && key == board::CardKey::Down
                    && self.board.above_show_all(scope, selected)
                {
                    window.focus(&self.done_more_focus, cx);
                    // The row follows the drawn cards of the last column.
                    self.host_view(self.space_host(window))
                        .board_scroll(project_id, Source::Tasks, Some(board::COLUMNS.len() - 1))
                        .scroll_to_item(board::DONE_SHOWN);
                    cx.notify();
                } else if let Some(next) = next.or(selected) {
                    self.selected_card = Some(next);
                    self.reveal_card(project_id, next, self.space_host(window));
                    cx.notify();
                }
            }
            board::CardKey::MoveLeft | board::CardKey::MoveRight => {
                if let Some(task_id) = selected {
                    let moves = self.board.shift_moves(task_id, key);
                    self.move_cards(moves, "Cannot move the card", window, cx);
                    self.reveal_card(project_id, task_id, self.space_host(window));
                }
            }
            board::CardKey::Open => {
                let Some(task_id) = selected else {
                    return;
                };
                match self.board.card_open(task_id, self.sidebar.sessions()) {
                    Some(board::CardOpen::Session(session)) => {
                        self.card_clicked(task_id, Some(session), window, cx);
                    }
                    Some(board::CardOpen::Edit) => self.edit_card(task_id, window, cx),
                    None => {}
                }
            }
            board::CardKey::Edit => {
                if let Some(task_id) = selected {
                    self.edit_card(task_id, window, cx);
                }
            }
        }
    }

    /// "Show all" under the newest Done cards. The older ones come in between, so a selected
    /// Done card is scrolled to again.
    pub(crate) fn show_all_done(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.board.show_all_done();
        window.focus(&self.focus_handle, cx);
        let done = (self.selected_card).filter(|&id| {
            (self.board.task(id)).is_some_and(|task| task.status == TaskStatus::Done)
        });
        if let Some((project_id, task_id)) = self.workspace_in(window).zip(done) {
            self.reveal_card(project_id, task_id, self.space_host(window));
        }
        cx.notify();
    }

    /// Scrolls `task_id`'s card into view, sideways and in its column, after a key moved the
    /// selection or the card.
    fn reveal_card(&self, project_id: Ulid, task_id: Ulid, host: HostId) {
        let scope = self.board_scope(project_id);
        let Some((column, row)) = self.board.position(scope, task_id) else {
            return;
        };
        let view = self.host_view(host);
        view.board_scroll(project_id, Source::Tasks, None)
            .scroll_to_item(column);
        view.board_scroll(project_id, Source::Tasks, Some(column))
            .scroll_to_item(row);
    }

    /// The edit dialog of `task_id`'s card.
    fn edit_card(&mut self, task_id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(task) = self.board.task(task_id).cloned() {
            self.open_task_dialog(TaskDialog::edit(task), window, cx);
        }
    }

    /// Gives the follow-up field of `task_id`'s card the keyboard (keeping its draft).
    pub(crate) fn open_follow_up(
        &mut self,
        task_id: Ulid,
        session_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.selected_card = Some(task_id);
        if self
            .follow_up
            .as_ref()
            .is_none_or(|draft| draft.task_id != task_id || draft.session_id != session_id)
        {
            self.follow_up = Some(FollowUp::new(task_id, session_id));
        }
        window.focus(&self.follow_up_focus, cx);
        cx.notify();
    }

    /// Whether the follow-up draft's card still shows its field.
    pub(crate) fn follow_up_shown(&self) -> bool {
        self.follow_up.as_ref().is_some_and(|draft| {
            self.board
                .takes_follow_up(draft.task_id, draft.session_id, self.sidebar.sessions())
        })
    }

    /// Keys typed in the follow-up field: Enter is a new line, Ctrl+Enter sends, Esc gives the
    /// keyboard back (the blur keeps a typed draft on its card and drops an empty one).
    pub(crate) fn follow_up_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        let Some(key) = task_dialog::dialog_key(&event.keystroke) else {
            return;
        };
        let paste = (key == DialogKey::Paste)
            .then(|| cx.read_from_clipboard().and_then(|item| item.text()))
            .flatten();
        let Some(draft) = self.follow_up.as_mut() else {
            return;
        };
        if let Some(text) = paste {
            draft.insert(&text);
        }
        copy_selection(&key, draft.text.input(), cx);
        match draft.key(key) {
            follow_up::Outcome::Edited => {
                // ponytail: follows the caret only at the end; a caret moved above the
                // visible lines is not scrolled into view (needs line-height maths).
                let input = draft.text.input();
                if input.cursor() == input.len() {
                    self.follow_up_scroll.scroll_to_bottom();
                }
                cx.notify();
            }
            follow_up::Outcome::Leave => {
                self.focus_pane(window, cx);
                cx.notify();
            }
            follow_up::Outcome::Send => self.send_follow_up(window, cx),
        }
    }

    /// `session.send` of the draft (text + Enter); the field empties at once, a failure puts it back.
    pub(crate) fn send_follow_up(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(draft) = self.follow_up.as_mut() else {
            return;
        };
        let Some(params) = draft.begin_send() else {
            return;
        };
        let (session_id, send_id) = (draft.session_id, draft.send_id);
        let text = params.text.clone();
        cx.notify();
        let sent = connection.request(Request::SessionSend(params));
        cx.spawn_in(window, async move |this, cx| {
            let result = match sent.await {
                Ok(Outcome::Result(_)) => Ok(()),
                Ok(Outcome::Error(body)) => Err(body.message),
                Err(error) => Err(format!("{error:#}")),
            };
            let _ = this.update(cx, |shell, cx| {
                if let Err(error) = &result {
                    tracing::warn!(%session_id, "session.send failed: {error}");
                }
                // The field was closed or moved to another session meanwhile.
                let Some(draft) = shell
                    .follow_up
                    .as_mut()
                    .filter(|draft| draft.send_id == send_id)
                else {
                    if let Err(error) = result {
                        shell.send_failed_elsewhere(session_id, &text, &error, cx);
                    }
                    return;
                };
                draft.sent(result);
                cx.notify();
            });
        })
        .detach();
    }

    /// The workspace's task board, or every workspace's (SPEC §10): one column per status;
    /// cards drag between and within columns.
    pub(crate) fn render_board(
        &self,
        project_id: Ulid,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let scope = self.board_scope(project_id);
        let empty = |sentence: &str, detail: Option<String>| {
            message(
                theme,
                None,
                sentence.to_owned().into(),
                detail.map(Into::into),
            )
            .flex_1()
            .into_any_element()
        };
        let header = self.render_board_header(project_id, now, theme, window, cx);
        let source = self
            .jira
            .get(&project_id)
            .map_or(Source::Tasks, |view| view.source);
        let framed = |header: gpui::Div, child: gpui::AnyElement| {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .font_family(theme.ui_font_family.clone())
                .child(header)
                .child(child)
                .into_any_element()
        };
        if self.jira_on && source == Source::Jira {
            let list = self.render_jira(project_id, now, theme, window, cx);
            // A failed Refresh: the issues below are the last ones read.
            let has_keys = !self.jira_keys_of(project_id).is_empty();
            let view = self.jira.get(&project_id);
            let header = match view.and_then(|v| v.list_error(has_keys)) {
                Some(error) => {
                    div()
                        .child(header)
                        .child(div().px(px(space::L)).pt(px(space::S)).child(error_note(
                            format!("Cannot reload Jira issues: {error}"),
                            theme,
                        )))
                }
                None => header,
            };
            return framed(header, list);
        }
        if !self.board.is_loaded() {
            let shown = match &self.board_error {
                Some(error) => empty("Cannot load the tasks.", Some(error.clone())),
                None => empty("Loading tasks…", None),
            };
            return framed(header, shown);
        }
        if !self.board.has_tasks(scope) {
            let sentence = if scope.is_all() {
                "No tasks in any workspace yet."
            } else {
                "No tasks yet."
            };
            let shown = empty_state(theme, Some(Icon::SquareKanban), None, sentence.into(), None)
                .flex_1()
                .child(self.new_task_button(project_id, true, theme, cx))
                .into_any_element();
            return framed(header, shown);
        }
        // A card picked elsewhere (the palette) may be past the Done cut.
        self.board.reveal(scope, self.selected_card);
        let columns = self.board.columns(scope, self.sidebar.sessions());
        let cards = CardContext {
            done_more: &self.done_more_focus,
            arrivals: &self.arrivals,
            selected: self.selected_card,
            starting: &self.starting,
            follow_up: self.follow_up.as_ref(),
            follow_up_focus: &self.follow_up_focus,
            follow_up_scroll: &self.follow_up_scroll,
            ime_marked: &self.ime_marked,
            typing_target: &self.typing_target,
            follow_up_focused: self.follow_up_focus.is_focused(window),
            run_keys: self.keymap.label(Command::RunTask),
            approve_keys: self.keymap.label(Command::ApproveCard),
            edit_keys: self.keymap.label(Command::Card(board::CardKey::Edit)),
            conflicts: &self.conflicts,
            run_with: self.run_with.as_ref(),
            fan_out: self.fan_out.as_ref(),
            menu: self.menu_state(),
            usages: &self.usages,
            sessions: self.sidebar.sessions(),
            agent_icons: &self.agent_icons,
            workspaces: scope.is_all().then(|| self.sidebar.projects()),
        };
        let view = self.host_view(self.space_host(window));
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .font_family(theme.ui_font_family.clone())
            .child(header)
            // A later `task.list` failed: the cards may be stale.
            .children(self.board_error.clone().map(|error| {
                div().px(px(space::L)).pt(px(space::S)).child(error_note(
                    format!("Cannot reload the tasks: {error}"),
                    theme,
                ))
            }))
            .children(self.card_error.as_ref().and_then(|(project, error)| {
                scope.contains(*project).then(|| {
                    div()
                        .px(px(space::L))
                        .pt(px(space::S))
                        .child(error_note(error.clone(), theme))
                })
            }))
            .child(
                div()
                    .id("board")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .gap(px(space::M))
                    .px(px(space::L))
                    .pb(px(space::L))
                    .pt(px(space::S))
                    .overflow_x_scroll()
                    .track_scroll(&view.board_scroll(project_id, Source::Tasks, None))
                    .children(columns.into_iter().enumerate().map(|(index, column)| {
                        let new_task = (column.status == TaskStatus::Todo).then(|| {
                            self.new_task_button(project_id, false, theme, cx)
                                .into_any_element()
                        });
                        let scroll = view.board_scroll(project_id, Source::Tasks, Some(index));
                        board_column(column, &scroll, &cards, now, new_task, theme, cx)
                    })),
            )
            .into_any_element()
    }
}
