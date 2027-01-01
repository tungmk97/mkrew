# Human checks

The build loop never stops to ask you. Everything that needs your eyes, hands or decision
lands here. Skim it at the end of each milestone (or when `scripts/status.sh` says so).

How to answer: write your answer under the item, move it to "Done", and if the loop status is
`WAITING_HUMAN` set `status: RUNNING` in `docs/PROGRESS.md`. Then restart the loop.

## Waiting (blocking)

_Items that stop the loop until you answer._

- [ ] **Pull requests UI on the real GitLab (ADR 0139).** This was a release gate.
  On 2026-12-31 the user chose to release v0.16.0 without it, so these three are still to do:
  1. Run the GitLab probe `.superpowers/sdd/2026-12-26-pull-requests-engine/probe-gitlab.py`.
     The script is not in git: it is in the main checkout only.
     It passes when the version is 15.9 or later, every request answers 200, and the MR shows `diff_refs` with `base_sha`, `start_sha` and `head_sha`.
  2. Connect the real GitLab over the VPN, and make sure that there is no certificate error.
  3. Do one full review on a test MR of the real GitLab: read, comment on lines, submit.
     Include "Request changes" by a user who is not a reviewer of that MR.

- [ ] **In-app update — your commits (ADR 0071).** Commit the paths the agent may not:
  `.github/workflows/release.yml` (Inno setup, `--app`, tag check, no `--draft`),
  `packaging/mkrew.iss` (`LaunchAfterUpdate`), the deletion of `packaging/mkrew.wxs`, and
  `docs/BUILD_VI.md`. Then bump `version`, commit, `git tag v<next>` and push both. The first
  release is what installed copies compare against; the updater only runs in builds that have it.

## To verify (non-blocking)

_Things the agent could not verify automatically (visual checks, real agents, Windows-only behavior).
The loop keeps going; report problems by adding a task line to PROGRESS.md or writing them here._

### To verify - 2027-01-01 Smooth UI (ADR 0155)

Tests cover the logic, and the sandbox showed the main paths; these need real agents, your keyboard or a real account.

- [ ] **Typing during git work:** commit in a repository with a slow hook, or push over a slow network, and type in another pane: every key shows at once.
- [ ] **Viewed marks:** press `v` quickly on several files: no mark goes away and comes back.
- [ ] **Remove a worktree while its Fetch runs:** it either goes away or can be removed on the next try.
- [ ] **Push:** push from the Git tab, then pick another branch at once: the branch you were on is the one on the remote.
- [ ] **Diff:** scroll into a long diff while an agent edits that file: the place stays. Another section or commit starts at the top.
- [ ] **Busy screen:** with your usual agents working in several windows, typing, scrolling and the right panel stay smooth; Task Manager shows less CPU for `mkrew.exe` than 0.16.0.
- [ ] **Clocks and marks:** elapsed times, spinners, the running arc and the meeting clock keep moving in every pane and window.
- [ ] **Unikey (Telex):** type Vietnamese in the composer, in Chat and in Peek; move between agents in Peek in the middle of a word: no letters are lost or doubled.
- [ ] **Voice:** dictate into the composer with the right panel open: the text goes to the field with the ring.
- [ ] **Reconnect:** type in Broadcast, Ask AI, Run setup, a schedule and a database connection, then restart the daemon: the text is still there and can be sent.
- [ ] **Needs you:** split panes and drag dividers beside finished Claude and Codex sessions: the count does not jump, and a waiting approval stays.
- [ ] **Run and schedules:** Stop, Restart and Run now say what happens until it is done; arrows, Enter, Space, `r` and Shift+F10 work in the Schedules tab.
- [ ] **Jira:** Refresh keeps the list and its place; in the Kanban the arrow keys keep the card in view.
- [ ] **Chat:** in a long conversation the view follows while the agent writes and stays put after you scroll up; scrolling through long turns, Tab, and a font change while scrolled up do not jump.
- [ ] **Chat selection:** drag a selection over several long turns with the wheel and copy it; look at a long Chat in the light theme.
- [ ] **Board:** with more than 30 Done cards, "Show all" shows the rest; dragging a card to the top of the cut column puts it first.

### To verify - 2026-12-30 Pull requests UI (ADR 0139, SPEC §20R)

Restart the daemon and the UI together after installing (protocol 82).
The open items of "Pull requests engine" below are still open.

- [ ] **States too short for the fake host:** check visually "Getting the commits...", Retry of a diff that failed, "Checking out..." and "Resolving...".
- [ ] **A limited account:** after a rate limit, the views and the Settings page show the state.
- [ ] **Compact sidebar:** check visually the count of waiting reviews on a workspace whose avatar also has a status mark.
- [ ] **Real keyboard and mouse:** while a moved draft is placed, Enter places it and Esc stops; selecting text in a comment card and using a link there work.
- [ ] **Vietnamese typing in a comment:** click a line and type with Unikey; the IME window is at the caret.
- [ ] **A big pull request:** on the real screen, open a pull request with 300 files and scroll the file tree, the diff and the Overview: no stutter, also while a reply is typed.
- [ ] **Floating transcript beside a PR pane:** during a meeting, open the floating transcript window while a PR pane is open: both work and the keyboard goes where you click.
- [ ] **A machine window:** connect a host there, open a PR, and the connect dialog names the machine.
- [ ] **gh sign-in:** connect github.com with "Use gh sign-in" and your real `gh`.
- [ ] **A relative `/uploads` link of a real GitLab:** find an MR with an attached file or image, and see where its link leads.

### To verify - 2026-12-30 Floating transcript (ADR 0153)

Checked on the hidden desktop with a fake speech service (screenshots `docs/screenshots/meeting-float-*`): opening, languages, scrolling, selection, pin, the way back, the end of the meeting, a lost service, a lost daemon and a restart.
Windows reports the window as left out of capture while the setting is on; a real call was not at hand.

- [ ] **Teams, whole screen shared:** the other person does not see the window; with the setting off they do.
- [ ] **Zoom:** the same.
- [ ] **Full screen call:** the window stays above it.
- [ ] **Keyboard:** open the window from the palette, go on typing in the call app, scroll the window with the wheel.
- [ ] **Mouse:** move the window by its header, resize it at its edges, select words and copy them with Ctrl+C.
- [ ] **Two displays with different scale:** open, drag across, close, open again; then unplug the display that held it.
- [ ] **Way back:** with Mkrew minimized, and with Mkrew in the tray.

### To verify - 2026-12-31 Flat sidebar (ADR 0152)

- [ ] **Your own list:** the tabs' numbers match the rows; each session that needs you has an amber dot and a bold title, and turns into a green check after you open it.
- [ ] **Hover:** a header shows New session, Pin and More instead of its chips; a row shows ✕ over the end of its title; the tooltips show the full title and the exact time.
- [ ] **Drag:** move a workspace header, a session and a run command to another place.
- [ ] **Keyword colors:** a session's keyword has the same color in the sidebar as on its tab, in dark and light.
- [ ] **macOS:** ⌘K focuses the search and ⌘J opens the next session that needs you.

### To verify - 2026-12-30 Seamless frame (ADR 0149)

Checked on the sandbox in Mkrew Dark and Mkrew Light (screenshots `docs/screenshots/seamless-frame-*`).

- [ ] **Your screen:** the right panel's edge against the terminal is easy enough to see without a line, in your theme.
- [ ] **Drag:** the empty room between the workspace name and the first tab moves the window, and a double click there maximizes it, also while a dialog is open.
- [ ] **Resize:** drag the sidebar's edge: the first tab follows it without a jump.
- [ ] **Another computer:** its window keeps the name in the computer chip; the tabs start right after the workspace name when the two do not fit in the sidebar's width.
- [ ] **macOS:** the first tab lines up with the main area, in a window and in full screen; the empty room drags the window.

### To verify - 2026-12-30 Tools pane (ADR 0151)

Checked in the smoke sandbox (screenshots `docs/screenshots/tools-*`): palette, list, search, JSON good and broken, Hash with compare, Generate, JWT, Timestamp, Tab, a pane under 640 px, dark and light.
The sandbox shares your clipboard, so copy and paste were not tried.

- [ ] **Paste and copy:** paste JSON with Ctrl+V: the result is there at once; Ctrl+Shift+C and the Copy button copy it, and the button says "Copied".
- [ ] **Big text:** paste a JSON file of about 4 MB, also a minified one (one line), and scroll it sideways: the window stays usable and the text follows; one over 5 MiB is refused with a message.
- [ ] **Move:** drag the pane to another tab and to its own window: the text is still there.
- [ ] **Database pane:** its SQL editor now shares its code with Tools: type, select with the mouse, paste, undo, switch SQL tabs, Ctrl+Enter.
- [ ] **Vietnamese typing:** type with Unikey in the input and in the search.

### To verify - 2026-12-30 Connect to a computer (ADR 0147)

Checked on the sandbox with hosts that do not answer (screenshots `docs/screenshots/connect-computer-*`): the failure, Save anyway, Cancel during a check and Edit while the window runs. A real computer was not at hand.

- [ ] **Connect:** workspace menu → Connect to a computer…, a reachable host: the button says Connecting…, the dialog closes and the computer's window opens with a green dot.
- [ ] **No key / no `mk`:** a host without your key shows the reason and the SSH key hint; a host without `mk` on its PATH opens Advanced by itself.
- [ ] **Edit with an unsaved file:** Settings → Machines → Edit while that window has an unsaved file: it asks first; kept open for more than a minute, it stays closed when you close it.
- [ ] **Window per workspace:** the taskbar titles read `<workspace> - This computer - Mkrew`, and the other computer's name in its windows.

### To verify - 2026-12-30 Notes: wrap and formatted copy (ADR 0148)

Checked in the smoke sandbox (dark): a long line wraps, ↑ and Shift+Home select across rows, Ctrl+A and Ctrl+C in Preview give Markdown and HTML, and the paste into the note is the same Markdown.

- [ ] **Paste into apps:** copy a note with a heading, bold text, a nested list and a table from Preview; paste it into Word, Teams and Outlook.
- [ ] **Mouse:** click and drag on the lower rows of a wrapped line; the caret goes under the pointer.
- [ ] **Split:** drag the divider: the rows are cut again, and the page still follows the scroll. Also in light.

### To verify - 2026-12-29 Audio, video and PDF preview (ADR 0146)

Not built (drive C): the crate was type-checked only, and the formats were tried in headless Edge.
Run `sh scripts/verify.sh` first.

- [ ] **Hover:** `mp4` shows a frame, `mp3` its cover, `wav` only its size; dark and light.
- [ ] **Click:** `mp3`, `wav` and `mp4` play in the floating preview; Space pauses; Esc (also after a click on the player), ✕ and a click outside close it and the sound stops.
- [ ] **PDF:** a click shows the pages; after a click inside the pages the viewer keeps the keys, so Esc may not close the preview; ✕ and a click outside do.
- [ ] **Tab:** a double click and ⇲ open a tab that waits for Play; it is still silent after a restart of Mkrew.
- [ ] **Overlays:** the palette, a menu and dragging the preview's top strip hide the player; it comes back after.
- [ ] **Images:** `png`, `jpeg`, `gif` and `svg` still hover and open as before; `avif` opens.

### To verify - 2026-12-29 Database grid: scroll, sort, filter

Written without a build or a test run (drive C): `sh scripts/verify.sh` comes first.

- [ ] **Scroll:** in a table wider than the pane, the wheel moves only the rows, Shift+wheel only sideways, and the bar under the grid drags; the same in Execute results.
- [ ] **PostgreSQL sort:** a click on a numeric key's header gives 1, 2, 3 (not 1, 10, 100), a second click the highest first; the grid goes back to its first row.
- [ ] **PostgreSQL filter:** type in a column filter and in "Filter in any column" on a large table: the footer says "Loading…", then the rows match the last text typed.
- [ ] **Look (dark + light):** the tinted row of the selected cell, the accent ring of a used filter, the sort arrow beside a full column name; "Clear filters" shows only while a filter is set.
- [ ] **`postgres_conforms`** with `MKREW_TEST_PG_URL` set: its `big` table checks the numeric order.

### To verify - 2026-12-28 Notifications and tray icon (ADR 0144)

- [ ] **Notification:** after the update, an agent that needs input and one that finishes each show a notification headed "Mkrew" with Mkrew's icon, not "Windows PowerShell"; the picture has an amber "!" or a green check. A click and the Open button both show the pane, also later from the Notification Center.
- [ ] **Replaced:** a session that needs input and later finishes leaves one entry in the Notification Center.
- [ ] **Tray:** Mkrew's icon is there at all times; a dot at its bottom right shows while an agent works (working color) and while something needs you (amber). Check a light and a dark taskbar.

### To verify - 2026-12-28 Room for tabs (ADR 0143)

- [ ] **Need you chip:** with a window per workspace and an agent of another workspace waiting, the title bar shows a bell and a number; the tooltip says how many and where; a click lists the sessions. Dark and light.
- [ ] **Run button:** it is gone after the update; Settings > General > Run button brings it back at once and hides it again, also while commands run; "Run: Start all", "Run: Stop all" and "Run: Setup…" work from the palette while it is hidden.

### To verify - 2026-12-28 Ctrl drop types a path (ADR 0142)

- [ ] **Ctrl drop:** drag a file from the Files tree over an omp chat: half the pane lights up; hold Ctrl: the whole pane lights up, also without moving the mouse; drop: `@path ` is in the composer, nothing is sent and no pane opens. Same with a folder, and in dark and light.
- [ ] **Plain drop:** without Ctrl, or with Ctrl let go before the drop, the file opens in a split as before.
- [ ] **Other panes:** Ctrl drop types into a Claude Code or Codex terminal and a shell (bare path); on a file or diff pane Ctrl changes nothing.

### To verify - 2026-12-28 Quieter tabs (ADR 0141)

- [ ] **Real agents:** with Claude Code and omp, the arc turns while one works, the dot shows when it asks, the check when it finished and the ring when it is idle; with only one kind of agent open no logo shows.
- [ ] **Mouse:** middle click closes a tab and asks when an agent runs; drag to reorder, tear off and drop back still work, and the drop line sits between two tabs.
- [ ] **Groups:** the group's line runs unbroken under its tabs.
- [ ] **Sidebar agent rows:** they look like the tabs in dark and light; the arc turns while an agent works, × shows on the selected row and on hover, and drag to reorder still works.
- [ ] **CPU:** with agents working for a while, the UI's CPU use is acceptable (the title bar redraws twice a second).

### To verify - 2026-12-26 Agent Review (ADR 0135)

- [ ] **Real history:** palette "Global: Agent Review", Scan for 14 days: the numbers look right, and the sessions named under a finding are the ones you remember.
- [ ] **Real agent:** Assess a finding with Claude Code and with omp: the prompt on screen has nothing that must stay here, and the answer is useful.
- [ ] **Apply:** "Apply with agent" opens the session beside the pane with the proposal typed in, and the agent changes only the named file.
- [ ] **A long prompt:** open the whole prompt of a finding with a large `AGENTS.md` (up to 64 KB); scrolling stays smooth.
- [ ] **Before and after:** a week after "Mark as applied", the comparison has 5 sessions on each side and its words fit what you saw.
- [ ] **Telex:** type a verify command in the Projects page with Unikey on.

### To verify - 2026-12-27 Pull requests engine (ADR 0139, SPEC §20R)

Restart the daemon and the UI together after installing (protocol 75).
The checks of the views are in "Pull requests UI" above.

- [ ] **GitLab against the real server:** not run yet. Check the version Mkrew reads, the reviewer states, a comment on several lines, and the pipeline of an MR from a fork.
- [ ] **Certificate over the VPN:** connect the real GitLab, whose certificate comes from the company CA. It connects, with no certificate error.
- [ ] **`remote.<name>.followRemoteHEAD` (git 2.48 or newer):** with it set on a remote, load the files of a PR. `refs/remotes/<name>/HEAD` is neither created nor changed.
- [ ] **A full review on a test MR** of the real GitLab over the VPN, on an MR you choose: read, comment on lines, submit with a verdict.
- [ ] **A full review on a GitHub PR:** the same steps.
- [ ] **GitHub reply with a pending review on the web:** start a review on the web and leave it pending, then reply from Mkrew. The reply is published at once and does not join that review.
- [ ] **Click a PR notice:** with your own mouse, click the Windows notification of a PR: it opens that PR and its thread. A combined notice opens the page of all pull requests.
- [ ] **Leftover test daemons:** look for `mkrew-daemon.exe` processes of `target/debug` in Task Manager and end them. They lock the file and block a later link.

### To verify - 2026-12-31 E2E setup (ADR 0136, SPEC §20P items 6 and 7)

- [ ] **Web project without `e2e/`, with a real agent:** `+` row > E2E > "Set up with agent" > "New agent session": the draft shows and is not sent. Send it: the agent loads the e2e-kit skill and asks its form.
- [ ] **When the agent has written `e2e/`:** the pane leaves "No E2E tests" without a click.

### To verify - 2026-12-27 E2E pane (ADR 0136, SPEC §20P)

- [ ] **Real web project (Windows):** Run smoke, watch the results appear, open a screenshot, zoom, ← / →, Esc. Then Run this case and Rerun failed: the new run is selected when it ends.
- [ ] **Run from a terminal:** with the pane open, `node lib/cli.ts run smoke` in `e2e/`: the run appears without a click.
- [ ] **Stop during a run:** the kit writes its report or the pane clears within 10 s; no service or browser of the run is left (Task Manager), and the next run starts.
- [ ] **Fix with agent on a real failure,** with Claude Code and with omp: the draft shows, nothing is sent. With text already in omp's field, the draft comes after a blank line.
- [ ] **omp with a modal open** (an approval or a picker) during a hand-off: the draft goes to Mkrew's composer and the modal gets no keys.
- [ ] **New agent session, then the filter:** click the filter or press `/` while the agent starts: typing stays in the filter. Switch workspace after a hand-off and back: the keyboard is where you expect it.
- [ ] **Task worktree:** the target chooser lists it, its run tests that worktree's code and shows only that branch.
- [ ] **Switch the branch with the pane open** (in the project folder and in a task worktree): the run list follows. A `git switch -c` or a commit in a worktree is known to show only with the next change or run.
- [ ] **An agent's fix in a task worktree,** with no Files or Git view open and the agent's session ended or idle: "Code changed since this run" shows.
- [ ] **`reports/latest` after Stop:** it points at the stopped run, `summary.md` is there, and `reports/.run.lock` is gone.
- [ ] **Remote machine:** results and screenshots load.
- [ ] **Phone access:** no E2E data is reachable.
- [ ] **Several repositories (`BE_DIR`, `FE_DIR`):** "Show environment" in the project folder and in a task worktree names the folders and branches you expect; Mkrew does not point these variables at a task's worktrees.
- [ ] **"Keep data" and "All viewports" with the real kit:** the terminal shows no reset, and the case has every viewport.
- [ ] **Trace command:** "Copy trace command" on a real failure, pasted into PowerShell and cmd, opens the trace viewer.
- [ ] **Copy buttons:** the error's Copy, "Copy trace command" and "Copy command" (not installed) put the expected text on the clipboard.
- [ ] **IME in a long scrolled draft:** type Vietnamese or another IME at the end of a composer draft longer than its field: the candidate window is at the field.
- [ ] **Looks:** "not installed", "no runs on this branch", a report with run errors, an unreadable report and "Code changed since this run", in dark and light.
- [ ] **Ctrl+C in ordinary terminals of an installed build** (all sessions, not only E2E): `ping -t localhost` in cmd stops; a node program in pwsh gets the signal.
- [ ] **macOS or Linux:** `cargo test -p mkrew-daemon e2e` runs the symlink tests, which do not run on Windows.

### To verify - 2026-12-26 Quit Mkrew and Restart Mkrew (ADR 0134)

- [ ] **Tray menu (Windows):** right-click the tray icon: Quit UI, Restart Mkrew and Quit Mkrew are there; each does what it says with the window shown and with it hidden.
- [ ] **Real agents:** Restart Mkrew with a real agent in a tab: the pane comes back in the same conversation.
- [ ] **Live meeting:** Quit Mkrew asks "End the meeting?"; Cancel keeps both going, End meeting saves it and then quits.
- [ ] **macOS:** the app menu's three items; after Restart Mkrew the new window opens by itself.

### To verify - 2026-12-27 Title badge and tab groups (ADR 0140)

Not compiled and not tested, at the user's request (drive C: almost full): the first build and `sh scripts/verify.sh` come with CI or the release.
Restart the daemon and the UI together after installing (protocol 76).
Do the checks in the dark and in the light theme.

- [ ] **Keyword colors:** on tabs, `CANCEL` is purple, `REVIEW` green, `TAB` blue, `ERROR` pink, `DOCS` teal and `AZURE` orange, readable in dark and light.
- [ ] **Badge:** a session titled `USAGE: ...` shows the badge in its tab and in the sidebar; its color follows working, needs input, finished and idle; a narrow tab cuts the title before the badge.
- [ ] **Group:** right-click a tab, Add to new group, type a name; then recolor, collapse, expand, Ungroup and Close group from the label's menu.
- [ ] **Drag:** a tab into a group, out of it, onto both halves of a label; a label past another group. The line shows where it lands.
- [ ] **Collapsed:** the active tab stays; the label shows the count and a bell when a hidden agent asks.
- [ ] **Restart Mkrew:** names, colors and collapsed groups are back.
- [ ] **Two windows:** a grouped tab torn off and moved back is in its group again.

### To verify - 2026-12-30 Security categories (ADR 0150)

Restart the daemon and the UI together after installing (protocol 82).

- [ ] **Limited scan with the real scanners:** choose Injection and scan a FastAPI or Next.js project; only Code runs, the tab says "Only Injection" after the age, and secrets and packages found before stay open.
- [ ] **Same results:** the Injection findings of that scan are the ones a scan of all categories shows under the Injection filter.
- [ ] **Filter, pick, fix:** filter by Injection, Ctrl+A, Fix with agent: the dialog lists only those.

### To verify - 2026-12-29 Fix findings with an agent (ADR 0145)

**Written without a build:** drive C: was full, so nothing was compiled, no test ran and no screenshot was taken.
First run `sh scripts/verify.sh`, then the checks below.
Restart the daemon and the UI together after installing (protocol 79).

- [ ] **Look:** the Security tab in dark and light, also at 240 px: check boxes level with their rows, the bar with "3 picked", Clear and Fix with agent, and the dialog.
- [ ] **Pick:** a click on a check box does not open the finding; Space picks the selected row, the box of a group picks the group, Ctrl+A all; a pick stays when the filter hides it.
- [ ] **Fix one and fix three** with your real agent: one session opens with one prompt; after its turn the rows say "Fixed in task" or "Still there after the fix".
- [ ] **Merge the task,** scan the workspace, and the findings are under "fixed".
- [ ] **Uncommitted file:** the dialog turns the worktree off and names the file.
- [ ] **Secret:** Start is off until you allow it.
- [ ] **An agent that gets its prompt typed** (omp or copilot) receives the whole prompt as one message.

### To verify - 2026-12-27 Security tab (ADR 0138)

Restart the daemon and the UI together after installing (protocol 74).

- [ ] **Your projects:** Ctrl+Shift+8, Download and scan in a FastAPI and in a Next.js project; the titles, problems and fixes read well, and the colors tell Critical, High, Medium and Low apart in your theme.
- [ ] **Work through a few:** open findings with ↓ and Enter, Open file goes to the line, Ignore with a reason, and the ignored one is under "ignored" in the footer.
- [ ] **After a real fix:** the tab says "Code changed"; after Scan the finding is under "fixed".
- [ ] **Two windows:** a Finding tab torn off to its own window still opens files in the workspace's window.
- [ ] **macOS:** Ctrl+Cmd+8 opens the tab.

### To verify - 2026-12-27 Security scan engine (ADR 0137)

`mk security` in a terminal, or the Security tab.
Restart the daemon and the UI together after installing (protocol 73).

- [ ] **Your projects:** `mk security install`, then `mk security scan` in a FastAPI and in a Next.js project; the findings are real, or tell which are not.
- [ ] **Installed app:** the scan works from the installed Mkrew, not only from the source tree (it needs `security-rules` beside `bin`).
- [ ] **After an update** of Mkrew, an ignored finding is still ignored.
- [ ] **macOS and Linux:** install and one scan. Only Windows was tried.

### To verify - 2026-12-30 Forgotten meeting (ADR 0132, SPEC §20O item 4)

The automated tests use short times, a fake audio device and a fake provider.

- [ ] **Forgotten:** start a real meeting, say a sentence, close the window and stay silent: a Windows notification comes after 10 minutes, and after 15 the meeting is ended with its text saved.
- [ ] **Room noise:** the same with a fan or typing near the microphone; Soniox gives no text for it.
- [ ] **Speech after the warning:** the meeting goes on.

### To verify - 2026-12-26 Meeting summary, audio file and copy (ADR 0133)

Defaults chosen while you were away: the summary starts with a button (not by itself), it is in English, the audio is off by default and saved as WAV.
Restart the daemon and the UI together after installing (protocol 70).

- [ ] **Summary with a real agent:** after a real call press Summarize; the owners and dates in Next actions are ones that were really said.
- [ ] **A long meeting:** the summary of a call over one hour arrives within 5 minutes.
- [ ] **Audio:** record a real call with headphones; both sides are heard at a good level, and the times match the transcript.
- [ ] **Recordings folder:** set one on another drive in Settings (General, Meetings); a folder that is not there is made, and a full or removed drive shows the line and the meeting goes on.
- [ ] **Copy:** paste a conversation into Teams, Word and a chat.
- [ ] **Text and audio file (2026-12-28, passes `cargo check`; its tests were not run):** hover an ended meeting in the list, in dark and light and in a narrow pane: "Text file" and "Audio file" stand beside Delete and open File Explorer on the file; a meeting without audio says so; the header has the text file button too; Delete removes both files.

### To verify - 2026-12-23 Meetings engine (ADR 0132, plan docs/superpowers/plans/2026-12-23-meetings-engine.md)

The pane is built (plan docs/superpowers/plans/2026-12-24-meetings-ui.md).
The automated tests use a fake audio device and a fake provider; nothing ran against real devices or Soniox.

- [ ] **Teams and Zoom:** a real call with wired headphones, then with Bluetooth headphones; both sources show text and the client's text is translated.
- [ ] **Communications device:** a call app can use the Windows communications device instead of the default device (set different ones in the Sound settings); "Windows default" then hears the default one, so choose the call's devices by name and check that both sources show text.
- [ ] **Latency:** in a real call, English text comes about 1 s after the words and Vietnamese text within about 2 s.
- [ ] **Headphones unplugged during a call:** the source comes back on the new default device, the times stay right, and the other source does not stop.
- [ ] **Wi-Fi off for 10 s:** no word is missing or repeated.
- [ ] **Wi-Fi off for 2 minutes:** the status shows the outage and the text comes back; a lost stretch shows as a gap.
- [ ] **A one-hour call:** no drop in speed, no missing text, and the computer does not sleep.
- [ ] **Key:** save a real key, test it, and check that it is in Windows Credential Manager (`mkrew` / `soniox`) and in no file under the data folder.

Real use (brief of the pane):

- [ ] **Telex:** type Vietnamese in the notes, the title, the search and the keywords, across fields, with Unikey or the Windows Telex input.
- [ ] **Quit during a meeting:** Quit from the tray and from the palette, then ✕ with `close_to_tray` off: each asks; try Keep transcribing, End meeting and Cancel; after Keep transcribing the next start shows the meeting in the title bar.
- [ ] **Reading back:** in a live meeting scroll up with Page Up and with the wheel, resize the window, wait 5 minutes: the row on top stays, and "Back to live" returns.

Not seen on a screen (each is covered by code or model tests only, or by nothing):

- [ ] **Way out:** Quit from the tray; ✕ with `close_to_tray` on; the order with unsaved files, keywords and notes before the meeting question; "Cannot end the meeting"; the update button during a meeting and a meeting that starts during a download; a log-off.
- [ ] **Way out, dialog icon:** "Ending the meeting…" shows an hourglass (changed after its screenshot).
- [ ] **Pages:** a failed load of the list, a meeting or the devices with "Try again"; "This meeting was deleted."; an interrupted meeting's page; loading states; a meeting over one hour; a long search text; a pane exactly 480 px wide.
- [ ] **Setup:** a rejected key, a failed probe, a failed start, "Open it", a reconnect with the form open, Esc or Cancel during a save.
- [ ] **Live:** a lost device and its "Choose another" menu; the translate switch during speech; "Change key"; stacked problem lines; End answered after the meeting ended elsewhere.
- [ ] **Notes:** "Not saved" and "Notes not saved" with their tooltip; the close question and "Copy and close"; typing while the daemon is away; two panes on one meeting; a text selection and Tab into the notes.
- [ ] **Keywords:** "The meeting uses the new keywords now."; a save the daemon refuses or never answers; the load failure; quitting with a dirty dialog or during a save; a connection drop with the dialog open; Alt+Delete held; Tab into a long description.
- [ ] **Keyboard:** the focus ring on the title, the trash button and the device field after its menu closed.
- [ ] **Windows:** a detached or second window with a meeting pane (the keys typed into notes while it reconnects are lost there); a minimized window.

### To verify - 2026-12-23 omp /fork pane and /fork tab (branch feat/fork-pane, ADR 0131)

First: install the new build, restart the daemon, run `mk integration install omp`, reopen the omp panes.

- [ ] **Pane:** in an omp pane with a finished turn, `/fork pane` opens a copy on the right with the whole conversation and the keyboard; the source goes on.
- [ ] **Tab:** `/fork tab` and `/fork window` open the copy in a tab right after this one.
- [ ] **Both ways to type it:** from Mkrew's composer and in omp's own terminal UI (`Ctrl+Alt+T`).
- [ ] **While omp answers:** the source is not interrupted; the copy may lack the unfinished reply.
- [ ] **Nothing saved yet:** in a new omp without a turn, `/fork pane` only shows "Nothing to fork yet".
- [ ] **Bare `/fork`** still forks in place.
- [ ] **Detached window:** `/fork pane` there splits that window's tab and keeps the keyboard in it.

### To verify - 2026-12-23 input lock and UI log (branch fix/ui-input-lock)

Written without a build or tests, at the user's request.

- [ ] **First build:** `sh scripts/verify.sh` is green.
- [ ] **Dialog in another window:** with two workspace windows, open Settings in A and minimize A. In B a click on the title bar or a tab, Ctrl+Shift+P and a right-click on a pane each bring A back with Settings; typing in B's terminal still works.
- [ ] **Same with a detached window,** and with the palette open in A.
- [ ] **One window:** the title bar stays inert under a dialog, Tab and Esc stay in it.
- [ ] **UI log:** `%APPDATA%\mkrew\logs\ui.log` has "first frame" after a start; after a crash it ends with `panic:` and a backtrace.

### To verify - 2026-12-23 Schedules (ADR 0127, plan docs/superpowers/plans/2026-12-20-schedules.md)

Nothing on this branch was compiled, tested or screenshotted (C: was full); the code was only reviewed by reading.

- [ ] **Build and tests:** run `sh scripts/verify.sh` (or the release CI); fix any compile error, failing test or clippy warning before trusting the items below.
- [ ] **Screenshots:** take `docs/screenshots/schedules-panel-{dark,light}.png` and `schedules-dialog-{dark,light}.png` with `scripts/smoke.ps1`, then run the ui-reviewer checklist of skill `mkrew-ui-design` on them.
- [ ] **End to end:** `mk schedule add <ws> --name "Morning triage" --every weekdays --time 09:00 --prompt "triage"`, and a once schedule one minute ahead with `--command "echo hi"`; Ctrl+Shift+6 shows both; the once one fires into the "Scheduled" tab and its row shows `started`.
- [ ] **Dialog:** open it with **+**, the empty-state button and **Edit**; Create stays disabled with a bad date or cron and says why; the Repeat dropdown works with arrows, Enter and Esc; collapsing Advanced keeps a custom grace.
- [ ] **Windows sleep:** a schedule 5 minutes ahead; sleep the laptop through it; wake within grace: it runs once; wake after grace: the row shows `missed`.
- [ ] **macOS sleep:** the same two checks.
- [ ] **Notifications (Windows and macOS):** the "⏰ <name>" started notification appears and a click opens the pane; a failed run (agent profile deleted) shows a failure notification; `[notify] schedules = false` silences both. On Windows, clicking a failure toast that has no session must not open PowerShell or anything else.
- [ ] **Busy skip:** a schedule every 5 minutes whose agent stops on a permission question: later runs show `skipped_busy` and no second agent starts.

### To verify - 2026-12-23 motion (ADR 0130, plan docs/superpowers/plans/2026-12-23-motion.md)

Check in dark and light, with Windows "Animation effects" on and off (off: everything shows at once).

- [ ] **Views:** switch Board, Docs, workspaces, right panel tabs and Settings pages; open menus, dialogs and the palette. Each fades in once; the terminal is readable at once; the keyboard works from the first moment.
- [ ] **Controls:** a switch's knob slides, segments and check boxes fade, and nothing plays when their page opens.
- [ ] **Rows:** a new session, tab, card, comment, schedule and changed file fades in; starting the app, reconnecting, scrolling and filtering play nothing.
- [ ] **Late click:** open a folder in Files, rest the pointer on a file in it for half a second, click once: it opens. The same for a session of a workspace just opened.
- [ ] **Toasts and scrim:** a dismissed toast fades in its place; closing a dialog fades the shade without a flash.
- [ ] **CPU:** with nothing happening, Task Manager shows the UI as idle as before.

### To verify - 2026-12-23 optimistic edits (ADR 0129, plan docs/superpowers/plans/2026-12-23-optimistic-edits.md)

- [ ] **At once:** drag a card, a tab, a session and a workspace; pin, rename and color; resolve a comment; switch a schedule. Nothing waits and nothing jumps back.
- [ ] **Git:** press `s` on several files quickly: each moves to Staged at once and all are staged in the end (`git status`). Commit right after works, or says it is still staging.
- [ ] **Git failure:** create an empty `.git/index.lock`, stage two files: both go back and the reason shows. Delete the lock file.
- [ ] **Prompt:** send in the composer, in Chat, in the peek and on a card: the field empties at once and takes the next text; the status line shows "Sending…".

### To verify - 2026-12-23 calmer look (ADR 0128, plan docs/superpowers/plans/2026-12-23-ui-look-and-feel.md)

Written without a build or tests, at the user's request (drive C: was full).

- [ ] **First build:** `sh scripts/verify.sh` is green (compile, clippy, the theme contrast tests, the three edited snapshots).
- [ ] **Dark grounds:** in Mkrew Dark and Tern Dark the sidebar and title bar are dark grey, not black, and the page, panel and raised fill still read as steps.
- [ ] **Sidebar:** workspace cards have no border and still stand apart in Mkrew Light and Nord; at 200 px width a pinned workspace with a working and a waiting agent has less room than its marks need (as before this change): say if the pill should shrink to a number there.
- [ ] **Title bar:** Board, Docs, Chat, Reading width and Share have an accent fill while on.
- [ ] **Font size 18:** check boxes, board column headers and the "Pane zoomed" badge grow with the text and nothing clips.
- [ ] **Check boxes:** New task (also with the worktree locked), Run setup, Broadcast, Open workspaces in windows and the database dialog; a disabled row still looks disabled.
- [ ] **Errors:** a failed Push with a long message wraps in the narrow Git panel; the same for a failed commit hook and a failed comment.
- [ ] **Files and Docs:** Preview / Split / Source is one segmented control and fits a narrow pane; "Changed on disk" is an amber band.
- [ ] **Database:** the header and the row numbers are a step off the data in dark and light; a pending cell shows a pencil.
- [ ] **Pickers and palette:** the prompt and `/` pickers have a head and a foot like a dialog, typing and the arrow keys work as before; the palette's foot line runs edge to edge.
- [ ] **Dialogs:** Ports, Phone access, Turns, History when empty, and Settings → Machines.
- [ ] **Consistency:** clickable rows and check rows have the same corner radius; Board, Docs, the panel button and the ignored-files eye look the same while on; the Git "Viewed" box is the same check box as in dialogs; a refused setting, machine name and prompt name show in the same red.
- [ ] **Composer states:** sending, "Improving the prompt…", an error and a queued text show an icon on the line of the text, in the terminal composer and the Chat card.

### To verify - 2026-12-25 Windows update with leftover processes (ADR 0071 addendum)

- [ ] **In-app update on Windows with many agent panes open:** Mkrew closes, reopens as the new version, and the agents resume. If a message says it could not be updated, send the log file it names.

### To verify - 2026-12-04 update leaves no old daemon (ADR 0125)

- [ ] **In-app update on a Mac with a running agent:** the new window connects without "client speaks protocol ..."; the agent resumes in its conversation. Try it twice, once with Files edits left unsaved (the old window asks before it quits).
- [ ] **Old daemon left running:** with an older Mkrew's daemon running (`mk daemon status` shows its protocol), open the newer app: it connects within ~10 s and `mk daemon status` shows the new protocol. The other way round (newer daemon, older app) the old window shows the message and leaves the daemon running.
- [ ] **Why it happened:** if it shows up again, send the lines with `hello refused` and `daemon starting` from `<data>/logs/daemon*.log` around the update time.

### To verify - 2026-12-03 Database pane (ADR 0123, plan docs/superpowers/plans/2026-12-02-db-pane.md)

Screenshots: docs/screenshots/db-pane-*-dark.png and -light.png (browse, filters, failed, error, edit, cell-editor, cell-menu, conflict, execute, dialog, picker).

- [ ] **A real PostgreSQL:** connect with SSL `require` to a hosted database and with `disable` to a local one; Browse a table of more than 100,000 rows (footer says `of many` if the count is slow); edit two cells and Write; an agent updates the same row before Write and the conflict shows with Keep mine and Reload row.
- [ ] **`postgres_conforms`:** run `MKREW_TEST_PG_URL=postgres://... cargo test -p mkrew-daemon postgres_conforms` against a real server, once with `sslmode=require` and once with `sslmode=prefer`. The whole PostgreSQL path (catalog queries, TLS, timeouts, cancel) never ran against a server while it was built.
- [ ] **`.env` connection:** a workspace whose `.env` has `DATABASE_URL`; the connection with "Full URL from env var" connects; the URL never appears in a toast or the log (`<data>/logs/daemon*.log`).
- [ ] **Keyring (Windows):** save a password, restart Mkrew and the daemon, the pane connects without asking; list the credentials (Credential Manager shows `mkrew` / `db/<id>`); delete the connection and check the entry is gone.
- [ ] **RAM:** daemon working set before opening a database pane, with three panes open (one PostgreSQL, two SQLite), and after closing them (Task Manager, details tab); write the three numbers here.
- [ ] **Daemon size:** `cargo build -p mkrew-daemon --release` on master and on the branch, compare `target/release/mkrew-daemon.exe`; write the difference into ADR 0123 Consequences ("not measured (disk)" there now).
- [ ] **Side by side with Tern:** header, Browse grid, filter row, Execute log in dark and light; spacing and colors are Mkrew's.
- [ ] **Read-only reasons:** hover a cell of a view, a blob, a multi-line text, a cell of a read-only connection and a key column (`Key columns are read only`): each tooltip names its reason and the cell does not open.
- [ ] **Discard asked:** open a cell editor, then close the tab, and again archive the workspace: both ask `Discard {n} unsaved changes?`; Cancel keeps the edit.
- [ ] **Quit keeps SQL:** type in an Execute tab and quit within 1 s; the text is back after the restart. Staged cell edits are lost on quit (known).
- [ ] **Dark tints:** a pending cell and a conflict cell in a dark theme: the tints are readable next to normal cells (retune the Task 11 tokens if not).
- [ ] **Wide table:** a table wider than the pane scrolls sideways with Shift+wheel and the bar under the grid; at 800 px wide the footer keeps one row (the smoke sandbox cannot go below its minimum width).
- [ ] **Connecting state:** open a pane right after `Database: Open`: the orbit and `Connecting to shop…` show for a moment (too short to capture on SQLite).
- [ ] **Detached window:** `New connection…` and Save from a detached window: the dialog opens in the Space window and the new pane opens in the detached window or the Space window as expected (the primary window may stay in front).
- [ ] **Dark Files editor:** the code keyword colour (`syntax_keyword` 0xB69CF8) reads well in the Files editor in dark, not only in Execute.
- [ ] Rename the open `.db` file while the pane is up (Linux or macOS; Windows locks it): `Refresh schema` shows `Cannot connect` with `File not found`.
- [ ] **macOS:** keyring (Keychain prompt), Cmd+S, Cmd+Enter, Cmd+Alt+Enter.

### To verify - 2026-12-03 Vietnamese input on macOS (ADR 0124)

- [ ] **EVKey (Telex, Unicode) on a Mac:** in a terminal pane (shell and an agent), the composer and a find bar, `tieengs Vieetj` types `tiếng Việt`, `aa` types `â`, `dduowngf` types `đường`; Backspace after a word still erases one character.
- [ ] **macOS's own Vietnamese Telex:** the same words type the same text; the composing word is retyped in place, and Space or Enter ends it.
- [ ] **Nothing else changed:** with the ABC / US layout, plain letters, Shift, Caps Lock (capitals), held keys repeating, Option+E then E (é), Option as Meta, Cmd shortcuts and Ctrl+C in a terminal behave as before.
- [ ] `cargo test --manifest-path vendor/gpui-pre-macos/Cargo.toml --features test-support events::tests` passes (copy the crate's `Cargo.lock` from the registry first, or let cargo make one).

### To verify - 2026-12-01 media preview in Files (ADR 0122)

Screenshots: docs/screenshots/m7-media-floating-dark.png, m7-media-floating-light.png, m7-media-pane-*.png, m7-media-hover-*.png

- [ ] Hover a PNG, a JPEG, a GIF and an SVG in the Files tree: the card shows each image, sharp and at most 240 px (dark and light).
- [ ] Click an image: the floating preview opens; Ctrl+=, Ctrl+wheel, dragging to pan, 0, ← / → and Esc behave; an animated GIF moves.
- [ ] Drag the preview's top strip onto the right half of a pane: the image opens there and the preview is gone; release it over the title bar instead: the preview comes back.
- [ ] Shift+Enter in the preview opens the image as a kept tab and closes the preview (Ctrl+Enter still runs a task).
- [ ] Ctrl+C in the preview, then paste into Paint or a chat app: the image arrives.
- [ ] Copy an SVG and an .ico, paste into Paint: the image arrives.
- [ ] Ctrl+Shift+X with the preview open over a terminal tab closes only the preview (SendKeys did not deliver Ctrl+Shift+X in the smoke sandbox, even without a preview).
- [ ] Hover an image in the Files tree: the card hangs to the left of the right panel with its top level with the row, and the row's own name and the rows below stay visible (dark and light); the wheel, a click or a drag hides it.
- [ ] Hover an image on a short tree, turn the wheel within 0.4 s and keep the pointer still: no card; move the pointer off the row and back and the card shows the image, not "Loading...".
- [ ] A GIF with very many frames says "Too many frames to preview" with Open in Zed.
- [ ] In a machine window, preview an image of the other computer.
- [ ] Ask an agent to overwrite a shown image: the new one appears without "Loading…".

### To verify - 2026-12-01 wide Markdown tables (ADR 0021 addendum)

- [ ] In a Chat pane (Claude Code or Codex, Chat on), ask the agent for a Markdown table with 6+ columns: the columns follow their text, a narrow pane scrolls the table sideways with Shift + wheel, and the wheel over the table still scrolls the conversation (dark and light).
- [ ] On a touchpad, a horizontal swipe over a wide table in the Files preview scrolls it sideways; a vertical swipe scrolls the page.

### To verify - 2026-11-27 omp view switch (ADR 0121)

- [ ] On an omp pane opened from `+` (TSP view), press `Ctrl+Alt+T`: a toast "Restarting omp in its terminal view…", then the same pane shows omp's own terminal UI with the same conversation; the `MessageSquare` toggle turns gray.
- [ ] Press `Ctrl+Alt+T` again (or click the toggle): omp restarts in the TSP view, same conversation, toggle in the accent color.
- [ ] Switch to the terminal view, restart the daemon: the pane comes back in omp's terminal UI.
- [ ] While omp is working, the switch shows the toast "Cannot restart omp: ... the agent is working; wait until it is idle" and nothing stops.
- [ ] Claude Code and Codex panes keep their Terminal | Chat toggle as before.
- [ ] Check the toggle tooltip visually (dark/light).

### To verify - 2026-11-26 omp picker and Markdown accent (ADR 0119, spec docs/superpowers/specs/2026-11-26-tsp-picker-design.md)

Screenshots: `docs/screenshots/tsp-picker-<model|model-filter|agents>-dark.png`, taken in the smoke sandbox with a real omp 19.2.1.
Decided here: omp 19 sends no theme palette over TSP, so headings and bullets are Mkrew's `accent`, not omp's amber as in Tern (Tern keeps its own copy of omp's themes); the sheet has no animation (ADR 0086).

- [ ] **Model switcher:** click the model pill: the sheet rises from the composer with the provider rail, Recent / All groups, the current model checked and selected, chips, Int / t/s / Ctx / $/M columns lined up with their heads, and the Thinking slider; typing filters (omp's), a click selects a row, a click on the selected row (or a double click) switches the model, a step of the slider sets the thinking level, Esc clears the search and then closes.
- [ ] **/agents:** the list with the Source scopes, the selected agent's preview at the right (description, facts, system prompt), the action bar (Configure, Toggle, Model, New agent, Reload, Close) with keycaps; a narrow pane hides the Source column first.
- [ ] **Other sheets:** `/resume` (cards), the session tree, `/copy` (timeline), history search, the agent hub (hud agents pill) and logout each open as a sheet and can be used with the mouse; a delete asks in the red confirm bar.
- [ ] **Light theme:** the same sheets in light read well (rail, selection, chips, slider).
- [ ] **Markdown color:** headings and list bullets are the accent in an omp pane, the Chat view of Claude and Codex, and the Docs preview.
- [ ] **Image in the transcript:** ask omp to read a wide screenshot (e.g. 1600 px): the image shows whole, scaled to the transcript's column (alone and among several panes); a small image keeps its own size.
- [ ] **Files row on the omp composer:** drag a file and a folder from the Files tree onto the composer card (full and compact): the card rings in accent, the pane does not light half; the drop types `@path ` / `@dir/ ` and omp keeps it (send it); a drop on the transcript still splits. Screenshots `docs/screenshots/omp-composer-drop-<hover|after>-<dark|light>.png`. With omp's vim mode or one of its modals on, the text goes to the PTY instead.
- [ ] **Typing after a drop on the omp composer (fix 2026-11-30):** type a few words, drop a Files row on the card, then a file from Explorer on the pane, typing right after each: every key lands in the field at once (smoke-checked in the sandbox); send it and omp gets the whole text, both paths included.

### To verify - 2026-11-26 Tern polish (ADR 0117, spec docs/superpowers/specs/2026-11-25-tern-polish-design.md)

Screenshots: `docs/screenshots/tern-polish-<view>-<mkrew-dark|mkrew-light|tern-dark|tern-light>.png` (split, files, menu, dialog, settings, git; the dialog shots have the Title field focused, ring outside the field), `tern-polish-split-font18-mkrew-dark.png` and `tern-polish-confirm-mkrew-dark.png` (a long file name wraps in the title), taken in the smoke sandbox with a fake agent. Everything the sandbox cannot show is below; check each item in dark and light.

**Seen in the smoke screenshots (look again on your own screen):**

- [ ] **Grounds, floating panels, Tern themes:** page frame, panel, card and raised fill read in that order and look neutral grey; the sidebar sits on the title bar's color; palette, Settings and dialogs are lighter than the page in dark with a faint top line, a black scrim in dark and a milky veil in light; Settings → Appearance lists 24 cards with Tern Dark and Tern Light next to the Mkrew pair, and "New theme from current" on a Tern card saves a theme that loads without a "Low contrast" badge.
- [ ] **Controls and dialogs:** hover and press steps (sidebar row, tab, model pill, maximize chip, quiet button, icon button); Tab to a button in New task: accent border plus halo; primary, secondary and danger buttons; the 36x22 switch; the segmented control's lifted chip; focused fields show the halo; an empty state shows a circle glyph and one sentence. Every dialog (confirm, New task, Undo, Discard, Ports, Phone access, Ask AI, Broadcast, Add workspace, Run setup, History, Turns) shares the icon-tile head, close X, body and foot band; the primary shows its key; errors are red-ringed notes; the picked row is a tint plus bar.
- [ ] **Menus, tooltips, toasts, peek:** a tab right-click menu and the Run menu are glass popovers (keyboard row an accent tint with a short bar, hover row a faint layer); a tooltip with keys shows a key cap; the palette row has a 2 px inset bar; "Global: Copy last error" shows a toast and an error toast has a red ring; the peek popover (a session that needs input, not reachable in the sandbox) has a body and a foot band. Note: the Run button's tooltip stays visible over its own open menu while the pointer is still on the button (seen in the smoke).
- [ ] **Settings (`Ctrl+,`):** 960x720 with icon navigation, page head with a one-sentence lead, the shown page a tint plus bar, Down on a row scrolls to it, Tab goes nav, find, rows; narrower than 960 it shrinks; the Keyboard page is one card; the empty search shows "Clear search (Esc)".
- [ ] **Window chrome:** no vertical line between the sidebar and the pane area; the selected session row has the accent tint and the 2x14 bar, no ring (a ring shows only while the sidebar has the keyboard); the filter field (`/` or Alt+0) is 28 px with a faint ring and an accent ring while typing; All / Working / Needs you share the row by content and cut their labels with an ellipsis at `font_size = 18`; a focused pane among several has a 1 px stripe, one that needs input or has a colour a 2 px stripe; the shown panel tab is an accent tint with an accent icon. The title bar still fits the 32 px controls at `font_size = 18`.
- [ ] **Files tree and file pane:** names `text_muted` and `text` on hover; the opened row a tint plus bar with an accent icon; 1 px guides under an expanded folder; type icons; git dot and tinted name with the letter in the tooltip; breadcrumb `src › main.rs`; typing shows a dot on the Save icon; Review, Save, Find, Open in Zed and close are icon buttons with keys; dragging the pane narrow cuts the folders first and keeps the name (at `font_size = 18` a lone `›` can show before the name).
- [ ] **Docs flavor and editor:** a Markdown file with h1-h4, bold, bullets, numbers, a quote, a table and `---` in the preview: column about 720 px, no rules under h1/h2, muted body in dark with bold at full `text`, grey bullets and mono numbers on the first line's centre, 16 px between blocks, 32 below the last; editor: dim line numbers, the caret row's number bright with a faint band, an accent caret, 19.5 px rows, a click lands on the right column and PageUp/PageDown move by whole pages.
- [ ] **Git diff (Unified and Split):** 20 px lines, a gutter band one step stronger than its row, dim numbers with full-hue signs, hunk header 24 px with `@@` in the accent, the current hunk (`n`) with the 3 px bar and the stronger fill, Stage / Discard hunk chips keep their tint and step on hover.
- [ ] **Git list and commit box:** 16 px status chips (M / A / D tinted, R / C accent, `?` an outline), a selected row with tint and bar, group headers with a count chip, the Working / Vs. base / History control (at 240 px the segments cut with an ellipsis), the borderless commit box (focus on its top line, first line semibold, the `n / 72` counter, amber past 72).

**Not reachable in the sandbox (needs a real omp, a Chat agent, a tracker or special state):**

- [ ] **omp pane transcript:** 16 px between turns, no extra space after folded or hidden rows, 8 px between thinking, text and tool rows of one turn, thinking rows 24 px tall (BODY italic, `text` on hover), the working row's label starts at the text's left edge; a fenced code card inside a thinking body is italic; the prompt is a right-aligned rounded bubble (square bottom-right corner, at most 540 px) whose copy / rewind / time row shows only on hover and still works.
- [ ] **omp tool rows and code blocks:** a tool call is a plain 24 px row (chevron on hover, hover fill); opened, its output sits on a darker well with a faint ring; if a tool head's meta run still reads `text_muted`, map `dim` to `text_subtle` in `tsp::color`; code cards have a 32 px head and a text-only Copy.
- [ ] **omp dock:** card on `composer_fill` with the context meter labels and track on the card's top edge (a warning tone, clear of the status row, the hud pill and the scroll-to-end button), as wide as the transcript among several panes; bar is one 24 px line (model pill soft fill without ring, quiet facts, Send key chip dimmed while blank, placeholder quietest); Stop is a text button while omp works (red tint, hover step, tooltip with Esc); hud pill ring and segment hover; working row 26 px with a MEDIUM label; the attachment chip keeps its accent tint on hover; two queued messages show as two 26 px pills above the card with the count and edit chip at their right (the `omp.queue.item` tree is [INFERENCE] from Tern's CSS: if text is clipped, check the child kinds first).
- [ ] **Composer fit at narrow widths (omp dock and Chat):** chips drop from the right (facts, cost, model name), Send / Stop is never clipped; at 900 px with the branch chip the clock drops before the stats and the stats text is not clipped (`COMPOSER_CHIP_STATS_WIDTH` is 184).
- [ ] **Scroll-to-bottom button (Chat and omp):** a bare chevron (no circle, border or shadow) with a soft `layer[0]` fill on hover.
- [ ] **Chat view (Claude / Codex) Markdown and composer:** an answer with a heading, a nested list, a table, a code block, inline code and a link shows `text` headings, grey bullets (ring bullet when nested), a lined table with a muted head, a sunken code card with a 32 px head and a text-only Copy, inline code on a faint fill, links in `text` under a quiet accent line, line height 1.6; the composer card is on `composer_fill` (dark one step lighter than the pane, light white) with the meter on its top edge, `space::L` above the pane bottom, and Send inverts on hover.
- [ ] **Cards, usage rows and lists:** board, session panel and Jira cards have the `card` fill with a visible 1 px `divider` ring (`card` equals `surface` in the built-in themes, so the ring is the only edge; say if it is not visible) and an accent ring when selected; usage rows with `text_subtle` labels and mono `text_dim` values; Plan check boxes 14 px with a `layer[3]` ring and an accent fill with a check when done; Jira list rows (32 px, tint plus bar), section heads (MEDIUM `text_dim`, count chip), Kanban cards, the History and Turns dialog rows (tint plus bar, `text_subtle` details) and Docs list rows (an "N open" chip on `well` with a `divider` ring). The sandbox has no tracker.
- [ ] **Terminal find bar and pane badges:** `Ctrl+Shift+F`: glass panel with a ring and the top highlight, a `well` query field (accent border while typing), the match count right-aligned in the terminal font and `danger_text` when nothing matches or the pattern is invalid, a 24 px close button; the pane badges (Pane zoomed, queued, copy mode, conflicts) are pills with a `layer[1]` ring.
- [ ] **Chat view with a fake agent:** not shot, a fake agent has no Chat view; check the Chat items above with Claude or Codex.

### To verify - 2026-11-25 idle UI cost and omp 19 kinds (ADR 0118, spec docs/superpowers/specs/2026-11-25-idle-perf-design.md)

Assumed without asking (the user was away): `button` and `menu` draw with the generic look (their label, clickable) until a design pass; omp 19's ask card roles (`omp.ask.card*`, `omp.ask.fold*`) draw generically too; the PTY output of omp panes is still parsed (idle omp writes nothing to it).

- [ ] **Idle CPU:** with your usual omp sessions open (per-workspace windows), nobody typing, Task Manager shows `mkrew.exe` well under 15% of one core (0.10.1 used 25-42%); with one omp working it stays low.
- [ ] **Daemon log quiet:** after a day with omp 19, `%APPDATA%\mkrew\logs\daemon.<date>.log` has no `unknown kind` lines and at most one `tsp s:1: frame ...` warning per omp session.
- [ ] **omp 19 ask card:** an omp question shows in the pane (its pills as clickable labels); clicking a pill answers it.
- [ ] **omp 19 jobs panel:** a background job's panel (`/jobs` or the jobs pill) shows its output and its source menu label.
- [ ] **Panes still update:** a working omp pane updates live in the main window, in a second workspace window and in a detached window; its tab mark and the working row move.
- [ ] **Animation still moves:** a running tool's orbit mark, a visible todo HUD and the working row's dots still step every half second; a Chat pane of a working Claude session still counts its elapsed time.

### To verify - 2026-11-25 UI typography and quiet chrome (ADR 0116, spec docs/superpowers/specs/2026-11-25-ui-typography-design.md)

Screenshots: `docs/screenshots/ui-typography-<fake|split>-<dark|light>.png` (a fake agent alone; the fake agent beside an idle omp pane).

- [ ] **Geist everywhere:** with `[ui] font_family` empty the whole UI is Geist (sidebar, tabs, dialogs, Settings); setting it to another font still switches; Settings → Appearance lists Geist.
- [ ] **omp icons:** the box before the omp composer placeholder (a Nerd Font icon in the session title) is gone, also on a machine without a Nerd Font.
- [ ] **Working omp pane:** while omp works only the dock's working row shows the three dots; the model pill has none; a running tool or `spinner` shows the orbit mark stepping every half second; the todo HUD and an active checklist phase show the accent ring with a dot.
- [ ] **Thinking runs:** a long turn with hidden tool calls shows one "Thought for Ns" head instead of a column of "Thought for 1s" rows; a click opens the run and the head closes it; scrolling stays put.
- [ ] **Tabs:** one gray icon per chip; a working tab's icon is purple and a tab that needs you amber, with the state in the tooltip; the active tab name is regular weight and reads centered.
- [ ] **Composer:** the effort bars lead the model pill (tooltip "Effort: …", a click still changes it); facts are quiet gray and whole facts drop when narrow (none cut mid-text); Send inverts on hover; Stop is a filled circle; light theme too.
- [ ] **Chat view (Claude / Codex):** inline code is plain text on a faint fill, table headers muted; subagent chips show a still dot while running.

### To verify - 2026-11-25 Window modes (ADR 0115, spec docs/superpowers/specs/2026-11-25-window-modes-design.md)

Screenshots: `docs/screenshots/window-modes-<view>-<dark|light>.png` (ask, window, picker, confirm, combined, need-you).

- [ ] **Mode 1 is unchanged:** after the update the app opens as before (same window place, sidebar, workspace); `main-window.json` is read once and `windows.json` becomes version 2.
- [ ] **Taskbar and Alt+Tab (Windows):** in a window per workspace each window has its own taskbar button and Alt+Tab entry named `<workspace> - This computer - Mkrew`; the Needs-you badge shows on every button; the flash stops when any Mkrew window gets the focus.
- [ ] **Several screens:** windows dragged to other screens come back there after a restart; unplug a screen and restart: its windows come back on a connected one.
- [ ] **Ctrl+click and Ctrl+Enter** (the smoke harness sends no modifier clicks): with a saved choice they take the other one; with "ask" they open a new window without asking.
- [ ] **Close to tray with several windows:** ✕ of the last Space window hides every window (detached ones too); the tray's Open and a second launch show all of them again.
- [ ] **macOS (needs a Mac):** the app menu (Quit, Check for updates, Settings) works from any window; a Dock click while hidden shows every window; full screen per window; Cmd+` cycles the windows.
- [ ] **Linux:** the title bar is unchanged (OS title bar plus Mkrew's bar under it); the OS title of a mode 2 window is `<workspace> - This computer - Mkrew`.
- [ ] **Look (dark + light):** the screenshots above; the workspace stripe on top of a mode 2 window in a few workspace colors; the "need you" chip and its menu next to the limits chip.

### To verify - 2026-11-25 pane render performance (ADR 0114)

Screenshots: `docs/screenshots/2026-11-25-pane-perf-<view>-<dark|light>.png`.

- [ ] **Typing in a long omp session:** open an omp session with a long history; type quickly in its composer; letters appear at once, no stutter.
- [ ] **Typing next to busy agents:** with two or three agents working in panes of the same tab, type in another pane; no stutter.
- [ ] **Scrolling a long omp transcript:** wheel and Shift+PageUp / Shift+PageDown through it; no blank rows, no rows on top of each other; while omp writes, the page stays at the end; scrolled up, it stays where you read and the round button brings you back.
- [ ] **Theme and font:** switch light and dark, then change the font size in Settings, while scrolled to the middle of a long omp transcript; the rows redraw at their new size without overlaps.
- [ ] **Browser pane beside busy panes:** open a browser pane (Alt+Shift+B) next to a printing agent; the agent's output keeps moving and new sessions still show in the sidebar.
- [ ] **Voice input** (if you use it): start it in an omp composer and in a terminal pane; the text goes there and the ring shows.

### To verify - 2026-11-25 omp composer edited by Mkrew (ADR 0113)

- [ ] **Restart the daemon first** (protocol 63; a window from before it shows a version mismatch).
- [ ] **Paste an image (PNG) into an omp composer:** a small accent `#1` chip shows above the text, not the picture; a click opens the picture in a panel above it; Esc or a click outside closes it; a second image is `#2`.
- [ ] **Two omp panes stacked (one above the other):** the pane without the keyboard shows only the composer card's field (no meter, no status row, no chips, no bar); clicking into it brings them back.
- [ ] **Light theme:** the caret, the selection highlight, the skill color and the `#n` chip read well in the omp composer.
- [ ] **Keys with a real keyboard:** Up on the first line recalls omp's history, Enter sends, Esc interrupts, Ctrl+C without a selection still interrupts, Vietnamese input (Unikey) types into the field.

### To verify - 2026-11-25 omp surface width (ADR 0112)

Screenshots: `docs/screenshots/2026-11-25-omp-tsp-single-pane-<dark|light>.png` (alone: centered column).

- [ ] **Split (dark + light):** split an omp pane beside another pane; its transcript spans the pane with 32 px at both sides and omp's own rows rewrap to it, the composer stays in the 760 px column; close the neighbour (or zoom the pane) and the transcript goes back to the centered column. (smoke clicks did not reach the split button, so this was not shot)

### To verify - 2026-11-24 Browser pane (ADR 0111, spec docs/superpowers/specs/2026-11-24-browser-pane-design.md)

Screenshots: `docs/screenshots/browser-pane-<view>-<dark|light>.png`.

- [ ] **Restart the daemon first** (protocol 62; a window from before it shows a version mismatch).
- [ ] **macOS (needs a Mac, nothing here has run on macOS):** open a browser pane from a link in Chat and from `+`; `Cmd+L` focuses the address; `Cmd+Alt+B` splits an empty browser; moving the tab to a detached window rebuilds the page on the same URL (history is lost, as designed); dark and light.
- [ ] **Windows without the WebView2 Runtime:** exactly one toast "Web pages open in your browser: ..." per run, links open in the system browser, `+` has no Browser item, and a browser pane restored from a layout shows the reason and "Open in system browser".
- [ ] **Look (dark + light, Windows):** the toolbar (back, forward, reload, address, open in system browser, close), the empty state "Type an address or paste a link", and the title card (page title and URL) while the palette, a menu or a drag is open.
- [ ] **With a real keyboard (key injection could not drive a focused page):**
  - With the page focused, `Alt+Shift+B` and the palette key (`Ctrl+Shift+P`) reach Mkrew; text keys and `Ctrl+C` / `Ctrl+V` stay in the page.
  - A lone Alt tap in the page, then a letter: the letter types in the page and the window does not enter the Windows system menu.
  - A click into the page while the address field is being edited: the field ends the edit and the page has the keyboard.
  - A page that autofocuses an input, next to a focused terminal: the keyboard stays where the user put it.
  - Move back from a detached window, and Move all back: the page rebuilds in the main window and takes keys.
  - Drag the `+` globe onto a pane edge, and drag a browser pane by its grip onto another pane's edges.
  - In a tab with several panes the pane grip (40 x 20 px, top centre) overlaps the top of the address field: the field is still easy to click and the grip still drags.
  - A click or key in the first ~400 ms of a page build can be dropped (the build pumps messages inside GPUI's borrow; accepted, ADR 0111); nothing hangs.

### To verify - 2026-11-23 Tern panes (ADR 0108, plan docs/superpowers/plans/2026-11-23-tern-panes.md)

Screenshots: `docs/screenshots/tern-panes-<view>-<dark|light>.png`.

- [ ] **Restart the daemon first** (protocol 60; a window from before it shows a version mismatch).
  Open the app on an existing workspace: the tabs from before the update load unchanged.
- [ ] **Pane look (dark + light, Mkrew Light, Classic and one palette theme):** panes have no border, they sit on a darker frame (a little lighter in light themes) with an 8 px gap between them and from the edge, and the title bar has the same color as the frame.
  The focused pane has a 2 px stripe along its top edge only while the tab has two or more panes; a lone pane has none.
  A pane that needs input has an amber stripe even when it is not focused; a colored pane keeps its color; amber wins over color, color wins over focus.
  Unfocused panes are dimmed a little.
  The sidebar and the right panel have the color of the frame (ADR 0149).
- [ ] **Four panes:** one tab with an agent, a shell, a `.rs` file and a Markdown file in split mode, one pane focused and one (the fake agent) needing input.
  All four use the same frame, stripe and dim; the file panes keep header, gutter, find (Ctrl+F), save (Ctrl+S) and Markdown buttons; Ctrl+S saves the focused file pane only.
- [ ] **No Editor or Diff view:** the title bar has no Editor or Diff chip, no view switch; a click on a file in the tree opens a tab with its icon and name; `Ctrl+Shift+6` does nothing; `Ctrl+W` in a file pane closes that pane (asking about unsaved text); `Ctrl+Shift+W` closes the tab.
- [ ] **Preview tab:** a single click on a file in the tree opens an italic tab; the next single click on another file replaces it; a double click, Alt+Enter, typing in it or dragging it keeps it (the title turns upright); an edited preview tab is not replaced.
- [ ] **One pane per file:** open a file, move to another tab and open the same file again from the tree, the palette (Ctrl+Shift+O), a terminal link with `:line` and a chat path pill: each time its own tab comes up, the pane is focused and the line is shown, and there is never a second pane; the same holds when the file is in a detached window (that window comes to the front).
- [ ] **Drops on four edges (dark + light):** drag a file row of the tree over a terminal pane, a file pane and the diff pane: the half under the pointer lights up for the nearest edge (left, right, top, bottom; near a corner the nearest wins), and a drop splits there 50 / 50.
  Drag a tab onto a pane edge: its panes merge there.
  Drag a pane by its top-edge grip onto another pane's edge: it moves, whatever its kind (terminal, file, diff).
  Drag a pane or a tab onto the empty part of the tab area: it becomes its own tab; drag a file row there: a new tab right after the active one.
  A pane dropped on itself, or a tab on the tab that holds only that pane, does nothing; with a dialog open nothing drops.
  Dropping a tree row on a terminal does not type its path; dropped on an agent's open composer it inserts the path as before; a folder row is accepted only by a composer.
- [ ] **OS files:** drop a file from Explorer on a terminal pane: the path is typed as before.
  Drop it on a file pane or the diff pane: it opens as a new tab if it is inside the workspace or the notes folder.
  Drop one from outside both (Desktop): one error toast "Only files inside the workspace or the notes folder open in Mkrew"; folders are skipped silently.
- [ ] **The `+` row (dark + light):** the tab area ends with a `+`; hover it: it grows to the right in about 150 ms into default agent logo, terminal icon, note icon and `▾`; move the pointer to an item without it collapsing; leave: it collapses after about 150 ms.
  Tooltips: "New <agent> tab" with the shortcut, "New <shell> tab" with the shortcut, "New note" with `Ctrl+Alt+N`, "More…".
  A click on each opens a new tab right after the active tab; `▾` opens the old menu (profiles, Shell, Empty tab).
  Drag each item onto an edge of a pane: it starts there as a split; drag onto the tab area: a new tab.
  With no agent profile the agent item is hidden.
  A detached window has the same row.
- [ ] **`+` row by keyboard:** Tab from the tab chips reaches `+` and it expands with a focus ring; ← / → move between the items, Enter picks, Esc collapses it and keeps the focus; Shift+Tab leaves.
- [ ] **Reduce motion:** with Windows "Animation effects" off (or macOS "Reduce motion"), the row shows and hides at once.
- [ ] **New note:** with `[notes] folder` empty, the note button creates `note-YYYYMMDD-HHMMSS.md` (local time) in the workspace root and opens it in a new tab in source mode with the caret in the editor; two notes in the same second give `-2`; set the folder to `notes/inbox` (relative: made under the root, also nested) and to an absolute path outside the workspace such as `D:\Notes` (the note opens, its tab title is the note's name, saving works); then a path with `..` or `~` shows an error toast and creates nothing; a drive that does not exist shows an error toast and creates nothing.
  `Ctrl+Alt+N` and the palette's "New note" do the same.
  Change the folder setting while an old note from the previous absolute folder is open: its pane shows a read error with Close.
- [ ] **Notes on a remote machine:** in a machine window (`mkrew --machine <name>`) the note is created on that machine, in the folder of that machine's `settings.toml`; an absolute folder that exists only on this computer does not work there.
- [ ] **Diff pane:** select a changed file in the Git panel (`right_panel = "git"`): the Diff tab opens after the active tab with the toolbar; ↑ / ↓ in the list move the diff; drop the Diff tab's pane onto a terminal's edge: it is a pane there; `Ctrl+Shift+7` focuses it; commit everything: the pane shows the empty state and stays; its ✕ closes it; a comment on a diff line goes to the right session.
- [ ] **Close and the unsaved question:** edit a file, then close its tab (×), close the pane, close the tab menu's "Close others", close the window and close the workspace: each asks "Save / Don't save / Cancel" and Cancel closes nothing; quit the app: it asks too.
  Dragging an edited file pane to another edge, to another tab and out into a detached window never asks.
- [ ] **Restart:** with tabs holding a file, a note, a Markdown split and the diff, quit and restart the app (and, separately, `mk daemon stop` then start): every file and diff leaf is in the same tab and place, the files load when first shown, the Markdown mode is kept, and the preview tab comes back italic.
  Unsaved edits are not restored.
- [ ] **A session ends in a mixed tab:** exit the shell in a tab that has a shell and a file: the tab stays with the file focused.
  A tab with only a file does not close when you close a session elsewhere; closing it removes no session.
- [ ] **Detached file tab (dark + light):** drag a file tab out of the window: a window opens with the file pane (same frame and stripe); edit and save there; drag it back.
  A file tab does not stay in the main window any more.
- [ ] **Deleted file:** delete an open file on disk: its pane shows "This file was removed." with Close.
- [ ] **Contrast:** the gap color is visible against the terminal in every theme (the Settings page of a theme with a low-contrast `bg` shows no "pane gap" warning), dark and light.
- [ ] **Files of a worktree (final review, ADR 0108):** in an agent that runs in a task worktree, Ctrl+click a path in its terminal: the file opens (the tree follows that worktree), edit it, quit and restart the app: the pane comes back and reads the worktree's copy; Save writes the worktree's file, not the project's (compare the two files on disk).
  Then choose another worktree (or the project) in the tree: no file pane closes and no question is asked.
  Delete the worktree and restart: the file's pane says it cannot read the file; it does not show the project's copy.
- [ ] **Worktree watch while a file tab is hidden:** open a file of a task worktree, switch to another tab (or the Board and back), have the agent edit that file, then show the tab again: the pane shows the new text (or the changed-on-disk banner when you had unsaved text) without touching the Files tree.
  Close the last file of that worktree and the tree no longer shows it: `mk daemon` logs `watch released` for it (debug level).
- [ ] **Which worktree a file is of:** a file opened from a task worktree shows the task's title in muted text after its path in the pane header, the tab chip's tooltip reads `name · title` and the label stays the file name; a project file shows nothing extra; with unsaved text, close that tab: the question's detail reads `path (title) in workspace`.
  Dark and light; a long title is cut with … before the path is.
- [ ] **Two file panes side by side:** drag a file next to another file pane; in the right one click Save, Find, the mode toggle and ✕: each works there (not only in the left one).
- [ ] **Dragging keeps the preview tab:** single-click a file (italic tab), drag its tab or its pane next to a terminal, then single-click another file in the tree: the dragged file stays and the other opens in its own tab.
- [ ] **Narrow file pane:** make a file pane about 250 px wide: the file name keeps room (cut with …) and the buttons on the right give way.
- [ ] **Watch: "Loading files…" stuck after a UI restart** (seen once in the Task 9 smoke, not reproduced; candidate: the daemon serializes one connection behind slow Git loads): after a UI restart the Files tree stayed on "Loading files…" until the next refresh. If it shows again, note the repository size, whether the Git panel was open and whether `mk daemon status` answered at once.

### To verify - 2026-11-23 omp native surface (ADR 0107, plan docs/superpowers/plans/2026-11-23-omp-tsp-surface.md)

- [x] **Restart the daemon first** (protocol 61; a window from before it shows a version mismatch), and on Windows run `scripts/fetch-conpty.sh` for a debug build (the installer has the files).
  `conpty.dll` and `OpenConsole.exe` sit next to `mkrew-daemon.exe`, and the newest file in `<data>\logs` has one line `conpty = "sideloaded"`. (smoke: 2026-11-24)
- [ ] **omp has the hooks:** `mk integration status omp` says `installed` (while the surface is live the state comes from the hooks only; without them it is `unknown`).

With a real omp (18.13.2 or newer), dark and light themes, a wide and a narrow pane, and Tern open side by side with the same omp session:
- [ ] **Compare with Tern side by side:** the dock shows the same HUD pills, status, context meter, editor and bar (model, effort, rate, cost, Send or Stop), with the same numbers within rounding.
  Colors, fonts and spacing are Mkrew's, not omp's or Tern's palette.
  The smoke compared against Tern screenshots only: the Tern window held the user's own session, so the same session was not opened in both.
- [x] **Startup dock (dark + light):** a new omp pane starts as "Starting agent", then shows omp's conversation area and the dock at the bottom in the Chat page's 760 px centered column; the title bar shows no `Terminal | Chat` toggle while this pane has the focus, and `Ctrl+Alt+T` does nothing. (smoke: dark + light, 2026-11-24; `Ctrl+Alt+T` not tried)
- [x] **Dock as Tern's composer (dark + light):** idle, typing with the ghost text right after the caret, and working (loading dots in the model pill, the working row with its elapsed time and a small Stop); the card, the meter, the model pill, the quiet fact chips (context, branch, rate, clock in Chat's colors) and the round Send look like Chat's composer and like Tern's. (smoke: dark + light, 2026-11-24)
- [x] **Prompt and answer (dark + light):** type a prompt and Enter in the dock editor; the answer arrives as cards, Markdown and code blocks; the list follows the end, the scroll-to-end button shows when you scroll up, and the dock never moves. (smoke: dark + light, 2026-11-24; prompts sent with `mk send`)
- [ ] **Keys, paste and IME:** typing, omp's shortcuts, a multi-line paste, an image paste and a file drop work as in a terminal pane; Vietnamese Telex typing gives the right text; Mkrew's own shortcuts still win.
  The smoke covered typing, Telex and Esc; pastes and a file drop were not tried.
- [ ] **Selection:** drag inside one message to select, Ctrl+C copies it; a node with a `title` shows it as a tooltip.
  The smoke saw the tooltips only; drag selection was not tried.
- [x] **Model chip:** a click opens omp's own model selector in the pane; Esc closes it; the chosen model shows in the chip. (smoke: dark + light, 2026-11-24; no other model was picked)
- [x] **Stop while working:** the bar shows a round Stop while omp works; a click interrupts the turn and the bar goes back to Send. (smoke: 2026-11-24)
- [ ] **Stop hover:** the square of the round Stop (in the bar and in the working row) turns red (`danger_text`) when the pointer is over it; this was not seen on screen yet.
- [x] **Agent pill:** start a turn that runs subagents; the agent pill counts them; a click opens omp's Agent Hub as its card variant (the list and the detail, not the Tern table: that comes with P2); Esc or Close returns to the conversation.
  Enter on an agent opens its transcript (this crashed the UI with a stack overflow before the fix); in a short pane the card body scrolls with the wheel while the title, tabs and key hints stay. (smoke: dark + light, 2026-11-24)
- [x] **Subagent running (hud pill):** while a subagent runs, the status row shows one glass pill split by a divider (agents, jobs), each cell an icon and a count, as in Tern. (smoke: dark + light, 2026-11-24)
- [ ] **Jobs pill:** with a background job running, the jobs pill shows its count; a click opens omp's jobs overlay (the Cancel button comes with P2).
  The smoke saw the count; the click was not tried.
- [x] **Question card (dark + light):** make omp ask several questions at once (ask tool with 3 questions, one multi-select, one with a Recommended option and a preview).
  The card replaces the editor: tab chips on top (the active one solid), the question in semibold, options as rows with a radio circle (check box for multi-select), the Recommended option's circle in accent and a "Recommended" badge on its right, the picked row raised with an accent bar; compare with Tern: same order, same labels.
  Click an option, double-click another (it submits that question), click `Other...` (omp's own text field opens; typing goes to omp), then Note, then Skip on one question; answered tabs get a leading check.
  The Note and `Other...` editor is a card like the question card, and the status row stays Tern's above it. (smoke: dark + light, 2026-11-24; double-click not tried)
- [x] **Question Review and Submit (dark + light):** after the last question the Review tab shows the notice line (a warning color if some are unanswered) and the answers table; Submit sends the answers and the editor comes back; the buttons show their keys as tooltips (no key cap drawn). (smoke: dark + light, 2026-11-24)
- [ ] **Question Hide, Show and timer:** Hide folds the card to one row with Skip and Show; Show brings it back with the same choices; a question with a timeout shows a ring with the seconds left that counts down on the status tick and omp times the question out at zero.
  The smoke covered Hide and Show; no question had a timeout.
- [ ] **Question keys:** arrows, Enter, Space, Tab, `n` and Esc still work from the keyboard while the card shows.
- [x] **Todo HUD (dark + light):** ask omp to make a todo list (3 phases); the status row above the dock shows, at its right, loading dots and the active item (ellipsized), then `1/5` in muted mono; with nothing active it shows the first pending item, and "All done" at the end; it is a pressable chip. (smoke: dark + light, 2026-11-24; one phase)
- [x] **Todo popover:** a click on the HUD opens the list in a panel above the status row; it is at most 60% of the pane height and scrolls; Esc and a click outside close it; nothing changes in omp. (smoke: dark + light, 2026-11-24)
- [x] **Todo phases and items (dark + light):** phase headers have a mark (loading dots while active, a green filled circle when all done or dropped, a muted ring otherwise), Roman numerals (`I.`, `II.`), the title and `done/count`; a click on a header folds and unfolds it (a phase with `collapsed` or all done starts folded); items show active (accent ring and text), pending (muted ring), done (green check, muted text), dropped (struck through) and blocked (needs-input color and " (blocked)"), with notes as a muted second line; compare with Tern. (smoke: dark + light, 2026-11-24; folding not tried)
- [ ] **Todo card and reminder:** the todo tool result in the conversation is a card with the same phase list; after a few turns omp's todo reminder shows as a muted note with the done phases folded.
- [x] **Narrow pane (dark + light):** drag a divider or shrink the window so the pane is about 400 px: the dock drops its low-priority parts first (facts, then effort, then cost, then the model name truncates) and nothing overlaps; the PTY gets the new column count (omp rewraps). (smoke: dark + light, 2026-11-24)
- [x] **Very narrow composer (dock and Chat) at about 220 px:** in an omp pane and in a Chat pane, Send (or Stop) is never clipped; in Chat the Prompts and sparkle tools disappear whole, never as half an icon. (smoke: 2026-11-24)
- [x] **Theme change:** switch dark and light (`Ctrl+Shift+J`; the title bar has no theme button) while the pane is live; the surface changes color at once and omp is told (`theme` event), with no restart. (smoke: 2026-11-24)
- [x] **UI restart (snapshot):** quit and open the UI with the daemon running; the omp pane shows the same conversation again at once (from `tsp.snapshot`), and further answers keep arriving. (smoke: 2026-11-24)
- [x] **Daemon restart:** `mk daemon stop`, then open Mkrew; the omp pane resumes as a new session with a new surface; omp's own `--resume` replays its conversation into it. (smoke: 2026-11-24)
- [x] **TSP off:** put `tsp = false` in the omp profile (before `[state]`) and start a new omp pane; it is today's terminal pane with the title bar's `Terminal | Chat` toggle, omp draws ANSI rows, and there is no first-paint wait.
  An omp started by hand in a shell pane also draws rows. (smoke: dark + light, 2026-11-24; the hand-started omp not tried)
- [ ] **Fallback:** rename `conpty.dll` next to the daemon, restart the daemon, start an omp pane; about 10 s after its first output (resumed and concurrent starts need over 2 s to send the hello) the pane shows the terminal grid, with one toast "omp is drawing as text: ..." and a log line `conpty = "system"`; nothing is blank.
  A hello that still comes within 60 s of the first output switches the pane to the native surface; after 60 s the fallback is final.
  Put the file back and restart the daemon.
  On Windows 11 24H2 (build 26100) the system ConPTY was observed passing TSP through (2026-11-24; a fresh omp went Live with `conpty="system"`), but the sideload stays the supported path, so renaming `conpty.dll` does not force the fallback there; use `PI_TUI_NATIVE` / an omp without TSP or an older Windows to see it.
- [ ] **Restart with three panes:** restart the daemon (`mk daemon stop`, start the UI) with three omp panes open: all three come back as native surfaces, none falls back to text.
  Before the 10 s fix one of three fell back; after it two of two came back native (12.7 s after the restart).
- [ ] **Slow start:** start three omp panes at once right after a reboot or under load: any that showed text switches to the native surface once omp is up.
- [ ] **Exited omp:** quit omp (`/exit`); the pane keeps its last conversation read-only under the exited notice.
- [x] **Hook-only state:** with the hooks installed the sidebar and the tab icon (hourglass, bell) follow omp (working, idle, needs input, done) while the surface is live; after a fallback, screen detection works again. (smoke: 2026-11-24; the fallback half not tried)
- [ ] **Text glyphs:** the Nerd Font glyphs omp sends (the placeholder, the status facts) are drawn upright in the terminal font; if a box still shows (for example U+F14F7 with an older MesloLGS NF), install a current Nerd Font (Symbols Nerd Font Mono) and look again.
- [ ] **`mk send` into the dock:** `mk send` types into the omp editor; once, the first `mk send` of a smoke session opened omp's Context overlay instead of typing (not reproduced): report it if you see it.
- [ ] **External editor and `!` in an omp pane:** press Ctrl+G in the omp dock (omp opens `$EDITOR`), then run an interactive `!` command (for example `! vim` or `! less README.md`).
  The conversation survives, and the editor or program shows in the pane while omp's TUI is stopped (note what the pane draws then: the surface, or the terminal grid).
- [ ] **Claude Code and Codex unchanged:** their panes keep the title bar's `Terminal | Chat` toggle and today's Chat look (ADR 0105), except that the Chat composer's Send is never clipped in a narrow pane.
- [ ] **Machine window:** a window for another computer that runs omp with TSP shows the surface too (its daemon must be protocol 61).
- [ ] **`mk web` on a phone:** a live omp session shows "This omp session uses Mkrew's native view. Open it on the desktop." in place of the terminal and has no Fit, Zoom or Read button; its state pill, Stop, the reply chips and the quick keys still work; an exited omp session shows its replay instead of the notice, and the replay holds only what omp printed before the hello (the read-only document survives only in a UI that was connected when omp exited); when the session falls back, the terminal shows again; a Claude or shell session is unchanged.
- [ ] **Regression on the new ConPTY (Windows):** in a PowerShell pane, a Git Bash pane, a Claude pane and a Codex pane check typing, resizing (text reflows), Vietnamese IME, a multi-line paste, `exit` (the pane shows the exited notice), and the startup resume after `mk daemon stop`; after closing every pane no `OpenConsole.exe` stays in Task Manager.
  The smoke covered a PowerShell pane only (typing, `$Host.UI.RawUI.WindowSize`, `exit`).
- [ ] **Installer:** install the new setup over a running Mkrew; it finishes without a "files in use" prompt for `OpenConsole.exe` or `conpty.dll`, and both are in `{app}\bin`.
- [ ] **macOS (and Linux if you have it):** the pure parts are tested on Windows; none of this ran there.
  An omp pane shows the surface (the PTY passes APC through), typing works with Option as Meta, Cmd shortcuts win, and the look matches Windows in dark and light; there is no ConPTY step.
- [x] **Screenshots for reference:** `docs/screenshots/2026-11-23-omp-tsp-*.png` (startup dock, prompt and answer, model chip, Stop, Agent Hub card, question, question review, todo HUD, todo popover, narrow pane, UI restart, TSP off; dark and light). The Tern pair was not taken: the Tern window held the user's own session. (smoke: 2026-11-24)

### To verify - 2026-11-23 Tern layout (ADR 0106, plan docs/superpowers/plans/2026-11-23-tern-layout.md)

Screenshots: `docs/screenshots/tern-layout-<view>-<dark|light>.png`.

Superseded in part by Tern panes (ADR 0108): the Editor and Diff chips, `+ ▾` and the thin pane borders of the items "Look", "Views", "`+ ▾`", "Many tabs" and "No pane header" are replaced; check those in the Tern panes section.

- [ ] **Look (dark + light, Mkrew Light and one palette theme):** one 42 px bar across the window: sidebar toggle, workspace switcher, tabs, `+ ▾`, a drag space, then Run, the focused agent pane's Chat and Reading toggles, Board, Docs (with `[features] docs`), Split (only while Terminals show) and the right panel toggle; no bottom bar; the sidebar and the terminals reach the window bottom.
  The active tab is a solid lighter card with rounded corners and no border, inactive tabs are muted with a hover fill, the × shows on the active tab and on hover.
- [ ] **Views:** a click on a terminal tab shows Terminals from Board, Docs, Editor and Diff; Board and Docs icons turn accent while shown and a second click goes back; open a file: an Editor chip appears, × closes all file tabs; open a diff: a Diff chip appears, × closes it; the Split button shows only while the main window shows Terminals.
- [ ] **Many tabs:** open 10 or more tabs in an 1100 px wide window: the area scrolls sideways, the active tab stays in view when you switch with Ctrl+Tab, `+ ▾` stays visible, chips shrink to a minimum before scrolling.
- [ ] **`+ ▾`:** rows are the agent profiles (default first with a check and Ctrl+Shift+A), Shell (Ctrl+Shift+T), Empty tab; each opens a new tab and shows Terminals, also from Board; the button shows the spinner while the agent starts; Alt+Shift+A and Alt+Shift+S add a pane to the current tab instead.
- [ ] **Window drag:** drag the empty space: the window moves; double-click it: maximize and restore; a click or a drag on a tab never moves the window (Windows and macOS); with many tabs the empty space keeps at least 32 px, so the window stays movable.
- [ ] **No pane header (dark + light):** panes have no header row.
  A single pane is the terminal alone and a split shows only the thin borders.
  The status pill, elapsed time and context % are not in the pane (the context % is in the composer).
  The tab shows the focused pane's title, and its tooltip gives the title, the status in words and the time.
  Double-click a default-named tab, or press F2: the focused pane's rename field shows in the tab chip (Enter saves, Esc cancels), in a detached window too.
- [ ] **Tab title:** a tab named `Terminal` shows the focused pane's session title and follows when you move focus in a split.
  Rename the tab (F2 on a named tab, or double-click): the name wins.
  Double-click a default-named tab: the focused pane's rename field shows in its tab chip.
- [ ] **Top bar Chat and Reading toggles (dark + light):** focus a Claude pane: a Chat icon and a Reading width icon show before Board.
  Chat is accent while the chat view shows and Ctrl+Alt+T flips it; Reading is accent while on and narrows the terminal.
  Focus a shell pane, a Copilot pane, or the Board: the Chat toggle is gone (Reading too for a shell); a detached window shows them too.
  Both tooltips say what a click does.
  The palette has "Agent: Toggle chat view" and "Pane: Reading width (on / off)".
  Settings > General > "Chat view by default" sets the mode of new agent panes.
- [ ] **Floating badges:** nothing is drawn over a quiet pane.
  Zoom a pane (Ctrl+Shift+M): a `Pane zoomed` badge with "Show all panes" shows at the top-right and the button restores the split.
  Queue a send to a busy agent: `⧗ 1 queued`.
  Alt+Shift+C: `Copy mode` with its hints.
  Two agents editing one file: a conflict badge whose Dismiss works.
  Several badges stack downward.
  Select text beside and under a text badge: clicks pass through to the terminal.
- [ ] **Top-edge drag strip (dark + light):** in a split tab, hover the top edge of a pane: a slim grip shows and the cursor is a hand.
  Drag the strip onto another pane edge: the drop overlay shows and the pane moves.
  A press just below the strip (about 10 px from the top) still starts a terminal text selection.
  A lone pane has no strip.
  A colored pane (tab menu > Change color) has a 2 px line of its color at its top.
- [ ] **Pane actions without a header:** right-click a tab: Rename pane, Close pane, Zoom pane / Show all panes (several panes), Follow in Zed and Turns… (agent), and the Change color swatches act on the focused pane.
  Shift+F10 in a terminal opens the pane menu under its top edge.
  A sidebar session row's menu is unchanged.
- [ ] **Share hidden:** with `[features] share` unset or `false` no Share button shows anywhere.
  "Follow in Zed" is in the tab menu and the palette.
  Set `share = true` in `settings.toml` (or Settings > Features > Share button): a Share icon shows with the other toggles, accent while following, and opens the Follow in Zed menu.
- [ ] **Notices as toasts:** a failed action that used to print in the strip (close a tab while the daemon is down, open links with none on screen) shows a toast; open 13 sessions in one workspace: one toast "sessions running", not repeated until the count drops to 12 or fewer and rises again.
- [ ] **Limits chip:** with no data or below 80 % there is no chip; report 85 % (amber `⚠ Claude 5h 85%`), then 96 % (red); the tooltip lists the windows with reset times in local time; a click opens Settings > Integrations; it is inert behind a dialog.
- [ ] **Detached window:** drag a tab out: same bar with the workspace name on its chip, Move all back, Split; no switcher, `+ ▾`, view chips, Board, Docs or limits chip; drag a tab out and back onto the main tab area (drop line shows); a click on its chip does not move the window.
- [ ] **Old settings:** a `settings.toml` with `widget_bar = false` and `widgets_hidden = ["git"]` still loads and Mkrew rewrites other keys without them.
- [ ] **macOS:** the traffic lights are centered in the 42 px bar (also with `[ui] font_size = 16`), dragging the empty space moves the window, double-click zooms it, a click on a tab never drags, full screen leaves no gap at the left.
- [ ] In a light theme, the tray icon's needs-input amber (8B570D) is still visible on a dark Windows taskbar, and the taskbar badge number reads on it.
- [ ] Real limits: run `mk integration install claude`, send one turn in Claude Code and one in Codex; the chip shows when a window is at 80 % or more, with plausible percentages and local reset times in the tooltip.
  A status line you had before still prints in Claude Code; `mk integration uninstall claude` brings it back.
- [ ] On Windows, check that your own status line still prints with Git for Windows installed (it runs through Git Bash); without Git Bash it runs through PowerShell.
- [ ] The daemon no longer samples CPU or RAM: its CPU use at idle with a window open is 0 %.
- [ ] **Tab icons (dark + light, Mkrew Light, Classic and one palette theme):** every icon in a chip is 14 px, the same stroke, centered with the title, one gap apart.
  A status icon leads the chip only for an agent that works (hourglass, indigo) or a pane that needs input (bell, amber; it wins when both happen); idle, done, exited and starting panes show none.
  The tooltip gives the title, then the status in words with the time (`Working · 2m`, `Needs input · 10s`).
  Then come the pane icons: a terminal icon (shell) and a play icon (run pane) in muted gray, an agent's brand logo in its color (Claude orange, Codex green, Copilot purple, omp teal), the fake agent its glyph in gray.
  The active tab shows one per pane, at most three then `+N` (open a tab with 5 panes); an inactive tab shows only its focused pane's icon; an empty tab shows none; a pinned tab keeps its pin before the title.
  Each brand color reads on the title bar and on the shown tab's fill in every theme.
  At the minimum chip width an inactive tab still shows both icons and about five letters of the title; check a detached window too.
- [ ] **Title bar separators (dark + light):** a thin rule sits between the left group and the tabs, between `+ ▾` and the drag space, and before the Run pill group, besides the one before the window controls; dragging the space moves the window and the rules are inert (a click or drag on a rule does nothing); a detached window has the rules between its tabs, the drag space and its right group only; the drag space keeps 32 px with many tabs.
- [ ] **Sidebar without the filter row (dark + light):** the All / Working / Needs you control is the top of the sidebar; there is no filter box, Remove idle, collapse or `+` button; without workspaces the "Workspaces" header with `+` and the empty state stay.
- [ ] **Sidebar filter on demand:** Alt+0 and `/` show the filter box and focus it (also from a hidden or compact sidebar); typing filters; Esc on an empty box hides it and gives the keyboard back to the pane; Esc on a box with text clears it and does the same; with text left in an unfocused box the box stays visible with its `×`; Alt+0 again returns to the pane.
- [ ] **Sidebar palette entries:** "Sidebar: Remove idle agents and terminals (N)" shows only while N is above 0 and removes them; "Sidebar: Collapse all workspaces" turns into "Sidebar: Expand all workspaces" after it runs, and the sidebar follows.

### To verify - 2026-11-23 Chat look (ADR 0105, plan docs/superpowers/plans/2026-11-23-chat-look.md)

- [ ] **Restart the daemon first** (protocol 57; a window from before it shows a version mismatch).

With a real omp, a real Claude Code and a real Codex session, dark and light themes, a wide and a narrow pane, and Tern open side by side with the same session:
- [ ] **Compare with Tern side by side:** the same session in Tern and in Mkrew's Chat shows the same column, recap, chips and numbers (model, effort, permission, context, tok/s, elapsed) within rounding.
- [ ] **Page (dark + light):** Chat is a centered column (at most 760 px) with calm spacing; the prompt is a right-aligned bubble; headings are accent colored without a rule; bullets are accent dots; the tray and the question card line up with the column.
- [ ] **Activity rows:** thinking and tool calls between two answers are one row ("Thought for 4s · 3 commands, 2 reads"); while the agent works the last one says "Working…"; it opens to thinking rows (UI font, italic, muted) and the tool rows; a Claude redacted thinking shows only its time and does not open; Tab reaches the row, then its children only while it is open.
- [ ] **Markdown cards and pills:** a code block is a card with its language (or "text") and a Copy button that says "Copied" for about 1.5 s; inline code has the raised background (square corners, no padding: a text highlight); a file path shows the folder muted and the name bold; the same cards show in the Docs view, the Files preview, the Thread section and Ask AI (their headings keep their own color).
- [ ] **Path pills:** in Chat a path (`src/main.rs:12`) opens the file at that line in the Editor view (also from a task worktree session); `v1.2` and `cargo test` are not clickable; a path outside the workspace shows "That file is outside this workspace". (superseded by ADR 0108: there is no Editor view; the file opens as a file pane, tab or split, see the Tern panes section); a file from a worktree session stays of that worktree.
- [ ] **A new session fills without a reconnect:** start a new omp, Claude Code or Codex agent pane in Chat, send its first prompt; the conversation shows within about 2 s, with no UI restart (the daemon announces the agent's session id, ADR 0105).
- [ ] **Screenshots for reference:** `docs/screenshots/2026-11-23-chat-look-tern-dark.png` and `-tern-light.png` (Tern-style tables, chip row with a long branch, split panes; sandbox with real transcripts); the older `-omp-dark.png`, `-omp-light.png` and `-codex-light.png` show the first pass.
- [ ] **omp recap:** after an omp turn ends and omp is idle, its recap line (history icon, italic) shows after the last turn; sending a new prompt hides it; a Claude or Codex session never shows one.
- [ ] **Composer card:** a floating rounded card with the context meter above it (turns to the warning color at 80 %), the session title in quotes as the placeholder, chips for model, effort, permission and branch (branch only for a session at the workspace root, not for a task worktree, which has no folder chip either), then `74K`, `tok/s`, the elapsed time (counting live while the agent works) and the time the last turn ended, and a round send button (neutral while the draft is blank or the agent is busy, accent when it can send; its tooltip has the key hint).
  The meter's used value comes from the transcript first; only its window comes from `session.usage` (updated at a turn end).
  The composer's ctx% updates at a turn end too.
  Compare the numbers with Tern.
- [ ] **Card border (dark + light):** the card border is subtle, with no bright outline, in both themes.
- [ ] **Model chip:** a click switches the pane to Terminal and the agent's own model picker opens (`/model` is typed and sent); on an exited session the chip is disabled.
- [ ] **Copy in a detached Chat pane:** tear a Chat pane off into its own window; a code block's Copy button there copies the code and shows "Copied".
- [ ] **Narrow pane:** dragging a split divider drops chips in this order: stats, permission, effort, branch; the model chip and the send button stay; nothing is drawn under them.
  With `[ui] font_size` 16 and 20 the chips drop earlier, before Prompts or the send button would overflow.
- [ ] **Collapsed pill:** with the draft empty, clicking another pane shrinks the card to a one-line pill with the placeholder.
  A click on it opens the card and puts the caret in it.
  A draft, a queued text or an error keeps the card open.
- [ ] **Slash picker:** typing `/` in the composer shows the current model next to `/model` and "context N% used" next to `/compact`.
- [ ] **Terminal mode** keeps today's docked composer and its key hint.
- [ ] **Tern-style tables (dark + light):** in Chat a Markdown table has no outer border, no rounded corners and no header fill; the header is muted regular text; a thin line sits under the header and between rows; no vertical lines; the first column starts at the paragraph's left edge.
  The same table in the Docs view and the Files preview keeps its border and header fill.
- [ ] **Inline code color (dark + light):** inline code in Chat is the accent color on the raised background; a path shows the folder muted and the name bold; Docs view code is unchanged.
- [ ] **Chip row (dark + light):** left to right: the model as a bordered pill with a chevron (accent text; loading dots before the name while the agent works), permission with a lightning icon in the needs-input color, the branch with `name *N` in the string color, the context tokens with a database icon (keyword color), `tok/s` in the text color, the elapsed time with a clock icon, and the end time `HH:MM:SS` of the last turn in the subtle color with a clock icon (matches your wall clock; hidden while the agent works).
  Stats and the branch are in the terminal font.
  Narrow the pane: the end time drops first, then stats, permission, effort, branch.
- [ ] **Placeholder:** italic muted, a small sparkle before it, still the session title in quotes; the caret shows before it while the field has the keyboard.
- [ ] **Send button (dark + light):** neutral (raised, thin border, muted corner-arrow icon) with an empty draft or while sending; type something and it turns accent with a light icon; Enter and a click send.
- [ ] **Scroll to the end (dark + light):** scroll a long chat up: a small round down-arrow button appears at the column's right edge above the composer; a click jumps to the end and it disappears; it never shows at the end; hover and press react.
- [ ] **Terminal / Chat is kept per pane:** switch one pane to Chat and another to Terminal, restart the UI: each comes back as it was.
  Stop the daemon (`mk daemon stop`) and start it again so it resumes the agent panes: each pane still has its mode.
- [ ] **Last pick is the default:** pick Chat (title bar toggle, `Ctrl+Alt+T` or the palette "Agent: Toggle chat view"), open a new agent pane: it opens in Chat; pick Terminal: the next new pane opens in Terminal.
  Settings > General "Chat view by default" shows the same value and `settings.toml` has `[ui] chat_default`.
  An older pane you did not touch keeps its look (it does not flip).
  Legacy panes in a workspace you did not open since the update follow the new default; panes opened or created after the update keep their mode.
- [ ] **Chip row at 900 px (omp and Codex):** model, effort, branch, `170K`, `tok/s`, elapsed and the end time all show in one row (Codex also shows permission); omp shows no permission chip (not in its transcript).
  The model pill's border is visible in dark and light.
  Clicking the scroll-to-end button does nothing to the message under it; it never covers the subagent tray or a question card.

### To verify - 2026-11-22 macOS app integration (ADR 0100)

- [ ] **Traffic lights (macOS, dark + light):** at the default font size the three lights are centered vertically in the 42 px title bar of the main window and of a detached window.
  Set `[ui] font_size = 16` (and 20): the title bar grows and the lights follow, still centered, without restarting.
- [ ] **Full screen (macOS):** with Ctrl+Cmd+F the title bar's logo sits 12 px from the left edge (no empty strip); moving the pointer to the top shows the lights over the menu bar.
- [ ] **Main window place (every OS):** move and resize the main window, quit, start again: it opens at the same place and size; maximize it, quit, start: it opens maximized.
  On macOS, enter full screen (Ctrl+Cmd+F), quit with Cmd+Q, start: it opens in full screen; leave full screen: the window returns to its size before.
- [ ] **Gone monitor:** with a second monitor, put the window on it, quit, unplug it, start: the window is centered on the main display, not off screen.
  Also with a window bigger than the main display (for example 2560 wide on a 1536 wide screen): unplug the external monitor the window was on, start Mkrew, the title bar is on screen.
- [ ] **Detached window in full screen (macOS):** close Mkrew with a detached window in full screen: the next start reopens it in full screen, not as a screen-sized window under the menu bar.
- [ ] **Visible area (macOS):** drag a tab out so the new window would start under the menu bar or the Dock: it opens fully inside the visible area.
- [ ] **PATH from Finder (macOS):** quit Mkrew and `mk daemon stop`, open `Mkrew.app` from Finder (not a terminal), start a Claude or Codex pane: the agent starts and the New menu lists it (before this change: "command not found").
  A Shell pane starts as a login shell: `echo $PATH` shows `/opt/homebrew/bin` and `[[ -o login ]] && echo login` prints `login`.
- [ ] **Slow shell:** add `sleep 8` to `~/.zshrc`, open Mkrew from Finder: it still opens (the first agent start may wait up to 5 s) and falls back to the system `PATH`; remove the line afterwards.
- [ ] **Open in Zed (macOS):**
  (a) Zed in `/Applications` or `~/Applications`, or Zed Preview only, no `zed` command: Workspace → Open in Zed opens the folder, and a file opens at its line.
  (b) A `Zed.app` / `Zed Preview.app` copy whose `Contents/MacOS/cli` was removed: the folder opens with `open -a`, a file opens without its line.
  With Zed removed, the toast says to install it and keep it in `/Applications`.
- [ ] **Dock badge (macOS):** start an agent that asks for input, switch to another app: the Dock icon shows the Needs-you count in a red badge and the icon bounces once; focusing Mkrew and viewing the pane clears the badge when nothing needs you.
  With `[notify] flash_taskbar = false` the bounce stops, the badge stays.
- [ ] **Menu bar (macOS, dark + light):** the menu bar reads Mkrew, Edit, View, Window; Mkrew has About, Settings… (⌘,), Check for Updates…, Services, Hide, Hide Others, Show All, Quit; Window has Minimize (⌘M) and Zoom.
  Look for: the window list appears at the bottom of Window by itself (open a second window to see it); View shows exactly one Enter Full Screen (⌃⌘F). If there are two, drop ours on macOS.
  About shows the Mkrew icon and version.
  A machine window (`mkrew --machine`) has no Check for Updates….
- [ ] **Login PATH for git and ssh (macOS, from a Finder launch):** in the Git view commit in a repository with a husky hook (it runs `npx`/`node`) or with `commit.gpgsign` and a Homebrew gpg: the commit works.
  Connect a machine whose `~/.ssh/config` has a `ProxyCommand` naming a Homebrew tool: it connects.
- [ ] **Stale mk link (macOS):** make `/usr/local/bin/mk` a root-owned link to a deleted bundle (`sudo ln -sf /gone/Mkrew.app/Contents/MacOS/mk /usr/local/bin/mk`), run "Install mk command": the toast says the older link shadows the new one and names `sudo ln -sf ...`; running that command fixes `mk --version` in Terminal.
- [ ] **Quit and hide keys (macOS):** ⌘Q with an unsaved Files edit asks "Save changes?" first and then quits (agents keep running); ⌘H hides the app, the Dock icon shows it; ⌘M minimizes; Settings… opens the dialog; Copy in the Edit menu copies a terminal selection.
- [ ] **Dock → Quit (macOS, known gap):** with an unsaved Files edit, Dock → Quit ends Mkrew without asking and the edit is lost; the detached windows come back at the next start.
- [ ] **Red button (macOS):** the red button hides Mkrew; a click on the Dock icon (or Cmd+Tab) shows it again with the same panes, scrollback and an unsaved Files edit, and detached windows come back with it.
  The Dock badge still counts while it is hidden.
  With `[ui] close_to_tray = false` the red button asks about unsaved changes and quits; in a machine window it always quits.
- [ ] **Hide, minimized and full screen (macOS):** minimize the main window, click the Dock icon: the window comes back (Mkrew's `on_reopen`); press the red button while in full screen: the app hides without a crash (the Space may stay; report what you see).
- [ ] **Install mk command (macOS):** palette → "Global: Install mk command" in `Mkrew.app` from `/Applications`: a toast names the link; in a new Terminal `mk --version` works and `mk daemon status` finds the app's daemon (the link must not break its sibling lookup).
  Run it again: no error. In a dev build (not in an app) the entry is not listed.
- [ ] **Translocated copy (macOS):** open a freshly downloaded `Mkrew.app` straight from Downloads (before moving it): the update installs into the real bundle in Downloads and reopens from there, and "Install mk command" links the real bundle's `mk` (`ls -l /usr/local/bin/mk` shows no `AppTranslocation` in the path).
- [ ] **Icon (macOS, dark + light):** Finder, the Dock, Cmd+Tab and Launchpad show the Mkrew lanes tile, with the usual margin, not the blank app icon.
- [ ] **Release dry run:** run the Release workflow by hand (`workflow_dispatch`) once without the Apple secrets: the macOS job passes and the zip's `Mkrew.app/Contents/Resources/agents/` has no `cmd.toml`, `powershell.toml` or `git-bash.toml`.
- [ ] **Signed release (needs your Apple Developer ID):** add the secrets `MACOS_CERTIFICATE_P12`, `MACOS_CERTIFICATE_PASSWORD`, `MACOS_SIGN_IDENTITY`, `APPLE_ID`, `APPLE_APP_PASSWORD`, `APPLE_TEAM_ID`, run the workflow again: `spctl --assess --type execute -vv Mkrew.app` says "accepted, source=Notarized Developer ID", a downloaded copy opens with a double-click, and voice input still asks for and gets the microphone.

### To verify - 2026-11-22 macOS keyboard (ADR 0098)

- [ ] **On a Mac (US layout):** ⇧⌘P opens the palette, ⌃⌘2 shows the Board, ⌥⌘← moves pane focus, ⌘D splits, ⌘1 switches workspace; Settings → Keyboard shows ⌘ symbols.
- [ ] **On a Mac (German layout):** Option+5 / Option+6 type `[` / `]` in the composer and the Editor (the terminal comes with the terminal plan); ⌘] / ⌘[ step through comments.
- [ ] **Look (dark + light) on a Mac:** tooltips and the palette show ⇧⌘P style shortcuts, never "Ctrl".
- [ ] **On a Mac:** in the composer, Option+← / Cmd+← / Option+Backspace / Cmd+Backspace / Ctrl+K / Cmd+Shift+Z do what TextEdit does; Option+B types "∫"; the same in the Editor.
- [ ] **Look (dark + light) on a Mac:** composer, task dialog, Ask AI, Peek, Run setup, Prompts page, commit box and Replace all show ⌘↩ / ⌘O / ⌥Y / ⌥⌘↩; the workspace menu and the file tree menu say "Reveal in Finder".

### To verify - 2026-11-22 macOS terminal input (ADR 0099, plan docs/superpowers/plans/2026-11-22-macos-2-terminal.md)

- Needs a Mac: the pure parts are unit-tested on Windows, none of this has run on macOS.
- [ ] **Setting (dark + light):** Settings, General, has a "Terminal" group after the Workspace group with a switch "Option as Meta".
  Its help text fits the row.
  Turning it on writes `option_as_meta = true` under `[terminal]` and keeps the comments.
  Restart the daemon after installing: an older daemon rejects the new key as unknown.
- [ ] **Copy and paste:** select text in a shell pane and press Cmd+C, the selection clears and Cmd+V in another app pastes it.
  Cmd+C with nothing selected prints nothing (no `^C` in the shell).
  Ctrl+C with text selected interrupts a running `sleep 30` (the selection is dropped, nothing is copied).
  Ctrl+V in a shell prints `^V`.
  Cmd+V pastes text, and an image (path typed) as before.
- [ ] **Option, default (US layout):** Option+2 types €, Option+B types ∫, Option+E then E types é in zsh.
  German layout: Option+L types @, Option+5 types [, Option+7 types |.
- [ ] **Option as Meta:** turn the switch on in Settings without restarting.
  Option+B / Option+F move by word in zsh, Option+Backspace deletes a word, and Option+D deletes the next word.
  Turn it off again: Option+B types ∫ without restarting.
- [ ] **Vietnamese (macOS built-in Telex, then VNI):** type "việt nam" in a zsh pane, in the composer and in the Git commit box.
  The word is right when you press Space, with no doubled letters and nothing left of the older word.
  A raw "vieetj" means GPUI does not give keys to an ASCII-capable input method first (a known limit, a follow-up after the Mac check), not that committed text was revised: say so.
- [ ] **Japanese or Chinese IME:** with Hiragana or Pinyin active, type "nihon" in a shell pane and in the composer: the first key composes (no ASCII `n` printed before the candidate window opens).
  The candidate window opens next to the cursor.
- [ ] **CJK input mode and terminal keys:** with Hiragana or Pinyin active, copy mode (h j k l) and link hints still act on single letters.
- [ ] **Dead keys:** US layout, in a shell pane, Option+E then E types é; Option+` then A types à; Option+E then Space types ´.
  (Text fields do not compose Option dead keys yet; see Plan A "Not fixed".)
- [ ] **Windows (regression):** Telex or Unikey types "việt" in a shell pane, the composer and the find bar exactly as before.
- [ ] **Double and triple click (dark + light):** double-click a path in `ls` output: the whole path highlights in the selection color, Cmd+C copies it.
  Triple-click a command line: the whole row highlights; paste into another shell pane: it is not run (no Enter).
  Double-click on a `(`: the text through the matching `)` highlights.
- [ ] **Trackpad (dark + light):** in `less` on a long file, a short swipe moves a few lines and a hard flick does not run to the end of the file.
  In an agent's full-screen view the scroll feels the same size as in a plain pane.
  Scroll the history of a shell pane with a swipe, then reverse in the middle: the first line after the reversal moves at once.
  Tune `PIXEL_WHEEL_SCALE` in `terminal/input.rs` if 0.5 is too slow or too fast.
- [ ] **Check the terminal visually on macOS (dark/light), Retina and a non-Retina display:** select several lines and run `ls --color` or a program with colored backgrounds: every row has the same height, no 1 px stripes or gaps between rows, text sits on the same baseline in every row.
  The window grid is a column or two different from before (the cell is slightly wider or taller): resizing the window still fits whole columns.
  On Windows at 100 % and 150 %: the same, and the text looks as before.
  The Files editor text and caret still line up when you click in the middle of a long line.
  Move a terminal window between a 1x and a 2x display: glyphs stay aligned with the cursor and selection.

### To verify - 2026-11-22 Chat view (ADR 0104, plan docs/superpowers/plans/2026-11-22-chat-view.md)

With a real Claude Code session, a real Codex session (and omp if installed), dark and light themes:
- [ ] The title bar shows a Chat toggle (before Board) while a Claude, Codex or omp pane has the focus; a shell pane and a Copilot pane show none (ADR 0106: panes have no header).
- [ ] Ctrl+Alt+T and the palette entry "Agent: Toggle chat view" switch the pane, also while the composer has the keys; the choice survives restarting the UI and moving the pane. The toggle's tooltip shows Ctrl+Alt+T. From the Board or Docs view the key does nothing.
- [ ] Chat shows the prompt card on the right, the agent text as Markdown, tool rows that open to arguments and result; a failing command shows its result in the error color.
- [ ] Thinking rows (Claude, omp) are collapsed and open to the text.
- [ ] **Claude plan from the task tools:** ask Claude Code to plan a job with its task list (`TaskCreate`, `TaskUpdate`): the plan card shows the steps, and their marks follow as it works (ring, half ring, check; the step in progress in full text color).
  `TodoWrite` (when enabled) and a Codex `update_plan` show as a plan card too.
- [ ] **Claude background subagent:** start a subagent in the background (a `Task` / `Agent` call with `run_in_background`): the tray shows it with moving dots while it runs, then a check when it ends, then the tray goes.
- [ ] **Claude question:** an `AskUserQuestion` shows as a card with its options while unanswered; "Answer in terminal" switches the pane to Terminal; after answering the card is gone.
- [ ] **Codex output:** a failing command is marked as an error and a passing one is not (exit codes); report what a real transcript holds if the result text shows the wrong mark. The reader reads `{"output", "metadata": {"exit_code"}}`, an `Exit code: N` line and a `Process exited with code N` line before `Output:`.
- [ ] **Keyboard:** Esc in the composer moves the keys to the chat list; arrows, PageUp / PageDown, Home and End scroll it.
  Tab walks the tool and thinking row toggles, the "earlier turns" link and "Answer in terminal" (a focus ring shows on each; Enter or Space presses it), then goes back to the composer; Shift+Tab goes the other way.
  Enter sends and Shift+Enter adds a newline in the composer; queued texts show under it.
- [ ] **Selection and copy:** text inside one message selects with the mouse (double click takes a word), dragging past the message's edge reaches its start or end, a click elsewhere in the list ends the selection, Esc ends a selection first (a second Esc returns to the composer), and Ctrl+C copies the selected text.
- [ ] The terminal keeps running while in Chat: the tab icon, the Inbox and the notifications still change; switching back shows the terminal at the right size.
- [ ] `[ui] chat_default = true` (Settings, General) opens agent panes in Chat; a pane switched to Terminal stays Terminal.
- [ ] The empty state "No messages yet. Type below to start." shows before the first message; an exited session's chat stays readable.
- [ ] Opening Chat, and clicking into the pane afterwards, shows the last message in full above the subagent tray; a list scrolled up stays where it is when the pane gains or loses the keyboard.
- [ ] In a narrow pane the composer's key hint ends with an ellipsis and never draws under the "Prompts..." button.
- [ ] Superseded by ADR 0106 (panes have no header, so nothing drops parts): drag a split divider so an agent pane narrows; the title bar toggles stay and the composer keeps working.

### To verify - 2026-11-22 Review flow (ADR 0103, plan docs/superpowers/plans/2026-11-22-review-flow.md)

- [ ] **Restart the daemon first** (protocol 56; a window from before it shows a version mismatch).
- [ ] **Viewed, then next (dark + light):** Git tab with 3+ changed files and a diff open.
  `v` on the first file marks it (its row dims) and the second file's diff opens with the list scrolled to it.
  `v` on a viewed file only clears the mark and moves nothing.
  Mark every file: the selection stays on the last one.
  Tick the box of a row that is not selected: that row is marked, the selection stays.
- [ ] **Hunk stepping:** in a file with 2+ hunks press `n` past the last hunk: the next file that is not viewed opens, its first hunk shows the `▸` marker and is scrolled to.
  `p` before the first hunk goes back to the previous file's last hunk.
  Viewed files and a binary file with no hunks are passed; at the first and last file nothing moves.
  `n` / `p` on a viewed file's folded diff go to the next / previous file that is not viewed.
- [ ] **Discard hunk (dark + light):** an unstaged modified file with two hunks: each hunk header shows `Stage hunk` and a red `Discard hunk`.
  No such button on Staged, Untracked, deleted or renamed files, in Against base or in History.
  Click one: "Discard this hunk?" lists only that hunk's lines; Cancel keeps it; confirm removes that hunk, the other stays and the diff reloads.
  With a file that also has staged changes the dialog adds "Its staged changes stay."
  With `n` choosing a hunk, `x` opens the same dialog; with no hunk chosen `x` still opens the file's dialog.
  Change the file in an editor while the dialog is open: the dialog says the hunk changed and confirm stays off.
- [ ] **CRLF file:** discard a hunk of a CRLF file (Git for Windows with `core.autocrlf` true, and with false): the other lines keep their line endings.
- [ ] **Send from a preview:** Files, a `.md` in Preview: select text across two paragraphs, press `Ctrl+Shift+L`.
  The send dialog names the file as `README.md:3-5` and the composer gets the Markdown source of both blocks.
  Same in Split with the page selected; with the editor selecting too, the editor's lines go.
  With nothing selected the caret's line goes, as before.
- [ ] **Send from Docs:** Docs, click a block (Shift+click extends), press `Ctrl+Shift+L`: the same dialog with the file and line range; in Source mode too.


### To verify - 2026-11-22 Theme gallery (plan docs/superpowers/plans/2026-11-22-theme-gallery.md)

- [ ] **Gallery layout (dark + light):** open Settings > Appearance: "Themes" overline, a "Dark" group and a "Light" group of cards, three per row at the default size, then the themes folder line with "New theme from current" and "Open themes folder".
  Each card has its picture, name and the right badges ("Dark mode" / "Light mode" on the kept themes).
- [ ] **A card picture against its theme (dark + light):** open the theme picker (`Ctrl+Alt+J`) on a few themes and compare the app with that theme's card: the strip colors, the text bars, the accent pill and the six dots match.
  Check Solarized Dark, GitHub Dark, Everforest Light and Tokyo Night Day in particular (their colors were changed for contrast, ADR 0101).
- [ ] **Hover preview without flashing (dark + light):** sweep the pointer across several cards: nothing changes until it rests about a tenth of a second on one; the whole app then shows that theme; leaving the gallery, pressing Esc and closing Settings each bring the kept theme back.
  A click keeps the card for its own slot (the badge moves) and does not change the mode; with the other appearance shown, the app keeps its own theme.
- [ ] **Keyboard:** Tab reaches the gallery as one stop, arrows move between cards in reading order across Dark and Light, the focused card previews at once, Enter keeps it.
- [ ] **Gallery buttons (dark + light):** Tab reaches "New theme from current" and "Open themes folder" with a focus ring and a tooltip each; Enter runs them.
  The palette lists "Theme: New theme from current" and "Theme: Open themes folder".
- [ ] **A broken file's card:** save `<config>/themes/broken.toml` with `name = "x"` only: an error card names the file and the missing key; the rest of the gallery works and the card cannot be clicked.
  A file named like a built-in (any letter case) shows "Name taken by the built-in theme".
- [ ] **Live reload in Zed:** "New theme from current" opens `<name> copy.toml` in Zed; change `bg`, save: the card (and the app, when that theme is kept) follows within a second; delete the file: the card goes and the slot shows its Mkrew theme.
  Make a file whose `fg` equals its `bg`: its card shows "Low contrast" with the reason in a tooltip.

### To verify - 2026-11-21 Pressable audit (P3)

Look changes the audit makes on purpose (spec 5.2); they are not bugs:
- A chip or icon control turns its label to full text on hover, and a link underlines.
- Rows that hovered `surface_raised`, `row_hover` or `card` (pickers, history, Jira List row, file row, doc row) now hover with `theme.hover`.
- A picked row (selected file, doc block, Git row, a followed Share) keeps the pointer but no longer dims while pressed.
- Pressing a nested control (a card chip, a stage icon, the queue X, the stop square) also dims its parent.

- [ ] **Row actions (dark + light):** hover the X of a tab chip and a stage icon on a Git file row: each shows a fill on its (already hovered) row.
  Hover a board card next to the selected one: only the unselected card lights its border.
- [ ] **Palette and conflict badge (dark + light):** open the palette and hover an unselected row (a fill) and the selected row (accent bar; a pointer, no fill change).
  On a card with a merge conflict hover Dismiss: it shows a fill that differs from the card.
- [ ] **Sidebar rows (dark + light):** hover an unselected session row, a workspace header, a group label (`RUN 2`), a compact-rail row and the footer Inbox with something waiting: each shows a fill and a pointer.
  The selected session row and the open workspace header keep the pointer and show no hover fill.
  Click each: it still acts and does not fade.
  With the inbox cleared, the Inbox label shows no pointer and no hover, and is not faded.
- [ ] **Sidebar icons (dark + light):** hover the run action icons of a running Run row, the Restart all / Stop all pair on a RUN group label, the workspace chevron, and the X that clears the sidebar filter: each shows a fill one step above its (already hovered) row, and the chevron's fill has rounded corners.
  Press and hold one: the icon dims, and so does the row under it (intended).
  Both return to normal after release.
- [ ] **Title bar (dark + light):** hover the workspace switcher and the branch pill: a fill, and the tooltip still hides while their dropdown is open.
  While an update downloads the update icon is faded, shows no pointer and no hover.
- [ ] **Toasts and menus (dark + light):** hover the X of a toast and the text of an error toast (underline).
  Hover a row of a context menu and the trailing icon button of a row that has one (open, delete): both are visible, and the button differs from its row.
- [ ] **Sidebar grip:** hover the right edge of the sidebar: the tint shows, and drag still resizes.
- [ ] **Chrome look changes (spec 5.2, not bugs):** the switcher and branch pill turn their label to full text on hover.
  A selected session row, the open workspace header and the live run row no longer dim while pressed.
  The Stop icon hovers with a neutral fill (the red tint is gone, the glyph stays red).
  The workspace chevron is new as a pressable.
- [ ] **Tab chips (dark + light):** hover an inactive tab in the main strip, in a detached window and a file tab: a fill and a pointer.
  The shown tab shows a pointer and no hover fill; double-click it: it still renames.
  Hover the X of an active and of an inactive tab chip: the X shows a fill on its chip.
  Press and hold a tab chip, then drag it: the chip does not stay dimmed after the drop.
- [ ] **Share and find bar (dark + light):** hover the Share button of a pane; with a followed share it shows a pointer and no fill and still opens its menu.
  Open the terminal find bar (Ctrl+F in a terminal) and hover its X: the fill is visible on the bar.
- [ ] **Reading width (dark + light):** with reading width on, hover its icon in the title bar: the hover fill is visible and the icon is accent.
- [ ] **Pane divider:** hover the divider between two panes: the tint shows; drag still resizes.
- [ ] **Tabs and panes look changes (spec 5.2, not bugs):** the tab chips and Share turn their label to full text on hover.
  A followed Share no longer dims while pressed.
  Pressing a tab's X (`row_action`) dims its chip.
- [ ] **Cards (dark + light, Board and the all-workspaces scope):** hover an unselected task card: its border lights and the pointer shows; the selected card shows no border change.
  Hover a card, then hover its Edit chip: the chip shows a fill that is visible on the card.
  Press and hold the Edit chip: the chip dims and so does its card (intended; the click still only edits).
  Press a card and drag it to another column: the card does not stay dimmed after the drop.
  Hover the hover-only Undo, Changes and Run with chips of a card: each still shows its fill.
- [ ] **Jira (dark + light):** hover a List row (a fill) and its fold chevron (a fill one step above the row's), and a Kanban issue card (border light).
- [ ] **Board and Jira look changes (spec 5.2, not bugs):** the Jira List row now hovers with `theme.hover` (it used `row_hover`).
  The cards keep their border-light hover and gain a press dim.
  Pressing a nested chip (a card's Edit, Undo, Changes, Merge back or Run with chip, the fold chevron) dims its card or row.
- [ ] **Files (dark + light):** hover a file tree row: a fill and a pointer.
  The row at the cursor and the opened row show a pointer and no fill, and a click on either still opens it.
  Hover the "Search files..." box and the Ignored chip: a fill.
  Turn Ignored on: it shows the selected fill and a pointer.
- [ ] **Docs (dark + light):** hover a doc list row, the inactive Preview / Source / Split segment, and a block in Preview: each shows a fill.
  The active segment shows no pointer and no fill.
  Click a block, Shift+click another: both lines are picked as before.
  Hover a source line in Docs Source: a fill; click and Shift+click still pick.
- [ ] **Preview extras (dark + light):** hover the Copy chip of a code block and the Expand chip of a diagram: each shows a fill on its block.
  In the Files preview hover a task checkbox: a fill around the box, and a ticked box keeps its accent fill.
  Click ticks the source.
- [ ] **Comments and split grip (dark + light):** hover a comment thread header with lines: a fill, and a click picks them.
  Hover a thread header without lines: no pointer.
  Hover the Markdown split grip: the tint shows; drag and double-click still work.
- [ ] **Files and Docs look changes (spec 5.2, not bugs):** the file row, doc row, doc block and source line now hover with `theme.hover` (they used `card` or `surface_raised`).
  The Ignored chip, the search box and the mode segment turn their label to full text on hover.
  The row at the cursor, the opened file, a picked doc block or source line and the Ignored chip while on no longer dim while pressed.
- [ ] **Git rows (dark + light):** hover an unpicked changed file row, a History commit row and a group header: a fill and a pointer.
  The picked row keeps its fill and a pointer, and a click on it still selects.
  Hover a Hint row ("nothing staged") and a commit Note row: no pointer, no hover.
- [ ] **Git row actions (dark + light):** on a hovered file row hover the stage icon, the "viewed" check box and "Stage all" on a group header: each shows its own fill, one step above the row's.
  Click the stage icon: the file moves and the row under it was not selected by the click.
  Press and hold the stage icon or the viewed box: it dims and so does its file row (intended).
- [ ] **Git Fetch (dark + light):** while a Fetch runs the icon shows no pointer and no hover.
  While a Push runs the Fetch icon is faded with no pointer and no hover.
  Idle, it hovers and fetches.
- [ ] **Git chips and tabs (dark + light):** hover an inactive "Showing" chip, a Repo tab (text turns full color, with an underline) and the Ask dialog's agent chips (they share `chip_row`).
  The active chip and tab show no look and no pointer.
- [ ] **Git diff pick (dark + light):** hover a diff line: the border preview shows.
  Mouse down and Shift+mouse down still pick a range.
- [ ] **Git look changes (spec 5.2, not bugs):** the "Showing" and agent chips now hover with `theme.hover` (they used `surface`) and their label turns to full text.
  The Repo tab now underlines on hover as well.
  The picked file and commit rows no longer dim while pressed.
  The stage icon is a `row_action` (a smaller hit area than the old square button).
- [ ] **Row dialogs (dark + light):** open Broadcast and hover a row: a fill and a pointer.
  While a send is running its rows fade and do nothing.
  Open the send dialog and hover an unpicked session row: a fill, and no faint outline around it.
  The picked row keeps its fill and a pointer, and a click on it still acts.
  While a send runs every row, the picked one too, fades and shows no pointer.
- [ ] **Task dialog (dark + light):** hover an unselected agent chip: a fill.
  The selected chip keeps its accent border and a pointer.
  Open a task with a locked worktree choice: its row is faded with no hover and no pointer.
  Unlocked, it hovers.
- [ ] **Ports (dark + light):** hover a port row with a session: a fill, and a click goes to it.
  Hover a row without a session: no pointer, no fade.
  Hover the stop square: a fill one step above the row's, and the square stays red.
  Press and hold the stop square: it dims and so does its port row (intended); the click only asks to stop.
- [ ] **Dialog look changes (spec 5.2, not bugs):** the Broadcast, send, ports and worktree rows now hover with `theme.hover` (they used `surface_raised` or `hover`).
  The agent chip label turns to full text on hover.
  The picked send row and the selected agent chip no longer dim while pressed.
  The send rows lost their faint 1 px outline.
  A locked worktree row and every send row while sending now fade.
- [ ] **Buttons in dialogs (dark + light):** open Discard changes (Git), Remove worktree and an Undo dialog: the red buttons still show their red text, and the focus ring still shows with Tab.
- [ ] **Intended look changes (dark + light):** these are spec 5.2 changes, not bugs: the picker, history and turns rows now hover with `theme.hover` (they used `surface_raised`).
  The thread links and the queue X turn their text to full color on hover.
  The picked picker row and the selected history row no longer dim while pressed.
  The pick-list rows lost their faint 1 px outline.
- [ ] **Thread (dark + light):** hover "Earlier turns: Open transcript" and a "+N tool calls" line.
  Each underlines and turns to full text color.
- [ ] **Pickers (dark + light):** open the prompt picker and the slash picker and hover an unpicked row.
  It shows a fill and a pointer, and no faint outline around any row.
  The keyboard-picked row keeps its ring and fill, and a click on it still picks.
- [ ] **Queue and history (dark + light):** queue a second message while an agent works and hover its X.
  It shows a fill, and clicking it does not dim or select the panel.
  Open History and the turns dialog and hover an unselected row: a fill and a pointer.
  The selected row keeps a pointer and no fill change.
  In the turns dialog press and hold Restore or Diff on a row: the button dims and so does its row (intended; the click acts as before).
- [ ] **Inspector (dark + light):** with the right panel open hover its title bar toggle.
  The hover is visible against the open fill.
- [ ] **Run (dark + light):** hover the title bar Run pill idle: a fill, and the label turns to full text.
  Hover it while something runs: it keeps its green fill, and the label underlines and brightens.
  A click opens the menu.
  In Run setup hover a folded command card, the dashed "+ Add command" row and the two checkboxes: each shows a fill.
  Open the folder picker and hover an unpicked entry: a fill.
  The entry at the cursor keeps its fill and a pointer.
- [ ] **Prompts (dark + light):** hover an unopened prompt row: a fill.
  The open prompt keeps its fill and a pointer.
- [ ] **Settings and palette (dark + light):** hover a left nav tab: a fill.
  The open tab keeps its fill and a pointer.
  Hover a Settings row that is not focused (a fill) and click a read-only one: the keyboard focus moves to it, as before.
  The focused row keeps its fill and a pointer.
  Open the command palette and hover a scope pill that is not current: a fill, and the label turns to full text.
  The current pill (accent outline) shows a pointer and no fill.
  A click on a pill still switches the scope.
- [ ] **Run, prompts and Settings look changes (spec 5.2, not bugs):** the idle Run pill label turns to full text on hover and the live pill underlines.
  The setup checkboxes, the folder picker and the prompts rows now hover with `theme.hover` (they used `surface_raised`).
  The entry at the cursor, the open prompt and the focused Settings row no longer dim while pressed.
  The current scope pill no longer hovers.
- [ ] **Files preview checklist (dark + light):** open a Markdown file with a task list (`- [ ]` and `- [x]`) in the Files preview.
  Items that can be picked (hover shows a fill) and items that cannot (no fill) line up the same: box, text and indent do not shift between the two.

### To verify - 2026-11-21 Scoped palette and protocol 54 (plan docs/superpowers/plans/2026-11-21-polish-p2-palette.md)

- [ ] **Scopes (dark + light):** `Ctrl+Shift+P` shows the search field on top (search icon, `esc` key cap) and seven scope pills below it, the current one with an accent outline and no fill; Tab / Shift+Tab walk them and wrap; a click on a pill switches; the placeholder changes with the scope; the footer reads "↑↓ navigate · ↵ run · Tab next scope" on the left and "esc close" on the right; the panel is the glass panel of Plan P1.
- [ ] **Palette stays put:** switch scopes All -> Commands -> Branches and check the top of the palette does not move when the list gets shorter or taller.
- [ ] **All:** an empty query lists sessions (a session that needs input first) and the commands run lately; a query lists sections with at most five rows and "+N more ›", which switches to that scope; Search never has a section; Files, Branches and Commits appear only once they have rows, All never shows "Loading" or an error line (those are in the scope's own tab).
- [ ] **Files:** `Ctrl+Shift+O` opens on Files, empty query lists files at once, typing fast shows only the last answer, matched letters are accent colored, Enter opens the file in the Editor view; in a task worktree it searches the worktree. (superseded by ADR 0108: there is no Editor view; the file opens as a file pane, tab or split, see the Tern panes section).
- [ ] **Search:** `Ctrl+Alt+Shift+F` opens on Search; one character shows "Type 2 characters to search the files."; `(` or `a.c` is searched as text; each hit shows the line with the match colored and `path:line` muted; Enter opens the file with the caret on that line; a repository with many hits stops at 200.
- [ ] **Branches:** newest first, `current` marked, a remote branch without a local one listed as `origin/x`; Enter on a clean repository switches at once with a toast "Switched to ..."; with changed files, or a live agent in that folder, a question comes first and says which; a refusal by git shows git's own message in a toast.
- [ ] **Commits:** 500 commits found by message or hash; Enter opens the Git panel on History with that commit expanded, also a commit older than the 50 the History lists by default; leaving History puts the default back.
- [ ] **`@` in a composer and in the New task prompt:** the palette opens on Files with no tabs and the title "Insert file", Enter types the path (the `composer.file_ref` form), Esc types the `@`; the New task dialog stays open under it.
- [ ] **No workspace:** Files, Search, Branches and Commits say "Open a workspace to search it."; with the daemon stopped they show its error, not "Loading…" forever.
- [ ] **Theme picker (`Ctrl+Alt+J`):** no tabs, still previews on Up / Down and restores on Esc; its rows keep the muted "Dark" / "Light" text.
- [ ] **Detached window:** `Ctrl+Shift+P` there lists what acts in that window; a picked file, search hit, branch or commit is run in the main window (it comes to the front, on the palette's workspace).
- [ ] **Detached window closed under the `@` palette:** close a detached window while its `@` palette is open; check whether `@` is typed anywhere (decide if that is acceptable).
- [ ] **`/` and prompt pickers:** their lists keep the old height (`PICKER_LIST_HEIGHT`, 360 px); only the palette list is 480 px.

### To verify - 2026-11-21 Polish P1: glass panels, pressable widgets, Settings

- [ ] **Look (dark + light, then Mkrew Light and one palette theme):** open Settings (Ctrl+,), the Ask AI dialog (palette), a Git discard confirm and the in-app confirm prompt; each is a translucent panel with a thin light border, a faint accent tint at the top and a soft shadow; the text stays easy to read over a bright pane and over a dark pane behind it.
  (Automatic screenshots were not captured; none saved under `docs/screenshots/2026-11-21-polish-*`.)
- [ ] **Settings:** the navigation lists App, Integrations and Input; typing in the search box lists settings of every page with `Page › Group`; Esc clears the query, Esc again closes; a query with no match shows "No setting matches" and "Clear search (Esc)"; switches, segmented choices and the font and theme dropdowns react to hover and press; the footer shows the version and both file links.
- [ ] **Settings, keyboard:** Tab to the `settings.toml` link, press Ctrl+F, type; the text lands in the search box.
- [ ] **Dialog fade (dark + light):** a dialog fades in and settles without a visible jump.
- [ ] **Read-only settings.toml:** the Settings Choice controls of a read-only `settings.toml` do not hover.
- [ ] **Narrow window:** make the window as small as it goes; Settings stays inside it (width and height are capped).
- [ ] **Reduced motion (Windows):** turn "Animation effects" off in Windows Settings and come back to Mkrew (activating the window rereads it); panels appear at once with no fade.
  Turn it on again; panels fade in.
- [ ] **Broken settings.toml:** with a file that does not parse, the switches and dropdowns look faded and do nothing.

### To verify - 2026-11-14 Git commit box footer on two rows

- [ ] **Look (dark + light):** under the commit message, `Nothing staged` (or `N staged`) sits left and `0 / 72` right on one line; ✦ Generate and the Commit button sit right-aligned on the next line.
  Drag the right panel to its narrowest (240 px): nothing overflows; the Commit button moves under Generate if they no longer fit side by side.

### To verify - 2026-11-14 Repositories dropdown on the title bar branch chip

- [ ] **Look (dark + light):** in a workspace with 2+ repositories the chip reads `⎇ N repos` with a small ▾.
  A click opens a "Repositories" dropdown under it: one row per repository, its name, its branch as a muted second line, and `Clean` / `1 change` / `N changes` on the right.
- [ ] **Open:** clicking a row (or ↓ then Enter) shows that repository in the Git tab and the diff; Esc or a click outside closes the dropdown.
- [ ] **One repository:** the chip reads `⎇ master` without ▾ and a click still opens the Git tab directly.

### To verify - 2026-11-10 Detached windows for terminal tabs (ADR 0096)

- [ ] **Tear off (dark + light):** drag a tab with a split out of the main window: a window opens at the pointer with the same size; both panes keep their scrollback and take keys.
- [ ] **Between windows:** drag the chip onto the main strip between two tabs (the accent line shows there while dragging), onto another detached window, and reorder inside a detached strip.
- [ ] **Keys stay home:** in a detached window, Ctrl+Shift+W, Alt+Shift+=, Ctrl+Shift+M, Alt+arrows, F2 act on that window's tab; the main window's tabs do not change.
- [ ] **Menus and palette:** right-click a detached chip: Move to main window, Move to new window, Move to window N; Ctrl+Shift+P there lists only the tab and pane commands.
- [ ] **Move all back:** the title bar button returns every tab in strip order and closes the window.
- [ ] **Close:** ✕ with a running agent asks once; Cancel keeps all; Close removes the tabs and the window.
- [ ] **Restart:** quit with two detached windows (one maximized on the second display) and start again: both come back; unplug the second display first: the window opens on the primary display.
- [ ] **Tray:** with close to tray on, ✕ on the main window hides every window; tray Open brings them all back.
- [ ] **Reconnect:** `mk daemon stop` then start: the detached window shows the banner, then its tab again.
- [ ] **Links:** Ctrl+click a file path in a detached pane: the main window comes forward with the file in the Editor.
- [ ] **Panes in the right window:** with a detached window focused, zoom or Alt+arrow there: main-window panes keep working (typing, Ctrl+click links) and no pane appears in the wrong window.

### To verify - 2026-11-04 Prompts page in Settings (spec 2026-11-04 part C)

- [ ] **Look (dark + light):** Ctrl+, then Prompts (between Keyboard and Machines).
  The prompt list is 200 px wide on the left: a **New prompt** button, then one row per prompt with its title and, when different, its name in muted text.
  The open prompt has the raised fill; with the keyboard on the list it also has a ring.
  The editor on the right shows Name, a 240 px prompt box that scrolls, the variables hint, and Save, Delete, Open folder; Save is disabled until something changes; Delete is disabled for a new prompt.
  Nothing is clipped at the dialog's 760 px width.
- [ ] **Empty state (dark + light):** delete every prompt; the page says "No prompts yet." with a filled **New prompt** button and "Pick a prompt to edit it, or start a new one." on the right.
- [ ] **Errors (dark + light):** type `con` or `a/b` or an existing name in another case, then Save: the reason shows in red under the Name field and the page stays open with your text.
  Make the folder read-only or lock a file, then Save: the error shows at the top of the page.
  Put a non-UTF-8 file in the folder: it shows with a red ✕ and its error in its own row.
- [ ] **Keyboard only:** Tab goes tab list, prompt list, Name, text, then New prompt / Save / Delete / Open folder with the focus ring.
  ↑ / ↓ on the list open the neighbour; Enter on the list goes to Name; Enter in Name goes to the text; Ctrl+N starts a new prompt; Ctrl+S and Ctrl+Enter save, also with a button focused.
  With a file open in the Editor behind Settings, Ctrl+S saves the prompt and not the file.
- [ ] **Unsaved changes:** edit the text, then click or press ↓ on another prompt, or Ctrl+N, or Esc: "Save changes to …?" appears with Save, Don't save and Cancel.
  Save writes and continues, Don't save drops the edit and continues, Cancel (or Esc) stays.
  Switching to another Settings page and back keeps the edit.
  Closing the window, tray Quit or an update restart with an unsaved prompt draft asks the same question.
  Starting that question from another Settings tab shows the Prompts tab first.
- [ ] **Rename (Windows):** rename `review` to `Review`: it works, the list shows `Review`, no "exists already" message.
  Rename to the name of another prompt in any case: refused under the field.
  Rename and edit the text in one Save: both are kept.
- [ ] **Delete:** Delete asks "Delete “name”?" with Delete and Cancel; Delete removes the file and the list drops it.
- [ ] **Open folder and re-read:** Open folder opens the prompts folder in Zed; edit a prompt there, switch to another Settings page and back (or reopen Settings): the page shows the new text and the new file.
- [ ] **Entry points:** the palette lists "Global: Manage prompts…" (also in a machine window, where the page says the prompts are on this computer).
  The prompt picker (composer Prompts, or palette "Insert prompt…") ends with a "Manage prompts…" row: ↓ from the last prompt reaches it, Enter opens Settings → Prompts.
  New task → "From prompt…" → Manage prompts… opens Settings over the dialog; Esc closes Settings and the dialog keeps its text and the keyboard.
  While Settings is open over the dialog, typing and Tab go to Settings and not to the New task fields.

### To verify - 2026-11-04 `/` command picker in the prompt boxes (ADR 0094)

- [ ] **Install the new build and restart the daemon** (protocol 52; the daemon reads the lists).
- [ ] **Look (dark + light):** on a Claude pane open the composer (Ctrl+Shift+Enter) and type `/`.
  The picker has the same frame as the prompt picker: a filter field, rows with `/name` in the mono font, the argument hint and the description in muted text (one line, cut with an ellipsis), a chip on the right (`built-in`, `project`, `user`, `managed`, `plugin: x`, `profile`), the pick ringed, hover on the others.
  The footer shows the keys and, for Claude, "MCP prompts are not listed; type /mcp__server__prompt".
  Matched letters turn accent colored while you type.
  The omp `skill:` group row has no source chip (it stands for many skills, not one source).
- [ ] **Long text:** a plugin with a very long name and a command with a long argument hint shrink with an ellipsis.
  The chip stays inside the panel and is never pushed out or clipped.
- [ ] **Reopen:** close the picker and type `/` again; the cached rows and the footer show at once, with no empty flash.
- [ ] **Claude order and descriptions vs the TUI:** open `claude` in a plain terminal pane and type `/`, then compare with the composer's picker for the same workspace.
  Names and order should match for the first screen of rows; tell which row is the first that differs.
  Descriptions here are condensed docs text, not the TUI's own, so only judge that they say the same thing.
  The built-in table is pinned to Claude Code 2.1.312; a newer `claude` may add or drop rows.
  Do the same for Codex, omp (the `skill:` row, then `skill:` expands the skills) and Copilot.
- [ ] **Keys:** ↑ ↓ move; Enter and Tab type `/name ` with the caret after the space; Esc types `/` and what you typed after it (`/re` stays `/re`).
  `/` after a word or inside a path (`src/`) types a plain `/`.
- [ ] **`@` change:** `@` opens the file picker only at a line start or after whitespace.
  `a@b.com` types a plain `@` and stays text.
  This is a change: `@` used to open the file picker anywhere.
- [ ] **New task:** Board, New task, click Prompt, type `/`: the commands of the workspace's default agent.
  Pick another agent with the Agent chips before you open the picker; the list follows the agent picked before opening.
  Edit a task that has a worktree: a command file that exists only in its worktree is listed.
- [ ] **Empty states:** a profile with `command = "aider"` and no `cli` shows "Mkrew doesn't know which CLI this agent runs. Set `cli` in its profile." and Open profile opens its file in Zed.
  Enter on that note also opens the profile (the button shows "(Enter)").
  `no-such` typed in the filter shows the no-match sentence.
  To see the error line, keep the daemon running and rename `<config>/agents/<id>.toml` of that session's agent (for example `claude.toml`) to another name; the daemon then answers "agent profile <id> not found" to `slash.list`.
  Restart Mkrew first so no list is cached for that agent (a cached list seeds the picker).
  Type `/` in that session's composer: the picker shows the error and "Try again (Enter)".
  With cached rows the rows stay beside the error line and the button reads "Try again" without "(Enter)"; click it, because Enter types the picked row.
  Rename the file back and press Enter: the rows appear.
  With the daemon stopped, `/` just types a plain `/` (no picker opens).
  Tab never runs either action: it only types what the picker would type, or nothing when there are no rows.
  An unreadable command file adds "1 file could not be read" with its name in the tooltip.
- [ ] **Remote machine window (ADR 0089):** the list is the remote computer's (its `~/.claude/commands`, its project folder); Open profile says it works on this computer only.
- [ ] **Decision (default taken):** when no agent can be told (New task with no agent picked and no workspace default), `/` types a plain `/` and opens no picker.
  Want a picker of every agent's commands there instead?

### To verify - 2026-11-03 A restart drops the panes it cannot bring back (ADR 0093)

- [ ] **Install the new build and restart the daemon** (no protocol change).
- [ ] **Reboot (dark + light):** with a workspace showing a shell tab, a Run command, a pinned tab with a shell and a resumable Claude pane, reboot the PC (or `mk daemon stop` and reopen Mkrew).
  The shell tab is gone, the pinned tab stays and is empty, the Claude pane is back in place; no tab shows a red dot over "✕ Session exited."; the RUN row shows the command as stopped (gray), not red; the TERMINAL group has no old shell.
  A workspace whose only tab held shells opens on a fresh empty "Terminal" tab.
- [ ] **History:** the old shells and run commands are no longer listed; an agent that could not resume still is, with Resume.

### To verify - 2026-11-03 Markdown Split view and interactive preview (ADR 0092)

- [ ] **Look (dark + light):** open a `.md` file in the Editor; the header switch shows three icons (eye, columns, code) with tooltips `Preview` / `Split` / `Source` and their keys.
  Split shows the editor left and the page right with a faint 1 px divider; hovering the divider tints a 6 px strip and shows the resize cursor.
  The agent ran Split in dark and light on Windows (screenshots checked: resize to 27 % saved `md_split = 27`, scroll sync, link click, task tick, Copy); the look of the icons next to a long file name and the other themes is yours to check.
- [ ] **Resize:** drag the divider; both sides follow the pointer and stop at 20 % / 80 %.
  Double-click it: back to half and half. Restart the app: the share stays (`[ui] md_split`).
- [ ] **Live:** type in the editor; the page updates within a moment and keeps its place; typing fast in a long file (e.g. `docs/SPEC.md`) stays smooth.
- [ ] **Scroll sync:** scroll the editor; the page follows (the block at the editor's top goes to the page's top).
  Scroll the page alone: the editor stays. Click a block in the page: the editor's caret moves to that block's first line, scrolling only when it was off screen, and the page does not jump.
- [ ] **Keys:** Ctrl+Alt+V toggles Split ↔ Source; Ctrl+Shift+V toggles Preview ↔ Source (Split → Preview). In the page, drag-select then Ctrl+C copies; Ctrl+S still saves. The palette lists "Editor: Toggle split source | preview".
  Check Ctrl+Alt+V types nothing on your keyboard layout (AltGr); rebind `toggle_file_split` in `keymap.toml` if it does.
- [ ] **Last mode:** switch a file to Split, open another `.md`: it opens in Split. Restart: still Split (`[ui] md_mode`, also on Settings → Appearance).
- [ ] **Links:** in Preview, Split and Docs: a `https://` link opens the browser; `[x](#some-heading)` scrolls to it (try a Vietnamese heading); `[spec](../SPEC.md)` and `[main](/crates/mkrew-ui/src/main.rs#L10)` open in the Editor; `[x](javascript:alert(1))` only shows a toast. The pointer is a hand over links.
- [ ] **Task boxes:** click `[ ]` in Preview or Split: it ticks, the tab shows ● unsaved, Ctrl+Z unticks; the caret does not move. Docs' task boxes are not clickable.
- [ ] **Alerts and front matter:** `> [!NOTE]`, `[!TIP]`, `[!IMPORTANT]`, `[!WARNING]`, `[!CAUTION]` each show a colored bar plus icon and title (blue, green, purple, amber, red) and read well in both themes; a `---` YAML block at the top shows as a bordered `key value` card.
- [ ] **Copy code:** hover a code block: "Copy" appears at its top-right (in the Files preview left of ✎, never overlapping it, also on a one-line block); a click copies the code and toasts "Copied".

### To verify - 2026-11-03 Run menu: one row per command with its own buttons

- [ ] **Look (dark + light):** the Run ▾ menu is 280 px wide (was 240).
  Each command is one row: dot, name, ports (or `exited` / `stopped`), then a red ■ while it runs or a gray ▶ otherwise; hovering a running row also shows ↻ before ■.
  There is no separate `Stop <name>` row any more.
- [ ] **Buttons:** ■ stops that command, ▶ starts it, ↻ restarts it; the menu stays open and the row updates.
  A click on the row itself (or ↓ then Enter) stops a running command or starts a stopped one, and closes the menu.

### To verify - 2026-11-04 Task dialog attachments (ADR 0095)

- [ ] **Install the new build and restart the daemon** (protocol 53; a window from before it shows a version mismatch).
- [ ] **Composer and pane paste still work:** Ctrl+V of an image in an agent pane and in its composer types a path under `attachments\<session id>\`.
- [ ] **Backlog keeps the screenshot:** the file from the New task check in the 2026-11-02 section below is still there after a daemon restart (the hourly check runs at start); it is deleted only when it is older than 7 days, no task that is not done names it, and no task done within the last 7 days names it (covered by the daemon tests; no wait needed).
- [ ] **OS file drop (dark + light):** Board → New task; drag a file from Explorer over the Prompt box: it shows the accent ring (border plus a faint tint, also while the box is focused); let go: the absolute path (quoted if it has a space) is typed at the end of the prompt, no Enter, the caret stays in the prompt.
  Drag two files: both paths, one space apart.
  Move the drag out of the box without dropping: the ring goes away.
  Drop on the Title, the buttons or beside the dialog: nothing is typed.
  With the `@` picker (or the prompt or `/` picker) open over New task, a drop types nothing and no ring shows.
- [ ] **Drop in a machine window:** the same drop on a machine window's New task shows "These files are on this computer; <machine> cannot read them." and types nothing.
  Paste of an image there works (it is uploaded as bytes).
- [ ] **While busy:** drop a file while ✦ Improve runs: the path is added after the rewritten text.
  While "Saving…": nothing is typed and no ring shows.
- [ ] **File tree rows (known limit):** OS file drops onto the New task Prompt box type their paths like a pane drop; file-tree drags cannot start while the dialog's modal shade covers the tree (ADR 0095).
- [ ] **Panes unchanged:** drop a file and a tree row on an agent pane and on a shell pane with no dialog open: same text and the same ring as before.
  With the dialog open, a drag over the dimmed pane behind it types nothing.

### To verify - 2026-11-02 Task dialog prompt works like the composer

- [ ] **@ file (dark + light):** Board → New task → click the Prompt field, type `@`. The "Insert file" picker opens over the dialog; Enter types `@path` into the prompt and the caret is back in the prompt; Esc types a plain `@`. `@` in the Title types an `@`.
- [ ] **✦ Improve (dark + light):** with a prompt typed, "Improve" (next to "From prompt…") greys the prompt, the line under it says "✦ Improving the prompt…", typing waits; the answer replaces the prompt. A failure keeps the text and shows "Cannot improve the prompt: …". Ctrl+Enter while it waits says "Wait for the improved prompt." Empty prompt: "Improve" is disabled.
- [ ] **Keyboard:** Improve and From prompt… are reached with Tab / Shift+Tab and show the focus ring; Enter on Improve starts it. The agent list still loads when `@` is typed right after the dialog opens.
- [ ] **Image paste (dark + light):** copy a screenshot, Board → New task, click the Prompt field, Ctrl+V.
  The path `...\attachments\projects\<workspace id>\<id>.png` is typed into the prompt and the caret stays in the prompt; the file exists.
  Ctrl+V in the Title field does nothing for an image; Ctrl+V of text still pastes text in both fields.
  Edit an existing task and paste: same result.
  With the dialog's agent set to a real agent, create the task and run it: the agent can read the image.
  (Replaces the earlier decision "image paste does nothing", ADR 0095.)

### To verify - 2026-11-02 All workspaces board (ADR 0090)

Built overnight without your answers; the agent's defaults are below.
Say so if one is wrong.

- [ ] **Defaults chosen:** one switch `This workspace | All workspaces` on the Board header (not a separate global view); one set of five columns with cards grouped by workspace in sidebar order (not one row per workspace); each card names its workspace; New task adds to the active workspace (tooltip names it); the choice is saved as `[ui] board_all_workspaces` (also on Settings → General).
- [ ] **Look (dark + light):** the agent's screenshots are `docs/screenshots/2026-11-02-all-workspaces-board-{dark,light}.png` (three workspaces, five Todo cards; the switch click, the saved setting and ↓ across workspaces were checked in that run).
  Still to check: the header row and its switch next to the Tasks / Jira switch when Jira is set up, and cards in the other columns.
- [ ] **Card actions on another workspace's card:** click a running card of another workspace: Mkrew switches to that workspace and shows its pane; Show Board (Ctrl+Shift+2) comes back to the All workspaces board. Changes on a Review card of another workspace opens that workspace's Git tab.
- [ ] **Drag:** drag a card to another column and within its own workspace's cards; drop it right before a card of another workspace: it lands after its own workspace's last card in that column.
- [ ] **Keys:** arrows walk the cards across workspaces, Ctrl+Enter runs a selected Todo card of another workspace, `a` approves a Review card, Shift+F10 opens its menu; the palette's "Board: Toggle This workspace / All workspaces" flips the switch; the choice survives a restart.

### To verify - 2026-11-01 Ports dialog

- [ ] **Restart the daemon first** (protocol 51).
- [ ] **Look (dark + light):** `Ports: Show…` opens a 640 px dialog; groups by workspace in sidebar order, `OUTSIDE MKREW` last; each row `:port`, `main` / `⎇ branch`, source, muted `pid N`, a red ■ on the right; a long source truncates.
- [ ] **Run menu:** `All ports…` is the last row, under `Run setup…`, with the server icon.
- [ ] **Stop a run command:** ■ stops it at once; the Run pill updates and the row goes within 2 s.
- [ ] **Stop a shell pane server:** start a dev server in a shell pane, open Ports, ■ asks in the footer; Enter does nothing, Tab to Stop then Enter stops it; the pane stays at its prompt.
- [ ] **Outside Mkrew:** a server started in a plain terminal outside every workspace shows under `OUTSIDE MKREW`; started inside a workspace folder it shows under that workspace with no pane (a click does nothing).
- [ ] **Worktree:** a task worktree's dev server shows `⎇ <branch>` and a click opens its pane.
- [ ] **Keyboard:** `↑` / `↓` select, Enter opens the pane, Delete asks, Esc cancels the question, then closes.
- [ ] **Focus after a button:** after Tab to Stop / Cancel then Enter, Esc and ↑ / ↓ still work.

### To verify - 2026-10-31 Wider Run setup dialog

- [ ] **Look (dark + light):** Run setup is 760 px wide (was 520), the command list grows to 560 px before it scrolls, and a folded card shows up to 240 px of its name and folder.
  The folder / env file picker has the same width.
  In a short window the dialog shrinks to fit (footer with Save stays visible) and the card list scrolls.

### To verify - 2026-10-29 Work on another computer (ADR 0089)

- [ ] **mk proxy over real ssh:** from this computer run `ssh <host> mk proxy` with no daemon running there; the terminal shows binary noise, no "daemon started" text; Ctrl+C ends it; on the other computer `mk daemon status` still shows the daemon running (Windows host and Ubuntu host).
- [ ] **Daemon outlives the SSH session:** after the step above, log out of every SSH session to the other computer; `mk daemon status` there still runs (Windows: the daemon left the sshd job; Ubuntu/macOS: `setsid`).
- [ ] **Machine window:** `mkrew --machine "<name>"` opens "Mkrew - <name>" with the server chip (dot + tooltip state); with the other computer reachable it shows its workspaces and agents run there; with it offline: "Cannot reach <name>." + ssh's reason + hint + countdown + Try now; with an older Mkrew there: the version message and no retry; no tray icon for it; closing it ends it (no close to tray) and the agents keep running there; Phone access and update are absent.
  Check the chip and the status screen in dark and light.
- [ ] **Keep the screen while reconnecting:** with panes open, stop the daemon (this computer) or pull the network (machine window): the layout, sidebar and last frames stay, a banner reads "Connection to … lost. Next try in N s." (N is set per attempt, it does not tick) with the last reason under it and Try now (also after a version mismatch); typing and clicks do nothing; pressing Send/Save in an open dialog shows the toast "Not connected to …"; when the connection is back the same workspace shows and panes re-attach with their history; an open task dialog keeps its text and a Files tab with unsaved text is still there and saves.
  Check the banner in dark and light.
- [ ] **Launcher and Machines page:** with two machines in Settings → Machines, starting Mkrew opens this computer's window and both machine windows; the page shows each state (Connected / Reconnecting… / Not reachable: … / Window closed); Connect to a computer… refuses a host starting with "-" or holding a space and an existing name, with the message under the field; Connect opens the new window; Remove asks, closes that window and deletes the line; a broken machines.toml shows its error and line and the file is not rewritten; one tray icon only, listing the machines; tray Quit closes every window.
  Check the page in dark and light.
- [ ] **Machine window, local-only actions:** Add workspace and Link plan ask for a path on the other computer (a wrong path shows the daemon's error); Open in Zed / Explorer / Follow / Open transcript toast "Opens files on this computer only; <name> is another computer."; Ctrl+Click on a URL opens the browser, file paths are not links; dropping files toasts and types nothing; a pasted screenshot is typed as a path on the other computer; "Copy path" in Files joins with the other computer's separators (`/home/me/repo/src/a.rs`); Settings shows the "Retention, features and other daemon settings are <name>'s own ... Notifications from this window follow this computer's settings." line.
  In Add workspace Tab walks Folder, Repository URL and Clone into, then the buttons; Enter in the folder field adds, in the others it clones.
  Check the Add workspace dialog, the Link plan dialog and the Settings line in dark and light.
- [ ] **Machine window notifications:** an agent on the other computer that needs input shows a notification on this computer (once per 30 s per session, per this computer's [notify] settings); clicking it brings that machine's window to the session; the other computer still shows its own notification.
- [ ] **Viewed state per window:** finish a session on this computer and look at it (it leaves the Inbox); open a machine window and let it run a minute; the finished session on this computer is still "seen" after restarting Mkrew (this computer's `ui_viewed.json` is not pruned by the machine window, which keeps `ui_viewed-<key>.json`).
- [ ] **Quit, update and Remove ask about unsaved text:** edit a file in a machine window and leave it unsaved; tray Quit (or closing this computer's window on macOS/Ubuntu) leaves the machine window open on "Save changes to …?" and it exits by itself after you answer; Remove of that machine does the same; with the update button (an update is available) the installer waits until you answer, and after 10 s a toast says "Close the machine windows to install the update."
- [ ] **Drafts survive a reconnect:** in a machine window (or this computer's window with its daemon stopped and started) type a Docs comment, a commit message in Git and a card's follow-up text without sending; stop the daemon or pull the network, wait for "Next try in N s.", reconnect; the Docs comment and the commit message are still there in their view (the comment on its file) and the follow-up text is still on its card.

### To verify - 2026-10-30 Title bar 42 px, right panel tab row as a strip

- [ ] **Look (dark + light):** the title bar is a little lower (42 px at the default font, was 48); its controls still sit centered and the menus open just under it.
  The right panel's `Files │ Git` row has the same height, surface and bottom divider as the sidebar filter row, so the two lines meet in one straight line (superseded by ADR 0106: the terminal tabs moved into the title bar).

### To verify - 2026-10-28 Session tab behind `[features] session`

- [ ] **Right panel (dark + light):** with no `[features] session`, the tabs read `Files │ Git` and split the width evenly.
  A `settings.toml` with `[ui] right_panel = "session"` opens on Files.
  Set `[features] session = true`: the Session tab is back, live, without a restart.

### To verify - 2026-10-28 perf (plan docs/superpowers/plans/2026-10-28-perf-redraw-terminal.md)

- [ ] **Check the working dot visually (dark/light) (A1, N1, ADR 0086):** start 2 agents that work for a minute or more. In the sidebar session row, the workspace `● 2 working` pill, the tab dot, the pane pill, the Board cards and the inspector, a working agent shows one steady indigo dot (nothing pulses or steps) next to `working · 12s`; the text still counts seconds, then minutes. Needs input is an amber `?`, done a green `✓`, exited a red `✕`, idle a gray `○` (a hollow gray ring on the tab). The five colors are told apart at a glance in dark and in light, and the dot is readable on the selected row and on the workspace pill. The sidebar slot's dot is now 6 px (it was 4 px): it must not touch the agent chip.
- [ ] **Loading marks keep moving:** a pane being started shows `Starting agent` with three dots taking turns; a voice transcription shows the dots and `Transcribing`; a Jira fetch shows the dots. Recording shows a steady amber dot, the waveform and the ring still breathe.
- [ ] **CPU (A1, N1):** with 2-3 agents `working` and the window visible, `mkrew-ui` CPU in Task Manager over one minute is lower than before this task (before: the dots 2 renders per second plus the 12 fps pulse).
- [ ] **Events only redraw what is shown (Task 2):** 2 workspaces, an agent in each, right panel on the Session tab (`[features] session` on) for workspace A's focused agent, full sidebar.
  - Let workspace B's agent finish turns: A's panes, `ctx` and the Session tab do not flicker, and still update at once when A's own agent ends a turn (tokens and `ctx` change).
  - Open the Board: a card's token total updates live when its agent ends a turn. Switch to Files, let the agent end another turn, come back to Board: the total is current.
  - Link a plan (`.md` checklist) to the focused agent: the Plan card and the selected sidebar row's bar update while you tick items; switch the panel to Files, tick more, switch back to Session: current.
  - Start a run command that prints a port: the title bar Run pill shows `:PORT` in every view (also Editor); the full sidebar's RUN group of the other expanded workspace shows its ports too.
  - Queue a send to a busy agent (`⧗ 1 queued` in the pane's floating badge), then split so the pane is hidden in another tab: switch back, the count is current.
  - Git tab: Generate a commit message while on the Git tab: the text appears without touching the mouse. Diff view: an agent reply to a diff comment shows up at once.
  - The footer `N need you` count, the sidebar dots and the OS notifications still follow every agent, also with the window on another workspace, on the Editor and with the compact rail. Focus a `done` pane: it leaves the count at once.
- [ ] **CPU (Task 2):** Task Manager > Details > `mkrew.exe`, 3 agents in `working` (long tasks), window visible on Terminals, read CPU over 60 s. Before: build of the commit before this plan (copy its `target\release\mkrew.exe` aside first). After: this task's build. Before ___ % / after ___ % of one core. (The drop is the avoided renders from other sessions' and hidden panes' events; the 500 ms working-dot tick and output frames are other tasks.)
- [ ] **Restart the daemon first** (protocol 49). An old UI against the new daemon shows the "restart the daemon" message (expected); a running `mk web` must be restarted too.
- [ ] **Watchers stop with their view:** start the daemon with `MKREW_LOG=debug`. Add a second workspace B with no agent running. In B open the Files tab, then switch to workspace A: the log shows `watch released` and `stopped watching project files` for B. In B open the Git tab on a task worktree (worktree chooser), then hide the right panel: `watch released` with that task id. Open the panel again: Files / Git refresh, and an edit made outside the app shows (the Git list updates).
- [ ] **A live agent keeps its watcher:** leave a working agent in workspace B, switch to A: B's `watch released` is logged but `stopped watching` is not; B's file changes still count for its session (the Git list of B, shown again, lists them).
- [ ] **`git.changed` rate:** with one agent `working` and writing files all the time, the Git tab and the title bar git summary refresh about every 5 s (not every 2 s). Once the agent is idle, the next change shows within about 0.5 s. A commit or `git fetch` from outside still shows within about 0.5 s with no agent working. A background `git gc` (only `.git/objects`) changes nothing on screen.
- [ ] **Terminal path, screen scan (ADR 0088):** restart the daemon. With claude (patterns only) and a fake agent or a shell in the other two panes:
  - Ask claude something that needs approval: the pane shows `needs_input` and the notification fires within about half a second, also when the prompt is the last thing printed and the pane is in a background tab.
  - Answer it: the state goes back to `working`, then `idle` about 3 s after the output stops.
  - `mk send <id> "one"` and `mk send <id> "two"` while the agent works: both are typed one after the other, "two" only after the agent reacted to "one".
  - A run command that prints `Local: http://localhost:5173` shows `:5173` in the Run button, also when it prints that line and exits at once.
  - A claude turn that ends (hook `done`) and then sits at its prompt for a minute stays `done`/`idle`, it does not flip back to `working` by itself.
  - Task Manager: the daemon's CPU with three agents `working` is lower than before (note the numbers here).
- [ ] **Terminal scrollback 1,000 lines (ADR 0088):**
  - In a pwsh pane run `1..3000 | % { "line $_" }`, then Shift+PgUp until it stops: the oldest line is about `line 2000`-`2100`, and Ctrl+Shift+F finds `line 2900` but not `line 100`.
    Switch to another tab and back: the pane scrolls back the same amount, and nothing above the screen changed.
  - Open History (a finished session of more than 3,000 lines): the mouse wheel and Shift+PgUp go back far past 1,000 lines (up to 10,000), and Ctrl+Shift+F finds text from there.
  - With six panes flooding (the stress setup of T2.9) note the UI memory: it is well below the 10,000-line figure of that entry (about 100 MB for six full panes in the headless test process).
  - Phone page (`mk web`): scrolling back in the terminal still works past 1,000 lines.
- [ ] **History replay, no stall (ADR 0088):** in a pwsh pane run `1..60000 | % { "`e[32mline $_`e[0m" }` (a log of more than 1 MB), exit the session, open History and select it.
  The window keeps answering while it loads (move the mouse over the sidebar, press Esc and reopen), the "Older output is left out" note shows, the last line is `line 60000` in green, and after scrolling to the top the first line is a whole `line N` (no stray `[32m`, no `?` box at its start).
  Pick another session while one loads: only the last pick shows.
  A short session (a few KB) replays completely with no note. A full-screen TUI session (claude or omp) shows its last screen without garbage at the top.

### To verify - 2026-10-28 Alt+←/→ cross into the side panels

- [ ] **Edges:** two panes side by side, right panel open on Files.
  From the left pane Alt+← puts the keyboard in the sidebar filter (active row highlighted); Alt+→ there comes back to the pane.
  From the right pane Alt+→ gives the tree the keyboard (↑/↓ move its cursor); Alt+← there comes back to the pane.
  Same with the panel on Git (j / k act on the list), from the Board (Alt+← only) and from the Editor (the editor takes the keyboard back).
- [ ] **Hidden panels:** with the sidebar hidden or the right panel closed (or on its Session tab), Alt+← / Alt+→ at the edge do nothing; with the compact rail Alt+← widens it.
  Not run: needs a person at the keyboard.

### To verify - 2026-10-27 Keyboard wave 4: single actions (ADR 0085)

- Every check in this entry is done in both dark and light.
- [ ] **Alt+0 (dark + light):** from a terminal, then with the sidebar hidden, then with the compact rail: the sidebar shows (rail widens), the filter takes the keyboard, the active row is highlighted.
  Up / Down walk workspace and session rows, Left / Right fold / unfold, Enter opens, Alt+0 again returns to the pane.
  With text typed, Left / Right move the caret.
  Tab / Shift+Tab step All / Working / Needs you.
- [ ] **Board:** select a Review card, `A` moves it to Done (the Approve tooltip shows `A`).
  `A` typed in the card follow-up, in the task dialog and in the sidebar filter types an `a`.
  Ctrl+Shift+2 on the Board with Jira set up switches Tasks / Jira.
  On the Jira list ↑ / ↓ move a ring, ← / → fold a List row or move Kanban columns, Enter opens the issue.
  Typing in the Jira filter and keys fields is not stolen.
  After Show Board switches Jira to Tasks with a Jira field focused, `a` and the arrows act on the Board cards again without a click.
  Type a reply in the peek while the Board is shown: letters like a and e type into the reply and no card changes.
  Close a pane while its menu is open: the menu goes away and the keyboard returns to the pane.
- [ ] **Comments:** in Docs and in the Git diff F8 / Shift+F8 select the next / previous thread and scroll the doc and the margin to it.
  Ctrl+Alt+R opens its reply field (nothing on a resolved thread), Ctrl+Alt+Enter resolves / reopens.
  In a comment draft none of them act.
- [ ] **Keys stay in text fields:** F8, Ctrl+Alt+R and Ctrl+Alt+Enter do nothing while the Git commit box or a comment draft has the keyboard.
  `w` types a w in the Git filter and the commit box and does not toggle Wrap.
- [ ] **Tabs:** Ctrl+Shift+PgDn / PgUp move the active terminal tab and the active file tab one place.
  Nothing happens at the ends and never across the pinned border.
  A running agent pane is not disturbed.
- [ ] **Git and Files:** `W` toggles Wrap in the Git list; the Wrap tooltip shows `W`.
  Alt+Enter on a tree row opens a kept (non-italic) tab; in the editor it does not.
  The palette entry "Open file in a kept tab" is listed only while the tree is painted, and gives the tree the keyboard.
- [ ] **Tooltips:** hunk Stage shows `S` on the current hunk only, the Branch chip `Ctrl+Shift+4`, the workspace switcher `Alt+1 … Alt+9`, the card Approve `A` on the selected card.
- [ ] **Palette, keyed commands:** the palette lists approve card, next / previous / reply / resolve comment, move tab left / right, wrap, open kept and focus sidebar, each with its key, and each only in its state.
- [ ] **Palette, menus:** "Git: Switch repository" and "Git: Change base…" (only in Against base) open their menu anchored, with the keyboard on it after the palette closes.
- [ ] **Palette, other entries:** tab pin / close others / right, pane pin / reading width, set default shell opens the workspace menu on the shell list, workspace move up / down, agent stop / transcript / link / unlink / improve, run start / restart / stop per command, Jira all / mine, list / kanban, refresh, copy last error, dismiss notifications, History, install update.
  Each shows only in its state and does what the mouse control does.
- [ ] **Not automated:** all of the above is keyboard-only GPUI input.
  The agent could not send key events to the app (see the smoke note in the plan).
  Smoke: not run keyboard-only by the agent (reason: no keyboard automation allowed, it once typed into the user's browser); every line above stays unticked.
  Only the launch was checked (2026-10-27): verify.sh passes, the dev exe starts in a sandbox, connects to the sandbox daemon, and the log has no panic.
  The one ERROR line is the Windows DXGI debug-layer message (0x887A002D), unrelated to this wave.
  Dark and light both unseen.

### To verify - 2026-10-27 Keyboard wave 3: picking by keyboard (ADR 0085)

- Every check in this entry is done in both dark and light.
- [ ] **Pick lines in Docs (dark + light):** Docs → a `.md`, nothing picked.
  Shift+↓ picks the first block in view (Preview) or line (Source), highlighted like a click.
  More Shift+↓ grows, Shift+↑ shrinks, and the moved end scrolls into view.
  Esc clears; Ctrl+Alt+M opens the comment draft on it.
  Not run (2026-10-27 smoke): no keyboard automation allowed (it once typed into the browser); only the launch was checked (the app starts, connects to a sandbox daemon, no panic or error in the logs), dark and light both unseen.
- [ ] **Pick lines in the Git diff (dark + light, Unified + Split):** Git tab → a changed file with 2+ hunks → Diff view.
  `n` then Shift+↓ picks the first new-side line of that hunk.
  Shift+↓ grows across the gap into the next hunk and scrolls; the pick bar sits under the last line.
  Esc clears; Ctrl+Alt+M comments, Ctrl+Shift+L sends.
  Not run (2026-10-27 smoke): no key may be sent to the app; the sandbox had no changed file with 2+ hunks open, dark and light both unseen.
- [ ] **Text fields keep Shift+↑/↓:** in the Docs filter, a comment draft and the Git commit box (two lines typed), Shift+↑ / Shift+↓ select text and pick no lines.
  Not run (2026-10-27 smoke): needs a person at the keyboard.
- [ ] **Copy mode (dark + light):** a shell pane with a few screens of output: Alt+Shift+C shows a block cursor and a "Copy mode" floating badge with the key hints at the pane's top-right.
  `h j k l`, `w b e`, `0 $`, `g G`, PgUp / PgDn move the cursor.
  `v` / `V` select (selection color readable); a click-selection made before is gone.
  `y` copies (paste elsewhere to check) and leaves; Ctrl+Shift+C copies and stays in copy mode.
  Typing `x` in copy mode types nothing in the shell.
  While an agent keeps printing the view does not move, and leaving shows the live screen.
  Ctrl+Shift+F finds and moves the cursor; Ctrl+Shift+L sends the selection and ends copy mode.
  Esc with a selection drops it, Esc again leaves; Esc after a plain click (no selection) leaves at once.
  Not run (2026-10-27 smoke): no key may be sent to the app and no shell pane was driven.
- [ ] **Copy mode survives focus loss (dark + light):** in copy mode, click another pane and come back; the cursor and the chip are still there.
  Not run (2026-10-27 smoke): needs a person at the keyboard and a second pane.
- [ ] **Voice in copy mode (dark + light):** with a selection in copy mode, the voice key puts the spoken text on the clipboard and does not type into the shell.
  Not run (2026-10-27 smoke): needs a person at the keyboard and the microphone.
- [ ] **Link hints (dark + light):** a pane showing a URL, a file path of the workspace and a path that does not exist.
  Alt+Shift+O shows accent labels over the first two only.
  Typing a label opens the URL in the browser / the file in the Editor at its line.
  Esc, another key, a wheel scroll, a click or moving focus to another pane ends the hints, and held output shows.
  With 30+ links two-letter labels appear and narrow as you type.
  With none the tab bar says "No links on screen." and clears after 3 s.
  Not run (2026-10-27 smoke): no key may be sent to the app; the browser opening and the tab bar notice were not seen.
- [ ] **AltGr layouts:** on a layout where Alt+Shift+C / O type a character, rebind `copy_mode` / `link_hints` in Settings → Keyboard and check the new keys.
  Not run (2026-10-27 smoke): needs an AltGr layout and a person at the keyboard.

### To verify - 2026-10-27 Keyboard-only dialogs (ADR 0085, wave 2)

- Every check in this entry is done in both dark and light.
- [ ] **Focus ring (dark + light):** open the task dialog (palette: New task).
  Press Tab until each control has the keyboard: the title, the prompt, From prompt, every agent chip, Run in a worktree, Cancel, Create task, then the title again.
  Each control shows a 1 px ring in the text color; a mouse click on the same controls shows none.
  Shift+Tab goes the other way.
  Not run (2026-10-27 smoke): no keyboard automation allowed (it once typed into the browser); dark and light both unseen.
- [ ] **Chips:** with an agent chip focused press ← / → (moves along the row, stops at the ends) and Enter or Space (picks it).
  The Ask AI dialog's Agent and Web search rows do the same.
  Not run (2026-10-27 smoke): needs a person at the keyboard.
- [ ] **Destructive confirmations:** open the Undo dialog of a Review card.
  No button has a ring and Enter does nothing.
  Tab once: Cancel.
  Tab twice: Discard changes (red text, ring).
  Enter discards.
  Repeat with Remove worktree, Discard files and Git Discard.
  Open each with the Enter key held a moment: nothing is clicked.
  Also check Tab and Esc after Discard... and after Keep files, and the confirm, busy, re-read cycle of the worktree dialog; Enter on the dialog itself does nothing.
  Not run (2026-10-27 smoke): no Review card or worktree exists in the sandbox, and no key may be sent to the app.
- [ ] **Broadcast:** type a message with spaces (they stay spaces); press ↓ and Space to uncheck a session; type again (Space types a space); Tab reaches Cancel and Send.
  Not run (2026-10-27 smoke): needs a person at the keyboard and a running session.
- [ ] **Run setup:** Tab walks the fields, then both checkboxes, then Duplicate, Remove and Browse of the last card that had the keyboard (after the last card's fields), Add command, Cancel, Save.
  Shift+Tab goes back.
  Browse opens the picker: ↓ ↑ move, → opens a folder, ← goes up, Enter picks the folder or the .env file under the cursor.
  Tab to Remove and press Enter on a card: the keyboard stays usable.
  Not run (2026-10-27 smoke): needs a person at the keyboard and a folder to browse.
- [ ] **Settings and others:** Tab through Settings reaches Fix in Zed, Reset and the footer links after the rows.
  A Reset that vanishes after the click keeps the keyboard in the dialog; Enter on Reset puts the keyboard back on the dialog, so Tab restarts at the first stop.
  Phone access, Add workspace, Git base, Compare and the Send dialog reach all their buttons with Tab.
  Turns: D opens the diff since the selected turn.
  Not run (2026-10-27 smoke): needs a person at the keyboard; no Settings, Phone access, Compare or Turns view was driven.
- [ ] **Buttons are not text fields:** Tab to a button, then paste or press an arrow: nothing happens.
  Click a text field after a button: the keyboard returns to the field.
  Not run (2026-10-27 smoke): needs a person at the keyboard.
- [ ] **A button that vanishes:** in the worktree dialog focus Discard, press Enter (the step changes).
  Esc still closes the dialog.
  Not run (2026-10-27 smoke): no key may be sent to the app and no worktree exists in the sandbox; only the launch was checked.
- [ ] **Diagram dialog (merge with ADR 0083):** Expand a Mermaid diagram in a Markdown preview.
  Tab reaches Close and shows the ring, Enter closes it, Esc closes it, and the keyboard returns to the pane.
  Not run: needs a person at the keyboard.
- [ ] **Git keys in the right panel (merge with ADR 0084):** Ctrl+Shift+4, then j / k, s / u, b, h, n / p, d, `w` and Shift+S / Shift+U act on the Git list.
  With a diff shown, the same keys still act, also with the panel hidden.
  Shift+↓ / Shift+↑ pick lines in the diff, Ctrl+Alt+M comments, F8 / Shift+F8 and Ctrl+Alt+R / Ctrl+Alt+Enter work on threads.
  `w`, F8 and the Shift keys stay in the commit box, the filter and a comment draft.
  Esc: clears the pick, then closes the diff.
  Git By: and Repositories open with the keyboard in the 240 px panel, and ⋯ on the diff toolbar does too.
  "Open in Git" in the worktree dialog takes Tab.
  Not run: needs a person at the keyboard.
- [ ] **Tree keys in the right panel (merge with ADR 0081):** open the tree with Ctrl+Shift+3 from Terminals, then check these.
  Shift+F10 on a tree row opens the file menu.
  Alt+Enter opens the cursor file in a kept tab, and Ctrl+Shift+H toggles ignored files.
  Ctrl+Shift+Y hides the panel and the keyboard goes to the pane (or the editor in the Editor view) (superseded by ADR 0108: there is no Editor view; the file opens as a file pane, tab or split, see the Tern panes section).
  Not run: needs a person at the keyboard.
- [ ] **Git list menus and palette (merge with ADR 0084):** Shift+F10 with the Git list focused, also in the Editor view, opens the workspace menu. (superseded by ADR 0108: there is no Editor view; the file opens as a file pane, tab or split, see the Tern panes section)
  In the Diff view with the panel closed, the palette entry "Git: Switch repository…" opens the panel on the Git tab and the menu is visible with the keyboard in it. (superseded by ADR 0108: there is no Diff view; the diff is a Diff pane, see the Tern panes section)
  Not run: needs a person at the keyboard.

### To verify - 2026-10-27 Keyboard context menus (ADR 0085, wave 1)

- Every check in this entry is done in both dark and light.
- [ ] **Selected row:** open each menu (tab, layout, pane, share, workspace, file, file tab, Run, switcher, `+ ▾`, Run with, fan-out, card, Git By:, ⋯, Repositories) and press ↓.
  The selected row has the `selected` fill and stays readable, including the swatch ring (accent) on the color rows.
- [ ] **Navigation keys:** in a menu with several rows, ↑ on the first row wraps to the last and ↓ on the last wraps to the first.
  Home / End select the first / last enabled row; disabled rows, separators and notes are skipped.
  On a color row ← / → move between the swatches and Enter picks the swatch.
  Space runs a row like Enter.
  A letter selects the next row starting with it; a repeated letter goes on to the following one.
- [ ] **Run menu by keyboard:** open the Run menu, select a command row and press Enter: it starts, or restarts when it already ran.
  While it runs, the "Stop <name>" row stops it.
- [ ] **Shift+F10 per owner:** terminal pane (menu under the pane's top edge), file tree cursor row, Editor (active tab's menu), sidebar filter with a highlighted row, Board with a selected card (card menu), anything else (workspace menu under the title bar switcher).
  Each menu sits at the owner's bottom-left.
  Esc returns typing to where you were (the terminal types again).
- [ ] **Shift+F10 toggles:** with any menu open, Shift+F10 closes it and the keyboard goes back to where it was.
- [ ] **Focus returns:** after Esc, after running a row, and after a click outside, typing goes to the pane / field that had the keyboard before the menu opened, with no click.
- [ ] **Menu key:** bind `context_menu` to `menu` in Settings → Keyboard and check it opens the same menus (Windows only).
- [ ] **Held key:** hold Enter in the palette on "Workspace: Open workspace menu".
  The menu opens with its first row selected and nothing runs while the key repeats.
- [ ] **Fan-out picker by keyboard:** Shift+F10 on a Todo card → "Run with several agents…".
  Space ticks agents, ↓ reaches the Run row, Enter runs; the other rows go grey at the cap.
- [ ] **Board keys while a menu is open:** with a card menu open, ↑/↓/Enter move the menu and never the selected card.
- [ ] **Repositories search:** with several repositories, open the Repositories menu and type to filter (typing keeps working).
  ↑/↓ move the selection and Enter shows the selected one.
  Esc closes By:, ⋯ and Repositories.
- [ ] **Sidebar row anchor:** Shift+F10 on a highlighted sidebar row opens its menu under that row, also while an agent is streaming.
- [ ] **Visual changes to look at:** the workspace menu now floats at the click (it used to drop inside the sidebar row).
  The workspace switcher's ✓ is in a left column.
  Run menu commands are rows instead of inline icon buttons.
  A menu error line shows "✕" in muted text instead of red; the Repositories rows show "N changes" muted instead of amber.
- [ ] **Not automated:** the smoke run (2026-10-27) could not drive the real window, so no menu was driven by keyboard and every item above is unticked.
  Synthetic input is not used any more; a human does these checks.
  The Shift+F10 toggle is confirmed in code only: the binding is global, not in the `Menu` NoAction shield, and `Shell::run` closes the menu and does not reopen it.

### To verify - 2026-10-27 Git in the right panel (ADR 0084)

- [ ] **Git tab (dark + light):** `Files │ Session │ Git 3` fits the tab row; at 240 px the header, branch card, segments, filter (with "By:" wrapped) and commit box fit without clipping; the repo strip falls back to one tab when crowded.
- [ ] **Diff view:** a click shows the `Diff` chip in the title bar's tab area and the diff with its × at the toolbar's end; `Esc` / × hide it and Terminals shows; the diff card has the same frame as before. (superseded by ADR 0108: there is no Diff view; the diff is a Diff pane, see the Tern panes section)
- [ ] **Keys with the panel hidden:** in the Diff view with the panel closed, `n` / `p` / `d` / `s` still act. (superseded by ADR 0108: there is no Diff view; the diff is a Diff pane, see the Tern panes section)
- [ ] **Restart:** the panel comes back on the Git tab when left there.
- [ ] **Filter with no match:** the diff closes on the next status refresh when the filter matches no file (Terminals shows); the keyboard stays in the filter / list.
- [ ] **Repo chip / worktree with the diff open:** switching either keeps the Diff view open on the other repository's first file. (superseded by ADR 0108: there is no Diff view; the diff is a Diff pane, see the Tern panes section)
- [ ] **Commit everything or discard the last file with the diff open:** the diff closes, Terminals shows live panes, the keyboard stays in the Git list so Shift+P pushes.
- [ ] **`git.changed` with only the Git tab on screen (Terminals view):** the list updates.
- [ ] **Entry points:** the Session Changes card "Review diff", the Review card "View changes", "Diff since", the worktree dialog "Open in Git" and the title-bar branch chip each open the Git tab and the diff.
- [ ] **History:** clicking a commit shows its first file's diff; pick lines, comment, Send to agent work.
- [ ] **Stage with `s`:** the diff stays on the file that moved.
- [ ] **Palette:** "View: Git panel" always; "View: Diff" only with a diff open.

### To verify - 2026-10-27 Drag a tab or pane onto a pane to split it (SPEC §10)

- [ ] **Tab onto pane (dark + light):** with 2+ tabs, drag a tab off the strip onto a pane of the shown tab. The right half of the pane lights up when the pointer is right of the diagonal, the bottom half when it is below. Drop: the tab's panes (keeping their layout) sit right of / below that pane, the dragged tab is gone from the strip, and its sessions keep running (also after a UI restart).
- [ ] **Pane onto pane:** with 3+ panes, drag a pane by the grip on its top edge onto another pane: it moves there.
  Double-click rename on the tab and the tab right-click menu still work.
- [ ] **No-ops:** dragging a pane onto itself or a tab onto its own pane shows no overlay; dragging a tab along the strip still reorders it with the accent line.

### To verify - 2026-10-27 Files tree in the right panel (ADR 0081)

- [ ] **Panel (dark + light):** `◨` opens the right panel on `Files │ Session`; the tab row, tree rows, markers and search fit 240 px without clipping; dragging the edge resizes both tabs.
- [ ] **Editor:** clicking a tree file shows the `Editor` chip in the title bar's tab area and the file; closing every tab hides it and shows Terminals; the tree keeps the keyboard after a click.
- [ ] **Drag:** dragging a file / folder onto a Claude pane types `@path ` / `@folder/ `; onto a shell the bare path; the pane shows an accent ring while hovered; a plain click still opens.
- [ ] **Restart:** the panel comes back on the tab it was left on, or hidden.

### To verify - 2026-10-27 Files Markdown preview: Ctrl+Shift+V, wider page, expand diagrams (ADR 0083)

- [ ] **Toggle:** Files → a `.md` tab: Ctrl+Shift+V switches Preview ↔ Source (also with the find bar open, and from Source with the caret in the text); the Preview / Source tooltip shows Ctrl+Shift+V; the palette lists "Editor: Toggle preview / source". In a terminal pane Ctrl+Shift+V still pastes.
- [ ] **Width (dark + light):** the preview column is up to 960 px (Files and Docs); at a narrow window it still fits with 24 px sides.
- [ ] **Expand (dark + light):** hover a drawn Mermaid diagram → "⤢ Expand" at its bottom-right (clear of ✎ at the top-right); click → a dialog of 90% of the window with the diagram as wide as fits (at most 2x), sharp; a tall one scrolls; Esc or Close closes it. The click neither moves the text selection (Files) nor picks the block (Docs).

### To verify — 2026-10-27 Voice recording animation (SPEC §20G)

- [ ] **Pill (dark + light):** press Ctrl+Shift+D. A pill fades and slides up at the bottom center of the window. It shows a steady dot, 7 bars, `0:03`, and the `Ctrl+Shift+D stops` key. Speak: the bars jump up with your voice and sink slowly, with a wave running across them. Stay silent: the bars stay low but keep breathing. Press again: the pill shows the dots and `Transcribing`, then disappears.
- [ ] **Ring:** start dictating in the composer, the sidebar filter, and the Git commit box. The focused field gets a breathing accent ring over its border, and the ring holds steady while transcribing. Start with a terminal pane focused: the pane gets the ring. With several panes, only the focused pane gets it.
- [ ] **Footer:** while recording, the sidebar footer (the title bar while the sidebar is hidden, and the compact rail) shows only a steady dot, then the loading dots. Errors such as `✕ Voice: heard nothing` still show there.

### To verify — 2026-10-27 UX packs 2 and 3 (branch `feat/ux-pack-2-3`)

- [ ] **Viewed survives restart:** finish an agent, focus its pane (leaves Needs you), restart the UI → it stays out of Needs you; same for an idle-after-work agent; a "Mark unread" pane is still unread. Delete or garble `%APPDATA%\..\mkrew\ui_viewed.json` (data dir) → the UI starts, finished agents are back in Needs you.
- [ ] **`+ ▾` (dark + light):** one row per installed agent with its chip, the default first with ✓ and Ctrl+Shift+A, Shell last (superseded by ADR 0106: the button is the title bar's `+ ▾`, Alt+Shift+A adds a pane to the current tab); clicking a row starts that agent. Palette "Agent: New <Name> pane" per profile.
- [ ] **Board keys (dark + light):** ↑↓←→ move the selected-card ring; Shift+←/→ moves the card (a refused move shows in the card notice); Enter opens a running card's terminal, a Todo/finished card's edit dialog; E edits; nothing acts while typing in the follow-up, a dialog, the sidebar filter, or with Jira shown. Known limit: the selected card is not scrolled into view.
- [ ] **Git keys:** in the list Shift+S / Shift+U / x / f / Shift+P; Fetch, Push, Discard and the group-header Stage all / Unstage all tooltips show the keys. Palette on Board with a Review/Done worktree card: Merge back / Remove worktree open the same dialogs as the buttons.
- [ ] **Toasts:** hover an error toast for > 4 s → it stays; leave → gone ~4 s later; click its text → clipboard has the full text and a "Copied" toast shows. Open in Zed with `zed` missing → a toast, no line in the sidebar.
- [ ] **Sidebar filter (dark + light):** type, ↑/↓ move the highlight (selected fill + ring), Enter opens it; Esc clears.
- [ ] **Sidebar layout kept:** hide / compact the sidebar, restart → same layout (`[ui] sidebar` in settings.toml).
- [ ] **Workspace palette entries:** "Workspace: Pin / Unpin", "Open in File Explorer", "Set default agent…", "Remove…", "Open workspace menu" act on the active workspace; none without one.
- [ ] **Update:** while downloading, "Updating…" shows beside ⬆; the confirm prompt has "What's new", which opens the release page.
- [ ] **Auto-reconnect:** in a sandbox (`MKREW_DATA_DIR`, `MKREW_CONFIG_DIR`, `MKREW_SOCKET`), `mk daemon stop` while the UI runs → "Reconnecting automatically in 1 s…", the workspace comes back with no click; with the daemon unstartable the waits grow 1/2/5/10/30 s; clicking Reconnect during a wait connects at once with no second try after. A New task dialog with typed text stays open through the loss and saves after reconnect; idle CPU ≈ 0 while waiting.

### To verify — 2026-10-26 UX quick wins (branch `feat/ux-quick-wins`)

- [ ] **Inbox order:** with one finished agent and one asking (older), Ctrl+Shift+I and Ctrl+Shift+Space go to the asking one first; Ctrl+Alt+I steps backwards; the tray menu lists it first.
- [ ] **Peek (dark + light):** Ctrl+Shift+Space on an asking agent → Alt+Y sends `y`, the peek moves to the next session that needs you (closes when none is left); the y / n tooltips show Alt+Y / Alt+N; Ctrl+O opens the pane; the hint line names the keys. A hover peek (no keyboard) stays put after a send. On a layout with AltGr, AltGr+Y still types.
- [ ] **Palette (dark + light):** an asking session is the first row ("Go to session: …", `? needs input` on the right); other session rows show their state on the right.
- [ ] **Still starting:** press Alt+Shift+A twice quickly → the tab bar says "Still starting an agent; try again once it shows." and the note goes when the pane appears.
- [ ] **Board follow-up:** type in a running card's follow-up, Esc → the keyboard goes back, the draft stays on the card; Esc on an empty field removes it.
- [ ] **Git commit (dark + light):** nothing staged, some changes, a message → the button reads "Stage all & commit" and works; Ctrl+Enter shows "Nothing staged. Ctrl+Enter again…", a second Ctrl+Enter stages everything and commits; typing in between withdraws the offer. Also in a task worktree and a child repo.
- [ ] **Run keys:** Ctrl+F5 starts (or opens Run setup with no commands), Ctrl+Shift+F5 restarts, Ctrl+Alt+F5 stops; nothing happens with nothing running; the Run menu shows the three keys (dark + light). Keyboard settings list `run_start` / `run_restart` / `run_stop` / `previous_inbox`.
- [ ] **First run (dark + light):** with no workspace, the main area shows "Add workspace" with Ctrl+Shift+K on the button; it opens the dialog.
- [ ] **Reconnect / Retry:** in a sandbox (`MKREW_DATA_DIR`, `MKREW_CONFIG_DIR`, `MKREW_SOCKET` set to temp values), start a dev `mkrew.exe`, then stop that sandbox daemon (`mk daemon stop` with the same variables) → "The daemon connection closed." with Reconnect; Reconnect shows "Connecting…", starts the daemon again and brings the workspaces back. "Cannot reach the daemon." (e.g. `mkrew-daemon.exe` missing next to the dev build) shows Retry.
- [ ] **Tooltips:** the title bar's `+` names the agent / shell tab keys; split shows Alt+Shift+= (superseded by ADR 0106: the old tab strip and `+ New` button are gone).

### To verify — 2026-10-26 Files view tabs (ADR 0080)

- [ ] **Tab strip look:** check it in light theme (active tab, transient italic, `●`, pin mark, drop line, tab menu); dark was checked by screenshot.

### To verify — 2026-10-25 Theme picker and built-in themes (ADR 0078)

- [ ] **New themes:** check the 10 new themes visually (Terminals, Git, Files, dialogs) via Ctrl+Alt+J; Mkrew Dark / Light must look unchanged (ADR 0078).
- [ ] **Theme picker:** ↓ previews, Esc restores the previous colors exactly, Enter saves only `dark_theme` / `light_theme` in settings.toml.
- [ ] **New themes: panels vs main area contrast** (some derived surfaces are close to bg).
- [ ] **Sidebar keeps the classic palette:** the sidebar session list and compact rail keep the classic Mkrew palette in every theme; check they read well on each theme's sidebar.

### To verify — 2026-10-25 Jira List tree and Kanban (ADR 0077)

- [ ] **List (dark + light):** Board → Jira, `List | Kanban` sits after `All | Mine`. List shows
  each task under its epic and each sub-task under its task, indented; an epic outside the
  results (or under `Mine`) is a muted header row without a status pill. The chevron folds and
  unfolds without opening the issue; a typed filter shows the matches with their parents.
- [ ] **Kanban (dark + light):** one column per status (In Progress, To Do, …) with count;
  cards show title (2 lines at most), type icon, key, area chip, linked-task chip and the
  parent line; a narrow window scrolls the columns sideways; a click opens the issue as before.
- [ ] **Saved:** the choice writes `[jira] layout` and survives a restart; the Settings → Jira
  page shows the same value.

### To verify — 2026-10-25 Add workspace by cloning (ADR 0076, protocol 48)

- [ ] Rebuild and restart the daemon (protocol 48), then Add workspace (`+`, Ctrl+Shift+K, title-bar menu) opens the dialog; **Open a folder…** adds a folder as before.
- [ ] Clone a public GitHub HTTPS URL: preview shows `<folder>\<repo>`, "Cloning…" while it runs, then the dialog closes and the new workspace is active.
- [ ] Clone a private GitLab/GitHub repo over HTTPS: Git Credential Manager's sign-in window appears; over SSH (`git@…`) the key is used; a wrong URL shows git's error in the dialog.
- [ ] Esc during a clone: the clone finishes and appears in the sidebar; a failing one shows a toast.
- [ ] **Look (dark + light):** the dialog, its long target path (truncated), Browse…, the disabled "Cloning…" button.

### To verify — 2026-10-25 Every text field edits like a text box (ADR 0075)

- [ ] **Composer, card follow-up, Git commit box:** click in the middle puts the caret there; ←/→, Home/End, Shift+arrows, drag and double-click select; Ctrl+C / Ctrl+X copy (paste elsewhere to check); Ctrl+Z / Ctrl+Y undo / redo a word at a time; the scroll stays at the bottom while typing at the end.
- [ ] **Single-line boxes:** sidebar filter, Docs filter, quick open, palette, Git repos search / filter / base ref, Files find / replace, Jira filter / keys, comment draft, peek reply, broadcast, tab / pane rename, terminal find bar: same checks; ↑/↓ still move in their lists.
- [ ] **Settings:** Ctrl+X in a text value / font search copies before removing; the Keyboard page search shows its caret where the arrows put it.
- [ ] **Vietnamese IME (Telex and Unikey):** typing "việt nam" then Ctrl+Z removes "nam" (the word), not one letter.
- [ ] **Look (dark + light):** caret and selection highlight in every field; empty fields still show the placeholder.

### To verify — 2026-10-24 UI restyle (ADR 0074)

- [ ] Title bar, sidebar top, Board, Terminals, Files, Git in **dark** match the restyle tables; the sidebar session list (workspace cards, rows, RUN) looks exactly as before.
- [ ] Same six screens in **light** (palette picked by the agent): readable, nothing invisible.
- [ ] Board → Jira on a workspace with Jira keys: In Progress / To Do sections, `[BE]` area chips, status pills, Filter issues box (new: filters by key or title, Esc clears).
- [ ] Terminals: 16 px padding and 1.75 line height do not cut the last row; cursor is the text color.
- [ ] Inter: installed only as `Inter_18pt-SemiBold.ttf` on this PC, so the system font still shows; install Inter (Regular + SemiBold) to see it.

### To verify — 2026-10-24 terminal seamless look

- [ ] Terminal seamless look: lone pane without border, 16 px padding, bar cursor / hollow when unfocused, vim block cursor (dark + light).

### To verify — 2026-10-24 sidebar ⌫ also removes terminals

- [ ] **Remove idle agents and terminals:** with an idle agent and a shell pane (TERMINAL group), the header `⌫` tooltip reads "Remove idle agents and terminals (2)" → Remove: both leave the sidebar and their panes close; a Run process stays.

### To verify — 2026-10-24 Settings dialog (ADR 0073, plan docs/superpowers/plans/2026-10-24-settings-dialog.md)

- [ ] **Look (dark + light, 100 / 150 / 200 % DPI):** Ctrl+, → page list left, rows right, footer links; focus ring on the focused row; switch, segments, text field and font pick readable; a small window shrinks the dialog and the rows scroll. (The agent saw dark and light at one DPI scale only, and not the font pick list.)
- [ ] **Every page:** change one value per page; the file gets the line, comments stay; fonts / theme / diff / tray apply at once.
- [ ] **Broken file:** delete a `]` in settings.toml → the dialog shows the error and "Fix in Zed", the controls do nothing; fix it → the rows become editable within a second.
- [ ] **Read-only file:** make settings.toml read-only → a change shows the error under its row, no toast.
- [ ] **Keyboard:** rebind, press the new key without restarting; a duplicate is refused with the other command's name; Reset brings the default back; switch the keyboard layout (US ↔ Vietnamese) → the new binding still works.
- [ ] **Shift + digit / punctuation:** rebind a command to Ctrl+Shift+7 and to Ctrl+Shift+/ → both work (the key is written the way Windows reports it, e.g. `ctrl-&`). Ctrl+Shift+2 (the default of `show_board`) is refused with that command's name.
- [ ] **Old keymap:** a keymap.toml with `open_keymap_settings = "…"` lists "unknown command" in the palette; Ctrl+, still opens the dialog.
- [ ] **Merge note:** 2026-10-24 `feat/settings-ui`: ADR 0073 (master took 0072), no protocol/migration. A new `settings.toml` template key needs a row in `mkrew_core::settings_fields::SETTINGS`, or `every_template_key_has_exactly_one_setting` fails (`[jira] mine` was added at the merge).

### To verify — 2026-10-23 Select, copy and edit in the Files Markdown preview (ADR 0072)

- [ ] **Select (dark + light):** Files → a `.md` with heading, paragraph, table, list, code and
  a ```mermaid block. Drag across them → the selection color follows the pointer, readable in
  both themes, over code spans too. Shift+click extends; double-click selects a word (also in
  Vietnamese text); Ctrl+A selects all; Esc clears. Typing letters in Preview changes nothing.
- [ ] **Copy:** Ctrl+C, paste into Notepad → plain text, table cells separated by tabs, list
  items with `- ` / `1. ` / `[x] `, no Mermaid source. Ctrl+A copies every item with its marker;
  a drag or double-click adds no marker to the list item it starts in, items after it keep theirs.
- [ ] **Edit (dark + light):** hover a block → ✎ inside its top-right corner on a rounded
  background; click → its Markdown in a field (caret, Unikey typing, click mid-text, drag to
  select, Ctrl+C / X / V), with the hint "Ctrl+Enter apply · Esc cancel". A click inside the
  field keeps typing there. Ctrl+Enter → the preview updates, the file shows unsaved, Ctrl+S
  saves; Source → Ctrl+Z undoes the whole edit. Esc / click outside cancels. Blocks below never
  overlap the field while it grows. Click ✎ on another block → the field moves there. Try a
  long file scrolled down: the ✎ and field stay on the right block.
- [ ] **Docs view unchanged:** Docs preview still picks blocks for comments; Ask AI and the
  thread panel render Markdown as before.
- [ ] **Agent rewrites the file during a block edit:** open a ✎ field, let an agent change the
  file → the preview updates, the field closes, toast "The file changed; your block edit was
  closed".
- **Known limits (not bugs):** nested lists copy without indentation; no autoscroll while
  dragging past the edge; an emptied block leaves a blank line; Ctrl+S while the field is
  focused saves without the pending field text (the field stays open); Ctrl+F switches to Source
  and the open field is closed (its text dropped); a long block's field has no caret autoscroll.

### To verify — 2026-10-21 In-app update (ADR 0071, SPEC §20K)

- [ ] **Release run:** the tag's Release workflow builds 3 jobs; the release is published (not a
  draft) with `mkrew-<v>-x64-setup.exe`, `mkrew-<v>-macos-arm64.zip` and the Linux tar.gz. A tag
  that differs from `Cargo.toml` fails at the first step. The Windows job finds `ISCC.exe` after
  `choco install innosetup` (never run here).
- [ ] **Windows end to end:** install release N "for me only", open 2 agent panes (one working)
  and a shell, publish N+1 → within 6 h, or at once via palette "Global: Check for updates", a
  toast "Mkrew N+1 is available" and the ⬆ button in the title bar's right group (accent, tooltip
  `Update to Mkrew N+1 (you have N)`; dark + light). Click → the prompt says "1 agent is
  working…" → Update → button dims, no UAC, Mkrew closes and reopens at N+1 (`mk --version`),
  both agent panes resume their conversation, the shell pane is gone.
- [ ] **Unsaved file:** with an unsaved edit in Files, click ⬆ → Save / Don't save / Cancel is
  asked first; Cancel leaves everything as it was.
- [ ] **All-users install:** a "for all users" install shows UAC once when updating.
- [ ] **Dev build / old MSI:** `cargo run -p mkrew-ui` or an MSI install: ⬆ opens the release
  page instead.
- [ ] **Up to date:** palette "Global: Check for updates" → "Mkrew <v> is up to date"; offline →
  "Update check failed: …".
- [ ] **macOS (if a Mac is at hand):** unzip, drag `Mkrew.app` to `/Applications`, clear quarantine
  (`xattr -dr …` or Privacy & Security → Open Anyway); start it from a terminal; publish N+1 → ⬆ →
  Update → the app reopens at N+1 without a Gatekeeper prompt, `mk daemon status` shows the new
  version, agent panes resume (their `claude`/`codex` found); voice input asks for the microphone
  instead of crashing; `Mkrew.app.old` is gone after the next start.
- [ ] **All-users update not elevated:** after a "for all users" update, Task Manager → Details →
  `mkrew.exe` / `mkrew-daemon.exe` show Elevated = No.

### To verify — 2026-10-21 Task dialog prompt shows its text

- [ ] **Prompt (dark + light):** Board → New task, click Prompt, type → the text and caret show
  (before, the text was stored but scrolled out of view). Type 8+ lines → it follows the last
  line. Click mid-text in Title or Prompt → the caret lands there; drag / Shift+click selects.
  Ask AI's question field shows its text too.

### To verify — 2026-10-20 Drag to reorder workspaces (ADR 0069)

- [ ] **Restart the daemon first** (protocol 47, migration 0023).
- [ ] **Drag (dark + light):** with 3+ unpinned workspaces, drag a card by its header onto another
  → a title chip follows the pointer, the card dims, an accent line sits in the 8 px gap between
  cards; release → the card moves there. A pinned card only moves among pinned ones.
- [ ] **Rows still drag on their own:** dragging a session or RUN row inside a card moves the row,
  never the card; clicks, right-click menus and the chevron on the header still work.
- [ ] **Kept:** restart the app and the daemon → same order; Pin then Unpin a moved workspace →
  it returns to its dragged place. Typing in the filter turns workspace dragging off.

### To verify — 2026-10-20 One sidebar highlight (ADR 0068)

- [ ] **Dark + light, full sidebar and compact rail:** focus a session → only its row is
  filled/ringed, the workspace header above is plain. Collapse that workspace, or open its Files
  view with no session focused → the header gets the fill.

### To verify — 2026-10-19 Mkrew web: no blur at the top on iPhone (ADR 0052)

- [ ] Restart `mk web` (it embeds `app.css`). In the Home Screen app and in a Safari tab, the
  status bar strip is solid page colour, with no blur over the sessions header or the session top
  bar; scroll the list and the terminal, then check again. Dark and light iPhone theme. The New agent
  sheet's dimming still covers the whole page.

### To verify — 2026-10-19 Run setup: exit option, folded cards, clickable caret (ADR 0063)

- [ ] **Restart the daemon first** (protocol 44, migration 0020).
- [ ] **Exit option:** a saved command now has `Close the pane when it ends` off: `echo hi` →
  the pane stays with `hi` and a prompt; tick the box, save, ▶ → the pane leaves the Run tab
  when the command ends. Tab reaches the box after Env; Space flips it.
- [ ] **Folded cards (dark + light):** with 3+ commands only the focused card shows its fields;
  the others are one line (number, name, mono command, folder) with Duplicate / Remove on hover;
  a click opens that card at Command; Add / Duplicate still scroll to the new card.
- [ ] **Caret:** in Command / Env, click mid-text → the caret lands there and typing / Backspace
  act there; drag or Shift+click selects; double-click a word, triple-click a line. Long commands
  wrap and the caret stays on the right glyph (Vietnamese text too).
- [ ] **Other fields look unchanged (dark + light):** composer, task dialog, palette, filters,
  commit box: text, placeholder, caret at the end and the Ctrl+A highlight render as before.

### To verify — 2026-10-19 Sidebar workspace cards (ADR 0062)

- [ ] **Cards (dark + light):** with 3+ workspaces open, each is a separate rounded card, 8 px
  apart, visible on the sidebar in light theme too; a colored workspace has a thin stripe of its
  color on the left, an uncolored one none. A collapsed workspace is a card with only its
  header. The name is a bit larger than the rows.
- [ ] **Groups:** no `AGENTS` line; a workspace with agents and shells shows `TERMINAL N`; fold
  RUN → its label shows the ports (`:8082 :5180`) in green.
- [ ] **Finished agent:** let an agent finish while another pane is focused → its row has a
  bold title but no green fill; focusing it clears the bold (a `done` agent's ✓ stays while it
  is done). The compact rail still tints the unseen row.
- [ ] **Still works:** filter text and chips (only matching cards, no TERMINAL label), drag a
  row inside a card (accent gap line), right-click a header / row, hover peek,
  `N empty workspaces ▸`.

### To verify — 2026-10-19 Jira on the Board (ADR 0066, plan docs/superpowers/plans/2026-10-19-jira-board.md)

- [ ] **Restart the daemon first** (protocol 45).
- [ ] **Setup:** create an API token at id.atlassian.com → Security → API tokens; run
  `setx JIRA_API_TOKEN <token>`, then quit and restart Mkrew. In `settings.toml` set
  `[jira] site = "<you>.atlassian.net"` and `email = "<your Atlassian email>"`.
- [ ] **Switch (dark + light):** with `[jira] site` set the Board shows `Tasks | Jira` (within
  about 1 s of saving the file); empty `site` again and the switch disappears. On Jira, a
  workspace without keys shows "Link this workspace to Jira projects" and the keys field
  (`PROJ, BILL`) has the keyboard at once (caret, focus ring). Type your project key in lower
  case (`proj`) and Save → header `PROJ · Edit · Refresh` and your open issues, newest first.
- [ ] **Keys field:** Edit pre-fills `PROJ`; Esc clears the text, a second Esc leaves the field
  and the header returns; a key such as `a-b` → `✕` message under the field and nothing is
  saved. Refresh reloads; the Jira tab keeps its issues when you switch to Tasks and back (until
  you restart or press Refresh).
- [ ] **Issue rows (dark + light):** type, key (medium weight), summary cut with `…` when the
  window is narrow, status; loading dots on the clicked row while the ticket loads; a linked
  task shows its column chip; a failed fetch shows `✕ <reason>` under that row only.
- [ ] **Open:** click an issue → New task dialog with `KEY summary` and the ticket text (lists,
  code, links readable). Tick "Run in a worktree", Save, Run the card → branch `mkrew/key-…`.
  Back on Jira the row shows `Running`; clicking it opens the task, no second task. Click a
  row, then open another dialog before the answer arrives: no second dialog replaces it.
- [ ] **Errors + Retry:** `setx JIRA_API_TOKEN ""` + restart → `Cannot load Jira issues.` with
  `Set the environment variable JIRA_API_TOKEN to your Jira API token` and Retry; a wrong token
  → `Jira rejected the login…`; key `NOPE` → Jira's message; Wi-Fi off → `Cannot reach
  https://…`; Retry loads again once fixed. The token never shows.
- [ ] **CLI:** `mk project update <workspace> --jira PROJ,BILL` prints `Jira keys of …: PROJ, BILL`
  and the Board header follows.
- [ ] **All | Mine (2026-10-23, dark + light):** header reads `PROJ · Edit · All | Mine ·
  Refresh`; `All` (default) lists every open issue of the keys, `Mine` only yours (empty:
  "No open issues assigned to you in …"); each click searches again. The choice is saved as
  `[jira] mine` in `settings.toml`: restart Mkrew and it stays; another workspace shows the same
  filter (Refresh loads it); a hand edit of `mine` reloads the shown list within about 1 s.
- [ ] **Paging (2026-10-23):** in a project with more than 50 open issues, `All` lists them all
  (up to 500), still newest first, with no duplicate rows.

### To verify — 2026-10-15 Ask AI dialog (ADR 0061)

- [ ] **Restart the daemon first** (protocol 43).
- [ ] **Profile:** add the `ask` and `ask_web` lines of the repo's `agents/claude.toml` to
  `%APPDATA%\mkrew\agents\claude.toml` (existing profiles are not rewritten; without them Ask
  uses `oneshot` = plain `claude -p` and "Web search" shows how to add `ask_web`).
- [ ] **Dialog (dark + light):** Ctrl+Shift+G (also with a terminal focused, and with no
  workspace) and palette "Global: Ask AI…" open "Ask AI". Agent chips list only installed agents
  that can answer, the workspace's default first; Web search Off / On chips. Type a question
  (Enter = new line), Ctrl+Enter → "Asking…" and `◌ Thinking…`, then the answer as Markdown
  (headings, lists, code blocks) that scrolls when long; "Copy answer" copies it; Esc closes.
- [ ] **Web search On:** "Hôm nay ngày mấy, tin công nghệ tuần này?" → today's date and sources
  (about 30 s). Close and reopen: the On choice is kept.

### Decided without asking — 2026-10-19 branch `feat/attention-review-push` (4 plans: toast, tray, viewed files, phone push)

Questions the plans did not answer against the real code, and the default taken. Change any of them
by telling the agent.

- [ ] **Base:** the plans were written against `fb1ac83` (Ask AI) plus a dirty tree; the branch is cut
  from `master` (`aa8a930`). Ask AI is on master now, so the checks that mention it apply as
  written after the merge. Edits were located by symbol.
- [ ] **Shared `target/`:** this worktree builds into the main checkout's `target/` (disk space). The
  `jira-board` worktree builds there at the same time, and Cargo names workspace-crate artifacts
  by their path relative to the workspace, so the two branches overwrote each other's rlibs (this
  branch's `mkrew-store` compiled against jira's `mkrew-protocol`). Fix, local only: the
  worktree's untracked `.cargo/config.toml` sets `codegen-units = 255` on the workspace crates,
  which gives them their own artifact names; third-party crates are still shared. The exes in
  `target/debug/` (`mk`, `mkrew-daemon`, `mkrew-fakeagent`) are still one file per name: the
  `mkrew-cli` daemon tests can fail with "client speaks protocol N, daemon speaks M" if the other
  worktree builds during a run; rebuild and re-run. If the jira-board worktree saw odd compile
  errors around 18:00, that was this collision: a rebuild there fixes it. About 20 test daemons
  from earlier failed runs still run from `target/debug/mkrew-daemon.exe` (not yours, not
  killed); the locked exes were renamed `*.locked-old.exe`.
- [ ] **Numbers and merge notes:** master (6240b22, Jira) took ADR **0066**, migration **0021**
  (`0021_project_jira_keys`) and protocol **45**. This branch uses ADR **0064** (tray), **0065**
  (viewed files) and **0067** (phone push), SPEC §20J for the tray, migration **0022**
  (`0022_viewed_files`) and protocol **46** for viewed files. After merging master, `MIGRATIONS`
  ends `… 0019, 0020_run_exit_after, 0021_project_jira_keys, 0022_viewed_files` (the store counts
  by position), protocol is 46 (Jira is 45), and SPEC keeps §20H, §20I and §20J. Until master is
  merged, this branch's daemon must not run on the real data folder. Merge checklist: 10 conflicts —
  `mkrew-protocol/src/lib.rs` (take 46), `settings.rs` (template: keep `# push = false` in `[web]`, then the `[jira]` block; test:
  `WebSettings { enabled: true, push: true }` and `jira: JiraSettings::default()`), store
  `lib.rs` (migration list as above), `inbox.rs` doc (master's "bold rows" plus "taskbar badge and
  the tray"), `lib.rs` / `shell.rs` / `main.rs` (keep both the `ask` and `attention` lines), SPEC
  (both migration lines, both protocol lines, `push` and `[jira]`), HUMAN_CHECKS and PROGRESS (keep
  both sides). Then add `jira_keys: Vec::new()` to the `Project { .. }` literal in the test helper
  of `crates/mkrew-ui/src/attention.rs` (it merges cleanly but does not compile without it), and
  regenerate `Cargo.lock` (the human commits it).
- [ ] **`Cargo.lock` not committed (project rule):** the tray plan made `mkrew-ui` depend on
  `windows` 0.62 and `raw-window-handle` 0.6 directly (no new package, both were already in the
  tree through gpui). The lock file in this worktree is modified and must be committed before
  `scripts/package*` (they build with `--locked`).
- [ ] **Per-task reviews of the tray plan, Tasks 5-9:** not pending. The API's daily spend limit
  stopped the per-task review subagents, but the plan review (3 Important findings, fixed) and the
  final branch review covered those tasks.

### To verify — 2026-10-19 Phone push notifications (ADR 0067, plan docs/superpowers/plans/2026-10-19-phone-push-notifications.md)

- [ ] **Install first:** the daemon starts `mk.exe` from the install folder; install the new build, then
  restart the daemon (no protocol change, but an older daemon rejects `[web] push` as an unknown key
  and keeps its last good settings, so Stop/Start and later settings are ignored until it restarts), then
  Phone access → **Stop** → **Start**.
- [ ] **Prerequisites (same as the phone page):** Tailscale MagicDNS + HTTPS Certificates on, **Set up** done.
- [ ] **Dialog (dark + light):** with phone access On, a row "Phone notifications: off" + **Turn on** shows under
  the Tailscale row; Turn on → "Phone notifications: on" + **Turn off** and the hint line "On the phone, open
  Mkrew from the Home Screen and tap the bell."; Stop phone access → the row disappears. No clipped text at 520 px.
- [ ] **iPhone, first time [the open risk of the plan]:** the bell needs the Home Screen app (not a Safari tab).
  Remove the old Home Screen icon, open the link in Safari, wait until the Sessions list shows, Share → Add to
  Home Screen, open the new icon: it opens **without** asking for the token (the manifest's `start_url` carries
  it). The bell shows at the top; tap it → iOS asks to allow notifications → Allow → the bell turns accent and a
  toast says you will get a notification.
  *If the bell is missing in the Home Screen app:* open `https://<pc>/manifest.webmanifest?t=<token>` in Safari and
  check it shows JSON; if the app still has no bell, iOS did not take the manifest — report it.
- [ ] **Needs you:** in Mkrew start an agent that asks something (or `mk session spawn <project> --agent fake`), lock the
  phone → within ~5 s a notification "fake · <workspace>" / "needs you" appears on the Lock Screen. Tap it → the Mkrew
  app opens on that session (do it from a closed app, from the list, and from another open session).
- [ ] **Done:** let an agent finish → "<name> · <workspace>" / "done".
- [ ] **Limits:** two quick `needs_input` / `done` changes of one session → one notification (30 s). Set `[notify]
  needs_input = false` in `settings.toml` → no "needs you" notification, "done" still comes.
- [ ] **Off switches:** Turn off in the dialog → no notification; reload the phone page → the bell is gone. Turn on
  again → the bell is back and notifications resume without tapping it (the page re-registers itself).
- [ ] **Bell off:** tap the bell on the phone (on → off) → no more notifications; `%APPDATA%\mkrew\web_push.json`
  lost that phone's entry.
- [ ] **Revoke:** with phone access Stopped, run `mk web --new-token`, Ctrl+C, Start → `web_push.json` has an empty
  `subscriptions` list and the same `vapid`; the phone shows the token screen; paste the new link → it works and
  notifications resume.
- [ ] **Revoke, unreadable file:** make `web_push.json` unreadable (e.g. open it exclusively, or put garbage in it) and
  run `mk web --new-token` → it stops with an error and the **old token is kept** (`web_token` unchanged, old
  phone link still works after Start).
- [ ] **Apple accepts the sender:** if no notification arrives on iPhone but Chrome works, run `mk web` by hand and read
  stderr: `mk web: push to https://web.push.apple.com: HTTP 403` means Apple rejected the VAPID contact
  (`SUBJECT` in `crates/mkrew-cli/src/web/push/crypto.rs`); report it.
- [ ] **Offline phone:** airplane mode, trigger a notification, leave airplane mode within an hour → it arrives.
- [ ] **Daemon restart:** with notifications on, `mk daemon stop` / start (or reboot) → a new `needs_input` still notifies
  (the push loop reconnects within ~2 s).
- [ ] **Privacy:** `web_push.json` is not readable by other users (Unix); no endpoint URL appears in any log line.

### To verify — 2026-10-19 Mark files as viewed in the Git view (ADR 0065, plan docs/superpowers/plans/2026-10-19-git-viewed-files.md)

- [ ] **Restart the daemon first** (protocol 46, migration 0022). Do not run this branch's daemon on
  the real data folder before master is merged into it (a daemon that lacks master's
  `0021_project_jira_keys` would record a wrong `user_version`); do the manual checks after the
  merge (see "Numbers" above), or with a sandbox `MKREW_DATA_DIR`.
- [ ] **Mark and dim (dark + light):** Git view on a workspace with ≥ 5 changed files. Each file row
  has a small box before the Stage button. Click one: ✓ in the accent color, the row dims (still
  readable), the header shows `Viewed 1/5` under the Working / Vs. base / History tabs, selection
  does not move. Select that file: the diff panel says "Marked as viewed." with **Show diff**; the
  toolbar shows a checked "Viewed" button. Show diff opens it; selecting another file and coming
  back collapses it again.
  Light theme: the ✓ on a dimmed row reads clearly.
- [ ] **Keyboard:** with the file list focused, `v` toggles the selected file (also from the
  palette: "Git: Mark file as viewed / not viewed"); the tooltip of the toolbar button shows V. Mark
  every file: the counter reads `Viewed 5/5 ✓`. `v` is not bound while the commit box or the
  file filter has the keyboard (typing "v" there types a v).
- [ ] **A change clears the mark:** mark a file, then let an agent (or an editor) change it →
  within a second its box unchecks, the row un-dims and the diff shows. Revert the file by hand
  to the marked text afterwards: it stays unviewed (the mark was deleted).
- [ ] **Staging:** mark an unstaged file, press `s`: in Staged it is still checked and dimmed.
  Edit it again: the Staged copy stays viewed, the new Changes copy is not.
- [ ] **Other lists:** mark files in Vs. base, switch to Working and back: the Vs. base marks are
  still there. Open a task's "View changes": its own marks. In a task worktree (chooser) marks
  are separate from the project folder's.
- [ ] **Repositories:** a workspace with `fe/` and `be/` repos: marking `fe/x.txt` leaves `be/x.txt`
  unmarked; the Repo chips keep each repo's marks.
- [ ] **History:** no boxes, no counter, `v` does nothing.
- [ ] **Restart Mkrew and the daemon:** the marks come back.
- [ ] **Many files:** with ~50 viewed files and an agent saving files, the list keeps updating
  without freezing.

### To verify — 2026-10-19 Tray, taskbar badge, close to tray, Mark unread (ADR 0064)

- [ ] **Restart the daemon after installing** (settings only, no protocol change): an older daemon
  reports `[notify] flash_taskbar` as an unknown key. Cargo.lock gained edges (`windows`,
  `raw-window-handle`); commit it before `scripts/package*` (they build `--locked`).
- [ ] **Taskbar badge (dark + light, 100 % / 150 % / 200 % DPI):** with two agents waiting for
  input the Mkrew taskbar button shows an amber `2`; answering one → `1`; none → no overlay; ten or
  more → `9+`. Hover text / screen reader says "2 need you".
- [ ] **Flash:** minimize Mkrew, make an agent need input → the taskbar button flashes until you
  click it. It does not flash while the window is focused. `[notify] flash_taskbar = false` in
  settings.toml (saved, within a second) → no flash.
- [ ] **Tray icon:** Mkrew's logo while idle; a dot in the working color while an agent works; an
  amber dot while something needs you; the tooltip reads `Mkrew · 2 need you · 1 working`.
  Right-click: up to 8 lines `agent · workspace — state, age` (an `&` in a workspace name shows
  as `&`), a greyed `● N working`, `Open Mkrew`, `Quit UI (agents keep running)`. Left click opens
  the window. A line opens that session's pane, also from a hidden or minimized window.
- [ ] **Close to tray:** ✕ and Alt+F4 hide the window (no taskbar button); `mk session list` still
  shows the agents. Tray → Open: the same layout, terminals show their content again, and with
  sessions waiting the taskbar badge still shows (it is set again half a second after Open). With
  `[ui] close_to_tray = false` ✕ quits the UI (agents keep running) and leaves no tray icon
  behind (hover the notification area).
- [ ] **Quit UI with an unsaved Files edit:** the window appears and asks Save / Don't save /
  Cancel; Cancel leaves the UI running; afterwards Quit UI ends it and `mk session list` still
  shows the agents.
- [ ] **OS notification click while hidden:** the window comes back on that session's pane.
- [ ] **Explorer restart** (`taskkill /f /im explorer.exe`, then `explorer`): the tray icon comes
  back, and so does the badge.
- [ ] **Second launch:** starting `mkrew.exe` again (Start menu) while it is hidden shows the
  running window and opens no second tray icon. A dev build (`target\debug\mkrew.exe`) next to
  the installed one runs on its own, and so does the same exe with another `MKREW_SOCKET`.
- [ ] **Mark unread (dark + light):** right-click a finished session's sidebar row →
  **Mark unread**: the row is tinted, the Needs you chip, the badge and the tray count go up by
  one; it stays while that pane keeps the keyboard; focusing another pane and coming back clears
  it, and so does Alt+Tab away and back. Palette "Agent: Mark unread" does the same on the focused pane. The item is greyed for a
  session that works, already needs you, or is a terminal. Restarting the UI forgets marks (as it
  forgets "viewed").
- [ ] **macOS / Linux (CI only):** nothing changes — no badge, no tray, ✕ quits.

### To verify — 2026-10-19 In-app toasts (SPEC §14)

- [ ] **Info toast (dark + light):** Files tree → right-click a file → Copy path → a card appears
  bottom-right over the content ("Path copied", `info` icon in accent, ✕ at the right, 8 px between
  cards, 16 px from the window edge). It hides by itself after about 4 s (4.0–4.5 s); ✕ closes it at
  once; the ✕ tooltip says "Dismiss". Phone access → Copy link → "Link copied" (never the link).
- [ ] **Error toast:** break `%APPDATA%\mkrew\settings.toml` (delete a `]`), click the title bar theme
  toggle → "Cannot save the theme: …" with the red `circle-alert` icon and the text in the normal
  text color; the theme still changes for this session and the palette lists the settings problem.
  Drag the sidebar edge / the session panel edge → "Cannot save the panel width: …". Fix the file.
- [ ] **Stack:** toggle the theme five times quickly → still one card (the same text restarts its
  time). Then trigger three different failures (theme toggle, diff layout, panel drag) and a fourth
  → at most 3 cards, the oldest is gone.
- [ ] **Never blocks:** with a card showing, type in a terminal and in the composer (keys still go
  there; the card never takes focus), click the pane and the sidebar next to the card (works); only
  the card itself swallows a click. Open a dialog (the command palette or Ask AI) with a card showing
  → the card is drawn above the shade, Esc still
  closes the dialog.
- [ ] **Long text and scale:** a long error (Git → Push to a remote that rejects with a long hook
  message) → the card keeps its width and shows at most 4 lines. Set `[ui] font_size = 18` → the
  card widens with the text; no clipping. Light theme: icon, text and ✕ are readable on the card.
- [ ] **Silent failures now visible:** paste a clipboard image over 10 MiB into a terminal pane and
  into the composer → "The image is over 10 MiB, so it was not attached."; Share → Follow in Zed
  with `zed` removed from PATH, let an agent edit a file → one card "Cannot follow in Zed: …" (not
  one per edit); open Undo task on a card, press Esc at once while it runs and make it fail (e.g. a
  file locked by another program) → "Undo failed: …"; Git view → Push, switch the Git view to another
  worktree or repo (target chooser) before it answers and let it fail → "Push failed: …" (switching
  workspace keeps the old view, so its error waits there instead). Worktree dialog → Merge a branch
  that conflicts, Esc while it runs → "Merge stopped: N files conflict (…)". A ✕ on a queued text
  of a session whose text was just written shows nothing (not an error).
- [ ] **Kept in place:** Phone access → Start with a read-only `settings.toml` → the error row stays
  inside the dialog (and no toast); a failed commit still shows under the commit box; `Cannot
  start agent` still shows in the tab bar.

### To verify — 2026-10-15 Agent logos in chips (ADR 0058)

- [ ] **Logos (dark + light):** claude, codex, copilot and omp sessions show their real logo (no
  border) in the sidebar row (full + compact), tab, board card, session panel and
  the agent menu; the four look about the same size and sit centered. Other profiles (pwsh, Git
  Bash, shells, your own) keep the bordered glyph/letter chip.
- [ ] **States:** a working agent's row chip gets the accent fill and working ring with the logo
  in accent text; a colored pane gets a 2 px line of its color at its top.

### To verify — 2026-10-15 Drag to reorder tabs and sidebar rows, Close others / to the right

- [ ] **Drag (dark + light):** drag a tab along the strip and a row in AGENTS / TERMINAL / RUN →
  a small chip with the title follows the pointer (just right of it), the item stays dim in its
  place, the cursor is a closed hand, and a 2 px accent line sits in the gap where it will land
  (left/right half of a tab, top/bottom half of a row picks the side). No line beside the item
  itself. Release → it moves there; release outside the strip/sidebar → nothing moves.
- [ ] **Pin groups:** a pinned tab only moves among pinned tabs, an unpinned one among unpinned.
- [ ] **Tab menu:** right-click a middle tab → "Close others" and "Close tabs to the right" close
  the unpinned tabs besides / after it, it becomes active, pinned tabs stay. With nothing to
  close the item is dimmed. A running agent among them asks once.

### To verify — 2026-10-14 Hooks run the daemon's own mk

- [ ] **Reinstall integrations first:** `& "$env:LOCALAPPDATA\Programs\Mkrew\bin\mk.exe" integration install omp`
  (and `claude`, `codex`, `copilot` if used). `mk integration status <agent>` → `installed`.
- [ ] **omp resumes:** open an omp pane, send one prompt → the session has a native id
  (`sqlite3 %APPDATA%\mkrew\mkrew.db "select native_session_id from session order by started_at desc limit 1"`
  is not empty). `mk daemon stop`, reopen Mkrew → the pane resumes the same conversation.
- [ ] **Stale mk on PATH:** with an old `mk` first on `PATH`, a new omp/Claude pane still gets a
  native id; `%APPDATA%\mkrew\logs\hook.log` gets no new line.
- [ ] **Claude Code exec form:** a Claude pane turns busy/idle with the new hooks (needs a Claude
  Code with exec-form hook support).

### To verify — 2026-10-14 Installer stops only its own daemon

- [ ] **Upgrade in place:** with Mkrew running from `%LOCALAPPDATA%\Programs\Mkrew`, run the new
  setup over it → it finishes without "files in use"; reopen Mkrew → panes resume. (The first
  upgrade from 0.1.5 uses the old `mk`, which stops the daemon the old way.)
- [ ] **Uninstall of the smoke copy removed the real install's "Apps & features" entry** (shared
  AppId). Repair: rerun the real setup over `%LOCALAPPDATA%\Programs\Mkrew`.

### To verify — 2026-10-14 Sidebar filter row matches the tab strip

- [ ] **Visual (dark + light):** the sidebar's filter row (search field, ⌫, ⌄/›, +) is exactly as
  tall as the tab strip to its right (`TAB_STRIP_HEIGHT`), and its bottom divider lines up with
  the tab strip's; the All / Working / Needs you control sits below it with 8 px around.

### To verify — 2026-10-14 Thread view in the session panel (ADR 0057)

- [ ] **Prerequisite:** the Thread section needs a `[usage]` block in the installed agent
  profiles. Profiles seeded before usage existed (in `%APPDATA%\mkrew\agents\`) lack it: copy
  the `[usage]` block from the repo's `agents/claude.toml`, `codex.toml` and `omp.toml`, then
  restart the daemon.
- [ ] **Live (dark + light):** open the panel (`Ctrl+Shift+Y`) on a running Claude pane, then on
  an omp pane (a profile with `[usage]` and a session id) → a "Thread" section fills the panel
  under the cards: your prompts on card blocks, the agent's text as Markdown, `▸ +N tool calls`
  rows. Send a prompt → the turn and its tool rows appear within about a second; "Working…"
  ends the list and goes away when the agent stops. A shell pane, or an agent with no `[usage]`
  / no session id yet, shows no Thread section.
- [ ] **Tool groups:** click `▸ +N tool calls` → `▾` and one line per call (name + target,
  cut with `…`); click again → collapsed. The open state stays while new turns arrive.
- [ ] **Scrolling:** scroll up while the agent runs → the position stays; scroll back to the
  bottom → the list follows new text again.
- [ ] **No cost when hidden:** close the panel (or focus another pane) → no CPU use from
  `mkrew-ui.exe` at idle (Task Manager); open it again → the thread is back.
- [ ] **Long session:** open the panel on a session with a transcript over 4 MiB → it appears
  fast, with at most 20 turns and a muted "Earlier turns: Open transcript" on top; click it →
  the transcript opens in Zed.
- [ ] **Text size:** the Markdown text (headings, lists, code) fits the 240–560 px panel and is
  not larger than the cards' text. If headings look too big, say so: the fallback is plain
  wrapped text.

### To verify — 2026-10-14 Resume from History (ADR 0055)

- [ ] **Restart the daemon first** (protocol 42).
- [ ] **History (dark + light):** pick a finished Claude / Codex / omp session → a primary
  `▶ Resume` button sits left of Close; its tooltip shows `Enter`. Click it (or press Enter) →
  the dialog closes, Terminals shows a new pane next to the focused one (or fills an empty tab),
  the agent reopens the old conversation, and **typing goes straight into the new pane**.
- [ ] **Disabled:** a shell / run session, or an agent without hooks (no session id) → Resume is
  faded; hovering it says why. Resume an agent whose conversation already runs again → an error
  row "Cannot resume: … already running" under the title.

### To verify — 2026-10-14 Toasts after the daemon crash fix (COM MTA kept alive)

- [ ] **Windows toast:** after installing the new build, let an agent reach `done` (and one
  `needs_input`) → a toast still appears, with sound when `notify.sound` is on. Click it → Mkrew
  focuses that session. Over the next days the daemon no longer crashes (Event Viewer → Windows
  Logs → Application: no `APPCRASH` for `mkrew-daemon.exe`).

### To verify — 2026-10-14 Workspace chevron only folds

- [ ] **Sidebar:** with workspace A shown, click the `›` / `⌄` of workspace B → B expands or
  collapses, A stays shown (tabs, highlight unchanged). Click B's name → B is shown.

### To verify — 2026-10-14 Finished agents stay highlighted until viewed

- [ ] **Sidebar (dark + light, full + compact):** let an agent finish while another pane is
  focused (or the window is in the background) → its row gets a soft green tint, bold title and
  `✓`, also when it ends as idle (no `done` hook). Click the row → back to a normal row. A shell
  going quiet, or an agent you were watching, is never highlighted.

### To verify — 2026-10-14 Single-pane tab shows the session title

- [ ] **Tab name (dark + light):** a `Terminal` / `Terminal N` tab with one pane (or a zoomed
  pane) shows that session's title (your name, else the agent's terminal title), cut with `…`
  when long, full title on hover. Split it → ADR 0106: the tab shows the focused pane's title and follows the focus (panes have no header).
  A tab you renamed (e.g. `Backend`) keeps its name; an untitled session keeps
  `Terminal N`.
- [ ] **Rename:** double-click such a tab (or F2) → the field sits in the tab's place and renames
  the session; a split tab's double-click still renames the tab.

### To verify — 2026-10-14 Sidebar groups AGENTS / TERMINAL / RUN, drag to reorder, `Run` tab

- [ ] **Restart the daemon first** (protocol 41, migration 0019: the old `run` tab becomes `Run`).
- [ ] **Groups (dark + light):** a workspace with agents, shells and run commands shows
  `⌄ AGENTS n`, `⌄ TERMINAL n`, `⌄ RUN n` labels (gray chevron, no category icon) with space between groups; a workspace with only
  agents shows no label.
- [ ] **Drag:** drag an agent row onto another agent row → it takes that place (target row tinted
  while hovered) and keeps it after an app/daemon restart; a terminal row cannot be dropped on an
  agent or run row; dragging a RUN command reorders the config (Run setup shows the new order).
  No drag while the filter or a chip is active. A new session appears on top of its group.
- [ ] **Fold:** hovering a group label shows a hover background; `⌄` is always visible; a click folds the group to
  its label (`›`, count kept), a second click shows the rows again. Folding is per
  workspace and lasts until the app restarts; a filter shows all matches regardless.

### To verify — 2026-10-13 Simpler Terminals screen (ADR 0054, docs/terminals-simplify-checklist.md)

- [ ] **Look (dark + light):** title bar, sidebar, tab strip and panes match ADR 0054; no
  status bar; title bar icons are gray; color only on status (run pill, dots, amber counts).
- [ ] **Run pill:** with servers running it reads `● 2 running :port ▾`; the menu's per-command
  ↻ / ■, Restart all, Stop all, Show Run tab and Run setup… work; all stopped → `Run ▾` with
  Start all; a workspace without commands → Run setup… saves and runs.
- [ ] **Sidebar:** `/` focuses the filter (not while typing in a terminal); × clears it; the RUN
  group lists commands with ports and opens a running one's pane; "N empty workspaces" expands and
  its rows open their workspace; footer Inbox jumps to the next entry; compact toggle works.
- [ ] **Panes:** every pane, a single one too, has the compact header with its pill, Share and ctx % (superseded by ADR 0106: no pill in a tab strip);
  F2 renames it there; split panes show no accent line on the focused pane;
  the active tab is a solid `selected` chip (superseded by ADR 0106: no 2 px accent line along its bottom).
- [ ] **Reading width:** an agent pane wraps at about 130 columns, centered; 📖 switches it to full
  width and back (the agent redraws); shells stay full width; `[ui] reading_width = false` makes
  agents start full width.
- [ ] **Voice:** with the sidebar hidden, recording still shows its meter in the title bar.

### To verify — 2026-10-15 RUN row controls, "exited" text, Run setup redesign

- [ ] **Sidebar RUN (dark + light):** a running command's row shows its ports; hovering it shows
  ↻ Restart and a red ■ Stop, both work without opening the pane. A run whose command left the
  config shows ■ only. A stopped/exited row shows ▶ on hover. Hovering the `RUN` label while
  anything runs shows ↻ Restart all and a red ■ Stop all at its right; clicking them does not
  fold the group, and the label keeps its height. Nothing running: no buttons there.
- [ ] **Run menu stays open:** in the Run pill's menu, ↻ / ■ on a row, Restart all, Stop all and
  Start all keep the menu open and its rows update; a click outside closes it.
- [ ] **Exited:** stop a run (or Ctrl+C it): the Run menu row, the pill tooltip and the sidebar
  tooltip say just `exited`, no number.
- [ ] **Run setup look (dark + light):** header `▶ Run setup · <workspace>` with a muted line
  under it; each card has a number chip, its name (or muted "New command"), icon Duplicate /
  Remove at its top right; Command and Env in the terminal font; "+ Add command" is a full-width
  row under the last card; footer: "Start with the daemon" left, Cancel / Save right, above a
  hairline.

### To verify — 2026-10-13 Run setup: Add command scrolls, card titles, scroll bar

- [ ] **Run setup (dark + light):** with 2+ commands, "Add command" scrolls the list to the new
  empty card ("New command" title, name focused); Duplicate and Tab into a hidden card scroll too.
  Each card's top shows its name (or "New command"). A thumb on the list's right edge scrolls when
  the cards overflow and is hidden when they fit. At 8 commands, Add shows the limit.

### To verify — 2026-10-13 Mkrew web extras (plan docs/superpowers/plans/2026-10-13-mobile-web-extras.md)

- [ ] **Icon:** remove the old Home Screen bookmark, open the link in Safari, Share → Add to Home
  Screen: the preview and the Home Screen show the Mkrew lanes icon (not a page screenshot).
- [ ] **Stop:** open a running Claude session, tap the square button → "Stop session …?" → OK:
  within a few seconds the pill shows "Exited", and the desktop pane shows the session ended.
  Cancel leaves it running.
- [ ] **Quick replies:** send "continue" from the Reply box, open another session: the chip
  "continue" leads the row; tapping it sends at once and the keyboard does not jump.
- [ ] **Ended sessions:** a session that ended in the last hours is listed (✕, muted, "2h") below
  the live ones; opening it shows the end of its output at its own width and "Session ended".
  A session that ended yesterday morning is gone from the list.

### To verify — 2026-10-12 Phone access from the UI (plan docs/superpowers/plans/2026-10-12-phone-access-ui.md, ADR 0053)

- [ ] **Dialog, dark and light:** palette → "Global: Phone access…" opens (superseded by ADR 0106: the title bar phone icon is gone)
  "Phone access". Check Off / On / `✕ Not running` rows, the Tailscale row, the QR panel (dark
  modules on white in both themes), the link line and Copy link in dark and light; no clipped text at
  the 520 px width; Esc closes.
- [ ] **Start → icon accent:** Start → the row shows "Starting…" then `● On`, the title bar icon turns
  accent and its tooltip reads "Phone access: on"; Stop → `○ Off`, muted icon, "Phone access: off".
  Close Mkrew and sign out and in again, then open Mkrew: the icon is accent (the daemon started
  `mk web` again; phone access comes back whenever the daemon starts).
- [ ] **Scan:** with Tailscale set up, scan the QR with the iPhone camera → Safari opens the Mkrew
  page and shows Sessions (no token screen). Copy link pastes the same link.
- [ ] **Stop while the phone page is open:** Stop → within a few seconds the phone page shows "Can't
  reach Mkrew on <pc>. Retrying…" and does not come back until Start.
- [ ] **Set up on a PC without serve config:** `tailscale serve reset`, open the dialog → "Tailscale
  doesn't publish Mkrew yet" + Set up; click it → the button reads "Setting up…", then "✓ Tailscale
  serve is set up". Sign out of Tailscale → "Install and sign in to Tailscale first", no Set up.
- [ ] **Port in use:** run `mk web` by hand, then Start → `✕ Not running: <bind error>. Retrying…`;
  stop the hand-started one → the row becomes `● On` within about a minute.
- [ ] **Daemon killed:** with phone access on, End task on `mkrew-daemon` → `mk.exe` is gone too; the
  phone shows "Can't reach Mkrew…".

### To verify — 2026-10-12 Mkrew web on a phone (plan docs/superpowers/plans/2026-10-10-mobile-web.md)

- [ ] **Link:** with Phone access off, `tailscale serve --bg 8787`, then `mk web` prints `https://<pc>.<tailnet>.ts.net/#t=…`.
  Opening it on the iPhone (Safari) shows Sessions with "Needs you" on top, the PC name next to
  a green dot. Add to Home Screen, then open the icon: it connects without asking for the token.
- [ ] **Answer:** a Claude/Codex session asks a question on the PC → it shows under "Needs you"
  within a few seconds. Tap it: the terminal shows the question at the session's own width
  (small font, pinch-zoom works); the desktop pane keeps its size. Tap `y` / Enter or type a
  reply and Send: the agent continues; the keyboard stays open between quick keys. Swipe up on
  the terminal: it scrolls back through earlier output.
- [ ] **New agent:** + New agent → pick a workspace and Claude, type a prompt, Start → the
  session opens on the phone and a task card shows on the desktop board; an uninstalled agent
  is greyed "not installed".
- [ ] **Disconnect:** with Phone access off (a hand-started `mk web`), stop `mk web` → within seconds the banner "Can't reach Mkrew on <pc>.
  Retrying…" shows; start it again → the banner goes and an open session repaints.
- [ ] **Token:** with Phone access off, stop `mk web`, run `mk web --new-token` → the old Home Screen icon shows the token screen with
  "That token didn't work. Check it and try again."; pasting the new link (or token) connects.
- [ ] **Light and dark:** switch iOS appearance; colors follow it, the terminal stays dark.
- [ ] **Chrome on another computer in the tailnet:** the same link works; Ctrl+Enter sends.

### To verify — 2026-10-12 Lucide icons (ADR 0051, plan docs/superpowers/plans/2026-10-12-lucide-icons.md)

- [ ] **Icons (dark + light):** title bar (Board and Docs icons, Split, the sidebar and right panel toggles,
  title bar tabs: + ▾, tab ✕), sidebar header (+, collapse chevron, remove-idle),
  Git (repos ▾, fetch, ‹ ›, ⋯), Files
  (search row, find bar ▸ ↑ ↓ ✕), terminal find ✕, composer ✦ and queue ✕, Run (live ↻ ■, menu
  rows ↻ ■ ▶): every icon is drawn (no blank or box), centered, muted, same stroke weight.
- [ ] **Window controls (Windows):** hover close → red background and a white X; minimize and
  maximize hover show the soft background. Maximize (button, title bar double-click, Snap) →
  the middle icon becomes the restore icon; restore → a square again.
- [ ] **Hidden / disabled:** session ✕, workspace ⋯ and inactive-tab ✕ appear only on hover; the
  composer ✦ is faded while the prompt is being improved.
- [ ] **Chevrons:** workspace rows, Git group headers and History commits, Files tree folders, Run
  setup folders: chevrons flip on expand/collapse; names stay aligned between files and folders.
  Git Working: the change letters sit under the group header's text, the Staged hint too; an
  expanded History commit's files and notes start under its summary (with and without the lane
  graph), also at `[ui] font_size = 18`.
- [ ] **Font size:** set `[ui] font_size = 18`, restart: icons grow with the text and stay
  centered; nothing clips; the Run button's two halves keep one height.
- [ ] **Icons beside text (dark + light):** the title bar's `+ ▾` and split (superseded by ADR 0106: no tab strip, no Close pane icon, no `⋯` there);
  title bar Share (with `[features] share`); tab menu Turns…; title bar idle Run (▶ icon) and its ▾, switcher
  ▾; empty states (New agent, New shell, Add workspace, New task, Open prompts folder); card
  Undo / Changes / Compare / Run with… / Several agents…; Docs and Git Comment, Send to agent,
  Open in Zed; Files Review in Docs, Save, Find; Git Discard… (red icon), Push, Generate,
  `By: … ▾`; session panel Open transcript, Link plan…, Unlink; composer Prompts…; Run setup
  Duplicate, Remove, Add command, Up. Icon and text share one color and sit on one line.
- [ ] **Primary ↔ ghost:** edit a file → Save turns blue with a white icon, save → muted again.
  Select a card for Compare → white icon on blue. Run idle (blue, white ▶ and ▾) → start → quiet
  (muted ▾). Share while following → icon as bright as the text.

### To verify — 2026-10-12 sidebar marks, remove idle agents

- [ ] **Sidebar marks (dark + light):** idle agent rows show no `○`; a working agent shows one
  still dot in a narrow slot; chips of idle / working / `?` rows stay in one column. A shell
  you type in shows no mark, no time, and is not counted as working (summary, Working chip).
- [ ] **Remove idle agents:** with an idle agent, `⌫` appears left of `▾` in the sidebar header;
  click → "Remove N idle agents?" → Remove: they vanish from the sidebar and their panes close.

### To verify — 2026-10-12 Files tree on the right (ADR 0050)

- [ ] **Files layout (dark + light):** Restart the daemon first (protocol v39). Tree on the right of the file; the search row shows `⌕ Search
  files…` with the palette's Files shortcut and opens the palette on Files on click; `Ignored` toggles ignored
  files, looks pressed while on, its width never changes; ←/→/↑/↓, right-click, New file… still work.

### To verify — 2026-10-12 equalize panes, drag pane dividers, sidebar width

- [ ] **Equalize (dark + light):** Split right twice → 50/25/25. The split button `◫` menu shows
  "Equalize panes  Alt+Shift+0" under Split down; click it (or press Alt+Shift+0, or the palette's
  "Panes: Equalize pane sizes") → three equal columns. With a column split down inside, that column
  counts as one. Restart the app: the sizes stay.
- [ ] **Drag pane dividers:** hover the gap between two panes → resize cursor (↔ side by side,
  ↕ stacked) and a faint strip; drag it → the panes follow the pointer, never below 10 %; release
  → restart the app, the sizes stay. Zoomed pane (Ctrl+Shift+M): no dividers. Terminals redraw to
  the new size; check an agent TUI does not flicker badly while dragging.
- [ ] **Sidebar width:** drag the full sidebar's right edge → it follows the pointer between 200 and
  480 px (at most half the window); release → `settings.toml` gets `[ui] sidebar_width = …`;
  restart → same width. The compact rail and the session panel's edge (`inspector_width`) still
  work as before.

### To verify — 2026-10-12 task dialog caret, sidebar not redrawn by pane output

- [ ] **Caret (dark + light):** in the task dialog (Title and Prompt), ← / → / Ctrl+← / Home /
  End / ↑ / ↓ (Prompt) move the caret; typing, Backspace and Delete act there; Shift+arrows
  highlight, typing replaces it; Ctrl+C / Ctrl+X / Ctrl+V work. "From prompt…" types at the caret.
  Typing at the end of a long prompt still scrolls to the bottom.
- [ ] **Sidebar stays live (cached view):** with agents working, the sidebar's dots, `5s`/`17m`
  times, filter typing, chips, hover, right-click menus, pin, rename, color, collapse, the grip
  drag and the compact rail (Ctrl+Alt+B) all update at once, in dark and light, after a theme or
  font change too. While 2–3 agents print a lot, typing in the task dialog and the composer
  feels immediate.

### To verify — 2026-10-12 Run setup caret and Browse… (ADR 0048)

- [ ] **Caret (dark + light):** in Run setup, type a command, press ← / Ctrl+← / Home: the caret
  moves and typing, Backspace and Delete act there; Shift+arrows highlight part of the text,
  typing replaces it; Ctrl+C / Ctrl+X / Ctrl+V work. Spaces before the caret keep their width.
  Env: ↑ / ↓ move between lines. Other dialogs (task, composer, commit box) behave as before.
- [ ] **Browse… (dark + light):** Folder's `Browse…` lists the workspace's folders; clicking one
  opens it, `↑ Up` goes back, `Use this folder` (or Enter) fills Folder (`.` at the root). Env
  file's `Browse…` starts in the card's folder and shows `.env` (git-ignored, muted); clicking it
  fills the workspace-relative path, e.g. `EA-BE/.env` (ADR 0049). Esc closes only the picker.
- [ ] **Env file picker (EA, dark + light):** Env file `Browse…` starts in the card's folder and
  `↑ Up` reaches the workspace root; a card with folder `.worktrees/fix-alembic-heads/EA-BE` and
  env file `EA-BE/.env` starts there with the main `.env`.
- [ ] **Duplicate (dark + light):** in Run setup, Duplicate on BE adds `BE copy` below with the
  same fields and focuses its name; at 8 commands it shows the limit.

### To verify — 2026-10-11 title bar / sidebar / status bar polish

- [ ] **Title bar (dark + light), superseded by ADR 0106 (History is a palette command, `+ New ▾` is the tab area's `+ ▾`):** History is a `◷` icon button (tooltip "History: …", opens the
  dialog; glyph renders, not a box). "+ Agent" / "+ Shell" are one `+ New ▾` button: its dropdown
  lists Agent and Shell with their shortcuts; each starts its pane (switching to Terminals); a click
  outside, Esc-less shortcuts (Ctrl+Shift+P) and switching workspace close it. While a pane starts
  the button reads `Starting agent` / `Starting shell` with the dots.
- [ ] **Run color:** idle `▶ Run` and `▾` use the accent blue (the logo's), text readable in both
  themes; the warning text color still shows on an exited command.
- [ ] **Sidebar filter:** a muted `⌕` sits before `Filter sessions…` and before typed text; the
  caret and Ctrl+A highlight are not under it.
- [ ] **Status bar:** no elapsed time on the right for a focused agent; usage fields remain.

### To verify — 2026-10-11 gutter, graph, layouts (plan docs/superpowers/plans/2026-10-11-gutter-graph-layouts.md)

- [ ] **Files change gutter (dark + light):** open a tracked file; add, change and delete lines →
  green / amber bars and a short red mark appear ~150 ms after typing stops; the text never
  shifts; Save + stage the file in Git → the bars go; an untracked file has no bars; a file in a
  child repository (ADR 0029) uses that repository. On Windows with `core.autocrlf=true` an
  unchanged file shows no bars. Not seen on screen by the agent (headless).
- [ ] **History lane graph (dark + light):** Git → History (`h`) on a repo with merges → dots and
  lanes join across rows with no gaps; a merge opens a second lane that ends at its fork point;
  the expanded commit's files show the lanes running through; a linear repo shows one line; the
  selected row's fill does not hide the lines.
- [ ] **Layout menu (dark + light):** the split button opens Split right / Split down / Layouts
  with five drawings (2 columns, 2 rows, 3 columns, 1 + 2, 2 × 2) and Alt+Shift+1…5; picking
  2 × 2 on a one-pane tab starts three panes of the focused kind, the old pane stays top-left and
  keeps the focus; on a 3-pane tab the 2-pane layouts are greyed with a tooltip; the layout
  survives a UI restart. Note: the split button no longer splits on one click (Alt+Shift+= still
  does). Say so if you want the one-click split back.

### To verify — 2026-10-11 feature switches (ADR 0046)

- [ ] **Defaults off:** without `[features]` in `settings.toml`, the view rail has no Docs tab,
  Ctrl+Shift+3 does nothing, the palette has no `View: Docs` / `Agent: Turns…`, a `.md` file in
  Files has no "Review in Docs", the tab menu has no "Turns…".
- [ ] **Live switch:** add `[features]` `docs = true` and save → the Docs tab appears within ~1 s;
  set it back to `false` while on Docs → the workspace shows Terminals.
- [ ] **Turns:** `turns = true`, start a new agent session, let it edit a file → "Turns…" lists the
  turn with +/− counts and Restore works. With `turns = false`, no `refs/mkrew/turns/*` appear
  (`git for-each-ref refs/mkrew`) for new sessions.

### To verify — 2026-10-11 in-app confirmation dialogs (plan docs/superpowers/plans/2026-10-11-in-app-confirm-dialogs.md)

- [ ] **Look (dark and light):** close the pane of a running agent, close a tab with a running
  agent, ✕ a running session in the sidebar, Stop in the session panel, Delete in Edit task,
  Remove workspace, and leave an edited file in Files. Each shows a Mkrew card over a dimmed
  window (no Windows message box). Destructive answers (Kill session, Remove, Delete, Stop
  session) are red; Save is the accent button; Cancel is on the left.
- [ ] **Keys:** Esc = Cancel; Tab / → / ← / Shift+Tab move the ring and wrap; Enter and Space
  pick the ringed button. A click on the dim area does nothing. Holding Enter (e.g. from the
  palette's Remove workspace) does not answer the prompt. Alt+F4 still closes the window and
  Alt+Space still opens the system menu; with unsaved Files changes, Alt+F4 during a prompt
  does nothing until the prompt is answered.
- [ ] **Keyboard stays in the prompt:** open the close-pane prompt while another agent is
  starting; Esc still closes the prompt (it never reaches a terminal). After Cancel, typing
  goes to the pane that had focus before.
- [ ] **Over the task dialog:** Edit task → Delete → Cancel: the task dialog is still open and
  its fields take typing; Esc then closes the task dialog.
- [ ] **Unsaved on close:** edit a file in Files, close the window: the in-app "Save changes to
  …?" shows; Cancel keeps the window; Don't save closes it.
- [ ] **Long text:** a deep file path in the save prompt and a long workspace name in Remove
  wrap inside the card at `[ui] font_size = 18`; the buttons stay on one row and visible.
- [ ] **Title bar:** while a prompt is open, the ─ □ ✕ window buttons and dragging the title bar
  behave acceptably (note what happens).

### To verify — 2026-10-11 Git tab redesign (checklist docs/git-tab-redesign-checklist.md)

Build, clippy and tests pass; the app starts and connects. The Git tab itself was not clicked
through by the agent. Check in dark and light:

- [ ] **Side panel:** repo strip (EA-BE / EA-FE tabs, amber dot, ▾ menu with search), branch
  header (Fetch icon, Push N, tracking line), Working N / Vs. base / History, Filter files, By: ▾
  menu, Staged / Changes / Untracked headers (fold, Stage all on hover), 30 px rows, commit box
  (0 / 72 counter, Generate, readable disabled Commit), clean state card.
- [ ] **Diff toolbar:** ‹ › with "1 / 6", status badge, `folder / name`, Unified | Split, Wrap
  (survives a restart), Open in Zed, red Discard…, primary Stage file, ⋯ (Comment, Send to agent).
- [ ] **Diff body:** long lines wrap (Wrap on) or scroll sideways (Wrap off); hunk headers with
  Stage hunk; "no newline at end of file" pill; Split hatch on one-sided rows, halves stay aligned
  when wrapped.
- [ ] **Selection bar:** click a line (Shift+click extends) → bar under it with Comment
  (Ctrl+Alt+M), Send to agent, Clear; Esc clears; the Discard dialog preview still renders.

### To verify — 2026-10-10 large-file split (plan docs/superpowers/plans/2026-10-10-split-large-files.md)

Structure-only refactor (main.rs → `crates/mkrew-ui/src/shell/`, daemon tests and nine inline test modules split). Tests, clippy and a verbatim-move check passed. Please click through once: Board (drag a card), Docs (open, comment), Files (open, find, edit, save), Git (stage, diff split/unified, commit box), palette, quick open, peek, a run, the worktree/turns/history dialogs, theme toggle, compact sidebar. Expected: everything behaves exactly as before.

### To verify — 2026-10-10 voice input (plan docs/superpowers/plans/2026-10-10-voice-input.md)

- [ ] **Setup:** run `setx GROQ_API_KEY gsk_…` in a terminal, then quit and restart Mkrew. In
  Windows Settings → Privacy → Microphone, "Let desktop apps access your microphone" is on.
- [ ] **Composer:** open the composer (Ctrl+Shift+Enter) and press Ctrl+Shift+D. The status bar
  shows five bars and `0:01 · Ctrl+Shift+D stops`, counting up. Say "Sửa lỗi đăng nhập rồi chạy
  test lại": the bars rise while you talk and sink to a flat line when you pause.
  Press Ctrl+Shift+D: the status bar shows the three moving dots and `Transcribing`. Then the
  Vietnamese text, with diacritics, appears at the end of the draft and the status item
  disappears.
- [ ] **Meter look:** the bars and dots read clearly in both dark and light themes, line up
  with the status bar text, and the bar does not jump in height while recording.
- [ ] **Accented English and mixed:** repeat with "Please refactor the login handler and add a
  test", then "Commit cái này rồi push lên branch main". English words stay English.
- [ ] **Terminal:** focus an agent pane and dictate a sentence. It appears in the agent's input
  as one paste and is **not** sent (no Enter).
- [ ] **Other fields:** dictate into the task dialog prompt, the Git commit box, the sidebar
  filter and the Files editor. The text lands in the focused one.
- [ ] **No target:** focus the Git file list and dictate. Nothing is staged or toggled, and the
  status bar says the text is on the clipboard. Ctrl+V pastes it into any field.
- [ ] **Slips:** press Ctrl+Shift+D twice quickly → `✕ Voice: too short…`. Record 3 s of silence
  → `✕ Voice: heard nothing…`. Nothing is typed in either case.
- [ ] **Errors:** run `setx GROQ_API_KEY ""` and restart → `✕ Voice: set the GROQ_API_KEY
  environment variable…`, and no recording starts. A wrong key gives `✕ Voice: HTTP 401: Invalid
  API Key`. With Wi-Fi off: `✕ Voice: cannot reach …`.
- [ ] **Auto stop:** set `[voice] max_seconds = 5` in settings.toml, start recording and keep
  talking. After 5 s it stops and transcribes by itself.
- [ ] **Other provider:** set `[voice] base_url = "https://api.openai.com/v1"`,
  `model = "gpt-4o-mini-transcribe"` and `api_key_env = "OPENAI_API_KEY"` (with that variable
  set). Voice input works the same.
- [ ] **Focus moved:** start dictating in the composer, stop, then click the Git file list while
  `Transcribing` shows. Nothing is staged or toggled; the text is on the clipboard and the
  status bar says so.
- [ ] **Broken settings:** put an invalid line in settings.toml, then press Ctrl+Shift+D. The
  status bar shows `✕ Voice: …` naming the file and line, and no recording starts.
- [ ] **Exited pane:** focus a pane whose session has exited and dictate. The text is on the
  clipboard.
- [ ] **Terminal find bar:** press Ctrl+F in a pane and dictate. The text lands in the find
  query, not in the agent.

### To verify — 2026-10-10 "Starting agent" loading mark

- [ ] **Loading mark (dark and light):** + Agent (title bar), New agent (empty tab) and
  Ctrl+Shift+A / Alt+Shift+A: until the pane shows, the clicked button reads `Starting agent`
  with the three loading dots taking turns, the other (+ Shell) is faded; clicking again or the
  shortcut does not start a second agent. Same with + Shell (`Starting shell`). A spawn error
  (e.g. rename the agent's exe) brings the buttons back with the error in the tab bar.
- [ ] **Faster cold start (optional, admin):** most of the ~2 s is Windows Defender scanning the
  225 MB `omp.exe` / 260 MB `claude.exe` on their first start (measured: 1.6 s first spawn, 11 ms
  after). `Add-MpPreference -ExclusionProcess omp.exe,claude.exe` cuts it, at some security cost.

### To verify — 2026-10-10 file viewer scroll bar and large files (plan docs/superpowers/plans/2026-10-10-file-viewer-scroll.md)

- [ ] **Editor bar (dark and light):** open a long source file in Files. A thin rounded thumb
  sits on the right edge; its size is the visible share; it moves as you scroll with the wheel,
  PgDn, Ctrl+End and Find (Enter).
- [ ] **Drag:** click in the text (the editor has focus), then drag the thumb up and down, also
  with the pointer over the text and outside the window, and release there. Only scrolling
  happens: the caret does not move, nothing gets selected, and the thumb goes back to its idle
  color on release. Pressing the track above or below the thumb jumps there.
- [ ] **Short file:** a file that fits on screen shows no bar; a click at the far right end of a
  long line still puts the caret there.
- [ ] **Large Markdown (the reported lag):** in Files, open
  `docs/superpowers/plans/2026-10-10-inbox-perf.md` (about 6,400 lines). The preview shows within
  about a second. Wheel, PgDn and thumb drag scroll smoothly, side by side with Zed. The thumb
  reaches the very end and the last block is fully visible. Same file in Source: smooth too.
  Same in the Docs view.
- [ ] **Keeps its place:** scroll to the middle of a `.md` preview and let an agent (or Zed) save
  the file: the page updates and stays where it was. Open another `.md`: it starts at the top.
- [ ] **Resize:** with that large preview open, resize the window and drag the session panel's
  edge: it stays usable, and afterwards the column is centered and the thumb matches the
  position.
- [ ] **Diagrams:** a `.md` with a mermaid block lower down. Scroll to it: it appears without the
  page jumping; the thumb keeps its size.
- [ ] **Docs picking:** in the Docs preview, click a block: it highlights and the comment margin
  offers to comment on its lines; Shift+click extends; hover shows the hover band. Dark and
  light.
- [ ] **Large source file:** open a 1 MB or larger source file in Files (not Markdown). Type, hold
  an arrow key, scroll and drag the thumb: smooth, no per-frame stall. The horizontal scroll
  width still fits the widest line (a very long line scrolls fully; after deleting it the width
  shrinks; a line with tabs scrolls as wide as it looks).

### To verify — 2026-10-10 sidebar session rows

- [ ] **Rows (dark and light):** an omp session's row shows its title without `omp · ` and
  without the leading `π`; the selected row looks the same (one line, title only, no second `omp` line). A terminal
  row (PowerShell…) still shows `powershell · title`. Times (`5s`, `43m`, `1h 5m`) end in one
  right-aligned column; rows without a time keep the same title width. Existing titles update
  on the next title change of the agent.

### To verify — 2026-10-10 compact sidebar (plan docs/superpowers/plans/2026-10-10-compact-sidebar.md)

- [ ] **Toggle:** Ctrl+Alt+B (also with a terminal focused), the status bar's `⇤` and the palette's
  "Global: Toggle compact sidebar" switch full width ↔ the rail; the icon flips `⇤` / `⇥` and its
  tooltip "Compact sidebar" / "Expand sidebar" shows Ctrl+Alt+B; panes re-wrap. `◧` /
  Ctrl+Shift+B still hide and show; hidden → Ctrl+Alt+B shows the rail; rail → hide → show
  returns the rail. After a restart the sidebar is full width.
- [ ] **Rail content (dark and light):** each workspace shows its avatar in its color, `?` in the
  needs-input color while a session asks, else its working count; the active workspace and the
  focused session are highlighted; session rows show a still working dot / status glyph and the agent
  chip; the `⇤` / `⇥` glyphs render (not boxes). Nothing is clipped at `[ui] font_size = 18`.
- [ ] **Tooltips:** hover a session with a long title → `claude · <the full title>` and
  `working · 2m` on a second line; a session without a title → agent and status only. Hover a
  workspace → name, summary (if any) and folder. No peek opens on hover in the rail.
- [ ] **Clicks and menus from the rail:** click a workspace → shown; click the shown one →
  collapses/expands its sessions; right-click → the workspace menu opens fully visible; click a
  session → its pane; right-click a session → the pane menu; `+` adds a workspace.
- [ ] **Filter and keyboard:** type in the filter and pick `Working`, keep the filter focused, press
  Ctrl+Alt+B → the filter text and chip are gone, every workspace shows and the open ones list
  all their live sessions; typing goes to the focused terminal (not to
  an invisible filter); same when clicking `⇤` instead. Ctrl+Shift+Space in the rail → the peek
  opens beside the row and reply / Esc work.
- [ ] **◧ with the filter focused:** type in the filter, click `◧` with the mouse → the sidebar
  hides and typing goes to the focused terminal, and shortcuts (Ctrl+Shift+1, Ctrl+Alt+B) work
  (before: the keyboard stayed in the hidden filter until a pane was clicked).

### To verify — 2026-10-10 inbox: redesign (plan docs/superpowers/plans/2026-10-10-inbox-redesign.md)

- [ ] **Run colors:** in light and dark, with a workspace that has two run commands:
  - Idle: `▶ Run` and `▾` are accent blue (text readable). Hover dims them slightly.
  - Running: `↻` is amber and `■` red; hovering each shows a faint amber / red fill and keeps the glyph color.
  - Open `▾`: the row `↻` is amber, `■` red, `▶` green; hovering shows the same tints (visible on the panel in both themes).

- [ ] **Title bar, window (Windows):** `cargo run -p mkrew-ui` (or the installed app). One 44 px bar on top, no OS title bar:
  - Drag the empty part of the bar → the window moves. Double-click it → maximizes; again → restores.
  - Hover □ (also when maximized, then ❐) → the Windows 11 Snap Layouts flyout shows; pick a layout → the window snaps. Click □ → maximize / restore; ─ minimizes; ✕ closes (terminals keep running in the daemon); ✕ is red on hover.
  - Resize from all four edges and all four corners, including the top edge (a thin strip at the very top) and the top-right corner next to ✕. Try at 100 % and 150 % display scaling.
  - Drag it down from maximized → restores under the cursor. Win+Arrow keys work. Minimum size stops at 1100 × 560 with nothing overlapping; a long workspace name / branch truncate with `…`.
  - F11: full screen hides ─ □ ✕; F11 again brings them back.
  - Open a dialog (Ctrl+Shift+P palette, a task dialog with some typed text): the shade covers the sidebar and main area but not the title bar. Drag, double-click and ─ □ ✕ still work; the logo, workspace name, branch chip, views, theme toggle, History, + Agent / + Shell and Run do nothing (no hover) and the dialog keeps its text and focus; Esc closes the dialog, then they work again.
  - With the daemon stopped (no workspace shown): the logo, drag area and ─ □ ✕ still show and work.
- [ ] **Title bar, macOS / Linux (if available):** macOS: traffic lights sit at the left (not over the logo), dragging the bar moves the window, double-click zooms or minimizes as System Settings says. Linux: the OS title bar is there and the Mkrew bar below it has no ─ □ ✕.
- [ ] **Workspace switcher:** click the workspace name ▾ → every workspace with its avatar, ✓ on the shown one; click another → switches (sidebar highlight, tabs, branch chip follow) and the dropdown closes; click outside / Esc-less outside click closes it; "Add workspace…" opens the folder picker. Alt+1/Alt+2 and sidebar clicks still switch and close an open dropdown.
- [ ] **Branch chip and `Git N` badge:**
  - A workspace that is one repo (branch `master`) → `⎇ master`; edit a file → `Git 1` appears within about a second; stage + edit the same file again → still `Git 1`; add an untracked file → `Git 2`; commit everything → the badge disappears.
  - A folder holding `fe/` and `be/` repos, no `.git` at the root → `⎇ 2 repos`; hovering lists `fe — main · 1a2b3c4` and `be — …`; change one file in each → `Git 2`; a click on the chip opens the Git view.
  - A folder with a single child repo → `⎇ <its branch>`. A folder with no repository → no chip and no badge (the bar is not blank otherwise).
  - Detached HEAD (`git checkout <hash>`) → `⎇ detached`.
  - Switch workspaces back and forth: each shows its own branch; with the Terminals view shown (Git view never opened), a commit made in a terminal updates the chip.
- [ ] **Layout after the title bar:** sidebar header is "Workspaces +" (no logo), the sidebar and the main area reach the window bottom, no clipped tab strip; the Peek popover, quick open and the palette still open centered and the Run ▾ menu and the workspace menu (⋯) still drop below their buttons.
- [ ] **Usage cache split (Claude, Codex):** after one turn in each, restart the daemon, run another
  turn, hover the composer's `ctx N%`: the text reads `… tokens used (X in, Y cached, Z out)`, `X`
  is small (fresh input only) and `Y` is most of the input. `ctx N%` and the total on the task
  card equal what they were before this change for the same session (compare with
  Claude `/context` and Codex `/status`). A session that had no turn end since the upgrade still
  shows its old `ctx` and total, with no `cached` in the hover. The model name is not shown yet
  (the status bar of a later task shows it).
- [ ] **omp usage:** run `mk integration install omp` if not done, start an omp agent pane, finish one
  turn: the composer shows `ctx N%` and a token total on the task card. If it only
  appears after the NEXT turn, omp's turn-end hook fires before the last line is flushed: note it
  here (the reader keeps its offset, so nothing is lost). Interrupt a turn with Esc: ctx % and total
  do not drop to 0. Compare `ctx N%` with omp's own context figure. `context_window` in
  `agents/omp.toml` is 200000 for every model: set your model's real window in your profile copy
  and check the percentage follows.
- [ ] **Status bar:** a thin bar sits at the bottom in every view (Board, Terminals, Docs, Files,
  Git), in dark and light; nothing overlaps the dialogs; the `◧` glyph renders (not a box); with a
  dialog open the bar's `◧` and Inbox text do nothing.
- [ ] **Toggle sidebar:** the `◧` button, Ctrl+Shift+B (also with a terminal focused) and the
  palette's "Global: Toggle sidebar" hide and show the sidebar; panes fill the width and the shell
  inside re-wraps; the tooltip flips between "Hide sidebar" and "Show sidebar"; the sidebar is back
  after a restart (not remembered).
- [ ] **Status bar Inbox:** with nothing waiting it reads `Inbox clear` (no pointer, no click);
  when an agent asks a question it reads `1 needs you` in amber; clicking it jumps to that pane
  like Ctrl+Shift+I; focusing a done pane makes it count down.
- [ ] **Status bar git:** one repo → the 7-char HEAD hash (hover: `branch · hash`); a folder with
  no `.git` holding two repos → `2 repos`, hover lists both; with one child repo it shows that
  hash; a new repo with no commit shows nothing; after `git commit` the hash changes without
  reopening the Git view.
- [ ] **Status bar agent fields:** focus a claude / codex / omp pane: after a turn the bar shows
  the context meter and `ctx N%`, `in … · out …`, cache and the model (no elapsed time; the tab
  tooltip's `Working · 12s` still counts up). A fresh
  agent with no turn yet shows no usage fields at all (no `0`). A shell pane, and the Board / Docs
  / Files / Git views, show none. An agent whose profile has no `[usage]` shows no usage fields.
- [ ] **Status bar redraw:** with Task Manager open and every pane idle, the app's CPU stays at
  zero (the bar adds no timer).
- [ ] **Hidden sidebar and its popovers:** hide the sidebar, then (a) Ctrl+Shift+Space (or the
  palette's Peek) → the sidebar comes back with the peek open and typing/Esc work; (b) with a peek
  focused press Ctrl+Shift+B → the sidebar hides, the peek closes and the terminal gets the
  keyboard back; (c) with no default agent set, + Agent while hidden → the sidebar returns with the
  workspace menu open (not an invisible stuck focus).
- [ ] **Change color stays put:** with workspace A shown, right-click workspace B (or its `⋯`) →
  pick a color. The view stays on A (no switch to B, no session opened), the menu closes, B's
  avatar takes the color. Repeat with the menu sitting over session rows of B and over A's rows;
  also click the menu's padding and a separator: nothing behind reacts. The Run menu (▾), the
  workspace switcher, "Run with…" and "Several agents…" still close on a click outside.
- [ ] **Workspace palette:** the workspace menu shows 9 swatches + "no color"; in dark and in light
  every swatch is easy to tell from its neighbours and visible on the menu background; give
  workspaces 3 neighbouring colors (e.g. red, orange, yellow) and check the sidebar avatars (letter
  on a tint) are distinct and the letters stay readable on the hovered and the selected row. A
  workspace that was `teal`/`pink`/… before keeps its color (a new shade of the same name).
- [ ] **Sidebar filter and chips:** `Filter sessions…` at the top; type a workspace name, an agent
  name and part of a session title: only matching sessions show, in open workspaces, others vanish;
  two words match across fields; Backspace, Ctrl+Backspace, Ctrl+A and paste work; Esc clears it and
  gives the keyboard back to the terminal; an unmatched text shows "No sessions match."; Vietnamese
  Telex typing works. Chips `All N` / `Working N` / `Needs you N` show the right numbers and narrow
  the list; `Needs you` matches the status bar's "N need you" (needs input + done not yet viewed;
  focusing a done pane counts it down).
- [ ] **No Inbox card:** nothing sits under the workspace list; hovering a session row still opens
  the peek popover; Ctrl+Shift+Space peeks the first session that needs you even when its
  workspace is collapsed or the filter hides it (the sidebar opens it), ↑ / ↓ cycle, Esc closes.
- [ ] **Peek leaves with its row:** chip `Needs you`, hover a needs-input row, click the reply field,
  send `y`: the session turns working, its row leaves the list and the peek closes with the keyboard
  back in the terminal (no invisible popover holding the keys). Typing in the sidebar filter with
  AltGr characters types them (no tab switch).
- [ ] **Sidebar header and rows:** `+` adds a workspace; the `▾`/`▸` button collapses or expands
  all (its tooltip flips); the workspace row says `1 working` / `2 idle` (no token total) and
  keeps the amber `?` when something needs input; a session row shows only the time (`17m`) on
  the right (none for needs-input / done), the status icon hover still explains the state; the
  selected row shows the session title on a second line (rows without a title stay one line), the
  row does not jump in height otherwise.
- [ ] **Tab strip (item 5):** each tab shows an icon before its status mark: the agent's badge chip
  for an agent pane, `>_` for a shell, nothing for a tab with no panes; a tab with two panes shows
  the icon of the pane that has focus and changes when you focus the other. The status mark still
  shows the most urgent pane. `+`, `◫` and `⋯` sit at the right end (check the `◫` glyph is not a
  box). `+` makes a tab; `◫` splits the focused pane to the right (same as Alt+Shift+=).
- [ ] **Tab menu:** `⋯` and a right-click on any tab (also an inactive one) open Split right / Split
  down / Rename / Close with their shortcuts; the clicked tab becomes active; Rename edits that
  tab's title inline; Close closes that tab; a click outside closes the menu.
- [ ] **Shortcuts close menus:** open the tab `⋯` menu, the Run ▾ menu and the workspace switcher
  (one at a time), press Ctrl+Shift+P or Ctrl+Shift+1 → the menu closes (no menu floats over the
  palette or the Board).
- [ ] **Pane header (item 5, superseded by ADR 0106: panes have no header; skip):** `<workspace> › <agent>` after the agent chip (an agent started on a
  worktree task shows `<workspace> › <branch> › <agent>`); one pill `Working · 1m` with the three
  dots, then the pane title; no status/time text at the right, only `⧗ queued`, the context share,
  Share and Turns…; the pill turns `Needs input` / `Idle · 3m` / `Done · 2 files · 1m` with the
  state; hovering it shows `working · from hook · 12s ago`. Narrow a pane (2×2 split): the
  breadcrumb is clipped with `…`, the pill and the buttons stay whole.
- [ ] **Pane menu (item 5):** right-click a sidebar session row (or Shift+F10 in a terminal) → Rename / Change color; Rename edits the title
  in the tab chip (Enter saves, Esc cancels; the menu closes); on a Run pane Rename is greyed. Pick a color:
  a 2 px line of that color shows at the pane's top, the border is
  unchanged; the first swatch (empty ring) clears it. Colors look distinct in light and dark.
  Restart the daemon (`mk daemon stop`, reopen): the color and name come back on the resumed pane.
  Open the same pane from the sidebar and from a second UI window: the color shows in both.
- [ ] **Share menu (only with `[features] share = true`):** the title bar Share icon of an agent pane opens a menu at the click with "Follow in Zed";
  clicking it turns following on (✓ next time, button highlighted), again turns it off; a click
  outside closes the menu (dark and light).
- [ ] **Pin workspace:** right-click a workspace row → Pin: it jumps to the top of the sidebar with
  📌 after its name; Unpin puts it back among the others by age. Restart the app and the daemon:
  the pin is still there. The next / previous workspace shortcuts follow the new order.
- [ ] **Pin session:** right-click a sidebar session row → the pane menu opens at the pointer with
  Pin, Rename, Change color; Pin moves the row above newer ones with 📌; Unpin returns it.
  The pane menu (Shift+F10 in a terminal) shows the same Pin / Unpin. Stop and restart the daemon: the
  resumed pane is still pinned.
- [ ] **Pin tab:** right-click a tab (or its `⋯`) → Pin: the tab moves to the far left with 📌;
  Unpin returns it to its old place; Ctrl+Tab visits tabs in the shown order.
- [ ] **Pin icon:** 📌 is readable in the dark and light themes and at a small and a large
  `[ui] font_size`, sits on the same line as the name, and does not change any row or tab height.
- [ ] **Session panel:** it is closed at start. Click `◨` at the right end of the status bar (or
  `Ctrl+Shift+Y` with a terminal focused): a column opens right of the terminals; the agent TUI
  redraws once, narrower. Click another pane: the card follows it. `Ctrl+Shift+Y` again closes it.
  In Git or Files, `Ctrl+Shift+Y` shows Terminals with the panel open.
- [ ] **Resize:** hover the panel's left edge (the cursor becomes ↔), drag left and right: the
  width follows the pointer between 240 and 560 px, never more than half the window. Release,
  quit and restart Mkrew, open the panel: same width, and `settings.toml` has `inspector_width`
  (comments and other keys untouched). A click on the edge without dragging writes nothing.
- [ ] **Session card:** for a Claude pane after a turn: agent, title, `working · 2m` / `idle · 30s`,
  ctx %, tokens, cache and model rows. A shell pane shows no usage rows and no transcript.
  **Open transcript** opens the `.jsonl` in Zed (disabled with the tooltip "No transcript yet"
  before the first turn ends); with Zed missing, the sidebar shows the install hint.
- [ ] **Stop:** on a running agent, **Stop** asks "This session is still running."; Cancel does
  nothing; Stop ends it and the pane closes by itself. On a shell, Stop ends it without asking.
- [ ] **Changes card (one repo):** in a git workspace with 2 edited files and 1 new file the panel
  shows `<workspace> M 2 ?1 Review diff`; edit another file: it updates without reopening the
  panel. **Review diff** opens the Git view on that repo; clean → `Working tree clean`.
- [ ] **Changes card (several repos):** on a folder without `.git` holding repos `fe` and `be`,
  only the one with changes has a line (`fe M 3`), and Review diff opens the Git view on `fe`
  (the Repo chips show `fe` selected). A folder with no repo shows no Changes card.
- [ ] **Plan card (item 8):** open the right panel on an agent pane → "Plan" with **Link plan…** →
  pick a `.md` with `- [ ]` / `- [x]` lines → the card shows `Plan <name> a/b`, a bar, up to 8
  rows with the first unchecked one in the accent color and `N more` below; the selected sidebar
  row shows the same bar under its name line, other rows none. Tick a box in the file with an
  editor (also one that saves through a temp file, e.g. Notepad or VS Code) → the counts and bar
  change within about a second, no click. A prose-only edit changes nothing on screen.
- [ ] **Plan link life:** **Change…** with a `.txt` file → an error line in the card, the old plan
  stays; **Unlink** → the card offers **Link plan…** again and the sidebar bar is gone; editing the
  file afterwards does nothing. Link, delete the file → the card shows "no such file" and keeps
  Change / Unlink; put the file back → the counts return. Link, restart the daemon and the UI →
  the resumed pane still shows the plan. Light and dark theme: the bar track and fill are visible.
- [ ] **Open in File Explorer / Zed:** right-click a file in the Files tree → "Open in File
  Explorer" opens Explorer with that file selected; on a folder row it opens the folder; on the
  blank part below the rows it opens the workspace folder (with a task worktree chosen: the
  worktree). "Open in Zed" opens Zed on the file or folder (an error shows in the sidebar if `zed`
  is missing). A click outside closes the menu; right-clicking another row moves it. Right-click
  a workspace in the sidebar → "Open in File Explorer" opens its folder.
- [ ] **Files menu actions (dark and light):** right-click a folder → "New file…": a field
  `New file in <folder>/` shows over the tree; type `a/b.txt`, Enter → `b.txt` exists in
  `<folder>/a`, is open in the editor and selected in the tree. On a file row the entry goes next
  to the file; on the blank part, in the root. "New folder…" → the folder shows open and selected.
  Esc cancels; a blank name or clicking away with nothing typed creates nothing; an existing name
  or `..` shows an error in the sidebar. "Copy path" → the absolute path (backslashes on Windows)
  pastes in Zed. "Add to .gitignore" on a row → `.gitignore` gets `/path` (`/path/` for a
  folder) once, the row disappears (or turns muted with Show ignored). Not offered on the blank
  part. With a task worktree chosen, everything happens in the worktree.
- [ ] **Ctrl+Click links:** in an agent pane or a shell, `echo https://example.com/a?b=1.` then
  hold Ctrl over the URL: underline + hand pointer, only on the URL (not the final `.`); Ctrl+Click
  opens the browser. `echo crates/mkrew-ui/src/main.rs:120:5` (and `.\Cargo.toml`, and an absolute
  `C:\…\main.rs:12`): underline, Ctrl+Click opens the Files view on that file with the caret on
  line 120, scrolled into view; a path that does not exist, a folder, or a file outside the
  workspace gets no underline and Ctrl+Click selects as usual. Pressing/releasing Ctrl with the
  pointer at rest toggles the underline in the focused pane (in another pane it updates when the
  pointer moves); the pointer leaving the pane clears it; scrolling the wheel clears it, and a
  Ctrl+Click opens what is under the pointer now. A pane of a worktree task resolves paths in its
  worktree and switches Files to it. With unsaved text in Files, Ctrl+Click on another file asks
  Save / Don't save / Cancel. On macOS use Cmd. Terminal CPU stays flat while a flood runs with
  Ctrl held.
- [ ] **Markdown preview in Files:** open a `.md` file in Files → rendered page (headings with
  rules, lists, tables, highlighted code blocks, a ```` ```mermaid ```` block drawn as a diagram),
  `Preview | Source` in the header. Source = the editor: type a few words (● shows), switch to
  Preview → the words are in the page, switch back → caret and undo intact, nothing lost; Ctrl+S
  saves from either mode. Ctrl+F in Preview switches to Source with the bar open. Edit the file in
  Zed (no unsaved text) → the page follows. Ctrl+Click `README.md:12` in a terminal → Source,
  caret on line 12. Toggle the theme: the page and the diagram follow (light + dark). A 2 MB
  `.md` does not freeze the window while it renders.
  Source → Ctrl+F (bar focused) → click Preview → Ctrl+Shift+P opens the palette and Esc works
  (the keyboard is not stuck in the hidden find field).
- [ ] **Git diff Unified / Split:** in Git, select a changed text file. The header shows
  `Unified | Split` (not for a binary or too-large file). Click Split: two columns, old on the
  left and new on the right, one scroll bar moving both; a line edited in place is amber on both
  sides, a new line is green on the right with an empty left cell, a removed line is red on the
  left with an empty right cell, unchanged lines show on both sides, `⋯ N unchanged lines` and the
  hunk header span the full width (Stage hunk still on it). Both themes: text readable on all
  colors. Narrow window: long lines clip inside their half, nothing overlaps. In Unified too, a
  line edited in place (its `−` and `+` rows) is amber, a pure add green, a pure delete red.
- [ ] **Diff mode is remembered and global:** pick Split, select other files, switch to History and a
  commit's file, switch the repo chip of a workspace with several repos: still Split. Quit and
  restart: still Split; `settings.toml` has `diff_mode = "split"`. Edit it to `"unified"` while the
  app runs: the diff changes within a second. `diff_mode = "side"` shows a settings error in the
  palette and keeps the current mode.
- [ ] **Diff keys and comments in both modes:** with the Git list focused, `d` toggles the mode (the
  tooltip and the palette entry "Git: Toggle Unified / Split diff" show it); `n` / `p` bring the
  hunk header to the top in both; switching mode keeps the current hunk in view. In Split, click a
  right-column line: accent bar and number on the right half; Shift+click extends; Ctrl+Alt+M adds
  a comment that quotes those lines; clicking a left-only (removed) line does nothing.

### To verify — 2026-10-09 inbox: Shift+Enter, F11, Files editor, several repos, scrollback, pane keys, shells, rename (plan docs/superpowers/plans/2026-10-09-inbox-editor-git-repos-keys.md)

- [ ] **Shift+Enter:** in claude, codex, copilot and omp panes, type `a`, Shift+Enter, `b` → two
  lines in the prompt, nothing sent; Enter sends. In pwsh and Git Bash, Shift+Enter does not run the
  half-typed command.
- [ ] **F11:** F11 fills the screen (no title bar, taskbar hidden); F11 again restores the previous
  size and position; works with a terminal focused; the palette lists "Global: Toggle full screen".
- [ ] **Save (Files):** restart the daemon first (protocol bumped, now 32; stop it as in the
  2026-10-07 section below). Then open a CRLF file, edit, Ctrl+S → only the edit changed in
  Zed/`git diff` (line endings and final newline kept). Edit the same file in Zed while Mkrew has
  unsaved text and save → "Changed on disk: Reload · Keep mine"; Keep mine writes your text,
  Reload takes the disk's.
- [ ] **Files editor:** restart the daemon (protocol v32). Open a `.rs` file:
  - A click puts the caret there (I-beam pointer).
  - Arrows, Ctrl+arrows, Home (indent, then line start), End, PgUp and PgDn move the caret;
    Shift extends; dragging selects; Ctrl+A selects all.
  - Type Vietnamese in the middle of a line, once with Unikey and once with Windows Telex.
  - Ctrl+C / X / V work with Zed. Ctrl+V with an empty clipboard changes nothing (no `●`).
  - Ctrl+Shift+T and the other window shortcuts still work while the editor has focus; on an
    AltGr layout, AltGr characters type into the text.
  - Enter keeps the indent. Tab in a Makefile inserts a tab.
  - Ctrl+Z undoes a typed word at once; Ctrl+Y redoes; Ctrl+Shift+Z still opens Zed.
  - While there are changes, `●` shows before the path and Save turns primary.
  - Ctrl+S saves, also from the find field (the find field keeps the keyboard): `●` goes away,
    `git diff` shows only your change, and a CRLF file stays CRLF (no `^M` churn in `git diff`).
  - Header shows "Ln N, Col M" for text files only (not for a binary or too large file).
  - Ctrl+Shift+L with a selection sends the selected lines; without one, the caret's line.
  - Colors come back ~150 ms after you stop typing.
  - A long line scrolls sideways.
  - In light and dark: the caret, the selection and the raised caret row are readable.
- [ ] **Unsaved edits are kept:**
  - Edit a file, then let an agent (or Zed) change it. Your text stays and "⚠ Changed on disk:
    Reload · Keep mine" shows. Reload shows the agent's text. Keep mine, then Ctrl+S, writes yours.
  - Edit, then click another file, use quick open (Ctrl+Shift+O), or pick a task worktree.
    "Save changes to <name>?" appears:
    - Cancel (and Esc) stays.
    - Don't save opens the other file.
    - Save saves, then opens it.
  - Edit, switch workspace and come back: the edit is still unsaved.
  - Edit and close the window: the same question. Save and Don't save close it; Cancel keeps it
    open.
- [ ] **Find & replace:**
  - Select `foo` on one line and press Ctrl+F: the bar opens with `foo`, and the selected one is
    current.
  - Ctrl+H: the replace row opens and its field has the keyboard. Type `bar`. Enter replaces the
    current match and selects the next one. Ctrl+Alt+Enter (or "Replace all") replaces the rest.
    `●` shows and nothing is saved until Ctrl+S, which also works from the bar.
  - Ctrl+Z brings everything back at once.
  - Replace `a` with `aa`: no endless loop.
  - The Vietnamese query `việt` matches `VIỆT`.
  - Tab / Shift+Tab switch fields; Esc closes the bar and typing goes to the editor.
  - The ▸ / ▾ button shows and hides the replace row; "Replace" and "Replace all" buttons work.
  - Ctrl+V in both fields pastes one line. Ctrl+Alt+1…9 does not switch tabs while a find/replace
    field has the keyboard (it is AltGr there); after Esc it jumps tabs again.
  - Ctrl+Shift+H still toggles ignored files; Ctrl+Shift+1 still shows the Board.
  - Check light and dark.
- [ ] **Several git repositories in one workspace (ADR 0029):** make a folder `root/` with `fe/`
  and `be/`, each a `git init` repository with a commit, and no `.git` in `root/`. Add `root/` as
  a workspace.
  - Files view: the `fe` and `be` folders show the change dot when they have changes; inside
    `fe/`, a modified file shows `M`, a new one `?`.
  - In a terminal in `fe/`, `git commit --allow-empty -m x` → the Git view of that repo refreshes
    by itself (no Refresh click).
  - A third folder `docs/` without `.git` never shows as a repository.
- [ ] **Git view Repo chooser (ADR 0029):** with the same `root/` (each repo with an edited file):
  the Git view shows no "Cannot read the git status" (at most a blink) and the header shows
  "Repo  be  fe" with `be` active, listing `be`'s files. Click `fe` → its branch, files and diff;
  the commit draft stays. With `root/` itself a repository too, the first chip is the workspace
  name. A workspace with one repository shows no Repo row; with a task worktree shown the Repo row
  is hidden. Check dark and light.
- [ ] **Stage / commit per repository:** in `fe` stage a file and a hunk, Discard another, ✦
  writes a message about `fe` only, Ctrl+Enter commits → `git -C fe log -1` has it, `be`
  unchanged. History lists `fe`'s commits only; Open in Zed opens `fe/<file>`; a diff comment
  lands on `fe/<file>`. Fetch / Push act on `fe` (its upstream shown).
- [ ] **Terminal commit refreshes:** with `fe` shown, run `git -C fe commit --allow-empty -m x`
  in a terminal → the History / ahead count updates within ~1 s without clicking.
- [ ] **Scrollback after a tab switch (ADR 0030, 0082):** in a pwsh pane run
  `1..1300 | % { "line $_" }`, then Ctrl+Tab to another tab and back. Also try opening the Board and
  coming back, and minimizing and restoring. Each time, the mouse wheel and Shift+PgUp scroll back
  about 1,000 lines above the screen (to around `line 300`), the screen looks the same as before the
  switch, and typing returns to the live prompt. Do the same in a claude pane after a long answer.
  `mk attach <session>` in Windows Terminal: its scrollbar shows the same lines above the screen.
- [ ] **Alt+Shift+A / Alt+Shift+S:** with a terminal focused, Alt+Shift+A splits the focused pane to
  the right with the workspace's default agent and Alt+Shift+S with its default shell, the same as
  + Agent / + Shell; from Board / Files / Git they switch to Terminals first. The buttons' tooltips
  and the empty tab's chips show the keys; the palette lists "Panes: New agent pane" / "… shell pane".
  - A terminal no longer gets Alt+Shift+A / Alt+Shift+S as ESC A / ESC S (readline); rebind
    `split_agent` / `split_shell` in keymap.toml if needed.
- [ ] **Default shell (ADR 0032):** after the daemon restart, `<config>\mkrew\agents\` holds
  `pwsh.toml`, `powershell.toml`, `cmd.toml`, `bash.toml` and `git-bash.toml` next to your edited
  files (none overwritten). In a workspace without a default shell, + Shell (or Alt+Shift+S,
  Ctrl+Shift+T) shows "Pick a default shell…" and opens the workspace menu. "Default shell for new
  panes" lists only shells found on this machine. Pick PowerShell → + Shell opens pwsh in the
  workspace folder (`$PSVersionTable` shows 7). Pick Git Bash → `pwd` is the workspace folder.
  The Run button still runs through `shell` (cmd), as before. If `pwsh` is installed only as a
  WindowsApps app-execution alias, check it still shows as installed in the menu (the lookup uses
  `is_file`).
- [ ] **Rename pane (ADR 0031):**
  - Focus an agent pane and press F2: the tab chip becomes a field (ADR 0106: panes have no header). Type `Fix login` and
    press Enter. The tab, the sidebar row, the Inbox entry (when it needs input) and its OS
    notification all show `Fix login`.
  - F2, then Esc: nothing changes. F2, clear the text, Enter: the pane has no title again.
  - Double-click the tab (while it keeps its default name): the same field opens.
  - Stop and restart the daemon (`mk daemon stop`, reopen Mkrew): the resumed pane keeps its name.
  - On a Run pane (`▶ Run`), F2 and double-click do nothing.
  - A TUI in a pane (vim, htop) no longer gets F2; rebind `rename_pane` in keymap.toml if needed.
- [ ] **Auto pane name (ADR 0031):** restart the daemon first (protocol bumped, now 32).
  - Start a claude pane and ask it to fix something. Within a turn, the tab, the sidebar row
    and the palette's "Go to session" show Claude's conversation title without the spinner glyph,
    and it does not flicker while Claude works.
  - F2, type `Mine`, Enter: `Mine` shows everywhere and stays while Claude keeps working.
  - F2, clear the text, Enter: Claude's title is back.
  - A pwsh pane never gets an automatic name.
- [ ] **Field keys (Ctrl+A, Ctrl+Backspace, Ctrl+V):** in each of these, type `hello world`,
  press Ctrl+Backspace → `hello ` (again → empty); type `one two`, press Ctrl+A (the text is
  highlighted, no caret), type `x` → just `x`; Ctrl+A then Backspace → empty; Ctrl+V pastes the
  clipboard text (one line in single-line fields). Fields: task dialog title and prompt, card
  composer (Ctrl+Shift+Enter), commit box, Run setup (name, folder, command, env file and env),
  comment box, broadcast, peek reply, quick open (Ctrl+Shift+O), command palette (the list
  re-filters), Docs filter, base branch menu, terminal find (Ctrl+Shift+F; Ctrl+V pastes, matches
  follow), Files find and replace (Ctrl+F, Ctrl+H) and the tab / pane rename (F2 / Ctrl+Shift+R).
  In the Vietnamese IME (Unikey, Telex): type `việt nam`, Ctrl+Backspace → `việt `; Ctrl+A, then
  type `tieengs` → only the new word; plain Backspace still removes one letter. Ctrl+Backspace in
  a terminal pane still deletes a word of the shell line (^W). Ctrl+Alt+1…9 types the AltGr
  character (or nothing) in the Files find bar, and jumps tabs again after Esc.
- [ ] **Run ■ / ↻:** set up two commands (a dev server and one more) and press ▶. ■ on one (the
  Run menu row) → its pane leaves the `run` tab at once and the other keeps running; ■ on the last
  → the `run` tab is empty. ▶ again → panes are back. ↻ on one → still one pane per command, in the
  same place, with fresh output (no "Session exited" pane beside it). A command that ends by itself
  (`echo hi`) → its pane leaves the tab.
- [ ] **Exited sessions clean up (ADR 0033):** `exit` in a shell pane → the pane and its sidebar row
  disappear (the sibling pane fills the space; a zoomed pane unzooms); quit an agent (`/exit`) →
  the same; ✕ on a live shell pane → no `✕ exited` row left behind. History (toolbar) (superseded by ADR 0034/0036) still lists
  them with their exit code and replays their output. A workspace with no live session shows
  "No sessions". **Daemon restart:** with a live agent pane (one with a resumable conversation) open,
  `mk daemon stop`, start Mkrew again → the pane resumes in the same place (it was not removed).
  Remove a workspace that has a live agent pane → its panes leave the tabs; adding the folder again
  resumes a task's agent (the pane is not restored; open it from the sidebar).

### To verify — 2026-10-08 inbox 3: dots, drop, paste, icons, redesign (plan docs/superpowers/plans/2026-10-08-inbox-dots-drop-paste-redesign.md)

- [ ] **Hooks (user setup, item 18):** run `mk integration install claude`, `… codex`, `… omp`,
  `… copilot`, restart the agents and the daemon. Claude: prompt → a still dot; a permission
  prompt → amber `?` + amber pane border; turn ends → `✓ done` + Inbox entry; later `○ idle`.
  Hover a status: source `hook`. Without the install `done` never appears (SPEC §6).
- [ ] **Working dot:** a working session shows one still dot in the working color in the sidebar row, the workspace pill, the Inbox and board cards; rows with other states line up with it.
- [ ] **File drop:** drag 2 files (one path with a space) from Explorer onto (1) the terminal,
  (2) the open composer (Ctrl+Shift+Enter), (3) the top-edge strip of a split pane → paths typed, the spaced one
  quoted, no Enter; with the composer open they go into the draft and it keeps the keyboard.
  (4) Type a letter in a pane, Alt+Tab to Explorer overlapping Mkrew, drop without moving over
  Mkrew first → still typed. (5) Drag over a pane, release outside the window, click the pane →
  nothing typed. (6) Open the palette (Ctrl+Shift+P) over an agent pane and drop on it → nothing
  typed into the pane. Mkrew must not run as administrator.
- [ ] **Ctrl+V:** in Claude, omp, codex and pwsh panes: text → pasted (bracketed); Win+Shift+S
  then Ctrl+V → `…attachments\<id>\<ulid>.png` typed; PrintScreen then Ctrl+V → a `.png` path;
  Explorer copy of 2 files → 2 paths; empty clipboard in vim → Ctrl+V starts block visual. In the
  composer, an image clipboard + Ctrl+V → path in the draft. No visible stall on a 4K screenshot.
- [ ] **Agent icons:** after a daemon restart + UI reconnect, your existing profiles show ✻ claude,
  ⌬ codex, π omp, ⊙ copilot, >_ shell as bordered chips in the sidebar rows, Inbox
  rows, board cards and the Run with… / default agent menus (glyphs, not boxes; light + dark).
- [ ] **Theme:** the toolbar toggle (superseded by ADR 0034/0036) cycles System (◐) → Light (☀) → Dark (☾); every surface
  updates at once, no dark pieces left in light or the reverse; `settings.toml` gets
  `[ui] theme = "…"` with your comments kept; Ctrl+Shift+J does the same. In System mode, change
  Windows' app mode → the app follows live. A broken settings.toml → the toggle still switches,
  the palette shows the error, the file is untouched.
- [ ] **Both themes, these states visible:** hover, selected session, active tab, the still working dot,
  the Inbox card empty and non-empty (superseded by ADR 0034/0036), the empty-state buttons with their Ctrl+Shift+A / T chips.
  Muted text on the sidebar and status labels is readable in light mode. Screenshots of each
  view in light and dark for §14 (`docs/screenshots/`).
- [ ] **Layout:** no right rail; toolbar 44 px with the segmented views (superseded by ADR 0034/0036); switching views, Run and
  its ▾ menu, History, + Agent, + Shell (also from Board/Docs/Files/Git), creating / closing /
  switching tabs, ✕ on an inactive tab closes it without activating it, expanding and collapsing
  workspaces, ⋯ on hover, selecting sessions. At `[ui] font_size = 20` nothing clips.

### To verify — 2026-10-08 inbox: status, drop, badges (plan docs/superpowers/plans/2026-10-08-inbox-status-drop-badges.md)

- [ ] **States with hooks (user setup):** run `mk integration install claude`, `… codex`,
  `… omp`, `… copilot`, then restart the agents. Claude: send a prompt → the still working dot shows; it asks for a
  permission → `?` and an amber pane border; the turn ends → `✓ done` and an Inbox entry; wait →
  `○ idle`. Same in omp. Hover a status: the source says `hook`. Without the install, `done`
  never appears and omp/Copilot never show `?` (SPEC §6: done is hook-only).
- [ ] Collapse a workspace with a working agent: its `● N working` pill shows the count.
- [ ] **File drop** (T10.8 check below, still open): drag 2 files (one with a space) from
  Explorer onto a Claude pane and a pwsh pane → both paths typed, the spaced one quoted, no Enter.
  Mkrew must not run as administrator: Windows blocks Explorer drops into elevated windows.
- [ ] **Agent badges:** the sample profiles show ✻ claude, ⌬ codex, π omp, ⊙ copilot, >_ shell
  in the sidebar rows (light + dark; check the glyphs render, not boxes). Your
  existing `%APPDATA%\mkrew\agents\*.toml` [INFERENCE: `dirs` config dir] are not updated: they
  show claude `C`, codex `C`, omp `O`, copilot `C` until you add `icon = "…"` to each; the change
  shows after the next refresh (reconnect or restart the UI). `icon = "claude"` → the profile
  error lists `file:line:col`.

### To verify — 2026-10-08 inbox: keys, fonts, view rail (plan docs/superpowers/plans/2026-10-08-inbox-keys-fonts-view-rail.md)

- [ ] Git commit box: type two lines, Ctrl+A highlights them, Backspace empties the box; Ctrl+A then
  typing or Ctrl+V replaces the text. Same in the composer and the card follow-up.
- [ ] Terminal: drag-select text, Ctrl+C → it is on the clipboard (paste into Zed). Without a
  selection Ctrl+C still stops `ping -t 127.0.0.1` in a shell pane. Select, type a letter, then
  Ctrl+C → it interrupts (the selection was cleared). Same after Ctrl+Shift+V paste. In an
  exited pane, select text and Ctrl+C copies it.
- [ ] In omp, Claude Code and a pwsh pane: type `hello world`, Ctrl+Backspace deletes `world`
  only (it sends ^W; PSReadLine's Windows mode binds Ctrl+w to BackwardKillWord).
- [ ] Ctrl+A in omp moves to the line start (by design, terminals send ^A); Ctrl+U clears the input.
- [ ] Palette → `Global: Open settings` opens a commented settings.toml in Zed. `[terminal]
  font_size = 18` → glyphs grow within ~1 s, a running agent redraws to fewer columns.
  `[ui] font_size = 15` → sidebar/board text grows. `font_family = "Consolas"` changes the
  terminal; a family that is not installed changes nothing. `font_size = 4` → nothing changes,
  the palette shows the error.
- [ ] (superseded by ADR 0027: the toolbar replaces the rail) Views are a rail on the right; the main area starts at the top. Tooltips show
  Ctrl+Shift+1..5. In Terminals `▶ Run` sits before History; in other views the compact Run at
  the rail foot opens its ▾ menu. `New task` is in the Todo column header. Light + dark.

### To verify — 2026-10-07 workspace, files and docs fixes (plan docs/superpowers/plans/2026-10-07-workspace-files-docs-fixes.md)

The protocol was v26 at the end of this plan (later plans bump it further), and
`target\debug\mk.exe` is rebuilt with every bump, so
`target\debug\mk daemon stop` cannot stop an older daemon (it answers "version mismatch"). Every
build (dev and the installed Mkrew in `%LOCALAPPDATA%\Programs\Mkrew`) uses the same daemon, and
ending it stops all running agents and run commands at once, with no graceful shutdown. So first
let your agents finish or stop them, close the Mkrew window (or `Stop-Process -Name mkrew`), and
only then run `Stop-Process -Name mkrew-daemon` (PowerShell). Then start `cargo run -p mkrew-ui`.

- [ ] 1. **Remove a workspace.** Workspace menu → "Remove workspace…" on a workspace with a running
  agent and its run commands. Expected: a confirmation that names the workspace and says how many
  running sessions stop; after Remove, the row is gone, the agents stop, and another workspace is
  shown. Then add the same folder again: it returns with its tasks and history.
- [ ] 2. **Remove the shown workspace.** Workspace menu → "Remove workspace…" on the workspace that
  is currently shown → Remove: the view moves to another workspace (not an empty or stale view).
- [ ] 3. **Remove an agent row.** Hover an exited agent row: ✕ removes it. On a running one, ✕ asks
  first, then stops it and closes its pane. Restart the app: removed rows stay gone.
- [ ] 4. **Workspace color.** Workspace menu → Color: pick teal, then "No color". The dot before the
  name follows, in the dark and light themes.
- [ ] 5. **Full-width rows.** In the Files tree and the Git list, click anywhere on a row, also right
  of the name. The whole row width highlights, and the markers sit at the right edge.
- [ ] 6. **Find in file.** In Files, open a file, press Ctrl+Shift+F (or "Find"), and type `việt` /
  `TODO`. Expected: matches are highlighted; Enter, Shift+Enter, ↑ and ↓ move between them and
  scroll; "N of M" updates; Esc closes the bar. Click the bar's ↑/↓ buttons: the cursor stays in
  the field (typing still goes there). Let an agent edit the open file: the count follows.
- [ ] 7. **Docs filter.** In Docs, Ctrl+Shift+F focuses "Filter files…". Typing filters the list,
  with the matched letters bold; ↑/↓ open the previous/next file; Esc clears the filter.
- [ ] 8. **Docs preview.** Open a plan in dark and light with headings h1–h4, nested and numbered
  lists, a table, a quote, `inline code`, and ```rust, ```ts and ```mermaid blocks (a flowchart and
  a sequenceDiagram), plus a ```mermaid `pie` block with a large and a tiny slice (`pie`,
  `"A": 95`, `"B": 3`). Expected: a readable, centered column; colored code (```ts too); diagrams
  drawn in theme colors; in dark mode the pie labels (inside and outside the slices) are readable.
  Retake the §14 screenshots.
- [ ] 9. **Broken mermaid.** A malformed block (e.g. `flowchart LR` then `A[/]`) shows its source
  and the reason; the app does not crash.
- [ ] 10. **Memory.** With a doc that contains 3 diagrams open: the UI process stays under 150 MB
  (Task Manager); in a release build (`cargo run --release -p mkrew-ui`), the first diagram shows
  within ~1 s.

### 2026-10-07 Run button (plan docs/superpowers/plans/2026-10-07-run-button.md)

- [ ] EA: Run setup with BE (folder `EA-BE`, command `.venv\Scripts\python.exe main.py`, env file
  `.env`, env `ENVIRONMENT=dev` and `PYTHONPATH=.`) and FE (folder `EA-FE`, `npm run dev`).
  ▶ Run opens the "run" tab with two panes; the button shows `● Running 2/2 · :8080 :5180`.
  `[INFERENCE]` uvicorn prints its URL through EA's console log handler; if `:8080` is missing,
  note it.
- [ ] ↻ on BE in the ▾ menu restarts only BE (the FE pane keeps its output); the view stays.
- [ ] Ctrl+C in BE's pane: the button turns `✕ Running 1/2` in the warning color; ▶ on BE in the
  menu starts it again.
- [ ] ■ stops both; the button returns to `▶ Run`; the sidebar ▶ disappears.
- [ ] A command in a missing folder: ▶ Run shows "Cannot run: …" in the sidebar notice; nothing starts.
- [ ] Open ▾ over a Board card or a terminal pane: clicking a menu row does not click what is
  underneath; clicking outside closes the menu.
- [ ] Known gaps: the ▾ menu is mouse-only (the palette has Run: Start/Restart/Stop all, Setup…,
  Show Run tab); the default shell on Windows is cmd, so a `.ps1` script needs
  `pwsh -File .\run.ps1` as its command.

- [ ] **2026-10-07 resume omp/Copilot/free panes** (plan `docs/superpowers/plans/2026-10-07-resume-omp-copilot-panes.md`).
  1. Add `resume = "omp --resume {session_id}"` to `%APPDATA%\mkrew\agents\omp.toml` and set
     `mode = "hook+screen"`. Run `mk integration install omp` and `mk integration install copilot`.
  2. Open a project, `+ Agent` with omp, chat one turn; same with copilot, claude, codex (no task).
     Close the UI, reopen it: all panes are still live (unchanged behaviour).
  3. `mk daemon stop`, then reopen the UI: each pane comes back in the same tab position with the
     same conversation (`omp --resume`, `copilot --resume=`, …).
  4. Reboot Windows, open the UI: same as 3.
  5. In omp, ask it to run `omp -p hi` in its bash tool; after the restart the pane still resumes
     the original conversation (nested guard).
  6. Close an agent pane (kill), restart: it does not come back.
  7. In omp/copilot: a tool approval shows `needs_input` (`?`), and finishing a turn shows `done`.

- [ ] **2026-10-07 daily fixes** (plan `docs/superpowers/plans/2026-10-07-daily-fixes-and-ai-helpers.md`).
      Stop the old daemon first (`target\debug\mk daemon stop`, protocol v24), then
      `cargo run -p mkrew-ui`:
  1. Vietnamese: with Unikey (Telex, default settings) and with Windows "Vietnamese Telex", type
     `Tiếng Việt có dấu` into a terminal (pwsh, then claude/omp), the composer, the commit box,
     the palette and quick open. Expected: exact text, no lost or doubled chars.
  2. Ctrl+Shift+1…5 switch views and Alt+Shift+= / Alt+Shift+- split, with a terminal focused
     and without (no NUL reaches the agent). Switch the Windows layout US ↔ Vietnamese while the
     app runs and repeat.
  3. Spawn omp and leave it at the prompt: after ~3 s the status shows `idle · Ns`. Send a
     prompt: `working · Ns` counts only during the turn.
  4. In a terminal (Git Bash): `printf '\ue0b0 \uf015 \U000f0001 ✔ 😀 abc\n'`, then launch omp.
     Expected: icons instead of boxes, monospaced Latin text.
  5. Git view: the file list and commit box sit right of the diff, in dark and light themes
     (retake the §14 screenshots).
  6. Files view: "Search files…" at the top opens the palette on Files, as Ctrl+Shift+O does. With the
     Files view switched to a task worktree, picks open the worktree's copy.
  7. ✦ in the commit box with claude, codex and omp as the default agent: a Conventional
     Commits message; Commit still needs a click. With an old profile without `oneshot`, the
     error names the line to add and the file.
  8. ✦ in the composer rewrites the draft (Vietnamese stays Vietnamese); Send stays manual.
  9. Confirm `omp -p --no-session` reads the prompt from stdin (item 7 with omp). If not,
     record the working `oneshot` line in `agents/omp.toml`.
- [x] (T7.4) **Build machine:** a leftover `mkrew-fakeagent.exe` process (probably from a test
      daemon that survived a killed run) locks `target\debug\mkrew-fakeagent.exe`, so
      `scripts/verify.sh` fails to relink it ("Access is denied"). Please end stray
      `mkrew-fakeagent.exe` / `mkrew-daemon.exe` processes. Also, drive C: has only ~7 GB free,
      and a second target dir filled it up during T7.4 (LNK1318). T7.5: still locked (4.9 GB
      free); renamed it to `target\debug\mkrew-fakeagent.locked-old.exe` (allowed while it
      runs) so verify could relink — delete that file once the process is gone.
      T7.6: drive C: was full (313 MB free, LNK1318/LNK1140). `cargo clean --release` and
      `cargo clean --target x86_64-unknown-linux-gnu` (the latter also emptied `target\debug`)
      freed it to ~91 GB; only build output inside `target\` was removed (rebuilt by verify).
      Cleanup 2026-10-06: stray `mkrew-fakeagent.exe` killed and its `.locked-old.exe` deleted.
      A live `target\debug\mkrew-daemon.exe` (user's sessions) was renamed to
      `mkrew-daemon.locked-old.exe` so verify can relink; delete it once that daemon stops.
      Uncommitted `.gitignore` edit (`*.log` commented out) stashed as
      `recovered-2026-10-06-gitignore-log-rule`. Verify green afterwards.

- [ ] (T0.1) Run `pwsh scripts/verify.ps1` once. The headless session was not allowed to run
  `pwsh`; `bash scripts/verify.sh` (same fmt/clippy/test steps) passed on Windows.
- [x] (T0.2) Before T0.8 (measurements, release build): install the Windows SDK so `fxc.exe`
  is available, or set `GPUI_FXC_PATH`. Release gpui builds panic without it. — Resolved:
  `fxc.exe` is on PATH (`~/msvc/Windows Kits/10/bin/10.0.28000.0/x64`); T0.8 built release.
- [ ] (T0.4) `crates/spike-term/tests/fixtures/tui_frame.ans` is a hand-made Claude-Code-like
  frame. Record a real `claude` session (e.g. via `script`/a PTY logger), convert it to the
  escaped fixture format (`tests/fixtures/README.md`), add it as a fixture and accept its
  snapshot. Until then the M0 "recorded agent output" criterion stays unticked.
- [ ] (T0.5–T0.7) Visual, input, resize and real-agent checks moved to "Waiting (blocking)"
  (T0.9). Also: the Unix exec-bit branch of `launch::is_runnable` was never compiled here.
- [ ] (T0.8) Real key-to-glyph latency: the automated number (ADR 0001 "Measurements") uses
  synthetic keys written to the PTY and stops at paint end, so it misses OS input dispatch and
  GPU present. Optionally measure with a high-speed camera / `Typometer`-style tool.
- [ ] (T1.5) The Unix branch of `mkrew-daemon/src/ipc.rs` (`try_overwrite`, Linux `mode`)
  was never compiled here; the CI Linux job (T1.12) covers it.
- [ ] (T1.6) `mk daemon start` from a normal terminal: no console window appears, the daemon
  survives closing that terminal, `mk daemon status`/`stop` work afterwards. The Unix
  `process_group` branch was never compiled here.
- [ ] (T1.8) The Unix branches of `mkrew-daemon/src/session.rs` (SIGHUP via portable-pty,
  `rustix` SIGKILL) were never compiled here; the CI Linux job (T1.12) covers it.
- [ ] (T1.10) `mk attach` in a real terminal (Windows Terminal + a Unix terminal/SSH): raw
  keys incl. arrows, Ctrl+C and paste reach the agent, resizing the window resizes the
  session, `Ctrl+]` detaches and leaves the terminal sane (cursor, no mouse/bracketed-paste
  leftovers), and re-attach repaints the same screen. Tests only cover the piped (non-tty) path.
- [ ] (T1.12) Push the repo to GitHub and check that `.github/workflows/ci.yml` runs green on
  both `windows-latest` and `ubuntu-latest`. Never run here (no push allowed). Not compiled
  locally for Linux: anything depending on bundled SQLite (`mkrew-store`, `mkrew-daemon`,
  `mkrew-cli` incl. the Unix branches from T1.5/T1.6/T1.8) — no Linux C compiler on this machine.
  `mkrew-core/protocol/fakeagent` and `spike-term` pass `cargo clippy --target
  x86_64-unknown-linux-gnu -D warnings`. The Linux job installs no apt packages (gpui-pre's
  `x11`/`wayland` features are off, so no xkbcommon/wayland/fontconfig; the cross-check never
  linked, so a link error would show only in the test step); if linking fails, add
  `sudo apt-get install -y libxkbcommon-dev libwayland-dev libfontconfig-dev libfreetype-dev`.
  Watch for timing-sensitive daemon/CLI tests on slower runners.
- [ ] (T1.12) Native Windows: `mk daemon start` from Windows Terminal opens **no** console
  window, and `mk attach` to a session of `agents/shell.toml` and `agents/claude.toml` works
  (see the T1.6 and T1.10 items above for the details to check).
- [ ] (T2.2) Run `cargo run -p mkrew-ui` with no daemon running: a "Mkrew" window opens
  ("Connecting to the daemon…" → "Connected." + version), a detached `mkrew-daemon` starts
  (no console window), and it keeps running after the window closes; a second launch reuses
  it. Check the shell in dark and light OS themes (§14 design check; running GUI binaries
  needs approval in headless sessions, so not done automatically).
  (T2.3: with no live session the line now reads "No running sessions."; the version is logged.)
- [ ] (T2.3) Start a session (`mk session spawn <project> --agent shell`), then `cargo run -p
  mkrew-ui`: the window shows it in a terminal pane (colors, cursor block, wide chars); typing,
  Ctrl+C, arrows and Ctrl+Shift+V paste reach the shell; resizing the window reflows and
  `mk session list` shows the new cols/rows; minimizing does not shrink the session; `exit`
  shows "✕ Session exited (code 0)." under the pane; a `flood` fake-agent session stays
  responsive. Check dark and light themes.
- [ ] (T2.4) `cargo run -p mkrew-ui`: the sidebar lists workspaces; with none, "No workspaces
  yet." + "Add workspace Ctrl+Shift+K". The button, the header "+" and Ctrl+Shift+K (also while
  a terminal has focus) open the OS folder picker; the picked folder appears expanded ("No
  sessions yet."); adding the same folder again shows an error under the header. Expand /
  collapse a workspace; sessions show icon + status text; the workspace row shows the working
  count and `?` when one needs input (fake agent `ask`). Clicking another session switches the
  pane. Hover tooltips (path, shortcut). Check dark and light themes.
- [ ] (T2.5b) `cargo run -p mkrew-ui` with two live sessions in one workspace: a tab bar shows
  "Terminal"; clicking the second session in the sidebar splits the pane side by side (4 px
  gaps, rounded frames, focused pane has a faint accent border, the other is slightly dimmed);
  clicking a pane moves focus and keyboard input. "+" adds "Terminal 2" (empty state), clicking
  tabs switches panes (hidden ones stop updating). Close the window and reopen: same tabs and
  split, both panes live. Restart the daemon (`mk daemon stop`): panes show "✕ Session
  exited", layout kept. Check dark and light themes.
- [ ] (T2.6) `cargo run -p mkrew-ui` with a workspace whose default agent is set (`mk` /
  `project.update`): "+ Agent" and "+ Shell" open panes in the project folder next to the focused
  one (shell = cmd/pwsh, `cd` shows the project path); an empty tab offers "New agent" / "New
  shell". Ctrl+Shift+X (also while the terminal has focus — must not reach the PTY) on a shell
  closes it; on a running agent the dialog offers Kill / Hide / Cancel; hidden sessions stay in
  the sidebar and clicking them brings the pane back; close and reopen the UI: still alive.
  With 13+ live sessions the tab bar shows the "⚠ … sessions running" notice.
- [ ] (T2.7a) `cargo run -p mkrew-ui`, focus a terminal: Alt+1…9 / Ctrl+Alt+↑↓ switch
  workspaces, Ctrl+Shift+T / Ctrl+Shift+A open a tab with a shell / the default agent,
  Ctrl+Tab / Ctrl+Shift+Tab / Ctrl+Alt+1…9 switch tabs, Ctrl+Shift+W closes the tab (its sessions
  stay in the sidebar), **Alt+Shift+= / Alt+Shift+-** split right/down (fixed 2026-10-07: bindings
  are mapped through the platform keyboard mapper, so Windows' shift-folded keys match; check with
  a US and a Vietnamese layout, also after switching layout while the app runs; also that Ctrl+Tab is not eaten by the OS), Alt+arrows move focus, Ctrl+Shift+V pastes (bracketed in Claude Code). None of these
  reach the PTY; **Ctrl+C, Ctrl+R, Esc inside Claude Code** still work. Put
  `close_pane = "ctrl-shift-q"` and `bogus = "x"` in `%APPDATA%\mkrew\keymap.toml`: Ctrl+Shift+Q
  closes panes, the sidebar shows "✕ unknown command `bogus` …", the tooltip says Ctrl+Shift+Q.
  AltGr layouts: Ctrl+Alt+digit is AltGr+digit (e.g. `{` on German) and is intercepted by the
  tab-jump defaults — rebind if you type those characters.
- [ ] (T2.7b) `cargo run -p mkrew-ui`, in a shell pane run a command with long output (`dir /s`):
  mouse-drag selects text (accent-tinted, readable, I-beam pointer), Ctrl+Shift+C copies it
  (paste elsewhere matches; the highlight clears), Shift+PgUp/PgDn and the wheel page through
  the history, typing returns to the live screen. In Claude Code (full-screen): the wheel
  scrolls its view (arrow keys), selection + copy still work. Ctrl+Shift+C is not sent to the PTY.
- [ ] (T2.7c) In a pane with long output press Ctrl+Shift+F: the find bar appears top-right
  (light + dark), typing highlights matches (amber, readable) and jumps to the nearest one,
  Enter / Shift+Enter walk older / newer matches and scroll the view, "No matches" / "✕ Invalid
  pattern" show, Esc or ✕ closes it, clears the highlights and typing goes to the terminal
  again. Clicking the bar of an unfocused split focuses that pane (border moves) and the bar.
- [ ] (T2.7d) In a tab with splits: Alt+Shift+←/→/↑/↓ moves the divider next to the focused
  pane and the sizes survive a UI restart; Ctrl+Shift+M fills the tab with the focused pane
  ("Pane zoomed" notice), again shows all panes; Ctrl+Shift+R (or double-click a tab) edits its
  title inline — Enter / clicking elsewhere saves, Esc cancels — and the new title survives a
  restart.
- [ ] (T2.8) Click "⋯" on the active workspace (or right-click a workspace row): the menu
  drops down below the row. "Open in Zed" (or Ctrl+Shift+Z) opens the folder in Zed; with
  `zed` off PATH the sidebar shows the "not found … Install Zed" hint instead. Pick another
  default agent: ✓ moves, and "+ Agent" / Ctrl+Shift+A (new agent tab) now starts that agent; survives a
  restart.
- [ ] (T2.9) **§15 stress, automated part**: `cargo build --release -p mkrew-daemon -p
  mkrew-fakeagent` then `cargo test --release -p mkrew-ui --test stress -- --nocapture` (6
  attached floods of ~14 MB each through the UI's `Router` + `Emulator`). Here it passed 3/3:
  round trip on the UI connection p50 ≈ 0.23 ms, p95 ≈ 1.3 ms; feeding one drained batch p50
  ≈ 3.7 ms, p95 ≈ 17 ms, max ≈ 23 ms; daemon RSS 33→37 MiB, test-process RSS 128→130 MiB (flat
  once the six 10k-line scrollbacks are full); daemon CPU was ≈ 1.5 cores, after T2.9a's flood
  pacing (ADR 0002) 66–76 % of a core, now asserted < 100 % in release. `verify` runs the same
  test in debug, where only correctness and daemon memory are asserted.
- [ ] (T2.9) **§15 stress, in the real UI**: open 6 panes (3 workspaces) with the fake agent
  flood profile (`agents/fake.toml` copy with `args = ["--scenario", "<file>"]`, the file a
  `flood` step with `lines = 750000` ≈ 50 MB), run them at once in a release build
  (`cargo run --release -p mkrew-ui`): typing in a 7th shell pane stays instant, the window
  repaints smoothly, every pane ends on "Flood done.", and memory (below) stays flat.
- [ ] (T2.9) **RAM < 150 MB** (§15, M2 criterion), procedure: release build, the daemon started
  by the UI, 3 workspaces, 6 live sessions (shell + fake agent; no flood), all panes shown once,
  then idle 1 min. Read "Memory (private working set)" of `mkrew.exe` and `mkrew-daemon.exe` in
  Task Manager → Details (or `Get-Process mkrew,mkrew-daemon | Select Name,WS,PM`). Expected:
  UI < 150 MB, daemon < 50 MB. Then repeat after the 6-pane flood above: the UI keeps a 10k-line
  scrollback per attached pane (≈ 100 MB for six full ones in the headless test process alone),
  so the UI may exceed 150 MB after floods — note the numbers here if it does.
- [ ] (T2.9) **§14 design check for M2** (no automatic screenshot capture): in light and dark OS
  theme take screenshots into `docs/screenshots/` of: empty window (no workspaces), sidebar with
  workspaces + sessions in every status, a tab bar with 2 tabs, a 3-pane split (focused border,
  dimmed others), an empty tab, the find bar with matches, the inline tab rename, the workspace
  menu, the kill/hide dialog, the "⚠ … sessions running" notice, an exited pane. Self-review per
  §14: no hard-coded colors/spacing (all in `theme.rs`), hover/focus/disabled states, empty
  states with one action + shortcut, body text contrast ≥ 4.5:1, status never by color alone.
- [ ] (T2.9) **Real Claude Code** in a UI pane (`agents/claude.toml`, your keys/login): Ctrl+C,
  Ctrl+R, Esc, arrows, Shift+Tab and bracketed paste reach it; full-screen redraws are clean;
  its status in the sidebar follows working → needs input → idle.
- [ ] (T2.9) **Reopen UI**: with 6 live sessions in split tabs, close the window and start the
  UI again: same workspaces, tabs, splits and sizes; every visible pane re-attached showing the
  current screen; hidden sessions still in the sidebar.

- [ ] (M2 wrap-up) M2 tagged `m2-done` with 8 of 11 criteria unticked. All of them wait on the
  manual T2.4–T2.9 checks above (sidebar/picker, tabs/splits, persistence, §13 shortcuts +
  Ctrl+C/Ctrl+R/Esc in Claude Code, Open in Zed, §14 design check, RAM < 150 MB, stress in the
  real UI). One §10 rule is still **not implemented**: detaching panes while the window is
  minimized. It is carried over to M3 as the first task. If a manual check fails, add a fix task
  to the M3 queue.

- [ ] (T3.1) **Minimize detaches**: with a busy agent pane visible, minimize the window
  (`mk session list` / daemon log: the UI's attachment is gone), let output continue, restore:
  every visible pane is back with the current screen and the focused pane has keyboard focus.

- [ ] (T3.4) **Integration install on the real home**: `mk integration install claude` and
  `codex`, then `status` (exit 0, no PATH warning); check `~/.claude/settings.json` keeps your
  settings + a `.bak` exists; start `claude` in a Mkrew pane, submit a prompt → working, finish →
  done (Claude's `/hooks` lists the 4 `mk hook claude` entries). `uninstall` both → your files
  as before.

- [ ] (T3.5) **OS notification + click**: restart the daemon (protocol v3), spawn the fake
  agent → a toast "<project> · fake / Needs input" appears (Windows: attributed to "Windows
  PowerShell" — no own AppUserModelID until packaging, M8); a second needs_input/done of the
  same session within 30 s shows none. Click the toast (also once from Action Center) → `mk`
  or the UI receives `notification.clicked` (the UI handles it from T3.7). Linux: same with
  your notification server.

- [ ] (T3.6) **Per-session status, dark and light** (§11, §14): spawn the fake agent and a
  shell in split panes. A working agent shows an hourglass on its tab and `working · Ns` with
  a still dot, then `needs input` with an amber pane border; the tab label shows the
  most urgent state's icon (needs input over done over working); the sidebar row text matches;
  the workspace row shows the working count and `?`. Hover the status in the tab tooltip and in
  the sidebar → "<state> · from hook|screen|daemon · Ns ago". Idle shows `idle · Nm`; an
  exited session shows `exited (code)`. Check contrast of the tab icons and
  that the tab tooltip reads well.

- [ ] (T3.7) **Inbox and notification click** (§10, §11): with two workspaces, let the fake
  agent ask in workspace A while B is shown → the Inbox lists `A: fake` with `?  needs input`;
  click it → A is shown with that pane focused. Answer and let it finish while B is shown →
  `✓ done` entry stays until you focus that pane, then leaves. With nothing pending the Inbox
  reads "Nothing needs you right now.". Minimize Mkrew, trigger needs_input, click the OS
  notification → the window is restored, in front, on that pane. Windows: check it really comes
  to the front and not only flashes in the taskbar (the click reaches the daemon, a background
  process; if it only flashes, the daemon should call `AllowSetForegroundWindow` for the UI
  process before sending `notification.clicked`).

- [ ] (T3.9) **M3 criteria that need real agents and eyes.** Do these after the T3.4–T3.7 checks
  above; tick the M3 criterion in `docs/PROGRESS.md` (or §18) once its check passes, else add a fix
  task. Restart the daemon first (protocol v3) with `mk` on PATH and `mk integration install
  claude` done.
  - **Claude approval → needs_input in ≤ 2 s** (criterion 2): in a Mkrew pane run `claude` and ask
    for something that needs a tool approval (e.g. "create a file hello.txt"). From the moment
    the approval prompt appears: within 2 s the tab shows a bell and its tooltip `Needs input` (hover: "from
    hook" or "from screen" — the screen pattern may win the race; note which, both pass), the
    sidebar Inbox lists the session, and one OS toast appears. Approve → `working` (from screen:
    no hook fires on approval), turn ends → `done` (from hook). If it takes longer, note the time and whether the first `mk hook` run
    was the slow part (first run can take seconds).
  - **Notification click focuses the pane** (criterion 3): the T3.7 click check, but with a real
    Claude approval toast and Mkrew minimized behind another app.
  - **Status on tab and sidebar** (criterion 4): the T3.6 check with real Claude in one
    pane and a shell in another, dark and light OS theme (§11, §14 design check); also
    `Ctrl+Shift+I` cycles through Inbox entries (T3.7a).
  - **Real omp working ↔ idle** (criterion 5): run `omp` in a Mkrew pane (`agents/omp.toml`,
    screen mode), send a prompt → `working` (hover: "from screen") while it streams, `idle`
    ≈ 3 s after output stops; send another prompt → `working` again. If it flips to idle while
    omp is still thinking or never leaves working (e.g. a blinking cursor/clock redraws), note
    what the screen shows; the next session tunes `idle_after_ms` / patterns (see the T3.8 note under "Questions with assumed defaults").

- [ ] (T4.7) **Task dialog.** Restart the daemon and app, open a workspace's Board
  (Ctrl+Shift+1). Empty board → "New task" button; Ctrl+Shift+N opens the dialog from anywhere
  (also from Terminals, switching to the Board). Type a title, Tab to the prompt, type several
  lines past the field height (it should scroll with the caret), paste with Ctrl+V, pick an
  agent chip, Enter in the title or Ctrl+Enter saves → card appears in Todo. Hover a card →
  "Edit" appears; change fields → Save updates the card; `mk task list` shows the change.
  Delete → native confirm → card disappears; delete a task whose session still runs → error
  in the dialog. Esc cancels. Check AltGr characters (e.g. `{ [ ] }` on a German layout) type
  into the fields. Dark + light theme screenshots for the §14 design check.

- [ ] (T4.8) **Board drag & drop.** With 3+ cards in Todo: drag one between two others → the
  accent line shows in the gap where it will land; drop → order changes. Drag to the end of
  Todo, into an empty column (free space under "No tasks") and to Review/Done → the card moves
  and `mk task list` shows the new status. Restart the app → order and columns persist. Check
  the drag preview follows the pointer smoothly, Edit still opens on click, and nothing moves
  when dropping a card back on its own place. Dark + light screenshots for §14.

- [ ] (T4.9) **Card actions.** On the Board: Run a Todo card (button, and click + Ctrl+Enter)
  → it moves to Running with the right agent; click it → the Terminals view shows its pane.
  Back on the Board, click its follow-up field, type a line, Enter → the agent receives it
  (check in its pane); Esc empties the field. A needs-input card takes a follow-up too. When
  it reaches Review, Approve → Done. Check that dragging a card does not also open its
  terminal, that Ctrl+Enter inside a terminal still reaches the agent, and AltGr characters
  type into the follow-up field. Dark + light screenshots for §14.

- [ ] (T4.10) **M4 wrap-up — the unticked M4 criteria.** `mk task` ↔ UI sharing is covered by
  `crates/mkrew-ui/tests/board_shared.rs`; the rest needs eyes or real agents:
  - **Create/edit/delete, drag, order persists** (criterion 1): the T4.7 + T4.8 checks above.
  - **Real agents with `arg` prompts** (criterion 2): give `agents/claude.toml` and
    `agents/codex.toml` `prompt_mode = "arg"` (or a copy), set each as a task's agent, prompt
    `fix "a&b" 100%`, Run from the Board → the session starts in the project folder (check
    `pwd`/the agent's cwd) and the agent receives the prompt verbatim (npm `.cmd` shims on
    Windows: T4.4). Also run a task with no agent → the workspace's default agent is used, and
    one with `prompt_mode = "type"` → the prompt is typed once the agent is ready.
  - **Card opens its terminal / follow-up** (criteria 4, 5): the T4.9 check above, with real
    Claude (follow-up while it works, answer at a permission prompt from the card).
  - **Board drag feel + §14 design check**: drag preview smoothness, drop line, card density,
    dark + light screenshots of a board with cards in every column (incl. an error row).

- [ ] (T5.4) **Undo task dialog.** In a git repo workspace run a task that edits a tracked file,
  adds a new file and `git add`s another; once it is in Review (close its terminal), hover the
  card → "Undo" → the dialog lists the files (M restored / A deleted / ? deleted) and a colored,
  scrollable diff; with the terminal still open the confirm is disabled with "Close the task's
  terminal first."; "Discard changes" restores the folder and closes the dialog. Edit a file
  after opening the dialog, then confirm → refused ("preview again"), the error shows and the
  preview reloads. A task whose run changed nothing → one sentence + "Close". Check a long diff
  (> 2000 lines → "cut short" note) scrolls smoothly, long paths ellipsize, Esc closes, and
  dark + light screenshots for §14 (destructive button legibility, hover).

- [ ] (T5.7) **Conflict badges.** Run two tasks in one workspace whose agents edit the same file
  within 60 s (e.g. with Claude hooks installed, or one working at a time): both cards on the
  Board and both panes (a badge at the top right) show "⚠ Conflict: <path>", the tooltip names the file(s); hover
  the badge → "Dismiss" clears it on both cards and panes; without dismissing, approving/moving
  one card to Review clears that card only. Long paths ellipsize; the ⚠ renders as a monochrome
  amber glyph (not a color emoji); hovering Dismiss shows its own tooltip; dark + light
  screenshots §14.

- [ ] (T5.9) **History viewer.** Run a fake/real agent session to exit, `mk daemon stop`, start
  the app: Terminals tab bar → "History" opens the dialog listing the workspace's finished
  sessions newest first (title/agent, "exited (code) · ran … · … ago"); the newest log replays
  in the right pane (colors, last screen, mouse-wheel scrollback, Ctrl+Shift+F find,
  Ctrl+Shift+C copy of a selection); ↑ / ↓ and clicks pick other sessions; Esc / Close returns
  the keyboard to the focused pane. A log > 1 MB shows the "Older output is left out" note.
  Empty workspace → "No finished sessions in this workspace yet." Dark + light screenshots §14.

- [ ] (T5.11) **M5 wrap-up — the unticked M5 criteria.** Watcher ignores and daily backups are
  ticked (automated: `file_watcher_records_changed_files_of_live_sessions_except_ignored_ones`,
  backup unit tests + `startup_marks_stale_sessions_exited`). Restart the daemon first
  (protocol v8), with `mk` on PATH and `mk integration install claude` / `codex` done (the
  native session id comes from hooks).
  - **Real Claude/Codex resume across a daemon restart** (criterion 1): run a Board task with
    `claude` and one with `codex` (`agents/claude.toml` `resume = "claude --resume {session_id}"`,
    `agents/codex.toml` `resume = "codex resume {session_id}"`); after the first turn, check a
    hook arrived (the sidebar status hover says "from hook"; `mk session list` does not
    print the native id). `mk daemon stop`
    while both are running/needs_input, start the app → each task gets a new session in the
    same tab slot, and the agent shows the SAME conversation (scroll back: the earlier prompt
    and answer). Send a follow-up → it continues with that context. A task whose agent has no
    `resume` (e.g. `shell`) → needs input + error row. Also check on Windows that the npm
    `.cmd` shim launch passes the resume argv (session id) through unchanged, and note if Codex's `resume` subcommand
    syntax differs in the installed version.
  - **Undo shows the diff and needs confirmation** (criterion 2): the T5.4 check above (backend
    already covered by daemon tests + `mk task undo` without `--yes` only previewing).
  - **UI warns on both cards** (criterion 3): the T5.7 check above, with two real Claude tasks
    (hooks installed) editing one file within 60 s; also note false positives from the
    "single working session" watcher heuristic (T5.6 note below).
  - **History viewable after a restart** (criterion 5): the T5.9 check above, with a real
    Claude session's log (alternate screen, colors, wide glyphs).
  - **§14 design check**: dark + light screenshots of the Undo dialog, a conflict badge on a
    card and a pane's conflict badge, and the History dialog.
- [ ] (T6.8) **Docs view** (logic covered by `docs.rs` unit tests + `tests/docs_view.rs`
  against the real daemon; rendering never seen): add a workspace with a `PLAN.md` using
  headings, nested lists, `- [ ]`/`- [x]` items, a table with `:-:`/`--:` columns, a fenced
  code block, a quote, a link, inline `code`, **bold**/_italic_/~~strike~~ and a rule.
  Ctrl+Shift+3 (or the "Docs" tab) → files listed (root `*.md`, `docs/**`), folder shown
  under the name, "N open" badge after creating a comment (`mk comment` has no create — use
  T6.9 or raw IPC). Check every block renders legibly in dark + light; Ctrl+Shift+E and the
  Preview/Source toggle switch to numbered source lines (long lines are not wrapped — check
  they stay readable; scroll a 5,000-line file smoothly). Edit the file in Zed → preview
  updates within ~1 s; delete it → "This file was deleted."; "Open in Zed" / Ctrl+Shift+Z
  opens the file (without `zed` installed → the install hint shows under the header). Empty
  workspace → "No Markdown files to review yet." + "Show terminals". Screenshots for §14.
- [ ] (T6.9) **Docs comments** (logic covered by `comments.rs` unit tests + `tests/docs_view.rs`;
  the margin was never seen): in Docs, click a paragraph (highlighted), Shift+click a later
  block → both picked; "Comment" / Ctrl+Alt+M → draft in the margin with "Lines a–b"; type,
  Enter → thread appears, the file's "N open" badge goes up. Same in Source view by clicking
  line numbers/lines. Hover a thread → Reply / Resolve; reply with Enter; Resolve → "✓
  Resolved" (dimmed), Reopen brings it back. Esc drops a draft. Edit the passage away in Zed →
  "⚠ Outdated"; `mk comment reply` from a session → reply shows live with "↩ Addressed".
  On a layout where Ctrl+Alt+M is AltGr+M (e.g. German "µ"), typing in a draft still inserts
  the character. Dark + light screenshots for §14.
- [ ] (T6.10) **Docs "Send to agent" / "View changes"** (logic covered by `doc_dialog.rs` unit
  tests; daemon delivery by the T6.5/T6.6 e2e; the dialogs were never seen): with 2 open
  comments on a plan an agent wrote, the header's "Send to agent" tooltip says "Send 2 open
  comments"; Ctrl+Shift+S opens the picker with that agent preselected ("edited this file"),
  ↑ / ↓ move, Enter sends → dialog closes, threads show "↑ Sent", the prompt is typed into
  the session (queued while it works). Select one thread's lines first → only that one goes.
  No live agent → "No agent is running…" + Close. After the agent edits the file, hover the
  thread → "View changes" shows the diff (−/+ rows, hunk band); unchanged file → "Nothing
  changed…". Dark + light screenshots for §14.
- [ ] (T7.7) **Files view** (logic covered by `files_view.rs` / `highlight.rs` unit tests;
  daemon side by `fs_list_read_and_find_follow_file_changes`; the view was never seen):
  Ctrl+Shift+4 (or the "Files" tab) → tree of the workspace, folders first, ▸/▾ chevrons,
  M/A/D/? letters on changed files (tooltip names them), a dot on folders holding changes.
  ↑ ↓ move the focus-ringed cursor (the list scrolls along), → opens a folder / goes to its
  first child, ← closes / goes to the parent, Enter or click opens a file. Ctrl+Shift+H and
  the "Show ignored" button show `target/`, `node_modules/` (muted names). Have an agent
  create, edit, rename and delete files → the tree and the opened file update within ~1 s.
  Open a `.rs`, `.ts`, `.py`, `.toml`, `.md` file → line numbers + syntax colors readable in
  dark and light (TOML has no bundled syntax → plain); click a line → raised band + accent
  number + "Line N"; "Open in Zed" / Ctrl+Shift+Z opens Zed at that line. A PNG → "This is a
  binary file." + size + "Open in Zed"; a > 2 MB log → "too large" notice; a 1 MB text file
  shows plain and scrolls smoothly. A `.md` → "Review in Docs" switches to Docs with it
  selected. Dark + light screenshots for §14.
- [ ] (T7.8) **Quick open** (logic covered by `quick_open.rs` / `files_view.rs` `reveal` unit
  tests; speed by the daemon `fs.find` perf test; the finder was never seen): Ctrl+Shift+O →
  "Open file · <workspace>" dialog listing files; type `mainrs` → fuzzy matches with matched
  chars in the accent color, the best one ringed; ↑ ↓ move (wraps, list scrolls along), Enter
  or a click opens it in Files with its folders opened and the cursor on it; Esc closes and
  the pane gets the keyboard back. Ctrl+V pastes into the query. In a 10,000-file repo typing
  feels instant. Dark + light screenshots for §14.
- [ ] (T7.9a) **Git view** (logic covered by `git_view.rs` unit tests; daemon `git.status`/
  `git.diff` by daemon e2e; the view was never seen): Ctrl+Shift+5 or the "Git" entry in the
  view rail (superseded by ADR 0027: the toolbar's "Git" segment) → branch name, "→ origin/main  ↑2 ↓1" (or "No upstream"), Working changes /
  Against base segments, "Base: main (auto-detected)". Changed files grouped Staged /
  Unstaged / Untracked with change letters and +/− counts; the first is selected and its diff
  shows: hunk headers on `diff-hunk-header`, added/deleted lines in the diff colors with old /
  new line numbers, "⋯ N unchanged lines" between hunks. ↑ ↓ / j k move files (list scrolls
  along), n / p move hunks (▸ marker, "Hunk 2 of 5", diff scrolls to it), b toggles the mode.
  Have an agent edit / create / delete files → list and diff update within ~1 s. A binary file
  or > 1 MB diff → notice + "Open in Zed". Clean repo → "No uncommitted changes." + "Against
  base" button. Group-title rows and file rows are the same height (scrolling a long list
  lands on the right file). Dark + light screenshots for §14.
- [ ] (T7.9b) **Git stage / unstage / discard** (logic covered by `git_view.rs` unit tests;
  daemon `git.stage/unstage/discard` by daemon e2e; the UI was never seen): in Git, hover an
  Unstaged file → "Stage" appears (always on the selected file), a click moves it to Staged;
  `s` / `u` stage / unstage the selected file, or after `n` / `p` only the current hunk of a
  modified file; "Stage hunk" / "Unstage hunk" on hunk headers do the same; a new/untracked
  file stages by path. "Discard…" on an Unstaged/Untracked file → "Discard changes?" dialog
  shows the file's diff, confirm is disabled until it loads, Esc/Cancel keep the file, the red
  confirm discards it (untracked file deleted). A failed stage shows "✕ Staging failed: …".
  Row heights stay uniform with the hover action. Dark + light screenshots for §14.
- [ ] (T7.9c) **Git base menu + Git keys** (logic covered by `base_dialog.rs`/`keymap.rs` unit
  tests; daemon `git.set_base` by e2e; the UI was never seen): "Change…" next to "Base: …" in
  the Git header opens "Base branch" with the current base, the field prefilled when set by
  hand (empty when auto-detected); type `develop` + Enter → header "Base: develop", Against
  base re-lists; "Auto-detect" → "Base: main (auto-detected)"; an invalid ref (`a..b`) shows
  "✕ …" and keeps the dialog; Esc/Cancel keep the base; typing b/n/p/s/u in the field types
  them. A repo with no main/master/origin → Against base shows "No base branch found." with
  a primary "Set base…". With the file list focused, b/n/p/s/u still work and their tooltips
  show the keys; rebinding e.g. `git_next_hunk = "alt-n"` in keymap.toml works. Screenshots
  dark + light for §14.
- [ ] (T7.9d) **Git diff syntax highlighting** (spans covered by `highlight.rs`/`git_view.rs`
  unit tests; the UI was never seen): open a `.rs`/`.ts` change in the Git view → keywords,
  strings, comments, numbers colored on context, added and deleted lines (on the green/red
  line backgrounds; check contrast dark + light); a deleted line inside a removed block
  comment stays comment-colored; a big diff (thousands of lines) opens without freezing the
  UI; an unknown file type (`LICENSE`) stays plain; the discard dialog's preview is colored
  too.
- [ ] (T7.10a) **Git commit box, Fetch / Push** (state covered by `git_actions.rs` unit tests;
  the UI was never seen): stage a file, press `c`, type a 2-line message (Enter breaks the line, typing
  `s`/`u`/`b` only types), Ctrl+Enter commits → box empties, list + ahead count refresh; with
  nothing staged the button is faded; a failing pre-commit hook shows its error under the box.
  Fetch on a repo with a real remote → "Fetching…", then behind/base update; Push → ahead goes
  to 0; a rejected push shows git's message wrapped under the header; Push is faded on a
  branch without upstream. Check the layout (box at the bottom of the left column, long
  messages scroll at ~8 lines) in dark + light.
- [ ] (T7.10b) **Git History** (state covered by `git_view.rs` / `git_history.rs` unit tests;
  the UI was never seen): press `h` or click "History" → the last 50 commits, the newest
  expanded with its files and the first file's diff; click another commit / file; j k walk
  across commits; hover a commit → full message + author; commit in a terminal → it appears
  on top while the selection stays; `b` / `h` go back. Check the 3 header segments fit
  without cutting (Windows font), row heights stay uniform, dark + light.
- [ ] (T7.10c) **Task "View changes"** (model covered by `git_view.rs` unit tests, daemon
  `since` by `git_view`/`daemon.rs` tests; the UI was never seen). Restart the daemon first
  (protocol v13). Run a task in a git workspace, let the agent edit + commit something, card in
  Review → hover → "Changes" → the Git view lists everything since the checkpoint (committed,
  uncommitted, untracked) with "Since abc1234 · task: …" and "Close"; no segment is active
  then — check that reads clearly; `h` and back returns to the task's list; `b` / Close → Working.
  Check the card footer (Changes / Undo / Approve) at the narrowest column width, dark + light.
- [ ] (T7.11b) **Diff-line comments in the Git view** (model covered by `git_view.rs` /
  `comments.rs` unit tests, the backend by `fake_agent_fixes_code_for_diff_comments_and_replies`;
  the UI was never seen). Restart the daemon first (protocol v14). In a task's "Changes", click a
  `+` line, Shift+click a later one → accent bar + accent numbers; Ctrl+Alt+M (or "Comment") →
  margin opens with the draft; Enter saves; reply / resolve / reopen; Ctrl+Shift+S → the task's
  session is offered first ("ran this task"); send to a real Claude / Codex → it fixes the code
  and `mk comment reply` shows "↩ Addressed" live. Check the margin + diff width at 1280 px,
  that typing in the draft never stages (`s`), and that Docs never lists the diff threads. Dark
  + light.
- [ ] (T7.12) **M7 wrap-up — the unticked M7 criteria.** Two criteria are ticked (automated:
  real-`git` integration tests on `tempfile` repos; `GitBackend` + the 10,000-file status perf
  test `git_view::tests::status_of_a_10000_file_repo_meets_the_budget`). The backend of every
  other criterion is covered by daemon/CLI e2e (`fs_list_read_and_find_follow_file_changes`,
  `git_set_base_is_announced_persists_and_null_means_auto`,
  `git_status_and_diff_follow_the_project_base_and_reject_bad_input`,
  `git_stage_unstage_discard_and_commit_with_git_changed_events`,
  `git_log_show_push_and_fetch_with_a_local_remote`, `fake_agent_fixes_code_for_diff_comments_and_replies`,
  CLI `project_update_sets_and_clears_the_git_base`), the `fs.find` perf test
  `files::tests::find_over_10000_files_meets_the_budget` and the UI model unit tests; no M7
  view was ever seen. Restart the daemon first (protocol v14), with `mk` on PATH.
  - **Files view** (criterion 1): the T7.7 check above.
  - **Quick open < 100 ms** (criterion 2): the T7.8 check above, in a real 10,000-file repo
    (e.g. a Zed or rust-lang checkout); typing must feel instant end to end (daemon + UI).
  - **Git header + grouping** (criterion 3): the T7.9a check above.
  - **Against base** (criterion 4): on a feature branch of a repo with `origin/HEAD`, Against
    base lists only the branch's own changes (compare with `git diff $(git merge-base HEAD
    origin/main)`); delete `origin/HEAD` → falls back to `main`, then `master`; the T7.9c base
    menu and `mk project update <p> --base develop` / `--auto-base` both change the header.
  - **Unified diff, stage/unstage, discard** (criterion 5): the T7.9a, T7.9b and T7.9d checks.
  - **Commit, push, fetch** (criterion 6): the T7.10a check against a **real remote** (GitHub
    or similar, your credentials): Fetch brings new upstream commits (behind count), Push sends
    the current branch to its upstream only; a diverged branch → push is rejected with git's
    message, never forced (check the remote's history afterwards).
  - **History** (criterion 7): the T7.10b check above in a repo with > 50 commits (exactly 50
    listed, per-commit diffs open).
  - **Task "View changes"** (criterion 8): the T7.10c check above.
  - **Diff-line comments, real agent** (criterion 9; the fake-agent e2e passes): the T7.11b
    check with real Claude **and** Codex — the code prompt arrives as one message, the agent
    fixes the code (not just answers) and runs `mk comment reply c_… "…"` per comment. If it
    does not, note what the §12 code prompt is missing.
  - **§14 design check**: dark + light screenshots of Files (tree + highlighted viewer), Quick
    open, Git (Working / Against base / History / task changes, commit box, margin threads),
    the base and discard dialogs.
- [ ] (T6.11) **M6 wrap-up — the unticked M6 criteria.** The fake-agent E2E criterion is ticked
  (automated: `fake_agent_addresses_sent_comments_and_replies_to_each`). The backend of every
  other criterion is covered by daemon/CLI e2e (`docs_are_listed_read_and_external_edits_reanchor_comments`,
  `comment_threads_reply_resolve_reopen_and_agent_replies_address_them`,
  `comments_sent_to_a_working_agent_are_typed_once_it_asks`, `comment_list_and_reply_from_inside_a_session`)
  and `crates/mkrew-ui/tests/docs_view.rs`; what is left needs eyes or real agents. Restart the
  daemon first (protocol v11), with `mk` on PATH.
  - **Docs list + preview** (criterion 1): the T6.8 check above; also have an agent create a
    `.md` outside the review globs (e.g. `notes/x.md`) → it is listed (recently changed).
  - **Comment on a selection, threads** (criterion 2): the T6.9 check above; restart the daemon
    and the app → threads and statuses are still there.
  - **External edits in Zed** (criterion 3): edit the commented passage in Zed (save) → preview
    refreshes, a comment above a newly inserted paragraph moves down with its passage, a
    deleted passage → "⚠ Outdated"; undo in Zed → back to open.
  - **Real Claude/Codex review round trip** (criteria 4, 5): Claude writes `PLAN.md` from a
    Board task; add 2 comments; "Send to agent" while Claude is still working → the prompt is
    typed only once it stops, arrives as ONE pasted message with its line breaks (T6.5/T6.6
    notes below: bracketed paste through ConPTY), Claude edits the plan and runs
    `mk comment reply c_… "…"` per comment → replies appear live, threads show "↩ Addressed".
    Repeat with Codex. If the agent does not know `mk`, note what the §12 prompt is missing.
  - **View changes** (criterion 6): the T6.10 check above, on the threads Claude just addressed.
  - **§14 design check**: dark + light screenshots of the Docs view (preview with margin
    threads, source view), the Send-to-agent picker and the View-changes dialog.
- [ ] (T8.3) **Dev server UI.** — superseded by the 2026-10-07 Run button section (ADR 0018).
  Restart the daemon (protocol v16). Workspace menu (⋯ /
  right-click) → "Dev server settings…": type `npm run dev` (or `python -m http.server`), Tab
  flips "Start it when the daemon starts", Enter saves (Esc keeps). The tab bar then shows
  "Start dev server" (tooltip = the command); clicking it switches to Terminals and shows the
  tab labelled "Dev server" with the command running; the sidebar row shows "▶ dev"; the
  button and the menu item become "Stop dev server" → the pane shows it exited, "▶ dev" goes
  away. Start again → the same tab is reused. Clear the command → no Start button. With
  auto-start on: `mk daemon stop`, start the app → the dev server runs. Check the dialog and
  the indicator in dark + light (§14).
- [ ] (T8.5) **Command palette.** Ctrl+Shift+P opens "Command palette"; typing filters
  (matched chars in accent, shortcuts muted on the right), ↑↓ / click pick, Enter runs, Esc
  closes and the keyboard is back where it was. Check: in a terminal pane "Terminal: Copy" /
  "Find in scrollback" act on that pane; in Git (list focused) "Git: Stage…", "Git: Fetch",
  "Git: Push", "Git: Discard changes to selected file…" (opens the confirmation); on the board
  with a Review card selected "Task: View changes of selected task"; "Dev server: Start/Stop"
  with a dev command set (— superseded by the 2026-10-07 Run button section (ADR 0018));
  "Go to workspace / session / task" switch to it (a task selects its
  card on the board). Dark + light screenshots (§14).
- [ ] (T8.6) **Keymap settings.** With no `<config>/mkrew/keymap.toml`, Ctrl+, (and the palette's
  "Global: Open keymap settings") creates it with every command commented at its default and
  opens it in Zed; a second Ctrl+, opens the same file unchanged. Uncomment
  `close_pane = "ctrl-shift-k"` (taken by add_workspace), add `nope = "ctrl-1"` and
  `find = ""`, restart: the sidebar shows the first error (+2 more), Ctrl+Shift+P lists three
  "Keymap error: …" rows at the top, picking one opens the file; Ctrl+Shift+X still closes a
  pane. Without Zed on `PATH` the error shows in the sidebar.
- [-] (T8.7) **Windows installer (MSI).** Dropped by ADR 0071: the Inno setup is the only
  Windows installer; see "2026-10-21 In-app update".
- [ ] (T8.7) **tar.gz.** Built and listed only with fake binaries (test). Check the Release
  workflow artifacts on Linux and macOS (macOS is not in CI, so gpui may not build there):
  unpack, `bin/mk --help`, `bin/mkrew` starts and spawns `bin/mkrew-daemon`.
- [ ] (T8.8) **README walkthrough.** Follow README "Install" → "Configure agents" → "Uninstall"
  once on a clean machine (MSI on Windows, tar.gz on Linux) and fix any step that does not match.
- [ ] (T8.9) **§15 measurements not taken here** (ADR 0009): run `bash scripts/measure.sh` /
  `pwsh scripts/measure.ps1` once yourself (the headless session ran the three tests they call,
  not the scripts) and on Linux; measure key press → glyph on screen (< 16 ms, needs eyes or a
  screen recorder: `scripts/measure-spike.sh`'s `--probe-keys` only covers the M0 spike); the
  50 MB-per-pane flood is the T2.9 check above. Update the ADR 0009 / README tables if the
  numbers differ.
- [ ] (T8.10) **M8 wrap-up — the unticked M8 criteria.** The README criterion is ticked (written,
  walkthrough above still open). The backend of every other criterion is covered by automated
  tests (`project_dev_server_settings_are_added_updated_and_cleared`,
  `dev_server_runs_once_in_its_own_tab_stops_and_auto_starts_after_a_restart`, CLI
  `project_dev_server_is_configured_on_add_and_update`, `keymap::tests::{template_parses_to_the_defaults_commented_or_not,
  edited_template_reports_a_duplicate, ensure_file_creates_the_template_once}`, `palette::tests`, `crates/mkrew-cli/tests/packaging.rs` and `crates/mkrew-ui/tests/measure.rs`); no
  M8 view was ever seen and no installer was ever built. Restart the daemon first (protocol v16),
  with `mk` on PATH.
  - **Command palette + keymap** (criterion 1): the T8.5 and T8.6 checks above.
  - **Dev server** (criterion 2): the T8.3 check above, with a real dev command (`npm run dev`
    or similar) — it keeps running while you switch views, and auto-start works after a reboot.
  - **Installer + tar.gz** (criterion 3): the two T8.7 checks above — the MSI on a **clean**
    Windows (VM or Windows Sandbox), the tar.gz on Linux.
  - **§15 checks** (criterion 5): the T8.9 check above (key → glyph latency is the only row
    not measured).
  - **§14 design check**: dark + light screenshots of the command palette (with keymap error
    rows), the dev server settings dialog, the tab-bar Start/Stop button and the sidebar "▶ dev".
- [ ] (T9.11) **M9 wrap-up — the unticked M9 criteria.** The settings criterion is ticked. The
  backend of every other criterion is covered by automated tests (daemon e2e
  `session_read_shows_the_prompt_line_and_the_answer_goes_through`,
  `a_turn_that_edits_two_files_reports_both`, `settings_are_reread_and_errors_reported_in_status`;
  `notify::tests::switches_and_sound_follow_the_settings_file` + `notify::decide` unit tests;
  `awake::tests::{held_while_an_agent_works_and_released_five_seconds_after_the_last_stops,
  working_again_within_the_linger_keeps_it_held}`; UI `peek`, `broadcast`, `turn`, `inbox` unit
  tests + snapshots); no M9 view was ever seen, no sound heard, no real inhibitor checked. Restart
  the daemon first (protocol v17), with `mk` on PATH. Details of each check: the "Questions with
  assumed defaults" entries T9.6–T9.10.
  - **Peek + quick reply** (criterion 2): fake agent `ask` scenario → hover its Inbox row and its
    sidebar row 300 ms → popover with the last lines, state + age; click `y` → the agent goes on
    without leaving the view. Then Ctrl+Shift+Space from a focused terminal, ↑/↓, type a reply +
    Enter, Esc → the terminal has the keyboard again. Repeat once with a real Claude permission
    prompt (numbered choices, not y/n: answer through the typed input, e.g. `1` + Enter).
  - **Turn summary** (criterion 3): fake agent `edit_files` with 2 paths (or Claude editing 2
    files in one prompt) → Inbox row and tab tooltip show `done · 2 files · …`.
  - **Sound** (criterion 4): `notify.sound = true` → a needs_input toast plays the sound on
    Windows (macOS/Linux if available); `sound = false` → silent; `notify.done = false` → no toast
    on done; `notify.needs_input = false` → no toast on needs_input.
  - **Keep awake** (criterion 5): while an agent works, `powercfg /requests` (admin) lists
    `mkrew-daemon` under SYSTEM; gone ~5 s after it stops; a shell running a command never shows.
    `cargo clippy --workspace --all-targets -- -D warnings` on Linux and macOS (backends never
    compiled there); on Linux `systemd-inhibit --list` shows it while an agent works.
  - **Broadcast** (criterion 6): two real agents (Claude + Codex, one working, one idle) →
    palette "Agent: Broadcast to agents…" → both checked → type + Enter → each agent gets the text
    once, rows show "queued" / "sent"; kill one and send again → "failed: …".
  - **Inbox last line** (superseded by ADR 0034/0036) (criterion 7): an agent waiting in the Inbox shows its last non-blank
    screen line (e.g. the `(y/n)` prompt) under its name.
  - **§14 design check**: dark + light screenshots of the peek popover (needs_input with `y`/`n`
    and a plain one), the broadcast dialog after a send with mixed results, an Inbox row with last
    line + turn summary, and a tab tooltip with the summary.
- [ ] (T10.10) **M10 wrap-up — the unticked M10 criteria.** The send queue criterion is ticked.
  The backend of every other criterion is covered by automated tests (daemon e2e
  `a_queued_text_removed_while_working_is_never_typed`,
  `attachments_are_saved_per_session_and_bad_ones_rejected`; `attachment::tests::cleanup_*`;
  core `prompt::tests` (seed + render); UI `composer::tests` (`file_ref`, `selection_prefill`,
  `typed_paths`, `attachment_ext`, drafts), `lifecycle::tests::run_with_updates_the_agent_then_runs`,
  `board::tests::run_with_is_offered_on_todo_and_review_cards_without_a_live_session`); no M10
  view was ever seen and no real agent received a composer send. Restart the daemon first
  (protocol v19), with `mk` on PATH. Details of each check: the "Questions with assumed defaults"
  entries T10.2–T10.8.
  - **Composer feel** (criterion 1): Claude pane → Ctrl+Shift+Enter → type 3 lines (Enter) →
    Ctrl+Enter → Claude receives one paste (one prompt, not 3) + Enter. Type a draft, Esc, focus
    another pane and come back, Ctrl+Shift+Enter → draft intact. Send while Claude works → the
    text is listed with ✕, the pane's floating badge shows `⧗ 1 queued`, typed once Claude is idle.
  - **`@` picker** (criterion 1): in the composer type `@` → quick-open over the workspace → pick
    a file with a space in its path → `@"dir/my file.md"` typed; Esc on the picker types `@`;
    `composer.file_ref = "{path}"` in `settings.toml` → the next pick types the bare path.
  - **Prompts** (criterion 3): delete/rename `<config>/mkrew/prompts/` → the next pick re-seeds
    the 3 samples; insert one from the palette ("Insert prompt…"), the composer ("Prompts…") and
    the task dialog ("From prompt…"); a prompt with `{file}` while no file is open shows the
    muted "left empty" note.
  - **Send selection** (criterion 4): Ctrl+Shift+L with a picked line in Files, picked new-side
    lines in Git and selected text in a terminal → the dialog defaults to the most recently
    active agent → Enter → that session's composer opens prefilled (`` `path:a-b` `` for
    Files/Git, then the fenced text).
  - **Drop/paste** (criterion 5): the T10.8 entry below (Explorer drop, Win+Shift+S +
    Ctrl+Shift+V, browser image); after a session has ended > 7 days ago (or set its `ended_at`
    back in the DB) its `<data>/mkrew/attachments/<session>/` dir is gone within an hour.
  - **Run with…** (criterion 6): hover a Todo card → "Run with…" → pick Codex → the card's agent
    becomes Codex and a Codex session starts; on a Review card with no live session too; a card
    with a live session shows no button.
  - **§14 design check**: dark + light screenshots of the docked composer (draft + 2 queued
    rows), the prompt picker with preview + "left empty" note, the send-selection dialog, the
    task dialog multi-line prompt, and the "Run with…" picker anchored on a card.
- [ ] (T11.9) **M11 wrap-up — the unticked M11 criterion and the M11 views.** Four of five
  criteria are ticked; their backend is covered by automated tests (snapshot real-git +
  `snapshot_of_a_10000_file_repo_meets_the_budget` (release only), daemon e2e
  `a_hook_turn_start_is_snapshotted_before_the_agent_edits`,
  `turns_are_listed_previewed_and_restored`,
  `hook_edits_are_announced_attributed_and_diffed_since_a_turn`; UI `turns_dialog::tests`,
  `follow::tests`, `git_view` since/changed-by tests + snapshots). No M11 view was ever seen and
  no real agent ran a turn. Restart the daemon first (protocol v21), with `mk` on PATH and `zed`
  on PATH. Details: the "Questions with assumed defaults" entries T11.1–T11.7.
  - **Turns + restore** (criterion 2): Claude in a git project, two prompts that each edit a
    file (one prompt also creates a new file) → the tab menu "Turns…" lists both newest first
    with time, files and +/−; "Restore before turn 2" → preview lists the changed file and the
    new file as deleted → confirm → files are back as before turn 2, `git status` shows HEAD,
    branch and index unchanged; while Claude works the button is disabled. Cancel in the preview
    returns to the list.
  - **Since turn / Changed by** (criterion 4): "Diff since" on a Turns row → Git view header
    `Since turn n of claude #k` with only the files changed since then (incl. untracked);
    with two agents editing different files → "Changed by" chips filter the list per session.
  - **Follow in Zed** (criterion 5, the unticked one): the tab menu's "Follow in Zed" for a Claude pane
    (and the palette command) → while Claude edits several files, Zed opens the last edited file
    ~1.5 s after the edits stop (`zed.follow_debounce_ms`), at the edited line (checks the
    undocumented `structuredPatch` line, T11.5); off again → no more opens. Without `zed` on PATH
    nothing breaks (only logged).
  - **Perf on Windows** (criterion 3): run
    `cargo test --release -p mkrew-daemon snapshot_of_a_10000_file_repo_meets_the_budget` once on
    your machine (and with a large real repo: a turn start should not feel slower).
  - **§14 design check**: dark + light screenshots of the Turns dialog (a working session with
    restore disabled, and an idle one), the restore-before-turn preview, the Git view in Since
    turn mode with the Changed by chips, and the title bar Share icon highlighted (following; `[features] share`).
- [ ] (T13.11) **M13 wrap-up — the M13 views with real agents.** The first four M13 criteria are
  ticked: their backend is covered by automated tests (daemon real-git tests in the worktree,
  merge and remove modules, e2e with the fake agent for worktree run/resume, `fs.*`/`git.*` on a
  worktree and `task.fanout` with 2 fake profiles; core usage readers on fixture transcripts;
  UI `usage::tests`, compare/fan-out/worktree dialog tests + snapshots). No M13 view was ever
  seen and no real agent ran in a worktree. Restart the daemon first (protocol v23), with `mk`
  on PATH. Details: the "Questions with assumed defaults" entries T13.3–T13.10b.
  - **Worktree run** (criterion 1): in a git project with an ignored `.env` listed in
    `.worktreeinclude`, create a task with "Run in a worktree" ticked → Run Claude → it works in
    `<data>/mkrew/worktrees/<project>/<task>` on branch `mkrew/<slug>-…` (card shows `⎇`),
    `.env` is copied; your checkout's branch, HEAD, `git status` and files are unchanged. Check
    the `mkrew: .worktreeinclude skipped …` banner line with an unignored entry (a full-screen
    agent may paint over it). Quit the daemon mid-task and restart → the session resumes in the
    same worktree.
  - **Files / Git on a worktree** (criterion 2): the "Showing Project | <task>" chips in Files
    and Git switch to the worktree; commit the agent's work there from the Git view.
  - **Merge / Remove** (criterion 2): "Merge back…" on the Review card lists the commits →
    Merge → `git log` on your branch shows the `--no-ff` merge. Make a conflicting change on
    both sides → "Merge aborted" + the files, your checkout untouched. Close the agent's terminal
    (removal is refused while it runs), then "Remove worktree…" with an unstaged/untracked file
    → listed, "Discard…" → removed (staged files must be unstaged or committed first); with an
    unmerged branch → "branch kept".
  - **Fan-out, Compare, Pick** (criterion 3): "Several agents…" on a Todo card → Claude + Codex
    → two child cards run in their own worktrees, the group card shows both states; once both
    are in Review → "Compare" shows files/±/run time per child → "Pick" one → merge → original
    moves to Review; close the other child's terminal → "Remove the other worktree" (plural
    with more children) removes it.
  - **Usage** (criterion 4): with the hook-enabled sample profiles (usage needs the native
    session id from a hook), after a few Claude and Codex turns, the composer shows `ctx N%`
    (amber `⚠` from 80 %), cards `12.3k tok`, sidebar rows a total; compare the numbers with
    Claude's `/cost` / `/context` and Codex's `/status`. Check `context_window` in the sample
    profiles against your models (T13.9).
  - **Known M13 UI leftovers** (decide if any needs a fix task): no palette/keyboard for
    Compare, cancelling the Pick merge does not reopen Compare, Compare is not live; the
    worktree checkbox and fan-out picker are mouse-only; Merge/Remove are hover buttons (no "…"
    card menu); no CLI merge/remove; `turn.restore` is refused for worktree tasks; rerunning a
    task after removal with a kept branch fails (branch exists).
  - **§14 design check**: dark + light screenshots of the task dialog with the worktree
    checkbox, a card with `⎇ mkrew/…` and `tok`, the worktree target chips, the Merge back and
    Remove worktree dialogs (incl. conflict and discard steps), the fan-out picker, a group card,
    the Compare modal, and a composer with `ctx` normal and amber.
- [ ] **History, Thread, New file through the daemon (this computer's window):** History of an ended
  session replays as before (cut notice on a long one); the session panel's Thread follows a running
  Claude Code session; Files → New file, New folder and Add to .gitignore work in a project and in
  a worktree task.

## Questions with assumed defaults

_Decisions the agent made on its own. Override them here if you disagree._

- 2026-10-10 voice input (ADR 0045): a toggle (press, then press again) instead of
  hold-to-talk, because the UI has no key-up handling. Shortcut Ctrl+Shift+D. The key is read
  from an environment variable, never from settings.toml. The language is detected per
  recording. The text goes to whatever has the keyboard when it arrives, else to the clipboard.
  Override in keymap.toml / `[voice]`.
- (compact sidebar) **Rail details:** key Ctrl+Alt+B (Ctrl+Shift+B stays hide/show); icon
  `⇤` / `⇥` in the status bar next to `◧`; width 56 px scaled with the font size; entering the rail
  clears the filter and chip; no hover peek on the rail (the tooltip replaces it, keyboard peek
  stays); pin marks, times, `▶` and hover actions are left out (menus still reach Pin and the
  workspace actions; removing a session needs the full sidebar); Ctrl+Alt+B is AltGr+B; no
  workspaces = only `+`; not remembered across restarts. ADR 0040.
- (T13.8b) **Compare and Pick:** "Compare" is an always-visible button on a group card once every
  child is in Review (accent when selected). The modal shows one column per child: agent, branch,
  run time, files changed and +/− since the child's checkpoint (`git.status` base mode on its
  worktree; binary files count as a file with no lines), "Git view" (= the card's Changes) and
  "Pick". It is read once when opened (not live). Pick opens the normal Merge back dialog for that
  child; only a successful merge moves the original to the end of Review (a conflict moves
  nothing). The merged dialog then offers "Remove the other N worktrees" (one confirmed click, no
  second step): each other child with a worktree gets `task.remove_worktree`; a child whose
  terminal still runs is skipped with "Close its terminal first", a dirty worktree reports the
  daemon's refusal; unmerged branches are kept (`branch -d`). The children stay in Review.
- (T13.8a) **"Run with several agents…" UI:** no "…" card menu yet, so it is a hover-shown
  "Several agents…" button next to "Run with…" on Todo / Review cards (not on fan-out children,
  not on an original that already fanned out), plus the palette entry "Agent: Run selected task
  with several agents…". It shows on non-git workspaces too; the daemon's refusal appears as the
  board's card error. The picker keeps tick order (= child order), caps at 5 (other rows faded),
  and runs children at the new-pane size (80×24, panes resize them). The group card's agent line
  reads "N agents", one line per child (agent + status), and hides any run of its own from
  before the fan-out. An original can no longer be Run / Run with… from the UI. Picker has no
  keyboard support (like the M10 "Run with…" leftover).

- (T13.7) **`task.fanout` rules:** refused outside a git repo (agents would share one folder),
  for a running task, a fan-out child, a task that already fanned out, and duplicate profiles
  (two children with the same title). ` · <agent>` is the profile's `name`. Children are created
  even if some fail to start: the call errors naming the failures, the original moves to Running
  only if one started. The original can no longer be `task.run` (its children run instead), and
  startup resume skips it. `cols`/`rows` (default 120×30) added to the request (SPEC updated).
- (T13.6) **Merge back… / Remove worktree… UI:** there is no "…" card menu yet, so both are
  hover-shown quiet buttons on Review / Done cards whose worktree exists (next to Undo /
  Changes); they move into the "…" menu once it exists (M10 leftover). The merge dialog lists
  the worktree's `git.log` minus the checkout's (50 each, so a checkout > 50 commits past the
  fork may list a few shared ones) and disables Merge while the worktree has any uncommitted
  file, the checkout has staged/unstaged changes (untracked allowed, as the daemon), HEAD is
  detached, or there are no new commits; "Open Git view" goes to the worktree. The remove
  dialog lists uncommitted files; "Discard…" → "Discard files" (Esc / "Keep files" go back)
  discards unstaged + untracked ones via `git.discard`; staged changes must be unstaged or
  committed in the Git view. Results: "Merged", "Merge aborted" + conflicting files,
  "Worktree removed" (+ branch kept or deleted). Hidden card buttons still take layout space.

- (T13.5) **Merge back / Remove worktree rules:** merge is refused (`invalid_state`, files named)
  when the worktree has any uncommitted or untracked file, or the user's checkout has staged or
  unstaged changes; untracked files in the user's checkout are allowed (git itself refuses a
  merge that would overwrite one). Merge is allowed while the task's agent session is still
  live (it does not touch the worktree); removal is refused while one is live ("stop it
  first") because the agent's cwd is the worktree. Neither changes the task's status. After
  removal the task keeps `worktree` on; running it again creates a fresh worktree — which
  fails while a kept (unmerged) branch of the same name still exists (delete or rename it by
  hand). A worktree folder deleted by hand is pruned and its branch deleted with `-d`.
  `task.remove_worktree` on a dirty worktree returns `invalid_state` naming the files; the UI
  (T13.6) shows them via `git.status` on the worktree target.
- (T13.4b) **Worktree target chooser:** "Showing Project | <task title>…" chips (hidden while no
  task of the workspace has a worktree), under the Files tree header and at the top of the Git
  header; switching starts that view over on the target (the Git commit draft is kept).
  "Changes" on a worktree card and "Diff since" on a worktree task's turn switch the Git view to
  that worktree. On a worktree: "Review in Docs" is hidden (Docs are project-only), "Changed by"
  and diff comments stay project-scoped, quick open still finds project files. Chips are
  mouse-only like "Changed by" (no palette command / focus ring yet). Check that `⎇` renders
  (font fallback) on Windows in both themes.

- (T11.6) **"Turns…":** ADR 0106 removed the pane header, so "Turns…" is in the tab menu (right-click a tab)
  and the palette command "Agent: Turns…" (with `[features] turns`).
  The dialog lists turns newest first
  (↑/↓, Enter restores before the selected one); "Restore before" opens the task-undo preview
  and confirm (titled "Restore before turn n?"); Cancel goes back to the list. The "Diff since"
  entry moves to T11.7, which builds the Git view's "Since turn" mode it opens.
- (T10.6) **Send selection (Ctrl+Shift+L):** the session picker is §12's "Send to agent"
  dialog in a selection mode (title `Send selection · path:a-b`, confirm "Open composer").
  Files picks only one line (§12A), so it sends that line (`` `path:n-n` ``); multi-line picks
  in Files (Shift+click) would be a follow-up. "Most recently active" = the live agent whose
  state changed last. Git sends the picked new-side lines with their indent; Files sends tab-
  expanded lines (as shown). The prefill is typed after the draft on a new line. Nothing picked
  → the key does nothing (the palette still lists it in Files/Git). `{selection}` in prompts =
  the raw picked lines of the shown view (Files or Git), not fenced.

- (T10.5) The three prompt entry points ("Insert prompt…" in the palette, "Prompts…" in the
  composer, "From prompt…" in the task dialog) open one modal picker (list + rendered preview +
  muted "left empty" note), not dropdown menus. A pick is appended to the composer draft / task
  prompt. `{file}` = the workspace's file open in Files, else the one selected in Git; `{task}` =
  the session's task (composer) or the dialog's title; `{selection}` stays empty until T10.6.
  The Board follow-up is now the multi-line box: Enter = new line, Ctrl+Enter sends (§20B.1).

- (T4.1, ADR 0004) Tasks without an agent store `agent_profile = ''` = workspace default at run
  time; deleting a task is refused while one of its sessions is live, exited sessions are kept
  as free terminals (`task_id` = NULL); new `task.deleted` event. `task.move` accepts any status
  (the user can drag cards anywhere, SPEC §5).

- (T0.1) Crate license: no `license` field set yet (SPEC §19 leaves it open). Default: decide
  when the repo goes public.
- (T0.1) Rust edition 2024 for all crates; clippy `unwrap_used`/`expect_used` warn (denied by
  verify), allowed in tests via `clippy.toml`.
- (T0.2) gpui source: use crates.io `gpui-pre = "=0.3.7"` (renamed to `gpui`) instead of a git
  dep on zed `main`, because `gpui-component` 0.7 pins exactly that version. Note: `gpui-pre`
  is a third-party snapshot of Zed published by the gpui-component maintainers, not by Zed
  itself (supply-chain trust choice). See ADR 0001.
- (T0.2) Keep `portable-pty` 0.9 (SPEC §4) despite known ConPTY EOF quirks; alacritty's own
  `tty` module (what Zed uses) is the fallback if it blocks. Use crates.io
  `alacritty_terminal` 0.26, not Zed's fork.
- (T0.2) Release builds of gpui on Windows need `fxc.exe` (Windows SDK) — the spike is built in
  debug mode by verify, so no install is required now.
- (T0.3) `spike-term` has a lib target but uses `anyhow` (not `thiserror`, SPEC §17) because it
  is throwaway spike code and `portable-pty` itself returns `anyhow::Error`. Real crates
  (`mkrew-daemon` etc.) will follow §17.
- (T0.4) Terminal fixtures are stored as escaped text (`\e`, `\r`, `\xNN`; literal line breaks
  ignored) instead of raw bytes: readable, diffable, immune to git CRLF conversion, and the
  agent's file tools cannot write raw control bytes. Raw recordings must be converted first.
- (T0.5) Spike design tokens live in `crates/spike-term/src/theme.rs` (no `mkrew-ui` crate
  yet). The ANSI palette is the agent's own choice harmonized with §14; light-theme "white"
  ANSI colors are darkened (`#8A8C94`, `#55575F`) so they stay readable on `#FAFAF9`. Cursor is
  always an accent block (shape/unfocused style later).
- (T0.6) Spike input has no IME/`InputHandler`: IME composition (Vietnamese Telex, CJK) and
  dead keys may not reach the PTY. Done 2026-10-07: `mkrew_ui::ime::Typing` is the input
  handler of every text field and terminal. Paste is Ctrl+Shift+V only (§13); Shift+Insert/right-click later.
- (T0.6) PTY writes (keys, paste) are blocking writes on the UI thread; a huge paste into a
  child that is not reading could stall the window. Default: acceptable for the spike; the
  daemon (M1) owns PTY writes on its own thread.
- (T0.7) `spike-term -- <cmd>` resolves the program itself (PATH + `PATHEXT`, then `.ps1`;
  never the extensionless npm sh shim) and runs `.ps1` via `powershell.exe -File`. `.cmd`/`.bat`
  go straight to CreateProcessW, so cmd.exe re-parses args: quoted args with a space in the
  shim path, or `& | % ^` in args, can break (BatBadBut). Default: fine for the spike; the
  daemon's command lookup (M1) must build `cmd.exe /d /s /c "..."` with cmd-aware escaping.
  `-- <cmd>` starts in the current directory.
- (T0.8) SPEC §15 "Idle CPU < 1 %" is read as % of one core (stricter); measured ~3 % of one
  core (~0.25 % of a 16-thread machine). Stats use `sysinfo` 0.31 (already in the tree via gpui)
  because `unsafe` is denied and `powershell`/`tasklist` are not available to headless sessions.
  Added T0.8a (wake-on-output + reader coalescing, re-measure) before the T0.9 wrap-up, since
  idle CPU, key latency and the flood frame gap miss §15 for likely fixable reasons.
- (T0.8a) Output drains are paced by painted frames (at most one per display refresh, §10), not
  capped at 60 Hz. On this 165 Hz display a 50 MiB flood costs ~0.8 core of UI CPU (frames
  track refresh, gap max 18–24 ms); a 60 Hz cap would cut CPU but raise the gap. Idle CPU stays
  ~3.5 % of a core because GPUI's Windows vsync thread invalidates every window each vsync —
  not fixable without patching gpui. Default: accept both for the spike, weigh them in T0.9.
  The spike still quits on child exit and may drop output ConPTY delivers after the exit; the
  real pane (M2) must keep a finished session's final screen.
- (T0.9) Tauri was not prototyped; its ADR column is qualitative. SPEC §4 UI row now names
  `gpui-pre` + `gpui-kit` (matches the recommendation; revert if you choose Tauri). M0 is
  tagged `m0-done` with five criteria unticked (real agents, input, resize, native Windows,
  recorded agent fixture); they are covered by the checks above and the T0.4 item.
- (T0.9) SPEC §15 "Idle CPU < 1 %" is read as % of the **machine** from M2 on (GPUI's Windows
  vsync floor is ~3.5 % of one core, ~0.25 % of 16 threads); T0.8 had read it per core.
  Override here if you want the stricter reading (would require patching gpui).
- (M1 plan) Agent hooks (`mk hook`, `hook.report`) belong to M3, so in M1 the E2E "`mk wait`
  until done" is satisfied by screen detection (`idle` after `idle_after_ms`) or process exit
  of the fake agent, not by a `done` hook event. `mk attach` uses `crossterm` for raw mode
  (not listed in SPEC §4; small, cross-platform, Windows-native console API).
- (T1.2) Profile schema details not fixed by SPEC §6, now written into §6: optional
  `kind = "agent"|"shell"`; shell may omit `command` (daemon picks `%COMSPEC%`/`$SHELL`);
  unknown keys are errors (catches typos); `prompt_mode` defaults to `none`, `[state]` to
  `mode = "screen"`, `idle_after_ms = 3000`; name defaults to the file stem. A missing
  `command` is reported with the file but no line (no span for an absent key).
- (T1.4) State machine details SPEC §6/§8 leave open: a `needs_input_patterns` match on the
  last 4 non-blank screen lines (up to the cursor) gives `needs_input` at once, no idle wait;
  only `working` decays to `idle`; `done` is never downgraded by the screen; hook-only
  profiles go `starting` → `unknown` on first output. The send queue also delivers in
  `unknown` (otherwise a session we cannot read never gets input), one message at a time
  (the next one waits for PTY output). Tail size needs tuning with recorded agent output.
- (T1.5) Daemon details: env overrides `MKREW_DATA_DIR` / `MKREW_CONFIG_DIR` (the `mkrew` dir
  itself) and `MKREW_SOCKET` (endpoint; same var the PTYs get). A second daemon exits with code
  2. Startup marks **every** non-`exited` session exited (incl. starting/done/unknown — no PTY
  survives a restart), wider than SPEC §8's "working/needs_input/idle". Methods not built yet
  answer `invalid_request`. Windows pipe DACL is `D:P(A;;GA;;;SY)(A;;GA;;;OW)` (SYSTEM + pipe
  owner): a daemon started from an **elevated** shell is owned by Administrators, so a
  non-elevated `mk`/UI of the same user may be refused — use the user SID if that matters.
  Unix socket mode 0600 is set on Linux only (macOS rejects it before bind; relies on the
  0700 runtime dir / data dir there).
- (T1.6) `mk` details: sync (non-tokio) client; `mk daemon start` runs `mkrew-daemon` from
  next to `mk`, else `PATH`; it is a no-op if a daemon already answers, and `stop` returns
  once the daemon released its lock. `mk daemon status` exits 1 when not running. Other
  commands never auto-start the daemon. `mk project add --dev` is not built yet
  (`ProjectAddParams`/store have no dev field) — added with `mk project update` later.
  Windows: `CreateProcess` hands every inheritable handle to the child, so a detached daemon
  kept `mk`'s caller's stdout pipe open (`mk daemon start | cat` hung). `mk` clears the
  inherit flag on its own stdio with a scoped `#[allow(unsafe_code)]` `SetHandleInformation`
  (`windows-sys`) — the only `unsafe` in the workspace. Also adds `CREATE_NEW_PROCESS_GROUP`
  (Ctrl+C in the shell does not reach the daemon); Unix uses its own process group, not
  `setsid`.
- (T1.7) `mkrew-fakeagent`: TOML scenarios only (no JSON yet); `[[step]]` tables tagged by
  `action` (`print`/`spinner`/`ask`/`sleep`/`flood`/`write_file`/`exit`), unknown keys are
  errors. Scenario = `--scenario <file|name>`, else `MKREW_FAKE_SCENARIO`, else built-in `ask`
  (an existing file wins over a built-in name; written into SPEC §16). `ask`'s answer is not
  checked (`n` behaves like `y`). `write_file` overwrites. The `mk hook fake <event>` and
  `mk comment reply` steps of §16 come with those commands (M3 / comments milestone).
  Colors use `anstyle-query` to enable Windows VT processing (no own `unsafe`).
- (T1.8) `.cmd`/`.bat` programs: portable-pty 0.9 cannot pass a raw Windows command line, so
  the planned `cmd.exe /d /s /c "..."` escaping is impossible without vendoring it. Default:
  args containing `" % & | < > ^ !` or CR/LF/NUL are **refused** for `.cmd`/`.bat` programs
  (`invalid_request` naming the arg); `.exe`/`.ps1` get any args. This blocks `prompt_mode =
  "arg"` prompts with such characters for npm shims like `claude.cmd` — M2 (`task.run`) must
  choose: vendor portable-pty's `cmdline()` with std's BatBadBut escaping, or parse the npm
  shim and run `node <script.js>` directly (**resolved in T4.4**: npm shims are unwrapped, the
  refusal stays for other batch files). Other T1.8 defaults: the daemon seeds the repo's
  sample profiles into `<config>/agents` per missing file (never overwrites) and re-reads
  profiles on every spawn; `session.kill` on an exited session is ok (idempotent); graceful
  kill = close the pseudo console (Windows) / SIGHUP (Unix), forced after 5 s
  (`TerminateProcess` / SIGKILL); every greeted connection receives all events (no per-event
  subscription yet); session state is persisted on every change.
- (T1.9) Attach details SPEC §7 leaves open: the snapshot is the **visible screen only** (no
  scrollback) as styled runs per row (trailing default blanks trimmed, wide chars in their own
  `WIDE` run, ANSI 0–15 + dim variants → indexed, theme colors → `default`) + cursor + input
  modes; `session.attach` returns `{state, snapshot}`. Overflow of the 4 MB per-client queue
  sends a new per-client event `session.snapshot` (added to the §7 table), produced by the
  session task when the client has drained; an exiting session hands its final screen to
  overflowed clients. Output frames: first byte sent at once, then at most one frame per 16 ms
  and one frame in flight per client. `session.input/resize/attach` on an exited session →
  `invalid_state`, unknown → `not_found`; `session.detach` is idempotent; resize replies once
  queued (applied right after, in order with later commands); other attached clients are not
  told about a resize. PTY input writes are still blocking writes in the session task: a big
  paste while the child's stdout is backed up can deadlock that session — queued as T1.9a
  (dedicated PTY writer thread).
- (T1.10) Sessions are started from the CLI with a separate helper `mk session spawn <project>
  --agent <profile>` (prints only the id; size = the terminal's, else 120x40), not an
  `--agent` flag on `mk attach` (added to SPEC §9). Projects are named by id or name. `mk
  attach` uses two connections (streaming + control for input/resize), polls the terminal size
  every 250 ms (no resize signal on Windows), and detaches by closing the stream connection.
  Painting a snapshot clears the screen (and toggles `?1049` to match `alt_screen`); after
  detach the agent's last screen stays visible (like `tmux detach`). Mouse mode is restored as
  `?1002` (the snapshot only says "some mode"). Windows: raw mode + `ENABLE_VIRTUAL_TERMINAL_
  INPUT/PROCESSING` via a second scoped `unsafe` (`Get/SetConsoleMode`); std's console reader
  swallows a lone **Ctrl+Z** (0-byte read), so Ctrl+Z does not reach the agent. When stdin is
  not a terminal, raw mode/resizing are skipped and stdin EOF detaches. The session's exit ends
  attach with `[session … exited with code N]`.
- (T1.11) `session.send` with `submit` appends `\r` to the text in ONE write (an agent that
  treats fast input as a paste might not submit; check with `claude` in M2). Queued texts go out
  one at a time: the next waits for PTY output that arrives after the previous one was written
  (echo counts). `session.wait` also returns when the session **exits**, whatever `until` says
  (the state can never change again); `mk wait` prints the state (`exited (exit code N)`) and
  exits 0, a timeout exits 1 — scripts tell "reached" from "exited" by the printed state. A
  `session.wait` without a timeout blocks its connection; if the client vanishes, the daemon
  keeps that wait until the session reaches the state or exits (no default timeout, as SPEC §9).
- (T1.12) CI = one job per OS running `bash scripts/verify.sh` (one source of truth with local
  sessions), on pushes to `main`/`master` and on pull requests, `fail-fast: false`, cached with
  `Swatinem/rust-cache`. Windows checkout forces `core.autocrlf false` (repo is LF; fixtures and
  snapshots depend on it). Added the `x86_64-unknown-linux-gnu` rustup target on this machine
  for cross-checking (only the Rust std component, no system install).
- (T2.1) Tabs/defaults (written into SPEC §7): the daemon keeps `terminal_tab.layout` as
  **opaque JSON** (the UI owns the split-tree model, T2.5); new tabs have layout `null`, and
  `session.spawn` with `tab_id` into a `null`-layout tab makes the session its only pane
  (`tab.updated`); otherwise the client places panes. `tab.close` deletes the row, leaves its
  sessions running and sends **no event** (one UI per user; add `tab.closed` if a second
  client ever needs it). `session.spawn` without `agent_profile` uses the project's
  `default_agent` (agent; `invalid_request` if unset) or `shell` (shell); a named profile sets
  the session kind (a conflicting `kind` is ignored). `project.update` supports `name` and
  `default_agent` only (absent = keep, `null` = clear; must be an agent-kind profile).
- (T2.2) `mkrew-ui` depends on the `mkrew-daemon` library (like `mk`) for `ipc::name`,
  `EXIT_ALREADY_RUNNING` and the detached-spawn helpers (moved from the CLI to
  `mkrew_daemon::spawn`); a small shared client crate is possible later. The UI passes its
  resolved paths to the daemon it spawns via `MKREW_DATA_DIR/CONFIG_DIR/SOCKET`. A protocol
  version mismatch is shown as an error; restarting the daemon automatically is left for later.
- (T2.2) Contrast: §14 light `status-idle` #9A9CA6 is ~2.6:1 on `bg` and the light ANSI bright
  yellow #D69E2E ~2.3:1 — below 3:1 for icons/terminal text. Kept the spec values; proposal:
  `status-idle` ≈ #8A8C94, bright yellow ≈ #B8860B (spec change + ADR if you agree).
- (T2.3) The UI emulator is rebuilt from a daemon snapshot by replaying it as ANSI (the
  `paint` module moved from `mk` to `mkrew_protocol::paint`, shared by CLI and UI). A
  `session.snapshot` after an overflow therefore resets the pane's UI-side scrollback (the
  dropped output left a gap anyway). Until the sidebar/tabs land (T2.4–T2.6) the window shows
  the most recently started live session full-window.
- (T2.4) Sidebar lists every session of a workspace, exited ones included (✕ + exit code),
  newest first; pruning/hiding old exited sessions is left for later. The first load expands
  workspaces with a live session; the app still opens the newest live session on start.
  `project.add` now emits `project.updated` (SPEC §7 "entity changed") so every UI shows a
  workspace added from `mk`. Working uses a static `◐` glyph (animated spinner, the
  elapsed/idle times and the status-source hover of §11 come later); exited rows are inert
  until "Run again"/"Resume" exist; sidebar keyboard navigation + focus rings ship with
  the keymap (T2.7). Ctrl+Shift+K is bound on every OS (§13: only global/tab commands use Cmd).
- (T2.5b) Tabs/panes UI: tabs are loaded per workspace when it is first shown (start = the
  workspace of the newest live session); a workspace with no tabs gets a "Terminal" tab. Panes
  of exited or unknown sessions keep their slot in the layout (placeholder "✕ Session exited"
  / "Cannot attach") so layouts survive daemon restarts — nothing is pruned automatically.
  Clicking a session in the sidebar that is in no tab splits the focused pane **vertically**
  (side by side); an empty active tab is filled with the workspace's newest live session not
  in any tab (keeps the old "opens the newest session" behaviour, also for `mk` spawns).
  Clicking a workspace row shows it; clicking the shown one expands/collapses it. Deferred:
  close tab / split / new pane actions (T2.6/T2.7), tab status labels (§11),
  focus ring on tabs, a primary action in the empty-tab state, detaching panes while the
  window is minimized (§10), not stealing focus back on every layout event.
- (T2.6) Pane lifecycle: closing a **live shell** pane kills the shell without asking (§10 only
  asks for a running agent) — change `lifecycle::close_action` if shells running a dev server
  should ask too. A session the UI has not listed yet (just spawned) asks. The close dialog is
  the native `window.prompt` (Kill session / Hide pane / Cancel; dismiss = cancel). New panes
  split the focused pane **vertically** (Alt+Shift+= / Alt+Shift+- split right/down arrive with
  T2.7); "+ Agent" fails with the daemon's "no default agent" error until the workspace has one
  (settings UI = T2.8). Close pane is bound to Ctrl+Shift+X now; "New agent/shell" shortcut
  hints wait for the T2.7 keymap. The >12 running warning is a tab-bar notice, not a toast.
  Deferred: disabled/in-flight state on the new-pane buttons (a double click spawns two),
  focus rings on buttons, a per-pane close icon on hover.
- (T2.7a) Keymap: `keymap.toml` is a flat table `command_name = "gpui-keystroke"` (names in
  `keymap::Command::name`, e.g. `close_pane`, `workspace_3`, `focus_left`); single keystrokes
  only, no unbinding yet; key names are not validated beyond GPUI's parser. A bad entry (unknown
  command, not a string, unparsable, already bound to another command) keeps its default and
  the first problem is shown in the sidebar (all are logged). Loaded once at start (no live
  reload). Split right/down starts a session of the **focused pane's kind** (agent → the
  workspace default agent, shell → shell; nothing focused → shell). Ctrl+Shift+A "pick
  profile" uses the default agent for now (profile picker later). Close tab does **not** ask
  and does not kill: its sessions keep running and stay in the sidebar; closing the last tab
  leaves a fresh empty tab. macOS Cmd mapping not done (Windows first). Only implemented
  commands are bound; palette, quick open, views, inbox, task, Docs, Zed, Files, Git shortcuts
  come with their features; copy, find, Shift+PgUp/PgDn, pane resize/zoom, rename tab = T2.7b.
- (T2.7b) Selection/scrollback: plain drag = character selection only (no double-click word,
  triple-click line, block selection or drag-past-edge auto-scroll; the drag stops at the pane
  edge because GPUI only reports moves over the pane). Copy clears the highlight (like Windows
  Terminal). Selected cells use `text` on `terminal-selection-bg` (program colors dropped for
  readability). Typing/paste scrolls back to the live screen; the selection stays. Wheel = UI
  history; in the alternate screen with alternate-scroll on and no mouse mode it sends Up/Down
  arrows; programs that enable mouse reporting get **no** mouse events yet (selection wins) —
  forwarding mouse/wheel to such programs is backlog. No "scrolled back" indicator yet.
- (T2.7c) Find bar: Enter = next match towards **older** output (up the history, the usual
  direction when the newest output is at the bottom), Shift+Enter = towards newer; both wrap
  around the 10k-line history. Pattern = regex (alacritty `RegexSearch`): case-insensitive
  unless it contains an uppercase letter; an invalid regex shows "✕ Invalid pattern". Each
  query edit jumps to the nearest match up to 1,000 lines above the view's bottom (Enter then
  searches everything). Minimal hand-rolled input: type, Backspace, Ctrl+Shift+V pastes the
  first line; no caret movement or selection (IME/Unikey text is typed at the end), and a query longer than the field is
  clipped at its end. No "n of m" count. Clicking the terminal keeps the bar open (Esc then
  goes to the agent); close with ✕ or Ctrl+Shift+F → Esc. Matches wrapped across 3+ rows
  starting above the view are not highlighted on its top rows. A match scrolled to the top row
  can sit under the bar.
- (T2.7d) Resize moves the innermost divider around the focused pane on the arrow's axis
  (→/↓ = divider right/down, whichever side the pane is on) by 5 % of that split, clamped so
  each side keeps ≥ 10 %; ratios rounded to 4 decimals. Zoom is UI-only and not persisted;
  panes hidden by a zoom are **detached** like other invisible panes (§10), so unzooming
  re-attaches them from the daemon snapshot and their UI-side scrollback restarts. Moving
  focus, splitting or closing the zoomed pane ends the zoom; resize is ignored while zoomed.
  Rename: same minimal input as the find bar (no caret movement; IME/Unikey text is typed at the end); blank or unchanged
  titles are not sent; the title changes when the daemon's `tab.updated` arrives.
- (T2.8) Workspace menu = "⋯" on the active workspace row or right-click any row; it holds
  "Open in Zed" (also Ctrl+Shift+Z, opens the workspace folder) and the default-agent list
  (agent profiles only, from `agent.profiles`). Deferred: keyboard navigation of the menu (it
  takes no focus; Esc does not close it, click outside does), no "None" choice to clear the
  default agent, no menu-hover token in `theme.rs` (uses `border` as hover fill), "⋯" does not
  toggle the menu shut. `zed` is looked up and spawned on the UI thread (fast; a slow network
  drive on PATH would stall a frame). PATH lookup moved to `mkrew_core::lookup` (shared with
  the daemon). `.ps1` zed shims run via `powershell.exe -File`.
- (T2.9) The automated §15 stress test (`crates/mkrew-ui/tests/stress.rs`) stands in for the
  window. "Input latency" there means the `daemon.status` round trip on the UI's own
  connection (behind six attached floods), plus the time to feed one drained batch (≤ 256
  frames, as the window does per frame). Gpui paint and real key dispatch are not covered.
  Floods are ~14 MB per pane in release and ~2 MB in debug (not 50 MB), so the test stays
  quick. Timings and client memory
  are asserted only in release builds (`verify` is debug). "RAM stays flat" means at most
  16 MiB growth after every scrollback is full. The daemon now merges queued PTY chunks
  (≤ 256 KiB) before its per-output work, which halved its CPU per flood byte. §15 "daemon
  CPU < 1 core" is still missed (~1.5 cores, because the floods are unthrottled) → T2.9a.
- (T2.9a) Flood pacing (ADR 0002): a session over 64 KiB of output per 100 ms is "flooding";
  flood batches of all sessions run one at a time and flood work is held to ≤ 2/3 of a core
  (floods ~20 % slower). Sessions under that rate never wait, so typing in a 7th pane during
  six floods should stay instant — not measured automatically (covered by the "§15 stress, in
  the real UI" check above). UI incoming channel: bounded to 16 MiB of output (+ 256 frames).
- (T3.1) "Minimized" = gpui `Window::is_visible()` is false. On Windows that is minimized or
  hidden (`IsIconic`/`!IsWindowVisible`); on macOS gpui may also report a fully covered window
  as hidden, which then detaches too (still §10 "not visible"). Restoring re-attaches from
  daemon snapshots; panes lose UI scrollback and an open find bar, like a tab switch.
- (T3.2) Hook mapping (`mkrew_core::hook`, SPEC §6): Claude `Notification` → needs_input only
  for `permission_prompt`/`elicitation_*`/`agent_needs_input` or a missing `notification_type`
  (assumed older builds); `idle_prompt` (~60 s after `Stop`) is recorded only. `SessionStart`
  only records the native id. Codex `native_session_id` = notify `thread-id` (docs call it the
  session id; the Codex source has a separate session id — check `codex resume <thread-id>`
  works for real). A hook that repeats the current state leaves `source` unchanged (hover
  may say "screen" for a hook-confirmed state). Unknown events of a known agent: stored, ok;
  unknown agent: `invalid_request`. Schema change → migration 0003 + ADR 0003, protocol v2
  (restart an old daemon after updating).
- (T3.4) `mk integration`: config dirs follow the agents' own overrides (`CLAUDE_CONFIG_DIR`,
  `CODEX_HOME`, else `~/.claude`, `~/.codex`). Hooks run bare `mk` as SPEC §6 says, so `mk` must
  be on PATH (`status` warns if not); an absolute path would survive a missing PATH but break on
  moves. Backup = `<file>.<unix ms>.bak`, only when the file changes. `settings.json` is
  re-printed (2-space, LF; key order kept), so uninstall restores content, not bytes. Codex
  allows one `notify`: install refuses to replace a foreign one (status says "not installed").
  Not used: Codex's newer `[hooks]` system (needs the user to trust hooks via `/hooks`, no
  Notification event) — revisit if `notify` is deprecated. SPEC §19 "status reports hook
  version" is not implemented (no version marker in the hooks).
- (T3.5) Notifications: `MKREW_NOTIFY` on the daemon (unset = OS via `notify-rust`, `off` =
  none, anything else = JSON-lines file path; tests use `off` or a file, so `cargo test` shows
  no toasts). Throttle = 30 s per session across needs_input and done together. Each toast
  keeps one daemon thread waiting for its click/dismissal (a Linux server that never closes a
  notification keeps it until the daemon exits). macOS: no click reporting (the daemon has no
  main run loop). A click with no UI connected is dropped (the UI is not launched). New
  `notification.clicked` event → protocol v3 (restart an old daemon after updating).
- (T3.6) Status display: a 500 ms check (`theme::STATUS_TICK`) redraws only while the window
  is visible and something shown changed: for a working or idle session only when its time text
  changes (each second, then each minute; ADR 0086). Hover ages are
  computed when the tooltip opens.
  Time = since the last state change (working → elapsed, idle → idle time), `12s` / `4m` /
  `1h 5m`. Tab label ranks starting/unknown below exited. Pane header = icon, agent profile id,
  title, status text; it takes one row from the terminal. "Run again" / "Resume" on exited
  sessions are not in T3.6 (still backlog; not yet in a task).
- (T3.7) Inbox: "viewed" = the done session is the focused pane of the shown tab while the
  Mkrew window is active (checked on every render; coming back to the window counts). Viewed
  state is in memory only (a restarted UI lists done sessions again) and keyed by the state
  change time, so a later `done` re-lists it. needs_input stays listed while looked at. Sessions
  of archived workspaces are left out. The Inbox sits under the workspace list (scrolls with
  it). Clicking an entry or a notification = same as clicking the sidebar row (focus its pane, or
  split the focused pane to show it). A notification click for an unlisted session only shows its
  workspace. `Ctrl+Shift+I` (jump to next Inbox item, §13) is not in T3.7 (backlog).
- (T3.8) `agents/omp.toml` is unchanged (screen, idle 3000 ms, no patterns): there is no real
  omp recording to refine it from. The fake `omp` scenario (spinner turns + quiet gaps) is only
  modelled on how omp is assumed to look. If real omp has an approval prompt or a quiet "thinking"
  phase > 3 s, add a pattern / raise `idle_after_ms` and record its output as a fixture. Screen-only
  profiles never reach `done` (by design, §6): a finished omp turn shows as `idle`.
- (T4.2) Task status rules (`mkrew_core::task`): session events move a card only while it is
  `running`/`needs_input`. A card the user dragged to todo/review/done (or one already in review)
  stays put on later events, so a follow-up typed into a review card's terminal does not move it
  back to running. A session start (Run) always sets running and clears `error_flag`. An exit
  with no code (killed) counts as non-zero. Only review cards can be approved. Session `idle`
  does not move a card: screen-only agents such as omp never reach `done`, so their cards stay
  running until the session exits or the user drags them.
- (T4.3) `task.run`: refused (`invalid_state`) while the task has a non-exited session (checked
  again under the spawn lock); an empty prompt sends nothing in every mode; the session title is
  the task title. `type` writes the prompt + Enter through the send queue at the first
  idle/needs_input/done, unchanged, so a multi-line prompt presses Enter per line (like
  `session.send`; bracketed paste = backlog). A card moved by the run lifecycle keeps its
  `position` (it may land mid-column). Sessions ended by daemon shutdown do not move their card
  (it stays running/needs_input for the §8 startup resume instead of getting `error_flag`).
  `arg` prompts with cmd metacharacters for `.cmd` shims: see T4.4.
- (T4.4) `.cmd` prompt args: chose **npm-shim unwrapping** over vendoring portable-pty's
  `cmdline()` (no fork; SPEC only asks to honor PATHEXT, so no ADR). A `.cmd` whose `%*` line is
  exactly `<launcher> "%dp0%\<target>" %*` (or `%~dp0`; launcher = nothing, `&`, `"%_prog%"`,
  `node`, `…\node.exe"`) runs its target directly: `.exe` as is, `.js/.cjs/.mjs` via the shim
  dir's `node.exe`, else `node.exe` on PATH (a `node.cmd`/`.ps1` wrapper is refused). The
  shim's `SET`s are skipped (e.g. pnpm's `NODE_PATH`) — fine for claude/codex. Shebang flags,
  extra args, missing targets, other batch files → old rule (metachar args refused). Ctrl+C no
  longer shows cmd's "Terminate batch job". Check: real `claude.cmd`/`codex.cmd` task with an
  `arg` prompt like `fix "a&b" 100%` (listed with the T4.10 manual checks).
- (T4.6) Each workspace opens on **Terminals**; the Board / Terminals choice is kept per
  workspace for the app run (not persisted). On the Board, tab/pane-creating shortcuts (new
  tab, next/previous/nth tab, split) switch to Terminals first; shortcuts that act on hidden
  panes (rename/close tab, focus/resize/zoom/close pane) do nothing. A card's session = the
  task's newest session; run time = its start to its exit, or to its `done` state change while
  the agent waits at its prompt, else now. "Last run failed" shows only when the card's status
  is not already `exited (code)`. The Board/Terminals switcher has no keyboard focus or focus
  ring yet (deferred with the tab/button focus rings above). Ctrl+Shift+1 / 2 (§13): fixed
  2026-10-07 by mapping bindings through the platform keyboard mapper (Windows folds Shift into
  the digit). Check Ctrl+Shift+1…5 with a US and a Vietnamese layout, also after switching the
  layout while the app runs and with a terminal focused (no NUL must reach the agent). The empty board names `mk task add` until T4.7 adds the New task
  action.
- (T4.7) Task dialog: modal; clicking the shade does **not** cancel (a stray click never throws
  a draft away; Esc / Cancel do), and shortcuts are ignored while it is open. Enter saves from
  the title and adds a new line in the prompt; Ctrl/Cmd+Enter saves anywhere; Tab toggles
  title ↔ prompt. Title and prompt are trimmed; a blank title is refused in the dialog. Edit
  sends only changed fields, diffed against the board's current task. Edit and delete live in
  the dialog, opened from a hover-revealed "Edit" on the card (no keyboard path until T4.9
  adds a selected card; agent chips are mouse-only for now). Text fields only append/backspace
  at the end (no caret movement or selection; IME composition and Unikey text are typed in place
  at the end since 2026-10-07 — backlog for the rest). A daemon
  disconnect drops an open draft (the whole UI resets). Delete confirm text says past sessions
  stay in the sidebar (ADR 0004 detaches them).
- (T4.8) Drag & drop: a card lands **before** the card under the pointer (the 2 px accent line
  sits in the gap above it), or at the end when dropped in the free space under the last card.
  Dropping where the card already is sends nothing. Any status can be dragged to any column
  (the user may override §5 transitions; a later session event still moves it per §5). No
  motion yet: the indicator and the drop snap without the §14 120–180 ms ease-out, and the
  original card stays visible (not dimmed) while its copy is dragged — polish backlog. No
  keyboard way to move a card (§13 lists none; backlog with the command palette). Two drops
  in quick succession during a column renumber may compute from stale positions (rare;
  `task.list` on reconnect fixes the order). A failed move shows a notice on that workspace's
  board until the next drop.
- (T4.9) Card actions: clicking a card selects it (accent border); a non-Todo card with a
  session also opens its terminal (Todo cards only select — a card dragged back to Todo is
  about to re-run). Ctrl+Enter (`run_task`) runs the selected Todo card; it is bound in a
  `Board` key context set on the window root only while a board is shown, so terminals still
  get Ctrl+Enter. Run keeps the user on the board (the card follows its session; click to
  watch). Approve = move to the end of Done. Follow-up is a single line (pasted line breaks
  become spaces), Enter sends text + Enter via `session.send`, Esc drops it; while it has the
  keyboard every shortcut goes to the field (like the task dialog). A typed draft survives
  losing focus; an empty one disappears; a draft whose session was replaced (re-run) or
  ended is dropped. Run shows "Starting…" (disabled) until `task.run` replies. Failed
  Run/Approve show the board notice. Run is quiet (secondary) on every card and accent only on
  the selected one, whose tooltip shows Ctrl+Enter. Gaps (backlog): cards can only be
  selected with the mouse (no arrow-key selection / focus ring yet, so Ctrl+Enter needs a
  click first); Approve has no shortcut/`Command`; a double-click on Approve sends two
  (harmless) moves; pressing in the follow-up field and moving the mouse may start a card
  drag (stopping mouse-down propagation there may also swallow the field's own click —
  untested without a display).
- (T5.1) Startup resume: Task has no note column, so "session stopped — run again?" is
  `needs_input` + `error_flag` (the card's error row) plus a daemon log line, not a stored
  note. "Last session" = the task's newest session by `started_at`; its `agent_profile` (not
  the task's current one) picks the `resume` template. The resume template is split on
  whitespace with `"…"`/`'…'` grouping and no escapes (SPEC §6), then `{session_id}` is
  substituted per word. The resumed session keeps the old title/size, carries the native id
  over (a second restart before the next hook still resumes), gets no prompt, and replaces
  the old session id in every tab layout of the project. A resume spawn failure (e.g.
  command not found) falls back to the error flag.
- (T5.2) Checkpoint: every `task.run` overwrites `task.checkpoint` with HEAD (`git rev-parse
  --verify HEAD^{commit}` in the project folder, so a subfolder of a repo uses that repo's
  HEAD); outside a repo, before the first commit, or when git cannot run, it is cleared and the
  run still starts (warning in the daemon log). Resume after a restart is not a new run and
  keeps the old checkpoint. HEAD does not capture uncommitted changes made before the run —
  T5.3's undo must account for that (preview shows everything that differs from HEAD).
- (T5.3, ADR 0005) Undo: tracked files go back to the checkpoint commit, so uncommitted edits
  the user had BEFORE the run are discarded too (they appear in the preview diff; there is no
  record of them). "Created since" untracked files = untracked, non-ignored files with mtime ≥
  `task.checkpoint_at` (taken just before HEAD is read in `task.run`); a pre-existing untracked
  file the run edited is deleted, an untouched one is kept, ignored files never. HEAD/commits
  are left alone (agent commits stay, their changes are reverted in the working tree). Empty
  directories left by deleted files stay. Files tracked since the checkpoint (e.g. an agent's
  `git add -A` of the user's old untracked notes) are deleted by the restore; the preview
  lists them under `added` ("delete"). Undo only deletes created files the client confirmed
  (previewed `created` list) and refuses when the tracked changes differ from the previewed
  `fingerprint` (std `DefaultHasher`, fixed keys: stable per daemon build; a daemon upgrade
  between preview and confirm only refuses). Review SHOULDs left open: `added` files are
  deleted whatever their age (could unstage old ones instead), `git diff` output is read
  whole before the 1 MiB cut, nested repos show as `sub/` in `created` but `git clean -f`
  keeps them. The preview is allowed while the task runs; undo is not — but
  only the task's OWN sessions block it: another agent live in the same folder gets its edits
  reverted, and a `task.run` racing an in-flight undo is not locked out. `mk task undo` without `--yes` prints the preview and exits 0. Tests pin
  `core.autocrlf=false`; with a global `autocrlf=true` a restore rewrites LF files with CRLF
  (normal git behaviour).
- (T5.4) Undo UI: "Undo" is a hover-revealed secondary button on Review/Done cards with a
  checkpoint (no keyboard path yet — like card Edit; a "Undo selected task" command could act on
  the selected card). The destructive confirm uses the existing `diff-del-bg`/`diff-del-text`
  tokens (no danger token in §14; status colors stay for agent states). The UI disables confirm
  while the preview is empty or any session of the task is live (same rule as the daemon). The
  diff renders at most 2000 lines as plain divs (rows parsed once per preview); a virtualized
  `uniform_list` and per-row backgrounds wider than the box on horizontal scroll are left for
  the M7 Git view. An undo that fails after Esc closed the dialog is only logged (no toasts yet).
  Open ui-review SHOULDs (left for a later polish task): no keyboard path to Undo / Tab to
  "Discard changes" (§14.7); buttons have no focus ring; hover-only Undo still reserves a row on
  Done cards; the diff builds up to 2000 row divs per render (`uniform_list` later). "Discard
  changes" stays enabled when the diff is cut short (the dialog points at `mk task undo`).
- (T5.5) File watcher: one recursive `notify` watcher per project while it has a live session,
  on the project folder (the session cwd). Only the ROOT `.gitignore` is read, once when the
  watch starts (nested `.gitignore`, `.git/info/exclude`, the global excludes file and edits to
  `.gitignore` while sessions run are not applied); matching is case-sensitive even on Windows.
  `.git`, `node_modules`, `target` are always ignored at any depth. Batches = 300 ms quiet, at
  most 2 s (5 s while an agent session of the project is `working`, ADR 0087); existing directories are dropped, removed paths are reported (a removed directory
  looks like a file). Each batch becomes a `files_changed` session event (`{"paths": [...]}`,
  `/`-separated, relative) on EVERY live session of the project (attribution is T5.6). Review
  SHOULD left open: on Linux/macOS a recursive inotify/kqueue watch walks the whole tree
  (including `node_modules`/`target`) synchronously in `Hub::spawn` and can hit
  `fs.inotify.max_user_watches` on big repos (Windows ReadDirectoryChangesW is cheap); Windows
  drops events silently on buffer overflow (no rescan). Unwatching after the last session
  exits is not asserted by a test.
- (T5.6) Conflict attribution heuristic — who "edited" a file: (1) a watcher batch is blamed on
  the project's session in `working` when the batch lands, but ONLY when exactly one session is
  working; with two or more working at once the editor is unknown and the batch is not
  attributed (default chosen to avoid flagging every file while two agents run together; the
  alternative "blame every working session" would catch more real conflicts but warn on every
  concurrent edit — your call). Sessions in idle/needs_input/done are never blamed (an agent
  waiting for input does not write). Your own edits (e.g. in Zed) while exactly one agent is
  working are blamed on that agent. (2) Hook payloads with `tool_input.file_path` /
  `tool_input.notebook_path` (Claude `PreToolUse`/`PostToolUse` shape) are attributed to the
  reporting session exactly, whatever is working (a `tool_name` other than Edit/Write/MultiEdit/
  NotebookEdit is skipped; `PreToolUse` of a denied edit still counts); Codex `notify` payloads
  name no files. `hook_edits` does a store read + `metadata()` inside the actor task (cheap, once
  per hook).
  `mk integration install claude` does NOT install `PostToolUse` yet (it would run `mk hook`
  after every tool call) — decide whether to add it with an `Edit|Write|MultiEdit|NotebookEdit`
  matcher. Hook paths go through the watcher filter (ignored dirs, root `.gitignore`); absolute
  paths must start with the project path as stored (case-sensitive prefix, so `c:\` vs `C:\`
  misses). `conflict.detected` fires when a file gets a second (or further) editor within 60 s;
  repeat edits by the same editors stay quiet; trackers are dropped when a project's last
  session exits. The event is not persisted: a UI that connects later does not see it.
- (T5.7) Conflict warnings in the UI: each card / pane stops warning on its own — a task when it
  leaves Running/Needs input (re-running it later does not bring the warning back), a session
  when it exits or its task stops warning; the other party keeps its warning until it leaves
  too. "Dismiss" (hover-revealed, on the badge) clears that conflict on every card and pane, not
  only the clicked one. Several files → "Conflict: <first> +N", tooltip lists all. Warnings live
  in UI memory only (lost on UI restart, like the event itself). Badge color = the
  `status-needs-input` amber (no dedicated warning token in §14; add a `warning` token if you
  want status colors reserved for agent states). Dismiss is mouse-only for now (no focus ring /
  command), like the card's Edit and Undo — backlog with keyboard card selection. A session
  whose task is missing from a loaded board stops warning (covers deleted tasks; a task whose
  first `task.updated` has not arrived yet would lose its pane warning — unlikely race, accepted).
- (T5.8) `session.history` returns `files[]` (rotated `.log.1` then `.log`, existing only)
  instead of SPEC's single "path", so the rotated part is not lost; SPEC §7 updated (a
  refinement, no ADR). Clients read the files directly (daemon and clients share a machine).
  For a live session it is best effort (unflushed buffer, rotation race). `mk session history`
  prints raw PTY bytes including ANSI escapes (no stripping).
- (T5.9) History viewer = a modal dialog opened by a "History" button in the Terminals tab bar
  (the task allowed sidebar or Terminals menu; a dialog needs no layout slot and never touches
  `terminal_tab`). No keyboard shortcut (SPEC §13 has none; add one there if wanted). The log is
  replayed into a fresh UI emulator at the session's recorded cols/rows (no resize, no input),
  newest 1 MiB only (ADR 0088), starting after the first line break past the cut (at the first escape sequence when there is none); a session that ended on
  the alternate screen (full-screen TUI) shows that last screen with little scrollback. The list
  is read once on open (sessions exiting meanwhile appear on the next open). Open review
  SHOULDs (backlog): a Retry button on list/log failures, focusable rows with a focus ring
  (↑ / ↓ work), a primary action in the empty state, a clean exit's ✕ is muted (only non-zero
  codes use the exited color).
- (T5.10) Daily backups are named by the **UTC** date (no time-zone crate; SPEC does not say
  which), so the "day" flips at local UTC midnight. The daemon checks at startup and then every
  hour (not every 24 h: monotonic timers pause during suspend) and writes `VACUUM INTO`
  `mkrew-<date>.db.partial` → rename, then keeps the newest 7 `mkrew-YYYY-MM-DD.db` (other files
  untouched). Only while the daemon runs: a day it never ran has no backup. The copy runs under
  the store mutex (requests wait while it runs; fine at today's DB size — review SHOULD: lock
  only around `backup_to` if the DB grows). No restore command (copy the file over `mkrew.db`
  with the daemon stopped).
- (T6.3) Review prompt (`mkrew_core::review::prompt`): besides the §12 template, a resent
  thread carries its replies as `  <author> replied: <body>` lines under the comment (later
  reply lines indented by four), so the agent sees the follow-up; quotes are not escaped
  (a `"` inside stays as is); a multi-line quote is collapsed to one line (whitespace runs →
  one space), a body keeps its lines (indented by two), no trailing newline. Re-anchoring
  ignores whitespace differences, picks the match whose first line is nearest the old start
  (tie → earlier) and does not strip Markdown markup — the UI (T6.9) must store the quote as
  source text, not rendered text. A comment without a quote keeps its lines while they exist.
  A quote may match inside a word (plain substring). A comment without lines is labelled
  `whole file` in the prompt (unreachable today: `comment.create` requires lines).
  Review globs: `*`/`?` never cross `/` (`*.md` = root files only), `**` spans directories;
  matching is case-sensitive (`PLAN.MD` does not match `*.md`, also on Windows).
- (T6.4) **How md files are watched with no live session:** `doc.list` or `doc.read` on a
  project starts (or marks) its recursive file watcher as "docs", and it then stays until the UI gives it back
  (`watch.release`, ADR 0087: that workspace is no longer shown) or the daemon stops — even after
  the last session exits (no unwatch on client disconnect / archive). `doc.changed` fires for any `.md`
  file (any case) the watcher reports (`.md` files are reported even when `.gitignore`d, so
  `files_changed`/conflicts now see ignored Markdown too) or `doc.read` returns, whose content
  hash differs from the last one this daemon saw — so the first sight after a daemon start
  fires (and catches up edits made while it was down); a deleted file sends `hash: null`.
  Files > 2 MiB or not UTF-8 are skipped; they are read on the watcher's tokio task (review
  SHOULD: move to `spawn_blocking` if large docs ever stall it). Re-anchor
  rules: a passage that is gone → `outdated` (lines kept); an `outdated` comment whose passage
  is back → `open` (its earlier status is not remembered); `resolved` comments only follow
  their passage, never change status. `doc.list`: walks the project for glob matches
  **including** git-ignored files (plans often live in ignored folders) but never enters `.git`,
  `node_modules`, `target`; "recently changed" = `files_changed` events of the last **24 h**;
  files with unresolved comments are listed too; `open_comments` counts every unresolved
  thread root (open/sent/addressed/outdated). `last_session_id` = the newest event naming the
  file — a batch is recorded on every live session of the project, so ties go to the most
  recently started session (not necessarily the editor). Hash = std `DefaultHasher` (stable
  per daemon build only).
- (T6.5) **How `comment.send_to_agent` types the prompt:** the §12 prompt + Enter is queued
  like `session.send` (written once the session is idle/done/needs_input/unknown). It has
  newlines, so when the agent enabled bracketed paste (mode 2004, as Claude Code/Codex do) the
  daemon wraps it in `ESC[200~ … ESC[201~` then sends `\r` — this applies to every multi-line
  `session.send` now. Without mode 2004 the text is typed as is (each `\n` may submit early).
  To verify with real agents: does ConPTY pass mode 2004 through so the wrap happens, and does
  Claude/Codex accept the pasted prompt as one message? Other choices: any thread status can be
  sent (resolved/outdated → `sent`; the UI preselects open ones); all ids must be on one file
  of the session's project; comments are marked `sent` (snapshot = file content at send time)
  when queued, not when typed; reply ids stand for their thread; the reply is the sent roots.
- (T6.6) **Observed: without mode 2004, ConPTY drops the `\n`s of a typed multi-line text.**
  The fake agent (cooked console, no bracketed paste) receives the whole review prompt as ONE
  line (lines glued, only the final `\r` submits). The fake parses that form; the e2e
  `fake_agent_addresses_sent_comments_and_replies_to_each` passes. For real agents that enable
  mode 2004 this should not matter, but check during the T6.5 real-agent round trip that
  Claude/Codex see the prompt with its line breaks. If not, a fix task could type `\r\n` or
  Shift+Enter-style newlines instead.
- (T6.8) **Docs view choices:** a workspace opens Docs on its first listed file (sorted by
  path); the list is re-read when the view is shown, on `doc.changed` and on `comment.updated`
  — only for the workspace on screen (hidden ones catch up when shown again). The empty
  state's primary action is "Show terminals" (agents write the docs). Ctrl+Shift+E is bound
  only while Docs are shown (`Docs` key context), so terminals still get it; Ctrl+Shift+Z in
  Docs opens the shown file (no line yet; T6.9 may pass the selected line). Code spans keep
  the UI font on a raised background (gpui highlights cannot switch fonts); code blocks use
  the terminal font. The whole preview is laid out each frame (no virtualization; the source
  view is a `uniform_list`) — fine for plans, revisit if 2 MiB docs feel slow. Links are
  styled, not clickable yet. Open review SHOULDs: no keyboard navigation / focus ring in the
  file list; source lines neither wrap nor scroll sideways (long lines are cut); links look
  interactive but do nothing; the selected row / active Preview-Source segment use
  `surface_raised` (same as hover) instead of an accent tint; `docs` entries of removed
  workspaces are never pruned.
- (T6.9) **Comment selection = lines, not characters:** GPUI text has no built-in selection,
  so "select text" picks whole lines: a click on a top-level preview block (a whole list or
  table counts as one block) or on a source line; Shift+click extends to cover both. The quote
  is the selected source lines, trimmed (Markdown syntax included — the daemon re-anchors on
  the raw file). Use Source view for finer anchors. Threads are listed in the right margin in
  anchor order (not pixel-aligned next to their anchor); clicking a thread's "Lines a–b"
  selects those lines. Enter saves a draft (no multi-line typing; pasted line breaks are
  kept). Resolve is offered on every unresolved thread (incl. outdated), Reopen only on
  resolved ones; resolved threads hide Reply. Selection highlight reuses the
  `terminal_selection_bg` token. See ADR 0006 (SPEC §12 amended). The quote is taken when
  the draft opens; the margin stays while the doc is re-read after an edit. Open review
  items: Reply/Resolve are hover-revealed (also shown on a picked thread / while replying)
  and not keyboard-reachable; nothing clears a selection (no Esc / empty-space click); a
  click on a (future clickable) link also picks its block; agent replies show the raw
  profile id as author; the 300 px margin never collapses on narrow windows; A→B→A file
  switches can let a stale `comment.list` answer drop an update in between (narrow window);
  a double click on Resolve sends it twice (harmless).
- (T6.10) **"Send to agent" picks:** "the selected comments" = open threads whose anchor
  overlaps the current line selection (there is no per-thread selection); if none overlap,
  all open threads of the file go. Only `open` roots are sent (sent / addressed / outdated /
  resolved are not; a user reply on an addressed thread reopens it, so it can be resent).
  The picker lists the workspace's live agent sessions (shells excluded) newest first; the
  default is the file's `last_session_id` from `doc.list` when it is still live, else the
  newest. "View changes" is a per-thread action (shown when the root has a `sent_snapshot`)
  diffing that snapshot against the doc as currently shown (line endings ignored, 3 lines
  of context, capped at the undo dialog's 2000 lines); the dialog does not refresh if the
  file changes while it is open. Open review items: the error row is copy-pasted per dialog
  and uses `status_exited`; send errors show the whole error chain; titles ellipsize long
  paths at the end; quiet buttons inside thread cards have no visible hover; "Send to agent"
  looks enabled while disconnected (does nothing); a dialog left open survives a workspace
  switch via a notification click (as the other dialogs do).
- (T7.1) **Git base setting:** `git.set_base` trims the ref, treats blank like `null`
  (auto-detect) and refuses refs starting with `-` or containing whitespace; it does NOT
  check that the ref exists (it may only appear after a fetch — T7.3's status reports a
  missing base). Returns `null` and broadcasts `project.updated` (Project gained `base_ref`).
  CLI: `mk project update <p> --base <ref>` or `--auto-base` (one is required); `--dev` from
  SPEC §9 is still not implemented (no task asks for it). Protocol shapes chosen for
  T7.3–T7.6: `GitStatus` has separate `staged/unstaged/untracked/against_base` lists
  (conflicts are `unstaged` with kind `conflicted`), `base_auto`, `merge_base` (base mode
  only); `git.diff` has `staged` (working mode) and `commit?`; stage/unstage send back the
  whole `Hunk` as shown; `git.log` limit defaults to 50; `fs.find` limit defaults to 50.
- (T7.2) **Git parsers:** `DiffLine` gained `crlf` (SPEC §7 row updated, no version bump —
  no client uses `git.diff` yet) so a hunk patch reproduces CRLF lines byte-exactly instead
  of leaking `\r` into `text`. `parse_diff` assumes `a/`/`b/` prefixes (daemon must pass
  `--src-prefix=a/ --dst-prefix=b/`), is lenient (combined `diff --cc` hunks are skipped),
  and a deleted file's `path` is its old path. `hunk_patch` names only the new path (no
  rename headers) and never writes `new file mode`/`deleted file mode`: per-hunk staging of an
  untracked file fails, of a deleted file leaves it empty in the index, and unstaging a new
  file's hunk empties it — T7.4 stages/unstages those by path instead. Status `R`/`C` on
  either side carries `old_path`; ignored entries dropped.
- (T7.3) **git.status / git.diff:** ADR 0007 — a refresh runs status ∥ base lookup ∥
  staged/unstaged numstat (not ONE process; SPEC §12B updated). Base is resolved in both
  modes (header); `merge_base` only in base mode. Base mode also lists untracked files
  (kind `untracked`, no counts) and clears the staged/unstaged/untracked lists. Untracked files
  never have +/− counts. Not a repo / no merge-base → `invalid_state`; git failure →
  `internal`. `git.diff` of an untracked file = `git diff --no-index /dev/null <path>`; a
  per-file diff does not detect renames (pathspec is the one path). Diff cache key = target +
  HEAD + file mtime/size + index mtime (staging invalidates it), 256 entries then cleared;
  commit diffs = `git show --diff-merges=first-parent` (needs git ≥ 2.31). Status uses
  `--untracked-files=all` and `GIT_OPTIONAL_LOCKS=0`.
- (T7.4) **git.stage/unstage/discard/commit + git.changed:** stage = `git add -A`, unstage =
  `git reset -q` (also on an unborn branch), paths on stdin (`--pathspec-from-file`, literal;
  needs git ≥ 2.26); a hunk = `git apply --cached [-R]` with `--directory=<repo prefix>` (the
  client must stage new/deleted/untracked files by path, see T7.2). **Discard** = lose the
  *unstaged* changes only: tracked files go back to their index version, untracked ones are
  deleted (`git clean`, ignored files never); staged changes are kept. **Commit** = the whole
  index (also changes staged outside a subfolder project), hooks run, no amend. A stale hunk or
  "nothing to commit" comes back as `internal` with git's message (not `invalid_state`).
  `git.changed`: every watcher batch (working files or root `.git/{HEAD,index,packed-refs,refs/…}`)
  + right after each successful daemon mutation, so two events may come < 300 ms apart.
  `git.status` keeps the project watched until released or the daemon stops (like docs, ADR 0087). Outside changes to a
  `.git` dir outside the project folder (repo subfolder, worktree) only show via working-file
  changes. Open review items: discard runs one `ls-files` per path; paths are `trim()`med
  (`docs::relative_path`).
- (T7.5) **git.log/show/fetch/push:** `git.log` without `path` covers the project folder only
  (`-- .`, like status), newest first, `limit` not clamped (0 = none), empty before the first
  commit; summary = first message line, body = the rest. `git.show` = commit info + files of
  the folder it changed (first parent for merges). **Fetch** = plain `git fetch` (the current
  branch's remote, else `origin`), so a configured base on another remote is not refreshed.
  **Push** = `git push -- <branch.<b>.remote> refs/heads/<b>:<branch.<b>.merge>` (no `+`, so
  never forced; `push.default`/`remote.*.push` ignored); detached HEAD / no upstream =
  `invalid_state`, rejected push = `internal` with git's message. Both run hooks and set
  `GIT_TERMINAL_PROMPT=0`; **no timeout**: a stalled remote or an SSH passphrase/host-key prompt
  keeps the request waiting (a Git Credential Manager GUI may still pop up — intended). §15 perf
  test (`status_of_a_10000_file_repo_meets_the_budget`) asserts < 150 ms only under
  `cargo test --release`; debug run here: median ≈ 87–117 ms. The view's status never writes the
  index (`GIT_OPTIONAL_LOCKS=0`), so it is slower until the user's own git refreshes it.
- (T7.6) **fs.list/read/find:** `.gitignore` (+ `.git/info/exclude`, global excludes) applies
  only inside a git repo (`ignore` crate default; the watcher applies the root `.gitignore`
  everywhere); hidden files are shown; `.git` is never listed; children of an ignored folder
  are all `ignored`; `node_modules`/`target` count as ignored (shown only with `show_ignored`) and are
  never searched by `fs.find`, like the watcher. **Markers** come from one `git status` per
  `fs.list` (not cached): untracked `?` > deleted `D` (either side) > added `A` > `M` (also
  renames, type changes, conflicts). **Deleted files** still known to git are listed as
  entries with marker `D` (only in an existing folder). Folder dot = any marker below it.
  Symlinks are followed when telling folders from files. **fs.read**: binary = a NUL byte in
  the first 8,000 bytes or not UTF-8 (so Latin-1 text counts as binary); files > 2 MiB come
  without content (`too_large`, binary sniffed from the head); `language` = a fixed extension
  map (`rust`, `typescript`, `python`, …, plus `Makefile`/`Dockerfile`) for T7.7's syntect
  lookup. **fs.find**: the file list is walked once per project and dropped on any watcher
  batch with changed files (so the watcher's misses = stale results until the next change);
  empty query = first `limit` files by path; ties = shorter path first. Perf test
  `files::tests::find_over_10000_files_meets_the_budget` (warm list) asserts < 100 ms only in
  release; debug here: median ≈ 47 ms, first walk ≈ 140 ms. `dir`/`path` with a `.git` part
  = `invalid_request`. Open review items: a deleted *folder* shows only its parent's dot (no
  phantom folder, listing it = `not_found`); every content edit drops the find cache (the
  next quick open re-walks, ≈ 140 ms debug on 10k files); symlinks may list/read outside
  the root (like `doc.read`); FileIndex entries of removed projects are never dropped;
  `fs.find` caches the walk even when the watcher failed to start (stale until restart); a
  folder moved in from outside only yields a directory event, which does not invalidate the
  find cache; e2e `fs_list_read_and_find_follow_file_changes` uses a 500 ms sleep to drain
  watcher batches (could poll `fs.find` with a deadline instead).
- (T7.7) **Files view:** syntax colors are 5 new theme tokens `syntax_keyword/string/number/
  type/function` (ANSI-harmonized in dark, darkened in light; comments = `text_muted`; all
  tested ≥ 4.5:1 on `bg`/`surface`/`surface_raised`) — not yet in the SPEC §14 table.
  syntect 5.3 bundled syntaxes (no TOML/TypeScript: `.ts/.tsx/.jsx` use JavaScript, TOML is
  plain); files > 512 KB or with a line > 4,096 bytes are shown unhighlighted (highlighting
  runs on the background executor, whole file at once). Tabs show as 4 spaces. Marker colors:
  M = accent, A/? = `diff_add_text`, D = `diff_del_text` (letters carry the meaning; the
  ui-reviewer suggested amber for M, but status colors are reserved for agent states). Only
  the Files view on screen follows `git.changed` (re-lists the root + open folders on screen,
  re-reads the opened file; reads coalesce while one is in flight); hidden ones refresh when
  shown. A selected line is cleared by clicking it again; no multi-line selection (T7.11
  adds line picking in the Git diff). Open review NITs: `rows()` is rebuilt per
  click/key/frame (O(n) of the visible tree); code lines have no hover state; the "Select a
  file" empty state has a key hint but no button (Quick open lands in T7.8).
- (T7.8) **Quick open:** finds files only. SPEC §13 also lists workspaces, sessions and tasks
  for Ctrl+Shift+O; that part is not built yet (no task queued, decide if it is wanted). Every
  query edit sends one `fs.find` (no debounce; the daemon's cached index answers in < 100 ms);
  late answers are dropped. Ctrl+Shift+O does nothing with no workspace or no connection, and
  cannot open on top of another dialog. Opening a pick switches to its workspace, shows Files,
  opens its folders and reads it. Open review items: the tree only scrolls to the revealed
  file if its folders were already listed (otherwise it may end up off-screen in a long tree);
  removing the workspace while the finder is open is not handled (finder stays); no "pick a
  workspace first" note.
- (T7.9a) **Git view split:** T7.9 was split; T7.9a is read-only (header, toggle, grouped
  list, diff, live refresh). T7.9b adds the base menu, stage/unstage, discard, diff syntax
  highlighting and palette commands for the Git keys. Choices: Git single-key shortcuts
  (↑↓ j k n p b) only work while the Git list has focus (like the Files tree arrows); they
  are not keymap commands yet. The first changed file is selected automatically; after a
  refresh the selection follows its path into another group (e.g. once staged), else the
  first file. A failed refresh keeps the shown list with "✕ Refresh failed: …" under the
  header. No gap row after the last hunk (file length unknown). "Open in Zed" opens the
  selected file (no line; a deleted file opens a missing path). The no-base empty state
  points to `mk project update --base` until T7.9b's menu. Open review items: the diff panel
  is not shown while the status is loading/failed/empty (the message sits in the 300 px
  column); long diff lines are clipped (no horizontal scroll, like the Files viewer);
  `GIT_FILE_LIST_WIDTH` 300 vs `FILE_TREE_WIDTH` 280; M/R/C/T letters use the accent like
  Files' markers; "↑2 ↓1" has no tooltip; CRLF lines are not marked.
- (T7.9b) **Git actions split + choices:** T7.9b was split again: T7.9b = stage/unstage +
  discard; T7.9c = base menu, diff syntax highlighting, palette commands. Choices: `s`/`u`
  act on the current hunk (after `n`/`p`) else the whole file; only `Modified` files go by
  hunk (the daemon's patch has no file-mode headers), others by path. Discard is only on
  Unstaged/Untracked files (restore from the index; staged changes stay, the sentence says
  so), via a "Discard…" button in the diff header — no key (SPEC §13 lists none). Opening it
  selects the file so its diff (what is lost, ≤ 500 rows) shows; confirm stays disabled until
  then (a failed diff = cannot confirm). One stage at a time; after any stage/discard the
  status+diff are re-read (also `git.changed`). A stage error clears on the next stage or file
  selection. A rename stages/unstages both its paths. Open review items: stage actions do not
  look disabled while a stage is in flight (extra clicks are ignored); "✕ Staging failed"
  uses the plain notice style (like the Zed error) while dialogs color the ✕; clicking a row
  action briefly dims the whole row (`.active`); no palette command for "Discard…".
- (T7.9c) **Base menu + Git keys choices:** diff syntax highlighting moved to a new task
  T7.9d. The Git single keys (b, n, p, s, u) are now keymap commands (`git_toggle_mode`,
  `git_next_hunk`, `git_previous_hunk`, `git_stage`, `git_unstage`) in a `Git` key context
  set on the changed-file column only (not the window root), so they only act while the
  list has focus — as before — and never reach a dialog's text field; ↑↓/j k stay hard-coded.
  The base menu has no shortcut (SPEC §13 lists none) and is a small modal, not a dropdown of
  branches: a free-text ref (validated by the daemon's `check_ref`; a ref that does not exist
  is accepted; Against base then says "Cannot compare with <ref>." + "Set base…"), Enter on an empty field =
  auto-detect. After saving, the Git view re-reads its status (mode kept).
- (T7.9d) **Diff highlighting choices:** each hunk side is highlighted as one run (old =
  context + deleted, new = context + added; context lines use the new side), starting with
  no state at each hunk (the rest of the file is not read), so a hunk that opens inside a
  block comment/string is miscolored. Syntax is chosen by file extension only (the diff has
  no language field). Same limits as the Files viewer (512 KB of diff text, 4096-char
  lines). In a highlighted diff, text outside tokens is `text` (not green/red); the `+`/`−`
  sign and the line background keep the diff colors. Light `diff-del-bg` lightened
  #FCE8E8 → #FDEEEE (SPEC §14 table updated; no ADR, token tweak only) so comments /
  line numbers (`text-muted`) reach 4.5:1 on deleted lines (was 4.38); new test
  `highlighted_diff_lines_stay_readable`. Dark `text-muted` on `diff-add-bg` is 4.53:1 —
  little headroom (ui-reviewer SHOULD, left as is).
- (T7.10a) **Commit box / Fetch / Push choices:** T7.10 was split (a: commit + Fetch/Push,
  b: History, c: task "View changes", which needs a daemon diff-since-commit). The commit box
  sits under the changed-file list, only in Working changes, and only when there are changes
  or a draft. `c` (new `git_focus_commit` command, §13) focuses it from the list; Enter = new
  line, Ctrl+Enter = commit, Esc = back to the list (draft kept per workspace). While it has
  focus, every shortcut goes to the box (like the comment draft) — press Esc first to switch
  views; once the box goes away (all committed) the list gets the keyboard back. Not done
  (ui-reviewer SHOULDs): palette commands for Fetch/Push (§13 lists no keys), keeping the
  caret in view when a long message scrolls, a platform-aware "Ctrl+Enter" hint on macOS. Commit is disabled with nothing staged ("Stage changes to
  commit them"); the message is trimmed, internal blank lines kept. Fetch / Push are small
  actions at the end of the upstream line; one runs at a time ("Fetching…"); Push is faded
  without a branch + upstream (no `push -u` in v1). Errors are wrapped under the header (push)
  or under the box (commit); every outcome re-reads the status.
- (T7.10b) **History choices:** a third header segment "History" (labels shortened to
  "Working" / "Against base" / "History", sized from their text so all fit the 300 px column)
  and a new `h` key (`git_toggle_history`, GIT_CONTEXT; SPEC §13 row added — an addition, no
  ADR). The list shows the last 50 commits (summary, then short hash · age muted; message +
  author in the tooltip); the selected commit expands in place with its files indented under
  it, and its first file's diff opens. ↑↓ / j k walk the expanded commit's files and continue
  into the previous / next commit (its first file). `b` from History returns to the changes
  section it left; `h` toggles back too. Commit files have no Stage / Discard. `git.changed`
  re-reads the log (selection kept if still listed) but not the commit's diff (immutable).
  Merge commits list whatever `git.show` gives (not checked in the UI); an unborn branch shows
  "Cannot read the history." with git's error rather than "No commits yet." (not checked).
  Open review NITs: "Open in Zed" on a commit's file opens the working-tree file (may be gone
  or moved); ↑ from a commit's first file lands on the previous commit's first file (not its
  last); the segment says "Working" while SPEC §12B/§13 say "Working changes" (tooltip has
  the full name) — check in the §14 design pass.
- (T7.10c) **Task changes choices:** `git.status`/`git.diff` gained `since?` (base mode only,
  replaces the merge-base; SPEC §7 rows updated, protocol v13) rather than a third `GitMode`.
  The card action "Changes" is a hover-shown quiet button on **Review** cards only (SPEC §12B
  says Review column; Done cards still have Undo), left of Undo. In the Git view it is a fourth
  section with no header segment; the base line is replaced by "Since <short hash> · task:
  <title>" + "Close" (→ Working, like `b`); no stage/discard on its files; a failed status
  (e.g. checkpoint gc'd) offers "Working changes" instead of Retry. Open review items: like
  Undo, "Changes" has no keyboard / palette path (§14 "keyboard = mouse") — add a "View task
  changes" command for the selected card later; `Target.commit` carries both a History commit
  and the task checkpoint (told apart by `group`).
- (T7.11a) **Diff comment choices:** `DocComment.context` / `CommentCreateParams.context`
  (default `doc`) and a `CommentListParams.context?` filter (protocol v14); replies take their
  root's context. Code prompt = §12 template with "Fix the code in <file>", "Line numbers are of
  the current file." (no "Only edit this file": a fix may touch other files) and `code "…"`.
  Doc and diff threads cannot be sent together (`invalid_request`). `doc.list` ignores diff
  comments, the Docs view lists only `doc` ones. Open review items: comments on non-Markdown
  files are never re-anchored / outdated when the code changes (only watched `.md` files are),
  so their lines can go stale after the agent's fix (SPEC §12B says so; backlog);
  `Store::create_comment` has 7 args (`allow(clippy::too_many_arguments)`).
- (T7.11b) **Diff comment UI choices:** only lines with a new-side number can be picked
  (removed lines cannot); the quote is the picked lines the diff shows, so a Shift+click across
  a collapsed gap quotes only the shown lines (the daemon may then mark it outdated). Comments
  are allowed in Working, Staged, Against base and task changes, not in History (a past
  commit's line numbers are not the current file's); the anchor is always "new side" of that
  diff, which for Staged is the index, not the working tree file. The comment margin shows only while the file has threads, picked lines, a draft or
  a list failure (a diff keeps its full width otherwise). Ctrl+Alt+M / Ctrl+Shift+S bind with
  the context `Docs || Git` (the Git list must have focus; clicking a diff line gives it focus).
  Default "Send to agent" session in a task's changes = the task's newest session ("ran this
  task"), else the newest live one (no per-file "last session" for code files). Diff threads
  have no "View changes" (no whole-file text to compare). Open review items (not fixed):
  picked diff lines use an accent bar + accent numbers while Docs uses a selection fill and the
  thread card a focus border (maybe one `comment_pick` token); the "N lines selected" margin hint
  has no primary "Comment" button (Docs neither); the first pick narrows the diff by the 300 px
  margin; the hover bar (`border`) is faint on add/del rows; Staged and Unstaged diffs of one
  file share its threads although their line numbers differ; Git buttons reuse the
  `doc-comment` / `doc-send` ids.
- (T8.1) **Dev server config choices:** the dev command is trimmed and a blank one counts as
  "none" (same as `null` / `--no-dev`); auto-start is only set via `project.update` / `mk project
  update --dev-autostart on|off` (not on add) and is kept when the command is cleared (it does
  nothing without one). `mk project update` accepts base and dev flags together (two requests,
  base first); `--base`/`--auto-base` and `--dev`/`--no-dev` conflict pairwise. `mk project list`
  does not show the dev command.
- (T8.2, ADR 0008) **Dev server choices:** `dev_command` is typed into a `shell`-profile session
  (not run as `sh -c`/`cmd /c`), so it starts after the shell's first quiet period (~3 s with the
  sample `idle_after_ms`) and the pane keeps a prompt when the server stops. "The" dev server =
  the project's live shell titled `dev` (no DB column); auto-started ones use 120×30 until the UI
  resizes them. The `dev` tab is reused only when empty or holding one exited pane, else a new
  `dev` tab is created. `dev_stop` terminates gracefully (like `session.kill` without force) and
  leaves the tab with its exited pane. Manual check (with T8.3): a real `npm run dev` starts,
  serves, stops with `mk project dev <p> --stop` on Windows (ConPTY: does the child tree die?)
  and Linux; auto-start after `mk daemon stop` + start. Open review SHOULDs: `dev_stop` only
  queues a graceful kill, so an immediate `dev_start` returns the dying session (`started: false`)
  — a UI "Restart" must wait for `session.exited` first (or the daemon should skip stopping
  sessions); a running dev server whose pane was closed comes back with `tab_id: None` (not
  re-placed in the `dev` tab).
- (T8.3) **Dev server UI choices:** the settings live in a "Dev server settings…" dialog opened
  from the workspace menu (one-line command + auto-start checkbox; Tab toggles it since there is
  one field; pasted line breaks are dropped). Start/Stop sit in the workspace menu and on the
  tab bar's right (Start only when a command is set; no "Restart", see the T8.2 SHOULD). The
  tab holding the running dev server is labelled "Dev server" (its stored title stays `dev`, so
  renaming shows `dev`). Sidebar indicator = muted "▶ dev". Start/stop errors and "runs but has
  no tab" show in the sidebar. Open review items: the reply-vs-`tab.updated` ordering
  (`dev_reveal`) is glue in main.rs without a unit test; the "running" rule is duplicated from
  the daemon's private `dev_session` (could move to `mkrew-protocol`); no busy state while
  `project.dev_start` is in flight.
- (T8.4) **Command palette model choices:** commands that cannot act in the current view are
  hidden, not greyed out (e.g. Git commands outside Git, pane commands outside Terminals,
  "Jump to tab 7" with 3 tabs, terminal copy/paste/find unless a pane had the keyboard). Titles
  read "Group: Action" like the §13 table. "Go to" items cover the §13 "quick open workspace /
  session / task": every non-archived workspace, every non-exited session (`title · workspace`)
  and every task (any status) the UI knows. Ctrl+Shift+O stays the Files quick open (T7.8), so
  its palette title is "Files: Quick open file". Fuzzy match is our own (case-insensitive
  subsequence, best alignment scored by word starts + runs), not `nucleo-matcher`.
- (T8.5) **Command palette UI choices:** a picked command runs from the focus the palette
  opened over (deferred `window.dispatch_action(Run)`; Git / comment commands in the Git view
  refocus the Git list first), so it behaves like its shortcut. Palette-only actions show only
  where their buttons are: Git fetch / push in the Git view (errors show under its header),
  discard when the selected file is unstaged / untracked, "View changes" on the board for the
  selected Review card with a checkpoint, dev server Start when a command is set and it is not
  running, Stop while it runs. "Open keymap settings" comes with T8.6's
  `Command::OpenKeymapSettings` (listed as a command automatically). "Go to task" switches to
  the board and selects the card (no scroll to it). Ctrl+Shift+P again closes it. Open review
  items: the "Command palette" heading is kept (like quick open's) though palettes often start
  with the field; a click outside does not close it (shared `modal_shade`, quick open too); rows
  are plain elements (`uniform_list` for big boards later); shortcuts are muted text, not keycaps.
- (T8.6) **Keymap settings choices:** edits still apply after a restart (no live reload; the
  template header says so). Keymap errors are those found at start, listed first in the palette
  as "Keymap error: <message>" with the Ctrl+, shortcut, and always shown (they are not filtered
  by view). The template uses GPUI key syntax with `ctrl-` defaults; the §13 macOS Ctrl→Cmd
  mapping is still not applied to any default (pre-existing gap). An existing file is never
  overwritten; a failed write removes the partial file.
- (T8.7) **Packaging choices:** plain WiX 7 `wix build` (cargo-wix still defaults to WiX 3), MSI
  per machine. **WiX 7 needs its OSMF EULA accepted** (the Open Source Maintenance Fee applies
  above US$10k/yr revenue from projects using WiX): `package.ps1` only passes `-acceptEula wix7`
  with `-AcceptWixEula`, but the Release workflow passes it by default — remove the switch from
  `.github/workflows/release.yml` (and accept with `wix eula accept wix7` yourself) or pin WiX
  6.0.2 if you disagree. The release job runs on `v*` tags and by hand, uploads workflow artifacts
  only (no GitHub release). Archives ship `agents/*.toml` as reference copies (the daemon seeds
  the config dir itself) and README.md; no code signing.
- (T8.8) **README is now the product README** (install, configure agents, daily use, uninstall,
  files and folders); the former build-kit README moved to `docs/BUILD_KIT.md` (linked from the
  README's "Development" section) because the README ships inside the MSI/tar.gz. The tar.gz
  section suggests `~/.local/opt/mkrew` + a `PATH` line (no installer script); "From source" uses
  `cargo install --path` for the three crates. Linux build dependencies are only described as
  "the system libraries GPUI needs (the same ones as building Zed)" — add an exact package list
  if you want one. `crates/mkrew-cli/tests/readme.rs` checks the sections and that every `mk`
  command and flag in the README exists.
- (T8.9) **Measurement choices:** "first frame" = the UI's first render, timed from launch by
  the measure test (includes process start); also reported once connected. Measurements report
  only — no new assertions, so noisy machines do not fail `verify`. Idle UI CPU measured 1.9–2.5%
  with six panes (budget 1%); recorded as over budget with fix task T8.9a rather than relaxing §15.
- (T8.9a) **Idle CPU judged per machine**, the reading accepted at T0.9: 0.14% of 16 threads
  (UI ~2% of one core). Profiling showed no idle repaints; an empty GPUI window alone costs
  1.25–2.03% of a core (vsync thread invalidates every window each vblank), now measured by
  `examples/idle_floor.rs` next to Mkrew. SPEC §15's row now says "of the machine". Lowering the
  per-core number would need a patched gpui — say so if you want that.
- (T9.4) **Turn at `needs_input`:** SPEC §20.0 says a turn ends at `needs_input` and that a
  `needs_input` → `working` resume continues it. Chosen: `needs_input` ends the turn (so
  `session.turn` is sent), and going straight back to `working` reopens it with the same `n`,
  start and files; it ends (and is sent) again later. A `needs_input` with no turn open (e.g. a
  startup trust prompt, or after `done`) then `working` starts a new turn. Files are attributed
  only while a turn is open.
- (T9.5) **Late file-watcher batches:** the watcher flushes ~300 ms after the last change, so an
  edit made right before `done` can arrive after the turn ended. Chosen: such a batch is dropped
  (not added to the ended turn, not to the next one), matching M5, where only a session in
  `working` gets batches attributed. Hook-reported edits arrive before the `done` hook, so
  agents with hooks (Claude, fake) lose nothing. Only agent sessions have turns (shells: none).
- (T9.6) **Notification sound per OS:** Windows: `sound_name("Default")`, because notify-rust
  shows a *silent* toast when no name is set (so before M9, toasts were silent).
  macOS: `"NSUserNotificationDefaultSoundName"`. Linux has no default sound, so the freedesktop
  `sound-name` hint is `message-new-instant`, plus `suppress-sound` when the switch is off.
  A switched-off kind does not use up the 30 s window; an allowed notice does.
  To verify: with `notify.sound = true`, a needs_input toast plays the sound on Windows (and on
  macOS/Linux if you have them). With `sound = false` it is silent. With `notify.done = false`,
  no toast appears on done.
- (T9.7) **Keep awake details:** `awake.keep_awake` is read on each session state event, so
  turning it off while agents work releases at the next state change (+5 s), not instantly.
  The Linux/macOS backend could not be compiled on this Windows box (reviewed by reading only).
  Linux limits: if the daemon is killed, `systemd-inhibit … sleep infinity` is orphaned and keeps
  blocking sleep (no parent-death signal; that needs `unsafe pre_exec`); if `systemd-inhibit`
  exits at once (no logind / polkit denial), nothing is logged. macOS `-w <pid>` has neither issue.
  To verify: `cargo clippy` on Linux/macOS; on Windows run a fake agent that works for a while
  and check `powercfg /requests` (as admin) lists `mkrew-daemon` under SYSTEM, and that it is gone
  ~5 s after the agent stops; a shell session running a command never appears there.
- (T9.8, ADR 0011) **Turn summary + Inbox last line:** (superseded by ADR 0034/0036) the summary reads `done · 3 files · 4m`
  (app duration style, not `4 min`); only the latest turn of a session is kept, and only while
  the UI runs (a UI started after the turn ended shows plain `done`). The Inbox last line is read
  once per entry appearance (`session.read lines=1`), so it does not follow later output; the row
  grows by one line when the read returns. To verify: run a fake agent `ask` scenario → the
  Inbox row shows the `(y/n)` line under the name; a fake agent that edits 2 files → Inbox row
  and tab tooltip show `✓ done · 2 files · …`.
- (T9.9, ADR 0012) **Peek popover:** the lines are plain monospace text (`session.read` has no
  colors; SPEC said "colors kept"). ↑/↓ cycle only from an Inbox peek. A hover peek does not take the keyboard (a terminal
  keeps typing); clicking its reply field does. It closes ~150 ms after the mouse leaves both the
  row and the popover, unless a reply is typed or it has the keyboard. Ctrl+Shift+Space opens the
  first Inbox entry with the keyboard in it (pressed again: closes); ↑/↓ cycle the Inbox; Esc or
  a click outside closes and the keyboard goes back. The lines are read again on each state change
  of the peeked session (not while it streams output). Only live sessions peek (not exited ones).
  An Inbox peek whose session leaves the Inbox moves to the session's sidebar row if it holds a
  reply or the keyboard (else it closes); ↑/↓ to another entry drops a typed reply. The popover
  is anchored to its row; a row scrolled out of the Inbox list is not scrolled into view.
  To verify: fake agent `ask` → hover its Inbox row 300 ms → popover with the `(y/n)` line,
  state and age; click `y` → the agent continues, the popover shows the new screen; Ctrl+Shift+Space
  from a focused terminal, type a reply + Enter, Esc → the terminal has the keyboard again.
- (T9.10) **Broadcast:** `session.send` returns only `ok` until M10 (`{send_id, queued}`), so a
  row shows "queued" when its session was `working` at send time (the daemon queues then) and
  "sent" otherwise. The palette offers "Agent: Broadcast to agents…" only while the active
  workspace has a live agent session. The text is one line (pasted line breaks become spaces);
  ↑/↓ move between sessions, Tab or a click checks/unchecks one, Enter sends, Esc closes. The
  text clears once every send succeeded; after a failure it stays so the failed rows can be
  re-sent alone. The dialog stays open after sending (to show the results). The session list
  is fixed when the dialog opens (an agent exiting meanwhile shows "failed: …" on send).
  To verify: two fake agents (one working, one idle) → palette → Broadcast → both checked →
  type + Enter → rows show "queued" / "sent"; kill one agent and send again → "failed: …".
- (T10.2) **Prompt templates:** a variable is `{name}` with `name` made of ASCII letters,
  digits, `_` or `-`; any other brace (`{}`, `{ a }`, a lone `{`) stays literal. An identifier in
  braces inside code (`format!("{name}")`, `${HOME}`) IS treated as a variable, blanked and
  listed; there is no escape for a literal `{file}`. CRLF in prompt files becomes `\n`. A first line `# Title` is removed
  from the body (with the blank lines after it); without one the title is the file stem.
  Values are not expanded again. The three seeded samples' wording is the agent's choice
  (`mkrew_core::prompt::SAMPLES`); they are written only when `prompts/` does not exist.
- (T10.3) **Composer:** the text box types and deletes at the end only (no caret movement,
  like the task dialog / follow-up fields). While it has the keyboard every shortcut goes to it
  (like the follow-up field; Esc gets out), except Ctrl+Shift+Enter which just keeps it.
  The sent text drops trailing blanks and leading blank lines (the first line's indent stays).
  Drafts of ended sessions stay in memory until the UI restarts. The composer opens on exited
  agents too (send then shows the daemon's error). Shown composers stay docked when another
  pane is focused; only the focused one shows the key hint.
  To verify: agent pane → Ctrl+Shift+Enter → type 2 lines (Enter) → Ctrl+Enter → the agent gets
  one paste + Enter; type, Esc, switch panes and back, Ctrl+Shift+Enter → draft still there;
  check the composer visually (dark/light).
- (T10.4) **Composer `@`:** typing `@` opens the file picker instead of typing `@` (so the
  default `@{path}` form is not doubled); Esc on it types the `@` (e-mails, handles), and with no
  daemon the `@` is typed directly. `settings.toml` is re-read at each pick (a broken file =
  the default `@{path}`). Paths are those of the session's workspace (`fs.find`), even when the
  session runs in a task worktree. Removing a queued text has no keyboard path (✕ click only);
  an unqueue error is only logged. Queues are not re-fetched after a daemon reconnect.
  To verify: composer → `@` → pick `docs/my notes.md` → `@"docs/my notes.md"` typed; make the
  agent work, send twice → both listed with ✕ and the pane's floating badge shows `⧗ 2 queued`; ✕ one → it is
  never typed.
- (T10.8) **Drop files / paste image:** works on every live terminal pane (agent or plain
  shell), not only agent panes. Paths are typed as one paste (bracketed when the program asked
  for it), quoted with `"` only when they contain whitespace (a `"` inside a Unix path is not
  escaped). If the clipboard has text AND an image (e.g. Excel cells), the text wins. Images in
  other formats (bmp, tiff, svg…) or over 10 MiB, and `attachment.save` errors, are only logged
  (no visible message yet). No drag-over highlight on the pane.
  To verify (Windows): drag 2 files (one with a space in its path) from Explorer onto Claude's
  pane → both absolute paths typed, the spaced one quoted, no Enter. Win+Shift+S screenshot, then
  Ctrl+Shift+V in the pane → a path under `<data>/mkrew/attachments/<session>/` is typed and
  Claude picks the image up; repeat with an image copied from a browser.
- (T11.1) **Turn snapshot cost:** every git process costs ~50 ms on this Windows machine, so a
  snapshot (`add -A` + `write-tree` + `update-ref` on a temp index copy) is ~250 ms on the
  10,000-file repo (release, budget 300 ms). To stay under it the index path of each folder is
  resolved once and cached per project (re-resolved after a failed snapshot). The temp index sits
  next to the real one (`index.mkrew-snapshot-<pid>-<n>`); a daemon killed mid-snapshot leaves it
  behind. A file locked by another process makes `add -A` fail and that turn has no snapshot
  (T11.3 logs and skips it rather than failing the turn).
- (T11.3) **Turn recording:** the `hook.report` reply waits for the start snapshot of any
  hook-started turn (not only `UserPromptSubmit`; a superset of §20C.1). A turn the screen
  starts (e.g. the agent's start-up output) is snapshotted best effort and can include the first
  edits. End snapshots are kept by `refs/mkrew/turns/<sid>/<n>-end` (deleted with the others
  after 7 days). A turn ended at `needs_input` gets the next turn's start tree as its end tree,
  or an end snapshot when the session closes. Line counts are kept only for files attributed to
  the session (watcher/hooks), matched against `git diff --numstat` run in the session's cwd
  (cwd-relative paths; equal to project-relative except in worktrees). Daemon shutdown waits
  for exit-turn snapshots within the existing session budget (5 s grace + 2 s); past it they are
  lost.
- (T11.5) **Since a turn / Changed by / edit lines:** `since` = a tree is compared with a fresh
  unreferenced snapshot of the working state (it holds untracked files), taken on every
  `git.status` and every uncached `git.diff` in that mode: ~250 ms on the 10,000-file repo, it
  holds the project's snapshot lock (a turn start can wait that long) and leaves unreferenced
  objects for `git gc`. `session.files` = files of turns ended since `since_ms` + hook-reported
  edits (session event `edited`); files only the watcher saw in a still-running turn appear
  when the turn ends. The `session.edited` line comes from Claude's `PostToolUse`
  `tool_response.structuredPatch` (first hunk's `newStart` + leading context lines), which is
  undocumented: check with a real Claude edit that `line` is present and right; without it
  Follow in Zed opens the file at its top.
- (T11.7) **Since turn / Changed by UI:** "Diff since" lives on each Turns dialog row only (no
  separate pane-menu entry; the dialog is the pane's "Turns…"). It does nothing (closes) when the
  session is not in the active workspace. `#n` in `claude #2` numbers same-named sessions of the
  workspace by start among those the sidebar lists. "Changed by" is a chip row under the Git
  header (hidden when no session changed files in 24 h, and in the History), mouse only (no
  palette command / key yet); `session.files` is re-read with every `git.status`. Sessions no
  longer listed show as `ended session` (numbered when several). Renamed files match on the new
  path only. The "Send to agent" default label is now "made these changes" (tasks and turns).
- (T13.3) **Worktree runs:** a worktree task whose project is not in a git repo runs in the
  project folder, with the first output line `mkrew: not a git repository; running in the
  project folder` (SPEC only says "on Run in a git repo"). Skipped `.worktreeinclude` entries
  show as one line `mkrew: .worktreeinclude skipped <entry: reason>; …` before the agent's output.
  A failed `worktree add` (e.g. a repo without commits) refuses the run (`invalid_state`); a
  recorded worktree whose folder was deleted refuses the run and is not resumed. Undo of a
  worktree task resets the worktree's copy of the project folder and is refused once the task has
  no worktree (its checkpoint may be a worktree commit). Turn snapshots of a worktree session
  are of the worktree, so `turn.restore` is refused for worktree tasks until T13.4; the file
  watcher and hook-edit attribution still cover the project folder only. Two simultaneous first
  Runs of one worktree task: the second fails on `worktree add` (branch exists), nothing moves.
  If `worktree add` succeeds but recording it in the store fails, the run errors naming the
  folder and branch to remove by hand. The banner line is written before the agent's first frame,
  so a full-screen agent (claude, codex) may paint over it on screen (it stays in the session log)
  — check with a real agent.
- (T13.9) **Usage counting:** Claude "input" = `input_tokens` + `cache_creation_input_tokens` +
  `cache_read_input_tokens` summed over API messages (deduped by `message.id` + `requestId`,
  since one message is written as one line per content block), so it counts every token the
  model read, cache reads included, and is the same meaning as Codex's `input_tokens`. Claude
  context = that sum on the newest non-sidechain, non-`<synthetic>` message (output not
  included); sidechain messages count in the totals. Codex: the newest cumulative
  `total_token_usage` (not summed) and context = `last_token_usage.total_tokens`. Field shapes
  checked against Claude Code 2.1.250 and Codex CLI 0.130.0 files plus codex-rs source; the
  fixtures are hand-trimmed copies of those shapes. An unknown `[usage] format` name is not a
  profile error (no usage + one warning). Sample profiles now set `context_window` 200000
  (claude) and 258400 (codex): check both against the models you use.
  Changed 2026-10-10: `input` is fresh input only, the cache has its own fields (ADR 0035).
- (T13.10a) **Usage wiring:** added request `session.usage` (`project_id` → newest usage per
  session, stored as `session_event` kind `usage` on change) so the UI can show totals after a
  reconnect or daemon restart (SPEC §20E protocol line updated; protocol v23). Usage is read only
  at turn ends, and only once the agent reported its native session id through a hook (a
  screen-only profile gets no usage). Totals are per native conversation: a resumed session
  re-reads the same transcript from the start, so the UI must not add up a task's sessions
  (show the newest one). Claude `/clear` (new session id) starts a new transcript and totals.
  Codex: when several rollout files contain the id, the last by path (newest date) is read.
- (T13.10b) **Usage display:** total = input + cache_read + cache_write + output (`12.3k tok` on cards, bare `12.3k` on
  sidebar rows, details on hover). A card shows its newest session that reported usage (a just
  resumed run keeps showing the earlier one until its first turn ends); a group (fan-out
  original) card shows none. A sidebar workspace row adds, per task, that same session plus
  every session without a task. The composer shows `ctx 62%` only when the profile sets
  `context_window`; from 80 % it turns amber with `⚠` (`status_needs_input`, as conflict
  warnings; no separate warning token). Each workspace's `session.usage` is read once, when it
  first appears in the lists (events keep it live after); a failed read is logged and retried on
  the next refresh. Check the labels and amber warning with real Claude/Codex.

## Done

- [x] (T0.9) **M0 gate — UI framework.** Read `docs/decisions/0001-ui-framework.md`
  (recommendation: GPUI; switch criteria listed under "Decision"). Do the manual checks below,
  then answer here: "GPUI" (ADR → accepted, tick SPEC §19 open question) or "Tauri" (the next
  session writes ADR 0002 and replans). Then set `status: RUNNING`; the next session plans M1.
  Note: the automated "grid-dump snapshot fed with recorded agent output" criterion is still
  open (only a hand-made TUI frame exists, see T0.4 below); answering GPUI accepts M0 without it
  — or record a real session first.
  **Answer (2026-10-05): GPUI straight away — follow the recommendation; all assumed defaults
  accepted.** ADR 0001 → accepted, SPEC §19 question ticked, `status: RUNNING`.
- [x] (T0.9 / T0.7) Real agents: `cargo run -p spike-term -- claude` (and `-- codex`, `-- omp`)
  on native Windows. The npm `.cmd`/`.ps1` shim is found via `PATHEXT`, the TUI renders with
  correct colors and no broken frames. Tests only used fake shims.
- [x] (T0.9 / T0.6) Input: type in the shell and in `claude` (letters, AltGr chars on your
  layout, dead keys / IME if you use one — expected to fail, no `InputHandler` yet), Enter,
  Backspace, arrows/history, Tab, Ctrl+C on a running command, Esc;
  Ctrl+Shift+V of multi-line text (shell and a bracketed-paste TUI). — ok
- [x] (T0.9 / T0.6) Resize: drag the window edges with a shell and with `claude` running; the
  prompt/TUI reflows to the new size without leftovers. — ok
- [x] (T0.9 / T0.5) Visuals on native Windows, dark and light OS themes: prompt readable, `dir`
  / TUI colors, accent cursor block, wide chars/emoji aligned. — ok
- [x] (T0.9 / T0.8) Perceived latency and idle cost: type in
  `cargo run --release -p spike-term -- --stats` (read `key_p50` lines) and judge the idle CPU
  (~3.5 % of one core, GPUI vsync floor) and flood CPU (~0.8 core at 165 Hz) in the ADR. — ok
