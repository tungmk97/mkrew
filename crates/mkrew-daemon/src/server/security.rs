//! `security.*` requests (SPEC §20Q, ADR 0137).

use mkrew_protocol::security::{
    FindingIgnoreParams, FindingRef, ScanParams, SecurityChangedEvent, SecurityList, SecurityTarget,
};
use mkrew_protocol::{ErrorCode, Event, Outcome};
use mkrew_store::StoreError;

use super::{Daemon, ok, store_outcome};

impl Daemon {
    pub(super) async fn security_scan(&self, p: ScanParams) -> Outcome {
        let t = p.target;
        // The list of a task is what its newest scan saw: a limited one would hide the rest, also
        // the problems that a fix brought in.
        if t.task_id.is_some() && !p.categories.is_empty() {
            let why = "A task is always scanned for everything.";
            return Outcome::error(ErrorCode::InvalidRequest, why);
        }
        let target = match self.target(t.project_id, t.task_id, None).await {
            Ok(target) => target,
            Err(outcome) => return outcome,
        };
        match (self.security)
            .scan(target.project, t.task_id, target.dir, p.categories)
            .await
        {
            Ok(scan) => ok(&scan),
            Err(why) => Outcome::error(ErrorCode::InvalidState, why),
        }
    }

    pub(super) fn security_list(&self, t: SecurityTarget) -> Outcome {
        // Before the store: a scan that ends in between is then in one of the two.
        let active = self.security.active(t);
        let store = self.store();
        let listed = store.get_project(t.project_id).and_then(|_| {
            Ok(SecurityList {
                active,
                last: store.last_security_scan(t.project_id, t.task_id)?,
                findings: store.security_findings(t.project_id, t.task_id)?,
            })
        });
        store_outcome(listed)
    }

    pub(super) fn security_get(&self, p: FindingRef) -> Outcome {
        store_outcome(self.store().listed_finding(p.id, p.task_id))
    }

    pub(super) fn security_ignore(&self, p: FindingIgnoreParams) -> Outcome {
        let reason = p.reason.trim();
        if reason.is_empty() {
            return Outcome::error(ErrorCode::InvalidRequest, "Give a reason to ignore it.");
        }
        let changed = self.store().ignore_finding(p.id, p.task_id, reason);
        self.finding_changed(changed)
    }

    pub(super) fn security_reopen(&self, p: FindingRef) -> Outcome {
        let changed = self.store().reopen_finding(p.id, p.task_id);
        self.finding_changed(changed)
    }

    fn finding_changed(
        &self,
        changed: Result<mkrew_protocol::security::Finding, StoreError>,
    ) -> Outcome {
        if let Ok(f) = &changed {
            let _ = self
                .hub
                .events
                .send(Event::SecurityChanged(SecurityChangedEvent {
                    project_id: Some(f.project_id),
                }));
        }
        store_outcome(changed)
    }
}
