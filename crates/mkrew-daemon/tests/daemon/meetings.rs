//! Meetings against a fake provider and a fake audio device (spec 2026-12-23 section 12).

use std::net::TcpListener;

use futures_util::{SinkExt, StreamExt};
use mkrew_protocol::{
    AudioDevices, Glossary, GlossarySaveParams, Meeting, MeetingDetail, MeetingInfoParams,
    MeetingListParams, MeetingProbeParams, MeetingRef, MeetingSetKeyParams, MeetingStartParams,
    MeetingState, MeetingStatus, ProjectRef, Secret, SummaryState, Term,
};
use tokio_tungstenite::accept_async;
use tokio_tungstenite::tungstenite::Message as Ws;

use super::*;

const SPOKEN: &str = "zebra-rollback";
const KEY: &str = "secret-key-123";

/// Says one translated sentence on every client stream.
fn provider() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            while let Ok((tcp, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut socket = accept_async(tcp).await.unwrap();
                    let start = socket.next().await.unwrap().unwrap().into_text().unwrap();
                    let mut say = start.contains("diarization").then(|| {
                        format!(
                            r#"{{"tokens":[{{"text":"{SPOKEN}","is_final":true,"start_ms":0,"end_ms":90,
                            "speaker":"1"}},{{"text":"khôi phục","is_final":true,
                            "translation_status":"translation"}}]}}"#
                        )
                    });
                    while let Some(Ok(message)) = socket.next().await {
                        let answer = match message {
                            Ws::Binary(_) => match say.take() {
                                Some(text) => text,
                                None => continue,
                            },
                            Ws::Text(t) if t.is_empty() => r#"{"finished":true}"#.into(),
                            _ => r#"{"type":"pong"}"#.into(),
                        };
                        let _ = socket.send(Ws::Text(answer.into())).await;
                    }
                });
            }
        });
    });
    url
}

/// A daemon with the fake device and the provider at `url`, logging at `log`.
fn start(env: &Env, url: &str, log: &str) -> (Daemon, Client) {
    env.start_with(&[
        ("MKREW_MEETING_URL", Path::new(url)),
        ("MKREW_MEETING_AUDIO", Path::new("fake")),
        ("MKREW_LOG", Path::new(log)),
    ])
}

fn connect(env: &Env) -> Client {
    let mut client = Client::connect(&env.socket).unwrap();
    client.hello().unwrap();
    client
}

fn ask<T: serde::de::DeserializeOwned>(client: &mut Client, request: Request) -> T {
    client.call(request).into_result().unwrap()
}

fn set_key(client: &mut Client) {
    let _: () = ask(
        client,
        Request::MeetingSetKey(MeetingSetKeyParams {
            key: Secret(KEY.into()),
        }),
    );
}

fn begin(client: &mut Client, project: &Project) -> Meeting {
    set_key(client);
    ask(client, Request::MeetingStart(start_params(project)))
}

fn start_params(project: &Project) -> MeetingStartParams {
    MeetingStartParams {
        project_id: project.id,
        title: "Weekly".into(),
        output: String::new(),
        input: String::new(),
        translate: true,
        record: false,
    }
}

/// The state that ends the summary of `id`.
fn summary_end(client: &mut Client, id: Ulid) -> SummaryState {
    let event = client.wait_event_where(
        |e| matches!(e, Event::MeetingSummary(s) if s.id == id && s.state != SummaryState::Writing),
    );
    let Event::MeetingSummary(done) = event else {
        unreachable!()
    };
    done.state
}

#[test]
fn a_recorded_meeting_leaves_a_wav_that_goes_with_it() {
    let env = Env::new();
    let folder = env.dir.path().join("my recordings");
    env.write_settings(&format!(
        "[meeting]\nrecording_folder = '{}'\n",
        folder.display()
    ));
    let (_daemon, mut client) = start(&env, &provider(), "debug");
    let project = client.add_project(&env.repo());
    set_key(&mut client);
    let params = MeetingStartParams {
        record: true,
        ..start_params(&project)
    };
    let meeting: Meeting = ask(&mut client, Request::MeetingStart(params));
    let status: MeetingStatus = ask(&mut client, Request::MeetingStatus);
    assert!(status.live.unwrap().recording);
    wait_text(&mut client);
    let _: Meeting = ask(&mut client, Request::MeetingStop);
    let recording = detail(&mut client, meeting.id).recording.unwrap();
    let recording = Path::new(&recording);
    assert_eq!(recording.parent(), Some(folder.as_path()));
    let bytes = std::fs::read(recording).unwrap();
    let size = u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize;
    assert_eq!(size, bytes.len() - 44, "the file is complete");
    // Both fake devices give 0.1: the mix holds both.
    let loudest = (bytes[44..].chunks(2)).map(|b| i16::from_le_bytes([b[0], b[1]]));
    assert!(loudest.max().unwrap() > 6_000);

    // The folder is away, as on an unplugged drive: the meeting still names its file.
    let away = env.dir.path().join("away");
    std::fs::rename(&folder, &away).unwrap();
    let remove = Request::MeetingRemove(MeetingRef { id: meeting.id });
    let refused = client.call(remove.clone()).into_result::<()>();
    let error = refused.unwrap_err().to_string();
    assert!(error.contains("folder is not there"), "{error}");
    std::fs::rename(&away, &folder).unwrap();
    // The text file the UI writes goes with the meeting too.
    let texts = env.data_dir().join("meetings");
    let text_dir = texts.join(meeting.id.to_string());
    std::fs::create_dir_all(&text_dir).unwrap();
    std::fs::write(text_dir.join("Meeting.txt"), SPOKEN).unwrap();
    let _: () = ask(&mut client, remove);
    assert!(!recording.exists());
    assert!(!text_dir.exists() && texts.exists());
    // Not asked for: no file.
    let plain = begin(&mut client, &project);
    let _: Meeting = ask(&mut client, Request::MeetingStop);
    assert_eq!(detail(&mut client, plain.id).recording, None);
    assert_eq!(folder.read_dir().unwrap().count(), 0);
}

#[test]
fn an_agent_writes_the_summary_of_a_finished_meeting() {
    let env = Env::new();
    let scenario = env.dir.path().join("minutes.toml");
    let steps = [
        "## Summary",
        "Agreed.",
        "## Next actions",
        "- [ ] **Me**: ship",
    ]
    .map(|text| format!("[[step]]\naction = \"print\"\ntext = \"{text}\"\n"))
    .join("\n");
    std::fs::write(&scenario, steps).unwrap();
    let (_daemon, mut client) = start(&env, &provider(), "trace");
    // The daemon seeds its sample profiles: only this one may answer here.
    let project = client.add_project(&env.repo());
    let meeting = begin(&mut client, &project);
    let summarize = Request::MeetingSummarize(MeetingRef { id: meeting.id });
    let refused = client.call(summarize.clone()).into_result::<()>();
    assert!(refused.unwrap_err().to_string().contains("End the meeting"));
    wait_text(&mut client);
    let _: Meeting = ask(&mut client, Request::MeetingStop);

    let agents = env.dir.path().join("config").join("agents");
    for file in agents.read_dir().unwrap() {
        std::fs::remove_file(file.unwrap().path()).unwrap();
    }
    let refused = client.call(summarize.clone()).into_result::<()>();
    assert!(
        refused
            .unwrap_err()
            .to_string()
            .contains("No installed agent")
    );

    env.write_oneshot_profile("minutes", &scenario);
    let _: () = ask(&mut client, summarize.clone());
    let SummaryState::Done(text) = summary_end(&mut client, meeting.id) else {
        panic!("the summary failed");
    };
    assert!(text.starts_with("## Summary") && text.contains("- [ ] **Me**: ship"));
    let kept = detail(&mut client, meeting.id);
    assert_eq!(kept.summary.as_deref(), Some(text.as_str()));
    assert!(!kept.summarizing);

    // A failure is said and keeps the summary there is.
    std::fs::write(&scenario, "[[step]]\naction = \"exit\"\ncode = 3\n").unwrap();
    // The client keeps every event: the first summary's end is not this one's.
    client.events.clear();
    let _: () = ask(&mut client, summarize);
    assert!(matches!(
        summary_end(&mut client, meeting.id),
        SummaryState::Failed(_)
    ));
    assert_eq!(detail(&mut client, meeting.id).summary, Some(text));
}

fn detail(client: &mut Client, id: Ulid) -> MeetingDetail {
    ask(client, Request::MeetingGet(MeetingRef { id }))
}

fn wait_text(client: &mut Client) {
    client.wait_event_where(
        |e| matches!(e, Event::MeetingUpdate(u) if u.segments.iter().any(|s| s.text == SPOKEN)),
    );
}

#[test]
fn a_meeting_is_transcribed_translated_and_kept() {
    let env = Env::new();
    // `trace`: the daemon must keep the WebSocket library quiet even then.
    let (mut daemon, mut client) = start(&env, &provider(), "trace");
    let project = client.add_project(&env.repo());
    let glossary = Glossary {
        description: String::new(),
        terms: vec![Term {
            source: "rollback".into(),
            target: None,
        }],
    };
    let _: Glossary = ask(
        &mut client,
        Request::GlossarySave(GlossarySaveParams {
            project_id: project.id,
            glossary: glossary.clone(),
        }),
    );
    let meeting = begin(&mut client, &project);
    wait_text(&mut client);
    // What an event showed is in `meeting.get` at once, not only after the next save.
    assert!(
        (detail(&mut client, meeting.id).segments.iter()).any(|s| s.text == SPOKEN),
        "a published segment is missing from meeting.get"
    );
    let _: () = ask(
        &mut client,
        Request::MeetingUpdateInfo(MeetingInfoParams {
            id: meeting.id,
            title: None,
            notes: Some("private-note".into()),
        }),
    );
    let ended: Meeting = ask(&mut client, Request::MeetingStop);
    assert_eq!(ended.state, MeetingState::Ended);
    let status: MeetingStatus = ask(&mut client, Request::MeetingStatus);
    assert!(status.live.is_none());

    client.stop();
    daemon.wait_exit();
    let (_daemon, mut client) = env.start();
    let detail = detail(&mut client, meeting.id);
    assert_eq!(detail.notes, "private-note");
    assert_eq!(detail.segments[0].translation.as_deref(), Some("khôi phục"));
    let found: Vec<Meeting> = ask(
        &mut client,
        Request::MeetingList(MeetingListParams {
            project_id: project.id,
            query: Some("zebra".into()),
        }),
    );
    assert_eq!(found.len(), 1);

    // Neither the key nor anything said or written is in the daemons' logs.
    let mut logged = 0;
    for file in env.data_dir().join("logs").read_dir().unwrap() {
        let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
        logged += text.len();
        for private in [KEY, SPOKEN, "khôi phục", "private-note"] {
            assert!(!text.contains(private), "{private} is in a log");
        }
    }
    assert!(logged > 0, "there is a log to check");
}

#[test]
fn only_one_meeting_is_live() {
    let env = Env::new();
    let (_daemon, mut client) = start(&env, &provider(), "debug");
    let project = client.add_project(&env.repo());
    let mut other = connect(&env);
    set_key(&mut client);

    // Two starts, then two stops, each pair without waiting in between.
    for _ in 0..2 {
        client.send(Request::MeetingStart(start_params(&project)));
        other.send(Request::MeetingStart(start_params(&project)));
        let outcomes = [client.response().1, other.response().1];
        let started: Vec<Meeting> = (outcomes.into_iter())
            .filter_map(|o| o.into_result().ok())
            .collect();
        assert_eq!(started.len(), 1);

        let refused = other.call(Request::MeetingStart(start_params(&project)));
        let error = refused.into_result::<Meeting>().unwrap_err().to_string();
        assert!(error.contains("Weekly"), "{error}");
        let removed = other.call(Request::MeetingRemove(MeetingRef { id: started[0].id }));
        assert!(removed.into_result::<()>().is_err());
        let status: MeetingStatus = ask(&mut other, Request::MeetingStatus);
        assert_eq!(status.live.unwrap().meeting.id, started[0].id);

        client.send(Request::MeetingStop);
        other.send(Request::MeetingStop);
        let outcomes = [client.response().1, other.response().1];
        let stopped = (outcomes.into_iter())
            .filter_map(|o| o.into_result::<Meeting>().ok())
            .count();
        assert_eq!(stopped, 1);
    }
}

#[test]
fn a_meeting_goes_on_without_its_window_and_is_interrupted_with_the_daemon() {
    let env = Env::new();
    let (mut daemon, mut client) = start(&env, &provider(), "debug");
    let project = client.add_project(&env.repo());
    let meeting = begin(&mut client, &project);
    drop(client);
    let mut client = connect(&env);
    let status: MeetingStatus = ask(&mut client, Request::MeetingStatus);
    assert_eq!(status.live.unwrap().meeting.id, meeting.id);
    client.stop();
    daemon.wait_exit();
    let (_daemon, mut client) = start(&env, &provider(), "debug");
    let detail = detail(&mut client, meeting.id);
    assert_eq!(detail.meeting.state, MeetingState::Interrupted);
    let status: MeetingStatus = ask(&mut client, Request::MeetingStatus);
    assert!(status.live.is_none(), "recording never starts by itself");
}

#[test]
fn a_meeting_needs_a_key() {
    let env = Env::new();
    let (_daemon, mut client) = start(&env, &provider(), "debug");
    let project = client.add_project(&env.repo());
    let refused = client.call(Request::MeetingStart(start_params(&project)));
    let error = refused.into_result::<Meeting>().unwrap_err().to_string();
    assert!(error.contains("API key"), "{error}");
    // The refused start does not block the next one.
    begin(&mut client, &project);
}

#[test]
fn the_key_is_tested_and_the_devices_are_probed() {
    let env = Env::new();
    let (_daemon, mut client) = start(&env, &provider(), "debug");
    let devices: AudioDevices = ask(&mut client, Request::MeetingDevices);
    assert!(devices.available && !devices.has_key);
    assert_eq!(devices.inputs, ["Fake microphone"]);
    set_key(&mut client);
    let devices: AudioDevices = ask(&mut client, Request::MeetingDevices);
    assert!(devices.has_key);
    let _: () = ask(&mut client, Request::MeetingTestKey);
    let _: () = ask(
        &mut client,
        Request::MeetingProbe(MeetingProbeParams {
            on: true,
            ..Default::default()
        }),
    );
    client
        .wait_event_where(|e| matches!(e, Event::MeetingLevel(l) if l.client > 0.0 && l.me > 0.0));
}

#[test]
fn a_new_title_reaches_the_live_meeting() {
    let env = Env::new();
    let (_daemon, mut client) = start(&env, &provider(), "debug");
    let project = client.add_project(&env.repo());
    let meeting = begin(&mut client, &project);
    let _: () = ask(
        &mut client,
        Request::MeetingUpdateInfo(MeetingInfoParams {
            id: meeting.id,
            title: Some(" Renamed ".into()),
            notes: None,
        }),
    );
    let status: MeetingStatus = ask(&mut client, Request::MeetingStatus);
    assert_eq!(status.live.unwrap().meeting.title, "Renamed");
    client.wait_event_where(|e| {
        matches!(e, Event::MeetingStatus(s)
            if s.live.as_ref().is_some_and(|l| l.meeting.title == "Renamed"))
    });
}

#[test]
fn a_workspace_with_a_live_meeting_is_not_removed() {
    let env = Env::new();
    let (_daemon, mut client) = start(&env, &provider(), "debug");
    let project = client.add_project(&env.repo());
    begin(&mut client, &project);
    let archive = Request::ProjectArchive(ProjectRef {
        project_id: project.id,
    });
    let refused = client.call(archive.clone()).into_result::<Project>();
    let error = refused.unwrap_err().to_string();
    assert!(error.contains("End the meeting first"), "{error}");
    let projects: Vec<Project> = ask(&mut client, Request::ProjectList);
    assert!(!projects.iter().any(|p| p.archived), "it stayed");

    let _: Meeting = ask(&mut client, Request::MeetingStop);
    let removed: Project = ask(&mut client, archive);
    assert!(removed.archived);
    let start = client.call(Request::MeetingStart(start_params(&project)));
    assert!(start.into_result::<Meeting>().is_err(), "no meeting for it");
}
