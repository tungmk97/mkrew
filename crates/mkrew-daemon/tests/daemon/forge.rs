//! `forge.*` against a scripted GitLab on loopback; secrets are in memory.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use mkrew_protocol::{
    AccountState, DiffSide, ForgeAccount, ForgeConnectParams, ForgeDraftRemoveParams,
    ForgeDraftSaveParams, ForgeKind, ForgeLinkParams, ForgeListParams, ForgePrParams,
    ForgeRemoveParams, ForgeRepo, ForgeReviewSetParams, LineRef, PrAnchor, PrDetail, PrDraft,
    PrList, PrRef, PrReview, RepoRef, Secret, SendState, TokenSource, Verdict,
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
    assert_eq!(error_code(outcome), ErrorCode::InvalidState);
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
        store.begin_send(&pr, "h1", 1).unwrap();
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
