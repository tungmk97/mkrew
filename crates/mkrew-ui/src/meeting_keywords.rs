//! The Keywords dialog without its window (spec 2026-12-23 section 9.5).

use std::cell::Cell;

use mkrew_core::meeting::{clean_glossary, glossary_size, parse_terms};
use mkrew_protocol::{GLOSSARY_CHARS_MAX, Glossary, Term};
use ulid::Ulid;

use crate::editor::Motion;
use crate::task_dialog::DialogKey;
use crate::text_box::{Input, TextBox};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Focus {
    #[default]
    Description,
    /// A row's English field; `rows.len()` is the empty row to type the next keyword in.
    Source(usize),
    /// A row's Vietnamese field, likewise.
    Target(usize),
}

impl Focus {
    pub fn row(self) -> Option<usize> {
        match self {
            Focus::Description => None,
            Focus::Source(row) | Focus::Target(row) => Some(row),
        }
    }
}

pub struct KeywordsDialog {
    pub project: Ulid,
    pub description: TextBox,
    pub rows: Vec<(Input, Input)>,
    /// The row after the last one, always empty: it joins `rows` with its first character.
    next: (Input, Input),
    pub focus: Focus,
    /// `glossary.get` or `glossary.save` is out.
    pub busy: bool,
    pub error: Option<String>,
    /// What the daemon holds; `None` until it answered, and nothing can be saved before.
    stored: Option<Glossary>,
    /// The row last typed in: of a keyword listed twice it is the one to mark.
    edited: Option<usize>,
    /// Save was asked for with a problem, and nothing was typed since.
    tried: bool,
    /// Rows removed so far: the row that takes a removed one's place is another field.
    removed: u32,
    /// What [`Self::field_changed`] last saw.
    seen: Cell<(Focus, u32)>,
}

impl KeywordsDialog {
    pub fn new(project: Ulid) -> Self {
        Self {
            project,
            description: TextBox::default(),
            rows: Vec::new(),
            next: Default::default(),
            focus: Focus::Description,
            busy: true,
            error: None,
            stored: None,
            edited: None,
            tried: false,
            removed: 0,
            seen: Cell::default(),
        }
    }

    /// With keywords there, the next one is what the dialog is opened for.
    pub fn loaded(&mut self, answer: Result<Glossary, String>) {
        self.busy = false;
        match answer {
            Ok(glossary) => {
                self.description = TextBox::from(glossary.description.as_str());
                self.rows = glossary.terms.iter().map(row).collect();
                self.focus = if glossary.description.is_empty() && self.rows.is_empty() {
                    Focus::Description
                } else {
                    Focus::Source(self.rows.len())
                };
                self.error = None;
                self.stored = Some(glossary);
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn is_loaded(&self) -> bool {
        self.stored.is_some()
    }

    /// The fields as they would be saved; rows without an English term are left out.
    pub fn glossary(&self) -> Glossary {
        let terms = (self.rows.iter())
            .map(|(source, target)| Term {
                source: source.as_str().trim().to_owned(),
                target: Some(target.as_str().trim().to_owned()).filter(|t| !t.is_empty()),
            })
            .filter(|term| !term.source.is_empty())
            .collect();
        Glossary {
            description: self.description.text().trim().to_owned(),
            terms,
        }
    }

    pub fn size(&self) -> usize {
        glossary_size(&self.glossary())
    }

    /// The counter has something to say from nine tenths of the limit.
    pub fn near_full(&self) -> bool {
        self.size() * 10 >= GLOSSARY_CHARS_MAX * 9
    }

    /// Why Save does not work now.
    pub fn problem(&self) -> Option<String> {
        if self.stored.is_none() {
            return Some("The keywords are not loaded.".into());
        }
        if self.orphan().is_some() {
            return Some("A Vietnamese word has no English term.".into());
        }
        clean_glossary(self.glossary()).err()
    }

    /// A row that Save would drop.
    fn orphan(&self) -> Option<usize> {
        (self.rows.iter())
            .position(|(s, t)| s.as_str().trim().is_empty() && !t.as_str().trim().is_empty())
    }

    /// Why nothing can be saved, or why the daemon did not save: the foot says it.
    pub fn reason(&self) -> Option<String> {
        // What keeps Save off comes before an old refusal, but not before a failed read.
        match self.stored {
            Some(_) => self.problem().or_else(|| self.error.clone()),
            None => self.error.clone().or_else(|| self.problem()),
        }
    }

    /// The row to mark and what to say under it. The row under the caret waits until the caret
    /// leaves it or Save is asked for: a word on its way is no mistake.
    pub fn marked(&self) -> Option<(usize, String)> {
        let row = self.flagged()?;
        let typing = self.focus.row() == Some(row) && self.error.is_none() && !self.tried;
        self.reason().filter(|_| !typing).map(|why| (row, why))
    }

    /// Ctrl+Enter or a Save button while there is a problem.
    pub fn tried(&mut self) {
        self.tried = true;
    }

    /// Whether the field under the caret is another one than the last time this was asked.
    /// All fields share one keyboard: what the input method composes must be forgotten then.
    pub fn field_changed(&self) -> bool {
        let now = (self.focus, self.removed);
        self.seen.replace(now) != now
    }

    /// The row that `problem` or the daemon's refusal is about, if it names one.
    pub fn flagged(&self) -> Option<usize> {
        if let Some(orphan) = self.orphan() {
            return Some(orphan);
        }
        let said = self.reason()?;
        let (from, to) = (said.find('"')? + 1, said.rfind('"')?);
        let named = said.get(from..to)?.to_lowercase();
        let is_named = |row: usize| {
            (self.rows.get(row)).is_some_and(|(s, _)| s.as_str().trim().to_lowercase() == named)
        };
        (self.edited.into_iter().chain(self.focus.row()))
            .find(|row| is_named(*row))
            .or_else(|| (0..self.rows.len()).rev().find(|row| is_named(*row)))
    }

    pub fn is_dirty(&self) -> bool {
        (self.stored.as_ref())
            .is_some_and(|stored| *stored != self.glossary() || self.orphan().is_some())
    }

    pub fn add(&mut self, source: &str) {
        self.rows
            .push((Input::from(source.trim()), Input::default()));
        self.edited = Some(self.rows.len() - 1);
        self.focus = Focus::Target(self.rows.len() - 1);
    }

    /// A text picked in the transcript: a new row, or the row that lists it already.
    pub fn offer(&mut self, source: &str) {
        let wanted = source.trim().to_lowercase();
        let listed =
            (self.rows.iter()).position(|(s, _)| s.as_str().trim().to_lowercase() == wanted);
        match listed {
            Some(row) => self.focus = Focus::Target(row),
            None => self.add(source),
        }
    }

    /// Many lines, or one with `=`, become rows; anything else belongs in the field.
    pub fn paste(&mut self, text: &str) -> bool {
        if text.trim().lines().count() < 2 && !text.contains('=') {
            return false;
        }
        let terms = parse_terms(text);
        if terms.is_empty() {
            return false;
        }
        self.rows
            .retain(|(s, t)| !s.as_str().trim().is_empty() || !t.as_str().trim().is_empty());
        self.rows.extend(terms.iter().map(row));
        (self.edited, self.tried) = (None, false);
        self.focus = Focus::Source(self.rows.len());
        true
    }

    /// The keyboard goes to the row that takes its place.
    pub fn remove(&mut self, index: usize) {
        if index >= self.rows.len() {
            return;
        }
        self.rows.remove(index);
        self.removed += 1;
        self.edited = (self.edited)
            .filter(|at| *at != index)
            .map(|at| if at > index { at - 1 } else { at });
        self.focus = match self.focus {
            Focus::Source(at) if at > index => Focus::Source(at - 1),
            Focus::Target(at) if at > index => Focus::Target(at - 1),
            other => other,
        };
    }

    /// The text of the field `focus`.
    pub fn input(&self, focus: Focus) -> &Input {
        let pair = |row| self.rows.get(row).unwrap_or(&self.next);
        match focus {
            Focus::Description => self.description.input(),
            Focus::Source(row) => &pair(row).0,
            Focus::Target(row) => &pair(row).1,
        }
    }

    fn input_mut(&mut self, focus: Focus) -> &mut Input {
        let next = &mut self.next;
        match focus {
            Focus::Description => self.description.input_mut(),
            Focus::Source(row) => &mut self.rows.get_mut(row).unwrap_or(next).0,
            Focus::Target(row) => &mut self.rows.get_mut(row).unwrap_or(next).1,
        }
    }

    /// After a key in a field: the row to type in becomes a real one once it holds something.
    fn settle(&mut self) {
        (self.edited, self.tried) = (self.focus.row().or(self.edited), false);
        if !self.next.0.is_empty() || !self.next.1.is_empty() {
            self.rows.push(std::mem::take(&mut self.next));
        }
    }

    pub fn click(&mut self, focus: Focus, at: usize, extend: bool, clicks: usize) {
        self.focus = focus;
        self.input_mut(focus).click(at, extend, clicks);
    }

    /// Tab (`forward`) and Shift+Tab: the description, then each row's two fields.
    pub fn step(&mut self, forward: bool) {
        let last = self.rows.len();
        self.focus = match (self.focus, forward) {
            (Focus::Description, true) => Focus::Source(0),
            (Focus::Source(row), true) => Focus::Target(row),
            (Focus::Target(row), true) => Focus::Source((row + 1).min(last)),
            (Focus::Target(row), false) => Focus::Source(row),
            (Focus::Source(row), false) if row > 0 => Focus::Target(row - 1),
            (_, false) => Focus::Description,
        };
    }

    /// Whether Tab leaves the fields for the buttons.
    pub fn at_edge(&self, forward: bool) -> bool {
        match self.focus {
            Focus::Description => !forward,
            // The empty row's English field: nothing is typed there, so Tab does not ask for
            // its Vietnamese one.
            Focus::Source(row) => forward && row == self.rows.len() && !self.rows.is_empty(),
            Focus::Target(row) => forward && row >= self.rows.len(),
        }
    }

    /// Tab back into the fields from the buttons.
    pub fn enter(&mut self, forward: bool) {
        self.focus = if forward {
            Focus::Description
        } else {
            match self.rows.len() {
                0 => Focus::Target(0),
                len => Focus::Target(len - 1),
            }
        };
    }

    /// An editing key for the focused field; the caller keeps Esc, Ctrl+Enter, Tab and the
    /// clipboard. `held`: an auto-repeat, which never removes a row.
    pub fn key(&mut self, key: &DialogKey, held: bool) {
        let focus = self.focus;
        match key {
            DialogKey::Insert(text) => {
                self.input_mut(focus).insert(text);
                self.settle();
            }
            // The next keyword, whichever column the caret is in.
            DialogKey::Enter => {
                let next = focus.row().map_or(0, |row| (row + 1).min(self.rows.len()));
                self.focus = Focus::Source(next);
            }
            DialogKey::Move {
                motion: motion @ (Motion::Up | Motion::Down),
                extend: false,
            } => self.move_row(*motion == Motion::Down, key),
            DialogKey::Backspace | DialogKey::DeleteWord if self.on_empty_row() => {
                let row = focus.row().unwrap_or_default();
                if held {
                    return;
                }
                if row < self.rows.len() {
                    self.remove(row);
                }
                self.focus = row.checked_sub(1).map_or(Focus::Description, Focus::Target);
            }
            key => {
                let changed = self.input_mut(focus).edit(key);
                if changed {
                    self.settle();
                }
            }
        }
    }

    fn on_empty_row(&self) -> bool {
        self.focus.row().is_some_and(|row| {
            self.input(Focus::Source(row)).is_empty() && self.input(Focus::Target(row)).is_empty()
        })
    }

    /// ↑ / ↓: the same column of the row above or below. Inside the description they move
    /// between its lines.
    fn move_row(&mut self, down: bool, key: &DialogKey) {
        let last = self.rows.len();
        self.focus = match self.focus {
            Focus::Description => {
                let input = self.description.input();
                if !down || input.as_str()[input.cursor()..].contains('\n') {
                    self.description.edit(key);
                    return;
                }
                Focus::Source(0)
            }
            Focus::Source(row) if down => Focus::Source((row + 1).min(last)),
            Focus::Target(row) if down => Focus::Target((row + 1).min(last)),
            Focus::Source(row) => row.checked_sub(1).map_or(Focus::Description, Focus::Source),
            Focus::Target(row) => row.checked_sub(1).map_or(Focus::Description, Focus::Target),
        };
    }
}

fn row(term: &Term) -> (Input, Input) {
    (
        Input::from(term.source.as_str()),
        Input::from(term.target.as_deref().unwrap_or("")),
    )
}

#[cfg(test)]
mod tests;
