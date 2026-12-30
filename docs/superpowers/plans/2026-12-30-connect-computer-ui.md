# Connect to a computer UI Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Let the user connect to another computer from the workspace switcher, with a checked dialog, and make every window say which computer it is on.

**Architecture:** Pure models (`machines.rs`, new `machine_dialog.rs`) decide titles, validation and dialog state and are tested headlessly. `shell/machine_dialog.rs` draws the dialog and runs the existing `connect_machine` off the UI thread. The inline form of Settings → Machines is deleted; all entry points open the one dialog.

**Tech Stack:** Rust, GPUI, `ulid`, `toml`. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-30-connect-computer-ui-design.md`

## Global Constraints

- One window per computer; SSH is the only transport; no protocol change; no migration.
- Copy, verbatim: `This computer`, `Other computers`, `Connect to a computer…`, `Save anyway`, `The other computer needs Mkrew, an SSH server and this computer's SSH key.`
- Colors, spacing, radius and font sizes come from `theme.rs`; clickable elements are widgets of `shell/widgets.rs` or use `.pressable(..)`.
- No test runs `ssh` or uses the network.
- No `unwrap`/`expect` outside tests. Never use the em dash.
- Work in a worktree. Stage only your own hunks. Never push.
- Before a commit: `cargo fmt --all` and `cargo clippy -p mkrew-ui --all-targets -- -D warnings`.
- Check free space on C: before the first build; stop and report below 10 GB.
- E2E: the project has no `e2e/` folder and this is not a web UI, so no e2e gate applies.

## Review Focus

1. A check that is cancelled, followed by a new dialog: the old answer must not save, open or fail the new dialog (Task 2, `a_late_answer_...`).
2. `machines.toml` edited by hand while the dialog is open: the save works on the file as it is now, and a broken file is never written (Task 3 reads it again; Task 2 covers `update` on a missing machine).
3. A window opened for a machine that is no longer listed: it must not say `This computer` (Task 1, step 5).
4. Edit while the window asks about unsaved files: a window closed much later must not open again by itself (Task 3, `REOPEN_WITHIN`).
5. Unsaved prompt text in Settings when the dialog opens from there: it must be asked about, not dropped (Task 3, step 5).

## File Structure

| File | Responsibility |
| --- | --- |
| `crates/mkrew-ui/src/machines.rs` | list, validation, `update`, titles, switcher part, dots |
| `crates/mkrew-ui/src/machine_dialog.rs` (new) | dialog state, pure |
| `crates/mkrew-ui/src/launcher.rs` | `restart` |
| `crates/mkrew-ui/src/shell/machine_dialog.rs` (new) | dialog drawing, check, save |
| `crates/mkrew-ui/src/shell/machines.rs` | Machines page, reopening after an edit |
| `crates/mkrew-ui/src/shell/chrome.rs` | chip, switcher rows |

---

### Task 1: Every window names its computer

**Files:**
- Create: `icon/lucide/monitor.svg`
- Modify: `crates/mkrew-ui/src/icons.rs`, `crates/mkrew-ui/src/machines.rs`, `crates/mkrew-ui/src/main.rs:268-282,397-412`, `crates/mkrew-ui/src/shell/connection.rs:35,321,697,1673-1678`, `crates/mkrew-ui/src/shell/chrome.rs:305-375,578-617`, `crates/mkrew-ui/src/shell/space_render.rs:97-110`, `crates/mkrew-ui/src/shell/detached_render.rs:53-62`, `crates/mkrew-ui/src/shell/detached_actions.rs:55-65`, `crates/mkrew-ui/src/shell/window_mode.rs:151`
- Test: `crates/mkrew-ui/src/machines.rs`

**Interfaces:**
- Produces: `machines::TitleOf<'a> { App, Workspace(&'a str), Tab(&'a str) }`, `machines::window_title(of: TitleOf<'_>, machine: Option<&str>) -> String`, `Icon::Monitor`, `Shell::computer_chip(&self, &Theme) -> Stateful<Div>`, `Target::Missing { name: String, text: String }`.

- [ ] **Step 1: Write the failing test** in `machines.rs` `mod tests`

```rust
#[test]
fn every_window_title_names_its_computer() {
    let cases = [
        (TitleOf::App, None, "Mkrew - This computer"),
        (TitleOf::App, Some("Home PC"), "Mkrew - Home PC"),
        (TitleOf::Workspace("shop"), None, "shop - This computer - Mkrew"),
        (TitleOf::Workspace("shop"), Some("Home PC"), "shop - Home PC - Mkrew"),
        (TitleOf::Tab("Fix login"), None, "Fix login - This computer"),
        (TitleOf::Tab("Fix login"), Some("Home PC"), "Fix login - Home PC"),
    ];
    for (of, machine, title) in cases {
        assert_eq!(window_title(of, machine), title);
    }
}
```

- [ ] **Step 2: Run it**

Run: `cargo test -p mkrew-ui --lib machines::tests::every_window_title`
Expected: does not compile, `TitleOf` not found.

- [ ] **Step 3: Implement** in `machines.rs`, after `same_name`

```rust
/// What a window shows, for its OS title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleOf<'a> {
    /// The one window with every workspace, or a window with nothing to name yet.
    App,
    /// A window per workspace (ADR 0115).
    Workspace(&'a str),
    /// The active tab of a detached window.
    Tab(&'a str),
}

/// The OS title (taskbar, Alt+Tab): it always names the computer, `None` = this one.
pub fn window_title(of: TitleOf<'_>, machine: Option<&str>) -> String {
    let computer = machine.unwrap_or(THIS_COMPUTER);
    match of {
        TitleOf::App => format!("Mkrew - {computer}"),
        TitleOf::Workspace(name) => format!("{name} - {computer} - Mkrew"),
        TitleOf::Tab(title) => format!("{title} - {computer}"),
    }
}
```

- [ ] **Step 4: Run the test again.** Expected: PASS.

- [ ] **Step 5: Keep the name of a missing machine**

`machine_name()` returns `None` for `Target::Missing`, which would make the chip say `This computer`.
In `main.rs` change the variant and its construction:

```rust
    /// `--machine` named a machine that is not in the list (or the list is broken): its name
    /// for the title and the chip, and the text to show, nothing else.
    Missing { name: String, text: String },
```

```rust
        Launch::Local { .. } => (
            Target::Local,
            window_title(TitleOf::App, None),
        ),
```

```rust
                Err(text) => Target::Missing {
                    name: name.clone(),
                    text,
                },
            };
            (target, window_title(TitleOf::App, Some(name)))
```

Import `TitleOf` and `window_title` next to `Machine` in `main.rs`.
In `connection.rs`: line 35 `Target::Local | Target::Missing { .. } => None`, line 321 `Target::Missing { text, .. } => Status::NoMachine(text.clone())`, line 697 `Target::Missing { .. } => return`, and:

```rust
    pub(crate) fn machine_name(&self) -> Option<&str> {
        match &self.target {
            Target::Machine(Machine { name, .. }) | Target::Missing { name, .. } => Some(name),
            Target::Local => None,
        }
    }
```

- [ ] **Step 6: Use the title function**

`space_render.rs`:

```rust
        let title = window_title(
            match shown {
                Some(project) if per_workspace => TitleOf::Workspace(&project.name),
                _ => TitleOf::App,
            },
            self.machine_name(),
        );
```

`detached_render.rs`:

```rust
        let title = scope.and_then(|(project, tab_id)| self.tab_title(project, tab_id));
        let title = window_title(
            title.as_deref().map_or(TitleOf::App, TitleOf::Tab),
            self.machine_name(),
        );
```

In `detached_actions.rs` and `window_mode.rs`, before the `cx.spawn`, add `let title = window_title(TitleOf::App, self.machine_name());` and move it into the options (`title: Some(title.into())`, and `space_window_options(.., title.into(), ui_size)`).
Leave `window_mode.rs:184` alone: it names a row of the picker, not a window.

- [ ] **Step 7: Add the icon**

`icon/lucide/monitor.svg`:

```svg
<!-- @license lucide-static v1.55.0 - ISC -->
<svg
  class="lucide lucide-monitor"
  xmlns="http://www.w3.org/2000/svg"
  width="24"
  height="24"
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="2"
  stroke-linecap="round"
  stroke-linejoin="round"
>
  <rect width="20" height="14" x="2" y="3" rx="2" />
  <line x1="8" x2="16" y1="21" y2="21" />
  <line x1="12" x2="12" y1="17" y2="21" />
</svg>
```

In `icons.rs`, after `Minus`: `Monitor => "monitor",`.

- [ ] **Step 8: Replace `machine_chip` in `chrome.rs`**

```rust
    /// First in the title bar of every window: the computer it works on. This computer is
    /// muted without an outline; another one has the server icon, an accent outline and a
    /// status dot, so color is never the only cue (§11). Not clickable; it stays while
    /// disconnected.
    fn computer_chip(&self, theme: &Theme) -> gpui::Stateful<gpui::Div> {
        let machine = self.machine_name();
        let name = machine.unwrap_or(mkrew_ui::machines::THIS_COMPUTER);
        let state = self.machine_state.as_ref();
        let (glyph, fg, outline, tip) = match machine {
            Some(name) => {
                let label =
                    state.map_or_else(|| MachineState::Connecting.label(), MachineState::label);
                (
                    Icon::Server,
                    theme.text,
                    rgb(theme.accent),
                    format!("{name}: {label}"),
                )
            }
            None => (
                Icon::Monitor,
                theme.text_muted,
                gpui::transparent_black().into(),
                "This window works on this computer".to_owned(),
            ),
        };
        div()
            .id("computer-chip")
            .min_w_0()
            .max_w(theme::rems_px(theme::TITLE_CHIP_MAX_WIDTH))
            .flex()
            .items_center()
            .gap(px(space::XS))
            .h(theme::rems_px(theme::PILL_HEIGHT))
            .px(px(space::S))
            .rounded(px(radius::PILL))
            .bg(rgb(theme.well))
            .border(px(theme::BORDER_WIDTH))
            .border_color(outline)
            .whitespace_nowrap()
            .text_size(font_size::META)
            .text_color(rgb(fg))
            .tooltip(tooltip(theme, &tip, ""))
            .child(icon_svg(glyph, theme::ICON_SIZE_SMALL, fg))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(name.to_owned()),
            )
            .children(
                machine.map(|_| status_dot(super::machines::state_color(theme, state), false)),
            )
    }
```

In `render_title_bar`:

```rust
        let mut left = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            .child(self.computer_chip(theme));
        if main {
            left = left.children(
                (self.window_mode == WindowMode::Single).then(|| self.sidebar_toggle(theme, cx)),
            );
        }
```

The rule after the left group now fits every window: `.when(main && has_tabs, ..)` becomes `.when(has_tabs, ..)`.
Correct the doc comment of `render_title_bar`: a detached window has a left group with only the chip.

- [ ] **Step 9: Check and commit**

Run: `cargo fmt --all`, `cargo clippy -p mkrew-ui --all-targets -- -D warnings`, `cargo test -p mkrew-ui --lib machines`, `cargo test -p mkrew-ui --lib icons`.
Expected: clean and PASS.

```bash
git add icon/lucide/monitor.svg crates/mkrew-ui
git commit -m "feat(ui): name the computer in every window"
```

---

### Task 2: The dialog's model

**Files:**
- Create: `crates/mkrew-ui/src/machine_dialog.rs`
- Modify: `crates/mkrew-ui/src/lib.rs`, `crates/mkrew-ui/src/machines.rs`
- Test: both model files

**Interfaces:**
- Consumes: `Machines::add`, `Field`, `Invalid`, `Machine`, `connect::MachineError`, `base_dialog::Key`, `text_box::Input`.
- Produces:
  - `Machines::update(&mut self, name: &str, machine: Machine) -> Result<(), Invalid>`
  - `machines::mk_missing(text: &str) -> bool`
  - `machine_dialog::Failure { reason: String, hint: Option<String> }` with `From<MachineError>`
  - `machine_dialog::MachineDialog` with public `host`, `name`, `mk: Input`, `field: Field`, `advanced: bool`, `editing: Option<String>`, `back_to_settings: bool`, `invalid: Option<Invalid>`, `failure: Option<Failure>`, and methods `connect(bool)`, `edit(&Machine, bool)`, `at_edge(bool) -> bool`, `step(bool)`, `enter(bool)`, `input(Field) -> &Input`, `click(Field, usize, bool, usize)`, `key(&Key) -> bool`, `insert(&str) -> bool`, `toggle_advanced()`, `checking() -> bool`, `validate(&Machines) -> Option<Machine>`, `begin(&Machines) -> Option<(Ulid, Machine)>`, `is_mine(Ulid) -> bool`, `failed(Failure)`, `refused(Invalid)`.

- [ ] **Step 1: Write the failing tests for `machines.rs`**

```rust
#[test]
fn an_update_keeps_the_order_and_checks_like_add() {
    let mut machines = Machines::default();
    machines.add(machine("Home PC", "home")).unwrap();
    machines.add(machine("Work", "work")).unwrap();
    machines.update("Home PC", machine("Home PC", " me@home ")).unwrap();
    assert_eq!(machines.list[0].host, "me@home");
    assert_eq!(machines.list[1].name, "Work");

    let before = machines.clone();
    let refused = machines.update("Home PC", machine("Home PC", "-oProxy"));
    assert_eq!(refused.unwrap_err().field, Field::Host);
    assert_eq!(machines, before, "a refused update changes nothing");
    let gone = machines.update("Laptop", machine("Laptop", "l"));
    assert_eq!(gone.unwrap_err().field, Field::Name);
}

#[test]
fn a_missing_mk_is_told_apart() {
    assert!(mk_missing("bash: mk: command not found"));
    assert!(mk_missing("'mk' is not recognized as an internal command"));
    assert!(!mk_missing("Permission denied (publickey)."));
    assert!(!mk_missing("Could not resolve hostname home"));
}
```

- [ ] **Step 2: Run** `cargo test -p mkrew-ui --lib machines`. Expected: does not compile.

- [ ] **Step 3: Implement in `machines.rs`**

```rust
    /// Replaces the machine `name` in its place, validated like [`Machines::add`]; nothing
    /// changes when it is refused.
    pub fn update(&mut self, name: &str, machine: Machine) -> Result<(), Invalid> {
        let Some(at) = self.list.iter().position(|m| same_name(&m.name, name)) else {
            return Err(Invalid {
                field: Field::Name,
                message: format!("{name} is no longer in the machine list."),
            });
        };
        let mut others = self.clone();
        others.list.remove(at);
        others.add(machine)?;
        if let Some(machine) = others.list.pop() {
            self.list[at] = machine;
        }
        Ok(())
    }
```

```rust
/// Whether ssh reached the computer but found no `mk` there.
pub fn mk_missing(text: &str) -> bool {
    let text = text.to_lowercase();
    text.contains("mk")
        && ["not found", "not recognized", "no such file"]
            .iter()
            .any(|sign| text.contains(sign))
}
```

In `hint`, use `else if mk_missing(stderr)` and end its text with `Set the mk path for this machine.` instead of `… in Settings → Machines.`
Update any existing hint test that pins the old ending.

- [ ] **Step 4: Run** `cargo test -p mkrew-ui --lib machines`. Expected: PASS.

- [ ] **Step 5: Create `machine_dialog.rs` with its tests**, and add `pub mod machine_dialog;` to `lib.rs` before `machine_notify`

```rust
//! "Connect to a computer" and "Edit <name>" (spec 2026-12-30 §4): the fields, the suggested
//! name, the check in flight and its failure. Pure and tested headlessly;
//! `shell/machine_dialog.rs` draws it, runs the check and saves.

use ulid::Ulid;

use crate::base_dialog::Key;
use crate::connect::MachineError;
use crate::machines::{Field, Invalid, MAX_NAME, Machine, Machines, mk_missing};
use crate::text_box::Input;

/// Why a check or a save did not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub reason: String,
    pub hint: Option<String>,
}

impl From<MachineError> for Failure {
    fn from(error: MachineError) -> Self {
        match error {
            MachineError::Unreachable { reason, hint } => Self { reason, hint },
            MachineError::Version(reason) => Self { reason, hint: None },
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
        let edge = if forward { fields.last() } else { fields.first() };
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
        let field = if forward { fields.first() } else { fields.last() };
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
        self.field = if self.advanced { Field::Mk } else { Field::Host };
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
        if mk_missing(&failure.reason) {
            self.advanced = true;
        }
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
        d.failed(unreachable("bash: mk: command not found"));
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
```

In `machines.rs` make the limit visible: `pub const MAX_NAME: usize = 40;`.

- [ ] **Step 6: Run** `cargo test -p mkrew-ui --lib machine`. Expected: PASS.

- [ ] **Step 7: Check and commit**

Run: `cargo fmt --all`, `cargo clippy -p mkrew-ui --all-targets -- -D warnings`.

```bash
git add crates/mkrew-ui
git commit -m "feat(ui): model of the connect to a computer dialog"
```

---

### Task 3: The dialog, Settings and the palette

**Files:**
- Create: `crates/mkrew-ui/src/shell/machine_dialog.rs`
- Modify: `crates/mkrew-ui/src/launcher.rs`, `crates/mkrew-ui/src/main.rs`, `crates/mkrew-ui/src/shell.rs`, `crates/mkrew-ui/src/shell/{connection,focus,machines,navigation,settings,space_render}.rs`, `crates/mkrew-ui/src/settings_dialog.rs`, `crates/mkrew-ui/src/palette.rs:328`
- Test: `crates/mkrew-ui/src/settings_dialog.rs`, `crates/mkrew-ui/src/palette/tests.rs`

**Interfaces:**
- Consumes: everything Task 2 produces; `connect::connect_machine(&Machine) -> Result<Connection, MachineError>`.
- Produces: `Shell::open_machine_dialog(&mut self, editing: Option<Machine>, window, cx)`, `Shell::open_machine(&mut self, &str)` as `pub(crate)`, `Launcher::restart(&mut self, &str) -> Restart`.

- [ ] **Step 1: Update the tests first**

In `palette/tests.rs`, `machines_are_added_and_opened_from_this_computers_window_only`, add:

```rust
    assert_eq!(Extra::AddMachine.title(), "Connect to a computer…");
```

In `settings_dialog.rs` delete the tests `the_machines_page_has_no_rows_and_its_add_form_takes_typing_including_spaces`, `a_refused_machine_keeps_the_form_with_its_message_and_clears_it_when_edited`, `esc_closes_the_add_form_before_the_dialog_and_a_tab_change_drops_it`, `tab_walks_the_add_fields_and_leaves_after_the_last` and `esc_clears_the_query_before_it_closes_the_machines_add_form`, and add:

```rust
    #[test]
    fn the_machines_page_has_no_rows_and_esc_clears_the_query_before_it_closes() {
        let keymap = Keymap::defaults();
        let mut d = dialog();
        d.set_tab(Tab::Machines);
        assert!(d.rows(&keymap).is_empty());
        d.key(&key("tab"), None, &keymap);
        assert!(d.chain_edge(false, &keymap), "no rows: Tab leaves at once");
        d.key(&key("ctrl-f"), None, &keymap);
        type_text(&mut d, "theme", &keymap);
        assert_eq!(d.key(&key("escape"), None, &keymap), Effect::None);
        assert!(d.find.is_empty());
        assert_eq!(d.key(&key("escape"), None, &keymap), Effect::Close);
    }
```

- [ ] **Step 2: Run** `cargo test -p mkrew-ui --lib machines_are_added`. Expected: FAIL, the title is `Machine: Add…`.

- [ ] **Step 3: Palette title and the old form**

`palette.rs:328`: `Self::AddMachine => "Connect to a computer…",`.
In `settings_dialog.rs` delete `Focus::Add`, `Effect::AddMachine`, `struct AddForm` with its `impl`, the field `add` (and its initial value), `open_add`, `add_refused`, `submit_add`, `close_add`, and every arm or condition that names them (lines 753, 764, 883, 911, 916, 934, 1052, 1100, 1108, 1141, 1163).
Delete the import of `crate::machines::{Field, Invalid, Machine}`.
In `shell/settings.rs` delete the `Effect::AddMachine` arm and drop `typing` from the `render_machines_page` call.

- [ ] **Step 4: `Launcher::restart`**

```rust
/// What an edit of a machine means for its window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restart {
    NotRunning,
    /// Asked to quit; open it again once it is gone.
    Asked,
    /// It runs, but this launcher cannot ask it.
    Elsewhere,
}
```

```rust
    /// Asks `name`'s window to quit so it can start again with a new address. Its pipe stays
    /// open: the user may keep the window, and a later quit must still reach it.
    pub fn restart(&mut self, name: &str) -> Restart {
        if self.is_running(name) {
            let asked = (self.position(name))
                .and_then(|at| self.children[at].stdin.as_mut())
                .is_some_and(|stdin| write_quit(stdin));
            return if asked { Restart::Asked } else { Restart::Elsewhere };
        }
        if crate::desktop::instance_running(&instance(name)) {
            Restart::Elsewhere
        } else {
            Restart::NotRunning
        }
    }
```

- [ ] **Step 5: `shell/machines.rs`**

Delete `open_machine_add`, `add_machine` and `add_machine_form`; make `open_machine` and `reload_machines` `pub(crate)`.
Add:

```rust
/// How long after an edit a closing window opens again. Past this the user kept it open to
/// work, and closing it means closing it.
const REOPEN_WITHIN: Duration = Duration::from_secs(60);
```

```rust
    /// Settings on the Machines page.
    pub(crate) fn show_machines_page(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_settings_dialog(window, cx);
        if let Some(dialog) = &mut self.settings_dialog {
            let _ = dialog.set_tab(Tab::Machines);
        }
    }

    /// The address of `name` changed: its window starts again with the new one.
    pub(crate) fn restart_machine(&mut self, name: &str, cx: &mut Context<'_, Self>) {
        let Some((launcher, _)) = self.launcher.as_mut() else {
            return;
        };
        match launcher.restart(name) {
            Restart::NotRunning => {}
            Restart::Asked => {
                let until = Instant::now() + REOPEN_WITHIN;
                self.machine_reopen.push((name.to_owned(), until));
            }
            Restart::Elsewhere => {
                self.toast_info(format!("Close and reopen {name} to use the new address."), cx);
            }
        }
    }
```

In `poll_machines`, directly after the `launcher.is_none()` return:

```rust
        if let Some((launcher, _)) = self.launcher.as_mut() {
            let now = Instant::now();
            self.machine_reopen.retain(|(name, until)| {
                if launcher.is_running(name) {
                    return now < *until;
                }
                launcher.open(name);
                false
            });
        }
```

In `close_machines` add `self.machine_reopen.clear();`.
In `remove_machine`, next to `self.machine_states.remove(name);`, add `self.machine_reopen.retain(|(reopen, _)| reopen != name);`.

In `render_machines_page` drop the `typing` parameter and the form branch; the button is always drawn:

```rust
        let add = if machines.list.is_empty() {
            button("machine-add", "Connect to a computer…", theme, true).focus_stop_filled(theme)
        } else {
            secondary_button("machine-add", "Connect to a computer…", theme)
                .focusable_bordered(theme)
        };
        page.push(inset(div().flex().child(add.on_click(cx.listener(
            |shell, _, window, cx| shell.open_machine_dialog(None, window, cx),
        )))));
```

The empty text becomes `No other computers yet. Connect to one to work on its agents from here.` and its condition `machines.list.is_empty()`.
In `machine_row`, between Open and Remove, with `let edited = machine.clone();` beside `open_name`:

```rust
            .child(
                secondary_button("machine-edit", "Edit", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.open_machine_dialog(Some(edited.clone()), window, cx);
                    })),
            )
```

- [ ] **Step 6: Create `shell/machine_dialog.rs`**

```rust
//! "Connect to a computer" and "Edit <name>" (spec 2026-12-30 §4): checks the connection with
//! the ssh command the window will use, then saves `machines.toml` and opens the window.

use crate::*;
use mkrew_ui::connect::connect_machine;
use mkrew_ui::machine_dialog::{Failure, MachineDialog};
use mkrew_ui::machines::Field;

impl Shell {
    /// Opens the dialog, empty or for `editing`. A broken `machines.toml` is shown on the
    /// Machines page instead. From Settings, unsaved prompt text is asked about first.
    pub(crate) fn open_machine_dialog(
        &mut self,
        editing: Option<Machine>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.target.is_machine() {
            return;
        }
        if self.machines.is_err() {
            return self.show_machines_page(window, cx);
        }
        let from_settings = self.settings_dialog.is_some();
        let open = move |shell: &mut Self, window: &mut Window, cx: &mut Context<'_, Self>| {
            if from_settings {
                shell.close_settings_dialog(window, cx);
            }
            shell.close_menus();
            shell.machine_dialog = Some(match &editing {
                Some(machine) => MachineDialog::edit(machine, from_settings),
                None => MachineDialog::connect(from_settings),
            });
            window.focus(&shell.dialog_focus, cx);
            cx.notify();
        };
        if from_settings {
            self.leave_prompt_draft(Box::new(open), window, cx);
        } else {
            open(self, window, cx);
        }
    }

    /// Closes it; a check in flight is dropped by its id.
    pub(crate) fn close_machine_dialog(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let back = (self.machine_dialog.take()).is_some_and(|dialog| dialog.back_to_settings);
        if back {
            self.show_machines_page(window, cx);
        } else {
            self.focus_pane(window, cx);
        }
        cx.notify();
    }

    /// Typing edits the field, Tab walks the fields then the buttons, Enter connects, Esc
    /// closes.
    pub(crate) fn machine_dialog_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let m = event.keystroke.modifiers;
        let edge = (self.machine_dialog.as_ref()).is_none_or(|dialog| dialog.at_edge(!m.shift));
        if self.dialog_nav(event, edge, window, cx, |shell, forward| {
            if let Some(dialog) = shell.machine_dialog.as_mut() {
                dialog.enter(forward);
            }
        }) {
            return;
        }
        cx.stop_propagation();
        let on_control = self.dialog_control_focused(window);
        let Some(key) = base_dialog::key(&event.keystroke) else {
            if event.keystroke.key == "tab"
                && !(m.control || m.alt || m.platform)
                && !on_control
                && let Some(dialog) = self.machine_dialog.as_mut()
            {
                dialog.step(!m.shift);
                cx.notify();
            }
            return;
        };
        if on_control && !matches!(key, base_dialog::Key::Close | base_dialog::Key::Save) {
            return;
        }
        match &key {
            base_dialog::Key::Close => return self.close_machine_dialog(window, cx),
            base_dialog::Key::Save => return self.check_machine(window, cx),
            base_dialog::Key::Paste => {
                let text = cx.read_from_clipboard().and_then(|item| item.text());
                if let (Some(text), Some(dialog)) = (text, self.machine_dialog.as_mut()) {
                    dialog.insert(&text);
                }
            }
            base_dialog::Key::Edit(_) | base_dialog::Key::Insert(_) => {
                if let Some(dialog) = self.machine_dialog.as_mut() {
                    if let base_dialog::Key::Edit(edit) = &key {
                        copy_selection(edit, dialog.input(dialog.field), cx);
                    }
                    dialog.key(&key);
                }
            }
        }
        cx.notify();
    }

    /// Connect / Save: tries the address off the UI thread, then saves it.
    fn check_machine(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let (Some(dialog), Ok(machines)) = (self.machine_dialog.as_mut(), &self.machines) else {
            return;
        };
        let begun = dialog.begin(machines);
        cx.notify();
        let Some((id, machine)) = begun else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let probe = machine.clone();
            // The test connection is dropped there: dropping ends its ssh.
            let checked = cx
                .background_executor()
                .spawn(async move { connect_machine(&probe).map(drop) })
                .await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let Some(dialog) = (shell.machine_dialog.as_mut()).filter(|d| d.is_mine(id))
                else {
                    return;
                };
                match checked {
                    Ok(()) => shell.save_machine(machine, window, cx),
                    Err(error) => {
                        dialog.failed(error.into());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// "Save anyway": without a check, for a computer that is off now.
    fn save_machine_unchecked(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let (Some(dialog), Ok(machines)) = (self.machine_dialog.as_mut(), &self.machines) else {
            return;
        };
        match dialog.validate(machines) {
            Some(machine) => self.save_machine(machine, window, cx),
            None => cx.notify(),
        }
    }

    /// Writes `machine` into the file as it is now, closes the dialog and opens the window (an
    /// edit starts a running one again).
    fn save_machine(&mut self, machine: Machine, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(mut machines) = self.reload_machines() else {
            // Broken meanwhile: the Machines page says where.
            self.machine_dialog = None;
            return self.show_machines_page(window, cx);
        };
        let Some(dialog) = self.machine_dialog.as_mut() else {
            return;
        };
        let editing = dialog.editing.clone();
        let old = editing.as_deref().and_then(|name| machines.get(name)).cloned();
        let accepted = match &editing {
            Some(name) => machines.update(name, machine.clone()),
            None => machines.add(machine.clone()),
        };
        if let Err(invalid) = accepted {
            dialog.refused(invalid);
            cx.notify();
            return;
        }
        if let Err(error) = machines.save(&self.config_dir) {
            dialog.failed(Failure {
                reason: format!("Cannot write machines.toml: {error}"),
                hint: None,
            });
            cx.notify();
            return;
        }
        self.machines = Ok(machines);
        self.close_machine_dialog(window, cx);
        if editing.is_none() {
            self.open_machine(&machine.name);
        } else if old.as_ref() != Some(&machine) {
            self.restart_machine(&machine.name, cx);
        }
        self.sync_tray(true, cx);
    }

    pub(crate) fn render_machine_dialog(
        &self,
        dialog: &MachineDialog,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let checking = dialog.checking();
        let typing = self.dialog_focus.is_focused(window) && !checking;
        let field = |field: Field, label: &'static str, id: &'static str, hint: &'static str| {
            let refusal = (dialog.invalid.as_ref()).filter(|invalid| invalid.field == field);
            div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(meta_line(theme, label.into()))
                .child(caret_field(
                    id,
                    dialog.input(field),
                    hint,
                    typing && dialog.field == field,
                    theme,
                    cx,
                    move |shell, caret| {
                        if let Some(dialog) = shell.machine_dialog.as_mut() {
                            dialog.click(field, caret.at, caret.extend, caret.clicks);
                        }
                    },
                ))
                .children(refusal.map(|invalid| {
                    div()
                        .text_size(font_size::META)
                        .text_color(rgb(theme.danger_text))
                        .child(invalid.message.clone())
                }))
        };
        let name = match &dialog.editing {
            None => field(Field::Name, "Name", "machine-name", "Home PC"),
            Some(name) => div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(meta_line(theme, "Name".into()))
                .child(dialog_text(name.clone(), theme))
                .children(
                    (dialog.invalid.as_ref())
                        .filter(|invalid| invalid.field == Field::Name)
                        .map(|invalid| error_note(invalid.message.clone(), theme)),
                ),
        };
        let chevron = if dialog.advanced {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let body = dialog_body()
            .child(field(
                Field::Host,
                "Host",
                "machine-host",
                "user@host or an SSH alias",
            ))
            .child(name)
            .child(
                quiet_button(
                    "machine-advanced",
                    icon_text(chevron, "Advanced", theme.text_muted),
                    theme,
                )
                .self_start()
                .focus_stop(theme)
                .on_click(cx.listener(|shell, _, window, cx| {
                    if let Some(dialog) = shell.machine_dialog.as_mut() {
                        dialog.toggle_advanced();
                    }
                    window.focus(&shell.dialog_focus, cx);
                    cx.notify();
                })),
            )
            .children(
                (dialog.advanced)
                    .then(|| field(Field::Mk, "mk path (optional)", "machine-mk", "mk")),
            )
            .children(dialog.failure.as_ref().map(|failure| {
                let text = match &failure.hint {
                    Some(hint) => format!("{}\n{hint}", failure.reason),
                    None => failure.reason.clone(),
                };
                error_note(text, theme)
            }))
            .child(meta_line(
                theme,
                "The other computer needs Mkrew, an SSH server and this computer's SSH key.".into(),
            ));
        let (title, action, tip) = match &dialog.editing {
            Some(name) => (format!("Edit {name}"), "Save", "Check the connection and save"),
            None => (
                "Connect to a computer".to_owned(),
                "Connect",
                "Check the connection and open its window",
            ),
        };
        let foot = dialog_foot(theme)
            .children(dialog.failure.is_some().then(|| {
                quiet_button("machine-save-anyway", "Save anyway", theme)
                    .focus_stop(theme)
                    .tooltip(tooltip(theme, "Save without a connection, for a computer that is off", ""))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.save_machine_unchecked(window, cx);
                    }))
            }))
            .child(
                button("machine-cancel", "Cancel", theme, false)
                    .focus_stop(theme)
                    .tooltip(tooltip(theme, "Close without saving", "Esc"))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.close_machine_dialog(window, cx);
                    })),
            )
            .child(if checking {
                disabled_button("machine-connect", "Connecting…", theme, true)
            } else {
                primary_button("machine-connect", action, Some("↵".to_owned()), theme)
                    .focus_stop_filled(theme)
                    .tooltip(tooltip(theme, tip, "Enter"))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.check_machine(window, cx);
                    }))
            });
        let panel = dialog_frame(
            floating_panel("machine-dialog", theme)
                .w(px(theme::DIALOG_WIDTH))
                .dialog_root(
                    &self.dialog_focus,
                    true,
                    cx.listener(Self::dialog_guard),
                    cx.listener(Self::machine_dialog_key_down),
                )
                .relative()
                .child(self.typing(&self.dialog_focus, Self::machine_dialog_key_down, cx)),
            DialogHead {
                wrap: false,
                icon: Icon::Server,
                tone: DialogTone::Normal,
                title: title.into(),
                sub: None,
            },
            Some(
                dialog_close("machine-close", theme).on_click(cx.listener(
                    |shell, _, window, cx| {
                        shell.close_machine_dialog(window, cx);
                    },
                )),
            ),
            Some(body),
            Some(foot),
            theme,
        );
        Self::modal_shade("machine-shade", panel, cx)
    }
}
```

- [ ] **Step 7: Wire it**

- `shell.rs`: `mod machine_dialog;` before `mod machines;`.
- `main.rs`, beside `machine_states`:

```rust
    /// The open "Connect to a computer" / "Edit <name>" dialog.
    machine_dialog: Option<mkrew_ui::machine_dialog::MachineDialog>,
    /// Machine windows asked to quit after an edit, each with the time until which it opens
    /// again when it is gone.
    machine_reopen: Vec<(String, Instant)>,
```

- `connection.rs:348`: `machine_dialog: None,` and `machine_reopen: Vec::new(),`. Do not clear the dialog where a new daemon connection resets the others: it does not depend on this computer's daemon.
- `focus.rs`, `modal_open`: `|| self.machine_dialog.is_some()`.
- `space_render.rs`, after the `plan_dialog` child:

```rust
                    .children(
                        self.machine_dialog
                            .as_ref()
                            .filter(|_| dialogs)
                            .map(|dialog| self.render_machine_dialog(dialog, window, &theme, cx)),
                    )
```

- `navigation.rs:861` and `:1093`: `self.open_machine_dialog(None, window, cx)`.

- [ ] **Step 8: Check and commit**

Run: `cargo fmt --all`, `cargo clippy -p mkrew-ui --all-targets -- -D warnings`, `cargo test -p mkrew-ui --lib`.
Expected: clean and PASS.
Then `rg -n "AddForm|Focus::Add\(|Effect::AddMachine|open_machine_add" crates` prints nothing.

```bash
git add crates/mkrew-ui
git commit -m "feat(ui): connect to a computer with a checked dialog"
```

---

### Task 4: The switcher and the empty state

**Files:**
- Modify: `crates/mkrew-ui/src/menu.rs`, `crates/mkrew-ui/src/machines.rs`, `crates/mkrew-ui/src/shell/menu_render.rs`, `crates/mkrew-ui/src/shell/chrome.rs:25-65`, `crates/mkrew-ui/src/shell/sidebar.rs:563-578`
- Test: `crates/mkrew-ui/src/machines.rs`

**Interfaces:**
- Consumes: `Shell::open_machine_dialog`, `Shell::open_machine`.
- Produces: `menu::Dot::Waiting`, `machines::switcher_list(&Result<Machines, String>, bool) -> Option<&[Machine]>`, `machines::menu_dot(Option<&MachineState>) -> Dot`.

- [ ] **Step 1: Write the failing test** in `machines.rs`

```rust
#[test]
fn the_switcher_lists_computers_in_this_computers_window_only() {
    let mut two = Machines::default();
    two.add(machine("Home PC", "home")).unwrap();
    two.add(machine("Work", "work")).unwrap();
    let two = Ok(two);
    assert_eq!(switcher_list(&two, false).unwrap().len(), 2);
    assert_eq!(switcher_list(&two, true), None);
    let empty = Ok(Machines::default());
    assert_eq!(switcher_list(&empty, false), Some(&[][..]));
    let broken = Err("machines.toml: bad".to_owned());
    assert_eq!(switcher_list(&broken, false), Some(&[][..]), "Connect still shows");

    assert_eq!(menu_dot(None), Dot::Stopped);
    assert_eq!(menu_dot(Some(&MachineState::Connected)), Dot::Running);
    assert_eq!(menu_dot(Some(&MachineState::Reconnecting)), Dot::Waiting);
    assert_eq!(menu_dot(Some(&MachineState::Unreachable("x".into()))), Dot::Exited);
}
```

- [ ] **Step 2: Run** `cargo test -p mkrew-ui --lib the_switcher_lists`. Expected: does not compile.

- [ ] **Step 3: Implement**

`menu.rs`: add `/// A machine that is connecting.` `Waiting,` to `Dot`, and make the enum's comment `/// A state dot: a command in the Run menu, a computer in the switcher.`
`menu_render.rs`, `lead_element`: `Dot::Waiting => (theme.status_needs_input, false),`.
`machines.rs` (import `crate::menu::Dot`):

```rust
/// The computers the workspace switcher lists: `None` in another computer's window, which does
/// not manage them; none while the file is broken.
pub fn switcher_list(
    machines: &Result<Machines, String>,
    machine_window: bool,
) -> Option<&[Machine]> {
    (!machine_window).then(|| machines.as_ref().map_or(&[][..], |m| m.list.as_slice()))
}

/// The dot of a computer in a menu; a window that never ran counts as closed.
pub fn menu_dot(state: Option<&MachineState>) -> Dot {
    match state {
        Some(MachineState::Connected) => Dot::Running,
        Some(MachineState::Connecting | MachineState::Reconnecting) => Dot::Waiting,
        Some(MachineState::Unreachable(_) | MachineState::Version(_)) => Dot::Exited,
        Some(MachineState::Closed) | None => Dot::Stopped,
    }
}
```

- [ ] **Step 4: Run the test.** Expected: PASS.

- [ ] **Step 5: Switcher rows**, in `switcher_rows` before the final `rows`

```rust
        let computers = switcher_list(&self.machines, self.target.is_machine());
        if let Some(computers) = computers {
            rows.push(MenuRow::Separator);
            if !computers.is_empty() {
                rows.push(MenuRow::Heading("Other computers".into()));
            }
            rows.extend(computers.iter().map(|machine| {
                let state = self.machine_states.get(&machine.name);
                let name = machine.name.clone();
                MenuItem::new(
                    machine.name.clone(),
                    act(move |shell, _, _| shell.open_machine(&name)),
                )
                .lead(Lead::Dot(menu_dot(state)))
                .detail(state.map_or("Window closed", MachineState::short_label))
                .row()
            }));
            rows.push(
                MenuItem::new(
                    "Connect to a computer…",
                    act(|shell, window, cx| shell.open_machine_dialog(None, window, cx)),
                )
                .row(),
            );
        }
```

- [ ] **Step 6: Empty state**, in `sidebar.rs` after the `add-first-workspace` button's `.child(..)`

```rust
                .children((!self.target.is_machine()).then(|| {
                    secondary_button("connect-computer", "Connect to a computer…", theme).on_click(
                        cx.listener(|shell, _, window, cx| {
                            shell.open_machine_dialog(None, window, cx);
                        }),
                    )
                }))
```

- [ ] **Step 7: Check and commit**

Run: `cargo fmt --all`, `cargo clippy -p mkrew-ui --all-targets -- -D warnings`, `cargo test -p mkrew-ui --lib`.

```bash
git add crates/mkrew-ui
git commit -m "feat(ui): reach other computers from the workspace switcher"
```

---

### Task 5: Documents and a look at the real thing

**Files:**
- Create: `docs/decisions/0147-connect-computer-ui.md` (take the next free number if master used it)
- Modify: `docs/SPEC.md` §10 and §14, `README.md` "Work on another computer", `docs/HUMAN_CHECKS.md`, `docs/PROGRESS.md`

- [ ] **Step 1: ADR**, in the format of ADR 0089, with these decisions: the switcher is the entry point because it already answers "where do I work"; the connection is checked before the save, with `Save anyway` for a computer that is off; the name cannot change in an edit because the window's files are stored under it; an edited window opens again only within 60 seconds; every window names its computer in the title bar and the OS title.

- [ ] **Step 2: SPEC**

- §10 title bar: the computer chip leads every window, with the table of spec section 2.1; detached windows have it too.
- §10 Machine windows: the OS titles of spec section 2.2 replace `Mkrew - <name>`.
- §10 switcher and empty state: the `Other computers` part and the second button.
- §14 Settings → Machines: `Connect to a computer…`, Edit, and the dialog of spec section 4 replace the text about the Add card; the palette entry is `Connect to a computer…`.

- [ ] **Step 3: README**: the last line of the section becomes `Then open the workspace menu in the title bar → Connect to a computer….`, and the mk path is set `under Advanced in that dialog, or later with Edit in Settings → Machines`.

- [ ] **Step 4: Smoke test**

Build once (`cargo build -p mkrew-ui -p mkrew-cli`), then use `scripts/smoke.ps1` (`start -Theme dark`, `shot`, `stop`; again with light).
Its header says how to open windows; it runs on a hidden desktop.
Save to `docs/screenshots/connect-computer-<view>-<theme>.png`: the chip, the switcher, the empty state, the idle dialog, and the failed dialog with host `mkrew-no-such-host.invalid`.
Look at each picture: nothing cut off, the failure text on two lines, the chip readable in both themes.
The failed check runs the local `ssh` against a name that cannot exist; it is a manual check, not a test.

- [ ] **Step 5: HUMAN_CHECKS**, a new first section under "To verify"

```markdown
### To verify - Connect to a computer (ADR 0147)

- [ ] **Connect:** workspace menu → Connect to a computer…, a reachable host: the button says Connecting…, the dialog closes and the computer's window opens.
- [ ] **Failure:** a host without your key: the reason and the hint show in the dialog, the text stays, Save anyway shows; typing removes the failure.
- [ ] **Cancel during a check:** nothing is saved and no window opens later.
- [ ] **Edit while its window runs:** Settings → Machines → Edit, change the host: the window closes and opens again with the new address; with an unsaved file it asks first.
- [ ] **Which computer:** the chip and the taskbar title are right in one window, in a window per workspace and in a detached window, on this computer and on the other one, dark and light, also at the minimum width.
```

- [ ] **Step 6: PROGRESS**: one line under "Notes for the next session", in the form of its neighbours, naming ADR 0147, `mkrew_ui::machine_dialog`, `shell/machine_dialog.rs`, `machines::window_title`, `Shell::computer_chip` and what was not tested.

- [ ] **Step 7: Full verify and commit**

Run: `sh scripts/verify.sh`.
Expected: green. If rustc crashes on the test build, use the fallback in PROGRESS (`cargo test --workspace -j 4`).

```bash
git add docs README.md
git commit -m "docs: connect to a computer from the UI (ADR 0147)"
```
