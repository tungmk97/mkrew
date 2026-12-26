//! `forge.*` handlers (ADR 0135). Those on the unsent review only touch the store and are
//! answered in request order, so a later save of the same text wins. The others are jobs beside
//! the connection's read loop: they wait for the host, git, gh or the keyring.

use std::sync::Arc;

use mkrew_protocol::{
    ErrorCode, ForgeConnectParams, ForgeKind, ForgeRemoveParams, ForgeSetup, Outcome, Project,
    Request,
};
use serde::Serialize;
use ulid::Ulid;

use super::db::Job;
use super::{Daemon, ok, store_outcome};
use crate::forge::{Accounts, ForgeError, SignIn, http, remotes, sync};

/// The longest comment GitHub takes is 65,536 characters; a margin for what is added.
const BODY_MAX: usize = 60_000;

fn outcome<T: Serialize>(result: Result<T, ForgeError>) -> Outcome {
    match result {
        Ok(value) => ok(&value),
        // All of them are states of the host or the PR, with text for the user.
        Err(e) => Outcome::error(ErrorCode::InvalidState, e.to_string()),
    }
}

fn invalid(message: impl Into<String>) -> Outcome {
    Outcome::error(ErrorCode::InvalidRequest, message)
}

/// Answered by [`Daemon::forge_now`].
fn in_order(request: &Request) -> bool {
    matches!(
        request,
        Request::ForgeReview(_)
            | Request::ForgeReviewSet(_)
            | Request::ForgeDraftSave(_)
            | Request::ForgeDraftRemove(_)
    )
}

impl Daemon {
    /// The job for `request` if it is a `forge.*` one that waits, else the request back.
    // ponytail: the `Err` is the request handed back untouched; boxing it only adds noise.
    #[allow(clippy::result_large_err)]
    pub(super) fn forge_job(&self, request: Request) -> Result<Job, Request> {
        if !request.is_forge() || in_order(&request) {
            return Err(request);
        }
        let accounts = Arc::clone(&self.forge);
        Ok(Box::pin(async move {
            tokio::task::spawn_blocking(move || answer(&accounts, request))
                .await
                .unwrap_or_else(|e| {
                    Outcome::error(ErrorCode::Internal, format!("request failed: {e}"))
                })
        }))
    }

    /// The `forge.*` requests on the unsent review. The store only: it runs on the read loop.
    pub(super) fn forge_now(&self, request: Request) -> Outcome {
        match request {
            Request::ForgeReview(pr) => {
                store_outcome(self.store().pr_review(&pr).map(|r| r.review))
            }
            Request::ForgeReviewSet(p) => {
                store_outcome(self.store().set_pr_review(&p.pr, &p.summary, p.verdict))
            }
            Request::ForgeDraftSave(p) => {
                if p.draft.body.chars().count() > BODY_MAX {
                    return invalid("The comment is longer than 60,000 characters.");
                }
                if (p.draft.anchor.as_ref()).is_some_and(|a| a.start.side() != a.end.side()) {
                    return invalid("The first and the last line must be on the same side.");
                }
                let saved = self.store().save_pr_draft(&p.pr, &p.draft);
                store_outcome(saved.map(|()| p.draft))
            }
            Request::ForgeDraftRemove(p) => {
                store_outcome(self.store().remove_pr_draft(&p.pr, p.id))
            }
            _ => Outcome::error(ErrorCode::Internal, "answered by `forge_job`"),
        }
    }
}

fn answer(accounts: &Accounts, request: Request) -> Outcome {
    match request {
        Request::ForgeSetup => ok(&ForgeSetup {
            keyring: accounts.keyring(),
            gh_logins: remotes::gh_logins(),
        }),
        Request::ForgeAccounts => store_outcome(accounts.accounts()),
        Request::ForgeConnect(p) => connect(accounts, p),
        Request::ForgeRemove(p) => remove(accounts, p),
        Request::ForgeRepos(p) => match project(accounts, p.project_id) {
            Ok(project) => outcome(sync::repos(accounts, &project)),
            Err(refused) => refused,
        },
        Request::ForgeLink(p) => link(accounts, p),
        Request::ForgeList(p) => {
            let projects = match p.project_id {
                Some(id) => project(accounts, id).map(|project| vec![project]),
                None => match accounts.hub.store().list_projects() {
                    Ok(mut all) => {
                        all.retain(|project| !project.archived);
                        Ok(all)
                    }
                    Err(e) => Err(store_outcome::<()>(Err(e))),
                },
            };
            match projects {
                Ok(projects) => outcome(sync::list(accounts, &projects, p.refresh)),
                Err(refused) => refused,
            }
        }
        Request::ForgePr(p) => outcome(sync::pr(accounts, &p.pr, p.refresh)),
        _ => outcome::<()>(Err(ForgeError::Refused("not available yet".into()))),
    }
}

fn project(accounts: &Accounts, id: Ulid) -> Result<Project, Outcome> {
    let found = accounts.hub.store().get_project(id);
    found.map_err(|e| store_outcome::<()>(Err(e)))
}

fn connect(accounts: &Accounts, params: ForgeConnectParams) -> Outcome {
    let base_url = match http::origin(&params.base_url) {
        Ok(origin) => origin,
        Err(message) => return invalid(message),
    };
    let sign_in = match (params.token, params.gh_login) {
        (Some(token), None) if !token.0.is_empty() => SignIn::Token(token),
        (None, Some(login)) => {
            // The token of gh belongs to github.com: it goes nowhere else.
            if params.kind != ForgeKind::Github || base_url != "https://github.com" {
                return invalid("gh signs in to https://github.com only.");
            }
            if !remotes::valid_login(&login) {
                return invalid("This is not a GitHub login.");
            }
            SignIn::Gh(login)
        }
        _ => return invalid("Give either a token or a gh login."),
    };
    outcome(accounts.connect(params.kind, base_url, sign_in))
}

fn remove(accounts: &Accounts, params: ForgeRemoveParams) -> Outcome {
    if !params.confirm {
        let count = accounts.hub.store().forge_draft_count(params.account_id);
        match count {
            Ok(0) => {}
            Ok(n) => {
                let s = if n == 1 { "" } else { "s" };
                let message = format!("{n} unsent comment{s} of this account will be deleted");
                return Outcome::error(ErrorCode::InvalidState, message);
            }
            Err(e) => return store_outcome::<()>(Err(e)),
        }
    }
    match accounts.remove(params.account_id) {
        Ok(removed) => store_outcome(removed),
        Err(e) => outcome::<()>(Err(e)),
    }
}

fn link(accounts: &Accounts, params: mkrew_protocol::ForgeLinkParams) -> Outcome {
    let project = match project(accounts, params.at.project_id) {
        Ok(project) => project,
        Err(refused) => return refused,
    };
    let no_repo = || Outcome::error(ErrorCode::NotFound, "the workspace has no such repository");
    let repo = match sync::repo(accounts, &project, params.at.clone()) {
        Ok(Some(repo)) => repo,
        Ok(None) => return no_repo(),
        Err(e) => return outcome::<()>(Err(e)),
    };
    if let Some(name) = &params.remote
        && !repo.remotes.iter().any(|r| &r.name == name)
    {
        return invalid("The repository has no such remote.");
    }
    if let Some(id) = params.account_id
        && let Err(e) = accounts.account(id)
    {
        return Outcome::error(ErrorCode::NotFound, e.to_string());
    }
    let saved = {
        let store = accounts.hub.store();
        store.forge_link(&params.at).and_then(|(remote, account)| {
            store.set_forge_link(
                &params.at,
                params.remote.as_deref().or(remote.as_deref()),
                params.account_id.or(account),
            )
        })
    };
    if let Err(e) = saved {
        return store_outcome::<()>(Err(e));
    }
    match sync::repo(accounts, &project, params.at) {
        Ok(Some(repo)) => ok(&repo),
        Ok(None) => no_repo(),
        Err(e) => outcome::<()>(Err(e)),
    }
}
