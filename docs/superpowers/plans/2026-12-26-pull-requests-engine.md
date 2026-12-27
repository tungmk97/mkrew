# Pull Requests Engine Implementation Plan (phase 1, plan A)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The daemon connects to GitHub and GitLab, serves PR lists, PR details, diffs and review drafts over the socket, and sends reviews, merges and checkouts without ever posting twice.

**Architecture:** `mkrew-protocol::forge` holds the wire types, `mkrew-core::forge` the pure rules (remote URLs, re-anchoring, what needs the user).
`mkrew-daemon::forge` holds one blocking client per host behind the trait `Forge`, the account hub, the background refresh and the submit state machine.
Diffs come from local git after a fetch into `refs/mkrew/pr/`.

**Tech Stack:** Rust 2024, ureq 3.4 (rustls, `platform-verifier`), rusqlite, keyring 3.6, tokio, git.

**Spec:** `docs/superpowers/specs/2026-12-26-pull-requests-review-design.md`. Executors read it and this plan.

**What follows:** Plan B (UI) is written when this plan is implemented, from its final types. Until then the feature has no visible part.

## Planning amendments

Found while planning from the code. Task 13 copies them into the spec.

- Wire types live in `mkrew-protocol::forge`, as for `db` and `meeting`; `mkrew-core::forge` keeps the rules only.
- The daemon refreshes every 5 min. The 60 s refresh of what is on screen is the UI asking again with `refresh: true`; the daemon answers from the cache when the data is younger than 10 s. So the daemon needs no knowledge of what is on screen.
- A line is a pair `LineRef { old, new }`: GitLab wants both numbers for an unchanged line, GitHub one number and a side. Both follow from the pair.
- A draft stays where it is when its file's diff text did not change. Only else is its quote searched, and it must be found exactly once.
- GitLab recovery: a draft note whose saved server id is gone from the server's list counts as published. It is never sent again, also when the user deleted it on the web.
- When GitLab refuses a note after it took others, Mkrew deletes those notes again before the drafts can be edited. Else a later submit would publish their old text.
- GitLab answers 401 when the user already approved. For `approve` a 401 is a refusal, not a lost sign-in.
- The task of a checkout is remembered on the PR's cache row (`checkout_task`).
- `git worktree add` gets a start point; existing callers pass `HEAD`.

## Global Constraints

- Work in the worktree `.worktrees/pull-requests` on branch `feat/pull-requests`, created from `master` by superpowers:using-git-worktrees. Give every omp tool path as an absolute path or one starting with `.worktrees/pull-requests/`, and set `cwd` for `bash`.
- Check free space on C: first (`df -h /c`); under 15 GB, stop and tell the user. Never clean up without approval.
- Build with `CARGO_TARGET_DIR=C:/Users/NguyenTung/Workspace/PersonalProject/mkrew-build-kit/mkrew/target` and `-j 4`; daemon e2e with `-j 2`. Run `cargo` from the omp shell, not through Git Bash. `touch` changed sources before a build you test (worktrees share `target/`).
- After a protocol change run `cargo build -p mkrew-cli -p mkrew-fakeagent --bins -j 4` before `cargo test -p mkrew-daemon --test daemon -j 2`.
- Final numbers, taken at the merge of `master`: protocol 75, migration `0029_forge.sql`, ADR `0139-pull-requests.md`. The numbers below in this plan are the old ones.
- Numbers: `PROTOCOL_VERSION` 70 -> 71, migration `0028_forge.sql`, ADR `0135-pull-requests.md`. Re-check all three at the start of Tasks 2, 4 and 13 and at merge time.
- No test uses the network, a real token or the real keyring. Fake hosts listen on `127.0.0.1`. Fixtures are synthetic: hosts `git.example.com`, users `lan` and `minh`, repository `acme/shop`.
- Tokens go only over HTTPS and only to the account's own origin. Plain `http://` is accepted for `127.0.0.1` and `localhost` only.
- A token never reaches a log line, an error, a `Debug`, a protocol answer or a process argument. It is a `Secret` everywhere.
- Response bodies are never logged; log the host, the status and the field that did not parse.
- A write is never repeated automatically. Reads may be.
- Limits: connect 10 s, whole request 30 s, 4 requests at a time per account, 50 PRs per page and at most 4 pages, 100 threads per page and at most 10 pages, cache younger than 10 s is fresh, background refresh 5 min, offline retry 30 s, 1 min, 2 min, then 5 min.
- `unsafe_code = "deny"`. No `unwrap`/`expect` outside tests unless provably infallible (comment why). `cargo clippy --workspace --all-targets -- -D warnings` clean.
- Commit only the task's files, Conventional Commits, git identity `tungnv975@gmail.com`, no co-author line, never push. The user approves the `Cargo.toml` changes by approving this plan. No em dash in docs, one sentence per line.

## Review Focus

- The connection drops after GitLab stored a draft note but before its answer arrived. Expect the retry to find that note and not add a second one. [Task 10 `every_cut_then_a_retry_sends_each_comment_once`]
- The laptop wakes up with the VPN off. Expect the last lists with state `offline`, no error storm, and recovery by itself. [Task 8 `an_unreachable_host_keeps_its_last_list`]
- A PR comes from a fork that was deleted, so its author or source repository is null. Expect the PR to load. [Task 6 `a_deleted_author_and_fork_still_load`]
- A path has spaces, non-ASCII letters or a leading dash, or the PR renames the file. Expect the right diff and the right comment path. [Task 9 `odd_and_renamed_paths_have_diffs`]
- Submit is pressed twice, or from two windows. Expect one review. [Task 10 `a_second_submit_is_refused_while_one_runs`]

## File map

| File | Responsibility |
|---|---|
| `crates/mkrew-protocol/src/forge.rs` | wire types of `forge.*` |
| `crates/mkrew-core/src/forge.rs` | remote URLs, re-anchoring, news decisions |
| `crates/mkrew-store/src/forge.rs`, `migrations/0028_forge.sql` | accounts, links, cache, reviews, drafts |
| `crates/mkrew-daemon/src/forge/mod.rs` | `Forge` trait, `ForgeError`, `Hub` of accounts |
| `crates/mkrew-daemon/src/forge/http.rs` | HTTP, origin rule, error classes |
| `crates/mkrew-daemon/src/forge/github.rs`, `gitlab.rs` | the two clients |
| `crates/mkrew-daemon/src/forge/remotes.rs` | remotes of a folder, `ssh -G`, `gh` |
| `crates/mkrew-daemon/src/forge/sync.rs` | background refresh, back-off, news |
| `crates/mkrew-daemon/src/forge/submit.rs` | sending a review |
| `crates/mkrew-daemon/src/forge/fake.rs` | `#[cfg(test)]` scripted loopback host |
| `crates/mkrew-daemon/src/server/forge.rs` | request handlers |

---

### Task 1: Read-only probe of the real GitLab (with the user)

The user runs this in their own terminal, with the VPN on, so the token never enters a chat, a log or the repo.
The other tasks do not wait for it, except Task 7.

**Files:**
- Create, then delete: `scripts/probe-gitlab.py` (never committed)
- Modify: `docs/superpowers/specs/2026-12-26-pull-requests-review-design.md` ("Facts checked")

- [ ] **Step 1: Write the probe**

It sends GET requests only and prints field names and types, never values, except the version and enum-like states.

```python
import getpass, json, ssl, urllib.error, urllib.parse, urllib.request

HOST = "https://airts-gitlab.ad.airts.sg"
SAFE = {"version", "detailed_merge_status", "state", "merge_method", "squash_option", "scopes",
        "position_type", "resolvable", "resolved", "user_can_approve", "user_has_approved", "can_merge"}
token = getpass.getpass("Token (hidden): ")
project = urllib.parse.quote(input("Project path (group/name): ").strip(), safe="")
iid = int(input("MR number: "))
context = ssl.create_default_context()  # loads the Windows store

def shape(value, key=""):
    if isinstance(value, dict):
        return {k: shape(v, k) for k, v in value.items()}
    if isinstance(value, list):
        if key in SAFE:
            return value
        return [shape(value[0], key), f"... {len(value)} items"] if value else []
    return value if key in SAFE or value is None else type(value).__name__

def get(path):
    request = urllib.request.Request(HOST + "/api/v4" + path, headers={"PRIVATE-TOKEN": token})
    try:
        with urllib.request.urlopen(request, timeout=30, context=context) as answer:
            body = json.load(answer)
            print("\n==", path.replace(project, "<project>"), answer.status,
                  "next page:", answer.headers.get("x-next-page"))
            print(json.dumps(shape(body), indent=1)[:4000])
    except urllib.error.HTTPError as error:
        print("\n==", path.replace(project, "<project>"), error.code)

mr = f"/projects/{project}/merge_requests/{iid}"
for path in ["/version", "/personal_access_tokens/self", f"/projects/{project}", mr,
             mr + "/discussions?per_page=2", mr + "/draft_notes", mr + "/approvals",
             mr + "/reviewers", mr + "/commits?per_page=1"]:
    get(path)
```

- [ ] **Step 2: Ask the user to run it**

Ask for a token with scope `read_api` and a short expiry, and an MR that has a comment on a line:

Run: `python scripts/probe-gitlab.py`

Expected: a version, status 200 for each path, and `diff_refs` with `base_sha`, `start_sha`, `head_sha`.

- [ ] **Step 3: Record and decide**

Write the version and each path that did not answer 200 into "Facts checked" of the spec.
Below 15.9 the draft notes API is incomplete: stop and tell the user before Task 7.
Below 16.9 nothing changes in the plan: Request changes is hidden.

- [ ] **Step 4: Delete the probe and commit the spec**

```bash
rm scripts/probe-gitlab.py
git add docs/superpowers/specs/2026-12-26-pull-requests-review-design.md
git commit -m "docs(spec): record the GitLab version and API facts"
```

---

### Task 2: Protocol 71

**Files:**
- Create: `crates/mkrew-protocol/src/forge.rs`, `crates/mkrew-protocol/src/forge/tests.rs`
- Modify: `crates/mkrew-protocol/src/lib.rs`, `crates/mkrew-protocol/src/message.rs`
- Modify: `crates/mkrew-cli/src/web/relay.rs` (`daemon_request`, `for_browser`)
- Modify: `crates/mkrew-ui/src/redraw.rs`, `crates/mkrew-ui/src/sidebar.rs` (exhaustive `Event` matches), `crates/mkrew-daemon/src/server.rs` (exhaustive `Request` match)

**Interfaces:**
- Produces: every type below, the `Request` and `Event` variants of Step 4, `Request::is_forge()`, `Event::is_forge()`.

- [ ] **Step 1: Write the failing tests**

`crates/mkrew-protocol/src/forge/tests.rs`:

```rust
use super::*;
use crate::message::{Event, Message, Request};

fn pr() -> PrRef {
    PrRef {
        account_id: Ulid::from_parts(1_700_000_000_000, 1),
        path: "acme/shop".into(),
        number: 12,
    }
}

fn wire(request: Request) -> serde_json::Value {
    let message = Message::Request { id: 7, request };
    let value = serde_json::to_value(&message).unwrap();
    assert_eq!(serde_json::from_value::<Message>(value.clone()).unwrap(), message);
    value
}

#[test]
fn requests_have_their_wire_names_and_are_forge_requests() {
    let all = [
        ("forge.accounts", Request::ForgeAccounts),
        ("forge.review", Request::ForgeReview(pr())),
        ("forge.submit", Request::ForgeSubmit(ForgeSubmitParams { pr: pr(), head: "abc".into() })),
        ("forge.merge", Request::ForgeMerge(ForgeMergeParams {
            pr: pr(),
            head: "abc".into(),
            method: MergeMethod::Squash,
            delete_branch: true,
        })),
    ];
    for (name, request) in all {
        assert!(request.is_forge(), "{name}");
        assert_eq!(wire(request)["method"], name);
    }
    assert!(!Request::DaemonStatus.is_forge());
}

#[test]
fn the_token_never_shows_in_debug() {
    let request = Request::ForgeConnect(ForgeConnectParams {
        kind: ForgeKind::Gitlab,
        base_url: "https://git.example.com".into(),
        token: Some(Secret("glpat-abc".into())),
        gh_login: None,
    });
    assert!(!format!("{request:?}").contains("glpat-abc"));
}

#[test]
fn a_line_knows_its_side() {
    let removed = LineRef { old: Some(4), new: None };
    let same = LineRef { old: Some(4), new: Some(6) };
    assert_eq!(removed.side(), DiffSide::Old);
    assert_eq!(same.side(), DiffSide::New);
    assert_eq!((removed.number(), same.number()), (4, 6));
}

#[test]
fn a_change_event_round_trips() {
    let event = Event::ForgeChanged(ForgeChangedEvent { account_id: pr().account_id, pr: Some(pr()) });
    assert!(event.is_forge());
    let value = serde_json::to_value(Message::Event(event.clone())).unwrap();
    assert_eq!(value["event"], "forge.changed");
    assert_eq!(serde_json::from_value::<Message>(value).unwrap(), Message::Event(event));
}
```

In the tests of `relay.rs`:

```rust
    #[test]
    fn pull_requests_stay_off_the_phone_page() {
        let text = r#"{"type":"request","id":4,"method":"forge.accounts"}"#;
        assert!(
            matches!(daemon_request(text), FromBrowser::Reply(r) if r.contains("no pull requests"))
        );
        let changed = Event::ForgeChanged(mkrew_protocol::ForgeChangedEvent {
            account_id: Ulid::new(),
            pr: None,
        });
        assert!(!for_browser(&Frame::Message(Message::Event(changed))));
    }
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-protocol -j 4 forge`

Expected: compile errors, the module does not exist.

- [ ] **Step 3: Write the types**

`crates/mkrew-protocol/src/forge.rs`:

```rust
//! Pull requests of GitHub and GitLab (spec 2026-12-26, ADR 0135): `forge.*`.
//! "PR" means a GitHub pull request or a GitLab merge request.

use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::db::Secret;
use crate::files::ChangedFile;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForgeKind {
    Github,
    Gitlab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenSource {
    Keyring,
    /// Asked from `gh auth token` when needed; never stored.
    Gh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountState {
    #[default]
    Ok,
    Offline,
    SignedOut,
    Limited,
    /// The host's certificate is not trusted by this computer.
    Untrusted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeAccount {
    pub id: Ulid,
    pub kind: ForgeKind,
    /// `https://github.com`, `https://git.example.com`; no trailing `/`.
    pub base_url: String,
    pub login: String,
    /// GitLab only.
    pub version: Option<String>,
    pub source: TokenSource,
    pub created_at: i64,
    #[serde(default)]
    pub state: AccountState,
    /// Why the state is not `ok`, for the user.
    #[serde(default)]
    pub message: Option<String>,
    /// Unix ms of the last good answer.
    #[serde(default)]
    pub synced_at: Option<i64>,
}

/// Exactly one of `token` and `gh_login` is set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeConnectParams {
    pub kind: ForgeKind,
    pub base_url: String,
    #[serde(default)]
    pub token: Option<Secret>,
    #[serde(default)]
    pub gh_login: Option<String>,
}

/// Without `confirm` the answer is `invalid_state` naming the unsent drafts, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeRemoveParams {
    pub account_id: Ulid,
    #[serde(default)]
    pub confirm: bool,
}

/// What `forge.setup` found on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ForgeSetup {
    pub keyring: bool,
    /// Logins of `gh` on github.com.
    pub gh_logins: Vec<String>,
}

/// One git repository of a workspace; `repo` is `""` for the project folder, else a child folder.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RepoRef {
    pub project_id: Ulid,
    #[serde(default)]
    pub repo: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeRemote {
    pub name: String,
    /// The real host, lower case, after `ssh -G`.
    pub host: String,
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeRepo {
    pub at: RepoRef,
    pub remotes: Vec<ForgeRemote>,
    /// The remote in use; `None` when the repository has none on a host.
    pub remote: Option<String>,
    /// Accounts of that remote's host.
    pub accounts: Vec<Ulid>,
    pub account_id: Option<Ulid>,
}

/// `None` leaves a choice as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeLinkParams {
    pub at: RepoRef,
    #[serde(default)]
    pub remote: Option<String>,
    #[serde(default)]
    pub account_id: Option<Ulid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PrRef {
    pub account_id: Ulid,
    /// `owner/name`, or a GitLab path with groups.
    pub path: String,
    pub number: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrState {
    Open,
    Merged,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CiState {
    #[default]
    None,
    Running,
    Passed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrSummary {
    pub pr: PrRef,
    pub title: String,
    /// `None` when the host no longer knows the user.
    pub author: Option<String>,
    pub url: String,
    pub state: PrState,
    pub draft: bool,
    pub source_branch: String,
    pub target_branch: String,
    pub head: String,
    pub updated_at: i64,
    pub ci: CiState,
    /// `None` when the list answer does not say.
    pub open_threads: Option<u32>,
    /// The user's review is asked for and not given since.
    pub needs_me: bool,
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrList {
    pub at: RepoRef,
    pub account_id: Ulid,
    pub path: String,
    pub prs: Vec<PrSummary>,
    /// Unix ms.
    pub loaded_at: i64,
}

/// `project_id` `None` = every workspace.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ForgeListParams {
    #[serde(default)]
    pub project_id: Option<Ulid>,
    #[serde(default)]
    pub refresh: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffSide {
    Old,
    New,
}

/// One line of a diff: a removed line has only `old`, an added one only `new`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LineRef {
    pub old: Option<u32>,
    pub new: Option<u32>,
}

impl LineRef {
    pub fn side(self) -> DiffSide {
        if self.new.is_some() { DiffSide::New } else { DiffSide::Old }
    }

    /// The number on [`Self::side`]; 0 for a value with neither.
    pub fn number(self) -> u32 {
        self.new.or(self.old).unwrap_or(0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrAnchor {
    pub old_path: String,
    pub new_path: String,
    pub start: LineRef,
    pub end: LineRef,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrComment {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub created_at: i64,
    pub mine: bool,
    /// Written by the host ("changed the target branch").
    #[serde(default)]
    pub system: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrThread {
    pub id: String,
    /// `None` = a general comment.
    pub anchor: Option<PrAnchor>,
    /// Its line is not in the current diff.
    pub outdated: bool,
    pub resolvable: bool,
    pub resolved: bool,
    pub comments: Vec<PrComment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewState {
    Waiting,
    Commented,
    Approved,
    ChangesRequested,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrReviewer {
    pub login: String,
    pub state: ReviewState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiJob {
    pub name: String,
    pub state: CiState,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrCommit {
    pub sha: String,
    pub title: String,
    pub author: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    #[default]
    Comment,
    Approve,
    RequestChanges,
}

/// Each `None` = allowed, `Some(reason)` = not, and why, for the user.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PrLimits {
    pub approve: Option<String>,
    pub request_changes: Option<String>,
    pub merge: Option<String>,
    /// The verdicts that need a summary.
    pub summary_for: Vec<Verdict>,
    pub merge_methods: Vec<MergeMethod>,
    pub delete_branch: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrDetail {
    pub summary: PrSummary,
    pub description: String,
    /// The merge base: the diff goes from here to `summary.head`.
    pub base_sha: String,
    /// GitLab's `start_sha`; on GitHub the target branch's commit.
    pub start_sha: String,
    pub reviewers: Vec<PrReviewer>,
    pub jobs: Vec<CiJob>,
    /// Oldest first.
    pub commits: Vec<PrCommit>,
    pub threads: Vec<PrThread>,
    pub limits: PrLimits,
    pub loaded_at: i64,
    /// Head at the user's last review sent from Mkrew.
    #[serde(default)]
    pub reviewed_head: Option<String>,
    #[serde(default)]
    pub checkout_task: Option<Ulid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgePrParams {
    pub pr: PrRef,
    #[serde(default)]
    pub refresh: bool,
}

/// What a PR diff compares; both `None` = the whole PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeDiffTarget {
    pub at: RepoRef,
    pub pr: PrRef,
    /// "Changes since my last review": from this commit to the head.
    #[serde(default)]
    pub since: Option<String>,
    /// One commit of the PR.
    #[serde(default)]
    pub commit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeFileParams {
    pub target: ForgeDiffTarget,
    pub path: String,
}

/// `forge.files` answer; `viewed` is filled for the whole PR only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrFiles {
    pub head: String,
    pub files: Vec<ChangedFile>,
    pub viewed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeSetViewedParams {
    pub at: RepoRef,
    pub pr: PrRef,
    pub path: String,
    pub viewed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrDraft {
    pub id: Ulid,
    /// `user`, or an agent profile id (phase 2).
    pub author: String,
    pub body: String,
    /// `false` while the user is still typing it.
    pub finished: bool,
    /// `None` = a general comment of the review.
    pub anchor: Option<PrAnchor>,
    /// The commented lines, without diff signs.
    pub quote: String,
    /// The head the anchor belongs to.
    pub head: String,
    /// Hash of the file's diff text at that head.
    #[serde(default)]
    pub diff_hash: Option<String>,
    #[serde(default)]
    pub outdated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendState {
    #[default]
    Draft,
    Sending,
    /// An answer was lost; what arrived is checked before anything is sent again.
    Unknown,
    /// The comments are on the host, the verdict is not.
    Partial,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrReview {
    pub pr: PrRef,
    pub summary: String,
    pub verdict: Verdict,
    pub state: SendState,
    /// Why the last submit did not finish.
    #[serde(default)]
    pub message: Option<String>,
    pub drafts: Vec<PrDraft>,
    /// Draft notes the user wrote on the web, which a GitLab submit publishes too.
    #[serde(default)]
    pub other_drafts: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeReviewSetParams {
    pub pr: PrRef,
    pub summary: String,
    pub verdict: Verdict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeDraftSaveParams {
    pub pr: PrRef,
    /// Inserted, or replaced when its id is known.
    pub draft: PrDraft,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeDraftRemoveParams {
    pub pr: PrRef,
    pub id: Ulid,
}

/// `head` is the commit on screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeSubmitParams {
    pub pr: PrRef,
    pub head: String,
}

/// Send now: one comment outside the review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeCommentParams {
    pub pr: PrRef,
    pub head: String,
    pub body: String,
    #[serde(default)]
    pub anchor: Option<PrAnchor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeReplyParams {
    pub pr: PrRef,
    pub thread: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeResolveParams {
    pub pr: PrRef,
    pub thread: String,
    pub resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeMergeParams {
    pub pr: PrRef,
    pub head: String,
    pub method: MergeMethod,
    pub delete_branch: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeCheckoutParams {
    pub at: RepoRef,
    pub pr: PrRef,
}

/// Something of the account changed; `pr` names it when it is one PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeChangedEvent {
    pub account_id: Ulid,
    #[serde(default)]
    pub pr: Option<PrRef>,
}

/// A click on a PR notification; `pr` `None` = the page of all pull requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeClickedEvent {
    pub project_id: Ulid,
    #[serde(default)]
    pub pr: Option<PrRef>,
    #[serde(default)]
    pub thread: Option<String>,
}
```

- [ ] **Step 4: Add the variants**

In `lib.rs`: `pub mod forge;`, `pub use forge::*;`, `PROTOCOL_VERSION: u32 = 71`.

In `message.rs` import the parameter types and add to `Request`, each with its doc line:

| Variant | Wire name | Answer |
|---|---|---|
| `ForgeSetup` | `forge.setup` | `ForgeSetup` |
| `ForgeAccounts` | `forge.accounts` | `ForgeAccount[]` |
| `ForgeConnect(ForgeConnectParams)` | `forge.connect` | `ForgeAccount` |
| `ForgeRemove(ForgeRemoveParams)` | `forge.remove` | `null` |
| `ForgeRepos(ProjectRef)` | `forge.repos` | `ForgeRepo[]` |
| `ForgeLink(ForgeLinkParams)` | `forge.link` | `ForgeRepo` |
| `ForgeList(ForgeListParams)` | `forge.list` | `PrList[]` |
| `ForgePr(ForgePrParams)` | `forge.pr` | `PrDetail` |
| `ForgeFiles(ForgeDiffTarget)` | `forge.files` | `PrFiles` |
| `ForgeDiff(ForgeFileParams)` | `forge.diff` | `FileDiff` |
| `ForgeSetViewed(ForgeSetViewedParams)` | `forge.set_viewed` | `null` |
| `ForgeReview(PrRef)` | `forge.review` | `PrReview` |
| `ForgeReviewSet(ForgeReviewSetParams)` | `forge.review_set` | `null` |
| `ForgeDraftSave(ForgeDraftSaveParams)` | `forge.draft_save` | `PrDraft` |
| `ForgeDraftRemove(ForgeDraftRemoveParams)` | `forge.draft_remove` | `null` |
| `ForgeSubmit(ForgeSubmitParams)` | `forge.submit` | `PrReview` |
| `ForgeComment(ForgeCommentParams)` | `forge.comment` | `null` |
| `ForgeReply(ForgeReplyParams)` | `forge.reply` | `null` |
| `ForgeResolve(ForgeResolveParams)` | `forge.resolve` | `null` |
| `ForgeMerge(ForgeMergeParams)` | `forge.merge` | `null` |
| `ForgeCheckout(ForgeCheckoutParams)` | `forge.checkout` | `Task` |

Example of one:

```rust
    /// Sends the review of a PR; returns the [`PrReview`] left over (empty when all arrived).
    #[serde(rename = "forge.submit")]
    ForgeSubmit(ForgeSubmitParams),
```

Add `Event::ForgeChanged(ForgeChangedEvent)` as `forge.changed` and `Event::ForgeClicked(ForgeClickedEvent)` as `forge.clicked`.
`Request::is_forge` lists the 21 variants in one `matches!`, like `is_meeting`; `Event::is_forge` lists the two.

In `relay.rs` before the forwarding arm, and in `for_browser`:

```rust
        Ok(Message::Request { request, .. }) if request.is_forge() => {
            refuse("the web client has no pull requests".into())
        }
```

```rust
        if e.is_meeting() || e.is_forge() || matches!(e, Event::TspUpdate(_)))
```

In the daemon's `handle`, until Task 8 adds the handlers:

```rust
            request if request.is_forge() => {
                Outcome::error(ErrorCode::InvalidRequest, "pull requests are not available yet")
            }
```

The UI's exhaustive `Event` matches treat both events like the meeting events: no redraw of their own.

- [ ] **Step 5: Run and commit**

Run: `cargo test -p mkrew-protocol -j 4 && cargo test -p mkrew-cli -j 4 relay && cargo check --workspace --all-targets -j 4`

Expected: PASS.

```bash
git add crates/mkrew-protocol crates/mkrew-cli/src/web/relay.rs crates/mkrew-ui/src crates/mkrew-daemon/src/server.rs
git commit -m "feat(protocol): forge.* requests for pull requests (protocol 71)"
```

---

### Task 3: Pure rules

**Files:**
- Create: `crates/mkrew-core/src/forge.rs`, `crates/mkrew-core/src/forge/tests.rs`
- Modify: `crates/mkrew-core/src/lib.rs` (`pub mod forge;`)

**Interfaces:**
- Consumes: Task 2 types.
- Produces:
  - `RemoteUrl { host: String, path: String, ssh: bool }`, `parse_remote(url: &str) -> Option<RemoteUrl>`
  - `pick_remote<'a>(remotes: &'a [ForgeRemote], chosen: Option<&str>) -> Option<&'a ForgeRemote>`
  - `host_of(base_url: &str) -> &str`
  - `reanchor(draft: &PrDraft, diff: &FileDiff, diff_hash: Option<&str>, head: &str) -> PrDraft`
  - `quote_of(diff: &FileDiff, start: LineRef, end: LineRef) -> Option<String>`
  - `News { pr: PrRef, title: String, kind: NewsKind, thread: Option<String> }`, `NewsKind::{ReviewAsked, Answered, ChangesRequested, CiFailed}`
  - `list_news(old: Option<&[PrSummary]>, new: &[PrSummary]) -> Vec<News>`
  - `detail_news(old: Option<&PrDetail>, new: &PrDetail, login: &str) -> Vec<News>`

- [ ] **Step 1: Write the failing tests**

`crates/mkrew-core/src/forge/tests.rs`:

```rust
use mkrew_protocol::{
    CiState, DiffLine, DiffLineKind, FileDiff, ForgeRemote, Hunk, LineRef, PrAnchor, PrDraft,
    PrRef, PrState, PrSummary,
};
use ulid::Ulid;

use super::*;

#[test]
fn remotes_of_every_form_give_host_and_path() {
    let cases = [
        ("https://github.com/acme/shop.git", "github.com", "acme/shop", false),
        ("https://lan@Git.Example.com/a/b/shop/", "git.example.com", "a/b/shop", false),
        ("ssh://git@git.example.com:2222/a/b/shop.git", "git.example.com", "a/b/shop", true),
        ("git@github-work:acme/shop.git", "github-work", "acme/shop", true),
        ("airlift:acme/shop", "airlift", "acme/shop", true),
    ];
    for (url, host, path, ssh) in cases {
        let got = parse_remote(url).unwrap_or_else(|| panic!("{url}"));
        assert_eq!((got.host.as_str(), got.path.as_str(), got.ssh), (host, path, ssh), "{url}");
    }
    for url in [r"C:\repos\shop", "C:/repos/shop", "../shop", "/srv/shop.git", "file:///srv/shop",
        "https://github.com/", "-oProxyCommand=x:acme/shop"]
    {
        assert_eq!(parse_remote(url), None, "{url}");
    }
}

#[test]
fn upstream_wins_unless_the_user_chose() {
    let remote = |name: &str| ForgeRemote {
        name: name.into(), host: "github.com".into(), path: format!("{name}/shop"),
    };
    let remotes = [remote("fork"), remote("origin"), remote("upstream")];
    assert_eq!(pick_remote(&remotes, None).unwrap().name, "upstream");
    assert_eq!(pick_remote(&remotes[..2], None).unwrap().name, "origin");
    assert_eq!(pick_remote(&remotes, Some("fork")).unwrap().name, "fork");
    // A choice whose remote is gone falls back.
    assert_eq!(pick_remote(&remotes, Some("gone")).unwrap().name, "upstream");
}

fn line(kind: DiffLineKind, text: &str, old: Option<u32>, new: Option<u32>) -> DiffLine {
    DiffLine { kind, text: text.into(), old_line: old, new_line: new, no_newline: false, crlf: false }
}

/// `fn pay` starts at new line `at`; `retry()` replaces `send()`.
fn diff(at: u32) -> FileDiff {
    FileDiff {
        path: "src/pay.rs".into(),
        hunks: vec![Hunk {
            old_start: 10, old_lines: 3, new_start: at, new_lines: 3, header: String::new(),
            lines: vec![
                line(DiffLineKind::Context, "fn pay() {", Some(10), Some(at)),
                line(DiffLineKind::Del, "    send();", Some(11), None),
                line(DiffLineKind::Add, "    retry();", None, Some(at + 1)),
                line(DiffLineKind::Context, "}", Some(12), Some(at + 2)),
            ],
        }],
        ..FileDiff::default()
    }
}

fn draft(start: LineRef, end: LineRef, quote: &str) -> PrDraft {
    PrDraft {
        id: Ulid::from_parts(1, 1), author: "user".into(), body: "why?".into(), finished: true,
        anchor: Some(PrAnchor {
            old_path: "src/pay.rs".into(), new_path: "src/pay.rs".into(), start, end,
        }),
        quote: quote.into(), head: "old".into(), diff_hash: Some("h1".into()), outdated: false,
    }
}

const ADDED: LineRef = LineRef { old: None, new: Some(11) };

#[test]
fn a_draft_follows_its_lines_to_a_new_head() {
    let moved = reanchor(&draft(ADDED, ADDED, "    retry();"), &diff(30), Some("h2"), "new");
    let anchor = moved.anchor.unwrap();
    assert_eq!(anchor.start, LineRef { old: None, new: Some(31) });
    assert_eq!((moved.head.as_str(), moved.diff_hash.as_deref(), moved.outdated), ("new", Some("h2"), false));
}

#[test]
fn a_removed_line_is_searched_on_the_old_side() {
    let removed = LineRef { old: Some(11), new: None };
    let moved = reanchor(&draft(removed, removed, "    send();"), &diff(30), Some("h2"), "new");
    assert_eq!(moved.anchor.unwrap().start, removed);
    assert!(!moved.outdated);
}

#[test]
fn an_unchanged_diff_keeps_even_an_ambiguous_quote() {
    let end = LineRef { old: Some(12), new: Some(12) };
    let mut twice = diff(10);
    twice.hunks.push(twice.hunks[0].clone());
    assert!(!reanchor(&draft(end, end, "}"), &twice, Some("h1"), "new").outdated);
    assert!(reanchor(&draft(end, end, "}"), &twice, Some("h2"), "new").outdated);
}

#[test]
fn a_gone_line_makes_the_draft_outdated_and_keeps_its_place() {
    let before = draft(ADDED, ADDED, "    gone();");
    let after = reanchor(&before, &diff(10), Some("h2"), "new");
    assert!(after.outdated);
    assert_eq!((after.anchor, after.head), (before.anchor, before.head));
}

#[test]
fn a_quote_is_the_picked_side_only() {
    let first = LineRef { old: Some(10), new: Some(10) };
    let last = LineRef { old: Some(12), new: Some(12) };
    assert_eq!(quote_of(&diff(10), first, last).unwrap(), "fn pay() {\n    retry();\n}");
    assert_eq!(quote_of(&diff(10), ADDED, LineRef { old: None, new: Some(99) }), None);
}

fn summary(number: u64) -> PrSummary {
    PrSummary {
        pr: PrRef { account_id: Ulid::from_parts(1, 2), path: "acme/shop".into(), number },
        title: format!("PR {number}"), author: Some("minh".into()), url: String::new(),
        state: PrState::Open, draft: false, source_branch: "a".into(), target_branch: "main".into(),
        head: "h".into(), updated_at: 0, ci: CiState::Passed, open_threads: None,
        needs_me: false, mine: false,
    }
}

#[test]
fn a_list_reports_new_review_requests_and_own_failed_ci_once() {
    let old = [summary(1), PrSummary { mine: true, ..summary(2) }, PrSummary { needs_me: true, ..summary(3) }];
    let new = [
        PrSummary { needs_me: true, ..summary(1) },
        PrSummary { mine: true, ci: CiState::Failed, ..summary(2) },
        PrSummary { needs_me: true, ..summary(3) },
        PrSummary { ci: CiState::Failed, ..summary(4) },
    ];
    let kinds = |news: Vec<News>| news.into_iter().map(|n| (n.pr.number, n.kind)).collect::<Vec<_>>();
    assert_eq!(
        kinds(list_news(Some(&old), &new)),
        [(1, NewsKind::ReviewAsked), (2, NewsKind::CiFailed)]
    );
    assert!(list_news(Some(&new), &new).is_empty());
    // The first load of a repository is not news.
    assert!(list_news(None, &new).is_empty());
}
```

Also in that file, for `detail_news`, with a `detail(threads, reviewers)` helper that builds a `PrDetail` around `summary(1)`:

```rust
#[test]
fn answers_in_my_threads_and_requested_changes_are_news() {
    let comment = |id: &str, author: &str| PrComment {
        id: id.into(), author: Some(author.into()), body: "x".into(), created_at: 0,
        mine: author == "lan", system: false,
    };
    let thread = |id: &str, comments: Vec<PrComment>| PrThread {
        id: id.into(), anchor: None, outdated: false, resolvable: true, resolved: false, comments,
    };
    let old = detail(vec![thread("t1", vec![comment("1", "lan")]), thread("t2", vec![comment("2", "minh")])], vec![]);
    let new = detail(
        vec![
            thread("t1", vec![comment("1", "lan"), comment("3", "minh")]),
            thread("t2", vec![comment("2", "minh"), comment("4", "hoa")]),
        ],
        vec![PrReviewer { login: "minh".into(), state: ReviewState::ChangesRequested }],
    );
    let news = detail_news(Some(&old), &new, "lan");
    assert_eq!(news.len(), 1, "t2 is not my thread and this PR is not mine");
    assert_eq!((news[0].kind, news[0].thread.as_deref()), (NewsKind::Answered, Some("t1")));

    let mine = |mut d: PrDetail| { d.summary.mine = true; d };
    let news = detail_news(Some(&mine(old)), &mine(new), "lan");
    assert!(news.iter().any(|n| n.kind == NewsKind::ChangesRequested));
    assert_eq!(news.iter().filter(|n| n.kind == NewsKind::Answered).count(), 2);
}

fn detail(threads: Vec<PrThread>, reviewers: Vec<PrReviewer>) -> PrDetail {
    PrDetail {
        summary: summary(1), description: String::new(), base_sha: "b".into(), start_sha: "s".into(),
        reviewers, jobs: vec![], commits: vec![], threads, limits: PrLimits::default(),
        loaded_at: 0, reviewed_head: None, checkout_task: None,
    }
}
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-core -j 4 forge`

Expected: compile errors.

- [ ] **Step 3: Implement**

`crates/mkrew-core/src/forge.rs`:

```rust
//! Pull requests (spec 2026-12-26, ADR 0135): the pure rules. No network, no git.

use std::collections::{HashMap, HashSet};

use mkrew_protocol::{
    CiState, DiffSide, FileDiff, ForgeRemote, LineRef, PrDetail, PrDraft, PrRef, PrSummary,
    ReviewState,
};

#[cfg(test)]
mod tests;

/// A git remote on a host. `host` may still be an SSH alias when `ssh`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteUrl {
    pub host: String,
    pub path: String,
    pub ssh: bool,
}

/// `None` for local paths and anything that names no repository on a host.
pub fn parse_remote(url: &str) -> Option<RemoteUrl> {
    let url = url.trim();
    let (authority, path, ssh) = if let Some((scheme, rest)) = url.split_once("://") {
        let ssh = match scheme.to_ascii_lowercase().as_str() {
            "https" | "http" => false,
            "ssh" | "git+ssh" => true,
            _ => return None,
        };
        let (authority, path) = rest.split_once('/')?;
        (authority, path, ssh)
    } else {
        // `user@host:path`; one letter before `:` is a Windows drive.
        let (authority, path) = url.split_once(':')?;
        if authority.len() < 2 || authority.contains(['/', '\\']) {
            return None;
        }
        (authority, path, true)
    };
    let host = authority.rsplit('@').next()?.split(':').next()?;
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    // A leading `-` would become an option of `ssh -G`.
    if host.is_empty() || host.starts_with('-') || !path.contains('/') {
        return None;
    }
    Some(RemoteUrl { host: host.to_ascii_lowercase(), path: path.to_owned(), ssh })
}

/// `https://git.example.com:8443` -> `git.example.com`.
pub fn host_of(base_url: &str) -> &str {
    let rest = base_url.split_once("://").map_or(base_url, |(_, rest)| rest);
    rest.split(['/', ':']).next().unwrap_or(rest)
}

/// The user's choice, else `upstream`, else `origin`, else the first by name.
pub fn pick_remote<'a>(remotes: &'a [ForgeRemote], chosen: Option<&str>) -> Option<&'a ForgeRemote> {
    let named = |name: &str| remotes.iter().find(|r| r.name == name);
    chosen
        .and_then(named)
        .or_else(|| named("upstream"))
        .or_else(|| named("origin"))
        .or_else(|| remotes.iter().min_by(|a, b| a.name.cmp(&b.name)))
}

/// The lines one side of `diff` shows, in order, hunk by hunk.
fn side_lines(diff: &FileDiff, side: DiffSide) -> Vec<Vec<(LineRef, &str)>> {
    diff.hunks
        .iter()
        .map(|hunk| {
            hunk.lines
                .iter()
                .map(|l| (LineRef { old: l.old_line, new: l.new_line }, l.text.as_str()))
                .filter(|(at, _)| match side {
                    DiffSide::Old => at.old.is_some(),
                    DiffSide::New => at.new.is_some(),
                })
                .collect()
        })
        .collect()
}

/// The text from `start` to `end` on the side of `end`; `None` when a line is not in one hunk.
pub fn quote_of(diff: &FileDiff, start: LineRef, end: LineRef) -> Option<String> {
    side_lines(diff, end.side()).iter().find_map(|lines| {
        let first = lines.iter().position(|(at, _)| *at == start)?;
        let last = lines.iter().position(|(at, _)| *at == end)?;
        let picked = lines.get(first..=last)?;
        Some(picked.iter().map(|(_, text)| *text).collect::<Vec<_>>().join("\n"))
    })
}

/// `draft` at `head`: unmoved when its file's diff is the same text, moved when its quote is in
/// the new diff exactly once, else outdated at its old place.
pub fn reanchor(draft: &PrDraft, diff: &FileDiff, diff_hash: Option<&str>, head: &str) -> PrDraft {
    let mut next = draft.clone();
    let Some(anchor) = &mut next.anchor else {
        head.clone_into(&mut next.head);
        return next;
    };
    let same = !draft.outdated && diff_hash.is_some() && draft.diff_hash.as_deref() == diff_hash;
    if !same {
        let quote: Vec<&str> = draft.quote.split('\n').collect();
        let sides = side_lines(diff, anchor.end.side());
        let mut found = sides.iter().flat_map(|lines| {
            lines
                .windows(quote.len())
                .filter(|w| w.iter().map(|(_, text)| *text).eq(quote.iter().copied()))
                .map(|w| (w[0].0, w[w.len() - 1].0))
        });
        let (Some((start, end)), None) = (found.next(), found.next()) else {
            next.outdated = true;
            return next;
        };
        anchor.start = start;
        anchor.end = end;
        next.outdated = false;
    }
    head.clone_into(&mut next.head);
    next.diff_hash = diff_hash.map(str::to_owned);
    next
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewsKind {
    ReviewAsked,
    Answered,
    ChangesRequested,
    CiFailed,
}

/// Something that needs the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    pub pr: PrRef,
    pub title: String,
    pub kind: NewsKind,
    pub thread: Option<String>,
}

fn news(summary: &PrSummary, kind: NewsKind, thread: Option<String>) -> News {
    News { pr: summary.pr.clone(), title: summary.title.clone(), kind, thread }
}

/// `old` `None` = the first load, which is never news.
pub fn list_news(old: Option<&[PrSummary]>, new: &[PrSummary]) -> Vec<News> {
    let Some(old) = old else { return Vec::new() };
    let before: HashMap<u64, &PrSummary> = old.iter().map(|p| (p.pr.number, p)).collect();
    let mut out = Vec::new();
    for pr in new {
        let was = before.get(&pr.pr.number);
        if pr.needs_me && !was.is_some_and(|w| w.needs_me) {
            out.push(news(pr, NewsKind::ReviewAsked, None));
        }
        if pr.mine && pr.ci == CiState::Failed && was.is_some_and(|w| w.ci != CiState::Failed) {
            out.push(news(pr, NewsKind::CiFailed, None));
        }
    }
    out
}

/// A thread is the user's when they wrote in it or the PR is theirs.
pub fn detail_news(old: Option<&PrDetail>, new: &PrDetail, login: &str) -> Vec<News> {
    let Some(old) = old else { return Vec::new() };
    let known: HashSet<&str> =
        old.threads.iter().flat_map(|t| &t.comments).map(|c| c.id.as_str()).collect();
    let mut out = Vec::new();
    for thread in &new.threads {
        let involved = new.summary.mine || thread.comments.iter().any(|c| c.mine);
        let answered = thread
            .comments
            .iter()
            .any(|c| !c.mine && !c.system && !known.contains(c.id.as_str()));
        if involved && answered {
            out.push(news(&new.summary, NewsKind::Answered, Some(thread.id.clone())));
        }
    }
    let asked = |detail: &PrDetail| {
        detail
            .reviewers
            .iter()
            .any(|r| r.login != login && r.state == ReviewState::ChangesRequested)
    };
    if new.summary.mine && asked(new) && !asked(old) {
        out.push(news(&new.summary, NewsKind::ChangesRequested, None));
    }
    out
}
```

- [ ] **Step 4: Run and commit**

Run: `cargo test -p mkrew-core -j 4 forge`

Expected: PASS.

```bash
git add crates/mkrew-core/src/forge.rs crates/mkrew-core/src/forge crates/mkrew-core/src/lib.rs
git commit -m "feat(core): remotes, draft anchors and news of pull requests"
```

---

### Task 4: Store

**Files:**
- Create: `crates/mkrew-store/migrations/0028_forge.sql`, `crates/mkrew-store/src/forge.rs`
- Modify: `crates/mkrew-store/src/lib.rs` (`mod forge;`, the migration, `StoreError`), `crates/mkrew-store/src/tests.rs`

**Interfaces:**
- Consumes: Task 2 types.
- Produces on `Store`:
  - `forge_accounts() -> Result<Vec<ForgeAccount>>`, `add_forge_account(&ForgeAccount) -> Result<()>`, `set_forge_version(id, Option<&str>) -> Result<()>`, `remove_forge_account(id) -> Result<()>`, `forge_draft_count(id) -> Result<u32>`
  - `forge_link(&RepoRef) -> Result<(Option<String>, Option<Ulid>)>`, `set_forge_link(&RepoRef, Option<&str>, Option<Ulid>) -> Result<()>`
  - `pr_list(account, path) -> Result<Option<(Vec<PrSummary>, i64)>>`, `save_pr_list(account, path, &[PrSummary], at) -> Result<()>`
  - `pr_detail(&PrRef) -> Result<Option<PrDetail>>`, `save_pr_detail(&PrDetail) -> Result<()>`, `set_reviewed_head(&PrRef, &str)`, `set_checkout_task(&PrRef, Ulid)`
  - `StoredReview { review: PrReview, head: String, started_at: i64, summary_server_id: Option<String>, server_ids: HashMap<Ulid, String> }`
  - `pr_review(&PrRef) -> Result<StoredReview>` (an empty one when absent), `set_pr_review(&PrRef, summary, verdict)`, `set_send_state(&PrRef, SendState, message: Option<&str>)`, `begin_send(&PrRef, head, at)`
  - `save_pr_draft(&PrRef, &PrDraft)`, `remove_pr_draft(&PrRef, id)`, `set_draft_server_id(id, Option<&str>)`, `set_summary_server_id(&PrRef, Option<&str>)`, `clear_pr_review(&PrRef)`
  - `interrupted_sends() -> Result<usize>` (turns `sending` into `unknown`), `prune_prs(before: i64) -> Result<usize>`
- `StoreError::ForgeAccountNotFound(Ulid)`, `StoreError::PrReviewLocked`

- [ ] **Step 1: Write the migration**

```sql
-- Pull requests (ADR 0135). Tokens are in the OS keyring, never here.
CREATE TABLE forge_account (
  id         TEXT PRIMARY KEY,
  kind       TEXT NOT NULL,              -- 'github' | 'gitlab'
  base_url   TEXT NOT NULL,
  login      TEXT NOT NULL,
  version    TEXT,
  source     TEXT NOT NULL,              -- 'keyring' | 'gh'
  created_at INTEGER NOT NULL,
  UNIQUE (base_url, login)
);
CREATE TABLE forge_repo (
  project_id TEXT NOT NULL REFERENCES project(id),
  repo       TEXT NOT NULL DEFAULT '',   -- '' = the project folder, else a child folder
  remote     TEXT,                       -- NULL = chosen by rule
  account_id TEXT REFERENCES forge_account(id) ON DELETE SET NULL,
  PRIMARY KEY (project_id, repo)
);
CREATE TABLE pr_cache (
  account_id    TEXT NOT NULL REFERENCES forge_account(id) ON DELETE CASCADE,
  path          TEXT NOT NULL,
  number        INTEGER NOT NULL,        -- 0 = the list of the repository
  json          TEXT,                    -- PrDetail, or PrSummary[] for the list
  loaded_at     INTEGER NOT NULL,
  reviewed_head TEXT,
  checkout_task TEXT REFERENCES task(id) ON DELETE SET NULL,
  PRIMARY KEY (account_id, path, number)
);
CREATE TABLE pr_review (
  account_id        TEXT NOT NULL REFERENCES forge_account(id) ON DELETE CASCADE,
  path              TEXT NOT NULL,
  number            INTEGER NOT NULL,
  summary           TEXT NOT NULL DEFAULT '',
  verdict           TEXT NOT NULL DEFAULT 'comment',
  state             TEXT NOT NULL DEFAULT 'draft', -- draft | sending | unknown | partial
  message           TEXT,
  head              TEXT NOT NULL DEFAULT '',
  started_at        INTEGER NOT NULL DEFAULT 0,
  summary_server_id TEXT,
  PRIMARY KEY (account_id, path, number)
);
CREATE TABLE pr_draft (
  id         TEXT PRIMARY KEY,
  account_id TEXT NOT NULL,
  path       TEXT NOT NULL,
  number     INTEGER NOT NULL,
  json       TEXT NOT NULL,              -- PrDraft
  server_id  TEXT,
  created_at INTEGER NOT NULL,
  FOREIGN KEY (account_id, path, number)
    REFERENCES pr_review(account_id, path, number) ON DELETE CASCADE
);
CREATE INDEX pr_draft_review ON pr_draft(account_id, path, number, created_at);
```

- [ ] **Step 2: Write the failing tests**

In `crates/mkrew-store/src/tests.rs`:

```rust
fn forge_account(store: &Store) -> ForgeAccount {
    let account = ForgeAccount {
        id: Ulid::new(), kind: ForgeKind::Gitlab, base_url: "https://git.example.com".into(),
        login: "lan".into(), version: Some("17.1.0".into()), source: TokenSource::Keyring,
        created_at: 5, state: AccountState::Ok, message: None, synced_at: None,
    };
    store.add_forge_account(&account).unwrap();
    account
}

fn pr_draft(body: &str) -> PrDraft {
    PrDraft {
        id: Ulid::new(), author: "user".into(), body: body.into(), finished: true, anchor: None,
        quote: String::new(), head: "h1".into(), diff_hash: None, outdated: false,
    }
}

#[test]
fn a_review_survives_reopening_and_goes_with_its_account() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let account = forge_account(&store);
    let pr = PrRef { account_id: account.id, path: "acme/shop".into(), number: 12 };
    assert_eq!(store.pr_review(&pr).unwrap().review.drafts, []);
    let (first, second) = (pr_draft("one"), pr_draft("two"));
    store.save_pr_draft(&pr, &first).unwrap();
    store.save_pr_draft(&pr, &second).unwrap();
    store.save_pr_draft(&pr, &PrDraft { body: "one, better".into(), ..first.clone() }).unwrap();
    store.set_pr_review(&pr, "Looks good", Verdict::Approve).unwrap();
    store.set_draft_server_id(second.id, Some("77")).unwrap();
    drop(store);

    let store = open(&dir);
    let stored = store.pr_review(&pr).unwrap();
    assert_eq!(stored.review.summary, "Looks good");
    assert_eq!(stored.review.verdict, Verdict::Approve);
    let bodies: Vec<_> = stored.review.drafts.iter().map(|d| d.body.as_str()).collect();
    assert_eq!(bodies, ["one, better", "two"]);
    assert_eq!(stored.server_ids[&second.id], "77");
    assert_eq!(store.forge_draft_count(account.id).unwrap(), 2);
    store.remove_forge_account(account.id).unwrap();
    assert_eq!(store.forge_draft_count(account.id).unwrap(), 0);
}

#[test]
fn a_review_being_sent_cannot_be_edited_and_a_restart_makes_it_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let pr = PrRef { account_id: forge_account(&store).id, path: "acme/shop".into(), number: 1 };
    let draft = pr_draft("x");
    store.save_pr_draft(&pr, &draft).unwrap();
    store.begin_send(&pr, "h1", 100).unwrap();
    assert!(matches!(store.save_pr_draft(&pr, &draft), Err(StoreError::PrReviewLocked)));
    assert!(matches!(store.remove_pr_draft(&pr, draft.id), Err(StoreError::PrReviewLocked)));
    assert_eq!(store.interrupted_sends().unwrap(), 1);
    let stored = store.pr_review(&pr).unwrap();
    assert_eq!((stored.review.state, stored.started_at), (SendState::Unknown, 100));
    // Unknown is locked too: its drafts may be on the host already.
    assert!(matches!(store.save_pr_draft(&pr, &draft), Err(StoreError::PrReviewLocked)));
}

#[test]
fn old_closed_prs_go_but_not_those_with_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let account = forge_account(&store).id;
    for number in [1, 2, 3] {
        let mut detail = pr_detail(account, number, 1_000);
        detail.summary.state = if number == 3 { PrState::Open } else { PrState::Closed };
        store.save_pr_detail(&detail).unwrap();
    }
    let kept = PrRef { account_id: account, path: "acme/shop".into(), number: 2 };
    store.save_pr_draft(&kept, &pr_draft("x")).unwrap();
    assert_eq!(store.prune_prs(2_000).unwrap(), 1);
    assert!(store.pr_detail(&kept).unwrap().is_some());
}

#[test]
fn a_reload_keeps_the_reviewed_head() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let detail = pr_detail(forge_account(&store).id, 1, 10);
    store.save_pr_detail(&detail).unwrap();
    store.set_reviewed_head(&detail.summary.pr, "h1").unwrap();
    store.save_pr_detail(&detail).unwrap();
    let read = store.pr_detail(&detail.summary.pr).unwrap().unwrap();
    assert_eq!(read.reviewed_head.as_deref(), Some("h1"));
}

fn pr_detail(account_id: Ulid, number: u64, loaded_at: i64) -> PrDetail {
    PrDetail {
        summary: PrSummary {
            pr: PrRef { account_id, path: "acme/shop".into(), number }, title: "T".into(),
            author: None, url: String::new(), state: PrState::Open, draft: false,
            source_branch: "a".into(), target_branch: "main".into(), head: "h1".into(),
            updated_at: 0, ci: CiState::None, open_threads: None, needs_me: false, mine: false,
        },
        description: String::new(), base_sha: "b".into(), start_sha: "s".into(), reviewers: vec![],
        jobs: vec![], commits: vec![], threads: vec![], limits: PrLimits::default(), loaded_at,
        reviewed_head: None, checkout_task: None,
    }
}
```

- [ ] **Step 3: Run them**

Run: `cargo test -p mkrew-store -j 4 -- review closed_prs reviewed_head`

Expected: compile errors.

- [ ] **Step 4: Implement `crates/mkrew-store/src/forge.rs`**

Follow `meeting.rs` for row mapping. Enums are stored with a small helper instead of one function per enum:

```rust
//! Accounts, repository links, cached PRs and unsent reviews (ADR 0135).

use std::collections::HashMap;

use mkrew_protocol::{
    ForgeAccount, PrDetail, PrDraft, PrRef, PrReview, PrState, PrSummary, RepoRef, SendState,
    Verdict,
};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use ulid::Ulid;

use crate::{Result, Store, StoreError, corrupt, now_ms, parse_ulid};

/// An unsent review with what only the daemon needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredReview {
    pub review: PrReview,
    pub head: String,
    pub started_at: i64,
    pub summary_server_id: Option<String>,
    pub server_ids: HashMap<Ulid, String>,
}

/// The snake_case name serde gives a unit variant.
fn name<T: Serialize>(value: T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        // Only called with unit variants, which serialize to strings.
        _ => String::new(),
    }
}

fn named<T: DeserializeOwned>(column: &'static str, text: String) -> Result<T> {
    serde_json::from_value(text.clone().into()).map_err(|_| corrupt(column, text))
}

fn json<T: DeserializeOwned>(column: &'static str, text: String) -> Result<T> {
    // Not the text itself: a cached PR in an error message would reach the log.
    serde_json::from_str(&text).map_err(|e| corrupt(column, e.to_string()))
}

fn encode<T: Serialize>(column: &'static str, value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|e| corrupt(column, e.to_string()))
}

impl Store {
    pub fn pr_review(&self, pr: &PrRef) -> Result<StoredReview> {
        let key = (pr.account_id.to_string(), &pr.path, pr.number as i64);
        type Row = (String, String, String, Option<String>, String, i64, Option<String>);
        let row: Option<Row> = self
            .conn
            .query_row(
                "SELECT summary, verdict, state, message, head, started_at, summary_server_id
                 FROM pr_review WHERE account_id = ?1 AND path = ?2 AND number = ?3",
                params![key.0, key.1, key.2],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?)),
            )
            .optional()?;
        let (summary, verdict, state, message, head, started_at, summary_server_id) = row
            .unwrap_or((
                String::new(), name(Verdict::Comment), name(SendState::Draft), None,
                String::new(), 0, None,
            ));
        let mut stmt = self.conn.prepare(
            "SELECT id, json, server_id FROM pr_draft
             WHERE account_id = ?1 AND path = ?2 AND number = ?3 ORDER BY created_at, id",
        )?;
        let rows = stmt.query_map(params![key.0, key.1, key.2], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, Option<String>>(2)?))
        })?;
        let mut drafts = Vec::new();
        let mut server_ids = HashMap::new();
        for row in rows {
            let (id, text, server_id) = row?;
            if let Some(server_id) = server_id {
                server_ids.insert(parse_ulid("pr_draft.id", id)?, server_id);
            }
            drafts.push(json::<PrDraft>("pr_draft.json", text)?);
        }
        Ok(StoredReview {
            review: PrReview {
                pr: pr.clone(),
                summary,
                verdict: named("pr_review.verdict", verdict)?,
                state: named("pr_review.state", state)?,
                message,
                drafts,
                other_drafts: 0,
            },
            head,
            started_at,
            summary_server_id,
            server_ids,
        })
    }

    /// Creates the review row and refuses while its drafts may be on their way.
    fn editable(&self, pr: &PrRef) -> Result<()> {
        match self.pr_review(pr)?.review.state {
            SendState::Sending | SendState::Unknown => return Err(StoreError::PrReviewLocked),
            SendState::Draft | SendState::Partial => {}
        }
        self.conn.execute(
            "INSERT OR IGNORE INTO pr_review (account_id, path, number) VALUES (?1, ?2, ?3)",
            params![pr.account_id.to_string(), pr.path, pr.number as i64],
        )?;
        Ok(())
    }

    pub fn save_pr_draft(&self, pr: &PrRef, draft: &PrDraft) -> Result<()> {
        self.editable(pr)?;
        self.conn.execute(
            "INSERT INTO pr_draft (id, account_id, path, number, json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (id) DO UPDATE SET json = excluded.json",
            params![
                draft.id.to_string(), pr.account_id.to_string(), pr.path, pr.number as i64,
                encode("pr_draft.json", draft)?, now_ms()
            ],
        )?;
        Ok(())
    }

    /// Closed PRs last loaded before `before`, except those with an unsent review.
    pub fn prune_prs(&self, before: i64) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM pr_cache WHERE number > 0 AND loaded_at < ?1
               AND json_extract(json, '$.summary.state') <> 'open'
               AND NOT EXISTS (SELECT 1 FROM pr_review r WHERE r.account_id = pr_cache.account_id
                 AND r.path = pr_cache.path AND r.number = pr_cache.number)",
            [before],
        )?)
    }
}
```

The other methods, each one statement with the same key:

| Method | Statement |
|---|---|
| `forge_accounts` | `SELECT id, kind, base_url, login, version, source, created_at FROM forge_account ORDER BY created_at, id`; state fields default |
| `add_forge_account` | `INSERT ... ON CONFLICT (base_url, login) DO UPDATE SET source, version`; the caller reuses the existing id (Task 8) |
| `remove_forge_account` | `DELETE FROM forge_account WHERE id = ?1`; 0 rows = `ForgeAccountNotFound` |
| `forge_draft_count` | `SELECT COUNT(*) FROM pr_draft WHERE account_id = ?1` |
| `forge_link`, `set_forge_link` | `SELECT remote, account_id`; `INSERT ... ON CONFLICT DO UPDATE SET remote, account_id` |
| `pr_list`, `save_pr_list` | row `number = 0`, `json` = `PrSummary[]` |
| `save_pr_detail` | `INSERT ... ON CONFLICT DO UPDATE SET json, loaded_at` (never `reviewed_head`, `checkout_task`) |
| `pr_detail` | reads `json`, then overwrites `reviewed_head` and `checkout_task` from their columns; `None` when `json` is null |
| `set_reviewed_head`, `set_checkout_task` | `UPDATE pr_cache SET ...` |
| `set_pr_review` | `editable`, then `UPDATE pr_review SET summary, verdict` |
| `begin_send` | `INSERT OR IGNORE` the row, then `UPDATE pr_review SET state = 'sending', message = NULL, head = ?4, started_at = CASE WHEN state = 'draft' THEN ?5 ELSE started_at END` |
| `set_send_state` | `UPDATE pr_review SET state, message` |
| `remove_pr_draft` | `editable`, then `DELETE FROM pr_draft WHERE id = ?1` |
| `set_draft_server_id`, `set_summary_server_id` | `UPDATE ... SET server_id` / `summary_server_id`; no `editable` check, the sender calls them |
| `clear_pr_review` | `DELETE FROM pr_review` for the key; drafts cascade |
| `interrupted_sends` | `UPDATE pr_review SET state = 'unknown' WHERE state = 'sending'` |

Export `StoredReview` from `lib.rs`. `StoreError::PrReviewLocked` reads "this review is being sent; wait until Mkrew has checked what arrived".

- [ ] **Step 5: Run and commit**

Run: `cargo test -p mkrew-store -j 4`

Expected: PASS, migration count included.

```bash
git add crates/mkrew-store
git commit -m "feat(store): forge accounts, cached pull requests and review drafts (migration 0028)"
```

---

### Task 5: Git

**Files:**
- Modify: `crates/mkrew-daemon/src/git.rs` (trait and impl), `crates/mkrew-daemon/src/worktree.rs` (`create`), `crates/mkrew-daemon/src/server.rs:830`, `crates/mkrew-daemon/src/undo.rs:335` (test double)
- Test: the real-git tests in `crates/mkrew-daemon/src/git.rs`

**Interfaces:**
- Produces on `GitBackend`:
  - `remotes(&self, dir: &Path) -> io::Result<Vec<(String, String)>>` (name, fetch URL after `insteadOf`)
  - `fetch_refs(&self, dir: &Path, remote: &str, refspecs: &[String]) -> io::Result<()>`
  - `is_ancestor(&self, dir: &Path, old: &str, new: &str) -> io::Result<bool>`
  - `worktree_add(&self, dir: &Path, path: &Path, branch: &str, start: &str)` (new argument)
- `worktree::create(git, project_dir, dest, branch, start: &str)`

- [ ] **Step 1: Write the failing test**

Use the helpers the module's tests already have for a temporary repository and for running git; the names below are `repo()` and `run_git(dir, args)`, adapt them to the existing ones.

```rust
    #[test]
    fn fetching_a_pr_changes_nothing_the_user_sees() {
        let origin = repo();
        run_git(origin.path(), &["switch", "-c", "feature"]);
        std::fs::write(origin.path().join("new.txt"), "x\n").unwrap();
        run_git(origin.path(), &["add", "."]);
        run_git(origin.path(), &["commit", "-m", "feature"]);
        let head = run_git(origin.path(), &["rev-parse", "HEAD"]);
        run_git(origin.path(), &["update-ref", "refs/pull/12/head", "HEAD"]);
        run_git(origin.path(), &["switch", "-"]);

        let clone = tempfile::tempdir().unwrap();
        let url = origin.path().to_str().unwrap();
        run_git(clone.path(), &["clone", "--quiet", url, "."]);
        let seen = |dir: &Path| {
            ["status --porcelain", "rev-parse HEAD", "branch --all", "tag"]
                .map(|c| run_git(dir, &c.split(' ').collect::<Vec<_>>()))
        };
        let before = seen(clone.path());

        let git = ShellGit::default();
        assert_eq!(git.remotes(clone.path()).unwrap()[0].0, "origin");
        let spec = "+refs/pull/12/head:refs/mkrew/pr/k/12/head".to_owned();
        git.fetch_refs(clone.path(), "origin", std::slice::from_ref(&spec)).unwrap();
        assert_eq!(seen(clone.path()), before);
        assert!(!clone.path().join(".git/FETCH_HEAD").exists());
        let got = git.commit_of(clone.path(), "refs/mkrew/pr/k/12/head").unwrap();
        assert_eq!(got.as_deref(), Some(head.trim()));
        assert!(git.is_ancestor(clone.path(), "HEAD", head.trim()).unwrap());
        assert!(!git.is_ancestor(clone.path(), head.trim(), "HEAD").unwrap());

        // A force push replaces the ref.
        run_git(origin.path(), &["update-ref", "refs/pull/12/head", "HEAD"]);
        git.fetch_refs(clone.path(), "origin", &[spec]).unwrap();
        assert_ne!(git.commit_of(clone.path(), "refs/mkrew/pr/k/12/head").unwrap(), got);

        let dest = clone.path().join("wt");
        git.worktree_add(clone.path(), &dest, "mkrew/review", head.trim()).unwrap();
        assert!(dest.join("new.txt").exists());
    }
```

Use the real name of the `GitBackend` implementation in `git.rs` instead of `ShellGit`.

- [ ] **Step 2: Run it**

Run: `cargo test -p mkrew-daemon --lib -j 4 fetching_a_pr`

Expected: compile errors.

- [ ] **Step 3: Implement**

```rust
    fn remotes(&self, dir: &Path) -> io::Result<Vec<(String, String)>> {
        let mut command = view_git(dir);
        command.args(["remote", "-v"]);
        let out = run(command)?;
        Ok(String::from_utf8_lossy(&out)
            .lines()
            .filter_map(|line| {
                let (name, rest) = line.split_once('\t')?;
                Some((name.to_owned(), rest.strip_suffix(" (fetch)")?.to_owned()))
            })
            .collect())
    }

    fn fetch_refs(&self, dir: &Path, remote: &str, refspecs: &[String]) -> io::Result<()> {
        let mut command = network_git(dir);
        // An SSH key that asks for a passphrase or a host check would wait forever.
        if std::env::var_os("GIT_SSH_COMMAND").is_none() {
            command.env("GIT_SSH_COMMAND", "ssh -o BatchMode=yes");
        }
        command
            .args(["fetch", "--quiet", "--no-tags", "--no-write-fetch-head"])
            .args(["--no-recurse-submodules", "--"])
            .arg(remote)
            .args(refspecs);
        run(command).map(drop)
    }

    fn is_ancestor(&self, dir: &Path, old: &str, new: &str) -> io::Result<bool> {
        let output = view_git(dir)
            .args(["merge-base", "--is-ancestor", old, new])
            .output()?;
        // 1 = no; anything else also means the old commit is gone.
        Ok(output.status.success())
    }
```

`GIT_SSH_COMMAND` in the environment hides the user's `core.sshCommand`: read it first with `git config --get core.sshCommand` and leave the variable unset when it has a value.

`worktree_add` ends in `.arg(start)` instead of `.arg("HEAD")`; `worktree::create` passes `start` through; `server.rs` and `undo.rs` are updated (`"HEAD"`).
Update the trait's doc comments, naming ADR 0135 for the refs under `refs/mkrew/pr/`.

- [ ] **Step 4: Run and commit**

Run: `cargo test -p mkrew-daemon --lib -j 4 -- git worktree undo`

Expected: PASS.

```bash
git add crates/mkrew-daemon/src/git.rs crates/mkrew-daemon/src/worktree.rs crates/mkrew-daemon/src/server.rs crates/mkrew-daemon/src/undo.rs
git commit -m "feat(daemon): fetch pull request refs without touching the user's repository"
```

---

### Task 6: HTTP, the `Forge` trait and the GitHub client (reads)

**Files:**
- Create: `crates/mkrew-daemon/src/forge/mod.rs`, `http.rs`, `github.rs`, `fake.rs`
- Modify: `crates/mkrew-daemon/src/lib.rs` (`mod forge;`), `crates/mkrew-daemon/Cargo.toml`

**Interfaces:**
- Consumes: Task 2 types.
- Produces: `ForgeError`, trait `Forge`, `Identity { login, version }`, `http::{Http, Intent, Reply, origin}`, `github::GitHub::new(Http)`, `fake::Host`.

- [ ] **Step 1: Add the dependency**

In `crates/mkrew-daemon/Cargo.toml`, plus `ring = "0.17"` if it is not yet a direct dependency (Task 7 needs SHA-1 for GitLab's line codes; ring is already in the lock file):

```toml
# Pull requests (ADR 0135). `platform-verifier`: a self-hosted GitLab may have a company CA.
ureq = { version = "3.4.2", default-features = false, features = ["rustls", "platform-verifier"] }
```

- [ ] **Step 2: Write the trait and the errors**

`crates/mkrew-daemon/src/forge/mod.rs`:

```rust
//! Pull requests of GitHub and GitLab (ADR 0135). Clients block: call them in `spawn_blocking`.

#[cfg(test)]
pub mod fake;
pub mod github;
pub mod http;

use mkrew_protocol::{
    AccountState, MergeMethod, PrAnchor, PrDetail, PrDraft, PrRef, PrSummary, Verdict,
};
use ulid::Ulid;

/// Messages are user copy and never hold a token or a response body.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForgeError {
    /// Nothing reached the host.
    #[error("{0} cannot be reached")]
    Offline(String),
    #[error("the certificate of {0} is not trusted by this computer")]
    Untrusted(String),
    #[error("sign in to {0} again")]
    SignedOut(String),
    #[error("{host} asks to wait before the next request")]
    Limited { host: String, until: i64 },
    #[error("{0}")]
    Refused(String),
    #[error("the pull request has new commits")]
    HeadMoved,
    #[error("could not read the answer of {host} ({field})")]
    Unreadable { host: String, field: String },
    /// A write went out and its answer did not come back.
    #[error("the connection to {0} was cut while sending")]
    Lost(String),
}

impl ForgeError {
    /// What the account's state becomes; `None` = it says nothing about the account.
    pub fn account_state(&self) -> Option<AccountState> {
        Some(match self {
            Self::Offline(_) | Self::Lost(_) => AccountState::Offline,
            Self::Untrusted(_) => AccountState::Untrusted,
            Self::SignedOut(_) => AccountState::SignedOut,
            Self::Limited { .. } => AccountState::Limited,
            Self::Refused(_) | Self::HeadMoved | Self::Unreadable { .. } => return None,
        })
    }
}

pub type Result<T, E = ForgeError> = std::result::Result<T, E>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub login: String,
    pub version: Option<String>,
}

/// A review on its way to the host.
#[derive(Debug, Clone)]
pub struct Outgoing {
    pub pr: PrRef,
    pub head: String,
    pub base_sha: String,
    pub start_sha: String,
    pub summary: String,
    pub verdict: Verdict,
    /// Unix ms when this review was first sent.
    pub started_at: i64,
    /// With the server id once the host has it as a draft note (GitLab).
    pub drafts: Vec<(PrDraft, Option<String>)>,
    pub summary_server_id: Option<String>,
}

/// Progress that must be saved before the next request goes out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Staged(Ulid, String),
    SummaryStaged(String),
    /// Every comment and the summary are visible to others.
    Published,
    Verdict,
}

/// What a check after a lost answer found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Arrived {
    pub staged: Vec<(Ulid, String)>,
    pub summary_staged: Option<String>,
    pub published: Vec<Ulid>,
    pub summary_published: bool,
    pub verdict: bool,
}

/// One account on one host.
pub trait Forge: Send + Sync {
    /// Who the token belongs to; refuses a token that may not write, when the host tells.
    fn identity(&self) -> Result<Identity>;
    /// The repository exists and the account may read it.
    fn can_read(&self, path: &str) -> Result<bool>;
    /// Open PRs, newest change first.
    fn list(&self, account: Ulid, path: &str) -> Result<Vec<PrSummary>>;
    fn detail(&self, pr: &PrRef) -> Result<PrDetail>;
    fn head(&self, pr: &PrRef) -> Result<String>;
    /// Draft notes on the host that Mkrew did not write.
    fn other_drafts(&self, pr: &PrRef, ours: &[String]) -> Result<u32>;
    /// Sends what `review` still lacks; `saved` stores each step before the next request.
    fn send(&self, review: &Outgoing, saved: &mut dyn FnMut(Step) -> Result<()>) -> Result<()>;
    fn arrived(&self, review: &Outgoing) -> Result<Arrived>;
    /// Deletes draft notes that nobody else has seen; one that is gone already is fine.
    fn withdraw(&self, pr: &PrRef, server_ids: &[String]) -> Result<()>;
    fn comment(&self, pr: &PrRef, at: Option<(&PrAnchor, &PrDetail)>, body: &str) -> Result<()>;
    fn reply(&self, pr: &PrRef, thread: &str, body: &str) -> Result<()>;
    fn resolve(&self, pr: &PrRef, thread: &str, resolved: bool) -> Result<()>;
    fn merge(&self, pr: &PrRef, head: &str, method: MergeMethod, delete_branch: bool) -> Result<()>;
    /// `refs/pull/12/head`.
    fn head_ref(&self, number: u64) -> String;
}
```

Until Tasks 10 and 11, the write methods of a client return `ForgeError::Refused("not available yet".into())`; those tasks replace every one of them.

- [ ] **Step 3: Write the scripted host**

`fake.rs`, used by the client, submit and handler tests:

```rust
//! A loopback host that answers from a script and records what it was asked.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub method: String,
    pub path: String,
    pub headers: String,
    pub body: serde_json::Value,
}

/// What to answer; `Cut` handles the request and closes without an answer.
pub enum Say {
    Json(u16, serde_json::Value),
    Head(u16, Vec<(&'static str, String)>, serde_json::Value),
    Cut(serde_json::Value),
}

type Script = dyn FnMut(&Asked) -> Say + Send;

pub struct Host {
    pub url: String,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Host {
    pub fn start(script: impl FnMut(&Asked) -> Say + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&asked);
        let script: Arc<Mutex<Box<Script>>> = Arc::new(Mutex::new(Box::new(script)));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let (log, script) = (Arc::clone(&log), Arc::clone(&script));
                std::thread::spawn(move || answer(stream, &log, &script));
            }
        });
        Self { url, asked }
    }

    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }
}

fn answer(stream: TcpStream, log: &Mutex<Vec<Asked>>, script: &Mutex<Box<Script>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut first = String::new();
    if reader.read_line(&mut first).unwrap_or(0) == 0 {
        return;
    }
    let mut headers = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line.trim().is_empty() {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        headers.push_str(&lower);
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let mut words = first.split_whitespace();
    let asked = Asked {
        method: words.next().unwrap().into(),
        path: words.next().unwrap().into(),
        headers,
        body: serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null),
    };
    let say = (script.lock().unwrap())(&asked);
    log.lock().unwrap().push(asked);
    let (status, extra, value) = match say {
        Say::Json(status, value) => (status, Vec::new(), value),
        Say::Head(status, extra, value) => (status, extra, value),
        Say::Cut(_) => return,
    };
    let text = value.to_string();
    let mut out = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n", text.len());
    for (name, value) in extra {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str("\r\n");
    out.push_str(&text);
    let _ = (&stream).write_all(out.as_bytes());
}
```

Task 8's daemon e2e needs the same host in another crate target: include it there with `#[path = "../../src/forge/fake.rs"] mod fake;`.

- [ ] **Step 4: Write the failing tests**

At the end of `http.rs`:

```rust
#[cfg(test)]
mod tests {
    use mkrew_protocol::Secret;
    use serde_json::json;

    use super::*;
    use crate::forge::fake::{Host, Say};

    fn http(url: &str) -> Http {
        Http::new(url, Auth::Bearer(Secret("tok-123".into()))).unwrap()
    }

    #[test]
    fn only_https_or_loopback_is_an_origin() {
        assert_eq!(origin("https://git.example.com/").unwrap(), "https://git.example.com");
        assert_eq!(origin("git.example.com").unwrap(), "https://git.example.com");
        assert_eq!(origin("http://127.0.0.1:9/").unwrap(), "http://127.0.0.1:9");
        for bad in ["http://git.example.com", "http://127.0.0.1.example.com", "https://u:p@git.example.com",
            "ftp://git.example.com", "https://git.example.com/?x=1", ""]
        {
            assert!(origin(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn statuses_become_error_classes_without_the_token() {
        let cases = [
            (401, json!({}), "sign in"),
            (404, json!({"message": "404 Project Not Found"}), "404 Project Not Found"),
            (409, json!({"message": "SHA does not match"}), "new commits"),
        ];
        for (status, body, wanted) in cases {
            let host = Host::start(move |_| Say::Json(status, body.clone()));
            let error = http(&host.url).get("/x").unwrap_err();
            assert!(error.to_string().contains(wanted), "{status}: {error}");
            assert!(!format!("{error:?}").contains("tok-123"));
        }
    }

    #[test]
    fn a_rate_limit_names_its_end() {
        let host = Host::start(|_| {
            Say::Head(403, vec![("x-ratelimit-remaining", "0".into()), ("x-ratelimit-reset", "2000000000".into())], json!({}))
        });
        let error = http(&host.url).get("/x").unwrap_err();
        assert!(matches!(error, ForgeError::Limited { until: 2_000_000_000_000, .. }), "{error:?}");
    }

    #[test]
    fn a_cut_write_is_lost_and_a_cut_read_is_offline() {
        let host = Host::start(|_| Say::Cut(json!(null)));
        let http = http(&host.url);
        assert!(matches!(http.get("/x"), Err(ForgeError::Offline(_))));
        assert!(matches!(http.send("POST", "/x", Some(json!({})), Intent::Write), Err(ForgeError::Lost(_))));
        // The write went out once: nothing repeats it.
        assert_eq!(host.asked().iter().filter(|a| a.method == "POST").count(), 1);
    }

    #[test]
    fn a_closed_port_is_offline_also_for_a_write() {
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let http = http(&format!("http://127.0.0.1:{port}"));
        assert!(matches!(http.send("POST", "/x", None, Intent::Write), Err(ForgeError::Offline(_))));
    }

    #[test]
    fn a_redirect_to_another_host_never_gets_the_token() {
        let other = Host::start(|_| Say::Json(200, json!({})));
        let target = format!("{}/x", other.url);
        let host = Host::start(move |_| Say::Head(302, vec![("location", target.clone())], json!({})));
        assert!(matches!(http(&host.url).get("/x"), Err(ForgeError::Refused(_))));
        assert_eq!(other.asked(), []);
    }
}
```

At the end of `github.rs`, with `const LIST: &str` and `const DETAIL: &str` holding answers shaped like the queries of Step 6:

```rust
#[cfg(test)]
mod tests {
    use mkrew_protocol::{CiState, MergeMethod, ReviewState, Secret, Verdict};
    use serde_json::{Value, json};

    use super::*;
    use crate::forge::fake::{Host, Say};
    use crate::forge::http::Auth;

    fn node(number: u64) -> Value {
        json!({
            "number": number, "title": "Add retry", "url": "https://github.com/acme/shop/pull/12",
            "state": "OPEN", "isDraft": false, "updatedAt": "2026-12-01T10:00:00Z",
            "headRefName": "retry", "baseRefName": "main", "headRefOid": "h1", "baseRefOid": "m1",
            "author": {"login": "minh"},
            "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "FAILURE"}}}]}
        })
    }

    fn detail() -> Value {
        let mut pr = node(12);
        pr["body"] = json!("Why");
        pr["mergeStateStatus"] = json!("BLOCKED");
        pr["viewerCanMergeAsAdmin"] = json!(false);
        pr["reviewRequests"] = json!({"nodes": [{"requestedReviewer": {"login": "lan"}}]});
        pr["latestReviews"] = json!({"nodes": [{"author": {"login": "hoa"}, "state": "APPROVED"}]});
        pr["allCommits"] = json!({"nodes": [{"commit": {
            "oid": "h1", "messageHeadline": "Add retry", "committedDate": "2026-12-01T09:00:00Z",
            "author": {"name": "Minh"}}}]});
        pr["comments"] = json!({"nodes": []});
        pr["reviews"] = json!({"nodes": []});
        pr["reviewThreads"] = json!({"pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": [{
            "id": "T1", "isResolved": false, "isOutdated": false, "path": "src/pay.rs",
            "line": 12, "startLine": 11, "diffSide": "RIGHT", "startDiffSide": "RIGHT",
            "comments": {"nodes": [{"databaseId": 5, "body": "Why?", "createdAt": "2026-12-01T10:00:00Z",
                "author": {"login": "lan"}}]}}]});
        json!({"data": {"viewer": {"login": "lan"}, "repository": {
            "mergeCommitAllowed": true, "squashMergeAllowed": true, "rebaseMergeAllowed": false,
            "deleteBranchOnMerge": true, "viewerPermission": "WRITE", "pullRequest": pr}}})
    }

    fn client(answer: Value) -> (Host, GitHub) {
        let compare = json!({"merge_base_commit": {"sha": "b1"}});
        let host = Host::start(move |asked| {
            Say::Json(200, if asked.path.contains("/compare/") { compare.clone() } else { answer.clone() })
        });
        let http = Http::new(&host.url, Auth::Bearer(Secret("t".into()))).unwrap();
        (host, GitHub::new(http))
    }

    fn pr() -> PrRef {
        PrRef { account_id: Ulid::from_parts(1, 1), path: "acme/shop".into(), number: 12 }
    }

    #[test]
    fn a_list_marks_what_needs_me_and_what_is_mine() {
        let mut mine = node(13);
        mine["author"]["login"] = json!("lan");
        let (_host, github) = client(json!({"data": {
            "viewer": {"login": "lan"},
            "repository": {"pullRequests": {"nodes": [node(12), mine], "pageInfo": {"hasNextPage": false, "endCursor": null}}},
            "asked": {"nodes": [{"number": 12}]}}}));
        let list = github.list(pr().account_id, "acme/shop").unwrap();
        assert_eq!((list[0].needs_me, list[0].mine, list[0].ci), (true, false, CiState::Failed));
        assert_eq!((list[1].needs_me, list[1].mine), (false, true));
    }

    #[test]
    fn a_detail_has_threads_reviewers_and_reasons() {
        let (_host, github) = client(detail());
        let got = github.detail(&pr()).unwrap();
        assert_eq!((got.base_sha.as_str(), got.start_sha.as_str()), ("b1", "m1"));
        let anchor = got.threads[0].anchor.as_ref().unwrap();
        assert_eq!((anchor.start.new, anchor.end.new, anchor.end.old), (Some(11), Some(12), None));
        assert!(got.threads[0].comments[0].mine);
        assert_eq!(got.reviewers[0].state, ReviewState::Waiting);
        assert!(got.limits.merge.unwrap().contains("rules"));
        assert_eq!(got.limits.merge_methods, [MergeMethod::Merge, MergeMethod::Squash]);
        assert_eq!(got.limits.summary_for, [Verdict::Comment, Verdict::RequestChanges]);
        assert_eq!(got.limits.approve, None);
    }

    #[test]
    fn my_own_pr_cannot_be_approved() {
        let mut answer = detail();
        answer["data"]["repository"]["pullRequest"]["author"]["login"] = json!("lan");
        let (_host, github) = client(answer);
        let limits = github.detail(&pr()).unwrap().limits;
        assert!(limits.approve.unwrap().contains("your own"));
        assert!(limits.request_changes.is_some());
    }

    #[test]
    fn a_deleted_author_and_fork_still_load() {
        let mut answer = detail();
        let pull = &mut answer["data"]["repository"]["pullRequest"];
        pull["author"] = json!(null);
        pull["headRepository"] = json!(null);
        pull["reviewThreads"]["nodes"][0]["comments"]["nodes"][0]["author"] = json!(null);
        pull["commits"]["nodes"][0]["commit"]["statusCheckRollup"] = json!(null);
        let (_host, github) = client(answer);
        let got = github.detail(&pr()).unwrap();
        assert_eq!((got.summary.author, got.summary.ci), (None, CiState::None));
    }

    #[test]
    fn a_missing_field_is_named_and_a_graphql_error_is_shown() {
        let mut answer = detail();
        answer["data"]["repository"]["pullRequest"].as_object_mut().unwrap().remove("headRefOid");
        let (_host, github) = client(answer);
        assert!(github.detail(&pr()).unwrap_err().to_string().contains("headRefOid"));
        let (_host, github) = client(json!({"data": null, "errors": [{"message": "Could not resolve to a Repository"}]}));
        assert_eq!(github.detail(&pr()).unwrap_err().to_string(), "Could not resolve to a Repository");
    }
}
```

- [ ] **Step 5: Implement `http.rs`**

```rust
//! One origin, one token, and the error classes both hosts share.

use std::time::Duration;

use mkrew_protocol::Secret;
use serde_json::Value;
use ureq::http::{self, HeaderMap};
use ureq::tls::{RootCerts, TlsConfig};

use super::{ForgeError, Result};

const CONNECT: Duration = Duration::from_secs(10);
const TOTAL: Duration = Duration::from_secs(30);
const MAX_BODY: u64 = 20 * 1024 * 1024;
const MAX_REDIRECTS: usize = 3;

pub enum Auth {
    /// GitHub.
    Bearer(Secret),
    /// GitLab.
    PrivateToken(Secret),
}

/// Whether a lost answer may have changed something. A GraphQL query is a POST that reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Read,
    Write,
}

pub struct Reply {
    pub headers: HeaderMap,
    pub body: Value,
}

pub struct Http {
    agent: ureq::Agent,
    origin: String,
    auth: Auth,
}

/// The origin a token may go to: https, or http on this computer (tests).
pub fn origin(url: &str) -> Result<String, String> {
    let url = url.trim().trim_end_matches('/');
    let full = if url.contains("://") { url.to_owned() } else { format!("https://{url}") };
    let uri: http::Uri = full.parse().map_err(|_| "Enter the address of the server.".to_owned())?;
    let host = uri.host().unwrap_or_default();
    let loopback = host == "127.0.0.1" || host == "localhost";
    match uri.scheme_str() {
        _ if host.is_empty() => Err("Enter the address of the server.".into()),
        Some("https") => Ok(()),
        Some("http") if loopback => Ok(()),
        _ => Err("The address must start with https://, so the token stays private.".to_owned()),
    }?;
    if uri.authority().is_some_and(|a| a.as_str().contains('@')) || uri.query().is_some() {
        return Err("Enter only the address, without a user name or a query.".into());
    }
    Ok(full.trim_end_matches('/').to_ascii_lowercase())
}

impl Http {
    pub fn new(base_url: &str, auth: Auth) -> Result<Self> {
        let origin = origin(base_url).map_err(ForgeError::Refused)?;
        let agent = ureq::Agent::config_builder()
            .tls_config(TlsConfig::builder().root_certs(RootCerts::PlatformVerifier).build())
            .timeout_connect(Some(CONNECT))
            .timeout_global(Some(TOTAL))
            .http_status_as_error(false)
            // Followed by hand, for reads on the same origin only.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .user_agent(concat!("mkrew/", env!("CARGO_PKG_VERSION")))
            .build()
            .into();
        Ok(Self { agent, origin, auth })
    }

    pub fn host(&self) -> String {
        mkrew_core::forge::host_of(&self.origin).to_owned()
    }

    pub fn get(&self, path: &str) -> Result<Reply> {
        self.send("GET", path, None, Intent::Read)
    }

    /// `path` starts with `/`.
    pub fn send(&self, method: &str, path: &str, body: Option<Value>, intent: Intent) -> Result<Reply> {
        let mut url = format!("{}{path}", self.origin);
        for _ in 0..=MAX_REDIRECTS {
            let (status, headers, body) = self.once(method, &url, body.as_ref(), intent)?;
            if !(300..400).contains(&status) {
                return self.checked(status, headers, body, intent);
            }
            let to = headers.get("location").and_then(|v| v.to_str().ok()).unwrap_or_default();
            let next = if to.starts_with('/') { format!("{}{to}", self.origin) } else { to.to_owned() };
            if intent == Intent::Write || !next.starts_with(&format!("{}/", self.origin)) {
                break;
            }
            url = next;
        }
        Err(ForgeError::Refused(format!(
            "{} sent the request to another address; check the address of the server",
            self.host()
        )))
    }

    fn once(&self, method: &str, url: &str, body: Option<&Value>, intent: Intent) -> Result<(u16, HeaderMap, Value)> {
        let (name, token) = match &self.auth {
            Auth::Bearer(token) => ("authorization", format!("Bearer {}", token.0)),
            Auth::PrivateToken(token) => ("private-token", token.0.clone()),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(url)
            .header(name, token)
            .header("accept", "application/json")
            .header("content-type", "application/json")
            .body(body.map(Value::to_string).unwrap_or_default().into_bytes())
            .map_err(|_| ForgeError::Refused("the request has an invalid address".into()))?;
        let mut answer = self.agent.run(request).map_err(|e| self.transport(&e, intent))?;
        let status = answer.status().as_u16();
        let headers = answer.headers().clone();
        let text = answer
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_string()
            .map_err(|e| self.transport(&e, intent))?;
        // An error page may be HTML; a good answer that is not JSON fails where it is read.
        Ok((status, headers, serde_json::from_str(&text).unwrap_or(Value::Null)))
    }

    fn checked(&self, status: u16, headers: HeaderMap, body: Value, intent: Intent) -> Result<Reply> {
        let host = self.host();
        let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
        let spent = header("x-ratelimit-remaining") == Some("0") || header("ratelimit-remaining") == Some("0");
        Err(match status {
            200..=299 => return Ok(Reply { headers, body }),
            401 => ForgeError::SignedOut(host),
            403 | 429 if spent || status == 429 || header("retry-after").is_some() => {
                let now = crate::now_ms();
                let seconds = |name: &str| header(name).and_then(|v| v.parse::<i64>().ok());
                let until = seconds("retry-after")
                    .map(|s| now + s * 1000)
                    .or_else(|| seconds("x-ratelimit-reset").or(seconds("ratelimit-reset")).map(|s| s * 1000))
                    .unwrap_or(now + 60_000);
                ForgeError::Limited { host, until }
            }
            409 => ForgeError::HeadMoved,
            500.. if intent == Intent::Write => ForgeError::Lost(host),
            500.. => ForgeError::Offline(host),
            _ => ForgeError::Refused(reason(&body).unwrap_or_else(|| format!("{host} answered {status}"))),
        })
    }

    fn transport(&self, error: &ureq::Error, intent: Intent) -> ForgeError {
        use ureq::{Error, Timeout};
        let host = self.host();
        tracing::debug!(%host, "forge request failed: {error}");
        match error {
            Error::HostNotFound
            | Error::ConnectionFailed
            | Error::Timeout(Timeout::Resolve | Timeout::Connect) => ForgeError::Offline(host),
            Error::Rustls(_) | Error::Tls(_) => ForgeError::Untrusted(host),
            Error::Io(e) if is_tls(e) => ForgeError::Untrusted(host),
            Error::Io(e) if e.kind() == std::io::ErrorKind::ConnectionRefused => ForgeError::Offline(host),
            _ if intent == Intent::Write => ForgeError::Lost(host),
            _ => ForgeError::Offline(host),
        }
    }
}

fn is_tls(error: &std::io::Error) -> bool {
    error.get_ref().is_some_and(|e| e.is::<rustls::Error>())
}

/// The host's own words: `message` (a text, or GitLab's map of lists) or `error`.
fn reason(body: &Value) -> Option<String> {
    let message = body.get("message").or_else(|| body.get("error"))?;
    let mut text = match message {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    if let Some(first) = body["errors"].get(0) {
        let detail = first.as_str().or_else(|| first["message"].as_str());
        text = detail.map_or(text.clone(), |d| format!("{text}: {d}"));
    }
    Some(text.chars().take(300).collect())
}
```

If the installed ureq names a variant differently, follow its docs (docs.rs, version of `Cargo.lock`) and keep the classes: nothing sent = `Offline`, certificate = `Untrusted`, a write that may have arrived = `Lost`.
If `now_ms` lives elsewhere in the daemon, use that one.

- [ ] **Step 6: Implement the reads of `github.rs`**

github.com uses `https://api.github.com` for REST and GraphQL: `GitHub::new` gets an `Http` for that origin, and Task 8 maps `https://github.com` to it.
Fixtures and answers are read through one helper that names a missing field:

```rust
/// `value[path]` as `T`, or [`ForgeError::Unreadable`] naming the field.
pub(super) fn field<T: DeserializeOwned>(host: &str, value: &Value, path: &str) -> Result<T> {
    let found = path.split('.').fold(value, |v, key| &v[key]);
    serde_json::from_value(found.clone())
        .map_err(|_| ForgeError::Unreadable { host: host.into(), field: path.into() })
}
```

Put `field`, `time(&str) -> i64` (RFC 3339 to Unix ms with `chrono`, 0 when it does not parse) in `mod.rs`; GitLab uses them too.

Queries:

```rust
const SUMMARY: &str = "fragment S on PullRequest { number title url state isDraft updatedAt \
  headRefName baseRefName headRefOid baseRefOid author { login } \
  commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } }";

const LIST: &str = "query($owner: String!, $name: String!, $asked: String!, $after: String) { \
  viewer { login } \
  repository(owner: $owner, name: $name) { pullRequests(states: OPEN, first: 50, after: $after, \
    orderBy: {field: UPDATED_AT, direction: DESC}) { nodes { ...S } pageInfo { hasNextPage endCursor } } } \
  asked: search(type: ISSUE, first: 100, query: $asked) { nodes { ... on PullRequest { number } } } }";

const DETAIL: &str = "query($owner: String!, $name: String!, $number: Int!, $after: String) { \
  viewer { login } \
  repository(owner: $owner, name: $name) { mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed \
    deleteBranchOnMerge viewerPermission pullRequest(number: $number) { ...S body mergeStateStatus \
      reviewRequests(first: 50) { nodes { requestedReviewer { ... on User { login } ... on Team { name } } } } \
      latestReviews(first: 50) { nodes { author { login } state } } \
      allCommits: commits(first: 100) { nodes { commit { oid messageHeadline committedDate author { name } } } } \
      checks: commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100) { nodes { \
        ... on CheckRun { name status conclusion detailsUrl } ... on StatusContext { context state targetUrl } } } } } } } \
      comments(last: 100) { nodes { id body createdAt author { login } } } \
      reviews(last: 100) { nodes { id body createdAt author { login } } } \
      reviewThreads(first: 100, after: $after) { pageInfo { hasNextPage endCursor } nodes { \
        id isResolved isOutdated path line startLine diffSide startDiffSide \
        comments(first: 100) { nodes { databaseId body createdAt author { login } } } } } } } }";
```

`asked` is `repo:<path> is:open is:pr draft:false review-requested:@me`; GitHub removes the request when the user reviews, so this is "not reviewed since asked".

Mapping rules:

| Field | Rule |
|---|---|
| `ci` | `SUCCESS` passed; `FAILURE`, `ERROR` failed; `PENDING`, `EXPECTED` running; null none |
| `base_sha` | `GET /repos/<path>/compare/<baseRefOid>...<headRefOid>?per_page=1`, `merge_base_commit.sha` |
| `start_sha` | `baseRefOid` |
| reviewers | `reviewRequests` as `Waiting` first (a team by name), then `latestReviews`: `APPROVED`, `CHANGES_REQUESTED`, else `Commented`; a login in both is `Waiting` |
| thread anchor | `RIGHT` fills `new`, `LEFT` fills `old`; no `startLine` = same as the end; `line` null = `outdated: true` and an anchor with the path and both numbers `None` |
| general comments | `comments`, and `reviews` with a non-empty body, each a thread with `anchor: None`, `resolvable: false` |
| `limits.approve`, `request_changes` | `Some("You cannot review your own pull request.")` when mine |
| `limits.merge` by `mergeStateStatus` | `CLEAN`, `UNSTABLE`, `HAS_HOOKS` allowed; `BLOCKED` "The repository's rules do not allow it yet (approvals or checks)."; `BEHIND` "The branch is behind its target."; `DIRTY` "It has conflicts with its target."; `DRAFT` "It is a draft."; else "GitHub is still checking it." |
| merge permission | `viewerPermission` other than `ADMIN`, `MAINTAIN`, `WRITE`: "You cannot merge in this repository." |

GraphQL answers with `errors` and no usable `data.repository` become `Refused(errors[0].message)`.
`identity` is `GET /user`; the header `x-oauth-scopes` is present for classic tokens only, and then must contain `repo`, else `Refused("The token needs the scope repo.")`.
`can_read` is `GET /repos/<path>`: `Refused` = `false`, other errors pass through.
`head` asks only for `headRefOid`. `other_drafts` is 0. `head_ref` is `refs/pull/<n>/head`.
A path is split at its first `/` into owner and name; each URL part is percent-encoded.

- [ ] **Step 7: Run and commit**

Run: `cargo test -p mkrew-daemon --lib -j 4 forge`

Expected: PASS.

```bash
git add crates/mkrew-daemon/Cargo.toml Cargo.lock crates/mkrew-daemon/src/forge crates/mkrew-daemon/src/lib.rs
git commit -m "feat(daemon): read pull requests from GitHub"
```

---

### Task 7: The GitLab client (reads)

**Files:**
- Create: `crates/mkrew-daemon/src/forge/gitlab.rs`
- Modify: `crates/mkrew-daemon/src/forge/mod.rs`

**Interfaces:**
- Consumes: Task 6; the facts of Task 1.
- Produces: `gitlab::GitLab::new(http: Http, login: String, version: Option<String>)`, `gitlab::position(&PrAnchor, base, start, head) -> Value`, `gitlab::at_least(version: Option<&str>, major: u32, minor: u32) -> bool`.

- [ ] **Step 1: Write the failing tests**

```rust
#[cfg(test)]
mod tests {
    use mkrew_protocol::{CiState, LineRef, MergeMethod, PrAnchor, ReviewState, Secret};
    use serde_json::{Value, json};

    use super::*;
    use crate::forge::fake::{Asked, Host, Say};
    use crate::forge::http::Auth;

    fn mr(iid: u64) -> Value {
        json!({
            "iid": iid, "title": "Add retry", "web_url": "https://git.example.com/acme/shop/-/merge_requests/12",
            "state": "opened", "draft": false, "updated_at": "2026-12-01T10:00:00.000Z",
            "source_branch": "retry", "target_branch": "main", "sha": "h1",
            "author": {"username": "minh"}, "description": "Why",
            "diff_refs": {"base_sha": "b1", "start_sha": "s1", "head_sha": "h1"},
            "detailed_merge_status": "not_approved", "user": {"can_merge": true},
            "force_remove_source_branch": true, "head_pipeline": {"id": 9, "status": "running"}
        })
    }

    fn discussion() -> Value {
        json!({"id": "d1", "individual_note": false, "notes": [{
            "id": 5, "body": "Why?", "system": false, "resolvable": true, "resolved": false,
            "created_at": "2026-12-01T10:00:00.000Z", "author": {"username": "lan"},
            "position": {"base_sha": "b1", "start_sha": "s1", "head_sha": "h1", "position_type": "text",
                "old_path": "src/pay.rs", "new_path": "src/pay.rs", "old_line": null, "new_line": 12,
                "line_range": {"start": {"type": "new", "old_line": null, "new_line": 11},
                               "end": {"type": "new", "old_line": null, "new_line": 12}}}}]})
    }

    fn answer(asked: &Asked) -> Say {
        let path = asked.path.split('?').next().unwrap();
        let mrs = "/api/v4/projects/acme%2Fshop/merge_requests";
        let one = format!("{mrs}/12");
        let body = match path {
            p if p == mrs && asked.path.contains("reviewer_username=lan") => json!([mr(12)]),
            p if p == mrs => json!([mr(12), mr(13)]),
            p if p == one => mr(12),
            p if p == format!("{one}/discussions") => json!([discussion()]),
            p if p == format!("{one}/approvals") => json!({"user_can_approve": true, "user_has_approved": false,
                "approved_by": [{"user": {"username": "hoa"}}]}),
            p if p == format!("{one}/reviewers") => json!([
                {"user": {"username": "lan"}, "state": "unreviewed"},
                {"user": {"username": "hoa"}, "state": "approved"}]),
            p if p == format!("{one}/commits") => json!([{"id": "h1", "title": "Add retry",
                "author_name": "Minh", "created_at": "2026-12-01T09:00:00.000Z"}]),
            "/api/v4/projects/acme%2Fshop/pipelines/9/jobs" => json!([{"name": "test", "status": "running", "web_url": "u"}]),
            "/api/v4/projects/acme%2Fshop" => json!({"merge_method": "ff", "squash_option": "default_off"}),
            other => panic!("unexpected {other}"),
        };
        Say::Json(200, body)
    }

    fn client(version: &str, script: impl FnMut(&Asked) -> Say + Send + 'static) -> (Host, GitLab) {
        let host = Host::start(script);
        let http = Http::new(&host.url, Auth::PrivateToken(Secret("t".into()))).unwrap();
        (host, GitLab::new(http, "lan".into(), Some(version.into())))
    }

    fn pr() -> PrRef {
        PrRef { account_id: Ulid::from_parts(1, 1), path: "acme/shop".into(), number: 12 }
    }

    #[test]
    fn a_list_marks_unreviewed_requests() {
        let (_host, gitlab) = client("17.1.0", answer);
        let list = gitlab.list(pr().account_id, "acme/shop").unwrap();
        assert_eq!(list.iter().map(|p| p.needs_me).collect::<Vec<_>>(), [true, false]);
    }

    #[test]
    fn a_detail_reads_every_part() {
        let (_host, gitlab) = client("17.1.0", answer);
        let got = gitlab.detail(&pr()).unwrap();
        assert_eq!((got.base_sha.as_str(), got.start_sha.as_str(), got.summary.ci), ("b1", "s1", CiState::Running));
        assert_eq!(got.threads[0].anchor.as_ref().unwrap().start.new, Some(11));
        assert_eq!(got.reviewers[1].state, ReviewState::Approved);
        assert!(got.limits.merge.unwrap().contains("approval"));
        assert_eq!(got.limits.merge_methods, [MergeMethod::Merge, MergeMethod::Squash]);
        assert_eq!((got.limits.request_changes, got.limits.delete_branch), (None, true));
    }

    #[test]
    fn request_changes_needs_16_9() {
        let (_host, gitlab) = client("16.8.3-ee", answer);
        assert!(gitlab.detail(&pr()).unwrap().limits.request_changes.unwrap().contains("16.9"));
        assert!(at_least(Some("16.10.0"), 16, 9));
        assert!(at_least(Some("17.0.0-pre"), 16, 9));
        assert!(!at_least(None, 16, 9));
    }

    #[test]
    fn a_thread_of_an_older_head_is_outdated() {
        let (_host, gitlab) = client("17.1.0", |asked| {
            if asked.path.contains("/discussions") {
                let mut old = discussion();
                old["notes"][0]["position"]["head_sha"] = json!("h0");
                return Say::Json(200, json!([old]));
            }
            answer(asked)
        });
        assert!(gitlab.detail(&pr()).unwrap().threads[0].outdated);
    }

    #[test]
    fn discussions_follow_the_next_page() {
        let (_host, gitlab) = client("17.1.0", |asked| {
            if asked.path.contains("/discussions") && !asked.path.contains("page=2") {
                return Say::Head(200, vec![("x-next-page", "2".into())], json!([discussion()]));
            }
            answer(asked)
        });
        assert_eq!(gitlab.detail(&pr()).unwrap().threads.len(), 2);
    }

    #[test]
    fn a_position_names_both_numbers_only_for_an_unchanged_line() {
        let anchor = |start, end| PrAnchor { old_path: "a.rs".into(), new_path: "b.rs".into(), start, end };
        let same = LineRef { old: Some(4), new: Some(6) };
        let one = position(&anchor(same, same), "b", "s", "h");
        assert_eq!((&one["old_line"], &one["new_line"]), (&json!(4), &json!(6)));
        assert_eq!(one.get("line_range"), None);
        let added = LineRef { old: None, new: Some(7) };
        let range = position(&anchor(same, added), "b", "s", "h");
        assert_eq!(range.get("old_line"), None);
        assert_eq!(range["line_range"]["end"]["type"], "new");
        assert_eq!(range["line_range"]["start"].get("type"), None);
        // sha1("b.rs")
        let code = range["line_range"]["end"]["line_code"].as_str().unwrap();
        assert!(code.len() == 40 + "_0_7".len() && code.ends_with("_7"), "{code}");
    }
}
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-daemon --lib -j 4 gitlab`

Expected: compile errors.

- [ ] **Step 3: Implement**

The parts that are easy to get wrong:

```rust
/// GitLab's name of a diff line: `<sha1 of the path>_<old>_<new>`, a missing number is 0.
// ponytail: GitLab counts on for the missing side of an added or removed line; versions that
// check it are older than the ones that ignore the code. Take the numbers from the diff if a
// server refuses a range.
fn line_code(path: &str, line: LineRef) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, path.as_bytes());
    let hex: String = digest.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    format!("{hex}_{}_{}", line.old.unwrap_or(0), line.new.unwrap_or(0))
}

fn put_line(to: &mut Value, line: LineRef) {
    if let Some(old) = line.old {
        to["old_line"] = old.into();
    }
    if let Some(new) = line.new {
        to["new_line"] = new.into();
    }
}

/// The `position` of a comment. An unchanged line has both numbers, others one.
pub fn position(anchor: &PrAnchor, base: &str, start: &str, head: &str) -> Value {
    let mut at = json!({
        "position_type": "text", "base_sha": base, "start_sha": start, "head_sha": head,
        "old_path": anchor.old_path, "new_path": anchor.new_path,
    });
    put_line(&mut at, anchor.end);
    if anchor.start != anchor.end {
        let end_of = |line: LineRef| {
            let mut end = json!({ "line_code": line_code(&anchor.new_path, line) });
            put_line(&mut end, line);
            match (line.old, line.new) {
                (None, _) => end["type"] = "new".into(),
                (_, None) => end["type"] = "old".into(),
                _ => {}
            }
            end
        };
        at["line_range"] = json!({ "start": end_of(anchor.start), "end": end_of(anchor.end) });
    }
    at
}

/// `17.1.0-ee` is at least 16.9; an unknown version is not.
pub fn at_least(version: Option<&str>, major: u32, minor: u32) -> bool {
    let mut parts = version.unwrap_or("").split(['.', '-']).map(|p| p.parse::<u32>().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0)) >= (major, minor)
}

impl GitLab {
    /// `/api/v4/projects/<encoded path>` plus `rest`.
    fn project(&self, path: &str, rest: &str) -> String {
        format!("/api/v4/projects/{}{rest}", encode(path))
    }

    /// Every page of a list, up to `pages`; `path` has no `page` parameter.
    fn all(&self, path: &str, pages: usize) -> Result<Vec<Value>> {
        let join = if path.contains('?') { '&' } else { '?' };
        let mut next = "1".to_owned();
        let mut out = Vec::new();
        for _ in 0..pages {
            let page = if next == "1" { String::new() } else { format!("&page={next}") };
            let reply = self.http.get(&format!("{path}{join}per_page=100{page}"))?;
            let Value::Array(items) = reply.body else {
                return Err(ForgeError::Unreadable { host: self.http.host(), field: "list".into() });
            };
            out.extend(items);
            match reply.headers.get("x-next-page").and_then(|v| v.to_str().ok()) {
                Some(page) if !page.is_empty() => page.clone_into(&mut next),
                _ => break,
            }
        }
        Ok(out)
    }
}
```

`encode` percent-encodes everything but letters, digits, `-`, `.`, `_`, `~` (so `/` becomes `%2F`); put it in `http.rs` and use it for GitHub's URL parts too.

Mapping rules:

| Field | Rule |
|---|---|
| list | `GET <project>/merge_requests?state=opened&scope=all&order_by=updated_at` (2 pages of 100) |
| `needs_me` | the same list with `&reviewer_username=<login>`; for each non-draft one `GET .../reviewers`, needed when the user's `state` is `unreviewed` or `review_started`. A 404 on `reviewers` (old server) counts as needed |
| `ci` | from `head_pipeline` or `pipeline`: `success` passed; `failed` failed; `created`, `pending`, `running`, `preparing`, `waiting_for_resource`, `scheduled` running; else none. A list without either is `None` |
| threads | `/discussions`; system-only discussions have `system: true` comments, `resolvable: false`; the first note's `position` with `position_type` `text` gives the anchor; `outdated` when its `head_sha` is not the current head |
| reviewers | `/reviewers`: `approved`, `requested_changes`, `reviewed`; else `Waiting` |
| `limits.approve` | mine or `user_can_approve == false`: "GitLab does not let you approve this one."; `user_has_approved`: "You already approved it." |
| `limits.request_changes` | mine: "You cannot review your own merge request."; below 16.9: "This needs GitLab 16.9 or newer." |
| `limits.merge` | `user.can_merge == false`: "You cannot merge in this project."; `mergeable` allowed; `not_approved` "It needs more approvals."; `ci_must_pass`, `ci_still_running` "Its pipeline has not passed."; `conflict`, `broken_status` "It has conflicts with its target."; `discussions_not_resolved` "It has open threads."; `draft_status` "It is a draft."; `need_rebase` "It must be rebased first."; `requested_changes` "A reviewer requested changes."; else "GitLab is still checking it." |
| merge methods | `merge` for the project's own method; plus `squash` when `squash_option` is not `never`; only `squash` when it is `always`. `Rebase` is never offered |

`detail` runs its six reads one after the other; the account's limit of 4 at a time is the hub's.
`approvals` that answers 403 or 404 leaves `approve` allowed: the host decides on the write.
`identity` reads `/api/v4/user`, `/api/v4/version`, and `/api/v4/personal_access_tokens/self`, whose `scopes` must contain `api`, else `Refused("The token needs the scope api.")`; a 404 or 400 there (another kind of token) skips the check.
`head` reads `sha` of the MR. `head_ref` is `refs/merge-requests/<n>/head`.
Compare the fixture with the shapes Task 1 printed, and change it where they differ.

- [ ] **Step 4: Run and commit**

Run: `cargo test -p mkrew-daemon --lib -j 4 forge`

Expected: PASS.

```bash
git add crates/mkrew-daemon/src/forge
git commit -m "feat(daemon): read merge requests from GitLab"
```

---

### Task 8: Accounts, links, lists and refresh

**Files:**
- Create: `crates/mkrew-daemon/src/forge/remotes.rs`, `crates/mkrew-daemon/src/forge/sync.rs`, `crates/mkrew-daemon/src/server/forge.rs`, `crates/mkrew-daemon/tests/daemon/forge.rs`
- Modify: `crates/mkrew-daemon/src/forge/mod.rs` (the hub), `crates/mkrew-daemon/src/server.rs` (field, `new`, `serve`, the job chain, `handle`), `crates/mkrew-daemon/src/db/secret.rs` (`forge_account`), `crates/mkrew-daemon/src/retention.rs` (`prune_prs`), `crates/mkrew-daemon/tests/daemon/main.rs` (`mod forge;`)

**Interfaces:**
- Consumes: Tasks 2 to 7.
- Produces:
  - `forge::Accounts::new(hub: Arc<session::Hub>, secrets: Arc<dyn SecretStore>) -> Arc<Accounts>`
  - `Accounts::run<T>(&self, account: Ulid, call: impl FnOnce(&dyn Forge) -> Result<T>) -> Result<T>`: blocking; picks the client, holds one of 4 permits, records the state, sends `forge.changed` on a state change
  - `Accounts::accounts() -> Vec<ForgeAccount>` with states; `Accounts::due(account, now) -> bool`
  - `remotes::of(git: &dyn GitBackend, aliases: &Aliases, dir: &Path) -> io::Result<Vec<ForgeRemote>>`
  - `remotes::gh_logins() -> Vec<String>`, `remotes::gh_token(login: &str) -> Option<Secret>`
  - `sync::refresh_list(accounts, store access, at: &RepoRef, force: bool) -> Result<PrList>`
  - `Daemon::forge_job(&self, request: Request) -> Result<Job, Request>` for every `forge.*` request
  - `secret::forge_account(id: Ulid) -> String` = `forge/<id>`

- [ ] **Step 1: Write the failing e2e tests**

`crates/mkrew-daemon/tests/daemon/forge.rs`. The scripted GitLab of Task 7 is moved to a function `gitlab(asked) -> Say` here, with `/api/v4/user` (`lan`), `/api/v4/version` (`17.1.0`) and `/api/v4/personal_access_tokens/self` (`["api"]`):

```rust
#[path = "../../src/forge/fake.rs"]
mod fake;

fn connect(client: &mut Client, url: &str) -> ForgeAccount {
    client.call(Request::ForgeConnect(ForgeConnectParams {
        kind: ForgeKind::Gitlab, base_url: url.into(), token: Some(Secret("tok-secret-9".into())), gh_login: None,
    })).into_result().unwrap()
}

/// A repository whose `origin` is `acme/shop` on the fake host.
fn repo_on(env: &Env, url: &str) -> PathBuf {
    let repo = env.repo();
    init_repo(&repo);
    git(&repo, &["remote", "add", "origin", &format!("{url}/acme/shop.git")]);
    repo
}

fn list(client: &mut Client, refresh: bool) -> Vec<PrList> {
    client.call(Request::ForgeList(ForgeListParams { project_id: None, refresh })).into_result().unwrap()
}

#[test]
fn connecting_a_host_shows_the_prs_of_its_workspaces() {
    let env = Env::new();
    let host = fake::Host::start(gitlab);
    let (_daemon, mut client) = env.start();
    client.add_project(&repo_on(&env, &host.url));
    assert_eq!(list(&mut client, true), []);
    let account = connect(&mut client, &host.url);
    assert_eq!((account.login.as_str(), account.version.as_deref()), ("lan", Some("17.1.0")));
    let lists = list(&mut client, true);
    assert_eq!((lists.len(), lists[0].prs.len(), lists[0].path.as_str()), (1, 2, "acme/shop"));
    // Fresh data is not asked for again.
    let before = host.asked().len();
    list(&mut client, true);
    assert_eq!(host.asked().len(), before);
    // The token is in no answer and no log.
    let log = std::fs::read_dir(env.data_dir().join("logs")).unwrap()
        .flat_map(|f| std::fs::read_to_string(f.unwrap().path())).collect::<String>();
    assert!(!log.contains("tok-secret-9"));
}

#[test]
fn a_wrong_token_stores_nothing() {
    let env = Env::new();
    let host = fake::Host::start(|_| fake::Say::Json(401, serde_json::json!({})));
    let (_daemon, mut client) = env.start();
    let outcome = client.call(Request::ForgeConnect(ForgeConnectParams {
        kind: ForgeKind::Gitlab, base_url: host.url.clone(), token: Some(Secret("x".into())), gh_login: None,
    }));
    assert_eq!(error_code(outcome), ErrorCode::InvalidState);
    let accounts: Vec<ForgeAccount> = client.call(Request::ForgeAccounts).into_result().unwrap();
    assert_eq!(accounts, []);
}

#[test]
fn an_unreachable_host_keeps_its_last_list() {
    let env = Env::new();
    let up = Arc::new(AtomicBool::new(true));
    let switch = Arc::clone(&up);
    let host = fake::Host::start(move |asked| {
        if switch.load(Ordering::SeqCst) { gitlab(asked) } else { fake::Say::Cut(serde_json::Value::Null) }
    });
    let (_daemon, mut client) = env.start_with(&[("MKREW_FORGE_FRESH_MS", Path::new("0"))]);
    client.add_project(&repo_on(&env, &host.url));
    connect(&mut client, &host.url);
    let good = list(&mut client, true);
    up.store(false, Ordering::SeqCst);
    assert_eq!(list(&mut client, true), good);
    let state = |client: &mut Client| {
        let accounts: Vec<ForgeAccount> = client.call(Request::ForgeAccounts).into_result().unwrap();
        accounts[0].state
    };
    assert_eq!(state(&mut client), AccountState::Offline);
    up.store(true, Ordering::SeqCst);
    list(&mut client, true);
    assert_eq!(state(&mut client), AccountState::Ok);
}

#[test]
fn removing_an_account_names_its_drafts_first() {
    let env = Env::new();
    let host = fake::Host::start(gitlab);
    let (_daemon, mut client) = env.start();
    client.add_project(&repo_on(&env, &host.url));
    let account = connect(&mut client, &host.url);
    let pr = PrRef { account_id: account.id, path: "acme/shop".into(), number: 12 };
    let draft = PrDraft {
        id: Ulid::new(), author: "user".into(), body: "x".into(), finished: true, anchor: None,
        quote: String::new(), head: "h1".into(), diff_hash: None, outdated: false,
    };
    let _: PrDraft = client.call(Request::ForgeDraftSave(ForgeDraftSaveParams { pr, draft })).into_result().unwrap();
    let remove = |confirm| Request::ForgeRemove(ForgeRemoveParams { account_id: account.id, confirm });
    let Outcome::Error(refused) = client.call(remove(false)) else { panic!("removed without asking") };
    assert!(refused.message.contains("1 unsent comment"), "{}", refused.message);
    let _: () = client.call(remove(true)).into_result().unwrap();
}
```

- [ ] **Step 2: Run them**

Run: `cargo build -p mkrew-cli -p mkrew-fakeagent --bins -j 4 && cargo test -p mkrew-daemon --test daemon -j 2 forge`

Expected: FAIL, "pull requests are not available yet".

- [ ] **Step 3: Remotes**

`remotes.rs`:

```rust
//! Remotes of a folder, SSH aliases, and gh's sign-in. Blocking.

use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};

use mkrew_core::forge::parse_remote;
use mkrew_protocol::{ForgeRemote, Secret};

use crate::git::GitBackend;

/// `ssh -G` answers by alias, until the daemon stops.
#[derive(Default)]
pub struct Aliases(Mutex<HashMap<String, String>>);

impl Aliases {
    fn resolve(&self, alias: &str) -> String {
        let known = |map: &Mutex<HashMap<String, String>>| {
            map.lock().unwrap_or_else(PoisonError::into_inner).get(alias).cloned()
        };
        if let Some(host) = known(&self.0) {
            return host;
        }
        // `parse_remote` refuses a leading `-`, so the alias is never an option.
        let host = output("ssh", &["-G", alias])
            .and_then(|text| {
                let line = text.lines().find_map(|l| l.strip_prefix("hostname "))?;
                Some(line.trim().to_ascii_lowercase())
            })
            .unwrap_or_else(|| alias.to_owned());
        self.0.lock().unwrap_or_else(PoisonError::into_inner).insert(alias.to_owned(), host.clone());
        host
    }
}

pub fn of(git: &dyn GitBackend, aliases: &Aliases, dir: &Path) -> io::Result<Vec<ForgeRemote>> {
    let remotes = git.remotes(dir)?;
    Ok(remotes
        .into_iter()
        .filter_map(|(name, url)| {
            let url = parse_remote(&url)?;
            let host = if url.ssh { aliases.resolve(&url.host) } else { url.host };
            Some(ForgeRemote { name, host, path: url.path })
        })
        .collect())
}

/// Logins of gh on github.com; empty without gh or a sign-in.
pub fn gh_logins() -> Vec<String> {
    let text = output("gh", &["auth", "status", "--hostname", "github.com"]).unwrap_or_default();
    text.lines()
        .filter_map(|l| l.split_once("account ")?.1.split_whitespace().next().map(str::to_owned))
        .collect()
}

pub fn gh_token(login: &str) -> Option<Secret> {
    let token = output("gh", &["auth", "token", "--hostname", "github.com", "--user", login])?;
    let token = token.trim();
    (!token.is_empty()).then(|| Secret(token.to_owned()))
}

/// Stdout of a program that succeeds; the output is never logged.
fn output(program: &str, args: &[&str]) -> Option<String> {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let output = command.output().ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}
```

Use the daemon's existing helper for a hidden child process and for `PATHEXT` lookup if there is one (see how `git(dir)` builds its command).
A login passed to `gh` must match `[A-Za-z0-9-]+` without a leading `-`; refuse others.
Unit test for the `gh auth status` text with two accounts, and for `Aliases` that a cached alias runs no process.

- [ ] **Step 4: The hub**

In `forge/mod.rs`:

```rust
struct Live {
    client: Arc<dyn Forge>,
    permits: Arc<Permits>,
}

#[derive(Default, Clone)]
struct Status {
    state: AccountState,
    message: Option<String>,
    synced_at: Option<i64>,
    /// Failures in a row, for the back-off.
    failures: u32,
    /// No background request before this time.
    wait_until: i64,
}

pub struct Accounts {
    hub: Arc<crate::session::Hub>,
    secrets: Arc<dyn SecretStore>,
    live: Mutex<HashMap<Ulid, Live>>,
    status: Mutex<HashMap<Ulid, Status>>,
    pub aliases: remotes::Aliases,
    /// PRs with a submit under way.
    pub(super) sending: Mutex<HashSet<PrRef>>,
}

/// 30 s, 1 min, 2 min, then 5 min.
fn back_off(failures: u32) -> i64 {
    [30_000, 60_000, 120_000].get(failures.saturating_sub(1) as usize).copied().unwrap_or(300_000)
}

impl Accounts {
    pub fn run<T>(&self, account: Ulid, call: impl FnOnce(&dyn Forge) -> Result<T>) -> Result<T> {
        let (client, permits) = self.client(account)?;
        let _permit = permits.take();
        let result = call(&*client);
        self.note(account, result.as_ref().err());
        result
    }

    /// Records what `error` says about the account; tells the clients when its state changed.
    fn note(&self, account: Ulid, error: Option<&ForgeError>) {
        let now = crate::now_ms();
        let changed = {
            let mut all = lock(&self.status);
            let status = all.entry(account).or_default();
            let before = status.state;
            match error.and_then(|e| Some((e, e.account_state()?))) {
                Some((e, state)) => {
                    status.failures += 1;
                    status.state = state;
                    status.message = Some(e.to_string());
                    status.wait_until = match e {
                        ForgeError::Limited { until, .. } => *until,
                        ForgeError::SignedOut(_) => i64::MAX,
                        _ => now + back_off(status.failures),
                    };
                }
                // A refusal is an answer too: the host is there and knows the user.
                None => *status = Status { synced_at: Some(now), ..Status::default() },
            }
            before != status.state
        };
        if changed {
            // The client keeps a token; a new sign-in builds a new one.
            if matches!(error, Some(ForgeError::SignedOut(_))) {
                lock(&self.live).remove(&account);
            }
            let _ = self.hub.events.send(Event::ForgeChanged(ForgeChangedEvent { account_id: account, pr: None }));
        }
    }
}
```

`Permits` is a `Mutex<usize>` with a `Condvar`, 4 at a time, released by a guard's `Drop`.
`client` builds the `Http` once: token from `secrets.get(&secret::forge_account(id))` or `remotes::gh_token(login)`, `None` = `SignedOut`; origin `https://github.com` becomes `https://api.github.com`.
`connect` builds a client for the typed values, calls `identity`, then stores: an account with the same base URL and login keeps its id and gets the new token (this is "Sign in again"), and its status is reset.
The keyring write comes before the database row; when the row fails, the entry is deleted again.
`remove` deletes the row, then the keyring entry, then the client and status.

- [ ] **Step 5: Links, lists and the refresh task**

`ForgeRepo` of a repository: `remotes::of`, keep the remotes whose host equals `host_of(base_url)` of an account or that have any host (they are listed so the UI can offer Connect), then `pick_remote` with the saved remote, preferring remotes whose host has an account.
The account is the saved one if it is on that host; else the first by `created_at` whose `can_read` says yes. That answer is kept in memory per account and path.

`sync::refresh_list`:

1. Read the cached list. Not `refresh` and present: return it. Younger than 10 s: return it. (`MKREW_FORGE_FRESH_MS` overrides the 10 s; it is read once at start and is for tests.)
2. `accounts.run(account, |c| c.list(account, path))`.
3. On success: `list_news` of old and new goes to `news` (Task 12), save, send `forge.changed` if the list differs, return it.
4. On error: the cached list if there is one, else the error.

Two repositories of one path and account share one request: lock per `(account, path)`.

`sync::run(daemon)` is a tokio task started in `serve` and aborted on shutdown like `schedules`.
Every 30 s it goes over the repositories of the unarchived projects, and for those whose list is older than 5 min and whose account is past `wait_until` calls `refresh_list` in `spawn_blocking`.
After a failure of an account it skips that account's other repositories in this round.
Then, for the PRs of `needs_me` or `mine` whose `updated_at` moved since their cached detail, it loads the detail, for the thread news.
At start it calls `store.interrupted_sends()` once.

- [ ] **Step 6: Handlers**

`server/forge.rs` has `forge_job`, added to the chain in `connection` after `meeting_job`, for all 21 requests; the placeholder arm of Task 2 is removed and `handle` treats a `forge.*` request as unreachable by answering `Internal`.
Every job is `Box::pin(async move { spawn_blocking(...).await })` with the panic text used by `meeting_job`.
Errors map as:

```rust
fn outcome<T: Serialize>(result: Result<T, ForgeError>) -> Outcome {
    match result {
        Ok(value) => ok(&value),
        // All of them are states of the host or the PR, with text for the user.
        Err(e) => Outcome::error(ErrorCode::InvalidState, e.to_string()),
    }
}
```

`forge.draft_save`, `forge.draft_remove`, `forge.review` and `forge.review_set` go to the store; a `PrReviewLocked` is `InvalidState`.
`forge.draft_save` refuses a body over 60,000 characters and an anchor whose `start` and `end` are on different sides.
`forge.pr` works like the list, with `forge.changed { pr }` when the detail changed; the answer to a non-refresh request without a cache loads it.
The remaining requests answer `Refused("not available yet")` until Tasks 9 to 11.

- [ ] **Step 7: Run and commit**

Run: `cargo test -p mkrew-daemon --lib -j 4 forge && cargo test -p mkrew-daemon --test daemon -j 2 forge`

Expected: PASS.

```bash
git add crates/mkrew-daemon
git commit -m "feat(daemon): connect GitHub and GitLab accounts and list their pull requests"
```

---

### Task 9: Files, diffs, viewed marks and moving drafts

**Files:**
- Create: `crates/mkrew-daemon/src/forge/diff.rs`
- Modify: `crates/mkrew-daemon/src/git_view.rs` (`pub(crate) fn file_diff`), `crates/mkrew-daemon/src/server/forge.rs`, `crates/mkrew-daemon/src/forge/sync.rs`
- Test: `crates/mkrew-daemon/src/forge/diff.rs`, `crates/mkrew-daemon/tests/daemon/forge.rs`

**Interfaces:**
- Consumes: Tasks 3, 5, 8.
- Produces:
  - `diff::ref_prefix(pr: &PrRef) -> String` = `refs/mkrew/pr/<account id>-<16 hex of FNV-1a of the path>/<n>/`
  - `diff::ensure(git, dir, remote, detail: &PrDetail, head_ref: &str) -> io::Result<()>`
  - `diff::sides(git, dir, detail, target: &ForgeDiffTarget) -> Result<(String, String), String>` (from, to)
  - `diff::text(git, dir, from, to, file: &ChangedFile) -> io::Result<String>`
  - `diff::reanchor_all(git, dir, store, detail) -> io::Result<usize>`

- [ ] **Step 1: Write the failing tests**

In `diff.rs`, on a real temporary repository with a base commit and a head commit that adds `có dấu.txt`, changes `-dash.txt`, and renames `old name.txt` to `new name.txt` with one changed line:

```rust
    #[test]
    fn odd_and_renamed_paths_have_diffs() {
        let (git, repo, base, head) = pr_repo();
        let files = git.changes(repo.path(), Side::Between(&base, &head)).unwrap();
        for file in &files {
            let text = text(&git, repo.path(), &base, &head, file).unwrap();
            assert!(!text.is_empty(), "{}", file.path);
        }
        let renamed = files.iter().find(|f| f.path == "new name.txt").unwrap();
        assert_eq!(renamed.old_path.as_deref(), Some("old name.txt"));
        let shown = text(&git, repo.path(), &base, &head, renamed).unwrap();
        assert!(shown.contains("rename from") && !shown.contains("new file mode"), "{shown}");
    }

    #[test]
    fn since_a_lost_commit_is_refused_with_a_reason() {
        let (git, repo, base, head) = pr_repo();
        let mut target = whole_pr();
        target.since = Some(head.clone());
        // The new head does not contain the old one: a force push.
        let detail = detail_with(&base, &base);
        assert!(sides(&git, repo.path(), &detail, &target).unwrap_err().contains("rewritten"));
        target.since = Some("not-a-sha; rm".into());
        assert!(sides(&git, repo.path(), &detail, &target).is_err());
    }
```

Write `pr_repo`, `whole_pr` and `detail_with(base, head)` in the test module with the git helpers of Task 5 and the literals of Task 4's `pr_detail`.

In the e2e file. The commits are already in the clone, so no fetch is needed; the fetch itself is tested in Task 5:

```rust
#[test]
fn viewed_marks_fall_and_drafts_move_when_the_pr_changes() {
    let env = Env::new();
    let (host, state) = changing_gitlab();
    let (_daemon, mut client) = env.start_with(&[("MKREW_FORGE_FRESH_MS", Path::new("0"))]);
    let repo = repo_on(&env, &host.url);
    let (base, first, second) = pr_commits(&repo);
    state.set(&base, &first);
    let project = client.add_project(&repo);
    let account = connect(&mut client, &host.url);
    let pr = PrRef { account_id: account.id, path: "acme/shop".into(), number: 12 };
    let at = RepoRef { project_id: project.id, repo: String::new() };
    let load = |client: &mut Client| -> PrFiles {
        let _: PrDetail = client.call(Request::ForgePr(ForgePrParams { pr: pr.clone(), refresh: true })).into_result().unwrap();
        client.call(Request::ForgeFiles(ForgeDiffTarget { at: at.clone(), pr: pr.clone(), since: None, commit: None })).into_result().unwrap()
    };
    load(&mut client);
    for path in ["same.txt", "changed.txt"] {
        let _: () = client.call(Request::ForgeSetViewed(ForgeSetViewedParams {
            at: at.clone(), pr: pr.clone(), path: path.into(), viewed: true,
        })).into_result().unwrap();
    }
    let line = LineRef { old: None, new: Some(1) };
    let draft = PrDraft {
        id: Ulid::new(), author: "user".into(), body: "why?".into(), finished: true,
        anchor: Some(PrAnchor { old_path: "changed.txt".into(), new_path: "changed.txt".into(), start: line, end: line }),
        quote: "target line".into(), head: first.clone(), diff_hash: None, outdated: false,
    };
    let _: PrDraft = client.call(Request::ForgeDraftSave(ForgeDraftSaveParams { pr: pr.clone(), draft })).into_result().unwrap();

    state.set(&base, &second); // two lines added above "target line"
    assert_eq!(load(&mut client).viewed, ["same.txt"]);
    let review: PrReview = client.call(Request::ForgeReview(pr.clone())).into_result().unwrap();
    let moved = &review.drafts[0];
    assert_eq!((moved.anchor.as_ref().unwrap().end.new, moved.head.as_str(), moved.outdated), (Some(3), second.as_str(), false));
}
```

`pr_commits` commits `same.txt` and `changed.txt` on a detached head and returns to the first branch; `changing_gitlab` is `gitlab` with the two commits of `state` in `sha` and `diff_refs`.

- [ ] **Step 2: Implement**

`ensure`:

1. When both `base_sha` and `head` name commits (`git.commit_of`), only write the refs (`update_ref`) and return: no network.
2. Else `fetch_refs(dir, remote, ["+<head_ref>:<prefix>head", "+refs/heads/<target>:<prefix>base"])`.
3. Then `head` must resolve, else `Err("the host's commits did not arrive; load the pull request again")`.

A target branch name comes from the host: refuse it with the existing `check_ref` rule before it goes into a refspec.
`base_sha` missing after the fetch (a GitLab target that was rewritten) falls back to `git.merge_base(prefix base, head)`.

`sides`: `commit` must be one of `detail.commits` and becomes its first parent and itself (`<sha>^`, or the empty tree for a root commit); `since` must match `[0-9a-f]{7,64}` and `is_ancestor(since, head)`, else "The branch was rewritten since your last review."; neither = `(base_sha, head)`.

`text`: `git.file_diff` takes one path, and git shows a rename as a new file when the pathspec has only the new name.
Give the trait method `file_diff` a sibling:

```rust
    /// Like [`Self::file_diff`], for a renamed file: both names are in the pathspec.
    fn rename_diff(&self, dir: &Path, old: &str, new: &str, side: Side<'_>) -> io::Result<String>;
```

`forge.files`: `ensure`, `git.changes(dir, Side::Between(from, to))`, and for the whole PR the marks of list `pr:<account>:<path>:<number>` checked with `mkrew_core::viewed::resolve` against `viewed::text_hash(text)`, stale ones deleted, as `git_viewed` does.
`forge.diff`: the file must be in that list, then `file_diff(text, path)`.
`forge.set_viewed`: the same hash and `add_viewed` / `remove_viewed`.
Paths of both answers are relative to the repository root: run git in `git.toplevel(dir)`, not in a project subfolder.

`reanchor_all` runs after a detail with a new head was saved and its commits are there: for each draft whose `head` differs, `reanchor` against the diff of its `new_path` (or, when that path left the list, an empty `FileDiff`, which makes it outdated), and save.
It skips a review in `sending` or `unknown`.
`forge.draft_save` fills `diff_hash` when it is `None`.

Refs: `retention` deletes, for PRs whose cached state is not open, last loaded over 7 days ago and without a review, the refs under `ref_prefix`.

- [ ] **Step 3: Run and commit**

Run: `cargo test -p mkrew-daemon --lib -j 4 -- forge git && cargo test -p mkrew-daemon --test daemon -j 2 forge`

Expected: PASS.

```bash
git add crates/mkrew-daemon
git commit -m "feat(daemon): diffs, viewed marks and moving drafts of pull requests"
```

---

### Task 10: Sending a review

**Files:**
- Create: `crates/mkrew-daemon/src/forge/submit.rs`
- Modify: `crates/mkrew-daemon/src/forge/github.rs`, `gitlab.rs` (`send`, `arrived`, `other_drafts`), `crates/mkrew-daemon/src/server/forge.rs`

**Interfaces:**
- Consumes: `Forge`, `Outgoing`, `Step`, `Arrived` (Task 6), `StoredReview` (Task 4), `gitlab::position` (Task 7).
- Produces: `submit::submit(accounts: &Accounts, pr: &PrRef, head: &str) -> Result<PrReview>`, `submit::check(review: &PrReview, detail: &PrDetail) -> Result<(), String>`.

- [ ] **Step 1: Write the failing tests**

In `submit.rs`, with a stateful fake GitLab `Server` that really keeps notes, so the test counts what others would see:

```rust
#[cfg(test)]
mod tests {
    /// Keeps draft notes, published notes and the approval. `cut` = the write whose answer is lost
    /// (counted from 1), after it was carried out.
    #[derive(Default)]
    struct Server { next: u64, drafts: Vec<(u64, Value)>, notes: Vec<Value>, approved: u32, writes: u32, cut: u32, refuse: Option<String> }

    impl Server {
        fn answer(&mut self, asked: &Asked) -> Say {
            let path = asked.path.split('?').next().unwrap().to_owned();
            let write = asked.method != "GET";
            let (status, body) = match (asked.method.as_str(), path.rsplit('/').next().unwrap()) {
                ("GET", "draft_notes") => (200, json!(self.drafts.iter().map(|(id, d)| {
                    let mut d = d.clone(); d["id"] = json!(id); d
                }).collect::<Vec<_>>())),
                ("GET", "approvals") => (200, json!({"user_has_approved": self.approved > 0, "user_can_approve": true})),
                ("GET", "12") => (200, json!({"sha": "h1"})),
                ("POST", "draft_notes") if asked.body["note"].as_str() == self.refuse.as_deref() => {
                    (400, json!({"message": "position is invalid"}))
                }
                ("DELETE", id) => {
                    self.drafts.retain(|(have, _)| have.to_string() != id);
                    (204, Value::Null)
                }
                ("POST", "draft_notes") => {
                    self.next += 1;
                    self.drafts.push((self.next, asked.body.clone()));
                    (201, json!({"id": self.next}))
                }
                ("POST", "bulk_publish") => {
                    self.notes.extend(self.drafts.drain(..).map(|(_, d)| d));
                    (204, Value::Null)
                }
                ("POST", "approve") if self.approved > 0 => (401, json!({"message": "401 Unauthorized"})),
                ("POST", "approve") => { self.approved += 1; (201, json!({})) }
                other => panic!("unexpected {other:?}"),
            };
            self.writes += u32::from(write);
            if write && self.writes == self.cut { Say::Cut(body) } else { Say::Json(status, body) }
        }
    }

    #[test]
    fn every_cut_then_a_retry_sends_each_comment_once() {
        // Two comments, the summary, publish, approve: five writes.
        for cut in 0..=5 {
            let case = Case::gitlab(Server { cut, ..Server::default() });
            case.draft("one");
            case.draft("two");
            case.review("Looks good", Verdict::Approve);
            let first = case.submit();
            if cut > 0 {
                assert!(first.is_err(), "cut {cut}");
                assert_eq!(case.stored().review.state, SendState::Unknown, "cut {cut}");
                case.submit().unwrap();
            }
            let server = case.server();
            let mut bodies: Vec<_> = server.notes.iter().map(|n| n["note"].as_str().unwrap().to_owned()).collect();
            bodies.sort();
            assert_eq!(bodies, ["Looks good", "one", "two"], "cut {cut}");
            assert_eq!((server.approved, server.drafts.len()), (1, 0), "cut {cut}");
            assert_eq!(case.stored().review.drafts, [], "cut {cut}");
            assert_eq!(case.reviewed_head().as_deref(), Some("h1"), "cut {cut}");
        }
    }

    #[test]
    fn a_refused_approval_keeps_only_the_verdict_to_send() {
        let case = Case::gitlab(Server { approved: 1, ..Server::default() });
        case.draft("one");
        case.review("", Verdict::Approve);
        assert!(case.submit().is_err());
        let stored = case.stored().review;
        assert_eq!((stored.state, stored.drafts.len()), (SendState::Partial, 0));
        assert!(stored.message.unwrap().starts_with("Comments sent. Approve failed"));
        assert_eq!(case.server().notes.len(), 1);
        assert_eq!(case.account_state(), AccountState::Ok, "a 401 of approve is no lost sign-in");
    }

    #[test]
    fn a_refused_note_takes_the_others_back_so_an_edit_counts() {
        // `refuse`: POST draft_notes with this text answers 400.
        let case = Case::gitlab(Server { refuse: Some("two".into()), ..Server::default() });
        let one = case.draft("one");
        case.draft("two");
        assert!(case.submit().is_err());
        let stored = case.stored();
        assert_eq!((stored.review.state, stored.server_ids.len()), (SendState::Draft, 0));
        assert_eq!(case.server().drafts.len(), 0);
        case.edit(one, "one, better");
        case.server().refuse = None;
        case.submit().unwrap();
        let bodies: Vec<_> = case.server().notes.iter().map(|n| n["note"].clone()).collect();
        assert_eq!(bodies, ["one, better", "two"]);
    }

    #[test]
    fn github_sends_one_request_and_finds_it_after_a_cut() {
        let case = Case::github_that_cuts_the_first_review();
        case.draft("one");
        case.review("Please change", Verdict::RequestChanges);
        assert!(case.submit().is_err());
        case.submit().unwrap();
        let posts: Vec<_> = case.asked().into_iter().filter(|a| a.method == "POST").collect();
        assert_eq!(posts.len(), 1);
        assert_eq!((&posts[0].body["event"], &posts[0].body["commit_id"]), (&json!("REQUEST_CHANGES"), &json!("h1")));
        let comment = &posts[0].body["comments"][0];
        assert_eq!((&comment["line"], &comment["side"]), (&json!(12), &json!("RIGHT")));
        assert_eq!(comment.get("start_line"), None);
    }

    #[test]
    fn a_moved_head_sends_nothing() {
        let case = Case::gitlab(Server::default());
        case.draft("one");
        assert_eq!(case.submit_at("h0"), Err(ForgeError::HeadMoved));
        assert_eq!((case.server().writes, case.stored().review.state), (0, SendState::Draft));
    }

    #[test]
    fn a_second_submit_is_refused_while_one_runs() {
        let case = Case::gitlab(Server::default());
        case.draft("one");
        lock(&case.accounts.sending).insert(case.pr.clone());
        assert!(matches!(case.submit(), Err(ForgeError::Refused(_))));
        assert_eq!(case.server().writes, 0);
    }

    #[test]
    fn a_review_that_is_not_ready_says_why() {
        let detail = detail(); // summary_for: Comment and RequestChanges
        let review = |edit: fn(&mut PrReview)| {
            let mut review = ready_review();
            edit(&mut review);
            check(&review, &detail).unwrap_err()
        };
        assert!(review(|r| r.drafts[0].finished = false).contains("not finished"));
        assert!(review(|r| r.drafts[0].outdated = true).contains("moved"));
        assert!(review(|r| r.summary = "  ".into()).contains("summary"));
        assert!(review(|r| { r.drafts.clear(); r.summary.clear(); }).contains("summary"));
    }
}
```

`Case` holds a temporary store, `Accounts` with a `MemoryStore`, the `Host` with the server behind an `Arc<Mutex<_>>`, and a saved `PrDetail`; `draft(body)` anchors at new line 12 of `src/pay.rs` and returns the draft's id; `server()` returns the lock guard.

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-daemon --lib -j 4 submit`

Expected: compile errors.

- [ ] **Step 3: Implement `submit.rs`**

```rust
//! Sending a review so that a cut connection never posts twice (spec section 9.2).
//! Rule: every step is saved before the next request, and after a lost answer the host is asked
//! what it has before anything is sent.

/// Takes `pr` out of the set when the submit ends, also by a panic.
struct Sending<'a>(&'a Accounts, PrRef);

impl Drop for Sending<'_> {
    fn drop(&mut self) {
        lock(&self.0.sending).remove(&self.1);
    }
}

pub fn submit(accounts: &Accounts, pr: &PrRef, head: &str) -> Result<PrReview> {
    if !lock(&accounts.sending).insert(pr.clone()) {
        return Err(ForgeError::Refused("This review is being sent already.".into()));
    }
    let _sending = Sending(accounts, pr.clone());
    let store = || accounts.hub.store();
    let detail = store()
        .pr_detail(pr)
        .map_err(stored)?
        .ok_or_else(|| ForgeError::Refused("Load the pull request first.".into()))?;
    let before = store().pr_review(pr).map_err(stored)?;
    let resumed = before.review.state == SendState::Unknown;
    if !resumed {
        check(&before.review, &detail).map_err(ForgeError::Refused)?;
    }

    accounts.run(pr.account_id, |client| {
        // A resumed review stays on the head it was written for: part of it is there already.
        let head = if resumed { before.head.as_str() } else { head };
        if !resumed && client.head(pr)? != head {
            return Err(ForgeError::HeadMoved);
        }
        if resumed {
            let arrived = client.arrived(&outgoing(&before, &detail, head))?;
            apply(accounts, pr, &before, &arrived)?;
            if arrived.verdict {
                return finish(accounts, pr, head);
            }
        }
        store().begin_send(pr, head, crate::now_ms()).map_err(stored)?;
        let current = store().pr_review(pr).map_err(stored)?;
        let mut published = false;
        let result = client.send(&outgoing(&current, &detail, head), &mut |step| {
            published |= step == Step::Published;
            save(accounts, pr, step)
        });
        match result {
            Ok(()) => finish(accounts, pr, head),
            Err(e) => {
                let kept = store().pr_review(pr).map_err(stored)?;
                let on_host: Vec<String> =
                    kept.server_ids.values().chain(&kept.summary_server_id).cloned().collect();
                let sent = published || before.review.state == SendState::Partial;
                let state = match &e {
                    ForgeError::Lost(_) => SendState::Unknown,
                    _ if sent => SendState::Partial,
                    _ if on_host.is_empty() => SendState::Draft,
                    // It can go on later from where it stopped.
                    ForgeError::Offline(_) | ForgeError::Limited { .. } => SendState::Unknown,
                    // The user has to change something, so nothing old may stay on the host.
                    _ => match client.withdraw(pr, &on_host) {
                        Ok(()) => {
                            store().forget_server_ids(pr).map_err(stored)?;
                            SendState::Draft
                        }
                        Err(_) => SendState::Unknown,
                    },
                };
                let message = if state == SendState::Partial {
                    format!("Comments sent. {} failed: {e}", verb(current.review.verdict))
                } else {
                    e.to_string()
                };
                store().set_send_state(pr, state, Some(&message)).map_err(stored)?;
                Err(e)
            }
        }
    })?;
    Ok(store().pr_review(pr).map_err(stored)?.review)
}

/// The sender's own writes to the store.
fn save(accounts: &Accounts, pr: &PrRef, step: Step) -> Result<()> {
    let store = accounts.hub.store();
    match step {
        Step::Staged(id, server) => store.set_draft_server_id(id, Some(&server)),
        Step::SummaryStaged(server) => store.set_summary_server_id(pr, Some(&server)),
        Step::Published => store.publish_pr_review(pr),
        Step::Verdict => Ok(()),
    }
    .map_err(stored)
}

fn finish(accounts: &Accounts, pr: &PrRef, head: &str) -> Result<()> {
    let store = accounts.hub.store();
    store.set_reviewed_head(pr, head).map_err(stored)?;
    store.clear_pr_review(pr).map_err(stored)
}

fn apply(accounts: &Accounts, pr: &PrRef, before: &StoredReview, arrived: &Arrived) -> Result<()> {
    let store = accounts.hub.store();
    for draft in &before.review.drafts {
        let server = arrived.staged.iter().find(|(id, _)| *id == draft.id).map(|(_, s)| s.as_str());
        store.set_draft_server_id(draft.id, server).map_err(stored)?;
        if arrived.published.contains(&draft.id) {
            store.drop_sent_draft(draft.id).map_err(stored)?;
        }
    }
    store.set_summary_server_id(pr, arrived.summary_staged.as_deref()).map_err(stored)?;
    if arrived.summary_published {
        store.drop_sent_summary(pr).map_err(stored)?;
    }
    Ok(())
}

fn verb(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Comment => "Comment",
        Verdict::Approve => "Approve",
        Verdict::RequestChanges => "Request changes",
    }
}

fn stored(error: StoreError) -> ForgeError {
    ForgeError::Refused(format!("Mkrew could not save the review: {error}"))
}

/// Why `review` cannot be sent, for the user.
pub fn check(review: &PrReview, detail: &PrDetail) -> Result<(), String> {
    if review.drafts.iter().any(|d| !d.finished) {
        return Err("A comment is not finished. Add it to the review or discard it.".into());
    }
    if review.drafts.iter().any(|d| d.outdated) {
        return Err("The lines of a comment moved away. Move, change or discard it.".into());
    }
    let blocked = match review.verdict {
        Verdict::Comment => None,
        Verdict::Approve => detail.limits.approve.clone(),
        Verdict::RequestChanges => detail.limits.request_changes.clone(),
    };
    if let Some(reason) = blocked {
        return Err(reason);
    }
    let empty = review.summary.trim().is_empty();
    let nothing = review.verdict == Verdict::Comment && review.drafts.is_empty();
    if empty && (nothing || detail.limits.summary_for.contains(&review.verdict)) {
        return Err("Write a summary first.".into());
    }
    Ok(())
}
```

`outgoing` copies the fields, pairing each draft with its server id.

Four store methods join Task 4's (same file, no `editable` check, tested by the cases above):
`publish_pr_review(pr)` deletes the drafts, empties `summary` and `summary_server_id` in one transaction; `drop_sent_draft(id)`; `drop_sent_summary(pr)` empties both summary fields; `forget_server_ids(pr)` clears every server id of the review.
The verdict stays in the row until `clear_pr_review`.
An error of the check inside `arrived` leaves the state `Unknown`: the closure returns before `begin_send`.

- [ ] **Step 4: Implement the clients' writes**

GitLab:

```rust
    fn send(&self, review: &Outgoing, saved: &mut dyn FnMut(Step) -> Result<()>) -> Result<()> {
        let mr = self.project(&review.pr.path, &format!("/merge_requests/{}", review.pr.number));
        let stage = |body: Value| -> Result<String> {
            let reply = self.http.send("POST", &format!("{mr}/draft_notes"), Some(body), Intent::Write)?;
            // The note exists; an unreadable id must be looked up, not sent again.
            match &reply.body["id"] {
                Value::Number(id) => Ok(id.to_string()),
                _ => Err(ForgeError::Lost(self.http.host())),
            }
        };
        let mut staged = review.summary_server_id.is_some();
        for (draft, server_id) in &review.drafts {
            if server_id.is_none() {
                let id = stage(note(draft, review))?;
                saved(Step::Staged(draft.id, id))?;
            }
            staged = true;
        }
        if review.summary_server_id.is_none() && !review.summary.trim().is_empty() {
            saved(Step::SummaryStaged(stage(json!({ "note": review.summary }))?))?;
            staged = true;
        }
        if staged {
            self.http.send("POST", &format!("{mr}/draft_notes/bulk_publish"), None, Intent::Write)?;
        }
        saved(Step::Published)?;
        self.verdict(&mr, review)?;
        saved(Step::Verdict)
    }
```

`note(draft, review)` is `{"note": body}` plus `"position": position(anchor, base_sha, start_sha, head)` when the draft has an anchor.
`verdict`: Comment does nothing. Approve is `POST {mr}/approve {"sha": head}`, with `SignedOut` turned into `Refused("GitLab did not accept the approval.")`.
Request changes is the GraphQL mutation `mergeRequestRequestChanges(input: {projectPath: $path, iid: $iid}) { errors }` at `/api/graphql` with `Intent::Write`; a non-empty `errors` is `Refused`.

`arrived` reads `{mr}/draft_notes` (all pages), then:

- a draft with a server id: in the list = `staged`, else = `published`;
- a draft without one: a listed note that no other draft owns, with the same `note` text and the same `position` paths and lines = `staged`, else nothing;
- the summary by the same two rules, matching a note without a position;
- `verdict`: only when everything is published. Approve: `user_has_approved` of `/approvals`. Request changes: the user's `/reviewers` state is `requested_changes`. Comment: `true`.

`withdraw` is `DELETE {mr}/draft_notes/<id>` for each id; a 404 counts as done.
On GitHub `withdraw` does nothing: it has no draft notes of ours.

`other_drafts` is the number of listed notes whose id is not in `ours`; `forge.review` fills it when the account is not offline and ignores an error.

GitHub `send` is one `POST /repos/<path>/pulls/<n>/reviews` with `commit_id`, `body` (left out when empty), `event` (`COMMENT`, `APPROVE`, `REQUEST_CHANGES`) and `comments`; then `Published` and `Verdict`.
A comment is `path` (new path), `body`, `line`, `side` (`RIGHT` for `DiffSide::New`, else `LEFT`), and for a range `start_line`, `start_side`.
A draft without an anchor is put after the summary in `body`, separated by a blank line.
A 422 whose text contains "pending review" becomes `Refused("You have an unfinished review on GitHub. Submit or discard it there first.")`.

GitHub `arrived` reads `GET /repos/<path>/pulls/<n>/reviews?per_page=100` (all pages) for a review by the viewer with this `commit_id`, the state that belongs to the verdict (`COMMENTED`, `APPROVED`, `CHANGES_REQUESTED`), the same body, and `submitted_at` not before `started_at` less 5 min.
Found = every draft and the summary `published` and `verdict: true`, else nothing arrived: GitHub's request is all or nothing.

- [ ] **Step 5: Run and commit**

Run: `cargo test -p mkrew-daemon --lib -j 4 forge && cargo test -p mkrew-store -j 4`

Expected: PASS for every `cut`.

After a good submit the handler reloads the detail and sends `forge.changed { pr }`.

```bash
git add crates/mkrew-daemon crates/mkrew-store
git commit -m "feat(daemon): send reviews to GitHub and GitLab without posting twice"
```

---

### Task 11: Send now, reply, resolve, merge and checkout

**Files:**
- Modify: `crates/mkrew-daemon/src/forge/github.rs`, `gitlab.rs`, `crates/mkrew-daemon/src/server/forge.rs`
- Test: the clients' test modules, `crates/mkrew-daemon/tests/daemon/forge.rs`

**Interfaces:**
- Consumes: Tasks 5, 6, 7, 9.
- Produces: the last six `forge.*` requests; `forge.checkout` answers a `Task` with `worktree_path` and `branch`.

- [ ] **Step 1: Write the failing tests**

One table test per client that runs each write against a host answering `{}` and compares method, path and body:

| Call | GitHub | GitLab |
|---|---|---|
| comment on a line | `POST /repos/acme/shop/pulls/12/comments` with `commit_id`, `path`, `line`, `side`, `body` | `POST .../merge_requests/12/discussions` with `body`, `position` |
| general comment | `POST /repos/acme/shop/issues/12/comments` | `POST .../notes` with `body` |
| reply | GraphQL `addPullRequestReviewThreadReply(input: {pullRequestReviewThreadId, body})` | `POST .../discussions/d1/notes` |
| resolve, reopen | GraphQL `resolveReviewThread`, `unresolveReviewThread` | `PUT .../discussions/d1` with `resolved` |
| merge | `PUT /repos/acme/shop/pulls/12/merge` with `sha`, `merge_method` | `PUT .../merge` with `sha`, `squash`, `should_remove_source_branch` |

```rust
    #[test]
    fn a_merge_names_the_head_on_screen() {
        let (host, gitlab) = client("17.1.0", |_| Say::Json(200, json!({})));
        gitlab.merge(&pr(), "h1", MergeMethod::Squash, true).unwrap();
        let asked = &host.asked()[0];
        assert_eq!((asked.method.as_str(), asked.path.as_str()), ("PUT", "/api/v4/projects/acme%2Fshop/merge_requests/12/merge"));
        assert_eq!(asked.body, json!({"sha": "h1", "squash": true, "should_remove_source_branch": true}));
    }
```

E2e:

```rust
#[test]
fn checking_out_twice_opens_one_task() {
    let env = Env::new();
    let (host, state) = changing_gitlab();
    let (_daemon, mut client) = env.start();
    let repo = repo_on(&env, &host.url);
    let (base, first, _) = pr_commits(&repo);
    state.set(&base, &first);
    let project = client.add_project(&repo);
    let account = connect(&mut client, &host.url);
    let params = ForgeCheckoutParams {
        at: RepoRef { project_id: project.id, repo: String::new() },
        pr: PrRef { account_id: account.id, path: "acme/shop".into(), number: 12 },
    };
    let before = (git(&repo, &["rev-parse", "HEAD"]), git(&repo, &["status", "--porcelain"]));
    let task: Task = client.call(Request::ForgeCheckout(params.clone())).into_result().unwrap();
    assert_eq!(task.title, "Review !12: Add retry");
    let root = PathBuf::from(task.worktree_path.clone().unwrap());
    assert_eq!(git(&root, &["rev-parse", "HEAD"]).trim(), first);
    assert_eq!((git(&repo, &["rev-parse", "HEAD"]), git(&repo, &["status", "--porcelain"])), before);
    let again: Task = client.call(Request::ForgeCheckout(params)).into_result().unwrap();
    assert_eq!(again.id, task.id);
}
```

- [ ] **Step 2: Run them**

Run: `cargo test -p mkrew-daemon --lib -j 4 forge`

Expected: FAIL, "not available yet".

- [ ] **Step 3: Implement**

The clients follow the table, all with `Intent::Write`.
A GitHub thread that is a general comment (`resolvable: false`) is answered with a new general comment.
After a GitHub merge with `delete_branch`, `DELETE /repos/<path>/git/refs/heads/<branch>` runs only when the head branch is in the same repository (`headRepository.nameWithOwner`, added to the merge's own small query); its failure is logged and does not fail the merge.
On GitLab `squash` is left out when the project's option is `always`.

Handlers:

- An empty body (after trim) is `InvalidRequest`.
- `forge.comment` with an anchor and `forge.merge` compare `head` with the cached detail; another one is `HeadMoved` without a request.
- `forge.merge` refuses with `limits.merge` of a detail loaded in this call, and a method that is not in `merge_methods`.
- A `Lost` write answers "The connection was cut. Check on the page whether it arrived.", then the detail is loaded again. It is never repeated.
- After each good write: load the detail, send `forge.changed { pr }`.

`forge.checkout`, under one lock (`run_starting` is for runs; add `checking_out: tokio::sync::Mutex<()>` to `Daemon`):

1. The remembered `checkout_task` still exists and its `worktree_path` is a folder: return it.
2. `at.repo` other than `""`: refuse with "Checkout works for the repository of the workspace folder only.", the same limit task worktrees have.
3. `diff::ensure`, then `create_task(project, "Review !12: <title>", "", None, None, true)`; `#12` on GitHub.
4. `worktree::create(git, project_dir, &worktree::dir(paths, project, task.id), &worktree::branch_name(&task.title, task.id), &head)`, then `set_task_worktree`, `set_checkout_task`, and `task.updated`.
5. A failure of step 4 deletes the new task again and answers git's text.

- [ ] **Step 4: Run and commit**

Run: `cargo test -p mkrew-daemon --lib -j 4 forge && cargo test -p mkrew-daemon --test daemon -j 2 -- forge worktrees`

Expected: PASS.

```bash
git add crates/mkrew-daemon
git commit -m "feat(daemon): comment on, merge and check out pull requests"
```

---

### Task 12: Notifications

**Files:**
- Modify: `crates/mkrew-core/src/link.rs`, `crates/mkrew-core/src/settings.rs`, `crates/mkrew-core/src/settings_fields.rs`
- Modify: `crates/mkrew-daemon/src/notify.rs`, `crates/mkrew-daemon/src/wintoast.rs`, `crates/mkrew-daemon/src/forge/sync.rs`, `crates/mkrew-daemon/src/server/schedule.rs` and every other place that builds a `Notice`

**Interfaces:**
- Consumes: `News`, `NewsKind` (Task 3), `refresh_list` (Task 8).
- Produces:
  - `link::PrLink { project: Ulid, pr: Option<PrRef>, thread: Option<String> }`, `link::pr_link(&PrLink) -> String`, `link::parse_pr_link(&str) -> Option<PrLink>`
  - `NotifySettings::pull_requests: bool` (default `true`)
  - `Notice::pr: Option<PrLink>`; `notify::news_notice(news: &[(Ulid, News)], kinds: impl Fn(&PrRef) -> ForgeKind, sound: bool) -> Option<Notice>`

- [ ] **Step 1: Write the failing tests**

```rust
// link.rs
    #[test]
    fn a_pr_link_survives_odd_names() {
        let link = PrLink {
            project: Ulid::from_parts(1, 1),
            pr: Some(PrRef { account_id: Ulid::from_parts(1, 2), path: "nhóm/a&b/shop".into(), number: 12 }),
            thread: Some("d/1?x".into()),
        };
        assert_eq!(parse_pr_link(&pr_link(&link)), Some(link.clone()));
        let page = PrLink { pr: None, thread: None, ..link };
        assert_eq!(parse_pr_link(&pr_link(&page)), Some(page));
        assert_eq!(parse_pr_link("mkrew://session/x?project=y"), None);
        // The other parser does not take it for a session.
        assert_eq!(parse_session_link("mkrew://pr?project=x"), None);
    }
```

```rust
// notify.rs
    #[test]
    fn one_refresh_gives_one_notice() {
        let item = |number, kind| (Ulid::from_parts(1, 1), News {
            pr: PrRef { account_id: Ulid::from_parts(1, 2), path: "acme/shop".into(), number },
            title: "Add retry".into(), kind, thread: None,
        });
        let gitlab = |_: &PrRef| ForgeKind::Gitlab;
        assert_eq!(news_notice(&[], gitlab, true), None);
        let one = news_notice(&[item(12, NewsKind::ReviewAsked)], gitlab, true).unwrap();
        assert_eq!((one.title.as_str(), one.body.as_str()), ("!12 Add retry", "Your review is asked for"));
        assert_eq!(one.pr.unwrap().pr.unwrap().number, 12);
        let many = [item(12, NewsKind::ReviewAsked), item(13, NewsKind::CiFailed), item(12, NewsKind::Answered)];
        let notice = news_notice(&many, gitlab, true).unwrap();
        assert_eq!(notice.title, "2 pull requests need you");
        assert_eq!(notice.pr.unwrap().pr, None);
    }
```

In the e2e file: `a_new_review_request_notifies_once`, with `MKREW_FORGE_FRESH_MS=0`: the first list gives no line in `env.notifications()`; the host then adds an MR that asks for `lan`; two refreshes give exactly one line; with `[notify] pull_requests = false` none.

- [ ] **Step 2: Run them, then implement**

Links are `mkrew://pr?project=<id>&account=<id>&path=<encoded>&number=<n>&thread=<encoded>`, the parts after `project` left out when absent; `decode` and the byte encoding of `session_link` are reused.

Bodies: ReviewAsked "Your review is asked for", Answered "New answer in your thread", ChangesRequested "Changes were requested", CiFailed "Its checks failed".

One round of `sync::run` collects the news of one account and shows at most one notice; a refresh asked for by the UI does the same.
News about a PR the UI is looking at are for plan B to hide: the daemon sends all.
The daemon skips news within 10 s after its own write to that PR, so the user's own action never notifies.
`wintoast::toast_xml` uses `pr_link` when `notice.pr` is set; elsewhere a click sends `Event::ForgeClicked`.
Add `pull_requests` next to `schedules` in the settings template, the parser test and `settings_fields.rs`.

- [ ] **Step 3: Run and commit**

Run: `cargo test -p mkrew-core -j 4 && cargo test -p mkrew-daemon --lib -j 4 -- notify wintoast forge && cargo test -p mkrew-daemon --test daemon -j 2 forge`

Expected: PASS.

```bash
git add crates/mkrew-core crates/mkrew-daemon
git commit -m "feat(daemon): notify when a pull request needs the user"
```

---

### Task 13: Documents and full verification

**Files:**
- Create: `docs/decisions/0135-pull-requests.md`
- Modify: `docs/SPEC.md` (§1, §2.5, §5, §7, §8, §18 backlog, §20.0, new §20P), `docs/decisions/0010-v2-git-safety.md`, `docs/PROGRESS.md`, `docs/HUMAN_CHECKS.md`, the design spec

- [ ] **Step 1: Write the documents**

- ADR 0135: context, the decision (daemon calls the APIs, diffs from git, drafts local, OS certificate store), alternatives (`gh`/`glab`, calls from the UI, server-side drafts), consequences (an agent can still use `gh` itself; GitLab publishes the user's web drafts too).
- SPEC §1: replace "No GitHub/Linear integration in v1." with the PR scope, and add connected hosts to the list of outbound requests.
- SPEC §2.5 and ADR 0010: the refs under `refs/mkrew/pr/` and the worktree that starts at a PR's head.
- SPEC §20P: requests, states, refresh times and the submit rule, from this plan's final types.
- The design spec: the "Planning amendments" of this plan, status "engine implemented".
- PROGRESS: one note in the style of the others. HUMAN_CHECKS: "To verify", for plan B: a full review on a test MR of the real GitLab over the VPN, and on a GitHub PR.

- [ ] **Step 2: Verify everything**

Run: `cargo build -p mkrew-cli -p mkrew-fakeagent --bins -j 4 && sh scripts/verify.sh`

Expected: PASS. On `LNK1102` or os error 1455: `cargo test --workspace -j 2`.

Then search the diff of the branch for real names and secrets:

Run: `git diff master... | grep -nEi 'airts|glpat|ghp_|github_pat' | grep -v '^.*docs/'`

Expected: no output.

- [ ] **Step 3: Commit**

```bash
git add docs
git commit -m "docs(spec): pull requests engine (ADR 0135)"
```
