//! One origin, one token, and the error classes both hosts share.
//!
//! Nothing here sends a request twice, and ureq (3.4) has no retry of its own: a pooled
//! connection is probed before use, and a failure on it is reported.

use std::fmt::Write as _;
use std::time::Duration;

use mkrew_protocol::Secret;
use serde_json::Value;
use ureq::config::Config;
use ureq::http::{self, HeaderMap, Uri};
use ureq::tls::{RootCerts, TlsConfig};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{ConnectionDetails, Connector, DefaultConnector, NextTimeout};

use super::{ForgeError, Result, unreadable};

const CONNECT: Duration = Duration::from_secs(10);
const TOTAL: Duration = Duration::from_secs(30);
const MAX_BODY: u64 = 20 * 1024 * 1024;
const MAX_REDIRECTS: usize = 3;

pub enum Auth {
    /// GitHub.
    Bearer(Secret),
    /// GitLab.
    PrivateToken(Secret),
}

/// Whether a lost answer may have changed something. A GraphQL query is a POST that reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Read,
    Write,
}

pub struct Reply {
    pub headers: HeaderMap,
    pub body: Value,
}

/// Bodies never reach a log, so `Debug` shows none.
impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reply")
    }
}

pub struct Http {
    agent: ureq::Agent,
    origin: String,
    auth: Auth,
}

/// A failure before the first byte of the request: name lookup, connect, TLS handshake.
/// ureq's own errors do not tell these apart from a cut after sending.
#[derive(Debug, thiserror::Error)]
#[error("not sent: {0}")]
struct NotSent(ureq::Error);

fn not_sent(error: ureq::Error) -> ureq::Error {
    ureq::Error::Other(Box::new(NotSent(error)))
}

/// ureq's own resolver or connector, marking what they fail with as [`NotSent`].
#[derive(Debug, Default)]
struct Marked<T>(T);

impl Resolver for Marked<DefaultResolver> {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        self.0.resolve(uri, config, timeout).map_err(not_sent)
    }
}

impl Connector for Marked<DefaultConnector> {
    type Out = <DefaultConnector as Connector>::Out;

    fn connect(
        &self,
        details: &ConnectionDetails<'_>,
        chained: Option<()>,
    ) -> Result<Option<Self::Out>, ureq::Error> {
        self.0.connect(details, chained).map_err(not_sent)
    }
}

/// The origin a token may go to: https, or http on this computer (tests).
pub fn origin(url: &str) -> Result<String, String> {
    let url = url.trim().trim_end_matches('/');
    let full = if url.contains("://") {
        url.to_owned()
    } else {
        format!("https://{url}")
    };
    let bad = || "Enter the address of the server.".to_owned();
    let uri: Uri = full.parse().map_err(|_| bad())?;
    let (Some(scheme), Some(authority)) = (uri.scheme_str(), uri.authority()) else {
        return Err(bad());
    };
    let host = uri.host().unwrap_or_default();
    if host.is_empty() {
        return Err(bad());
    }
    let loopback = host == "127.0.0.1" || host == "localhost";
    if !(scheme == "https" || scheme == "http" && loopback) {
        return Err("The address must start with https://, so the token stays private.".into());
    }
    if authority.as_str().contains('@') || uri.query().is_some() {
        return Err("Enter only the address, without a user name or a query.".into());
    }
    // The path of an install below a folder keeps its case.
    Ok(format!(
        "{scheme}://{}{}",
        authority.as_str().to_ascii_lowercase(),
        uri.path().trim_end_matches('/')
    ))
}

/// One part of a URL: everything but `A-Z a-z 0-9 - . _ ~` is percent-encoded.
pub fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(byte));
        } else {
            // Writing to a `String` cannot fail.
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

impl Http {
    pub fn new(base_url: &str, auth: Auth) -> Result<Self> {
        let origin = origin(base_url).map_err(ForgeError::Refused)?;
        let mut config = ureq::Agent::config_builder()
            .tls_config(
                TlsConfig::builder()
                    .root_certs(RootCerts::PlatformVerifier)
                    .build(),
            )
            .timeout_connect(Some(CONNECT))
            .timeout_global(Some(TOTAL))
            .http_status_as_error(false)
            // Followed by hand, for reads on the same origin only.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .user_agent(concat!("mkrew/", env!("CARGO_PKG_VERSION")));
        // A proxy of the environment would read the token of a plain-http request.
        if origin.starts_with("http://") {
            config = config.proxy(None);
        }
        let agent = ureq::Agent::with_parts(
            config.build(),
            Marked(DefaultConnector::default()),
            Marked(DefaultResolver::default()),
        );
        Ok(Self {
            agent,
            origin,
            auth,
        })
    }

    pub fn host(&self) -> String {
        mkrew_core::forge::host_of(&self.origin).to_owned()
    }

    pub fn get(&self, path: &str) -> Result<Reply> {
        self.send("GET", path, None, Intent::Read)
    }

    /// `path` starts with `/`.
    pub fn send(
        &self,
        method: &str,
        path: &str,
        body: Option<Value>,
        intent: Intent,
    ) -> Result<Reply> {
        let body = body.map(|b| b.to_string());
        let mut url = format!("{}{path}", self.origin);
        for _ in 0..=MAX_REDIRECTS {
            let (status, headers, answer) = self.once(method, &url, body.as_deref(), intent)?;
            if !(300..400).contains(&status) {
                return self.checked(status, headers, answer, intent);
            }
            let to = headers
                .get("location")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            let next = if to.starts_with('/') {
                format!("{}{to}", self.origin)
            } else {
                to.to_owned()
            };
            let same_origin = next
                .strip_prefix(&self.origin)
                .is_some_and(|rest| rest.starts_with('/'));
            if intent == Intent::Write || !same_origin {
                break;
            }
            url = next;
        }
        Err(ForgeError::Refused(format!(
            "{} sent the request to another address; check the address of the server",
            self.host()
        )))
    }

    fn once(
        &self,
        method: &str,
        url: &str,
        body: Option<&str>,
        intent: Intent,
    ) -> Result<(u16, HeaderMap, Value)> {
        // ureq's debug log redacts both of these headers.
        let (name, token) = match &self.auth {
            Auth::Bearer(token) => ("authorization", format!("Bearer {}", token.0)),
            Auth::PrivateToken(token) => ("private-token", token.0.clone()),
        };
        let mut request = http::Request::builder()
            .method(method)
            .uri(url)
            .header(name, token)
            .header("accept", "application/json");
        if body.is_some() {
            request = request.header("content-type", "application/json");
        }
        let invalid = |_| ForgeError::Refused("the request has an invalid address or token".into());
        let answer = if method == "GET" && body.is_none() {
            self.agent.run(request.body(()).map_err(invalid)?)
        } else {
            // A write without a body still says `Content-Length: 0`.
            self.agent
                .run(request.body(body.unwrap_or_default()).map_err(invalid)?)
        };
        let mut answer = answer.map_err(|e| self.transport(&e, intent))?;
        let status = answer.status().as_u16();
        let headers = answer.headers().clone();
        let bytes = answer
            .body_mut()
            .with_config()
            .limit(MAX_BODY)
            .read_to_vec()
            .map_err(|e| self.transport(&e, intent))?;
        // An error page may be HTML; a good answer that is not JSON fails where it is read.
        Ok((
            status,
            headers,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        ))
    }

    fn checked(
        &self,
        status: u16,
        headers: HeaderMap,
        body: Value,
        intent: Intent,
    ) -> Result<Reply> {
        if (200..300).contains(&status) {
            return Ok(Reply { headers, body });
        }
        let host = self.host();
        let header = |name: &str| headers.get(name).and_then(|v| v.to_str().ok());
        Err(match status {
            401 => ForgeError::SignedOut(host),
            403 | 429 if status == 429 || spent(&headers) || header("retry-after").is_some() => {
                self.limited(&headers)
            }
            409 => ForgeError::HeadMoved,
            500.. if intent == Intent::Write => ForgeError::Lost(host),
            500.. => ForgeError::Offline(host),
            _ => ForgeError::Refused(
                reason(&body).unwrap_or_else(|| format!("{host} answered {status}")),
            ),
        })
    }

    /// The rate limit the headers of an answer describe; a minute when they name no end.
    pub(super) fn limited(&self, headers: &HeaderMap) -> ForgeError {
        let seconds = |name: &str| {
            headers
                .get(name)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<i64>().ok())
        };
        let until = seconds("retry-after")
            .map(|s| crate::server::now_ms().saturating_add(s.saturating_mul(1000)))
            .or_else(|| {
                seconds("x-ratelimit-reset")
                    .or_else(|| seconds("ratelimit-reset"))
                    .map(|s| s.saturating_mul(1000))
            })
            .unwrap_or_else(|| crate::server::now_ms() + 60_000);
        ForgeError::Limited {
            host: self.host(),
            until,
        }
    }

    fn transport(&self, error: &ureq::Error, intent: Intent) -> ForgeError {
        use ureq::Error;
        let host = self.host();
        tracing::debug!(%host, "forge request failed: {error}");
        match error {
            Error::Other(e) if e.is::<NotSent>() => {
                if e.downcast_ref::<NotSent>().is_some_and(|n| is_tls(&n.0)) {
                    ForgeError::Untrusted(host)
                } else {
                    ForgeError::Offline(host)
                }
            }
            _ if intent == Intent::Write => ForgeError::Lost(host),
            Error::BodyExceedsLimit(_) => unreadable(&host, "size"),
            _ => ForgeError::Offline(host),
        }
    }
}

/// No request is left until the limit resets.
pub(super) fn spent(headers: &HeaderMap) -> bool {
    ["x-ratelimit-remaining", "ratelimit-remaining"]
        .iter()
        .any(|name| headers.get(*name).is_some_and(|v| v == "0"))
}

fn is_tls(error: &ureq::Error) -> bool {
    match error {
        ureq::Error::Rustls(_) | ureq::Error::Tls(_) => true,
        ureq::Error::Io(e) => e.get_ref().is_some_and(|e| e.is::<rustls::Error>()),
        _ => false,
    }
}

/// The host's own words: `message` (a text, or GitLab's map of lists) or `error`.
pub(super) fn reason(body: &Value) -> Option<String> {
    let message = body.get("message").or_else(|| body.get("error"))?;
    let mut text = match message {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    };
    if let Some(first) = body["errors"].get(0)
        && let Some(detail) = first.as_str().or_else(|| first["message"].as_str())
    {
        text = format!("{text}: {detail}");
    }
    Some(text.chars().take(300).collect())
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::Secret;
    use serde_json::json;

    use super::*;
    use crate::forge::fake::{Host, Say};

    fn http(url: &str) -> Http {
        Http::new(url, Auth::Bearer(Secret("tok-123".into()))).unwrap()
    }

    #[test]
    fn only_https_or_loopback_is_an_origin() {
        assert_eq!(
            origin("https://git.example.com/").unwrap(),
            "https://git.example.com"
        );
        assert_eq!(
            origin("git.example.com").unwrap(),
            "https://git.example.com"
        );
        assert_eq!(origin("http://127.0.0.1:9/").unwrap(), "http://127.0.0.1:9");
        for bad in [
            "http://git.example.com",
            "http://127.0.0.1.example.com",
            "https://u:p@git.example.com",
            "ftp://git.example.com",
            "https://git.example.com/?x=1",
            "",
        ] {
            assert!(origin(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn statuses_become_error_classes_without_the_token() {
        let cases = [
            (401, json!({}), "sign in"),
            (
                404,
                json!({"message": "404 Project Not Found"}),
                "404 Project Not Found",
            ),
            (409, json!({"message": "SHA does not match"}), "new commits"),
        ];
        for (status, body, wanted) in cases {
            let host = Host::start(move |_| Say::Json(status, body.clone()));
            let error = http(&host.url).get("/x").unwrap_err();
            assert!(error.to_string().contains(wanted), "{status}: {error}");
            assert!(!format!("{error:?}").contains("tok-123"));
        }
    }

    #[test]
    fn a_rate_limit_names_its_end() {
        let host = Host::start(|_| {
            Say::Head(
                403,
                vec![
                    ("x-ratelimit-remaining", "0".into()),
                    ("x-ratelimit-reset", "2000000000".into()),
                ],
                json!({}),
            )
        });
        let error = http(&host.url).get("/x").unwrap_err();
        assert!(
            matches!(
                error,
                ForgeError::Limited {
                    until: 2_000_000_000_000,
                    ..
                }
            ),
            "{error:?}"
        );
    }

    #[test]
    fn a_cut_write_is_lost_and_a_cut_read_is_offline() {
        let host = Host::start(|_| Say::Cut(json!(null)));
        let http = http(&host.url);
        assert!(matches!(http.get("/x"), Err(ForgeError::Offline(_))));
        assert!(matches!(
            http.send("POST", "/x", Some(json!({})), Intent::Write),
            Err(ForgeError::Lost(_))
        ));
        // The write went out once: nothing repeats it.
        assert_eq!(
            host.asked().iter().filter(|a| a.method == "POST").count(),
            1
        );
    }

    #[test]
    fn a_closed_port_is_offline_also_for_a_write() {
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let http = http(&format!("http://127.0.0.1:{port}"));
        assert!(matches!(
            http.send("POST", "/x", None, Intent::Write),
            Err(ForgeError::Offline(_))
        ));
    }

    #[test]
    fn a_redirect_to_another_host_never_gets_the_token() {
        let other = Host::start(|_| Say::Json(200, json!({})));
        let target = format!("{}/x", other.url);
        let host =
            Host::start(move |_| Say::Head(302, vec![("location", target.clone())], json!({})));
        assert!(matches!(
            http(&host.url).get("/x"),
            Err(ForgeError::Refused(_))
        ));
        assert_eq!(other.asked(), []);
    }

    #[test]
    fn a_url_part_is_percent_encoded() {
        assert_eq!(encode("a-Z_9.~"), "a-Z_9.~");
        assert_eq!(
            encode("nhóm/dự án?#%"),
            "nh%C3%B3m%2Fd%E1%BB%B1%20%C3%A1n%3F%23%25"
        );
    }

    #[test]
    fn an_origin_keeps_the_case_of_its_path() {
        assert_eq!(
            origin("HTTPS://Git.Example.com/GitLab/").unwrap(),
            "https://git.example.com/GitLab"
        );
    }

    #[test]
    fn a_redirect_on_the_same_origin_is_followed_for_a_read_only() {
        let host = Host::start(|asked| match asked.path.as_str() {
            "/old" => Say::Head(301, vec![("location", "/new".into())], json!({})),
            _ => Say::Json(200, json!({"ok": true})),
        });
        let http = http(&host.url);
        assert_eq!(http.get("/old").unwrap().body["ok"], true);
        assert!(matches!(
            http.send("POST", "/old", None, Intent::Write),
            Err(ForgeError::Refused(_))
        ));
        assert_eq!(host.asked().iter().filter(|a| a.path == "/new").count(), 1);
    }

    #[test]
    fn a_server_error_after_a_write_is_lost() {
        let host = Host::start(|_| Say::Json(502, json!({})));
        let http = http(&host.url);
        assert!(matches!(http.get("/x"), Err(ForgeError::Offline(_))));
        assert!(matches!(
            http.send("PUT", "/x", None, Intent::Write),
            Err(ForgeError::Lost(_))
        ));
    }

    #[test]
    fn a_cut_tls_handshake_sent_nothing() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                // Take the hello first, so the close is no reset of unread data.
                let _ = std::io::Read::read(&mut &stream, &mut [0; 4096]);
            }
        });
        let error = http(&url)
            .send("POST", "/x", Some(json!({})), Intent::Write)
            .unwrap_err();
        assert!(matches!(error, ForgeError::Offline(_)), "{error:?}");
    }
}
