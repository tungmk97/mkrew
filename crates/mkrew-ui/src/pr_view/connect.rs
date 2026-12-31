//! The form that connects a GitHub or GitLab account.

use std::fmt;

use mkrew_protocol::db::Secret;
use mkrew_protocol::{ForgeConnectParams, ForgeKind, ForgeRepo, ForgeSetup, RepoRef, TokenSource};

use crate::text_box::Input;

/// The address and kind of the host of the remote `repo` uses.
pub fn host_of_repo(repo: &ForgeRepo) -> Option<(String, ForgeKind)> {
    let name = repo.remote.as_ref()?;
    let remote = repo.remotes.iter().find(|r| &r.name == name)?;
    let kind = if remote.host == "github.com" {
        ForgeKind::Github
    } else {
        ForgeKind::Gitlab
    };
    Some((remote.address(), kind))
}

/// The host a pane's "Connect" opens the form for: that of its account, whose address and kind
/// are `seen`. After a restart nothing says which it was, so the host of the repository's
/// remotes when they name only one. Never a guess: the token typed there is sent to that host.
/// Else why the user connects it in Settings.
pub fn pane_host(
    seen: Option<(&str, ForgeKind)>,
    repos: Result<&[ForgeRepo], &str>,
    at: &RepoRef,
) -> Result<(String, ForgeKind), String> {
    if let Some((base_url, kind)) = seen {
        return Ok((address_of(base_url).to_owned(), kind));
    }
    let repos =
        repos.map_err(|error| format!("Cannot tell the host: {error}. Connect it in Settings."))?;
    let repo = repos.iter().find(|repo| repo.at == *at);
    if let Some(repo) = repo
        && let Some(first) = repo.remotes.first()
        && repo.remotes.iter().any(|r| r.host != first.host)
    {
        return Err("The remotes are on several hosts. Connect yours in Settings.".to_owned());
    }
    repo.and_then(host_of_repo).ok_or_else(|| {
        "This repository has no remote on a host. Connect it in Settings.".to_owned()
    })
}

/// An account's address as the form is filled: without `https://`, with its port.
pub fn address_of(base_url: &str) -> &str {
    base_url.strip_prefix("https://").unwrap_or(base_url)
}

const GITHUB: &str = "https://github.com";
const NO_KEYRING_GITLAB: &str = "This system has no keyring to store the token in.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignIn {
    Token,
    /// The `gh` sign-in of this login, on github.com only.
    Gh(String),
}

/// The text fields, in the order they are drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Address,
    Token,
}

pub struct ConnectForm {
    pub kind: ForgeKind,
    pub sign_in: SignIn,
    /// GitLab's; GitHub is always github.com.
    pub address: Input,
    pub token: Input,
    /// The host the token was typed for or sent to, once an address was there.
    token_host: Option<String>,
    pub keyring: bool,
    pub gh_logins: Vec<String>,
    pub focus: Field,
    pub busy: bool,
    pub error: Option<String>,
}

/// Never prints the token: an `Input`'s own `Debug` shows its text and its undo history.
impl fmt::Debug for ConnectForm {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ConnectForm")
            .field("kind", &self.kind)
            .field("sign_in", &self.sign_in)
            .field("address", &self.address.as_str())
            .field("token", &"***")
            .field("keyring", &self.keyring)
            .field("gh_logins", &self.gh_logins)
            .field("focus", &self.focus)
            .field("busy", &self.busy)
            .field("error", &self.error)
            .finish()
    }
}

impl ConnectForm {
    /// `host` is the one to connect: github.com or `None` is GitHub, another is a GitLab.
    pub fn new(setup: &ForgeSetup, host: Option<&str>) -> ConnectForm {
        let mut form = ConnectForm {
            kind: ForgeKind::Github,
            sign_in: SignIn::Token,
            address: Input::default(),
            token: Input::default(),
            token_host: None,
            keyring: setup.keyring,
            gh_logins: setup.gh_logins.clone(),
            focus: Field::Token,
            busy: false,
            error: None,
        };
        match host.filter(|host| *host != "github.com") {
            Some(host) => {
                form.address = Input::from(host);
                form.set_kind(ForgeKind::Gitlab);
                form.focus = Field::Token;
            }
            None => form.set_kind(ForgeKind::Github),
        }
        form
    }

    pub fn set_kind(&mut self, kind: ForgeKind) {
        // A token belongs to one host: it never goes to the other.
        if self.kind != kind {
            self.token = Input::default();
            self.token_host = None;
        }
        self.kind = kind;
        self.sign_in = match (kind, self.gh_logins.first()) {
            (ForgeKind::Github, Some(login)) => SignIn::Gh(login.clone()),
            _ => SignIn::Token,
        };
        self.error = None;
        self.focus = match kind {
            ForgeKind::Gitlab if self.address.as_str().is_empty() => Field::Address,
            _ => Field::Token,
        };
    }

    /// Why there is no field for a token, on a system without a keyring.
    pub fn keyring_note(&self) -> Option<&'static str> {
        (!self.keyring).then_some(match self.kind {
            ForgeKind::Github => "This system has no keyring, so only the gh sign-in works.",
            ForgeKind::Gitlab => NO_KEYRING_GITLAB,
        })
    }

    /// "Sign in again": the account's own way, never another login of gh.
    pub fn sign_in_again(&mut self, source: TokenSource, login: &str) {
        let own = source == TokenSource::Gh && self.gh_logins.iter().any(|l| l == login);
        self.sign_in = if own {
            SignIn::Gh(login.to_owned())
        } else {
            SignIn::Token
        };
    }

    pub fn set_sign_in(&mut self, sign_in: SignIn) {
        self.sign_in = sign_in;
        self.error = None;
    }

    /// The fields on screen.
    pub fn visible(&self) -> Vec<Field> {
        let address = (self.kind == ForgeKind::Gitlab).then_some(Field::Address);
        let token = (self.sign_in == SignIn::Token && self.keyring).then_some(Field::Token);
        address.into_iter().chain(token).collect()
    }

    pub fn input(&self, field: Field) -> &Input {
        match field {
            Field::Address => &self.address,
            Field::Token => &self.token,
        }
    }

    /// A change of a field by the keyboard. A half-typed address names another host, so the
    /// token stays until the user is back in its field, or presses Connect.
    pub fn edit(&mut self, field: Field, change: impl FnOnce(&mut Input)) {
        if field == Field::Token {
            self.drop_foreign_token();
        }
        change(self.input_mut(field));
        if field == Field::Token {
            if self.token.as_str().is_empty() {
                self.token_host = None;
            } else if self.token_host.is_none() {
                // The host it was typed for, also while the address is empty later.
                self.token_host = self.host();
            }
        }
    }

    /// A token belongs to one host: it never goes to another. The dropped token's host.
    fn drop_foreign_token(&mut self) -> Option<String> {
        let host = self.host()?;
        if self.token_host.as_ref().is_none_or(|bound| *bound == host) {
            return None;
        }
        self.token = Input::default();
        self.token_host = None;
        Some(host)
    }

    /// The host the typed address names.
    fn host(&self) -> Option<String> {
        let host = authority(self.address.as_str());
        (self.kind == ForgeKind::Gitlab && !host.is_empty()).then_some(host)
    }

    pub fn input_mut(&mut self, field: Field) -> &mut Input {
        match field {
            Field::Address => &mut self.address,
            Field::Token => &mut self.token,
        }
    }

    /// The field that takes typed text, if one is on screen.
    pub fn typing(&self) -> Option<Field> {
        let visible = self.visible();
        visible
            .contains(&self.focus)
            .then_some(self.focus)
            .or_else(|| visible.first().copied())
    }

    /// No field is left in that direction: Tab goes on to the buttons.
    pub fn at_edge(&self, forward: bool) -> bool {
        let visible = self.visible();
        let edge = if forward {
            visible.last()
        } else {
            visible.first()
        };
        self.typing().as_ref() == edge
    }

    pub fn step(&mut self, forward: bool) {
        let visible = self.visible();
        let Some(at) = (self.typing()).and_then(|field| visible.iter().position(|f| *f == field))
        else {
            return;
        };
        let next = if forward {
            at + 1
        } else {
            at.saturating_sub(1)
        };
        self.focus = visible[next.min(visible.len() - 1)];
    }

    /// The keyboard came back from the buttons.
    pub fn enter(&mut self, forward: bool) {
        let visible = self.visible();
        let field = if forward {
            visible.first()
        } else {
            visible.last()
        };
        if let Some(field) = field {
            self.focus = *field;
        }
    }

    /// The request to send, or what is missing.
    pub fn build(&mut self) -> Result<ForgeConnectParams, String> {
        let foreign = (self.sign_in == SignIn::Token)
            .then(|| self.drop_foreign_token())
            .flatten();
        if let Some(host) = foreign {
            return Err(format!("Enter a token for {host}."));
        }
        let base_url = match self.kind {
            ForgeKind::Github => GITHUB.to_owned(),
            ForgeKind::Gitlab => {
                let typed = self.address.as_str().trim().trim_end_matches('/');
                if typed.is_empty() {
                    return Err("Enter the address of the server.".into());
                }
                if typed.contains("://") {
                    typed.to_owned()
                } else {
                    format!("https://{typed}")
                }
            }
        };
        let (token, gh_login) = match &self.sign_in {
            SignIn::Gh(login) => (None, Some(login.clone())),
            SignIn::Token if !self.keyring => {
                return Err(match self.kind {
                    ForgeKind::Github => "This system has no keyring. Sign in with gh first.",
                    ForgeKind::Gitlab => NO_KEYRING_GITLAB,
                }
                .into());
            }
            SignIn::Token => {
                let token = self.token.as_str().trim();
                if token.is_empty() {
                    return Err("Enter a token.".into());
                }
                (Some(Secret(token.to_owned())), None)
            }
        };
        Ok(ForgeConnectParams {
            kind: self.kind,
            base_url,
            token,
            gh_login,
        })
    }

    /// The host's page that makes a token; `None` while the address is missing.
    pub fn token_page(&self) -> Option<String> {
        match self.kind {
            ForgeKind::Github => Some(format!("{GITHUB}/settings/tokens")),
            ForgeKind::Gitlab => {
                let typed = self.address.as_str().trim().trim_end_matches('/');
                let base = match typed.split_once("://") {
                    None if !typed.is_empty() => format!("https://{typed}"),
                    Some(("http" | "https", rest)) if !rest.is_empty() => typed.to_owned(),
                    _ => return None,
                };
                Some(format!("{base}/-/user_settings/personal_access_tokens"))
            }
        }
    }

    /// Marks a connect as running; `false` while one already is.
    pub fn begin(&mut self) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        self.error = None;
        if !self.token.as_str().is_empty() {
            self.token_host = self.host();
        }
        true
    }

    /// The connect was refused: the form keeps its text.
    pub fn failed(&mut self, error: String) {
        self.busy = false;
        self.error = Some(error);
    }
}

/// The host and port an address names, in lower case and without the scheme's own port: where a
/// token would go. Unlike `host_of` it keeps another port and a whole IPv6 literal apart.
fn authority(address: &str) -> String {
    let address = address.trim().to_ascii_lowercase();
    let (scheme, rest) = address.split_once("://").unwrap_or(("https", &address));
    let named = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let port = if scheme == "http" { ":80" } else { ":443" };
    named.strip_suffix(port).unwrap_or(named).to_owned()
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{ForgeKind, ForgeRemote, ForgeSetup, TokenSource};
    use ulid::Ulid;

    use super::*;

    #[test]
    fn a_pane_opens_the_form_for_its_own_host_or_for_none() {
        let at = RepoRef {
            project_id: Ulid::nil(),
            repo: String::new(),
        };
        let remote = |name: &str, host: &str| ForgeRemote {
            name: name.into(),
            host: host.into(),
            path: "acme/shop".into(),
            port: None,
            http: false,
        };
        // The daemon's answer: every remote, and the one in use.
        let repo = |remotes: Vec<ForgeRemote>| {
            vec![ForgeRepo {
                at: at.clone(),
                remote: remotes.first().map(|r| r.name.clone()),
                remotes,
                accounts: Vec::new(),
                account_id: None,
            }]
        };
        let gitlab = || Ok(("git.example.com".to_owned(), ForgeKind::Gitlab));
        // GitHub `origin`, with or without an account, is the remote in use once the pane's
        // GitLab account is gone.
        let two = repo(vec![
            remote("origin", "github.com"),
            remote("mirror", "git.example.com"),
        ]);
        let seen = Some(("https://git.example.com", ForgeKind::Gitlab));
        assert_eq!(pane_host(seen, Ok(&two), &at), gitlab());
        // After a restart nothing says which of the two it was.
        let why = pane_host(None, Ok(&two), &at).unwrap_err();
        assert!(why.contains("Settings"), "{why}");

        let one = repo(vec![
            remote("origin", "git.example.com"),
            remote("upstream", "git.example.com"),
        ]);
        assert_eq!(pane_host(None, Ok(&one), &at), gitlab());

        let mut plain = remote("origin", "git.example.com");
        (plain.http, plain.port) = (true, Some(8080));
        let address = Ok(("http://git.example.com:8080".to_owned(), ForgeKind::Gitlab));
        assert_eq!(pane_host(None, Ok(&repo(vec![plain])), &at), address);
        let seen = Some(("http://git.example.com:8080", ForgeKind::Gitlab));
        assert_eq!(pane_host(seen, Ok(&[]), &at), address);
        let seen = Some(("https://github.com", ForgeKind::Github));
        let github = Ok(("github.com".to_owned(), ForgeKind::Github));
        assert_eq!(pane_host(seen, Ok(&two), &at), github);

        let failed = pane_host(None, Err("git is not there"), &at).unwrap_err();
        assert!(
            failed.contains("git is not there") && failed.contains("Settings"),
            "{failed}"
        );
        assert!(pane_host(None, Ok(&[]), &at).is_err());
        assert!(pane_host(None, Ok(&repo(Vec::new())), &at).is_err());
    }

    #[test]
    fn the_form_asks_for_an_address_and_one_way_to_sign_in() {
        let setup = ForgeSetup {
            keyring: true,
            gh_logins: vec!["lan".into()],
        };
        let mut form = ConnectForm::new(&setup, None);
        assert_eq!(form.kind, ForgeKind::Github);
        assert_eq!(form.sign_in, SignIn::Gh("lan".into()));
        assert_eq!(form.build().unwrap().gh_login.as_deref(), Some("lan"));
        form.set_kind(ForgeKind::Gitlab);
        assert_eq!(form.sign_in, SignIn::Token);
        assert_eq!(
            form.build().unwrap_err(),
            "Enter the address of the server."
        );
        form.address.insert("git.example.com");
        assert_eq!(form.build().unwrap_err(), "Enter a token.");
        form.token.insert(" secret-value\n");
        let sent = form.build().unwrap();
        assert_eq!(sent.base_url, "https://git.example.com");
        assert!(sent.token.is_some() && sent.gh_login.is_none());
        assert!(!format!("{form:?}").contains("secret-value"));
    }

    #[test]
    fn a_token_typed_for_one_host_never_goes_to_the_other() {
        let setup = ForgeSetup {
            keyring: true,
            gh_logins: vec![],
        };
        let mut form = ConnectForm::new(&setup, Some("git.example.com"));
        form.token.insert("secret-value");
        form.set_kind(ForgeKind::Gitlab);
        assert_eq!(form.token.as_str(), "secret-value");
        form.set_kind(ForgeKind::Github);
        assert_eq!(form.token.as_str(), "");
    }

    #[test]
    fn a_failed_connect_keeps_the_text_and_runs_once() {
        let setup = ForgeSetup {
            keyring: true,
            gh_logins: vec![],
        };
        let mut form = ConnectForm::new(&setup, Some("git.example.com"));
        assert_eq!(form.kind, ForgeKind::Gitlab);
        form.token.insert("t");
        assert!(form.begin());
        assert!(!form.begin());
        form.failed("sign in to git.example.com again".into());
        assert_eq!(
            (form.address.as_str(), form.token.as_str()),
            ("git.example.com", "t")
        );
        assert!(form.begin());
    }

    #[test]
    fn signing_in_again_keeps_the_accounts_own_way() {
        let setup = ForgeSetup {
            keyring: true,
            gh_logins: vec!["lan".into(), "minh".into()],
        };
        let again = |source, login: &str| {
            let mut form = ConnectForm::new(&setup, None);
            form.sign_in_again(source, login);
            form.sign_in
        };
        assert_eq!(again(TokenSource::Gh, "minh"), SignIn::Gh("minh".into()));
        // gh lost the login: never another one.
        assert_eq!(again(TokenSource::Gh, "chi"), SignIn::Token);
        assert_eq!(again(TokenSource::Keyring, "lan"), SignIn::Token);
    }

    #[test]
    fn without_a_keyring_only_gh_is_offered() {
        let mut form = ConnectForm::new(
            &ForgeSetup {
                keyring: false,
                gh_logins: vec![],
            },
            None,
        );
        assert_eq!(
            form.build().unwrap_err(),
            "This system has no keyring. Sign in with gh first."
        );
        assert_eq!(
            form.keyring_note(),
            Some("This system has no keyring, so only the gh sign-in works.")
        );
        let gitlab = ConnectForm::new(
            &ForgeSetup {
                keyring: false,
                gh_logins: vec!["lan".into()],
            },
            Some("git.example.com"),
        );
        assert_eq!(
            gitlab.keyring_note(),
            Some("This system has no keyring to store the token in.")
        );
    }

    fn keyring() -> ForgeSetup {
        ForgeSetup {
            keyring: true,
            gh_logins: vec![],
        }
    }

    fn retype(form: &mut ConnectForm, field: Field, text: &str) {
        form.edit(field, |input| {
            *input = Input::default();
            input.insert(text);
        });
    }

    #[test]
    fn another_port_and_another_ipv6_address_get_no_token() {
        for (bound, same, other) in [
            (
                "git.example.com:8443",
                "HTTPS://Git.Example.com:8443/gitlab?x#y",
                "git.example.com:9443",
            ),
            (
                "https://git.example.com",
                "git.example.com:443/",
                "git.example.com:80",
            ),
            (
                "http://[::1]:8080",
                "http://[::1]:8080/api",
                "http://[::2]:8080",
            ),
            (
                "https://[2001:db8::1]",
                "[2001:db8::1]:443",
                "[2001:db8::2]",
            ),
        ] {
            let mut form = ConnectForm::new(&keyring(), None);
            form.set_kind(ForgeKind::Gitlab);
            retype(&mut form, Field::Address, bound);
            retype(&mut form, Field::Token, "secret-value");
            retype(&mut form, Field::Address, same);
            assert!(form.build().is_ok(), "{same}");
            assert_eq!(form.token.as_str(), "secret-value", "{same}");
            retype(&mut form, Field::Address, other);
            assert!(form.build().is_err(), "{other}");
            assert_eq!(form.token.as_str(), "", "{other}");
        }
    }

    #[test]
    fn a_token_is_dropped_when_the_address_moves_to_another_host() {
        let mut form = ConnectForm::new(&keyring(), Some("git.example.com"));
        retype(&mut form, Field::Token, "secret-value");
        retype(&mut form, Field::Address, "https://git.example.com/");
        assert_eq!(form.token.as_str(), "secret-value");
        retype(&mut form, Field::Address, "git.other.example.com");
        assert_eq!(
            form.build().unwrap_err(),
            "Enter a token for git.other.example.com."
        );
        assert_eq!(form.token.as_str(), "");
        // A token typed now is the new host's.
        retype(&mut form, Field::Token, "next-value");
        assert!(form.build().is_ok());
    }

    #[test]
    fn an_address_typed_first_or_after_the_token_loses_nothing() {
        let mut form = ConnectForm::new(&keyring(), None);
        form.set_kind(ForgeKind::Gitlab);
        for typed in ["g", "git", "git.example.com"] {
            retype(&mut form, Field::Address, typed);
        }
        retype(&mut form, Field::Token, "secret-value");
        assert_eq!(form.token.as_str(), "secret-value");
        let mut form = ConnectForm::new(&keyring(), None);
        form.set_kind(ForgeKind::Gitlab);
        retype(&mut form, Field::Token, "secret-value");
        for typed in ["g", "git", "git.example.com"] {
            retype(&mut form, Field::Address, typed);
        }
        assert_eq!(form.token.as_str(), "secret-value");
        // Once it was sent there, it is that host's.
        assert!(form.begin());
        form.failed("refused".into());
        retype(&mut form, Field::Address, "git.other.example.com");
        assert!(form.build().is_err());
        assert_eq!(form.token.as_str(), "");
    }

    #[test]
    fn typing_the_same_address_again_keeps_the_token() {
        let mut form = ConnectForm::new(&keyring(), Some("git.example.com"));
        retype(&mut form, Field::Token, "secret-value");
        for typed in ["h", "https", "https://git.ex", "https://git.example.com"] {
            retype(&mut form, Field::Address, typed);
        }
        assert_eq!(form.token.as_str(), "secret-value");
        assert!(form.build().is_ok());
    }

    #[test]
    fn an_empty_address_does_not_unbind_the_token() {
        let mut form = ConnectForm::new(&keyring(), Some("git.example.com"));
        retype(&mut form, Field::Token, "secret-value");
        retype(&mut form, Field::Address, "");
        // The caret moves, or more is typed, in the token field.
        form.edit(Field::Token, |input| {
            input.insert("x");
        });
        retype(&mut form, Field::Address, "git.other.example.com");
        // Typed in there: the old host's characters are dropped first.
        form.edit(Field::Token, |input| {
            input.insert("y");
        });
        assert_eq!(form.token.as_str(), "y");
    }
}
