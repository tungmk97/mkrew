//! GitHub over REST and GraphQL. github.com is `https://api.github.com` for both.

use mkrew_protocol::{
    CiJob, CiState, LineRef, MergeMethod, PrAnchor, PrComment, PrCommit, PrDetail, PrLimits, PrRef,
    PrReviewer, PrState, PrSummary, PrThread, ReviewState, Verdict,
};
use serde_json::{Value, json};
use ulid::Ulid;

use super::http::{Http, Intent, encode, reason, spent};
use super::{
    Arrived, Forge, ForgeError, Identity, Outgoing, Result, Step, field, time, unreadable,
};

const SUMMARY: &str = "fragment S on PullRequest { number title url state isDraft updatedAt \
  headRefName baseRefName headRefOid baseRefOid author { login } \
  commits(last: 1) { nodes { commit { statusCheckRollup { state } } } } }";

const LIST: &str = "query($owner: String!, $name: String!, $asked: String!, $after: String) { \
  viewer { login } \
  repository(owner: $owner, name: $name) { pullRequests(states: OPEN, first: 50, after: $after, \
    orderBy: {field: UPDATED_AT, direction: DESC}) { nodes { ...S } pageInfo { hasNextPage endCursor } } } \
  asked: search(type: ISSUE, first: 100, query: $asked) { nodes { ... on PullRequest { number } } } }";

const DETAIL: &str = "query($owner: String!, $name: String!, $number: Int!, $after: String) { \
  viewer { login } \
  repository(owner: $owner, name: $name) { mergeCommitAllowed squashMergeAllowed rebaseMergeAllowed \
    deleteBranchOnMerge viewerPermission pullRequest(number: $number) { ...S body mergeStateStatus \
      reviewRequests(first: 50) { nodes { requestedReviewer { ... on User { login } ... on Team { name } } } } \
      latestReviews(first: 50) { nodes { author { login } state } } \
      allCommits: commits(first: 100) { nodes { commit { oid messageHeadline committedDate author { name } } } } \
      checks: commits(last: 1) { nodes { commit { statusCheckRollup { contexts(first: 100) { nodes { \
        ... on CheckRun { name status conclusion detailsUrl } ... on StatusContext { context state targetUrl } } } } } } } \
      comments(last: 100) { nodes { id body createdAt author { login } } } \
      reviews(last: 100) { nodes { id body createdAt author { login } } } \
      reviewThreads(first: 100, after: $after) { pageInfo { hasNextPage endCursor } nodes { \
        id isResolved isOutdated path line startLine diffSide startDiffSide \
        comments(first: 100) { nodes { databaseId body createdAt author { login } } } } } } } }";

const HEAD: &str = "query($owner: String!, $name: String!, $number: Int!) { \
  repository(owner: $owner, name: $name) { pullRequest(number: $number) { headRefOid } } }";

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

    /// `value[path]`, borrowed, when it is a list.
    fn nodes<'a>(&self, value: &'a Value, path: &str) -> Result<&'a [Value]> {
        path.split('.')
            .fold(value, |v, key| &v[key])
            .as_array()
            .map(Vec::as_slice)
            .ok_or_else(|| unreadable(&self.http.host(), path))
    }

    /// The cursor of the next page of `connection`.
    fn next_page(&self, connection: &Value) -> Result<Option<String>> {
        let host = self.http.host();
        if !field::<bool>(&host, connection, "pageInfo.hasNextPage")? {
            return Ok(None);
        }
        field(&host, connection, "pageInfo.endCursor").map(Some)
    }

    fn summary(
        &self,
        node: &Value,
        account: Ulid,
        path: &str,
        viewer: &str,
        needs_me: bool,
    ) -> Result<PrSummary> {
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
            needs_me,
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
        let comments = self
            .nodes(node, "comments.nodes")?
            .iter()
            .map(|c| {
                let id: u64 = field(&host, c, "databaseId")?;
                self.comment_of(c, id.to_string(), viewer)
            })
            .collect::<Result<_>>()?;
        Ok(PrThread {
            id: field(&host, node, "id")?,
            anchor: Some(PrAnchor {
                old_path: path.clone(),
                new_path: path,
                start,
                end,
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
            for node in self.nodes(pull, path)? {
                if node["body"].as_str() == Some("") {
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
        let mut reviewers = Vec::new();
        for node in self.nodes(pull, "reviewRequests.nodes")? {
            let asked = &node["requestedReviewer"];
            // A team has a name; one the token may not see is null.
            if let Some(login) = asked["login"].as_str().or_else(|| asked["name"].as_str()) {
                reviewers.push(PrReviewer {
                    login: login.into(),
                    state: ReviewState::Waiting,
                });
            }
        }
        for node in self.nodes(pull, "latestReviews.nodes")? {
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
        self.nodes(pull, "allCommits.nodes")?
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

/// `owner/name`, split at the first `/`.
fn split(path: &str) -> Result<(&str, &str)> {
    path.split_once('/')
        .ok_or_else(|| ForgeError::Refused(format!("{path} is not a repository of GitHub")))
}

fn repo_url(path: &str) -> Result<String> {
    let (owner, name) = split(path)?;
    Ok(format!("/repos/{}/{}", encode(owner), encode(name)))
}

fn later() -> ForgeError {
    ForgeError::Refused("not available yet".into())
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
        // GitHub drops the request once the user reviews, so this is "not reviewed since".
        let asked = format!("repo:{path} is:open is:pr draft:false review-requested:@me");
        let mut prs = Vec::new();
        let mut after = None;
        loop {
            let variables = json!({"owner": owner, "name": name, "asked": asked, "after": after});
            let body = self.query(format!("{LIST} {SUMMARY}"), variables, "pullRequests")?;
            let data = &body["data"];
            let viewer: String = field(&host, data, "viewer.login")?;
            let connection = &data["repository"]["pullRequests"];
            let wanted = &data["asked"]["nodes"];
            for node in self.nodes(connection, "nodes")? {
                let needs_me = wanted
                    .as_array()
                    .is_some_and(|all| all.iter().any(|a| a["number"] == node["number"]));
                prs.push(self.summary(node, account, path, &viewer, needs_me)?);
            }
            after = self.next_page(connection)?;
            if after.is_none() {
                return Ok(prs);
            }
        }
    }

    fn detail(&self, pr: &PrRef) -> Result<PrDetail> {
        let (owner, name) = split(&pr.path)?;
        let host = self.http.host();
        let page = |after: Option<String>| {
            let variables =
                json!({"owner": owner, "name": name, "number": pr.number, "after": after});
            self.query(format!("{DETAIL} {SUMMARY}"), variables, "pullRequest")
        };
        let body = page(None)?;
        let data = &body["data"];
        let viewer: String = field(&host, data, "viewer.login")?;
        let repo = &data["repository"];
        let pull = &repo["pullRequest"];

        let reviewers = self.reviewers(pull)?;
        let needs_me = pull["isDraft"] == false
            && reviewers
                .iter()
                .any(|r| r.state == ReviewState::Waiting && r.login == viewer);
        let mut summary = self.summary(pull, pr.account_id, &pr.path, &viewer, needs_me)?;
        let start_sha: String = field(&host, pull, "baseRefOid")?;

        let mut threads = Vec::new();
        self.general(pull, &viewer, &mut threads)?;
        let mut connection = &pull["reviewThreads"];
        let mut more;
        loop {
            for node in self.nodes(connection, "nodes")? {
                threads.push(self.thread(node, &viewer)?);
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

    fn send(&self, _review: &Outgoing, _saved: &mut dyn FnMut(Step) -> Result<()>) -> Result<()> {
        Err(later())
    }

    fn arrived(&self, _review: &Outgoing) -> Result<Arrived> {
        Err(later())
    }

    fn withdraw(&self, _pr: &PrRef, _server_ids: &[String]) -> Result<()> {
        Err(later())
    }

    fn comment(&self, _pr: &PrRef, _at: Option<(&PrAnchor, &PrDetail)>, _body: &str) -> Result<()> {
        Err(later())
    }

    fn reply(&self, _pr: &PrRef, _thread: &str, _body: &str) -> Result<()> {
        Err(later())
    }

    fn resolve(&self, _pr: &PrRef, _thread: &str, _resolved: bool) -> Result<()> {
        Err(later())
    }

    fn merge(
        &self,
        _pr: &PrRef,
        _head: &str,
        _method: MergeMethod,
        _delete_branch: bool,
    ) -> Result<()> {
        Err(later())
    }

    fn head_ref(&self, number: u64) -> String {
        format!("refs/pull/{number}/head")
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{CiState, MergeMethod, ReviewState, Secret, Verdict};
    use serde_json::{Value, json};

    use super::*;
    use crate::forge::fake::{Host, Say};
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
            "comments": {"nodes": [{"databaseId": 5, "body": "Why?", "createdAt": "2026-12-01T10:00:00Z",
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
}
