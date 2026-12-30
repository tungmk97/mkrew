//! The one live meeting of this daemon, the loudness probe and the provider key.

use std::collections::HashSet;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use mkrew_protocol::{
    AudioDevices, Event, Glossary, LiveMeeting, Meeting, MeetingLevel, MeetingProbeParams,
    MeetingSetParams, MeetingSource, MeetingStartParams, MeetingState, MeetingStatus,
    NO_MEETING_LIVE, Secret, Segment,
};
use mkrew_store::StoreError;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use tokio::task::{AbortHandle, JoinHandle};
use ulid::Ulid;

use super::audio::{self, Audio, Devices};
use super::live::{self, Alert, Command, LIMITS, Limits, Setup, Sink};
use super::recorder::Recorder;
use super::stream;
use crate::db::secret::{SONIOX, SecretStore};
use crate::notify::{Notice, Notifier};
use crate::session::Hub;
use crate::settings::SettingsHolder;

const PROBE_LEASE: Duration = Duration::from_secs(10);
const PROBE_EVERY: Duration = Duration::from_millis(200);
/// How long the daemon waits for the live task when it stops.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);

#[derive(Debug, thiserror::Error)]
pub enum MeetingError {
    /// The request does not fit the state now. User copy.
    #[error("{0}")]
    State(String),
    #[error(transparent)]
    Store(#[from] StoreError),
}

fn refused(message: &str) -> MeetingError {
    MeetingError::State(message.into())
}

const CHANGING: &str = "A meeting is starting or ending.";
const CLOSING: &str = "Mkrew is stopping.";

struct Running {
    meeting: Meeting,
    commands: UnboundedSender<Command>,
    task: JoinHandle<()>,
}

struct Probe {
    output: String,
    input: String,
    until: Arc<Mutex<Instant>>,
    task: AbortHandle,
}

#[derive(Default)]
struct State {
    /// A start is opening devices, or a stop waits for the last text: nothing else may start,
    /// stop or change a meeting. Only `Flush` and `Title` can follow `Stop` to the live task.
    busy: bool,
    /// Stays here while a stop waits, so that `meeting.get` and a daemon stop still reach it.
    running: Option<Running>,
    status: MeetingStatus,
    probe: Option<Probe>,
    /// Raised by every probe call that does not only renew: an older one that is still opening
    /// its devices drops them.
    probes: u64,
    /// Finished meetings whose summary an agent is writing.
    summaries: HashSet<Ulid>,
    /// The daemon is stopping: no meeting starts any more.
    closing: bool,
}

/// Where OS notifications go, and the settings with their sound; empty = none are shown.
type Notices = Arc<OnceLock<(Arc<dyn Notifier>, Arc<SettingsHolder>)>>;

pub struct Meetings {
    hub: Arc<Hub>,
    secrets: Arc<dyn SecretStore>,
    devices: Arc<dyn Devices>,
    url: String,
    state: Arc<Mutex<State>>,
    notices: Notices,
    limits: Limits,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The one place that changes the status, so that the hub knows whether a meeting is live.
fn set_status(hub: &Hub, state: &mut State, status: MeetingStatus) {
    hub.meeting_live
        .store(status.live.is_some(), Ordering::SeqCst);
    state.status = status;
}

/// The store and the broadcast, for the live task.
struct Out {
    hub: Arc<Hub>,
    state: Arc<Mutex<State>>,
    notices: Notices,
    meeting: Ulid,
    project: Ulid,
}

fn show(notices: &Notices, project_id: Ulid, title: String, body: &str) {
    let Some((notifier, settings)) = notices.get() else {
        return;
    };
    let notice = Notice {
        session_id: None,
        project_id,
        title,
        body: body.to_owned(),
        sound: settings.current().notify.sound,
        machine: None,
        pr: None,
        state: None,
    };
    // No link and no session: a click has nothing to report.
    notifier.show(notice, unbounded_channel().0);
}

impl Sink for Out {
    fn glossary(&self) -> Glossary {
        let read = self.hub.store().glossary(self.project);
        read.unwrap_or_else(|e| {
            tracing::warn!("keywords not read: {e}");
            Glossary::default()
        })
    }

    fn save(&self, segments: &[Segment]) -> bool {
        let saved = self.hub.store().save_segments(self.meeting, segments);
        saved
            .inspect_err(|e| tracing::error!("meeting text not saved, trying again: {e}"))
            .is_ok()
    }

    fn event(&self, event: Event) {
        if let Event::MeetingStatus(status) = &event {
            set_status(&self.hub, &mut lock(&self.state), status.clone());
        }
        let _ = self.hub.events.send(event);
    }

    // The times in the texts are those of `LIMITS`.
    fn alert(&self, alert: Alert, title: &str) {
        let body = match alert {
            Alert::Quiet => "No speech for 10 minutes. It ends in 5 minutes if nobody speaks.",
            Alert::Long => "It has run for 4 hours. End it if the call is over.",
            Alert::End => {
                let (hub, state) = (Arc::clone(&self.hub), Arc::clone(&self.state));
                let (notices, project) = (Arc::clone(&self.notices), self.project);
                let (id, title) = (self.meeting, format!("Meeting \"{title}\" ended"));
                // Its own task: the live one must go on to answer the stop.
                tokio::spawn(async move {
                    match end(&hub, &state, Some(id)).await {
                        Ok(_) => {
                            let body = "No speech for 15 minutes. The transcript is saved.";
                            show(&notices, project, title, body);
                        }
                        // The user ended it at the same moment, or `end` has logged why.
                        Err(e) => tracing::warn!("a quiet meeting was not ended cleanly: {e}"),
                    }
                });
                return;
            }
        };
        let title = format!("Meeting \"{title}\" is still live");
        show(&self.notices, self.project, title, body);
    }
}

/// Ends the live meeting; with `only`, not another one that started meanwhile.
async fn end(hub: &Hub, state: &Mutex<State>, only: Option<Ulid>) -> Result<Meeting, MeetingError> {
    let (done, stopped) = oneshot::channel();
    let id = {
        let mut state = lock(state);
        if state.busy {
            return Err(refused(CHANGING));
        }
        let running = (state.running.as_ref())
            .filter(|running| only.is_none_or(|id| id == running.meeting.id))
            .ok_or_else(|| refused(NO_MEETING_LIVE))?;
        let id = running.meeting.id;
        let _ = running.commands.send(Command::Stop(done));
        state.busy = true;
        id
    };
    let _busy = Busy(state);
    // No answer means the task ended early, so text may be missing.
    let saved = stopped.await.unwrap_or(false);
    {
        let mut state = lock(state);
        state.running = None;
        set_status(hub, &mut state, MeetingStatus::default());
    }
    // If this fails, the row stays live until the next daemon start marks it interrupted.
    // The user gets the error; that is accepted.
    let ended = hub.store().end_meeting(id, crate::server::now_ms());
    let _ = (hub.events).send(Event::MeetingStatus(MeetingStatus::default()));
    let ended = ended?;
    if !saved {
        tracing::error!("a meeting ended, but its last text could not be saved");
        return Err(refused(
            "The meeting ended, but its last text could not be saved.",
        ));
    }
    Ok(ended)
}

async fn blocking<T: Send + 'static>(
    what: &str,
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, MeetingError> {
    match tokio::task::spawn_blocking(work).await {
        Ok(result) => result.map_err(MeetingError::State),
        Err(e) => Err(MeetingError::State(format!("{what} failed: {e}"))),
    }
}

/// Clears `busy` however the start or stop ends.
struct Busy<'a>(&'a Mutex<State>);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        lock(self.0).busy = false;
    }
}

impl Meetings {
    pub fn new(hub: Arc<Hub>, secrets: Arc<dyn SecretStore>) -> Self {
        Self {
            hub,
            secrets,
            devices: audio::open_devices(),
            url: stream::provider_url(),
            state: Arc::default(),
            notices: Arc::default(),
            limits: LIMITS,
        }
    }

    /// From now on a meeting that looks forgotten is said with `notifier`.
    pub fn notify_with(&self, notifier: Arc<dyn Notifier>, settings: Arc<SettingsHolder>) {
        let _ = self.notices.set((notifier, settings));
    }

    pub fn status(&self) -> MeetingStatus {
        lock(&self.state).status.clone()
    }

    async fn key(&self) -> Result<Option<Secret>, MeetingError> {
        let secrets = Arc::clone(&self.secrets);
        blocking("the key store", move || {
            secrets.get(SONIOX).map_err(|e| e.to_string())
        })
        .await
    }

    pub async fn devices(&self) -> Result<AudioDevices, MeetingError> {
        let devices = Arc::clone(&self.devices);
        let available = devices.available();
        let (outputs, inputs) = blocking("the audio device", move || devices.list()).await?;
        Ok(AudioDevices {
            available,
            outputs,
            inputs,
            has_key: self.key().await?.is_some(),
        })
    }

    /// An empty key deletes the stored one. A live meeting takes a new key over.
    pub async fn set_key(&self, key: Secret) -> Result<(), MeetingError> {
        let secrets = Arc::clone(&self.secrets);
        let key = Secret(key.0.trim().to_owned());
        let stored = key.clone();
        blocking("the key store", move || {
            let result = if stored.0.is_empty() {
                secrets.delete(SONIOX)
            } else {
                secrets.set(SONIOX, &stored)
            };
            result.map_err(|e| e.to_string())
        })
        .await?;
        let state = lock(&self.state);
        if let Some(running) = &state.running
            && !state.busy
            && !key.0.is_empty()
        {
            let _ = running.commands.send(Command::Key(key));
        }
        Ok(())
    }

    async fn needed_key(&self) -> Result<Secret, MeetingError> {
        (self.key().await?).ok_or_else(|| refused("Add the Soniox API key first."))
    }

    pub async fn test_key(&self) -> Result<(), MeetingError> {
        let key = self.needed_key().await?;
        (stream::test_key(&self.url, &key).await).map_err(MeetingError::State)
    }

    /// The microphone first: opening it can switch Bluetooth headphones to their call mode,
    /// which replaces the output device.
    async fn open(
        &self,
        output: &str,
        input: &str,
    ) -> Result<(Box<dyn Audio>, Box<dyn Audio>), MeetingError> {
        let devices = Arc::clone(&self.devices);
        let (output, input) = (output.to_owned(), input.to_owned());
        blocking("the audio device", move || {
            let me = devices.open(MeetingSource::Me, &input)?;
            let client = devices.open(MeetingSource::Client, &output)?;
            Ok((client, me))
        })
        .await
    }

    /// `false`: an agent writes the summary of meeting `id` already.
    pub fn begin_summary(&self, id: Ulid) -> bool {
        lock(&self.state).summaries.insert(id)
    }

    pub fn end_summary(&self, id: Ulid) {
        lock(&self.state).summaries.remove(&id);
    }

    pub fn is_summarizing(&self, id: Ulid) -> bool {
        lock(&self.state).summaries.contains(&id)
    }

    /// With `params.record` the audio is saved in a new file in `recordings`.
    pub async fn start(
        &self,
        params: MeetingStartParams,
        recordings: &Path,
    ) -> Result<Meeting, MeetingError> {
        if !self.devices.available() {
            return Err(refused("Meetings work on Windows only."));
        }
        {
            let mut state = lock(&self.state);
            if state.closing {
                return Err(refused(CLOSING));
            }
            if state.busy {
                return Err(refused(CHANGING));
            }
            if let Some(running) = &state.running {
                return Err(MeetingError::State(format!(
                    "The meeting \"{}\" is still live. End it first.",
                    running.meeting.title
                )));
            }
            state.busy = true;
            if let Some(probe) = state.probe.take() {
                probe.task.abort();
            }
        }
        let _busy = Busy(&self.state);
        // Before the devices open, so that a missing key is refused at once.
        self.needed_key().await?;
        let (client, me) = self.open(&params.output, &params.input).await?;
        // Again: the user can change the key while the devices open.
        let key = self.needed_key().await?;
        let title = params.title.trim();
        let meeting = Meeting {
            id: Ulid::new(),
            project_id: params.project_id,
            title: if title.is_empty() { "Meeting" } else { title }.to_owned(),
            started_at: crate::server::now_ms(),
            ended_at: None,
            state: MeetingState::Live,
        };
        let recorder = if params.record {
            let now = chrono::Local::now().format("%Y-%m-%d %H%M%S");
            let recorder = Recorder::create(recordings, &format!("Meeting {now}.wav"));
            Some(recorder.map_err(|e| {
                MeetingError::State(format!(
                    "Cannot save the audio in {}: {e}",
                    recordings.display()
                ))
            })?)
        } else {
            None
        };
        // Held over the row and the spawn: a daemon stop comes before both or after both, and
        // the task's first status comes after this one.
        let mut state = lock(&self.state);
        if let Err(e) = self.add_row(&state, &meeting, recorder.as_ref()) {
            drop(state);
            if let Some(recorder) = recorder {
                recorder.discard();
            }
            return Err(e);
        }
        let live = LiveMeeting {
            meeting: meeting.clone(),
            translate: params.translate,
            output: params.output.clone(),
            input: params.input.clone(),
            sources: Vec::new(),
            recording: recorder.is_some(),
            recording_error: None,
        };
        let (commands, commands_rx) = unbounded_channel();
        let out = Out {
            hub: Arc::clone(&self.hub),
            state: Arc::clone(&self.state),
            notices: Arc::clone(&self.notices),
            meeting: meeting.id,
            project: meeting.project_id,
        };
        let setup = Setup {
            meeting: meeting.clone(),
            started: Instant::now(),
            translate: params.translate,
            output: params.output,
            input: params.input,
            client,
            me,
            devices: Arc::clone(&self.devices),
            url: self.url.clone(),
            key,
            recorder,
            limits: self.limits,
        };
        set_status(&self.hub, &mut state, MeetingStatus { live: Some(live) });
        state.running = Some(Running {
            meeting: meeting.clone(),
            commands,
            task: tokio::spawn(live::run(setup, out, commands_rx)),
        });
        Ok(meeting)
    }

    /// The row of a meeting that starts, unless it may not start any more.
    fn add_row(
        &self,
        state: &State,
        meeting: &Meeting,
        recorder: Option<&Recorder>,
    ) -> Result<(), MeetingError> {
        if state.closing {
            return Err(refused(CLOSING));
        }
        let store = self.hub.store();
        // Under the same lock as [`Meetings::unless_live`]: removed while the devices opened.
        if store.get_project(meeting.project_id)?.archived {
            return Err(refused("The workspace was removed."));
        }
        let recording = recorder.map(|r| r.path().to_string_lossy());
        store.add_meeting(meeting, recording.as_deref())?;
        Ok(())
    }

    /// Runs `remove` unless the live meeting is one of `project`'s; no meeting of it starts
    /// meanwhile. `None`: refused, the workspace would go while it records.
    pub fn unless_live<T>(&self, project: Ulid, remove: impl FnOnce() -> T) -> Option<T> {
        let state = lock(&self.state);
        let live = (state.running.as_ref()).is_some_and(|r| r.meeting.project_id == project);
        (!live).then(remove)
    }

    pub fn set(&self, params: MeetingSetParams) -> Result<(), MeetingError> {
        let state = lock(&self.state);
        if state.busy {
            return Err(refused(CHANGING));
        }
        let running = state
            .running
            .as_ref()
            .ok_or_else(|| refused(NO_MEETING_LIVE))?;
        let _ = running.commands.send(Command::Set(params));
        Ok(())
    }

    /// The title of meeting `id` changed in the store: the live one shows it too.
    pub fn rename(&self, id: Ulid, title: &str) {
        let mut state = lock(&self.state);
        if let Some(running) = &mut state.running
            && running.meeting.id == id
        {
            running.meeting.title = title.to_owned();
            let _ = running.commands.send(Command::Title(title.to_owned()));
        }
        if let Some(live) = &mut state.status.live
            && live.meeting.id == id
        {
            live.meeting.title = title.to_owned();
        }
    }

    /// Returns when every row the live meeting `id` has published is in the store, so that
    /// `meeting.get` holds all of them; an error when they could not be saved.
    pub async fn flush(&self, id: Ulid) -> Result<(), MeetingError> {
        let (done, saved) = oneshot::channel();
        {
            let state = lock(&self.state);
            let Some(running) = state.running.as_ref().filter(|r| r.meeting.id == id) else {
                return Ok(());
            };
            let _ = running.commands.send(Command::Flush(done));
        }
        // No answer means the task has ended: it saved what it could, and a stop reports the rest.
        if saved.await.unwrap_or(true) {
            Ok(())
        } else {
            Err(refused("The meeting's last text could not be saved."))
        }
    }

    pub async fn stop(&self) -> Result<Meeting, MeetingError> {
        end(&self.hub, &self.state, None).await
    }

    /// The daemon stops: final text is saved, and the next start marks the meeting interrupted.
    pub async fn shutdown(&self) {
        let running = {
            let mut state = lock(&self.state);
            state.closing = true;
            state.running.take()
        };
        if let Some(Running { commands, task, .. }) = running {
            drop(commands);
            if tokio::time::timeout(SHUTDOWN_WAIT, task).await.is_err() {
                tracing::warn!("the live meeting did not stop in time");
            }
        }
    }

    pub async fn probe(&self, params: MeetingProbeParams) -> Result<(), MeetingError> {
        let newest = {
            let mut state = lock(&self.state);
            let live = state.busy || state.running.is_some();
            let same = state.probe.as_ref().is_some_and(|p| {
                p.output == params.output && p.input == params.input && !p.task.is_finished()
            });
            if let Some(probe) = &state.probe
                && params.on
                && same
                && !live
            {
                *lock(&probe.until) = Instant::now() + PROBE_LEASE;
                return Ok(());
            }
            state.probes += 1;
            if let Some(probe) = state.probe.take() {
                probe.task.abort();
            }
            if !params.on || live {
                return Ok(());
            }
            state.probes
        };
        let (mut client, mut me) = self.open(&params.output, &params.input).await?;
        // A later call or a meeting may have come while the devices were opening.
        let mut state = lock(&self.state);
        if state.probes != newest || state.busy || state.running.is_some() {
            return Ok(());
        }
        let until = Arc::new(Mutex::new(Instant::now() + PROBE_LEASE));
        let (hub, lease) = (Arc::clone(&self.hub), Arc::clone(&until));
        let task = tokio::spawn(async move {
            let mut tick = tokio::time::interval(PROBE_EVERY);
            while Instant::now() < *lock(&lease) {
                tick.tick().await;
                let (Ok(client), Ok(me)) = (client.take(), me.take()) else {
                    return;
                };
                let _ = hub.events.send(Event::MeetingLevel(MeetingLevel {
                    client: loudness(&client),
                    me: loudness(&me),
                }));
            }
        });
        // The newest call took the old probe, so there is none to stop.
        state.probe = Some(Probe {
            output: params.output,
            input: params.input,
            until,
            task: task.abort_handle(),
        });
        Ok(())
    }
}

fn loudness(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
}

#[cfg(test)]
mod tests;
