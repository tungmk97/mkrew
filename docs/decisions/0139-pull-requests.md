# 0139 - Pull requests: the daemon reviews GitHub and GitLab changes

- Date: 2026-12-27
- Status: accepted and implemented (design `docs/superpowers/specs/2026-12-26-pull-requests-review-design.md`)

## Context

The user wants to review pull requests and merge requests inside Mkrew: list them, read the diff, comment, give a verdict, merge and check out.
Repositories live on github.com and on a self-hosted GitLab that is reachable only through a VPN and has a certificate from a company CA.
A review is written over some time, and the connection can be cut while it is sent.

## Decision

- The daemon calls the host APIs itself, over HTTPS with `ureq`.
  `gh` is used only to read its token, for an account that signs in that way.
- Diffs come from local git.
  The head of a PR is fetched with the user's own git credentials and kept under `refs/mkrew/pr/`.
  No branch, tag, index or file of the user changes.
  The host API gives metadata, threads and CI only.
- Drafts stay in SQLite until the user submits.
- A 2xx answer to a write counts only with the field the host documents, so a proxy page never drops drafts.
- A GitHub account is for github.com only: GitHub Enterprise is not supported, and the token goes nowhere else.
- A stop of the daemon waits 3 s for host requests, `gh` and `ssh`; a send that is cut becomes `unknown` at the next start.
  `gh` and `ssh` calls end after 15 s.
- Certificates are checked against the operating system's store.
  There is no option to skip the check.
- A token is stored in the OS keyring, or not stored at all and asked from `gh` when needed.

### Sending a review without posting it twice

- The review is saved as `sending` before the first request, and every step is saved before the next one.
  On GitLab the stored phase (`staging`, `publishing`, `withdrawing`) says what a draft note that is gone means.
- A lost answer, which includes a 5xx answer to a write, makes the review `unknown` and locks its drafts.
  At the next Submit, Mkrew asks the host what it has and sends only what is missing.
- The host may still be working, so nothing is concluded absent or sent again for 60 s (the settle time).
  If everything arrived, the submit finishes at once.
- When Mkrew cannot tell, the user checks the host and unlocks the review.
  Unlock keeps all text and can lead to a double post.

The exact rules are in section 9.2 of the design.
These cases can still post a comment twice or take one comment for another, and are accepted:

- The user publishes or deletes Mkrew's pending notes on the web during a cut send.
- The user has an equal comment on the host within the time window of the check.
- This computer's clock is corrected by more than a minute between a lost answer and the retry.

### The UI

- The PRs tab has `Ctrl+Shift+9`, because the Security tab has `Ctrl+Shift+8`.
  The page of all pull requests has no key of its own: the same key toggles it.
- A PR has one pane per workspace, not per window, because tabs belong to a workspace.
  "Open again", after the account was connected again, therefore changes the PR of the same tab.
- The Overview is a virtual list, like the diff.
  Layout and paint of 100 comment cards took about 100 ms a frame, and caching the elements could not fix that.
  The cost: only drawn cards have tab stops, so the Overview walks Tab itself.
- Quotes and lists nest at most 8 deep, in every Markdown view: a host comment can nest without end, and each level costs layout time.
- The daemon shows the OS notification, so the UI tells it the focused PR with `forge.viewing`.
- `forge.diff` and `forge.set_viewed` carry the head on screen, and the daemon refuses when it moved.
  A viewed mark or a comment position then never applies to changes that the user did not see.
- Unsent replies, and text that the daemon does not have as typed, go to `replies.json` in the data folder of the UI.
  This needs no protocol change or migration.
  The cost: the text is per computer, and a second client does not see it.
- The Submit dialog is locked until the daemon answers with the stored review, so it cannot post a summary twice from a stale state.
- The Merge dialog waits for the same answer to warn about an unsent review.
  A failed answer allows the merge, and no key merges.
- A merge names the head commit and the target branch on screen, and is refused when either changed.
- A draft that went out with a Submit is marked before the request and held until a loaded review no longer lists it, so a lost answer or a restart does not post it twice.
- Only the newest intent of the user counts: a jump that waits for loading is dropped after a newer action.
- A GitLab relative `/uploads` link is not handled.
- "Connect" fills in the host of the remote with the port of an http or https remote (protocol 82), and `http://` for a plain http one; an ssh port is never used, and accounts are matched by host name.
- A pane of a removed account connects that account's host, or after a restart the one host of the repository's remotes, and never guesses: a token sent to the wrong host is given away.

## Alternatives

- `gh` and `glab` processes: two programs to install and sign in to, their output and versions to follow, and no way to save each step of a send.
- Calls from the UI: closing the window would cut a send, and notifications would stop with it.
- Drafts on the server (GitLab draft notes, a GitHub pending review): they cannot be written with the VPN off, and the two hosts differ.

## Consequences

- An agent runs as the user and can still use `gh` or the API itself.
  `mk` has no command for this and `mk web` refuses `forge.*`, which prevents accidents and is not a security boundary.
- Publishing on GitLab also publishes the draft notes the user wrote on the web.
  Mkrew shows their number, and a submit refuses to start when there are more than the user was shown.
- The GitLab client was written from the documentation.
  It has not run against a real server, and the certificate check against the real one is untested.
