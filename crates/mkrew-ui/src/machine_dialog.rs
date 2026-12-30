//! "Connect to a computer" and "Edit <name>" (spec 2026-12-30 §4): the fields, the suggested
//! name, the check in flight and its failure. Pure and tested headlessly;
//! `shell/machine_dialog.rs` draws it, runs the check and saves.

use ulid::Ulid;

use crate::base_dialog::Key;
use crate::connect::MachineError;
use crate::machines::{Field, Invalid, MAX_NAME, Machine, Machines};
use crate::text_box::Input;

/// Why a check or a save did not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub reason: String,
    pub hint: Option<String>,
    /// The other computer has no `mk` on its PATH: the mk path is what to fill in.
    pub mk_missing: bool,
}

impl Failure {
    /// A failure without advice (the machine list, another version).
    pub fn plain(reason: String) -> Self {
        Self {
            reason,
            hint: None,
            mk_missing: false,
        }
    }
}

impl From<MachineError> for Failure {
    fn from(error: MachineError) -> Self {
        match error {
            MachineError::Unreachable {
                reason,
                hint,
                mk_missing,
            } => Self {
                reason,
                hint,
                mk_missing,
            },
            MachineError::Version(reason) => Self::plain(reason),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MachineDialog {
    pub host: Input,
    pub name: Input,
    pub mk: Input,
    /// The field the keyboard edits.
    pub field: Field,
    /// The mk path is shown.
    pub advanced: bool,
    /// The machine being edited; its name stays (the window's files are stored under it).
    pub editing: Option<String>,
    /// Opened from Settings → Machines, which comes back when this closes.
    pub back_to_settings: bool,
    /// What was refused, shown under its field.
    pub invalid: Option<Invalid>,
    /// Why the last check failed; "Save anyway" shows with it.
    pub failure: Option<Failure>,
    /// The user typed a name: it no longer follows the host.
    name_typed: bool,
    /// The check in flight. Unique over all dialogs, so an answer to a closed one matches none.
    check: Option<Ulid>,
}

impl MachineDialog {
    pub fn connect(back_to_settings: bool) -> Self {
        Self {
            host: Input::default(),
            name: Input::default(),
            mk: Input::default(),
            field: Field::Host,
            advanced: false,
            editing: None,
            back_to_settings,
            invalid: None,
            failure: None,
            name_typed: false,
            check: None,
        }
    }

    pub fn edit(machine: &Machine, back_to_settings: bool) -> Self {
        Self {
            host: machine.host.as_str().into(),
            name: machine.name.as_str().into(),
            mk: machine.mk.clone().unwrap_or_default().into(),
            advanced: machine.mk.is_some(),
            editing: Some(machine.name.clone()),
            ..Self::connect(back_to_settings)
        }
    }

    /// The fields in Tab order.
    fn fields(&self) -> Vec<Field> {
        let mut fields = vec![Field::Host];
        if self.editing.is_none() {
            fields.push(Field::Name);
        }
        if self.advanced {
            fields.push(Field::Mk);
        }
        fields
    }

    /// Tab (`forward`) / Shift+Tab has no field left in that direction.
    pub fn at_edge(&self, forward: bool) -> bool {
        let fields = self.fields();
        let edge = if forward {
            fields.last()
        } else {
            fields.first()
        };
        edge == Some(&self.field)
    }

    /// Tab / Shift+Tab between the fields (not at an edge).
    pub fn step(&mut self, forward: bool) {
        let fields = self.fields();
        let at = fields.iter().position(|f| *f == self.field).unwrap_or(0);
        let to = if forward { at + 1 } else { at.wrapping_sub(1) };
        self.field = fields.get(to).copied().unwrap_or(self.field);
    }

    /// The keyboard came back from the buttons: Tab lands on the first field, Shift+Tab on the
    /// last.
    pub fn enter(&mut self, forward: bool) {
        let fields = self.fields();
        let field = if forward {
            fields.first()
        } else {
            fields.last()
        };
        self.field = field.copied().unwrap_or(self.field);
    }

    pub fn input(&self, field: Field) -> &Input {
        match field {
            Field::Host => &self.host,
            Field::Name => &self.name,
            Field::Mk => &self.mk,
        }
    }

    fn input_mut(&mut self, field: Field) -> &mut Input {
        match field {
            Field::Host => &mut self.host,
            Field::Name => &mut self.name,
            Field::Mk => &mut self.mk,
        }
    }

    /// A click in `field`; the read-only name of an edit takes none.
    pub fn click(&mut self, field: Field, at: usize, extend: bool, clicks: usize) {
        if self.checking() || !self.fields().contains(&field) {
            return;
        }
        self.field = field;
        self.input_mut(field).click(at, extend, clicks);
    }

    /// Edits the focused field; `true` when its text changed.
    pub fn key(&mut self, key: &Key) -> bool {
        if self.checking() {
            return false;
        }
        let field = self.field;
        match key {
            Key::Edit(key) => {
                let changed = self.input_mut(field).edit(key);
                self.changed(changed)
            }
            Key::Insert(text) => self.insert(text),
            Key::Close | Key::Save | Key::Paste => false,
        }
    }

    /// Typed or pasted text (every field is one line).
    pub fn insert(&mut self, text: &str) -> bool {
        if self.checking() {
            return false;
        }
        let line: String = text.chars().filter(|c| !matches!(c, '\r' | '\n')).collect();
        let field = self.field;
        let changed = self.input_mut(field).insert(&line);
        self.changed(changed)
    }

    /// After an edit: the shown failure was about the old text, and an untouched name follows
    /// the host.
    fn changed(&mut self, changed: bool) -> bool {
        if !changed {
            return false;
        }
        self.invalid = None;
        self.failure = None;
        match self.field {
            Field::Name => self.name_typed = true,
            Field::Host if self.editing.is_none() && !self.name_typed => {
                self.name = suggested_name(&self.host).into();
            }
            Field::Host | Field::Mk => {}
        }
        true
    }

    pub fn toggle_advanced(&mut self) {
        self.advanced = !self.advanced;
        self.field = if self.advanced {
            Field::Mk
        } else {
            Field::Host
        };
    }

    pub fn checking(&self) -> bool {
        self.check.is_some()
    }

    /// The machine as it would be saved into `machines`; `None` when a field is refused (it
    /// then has the keyboard and its message).
    pub fn validate(&mut self, machines: &Machines) -> Option<Machine> {
        // The name follows the host, so an empty host is what is missing, not the name.
        if self.host.trim().is_empty() {
            self.refused(Invalid {
                field: Field::Host,
                message: "Enter the SSH host (name, user@host or a ~/.ssh/config alias).".into(),
            });
            return None;
        }
        let typed = Machine {
            name: self.name.to_string(),
            host: self.host.to_string(),
            mk: Some(self.mk.to_string()),
        };
        let mut machines = machines.clone();
        let saved = match &self.editing {
            Some(name) => machines.update(name, typed),
            None => machines.add(typed),
        };
        if let Err(invalid) = saved {
            self.refused(invalid);
            return None;
        }
        match &self.editing {
            Some(name) => machines.get(name).cloned(),
            None => machines.list.pop(),
        }
    }

    /// Starts a check: its id and the machine to try. `None` while one runs or a field is
    /// refused.
    pub fn begin(&mut self, machines: &Machines) -> Option<(Ulid, Machine)> {
        if self.checking() {
            return None;
        }
        let machine = self.validate(machines)?;
        let id = Ulid::new();
        self.invalid = None;
        self.failure = None;
        self.check = Some(id);
        Some((id, machine))
    }

    /// Whether `id` is the check in flight.
    pub fn is_mine(&self, id: Ulid) -> bool {
        self.check == Some(id)
    }

    /// The check or the save did not work: the text stays and can be corrected.
    pub fn failed(&mut self, failure: Failure) {
        self.check = None;
        if failure.mk_missing {
            self.advanced = true;
        }
        self.invalid = None;
        self.failure = Some(failure);
    }

    /// A field is refused: it takes the keyboard.
    pub fn refused(&mut self, invalid: Invalid) {
        self.check = None;
        if invalid.field == Field::Mk {
            self.advanced = true;
        }
        if self.editing.is_none() || invalid.field != Field::Name {
            self.field = invalid.field;
        }
        self.failure = None;
        self.invalid = Some(invalid);
    }
}

/// The host without its `user@`, cut to the longest name a machine may have.
fn suggested_name(host: &str) -> String {
    let host = host.trim();
    let host = host.rsplit_once('@').map_or(host, |(_, host)| host);
    host.chars().take(MAX_NAME).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unreachable(reason: &str) -> Failure {
        Failure {
            reason: reason.into(),
            hint: None,
            mk_missing: false,
        }
    }

    #[test]
    fn the_name_follows_the_host_until_it_is_typed() {
        let mut d = MachineDialog::connect(false);
        d.insert("me@home-pc");
        assert_eq!(d.name.as_str(), "home-pc");
        d.step(true);
        d.insert(" 2");
        d.step(false);
        d.insert(".local");
        assert_eq!(d.name.as_str(), "home-pc 2");
        assert_eq!(suggested_name(&"h".repeat(60)).len(), MAX_NAME);
        assert_eq!(suggested_name("office"), "office");
    }

    #[test]
    fn a_late_answer_matches_neither_the_next_check_nor_a_new_dialog() {
        let machines = Machines::default();
        let mut first = MachineDialog::connect(false);
        first.insert("home");
        let (old, machine) = first.begin(&machines).unwrap();
        assert_eq!((machine.name.as_str(), machine.mk), ("home", None));
        assert!(first.begin(&machines).is_none(), "one check at a time");
        assert!(!first.insert("x"), "the fields are locked meanwhile");

        let mut second = MachineDialog::connect(false);
        second.insert("home");
        let (new, _) = second.begin(&machines).unwrap();
        assert!(!second.is_mine(old));
        assert!(second.is_mine(new));
    }

    #[test]
    fn a_failure_keeps_the_text_and_an_edit_clears_it() {
        let mut d = MachineDialog::connect(false);
        d.insert("home");
        d.begin(&Machines::default()).unwrap();
        d.failed(unreachable("Permission denied (publickey)."));
        assert!(!d.checking() && !d.advanced);
        assert_eq!(d.host.as_str(), "home");
        d.insert("2");
        assert_eq!(d.failure, None);
    }

    #[test]
    fn a_missing_mk_opens_advanced() {
        let mut d = MachineDialog::connect(false);
        d.failed(Failure {
            mk_missing: true,
            ..unreachable("CategoryInfo : ObjectNotFound: (mk:String) [], CommandNotFoundException")
        });
        assert!(d.advanced);
        d.toggle_advanced();
        assert_eq!((d.advanced, d.field), (false, Field::Host));
    }

    #[test]
    fn a_refused_field_takes_the_keyboard() {
        let mut machines = Machines::default();
        let mut d = MachineDialog::connect(false);
        assert!(d.begin(&machines).is_none());
        assert_eq!(d.invalid.as_ref().unwrap().field, Field::Host);
        machines
            .add(Machine {
                name: "home".into(),
                host: "h".into(),
                mk: None,
            })
            .unwrap();
        let mut d = MachineDialog::connect(false);
        d.insert("me@home");
        assert!(d.begin(&machines).is_none());
        assert_eq!(d.invalid.as_ref().unwrap().field, Field::Name);
        assert!(!d.checking());
        // One message at a time: the newest.
        d.failed(unreachable("machines.toml: broken"));
        assert_eq!(d.invalid, None);
        assert!(d.begin(&machines).is_none());
        assert_eq!(d.failure, None);
    }

    #[test]
    fn an_edit_keeps_the_name_out_of_reach_and_accepts_itself() {
        let home = Machine {
            name: "Home PC".into(),
            host: "home".into(),
            mk: Some("/opt/mk".into()),
        };
        let mut machines = Machines::default();
        machines.add(home.clone()).unwrap();
        let mut d = MachineDialog::edit(&home, true);
        assert!(d.advanced);
        d.click(Field::Name, 0, false, 1);
        assert_eq!(d.field, Field::Host);
        d.step(true);
        assert_eq!(d.field, Field::Mk);
        assert!(d.at_edge(true));
        d.step(false);
        d.insert("2");
        let (_, machine) = d.begin(&machines).unwrap();
        assert_eq!(machine.name, "Home PC");
        assert_ne!(machine.host, "home");
    }
}
