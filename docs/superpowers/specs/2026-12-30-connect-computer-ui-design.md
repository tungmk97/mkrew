# Connect to a computer: entry point, dialog and window identity

Status: approved by the user on 2026-12-30.
Builds on: `2026-10-29-remote-machine-design.md` and ADR 0089.
ADR to write with the implementation: 0147 (check the number again before merging).

## 1. Goal

Mkrew can already work on another computer over SSH, but the user could not find where to do it.
Three things must become true:

1. The way to connect is where the user already looks to change where they work.
2. A connection problem shows in the form that caused it, with the typed text kept.
3. Every window says in words which computer it works on.

Decided by the user on 2026-12-30:

- The entry point is the workspace switcher (not a title bar icon, not a sidebar section).
- Every window states whether it is on this computer or on another one.

Unchanged: one window per computer, SSH as the only transport, no protocol change, no migration.

## 2. Which computer a window is on

### 2.1 The computer chip

Every window shows the chip as the first element of its title bar: Space windows, a window per workspace, and detached windows.

| Window | Icon | Text | Dot |
| --- | --- | --- | --- |
| This computer | `monitor` | `This computer` | none |
| Another computer | `server` | the machine's name | connection state, as today |

- The chip of another computer has an accent outline and `text` colored words; the chip of this computer has no outline and `text-muted` words.
  Icon, words and outline all differ, so color is never the only cue.
- The chip never hides, also when it is the only computer, while disconnected, and without a workspace.
- A long name ends with an ellipsis at `TITLE_CHIP_MAX_WIDTH`; the tooltip has the full name and the state in words.
- The chip is not clickable.
- In a detached window the chip stands before the tab area, and the tab area shrinks first.

### 2.2 The OS window title

The title is what the taskbar, Alt+Tab and Mission Control show.

| Window | This computer | Home PC |
| --- | --- | --- |
| One window | `Mkrew - This computer` | `Mkrew - Home PC` |
| Window per workspace | `<workspace> - This computer - Mkrew` | `<workspace> - Home PC - Mkrew` |
| Detached | `<tab title> - This computer` | `<tab title> - Home PC` |

One pure function builds all of them.
It is used at window creation and by the per-frame title checks in `space_render.rs` and `detached_render.rs`, which today build a title without the computer's name.

## 3. Entry points

### 3.1 Workspace switcher (this computer's window)

After `Add workspace…` the menu gets a separator and an `Other computers` part:

- one row per machine: state dot, name, short state in words (`MachineState::short_label`);
- `Connect to a computer…`, always the last row.

A click on a machine opens or raises its window, as Settings → Machines → Open does.
Without machines the label is left out and only `Connect to a computer…` shows.
With a broken `machines.toml`, `Connect to a computer…` opens Settings → Machines, which shows the error.
The switcher of another computer's window does not have this part, because only this computer's window manages the list.

### 3.2 No workspaces yet

The switcher is hidden without a workspace.
The sidebar's empty state therefore gets a secondary button `Connect to a computer…` under `Add workspace`, in this computer's window only.

### 3.3 Palette and Settings

- The palette entry `Machine: Add…` becomes `Connect to a computer…` and opens the dialog; `Machine: Open <name>` stays.
- Settings → Machines keeps its rows with Open and Remove, and each row gets Edit.
  Its `Add machine…` button becomes `Connect to a computer…`.
  Both open the dialog of section 4, and the inline form is deleted.

## 4. The dialog

Built with `dialog_frame`, like the other dialogs.

### 4.1 Fields

1. **Host**, focused: `user@host or an SSH alias`.
2. **Name**: follows Host until the user types in it.
   The suggestion is the part after the last `@`, cut to 40 characters.
3. **Advanced**, folded: `mk path (optional)`.
   It opens by itself when the path is refused, when the failure is that `mk` was not found, or when an edited machine has a path.

A muted line says: "The other computer needs Mkrew, an SSH server and this computer's SSH key."

### 4.2 Connect

1. Validate with the rules of `Machines::add`; a refusal shows under its field and nothing runs.
2. Run `connect_machine` off the UI thread.
   The button shows `Connecting…`, the fields are locked, and Cancel stays available.
3. On success, drop the test connection, save `machines.toml`, close the dialog and open the machine's window.
4. On failure, keep the dialog and its text, and show the reason and the hint.
   The buttons are then `Save anyway`, `Cancel` and `Connect`.

`Save anyway` saves and opens the window without a check, for a computer that is off now.
It goes away when a field changes, because the shown failure no longer belongs to the text.
A version mismatch is a failure here too and shows its existing message.

Cancel or Esc during a check closes the dialog at once.
Each check has a number, and a result with an old number is dropped, so a cancelled check never saves or opens anything.
The `ssh` child of a cancelled check ends when its attempt returns.
As with every connection, a check starts the daemon on the other computer if none runs there.

### 4.3 Edit

The dialog has the title `Edit <name>`, filled fields and the button `Save` in place of `Connect`.
Name is read-only, because the window's saved layout and viewed state are stored under it; to rename, remove the machine and connect again.
Save runs the same check and offers the same `Save anyway`.

A running window keeps the address it started with.
After the save, a window started by this launcher is asked to quit and opens again if it is gone within 60 seconds.
If the user keeps it open to save files, the new address applies the next time it opens.
For a window this launcher did not start, a toast says "Close and reopen <name> to use the new address."

### 4.4 Text change

The hint about a missing `mk` ends with "Set the mk path for this machine." without naming Settings, because the field can now be in the same dialog.

## 5. Code

| Part | Place |
| --- | --- |
| Dialog state: fields, suggested name, check number, failure (pure) | new `mkrew_ui::machine_dialog` |
| Dialog drawing, check, save | new `shell/machine_dialog.rs` |
| Replacing one entry with the same validation as `add` | `machines.rs`, `Machines::update` |
| Window title function (pure) | `machines.rs` |
| Chip in every window | `shell/chrome.rs` |
| Switcher rows, empty state | `shell/chrome.rs`, `shell/sidebar.rs` |
| Removed: `AddForm`, `Focus::Add`, `Effect::AddMachine`, `add_machine_form` | `settings_dialog.rs`, `shell/machines.rs` |

All looks come from `theme.rs` tokens and the shared widgets.

## 6. Tests

No test runs `ssh` or uses the network.

- Name suggestion: from `user@host`, from an alias, over 40 characters, and not after the user typed a name.
- Dialog state: a late result after Cancel is dropped; a field change clears the failure and `Save anyway`; the `mk` failure opens Advanced.
- `Machines::update`: keeps the order, refuses what `add` refuses, accepts the machine's own name.
- Titles: every cell of the table in 2.2.
- Switcher rows: no machines, two machines, a broken file, and another computer's window.
- Palette: the entry shows in this computer's window only.

Checked by eye in dark and light, with screenshots or a HUMAN_CHECKS entry: the chip in all window kinds at the minimum width, the switcher, and the dialog idle, checking and failed.
HUMAN_CHECKS also gets one real connection over SSH, one failure, and one Edit while the window runs.
The project has no `e2e/` folder and no web UI for this feature, so no e2e case applies.

## 7. Not included

- Finding computers on the network.
- Installing SSH keys or Mkrew on the other computer.
- Password login.
- Several computers in one window.

## 8. Documents to change with the code

SPEC §10 (switcher, title bar, machine windows, empty state, window titles), SPEC §14 (Settings → Machines, palette), README "Work on another computer", ADR 0147, HUMAN_CHECKS and PROGRESS.
