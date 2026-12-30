# Tools pane: small developer tools inside Mkrew

Status: approved by the user on 2026-12-30.
Builds on: typed panes (ADR 0108), the `+` row (SPEC §10), the palette (SPEC §13).
ADR to write with the implementation: the next free number when the work merges (0149 and 0150 are taken by other branches).
SPEC section to write: §20T (check the letter again before merging).

## 1. Goal

While developing, the user opens only Mkrew.
Today formatting JSON, hashing a text or reading a JWT still means a web page or another app.

Decided by the user on 2026-12-30:

- The tools are in a pane that the palette and the `+` row open.
- Both groups of tools are built: the daily ones and the second group.

Success means:

1. From any pane, the palette opens the wanted tool with the caret in its input: paste, read, copy.
2. Every tool works without the mouse and without a network.
3. What the user pastes stays in memory.

Unchanged: no protocol change, no migration, no daemon work.

## 2. The tools

Thirteen tools in five groups.
"Part" is the implementation plan that builds the tool (section 9).

| Group | Tool | Id | Part |
| --- | --- | --- | --- |
| Data | JSON | `json` | 1 |
| Data | Convert (JSON, YAML, TOML, CSV) | `convert` | 2 |
| Encode | Base64 | `base64` | 1 |
| Encode | URL encode | `url` | 1 |
| Encode | JWT decode | `jwt` | 1 |
| Encode | QR code | `qr` | 2 |
| Hash and generate | Hash and HMAC | `hash` | 1 (text), 2 (files, HMAC) |
| Hash and generate | Generate (UUID, ULID, secret) | `generate` | 1 |
| Time | Timestamp | `time` | 1 |
| Time | Cron | `cron` | 2 |
| Text | Regex | `regex` | 2 |
| Text | Diff | `diff` | 2 |
| Text | Text (case, lines) | `text` | 2 |

### 2.1 JSON

Modes: Format (default), Minify, Escape, Unescape.
Format has an indent choice: 2 spaces (default), 4 spaces, tab.

- Format and Minify change only the white space between tokens.
  Key order, duplicate keys, the digits of numbers and the escapes in strings stay as typed.
  Parsing into values and printing them again would round large numbers, so it is not used.
- `serde_json` checks the text first; an error shows its message with line and column, and the input caret can jump there.
- Escape turns any text into one JSON string with its quotes; Unescape reads one JSON string, with or without the outer quotes.
- JSON with comments and several documents in one text are errors.

### 2.2 Convert

`From` and `To` are JSON, YAML, TOML or CSV; choosing the same format twice swaps them.
Conversion never loses data silently:

- A number that the parser cannot keep exactly is an error that names it, not a rounded value.
- `null` to TOML is an error with its path, because TOML has no null.
- A YAML text with several documents is an error.
- YAML and TOML comments cannot be kept; a note under the output says so when the input has any.
- YAML anchors are written out in full.
  A text that grows past the output limit (section 5) is an error, so an alias bomb cannot fill the memory.
- TOML dates become strings.
- To CSV needs an array of flat objects or of arrays; a nested value is an error with its path.
  The header has every key in the order it first appears; a missing key is an empty cell.
- From CSV, the first row is the header and every value is a string.
  A repeated header name is an error.
- Key order is kept in every direction that the target format allows.
  TOML needs plain keys before tables, so these can move.

### 2.3 Base64

Direction: Encode or Decode; for Encode, Standard or URL-safe and padding on or off.
Decode accepts both alphabets, with or without padding, and ignores white space.
Bytes that are not UTF-8 show as their size and a hex view of the first 4 KiB, never as damaged text.

### 2.4 URL encode

Direction: Encode or Decode; type: Component (default) or Form, where a space is `+`.
A broken `%` sequence, or bytes that are not UTF-8, is an error with its position.

### 2.5 JWT decode

Shows the header and the payload as formatted JSON, and `iat`, `nbf` and `exp` in local time with "expired 3 hours ago" or "expires in 20 minutes".
A line that is always visible says "Signature not verified".
A leading `Bearer ` is ignored.
An encrypted token (JWE, five parts) shows its header and says that the payload is encrypted.

### 2.6 Hash and HMAC

All results at once, one row each with Copy: SHA-256, SHA-512, SHA-1, MD5.
SHA-1 and MD5 are marked "not for security".

- Text is hashed as UTF-8 with LF or CRLF line ends, which the user chooses, and a line states both and the byte count, because they change the hash.
  The editor cannot keep the line ends of a pasted text; for exact bytes, hash the file.
- "Choose file…" hashes a file in blocks, with progress and Cancel.
  The file is on the computer that shows the window, also in another computer's window.
- "HMAC key" is a masked field; with a key every row is the HMAC of the same input.
- "Compare with" takes an expected value and marks the matching row, or says that none matches.
  Case and surrounding white space are ignored.

### 2.7 Generate

Kind: UUID v4 (default), UUID v7, ULID, Secret.
Count: 1 to 100.
A secret has a length of 8 to 128 bytes (default 32) and a format: hex, base64url, or letters and digits.
For letters and digits, the number is the count of characters, and each character is picked without bias.
Values come from the operating system's random source.
Opening the tool shows one value; "Generate" (Ctrl+Enter) makes new ones.

### 2.8 Timestamp

One field takes a Unix time or a date.

- For digits, the unit (s, ms, µs, ns) follows from the size, is shown, and can be changed.
- A date is RFC 3339, or `YYYY-MM-DD` with an optional `HH:MM[:SS]`, read as local time when it has no offset.
- A local time that a clock change skips is an error; one that happens twice shows both results.

Rows with Copy: seconds, milliseconds, UTC, local time with its offset, and the distance to now.
"Now" fills in the current time.

### 2.9 Cron

Takes the five-field form that Mkrew schedules use, and shows it in words with the next five times in local time.
It uses the parser of `mkrew_core::schedule`, so a cron that works here works in a schedule.

### 2.10 Regex

A pattern field, the flags `i`, `m`, `s` and `x`, a test text and an optional replacement.
Matches are marked in the text, and a list shows each match with its position and groups; with a replacement, the result shows below.

The engine is `fancy-regex`, which has lookaround and back references.
A muted line says "Rust syntax (fancy-regex). JavaScript and PCRE differ in places."

A pattern can take exponential time.
Therefore the engine has its backtrack limit, a run stops at 10,000 matches or after 1 second between matches, and the pane says that the list was cut.

### 2.11 Diff

Two editors, Left and Right, and a line diff below with changed words marked.
Options: ignore white space at line ends, ignore case.
After 1 second the diff uses its coarser result, which is still correct.

### 2.12 Text

One action at a time, applied to the whole input:

- case: lower, UPPER, camelCase, PascalCase, snake_case, kebab-case, CONSTANT_CASE (each line on its own);
- lines: sort, sort descending, remove duplicates (the first one stays), reverse, trim, remove empty lines.

A line under the output counts lines, words, characters and bytes.
"Use as input" moves the result to the input, so actions can follow each other.

### 2.13 QR code

Draws the text as a QR code, black on white in both themes so that phones can read it.
"Copy image" copies a PNG.
A text that is too long for a QR code is an error that says so.

## 3. Opening

- **Palette:** "Tools: Open" shows the list, and one entry per tool opens it.
  The entries name what people search for, for example "Tools: JSON format, minify, validate" and "Tools: UUID, ULID, secret".
- **`+` row:** a Tools item after Database (tooltip "New tools pane"), and a "Tools" row in the `▾` menu.
  A click opens a new tab, a drag splits at the drop edge, as for the other panes.
- **Keyboard:** the command `tools_open` has no default key, because every free combination would be taken from the terminal.
  The user can give it one in Settings → Keyboard.

A palette entry uses the Tools pane of the shown tab when there is one, and switches it to the tool.
Otherwise it splits right of the focused pane, or opens a new tab when no tab is shown.
The `+` row always makes a new pane.

As every pane, a Tools pane belongs to a workspace, so without a workspace the entries are not listed.
It works in Space windows, detached windows and another computer's windows.
The clipboard is never read by itself; the input has the caret, so Ctrl+V is enough.

## 4. The pane

### 4.1 Two pages

**List:** a search field with the caret, and the tools by group with an icon, a name and one line of text.
Up, Down and Enter pick a tool; the search uses the palette's fuzzy match.
No match shows "No tool matches." with "Clear search".

**Tool:** a header with "All tools" (back), the tool's name, its modes and options, and close.
Below are the input and the output: side by side from 640 px of pane width, else one above the other.
Tools with rows as a result (Hash, Generate, Timestamp) show the rows in place of the output text.

Esc in a tool first closes an open menu or the find bar, then goes back to the list.

### 4.2 Input and output

- The input is the plain editor the SQL area uses, with its keys, undo, IME and scroll bar.
- The output is read only, and its text can be selected and copied.
- The result follows the input 150 ms after typing stops; a paste or a changed option acts at once.
- An error shows under the input with its place, and the last good output fades with "From the earlier input".
  It is never shown as the current result, and Copy is off meanwhile.
- Buttons: "Copy" (the view's one primary button, Ctrl+Shift+C), "Clear", and "Swap" where the tool has two directions.
  Copy confirms on the button, without a toast.
- An empty input shows one sentence that says what to paste.

Ctrl+Shift+C is a key of the pane's own context, so the terminal's copy key does not change.

### 4.3 What is kept

Each pane keeps the text and the options of every tool, also when it switches tools, moves to another tab or window, or is hidden.
Closing the pane drops them without a question.
After a restart the pane is there again on the same tool with an empty input.

The layout leaf is `{"tools": "<tool id>", "id": "<ulid>"}`, with `""` for the list.
An unknown tool id opens the list.
An older Mkrew drops the leaf with a warning, as it does for every leaf it does not know.

## 5. Limits

| What | Limit | Beyond it |
| --- | --- | --- |
| Input of a tool | 5 MiB | the paste is refused, the text stays as it was |
| Output of a tool | 20 MiB | an error |
| Regex text, each side of Diff | 1 MiB | an error |
| Hashed file | none | read in blocks of 64 KiB |

Each refusal names the limit.
Work runs on the background executor, never on the UI thread.
One run per tool of a pane is out at a time; when the input changes meanwhile, one more run follows with the newest input, and an older result is dropped.
Syntax colors stop at the limits the Files view has; the text itself stays complete.

## 6. Privacy

Pasted text can hold tokens, keys and customer data.

- No tool uses the network or starts a program.
- Input, output, options and the HMAC key are never written to disk, a log, a toast or the layout.
- The types that hold them have no `Debug` output of their text.
- `ui.log` records panic messages, and a failed string slice quotes the text.
  The tool code therefore uses checked access (`get`), not direct slicing.
- Copy uses the operating system's clipboard, which can have its own history; Mkrew does not change that.

## 7. Code

| Part | Place |
| --- | --- |
| Tool logic: text in, result or error with position out; no clock, no window | new `mkrew_core::tools`, one file per tool |
| Pane state: page, search, tool list, options, run numbers (pure) | new `mkrew_ui::tools_view` |
| Drawing, focus, keys, background runs | new `shell/tools.rs` and `shell/tools_pane.rs` |
| Pane kind | `split.rs` (`Leaf::Tools`, `PaneKey::Tools`), and the matches the compiler names |
| Opening | `plus_row.rs`, `palette.rs`, `keymap.rs` |
| Diff | `mkrew_ui::tools_view` with `similar`, which only the UI crate has |
| QR code | `phone::qr_svg`, moved to a neutral module that both use |

There is no trait or plugin system for tools: an enum of thirteen values and a `match` are enough.
The current time and random bytes are arguments of the logic, so tests are exact.

The SQL editor's drawing (`render_sql_editor`) is tied to the Database pane.
The first task takes the shared part out and lets both panes use it, with no change to the Database pane.
A second copy of an editor view is not acceptable.

### 7.1 Crates

| Crate | Why | In the tree today |
| --- | --- | --- |
| `sha1`, `md-5`, `hmac` | Hash and HMAC | yes |
| `uuid`, `getrandom` | Generate | yes |
| `percent-encoding` | URL encode | yes |
| `fancy-regex` | Regex | yes |
| `csv` | Convert | no |
| `serde-saphyr` | Convert, YAML | no |

`serde_yaml` is deprecated, and its forks `serde_yaml_ng` and `serde_norway` had no release since 2024.
`serde-saphyr` is maintained and has no C-derived parser.
Before Convert is built, a short test must show that it keeps key order, refuses numbers it cannot keep, limits aliases, and quotes strings such as `no`, `on` and `1.0`.
If it fails one of these, the plan stops at that task and the choice comes back to the user.

`serde_json` and `toml` need `preserve_order` in `mkrew-core`.
For `toml` this can change the order in which existing code writes tables, so the settings and keymap tests must pass unchanged.

## 8. Tests

Logic, in `mkrew-core`:

- JSON: digits of `12345678901234567890.10` and duplicate keys survive Format and Minify; `{}`, `[]`, strings with brackets and escapes; error line and column after multi-byte text; nesting 100,000 deep does not overflow the stack.
- Convert: every pair of formats once; each error of section 2.2; YAML strings that look like other types; an alias bomb.
- Base64, URL: both alphabets, missing padding, bytes that are not UTF-8, a `%` at the end.
- JWT: expired, not yet valid, no `exp`, `Bearer `, five parts, broken parts.
- Hash and HMAC: published test vectors, the empty text, LF against CRLF, a file larger than one block.
- Generate: version bits, count limits, alphabet and length of a secret with fixed random bytes.
- Timestamp: each unit, negative times, the skipped and the repeated hour in a fixed zone, dates out of range.
- Regex: an empty match does not loop, a pattern that backtracks exponentially ends, groups that did not take part.
- Text: multi-byte letters in each case action, acronyms, empty input.

Pane state, in `mkrew-ui`:

- an older result never replaces a newer one, and an error keeps the old output marked as old;
- text and options survive a tool switch and a move;
- the leaf round-trips, an unknown tool opens the list, and other leaves still read as before;
- the palette entry reuses the pane of the shown tab, else splits, else opens a tab;
- `Debug` output of the state holds no input text.

By eye, with `scripts/smoke.ps1` on the hidden desktop, in dark and light: the list, JSON, Hash, Regex and Diff, each wide and under 640 px, with an error and empty.
The project has no `e2e/` folder and this is not a web UI, so no e2e case applies.

## 9. Order of work

One spec, two plans, and the feature is complete after both.

1. **Pane and daily tools:** the shared editor view, the pane, the list, opening, and the tools of part 1.
   It can be used and released alone.
2. **Second group:** the tools of part 2, and files and HMAC in Hash.

The list and the palette show only tools that are built.

## 10. Not included

- **HTTP client.**
  It is the largest missing piece, but it needs saved requests, environments and secrets, and a change to SPEC §1 about outbound requests.
  It gets its own spec.
- Tools on selected text in a terminal, a file or a database cell (right click).
  The logic of section 7 is ready for it.
- Guessing the tool from the clipboard.
- History and favorites.
- JWT signing or verification.
- The tools in `mk` and in `mk web`.
- Color picker, lorem ipsum, unit conversion.

## 11. Documents to change with the code

SPEC §5 (layout leaf), §10 (`+` row), §13 (commands and palette), §4 (crates) and the new §20T; the ADR; README; HUMAN_CHECKS and PROGRESS.
