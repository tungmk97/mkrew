# Floating Meeting Transcript Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A small always-on-top window shows the live meeting's transcript over the call app, hidden from screen sharing by default, with a button back to the pane.

**Architecture:** The transcript, its list state and its selection move out of `OpenMeeting` into a `Reader` that a pane and the floating window each hold; drawing takes a `ReaderId`.
The window is a normal GPUI window with its own small root view, made topmost and hidden from capture through Win32 calls in `desktop/win32.rs`.
Language, place and state lines are pure functions in `mkrew_ui::meeting_float`.

**Tech Stack:** Rust, GPUI (`gpui-pre` 0.3.7), `windows` 0.62. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-30-meeting-float-design.md`

## Global Constraints

- No protocol change and no migration. Windows only: everything is behind `Shell::meetings_available()`.
- ADR number 0153; check the number again before merging.
- Copy, verbatim: `Float the transcript`, `Close the floating transcript`, `Meeting: Float the transcript`, `EN + VI`, `EN`, `VI`, `Keep on top`, `Stop keeping on top`, `Not connected`, `Meeting ended`, `Open meeting`, `People can see this window if you share your screen.`, `Listening. Words show up here as people speak.`, `Cannot load this meeting`, `Try again`, `Hide the floating transcript from sharing`.
- Opens at 420 x 320, at least 300 x 180, 24 from the work area's edges.
- The window opens without taking the keyboard.
- `[meeting] hide_from_sharing` is `true` by default.
- Colors, spacing, radius, font sizes and window sizes come from `theme.rs`. Clickable elements are widgets of `shell/widgets.rs` or use `.pressable(..)`. Read `.claude/skills/mkrew-ui-design/SKILL.md` before Tasks 5 and 6.
- No `unwrap`/`expect` outside tests. `unsafe` only in `desktop/win32.rs`. Never use the em dash.
- The text of a meeting never reaches a log.
- Work in a worktree. Stage only your own hunks: other sessions edit `shell/connection.rs` and `docs/SPEC.md`. Never push.
- Check free space on C: before the first build (17 GB on 2026-12-30); stop and report below 10 GB.
- Before a commit: `cargo fmt --all` and `cargo clippy -p mkrew-ui -p mkrew-core --all-targets -- -D warnings`.
- E2E: the project has no `e2e/` folder and this is no web UI, so no e2e gate applies.
- The code below was written against `a0abdeaf` and has not been compiled. Look up a GPUI or Win32 signature that does not match; do not change behavior to make it fit.

## Review Focus

1. Closing the window while it is still opening, then opening it again: the late window must close itself and not replace the new one (Task 5, `serial`; smoke step 3 in Task 7).
2. An answer to a read for an older meeting after the window changed to the new one: it must be dropped (Task 5, `float_loaded` checks the meeting; Task 4 tests the serial).
3. A saved place on a monitor that is gone, or a window saved larger than the present screen (Task 3, `a_place_on_a_lost_display_moves_to_the_primary_one`).
4. A broken `meeting_float` value in `windows.json`: the other windows must still be restored (Task 3, `a_broken_float_does_not_lose_the_other_windows`).
5. `VI` with a "Me" row or a row whose translation has not come yet: the row must show its original, never be empty (Task 3, `a_row_without_a_translation_shows_its_original`).

## File Structure

| File | Responsibility |
| --- | --- |
| `crates/mkrew-core/src/settings.rs`, `settings_fields.rs` | `hide_from_sharing` |
| `crates/mkrew-ui/src/meeting_float.rs` (new) | pure: language, cells of a row, notices, first place, saved form |
| `crates/mkrew-ui/src/detached.rs` | the optional `meeting_float` field of `windows.json` |
| `crates/mkrew-ui/src/desktop/{win32,none}.rs` | topmost, capture, maximize style |
| `crates/mkrew-ui/src/shell/meeting_reader.rs` (new) | `Reader`, `ReaderId`, `RowLayout`, scroll and copy keys |
| `crates/mkrew-ui/src/shell/meeting_float.rs` (new) | state, window, open, close, go back, drawing |
| `crates/mkrew-ui/src/shell/meeting.rs`, `meeting_pane.rs`, `meeting_summary.rs`, `meeting_keywords.rs` | use `Reader`; feed the floating window; the pane's button |
| `crates/mkrew-ui/src/{keymap,palette,detached}.rs`, `shell/{sessions,detached_actions,navigation}.rs` | the command |

---

### Task 1: Probe the Windows behavior (throwaway)

This task answers the three questions of spec section 8 and commits nothing.
It shows a small window on the user's screen for about 12 seconds, because a hidden desktop has no screen to capture: tell the user before you run it.

**Files:**
- Create, then delete: `crates/mkrew-ui/examples/float_probe.rs`, `%TEMP%\float_probe.ps1`

**Interfaces:**
- Produces: a yes or no for capture, focus and resize; the calls that Task 5 uses.

- [ ] **Step 1: Write the probe**

```rust
//! Throwaway: is a GPUI window hidden from capture, topmost and resizable? Never commit this.
#![allow(unsafe_code)]

use gpui::{
    App, AppContext, Bounds, Context, IntoElement, Render, Styled, Window, WindowBounds,
    WindowOptions, div, point, px, rgb, size,
};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Probe;

impl Render for Probe {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        div().size_full().bg(rgb(0xff00ff))
    }
}

fn main() {
    // As Mkrew's `main()` does.
    unsafe { std::env::set_var("GPUI_DISABLE_DIRECT_COMPOSITION", "1") };
    let hide = std::env::args().any(|arg| arg == "--hide");
    gpui_platform::application().run(move |cx: &mut App| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                point(px(200.), px(200.)),
                size(px(420.), px(320.)),
            ))),
            focus: false,
            is_minimizable: false,
            window_min_size: Some(size(px(300.), px(180.))),
            ..Default::default()
        };
        let opened = cx.open_window(options, |window, cx| {
            if let Ok(RawWindowHandle::Win32(raw)) =
                HasWindowHandle::window_handle(window).map(|handle| handle.as_raw())
            {
                let hwnd = HWND(raw.hwnd.get() as *mut _);
                // SAFETY: the live window gpui just made.
                unsafe {
                    let affinity = if hide { WDA_EXCLUDEFROMCAPTURE } else { WDA_NONE };
                    println!("affinity {:?}", SetWindowDisplayAffinity(hwnd, affinity));
                    let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
                    SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_MAXIMIZEBOX.0 as isize));
                    println!(
                        "topmost {:?}",
                        SetWindowPos(
                            hwnd,
                            Some(HWND_TOPMOST),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED,
                        )
                    );
                    println!("hwnd {}", raw.hwnd.get());
                }
            }
            cx.new(|_| Probe)
        });
        if let Err(error) = opened {
            println!("cannot open: {error:#}");
            cx.quit();
        }
    });
}
```

- [ ] **Step 2: Write the check script** `%TEMP%\float_probe.ps1`

```powershell
param([string]$Exe, [switch]$Hide)
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System; using System.Runtime.InteropServices;
public struct R { public int L, T, Rt, B; }
public static class W {
  [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
  [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
  [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out R r);
  [DllImport("user32.dll", EntryPoint="GetWindowLongPtrW")] public static extern IntPtr Style(IntPtr h, int i);
  [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr a, int x, int y, int w, int t, uint f);
}
"@
[void][W]::SetProcessDPIAware()
$before = [W]::GetForegroundWindow()
$log = "$env:TEMP\float_probe.log"
$flags = @(); if ($Hide) { $flags = @("--hide") }
$start = @{ FilePath = $Exe; RedirectStandardOutput = $log; PassThru = $true; NoNewWindow = $true }
if ($flags.Count) { $start.ArgumentList = $flags }
$p = Start-Process @start
Start-Sleep 4
try {
  Get-Content $log
  $h = [IntPtr][int64]((Select-String "hwnd (\d+)" $log).Matches[0].Groups[1].Value)
  "focus kept: $([W]::GetForegroundWindow() -eq $before)"
  "topmost: $((([W]::Style($h, -20).ToInt64()) -band 8) -ne 0)"
  $r = New-Object R; [void][W]::GetWindowRect($h, [ref]$r)
  $b = New-Object Drawing.Bitmap 1, 1
  [Drawing.Graphics]::FromImage($b).CopyFromScreen([int](($r.L + $r.Rt) / 2), [int](($r.T + $r.B) / 2), 0, 0, $b.Size)
  "captured pixel: $($b.GetPixel(0, 0).Name)"
  [void][W]::SetWindowPos($h, [IntPtr]::Zero, 0, 0, 700, 500, 0x16)
  Start-Sleep 1
  [void][W]::GetWindowRect($h, [ref]$r)
  "resized to: $($r.Rt - $r.L) x $($r.B - $r.T)"
} finally { Stop-Process -Id $p.Id -ErrorAction SilentlyContinue }
```

- [ ] **Step 3: Run both ways**

Run: `cargo build -p mkrew-ui --example float_probe`, then the script with `-Exe <target>\debug\examples\float_probe.exe`, once without and once with `-Hide`.

Expected without `-Hide`: `captured pixel: ffff00ff`.
Expected with `-Hide`: another pixel, `affinity Ok(())`.
Both: `focus kept: True`, `topmost: True`, `resized to: 700 x 500`.

If the pixel without `-Hide` is not magenta, the check itself is broken: fix it before you believe the other run.
If the hidden run still captures magenta, or `affinity` is an error, STOP and ask the user (spec section 8).
If only focus or resize fails, record what works instead and use that in Task 5.

- [ ] **Step 4: Delete both files**

Run: `git status --short`
Expected: no `float_probe` entry. Write the six results in the task report.

---

### Task 2: The setting

**Files:**
- Modify: `crates/mkrew-core/src/settings.rs` (`MeetingSettings`, its `Default`, `write_meeting` doc, `template`, test `meeting_choices_are_written_and_read_back`)
- Modify: `crates/mkrew-core/src/settings_fields.rs` (after the `recording_folder` row)
- Modify: `crates/mkrew-ui/src/shell/meeting.rs` (the `MeetingSettings` literal in the start of a meeting)

**Interfaces:**
- Produces: `MeetingSettings::hide_from_sharing: bool`, default `true`.

- [ ] **Step 1: Write the failing test** in the tests of `settings.rs`

```rust
#[test]
fn the_new_meeting_form_does_not_show_the_floating_transcript_to_others() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("settings.toml");
    assert!(parse(&path, "").unwrap().meeting.hide_from_sharing);
    std::fs::write(&path, "[meeting]\nhide_from_sharing = false\n").unwrap();
    write_meeting(&path, &MeetingSettings::default()).unwrap();
    let text = std::fs::read_to_string(&path).unwrap();
    let kept = parse(&path, &text).unwrap().meeting.hide_from_sharing;
    assert!(!kept, "the form leaves the user's choice alone");
}
```

- [ ] **Step 2: Run it**

Run: `cargo test -p mkrew-core the_new_meeting_form`
Expected: does not compile, no field `hide_from_sharing`.

- [ ] **Step 3: Implement**

In `MeetingSettings`:

```rust
    /// Others do not see the floating transcript on a shared screen (ADR 0153). Set in
    /// Settings, not by the form.
    pub hide_from_sharing: bool,
```

In `Default`: `hide_from_sharing: true,`.
The doc of `write_meeting` becomes: ``/// Saves the form's choices in `[meeting]`, not `recording_folder` or `hide_from_sharing`; see [`write_value`].``

In `template()`, after `# recording_folder = \"\"\n\`:

```rust
     # hide_from_sharing = true\n\
```

and in the comment above `[meeting]`, after "Mkrew's data folder.\n\":

```rust
     # hide_from_sharing: people who watch your shared screen do not see the floating transcript.\n\
```

In `settings_fields.rs`, after the `recording_folder` row, in the same group:

```rust
    row(
        General,
        "Meetings",
        "meeting",
        "hide_from_sharing",
        Bool,
        "Hide the floating transcript from sharing",
        "People who watch your shared screen do not see it. Your own screenshots do not show it either.",
    ),
```

In the literals of `shell/meeting.rs` and of the test `meeting_choices_are_written_and_read_back`, replace `recording_folder: String::new(),` with `..MeetingSettings::default()`.
Keep the comment "The form does not write it." as "The form does not write the others."

- [ ] **Step 4: Run the tests**

Run: `cargo test -p mkrew-core settings`
Expected: PASS, with `every_template_key_has_exactly_one_setting`.
Run: `cargo check -p mkrew-ui`
Expected: no error.

- [ ] **Step 5: Commit** `feat(core): add the setting that hides the floating transcript from sharing`

---

### Task 3: The pure model and the saved place

**Files:**
- Create: `crates/mkrew-ui/src/meeting_float.rs`, `crates/mkrew-ui/src/meeting_float/tests.rs`
- Modify: `crates/mkrew-ui/src/lib.rs` (`pub mod meeting_float;` before `meeting_keywords`), `crates/mkrew-ui/src/theme.rs`, `crates/mkrew-ui/src/detached.rs`
- Test: `crates/mkrew-ui/src/meeting_float/tests.rs`, `crates/mkrew-ui/src/detached/tests.rs`

**Interfaces:**
- Consumes: `window_place::{restored, saved_rect, Placement}`, `detached::SavedBounds`.
- Produces:
  - `enum Language { Both, Original, Translation }`, `Language::next(self) -> Self`, `label(self) -> &'static str`, `tip(self) -> &'static str`
  - `enum Cell { Original, Translation }`, `fn cells(Language, translated: bool) -> (Cell, Option<Cell>)`
  - `enum Notice { NotConnected, Ended, Exposed, Problem(String) }`, `fn notices(connected: bool, live: bool, exposed: bool, problem: Option<String>) -> Vec<Notice>`
  - `struct SavedFloat { bounds: SavedBounds, language: Language }`
  - `fn opening_bounds(saved: Option<&SavedBounds>, near: Bounds<Pixels>, displays: &[Bounds<Pixels>], primary: Option<Bounds<Pixels>>) -> Bounds<Pixels>`
  - `detached::Layout::meeting_float: Option<SavedFloat>`
  - `theme::{MEETING_FLOAT_WIDTH, MEETING_FLOAT_HEIGHT, MEETING_FLOAT_MIN_WIDTH, MEETING_FLOAT_MIN_HEIGHT, MEETING_FLOAT_MARGIN}`

- [ ] **Step 1: Write the failing tests** `meeting_float/tests.rs`

```rust
use super::*;

fn screen(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
    Bounds::new(point(px(x), px(y)), size(px(width), px(height)))
}

#[test]
fn a_row_without_a_translation_shows_its_original() {
    for language in [Language::Both, Language::Original, Language::Translation] {
        assert_eq!(cells(language, false), (Cell::Original, None), "{language:?}");
    }
    let both = (Cell::Original, Some(Cell::Translation));
    assert_eq!(cells(Language::Both, true), both);
    assert_eq!(cells(Language::Original, true), (Cell::Original, None));
    assert_eq!(cells(Language::Translation, true), (Cell::Translation, None));
}

#[test]
fn the_language_button_comes_back_to_where_it_began() {
    let labels = [Language::Both, Language::Both.next(), Language::Both.next().next()]
        .map(Language::label);
    assert_eq!(labels, ["EN + VI", "EN", "VI"]);
    assert_eq!(Language::Translation.next(), Language::Both);
}

#[test]
fn the_first_place_is_the_bottom_right_of_mkrews_display() {
    let screens = [screen(0., 0., 1920., 1040.), screen(1920., 0., 1280., 984.)];
    let near = screen(2000., 100., 800., 600.);
    let place = opening_bounds(None, near, &screens, Some(screens[0]));
    assert_eq!(place, screen(3200. - 24. - 420., 984. - 24. - 320., 420., 320.));
}

#[test]
fn a_place_on_a_lost_display_moves_to_the_primary_one() {
    let main = screen(0., 0., 1366., 728.);
    let saved = SavedBounds { x: 3000., y: 200., width: 500., height: 2000. };
    let place = opening_bounds(Some(&saved), main, &[main], Some(main));
    assert!(place.origin.x >= px(0.) && place.right() <= main.right());
    assert!(place.origin.y >= px(0.) && place.bottom() <= main.bottom());
    assert_eq!(place.size.width, px(500.), "its width fits and stays");
}

#[test]
fn a_problem_never_hides_that_others_can_see_the_window() {
    let problem = Some("Client: no sound".to_owned());
    assert_eq!(
        notices(true, true, true, problem.clone()),
        [Notice::Exposed, Notice::Problem("Client: no sound".into())]
    );
    assert!(notices(true, true, false, None).is_empty());
    assert_eq!(
        notices(false, true, false, problem.clone()),
        [Notice::NotConnected],
        "without the daemon the last known problem is a guess"
    );
    assert_eq!(notices(true, false, false, problem), [Notice::Ended]);
}
```

In `detached/tests.rs` (it has `use super::*;`; add the import of `SavedFloat` and `Language`):

```rust
#[test]
fn the_floating_transcript_keeps_its_place() {
    let saved = crate::meeting_float::SavedFloat {
        bounds: SavedBounds { x: 10., y: 20., width: 420., height: 320. },
        language: crate::meeting_float::Language::Translation,
    };
    let layout = Layout { meeting_float: Some(saved), ..Layout::default() };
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
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-ui --lib meeting_float`
Expected: does not compile, `cells` and `Layout::meeting_float` are missing.

- [ ] **Step 3: Add the tokens** to `theme.rs`, after `MEETING_MENU_WIDTH`

```rust
/// The floating transcript: its first size, its smallest, and its first distance from the edges
/// of the work area.
pub const MEETING_FLOAT_WIDTH: f32 = 420.0;
pub const MEETING_FLOAT_HEIGHT: f32 = 320.0;
pub const MEETING_FLOAT_MIN_WIDTH: f32 = 300.0;
pub const MEETING_FLOAT_MIN_HEIGHT: f32 = 180.0;
pub const MEETING_FLOAT_MARGIN: f32 = 24.0;
```

- [ ] **Step 4: Write** `meeting_float.rs`

```rust
//! The floating transcript without its window (ADR 0153): what a row shows, the lines about its
//! state, and where it opens.

use gpui::{Bounds, Pixels, point, px, size};
use serde::{Deserialize, Serialize};

use crate::detached::SavedBounds;
use crate::theme;
use crate::window_place::{self, Placement};

/// What a row shows. It changes this window only, not the meeting's translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    Both,
    Original,
    Translation,
}

impl Language {
    pub fn next(self) -> Self {
        match self {
            Self::Both => Self::Original,
            Self::Original => Self::Translation,
            Self::Translation => Self::Both,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Both => "EN + VI",
            Self::Original => "EN",
            Self::Translation => "VI",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Self::Both => "Showing the original and the translation",
            Self::Original => "Showing the original only",
            Self::Translation => "Showing the translation only",
        }
    }
}

/// One text of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    Original,
    Translation,
}

/// The text of a row, and the one under it. A row without a translation ("Me", or one that is
/// still being translated) shows its original: no row is empty.
pub fn cells(language: Language, translated: bool) -> (Cell, Option<Cell>) {
    match (language, translated) {
        (Language::Both, true) => (Cell::Original, Some(Cell::Translation)),
        (Language::Translation, true) => (Cell::Translation, None),
        (Language::Original, _) | (_, false) => (Cell::Original, None),
    }
}

/// A line over the words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    NotConnected,
    Ended,
    /// Windows refused to hide the window from a shared screen.
    Exposed,
    Problem(String),
}

/// The lines to show, the most important first. Without the daemon the rest is a guess.
pub fn notices(
    connected: bool,
    live: bool,
    exposed: bool,
    problem: Option<String>,
) -> Vec<Notice> {
    let state = match (connected, live) {
        (false, _) => Some(Notice::NotConnected),
        (true, false) => Some(Notice::Ended),
        (true, true) => problem.map(Notice::Problem),
    };
    exposed.then_some(Notice::Exposed).into_iter().chain(state).collect()
}

/// What `windows.json` keeps of the window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedFloat {
    pub bounds: SavedBounds,
    #[serde(default)]
    pub language: Language,
}

/// Where the window opens: its saved place while a display shows it, else the bottom right of
/// the display that holds `near` (Mkrew's window).
pub fn opening_bounds(
    saved: Option<&SavedBounds>,
    near: Bounds<Pixels>,
    displays: &[Bounds<Pixels>],
    primary: Option<Bounds<Pixels>>,
) -> Bounds<Pixels> {
    let wanted = match saved {
        Some(saved) => window_place::saved_rect(saved),
        None => {
            let center = near.center();
            let display = (displays.iter().copied())
                .find(|display| display.contains(&center))
                .or(primary)
                .unwrap_or(near);
            let size = size(
                px(theme::MEETING_FLOAT_WIDTH),
                px(theme::MEETING_FLOAT_HEIGHT),
            );
            let margin = px(theme::MEETING_FLOAT_MARGIN);
            let origin = point(
                display.right() - size.width - margin,
                display.bottom() - size.height - margin,
            );
            Bounds::new(origin, size)
        }
    };
    let least = size(
        px(theme::MEETING_FLOAT_MIN_WIDTH),
        px(theme::MEETING_FLOAT_MIN_HEIGHT),
    );
    let fitted =
        window_place::restored(wanted, Placement::Windowed, least, displays, primary);
    Placement::of(fitted).1
}

#[cfg(test)]
mod tests;
```

- [ ] **Step 5: Save it in** `detached.rs`

Add to `Layout`: `/// The floating transcript's last place (ADR 0153).` and `pub meeting_float: Option<crate::meeting_float::SavedFloat>,`.

Add to the private `File`:

```rust
    /// Raw: a value this build cannot read must not lose the other windows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    meeting_float: Option<serde_json::Value>,
```

In `to_json`: `meeting_float: (layout.meeting_float.as_ref()).and_then(|float| serde_json::to_value(float).ok()),`.
In `from_json`: `meeting_float: (file.meeting_float).and_then(|float| serde_json::from_value(float).ok()),`.

Add `..Layout::default()` to the three `Layout` literals of `detached/tests.rs` that set `spaces` and `windows` only.
In `shell/hosts.rs` `save_windows`, set `meeting_float: self.float_saved.clone()` in the literal, and add the field to `Shell`:

```rust
    /// The floating transcript's last place and language (`windows.json`).
    float_saved: Option<mkrew_ui::meeting_float::SavedFloat>,
```

It starts from the file: in `shell/connection.rs` near line 298, `load_layout` is already read before the `Shell` literal; read `.meeting_float` from that same `Layout` value (bind the layout first, then take both parts) and set `float_saved` in the literal.

- [ ] **Step 6: Run the tests**

Run: `cargo test -p mkrew-ui --lib -- meeting_float detached`
Expected: PASS.

- [ ] **Step 7: Commit** `feat(ui): model the floating transcript and keep its place`

---

### Task 4: One reader for a transcript

Behavior does not change in this task: the Meeting pane draws and acts as before.

**Files:**
- Create: `crates/mkrew-ui/src/shell/meeting_reader.rs`
- Modify: `crates/mkrew-ui/src/shell.rs` (`pub(crate) mod meeting_reader;`), `shell/meeting.rs`, `shell/meeting_pane.rs`, `shell/meeting_summary.rs`, `shell/meeting_keywords.rs`

**Interfaces:**
- Consumes: `meeting_float::Language` (Task 3), `meeting_view::{Transcript, Retry}`.
- Produces:
  - `enum ReaderId { Pane(Ulid), Float }` (`Clone, Copy, PartialEq, Eq, Debug`)
  - `enum RowLayout { Columns { two: bool }, Stacked(Language) }` (`Clone, Copy, PartialEq, Eq, Debug`)
  - `struct Reader { transcript, rows, room, drawn, rows_drag, selecting, find, error, retry }`
  - `Reader::new(follow: bool)`, `reset_rows(&mut self)`, `tell_rows(&self, Vec<RowChange>)`, `take(&mut self, MeetingUpdate, Instant) -> bool` (read again), `settle(&mut self)`, `clear_selection(&mut self) -> bool`, `key(&mut self, &Keystroke, &mut App) -> bool`
  - `Shell::reader(&self, ReaderId) -> Option<&Reader>`, `Shell::reader_mut(&mut self, ReaderId) -> Option<&mut Reader>`
  - `Shell::meeting_transcript(&self, id: ReaderId, reader: &Reader, live: bool, layout: RowLayout, column: Column, theme, window, cx) -> gpui::Div`

- [ ] **Step 1: Write** `meeting_reader.rs` with its tests

```rust
//! One reader of a meeting's transcript (ADR 0153): the words, how far they are scrolled and
//! what is selected. A Meeting pane has one, and so has the floating window.

use std::cell::Cell;
use std::rc::Rc;

use gpui::ClipboardItem;
use mkrew_protocol::MeetingUpdate;
use mkrew_ui::meeting_float::Language;
use mkrew_ui::meeting_view::{Retry, Transcript};
use mkrew_ui::tsp::RowChange;

use crate::*;

/// Whose reader it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReaderId {
    Pane(Ulid),
    Float,
}

/// How a row puts its two texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RowLayout {
    /// Side by side; `two` is off while nothing is translated.
    Columns { two: bool },
    /// One under the other.
    Stacked(Language),
}

pub(crate) struct Reader {
    pub(crate) transcript: Transcript,
    /// One item per row, and one for the text that is not final.
    pub(crate) rows: gpui::ListState,
    /// The height of the lines over the list; its first row keeps that much above itself.
    pub(crate) room: Rc<Cell<gpui::Pixels>>,
    /// What the rows' heights were measured with: the layout, the font and its size.
    pub(crate) drawn: Cell<Option<(RowLayout, SharedString, gpui::Pixels)>>,
    pub(crate) rows_drag: scrollbar::Drag,
    /// The cell with a text selection: row `seq`, the Vietnamese text, the cell's text.
    pub(crate) selecting: Option<(u32, bool, Input)>,
    /// The search the meeting was opened from, lowercase: its words are marked.
    pub(crate) find: Option<String>,
    /// Why the last read failed.
    pub(crate) error: Option<String>,
    /// When a failed read is tried again.
    pub(crate) retry: Retry,
}

impl Reader {
    pub(crate) fn new(follow: bool) -> Self {
        Self {
            transcript: Transcript::default(),
            rows: new_rows(follow),
            room: Rc::default(),
            drawn: Cell::new(None),
            rows_drag: scrollbar::Drag::default(),
            selecting: None,
            find: None,
            error: None,
            retry: Retry::default(),
        }
    }

    /// Takes an update; `true` when one before it was missed and it is time to read again.
    pub(crate) fn take(&mut self, update: MeetingUpdate, now: Instant) -> bool {
        let applied = self.transcript.apply(update);
        self.tell_rows(applied.changes);
        applied.gap && self.retry.allows(now)
    }

    /// The meeting ended, or the connection is new: no text is open. Read it again after this.
    pub(crate) fn settle(&mut self) {
        self.transcript.settle();
        self.tell_rows(Vec::new());
    }

    /// `true` when words were selected. A plain click leaves an empty selection behind: that
    /// is no step to go back.
    pub(crate) fn clear_selection(&mut self) -> bool {
        (self.selecting.take()).is_some_and(|(.., input)| input.selected_text().is_some())
    }

    /// The scroll keys and Ctrl+C.
    pub(crate) fn key(&mut self, keystroke: &gpui::Keystroke, cx: &mut App) -> bool {
        let line = px(theme::CHAT_SCROLL_STEP);
        let page = self.rows.viewport_bounds().size.height;
        match keystroke.key.as_str() {
            "c" if keystroke.modifiers.secondary() => {
                let selected = (self.selecting.as_ref()).and_then(|(.., i)| i.selected_text());
                let Some(selected) = selected else {
                    return false;
                };
                cx.write_to_clipboard(ClipboardItem::new_string(selected.to_owned()));
            }
            "up" => self.rows.scroll_by(-line),
            "down" => self.rows.scroll_by(line),
            "pageup" => self.rows.scroll_by(-page),
            "pagedown" => self.rows.scroll_by(page),
            "home" => self.rows.scroll_to(gpui::ListOffset::default()),
            "end" => self.rows.set_follow_mode(gpui::FollowMode::Tail),
            _ => return false,
        }
        true
    }
}

impl Shell {
    pub(crate) fn reader(&self, id: ReaderId) -> Option<&Reader> {
        match id {
            ReaderId::Pane(pane) => Some(&self.meetings.get(&pane)?.open.as_ref()?.reader),
            // Task 5 returns the floating window's.
            ReaderId::Float => None,
        }
    }

    pub(crate) fn reader_mut(&mut self, id: ReaderId) -> Option<&mut Reader> {
        match id {
            ReaderId::Pane(pane) => Some(&mut self.meetings.get_mut(&pane)?.open.as_mut()?.reader),
            ReaderId::Float => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkrew_protocol::{MeetingSource, Segment, SegmentKind};

    fn row(seq: u32) -> Segment {
        Segment {
            seq,
            kind: SegmentKind::Speech,
            source: MeetingSource::Client,
            speaker: Some("1".into()),
            start_ms: i64::from(seq) * 1_000,
            end_ms: i64::from(seq) * 1_000 + 500,
            text: format!("row {seq}"),
            translation: None,
        }
    }

    fn update(rev: u64, seq: u32) -> MeetingUpdate {
        MeetingUpdate {
            id: Ulid::nil(),
            rev,
            segments: vec![row(seq)],
            pending: Vec::new(),
        }
    }

    fn read(follow: bool) -> Reader {
        let mut reader = Reader::new(follow);
        let serial = reader.transcript.start_load();
        assert!(reader.transcript.loaded(serial, vec![row(0)]));
        reader.reset_rows();
        reader
    }

    #[test]
    fn two_readers_get_the_same_words_and_scroll_apart() {
        let (mut pane, mut float) = (read(false), read(true));
        for reader in [&mut pane, &mut float] {
            assert!(!reader.take(update(1, 1), Instant::now()));
            assert_eq!(reader.transcript.rows().len(), 2);
            assert_eq!(reader.rows.item_count(), 3, "the rows and the open text");
        }
        assert!(!pane.rows.is_following_tail());
        assert!(float.rows.is_following_tail());
    }

    #[test]
    fn a_missed_update_makes_each_reader_read_again() {
        for follow in [false, true] {
            let mut reader = read(follow);
            assert!(!reader.take(update(1, 1), Instant::now()));
            assert!(reader.take(update(3, 3), Instant::now()));
        }
    }

    #[test]
    fn an_answer_to_an_older_read_is_dropped() {
        let mut reader = Reader::new(true);
        let old = reader.transcript.start_load();
        let new = reader.transcript.start_load();
        assert!(!reader.transcript.loaded(old, vec![row(9)]));
        assert!(reader.transcript.loaded(new, vec![row(0)]));
        assert_eq!(reader.transcript.rows()[0].seq, 0);
    }
}
```

Move `reset_rows`, `tell_rows` (from `impl OpenMeeting`) and `new_rows` from `shell/meeting.rs` into this file unchanged; the two methods go into `impl Reader`.

- [ ] **Step 2: Give** `OpenMeeting` **a reader**

In `shell/meeting.rs` remove the fields `transcript`, `rows`, `room`, `drawn`, `rows_drag`, `selecting`, `error`, `retry`, `find` from `OpenMeeting` and add `pub(crate) reader: Reader,`, made by `Reader::new(false)`.
Then change every use, in `meeting.rs`, `meeting_pane.rs`, `meeting_summary.rs` and `meeting_keywords.rs`: `open.<field>` becomes `open.reader.<field>` for those nine fields, and `open.reset_rows()` / `open.tell_rows(..)` become calls on `open.reader`.
`open.error` in the daemon reads of the list or form is another field: change only uses where `open` is an `OpenMeeting`.

Use the new methods where they say the same:

- `meeting_event`, `MeetingUpdate`: `if open.reader.take(update.clone(), now) { again.push(*pane); }`
- `set_meeting_status`: `open.reader.settle();` replaces the `settle` and the `tell_rows(Vec::new())`.
- `read_meeting_page`: `open.reader.settle();`
- `meeting_page_key`, the last `match`: only `"escape"` stays, the rest goes to the reader:

```rust
        if keystroke.key == "escape" {
            // The marks of a search are one step too.
            if !open.reader.clear_selection() && open.reader.find.take().is_none() {
                self.show_meeting_list(id, window, cx);
            } else {
                self.notify_meeting_panes(cx);
            }
            return true;
        }
        open.reader.key(keystroke, cx)
```

- [ ] **Step 3: Draw by** `ReaderId`

In `meeting_pane.rs`, make `Column::new`, `filling`, `failed`, `more_below` and `make_room` `pub(super)`.

`meeting_transcript` becomes `pub(super)` with the signature in Interfaces. In its body:
`drawn` holds `layout` in place of `two`; `open.` becomes `reader.`; `self.live.is_live(open.meeting.id)` becomes `live`; the jump closure uses `shell.reader(id)`; the row closure calls `shell.meeting_row(id, ix, layout, column, &row_theme, cx)`.
The click into the words changes notes only in a pane:

```rust
                cx.listener(move |shell, _, _, cx| {
                    let ReaderId::Pane(pane) = id else {
                        return;
                    };
                    let Some(ui) = shell.meetings.get_mut(&pane) else {
                        return;
                    };
```

`meeting_main` calls it with `self.meeting_transcript(ReaderId::Pane(id), &open.reader, live.is_some(), RowLayout::Columns { two }, column, theme, window, cx)`.

`meeting_row(&self, id: ReaderId, ix: usize, layout: RowLayout, column: Column, ..)` starts with `let Some(reader) = self.reader(id)`, and draws its texts so:

```rust
        let cell = |which: Cell, open_words: &str, cx: &mut Context<'_, Self>| match which {
            Cell::Original => self.meeting_text(reader, id, s.seq, false, &s.text, open_words, theme, cx),
            Cell::Translation => {
                let text = s.translation.as_deref().unwrap_or_default();
                self.meeting_text(reader, id, s.seq, true, text, open_words, theme, cx)
            }
        };
        let texts = match layout {
            RowLayout::Columns { two } => {
                let left = cell(Cell::Original, open_words, cx);
                // An empty cell keeps the columns of a "Me" row.
                let right = two.then(|| match s.translation {
                    Some(_) => cell(Cell::Translation, "", cx),
                    None => div().into_any_element(),
                });
                columns(left, right)
            }
            RowLayout::Stacked(language) => {
                let (first, under) = meeting_float::cells(language, s.translation.is_some());
                let first = cell(first, open_words, cx);
                let under = under.map(|under| {
                    div().text_color(rgb(theme.text_muted)).child(cell(under, "", cx))
                });
                div().flex().flex_col().gap(px(space::XS)).child(first).children(under)
            }
        };
```

Import `mkrew_ui::meeting_float::{self, Cell as TextCell}` and use `TextCell` in place of `Cell` above: this file already has `std::cell::Cell` in scope through the crate.
`texts` takes the place of `columns(left, right)` in the row, with the same size, line height and color.

`meeting_text` takes `reader: &Reader, id: ReaderId` in place of `open` and `pane`; its mouse handler uses `shell.reader_mut(id)`.
`meeting_unfinished` keeps `two: bool`; pass `matches!(layout, RowLayout::Columns { two: true })`.

- [ ] **Step 4: Run the tests**

Run: `cargo test -p mkrew-ui meeting`
Expected: PASS, the old meeting tests and the three new ones.
Run: `cargo clippy -p mkrew-ui --all-targets -- -D warnings`
Expected: no warning except that `ReaderId::Float` and `RowLayout::Stacked` are never constructed. If so, put `#[expect(dead_code, reason = "the floating window, next commit")]` on the two enums and remove it in Task 5.

- [ ] **Step 5: Commit** `refactor(ui): give a meeting's transcript a reader of its own`

---

### Task 5: The window

**Files:**
- Create: `crates/mkrew-ui/src/shell/meeting_float.rs`
- Modify: `crates/mkrew-ui/src/shell.rs`, `crates/mkrew-ui/src/main.rs` (fields), `crates/mkrew-ui/src/shell/connection.rs` (literal, `apply_settings_file`), `crates/mkrew-ui/src/desktop.rs`, `desktop/win32.rs`, `desktop/none.rs`, `shell/meeting.rs`, `shell/meeting_reader.rs`, `shell/meeting_pane.rs`
- Modify for the command: `keymap.rs`, `palette.rs`, `detached.rs`, `shell/sessions.rs`, `shell/detached_actions.rs`
- Test: `crates/mkrew-ui/src/palette/tests.rs`

**Interfaces:**
- Consumes: everything Tasks 2 to 4 produce.
- Produces:
  - `desktop::{set_topmost(&gpui::Window, bool), set_hidden_from_capture(&gpui::Window, bool) -> bool, remove_maximize(&gpui::Window)}`
  - `Command::MeetingFloat`, id `meeting_float`, no default key
  - `struct MeetingFloat { meeting, reader, ready, language, pinned, exposed, restart, serial, handle, view }`
  - `Shell::{toggle_meeting_float(&mut self, &mut Window, cx), close_meeting_float(&mut self, cx), load_meeting_float(&mut self, cx), notify_meeting_float(&self, cx), render_meeting_float(&self, focus: &FocusHandle, window, cx) -> AnyElement}`
  - `Shell` fields `meeting_float: Option<MeetingFloat>`, `float_serial: u64`, `float_saved` (Task 3), `hide_from_sharing: bool`

- [ ] **Step 1: Write the failing palette test**

In `palette/tests.rs`, inside `meeting_commands_are_offered_only_where_meetings_work`, after `context.meetings = true;`:

```rust
    assert!(
        !commands(&context).contains(&Command::MeetingFloat),
        "no meeting is live"
    );
    context.meeting_live = true;
    assert!(commands(&context).contains(&Command::MeetingFloat));
    assert_eq!(title(Command::MeetingFloat), "Meeting: Float the transcript");
```

and after `context.meetings = false;`: `assert!(!commands(&context).contains(&Command::MeetingFloat));`

Run: `cargo test -p mkrew-ui --lib meeting_commands`
Expected: does not compile, no `MeetingFloat`.

- [ ] **Step 2: Add the command**

| File | Change |
| --- | --- |
| `keymap.rs` enum | `/// Show the live transcript in a small window on top, or close it (ADR 0153).` and `MeetingFloat,` after `MeetingKeywords` |
| `keymap.rs` list of commands, line 527 | `Command::MeetingFloat,` |
| `keymap.rs` ids, line 588 | `Command::MeetingFloat => "meeting_float".into(),` |
| `keymap.rs` commands without a key, line 870 | `\| Command::MeetingFloat` |
| `palette.rs` titles | `Command::MeetingFloat => "Meeting: Float the transcript".into(),` |
| `palette.rs` availability | `Command::MeetingFloat => context.meetings && context.meeting_live,` |
| `detached.rs` `handles`, and its list in `detached/tests.rs` | `Command::MeetingFloat` beside `MeetingKeywords` |
| `shell/sessions.rs:465`, `shell/detached_actions.rs:456` | `\| Command::MeetingFloat` in the arm that calls `meeting_command` |
| `shell/meeting.rs` `meeting_command` | `Command::MeetingFloat => self.toggle_meeting_float(window, cx),` |

- [ ] **Step 3: Add the Windows calls** to `desktop/win32.rs`, after `set_window_shown`

```rust
/// Keeps `window` above every other window, or stops that; it does not take the keyboard.
pub fn set_topmost(window: &gpui::Window, on: bool) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
    // SAFETY: `hwnd` is the live window gpui just handed us.
    if let Err(error) = unsafe { SetWindowPos(hwnd, Some(after), 0, 0, 0, 0, flags) } {
        tracing::warn!("cannot change a window's place in the stack: {error}");
    }
}

/// Leaves `window` out of screen sharing and screenshots (Windows 10 2004 or later), or shows it
/// there again. `false` when Windows refused.
pub fn set_hidden_from_capture(window: &gpui::Window, hidden: bool) -> bool {
    let Some(hwnd) = hwnd_of(window) else {
        return false;
    };
    let affinity = if hidden {
        WDA_EXCLUDEFROMCAPTURE
    } else {
        WDA_NONE
    };
    // SAFETY: `hwnd` is the live window gpui just handed us.
    unsafe { SetWindowDisplayAffinity(hwnd, affinity) }
        .inspect_err(|error| tracing::warn!("cannot hide a window from capture: {error}"))
        .is_ok()
}

/// A double click on the title bar of `window` no longer maximizes it; its edges still resize.
pub fn remove_maximize(window: &gpui::Window) {
    let Some(hwnd) = hwnd_of(window) else {
        return;
    };
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED;
    // SAFETY: `hwnd` is the live window gpui just handed us; only one style bit changes.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        SetWindowLongPtrW(hwnd, GWL_STYLE, style & !(WS_MAXIMIZEBOX.0 as isize));
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, flags);
    }
}
```

Add the names to the `WindowsAndMessaging` import.
In `none.rs` add the same three functions with empty bodies (`set_hidden_from_capture` returns `false`), and export them in `desktop.rs` beside `set_window_shown`.

- [ ] **Step 4: Write** `shell/meeting_float.rs`

```rust
//! The floating transcript (ADR 0153): the live meeting's words in a small window on top of the
//! call app. It is no `HostId`: it has no tabs and no workspace, so nothing here passes its own
//! window to code that asks for the host.

use gpui::{KeyDownEvent, WindowControlArea};
use mkrew_protocol::{ErrorCode, Meeting, MeetingDetail, MeetingRef, MeetingState};
use mkrew_ui::db_view::{self, Failure};
use mkrew_ui::meeting_float::{self, Language, Notice, SavedFloat};
use mkrew_ui::meeting_view;
use mkrew_ui::window_place;

use super::meeting_pane::{Column, failed, filling};
use super::meeting_reader::{Reader, ReaderId, RowLayout};
use crate::*;

pub(crate) struct MeetingFloat {
    pub(crate) meeting: Meeting,
    pub(crate) reader: Reader,
    /// The meeting was read once.
    pub(crate) ready: bool,
    pub(crate) language: Language,
    pub(crate) pinned: bool,
    /// Windows refused to hide the window from a shared screen.
    pub(crate) exposed: bool,
    /// The daemon connection was replaced: `sync_meetings` reads the meeting again.
    pub(crate) restart: bool,
    /// Which opening this is: the OS window comes later, and may come too late.
    serial: u64,
    handle: Option<gpui::AnyWindowHandle>,
    view: Option<gpui::EntityId>,
}

/// The window's root view: `Shell` draws it and handles its input.
pub(crate) struct FloatWindow {
    shell: gpui::WeakEntity<Shell>,
    focus: FocusHandle,
    exposed: bool,
    _subscriptions: Vec<Subscription>,
}

impl FloatWindow {
    fn new(
        shell: &Entity<Shell>,
        exposed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let subscriptions = vec![
            cx.observe(shell, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |_, window, cx| {
                theme::refresh(cx.theme().mode, window, cx);
                cx.notify();
            }),
            cx.observe_window_bounds(window, |this, window, cx| {
                let bounds = window.bounds();
                let _ = this.shell.update(cx, |shell, _| shell.float_moved(bounds));
            }),
        ];
        let close = shell.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = close.update(cx, |shell, cx| {
                shell.meeting_float = None;
                cx.notify();
            });
            true
        });
        Self {
            shell: shell.downgrade(),
            focus: cx.focus_handle(),
            exposed,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for FloatWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let focus = self.focus.clone();
        let content = (self.shell)
            .update(cx, |shell, cx| shell.render_meeting_float(&focus, window, cx))
            .unwrap_or_else(|_| div().into_any_element());
        div().size_full().child(content)
    }
}

impl Shell {
    /// The pane's button and the palette: the live meeting's window opens, or closes when it is
    /// there. A window that still shows an older meeting changes to the live one.
    pub(crate) fn toggle_meeting_float(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.meetings_available() {
            return;
        }
        let Some(meeting) = self.live.live().map(|live| live.meeting.clone()) else {
            return;
        };
        if let Some(float) = &mut self.meeting_float {
            if float.meeting.id == meeting.id {
                return self.close_meeting_float(cx);
            }
            float.meeting = meeting;
            float.reader = Reader::new(true);
            float.ready = false;
            self.load_meeting_float(cx);
            return cx.notify();
        }
        self.float_serial += 1;
        let serial = self.float_serial;
        self.meeting_float = Some(MeetingFloat {
            meeting,
            reader: Reader::new(true),
            ready: false,
            language: (self.float_saved.as_ref()).map_or_else(Language::default, |s| s.language),
            pinned: true,
            exposed: false,
            restart: false,
            serial,
            handle: None,
            view: None,
        });
        self.load_meeting_float(cx);
        self.open_float_window(serial, window.bounds(), cx);
        cx.notify();
    }

    fn open_float_window(
        &mut self,
        serial: u64,
        near: Bounds<Pixels>,
        cx: &mut Context<'_, Self>,
    ) {
        let displays: Vec<Bounds<Pixels>> =
            cx.displays().iter().map(|d| d.visible_bounds()).collect();
        let primary = cx.primary_display().map(|d| d.visible_bounds());
        let saved = self.float_saved.as_ref().map(|saved| &saved.bounds);
        let bounds = meeting_float::opening_bounds(saved, near, &displays, primary);
        let (shell, mode, hide) = (cx.entity(), cx.theme().mode, self.hide_from_sharing);
        cx.spawn(async move |this, cx| {
            let options = WindowOptions {
                window_bounds: Some(gpui::WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Mkrew transcript".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(
                    px(theme::MEETING_FLOAT_MIN_WIDTH),
                    px(theme::MEETING_FLOAT_MIN_HEIGHT),
                )),
                // The user goes on typing in the call app.
                focus: false,
                is_minimizable: false,
                ..Default::default()
            };
            let opened = cx.open_window(options, |window, cx| {
                // Before the first words are drawn.
                let exposed =
                    hide && !mkrew_ui::desktop::set_hidden_from_capture(window, true);
                mkrew_ui::desktop::remove_maximize(window);
                mkrew_ui::desktop::set_topmost(window, true);
                theme::refresh(mode, window, cx);
                cx.new(|cx| FloatWindow::new(&shell, exposed, window, cx))
            });
            match opened {
                Ok(handle) => {
                    let _ = handle.update(cx, |root, window, cx| {
                        let (exposed, view) = (root.exposed, cx.entity_id());
                        let handle = window.window_handle();
                        let kept = this.update(cx, |shell, cx| {
                            let float = (shell.meeting_float.as_mut())
                                .filter(|float| float.serial == serial);
                            let Some(float) = float else {
                                return false;
                            };
                            float.exposed = exposed;
                            float.handle = Some(handle);
                            float.view = Some(view);
                            cx.notify();
                            true
                        });
                        // Closed while it was opening.
                        if !kept.unwrap_or(false) {
                            window.remove_window();
                        }
                    });
                }
                Err(error) => {
                    let _ = this.update(cx, |shell, cx| {
                        tracing::warn!("cannot open the floating transcript: {error:#}");
                        if (shell.meeting_float.as_ref()).is_some_and(|f| f.serial == serial) {
                            shell.meeting_float = None;
                        }
                        shell.toast_error(
                            format!("Cannot open the floating transcript: {error:#}"),
                            cx,
                        );
                    });
                }
            }
        })
        .detach();
    }

    pub(crate) fn close_meeting_float(&mut self, cx: &mut Context<'_, Self>) {
        let Some(float) = self.meeting_float.take() else {
            return;
        };
        if let Some(handle) = float.handle {
            // The window may be the one that asked: it is busy until this update ends.
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            });
        }
        cx.notify();
    }

    fn float_moved(&mut self, bounds: Bounds<Pixels>) {
        let Some(float) = &self.meeting_float else {
            return;
        };
        self.float_saved = Some(SavedFloat {
            bounds: window_place::to_saved(bounds),
            language: float.language,
        });
        self.windows_dirty = true;
    }

    /// Redraws the window; a notify of `Shell` would paint every terminal too (ADR 0118).
    pub(crate) fn notify_meeting_float(&self, cx: &mut Context<'_, Self>) {
        if let Some(view) = self.meeting_float.as_ref().and_then(|float| float.view) {
            App::notify(cx, view);
        }
    }

    pub(crate) fn load_meeting_float(&mut self, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(float) = &mut self.meeting_float else {
            return;
        };
        let meeting = float.meeting.id;
        float.reader.retry.started();
        let serial = float.reader.transcript.start_load();
        let call = connection.request(Request::MeetingGet(MeetingRef { id: meeting }));
        // Not tied to a window: this one may close before the answer.
        cx.spawn(async move |this, cx| {
            let detail = db_view::reply_of::<MeetingDetail>(call.await);
            let _ = this.update(cx, |shell, cx| shell.float_loaded(meeting, serial, detail, cx));
        })
        .detach();
    }

    fn float_loaded(
        &mut self,
        meeting: Ulid,
        serial: u32,
        detail: Result<MeetingDetail, Failure>,
        cx: &mut Context<'_, Self>,
    ) {
        let float = (self.meeting_float.as_mut()).filter(|float| float.meeting.id == meeting);
        let Some(float) = float else {
            return;
        };
        let reader = &mut float.reader;
        match detail {
            Ok(detail) => {
                if !reader.transcript.loaded(serial, detail.segments) {
                    return;
                }
                reader.error = None;
                reader.reset_rows();
                float.meeting = detail.meeting;
                float.ready = true;
            }
            Err(Failure { code, message }) => {
                if !reader.transcript.load_failed(serial) {
                    return;
                }
                if code == Some(ErrorCode::NotFound) {
                    return self.close_meeting_float(cx);
                }
                reader.error = Some(message);
                reader.retry.failed(Instant::now());
            }
        }
        self.notify_meeting_float(cx);
    }

    /// `[meeting] hide_from_sharing` as the file says now; an open window follows at once.
    pub(crate) fn apply_hide_from_sharing(&mut self, hide: bool, cx: &mut Context<'_, Self>) {
        if std::mem::replace(&mut self.hide_from_sharing, hide) == hide {
            return;
        }
        let Some(handle) = self.meeting_float.as_ref().and_then(|float| float.handle) else {
            return;
        };
        let this = cx.entity().downgrade();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let done = mkrew_ui::desktop::set_hidden_from_capture(window, hide);
                let _ = this.update(cx, |shell, cx| {
                    if let Some(float) = &mut shell.meeting_float {
                        float.exposed = hide && !done;
                    }
                    shell.notify_meeting_float(cx);
                });
            });
        });
    }

    fn float_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(float) = &mut self.meeting_float else {
            return;
        };
        let used = match event.keystroke.key.as_str() {
            "tab" => {
                if event.keystroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                true
            }
            "escape" => float.reader.clear_selection(),
            _ => float.reader.key(&event.keystroke, cx),
        };
        if used {
            cx.stop_propagation();
            self.notify_meeting_float(cx);
        }
    }

    pub(crate) fn render_meeting_float(
        &self,
        focus: &FocusHandle,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let theme = &cx.theme().clone();
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(theme.ui_font_family.clone())
            .bg(rgb(theme.surface))
            .text_color(rgb(theme.text))
            .line_height(relative(theme::UI_LINE_HEIGHT));
        let Some(float) = &self.meeting_float else {
            return root.into_any_element();
        };
        let reader = &float.reader;
        let live = self.live.is_live(float.meeting.id);
        let column = Column::new(
            theme::MEETING_TRANSCRIPT_WIDTH,
            f32::from(window.viewport_size().width),
        );
        let silent = reader.transcript.rows().is_empty() && reader.transcript.pending().is_empty();
        let body = if float.ready && !silent {
            let layout = RowLayout::Stacked(float.language);
            self.meeting_transcript(ReaderId::Float, reader, live, layout, column, theme, window, cx)
        } else if let Some(error) = reader.error.as_ref().filter(|_| !float.ready) {
            let retry = secondary_button("meeting-float-retry", "Try again", theme)
                .focusable_bordered(theme)
                .on_press(
                    true,
                    cx.listener(|shell, _, _, cx| {
                        if let Some(float) = &mut shell.meeting_float {
                            float.reader.error = None;
                        }
                        shell.load_meeting_float(cx);
                        shell.notify_meeting_float(cx);
                    }),
                );
            failed(theme, "Cannot load this meeting", error, retry)
        } else if !float.ready {
            filling(theme, "Loading…")
        } else if live {
            filling(theme, "Listening. Words show up here as people speak.")
        } else {
            filling(theme, "No words were transcribed.")
        };
        root.track_focus(focus)
            .on_key_down(cx.listener(Self::float_key))
            .child(self.float_header(float, live, theme, cx))
            .children(self.float_notices(float, live, theme, cx))
            .child(div().flex_1().min_h_0().flex().flex_col().child(body))
            .into_any_element()
    }

    fn float_header(
        &self,
        float: &MeetingFloat,
        live: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let online = self.connection.is_some();
        let time = meeting_view::clock_label(meeting_view::length_ms(
            &float.meeting,
            status::now_ms(),
        ));
        // The whole left part moves the window; the buttons are beside it, not in it.
        let name = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(px(space::S))
            .window_control_area(WindowControlArea::Drag)
            .children(live.then(|| status_dot(theme.status_exited, false)))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(font_size::BODY)
                    .font_weight(FontWeight(weight::SEMIBOLD))
                    .child(SharedString::from(float.meeting.title.clone())),
            )
            .child(
                div()
                    .flex_none()
                    .font_features(tabular_digits())
                    .text_size(font_size::META)
                    .text_color(rgb(if online { theme.text_muted } else { theme.text_disabled }))
                    .child(time),
            );
        div()
            .flex_none()
            .h(theme::rems_px(theme::TITLE_BAR_HEIGHT))
            .pl(px(space::M))
            .pr(px(space::S))
            .flex()
            .items_center()
            .gap(px(space::XS))
            .border_b(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .child(name)
            .children(self.float_controls(float, theme, cx))
    }

    /// Task 6 adds language, pin and the way back before Close.
    fn float_controls(
        &self,
        _float: &MeetingFloat,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::AnyElement> {
        vec![
            icon_button("meeting-float-close", Icon::X, theme)
                .focus_stop(theme)
                .tooltip(tooltip(theme, "Close. The meeting goes on.", ""))
                .on_press(true, cx.listener(|shell, _, _, cx| shell.close_meeting_float(cx)))
                .into_any_element(),
        ]
    }

    fn float_notices(
        &self,
        float: &MeetingFloat,
        live: bool,
        theme: &Theme,
        _cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::AnyElement> {
        meeting_float::notices(self.connection.is_some(), live, float.exposed, None)
            .into_iter()
            .map(|notice| {
                let text: SharedString = match notice {
                    Notice::NotConnected => "Not connected".into(),
                    Notice::Ended => "Meeting ended".into(),
                    Notice::Exposed => {
                        "People can see this window if you share your screen.".into()
                    }
                    Notice::Problem(text) => text.into(),
                };
                div()
                    .flex_none()
                    .px(px(space::M))
                    .py(px(space::XS))
                    .child(meta_line(theme, text))
                    .into_any_element()
            })
            .collect()
    }
}
```

The names `Bounds`, `Pixels`, `WindowOptions`, `TitlebarOptions`, `relative`, `FontWeight` and `Subscription` come from `crate::*`; import from `gpui` what does not.
`Icon::X` is the icon of the other close buttons; use the name in `icons.rs`.

- [ ] **Step 5: Wire it in**

- `shell.rs`: `mod meeting_float;`. In `main.rs`, beside `meetings`, the fields of Interfaces with a doc line each; in the literal of `connection.rs`: `meeting_float: None`, `float_serial: 0`, and `hide_from_sharing` from the settings already loaded there (`settings.meeting.hide_from_sharing`; `true` when they cannot be read).
- `apply_settings_file`, beside `self.notify = settings.notify;`: `self.apply_hide_from_sharing(settings.meeting.hide_from_sharing, cx);`
- `meeting_reader.rs`: the `Float` arms return `self.meeting_float.as_ref().map(|float| &float.reader)` and `self.meeting_float.as_mut().map(|float| &mut float.reader)`.
- `meeting_event`, `MeetingUpdate`, after the loop over the panes:

```rust
                let float = (self.meeting_float.as_mut()).filter(|f| f.meeting.id == update.id);
                let float_again = float.is_some_and(|f| f.reader.take(update.clone(), now));
```

  and after the panes are read again: `if float_again { self.load_meeting_float(cx); }`, then `self.notify_meeting_float(cx);`.
- `set_meeting_status`, after the loop of `if let Some(ended) = ended`:

```rust
            let float = (self.meeting_float.as_mut()).filter(|f| f.meeting.id == ended);
            if let Some(float) = float {
                float.reader.settle();
                float.meeting.state = MeetingState::Ended;
                float.meeting.ended_at.get_or_insert_with(status::now_ms);
                self.load_meeting_float(cx);
            }
```

- `restart_meetings`: `if let Some(float) = &mut self.meeting_float { float.restart = true; }`.
- `sync_meetings`, after the `meetings_available` check:

```rust
        if let Some(float) = &mut self.meeting_float
            && std::mem::take(&mut float.restart)
        {
            float.reader.settle();
            self.load_meeting_float(cx);
        }
```

- `meeting_tick`, inside `if self.live.live().is_some()`: `self.notify_meeting_float(cx);`. After the check for a connection: `if self.meeting_float.as_ref().is_some_and(|f| f.reader.retry.due(now)) { self.load_meeting_float(cx); }`.
- `meeting_removed`, first line: `if self.meeting_float.as_ref().is_some_and(|f| f.meeting.id == meeting) { self.close_meeting_float(cx); }`.
- `rename_shown_meeting`, first lines: `if let Some(float) = self.meeting_float.as_mut().filter(|f| f.meeting.id == meeting) { title.clone_into(&mut float.meeting.title); }`.
- `meeting_pane.rs` `live_header`: the button, placed before `copy` in both layouts:

```rust
        let floating = (self.meeting_float.as_ref())
            .is_some_and(|float| float.meeting.id == live.meeting.id);
        let float_tip = if floating {
            "Close the floating transcript"
        } else {
            "Float the transcript"
        };
        let float = toggle_icon_button("meeting-float", Icon::AppWindow, floating, theme)
            .focus_stop(theme)
            .tooltip(tooltip(theme, float_tip, self.keymap.label(Command::MeetingFloat)))
            .on_press(
                true,
                cx.listener(|shell, _, window, cx| shell.toggle_meeting_float(window, cx)),
            );
```

`main.rs:385` quits when no Space window is left, so the floating window never keeps the app alive; `set_detached_shown` walks `self.windows`, which does not hold it, so it stays when Mkrew goes to the tray.
Change neither.

- [ ] **Step 6: Run the checks**

Run: `cargo test -p mkrew-ui -- meeting palette keymap detached`
Expected: PASS.
Run: `cargo clippy -p mkrew-ui --all-targets -- -D warnings`
Expected: clean, without the `dead_code` expectation of Task 4.

- [ ] **Step 7: Commit** `feat(ui): show the live transcript in a floating window`

---

### Task 6: Language, pin, problems and the way back

**Files:**
- Modify: `crates/mkrew-ui/src/shell/meeting_float.rs`, `shell/meeting.rs` (`open_live_meeting`), `shell/meeting_pane.rs` (`live_problems`), `shell/workspace.rs:269-285`, `main.rs:901`

**Interfaces:**
- Consumes: Task 5.
- Produces: `Shell::open_meeting_of(&mut self, project: Ulid, meeting: Ulid, window, cx)`, `Shell::meeting_float_to_pane(&mut self, cx)`, `Shell.meeting_reveal: Option<(Ulid, Ulid)>` (workspace, meeting), `meeting_pane::problems_of(live: &LiveMeeting) -> Vec<(MeetingSource, Problem)>`.

- [ ] **Step 1: Open any meeting's pane**

`open_live_meeting` keeps only the lookup, and its body moves:

```rust
    pub(crate) fn open_live_meeting(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let live = (self.live.live()).map(|live| (live.meeting.project_id, live.meeting.id));
        if let Some((project, meeting)) = live {
            self.open_meeting_of(project, meeting, window, cx);
        }
    }
```

`open_meeting_of` is the old body with `meeting` and `project` as arguments, and `self.meeting_reveal = Some((project, meeting));`.
The field's type and doc in `main.rs` change to match: "The workspace and the meeting to show once its tabs load."
In `workspace.rs`, where the tabs loaded:

```rust
        if let Some((_, meeting)) = self.meeting_reveal.take_if(|(at, _)| *at == project_id) {
            self.open_meeting_of(project_id, meeting, window, cx);
        }
```

and in `tabs_load_failed`: `self.meeting_reveal.take_if(|(at, _)| *at == project_id);`.

- [ ] **Step 2: Go back to the pane** in `shell/meeting_float.rs`

```rust
    /// The meeting's pane comes to the front, also out of the tray, and the window closes.
    pub(crate) fn meeting_float_to_pane(&mut self, cx: &mut Context<'_, Self>) {
        let Some(float) = &self.meeting_float else {
            return;
        };
        let (project, meeting) = (float.meeting.project_id, float.meeting.id);
        if !self.sidebar.projects().iter().any(|p| p.id == project) {
            let said = "Cannot show the meeting: its workspace is not listed.";
            return self.toast_error(said, cx);
        }
        let host = (self.space_of(project)).map_or_else(|| self.primary_host(), HostId::Space);
        // In Mkrew's window, never in this one: `host_of` does not know it.
        self.in_window(host, cx, move |shell, window, cx| {
            if shell.space_visible(host) {
                window.activate_window();
            } else {
                shell.restore_window(window, cx);
            }
            shell.open_meeting_of(project, meeting, window, cx);
            shell.close_meeting_float(cx);
        });
    }
```

- [ ] **Step 3: Share the problems**

In `meeting_pane.rs`, take the `named` closure and the `problems` call out of `live_problems`:

```rust
/// What is wrong with the sources of `live`.
pub(super) fn problems_of(live: &LiveMeeting) -> Vec<(MeetingSource, meeting_view::Problem)> {
    meeting_view::problems(&live.sources, |source| match source {
        MeetingSource::Client => !live.output.is_empty(),
        MeetingSource::Me => !live.input.is_empty(),
    })
}
```

`live_problems` maps over `problems_of(live)`.

- [ ] **Step 4: The controls**, in place of `float_controls` of Task 5

```rust
    fn float_controls(
        &self,
        float: &MeetingFloat,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::AnyElement> {
        let live = self.live.live().filter(|live| live.meeting.id == float.meeting.id);
        let translated = live.is_some_and(|live| live.translate)
            || float.reader.transcript.has_translation();
        let language = translated.then(|| {
            secondary_button("meeting-float-language", float.language.label(), theme)
                .flex_none()
                .whitespace_nowrap()
                .focusable_bordered(theme)
                .tooltip(tooltip(theme, float.language.tip(), ""))
                .on_press(true, cx.listener(|shell, _, _, cx| shell.next_float_language(cx)))
                .into_any_element()
        });
        let pin_tip = if float.pinned {
            "Stop keeping on top"
        } else {
            "Keep on top"
        };
        let pin = toggle_icon_button("meeting-float-pin", Icon::Pin, float.pinned, theme)
            .focus_stop(theme)
            .tooltip(tooltip(theme, pin_tip, ""))
            .on_press(
                true,
                cx.listener(|shell, _, window, cx| {
                    if let Some(float) = &mut shell.meeting_float {
                        float.pinned = !float.pinned;
                        mkrew_ui::desktop::set_topmost(window, float.pinned);
                    }
                    shell.notify_meeting_float(cx);
                }),
            );
        let back = icon_button("meeting-float-back", Icon::PanelRight, theme)
            .focus_stop(theme)
            .tooltip(tooltip(theme, "Back to the pane", ""))
            .on_press(true, cx.listener(|shell, _, _, cx| shell.meeting_float_to_pane(cx)));
        let close = icon_button("meeting-float-close", Icon::X, theme)
            .focus_stop(theme)
            .tooltip(tooltip(theme, "Close. The meeting goes on.", ""))
            .on_press(true, cx.listener(|shell, _, _, cx| shell.close_meeting_float(cx)));
        (language.into_iter())
            .chain([
                pin.into_any_element(),
                back.into_any_element(),
                close.into_any_element(),
            ])
            .collect()
    }

    fn next_float_language(&mut self, cx: &mut Context<'_, Self>) {
        let Some(float) = &mut self.meeting_float else {
            return;
        };
        float.language = float.language.next();
        // The cell it was in may not be shown any more.
        float.reader.selecting = None;
        let language = float.language;
        if let Some(saved) = &mut self.float_saved {
            saved.language = language;
            self.windows_dirty = true;
        }
        self.notify_meeting_float(cx);
    }
```

`float_saved` can still be `None` when the window was never moved.
So in `open_float_window`, after `bounds` is known, set it: `self.float_moved(bounds);`.

- [ ] **Step 5: The lines**, in place of `float_notices` of Task 5

```rust
    /// The lines over the words. A problem is solved in the pane: its line goes there.
    fn float_notices(
        &self,
        float: &MeetingFloat,
        live: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::AnyElement> {
        let problem = (self.live.live().filter(|_| live))
            .and_then(|live| problems_of(live).into_iter().next())
            .map(|(_, problem)| problem.text);
        let line = |text: SharedString| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::S))
                .px(px(space::M))
                .py(px(space::XS))
                .child(meta_line(theme, text).flex_1().min_w_0())
        };
        let warning = |el: gpui::Div| el.bg(rgb(theme.warning_bg));
        meeting_float::notices(self.connection.is_some(), live, float.exposed, problem)
            .into_iter()
            .map(|notice| match notice {
                Notice::NotConnected => line("Not connected".into()).into_any_element(),
                Notice::Exposed => {
                    warning(line("People can see this window if you share your screen.".into()))
                        .into_any_element()
                }
                Notice::Ended => line("Meeting ended".into())
                    .child(
                        secondary_button("meeting-float-open", "Open meeting", theme)
                            .flex_none()
                            .focusable_bordered(theme)
                            .on_press(
                                true,
                                cx.listener(|shell, _, _, cx| shell.meeting_float_to_pane(cx)),
                            ),
                    )
                    .into_any_element(),
                Notice::Problem(text) => warning(line(text.into()))
                    .id("meeting-float-problem")
                    .focus_stop(theme)
                    .pressable(Look::Row, true, theme)
                    .tooltip(tooltip(theme, "Open the pane to fix this", ""))
                    .on_press(
                        true,
                        cx.listener(|shell, _, _, cx| shell.meeting_float_to_pane(cx)),
                    )
                    .into_any_element(),
            })
            .collect()
    }
```

- [ ] **Step 6: Run the checks**

Run: `cargo test -p mkrew-ui -- meeting palette`
Expected: PASS.
Run: `cargo clippy -p mkrew-ui --all-targets -- -D warnings`
Expected: clean.
Run: `git diff master -- crates/mkrew-ui/src/shell/meeting_float.rs | grep -nE '\.(hover|active|cursor_pointer)\(|0x[0-9a-f]{6}'`
Expected: no line.

- [ ] **Step 7: Commit** `feat(ui): go back to the pane, pick languages and unpin the floating transcript`

---

### Task 7: Smoke test, documents and full verify

**Files:**
- Create, then delete: `crates/mkrew-daemon/examples/fake_speech.rs`
- Create: `docs/decisions/0153-floating-transcript.md`, `docs/screenshots/meeting-float-{dark,light}.png`
- Modify: `docs/SPEC.md`, `docs/HUMAN_CHECKS.md`, `docs/PROGRESS.md`

- [ ] **Step 1: Write a provider that keeps talking** (throwaway)

```rust
//! Throwaway: a speech provider on 127.0.0.1:9777 for smoke tests. Never commit this.
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message;

#[tokio::main]
async fn main() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:9777").await.unwrap();
    while let Ok((tcp, _)) = listener.accept().await {
        tokio::spawn(async move {
            let Ok(mut socket) = accept_async(tcp).await else { return };
            let Some(Ok(start)) = socket.next().await else { return };
            let client = start.into_text().is_ok_and(|text| text.contains("diarization"));
            let mut tick = tokio::time::interval(Duration::from_secs(if client { 2 } else { 7 }));
            let mut n = 0u32;
            loop {
                let answer = tokio::select! {
                    _ = tick.tick() => {
                        n += 1;
                        let (at, end, speaker) = (n * 2_000, n * 2_000 + 900, n / 3 % 2 + 1);
                        if client {
                            format!(r#"{{"tokens":[{{"text":" Can we move release {n} to Thursday?","is_final":true,"start_ms":{at},"end_ms":{end},"speaker":"{speaker}"}},{{"text":" Mình dời bản {n} sang thứ Năm nhé?","is_final":true,"translation_status":"translation"}}]}}"#)
                        } else {
                            format!(r#"{{"tokens":[{{"text":" Yes, note {n}.","is_final":true,"start_ms":{at},"end_ms":{end}}}]}}"#)
                        }
                    }
                    message = socket.next() => match message {
                        Some(Ok(Message::Binary(_))) => continue,
                        Some(Ok(Message::Text(text))) if text.is_empty() => r#"{"finished":true}"#.into(),
                        Some(Ok(_)) => continue,
                        _ => return,
                    },
                };
                if socket.send(Message::Text(answer.into())).await.is_err() { return }
            }
        });
    }
}
```

- [ ] **Step 2: Start the sandbox**

Run: `cargo build -p mkrew-ui -p mkrew-daemon -p mkrew-cli -p mkrew-fakeagent --bins` and `cargo build -p mkrew-daemon --example fake_speech`; start the example as a background job.
Set `MKREW_MEETING_URL=ws://127.0.0.1:9777`, `MKREW_MEETING_AUDIO=fake` and `MKREW_SECRETS=memory` in the shell that runs `powershell -File scripts/smoke.ps1 start -Theme dark`.
Before the UI is used, put `[meeting]` with `hide_from_sharing = false` in the sandbox's `config\settings.toml`: a hidden window gives a black screenshot.
Start a meeting through the palette ("Meeting: Start / end"), with any text as the key.

- [ ] **Step 3: Go through the window**

Use `-Window "Mkrew transcript"` to act on it. Look at a screenshot after each point.

1. The header button opens it; words arrive in both windows; the main window's button looks selected.
2. Page Up in it stops following and shows "Back to live"; the pane goes on following.
3. Two quick presses on the header button, then a third: one window is there, not two (`smoke.ps1 windows`).
4. EN + VI, EN, VI: "Me" rows keep their words in each.
5. 300 x 180: the time and all buttons are inside the window, the title is cut.
6. Drag over words, Ctrl+C, Esc: the window stays open.
7. Back to the pane, once with the pane open and once after closing it.
8. End the meeting with the window open: "Meeting ended", the words stay, "Open meeting" goes to the pane.
9. Stop the example during a meeting: the problem line shows, and a press goes to the pane.
10. Stop the sandbox's daemon: "Not connected"; when Mkrew has a daemon again, the words are there.
11. Restart the sandbox UI: the window does not open by itself; opened again it has its old place and language.

Fix what looks wrong, also when it is not from this plan.
Save `docs/screenshots/meeting-float-dark.png`, and the light one after a `stop` and a `start -Theme light`.

- [ ] **Step 4: Remove the throwaway parts**

Run `scripts/smoke.ps1 stop`, stop the example, delete `fake_speech.rs`.
Run: `git status --short`
Expected: documents and screenshots only.

- [ ] **Step 5: Write the documents**

`docs/decisions/0153-floating-transcript.md`:

```markdown
# 0153 - Floating transcript

- Date: 2026-12-30
- Status: accepted (amends ADR 0132; SPEC §20O)
- Protocol and migration: none.

## Context

During a call the user had to split the screen between the call app and Mkrew to read the transcript.

## Decision

- One small window shows the live meeting's words, above other windows, with a button back to the pane.
- It is a normal GPUI window made topmost, not `WindowKind::PopUp`: that kind has no resize border and cannot be unpinned.
- It is not a `HostId`: it has no tabs, panes or workspace.
- A pane and the window each hold a `Reader`, so they scroll and select apart and either may close first.
- It is hidden from screen sharing with `SetWindowDisplayAffinity`, on by default (`[meeting] hide_from_sharing`).
  When Windows refuses, the window says so and still opens.

## Consequences

- The text of the live meeting is held twice while both are open.
- The user's own screenshots do not show the window while the setting is on.
- The setting is a request to Windows, not a security boundary, and it does not cover the Mkrew window.
- "Me" rows have no translation, so the `VI` choice shows their original.
```

`docs/SPEC.md`: in §20O a new item before "Not done", and "a floating window" leaves that list:

```markdown
13. **Floating transcript (ADR 0153).**
    A button in the live header and "Meeting: Float the transcript" open one small window above all others, without taking the keyboard; the same again closes it.
    It shows the words only: no notes, meters or End. The translation stands under the original, and a button goes through both, the original and the translation; a row without a translation shows its original.
    Pin is on at each opening. "Back to the pane" brings the meeting's pane to the front, also out of the tray, or opens one, and closes the window.
    When the meeting ends the words stay, with "Open meeting"; a deleted meeting closes it.
    It stays when Mkrew goes to the tray and never keeps Mkrew alive. Its place and language are kept in `windows.json` (`meeting_float`); it does not open by itself.
    `[meeting] hide_from_sharing` (default true) leaves it out of screen sharing and screenshots; if Windows refuses, the window says so.
```

Also: the `[meeting]` settings block (`hide_from_sharing = true    # ADR 0153; set in Settings, not by the form`), the palette row of line 1964 (`Open / Start or end / Float the transcript / Keywords`), and the `windows.json` line 1435 (`and the floating transcript's place and language (`meeting_float`)`).

`docs/HUMAN_CHECKS.md`, a new section "2026-12-30 Floating transcript (ADR 0153)":

```markdown
- [ ] **Teams, whole screen shared:** the other person does not see the window; with the setting off they do.
- [ ] **Zoom:** the same.
- [ ] **Full screen call:** the window stays above it.
- [ ] **Keyboard:** open the window from the palette, go on typing in the call app, scroll the window with the wheel.
- [ ] **Two displays with different scale:** open, drag across, close, open again; then unplug the display that held it.
- [ ] **Way back:** with Mkrew minimized, and with Mkrew in the tray.
```

`docs/PROGRESS.md`: one note in "Notes for the next session" in the style of the others.

- [ ] **Step 6: Full verify**

Run: `sh scripts/verify.sh`
Expected: `verify: OK`. If rustc crashes on the test builds, follow the trap in PROGRESS: fmt, clippy, then `cargo test --workspace -j 4`.

- [ ] **Step 7: Commit** `docs(meeting): record the floating transcript (ADR 0153)`
