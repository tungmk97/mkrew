# Pull requests: review GitHub and GitLab changes inside Mkrew (design, phase 1)

- Date: 2026-12-26
- Status: implemented; engine plan `docs/superpowers/plans/2026-12-26-pull-requests-engine.md`, UI plan `docs/superpowers/plans/2026-12-27-pull-requests-ui.md`
- Inspired by: the pull request tool windows of IntelliJ IDEA
- ADR: 0139
- Protocol: 75 for the engine, 82 for the UI; migration: 0029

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
- With the VPN off, loaded PRs and drafts stay readable and editable, and nothing is lost or posted twice (section 9.2 names the accepted exceptions).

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
- The GitLab version and the API behavior the client relies on are still unchecked: the GitLab client was written from the documentation and has not run against a real server.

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
A GitHub account is for `https://github.com` only (and loopback, for tests): GitHub Enterprise is not supported, and the token goes nowhere else.
When `gh` is installed and signed in, the form offers "Use gh sign-in".
That account stores no token: the daemon asks `gh auth token` for that host and login when it needs one, and keeps it in memory only.

Where the keyring is not available (Linux), only "Use gh sign-in" is offered, with one sentence why.

"Connect" from the PRs tab fills in the host of the repository's remote.
It keeps the port of an http or https remote and writes `http://` for a plain http one; an ssh port is never used.

### 3.2 From a remote to a repository

For each repository of a workspace, the daemon reads its remotes and takes host and path from HTTPS, `ssh://` and `user@host:path` URLs.
SSH aliases are resolved with `ssh -G <alias>`, once per alias until the daemon restarts.
A `gh` or `ssh` call that does not end within 15 s is ended.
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
| Approve | not on your own PR | when the host says so; where it does not say, not on your own MR |
| Request changes | not on your own PR | not on your own MR; from version 16.9, through GraphQL |
| Summary required | for Comment and Request changes | only for a Comment with no drafts |
| Merge methods | those the repository allows | those the project allows |

Names follow the host: "PR" and `#12` on GitHub, "MR" and `!12` on GitLab. Mixed lists say "Pull requests".

## 4. Components

| Unit | Does | Depends on |
|---|---|---|
| `mkrew-protocol::forge` | Wire types and requests, shared by daemon and UI | nothing |
| `mkrew-core::forge` | Rules only: remote URL parsing, draft re-anchoring, "what needs the user" decisions. Pure. | protocol types |
| daemon `forge/github.rs` | GitHub GraphQL and REST to the shared types | HTTP |
| daemon `forge/gitlab.rs` | GitLab REST and GraphQL to the shared types | HTTP |
| daemon `forge/http.rs` | One origin and token, limits, error classes | `ureq` |
| daemon `forge/mod.rs` | The client trait, accounts, account states, choosing the client | store, keyring |
| daemon `forge/remotes.rs` | Remotes, SSH aliases, `gh` sign-in | git, `ssh`, `gh` |
| daemon `forge/diff.rs` | Fetching the commits, the sides of a diff, moving drafts | git, store |
| daemon `forge/sync.rs` | Repository links, refresh, back-off, cache writes, events, news | the units above |
| daemon `forge/submit.rs` | Sending a review, recovering from a cut, unlock | client, store |
| daemon `server/forge.rs` | Requests from the UI | the units above |
| UI `pr_view.rs` | View model: lists, PR pane state, inline thread rows. No gpui drawing. | protocol |
| UI `shell/pr*.rs` | Drawing: tab, pane, submit dialog, page, connect form | `pr_view.rs`, `widgets.rs` |

Both clients implement one trait, because the two hosts are two real implementations.
HTTP uses `ureq`, already in the workspace, with its `platform-verifier` feature.
Calls block, so they run in `spawn_blocking`, and `forge.*` requests run beside the connection's read loop like `db.*`.
Saving the review text, saving a draft and removing one touch only the store; they are answered in request order, so a later save wins.
On GitHub a PR is loaded with at most its first 100 commits and its last 100 general comments.

A request that needs a repository of a workspace (files, diff, viewed mark, submit, comment, checkout) carries a `RepoRef`: the workspace and the repository folder.
A diff line is a pair of an old and a new line number: a removed line has only the old one, an added line only the new one.
The daemon fills the line counters GitLab needs from its own diff and never takes them from a client.

### 4.1 Git

- `git fetch` of the head ref (`refs/pull/<n>/head` or `refs/merge-requests/<n>/head`) into `refs/mkrew/pr/<account id>-<path hash>/<n>/head`.
  The target branch is fetched into `base` beside it only while the base commit is still missing, so a deleted target branch does not fail the head.
  No branch, tag, remote-tracking ref, index or file of the user changes. ADR 0010 gets this as a new exception.
- The diff goes from the merge base of `base_sha` and the head to the head. The file list uses the existing `Side::Between`, and the UI reuses the Diff pane's row drawing.
  GitHub's base can be the tip of the target branch; on GitLab `diff_refs.base_sha` is the merge base, so comment positions match the server.
  PR diffs pin their diff options, so viewed marks and drafts do not depend on the user's git config.
- Fetch runs when a request needs the diff and a commit is missing, never for a whole list.
- Refs of PRs that left the cache (section 5) are deleted. Removing an account deletes its refs, as far as git allows.
  Only refs of accounts in this data folder are touched: other data folders use the same clones.

## 5. Data

Five tables, in one migration:

- **`forge_account`**: id, kind (`github` or `gitlab`), base URL, login, version, token source (`keyring` or `gh`), created time. Unique on base URL and login.
- **`forge_repo`**: project, repository folder, chosen remote, chosen account.
- **`pr_cache`**: account, repository path, number (0 is the list of the repository), JSON of the last load, load time, head at the user's last review sent from Mkrew, the task of a checkout.
  Rows of closed PRs go 7 days after their last load, unless they have an unsent review or their checkout task still exists.
  So do rows still cached as open that a later list of their repository no longer has; a list of 200 PRs (the page cap) may be cut and removes nothing.
- **`pr_review`**: one unsent review per account and PR: summary, verdict, state (`draft`, `sending`, `unknown`, `partial`), why the last submit stopped, the head, base and start commits it is sent against, start time, the send phase, the server id of the summary, when an answer was lost.
- **`pr_draft`**: comments of a review, each with its server id once the host has it: author (`user` or an agent profile id), body, finished or not, old and new path, first and last line, quoted lines, its head, the hash of the file's diff text, outdated or not.

`author` exists in phase 1 so that phase 2 needs no migration of drafts; phase 1 writes only `user`.
`doc_comment` is not reused: it anchors to a file in the working tree and carries agent delivery states.
Viewed marks reuse `viewed_file` with the list key `pr:<account id>:<repository path>:<number>`; a mark falls when that file's diff text changes, as today.

Removing an account asks first and names the number of unsent comments it deletes.
A window that also holds typed text the daemon does not have asks about that text first.
When the daemon holds no draft of the account, this is the only question; else a second one follows and names the number.

The UI keeps unsent replies, and the summaries and drafts that the daemon does not have as typed, in `replies.json` in its data folder (a machine window has its own file).
They are UI state: per computer, and not seen by a second client.

## 6. UI

All of it follows SPEC §14 and the skill `mkrew-ui-design`.
One rule changes: status colors may also mark CI and review results, always with an icon and text (in a list row the text of the CI mark is its tooltip).
All views work in machine windows and use the accounts of that machine; the connect form says so.

### 6.1 PRs tab (right panel, `Ctrl+Shift+9`, macOS `ctrl-cmd-9`)

`Ctrl+Shift+8` belongs to the Security tab.
The same key again, while the tab is on screen, opens the page of all pull requests, as `Ctrl+Shift+2` toggles Tasks and Jira.
The links of a repository are kept for 5 min, so a changed git remote shows at the latest 5 min later, or at once with Refresh.

- A filter field, then the groups **Needs my review**, **Mine**, **Others** (folded at first), each with its count.
- "Needs my review" holds open, non-draft PRs that ask for the user's review, directly or (on GitHub) through a team, and that the user has not reviewed since it was last asked.
- A row: number, title, author, age, CI mark, open threads when the list answer says them. Draft PRs are dimmed.
- Several repositories give the same Repo chip row as the Git tab.
- The sidebar shows the "Needs my review" count per workspace; zero shows nothing.
- Empty states: no matching account ("Connect <host> to see its pull requests." with Connect), no remote on a known host, no open PR.

### 6.2 PR pane

A new leaf of the split tree, so it opens as a tab or beside a terminal, and is restored after a restart.
One pane per PR and workspace, because tabs belong to a workspace: opening a PR again focuses its pane inside that workspace.

The header shows number, title, branches, CI, and the buttons Checkout, Merge and "Open in browser".
The footer shows the unsent review ("2 drafts, not sent") and **Submit review**.

- **Overview:** description, reviewers with their state, CI jobs with links, general comments and events in time order.
- **Files:** a file tree with viewed boxes and thread counts, and the diff. A narrow pane replaces the tree with a menu.
- **Commits:** picking one shows only its changes. Comments are off there.

"Changes since my last review" appears when the head moved since the user's last submitted review.
After a force push the old head is not an ancestor of the new one; the button is then disabled with that reason.

Descriptions and comments use the existing Markdown view.
Raw HTML shows as text, and remote images show as links: loading them could leak the reader's address or need the token.
Quotes and lists nest at most 8 deep; what is deeper is drawn in the last level.

The Overview is a list that draws only what is on screen.
Tab and Shift+Tab walk it item by item and bring each one into view.
A push that changes the file on screen keeps the reading position, at the nearest line number.
The pane draws a ring at its edge while it holds the keyboard itself.

A pane whose account was removed says so and keeps the typed replies, with Copy and Discard.
When the same login of the same host was connected again while the app runs, "Open again" shows the PR in the same tab.
It opens or focuses another tab when that pane has typed replies or another pane already shows the PR.
Else the pane offers "Connect", which opens the form for the host of the removed account.
After a restart the account is not known, so the form takes the host of the repository's remotes, and only when they are all on one; else a toast sends the user to Settings.
The GitHub form says that the token goes to github.com.

### 6.3 Threads and drafts in the diff

- Threads and drafts are rows of the diff list right under their last line, in Unified and Split.
- A sent thread has a solid border; a draft has a dashed accent border and the label "Draft".
- Clicking a line picks it and opens the comment field under it, with the keyboard in it.
  Shift+click extends the range on one side, old or new, and the field moves with its text.
  A field with nothing in it leaves no draft, and Escape closes it.
  An unchanged line belongs to the new side. A range on the old side starts and ends on removed lines.
- After a push or a reconnect the diff goes to the field being typed in only when it was on screen.
- **Add to review** (default, `Ctrl+Enter`) saves a draft. **Send now** posts that single comment; on lines it is refused when the head moved or the lines are not in the diff.
- Reply, Resolve and Reopen go to the host at once. A reply to a GitHub conversation comment is posted as a new comment.
- A resolved thread folds to one line. Threads whose line is no longer in the diff are listed at the top of the file as "Outdated".
- Text being typed is saved within a second as an unfinished draft, so closing the app does not lose it.
  Submit never sends an unfinished draft: the dialog names their number and asks to add or discard them first.

### 6.4 Submit

The dialog shows the draft count, the summary, and Comment, Approve or Request changes.
A choice that is not possible is disabled and shows its reason.
Where the host requires a summary, Submit stays disabled until there is one and the field says so.
An Approve with no drafts and no summary is allowed.
On GitLab the dialog names the number of pending comments on the host, which Submit publishes too, and says that some may be from an earlier try.
Submit carries that number (0 when none was shown) and is refused before anything is sent when the host has more.
The number is unknown, not 0, when the host could not be asked.

### 6.5 All pull requests (`Ctrl+Shift+9` on the PRs tab)

The page has no key of its own.
A page like the Board, with **Needs my review**, **Mine** and **All**, grouped by repository.
It covers only repositories of workspaces in Mkrew. Two workspaces on one repository give one group.
A row opens the workspace and the PR pane; with several workspaces, the one on screen, else the most recently used one.
"Most recently used" is kept in memory only, so after a start the first workspace of the sidebar order wins.

### 6.6 Merge and Checkout

- **Merge** is enabled only when the host says the PR can be merged; else it shows the host's reason.
  A dialog confirms, with the allowed methods and "Delete source branch" (preset from the host).
  It warns when an unsent or unknown review of this PR exists.
  The request names the head commit and the target branch on screen.
  The daemon loads the PR again and refuses when the head moved, the target branch changed or a merge is no longer allowed.
  On GitHub Mkrew deletes the branch itself: only in the same repository, never the target or default branch, only while it is still at the merged commit, and never after a lost answer.
- **Checkout** creates a task "Review !12: <title>" with a worktree whose new branch starts at the PR's head.
  It works for the repository of the workspace folder only, not for child repositories.
  Terminals, agents, the Git tab and removal then work as for any task worktree.
  A `.worktreeinclude` entry is skipped where the PR's files have a symlink or junction at or above its destination, so no copy leaves the worktree.
  A second Checkout of the same PR returns the same task while it has its worktree.
  The worktree is never moved, also when the PR has new commits, so it can be behind the PR.
  When the PR closes, the PR pane offers to remove the worktree; Mkrew never removes it by itself.
  A finished checkout opens the worktree only if the pane still has the keyboard of the active window and no field of it is being typed in; else a toast says that it is ready.

### 6.7 Keyboard

`n` / `p`, `v` and `d` act as in the Diff pane. `]` / `[` go to the next / previous open thread.
`Ctrl+Enter` in a comment field adds the comment to the review; elsewhere in the PR pane it opens the Submit dialog, and in that dialog it submits.
Every action is in the command palette. The one exception is picking a commit, which happens in its list.
The actions of the pane are there as "Pull request: …".

## 7. Refresh

- The daemon loads each list every 5 min. It also loads the changed PRs that concern the user: a review is asked, the PR is theirs, or they wrote in a thread.
- The daemon does not know what is on screen.
  Every 60 s the UI asks again, with `refresh: true`, for the PRs tabs, the page and the open PRs of every window that is not minimized or hidden.
- The daemon answers from its cache when the data is younger than 10 s. Opening a tab or a PR asks at once. Refresh is also a button.
- Requests of one account run at most 4 at a time.
- After a failure the background refresh of that account waits 30 s, 1, 2 and then 5 min.
- A rate limit answer pauses the account until the time the host names. Reads the user asks for are answered from the cache meanwhile.
- After a write of the user the PR is loaded again. News of others found by that load is announced too.
- The UI gets `forge.changed` events with ids, then asks for what it shows.

## 8. Notifications

One OS notification when:

- someone asks for the user's review;
- someone answers a thread the user wrote in;
- the user's own PR gets "changes requested", or its CI goes from another state to failed.

Rules:

- What one refresh of an account finds is one notification: the item itself, or "5 pull requests need you", counting distinct PRs.
  Several kinds of news about one PR name the first kind.
- A repository that several workspaces share notifies once, for the first unarchived one.
- The first load of an account or a repository never notifies, and neither do the user's own actions.
- A PR whose pane is focused does not notify. The daemon shows the notification, so the UI tells it the focused PR with `forge.viewing`.
- A click opens the PR and its thread, or the all pull requests page for a combined one.
  An open dialog or confirmation keeps the keyboard.
- `[notify] pull_requests` (default on) turns them off; `sound` applies as today.

## 9. Errors and offline

Each account has its own state: `ok`, `offline`, `signed_out`, `limited`, `untrusted`.
A state change shows inside the views; it never raises a toast by itself.

| Case | Behavior |
|---|---|
| Host not reachable (VPN off, DNS, timeout) | The last data stays, with "<host> is offline. Showing data from 14:20." and Retry. Automatic retries after 30 s, 1, 2 and then every 5 min. |
| While offline | Reading loaded data and writing drafts work. Submit, Send now, Reply, Resolve and Merge are disabled with the reason. |
| A PR whose commits were never fetched, while offline | Overview works; Files says the diff needs a connection. |
| Token expired or revoked (401) | `signed_out`: refreshes stop, the views show "Sign in again". Drafts stay. |
| GitLab answers 401 to an approve or a merge | A refusal of that action, not a lost sign-in: GitLab also answers so when the user may not, or has already approved. |
| Not allowed (403, 404 on a write) | The action's own place shows the host's text. |
| A 5xx answer | On a read: offline. On a write: the answer counts as lost, because part of it may be done. |
| A 2xx answer to a write without the field the host documents (such as `id` or `data`) | Lost, as above: it may be a proxy's page. Drafts stay. |
| Reply or Resolve on a thread that is not in the cached PR | Refused without a request. |
| The answer to Send now, Reply, Resolve or Merge is lost | It is not sent again. The PR is loaded again and the user is told to check on the page. |
| Certificate not trusted | A message of its own that names the certificate problem, not "offline". |
| `git fetch` fails | Files says what could not be fetched and what to check, with Retry. Git's own text is not shown: it can hold credentials. The rest of the pane works. |
| An answer Mkrew cannot read | That PR shows "Could not read the answer of <host>"; the log has the field, never the body. |

Requests time out after 10 s to connect and 30 s in total.
Only reads are repeated automatically; a write is never repeated without the checks below.
A stop of the daemon waits 3 s for a request that is running; a cut send becomes `unknown` at the next start.

### 9.1 New commits during a review

Before a send, the daemon places the drafts on the current diff and asks the host for the current head.
If it is not the head on screen, nothing is sent: the pane loads the new commits and the dialog says how many there are.

Loading the files of the whole PR re-anchors each draft. It stays where it is when its file's diff text did not change.
Else the quoted lines are searched on the same side of the new diff. Found exactly once, the draft moves there.
Else it becomes `outdated`, moves to the top of its file, and stays editable.
An outdated draft is searched again at each load. A file over the diff size limit makes its drafts outdated on a move.
Submit is disabled while an outdated draft exists; the user moves it to a line, turns it into a general comment (with file and quote in its text), or discards it.

### 9.2 Sending a review

The review is saved as `sending`, with the commits it is sent against, before the first request. One sender runs per PR.
Every step is saved before the next request.

- **GitHub:** one request creates the review with its comments and verdict, pinned to the head. It succeeds or fails as a whole.
  The body is the summary and the comments without lines.
  If the user has a pending review from the web, GitHub refuses; the dialog says so and links to it.
- **GitLab:** each draft becomes a server draft note, its server id saved after each one; then all are published together; then the verdict is sent.
  Approve names the head's SHA. Request changes cannot name one.
  The summary is a draft note without a position.
  Publishing also sends draft notes the user wrote on the web (section 6.4).
  The review stores its phase: `staging`, `publishing` or `withdrawing`.

When GitLab refuses a note after it took others, Mkrew deletes those notes again and the review is a draft as before, so an edit is never overtaken by an old text.
If they cannot be deleted, or the host goes offline or limits requests while it holds notes, the review is `unknown`.

When an answer is lost (a cut connection, or a 5xx answer to a write), the review becomes `unknown` and its drafts are locked.
The next Submit of an `unknown` review first reads what arrived, and stays on the commits it was written for.

- **GitHub:** a review by the user on that head with the same verdict, body and comments, not older than the send. A dismissed approval or change request counts.
- **GitLab:** the saved server ids in the list of draft notes, and unsaved notes there with the same place and text.
  A note that is not in the list is looked for among the user's published notes since the send, by place and text.
  Found, it is public. Else it is sent again.
  In the `publishing` phase the saved ids left the list together: one of them found shows that all are public. With none found the review stays `unknown`.
- The time of the send is compared on the host's clock, with 1 min of tolerance, or 5 min when the host sends no date.

If everything arrived, the submit finishes at once.
Else nothing is concluded absent or sent again until 60 s after the answer was lost, because the host may still be working.
Only what is missing is sent. If the host cannot be asked, the review waits.

**Unlock** (`forge.unlock`) is the user's way out of an `unknown` review, after checking the host.
It also waits 60 s, tries to delete Mkrew's own draft notes, and makes the review a draft again with all text.
The UI warns that this can post a comment twice.

When the comments are public but the verdict is not, the state is `partial`: "Comments sent. Approve failed: <reason>", and Retry sends only the verdict.
A `partial` review with verdict Comment, no drafts and no summary is closed by Submit without sending anything.
Drafts are deleted only after the host confirms them.
A daemon that starts and finds `sending` treats it as `unknown`.

The UI marks a draft that goes out with a Submit and does not save or send it again until a loaded review no longer lists it.
A "Send now" whose answer was lost, or that the app quit during, stays an unfinished draft, and the UI asks before it sends that text again.

Accepted exceptions, where a comment can be posted twice or taken for another:
the user publishes or deletes Mkrew's pending notes on the web during a cut send;
the user has an equal comment on the host within the time window;
this computer's clock is corrected by more than a minute between a lost answer and the retry.

## 10. Security

- Tokens travel only over HTTPS and only to the account's own host. Plain HTTP is accepted for loopback addresses only, for tests.
- Redirects are followed for reads on the same host only, never for writes.
- The token never appears in an error, a log line, a protocol message or a process argument.
- `git fetch` uses the user's own git credentials, not the API token.
- PR text, branch names and paths are untrusted: git gets refs built from the PR number, and paths go after `--`.
- Links open only for `http` and `https`.
- `mk` has no command that submits, approves or merges, and the relay of `mk web` refuses `forge.*` requests.
  This prevents accidents and is not a security boundary: an agent runs as the user and could call `gh` itself.
- A machine window can use `forge.*`: `mk proxy` passes every request on.
  A token typed there is stored on that machine, not on this computer.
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

The first plan's first task, which reads the GitLab version and checks one real MR's `diff_refs` and capabilities with the user's token, read-only, has not run.
