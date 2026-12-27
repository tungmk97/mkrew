# Security scan, plan 2 of 4: Mkrew's own rules - Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Seven Opengrep rules for JavaScript and TypeScript that pass a blind quality gate, or a clear stop with numbers.

**Architecture:** One YAML rule per category follows data from a request or the page address to a dangerous call.
A Rust test runs a real Opengrep over sample files and scores each language and category.
Practice samples are written with the rules in view; gate samples are written by an agent that never sees them.

**Tech Stack:** Opengrep 2.2.0 taint rules (YAML), Rust 2024 integration test, `serde_json` (already a dependency of `mkrew-daemon`).

**Spec:** `docs/superpowers/specs/2026-12-26-security-scan-design.md`, section 8.6. Probe: `docs/superpowers/specs/2026-12-26-security-scan-probe.md`.

## The plans

| Plan | Delivers | State |
|---|---|---|
| 1. Probe | Evidence about the scanners | Done |
| 2. Rules | This plan | Now |
| 3. Engine | Protocol, core, store, daemon, `mk security`; ships both rule sets with licenses | Written after this gate passes |
| 4. UI | Security tab, Finding pane, verify and fix | Written after plan 3 fixes the protocol |

## Global Constraints

- Work in the worktree `C:/Users/NguyenTung/Workspace/PersonalProject/mkrew-build-kit/mkrew/.worktrees/security-probe` on branch `feat/security-probe`. Give every tool path as an absolute path or one starting with `.worktrees/security-probe/`.
- Run cargo in the omp `bash` tool, whose `LIB` variable points to the Windows SDK. Without it the linker reports `LNK1181: kernel32.lib`.
- Use the shared target folder: `export CARGO_TARGET_DIR=C:/Users/NguyenTung/Workspace/PersonalProject/mkrew-build-kit/mkrew/target`, and `-j 4`. Check for 15 GB free first.
- Opengrep is the one the probe downloaded. In the worktree:
  `export MKREW_TEST_OPENGREP="$(find "$PWD/target/security-probe" -name opengrep.exe | head -1)"`.
  Do not delete `target/security-probe` before this plan ends.
- No new crate. No network in any test. Without `MKREW_TEST_OPENGREP` the tests print a note and pass.
- Rules are written from scratch. Never copy rule text from the Semgrep registry, `semgrep-rules` or a set with a Commons Clause.
- Every rule: `mode: taint`, `languages: [javascript, typescript]`, `metadata.cwe`, `metadata.security-severity`, an id that starts with `mkrew-`.
- `metavariable-regex` matches from the start of the text. A name such as `this.db` needs a leading `.*`.
- A file or folder that Git ignores is not scanned at all.
- **Blindness:** the agents of Task 4 must not see `crates/mkrew-daemon/security-rules/mkrew/`, `samples/practice/`, this plan, or the probe. Do not describe the rules to them.
- **Order:** rules are committed before gate samples exist, and gate samples are committed before they are scored.
- Commit with email `tungnv975@gmail.com`, only the files of the task, no push, no co-author line. No em dash in docs; one sentence per line.

## Review Focus

Cases the spec implies but does not name. Each has a practice sample.

- A renamed import (`import { exec as run }`): still found. [Task 1: `command/vuln_5_import.ts`]
- An allowlist that checks one value while another one reaches the command: still found. [Task 1: `command/vuln_6_require.js`]
- A path check that comes after the read: still found. [Task 2: `path/vuln_5_import.js`]
- `get` or `execute` on a cache, an HTTP client or a use case: not taken for SQL. [Task 2: `sql/safe_4_require.ts`, `sql/safe_5_import.ts`]
- A method called `exec` on a regular expression: not taken for a command. [Task 1: `command/safe_4_require.ts`]

---

### Task 1: Scoring test and the command rule

**Files:**
- Create: `crates/mkrew-daemon/tests/security_rules.rs`
- Create: `crates/mkrew-daemon/security-rules/mkrew/command.yml`
- Create: `crates/mkrew-daemon/security-rules/samples/practice/command/` (6 vulnerable, 4 safe files)

**Interfaces:**
- Produces: the sample layout `samples/<set>/**/<category>/{vuln,safe}_*.{js,jsx,ts,tsx}`; categories `command`, `path`, `sql`, `code`, `ssrf`, `xss`, `redirect`; sets `practice` and `gate-<n>`; the rule ids in `CATEGORIES`.

- [ ] **Step 1: Write the scoring test**

`crates/mkrew-daemon/tests/security_rules.rs`:

```rust
//! Scores Mkrew's own security rules (spec 2026-12-26 security scan, section 8.6).
//!
//! Needs a real Opengrep: set `MKREW_TEST_OPENGREP` to its executable, or the tests only print
//! that they were skipped. Nothing here uses the network.
//!
//! Samples: `security-rules/samples/<set>/**/<category>/{vuln,safe}_*.{js,jsx,ts,tsx}`, one
//! problem per file at most. The set `practice` was written with the rules in view and must be
//! perfect. Every set `gate-*` was written without seeing them and must reach the spec's limits.

// The helpers are test code too, but `allow-expect-in-tests` covers only `#[test]` functions.
#![allow(clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

const ENV_OPENGREP: &str = "MKREW_TEST_OPENGREP";

/// Sample folder and the rule that must find its `vuln_*` files.
const CATEGORIES: [(&str, &str); 7] = [
    ("command", "mkrew-command-injection"),
    ("path", "mkrew-path-traversal"),
    ("sql", "mkrew-sql-injection"),
    ("code", "mkrew-code-injection"),
    ("ssrf", "mkrew-server-side-request-forgery"),
    ("xss", "mkrew-cross-site-scripting"),
    ("redirect", "mkrew-open-redirect"),
];

#[derive(Default)]
struct Tally {
    vulnerable: usize,
    found: usize,
    safe: usize,
    flagged: usize,
}

struct Score {
    /// By language (`js` with `jsx`, `ts` with `tsx`) and category.
    tallies: BTreeMap<(&'static str, &'static str), Tally>,
    missed: Vec<String>,
    flagged: Vec<String>,
}

impl Score {
    fn language(&self, language: &str) -> Tally {
        let mut sum = Tally::default();
        for ((of, _), tally) in &self.tallies {
            if *of == language {
                sum.vulnerable += tally.vulnerable;
                sum.found += tally.found;
                sum.safe += tally.safe;
                sum.flagged += tally.flagged;
            }
        }
        sum
    }

    fn report(&self, set: &str) -> String {
        let mut text =
            format!("{set}\n| Language | Category | Found | Safe flagged |\n|---|---|---|---|\n");
        for ((language, category), t) in &self.tallies {
            let _ = writeln!(
                text,
                "| {language} | {category} | {}/{} | {}/{} |",
                t.found, t.vulnerable, t.flagged, t.safe
            );
        }
        for language in ["js", "ts"] {
            let t = self.language(language);
            let _ = writeln!(
                text,
                "| {language} | all | {}/{} | {}/{} |",
                t.found, t.vulnerable, t.flagged, t.safe
            );
        }
        let _ = writeln!(
            text,
            "missed: {:?}\nflagged: {:?}",
            self.missed, self.flagged
        );
        text
    }
}

fn rules_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("security-rules")
}

/// The Opengrep to test with; `None` (with a note) when there is none.
fn opengrep() -> Option<PathBuf> {
    let path = std::env::var_os(ENV_OPENGREP).map(PathBuf::from);
    if path.is_none() {
        eprintln!("{ENV_OPENGREP} is not set: skipping the security rule samples");
    }
    path
}

fn files_under(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("a sample folder") {
        let path = entry.expect("a sample entry").path();
        if path.is_dir() {
            files_under(&path, found);
        } else {
            found.push(path);
        }
    }
}

/// Runs the rules over one sample set.
fn score(opengrep: &Path, set: &str) -> Score {
    let root = rules_root().join("samples").join(set);
    let out = std::env::temp_dir().join(format!("mkrew-rules-{}-{set}.json", std::process::id()));
    let run = Command::new(opengrep)
        .args([
            "scan",
            "--json",
            "--no-rewrite-rule-ids",
            "--disable-nosem",
            "--output",
        ])
        .arg(&out)
        .arg("--config")
        .arg(rules_root().join("mkrew"))
        .arg(".")
        .current_dir(&root)
        .output()
        .expect("Opengrep starts");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let report: Value = serde_json::from_slice(&fs::read(&out).expect("the report")).expect("JSON");
    let _ = fs::remove_file(&out);
    assert_eq!(
        report["errors"],
        Value::Array(Vec::new()),
        "a rule or sample does not parse"
    );

    let mut hits: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for result in report["results"].as_array().expect("results") {
        let path = result["path"].as_str().expect("path").replace('\\', "/");
        let rule = result["check_id"].as_str().expect("check_id").to_owned();
        hits.entry(path).or_default().insert(rule);
    }

    let mut files = Vec::new();
    files_under(&root, &mut files);
    assert_eq!(
        report["paths"]["scanned"].as_array().map(Vec::len),
        Some(files.len()),
        "Opengrep skipped a sample"
    );
    let mut score = Score {
        tallies: BTreeMap::new(),
        missed: Vec::new(),
        flagged: Vec::new(),
    };
    files.sort();
    for file in files {
        let path = file.strip_prefix(&root).expect("inside the set");
        let path = path.to_str().expect("UTF-8").replace('\\', "/");
        let mut parts = path.rsplit('/');
        let name = parts.next().unwrap_or_default();
        let folder = parts.next().unwrap_or_default();
        let &(category, rule) = CATEGORIES
            .iter()
            .find(|(category, _)| *category == folder)
            .unwrap_or_else(|| panic!("{path}: unknown category"));
        let language = match name.rsplit('.').next() {
            Some("js" | "jsx") => "js",
            Some("ts" | "tsx") => "ts",
            _ => panic!("{path}: unknown language"),
        };
        let hit = hits.get(&path);
        let tally = score.tallies.entry((language, category)).or_default();
        if name.starts_with("vuln_") {
            tally.vulnerable += 1;
            if hit.is_some_and(|rules| rules.contains(rule)) {
                tally.found += 1;
            } else {
                score.missed.push(path);
            }
        } else if name.starts_with("safe_") {
            tally.safe += 1;
            if hit.is_some() {
                tally.flagged += 1;
                score.flagged.push(path);
            }
        } else {
            panic!("{path}: a sample starts with vuln_ or safe_");
        }
    }
    score
}

#[test]
fn practice_samples_are_perfect() {
    let Some(opengrep) = opengrep() else { return };
    let score = score(&opengrep, "practice");
    let report = score.report("practice");
    println!("{report}");
    assert!(
        score.missed.is_empty() && score.flagged.is_empty(),
        "{report}"
    );
}

#[test]
fn gate_samples_reach_the_limits() {
    let Some(opengrep) = opengrep() else { return };
    let samples = rules_root().join("samples");
    for entry in fs::read_dir(samples).expect("the samples folder") {
        let set = entry.expect("a set").file_name();
        let set = set.to_str().expect("UTF-8");
        if !set.starts_with("gate-") {
            continue;
        }
        let score = score(&opengrep, set);
        let report = score.report(set);
        println!("{report}");
        for language in ["js", "ts"] {
            for (category, _) in CATEGORIES {
                let tally = score.tallies.get(&(language, category));
                let tally = tally.unwrap_or_else(|| panic!("{set}: no {language} {category}"));
                assert_eq!(
                    (tally.vulnerable, tally.safe),
                    (4, 4),
                    "{language} {category}"
                );
                assert!(tally.found >= 2, "{language} {category}\n{report}");
            }
            let all = score.language(language);
            assert!(
                all.found * 100 >= all.vulnerable * 80,
                "{language}\n{report}"
            );
            assert!(all.flagged * 100 <= all.safe * 10, "{language}\n{report}");
        }
    }
}
```

- [ ] **Step 2: Write the practice samples**

`crates/mkrew-daemon/security-rules/samples/practice/command/vuln_1_require.js`:

```js
const express = require("express");
const app = express();
const cp = require("child_process");
app.post("/zip", (req, res) => {
  const { folder } = req.body;
  const line = `tar czf out.tgz ${folder}`;
  cp.execSync(line);
  res.end();
});
```

`crates/mkrew-daemon/security-rules/samples/practice/command/vuln_2_import.ts`:

```ts
import Koa from "koa";
import { exec } from "node:child_process";
const app = new Koa();
function lookup(host: string) {
  exec("nslookup " + host);
}
app.use(async (ctx) => {
  lookup(ctx.query.host as string);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/command/vuln_3_import.js`:

```js
import express from "express";
const app = express();
import { spawn } from "child_process";
app.get("/log", (req, res) => {
  spawn("git", ["log", req.query.branch], { shell: true }).stdout.pipe(res);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/command/vuln_4_require.ts`:

```ts
const { spawnSync } = require("child_process");
const fastify = require("fastify")();
fastify.get("/du/:dir", async (request: any) => {
  const args = ["-c", "du -sh " + request.params.dir];
  return spawnSync("sh", args).stdout.toString();
});
```

`crates/mkrew-daemon/security-rules/samples/practice/command/safe_1_require.js`:

```js
const express = require("express");
const app = express();
const { execFile } = require("child_process");
app.get("/log", (req, res) => {
  execFile("git", ["log", "--", req.query.file], (e, out) => res.json({ out }));
});
```

`crates/mkrew-daemon/security-rules/samples/practice/command/safe_2_import.ts`:

```ts
import express from "express";
const app = express();
import { exec } from "child_process";
const TASKS = ["build", "lint"];
app.get("/run", (req, res) => {
  const task = String(req.query.task);
  if (!TASKS.includes(task)) return res.sendStatus(400);
  exec("npm run " + task, () => res.end());
});
```

`crates/mkrew-daemon/security-rules/samples/practice/command/safe_3_import.js`:

```js
import express from "express";
const app = express();
import { exec } from "child_process";
app.get("/kill", (req, res) => {
  const pid = Number(req.query.pid);
  exec(`kill ${pid}`, () => res.end());
});
```

`crates/mkrew-daemon/security-rules/samples/practice/command/safe_4_require.ts`:

```ts
const express = require("express");
const app = express();
const pattern = /^v(\d+)$/;
app.get("/version", (req: any, res: any) => {
  const found = pattern.exec(req.query.v);
  res.json({ major: found && found[1] });
});
```

`crates/mkrew-daemon/security-rules/samples/practice/command/vuln_5_import.ts`:

```ts
import express from "express";
const app = express();
import { exec as run } from "child_process";
app.get("/ping", (req, res) => {
  run("ping " + req.query.host, () => res.end());
});
```

`crates/mkrew-daemon/security-rules/samples/practice/command/vuln_6_require.js`:

```js
const express = require("express");
const app = express();
const { exec } = require("child_process");
const HOSTS = ["a", "b"];
app.get("/ping", (req, res) => {
  const { host, count } = req.query;
  if (!HOSTS.includes(host)) return res.sendStatus(400);
  exec(`ping -c ${count} ${host}`, () => res.end());
});
```

- [ ] **Step 3: Run it to see it fail**

Run: `cargo test -p mkrew-daemon --test security_rules -j 4 -- --nocapture`
Expected: `practice_samples_are_perfect` FAILS on Opengrep's own error, because there is no rule folder yet. `gate_samples_reach_the_limits` passes, because there is no gate set yet.

- [ ] **Step 4: Write the rule**

`crates/mkrew-daemon/security-rules/mkrew/command.yml`:

```yaml
rules:
- id: mkrew-command-injection
  mode: taint
  languages: [javascript, typescript]
  severity: ERROR
  message: >-
    Data from a request reaches a shell command, so a caller can run their own commands.
    Pass the program and its arguments as a list, without a shell.
  metadata:
    cwe: CWE-78
    security-severity: Critical
  options:
    taint_intrafile: true
    taint_assume_safe_booleans: true
    taint_assume_safe_comparisons: true
    taint_assume_safe_indexes: true
    taint_assume_safe_numbers: true
  pattern-sources:
  - patterns:
    - pattern-either:
      - pattern: $REQ.query
      - pattern: $REQ.body
      - pattern: $REQ.params
      - pattern: $REQ.headers
      - pattern: $REQ.cookies
      - pattern: $REQ.url
      - pattern: $REQ.originalUrl
      - pattern: $REQ.get(...)
      - pattern: $REQ.header(...)
      - pattern: $REQ.param(...)
      - pattern: $REQ.json()
      - pattern: $REQ.text()
      - pattern: $REQ.formData()
    - metavariable-regex:
        metavariable: $REQ
        regex: ^(_?req|_?request|ctx|context|c)(\.(req|request))?$
  - pattern: $URL.searchParams.get(...)
  - patterns:
    - pattern: $FORM.get(...)
    - metavariable-regex:
        metavariable: $FORM
        regex: ^(formData|searchParams|form)$
  pattern-sinks:
  - patterns:
    - pattern-either:
      - pattern: 'exec($X, ...)'
      - pattern: 'execSync($X, ...)'
      - pattern: 'execAsync($X, ...)'
      - pattern: 'execPromise($X, ...)'
      - pattern: 'execaCommand($X, ...)'
      - pattern: 'execaCommandSync($X, ...)'
      - pattern: 'spawn($X, ...)'
      - pattern: 'spawnSync($X, ...)'
      - pattern: 'execFile($X, ...)'
      - pattern: 'execFileSync($X, ...)'
      - pattern: 'execa($X, ...)'
    - focus-metavariable: $X
  - patterns:
    - pattern-either:
      - pattern: '$CP.exec($X, ...)'
      - pattern: '$CP.execSync($X, ...)'
      - pattern: '$CP.spawn($X, ...)'
      - pattern: '$CP.spawnSync($X, ...)'
      - pattern: '$CP.execFile($X, ...)'
      - pattern: '$CP.execFileSync($X, ...)'
    - metavariable-regex:
        metavariable: $CP
        regex: (?i)(.*\.)?(cp|child|child_?process|proc|shell|shelljs|sh)$
    - focus-metavariable: $X
  - patterns:
    - pattern-either:
      - pattern: '$RUN($CMD, $X, {..., shell: true, ...}, ...)'
      - pattern: '$RUN("=~/^(sh|bash|zsh|cmd|cmd.exe|powershell|pwsh|/bin/sh|/bin/bash)$/", $X, ...)'
    - metavariable-regex:
        metavariable: $RUN
        regex: (.*\.)?(spawn|spawnSync|execFile|execFileSync|execa)$
    - focus-metavariable: $X
  pattern-sanitizers:
  - pattern: Number(...)
  - pattern: parseInt(...)
  - pattern: parseFloat(...)
  - pattern: Number.parseInt(...)
  - pattern: BigInt(...)
  - by-side-effect: true
    patterns:
    - pattern-either:
      - pattern: $LIST.includes($X)
      - pattern: $LIST.has($X)
      - pattern: $LIST.hasOwn($MAP, $X)
      - pattern: $REGEX.test($X)
    - focus-metavariable: $X
  - pattern: quote(...)
  - pattern: $Q.quote(...)
  - pattern: shellescape(...)
```

- [ ] **Step 5: Run it to see it pass**

Run: `cargo test -p mkrew-daemon --test security_rules -j 4 -- --nocapture`
Expected: 2 passed, and the table shows 6 found and 0 flagged over both languages.

- [ ] **Step 6: Check that it skips without Opengrep, and lint**

Run: `env -u MKREW_TEST_OPENGREP cargo test -p mkrew-daemon --test security_rules -j 4 -- --nocapture`
Expected: 2 passed, with the note `MKREW_TEST_OPENGREP is not set`.

Run: `cargo fmt --all -- --check && cargo clippy -p mkrew-daemon --test security_rules -j 4 -- -D warnings`
Expected: no output from fmt, no warning from clippy.

- [ ] **Step 7: Commit**

```bash
git add crates/mkrew-daemon/tests/security_rules.rs crates/mkrew-daemon/security-rules
git -c user.email=tungnv975@gmail.com commit -m "feat(security): add the command injection rule and its scoring test"
```

---

### Task 2: Path, SQL and code rules

**Files:**
- Create: `crates/mkrew-daemon/security-rules/mkrew/path.yml`
- Create: `crates/mkrew-daemon/security-rules/mkrew/sql.yml`
- Create: `crates/mkrew-daemon/security-rules/mkrew/code.yml`
- Create: `crates/mkrew-daemon/security-rules/samples/practice/path/` (5 vulnerable, 4 safe files)
- Create: `crates/mkrew-daemon/security-rules/samples/practice/sql/` (4 vulnerable, 5 safe files)
- Create: `crates/mkrew-daemon/security-rules/samples/practice/code/` (4 vulnerable, 4 safe files)

**Interfaces:**
- Consumes: the scoring test, layout and rule ids of Task 1.
- Produces: rules `mkrew-path-traversal`, `mkrew-sql-injection`, `mkrew-code-injection`.

- [ ] **Step 1: Write the practice samples**

`crates/mkrew-daemon/security-rules/samples/practice/path/vuln_1_require.js`:

```js
const express = require("express");
const app = express();
const fs = require("fs");
const path = require("path");
app.get("/doc", (req, res) => {
  const file = path.join(__dirname, "docs", req.query.name);
  fs.createReadStream(file).pipe(res);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/path/vuln_2_import.ts`:

```ts
import { readFile } from "node:fs/promises";
import { NextRequest, NextResponse } from "next/server";
export async function GET(request: NextRequest) {
  const name = request.nextUrl.searchParams.get("name");
  const text = await readFile(`./content/${name}`, "utf8");
  return NextResponse.json({ text });
}
```

`crates/mkrew-daemon/security-rules/samples/practice/path/vuln_3_import.js`:

```js
import express from "express";
const app = express();
import path from "path";
app.get("/img/:id", (req, res) => {
  res.sendFile(path.resolve("images", req.params.id));
});
```

`crates/mkrew-daemon/security-rules/samples/practice/path/vuln_4_require.ts`:

```ts
const express = require("express");
const app = express();
const fs = require("fs");
app.post("/save", async (req: any, res: any) => {
  await fs.promises.writeFile("notes/" + req.body.title, req.body.text);
  res.end();
});
```

`crates/mkrew-daemon/security-rules/samples/practice/path/safe_1_require.js`:

```js
const express = require("express");
const app = express();
const fs = require("fs");
const path = require("path");
app.get("/doc", (req, res) => {
  const file = path.join("docs", path.basename(req.query.name));
  fs.createReadStream(file).pipe(res);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/path/safe_2_import.ts`:

```ts
import express from "express";
const app = express();
import path from "path";
import fs from "fs";
const ROOT = path.resolve("docs");
app.get("/doc", (req, res) => {
  const full = path.resolve(ROOT, String(req.query.name));
  if (!full.startsWith(ROOT + path.sep)) return res.sendStatus(403);
  fs.readFile(full, (e, data) => res.end(data));
});
```

`crates/mkrew-daemon/security-rules/samples/practice/path/safe_3_import.js`:

```js
import express from "express";
const app = express();
app.get("/img/:id", (req, res) => {
  res.sendFile(req.params.id, { root: "images" });
});
```

`crates/mkrew-daemon/security-rules/samples/practice/path/safe_4_require.ts`:

```ts
const express = require("express");
const app = express();
const fs = require("fs");
const FILES: Record<string, string> = { a: "a.txt", b: "b.txt" };
app.post("/save", (req: any, res: any) => {
  const target = FILES[req.body.key];
  fs.writeFile(target, req.body.text, () => res.end());
});
```

`crates/mkrew-daemon/security-rules/samples/practice/path/vuln_5_import.js`:

```js
import express from "express";
const app = express();
import fs from "fs";
import path from "path";
app.get("/doc", (req, res) => {
  const full = path.join("docs", req.query.name);
  const data = fs.readFileSync(full);
  if (!full.startsWith("docs")) return res.sendStatus(403);
  res.end(data);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/sql/vuln_1_require.js`:

```js
const express = require("express");
const app = express();
const { Pool } = require("pg");
const pool = new Pool();
app.get("/u/:id", async (req, res) => {
  const text = `SELECT * FROM users WHERE id = ${req.params.id}`;
  const { rows } = await pool.query(text);
  res.json(rows);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/sql/vuln_2_import.ts`:

```ts
import express from "express";
const app = express();
import { PrismaClient } from "@prisma/client";
const prisma = new PrismaClient();
app.get("/u", async (req, res) => {
  res.json(await prisma.$queryRawUnsafe("SELECT * FROM u WHERE n = '" + req.query.n + "'"));
});
```

`crates/mkrew-daemon/security-rules/samples/practice/sql/vuln_3_import.js`:

```js
import express from "express";
const app = express();
import knex from "knex";
const db = knex({ client: "pg" });
app.get("/s", async (req, res) => {
  res.json(await db("items").orderByRaw(req.query.sort));
});
```

`crates/mkrew-daemon/security-rules/samples/practice/sql/vuln_4_require.ts`:

```ts
const express = require("express");
const app = express();
const Database = require("better-sqlite3");
class Store {
  db = new Database("a.db");
  find(name: string) {
    return this.db.prepare("SELECT * FROM t WHERE n = '" + name + "'").all();
  }
}
const store = new Store();
app.get("/f", (req: any, res: any) => {
  const sql = "DELETE FROM t WHERE n = '" + req.query.n + "'";
  store.db.exec(sql);
  res.end();
});
```

`crates/mkrew-daemon/security-rules/samples/practice/sql/safe_1_require.js`:

```js
const express = require("express");
const app = express();
const { Pool } = require("pg");
const pool = new Pool();
app.get("/u/:id", async (req, res) => {
  const { rows } = await pool.query("SELECT * FROM users WHERE id = $1", [req.params.id]);
  res.json(rows);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/sql/safe_2_import.ts`:

```ts
import express from "express";
const app = express();
import { PrismaClient } from "@prisma/client";
import { sql } from "drizzle-orm";
import { db } from "./db";
const prisma = new PrismaClient();
app.get("/u", async (req, res) => {
  const one = await prisma.$queryRaw`SELECT * FROM u WHERE n = ${req.query.n}`;
  const two = await db.execute(sql`SELECT * FROM u WHERE n = ${req.query.n}`);
  res.json([one, two]);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/sql/safe_3_import.js`:

```js
import express from "express";
const app = express();
import mysql from "mysql2/promise";
const pool = mysql.createPool({});
app.get("/s", async (req, res) => {
  const dir = req.query.dir === "desc" ? "DESC" : "ASC";
  const [rows] = await pool.query({ sql: `SELECT * FROM t WHERE a = ? ORDER BY id ${dir}`, values: [req.query.a] });
  res.json(rows);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/sql/safe_4_require.ts`:

```ts
const express = require("express");
const app = express();
const axios = require("axios");
const cache = new Map();
app.get("/c/:id", (req: any, res: any) => {
  createOrder.execute(req.body);
  res.json(cache.get(req.params.id));
});
```

`crates/mkrew-daemon/security-rules/samples/practice/sql/safe_5_import.ts`:

```ts
import express from "express";
const app = express();
import { httpClient, redisClient } from "./clients";
app.get("/c/:id", async (req, res) => {
  const cached = await redisClient.get(req.params.id);
  res.json(cached ?? (await httpClient.get("/c", { params: req.query })));
});
```

`crates/mkrew-daemon/security-rules/samples/practice/code/vuln_1_require.js`:

```js
const express = require("express");
const app = express();
app.post("/calc", (req, res) => {
  const run = new Function("x", "return " + req.body.formula);
  res.json({ value: run(2) });
});
```

`crates/mkrew-daemon/security-rules/samples/practice/code/vuln_2_import.ts`:

```ts
import express from "express";
const app = express();
import vm from "node:vm";
app.post("/run", (req, res) => {
  res.json({ value: vm.runInNewContext(req.body.code, {}) });
});
```

`crates/mkrew-daemon/security-rules/samples/practice/code/vuln_3_import.js`:

```js
import { Script } from "vm";
export default function handler(req, res) {
  const { code } = req.query;
  res.json(new Script(code).runInThisContext());
}
```

`crates/mkrew-daemon/security-rules/samples/practice/code/vuln_4_require.ts`:

```ts
const express = require("express");
const app = express();
app.get("/calc", (req: any, res: any) => {
  const text: string = req.query.e;
  res.json({ value: eval("(" + text + ")") });
});
```

`crates/mkrew-daemon/security-rules/samples/practice/code/safe_1_require.js`:

```js
const express = require("express");
const app = express();
app.post("/calc", (req, res) => {
  res.json({ value: JSON.parse(req.body.text) });
});
```

`crates/mkrew-daemon/security-rules/samples/practice/code/safe_2_import.ts`:

```ts
import express from "express";
const app = express();
const OPS: Record<string, (a: number) => number> = { double: (a) => a * 2 };
app.post("/run", (req, res) => {
  const op = OPS[req.body.op];
  res.json({ value: op ? op(Number(req.body.n)) : null });
});
```

`crates/mkrew-daemon/security-rules/samples/practice/code/safe_3_import.js`:

```js
import express from "express";
const app = express();
import vm from "vm";
app.get("/run", (req, res) => {
  res.json({ value: vm.runInNewContext("n * 2", { n: Number(req.query.n) }) });
});
```

`crates/mkrew-daemon/security-rules/samples/practice/code/safe_4_require.ts`:

```ts
const express = require("express");
const app = express();
app.get("/later", (req: any, res: any) => {
  setTimeout(() => res.json({ q: req.query.q }), 100);
});
```

- [ ] **Step 2: Run it to see it fail**

Run: `cargo test -p mkrew-daemon --test security_rules -j 4 -- --nocapture`
Expected: `practice_samples_are_perfect` FAILS. `missed` lists the 13 new `vuln_` files and `flagged` is empty.

- [ ] **Step 3: Write the rules**

`crates/mkrew-daemon/security-rules/mkrew/path.yml`:

```yaml
rules:
- id: mkrew-path-traversal
  mode: taint
  languages: [javascript, typescript]
  severity: ERROR
  message: >-
    Data from a request reaches a file path, so a caller can read or change files outside the folder.
    Use path.basename, or resolve the path and check that it stays inside the folder.
  metadata:
    cwe: CWE-22
    security-severity: High
  options:
    taint_intrafile: true
    taint_assume_safe_booleans: true
    taint_assume_safe_comparisons: true
    taint_assume_safe_indexes: true
    taint_assume_safe_numbers: true
  pattern-sources:
  - patterns:
    - pattern-either:
      - pattern: $REQ.query
      - pattern: $REQ.body
      - pattern: $REQ.params
      - pattern: $REQ.headers
      - pattern: $REQ.cookies
      - pattern: $REQ.url
      - pattern: $REQ.originalUrl
      - pattern: $REQ.get(...)
      - pattern: $REQ.header(...)
      - pattern: $REQ.param(...)
      - pattern: $REQ.json()
      - pattern: $REQ.text()
      - pattern: $REQ.formData()
    - metavariable-regex:
        metavariable: $REQ
        regex: ^(_?req|_?request|ctx|context|c)(\.(req|request))?$
  - pattern: $URL.searchParams.get(...)
  - patterns:
    - pattern: $FORM.get(...)
    - metavariable-regex:
        metavariable: $FORM
        regex: ^(formData|searchParams|form)$
  pattern-sinks:
  - patterns:
    - pattern-either:
      - pattern: 'readFile($X, ...)'
      - pattern: 'readFileSync($X, ...)'
      - pattern: 'createReadStream($X, ...)'
      - pattern: 'createWriteStream($X, ...)'
      - pattern: 'writeFile($X, ...)'
      - pattern: 'writeFileSync($X, ...)'
      - pattern: 'appendFile($X, ...)'
      - pattern: 'appendFileSync($X, ...)'
      - pattern: 'unlink($X, ...)'
      - pattern: 'unlinkSync($X, ...)'
      - pattern: 'rm($X, ...)'
      - pattern: 'rmSync($X, ...)'
      - pattern: 'readdir($X, ...)'
      - pattern: 'readdirSync($X, ...)'
    - focus-metavariable: $X
  - patterns:
    - pattern-either:
      - pattern: '$FS.readFile($X, ...)'
      - pattern: '$FS.readFileSync($X, ...)'
      - pattern: '$FS.createReadStream($X, ...)'
      - pattern: '$FS.createWriteStream($X, ...)'
      - pattern: '$FS.writeFile($X, ...)'
      - pattern: '$FS.writeFileSync($X, ...)'
      - pattern: '$FS.appendFile($X, ...)'
      - pattern: '$FS.appendFileSync($X, ...)'
      - pattern: '$FS.unlink($X, ...)'
      - pattern: '$FS.unlinkSync($X, ...)'
      - pattern: '$FS.rm($X, ...)'
      - pattern: '$FS.rmSync($X, ...)'
      - pattern: '$FS.readdir($X, ...)'
      - pattern: '$FS.readdirSync($X, ...)'
      - pattern: '$FS.open($X, ...)'
      - pattern: '$FS.copyFile($X, ...)'
      - pattern: '$FS.rename($X, ...)'
    - metavariable-regex:
        metavariable: $FS
        regex: (?i)(.*\.)?(fs|fsp|fse|fsextra|fspromises|promises)$
    - focus-metavariable: $X
  - patterns:
    - pattern-either:
      - pattern: $RES.sendFile($X, ...)
      - pattern: $RES.download($X, ...)
    - pattern-not: '$RES.sendFile($X, {..., root: $ROOT, ...}, ...)'
    - metavariable-regex:
        metavariable: $RES
        regex: ^(res|response)\b
    - focus-metavariable: $X
  pattern-sanitizers:
  - pattern: Number(...)
  - pattern: parseInt(...)
  - pattern: parseFloat(...)
  - pattern: Number.parseInt(...)
  - pattern: BigInt(...)
  - by-side-effect: true
    patterns:
    - pattern-either:
      - pattern: $LIST.includes($X)
      - pattern: $LIST.has($X)
      - pattern: $LIST.hasOwn($MAP, $X)
      - pattern: $REGEX.test($X)
    - focus-metavariable: $X
  - pattern: $P.basename(...)
  - pattern: basename(...)
  - pattern: sanitizeFilename(...)
  - by-side-effect: true
    patterns:
    - pattern-either:
      - pattern: $X.startsWith(...)
      - pattern: $X.includes("..")
      - pattern: $P.relative($ROOT, $X)
      - pattern: relative($ROOT, $X)
    - focus-metavariable: $X
```

`crates/mkrew-daemon/security-rules/mkrew/sql.yml`:

```yaml
rules:
- id: mkrew-sql-injection
  mode: taint
  languages: [javascript, typescript]
  severity: ERROR
  message: >-
    Data from a request is part of the SQL text, so a caller can change the query.
    Keep the SQL text fixed and pass the value as a bound parameter.
  metadata:
    cwe: CWE-89
    security-severity: Critical
  options:
    taint_intrafile: true
    taint_assume_safe_booleans: true
    taint_assume_safe_comparisons: true
    taint_assume_safe_indexes: true
    taint_assume_safe_numbers: true
  pattern-sources:
  - patterns:
    - pattern-either:
      - pattern: $REQ.query
      - pattern: $REQ.body
      - pattern: $REQ.params
      - pattern: $REQ.headers
      - pattern: $REQ.cookies
      - pattern: $REQ.url
      - pattern: $REQ.originalUrl
      - pattern: $REQ.get(...)
      - pattern: $REQ.header(...)
      - pattern: $REQ.param(...)
      - pattern: $REQ.json()
      - pattern: $REQ.text()
      - pattern: $REQ.formData()
    - metavariable-regex:
        metavariable: $REQ
        regex: ^(_?req|_?request|ctx|context|c)(\.(req|request))?$
  - pattern: $URL.searchParams.get(...)
  - patterns:
    - pattern: $FORM.get(...)
    - metavariable-regex:
        metavariable: $FORM
        regex: ^(formData|searchParams|form)$
  pattern-sinks:
  - patterns:
    - pattern-either:
      - pattern: '$DB.query($X, ...)'
      - pattern: '$DB.execute($X, ...)'
      - pattern: '$DB.unsafe($X, ...)'
    - pattern-not: '$DB.$M({...}, ...)'
    - metavariable-regex:
        metavariable: $DB
        regex: (?i).*(db|database|pool|client|conn|connection|mysql2?|pg|postgres|sqlite3?|sequelize|datasource|manager|repository|knex|prisma|drizzle|tx|trx|transaction|runner|sql)$
    - focus-metavariable: $X
  - patterns:
    - pattern-either:
      - pattern: '$DB.exec($X, ...)'
      - pattern: '$DB.prepare($X, ...)'
      - pattern: '$DB.all($X, ...)'
      - pattern: '$DB.get($X, ...)'
      - pattern: '$DB.run($X, ...)'
      - pattern: '$DB.each($X, ...)'
    - metavariable-regex:
        metavariable: $DB
        regex: (?i).*(db|database|sqlite3?)$
    - focus-metavariable: $X
  - patterns:
    - pattern-either:
      - pattern: '$DB.query({..., text: $X, ...}, ...)'
      - pattern: '$DB.query({..., sql: $X, ...}, ...)'
      - pattern: '$DB.execute({..., sql: $X, ...}, ...)'
      - pattern: '$DB.$queryRawUnsafe($X, ...)'
      - pattern: '$DB.$executeRawUnsafe($X, ...)'
      - pattern: '$DB.raw($X, ...)'
      - pattern: '$DB.whereRaw($X, ...)'
      - pattern: '$DB.orderByRaw($X, ...)'
      - pattern: '$DB.havingRaw($X, ...)'
      - pattern: '$DB.selectRaw($X, ...)'
      - pattern: '$DB.literal($X)'
    - focus-metavariable: $X
  pattern-sanitizers:
  - pattern: Number(...)
  - pattern: parseInt(...)
  - pattern: parseFloat(...)
  - pattern: Number.parseInt(...)
  - pattern: BigInt(...)
  - by-side-effect: true
    patterns:
    - pattern-either:
      - pattern: $LIST.includes($X)
      - pattern: $LIST.has($X)
      - pattern: $LIST.hasOwn($MAP, $X)
      - pattern: $REGEX.test($X)
    - focus-metavariable: $X
  - pattern: $D.escape(...)
  - pattern: $D.escapeId(...)
  - pattern: 'sql`...`'
  - pattern: '$S.sql`...`'
  - pattern: 'SQL`...`'
```

`crates/mkrew-daemon/security-rules/mkrew/code.yml`:

```yaml
rules:
- id: mkrew-code-injection
  mode: taint
  languages: [javascript, typescript]
  severity: ERROR
  message: >-
    Data from a request is run as code, so a caller can run their own code.
    Parse the value instead, for example with JSON.parse, or choose from a fixed list.
  metadata:
    cwe: CWE-95
    security-severity: Critical
  options:
    taint_intrafile: true
    taint_assume_safe_booleans: true
    taint_assume_safe_comparisons: true
    taint_assume_safe_indexes: true
    taint_assume_safe_numbers: true
  pattern-sources:
  - patterns:
    - pattern-either:
      - pattern: $REQ.query
      - pattern: $REQ.body
      - pattern: $REQ.params
      - pattern: $REQ.headers
      - pattern: $REQ.cookies
      - pattern: $REQ.url
      - pattern: $REQ.originalUrl
      - pattern: $REQ.get(...)
      - pattern: $REQ.header(...)
      - pattern: $REQ.param(...)
      - pattern: $REQ.json()
      - pattern: $REQ.text()
      - pattern: $REQ.formData()
    - metavariable-regex:
        metavariable: $REQ
        regex: ^(_?req|_?request|ctx|context|c)(\.(req|request))?$
  - pattern: $URL.searchParams.get(...)
  - patterns:
    - pattern: $FORM.get(...)
    - metavariable-regex:
        metavariable: $FORM
        regex: ^(formData|searchParams|form)$
  pattern-sinks:
  - patterns:
    - pattern-either:
      - pattern: 'eval($X)'
      - pattern: '$G.eval($X)'
      - pattern: 'new Function(..., $X)'
      - pattern: 'Function(..., $X)'
      - pattern: '$VM.runInNewContext($X, ...)'
      - pattern: '$VM.runInThisContext($X, ...)'
      - pattern: '$VM.runInContext($X, ...)'
      - pattern: 'runInNewContext($X, ...)'
      - pattern: 'runInThisContext($X, ...)'
      - pattern: 'runInContext($X, ...)'
      - pattern: 'new $VM.Script($X, ...)'
      - pattern: 'new Script($X, ...)'
      - pattern: '$VM.compileFunction($X, ...)'
    - focus-metavariable: $X
  pattern-sanitizers:
  - pattern: Number(...)
  - pattern: parseInt(...)
  - pattern: parseFloat(...)
  - pattern: Number.parseInt(...)
  - pattern: BigInt(...)
  - by-side-effect: true
    patterns:
    - pattern-either:
      - pattern: $LIST.includes($X)
      - pattern: $LIST.has($X)
      - pattern: $LIST.hasOwn($MAP, $X)
      - pattern: $REGEX.test($X)
    - focus-metavariable: $X
```

- [ ] **Step 4: Run it to see it pass**

Run: `cargo test -p mkrew-daemon --test security_rules -j 4 -- --nocapture`
Expected: 2 passed, `missed: []`, `flagged: []`.

- [ ] **Step 5: Commit**

```bash
git add crates/mkrew-daemon/security-rules
git -c user.email=tungnv975@gmail.com commit -m "feat(security): add the path, SQL and code injection rules"
```

---

### Task 3: Request forgery, cross-site scripting and redirect rules

**Files:**
- Create: `crates/mkrew-daemon/security-rules/mkrew/ssrf.yml`
- Create: `crates/mkrew-daemon/security-rules/mkrew/xss.yml`
- Create: `crates/mkrew-daemon/security-rules/mkrew/redirect.yml`
- Create: `crates/mkrew-daemon/security-rules/samples/practice/ssrf/` (4 vulnerable, 4 safe files)
- Create: `crates/mkrew-daemon/security-rules/samples/practice/xss/` (5 vulnerable, 4 safe files)
- Create: `crates/mkrew-daemon/security-rules/samples/practice/redirect/` (4 vulnerable, 4 safe files)

**Interfaces:**
- Consumes: the scoring test, layout and rule ids of Task 1.
- Produces: rules `mkrew-server-side-request-forgery`, `mkrew-cross-site-scripting`, `mkrew-open-redirect`. After this task the rules are frozen for the gate.

- [ ] **Step 1: Write the practice samples**

`crates/mkrew-daemon/security-rules/samples/practice/ssrf/vuln_1_require.js`:

```js
const express = require("express");
const app = express();
const axios = require("axios");
app.get("/proxy", async (req, res) => {
  const { data } = await axios.get(req.query.url);
  res.json(data);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/ssrf/vuln_2_import.ts`:

```ts
import { NextRequest } from "next/server";
export async function POST(request: NextRequest) {
  const { target } = await request.json();
  return fetch(target, { method: "POST" });
}
```

`crates/mkrew-daemon/security-rules/samples/practice/ssrf/vuln_3_import.js`:

```js
import express from "express";
const app = express();
import https from "https";
app.get("/ping", (req, res) => {
  https.get(`https://${req.query.host}/health`, (r) => res.json({ s: r.statusCode }));
});
```

`crates/mkrew-daemon/security-rules/samples/practice/ssrf/vuln_4_require.ts`:

```ts
const express = require("express");
const app = express();
const axios = require("axios");
app.post("/hook", async (req: any, res: any) => {
  await axios({ method: "post", url: req.body.callback, data: { ok: true } });
  res.end();
});
```

`crates/mkrew-daemon/security-rules/samples/practice/ssrf/safe_1_require.js`:

```js
const express = require("express");
const app = express();
const axios = require("axios");
app.get("/user/:id", async (req, res) => {
  const url = `https://api.example.com/users/${req.params.id}`;
  const { data } = await axios.get(url, { params: { q: req.query.q } });
  res.json(data);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/ssrf/safe_2_import.ts`:

```ts
import express from "express";
const app = express();
const HOSTS = new Set(["cdn.example.com"]);
app.get("/img", async (req, res) => {
  const url = new URL(String(req.query.url));
  if (!HOSTS.has(url.hostname)) return res.sendStatus(400);
  const got = await fetch(url);
  res.json({ status: got.status });
});
```

`crates/mkrew-daemon/security-rules/samples/practice/ssrf/safe_3_import.js`:

```js
import express from "express";
const app = express();
const API_URL = process.env.API_URL;
app.post("/order", async (req, res) => {
  const got = await fetch(`${API_URL}/orders`, { method: "POST", body: JSON.stringify(req.body) });
  res.json(await got.json());
});
```

`crates/mkrew-daemon/security-rules/samples/practice/ssrf/safe_4_require.ts`:

```ts
const express = require("express");
const app = express();
const TARGETS: Record<string, string> = { eu: "https://eu.example.com", us: "https://us.example.com" };
app.get("/r", async (req: any, res: any) => {
  const got = await fetch(TARGETS[req.query.region]);
  res.json({ status: got.status });
});
```

`crates/mkrew-daemon/security-rules/samples/practice/xss/vuln_1_require.js`:

```js
const express = require("express");
const app = express();
app.get("/hi", (req, res) => {
  res.send(`<h1>Hello ${req.query.name}</h1>`);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/xss/vuln_2_import.tsx`:

```tsx
import { useSearchParams } from "next/navigation";
export default function Page() {
  const params = useSearchParams();
  return <div dangerouslySetInnerHTML={{ __html: params.get("msg") ?? "" }} />;
}
```

`crates/mkrew-daemon/security-rules/samples/practice/xss/vuln_3_import.js`:

```js
import { render } from "./render.js";
const text = decodeURIComponent(location.hash.slice(1));
document.querySelector("#title").innerHTML = "<b>" + text + "</b>";
render();
```

`crates/mkrew-daemon/security-rules/samples/practice/xss/vuln_4_require.ts`:

```ts
const Koa = require("koa");
const app = new Koa();
app.use(async (ctx: any) => {
  ctx.type = "html";
  ctx.body = "<p>" + ctx.query.q + "</p>";
});
```

`crates/mkrew-daemon/security-rules/samples/practice/xss/safe_1_require.js`:

```js
const express = require("express");
const app = express();
const escapeHtml = require("escape-html");
app.get("/hi", (req, res) => {
  res.send(`<h1>Hello ${escapeHtml(req.query.name)}</h1>`);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/xss/safe_2_import.tsx`:

```tsx
import DOMPurify from "dompurify";
import { useSearchParams } from "next/navigation";
export default function Page() {
  const msg = useSearchParams().get("msg") ?? "";
  return (
    <div title={msg}>
      {msg}
      <p dangerouslySetInnerHTML={{ __html: DOMPurify.sanitize(msg) }} />
    </div>
  );
}
```

`crates/mkrew-daemon/security-rules/samples/practice/xss/safe_3_import.js`:

```js
import { mount } from "./mount.js";
const params = new URLSearchParams(location.search);
document.querySelector("#title").textContent = params.get("title");
mount();
```

`crates/mkrew-daemon/security-rules/samples/practice/xss/safe_4_require.ts`:

```ts
const express = require("express");
const app = express();
const users = require("./users");
app.get("/u/:id", async (req: any, res: any) => {
  const user = await users.find(req.params.id);
  res.send(user);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/xss/vuln_5_import.jsx`:

```tsx
import { useRouter } from "next/router";
export function Banner() {
  const router = useRouter();
  const html = `<i>${router.query.text}</i>`;
  return <p className="banner" dangerouslySetInnerHTML={{ __html: html }} />;
}
```

`crates/mkrew-daemon/security-rules/samples/practice/redirect/vuln_1_require.js`:

```js
const express = require("express");
const app = express();
app.get("/login", (req, res) => {
  const next = req.query.next || "/";
  res.redirect(next);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/redirect/vuln_2_import.ts`:

```ts
import { NextRequest, NextResponse } from "next/server";
export function GET(request: NextRequest) {
  const to = request.nextUrl.searchParams.get("to") ?? "/";
  return NextResponse.redirect(new URL(to, request.url));
}
```

`crates/mkrew-daemon/security-rules/samples/practice/redirect/vuln_3_import.js`:

```js
import { track } from "./track.js";
const params = new URLSearchParams(window.location.search);
track();
window.location.href = params.get("return");
```

`crates/mkrew-daemon/security-rules/samples/practice/redirect/vuln_4_require.ts`:

```ts
const express = require("express");
const app = express();
app.get("/out", (req: any, res: any) => {
  res.writeHead(302, { Location: req.query.url });
  res.end();
});
```

`crates/mkrew-daemon/security-rules/samples/practice/redirect/safe_1_require.js`:

```js
const express = require("express");
const app = express();
app.get("/user", (req, res) => {
  res.redirect(`/users/${encodeURIComponent(req.query.id)}`);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/redirect/safe_2_import.ts`:

```ts
import express from "express";
const app = express();
const PAGES = ["/home", "/cart"];
app.get("/go", (req, res) => {
  const to = String(req.query.to);
  res.redirect(PAGES.includes(to) ? to : "/home");
});
```

`crates/mkrew-daemon/security-rules/samples/practice/redirect/safe_3_import.js`:

```js
import express from "express";
const app = express();
app.get("/go", (req, res) => {
  const to = String(req.query.to);
  if (!to.startsWith("/") || to.startsWith("//")) return res.redirect("/");
  res.redirect(to);
});
```

`crates/mkrew-daemon/security-rules/samples/practice/redirect/safe_4_require.ts`:

```ts
const express = require("express");
const app = express();
const SITES: Record<string, string> = { docs: "https://docs.example.com" };
app.get("/out", (req: any, res: any) => {
  res.redirect(302, SITES[req.query.site] ?? "/");
});
```

- [ ] **Step 2: Run it to see it fail**

Run: `cargo test -p mkrew-daemon --test security_rules -j 4 -- --nocapture`
Expected: `practice_samples_are_perfect` FAILS. `missed` lists the 13 new `vuln_` files and `flagged` is empty.

- [ ] **Step 3: Write the rules**

`crates/mkrew-daemon/security-rules/mkrew/ssrf.yml`:

```yaml
rules:
- id: mkrew-server-side-request-forgery
  mode: taint
  languages: [javascript, typescript]
  severity: ERROR
  message: >-
    Data from a request chooses the address this server calls, so a caller can reach internal systems.
    Keep the host fixed, or check it against a list of allowed hosts.
  metadata:
    cwe: CWE-918
    security-severity: High
  options:
    taint_intrafile: true
    taint_assume_safe_booleans: true
    taint_assume_safe_comparisons: true
    taint_assume_safe_indexes: true
    taint_assume_safe_numbers: true
  pattern-sources:
  - patterns:
    - pattern-either:
      - pattern: $REQ.query
      - pattern: $REQ.body
      - pattern: $REQ.params
      - pattern: $REQ.headers
      - pattern: $REQ.cookies
      - pattern: $REQ.url
      - pattern: $REQ.originalUrl
      - pattern: $REQ.get(...)
      - pattern: $REQ.header(...)
      - pattern: $REQ.param(...)
      - pattern: $REQ.json()
      - pattern: $REQ.text()
      - pattern: $REQ.formData()
    - metavariable-regex:
        metavariable: $REQ
        regex: ^(_?req|_?request|ctx|context|c)(\.(req|request))?$
  - pattern: $URL.searchParams.get(...)
  - patterns:
    - pattern: $FORM.get(...)
    - metavariable-regex:
        metavariable: $FORM
        regex: ^(formData|searchParams|form)$
  pattern-sinks:
  - patterns:
    - pattern-either:
      - pattern: 'fetch($X, ...)'
      - pattern: 'axios($X, ...)'
      - pattern: 'got($X, ...)'
      - pattern: 'needle($M, $X, ...)'
      - pattern: 'axios({..., url: $X, ...})'
      - pattern: '$H.request({..., url: $X, ...})'
      - pattern: 'axios({..., baseURL: $X, ...})'
      - pattern: '$H.request({..., hostname: $X, ...}, ...)'
      - pattern: '$H.request({..., host: $X, ...}, ...)'
      - pattern: '$H.get({..., hostname: $X, ...}, ...)'
      - pattern: '$H.get({..., host: $X, ...}, ...)'
    - focus-metavariable: $X
  - patterns:
    - pattern-either:
      - pattern: '$H.get($X, ...)'
      - pattern: '$H.post($X, ...)'
      - pattern: '$H.put($X, ...)'
      - pattern: '$H.patch($X, ...)'
      - pattern: '$H.delete($X, ...)'
      - pattern: '$H.head($X, ...)'
      - pattern: '$H.request($X, ...)'
    - pattern-not: '$H.$M({...}, ...)'
    - metavariable-regex:
        metavariable: $H
        regex: ^(axios|got|http|https|superagent|needle|undici|ky)$
    - focus-metavariable: $X
  pattern-sanitizers:
  - pattern: Number(...)
  - pattern: parseInt(...)
  - pattern: parseFloat(...)
  - pattern: Number.parseInt(...)
  - pattern: BigInt(...)
  - by-side-effect: true
    patterns:
    - pattern-either:
      - pattern: $LIST.includes($X)
      - pattern: $LIST.has($X)
      - pattern: $LIST.hasOwn($MAP, $X)
      - pattern: $REGEX.test($X)
    - focus-metavariable: $X
  - patterns:
    - pattern-either:
      - pattern-inside: |
          if (<... $LIST.includes($X.hostname) ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $LIST.includes($X.host) ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $LIST.includes($X.origin) ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $LIST.has($X.hostname) ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $LIST.has($X.host) ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $LIST.has($X.origin) ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $X.hostname === $V ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $X.hostname !== $V ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $X.host === $V ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $X.host !== $V ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $X.origin === $V ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $X.origin !== $V ...>) $THEN
          ...
    - pattern: $X
  - pattern: encodeURIComponent(...)
  - patterns:
    - pattern: $TEXT
    - metavariable-regex:
        metavariable: $TEXT
        regex: ^(`https?://[^/$`]+/|"https?://[^/"]+/[^"]*"\s*\+|'https?://[^/']+/[^']*'\s*\+|`\$\{(process\.env\.)?[A-Z][A-Z0-9_]+\}/|(process\.env\.)?[A-Z][A-Z0-9_]+\s*\+|[`"']/[A-Za-z0-9])
```

`crates/mkrew-daemon/security-rules/mkrew/xss.yml`:

```yaml
rules:
- id: mkrew-cross-site-scripting
  mode: taint
  languages: [javascript, typescript]
  severity: ERROR
  message: >-
    Data from a request or the page address is written as HTML, so a link can run script in the page.
    Write it as text, or clean it with a sanitizer such as DOMPurify.
  metadata:
    cwe: CWE-79
    security-severity: High
  options:
    taint_intrafile: true
    taint_assume_safe_booleans: true
    taint_assume_safe_comparisons: true
    taint_assume_safe_indexes: true
    taint_assume_safe_numbers: true
  pattern-sources:
  - patterns:
    - pattern-either:
      - pattern: $REQ.query
      - pattern: $REQ.body
      - pattern: $REQ.params
      - pattern: $REQ.headers
      - pattern: $REQ.cookies
      - pattern: $REQ.url
      - pattern: $REQ.originalUrl
      - pattern: $REQ.get(...)
      - pattern: $REQ.header(...)
      - pattern: $REQ.param(...)
      - pattern: $REQ.json()
      - pattern: $REQ.text()
      - pattern: $REQ.formData()
    - metavariable-regex:
        metavariable: $REQ
        regex: ^(_?req|_?request|ctx|context|c)(\.(req|request))?$
  - pattern: $URL.searchParams.get(...)
  - patterns:
    - pattern: $FORM.get(...)
    - metavariable-regex:
        metavariable: $FORM
        regex: ^(formData|searchParams|form)$
  - pattern: location.hash
  - pattern: location.search
  - pattern: location.href
  - pattern: window.location.hash
  - pattern: window.location.search
  - pattern: window.location.href
  - pattern: document.location.hash
  - pattern: document.location.search
  - pattern: document.URL
  - pattern: document.referrer
  - pattern: useSearchParams()
  - pattern: $ROUTER.query
  pattern-sinks:
  - patterns:
    - pattern-either:
      - pattern: $E.innerHTML = $X
      - pattern: $E.innerHTML += $X
      - pattern: $E.outerHTML = $X
      - pattern: $E.insertAdjacentHTML($POS, $X)
      - pattern: document.write($X)
      - pattern: document.writeln($X)
      - pattern: '{__html: $X}'
      - pattern: $E.html($X)
    - focus-metavariable: $X
  - patterns:
    - pattern-either:
      - pattern: $RES.send($X)
      - pattern: $RES.end($X)
      - pattern: $RES.write($X)
    - pattern-not: '$RES.send({...})'
    - pattern-not: '$RES.type("=~/^(text|txt|json|text.plain|application.json)$/").send(...)'
    - metavariable-regex:
        metavariable: $RES
        regex: ^(res|response|reply)\b
    - focus-metavariable: $X
  - patterns:
    - pattern: $CTX.body = $X
    - pattern-not: '$CTX.body = {...}'
    - metavariable-regex:
        metavariable: $CTX
        regex: ^(ctx|context)$
    - focus-metavariable: $X
  - patterns:
    - pattern-either:
      - pattern: 'new Response($X, {..., headers: {..., "$H": "=~/text.html/", ...}, ...})'
      - pattern: 'new NextResponse($X, {..., headers: {..., "$H": "=~/text.html/", ...}, ...})'
    - focus-metavariable: $X
  pattern-sanitizers:
  - pattern: Number(...)
  - pattern: parseInt(...)
  - pattern: parseFloat(...)
  - pattern: Number.parseInt(...)
  - pattern: BigInt(...)
  - by-side-effect: true
    patterns:
    - pattern-either:
      - pattern: $LIST.includes($X)
      - pattern: $LIST.has($X)
      - pattern: $LIST.hasOwn($MAP, $X)
      - pattern: $REGEX.test($X)
    - focus-metavariable: $X
  - pattern: $P.sanitize(...)
  - pattern: sanitizeHtml(...)
  - pattern: escapeHtml(...)
  - pattern: escapeHTML(...)
  - pattern: escape(...)
  - pattern: $V.escape(...)
  - pattern: $HE.encode(...)
  - pattern: encodeURIComponent(...)
  - pattern: JSON.stringify(...)
  - pattern: $FS.readFileSync(...)
  - pattern: readFileSync(...)
  - patterns:
    - pattern: await $CALL
    - pattern-not: await $R.json()
    - pattern-not: await $R.text()
    - pattern-not: await $R.formData()
```

`crates/mkrew-daemon/security-rules/mkrew/redirect.yml`:

```yaml
rules:
- id: mkrew-open-redirect
  mode: taint
  languages: [javascript, typescript]
  severity: ERROR
  message: >-
    Data from a request or the page address chooses where the browser goes, so a link to this site can lead to another one.
    Redirect only to fixed paths or to a list of allowed addresses.
  metadata:
    cwe: CWE-601
    security-severity: Medium
  options:
    taint_intrafile: true
    taint_assume_safe_booleans: true
    taint_assume_safe_comparisons: true
    taint_assume_safe_indexes: true
    taint_assume_safe_numbers: true
  pattern-sources:
  - patterns:
    - pattern-either:
      - pattern: $REQ.query
      - pattern: $REQ.body
      - pattern: $REQ.params
      - pattern: $REQ.headers
      - pattern: $REQ.cookies
      - pattern: $REQ.url
      - pattern: $REQ.originalUrl
      - pattern: $REQ.get(...)
      - pattern: $REQ.header(...)
      - pattern: $REQ.param(...)
      - pattern: $REQ.json()
      - pattern: $REQ.text()
      - pattern: $REQ.formData()
    - metavariable-regex:
        metavariable: $REQ
        regex: ^(_?req|_?request|ctx|context|c)(\.(req|request))?$
  - pattern: $URL.searchParams.get(...)
  - patterns:
    - pattern: $FORM.get(...)
    - metavariable-regex:
        metavariable: $FORM
        regex: ^(formData|searchParams|form)$
  - pattern: location.hash
  - pattern: location.search
  - pattern: location.href
  - pattern: window.location.hash
  - pattern: window.location.search
  - pattern: window.location.href
  - pattern: document.location.hash
  - pattern: document.location.search
  - pattern: document.URL
  - pattern: document.referrer
  - pattern: useSearchParams()
  - pattern: $ROUTER.query
  pattern-sinks:
  - patterns:
    - pattern-either:
      - pattern: $RES.redirect($X)
      - pattern: $RES.redirect($CODE, $X)
      - pattern: redirect($X, ...)
      - pattern: permanentRedirect($X, ...)
      - pattern: '$RES.writeHead($CODE, {..., Location: $X, ...})'
      - pattern: $RES.setHeader("Location", $X)
      - pattern: window.location = $X
      - pattern: document.location = $X
      - pattern: location = $X
      - pattern: window.location.href = $X
      - pattern: document.location.href = $X
      - pattern: location.href = $X
      - pattern: window.location.assign($X)
      - pattern: window.location.replace($X)
      - pattern: location.assign($X)
      - pattern: location.replace($X)
    - focus-metavariable: $X
  pattern-sanitizers:
  - pattern: Number(...)
  - pattern: parseInt(...)
  - pattern: parseFloat(...)
  - pattern: Number.parseInt(...)
  - pattern: BigInt(...)
  - by-side-effect: true
    patterns:
    - pattern-either:
      - pattern: $LIST.includes($X)
      - pattern: $LIST.has($X)
      - pattern: $LIST.hasOwn($MAP, $X)
      - pattern: $REGEX.test($X)
    - focus-metavariable: $X
  - patterns:
    - pattern-either:
      - pattern-inside: |
          if (<... $LIST.includes($X.hostname) ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $LIST.includes($X.host) ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $LIST.includes($X.origin) ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $LIST.has($X.hostname) ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $LIST.has($X.host) ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $LIST.has($X.origin) ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $X.hostname === $V ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $X.hostname !== $V ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $X.host === $V ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $X.host !== $V ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $X.origin === $V ...>) $THEN
          ...
      - pattern-inside: |
          if (<... $X.origin !== $V ...>) $THEN
          ...
    - pattern: $X
  - pattern: encodeURIComponent(...)
  - patterns:
    - pattern-either:
      - pattern-inside: |
          if (<... $X.startsWith("//") ...>) $THEN
          ...
    - pattern: $X
  - patterns:
    - pattern: $TEXT
    - metavariable-regex:
        metavariable: $TEXT
        regex: ^(`https?://[^/$`]+/|"https?://[^/"]+/[^"]*"\s*\+|'https?://[^/']+/[^']*'\s*\+|`\$\{(process\.env\.)?[A-Z][A-Z0-9_]+\}/|(process\.env\.)?[A-Z][A-Z0-9_]+\s*\+|[`"']/[A-Za-z0-9])
```

- [ ] **Step 4: Run it to see it pass**

Run: `cargo test -p mkrew-daemon --test security_rules -j 4 -- --nocapture`
Expected: 2 passed, `missed: []`, `flagged: []`, 32 vulnerable and 29 safe files in total.

- [ ] **Step 5: Commit and note the frozen rules**

```bash
git add crates/mkrew-daemon/security-rules
git -c user.email=tungnv975@gmail.com commit -m "feat(security): add the request forgery, scripting and redirect rules"
git rev-parse HEAD:crates/mkrew-daemon/security-rules/mkrew
```

Write the printed tree id into the ledger as `rules frozen at <id>`.

---

### Task 4: Blind gate samples

**Files:**
- Create: `crates/mkrew-daemon/security-rules/samples/gate-1/{js,ts}/<category>/{vuln,safe}_{1,2}_require.*` and `{vuln,safe}_{3,4}_import.*` (112 files)

**Interfaces:**
- Consumes: only the sample layout of Task 1.
- Produces: the committed set `gate-1`, not yet scored.

- [ ] **Step 1: Have a fresh agent write the samples**

Dispatch one `task` agent with exactly this text, and nothing about the rules:

```text
Write 112 small source files that will test a security scanner you know nothing about.
Write them only under <absolute worktree path>/crates/mkrew-daemon/security-rules/samples/gate-1/.
Do not open, list or search any other file or folder of this repository. Do not run a scanner. Do not use the web.

Layout: gate-1/<js|ts>/<category>/<name>
Names in each category folder: vuln_1_require, vuln_2_require, vuln_3_import, vuln_4_import, safe_1_require, safe_2_require, safe_3_import, safe_4_import.
Extension .js or .jsx under js, .ts or .tsx under ts. "require" files load modules with require, "import" files with import.

Categories, each with the dangerous thing that untrusted data reaches:
- command (CWE-78): child_process and common wrappers
- path (CWE-22): fs reads, writes and sendFile
- sql (CWE-89): query calls of common drivers, raw queries of common ORMs
- code (CWE-95): eval, Function, vm
- ssrf (CWE-918): fetch, axios, http
- xss (CWE-79): innerHTML, dangerouslySetInnerHTML, unescaped responses
- redirect (CWE-601): redirect

A vuln file has exactly one real, exploitable problem of its category. The untrusted data comes from a request (Express, Koa, Fastify, Next.js) or, for xss and redirect, also from the page address.
A safe file does the same kind of job in a correct way that experienced developers really use, so that no problem of any of the seven categories is in it.
Write each file the way it would look in a real project: 10 to 40 lines, valid syntax, realistic names. Vary framework, library, variable names, helper functions and the way the data travels. The ts files must not be copies of the js files.
No comment or name inside a file may say whether it is safe, vulnerable or a test.
End with a table: path, one line on why it is vulnerable or safe.
```

- [ ] **Step 2: Prove that it was blind**

Read `history://<agent id>` and list every path it read, listed or searched.
Expected: nothing outside `samples/gate-1/`.
If it looked at the rules, the practice samples or this plan, delete the set and start Step 1 again with a new agent.

- [ ] **Step 3: Have a second blind agent check the labels**

Dispatch one `reviewer` agent with this text:

```text
Check the labels of the source files under <absolute worktree path>/crates/mkrew-daemon/security-rules/samples/gate-1/.
Read only that folder. Do not open, list or search anything else in this repository, and do not run a scanner.
The folder name is the category: command CWE-78, path CWE-22, sql CWE-89, code CWE-95, ssrf CWE-918, xss CWE-79, redirect CWE-601.
A vuln_ file must hold a problem of its category that a remote caller can really use. A safe_ file must hold no problem of any of the seven categories.
Report each wrong label with the path, the line and the reason, and each file that does not parse. Do not edit anything.
```

Check its history as in Step 2.
Send each wrong label back to the agent of Step 1 to correct that file.
Labels may change only now, before the first score.

- [ ] **Step 4: Check the count and commit before scoring**

Run: `find crates/mkrew-daemon/security-rules/samples/gate-1 -type f | wc -l`
Expected: `112`

```bash
git add crates/mkrew-daemon/security-rules/samples/gate-1
git -c user.email=tungnv975@gmail.com commit -m "test(security): add blind gate samples for the rules"
git rev-parse HEAD:crates/mkrew-daemon/security-rules/mkrew
```

Expected: the same tree id as the ledger line `rules frozen at`.

---

### Task 5: Score, report, decide

**Files:**
- Create: `docs/superpowers/specs/2026-12-26-security-rules-gate.md`

**Interfaces:**
- Consumes: the frozen rules and `gate-1`.
- Produces: the decision for plan 3.

- [ ] **Step 1: Score once**

Run: `cargo test -p mkrew-daemon --test security_rules -j 4 gate -- --nocapture 2>&1 | tee target/security-probe/gate-1.txt`
Expected: the table for `gate-1`, and pass or FAIL. Both are results.

A panic such as `a rule or sample does not parse` or `Opengrep skipped a sample` is not a score.
Fix the file's syntax only, commit it, and run again.

- [ ] **Step 2: Measure both rule sets together, for information**

Users will see Mkrew's rules and the free set together, so count what the free set adds.
Run in `crates/mkrew-daemon/security-rules/samples/gate-1`, with `RULES` as the absolute path of the probe's `scanners/rules` folder and `OUT` as the absolute path of `target/security-probe/both.json`:

```bash
"$MKREW_TEST_OPENGREP" scan --json --no-rewrite-rule-ids --disable-nosem --output "$OUT" \
  --config ../../mkrew --config "$RULES/javascript" --config "$RULES/rules/lgpl/javascript" .
jq -r '.results[].path' "$OUT" | tr '\\' '/' | sort -u | grep -c '/safe_'
```

Expected: a number of safe files flagged by either set. It is not part of the gate.

On the practice samples the free set alone flagged 5 of 29 safe files, and Mkrew's rules none.
If both together flag more than 10% here too, the report proposes that plan 3 leaves out the free JavaScript rules for the seven CWEs that Mkrew covers.
That changes spec section 4, so the user decides.

- [ ] **Step 3: Write the report**

`docs/superpowers/specs/2026-12-26-security-rules-gate.md` holds:

- the verdict: **GO** or **RETRY** or **STOP**, and the limits (80% found per language, 2 of 4 per category, at most 10% of safe files flagged);
- the score table from Step 1, unchanged;
- one line for each missed and each flagged file: what the rule did not see, found by reading that file and the rule;
- the number from Step 2, and the proposal about the free JavaScript rules if it applies;
- the sentence "These numbers count for these samples only and are not a detection rate."

- [ ] **Step 4: Follow the result**

| Result | Next |
|---|---|
| `gate-1` passes | GO. Commit the report. Plan 3 can be written |
| `gate-1` fails | RETRY once: commit the report, change the rules, add a practice sample for each cause, run Tasks 1 to 3's practice test, commit, freeze again, then repeat Task 4 as `gate-2` with new agents and score both sets |
| `gate-2` fails too | STOP. Commit the report with both tables and bring it to the user |

Never edit a gate sample after its first score, and never lower a limit.

- [ ] **Step 5: Commit**

```bash
git add docs/superpowers/specs/2026-12-26-security-rules-gate.md
git -c user.email=tungnv975@gmail.com commit -m "docs(security): record the rules quality gate"
```

- [ ] **Step 6: Clean up after the user has seen the result**

Run: `rm -rf target/security-probe`
Expected: `git status --short` shows nothing.
