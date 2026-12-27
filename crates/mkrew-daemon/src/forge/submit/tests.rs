//! The sender against stateful fake hosts: what counts is what others would see.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard};

use mkrew_protocol::{
    AccountState, CiState, ForgeAccount, ForgeKind, LineRef, PrAnchor, PrDetail, PrDraft, PrLimits,
    PrRef, PrReview, PrState, PrSummary, Secret, SendState, TokenSource, Verdict,
};
use mkrew_store::{Store, StoredReview};
use serde_json::{Value, json};
use ulid::Ulid;

use super::*;
use crate::db::secret::{MemoryStore, SecretStore, forge_account};
use crate::forge::fake::{Asked, Host, Say};
use crate::session::Hub;

/// The clock of a host that is `behind` ms behind this computer.
fn clock(behind: i64) -> chrono::DateTime<chrono::Utc> {
    chrono::Utc::now() - chrono::TimeDelta::milliseconds(behind)
}

fn now() -> String {
    clock(0).to_rfc3339()
}

/// What goes wrong with one write; `Before` = the host did not act, `After` = it did.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fail {
    CutBefore,
    CutAfter,
    ErrorBefore,
    ErrorAfter,
    Limited,
    Offline,
}

/// Keeps draft notes, published notes, the approval and the review state. `fail` = the write
/// (counted from 1) that goes wrong, and how. `refuse` = the text of a note that is answered
/// with 400.
#[derive(Default)]
struct Server {
    next: u64,
    drafts: Vec<(u64, Value)>,
    notes: Vec<Value>,
    approved: u32,
    changes_requested: u32,
    writes: u32,
    fail: Option<(u32, Fail)>,
    refuse: Option<String>,
    head: Option<&'static str>,
    behind: i64,
    /// A deleted draft note is answered with 404.
    vanish: bool,
    /// The draft notes cannot be listed.
    no_list: bool,
    /// The notes never end.
    endless: bool,
    /// The answers have no `Date` header.
    undated: bool,
    /// `bulk_publish` is answered with 400.
    refuse_publish: bool,
    /// The next `bulk_publish` publishes its first note only and answers 500.
    half_publish: bool,
    /// The next `bulk_publish` is answered by a page with 200; nothing is published.
    page_publish: bool,
}

/// A position as GitLab answers it for a note that has none.
fn no_position() -> Value {
    json!({"position_type": "text", "old_path": null, "new_path": null,
        "old_line": null, "new_line": null, "line_range": null})
}

impl Server {
    /// Like GitLab, a published note loses its quick actions.
    fn publish(&mut self, draft: Value) {
        let body: Vec<&str> = (draft["note"].as_str().unwrap().lines())
            .filter(|line| !line.starts_with('/'))
            .collect();
        self.notes.push(
            json!({"body": body.join("\n"), "position": draft["position"],
            "author": {"username": "lan"}, "system": false,
            "created_at": clock(self.behind).to_rfc3339()}),
        );
    }

    /// The user publishes the pending comments on the web.
    fn publish_all(&mut self) {
        for (_, draft) in std::mem::take(&mut self.drafts) {
            self.publish(draft);
        }
    }

    fn answer(&mut self, asked: &Asked) -> Say {
        let path = asked.path.split('?').next().unwrap();
        let write = asked.method != "GET";
        self.writes += u32::from(write);
        let fail = (self.fail)
            .filter(|(n, _)| write && *n == self.writes)
            .map(|(_, fail)| fail);
        match fail {
            Some(Fail::CutBefore) => return Say::Cut(Value::Null),
            Some(Fail::ErrorBefore) => return Say::Json(500, json!({})),
            Some(Fail::Limited) => {
                return Say::Head(429, vec![("retry-after", "0".into())], json!({}));
            }
            _ => {}
        }
        let (status, body) = self.act(asked, path);
        match fail {
            Some(Fail::CutAfter) => return Say::Cut(body),
            Some(Fail::ErrorAfter) => return Say::Json(500, body),
            _ => {}
        }
        // Offline from the request before the write on.
        if self.fail == Some((self.writes + 1, Fail::Offline))
            && (write || path.ends_with("draft_notes"))
        {
            self.fail = None;
            return Say::Away(status, body);
        }
        let mut headers = Vec::new();
        if !self.undated {
            headers.push(("date", clock(self.behind).to_rfc2822()));
        }
        if self.endless && path.ends_with("/notes") {
            headers.push(("x-next-page", "2".into()));
        }
        Say::Head(status, headers, body)
    }

    fn act(&mut self, asked: &Asked, path: &str) -> (u16, Value) {
        match (asked.method.as_str(), path.rsplit('/').next().unwrap()) {
            ("GET", "draft_notes") if self.no_list => (500, json!({})),
            ("GET", "draft_notes") => (
                200,
                json!(
                    self.drafts
                        .iter()
                        .map(|(id, draft)| {
                            let mut draft = draft.clone();
                            draft["id"] = json!(id);
                            if draft["position"].is_null() {
                                draft["position"] = no_position();
                            }
                            draft
                        })
                        .collect::<Vec<_>>()
                ),
            ),
            ("GET", "notes") if self.endless => (
                200,
                json!([{"body": "chatter", "author": {"username": "hoa"}, "created_at": now()}]),
            ),
            // Newest first.
            ("GET", "notes") => (200, json!(self.notes.iter().rev().collect::<Vec<_>>())),
            ("GET", "approvals") => (
                200,
                json!({"user_has_approved": self.approved > 0, "user_can_approve": true}),
            ),
            ("GET", "reviewers") => {
                let state = if self.changes_requested > 0 {
                    "requested_changes"
                } else {
                    "unreviewed"
                };
                (200, json!([{"user": {"username": "lan"}, "state": state}]))
            }
            ("GET", "12") => (200, json!({"sha": self.head.unwrap_or("h1")})),
            ("POST", "draft_notes") if asked.body["note"].as_str() == self.refuse.as_deref() => {
                (400, json!({"message": "position is invalid"}))
            }
            ("POST", "draft_notes") => {
                self.next += 1;
                self.drafts.push((self.next, asked.body.clone()));
                (201, json!({"id": self.next}))
            }
            ("DELETE", id) => {
                self.drafts.retain(|(have, _)| have.to_string() != id);
                (if self.vanish { 404 } else { 204 }, Value::Null)
            }
            ("POST", "bulk_publish") if self.refuse_publish => {
                (400, json!({"message": "cannot publish"}))
            }
            ("POST", "bulk_publish") if std::mem::take(&mut self.page_publish) => {
                (200, json!("<html>"))
            }
            ("POST", "bulk_publish") if std::mem::take(&mut self.half_publish) => {
                let (_, first) = self.drafts.remove(0);
                self.publish(first);
                (500, json!({}))
            }
            ("POST", "bulk_publish") => {
                self.publish_all();
                (204, Value::Null)
            }
            ("POST", "approve") if self.approved > 0 => {
                (401, json!({"message": "401 Unauthorized"}))
            }
            ("POST", "approve") => {
                self.approved += 1;
                (201, json!({}))
            }
            ("POST", "graphql") => {
                self.changes_requested += 1;
                (
                    200,
                    json!({"data": {"mergeRequestRequestChanges": {"errors": []}}}),
                )
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    /// The published comments as (text, line), sorted.
    fn published(&self) -> Vec<(String, Option<u64>)> {
        let mut all: Vec<_> = self
            .notes
            .iter()
            .map(|n| {
                let body = n["body"].as_str().unwrap().to_owned();
                (body, n["position"]["new_line"].as_u64())
            })
            .collect();
        all.sort();
        all
    }
}

/// GitHub's reviews of the pull request, each with its comments. `cut` = the answer of the first
/// review that is posted is lost.
#[derive(Default)]
struct Reviews {
    all: Vec<(Value, Value)>,
    cut: bool,
    pending: bool,
    behind: i64,
    undated: bool,
    /// The next review that is posted is answered by a page with 200; the host does not act.
    page: bool,
    /// What goes wrong with the next review that is posted; the host does not act.
    fail: Option<Fail>,
}

impl Reviews {
    fn answer(&mut self, asked: &Asked) -> Say {
        let path = asked.path.split('?').next().unwrap();
        let tail = path.strip_prefix("/repos/acme/shop/pulls/12/reviews");
        let body = match (asked.method.as_str(), path, tail) {
            ("GET", "/user", _) => json!({"login": "lan"}),
            ("POST", "/graphql", _) => {
                let body = json!({"data": {"repository": {"pullRequest": {"headRefOid": "h1"}}}});
                if self.fail == Some(Fail::Offline) {
                    self.fail = None;
                    return Say::Away(200, body);
                }
                body
            }
            ("POST", _, Some("")) if self.fail.is_some() => {
                return match self.fail.take() {
                    Some(Fail::ErrorBefore) => Say::Json(500, json!({})),
                    Some(Fail::Limited) => {
                        Say::Head(429, vec![("retry-after", "0".into())], json!({}))
                    }
                    _ => Say::Cut(Value::Null),
                };
            }
            ("GET", _, Some("")) => json!(self.all.iter().map(|(r, _)| r).collect::<Vec<_>>()),
            ("GET", _, Some(comments)) => {
                let id: usize = comments.split('/').nth(1).unwrap().parse().unwrap();
                self.all[id].1.clone()
            }
            ("POST", _, Some("")) if std::mem::take(&mut self.page) => json!("<html>"),
            ("POST", _, Some("")) if self.pending => {
                return Say::Json(
                    422,
                    json!({"message": "Unprocessable Entity",
                        "errors": ["User can only have one pending review per pull request"]}),
                );
            }
            ("POST", _, Some("")) => {
                let state = match asked.body["event"].as_str().unwrap() {
                    "APPROVE" => "APPROVED",
                    "REQUEST_CHANGES" => "CHANGES_REQUESTED",
                    _ => "COMMENTED",
                };
                let id = self.all.len();
                let review = json!({"id": id, "user": {"login": "lan"}, "state": state,
                    "commit_id": asked.body["commit_id"],
                    "submitted_at": clock(self.behind).to_rfc3339(),
                    "body": asked.body["body"].as_str().unwrap_or("")});
                self.all.push((review, asked.body["comments"].clone()));
                if std::mem::take(&mut self.cut) {
                    return Say::Cut(Value::Null);
                }
                json!({"id": id})
            }
            other => panic!("unexpected {other:?}"),
        };
        if self.undated {
            return Say::Json(200, body);
        }
        let date = clock(self.behind).to_rfc2822();
        Say::Head(200, vec![("date", date)], body)
    }
}

fn detail(pr: &PrRef) -> PrDetail {
    PrDetail {
        summary: PrSummary {
            pr: pr.clone(),
            title: "Add retry".into(),
            author: Some("minh".into()),
            url: String::new(),
            state: PrState::Open,
            draft: false,
            source_branch: "retry".into(),
            target_branch: "main".into(),
            head: "h1".into(),
            updated_at: 0,
            ci: CiState::None,
            open_threads: None,
            needs_me: true,
            mine: false,
        },
        description: String::new(),
        base_sha: "b1".into(),
        start_sha: "s1".into(),
        reviewers: vec![],
        jobs: vec![],
        commits: vec![],
        threads: vec![],
        limits: PrLimits::default(),
        loaded_at: 0,
        reviewed_head: None,
        checkout_task: None,
    }
}

fn anchor(start: u32, end: u32) -> PrAnchor {
    let line = |n| LineRef {
        old: None,
        new: Some(n),
    };
    PrAnchor {
        old_path: "src/pay.rs".into(),
        new_path: "src/pay.rs".into(),
        start: line(start),
        end: line(end),
        start_at: None,
        end_at: None,
    }
}

fn draft(body: &str, line: Option<u32>) -> PrDraft {
    PrDraft {
        id: Ulid::new(),
        author: "user".into(),
        body: body.into(),
        finished: true,
        anchor: line.map(|n| anchor(n, n)),
        quote: String::new(),
        head: "h1".into(),
        diff_hash: None,
        outdated: false,
    }
}

struct Case<S> {
    dir: tempfile::TempDir,
    accounts: Arc<Accounts>,
    host: Host,
    server: Arc<Mutex<S>>,
    pr: PrRef,
}

impl<S: Send + 'static> Case<S> {
    fn new(kind: ForgeKind, server: S, answer: fn(&mut S, &Asked) -> Say) -> Self {
        let server = Arc::new(Mutex::new(server));
        let script = Arc::clone(&server);
        let host = Host::start(move |asked| answer(&mut script.lock().unwrap(), asked));
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        let secrets = Arc::new(MemoryStore::default());
        let account = ForgeAccount {
            id: Ulid::new(),
            kind,
            base_url: host.url.clone(),
            login: "lan".into(),
            version: Some("17.1.0".into()),
            source: TokenSource::Keyring,
            created_at: 1,
            state: AccountState::Ok,
            message: None,
            synced_at: None,
        };
        store.add_forge_account(&account).unwrap();
        secrets
            .set(&forge_account(account.id), &Secret("t".into()))
            .unwrap();
        let pr = PrRef {
            account_id: account.id,
            path: "acme/shop".into(),
            number: 12,
        };
        store.save_pr_detail(&detail(&pr)).unwrap();
        let accounts = Accounts::new(Arc::new(Hub::new(store)), secrets);
        // Only the tests of the settle time wait.
        accounts.settle_ms.store(0, Ordering::Relaxed);
        Self {
            dir,
            accounts,
            host,
            server,
            pr,
        }
    }

    fn save(&self, draft: PrDraft) -> Ulid {
        let id = draft.id;
        self.accounts
            .hub
            .store()
            .save_pr_draft(&self.pr, &draft)
            .unwrap();
        id
    }

    /// At new line 12 of `src/pay.rs`.
    fn draft(&self, body: &str) -> Ulid {
        self.save(draft(body, Some(12)))
    }

    fn edit(&self, id: Ulid, body: &str) {
        let store = self.accounts.hub.store();
        let mut draft = store.pr_draft(&self.pr, id).unwrap().unwrap();
        draft.body = body.into();
        store.save_pr_draft(&self.pr, &draft).unwrap();
    }

    fn review(&self, summary: &str, verdict: Verdict) {
        self.accounts
            .hub
            .store()
            .set_pr_review(&self.pr, summary, verdict)
            .unwrap();
    }

    fn submit(&self) -> Result<PrReview> {
        self.submit_at("h1")
    }

    fn submit_at(&self, head: &str) -> Result<PrReview> {
        submit(&self.accounts, &self.pr, head, 0)
    }

    fn settle(&self, ms: i64) {
        self.accounts.settle_ms.store(ms, Ordering::Relaxed);
    }

    /// As a send that started at `at` and stopped.
    fn begin(&self, at: i64) {
        self.accounts
            .hub
            .store()
            .begin_send(&self.pr, "h1", "b1", "s1", at)
            .unwrap();
    }

    /// As a draft note that was saved and has left the list.
    fn staged(&self, id: Ulid, server_id: &str) {
        self.accounts
            .hub
            .store()
            .set_draft_server_id(id, Some(server_id))
            .unwrap();
    }

    fn stored(&self) -> StoredReview {
        self.accounts.hub.store().pr_review(&self.pr).unwrap()
    }

    fn reviewed_head(&self) -> Option<String> {
        let detail = self.accounts.hub.store().pr_detail(&self.pr).unwrap();
        detail.unwrap().reviewed_head
    }

    fn server(&self) -> MutexGuard<'_, S> {
        self.server.lock().unwrap()
    }

    /// Makes the store fail at `when`, until the returned connection runs `DROP TRIGGER fail`.
    fn break_store(&self, when: &str) -> rusqlite::Connection {
        let db = rusqlite::Connection::open(self.dir.path().join("mkrew.db")).unwrap();
        db.execute_batch(&format!(
            "CREATE TRIGGER fail BEFORE {when} BEGIN SELECT RAISE(ABORT, 'disk full'); END"
        ))
        .unwrap();
        db
    }
}

impl Case<Server> {
    fn gitlab(server: Server) -> Self {
        Self::new(ForgeKind::Gitlab, server, Server::answer)
    }
}

impl Case<Reviews> {
    fn github(reviews: Reviews) -> Self {
        Self::new(ForgeKind::Github, reviews, Reviews::answer)
    }

    fn posted(&self) -> Vec<Asked> {
        self.host
            .asked()
            .into_iter()
            .filter(|a| a.method == "POST" && a.path.ends_with("/reviews"))
            .collect()
    }
}

/// The comments of a review, as (text, line), and its summary.
type Written = (&'static [(&'static str, Option<u32>)], &'static str);

const PLAIN: Written = (&[("one", Some(12)), ("two", Some(13))], "Looks good");

#[test]
fn every_failed_write_then_a_retry_sends_each_comment_once() {
    const FAILS: [Fail; 6] = [
        Fail::CutBefore,
        Fail::CutAfter,
        Fail::ErrorBefore,
        Fail::ErrorAfter,
        Fail::Limited,
        Fail::Offline,
    ];
    let sets: [Written; 3] = [
        PLAIN,
        // A comment without lines that says what the summary says.
        (&[("Looks good", None), ("one", Some(12))], "Looks good"),
        (&[("same", Some(12)), ("same", Some(13))], "Looks good"),
    ];
    for ((comments, summary), verdict) in sets
        .into_iter()
        .flat_map(|set| [(set, Verdict::Approve), (set, Verdict::RequestChanges)])
    {
        let mut wanted: Vec<(String, Option<u64>)> = comments
            .iter()
            .map(|(body, line)| ((*body).to_owned(), line.map(u64::from)))
            .chain([(summary.to_owned(), None)])
            .collect();
        wanted.sort();
        // The comments, the summary, publish, the verdict.
        let writes = comments.len() as u32 + 3;
        for (n, fail) in (1..=writes).flat_map(|n| FAILS.map(|fail| (n, fail))) {
            // The other sets are about matching, so about writes the host carried out.
            if comments != PLAIN.0 && !matches!(fail, Fail::CutAfter | Fail::ErrorAfter) {
                continue;
            }
            // The verdicts differ at the last write only.
            if verdict == Verdict::RequestChanges && n != writes {
                continue;
            }
            // A refused connect takes seconds on Windows. Writes 2 and 3 are alike.
            if fail == Fail::Offline && (verdict != Verdict::Approve || n == 3) {
                continue;
            }
            let at = format!("write {n} {fail:?}, {comments:?}, {verdict:?}");
            let case = Case::gitlab(Server {
                fail: Some((n, fail)),
                ..Server::default()
            });
            for (body, line) in comments {
                case.save(draft(body, *line));
            }
            case.review(summary, verdict);
            assert!(case.submit().is_err(), "{at}");
            let state = match fail {
                // Nothing on the host yet, or only the verdict is missing.
                Fail::Limited | Fail::Offline if n == 1 => SendState::Draft,
                Fail::Limited | Fail::Offline if n == writes => SendState::Partial,
                _ => SendState::Unknown,
            };
            assert_eq!(case.stored().review.state, state, "{at}");
            if fail == Fail::Offline {
                case.host.back();
            }
            case.server().fail = None;
            case.submit().unwrap();
            let server = case.server();
            assert_eq!(server.published(), wanted, "{at}");
            assert_eq!(server.drafts.len(), 0, "{at}");
            assert_eq!(server.approved + server.changes_requested, 1, "{at}");
            assert_eq!(case.stored().review.drafts, [], "{at}");
            assert_eq!(case.reviewed_head().as_deref(), Some("h1"), "{at}");
        }
    }
}

#[test]
fn a_cut_withdraw_loses_nothing_and_posts_nothing_twice() {
    const BODIES: [&str; 3] = ["one", "two", "three"];
    // The second or the third note is refused; one or two notes are taken back.
    const FAILS: [Fail; 5] = [
        Fail::CutBefore,
        Fail::CutAfter,
        Fail::ErrorBefore,
        Fail::Limited,
        Fail::Offline,
    ];
    for (refused, fail) in [1, 2]
        .into_iter()
        .flat_map(|refused| FAILS.map(|fail| (refused, fail)))
    {
        for delete in 0..refused {
            for user_edits in [false, true] {
                // A refused connect takes seconds on Windows: once is enough.
                if fail == Fail::Offline && (refused, user_edits) != (1, false) {
                    continue;
                }
                let at = format!("refused {refused}, {fail:?} {delete}, edit {user_edits}");
                let case = Case::gitlab(Server {
                    refuse: Some(BODIES[refused].into()),
                    // The notes taken, the refused one, then the deletes.
                    fail: Some(((refused + 2 + delete) as u32, fail)),
                    ..Server::default()
                });
                let ids: Vec<Ulid> = BODIES.iter().map(|body| case.draft(body)).collect();
                case.review("Looks good", Verdict::Comment);
                assert!(case.submit().is_err(), "{at}");
                assert_eq!(case.stored().review.state, SendState::Unknown, "{at}");
                if fail == Fail::Offline {
                    case.host.back();
                }
                let mut wanted = BODIES;
                if user_edits {
                    assert!(case.submit().is_err(), "{at}");
                    let stored = case.stored();
                    assert_eq!(
                        (stored.review.state, stored.server_ids.len()),
                        (SendState::Draft, 0),
                        "{at}"
                    );
                    assert_eq!(case.server().drafts.len(), 0, "{at}");
                    case.edit(ids[refused], "better");
                    wanted[refused] = "better";
                } else {
                    case.server().refuse = None;
                }
                case.submit().unwrap();
                let mut wanted: Vec<(String, Option<u64>)> = wanted
                    .iter()
                    .map(|body| ((*body).to_owned(), Some(12)))
                    .chain([("Looks good".to_owned(), None)])
                    .collect();
                wanted.sort();
                assert_eq!(case.server().published(), wanted, "{at}");
                assert_eq!(case.server().drafts.len(), 0, "{at}");
            }
        }
    }
}

#[test]
fn a_refused_approval_keeps_only_the_verdict_to_send() {
    let case = Case::gitlab(Server {
        approved: 1,
        ..Server::default()
    });
    case.draft("one");
    case.review("", Verdict::Approve);
    assert!(case.submit().is_err());
    let stored = case.stored().review;
    assert_eq!((stored.state, stored.drafts.len()), (SendState::Partial, 0));
    assert!(
        stored
            .message
            .unwrap()
            .starts_with("Comments sent. Approve failed")
    );
    assert_eq!(case.server().notes.len(), 1);
    assert_eq!(case.reviewed_head(), None, "the verdict has not arrived");
    let account = &case.accounts.accounts().unwrap()[0];
    assert_eq!(
        account.state,
        AccountState::Ok,
        "a 401 of approve is no lost sign-in"
    );
    case.server().approved = 0;
    let writes = case.server().writes;
    case.submit().unwrap();
    assert_eq!(case.server().writes, writes + 1, "only the verdict");
    assert_eq!(case.server().notes.len(), 1);
    assert_eq!(case.reviewed_head().as_deref(), Some("h1"));
}

#[test]
fn a_refused_note_takes_the_others_back_so_an_edit_counts() {
    let case = Case::gitlab(Server {
        refuse: Some("two".into()),
        ..Server::default()
    });
    let one = case.draft("one");
    case.draft("two");
    assert!(case.submit().is_err());
    let stored = case.stored();
    assert_eq!(
        (stored.review.state, stored.server_ids.len()),
        (SendState::Draft, 0)
    );
    assert_eq!(case.server().drafts.len(), 0);
    case.edit(one, "one, better");
    case.server().refuse = None;
    case.submit().unwrap();
    let bodies: Vec<_> = case
        .server()
        .notes
        .iter()
        .map(|n| n["body"].clone())
        .collect();
    assert_eq!(bodies, ["one, better", "two"]);
}

#[test]
fn a_refused_note_of_a_partial_review_takes_the_others_back_too() {
    let case = Case::gitlab(Server {
        approved: 1,
        ..Server::default()
    });
    case.review("", Verdict::Approve);
    case.draft("sent");
    assert!(case.submit().is_err());
    let one = case.draft("one");
    case.draft("two");
    case.server().refuse = Some("two".into());
    assert!(case.submit().is_err());
    let stored = case.stored();
    assert_eq!(
        (stored.review.state, stored.server_ids.len()),
        (SendState::Partial, 0)
    );
    // The new comments were not sent: the message must not say so.
    let message = stored.review.message.unwrap();
    assert!(!message.starts_with("Comments sent"), "{message}");
    assert_eq!(case.server().drafts.len(), 0);
    case.edit(one, "one, better");
    case.server().refuse = None;
    case.server().approved = 0;
    case.submit().unwrap();
    let wanted = ["one, better", "sent", "two"].map(|body| (body.to_owned(), Some(12)));
    assert_eq!(case.server().published(), wanted);
}

#[test]
fn only_my_note_at_the_same_place_and_time_stands_for_a_gone_draft_note() {
    for (seconds_before, line, author, undated, wanted) in [
        (0, 12, "lan", false, 1),
        // Within the tolerance, and just out of it: with the clock of the host, and without.
        (30, 12, "lan", false, 1),
        (120, 12, "lan", false, 2),
        (240, 12, "lan", true, 1),
        (360, 12, "lan", true, 2),
        (0, 13, "lan", false, 2),
        (0, 12, "hoa", false, 2),
    ] {
        let mut server = Server {
            undated,
            ..Server::default()
        };
        server.publish(json!({"note": "one", "position": {
            "old_path": "src/pay.rs", "new_path": "src/pay.rs", "new_line": line}}));
        server.notes[0]["created_at"] = json!(clock(seconds_before * 1000).to_rfc3339());
        server.notes[0]["author"]["username"] = json!(author);
        let case = Case::gitlab(server);
        let one = case.draft("one");
        case.begin(crate::server::now_ms());
        case.staged(one, "41");
        case.submit().unwrap();
        let notes = case.server().notes.len();
        assert_eq!(notes, wanted, "{seconds_before} s, line {line}, {author}");
    }
}

#[test]
fn one_note_stands_for_one_draft_only() {
    let mut server = Server::default();
    server.publish(json!({"note": "same", "position": {
        "old_path": "src/pay.rs", "new_path": "src/pay.rs", "new_line": 12}}));
    let case = Case::gitlab(server);
    let (one, two) = (case.draft("same"), case.draft("same"));
    case.begin(crate::server::now_ms());
    case.staged(one, "41");
    case.staged(two, "42");
    case.submit().unwrap();
    assert_eq!(case.server().notes.len(), 2);
}

#[test]
fn a_published_note_the_host_rewrote_is_not_sent_again() {
    // Two draft notes, then the publish whose answer is lost.
    let case = Case::gitlab(Server {
        fail: Some((3, Fail::CutAfter)),
        ..Server::default()
    });
    case.draft("/label ~bug\nwhy");
    case.draft("and");
    assert!(case.submit().is_err());
    case.submit().unwrap();
    let wanted = ["and", "why"].map(|body| (body.to_owned(), Some(12)));
    assert_eq!(case.server().published(), wanted);
    assert_eq!(case.stored().review.drafts, []);
}

#[test]
fn a_publish_no_note_shows_decides_nothing() {
    // Rewritten by the host; and never run, the pending note deleted on the web.
    for (body, fail) in [
        ("/label ~bug\nwhy", Fail::CutAfter),
        ("why", Fail::CutBefore),
    ] {
        let case = Case::gitlab(Server {
            fail: Some((2, fail)),
            ..Server::default()
        });
        case.draft(body);
        assert!(case.submit().is_err());
        case.server().drafts.clear();
        let writes = case.server().writes;
        let error = case.submit().unwrap_err().to_string();
        assert!(error.contains("cannot tell"), "{error}");
        let stored = case.stored().review;
        assert_eq!(
            (stored.state, stored.drafts.len(), stored.message),
            (SendState::Unknown, 1, Some(error))
        );
        assert_eq!(case.server().writes, writes, "{fail:?}");
    }
}

#[test]
fn a_publish_that_stopped_half_way_sends_the_rest_once() {
    let case = Case::gitlab(Server {
        half_publish: true,
        ..Server::default()
    });
    case.draft("one");
    case.draft("two");
    assert!(case.submit().is_err());
    assert_eq!(case.stored().review.state, SendState::Unknown);
    case.submit().unwrap();
    let wanted = ["one", "two"].map(|body| (body.to_owned(), Some(12)));
    assert_eq!(case.server().published(), wanted);
}

#[test]
fn a_refused_publish_takes_the_notes_back() {
    let case = Case::gitlab(Server {
        refuse_publish: true,
        ..Server::default()
    });
    case.draft("one");
    case.draft("two");
    assert!(case.submit().is_err());
    let stored = case.stored();
    assert_eq!(
        (stored.review.state, stored.server_ids.len()),
        (SendState::Draft, 0)
    );
    assert_eq!(case.server().drafts.len(), 0);
    case.server().refuse_publish = false;
    case.submit().unwrap();
    let wanted = ["one", "two"].map(|body| (body.to_owned(), Some(12)));
    assert_eq!(case.server().published(), wanted);
}

#[test]
fn a_publish_that_never_reached_the_host_is_not_counted_as_run() {
    // One draft note, then a publish the host turns away.
    let case = Case::gitlab(Server {
        fail: Some((2, Fail::Limited)),
        ..Server::default()
    });
    case.draft("one");
    assert!(case.submit().is_err());
    // The user deletes the pending note on the web: the comment is made again.
    case.server().drafts.clear();
    case.submit().unwrap();
    assert_eq!(case.server().notes.len(), 1);
}

#[test]
fn a_note_published_on_the_web_after_a_cut_withdraw_is_not_sent_again() {
    // One note taken, one refused, then the delete that does not reach the host's data.
    let case = Case::gitlab(Server {
        refuse: Some("two".into()),
        fail: Some((3, Fail::CutBefore)),
        ..Server::default()
    });
    case.draft("one");
    case.draft("two");
    assert!(case.submit().is_err());
    case.server().publish_all();
    case.server().refuse = None;
    case.submit().unwrap();
    let wanted = ["one", "two"].map(|body| (body.to_owned(), Some(12)));
    assert_eq!(case.server().published(), wanted);
}

#[test]
fn a_page_in_place_of_gitlabs_publish_answer_keeps_the_drafts() {
    let case = Case::gitlab(Server {
        page_publish: true,
        ..Server::default()
    });
    case.draft("one");
    let error = case.submit().unwrap_err();
    assert!(matches!(error, ForgeError::Lost(_)), "{error:?}");
    assert_eq!(case.stored().review.state, SendState::Unknown);
    assert_eq!(case.stored().review.drafts.len(), 1);
}

#[test]
fn a_page_in_place_of_githubs_answer_keeps_the_drafts() {
    let case = Case::github(Reviews {
        page: true,
        ..Reviews::default()
    });
    case.draft("one");
    let error = case.submit().unwrap_err();
    assert!(matches!(error, ForgeError::Lost(_)), "{error:?}");
    assert_eq!(case.stored().review.state, SendState::Unknown);
    assert_eq!(case.stored().review.drafts.len(), 1);
    case.submit().unwrap();
    assert_eq!(case.server().all.len(), 1);
}

#[test]
fn github_sends_again_after_a_review_that_never_arrived() {
    for fail in [
        Fail::CutBefore,
        Fail::ErrorBefore,
        Fail::Limited,
        Fail::Offline,
    ] {
        let case = Case::github(Reviews {
            fail: Some(fail),
            ..Reviews::default()
        });
        case.draft("one");
        let error = case.submit().unwrap_err();
        // A limit is to wait for, not something the user has to change.
        assert_eq!(
            matches!(error, ForgeError::Limited { .. }),
            fail == Fail::Limited,
            "{error:?}"
        );
        let state = match fail {
            Fail::Limited | Fail::Offline => SendState::Draft,
            _ => SendState::Unknown,
        };
        assert_eq!(case.stored().review.state, state, "{fail:?}");
        if fail == Fail::Offline {
            case.host.back();
        }
        case.submit().unwrap();
        assert_eq!(case.server().all.len(), 1, "{fail:?}");
    }
}

#[test]
fn a_comment_published_on_the_web_is_not_sent_again() {
    // With the clock of the host right, and an hour behind.
    for behind in [0, 3_600_000] {
        let case = Case::gitlab(Server {
            fail: Some((1, Fail::CutAfter)),
            behind,
            ..Server::default()
        });
        case.draft("one");
        assert!(case.submit().is_err());
        case.server().publish_all();
        case.submit().unwrap();
        assert_eq!(case.server().notes.len(), 1, "behind {behind}");
    }
}

#[test]
fn notes_that_end_before_the_start_of_the_review_decide_nothing() {
    let case = Case::gitlab(Server {
        endless: true,
        ..Server::default()
    });
    let one = case.draft("one");
    case.begin(crate::server::now_ms());
    case.staged(one, "41");
    let error = case.submit().unwrap_err().to_string();
    assert!(error.contains("too many"), "{error}");
    assert_eq!(
        (case.server().writes, case.stored().review.state),
        (0, SendState::Unknown)
    );
}

#[test]
fn nothing_is_sent_again_while_the_host_may_still_work() {
    let case = Case::gitlab(Server {
        fail: Some((1, Fail::CutBefore)),
        ..Server::default()
    });
    case.draft("one");
    case.settle(60_000);
    assert!(case.submit().is_err());
    let error = case.submit().unwrap_err().to_string();
    assert!(error.contains("still be working"), "{error}");
    assert_eq!(
        (case.server().writes, case.stored().review.state),
        (1, SendState::Unknown)
    );
    case.settle(0);
    case.submit().unwrap();
    assert_eq!(case.server().notes.len(), 1);
}

#[test]
fn what_arrived_whole_is_finished_at_once() {
    let case = Case::gitlab(Server {
        fail: Some((2, Fail::CutAfter)),
        ..Server::default()
    });
    case.draft("one");
    case.settle(60_000);
    assert!(case.submit().is_err());
    case.submit().unwrap();
    assert_eq!(case.stored().review.drafts, []);
}

#[test]
fn a_send_cut_by_a_stop_or_a_panic_waits_too() {
    for stopped in [true, false] {
        let case = Case::gitlab(Server::default());
        case.draft("one");
        case.begin(crate::server::now_ms());
        if stopped {
            case.accounts.hub.store().interrupted_sends().unwrap();
        }
        case.settle(60_000);
        assert!(case.submit().is_err(), "stopped {stopped}");
        assert_eq!(
            (case.server().writes, case.stored().review.state),
            (0, SendState::Unknown),
            "stopped {stopped}"
        );
    }
}

#[test]
fn a_resumed_review_keeps_the_commits_it_was_written_for() {
    let case = Case::gitlab(Server {
        fail: Some((1, Fail::CutBefore)),
        ..Server::default()
    });
    case.draft("one");
    assert!(case.submit().is_err());
    let mut newer = detail(&case.pr);
    newer.base_sha = "b2".into();
    newer.start_sha = "s2".into();
    case.accounts.hub.store().save_pr_detail(&newer).unwrap();
    case.submit().unwrap();
    let position = case.server().notes[0]["position"].clone();
    assert_eq!(
        (&position["base_sha"], &position["start_sha"]),
        (&json!("b1"), &json!("s1"))
    );
}

#[test]
fn web_drafts_the_user_was_not_shown_stop_the_submit() {
    let case = Case::gitlab(Server {
        next: 7,
        drafts: vec![(7, json!({"note": "from the web"}))],
        ..Server::default()
    });
    case.draft("one");
    let error = case.submit().unwrap_err().to_string();
    assert_eq!(
        error,
        "1 pending comment on GitLab would be published too. It may be from an earlier try. \
         Check it there first."
    );
    assert_eq!(case.server().writes, 0);
    submit(&case.accounts, &case.pr, "h1", 1).unwrap();
    assert_eq!(case.server().notes.len(), 2);

    let case = Case::gitlab(Server {
        no_list: true,
        ..Server::default()
    });
    case.draft("one");
    let error = case.submit().unwrap_err().to_string();
    assert!(error.contains("could not check"), "{error}");
    assert_eq!(case.server().writes, 0);
}

#[test]
fn web_drafts_are_counted_when_only_the_verdict_is_left() {
    let case = Case::gitlab(Server {
        approved: 1,
        ..Server::default()
    });
    case.draft("one");
    case.review("", Verdict::Approve);
    assert!(case.submit().is_err());
    {
        let mut server = case.server();
        server.approved = 0;
        server.drafts.push((7, json!({"note": "from the web"})));
    }
    case.server().drafts.push((8, json!({"note": "and this"})));
    let error = case.submit().unwrap_err().to_string();
    assert_eq!(
        error,
        "2 pending comments on GitLab would be published too. Some may be from an earlier try. \
         Check them there first."
    );
}

#[test]
fn an_unlock_waits_and_takes_our_draft_notes_back() {
    // A delete or a list of draft notes that fails does not fail the unlock.
    for (fail, no_list, left) in [
        (None, false, 0),
        (Some((1, Fail::ErrorBefore)), false, 1),
        (None, true, 0),
    ] {
        let case = Case::gitlab(Server {
            drafts: vec![(41, json!({"note": "one"}))],
            fail,
            no_list,
            ..Server::default()
        });
        let one = case.draft("one");
        case.begin(crate::server::now_ms());
        case.staged(one, "41");
        case.accounts.hub.store().interrupted_sends().unwrap();
        case.settle(60_000);
        let error = unlock(&case.accounts, &case.pr).unwrap_err().to_string();
        assert!(error.contains("still be working"), "{error}");
        case.settle(0);
        let review = unlock(&case.accounts, &case.pr).unwrap();
        assert_eq!(
            (review.state, review.drafts.len()),
            (SendState::Draft, 1),
            "{fail:?} {no_list}"
        );
        assert_eq!(case.server().drafts.len(), left, "{fail:?} {no_list}");
    }
}

#[test]
fn an_unlock_takes_back_a_note_whose_id_was_never_saved() {
    // The answer of the first comment's note, or of the summary's, is lost.
    for write in [1, 3] {
        let case = Case::gitlab(Server {
            fail: Some((write, Fail::CutAfter)),
            ..Server::default()
        });
        case.draft("one");
        case.save(draft("two", Some(13)));
        case.review("Summary", Verdict::Comment);
        assert!(case.submit().is_err(), "{write}");
        case.server()
            .drafts
            .push((90, json!({"note": "from the web"})));
        unlock(&case.accounts, &case.pr).unwrap();
        let kept: Vec<u64> = case.server().drafts.iter().map(|(id, _)| *id).collect();
        assert_eq!(kept, [90], "{write}");
        submit(&case.accounts, &case.pr, "h1", 1).unwrap();
        let wanted = [
            ("Summary", None),
            ("from the web", None),
            ("one", Some(12)),
            ("two", Some(13)),
        ]
        .map(|(body, line)| (body.to_owned(), line));
        assert_eq!(case.server().published(), wanted, "{write}");
    }
}

#[test]
fn a_clock_set_back_blocks_neither_a_retry_nor_an_unlock() {
    for retry in [true, false] {
        let case = Case::gitlab(Server::default());
        case.draft("one");
        case.begin(crate::server::now_ms());
        {
            let store = case.accounts.hub.store();
            store.interrupted_sends().unwrap();
            store
                .set_lost_at(&case.pr, crate::server::now_ms() + 3_600_000)
                .unwrap();
        }
        case.settle(60_000);
        if retry {
            case.submit().unwrap();
            assert_eq!(case.server().notes.len(), 1);
        } else {
            unlock(&case.accounts, &case.pr).unwrap();
        }
    }
}

#[test]
fn a_draft_note_that_is_gone_at_the_withdraw_is_fine() {
    let case = Case::gitlab(Server {
        refuse: Some("two".into()),
        vanish: true,
        ..Server::default()
    });
    case.draft("one");
    case.draft("two");
    assert!(case.submit().is_err());
    let stored = case.stored();
    assert_eq!(
        (stored.review.state, stored.server_ids.len()),
        (SendState::Draft, 0)
    );
}

#[test]
fn only_an_unknown_review_without_a_sender_is_unlocked_and_keeps_its_text() {
    let case = Case::gitlab(Server::default());
    let one = case.draft("one");
    case.review("Summary", Verdict::Comment);
    assert!(unlock(&case.accounts, &case.pr).is_err(), "a draft");
    case.begin(1);
    case.staged(one, "41");
    assert!(unlock(&case.accounts, &case.pr).is_err(), "sending");
    case.accounts.hub.store().interrupted_sends().unwrap();
    lock(&case.accounts.sending).insert(case.pr.clone());
    assert!(unlock(&case.accounts, &case.pr).is_err(), "a sender runs");
    lock(&case.accounts.sending).clear();
    let review = unlock(&case.accounts, &case.pr).unwrap();
    assert_eq!(
        (review.state, review.summary.as_str(), review.drafts.len()),
        (SendState::Draft, "Summary", 1)
    );
    let stored = case.stored();
    assert_eq!((stored.server_ids.len(), stored.lost_at), (0, None));
    // The delete of our draft note.
    assert_eq!(case.server().writes, 1);
}

#[test]
fn a_partial_review_with_nothing_left_is_finished_without_a_request() {
    let case = Case::gitlab(Server {
        approved: 1,
        ..Server::default()
    });
    case.draft("one");
    case.review("", Verdict::Approve);
    assert!(case.submit().is_err());
    case.review("", Verdict::Comment);
    let asked = case.host.asked().len();
    case.submit().unwrap();
    assert_eq!(case.host.asked().len(), asked);
    assert_eq!(case.reviewed_head().as_deref(), Some("h1"));
    assert_eq!(case.stored().review.state, SendState::Draft);
}

#[test]
fn a_new_round_of_a_partial_review_has_its_own_start() {
    let case = Case::gitlab(Server::default());
    case.draft("one");
    case.begin(100);
    case.accounts
        .hub
        .store()
        .set_send_state(&case.pr, SendState::Partial, None)
        .unwrap();
    case.begin(200);
    assert_eq!(case.stored().started_at, 200);
}

#[test]
fn a_stored_sending_without_a_sender_asks_the_host_first() {
    // The host took the note; its id was never saved.
    let case = Case::gitlab(Server {
        next: 1,
        drafts: vec![(
            1,
            json!({"note": "one\r\n", "position": {
                "old_path": "src/pay.rs", "new_path": "src/pay.rs", "new_line": 12}}),
        )],
        ..Server::default()
    });
    case.draft("one");
    case.begin(crate::server::now_ms());
    case.submit().unwrap();
    assert_eq!(case.server().notes.len(), 1);
}

#[test]
fn a_store_that_fails_leaves_the_review_unknown_and_nothing_is_posted_twice() {
    for when in [
        "UPDATE OF server_id ON pr_draft WHEN NEW.server_id = '1'",
        "UPDATE OF server_id ON pr_draft WHEN NEW.server_id = '2'",
        "UPDATE OF summary_server_id ON pr_review WHEN NEW.summary_server_id IS NOT NULL",
        "UPDATE OF phase ON pr_review WHEN NEW.phase = 'publishing'",
        // The publish step.
        "DELETE ON pr_draft",
        // Two writes of the end.
        "UPDATE OF reviewed_head ON pr_cache",
        "DELETE ON pr_review",
    ] {
        let case = Case::gitlab(Server::default());
        case.draft("one");
        case.save(draft("two", Some(13)));
        case.review("Looks good", Verdict::Approve);
        let db = case.break_store(when);
        assert!(case.submit().is_err(), "{when}");
        assert_eq!(case.stored().review.state, SendState::Unknown, "{when}");
        db.execute_batch("DROP TRIGGER fail").unwrap();
        case.submit().unwrap();
        let wanted = [("Looks good", None), ("one", Some(12)), ("two", Some(13))]
            .map(|(body, line)| (body.to_owned(), line));
        assert_eq!(case.server().published(), wanted, "{when}");
        assert_eq!(case.server().approved, 1, "{when}");
        assert_eq!(case.stored().review.drafts, [], "{when}");
    }
}

#[test]
fn github_posts_nothing_twice_after_the_store_failed_at_the_end() {
    let case = Case::github(Reviews::default());
    case.draft("one");
    case.review("Please change", Verdict::RequestChanges);
    let db = case.break_store("DELETE ON pr_review");
    assert!(case.submit().is_err());
    assert_eq!(case.stored().review.state, SendState::Unknown);
    db.execute_batch("DROP TRIGGER fail").unwrap();
    case.submit().unwrap();
    assert_eq!(case.posted().len(), 1);
    assert_eq!(case.stored().review.drafts, []);
}

#[test]
fn github_sends_one_request_and_finds_it_after_a_cut() {
    let case = Case::github(Reviews {
        cut: true,
        ..Reviews::default()
    });
    case.draft("one");
    case.review("Please change", Verdict::RequestChanges);
    assert!(case.submit().is_err());
    assert_eq!(case.stored().review.state, SendState::Unknown);
    case.submit().unwrap();
    let posts = case.posted();
    assert_eq!(posts.len(), 1);
    assert_eq!(
        (&posts[0].body["event"], &posts[0].body["commit_id"]),
        (&json!("REQUEST_CHANGES"), &json!("h1"))
    );
    let comment = &posts[0].body["comments"][0];
    assert_eq!(
        (&comment["line"], &comment["side"]),
        (&json!(12), &json!("RIGHT"))
    );
    assert_eq!(comment.get("start_line"), None);
    assert_eq!(case.stored().review.drafts, []);
    assert_eq!(case.reviewed_head().as_deref(), Some("h1"));
}

#[test]
fn github_names_a_range_and_puts_a_general_comment_in_the_body() {
    let case = Case::github(Reviews::default());
    let removed = |n| LineRef {
        old: Some(n),
        new: None,
    };
    let mut range = draft("these", Some(1));
    range.anchor = Some(PrAnchor {
        start: removed(4),
        end: removed(6),
        ..anchor(1, 1)
    });
    case.save(range);
    case.save(draft("And in general", None));
    case.review("Summary", Verdict::Comment);
    case.submit().unwrap();
    let body = case.posted()[0].body.clone();
    assert_eq!(body["body"], "Summary\n\nAnd in general");
    assert_eq!(
        body["comments"],
        json!([{"path": "src/pay.rs", "body": "these", "line": 6, "side": "LEFT",
            "start_line": 4, "start_side": "LEFT"}])
    );
}

#[test]
fn github_takes_a_review_for_this_one_only_when_all_of_it_matches() {
    let ago = |seconds: i64| json!(clock(seconds * 1000).to_rfc3339());
    for (verdict, field, value, text, posted) in [
        (Verdict::Comment, "state", json!("COMMENTED"), "one", 0),
        (Verdict::Comment, "state", json!("COMMENTED"), "other", 1),
        (Verdict::Comment, "user", json!({"login": "hoa"}), "one", 1),
        (Verdict::Comment, "commit_id", json!("h0"), "one", 1),
        (Verdict::Comment, "state", json!("APPROVED"), "one", 1),
        (Verdict::Comment, "state", json!("DISMISSED"), "one", 1),
        (Verdict::Approve, "state", json!("DISMISSED"), "one", 0),
        (
            Verdict::RequestChanges,
            "state",
            json!("DISMISSED"),
            "one",
            0,
        ),
        (Verdict::Comment, "submitted_at", ago(30), "one", 0),
        (Verdict::Comment, "submitted_at", ago(120), "one", 1),
    ] {
        let state = match verdict {
            Verdict::Comment => "COMMENTED",
            Verdict::Approve => "APPROVED",
            Verdict::RequestChanges => "CHANGES_REQUESTED",
        };
        let mut review = json!({"id": 0, "user": {"login": "lan"}, "state": state,
            "commit_id": "h1", "submitted_at": now(), "body": "Summary"});
        review[field] = value;
        let at = format!("{verdict:?} {review} {text}");
        let case = Case::github(Reviews {
            all: vec![(review, json!([{"path": "src/pay.rs", "body": text}]))],
            ..Reviews::default()
        });
        case.draft("one");
        case.review("Summary", verdict);
        case.begin(crate::server::now_ms());
        case.submit().unwrap();
        assert_eq!(case.posted().len(), posted, "{at}");
    }
}

#[test]
fn github_without_a_date_allows_more_time() {
    for (seconds, posted) in [(240, 0), (360, 1)] {
        let review = json!({"id": 0, "user": {"login": "lan"}, "state": "COMMENTED",
            "commit_id": "h1", "submitted_at": clock(seconds * 1000).to_rfc3339(), "body": ""});
        let case = Case::github(Reviews {
            all: vec![(review, json!([{"path": "src/pay.rs", "body": "one"}]))],
            undated: true,
            ..Reviews::default()
        });
        case.draft("one");
        case.begin(crate::server::now_ms());
        case.submit().unwrap();
        assert_eq!(case.posted().len(), posted, "{seconds} s");
    }
}

#[test]
fn github_follows_the_clock_of_the_host() {
    let case = Case::github(Reviews {
        cut: true,
        behind: 3_600_000,
        ..Reviews::default()
    });
    case.draft("one");
    assert!(case.submit().is_err());
    case.submit().unwrap();
    assert_eq!(case.posted().len(), 1);
}

#[test]
fn github_says_what_to_do_about_a_pending_review() {
    let case = Case::github(Reviews {
        pending: true,
        ..Reviews::default()
    });
    case.draft("one");
    let error = case.submit().unwrap_err().to_string();
    assert!(error.contains("unfinished review on GitHub"), "{error}");
    assert_eq!(case.stored().review.state, SendState::Draft);
}

#[test]
fn a_moved_head_sends_nothing() {
    for (server_head, asked) in [(None, "h0"), (Some("h2"), "h1")] {
        let case = Case::gitlab(Server {
            head: server_head,
            ..Server::default()
        });
        case.draft("one");
        assert_eq!(case.submit_at(asked), Err(ForgeError::HeadMoved));
        assert_eq!(
            (case.server().writes, case.stored().review.state),
            (0, SendState::Draft)
        );
    }
}

#[test]
fn a_second_submit_is_refused_while_one_runs() {
    let case = Case::gitlab(Server::default());
    case.draft("one");
    lock(&case.accounts.sending).insert(case.pr.clone());
    assert!(matches!(case.submit(), Err(ForgeError::Refused(_))));
    assert_eq!(case.server().writes, 0);
}

#[test]
fn web_drafts_are_counted_and_ours_are_not() {
    let mut server = Server::default();
    server.drafts.push((7, json!({"note": "from the web"})));
    server.drafts.push((8, json!({"note": "ours"})));
    let case = Case::gitlab(server);
    let count = case
        .accounts
        .run(case.pr.account_id, |c| {
            c.other_drafts(&case.pr, &["8".to_owned()])
        })
        .unwrap();
    assert_eq!(count, 1);
}

#[test]
fn a_review_that_is_not_ready_says_why() {
    let pr = PrRef {
        account_id: Ulid::new(),
        path: "acme/shop".into(),
        number: 12,
    };
    let mut detail = detail(&pr);
    detail.limits.summary_for = vec![Verdict::Comment, Verdict::RequestChanges];
    let review = |edit: fn(&mut PrReview)| {
        let mut review = PrReview {
            pr: pr.clone(),
            summary: "Looks good".into(),
            verdict: Verdict::Comment,
            state: SendState::Draft,
            message: None,
            drafts: vec![draft("one", Some(12))],
            other_drafts: None,
        };
        edit(&mut review);
        check(&review, &detail)
    };
    assert_eq!(review(|_| {}), Ok(()));
    let why = |edit: fn(&mut PrReview)| review(edit).unwrap_err();
    assert!(why(|r| r.drafts[0].finished = false).contains("not finished"));
    assert!(why(|r| r.drafts[0].outdated = true).contains("moved"));
    assert!(why(|r| r.drafts[0].head = "h0".into()).contains("changed"));
    assert!(why(|r| r.summary = "  ".into()).contains("summary"));
    assert!(
        why(|r| {
            r.drafts.clear();
            r.summary.clear();
        })
        .contains("summary")
    );
}
