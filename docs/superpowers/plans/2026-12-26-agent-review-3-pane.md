# Agent Review, plan 3 of 3: pane - Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A pane that shows the findings, lets the user ask an agent about one, apply its suggestion, and see before and after.

**Architecture:** `review_view.rs` holds the state and every text and rule, without a window, so it is tested headlessly.
`shell/review.rs` sends the requests of plan 2 and changes that state; `shell/review_pane.rs` only draws it.
The pane is a leaf of the split tree like the Diff pane, so tabs, splits, zoom and detached windows work without new code.

**Tech Stack:** Rust, GPUI (`gpui-pre 0.3.7`), the widgets of `shell/widgets.rs`, tokens of `theme.rs`. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-26-agent-review-design.md`, sections 7 to 11 and 14.

This plan is written and carried out by the same agent in one run, on `feat/agent-review-engine`.
It fixes the design, the interfaces and the tests; the code is in the commits, not repeated here.

## How the spec is read here

- **One pane per workspace.** The command opens it in the workspace shown, or focuses it there. All of them show the same state, so nothing jumps to another workspace.
- **No dialogs.** The prompt preview and the project settings are pages of the right side. A page keeps the list in view and needs no modal code.
- **"All projects" opens the Projects page.** Picking a row filters the list; the same row has its settings (excerpts, verify commands).
- **The filter works in the UI.** `agent_review.get` already returns every item, so a change is instant.
- **Choosing another period does not change the list.** It is the period of the next scan; the header says which period the results cover.
- **A turn opens the Chat view and scrolls to it** when Mkrew has the session and its Chat view can show it. An omp pane with its own surface has no Chat view: there the session opens and a toast names the turn. The Chat view keeps the last 50 turns; an older turn also gets the toast.
- **"Mark as applied" shows as soon as there is a suggestion**, not only after a session: a folder that is no workspace has only "Copy suggestion".

## Global Constraints

- Every color, spacing, radius and size comes from `theme.rs`; `.hover(`, `.active(` and `.cursor_pointer()` only in `shell/widgets.rs` and `pressable.rs`.
- App texts are in English. Every status has a word, not only a color.
- The prompt page shows the exact text that is sent; it is never cut without saying so.
- Excerpts are masked but not anonymous: the page says "names can remain" and never "anonymous".
- No text claims that a suggestion caused a change.
- No transcript text in a log line, a toast or a saved layout.
- No `unwrap` or `expect` outside tests; clippy `-D warnings` is clean.
- Every action is in the palette.

## Review Focus

- **The list changes while a finding is selected** (scan ends, event). The selection stays on the same finding, or moves to the first one when it is gone: `the_selection_follows_its_finding`.
- **The preview arrives after another finding was picked, or after an excerpt was taken out.** Only the answer to the newest question counts, and Send is off while one is out: `an_old_preview_is_dropped`.
- **"Copy checklist" twice.** The second copy must not move the date of the comparison: `copying_again_keeps_the_date`.
- **The daemon restarts while the pane is open.** The pane reads everything again, and an unsent page does not send an old prompt: `a_new_connection_forgets_the_prompt`.
- **Verify commands with blank lines and spaces.** Only real commands are saved: `verify_commands_are_lines`.

## Files

| File | Job | Task |
|---|---|---|
| `crates/mkrew-ui/src/review_view.rs`, `review_view/tests.rs` | State, texts, rules, keys | 1 |
| `crates/mkrew-ui/src/split.rs`, `tabs.rs`, `keymap.rs`, `palette.rs`, `detached.rs`, `redraw.rs` | The leaf, its icon and label, the commands, when to redraw | 2 |
| `crates/mkrew-ui/src/shell/review.rs` | Requests and actions | 2, 3 |
| `crates/mkrew-ui/src/shell/review_pane.rs` | Drawing | 2, 3 |
| `crates/mkrew-ui/src/shell/chat_view.rs` | Scroll to a turn | 2 |
| SPEC, ADR 0135, PROGRESS, screenshots | | 4 |

## Task 1: State, texts and rules

**Produces:**

```rust
pub type Key = (Group, Scope);
pub enum Page { Finding, Assess, Projects }
pub enum Row { Heading(Group), Item(Key) }
pub struct Can { pane, scan, cancel, assess, apply, copy, applied, dismiss, reopen, delete: bool }
pub struct Review { .. }
impl Review {
    pub fn loaded(&mut self, result: Result<Overview, String>);
    pub fn changed(&mut self, event: &ChangedEvent) -> bool;      // true: read the overview again
    pub fn reconnect(&mut self);
    pub fn rows(&self) -> Vec<Row>;
    pub fn item(&self) -> Option<&Item>;
    pub fn step(&mut self, down: bool);
    pub fn can(&self) -> Can;
    pub fn ask(&mut self) -> Option<(u64, PreviewParams)>;        // the question of the Assess page
    pub fn previewed(&mut self, serial: u64, result: Result<Preview, String>);
    pub fn assess_params(&self, agent: &str) -> Option<AssessParams>;
    pub fn evidence(&self) -> Vec<EvidenceRow>;
    pub fn copied(&self) -> Option<(String, bool)>;               // text, and whether it sets the date
    pub fn project_params(&self) -> Option<SetProjectParams>;
}
```

- [ ] Write `review_view/tests.rs`: the five tests of Review Focus, plus `rows_group_the_items`, `the_filter_hides_other_projects`, `actions_follow_the_state`, `evidence_names_turns_once`, `every_state_has_its_sentence`, `the_comparison_says_no_cause`.
- [ ] Run `cargo test -p mkrew-ui --lib review_view` and see it fail to compile.
- [ ] Write `review_view.rs`; run again until green; commit `feat(ui): Agent Review state and texts`.

## Task 2: The pane, read only

**Consumes:** Task 1. **Produces:** `PaneKey::Review`, `Leaf::Review { review: true }`, `PaneIcon::Review`, `tabs::review_label`, `Command::Review*`, `palette::Context::review`, `Shell::{open_review, sync_review, review_event, render_review_pane}`.

- [ ] Write the failing tests: a review leaf round trips and `{"review": false}` is dropped (`split`), its tab icon and label (`tabs/tests`), the commands show only with the pane and by `Can` (`palette/tests`), they act in a detached window (`detached/tests`), the event redraws only a drawn pane (`redraw`).
- [ ] Run them and see them fail.
- [ ] Add the leaf and the commands; draw header, list, detail and every state of the spec's table; open a turn.
- [ ] Run `cargo test -p mkrew-ui --lib`, clippy; commit `feat(ui): the Agent Review pane`.

## Task 3: Actions

**Consumes:** Task 2. **Produces:** the Assess and Projects pages and `Shell::{review_scan, review_assess, review_apply, review_copy, review_set_state, review_save_project, review_clear}`.

- [ ] Draw the Assess page (agent, excerpts with check boxes, the exact prompt, Send) and the Projects page (filter, excerpts switch, verify commands, Clear all data with a question).
- [ ] Connect the buttons and the palette commands; an error of a request is a toast.
- [ ] Clippy, `cargo test -p mkrew-ui --lib`; commit `feat(ui): act on Agent Review findings`.

## Task 4: Look, documents, verify

- [ ] With `scripts/smoke.ps1`, made-up transcripts and the fake agent: every state, dark and light, wide and narrow. Fix what looks wrong. Save screenshots as `docs/screenshots/agent-review-<view>-<theme>.png`.
- [ ] Update SPEC §20P (the pane), §13 (commands), ADR 0135 and PROGRESS.
- [ ] `sh scripts/verify.sh`; commit; final review by a fresh reviewer; fix pass.
