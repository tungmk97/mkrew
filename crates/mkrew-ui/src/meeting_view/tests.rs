use std::time::{Duration, Instant};

use super::*;

fn segment(seq: u32, start_ms: i64, text: &str) -> Segment {
    Segment {
        seq,
        kind: SegmentKind::Speech,
        source: MeetingSource::Client,
        speaker: Some("1".into()),
        start_ms,
        end_ms: start_ms + 500,
        text: text.into(),
        translation: None,
    }
}

fn update(rev: u64, segments: Vec<Segment>) -> MeetingUpdate {
    MeetingUpdate {
        id: Ulid::nil(),
        rev,
        segments,
        pending: Vec::new(),
    }
}

fn texts(t: &Transcript) -> Vec<&str> {
    t.rows().iter().map(|s| s.text.as_str()).collect()
}

/// A transcript that was read once and holds `rows`.
fn read(rows: Vec<Segment>) -> Transcript {
    let mut t = Transcript::default();
    let serial = t.start_load();
    assert!(t.loaded(serial, rows));
    t
}

#[test]
fn rows_stay_in_spoken_order_and_a_known_row_is_replaced() {
    let mut t = read(vec![segment(0, 0, "a"), segment(1, 2_000, "c")]);
    let added = t.apply(update(1, vec![segment(2, 1_000, "b")]));
    // The row after the new one may lose or gain its name line.
    assert_eq!(
        added.changes,
        [
            RowChange::Splice {
                range: 1..1,
                count: 1
            },
            RowChange::Remeasure(2)
        ]
    );
    let changed = t.apply(update(2, vec![segment(2, 1_000, "b!")]));
    assert_eq!(
        changed.changes,
        [RowChange::Remeasure(1), RowChange::Remeasure(2)]
    );
    // The last row has none after it.
    let last = t.apply(update(3, vec![segment(1, 2_000, "c!")]));
    assert_eq!(last.changes, [RowChange::Remeasure(2)]);
    let appended = t.apply(update(4, vec![segment(3, 3_000, "d")]));
    assert_eq!(
        appended.changes,
        [RowChange::Splice {
            range: 3..3,
            count: 1
        }]
    );
    assert_eq!(texts(&t), ["a", "b!", "c!", "d"]);
}

#[test]
fn a_missing_update_is_a_gap() {
    let mut t = read(Vec::new());
    assert!(
        !t.apply(update(7, Vec::new())).gap,
        "the first one seen starts the count"
    );
    assert!(!t.apply(update(8, Vec::new())).gap);
    assert!(t.apply(update(10, Vec::new())).gap);
}

#[test]
fn an_update_during_a_load_is_kept() {
    let mut t = Transcript::default();
    let serial = t.start_load();
    t.apply(update(
        1,
        vec![segment(1, 1_000, "new"), segment(0, 0, "a, longer")],
    ));
    // The answer was read before that update.
    assert!(t.loaded(serial, vec![segment(0, 0, "a")]));
    assert_eq!(texts(&t), ["a, longer", "new"]);
    // It was replayed once: the next load does not bring it back.
    let serial = t.start_load();
    assert!(t.loaded(serial, vec![segment(0, 0, "z")]));
    assert_eq!(texts(&t), ["z"]);
}

#[test]
fn only_the_newest_of_two_loads_counts() {
    for older_first in [true, false] {
        let mut t = Transcript::default();
        let older = t.start_load();
        t.apply(update(1, vec![segment(1, 1_000, "between")]));
        let newer = t.start_load();
        if older_first {
            assert!(!t.loaded(older, vec![segment(0, 0, "old")]));
            t.load_failed(older);
            t.apply(update(2, vec![segment(2, 2_000, "after")]));
        }
        assert!(t.loaded(newer, vec![segment(0, 0, "a")]));
        if !older_first {
            assert!(!t.loaded(older, vec![segment(0, 0, "old")]));
            t.apply(update(2, vec![segment(2, 2_000, "after")]));
        }
        assert_eq!(texts(&t), ["a", "between", "after"], "{older_first}");
    }
}

#[test]
fn a_failed_load_stops_the_waiting() {
    let mut t = Transcript::default();
    let failed = t.start_load();
    t.load_failed(failed);
    t.apply(update(1, vec![segment(0, 0, "not collected")]));
    let serial = t.start_load();
    assert!(t.loaded(serial, Vec::new()));
    assert!(t.rows().is_empty());
}

#[test]
fn rows_from_before_a_gap_do_not_undo_the_next_answer() {
    let mut t = Transcript::default();
    t.start_load();
    t.apply(update(1, vec![segment(0, 0, "short")]));
    // Update 2, with the longer text, is lost.
    assert!(t.apply(update(3, Vec::new())).gap);
    let serial = t.start_load();
    assert!(t.loaded(serial, vec![segment(0, 0, "short and long")]));
    assert_eq!(texts(&t), ["short and long"]);
}

#[test]
fn rows_from_before_a_reconnect_do_not_undo_the_next_answer() {
    let mut t = Transcript::default();
    t.start_load();
    t.apply(update(1, vec![segment(0, 0, "short")]));
    t.settle();
    let serial = t.start_load();
    assert!(t.loaded(serial, vec![segment(0, 0, "short and long")]));
    assert_eq!(texts(&t), ["short and long"]);
}

#[test]
fn a_gap_is_reported_again_after_its_load_failed() {
    let mut t = read(Vec::new());
    t.apply(update(1, Vec::new()));
    assert!(t.apply(update(3, Vec::new())).gap);
    let failed = t.start_load();
    assert!(!t.apply(update(4, Vec::new())).gap, "a load is out");
    assert!(t.apply(update(6, Vec::new())).gap, "a new gap");
    assert!(
        t.apply(update(7, Vec::new())).gap,
        "the load out is older than that gap"
    );
    t.load_failed(failed);
    assert!(t.apply(update(8, Vec::new())).gap);
    assert!(t.apply(update(9, Vec::new())).gap, "until a load answers");
    let serial = t.start_load();
    assert!(!t.apply(update(10, Vec::new())).gap);
    assert!(t.loaded(serial, Vec::new()));
    assert!(!t.apply(update(11, Vec::new())).gap);
}

#[test]
fn a_load_from_before_a_gap_does_not_fill_it() {
    let mut t = Transcript::default();
    let older = t.start_load();
    t.apply(update(4, Vec::new()));
    assert!(t.apply(update(6, Vec::new())).gap);
    assert!(t.loaded(older, Vec::new()));
    assert!(t.apply(update(7, Vec::new())).gap);
}

#[test]
fn a_gap_is_not_forgotten_by_settle() {
    let mut t = read(Vec::new());
    t.apply(update(1, Vec::new()));
    t.apply(update(3, Vec::new()));
    t.settle();
    let failed = t.start_load();
    assert!(!t.apply(update(1, Vec::new())).gap, "a load is out");
    t.load_failed(failed);
    assert!(t.apply(update(2, Vec::new())).gap);
}

#[test]
fn the_levels_go_with_the_meeting() {
    let now = Instant::now();
    let loud = MeetingLevel {
        client: 0.5,
        me: 0.5,
    };
    let silent = MeetingLevel {
        client: 0.0,
        me: 0.0,
    };
    let status = |live| MeetingStatus { live };
    let mut other = live_meeting();
    other.meeting.id = Ulid::from_parts(1, 1);
    let mut live = LiveState::default();
    live.status(status(Some(live_meeting())), now);
    live.level(loud, now);
    live.status(status(Some(live_meeting())), now);
    assert_eq!(live.levels(), loud, "the same meeting");
    live.status(status(Some(other)), now);
    assert_eq!(live.levels(), silent, "another meeting");
    live.level(loud, now);
    live.status(status(None), now);
    assert_eq!(live.levels(), silent, "ended");
}

#[test]
fn a_length_runs_while_live_and_stops_at_the_end() {
    let mut meeting = live_meeting().meeting;
    meeting.started_at = 1_000;
    assert_eq!(length_ms(&meeting, 5_000), 4_000);
    meeting.state = MeetingState::Ended;
    meeting.ended_at = Some(3_000);
    assert_eq!(length_ms(&meeting, 5_000), 2_000);
    meeting.state = MeetingState::Interrupted;
    meeting.ended_at = None;
    assert_eq!(length_ms(&meeting, 5_000), 0);
}

fn said(seq: u32, start_ms: i64, speaker: &str) -> Segment {
    Segment {
        speaker: Some(speaker.into()),
        ..segment(seq, start_ms, "x")
    }
}

fn heads(t: &Transcript) -> Vec<bool> {
    (0..t.rows().len()).map(|ix| t.row_head(ix)).collect()
}

#[test]
fn a_name_line_shows_for_a_new_speaker_after_a_mark_and_in_a_new_minute() {
    let mut me = said(2, 2_000, "1");
    me.source = MeetingSource::Me;
    let mut mark = said(4, 4_000, "1");
    mark.kind = SegmentKind::Gap;
    let t = read(vec![
        said(0, 0, "1"),
        said(1, 1_000, "2"),
        me,
        said(3, 3_000, "1"),
        mark,
        said(5, 5_000, "1"),
    ]);
    assert_eq!(heads(&t)[..4], [true; 4]);
    assert!(t.row_head(5), "after a mark");

    // By the clock minute of the row above, not by the time that passed.
    let t = read(
        [0, 40_000, 59_999, 60_000, 119_999, 120_000, 150_000]
            .into_iter()
            .zip(0..)
            .map(|(at, seq)| said(seq, at, "1"))
            .collect(),
    );
    assert_eq!(heads(&t), [true, false, false, true, false, true, false]);
}

#[test]
fn an_insert_between_two_rows_of_one_speaker_splits_them() {
    let mut t = read(vec![said(0, 0, "1"), said(1, 2_000, "1")]);
    assert_eq!(heads(&t), [true, false]);
    t.apply(update(1, vec![said(2, 1_000, "2")]));
    assert_eq!(heads(&t), [true, true, true]);
}

fn open(source: MeetingSource, start_ms: i64, row: Option<u32>) -> PendingText {
    PendingText {
        source,
        speaker: Some("1".into()),
        text: "…".into(),
        start_ms,
        row,
    }
}

fn pending(rev: u64, segments: Vec<Segment>, pending: Vec<PendingText>) -> MeetingUpdate {
    MeetingUpdate {
        pending,
        ..update(rev, segments)
    }
}

fn starts(t: &Transcript, slot: usize) -> Vec<i64> {
    t.before(slot).map(|p| p.start_ms).collect()
}

#[test]
fn unfinished_text_stands_where_its_row_will_be() {
    let (client, me) = (MeetingSource::Client, MeetingSource::Me);
    let mut t = read(vec![said(0, 1_000, "1"), said(1, 5_000, "1")]);
    // Said before the second row, and one that runs on: both in the order they started.
    t.apply(pending(
        1,
        Vec::new(),
        vec![open(client, 7_000, None), open(me, 3_000, None)],
    ));
    assert_eq!(starts(&t, 1), [3_000]);
    assert_eq!(starts(&t, 2), [7_000]);
    // The row under another one's words names its speaker again.
    assert!(t.pending_head(1, 0) && t.row_head(1));
    // The same speaker in the same minute needs no name, a new minute does.
    assert!(!t.pending_head(2, 0));
    t.apply(pending(2, Vec::new(), vec![open(client, 60_000, None)]));
    assert!(t.pending_head(2, 0));
    // Words that continue a row stand in it, not on their own.
    t.apply(pending(3, Vec::new(), vec![open(client, 5_500, Some(0))]));
    assert_eq!(t.continuing(0).map(|p| p.start_ms), Some(5_500));
    assert!(starts(&t, 1).is_empty() && starts(&t, 2).is_empty());
    assert!(!t.row_head(1));
    // A row that is not there: on its own.
    t.apply(pending(4, Vec::new(), vec![open(client, 9_000, Some(7))]));
    assert_eq!(starts(&t, 2), [9_000]);
}

#[test]
fn the_rows_that_held_or_hold_unfinished_words_are_measured_again() {
    let client = MeetingSource::Client;
    let mut t = read(vec![said(0, 1_000, "1"), said(1, 5_000, "1")]);
    let applied = t.apply(pending(1, Vec::new(), vec![open(client, 1_500, Some(0))]));
    assert_eq!(applied.changes, [RowChange::Remeasure(0)]);
    let applied = t.apply(pending(2, Vec::new(), vec![open(client, 3_000, None)]));
    assert_eq!(
        applied.changes,
        [RowChange::Remeasure(0), RowChange::Remeasure(1)]
    );
}

#[test]
fn the_way_out_asks_about_a_live_meeting_once_and_waits_for_its_end() {
    let now = Instant::now();
    let status = |live| MeetingStatus { live };
    let out = |secs| Some(Duration::from_secs(secs));
    let mut live = LiveState::default();
    assert_eq!(live.leaving(None), Leaving::Go, "nothing is live");
    live.status(status(Some(live_meeting())), now);
    assert_eq!(live.leaving(None), Leaving::Ask);
    assert_eq!(live.leaving(out(1)), Leaving::Wait, "the end is out");
    assert_eq!(
        live.leaving(out(12)),
        Leaving::Wait,
        "the daemon takes 12 s"
    );
    assert_eq!(live.leaving(out(20)), Leaving::Stuck, "no answer: ask");

    live.keep_transcribing();
    live.status(status(Some(live_meeting())), now);
    assert_eq!(live.leaving(None), Leaving::Go, "asked once");
    assert_eq!(live.leaving(out(20)), Leaving::Go, "closing anyway");

    live.stayed();
    assert_eq!(live.leaving(None), Leaving::Ask, "cancelled: asks again");

    live.keep_transcribing();
    live.status(status(None), now);
    assert_eq!(live.leaving(out(20)), Leaving::Go);
    live.status(status(Some(live_meeting())), now);
    assert_eq!(
        live.leaving(None),
        Leaving::Ask,
        "a new meeting is asked about"
    );
}

#[test]
fn a_search_finds_and_marks_its_words_ignoring_case() {
    let text = "Gửi KẾ HOẠCH cho khách, kế hoạch mới.";
    let found: Vec<&str> = (find_ranges(text, "kế hoạch").into_iter())
        .map(|range| &text[range])
        .collect();
    assert_eq!(found, ["KẾ HOẠCH", "kế hoạch"]);
    assert!(find_ranges(text, "").is_empty());
    assert!(
        find_ranges(text, "ke hoach").is_empty(),
        "as the daemon: marks count"
    );
    // One character that folds into two keeps the ranges on character borders.
    assert_eq!(find_ranges("İstanbul", "i"), vec![0..2]);
    assert_eq!(
        &"İstanbul"[find_ranges("İstanbul", "stan")[0].clone()],
        "stan"
    );

    let row = |seq, text: &str, translation: Option<&str>, kind| Segment {
        seq,
        kind,
        source: MeetingSource::Client,
        speaker: None,
        start_ms: 0,
        end_ms: 0,
        text: text.into(),
        translation: translation.map(str::to_owned),
    };
    let rows = [
        row(1, "rollback", None, SegmentKind::Gap),
        row(
            2,
            "Good morning",
            Some("Chào buổi sáng"),
            SegmentKind::Speech,
        ),
        row(
            3,
            "The ROLLBACK plan",
            Some("Kế hoạch"),
            SegmentKind::Speech,
        ),
    ];
    assert_eq!(first_match(&rows, "rollback"), Some(2), "text, not a mark");
    assert_eq!(first_match(&rows, "buổi sáng"), Some(1), "translation");
    assert_eq!(first_match(&rows, "title only"), None);
}

#[test]
fn picked_words_are_whole() {
    let text = "The deployment finished, go-live is Friday. Kế hoạch";
    let pick = |from: &str| {
        let at = text.find(from).unwrap();
        whole_words(text, at..at + from.len())
    };
    assert_eq!(pick("eployment fini"), "deployment finished");
    assert_eq!(pick("live"), "go-live");
    assert_eq!(pick(" finished, "), "finished,", "no next word is taken");
    assert_eq!(pick("oạc"), "hoạch");
    assert_eq!(pick(" "), "");
}

#[test]
fn a_silent_live_meeting_is_asked_about() {
    let start = Instant::now();
    let mut live = LiveState::default();
    assert!(
        !live.ask_again(start + Duration::from_secs(9)),
        "nothing is live"
    );
    live.status(
        MeetingStatus {
            live: Some(live_meeting()),
        },
        start,
    );
    live.level(
        MeetingLevel {
            client: 0.5,
            me: 0.0,
        },
        start + Duration::from_secs(1),
    );
    assert!(!live.ask_again(start + Duration::from_millis(2_900)));
    assert!(live.ask_again(start + Duration::from_millis(3_100)));
    assert!(
        !live.ask_again(start + Duration::from_millis(3_200)),
        "one question at a time"
    );
    assert!(
        live.ask_again(start + Duration::from_millis(5_300)),
        "no answer: again"
    );
}

#[test]
fn labels_name_the_speaker_and_the_time() {
    let mut s = segment(0, 0, "x");
    assert_eq!(speaker_label(&s), "Client 1");
    s.speaker = None;
    assert_eq!(speaker_label(&s), "Client");
    s.source = MeetingSource::Me;
    assert_eq!(speaker_label(&s), "Me");
    assert_eq!(clock_label(740_000), "12:20");
    assert_eq!(clock_label(3_661_000), "1:01:01");
    assert_eq!(stamp(740_000), "[12:20] ");
}

#[test]
fn nothing_is_due_before_the_notes_were_loaded() {
    let mut notes = Notes::default();
    assert!(!notes.is_ready());
    assert_eq!(
        notes.take_due(),
        None,
        "a save now would erase the stored notes"
    );
    notes.loaded("stored".into());
    assert!(notes.is_ready());
    assert_eq!(notes.field.text(), "stored");
    assert_eq!(notes.take_due(), None, "nothing new");
}

#[test]
fn a_reload_never_replaces_the_notes() {
    let mut notes = Notes::default();
    notes.loaded("stored".into());
    notes.loaded("other".into());
    assert_eq!(notes.field.text(), "stored");
    notes.field.insert(" typed");
    let sent = notes.take_due().unwrap();
    // Read before the save arrived; its answer is not known yet.
    notes.loaded("stored".into());
    assert_eq!(notes.field.text(), sent);
    assert_eq!(notes.take_due(), None);
}

#[test]
fn a_second_pane_follows_what_the_first_one_sent() {
    let mut notes = Notes::default();
    notes.follow("early");
    assert!(!notes.is_ready(), "only a load makes it ready");
    assert_eq!(notes.field.text(), "");
    notes.loaded("ab".into());
    notes.field.click(1, false, 1);
    notes.follow("ab");
    assert_eq!(notes.field.input().cursor(), 1, "the caret stays");
    notes.follow("abc");
    assert_eq!(notes.field.text(), "abc");
    assert_eq!(notes.take_due(), None, "the other pane saved it");
    notes.field.insert("d");
    notes.follow("other");
    assert_eq!(notes.field.text(), "abcd");
    assert_eq!(notes.take_due(), Some("abcd".into()));
}

#[test]
fn a_start_needs_a_title_a_key_and_no_other_meeting() {
    let mut setup = Setup::new("2026-12-24 09:00".into(), &Default::default());
    assert_eq!(
        setup.refusal(None),
        Some("Checking the audio devices…".into())
    );
    setup.devices = Some(Ok(AudioDevices {
        available: true,
        has_key: false,
        ..Default::default()
    }));
    assert_eq!(
        setup.refusal(None),
        Some("Add the Soniox API key first.".into())
    );
    setup.devices = Some(Ok(AudioDevices {
        available: true,
        has_key: true,
        ..Default::default()
    }));
    assert_eq!(setup.refusal(None), None);
    assert_eq!(
        setup.refusal(Some("Weekly")),
        Some("\"Weekly\" is live. End it first.".into())
    );
    setup.title.clear();
    assert_eq!(
        setup.refusal(None),
        Some("Give the meeting a title.".into())
    );
}

#[test]
fn a_list_line_says_when_how_long_and_how_it_ended() {
    use chrono::{TimeZone, Utc};
    let started = Utc.with_ymd_and_hms(2026, 12, 23, 14, 5, 0).unwrap();
    let started = started.timestamp_millis();
    let mut meeting = Meeting {
        id: Ulid::nil(),
        project_id: Ulid::nil(),
        title: "Review".into(),
        started_at: started,
        ended_at: Some(started + 2_530_000),
        state: MeetingState::Ended,
    };
    let line = |meeting: &Meeting, now| summary_line(meeting, now, &Utc);
    assert_eq!(line(&meeting, started), "Wed 23 Dec, 14:05 · 42m 10s");
    let next_year = Utc.with_ymd_and_hms(2027, 1, 4, 9, 0, 0).unwrap();
    assert_eq!(
        line(&meeting, next_year.timestamp_millis()),
        "23 Dec 2026, 14:05 · 42m 10s"
    );
    meeting.state = MeetingState::Interrupted;
    assert_eq!(
        line(&meeting, started),
        "Wed 23 Dec, 14:05 · 42m 10s · Interrupted"
    );
    meeting.ended_at = None;
    assert_eq!(line(&meeting, started), "Wed 23 Dec, 14:05 · Interrupted");
    meeting.state = MeetingState::Live;
    assert_eq!(line(&meeting, started + 60_000), "Live · Wed 23 Dec, 14:05");
}

fn listed(query: &str, ids: &[u128]) -> Listed {
    Listed {
        query: query.into(),
        result: Ok((ids.iter())
            .map(|id| Meeting {
                id: Ulid(*id),
                project_id: Ulid::nil(),
                title: "Review".into(),
                started_at: 0,
                ended_at: None,
                state: MeetingState::Ended,
            })
            .collect()),
    }
}

#[test]
fn enter_opens_only_the_highlighted_row_of_the_list_that_answers_the_typed_query() {
    let all = listed("", &[1, 2]);
    assert_eq!(
        list_enter(Some(&all), "", Some(1)),
        ListEnter::Open(Ulid(2))
    );
    assert_eq!(
        list_enter(Some(&all), "", None),
        ListEnter::NewMeeting,
        "no search, no row picked"
    );
    // Typed, not answered yet: the rows are of another query.
    assert_eq!(list_enter(Some(&all), "kick", Some(0)), ListEnter::Search);
    assert_eq!(list_enter(None, "", None), ListEnter::Search);
    let found = listed("kick", &[2]);
    assert_eq!(
        list_enter(Some(&found), "kick ", Some(0)),
        ListEnter::Open(Ulid(2))
    );
    assert_eq!(
        list_enter(Some(&listed("", &[])), "", None),
        ListEnter::NewMeeting
    );
    assert_eq!(
        list_enter(Some(&listed("q", &[])), "q", None),
        ListEnter::Nothing
    );
}

#[test]
fn a_workspace_is_empty_only_by_the_answer_to_no_query() {
    assert!(listed("", &[]).is_empty_workspace(""));
    // The search was just cleared: the empty answer is that of the search.
    assert!(!listed("qqq", &[]).is_empty_workspace(""));
    assert!(!listed("", &[]).is_empty_workspace("q"));
    assert!(!listed("", &[1]).is_empty_workspace(""));
}

#[test]
fn the_answer_to_a_new_search_highlights_its_first_row() {
    let all = listed("", &[1, 2, 3]);
    let found = listed("kick", &[2, 3]);
    assert_eq!(list_cursor(None, &all, None), None);
    assert_eq!(list_cursor(Some(&all), &found, Some(2)), Some(0));
    // The same query read again keeps the row, if it is still there.
    assert_eq!(list_cursor(Some(&found), &found, Some(1)), Some(1));
    assert_eq!(list_cursor(Some(&all), &listed("", &[1]), Some(2)), None);
    assert_eq!(list_cursor(Some(&all), &listed("q", &[]), Some(1)), None);
}

#[test]
fn a_failed_older_load_is_not_the_newest() {
    let mut t = Transcript::default();
    let first = t.start_load();
    let second = t.start_load();
    assert!(!t.load_failed(first));
    assert!(t.load_failed(second));
}

#[test]
fn a_mark_is_drawn_once_for_one_kind_and_second() {
    let gap = |seq, source, start_ms| Segment {
        kind: SegmentKind::Gap,
        source,
        ..segment(seq, start_ms, "")
    };
    let rows = [
        gap(1, MeetingSource::Client, 0),
        gap(2, MeetingSource::Client, 400),
        gap(3, MeetingSource::Me, 500),
        gap(4, MeetingSource::Me, 5_000),
        segment(5, 5_100, "a"),
        segment(6, 5_200, "b"),
    ];
    let repeats: Vec<bool> = (0..rows.len()).map(|ix| repeats_mark(&rows, ix)).collect();
    // The source does not show in the line.
    assert_eq!(repeats, [false, true, true, false, false, false]);
}

fn devices(has_key: bool, outputs: &[&str]) -> Result<AudioDevices, String> {
    Ok(AudioDevices {
        available: true,
        outputs: outputs.iter().map(ToString::to_string).collect(),
        inputs: vec!["Mic".into()],
        has_key,
    })
}

#[test]
fn a_saved_device_that_is_gone_stays_chosen_but_refuses_start() {
    let choices = Choices {
        output: "Headset".into(),
        input: "Mic".into(),
        ..Default::default()
    };
    let mut setup = Setup::new("Weekly".into(), &choices);
    assert_eq!(setup.probed(), ("", ""), "nothing is known yet");
    setup.answered(devices(true, &["Speakers"]));
    assert_eq!(setup.choices.output, "Headset");
    assert_eq!(
        setup.device_label(MeetingSource::Client),
        "Headset (not connected)"
    );
    assert_eq!(setup.device_label(MeetingSource::Me), "Mic");
    assert_eq!(setup.probed(), ("", "Mic"), "the other meter still works");
    assert_eq!(
        setup.refusal(None),
        Some("\"Headset\" is not connected. Choose another device.".into())
    );
    setup.choices.output.clear();
    assert_eq!(setup.device_label(MeetingSource::Client), "Windows default");
    assert_eq!(setup.refusal(None), None);
}

#[test]
fn the_key_block_opens_without_a_key_and_stays_open() {
    let mut setup = Setup::new("Weekly".into(), &Default::default());
    setup.answered(devices(true, &[]));
    assert!(!setup.key_open);
    setup.answered(devices(false, &[]));
    assert!(setup.key_open);
    setup.answered(devices(true, &[]));
    assert!(setup.key_open, "Test is still there after a save");
}

#[test]
fn a_probe_runs_only_for_a_ready_form_on_screen_with_no_live_meeting() {
    use ProbeStep::{Keep, Start, Stop};
    let wanted = ProbeWanted {
        on_screen: true,
        ready: true,
        live: false,
    };
    assert_eq!(wanted.step(false), Start);
    assert_eq!(wanted.step(true), Keep);
    for off in [
        ProbeWanted {
            on_screen: false,
            ..wanted
        },
        ProbeWanted {
            ready: false,
            ..wanted
        },
        ProbeWanted {
            live: true,
            ..wanted
        },
    ] {
        assert_eq!(off.step(true), Stop, "{off:?}");
        assert_eq!(off.step(false), Keep, "{off:?}");
    }
}

#[test]
fn sound_is_held_for_a_second_and_a_stale_level_is_dropped() {
    let start = Instant::now();
    let at = |ms| start + Duration::from_millis(ms);
    let loud = MeetingLevel {
        client: 0.5,
        me: 0.0,
    };
    let quiet = MeetingLevel {
        client: 0.0,
        me: 0.0,
    };
    let mut live = LiveState::default();
    live.level(loud, at(0));
    assert!(live.sounding(MeetingSource::Client, at(0)));
    assert!(!live.sounding(MeetingSource::Me, at(0)));
    live.level(quiet, at(800));
    assert!(live.sounding(MeetingSource::Client, at(900)), "held");
    assert!(!live.sounding(MeetingSource::Client, at(1_100)));
    assert!(!live.drop_stale(at(1_500)), "levels still come");
    live.level(loud, at(1_500));
    assert!(live.drop_stale(at(2_600)), "none for a second");
    assert_eq!(live.levels(), quiet);
    assert!(!live.sounding(MeetingSource::Client, at(2_000)));
    assert!(!live.drop_stale(at(2_700)), "only once");
}

#[test]
fn each_meter_says_what_it_hears() {
    let choices = Choices {
        output: "Headset".into(),
        ..Default::default()
    };
    let mut setup = Setup::new("Weekly".into(), &choices);
    let word = |setup: &Setup, source, live, sounding| setup.meter_word(source, live, sounding);
    assert_eq!(word(&setup, MeetingSource::Me, false, false), None);
    setup.answered(devices(true, &[]));
    assert_eq!(
        word(&setup, MeetingSource::Client, true, false),
        Some("Not connected")
    );
    assert_eq!(word(&setup, MeetingSource::Me, true, true), Some("Paused"));
    assert_eq!(
        word(&setup, MeetingSource::Me, false, true),
        Some("Hearing sound")
    );
    assert_eq!(
        word(&setup, MeetingSource::Me, false, false),
        Some("No sound yet")
    );
    setup.probe_error = Some("busy".into());
    assert_eq!(word(&setup, MeetingSource::Me, false, false), None);
}

#[test]
fn start_waits_for_the_key_field_and_says_why() {
    let mut setup = Setup::new("Weekly".into(), &Default::default());
    setup.answered(Err("The audio service is off.".into()));
    assert_eq!(
        setup.refusal(None),
        Some("The audio devices could not be read.".into())
    );
    setup.answered(devices(true, &[]));
    setup.key_open = true;
    setup.key.insert("abc");
    assert_eq!(
        setup.refusal(None),
        Some("Save or clear the new key first.".into())
    );
    setup.busy = Some(Work::SaveKey);
    assert_eq!(setup.refusal(None), Some("Saving the key…".into()));
    setup.key.clear();
    setup.busy = Some(Work::TestKey);
    assert_eq!(setup.refusal(None), Some("Testing the key…".into()));
    setup.busy = None;
    assert_eq!(setup.refusal(None), None);
    setup.key.insert("abc");
    setup.close_key_block();
    assert_eq!((setup.key_open, setup.key.as_str()), (false, ""));
}

#[test]
fn replace_is_offered_only_where_it_is_drawn() {
    let mut setup = Setup::new("Weekly".into(), &Default::default());
    setup.answered(devices(true, &[]));
    assert!(setup.replace_offered(None));
    assert!(
        !setup.replace_offered(Some("Daily")),
        "a reason stands there"
    );
    setup.title.clear();
    assert!(!setup.replace_offered(None));
    setup.title.insert("Weekly");
    setup.key_open = true;
    assert!(!setup.replace_offered(None), "the block is open");
}

#[test]
fn a_refused_key_stops_start_until_it_is_replaced() {
    let mut setup = Setup::new("Weekly".into(), &Default::default());
    setup.answered(devices(true, &[]));
    setup.key_tested(Err("Soniox did not answer.".into()));
    assert_eq!(
        setup.refusal(None),
        None,
        "a network error says nothing of the key"
    );
    setup.key_tested(Err("Incorrect API key provided.".into()));
    assert_eq!(
        setup.refusal(None).as_deref(),
        Some("Incorrect API key provided. Replace the key first.")
    );
    assert!(setup.replace_offered(None), "the way to replace it stays");
    setup.close_key_block();
    assert!(setup.refusal(None).is_some(), "the stored key is the same");
    setup.key_tested(Ok(()));
    assert_eq!(setup.refusal(None), None);
}

#[test]
fn only_a_read_list_asks_for_another_probe() {
    let choices = Choices {
        output: "Headset".into(),
        ..Default::default()
    };
    let mut setup = Setup::new("Weekly".into(), &choices);
    assert!(
        !setup.answered(devices(true, &["Speakers"])),
        "defaults both times"
    );
    assert!(setup.answered(devices(true, &["Headset"])));
    assert!(
        !setup.answered(Err("no list".into())),
        "the probe stops instead"
    );
}

#[test]
fn the_key_block_stays_while_the_key_is_saved() {
    let mut setup = Setup::new("Weekly".into(), &Default::default());
    setup.answered(devices(true, &[]));
    setup.key_open = true;
    setup.key.insert("abc");
    for busy in [Work::SaveKey, Work::TestKey] {
        setup.busy = Some(busy);
        assert!(!setup.close_key_block(), "{busy:?}");
        assert_eq!((setup.key_open, setup.key.as_str()), (true, "abc"));
    }
    setup.busy = None;
    assert!(setup.close_key_block());
    assert!(!setup.key_open);
}

#[test]
fn an_event_about_the_summary_counts_over_an_older_read() {
    let mut summary = Summary::default();
    let read = summary.serial();
    summary.apply(SummaryState::Writing);
    assert!(summary.is_writing());
    summary.apply(SummaryState::Done("## Summary\nA".into()));
    // Sent before the agent began: it knows nothing of all this.
    summary.loaded(read, None, true);
    assert_eq!(summary.text(), Some("## Summary\nA"));
    assert!(!summary.is_writing());
    // A failed second try keeps the first summary and says why, until the next try.
    summary.apply(SummaryState::Failed("exit 3".into()));
    assert_eq!(
        (summary.text(), summary.error()),
        (Some("## Summary\nA"), Some("exit 3"))
    );
    summary.apply(SummaryState::Writing);
    assert_eq!(summary.error(), None);
    // The event that ends it is lost: the meeting is read again after a while.
    let now = Instant::now();
    assert!(!summary.ask_again(now));
    assert!(!summary.ask_again(now + Duration::from_secs(9)));
    assert!(summary.ask_again(now + Duration::from_secs(10)));
    assert!(!summary.ask_again(now + Duration::from_secs(11)));
    // The daemon restarted meanwhile: no agent writes any more.
    summary.loaded(summary.serial(), Some("## Summary\nA".into()), false);
    assert!(!summary.is_writing() && !summary.ask_again(now + Duration::from_secs(60)));
    // Another pane asks for a new one while this pane still reads the old one.
    let mut opened = Summary::default();
    let read = opened.serial();
    opened.apply(SummaryState::Writing);
    opened.loaded(read, Some("old".into()), false);
    assert_eq!((opened.text(), opened.is_writing()), (Some("old"), true));
}

#[test]
fn a_copied_conversation_names_the_meeting_and_holds_both_languages() {
    let meeting = Meeting {
        state: MeetingState::Ended,
        ended_at: Some(60_000),
        ..live_meeting().meeting
    };
    let row = Segment {
        seq: 0,
        kind: SegmentKind::Speech,
        source: MeetingSource::Client,
        speaker: Some("2".into()),
        start_ms: 5_000,
        end_ms: 6_000,
        text: "Hello".into(),
        translation: Some("Xin chào".into()),
    };
    let text = conversation_text(&meeting, &[row], 60_000, &chrono::Utc);
    assert!(text.starts_with("Weekly\nThu 1 Jan, 00:00"), "{text}");
    assert!(
        text.ends_with("\n\n[0:05] Client 2: Hello\n    Xin chào\n"),
        "{text}"
    );
}

#[test]
fn a_text_file_holds_what_there_is_of_a_meeting() {
    let mut detail = MeetingDetail {
        meeting: Meeting {
            state: MeetingState::Ended,
            started_at: 1_767_225_600_000, // 2026-01-01 00:00 UTC
            ended_at: Some(1_767_225_660_000),
            ..live_meeting().meeting
        },
        notes: "call back\n".into(),
        segments: vec![segment(0, 5_000, "Hello")],
        summary: Some("## Summary\nAgreed.".into()),
        summarizing: false,
        recording: None,
    };
    let (name, text) = text_file(&detail, &chrono::Utc);
    assert_eq!(name, "Meeting 2026-01-01 0000.txt");
    assert!(text.starts_with("Weekly\n1 Jan 2026, 00:00"), "{text}");
    assert!(
        text.ends_with(
            "\n\n=== Summary ===\n\n## Summary\nAgreed.\n\n=== Notes ===\n\ncall back\n\
             \n=== Transcript ===\n\n[0:05] Client 1: Hello\n"
        ),
        "{text}"
    );
    detail.summary = None;
    detail.notes.clear();
    let (_, text) = text_file(&detail, &chrono::Utc);
    assert!(!text.contains("=== Summary") && !text.contains("=== Notes"));
}

fn live_meeting() -> LiveMeeting {
    LiveMeeting {
        recording: false,
        recording_error: None,
        meeting: Meeting {
            id: Ulid::nil(),
            project_id: Ulid::nil(),
            title: "Weekly".into(),
            started_at: 0,
            ended_at: None,
            state: MeetingState::Live,
        },
        translate: true,
        output: String::new(),
        input: String::new(),
        sources: [MeetingSource::Client, MeetingSource::Me]
            .map(|source| status_of(source, SourceState::Live, None))
            .into(),
    }
}

fn status_of(source: MeetingSource, state: SourceState, error: Option<&str>) -> SourceStatus {
    SourceStatus {
        source,
        state,
        error: error.map(Into::into),
    }
}

#[test]
fn a_status_says_which_meeting_ended() {
    let now = Instant::now();
    let mut live = LiveState::default();
    let status = MeetingStatus {
        live: Some(live_meeting()),
    };
    assert_eq!(live.status(status, now), None);
    assert!(live.is_live(Ulid::nil()));
    assert_eq!(
        live.status(MeetingStatus::default(), now),
        Some(Ulid::nil())
    );
    assert_eq!(live.status(MeetingStatus::default(), now), None);
}

#[test]
fn a_live_meter_rests_without_its_source_and_says_no_sound_only_before_the_first() {
    let now = Instant::now();
    let mut live = LiveState::default();
    let mut meeting = live_meeting();
    meeting.sources[1] = status_of(MeetingSource::Me, SourceState::DeviceLost, None);
    live.status(
        MeetingStatus {
            live: Some(meeting),
        },
        now,
    );
    assert_eq!(
        live.meter(MeetingSource::Client),
        (0.0, Some("No sound yet"))
    );
    live.level(
        MeetingLevel {
            client: 0.5,
            me: 0.5,
        },
        now,
    );
    let (level, word) = live.meter(MeetingSource::Client);
    assert!(level > 0.0);
    assert_eq!(word, None, "the bars say it");
    assert_eq!(live.meter(MeetingSource::Me), (0.0, None));
    // A pause in the talk: no word comes and goes, and an old level is none.
    let later = now + Duration::from_secs(3);
    assert!(live.drop_stale(later));
    assert_eq!(live.meter(MeetingSource::Client), (0.0, None));
}

#[test]
fn a_problem_says_what_happened_and_what_can_be_done() {
    let said = |source, state, error, named| {
        problem(&status_of(source, state, error), named).map(|p| (p.text, p.fix))
    };
    let (client, me) = (MeetingSource::Client, MeetingSource::Me);
    assert_eq!(said(client, SourceState::Live, None, false), None);
    assert_eq!(said(me, SourceState::Connecting, None, false), None);
    assert_eq!(
        said(client, SourceState::Reconnecting, None, false),
        Some((
            "Client: Lost the speech service. Reconnecting… Up to 5 minutes of sound is kept."
                .into(),
            Fix::Wait
        ))
    );
    assert_eq!(
        said(me, SourceState::DeviceLost, None, false),
        Some(("Me: Microphone lost. Looking for it…".into(), Fix::Wait))
    );
    assert_eq!(
        said(client, SourceState::DeviceLost, None, true),
        Some((
            "Client: Sound device lost. Looking for it…".into(),
            Fix::PickDevice
        ))
    );
    assert_eq!(
        said(me, SourceState::Failed, Some("Out of credit."), false),
        Some((
            "Me: Transcription stopped. Out of credit.".into(),
            Fix::Retry { change_key: false }
        ))
    );
    assert_eq!(
        said(
            client,
            SourceState::Failed,
            Some("Soniox refused the API key."),
            false
        ),
        Some((
            "Client: Transcription stopped. Soniox refused the API key.".into(),
            Fix::Retry { change_key: true }
        ))
    );
}

#[test]
fn a_failed_read_is_tried_again_after_two_seconds_and_not_more_often() {
    let now = Instant::now();
    let soon = now + Duration::from_millis(1_900);
    let due = now + Duration::from_secs(2);
    let mut retry = Retry::default();
    assert!(retry.allows(now) && !retry.due(now));
    retry.failed(now);
    assert!(!retry.allows(soon) && !retry.due(soon));
    assert!(retry.allows(due) && retry.due(due));
    // While the next read is out, none is due.
    retry.started();
    assert!(!retry.due(due));
}

#[test]
fn a_narrow_live_header_takes_two_rows() {
    let at = LiveHeader::for_width;
    assert!(at(480.0).two_rows);
    // Keywords takes room beside the title: one row needs more than it did.
    assert!(at(800.0).two_rows);
    assert!(!at(900.0).two_rows);
}

#[test]
fn what_both_sources_say_is_said_once() {
    let texts = |a, b| {
        let sources = [
            status_of(MeetingSource::Client, a, None),
            status_of(MeetingSource::Me, b, None),
        ];
        problems(&sources, |_| false)
            .into_iter()
            .map(|(_, p)| p.text)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        texts(SourceState::Reconnecting, SourceState::Reconnecting),
        ["Lost the speech service. Reconnecting… Up to 5 minutes of sound is kept."]
    );
    assert_eq!(
        texts(SourceState::Live, SourceState::Reconnecting),
        ["Me: Lost the speech service. Reconnecting… Up to 5 minutes of sound is kept."]
    );
    assert_eq!(
        texts(SourceState::DeviceLost, SourceState::Failed),
        [
            "Client: Sound device lost. Looking for it…",
            "Me: Transcription stopped."
        ]
    );
}

#[test]
fn a_form_opened_from_a_live_meeting_leads_back_to_it() {
    let id = Ulid::nil();
    let mut setup = Setup::new("x".into(), &Choices::default());
    assert_eq!(setup.returns_to(Some(id)), None);
    setup.from_live = Some(id);
    assert_eq!(setup.returns_to(Some(id)), Some(id));
    assert_eq!(setup.returns_to(None), None, "it ended meanwhile");
    assert_eq!(
        setup.refusal(Some("Weekly")).as_deref(),
        Some("The live meeting uses the new key as soon as you save it.")
    );
}

/// A meeting's notes after `typed` was typed and sent, with the serial of the send.
fn sent(outbox: &mut Outbox, meeting: Ulid, typed: &str) -> u64 {
    outbox.put(meeting, typed.into());
    outbox.send(meeting).unwrap().0
}

#[test]
fn notes_wait_until_the_daemon_has_the_newest_text() {
    let meeting = Ulid::from_parts(1, 1);
    let mut outbox = Outbox::default();
    let first = sent(&mut outbox, meeting, "a");
    let second = sent(&mut outbox, meeting, "ab");
    // The answer to the older text says nothing about the newer one.
    assert!(!outbox.answered(meeting, first, Ok(())));
    assert_eq!(outbox.text(meeting), Some("ab"));
    assert!(!outbox.answered(meeting, first, Err("late".into())));
    assert!(!outbox.settled(), "still out");
    outbox.answered(meeting, second, Ok(()));
    assert_eq!(outbox.text(meeting), None);
    assert!(outbox.meetings().is_empty());
}

#[test]
fn a_failed_save_is_kept_and_told_once_an_outage() {
    let (one, two) = (Ulid::from_parts(1, 1), Ulid::from_parts(2, 2));
    let mut outbox = Outbox::default();
    let serial = sent(&mut outbox, one, "a");
    assert!(
        outbox.answered(one, serial, Err("disk full".into())),
        "told"
    );
    let serial = sent(&mut outbox, two, "b");
    assert!(
        !outbox.answered(two, serial, Err("disk full".into())),
        "once"
    );
    assert_eq!(outbox.text(one), Some("a"), "kept");
    // A save that works ends the outage.
    let serial = sent(&mut outbox, two, "bb");
    outbox.answered(two, serial, Ok(()));
    let serial = sent(&mut outbox, one, "aa");
    assert!(
        outbox.answered(one, serial, Err("gone".into())),
        "told again"
    );
}

#[test]
fn closing_with_nothing_waiting_does_not_wait() {
    let outbox = Outbox::default();
    assert_eq!(outbox.closing(true), Closing::Go);
    assert_eq!(outbox.closing(false), Closing::Go);
}

#[test]
fn a_failing_daemon_is_asked_again_and_then_the_user() {
    let meeting = Ulid::from_parts(1, 1);
    let mut outbox = Outbox::default();
    let serial = sent(&mut outbox, meeting, "a");
    outbox.answered(meeting, serial, Err("disk full".into()));
    // One more letter just before the quit: the old failure is not forgotten by sending.
    outbox.put(meeting, "ab".into());
    assert_eq!(outbox.closing(true), Closing::Wait);
    let serial = outbox.send(meeting).unwrap().0;
    assert!(!outbox.settled());
    outbox.answered(meeting, serial, Err("disk full".into()));
    assert!(outbox.settled());
    assert_eq!(outbox.waited(true), Closing::Ask("disk full".into()));
}

#[test]
fn a_recovered_daemon_closes_without_a_question() {
    let meeting = Ulid::from_parts(1, 1);
    let mut outbox = Outbox::default();
    let serial = sent(&mut outbox, meeting, "a");
    outbox.answered(meeting, serial, Err("disk full".into()));
    assert_eq!(
        outbox.closing(true),
        Closing::Wait,
        "not asked on an old answer"
    );
    let serial = outbox.send(meeting).unwrap().0;
    outbox.answered(meeting, serial, Ok(()));
    assert!(outbox.settled());
    assert_eq!(outbox.waited(true), Closing::Go);
}

#[test]
fn no_answer_counts_as_not_saved() {
    let meeting = Ulid::from_parts(1, 1);
    let mut outbox = Outbox::default();
    sent(&mut outbox, meeting, "a");
    assert_eq!(outbox.closing(true), Closing::Wait);
    let Closing::Ask(reason) = outbox.waited(true) else {
        panic!("a silent daemon");
    };
    assert!(reason.contains("could not confirm"), "{reason}");
    let Closing::Ask(reason) = outbox.closing(false) else {
        panic!("no daemon: nothing to wait for");
    };
    assert!(reason.contains("not connected"), "{reason}");
}

/// The notes cannot be saved and the user chose to close anyway.
fn let_go() -> (Ulid, Outbox) {
    let meeting = Ulid::from_parts(1, 1);
    let mut outbox = Outbox::default();
    outbox.put(meeting, "ab".into());
    outbox.let_go();
    (meeting, outbox)
}

/// The update asks again when the download is there and when the installer has started (and
/// stopped the daemon): a question then would leave Mkrew open under a silent installer.
#[test]
fn an_update_is_not_asked_twice() {
    let (meeting, mut outbox) = let_go();
    for connected in [true, true, false] {
        assert_eq!(outbox.closing(connected), Closing::Go);
    }
    // A new connection sends it again; a failure does not take the choice back.
    let serial = outbox.send(meeting).unwrap().0;
    outbox.answered(meeting, serial, Err("gone".into()));
    assert_eq!(outbox.closing(true), Closing::Go);
    assert!(outbox.settled());
    // The update failed or was cancelled.
    outbox.stayed();
    assert!(matches!(outbox.closing(false), Closing::Ask(_)));
}

#[test]
fn a_quit_goes_on_after_close_anyway_and_new_text_is_asked_about() {
    let (meeting, mut outbox) = let_go();
    assert_eq!(outbox.closing(false), Closing::Go);
    outbox.put(meeting, "abc".into());
    assert!(matches!(outbox.closing(false), Closing::Ask(_)));
}

#[test]
fn a_cancelled_question_on_the_way_out_takes_the_choice_back() {
    let (meeting, mut outbox) = let_go();
    // "Save changes to main.rs?" answered with Cancel.
    outbox.stayed();
    assert!(matches!(outbox.closing(false), Closing::Ask(_)));
    assert_eq!(outbox.unsaved_text(), "ab");
    outbox.forget(meeting);
    assert!(outbox.meetings().is_empty(), "a deleted meeting");
}

#[test]
fn saved_is_said_only_after_the_answer() {
    let meeting = Ulid::from_parts(1, 1);
    let mut outbox = Outbox::default();
    let mut notes = Notes::default();
    assert_eq!(notes_word(&notes, &outbox, meeting, true), None, "not read");
    notes.loaded(String::new());
    assert_eq!(notes_word(&notes, &outbox, meeting, true), None, "empty");
    notes.field.insert("a");
    assert_eq!(
        notes_word(&notes, &outbox, meeting, true),
        Some(NotesWord::Saving)
    );
    assert!(matches!(
        notes_word(&notes, &outbox, meeting, false),
        Some(NotesWord::NotSaved(_))
    ));
    assert!(outbox.hand_over(meeting, &mut notes, Vec::new()));
    let (serial, text) = outbox.send(meeting).unwrap();
    assert_eq!(text, "a");
    assert_eq!(
        notes_word(&notes, &outbox, meeting, true),
        Some(NotesWord::Saving)
    );
    outbox.answered(meeting, serial, Err("disk full".into()));
    assert_eq!(
        notes_word(&notes, &outbox, meeting, true),
        Some(NotesWord::NotSaved("disk full".into()))
    );
    // Try again: saving, until the daemon says so.
    let serial = outbox.send(meeting).unwrap().0;
    assert_eq!(
        notes_word(&notes, &outbox, meeting, true),
        Some(NotesWord::Saving)
    );
    outbox.answered(meeting, serial, Ok(()));
    assert_eq!(
        notes_word(&notes, &outbox, meeting, true),
        Some(NotesWord::Saved)
    );
}

/// The stamp in pane B within half a second of typing in pane A: A's words are handed over
/// first, so that B writes after them and cannot replace them.
#[test]
fn what_waits_in_one_pane_reaches_the_other_before_it_writes() {
    let meeting = Ulid::from_parts(1, 1);
    let mut outbox = Outbox::default();
    let (mut a, mut b) = (Notes::default(), Notes::default());
    a.loaded("x".into());
    b.loaded("x".into());
    a.field.click(1, false, 1);
    a.field.insert(" typed in a");
    assert!(outbox.hand_over(meeting, &mut a, vec![&mut b]));
    assert_eq!(b.field.text(), "x typed in a");
    assert!(
        !outbox.hand_over(meeting, &mut b, vec![&mut a]),
        "nothing of its own"
    );
}

#[test]
fn the_times_in_the_notes_are_found() {
    let text = "[0:37] a [1:02:03] b\n[12:5] [x:00] [99] [30:00]";
    let found: Vec<&str> = stamp_ranges(text).into_iter().map(|r| &text[r]).collect();
    assert_eq!(found, ["[0:37]", "[1:02:03]", "[30:00]"]);
}

#[test]
fn both_languages_stay_readable_beside_the_notes() {
    use crate::theme::{self, space};
    assert_eq!(notes_width(theme::MEETING_WIDE_MIN - 1.0), None, "a tab");
    let at_least = |width: f32| {
        let notes = notes_width(width).unwrap();
        // Two columns, their gap and the narrow side padding.
        (width - notes - 2.0 * space::L - space::XL) / 2.0
    };
    // 30 characters of the body font, 8 px at most each.
    assert!(at_least(theme::MEETING_WIDE_MIN) >= 240.0);
    let wide = notes_width(2_400.0).unwrap();
    assert_eq!(wide, theme::MEETING_NOTES_MAX_WIDTH);
    assert_eq!(notes_width(1_200.0), Some(400.0), "a third");
}

#[test]
fn two_windows_keep_their_own_notes_over_a_new_connection() {
    let (a, b) = (Ulid::from_parts(1, 1), Ulid::from_parts(2, 2));
    let mut held = HeldNotes::default();
    held.hold("main", a);
    held.hold("detached", b);
    assert_eq!(held.takes_key("main", None), Some(a));
    assert_eq!(held.takes_key("detached", None), Some(b));
    assert_eq!(held.takes_key("third", None), None, "keys go nowhere else");
    assert_eq!(held.takes_key("main", Some(a)), None, "the pane is back");

    // The tabs with the detached window's pane arrive first.
    assert_eq!(held.restore(|pane| pane == b), ["detached"]);
    held.release("detached");
    assert_eq!(held.pane("detached"), None);
    assert_eq!(held.pane("main"), Some(a), "still waits for its tabs");
    assert_eq!(held.restore(|_| true), ["main"]);
}
