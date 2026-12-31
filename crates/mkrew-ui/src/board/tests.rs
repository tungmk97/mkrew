use mkrew_protocol::{SessionKind, StateSource, TaskDeletedEvent};

use super::*;

#[test]
fn each_view_maps_to_its_own_show_command() {
    use crate::keymap::Command;
    let commands: Vec<Command> = View::ALL.into_iter().map(View::command).collect();
    assert_eq!(
        commands,
        [
            Command::ShowTerminals,
            Command::ShowBoard,
            Command::ShowDocs,
            Command::ShowPullRequests
        ]
    );
}

fn task(project_id: Ulid, title: &str, status: TaskStatus, position: f64) -> Task {
    Task {
        id: Ulid::new(),
        project_id,
        title: title.to_owned(),
        prompt: String::new(),
        agent_profile: None,
        status,
        position,
        checkpoint: None,
        error_flag: false,
        worktree: false,
        worktree_path: None,
        branch: None,
        fanout_of: None,
        created_at: 0,
        updated_at: 0,
    }
}

fn session(task: &Task, started_at: i64, ended_at: Option<i64>) -> Session {
    Session {
        id: Ulid::new(),
        task_id: Some(task.id),
        project_id: task.project_id,
        agent_profile: "claude".to_owned(),
        kind: SessionKind::Agent,
        title: None,
        terminal_title: None,
        color: None,
        native_session_id: None,
        state: SessionState::Working,
        state_source: StateSource::Daemon,
        state_changed_at: started_at,
        exit_code: None,
        cols: 80,
        rows: 24,
        started_at,
        ended_at,
        pinned: false,
        position: 0.0,
        plan_path: None,
        tsp: mkrew_protocol::TspState::Off,
    }
}

fn titles(column: &Column) -> Vec<&str> {
    column
        .cards
        .iter()
        .map(|card| card.title.as_str())
        .collect()
}

/// A board of one Todo card and `count` Done cards `d0..`, `d0` the longest done.
fn done_board(project: Ulid, count: usize) -> (Board, Vec<Task>) {
    let done: Vec<Task> = (0..count)
        .map(|i| {
            let mut task = task(project, &format!("d{i}"), TaskStatus::Done, i as f64);
            task.updated_at = i as i64;
            task
        })
        .collect();
    let mut tasks = done.clone();
    tasks.push(task(project, "t", TaskStatus::Todo, 0.0));
    let mut board = Board::default();
    board.load(tasks);
    (board, done)
}

fn done_column(board: &Board, project: Ulid) -> Column {
    board
        .columns(one(project), &[])
        .pop()
        .expect("Done is last")
}

#[test]
fn done_draws_its_newest_30_in_board_order_until_show_all() {
    let project = Ulid::new();
    let (mut board, done) = done_board(project, 33);
    // The oldest by position was finished last (dragged to the top, say): it stays.
    let mut touched = done[0].clone();
    touched.updated_at = 100;
    board.apply(&Event::TaskUpdated(touched));
    let column = done_column(&board, project);
    assert_eq!((column.cards.len(), column.hidden), (30, 3));
    assert_eq!(titles(&column)[..2], ["d0", "d4"]);
    board.show_all_done();
    let column = done_column(&board, project);
    assert_eq!((column.cards.len(), column.hidden), (33, 0));
}

#[test]
fn keys_and_drops_stay_outside_the_hidden_done_cards() {
    let project = Ulid::new();
    let (board, done) = done_board(project, 33);
    let scope = one(project);
    // d3 is the first card drawn: nothing above it.
    assert_eq!(
        board.select_step(scope, Some(done[3].id), CardKey::Up),
        None
    );
    assert_eq!(board.position(scope, done[3].id), Some((4, 0)));
    // ↓ goes on to "Show all" from the last drawn card only.
    assert!(board.above_show_all(scope, Some(done[32].id)));
    assert!(!board.above_show_all(scope, Some(done[31].id)));
    // → from Todo (row 0) reaches the first drawn card.
    let todo = board.tasks().iter().find(|t| t.title == "t").unwrap().id;
    assert_eq!(
        board.select_step(scope, Some(todo), CardKey::Right),
        Some(done[3].id)
    );
    // A drop before the first drawn card lands right above it, after the hidden ones.
    let moves = board.drop_moves(todo, TaskStatus::Done, Some(done[3].id));
    assert_eq!(moves.len(), 1);
    assert!(moves[0].position > 2.0 && moves[0].position < 3.0);
    assert_eq!(done_column(&board, project).hidden, 3, "none of it expands");
}

/// The daemon's new `updated_at` is not here yet when the card moves (SPEC §14).
#[test]
fn an_old_card_moved_into_done_is_drawn_and_the_column_stays_cut() {
    let project = Ulid::new();
    let (mut board, done) = done_board(project, 30);
    let mut review = task(project, "old", TaskStatus::Review, 100.0);
    review.updated_at = -1;
    board.apply(&Event::TaskUpdated(review.clone()));
    let back = board
        .swap(Edit::TaskPlace(review.id, TaskStatus::Done, 100.0))
        .expect("the card");
    assert_eq!(board.position(one(project), review.id), Some((4, 29)));
    assert_eq!(done_column(&board, project).hidden, 1, "d0 makes room");
    // A reorder inside Done keeps it drawn.
    board.swap(Edit::TaskPlace(review.id, TaskStatus::Done, -1.0));
    assert_eq!(done_column(&board, project).hidden, 1);
    assert_eq!(titles(&done_column(&board, project))[0], "old");

    // The daemon refuses the move: put back, and it counts as old again.
    board.put_back(back);
    assert_eq!(done_column(&board, project).hidden, 0);
    let mut newer = task(project, "newer", TaskStatus::Done, 200.0);
    newer.updated_at = 200;
    board.apply(&Event::TaskUpdated(newer));
    review.status = TaskStatus::Done;
    board.apply(&Event::TaskUpdated(review.clone()));
    let column = done_column(&board, project);
    assert!(
        !titles(&column).contains(&"old"),
        "the daemon's task ranks by its time"
    );
    assert!(titles(&column).contains(&done[1].title.as_str()));
}

/// Putting a refused move back is not a move into Done: an old card stays old.
#[test]
fn a_refused_move_out_of_done_does_not_make_the_card_newest() {
    let project = Ulid::new();
    let (mut board, done) = done_board(project, 31);
    let back = board
        .swap(Edit::TaskPlace(done[1].id, TaskStatus::Review, 0.0))
        .expect("the card");
    board.put_back(back);
    let mut newer = task(project, "newer", TaskStatus::Done, 200.0);
    newer.updated_at = 200;
    board.apply(&Event::TaskUpdated(newer));
    let column = done_column(&board, project);
    assert_eq!(column.hidden, 2);
    assert_eq!(titles(&column)[0], "d2", "d0 and d1 are the oldest");
}

#[test]
fn a_selected_done_card_past_the_cut_expands_the_column() {
    let project = Ulid::new();
    let (board, done) = done_board(project, 33);
    board.reveal(one(project), Some(done[5].id));
    assert_eq!(done_column(&board, project).hidden, 3, "a drawn card");
    // A search picked a hidden card: it is drawn, and stays so once the selection moves on.
    assert_eq!(board.position(one(project), done[1].id), Some((4, 1)));
    assert_eq!(done_column(&board, project).hidden, 0);
    board.reveal(one(project), None);
    assert_eq!(done_column(&board, project).hidden, 0);
}

/// `project_id`'s board (its workspace is not listed, so cards have no default agent).
fn one(project_id: Ulid) -> Scope<'static> {
    Scope::workspace(&[], project_id)
}

fn project(id: Ulid, name: &str, default_agent: Option<&str>) -> Project {
    Project {
        id,
        name: name.to_owned(),
        path: format!("/{name}"),
        run_commands: Vec::new(),
        run_autostart: false,
        default_agent: default_agent.map(str::to_owned),
        default_shell: None,
        review_globs: None,
        created_at: 0,
        archived: false,
        base_ref: None,
        color: None,
        pinned: false,
        jira_keys: Vec::new(),
        position: 0,
    }
}

#[test]
fn columns_group_by_status_in_position_order_per_workspace() {
    let (api, web) = (Ulid::new(), Ulid::new());
    let mut board = Board::default();
    assert!(!board.is_loaded());
    board.load(vec![
        task(api, "second", TaskStatus::Todo, 2.0),
        task(api, "first", TaskStatus::Todo, 1.0),
        task(api, "review me", TaskStatus::Review, 1.0),
        task(web, "elsewhere", TaskStatus::Todo, 0.5),
    ]);
    assert!(board.is_loaded());
    assert!(board.has_tasks(one(api)) && !board.has_tasks(one(Ulid::new())));

    let columns = board.columns(one(api), &[]);
    let statuses: Vec<TaskStatus> = columns.iter().map(|c| c.status).collect();
    assert_eq!(statuses, COLUMNS);
    assert_eq!(titles(&columns[0]), ["first", "second"]);
    assert!(columns[1].cards.is_empty() && columns[2].cards.is_empty());
    assert_eq!(titles(&columns[3]), ["review me"]);
    assert_eq!(column_title(TaskStatus::NeedsInput), "Needs input");
}

#[test]
fn cards_name_their_agent_and_show_the_newest_session() {
    let api = Ulid::new();
    let mut own = task(api, "own agent", TaskStatus::Running, 1.0);
    own.agent_profile = Some("codex".to_owned());
    own.error_flag = true;
    let inherits = task(api, "default", TaskStatus::Todo, 1.0);
    let mut board = Board::default();
    board.load(vec![own.clone(), inherits]);

    let old = session(&own, 1_000, Some(5_000));
    let new = session(&own, 10_000, None);
    let sessions = [new.clone(), old];
    let projects = [project(api, "api", Some("claude"))];
    let columns = board.columns(Scope::workspace(&projects, api), &sessions);
    let card = &columns[1].cards[0];
    assert_eq!(card.agent, "codex");
    assert!(card.error_flag);
    assert_eq!(card.session.as_ref().map(|s| s.id), Some(new.id));
    assert_eq!(card.run_time(130_000).as_deref(), Some("2m"));

    let todo = &columns[0].cards[0];
    assert_eq!(todo.agent, "claude");
    assert_eq!((todo.session.as_ref(), todo.run_time(0)), (None, None));
    assert_eq!(
        board.columns(one(api), &sessions)[0].cards[0].agent,
        DEFAULT_AGENT_LABEL
    );
}

#[test]
fn a_finished_run_shows_its_length() {
    let api = Ulid::new();
    let done = task(api, "done", TaskStatus::Review, 1.0);
    let mut board = Board::default();
    board.load(vec![done.clone()]);
    let sessions = [session(&done, 1_000, Some(46_000))];
    let card = &board.columns(one(api), &sessions)[3].cards[0];
    assert_eq!(card.run_time(999_999).as_deref(), Some("45s"));
    // Nothing still runs, so nothing ticks.
    assert!(!board.redraw_due(one(api), &sessions, 0, 999_999));
}

#[test]
fn a_done_turn_stops_the_clock_and_an_exit_shows_the_failure_once() {
    let api = Ulid::new();
    let mut failed = task(api, "failed", TaskStatus::Review, 1.0);
    failed.error_flag = true;
    let mut board = Board::default();
    board.load(vec![failed.clone()]);

    // The agent finished its turn at 21 s but still waits at its prompt.
    let mut done = session(&failed, 1_000, None);
    done.state = SessionState::Done;
    done.state_changed_at = 21_000;
    let card = &board.columns(one(api), std::slice::from_ref(&done))[3].cards[0];
    assert_eq!(card.run_time(999_999).as_deref(), Some("20s"));
    assert!(!board.redraw_due(one(api), std::slice::from_ref(&done), 30_000, 99_000));
    assert!(card.shows_error_row());

    let mut exited = done;
    exited.state = SessionState::Exited;
    exited.ended_at = Some(31_000);
    let card = &board.columns(one(api), &[exited])[3].cards[0];
    assert!(!card.shows_error_row(), "the exited status already says it");
    let no_session = &board.columns(one(api), &[])[3].cards[0];
    assert!(no_session.shows_error_row());
}

#[test]
fn events_move_add_and_remove_cards() {
    let api = Ulid::new();
    let mut card = task(api, "card", TaskStatus::Todo, 1.0);
    let mut board = Board::default();
    board.load(vec![card.clone()]);

    card.status = TaskStatus::Running;
    card.updated_at = 1;
    assert!(board.apply(&Event::TaskUpdated(card.clone())));
    assert_eq!(titles(&board.columns(one(api), &[])[1]), ["card"]);

    let added = task(api, "added", TaskStatus::Todo, 1.0);
    assert!(board.apply(&Event::TaskUpdated(added.clone())));
    assert_eq!(titles(&board.columns(one(api), &[])[0]), ["added"]);

    let deleted = Event::TaskDeleted(TaskDeletedEvent {
        task_id: added.id,
        project_id: api,
    });
    assert!(board.apply(&deleted));
    assert!(!board.apply(&deleted), "already gone");
    assert!(board.columns(one(api), &[])[0].cards.is_empty());
}

#[test]
fn events_newer_than_the_list_survive_a_load_and_older_ones_do_not_undo_it() {
    let api = Ulid::new();
    let mut moved = task(api, "moved", TaskStatus::Todo, 1.0);
    let gone = task(api, "gone", TaskStatus::Todo, 2.0);
    let mut board = Board::default();

    board.begin_load();
    // Handled before the reply: the card ran, another one was deleted.
    let stale = Event::TaskUpdated(moved.clone());
    moved.status = TaskStatus::Running;
    moved.updated_at = 5;
    board.apply(&Event::TaskUpdated(moved.clone()));
    board.apply(&Event::TaskDeleted(TaskDeletedEvent {
        task_id: gone.id,
        project_id: api,
    }));
    let mut listed = moved.clone();
    listed.title = "renamed later".to_owned();
    listed.updated_at = 9;
    board.load(vec![listed, gone]);

    let columns = board.columns(one(api), &[]);
    assert!(columns[0].cards.is_empty(), "the deleted card stays gone");
    assert_eq!(titles(&columns[1]), ["renamed later"]);
    assert!(!board.apply(&stale), "an older update is ignored");
}

fn ids(column: &Column) -> Vec<Ulid> {
    column.cards.iter().map(|card| card.task_id).collect()
}

/// Applies `moves` as the daemon would echo them.
fn apply_moves(board: &mut Board, moves: &[TaskMoveParams]) {
    for moved in moves {
        let mut task = board.task(moved.task_id).cloned().unwrap();
        task.status = moved.status;
        task.position = moved.position;
        task.updated_at += 1;
        board.apply(&Event::TaskUpdated(task));
    }
}

#[test]
fn dropping_moves_a_card_between_and_within_columns() {
    let api = Ulid::new();
    let (a, b, c) = (
        task(api, "a", TaskStatus::Todo, 1.0),
        task(api, "b", TaskStatus::Todo, 2.0),
        task(api, "c", TaskStatus::Review, 1.0),
    );
    let mut board = Board::default();
    board.load(vec![a.clone(), b.clone(), c.clone()]);

    // Into another column, before its only card.
    let moves = board.drop_moves(a.id, TaskStatus::Review, Some(c.id));
    assert_eq!(
        moves,
        [TaskMoveParams {
            task_id: a.id,
            status: TaskStatus::Review,
            position: 0.0,
        }]
    );
    apply_moves(&mut board, &moves);
    let columns = board.columns(one(api), &[]);
    assert_eq!(ids(&columns[0]), [b.id]);
    assert_eq!(ids(&columns[3]), [a.id, c.id]);

    // Within the column, to its end; then onto an empty column.
    let moves = board.drop_moves(a.id, TaskStatus::Review, None);
    assert_eq!(moves.len(), 1);
    assert_eq!(moves[0].position, 2.0);
    apply_moves(&mut board, &moves);
    assert_eq!(ids(&board.columns(one(api), &[])[3]), [c.id, a.id]);
    let moves = board.drop_moves(b.id, TaskStatus::Done, None);
    apply_moves(&mut board, &moves);
    let columns = board.columns(one(api), &[]);
    assert!(columns[0].cards.is_empty());
    assert_eq!(ids(&columns[4]), [b.id]);
}

#[test]
fn dropping_a_card_where_it_already_is_moves_nothing() {
    let api = Ulid::new();
    let (a, b) = (
        task(api, "a", TaskStatus::Todo, 1.0),
        task(api, "b", TaskStatus::Todo, 2.0),
    );
    let mut board = Board::default();
    board.load(vec![a.clone(), b.clone()]);
    assert!(
        board
            .drop_moves(a.id, TaskStatus::Todo, Some(a.id))
            .is_empty()
    );
    assert!(
        board
            .drop_moves(a.id, TaskStatus::Todo, Some(b.id))
            .is_empty()
    );
    assert!(board.drop_moves(b.id, TaskStatus::Todo, None).is_empty());
    assert!(
        board
            .drop_moves(Ulid::new(), TaskStatus::Todo, None)
            .is_empty()
    );
    // The same slot in another column is a move.
    assert_eq!(board.drop_moves(b.id, TaskStatus::Done, None).len(), 1);
}

#[test]
fn a_collapsed_gap_renumbers_the_column_and_the_order_holds() {
    let api = Ulid::new();
    let (a, b, c) = (
        task(api, "a", TaskStatus::Todo, 1.0),
        task(api, "b", TaskStatus::Todo, 1.0 + f64::EPSILON),
        task(api, "c", TaskStatus::Running, 0.0),
    );
    let mut board = Board::default();
    board.load(vec![a.clone(), b.clone(), c.clone()]);

    let moves = board.drop_moves(c.id, TaskStatus::Todo, Some(b.id));
    let moved: Vec<(Ulid, f64)> = moves.iter().map(|m| (m.task_id, m.position)).collect();
    // No room between `a` and `b`: the column becomes 0, 1, 2.
    assert_eq!(moved, [(a.id, 0.0), (c.id, 1.0), (b.id, 2.0)]);
    assert!(moves.iter().all(|m| m.status == TaskStatus::Todo));
    apply_moves(&mut board, &moves);
    assert_eq!(ids(&board.columns(one(api), &[])[0]), [a.id, c.id, b.id]);
}

#[test]
fn a_running_card_ticks_when_its_run_time_changes() {
    let api = Ulid::new();
    let running = task(api, "running", TaskStatus::NeedsInput, 1.0);
    let mut board = Board::default();
    board.load(vec![running.clone()]);
    let sessions = [session(&running, 0, None)];
    assert!(board.redraw_due(one(api), &sessions, 1_000, 2_000));
    assert!(
        !board.redraw_due(one(api), &sessions, 61_000, 62_000),
        "still 1m"
    );
    assert!(!board.redraw_due(one(Ulid::new()), &sessions, 1_000, 2_000));
}

#[test]
fn cards_offer_the_action_of_their_column() {
    let api = Ulid::new();
    let tasks: Vec<Task> = COLUMNS
        .iter()
        .map(|&status| task(api, "t", status, 1.0))
        .collect();
    let mut board = Board::default();
    board.load(tasks.clone());
    let actions: Vec<Option<CardAction>> = board
        .columns(one(api), &[])
        .iter()
        .map(|column| column.cards[0].action())
        .collect();
    assert_eq!(
        actions,
        [
            Some(CardAction::Run),
            None,
            None,
            Some(CardAction::Approve),
            None
        ]
    );
    let runnable: Vec<bool> = tasks.iter().map(|t| board.can_run(t.id)).collect();
    assert_eq!(runnable, [true, false, false, false, false]);
    assert!(!board.can_run(Ulid::new()));

    // Ctrl+Enter: only a selected Todo card of the shown board.
    let todo = tasks[0].id;
    assert_eq!(board.run_target(Some(todo), one(api)), Some(todo));
    assert_eq!(board.run_target(Some(todo), one(Ulid::new())), None);
    assert_eq!(board.run_target(Some(tasks[1].id), one(api)), None);
    assert_eq!(board.run_target(None, one(api)), None);
}

#[test]
fn finished_cards_with_a_checkpoint_offer_undo_and_review_ones_their_changes() {
    let api = Ulid::new();
    let mut tasks: Vec<Task> = COLUMNS
        .iter()
        .map(|&status| task(api, "t", status, 1.0))
        .collect();
    for task in &mut tasks {
        task.checkpoint = Some("abc".to_owned());
    }
    for status in [TaskStatus::Review, TaskStatus::Done] {
        tasks.push(task(api, "no checkpoint", status, 2.0));
    }
    let mut board = Board::default();
    board.load(tasks);
    let offered = |offers: fn(&Card) -> bool| -> Vec<Vec<bool>> {
        board
            .columns(one(api), &[])
            .iter()
            .map(|column| column.cards.iter().map(offers).collect())
            .collect()
    };
    assert_eq!(
        offered(Card::can_undo),
        [
            vec![false],
            vec![false],
            vec![false],
            vec![true, false],
            vec![true, false]
        ]
    );
    assert_eq!(
        offered(Card::can_view_changes),
        [
            vec![false],
            vec![false],
            vec![false],
            vec![true, false],
            vec![false, false]
        ]
    );
}

#[test]
fn finished_cards_with_a_worktree_offer_merge_back_and_removal() {
    let api = Ulid::new();
    let mut tasks: Vec<Task> = COLUMNS
        .iter()
        .map(|&status| task(api, "t", status, 1.0))
        .collect();
    for task in &mut tasks {
        task.worktree = true;
        task.worktree_path = Some("/data/wt".to_owned());
        task.branch = Some("mkrew/t-1".to_owned());
    }
    // Worktree on, but not created yet (or removed).
    let mut pending = task(api, "pending", TaskStatus::Review, 2.0);
    pending.worktree = true;
    tasks.push(pending);
    let mut board = Board::default();
    board.load(tasks);
    let offered: Vec<Vec<bool>> = board
        .columns(one(api), &[])
        .iter()
        .map(|column| column.cards.iter().map(Card::manages_worktree).collect())
        .collect();
    assert_eq!(
        offered,
        [
            vec![false],
            vec![false],
            vec![false],
            vec![true, false],
            vec![true]
        ]
    );
    // The palette's "Merge back…" / "Remove worktree…" gate agrees with the card buttons.
    for card in board.columns(one(api), &[]).iter().flat_map(|c| &c.cards) {
        assert_eq!(
            board.manages_worktree(card.task_id),
            card.manages_worktree()
        );
    }
    assert!(!board.manages_worktree(Ulid::new()));
}

#[test]
fn run_with_is_offered_on_todo_and_review_cards_without_a_live_session() {
    let api = Ulid::new();
    let tasks: Vec<Task> = COLUMNS
        .iter()
        .map(|&status| task(api, "t", status, 1.0))
        .collect();
    let review = tasks[3].clone();
    let mut board = Board::default();
    board.load(tasks);
    let offered = |sessions: &[Session]| -> Vec<bool> {
        board
            .columns(one(api), sessions)
            .iter()
            .map(|column| column.cards[0].can_run_with())
            .collect()
    };
    assert_eq!(offered(&[]), [true, false, false, true, false]);
    let first = |default_agent: Option<&str>| {
        let projects = [project(api, "api", default_agent)];
        board.columns(Scope::workspace(&projects, api), &[])[0].cards[0]
            .agent_profile()
            .map(str::to_owned)
    };
    assert_eq!(first(None), None);
    assert_eq!(first(Some("codex")), Some("codex".to_owned()));
    // A Review agent still at its prompt is live.
    let mut live = session(&review, 1, None);
    live.state = SessionState::Done;
    assert_eq!(offered(&[live.clone()]), [true, false, false, false, false]);
    assert!(!board.can_run_with(review.id, &[live]));
    let mut exited = session(&review, 1, Some(2));
    exited.state = SessionState::Exited;
    assert_eq!(
        offered(&[exited.clone()]),
        [true, false, false, true, false]
    );
    assert!(board.can_run_with(review.id, &[exited]));
    assert!(!board.can_run_with(Ulid::new(), &[]));
}

#[test]
fn a_fanned_out_task_becomes_a_group_card_that_cannot_run_itself() {
    let api = Ulid::new();
    let original = task(api, "Fix", TaskStatus::Todo, 1.0);
    let mut board = Board::default();
    board.load(vec![original.clone()]);
    let projects = [project(api, "api", Some("claude"))];
    let card =
        |board: &Board| board.columns(Scope::workspace(&projects, api), &[])[0].cards[0].clone();
    assert!(card(&board).can_fan_out() && card(&board).can_run_with());
    assert!(board.can_fan_out(original.id, &[]) && board.can_run(original.id));

    let mut child = task(api, "Fix · Codex", TaskStatus::Todo, 2.0);
    child.fanout_of = Some(original.id);
    board.apply(&Event::TaskUpdated(child.clone()));
    // Still in Todo (e.g. dragged back): no Run, Run with… or another fan-out.
    let group = card(&board);
    assert_eq!(group.agent, "1 agent");
    assert_eq!(group.agent_profile(), None);
    // A run from before the fan-out is not the group's state.
    let mut earlier = session(&original, 1, Some(2));
    earlier.state = SessionState::Exited;
    let with_earlier = &board.columns(one(api), &[earlier])[0].cards[0];
    assert!(with_earlier.session.is_none() && with_earlier.opens_session().is_none());
    assert_eq!(group.children.len(), 1);
    assert_eq!(group.children[0].agent, "Codex");
    assert_eq!(group.action(), None);
    assert!(!group.can_run_with() && !group.can_fan_out());
    assert!(!board.can_run(original.id));
    assert!(!board.can_run_with(original.id, &[]) && !board.can_fan_out(original.id, &[]));

    // A child runs with "Run with…" but does not fan out again.
    let child_card = board.columns(one(api), &[])[0].cards[1].clone();
    assert_eq!(child_card.fanout_of, Some(original.id));
    assert!(child_card.can_run_with() && !child_card.can_fan_out());
    assert!(!board.can_fan_out(child.id, &[]) && board.can_run_with(child.id, &[]));
}

#[test]
fn compare_shows_on_a_running_group_card_once_every_child_is_in_review() {
    let api = Ulid::new();
    let mut original = task(api, "Fix", TaskStatus::Running, 1.0);
    let mut first = task(api, "Fix · Claude", TaskStatus::Review, 2.0);
    first.fanout_of = Some(original.id);
    let mut second = task(api, "Fix · Codex", TaskStatus::Running, 3.0);
    second.fanout_of = Some(original.id);
    let mut board = Board::default();
    board.load(vec![original.clone(), first, second.clone()]);
    let original_id = original.id;
    let group = |board: &Board, column: usize| {
        board.columns(one(api), &[])[column]
            .cards
            .iter()
            .find(|card| card.task_id == original_id)
            .cloned()
            .unwrap()
    };
    assert!(!group(&board, 1).can_compare(), "Codex still runs");
    second.status = TaskStatus::Review;
    board.apply(&Event::TaskUpdated(second));
    assert!(group(&board, 1).can_compare());
    // Picked: the original moved to Review.
    original.status = TaskStatus::Review;
    board.apply(&Event::TaskUpdated(original));
    assert!(!group(&board, 3).can_compare());
}

#[test]
fn a_follow_up_field_lasts_while_its_session_is_the_live_newest_one() {
    let api = Ulid::new();
    let mut running = task(api, "running", TaskStatus::Running, 1.0);
    let mut board = Board::default();
    board.load(vec![running.clone()]);
    let first = session(&running, 0, None);
    let mut sessions = vec![first.clone()];
    assert!(board.takes_follow_up(running.id, first.id, &sessions));
    assert!(!board.takes_follow_up(Ulid::new(), first.id, &sessions));

    // A newer run replaces the session the draft was for.
    let second = session(&running, 10, None);
    sessions.push(second.clone());
    assert!(!board.takes_follow_up(running.id, first.id, &sessions));
    assert!(board.takes_follow_up(running.id, second.id, &sessions));

    sessions[1].state = SessionState::Exited;
    assert!(!board.takes_follow_up(running.id, second.id, &sessions));
    sessions[1].state = SessionState::Working;
    running.status = TaskStatus::Review;
    running.updated_at = 1;
    board.apply(&Event::TaskUpdated(running.clone()));
    assert!(!board.takes_follow_up(running.id, second.id, &sessions));
}

#[test]
fn clicks_open_the_newest_session_and_follow_ups_need_a_live_one() {
    let api = Ulid::new();
    let tasks: Vec<Task> = COLUMNS
        .iter()
        .map(|&status| task(api, "t", status, 1.0))
        .collect();
    let mut sessions: Vec<Session> = tasks.iter().map(|t| session(t, 0, None)).collect();
    let mut board = Board::default();
    board.load(tasks.clone());
    let cards = |sessions: &[Session]| -> Vec<Card> {
        board
            .columns(one(api), sessions)
            .into_iter()
            .map(|mut column| column.cards.remove(0))
            .collect()
    };

    let opens: Vec<bool> = cards(&sessions)
        .iter()
        .map(|card| card.opens_session().is_some())
        .collect();
    // A Todo card only gets selected.
    assert_eq!(opens, [false, true, true, true, true]);
    assert_eq!(cards(&sessions)[3].opens_session(), Some(sessions[3].id));
    let follows: Vec<bool> = cards(&sessions)
        .iter()
        .map(|card| card.follow_up_session().is_some())
        .collect();
    assert_eq!(follows, [false, true, true, false, false]);
    assert_eq!(
        cards(&sessions)[2].follow_up_session(),
        Some(sessions[2].id)
    );

    // An exited session takes no input; a card that never ran has none.
    sessions[1].state = SessionState::Exited;
    assert_eq!(cards(&sessions)[1].follow_up_session(), None);
    assert_eq!(cards(&[])[1].follow_up_session(), None);
    assert_eq!(cards(&[])[1].opens_session(), None);
}

#[test]
fn approving_moves_a_review_card_to_the_end_of_done() {
    let api = Ulid::new();
    let (review, done, todo) = (
        task(api, "review", TaskStatus::Review, 1.0),
        task(api, "done", TaskStatus::Done, 4.0),
        task(api, "todo", TaskStatus::Todo, 0.0),
    );
    let mut board = Board::default();
    board.load(vec![review.clone(), done.clone(), todo.clone()]);

    let moves = board.approve_moves(review.id);
    assert_eq!(
        moves,
        [TaskMoveParams {
            task_id: review.id,
            status: TaskStatus::Done,
            position: 5.0,
        }]
    );
    apply_moves(&mut board, &moves);
    assert_eq!(ids(&board.columns(one(api), &[])[4]), [done.id, review.id]);
    // Only Review cards are approved.
    assert!(board.approve_moves(todo.id).is_empty());
    assert!(board.approve_moves(review.id).is_empty());
    assert!(board.approve_moves(Ulid::new()).is_empty());
}

/// A board with Todo a, b, c; Review d, e; Done none (Running / Needs input empty), and one
/// card of another workspace.
fn keyed() -> (Board, Ulid, [Task; 5]) {
    let api = Ulid::new();
    let tasks = [
        task(api, "a", TaskStatus::Todo, 1.0),
        task(api, "b", TaskStatus::Todo, 2.0),
        task(api, "c", TaskStatus::Todo, 3.0),
        task(api, "d", TaskStatus::Review, 1.0),
        task(api, "e", TaskStatus::Review, 2.0),
    ];
    let mut board = Board::default();
    let mut all = tasks.to_vec();
    all.push(task(Ulid::new(), "other", TaskStatus::Todo, 0.0));
    board.load(all);
    (board, api, tasks)
}

#[test]
fn arrows_move_the_selection_inside_a_column_and_across_columns_by_row() {
    let (board, api, [a, b, c, d, e]) = keyed();
    let step = |from: &Task, key| board.select_step(one(api), Some(from.id), key);
    // Within the column; nothing past its ends.
    assert_eq!(step(&a, CardKey::Down), Some(b.id));
    assert_eq!(step(&b, CardKey::Up), Some(a.id));
    assert_eq!(step(&a, CardKey::Up), None);
    assert_eq!(step(&c, CardKey::Down), None);
    assert_eq!(step(&d, CardKey::Down), Some(e.id));
    // Across columns, skipping the empty ones, at the same row or the nearest (last) one.
    assert_eq!(step(&a, CardKey::Right), Some(d.id));
    assert_eq!(step(&b, CardKey::Right), Some(e.id));
    assert_eq!(step(&c, CardKey::Right), Some(e.id));
    assert_eq!(step(&e, CardKey::Left), Some(b.id));
    assert_eq!(step(&d, CardKey::Left), Some(a.id));
    // Edges: Todo has nothing on its left, Done is empty on the right of Review.
    assert_eq!(step(&a, CardKey::Left), None);
    assert_eq!(step(&e, CardKey::Right), None);
    // Only the arrows select.
    for key in [
        CardKey::MoveLeft,
        CardKey::MoveRight,
        CardKey::Open,
        CardKey::Edit,
    ] {
        assert_eq!(step(&a, key), None, "{key:?}");
    }
}

#[test]
fn an_arrow_without_a_selection_on_this_board_picks_the_first_card() {
    let (board, api, [a, ..]) = keyed();
    let other = board.tasks().iter().find(|t| t.title == "other").unwrap();
    for selected in [None, Some(Ulid::new()), Some(other.id)] {
        assert_eq!(
            board.select_step(one(api), selected, CardKey::Down),
            Some(a.id)
        );
    }
    assert_eq!(
        Board::default().select_step(one(api), None, CardKey::Up),
        None
    );
}

#[test]
fn a_card_is_placed_by_column_and_row() {
    let (board, api, [a, b, c, d, e]) = keyed();
    let at = |card: &Task| board.position(one(api), card.id);
    assert_eq!((at(&a), at(&b)), (Some((0, 0)), Some((0, 1))));
    assert_eq!(at(&c).map(|(_, row)| row), Some(2));
    assert_eq!(
        (at(&d).map(|p| p.1), at(&e).map(|p| p.1)),
        (Some(0), Some(1))
    );
    assert!(at(&d).map(|p| p.0) > at(&a).map(|p| p.0));
    assert_eq!(board.position(one(api), Ulid::new()), None);
}

/// The All workspaces board over `web` then `api` (sidebar order), with a card of a workspace
/// that is not listed (archived).
fn all_board() -> (Board, [Project; 2], [Task; 4]) {
    let projects = [
        project(Ulid::new(), "web", Some("codex")),
        project(Ulid::new(), "api", None),
    ];
    let (web, api) = (projects[0].id, projects[1].id);
    let tasks = [
        task(api, "api first", TaskStatus::Todo, 1.0),
        task(web, "web second", TaskStatus::Todo, 2.0),
        task(web, "web first", TaskStatus::Todo, 0.5),
        task(api, "api review", TaskStatus::Review, 1.0),
    ];
    let mut board = Board::default();
    let mut listed = tasks.to_vec();
    listed.push(task(Ulid::new(), "archived", TaskStatus::Todo, 0.0));
    board.load(listed);
    (board, projects, tasks)
}

#[test]
fn the_all_workspaces_board_groups_cards_by_sidebar_order_and_skips_unlisted_ones() {
    let (board, projects, [api_first, web_second, web_first, api_review]) = all_board();
    let all = Scope::all(&projects);
    assert!(all.is_all() && !Scope::workspace(&projects, projects[0].id).is_all());
    let columns = board.columns(all, &[]);
    assert_eq!(
        titles(&columns[0]),
        ["web first", "web second", "api first"],
        "by workspace in sidebar order, then position; the archived one is left out"
    );
    assert_eq!(ids(&columns[3]), [api_review.id]);
    // Each card names its workspace and takes that workspace's default agent.
    let todo = &columns[0].cards;
    assert_eq!(
        (todo[0].project_id, todo[0].agent.as_str()),
        (web_first.project_id, "codex")
    );
    assert_eq!(
        (todo[2].project_id, todo[2].agent.as_str()),
        (api_first.project_id, DEFAULT_AGENT_LABEL)
    );
    assert!(board.has_tasks(all));
    assert!(!board.has_tasks(Scope::all(&[])), "no workspace listed");
    assert!(all.contains(web_second.project_id) && !all.contains(Ulid::new()));
}

#[test]
fn keys_and_targets_on_the_all_workspaces_board_reach_every_workspace() {
    let (board, projects, [api_first, web_second, web_first, api_review]) = all_board();
    let all = Scope::all(&projects);
    let api = Scope::workspace(&projects, api_first.project_id);
    // ↓ walks the column across workspaces; → finds the nearest row of the next column.
    assert_eq!(
        board.select_step(all, Some(web_second.id), CardKey::Down),
        Some(api_first.id)
    );
    assert_eq!(
        board.select_step(all, None, CardKey::Down),
        Some(web_first.id)
    );
    assert_eq!(
        board.select_step(all, Some(web_first.id), CardKey::Right),
        Some(api_review.id)
    );
    // Ctrl+Enter and `a` act on a selected card of any listed workspace.
    assert_eq!(
        board.run_target(Some(web_first.id), all),
        Some(web_first.id)
    );
    assert_eq!(board.run_target(Some(web_first.id), api), None);
    assert_eq!(
        board.approve_target(Some(api_review.id), all),
        Some(api_review.id)
    );
    let archived = board
        .tasks()
        .iter()
        .find(|t| t.title == "archived")
        .unwrap();
    assert_eq!(board.run_target(Some(archived.id), all), None);
    // A running card of another workspace ticks the All board only.
    let sessions = [session(&web_second, 0, None)];
    assert!(board.redraw_due(all, &sessions, 1_000, 2_000));
    assert!(!board.redraw_due(api, &sessions, 1_000, 2_000));
}

#[test]
fn a_drop_on_the_all_workspaces_board_moves_only_its_own_workspace_cards() {
    let (mut board, projects, [api_first, web_second, web_first, _]) = all_board();
    // Dropped right before another workspace's card: the end of its own workspace's cards.
    let moves = board.drop_moves(api_first.id, TaskStatus::Todo, Some(web_first.id));
    assert!(moves.is_empty(), "already the last of its workspace");
    let moves = board.drop_moves(web_first.id, TaskStatus::Todo, Some(api_first.id));
    assert!(moves.iter().all(|m| m.task_id != api_first.id));
    apply_moves(&mut board, &moves);
    assert_eq!(
        titles(&board.columns(Scope::all(&projects), &[])[0]),
        ["web second", "web first", "api first"]
    );
    assert_eq!(board.task(web_second.id).unwrap().position, 2.0);
}

#[test]
fn shift_arrows_drop_the_card_one_column_over_like_a_drag() {
    let api = Ulid::new();
    let (a, b, running) = (
        task(api, "a", TaskStatus::Todo, 1.0),
        task(api, "b", TaskStatus::Todo, 2.0),
        task(api, "r", TaskStatus::Running, 1.0),
    );
    let mut board = Board::default();
    board.load(vec![a.clone(), b.clone(), running.clone()]);

    // Row 0 lands before the card of that row; row 1 (no such card) at the end.
    let to_row = board.shift_moves(a.id, CardKey::MoveRight);
    assert_eq!(
        to_row,
        board.drop_moves(a.id, TaskStatus::Running, Some(running.id))
    );
    assert_eq!(
        to_row,
        [TaskMoveParams {
            task_id: a.id,
            status: TaskStatus::Running,
            position: 0.0,
        }]
    );
    let to_end = board.shift_moves(b.id, CardKey::MoveRight);
    assert_eq!(to_end, board.drop_moves(b.id, TaskStatus::Running, None));
    assert_eq!(to_end[0].position, 2.0);
    apply_moves(&mut board, &to_row);
    let columns = board.columns(one(api), &[]);
    assert_eq!(ids(&columns[0]), [b.id]);
    assert_eq!(ids(&columns[1]), [a.id, running.id]);

    // Back left: before the card of its row in Todo.
    let back = board.shift_moves(a.id, CardKey::MoveLeft);
    apply_moves(&mut board, &back);
    assert_eq!(ids(&board.columns(one(api), &[])[0]), [a.id, b.id]);

    // Only one column at a time, nothing past the first / last column, nothing for other keys
    // or an unknown card.
    assert_eq!(
        board.shift_moves(a.id, CardKey::MoveRight)[0].status,
        TaskStatus::Running
    );
    assert!(board.shift_moves(a.id, CardKey::MoveLeft).is_empty());
    assert!(board.shift_moves(a.id, CardKey::Right).is_empty());
    assert!(
        board
            .shift_moves(Ulid::new(), CardKey::MoveRight)
            .is_empty()
    );
    let mut done = board.task(a.id).cloned().unwrap();
    done.status = TaskStatus::Done;
    done.updated_at += 1;
    board.apply(&Event::TaskUpdated(done));
    assert!(board.shift_moves(a.id, CardKey::MoveRight).is_empty());
}

#[test]
fn enter_shows_a_live_session_else_opens_the_edit_dialog() {
    let api = Ulid::new();
    let todo = task(api, "todo", TaskStatus::Todo, 1.0);
    let running = task(api, "running", TaskStatus::Running, 1.0);
    let review = task(api, "review", TaskStatus::Review, 1.0);
    let idle = task(api, "idle", TaskStatus::Running, 2.0);
    let mut board = Board::default();
    board.load(vec![
        todo.clone(),
        running.clone(),
        review.clone(),
        idle.clone(),
    ]);
    let live = session(&running, 10, None);
    let mut exited = session(&review, 10, Some(20));
    exited.state = SessionState::Exited;
    // A Todo card dragged back keeps its old live session: Enter still edits it.
    let stale = session(&todo, 10, None);
    let sessions = [live.clone(), exited, stale];
    assert_eq!(
        board.card_open(running.id, &sessions),
        Some(CardOpen::Session(live.id))
    );
    assert_eq!(board.card_open(review.id, &sessions), Some(CardOpen::Edit));
    assert_eq!(board.card_open(todo.id, &sessions), Some(CardOpen::Edit));
    assert_eq!(board.card_open(idle.id, &sessions), Some(CardOpen::Edit));
    assert_eq!(board.card_open(Ulid::new(), &sessions), None);
}

#[test]
fn approve_targets_only_a_selected_review_card_of_the_board() {
    let (mine, other) = (Ulid::new(), Ulid::new());
    let review = task(mine, "r", TaskStatus::Review, 1.0);
    let todo = task(mine, "t", TaskStatus::Todo, 2.0);
    let foreign = task(other, "f", TaskStatus::Review, 1.0);
    let mut board = Board::default();
    board.load(vec![review.clone(), todo.clone(), foreign.clone()]);
    assert_eq!(
        board.approve_target(Some(review.id), one(mine)),
        Some(review.id)
    );
    assert_eq!(
        board.approve_target(Some(todo.id), one(mine)),
        None,
        "not in Review"
    );
    assert_eq!(
        board.approve_target(Some(foreign.id), one(mine)),
        None,
        "another workspace"
    );
    assert_eq!(board.approve_target(None, one(mine)), None);
    assert_eq!(
        board.approve_target(Some(Ulid::new()), one(mine)),
        None,
        "unknown card"
    );
}
