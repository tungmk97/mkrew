//! `meeting.*` and `glossary.*` handlers (ADR 0132). Those that wait for a device, the network
//! or the keyring are jobs beside the connection's read loop.

use std::sync::Arc;

use mkrew_protocol::{
    ErrorCode, GlossarySaveParams, MeetingInfoParams, MeetingRef, MeetingSetParams, Outcome,
    Request,
};
use serde::Serialize;

use super::db::Job;
use super::{Daemon, ok, store_outcome};
use crate::meeting::hub::MeetingError;

fn outcome<T: Serialize>(result: Result<T, MeetingError>) -> Outcome {
    match result {
        Ok(value) => ok(&value),
        Err(MeetingError::State(message)) => Outcome::error(ErrorCode::InvalidState, message),
        Err(MeetingError::Store(e)) => store_outcome::<()>(Err(e)),
    }
}

impl Daemon {
    /// The job for `request` if it is one that waits, else the request back.
    // ponytail: the `Err` is the request handed back untouched; boxing it only adds noise.
    #[allow(clippy::result_large_err)]
    pub(super) fn meeting_job(&self, request: Request) -> Result<Job, Request> {
        let meetings = Arc::clone(&self.meetings);
        Ok(match request {
            Request::MeetingDevices => Box::pin(async move { outcome(meetings.devices().await) }),
            Request::MeetingProbe(params) => {
                Box::pin(async move { outcome(meetings.probe(params).await) })
            }
            Request::MeetingSetKey(params) => {
                Box::pin(async move { outcome(meetings.set_key(params.key).await) })
            }
            Request::MeetingTestKey => Box::pin(async move { outcome(meetings.test_key().await) }),
            Request::MeetingStart(params) => {
                Box::pin(async move { outcome(meetings.start(params).await) })
            }
            Request::MeetingStop => Box::pin(async move { outcome(meetings.stop().await) }),
            // A search reads every segment of the workspace.
            Request::MeetingList(p) => {
                let hub = Arc::clone(&self.hub);
                Box::pin(async move {
                    let found = tokio::task::spawn_blocking(move || {
                        store_outcome(hub.store().meetings(p.project_id, p.query.as_deref()))
                    });
                    found.await.unwrap_or_else(|e| {
                        Outcome::error(ErrorCode::Internal, format!("request failed: {e}"))
                    })
                })
            }
            other => return Err(other),
        })
    }

    /// Text that an event has shown is in the answer, also before its next timed save.
    pub(super) async fn meeting_get(&self, params: MeetingRef) -> Outcome {
        if let Err(e) = self.meetings.flush(params.id).await {
            return outcome::<()>(Err(e));
        }
        store_outcome(self.store().meeting_detail(params.id))
    }

    pub(super) fn meeting_set(&self, params: MeetingSetParams) -> Outcome {
        outcome(self.meetings.set(params))
    }

    pub(super) fn meeting_update_info(&self, params: MeetingInfoParams) -> Outcome {
        let title = params.title.as_deref().map(str::trim);
        if title == Some("") {
            return Outcome::error(ErrorCode::InvalidRequest, "Title is required.");
        }
        let saved = (self.store()).set_meeting_info(params.id, title, params.notes.as_deref());
        if saved.is_ok()
            && let Some(title) = title
        {
            self.meetings.rename(params.id, title);
        }
        store_outcome(saved)
    }

    /// Answers the glossary as it was saved (trimmed). The error of a refused one may name a
    /// keyword: it is for the user and is never logged.
    pub(super) fn glossary_save(&self, params: GlossarySaveParams) -> Outcome {
        let glossary = match mkrew_core::meeting::clean_glossary(params.glossary) {
            Ok(glossary) => glossary,
            Err(message) => return Outcome::error(ErrorCode::InvalidRequest, message),
        };
        let saved = self.store().save_glossary(params.project_id, &glossary);
        store_outcome(saved.map(|()| glossary))
    }
}
