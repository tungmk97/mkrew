# Tools Pane, Part 1 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Tools pane with JSON, Base64, URL, JWT, Hash (text), Generate and Timestamp, opened from the palette and the `+` row.

**Architecture:** The logic is pure and lives in `mkrew_core::tools`.
`mkrew_ui::tools_view` holds the state of one pane and decides when a run starts and which result counts.
`shell/tools.rs` and `shell/tools_pane.rs` connect both to GPUI; the SQL editor's drawing becomes `shell/plain_editor.rs`, which both panes use.

**Tech Stack:** Rust 2024, GPUI, `serde_json`, `base64`, `percent-encoding`, `sha1`, `sha2`, `md-5`, `uuid`, `ulid`, `getrandom`, `chrono`.

**Spec:** `docs/superpowers/specs/2026-12-30-dev-tools-design.md`

**Execution:** native, in worktree `.worktrees/tools-pane` on branch `feat/tools-pane` (the user asked to go straight on).

## Global Constraints

- No protocol change, no migration, no daemon work, no network, no process.
- Input, output and options never reach the disk, a log, a toast or the layout; types that hold them do not derive `Debug`; an error message never quotes the input.
- Tool code uses `get`, not direct slicing of user text.
- Input at most 5 MiB (`INPUT_LIMIT`), output at most 20 MiB (`OUTPUT_LIMIT`).
- A run starts 150 ms after typing stops, at once after a paste or an option change; one run per tool is out at a time.
- Colors, spacing, radii and sizes come from `theme.rs`; clickable elements use the shared widgets or `.pressable`.
- The list and the palette show only the seven tools of this part.
- Every new crate is already in `Cargo.lock`.
- Plain dash only, no em dash.

## Review Focus

1. Text with multi-byte letters before a JSON error: the line and column point at the character, not the byte (Task 1).
2. A pasted token or JSON with surrounding white space and line breaks still decodes (Task 1).
3. Typing while a slow run is out: the newest input wins, and the old output is never shown as current (Task 3).
4. A very deep or very long JSON text does not overflow the stack (Task 1).
5. Copy while the input is broken copies nothing old (Task 3).

---

### Task 1: Logic of the tools

**Files:**
- Create: `crates/mkrew-core/src/tools.rs`, `crates/mkrew-core/src/tools/{json,encode,jwt,hash,generate,time}.rs`
- Modify: `crates/mkrew-core/src/lib.rs`, `crates/mkrew-core/Cargo.toml`

**Interfaces (Produces):**

```rust
pub struct ToolError { pub message: String, pub at: Option<(usize, usize)> } // 1-based line, column in chars
pub struct Row { pub label: String, pub value: String, pub note: Option<String> }

// json
pub enum Indent { Two, Four, Tab }
pub fn format(text: &str, indent: Indent) -> Result<String, ToolError>;
pub fn minify(text: &str) -> Result<String, ToolError>;
pub fn escape(text: &str) -> String;
pub fn unescape(text: &str) -> Result<String, ToolError>;
// encode
pub enum Decoded { Text(String), Binary { len: usize, hex: String } }
pub fn base64_encode(text: &str, url_safe: bool, padding: bool) -> String;
pub fn base64_decode(text: &str) -> Result<Decoded, ToolError>;
pub fn url_encode(text: &str, form: bool) -> String;
pub fn url_decode(text: &str, form: bool) -> Result<String, ToolError>;
// jwt
pub struct Jwt { pub header: String, pub payload: Option<String>, pub times: Vec<(&'static str, i64)> }
pub fn decode(text: &str) -> Result<Jwt, ToolError>;
// hash
pub fn digests(bytes: &[u8]) -> Vec<Row>;
pub fn matching(rows: &[Row], expected: &str) -> Option<usize>;
// generate
pub enum Kind { UuidV4, UuidV7, Ulid, Secret }
pub enum SecretFormat { Hex, Base64Url, Alphanumeric }
pub struct Ask { pub kind: Kind, pub count: usize, pub length: usize, pub format: SecretFormat }
pub fn generate(ask: &Ask, now_ms: u64, fill: &mut dyn FnMut(&mut [u8])) -> Vec<String>;
// time
pub enum Unit { Seconds, Millis, Micros, Nanos }
pub struct Moment { pub unit: Option<Unit>, pub rows: Vec<Row> }
pub fn read<Tz: TimeZone>(text: &str, unit: Option<Unit>, now_ms: i64, tz: &Tz) -> Result<Vec<Moment>, ToolError> where Tz::Offset: Display;
pub fn distance(from_ms: i64, now_ms: i64) -> String; // "3 hours ago", "in 20 minutes", "now"
```

- [x] **Step 1: Write the tests** in each file. The cases that matter:

```rust
assert_eq!(minify("{ \"b\" : 12345678901234567890.10, \"b\":1 }").unwrap(), "{\"b\":12345678901234567890.10,\"b\":1}");
assert_eq!(format("{\"a\":[],\"b\":{},\"c\":[1,\"x{,\"]}", Indent::Two).unwrap(),
    "{\n  \"a\": [],\n  \"b\": {},\n  \"c\": [\n    1,\n    \"x{,\"\n  ]\n}");
assert_eq!(format("{\"é\": x}", Indent::Two).err().unwrap().at, Some((1, 7)));
let deep = "[".repeat(100_000) + &"]".repeat(100_000);
assert_eq!(minify(&deep).unwrap(), deep);
assert_eq!(digests(b"abc")[0].value, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
```

- [x] **Step 2: Implement.** JSON: `serde_json` reads the text as `IgnoredAny` (it skips values without recursion), then one pass over the bytes copies strings and scalars as they are and writes its own white space.
  A deep text indents quadratically, so `format` stops with an error once the output passes `OUTPUT_LIMIT`.
  Secrets of letters and digits drop random bytes of 248 or more, so each of the 62 characters is equally likely.
  Times without an offset go through `tz.from_local_datetime`: `None` is an error, `Ambiguous` gives two moments.
- [x] **Step 3: Run** `cargo test -p mkrew-core tools`. Expected: all pass.
- [x] **Step 4: Commit** `feat(core): add the logic of the small developer tools`.

### Task 2: One plain editor for two panes

**Files:**
- Create: `crates/mkrew-ui/src/shell/plain_editor.rs`
- Modify: `shell.rs`, `shell/db.rs`, `shell/db_execute.rs`

**Interfaces (Produces):**

```rust
pub(crate) struct EditorView { pub scroll: UniformListScrollHandle, pub drag: scrollbar::Drag, pub text_left: Rc<Cell<Pixels>>, pub code: Option<Code> }
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditorSlot { Sql(Ulid), ToolInput(Ulid), ToolOutput(Ulid) }
impl Shell {
    pub(crate) fn render_plain_editor(&self, slot: EditorSlot, on_key: ime::OnKey<Self>, theme: &Theme, window: &Window, cx: &mut Context<'_, Self>) -> gpui::AnyElement;
    /// `None`: not an editor key. `Some(true)`: the text changed.
    pub(crate) fn plain_editor_key(&mut self, slot: EditorSlot, event: &KeyDownEvent, cx: &mut Context<'_, Self>) -> Option<bool>;
}
```

- [x] **Step 1:** Move `render_sql_editor`, the key body, `sql_page_lines` and `click_sql_text` there, reading the editor through the slot.
  The Database pane keeps its save, highlight and focus rules in `db_execute.rs`.
- [x] **Step 2: Run** `cargo test -p mkrew-ui db` and clippy for the crate. Expected: pass, with no changed assertion.
- [x] **Step 3: Commit** `refactor(ui): share the SQL editor's view`.

### Task 3: State of a pane

**Files:**
- Create: `crates/mkrew-ui/src/tools_view.rs`
- Modify: `lib.rs`

**Interfaces (Produces):**

```rust
pub enum Tool { Json, Base64, Url, Jwt, Hash, Generate, Time }  // ALL, id, from_id, name, about, group, palette_title
pub struct Options { .. }  // the choices of every tool; Clone
pub enum Output { Text { editor: Editor, code: Option<Code>, note: Option<String> }, Rows { rows: Vec<Row>, note: Option<String> } }
pub struct Job { pub tool: Tool, pub serial: u64, pub text: String, pub options: Options }
pub fn run(job: &Job, now_ms: i64, tz: &impl TimeZone) -> Result<Output, ToolError>;
impl ToolsPane {
    pub fn open(&mut self, tool: Option<Tool>);
    pub fn changed(&mut self) -> u64;                 // the input or an option changed; the new serial
    pub fn start(&mut self) -> Option<Job>;           // None while a run is out
    pub fn finish(&mut self, tool: Tool, serial: u64, result: Result<Output, ToolError>) -> bool; // true: run again
    pub fn copy_text(&self) -> Option<String>;        // None while the output is not of the input
    pub fn rows(&self) -> Vec<Tool>;                  // the list after the search
}
```

- [x] **Step 1: Write the tests:** an older result never replaces a newer one; a broken input keeps the old output, marks it, and `copy_text` is `None`; text and options stay after switching tools; an empty input clears the output; ids round-trip and an unknown one is `None`; the search finds `jwt`, `uuid`, `minify`.
- [x] **Step 2: Implement.**
- [x] **Step 3: Run** `cargo test -p mkrew-ui tools_view`. Expected: pass.
- [x] **Step 4: Commit** `feat(ui): add the state of a Tools pane`.

### Task 4: The pane kind and its entries

**Files:**
- Modify: `split.rs`, `tabs.rs`, `plus_row.rs`, `palette.rs`, `keymap.rs`, `detached.rs`, their tests, and the matches the compiler names under `shell/`

**Interfaces (Produces):** `Leaf::Tools { tools: String, id: Ulid }`, `Leaf::tools(Option<Tool>)`, `PaneKey::Tools(Ulid)`, `PaneIcon::Tools`, `tools_label(&Tab) -> Option<Ulid>`, `tools_pane_of(&Tab) -> Option<Ulid>`, `NewKind::Tools`, `RowItem::Tools`, `Command::{ToolsOpen, ToolsCopy}`, `TOOLS_CONTEXT`, `palette::Action::OpenTool(Tool)`, `palette::tool_entries(&Context)`.

- [x] **Step 1: Write the tests:** the leaf round-trips with a tool and with `""`; a session, web, meeting and E2E leaf still read as before; the `+` row has Tools after Database; palette entries need a workspace and act in a detached window; `ToolsCopy` shares its keys with the terminal's Copy without a conflict.
- [x] **Step 2: Implement.** `tools_copy` is `ctrl-shift-c` (`cmd-shift-c` on macOS) in `TOOLS_CONTEXT`; `tools_open` has no default key.
- [x] **Step 3: Commit** together with Task 5, because the shell's matches need the pane.

### Task 5: Drawing, keys and runs

**Files:**
- Create: `shell/tools.rs`, `shell/tools_pane.rs`
- Modify: `main.rs`, `shell.rs`, `theme.rs`, `icons.rs` and the wiring points of the E2E pane (`connection`, `focus`, `places`, `tabs`, `pane_drop`, `pane_render`, `plus_row`, `chrome`, `navigation`, `sessions`, `detached_actions`, `detached_render`, `hosts`)

- [x] **Step 1:** `sync_tools` keeps one `ToolsUi` per leaf, as `sync_e2es` does, and never drops the state of tabs that are loading.
- [x] **Step 2:** `open_tools(tool, at)`: with `at`, a new pane there; else the Tools pane of the shown tab; else a split right of the focused pane; else a new tab.
- [x] **Step 3:** `run_tool(id, delayed)`: waits 150 ms when `delayed` and stops if the serial moved, then runs `tools_view::run` on the background executor and calls `finish`.
- [x] **Step 4:** Draw the list and the tool page; side by side from `TOOLS_NARROW_WIDTH` (640 px).
- [x] **Step 5: Run** `cargo clippy -p mkrew-core -p mkrew-ui --all-targets -- -D warnings` and `cargo test -p mkrew-core -p mkrew-ui`.
- [x] **Step 6: Commit** `feat(ui): add the Tools pane`.

### Task 6: See it, document it, review it

- [x] **Step 1:** `scripts/smoke.ps1` on the hidden desktop, dark and light: the list, JSON (good, broken, empty), Hash and a pane under 640 px.
- [x] **Step 2:** SPEC §5, §10, §13 and new §20T; an ADR; README; HUMAN_CHECKS; PROGRESS.
- [x] **Step 3:** One `final-reviewer` over the whole branch; fix what it finds.
- [x] **Step 4:** Full verify, then commit `docs: describe the Tools pane`.
