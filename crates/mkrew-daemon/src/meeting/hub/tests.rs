use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};

use mkrew_store::Store;
use tokio::io::AsyncReadExt;
use tokio::net::TcpListener;

use super::*;
use crate::db::secret::MemoryStore;
use crate::meeting::audio::FakeDevices;

/// Fake devices whose `open` waits until the test lets it through.
#[derive(Default)]
struct Gate {
    opening: AtomicUsize,
    open: AtomicBool,
    /// One clone per device that is open.
    held: Arc<()>,
}

struct Held {
    audio: Box<dyn Audio>,
    _held: Arc<()>,
}

impl Audio for Held {
    fn take(&mut self) -> Result<Vec<f32>, String> {
        self.audio.take()
    }
}

impl Devices for Gate {
    fn available(&self) -> bool {
        true
    }
    fn list(&self) -> Result<(Vec<String>, Vec<String>), String> {
        Ok(Default::default())
    }
    fn open(&self, source: MeetingSource, name: &str) -> Result<Box<dyn Audio>, String> {
        self.opening.fetch_add(1, SeqCst);
        let end = Instant::now() + Duration::from_secs(20);
        while !self.open.load(SeqCst) && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(5));
        }
        Ok(Box::new(Held {
            audio: FakeDevices::default().open(source, name)?,
            _held: Arc::clone(&self.held),
        }))
    }
}

impl Gate {
    async fn entered(&self) {
        let end = Instant::now() + Duration::from_secs(20);
        while self.opening.load(SeqCst) == 0 {
            assert!(Instant::now() < end, "no device was opened");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }
}

struct Setup {
    meetings: Arc<Meetings>,
    gate: Arc<Gate>,
    secrets: Arc<MemoryStore>,
    project: Ulid,
    dir: tempfile::TempDir,
}

fn setup(url: &str) -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
    let project = store.add_project(dir.path(), Some("repo")).unwrap().id;
    let (gate, secrets) = (Arc::new(Gate::default()), Arc::new(MemoryStore::default()));
    secrets.set(SONIOX, &Secret("old".into())).unwrap();
    let meetings = Meetings {
        hub: Arc::new(Hub::new(store)),
        secrets: Arc::clone(&secrets) as Arc<dyn SecretStore>,
        devices: Arc::clone(&gate) as Arc<dyn Devices>,
        url: url.into(),
        state: Arc::default(),
    };
    Setup {
        meetings: Arc::new(meetings),
        gate,
        secrets,
        project,
        dir,
    }
}

impl Setup {
    fn recordings(&self) -> std::path::PathBuf {
        self.dir.path().join("recordings")
    }

    fn start(&self) -> JoinHandle<Result<Meeting, MeetingError>> {
        let meetings = Arc::clone(&self.meetings);
        let params = MeetingStartParams {
            project_id: self.project,
            title: "t".into(),
            output: String::new(),
            input: String::new(),
            translate: false,
            record: true,
        };
        let folder = self.recordings();
        tokio::spawn(async move { meetings.start(params, &folder).await })
    }

    fn probe(&self, on: bool) -> JoinHandle<Result<(), MeetingError>> {
        let meetings = Arc::clone(&self.meetings);
        let params = MeetingProbeParams {
            on,
            ..Default::default()
        };
        tokio::spawn(async move { meetings.probe(params).await })
    }
}

#[tokio::test]
async fn a_key_changed_while_the_devices_open_is_used() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let setup = setup(&format!("ws://{}", listener.local_addr().unwrap()));
    let start = setup.start();
    setup.gate.entered().await;
    setup.secrets.set(SONIOX, &Secret("new".into())).unwrap();
    setup.gate.open.store(true, SeqCst);
    start.await.unwrap().unwrap();
    let head = async {
        let (mut tcp, _) = listener.accept().await.unwrap();
        let mut head = Vec::new();
        while !head.windows(4).any(|w| w == b"\r\n\r\n") {
            assert!(tcp.read_buf(&mut head).await.unwrap() > 0);
        }
        String::from_utf8(head).unwrap().to_lowercase()
    };
    let head = tokio::time::timeout(Duration::from_secs(10), head);
    assert!(
        head.await
            .unwrap()
            .contains("authorization: bearer new\r\n")
    );
    setup.meetings.shutdown().await;
}

#[tokio::test]
async fn a_daemon_stop_refuses_a_start_that_is_opening_devices() {
    let setup = setup("ws://127.0.0.1:1");
    let start = setup.start();
    setup.gate.entered().await;
    setup.meetings.shutdown().await;
    setup.gate.open.store(true, SeqCst);
    assert!(start.await.unwrap().is_err());
    let rows = setup.meetings.hub.store().meetings(setup.project, None);
    assert_eq!(rows.unwrap(), []);
    let left = setup.recordings().read_dir().unwrap().count();
    assert_eq!(left, 0, "no audio file of a meeting that never was");
    assert!(setup.start().await.unwrap().is_err());
}

#[tokio::test]
async fn a_probe_ended_while_it_opens_leaves_nothing_open() {
    let setup = setup("ws://127.0.0.1:1");
    let on = setup.probe(true);
    setup.gate.entered().await;
    setup.probe(false).await.unwrap().unwrap();
    setup.gate.open.store(true, SeqCst);
    on.await.unwrap().unwrap();
    assert!(lock(&setup.meetings.state).probe.is_none());
    assert_eq!(Arc::strong_count(&setup.gate.held), 1);
}
