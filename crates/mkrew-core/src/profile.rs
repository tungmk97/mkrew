//! Agent profiles (SPEC §6): one TOML file per agent, the file stem is the profile id.
//!
//! [`load_dir`] never fails as a whole: every broken file becomes a [`ProfileError`] with the
//! file and, when known, the line/column, so one bad profile cannot take the daemon down.

use std::collections::BTreeMap;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use mkrew_protocol::Cli;
use serde::Deserialize;
use toml::Spanned;

/// A parsed, validated agent profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentProfile {
    /// File stem, e.g. `claude` for `claude.toml`.
    pub id: String,
    pub name: String,
    /// Short badge shown before the agent name (≤ [`MAX_ICON_CHARS`] characters, ADR 0025);
    /// `None` = the UI uses the id's first letter.
    pub icon: Option<String>,
    pub kind: ProfileKind,
    /// Program to run. Empty only for [`ProfileKind::Shell`], meaning the OS default shell.
    pub command: String,
    /// The agent CLI this profile runs (ADR 0094): the `cli` key, else [`infer_cli`] of
    /// `command`; always `None` for a shell. It picks the `/` commands the prompt boxes list.
    pub cli: Option<Cli>,
    pub args: Vec<String>,
    pub prompt_mode: PromptMode,
    pub env: BTreeMap<String, String>,
    /// Resume command template with `{session_id}`; `None` = no resume.
    pub resume: Option<String>,
    /// Command template with `{session_id}` starting a copy of that conversation (ADR 0131),
    /// split like `resume`. Absent in the file: `<command> --fork {session_id}` for omp, else
    /// `None` = no fork; blank also turns it off.
    pub fork: Option<String>,
    /// Non-interactive command for one-shot text (commit messages, prompt rewrites; SPEC §6):
    /// split like `resume`, the prompt goes on stdin; `None` = this agent cannot generate.
    pub oneshot: Option<String>,
    /// Commands answering any question outside a project (ADR 0061), split like `oneshot`:
    /// `ask` without, `ask_web` with web search. `None` = not set.
    pub ask: Option<String>,
    pub ask_web: Option<String>,
    pub state: StateConfig,
    /// `[usage]` (SPEC §20E.3); `None` = no usage for this agent.
    pub usage: Option<UsageConfig>,
    /// `tsp` (spec 2026-11-23 section 5): the daemon speaks the Tern Surface Protocol with this
    /// agent and the pane draws its native surface. Absent in the file: on when
    /// `[usage] format` is `omp_jsonl`, off otherwise. Read when a session starts.
    pub tsp: bool,
    /// `[slash]`: fixes to the `/` command list.
    pub slash: SlashOverrides,
}

/// `[slash]` of a profile (spec 2026-11-04 §4.2). Names have no leading `/`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlashOverrides {
    /// Rows removed by name after every source is merged.
    pub hide: Vec<String>,
    /// `[[slash.add]]` rows; they win over every other source of the same name.
    pub add: Vec<SlashAdd>,
}

/// One `[[slash.add]]` row: a command the tables and scans do not know.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlashAdd {
    pub name: String,
    pub description: String,
    pub argument_hint: Option<String>,
}

/// The CLI `command` starts, from its program name: the file name, lowercased, without
/// `.exe`, `.cmd`, `.bat` or `.ps1`. A wrapper (`npx`, a script) infers nothing; set `cli`.
pub fn infer_cli(command: &str) -> Option<Cli> {
    let program = command.trim().rsplit(['/', '\\']).next()?.to_lowercase();
    let stem = [".exe", ".cmd", ".bat", ".ps1"]
        .iter()
        .find_map(|ext| program.strip_suffix(ext))
        .unwrap_or(&program);
    parse_cli(stem)
}

fn parse_cli(name: &str) -> Option<Cli> {
    match name {
        "claude" => Some(Cli::Claude),
        "codex" => Some(Cli::Codex),
        "omp" => Some(Cli::Omp),
        "copilot" => Some(Cli::Copilot),
        _ => None,
    }
}

/// Where the daemon reads token usage from (SPEC §20E.3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageConfig {
    pub format: UsageFormat,
    /// Tokens, for the context % shown; `None` = no %.
    pub context_window: Option<u64>,
}

/// Transcript format. An unrecognised name is kept rather than being a profile error
/// (SPEC §20E.3: no usage plus one warning, see [`crate::usage::UsageReader::new`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UsageFormat {
    ClaudeJsonl,
    CodexJsonl,
    OmpJsonl,
    Unknown(String),
}

impl UsageFormat {
    pub fn parse(name: &str) -> Self {
        match name {
            "claude_jsonl" => Self::ClaudeJsonl,
            "codex_jsonl" => Self::CodexJsonl,
            "omp_jsonl" => Self::OmpJsonl,
            other => Self::Unknown(other.to_owned()),
        }
    }

    /// The name as written in a profile's `[usage] format`; the inverse of [`Self::parse`].
    pub fn name(&self) -> &str {
        match self {
            Self::ClaudeJsonl => "claude_jsonl",
            Self::CodexJsonl => "codex_jsonl",
            Self::OmpJsonl => "omp_jsonl",
            Self::Unknown(name) => name,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileKind {
    #[default]
    Agent,
    Shell,
}

/// How the task prompt reaches the agent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PromptMode {
    /// Append the prompt as the last argument.
    Arg,
    /// Type the prompt into the PTY once the agent is ready, then Enter.
    Type,
    /// Do not send.
    #[default]
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum StateMode {
    #[serde(rename = "hook")]
    Hook,
    #[serde(rename = "screen")]
    Screen,
    #[serde(rename = "hook+screen")]
    HookScreen,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateConfig {
    pub mode: StateMode,
    pub idle_after_ms: u64,
    /// Regexes matched against the last lines of the emulated screen; all validated at parse time.
    pub needs_input_patterns: Vec<String>,
}

impl Default for StateConfig {
    fn default() -> Self {
        Self {
            mode: StateMode::Screen,
            idle_after_ms: DEFAULT_IDLE_AFTER_MS,
            needs_input_patterns: Vec::new(),
        }
    }
}

const DEFAULT_IDLE_AFTER_MS: u64 = 3000;

impl AgentProfile {
    /// This profile running its `resume` command for the agent's own session `native_id`
    /// (SPEC §6, §8); `None` without a usable `resume`. The template is split on whitespace
    /// (`"…"` / `'…'` group words, no escapes, so Windows paths stay intact), then
    /// `{session_id}` is replaced inside each word, so an id never splits into two args.
    pub fn resumed(&self, native_id: &str) -> Option<AgentProfile> {
        self.on_session(self.resume.as_deref()?, native_id)
    }

    /// This profile running its `fork` command on the agent's own session `native_id`
    /// (ADR 0131); `None` without a usable `fork`. Split like [`Self::resumed`].
    pub fn forked(&self, native_id: &str) -> Option<AgentProfile> {
        self.on_session(self.fork.as_deref()?, native_id)
    }

    /// This profile running `template` with `{session_id}` replaced by `native_id`.
    fn on_session(&self, template: &str, native_id: &str) -> Option<AgentProfile> {
        let mut words = split_words(template)
            .into_iter()
            .map(|w| w.replace("{session_id}", native_id));
        let command = words.next()?;
        Some(AgentProfile {
            command,
            args: words.collect(),
            ..self.clone()
        })
    }

    /// This profile running its `oneshot` command (prompt on stdin, SPEC §6); `None` without
    /// one. Split like [`Self::resumed`]; env and id stay the profile's.
    pub fn oneshot_command(&self) -> Option<AgentProfile> {
        self.running(self.oneshot.as_deref()?)
    }

    /// This profile answering a question (ADR 0061): `ask_web` when `web`, else `ask`, else
    /// `oneshot`; `None` without that command. Split like [`Self::oneshot_command`].
    pub fn ask_command(&self, web: bool) -> Option<AgentProfile> {
        let template = if web {
            self.ask_web.as_deref()
        } else {
            self.ask.as_deref().or(self.oneshot.as_deref())
        };
        self.running(template?)
    }

    /// This profile running the command line `template` (split on whitespace, quotes group).
    fn running(&self, template: &str) -> Option<AgentProfile> {
        let mut words = split_words(template).into_iter();
        let command = words.next()?;
        Some(AgentProfile {
            command,
            args: words.collect(),
            ..self.clone()
        })
    }
}

/// Whitespace-separated words; a quote pair groups its content literally.
fn split_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote: Option<char> = None;
    for c in text.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.get_or_insert_default().push(c),
            None if c == '"' || c == '\'' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if c.is_whitespace() => words.extend(word.take()),
            None => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// A profile file that could not be loaded. Displays as `file[:line[:column]]: message`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{}{}: {message}", file.display(), position(*line, *column))]
pub struct ProfileError {
    pub file: PathBuf,
    /// 1-based; `None` when the error is not tied to a position (e.g. unreadable file).
    pub line: Option<usize>,
    /// 1-based, in characters.
    pub column: Option<usize>,
    pub message: String,
}

fn position(line: Option<usize>, column: Option<usize>) -> String {
    match (line, column) {
        (Some(line), Some(column)) => format!(":{line}:{column}"),
        (Some(line), None) => format!(":{line}"),
        _ => String::new(),
    }
}

/// Result of loading a profile directory: good profiles plus one error per broken file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfileSet {
    /// Sorted by id.
    pub profiles: Vec<AgentProfile>,
    /// Sorted by file.
    pub errors: Vec<ProfileError>,
}

impl ProfileSet {
    pub fn get(&self, id: &str) -> Option<&AgentProfile> {
        self.profiles.iter().find(|p| p.id == id)
    }
}

/// Loads every `*.toml` file in `dir`. A missing directory yields an empty set.
pub fn load_dir(dir: &Path) -> ProfileSet {
    let mut set = ProfileSet::default();
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return set,
        Err(e) => {
            set.errors.push(io_error(dir, &e));
            return set;
        }
    };
    for entry in entries {
        let path = match entry {
            Ok(entry) => entry.path(),
            Err(e) => {
                set.errors.push(io_error(dir, &e));
                continue;
            }
        };
        let is_toml = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("toml"));
        if !is_toml || !path.is_file() {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
            set.errors.push(ProfileError {
                file: path.clone(),
                line: None,
                column: None,
                message: "file name is not valid UTF-8".into(),
            });
            continue;
        };
        let id = id.to_owned();
        match std::fs::read_to_string(&path) {
            Ok(src) => match parse_profile(&id, &path, &src) {
                Ok(profile) => set.profiles.push(profile),
                Err(e) => set.errors.push(e),
            },
            Err(e) => set.errors.push(io_error(&path, &e)),
        }
    }
    set.profiles.sort_by(|a, b| a.id.cmp(&b.id));
    set.errors.sort_by(|a, b| a.file.cmp(&b.file));
    set
}

/// Longest `icon`: a glyph plus a variation selector, or two or three letters.
pub const MAX_ICON_CHARS: usize = 3;

/// Parses one profile. `file` is only used in error messages.
pub fn parse_profile(id: &str, file: &Path, src: &str) -> Result<AgentProfile, ProfileError> {
    let err = |span: Option<Range<usize>>, message: String| {
        let (line, column) = match span {
            Some(span) => {
                let (l, c) = line_col(src, span.start);
                (Some(l), Some(c))
            }
            None => (None, None),
        };
        ProfileError {
            file: file.to_path_buf(),
            line,
            column,
            message,
        }
    };

    let raw: RawProfile =
        toml::from_str(src).map_err(|e| err(e.span(), e.message().trim_end().to_owned()))?;

    let (command_span, command) = match raw.command {
        Some(c) => (Some(c.span()), c.into_inner().trim().to_owned()),
        None => (None, String::new()),
    };
    if command.is_empty() && raw.kind == ProfileKind::Agent {
        return Err(err(
            command_span,
            "`command` is required and must not be empty for an agent profile".into(),
        ));
    }

    let icon = match raw.icon {
        Some(icon) => {
            let span = icon.span();
            let icon = icon.into_inner().trim().to_owned();
            if icon.chars().count() > MAX_ICON_CHARS {
                return Err(err(
                    Some(span),
                    format!("`icon` must be at most {MAX_ICON_CHARS} characters, got `{icon}`"),
                ));
            }
            (!icon.is_empty()).then_some(icon)
        }
        None => None,
    };

    let cli = match raw.cli {
        Some(value) => {
            let span = value.span();
            if raw.kind == ProfileKind::Shell {
                return Err(err(Some(span), "`cli` is only for agent profiles".into()));
            }
            let name = value.into_inner();
            match parse_cli(&name.trim().to_lowercase()) {
                Some(cli) => Some(cli),
                None => {
                    return Err(err(
                        Some(span),
                        format!(
                            "unknown `cli` `{name}`, expected one of `claude`, `codex`, `omp` or `copilot`"
                        ),
                    ));
                }
            }
        }
        None if raw.kind == ProfileKind::Agent => infer_cli(&command),
        None => None,
    };

    let mut slash = SlashOverrides::default();
    for name in raw.slash.hide {
        let span = name.span();
        let name = command_name(&name.into_inner());
        if name.is_empty() {
            return Err(err(Some(span), "`[slash] hide` has an empty name".into()));
        }
        slash.hide.push(name);
    }
    for add in raw.slash.add {
        let span = add.name.span();
        let name = command_name(&add.name.into_inner());
        if name.is_empty() || name.contains(char::is_whitespace) {
            return Err(err(
                Some(span),
                format!("`[[slash.add]]` name `{name}` must be one word without spaces"),
            ));
        }
        slash.add.push(SlashAdd {
            name,
            description: add.description.trim().to_owned(),
            argument_hint: add.argument_hint.filter(|h| !h.trim().is_empty()),
        });
    }

    let mut needs_input_patterns = Vec::with_capacity(raw.state.needs_input_patterns.len());
    for pattern in raw.state.needs_input_patterns {
        let span = pattern.span();
        let pattern = pattern.into_inner();
        if let Err(e) = regex::Regex::new(&pattern) {
            return Err(err(
                Some(span),
                format!("invalid needs_input_patterns regex `{pattern}`: {e}"),
            ));
        }
        needs_input_patterns.push(pattern);
    }

    // Compute before `raw.usage` is consumed below.
    let tsp = raw.tsp.unwrap_or_else(|| {
        raw.usage
            .as_ref()
            .is_some_and(|u| matches!(UsageFormat::parse(&u.format), UsageFormat::OmpJsonl))
    });

    let fork = match raw.fork {
        Some(fork) => Some(fork).filter(|f| !f.trim().is_empty()),
        None if cli == Some(Cli::Omp) => Some(format!("\"{command}\" --fork {{session_id}}")),
        None => None,
    };

    Ok(AgentProfile {
        id: id.to_owned(),
        name: raw.name.unwrap_or_else(|| id.to_owned()),
        icon,
        kind: raw.kind,
        command,
        cli,
        args: raw.args,
        prompt_mode: raw.prompt_mode,
        env: raw.env,
        resume: raw.resume.filter(|r| !r.trim().is_empty()),
        fork,
        oneshot: raw.oneshot.filter(|o| !o.trim().is_empty()),
        ask: raw.ask.filter(|a| !a.trim().is_empty()),
        ask_web: raw.ask_web.filter(|a| !a.trim().is_empty()),
        state: StateConfig {
            mode: raw.state.mode,
            idle_after_ms: raw.state.idle_after_ms,
            needs_input_patterns,
        },
        usage: raw.usage.map(|u| UsageConfig {
            format: UsageFormat::parse(&u.format),
            context_window: u.context_window,
        }),
        tsp,
        slash,
    })
}

/// A command name as written in `[slash]`: trimmed, without the `/` a user types.
fn command_name(written: &str) -> String {
    written.trim().trim_start_matches('/').to_owned()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProfile {
    name: Option<String>,
    icon: Option<Spanned<String>>,
    #[serde(default)]
    kind: ProfileKind,
    command: Option<Spanned<String>>,
    cli: Option<Spanned<String>>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    prompt_mode: PromptMode,
    #[serde(default)]
    env: BTreeMap<String, String>,
    resume: Option<String>,
    fork: Option<String>,
    oneshot: Option<String>,
    ask: Option<String>,
    ask_web: Option<String>,
    #[serde(default)]
    state: RawState,
    usage: Option<RawUsage>,
    tsp: Option<bool>,
    #[serde(default)]
    slash: RawSlash,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSlash {
    #[serde(default)]
    hide: Vec<Spanned<String>>,
    #[serde(default)]
    add: Vec<RawSlashAdd>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawSlashAdd {
    name: Spanned<String>,
    description: String,
    argument_hint: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawUsage {
    format: String,
    context_window: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawState {
    #[serde(default = "default_mode")]
    mode: StateMode,
    #[serde(default = "default_idle_after_ms")]
    idle_after_ms: u64,
    #[serde(default)]
    needs_input_patterns: Vec<Spanned<String>>,
}

impl Default for RawState {
    fn default() -> Self {
        Self {
            mode: default_mode(),
            idle_after_ms: DEFAULT_IDLE_AFTER_MS,
            needs_input_patterns: Vec::new(),
        }
    }
}

fn default_mode() -> StateMode {
    StateMode::Screen
}

fn default_idle_after_ms() -> u64 {
    DEFAULT_IDLE_AFTER_MS
}

fn io_error(path: &Path, e: &io::Error) -> ProfileError {
    ProfileError {
        file: path.to_path_buf(),
        line: None,
        column: None,
        message: e.to_string(),
    }
}

/// 1-based line and character column of byte `offset` in `src`.
pub(crate) fn line_col(src: &str, offset: usize) -> (usize, usize) {
    let offset = offset.min(src.len());
    let before = src.get(..offset).unwrap_or(src);
    let line = before.matches('\n').count() + 1;
    let line_start = before.rfind('\n').map_or(0, |i| i + 1);
    let column = before[line_start..].chars().count() + 1;
    (line, column)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(src: &str) -> Result<AgentProfile, ProfileError> {
        parse_profile("broken", Path::new("agents/broken.toml"), src)
    }

    fn parse_err(src: &str) -> String {
        parse(src).unwrap_err().to_string()
    }

    #[test]
    fn parses_full_profile() {
        let src = r#"
name    = "Claude Code"
command = "claude"
args    = ["--verbose"]
prompt_mode = "arg"
env = { FOO = "bar" }
resume = "claude --resume {session_id}"

[state]
mode = "hook+screen"
idle_after_ms = 2500
needs_input_patterns = ['(?i)do you want to', '(?i)\(y/n\)']
"#;
        let p = parse_profile("claude", Path::new("claude.toml"), src).unwrap();
        assert_eq!(p.id, "claude");
        assert_eq!(p.name, "Claude Code");
        assert_eq!(p.kind, ProfileKind::Agent);
        assert_eq!(p.command, "claude");
        assert_eq!(p.args, vec!["--verbose"]);
        assert_eq!(p.prompt_mode, PromptMode::Arg);
        assert_eq!(p.env.get("FOO").map(String::as_str), Some("bar"));
        assert_eq!(p.resume.as_deref(), Some("claude --resume {session_id}"));
        assert_eq!(p.state.mode, StateMode::HookScreen);
        assert_eq!(p.state.idle_after_ms, 2500);
        assert_eq!(p.state.needs_input_patterns.len(), 2);
    }

    #[test]
    fn defaults_apply() {
        let p = parse("command = \"x\"").unwrap();
        assert_eq!(p.name, "broken");
        assert_eq!(p.prompt_mode, PromptMode::None);
        assert_eq!(p.resume, None);
        assert_eq!(p.state, StateConfig::default());
        assert_eq!(p.usage, None);
    }

    #[test]
    fn usage_section_parses_known_and_unknown_formats() {
        let p =
            parse("command = \"x\"\n[usage]\nformat = \"claude_jsonl\"\ncontext_window = 200000")
                .unwrap();
        let expected = UsageConfig {
            format: UsageFormat::ClaudeJsonl,
            context_window: Some(200_000),
        };
        assert_eq!(p.usage, Some(expected));
        let p = parse("command = \"x\"\n[usage]\nformat = \"codex_jsonl\"").unwrap();
        assert_eq!(p.usage.unwrap().format, UsageFormat::CodexJsonl);
        let p = parse("command = \"x\"\n[usage]\nformat = \"omp_jsonl\"").unwrap();
        assert_eq!(p.usage.unwrap().format, UsageFormat::OmpJsonl);
        let p = parse("command = \"x\"\n[usage]\nformat = \"gemini\"").unwrap();
        assert_eq!(
            p.usage.unwrap().format,
            UsageFormat::Unknown("gemini".into())
        );
        assert!(parse_err("command = \"x\"\n[usage]\nformt = \"x\"").contains("unknown field"));
        assert!(parse_err("command = \"x\"\n[usage]\ncontext_window = 1").contains("format"));
    }

    #[test]
    fn tsp_defaults_on_for_omp_jsonl_only() {
        let tsp = |src: &str| parse(src).unwrap().tsp;
        assert!(tsp("command = \"omp\"\n[usage]\nformat = \"omp_jsonl\""));
        assert!(!tsp(
            "command = \"claude\"\n[usage]\nformat = \"claude_jsonl\""
        ));
        assert!(!tsp(
            "command = \"codex\"\n[usage]\nformat = \"codex_jsonl\""
        ));
        assert!(!tsp("command = \"x\"\n[usage]\nformat = \"gemini\""));
        assert!(!tsp("command = \"x\""), "no usage: no TSP");
        assert!(!tsp("kind = \"shell\""));
    }

    #[test]
    fn the_tsp_key_wins_over_the_default() {
        let tsp = |src: &str| parse(src).unwrap().tsp;
        assert!(!tsp(
            "command = \"omp\"\ntsp = false\n[usage]\nformat = \"omp_jsonl\""
        ));
        assert!(tsp(
            "command = \"x\"\ntsp = true\n[usage]\nformat = \"claude_jsonl\""
        ));
        assert!(tsp("command = \"x\"\ntsp = true"));
        // Accepted on a shell too; the daemon then finds no hello and falls back (spec 5).
        assert!(tsp("kind = \"shell\"\ntsp = true"));
    }

    #[test]
    fn the_shipped_omp_profile_has_tsp_on_by_default() {
        let src = include_str!("../../../agents/omp.toml");
        let omp = parse_profile("omp", Path::new("omp.toml"), src).unwrap();
        assert!(omp.tsp);
    }

    #[test]
    fn icon_is_trimmed_optional_and_short() {
        let icon = |src: &str| parse(src).unwrap().icon;
        assert_eq!(icon("command = \"x\"\nicon = \" π \""), Some("π".into()));
        assert_eq!(icon("command = \"x\"\nicon = \">_\""), Some(">_".into()));
        // Blank = no icon, like an empty `resume`.
        assert_eq!(icon("command = \"x\"\nicon = \"  \""), None);
        // Profiles written before `icon` existed still parse.
        assert_eq!(icon("command = \"x\""), None);

        let long = parse_err("command = \"x\"\nicon = \"claude\"");
        assert!(long.starts_with("agents/broken.toml:2:"), "{long}");
        assert!(
            long.contains("`icon` must be at most 3 characters, got `claude`"),
            "{long}"
        );
    }

    #[test]
    fn empty_resume_means_none() {
        let p = parse("command = \"x\"\nresume = \"\"").unwrap();
        assert_eq!(p.resume, None);
    }

    #[test]
    fn oneshot_splits_like_resume_and_blank_means_none() {
        let p = parse(
            r#"command = "x"
oneshot = '"C:\Program Files\x.exe" -p --model fast'"#,
        )
        .unwrap();
        let one = p.oneshot_command().unwrap();
        assert_eq!(one.command, r"C:\Program Files\x.exe");
        assert_eq!(one.args, ["-p", "--model", "fast"]);
        assert_eq!(
            (one.id, one.env),
            (p.id.clone(), p.env.clone()),
            "same agent, same env"
        );
        assert_eq!(
            parse("command = \"x\"\noneshot = \"  \"")
                .unwrap()
                .oneshot_command(),
            None
        );
        assert_eq!(parse("command = \"x\"").unwrap().oneshot_command(), None);
    }

    #[test]
    fn ask_falls_back_to_oneshot_but_web_needs_its_own_command() {
        let p =
            parse("command = \"x\"\noneshot = \"x -p\"\nask_web = 'x -p --tools \"\"'").unwrap();
        assert_eq!(p.ask_command(false).unwrap().args, ["-p"]);
        // An empty quoted word stays an argument (`--tools ""`).
        assert_eq!(p.ask_command(true).unwrap().args, ["-p", "--tools", ""]);
        let p = parse("command = \"x\"\noneshot = \"x -p\"\nask = \"x -q\"").unwrap();
        assert_eq!(p.ask_command(false).unwrap().args, ["-q"]);
        assert_eq!(p.ask_command(true), None);
        assert_eq!(parse("command = \"x\"").unwrap().ask_command(false), None);
    }

    #[test]
    fn resumed_runs_the_resume_command_with_the_native_id() {
        let src = "command = \"claude\"\nargs = [\"--verbose\"]\nresume = \"claude --resume {session_id}\"";
        let p = parse(src).unwrap();
        let r = p.resumed("abc 1").unwrap();
        assert_eq!(r.command, "claude");
        assert_eq!(r.args, vec!["--resume", "abc 1"]);
        assert_eq!((r.id, r.state), (p.id.clone(), p.state.clone()));
        assert_eq!(parse("command = \"x\"").unwrap().resumed("a"), None);

        let quoted = AgentProfile {
            resume: Some(r#"'C:\Program Files\a.exe' "--x=y z"  --id={session_id} """#.into()),
            ..p
        };
        let r = quoted.resumed("n").unwrap();
        assert_eq!(r.command, r"C:\Program Files\a.exe");
        assert_eq!(r.args, vec!["--x=y z", "--id=n", ""]);
        let blank = AgentProfile {
            resume: Some("   ".into()),
            ..quoted
        };
        assert_eq!(blank.resumed("n"), None);
    }

    #[test]
    fn omp_forks_by_default_and_others_only_with_a_fork_command() {
        let forked =
            |src: &str| (parse(src).unwrap().forked("abc")).map(|p| (p.command, p.args.join(" ")));
        assert_eq!(
            forked("command = 'C:\\My Tools\\omp.exe'"),
            Some(("C:\\My Tools\\omp.exe".into(), "--fork abc".into()))
        );
        assert_eq!(forked("command = \"omp\"\nfork = \" \""), None);
        assert_eq!(forked("command = \"claude\""), None);
        assert_eq!(
            forked("command = \"claude\"\nfork = \"claude --resume {session_id} --fork-session\""),
            Some(("claude".into(), "--resume abc --fork-session".into()))
        );
    }

    #[test]
    fn shell_profile_may_omit_command() {
        let p = parse("kind = \"shell\"").unwrap();
        assert_eq!(p.kind, ProfileKind::Shell);
        assert_eq!(p.command, "");
    }

    #[test]
    fn error_has_line_and_column() {
        let e = parse("command = \"x\"\n\n[state]\nidle_after_ms = \"soon\"\n").unwrap_err();
        assert_eq!(e.line, Some(4));
        assert_eq!(e.column, Some(17));
    }

    #[test]
    fn line_col_counts_chars() {
        assert_eq!(line_col("a\n❯ b", 6), (2, 3));
        assert_eq!(line_col("abc", 99), (1, 4));
    }

    #[test]
    fn snapshot_syntax_error() {
        insta::assert_snapshot!(parse_err("name = \"Claude\ncommand = \"claude\"\n"));
    }

    #[test]
    fn snapshot_unknown_field() {
        insta::assert_snapshot!(parse_err("command = \"claude\"\npromt_mode = \"arg\"\n"));
    }

    #[test]
    fn snapshot_bad_prompt_mode() {
        insta::assert_snapshot!(parse_err("command = \"claude\"\nprompt_mode = \"paste\"\n"));
    }

    #[test]
    fn snapshot_bad_state_mode() {
        insta::assert_snapshot!(parse_err("command = \"c\"\n[state]\nmode = \"hooks\"\n"));
    }

    #[test]
    fn snapshot_missing_command() {
        insta::assert_snapshot!(parse_err("name = \"Claude\"\n"));
    }

    #[test]
    fn snapshot_bad_regex() {
        insta::assert_snapshot!(parse_err(
            "command = \"c\"\n[state]\nneeds_input_patterns = ['ok', '(unclosed']\n"
        ));
    }

    #[test]
    fn load_dir_collects_profiles_and_errors() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("good.toml"), "command = \"good\"").unwrap();
        std::fs::write(dir.path().join("bad.toml"), "command = \n").unwrap();
        std::fs::write(dir.path().join("notes.txt"), "not a profile").unwrap();
        let set = load_dir(dir.path());
        assert_eq!(set.profiles.len(), 1);
        assert_eq!(set.get("good").unwrap().command, "good");
        assert_eq!(set.errors.len(), 1);
        let e = &set.errors[0];
        assert_eq!(e.file, dir.path().join("bad.toml"));
        assert_eq!(e.line, Some(1));
        assert!(e.column.is_some());
    }

    #[test]
    fn load_dir_missing_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        let set = load_dir(&dir.path().join("nope"));
        assert_eq!(set, ProfileSet::default());
    }

    #[test]
    fn repo_sample_profiles_parse() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../agents");
        let set = load_dir(&dir);
        assert!(set.errors.is_empty(), "{:?}", set.errors);
        let ids: Vec<_> = set.profiles.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(
            ids,
            [
                "bash",
                "claude",
                "cmd",
                "codex",
                "copilot",
                "fake",
                "git-bash",
                "omp",
                "powershell",
                "pwsh",
                "shell"
            ]
        );
        let resumed = |id: &str| {
            set.get(id)
                .unwrap()
                .resumed("abc")
                .map(|p| (p.command, p.args))
        };
        assert_eq!(
            resumed("omp"),
            Some(("omp".into(), vec!["--resume".into(), "abc".into()]))
        );
        assert_eq!(
            resumed("copilot"),
            Some(("copilot".into(), vec!["--resume=abc".into()]))
        );
        for id in ["bash", "cmd", "git-bash", "powershell", "pwsh", "shell"] {
            assert_eq!(set.get(id).unwrap().kind, ProfileKind::Shell, "{id}");
        }
        assert_eq!(set.get("fake").unwrap().command, "mkrew-fakeagent");
        let format = |id: &str| {
            set.get(id)
                .unwrap()
                .usage
                .as_ref()
                .map(|u| u.format.clone())
        };
        assert_eq!(format("claude"), Some(UsageFormat::ClaudeJsonl));
        assert_eq!(format("codex"), Some(UsageFormat::CodexJsonl));
        assert_eq!(format("omp"), Some(UsageFormat::OmpJsonl));
    }

    #[test]
    fn usage_format_name_is_the_inverse_of_parse() {
        for name in ["claude_jsonl", "codex_jsonl", "omp_jsonl", "other_format"] {
            assert_eq!(UsageFormat::parse(name).name(), name);
        }
    }

    #[test]
    fn cli_is_explicit_or_inferred_from_the_command() {
        let cli = |src: &str| parse(src).unwrap().cli;
        assert_eq!(cli("command = \"claude\""), Some(Cli::Claude));
        assert_eq!(cli("command = \"npx\""), None);
        assert_eq!(cli("command = \"npx\"\ncli = \"omp\""), Some(Cli::Omp));
        assert_eq!(
            cli("command = \"npx\"\ncli = \" Claude \""),
            Some(Cli::Claude)
        );
        assert_eq!(
            cli("command = \"claude\"\ncli = \"codex\""),
            Some(Cli::Codex),
            "the key wins over the program name"
        );
        assert_eq!(cli("kind = \"shell\""), None);
        assert_eq!(
            cli("kind = \"shell\"\ncommand = \"copilot\""),
            None,
            "a shell never infers a CLI"
        );
    }

    #[test]
    fn infer_cli_reads_the_program_name() {
        use Cli::{Claude, Codex, Copilot, Omp};
        for (command, expected) in [
            ("claude", Some(Claude)),
            ("claude.cmd", Some(Claude)),
            (r"C:\x\codex.exe", Some(Codex)),
            (r"C:\Users\me\AppData\Roaming\npm\CODEX.CMD", Some(Codex)),
            ("/usr/local/bin/copilot", Some(Copilot)),
            ("omp.ps1", Some(Omp)),
            ("  Omp.BAT ", Some(Omp)),
            ("npx", None),
            ("claude-code", None),
            ("claude.exe.bak", None),
            ("claude.sh", None),
            ("", None),
        ] {
            assert_eq!(infer_cli(command), expected, "{command:?}");
        }
    }

    #[test]
    fn an_unknown_cli_is_an_error_at_its_value() {
        assert_eq!(
            parse_err("command = \"x\"\ncli = \"gemini\"\n"),
            "agents/broken.toml:2:7: unknown `cli` `gemini`, expected one of `claude`, `codex`, `omp` or `copilot`"
        );
        let shell = parse_err("kind = \"shell\"\ncli = \"claude\"\n");
        assert!(
            shell.ends_with("`cli` is only for agent profiles"),
            "{shell}"
        );
    }

    #[test]
    fn slash_section_parses_hide_and_add() {
        let p = parse(
            r#"command = "claude"
[slash]
hide = ["desktop", "/upgrade"]

[[slash.add]]
name = "deploy"
description = "Deploy to staging"
argument_hint = "<env>"

[[slash.add]]
name = "/ship"
description = " Ship it "
argument_hint = " "
"#,
        )
        .unwrap();
        assert_eq!(p.slash.hide, ["desktop", "upgrade"]);
        assert_eq!(
            p.slash.add,
            [
                SlashAdd {
                    name: "deploy".into(),
                    description: "Deploy to staging".into(),
                    argument_hint: Some("<env>".into()),
                },
                SlashAdd {
                    name: "ship".into(),
                    description: "Ship it".into(),
                    argument_hint: None,
                },
            ]
        );
        assert_eq!(
            parse("command = \"x\"").unwrap().slash,
            SlashOverrides::default()
        );
    }

    #[test]
    fn slash_names_must_be_one_word_and_keys_must_be_known() {
        let hide = parse_err("command = \"x\"\n[slash]\nhide = [\"/\"]\n");
        assert!(hide.starts_with("agents/broken.toml:3:"), "{hide}");
        assert!(hide.ends_with("`[slash] hide` has an empty name"), "{hide}");
        let spaced = parse_err(
            "command = \"x\"\n[[slash.add]]\nname = \"two words\"\ndescription = \"d\"\n",
        );
        assert!(
            spaced.contains("must be one word without spaces"),
            "{spaced}"
        );
        let no_description = parse_err("command = \"x\"\n[[slash.add]]\nname = \"a\"\n");
        assert!(
            no_description.contains("missing field `description`"),
            "{no_description}"
        );
        let typo = parse_err("command = \"x\"\n[slash]\nhidden = [\"a\"]\n");
        assert!(typo.contains("unknown field `hidden`"), "{typo}");
    }
}
