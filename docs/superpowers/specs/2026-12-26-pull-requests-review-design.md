# Pull requests: review GitHub and GitLab changes inside Mkrew (design, phase 1)

- Date: 2026-12-26
- Status: approved; engine plan `docs/superpowers/plans/2026-12-26-pull-requests-engine.md`
- Inspired by: the pull request tool windows of IntelliJ IDEA
- ADR: next free number (0135 when this was written), in the first plan task, with the SPEC updates
- Protocol: +1 (71 when this was written); migration: next free number (0028 when this was written)

"PR" below means a GitHub pull request or a GitLab merge request.
"Host" means a GitHub or GitLab server.

## 1. Goal

The user reviews other people's PRs without leaving Mkrew: see which PRs wait for them, read the diff, comment, approve or request changes, merge.
Repositories live on github.com and on a self-hosted GitLab that is reachable only through a VPN.

The whole feature has three phases, each with its own spec and plan:

| Phase | Content |
|---|---|
| 1 (this spec) | Connection, lists, PR pane, threads, review drafts, submit, merge, checkout into a worktree, notifications |
| 2 | An agent reads a PR and writes draft comments; the user keeps, edits or discards each one |
| 3 | The user's own PRs: create one from a branch, hand review threads and failed CI to an agent, push |

Success for phase 1:

- After connecting a host once, every workspace whose remote is on that host shows its PRs with no further setup.
- A full review (read, comment on lines, submit with a verdict) works on both GitHub and GitLab.
- With the VPN off, loaded PRs and drafts stay readable and editable, and nothing is lost or posted twice.

Out of scope for phase 1:

- Issues, webhooks, CI configuration, starting or retrying CI jobs.
- Creating a PR, editing its title, description, labels or reviewers.
- Suggested changes (one-click patches), reactions, image and whole-file comments.
- GitHub Enterprise Server, Bitbucket, Gitea.
- `mk` commands and the phone page.
- Merging against the server's rules (admin override) and auto-merge.

## 2. Decisions

| Topic | Decision |
|---|---|
| Who talks to the host | The daemon, over HTTPS. No `gh` or `glab` process, except reading gh's token once per need. |
| Where the diff comes from | `git fetch` of the PR's head, then a local diff. The host API gives metadata, threads and CI only. |
| Where drafts live | Local SQLite until the user submits. |
| Token storage | The OS keyring, like database passwords (ADR 0123). Never in `settings.toml`, a log, or a message to the UI. |
| Trusted certificates | The operating system's store. There is no option to skip certificate checks. |
| Lists | A PRs tab per workspace, and one page over all workspaces. |
| Notifications | Only what needs the user (section 8). |
| Checkout | A task with its own worktree, so all existing worktree features apply. |

### Facts checked on 2026-12-26

- The GitLab server answers over the VPN: REST `/api/v4` gives 401 without a token, `/api/graphql` exists, plain HTTP redirects.
- Its certificate comes from a company CA. Windows trusts it; a client with a bundled CA list does not. This is why the OS store is required.
- 41 of the 44 remote URLs on that host use SSH, and `~/.ssh/config` has host aliases for both GitLab and GitHub.
- Not known: the GitLab version, and which token scopes the user can create. Both are checked when connecting.

## 3. Connecting a host

### 3.1 Accounts

An account is a host, a login and a token.
One host can have several accounts, because one machine may use a work and a personal GitHub login.

Connecting asks for the URL and a token, then the daemon:

1. Calls the host for the user and, on GitLab, the version.
2. Checks that the token may write: GitLab scope `api`; GitHub classic scope `repo`, or fine-grained "Pull requests: write".
   When a fine-grained token does not report its rights, the check is skipped and a later refusal shows the host's reason.
3. Stores the account, and the token in the keyring under `forge/<account id>`.

Nothing is stored when step 1 fails, and the form keeps what was typed.
When `gh` is installed and signed in, the form offers "Use gh sign-in".
That account stores no token: the daemon asks `gh auth token` for that host and login when it needs one, and keeps it in memory only.

Where the keyring is not available (Linux), only "Use gh sign-in" is offered, with one sentence why.

### 3.2 From a remote to a repository

For each repository of a workspace, the daemon reads its remotes and takes host and path from HTTPS, `ssh://` and `user@host:path` URLs.
SSH aliases are resolved with `ssh -G <alias>`, once per alias until the daemon restarts.
An SSH port is ignored; the API always uses the account's HTTPS URL.
Host names compare without case.

- When several remotes match, `upstream` wins over `origin`, then name order. The PRs tab can change it.
- When several accounts match, the first one that can read the repository is used. The PRs tab can change it.
- Both choices are saved per workspace and repository.

### 3.3 Capabilities

Each PR carries what the user can do now and, for each thing they cannot, a reason in plain text.
The UI draws from this list only and never checks which host it is.

| Capability | GitHub | GitLab |
|---|---|---|
| Comment, reply, resolve | yes | yes |
| Approve | not on your own PR | when the host says so |
| Request changes | not on your own PR | from version 16.9, through GraphQL |
| Summary required | for Comment and Request changes | never |
| Merge methods | those the repository allows | those the project allows |

Names follow the host: "PR" and `#12` on GitHub, "MR" and `!12` on GitLab. Mixed lists say "Pull requests".

## 4. Components

| Unit | Does | Depends on |
|---|---|---|
| `mkrew-core::forge` | Shared types, remote URL parsing, draft re-anchoring, "what needs the user" decisions. Pure. | nothing |
| daemon `forge/github.rs` | GitHub GraphQL and REST to the shared types | HTTP |
| daemon `forge/gitlab.rs` | GitLab REST and GraphQL to the shared types | HTTP |
| daemon `forge/mod.rs` | Accounts, repository links, choosing the client | store, keyring |
| daemon `forge/sync.rs` | Refresh timers, back-off, cache writes, events | the units above |
| daemon `forge/submit.rs` | Sending a review and recovering from a cut | client, store |
| daemon `server/forge.rs` | Requests from the UI | the units above |
| UI `pr_view.rs` | View model: lists, PR pane state, inline thread rows. No gpui drawing. | protocol |
| UI `shell/pr*.rs` | Drawing: tab, pane, submit dialog, page, connect form | `pr_view.rs`, `widgets.rs` |

Both clients implement one trait, because the two hosts are two real implementations.
HTTP uses `ureq`, already in the workspace, with its `platform-verifier` feature.
Calls block, so they run in `spawn_blocking`, and `forge.*` requests run beside the connection's read loop like `db.*`.

### 4.1 Git

- `git fetch` of the head ref (`refs/pull/<n>/head` or `refs/merge-requests/<n>/head`) into `refs/mkrew/pr/<repo key>/<n>`, and of the target branch into a ref beside it.
  No branch, tag, remote-tracking ref, index or file of the user changes. ADR 0010 gets this as a new exception.
- The diff goes from the merge base to the head with the existing `Side::Between`, so the diff cache and the Diff pane's row drawing are reused.
  On GitLab the merge base is `diff_refs.base_sha`, so that comment positions match the server.
- Fetch runs when a PR is opened or its head changed while open, never for a whole list.
- Refs of PRs closed for more than 7 days are deleted, unless the PR still has drafts.

## 5. Data

Five tables, in one migration:

- **`forge_account`**: id, kind (`github` or `gitlab`), base URL, login, version, token source (`keyring` or `gh`), created time. Unique on base URL and login.
- **`forge_repo`**: project, repository folder, chosen remote, chosen account.
- **`pr_cache`**: account, repository path, number, JSON of the last loaded PR, load time, head at the user's last submitted review.
  Rows of closed PRs go after 30 days, unless they have drafts.
- **`pr_review`**: one unsent review per account and PR: summary, verdict, state (`draft`, `sending`, `unknown`, `partial`), the head it is for, start time.
- **`pr_draft`**: comments of a review: author (`user` or an agent profile id), body, finished or not, old and new path, side (`old` or `new`), first and last line, quoted lines, the base, start and head commits, server id once created there, position (`ok` or `outdated`).

`author` exists in phase 1 so that phase 2 needs no migration of drafts; phase 1 writes only `user`.
`doc_comment` is not reused: it anchors to a file in the working tree and carries agent delivery states.
Viewed marks reuse `viewed_file` with the list key `pr:<account id>:<repository path>:<number>`; a mark falls when that file's diff text changes, as today.

Removing an account asks first and names the number of unsent drafts it deletes.

## 6. UI

All of it follows SPEC §14 and the skill `mkrew-ui-design`.
One rule changes: status colors may also mark CI and review results, always with an icon and text.

### 6.1 PRs tab (right panel, `Ctrl+Shift+8`)

- A filter field, then the groups **Needs my review**, **Mine**, **Others** (folded at first), each with its count.
- "Needs my review" holds open, non-draft PRs that ask for the user's review, directly or through a team, and that the user has not reviewed since it was last asked.
- A row: number, title, author, age, CI mark, open threads. Draft PRs are dimmed.
- Several repositories give the same Repo chip row as the Git tab.
- The sidebar shows the "Needs my review" count per workspace; zero shows nothing.
- Empty states: no matching account ("Connect <host> to see its pull requests." with Connect), no remote on a known host, no open PR.

### 6.2 PR pane

A new leaf of the split tree, so it opens as a tab or beside a terminal, and is restored after a restart.
A PR opens at most once per window; opening it again focuses it.

The header shows number, title, branches, CI, and the buttons Checkout, Merge and "Open in browser".
The footer shows the unsent review ("2 drafts, not sent") and **Submit review**.

- **Overview:** description, reviewers with their state, CI jobs with links, general comments and events in time order.
- **Files:** a file tree with viewed boxes and thread counts, and the diff. A narrow pane replaces the tree with a menu.
- **Commits:** picking one shows only its changes. Comments are off there.

"Changes since my last review" appears when the head moved since the user's last submitted review.
After a force push the old head is not an ancestor of the new one; the button is then disabled with that reason.

Descriptions and comments use the existing Markdown view.
Raw HTML shows as text, and remote images show as links: loading them could leak the reader's address or need the token.

### 6.3 Threads and drafts in the diff

- Threads and drafts are rows of the diff list right under their last line, in Unified and Split.
- A sent thread has a solid border; a draft has a dashed accent border and the label "Draft".
- Clicking a line, then Shift+click, picks a range on one side, old or new. The comment field opens under it.
- **Add to review** (default, `Ctrl+Enter`) saves a draft. **Send now** posts that single comment.
- Reply, Resolve and Reopen go to the host at once.
- A resolved thread folds to one line. Threads whose line is no longer in the diff are listed at the top of the file as "Outdated".
- Text being typed is saved within a second as an unfinished draft, so closing the app does not lose it.
  Submit never sends an unfinished draft: the dialog names their number and asks to add or discard them first.

### 6.4 Submit

The dialog shows the draft count, the summary, and Comment, Approve or Request changes.
A choice that is not possible is disabled and shows its reason.
Where the host requires a summary, Submit stays disabled until there is one and the field says so.
An Approve with no drafts and no summary is allowed.

### 6.5 All pull requests (`Ctrl+Shift+9`)

A page like the Board, with **Needs my review**, **Mine** and **All**, grouped by repository.
It covers only repositories of workspaces in Mkrew. Two workspaces on one repository give one group.
A row opens the workspace and the PR pane; with several workspaces, the most recently used one.

### 6.6 Merge and Checkout

- **Merge** is enabled only when the host says the PR can be merged; else it shows the host's reason.
  A dialog confirms, with the allowed methods and "Delete source branch" (preset from the host).
  The request names the head commit on screen, so a push in between makes the host refuse.
- **Checkout** creates a task "Review !12: <title>" with a worktree whose new branch starts at the PR's head.
  Terminals, agents, the Git tab and removal then work as for any task worktree.
  A second Checkout of the same PR opens the existing task.
  When the PR closes, the PR pane offers to remove the worktree; Mkrew never removes it by itself.

### 6.7 Keyboard

`n` / `p`, `v` and `d` act as in the Diff pane. `]` / `[` go to the next / previous open thread.
`Ctrl+Enter` in a comment field adds the comment to the review; elsewhere in the PR pane it opens the Submit dialog, and in that dialog it submits.
Every action is in the command palette.

## 7. Refresh

- Lists: every 60 s while a PRs tab or the page is on screen, else every 5 min. An open PR: every 60 s while on screen.
- Opening a tab or a PR refreshes it at once, unless it was loaded in the last 10 s. Refresh is also a button.
- Requests to one host run at most 4 at a time.
- A rate limit answer pauses that host until the time the host names.
- The UI gets `forge.changed` events with ids, then asks for what it shows.

## 8. Notifications

One OS notification when:

- someone asks for the user's review;
- someone answers a thread the user takes part in;
- the user's own PR gets "changes requested", or its CI goes from another state to failed.

Rules:

- What one refresh of a host finds is one notification: the item itself, or "5 pull requests need you".
- The first load of an account or a repository never notifies, and neither do the user's own actions.
- A PR whose pane is focused does not notify.
- A click opens the PR and its thread, or the all pull requests page for a combined one.
- `[notify] pull_requests` (default on) turns them off; `sound` applies as today.

## 9. Errors and offline

Each account has its own state: `ok`, `offline`, `signed_out`, `limited`.
A state change shows inside the views; it never raises a toast by itself.

| Case | Behavior |
|---|---|
| Host not reachable (VPN off, DNS, timeout) | The last data stays, with "<host> is offline. Showing data from 14:20." and Retry. Automatic retries after 30 s, 1, 2 and then every 5 min. |
| While offline | Reading loaded data and writing drafts work. Submit, Send now, Reply, Resolve and Merge are disabled with the reason. |
| A PR whose commits were never fetched, while offline | Overview works; Files says the diff needs a connection. |
| Token expired or revoked (401) | `signed_out`: refreshes stop, the views show "Sign in again". Drafts stay. |
| Not allowed (403, 404 on a write) | The action's own place shows the host's text. |
| Certificate not trusted | A message of its own that names the certificate problem, not "offline". |
| `git fetch` fails | Files shows git's text and Retry. The rest of the pane works. |
| An answer Mkrew cannot read | That PR shows "Could not read the answer of <host>"; the log has the field, never the body. |

Requests time out after 10 s to connect and 30 s in total.
Only reads are repeated automatically; a write is never repeated without the checks below.

### 9.1 New commits during a review

Submit first asks the host for the current head.
If it is not the head on screen, nothing is sent: the pane loads the new commits and the dialog says how many there are.

Loading a new head re-anchors each draft: the quoted lines are searched on the same side of the new diff.
Found once, the draft moves there. Else it becomes `outdated`, moves to the top of its file, and stays editable.
Submit is disabled while an outdated draft exists; the user moves it to a line, turns it into a general comment (with file and quote in its text), or discards it.

### 9.2 Sending a review

The review is saved as `sending` before the first request.

- **GitHub:** one request creates the review with its comments and verdict, pinned to the head. It succeeds or fails as a whole.
  If the user has a pending review from the web, GitHub refuses; the dialog says so and links to it.
- **GitLab:** each draft becomes a server draft note, its server id saved after each one; then all are published together; then the verdict is sent with the head's SHA.
  The summary is a draft note without a position.
  Publishing also sends draft notes the user wrote on the web, so the dialog names their number before Submit.

When GitLab refuses a note after it took others, Mkrew deletes those notes again and the review is a draft as before, so an edit is never overtaken by an old text.

When an answer is lost, the review becomes `unknown`.
Before anything is sent again, Mkrew reads the PR and looks for what arrived: on GitHub a review by the user on that head with the same body and comments; on GitLab the saved server ids, then unsaved notes with the same position and text.
Only what is missing is sent. If the host cannot be asked, the review waits, and its drafts are locked with "Checking what was sent".

When GitLab took the comments but refused the verdict, the state is `partial`: "Comments sent. Approve failed: <reason>", and Retry sends only the verdict.
Drafts are deleted only after the host confirms them.
A daemon that starts and finds `sending` treats it as `unknown`.

## 10. Security

- Tokens travel only over HTTPS and only to the account's own host. Plain HTTP is accepted for loopback addresses only, for tests.
- Redirects are followed for reads on the same host only, never for writes.
- The token never appears in an error, a log line, a protocol message or a process argument.
- `git fetch` uses the user's own git credentials, not the API token.
- PR text, branch names and paths are untrusted: git gets refs built from the PR number, and paths go after `--`.
- Links open only for `http` and `https`.
- `mk` has no command that submits, approves or merges, and the relay of `mk web` refuses `forge.*` requests.
  This prevents accidents and is not a security boundary: an agent runs as the user and could call `gh` itself.
- SPEC §1 gets the new outbound requests: only to hosts the user connected.

## 11. Testing

No test uses the network, a real token or the real keyring (`MKREW_SECRETS=memory`).
Fixtures are synthetic: no real names, hosts or repository paths.

- **Core:** remote URL forms and aliases, re-anchoring (moved, gone, found twice, old side), notification decisions.
- **Clients:** a loopback fake of each host. Paging, missing fields, capabilities, GitLab below 16.9, 401, 403, 429, a certificate failure, a redirect to another host.
- **Submit:** the connection cut after every single step on both hosts, then a retry: each comment exists exactly once. A daemon restart in `sending`. A verdict refused after the comments. A head that moved.
- **Git:** real temporary repositories. HEAD, branches, index and files are unchanged after a fetch; force push; checkout twice.
- **UI model:** groups and counts, inline rows in Unified and Split, disabled reasons, offline state.
- **Protocol:** round trips, and an old layout without PR leaves still loads.

The e2e kit does not apply: it drives web pages with Playwright, and this is a native GPUI window.
Instead, `scripts/smoke.ps1` runs against the fake hosts, with dark and light screenshots of these cases:

| ID | Case |
|---|---|
| PR-01 | Connect a host; the PRs tab fills |
| PR-02 | Wrong token: the reason shows and the form keeps its text |
| PR-03 | Open a PR, comment on an added and on a removed line, restart, drafts are still there |
| PR-04 | Submit with Request changes on GitHub and on GitLab |
| PR-05 | Host goes offline and comes back; writes are disabled in between |
| PR-06 | New commits arrive during a review; a moved and an outdated draft |
| PR-07 | Merge refused with a reason, then allowed |
| PR-08 | Checkout twice opens one task |
| PR-09 | All pull requests page over two hosts opens the right workspace |
| PR-10 | Narrow pane, long titles, 300 files |

A manual check on the real GitLab over the VPN goes to HUMAN_CHECKS, on a test MR the user chooses.

## 12. Delivery

Two plans, as for meetings:

1. **Engine:** core types, accounts, clients, git, sync, submit, protocol, notifications.
2. **UI:** connect form, PRs tab, PR pane, threads, submit, page, merge, checkout.

The first plan's first task reads the GitLab version and checks one real MR's `diff_refs` and capabilities with the user's token, read-only, before the client is written.
