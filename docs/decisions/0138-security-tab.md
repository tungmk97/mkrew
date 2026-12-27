# 0138 - Security tab and Finding pane

- Date: 2026-12-27
- Status: accepted (SPEC §10, §13, §20Q)
- Protocol: 73 to 74 (`security.cancel_install`). Migration: none.

## Context

The scan engine (ADR 0137) had only `mk security`.
The user wants to see how bad each problem is and what its fix may break, without leaving the app.

## Decision

- The list is a tab of the right panel, and one finding opens as a pane, like Git and its diff.
  One Finding pane per workspace: the next finding replaces the shown one, so reading ten findings leaves no ten tabs.
- Severity has four colors of its own in every theme, not those of an agent's state, and always an icon and the word.
- Title, problem and fix are cut from the text of Mkrew's own rules, which all read "what happens, so what follows. How to fix it.".
  A test in the daemon keeps them so. Other rules show their text whole and no Fix section.
- Source files that Opengrep left out without a word are named by comparing the listed files with those it reports.
- A scan of code without a rule for its language says so instead of "No findings".
- The code is read from the file when the pane shows it. A file in which a finding found a secret shows no text at all: its lines move with an edit, and masking the line of the last scan would then show the secret.
- A scan runs with the scanners that are installed; a missing one is Failed, so the result is never complete without it.
- An empty result names what the rules cover, because a Django or PHP project would look clean.
- The reason for Ignore is a field in the pane, not a dialog.
- There is no Verify and no Fix button until an agent can do it.

## Consequences

- "Code changed" is known only while the app runs. After a restart the tab shows the age of the scan only.
- The marked line can be wrong after an edit; the pane says so when it knows of one.
- The findings of every workspace on screen are loaded also while the tab is hidden, because its button shows the count.
- At the narrowest panel (240 px) a row cuts the place; the tooltip has it.
