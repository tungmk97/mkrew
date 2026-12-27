//! Sending a review so that a cut connection never posts twice (spec section 9.2).
//! Rule: every step is saved before the next request, and after a lost answer the host is asked
//! what it has before anything is sent.

use std::sync::atomic::Ordering;

use mkrew_protocol::{PrDetail, PrRef, PrReview, SendState, Verdict};
use mkrew_store::{SendPhase, Store, StoreError, StoredReview};

use super::{Accounts, Arrived, ForgeError, Outgoing, Result, Step, lock};
use crate::server::now_ms;

/// Takes `pr` out of the set when the submit ends, also by a panic.
struct Sending<'a>(&'a Accounts, &'a PrRef);

impl<'a> Sending<'a> {
    fn take(accounts: &'a Accounts, pr: &'a PrRef) -> Result<Self> {
        if !lock(&accounts.sending).insert(pr.clone()) {
            return Err(ForgeError::Refused(
                "This review is being sent already.".into(),
            ));
        }
        Ok(Self(accounts, pr))
    }
}

impl Drop for Sending<'_> {
    fn drop(&mut self) {
        lock(&self.0.sending).remove(self.1);
    }
}

/// The user checked the host: a review whose result is unknown can be edited again. All text
/// is kept. Our draft notes are deleted when the host lets us, so they are not taken for
/// comments of the web later.
pub fn unlock(accounts: &Accounts, pr: &PrRef) -> Result<PrReview> {
    let _sending = Sending::take(accounts, pr)?;
    // No guard of the store is held over the request; the review is locked meanwhile.
    let before = accounts.hub.store().pr_review(pr).map_err(stored)?;
    if before.review.state != SendState::Unknown {
        return Err(ForgeError::Refused(
            "Only a review that could not be checked can be unlocked.".into(),
        ));
    }
    settled(accounts, before.lost_at)?;
    let mut ours = server_ids(&before);
    let withdrawn = accounts.run(pr.account_id, |client| {
        // Also what a lost answer left there without a saved id.
        match client.unsaved_drafts(&outgoing(&before)) {
            Ok(found) => ours.extend(found),
            Err(_) => tracing::warn!("draft notes not looked for at an unlock"),
        }
        client.withdraw(pr, &ours)
    });
    if withdrawn.is_err() {
        tracing::warn!("draft notes not deleted at an unlock");
    }
    let store = accounts.hub.store();
    store.unlock_pr_review(pr).map_err(stored)?;
    Ok(store.pr_review(pr).map_err(stored)?.review)
}

/// Refused while the host may still work on a write whose answer was lost at `lost_at`.
fn settled(accounts: &Accounts, lost_at: Option<i64>) -> Result<()> {
    let settle = accounts.settle_ms.load(Ordering::Relaxed);
    // Either way from `at`: a clock that was set back must not hold the review for hours.
    if lost_at.is_some_and(|at| now_ms().abs_diff(at) < settle.unsigned_abs()) {
        return Err(ForgeError::Refused(
            "The host may still be working on the last try. Try again in a minute.".into(),
        ));
    }
    Ok(())
}

/// The draft notes of the review the host is known to have.
pub fn server_ids(review: &StoredReview) -> Vec<String> {
    (review.server_ids.values())
        .chain(&review.summary_server_id)
        .cloned()
        .collect()
}

/// A `partial` review whose comments are there and that has nothing left a request would carry.
pub fn nothing_left(review: &PrReview) -> bool {
    review.state == SendState::Partial
        && review.verdict == Verdict::Comment
        && review.drafts.is_empty()
        && review.summary.trim().is_empty()
}

/// Sends the unsent review of `pr`, written for the commit `head`. `other_drafts` = the number
/// of web drafts the user was told this publishes too.
pub fn submit(accounts: &Accounts, pr: &PrRef, head: &str, other_drafts: u32) -> Result<PrReview> {
    let _sending = Sending::take(accounts, pr)?;
    let store = || accounts.hub.store();
    let detail = store()
        .pr_detail(pr)
        .map_err(stored)?
        .ok_or_else(|| ForgeError::Refused("Load the pull request first.".into()))?;
    let before = {
        // One guard: a comment saved meanwhile is not cleared with the finished review.
        let store = store();
        let before = store.pr_review(pr).map_err(stored)?;
        if nothing_left(&before.review) {
            close(&store, pr, &before.head).map_err(stored)?;
            return Ok(store.pr_review(pr).map_err(stored)?.review);
        }
        before
    };
    // `Sending` too: no other sender runs, so an error or a panic left it, and part of the
    // review may be on the host.
    let resumed = matches!(before.review.state, SendState::Sending | SendState::Unknown);
    if !resumed && detail.summary.head != head {
        return Err(ForgeError::HeadMoved);
    }
    let mut lost_at = before.lost_at;
    // A panic left it: the last request may have gone out just now.
    if before.review.state == SendState::Sending {
        lost_at = Some(now_ms());
        let store = store();
        store
            .set_send_state(pr, SendState::Unknown, None)
            .and_then(|()| store.set_lost_at(pr, now_ms()))
            .map_err(stored)?;
    }

    accounts.run(pr.account_id, |client| {
        let mut sent = before.review.state == SendState::Partial;
        if resumed {
            let arrived = client
                .arrived(&outgoing(&before))
                .inspect_err(|e| unknown(accounts, pr, e))?;
            if arrived.verdict {
                return finish(accounts, pr, &before.head);
            }
            settled(accounts, lost_at)?;
            apply(accounts, pr, &before, &arrived).inspect_err(|e| unknown(accounts, pr, e))?;
            sent = !arrived.published.is_empty() || arrived.summary_published;
        } else {
            if client.head(pr)? != head {
                return Err(ForgeError::HeadMoved);
            }
            // Publishing also sends what the user wrote on the web. Counted also when nothing
            // was here at the start: a comment can be saved while the head is asked.
            let found = client.other_drafts(pr, &server_ids(&before)).map_err(|_| {
                ForgeError::Refused(
                    "Nothing was sent: Mkrew could not check for comments you wrote on the \
                         web, which would be published too. Try again."
                        .into(),
                )
            })?;
            if found > other_drafts {
                let (comments, which, them) = if found == 1 {
                    ("comment", "It may", "it")
                } else {
                    ("comments", "Some may", "them")
                };
                return Err(ForgeError::Refused(format!(
                    "{found} pending {comments} on GitLab would be published too. {which} be from \
                     an earlier try. Check {them} there first."
                )));
            }
        }
        // A resumed review stays on the commits it was written for: part of it is there already.
        let (head, base, start) = if resumed {
            (
                before.head.as_str(),
                before.base_sha.as_str(),
                before.start_sha.as_str(),
            )
        } else {
            (head, detail.base_sha.as_str(), detail.start_sha.as_str())
        };
        let current = {
            // One guard: no edit comes between the check and the lock of `sending`.
            let store = store();
            if !resumed {
                let review = store.pr_review(pr).map_err(stored)?.review;
                check(&review, &detail).map_err(ForgeError::Refused)?;
            }
            store
                .begin_send(pr, head, base, start, now_ms())
                .map_err(stored)?;
            store.pr_review(pr).map_err(stored)?
        };
        let mut published = false;
        let mut unsaved = false;
        let result = client.send(&outgoing(&current), &mut |step| {
            published |= step == Step::Published;
            save(accounts, pr, step).inspect_err(|_| unsaved = true)
        });
        let e = match result {
            Ok(()) => return finish(accounts, pr, head),
            Err(e) => e,
        };
        // The host did what Mkrew does not know it did.
        if unsaved {
            unknown(accounts, pr, &e);
            return Err(e);
        }
        let on_host = server_ids(&store().pr_review(pr).map_err(stored)?);
        sent |= published;
        let ended = if sent {
            SendState::Partial
        } else {
            SendState::Draft
        };
        let mut lost = matches!(e, ForgeError::Lost(_));
        let state = match &e {
            ForgeError::Lost(_) => SendState::Unknown,
            _ if on_host.is_empty() => ended,
            // It can go on later from where it stopped.
            ForgeError::Offline(_) | ForgeError::Limited { .. } => SendState::Unknown,
            // The user has to change something, so nothing old may stay on the host.
            _ => {
                // Saved first: from here on a note that is gone counts as published only when
                // a note of the user shows it.
                // The guard of the store is gone before `unknown` takes it again.
                let marked = store().set_send_phase(pr, SendPhase::Withdrawing);
                marked
                    .map_err(stored)
                    .inspect_err(|e| unknown(accounts, pr, e))?;
                match client.withdraw(pr, &on_host) {
                    Ok(()) => {
                        let forgotten = store().forget_server_ids(pr);
                        forgotten
                            .map_err(stored)
                            .inspect_err(|e| unknown(accounts, pr, e))?;
                        ended
                    }
                    Err(cut) => {
                        lost = matches!(cut, ForgeError::Lost(_));
                        SendState::Unknown
                    }
                }
            }
        };
        // Only when this try published: else the new comments were not sent.
        let message = if published && state == SendState::Partial {
            format!(
                "Comments sent. {} failed: {e}",
                verb(current.review.verdict)
            )
        } else {
            e.to_string()
        };
        let store = store();
        // Nothing reached the host, so nothing is being published.
        if matches!(e, ForgeError::Offline(_) | ForgeError::Limited { .. }) {
            store
                .set_send_phase(pr, SendPhase::Staging)
                .map_err(stored)?;
        }
        if lost {
            store.set_lost_at(pr, now_ms()).map_err(stored)?;
        }
        store
            .set_send_state(pr, state, Some(&message))
            .map_err(stored)?;
        Err(e)
    })?;
    Ok(store().pr_review(pr).map_err(stored)?.review)
}

/// Why `review` cannot be sent, for the user. `detail` is at the head that is sent.
pub fn check(review: &PrReview, detail: &PrDetail) -> Result<(), String> {
    if review.drafts.iter().any(|d| !d.finished) {
        return Err("A comment is not finished. Add it to the review or discard it.".into());
    }
    if review.drafts.iter().any(|d| d.outdated) {
        return Err("The lines of a comment moved away. Move, change or discard it.".into());
    }
    let head = &detail.summary.head;
    if (review.drafts.iter()).any(|d| d.anchor.is_some() && d.head != *head) {
        return Err("The pull request changed. Load its files again.".into());
    }
    let blocked = match review.verdict {
        Verdict::Comment => None,
        Verdict::Approve => detail.limits.approve.clone(),
        Verdict::RequestChanges => detail.limits.request_changes.clone(),
    };
    if let Some(reason) = blocked {
        return Err(reason);
    }
    let empty = review.summary.trim().is_empty();
    let nothing = review.verdict == Verdict::Comment && review.drafts.is_empty();
    if empty && (nothing || detail.limits.summary_for.contains(&review.verdict)) {
        return Err("Write a summary first.".into());
    }
    Ok(())
}

fn outgoing(stored: &StoredReview) -> Outgoing {
    Outgoing {
        pr: stored.review.pr.clone(),
        head: stored.head.clone(),
        base_sha: stored.base_sha.clone(),
        start_sha: stored.start_sha.clone(),
        phase: stored.phase,
        summary: stored.review.summary.clone(),
        verdict: stored.review.verdict,
        started_at: stored.started_at,
        drafts: (stored.review.drafts.iter())
            .map(|d| (d.clone(), stored.server_ids.get(&d.id).cloned()))
            .collect(),
        summary_server_id: stored.summary_server_id.clone(),
    }
}

/// The sender's own writes to the store.
fn save(accounts: &Accounts, pr: &PrRef, step: Step) -> Result<()> {
    let store = accounts.hub.store();
    match step {
        Step::Staged(id, server) => store.set_draft_server_id(id, Some(&server)),
        Step::SummaryStaged(server) => store.set_summary_server_id(pr, Some(&server)),
        Step::Publishing => store.set_send_phase(pr, SendPhase::Publishing),
        Step::Published => store.publish_pr_review(pr),
        Step::Verdict => Ok(()),
    }
    .map_err(stored)
}

/// Everything arrived.
fn finish(accounts: &Accounts, pr: &PrRef, head: &str) -> Result<()> {
    // The guard of the store is gone before `unknown` takes it again.
    let saved = close(&accounts.hub.store(), pr, head);
    saved
        .map_err(stored)
        .inspect_err(|e| unknown(accounts, pr, e))
}

fn close(store: &Store, pr: &PrRef, head: &str) -> Result<(), StoreError> {
    store.set_reviewed_head(pr, head)?;
    store.clear_pr_review(pr)
}

/// The host is asked what it has before the next send. When this cannot be saved either, the
/// review stays `sending`, which is checked the same way.
fn unknown(accounts: &Accounts, pr: &PrRef, why: &ForgeError) {
    let saved =
        (accounts.hub.store()).set_send_state(pr, SendState::Unknown, Some(&why.to_string()));
    if let Err(e) = saved {
        tracing::warn!("forge store: {e}");
    }
}

/// Saves what the host has of `before`.
fn apply(accounts: &Accounts, pr: &PrRef, before: &StoredReview, arrived: &Arrived) -> Result<()> {
    let store = accounts.hub.store();
    for draft in &before.review.drafts {
        // A published one is dropped at once: without its server id it would be sent again.
        if arrived.published.contains(&draft.id) {
            store.drop_sent_draft(draft.id).map_err(stored)?;
        } else {
            let staged = arrived.staged.iter().find(|(id, _)| *id == draft.id);
            store
                .set_draft_server_id(draft.id, staged.map(|(_, server)| server.as_str()))
                .map_err(stored)?;
        }
    }
    if arrived.summary_published {
        store.drop_sent_summary(pr)
    } else {
        store.set_summary_server_id(pr, arrived.summary_staged.as_deref())
    }
    .map_err(stored)
}

fn verb(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Comment => "Comment",
        Verdict::Approve => "Approve",
        Verdict::RequestChanges => "Request changes",
    }
}

fn stored(error: StoreError) -> ForgeError {
    ForgeError::Refused(format!("Mkrew could not save the review: {error}"))
}

#[cfg(test)]
mod tests;
