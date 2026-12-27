//! GitLab over REST v4, on a self-hosted server of any version: an optional field that is
//! missing or null takes a default, it never fails the merge request.

use std::collections::HashSet;
use std::fmt::Write as _;

use mkrew_protocol::{
    CiJob, CiState, LineRef, MergeMethod, PrAnchor, PrComment, PrCommit, PrDetail, PrDraft,
    PrLimits, PrRef, PrReviewer, PrState, PrSummary, PrThread, ReviewState, Verdict,
};
use mkrew_store::SendPhase;
use serde_json::{Value, json};
use ulid::Ulid;
use ureq::http::HeaderMap;

use super::http::{Http, Intent, Reply, encode};
use super::{
    Arrived, Forge, ForgeError, Identity, Outgoing, Result, Step, field, nodes, normal, time,
    unreadable, window_start,
};

/// ponytail: pages of 100 read at most (200 merge requests, 1000 discussions); what was read is
/// returned.
const LIST_PAGES: usize = 2;
const THREAD_PAGES: usize = 10;
// Pruning takes a list this long as cut (100 per page).
const _: () = assert!(LIST_PAGES * 100 == mkrew_store::PR_LIST_CAP);
/// Commits and jobs.
const PART_PAGES: usize = 2;
/// Notes read at most to find what a lost publish left.
const NOTE_PAGES: usize = 3;

pub struct GitLab {
    http: Http,
    login: String,
    version: Option<String>,
}

impl GitLab {
    pub fn new(http: Http, login: String, version: Option<String>) -> Self {
        Self {
            http,
            login,
            version,
        }
    }

    fn get(&self, path: &str) -> Result<Value> {
        Ok(self.http.get(path)?.body)
    }

    /// Every page of a list, up to `pages`; `path` has no `page` parameter.
    fn all(&self, path: &str, pages: usize) -> Result<Vec<Value>> {
        Ok(self.all_until(path, pages, |_, _| false)?.0)
    }

    /// Like [`Self::all`], and no page after one whose last item is `done`. `false` with the
    /// list = it was cut at `pages` before that.
    fn all_until(
        &self,
        path: &str,
        pages: usize,
        mut done: impl FnMut(&Value, &HeaderMap) -> bool,
    ) -> Result<(Vec<Value>, bool)> {
        let join = if path.contains('?') { '&' } else { '?' };
        let mut url = format!("{path}{join}per_page=100");
        let first = url.len();
        let mut out = Vec::new();
        for _ in 0..pages {
            let reply = self.http.get(&url)?;
            let Value::Array(items) = reply.body else {
                return Err(unreadable(&self.http.host(), "list"));
            };
            out.extend(items);
            if out.last().is_some_and(|last| done(last, &reply.headers)) {
                return Ok((out, true));
            }
            // Empty on the last page.
            let next = reply.headers.get("x-next-page");
            let Some(next) = next.and_then(|v| v.to_str().ok()?.parse::<u32>().ok()) else {
                return Ok((out, true));
            };
            url.truncate(first);
            // Writing to a `String` cannot fail.
            let _ = write!(url, "&page={next}");
        }
        Ok((out, false))
    }

    /// A note counts with its `id`, or with `commands_changes`: GitLab makes no note of a
    /// text that holds only quick actions.
    fn noted(&self, reply: &Reply) -> Result<()> {
        if reply.body.get("commands_changes").is_some() {
            return Ok(());
        }
        self.http.wrote(reply, "id")
    }

    /// The draft notes of the user that are not published.
    fn draft_notes(&self, mr: &str) -> Result<Vec<Value>> {
        self.all(&format!("{mr}/draft_notes"), THREAD_PAGES)
    }

    /// The notes the user published since `started`, a time of this computer.
    fn own_notes(&self, mr: &str, started: i64) -> Result<Vec<Value>> {
        let created = |note: &Value| time(note["created_at"].as_str().unwrap_or_default());
        let mut since = None;
        let newest = format!("{mr}/notes?order_by=created_at&sort=desc");
        let (mut notes, complete) = self.all_until(&newest, NOTE_PAGES, |last, headers| {
            created(last) < *since.get_or_insert_with(|| window_start(headers, started))
        })?;
        if !complete {
            return Err(ForgeError::Refused(
                "There are too many new notes to check what was sent.".into(),
            ));
        }
        // `None` only for an empty list.
        let since = since.unwrap_or_default();
        notes.retain(|note| {
            created(note) >= since
                && note["system"] != true
                && note["author"]["username"] == *self.login
        });
        Ok(notes)
    }

    /// Whether the user's verdict is on the host.
    fn has_verdict(&self, mr: &str, verdict: Verdict) -> Result<bool> {
        Ok(match verdict {
            Verdict::Comment => true,
            Verdict::Approve => self.get(&format!("{mr}/approvals"))?["user_has_approved"] == true,
            Verdict::RequestChanges => self.reviewers(mr)?.is_some_and(|all| {
                all.iter().any(|r| {
                    r["user"]["username"] == *self.login && r["state"] == "requested_changes"
                })
            }),
        })
    }

    /// Approves or requests changes; a comment has no verdict to send.
    fn send_verdict(&self, mr: &str, review: &Outgoing) -> Result<()> {
        match review.verdict {
            Verdict::Comment => Ok(()),
            Verdict::Approve => {
                let body = json!({"sha": review.head});
                let url = format!("{mr}/approve");
                match self.http.send("POST", &url, Some(body), Intent::Write) {
                    // Which fields it has differs between editions: any object is GitLab's.
                    Ok(reply) if reply.body.is_object() => Ok(()),
                    Ok(_) => Err(ForgeError::Lost(self.http.host())),
                    // GitLab answers 401 also to a user who may not approve.
                    Err(ForgeError::SignedOut(_)) => Err(ForgeError::Refused(
                        "GitLab did not accept the approval.".into(),
                    )),
                    Err(error) => Err(error),
                }
            }
            Verdict::RequestChanges => {
                let body = json!({
                    "query": "mutation($path: ID!, $iid: String!) { \
                        mergeRequestRequestChanges(input: {projectPath: $path, iid: $iid}) \
                        { errors } }",
                    "variables": {"path": review.pr.path, "iid": review.pr.number.to_string()},
                });
                let reply = self
                    .http
                    .send("POST", "/api/graphql", Some(body), Intent::Write)?;
                let refused = [
                    &reply.body["errors"][0]["message"],
                    &reply.body["data"]["mergeRequestRequestChanges"]["errors"][0],
                ];
                match refused.into_iter().find_map(Value::as_str) {
                    Some(reason) => Err(ForgeError::Refused(reason.chars().take(300).collect())),
                    None => self.http.wrote(&reply, "data"),
                }
            }
        }
    }

    /// The states of the reviewers; `None` on a server without this address.
    fn reviewers(&self, mr: &str) -> Result<Option<Vec<Value>>> {
        if_served(self.all(&format!("{mr}/reviewers"), 1))
    }

    /// Whether a list of reviewers waits for the user's review.
    fn waits(&self, reviewers: &[Value]) -> bool {
        reviewers.iter().any(|r| {
            r["user"]["username"] == *self.login
                && matches!(
                    r["state"].as_str(),
                    None | Some("unreviewed" | "review_started")
                )
        })
    }

    /// Whether the merge request itself names the user as a reviewer.
    fn named(&self, mr: &Value) -> bool {
        let all = mr["reviewers"].as_array();
        all.is_some_and(|all| all.iter().any(|user| user["username"] == *self.login))
    }

    fn summary(&self, mr: &Value, account: Ulid, path: &str) -> Result<PrSummary> {
        let host = self.http.host();
        let needed = |key| field::<String>(&host, mr, key);
        let author = mr["author"]["username"].as_str();
        Ok(PrSummary {
            pr: PrRef {
                account_id: account,
                path: path.into(),
                number: field(&host, mr, "iid")?,
            },
            title: needed("title")?,
            url: needed("web_url")?,
            state: match needed("state")?.as_str() {
                "merged" => PrState::Merged,
                "closed" => PrState::Closed,
                // `opened`, and `locked` while it is being merged.
                _ => PrState::Open,
            },
            draft: is_draft(mr),
            source_branch: needed("source_branch")?,
            target_branch: needed("target_branch")?,
            head: text(&mr["sha"]),
            updated_at: time(mr["updated_at"].as_str().unwrap_or_default()),
            ci: ci(pipeline(mr)["status"].as_str()),
            open_threads: None,
            // The caller knows: it takes a second request.
            needs_me: false,
            mine: author == Some(self.login.as_str()),
            author: author.map(Into::into),
        })
    }

    /// `None` for a discussion without notes.
    fn thread(&self, discussion: &Value, head: &str) -> Result<Option<PrThread>> {
        let host = self.http.host();
        let notes = nodes(&host, discussion, "notes")?;
        let Some(first) = notes.first() else {
            return Ok(None);
        };
        let comments = notes
            .iter()
            .map(|note| {
                let author = note["author"]["username"].as_str();
                let system = note["system"] == true;
                Ok(PrComment {
                    id: field::<u64>(&host, note, "id")?.to_string(),
                    mine: !system && author == Some(self.login.as_str()),
                    author: author.map(Into::into),
                    body: text(&note["body"]),
                    created_at: time(note["created_at"].as_str().unwrap_or_default()),
                    system,
                })
            })
            .collect::<Result<_>>()?;
        let position = &first["position"];
        let anchor = anchor(position);
        let resolvable = notes.iter().any(|n| n["resolvable"] == true);
        Ok(Some(PrThread {
            id: field(&host, discussion, "id")?,
            outdated: anchor.is_some() && position["head_sha"] != *head,
            anchor,
            resolvable,
            resolved: resolvable
                && notes
                    .iter()
                    .all(|n| n["resolvable"] != true || n["resolved"] == true),
            comments,
        }))
    }

    /// Oldest first; GitLab answers newest first.
    fn commits(&self, mr: &str) -> Result<Vec<PrCommit>> {
        let host = self.http.host();
        self.all(&format!("{mr}/commits"), PART_PAGES)?
            .iter()
            .rev()
            .map(|commit| {
                Ok(PrCommit {
                    sha: field(&host, commit, "id")?,
                    title: text(&commit["title"]),
                    author: text(&commit["author_name"]),
                    created_at: time(commit["created_at"].as_str().unwrap_or_default()),
                })
            })
            .collect()
    }

    /// The jobs of the head's pipeline; none when the user may not see them.
    fn jobs(&self, mr: &Value, path: &str) -> Result<Vec<CiJob>> {
        let pipeline = pipeline(mr);
        let Some(id) = pipeline["id"].as_u64() else {
            return Ok(Vec::new());
        };
        // The pipeline of a fork's merge request can belong to the fork.
        let project = match pipeline["project_id"].as_u64() {
            Some(project) => format!("/api/v4/projects/{project}"),
            None => project_url(path, ""),
        };
        let jobs = if_served(self.all(&format!("{project}/pipelines/{id}/jobs"), PART_PAGES))?;
        Ok(jobs
            .iter()
            .flatten()
            .filter_map(|job| {
                Some(CiJob {
                    name: job["name"].as_str()?.into(),
                    state: ci(job["status"].as_str()),
                    url: job["web_url"].as_str().map(Into::into),
                })
            })
            .collect())
    }

    fn limits(&self, mr: &Value, approvals: &Value, project: &Value, mine: bool) -> PrLimits {
        // GitLab also answers `user_can_approve: false` to one who has approved. Some projects
        // let the author approve: only a server that does not say is assumed not to.
        let can = approvals["user_can_approve"].as_bool();
        let approve = if approvals["user_has_approved"] == true {
            Some("You already approved it.")
        } else if !can.unwrap_or(!mine) {
            Some("GitLab does not let you approve this one.")
        } else {
            None
        };
        let request_changes = if mine {
            Some("You cannot review your own merge request.")
        } else if !at_least(self.version.as_deref(), 16, 9) {
            Some("This needs GitLab 16.9 or newer.")
        } else {
            None
        };
        PrLimits {
            approve: approve.map(Into::into),
            request_changes: request_changes.map(Into::into),
            merge: merge_refusal(mr).map(Into::into),
            summary_for: Vec::new(),
            merge_methods: match project["squash_option"].as_str() {
                Some("always") => vec![MergeMethod::Squash],
                Some("never") => vec![MergeMethod::Merge],
                _ => vec![MergeMethod::Merge, MergeMethod::Squash],
            },
            delete_branch: mr["force_remove_source_branch"] == true,
        }
    }
}

/// `None` when the server refuses the address: an older version, or no right to read it.
fn if_served<T>(answer: Result<T>) -> Result<Option<T>> {
    match answer {
        Ok(value) => Ok(Some(value)),
        Err(ForgeError::Refused(_)) => Ok(None),
        Err(error) => Err(error),
    }
}

/// `/api/v4/projects/<encoded path>` plus `rest`.
fn project_url(path: &str, rest: &str) -> String {
    format!("/api/v4/projects/{}{rest}", encode(path))
}

fn mr_url(pr: &PrRef) -> String {
    project_url(&pr.path, &format!("/merge_requests/{}", pr.number))
}

/// The id of a draft note.
fn id_of(note: &Value) -> Option<String> {
    note["id"].as_u64().map(|id| id.to_string())
}

/// The draft note of a draft.
fn note(draft: &PrDraft, review: &Outgoing) -> Value {
    let mut body = json!({"note": draft.body});
    if let Some(anchor) = &draft.anchor {
        body["position"] = position(anchor, &review.base_sha, &review.start_sha, &review.head);
    }
    body
}

/// Whether a note of the host sits where `anchor` says; `None` = on no line.
fn same_place(position: &Value, anchor: Option<&PrAnchor>) -> bool {
    let Some(anchor) = anchor else {
        return position["old_path"].is_null() && position["new_path"].is_null();
    };
    position["old_path"] == anchor.old_path
        && position["new_path"] == anchor.new_path
        && line(position) == anchor.end
        // A server may leave the range out.
        && (position["line_range"].is_null()
            || line(&position["line_range"]["start"]) == anchor.start)
}

/// The draft note ids that a draft or the summary of `review` has already.
fn saved_ids(review: &Outgoing) -> HashSet<String> {
    (review.drafts.iter())
        .filter_map(|(_, id)| id.clone())
        .chain(review.summary_server_id.clone())
        .collect()
}

/// The draft, or with `None` the summary, is public.
fn mark_published(arrived: &mut Arrived, draft: Option<Ulid>) {
    match draft {
        Some(id) => arrived.published.push(id),
        None => arrived.summary_published = true,
    }
}

/// The id of a listed draft note with this text and place that no draft in `owned` has; it is
/// added to `owned`.
fn claim(
    listed: &[Value],
    owned: &mut HashSet<String>,
    text: &str,
    anchor: Option<&PrAnchor>,
) -> Option<String> {
    let text = normal(text);
    let id = listed
        .iter()
        .filter(|n| normal(n["note"].as_str().unwrap_or_default()) == text)
        .filter(|n| same_place(&n["position"], anchor))
        .filter_map(id_of)
        .find(|id| !owned.contains(id))?;
    owned.insert(id.clone());
    Some(id)
}

fn preparing() -> ForgeError {
    ForgeError::Refused(
        "GitLab is still preparing this merge request. Try again in a moment.".into(),
    )
}

/// A text that may be missing or null.
fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().into()
}

/// `head_pipeline`, or `pipeline` of an answer without it; null when there is neither.
fn pipeline(mr: &Value) -> &Value {
    let head = &mr["head_pipeline"];
    if head.is_null() {
        &mr["pipeline"]
    } else {
        head
    }
}

/// The status of a pipeline or of a job.
fn ci(status: Option<&str>) -> CiState {
    match status {
        Some("success") => CiState::Passed,
        Some("failed") => CiState::Failed,
        Some(
            "created" | "pending" | "running" | "preparing" | "waiting_for_resource" | "scheduled",
        ) => CiState::Running,
        _ => CiState::None,
    }
}

fn is_draft(mr: &Value) -> bool {
    // Before GitLab 14 it was only `work_in_progress`.
    mr["draft"] == true || mr["work_in_progress"] == true
}

fn merge_refusal(mr: &Value) -> Option<&'static str> {
    if mr["state"] != "opened" {
        return Some("It is not open.");
    }
    if is_draft(mr) {
        return Some("It is a draft.");
    }
    if mr["user"]["can_merge"] == false {
        return Some("You cannot merge in this project.");
    }
    let status = mr["detailed_merge_status"].as_str().or_else(|| {
        // Before GitLab 15.6.
        if mr["blocking_discussions_resolved"] == false {
            return Some("discussions_not_resolved");
        }
        mr["merge_status"].as_str().map(|old| match old {
            "can_be_merged" => "mergeable",
            "cannot_be_merged" => "conflict",
            "cannot_be_merged_recheck" => "checking",
            other => other,
        })
    });
    Some(match status {
        Some("mergeable") => return None,
        Some("not_approved") => "It needs more approvals.",
        Some("ci_must_pass" | "ci_still_running") => "Its pipeline has not passed.",
        Some("conflict" | "broken_status") => "It has conflicts with its target.",
        Some("discussions_not_resolved") => "It has open threads.",
        Some("draft_status") => "It is a draft.",
        Some("need_rebase") => "It must be rebased first.",
        Some("requested_changes") => "A reviewer requested changes.",
        Some("not_open") => "It is not open.",
        Some("merge_request_blocked") => "Another merge request blocks it.",
        None | Some("checking" | "unchecked" | "preparing" | "approvals_syncing") => {
            "GitLab is still checking it."
        }
        Some(_) => "GitLab does not allow this merge yet.",
    })
}

fn line(value: &Value) -> LineRef {
    let number = |key| value[key].as_u64().and_then(|n| u32::try_from(n).ok());
    LineRef {
        old: number("old_line"),
        new: number("new_line"),
    }
}

/// Where a note sits in the diff; `None` for a general note or one on an image or a file.
fn anchor(position: &Value) -> Option<PrAnchor> {
    if position["position_type"] != "text" {
        return None;
    }
    let old = position["old_path"].as_str();
    let new = position["new_path"].as_str();
    let end = line(position);
    let start = line(&position["line_range"]["start"]);
    Some(PrAnchor {
        old_path: old.or(new)?.into(),
        new_path: new.or(old)?.into(),
        start: if start.old.is_none() && start.new.is_none() {
            end
        } else {
            start
        },
        end,
        start_at: None,
        end_at: None,
    })
}

/// GitLab's name of a diff line: `<sha1 of the path>_<old>_<new>`, the diff's two counters at
/// that line, also for the side an added or removed line is not on.
fn line_code(path: &str, (old, new): (u32, u32)) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY, path.as_bytes());
    let mut code = String::new();
    for byte in digest.as_ref() {
        // Writing to a `String` cannot fail.
        let _ = write!(code, "{byte:02x}");
    }
    let _ = write!(code, "_{old}_{new}");
    code
}

fn put_line(to: &mut Value, line: LineRef) {
    if let Some(old) = line.old {
        to["old_line"] = old.into();
    }
    if let Some(new) = line.new {
        to["new_line"] = new.into();
    }
}

/// The `position` of a comment. An unchanged line has both numbers, others one.
pub fn position(anchor: &PrAnchor, base: &str, start: &str, head: &str) -> Value {
    let mut at = json!({
        "position_type": "text", "base_sha": base, "start_sha": start, "head_sha": head,
        "old_path": anchor.old_path, "new_path": anchor.new_path,
    });
    put_line(&mut at, anchor.end);
    if anchor.start != anchor.end {
        // A code for one end only is of no use to GitLab.
        let counted = anchor.start_at.zip(anchor.end_at);
        let end_of = |line: LineRef, counters: Option<(u32, u32)>| {
            let mut end = json!({});
            if let Some(counters) = counters {
                end["line_code"] = line_code(&anchor.new_path, counters).into();
            }
            put_line(&mut end, line);
            match (line.old, line.new) {
                (None, _) => end["type"] = "new".into(),
                (_, None) => end["type"] = "old".into(),
                _ => {}
            }
            end
        };
        at["line_range"] = json!({
            "start": end_of(anchor.start, counted.map(|c| c.0)),
            "end": end_of(anchor.end, counted.map(|c| c.1)),
        });
    }
    at
}

/// `17.1.0-ee` is at least 16.9; an unknown version is not.
pub fn at_least(version: Option<&str>, major: u32, minor: u32) -> bool {
    let mut parts = version
        .unwrap_or_default()
        .split(['.', '-'])
        .map(|p| p.parse::<u32>().unwrap_or(0));
    (parts.next().unwrap_or(0), parts.next().unwrap_or(0)) >= (major, minor)
}

impl Forge for GitLab {
    fn identity(&self) -> Result<Identity> {
        let user = self.get("/api/v4/user")?;
        let login = field(&self.http.host(), &user, "username")?;
        let version = if_served(self.get("/api/v4/version"))?
            .and_then(|body| body["version"].as_str().map(Into::into));
        // `/user` accepted the token. Another kind of token has no list of its scopes to show:
        // the first write tells.
        let token = match self.get("/api/v4/personal_access_tokens/self") {
            Ok(token) => token,
            Err(ForgeError::Refused(_) | ForgeError::SignedOut(_)) => Value::Null,
            Err(error) => return Err(error),
        };
        if token["scopes"]
            .as_array()
            .is_some_and(|all| !all.iter().any(|scope| scope == "api"))
        {
            return Err(ForgeError::Refused("The token needs the scope api.".into()));
        }
        Ok(Identity { login, version })
    }

    fn can_read(&self, path: &str) -> Result<bool> {
        Ok(if_served(self.http.get(&project_url(path, "")))?.is_some())
    }

    fn list(&self, account: Ulid, path: &str) -> Result<Vec<PrSummary>> {
        let open = project_url(
            path,
            "/merge_requests?state=opened&scope=all&order_by=updated_at",
        );
        let mrs = self.all(&open, LIST_PAGES)?;
        let asked = self.all(
            &format!("{open}&reviewer_username={}", encode(&self.login)),
            LIST_PAGES,
        )?;
        mrs.iter()
            .map(|mr| {
                let mut summary = self.summary(mr, account, path)?;
                if !summary.draft && asked.iter().any(|a| a["iid"] == summary.pr.number) {
                    let states = self.reviewers(&mr_url(&summary.pr))?;
                    // An older server may also ignore `reviewer_username`.
                    summary.needs_me =
                        states.map_or_else(|| self.named(mr), |all| self.waits(&all));
                }
                Ok(summary)
            })
            .collect()
    }

    fn detail(&self, pr: &PrRef) -> Result<PrDetail> {
        let url = mr_url(pr);
        let mr = self.get(&url)?;
        let refs = &mr["diff_refs"];
        let (Some(base_sha), Some(start_sha), Some(_)) = (
            refs["base_sha"].as_str(),
            refs["start_sha"].as_str(),
            mr["sha"].as_str(),
        ) else {
            return Err(preparing());
        };
        let mut summary = self.summary(&mr, pr.account_id, &pr.path)?;

        let mut threads = Vec::new();
        for discussion in self.all(&format!("{url}/discussions"), THREAD_PAGES)? {
            threads.extend(self.thread(&discussion, &summary.head)?);
        }
        let open = threads.iter().filter(|t| t.resolvable && !t.resolved);
        summary.open_threads = u32::try_from(open.count()).ok();

        // Refused: the host decides on the write.
        let approvals = if_served(self.get(&format!("{url}/approvals")))?.unwrap_or_default();

        let states = self.reviewers(&url)?;
        let (needs_me, reviewers) = match &states {
            Some(states) => (
                self.waits(states),
                states
                    .iter()
                    .filter_map(|r| reviewer(&r["user"], r["state"].as_str()))
                    .collect(),
            ),
            // An older server: the merge request names the reviewers, without their state.
            None => (
                self.named(&mr),
                mr["reviewers"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|user| reviewer(user, None))
                    .collect(),
            ),
        };
        summary.needs_me = needs_me && !summary.draft;

        let commits = self.commits(&url)?;
        let jobs = self.jobs(&mr, &pr.path)?;
        let project = self.get(&project_url(&pr.path, ""))?;
        Ok(PrDetail {
            description: text(&mr["description"]),
            base_sha: base_sha.into(),
            start_sha: start_sha.into(),
            reviewers,
            jobs,
            commits,
            threads,
            limits: self.limits(&mr, &approvals, &project, summary.mine),
            loaded_at: crate::server::now_ms(),
            reviewed_head: None,
            checkout_task: None,
            summary,
        })
    }

    fn head(&self, pr: &PrRef) -> Result<String> {
        let mr = self.get(&mr_url(pr))?;
        mr["sha"].as_str().map(Into::into).ok_or_else(preparing)
    }

    fn other_drafts(&self, pr: &PrRef, ours: &[String]) -> Result<u32> {
        let others = self
            .draft_notes(&mr_url(pr))?
            .iter()
            .filter(|note| id_of(note).is_some_and(|id| !ours.contains(&id)))
            .count();
        Ok(u32::try_from(others).unwrap_or(u32::MAX))
    }

    fn unsaved_drafts(&self, review: &Outgoing) -> Result<Vec<String>> {
        let listed = self.draft_notes(&mr_url(&review.pr))?;
        let mut owned = saved_ids(review);
        let comments = (review.drafts.iter())
            .filter(|(_, id)| id.is_none())
            .map(|(draft, _)| (draft.body.as_str(), draft.anchor.as_ref()));
        let summary = (review.summary_server_id.is_none() && !review.summary.trim().is_empty())
            .then_some((review.summary.as_str(), None));
        Ok(comments
            .chain(summary)
            .filter_map(|(text, anchor)| claim(&listed, &mut owned, text, anchor))
            .collect())
    }

    fn send(&self, review: &Outgoing, saved: &mut dyn FnMut(Step) -> Result<()>) -> Result<()> {
        let mr = mr_url(&review.pr);
        let stage = |body: Value| -> Result<String> {
            let url = format!("{mr}/draft_notes");
            let reply = self.http.send("POST", &url, Some(body), Intent::Write)?;
            // The note exists; an unreadable id must be looked up, not sent again.
            id_of(&reply.body).ok_or_else(|| ForgeError::Lost(self.http.host()))
        };
        let mut staged = review.summary_server_id.is_some();
        for (draft, server_id) in &review.drafts {
            if server_id.is_none() {
                let id = stage(note(draft, review))?;
                saved(Step::Staged(draft.id, id))?;
            }
            staged = true;
        }
        if review.summary_server_id.is_none() && !review.summary.trim().is_empty() {
            saved(Step::SummaryStaged(stage(json!({"note": review.summary}))?))?;
            staged = true;
        }
        if staged {
            saved(Step::Publishing)?;
            let url = format!("{mr}/draft_notes/bulk_publish");
            let reply = self.http.send("POST", &url, None, Intent::Write)?;
            // It has no body to check: any other 2xx may be a proxy's page.
            if reply.status != 204 {
                return Err(ForgeError::Lost(self.http.host()));
            }
        }
        saved(Step::Published)?;
        self.send_verdict(&mr, review)?;
        saved(Step::Verdict)
    }

    /// What is not in the list of draft notes, with a saved id or without, is looked for among
    /// the user's own notes: the user may have published it on the web. While `publishing`,
    /// those with an id left the list together, so one note of them shows that all are public;
    /// with none nothing is concluded.
    fn arrived(&self, review: &Outgoing) -> Result<Arrived> {
        let mr = mr_url(&review.pr);
        let listed = self.draft_notes(&mr)?;
        let listed_ids: HashSet<String> = listed.iter().filter_map(id_of).collect();
        let mut owned = saved_ids(review);
        let mut arrived = Arrived::default();
        let summary = (!review.summary.trim().is_empty() || review.summary_server_id.is_some())
            .then(|| {
                let id = review.summary_server_id.as_ref();
                (None, review.summary.as_str(), None, id)
            });
        let comments = (review.drafts.iter()).map(|(draft, id)| {
            let anchor = draft.anchor.as_ref();
            (Some(draft.id), draft.body.as_str(), anchor, id.as_ref())
        });
        // What is looked for among the notes; `None` = the summary.
        let mut sought: Vec<(Option<Ulid>, &str, Option<&PrAnchor>, bool)> = Vec::new();
        for (draft, text, anchor, server_id) in comments.chain(summary) {
            let staged = match server_id {
                Some(id) if listed_ids.contains(id) => Some(id.clone()),
                Some(_) => {
                    sought.push((draft, text, anchor, true));
                    continue;
                }
                None => claim(&listed, &mut owned, text, anchor),
            };
            match (staged, draft) {
                (Some(server), Some(id)) => arrived.staged.push((id, server)),
                (Some(server), None) => arrived.summary_staged = Some(server),
                (None, _) => sought.push((draft, text, anchor, false)),
            }
        }
        if !sought.is_empty() {
            let mut notes = self.own_notes(&mr, review.started_at)?;
            // Those with an id first: they were surely on the host.
            sought.sort_by_key(|(.., had_id)| !had_id);
            let publishing = review.phase == SendPhase::Publishing;
            let (mut together, mut seen) = (Vec::new(), false);
            for (draft, text, anchor, had_id) in sought {
                let text = normal(text);
                let found = notes.iter().position(|n| {
                    normal(n["body"].as_str().unwrap_or_default()) == text
                        && same_place(&n["position"], anchor)
                });
                // Each note stands for one comment only.
                if let Some(found) = found {
                    notes.swap_remove(found);
                }
                if publishing && had_id {
                    seen |= found.is_some();
                    together.push(draft);
                } else if found.is_some() {
                    mark_published(&mut arrived, draft);
                }
            }
            if !together.is_empty() && !seen {
                return Err(ForgeError::Refused(
                    "Mkrew cannot tell whether the comments were published. Check the merge \
                     request, then unlock the review."
                        .into(),
                ));
            }
            for draft in together {
                mark_published(&mut arrived, draft);
            }
        }
        let all_published = arrived.published.len() == review.drafts.len()
            && (review.summary.trim().is_empty() || arrived.summary_published);
        arrived.verdict = all_published && self.has_verdict(&mr, review.verdict)?;
        Ok(arrived)
    }

    fn withdraw(&self, pr: &PrRef, server_ids: &[String]) -> Result<()> {
        let mr = mr_url(pr);
        for id in server_ids {
            let url = format!("{mr}/draft_notes/{id}");
            match self.http.send("DELETE", &url, None, Intent::Write) {
                Ok(_) => {}
                // One that is gone already is fine.
                Err(refused @ ForgeError::Refused(_)) => {
                    let notes = self.draft_notes(&mr)?;
                    if notes.iter().any(|n| id_of(n).as_ref() == Some(id)) {
                        return Err(refused);
                    }
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    fn comment(&self, pr: &PrRef, at: Option<(&PrAnchor, &PrDetail)>, body: &str) -> Result<()> {
        let mr = mr_url(pr);
        let (url, request) = match at {
            Some((anchor, detail)) => {
                let (base, start) = (&detail.base_sha, &detail.start_sha);
                let position = position(anchor, base, start, &detail.summary.head);
                let request = json!({"body": body, "position": position});
                (format!("{mr}/discussions"), request)
            }
            None => (format!("{mr}/notes"), json!({"body": body})),
        };
        let reply = self.http.send("POST", &url, Some(request), Intent::Write)?;
        self.noted(&reply)
    }

    fn reply(&self, pr: &PrRef, thread: &str, body: &str) -> Result<()> {
        let url = format!("{}/discussions/{}/notes", mr_url(pr), encode(thread));
        let request = json!({"body": body});
        let reply = self.http.send("POST", &url, Some(request), Intent::Write)?;
        self.noted(&reply)
    }

    fn resolve(&self, pr: &PrRef, thread: &str, resolved: bool) -> Result<()> {
        let url = format!("{}/discussions/{}", mr_url(pr), encode(thread));
        let request = json!({"resolved": resolved});
        let reply = self.http.send("PUT", &url, Some(request), Intent::Write)?;
        self.http.wrote(&reply, "id")
    }

    fn merge(&self, detail: &PrDetail, method: MergeMethod, delete_branch: bool) -> Result<()> {
        let head = &detail.summary.head;
        let mut request = json!({"sha": head, "should_remove_source_branch": delete_branch});
        // A project that always squashes does so without being told.
        if detail.limits.merge_methods != [MergeMethod::Squash] {
            request["squash"] = (method == MergeMethod::Squash).into();
        }
        let url = format!("{}/merge", mr_url(&detail.summary.pr));
        match self.http.send("PUT", &url, Some(request), Intent::Write) {
            Ok(reply) => self.http.wrote(&reply, "iid"),
            // GitLab answers 401 also to a user who may not merge.
            Err(ForgeError::SignedOut(_)) => Err(ForgeError::Refused(
                "GitLab did not accept the merge.".into(),
            )),
            Err(error) => Err(error),
        }
    }

    fn head_ref(&self, number: u64) -> String {
        format!("refs/merge-requests/{number}/head")
    }
}

/// `None` for a user the host no longer knows.
fn reviewer(user: &Value, state: Option<&str>) -> Option<PrReviewer> {
    Some(PrReviewer {
        login: user["username"].as_str()?.into(),
        state: match state {
            Some("approved") => ReviewState::Approved,
            Some("requested_changes") => ReviewState::ChangesRequested,
            Some("reviewed") => ReviewState::Commented,
            _ => ReviewState::Waiting,
        },
    })
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{
        CiState, LineRef, MergeMethod, PrAnchor, PrRef, ReviewState, Secret, Verdict,
    };
    use serde_json::{Value, json};
    use ulid::Ulid;

    use super::*;
    use crate::forge::fake::{Asked, Host, Say};
    use crate::forge::http::{Auth, Http};
    use crate::forge::{Forge, ForgeError};

    const MRS: &str = "/api/v4/projects/acme%2Fshop/merge_requests";

    fn mr(iid: u64) -> Value {
        json!({
            "iid": iid, "title": "Add retry", "web_url": "https://git.example.com/acme/shop/-/merge_requests/12",
            "state": "opened", "draft": false, "updated_at": "2026-12-01T10:00:00.000Z",
            "source_branch": "retry", "target_branch": "main", "sha": "h1",
            "author": {"username": "minh"}, "description": "Why",
            "diff_refs": {"base_sha": "b1", "start_sha": "s1", "head_sha": "h1"},
            "detailed_merge_status": "not_approved", "user": {"can_merge": true},
            "force_remove_source_branch": true, "head_pipeline": {"id": 9, "status": "running"}
        })
    }

    fn discussion() -> Value {
        json!({"id": "d1", "individual_note": false, "notes": [{
            "id": 5, "body": "Why?", "system": false, "resolvable": true, "resolved": false,
            "created_at": "2026-12-01T10:00:00.000Z", "author": {"username": "lan"},
            "position": {"base_sha": "b1", "start_sha": "s1", "head_sha": "h1", "position_type": "text",
                "old_path": "src/pay.rs", "new_path": "src/pay.rs", "old_line": null, "new_line": 12,
                "line_range": {"start": {"type": "new", "old_line": null, "new_line": 11},
                               "end": {"type": "new", "old_line": null, "new_line": 12}}}}]})
    }

    fn answer(asked: &Asked) -> Say {
        let path = asked.path.split('?').next().unwrap();
        let one = format!("{MRS}/12");
        let body = match path {
            p if p == MRS && asked.path.contains("reviewer_username=lan") => json!([mr(12)]),
            p if p == MRS => json!([mr(12), mr(13)]),
            p if p == one => mr(12),
            p if p == format!("{one}/discussions") => json!([discussion()]),
            p if p == format!("{one}/approvals") => json!({"user_can_approve": true,
                "user_has_approved": false, "approved_by": [{"user": {"username": "hoa"}}]}),
            p if p == format!("{one}/reviewers") => json!([
                {"user": {"username": "lan"}, "state": "unreviewed"},
                {"user": {"username": "hoa"}, "state": "approved"}]),
            p if p == format!("{one}/commits") => json!([
                {"id": "h1", "title": "Add retry", "author_name": "Minh",
                    "created_at": "2026-12-01T09:00:00.000Z"},
                {"id": "h0", "title": "Start", "author_name": "Minh",
                    "created_at": "2026-12-01T08:00:00.000Z"}]),
            "/api/v4/projects/acme%2Fshop/pipelines/9/jobs" => {
                json!([{"name": "test", "status": "running", "web_url": "u"}])
            }
            "/api/v4/projects/acme%2Fshop" => {
                json!({"merge_method": "ff", "squash_option": "default_off"})
            }
            other => panic!("unexpected {other}"),
        };
        Say::Json(200, body)
    }

    /// [`answer`], except that a path ending in `end` gets `say`.
    fn with(
        end: &'static str,
        say: impl Fn() -> Say + Send + 'static,
    ) -> impl FnMut(&Asked) -> Say + Send + 'static {
        move |asked| {
            if asked.path.split('?').next().unwrap().ends_with(end) {
                say()
            } else {
                answer(asked)
            }
        }
    }

    /// [`answer`], with the one merge request replaced.
    fn one(mr: Value) -> impl FnMut(&Asked) -> Say + Send + 'static {
        with("/merge_requests/12", move || Say::Json(200, mr.clone()))
    }

    fn client(version: &str, script: impl FnMut(&Asked) -> Say + Send + 'static) -> (Host, GitLab) {
        let host = Host::start(script);
        let http = Http::new(&host.url, Auth::PrivateToken(Secret("t".into()))).unwrap();
        (host, GitLab::new(http, "lan".into(), Some(version.into())))
    }

    fn pr() -> PrRef {
        PrRef {
            account_id: Ulid::from_parts(1, 1),
            path: "acme/shop".into(),
            number: 12,
        }
    }

    #[test]
    fn a_list_marks_unreviewed_requests() {
        let (host, gitlab) = client("17.1.0", answer);
        let list = gitlab.list(pr().account_id, "acme/shop").unwrap();
        assert_eq!(
            list.iter().map(|p| p.needs_me).collect::<Vec<_>>(),
            [true, false]
        );
        assert_eq!((list[0].ci, list[0].open_threads), (CiState::Running, None));
        assert!(host.asked()[0].headers.contains("private-token: t"));
    }

    #[test]
    fn a_detail_reads_every_part() {
        let (_host, gitlab) = client("17.1.0", answer);
        let got = gitlab.detail(&pr()).unwrap();
        assert_eq!(
            (
                got.base_sha.as_str(),
                got.start_sha.as_str(),
                got.summary.ci
            ),
            ("b1", "s1", CiState::Running)
        );
        let thread = &got.threads[0];
        assert_eq!(thread.anchor.as_ref().unwrap().start.new, Some(11));
        assert!(thread.resolvable && !thread.resolved && !thread.outdated);
        assert!(thread.comments[0].mine);
        assert_eq!(got.summary.open_threads, Some(1));
        assert_eq!(got.reviewers[1].state, ReviewState::Approved);
        assert!(got.limits.merge.unwrap().contains("approval"));
        assert_eq!(
            got.limits.merge_methods,
            [MergeMethod::Merge, MergeMethod::Squash]
        );
        assert_eq!(
            (got.limits.request_changes, got.limits.delete_branch),
            (None, true)
        );
        assert_eq!(got.limits.approve, None);
        assert_eq!(got.limits.summary_for, Vec::<Verdict>::new());
        let commits: Vec<&str> = got.commits.iter().map(|c| c.sha.as_str()).collect();
        assert_eq!(commits, ["h0", "h1"], "oldest first");
        assert_eq!(
            (got.jobs[0].name.as_str(), got.jobs[0].state),
            ("test", CiState::Running)
        );
    }

    #[test]
    fn request_changes_needs_16_9() {
        let (_host, gitlab) = client("16.8.3-ee", answer);
        let limits = gitlab.detail(&pr()).unwrap().limits;
        assert!(limits.request_changes.unwrap().contains("16.9"));
        assert!(at_least(Some("16.10.0"), 16, 9));
        assert!(at_least(Some("17.0.0-pre"), 16, 9));
        assert!(!at_least(None, 16, 9));
    }

    #[test]
    fn a_thread_of_an_older_head_is_outdated() {
        let (_host, gitlab) = client(
            "17.1.0",
            with("/discussions", || {
                let mut old = discussion();
                old["notes"][0]["position"]["head_sha"] = json!("h0");
                Say::Json(200, json!([old]))
            }),
        );
        assert!(gitlab.detail(&pr()).unwrap().threads[0].outdated);
    }

    #[test]
    fn a_comment_of_the_host_is_never_mine() {
        let (_host, gitlab) = client(
            "17.1.0",
            with("/discussions", || {
                Say::Json(
                    200,
                    json!([{"id": "s", "notes": [{"id": 6, "body": "changed the target branch",
                        "system": true, "author": {"username": "lan"}}]}]),
                )
            }),
        );
        let thread = gitlab.detail(&pr()).unwrap().threads.remove(0);
        assert!(thread.comments[0].system && !thread.comments[0].mine);
        assert!(!thread.resolvable && thread.anchor.is_none());
    }

    #[test]
    fn what_a_server_leaves_out_does_not_fail_the_merge_request() {
        let mut bare = mr(12);
        let fields = bare.as_object_mut().unwrap();
        for gone in ["head_pipeline", "user", "force_remove_source_branch"] {
            fields.remove(gone);
        }
        bare["description"] = json!(null);
        bare["author"] = json!(null);
        bare["detailed_merge_status"] = json!(null);
        let (host, gitlab) = client("17.1.0", one(bare));
        let got = gitlab.detail(&pr()).unwrap();
        assert_eq!(
            (got.summary.author, got.summary.ci, got.description.as_str()),
            (None, CiState::None, "")
        );
        assert!(got.jobs.is_empty() && !got.limits.delete_branch);
        assert!(got.limits.merge.unwrap().contains("still checking"));
        assert!(!host.asked().iter().any(|a| a.path.contains("/jobs")));
    }

    #[test]
    fn a_merge_request_still_being_prepared_is_refused_with_a_sentence() {
        let mut new = mr(12);
        new["diff_refs"] = json!(null);
        let (_host, gitlab) = client("17.1.0", one(new));
        let error = gitlab.detail(&pr()).unwrap_err();
        assert!(matches!(error, ForgeError::Refused(_)), "{error:?}");
        assert!(error.to_string().contains("still preparing"), "{error}");
    }

    /// What the list and the detail say about `needs_me` of one merge request.
    fn needs_me(mr: Value, reviewers: Option<Value>) -> (bool, bool) {
        let (_host, gitlab) = client("17.1.0", move |asked| {
            let path = asked.path.split('?').next().unwrap();
            if path == MRS {
                return Say::Json(200, json!([mr]));
            }
            if path.ends_with("/merge_requests/12") {
                return Say::Json(200, mr.clone());
            }
            if path.ends_with("/reviewers") {
                return match &reviewers {
                    Some(body) => Say::Json(200, body.clone()),
                    None => Say::Json(404, json!({"message": "404 Not Found"})),
                };
            }
            answer(asked)
        });
        let list = gitlab.list(pr().account_id, "acme/shop").unwrap();
        (
            list[0].needs_me,
            gitlab.detail(&pr()).unwrap().summary.needs_me,
        )
    }

    #[test]
    fn needs_me_is_the_same_in_the_list_and_the_detail() {
        let mut listed = mr(12);
        listed["reviewers"] = json!([{"username": "lan"}]);
        let mut draft = listed.clone();
        draft["draft"] = json!(true);
        let mut other = listed.clone();
        other["reviewers"] = json!([{"username": "hoa"}]);
        let mine = |state: &str| Some(json!([{"user": {"username": "lan"}, "state": state}]));
        for (mr, reviewers, wanted) in [
            (&listed, mine("unreviewed"), true),
            (&listed, mine("review_started"), true),
            (&listed, mine("reviewed"), false),
            (&listed, mine("requested_changes"), false),
            (&draft, mine("unreviewed"), false),
            // An older server has no list of review states.
            (&listed, None, true),
            // And one that ignores `reviewer_username` answers every merge request.
            (&other, None, false),
        ] {
            let got = needs_me(mr.clone(), reviewers.clone());
            assert_eq!(got, (wanted, wanted), "{reviewers:?}");
        }
    }

    #[test]
    fn approve_says_why_not() {
        for (can, has, wanted) in [
            (false, true, "already approved"),
            (false, false, "does not let you"),
        ] {
            let (_host, gitlab) = client(
                "17.1.0",
                with("/approvals", move || {
                    Say::Json(
                        200,
                        json!({"user_can_approve": can, "user_has_approved": has}),
                    )
                }),
            );
            let reason = gitlab.detail(&pr()).unwrap().limits.approve.unwrap();
            assert!(reason.contains(wanted), "{reason}");
        }
        let (_host, gitlab) = client("17.1.0", with("/approvals", || Say::Json(404, json!({}))));
        assert_eq!(gitlab.detail(&pr()).unwrap().limits.approve, None);
    }

    #[test]
    fn approving_your_own_follows_the_host_where_it_says() {
        for (can, refused) in [(Some(true), false), (Some(false), true), (None, true)] {
            let (_host, gitlab) = client("17.1.0", move |asked| {
                let path = asked.path.split('?').next().unwrap();
                if path.ends_with("/approvals") {
                    return Say::Json(
                        200,
                        can.map_or(json!({}), |can| json!({"user_can_approve": can})),
                    );
                }
                let mut said = answer(asked);
                if let Say::Json(_, body) = &mut said
                    && path.ends_with("/merge_requests/12")
                {
                    body["author"]["username"] = json!("lan");
                }
                said
            });
            let limits = gitlab.detail(&pr()).unwrap().limits;
            assert_eq!(limits.approve.is_some(), refused, "{can:?}");
            assert!(limits.request_changes.is_some());
        }
    }

    #[test]
    fn a_note_of_quick_actions_only_counts() {
        let (_host, gitlab) = client("17.1.0", |_| {
            Say::Json(202, json!({"commands_changes": {}}))
        });
        gitlab.comment(&pr(), None, "/close").unwrap();
        gitlab.reply(&pr(), "d1", "/close").unwrap();
    }

    #[test]
    fn discussions_follow_the_next_page() {
        let (_host, gitlab) = client("17.1.0", |asked| {
            if asked.path.contains("/discussions") && !asked.path.ends_with("&page=2") {
                return Say::Head(
                    200,
                    vec![("x-next-page", "2".into())],
                    json!([discussion()]),
                );
            }
            answer(asked)
        });
        assert_eq!(gitlab.detail(&pr()).unwrap().threads.len(), 2);
    }

    #[test]
    fn a_host_that_always_names_a_next_page_is_left_at_the_cap() {
        let (host, gitlab) = client(
            "17.1.0",
            with("/discussions", || {
                Say::Head(
                    200,
                    vec![("x-next-page", "2".into())],
                    json!([discussion()]),
                )
            }),
        );
        assert_eq!(gitlab.detail(&pr()).unwrap().threads.len(), 10);
        let asked = host.asked();
        let read = asked.iter().filter(|a| a.path.contains("/discussions"));
        assert_eq!(read.count(), 10);
    }

    #[test]
    fn a_token_needs_the_api_scope_when_the_server_tells() {
        for (status, scopes, ok) in [
            (200, json!(["read_api", "api"]), true),
            (200, json!(["read_api"]), false),
            // Another kind of token, or a server without this address.
            (404, json!(null), true),
            (400, json!(null), true),
            (401, json!(null), true),
            (403, json!(null), true),
            // An answer without the list.
            (200, json!(null), true),
        ] {
            let host = Host::start(move |asked| match asked.path.as_str() {
                "/api/v4/user" => Say::Json(200, json!({"username": "lan"})),
                "/api/v4/version" => Say::Json(200, json!({"version": "17.1.0-ee"})),
                "/api/v4/personal_access_tokens/self" => {
                    Say::Json(status, json!({"scopes": scopes}))
                }
                other => panic!("unexpected {other}"),
            });
            let http = Http::new(&host.url, Auth::PrivateToken(Secret("t".into()))).unwrap();
            let got = GitLab::new(http, String::new(), None).identity();
            assert_eq!(got.is_ok(), ok, "{status} {got:?}");
            if let Ok(identity) = got {
                assert_eq!(identity.version.as_deref(), Some("17.1.0-ee"));
            }
        }
    }

    fn anchor(start: LineRef, end: LineRef) -> PrAnchor {
        PrAnchor {
            old_path: "a.rs".into(),
            new_path: "b.rs".into(),
            start,
            end,
            start_at: None,
            end_at: None,
        }
    }

    const SAME: LineRef = LineRef {
        old: Some(4),
        new: Some(6),
    };
    const ADDED: LineRef = LineRef {
        old: None,
        new: Some(10),
    };
    const REMOVED: LineRef = LineRef {
        old: Some(9),
        new: None,
    };
    /// `printf b.rs | sha1sum`
    const B_RS: &str = "019c2094bcd5462e2662e98beb9d754ad0fe6026";

    #[test]
    fn a_position_names_both_numbers_only_for_an_unchanged_line() {
        let one = position(&anchor(SAME, SAME), "b", "s", "h");
        assert_eq!((&one["old_line"], &one["new_line"]), (&json!(4), &json!(6)));
        assert_eq!(one.get("line_range"), None);
        let removed = position(&anchor(REMOVED, REMOVED), "b", "s", "h");
        assert_eq!(removed["old_line"], 9);
        assert_eq!(removed.get("new_line"), None);
    }

    #[test]
    fn a_range_names_its_lines_by_both_counters() {
        let mut range = anchor(REMOVED, ADDED);
        range.start_at = Some((9, 10));
        range.end_at = Some((10, 10));
        let at = position(&range, "b", "s", "h");
        assert_eq!(at.get("old_line"), None);
        // The documented shape: an added line, `old_line: null`, a code ending in `_10_10`.
        assert_eq!(
            at["line_range"],
            json!({
                "start": {"line_code": format!("{B_RS}_9_10"), "type": "old", "old_line": 9},
                "end": {"line_code": format!("{B_RS}_10_10"), "type": "new", "new_line": 10},
            })
        );
    }

    #[test]
    fn a_range_without_both_counters_has_no_line_code() {
        let mut range = anchor(SAME, ADDED);
        range.end_at = Some((10, 10));
        assert_eq!(
            position(&range, "b", "s", "h")["line_range"],
            json!({
                "start": {"old_line": 4, "new_line": 6},
                "end": {"type": "new", "new_line": 10},
            })
        );
    }

    #[test]
    fn each_merge_status_has_its_sentence() {
        const CHECKING: &str = "GitLab is still checking it.";
        const OTHER: &str = "GitLab does not allow this merge yet.";
        let mr = |extra: Value| {
            let mut mr = json!({"state": "opened"});
            for (key, value) in extra.as_object().unwrap() {
                mr[key] = value.clone();
            }
            mr
        };
        let detailed = |status: &str| mr(json!({"detailed_merge_status": status}));
        for (status, wanted) in [
            ("not_approved", "It needs more approvals."),
            ("ci_must_pass", "Its pipeline has not passed."),
            ("ci_still_running", "Its pipeline has not passed."),
            ("conflict", "It has conflicts with its target."),
            ("broken_status", "It has conflicts with its target."),
            ("discussions_not_resolved", "It has open threads."),
            ("draft_status", "It is a draft."),
            ("need_rebase", "It must be rebased first."),
            ("requested_changes", "A reviewer requested changes."),
            ("not_open", "It is not open."),
            ("merge_request_blocked", "Another merge request blocks it."),
            ("checking", CHECKING),
            ("unchecked", CHECKING),
            ("preparing", CHECKING),
            ("approvals_syncing", CHECKING),
            ("status_checks_must_pass", OTHER),
            ("something_new", OTHER),
        ] {
            assert_eq!(merge_refusal(&detailed(status)), Some(wanted), "{status}");
        }
        assert_eq!(merge_refusal(&detailed("mergeable")), None);
        for (extra, wanted) in [
            (json!({}), Some(CHECKING)),
            (json!({"merge_status": "can_be_merged"}), None),
            (
                json!({"merge_status": "cannot_be_merged"}),
                Some("It has conflicts with its target."),
            ),
            (json!({"merge_status": "unchecked"}), Some(CHECKING)),
            (json!({"merge_status": "checking"}), Some(CHECKING)),
            (
                json!({"merge_status": "cannot_be_merged_recheck"}),
                Some(CHECKING),
            ),
            (
                json!({"merge_status": "can_be_merged", "blocking_discussions_resolved": false}),
                Some("It has open threads."),
            ),
            (
                json!({"merge_status": "can_be_merged", "work_in_progress": true}),
                Some("It is a draft."),
            ),
            (
                json!({"merge_status": "can_be_merged", "state": "closed"}),
                Some("It is not open."),
            ),
            (
                json!({"detailed_merge_status": "mergeable", "draft": true}),
                Some("It is a draft."),
            ),
            (
                json!({"detailed_merge_status": "mergeable", "user": {"can_merge": false}}),
                Some("You cannot merge in this project."),
            ),
        ] {
            assert_eq!(merge_refusal(&mr(extra.clone())), wanted, "{extra}");
        }
    }

    type Write = Box<dyn Fn(&GitLab, &PrDetail) -> crate::forge::Result<()>>;

    fn boxed(write: impl Fn(&GitLab, &PrDetail) -> crate::forge::Result<()> + 'static) -> Write {
        Box::new(write)
    }

    fn line_12() -> PrAnchor {
        let line = LineRef {
            old: None,
            new: Some(12),
        };
        anchor(line, line)
    }

    /// The six writes with what each one asks.
    fn writes(detail: &PrDetail) -> Vec<(Write, &'static str, String, Value)> {
        let one = format!("{MRS}/12");
        let at = position(
            &line_12(),
            &detail.base_sha,
            &detail.start_sha,
            &detail.summary.head,
        );
        vec![
            (
                boxed(|g, d| g.comment(&pr(), Some((&line_12(), d)), "a")),
                "POST",
                format!("{one}/discussions"),
                json!({"body": "a", "position": at}),
            ),
            (
                boxed(|g, _| g.comment(&pr(), None, "b")),
                "POST",
                format!("{one}/notes"),
                json!({"body": "b"}),
            ),
            (
                boxed(|g, _| g.reply(&pr(), "d1", "c")),
                "POST",
                format!("{one}/discussions/d1/notes"),
                json!({"body": "c"}),
            ),
            (
                boxed(|g, _| g.resolve(&pr(), "d1", true)),
                "PUT",
                format!("{one}/discussions/d1"),
                json!({"resolved": true}),
            ),
            (
                boxed(|g, _| g.resolve(&pr(), "d/../1", false)),
                "PUT",
                format!("{one}/discussions/d%2F..%2F1"),
                json!({"resolved": false}),
            ),
            (
                boxed(|g, d| g.merge(d, MergeMethod::Squash, true)),
                "PUT",
                format!("{one}/merge"),
                json!({"sha": "h1", "squash": true, "should_remove_source_branch": true}),
            ),
        ]
    }

    #[test]
    fn each_write_is_one_request_also_when_its_answer_is_lost() {
        let (_host, gitlab) = client("17.1.0", answer);
        let detail = gitlab.detail(&pr()).unwrap();
        for (write, method, path, body) in writes(&detail) {
            let (host, gitlab) = client("17.1.0", |_| {
                Say::Json(
                    200,
                    json!({"id": 1, "iid": 12, "approved_by": [], "data": {"mergeRequestRequestChanges": {}}}),
                )
            });
            write(&gitlab, &detail).unwrap();
            let asked = host.asked();
            assert_eq!(asked.len(), 1, "{path}");
            assert_eq!(
                (asked[0].method.as_str(), &asked[0].path, &asked[0].body),
                (method, &path, &body)
            );
            // The last one: a 200 that is not the host's, as of a proxy page.
            let lost: [fn() -> Say; 3] = [
                || Say::Cut(json!(null)),
                || Say::Json(502, json!({})),
                || Say::Json(200, json!("<html>")),
            ];
            for say in lost {
                let (host, gitlab) = client("17.1.0", move |_| say());
                let lost = write(&gitlab, &detail);
                assert!(matches!(lost, Err(ForgeError::Lost(_))), "{path}");
                assert_eq!(host.asked().len(), 1, "{path}");
            }
        }
    }

    fn loaded() -> PrDetail {
        let (_host, gitlab) = client("17.1.0", answer);
        gitlab.detail(&pr()).unwrap()
    }

    #[test]
    fn squash_is_left_to_a_project_that_always_does_it() {
        let (host, gitlab) = client("17.1.0", |_| Say::Json(200, json!({"iid": 12})));
        let mut detail = loaded();
        detail.limits.merge_methods = vec![MergeMethod::Squash];
        gitlab.merge(&detail, MergeMethod::Squash, false).unwrap();
        detail.limits.merge_methods = vec![MergeMethod::Merge, MergeMethod::Squash];
        gitlab.merge(&detail, MergeMethod::Merge, false).unwrap();
        let asked = host.asked();
        assert_eq!(
            asked[0].body,
            json!({"sha": "h1", "should_remove_source_branch": false})
        );
        assert_eq!(asked[1].body["squash"], false);
    }

    #[test]
    fn a_merge_of_another_head_or_without_the_right_says_so() {
        let detail = loaded();
        let merge = |status| {
            let (_host, gitlab) = client("17.1.0", move |_| Say::Json(status, json!({})));
            gitlab
                .merge(&detail, MergeMethod::Merge, false)
                .unwrap_err()
        };
        assert_eq!(merge(409), ForgeError::HeadMoved);
        // 401 is also GitLab's answer to who may not merge: the sign-in is fine.
        assert!(matches!(merge(401), ForgeError::Refused(_)));
    }
}
