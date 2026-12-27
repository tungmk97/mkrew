# Pull Requests UI Implementation Plan (phase 1, plan B)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The user connects GitHub or GitLab, sees the pull requests of every workspace, and reads, comments on, submits, merges and checks out a pull request without leaving Mkrew.

**Architecture:** All rules live in pure modules under `crates/mkrew-ui/src/pr_view/`, tested without GPUI.
`crates/mkrew-ui/src/shell/pr*.rs` holds requests, events and drawing, one file per area.
The daemon engine is on master (ADR 0139, SPEC §20R); this plan adds one request to it, a cache of repository links, and a fake host program for smoke tests.

**Tech Stack:** Rust 2024, GPUI (`gpui-pre`), the widgets of `shell/widgets.rs`, the tokens of `theme.rs`.

**Spec:** `docs/superpowers/specs/2026-12-26-pull-requests-review-design.md`, mainly sections 3, 6, 7, 8, 9 and 11. Executors read it and this plan.

**Code maps:** three read-only maps of master at `691e666e` name every place to touch, with exact signatures.
They are git-ignored files of the main checkout, so read them by absolute path:
`C:/Users/NguyenTung/Workspace/PersonalProject/mkrew-build-kit/mkrew/.superpowers/sdd/2026-12-27-pull-requests-ui/`

| File | Holds |
|---|---|
| `map-panes.md` | Leaves, right-panel tabs, views, commands, events, links, requests, settings |
| `map-diff.md` | Diff rows, text fields, dialogs, Markdown, every widget, theme tokens, `smoke.ps1` |
| `map-forge.md` | Every `forge.*` type, request, error text, and the carries of plan A |

Line numbers in the maps drift; the names do not.

## Planning amendments

Found while planning from the code. Task 13 copies them into the spec.

- **Shortcut:** `Ctrl+Shift+8` belongs to the Security tab. The PRs tab gets `Ctrl+Shift+9` (macOS `ctrl-cmd-9`). The same key again, while the tab is on screen, opens the page of all pull requests, as `Ctrl+Shift+2` toggles Tasks and Jira. The page has no key of its own.
- **One pane per PR and workspace:** tabs belong to a workspace, so opening a PR again focuses its pane inside that workspace.
- **Old side:** an unchanged line belongs to the new side. A range on the old side starts and ends on removed lines.
- **Focused PR:** the daemon shows the OS notice, so it must know what the user looks at. The UI tells it with a new request, `forge.viewing`.
- **Machine windows:** all views work there and use the accounts of that machine. The connect form says so.
- **Most recently used workspace:** kept in memory only, so after a start the first workspace of the sidebar order wins.
- **Links of a repository** are kept for 5 min, so a changed git remote shows at the latest 5 min later, or at once with Refresh.

## Global Constraints

- Every color, spacing, radius, font size and duration comes from `theme.rs`. No literals in components.
- Skill `mkrew-ui-design` applies to every task from Task 4 on. Never `.hover(`, `.active(` or `.cursor_pointer()` outside `shell/widgets.rs` and `pressable.rs`; use a widget, or `.pressable(..)` with `.on_press(..)`.
- Status colors mark CI and review results only together with an icon and a text.
- Every disabled action shows its reason: in a tooltip, or beside it in a dialog.
- The UI never checks which host it is, except for names: `PR` and `#12` on GitHub, `MR` and `!12` on GitLab. What the user may do comes from `PrLimits`.
- Host text is untrusted: titles and names are drawn as plain text, comment bodies through the Markdown view, links open only for `http` and `https`.
- A token is never in `Debug` output, a log, an error or a toast. The field is masked, and Copy and Cut do nothing in it.
- Text the user typed is never lost: not by a refused save, a lost connection, a reload, a refresh or a restart.
- A write (`comment`, `reply`, `resolve`, `merge`, `submit`) is sent once per press. While it runs its button is disabled. The UI never repeats one by itself.
- Requests go through `connection.call` or `connection.request` and `Shell::answer`. An answer is dropped when its target is not the one on screen any more.
- Tests: no network, no real host. `MKREW_SECRETS=memory`, `MKREW_NOTIFY=off` or a file. Synthetic data only (`git.example.com`, users `lan` and `minh`, repository `acme/shop`).
- No `unwrap` or `expect` outside tests unless provably infallible (a comment says why). Clippy `--all-targets -D warnings` and `cargo fmt --all` are clean.
- Plain English in UI texts and comments, no em dash.
- Builds use `-j 4`, daemon e2e `-j 2`. Read `df -BM /c` before each build; under 15360M free, stop and tell the user. Delete nothing and kill nothing to make room.
- Work in the worktree `.worktrees/pull-requests-ui`, branch `feat/pull-requests-ui`, with absolute paths. Never push, tag, amend or rebase.
- `PROTOCOL_VERSION` is the next number after master's at merge time (77 when this was written).

## Review Focus

1. **Typing while a save is refused or the daemon restarts:** the text stays in the field, the reason shows, and it is saved after the next edit or reconnect. (Task 8)
2. **New commits arrive while a comment field is open:** the field stays open with its text; the draft moves or becomes outdated, and never lands on another line without a sign. (Task 8)
3. **A double click on Submit, Merge or Reply, or a slow host:** one request. (Tasks 7, 9, 10)
4. **A narrow pane, a title of 300 characters, a PR of 300 files, a diff over the size limit:** nothing overlaps, the pane scrolls at full speed, and the limit is explained. (Tasks 5, 6, 12)
5. **An answer for a PR, file or commit that is no longer on screen:** dropped, never drawn over the new one. (Tasks 5, 6)

## File Structure

| File | Responsibility |
|---|---|
| `crates/mkrew-ui/src/pr_view.rs` | Module root: names per host, shared small types |
| `crates/mkrew-ui/src/pr_view/list.rs` | Groups, filter, counts, account notes, page groups |
| `crates/mkrew-ui/src/pr_view/pane.rs` | State of one PR pane: section, target, files, serials |
| `crates/mkrew-ui/src/pr_view/rows.rs` | Threads and drafts between diff rows; picking lines |
| `crates/mkrew-ui/src/pr_view/draft.rs` | A comment being typed, and its saves |
| `crates/mkrew-ui/src/pr_view/submit.rs` | What blocks a submit or a merge; dialog models |
| `crates/mkrew-ui/src/pr_view/connect.rs` | Connect form model |
| `crates/mkrew-ui/src/shell/pr.rs` | `Shell` state, requests, events, polling, opening |
| `crates/mkrew-ui/src/shell/pr_list.rs` | Right-panel tab, the row of a PR, repository chips |
| `crates/mkrew-ui/src/shell/pr_connect.rs` | Connect dialog, account page in Settings |
| `crates/mkrew-ui/src/shell/pr_pane.rs` | Pane frame, header, footer, Overview, Commits |
| `crates/mkrew-ui/src/shell/pr_files.rs` | File tree, diff list |
| `crates/mkrew-ui/src/shell/pr_threads.rs` | Thread, draft and comment-field cards |
| `crates/mkrew-ui/src/shell/pr_dialogs.rs` | Submit and Merge dialogs |
| `crates/mkrew-ui/src/shell/pr_page.rs` | Page of all pull requests |
| `crates/mkrew-fakeagent/src/bin/mkrew-fakeforge.rs` | Fake GitLab and GitHub for smoke tests |

---

### Task 1: Daemon: known links and `forge.viewing`

**Files:**
- Modify: `crates/mkrew-daemon/src/forge/sync.rs`, `forge/mod.rs`, `forge/sync/tests.rs`, `server/forge.rs`, `server.rs`
- Modify: `crates/mkrew-protocol/src/forge.rs`, `message.rs`, `lib.rs`, `forge/tests.rs`; `crates/mkrew-cli/src/web/relay.rs` if its list is not built from `is_forge`
- Test: the test modules above, `crates/mkrew-daemon/tests/daemon/forge.rs`

**Interfaces:**
- Consumes: `links(accounts, &all, project, may_ask)`, `round`, `announce`, `STALE_MS` of `forge/sync.rs`.
- Produces: `Request::ForgeViewing(ForgeViewingParams)`, wire name `forge.viewing`, answer `()`; `ForgeViewingParams { pub pr: Option<PrRef> }`; `Accounts::forget_links(&self)`.

- [ ] **Step 1: Write the failing tests**

```rust
// forge/sync/tests.rs
#[test]
fn links_are_looked_up_again_after_five_minutes_or_a_change() {
    let mut known = KnownLinks::default();
    let project = Ulid::from_parts(1, 1);
    assert_eq!(known.get(project, 1_000), None);
    let epoch = known.epoch();
    known.keep(project, 1_000, epoch, Vec::new());
    assert_eq!(known.get(project, 1_000 + STALE_MS - 1), Some(Vec::new()));
    assert_eq!(known.get(project, 1_000 + STALE_MS), None);
    // A clock that was set back does not keep them for hours.
    assert_eq!(known.get(project, 1_000 - STALE_MS), None);
    known.keep(project, 1_000, epoch, Vec::new());
    known.clear();
    assert_eq!(known.get(project, 1_001), None);
    // A lookup that began before the change is not kept.
    known.keep(project, 1_000, epoch, Vec::new());
    assert_eq!(known.get(project, 1_001), None);
}
```

In the e2e file:
- `a_pr_on_screen_gives_no_notice`: as `a_new_review_request_notifies_once`, but the client first sends `forge.viewing` with `!13`. The refresh that finds `!13` writes no line. Then `pr: None` is sent, the host adds `!14`, and exactly one line names `!14`.
- `a_closed_connection_views_nothing`: a second client views `!13` and disconnects; the notice of `!13` arrives.

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-daemon --lib -j 4 forge::sync`
Expected: FAIL, `KnownLinks` not found.

- [ ] **Step 3: Implement**

```rust
/// What [`links`] found per project, so that a round or a list from the cache runs no git.
#[derive(Default)]
pub struct KnownLinks {
    at: HashMap<Ulid, (i64, Found)>,
    epoch: u64,
}

type Found = Vec<(ForgeRepo, Option<String>)>;

impl KnownLinks {
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn get(&self, project: Ulid, now: i64) -> Option<Found> {
        let (at, found) = self.at.get(&project)?;
        (now.abs_diff(*at) < STALE_MS.unsigned_abs()).then(|| found.clone())
    }

    /// Keeps `found`, unless something changed since `epoch` was read.
    pub fn keep(&mut self, project: Ulid, now: i64, epoch: u64, found: Found) {
        if epoch == self.epoch {
            self.at.insert(project, (now, found));
        }
    }

    pub fn clear(&mut self) {
        self.at.clear();
        self.epoch += 1;
    }
}
```

- `Accounts` gets `known: Mutex<KnownLinks>`. The mutex is never held over git or a request: read the epoch, unlock, run `links`, lock, `keep`.
- `round`, and `forge.list` without `refresh`, take the known links. `forge.list` with `refresh`, `forge.repos` and `forge.link` always look again and store the result.
- `forget_links` runs after `forge.link`, `connect`, `remove`, a first cached list, a new positive `can_read`, and every change of an account's state. So a repository that could not be resolved while its host was down is resolved in the next round after it is back.
- Viewing: a guard per connection whose `Drop` removes it. `announce` leaves out news whose PR is in the map; the cache and `forge.changed` are not affected.

```rust
/// What the clients have on screen and focused; the guard belongs to one connection.
#[derive(Clone, Default)]
pub struct Viewed(Arc<Mutex<HashMap<u64, PrRef>>>);
pub struct Viewing { all: Viewed, id: u64 }
impl Viewing { pub fn set(&self, pr: Option<PrRef>) { /* insert or remove under `id` */ } }
impl Drop for Viewing { fn drop(&mut self) { self.set(None); } }
```

`forge.viewing` is answered in order, like `forge.draft_save`. Raise `PROTOCOL_VERSION` with a line in its history comment. Extend `is_forge` and the wire tests.

- [ ] **Step 4: Run and commit**

Run: `cargo test -p mkrew-protocol -j 4 forge && cargo test -p mkrew-daemon --lib -j 4 forge && cargo build -p mkrew-cli -p mkrew-fakeagent --bins -j 4 && cargo test -p mkrew-daemon --test daemon -j 2 forge`
Expected: PASS.

```bash
git add crates/mkrew-protocol crates/mkrew-daemon crates/mkrew-cli
git commit -m "feat(daemon): keep repository links for a while and know the pull request on screen"
```

---

### Task 2: A fake host for smoke tests

**Files:**
- Create: `crates/mkrew-fakeagent/src/bin/mkrew-fakeforge.rs`
- Modify: `crates/mkrew-fakeagent/Cargo.toml`, `scripts/smoke.ps1`

**Interfaces:**
- Consumes: `crates/mkrew-daemon/src/forge/fake.rs` through `#[path]`: `Host::start(script)`, `Asked { method, path, headers, body }`, `Say::{Json, Head, Away, Cut}`.
- Produces: `mkrew-fakeforge --repo <folder> --out <file>`: makes the commits, starts both hosts, writes `{"gitlab": "http://127.0.0.1:<port>", "github": "http://127.0.0.1:<port>"}` to `<file>`, and runs until it is stopped. `smoke.ps1 start -Forge`, `smoke.ps1 forge -Do <offline|online|push|allow-merge>`.

- [ ] **Step 1: Write the program and one test**

State shared by both hosts, changed by every write, so a reply, a resolve, a review and a merge show after the reload.

| PR | Case |
|---|---|
| 12 "Add retry to the order client" | by `minh`, asks `lan`; one open thread on two lines, one resolved thread, one general comment, jobs passed |
| 13 "Rename the price table" | asks `lan`, jobs failed, a renamed file, a removed file |
| 14 "Draft: new checkout" | draft of `minh` |
| 15 "Show the delivery date" | by `lan`, changes requested, one job running |
| 16 | title of 300 characters, 300 changed files, one of them over the diff size limit |
| 17 "Drop the old importer" | by `minh`, has conflicts with its target |

- Commits are real: the program runs `git` in `--repo` and makes one branch per PR there, so the daemon finds every commit and fetches nothing, as in the daemon's own tests (`pr_commits`).
- The remote `origin` is `<address of the fake GitLab>/acme/shop.git`; a second workspace `web` gets the address of the fake GitHub.
- A control route `POST /_do/<word>` changes the state: `offline` answers nothing until `online`, `push` makes a new commit for 12 in `--repo` that moves one commented line and removes another, `allow-merge` clears the conflict of 17.
- Test: `the_script_answers_what_a_review_needs`: start the GitLab script, ask for version, user, list, detail, `draft_notes`, post a draft note, publish, and see the note in `discussions`.

- [ ] **Step 2: Extend `smoke.ps1`**

`start -Forge` adds the exe to `$exes`, sets `MKREW_SECRETS=memory`, `MKREW_NOTIFY=<Root>\notify.jsonl` and `MKREW_FORGE_FRESH_MS=0`, makes the second workspace `web`, starts the program, waits for the JSON file, and prints both addresses. Any token connects. `stop` ends it with the other processes of `<Root>\bin`. Without `-Forge` nothing changes. Update the header of the script.

- [ ] **Step 3: Run and commit**

Run: `cargo test -p mkrew-fakeagent -j 4`, then build the bins and run `powershell -File scripts/smoke.ps1 start -Forge` and `stop`.
Expected: PASS; both addresses are printed; no process and no folder is left.

```bash
git add crates/mkrew-fakeagent scripts/smoke.ps1
git commit -m "test: a fake GitLab and GitHub for the UI sandbox"
```

---

### Task 3: Rules of the lists

**Files:**
- Create: `crates/mkrew-ui/src/pr_view.rs`, `crates/mkrew-ui/src/pr_view/list.rs`
- Modify: `crates/mkrew-ui/src/lib.rs`

**Interfaces:**
- Consumes: `PrSummary`, `PrList`, `ForgeAccount`, `ForgeKind`, `AccountState` of `mkrew_protocol`.
- Produces:
  - `pr_view::number(kind: ForgeKind, number: u64) -> String`, `pr_view::noun(kind: ForgeKind) -> &'static str`
  - `list::{Group, group, matches, grouped, needs_me, Note, NoteAction, note, RepoGroup, by_repo, pick_project}` as below

- [ ] **Step 1: Write the failing tests**

```rust
fn pr(number: u64, change: impl FnOnce(&mut PrSummary)) -> PrSummary {
    let mut pr = PrSummary {
        pr: PrRef { account_id: Ulid::from_parts(1, 1), path: "acme/shop".into(), number },
        title: "Add retry".into(), author: Some("minh".into()),
        url: "https://git.example.com/acme/shop/-/merge_requests/12".into(),
        state: PrState::Open, draft: false, source_branch: "retry".into(),
        target_branch: "main".into(), head: "h1".into(), updated_at: 0, ci: CiState::None,
        open_threads: None, needs_me: false, mine: false,
    };
    change(&mut pr);
    pr
}

#[test]
fn a_pr_is_in_one_group() {
    assert_eq!(group(&pr(1, |p| p.needs_me = true)), Group::NeedsReview);
    assert_eq!(group(&pr(1, |p| { p.needs_me = true; p.draft = true })), Group::Others);
    assert_eq!(group(&pr(1, |p| p.mine = true)), Group::Mine);
    assert_eq!(group(&pr(1, |p| { p.mine = true; p.needs_me = true })), Group::Mine);
    assert_eq!(group(&pr(1, |_| ())), Group::Others);
}

#[test]
fn the_filter_finds_number_title_author_and_branch() {
    let pr = pr(12, |_| ());
    for text in ["", " ", "12", "#12", "!12", "RETRY", "minh", "add min"] {
        assert!(matches(&pr, text), "{text:?}");
    }
    for text in ["13", "lan", "add lan"] {
        assert!(!matches(&pr, text), "{text:?}");
    }
}

#[test]
fn groups_are_newest_first_and_counted() {
    let prs = vec![
        pr(1, |p| { p.needs_me = true; p.updated_at = 1 }),
        pr(2, |p| { p.needs_me = true; p.updated_at = 2 }),
        pr(3, |_| ()),
    ];
    let groups = grouped(&prs, "");
    let numbers: Vec<Vec<u64>> =
        groups.iter().map(|(_, prs)| prs.iter().map(|p| p.pr.number).collect()).collect();
    assert_eq!(numbers, [vec![2, 1], vec![], vec![3]]);
    assert_eq!(needs_me(&prs), 2);
}

#[test]
fn an_account_that_is_down_says_why_and_what_to_do() {
    let account = |state, synced_at| ForgeAccount {
        id: Ulid::from_parts(1, 1), kind: ForgeKind::Gitlab,
        base_url: "https://git.example.com".into(), login: "lan".into(), version: None,
        source: TokenSource::Keyring, created_at: 0, state, message: None, synced_at,
    };
    let time = |_| "14:20".to_owned();
    assert_eq!(note(&account(AccountState::Ok, Some(1)), time), None);
    assert_eq!(note(&account(AccountState::Offline, Some(1)), time), Some(Note {
        text: "git.example.com is offline. Showing data from 14:20.".into(),
        action: Some(NoteAction::Retry),
    }));
    assert_eq!(note(&account(AccountState::Offline, None), time).unwrap().text,
        "git.example.com is offline.");
    assert_eq!(note(&account(AccountState::SignedOut, Some(1)), time).unwrap().action,
        Some(NoteAction::SignIn));
}

#[test]
fn the_page_groups_by_repository_and_opens_the_last_used_workspace() {
    let (a, b) = (Ulid::from_parts(1, 7), Ulid::from_parts(1, 8));
    let list = |project_id| PrList {
        at: RepoRef { project_id, repo: String::new() }, account_id: Ulid::from_parts(1, 1),
        path: "acme/shop".into(), prs: vec![pr(1, |_| ())], loaded_at: 0,
    };
    let lists = [list(a), list(b)];
    let groups = by_repo(&lists);
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].places.len(), 2);
    let used = HashMap::from([(b, 5_u64)]);
    assert_eq!(pick_project(&groups[0].places, None, &used).unwrap().project_id, b);
    assert_eq!(pick_project(&groups[0].places, Some(a), &used).unwrap().project_id, a);
    assert_eq!(pick_project(&groups[0].places, None, &HashMap::new()).unwrap().project_id, a);
}
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-ui --lib -j 4 pr_view`
Expected: FAIL, module not found.

- [ ] **Step 3: Implement**

```rust
// pr_view.rs
pub mod list;

pub fn number(kind: ForgeKind, number: u64) -> String {
    match kind { ForgeKind::Github => format!("#{number}"), ForgeKind::Gitlab => format!("!{number}") }
}
pub fn noun(kind: ForgeKind) -> &'static str {
    match kind { ForgeKind::Github => "PR", ForgeKind::Gitlab => "MR" }
}

// pr_view/list.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group { NeedsReview, Mine, Others }

impl Group {
    pub const ALL: [Group; 3] = [Group::NeedsReview, Group::Mine, Group::Others];
    pub fn title(self) -> &'static str {
        match self {
            Group::NeedsReview => "Needs my review",
            Group::Mine => "Mine",
            Group::Others => "Others",
        }
    }
}

pub fn group(pr: &PrSummary) -> Group {
    if pr.mine {
        Group::Mine
    } else if pr.needs_me && !pr.draft && pr.state == PrState::Open {
        Group::NeedsReview
    } else {
        Group::Others
    }
}

/// Every word of `text` is in the number, title, author or source branch.
pub fn matches(pr: &PrSummary, text: &str) -> bool {
    let number = pr.pr.number.to_string();
    let author = pr.author.as_deref().unwrap_or_default();
    let fields = [&*number, &pr.title, author, &pr.source_branch].map(str::to_lowercase);
    text.to_lowercase()
        .split_whitespace()
        .map(|word| word.trim_start_matches(['#', '!']))
        .all(|word| fields.iter().any(|field| field.contains(word)))
}

pub fn grouped<'a>(prs: &'a [PrSummary], text: &str) -> [(Group, Vec<&'a PrSummary>); 3] {
    Group::ALL.map(|wanted| {
        let mut found: Vec<&PrSummary> =
            prs.iter().filter(|p| group(p) == wanted && matches(p, text)).collect();
        found.sort_by_key(|p| std::cmp::Reverse(p.updated_at));
        (wanted, found)
    })
}

pub fn needs_me(prs: &[PrSummary]) -> usize {
    prs.iter().filter(|p| group(p) == Group::NeedsReview).count()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteAction { Retry, SignIn }
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note { pub text: String, pub action: Option<NoteAction> }

/// The line above a list or a PR of an account that does not answer; `time` formats Unix ms.
pub fn note(account: &ForgeAccount, time: impl Fn(i64) -> String) -> Option<Note> {
    let host = host_of(&account.base_url);
    let (text, action) = match account.state {
        AccountState::Ok => return None,
        AccountState::Offline => (format!("{host} is offline."), Some(NoteAction::Retry)),
        AccountState::SignedOut => (format!("{host} does not accept the sign-in any more."), Some(NoteAction::SignIn)),
        AccountState::Limited => (format!("{host} asks to wait before the next request."), None),
        AccountState::Untrusted => (
            format!("This computer does not trust the certificate of {host}."), Some(NoteAction::Retry)),
    };
    let since = account.synced_at.map(|at| format!(" Showing data from {}.", time(at)));
    Some(Note { text: text + &since.unwrap_or_default(), action })
}

/// One repository on one host, and where it is in Mkrew.
pub struct RepoGroup<'a> {
    pub account_id: Ulid,
    pub path: &'a str,
    pub places: Vec<RepoRef>,
    pub prs: &'a [PrSummary],
}

pub fn by_repo(lists: &[PrList]) -> Vec<RepoGroup<'_>> {
    let mut out: Vec<RepoGroup<'_>> = Vec::new();
    for list in lists {
        match out.iter_mut().find(|g| g.account_id == list.account_id && g.path == list.path) {
            Some(group) => group.places.push(list.at.clone()),
            None => out.push(RepoGroup {
                account_id: list.account_id, path: &list.path,
                places: vec![list.at.clone()], prs: &list.prs,
            }),
        }
    }
    out
}

/// The workspace on screen, else the last used one, else the first.
pub fn pick_project<'a>(places: &'a [RepoRef], current: Option<Ulid>, used: &HashMap<Ulid, u64>) -> Option<&'a RepoRef> {
    if let Some(here) = places.iter().find(|p| Some(p.project_id) == current) {
        return Some(here);
    }
    // `max_by_key` takes the last of equals; reversed, the first place wins a tie.
    places.iter().rev().max_by_key(|p| used.get(&p.project_id).copied().unwrap_or(0))
}
```

- [ ] **Step 4: Run and commit**

Run: `cargo test -p mkrew-ui --lib -j 4 pr_view`
Expected: PASS.

```bash
git add crates/mkrew-ui/src/pr_view.rs crates/mkrew-ui/src/pr_view crates/mkrew-ui/src/lib.rs
git commit -m "feat(ui): rules of the pull request lists"
```

---

### Task 4: The PRs tab and connecting a host

**Files:**
- Create: `crates/mkrew-ui/src/pr_view/connect.rs`, `shell/pr.rs`, `shell/pr_list.rs`, `shell/pr_connect.rs`
- Modify: every place in `map-panes.md` sections 2, 4, 5 and 8 for a new `PanelTab`, `Command`, settings page and event branch; `crates/mkrew-core/src/settings.rs` (`RightPanelMode::PullRequests`); `icons.rs` with `git-pull-request.svg`, `git-pull-request-draft.svg` and `git-merge.svg` of Lucide; `theme.rs` for new sizes
- Test: `pr_view/connect.rs`, and the existing tests of keymap, palette, inspector and settings

**Interfaces:**
- Consumes: Task 3; `ForgeSetup`, `ForgeConnectParams`, `ForgeRemoveParams`, `ForgeRepo`, `ForgeLinkParams`.
- Produces:
  - `struct PrData { accounts: Vec<ForgeAccount>, lists: Vec<PrList>, repos: HashMap<Ulid, Vec<ForgeRepo>>, .. }` as `Shell.prs`
  - `Shell::refresh_pr_lists(&mut self, project: Option<Ulid>, refresh: bool, window, cx)`, `Shell::forge_event(&mut self, event: &Event, window, cx)`
  - `Shell::forge_request<T: DeserializeOwned + 'static>(&mut self, request: Request, done: impl FnOnce(&mut Shell, Result<T, String>, &mut Window, &mut Context<Shell>) + 'static, window, cx)`
  - `Shell::open_pr(&mut self, at: RepoRef, pr: PrRef, thread: Option<String>, window, cx)`: in this task it opens the web page; Task 5 replaces the body
  - `pr_list::pr_row(id: SharedString, pr: &PrSummary, kind: ForgeKind, selected: bool, now: i64, theme: &Theme) -> gpui::Stateful<gpui::Div>`
  - `Command::ShowPullRequests`, `Command::ConnectForge`

- [ ] **Step 1: Write the failing tests of the form**

```rust
#[test]
fn the_form_asks_for_an_address_and_one_way_to_sign_in() {
    let setup = ForgeSetup { keyring: true, gh_logins: vec!["lan".into()] };
    let mut form = ConnectForm::new(&setup, None);
    assert_eq!(form.kind, ForgeKind::Github);
    assert_eq!(form.sign_in, SignIn::Gh("lan".into()));
    assert_eq!(form.build().unwrap().gh_login.as_deref(), Some("lan"));
    form.set_kind(ForgeKind::Gitlab);
    assert_eq!(form.sign_in, SignIn::Token);
    assert_eq!(form.build().unwrap_err(), "Enter the address of the server.");
    form.address.insert("git.example.com");
    assert_eq!(form.build().unwrap_err(), "Enter a token.");
    form.token.insert(" secret-value\n");
    let sent = form.build().unwrap();
    assert_eq!(sent.base_url, "https://git.example.com");
    assert!(sent.token.is_some() && sent.gh_login.is_none());
    assert!(!format!("{form:?}").contains("secret-value"));
}

#[test]
fn a_failed_connect_keeps_the_text_and_runs_once() {
    let setup = ForgeSetup { keyring: true, gh_logins: vec![] };
    let mut form = ConnectForm::new(&setup, Some("git.example.com"));
    assert_eq!(form.kind, ForgeKind::Gitlab);
    form.token.insert("t");
    assert!(form.begin());
    assert!(!form.begin());
    form.failed("sign in to git.example.com again".into());
    assert_eq!((form.address.as_str(), form.token.as_str()), ("git.example.com", "t"));
    assert!(form.begin());
}

#[test]
fn without_a_keyring_only_gh_is_offered() {
    let form = ConnectForm::new(&ForgeSetup { keyring: false, gh_logins: vec![] }, None);
    assert_eq!(form.build().unwrap_err(), "This system has no keyring. Sign in with gh first.");
}
```

`ConnectForm::new(setup, host)`: `github.com` or no host gives GitHub, another host gives GitLab with the address filled in. `build()` trims the text and adds `https://` when no scheme is typed. `Debug` is written by hand and prints `***` for the token.

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-ui --lib -j 4 pr_view`
Expected: FAIL.

- [ ] **Step 3: Implement the data flow**

- After a connect of the socket: `forge.accounts`; with at least one account `forge.list { project_id: None, refresh: false }`. Without an account nothing else is asked.
- `forge.changed` without a PR: ask for the accounts, and for the lists from the cache. Events are coalesced: one request in flight, and one more after it when an event came meanwhile (the serial pattern of `load_e2e_runs`).
- Polling: `STATUS_TICK` gets a `prs_due` flag. Every 60 s, and only while the tab or the page is on screen in an active window, `refresh: true` goes out for the shown workspace, or for all on the page.
- `reset_connection_state` clears lists and accounts, and keeps text the user typed.
- `shown` in `redraw.rs` learns that a `ForgeChanged` redraws only when a PR view, a badge or a sidebar count is on screen.

- [ ] **Step 4: Draw the tab**

```
[ Filter pull requests            ] [refresh] [all workspaces]
( api ) ( web )                         repository chips, only with several
git.example.com is offline. Showing data from 14:20.   Retry
NEEDS MY REVIEW 2
  !12  Add retry to the order client            [check] 3
       minh · 2 h
MINE 1
OTHERS 4  >                              folded at first
```

- Rows are `list_row` in a `uniform_list` of two-line rows; the title is cut with an ellipsis and has a tooltip with the full title; a draft PR uses `opacity::DIMMED`.
- CI mark: icon and color, tooltip "Checks passed", "Checks failed", "Checks running". No mark for `CiState::None`. Open threads only when `Some(n)` and `n > 0`.
- Keys in the list: arrows and `j` `k` move, Enter opens, `/` goes to the filter, Escape clears it. The tab strip badge and the sidebar row show the "Needs my review" count, hidden at 0. `workspace_row` gets the number as a new field `reviews: usize` of `WorkspaceRow`.
- Empty states with `empty_state`: "Connect git.example.com to see its pull requests." with Connect (host of the picked remote); "This workspace has no remote on GitHub or GitLab."; "No open pull requests."; for a filter "Nothing matches."
- The chip row has a menu per repository: which remote and which account is used (`forge.link`, then show the answer; no event follows).

- [ ] **Step 5: Connect dialog and accounts in Settings**

- Dialog with `dialog_frame`, following `shell/db_connect.rs`: GitHub or GitLab as `segmented`; address (GitLab only); "Use gh sign-in" with one entry per login, or a masked token field; a line that names the needed scope (`repo`, `api`) and a link that opens the host's token page; `error_note`; Connect. The keyring sentence shows when there is none.
- In a machine window the dialog says: "The token is stored on <machine>, not on this computer."
- Settings, group Integrations, new page "Pull requests": one row per account (host, login, state with an icon and text, version), Sign in again, Remove, and "Connect a host". Remove calls `forge.remove` without `confirm`; when the answer is the "unsent comments" refusal, `window.prompt` shows that text with Delete and Cancel, then sends `confirm: true`.

- [ ] **Step 6: Run, look and commit**

Run: `cargo test -p mkrew-ui --lib -j 4`, clippy, fmt.
Then PR-01 and PR-02 of the spec in the sandbox (`start -Forge`), dark and light: `docs/screenshots/pr-tab-<theme>.png`, `pr-connect-<theme>.png`.

```bash
git add crates/mkrew-ui crates/mkrew-core docs/screenshots
git commit -m "feat(ui): pull requests tab and connecting a host"
```

---

### Task 5: The PR pane with Overview and Commits

**Files:**
- Create: `pr_view/pane.rs`, `shell/pr_pane.rs`
- Modify: `split.rs`, `tabs.rs`, and every file of the table "Every place that got a Finding arm" in `map-panes.md`, plus the two title chains without one (`shell/hosts.rs`, `shell/detached_render.rs`)

**Interfaces:**
- Consumes: Task 4; `PrDetail`, `PrReview`, `docs::Shown::from_text`, `preview::blocks`.
- Produces:
  - `Leaf::Pr { pr: PrRef, repo: String, id: Ulid }`, `PaneKey::Pr(Ulid)`; the workspace of the tab is the project of the `RepoRef`
  - `pane::{PrPane, Section, Target}`; `Shell.pr_panes: HashMap<Ulid, PrPaneUi>`
  - `Shell::open_pr` with its final body

- [ ] **Step 1: Write the failing tests**

```rust
// split.rs
#[test]
fn a_pr_leaf_is_read_back_and_never_as_another_kind() {
    let leaf = Leaf::Pr {
        pr: PrRef { account_id: Ulid::from_parts(1, 2), path: "acme/shop".into(), number: 12 },
        repo: String::new(), id: Ulid::from_parts(1, 3),
    };
    let json = serde_json::to_value(&leaf).unwrap();
    assert_eq!(serde_json::from_value::<Leaf>(json).unwrap(), leaf);
    assert_eq!(leaf.key(), PaneKey::Pr(Ulid::from_parts(1, 3)));
    assert!(leaf.has_key(&leaf.key()));
    let e2e = serde_json::json!({"e2e": "", "id": Ulid::from_parts(1, 3)});
    assert!(matches!(serde_json::from_value::<Leaf>(e2e).unwrap(), Leaf::E2e { .. }));
}

// pr_view/pane.rs
#[test]
fn an_answer_for_another_target_is_dropped() {
    let mut pane = PrPane::new(pr(12), RepoRef { project_id: Ulid::from_parts(1, 1), repo: String::new() });
    let first = pane.ask_files();
    pane.show(Target::Commit("c1".into()));
    let second = pane.ask_files();
    assert!(!pane.files_loaded(first, Ok(files(&["a.rs"]))));
    assert!(pane.files_loaded(second, Ok(files(&["b.rs"]))));
    assert_eq!(pane.files().unwrap()[0].path, "b.rs");
}

#[test]
fn a_reload_keeps_section_file_and_a_failed_one_keeps_the_data() {
    let mut pane = loaded_pane();
    pane.section = Section::Files;
    pane.select("b.rs");
    pane.detail_loaded(Err("git.example.com cannot be reached".into()));
    assert!(pane.detail().is_some());
    let serial = pane.ask_files();
    pane.files_loaded(serial, Ok(files(&["a.rs", "b.rs"])));
    assert_eq!((pane.section, pane.selected()), (Section::Files, Some("b.rs")));
    let serial = pane.ask_files();
    pane.files_loaded(serial, Ok(files(&["a.rs"])));
    assert_eq!(pane.selected(), Some("a.rs"));
}

#[test]
fn changes_since_the_last_review_need_a_moved_head() {
    let mut detail = detail(12);
    assert_eq!(since(&detail), Since::Hidden);
    detail.reviewed_head = Some(detail.summary.head.clone());
    assert_eq!(since(&detail), Since::Hidden);
    detail.reviewed_head = Some("old".into());
    assert_eq!(since(&detail), Since::Offer("old".into()));
}
```

`files(paths)`, `detail(number)`, `pr(number)` and `loaded_pane()` are small builders in the test module.

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-ui --lib -j 4 -- pr_view split`
Expected: FAIL.

- [ ] **Step 3: Implement the model**

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section { #[default] Overview, Files, Commits }

/// What the Files section compares.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Target { #[default] Whole, Since(String), Commit(String) }

impl Target {
    /// Comments and viewed marks exist for the whole PR only.
    pub fn takes_comments(&self) -> bool { *self == Target::Whole }
}

pub enum Since { Hidden, Offer(String) }
```

`PrPane` holds `at`, `pr`, `section`, `target`, `detail: Option<PrDetail>`, `detail_error`, `review: Option<PrReview>`, `files: Option<PrFiles>`, `files_error`, `selected: Option<String>`, and one serial per kind of request. `show(target)` clears the files and raises the serial. The refusal "The branch was rewritten since your last review." turns the button "Changes since my last review" into a disabled one with that text as its reason.

- [ ] **Step 4: Open, restore and refresh**

- `open_pr` looks through the leaves of the workspace for the same `PrRef`; found, `show_pane_in_workspace`; else `place_leaf` as a new tab. A thread id selects Files and that thread, or Overview for a general one.
- `sync_panes` gets `sync_prs`, following `sync_e2es`: state is made for each leaf, and loaded when it is on screen. A restored leaf of an account that is gone shows "This account is not connected any more." with Connect.
- Load: `forge.pr { refresh: false }` first, drawn at once, then `refresh: true`; then `forge.review`. `forge.changed` for this PR asks from the cache. The 60 s poll covers PR panes on screen.
- While the pane has the focus in an active window the UI sends `forge.viewing` with its PR, else `None`; only changes are sent, and it is sent again after a reconnect.

- [ ] **Step 5: Draw**

```
!12 Add retry to the order client                 [Checkout] [Merge v] [open]
minh · retry -> main · 2 h · Checks passed
Overview   Files 7   Commits 3
----------------------------------------------------------------
 description (Markdown)
 REVIEWERS   minh  Approved      lan  Waiting
 CHECKS      build Passed        test Failed  open
 CONVERSATION
   card per general comment and thread, system notes as one muted line
----------------------------------------------------------------
 2 drafts, not sent                                [Submit review]
```

- Overview scrolls as one column with `FINDING_MAX_WIDTH` as the model for a new token `PR_TEXT_WIDTH`.
- Markdown is parsed off the UI thread and kept per comment id and body, so a refresh does not parse again. Relative links do nothing except on `http(s)` pages of the host: resolve them against the PR's web address.
- Checkout, Merge and Submit are disabled in this task with the tooltip "Not available yet."; Tasks 9 and 10 replace that.
- Under `PR_NARROW_WIDTH` (new token) the header buttons become icons with tooltips, and the branch line is cut.
- Commits: rows with title, short id, author, age. A click shows `Target::Commit` in Files, with a line "Changes of <title>" and "Show all changes".

- [ ] **Step 6: Run, look and commit**

Run: `cargo test -p mkrew-ui --lib -j 4`, clippy, fmt.
Screenshots `pr-overview-<theme>.png`, and one of a narrow pane with PR 16.

```bash
git add crates/mkrew-ui docs/screenshots
git commit -m "feat(ui): pull request pane with overview and commits"
```

---

### Task 6: Files, diff and viewed marks

**Files:**
- Create: `shell/pr_files.rs`
- Modify: `pr_view/pane.rs`, `shell/git_diff.rs` (make `unified_line`, `split_half`, `unwrapped_width` and the row parts `pub(crate)`; no copy of them), `keymap.rs` (`PR_CONTEXT = "PullRequest"`), `palette.rs`, `shell/sessions.rs`

**Interfaces:**
- Consumes: `git_view::Shown::new`, `Shown::list_len`, `hunk_row`; `diff_mode` and `diff_wrap` of `Shell`; `forge.files`, `forge.diff`, `forge.set_viewed`.
- Produces: `pane::TreeRow { Folder { path: String, name: String, depth: usize, open: bool }, File { index: usize, name: String, depth: usize } }`, `pane::tree(files: &[ChangedFile], closed: &HashSet<String>) -> Vec<TreeRow>`; `PrPane::step_file`, `PrPane::step_hunk`; `ViewedQueue`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn folders_with_one_child_are_one_row() {
    let files = changed(&["src/db/a.rs", "src/db/b.rs", "docs/x/y/z.md", "Cargo.toml"]);
    let names: Vec<(String, usize)> = tree(&files, &HashSet::new()).iter().map(TreeRow::label).collect();
    assert_eq!(names, [
        ("docs/x/y".into(), 0), ("z.md".into(), 1), ("src/db".into(), 0),
        ("a.rs".into(), 1), ("b.rs".into(), 1), ("Cargo.toml".into(), 0)]);
    let closed = HashSet::from(["src/db".to_owned()]);
    assert_eq!(tree(&files, &closed).len(), 4);
}

#[test]
fn quick_viewed_toggles_are_sent_one_after_another() {
    let mut queue = ViewedQueue::default();
    assert_eq!(queue.toggle("a.rs", true), Some(("a.rs".into(), true)));
    assert_eq!(queue.toggle("a.rs", false), None);
    assert_eq!(queue.toggle("a.rs", true), None);
    assert_eq!(queue.toggle("a.rs", false), None);
    // Only the last wish follows, and the box shows it at once.
    assert!(!queue.shown("a.rs", true));
    assert_eq!(queue.answered("a.rs", Ok(())), Some(("a.rs".into(), false)));
    assert_eq!(queue.answered("a.rs", Ok(())), None);
}

#[test]
fn a_refused_toggle_goes_back() {
    let mut queue = ViewedQueue::default();
    queue.toggle("a.rs", true);
    assert_eq!(queue.answered("a.rs", Err(())), None);
    assert!(!queue.shown("a.rs", false));
}
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-ui --lib -j 4 pr_view`
Expected: FAIL.

- [ ] **Step 3: Implement**

- `forge.files` gives the tree at once; `forge.diff` loads the selected file only. `Shown::new` runs on the background executor. Keep the last 8 diffs of a pane, keyed by target, head and path.
- The first load can take long (a fetch): after 300 ms show "Getting the commits..." with `loading_dots`. An error shows its text and Retry.
- `too_large` shows "This file is too large to show." and "Open in browser"; `binary` shows "Binary file."
- Tree on the left with a resize grip; each file has the change chip, counts, the viewed box and the number of open threads. Under `PR_NARROW_WIDTH` the tree is a `dropdown_trigger` with the same rows in a menu, plus Previous and Next.
- The diff uses gpui `list(ListState, ..)`, as `git_diff_lines` does, with its own `DiffViewState`. A viewed file is collapsed as in the Diff pane.
- Keys in `PR_CONTEXT`: `n` and `p` next and previous hunk, then file; `v` viewed and next file; `d` Unified or Split; `w` wrap. The commands are new (`PrNextHunk`, ...), listed in the palette under "Pull request: ...".

- [ ] **Step 4: Run, look and commit**

Run: `cargo test -p mkrew-ui --lib -j 4`, clippy, fmt.
Screenshots `pr-files-<theme>.png` in Unified and Split, and PR 16 with its tree open: scrolling the tree and the diff stays smooth.

```bash
git add crates/mkrew-ui docs/screenshots
git commit -m "feat(ui): files and diff of a pull request"
```

---

### Task 7: Threads in the diff, reply and resolve

**Files:**
- Create: `pr_view/rows.rs`, `shell/pr_threads.rs`
- Modify: `shell/pr_files.rs`, `shell/pr_pane.rs`

**Interfaces:**
- Consumes: `git_view::{Shown, DiffRow, SplitRow}`, `PrThread`, `PrDraft`, `LineRef`, `DiffMode` of `mkrew_core::settings`.
- Produces:
  - `rows::Inline { Thread(String), Draft(Ulid), Compose }`, `rows::Row { Outdated(Inline), Diff(usize), Inline(Inline) }`
  - `rows::layout(shown: &Shown, mode: DiffMode, path: &str, threads: &[PrThread], drafts: &[PrDraft], compose: Option<LineRef>) -> Vec<Row>`
  - `rows::row_of(shown: &Shown, line: LineRef) -> Option<usize>` (index into `Shown::rows`)
  - `rows::next_open(rows: &[Row], threads: &[PrThread], from: usize, back: bool) -> Option<usize>`

- [ ] **Step 1: Write the failing tests**

```rust
/// Lines: context 1/1, removed 2, added 2, added 3, context 3/4.
fn shown() -> Shown {
    let line = |kind, old_line, new_line| DiffLine {
        kind, text: "x".into(), old_line, new_line, no_newline: false, crlf: false,
    };
    use DiffLineKind::{Add, Context, Del};
    Shown::new(FileDiff {
        path: "a.rs".into(), old_path: None, binary: false, too_large: false, added: 2, removed: 1,
        hunks: vec![Hunk { old_start: 1, old_lines: 3, new_start: 1, new_lines: 4, header: String::new(),
            lines: vec![line(Context, Some(1), Some(1)), line(Del, Some(2), None), line(Add, None, Some(2)),
                line(Add, None, Some(3)), line(Context, Some(3), Some(4))] }],
    })
}
fn old(n: u32) -> LineRef { LineRef { old: Some(n), new: None } }
fn new(n: u32) -> LineRef { LineRef { old: None, new: Some(n) } }

#[test]
fn a_line_is_found_by_the_number_on_its_side() {
    let shown = shown();
    let text = |line| match &shown.rows[row_of(&shown, line).unwrap()] {
        DiffRow::Line(l) => (l.old_line, l.new_line),
        other => panic!("{other:?}"),
    };
    assert_eq!(text(old(2)), (Some(2), None));
    assert_eq!(text(new(2)), (None, Some(2)));
    // A host names an unchanged line by one number only.
    assert_eq!(text(new(4)), (Some(3), Some(4)));
    assert_eq!(row_of(&shown, new(9)), None);
}

#[test]
fn cards_stand_under_the_last_line_in_both_layouts() {
    let shown = shown();
    let threads = [thread("t1", "a.rs", new(2), new(3)), thread("t2", "a.rs", old(2), old(2)),
        thread("other", "b.rs", new(2), new(2))];
    for mode in [DiffMode::Unified, DiffMode::Split] {
        let rows = layout(&shown, mode, "a.rs", &threads, &[], Some(new(4)));
        let cards: Vec<&Row> = rows.iter().filter(|r| !matches!(r, Row::Diff(_))).collect();
        assert_eq!(cards, [&Row::Inline(Inline::Thread("t2".into())),
            &Row::Inline(Inline::Thread("t1".into())), &Row::Inline(Inline::Compose)], "{mode:?}");
        let diff = rows.iter().filter(|r| matches!(r, Row::Diff(_))).count();
        assert_eq!(diff, shown.list_len(mode));
    }
}

#[test]
fn a_card_without_its_line_goes_to_the_top_and_none_is_lost() {
    let mut gone = thread("gone", "a.rs", new(9), new(9));
    let rows = layout(&shown(), DiffMode::Unified, "a.rs", std::slice::from_ref(&gone), &[], None);
    assert_eq!(rows[0], Row::Outdated(Inline::Thread("gone".into())));
    gone.outdated = true;
    gone.anchor.as_mut().unwrap().end = new(2);
    let rows = layout(&shown(), DiffMode::Unified, "a.rs", &[gone], &[], None);
    assert_eq!(rows[0], Row::Outdated(Inline::Thread("gone".into())));
}
```

`thread(id, path, start, end)` builds a `PrThread` with an anchor on `path` for both paths.

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-ui --lib -j 4 pr_view::rows`
Expected: FAIL.

- [ ] **Step 3: Implement**

```rust
pub fn row_of(shown: &Shown, line: LineRef) -> Option<usize> {
    shown.rows.iter().position(|row| match row {
        DiffRow::Line(l) => match line.side() {
            DiffSide::New => l.new_line == line.new,
            DiffSide::Old => l.old_line.is_some() && l.old_line == line.old,
        },
        _ => false,
    })
}

/// The list row that draws `row` of [`Shown::rows`].
fn list_row(shown: &Shown, mode: DiffMode, row: usize) -> Option<usize> {
    match mode {
        DiffMode::Unified => Some(row),
        DiffMode::Split => shown.split.iter().position(|split| match *split {
            SplitRow::Span(at) | SplitRow::Same(at) => at == row,
            SplitRow::Change { old, new } => old == Some(row) || new == Some(row),
        }),
    }
}

pub fn layout(shown: &Shown, mode: DiffMode, path: &str, threads: &[PrThread], drafts: &[PrDraft],
    compose: Option<LineRef>) -> Vec<Row> {
    let on_path = |a: &PrAnchor| a.new_path == path || a.old_path == path;
    let place = |end: LineRef| row_of(shown, end).and_then(|row| list_row(shown, mode, row));
    let mut top = Vec::new();
    let mut under: HashMap<usize, Vec<Inline>> = HashMap::new();
    let mut put = |card: Inline, at: Option<usize>| match at {
        Some(at) => under.entry(at).or_default().push(card),
        None => top.push(Row::Outdated(card)),
    };
    for thread in threads {
        if let Some(anchor) = thread.anchor.as_ref().filter(|a| on_path(a)) {
            put(Inline::Thread(thread.id.clone()), place(anchor.end).filter(|_| !thread.outdated));
        }
    }
    for draft in drafts {
        if let Some(anchor) = draft.anchor.as_ref().filter(|a| on_path(a)) {
            put(Inline::Draft(draft.id), place(anchor.end).filter(|_| !draft.outdated));
        }
    }
    if let Some(line) = compose {
        put(Inline::Compose, place(line));
    }
    let mut rows = top;
    for at in 0..shown.list_len(mode) {
        rows.push(Row::Diff(at));
        rows.extend(under.remove(&at).into_iter().flatten().map(Row::Inline));
    }
    rows
}
```

- The `ListState` is spliced when the rows change, and only the changed card is measured again while the user types (`remeasure_items`). The scroll position stays on the same diff row.
- Thread card: solid border, author, age, Markdown body, the comments under each other, Reply, Resolve or Reopen (only when `resolvable`), "Open in browser". A resolved thread is one line: "Resolved · minh · <first words>", a click unfolds it. An outdated one shows its quoted path and line.
- Reply opens a field in the card. The button is disabled while the request runs; after an error the text stays and the error shows in the card. After "The connection was cut..." the button reads "Send again" and needs a second press on a prompt: "The reply may already be there. Send it again?"
- General comments of the Overview use the same card. Offline, limited and signed-out states disable the writes with the note of Task 3 as the reason.
- Keys: `]` and `[` go to the next and previous open thread, over file borders.

Test for the double press: `ReplyBox::begin()` returns false while busy, as in Task 4, and `failed` keeps the text.

- [ ] **Step 4: Run, look and commit**

Run: `cargo test -p mkrew-ui --lib -j 4`, clippy, fmt. Screenshots `pr-threads-<theme>.png` in both layouts.

```bash
git add crates/mkrew-ui docs/screenshots
git commit -m "feat(ui): review threads inside the diff"
```

---

### Task 8: Writing comments and drafts

**Files:**
- Create: `pr_view/draft.rs`
- Modify: `pr_view/rows.rs`, `shell/pr_threads.rs`, `shell/pr_files.rs`, `shell/pr.rs`, `shell/connection.rs`

**Interfaces:**
- Consumes: `mkrew_core::forge::quote_of(diff, start, end) -> Option<String>`; `text_box::TextBox`; `forge.draft_save`, `forge.draft_remove`, `forge.comment`.
- Produces: `rows::Pick { pub start: LineRef, pub end: LineRef }`, `rows::pick(diff: &FileDiff, now: Option<Pick>, line: LineRef, extend: bool) -> Pick`; `draft::DraftBox`, `draft::Save`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn a_range_stays_on_one_side_and_in_one_hunk() {
    let diff = shown().diff;
    let first = pick(&diff, None, new(2), false);
    assert_eq!(first, Pick { start: new(2), end: new(2) });
    assert_eq!(pick(&diff, Some(first), new(3), true), Pick { start: new(2), end: new(3) });
    // Upwards too.
    let last = pick(&diff, None, new(3), false);
    assert_eq!(pick(&diff, Some(last), new(2), true), Pick { start: new(2), end: new(3) });
    // Another side starts a new pick.
    assert_eq!(pick(&diff, Some(first), old(2), true), Pick { start: old(2), end: old(2) });
}

fn typed(text: &str) -> DraftBox {
    let mut field = DraftBox::new(empty_draft());
    field.set(text);
    field
}

#[test]
fn typing_is_saved_once_at_a_time_and_ends_with_the_last_text() {
    let mut field = typed("a");
    let Some(Save::Put(first)) = field.due() else { panic!() };
    assert_eq!((first.body.as_str(), first.finished), ("a", false));
    field.set("ab");
    assert_eq!(field.due(), None);
    field.answered(Ok(first));
    let Some(Save::Put(second)) = field.due() else { panic!() };
    assert_eq!(second.body, "ab");
    field.answered(Ok(second));
    assert_eq!(field.due(), None);
}

#[test]
fn a_refused_save_keeps_the_text_and_is_tried_after_the_next_edit() {
    let mut field = typed("a");
    field.due();
    field.answered(Err("this review is being sent; wait until Mkrew has checked what arrived".into()));
    assert_eq!(field.text(), "a");
    assert!(field.error().unwrap().starts_with("this review is being sent"));
    assert_eq!(field.due(), None);
    field.set("ab");
    assert!(field.due().is_some());
}

#[test]
fn a_lost_connection_saves_again() {
    let mut field = typed("a");
    field.due();
    field.reconnected();
    assert!(field.due().is_some());
}

#[test]
fn an_answer_never_changes_the_typed_text_but_brings_the_new_place() {
    let mut field = typed("a");
    let Some(Save::Put(mut sent)) = field.due() else { panic!() };
    field.set("abc");
    sent.outdated = true;
    field.answered(Ok(sent));
    assert_eq!(field.text(), "abc");
    assert!(field.draft().outdated);
}

#[test]
fn an_emptied_draft_is_removed_and_blank_text_never_saved() {
    assert_eq!(typed("  ").due(), None);
    let mut field = typed("a");
    let Some(Save::Put(sent)) = field.due() else { panic!() };
    field.answered(Ok(sent.clone()));
    field.set("");
    assert_eq!(field.due(), Some(Save::Remove(sent.id)));
}
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-ui --lib -j 4 pr_view`
Expected: FAIL.

- [ ] **Step 3: Implement**

```rust
pub fn pick(diff: &FileDiff, now: Option<Pick>, line: LineRef, extend: bool) -> Pick {
    let alone = Pick { start: line, end: line };
    let Some(now) = now.filter(|p| extend && p.start.side() == line.side()) else { return alone };
    let (start, end) = if line.number() < now.start.number() { (line, now.end) } else { (now.start, line) };
    // `None` = not in one hunk.
    if quote_of(diff, start, end).is_some() { Pick { start, end } } else { alone }
}
```

A click passes both numbers of an unchanged line, as the diff has them, so `quote_of` finds it.

`DraftBox` holds the `PrDraft`, a `TextBox`, `saved: Option<String>` (the text the daemon has), `in_flight: Option<String>`, `refused: Option<(String, String)>` (text and reason). Rules:
- `due()` gives a save when the text differs from `saved`, nothing is in flight, and the text is not the refused one.
- `answered(Ok(draft))` takes anchor, quote, head, hash, `outdated`; never the body.
- `reconnected()` forgets `in_flight` and `refused`.
- `finish()` gives the save with `finished: true`; the field closes only after a good answer.

Shell side:
- The field saves 500 ms after the last edit, and at once when it loses the focus, the pane closes, or the app quits (follow `flush_meeting_notes`).
- `DraftBox`es live in `PrData`, keyed by PR and draft id, not in the pane, so closing the pane or a reload cannot drop one that is not saved.
- `Escape` closes the field and keeps the unfinished draft, which then shows as a card "Not finished" with Continue and Discard. Discard asks first when there are more than 40 characters.
- **Add to review** is `Ctrl+Enter`. **Send now** sends `forge.comment` with the head on screen and removes the draft after success. After a cut the reply rule of Task 7 applies.
- An outdated draft shows its quote and three ways out: "Place on a line" (then click a line), "Make a general comment" (path, lines and quote go into the text), "Discard".
- A click on a line picks it, `Shift`+click extends, `c` opens the field for the pick, and the `+` in the gutter opens it at once. Both sides can be picked. Picking is off where `Target::takes_comments()` is false, with the hint "Show all changes to comment."
- While the review is `sending` or `unknown`, fields are read-only with the reason.

- [ ] **Step 4: Run, look and commit**

Run: `cargo test -p mkrew-ui --lib -j 4`, clippy, fmt.
PR-03 in the sandbox: comment on an added and on a removed line, type half a comment, restart daemon and UI, all three are there. `smoke.ps1 forge -Do push` with an open field (PR-06): the text stays. Screenshots `pr-draft-<theme>.png`.

```bash
git add crates/mkrew-ui docs/screenshots
git commit -m "feat(ui): write review comments and keep them as drafts"
```

---

### Task 9: Submitting a review

**Files:**
- Create: `pr_view/submit.rs`, `shell/pr_dialogs.rs`
- Modify: `shell/pr_pane.rs`, `shell/focus.rs` (`modal_open`), `shell/space_render.rs`, `keymap.rs`

**Interfaces:**
- Consumes: `PrReview`, `PrLimits`, `SendState`, `Verdict`; `forge.review`, `forge.review_set`, `forge.submit`, `forge.unlock`.
- Produces: `submit::blocked(review: &PrReview, limits: &PrLimits, verdict: Verdict, summary: &str, down: Option<&str>) -> Option<String>`, `submit::web_drafts(count: Option<u32>) -> Option<String>`, `submit::footer(review: &PrReview) -> String`, `submit::SubmitDialog`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn what_blocks_a_submit() {
    let limits = PrLimits { approve: Some("You already approved it.".into()), ..PrLimits::default() };
    let review = |change: &dyn Fn(&mut PrReview)| { let mut r = review_with(1); change(&mut r); r };
    let ask = |r: &PrReview, verdict, summary| blocked(r, &limits, verdict, summary, None);
    let plain = review(&|_| ());
    assert_eq!(ask(&plain, Verdict::Comment, ""), None);
    assert_eq!(ask(&plain, Verdict::Approve, "").as_deref(), Some("You already approved it."));
    assert_eq!(blocked(&plain, &limits, Verdict::Comment, "", Some("git.example.com is offline.")).as_deref(),
        Some("git.example.com is offline."));
    assert_eq!(ask(&review(&|r| r.drafts[0].finished = false), Verdict::Comment, "").as_deref(),
        Some("1 comment is not finished. Add it to the review or discard it."));
    assert_eq!(ask(&review(&|r| r.drafts[0].outdated = true), Verdict::Comment, "").as_deref(),
        Some("The lines of 1 comment moved away. Move, change or discard it."));
    assert_eq!(ask(&review(&|r| r.drafts.clear()), Verdict::Comment, " ").as_deref(),
        Some("Write a summary first."));
    assert_eq!(ask(&review(&|r| r.state = SendState::Sending), Verdict::Comment, "").as_deref(),
        Some("This review is being sent."));
}

#[test]
fn an_unknown_or_partial_review_can_always_be_tried() {
    let mut review = review_with(1);
    review.drafts[0].outdated = true;
    review.state = SendState::Unknown;
    assert_eq!(blocked(&review, &PrLimits::default(), Verdict::Comment, "", None), None);
    let mut review = review_with(0);
    review.state = SendState::Partial;
    assert_eq!(blocked(&review, &PrLimits::default(), Verdict::Comment, "", None), None);
}

#[test]
fn a_host_that_needs_a_summary_says_so() {
    let limits = PrLimits { summary_for: vec![Verdict::RequestChanges], ..PrLimits::default() };
    assert!(blocked(&review_with(2), &limits, Verdict::RequestChanges, "", None).is_some());
    assert!(blocked(&review_with(2), &limits, Verdict::RequestChanges, "Please split it", None).is_none());
}

#[test]
fn pending_comments_of_the_web_are_named() {
    assert_eq!(web_drafts(Some(0)), None);
    assert_eq!(web_drafts(Some(2)).unwrap(), "2 pending comments on GitLab will be published too. Some may be from an earlier try.");
    assert_eq!(web_drafts(None).unwrap(), "Mkrew could not check for pending comments on the host.");
}
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-ui --lib -j 4 pr_view::submit`
Expected: FAIL.

- [ ] **Step 3: Implement**

```rust
pub fn blocked(review: &PrReview, limits: &PrLimits, verdict: Verdict, summary: &str, down: Option<&str>) -> Option<String> {
    if let Some(down) = down {
        return Some(down.to_owned());
    }
    match review.state {
        SendState::Sending => return Some("This review is being sent.".into()),
        // The daemon first asks the host what arrived.
        SendState::Unknown => return None,
        SendState::Draft | SendState::Partial => {}
    }
    let count = |test: fn(&PrDraft) -> bool| review.drafts.iter().filter(|d| test(d)).count();
    match count(|d| !d.finished) {
        0 => {}
        1 => return Some("1 comment is not finished. Add it to the review or discard it.".into()),
        n => return Some(format!("{n} comments are not finished. Add them to the review or discard them.")),
    }
    match count(|d| d.outdated) {
        0 => {}
        1 => return Some("The lines of 1 comment moved away. Move, change or discard it.".into()),
        n => return Some(format!("The lines of {n} comments moved away. Move, change or discard them.")),
    }
    let refused = match verdict {
        Verdict::Approve => &limits.approve,
        Verdict::RequestChanges => &limits.request_changes,
        Verdict::Comment => &None,
    };
    if let Some(reason) = refused {
        return Some(reason.clone());
    }
    let nothing = verdict == Verdict::Comment && review.drafts.is_empty() && review.state != SendState::Partial;
    (summary.trim().is_empty() && (nothing || limits.summary_for.contains(&verdict)))
        .then(|| "Write a summary first.".into())
}
```

If a partial review needs a summary on GitHub, the daemon says so; the dialog shows its text.

Dialog:
- Opening asks `forge.review` again and disables Submit until it answers, so the number of web drafts is the shown one. `ForgeSubmitParams.other_drafts` is exactly that number; with `None` it is 0 and the sentence of `web_drafts(None)` shows.
- Content: number of comments with a list of files; the summary (`TextBox`, Markdown hint); Comment, Approve, Request changes, each disabled with its reason under it; the web-draft sentence as a warning; Submit with `Ctrl+Enter`.
- Summary and verdict are saved with `forge.review_set` with the rules of `DraftBox` (500 ms, one at a time, a refusal keeps the text), and flushed before the submit.
- One press sends one request; the dialog stays open and busy until the answer. `forge.submit` answers an empty review: close, toast "Review sent". Else show `message`.
- "the pull request has new commits": the dialog loads the PR and its files, says "New commits arrived. Your comments were placed again.", and needs a new press.
- `unknown`: text "Mkrew does not know whether everything arrived.", button "Check and finish", and **Unlock** with a prompt: "Look at the page first. Comments that arrived will be posted a second time when you submit again."
- `partial`: "Comments sent. <verdict> failed: <reason>" with Retry and the choice of another verdict.

Footer: `footer` gives "2 comments, not sent", "Sending...", "Not sure what arrived", "Comments sent, verdict missing", or "No comments yet"; the button opens the dialog.

- [ ] **Step 4: Run, look and commit**

Run: `cargo test -p mkrew-ui --lib -j 4`, clippy, fmt.
PR-04 and PR-05 in the sandbox on both hosts. Screenshots `pr-submit-<theme>.png` with a disabled verdict and its reason.

```bash
git add crates/mkrew-ui docs/screenshots
git commit -m "feat(ui): submit a review"
```

---

### Task 10: Merge and Checkout

**Files:**
- Modify: `pr_view/submit.rs`, `shell/pr_dialogs.rs`, `shell/pr_pane.rs`

**Interfaces:**
- Consumes: `forge.merge`, `forge.checkout` (answers a `Task`), the existing removal of a task's worktree.
- Produces: `submit::MergeDialog { pub method: MergeMethod, pub delete_branch: bool, .. }`, `submit::merge_warning(review: Option<&PrReview>) -> Option<String>`

- [ ] **Step 1: Write the failing tests**

```rust
#[test]
fn a_merge_warns_about_a_review_that_is_not_sent() {
    assert_eq!(merge_warning(None), None);
    assert_eq!(merge_warning(Some(&review_with(0))), None);
    assert_eq!(merge_warning(Some(&review_with(2))).unwrap(), "Your review with 2 comments is not sent.");
    let mut unknown = review_with(1);
    unknown.state = SendState::Unknown;
    assert_eq!(merge_warning(Some(&unknown)).unwrap(), "Mkrew does not know whether your review arrived.");
}

#[test]
fn a_merge_is_sent_once_with_the_head_on_screen() {
    let limits = PrLimits { merge_methods: vec![MergeMethod::Squash], delete_branch: true, ..PrLimits::default() };
    let mut dialog = MergeDialog::new("h1".into(), &limits).unwrap();
    assert_eq!((dialog.method, dialog.delete_branch), (MergeMethod::Squash, true));
    let sent = dialog.begin(&pr(12)).unwrap();
    assert_eq!(sent.head, "h1");
    assert!(dialog.begin(&pr(12)).is_none());
    dialog.failed("It needs more approvals.".into());
    assert!(dialog.begin(&pr(12)).is_some());
}
```

- [ ] **Step 2: Run them, then implement**

- Merge is disabled with `limits.merge` as its tooltip. The dialog names title, source and target branch, the methods the host allows (none shown when there is one), "Delete the source branch", and the warning. The button uses the danger look only when a branch is deleted.
- An answer "has new commits" closes the dialog and shows the reason in the pane: the user has not seen that head. After "The connection was cut..." the pane reloads the PR and shows the text; the dialog does not send again.
- After a merge: state "Merged" in the header, the write actions disabled with "This pull request is merged."
- Checkout: disabled for a child repository with "Checkout works for the repository of the workspace folder only." While it runs the button shows progress. The answer opens the task's worktree as the Board does for a task. With `checkout_task` set, the button reads "Open worktree". When the worktree's HEAD is behind the PR, the Overview says "The checkout is at an older commit."
- A closed or merged PR with a checkout task shows "Remove the worktree" in the Overview, which runs the existing removal with its own questions.

- [ ] **Step 3: Run, look and commit**

Run: `cargo test -p mkrew-ui --lib -j 4`, clippy, fmt.
PR-07 (17, then `forge -Do allow-merge`) and PR-08. Screenshots `pr-merge-<theme>.png`.

```bash
git add crates/mkrew-ui docs/screenshots
git commit -m "feat(ui): merge and check out a pull request"
```

---

### Task 11: All pull requests, links and notices

**Files:**
- Create: `shell/pr_page.rs`
- Modify: `board.rs` (`View::PullRequests`), `shell/chrome.rs`, `shell/workspace.rs`, `launch.rs`, `main.rs`, `desktop.rs`, `desktop/win32.rs`, `desktop/none.rs`, `shell/attention.rs`, `shell/connection.rs`, `machine_notify.rs`

**Interfaces:**
- Consumes: `list::{by_repo, pick_project, grouped}`, `parse_pr_link`, `Event::ForgeClicked`.
- Produces: `launch::Jump { Session { session: Ulid, project: Ulid }, Pr(PrLink) }`, which replaces `Option<(Ulid, Ulid)>` in all five places listed in `map-panes.md` section 5; `Shell::jump_to_pr(&mut self, link: PrLink, window, cx)`

- [ ] **Step 1: Write the failing tests**

```rust
// launch.rs
#[test]
fn a_pr_link_opens_that_pr() {
    let link = PrLink { project: Ulid::from_parts(1, 1), pr: Some(pr_ref(12)), thread: Some("d1".into()) };
    let got = parse(&[pr_link(&link)]);
    assert_eq!(got, Launch::Local { jump: Some(Jump::Pr(link)) });
}

// desktop/win32.rs
#[test]
fn a_jump_survives_the_message_between_two_processes() {
    for jump in [Jump::Session { session: Ulid::from_parts(1, 1), project: Ulid::from_parts(1, 2) },
        Jump::Pr(PrLink { project: Ulid::from_parts(1, 1), pr: Some(pr_ref(12)), thread: None })] {
        assert_eq!(decode_jump(&encode_jump(&jump)), Some(jump));
    }
    assert_eq!(decode_jump(b"mkrew://pr?project=x"), None);
    assert_eq!(decode_jump(&[0xff; 8]), None);
}
```

- [ ] **Step 2: Implement**

- `encode_jump` writes the link text (`session_link` or `pr_link`) as UTF-8, at most 4 KB; `decode_jump` parses it with the same strict parsers. A message is untrusted: it can only open a view.
- `jump_to_pr`: before the first listing it waits in `pending_jump`. An unknown project or account opens the page and shows one toast. Without a PR it opens the page.
- `Event::ForgeClicked` runs the same function.
- The page: **Needs my review**, **Mine**, **All** as `segmented`, the filter, then one block per repository (`by_repo`) with host and path as its head. Rows are `pr_row`. A click picks the workspace with `pick_project`, opens it with `in_workspace`, then `open_pr`. `Shell.workspace_used` is raised in `activate_workspace`.
- The title bar icon of the page shows only when an account is connected. Empty states: no account (with Connect), nothing in this group.
- `Ctrl+Shift+9` opens the tab; with the tab on screen it opens the page; on the page it goes back.

- [ ] **Step 3: Run, look and commit**

Run: `cargo test -p mkrew-ui --lib -j 4`, clippy, fmt.
PR-09 over both hosts. Start the sandbox exe with a PR link while it runs: the pane opens in the running window. Screenshots `pr-page-<theme>.png`.

```bash
git add crates/mkrew-ui docs/screenshots
git commit -m "feat(ui): page of all pull requests, links and notices open a pull request"
```

---

### Task 12: Look, keyboard and speed

**Files:**
- Modify: the `shell/pr*.rs` files, `theme.rs`

- [ ] **Step 1: Walk through every case** PR-01 to PR-10 of the spec in the sandbox, dark and light, at 1400x860 and with a pane of 420 px. Write each finding down, fix it, and take the screenshot again.
- [ ] **Step 2: Keyboard only:** open the tab, open a PR, read two files, comment, submit, close. Every step works without the mouse, and the focus ring is always visible.
- [ ] **Step 3: Speed:** PR 16. Log the time of `layout`, `tree` and one frame in a release build; no frame over 16 ms while scrolling. Fix by computing off the frame, not by hiding rows.
- [ ] **Step 4: Checks of the skill** `mkrew-ui-design`: no hex colors or raw pixels outside `theme.rs`, none of the forbidden calls. Dispatch `ui-reviewer` if it exists, else a `reviewer` with the skill's list.
- [ ] **Step 5: Commit** `fix(ui): polish of the pull request views`.

---

### Task 13: Documents and full verification

**Files:**
- Modify: `docs/SPEC.md` (§13 shortcuts, §14 status colors for CI and reviews, §20R: the UI part and `forge.viewing`), ADR 0139, the design spec, `docs/PROGRESS.md`, `docs/HUMAN_CHECKS.md`

- [ ] **Step 1: Write the documents.** The design spec gets the "Planning amendments" of this plan, the status "implemented", and section 12 without its outdated last sentence. HUMAN_CHECKS keeps the open GitLab items and gets one "check visually" line per new view.
- [ ] **Step 2: Release gate.** HUMAN_CHECKS says plainly: no release that contains this UI before the GitLab probe (`.superpowers/sdd/2026-12-26-pull-requests-engine/probe-gitlab.py`), the certificate check over the VPN, and one full review on a test MR, including "Request changes" by a user who is not a reviewer.
- [ ] **Step 3: Merge master into the branch,** take the next free protocol number, and verify everything:

Run: `cargo build -p mkrew-cli -p mkrew-fakeagent --bins -j 4 && sh scripts/verify.sh`
Expected: PASS. On `LNK1102` or os error 1455: `cargo test --workspace -j 2`.

Run: `git diff master... | grep -nEi 'glpat|ghp_|github_pat' | grep -v 'glpat-abc'`
Expected: no output.

- [ ] **Step 4: Commit** `docs(spec): pull requests UI`.
