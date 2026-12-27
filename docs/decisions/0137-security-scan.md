# 0137 - Security scan

- Date: 2026-12-27
- Status: accepted (SPEC §5, §7, §9, §20.0, §20Q)
- Protocol: 72 to 73. Migration: 0028.

## Context

The user wants to find security problems in the projects opened in Mkrew, mainly FastAPI with React and Next.js, before code is merged.
Every finding must show how bad it is and whether its fix can break something.

## Decision

- Three scanners do the finding: Opengrep (source), OSV-Scanner (packages) and Gitleaks (secrets).
  An agent only judges and fixes, when the user asks (a later plan).
- The daemon downloads them after a click, in the versions and with the SHA-256 compiled into Mkrew.
  They are unpacked with the system's `tar`, so no archive library joins the tree.
- Mkrew ships its own rules for Python (FastAPI), JavaScript and TypeScript, and 273 free ones (MIT, Apache-2.0, LGPL-3.0) as files with their licenses.
  GPL rules and rules that repeat Mkrew's own are left out.
- The repo cannot hide findings: Mkrew passes its own configs and switches the ignore comments off.
- "New in this branch" compares with a scan of the merge base in a temporary checkout, made without the repo's hooks and content filters.
- A task keeps its own copy of what its scan saw, so "fixed" in the workspace never hides a problem of the task.
- A finding is Fixed only when its scanner finished, read its file, ran its rules, and nothing changed meanwhile.
- A finding is named by SHA-256 over kind, CWE, path and the text of its first line.
  A hard-coded credential is named without its text, because a hash of a short password can be guessed.
- No source text and no secret is stored, logged or sent in an event.

## Consequences

- New direct dependencies: `sha2` (core, daemon) and `ureq` (daemon), both in the tree already.
  `platform-verifier` adds five small TLS crates.
- The scanners need about 280 MB on disk.
- A scan checks the base out once more every time, because its packages are looked up again: a new CVE in an old package is not the branch's fault.
- Results appear when the whole scan ends, not scanner by scanner.
- In a workspace folder that is no repo but holds repos, loose files beside them are not scanned.
- C and C++ sources have no rules, and Python rules know FastAPI only.
