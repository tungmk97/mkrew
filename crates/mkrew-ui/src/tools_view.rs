//! The state of a Tools pane (SPEC §20T): the list, the text and choices of every tool, and which
//! result belongs to which text. Pure; `shell/tools.rs` runs the jobs, `shell/tools_pane.rs`
//! draws.
//!
//! What the user pastes can be secret: nothing here derives `Debug`, so none of it can be logged.

use chrono::TimeZone;
use mkrew_core::tools::encode::{self, Decoded};
use mkrew_core::tools::generate::{self, Ask, Kind, SecretFormat};
use mkrew_core::tools::json::{self, Indent};
use mkrew_core::tools::time::{self, Unit};
use mkrew_core::tools::{INPUT_LIMIT, OUTPUT_LIMIT, Row, ToolError, hash, jwt};

use crate::editor::{Editor, Pos};
use crate::highlight::{self, Code};
use crate::icons::Icon;
use crate::text_box::Input;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Json,
    Base64,
    Url,
    Jwt,
    Hash,
    Generate,
    Time,
}

impl Tool {
    /// The list's order; tools of one group are neighbours.
    pub const ALL: [Tool; 7] = [
        Tool::Json,
        Tool::Base64,
        Tool::Url,
        Tool::Jwt,
        Tool::Hash,
        Tool::Generate,
        Tool::Time,
    ];

    /// The name in a saved layout: never change one.
    pub fn id(self) -> &'static str {
        match self {
            Tool::Json => "json",
            Tool::Base64 => "base64",
            Tool::Url => "url",
            Tool::Jwt => "jwt",
            Tool::Hash => "hash",
            Tool::Generate => "generate",
            Tool::Time => "time",
        }
    }

    pub fn from_id(id: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|tool| tool.id() == id)
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Json => "JSON",
            Tool::Base64 => "Base64",
            Tool::Url => "URL encode",
            Tool::Jwt => "JWT decode",
            Tool::Hash => "Hash",
            Tool::Generate => "Generate",
            Tool::Time => "Timestamp",
        }
    }

    pub fn group(self) -> &'static str {
        match self {
            Tool::Json => "Data",
            Tool::Base64 | Tool::Url | Tool::Jwt => "Encode",
            Tool::Hash | Tool::Generate => "Hash and generate",
            Tool::Time => "Time",
        }
    }

    /// One line of the list, with the words people search for.
    pub fn about(self) -> &'static str {
        match self {
            Tool::Json => "Format JSON, minify, validate, escape",
            Tool::Base64 => "Encode and decode, also URL-safe",
            Tool::Url => "Encode and decode a URL component or form",
            Tool::Jwt => "Read the header, payload and expiry of a token",
            Tool::Hash => "SHA-256, SHA-512, SHA-1, MD5",
            Tool::Generate => "UUID, ULID, random secret",
            Tool::Time => "Unix time to date and back",
        }
    }

    pub fn palette_title(self) -> String {
        format!("Tools: {} - {}", self.name(), self.about())
    }

    pub fn icon(self) -> Icon {
        match self {
            Tool::Json => Icon::FileJson,
            Tool::Base64 => Icon::Code,
            Tool::Url => Icon::Link,
            Tool::Jwt => Icon::Lock,
            Tool::Hash => Icon::Hash,
            Tool::Generate => Icon::Zap,
            Tool::Time => Icon::Clock,
        }
    }

    /// What an empty input says.
    pub fn hint(self) -> &'static str {
        match self {
            Tool::Json => "Paste JSON to format and check it.",
            Tool::Base64 => "Type a text to encode, or paste Base64 to decode.",
            Tool::Url => "Type a text to encode, or paste an encoded one to decode.",
            Tool::Jwt => "Paste a token. It stays on this computer.",
            Tool::Hash => "Paste the text to hash.",
            Tool::Generate => "",
            Tool::Time => "Type a Unix time, or a date such as 2026-12-30 14:05.",
        }
    }

    /// Whether the tool works on a text.
    pub fn takes_text(self) -> bool {
        self != Tool::Generate
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JsonMode {
    Format,
    Minify,
    Escape,
    Unescape,
}

/// The choices of every tool.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Options {
    pub json: JsonMode,
    pub indent: Indent,
    pub base64_decode: bool,
    pub url_safe: bool,
    pub padding: bool,
    pub url_decode: bool,
    pub form: bool,
    /// Hash and encoders: the lines end in CRLF. The editor itself knows only LF.
    pub crlf: bool,
    pub kind: Kind,
    pub secret: SecretFormat,
    /// `None`: by the size of the number.
    pub unit: Option<Unit>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            json: JsonMode::Format,
            indent: Indent::Two,
            base64_decode: false,
            url_safe: false,
            padding: true,
            url_decode: false,
            form: false,
            crlf: false,
            kind: Kind::UuidV4,
            secret: SecretFormat::Hex,
            unit: None,
        }
    }
}

/// One segmented control of the header: every choice is the options it leads to.
pub struct Control {
    pub id: &'static str,
    pub choices: Vec<(&'static str, Options)>,
}

impl Options {
    /// The controls of `tool` as things are now.
    pub fn controls(self, tool: Tool) -> Vec<Control> {
        let control = |id, choices| Control { id, choices };
        let line_ends = |id| {
            let ends = |name, crlf| (name, Options { crlf, ..self });
            control(id, vec![ends("LF", false), ends("CRLF", true)])
        };
        match tool {
            Tool::Json => {
                let mode = |name, json| (name, Options { json, ..self });
                let indent = |name, indent| (name, Options { indent, ..self });
                let mut controls = vec![control(
                    "tool-json-mode",
                    vec![
                        mode("Format", JsonMode::Format),
                        mode("Minify", JsonMode::Minify),
                        mode("Escape", JsonMode::Escape),
                        mode("Unescape", JsonMode::Unescape),
                    ],
                )];
                if self.json == JsonMode::Format {
                    controls.push(control(
                        "tool-json-indent",
                        vec![
                            indent("2 spaces", Indent::Two),
                            indent("4 spaces", Indent::Four),
                            indent("Tab", Indent::Tab),
                        ],
                    ));
                }
                if self.json == JsonMode::Escape {
                    controls.push(line_ends("tool-json-lines"));
                }
                controls
            }
            Tool::Base64 => {
                let direction = |name, base64_decode| {
                    let next = Options {
                        base64_decode,
                        ..self
                    };
                    (name, next)
                };
                let alphabet = |name, url_safe| (name, Options { url_safe, ..self });
                let padding = |name, padding| (name, Options { padding, ..self });
                let mut controls = vec![control(
                    "tool-base64-direction",
                    vec![direction("Encode", false), direction("Decode", true)],
                )];
                // Decoding reads both alphabets, padded or not.
                if !self.base64_decode {
                    controls.push(control(
                        "tool-base64-alphabet",
                        vec![alphabet("Standard", false), alphabet("URL-safe", true)],
                    ));
                    controls.push(control(
                        "tool-base64-padding",
                        vec![padding("Padding", true), padding("No padding", false)],
                    ));
                    controls.push(line_ends("tool-base64-lines"));
                }
                controls
            }
            Tool::Url => {
                let direction = |name, url_decode| (name, Options { url_decode, ..self });
                let form = |name, form| (name, Options { form, ..self });
                let mut controls = vec![
                    control(
                        "tool-url-direction",
                        vec![direction("Encode", false), direction("Decode", true)],
                    ),
                    control(
                        "tool-url-form",
                        vec![form("Component", false), form("Form", true)],
                    ),
                ];
                if !self.url_decode {
                    controls.push(line_ends("tool-url-lines"));
                }
                controls
            }
            Tool::Jwt => Vec::new(),
            Tool::Hash => vec![line_ends("tool-hash-lines")],
            Tool::Generate => {
                let kind = |name, kind| (name, Options { kind, ..self });
                let secret = |name, secret| (name, Options { secret, ..self });
                let mut controls = vec![control(
                    "tool-generate-kind",
                    vec![
                        kind("UUID v4", Kind::UuidV4),
                        kind("UUID v7", Kind::UuidV7),
                        kind("ULID", Kind::Ulid),
                        kind("Secret", Kind::Secret),
                    ],
                )];
                if self.kind == Kind::Secret {
                    controls.push(control(
                        "tool-generate-format",
                        vec![
                            secret("Hex", SecretFormat::Hex),
                            secret("Base64url", SecretFormat::Base64Url),
                            secret("Letters and digits", SecretFormat::Alphanumeric),
                        ],
                    ));
                }
                controls
            }
            Tool::Time => {
                let mut choices = vec![("Auto", Options { unit: None, ..self })];
                choices.extend(Unit::ALL.map(|unit| {
                    let next = Options {
                        unit: Some(unit),
                        ..self
                    };
                    (unit.name(), next)
                }));
                vec![control("tool-time-unit", choices)]
            }
        }
    }

    /// The same tool in the other direction; `None` when it has only one.
    fn swapped(self, tool: Tool) -> Option<Options> {
        Some(match tool {
            Tool::Json => Options {
                json: match self.json {
                    JsonMode::Escape => JsonMode::Unescape,
                    JsonMode::Unescape => JsonMode::Escape,
                    JsonMode::Format | JsonMode::Minify => return None,
                },
                ..self
            },
            Tool::Base64 => Options {
                base64_decode: !self.base64_decode,
                ..self
            },
            Tool::Url => Options {
                url_decode: !self.url_decode,
                ..self
            },
            Tool::Jwt | Tool::Hash | Tool::Generate | Tool::Time => return None,
        })
    }
}

/// Where the pane's keys go.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// The list's search.
    Search,
    Input,
    Output,
    /// Hash: the expected value.
    Compare,
    /// Generate: how many, and how long a secret is.
    Count,
    Length,
}

/// A result. A tool has a text, rows, or both.
pub struct Output {
    pub text: Option<Editor>,
    /// What Copy takes: the editor gives every line the same ending, this does not.
    raw: String,
    pub code: Option<Code>,
    pub rows: Vec<Row>,
    pub note: Option<String>,
    /// The text is a view of bytes: it cannot be the next input.
    binary: bool,
    clock: Option<Clock>,
}

/// The times whose distance to now is in the rows.
enum Clock {
    /// `iat`, `nbf` and `exp`, in seconds.
    Token(Vec<(&'static str, i64)>),
    /// Milliseconds, one for each "Relative" row.
    Moments(Vec<i64>),
}

impl Output {
    fn of_text(raw: String, json: bool) -> Result<Output, ToolError> {
        if raw.len() > OUTPUT_LIMIT {
            return Err(ToolError::new("The result is over 20 MiB."));
        }
        Ok(Output {
            text: Some(Editor::new(&raw)),
            // Over the highlight limits there are no colors, and nothing big to copy around.
            code: (json.then(|| highlight::fenced(Some("json"), &raw)))
                .filter(|code| code.syntax.is_some()),
            raw,
            rows: Vec::new(),
            note: None,
            binary: false,
            clock: None,
        })
    }

    fn of_rows(rows: Vec<Row>, note: Option<String>) -> Output {
        Output {
            text: None,
            raw: String::new(),
            code: None,
            rows,
            note,
            binary: false,
            clock: None,
        }
    }

    /// Brings the distances to now up to date; `true` when one reads differently.
    fn refresh<Tz: TimeZone>(&mut self, now_ms: i64, tz: &Tz) -> bool
    where
        Tz::Offset: std::fmt::Display,
    {
        match &self.clock {
            None => false,
            Some(Clock::Token(times)) => {
                let rows = jwt::time_rows(times, now_ms, tz);
                let changed = rows != self.rows;
                self.rows = rows;
                changed
            }
            Some(Clock::Moments(moments)) => {
                let mut changed = false;
                let rows = (self.rows.iter_mut()).filter(|row| row.label == time::RELATIVE);
                for (row, at) in rows.zip(moments) {
                    let value = time::distance(*at, now_ms);
                    changed |= value != row.value;
                    row.value = value;
                }
                changed
            }
        }
    }
}

/// One run, for the background executor.
pub struct Job {
    pub tool: Tool,
    pub serial: u64,
    text: String,
    options: Options,
    count: Option<usize>,
    length: Option<usize>,
}

/// Runs `job`. Slow on a big text: never on the UI thread.
pub fn run<Tz: TimeZone>(job: &Job, now_ms: i64, tz: &Tz) -> Result<Output, ToolError>
where
    Tz::Offset: std::fmt::Display,
{
    let (text, options) = (job.text.as_str(), job.options);
    if text.len() > INPUT_LIMIT {
        return Err(ToolError::new("The input is over 5 MiB."));
    }
    // The editor's lines end in LF.
    let changed = options.crlf.then(|| text.replace('\n', "\r\n"));
    let with_ends = changed.as_deref().unwrap_or(text);
    match job.tool {
        Tool::Json => {
            let result = match options.json {
                JsonMode::Format => json::format(text, options.indent)?,
                JsonMode::Minify => json::minify(text)?,
                JsonMode::Escape => json::escape(with_ends),
                JsonMode::Unescape => json::unescape(text)?,
            };
            Output::of_text(result, options.json != JsonMode::Unescape)
        }
        Tool::Base64 if options.base64_decode => match encode::base64_decode(text)? {
            Decoded::Text(text) => Output::of_text(text, false),
            Decoded::Binary { len, hex } => {
                let cut = if len > 4096 {
                    " The first 4 KiB are shown."
                } else {
                    ""
                };
                Ok(Output {
                    note: Some(format!("{len} bytes that are not text, as hex.{cut}")),
                    binary: true,
                    ..Output::of_text(hex, false)?
                })
            }
        },
        Tool::Base64 => {
            let result = encode::base64_encode(with_ends, options.url_safe, options.padding);
            Output::of_text(result, false)
        }
        Tool::Url if options.url_decode => {
            Output::of_text(encode::url_decode(text, options.form)?, false)
        }
        Tool::Url => Output::of_text(encode::url_encode(with_ends, options.form), false),
        Tool::Jwt => {
            let token = jwt::decode(text)?;
            let (body, note) = match &token.payload {
                Some(payload) => (
                    format!("// Header\n{}\n\n// Payload\n{payload}", token.header),
                    None,
                ),
                None => (
                    format!("// Header\n{}", token.header),
                    Some("The payload is encrypted.".to_owned()),
                ),
            };
            Ok(Output {
                rows: jwt::time_rows(&token.times, now_ms, tz),
                note,
                clock: Some(Clock::Token(token.times)),
                ..Output::of_text(body, true)?
            })
        }
        Tool::Hash => {
            let text = with_ends;
            let ends = match (text.contains('\n'), options.crlf) {
                (false, _) => "no line ends",
                (true, false) => "LF line ends",
                (true, true) => "CRLF line ends",
            };
            let plural = if text.len() == 1 { "" } else { "s" };
            let note = format!("{} byte{plural} of UTF-8, {ends}.", text.len());
            Ok(Output::of_rows(hash::digests(text.as_bytes()), Some(note)))
        }
        Tool::Generate => {
            let within = |value: Option<usize>, limits: std::ops::RangeInclusive<usize>, name| {
                (value.filter(|n| limits.contains(n))).ok_or_else(|| {
                    let (from, to) = (limits.start(), limits.end());
                    ToolError::new(format!("{name} is a number from {from} to {to}."))
                })
            };
            let secret = options.kind == Kind::Secret;
            let ask = Ask {
                kind: options.kind,
                count: within(job.count, 1..=generate::MAX_COUNT, "Count")?,
                length: if secret {
                    within(job.length, generate::SECRET_LENGTH, "Length")?
                } else {
                    *generate::SECRET_LENGTH.start()
                },
                format: options.secret,
            };
            let mut failed = false;
            let now = u64::try_from(now_ms).unwrap_or_default();
            let values = generate::generate(&ask, now, &mut |bytes| {
                failed |= getrandom::fill(bytes).is_err();
            });
            if failed {
                return Err(ToolError::new(
                    "The operating system gave no random numbers.",
                ));
            }
            Output::of_text(values.join("\n"), false)
        }
        Tool::Time => {
            let moments = time::read(text, options.unit, now_ms, tz)?;
            let note = match moments.as_slice() {
                [_, _] => Some("The clock shows this hour twice: both times.".to_owned()),
                [one] => one.unit.map(|unit| {
                    let unit = match unit {
                        Unit::Seconds => "seconds",
                        Unit::Millis => "milliseconds",
                        Unit::Micros => "microseconds",
                        Unit::Nanos => "nanoseconds",
                    };
                    format!("Read as {unit}.")
                }),
                _ => None,
            };
            let clock = Clock::Moments(moments.iter().map(|moment| moment.at_ms).collect());
            let rows = moments.into_iter().flat_map(|moment| moment.rows);
            Ok(Output {
                clock: Some(clock),
                ..Output::of_rows(rows.collect(), note)
            })
        }
    }
}

/// The text and result of one tool.
struct ToolState {
    input: Editor,
    output: Option<Output>,
    error: Option<ToolError>,
    /// Bumped by every change of the text or a choice.
    serial: u64,
    /// The change that `output` or `error` answers.
    answered: u64,
    /// A run is out.
    running: bool,
}

impl ToolState {
    fn new() -> ToolState {
        ToolState {
            input: Editor::new(""),
            output: None,
            error: None,
            serial: 0,
            answered: 0,
            running: false,
        }
    }

    fn is_blank(&self) -> bool {
        matches!(self.input.lines(), [line] if line.is_empty())
    }
}

pub struct ToolsPane {
    /// `None`: the list.
    tool: Option<Tool>,
    states: [ToolState; Tool::ALL.len()],
    pub options: Options,
    pub field: Field,
    pub search: Input,
    pub compare: Input,
    pub count: Input,
    pub length: Input,
    /// The row of the list that Enter opens.
    picked: usize,
}

impl ToolsPane {
    pub fn new(tool: Option<Tool>) -> ToolsPane {
        let filled = |text: &str| {
            let mut input = Input::default();
            input.insert(text);
            input
        };
        let mut pane = ToolsPane {
            tool: None,
            states: std::array::from_fn(|_| ToolState::new()),
            options: Options::default(),
            field: Field::Search,
            search: Input::default(),
            compare: Input::default(),
            count: filled("1"),
            length: filled("32"),
            picked: 0,
        };
        pane.open(tool);
        pane
    }

    pub fn tool(&self) -> Option<Tool> {
        self.tool
    }

    /// Shows a tool, or the list. The text of every tool stays.
    pub fn open(&mut self, tool: Option<Tool>) {
        self.tool = tool;
        self.field = self.fields()[0];
        if tool.is_none() {
            self.search.clear();
            self.picked = 0;
        }
        // Generate has something to show at once.
        if tool == Some(Tool::Generate) && self.states[Tool::Generate as usize].serial == 0 {
            self.changed();
        }
    }

    /// The fields of the page, in Tab order.
    pub fn fields(&self) -> Vec<Field> {
        let output = self.output().is_some_and(|output| output.text.is_some());
        let mut fields = match self.tool {
            None => vec![Field::Search],
            Some(Tool::Generate) if self.options.kind == Kind::Secret => {
                vec![Field::Count, Field::Length]
            }
            Some(Tool::Generate) => vec![Field::Count],
            Some(Tool::Hash) => vec![Field::Input, Field::Compare],
            Some(_) => vec![Field::Input],
        };
        if output {
            fields.push(Field::Output);
        }
        fields
    }

    /// The one-line field that has the keys.
    pub fn line_field(&mut self) -> Option<&mut Input> {
        match self.field {
            Field::Search => Some(&mut self.search),
            Field::Compare => Some(&mut self.compare),
            Field::Count => Some(&mut self.count),
            Field::Length => Some(&mut self.length),
            Field::Input | Field::Output => None,
        }
    }

    fn state(&self) -> Option<&ToolState> {
        Some(&self.states[self.tool? as usize])
    }

    fn state_mut(&mut self) -> Option<&mut ToolState> {
        Some(&mut self.states[self.tool? as usize])
    }

    pub fn input(&self) -> Option<&Editor> {
        self.state().map(|state| &state.input)
    }

    pub fn input_mut(&mut self) -> Option<&mut Editor> {
        self.state_mut().map(|state| &mut state.input)
    }

    /// The last good result, also when the text changed since.
    pub fn output(&self) -> Option<&Output> {
        self.state()?.output.as_ref()
    }

    pub fn output_mut(&mut self) -> Option<&mut Output> {
        self.state_mut()?.output.as_mut()
    }

    pub fn error(&self) -> Option<&ToolError> {
        self.state()?.error.as_ref()
    }

    /// Puts the caret of the input on the error. Returns its line.
    pub fn go_to_error(&mut self) -> Option<usize> {
        let (line, column) = self.error()?.at?;
        let line = line.checked_sub(1)?;
        let input = self.input_mut()?;
        let text = input.lines().get(line)?;
        let col = (text.char_indices())
            .nth(column.saturating_sub(1))
            .map_or(text.len(), |(byte, _)| byte);
        input.set_cursor(Pos::new(line, col), false);
        self.field = Field::Input;
        Some(line)
    }

    /// Whether `pasted` fits in the input in place of what is selected.
    pub fn fits(&self, pasted: &str) -> bool {
        let Some(input) = self.input() else {
            return false;
        };
        let text: usize = input.lines().iter().map(String::len).sum();
        let used = text + input.lines().len() - 1;
        let replaced = input.selected_text().map_or(0, |text| text.len());
        // A line end is one byte in the editor.
        let new = pasted.len() - pasted.matches("\r\n").count();
        used - replaced.min(used) + new <= INPUT_LIMIT
    }

    /// Whether the result says how far a time is from now.
    pub fn has_clock(&self) -> bool {
        self.output().is_some_and(|output| output.clock.is_some())
    }

    /// Brings those distances up to date; `true` when one reads differently.
    pub fn refresh<Tz: TimeZone>(&mut self, now_ms: i64, tz: &Tz) -> bool
    where
        Tz::Offset: std::fmt::Display,
    {
        (self.output_mut()).is_some_and(|output| output.refresh(now_ms, tz))
    }

    /// The text or a choice of the shown tool changed. An empty text has no result.
    pub fn changed(&mut self) {
        let takes_text = self.tool.is_some_and(Tool::takes_text);
        if let Some(state) = self.state_mut() {
            state.serial += 1;
            if takes_text && state.is_blank() {
                state.output = None;
                state.error = None;
                state.answered = state.serial;
            }
        }
        // The output that had the keys can be gone.
        let fields = self.fields();
        if !fields.contains(&self.field) {
            self.field = fields[0];
        }
    }

    /// Takes the choices of a [`Control`]. The other tools do not read them.
    pub fn choose(&mut self, options: Options) {
        self.options = options;
        self.changed();
    }

    /// The change a delayed run waits for.
    pub fn serial(&self, tool: Tool) -> u64 {
        self.states[tool as usize].serial
    }

    /// The next run of `tool`; `None` while one is out, or when the result is of the newest text.
    pub fn start(&mut self, tool: Tool) -> Option<Job> {
        let number = |input: &Input| input.as_str().trim().parse().ok();
        let (count, length) = (number(&self.count), number(&self.length));
        let options = self.options;
        let state = &mut self.states[tool as usize];
        if state.running || state.answered == state.serial {
            return None;
        }
        state.running = true;
        Some(Job {
            tool,
            serial: state.serial,
            text: state.input.text(),
            options,
            count,
            length,
        })
    }

    /// Takes the result of a run; one of an older text is dropped. `true`: run again.
    pub fn finish(&mut self, tool: Tool, serial: u64, result: Result<Output, ToolError>) -> bool {
        let state = &mut self.states[tool as usize];
        state.running = false;
        if state.serial == serial {
            state.answered = serial;
            match result {
                Ok(output) => {
                    state.output = Some(output);
                    state.error = None;
                }
                // The last good result stays, drawn as an old one.
                Err(error) => state.error = Some(error),
            }
            let fields = self.fields();
            if !fields.contains(&self.field) {
                self.field = fields[0];
            }
        }
        let state = &self.states[tool as usize];
        state.answered != state.serial
    }

    /// The result, if it is of the text as it is now.
    fn current(&self) -> Option<&Output> {
        let state = self.state()?;
        (state.error.is_none() && state.answered == state.serial)
            .then_some(state.output.as_ref())
            .flatten()
    }

    /// What Copy puts on the clipboard: the text, else every row's value.
    pub fn copy_text(&self) -> Option<String> {
        let output = self.current()?;
        Some(if output.text.is_some() {
            output.raw.clone()
        } else {
            let line = |row: &Row| format!("{}: {}", row.label, row.value);
            output.rows.iter().map(line).collect::<Vec<_>>().join("\n")
        })
    }

    pub fn copy_row(&self, index: usize) -> Option<String> {
        Some(self.current()?.rows.get(index)?.value.clone())
    }

    /// Whether the tool has another direction.
    pub fn can_swap(&self) -> bool {
        (self.tool).is_some_and(|tool| self.options.swapped(tool).is_some())
    }

    /// Turns the tool around; a result that is a text becomes the input.
    pub fn swap(&mut self) {
        let Some(mut options) = self.tool.and_then(|tool| self.options.swapped(tool)) else {
            return;
        };
        let text = (self.current())
            .filter(|output| !output.binary && output.raw.len() <= INPUT_LIMIT)
            .map(|output| output.raw.clone());
        if let Some(text) = &text {
            // The input keeps the lines, the choice keeps how they end.
            options.crlf = text.contains("\r\n");
        }
        if let (Some(text), Some(input)) = (text, self.input_mut()) {
            input.select_all();
            input.insert(&text);
        }
        self.choose(options);
    }

    pub fn clear(&mut self) {
        if let Some(input) = self.input_mut() {
            input.select_all();
            input.insert("");
        }
        self.field = self.fields()[0];
        self.changed();
    }

    /// Replaces the input ("Now").
    pub fn set_input(&mut self, text: &str) {
        if let Some(input) = self.input_mut() {
            input.select_all();
            input.insert(text);
        }
        self.changed();
    }

    /// The row the expected value names; `None` without one. `Some(None)`: no row has it.
    pub fn compared(&self) -> Option<Option<usize>> {
        if self.tool != Some(Tool::Hash) || self.compare.as_str().trim().is_empty() {
            return None;
        }
        Some(hash::matching(&self.current()?.rows, self.compare.as_str()))
    }

    /// The list after the search, the best match first.
    pub fn rows(&self) -> Vec<Tool> {
        let query = self.search.as_str();
        let mut found: Vec<(i64, Tool)> = (Tool::ALL.into_iter())
            .filter_map(|tool| {
                let text = format!("{} {}", tool.name(), tool.about());
                Some((crate::palette::fuzzy(query, &text)?.0, tool))
            })
            .collect();
        found.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        found.into_iter().map(|(_, tool)| tool).collect()
    }

    pub fn picked(&self) -> Option<Tool> {
        self.rows().get(self.picked).copied()
    }

    pub fn step(&mut self, by: isize) {
        let last = self.rows().len().saturating_sub(1);
        self.picked = self.picked.saturating_add_signed(by).min(last);
    }

    /// The place of the picked row among the drawn ones: without a search each group has a title.
    pub fn picked_at(&self) -> usize {
        if !self.search.as_str().trim().is_empty() {
            return self.picked;
        }
        let rows = self.rows();
        let shown = rows.get(..=self.picked).unwrap_or_default();
        let titles = (shown.iter().enumerate())
            .filter(|(at, tool)| *at == 0 || shown[at - 1].group() != tool.group())
            .count();
        self.picked + titles
    }

    /// The search text changed: the best match is picked.
    pub fn searched(&mut self) {
        self.picked = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pane(tool: Tool, text: &str) -> ToolsPane {
        let mut pane = ToolsPane::new(Some(tool));
        pane.set_input(text);
        pane
    }

    fn go(pane: &mut ToolsPane) {
        let tool = pane.tool().unwrap();
        while let Some(job) = pane.start(tool) {
            let result = run(&job, 1_700_000_000_000, &chrono::Utc);
            pane.finish(tool, job.serial, result);
        }
    }

    fn result(tool: Tool, text: &str, options: Options) -> String {
        let mut pane = pane(tool, text);
        pane.choose(options);
        go(&mut pane);
        pane.copy_text().unwrap()
    }

    #[test]
    fn every_tool_has_its_own_id() {
        for tool in Tool::ALL {
            assert_eq!(Tool::from_id(tool.id()), Some(tool));
        }
        assert_eq!(Tool::from_id(""), None);
        assert_eq!(Tool::from_id("yaml"), None);
    }

    #[test]
    fn an_older_result_never_replaces_a_newer_text() {
        let mut pane = pane(Tool::Json, "[1]");
        let old = pane.start(Tool::Json).unwrap();
        pane.set_input("[2]");
        // One run at a time.
        assert!(pane.start(Tool::Json).is_none());
        let late = run(&old, 0, &chrono::Utc);
        assert!(pane.finish(Tool::Json, old.serial, late));
        assert!(pane.output().is_none());
        go(&mut pane);
        assert_eq!(pane.copy_text().unwrap(), "[\n  2\n]");
        assert!(pane.start(Tool::Json).is_none());
    }

    #[test]
    fn a_broken_text_keeps_the_old_result_but_does_not_copy_it() {
        let mut pane = pane(Tool::Json, "[1]");
        go(&mut pane);
        pane.set_input("[1");
        assert!(pane.copy_text().is_none());
        go(&mut pane);
        assert!(pane.error().is_some());
        assert!(pane.output().is_some());
        assert!(pane.copy_text().is_none() && pane.copy_row(0).is_none());
        pane.set_input("[1,2]");
        go(&mut pane);
        assert!(pane.error().is_none());
        assert!(pane.copy_text().is_some());
    }

    #[test]
    fn the_caret_goes_to_the_error() {
        let mut pane = pane(Tool::Json, "{\n \"é\": x}");
        assert_eq!(pane.go_to_error(), None, "no error yet");
        go(&mut pane);
        assert_eq!(pane.go_to_error(), Some(1));
        // After ` "é": `, which has a letter of two bytes.
        assert_eq!(pane.input().unwrap().cursor(), Pos::new(1, 7));
    }

    #[test]
    fn an_empty_text_has_no_result() {
        let mut pane = pane(Tool::Hash, "a");
        go(&mut pane);
        pane.clear();
        assert!(pane.output().is_none() && pane.error().is_none());
        assert!(pane.start(Tool::Hash).is_none());
        assert_eq!(pane.field, Field::Input);
    }

    #[test]
    fn a_result_that_comes_after_the_text_was_cleared_is_dropped() {
        let mut pane = pane(Tool::Json, "[1]");
        let job = pane.start(Tool::Json).unwrap();
        pane.clear();
        let late = run(&job, 0, &chrono::Utc);
        assert!(!pane.finish(Tool::Json, job.serial, late));
        assert!(pane.output().is_none());
    }

    #[test]
    fn each_tool_keeps_its_text_and_a_run_ends_in_its_own_tool() {
        let mut pane = pane(Tool::Json, "[1]");
        let job = pane.start(Tool::Json).unwrap();
        pane.open(Some(Tool::Hash));
        pane.set_input("abc");
        let done = run(&job, 0, &chrono::Utc);
        assert!(!pane.finish(Tool::Json, job.serial, done));
        assert!(pane.output().is_none());
        go(&mut pane);
        assert_eq!(pane.output().unwrap().rows.len(), 4);
        pane.open(None);
        assert!(pane.copy_text().is_none());
        pane.open(Some(Tool::Json));
        assert_eq!(pane.input().unwrap().text(), "[1]");
        assert_eq!(pane.copy_text().unwrap(), "[\n  1\n]");
    }

    #[test]
    fn the_choices_reach_the_tools() {
        let options = Options::default();
        let minify = Options {
            json: JsonMode::Minify,
            ..options
        };
        assert_eq!(result(Tool::Json, "[ 1 ]", minify), "[1]");
        let decode = Options {
            base64_decode: true,
            ..options
        };
        assert_eq!(result(Tool::Base64, "YWJj", decode), "abc");
        assert_eq!(result(Tool::Url, "a b", options), "a%20b");
        let crlf = Options {
            crlf: true,
            ..options
        };
        assert_ne!(
            result(Tool::Hash, "a\nb", options),
            result(Tool::Hash, "a\nb", crlf)
        );
        let seconds = Options {
            unit: Some(Unit::Seconds),
            ..options
        };
        assert!(result(Tool::Time, "1700000000", seconds).contains("2023-11-14T22:13:20Z"));
        assert!(result(Tool::Jwt, "e30.e30.", options).contains("// Payload"));
    }

    #[test]
    fn every_control_shows_the_choice_that_is_on() {
        let options = [
            Options::default(),
            Options {
                kind: Kind::Secret,
                base64_decode: true,
                json: JsonMode::Minify,
                unit: Some(Unit::Nanos),
                ..Options::default()
            },
        ];
        for options in options {
            for control in Tool::ALL
                .into_iter()
                .flat_map(|tool| options.controls(tool))
            {
                let on = control.choices.iter().filter(|(_, next)| *next == options);
                assert_eq!(on.count(), 1, "{}", control.id);
            }
        }
    }

    #[test]
    fn swapping_turns_the_result_into_the_input() {
        let mut pane = pane(Tool::Base64, "a\nb");
        go(&mut pane);
        pane.swap();
        assert!(pane.options.base64_decode);
        assert_eq!(pane.input().unwrap().text(), "YQpi");
        go(&mut pane);
        assert_eq!(pane.copy_text().unwrap(), "a\nb");
        // Bytes that are not text cannot be an input: only the direction turns.
        pane.set_input("/wA=");
        go(&mut pane);
        assert!(
            pane.output()
                .unwrap()
                .note
                .as_ref()
                .unwrap()
                .contains("2 bytes")
        );
        pane.swap();
        assert_eq!(pane.input().unwrap().text(), "/wA=");
        let mut hash = ToolsPane::new(Some(Tool::Hash));
        assert!(!hash.can_swap());
        hash.swap();
    }

    #[test]
    fn generate_starts_by_itself_and_checks_its_numbers() {
        let mut pane = ToolsPane::new(Some(Tool::Generate));
        go(&mut pane);
        let first = pane.copy_text().unwrap();
        assert_eq!(first.len(), 36);
        pane.changed();
        go(&mut pane);
        assert_ne!(pane.copy_text().unwrap(), first);
        pane.count.clear();
        pane.count.insert("101");
        pane.changed();
        go(&mut pane);
        assert!(pane.error().unwrap().message.contains("1 to 100"));
        pane.count.clear();
        pane.count.insert("3");
        pane.choose(Options {
            kind: Kind::Secret,
            ..pane.options
        });
        assert!(pane.fields().contains(&Field::Length));
        go(&mut pane);
        let secrets = pane.copy_text().unwrap();
        assert_eq!(secrets.lines().map(str::len).collect::<Vec<_>>(), [64; 3]);
    }

    #[test]
    fn an_expected_hash_names_its_row() {
        let mut pane = pane(Tool::Hash, "abc");
        go(&mut pane);
        assert_eq!(pane.compared(), None);
        pane.compare.insert("900150983CD24FB0D6963F7D28E17F72");
        assert_eq!(pane.compared(), Some(Some(3)));
        pane.compare.insert("0");
        assert_eq!(pane.compared(), Some(None));
    }

    #[test]
    fn the_search_finds_tools_by_what_they_do() {
        let mut pane = ToolsPane::new(None);
        assert_eq!(pane.rows(), Tool::ALL);
        for (query, tool) in [
            ("jwt", Tool::Jwt),
            ("uuid", Tool::Generate),
            ("minify", Tool::Json),
            ("format json", Tool::Json),
            ("json format", Tool::Json),
            ("md5", Tool::Hash),
            ("unix", Tool::Time),
        ] {
            pane.search.clear();
            pane.search.insert(query);
            pane.searched();
            assert_eq!(pane.picked(), Some(tool), "{query}");
        }
        pane.search.insert("zzz");
        assert!(pane.rows().is_empty() && pane.picked().is_none());
        pane.step(1);
        assert!(pane.picked().is_none());
    }

    #[test]
    fn a_paste_fits_by_what_the_input_would_hold() {
        let mut pane = pane(Tool::Json, "abc\nd");
        assert!(pane.fits(&"x".repeat(INPUT_LIMIT - 5)));
        assert!(!pane.fits(&"x".repeat(INPUT_LIMIT - 4)));
        assert!(pane.fits(&format!("{}\r\n", "x".repeat(INPUT_LIMIT - 6))));
        pane.input_mut().unwrap().select_all();
        assert!(pane.fits(&"x".repeat(INPUT_LIMIT)));
        assert!(!pane.fits(&"x".repeat(INPUT_LIMIT + 1)));
    }

    #[test]
    fn distances_follow_the_clock_and_the_rest_stays() {
        let utc = &chrono::Utc;
        let mut time = pane(Tool::Time, "1700000000");
        go(&mut time);
        assert!(time.has_clock());
        assert_eq!(time.copy_row(4).unwrap(), "now");
        assert!(!time.refresh(1_700_000_000_000, utc));
        assert!(time.refresh(1_700_000_120_000, utc));
        assert_eq!(time.copy_row(4).unwrap(), "2 minutes ago");
        assert_eq!(time.copy_row(0).unwrap(), "1700000000");
        // {"exp":1700000060}
        let mut token = pane(Tool::Jwt, "e30.eyJleHAiOjE3MDAwMDAwNjB9.");
        go(&mut token);
        let note = |pane: &ToolsPane| pane.output().unwrap().rows[0].note.clone().unwrap();
        assert_eq!(note(&token), "expires in 1 minute");
        assert!(token.refresh(1_700_000_120_000, utc));
        assert_eq!(note(&token), "expired 1 minute ago");
        let mut hash = pane(Tool::Hash, "a");
        go(&mut hash);
        assert!(!hash.has_clock() && !hash.refresh(0, utc));
    }

    #[test]
    fn line_ends_are_a_choice_and_survive_a_swap() {
        let decode = Options {
            base64_decode: true,
            ..Options::default()
        };
        // "a\r\nb"
        let mut pane = pane(Tool::Base64, "YQ0KYg==");
        pane.choose(decode);
        go(&mut pane);
        assert_eq!(pane.copy_text().unwrap(), "a\r\nb");
        pane.swap();
        assert!(pane.options.crlf);
        go(&mut pane);
        assert_eq!(pane.copy_text().unwrap(), "YQ0KYg==");
        // A text of only a line break is a text.
        let mut hash = ToolsPane::new(Some(Tool::Hash));
        hash.set_input("\n");
        go(&mut hash);
        assert!(
            hash.output()
                .unwrap()
                .note
                .as_ref()
                .unwrap()
                .starts_with("1 byte ")
        );
    }

    #[test]
    fn the_picked_row_counts_the_group_titles_above_it() {
        let mut pane = ToolsPane::new(None);
        assert_eq!(pane.picked_at(), 1);
        pane.step(2);
        assert_eq!(pane.picked(), Some(Tool::Url));
        assert_eq!(pane.picked_at(), 4);
        pane.step(-9);
        assert_eq!(pane.picked_at(), 1);
        pane.search.insert("uuid");
        pane.searched();
        assert_eq!(pane.picked_at(), 0);
    }
}
