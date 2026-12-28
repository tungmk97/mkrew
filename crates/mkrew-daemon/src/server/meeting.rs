//! `meeting.*` and `glossary.*` handlers (ADR 0132). Those that wait for a device, the network
//! or the keyring are jobs beside the connection's read loop.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use mkrew_core::AgentProfile;
use mkrew_protocol::{
    ErrorCode, Event, GlossarySaveParams, MeetingInfoParams, MeetingRef, MeetingSetParams,
    MeetingState, MeetingSummaryEvent, Outcome, Request, SummaryState,
};
use serde::Serialize;

use super::db::Job;
use super::{Daemon, ai, ok, store_outcome};
use crate::launch;
use crate::meeting::hub::MeetingError;
use crate::meeting::summary;

/// The files go first: while one cannot be deleted (it is being played, or its drive is away),
/// the meeting stays, so that no file is left that nothing names. Blocks: the folder may be on
/// a network, so the store is not held meanwhile. An ended meeting never goes live again.
/// `text_dir` holds the text file the UI wrote, if it was asked for.
fn remove_meeting(hub: &crate::session::Hub, id: ulid::Ulid, text_dir: &Path) -> Outcome {
    let found = {
        let store = hub.store();
        (store.meeting(id)).and_then(|m| Ok((m.state, store.meeting_recording(id)?)))
    };
    let recording = match found {
        // The store refuses a live one.
        Ok((state, recording)) => recording.filter(|_| state != MeetingState::Live),
        Err(e) => return store_outcome::<()>(Err(e)),
    };
    if let Err(e) = std::fs::remove_dir_all(text_dir)
        && e.kind() != io::ErrorKind::NotFound
    {
        let message = format!(
            "its text file in {} could not be deleted: {e}",
            text_dir.display()
        );
        return Outcome::error(ErrorCode::InvalidState, message);
    }
    if let Some(path) = recording
        && let Err(reason) = remove_recording(Path::new(&path))
    {
        let message = format!("its audio file {path} could not be deleted: {reason}");
        return Outcome::error(ErrorCode::InvalidState, message);
    }
    store_outcome(hub.store().remove_meeting(id))
}

/// A file the user deleted is fine. Windows says "not found" for a drive that is away too, so
/// that counts only while the folder is there.
fn remove_recording(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => match path.parent() {
            Some(folder) if !folder.is_dir() => {
                Err("its folder is not there. Connect the drive or make the folder again".into())
            }
            _ => Ok(()),
        },
        other => other.map_err(|e| e.to_string()),
    }
}

/// Longest an agent may take for a summary: hours of talk are a long read.
const SUMMARY_TIMEOUT: Duration = Duration::from_secs(300);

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
                let folder = self.recordings_folder();
                if params.record && !folder.is_absolute() {
                    return Ok(Box::pin(async {
                        Outcome::error(
                            ErrorCode::InvalidState,
                            "The recordings folder in Settings must be a full path.",
                        )
                    }));
                }
                Box::pin(async move { outcome(meetings.start(params, &folder).await) })
            }
            Request::MeetingStop => Box::pin(async move { outcome(meetings.stop().await) }),
            Request::MeetingRemove(p) => {
                let hub = Arc::clone(&self.hub);
                let text_dir = self.paths.meeting_text_dir(p.id);
                Box::pin(async move {
                    let removed =
                        tokio::task::spawn_blocking(move || remove_meeting(&hub, p.id, &text_dir));
                    removed.await.unwrap_or_else(|e| {
                        Outcome::error(ErrorCode::Internal, format!("request failed: {e}"))
                    })
                })
            }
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
        // One that ends right here is told by its event, which counts over this answer.
        let summarizing = self.meetings.is_summarizing(params.id);
        let detail = self.store().meeting_detail(params.id);
        store_outcome(detail.map(|mut detail| {
            detail.summarizing = summarizing;
            detail
        }))
    }

    fn recordings_folder(&self) -> PathBuf {
        let folder = self.settings.current().meeting.recording_folder;
        match folder.trim() {
            "" => self.paths.recordings_dir(),
            folder => PathBuf::from(folder),
        }
    }

    /// The workspace's default agent if it can answer a question, else the first that can.
    fn summary_agent(&self, default: Option<&str>) -> Option<AgentProfile> {
        let set = mkrew_core::load_dir(&self.paths.agents_dir());
        let can = |p: &&AgentProfile| {
            let program = launch::program(p);
            p.ask_command(false).is_some()
                && mkrew_core::lookup::find(std::ffi::OsStr::new(&program)).is_some()
        };
        let agent = default.and_then(|id| set.get(id)).filter(can);
        agent.or_else(|| set.profiles.iter().find(can)).cloned()
    }

    /// Runs the agent's `ask` command in the scratch folder, beside the connection; closing the
    /// UI does not stop it. The text of a meeting never reaches a log, so neither does what the
    /// agent said.
    pub(super) fn meeting_summarize(&self, params: MeetingRef) -> Outcome {
        let refuse = |message: String| Outcome::error(ErrorCode::InvalidState, message);
        let id = params.id;
        let detail = match self.store().meeting_detail(id) {
            Ok(detail) => detail,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        if detail.meeting.state == MeetingState::Live {
            return refuse("End the meeting first.".into());
        }
        let Some(prompt) = summary::prompt(&detail) else {
            return refuse("Nothing was said or noted in this meeting.".into());
        };
        let project = match self.store().get_project(detail.meeting.project_id) {
            Ok(project) => project,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        let agent = self.summary_agent(project.default_agent.as_deref());
        let Some(runs) = agent.and_then(|agent| agent.ask_command(false)) else {
            return refuse(format!(
                "No installed agent can write a summary: one needs an `ask` or `oneshot` command \
                 in {}",
                self.paths.agents_dir().display()
            ));
        };
        let dir = self.paths.scratch_dir();
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return refuse(format!("cannot create {}: {e}", dir.display()));
        }
        let command = match launch::command(&runs) {
            Ok(builder) => ai::child_command(&builder, &dir),
            Err(e) => return refuse(e.to_string()),
        };
        let Some(command) = command else {
            return refuse(format!("agent profile {} has an empty command", runs.id));
        };
        if !self.meetings.begin_summary(id) {
            return ok(&());
        }
        let (hub, meetings) = (Arc::clone(&self.hub), Arc::clone(&self.meetings));
        let tell = move |hub: &crate::session::Hub, state| {
            let event = MeetingSummaryEvent { id, state };
            let _ = hub.events.send(Event::MeetingSummary(event));
        };
        tell(&hub, SummaryState::Writing);
        tokio::spawn(async move {
            let answer = ai::run(command, &prompt, SUMMARY_TIMEOUT).await;
            let result = answer
                .and_then(|out| {
                    ai::clean_output(&out, true).ok_or_else(|| "the agent printed nothing".into())
                })
                .and_then(|text| {
                    let saved = hub.store().set_meeting_summary(id, &text);
                    saved.map(|()| text).map_err(|e| e.to_string())
                });
            meetings.end_summary(id);
            let state = match result {
                Ok(text) => SummaryState::Done(text),
                Err(error) => {
                    tracing::info!(meeting = %id, "a meeting summary failed");
                    SummaryState::Failed(error)
                }
            };
            tell(&hub, state);
        });
        ok(&())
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
