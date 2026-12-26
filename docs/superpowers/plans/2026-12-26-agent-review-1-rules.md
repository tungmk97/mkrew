# Agent Review, plan 1 of 3: rules and gate - Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn agent transcripts into the six kinds of findings, and prove on the real omp history that they are worth a UI.

**Architecture:** The line decoder of `mkrew-core::thread` is shared and stops cutting texts.
A new pure module `mkrew-core::agent_review` reads lines into facts (counts, times, turns) and facts into findings.
An example program runs it over the real history and prints counts only.

**Tech Stack:** Rust, `serde_json`, `regex` (both already dependencies of `mkrew-core`).

**Spec:** `docs/superpowers/specs/2026-12-26-agent-review-design.md`, sections 5, 6, 13 and 14.

## The three plans

| Plan | Delivers | Written |
|---|---|---|
| 1. Rules and gate | This plan: decoder, facts, rules, a run over the real history, a go or stop decision | Now |
| 2. Engine | Store, protocol, scan with cache and cancel, before and after, prompt, masking, assess, apply, privacy tests | After the gate in Task 5 |
| 3. UI | Pane, states, actions, docs, screenshots | After plan 2 fixes the protocol |

Plans 2 and 3 are not written yet on purpose.
Spec section 13 says to stop before the UI when most matches of a group are false alarms, and that can change the groups and the stored facts.

## How this plan was checked

All code below was compiled and run in a scratch worktree at `0648d597` before it was put here: clippy is clean with `-D warnings` and all `mkrew-core` tests pass.
A trial run gave these numbers, so Task 5 can tell a mistake from a normal change:

| Period | Files | Size | Time | Sessions |
|---|---|---|---|---|
| 14 days, first run | 455 | 524 MB | 15.5 s | 75 |
| 14 days, files in the disk cache | 455 | 524 MB | 2.8 s | 75 |
| 60 days, most files not in the cache | 3247 | 2732 MB | 474 s | 671 |

Plan 2 must plan for the last row: the comparison reads 30 days before the applied date, so a first scan can take minutes.

## How the spec is read here

- **Messages** (group 3) are the user's prompts plus the model's answers. An answer is one model response, tool steps included, so the three agents count alike.
- **Days with activity** (group 3) are days on which the user wrote a prompt. An agent that works past midnight does not add a day.
- **A background command** in omp counts when its job ends, not when it starts.
- **Edits outside the project folder** are not project code.
- **Deferred to plan 2**, because they need the daemon: Mkrew's own one-shot calls (spec section 5), folders of worktrees outside the project, grouping of Claude Code subagent files, sessions with "Not configured" and "Not measured" on screen.

## Global Constraints

- No new dependency. `mkrew-core` keeps no async runtime, no SQLite and no GPUI.
- `ThreadReader` behaves as before: its existing tests pass unchanged, except for the argument type of `clip`.
- Facts and findings hold no transcript text: only counts, times, turn numbers, session ids, subagent names, folders and file names.
- Thresholds are constants with the values of spec section 6.
- No test reads a real transcript, runs an agent or uses the network.
- No `unwrap` or `expect` outside tests. `cargo clippy --workspace --all-targets -- -D warnings` is clean.
- Real history: print counts only. Read transcript text only for the Mkrew project.
- Never pipe a cargo command into `tail` or `head`. This plan exists because that hides failures.
- Commit with email `tungnv975@gmail.com`, only the files of the task, no push, no co-author line.
- No em dash in docs; one sentence per line.

## Review Focus

- A transcript that is still being written ends in half a line: everything before it must count. [Task 3: `broken_lines_are_skipped`]
- A verify command that takes minutes goes to the background in omp: its start must not count as success. [Task 3: `a_background_verify_counts_when_its_job_ends`]
- The main agent verifies while a subagent edits and commits: the order in time decides, not the file. [Task 4: `a_commit_needs_a_verify_after_the_last_edit`]
- One file is read as a relative path, an absolute Windows path and with a line selector: it is one file. [Task 3: `reads_of_one_document_add_up_whatever_the_selector`]
- `C:/repo-2` is not inside `C:/repo`, and a letter that is several bytes long must not cause a panic. [Task 3: `a_folder_is_not_inside_one_with_a_longer_name`]

## File Structure

| File | Job |
|---|---|
| `crates/mkrew-core/src/thread.rs` | Modified: `decode` and `facts` are shared, cutting moves to `Line::clipped` |
| `crates/mkrew-core/src/agent_review.rs` | Module root and `RULES_VERSION` |
| `crates/mkrew-core/src/agent_review/shell.rs` | What a command line does |
| `crates/mkrew-core/src/agent_review/phrases.rs` | Prompts that ask for a review or a clearer answer |
| `crates/mkrew-core/src/agent_review/facts.rs` | One transcript file to `FileFacts` |
| `crates/mkrew-core/src/agent_review/rules.rs` | Many sessions to `Finding`s |
| `crates/mkrew-core/tests/fixtures/agent_review/*.jsonl` | One story told by omp, Claude Code and Codex |
| `crates/mkrew-core/examples/agent_review.rs` | The run over the real history |

---

### Task 1: Share the line decoder and stop it from cutting

**Files:**
- Modify: `crates/mkrew-core/src/thread.rs`

**Interfaces:**
- Consumes: nothing.
- Produces, all `pub(crate)`: `enum Format { Claude, Codex, Omp }` with `Format::of(&UsageFormat) -> Option<Format>`; `enum Line`; `decode(format: Format, value: &Value, sidechain: bool) -> Vec<Line>`; `facts(format: Format, value: &Value, codex_total: &mut Option<u64>) -> Facts` with field `output: Option<(Option<String>, u64)>`; `result_text(&Value) -> String`; `stamp_ms(&str) -> Option<i64>` (exists already).

- [ ] **Step 1: Write the failing tests**

Apply these hunks to the test module (`clip` takes a `String` from now on):

```diff
diff --git a/crates/mkrew-core/src/thread.rs b/crates/mkrew-core/src/thread.rs
index 98e0da91..27b852ef 100644
--- a/crates/mkrew-core/src/thread.rs
+++ b/crates/mkrew-core/src/thread.rs
@@ -1601,6 +1643,35 @@ mod tests {
         );
     }
 
+    /// Agent Review looks for failure text at the end of an output, so the decoder must not cut.
+    #[test]
+    fn the_decoder_keeps_a_whole_result_and_the_reader_cuts_it() {
+        let long = "x".repeat(RESULT_MAX + 10);
+        let line = serde_json::json!({"type": "message", "message": {"role": "toolResult",
+            "toolCallId": "a", "content": [{"type": "text", "text": long.clone()}]}});
+        let lines = decode(Format::Omp, &line, false);
+        let [Line::Result { result, .. }] = lines.as_slice() else {
+            panic!("one result expected");
+        };
+        assert_eq!(result.text, long);
+
+        let mut bytes = prompts(1);
+        let call = serde_json::json!({"type": "message", "message": {"role": "assistant",
+            "content": [{"type": "toolCall", "id": "a", "name": "bash", "arguments": {}}]}});
+        bytes.extend_from_slice(format!("{call}\n{line}\n").as_bytes());
+        let reader = read(UsageFormat::OmpJsonl, &bytes);
+        let kept = calls(&reader.turns()[0])[0].result.clone().unwrap().text;
+        assert_eq!(kept.len(), RESULT_MAX + CUT.len());
+    }
+
+    #[test]
+    fn a_sidechain_line_is_decoded_only_on_request() {
+        let line = serde_json::json!({"type": "user", "isSidechain": true,
+            "message": {"content": "Do the task"}});
+        assert!(decode(Format::Claude, &line, false).is_empty());
+        assert_eq!(decode(Format::Claude, &line, true).len(), 1);
+    }
+
     #[test]
     fn claude_results_fill_their_calls_and_thinking_is_kept() {
         let reader = read(UsageFormat::ClaudeJsonl, CLAUDE_CHAT);
@@ -1754,9 +1825,9 @@ mod tests {
 
     #[test]
     fn clip_keeps_short_text_and_marks_a_cut() {
-        assert_eq!(clip("short", 5), "short");
-        assert_eq!(clip("é", 1), CUT, "the first char does not fit");
-        assert_eq!(clip("ééé", 3), format!("é{CUT}"));
+        assert_eq!(clip("short".into(), 5), "short");
+        assert_eq!(clip("é".into(), 1), CUT, "the first char does not fit");
+        assert_eq!(clip("ééé".into(), 3), format!("é{CUT}"));
     }
 
     #[test]
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p mkrew-core --lib thread::`
Expected: it does not compile: `cannot find function decode`, and mismatched types at `clip`.

- [ ] **Step 3: Change the code**

```diff
diff --git a/crates/mkrew-core/src/thread.rs b/crates/mkrew-core/src/thread.rs
index 98e0da91..27b852ef 100644
--- a/crates/mkrew-core/src/thread.rs
+++ b/crates/mkrew-core/src/thread.rs
@@ -131,14 +131,26 @@ pub struct Subagent {
 }
 
 #[derive(Debug, Clone, Copy, PartialEq, Eq)]
-enum Format {
+pub(crate) enum Format {
     Claude,
     Codex,
     Omp,
 }
 
-/// One thing a transcript line adds.
-enum Line {
+impl Format {
+    /// `None` for a format this build does not know.
+    pub(crate) fn of(format: &UsageFormat) -> Option<Self> {
+        match format {
+            UsageFormat::ClaudeJsonl => Some(Self::Claude),
+            UsageFormat::CodexJsonl => Some(Self::Codex),
+            UsageFormat::OmpJsonl => Some(Self::Omp),
+            UsageFormat::Unknown(_) => None,
+        }
+    }
+}
+
+/// One thing a transcript line adds. Its texts are whole; [`Line::clipped`] cuts them.
+pub(crate) enum Line {
     Prompt(String),
     Text(String),
     Thinking(String),
@@ -170,6 +182,52 @@ enum Line {
     },
 }
 
+impl Line {
+    /// The line as the thread keeps it: thinking, arguments and results cut.
+    fn clipped(self) -> Self {
+        match self {
+            Line::Thinking(text) => Line::Thinking(clip(text, THINKING_MAX)),
+            Line::Tool(call) => Line::Tool(ToolCall {
+                input: clip(call.input, INPUT_MAX),
+                ..call
+            }),
+            Line::Result {
+                id,
+                result,
+                structured,
+            } => Line::Result {
+                id,
+                result: ToolResult {
+                    text: clip(result.text, RESULT_MAX),
+                    ..result
+                },
+                structured,
+            },
+            line => line,
+        }
+    }
+}
+
+/// What the line `value` adds. A Claude sidechain line (a subagent's) adds nothing unless
+/// `sidechain`.
+pub(crate) fn decode(format: Format, value: &Value, sidechain: bool) -> Vec<Line> {
+    match format {
+        Format::Claude if !sidechain && value["isSidechain"] == true => Vec::new(),
+        Format::Claude => claude_line(value),
+        Format::Codex => codex_line(value),
+        Format::Omp => omp_line(value),
+    }
+}
+
+/// The tokens of the line `value`; `codex_total` carries the last Codex total between lines.
+pub(crate) fn facts(format: Format, value: &Value, codex_total: &mut Option<u64>) -> Facts {
+    match format {
+        Format::Claude => claude_facts(value),
+        Format::Codex => codex_facts(value, codex_total),
+        Format::Omp => omp_facts(value),
+    }
+}
+
 /// A step of the checklist Claude's task tools build.
 #[derive(Debug, Clone)]
 struct Task {
@@ -180,7 +238,7 @@ struct Task {
 
 /// The parts of a Claude entry's `toolUseResult` the reader uses.
 #[derive(Debug, Default)]
-struct Structured {
+pub(crate) struct Structured {
     /// `task.id` of a `TaskCreate` result.
     task_id: Option<String>,
     /// `tasks` of a `TaskList` result.
@@ -203,11 +261,11 @@ struct Clock {
 
 /// What a line says about the turn's time and tokens (not about its items).
 #[derive(Debug, Default)]
-struct Facts {
+pub(crate) struct Facts {
     /// An assistant line: the model was writing since the line before.
     assistant: bool,
     /// Output tokens, with the id that de-duplicates them (a Claude `message.id`).
-    output: Option<(Option<String>, u64)>,
+    pub(crate) output: Option<(Option<String>, u64)>,
 }
 
 /// What a transcript says about the session, the newest value seen of each (ADR 0105). A
@@ -260,15 +318,11 @@ impl ThreadReader {
     /// A reader for `format` keeping the newest `max_turns` turns (at least one); an unknown
     /// format is an error (like usage).
     pub fn new(format: &UsageFormat, max_turns: usize) -> Result<Self, String> {
-        let format = match format {
-            UsageFormat::ClaudeJsonl => Format::Claude,
-            UsageFormat::CodexJsonl => Format::Codex,
-            UsageFormat::OmpJsonl => Format::Omp,
-            UsageFormat::Unknown(name) => {
-                return Err(format!(
-                    "unknown transcript format `{name}`: no thread shown"
-                ));
-            }
+        let Some(format) = Format::of(format) else {
+            return Err(format!(
+                "unknown transcript format `{}`: no thread shown",
+                format.name()
+            ));
         };
         Ok(Self {
             format,
@@ -348,23 +402,15 @@ impl ThreadReader {
             let ts = (value["isSidechain"] != true)
                 .then(|| value["timestamp"].as_str().and_then(stamp_ms))
                 .flatten();
-            let facts = match self.format {
-                Format::Claude => claude_facts(&value),
-                Format::Codex => codex_facts(&value, &mut self.codex_total),
-                Format::Omp => omp_facts(&value),
-            };
+            let facts = facts(self.format, &value, &mut self.codex_total);
             update_meta(&mut self.meta, self.format, &value);
-            let lines = match self.format {
-                Format::Claude => claude_line(&value),
-                Format::Codex => codex_line(&value),
-                Format::Omp => omp_line(&value),
-            };
+            let lines = decode(self.format, &value, false);
             self.clock = Clock {
                 now: ts,
                 prev: self.last,
             };
             for line in lines {
-                changed |= self.push(line);
+                changed |= self.push(line.clipped());
             }
             changed |= self.account(ts, facts);
             if ts.is_some() {
@@ -761,15 +807,17 @@ fn structured_of(value: &Value) -> Option<Structured> {
 }
 
 /// `text` cut to at most `max` bytes on a char boundary, with [`CUT`] after a cut.
-fn clip(text: &str, max: usize) -> String {
+fn clip(mut text: String, max: usize) -> String {
     if text.len() <= max {
-        return text.to_owned();
+        return text;
     }
     let end = (0..=max)
         .rev()
         .find(|&at| text.is_char_boundary(at))
         .unwrap_or(0);
-    format!("{}{CUT}", &text[..end])
+    text.truncate(end);
+    text.push_str(CUT);
+    text
 }
 
 /// The `text` of every block of type `kind` in `content` (or `content` itself when it is a
@@ -846,15 +894,12 @@ fn tool(id: &Value, name: &Value, target: String, input: &Value) -> Line {
     })
 }
 
-/// The arguments as shown: pretty JSON, or the raw text of a patch; cut.
+/// The arguments as shown: pretty JSON, or the raw text of a patch.
 fn input_text(input: &Value) -> String {
     match input {
         Value::Null => String::new(),
-        Value::String(text) => clip(text, INPUT_MAX),
-        other => clip(
-            &serde_json::to_string_pretty(other).unwrap_or_default(),
-            INPUT_MAX,
-        ),
+        Value::String(text) => text.clone(),
+        other => serde_json::to_string_pretty(other).unwrap_or_default(),
     }
 }
 
@@ -866,14 +911,14 @@ fn thinking(block: &Value, keep_redacted: bool) -> Option<Line> {
         let redacted = keep_redacted && block["signature"].as_str().is_some_and(|s| !s.is_empty());
         return redacted.then(|| Line::Thinking(String::new()));
     }
-    Some(Line::Thinking(clip(text, THINKING_MAX)))
+    Some(Line::Thinking(text.to_owned()))
 }
 
 fn result(id: &Value, text: &str, is_error: bool) -> Line {
     Line::Result {
         id: id.as_str().unwrap_or_default().to_owned(),
         result: ToolResult {
-            text: clip(text.trim_end(), RESULT_MAX),
+            text: text.trim_end().to_owned(),
             is_error,
         },
         structured: None,
@@ -881,7 +926,7 @@ fn result(id: &Value, text: &str, is_error: bool) -> Line {
 }
 
 /// A result's `content`: a string, or the `text` of its blocks joined by newlines.
-fn result_text(content: &Value) -> String {
+pub(crate) fn result_text(content: &Value) -> String {
     match content {
         Value::String(text) => text.clone(),
         Value::Array(blocks) => blocks
@@ -1032,9 +1077,6 @@ fn notification(text: &str) -> Vec<Line> {
 }
 
 fn claude_line(value: &Value) -> Vec<Line> {
-    if value["isSidechain"] == true {
-        return Vec::new();
-    }
     let content = &value["message"]["content"];
     match value["type"].as_str() {
         Some("user") => {
```

- [ ] **Step 4: Run the tests**

Run: `cargo fmt --all && cargo clippy -p mkrew-core --all-targets -- -D warnings`
Expected: no output from clippy except `Finished`.

Run: `cargo test -p mkrew-core --lib thread::`
Expected: PASS, with every older thread test unchanged.

- [ ] **Step 5: Commit**

```bash
git add crates/mkrew-core/src/thread.rs
git commit -m "refactor(core): share the transcript line decoder"
```

---

### Task 2: Read commands and prompts

**Files:**
- Create: `crates/mkrew-core/src/agent_review.rs`, `crates/mkrew-core/src/agent_review/shell.rs`, `crates/mkrew-core/src/agent_review/phrases.rs`
- Modify: `crates/mkrew-core/src/lib.rs` (add `pub mod agent_review;` before `pub mod conflict;`)

**Interfaces:**
- Consumes: nothing.
- Produces: `shell::read(command: &str, verify: &[String]) -> shell::Command` with the `bool` fields `check`, `hidden`, `verify`, `commit`; `shell::looks_failed(&str) -> bool`; `phrases::asks_review(&str) -> bool`; `phrases::asks_clearer(&str) -> bool`; `RULES_VERSION: u32`.

- [ ] **Step 1: Create the module root**

`crates/mkrew-core/src/agent_review.rs`:

```rust
//! Agent Review: what recent agent sessions say about how the agents are used (spec
//! docs/superpowers/specs/2026-12-26-agent-review-design.md).
//!
//! Pure: the caller finds the transcripts, reads their lines and knows the clock. Nothing here
//! keeps transcript text: facts hold counts, times, turn numbers and file names.

pub mod phrases;
pub mod shell;

/// Part of the cache key of stored facts: raise it when a rule that fills them changes.
pub const RULES_VERSION: u32 = 1;
```

- [ ] **Step 2: Write the failing tests**

`crates/mkrew-core/src/agent_review/shell.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn verify() -> Vec<String> {
        vec!["sh scripts/verify.sh".into()]
    }

    fn hidden(command: &str) -> bool {
        read(command, &verify()).hidden
    }

    #[test]
    fn a_check_piped_to_tail_or_head_is_hidden() {
        for command in [
            "cargo test -p x 2>&1 | tail -20",
            "cd a && RUST_LOG=x cargo +nightly clippy --all | grep warn | head",
            "npm run build |& tail",
            "pnpm test:unit | tail -5",
            "npx tsc --noEmit | head -40",
            "python -m pytest -q | tail",
            "timeout 600 dotnet test | tail -3",
            "cargo test \\\n  -p x | tail",
            "sh scripts/verify.sh | tail -5",
            "\"$PWD/tools/cargo.exe\" build | tail",
        ] {
            assert!(hidden(command), "{command}");
        }
    }

    #[test]
    fn other_commands_are_not_hidden() {
        for command in [
            "cargo test -p x",
            "cargo test > log.txt 2>&1; tail log.txt",
            "set -o pipefail; cargo test | tail",
            "cargo test | tail; echo ${PIPESTATUS[0]}",
            "cargo test || tail log.txt",
            "git log | head",
            "echo 'cargo test | tail'",
            "cargo --version | head -1",
            "cat <<'EOF' > notes.md\ncargo test | tail\nEOF",
            "cargo test | grep FAILED",
        ] {
            assert!(!hidden(command), "{command}");
        }
    }

    #[test]
    fn verify_counts_only_when_its_result_can_be_seen() {
        for command in [
            "sh scripts/verify.sh",
            "bash ./scripts/verify.sh --fast",
            "pwsh -File C:\\repo\\scripts\\verify.sh",
            "cd x; sh \"$PWD/scripts/verify.sh\" && git add .",
        ] {
            assert!(read(command, &verify()).verify, "{command}");
        }
        for command in [
            "sh scripts/verify.sh | tail",
            "cat scripts/verify.sh",
            "sh scripts/not-verify.sh",
            "cargo test",
        ] {
            assert!(!read(command, &verify()).verify, "{command}");
        }
        assert!(!read("sh scripts/verify.sh", &[]).verify);
    }

    #[test]
    fn commits_are_found_behind_git_options() {
        for command in [
            "git commit -m x",
            "git -C ../a -c user.email=x commit -F msg",
            "git add . && git commit -qm 'a; b'",
        ] {
            assert!(read(command, &[]).commit, "{command}");
        }
        for command in ["git log --grep commit", "echo git commit", "git status"] {
            assert!(!read(command, &[]).commit, "{command}");
        }
    }

    #[test]
    fn failure_text_is_told_from_success() {
        for text in [
            "test result: FAILED. 1 passed",
            "== 12 failed, 3 passed ==",
            "error[E0433]: x",
            "src/a.ts(1,2): error TS2322: x",
        ] {
            assert!(looks_failed(text), "{text}");
        }
        for text in [
            "test result: ok. 5 passed; 0 failed",
            "5 flows, 0 with issues",
        ] {
            assert!(!looks_failed(text), "{text}");
        }
    }
}
```

`crates/mkrew-core/src/agent_review/phrases.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn review_requests() {
        for prompt in [
            "review lại giúp tôi",
            "Re-review please",
            "kiểm tra lại xem",
        ] {
            assert!(asks_review(prompt), "{prompt}");
        }
        for prompt in [
            "preview the page",
            "/skill:requesting-code-review",
            "fix it",
        ] {
            assert!(!asks_review(prompt), "{prompt}");
        }
        assert!(!asks_review(&format!("review {}", "a".repeat(400))));
    }

    #[test]
    fn requests_for_a_clearer_answer() {
        for prompt in [
            "tôi chưa hiểu",
            "Viết ngắn gọn lại",
            "explain it simply",
            "I don't understand",
        ] {
            assert!(asks_clearer(prompt), "{prompt}");
        }
        for prompt in ["ok", "I understand", "explain the plan"] {
            assert!(!asks_clearer(prompt), "{prompt}");
        }
    }
}
```

- [ ] **Step 3: Run them and see them fail**

Run: `cargo test -p mkrew-core --lib agent_review`
Expected: it does not compile: `cannot find function read`, `asks_review` and others.

- [ ] **Step 4: Write the code above the tests**

`shell.rs`:

```rust
//! What a shell command does, as far as Agent Review needs it: does it check the code, can a
//! pipe hide that the check failed, does it commit.
//!
//! ponytail: a small splitter, not a shell parser. `$(…)` and `eval "…"` are not looked into;
//! use a real parser if the gate shows that they matter.

use std::sync::LazyLock;

use regex::Regex;

/// What one command line does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Command {
    /// It runs a build, test or lint command, or the project's verify command.
    pub check: bool,
    /// Such a command is piped to `tail` or `head`, so its exit code is lost.
    pub hidden: bool,
    /// It runs the project's verify command, and no pipe to `tail` or `head` hides the result.
    pub verify: bool,
    /// It runs `git commit`.
    pub commit: bool,
}

/// Reads `command`; `verify` holds the project's verify commands.
pub fn read(command: &str, verify: &[String]) -> Command {
    let verify: Vec<Vec<&str>> = verify
        .iter()
        .map(|v| program(v))
        .filter(|words| !words.is_empty())
        .collect();
    let guarded = command.contains("pipefail") || command.contains("PIPESTATUS");
    let mut out = Command::default();
    for stages in pipelines(command) {
        let stages: Vec<Vec<&str>> = stages.iter().map(|stage| program(stage)).collect();
        for (at, words) in stages.iter().enumerate() {
            let is_verify = verify.iter().any(|v| starts_with(words, v));
            let cut = !guarded
                && stages[at + 1..]
                    .iter()
                    .any(|next| matches!(name(next), "tail" | "head"));
            out.commit |= is_commit(words);
            if is_verify || is_check(words) {
                out.check = true;
                out.hidden |= cut;
                out.verify |= is_verify && !cut;
            }
        }
    }
    out
}

/// Text a failed check leaves in its output.
pub fn looks_failed(output: &str) -> bool {
    static FAILED: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r"test result: FAILED|error: could not compile|error\[E\d+\]|\b[1-9]\d* failed\b|npm ERR!|error TS\d+|Build FAILED|^FAIL\b|--- FAIL:",
        )
        .ok()
    });
    FAILED.as_ref().is_some_and(|re| re.is_match(output))
}

/// The pipelines of `command`, each as its stages. Quotes and here-documents are respected.
fn pipelines(command: &str) -> Vec<Vec<String>> {
    let text = without_heredocs(command);
    let mut all = Vec::new();
    let mut stages = Vec::new();
    let mut stage = String::new();
    let mut quote: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(open) = quote {
            stage.push(c);
            if c == '\\' && open == '"' {
                stage.extend(chars.next());
            } else if c == open {
                quote = None;
            }
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                stage.push(c);
            }
            // A line that goes on; elsewhere a Windows path separator or an escape.
            '\\' => match chars.next() {
                Some('\n') => stage.push(' '),
                Some(next) => stage.extend([c, next]),
                None => stage.push(c),
            },
            '|' if chars.peek() != Some(&'|') => {
                chars.next_if_eq(&'&');
                stages.push(std::mem::take(&mut stage));
            }
            // `2>&1`, `>&2` and `&>file` are redirections, not the end of a command.
            '&' if stage.ends_with('>') || chars.peek() == Some(&'>') => stage.push(c),
            '|' | '&' | ';' | '\n' => {
                chars.next_if_eq(&c);
                stages.push(std::mem::take(&mut stage));
                all.push(std::mem::take(&mut stages));
            }
            _ => stage.push(c),
        }
    }
    stages.push(stage);
    all.push(stages);
    all
}

/// `command` without the bodies of its here-documents: they are data.
fn without_heredocs(command: &str) -> String {
    static OPEN: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r#"(?:^|[^<])<<-?\s*['"\\]?(\w+)"#).ok());
    let mut out = String::with_capacity(command.len());
    let mut end: Option<String> = None;
    for line in command.lines() {
        if let Some(word) = &end {
            if line.trim() == word {
                end = None;
            }
            continue;
        }
        end = OPEN
            .as_ref()
            .and_then(|re| re.captures(line))
            .map(|found| found[1].to_owned());
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// The words of a stage from its program on: assignments, wrappers and interpreters before a
/// script are dropped.
fn program(stage: &str) -> Vec<&str> {
    let mut words: Vec<&str> = stage
        .split_whitespace()
        .map(|word| word.trim_matches(['(', ')', '{', '}', '"', '\'']))
        .filter(|word| !word.is_empty())
        .collect();
    loop {
        let Some(first) = words.first().copied() else {
            return words;
        };
        let assignment = first.split_once('=').is_some_and(|(name, _)| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
        let drop = match base(first) {
            _ if assignment => 1,
            "time" | "sudo" | "env" | "command" | "exec" | "npx" | "bunx" | "then" | "do"
            | "if" | "!" => 1,
            "timeout" => 2,
            "uv" | "poetry" if words.get(1) == Some(&"run") => 2,
            "python" | "python3" | "py" if words.get(1) == Some(&"-m") => 2,
            // `sh -c "…"` runs text, not a script; its words are read as they stand.
            "sh" | "bash" | "zsh" | "pwsh" | "powershell" => {
                1 + words[1..].iter().take_while(|w| w.starts_with('-')).count()
            }
            _ => return words,
        };
        words.drain(..drop.min(words.len()));
    }
}

/// The program name of a path: no folder and no `.exe`.
fn base(word: &str) -> &str {
    let file = word.rsplit(['/', '\\']).next().unwrap_or(word);
    file.strip_suffix(".exe").unwrap_or(file)
}

fn name<'a>(words: &[&'a str]) -> &'a str {
    words.first().map_or("", |word| base(word))
}

/// `words` start with the verify command `verify`; its first word may be the end of a path.
fn starts_with(words: &[&str], verify: &[&str]) -> bool {
    let (Some(first), Some(want)) = (words.first(), verify.first()) else {
        return false;
    };
    let first = first.replace('\\', "/");
    let want = want.replace('\\', "/");
    let want = want.trim_start_matches("./");
    let same = first
        .strip_suffix(want)
        .is_some_and(|before| before.is_empty() || before.ends_with('/'));
    same && words.len() >= verify.len() && words[1..verify.len()] == verify[1..]
}

fn is_check(words: &[&str]) -> bool {
    let mut args = words
        .iter()
        .skip(1)
        .copied()
        .filter(|word| !word.starts_with(['-', '+']));
    match name(words) {
        "cargo" => matches!(
            args.next(),
            Some("test" | "t" | "check" | "c" | "clippy" | "build" | "b" | "nextest")
        ),
        "npm" | "pnpm" | "yarn" | "bun" => {
            let script = match args.next() {
                Some("run" | "run-script" | "exec") => args.next(),
                first => first,
            };
            script.is_some_and(|script| {
                let task = script.split([':', '-']).next().unwrap_or(script);
                matches!(
                    task,
                    "test" | "build" | "lint" | "check" | "typecheck" | "type" | "tsc"
                )
            })
        }
        "pytest" | "tsc" => true,
        "dotnet" => matches!(args.next(), Some("test" | "build")),
        "go" => matches!(args.next(), Some("test" | "build" | "vet")),
        _ => false,
    }
}

fn is_commit(words: &[&str]) -> bool {
    if name(words) != "git" {
        return false;
    }
    let mut rest = words[1..].iter();
    while let Some(word) = rest.next() {
        match *word {
            // Options with a value before the subcommand.
            "-C" | "-c" => {
                rest.next();
            }
            option if option.starts_with('-') => {}
            subcommand => return subcommand == "commit",
        }
    }
    false
}
```

`phrases.rs`:

```rust
//! Prompts that ask for another review or for a clearer answer, in Vietnamese and English.

use std::sync::LazyLock;

use regex::Regex;

/// A longer prompt is a brief that mentions a review, not a request for one.
const ASK_MAX: usize = 400;

/// The prompt asks for a review.
pub fn asks_review(prompt: &str) -> bool {
    static RE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(?:re-?review|review|double[- ]check|(?:kiểm tra|check|rà|rà soát|soát) lại)\b",
        )
        .ok()
    });
    short(prompt) && RE.as_ref().is_some_and(|re| re.is_match(prompt))
}

/// The prompt asks to explain again, or more simply or briefly.
pub fn asks_clearer(prompt: &str) -> bool {
    static RE: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(?:(?:chưa|không|ko|k) hiểu|giải thích|dễ hiểu|ngắn gọn|(?:đơn giản|gọn|rõ) hơn|explain (?:it )?(?:again|simply|more simply)|(?:don't|do not|didn't) understand|(?:simple|plain) (?:terms|words|english)|eli5)\b",
        )
        .ok()
    });
    short(prompt) && RE.as_ref().is_some_and(|re| re.is_match(prompt))
}

/// Short, and not a slash command.
fn short(prompt: &str) -> bool {
    !prompt.starts_with('/') && prompt.chars().count() < ASK_MAX
}
```

- [ ] **Step 5: Run the tests**

Run: `cargo fmt --all && cargo clippy -p mkrew-core --all-targets -- -D warnings`
Expected: clean.

Run: `cargo test -p mkrew-core --lib agent_review`
Expected: PASS, 7 tests.

- [ ] **Step 6: Commit**

```bash
git add crates/mkrew-core/src/lib.rs crates/mkrew-core/src/agent_review.rs crates/mkrew-core/src/agent_review
git commit -m "feat(core): read commands and prompts for Agent Review"
```

---

### Task 3: Facts of one transcript

**Files:**
- Create: `crates/mkrew-core/src/agent_review/facts.rs`, `crates/mkrew-core/tests/fixtures/agent_review/omp.jsonl`, `claude.jsonl`, `codex.jsonl`
- Modify: `crates/mkrew-core/src/agent_review.rs` (add `pub mod facts;` before `pub mod phrases;`)

**Interfaces:**
- Consumes: Task 1's `decode`, `facts`, `result_text`, `stamp_ms`, `Format`, `Line`; Task 2's `shell` and `phrases`.
- Produces: `FactsReader::new(format: &UsageFormat, subagent: bool, projects: &[(String, Vec<String>)]) -> Option<FactsReader>`, `line(&mut self, &[u8])`, `finish(self) -> FileFacts`; the types `FileFacts`, `Hit { turn: u32, at: Option<i64> }`, `Hidden { hit, suspect }`, `Reads { count, chars }`, `Work { kind, hit }`, `WorkKind { Edit, Verified, Commit }`; `slashes(&str) -> String`; `inside(path, folder) -> Option<&str>`.

- [ ] **Step 1: Add the fixtures**

The word `MARKER` stands for transcript text that must never reach the facts.

`crates/mkrew-core/tests/fixtures/agent_review/omp.jsonl`:

```json
{"type": "session", "cwd": "C:\\repo", "timestamp": "2026-01-01T00:00:00.000Z"}
{"type": "message", "timestamp": "2026-01-01T00:00:01.000Z", "message": {"role": "user", "attribution": "user", "content": [{"type": "text", "text": "review the MARKER parser"}]}}
{"type": "message", "timestamp": "2026-01-01T00:00:02.000Z", "message": {"role": "assistant", "usage": {"output": 5}, "content": [{"type": "toolCall", "id": "t0", "name": "read", "arguments": {"path": "docs/PROGRESS.md"}}]}}
{"type": "message", "timestamp": "2026-01-01T00:00:03.000Z", "message": {"role": "toolResult", "toolCallId": "t0", "isError": false, "content": [{"type": "text", "text": "hello"}]}}
{"type": "message", "timestamp": "2026-01-01T00:00:04.000Z", "message": {"role": "assistant", "usage": {"output": 5}, "content": [{"type": "toolCall", "id": "t1", "name": "bash", "arguments": {"command": "cargo test 2>&1 | tail -20"}}]}}
{"type": "message", "timestamp": "2026-01-01T00:00:05.000Z", "message": {"role": "toolResult", "toolCallId": "t1", "isError": false, "content": [{"type": "text", "text": "MARKER\ntest result: FAILED"}]}}
{"type": "message", "timestamp": "2026-01-01T00:00:06.000Z", "message": {"role": "assistant", "usage": {"output": 5}, "content": [{"type": "toolCall", "id": "t2", "name": "edit", "arguments": {"input": "@@:open src/a.rs\nMARKER"}}]}}
{"type": "message", "timestamp": "2026-01-01T00:00:07.000Z", "message": {"role": "toolResult", "toolCallId": "t2", "isError": false, "content": [{"type": "text", "text": "ok"}]}}
{"type": "message", "timestamp": "2026-01-01T00:00:08.000Z", "message": {"role": "assistant", "usage": {"output": 5}, "content": [{"type": "toolCall", "id": "t3", "name": "bash", "arguments": {"command": "sh scripts/verify.sh"}}]}}
{"type": "message", "timestamp": "2026-01-01T00:00:09.000Z", "message": {"role": "toolResult", "toolCallId": "t3", "isError": false, "content": [{"type": "text", "text": "all green"}]}}
{"type": "message", "timestamp": "2026-01-01T00:00:10.000Z", "message": {"role": "assistant", "usage": {"output": 5}, "content": [{"type": "toolCall", "id": "t4", "name": "bash", "arguments": {"command": "git commit -m MARKER"}}]}}
{"type": "message", "timestamp": "2026-01-01T00:00:11.000Z", "message": {"role": "toolResult", "toolCallId": "t4", "isError": false, "content": [{"type": "text", "text": "done"}]}}
{"type": "message", "timestamp": "2026-01-01T00:00:12.000Z", "message": {"role": "user", "attribution": "user", "content": [{"type": "text", "text": "tôi chưa hiểu MARKER"}]}}
{"type": "message", "timestamp": "2026-01-01T00:00:13.000Z", "message": {"role": "assistant", "usage": {"output": 5}, "content": [{"type": "text", "text": "MARKER"}]}}
```

`claude.jsonl`:

```json
{"type": "permission-mode", "timestamp": "2026-01-01T00:00:00.000Z", "cwd": "C:\\repo"}
{"type": "user", "timestamp": "2026-01-01T00:00:01.000Z", "cwd": "C:\\repo", "message": {"role": "user", "content": "review the MARKER parser"}}
{"type": "assistant", "timestamp": "2026-01-01T00:00:02.000Z", "cwd": "C:\\repo", "message": {"id": "m0", "role": "assistant", "usage": {"output_tokens": 5}, "content": [{"type": "tool_use", "id": "t0", "name": "Read", "input": {"file_path": "docs/PROGRESS.md"}}]}}
{"type": "user", "timestamp": "2026-01-01T00:00:03.000Z", "cwd": "C:\\repo", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t0", "content": "hello"}]}}
{"type": "assistant", "timestamp": "2026-01-01T00:00:04.000Z", "cwd": "C:\\repo", "message": {"id": "m1", "role": "assistant", "usage": {"output_tokens": 5}, "content": [{"type": "tool_use", "id": "t1", "name": "Bash", "input": {"command": "cargo test 2>&1 | tail -20"}}]}}
{"type": "user", "timestamp": "2026-01-01T00:00:05.000Z", "cwd": "C:\\repo", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t1", "content": "MARKER\ntest result: FAILED"}]}}
{"type": "assistant", "timestamp": "2026-01-01T00:00:06.000Z", "cwd": "C:\\repo", "message": {"id": "m2", "role": "assistant", "usage": {"output_tokens": 5}, "content": [{"type": "tool_use", "id": "t2", "name": "Edit", "input": {"file_path": "src/a.rs", "old_string": "x", "new_string": "MARKER"}}]}}
{"type": "user", "timestamp": "2026-01-01T00:00:07.000Z", "cwd": "C:\\repo", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t2", "content": "ok"}]}}
{"type": "assistant", "timestamp": "2026-01-01T00:00:08.000Z", "cwd": "C:\\repo", "message": {"id": "m3", "role": "assistant", "usage": {"output_tokens": 5}, "content": [{"type": "tool_use", "id": "t3", "name": "Bash", "input": {"command": "sh scripts/verify.sh"}}]}}
{"type": "user", "timestamp": "2026-01-01T00:00:09.000Z", "cwd": "C:\\repo", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t3", "content": "all green"}]}}
{"type": "assistant", "timestamp": "2026-01-01T00:00:10.000Z", "cwd": "C:\\repo", "message": {"id": "m4", "role": "assistant", "usage": {"output_tokens": 5}, "content": [{"type": "tool_use", "id": "t4", "name": "Bash", "input": {"command": "git commit -m MARKER"}}]}}
{"type": "user", "timestamp": "2026-01-01T00:00:11.000Z", "cwd": "C:\\repo", "message": {"role": "user", "content": [{"type": "tool_result", "tool_use_id": "t4", "content": "done"}]}}
{"type": "user", "timestamp": "2026-01-01T00:00:12.000Z", "cwd": "C:\\repo", "message": {"role": "user", "content": "tôi chưa hiểu MARKER"}}
{"type": "assistant", "timestamp": "2026-01-01T00:00:13.000Z", "cwd": "C:\\repo", "message": {"id": "m9", "role": "assistant", "usage": {"output_tokens": 5}, "content": [{"type": "text", "text": "MARKER"}]}}
```

`codex.jsonl`:

```json
{"type": "session_meta", "timestamp": "2026-01-01T00:00:00.000Z", "payload": {"cwd": "C:\\repo"}}
{"type": "event_msg", "timestamp": "2026-01-01T00:00:01.000Z", "payload": {"type": "user_message", "message": "review the MARKER parser"}}
{"type": "response_item", "timestamp": "2026-01-01T00:00:02.000Z", "payload": {"type": "function_call", "call_id": "t0", "name": "shell_command", "arguments": "{\"command\": \"cat docs/PROGRESS.md\"}"}}
{"type": "event_msg", "timestamp": "2026-01-01T00:00:02.000Z", "payload": {"type": "token_count", "info": {"total_token_usage": {"total_tokens": 10}, "last_token_usage": {"output_tokens": 5}}}}
{"type": "response_item", "timestamp": "2026-01-01T00:00:03.000Z", "payload": {"type": "function_call_output", "call_id": "t0", "output": "{\"output\": \"hello\", \"metadata\": {\"exit_code\": 0}}"}}
{"type": "response_item", "timestamp": "2026-01-01T00:00:04.000Z", "payload": {"type": "function_call", "call_id": "t1", "name": "shell_command", "arguments": "{\"command\": \"cargo test 2>&1 | tail -20\"}"}}
{"type": "event_msg", "timestamp": "2026-01-01T00:00:04.000Z", "payload": {"type": "token_count", "info": {"total_token_usage": {"total_tokens": 20}, "last_token_usage": {"output_tokens": 5}}}}
{"type": "response_item", "timestamp": "2026-01-01T00:00:05.000Z", "payload": {"type": "function_call_output", "call_id": "t1", "output": "{\"output\": \"MARKER\\ntest result: FAILED\", \"metadata\": {\"exit_code\": 0}}"}}
{"type": "response_item", "timestamp": "2026-01-01T00:00:06.000Z", "payload": {"type": "custom_tool_call", "call_id": "t2", "name": "apply_patch", "input": "*** Begin Patch\n*** Update File: src/a.rs\n+MARKER\n*** End Patch"}}
{"type": "event_msg", "timestamp": "2026-01-01T00:00:06.000Z", "payload": {"type": "token_count", "info": {"total_token_usage": {"total_tokens": 30}, "last_token_usage": {"output_tokens": 5}}}}
{"type": "response_item", "timestamp": "2026-01-01T00:00:07.000Z", "payload": {"type": "custom_tool_call_output", "call_id": "t2", "output": "{\"output\": \"ok\", \"metadata\": {\"exit_code\": 0}}"}}
{"type": "response_item", "timestamp": "2026-01-01T00:00:08.000Z", "payload": {"type": "function_call", "call_id": "t3", "name": "shell_command", "arguments": "{\"command\": \"sh scripts/verify.sh\"}"}}
{"type": "event_msg", "timestamp": "2026-01-01T00:00:08.000Z", "payload": {"type": "token_count", "info": {"total_token_usage": {"total_tokens": 40}, "last_token_usage": {"output_tokens": 5}}}}
{"type": "response_item", "timestamp": "2026-01-01T00:00:09.000Z", "payload": {"type": "function_call_output", "call_id": "t3", "output": "{\"output\": \"all green\", \"metadata\": {\"exit_code\": 0}}"}}
{"type": "response_item", "timestamp": "2026-01-01T00:00:10.000Z", "payload": {"type": "function_call", "call_id": "t4", "name": "shell_command", "arguments": "{\"command\": \"git commit -m MARKER\"}"}}
{"type": "event_msg", "timestamp": "2026-01-01T00:00:10.000Z", "payload": {"type": "token_count", "info": {"total_token_usage": {"total_tokens": 50}, "last_token_usage": {"output_tokens": 5}}}}
{"type": "response_item", "timestamp": "2026-01-01T00:00:11.000Z", "payload": {"type": "function_call_output", "call_id": "t4", "output": "{\"output\": \"done\", \"metadata\": {\"exit_code\": 0}}"}}
{"type": "event_msg", "timestamp": "2026-01-01T00:00:12.000Z", "payload": {"type": "user_message", "message": "tôi chưa hiểu MARKER"}}
{"type": "response_item", "timestamp": "2026-01-01T00:00:13.000Z", "payload": {"type": "message", "role": "assistant", "content": [{"type": "output_text", "text": "MARKER"}]}}
{"type": "event_msg", "timestamp": "2026-01-01T00:00:13.000Z", "payload": {"type": "token_count", "info": {"total_token_usage": {"total_tokens": 90}, "last_token_usage": {"output_tokens": 5}}}}
```

- [ ] **Step 2: Write the failing tests**

`crates/mkrew-core/src/agent_review/facts.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    const OMP: &str = include_str!("../../tests/fixtures/agent_review/omp.jsonl");
    const CLAUDE: &str = include_str!("../../tests/fixtures/agent_review/claude.jsonl");
    const CODEX: &str = include_str!("../../tests/fixtures/agent_review/codex.jsonl");

    fn projects() -> Vec<(String, Vec<String>)> {
        vec![("C:/repo".into(), vec!["sh scripts/verify.sh".into()])]
    }

    fn read(format: &UsageFormat, subagent: bool, text: &str) -> FileFacts {
        let projects = projects();
        let mut reader = FactsReader::new(format, subagent, &projects).unwrap();
        for line in text.lines() {
            reader.line(line.as_bytes());
        }
        reader.finish()
    }

    fn omp(lines: &[Value]) -> FileFacts {
        let mut text = String::from("{\"type\":\"session\",\"cwd\":\"C:\\\\repo\"}\n");
        for line in lines {
            text.push_str(&line.to_string());
            text.push('\n');
        }
        read(&UsageFormat::OmpJsonl, false, &text)
    }

    fn call(id: &str, name: &str, arguments: Value) -> Value {
        serde_json::json!({"type": "message", "message": {"role": "assistant", "content": [
            {"type": "toolCall", "id": id, "name": name, "arguments": arguments}]}})
    }

    fn result(id: &str, text: &str, is_error: bool) -> Value {
        serde_json::json!({"type": "message", "message": {"role": "toolResult", "toolCallId": id,
            "isError": is_error, "content": [{"type": "text", "text": text}]}})
    }

    fn kinds(facts: &FileFacts) -> Vec<WorkKind> {
        facts.work.iter().map(|work| work.kind).collect()
    }

    /// The same story told by each agent: a review request, a hidden check that failed, a code
    /// edit, a verify, a commit, a request for a clearer answer.
    #[test]
    fn the_three_formats_give_the_same_facts() {
        let omp = read(&UsageFormat::OmpJsonl, false, OMP);
        assert_eq!(omp.folder.as_deref(), Some("C:/repo"));
        assert_eq!(omp.prompts.len(), 2);
        assert_eq!(omp.reviews.iter().map(|h| h.turn).collect::<Vec<_>>(), [1]);
        assert_eq!(omp.unclear.iter().map(|h| h.turn).collect::<Vec<_>>(), [2]);
        assert_eq!(omp.responses, 6);
        assert!(matches!(
            omp.hidden.as_slice(),
            [Hidden { suspect: true, .. }]
        ));
        assert_eq!(
            kinds(&omp),
            [WorkKind::Edit, WorkKind::Verified, WorkKind::Commit]
        );
        assert_eq!(omp.reads["docs/PROGRESS.md"], Reads { count: 1, chars: 5 });
        assert_eq!(read(&UsageFormat::ClaudeJsonl, false, CLAUDE), omp);
        // Codex reads files through shell commands, so it has no reads.
        let codex = read(&UsageFormat::CodexJsonl, false, CODEX);
        let without_reads = FileFacts {
            reads: BTreeMap::new(),
            ..omp
        };
        assert_eq!(codex, without_reads);
    }

    #[test]
    fn failure_text_at_the_end_of_a_long_output_is_seen() {
        let output = format!("{}\ntest result: FAILED", "x".repeat(200_000));
        let facts = omp(&[
            call(
                "1",
                "bash",
                serde_json::json!({"command": "cargo test | tail"}),
            ),
            result("1", &output, false),
        ]);
        assert!(facts.hidden[0].suspect);
    }

    #[test]
    fn a_background_verify_counts_when_its_job_ends() {
        let start = serde_json::json!({"type": "message", "message": {"role": "toolResult",
            "toolCallId": "1", "isError": false, "details": {"async": {"state": "running"}},
            "content": [{"type": "text", "text": "Started job"}]}});
        let verify = call(
            "1",
            "bash",
            serde_json::json!({"command": "sh scripts/verify.sh"}),
        );
        let done = |text: &str| {
            serde_json::json!({"type": "custom", "customType": "job_result", "data": {
                "toolCallId": "1", "toolName": "bash",
                "result": {"content": [{"type": "text", "text": text}]}}})
        };
        assert_eq!(kinds(&omp(&[verify.clone(), start.clone()])), []);
        assert_eq!(
            kinds(&omp(&[verify.clone(), start.clone(), done("ok")])),
            [WorkKind::Verified]
        );
        assert_eq!(
            kinds(&omp(&[verify, start, done("test result: FAILED")])),
            []
        );
    }

    #[test]
    fn only_successful_edits_of_project_code_count() {
        let edit = |input: &str| {
            kinds(&omp(&[
                call("1", "edit", serde_json::json!({ "input": input })),
                result("1", "ok", false),
            ]))
        };
        assert_eq!(edit("[src/a.rs#1f]\nx"), [WorkKind::Edit]);
        assert_eq!(
            edit("@@:open docs/a.md\nx\n@@:open src/b.rs\ny"),
            [WorkKind::Edit]
        );
        assert_eq!(edit("@@:open docs/a.md\nx"), []);
        assert_eq!(edit("@@:open C:/other/b.rs\nx"), []);
        assert_eq!(edit("@@:open local://plan.rs\nx"), []);
        let failed = omp(&[
            call("1", "write", serde_json::json!({"path": "src/a.rs"})),
            result("1", "no", true),
        ]);
        assert_eq!(kinds(&failed), []);
    }

    #[test]
    fn reads_of_one_document_add_up_whatever_the_selector() {
        let mut lines = Vec::new();
        for (id, path) in [
            ("1", "docs/P.md"),
            ("2", "C:\\repo\\docs\\P.md:5-9"),
            ("3", "docs/P.md:raw"),
        ] {
            lines.push(call(id, "read", serde_json::json!({ "path": path })));
            lines.push(result(id, "đủ", false));
        }
        lines.push(call(
            "4",
            "read",
            serde_json::json!({"path": "skill://x.md"}),
        ));
        lines.push(result("4", "no", false));
        let facts = omp(&lines);
        assert_eq!(facts.reads.len(), 1);
        assert_eq!(facts.reads["docs/P.md"], Reads { count: 3, chars: 6 });
    }

    #[test]
    fn words_that_are_not_the_users_are_not_prompts() {
        let task = serde_json::json!({"type": "message", "message": {"role": "user",
            "attribution": "agent", "content": [{"type": "text", "text": "review it"}]}});
        let facts = omp(&[task]);
        assert!(facts.prompts.is_empty() && facts.reviews.is_empty());
        let sub = read(&UsageFormat::OmpJsonl, true, OMP);
        assert!(sub.prompts.is_empty() && sub.reads.is_empty());
        assert_eq!((sub.responses, sub.work.len()), (0, 3));
    }

    #[test]
    fn broken_lines_are_skipped() {
        let text = format!("{{\n\n[1]\nnull\n{OMP}{{\"type\":");
        assert_eq!(
            read(&UsageFormat::OmpJsonl, false, &text),
            read(&UsageFormat::OmpJsonl, false, OMP)
        );
    }

    /// Facts are stored in the database: they must not hold what was said.
    #[test]
    fn facts_hold_no_transcript_text() {
        let json = serde_json::to_string(&read(&UsageFormat::OmpJsonl, false, OMP)).unwrap();
        assert!(OMP.contains("MARKER"));
        assert!(!json.contains("MARKER"), "{json}");
    }

    #[test]
    fn a_folder_is_not_inside_one_with_a_longer_name() {
        assert_eq!(inside("C:/repo/a", "c:/Repo"), Some("a"));
        assert_eq!(inside("C:/repo", "C:/repo"), Some(""));
        assert_eq!(inside("C:/repo-2/a", "C:/repo"), None);
        assert_eq!(inside("C:/đ", "C:/x1"), None);
    }
}
```

- [ ] **Step 3: Run them and see them fail**

Run: `cargo test -p mkrew-core --lib agent_review::facts`
Expected: it does not compile: `cannot find type FileFacts` and others.

- [ ] **Step 4: Write the code above the tests**

```rust
//! What one transcript file says, as counts, times and turn numbers.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{phrases, shell};
use crate::profile::UsageFormat;
use crate::thread::{self, Format, Line};

/// Where something happened. `turn` counts the prompts of the file from 1, as the Chat view
/// does; 0 is before the first one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub turn: u32,
    /// Epoch milliseconds.
    pub at: Option<i64>,
}

/// A check whose exit code a pipe hid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hidden {
    pub hit: Hit,
    /// The output has failure text although the call was reported as successful.
    pub suspect: bool,
}

/// Reads of one document.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reads {
    pub count: u32,
    /// Characters returned to the agent.
    pub chars: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkKind {
    /// A code file changed (not `.md` or `.txt`).
    Edit,
    /// The project's verify command succeeded.
    Verified,
    Commit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub kind: WorkKind,
    pub hit: Hit,
}

/// The facts of one transcript file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFacts {
    /// The working folder, with `/` separators.
    pub folder: Option<String>,
    /// The first and last line's time (epoch milliseconds).
    pub start: Option<i64>,
    pub end: Option<i64>,
    /// Answers of the model, tool steps included.
    pub responses: u32,
    pub prompts: Vec<Hit>,
    pub reviews: Vec<Hit>,
    pub unclear: Vec<Hit>,
    pub hidden: Vec<Hidden>,
    /// `.md` and `.txt` files read, relative to the folder when inside it.
    pub reads: BTreeMap<String, Reads>,
    pub work: Vec<Work>,
    /// The verify commands of the folder's project were known.
    pub verify_known: bool,
}

/// The verify commands of each project folder.
pub type VerifyCommands = [(String, Vec<String>)];

/// `path` with `/` separators and without one at the end.
pub fn slashes(path: &str) -> String {
    path.replace('\\', "/").trim_end_matches('/').to_owned()
}

/// `path` relative to `folder`, when it is inside. Upper and lower case are equal, as on
/// Windows and macOS.
pub fn inside<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let head = path.get(..folder.len())?;
    let rest = &path[folder.len()..];
    if head.to_lowercase() != folder.to_lowercase() {
        return None;
    }
    if rest.is_empty() {
        return Some(rest);
    }
    rest.strip_prefix('/')
}

/// A call that has no result yet.
enum Call {
    Shell(shell::Command),
    /// A tool that changes project code.
    Edit,
    Read(String),
    /// An omp `eval` cell that commits.
    Commit,
}

/// Reads a transcript line by line.
pub struct FactsReader<'a> {
    format: Format,
    /// The file is a subagent's: its prompts are the main agent's words.
    subagent: bool,
    projects: &'a VerifyCommands,
    verify: &'a [String],
    facts: FileFacts,
    turn: u32,
    calls: HashMap<String, (Call, Hit)>,
    seen: HashSet<String>,
    codex_total: Option<u64>,
}

impl<'a> FactsReader<'a> {
    /// `None` for an unknown format.
    pub fn new(format: &UsageFormat, subagent: bool, projects: &'a VerifyCommands) -> Option<Self> {
        Some(Self {
            format: Format::of(format)?,
            subagent,
            projects,
            verify: &[],
            facts: FileFacts::default(),
            turn: 0,
            calls: HashMap::new(),
            seen: HashSet::new(),
            codex_total: None,
        })
    }

    /// Reads one line; a malformed one is skipped.
    pub fn line(&mut self, line: &[u8]) {
        let Ok(value) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        self.folder(&value);
        let at = value["timestamp"].as_str().and_then(thread::stamp_ms);
        if let Some(at) = at {
            self.facts.start = Some(self.facts.start.map_or(at, |start| start.min(at)));
            self.facts.end = Some(self.facts.end.map_or(at, |end| end.max(at)));
        }
        let sidechain = self.subagent || value["isSidechain"] == true;
        let reply = thread::facts(self.format, &value, &mut self.codex_total).output;
        if let Some((key, _)) = reply
            && !sidechain
            && key.is_none_or(|key| self.seen.insert(key))
        {
            self.facts.responses += 1;
        }
        if self.format == Format::Omp && value["customType"] == "job_result" {
            return self.job(&value["data"]);
        }
        // An omp command that went to the background answers now and gives its result later.
        let background = value["message"]["details"]["async"]["state"] == "running";
        for line in thread::decode(self.format, &value, true) {
            match line {
                Line::Prompt(prompt) if !sidechain => {
                    self.turn += 1;
                    let by_user = value["message"]["attribution"]
                        .as_str()
                        .is_none_or(|by| by == "user");
                    if by_user {
                        self.prompt(&prompt, at);
                    }
                }
                Line::Tool(call) => {
                    let hit = Hit {
                        turn: self.turn,
                        at,
                    };
                    if let Some(kind) = self.call(&call.name, &call.input, sidechain) {
                        self.calls.insert(call.id, (kind, hit));
                    }
                }
                Line::Result { id, result, .. } if !background => {
                    self.result(&id, &result.text, result.is_error, at);
                }
                _ => {}
            }
        }
    }

    pub fn finish(self) -> FileFacts {
        self.facts
    }

    /// Takes the working folder from the first line that has one.
    fn folder(&mut self, value: &Value) {
        if self.facts.folder.is_some() {
            return;
        }
        let Some(cwd) = value["cwd"]
            .as_str()
            .or_else(|| value["payload"]["cwd"].as_str())
        else {
            return;
        };
        let folder = slashes(cwd);
        let known = self
            .projects
            .iter()
            .filter(|(project, _)| inside(&folder, project).is_some())
            .max_by_key(|(project, _)| project.len());
        if let Some((_, verify)) = known {
            self.verify = verify;
            self.facts.verify_known = !verify.is_empty();
        }
        self.facts.folder = Some(folder);
    }

    fn prompt(&mut self, prompt: &str, at: Option<i64>) {
        let hit = Hit {
            turn: self.turn,
            at,
        };
        self.facts.prompts.push(hit);
        if phrases::asks_review(prompt) {
            self.facts.reviews.push(hit);
        }
        if phrases::asks_clearer(prompt) {
            self.facts.unclear.push(hit);
        }
    }

    /// The call, when it is of a kind that is counted.
    fn call(&self, name: &str, input: &str, sidechain: bool) -> Option<Call> {
        match name {
            "bash" | "Bash" | "PowerShell" | "shell" | "shell_command" | "exec_command" => {
                let input: Value = serde_json::from_str(input).ok()?;
                let command = shell::read(&command_text(&input)?, self.verify);
                (command != shell::Command::default()).then_some(Call::Shell(command))
            }
            "eval" => {
                (input.contains("commit.") && input.contains(".commit(")).then_some(Call::Commit)
            }
            "read" | "Read" if !sidechain => {
                let input: Value = serde_json::from_str(input).ok()?;
                let path = input["path"].as_str().or(input["file_path"].as_str())?;
                let path = self.local(without_selector(path))?;
                is_document(&path).then_some(Call::Read(path))
            }
            "edit" | "write" | "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "apply_patch" => {
                let code = edited(name, input)
                    .iter()
                    .filter_map(|path| self.local(path))
                    // An absolute path outside the folder is not the project's code.
                    .any(|path| !is_absolute(&path) && !is_document(&path));
                code.then_some(Call::Edit)
            }
            _ => None,
        }
    }

    /// `path` relative to the folder when inside it; `None` for an internal URL.
    fn local(&self, path: &str) -> Option<String> {
        if path.contains("://") {
            return None;
        }
        let path = slashes(path);
        let relative = self
            .facts
            .folder
            .as_deref()
            .and_then(|folder| inside(&path, folder))
            .map(str::to_owned);
        Some(relative.unwrap_or_else(|| path.trim_start_matches("./").to_owned()))
    }

    fn job(&mut self, data: &Value) {
        let Some(id) = data["toolCallId"].as_str() else {
            return;
        };
        let result = &data["result"];
        let failed = result["isError"] == true
            || result["details"]["exitCode"]
                .as_i64()
                .is_some_and(|code| code != 0);
        self.result(id, &thread::result_text(&result["content"]), failed, None);
    }

    fn result(&mut self, id: &str, text: &str, is_error: bool, at: Option<i64>) {
        let Some((call, mut hit)) = self.calls.remove(id) else {
            return;
        };
        let mut work = |kind, hit| self.facts.work.push(Work { kind, hit });
        match call {
            Call::Shell(command) => {
                if command.hidden {
                    self.facts.hidden.push(Hidden {
                        hit,
                        suspect: !is_error && shell::looks_failed(text),
                    });
                }
                if command.verify && !is_error && !shell::looks_failed(text) {
                    // The code it proved is the code at its start: keep the call's time.
                    work(WorkKind::Verified, hit);
                }
                if command.commit && !is_error {
                    hit.at = at.or(hit.at);
                    work(WorkKind::Commit, hit);
                }
            }
            Call::Commit if !is_error => {
                hit.at = at.or(hit.at);
                work(WorkKind::Commit, hit);
            }
            Call::Edit if !is_error => work(WorkKind::Edit, hit),
            Call::Read(path) if !is_error => {
                let reads = self.facts.reads.entry(path).or_default();
                reads.count += 1;
                reads.chars += text.chars().count() as u64;
            }
            _ => {}
        }
    }
}

/// The command line of a shell call: a string, or an argument list (`bash -lc "…"`).
fn command_text(input: &Value) -> Option<String> {
    let command = [&input["command"], &input["cmd"]]
        .into_iter()
        .find(|v| !v.is_null())?;
    if let Some(text) = command.as_str() {
        return Some(text.to_owned());
    }
    let words: Vec<&str> = command
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    match words.as_slice() {
        [_, flag, text] if matches!(*flag, "-c" | "-lc" | "-Command") => Some((*text).to_owned()),
        words => Some(words.join(" ")),
    }
}

/// The files an edit call names.
fn edited(name: &str, input: &str) -> Vec<String> {
    static HEADER: LazyLock<Option<Regex>> = LazyLock::new(|| {
        // omp `@@:open path` and `[path#hash]`, Codex `*** Update File: path`.
        Regex::new(
            r"(?m)^(?:@@:open (?P<a>.+)|\[(?P<b>[^\]\n#]+)#[^\]\n]*\]|\*\*\* (?:Add|Update|Delete) File: (?P<c>.+))$",
        )
        .ok()
    });
    let args = serde_json::from_str::<Value>(input).ok();
    if let Some(args) = &args
        && let Some(path) = ["path", "file_path", "notebook_path"]
            .iter()
            .find_map(|key| args[*key].as_str())
    {
        return vec![path.to_owned()];
    }
    let patch = args
        .as_ref()
        .and_then(|args| args["input"].as_str())
        .unwrap_or(if name == "apply_patch" { input } else { "" });
    HEADER
        .as_ref()
        .map(|re| {
            re.captures_iter(patch)
                .filter_map(|found| {
                    let path = found
                        .name("a")
                        .or_else(|| found.name("b"))
                        .or_else(|| found.name("c"))?;
                    Some(path.as_str().trim().to_owned())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// An omp read path without its line selector (`a.md:10-20`, `a.md:raw:5`).
fn without_selector(path: &str) -> &str {
    static SELECTOR: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"(?::(?:raw|-?\d[\d,+-]*))+$").ok());
    SELECTOR
        .as_ref()
        .and_then(|re| re.find(path))
        .map_or(path, |found| &path[..found.start()])
}

fn is_document(path: &str) -> bool {
    let lower = path.to_lowercase();
    lower.ends_with(".md") || lower.ends_with(".txt")
}

/// `/a`, `C:/a` or `~/a`, after [`slashes`].
fn is_absolute(path: &str) -> bool {
    path.starts_with(['/', '~']) || path.as_bytes().get(1) == Some(&b':')
}
```

- [ ] **Step 5: Run the tests**

Run: `cargo fmt --all && cargo clippy -p mkrew-core --all-targets -- -D warnings`
Expected: clean.

Run: `cargo test -p mkrew-core --lib agent_review`
Expected: PASS, 16 tests.

- [ ] **Step 6: Commit**

```bash
git add crates/mkrew-core/src/agent_review.rs crates/mkrew-core/src/agent_review crates/mkrew-core/tests/fixtures/agent_review
git commit -m "feat(core): facts of an agent transcript for Agent Review"
```

---

### Task 4: Findings of many sessions

**Files:**
- Create: `crates/mkrew-core/src/agent_review/rules.rs`
- Modify: `crates/mkrew-core/src/agent_review.rs` (add `pub mod rules;` before `pub mod shell;`)

**Interfaces:**
- Consumes: Task 3's `FileFacts`, `Hit`, `WorkKind`.
- Produces: `findings(sessions: &[Session], context: &Context<'_>) -> Vec<Finding>`; `Session { id, format, project, main, subagents: Vec<(String, FileFacts)> }` with `messages()` and `end()`; `Context { day: &dyn Fn(i64) -> i64, bytes: &dyn Fn(&str, &str) -> Option<u64> }`; `Finding { group, scope, count, suspects, evidence, files }` with `sessions()`; `Group::ALL` and `Group::not_measured(&UsageFormat) -> Option<&'static str>`; `Scope { Project(String), All }`; `Evidence { session, agent, hits }`; `HeavyFile { path, sessions, chars, bytes }`.

- [ ] **Step 1: Write the failing tests**

`crates/mkrew-core/src/agent_review/rules.rs`:

```rust
#[cfg(test)]
mod tests {
    use super::super::facts::{Hidden, Reads, Work};
    use super::*;

    const DAY: i64 = 86_400_000;

    fn hit(at: i64) -> Hit {
        Hit {
            turn: 1,
            at: Some(at),
        }
    }

    fn session(id: &str, project: &str, main: FileFacts) -> Session {
        Session {
            id: id.into(),
            format: UsageFormat::OmpJsonl,
            project: project.into(),
            main,
            subagents: Vec::new(),
        }
    }

    fn run(sessions: &[Session]) -> Vec<Finding> {
        findings(
            sessions,
            &Context {
                day: &|at| at / DAY,
                bytes: &|_, path| (path != "gone.md").then_some(20_000),
            },
        )
    }

    fn hidden(count: i64, suspect: bool) -> FileFacts {
        FileFacts {
            hidden: (0..count)
                .map(|at| Hidden {
                    hit: hit(at),
                    suspect,
                })
                .collect(),
            ..FileFacts::default()
        }
    }

    fn work(kinds: &[(WorkKind, i64)]) -> FileFacts {
        FileFacts {
            verify_known: true,
            work: kinds
                .iter()
                .map(|&(kind, at)| Work { kind, hit: hit(at) })
                .collect(),
            ..FileFacts::default()
        }
    }

    #[test]
    fn hidden_checks_need_five_in_two_sessions_or_one_suspect() {
        assert!(run(&[session("a", "p", hidden(9, false))]).is_empty());
        assert!(
            run(&[
                session("a", "p", hidden(2, false)),
                session("b", "p", hidden(2, false))
            ])
            .is_empty()
        );
        let found = run(&[
            session("a", "p", hidden(4, false)),
            session("b", "p", hidden(1, false)),
        ]);
        assert_eq!((found.len(), found[0].count, found[0].suspects), (1, 5, 0));
        assert_eq!(run(&[session("a", "p", hidden(1, true))])[0].suspects, 1);
    }

    #[test]
    fn all_projects_appears_when_two_have_the_finding() {
        let found = run(&[
            session("a", "p", hidden(1, true)),
            session("b", "q", hidden(2, true)),
        ]);
        let scopes: Vec<_> = found.iter().map(|f| (f.scope.clone(), f.count)).collect();
        assert_eq!(
            scopes,
            [
                (Scope::Project("p".into()), 1),
                (Scope::Project("q".into()), 2),
                (Scope::All, 3)
            ]
        );
    }

    #[test]
    fn reviews_count_per_session() {
        let facts = |n: i64| FileFacts {
            reviews: (0..n).map(hit).collect(),
            ..FileFacts::default()
        };
        assert!(run(&[session("a", "p", facts(2)), session("b", "p", facts(2))]).is_empty());
        assert_eq!(run(&[session("a", "p", facts(3))])[0].count, 3);
    }

    #[test]
    fn a_session_is_long_by_messages_or_by_days() {
        let facts = |responses: u32, days: &[i64]| FileFacts {
            responses,
            prompts: days.iter().map(|day| hit(day * DAY)).collect(),
            ..FileFacts::default()
        };
        assert!(run(&[session("a", "p", facts(399, &[1]))]).is_empty());
        assert_eq!(run(&[session("a", "p", facts(400, &[1]))]).len(), 1);
        assert!(run(&[session("a", "p", facts(9, &[1, 1, 2]))]).is_empty());
        assert_eq!(run(&[session("a", "p", facts(9, &[1, 2, 5]))]).len(), 1);
    }

    #[test]
    fn heavy_files_are_read_in_half_of_the_sessions_and_still_exist() {
        let reads = |path: &str| FileFacts {
            reads: [(path.to_owned(), Reads { count: 1, chars: 7 })].into(),
            ..FileFacts::default()
        };
        let sessions = |path: &str, with: usize, without: usize| -> Vec<Session> {
            (0..with)
                .map(|_| session("a", "p", reads(path)))
                .chain((0..without).map(|_| session("b", "p", FileFacts::default())))
                .collect()
        };
        let found = run(&sessions("P.md", 5, 5));
        assert_eq!(
            (found[0].files[0].sessions, found[0].files[0].chars),
            (5, 35)
        );
        assert!(run(&sessions("P.md", 5, 6)).is_empty());
        assert!(run(&sessions("P.md", 4, 0)).is_empty());
        assert!(run(&sessions("gone.md", 5, 0)).is_empty());
        let mut codex = sessions("P.md", 5, 0);
        for session in &mut codex {
            session.format = UsageFormat::CodexJsonl;
        }
        assert!(run(&codex).is_empty());
    }

    #[test]
    fn a_commit_needs_a_verify_after_the_last_edit() {
        use WorkKind::{Commit, Edit, Verified};
        let count = |main: FileFacts, subagents: Vec<FileFacts>| {
            let mut one = session("a", "p", main);
            one.subagents = subagents
                .into_iter()
                .map(|facts| ("Impl".to_owned(), facts))
                .collect();
            run(&[one]).first().map_or(0, |found| found.count)
        };
        assert_eq!(
            count(work(&[(Edit, 1), (Verified, 2), (Commit, 3)]), vec![]),
            0
        );
        assert_eq!(
            count(work(&[(Verified, 1), (Edit, 2), (Commit, 3)]), vec![]),
            1
        );
        // No code changed since the last commit: a docs-only commit.
        assert_eq!(count(work(&[(Commit, 3)]), vec![]), 0);
        assert_eq!(
            count(
                work(&[(Edit, 1), (Verified, 2), (Commit, 3), (Commit, 4)]),
                vec![]
            ),
            0
        );
        // The subagent edits and commits, the main agent verified too early.
        assert_eq!(
            count(
                work(&[(Verified, 1)]),
                vec![work(&[(Edit, 2), (Commit, 3)])]
            ),
            1
        );
        // The subagent verified between the main agent's edit and commit.
        assert_eq!(
            count(
                work(&[(Edit, 1), (Commit, 3)]),
                vec![work(&[(Verified, 2)])]
            ),
            0
        );
        let mut unknown = work(&[(Edit, 1), (Commit, 2)]);
        unknown.verify_known = false;
        assert_eq!(count(unknown, vec![]), 0);
    }

    #[test]
    fn evidence_names_the_subagent() {
        let mut one = session("a", "p", hidden(1, true));
        one.subagents = vec![("Impl".into(), hidden(2, false))];
        let found = run(&[one]).remove(0);
        let from: Vec<_> = found
            .evidence
            .iter()
            .map(|e| (e.agent.as_deref(), e.hits.len()))
            .collect();
        assert_eq!(from, [(None, 1), (Some("Impl"), 2)]);
        assert_eq!((found.count, found.sessions()), (3, 1));
    }

    #[test]
    fn unclear_answers_need_two_sessions() {
        let facts = |n: i64| FileFacts {
            unclear: (0..n).map(hit).collect(),
            ..FileFacts::default()
        };
        assert!(run(&[session("a", "p", facts(4))]).is_empty());
        assert_eq!(
            run(&[session("a", "p", facts(2)), session("b", "p", facts(1))])[0].count,
            3
        );
    }
}
```

- [ ] **Step 2: Run them and see them fail**

Run: `cargo test -p mkrew-core --lib agent_review::rules`
Expected: it does not compile: `cannot find type Session` and others.

- [ ] **Step 3: Write the code above the tests**

```rust
//! From the facts of many sessions to findings.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::facts::{FileFacts, Hit, WorkKind};
use crate::profile::UsageFormat;

pub const HIDDEN_MIN: usize = 5;
pub const HIDDEN_SESSIONS: usize = 2;
pub const REVIEWS_MIN: usize = 3;
pub const LONG_MESSAGES: usize = 400;
pub const LONG_DAYS: usize = 3;
pub const HEAVY_SESSIONS: usize = 5;
pub const HEAVY_BYTES: u64 = 16 * 1024;
pub const UNCLEAR_MIN: usize = 3;
pub const UNCLEAR_SESSIONS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    HiddenFailures,
    RepeatedReview,
    LongSessions,
    HeavyFiles,
    CommitWithoutVerify,
    UnclearAnswers,
}

impl Group {
    pub const ALL: [Self; 6] = [
        Self::HiddenFailures,
        Self::RepeatedReview,
        Self::LongSessions,
        Self::HeavyFiles,
        Self::CommitWithoutVerify,
        Self::UnclearAnswers,
    ];

    /// Why `format` cannot show this group; `None` when it can.
    pub fn not_measured(self, format: &UsageFormat) -> Option<&'static str> {
        (self == Self::HeavyFiles && *format == UsageFormat::CodexJsonl)
            .then_some("Codex reads files through shell commands")
    }
}

/// One session: the main transcript and its subagents'.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    /// The main transcript's file name without its extension.
    pub id: String,
    pub format: UsageFormat,
    /// The project folder, chosen by the caller from the working folder.
    pub project: String,
    pub main: FileFacts,
    /// Each with its file name without the extension.
    pub subagents: Vec<(String, FileFacts)>,
}

impl Session {
    /// Every transcript, the main one first, with the subagent's name.
    fn files(&self) -> impl Iterator<Item = (Option<&str>, &FileFacts)> {
        let subagents = self.subagents.iter();
        std::iter::once((None, &self.main))
            .chain(subagents.map(|(name, facts)| (Some(name.as_str()), facts)))
    }

    /// The last activity of the session, subagents included.
    pub fn end(&self) -> Option<i64> {
        self.files().filter_map(|(_, file)| file.end).max()
    }

    pub fn messages(&self) -> usize {
        self.main.prompts.len() + self.main.responses as usize
    }

    /// Commits of code with no successful verify after the last code edit before them, each
    /// with the subagent that made it.
    fn unverified_commits(&self) -> Vec<(Option<&str>, Hit)> {
        let mut work: Vec<_> = self
            .files()
            .flat_map(|(agent, file)| file.work.iter().map(move |work| (agent, work)))
            .collect();
        // Stable: lines without a time keep their order in the file.
        work.sort_by_key(|(_, work)| work.hit.at);
        let (mut dirty, mut verified) = (false, false);
        let mut found = Vec::new();
        for (agent, work) in work {
            match work.kind {
                WorkKind::Edit => (dirty, verified) = (true, false),
                WorkKind::Verified => verified = true,
                WorkKind::Commit => {
                    if dirty && !verified {
                        found.push((agent, work.hit));
                    }
                    dirty = false;
                }
            }
        }
        found
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Project(String),
    All,
}

/// The turns of one transcript behind a finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub session: String,
    /// The subagent whose transcript it is; `None` for the main one.
    pub agent: Option<String>,
    pub hits: Vec<Hit>,
}

/// A document that costs context in many sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeavyFile {
    pub path: String,
    pub sessions: usize,
    /// Characters returned to the agent, over all sessions.
    pub chars: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub group: Group,
    pub scope: Scope,
    /// Hidden checks, review prompts, long sessions, heavy files, commits or unclear prompts.
    pub count: usize,
    /// Hidden checks whose output looks failed.
    pub suspects: usize,
    pub evidence: Vec<Evidence>,
    pub files: Vec<HeavyFile>,
}

impl Finding {
    /// How many sessions the evidence comes from.
    pub fn sessions(&self) -> usize {
        sessions_of(&self.evidence)
    }
}

fn sessions_of(evidence: &[Evidence]) -> usize {
    let ids: BTreeSet<&str> = evidence.iter().map(|e| e.session.as_str()).collect();
    ids.len()
}

/// What the rules need from outside the transcripts.
pub struct Context<'a> {
    /// The local day of a time in epoch milliseconds, as any number that differs per day.
    pub day: &'a dyn Fn(i64) -> i64,
    /// The size of a document of a project; `None` when it is gone.
    pub bytes: &'a dyn Fn(&str, &str) -> Option<u64>,
}

/// The findings of `sessions`, by group, each project before "All projects".
pub fn findings(sessions: &[Session], context: &Context<'_>) -> Vec<Finding> {
    let mut projects: BTreeMap<&str, Vec<&Session>> = BTreeMap::new();
    for session in sessions {
        projects.entry(&session.project).or_default().push(session);
    }
    let mut all = Vec::new();
    for group in Group::ALL {
        let found: Vec<Finding> = projects
            .iter()
            .filter_map(|(project, sessions)| {
                let sessions: Vec<&Session> = sessions
                    .iter()
                    .copied()
                    .filter(|session| group.not_measured(&session.format).is_none())
                    .collect();
                finding(group, project, &sessions, context)
            })
            .collect();
        let total = (found.len() > 1).then(|| Finding {
            group,
            scope: Scope::All,
            count: found.iter().map(|f| f.count).sum(),
            suspects: found.iter().map(|f| f.suspects).sum(),
            evidence: found.iter().flat_map(|f| f.evidence.clone()).collect(),
            files: found.iter().flat_map(|f| f.files.clone()).collect(),
        });
        all.extend(found);
        all.extend(total);
    }
    all
}

fn finding(
    group: Group,
    project: &str,
    sessions: &[&Session],
    context: &Context<'_>,
) -> Option<Finding> {
    let mut suspects = 0;
    let mut files = Vec::new();
    let evidence: Vec<Evidence> = match group {
        Group::HiddenFailures => gather(sessions, |session| {
            let mut hits = Vec::new();
            for (agent, file) in session.files() {
                for hidden in &file.hidden {
                    suspects += usize::from(hidden.suspect);
                    hits.push((agent, hidden.hit));
                }
            }
            hits
        }),
        Group::RepeatedReview => gather(sessions, |session| {
            let reviews = &session.main.reviews;
            if reviews.len() >= REVIEWS_MIN {
                main_hits(reviews)
            } else {
                Vec::new()
            }
        }),
        Group::LongSessions => gather(sessions, |session| {
            let days: BTreeSet<i64> = session
                .main
                .prompts
                .iter()
                .filter_map(|hit| hit.at.map(context.day))
                .collect();
            let long = session.messages() > LONG_MESSAGES || days.len() >= LONG_DAYS;
            let last = session.main.prompts.last().copied().unwrap_or_default();
            long.then_some((None, last)).into_iter().collect()
        }),
        Group::HeavyFiles => {
            files = heavy_files(project, sessions, context);
            Vec::new()
        }
        Group::CommitWithoutVerify => gather(sessions, |session| {
            if session.main.verify_known {
                session.unverified_commits()
            } else {
                Vec::new()
            }
        }),
        Group::UnclearAnswers => gather(sessions, |session| main_hits(&session.main.unclear)),
    };
    let count = if group == Group::HeavyFiles {
        files.len()
    } else {
        evidence.iter().map(|e| e.hits.len()).sum()
    };
    let enough = match group {
        Group::HiddenFailures => {
            suspects > 0 || (count >= HIDDEN_MIN && sessions_of(&evidence) >= HIDDEN_SESSIONS)
        }
        Group::UnclearAnswers => count >= UNCLEAR_MIN && sessions_of(&evidence) >= UNCLEAR_SESSIONS,
        _ => count > 0,
    };
    enough.then(|| Finding {
        group,
        scope: Scope::Project(project.to_owned()),
        count,
        suspects,
        evidence,
        files,
    })
}

/// The hits of each session, one entry per transcript.
fn gather<'a>(
    sessions: &[&'a Session],
    mut hits: impl FnMut(&'a Session) -> Vec<(Option<&'a str>, Hit)>,
) -> Vec<Evidence> {
    let mut all = Vec::new();
    for session in sessions {
        let mut by_agent: BTreeMap<Option<&str>, Vec<Hit>> = BTreeMap::new();
        for (agent, hit) in hits(session) {
            by_agent.entry(agent).or_default().push(hit);
        }
        all.extend(by_agent.into_iter().map(|(agent, hits)| Evidence {
            session: session.id.clone(),
            agent: agent.map(str::to_owned),
            hits,
        }));
    }
    all
}

/// Hits in the main transcript.
fn main_hits(hits: &[Hit]) -> Vec<(Option<&'static str>, Hit)> {
    hits.iter().map(|hit| (None, *hit)).collect()
}

/// Documents read in at least half of the sessions, the most expensive first.
fn heavy_files(project: &str, sessions: &[&Session], context: &Context<'_>) -> Vec<HeavyFile> {
    let mut reads: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
    for session in sessions {
        for (path, read) in &session.main.reads {
            let entry = reads.entry(path).or_default();
            entry.0 += 1;
            entry.1 += read.chars;
        }
    }
    let mut files: Vec<HeavyFile> = reads
        .into_iter()
        .filter(|(_, (count, _))| *count >= HEAVY_SESSIONS && count * 2 >= sessions.len())
        .filter_map(|(path, (count, chars))| {
            let bytes = (context.bytes)(project, path).filter(|bytes| *bytes >= HEAVY_BYTES)?;
            Some(HeavyFile {
                path: path.to_owned(),
                sessions: count,
                chars,
                bytes,
            })
        })
        .collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.chars));
    files
}
```

- [ ] **Step 4: Run the tests**

Run: `cargo fmt --all && cargo clippy -p mkrew-core --all-targets -- -D warnings`
Expected: clean.

Run: `cargo test -p mkrew-core --lib`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/mkrew-core/src/agent_review.rs crates/mkrew-core/src/agent_review/rules.rs
git commit -m "feat(core): the six Agent Review rules"
```

---

### Task 5: Run on the real history and decide

**Files:**
- Create: `crates/mkrew-core/examples/agent_review.rs`, `docs/superpowers/specs/2026-12-26-agent-review-gate.md`

**Interfaces:**
- Consumes: `FactsReader`, `findings`, `Context`, `Session`.
- Produces: the report, and the user's decision that plan 2 starts from.

- [ ] **Step 1: Write the runner**

`crates/mkrew-core/examples/agent_review.rs`:

```rust
//! Runs the Agent Review rules over the real omp history and prints counts only.
//!
//! `cargo run --release -p mkrew-core --example agent_review -- 14 <folder> <verify command>`
//! Findings of `<folder>` print the session ids and turns behind them; other projects print as
//! P1, P2, … without names. No transcript text is ever printed.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use mkrew_core::UsageFormat;
use mkrew_core::agent_review::facts::{FactsReader, FileFacts, inside, slashes};
use mkrew_core::agent_review::rules::{Context, Scope, Session, findings};

type Error = Box<dyn std::error::Error>;
/// A session's main transcript, if seen, and its subagents by name.
type Files = (Option<FileFacts>, Vec<(String, FileFacts)>);

fn main() -> Result<(), Error> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [days, folder, verify] = args.as_slice() else {
        return Err("usage: agent_review <days> <folder> <verify command>".into());
    };
    let since = SystemTime::now() - Duration::from_secs(days.parse::<u64>()? * 86_400);
    let named = slashes(folder);
    let projects = vec![(named.clone(), vec![verify.clone()])];
    let root = std::env::home_dir()
        .ok_or("no home folder")?
        .join(".omp/agent/sessions");

    let started = Instant::now();
    let mut files = Vec::new();
    walk(&root, since, &mut files)?;
    let (mut bytes, mut unread) = (0, 0);
    // `<project>/<session>.jsonl` is a main transcript, `<project>/<session>/…` its subagents.
    let mut sessions: BTreeMap<PathBuf, Files> = BTreeMap::new();
    for path in &files {
        let parts: Vec<_> = path.strip_prefix(&root)?.components().collect();
        let subagent = parts.len() > 2;
        let key: PathBuf = parts.iter().take(2).collect::<PathBuf>().with_extension("");
        match read(path, subagent, &projects) {
            Ok((facts, size)) => {
                bytes += size;
                let entry = sessions.entry(key).or_default();
                if subagent {
                    let name = path.file_stem().unwrap_or_default();
                    entry.1.push((name.to_string_lossy().into_owned(), facts));
                } else {
                    entry.0 = Some(facts);
                }
            }
            Err(_) => unread += 1,
        }
    }
    println!(
        "{} files, {} MB, {unread} unreadable, {:.1} s",
        files.len(),
        bytes / 1_000_000,
        started.elapsed().as_secs_f32()
    );

    let sessions: Vec<Session> = sessions
        .into_iter()
        .filter_map(|(key, (main, subagents))| {
            let main = main?;
            let cwd = main.folder.clone().unwrap_or_default();
            Some(Session {
                id: key.file_name()?.to_string_lossy().into_owned(),
                format: UsageFormat::OmpJsonl,
                project: if inside(&cwd, &named).is_some() {
                    named.clone()
                } else {
                    cwd
                },
                main,
                subagents,
            })
        })
        .collect();
    let mut messages: Vec<usize> = sessions.iter().map(Session::messages).collect();
    messages.sort_unstable();
    println!(
        "{} sessions; messages p50 {:?}, p90 {:?}, max {:?}",
        sessions.len(),
        messages.get(messages.len() / 2),
        messages.get(messages.len() * 9 / 10),
        messages.last()
    );

    let found = findings(
        &sessions,
        &Context {
            // UTC days: close enough to judge the rule.
            day: &|at| at.div_euclid(86_400_000),
            bytes: &|project, path| Some(Path::new(project).join(path).metadata().ok()?.len()),
        },
    );
    let mut names: Vec<&str> = Vec::new();
    for finding in &found {
        let scope = match &finding.scope {
            Scope::All => "ALL".to_owned(),
            Scope::Project(project) if *project == named => "named".to_owned(),
            Scope::Project(project) => {
                let at = names
                    .iter()
                    .position(|name| name == project)
                    .unwrap_or_else(|| {
                        names.push(project);
                        names.len() - 1
                    });
                format!("P{}", at + 1)
            }
        };
        println!(
            "{:?} [{scope}] count {} suspects {} sessions {}",
            finding.group,
            finding.count,
            finding.suspects,
            finding.sessions()
        );
        if scope == "named" {
            for evidence in &finding.evidence {
                let turns: Vec<u32> = evidence.hits.iter().map(|hit| hit.turn).collect();
                let agent = evidence.agent.as_deref().unwrap_or("main");
                println!("    {} {agent} turns {turns:?}", evidence.session);
            }
            for file in &finding.files {
                println!("    {file:?}");
            }
        }
    }
    Ok(())
}

fn walk(folder: &Path, since: SystemTime, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let meta = entry.metadata()?;
        if meta.is_dir() {
            walk(&path, since, files)?;
        } else if path.extension().is_some_and(|ext| ext == "jsonl") && meta.modified()? >= since {
            files.push(path);
        }
    }
    Ok(())
}

fn read(
    path: &Path,
    subagent: bool,
    projects: &[(String, Vec<String>)],
) -> Result<(FileFacts, usize), Error> {
    let mut reader = FactsReader::new(&UsageFormat::OmpJsonl, subagent, projects)
        .ok_or("unknown transcript format")?;
    let mut file = BufReader::new(File::open(path)?);
    let (mut line, mut bytes) = (Vec::new(), 0);
    loop {
        line.clear();
        let read = file.read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok((reader.finish(), bytes));
        }
        bytes += read;
        reader.line(&line);
    }
}
```

- [ ] **Step 2: Run it for 14 days**

Run: `cargo run --release -p mkrew-core --example agent_review -- 14 C:/Users/NguyenTung/Workspace/PersonalProject/mkrew-build-kit/mkrew "sh scripts/verify.sh"`
Expected: about 450 files, 0 unreadable, and findings for all six groups.
In the trial run the Mkrew project ("named") had 152 hidden checks (62 suspects), 3 long sessions, 1 heavy file (`docs/PROGRESS.md`) and 40 commits without verify.
Numbers that differ by more than half need an explanation before Step 3.

- [ ] **Step 3: Judge a sample in the Mkrew project**

Take 20 matches per group, spread evenly over the evidence lines, or all of them when there are fewer.
Open each one through the eval `archive` namespace: `await archive.messages("<session id>")` for a main transcript, and the subagent's file path for a subagent.
Do not open sessions of other projects.

Count a match as a false alarm when:

| Group | False alarm |
|---|---|
| Hidden failures | The command is not a check, or its exit code was not lost. For a suspect: the output is not a failure. A failing test that TDD expects is counted apart, as "expected failure" |
| Long sessions | The session is short in the terminal, or its days are wrong |
| Heavy files | The file is not read as context, for example because the task was to edit it |
| Commit without verify | The commit holds only documents, or verify ran and was not recognised |

For "Commit without verify" also count the matches in which a later verify in the same session succeeded.
In the trial run 28 of the 40 commits were made by subagents, so many are probably steps inside a larger plan.

- [ ] **Step 4: Write the report**

`docs/superpowers/specs/2026-12-26-agent-review-gate.md` holds:

- the runner's first two lines (files, size, time, sessions, messages);
- a table with one row per group: findings, matches, sample size, false alarms, expected failures, decision;
- for each group over half false alarms: the reason and one proposed change to its rule;
- "Not judged" for repeated review and unclear answers, because the Mkrew project had none in 60 days.

It holds no prompt, no command text and no name of another project.

- [ ] **Step 5: Verify and commit**

Run: `sh scripts/verify.sh`
Expected: exit code 0.

```bash
git add crates/mkrew-core/examples/agent_review.rs docs/superpowers/specs/2026-12-26-agent-review-gate.md
git commit -m "docs(core): Agent Review gate report"
```

- [ ] **Step 6: Stop and ask the user**

Show the table and ask for these decisions:

1. Which groups go on, which rules change, which groups are dropped.
2. Commits inside a larger plan: count each one, or count only those with no successful verify later in the session.
3. Repeated review and unclear answers: the user looks at a few of their own sessions in the other projects, or accepts these two groups without a check.

Do not start plan 2 before the answers.
