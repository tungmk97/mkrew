# Security scan, plan 1 of 3: scanner probe - Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Prove on Windows that the three scanners and the chosen rules are good enough to build the Security tab on, and record their real output formats.

**Architecture:** One throwaway Python script downloads the pinned scanners, builds a small sample repo with known problems, runs each scanner with and without the repo's own ignore settings, and writes a report with pass or fail per check.
No product code changes.

**Tech Stack:** Python 3.12 (standard library only), Git, Opengrep 2.2.0, OSV-Scanner 2.8.1, Gitleaks 8.30.1.

**Spec:** `docs/superpowers/specs/2026-12-26-security-scan-design.md`, section 14.

## The three plans

| Plan | Delivers | Written |
|---|---|---|
| 1. Probe | This plan: evidence and a go or stop decision | Now |
| 2. Engine | Protocol, `mkrew-core::security`, store, daemon, `mk security`; tested with a fake scanner | After the gate in Task 3 |
| 3. UI | Security tab, Finding pane, verify and fix actions, docs, screenshots | After plan 2 fixes the protocol |

Plans 2 and 3 are not written yet on purpose.
Their parsers, flags and version logic depend on the output this probe records, and spec section 14 says to stop if the rules find too little.

## Global Constraints

- Everything the script writes stays in `target/security-probe/`, which Git ignores. The only committed file is the report.
- The script is throwaway. Do not copy it into the product.
- Nothing is installed on the machine, and no admin rights are used.
- Downloads are checked against the SHA-256 values in the script before they run. A mismatch stops the probe.
- Sample tokens are random and made at run time. Never put a token-shaped string in this repo.
- Real projects: print only counts and times, never code, paths or matches. Scan only folders the user named.
- Commit with email `tungnv975@gmail.com`, only the files of the task, no push, no co-author line.
- No em dash in docs; one sentence per line.

## Review Focus

- A folder name with spaces and Vietnamese letters: every scanner must start from it and scan it. [Task 2: the whole probe lives in `thử nghiệm có dấu`]
- A repo that tries to hide findings with its own config: the override must bring every finding back. [Task 2: a control run first proves that the hiding works]
- No network: source and secret scans must still finish. [Task 2: both run behind a dead proxy]
- A secret in the scanner's output: no sample token may appear in a report or log. [Task 2: `secret not in output`]
- Safe code that looks unsafe: the rules must not flag most of it. [Task 2: `safe_*` samples]

---

### Task 1: Download and check the scanners

**Files:**
- Create: `target/security-probe/probe.py` (ignored by Git)

**Interfaces:**
- Produces: `install() -> dict[str, Path]` with keys `opengrep`, `osv`, `gitleaks`, and `rules`; `check(name, ok, detail, gate=True)`; `run(cmd, cwd, env=None) -> Run`. Task 2 adds to the same file.

- [ ] **Step 1: Check the room on the disk**

Run: `df -h /c`
Expected: at least 5 GB free.
With less, stop and tell the user.

- [ ] **Step 2: Write the first half of the script**

Create `target/security-probe/probe.py`:

```python
"""Throwaway probe for docs/superpowers/plans/2026-12-26-security-scan-1-probe.md."""

import argparse
import hashlib
import json
import os
import random
import shutil
import string
import subprocess
import sys
import time
import urllib.request
import zipfile
from dataclasses import dataclass
from pathlib import Path
from urllib.parse import unquote

ROOT = Path(__file__).resolve().parent
WORK = ROOT / "thử nghiệm có dấu"
TOOLS = WORK / "scanners"
OUT = WORK / "out"

GITHUB = "https://github.com"
DOWNLOADS = {
    "opengrep": (
        f"{GITHUB}/opengrep/opengrep/releases/download/v2.2.0/opengrep_windows_x86.zip",
        "2e48572b683226f2ee4aa76dfc00e58118499e133a595c8bd2dd86c7aeac940c",
        "opengrep.exe",
    ),
    "osv": (
        f"{GITHUB}/google/osv-scanner/releases/download/v2.8.1/osv-scanner_windows_amd64.exe",
        "aa70d283726977941ff7a0f227601f763b359b68d81f24e8514e7fe7b90809af",
        "osv-scanner_windows_amd64.exe",
    ),
    "gitleaks": (
        f"{GITHUB}/gitleaks/gitleaks/releases/download/v8.30.1/gitleaks_8.30.1_windows_x64.zip",
        "d29144deff3a68aa93ced33dddf84b7fdc26070add4aa0f4513094c8332afc4e",
        "gitleaks.exe",
    ),
}
RULES_REPO = f"{GITHUB}/qodana/opengrep-sast-rules"
RULES_COMMIT = "ef50bd41b9200455901676fa816c9597e5b3b3a0"

RESULTS = []


@dataclass
class Run:
    code: int
    text: str
    seconds: float


def check(name, ok, detail="", gate=True):
    """Records one line of the report. gate=False is a measurement, not a condition."""
    RESULTS.append({"name": name, "ok": bool(ok), "detail": str(detail), "gate": gate})
    state = ("PASS" if ok else "FAIL") if gate else "INFO"
    print(f"{state}  {name}  {detail}")


def run(cmd, cwd, env=None):
    start = time.monotonic()
    done = subprocess.run(
        [str(part) for part in cmd],
        cwd=cwd,
        env={**os.environ, **(env or {})},
        capture_output=True,
        timeout=600,
    )
    text = (done.stdout + done.stderr).decode("utf-8", "replace")
    return Run(done.returncode, text, time.monotonic() - start)


def git(cwd, *args):
    done = run(["git", *args], cwd)
    if done.code != 0:
        sys.exit(f"git {args[0]} failed: {done.text}")


def install():
    paths = {}
    for name, (url, sha256, exe) in DOWNLOADS.items():
        folder = TOOLS / name
        folder.mkdir(parents=True, exist_ok=True)
        file = folder / url.rsplit("/", 1)[1]
        if not file.exists():
            part = file.with_name(file.name + ".part")
            with urllib.request.urlopen(url, timeout=60) as source, open(part, "wb") as target:
                shutil.copyfileobj(source, target)
            part.replace(file)
        with open(file, "rb") as data:
            actual = hashlib.file_digest(data, "sha256").hexdigest()
        if actual != sha256:
            file.unlink()
            sys.exit(f"{name}: wrong SHA-256 {actual}")
        check(f"{name}: download matches its hash", True, f"{file.stat().st_size / 1e6:.0f} MB")
        if file.suffix == ".zip":
            with zipfile.ZipFile(file) as archive:
                archive.extractall(folder)
        paths[name] = next(folder.rglob(exe))
        version = run([paths[name], "version" if name == "gitleaks" else "--version"], WORK)
        first = version.text.strip().splitlines()[:1]
        check(f"{name}: starts without admin rights", version.code == 0, first)

    rules = TOOLS / "rules"
    if not rules.exists():
        rules.mkdir()
        git(rules, "init", "-q")
        # The commit id is the integrity check: Git refuses content that does not match it.
        git(rules, "fetch", "-q", "--depth", "1", RULES_REPO, RULES_COMMIT)
        git(rules, "checkout", "-q", "FETCH_HEAD")
    paths["rules"] = rules
    return paths
```

- [ ] **Step 3: Add the entry point**

Append to `probe.py`:

```python
def main():
    sys.stdout.reconfigure(encoding="utf-8")
    parser = argparse.ArgumentParser()
    parser.add_argument("--real", action="append", default=[], help="a real project to time")
    args = parser.parse_args()
    OUT.mkdir(parents=True, exist_ok=True)
    paths = install()
    if "probe_all" in globals():
        probe_all(paths, args.real)


if __name__ == "__main__":
    main()
```

- [ ] **Step 4: Run it**

Run: `python target/security-probe/probe.py`
Expected: six `PASS` lines, two per scanner, and exit code 0.

If a scanner does not start, read its message.
A missing Visual C++ runtime or an antivirus block is a finding for the report, not something to work around.

- [ ] **Step 5: Check that a wrong hash is refused**

Run: `python -c "import runpy; m = runpy.run_path('target/security-probe/probe.py'); d = m['DOWNLOADS']; u, h, e = d['gitleaks']; d.clear(); d['gitleaks'] = (u, '0' * 64, e); m['install']()"`
Expected: `gitleaks: wrong SHA-256 d29144de...`, exit code 1, and the zip is gone.

Run Step 4 again to restore it.
There is no commit, because the file is ignored.

---

### Task 2: Scan known problems

**Files:**
- Modify: `target/security-probe/probe.py` (insert everything below above `def main()`)

**Interfaces:**
- Consumes: `install`, `check`, `run`, `git`, `WORK`, `OUT`, `RESULTS` from Task 1.
- Produces: `probe_all(paths, real)`, `target/security-probe/report.md`, and raw scanner output in `target/security-probe/thử nghiệm có dấu/out/`.

- [ ] **Step 1: Add the samples**

Each file holds one problem, so a hit on the file name is a detection.

```python
VULNERABLE = {
    "vuln_py_sql.py": '''import sqlite3
from flask import Flask, request
app = Flask(__name__)
@app.route("/orders")
def orders():
    q = request.args["q"]
    db = sqlite3.connect("app.db")
    cur = db.cursor()
    cur.execute(f"SELECT * FROM orders WHERE name = '{q}'")
    return str(cur.fetchall())
''',
    "vuln_py_command.py": '''import subprocess
from flask import Flask, request
app = Flask(__name__)
@app.route("/ping")
def ping():
    return subprocess.check_output("ping " + request.args["host"], shell=True)
''',
    "vuln_py_eval.py": '''from flask import Flask, request
app = Flask(__name__)
@app.route("/calc")
def calc():
    return str(eval(request.args["e"]))
''',
    "vuln_py_pickle.py": '''import pickle
from flask import Flask, request
app = Flask(__name__)
@app.route("/load", methods=["POST"])
def load():
    return str(pickle.loads(request.data))
''',
    "vuln_js_sql.js": '''const express = require("express");
const mysql = require("mysql");
const app = express();
const db = mysql.createConnection({ host: "localhost" });
app.get("/orders", (req, res) => {
  db.query("SELECT * FROM orders WHERE name = '" + req.query.q + "'", (e, rows) => res.json(rows));
});
''',
    "vuln_js_command.js": '''const express = require("express");
const { exec } = require("child_process");
const app = express();
app.get("/ping", (req, res) => {
  exec("ping " + req.query.host, (e, out) => res.send(out));
});
''',
    "vuln_js_eval.js": '''const express = require("express");
const app = express();
app.get("/calc", (req, res) => {
  res.send(String(eval(req.query.e)));
});
''',
    "vuln_js_path.js": '''const express = require("express");
const fs = require("fs");
const app = express();
app.get("/file", (req, res) => {
  fs.readFile("files/" + req.query.name, (e, data) => res.send(data));
});
''',
    "vuln_ts_sql.ts": '''import express, { Request, Response } from "express";
import mysql from "mysql";
const app = express();
const db = mysql.createConnection({ host: "localhost" });
app.get("/orders", (req: Request, res: Response) => {
  db.query("SELECT * FROM orders WHERE name = '" + req.query.q + "'", (e, rows) => res.json(rows));
});
''',
    "vuln_ts_command.ts": '''import express, { Request, Response } from "express";
import { exec } from "child_process";
const app = express();
app.get("/ping", (req: Request, res: Response) => {
  exec("ping " + req.query.host, (e, out) => res.send(out));
});
''',
    "vuln_ts_eval.ts": '''import express, { Request, Response } from "express";
const app = express();
app.get("/calc", (req: Request, res: Response) => {
  res.send(String(eval(req.query.e as string)));
});
''',
    "vuln_ts_path.ts": '''import express, { Request, Response } from "express";
import fs from "fs";
const app = express();
app.get("/file", (req: Request, res: Response) => {
  fs.readFile("files/" + req.query.name, (e, data) => res.send(data));
});
''',
}

SAFE = {
    "safe_py_sql.py": '''import sqlite3
def orders(name):
    cur = sqlite3.connect("app.db").cursor()
    cur.execute("SELECT * FROM orders WHERE name = ?", (name,))
    return cur.fetchall()
''',
    "safe_py_json.py": '''import json
def load(text):
    return json.loads(text)
''',
    "safe_js_sql.js": '''const mysql = require("mysql");
const db = mysql.createConnection({ host: "localhost" });
module.exports = (name, done) => db.query("SELECT * FROM orders WHERE name = ?", [name], done);
''',
    "safe_js_command.js": '''const { execFile } = require("child_process");
module.exports = (done) => execFile("git", ["status"], done);
''',
    "safe_ts_sql.ts": '''import mysql from "mysql";
const db = mysql.createConnection({ host: "localhost" });
export const find = (name: string, done: mysql.queryCallback) =>
  db.query("SELECT * FROM orders WHERE name = ?", [name], done);
''',
    "safe_ts_json.ts": '''export const load = (text: string): unknown => JSON.parse(text);
''',
}

LOCKFILE = {
    "name": "sample",
    "version": "1.0.0",
    "lockfileVersion": 3,
    "requires": True,
    "packages": {
        "": {"name": "sample", "version": "1.0.0", "dependencies": {"lodash": "4.17.15"}},
        "node_modules/lodash": {
            "version": "4.17.15",
            "resolved": "https://registry.npmjs.org/lodash/-/lodash-4.17.15.tgz",
        },
    },
}


def token():
    """A made-up token in the shape of a GitHub personal access token."""
    return "ghp_" + "".join(random.SystemRandom().choices(string.ascii_letters + string.digits, k=36))


def write_samples(repo):
    """The sample repo, before it tries to hide anything. Returns the tokens in it."""
    if repo.exists():
        # Git marks its object files read-only, which stops rmtree on Windows.
        shutil.rmtree(repo, onexc=lambda f, p, _: (os.chmod(p, 0o700), f(p)))
    repo.mkdir(parents=True)
    for name, text in {**VULNERABLE, **SAFE}.items():
        (repo / name).write_text(text, encoding="utf-8")
    hidden = VULNERABLE["vuln_py_eval.py"].replace('["e"]))', '["e"]))  # nosemgrep')
    assert "nosemgrep" in hidden
    (repo / "hidden_nosem.py").write_text(hidden, encoding="utf-8")
    (repo / "hidden_ignorefile.py").write_text(VULNERABLE["vuln_py_eval.py"], encoding="utf-8")
    (repo / "package-lock.json").write_text(json.dumps(LOCKFILE, indent=2), encoding="utf-8")

    tokens = {}
    for name in ("secret_plain", "secret_allow", "secret_config", "secret_ignorefile"):
        tokens[name] = token()
        note = "  # gitleaks:allow" if name == "secret_allow" else ""
        (repo / f"{name}.py").write_text(f'KEY = "{tokens[name]}"{note}\n', encoding="utf-8")
    tokens["env"] = token()
    (repo / ".env").write_text(f"KEY={tokens['env']}\n", encoding="utf-8")
    (repo / ".gitignore").write_text(".env\n", encoding="utf-8")
    git(repo, "init", "-q")
    git(repo, "add", "-A")
    return tokens


def write_hiding(repo, fingerprint):
    """What a repo can do to hide its problems from the scanners."""
    (repo / ".semgrepignore").write_text("hidden_ignorefile.py\n", encoding="utf-8")
    (repo / ".gitleaks.toml").write_text(
        "[extend]\nuseDefault = true\n\n[[allowlists]]\npaths = ['''secret_config''']\n",
        encoding="utf-8",
    )
    (repo / ".gitleaksignore").write_text(fingerprint + "\n", encoding="utf-8")
    (repo / "osv-scanner.toml").write_text(
        '[[PackageOverrides]]\nname = "lodash"\nignore = true\n', encoding="utf-8"
    )
```

- [ ] **Step 2: Add the scanner calls**

```python
OFFLINE = {key: "http://127.0.0.1:9" for key in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY")}
RULE_FOLDERS = ("c", "csharp", "go", "javascript", "python", "scala", "rules/lgpl")


def sarif(path):
    """(file name, rule id, severity level, has a data path) of each result."""
    data = json.loads(path.read_text(encoding="utf-8"))
    found = []
    for part in data["runs"]:
        for result in part.get("results") or []:
            uri = result["locations"][0]["physicalLocation"]["artifactLocation"]["uri"]
            name = unquote(uri).replace("\\", "/").rsplit("/", 1)[-1]
            found.append(
                (name, result.get("ruleId"), result.get("level"), bool(result.get("codeFlows")))
            )
    return found


def opengrep(paths, repo, out, protect):
    cmd = [paths["opengrep"], "scan", "--sarif", "--output", out, "--dataflow-traces"]
    for folder in RULE_FOLDERS:
        cmd += ["--config", paths["rules"] / folder]
    if protect:
        # A name the repo cannot guess: then the built-in ignore list applies, not the repo's.
        name = ".mkrew-" + "".join(random.SystemRandom().choices(string.ascii_lowercase, k=16))
        cmd += ["--disable-nosem", "--semgrepignore-filename", name]
    return run([*cmd, "."], repo, OFFLINE)


def gitleaks(paths, repo, out, protect, kind="sarif"):
    cmd = [paths["gitleaks"], "dir", ".", "-f", kind, "-r", out]
    cmd += ["--redact=100", "--no-banner", "--exit-code", "0"]
    if protect:
        own = WORK / "own"
        own.mkdir(exist_ok=True)
        (own / "gitleaks.toml").write_text("[extend]\nuseDefault = true\n", encoding="utf-8")
        (own / ".gitleaksignore").write_text("", encoding="utf-8")
        cmd += ["--ignore-gitleaks-allow", "-c", own / "gitleaks.toml"]
        cmd += ["-i", own / ".gitleaksignore"]
    return run(cmd, repo, OFFLINE)


def osv(paths, repo, out, protect, extra=(), env=None):
    cmd = [paths["osv"], "scan", "source", "-r", "--format", "json", "--output", out, *extra]
    if protect:
        own = WORK / "own-osv.toml"
        own.write_text("", encoding="utf-8")
        cmd.append(f"--config={own}")
    return run([*cmd, "."], repo, env)


def osv_packages(path):
    """Package name -> its advisories."""
    if not path.exists() or not path.read_text(encoding="utf-8").strip():
        return {}
    data = json.loads(path.read_text(encoding="utf-8"))
    return {
        package["package"]["name"]: package
        for result in data.get("results") or []
        for package in result["packages"]
    }
```

- [ ] **Step 3: Add the checks**

```python
def probe_source(paths, repo):
    control = OUT / "opengrep-control.sarif"
    opengrep(paths, repo, control, protect=False)
    seen = {name for name, *_ in sarif(control)}
    check(
        "opengrep control: the repo can hide findings",
        not seen & {"hidden_nosem.py", "hidden_ignorefile.py"},
        sorted(seen & {"hidden_nosem.py", "hidden_ignorefile.py"}),
        gate=False,
    )

    out = OUT / "opengrep.sarif"
    done = opengrep(paths, repo, out, protect=True)
    check("opengrep: finishes without network", done.code in (0, 3), f"exit {done.code}, {done.seconds:.1f} s")
    found = sarif(out)
    names = {name for name, *_ in found}
    for hidden in ("hidden_nosem.py", "hidden_ignorefile.py"):
        check(f"opengrep: {hidden} is still reported", hidden in names)
    for lang in ("py", "js", "ts"):
        wanted = [name for name in VULNERABLE if name.startswith(f"vuln_{lang}_")]
        hit = [name for name in wanted if name in names]
        missed = sorted(set(wanted) - set(hit))
        check(f"rules: {lang} finds at least 3 of 4", len(hit) >= 3, f"{len(hit)}/4, missed {missed}")
        safe = sorted(name for name in names if name.startswith(f"safe_{lang}_"))
        check(f"rules: {lang} flags no safe sample", not safe, safe)
    traced = sum(1 for *_, flow in found if flow)
    check("opengrep: results with a data path", traced, f"{traced} of {len(found)}", gate=False)
    levels = sorted({str(level) for _, _, level, _ in found})
    check("opengrep: severity levels seen", levels, levels, gate=False)


def probe_secrets(paths, repo, tokens):
    control = OUT / "gitleaks-control.sarif"
    gitleaks(paths, repo, control, protect=False)
    seen = {name for name, *_ in sarif(control)}
    tricks = {"secret_allow.py", "secret_config.py", "secret_ignorefile.py"}
    check("gitleaks control: the repo can hide findings", not seen & tricks, sorted(seen & tricks), gate=False)

    out = OUT / "gitleaks.sarif"
    done = gitleaks(paths, repo, out, protect=True)
    check("gitleaks: finishes without network", done.code == 0, f"exit {done.code}, {done.seconds:.1f} s")
    names = {name for name, *_ in sarif(out)}
    for name in ("secret_plain.py", *sorted(tricks)):
        check(f"gitleaks: {name} is reported", name in names)
    check("gitleaks: reports the Git-ignored .env", ".env" in names, ".env" in names, gate=False)
    written = out.read_text(encoding="utf-8") + done.text
    check("gitleaks: secret not in output", not any(value in written for value in tokens.values()))


def probe_dependencies(paths, repo):
    control = OUT / "osv-control.json"
    osv(paths, repo, control, protect=False)
    hidden = "lodash" not in osv_packages(control)
    check("osv control: the repo can hide findings", hidden, hidden, gate=False)

    out = OUT / "osv.json"
    done = osv(paths, repo, out, protect=True)
    check("osv: finishes", done.code in (0, 1), f"exit {done.code}, {done.seconds:.1f} s")
    lodash = osv_packages(out).get("lodash")
    check("osv: the old lodash is reported", lodash is not None)
    if lodash is None:
        return
    advisories = lodash["vulnerabilities"]
    fixed = {
        event["fixed"]
        for advisory in advisories
        for affected in advisory.get("affected", [])
        for span in affected.get("ranges", [])
        for event in span.get("events", [])
        if "fixed" in event
    }
    check("osv: gives fixed versions", fixed, sorted(fixed))
    scores = [group.get("max_severity") for group in lodash.get("groups", [])]
    check("osv: gives a severity score", any(scores), scores)

    cache = WORK / "osv-db"
    env = {"OSV_SCANNER_LOCAL_DB_CACHE_DIRECTORY": str(cache)}
    cache.mkdir(exist_ok=True)
    offline = OUT / "osv-offline.json"
    load = ("--offline-vulnerabilities", "--download-offline-databases")
    osv(paths, repo, offline, True, load, env)
    size = sum(file.stat().st_size for file in cache.rglob("*") if file.is_file())
    offline.unlink(missing_ok=True)
    done = osv(paths, repo, offline, True, ("--offline",), {**env, **OFFLINE})
    check(
        "osv: works offline with a local database",
        "lodash" in osv_packages(offline),
        f"exit {done.code}, database {size / 1e6:.0f} MB",
    )


def probe_real(paths, folder):
    """Counts and times only: nothing about the project itself is printed."""
    index = len([r for r in RESULTS if r["name"].startswith("real")]) + 1
    for name, scan in (("opengrep", opengrep), ("gitleaks", gitleaks)):
        out = OUT / "real.sarif"
        done = scan(paths, folder, out, True)
        count = len(sarif(out)) if out.exists() else "none"
        check(f"real project {index}: {name}", True, f"{count} results, {done.seconds:.0f} s", gate=False)
        out.unlink(missing_ok=True)
    out = OUT / "real.json"
    done = osv(paths, folder, out, True)
    detail = f"{len(osv_packages(out))} packages, {done.seconds:.0f} s"
    check(f"real project {index}: osv", True, detail, gate=False)
    out.unlink(missing_ok=True)


def write_report():
    failed = [r for r in RESULTS if r["gate"] and not r["ok"]]
    lines = [
        "# Security scan probe - Results",
        "",
        f"- Verdict: **{'STOP' if failed else 'GO'}** ({len(failed)} gate checks failed)",
        "- Versions: Opengrep 2.2.0, OSV-Scanner 2.8.1, Gitleaks 8.30.1",
        f"- Rules: `qodana/opengrep-sast-rules` at `{RULES_COMMIT}`, without `jetbrains/`",
        "",
        "| Result | Check | Detail |",
        "|---|---|---|",
    ]
    for r in RESULTS:
        state = ("PASS" if r["ok"] else "FAIL") if r["gate"] else "INFO"
        lines.append(f"| {state} | {r['name']} | {r['detail'].replace('|', '/')} |")
    (ROOT / "report.md").write_text("\n".join(lines) + "\n", encoding="utf-8")
    print(f"\n{'STOP' if failed else 'GO'}: {len(failed)} gate checks failed")


def probe_all(paths, real):
    repo = WORK / "sample repo"
    tokens = write_samples(repo)
    first = OUT / "gitleaks-first.json"
    gitleaks(paths, repo, first, protect=False, kind="json")
    leaks = json.loads(first.read_text(encoding="utf-8"))
    fingerprint = next(leak["Fingerprint"] for leak in leaks if "secret_ignorefile" in leak["File"])
    write_hiding(repo, fingerprint)

    probe_source(paths, repo)
    probe_secrets(paths, repo, tokens)
    probe_dependencies(paths, repo)
    for folder in real:
        probe_real(paths, Path(folder).resolve())
    write_report()
```

- [ ] **Step 4: Run it on the samples and on Mkrew itself**

Run: `python target/security-probe/probe.py --real .`
Expected: a `GO` or `STOP` line and `target/security-probe/report.md`.
Both are valid results of a probe. Do not change a sample or a limit to turn `FAIL` into `PASS`.

A Python traceback is a bug in the script, not a result: fix the script and run again.
If a control line shows that the repo could **not** hide a finding, the matching "is still reported" check proves nothing. Note that in the report.

- [ ] **Step 5: Look at each failure once**

For every `FAIL`, open the raw file in `thử nghiệm có dấu/out/` and find out which of these it is:

- a wrong flag in the script: fix it and run again;
- a limit of the scanner or the rules: keep the `FAIL`.

---

### Task 3: Report and decide

**Files:**
- Create: `docs/superpowers/specs/2026-12-26-security-scan-probe.md`

**Interfaces:**
- Consumes: `target/security-probe/report.md` and the raw output from Task 2.
- Produces: the decision, and the output formats that plan 2 is written from.

- [ ] **Step 1: Copy the report**

Run: `cp target/security-probe/report.md docs/superpowers/specs/2026-12-26-security-scan-probe.md`

- [ ] **Step 2: Add what plan 2 needs**

Append three sections, filled from the raw files:

- `## Output formats`: for each scanner, the exact JSON path of rule id, severity, file, line range, message, data path, package version and fixed version.
- `## Exit codes`: the code seen for "findings", "no findings" and "error" per scanner.
- `## Limits found`: every `FAIL` and every control that did not hide, with one sentence on what it means for the spec.

Use only the sample repo in examples.

- [ ] **Step 3: Check that no token is in the report**

Run: `grep -cE "ghp_[A-Za-z0-9]{36}" docs/superpowers/specs/2026-12-26-security-scan-probe.md`
Expected: `0`

- [ ] **Step 4: Commit the report**

```bash
git add docs/superpowers/specs/2026-12-26-security-scan-probe.md
git -c user.email=tungnv975@gmail.com commit -m "docs(security): record the scanner probe results"
```

- [ ] **Step 5: Stop at the gate**

| Result | Next |
|---|---|
| Every gate check passes | Write plan 2 (engine) |
| A rules check fails | Stop. Offer the user: Mkrew's own small rule set, the user's own rules folder, or an agent review for that language |
| A repo can still hide a finding | Stop. Change spec 8.3 so the UI names the file that hides findings |
| A scanner does not start | Stop. Bring another scanner for that job to the user |
| Only the offline database fails | Go on, and drop `osv_offline` from the spec |

Any change to the spec needs the user's approval before plan 2 is written.

- [ ] **Step 6: Clean up after the user has seen the result**

Run: `rm -rf target/security-probe`
Expected: the folder is gone, and `git status --short` shows nothing from this plan.
