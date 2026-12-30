//! `mkrew-fakeforge --repo <folder> --out <file>`: a fake GitLab and GitHub for the UI sandbox
//! (`smoke.ps1 start -Forge`). Both serve `acme/shop` from one state that every write changes.
//! The commits of its pull requests are real: they are made in `--repo` with `git fast-import`,
//! which never touches the working tree, and the identity of each commit is in the stream.
//! `POST /_do/<word>` on either host changes the state: `offline`, `online`, `push`,
//! `allow-merge`, `cut-write` (the next review that is published, or the next merge, arrives,
//! but its answer is lost), `refuse-verdict` (GitLab refuses the next approval or change
//! request), `slow` (every answer takes 2 s, until `fast`), `close` (closes 14) and
//! `ask-review` (12 asks for the review of `lan` again). Any token is the user `lan`, except
//! `wrong`, which is refused with 401. Every request is a line of `requests.log`, beside
//! `--out`: its method and path, never a token.

#[allow(
    clippy::unwrap_used,
    dead_code,
    reason = "the loopback host of the daemon's tests: a broken socket may end one answer, and \
              this program does not use all of it"
)]
#[path = "../../../mkrew-daemon/src/forge/fake.rs"]
mod fake;

use std::fmt::Write as _;
use std::io::Write as _;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, bail};
use fake::{Asked, Host, Say};
use serde_json::{Value, json};

const ME: &str = "lan";
const REPO: &str = "acme/shop";
const WEB: &str = "https://git.example.com/acme/shop";
/// The target branch; a ref outside `refs/heads`, so the checked-out branch never moves.
const BASE_REF: &str = "refs/fakeforge/main";
/// How long an answer takes after `slow`.
const SLOW: Duration = Duration::from_secs(2);

const CLIENT_BASE: &str = "use std::time::Duration;

pub struct Client {
    base: String,
}

impl Client {
    pub fn get(&self, id: u64) -> Result<Order, Error> {
        self.send(id)
    }
}
";

/// Lines 3, 16 and 17 have threads.
const CLIENT_RETRY: &str = "use std::time::Duration;

const TRIES: u32 = 3;

pub struct Client {
    base: String,
}

impl Client {
    pub fn get(&self, id: u64) -> Result<Order, Error> {
        let mut wait = Duration::from_millis(100);
        for _ in 1..TRIES {
            if let Ok(order) = self.send(id) {
                return Ok(order);
            }
            std::thread::sleep(wait);
            wait *= 2;
        }
        self.send(id)
    }
}
";

/// [`CLIENT_RETRY`] after `push`: line 3 is gone, lines 16 and 17 are now 15 and 16.
const CLIENT_PUSHED: &str = "use std::time::Duration;

pub struct Client {
    base: String,
}

impl Client {
    pub fn get(&self, id: u64) -> Result<Order, Error> {
        // 100 ms, then 200 ms: at most 300 ms more.
        let mut wait = Duration::from_millis(100);
        for _ in 1..3 {
            if let Ok(order) = self.send(id) {
                return Ok(order);
            }
            std::thread::sleep(wait);
            wait *= 2;
        }
        self.send(id)
    }
}
";

const PRICES: &str = "CREATE TABLE prices (
    id INTEGER PRIMARY KEY,
    product INTEGER NOT NULL,
    cents INTEGER NOT NULL,
    currency TEXT NOT NULL,
    since TEXT NOT NULL
);
";

#[derive(Clone, Copy, PartialEq)]
enum Review {
    Waiting,
    Commented,
    Approved,
    Changes,
}

struct Note {
    id: u64,
    author: String,
    body: String,
    at: String,
}

struct Thread {
    id: String,
    /// GitLab's `position`, also for a thread written on GitHub; null = a general comment.
    position: Value,
    resolved: bool,
    notes: Vec<Note>,
}

impl Thread {
    fn resolvable(&self) -> bool {
        !self.position.is_null()
    }
}

struct Commit {
    sha: String,
    title: String,
    author: &'static str,
    at: String,
}

struct Pr {
    number: u64,
    title: String,
    author: &'static str,
    description: &'static str,
    branch: &'static str,
    draft: bool,
    merged: bool,
    closed: bool,
    conflict: bool,
    reviewers: Vec<(&'static str, Review)>,
    /// GitLab's status of the head's pipeline.
    ci: Option<&'static str>,
    jobs: Vec<(&'static str, &'static str)>,
    /// Oldest first.
    commits: Vec<Commit>,
    threads: Vec<Thread>,
    /// GitLab draft notes of `lan`: id, text, position.
    drafts: Vec<(u64, String, Value)>,
    /// GitHub reviews sent over REST, as `GET .../reviews` lists them, with their comments.
    reviews: Vec<Value>,
    updated_at: String,
}

impl Pr {
    fn head(&self) -> &str {
        self.commits.last().map_or("", |c| c.sha.as_str())
    }

    fn state_of(&self, login: &str) -> Option<Review> {
        self.reviewers.iter().find(|r| r.0 == login).map(|r| r.1)
    }

    fn open(&self) -> bool {
        !self.merged && !self.closed
    }

    /// What keeps it from being merged, as GitLab's `detailed_merge_status`.
    fn blocker(&self) -> Option<&'static str> {
        if !self.open() {
            Some("not_open")
        } else if self.draft {
            Some("draft_status")
        } else if self.conflict {
            Some("conflict")
        } else if self.ci == Some("failed") {
            Some("ci_must_pass")
        } else if self.ci == Some("running") {
            Some("ci_still_running")
        } else if self.reviewers.iter().any(|r| r.1 == Review::Changes) {
            Some("requested_changes")
        } else {
            None
        }
    }

    /// `lan` reviewed it; a reviewer that was not asked is added.
    fn reviewed(&mut self, state: Review) {
        match self.reviewers.iter_mut().find(|r| r.0 == ME) {
            Some(found) if state != Review::Commented || found.1 == Review::Waiting => {
                found.1 = state;
            }
            Some(_) => {}
            None => self.reviewers.push((ME, state)),
        }
    }
}

struct World {
    repo: PathBuf,
    base: String,
    prs: Vec<Pr>,
    next_id: u64,
    offline: bool,
    pushes: usize,
    cut_write: bool,
    refuse_verdict: bool,
    slow: bool,
    /// Where every request is written down.
    log: Option<PathBuf>,
}

fn missing() -> (u16, Value) {
    (404, json!({"message": "404 Not Found"}))
}

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// RFC 3339 in UTC, from Unix seconds (Howard Hinnant's `civil_from_days`).
fn stamp(secs: u64) -> String {
    let (days, rest) = (secs / 86_400, secs % 86_400);
    let z = days as i64 + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let (h, m, s) = (rest / 3600, rest / 60 % 60, rest % 60);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
}

fn name_of(login: &str) -> &'static str {
    if login == ME { "Lan" } else { "Minh" }
}

/// `git` in `repo` only, never another repository of the environment.
fn git(repo: &Path, args: &[&str], input: Option<&str>) -> anyhow::Result<String> {
    let mut child = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .context("git did not start")?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(text.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    if !out.status.success() {
        bail!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// Path and text of the files of a commit.
type Files<'a> = &'a [(&'a str, Option<&'a str>)];

/// Number, title, author, branch, hours since its commit, and the commit's files.
type Spec<'a> = (u64, &'a str, &'a str, &'static str, u64, Files<'a>);

/// One commit of a `git fast-import` stream; a file without text is deleted.
fn commit(
    out: &mut String,
    (branch, from): (&str, Option<&str>),
    (author, at): (&str, u64),
    message: &str,
    files: Files<'_>,
) {
    let who = format!("{} <{author}@git.example.com> {at} +0000", name_of(author));
    // Writing to a `String` cannot fail.
    let _ = write!(
        out,
        "commit {branch}\nauthor {who}\ncommitter {who}\ndata {}\n{message}\n",
        message.len()
    );
    if let Some(from) = from {
        let _ = writeln!(out, "from {from}");
    }
    for (path, text) in files {
        let _ = match text {
            Some(text) => write!(out, "M 100644 inline {path}\ndata {}\n{text}\n", text.len()),
            None => writeln!(out, "D {path}"),
        };
    }
    out.push('\n');
}

/// A GitLab position on new lines `start..=end` of `path`.
fn spot(path: &str, (start, end): (u32, u32), base: &str, head: &str) -> Value {
    json!({"position_type": "text", "base_sha": base, "start_sha": base, "head_sha": head,
        "old_path": path, "new_path": path, "old_line": null, "new_line": end,
        "line_range": {"start": {"type": "new", "old_line": null, "new_line": start},
                       "end": {"type": "new", "old_line": null, "new_line": end}}})
}

/// Moves `position` to `head` when the new lines it names in `old` are in `new` exactly once,
/// as a host does; else it stays where it was, outdated.
fn follow(position: &mut Value, old: &[&str], new: &[&str], head: &str) {
    // Only an old number: a removed line. It is a line of the base, which a push keeps.
    let Some(end) = position["new_line"].as_u64() else {
        position["head_sha"] = head.into();
        return;
    };
    // A comment on one line has no range; a range from a removed line has no new number at
    // its start, and gets none.
    let first_new = position["line_range"]["start"]["new_line"].as_u64();
    let start = first_new.unwrap_or(end);
    let Some(lines) = old.get(start as usize - 1..end as usize) else {
        return;
    };
    let mut found = (new.windows(lines.len()).enumerate()).filter(|(_, w)| *w == lines);
    let (Some((at, _)), None) = (found.next(), found.next()) else {
        return;
    };
    let (first, last) = (at + 1, at + lines.len());
    position["head_sha"] = head.into();
    position["new_line"] = last.into();
    if let Some(range) = position.get_mut("line_range") {
        if first_new.is_some() {
            range["start"]["new_line"] = first.into();
        }
        range["end"]["new_line"] = last.into();
    }
}

/// The old and new number of a line of a position.
fn line(at: &Value) -> (Option<u64>, Option<u64>) {
    (at["old_line"].as_u64(), at["new_line"].as_u64())
}

/// The GitLab position of a GitHub comment on lines.
fn position_of(comment: &Value, base: &str, head: &str) -> Value {
    let at = |line: &Value, side: &Value| {
        if side == "LEFT" {
            json!({"old_line": line, "new_line": null})
        } else {
            json!({"old_line": null, "new_line": line})
        }
    };
    let end = at(&comment["line"], &comment["side"]);
    let start = if comment["start_line"].is_u64() {
        let side = &comment["start_side"];
        at(
            &comment["start_line"],
            if side.is_null() {
                &comment["side"]
            } else {
                side
            },
        )
    } else {
        end.clone()
    };
    let head = comment["commit_id"].as_str().unwrap_or(head);
    json!({"position_type": "text", "base_sha": base, "start_sha": base, "head_sha": head,
        "old_path": comment["path"], "new_path": comment["path"],
        "old_line": end["old_line"], "new_line": end["new_line"],
        "line_range": {"start": start, "end": end}})
}

fn text(body: &Value, key: &str) -> String {
    body[key].as_str().unwrap_or_default().to_owned()
}

impl World {
    /// Makes the commits of every pull request in `repo` and the state around them.
    fn new(repo: &Path) -> anyhow::Result<Self> {
        // Else git would climb to a repository around the folder and write there.
        if !repo.join(".git").exists() {
            bail!("{} is not a git repository", repo.display());
        }
        let start = now_secs();
        let ago = |hours: u64| start - hours * 3600;
        let deliveries = "pub struct Delivery {\n    pub id: u64,\n    pub address: String,\n}\n";
        let mut stream = String::new();
        commit(
            &mut stream,
            (BASE_REF, None),
            ("minh", ago(96)),
            "Start the shop",
            &[
                (
                    "README.md",
                    Some("# shop\n\nThe order service of the shop.\n"),
                ),
                ("src/order/client.rs", Some(CLIENT_BASE)),
                ("src/order/delivery.rs", Some(deliveries)),
                ("src/db/prices.sql", Some(PRICES)),
                (
                    "src/db/legacy_prices.sql",
                    Some("-- For the old importer.\nCREATE VIEW legacy AS SELECT * FROM prices;\n"),
                ),
                (
                    "src/import/old.rs",
                    Some("pub fn import(path: &str) {\n    let _ = path;\n}\n"),
                ),
            ],
        );
        let renamed = PRICES.replace("prices", "price_list");
        let dated = deliveries.replace("String,\n", "String,\n    pub date: Option<String>,\n");
        let generated: Vec<(String, String)> = (1..300)
            .map(|n| {
                let path = format!("src/layout/module_{n:03}.rs");
                (path, format!("pub const MODULE: u32 = {n};\n"))
            })
            .chain(std::iter::once((
                "src/layout/catalog.txt".to_owned(),
                (0..120_000).fold(String::new(), |mut all, n| {
                    let _ = writeln!(all, "product {n:06}");
                    all
                }),
            )))
            .collect();
        let generated: Vec<(&str, Option<&str>)> = generated
            .iter()
            .map(|(path, text)| (path.as_str(), Some(text.as_str())))
            .collect();
        let long_title: String = "Move every module of the shop to the new layout and "
            .repeat(7)
            .chars()
            .take(300)
            .collect();
        let specs: [Spec<'_>; 6] = [
            (
                12,
                "Add retry to the order client",
                "minh",
                "order-retry",
                30,
                &[("src/order/client.rs", Some(CLIENT_RETRY))],
            ),
            (
                13,
                "Rename the price table",
                "minh",
                "price-table",
                28,
                &[
                    ("src/db/prices.sql", None),
                    ("src/db/price_list.sql", Some(&renamed)),
                    ("src/db/legacy_prices.sql", None),
                ],
            ),
            (
                14,
                "Draft: new checkout",
                "minh",
                "new-checkout",
                20,
                &[(
                    "src/checkout/flow.rs",
                    Some("pub fn start() {\n    todo!()\n}\n"),
                )],
            ),
            (
                15,
                "Show the delivery date",
                ME,
                "delivery-date",
                10,
                &[
                    ("src/order/delivery.rs", Some(&dated)),
                    (
                        "docs/delivery.md",
                        Some("# Delivery\n\nThe date is the carrier's estimate.\n"),
                    ),
                    // Git calls a file with a zero byte binary.
                    (
                        "assets/parcel.png",
                        Some("\u{89}PNG\r\n\u{1a}\n\0\0\0\rIHDR"),
                    ),
                ],
            ),
            (16, &long_title, "minh", "new-layout", 8, &generated),
            (
                17,
                "Drop the old importer",
                "minh",
                "old-importer",
                5,
                &[
                    ("src/import/old.rs", None),
                    ("README.md", Some("# shop\n\nThe order service.\n")),
                ],
            ),
        ];
        for (_, title, author, branch, hours, files) in &specs {
            let branch = format!("refs/heads/{branch}");
            let first_line = title.chars().take(72).collect::<String>();
            commit(
                &mut stream,
                (&branch, Some(BASE_REF)),
                (author, ago(*hours)),
                &first_line,
                files,
            );
        }
        git(repo, &["fast-import", "--quiet"], Some(&stream))?;
        let mut refs = vec![BASE_REF.to_owned()];
        refs.extend(specs.iter().map(|s| format!("refs/heads/{}", s.3)));
        let mut args = vec!["rev-parse"];
        args.extend(refs.iter().map(String::as_str));
        let shas = git(repo, &args, None)?;
        let mut shas = shas.lines().map(str::to_owned);
        let base = shas.next().context("git named no commit")?;
        let mut prs: Vec<Pr> = specs
            .iter()
            .zip(shas)
            .map(|((number, title, author, branch, hours, _), sha)| Pr {
                number: *number,
                title: (*title).to_owned(),
                author: if *author == ME { ME } else { "minh" },
                description: "",
                branch,
                draft: false,
                merged: false,
                closed: false,
                conflict: false,
                reviewers: Vec::new(),
                ci: None,
                jobs: Vec::new(),
                commits: vec![Commit {
                    sha,
                    title: title.chars().take(72).collect(),
                    author: name_of(author),
                    at: stamp(ago(*hours)),
                }],
                threads: Vec::new(),
                drafts: Vec::new(),
                reviews: Vec::new(),
                updated_at: stamp(ago(*hours)),
            })
            .collect();
        let note = |id: u64, author: &str, body: &str, hours: u64| Note {
            id,
            author: author.into(),
            body: body.into(),
            at: stamp(ago(hours)),
        };
        if let [p12, p13, p14, p15, p16, p17] = prs.as_mut_slice() {
            let head = p12.head().to_owned();
            p12.description = "The order page timed out when the order service was slow. \
                The client now tries three times, waiting 100 ms, then 200 ms.";
            p12.reviewers = vec![(ME, Review::Waiting)];
            p12.ci = Some("success");
            p12.jobs = vec![("build", "success"), ("test", "success")];
            p12.threads = vec![
                Thread {
                    id: format!("{:040x}", 101),
                    position: spot("src/order/client.rs", (16, 17), &base, &head),
                    resolved: false,
                    notes: vec![
                        note(
                            101,
                            ME,
                            "Should the wait have a ceiling? Ten tries would wait for minutes.",
                            26,
                        ),
                        note(102, "minh", "TRIES caps it at 3, so 300 ms at most.", 25),
                    ],
                },
                Thread {
                    id: format!("{:040x}", 103),
                    position: spot("src/order/client.rs", (3, 3), &base, &head),
                    resolved: true,
                    notes: vec![
                        note(103, ME, "Name it `MAX_TRIES`?", 26),
                        note(
                            104,
                            "minh",
                            "`TRIES` reads well next to the loop; kept.",
                            25,
                        ),
                    ],
                },
                Thread {
                    id: format!("{:040x}", 105),
                    position: Value::Null,
                    resolved: false,
                    notes: vec![note(
                        105,
                        "minh",
                        "This fixes the timeouts of the order page we saw on Friday.",
                        29,
                    )],
                },
            ];
            p13.description = "`prices` becomes `price_list`; the old view goes.";
            p13.reviewers = vec![(ME, Review::Waiting)];
            p13.ci = Some("failed");
            p13.jobs = vec![("build", "success"), ("migrations", "failed")];
            p14.draft = true;
            p15.description = "The order page shows when the parcel arrives.";
            p15.reviewers = vec![("minh", Review::Changes)];
            p15.ci = Some("running");
            p15.jobs = vec![("build", "success"), ("test", "running")];
            p16.description = "Every module moves; `catalog.txt` is too large to show.";
            p17.description = "Nothing calls the old importer since the new one shipped.";
            p17.conflict = true;
        }
        Ok(Self {
            repo: repo.to_owned(),
            base,
            prs,
            next_id: 1000,
            offline: false,
            pushes: 0,
            cut_write: false,
            refuse_verdict: false,
            slow: false,
            log: None,
        })
    }

    /// A line of the log: never the headers, the query or the body.
    fn note(&self, method: &str, path: &str) {
        if let Some(log) = &self.log {
            let line = format!("{method} {path}\n");
            let file = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(log);
            // A log that cannot be written stops nothing.
            let _ = file.and_then(|mut file| file.write_all(line.as_bytes()));
        }
    }

    /// One request of a host that is not told what to do.
    fn answer(&mut self, kind: Kind, asked: &Asked, path: &str, query: &str) -> Say {
        if self.offline {
            return Say::Cut(Value::Null);
        }
        // `PRIVATE-TOKEN: wrong` or `Authorization: Bearer wrong`.
        let wrong = |header: &str| header.ends_with(": wrong") || header.ends_with(" wrong");
        if asked.headers.lines().any(|line| wrong(line.trim_end())) {
            return Say::Json(401, json!({"message": "401 Unauthorized"}));
        }
        let verdict = path.ends_with("/approve") || path == "/api/graphql";
        if self.refuse_verdict && asked.method == "POST" && verdict {
            self.refuse_verdict = false;
            let why = "The fake host refuses this verdict.";
            // GraphQL says why in its body.
            return match path.ends_with("/approve") {
                true => Say::Json(422, json!({"message": why})),
                false => Say::Json(200, json!({"errors": [{"message": why}]})),
            };
        }
        let (status, body) = match kind {
            Kind::Gitlab => self.gitlab(&asked.method, path, query, &asked.body),
            Kind::Github => self.github(&asked.method, path, query, &asked.body),
        };
        let publishes = path.ends_with("/bulk_publish") || path.ends_with("/reviews");
        let merges = asked.method == "PUT" && path.ends_with("/merge");
        if self.cut_write && (merges || asked.method == "POST" && publishes) {
            self.cut_write = false;
            return Say::Cut(body);
        }
        Say::Json(status, body)
    }

    fn next(&mut self) -> u64 {
        self.next_id += 1;
        self.next_id
    }

    fn find(&self, number: &str) -> Option<usize> {
        let number: u64 = number.parse().ok()?;
        self.prs.iter().position(|p| p.number == number)
    }

    /// A new thread of `lan`: on lines, or a general comment when `position` is null.
    fn add_thread(&mut self, i: usize, position: Value, body: String) -> &Thread {
        let id = self.next();
        let pr = &mut self.prs[i];
        pr.updated_at = stamp(now_secs());
        pr.threads.push(Thread {
            id: format!("{id:040x}"),
            position,
            resolved: false,
            notes: vec![Note {
                id,
                author: ME.into(),
                body,
                at: stamp(now_secs()),
            }],
        });
        &pr.threads[pr.threads.len() - 1]
    }

    /// The id of the new note, or `None` when there is no such thread.
    fn reply(&mut self, i: usize, thread: &str, body: String) -> Option<u64> {
        let id = self.next();
        let pr = &mut self.prs[i];
        let found = pr.threads.iter_mut().find(|t| t.id == thread)?;
        found.notes.push(Note {
            id,
            author: ME.into(),
            body,
            at: stamp(now_secs()),
        });
        pr.updated_at = stamp(now_secs());
        Some(id)
    }

    fn resolve(&mut self, i: usize, thread: &str, resolved: bool) -> Option<&Thread> {
        let pr = &mut self.prs[i];
        pr.updated_at = stamp(now_secs());
        let found = pr.threads.iter_mut().find(|t| t.id == thread)?;
        found.resolved = resolved;
        Some(found)
    }

    /// 409 for another head, 405 while something blocks it.
    fn merge(&mut self, i: usize, sha: &Value) -> Result<(), (u16, Value)> {
        let pr = &mut self.prs[i];
        if *sha != pr.head() {
            return Err((
                409,
                json!({"message": "SHA does not match HEAD of source branch"}),
            ));
        }
        if let Some(why) = pr.blocker() {
            return Err((405, json!({"message": format!("Cannot be merged: {why}")})));
        }
        pr.merged = true;
        pr.updated_at = stamp(now_secs());
        Ok(())
    }

    /// `POST /_do/<word>`.
    fn act(&mut self, word: &str) -> (u16, Value) {
        match word {
            "offline" => self.offline = true,
            "online" => self.offline = false,
            "cut-write" => self.cut_write = true,
            "refuse-verdict" => self.refuse_verdict = true,
            "slow" => self.slow = true,
            "fast" => self.slow = false,
            "close" => {
                for pr in self.prs.iter_mut().filter(|p| p.number == 14) {
                    pr.closed = true;
                    pr.updated_at = stamp(now_secs());
                }
            }
            "ask-review" => {
                for pr in self.prs.iter_mut().filter(|p| p.number == 12) {
                    match pr.reviewers.iter_mut().find(|r| r.0 == ME) {
                        Some(found) => found.1 = Review::Waiting,
                        None => pr.reviewers.push((ME, Review::Waiting)),
                    }
                    pr.updated_at = stamp(now_secs());
                }
            }
            "push" => {
                if let Err(e) = self.push() {
                    return (500, json!({"message": e.to_string()}));
                }
            }
            "allow-merge" => {
                for pr in self.prs.iter_mut().filter(|p| p.conflict) {
                    pr.conflict = false;
                    pr.updated_at = stamp(now_secs());
                }
            }
            _ => return missing(),
        }
        (200, json!({"done": word}))
    }

    /// A new commit on 12 that moves one commented line and removes another; each further push
    /// adds a line at the top, which moves them all.
    fn push(&mut self) -> anyhow::Result<()> {
        let Some(i) = self.find("12") else {
            bail!("no pull request 12");
        };
        let pushed = |times| format!("{}{CLIENT_PUSHED}", "// Again.\n".repeat(times));
        let content = pushed(self.pushes);
        let before = match self.pushes.checked_sub(1) {
            Some(times) => pushed(times),
            None => CLIENT_RETRY.to_owned(),
        };
        let at = now_secs();
        let pr = &self.prs[i];
        let branch = format!("refs/heads/{}", pr.branch);
        let mut stream = String::new();
        let title = "Name the wait";
        commit(
            &mut stream,
            (&branch, Some(pr.head())),
            ("minh", at),
            title,
            &[("src/order/client.rs", Some(&content))],
        );
        git(&self.repo, &["fast-import", "--quiet"], Some(&stream))?;
        let sha = git(&self.repo, &["rev-parse", &branch], None)?;
        let pr = &mut self.prs[i];
        let previous = pr.head().to_owned();
        let old: Vec<&str> = before.lines().collect();
        let new: Vec<&str> = content.lines().collect();
        for thread in &mut pr.threads {
            let at = &mut thread.position;
            if at["head_sha"] == *previous && at["new_path"] == "src/order/client.rs" {
                follow(at, &old, &new, &sha);
            }
        }
        pr.commits.push(Commit {
            sha,
            title: title.into(),
            author: "Minh",
            at: stamp(at),
        });
        pr.updated_at = stamp(at);
        self.pushes += 1;
        Ok(())
    }

    fn gitlab(&mut self, method: &str, path: &str, query: &str, body: &Value) -> (u16, Value) {
        if (method, path) == ("POST", "/api/graphql") {
            let iid = body["variables"]["iid"].as_str().unwrap_or_default();
            let Some(i) = self.find(iid) else {
                return (200, json!({"errors": [{"message": "Not found"}]}));
            };
            self.prs[i].reviewed(Review::Changes);
            self.prs[i].updated_at = stamp(now_secs());
            return (
                200,
                json!({"data": {"mergeRequestRequestChanges": {"errors": []}}}),
            );
        }
        let Some(rest) = path.strip_prefix("/api/v4/") else {
            return missing();
        };
        match (method, rest) {
            ("GET", "user") => return (200, json!({"id": 1, "username": ME, "name": "Lan"})),
            ("GET", "version") => return (200, json!({"version": "17.1.0", "revision": "fake"})),
            ("GET", "personal_access_tokens/self") => return (200, json!({"scopes": ["api"]})),
            _ => {}
        }
        let Some(rest) = rest.strip_prefix("projects/acme%2Fshop") else {
            return missing();
        };
        let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
        match (method, parts.as_slice()) {
            ("GET", []) => (
                200,
                json!({"id": 7, "path_with_namespace": REPO, "squash_option": "default_off"}),
            ),
            ("GET", ["merge_requests"]) => {
                let reviewer = query
                    .split('&')
                    .find_map(|p| p.strip_prefix("reviewer_username="));
                let mut open: Vec<&Pr> = (self.prs.iter())
                    .filter(|p| p.open())
                    .filter(|p| reviewer.is_none_or(|r| p.state_of(r).is_some()))
                    .collect();
                open.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
                let all = open.iter().map(|p| self.gitlab_mr(p)).collect();
                (200, Value::Array(all))
            }
            ("GET", ["pipelines", id, "jobs"]) => {
                let pr = self
                    .prs
                    .iter()
                    .find(|p| p.number * 100 == id.parse().unwrap_or(0));
                let Some(pr) = pr else {
                    return missing();
                };
                let jobs = pr.jobs.iter().enumerate().map(|(n, (name, status))| {
                    let url = format!("{WEB}/-/jobs/{}", pr.number * 100 + n as u64);
                    json!({"name": name, "status": status, "web_url": url})
                });
                (200, jobs.collect())
            }
            (_, ["merge_requests", number, tail @ ..]) => match self.find(number) {
                Some(i) => self.gitlab_one(method, i, tail, body),
                None => missing(),
            },
            _ => missing(),
        }
    }

    fn gitlab_one(&mut self, method: &str, i: usize, tail: &[&str], body: &Value) -> (u16, Value) {
        match (method, tail) {
            ("GET", []) => (200, self.gitlab_mr(&self.prs[i])),
            ("GET", ["discussions"]) => {
                let pr = &self.prs[i];
                (200, pr.threads.iter().map(discussion).collect())
            }
            ("POST", ["discussions"]) => {
                let thread = self.add_thread(i, body["position"].clone(), text(body, "body"));
                (201, discussion(thread))
            }
            ("PUT", ["discussions", id]) => {
                let resolved = body["resolved"] == true;
                match self.resolve(i, id, resolved) {
                    Some(thread) => (200, discussion(thread)),
                    None => missing(),
                }
            }
            ("POST", ["discussions", id, "notes"]) => match self.reply(i, id, text(body, "body")) {
                Some(note) => (201, json!({"id": note, "body": body["body"]})),
                None => missing(),
            },
            ("POST", ["notes"]) => {
                let thread = self.add_thread(i, Value::Null, text(body, "body"));
                (
                    201,
                    json!({"id": thread.notes[0].id, "body": thread.notes[0].body}),
                )
            }
            ("GET", ["notes"]) => {
                let pr = &self.prs[i];
                let mut notes: Vec<(&Thread, &Note)> = (pr.threads.iter())
                    .flat_map(|t| t.notes.iter().map(move |n| (t, n)))
                    .collect();
                notes.sort_by(|a, b| b.1.at.cmp(&a.1.at));
                (200, notes.into_iter().map(|(t, n)| note(t, n)).collect())
            }
            ("GET", ["approvals"]) => (200, approvals(&self.prs[i])),
            ("POST", ["approve"]) => {
                let pr = &mut self.prs[i];
                // As GitLab: the head the user saw, when the client names one.
                if body["sha"].as_str().is_some_and(|sha| sha != pr.head()) {
                    return (
                        409,
                        json!({"message": "SHA does not match HEAD of source branch"}),
                    );
                }
                pr.reviewed(Review::Approved);
                pr.updated_at = stamp(now_secs());
                (201, approvals(pr))
            }
            ("GET", ["reviewers"]) => {
                let pr = &self.prs[i];
                let all = pr.reviewers.iter().map(|(login, state)| {
                    let state = match state {
                        Review::Waiting => "unreviewed",
                        Review::Commented => "reviewed",
                        Review::Approved => "approved",
                        Review::Changes => "requested_changes",
                    };
                    json!({"user": {"username": login}, "state": state})
                });
                (200, all.collect())
            }
            ("GET", ["commits"]) => {
                let pr = &self.prs[i];
                let all = pr.commits.iter().rev().map(|c| {
                    json!({"id": c.sha, "title": c.title, "author_name": c.author,
                        "created_at": c.at})
                });
                (200, all.collect())
            }
            ("GET", ["draft_notes"]) => {
                let pr = &self.prs[i];
                let all = (pr.drafts.iter())
                    .map(|(id, note, at)| json!({"id": id, "note": note, "position": at}));
                (200, all.collect())
            }
            ("POST", ["draft_notes"]) => {
                let id = self.next();
                let at = body["position"].clone();
                self.prs[i].drafts.push((id, text(body, "note"), at));
                (201, json!({"id": id, "note": body["note"]}))
            }
            ("DELETE", ["draft_notes", id]) => {
                let pr = &mut self.prs[i];
                let before = pr.drafts.len();
                pr.drafts.retain(|d| d.0.to_string() != *id);
                if pr.drafts.len() == before {
                    return missing();
                }
                (204, Value::Null)
            }
            ("POST", ["draft_notes", "bulk_publish"]) => {
                for (_, body, at) in std::mem::take(&mut self.prs[i].drafts) {
                    self.add_thread(i, at, body);
                }
                self.prs[i].reviewed(Review::Commented);
                (204, Value::Null)
            }
            ("PUT", ["merge"]) => match self.merge(i, &body["sha"]) {
                Ok(()) => (200, self.gitlab_mr(&self.prs[i])),
                Err(refused) => refused,
            },
            _ => missing(),
        }
    }

    fn gitlab_mr(&self, pr: &Pr) -> Value {
        let head = pr.head();
        let pipeline = pr
            .ci
            .map(|status| json!({"id": pr.number * 100, "status": status}));
        json!({
            "id": 1000 + pr.number, "iid": pr.number, "project_id": 7, "title": pr.title,
            "description": pr.description,
            "state": if pr.merged { "merged" } else if pr.closed { "closed" } else { "opened" },
            "draft": pr.draft, "work_in_progress": pr.draft,
            "author": {"username": pr.author}, "source_branch": pr.branch,
            "target_branch": "main", "sha": head,
            "web_url": format!("{WEB}/-/merge_requests/{}", pr.number),
            "updated_at": pr.updated_at,
            "diff_refs": {"base_sha": self.base, "start_sha": self.base, "head_sha": head},
            "detailed_merge_status": pr.blocker().unwrap_or("mergeable"),
            "has_conflicts": pr.conflict, "user": {"can_merge": true},
            "force_remove_source_branch": false,
            "reviewers": pr.reviewers.iter().map(|r| json!({"username": r.0})).collect::<Vec<_>>(),
            "head_pipeline": pipeline,
        })
    }

    fn github(&mut self, method: &str, path: &str, query: &str, body: &Value) -> (u16, Value) {
        match (method, path) {
            ("GET", "/user") => return (200, json!({"id": 1, "login": ME})),
            ("POST", "/graphql") => return (200, self.graphql(body)),
            _ => {}
        }
        let Some(rest) = path.strip_prefix("/repos/acme/shop") else {
            return missing();
        };
        let parts: Vec<&str> = rest.split('/').filter(|p| !p.is_empty()).collect();
        let (kind, number, tail) = match parts.as_slice() {
            [] if method == "GET" => return (200, json!({"id": 7, "full_name": REPO})),
            ["compare", _] if method == "GET" => {
                return (200, json!({"merge_base_commit": {"sha": self.base}}));
            }
            ["git", "refs", "heads", ..] if method == "DELETE" => return (204, Value::Null),
            [kind @ ("pulls" | "issues"), number, tail @ ..] => (*kind, *number, tail),
            _ => return missing(),
        };
        let Some(i) = self.find(number) else {
            return missing();
        };
        match (method, kind, tail) {
            ("GET", "pulls", ["reviews"]) => {
                let later = query
                    .split('&')
                    .any(|p| p.starts_with("page=") && p != "page=1");
                let reviews = &self.prs[i].reviews;
                let all = reviews.iter().filter(|_| !later).cloned().collect();
                (200, all)
            }
            ("GET", "pulls", ["reviews", id, "comments"]) => {
                let id = id.parse::<u64>().ok();
                let found = (self.prs[i].reviews.iter()).find(|r| r["id"].as_u64() == id);
                match found {
                    Some(review) => (200, review["comments"].clone()),
                    None => missing(),
                }
            }
            ("POST", "pulls", ["reviews"]) => (200, self.github_review(i, body)),
            ("POST", "pulls", ["comments"]) => {
                let position = position_of(body, &self.base, self.prs[i].head());
                let thread = self.add_thread(i, position, text(body, "body"));
                (201, json!({"id": thread.notes[0].id}))
            }
            ("POST", "issues", ["comments"]) => {
                let thread = self.add_thread(i, Value::Null, text(body, "body"));
                (201, json!({"id": thread.notes[0].id}))
            }
            ("PUT", "pulls", ["merge"]) => match self.merge(i, &body["sha"]) {
                Ok(()) => (200, json!({"merged": true, "sha": self.prs[i].head()})),
                Err(refused) => refused,
            },
            _ => missing(),
        }
    }

    /// A review in one request: its text is a general comment, its comments are threads.
    fn github_review(&mut self, i: usize, body: &Value) -> Value {
        let head = self.prs[i].head().to_owned();
        let text = text(body, "body");
        if !text.is_empty() {
            self.add_thread(i, Value::Null, text);
        }
        let comments = body["comments"].as_array().cloned().unwrap_or_default();
        for comment in &comments {
            let position = position_of(comment, &self.base, &head);
            self.add_thread(i, position, comment["body"].as_str().unwrap_or("").into());
        }
        let (state, review) = match body["event"].as_str() {
            Some("APPROVE") => ("APPROVED", Review::Approved),
            Some("REQUEST_CHANGES") => ("CHANGES_REQUESTED", Review::Changes),
            _ => ("COMMENTED", Review::Commented),
        };
        self.prs[i].reviewed(review);
        let id = self.next();
        let review = json!({
            "id": id, "user": {"login": ME}, "commit_id": body["commit_id"], "state": state,
            "body": body["body"].as_str().unwrap_or(""), "submitted_at": stamp(now_secs()),
            "comments": comments.iter().map(|c| json!({"path": c["path"], "body": c["body"]}))
                .collect::<Vec<_>>(),
        });
        self.prs[i].reviews.push(review.clone());
        review
    }

    fn graphql(&mut self, body: &Value) -> Value {
        let query = body["query"].as_str().unwrap_or_default();
        let vars = &body["variables"];
        let not_found = json!({"data": {"repository": {"pullRequest": null}},
            "errors": [{"type": "NOT_FOUND", "message": "Could not resolve to a node"}]});
        if query.starts_with("mutation") {
            let thread = vars["thread"].as_str().unwrap_or_default();
            let Some(i) = (self.prs.iter()).position(|p| p.threads.iter().any(|t| t.id == thread))
            else {
                return not_found;
            };
            let (name, done) = if query.contains("addPullRequestReviewThreadReply") {
                let reply = self.reply(i, thread, text(vars, "body"));
                ("addPullRequestReviewThreadReply", reply.is_some())
            } else if query.contains("unresolveReviewThread") {
                let done = self.resolve(i, thread, false).is_some();
                ("unresolveReviewThread", done)
            } else {
                (
                    "resolveReviewThread",
                    self.resolve(i, thread, true).is_some(),
                )
            };
            return if done {
                json!({"data": {name: {"clientMutationId": null}}})
            } else {
                not_found
            };
        }
        let asked: Vec<Value> = (self.prs.iter())
            .filter(|p| p.open() && !p.draft && p.state_of(ME) == Some(Review::Waiting))
            .map(|p| json!({"number": p.number}))
            .collect();
        if query.contains("pullRequests(") {
            let mut open: Vec<&Pr> = self.prs.iter().filter(|p| p.open()).collect();
            open.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
            let nodes: Vec<Value> = open.iter().map(|p| self.github_node(p)).collect();
            return json!({"data": {"viewer": {"login": ME},
                "repository": {"pullRequests": {"nodes": nodes,
                    "pageInfo": {"hasNextPage": false, "endCursor": null}}},
                "asked": {"nodes": asked}}});
        }
        let Some(pr) =
            (vars["number"].as_u64()).and_then(|n| self.prs.iter().find(|p| p.number == n))
        else {
            return not_found;
        };
        if query.contains("defaultBranchRef") {
            return json!({"data": {"repository": {"defaultBranchRef": {"name": "main"},
                "pullRequest": {"headRefName": pr.branch, "baseRefName": "main",
                    "headRef": {"target": {"oid": pr.head()}},
                    "headRepository": {"nameWithOwner": REPO}}}}});
        }
        if !query.contains("reviewThreads") {
            return json!({"data": {"repository": {"pullRequest": {"headRefOid": pr.head()}}}});
        }
        json!({"data": {"viewer": {"login": ME}, "repository": {
            "mergeCommitAllowed": true, "squashMergeAllowed": true, "rebaseMergeAllowed": false,
            "deleteBranchOnMerge": false, "viewerPermission": "WRITE",
            "pullRequest": self.github_detail(pr)}, "asked": {"nodes": asked}}})
    }

    fn github_node(&self, pr: &Pr) -> Value {
        let rollup = pr.ci.map(|s| json!({"state": github_state(s)}));
        json!({
            "number": pr.number, "title": pr.title,
            "url": format!("{WEB}/pull/{}", pr.number),
            "state": if pr.merged { "MERGED" } else if pr.closed { "CLOSED" } else { "OPEN" },
            "isDraft": pr.draft,
            "updatedAt": pr.updated_at, "headRefName": pr.branch, "baseRefName": "main",
            "headRefOid": pr.head(), "baseRefOid": self.base, "author": {"login": pr.author},
            "commits": {"nodes": [{"commit": {"statusCheckRollup": rollup}}]},
        })
    }

    fn github_detail(&self, pr: &Pr) -> Value {
        let mut node = self.github_node(pr);
        let requested = (pr.reviewers.iter()).filter(|r| r.1 == Review::Waiting);
        let latest = (pr.reviewers.iter()).filter(|r| r.1 != Review::Waiting);
        let author = |login: &str| json!({"login": login});
        let general = (pr.threads.iter())
            .filter(|t| !t.resolvable())
            .flat_map(|t| &t.notes)
            .map(|n| {
                json!({"id": format!("IC_{}", n.id), "body": n.body, "createdAt": n.at,
                    "author": author(&n.author)})
            });
        let threads = (pr.threads.iter()).filter(|t| t.resolvable()).map(|t| {
            let p = &t.position;
            let end = line(p);
            let start = match line(&p["line_range"]["start"]) {
                (None, None) => end,
                start => start,
            };
            let side = |at: (Option<u64>, Option<u64>)| match at {
                (_, Some(_)) => "RIGHT",
                _ => "LEFT",
            };
            let comments = t.notes.iter().map(|n| {
                json!({"fullDatabaseId": n.id.to_string(), "state": "SUBMITTED", "body": n.body,
                    "createdAt": n.at, "author": author(&n.author)})
            });
            // GitHub names no line of an outdated thread.
            let outdated = p["head_sha"] != pr.head();
            json!({
                "id": t.id, "isResolved": t.resolved, "isOutdated": outdated,
                "path": p["new_path"], "line": (!outdated).then(|| end.1.or(end.0)).flatten(),
                "diffSide": side(end),
                "startLine": (!outdated && start != end).then(|| start.1.or(start.0)),
                "startDiffSide": (start != end).then(|| side(start)),
                "comments": {"nodes": comments.collect::<Vec<_>>()},
            })
        });
        let contexts = pr.jobs.iter().enumerate().map(|(n, (name, status))| {
            let (status, conclusion) = match *status {
                "success" => ("COMPLETED", Some("SUCCESS")),
                "failed" => ("COMPLETED", Some("FAILURE")),
                _ => ("IN_PROGRESS", None),
            };
            let url = format!("{WEB}/actions/runs/{}", pr.number * 100 + n as u64);
            json!({"name": name, "status": status, "conclusion": conclusion, "detailsUrl": url})
        });
        let extra = json!({
            "body": pr.description,
            "mergeStateStatus": match pr.blocker() {
                None => "CLEAN",
                Some("draft_status") => "DRAFT",
                Some("conflict") => "DIRTY",
                Some(_) => "BLOCKED",
            },
            "reviewRequests": {"nodes": requested
                .map(|r| json!({"requestedReviewer": author(r.0)})).collect::<Vec<_>>()},
            "latestReviews": {"nodes": latest.map(|r| json!({"author": author(r.0),
                "state": match r.1 {
                    Review::Approved => "APPROVED",
                    Review::Changes => "CHANGES_REQUESTED",
                    _ => "COMMENTED",
                }})).collect::<Vec<_>>()},
            "allCommits": {"nodes": pr.commits.iter().map(|c| json!({"commit": {
                "oid": c.sha, "messageHeadline": c.title, "committedDate": c.at,
                "author": {"name": c.author}}})).collect::<Vec<_>>()},
            "checks": {"nodes": [{"commit": {"statusCheckRollup": pr.ci.map(|_| json!({
                "contexts": {"nodes": contexts.collect::<Vec<_>>()}}))}}]},
            "comments": {"nodes": general.collect::<Vec<_>>()},
            "reviews": {"nodes": []},
            "reviewThreads": {"pageInfo": {"hasNextPage": false, "endCursor": null},
                "nodes": threads.collect::<Vec<_>>()},
        });
        if let (Some(node), Value::Object(extra)) = (node.as_object_mut(), extra) {
            node.extend(extra);
        }
        node
    }
}

fn github_state(ci: &str) -> &'static str {
    match ci {
        "success" => "SUCCESS",
        "failed" => "FAILURE",
        _ => "PENDING",
    }
}

fn note(thread: &Thread, note: &Note) -> Value {
    json!({"id": note.id, "type": if thread.resolvable() { "DiffNote" } else { "Note" },
        "body": note.body, "author": {"username": note.author}, "created_at": note.at,
        "system": false, "resolvable": thread.resolvable(), "resolved": thread.resolved,
        "position": thread.position})
}

fn discussion(thread: &Thread) -> Value {
    let notes: Vec<Value> = thread.notes.iter().map(|n| note(thread, n)).collect();
    json!({"id": thread.id, "individual_note": !thread.resolvable(), "notes": notes})
}

fn approvals(pr: &Pr) -> Value {
    let approved: Vec<Value> = (pr.reviewers.iter())
        .filter(|r| r.1 == Review::Approved)
        .map(|r| json!({"user": {"username": r.0}}))
        .collect();
    let mine = pr.state_of(ME) == Some(Review::Approved);
    json!({"user_can_approve": pr.author != ME && !mine, "user_has_approved": mine,
        "approved_by": approved})
}

#[derive(Clone, Copy)]
enum Kind {
    Gitlab,
    Github,
}

fn lock(world: &Mutex<World>) -> MutexGuard<'_, World> {
    world.lock().unwrap_or_else(PoisonError::into_inner)
}

fn start(world: &Arc<Mutex<World>>, kind: Kind) -> Host {
    let world = Arc::clone(world);
    Host::start(move |asked: &Asked| {
        let mut world = lock(&world);
        let (path, query) = asked.path.split_once('?').unwrap_or((&asked.path, ""));
        world.note(&asked.method, path);
        if asked.method == "POST"
            && let Some(word) = path.strip_prefix("/_do/")
        {
            let (status, body) = world.act(word);
            return Say::Json(status, body);
        }
        let slow = world.slow;
        let say = world.answer(kind, asked, path, query);
        match slow {
            true => Say::Late(SLOW, Box::new(say)),
            false => say,
        }
    })
}

/// Hands each connection to `[::1]:<port>` over to the host at `127.0.0.1:<port>`, which is
/// all [`Host`] listens on: `localhost` may resolve to `::1` first.
fn ipv6_door(port: &str) -> anyhow::Result<()> {
    let listener = TcpListener::bind(format!("[::1]:{port}"))?;
    let target = format!("127.0.0.1:{port}");
    std::thread::spawn(move || {
        for client in listener.incoming().flatten() {
            let Ok(host) = TcpStream::connect(&target) else {
                continue;
            };
            let (Ok(mut client_in), Ok(mut host_in)) = (client.try_clone(), host.try_clone())
            else {
                continue;
            };
            let (mut client_out, mut host_out) = (client, host);
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut client_in, &mut host_out);
                let _ = host_out.shutdown(std::net::Shutdown::Write);
            });
            std::thread::spawn(move || {
                let _ = std::io::copy(&mut host_in, &mut client_out);
                // An `offline` host closes without an answer; the client must see that too.
                let _ = client_out.shutdown(std::net::Shutdown::Write);
            });
        }
    });
    Ok(())
}

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let (mut repo, mut out) = (None, None);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--repo" => repo = args.next().map(PathBuf::from),
            "--out" => out = args.next().map(PathBuf::from),
            _ => bail!("usage: mkrew-fakeforge --repo <folder> --out <file>"),
        }
    }
    let (Some(repo), Some(out)) = (repo, out) else {
        bail!("usage: mkrew-fakeforge --repo <folder> --out <file>");
    };
    let mut sandbox = World::new(&repo)?;
    sandbox.log = Some(out.with_file_name("requests.log"));
    let world = Arc::new(Mutex::new(sandbox));
    let gitlab = start(&world, Kind::Gitlab);
    let github = start(&world, Kind::Github);
    // The daemon tells hosts apart by name, not by port: GitHub is `localhost`, so each
    // workspace links to its own account.
    let port = github.url.rsplit(':').next().unwrap_or_default();
    ipv6_door(port)?;
    let github_url = format!("http://localhost:{port}");
    let origin = format!("{}/acme/shop.git", gitlab.url);
    if git(&repo, &["remote", "set-url", "origin", &origin], None).is_err() {
        git(&repo, &["remote", "add", "origin", &origin], None)?;
    }
    let urls = json!({"gitlab": gitlab.url, "github": github_url});
    // Whole or not at all: the sandbox waits for this file.
    let part = out.with_extension("part");
    std::fs::write(&part, urls.to_string())?;
    std::fs::rename(&part, &out)?;
    loop {
        std::thread::park();
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpStream;

    use serde_json::{Value, json};

    use super::*;

    fn ask(host: &Host, method: &str, path: &str, body: Value) -> (u16, Value) {
        let address = host.url.trim_start_matches("http://");
        let mut stream = TcpStream::connect(address).unwrap();
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        let length = body.len();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: {address}\r\nContent-Length: {length}\r\n\r\n{body}"
        )
        .unwrap();
        // `Content-Length` bytes, as an HTTP client reads, never to the end of the stream: while
        // another test starts `git`, Windows may reset the connection after a complete answer.
        let mut reader = BufReader::new(stream);
        let (mut head, mut length) = (String::new(), 0);
        loop {
            let mut line = String::new();
            let read = reader.read_line(&mut line).unwrap();
            assert!(read > 0, "the answer ends inside its headers");
            if line.trim().is_empty() {
                break;
            }
            if let Some(value) = line.strip_prefix("Content-Length: ") {
                length = value.trim().parse().unwrap();
            }
            head.push_str(&line);
        }
        let mut text = vec![0; length];
        reader.read_exact(&mut text).unwrap();
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, serde_json::from_slice(&text).unwrap_or(Value::Null))
    }

    #[test]
    fn a_push_moves_a_thread_with_its_lines_and_outdates_one_whose_line_is_gone() {
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-q"], None).unwrap();
        let world = Arc::new(Mutex::new(World::new(repo.path()).unwrap()));
        let host = start(&world, Kind::Gitlab);
        let one = "/api/v4/projects/acme%2Fshop/merge_requests/12";
        let mr = ask(&host, "GET", one, Value::Null).1;
        // As the daemon sends a comment on one line: its number on one side, no `line_range`.
        let on_line = |key: &str, line: u32, head: &Value| {
            let base = &mr["diff_refs"]["base_sha"];
            let mut at = json!({"position_type": "text", "base_sha": base, "start_sha": base,
                "head_sha": head, "old_path": "src/order/client.rs",
                "new_path": "src/order/client.rs"});
            at[key] = line.into();
            at
        };
        // An added line that stays, and a removed one.
        for (key, line) in [("new_line", 11), ("old_line", 5)] {
            let body = json!({"body": "One line.", "position": on_line(key, line, &mr["sha"])});
            let discussions = format!("{one}/discussions");
            assert_eq!(ask(&host, "POST", &discussions, body).0, 201);
        }
        assert_eq!(ask(&host, "POST", "/_do/push", Value::Null).0, 200);
        let head = ask(&host, "GET", one, Value::Null).1["sha"].clone();
        let threads = ask(&host, "GET", &format!("{one}/discussions"), Value::Null).1;
        let at = |n: usize| &threads[n]["notes"][0]["position"];
        assert_eq!(at(0)["head_sha"], head);
        assert_eq!(
            (
                &at(0)["line_range"]["start"]["new_line"],
                &at(0)["new_line"]
            ),
            (&json!(15), &json!(16))
        );
        assert_ne!(at(1)["head_sha"], head);
        assert_eq!(at(1)["new_line"], 3);
        assert_eq!(at(3), &on_line("new_line", 10, &head));
        assert_eq!(at(4), &on_line("old_line", 5, &head));
    }

    #[test]
    fn a_cut_write_arrives_without_its_answer_and_a_refused_verdict_is_refused_once() {
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-q"], None).unwrap();
        let world = Arc::new(Mutex::new(World::new(repo.path()).unwrap()));
        let host = start(&world, Kind::Gitlab);
        let one = "/api/v4/projects/acme%2Fshop/merge_requests/13";
        let approve = format!("{one}/approve");
        assert_eq!(
            ask(&host, "POST", "/_do/refuse-verdict", Value::Null).0,
            200
        );
        assert_eq!(ask(&host, "POST", &approve, Value::Null).0, 422);
        assert_eq!(ask(&host, "POST", &approve, Value::Null).0, 201);

        let drafts = format!("{one}/draft_notes");
        ask(&host, "POST", &drafts, json!({"note": "Cap the wait."}));
        ask(&host, "POST", "/_do/cut-write", Value::Null);
        // No answer comes: the connection just closes.
        let address = host.url.trim_start_matches("http://");
        let mut stream = TcpStream::connect(address).unwrap();
        write!(
            stream,
            "POST {drafts}/bulk_publish HTTP/1.1\r\nHost: {address}\r\nContent-Length: 0\r\n\r\n"
        )
        .unwrap();
        let mut answer = Vec::new();
        let _ = stream.read_to_end(&mut answer);
        assert!(answer.is_empty());
        assert_eq!(ask(&host, "GET", &drafts, Value::Null).1, json!([]));
    }

    #[test]
    fn the_script_answers_what_a_review_needs() {
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-q"], None).unwrap();
        let world = Arc::new(Mutex::new(World::new(repo.path()).unwrap()));
        let host = start(&world, Kind::Gitlab);
        let get = |path: &str| {
            let (status, body) = ask(&host, "GET", path, Value::Null);
            assert_eq!(status, 200, "{path}");
            body
        };
        assert_eq!(get("/api/v4/version")["version"], "17.1.0");
        assert_eq!(get("/api/v4/user")["username"], "lan");
        let mrs = "/api/v4/projects/acme%2Fshop/merge_requests";
        let list = get(&format!("{mrs}?state=opened&per_page=100"));
        assert_eq!(list.as_array().unwrap().len(), 6);
        let one = format!("{mrs}/12");
        let mr = get(&one);
        assert_eq!(mr["title"], "Add retry to the order client");
        let head = mr["sha"].as_str().unwrap();
        assert_eq!(head.len(), 40);
        assert_eq!(get(&format!("{one}/draft_notes?per_page=100")), json!([]));
        let note = json!({"note": "Cap the wait, please."});
        let (status, _) = ask(&host, "POST", &format!("{one}/draft_notes"), note);
        assert_eq!(status, 201);
        let publish = format!("{one}/draft_notes/bulk_publish");
        assert_eq!(ask(&host, "POST", &publish, Value::Null).0, 204);
        assert_eq!(get(&format!("{one}/draft_notes")), json!([]));
        let discussions = get(&format!("{one}/discussions?per_page=100")).to_string();
        assert!(
            discussions.contains("Cap the wait, please."),
            "{discussions}"
        );
    }

    fn sandbox() -> (tempfile::TempDir, Arc<Mutex<World>>, Host) {
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-q"], None).unwrap();
        let world = Arc::new(Mutex::new(World::new(repo.path()).unwrap()));
        let host = start(&world, Kind::Gitlab);
        (repo, world, host)
    }

    #[test]
    fn a_branch_that_is_there_already_is_not_overwritten() {
        let repo = tempfile::tempdir().unwrap();
        git(repo.path(), &["init", "-q"], None).unwrap();
        let mut mine = String::new();
        let files: Files<'_> = &[("mine.txt", Some("mine\n"))];
        commit(
            &mut mine,
            ("refs/heads/order-retry", None),
            ("minh", 1),
            "Mine",
            files,
        );
        git(repo.path(), &["fast-import", "--quiet"], Some(&mine)).unwrap();
        let head = ["rev-parse", "refs/heads/order-retry"];
        let before = git(repo.path(), &head, None).unwrap();
        assert!(World::new(repo.path()).is_err());
        assert_eq!(git(repo.path(), &head, None).unwrap(), before);
    }

    #[test]
    fn a_range_from_a_removed_line_keeps_one_number_per_side() {
        let mut at = json!({"head_sha": "a", "new_line": 2, "line_range": {
            "start": {"type": "old", "old_line": 7},
            "end": {"type": "new", "new_line": 2}}});
        follow(&mut at, &["one", "two"], &["zero", "one", "two"], "b");
        assert_eq!(
            at,
            json!({"head_sha": "b", "new_line": 3, "line_range": {
                "start": {"type": "old", "old_line": 7},
                "end": {"type": "new", "new_line": 3}}})
        );
    }

    #[test]
    fn hosts_are_as_strict_as_the_real_ones() {
        let (_repo, world, host) = sandbox();
        let approve = "/api/v4/projects/acme%2Fshop/merge_requests/12/approve";
        let old = json!({"sha": "0000"});
        assert_eq!(ask(&host, "POST", approve, old).0, 409);
        assert_eq!(ask(&host, "POST", "/_do/push", Value::Null).0, 200);
        let world = lock(&world);
        let pr = &world.prs[0];
        let threads = &world.github_detail(pr)["reviewThreads"]["nodes"];
        let outdated: Vec<&Value> = (threads.as_array().unwrap().iter())
            .filter(|t| t["isOutdated"] == true)
            .collect();
        assert!(!outdated.is_empty());
        for thread in outdated {
            assert_eq!(
                (&thread["line"], &thread["startLine"]),
                (&Value::Null, &Value::Null)
            );
        }
    }

    #[test]
    fn the_control_words_close_ask_and_slow_and_requests_are_logged() {
        let (repo, world, host) = sandbox();
        let log = repo.path().join("requests.log");
        lock(&world).log = Some(log.clone());
        let mrs = "/api/v4/projects/acme%2Fshop/merge_requests";
        let act = |word: &str| assert_eq!(ask(&host, "POST", word, Value::Null).0, 200);
        let open = || ask(&host, "GET", &format!("{mrs}?state=opened"), Value::Null).1;
        act("/_do/close");
        assert_eq!(open().as_array().unwrap().len(), 5);
        let closed = ask(&host, "GET", &format!("{mrs}/14"), Value::Null).1;
        assert_eq!(closed["state"], "closed");

        act("/_do/ask-review");
        lock(&world).prs[0].reviewed(Review::Approved);
        act("/_do/ask-review");
        assert!(lock(&world).prs[0].state_of(ME) == Some(Review::Waiting));

        act("/_do/slow");
        let started = std::time::Instant::now();
        open();
        assert!(started.elapsed() >= SLOW);
        // Two at once each take their 2 s, not one after the other.
        let started = std::time::Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(open);
            open();
        });
        assert!(started.elapsed() < SLOW * 2, "{:?}", started.elapsed());
        act("/_do/fast");
        let started = std::time::Instant::now();
        open();
        assert!(started.elapsed() < SLOW);

        let text = std::fs::read_to_string(log).unwrap();
        assert!(
            text.contains("GET /api/v4/projects/acme%2Fshop/merge_requests/14\n"),
            "{text}"
        );
        assert!(!text.contains('?'), "{text}");
    }

    #[test]
    fn pull_request_15_has_a_binary_file_and_a_second_text_file() {
        let (repo, _world, _host) = sandbox();
        let range = "refs/fakeforge/main..refs/heads/delivery-date";
        let args = ["log", "--numstat", "--format=", range];
        let stats = git(repo.path(), &args, None).unwrap();
        assert_eq!(stats.lines().count(), 3, "{stats}");
        assert!(stats.contains("-\t-\tassets/parcel.png"), "{stats}");
    }
}
