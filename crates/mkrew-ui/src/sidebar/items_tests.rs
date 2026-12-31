//! The flat list of the full sidebar (ADR 0152): order, groups and row states.

use std::collections::HashSet;

use super::tests::{project, session};
use super::*;
use crate::run;

fn run_row(name: &str) -> run::Row {
    run::Row {
        name: name.to_owned(),
        state: run::RowState::Stopped,
        session_id: None,
        ports: Vec::new(),
    }
}

/// One word per item, as drawn from top to bottom.
fn drawn(items: &[SidebarItem]) -> Vec<String> {
    items
        .iter()
        .map(|item| match item {
            SidebarItem::WorkspaceHeader(row) => format!("open {}", row.name),
            SidebarItem::Session(row) => format!("session {}", row.title.as_deref().unwrap_or("-")),
            SidebarItem::Runs { count, folded, .. } => format!("runs {count} folded={folded}"),
            SidebarItem::Run { row, .. } => format!("run {}", row.name),
            SidebarItem::Divider => "divider".to_owned(),
            SidebarItem::CollapsedWorkspace(row) => format!("closed {}", row.name),
            SidebarItem::EmptyGroup { count, open } => format!("empty {count} open={open}"),
        })
        .collect()
}

#[test]
fn a_drag_in_one_section_leaves_the_other_workspaces_in_place() {
    // Drawn: a, b, c open; x, y collapsed between them in the saved order.
    let order = ['a', 'x', 'b', 'y', 'c'];
    let moved = |from, to| {
        let places = reordered_within(&order, &['a', 'b', 'c'], from, to);
        assert!(places.iter().map(|p| p.1).eq([1.0, 2.0, 3.0, 4.0, 5.0]));
        places.into_iter().map(|p| p.0).collect::<String>()
    };
    assert_eq!(moved(0, 1), "bxayc");
    assert_eq!(moved(2, 0), "cxayb");
}

fn titled(project: &Project, title: &str, state: SessionState) -> Session {
    Session {
        title: Some(title.to_owned()),
        ..session(project, 1, state)
    }
}

#[test]
fn open_workspaces_come_first_then_collapsed_ones_then_the_empty_line() {
    let (shut, empty, api) = (project("shut"), project("empty"), project("api"));
    let mut sidebar = Sidebar::default();
    sidebar.load(
        vec![shut.clone(), empty.clone(), api.clone()],
        vec![
            titled(&shut, "hidden", SessionState::Idle),
            titled(&api, "shown", SessionState::Idle),
        ],
    );
    sidebar.set_expanded(shut.id, false);
    let placed = || sidebar.place(sidebar.rows(), Some(api.id));
    let none = HashSet::new();

    let items = placed().items(false, |_| Vec::new(), &none);
    assert_eq!(
        drawn(&items),
        [
            "open api",
            "session shown",
            "divider",
            "closed shut",
            "empty 1 open=false"
        ]
    );
    let items = placed().items(true, |_| Vec::new(), &none);
    assert_eq!(
        drawn(&items)[4..],
        ["empty 1 open=true".to_owned(), "closed empty".to_owned()]
    );

    // The keyboard and Alt+1..9 walk the same order.
    let targets = |open| -> Vec<Ulid> {
        (placed().rows(open).iter())
            .filter_map(|row| match row {
                Row::Workspace(row) => Some(row.project_id),
                _ => None,
            })
            .collect()
    };
    assert_eq!(targets(false), [api.id, shut.id]);
    assert_eq!(targets(true), [api.id, shut.id, empty.id]);
    assert_eq!(
        sidebar.shown_workspaces(sidebar.rows(), Some(api.id), true),
        [api.id, shut.id, empty.id]
    );
}

#[test]
fn nothing_below_the_open_workspaces_draws_no_divider() {
    let api = project("api");
    let mut sidebar = Sidebar::default();
    sidebar.load(
        vec![api.clone()],
        vec![titled(&api, "a", SessionState::Idle)],
    );
    let none = HashSet::new();
    let items = sidebar
        .place(sidebar.rows(), None)
        .items(false, |_| Vec::new(), &none);
    assert_eq!(drawn(&items), ["open api", "session a"]);

    // Nor above them, when every workspace is collapsed.
    sidebar.toggle(api.id);
    let items = sidebar
        .place(sidebar.rows(), None)
        .items(false, |_| Vec::new(), &none);
    assert_eq!(drawn(&items), ["closed api"]);
}

#[test]
fn runs_close_their_workspace_and_fold_to_one_row() {
    let (api, web) = (project("api"), project("web"));
    let mut sidebar = Sidebar::default();
    sidebar.load(
        vec![api.clone(), web.clone()],
        vec![
            titled(&api, "a", SessionState::Idle),
            titled(&web, "w", SessionState::Idle),
        ],
    );
    let runs = |id| {
        if id == api.id {
            vec![run_row("BE"), run_row("FE")]
        } else {
            Vec::new()
        }
    };
    let items = |folded: &HashSet<Ulid>| {
        drawn(
            &sidebar
                .place(sidebar.rows(), None)
                .items(false, runs, folded),
        )
    };
    assert_eq!(
        items(&HashSet::new()),
        [
            "open api",
            "session a",
            "runs 2 folded=false",
            "run BE",
            "run FE",
            "open web",
            "session w"
        ]
    );
    assert_eq!(
        items(&HashSet::from([api.id]))[1..4],
        ["session a", "runs 2 folded=true", "open web"]
    );
}

#[test]
fn a_filter_lists_only_matching_sessions_under_their_workspaces() {
    let (api, web) = (project("api"), project("web"));
    let mut sidebar = Sidebar::default();
    sidebar.load(
        vec![api.clone(), web.clone(), project("empty")],
        vec![
            titled(&api, "PONG: busy", SessionState::Working),
            titled(&api, "quiet", SessionState::Idle),
            titled(&web, "other", SessionState::Idle),
        ],
    );
    // A collapsed workspace opens while a filter is on.
    sidebar.set_expanded(api.id, false);
    let items = |sidebar: &Sidebar| {
        let placed = sidebar.place(sidebar.rows(), Some(web.id));
        drawn(&placed.items(false, |_| vec![run_row("BE")], &HashSet::new()))
    };
    sidebar.set_chip(Chip::Working);
    assert_eq!(items(&sidebar), ["open api", "session PONG: busy"]);
    // The key and the workspace name match too.
    sidebar.set_chip(Chip::All);
    sidebar.filter_mut().insert("pong");
    assert_eq!(items(&sidebar), ["open api", "session PONG: busy"]);
    sidebar.filter_mut().clear();
    sidebar.filter_mut().insert("web");
    assert_eq!(items(&sidebar), ["open web", "session other"]);
}

#[test]
fn a_finished_session_needs_you_until_viewed_and_is_done_after() {
    let api = project("api");
    let states = |sidebar: &Sidebar, viewed: &Viewed| -> (usize, Vec<RowStatus>) {
        let view = sidebar.view(viewed);
        let mut chip = 0;
        let mut rows = Vec::new();
        for row in &view.rows {
            match row {
                Row::Workspace(row) => chip = row.needs_you,
                Row::Session(row) => rows.push(row.status()),
                Row::NoSessions { .. } => {}
            }
        }
        (chip, rows)
    };
    let mut sidebar = Sidebar::default();
    let mut viewed = Viewed::default();
    let s = session(&api, 1, SessionState::Working);
    sidebar.load(vec![api], vec![s.clone()]);
    assert_eq!(states(&sidebar, &viewed), (0, vec![RowStatus::Working]));

    // An agent without a `done` hook finishes by going idle.
    let event = Event::SessionState(mkrew_protocol::SessionStateEvent {
        session_id: s.id,
        state: SessionState::Idle,
        source: StateSource::Hook,
        changed_at: 9,
    });
    viewed.apply(&event, sidebar.sessions());
    sidebar.apply(&event);
    assert_eq!(states(&sidebar, &viewed), (1, vec![RowStatus::NeedsYou]));
    viewed.view(&sidebar.sessions()[0].clone());
    assert_eq!(states(&sidebar, &viewed), (0, vec![RowStatus::Done]));
}

#[test]
fn a_question_needs_you_even_after_a_look_and_a_quiet_session_is_idle() {
    let api = project("api");
    let mut viewed = Viewed::default();
    let mut status = |session: Session, look: bool| {
        if look {
            viewed.view(&session);
        }
        let mut sidebar = Sidebar::default();
        sidebar.load(vec![api.clone()], vec![session]);
        let rows = sidebar.view(&viewed).rows;
        rows.iter().find_map(|row| match row {
            Row::Session(row) => Some(row.status()),
            _ => None,
        })
    };
    let asking = session(&api, 1, SessionState::NeedsInput);
    assert_eq!(status(asking, true), Some(RowStatus::NeedsYou));
    let idle = session(&api, 1, SessionState::Idle);
    assert_eq!(status(idle, false), Some(RowStatus::Idle));
    let typing = Session {
        kind: SessionKind::Shell,
        ..session(&api, 1, SessionState::Working)
    };
    assert_eq!(status(typing, false), Some(RowStatus::Idle));
}

#[test]
fn every_item_has_a_key_of_its_own() {
    let (api, web) = (project("api"), project("web"));
    let mut sidebar = Sidebar::default();
    sidebar.load(
        vec![api.clone(), web, project("empty")],
        vec![
            titled(&api, "a", SessionState::Idle),
            titled(&api, "b", SessionState::Idle),
        ],
    );
    let items = sidebar.place(sidebar.rows(), None).items(
        true,
        |_| vec![run_row("BE"), run_row("FE")],
        &HashSet::new(),
    );
    let keys: HashSet<String> = items.iter().map(SidebarItem::key).collect();
    assert_eq!(keys.len(), items.len());
}
