//! Accounts, repository links, cached PRs and unsent reviews (ADR 0139).

use std::collections::HashMap;

use mkrew_protocol::{
    AccountState, ForgeAccount, PrDetail, PrDraft, PrRef, PrReview, PrSummary, RepoRef, SendState,
    Verdict,
};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use ulid::Ulid;

use crate::{Result, Store, StoreError, corrupt, now_ms, parse_ulid};

/// An unsent review with what only the daemon needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredReview {
    pub review: PrReview,
    pub head: String,
    pub started_at: i64,
    pub summary_server_id: Option<String>,
    pub server_ids: HashMap<Ulid, String>,
    pub phase: SendPhase,
    /// The merge base and start commit the review is sent against.
    pub base_sha: String,
    pub start_sha: String,
    /// When the answer of a write was lost: the host may still work on it.
    pub lost_at: Option<i64>,
}

/// The last step of a send that changes what the host keeps.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum SendPhase {
    /// Draft notes are being made.
    #[default]
    Staging,
    /// They are being published: one that is gone is public.
    Publishing,
    /// They are being deleted: one that is gone was never public.
    Withdrawing,
}

/// The longest list a client of a host loads: one this long may be cut by its page cap.
pub const PR_LIST_CAP: usize = 200;

impl SendPhase {
    fn as_str(self) -> &'static str {
        match self {
            Self::Staging => "staging",
            Self::Publishing => "publishing",
            Self::Withdrawing => "withdrawing",
        }
    }
}

/// The snake_case name serde gives a unit variant.
fn name<T: Serialize>(value: T) -> String {
    match serde_json::to_value(value) {
        Ok(serde_json::Value::String(name)) => name,
        // Only called with unit variants, which serialize to strings.
        _ => String::new(),
    }
}

fn named<T: DeserializeOwned>(column: &'static str, text: String) -> Result<T> {
    serde_json::from_value(text.as_str().into()).map_err(|_| corrupt(column, text))
}

fn json<T: DeserializeOwned>(column: &'static str, text: &str) -> Result<T> {
    // Position only: serde's own message can quote the text, and errors are logged.
    serde_json::from_str(text).map_err(|e| {
        let at = format!(
            "{:?} error at line {} column {}",
            e.classify(),
            e.line(),
            e.column()
        );
        corrupt(column, at)
    })
}

fn encode<T: Serialize + ?Sized>(column: &'static str, value: &T) -> Result<String> {
    serde_json::to_string(value).map_err(|e| corrupt(column, e.to_string()))
}

impl Store {
    pub fn forge_accounts(&self) -> Result<Vec<ForgeAccount>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, kind, base_url, login, version, source, created_at
             FROM forge_account ORDER BY created_at, id",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get::<_, String>(5)?,
                r.get(6)?,
            ))
        })?;
        rows.map(|row| {
            let (id, kind, base_url, login, version, source, created_at) = row?;
            Ok(ForgeAccount {
                id: parse_ulid("forge_account.id", id)?,
                kind: named("forge_account.kind", kind)?,
                base_url,
                login,
                version,
                source: named("forge_account.source", source)?,
                created_at,
                state: AccountState::default(),
                message: None,
                synced_at: None,
            })
        })
        .collect()
    }

    /// Connecting a known login again updates its row; the caller passes the existing id.
    pub fn add_forge_account(&self, account: &ForgeAccount) -> Result<()> {
        self.conn.execute(
            "INSERT INTO forge_account (id, kind, base_url, login, version, source, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT (base_url, login)
             DO UPDATE SET source = excluded.source, version = excluded.version",
            params![
                account.id.to_string(),
                name(account.kind),
                account.base_url,
                account.login,
                account.version,
                name(account.source),
                account.created_at
            ],
        )?;
        Ok(())
    }

    pub fn set_forge_version(&self, id: Ulid, version: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE forge_account SET version = ?2 WHERE id = ?1",
            params![id.to_string(), version],
        )?;
        Ok(())
    }

    /// Takes its cached PRs, reviews and drafts with it; repository links lose the account.
    pub fn remove_forge_account(&self, id: Ulid) -> Result<()> {
        let removed = self
            .conn
            .execute("DELETE FROM forge_account WHERE id = ?1", [id.to_string()])?;
        if removed == 0 {
            return Err(StoreError::ForgeAccountNotFound(id));
        }
        Ok(())
    }

    pub fn forge_draft_count(&self, id: Ulid) -> Result<u32> {
        Ok(self.conn.query_row(
            "SELECT (SELECT COUNT(*) FROM pr_draft WHERE account_id = ?1)
               + (SELECT COUNT(*) FROM pr_review WHERE account_id = ?1 AND summary <> '')",
            [id.to_string()],
            |r| r.get(0),
        )?)
    }

    /// The chosen remote and account of a repository.
    pub fn forge_link(&self, at: &RepoRef) -> Result<(Option<String>, Option<Ulid>)> {
        let row: Option<(Option<String>, Option<String>)> = self
            .conn
            .query_row(
                "SELECT remote, account_id FROM forge_repo WHERE project_id = ?1 AND repo = ?2",
                params![at.project_id.to_string(), at.repo],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (remote, account) = row.unwrap_or_default();
        let account = account
            .map(|id| parse_ulid("forge_repo.account_id", id))
            .transpose()?;
        Ok((remote, account))
    }

    pub fn set_forge_link(
        &self,
        at: &RepoRef,
        remote: Option<&str>,
        account: Option<Ulid>,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO forge_repo (project_id, repo, remote, account_id) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (project_id, repo)
             DO UPDATE SET remote = excluded.remote, account_id = excluded.account_id",
            params![
                at.project_id.to_string(),
                at.repo,
                remote,
                account.map(|id| id.to_string())
            ],
        )?;
        Ok(())
    }

    /// The cached list of a repository and when it was loaded.
    pub fn pr_list(&self, account: Ulid, path: &str) -> Result<Option<(Vec<PrSummary>, i64)>> {
        let row: Option<(Option<String>, i64)> = self
            .conn
            .query_row(
                "SELECT json, loaded_at FROM pr_cache
                 WHERE account_id = ?1 AND path = ?2 AND number = 0",
                params![account.to_string(), path],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        match row {
            Some((Some(text), at)) => Ok(Some((json("pr_cache.json", &text)?, at))),
            _ => Ok(None),
        }
    }

    pub fn save_pr_list(
        &self,
        account: Ulid,
        path: &str,
        prs: &[PrSummary],
        at: i64,
    ) -> Result<()> {
        self.cache_pr(account, path, 0, &encode("pr_cache.json", prs)?, at)
    }

    /// Never touches `reviewed_head` or `checkout_task`: a reload keeps them.
    fn cache_pr(&self, account: Ulid, path: &str, number: u64, json: &str, at: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO pr_cache (account_id, path, number, json, loaded_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (account_id, path, number)
             DO UPDATE SET json = excluded.json, loaded_at = excluded.loaded_at",
            params![account.to_string(), path, number as i64, json, at],
        )?;
        Ok(())
    }

    pub fn pr_detail(&self, pr: &PrRef) -> Result<Option<PrDetail>> {
        let row: Option<(Option<String>, Option<String>, Option<String>)> = self
            .conn
            .query_row(
                "SELECT json, reviewed_head, checkout_task FROM pr_cache
                 WHERE account_id = ?1 AND path = ?2 AND number = ?3",
                params![pr.account_id.to_string(), pr.path, pr.number as i64],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        let Some((Some(text), reviewed_head, checkout_task)) = row else {
            return Ok(None);
        };
        let mut detail: PrDetail = json("pr_cache.json", &text)?;
        detail.reviewed_head = reviewed_head;
        detail.checkout_task = checkout_task
            .map(|id| parse_ulid("pr_cache.checkout_task", id))
            .transpose()?;
        Ok(Some(detail))
    }

    pub fn save_pr_detail(&self, detail: &PrDetail) -> Result<()> {
        let pr = &detail.summary.pr;
        self.cache_pr(
            pr.account_id,
            &pr.path,
            pr.number,
            &encode("pr_cache.json", detail)?,
            detail.loaded_at,
        )
    }

    pub fn set_reviewed_head(&self, pr: &PrRef, head: &str) -> Result<()> {
        self.conn.execute(
            "UPDATE pr_cache SET reviewed_head = ?4
             WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![pr.account_id.to_string(), pr.path, pr.number as i64, head],
        )?;
        Ok(())
    }

    pub fn set_checkout_task(&self, pr: &PrRef, task: Ulid) -> Result<()> {
        self.conn.execute(
            "UPDATE pr_cache SET checkout_task = ?4
             WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![
                pr.account_id.to_string(),
                pr.path,
                pr.number as i64,
                task.to_string()
            ],
        )?;
        Ok(())
    }

    /// The unsent review of a PR; an empty one when there is none.
    pub fn pr_review(&self, pr: &PrRef) -> Result<StoredReview> {
        let key = params![pr.account_id.to_string(), pr.path, pr.number as i64];
        type Row = (
            String,
            String,
            String,
            Option<String>,
            String,
            i64,
            Option<String>,
            String,
            String,
            String,
            Option<i64>,
        );
        let row: Option<Row> = self
            .conn
            .query_row(
                "SELECT summary, verdict, state, message, head, started_at, summary_server_id,
                   phase, base_sha, start_sha, lost_at
                 FROM pr_review WHERE account_id = ?1 AND path = ?2 AND number = ?3",
                key,
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                        r.get(9)?,
                        r.get(10)?,
                    ))
                },
            )
            .optional()?;
        let (
            summary,
            verdict,
            state,
            message,
            head,
            started_at,
            summary_server_id,
            phase,
            base_sha,
            start_sha,
            lost_at,
        ) = row.unwrap_or_else(|| {
            (
                String::new(),
                name(Verdict::Comment),
                name(SendState::Draft),
                None,
                String::new(),
                0,
                None,
                SendPhase::Staging.as_str().into(),
                String::new(),
                String::new(),
                None,
            )
        });
        let phase = match phase.as_str() {
            "staging" => SendPhase::Staging,
            "publishing" => SendPhase::Publishing,
            "withdrawing" => SendPhase::Withdrawing,
            _ => return Err(corrupt("pr_review.phase", phase)),
        };
        // `rowid`, not `id`: ULIDs made in the same millisecond are in random order.
        let mut stmt = self.conn.prepare(
            "SELECT id, json, server_id FROM pr_draft
             WHERE account_id = ?1 AND path = ?2 AND number = ?3 ORDER BY created_at, rowid",
        )?;
        let rows = stmt.query_map(key, |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
            ))
        })?;
        let mut drafts = Vec::new();
        let mut server_ids = HashMap::new();
        for row in rows {
            let (id, text, server_id) = row?;
            if let Some(server_id) = server_id {
                server_ids.insert(parse_ulid("pr_draft.id", id)?, server_id);
            }
            drafts.push(json::<PrDraft>("pr_draft.json", &text)?);
        }
        Ok(StoredReview {
            review: PrReview {
                pr: pr.clone(),
                summary,
                verdict: named("pr_review.verdict", verdict)?,
                state: named("pr_review.state", state)?,
                message,
                drafts,
                other_drafts: None,
            },
            head,
            started_at,
            summary_server_id,
            server_ids,
            phase,
            base_sha,
            start_sha,
            lost_at,
        })
    }

    fn add_review_row(&self, pr: &PrRef) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO pr_review (account_id, path, number) VALUES (?1, ?2, ?3)",
            params![pr.account_id.to_string(), pr.path, pr.number as i64],
        )?;
        Ok(())
    }

    /// Creates the review row and refuses while its drafts may be on their way.
    fn editable(&self, pr: &PrRef) -> Result<()> {
        self.add_review_row(pr)?;
        let locked: bool = self.conn.query_row(
            "SELECT state NOT IN ('draft', 'partial') FROM pr_review
             WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![pr.account_id.to_string(), pr.path, pr.number as i64],
            |r| r.get(0),
        )?;
        if locked {
            return Err(StoreError::PrReviewLocked);
        }
        Ok(())
    }

    pub fn set_pr_review(&self, pr: &PrRef, summary: &str, verdict: Verdict) -> Result<()> {
        self.editable(pr)?;
        self.conn.execute(
            "UPDATE pr_review SET summary = ?4, verdict = ?5
             WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![
                pr.account_id.to_string(),
                pr.path,
                pr.number as i64,
                summary,
                name(verdict)
            ],
        )?;
        Ok(())
    }

    pub fn set_send_state(
        &self,
        pr: &PrRef,
        state: SendState,
        message: Option<&str>,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE pr_review SET state = ?4, message = ?5
             WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![
                pr.account_id.to_string(),
                pr.path,
                pr.number as i64,
                name(state),
                message
            ],
        )?;
        Ok(())
    }

    /// Marks the review `sending`, against these commits. Only a retry of a send with an open
    /// result keeps the time of the first try.
    pub fn begin_send(
        &self,
        pr: &PrRef,
        head: &str,
        base_sha: &str,
        start_sha: &str,
        at: i64,
    ) -> Result<()> {
        self.add_review_row(pr)?;
        self.conn.execute(
            "UPDATE pr_review SET state = 'sending', message = NULL, head = ?4,
               base_sha = ?5, start_sha = ?6, phase = 'staging', lost_at = NULL,
               started_at = CASE WHEN state IN ('draft', 'partial') THEN ?7 ELSE started_at END
             WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![
                pr.account_id.to_string(),
                pr.path,
                pr.number as i64,
                head,
                base_sha,
                start_sha,
                at
            ],
        )?;
        Ok(())
    }

    /// For the sender: saved before the request the phase names.
    pub fn set_send_phase(&self, pr: &PrRef, phase: SendPhase) -> Result<()> {
        self.conn.execute(
            "UPDATE pr_review SET phase = ?4
             WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![
                pr.account_id.to_string(),
                pr.path,
                pr.number as i64,
                phase.as_str()
            ],
        )?;
        Ok(())
    }

    /// For the sender: the answer of a write was lost at `at`.
    pub fn set_lost_at(&self, pr: &PrRef, at: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE pr_review SET lost_at = ?4
             WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![pr.account_id.to_string(), pr.path, pr.number as i64, at],
        )?;
        Ok(())
    }

    /// The user has checked the host: the review can be edited again. All text is kept; what was
    /// known about the send is forgotten.
    pub fn unlock_pr_review(&self, pr: &PrRef) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.forget_server_ids(pr)?;
        self.conn.execute(
            "UPDATE pr_review SET state = 'draft', message = NULL, phase = 'staging',
               lost_at = NULL
             WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![pr.account_id.to_string(), pr.path, pr.number as i64],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn pr_draft(&self, pr: &PrRef, id: Ulid) -> Result<Option<PrDraft>> {
        let text: Option<String> = self
            .conn
            .query_row(
                "SELECT json FROM pr_draft
                 WHERE id = ?4 AND account_id = ?1 AND path = ?2 AND number = ?3",
                params![
                    pr.account_id.to_string(),
                    pr.path,
                    pr.number as i64,
                    id.to_string()
                ],
                |r| r.get(0),
            )
            .optional()?;
        text.map(|text| json("pr_draft.json", &text)).transpose()
    }

    /// Writes `moved` over the stored draft only when that one still equals `read` and the
    /// review can be edited; `false` = left alone (typed into, removed or on its way).
    pub fn move_pr_draft(&self, pr: &PrRef, read: &PrDraft, moved: &PrDraft) -> Result<bool> {
        match self.editable(pr) {
            Err(StoreError::PrReviewLocked) => return Ok(false),
            checked => checked?,
        }
        // Nothing comes between the read and the write: the store is used by one at a time.
        if self.pr_draft(pr, read.id)?.as_ref() != Some(read) {
            return Ok(false);
        }
        self.conn.execute(
            "UPDATE pr_draft SET json = ?2 WHERE id = ?1",
            params![read.id.to_string(), encode("pr_draft.json", moved)?],
        )?;
        Ok(true)
    }

    /// Inserts the draft, or replaces the one of this PR with the same id.
    pub fn save_pr_draft(&self, pr: &PrRef, draft: &PrDraft) -> Result<()> {
        self.editable(pr)?;
        // The `WHERE` keeps another PR's (maybe locked) draft out of reach.
        let saved = self.conn.execute(
            "INSERT INTO pr_draft (id, account_id, path, number, json, created_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (id) DO UPDATE SET json = excluded.json
             WHERE account_id = excluded.account_id AND path = excluded.path
               AND number = excluded.number",
            params![
                draft.id.to_string(),
                pr.account_id.to_string(),
                pr.path,
                pr.number as i64,
                encode("pr_draft.json", draft)?,
                now_ms()
            ],
        )?;
        if saved == 0 {
            return Err(StoreError::PrDraftNotFound(draft.id));
        }
        Ok(())
    }

    pub fn remove_pr_draft(&self, pr: &PrRef, id: Ulid) -> Result<()> {
        self.editable(pr)?;
        self.conn.execute(
            "DELETE FROM pr_draft
             WHERE id = ?4 AND account_id = ?1 AND path = ?2 AND number = ?3",
            params![
                pr.account_id.to_string(),
                pr.path,
                pr.number as i64,
                id.to_string()
            ],
        )?;
        Ok(())
    }

    /// For the sender: works while the review is locked.
    pub fn set_draft_server_id(&self, id: Ulid, server_id: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE pr_draft SET server_id = ?2 WHERE id = ?1",
            params![id.to_string(), server_id],
        )?;
        Ok(())
    }

    /// For the sender: works while the review is locked.
    pub fn set_summary_server_id(&self, pr: &PrRef, server_id: Option<&str>) -> Result<()> {
        self.conn.execute(
            "UPDATE pr_review SET summary_server_id = ?4
             WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![
                pr.account_id.to_string(),
                pr.path,
                pr.number as i64,
                server_id
            ],
        )?;
        Ok(())
    }

    /// For the sender: everything written is visible on the host. The verdict stays.
    pub fn publish_pr_review(&self, pr: &PrRef) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        self.conn.execute(
            "DELETE FROM pr_draft WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![pr.account_id.to_string(), pr.path, pr.number as i64],
        )?;
        self.drop_sent_summary(pr)?;
        tx.commit()?;
        Ok(())
    }

    /// For the sender: this draft is visible on the host.
    pub fn drop_sent_draft(&self, id: Ulid) -> Result<()> {
        self.conn
            .execute("DELETE FROM pr_draft WHERE id = ?1", [id.to_string()])?;
        Ok(())
    }

    /// For the sender: the summary is visible on the host.
    pub fn drop_sent_summary(&self, pr: &PrRef) -> Result<()> {
        self.conn.execute(
            "UPDATE pr_review SET summary = '', summary_server_id = NULL
             WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![pr.account_id.to_string(), pr.path, pr.number as i64],
        )?;
        Ok(())
    }

    /// For the sender: the host has none of the review as a draft note any more.
    pub fn forget_server_ids(&self, pr: &PrRef) -> Result<()> {
        self.conn.execute(
            "UPDATE pr_draft SET server_id = NULL
             WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![pr.account_id.to_string(), pr.path, pr.number as i64],
        )?;
        self.set_summary_server_id(pr, None)
    }

    /// Drops the review and its drafts.
    pub fn clear_pr_review(&self, pr: &PrRef) -> Result<()> {
        self.conn.execute(
            "DELETE FROM pr_review WHERE account_id = ?1 AND path = ?2 AND number = ?3",
            params![pr.account_id.to_string(), pr.path, pr.number as i64],
        )?;
        Ok(())
    }

    /// At start: a send cut off by a stop has an unknown result, and the host may still be at it.
    pub fn interrupted_sends(&self) -> Result<usize> {
        Ok(self.conn.execute(
            "UPDATE pr_review SET state = 'unknown', lost_at = ?1 WHERE state = 'sending'",
            [now_ms()],
        )?)
    }

    /// PRs last loaded before `before` that are closed, or that a later list of their repository
    /// (one short of [`PR_LIST_CAP`], so complete) no longer has; except those with an unsent
    /// review or with the task of a checkout. An emptied review (no draft, nothing typed, never
    /// sent) does not count.
    pub fn prune_prs(&self, before: i64) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM pr_cache WHERE number > 0 AND loaded_at < ?1
               AND (json_extract(json, '$.summary.state') <> 'open'
                 OR EXISTS (SELECT 1 FROM pr_cache l WHERE l.account_id = pr_cache.account_id
                   AND l.path = pr_cache.path AND l.number = 0
                   AND l.loaded_at >= pr_cache.loaded_at AND json_array_length(l.json) < ?2
                   AND NOT EXISTS (SELECT 1 FROM json_each(l.json) p
                     WHERE json_extract(p.value, '$.pr.number') = pr_cache.number)))
               AND NOT EXISTS (SELECT 1 FROM task t WHERE t.id = pr_cache.checkout_task)
               AND NOT EXISTS (SELECT 1 FROM pr_review r WHERE r.account_id = pr_cache.account_id
                 AND r.path = pr_cache.path AND r.number = pr_cache.number
                 AND (r.summary <> '' OR r.verdict <> 'comment' OR r.state <> 'draft'
                   OR EXISTS (SELECT 1 FROM pr_draft d WHERE d.account_id = r.account_id
                     AND d.path = r.path AND d.number = r.number)))",
            params![before, PR_LIST_CAP as i64],
        )?)
    }

    /// Every PR that is cached.
    pub fn cached_prs(&self) -> Result<Vec<PrRef>> {
        let mut stmt = self
            .conn
            .prepare("SELECT account_id, path, number FROM pr_cache WHERE number > 0")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        rows.map(|row| {
            let (account_id, path, number) = row?;
            Ok(PrRef {
                account_id: parse_ulid("pr_cache.account_id", account_id)?,
                path,
                number: number as u64,
            })
        })
        .collect()
    }
}
