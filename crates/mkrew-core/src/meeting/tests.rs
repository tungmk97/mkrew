use super::*;

fn word(text: &str, start: u64, end: u64, speaker: &str) -> Token {
    Token {
        text: text.into(),
        is_final: true,
        start_ms: Some(start),
        end_ms: Some(end),
        speaker: Some(speaker.into()),
        translation_status: Some("original".into()),
    }
}

fn vi(text: &str) -> Token {
    Token {
        text: text.into(),
        is_final: true,
        start_ms: None,
        end_ms: None,
        speaker: None,
        translation_status: Some("translation".into()),
    }
}

/// A word of a stream that does not translate it.
fn plain(text: &str, start: u64, end: u64) -> Token {
    Token {
        translation_status: Some("none".into()),
        ..word(text, start, end, "1")
    }
}

fn end() -> Token {
    Token {
        text: "<end>".into(),
        ..vi("")
    }
}

#[test]
fn phrases_and_their_translations_join_in_one_segment() {
    let mut s = Segmenter::new(1_000, i64::MIN);
    s.step(&[
        word("We need", 0, 300, "1"),
        word(" it.", 300, 500, "1"),
        vi("Chúng tôi cần nó."),
    ]);
    let step = s.step(&[word(" Today.", 600, 900, "1"), vi(" Hôm nay."), end()]);
    assert_eq!(step.changed.len(), 1);
    let (index, draft) = &step.changed[0];
    assert_eq!((*index, draft.start_ms, draft.end_ms), (0, 1_000, 1_900));
    assert_eq!(draft.text, "We need it. Today.");
    assert_eq!(
        draft.translation.as_deref(),
        Some("Chúng tôi cần nó. Hôm nay.")
    );
}

#[test]
fn an_endpoint_and_a_new_speaker_open_a_new_segment() {
    let mut s = Segmenter::new(0, i64::MIN);
    s.step(&[word("Yes.", 0, 200, "1"), end()]);
    let step = s.step(&[
        word(" Good.", 400, 600, "1"),
        word(" And you?", 700, 900, "2"),
    ]);
    let texts: Vec<_> = step
        .changed
        .iter()
        .map(|(i, d)| (*i, d.text.as_str()))
        .collect();
    assert_eq!(texts, [(1, "Good."), (2, "And you?")]);
}

#[test]
fn a_translation_after_the_endpoint_still_reaches_its_words() {
    let mut s = Segmenter::new(0, i64::MIN);
    s.step(&[word("Yes.", 0, 200, "1"), end()]);
    let step = s.step(&[vi("Vâng.")]);
    assert_eq!(step.changed[0].0, 0);
    assert_eq!(step.changed[0].1.translation.as_deref(), Some("Vâng."));
}

#[test]
fn long_speech_splits_at_a_sentence_end() {
    let mut s = Segmenter::new(0, i64::MIN);
    s.step(&[plain(&"a".repeat(241), 0, 100)]);
    // Long, but not at a sentence end: still the same segment.
    assert_eq!(s.step(&[plain(" b.", 100, 200)]).changed[0].0, 0);
    assert_eq!(s.step(&[plain(" Next", 200, 300)]).changed[0].0, 1);
}

#[test]
fn long_speech_does_not_split_before_its_translation() {
    let mut s = Segmenter::new(0, i64::MIN);
    s.step(&[word(&"a".repeat(241), 0, 100, "1"), vi("A.")]);
    let step = s.step(&[
        word(" done.", 100, 200, "1"),
        word(" Next", 200, 300, "1"),
        vi(" xong. Tiếp"),
    ]);
    assert_eq!(step.changed.len(), 1);
    assert_eq!(step.changed[0].0, 0);
    assert_eq!(
        step.changed[0].1.translation.as_deref(),
        Some("A. xong. Tiếp")
    );
    let step = s.step(&[word(" one.", 300, 400, "1"), vi(" một.")]);
    assert_eq!(step.changed[0].0, 0);
    assert_eq!(s.step(&[word(" After", 400, 500, "1")]).changed[0].0, 1);
}

#[test]
fn long_speech_does_not_split_inside_a_number() {
    let mut s = Segmenter::new(0, i64::MIN);
    s.step(&[plain(&"a".repeat(241), 0, 100), plain(" 3.", 100, 200)]);
    assert_eq!(s.step(&[plain("5", 200, 300)]).changed[0].0, 0);
}

#[test]
fn a_saved_word_with_shifted_times_is_not_repeated() {
    // The transcript ends at 5,000 ms; the replacement stream starts at 4,000 ms.
    let mut s = Segmenter::new(4_000, 5_000);
    let step = s.step(&[word("saved", 800, 1_040, "1"), vi("cũ")]);
    assert!(step.changed.is_empty());
    let step = s.step(&[word(" new", 1_000, 1_200, "1")]);
    assert_eq!(step.changed[0].1.text, "new");
    assert_eq!(step.changed[0].1.translation, None);
}

#[test]
fn a_fin_marker_ends_a_segment() {
    let mut s = Segmenter::new(0, i64::MIN);
    let fin = Token {
        text: "<fin>".into(),
        ..end()
    };
    s.step(&[word("Yes.", 0, 200, "1"), fin]);
    let step = s.step(&[word(" Good.", 400, 600, "1")]);
    assert_eq!(step.changed[0].0, 1);
    assert_eq!(step.changed[0].1.text, "Good.");
}

#[test]
fn a_word_without_times_takes_the_last_end() {
    let mut s = Segmenter::new(1_000, i64::MIN);
    let untimed = |speaker| Token {
        start_ms: None,
        end_ms: None,
        ..word(" um", 0, 0, speaker)
    };
    let first = s.step(&[untimed("1")]);
    let draft = &first.changed[0].1;
    assert_eq!((draft.start_ms, draft.end_ms), (1_000, 1_000));
    let step = s.step(&[word(" so", 100, 200, "1"), untimed("2")]);
    let draft = &step.changed[1].1;
    assert_eq!((draft.start_ms, draft.end_ms), (1_200, 1_200));
}

#[test]
fn text_that_is_not_final_is_only_pending() {
    let mut s = Segmenter::new(0, i64::MIN);
    let open = Token {
        is_final: false,
        ..word("And the", 0, 200, "2")
    };
    let step = s.step(&[open]);
    assert!(step.changed.is_empty());
    assert_eq!(step.pending, [unfinished("2", "And the", 0, None)]);
    assert!(s.step(&[]).pending.is_empty());
}

fn unfinished(speaker: &str, text: &str, start_ms: i64, row: Option<u32>) -> Unfinished {
    Unfinished {
        speaker: Some(speaker.into()),
        text: text.into(),
        start_ms,
        row,
    }
}

/// `word` as the provider sends it before it is sure.
fn open(text: &str, start: u64, end: u64, speaker: &str) -> Token {
    Token {
        is_final: false,
        ..word(text, start, end, speaker)
    }
}

#[test]
fn unfinished_words_continue_the_segment_their_final_form_will_join() {
    let mut s = Segmenter::new(1_000, i64::MIN);
    s.step(&[word("We need", 0, 300, "1")]);
    let step = s.step(&[open(" it", 300, 400, "1"), open(" now", 400, 500, "1")]);
    assert_eq!(step.pending, [unfinished("1", " it now", 1_300, Some(0))]);
    // The final words of the same reply count.
    let step = s.step(&[word(" it.", 300, 400, "1"), open(" Today", 600, 700, "1")]);
    assert_eq!(step.pending, [unfinished("1", " Today", 1_600, Some(0))]);
    // Another speaker, and only the first run can continue.
    let step = s.step(&[open(" No", 700, 800, "2"), open(" Yes", 800, 900, "1")]);
    assert_eq!(
        step.pending,
        [
            unfinished("2", "No", 1_700, None),
            unfinished("1", "Yes", 1_800, None),
        ]
    );
    // After the endpoint the next words open a segment.
    let step = s.step(&[end(), open(" So", 900, 1_000, "1")]);
    assert_eq!(step.pending, [unfinished("1", "So", 1_900, None)]);
}

#[test]
fn unfinished_words_split_by_length_where_final_ones_will() {
    let mut s = Segmenter::new(0, i64::MIN);
    s.step(&[plain(&"a".repeat(241), 0, 100)]);
    let pending = |text: &str, start| Token {
        is_final: false,
        ..plain(text, start, start + 100)
    };
    let step = s.step(&[
        pending(" b.", 100),
        pending(" Next", 200),
        pending(" one", 300),
    ]);
    assert_eq!(
        step.pending,
        [
            unfinished("1", " b.", 100, Some(0)),
            unfinished("1", "Next one", 200, None),
        ]
    );
    // A sentence that waits for its translation is not split.
    let mut s = Segmenter::new(0, i64::MIN);
    s.step(&[word(&("a".repeat(241) + "."), 0, 100, "1")]);
    let step = s.step(&[open(" Next", 100, 200, "1")]);
    assert_eq!(step.pending, [unfinished("1", " Next", 100, Some(0))]);
}

#[test]
fn unfinished_words_of_a_replacement_stream_skip_what_is_saved() {
    let mut s = Segmenter::new(4_000, 5_000);
    let step = s.step(&[open("old", 500, 900, "1"), open(" new", 1_100, 1_500, "1")]);
    assert_eq!(step.pending, [unfinished("1", "new", 5_100, None)]);
}

#[test]
fn words_repeated_by_a_replacement_stream_are_dropped_with_their_translation() {
    // The old stream ended at 5,000 ms; the new one starts again at 4,000 ms.
    let mut s = Segmenter::new(4_000, 5_000);
    let step = s.step(&[
        word("old", 500, 1_000, "1"),
        vi("cũ"),
        word(" new", 1_100, 1_500, "1"),
        vi("mới"),
    ]);
    assert_eq!(step.changed.len(), 1);
    assert_eq!(step.changed[0].1.text, "new");
    assert_eq!(step.changed[0].1.translation.as_deref(), Some("mới"));
}

#[test]
fn audio_is_done_when_no_text_is_open() {
    let reply = |json: &str| serde_json::from_str::<Reply>(json).unwrap();
    let quiet = reply(r#"{"tokens":[],"final_audio_proc_ms":1000,"total_audio_proc_ms":9000}"#);
    // Two seconds stay in the buffer: words there may not have appeared yet.
    assert_eq!(quiet.done_ms(), 7_000);
    let open = reply(
        r#"{"tokens":[{"text":"a","is_final":false,"start_ms":1,"end_ms":2}],
            "final_audio_proc_ms":1000,"total_audio_proc_ms":9000}"#,
    );
    assert_eq!(open.done_ms(), 1_000);
}

#[test]
fn keywords_reach_the_start_request() {
    let glossary = Glossary {
        description: "Payment service".into(),
        terms: vec![
            Term {
                source: "rollback plan".into(),
                target: Some("kế hoạch khôi phục".into()),
            },
            Term {
                source: "staging".into(),
                target: None,
            },
        ],
    };
    let client: serde_json::Value =
        serde_json::from_str(&start_request(true, true, &glossary)).unwrap();
    assert_eq!(client["translation"]["target_language"], "vi");
    assert_eq!(client["enable_speaker_diarization"], true);
    assert_eq!(client["enable_reconnect"], true);
    assert_eq!(client["context"]["text"], "Payment service");
    assert_eq!(client["context"]["terms"][1], "staging");
    assert_eq!(
        client["context"]["translation_terms"][1]["target"],
        "staging"
    );
    let me: serde_json::Value =
        serde_json::from_str(&start_request(false, true, &glossary)).unwrap();
    assert!(me.get("translation").is_none() && me.get("enable_speaker_diarization").is_none());
    let plain: serde_json::Value =
        serde_json::from_str(&start_request(true, false, &Glossary::default())).unwrap();
    assert!(plain.get("context").is_none() && plain.get("translation").is_none());
}

#[test]
fn pasted_lines_become_terms() {
    let terms = parse_terms("rollback = khôi phục\n\n staging \nA=B=C\n = nothing\nkeep =");
    let pairs: Vec<_> = terms
        .iter()
        .map(|t| (t.source.as_str(), t.target.as_deref()))
        .collect();
    assert_eq!(
        pairs,
        [
            ("rollback", Some("khôi phục")),
            ("staging", None),
            ("A", Some("B=C")),
            ("keep", None)
        ]
    );
}

#[test]
fn a_transcript_is_one_line_per_row_with_its_translation_when_asked() {
    let row = |kind, source, start_ms, text: &str, translation: Option<&str>| Segment {
        seq: 0,
        kind,
        source,
        speaker: (source == MeetingSource::Client).then(|| "1".into()),
        start_ms,
        end_ms: start_ms,
        text: text.into(),
        translation: translation.map(Into::into),
    };
    let rows = [
        row(
            SegmentKind::Speech,
            MeetingSource::Client,
            12_000,
            " Hello.",
            Some("Xin chào."),
        ),
        row(SegmentKind::Gap, MeetingSource::Client, 60_000, "", None),
        row(
            SegmentKind::Speech,
            MeetingSource::Me,
            3_661_000,
            "Hi",
            None,
        ),
    ];
    assert_eq!(
        transcript_text(&rows, true),
        "[0:12] Client 1: Hello.\n    Xin chào.\n\
         [1:00] (Some speech was not transcribed)\n[1:01:01] Me: Hi\n"
    );
    assert!(!transcript_text(&rows, false).contains("Xin"));
}

#[test]
fn a_glossary_is_trimmed_and_checked() {
    let term = |s: &str, t: Option<&str>| Term {
        source: s.into(),
        target: t.map(Into::into),
    };
    let clean = clean_glossary(Glossary {
        description: " d ".into(),
        terms: vec![term(" API ", Some(" ")), term("  ", None)],
    })
    .unwrap();
    assert_eq!(clean.description, "d");
    assert_eq!(clean.terms, [term("API", None)]);
    let twice = Glossary {
        terms: vec![term("API", None), term("api", None)],
        ..Default::default()
    };
    assert!(clean_glossary(twice).unwrap_err().contains("api"));
    let big = Glossary {
        description: "x".repeat(8_001),
        ..Default::default()
    };
    assert!(clean_glossary(big).unwrap_err().contains("8000"));
}
