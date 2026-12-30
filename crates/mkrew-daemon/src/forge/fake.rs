//! A loopback host that answers from a script and records what it was asked.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone, PartialEq)]
pub struct Asked {
    pub method: String,
    pub path: String,
    pub headers: String,
    pub body: serde_json::Value,
}

/// What to answer; `Cut` handles the request and closes without an answer.
pub enum Say {
    Json(u16, serde_json::Value),
    Head(u16, Vec<(&'static str, String)>, serde_json::Value),
    /// Answers, and stops listening before the answer goes out: the next request finds no host.
    Away(u16, serde_json::Value),
    Cut(#[allow(dead_code, reason = "says what was lost; never sent")] serde_json::Value),
    /// Answers as `.1` after `.0`; the script answers other requests meanwhile.
    #[allow(dead_code, reason = "of the sandbox's fake hosts only")]
    Late(std::time::Duration, Box<Say>),
}

type Script = dyn FnMut(&Asked) -> Say + Send;

/// `leave` asks the listener to close; `gone` says it has.
#[derive(Default)]
struct Door {
    leave: AtomicBool,
    gone: AtomicBool,
}

pub struct Host {
    pub url: String,
    asked: Arc<Mutex<Vec<Asked>>>,
    script: Arc<Mutex<Box<Script>>>,
    door: Arc<Door>,
}

impl Host {
    pub fn start(script: impl FnMut(&Asked) -> Say + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let host = Self {
            url,
            asked: Arc::default(),
            script: Arc::new(Mutex::new(Box::new(script))),
            door: Arc::default(),
        };
        host.serve(listener);
        host
    }

    fn serve(&self, listener: TcpListener) {
        let (log, script) = (Arc::clone(&self.asked), Arc::clone(&self.script));
        let door = Arc::clone(&self.door);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                if door.leave.load(Ordering::SeqCst) {
                    break;
                }
                let (log, script) = (Arc::clone(&log), Arc::clone(&script));
                let door = Arc::clone(&door);
                std::thread::spawn(move || answer(stream, &log, &script, &door));
            }
            drop(listener);
            door.gone.store(true, Ordering::SeqCst);
        });
    }

    /// Listens again after [`Say::Away`].
    pub fn back(&self) {
        let address = self.url.trim_start_matches("http://");
        self.door.leave.store(false, Ordering::SeqCst);
        self.door.gone.store(false, Ordering::SeqCst);
        self.serve(TcpListener::bind(address).unwrap());
    }

    pub fn asked(&self) -> Vec<Asked> {
        self.asked.lock().unwrap().clone()
    }
}

fn answer(stream: TcpStream, log: &Mutex<Vec<Asked>>, script: &Mutex<Box<Script>>, door: &Door) {
    let mut reader = BufReader::new(&stream);
    let mut first = String::new();
    if reader.read_line(&mut first).unwrap_or(0) == 0 {
        return;
    }
    let mut headers = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line.trim().is_empty() {
            break;
        }
        let lower = line.to_ascii_lowercase();
        if let Some(value) = lower.strip_prefix("content-length:") {
            length = value.trim().parse().unwrap();
        }
        headers.push_str(&lower);
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let mut words = first.split_whitespace();
    let asked = Asked {
        method: words.next().unwrap().into(),
        path: words.next().unwrap().into(),
        headers,
        body: serde_json::from_slice(&body).unwrap_or(serde_json::Value::Null),
    };
    let mut say = (script.lock().unwrap())(&asked);
    log.lock().unwrap().push(asked);
    // The lock of the script is let go by now.
    while let Say::Late(wait, then) = say {
        std::thread::sleep(wait);
        say = *then;
    }
    let (status, extra, value) = match say {
        Say::Json(status, value) => (status, Vec::new(), value),
        Say::Head(status, extra, value) => (status, extra, value),
        Say::Away(status, value) => {
            door.leave.store(true, Ordering::SeqCst);
            // Wakes the listener, which then closes.
            drop(TcpStream::connect(stream.local_addr().unwrap()));
            while !door.gone.load(Ordering::SeqCst) {
                std::thread::yield_now();
            }
            (status, Vec::new(), value)
        }
        Say::Cut(_) => return,
        Say::Late(..) => unreachable!("waited for above"),
    };
    let text = value.to_string();
    let mut out = format!(
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n",
        text.len()
    );
    for (name, value) in extra {
        out.push_str(&format!("{name}: {value}\r\n"));
    }
    out.push_str("\r\n");
    out.push_str(&text);
    let _ = (&stream).write_all(out.as_bytes());
}
