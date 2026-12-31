use super::*;

fn term() -> DockTab {
    DockTab::Terminal {
        project: Ulid::new(),
        tab_id: Ulid::new(),
    }
}

#[test]
fn a_new_window_holds_its_tab_and_shows_it() {
    let mut detached = Detached::new();
    let tab = term();
    let key = detached.open(tab);
    assert_eq!(detached.window_of(&tab), Some(key));
    assert_eq!(detached.active(key), Some(tab));
    assert!(detached.is_detached(&tab));
}

#[test]
fn a_tab_lives_in_one_window_only() {
    let mut detached = Detached::new();
    let (a, b) = (term(), term());
    let first = detached.open(a);
    let second = detached.open(b);
    detached.move_tab(a, Some(second), Some(0));
    assert_eq!(detached.window_of(&a), Some(second));
    assert_eq!(detached.tabs_of(second), vec![a, b]);
    assert!(
        detached.window(first).is_none(),
        "the emptied window is dropped"
    );
}

#[test]
fn moving_inserts_at_the_index_and_selects_the_tab() {
    let mut detached = Detached::new();
    let (a, b, c) = (term(), term(), term());
    let key = detached.open(a);
    detached.move_tab(b, Some(key), None);
    detached.move_tab(c, Some(key), Some(1));
    assert_eq!(detached.tabs_of(key), vec![a, c, b]);
    assert_eq!(detached.active(key), Some(c));
}

#[test]
fn moving_to_main_forgets_the_tab_and_reports_the_emptied_window() {
    let mut detached = Detached::new();
    let a = term();
    let key = detached.open(a);
    assert_eq!(detached.move_tab(a, None, None), Some(key));
    assert_eq!(detached.window_of(&a), None);
}

#[test]
fn the_active_tab_passes_right_then_left_when_it_leaves() {
    let mut detached = Detached::new();
    let (a, b, c) = (term(), term(), term());
    let key = detached.open(a);
    detached.move_tab(b, Some(key), None);
    detached.move_tab(c, Some(key), None);
    assert!(detached.select(key, 1));
    detached.move_tab(b, None, None);
    assert_eq!(detached.active(key), Some(c));
    detached.move_tab(c, None, None);
    assert_eq!(detached.active(key), Some(a));
}

#[test]
fn reorder_and_cycle_stay_inside_the_window() {
    let mut detached = Detached::new();
    let (a, b, c) = (term(), term(), term());
    let key = detached.open(a);
    detached.move_tab(b, Some(key), None);
    detached.move_tab(c, Some(key), None);
    detached.move_within(key, 2, 0);
    assert_eq!(detached.tabs_of(key), vec![c, a, b]);
    assert!(detached.select(key, 2));
    detached.cycle(key, true);
    assert_eq!(detached.active(key), Some(c), "wraps to the first");
    detached.cycle(key, false);
    assert_eq!(detached.active(key), Some(b), "wraps to the last");
    assert!(!detached.select(key, 9));
}

#[test]
fn prune_keeps_tabs_of_unloaded_workspaces() {
    let mut detached = Detached::new();
    let (gone, unknown, kept) = (term(), term(), term());
    let key = detached.open(gone);
    detached.move_tab(unknown, Some(key), None);
    let other = detached.open(kept);
    assert_eq!(detached.tab_count(), 3);
    let emptied = detached.prune(|tab| match *tab {
        t if t == gone => Keep::No,
        t if t == unknown => Keep::Unknown,
        _ => Keep::Yes,
    });
    assert!(emptied.is_empty());
    assert_eq!(detached.tab_count(), 2, "a window that stays lost a tab");
    assert_eq!(detached.tabs_of(key), vec![unknown]);
    assert_eq!(detached.tabs_of(other), vec![kept]);
    let emptied = detached.prune(|_| Keep::No);
    assert_eq!(emptied.len(), 2);
    assert!(detached.windows().is_empty());
}

#[test]
fn hidden_windows_show_no_tab() {
    let mut detached = Detached::new();
    let (a, b) = (term(), term());
    detached.open(a);
    let two = detached.open(b);
    detached.set_visible(two, false);
    assert_eq!(detached.visible_tabs(), vec![a]);
    detached.set_visible(two, true);
    assert_eq!(detached.visible_tabs(), vec![a, b]);
}

#[test]
fn removing_a_window_returns_its_tabs_in_order() {
    let mut detached = Detached::new();
    let (a, b) = (term(), term());
    let key = detached.open(a);
    detached.move_tab(b, Some(key), None);
    assert_eq!(detached.remove_window(key), vec![a, b]);
    assert!(detached.window(key).is_none());
}

#[test]
fn window_keys_are_never_reused() {
    let mut detached = Detached::new();
    let a = term();
    let first = detached.open(a);
    detached.move_tab(a, None, None);
    let second = detached.open(a);
    assert_ne!(first, second);
}

#[test]
fn moving_onto_its_own_single_tab_window_keeps_it() {
    let mut detached = Detached::new();
    let a = term();
    let key = detached.open(a);
    assert_eq!(detached.move_tab(a, Some(key), None), None);
    assert_eq!(detached.tabs_of(key), vec![a]);
    assert_eq!(detached.active(key), Some(a));
}

#[test]
fn moving_onto_its_own_window_reorders_and_selects_it() {
    let mut detached = Detached::new();
    let (a, b, c) = (term(), term(), term());
    let key = detached.open(a);
    detached.move_tab(b, Some(key), None);
    detached.move_tab(c, Some(key), None);
    assert_eq!(detached.move_tab(a, Some(key), Some(2)), None);
    assert_eq!(detached.tabs_of(key), vec![b, c, a]);
    assert_eq!(detached.active(key), Some(a));
}

#[test]
fn moving_to_an_unknown_window_changes_nothing() {
    let mut detached = Detached::new();
    let (a, b) = (term(), term());
    let key = detached.open(a);
    assert_eq!(detached.move_tab(a, Some(WindowKey(99)), None), None);
    assert_eq!(detached.tabs_of(key), vec![a]);
    assert_eq!(detached.move_tab(b, Some(WindowKey(99)), None), None);
    assert_eq!(detached.window_of(&b), None);
    assert_eq!(detached.windows().len(), 1);
}

#[test]
fn open_takes_the_tab_from_its_window() {
    let mut detached = Detached::new();
    let (a, b) = (term(), term());
    let first = detached.open(a);
    detached.move_tab(b, Some(first), None);
    let second = detached.open(b);
    assert_eq!(detached.tabs_of(first), vec![a]);
    assert_eq!(detached.window_of(&b), Some(second));
    let third = detached.open(a);
    assert!(
        detached.window(first).is_none(),
        "the emptied window is dropped"
    );
    assert_eq!(detached.window_of(&a), Some(third));
}

#[test]
fn move_within_keeps_the_shown_tab_selected() {
    let mut detached = Detached::new();
    let (a, b, c) = (term(), term(), term());
    let key = detached.open(a);
    detached.move_tab(b, Some(key), None);
    detached.move_tab(c, Some(key), None);
    assert!(detached.select(key, 1));
    detached.move_within(key, 0, 2);
    assert_eq!(detached.tabs_of(key), vec![b, c, a]);
    assert_eq!(detached.active(key), Some(b));
}

#[test]
fn detached_commands_are_an_explicit_list() {
    use crate::keymap::Command;
    use crate::split::{Direction, Preset};
    for command in [
        Command::NextTab,
        Command::PreviousTab,
        Command::Tab(3),
        Command::CloseTab,
        Command::MoveTabLeft,
        Command::MoveTabRight,
        Command::SplitRight,
        Command::SplitDown,
        Command::SplitAgent,
        Command::SplitShell,
        Command::SplitBrowser,
        Command::BrowserAddress,
        Command::BrowserBack,
        Command::BrowserForward,
        Command::BrowserReload,
        Command::BrowserOpenExternal,
        Command::DbNewConnection,
        Command::DbWrite,
        Command::DbRevert,
        Command::DbExecute,
        Command::DbExecuteLine,
        Command::DbStop,
        Command::DbFilter,
        Command::DbRefresh,
        Command::DbShowBrowse,
        Command::DbShowExecute,
        Command::MeetingOpen,
        Command::MeetingToggle,
        Command::MeetingStamp,
        Command::MeetingKeywords,
        Command::MeetingFloat,
        Command::ReviewOpen,
        Command::ReviewScan,
        Command::ReviewAssess,
        Command::ReviewApply,
        Command::ReviewCopy,
        Command::ReviewApplied,
        Command::ReviewDismiss,
        Command::ReviewDeleteAnswer,
        Command::ReviewProjects,
        Command::ReviewClear,
        Command::E2eOpen,
        Command::E2eSmoke,
        Command::E2eRerunFailed,
        Command::E2eStop,
        Command::ToolsOpen,
        Command::ToolsCopy,
        Command::Layout(Preset::Grid),
        Command::EqualizePanes,
        Command::Focus(Direction::Left),
        Command::Resize(Direction::Up),
        Command::ZoomPane,
        Command::ClosePane,
        Command::RenamePane,
        Command::RenameTab,
        Command::OpenComposer,
        Command::ToggleChat,
        Command::CommandPalette,
        Command::ContextMenu,
        Command::ToggleFullScreen,
        Command::MoveTabToNewWindow,
        Command::PrNextHunk,
        Command::PrPreviousHunk,
        Command::PrToggleViewed,
        Command::PrToggleDiffMode,
        Command::PrToggleWrap,
        Command::PrNextThread,
        Command::PrComment,
        Command::PrSubmit,
        Command::PrMerge,
        Command::PrCheckout,
        Command::PrRemoveWorktree,
        Command::PrPreviousThread,
        Command::PrReply,
        Command::PrResolve,
        Command::PrReopen,
        Command::PrDraftAdd,
        Command::PrDraftSend,
        Command::PrDraftContinue,
        Command::PrOpenBrowser,
        Command::PrDraftDiscard,
        Command::PrUnlock,
        Command::PrRefresh,
        Command::PrSinceReview,
        Command::PrOverview,
        Command::PrFiles,
        Command::PrCommits,
        Command::PrShowDiff,
        Command::PrShowAllChanges,
        Command::PrDraftPlace,
        Command::PrFoldThread,
    ] {
        assert!(handles(command), "{command:?}");
    }
    for command in [
        Command::NewShellTab,
        Command::ShowBoard,
        Command::ShowPullRequests,
        Command::ConnectForge,
        Command::ToggleSidebar,
        Command::Workspace(1),
        Command::SaveFile,
        Command::VoiceInput,
        Command::NextInbox,
    ] {
        assert!(!handles(command), "{command:?}");
    }
}

fn saved(tabs: Vec<DockTab>) -> SavedWindow {
    SavedWindow {
        bounds: SavedBounds {
            x: 1920.0,
            y: 80.0,
            width: 1100.0,
            height: 760.0,
        },
        maximized: false,
        fullscreen: false,
        tabs,
        active: 0,
    }
}

#[test]
fn windows_round_trip() {
    let layout = only(vec![saved(vec![term(), term()])]);
    let json = to_json(&layout);
    assert!(json.contains("\"version\":2"), "{json}");
    assert!(json.contains("\"terminal\""), "{json}");
    assert_eq!(from_json(&json), Ok(layout));
}

/// A layout with detached windows only.
fn only(windows: Vec<SavedWindow>) -> Layout {
    Layout {
        windows,
        ..Layout::default()
    }
}

#[test]
fn unknown_version_and_broken_files_are_errors() {
    assert!(from_json(r#"{"version":3,"windows":[]}"#).is_err());
    assert!(from_json("not json").is_err());
    assert!(from_json("").is_err());
}

#[test]
fn unknown_tab_kinds_are_skipped_and_empty_windows_dropped() {
    let project = Ulid::new();
    let tab_id = Ulid::new();
    let json = format!(
        r#"{{"version":1,"windows":[
            {{"bounds":{{"x":0,"y":0,"width":800,"height":600}},"maximized":true,
              "tabs":[{{"file":{{"project":"{project}","path":"a.rs"}}}},
                      {{"terminal":{{"project":"{project}","tab_id":"{tab_id}"}}}}],"active":1}},
            {{"bounds":{{"x":0,"y":0,"width":800,"height":600}},"maximized":false,
              "tabs":[{{"file":{{"project":"{project}","path":"b.rs"}}}}],"active":0}}]}}"#
    );
    let windows = from_json(&json).unwrap().windows;
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].tabs, vec![DockTab::Terminal { project, tab_id }]);
    assert_eq!(windows[0].active, 0, "re-based onto the kept tabs");
    assert!(windows[0].maximized);
    assert!(!windows[0].fullscreen, "an older file has no such key");
}

#[test]
fn save_writes_through_a_temp_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(WINDOWS_FILE);
    let layout = only(vec![saved(vec![term()])]);
    save(&path, &layout).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(from_json(&text), Ok(layout));
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(names.len(), 1, "no temp file left: {names:?}");
}

#[test]
fn a_machine_window_has_its_own_file() {
    assert_eq!(windows_file(None), "windows.json");
    let file = windows_file(Some("machine:box"));
    assert!(
        file.starts_with("windows-") && file.ends_with(".json"),
        "{file}"
    );
    assert_ne!(file, windows_file(Some("machine:other")));
}

#[test]
fn restore_rebuilds_windows_and_skips_duplicates() {
    let (a, b) = (term(), term());
    let mut detached = Detached::new();
    let keys = detached.restore(&[
        SavedWindow {
            active: 1,
            ..saved(vec![a, b])
        },
        saved(vec![a]),
    ]);
    assert_eq!(
        keys.len(),
        1,
        "a tab already restored is not restored twice"
    );
    assert_eq!(detached.tabs_of(keys[0]), vec![a, b]);
    assert_eq!(detached.active(keys[0]), Some(b));
}

#[test]
fn from_json_drops_repeated_tabs() {
    let (a, b) = (term(), term());
    let json = to_json(&only(vec![SavedWindow {
        active: 2,
        ..saved(vec![a, b, a])
    }]));
    let windows = from_json(&json).unwrap().windows;
    assert_eq!(windows[0].tabs, vec![a, b]);
    assert_eq!(windows[0].active, 0, "shown tab a");
}

#[test]
fn restore_skips_a_repeated_tab() {
    let (a, b) = (term(), term());
    let mut detached = Detached::new();
    let keys = detached.restore(&[SavedWindow {
        active: 1,
        ..saved(vec![a, b, a])
    }]);
    assert_eq!(detached.tabs_of(keys[0]), vec![a, b]);
    assert_eq!(detached.active(keys[0]), Some(b));
}

#[test]
fn restore_shows_the_saved_tab_when_an_earlier_one_is_skipped() {
    let (a, b, c) = (term(), term(), term());
    let mut detached = Detached::new();
    let keys = detached.restore(&[
        saved(vec![a]),
        SavedWindow {
            active: 2,
            ..saved(vec![a, b, c])
        },
    ]);
    assert_eq!(detached.tabs_of(keys[1]), vec![b, c]);
    assert_eq!(detached.active(keys[1]), Some(c));
}

#[test]
fn keeping_drops_gone_tabs_and_follows_the_shown_one() {
    let (a, b, c) = (term(), term(), term());
    let window = SavedWindow {
        active: 2,
        ..saved(vec![a, b, c])
    };
    let kept = window.clone().keeping(|tab| *tab != a);
    assert_eq!(kept.tabs, vec![b, c]);
    assert_eq!(kept.active, 1, "c is still shown");
    let kept = window.keeping(|tab| *tab != c);
    assert_eq!(kept.tabs, vec![a, b]);
    assert_eq!(kept.active, 0, "the shown tab is gone: the first one");
}

#[test]
fn a_workspace_that_did_not_answer_stays_waiting() {
    let (a, b) = (term(), term());
    let window = saved(vec![a, b]);
    let (pa, pb) = (a.project(), b.project());
    assert_eq!(
        waiting_projects(std::slice::from_ref(&window), |_| false),
        HashSet::from([pa, pb])
    );
    assert_eq!(
        waiting_projects(std::slice::from_ref(&window), |project| project == pa),
        HashSet::from([pb]),
        "a failed tab.list leaves its workspace waiting"
    );
    assert!(waiting_projects(&[window], |_| true).is_empty());
}

#[test]
fn merging_keeps_live_and_pending_windows_without_repeating_a_tab() {
    let (a, b, c) = (term(), term(), term());
    let live = saved(vec![a]);
    let pending = [saved(vec![a, b]), saved(vec![a]), saved(vec![c])];
    let merged = merge_saved(vec![live.clone()], &pending);
    assert_eq!(merged.len(), 3);
    assert_eq!(merged[0], live);
    assert_eq!(merged[1].tabs, vec![b], "the live window wins a shared tab");
    assert_eq!(merged[2].tabs, vec![c]);
}

#[test]
fn a_failed_open_sends_the_tab_back_to_its_window_if_open_else_nowhere() {
    let mut detached = Detached::new();
    let key = detached.open(term());
    let space = HostId::Space(SpaceKey(0));
    assert_eq!(detached.still_open(space), Some(space));
    assert_eq!(
        detached.still_open(HostId::Detached(key)),
        Some(HostId::Detached(key))
    );
    detached.remove_window(key);
    assert_eq!(detached.still_open(HostId::Detached(key)), None);
}

#[test]
fn toasts_go_to_the_first_shown_window_in_activation_order() {
    let (one, two) = (WindowKey(1), WindowKey(2));
    let space = HostId::Space(SpaceKey(0));
    let order = [HostId::Detached(one), space, HostId::Detached(two)];
    let shown = |hidden: HostId| move |host: HostId| host != hidden;
    assert_eq!(
        toast_host(&order, shown(space), space),
        HostId::Detached(one)
    );
    assert_eq!(
        toast_host(&order, shown(HostId::Detached(one)), space),
        space,
        "a minimized window draws nothing"
    );
    let other = HostId::Space(SpaceKey(4));
    assert_eq!(
        toast_host(&order, |_| false, other),
        other,
        "nothing shown: the fallback"
    );
    assert_eq!(toast_host(&[], |_| true, space), space);
}

#[test]
fn a_window_closed_in_full_screen_comes_back_in_full_screen() {
    let layout = only(vec![SavedWindow {
        fullscreen: true,
        ..saved(vec![term()])
    }]);
    let json = to_json(&layout);
    assert!(json.contains("\"fullscreen\":true"), "{json}");
    assert_eq!(from_json(&json), Ok(layout));
}

fn frame() -> SavedFrame {
    SavedFrame {
        bounds: SavedBounds {
            x: 40.0,
            y: 30.0,
            width: 1300.0,
            height: 800.0,
        },
        maximized: false,
        fullscreen: true,
    }
}

#[test]
fn the_legacy_main_frame_reads_from_its_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(main_file(None));
    std::fs::write(&path, serde_json::to_string(&frame()).unwrap()).unwrap();
    assert_eq!(load_frame(&path), Some(frame()));
}

#[test]
fn a_missing_broken_or_impossible_frame_is_no_frame() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(load_frame(&dir.path().join("none.json")), None);
    assert_eq!(SavedFrame::parse("not json"), None);
    assert_eq!(SavedFrame::parse(""), None);
    let zero = r#"{"bounds":{"x":0,"y":0,"width":0,"height":600}}"#;
    assert_eq!(SavedFrame::parse(zero), None);
    let negative = r#"{"bounds":{"x":0,"y":0,"width":800,"height":-5}}"#;
    assert_eq!(SavedFrame::parse(negative), None);
    let plain = r#"{"bounds":{"x":0,"y":0,"width":800,"height":600}}"#;
    let parsed = SavedFrame::parse(plain).unwrap();
    assert!(
        !parsed.maximized && !parsed.fullscreen,
        "flags default to false"
    );
}

fn space(workspace: Ulid) -> SavedSpace {
    SavedSpace {
        workspace,
        bounds: SavedBounds {
            x: 10.0,
            y: 20.0,
            width: 1400.0,
            height: 900.0,
        },
        maximized: true,
        fullscreen: false,
    }
}

#[test]
fn a_version_2_layout_round_trips() {
    let layout = Layout {
        spaces: vec![space(Ulid::new()), space(Ulid::new())],
        windows: vec![saved(vec![term()])],
        ..Layout::default()
    };
    let json = to_json(&layout);
    assert!(json.contains("\"version\":2"), "{json}");
    assert_eq!(from_json(&json), Ok(layout));
}

#[test]
fn a_version_1_file_reads_as_windows_without_spaces() {
    let tab = term();
    let v1 = format!(
        r#"{{"version":1,"windows":[{{"bounds":{{"x":1,"y":2,"width":300,"height":200}},"tabs":[{}],"active":0}}]}}"#,
        serde_json::to_string(&tab).unwrap()
    );
    let layout = from_json(&v1).unwrap();
    assert!(layout.spaces.is_empty());
    assert_eq!(layout.windows[0].tabs, vec![tab]);
}

#[test]
fn unknown_fields_of_a_saved_space_are_ignored() {
    let w = Ulid::new();
    let text = format!(
        r#"{{"version":2,"spaces":[{{"workspace":"{w}","bounds":{{"x":0,"y":0,"width":800,"height":600}},"zoom":2}}],"windows":[],"later":true}}"#
    );
    assert_eq!(from_json(&text).unwrap().spaces[0].workspace, w);
}

#[test]
fn load_layout_takes_the_legacy_main_frame_when_spaces_are_missing() {
    let dir = tempfile::tempdir().unwrap();
    let windows = dir.path().join(WINDOWS_FILE);
    let legacy = dir.path().join(main_file(None));
    assert_eq!(
        load_layout(&windows, &legacy),
        Layout::default(),
        "nothing saved yet"
    );
    std::fs::write(&legacy, serde_json::to_string(&frame()).unwrap()).unwrap();
    let layout = load_layout(&windows, &legacy);
    assert_eq!(layout.spaces.len(), 1);
    assert_eq!(layout.spaces[0].workspace, Ulid::nil());
    assert_eq!(layout.spaces[0].bounds, frame().bounds);
    assert!(layout.spaces[0].fullscreen);
    std::fs::write(&windows, "not json").unwrap();
    assert_eq!(
        load_layout(&windows, &legacy).spaces.len(),
        1,
        "a bad file keeps the frame"
    );
    let saved = Layout {
        spaces: vec![space(Ulid::new())],
        ..Layout::default()
    };
    save(&windows, &saved).unwrap();
    assert_eq!(
        load_layout(&windows, &legacy),
        saved,
        "version 2 wins over the legacy frame"
    );
}

#[test]
fn the_floating_transcript_keeps_its_place() {
    let float = crate::meeting_float::SavedFloat {
        bounds: SavedBounds {
            x: 10.,
            y: 20.,
            width: 420.,
            height: 320.,
        },
        language: crate::meeting_float::Language::Translation,
    };
    let layout = Layout {
        meeting_float: Some(float),
        ..Layout::default()
    };
    assert_eq!(from_json(&to_json(&layout)), Ok(layout));
    let old = from_json(r#"{"version":2,"spaces":[],"windows":[]}"#).unwrap();
    assert_eq!(old.meeting_float, None);
}

#[test]
fn a_broken_float_does_not_lose_the_other_windows() {
    let text = r#"{"version":2,"windows":[],"meeting_float":{"language":"klingon"},
        "spaces":[{"workspace":"00000000000000000000000000",
                   "bounds":{"x":0,"y":0,"width":800,"height":600}}]}"#;
    let layout = from_json(text).unwrap();
    assert_eq!(layout.spaces.len(), 1);
    assert_eq!(layout.meeting_float, None);
}

#[test]
fn spaces_keep_their_order() {
    let [a, b] = [Ulid::new(), Ulid::new()];
    let layout = Layout {
        spaces: vec![space(a), space(b)],
        ..Layout::default()
    };
    let back = from_json(&to_json(&layout)).unwrap();
    assert_eq!(back.spaces.last().map(|s| s.workspace), Some(b));
}

#[test]
fn the_main_file_is_per_instance() {
    assert_eq!(main_file(None), "main-window.json");
    let a = main_file(Some("machine:a"));
    assert!(a.starts_with("main-window-") && a.ends_with(".json"), "{a}");
    assert_ne!(a, main_file(Some("machine:b")));
}
