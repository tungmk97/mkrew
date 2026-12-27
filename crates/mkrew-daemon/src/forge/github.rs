//! GitHub over REST and GraphQL. github.com is `https://api.github.com` for both.

use mkrew_protocol::{
    CiJob, CiState, DiffSide, LineRef, MergeMethod, PrAnchor, PrComment, PrCommit, PrDetail,
    PrLimits, PrRef, PrReviewer, PrState, PrSummary, PrThread, ReviewState, Verdict,
};
use serde_json::{Value, json};
use ulid::Ulid;
use ureq::http::HeaderMap;

use super::http::{Http, Intent, encode, reason, spent};
use super::{
    Arrived, Forge, ForgeError, Identity, Outgoing, Result, Step, field, nodes, normal, time,
    unreadable, window_start,
};

/// ponytail: pages read at most (200 pull requests, 1000 threads); what was read is returned.
const LIST_PAGES: usize = 4;
const THREAD_PAGES: usize = 10;
// Pruning takes a list this long as cut (50 per page, see `LIST`).
const _: () = assert!(LIST_PAGES * 50 == mkrew_store::PR_LIST_CAP);
/// Pages of reviews, or of the comments of one, read to find what was sent. They are oldest
/// first, so a list that is longer is an error and not cut.
const SENT_PAGES: usize = 30;

const SUMMARY: &str = "fragment S on PullRequest { number title url state isDraft updatedAt \
  headRefName baseRefName headRefOid baseRefOid author { login } \
  commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } }";

const LIST: &str = "query($owner: String!, $name: String!, $asked: String!, $after: String) { \
  viewer { login } \
  repository(owner: $owner, name: $name) { pullRequests(states: OPEN, first: 50, after: $after, \
    orderBy: {field: UPDATED_AT, direction: DESC}) { nodes { ...S } pageInfo { hasNextPage endCursor } } } \
  asked: search(type: ISSUE, first: 100, query: $asked) { nodes { ... on PullRequest { number } } } }";

const DETAIL: &str = "query($owner: String!, $name: String!, $number: Int!, $asked: String!, $after: String) { \
  viewer { login } \
  repository(owner: $owner, name: $name) { mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed \
    deleteBranchOnMerge viewerPermission pullRequest(number: $number) { ...S body mergeStateStatus \
      reviewRequests(first: 50) { nodes { requestedReviewer { ... on User { login } ... on Team { name } } } } \
      latestReviews(first: 50) { nodes { author { login } state } } \
      allCommits: commits(first: 100) { nodes { commit { oid messageHeadline committedDate author { name } } } } \
      checks: commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100) { nodes { \
        ... on CheckRun { name status conclusion detailsUrl } ... on StatusContext { context state targetUrl } } } } } } } \
      comments(last: 100) { nodes { id body createdAt author { login } } } \
      reviews(last: 100) { nodes { id state body createdAt author { login } } } \
      reviewThreads(first: 100, after: $after) { pageInfo { hasNextPage endCursor } nodes { \
        id isResolved isOutdated path line startLine diffSide startDiffSide \
        comments(first: 100) { nodes { fullDatabaseId state body createdAt author { login } } } } } } } \
  asked: search(type: ISSUE, first: 100, query: $asked) { nodes { ... on PullRequest { number } } } }";

const HEAD: &str = "query($owner: String!, $name: String!, $number: Int!) { \
  repository(owner: $owner, name: $name) { pullRequest(number: $number) { headRefOid } } }";

/// What says whether the branch of a merged pull request may be deleted.
const BRANCH: &str = "query($owner: String!, $name: String!, $number: Int!) { \
  repository(owner: $owner, name: $name) { defaultBranchRef { name } \
    pullRequest(number: $number) { headRefName baseRefName headRef { target { oid } } \
    headRepository { nameWithOwner } } } }";

const REPLY: &str = "mutation($thread: ID!, $body: String!) { \
  addPullRequestReviewThreadReply(input: {pullRequestReviewThreadId: $thread, body: $body}) \
  { clientMutationId } }";
const RESOLVE: &str = "mutation($thread: ID!) { \
  resolveReviewThread(input: {threadId: $thread}) { clientMutationId } }";
const UNRESOLVE: &str = "mutation($thread: ID!) { \
  unresolveReviewThread(input: {threadId: $thread}) { clientMutationId } }";

pub struct GitHub {
    http: Http,
}

impl GitHub {
    pub fn new(http: Http) -> Self {
        Self { http }
    }

    /// The answer of a query; refused when GitHub gave no `data.repository.<wanted>`.
    fn query(&self, query: String, variables: Value, wanted: &str) -> Result<Value> {
        let body = json!({"query": query, "variables": variables});
        let reply = self
            .http
            .send("POST", "/graphql", Some(body), Intent::Read)?;
        let first = &reply.body["errors"][0];
        if reply.body["data"]["repository"][wanted].is_null() && !first.is_null() {
            // GraphQL reports its rate limit with a 200.
            if first["type"] == "RATE_LIMITED" || spent(&reply.headers) {
                return Err(self.http.limited(&reply.headers));
            }
            return Err(ForgeError::Refused(
                reason(first).unwrap_or_else(|| "GitHub refused the query".into()),
            ));
        }
        Ok(reply.body)
    }

    /// A GraphQL write. An error comes with a 200.
    fn mutate(&self, query: &str, variables: Value) -> Result<()> {
        let body = json!({"query": query, "variables": variables});
        let reply = self
            .http
            .send("POST", "/graphql", Some(body), Intent::Write)?;
        let first = &reply.body["errors"][0];
        if first.is_null() {
            return self.http.wrote(&reply, "data");
        }
        if first["type"] == "RATE_LIMITED" {
            return Err(self.http.limited(&reply.headers));
        }
        Err(ForgeError::Refused(
            reason(first).unwrap_or_else(|| "GitHub refused the change".into()),
        ))
    }

    /// Deletes the head branch of a merged pull request when it is a branch of this repository
    /// that is neither its target nor the default one, and still at `merged`: a commit pushed
    /// since would be lost with it.
    fn delete_head_branch(&self, pr: &PrRef, merged: &str) -> Result<()> {
        let (owner, name) = split(&pr.path)?;
        let variables = json!({"owner": owner, "name": name, "number": pr.number});
        let body = self.query(BRANCH.into(), variables, "pullRequest")?;
        let host = self.http.host();
        let repo = &body["data"]["repository"];
        let pull = &repo["pullRequest"];
        let branch: String = field(&host, pull, "headRefName")?;
        let target: String = field(&host, pull, "baseRefName")?;
        let default: String = field(&host, repo, "defaultBranchRef.name")?;
        // Null when the fork it was in is gone.
        let ours = pull["headRepository"]["nameWithOwner"]
            .as_str()
            .is_some_and(|from| from.eq_ignore_ascii_case(&pr.path));
        // Null when the branch is gone already.
        let moved = pull["headRef"]["target"]["oid"].as_str() != Some(merged);
        if !ours || moved || branch == target || branch == default {
            return Ok(());
        }
        let segments: Vec<String> = branch.split('/').map(encode).collect();
        let url = format!(
            "{}/git/refs/heads/{}",
            repo_url(&pr.path)?,
            segments.join("/")
        );
        self.http.send("DELETE", &url, None, Intent::Write)?;
        Ok(())
    }

    /// Every item of a REST list, with the headers of the last page; `path` has no query.
    fn all(&self, path: &str) -> Result<(Vec<Value>, HeaderMap)> {
        let mut out = Vec::new();
        for page in 1..=SENT_PAGES {
            let reply = self.http.get(&format!("{path}?per_page=100&page={page}"))?;
            let Value::Array(items) = reply.body else {
                return Err(unreadable(&self.http.host(), "list"));
            };
            let last = items.len() < 100;
            out.extend(items);
            if last {
                return Ok((out, reply.headers));
            }
        }
        Err(ForgeError::Refused(
            "There are too many reviews to check what was sent.".into(),
        ))
    }

    /// The cursor of the next page of `connection`.
    fn next_page(&self, connection: &Value) -> Result<Option<String>> {
        let host = self.http.host();
        if !field::<bool>(&host, connection, "pageInfo.hasNextPage")? {
            return Ok(None);
        }
        field(&host, connection, "pageInfo.endCursor").map(Some)
    }

    fn summary(&self, node: &Value, account: Ulid, path: &str, viewer: &str) -> Result<PrSummary> {
        let host = self.http.host();
        let text = |key| field::<String>(&host, node, key);
        let author: Option<String> = field(&host, node, "author.login")?;
        let rollup = &node["commits"]["nodes"][0]["commit"]["statusCheckRollup"]["state"];
        Ok(PrSummary {
            pr: PrRef {
                account_id: account,
                path: path.into(),
                number: field(&host, node, "number")?,
            },
            title: text("title")?,
            url: text("url")?,
            state: match text("state")?.as_str() {
                "OPEN" => PrState::Open,
                "MERGED" => PrState::Merged,
                _ => PrState::Closed,
            },
            draft: field(&host, node, "isDraft")?,
            source_branch: text("headRefName")?,
            target_branch: text("baseRefName")?,
            head: text("headRefOid")?,
            updated_at: time(&text("updatedAt")?),
            ci: ci(rollup.as_str()),
            open_threads: None,
            // The caller knows: see `asks`.
            needs_me: false,
            mine: author.as_deref() == Some(viewer),
            author,
        })
    }

    fn comment_of(&self, node: &Value, id: String, viewer: &str) -> Result<PrComment> {
        let host = self.http.host();
        let author: Option<String> = field(&host, node, "author.login")?;
        Ok(PrComment {
            id,
            mine: author.as_deref() == Some(viewer),
            author,
            body: field(&host, node, "body")?,
            created_at: time(&field::<String>(&host, node, "createdAt")?),
            system: false,
        })
    }

    fn thread(&self, node: &Value, viewer: &str) -> Result<PrThread> {
        let host = self.http.host();
        let path: String = field(&host, node, "path")?;
        let at = |side: &Value, line: u32| {
            if side == "LEFT" {
                LineRef {
                    old: Some(line),
                    new: None,
                }
            } else {
                LineRef {
                    old: None,
                    new: Some(line),
                }
            }
        };
        let line: Option<u32> = field(&host, node, "line")?;
        let none = LineRef {
            old: None,
            new: None,
        };
        let end = line.map_or(none, |line| at(&node["diffSide"], line));
        let start = match (line, field::<Option<u32>>(&host, node, "startLine")?) {
            (Some(_), Some(first)) => {
                let side = &node["startDiffSide"];
                at(
                    if side.is_null() {
                        &node["diffSide"]
                    } else {
                        side
                    },
                    first,
                )
            }
            _ => end,
        };
        let comments = nodes(&host, node, "comments.nodes")?
            .iter()
            .filter(|c| !pending(c))
            .map(|c| self.comment_of(c, field(&host, c, "fullDatabaseId")?, viewer))
            .collect::<Result<_>>()?;
        Ok(PrThread {
            id: field(&host, node, "id")?,
            anchor: Some(PrAnchor {
                old_path: path.clone(),
                new_path: path,
                start,
                end,
                start_at: None,
                end_at: None,
            }),
            outdated: line.is_none() || field(&host, node, "isOutdated")?,
            resolvable: true,
            resolved: field(&host, node, "isResolved")?,
            comments,
        })
    }

    /// Comments of the conversation and reviews with words, each its own thread.
    fn general(&self, pull: &Value, viewer: &str, threads: &mut Vec<PrThread>) -> Result<()> {
        let host = self.http.host();
        for path in ["comments.nodes", "reviews.nodes"] {
            for node in nodes(&host, pull, path)? {
                if node["body"].as_str() == Some("") || pending(node) {
                    continue;
                }
                let id: String = field(&host, node, "id")?;
                threads.push(PrThread {
                    id: id.clone(),
                    anchor: None,
                    outdated: false,
                    resolvable: false,
                    resolved: false,
                    comments: vec![self.comment_of(node, id, viewer)?],
                });
            }
        }
        Ok(())
    }

    fn reviewers(&self, pull: &Value) -> Result<Vec<PrReviewer>> {
        let host = self.http.host();
        let mut reviewers = Vec::new();
        for node in nodes(&host, pull, "reviewRequests.nodes")? {
            let asked = &node["requestedReviewer"];
            // A team has a name; one the token may not see is null.
            if let Some(login) = asked["login"].as_str().or_else(|| asked["name"].as_str()) {
                reviewers.push(PrReviewer {
                    login: login.into(),
                    state: ReviewState::Waiting,
                });
            }
        }
        for node in nodes(&host, pull, "latestReviews.nodes")? {
            if pending(node) {
                continue;
            }
            let Some(login) = node["author"]["login"].as_str() else {
                continue;
            };
            if reviewers.iter().any(|r| r.login == login) {
                continue;
            }
            reviewers.push(PrReviewer {
                login: login.into(),
                state: match node["state"].as_str() {
                    Some("APPROVED") => ReviewState::Approved,
                    Some("CHANGES_REQUESTED") => ReviewState::ChangesRequested,
                    _ => ReviewState::Commented,
                },
            });
        }
        Ok(reviewers)
    }

    /// ponytail: the first 100 commits; page them when a longer pull request matters.
    fn commits(&self, pull: &Value) -> Result<Vec<PrCommit>> {
        let host = self.http.host();
        nodes(&host, pull, "allCommits.nodes")?
            .iter()
            .map(|node| {
                let commit = &node["commit"];
                Ok(PrCommit {
                    sha: field(&host, commit, "oid")?,
                    title: field(&host, commit, "messageHeadline")?,
                    author: commit["author"]["name"].as_str().unwrap_or_default().into(),
                    created_at: time(&field::<String>(&host, commit, "committedDate")?),
                })
            })
            .collect()
    }
}

/// A review or a comment of one that the viewer has not submitted.
fn pending(node: &Value) -> bool {
    node["state"] == "PENDING"
}

/// The search for what waits for the viewer's review, team requests included. GitHub drops
/// the request once the user reviews, so this is "not reviewed since asked".
fn asked_query(path: &str) -> String {
    format!("repo:{path} is:open is:pr draft:false review-requested:@me")
}

/// Whether that search found the pull request.
fn asks(data: &Value, number: u64) -> bool {
    let found = data["asked"]["nodes"].as_array();
    found.is_some_and(|all| all.iter().any(|a| a["number"] == number))
}

/// The state of a commit status or of the roll-up of all checks.
fn ci(state: Option<&str>) -> CiState {
    match state {
        Some("SUCCESS") => CiState::Passed,
        Some("FAILURE" | "ERROR") => CiState::Failed,
        Some("PENDING" | "EXPECTED") => CiState::Running,
        _ => CiState::None,
    }
}

fn jobs(pull: &Value) -> Vec<CiJob> {
    let contexts = &pull["checks"]["nodes"][0]["commit"]["statusCheckRollup"]["contexts"]["nodes"];
    contexts
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|node| {
            let (name, state, url) = if let Some(name) = node["name"].as_str() {
                let state = match (node["status"].as_str(), node["conclusion"].as_str()) {
                    (Some("COMPLETED"), Some("SUCCESS")) => CiState::Passed,
                    (Some("COMPLETED"), Some("NEUTRAL" | "SKIPPED")) => CiState::None,
                    (Some("COMPLETED"), _) => CiState::Failed,
                    _ => CiState::Running,
                };
                (name, state, &node["detailsUrl"])
            } else {
                let state = ci(node["state"].as_str());
                (node["context"].as_str()?, state, &node["targetUrl"])
            };
            Some(CiJob {
                name: name.into(),
                state,
                url: url.as_str().map(Into::into),
            })
        })
        .collect()
}

fn limits(repo: &Value, pull: &Value, mine: bool) -> PrLimits {
    let own = mine.then(|| "You cannot review your own pull request.".to_owned());
    let may_merge = matches!(
        repo["viewerPermission"].as_str(),
        Some("ADMIN" | "MAINTAIN" | "WRITE")
    );
    let merge = if may_merge {
        match pull["mergeStateStatus"].as_str() {
            Some("CLEAN" | "UNSTABLE" | "HAS_HOOKS") => None,
            Some("BLOCKED") => {
                Some("The repository's rules do not allow it yet (approvals or checks).")
            }
            Some("BEHIND") => Some("The branch is behind its target."),
            Some("DIRTY") => Some("It has conflicts with its target."),
            Some("DRAFT") => Some("It is a draft."),
            _ => Some("GitHub is still checking it."),
        }
    } else {
        Some("You cannot merge in this repository.")
    };
    PrLimits {
        approve: own.clone(),
        request_changes: own,
        merge: merge.map(Into::into),
        summary_for: vec![Verdict::Comment, Verdict::RequestChanges],
        merge_methods: [
            ("mergeCommitAllowed", MergeMethod::Merge),
            ("squashMergeAllowed", MergeMethod::Squash),
            ("rebaseMergeAllowed", MergeMethod::Rebase),
        ]
        .into_iter()
        .filter(|(key, _)| repo[*key] == true)
        .map(|(_, method)| method)
        .collect(),
        delete_branch: repo["deleteBranchOnMerge"] == true,
    }
}

/// The summary, then the comments without lines, a blank line between two.
fn review_body(review: &Outgoing) -> String {
    let general = review.drafts.iter().filter(|(d, _)| d.anchor.is_none());
    std::iter::once(review.summary.as_str())
        .filter(|summary| !summary.trim().is_empty())
        .chain(general.map(|(d, _)| d.body.as_str()))
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The comments of the review that sit on lines.
fn review_comments(review: &Outgoing) -> Vec<Value> {
    (review.drafts.iter())
        .filter_map(|(draft, _)| Some(line_comment(draft.anchor.as_ref()?, &draft.body)))
        .collect()
}

/// A comment on the lines of `at`.
fn line_comment(at: &PrAnchor, body: &str) -> Value {
    let side = |line: LineRef| match line.side() {
        DiffSide::New => "RIGHT",
        DiffSide::Old => "LEFT",
    };
    let mut comment = json!({"path": at.new_path, "body": body,
        "line": at.end.new.or(at.end.old), "side": side(at.end)});
    if at.start != at.end {
        comment["start_line"] = json!(at.start.new.or(at.start.old));
        comment["start_side"] = side(at.start).into();
    }
    comment
}

/// What tells two sets of comments apart: the paths and texts, in any order.
fn said(comments: &[Value]) -> Vec<(&str, String)> {
    let text = |value: &Value| normal(value.as_str().unwrap_or_default());
    let mut all: Vec<_> = comments
        .iter()
        .map(|c| (c["path"].as_str().unwrap_or_default(), text(&c["body"])))
        .collect();
    all.sort_unstable();
    all
}

/// `owner/name`, split at the first `/`.
fn split(path: &str) -> Result<(&str, &str)> {
    path.split_once('/')
        .ok_or_else(|| ForgeError::Refused(format!("{path} is not a repository of GitHub")))
}

fn repo_url(path: &str) -> Result<String> {
    let (owner, name) = split(path)?;
    Ok(format!("/repos/{}/{}", encode(owner), encode(name)))
}

impl Forge for GitHub {
    fn identity(&self) -> Result<Identity> {
        let reply = self.http.get("/user")?;
        // Classic tokens only; a fine-grained token sends no scopes.
        if let Some(scopes) = reply.headers.get("x-oauth-scopes")
            && !scopes
                .to_str()
                .is_ok_and(|s| s.split(',').any(|scope| scope.trim() == "repo"))
        {
            return Err(ForgeError::Refused(
                "The token needs the scope repo.".into(),
            ));
        }
        Ok(Identity {
            login: field(&self.http.host(), &reply.body, "login")?,
            version: None,
        })
    }

    fn can_read(&self, path: &str) -> Result<bool> {
        match self.http.get(&repo_url(path)?) {
            Ok(_) => Ok(true),
            Err(ForgeError::Refused(_)) => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn list(&self, account: Ulid, path: &str) -> Result<Vec<PrSummary>> {
        let (owner, name) = split(path)?;
        let host = self.http.host();
        let asked = asked_query(path);
        let mut prs = Vec::new();
        let mut after = None;
        for _ in 0..LIST_PAGES {
            let variables = json!({"owner": owner, "name": name, "asked": asked, "after": after});
            let body = self.query(format!("{LIST} {SUMMARY}"), variables, "pullRequests")?;
            let data = &body["data"];
            let viewer: String = field(&host, data, "viewer.login")?;
            let connection = &data["repository"]["pullRequests"];
            for node in nodes(&host, connection, "nodes")? {
                let mut summary = self.summary(node, account, path, &viewer)?;
                summary.needs_me = asks(data, summary.pr.number);
                prs.push(summary);
            }
            after = self.next_page(connection)?;
            if after.is_none() {
                break;
            }
        }
        Ok(prs)
    }

    fn detail(&self, pr: &PrRef) -> Result<PrDetail> {
        let (owner, name) = split(&pr.path)?;
        let host = self.http.host();
        let asked = asked_query(&pr.path);
        let page = |after: Option<String>| {
            let variables = json!({"owner": owner, "name": name, "number": pr.number,
                "asked": asked, "after": after});
            self.query(format!("{DETAIL} {SUMMARY}"), variables, "pullRequest")
        };
        let body = page(None)?;
        let data = &body["data"];
        let viewer: String = field(&host, data, "viewer.login")?;
        let repo = &data["repository"];
        let pull = &repo["pullRequest"];

        let reviewers = self.reviewers(pull)?;
        let mut summary = self.summary(pull, pr.account_id, &pr.path, &viewer)?;
        summary.needs_me = asks(data, pr.number);
        let start_sha: String = field(&host, pull, "baseRefOid")?;

        let mut threads = Vec::new();
        self.general(pull, &viewer, &mut threads)?;
        let mut connection = &pull["reviewThreads"];
        let mut more;
        for read in 1..=THREAD_PAGES {
            for node in nodes(&host, connection, "nodes")? {
                let thread = self.thread(node, &viewer)?;
                // Nothing but the viewer's unsent words.
                if !thread.comments.is_empty() {
                    threads.push(thread);
                }
            }
            if read == THREAD_PAGES {
                break;
            }
            let Some(after) = self.next_page(connection)? else {
                break;
            };
            more = page(Some(after))?;
            connection = &more["data"]["repository"]["pullRequest"]["reviewThreads"];
        }
        let open = threads.iter().filter(|t| t.resolvable && !t.resolved);
        summary.open_threads = u32::try_from(open.count()).ok();

        let compare = self.http.get(&format!(
            "{}/compare/{}...{}?per_page=1",
            repo_url(&pr.path)?,
            encode(&start_sha),
            encode(&summary.head),
        ))?;
        Ok(PrDetail {
            description: field(&host, pull, "body")?,
            base_sha: field(&host, &compare.body, "merge_base_commit.sha")?,
            start_sha,
            reviewers,
            jobs: jobs(pull),
            commits: self.commits(pull)?,
            threads,
            limits: limits(repo, pull, summary.mine),
            loaded_at: crate::server::now_ms(),
            reviewed_head: None,
            checkout_task: None,
            summary,
        })
    }

    fn head(&self, pr: &PrRef) -> Result<String> {
        let (owner, name) = split(&pr.path)?;
        let variables = json!({"owner": owner, "name": name, "number": pr.number});
        let body = self.query(HEAD.into(), variables, "pullRequest")?;
        field(
            &self.http.host(),
            &body["data"]["repository"]["pullRequest"],
            "headRefOid",
        )
    }

    /// GitHub takes a review in one request, so there are no draft notes on the host.
    fn other_drafts(&self, _pr: &PrRef, _ours: &[String]) -> Result<u32> {
        Ok(0)
    }

    fn unsaved_drafts(&self, _review: &Outgoing) -> Result<Vec<String>> {
        Ok(Vec::new())
    }

    /// One request, all or nothing. `Published` is not reported: the drafts stay until the
    /// sender drops the whole review, so a stop in between still finds it on the host.
    fn send(&self, review: &Outgoing, saved: &mut dyn FnMut(Step) -> Result<()>) -> Result<()> {
        let event = match review.verdict {
            Verdict::Comment => "COMMENT",
            Verdict::Approve => "APPROVE",
            Verdict::RequestChanges => "REQUEST_CHANGES",
        };
        let mut request = json!({"commit_id": review.head, "event": event,
            "comments": review_comments(review)});
        let body = review_body(review);
        if !body.is_empty() {
            request["body"] = body.into();
        }
        let url = format!(
            "{}/pulls/{}/reviews",
            repo_url(&review.pr.path)?,
            review.pr.number
        );
        let reply = self
            .http
            .send("POST", &url, Some(request), Intent::Write)
            .map_err(|error| match error {
                ForgeError::Refused(reason) if reason.contains("pending review") => {
                    ForgeError::Refused(
                        "You have an unfinished review on GitHub. Submit or discard it there \
                         first."
                            .into(),
                    )
                }
                other => other,
            })?;
        self.http.wrote(&reply, "id")?;
        saved(Step::Verdict)
    }

    fn arrived(&self, review: &Outgoing) -> Result<Arrived> {
        let viewer: String = field(&self.http.host(), &self.http.get("/user")?.body, "login")?;
        let state = match review.verdict {
            Verdict::Comment => "COMMENTED",
            Verdict::Approve => "APPROVED",
            Verdict::RequestChanges => "CHANGES_REQUESTED",
        };
        let body = normal(&review_body(review));
        let comments = review_comments(review);
        // A dismissed approval or change request arrived all the same.
        let dismissed = review.verdict != Verdict::Comment;
        let reviews = format!(
            "{}/pulls/{}/reviews",
            repo_url(&review.pr.path)?,
            review.pr.number
        );
        let (all, headers) = self.all(&reviews)?;
        let since = window_start(&headers, review.started_at);
        for found in all {
            let same = found["user"]["login"] == *viewer
                && found["commit_id"] == *review.head
                && (found["state"] == state || dismissed && found["state"] == "DISMISSED")
                && normal(found["body"].as_str().unwrap_or_default()) == body
                && time(found["submitted_at"].as_str().unwrap_or_default()) >= since;
            if !same {
                continue;
            }
            let id: u64 = field(&self.http.host(), &found, "id")?;
            if said(&self.all(&format!("{reviews}/{id}/comments"))?.0) == said(&comments) {
                return Ok(Arrived {
                    published: review.drafts.iter().map(|(d, _)| d.id).collect(),
                    summary_published: true,
                    verdict: true,
                    ..Arrived::default()
                });
            }
        }
        Ok(Arrived::default())
    }

    /// There are no draft notes of ours on GitHub.
    fn withdraw(&self, _pr: &PrRef, _server_ids: &[String]) -> Result<()> {
        Ok(())
    }

    fn comment(&self, pr: &PrRef, at: Option<(&PrAnchor, &PrDetail)>, body: &str) -> Result<()> {
        let repo = repo_url(&pr.path)?;
        let (url, request) = match at {
            Some((anchor, detail)) => {
                let mut request = line_comment(anchor, body);
                request["commit_id"] = json!(detail.summary.head);
                (format!("{repo}/pulls/{}/comments", pr.number), request)
            }
            None => (
                format!("{repo}/issues/{}/comments", pr.number),
                json!({"body": body}),
            ),
        };
        let reply = self.http.send("POST", &url, Some(request), Intent::Write)?;
        self.http.wrote(&reply, "id")
    }

    fn reply(&self, _pr: &PrRef, thread: &str, body: &str) -> Result<()> {
        self.mutate(REPLY, json!({"thread": thread, "body": body}))
    }

    fn resolve(&self, _pr: &PrRef, thread: &str, resolved: bool) -> Result<()> {
        let query = if resolved { RESOLVE } else { UNRESOLVE };
        self.mutate(query, json!({"thread": thread}))
    }

    fn merge(&self, detail: &PrDetail, method: MergeMethod, delete_branch: bool) -> Result<()> {
        let pr = &detail.summary.pr;
        let method = match method {
            MergeMethod::Merge => "merge",
            MergeMethod::Squash => "squash",
            MergeMethod::Rebase => "rebase",
        };
        let url = format!("{}/pulls/{}/merge", repo_url(&pr.path)?, pr.number);
        let request = json!({"sha": detail.summary.head, "merge_method": method});
        let reply = self.http.send("PUT", &url, Some(request), Intent::Write)?;
        self.http.wrote(&reply, "merged")?;
        // It is merged: a branch that stays does not make that fail.
        if delete_branch && let Err(e) = self.delete_head_branch(pr, &detail.summary.head) {
            tracing::warn!("branch of a merged pull request not deleted: {e}");
        }
        Ok(())
    }

    fn head_ref(&self, number: u64) -> String {
        format!("refs/pull/{number}/head")
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{CiState, LineRef, MergeMethod, PrAnchor, ReviewState, Secret, Verdict};
    use serde_json::{Value, json};

    use super::*;
    use crate::forge::fake::{Asked, Host, Say};
    use crate::forge::http::Auth;

    fn node(number: u64) -> Value {
        json!({
            "number": number, "title": "Add retry", "url": "https://github.com/acme/shop/pull/12",
            "state": "OPEN", "isDraft": false, "updatedAt": "2026-12-01T10:00:00Z",
            "headRefName": "retry", "baseRefName": "main", "headRefOid": "h1", "baseRefOid": "m1",
            "author": {"login": "minh"},
            "commits": {"nodes": [{"commit": {"statusCheckRollup": {"state": "FAILURE"}}}]}
        })
    }

    fn detail() -> Value {
        let mut pr = node(12);
        pr["body"] = json!("Why");
        pr["mergeStateStatus"] = json!("BLOCKED");
        pr["viewerCanMergeAsAdmin"] = json!(false);
        pr["reviewRequests"] = json!({"nodes": [{"requestedReviewer": {"login": "lan"}}]});
        pr["latestReviews"] = json!({"nodes": [{"author": {"login": "hoa"}, "state": "APPROVED"}]});
        pr["allCommits"] = json!({"nodes": [{"commit": {
            "oid": "h1", "messageHeadline": "Add retry", "committedDate": "2026-12-01T09:00:00Z",
            "author": {"name": "Minh"}}}]});
        pr["comments"] = json!({"nodes": []});
        pr["reviews"] = json!({"nodes": []});
        pr["reviewThreads"] = json!({"pageInfo": {"hasNextPage": false, "endCursor": null}, "nodes": [{
            "id": "T1", "isResolved": false, "isOutdated": false, "path": "src/pay.rs",
            "line": 12, "startLine": 11, "diffSide": "RIGHT", "startDiffSide": "RIGHT",
            "comments": {"nodes": [{"fullDatabaseId": "4294967301", "body": "Why?", "createdAt": "2026-12-01T10:00:00Z",
                "author": {"login": "lan"}}]}}]});
        json!({"data": {"viewer": {"login": "lan"}, "repository": {
            "mergeCommitAllowed": true, "squashMergeAllowed": true, "rebaseMergeAllowed": false,
            "deleteBranchOnMerge": true, "viewerPermission": "WRITE", "pullRequest": pr}}})
    }

    fn client(answer: Value) -> (Host, GitHub) {
        let compare = json!({"merge_base_commit": {"sha": "b1"}});
        let host = Host::start(move |asked| {
            Say::Json(
                200,
                if asked.path.contains("/compare/") {
                    compare.clone()
                } else {
                    answer.clone()
                },
            )
        });
        let http = Http::new(&host.url, Auth::Bearer(Secret("t".into()))).unwrap();
        (host, GitHub::new(http))
    }

    fn pr() -> PrRef {
        PrRef {
            account_id: Ulid::from_parts(1, 1),
            path: "acme/shop".into(),
            number: 12,
        }
    }

    #[test]
    fn a_list_marks_what_needs_me_and_what_is_mine() {
        let mut mine = node(13);
        mine["author"]["login"] = json!("lan");
        let (_host, github) = client(json!({"data": {
            "viewer": {"login": "lan"},
            "repository": {"pullRequests": {"nodes": [node(12), mine], "pageInfo": {"hasNextPage": false, "endCursor": null}}},
            "asked": {"nodes": [{"number": 12}]}}}));
        let list = github.list(pr().account_id, "acme/shop").unwrap();
        assert_eq!(
            (list[0].needs_me, list[0].mine, list[0].ci),
            (true, false, CiState::Failed)
        );
        assert_eq!((list[1].needs_me, list[1].mine), (false, true));
    }

    #[test]
    fn a_detail_has_threads_reviewers_and_reasons() {
        let (_host, github) = client(detail());
        let got = github.detail(&pr()).unwrap();
        assert_eq!(
            (got.base_sha.as_str(), got.start_sha.as_str()),
            ("b1", "m1")
        );
        let anchor = got.threads[0].anchor.as_ref().unwrap();
        assert_eq!(
            (anchor.start.new, anchor.end.new, anchor.end.old),
            (Some(11), Some(12), None)
        );
        assert!(got.threads[0].comments[0].mine);
        assert_eq!(got.reviewers[0].state, ReviewState::Waiting);
        assert!(got.limits.merge.unwrap().contains("rules"));
        assert_eq!(
            got.limits.merge_methods,
            [MergeMethod::Merge, MergeMethod::Squash]
        );
        assert_eq!(
            got.limits.summary_for,
            [Verdict::Comment, Verdict::RequestChanges]
        );
        assert_eq!(got.limits.approve, None);
    }

    #[test]
    fn my_own_pr_cannot_be_approved() {
        let mut answer = detail();
        answer["data"]["repository"]["pullRequest"]["author"]["login"] = json!("lan");
        let (_host, github) = client(answer);
        let limits = github.detail(&pr()).unwrap().limits;
        assert!(limits.approve.unwrap().contains("your own"));
        assert!(limits.request_changes.is_some());
    }

    #[test]
    fn a_deleted_author_and_fork_still_load() {
        let mut answer = detail();
        let pull = &mut answer["data"]["repository"]["pullRequest"];
        pull["author"] = json!(null);
        pull["headRepository"] = json!(null);
        pull["reviewThreads"]["nodes"][0]["comments"]["nodes"][0]["author"] = json!(null);
        pull["commits"]["nodes"][0]["commit"]["statusCheckRollup"] = json!(null);
        let (_host, github) = client(answer);
        let got = github.detail(&pr()).unwrap();
        assert_eq!((got.summary.author, got.summary.ci), (None, CiState::None));
    }

    #[test]
    fn a_missing_field_is_named_and_a_graphql_error_is_shown() {
        let mut answer = detail();
        answer["data"]["repository"]["pullRequest"]
            .as_object_mut()
            .unwrap()
            .remove("headRefOid");
        let (_host, github) = client(answer);
        assert!(
            github
                .detail(&pr())
                .unwrap_err()
                .to_string()
                .contains("headRefOid")
        );
        let (_host, github) = client(
            json!({"data": null, "errors": [{"message": "Could not resolve to a Repository"}]}),
        );
        assert_eq!(
            github.detail(&pr()).unwrap_err().to_string(),
            "Could not resolve to a Repository"
        );
    }

    #[test]
    fn a_non_ascii_owner_and_name_are_encoded_apart() {
        let (host, github) = client(json!({}));
        assert!(github.can_read("đội/kho hàng").unwrap());
        assert_eq!(
            host.asked()[0].path,
            "/repos/%C4%91%E1%BB%99i/kho%20h%C3%A0ng"
        );
    }

    #[test]
    fn a_classic_token_needs_the_repo_scope() {
        for (scopes, ok) in [("read:user, repo", true), ("public_repo, gist", false)] {
            let host = Host::start(move |_| {
                Say::Head(
                    200,
                    vec![("x-oauth-scopes", scopes.into())],
                    json!({"login": "lan"}),
                )
            });
            let http = Http::new(&host.url, Auth::Bearer(Secret("t".into()))).unwrap();
            assert_eq!(GitHub::new(http).identity().is_ok(), ok, "{scopes}");
        }
    }

    #[test]
    fn a_graphql_rate_limit_is_limited() {
        let (_host, github) =
            client(json!({"data": null, "errors": [{"type": "RATE_LIMITED", "message": "slow"}]}));
        assert!(matches!(
            github.head(&pr()),
            Err(ForgeError::Limited { .. })
        ));
    }

    #[test]
    fn a_thread_without_a_line_is_outdated_and_keeps_its_path() {
        let mut answer = detail();
        answer["data"]["repository"]["pullRequest"]["reviewThreads"]["nodes"][0]["line"] =
            json!(null);
        let (_host, github) = client(answer);
        let thread = github.detail(&pr()).unwrap().threads.remove(0);
        let anchor = thread.anchor.unwrap();
        assert!(thread.outdated);
        assert_eq!(
            (anchor.new_path.as_str(), anchor.end.new, anchor.end.old),
            ("src/pay.rs", None, None)
        );
    }

    /// A page that always says there is another one, at the same place.
    fn endless(nodes: Value) -> Value {
        json!({"pageInfo": {"hasNextPage": true, "endCursor": "same"}, "nodes": nodes})
    }

    fn queries(host: &Host) -> usize {
        host.asked().iter().filter(|a| a.path == "/graphql").count()
    }

    #[test]
    fn a_list_stops_after_four_pages() {
        let (host, github) = client(json!({"data": {"viewer": {"login": "lan"},
            "repository": {"pullRequests": endless(json!([node(12)]))}, "asked": {"nodes": []}}}));
        assert_eq!(github.list(pr().account_id, "acme/shop").unwrap().len(), 4);
        assert_eq!(queries(&host), 4);
    }

    #[test]
    fn review_threads_stop_after_ten_pages() {
        let mut answer = detail();
        let threads = &mut answer["data"]["repository"]["pullRequest"]["reviewThreads"];
        *threads = endless(threads["nodes"].take());
        let (host, github) = client(answer);
        assert_eq!(github.detail(&pr()).unwrap().threads.len(), 10);
        assert_eq!(queries(&host), 10);
    }

    #[test]
    fn a_comment_id_is_the_full_database_id() {
        let (host, github) = client(detail());
        assert_eq!(
            github.detail(&pr()).unwrap().threads[0].comments[0].id,
            "4294967301"
        );
        let query = host.asked()[0].body["query"].as_str().unwrap().to_owned();
        assert!(
            query.contains("fullDatabaseId") && !query.contains(" databaseId"),
            "{query}"
        );
    }

    #[test]
    fn what_i_have_not_submitted_is_not_shown() {
        let mut answer = detail();
        let pull = &mut answer["data"]["repository"]["pullRequest"];
        let comment = |id: &str, state: &str| {
            json!({"fullDatabaseId": id, "state": state, "body": "x",
                "createdAt": "2026-12-01T10:00:00Z", "author": {"login": "lan"}})
        };
        pull["reviews"]["nodes"] = json!([{"id": "R1", "state": "PENDING", "body": "not sent",
            "createdAt": "2026-12-01T10:00:00Z", "author": {"login": "lan"}}]);
        pull["latestReviews"]["nodes"] = json!([{"author": {"login": "lan"}, "state": "PENDING"}]);
        let thread = pull["reviewThreads"]["nodes"][0].clone();
        let mut answered = thread.clone();
        answered["comments"]["nodes"] = json!([comment("1", "SUBMITTED"), comment("2", "PENDING")]);
        let mut unsent = thread;
        unsent["id"] = json!("T2");
        unsent["comments"]["nodes"] = json!([comment("3", "PENDING")]);
        pull["reviewThreads"]["nodes"] = json!([answered, unsent]);
        let (host, github) = client(answer);
        let got = github.detail(&pr()).unwrap();
        assert_eq!(got.threads.len(), 1, "{:?}", got.threads);
        assert_eq!(got.threads[0].comments.len(), 1);
        assert_eq!(got.summary.open_threads, Some(1));
        assert_eq!(got.reviewers.len(), 1);
        let query = host.asked()[0].body["query"].as_str().unwrap().to_owned();
        assert!(
            query.contains("reviews(last: 100) { nodes { id state "),
            "{query}"
        );
        assert!(query.contains("fullDatabaseId state "), "{query}");
    }

    #[test]
    fn a_detail_needs_me_when_the_search_of_the_list_says_so() {
        for (found, wanted) in [
            (json!([{"number": 12}]), true),
            (json!([{"number": 7}]), false),
        ] {
            let mut answer = detail();
            // Asked through a team: the viewer's login is not among the requests.
            answer["data"]["repository"]["pullRequest"]["reviewRequests"] =
                json!({"nodes": [{"requestedReviewer": {"name": "core"}}]});
            answer["data"]["asked"] = json!({"nodes": found});
            let (host, github) = client(answer);
            assert_eq!(github.detail(&pr()).unwrap().summary.needs_me, wanted);
            assert_eq!(
                host.asked()[0].body["variables"]["asked"],
                "repo:acme/shop is:open is:pr draft:false review-requested:@me"
            );
        }
    }

    fn answering(say: impl Fn(&Asked) -> Say + Send + 'static) -> (Host, GitHub) {
        let host = Host::start(say);
        let http = Http::new(&host.url, Auth::Bearer(Secret("t".into()))).unwrap();
        (host, GitHub::new(http))
    }

    type Write = Box<dyn Fn(&GitHub, &PrDetail) -> crate::forge::Result<()>>;

    fn boxed(write: impl Fn(&GitHub, &PrDetail) -> crate::forge::Result<()> + 'static) -> Write {
        Box::new(write)
    }

    fn line_12() -> PrAnchor {
        let line = |new| LineRef {
            old: None,
            new: Some(new),
        };
        PrAnchor {
            old_path: "src/pay.rs".into(),
            new_path: "src/pay.rs".into(),
            start: line(11),
            end: line(12),
            start_at: None,
            end_at: None,
        }
    }

    #[test]
    fn each_write_is_one_request_also_when_its_answer_is_lost() {
        let (_host, github) = client(detail());
        let loaded = github.detail(&pr()).unwrap();
        let repo = "/repos/acme/shop";
        // A path, or the mutation of a GraphQL request.
        let writes: Vec<(Write, &str, String, Value)> = vec![
            (
                boxed(|g, d| g.comment(&pr(), Some((&line_12(), d)), "a")),
                "POST",
                format!("{repo}/pulls/12/comments"),
                json!({"commit_id": "h1", "path": "src/pay.rs", "line": 12, "side": "RIGHT",
                    "start_line": 11, "start_side": "RIGHT", "body": "a"}),
            ),
            (
                boxed(|g, _| g.comment(&pr(), None, "b")),
                "POST",
                format!("{repo}/issues/12/comments"),
                json!({"body": "b"}),
            ),
            (
                boxed(|g, _| g.reply(&pr(), "T1", "c")),
                "POST",
                "addPullRequestReviewThreadReply(input:".into(),
                json!({"thread": "T1", "body": "c"}),
            ),
            (
                boxed(|g, _| g.resolve(&pr(), "T1", true)),
                "POST",
                " resolveReviewThread(input:".into(),
                json!({"thread": "T1"}),
            ),
            (
                boxed(|g, _| g.resolve(&pr(), "T1", false)),
                "POST",
                "unresolveReviewThread(input:".into(),
                json!({"thread": "T1"}),
            ),
            (
                boxed(|g, d| g.merge(d, MergeMethod::Rebase, false)),
                "PUT",
                format!("{repo}/pulls/12/merge"),
                json!({"sha": "h1", "merge_method": "rebase"}),
            ),
        ];
        for (write, method, path, body) in writes {
            let (host, github) =
                answering(|_| Say::Json(200, json!({"id": 1, "data": {}, "merged": true})));
            write(&github, &loaded).unwrap();
            let asked = host.asked();
            assert_eq!(asked.len(), 1, "{path}");
            assert_eq!(asked[0].method, method, "{path}");
            if path.starts_with('/') {
                assert_eq!((&asked[0].path, &asked[0].body), (&path, &body));
            } else {
                let query = asked[0].body["query"].as_str().unwrap();
                assert!(query.contains(&path), "{query}");
                assert_eq!(asked[0].path, "/graphql");
                assert_eq!(asked[0].body["variables"], body);
            }
            // The last one: a 200 that is not the host's, as of a proxy page.
            let lost: [fn() -> Say; 3] = [
                || Say::Cut(json!(null)),
                || Say::Json(502, json!({})),
                || Say::Json(200, json!("<html>")),
            ];
            for say in lost {
                let (host, github) = answering(move |_| say());
                let lost = write(&github, &loaded);
                assert!(matches!(lost, Err(ForgeError::Lost(_))), "{path}");
                assert_eq!(host.asked().len(), 1, "{path}");
            }
        }
    }

    #[test]
    fn a_refused_mutation_says_why() {
        let (_host, github) = answering(|_| {
            let errors = json!([{"message": "Thread is locked"}]);
            Say::Json(200, json!({"data": null, "errors": errors}))
        });
        let refused = github.reply(&pr(), "T1", "c").unwrap_err();
        assert_eq!(refused.to_string(), "Thread is locked");
    }

    fn loaded() -> PrDetail {
        let (_host, github) = client(detail());
        github.detail(&pr()).unwrap()
    }

    /// The requests of a merge that also deletes the branch, with `change` made to what the
    /// repository says about the pull request; `delete` answers the deletion.
    fn merged(change: impl FnOnce(&mut Value), delete: u16) -> Vec<Asked> {
        let mut repo = json!({"defaultBranchRef": {"name": "main"}, "pullRequest": {
            "headRefName": "feat/đ#1", "baseRefName": "release",
            "headRepository": {"nameWithOwner": "Acme/Shop"},
            "headRef": {"target": {"oid": "h1"}}}});
        change(&mut repo);
        let (host, github) = answering(move |asked| match asked.method.as_str() {
            "DELETE" => Say::Json(delete, json!({})),
            "POST" => Say::Json(200, json!({"data": {"repository": repo}})),
            _ => Say::Json(200, json!({"merged": true})),
        });
        github.merge(&loaded(), MergeMethod::Merge, true).unwrap();
        host.asked()
    }

    #[test]
    fn the_branch_of_a_merge_is_deleted_only_in_this_repository() {
        let deleted = |asked: Vec<Asked>| {
            assert_eq!(asked[0].method, "PUT");
            (asked.into_iter())
                .filter(|a| a.method == "DELETE")
                .map(|a| a.path)
                .collect::<Vec<_>>()
        };
        let path = "/repos/acme/shop/git/refs/heads/feat/%C4%91%231";
        assert_eq!(deleted(merged(|_| {}, 204)), [path]);
        // The merge stands when the deletion fails.
        assert_eq!(deleted(merged(|_| {}, 422)), [path]);
        for (key, value) in [
            ("headRepository", json!({"nameWithOwner": "minh/shop"})),
            ("headRepository", json!(null)),
            ("headRefName", json!("main")),
            ("headRefName", json!("release")),
            // A commit was pushed after the merged one; the branch is gone already.
            ("headRef", json!({"target": {"oid": "h2"}})),
            ("headRef", json!(null)),
        ] {
            let kept = merged(|repo| repo["pullRequest"][key] = value.clone(), 204);
            assert_eq!(deleted(kept), Vec::<String>::new(), "{key} {value}");
        }
        let unknown = merged(|repo| repo["defaultBranchRef"] = json!(null), 204);
        assert_eq!(deleted(unknown), Vec::<String>::new());
    }

    #[test]
    fn a_lost_merge_deletes_nothing() {
        let (host, github) = answering(|_| Say::Cut(json!(null)));
        let lost = github.merge(&loaded(), MergeMethod::Merge, true);
        assert!(matches!(lost, Err(ForgeError::Lost(_))));
        assert_eq!(host.asked().len(), 1);
    }
}
