//! One origin, one token, and the error classes both hosts share.
//!
//! Nothing here sends a request twice, and ureq (3.4) has no retry of its own: a pooled
//! connection is probed before use, and a failure on it is reported.

use std::fmt::Write as _;
use std::time::{Duration, Instant};

use mkrew_protocol::Secret;
use serde_json::Value;
use ureq::config::Config;
use ureq::http::{self, HeaderMap, Uri};
use ureq::tls::{RootCerts, TlsConfig};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{ConnectionDetails, Connector, DefaultConnector, NextTimeout};
use ureq::{AsSendBody, Body};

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
    pub status: u16,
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
    /// For the whole call, redirects included.
    total: Duration,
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
            total: TOTAL,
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
        let deadline = Instant::now() + self.total;
        // The first request has the agent's own limit; a redirect gets what is left.
        let mut left = None;
        for _ in 0..=MAX_REDIRECTS {
            let (status, headers, answer) =
                self.once(method, &url, body.as_deref(), left, intent)?;
            if !(300..400).contains(&status) {
                return self.checked(status, headers, answer, intent);
            }
            let to = headers
                .get("location")
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default();
            let next = if to.starts_with('/') {
                // Relative to scheme and authority, not to the folder of the address.
                format!("{}{to}", self.root())
            } else {
                to.to_owned()
            };
            let same_origin = next
                .strip_prefix(&self.origin)
                .is_some_and(|rest| rest.starts_with('/'));
            tracing::debug!(host = %self.host(), status, "forge answered with a redirect");
            if intent == Intent::Write || !same_origin {
                break;
            }
            url = next;
            left = Some(deadline.saturating_duration_since(Instant::now()));
        }
        Err(ForgeError::Refused(format!(
            "{} sent the request to another address; check the address of the server",
            self.host()
        )))
    }

    /// Scheme and authority of `origin`.
    fn root(&self) -> &str {
        let start = self.origin.find("://").map_or(0, |i| i + 3);
        let path = self.origin[start..].find('/');
        path.map_or(self.origin.as_str(), |i| &self.origin[..start + i])
    }

    /// Runs `request` with the agent's limits, or within `left`.
    fn run(
        &self,
        request: http::Request<impl AsSendBody>,
        left: Option<Duration>,
    ) -> Result<http::Response<Body>, ureq::Error> {
        match left {
            None => self.agent.run(request),
            Some(left) => self.agent.run(
                self.agent
                    .configure_request(request)
                    .timeout_global(Some(left))
                    .build(),
            ),
        }
    }

    fn once(
        &self,
        method: &str,
        url: &str,
        body: Option<&str>,
        left: Option<Duration>,
        intent: Intent,
    ) -> Result<(u16, HeaderMap, Value)> {
        // ureq's own log redacts both of these headers. `ureq_proto` dumps the raw request at
        // `trace`, so the daemon caps it (`quiet_libraries` in main.rs).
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
            self.run(request.body(()).map_err(invalid)?, left)
        } else {
            // A write without a body still says `Content-Length: 0`.
            let body = body.unwrap_or_default();
            self.run(request.body(body).map_err(invalid)?, left)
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
            return Ok(Reply {
                status,
                headers,
                body,
            });
        }
        let host = self.host();
        tracing::debug!(%host, status, "forge answered");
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

    /// A write counts only when its 2xx answer has `key`, as the host documents it: a proxy may
    /// answer with a page of its own, and then nothing is known.
    pub(super) fn wrote(&self, reply: &Reply, key: &str) -> Result<()> {
        if reply.body.get(key).is_none_or(Value::is_null) {
            return Err(ForgeError::Lost(self.host()));
        }
        Ok(())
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
                if e.downcast_ref::<NotSent>()
                    .is_some_and(|n| is_certificate(&n.0))
                {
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

/// The server's certificate was refused; other TLS failures say nothing about trust.
fn is_certificate(error: &ureq::Error) -> bool {
    let tls = match error {
        ureq::Error::Rustls(e) => Some(e),
        ureq::Error::Io(e) => e.get_ref().and_then(|e| e.downcast_ref::<rustls::Error>()),
        _ => None,
    };
    matches!(tls, Some(rustls::Error::InvalidCertificate(_)))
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

    /// Self-signed for 127.0.0.1 and made for this test only; it protects nothing.
    const TEST_CERT: &str = "\
-----BEGIN CERTIFICATE-----
MIIBrTCCAVSgAwIBAgIUBDvQ6e/8vtMtixvtF3TGdzYydDEwCgYIKoZIzj0EAwIw
GjEYMBYGA1UEAwwPbWtyZXcgdGVzdCBvbmx5MCAXDTI2MTIyNjExMTkwM1oYDzIx
MjYxMjAyMTExOTAzWjAaMRgwFgYDVQQDDA9ta3JldyB0ZXN0IG9ubHkwWTATBgcq
hkjOPQIBBggqhkjOPQMBBwNCAARFDlBtLAwYXWtt9ud2kLfCJ7Yb2MYzmfXKW0Uj
GTjnFB7Yo5jqQvRzOdSq7DsJKMlKBjWDNYbiaZ6d4aUsDdYko3YwdDAdBgNVHQ4E
FgQUWtR0ShZpojYRKxB4luUfSdisXh8wHwYDVR0jBBgwFoAUWtR0ShZpojYRKxB4
luUfSdisXh8wDwYDVR0RBAgwBocEfwAAATAMBgNVHRMBAf8EAjAAMBMGA1UdJQQM
MAoGCCsGAQUFBwMBMAoGCCqGSM49BAMCA0cAMEQCIHfHTjXU50E/n9JuT8/wOkLF
gk0U3Do31UT7Gj/93u7kAiBZ6AUo+/WfyLK4M8i8yNJoJrTiNGV3SLpCnXuM5nbJ
7Q==
-----END CERTIFICATE-----
";
    const TEST_KEY: &str = "\
-----BEGIN PRIVATE KEY-----
MIGHAgEAMBMGByqGSM49AgEGCCqGSM49AwEHBG0wawIBAQQgMMJHm5Mwbm1a2UT0
/ce/ouXw2nYbvytd2aQ0+bJScFehRANCAARFDlBtLAwYXWtt9ud2kLfCJ7Yb2MYz
mfXKW0UjGTjnFB7Yo5jqQvRzOdSq7DsJKMlKBjWDNYbiaZ6d4aUsDdYk
-----END PRIVATE KEY-----
";

    #[test]
    fn a_certificate_this_computer_does_not_trust_is_untrusted() {
        use rustls::pki_types::pem::PemObject;
        use rustls::pki_types::{CertificateDer, PrivateKeyDer};

        let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
        let config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from_pem_slice(TEST_CERT.as_bytes()).unwrap()],
                PrivateKeyDer::from_pem_slice(TEST_KEY.as_bytes()).unwrap(),
            )
            .unwrap();
        let config = std::sync::Arc::new(config);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut tls = rustls::ServerConnection::new(config.clone()).unwrap();
                // Ends with the client's alert.
                let _ = tls.complete_io(&mut stream);
                let _ = tls.complete_io(&mut stream);
            }
        });
        let error = http(&url)
            .send("POST", "/x", Some(json!({})), Intent::Write)
            .unwrap_err();
        assert!(matches!(error, ForgeError::Untrusted(_)), "{error:?}");
    }

    #[test]
    fn a_server_that_speaks_no_tls_is_offline_not_untrusted() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("https://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = std::io::Read::read(&mut stream, &mut [0; 4096]);
                let _ = std::io::Write::write_all(&mut stream, b"HTTP/1.1 400 X\r\n\r\n");
            }
        });
        let error = http(&url).get("/x").unwrap_err();
        assert!(matches!(error, ForgeError::Offline(_)), "{error:?}");
    }

    #[test]
    fn a_relative_redirect_starts_at_the_server_not_at_the_folder() {
        let host = Host::start(|asked| match asked.path.as_str() {
            "/gitlab/old" => Say::Head(302, vec![("location", "/gitlab/new".into())], json!({})),
            "/gitlab/away" => Say::Head(302, vec![("location", "/other".into())], json!({})),
            _ => Say::Json(200, json!({})),
        });
        let http = http(&format!("{}/gitlab", host.url));
        http.get("/old").unwrap();
        assert!(matches!(http.get("/away"), Err(ForgeError::Refused(_))));
        let paths: Vec<String> = host.asked().into_iter().map(|a| a.path).collect();
        assert_eq!(paths, ["/gitlab/old", "/gitlab/new", "/gitlab/away"]);
    }

    #[test]
    fn redirects_share_one_time_limit() {
        let host = Host::start(|asked| {
            std::thread::sleep(Duration::from_millis(400));
            match asked.path.as_str() {
                "/a" => Say::Head(302, vec![("location", "/b".into())], json!({})),
                _ => Say::Json(200, json!({})),
            }
        });
        let mut http = http(&host.url);
        http.total = Duration::from_millis(600);
        assert!(matches!(http.get("/a"), Err(ForgeError::Offline(_))));
    }

    #[derive(Clone, Default)]
    struct Log(std::sync::Arc<std::sync::Mutex<Vec<u8>>>);

    impl std::io::Write for Log {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn the_log_names_host_status_and_field_but_nothing_private() {
        let log = Log::default();
        let writer = log.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_ansi(false)
            .with_max_level(tracing::Level::DEBUG)
            .with_writer(move || writer.clone())
            .finish();
        let host = Host::start(|_| Say::Json(404, json!({"message": "private-body"})));
        let http = http(&host.url);
        tracing::subscriber::with_default(subscriber, || {
            // With a second dispatcher, tracing never caches another thread's "nobody listens".
            let _second = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
            http.get("/private-path?q=private-query").unwrap_err();
            crate::forge::field::<u32>("h.example", &json!({"a": "private-value"}), "a")
                .unwrap_err();
        });
        let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
        let ours: String = log
            .lines()
            .filter(|line| line.contains("mkrew_daemon::forge"))
            .collect();
        for wanted in ["127.0.0.1", "404", "h.example", "field=a"] {
            assert!(ours.contains(wanted), "{wanted}: {log}");
        }
        for secret in ["private-", "tok-123"] {
            assert!(!ours.contains(secret), "{secret}: {log}");
        }
    }
}
