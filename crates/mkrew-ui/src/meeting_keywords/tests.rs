use gpui::Keystroke;
use mkrew_protocol::{GLOSSARY_CHARS_MAX, Glossary, Term};
use ulid::Ulid;

use super::{Focus, KeywordsDialog};
use crate::ime::{Composing, keys};
use crate::task_dialog::dialog_key;

fn term(s: &str) -> Term {
    Term {
        source: s.into(),
        target: None,
    }
}

fn dialog(terms: Vec<Term>) -> KeywordsDialog {
    let mut d = KeywordsDialog::new(Ulid::nil());
    d.loaded(Ok(Glossary {
        description: String::new(),
        terms,
    }));
    d
}

/// One key press as the shell gives it to the model; `held` is an auto-repeat.
fn press(d: &mut KeywordsDialog, key: &str, held: bool) {
    let stroke = Keystroke::parse(key).unwrap();
    d.key(&dialog_key(&stroke).unwrap(), held);
}

fn type_(d: &mut KeywordsDialog, text: &str) {
    for c in text.chars() {
        d.key(&crate::task_dialog::DialogKey::Insert(c.into()), false);
    }
}

#[test]
fn pasted_lines_become_rows_and_replace_an_empty_one() {
    let mut d = dialog(vec![]);
    assert!(d.paste("rollback plan = kế hoạch khôi phục\nstaging\n"));
    let g = d.glossary();
    assert_eq!(g.terms.len(), 2);
    assert_eq!(g.terms[0].target.as_deref(), Some("kế hoạch khôi phục"));
    assert_eq!(g.terms[1].target, None);
    assert!(!d.paste("one word"), "a single line goes into the field");
}

#[test]
fn a_term_listed_twice_or_too_much_text_cannot_be_saved() {
    let mut d = dialog(vec![term("API")]);
    assert_eq!(d.problem(), None);
    d.add("api");
    assert!(d.problem().unwrap().contains("listed twice"));
    let mut d = dialog(vec![]);
    d.add(&"x".repeat(GLOSSARY_CHARS_MAX));
    assert!(d.problem().is_some());
}

#[test]
fn a_selected_text_is_added_as_the_last_row_and_edits_are_dirty() {
    let mut d = dialog(vec![term("a")]);
    assert!(!d.is_dirty());
    d.add("  sprint goal ");
    assert_eq!(d.glossary().terms[1].source, "sprint goal");
    assert!(d.is_dirty());
    d.remove(1);
    assert!(!d.is_dirty());
}

/// Thirty terms by keyboard alone: English, Tab, Vietnamese, Enter; or English, Enter.
#[test]
fn rows_are_typed_one_after_another_without_the_mouse() {
    let mut d = dialog(vec![]);
    assert_eq!(d.focus, Focus::Description);
    press(&mut d, "enter", false);
    assert_eq!(d.focus, Focus::Source(0));
    press(&mut d, "enter", false);
    assert_eq!(d.focus, Focus::Source(0), "an empty row does not add one");
    type_(&mut d, "sprint");
    d.step(true);
    type_(&mut d, "chặng");
    press(&mut d, "enter", false);
    assert_eq!(d.focus, Focus::Source(1));
    type_(&mut d, "staging");
    press(&mut d, "enter", false);
    type_(&mut d, "API");
    let terms = d.glossary().terms;
    let sources: Vec<&str> = terms.iter().map(|t| t.source.as_str()).collect();
    assert_eq!(sources, ["sprint", "staging", "API"]);
    assert_eq!(terms[0].target.as_deref(), Some("chặng"));
    assert_eq!(terms[1].target, None);
}

#[test]
fn tab_walks_the_fields_and_leaves_them_at_the_ends_only() {
    let mut d = dialog(vec![term("a")]);
    d.focus = Focus::Description;
    assert!(d.at_edge(false));
    assert!(!d.at_edge(true));
    let mut walked = vec![d.focus];
    while !d.at_edge(true) {
        d.step(true);
        walked.push(d.focus);
    }
    // The empty row's English field is the last stop: nothing was typed to translate.
    assert_eq!(
        walked,
        [
            Focus::Description,
            Focus::Source(0),
            Focus::Target(0),
            Focus::Source(1),
        ]
    );
    d.step(false);
    assert_eq!(d.focus, Focus::Target(0));
    d.enter(true);
    assert_eq!(d.focus, Focus::Description);
    d.enter(false);
    assert_eq!(d.focus, Focus::Target(0));
}

#[test]
fn arrows_move_between_rows_in_the_same_column() {
    let mut d = dialog(vec![term("a"), term("b")]);
    d.focus = Focus::Target(1);
    press(&mut d, "up", false);
    assert_eq!(d.focus, Focus::Target(0));
    press(&mut d, "up", false);
    assert_eq!(d.focus, Focus::Description);
    press(&mut d, "down", false);
    assert_eq!(d.focus, Focus::Source(0));
    press(&mut d, "down", false);
    press(&mut d, "down", false);
    press(&mut d, "down", false);
    assert_eq!(d.focus, Focus::Source(2), "the row to type in is the last");
}

#[test]
fn backspace_removes_an_empty_row_but_never_while_held() {
    let mut d = dialog(vec![term("a"), term("b")]);
    d.focus = Focus::Source(1);
    press(&mut d, "backspace", false);
    assert_eq!(d.rows.len(), 2, "it deleted the last char only");
    press(&mut d, "backspace", true);
    assert_eq!(d.rows.len(), 2, "a held key stops at the empty field");
    press(&mut d, "backspace", false);
    assert_eq!(d.rows.len(), 1);
    assert_eq!(d.focus, Focus::Target(0));
    // In the row to type in there is nothing to remove: it steps back.
    d.focus = Focus::Source(1);
    press(&mut d, "backspace", false);
    assert_eq!((d.rows.len(), d.focus), (1, Focus::Target(0)));
}

#[test]
fn the_selected_text_of_a_listed_term_goes_to_that_row() {
    let mut d = dialog(vec![term("API"), term("staging")]);
    d.offer(" api ");
    assert_eq!(d.focus, Focus::Target(0));
    assert!(!d.is_dirty());
    d.offer("rollback");
    assert_eq!((d.rows.len(), d.focus), (3, Focus::Target(2)));
}

#[test]
fn the_row_a_refusal_names_is_the_later_one() {
    let mut d = dialog(vec![term("API"), term("staging")]);
    assert_eq!(d.flagged(), None);
    d.add("api");
    assert_eq!(d.flagged(), Some(2));
    d.remove(2);
    d.error = Some("The keyword \"staging\" is listed twice.".into());
    assert_eq!(d.flagged(), Some(1), "the daemon names a row the same way");
    d.error = Some("database is locked".into());
    assert_eq!(d.flagged(), None);
    assert_eq!(d.glossary().terms.len(), 2, "a refusal keeps the text");
}

#[test]
fn a_vietnamese_word_without_an_english_one_is_not_dropped_silently() {
    let mut d = dialog(vec![]);
    d.focus = Focus::Target(0);
    type_(&mut d, "khôi phục");
    assert!(d.is_dirty());
    assert!(d.problem().is_some());
    assert_eq!(d.flagged(), Some(0));
}

#[test]
fn the_counter_wakes_at_nine_tenths() {
    let mut d = dialog(vec![]);
    d.add(&"x".repeat(GLOSSARY_CHARS_MAX / 10 * 3 - 1));
    assert!(!d.near_full());
    d.add("y");
    assert!(d.near_full());
    assert!(d.problem().is_none());
}

/// Telex composes across fields of one focus handle: after Tab the shell forgets the marks, so
/// composing in the next field erases nothing of the one before; within a field the row that
/// comes to exist keeps being composed in.
#[test]
fn composing_in_the_next_field_never_erases_the_one_before() {
    let mut d = dialog(vec![]);
    d.focus = Focus::Source(0);
    let composing = Composing::<u8>::default();
    let ime = |d: &mut KeywordsDialog, text: &str| {
        for keystroke in keys(composing.marked_for(&1), None, text, true) {
            d.key(&dialog_key(&keystroke).unwrap(), false);
        }
    };
    // What the dialog does after a key and before a frame.
    let moved = |d: &KeywordsDialog| {
        if d.field_changed() {
            composing.forget();
        }
    };
    moved(&d);
    ime(&mut d, "ho");
    moved(&d);
    ime(&mut d, "họp");
    moved(&d);
    d.step(true);
    moved(&d);
    ime(&mut d, "họ");
    ime(&mut d, "họp");
    let term = &d.glossary().terms[0];
    assert_eq!(term.source, "họp");
    assert_eq!(term.target.as_deref(), Some("họp"));
}

/// A row removed by its key: the next one takes its place, with other text in the same field.
#[test]
fn a_removed_row_changes_the_field_under_the_caret() {
    let mut d = dialog(vec![term("a"), term("b")]);
    d.focus = Focus::Source(0);
    assert!(d.field_changed());
    type_(&mut d, "x");
    assert!(!d.field_changed(), "typing stays in the field");
    d.remove(0);
    assert_eq!(d.focus, Focus::Source(0));
    assert!(d.field_changed());
}

#[test]
fn the_edited_row_of_a_pair_is_marked_once_the_caret_leaves_it() {
    let mut d = dialog(vec![term("API"), term("staging"), term("web")]);
    d.focus = Focus::Source(0);
    d.input_mut(Focus::Source(0)).select_all();
    type_(&mut d, "web");
    assert_eq!(d.flagged(), Some(0), "not the far row");
    assert_eq!(d.marked(), None, "still being typed");
    assert!(
        d.reason().unwrap().contains("listed twice"),
        "the foot says why"
    );
    d.step(true);
    assert_eq!(d.marked(), None, "the same row");
    press(&mut d, "enter", false);
    assert_eq!(d.marked().unwrap().0, 0);
}

#[test]
fn a_save_asked_for_marks_the_row_under_the_caret() {
    let mut d = dialog(vec![term("API")]);
    d.focus = Focus::Source(1);
    type_(&mut d, "api");
    assert_eq!(d.marked(), None);
    d.tried();
    assert_eq!(d.marked().unwrap().0, 1);
    type_(&mut d, " gateway");
    assert_eq!(d.marked(), None);
}

#[test]
fn a_paste_without_a_term_goes_into_the_field() {
    let mut d = dialog(vec![]);
    assert!(!d.paste("="));
    assert!(!d.paste("= nghĩa\n= khác"));
    assert!(d.rows.is_empty());
}

#[test]
fn what_keeps_save_off_is_said_before_an_old_refusal() {
    let mut d = dialog(vec![term("API")]);
    d.add("api");
    d.error = Some("The connection was lost.".into());
    assert!(d.reason().unwrap().contains("listed twice"));
    assert_eq!(d.marked().map(|(row, _)| row), Some(1));
    let mut d = KeywordsDialog::new(Ulid::nil());
    d.loaded(Err("database is locked".into()));
    assert_eq!(d.reason().as_deref(), Some("database is locked"));
}
