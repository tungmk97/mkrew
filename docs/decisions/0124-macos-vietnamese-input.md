# 0124 - Vietnamese input on macOS (patched GPUI macOS backend)

- Date: 2026-12-03
- Status: accepted (SPEC §13); changes the IME routing in ADR 0099
- Protocol: unchanged. Migration: none.

## Context

On macOS, Vietnamese typing in a terminal pane or a text field was wrong or did not work at all.
The cause is in GPUI's macOS backend (`gpui-pre-macos` 0.3.7), not in `ime::Typing`.
The latest release (0.3.15, 2026-11-30) has the same code.

1. EVKey, OpenKey, Gõ Nhanh and DauKey run on a plain keyboard layout.
   They erase the typed letters with posted Backspace keys, then post the finished text ("ê", "ường") in a key event's Unicode string.
   That event's key code types something else: OpenKey uses 0 ("a"), DauKey 0x6C (nothing).
   `parse_keystroke` took `key_char` from what the key code types on the layout and ignored the event's own text.
   So `aa` became `a` and `tieengs Vietj` became `ta Va`.
2. macOS's own Vietnamese Telex and VNI are ASCII-capable input modes.
   GPUI gave printable keys to the input method first only for modes that are not ASCII-capable (kana, Pinyin, Hangul).
   The terminal and the fields typed the letters themselves, so Telex never saw them: `tieesng` stayed `tieesng`.

Windows is not affected: Unikey's text arrives as `WM_CHAR` and goes through the input handler.

The same two bugs were found and fixed in herdr's copy of the same crate ([herdr#93](https://github.com/herdrdev/herdr-app/issues/93), [herdr#230](https://github.com/herdrdev/herdr-app/issues/230), [PR #237](https://github.com/herdrdev/herdr-app/pull/237)).

## Options

1. Work around it in Mkrew. Not possible: the event's own text is gone by the time a `KeyDownEvent` reaches a view.
2. Wait for upstream. Neither fix is in a gpui-pre release.
3. Keep a copy of `gpui-pre-macos` 0.3.7 in `vendor/` with the two fixes, used through `[patch.crates-io]`.

## Decision

Option 3.
Every edit in `vendor/gpui-pre-macos` is marked `MKREW:`.

- `events.rs`: when Option is not held and the event's text is not empty and differs from what its key code types, `key_char` is `None` (`posted_text`).
  GPUI then hands the key to `NSTextInputContext`, whose `insertText:` types the event's own text through `ime::Typing`.
  Caps Lock is now part of the layout text, so a letter typed with Caps Lock is not taken for posted text.
- `window.rs`: `is_ime_input_source_active` is true for every input mode, ASCII-capable or not, and for third-party input methods (`kTISTypeKeyboardInputMethodWithoutModes`, `kTISTypeKeyboardInputMethodModeEnabled`).
  Printable keys reach the input method first wherever an input handler prefers it, which `ime::Typing` always does.

`vendor` is excluded from the workspace, so fmt, clippy and the test suite do not run on it.
Its two tests (`events::tests`) need macOS.

## Consequences

SPEC §13 says that every macOS input mode gets printable keys first, and that posted text is typed as posted.
Upgrading `gpui-pre` now means checking that the patch still applies, or dropping it once a release has both fixes.
`Cargo.lock` lists `gpui-pre-macos` without a registry source.
Nothing here could be run on a Mac: `docs/HUMAN_CHECKS.md` lists what to try.
