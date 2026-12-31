//! `forge.*` against a scripted GitLab on loopback; secrets are in memory.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use mkrew_protocol::{
    AccountState, DiffSide, Event, FileDiff, ForgeAccount, ForgeChangedEvent, ForgeCheckoutParams,
    ForgeCommentParams, ForgeConnectParams, ForgeDiffTarget, ForgeDraftRemoveParams,
    ForgeDraftSaveParams, ForgeFileParams, ForgeKind, ForgeLinkParams, ForgeListParams,
    ForgeMergeParams, ForgePrParams, ForgeRemoveParams, ForgeReplyParams, ForgeRepo,
    ForgeResolveParams, ForgeReviewSetParams, ForgeSetViewedParams, ForgeSubmitParams,
    ForgeViewingParams, LineRef, MergeMethod, PrAnchor, PrDetail, PrDraft, PrFiles, PrList, PrRef,
    PrReview, RepoRef, Secret, SendState, TokenSource, Verdict,
};

use super::*;

#[allow(dead_code, reason = "shared with the unit tests, which use more of it")]
#[path = "../../src/forge/fake.rs"]
mod fake;

const MRS: &str = "/api/v4/projects/acme%2Fshop/merge_requests";

fn mr(iid: u64) -> Value {
    json!({
        "iid": iid, "title": "Add retry", "web_url": "u", "state": "opened", "draft": false,
        "updated_at": "2026-12-01T10:00:00.000Z", "source_branch": "retry",
        "target_branch": "main", "sha": "h1", "author": {"username": "minh"}, "description": "Why",
        "diff_refs": {"base_sha": "b1", "start_sha": "s1", "head_sha": "h1"},
        "detailed_merge_status": "not_approved", "user": {"can_merge": true},
    })
}

/// `acme/shop` with the open merge requests 12 (asks `lan`) and 13.
fn gitlab(asked: &fake::Asked) -> fake::Say {
    let path = asked.path.split('?').next().unwrap();
    let one = format!("{MRS}/12");
    let body = match path {
        "/api/v4/user" => json!({"username": "lan"}),
        "/api/v4/version" => json!({"version": "17.1.0"}),
        "/api/v4/personal_access_tokens/self" => json!({"scopes": ["api"]}),
        "/api/v4/projects/acme%2Fshop" => json!({"merge_method": "ff"}),
        p if p == MRS && asked.path.contains("reviewer_username=lan") => json!([mr(12)]),
        p if p == MRS => json!([mr(12), mr(13)]),
        p if p == one => mr(12),
        p if p == format!("{one}/discussions") => json!([]),
        p if p == format!("{one}/approvals") => json!({}),
        p if p == format!("{one}/reviewers") => {
            json!([{"user": {"username": "lan"}, "state": "unreviewed"}])
        }
        p if p == format!("{one}/commits") => json!([]),
        _ => return fake::Say::Json(404, json!({})),
    };
    fake::Say::Json(200, body)
}

fn params(kind: ForgeKind, url: &str, token: Option<&str>, gh: Option<&str>) -> Request {
    Request::ForgeConnect(ForgeConnectParams {
        kind,
        base_url: url.into(),
        token: token.map(|t| Secret(t.into())),
        gh_login: gh.map(Into::into),
    })
}

fn connect(client: &mut Client, url: &str) -> ForgeAccount {
    let request = params(ForgeKind::Gitlab, url, Some("tok-secret-9"), None);
    client.call(request).into_result().unwrap()
}

/// No git of these tests, the daemon's included, reads the developer's config.
fn git_env(env: &Env) -> [(&'static str, PathBuf); 2] {
    [
        ("GIT_CONFIG_NOSYSTEM", "1".into()),
        ("GIT_CONFIG_GLOBAL", env.dir.path().join("empty.gitconfig")),
    ]
}

fn start_with(env: &Env, more: &[(&str, &Path)]) -> (Daemon, Client) {
    let isolated = git_env(env);
    let mut vars: Vec<(&str, &Path)> = isolated.iter().map(|(k, v)| (*k, v.as_path())).collect();
    vars.extend_from_slice(more);
    env.start_with(&vars)
}

fn start(env: &Env) -> (Daemon, Client) {
    start_with(env, &[])
}

fn git_alone(env: &Env, dir: &Path, args: &[&str]) {
    let done = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .envs(git_env(env))
        .status()
        .unwrap();
    assert!(done.success(), "git {args:?}");
}

/// A repository whose `origin` is `acme/shop` on the fake host.
fn repo_on(env: &Env, url: &str) -> PathBuf {
    let repo = env.repo();
    git_alone(env, &repo, &["init", "-q", "-b", "main"]);
    let origin = format!("{url}/acme/shop.git");
    git_alone(env, &repo, &["remote", "add", "origin", &origin]);
    repo
}

fn list(client: &mut Client, refresh: bool) -> Vec<PrList> {
    let request = Request::ForgeList(ForgeListParams {
        project_id: None,
        refresh,
    });
    client.call(request).into_result().unwrap()
}

fn accounts(client: &mut Client) -> Vec<ForgeAccount> {
    client.call(Request::ForgeAccounts).into_result().unwrap()
}

fn draft() -> PrDraft {
    PrDraft {
        id: Ulid::new(),
        author: "user".into(),
        body: "x".into(),
        finished: true,
        anchor: None,
        quote: String::new(),
        head: "h1".into(),
        diff_hash: None,
        outdated: false,
    }
}

fn save(client: &mut Client, pr: &PrRef, draft: PrDraft) -> Outcome {
    client.call(Request::ForgeDraftSave(ForgeDraftSaveParams {
        pr: pr.clone(),
        draft,
    }))
}

fn pr_12(account: &ForgeAccount) -> PrRef {
    PrRef {
        account_id: account.id,
        path: "acme/shop".into(),
        number: 12,
    }
}

#[test]
fn connecting_a_host_shows_the_prs_of_its_workspaces() {
    let env = Env::new();
    let host = fake::Host::start(gitlab);
    let (_daemon, mut client) = start(&env);
    client.add_project(&repo_on(&env, &host.url));
    assert_eq!(list(&mut client, true), []);
    let account = connect(&mut client, &host.url);
    assert_eq!(
        (account.login.as_str(), account.version.as_deref()),
        ("lan", Some("17.1.0"))
    );
    assert_eq!(account.source, TokenSource::Keyring);
    let lists = list(&mut client, true);
    assert_eq!(
        (lists.len(), lists[0].prs.len(), lists[0].path.as_str()),
        (1, 2, "acme/shop")
    );
    // Fresh data is not asked for again.
    let before = host.asked().len();
    list(&mut client, true);
    assert_eq!(host.asked().len(), before);
    // Signing in again keeps the account.
    assert_eq!(connect(&mut client, &host.url).id, account.id);
    assert_eq!(accounts(&mut client).len(), 1);
    // The token is in no answer and no log.
    let log = std::fs::read_dir(env.data_dir().join("logs"))
        .unwrap()
        .map(|f| std::fs::read_to_string(f.unwrap().path()).unwrap())
        .collect::<String>();
    assert!(!log.is_empty());
    assert!(!log.contains("tok-secret-9"));
}

#[test]
fn a_wrong_token_stores_nothing() {
    let env = Env::new();
    let host = fake::Host::start(|_| fake::Say::Json(401, json!({})));
    let (_daemon, mut client) = start(&env);
    let outcome = client.call(params(ForgeKind::Gitlab, &host.url, Some("x"), None));
    let Outcome::Error(refused) = outcome else {
        panic!("{outcome:?}");
    };
    assert_eq!(refused.code, ErrorCode::InvalidState);
    assert_eq!(refused.message, "127.0.0.1 did not accept this token.");
    assert_eq!(accounts(&mut client), []);
}

#[test]
fn a_sign_in_is_exactly_one_of_a_token_and_a_gh_login() {
    let env = Env::new();
    let host = fake::Host::start(gitlab);
    let (_daemon, mut client) = start(&env);
    let refused = [
        params(ForgeKind::Gitlab, &host.url, Some("t"), Some("lan")),
        params(ForgeKind::Gitlab, &host.url, None, None),
        params(ForgeKind::Gitlab, &host.url, Some(""), None),
        // The token of gh belongs to github.com and goes nowhere else.
        params(ForgeKind::Github, &host.url, None, Some("lan")),
        params(ForgeKind::Gitlab, "https://github.com", None, Some("lan")),
        params(ForgeKind::Github, "https://github.com", None, Some("-x")),
        params(ForgeKind::Gitlab, "http://git.example.com", Some("t"), None),
    ];
    for request in refused {
        assert_eq!(error_code(client.call(request)), ErrorCode::InvalidRequest);
    }
    assert_eq!(host.asked().len(), 0);
}

#[test]
fn an_unreachable_host_keeps_its_last_list() {
    let env = Env::new();
    let up = Arc::new(AtomicBool::new(true));
    let switch = Arc::clone(&up);
    let host = fake::Host::start(move |asked| {
        if switch.load(Ordering::SeqCst) {
            gitlab(asked)
        } else {
            fake::Say::Cut(Value::Null)
        }
    });
    let (_daemon, mut client) = start_with(&env, &[("MKREW_FORGE_FRESH_MS", Path::new("0"))]);
    client.add_project(&repo_on(&env, &host.url));
    connect(&mut client, &host.url);
    let good = list(&mut client, true);
    up.store(false, Ordering::SeqCst);
    assert_eq!(list(&mut client, true), good);
    assert_eq!(accounts(&mut client)[0].state, AccountState::Offline);
    up.store(true, Ordering::SeqCst);
    list(&mut client, true);
    assert_eq!(accounts(&mut client)[0].state, AccountState::Ok);
}

#[test]
fn a_choice_asks_no_host_of_another_repository() {
    let env = Env::new();
    let host = fake::Host::start(gitlab);
    // It takes the sign-in and then answers nothing about a repository.
    let failing = fake::Host::start(|asked| {
        if asked.path.starts_with("/api/v4/projects/") {
            fake::Say::Json(500, json!({}))
        } else {
            gitlab(asked)
        }
    });
    let failing_url = failing.url.replace("127.0.0.1", "localhost");
    let (_daemon, mut client) = start(&env);
    let repo = repo_on(&env, &host.url);
    let child = repo.join("lib");
    std::fs::create_dir(&child).unwrap();
    git_alone(&env, &child, &["init", "-q", "-b", "main"]);
    let origin = format!("{failing_url}/acme/lib.git");
    git_alone(&env, &child, &["remote", "add", "origin", &origin]);
    let project = client.add_project(&repo);
    connect(&mut client, &host.url);
    connect(&mut client, &failing_url);

    let before = failing.asked().len();
    let request = Request::ForgeLink(ForgeLinkParams {
        at: RepoRef {
            project_id: project.id,
            repo: String::new(),
        },
        remote: Some("origin".into()),
        account_id: None,
    });
    let linked: ForgeRepo = client.call(request).into_result().unwrap();
    assert!(linked.account_id.is_some());
    assert_eq!(failing.asked().len(), before);
}

#[test]
fn a_choice_asks_its_host_only_once() {
    let env = Env::new();
    // It takes the sign-in; a question about a repository fails, so no answer is kept.
    let host = fake::Host::start(|asked| {
        if asked.path.starts_with("/api/v4/projects/") {
            fake::Say::Json(500, json!({}))
        } else {
            gitlab(asked)
        }
    });
    let (_daemon, mut client) = start(&env);
    let project = client.add_project(&repo_on(&env, &host.url));
    connect(&mut client, &host.url);

    let before = host.asked().len();
    let request = Request::ForgeLink(ForgeLinkParams {
        at: RepoRef {
            project_id: project.id,
            repo: String::new(),
        },
        remote: Some("origin".into()),
        account_id: None,
    });
    let _: ForgeRepo = client.call(request).into_result().unwrap();
    assert_eq!(host.asked().len() - before, 1);
}

#[test]
fn a_repository_shows_its_remote_and_account_and_takes_a_choice() {
    let env = Env::new();
    let host = fake::Host::start(gitlab);
    let (_daemon, mut client) = start(&env);
    let repo = repo_on(&env, &host.url);
    let other = "https://else.invalid/a/b.git";
    git_alone(&env, &repo, &["remote", "add", "upstream", other]);
    let project = client.add_project(&repo);
    let account = connect(&mut client, &host.url);
    let repos = |client: &mut Client| -> Vec<ForgeRepo> {
        let request = Request::ForgeRepos(ProjectRef {
            project_id: project.id,
        });
        client.call(request).into_result().unwrap()
    };
    // `upstream` is on a host without an account, so `origin` is picked.
    let found = repos(&mut client);
    assert_eq!(found[0].remotes.len(), 2);
    assert_eq!(found[0].remote.as_deref(), Some("origin"));
    assert_eq!(found[0].accounts, [account.id]);
    assert_eq!(found[0].account_id, Some(account.id));

    let at = RepoRef {
        project_id: project.id,
        repo: String::new(),
    };
    let link = |remote: Option<&str>, at: RepoRef| {
        Request::ForgeLink(ForgeLinkParams {
            at,
            remote: remote.map(Into::into),
            account_id: None,
        })
    };
    let chosen: ForgeRepo = client
        .call(link(Some("upstream"), at.clone()))
        .into_result()
        .unwrap();
    assert_eq!(chosen.remote.as_deref(), Some("upstream"));
    assert_eq!((chosen.accounts.len(), chosen.account_id), (0, None));
    assert_eq!(repos(&mut client), [chosen]);
    assert_eq!(list(&mut client, true), []);
    let unknown = Request::ForgeLink(ForgeLinkParams {
        at: at.clone(),
        remote: None,
        account_id: Some(Ulid::new()),
    });
    assert_eq!(error_code(client.call(unknown)), ErrorCode::NotFound);
    let outside = RepoRef {
        repo: "..".into(),
        ..at
    };
    assert_eq!(
        error_code(client.call(link(None, outside))),
        ErrorCode::NotFound
    );
}

#[test]
fn a_pr_is_loaded_once_and_kept() {
    let env = Env::new();
    let host = fake::Host::start(gitlab);
    let (_daemon, mut client) = start(&env);
    let account = connect(&mut client, &host.url);
    let load = |client: &mut Client, refresh| -> PrDetail {
        let request = Request::ForgePr(ForgePrParams {
            pr: pr_12(&account),
            refresh,
        });
        client.call(request).into_result().unwrap()
    };
    let detail = load(&mut client, false);
    assert_eq!(detail.description, "Why");
    let before = host.asked().len();
    assert_eq!(load(&mut client, true), detail);
    assert_eq!(host.asked().len(), before);
}

#[test]
fn a_draft_is_kept_within_its_limits() {
    let env = Env::new();
    let host = fake::Host::start(gitlab);
    let (_daemon, mut client) = start(&env);
    let pr = pr_12(&connect(&mut client, &host.url));
    let long = PrDraft {
        body: "x".repeat(60_001),
        ..draft()
    };
    let line = |side| match side {
        DiffSide::Old => LineRef {
            old: Some(1),
            new: None,
        },
        DiffSide::New => LineRef {
            old: None,
            new: Some(1),
        },
    };
    let across = PrDraft {
        anchor: Some(PrAnchor {
            old_path: "a".into(),
            new_path: "a".into(),
            start: line(DiffSide::Old),
            end: line(DiffSide::New),
            start_at: None,
            end_at: None,
        }),
        ..draft()
    };
    for refused in [long, across] {
        assert_eq!(
            error_code(save(&mut client, &pr, refused)),
            ErrorCode::InvalidRequest
        );
    }
    let kept = PrDraft {
        body: "é".repeat(60_000),
        ..draft()
    };
    let saved: PrDraft = save(&mut client, &pr, kept.clone()).into_result().unwrap();
    assert_eq!(saved, kept);
    let review: PrReview = client.call(Request::ForgeReview(pr)).into_result().unwrap();
    assert_eq!(review.drafts, [kept]);
}

#[test]
fn a_send_cut_off_by_a_stop_is_unknown_at_the_next_start() {
    let env = Env::new();
    let account = ForgeAccount {
        id: Ulid::new(),
        kind: ForgeKind::Gitlab,
        base_url: "https://git.example.invalid".into(),
        login: "lan".into(),
        version: None,
        source: TokenSource::Keyring,
        created_at: 1,
        state: AccountState::Ok,
        message: None,
        synced_at: None,
    };
    let pr = pr_12(&account);
    std::fs::create_dir_all(env.data_dir()).unwrap();
    {
        let store = Store::open(&env.data_dir().join("mkrew.db")).unwrap();
        store.add_forge_account(&account).unwrap();
        store.set_pr_review(&pr, "s", Verdict::Comment).unwrap();
        store.begin_send(&pr, "h1", "b1", "s1", 1).unwrap();
    }
    let (_daemon, mut client) = start(&env);
    let review: PrReview = client.call(Request::ForgeReview(pr)).into_result().unwrap();
    assert_eq!(review.state, SendState::Unknown);
}

#[test]
fn removing_an_account_names_its_drafts_first() {
    let env = Env::new();
    let host = fake::Host::start(gitlab);
    let (_daemon, mut client) = start(&env);
    client.add_project(&repo_on(&env, &host.url));
    let account = connect(&mut client, &host.url);
    let _: PrDraft = save(&mut client, &pr_12(&account), draft())
        .into_result()
        .unwrap();
    let remove = |confirm| {
        Request::ForgeRemove(ForgeRemoveParams {
            account_id: account.id,
            confirm,
        })
    };
    let Outcome::Error(refused) = client.call(remove(false)) else {
        panic!("removed without asking")
    };
    assert_eq!(refused.code, ErrorCode::InvalidState);
    assert!(
        refused.message.contains("1 unsent comment"),
        "{}",
        refused.message
    );
    let _: () = client.call(remove(true)).into_result().unwrap();
    assert_eq!(accounts(&mut client), []);
    assert_eq!(list(&mut client, true), []);
}

#[test]
fn saves_sent_without_waiting_are_applied_in_order() {
    let env = Env::new();
    let host = fake::Host::start(gitlab);
    let (_daemon, mut client) = start(&env);
    let pr = pr_12(&connect(&mut client, &host.url));
    let (kept, gone) = (draft(), draft());
    let save = |draft: &PrDraft, body: String| {
        Request::ForgeDraftSave(ForgeDraftSaveParams {
            pr: pr.clone(),
            draft: PrDraft {
                body,
                ..draft.clone()
            },
        })
    };
    client.send(save(&gone, "x".into()));
    // Fewer requests than the daemon queues replies (256): none is read before all are sent.
    for i in 0..100 {
        client.send(save(&kept, i.to_string()));
        client.send(Request::ForgeReviewSet(ForgeReviewSetParams {
            pr: pr.clone(),
            summary: i.to_string(),
            verdict: Verdict::Comment,
        }));
    }
    client.send(Request::ForgeDraftRemove(ForgeDraftRemoveParams {
        pr: pr.clone(),
        id: gone.id,
    }));
    let last = client.send(Request::ForgeReview(pr.clone()));
    let review: PrReview = loop {
        let (id, outcome) = client.response();
        if id == last {
            break outcome.into_result().unwrap();
        }
    };
    let bodies: Vec<_> = review.drafts.iter().map(|d| d.body.as_str()).collect();
    assert_eq!((bodies, review.summary.as_str()), (vec!["99"], "99"));
}

#[test]
fn removing_an_account_counts_an_unsent_summary() {
    let env = Env::new();
    let host = fake::Host::start(gitlab);
    let (_daemon, mut client) = start(&env);
    let account = connect(&mut client, &host.url);
    let set = Request::ForgeReviewSet(ForgeReviewSetParams {
        pr: pr_12(&account),
        summary: "Looks good".into(),
        verdict: Verdict::Comment,
    });
    let _: () = client.call(set).into_result().unwrap();
    let outcome = client.call(Request::ForgeRemove(ForgeRemoveParams {
        account_id: account.id,
        confirm: false,
    }));
    assert_eq!(error_code(outcome), ErrorCode::InvalidState);
}

/// Commits `same.txt` and `changed.txt` on a detached head and goes back to `main`: the base,
/// the first head, and a second one with two lines above "target line".
fn pr_commits(env: &Env, repo: &Path) -> (String, String, String) {
    let commit = |name: &str| {
        git_alone(env, repo, &["add", "."]);
        let user = ["-c", "user.name=t", "-c", "user.email=t@t"];
        let args = [
            &user[..],
            &["-c", "commit.gpgsign=false", "commit", "-q", "-m", name],
        ];
        git_alone(env, repo, &args.concat());
        let out = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["rev-parse", "HEAD"])
            .envs(git_env(env))
            .output()
            .unwrap();
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    let write = |name: &str, text: &str| std::fs::write(repo.join(name), text).unwrap();
    git_alone(env, repo, &["config", "core.autocrlf", "false"]);
    write("changed.txt", "a\n");
    let base = commit("base");
    git_alone(env, repo, &["switch", "-q", "--detach"]);
    write("same.txt", "s\n");
    write("changed.txt", "target line\na\n");
    let first = commit("first");
    write("changed.txt", "one\ntwo\ntarget line\na\n");
    let second = commit("second");
    git_alone(env, repo, &["switch", "-q", "main"]);
    (base, first, second)
}

/// [`gitlab`] whose merge request 12 has the base and head that are set.
fn changing_gitlab() -> (fake::Host, Arc<Mutex<(String, String)>>) {
    let state = Arc::new(Mutex::new((String::new(), String::new())));
    let now = Arc::clone(&state);
    let host = fake::Host::start(move |asked| {
        if asked.path.split('?').next() != Some(&format!("{MRS}/12")) {
            return gitlab(asked);
        }
        let (base, head) = now.lock().unwrap().clone();
        let mut body = mr(12);
        body["sha"] = json!(head);
        body["diff_refs"] = json!({"base_sha": base, "start_sha": base, "head_sha": head});
        fake::Say::Json(200, body)
    });
    (host, state)
}

#[test]
fn viewed_marks_fall_and_drafts_move_when_the_pr_changes() {
    let env = Env::new();
    let (host, state) = changing_gitlab();
    let (_daemon, mut client) = start_with(&env, &[("MKREW_FORGE_FRESH_MS", Path::new("0"))]);
    let repo = repo_on(&env, &host.url);
    let (base, first, second) = pr_commits(&env, &repo);
    let set = |head: &str| *state.lock().unwrap() = (base.clone(), head.into());
    set(&first);
    let project = client.add_project(&repo);
    let pr = pr_12(&connect(&mut client, &host.url));
    let at = RepoRef {
        project_id: project.id,
        repo: String::new(),
    };
    let target = ForgeDiffTarget {
        at: at.clone(),
        pr: pr.clone(),
        since: None,
        commit: None,
    };
    let load = |client: &mut Client| -> PrFiles {
        let request = Request::ForgePr(ForgePrParams {
            pr: pr.clone(),
            refresh: true,
        });
        let _: PrDetail = client.call(request).into_result().unwrap();
        let files = Request::ForgeFiles(target.clone());
        client.call(files).into_result().unwrap()
    };
    let loaded = load(&mut client);
    assert_eq!(loaded.head, first);
    let paths: Vec<&str> = loaded.files.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, ["changed.txt", "same.txt"]);
    let view = |path: &str, viewed, head: &str| {
        Request::ForgeSetViewed(ForgeSetViewedParams {
            at: at.clone(),
            pr: pr.clone(),
            path: path.into(),
            viewed,
            head: head.into(),
        })
    };
    for path in ["same.txt", "changed.txt"] {
        let _: () = client.call(view(path, true, &first)).into_result().unwrap();
    }
    assert_eq!(load(&mut client).viewed, ["changed.txt", "same.txt"]);
    let diff = |path: &str| {
        Request::ForgeDiff(ForgeFileParams {
            target: target.clone(),
            path: path.into(),
            head: first.clone(),
        })
    };
    let shown: FileDiff = client.call(diff("same.txt")).into_result().unwrap();
    assert_eq!((shown.added, shown.removed), (1, 0));
    // Only git's own list of changed files gives paths.
    for outside in ["../x", ".git/config"] {
        assert_eq!(error_code(client.call(diff(outside))), ErrorCode::NotFound);
    }

    let line = LineRef {
        old: None,
        new: Some(1),
    };
    let written = PrDraft {
        anchor: Some(PrAnchor {
            old_path: "changed.txt".into(),
            new_path: "changed.txt".into(),
            start: line,
            end: line,
            // The daemon's fields: what a client says is not kept.
            start_at: Some((9, 9)),
            end_at: Some((9, 9)),
        }),
        quote: "target line".into(),
        head: first.clone(),
        diff_hash: Some("made up".into()),
        ..draft()
    };
    let saved: PrDraft = save(&mut client, &pr, written.clone())
        .into_result()
        .unwrap();
    let anchor = saved.anchor.as_ref().unwrap();
    assert_eq!(
        (&saved.diff_hash, anchor.start_at, anchor.end_at),
        (&None, None, None)
    );
    // Loading fills them and tells the clients; the next save of the text keeps them.
    let event = Event::ForgeChanged(ForgeChangedEvent {
        account_id: pr.account_id,
        pr: Some(pr.clone()),
    });
    let files = |client: &mut Client| -> PrFiles {
        client.events.clear();
        let request = Request::ForgeFiles(target.clone());
        client.call(request).into_result().unwrap()
    };
    files(&mut client);
    client.wait_event(&event);
    // Nothing moved: nothing to tell. The wait lets a wrong event arrive.
    files(&mut client);
    std::thread::sleep(Duration::from_millis(300));
    client.call(Request::DaemonStatus);
    assert!(!client.events.contains(&event), "{:?}", client.events);
    let typed = PrDraft {
        body: "why not?".into(),
        ..written
    };
    let saved: PrDraft = save(&mut client, &pr, typed).into_result().unwrap();
    assert!(saved.diff_hash.is_some_and(|h| h != "made up"));
    assert!(saved.anchor.unwrap().end_at.is_some_and(|at| at != (9, 9)));

    set(&second);
    assert_eq!(load(&mut client).viewed, ["same.txt"]);
    let review: PrReview = client
        .call(Request::ForgeReview(pr.clone()))
        .into_result()
        .unwrap();
    let moved = &review.drafts[0];
    assert_eq!(
        (
            moved.anchor.as_ref().unwrap().end.new,
            moved.head.as_str(),
            moved.outdated
        ),
        (Some(3), second.as_str(), false)
    );
    assert_eq!(moved.body, "why not?");
    // What was read before the push is refused, and nothing of it is saved.
    for request in [
        view("changed.txt", true, &first),
        view("same.txt", false, &first),
        diff("same.txt"),
    ] {
        assert_eq!(
            refusal(client.call(request)),
            "the pull request has new commits"
        );
    }
    assert_eq!(load(&mut client).viewed, ["same.txt"]);
    let _: () = client
        .call(view("same.txt", false, &second))
        .into_result()
        .unwrap();
    assert!(load(&mut client).viewed.is_empty());
}

#[test]
fn submit_moves_a_draft_to_the_new_head_before_it_is_sent() {
    let env = Env::new();
    let state = Arc::new(Mutex::new((String::new(), String::new())));
    let now = Arc::clone(&state);
    let host = fake::Host::start(move |asked| {
        let path = asked.path.split('?').next().unwrap();
        let tail = path
            .strip_prefix(&format!("{MRS}/12"))
            .unwrap_or("elsewhere");
        match (asked.method.as_str(), tail) {
            ("GET", "") => {
                let (base, head) = now.lock().unwrap().clone();
                let mut body = mr(12);
                body["sha"] = json!(head);
                body["diff_refs"] = json!({"base_sha": base, "start_sha": base, "head_sha": head});
                fake::Say::Json(200, body)
            }
            ("GET", "/draft_notes") => fake::Say::Json(200, json!([])),
            ("POST", "/draft_notes") if asked.body["note"] == "refused" => {
                fake::Say::Json(400, json!({"message": "no"}))
            }
            ("POST", "/draft_notes") => fake::Say::Json(201, json!({"id": 1})),
            ("POST", "/draft_notes/bulk_publish") => fake::Say::Json(204, Value::Null),
            _ => gitlab(asked),
        }
    });
    let (_daemon, mut client) = start_with(&env, &[("MKREW_FORGE_FRESH_MS", Path::new("0"))]);
    let repo = repo_on(&env, &host.url);
    let (base, first, second) = pr_commits(&env, &repo);
    let set = |head: &str| *state.lock().unwrap() = (base.clone(), head.into());
    set(&first);
    let project = client.add_project(&repo);
    let pr = pr_12(&connect(&mut client, &host.url));
    let load = |client: &mut Client| -> PrDetail {
        let request = Request::ForgePr(ForgePrParams {
            pr: pr.clone(),
            refresh: true,
        });
        client.call(request).into_result().unwrap()
    };
    load(&mut client);
    let line = LineRef {
        old: None,
        new: Some(1),
    };
    let written = PrDraft {
        anchor: Some(PrAnchor {
            old_path: "changed.txt".into(),
            new_path: "changed.txt".into(),
            start: line,
            end: line,
            start_at: None,
            end_at: None,
        }),
        quote: "target line".into(),
        head: first.clone(),
        ..draft()
    };
    let _: PrDraft = save(&mut client, &pr, written).into_result().unwrap();
    // The new commits are loaded; no `forge.files` has moved the draft.
    set(&second);
    load(&mut client);
    client.events.clear();
    let submit = Request::ForgeSubmit(ForgeSubmitParams {
        at: RepoRef {
            project_id: project.id,
            repo: String::new(),
        },
        pr: pr.clone(),
        head: second.clone(),
        other_drafts: 0,
    });
    let review: PrReview = client
        .call(Request::ForgeReview(pr.clone()))
        .into_result()
        .unwrap();
    assert_eq!(review.other_drafts, Some(0));
    let sent: PrReview = client.call(submit.clone()).into_result().unwrap();
    assert_eq!((sent.state, sent.drafts), (SendState::Draft, vec![]));
    let posted: Vec<Value> = host
        .asked()
        .into_iter()
        .filter(|a| a.method == "POST" && a.path.ends_with("/draft_notes"))
        .map(|a| a.body)
        .collect();
    assert_eq!(posted.len(), 1);
    assert_eq!(
        (
            &posted[0]["position"]["new_line"],
            &posted[0]["position"]["head_sha"]
        ),
        (&json!(3), &json!(second))
    );
    client.wait_event(&Event::ForgeChanged(ForgeChangedEvent {
        account_id: pr.account_id,
        pr: Some(pr.clone()),
    }));
    assert_eq!(load(&mut client).reviewed_head.as_deref(), Some(&*second));
    // A submit that fails tells the clients too: a part of it may be public.
    let refused = PrDraft {
        body: "refused".into(),
        head: second.clone(),
        ..draft()
    };
    let _: PrDraft = save(&mut client, &pr, refused).into_result().unwrap();
    client.events.clear();
    assert_eq!(error_code(client.call(submit)), ErrorCode::InvalidState);
    client.wait_event(&Event::ForgeChanged(ForgeChangedEvent {
        account_id: pr.account_id,
        pr: Some(pr.clone()),
    }));
    // The comments arrive and the approval does not; with a plain comment instead nothing is
    // left to send, and no repository is asked for.
    let review: PrReview = client
        .call(Request::ForgeReview(pr.clone()))
        .into_result()
        .unwrap();
    let remove = Request::ForgeDraftRemove(ForgeDraftRemoveParams {
        pr: pr.clone(),
        id: review.drafts[0].id,
    });
    let _: () = client.call(remove).into_result().unwrap();
    let verdict = |client: &mut Client, verdict| {
        let set = Request::ForgeReviewSet(ForgeReviewSetParams {
            pr: pr.clone(),
            summary: String::new(),
            verdict,
        });
        let _: () = client.call(set).into_result().unwrap();
    };
    let submit_at = |project_id| {
        Request::ForgeSubmit(ForgeSubmitParams {
            at: RepoRef {
                project_id,
                repo: String::new(),
            },
            pr: pr.clone(),
            head: second.clone(),
            other_drafts: 0,
        })
    };
    verdict(&mut client, Verdict::Approve);
    assert_eq!(
        error_code(client.call(submit_at(project.id))),
        ErrorCode::InvalidState
    );
    verdict(&mut client, Verdict::Comment);
    let done: PrReview = client.call(submit_at(Ulid::new())).into_result().unwrap();
    assert_eq!(done.state, SendState::Draft);
}

#[test]
fn a_project_in_a_subfolder_takes_paths_from_the_repository_root() {
    let env = Env::new();
    let (host, state) = changing_gitlab();
    let (_daemon, mut client) = start(&env);
    let repo = repo_on(&env, &host.url);
    std::fs::create_dir(repo.join("app")).unwrap();
    std::fs::write(repo.join("app/keep.txt"), "k\n").unwrap();
    let (base, first, _) = pr_commits(&env, &repo);
    *state.lock().unwrap() = (base, first.clone());
    let project = client.add_project(&repo.join("app"));
    let pr = pr_12(&connect(&mut client, &host.url));
    let at = RepoRef {
        project_id: project.id,
        repo: String::new(),
    };
    let target = ForgeDiffTarget {
        at: at.clone(),
        pr: pr.clone(),
        since: None,
        commit: None,
    };
    let files = |client: &mut Client| -> PrFiles {
        let request = Request::ForgeFiles(target.clone());
        client.call(request).into_result().unwrap()
    };
    // Both changes of the PR are outside the project's folder.
    let paths: Vec<String> = files(&mut client)
        .files
        .into_iter()
        .map(|f| f.path)
        .collect();
    assert_eq!(paths, ["changed.txt", "same.txt"]);
    let shown: FileDiff = client
        .call(Request::ForgeDiff(ForgeFileParams {
            target: target.clone(),
            path: "same.txt".into(),
            head: first.clone(),
        }))
        .into_result()
        .unwrap();
    assert_eq!((shown.added, shown.removed), (1, 0));
    let view = Request::ForgeSetViewed(ForgeSetViewedParams {
        at,
        pr,
        path: "same.txt".into(),
        viewed: true,
        head: first.clone(),
    });
    let _: () = client.call(view).into_result().unwrap();
    assert_eq!(files(&mut client).viewed, ["same.txt"]);
}

#[test]
fn removing_an_account_deletes_its_refs_and_no_others() {
    let env = Env::new();
    let host = fake::Host::start(gitlab);
    let (_daemon, mut client) = start(&env);
    let repo = repo_on(&env, &host.url);
    pr_commits(&env, &repo);
    client.add_project(&repo);
    let account = connect(&mut client, &host.url);
    let kept = format!("refs/mkrew/pr/{}-0123456789abcdef/12/head", Ulid::new());
    let gone = format!("refs/mkrew/pr/{}-0123456789abcdef/12/head", account.id);
    for name in [&kept, &gone] {
        git_alone(&env, &repo, &["update-ref", name, "HEAD"]);
    }
    let request = Request::ForgeRemove(ForgeRemoveParams {
        account_id: account.id,
        confirm: true,
    });
    let _: () = client.call(request).into_result().unwrap();
    let left = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["for-each-ref", "--format=%(refname)", "refs/mkrew/"])
        .envs(git_env(&env))
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(left.stdout).unwrap().trim(), kept);
}

/// What the merge request 12 of [`writable_gitlab`] looks like now.
struct Mr {
    base: String,
    head: String,
    title: String,
    squash: &'static str,
    target: &'static str,
    /// GitLab's `detailed_merge_status`.
    status: &'static str,
    /// Every write is cut off after the host read it.
    cut: bool,
}

/// [`changing_gitlab`] that can be merged and takes writes.
fn writable_gitlab() -> (fake::Host, Arc<Mutex<Mr>>) {
    let state = Arc::new(Mutex::new(Mr {
        base: "b1".into(),
        head: "h1".into(),
        title: "Add retry".into(),
        squash: "default_off",
        target: "main",
        status: "mergeable",
        cut: false,
    }));
    let now = Arc::clone(&state);
    let host = fake::Host::start(move |asked| {
        let now = now.lock().unwrap();
        if asked.method != "GET" {
            return if now.cut {
                fake::Say::Cut(json!(null))
            } else {
                fake::Say::Json(201, json!({"id": 1, "iid": 12}))
            };
        }
        match asked.path.split('?').next().unwrap() {
            "/api/v4/projects/acme%2Fshop" => {
                fake::Say::Json(200, json!({"squash_option": now.squash}))
            }
            p if p == format!("{MRS}/12") => {
                let mut body = mr(12);
                body["title"] = json!(now.title);
                body["sha"] = json!(now.head);
                body["target_branch"] = json!(now.target);
                body["detailed_merge_status"] = json!(now.status);
                body["diff_refs"] =
                    json!({"base_sha": now.base, "start_sha": now.base, "head_sha": now.head});
                fake::Say::Json(200, body)
            }
            p if p == format!("{MRS}/12/discussions") => fake::Say::Json(
                200,
                json!([{"id": "d1", "individual_note": false, "notes": [{"id": 1, "body": "x",
                    "system": false, "resolvable": true, "resolved": false,
                    "created_at": "2026-12-01T10:00:00.000Z", "author": {"username": "minh"}}]}]),
            ),
            _ => gitlab(asked),
        }
    });
    (host, state)
}

fn writes(host: &fake::Host) -> Vec<fake::Asked> {
    let mut asked = host.asked();
    asked.retain(|a| a.method != "GET");
    asked
}

fn load(client: &mut Client, pr: &PrRef) {
    let request = Request::ForgePr(ForgePrParams {
        pr: pr.clone(),
        refresh: true,
    });
    let _: PrDetail = client.call(request).into_result().unwrap();
}

fn comment(at: &RepoRef, pr: &PrRef, head: &str, body: &str, anchor: Option<PrAnchor>) -> Request {
    Request::ForgeComment(ForgeCommentParams {
        at: at.clone(),
        pr: pr.clone(),
        head: head.into(),
        body: body.into(),
        anchor,
    })
}

fn merge(pr: &PrRef, head: &str, method: MergeMethod) -> Request {
    Request::ForgeMerge(ForgeMergeParams {
        pr: pr.clone(),
        head: head.into(),
        target: "main".into(),
        method,
        delete_branch: false,
    })
}

fn refusal(outcome: Outcome) -> String {
    match outcome.into_result::<Value>() {
        Ok(value) => panic!("answered {value}"),
        Err(ResponseError::Daemon(e)) => {
            assert_eq!(e.code, ErrorCode::InvalidState, "{}", e.message);
            e.message
        }
        Err(other) => panic!("{other}"),
    }
}

/// An anchor as a client sends it: the old path and the counters are not to be trusted.
fn anchor(path: &str, start: (Option<u32>, u32), end: (Option<u32>, u32)) -> PrAnchor {
    let line = |(old, new)| LineRef {
        old,
        new: Some(new),
    };
    PrAnchor {
        old_path: "bogus.txt".into(),
        new_path: path.into(),
        start: line(start),
        end: line(end),
        start_at: Some((70, 70)),
        end_at: Some((80, 80)),
    }
}

struct Writable {
    /// Before `env`: it is stopped before its folder is deleted.
    _daemon: Daemon,
    env: Env,
    host: fake::Host,
    state: Arc<Mutex<Mr>>,
    client: Client,
    repo: PathBuf,
    project: Project,
    pr: PrRef,
    /// The first and the second head of the branch.
    heads: (String, String),
}

/// A loaded merge request 12 whose commits are in the workspace's repository.
fn writable() -> Writable {
    let env = Env::new();
    let (host, state) = writable_gitlab();
    let (daemon, mut client) = start_with(&env, &[("MKREW_FORGE_FRESH_MS", Path::new("0"))]);
    let repo = repo_on(&env, &host.url);
    let (base, first, second) = pr_commits(&env, &repo);
    {
        let mut now = state.lock().unwrap();
        now.base = base;
        now.head.clone_from(&first);
    }
    let project = client.add_project(&repo);
    let pr = pr_12(&connect(&mut client, &host.url));
    load(&mut client, &pr);
    Writable {
        env,
        host,
        state,
        _daemon: daemon,
        client,
        repo,
        project,
        pr,
        heads: (first, second),
    }
}

impl Writable {
    fn at(&self) -> RepoRef {
        RepoRef {
            project_id: self.project.id,
            repo: String::new(),
        }
    }

    fn checkout(&self) -> Request {
        Request::ForgeCheckout(ForgeCheckoutParams {
            at: self.at(),
            pr: self.pr.clone(),
        })
    }
}

#[test]
fn a_cut_write_is_said_and_never_repeated() {
    let mut w = writable();
    w.state.lock().unwrap().cut = true;
    let (at, pr, head) = (w.at(), w.pr.clone(), w.heads.0.clone());
    let resolve = |resolved| {
        Request::ForgeResolve(ForgeResolveParams {
            pr: pr.clone(),
            thread: "d1".into(),
            resolved,
        })
    };
    let line = anchor("same.txt", (None, 1), (None, 1));
    let requests = [
        comment(&at, &pr, &head, "on a line", Some(line)),
        comment(&at, &pr, &head, "general", None),
        Request::ForgeReply(ForgeReplyParams {
            pr: pr.clone(),
            thread: "d1".into(),
            body: "yes".into(),
        }),
        resolve(true),
        resolve(false),
        merge(&pr, &head, MergeMethod::Merge),
    ];
    let loads = |host: &fake::Host| {
        (host.asked().iter())
            .filter(|a| a.path.contains("/discussions?"))
            .count()
    };
    for (done, request) in requests.into_iter().enumerate() {
        let before = loads(&w.host);
        assert_eq!(
            refusal(w.client.call(request)),
            "The connection was cut. Check on the page whether it arrived."
        );
        assert_eq!(writes(&w.host).len(), done + 1);
        assert!(loads(&w.host) > before, "not loaded again");
    }
}

#[test]
fn another_head_or_an_empty_text_sends_nothing() {
    let mut w = writable();
    let (at, pr, head) = (w.at(), w.pr.clone(), w.heads.0.clone());
    let line = anchor("same.txt", (None, 1), (None, 1));
    for request in [
        comment(&at, &pr, "0000000", "x", Some(line)),
        merge(&pr, "0000000", MergeMethod::Merge),
    ] {
        assert!(refusal(w.client.call(request)).contains("new commits"));
    }
    for request in [
        comment(&at, &pr, &head, " \n ", None),
        Request::ForgeReply(ForgeReplyParams {
            pr: pr.clone(),
            thread: "d1".into(),
            body: String::new(),
        }),
    ] {
        assert_eq!(
            error_code(w.client.call(request)),
            ErrorCode::InvalidRequest
        );
    }
    let gone = anchor("same.txt", (None, 99), (None, 99));
    let said = refusal(w.client.call(comment(&at, &pr, &head, "x", Some(gone))));
    assert!(said.contains("not in the diff"), "{said}");
    assert_eq!(writes(&w.host), []);
    // The head moved on the host, which the cache does not know yet: the merge loads it.
    w.state.lock().unwrap().head.clone_from(&w.heads.1);
    let moved = refusal(w.client.call(merge(&pr, &head, MergeMethod::Merge)));
    assert!(moved.contains("new commits"), "{moved}");
    assert_eq!(writes(&w.host), []);
}

#[test]
fn a_thread_of_another_pr_is_not_written_to() {
    let mut w = writable();
    let pr = w.pr.clone();
    let requests = [
        Request::ForgeReply(ForgeReplyParams {
            pr: pr.clone(),
            thread: "d9".into(),
            body: "yes".into(),
        }),
        Request::ForgeResolve(ForgeResolveParams {
            pr,
            thread: "d9".into(),
            resolved: true,
        }),
    ];
    let asked = w.host.asked().len();
    for request in requests {
        let said = refusal(w.client.call(request));
        assert!(said.contains("thread"), "{said}");
    }
    assert_eq!(w.host.asked().len(), asked);
}

#[test]
fn a_github_account_is_for_github_com_only() {
    let env = Env::new();
    let (_daemon, mut client) = start(&env);
    for url in [
        "https://github.example.com",
        "https://github.com/enterprise",
    ] {
        let outcome = client.call(params(ForgeKind::Github, url, Some("x"), None));
        match outcome.into_result::<Value>() {
            Err(ResponseError::Daemon(e)) => {
                assert_eq!(e.code, ErrorCode::InvalidRequest, "{}", e.message);
                assert!(
                    e.message.contains("Enterprise is not supported"),
                    "{}",
                    e.message
                );
            }
            other => panic!("{url}: {other:?}"),
        }
    }
    // Loopback stays open for tests: the host is asked, and says no.
    let host = fake::Host::start(|_| fake::Say::Json(401, json!({})));
    let outcome = client.call(params(ForgeKind::Github, &host.url, Some("x"), None));
    assert_eq!(error_code(outcome), ErrorCode::InvalidState);
    assert_eq!(host.asked().len(), 1);
}

#[test]
fn a_merge_method_the_project_does_not_allow_is_refused() {
    let mut w = writable();
    w.state.lock().unwrap().squash = "never";
    let (pr, head) = (w.pr.clone(), w.heads.0.clone());
    refusal(w.client.call(merge(&pr, &head, MergeMethod::Squash)));
    assert_eq!(writes(&w.host), []);
    w.client.events.clear();
    let request = merge(&pr, &head, MergeMethod::Merge);
    let _: () = w.client.call(request).into_result().unwrap();
    assert_eq!(
        writes(&w.host)[0].body,
        json!({"sha": head, "squash": false, "should_remove_source_branch": false})
    );
    w.client.wait_event(&Event::ForgeChanged(ForgeChangedEvent {
        account_id: pr.account_id,
        pr: Some(pr.clone()),
    }));
}

#[test]
fn a_merge_follows_what_the_host_says_now() {
    let mut w = writable();
    let (pr, head) = (w.pr.clone(), w.heads.0.clone());
    // Loaded as mergeable; the cache does not know yet.
    w.state.lock().unwrap().status = "not_approved";
    let said = refusal(w.client.call(merge(&pr, &head, MergeMethod::Merge)));
    assert_eq!(said, "It needs more approvals.");
    assert_eq!(writes(&w.host), []);
    {
        let mut now = w.state.lock().unwrap();
        now.status = "mergeable";
        now.squash = "always";
    }
    let request = merge(&pr, &head, MergeMethod::Squash);
    let _: () = w.client.call(request).into_result().unwrap();
    assert_eq!(
        writes(&w.host)[0].body,
        json!({"sha": head, "should_remove_source_branch": false})
    );
}

#[test]
fn a_merge_into_a_branch_the_user_did_not_see_is_refused() {
    let mut w = writable();
    let (pr, head) = (w.pr.clone(), w.heads.0.clone());
    // Retargeted on the host with the same head; the cache does not know yet.
    w.state.lock().unwrap().target = "release";
    let said = refusal(w.client.call(merge(&pr, &head, MergeMethod::Merge)));
    assert_eq!(
        said,
        "The target branch changed. Check it before you merge."
    );
    assert_eq!(writes(&w.host), []);
}

#[test]
fn a_comment_on_lines_is_placed_by_the_daemons_own_diff() {
    let mut w = writable();
    let (at, pr, head) = (w.at(), w.pr.clone(), w.heads.0.clone());
    let lines = anchor("changed.txt", (None, 1), (Some(1), 2));
    let request = comment(&at, &pr, &head, "here", Some(lines));
    let _: () = w.client.call(request).into_result().unwrap();
    let sent = writes(&w.host);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].path, format!("{MRS}/12/discussions"));
    let position = &sent[0].body["position"];
    assert_eq!(position["old_path"], "changed.txt");
    assert_eq!(position["head_sha"], json!(head));
    for (end, counters) in [("start", "_1_1"), ("end", "_1_2")] {
        let code = position["line_range"][end]["line_code"].as_str().unwrap();
        assert!(code.ends_with(counters), "{code}");
    }
}

/// What git prints in `dir`.
fn git_out(env: &Env, dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .envs(git_env(env))
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[test]
fn checking_out_twice_opens_one_task() {
    let mut w = writable();
    w.state.lock().unwrap().title = format!("Add\r\nretry\u{7} {}", "x".repeat(100));
    load(&mut w.client, &w.pr);
    let state_of = |env: &Env, repo: &Path| {
        (
            git_out(env, repo, &["rev-parse", "HEAD"]),
            git_out(env, repo, &["status", "--porcelain"]),
        )
    };
    let before = state_of(&w.env, &w.repo);
    let request = w.checkout();
    let task: Task = w.client.call(request.clone()).into_result().unwrap();
    let title = format!("Review !12: Add  retry  {}", "x".repeat(100));
    assert_eq!(task.title, title.chars().take(60).collect::<String>());
    let root = PathBuf::from(task.worktree_path.clone().unwrap());
    let branch = task.branch.clone().unwrap();
    assert!(branch.starts_with("mkrew/review-12-add-retry"), "{branch}");
    assert_eq!(git_out(&w.env, &root, &["rev-parse", "HEAD"]), w.heads.0);
    assert_eq!(state_of(&w.env, &w.repo), before);
    w.client.wait_event(&Event::TaskUpdated(task.clone()));
    // New commits: the same task, and its worktree stays where the user has it.
    w.state.lock().unwrap().head.clone_from(&w.heads.1);
    load(&mut w.client, &w.pr);
    let again: Task = w.client.call(request).into_result().unwrap();
    assert_eq!(again.id, task.id);
    assert_eq!(git_out(&w.env, &root, &["rev-parse", "HEAD"]), w.heads.0);
    assert_eq!(list_tasks(&mut w.client, &w.project).len(), 1);
}

#[test]
fn two_checkouts_at_the_same_time_open_one_task() {
    let mut w = writable();
    let mut other = Client::connect(&w.env.socket).unwrap();
    other.hello().unwrap();
    let request = w.checkout();
    w.client.send(request.clone());
    other.send(request);
    let one: Task = w.client.response().1.into_result().unwrap();
    let two: Task = other.response().1.into_result().unwrap();
    assert_eq!(one.id, two.id);
    assert_eq!(list_tasks(&mut w.client, &w.project).len(), 1);
}

#[test]
fn a_failed_checkout_leaves_no_task_branch_or_worktree() {
    let mut w = writable();
    // git has added the branch and the folder when the hook fails.
    let hook = w.repo.join(".git/hooks/post-checkout");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let request = w.checkout();
    refusal(w.client.call(request));
    assert_eq!(list_tasks(&mut w.client, &w.project), []);
    assert_eq!(
        git_out(&w.env, &w.repo, &["branch", "--list", "mkrew/*"]),
        ""
    );
    let worktrees = git_out(&w.env, &w.repo, &["worktree", "list", "--porcelain"]);
    assert_eq!(worktrees.matches("worktree ").count(), 1, "{worktrees}");
    let folder = w
        .env
        .data_dir()
        .join("worktrees")
        .join(w.project.id.to_string());
    assert_eq!(std::fs::read_dir(folder).unwrap().count(), 0);
    // Another repository of the workspace has no task worktrees.
    let elsewhere = Request::ForgeCheckout(ForgeCheckoutParams {
        at: RepoRef {
            project_id: w.project.id,
            repo: "sub".into(),
        },
        pr: w.pr.clone(),
    });
    assert_eq!(
        refusal(w.client.call(elsewhere)),
        "Checkout works for the repository of the workspace folder only."
    );
}

#[test]
fn a_new_review_request_notifies_once() {
    for (settings, expected) in [("", 1), ("[notify]\npull_requests = false\n", 0)] {
        let env = Env::new();
        env.write_settings(settings);
        let asks = Arc::new(AtomicBool::new(false));
        let switch = Arc::clone(&asks);
        // 12 asks `lan` from the first load on; 13 starts to after it.
        let host = fake::Host::start(move |asked| {
            if switch.load(Ordering::SeqCst) && asked.path.contains("reviewer_username=lan") {
                fake::Say::Json(200, json!([mr(12), mr(13)]))
            } else if asked.path.starts_with(&format!("{MRS}/13/reviewers")) {
                fake::Say::Json(
                    200,
                    json!([{"user": {"username": "lan"}, "state": "unreviewed"}]),
                )
            } else {
                gitlab(asked)
            }
        });
        let (_daemon, mut client) = start_with(&env, &[("MKREW_FORGE_FRESH_MS", Path::new("0"))]);
        let project = client.add_project(&repo_on(&env, &host.url));
        connect(&mut client, &host.url);
        let asked = |prs: &[PrList]| prs[0].prs.iter().filter(|p| p.needs_me).count();
        assert_eq!(asked(&list(&mut client, true)), 1);

        asks.store(true, Ordering::SeqCst);
        assert_eq!(asked(&list(&mut client, true)), 2);
        list(&mut client, true);
        let lines = notice_lines(&env, expected);
        assert_eq!(lines.len(), expected, "{lines:?}");
        if let Some(notice) = lines.first() {
            // Not 12: the first load is no news.
            assert_eq!(notice["title"], "!13 Add retry");
            assert_eq!(notice["pr"]["project"], project.id.to_string());
            assert_eq!(notice["pr"]["pr"]["number"], 13);
        }
    }
}

/// `acme/shop` whose review requests for `lan` grow with `stage`: 12, then 13, then 14.
fn asking_gitlab() -> (fake::Host, Arc<AtomicU64>) {
    let stage = Arc::new(AtomicU64::new(0));
    let now = Arc::clone(&stage);
    let host = fake::Host::start(move |asked| {
        let stage = now.load(Ordering::SeqCst);
        let asked_of_lan = asked.path.contains("reviewer_username=lan");
        let path = asked.path.split('?').next().unwrap();
        if path == MRS && (stage == 2 || (stage == 1 && asked_of_lan)) {
            let all: Vec<Value> = (12..=13 + stage.saturating_sub(1)).map(mr).collect();
            fake::Say::Json(200, json!(all))
        } else if [13, 14]
            .iter()
            .any(|n| path == format!("{MRS}/{n}/reviewers"))
        {
            fake::Say::Json(
                200,
                json!([{"user": {"username": "lan"}, "state": "unreviewed"}]),
            )
        } else {
            gitlab(asked)
        }
    });
    (host, stage)
}

fn view(client: &mut Client, pr: Option<PrRef>) {
    let request = Request::ForgeViewing(ForgeViewingParams { pr });
    client.call(request).into_result::<()>().unwrap();
}

/// The notices, after at least `count` came and no more did.
fn notice_lines(env: &Env, count: usize) -> Vec<Value> {
    let lines = || std::fs::read_to_string(env.notifications()).unwrap_or_default();
    let deadline = Instant::now() + TIMEOUT;
    while lines().lines().count() < count {
        assert!(Instant::now() < deadline, "no notification");
        std::thread::sleep(Duration::from_millis(20));
    }
    // Long enough for one more notice to show up.
    std::thread::sleep(Duration::from_millis(500));
    let text = lines();
    text.lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn notices(env: &Env, count: usize) -> Vec<String> {
    let title = |line: Value| line["title"].as_str().unwrap().to_owned();
    notice_lines(env, count).into_iter().map(title).collect()
}

#[test]
fn a_pr_on_screen_gives_no_notice() {
    let env = Env::new();
    let (host, stage) = asking_gitlab();
    let (_daemon, mut client) = start_with(&env, &[("MKREW_FORGE_FRESH_MS", Path::new("0"))]);
    client.add_project(&repo_on(&env, &host.url));
    let account = connect(&mut client, &host.url);
    list(&mut client, true);

    let thirteen = PrRef {
        number: 13,
        ..pr_12(&account)
    };
    view(&mut client, Some(thirteen));
    stage.store(1, Ordering::SeqCst);
    assert_eq!(list(&mut client, true)[0].prs.len(), 2);
    assert_eq!(notices(&env, 0), [""; 0]);

    // Looking at 14 and leaving it: nothing is on screen when it asks.
    view(
        &mut client,
        Some(PrRef {
            number: 14,
            ..pr_12(&account)
        }),
    );
    view(&mut client, None);
    stage.store(2, Ordering::SeqCst);
    list(&mut client, true);
    assert_eq!(notices(&env, 1), ["!14 Add retry"]);
}

#[test]
fn a_closed_connection_views_nothing() {
    let env = Env::new();
    let (host, stage) = asking_gitlab();
    let (_daemon, mut client) = start_with(&env, &[("MKREW_FORGE_FRESH_MS", Path::new("0"))]);
    client.add_project(&repo_on(&env, &host.url));
    let account = connect(&mut client, &host.url);
    list(&mut client, true);

    let mut second = Client::connect(&env.socket).unwrap();
    second.hello().unwrap();
    let thirteen = PrRef {
        number: 13,
        ..pr_12(&account)
    };
    view(&mut second, Some(thirteen));
    drop(second);
    // The daemon reads the end of the connection beside the requests of the first one, so 13 asks
    // again and again until a notice shows that nothing views it any more.
    let deadline = Instant::now() + TIMEOUT;
    while !env.notifications().exists() {
        assert!(
            Instant::now() < deadline,
            "the closed connection still views 13"
        );
        stage.store(0, Ordering::SeqCst);
        list(&mut client, true);
        stage.store(1, Ordering::SeqCst);
        list(&mut client, true);
        std::thread::sleep(Duration::from_millis(50));
    }
    let titles = notices(&env, 1);
    assert!(titles.iter().all(|t| t == "!13 Add retry"), "{titles:?}");
}
