# Floating meeting transcript

Status: design approved in chat by the user on 2026-12-30; this written spec waits for review.
Builds on: `2026-12-23-meetings-live-design.md`, SPEC §20O, ADR 0132 and ADR 0133.
ADR to write with the implementation: 0150 (0149 is taken by `feat/seamless-frame`; check the number again before merging).
Protocol and migration: none.

## 1. Goal

During a call the user reads the transcript over the call app, without splitting the screen between that app and Mkrew.

Done means:

1. One press in a live meeting opens a small window with the transcript only, which stays above the call app.
2. One press in that window goes back to the meeting's pane.
3. People who watch a shared screen do not see the window, unless the user turned that off.

Decided by the user on 2026-12-30:

- The window shows the transcript and no notes.
- It has a button that goes back to the pane.
- It is hidden from screen sharing by default, with a switch in Settings.

Windows only and not in a machine window, as meetings are (`Shell::meetings_available`).

## 2. Opening

- The header of a live meeting gets an icon button, tooltip "Float the transcript".
  In a narrow pane it stands in the second row, beside Copy.
- The palette gets "Meeting: Float the transcript", listed while a meeting is live.
  There is no default shortcut; the user can bind one.
- Both are a toggle: while the window shows this meeting, the button looks selected, its tooltip is "Close the floating transcript", and a press closes the window.
- There is one floating window at most.
  Asked for while it still shows an older meeting, it changes to the live one.
- The window opens without taking the keyboard, so the user goes on typing in the call app.
  A later click in it activates it as any window, which text selection and Ctrl+C need.
- The pane stays as it is, with its own scroll position, selection and notes.

## 3. The window

### 3.1 Header

One row, which also drags the window. From left to right:

| Part | Behavior |
| --- | --- |
| Red dot, title, running time | The title shrinks first, with an ellipsis; the time never does |
| Language | See 3.3 |
| Pin | On at each opening; off lets other windows cover it |
| Back to the pane | See 4 |
| Close | Closes this window only; the meeting goes on |

Icon buttons have tooltips, hover, active and a visible focus ring.
Pin shows its state by its fill and by its tooltip ("Keep on top" or "Stop keeping on top"), not by color alone.

There is no End button, level meter, translate switch or opacity control: those stay in the pane or are not wanted.

### 3.2 Transcript

- Rows, speaker lines, marks and unfinished words follow the same rules as in the pane.
- The text follows new words; scrolling up stops that and shows "Back to live".
- Text in a cell can be selected and copied with Ctrl+C.
- Up, Down, Page Up, Page Down, Home and End scroll; Esc clears a selection and does nothing else.
- Before the first word it says "Listening. Words show up here as people speak."

### 3.3 Languages

The translation stands under its original in muted text, because two columns do not fit.
The language button goes through three choices, and its tooltip names the present one:

| Label | Shows |
| --- | --- |
| `EN + VI` | The original, with its translation under it |
| `EN` | The original only |
| `VI` | The translation; a row without one shows its original |

- Only the client's words are translated today, so "Me" rows always show their original.
- Unfinished words have no translation yet; they show as the original in every choice.
- The button is hidden while translation is off and no row has a translation.
- The choice changes only what this window shows, not the meeting's translate setting.

### 3.4 Size and place

- It opens at 420 x 320, at the bottom right of the display that holds the Mkrew window, 24 from the edges of the work area.
- It can be resized down to 300 x 180, and cannot be minimized or maximized.
- Its bounds and language choice are kept in `windows.json`, in an optional field; a file without the field loads as before.
- Saved bounds that no display shows any more move to the primary display (`window_place::restored`).
- After a restart of Mkrew the window does not open by itself.
- All sizes are tokens in `theme.rs`.

## 4. Going back to the pane

The button brings the pane that shows this meeting to the front, then closes the floating window.

- It works for a pane in a Space window or a detached window, and shows a window that is minimized or hidden in the tray.
- Without such a pane, a new one opens in the meeting's workspace.
- It works the same after the meeting ended.
- If the pane cannot be shown, the floating window stays open and an error toast says why.

## 5. Other states

| State | What the window shows |
| --- | --- |
| A source has a problem | One line with the problem's text; a press goes back to the pane, where the fix is |
| No daemon | "Not connected", a faded time, and the words so far; they are read again after the reconnect |
| The transcript cannot be read | "Cannot load this meeting" and "Try again" |
| The meeting ended | The words stay, the dot goes, and a line says "Meeting ended" with "Open meeting" (section 4) |
| The meeting was deleted | The window closes |

- Hiding Mkrew to the tray keeps the floating window on screen.
- It never keeps Mkrew alone alive: when the last Space window closes, the app quits as today, with the questions of SPEC §20O item 10.

## 6. Hidden from screen sharing

- A new setting `[meeting] hide_from_sharing`, default `true`.
  Settings > General > Meetings: "Hide the floating transcript from sharing", with the help "People who watch your shared screen do not see it. Your own screenshots do not show it either."
- A change applies at once to an open window.
- It uses `SetWindowDisplayAffinity` with `WDA_EXCLUDEFROMCAPTURE` (Windows 10 version 2004 or later).
- It is set while the window is built, before any words are drawn.
- If Windows refuses, the window still opens and says in one line: "People can see this window if you share your screen."
- It covers this window only.
  The Mkrew window with the pane is still visible to people who watch the whole screen.
- This is a request to Windows, not a security boundary: a camera, or a capture tool that ignores it, still sees the text.

## 7. Structure

### 7.1 One reader, two places

Today the transcript, its list state and its selection are fields of `OpenMeeting`, and the drawing code finds them by pane id.
They move into a `Reader`: transcript, list state, measured layout, scroll bar drag, selection and retry.
`OpenMeeting` holds one and the floating window holds another.

- Drawing and input take a `ReaderId`, either `Pane(Ulid)` or `Float`, so rows, selection and scrolling exist once.
- Row layout is a parameter: two columns, or stacked with a language choice.
- `meeting.update`, the end of a meeting, a missed update and a reconnect go through all readers of that meeting.
- Two readers hold the text twice while both are open.
  This is accepted: sharing it would tie the pane's life to the window's.

### 7.2 Parts

| Part | Holds |
| --- | --- |
| `mkrew_ui::meeting_float` (pure) | Language choice, which texts a row shows, the state line, the first bounds |
| `shell/meeting_float.rs` | The state in `Shell`, the root view, open, close, go back, drawing |
| `desktop::{set_topmost, set_hidden_from_capture}` | The Windows calls; no-ops elsewhere |
| `mkrew_core::settings` | `hide_from_sharing` and its row in Settings |

- It is a `WindowKind::PopUp` that gets a resize border and a taskbar button through its window styles; the pin uses `SetWindowPos`.
  A probe on 2026-12-30 showed why: Windows ignores `HWND_TOPMOST` for a normal GPUI window that opens without the keyboard, while a popup is topmost from its creation.
- It is not a `HostId`: it has no tabs, panes, workspace or place in the activation order.
  `host_of` takes an unknown window for the primary Space window, so its handlers never pass their own window to code that asks for the host.
- Requests for its data do not depend on its window, so closing it during a read is safe.

### 7.3 Redraws

- `meeting.update` redraws the floating window beside the panes of that meeting, never the terminals (ADR 0118).
- `meeting.level` does not redraw it.
- The 500 ms tick redraws it for the running time while its meeting is live.

## 8. Risk to test first

The plan starts with a throwaway probe of a GPUI window on Windows, because three things are not proven:

1. `WDA_EXCLUDEFROMCAPTURE` works with GPUI's swap chain, with DirectComposition off as Mkrew sets it.
2. The window stays above a full-screen call app and opens without taking the keyboard.
3. Resizing works after the minimize and maximize styles are removed.

If 1 fails, stop and ask the user: hiding by default is a requirement.
Whether Teams and Zoom respect it needs a real call, so that is a manual check.

## 9. Tests

Automated:

- Which texts a row shows for each language choice, with and without a translation, and for "Me" rows.
- First bounds on displays of several sizes, and saved bounds on a display that is gone.
- `windows.json` with and without the new field.
- `hide_from_sharing` is `true` when missing, and saving the New meeting form does not change it.
- Two readers of one meeting get the same updates while their scroll positions stay apart; a missed update makes each read again.
- The existing meeting tests pass after the `Reader` move.

Smoke test with `scripts/smoke.ps1` and the fake audio device: open, resize, scroll up, language choices, pin, go back with the pane open and closed, end of the meeting.
Screenshots in dark and light need `hide_from_sharing = false` in the sandbox.
The repository has no `e2e/` folder and no web UI for this feature, so there are no e2e case IDs.

Manual, in HUMAN_CHECKS:

- Teams and Zoom, sharing the whole screen, with the setting on and off.
- A call app in full screen.
- Displays with different scale factors, and unplugging the display that holds the window.
- Going back while Mkrew is minimized and while it is in the tray.

## 10. Documents

With the implementation: SPEC §20O (a new item, and "a floating window" leaves "Not done"), the `[meeting]` settings block, the palette table, the `windows.json` text, ADR 0150, HUMAN_CHECKS and PROGRESS.

## 11. Not in this work

Notes, End or meters in the window, opacity, click-through, opening by itself, several floating windows, finished meetings from the list, translation of "Me" rows, macOS and Linux.
