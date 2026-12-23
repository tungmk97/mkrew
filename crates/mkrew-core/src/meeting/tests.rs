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
    s.step(&[word(&"a".repeat(241), 0, 100, "1")]);
    // Long, but not at a sentence end: still the same segment.
    assert_eq!(s.step(&[word(" b.", 100, 200, "1")]).changed[0].0, 0);
    assert_eq!(s.step(&[word(" Next", 200, 300, "1")]).changed[0].0, 1);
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
    assert_eq!(step.pending, [(Some("2".into()), "And the".to_owned())]);
    assert!(s.step(&[]).pending.is_empty());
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
