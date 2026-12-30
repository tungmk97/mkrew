# 0150 - Categories of security findings

- Date: 2026-12-30
- Status: accepted (SPEC §5, §9, §20Q)
- Protocol: 81 (`security.scan` takes `categories`, `Scan` has them). No migration.

## Context

A scan always ran all three scanners with all rules, and the list could only be searched by words.
The user wants to scan for some kinds of problems, and to see only some kinds in the list.

## Decision

- Every finding has exactly one of 11 categories.
  It follows from data that is already stored: the CWE of a source problem, or the kind "secret" or "package".
  So old findings have one too, and no migration is needed.
- A CWE without a category, or a rule of the user without a CWE, is "Other".
- An empty choice means everything, in the protocol, in the scan menu and in the filter.
  There is no state in which nothing is chosen.
- A limited scan starts only the scanners it needs, and gives Opengrep only the shipped rule files of the chosen categories.
  The user's `rules_dir` always runs whole, because Mkrew does not know how its files name a weakness; matches of other categories are dropped afterwards.
- A limited scan says nothing about the other categories: their findings are never set to Fixed.
  It also never sets a finding of a rule from `rules_dir` to Fixed, because its match may have been dropped.
- A task is always scanned for everything.
  Its list is what its newest scan saw, so a limited scan would hide problems that a fix brought in.
- The base scan of a branch is cached for each choice.
- The next scan uses the choice of the last one. `Scan` is stored as JSON, so this needs no setting.
- The scan after a turn of "Fix with agent" always looks for everything, because a fix can bring a problem of another kind.
- Rescan in the Finding pane adds the category of that finding to the choice.

## Consequences

- An empty list after a limited scan says "Nothing found in the scanned categories", never "No findings".
- With all rules, a source file that Opengrep does not name was not read.
  With some of the rules it can also have a language that no chosen rule reads, so a limited scan names only files that are too large or cannot be opened, and says when some code has no rule in the chosen categories.
- Access control errors (CWE-862, 863, 639) belong to "Auth & session", but no shipped rule finds them.
- `security.scan` while a scan of the same folder runs still returns that scan, also when its choice is another one.
