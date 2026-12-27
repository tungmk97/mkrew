//! What one transcript file says, as counts, times and turn numbers.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::LazyLock;

pub use mkrew_protocol::agent_review::Hit;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::phrases;
use super::shell::{self, Verify};
use crate::profile::UsageFormat;
use crate::thread::{self, Format, Line};

/// A check whose exit code a pipe hid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hidden {
    pub hit: Hit,
    /// The output has failure text although the call was reported as successful.
    pub suspect: bool,
}

/// Reads of one document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reads {
    pub hits: Vec<Hit>,
    /// Characters returned to the agent.
    pub chars: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkKind {
    /// A code file changed (not `.md` or `.txt`).
    Edit,
    /// The project's verify command succeeded.
    Verified,
    /// A build, test or lint command ended with no sign of a failure. A pipe may have hidden
    /// its exit code: this is weaker than `Verified`.
    Checked,
    Commit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Work {
    pub kind: WorkKind,
    pub hit: Hit,
}

/// The facts of one transcript file.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileFacts {
    /// The working folder, with `/` separators.
    pub folder: Option<String>,
    /// The first and last line's time (epoch milliseconds).
    pub start: Option<i64>,
    pub end: Option<i64>,
    /// Answers of the model, tool steps included.
    pub responses: u32,
    pub prompts: Vec<Hit>,
    pub reviews: Vec<Hit>,
    pub unclear: Vec<Hit>,
    pub hidden: Vec<Hidden>,
    /// `.md` and `.txt` files read, relative to the folder when inside it.
    pub reads: BTreeMap<String, Reads>,
    pub work: Vec<Work>,
    /// The verify commands of the folder's project were known.
    pub verify_known: bool,
    /// Started with a question and without a user (`claude -p`, `codex exec`).
    pub one_shot: bool,
}

/// The verify commands of each project folder.
pub type VerifyCommands = [(String, Vec<String>)];

/// `path` with `/` separators and without one at the end. The drive letter is upper case: some
/// agents write it in lower case, and one folder must not become two projects.
pub fn slashes(path: &str) -> String {
    let mut path = path.replace('\\', "/").trim_end_matches('/').to_owned();
    if path.as_bytes().get(1) == Some(&b':') {
        path[..1].make_ascii_uppercase();
    }
    path
}

/// `path` relative to `folder`, when it is inside. Upper and lower case are equal, as on
/// Windows and macOS.
pub fn inside<'a>(path: &'a str, folder: &str) -> Option<&'a str> {
    let head = path.get(..folder.len())?;
    let rest = &path[folder.len()..];
    if head.to_lowercase() != folder.to_lowercase() {
        return None;
    }
    if rest.is_empty() {
        return Some(rest);
    }
    rest.strip_prefix('/')
}

/// A call that has no result yet.
enum Call {
    Shell(shell::Command),
    /// A tool that changes project code.
    Edit,
    Read(String),
    /// An omp `eval` cell that commits.
    Commit,
}

/// Reads a transcript line by line.
pub struct FactsReader<'a> {
    format: Format,
    /// The file is a subagent's: its prompts are the main agent's words.
    subagent: bool,
    projects: &'a VerifyCommands,
    verify: &'a [String],
    facts: FileFacts,
    turn: u32,
    calls: HashMap<String, (Call, Hit)>,
    seen: HashSet<String>,
    codex_total: Option<u64>,
}

impl<'a> FactsReader<'a> {
    /// `None` for an unknown format.
    pub fn new(format: &UsageFormat, subagent: bool, projects: &'a VerifyCommands) -> Option<Self> {
        Some(Self {
            format: Format::of(format)?,
            subagent,
            projects,
            verify: &[],
            facts: FileFacts::default(),
            turn: 0,
            calls: HashMap::new(),
            seen: HashSet::new(),
            codex_total: None,
        })
    }

    /// Reads one line; a malformed one is skipped.
    pub fn line(&mut self, line: &[u8]) {
        let Ok(value) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        self.folder(&value);
        self.facts.one_shot |= value["entrypoint"] == "sdk-cli"
            || (value["type"] == "session_meta" && value["payload"]["source"] == "exec");
        let at = value["timestamp"].as_str().and_then(thread::stamp_ms);
        if let Some(at) = at {
            self.facts.start = Some(self.facts.start.map_or(at, |start| start.min(at)));
            self.facts.end = Some(self.facts.end.map_or(at, |end| end.max(at)));
        }
        let sidechain = self.subagent || value["isSidechain"] == true;
        let reply = thread::facts(self.format, &value, &mut self.codex_total).output;
        if let Some((key, _)) = reply
            && !sidechain
            && key.is_none_or(|key| self.seen.insert(key))
        {
            self.facts.responses += 1;
        }
        if self.format == Format::Omp && value["customType"] == "job_result" {
            return self.job(&value["data"]);
        }
        // A command that went to the background answers now and ends later: this is no result.
        // omp gives the end as a `job_result`; in Claude Code and Codex it is not read.
        let background = value["message"]["details"]["async"]["state"] == "running"
            || value["toolUseResult"]["backgroundTaskId"].is_string();
        for line in thread::decode(self.format, &value, true) {
            match line {
                Line::Prompt(prompt) if !sidechain => {
                    self.turn += 1;
                    let by_user = value["message"]["attribution"]
                        .as_str()
                        .is_none_or(|by| by == "user");
                    if by_user {
                        self.prompt(&prompt, at);
                    }
                }
                Line::Tool(call) => {
                    let hit = Hit {
                        turn: self.turn,
                        at,
                    };
                    if let Some(kind) = self.call(&call.name, &call.input, sidechain) {
                        self.calls.insert(call.id, (kind, hit));
                    }
                }
                Line::Result { id, result, .. }
                    if !background
                        && !(self.format == Format::Codex && still_runs(&result.text)) =>
                {
                    self.result(&id, &result.text, result.is_error, at);
                }
                _ => {}
            }
        }
    }

    pub fn finish(self) -> FileFacts {
        self.facts
    }

    /// Takes the working folder from the first line that has one.
    fn folder(&mut self, value: &Value) {
        if self.facts.folder.is_some() {
            return;
        }
        let Some(cwd) = value["cwd"]
            .as_str()
            .or_else(|| value["payload"]["cwd"].as_str())
        else {
            return;
        };
        let folder = slashes(cwd);
        let known = self
            .projects
            .iter()
            .filter(|(project, _)| inside(&folder, project).is_some())
            .max_by_key(|(project, _)| project.len());
        if let Some((_, verify)) = known {
            self.verify = verify;
            self.facts.verify_known = !verify.is_empty();
        }
        self.facts.folder = Some(folder);
    }

    fn prompt(&mut self, prompt: &str, at: Option<i64>) {
        let hit = Hit {
            turn: self.turn,
            at,
        };
        self.facts.prompts.push(hit);
        if phrases::asks_review(prompt) {
            self.facts.reviews.push(hit);
        }
        if phrases::asks_clearer(prompt) {
            self.facts.unclear.push(hit);
        }
    }

    /// The call, when it is of a kind that is counted.
    fn call(&self, name: &str, input: &str, sidechain: bool) -> Option<Call> {
        match name {
            "bash" | "Bash" | "PowerShell" | "shell" | "shell_command" | "exec_command" => {
                let input: Value = serde_json::from_str(input).ok()?;
                let mut command = shell::read(&command_text(&input)?, self.verify);
                if input["run_in_background"] == true {
                    // Only the start is seen, and it says nothing about the check.
                    command = shell::Command {
                        commit: command.commit,
                        ..shell::Command::default()
                    };
                }
                (command != shell::Command::default()).then_some(Call::Shell(command))
            }
            "eval" => {
                (input.contains("commit.") && input.contains(".commit(")).then_some(Call::Commit)
            }
            "read" | "Read" if !sidechain => {
                let input: Value = serde_json::from_str(input).ok()?;
                let path = input["path"].as_str().or(input["file_path"].as_str())?;
                let path = self.local(without_selector(path))?;
                is_document(&path).then_some(Call::Read(path))
            }
            "edit" | "write" | "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "apply_patch" => {
                let code = edited(name, input)
                    .iter()
                    .filter_map(|path| self.local(path))
                    // An absolute path outside the folder is not the project's code.
                    .any(|path| !is_absolute(&path) && !is_document(&path));
                code.then_some(Call::Edit)
            }
            _ => None,
        }
    }

    /// `path` relative to the folder when inside it; `None` for an internal URL.
    fn local(&self, path: &str) -> Option<String> {
        if path.contains("://") {
            return None;
        }
        let path = slashes(path);
        let relative = self
            .facts
            .folder
            .as_deref()
            .and_then(|folder| inside(&path, folder))
            .map(str::to_owned);
        Some(relative.unwrap_or_else(|| path.trim_start_matches("./").to_owned()))
    }

    fn job(&mut self, data: &Value) {
        let Some(id) = data["toolCallId"].as_str() else {
            return;
        };
        let result = &data["result"];
        let failed = result["isError"] == true
            || result["details"]["exitCode"]
                .as_i64()
                .is_some_and(|code| code != 0);
        self.result(id, &thread::result_text(&result["content"]), failed, None);
    }

    fn result(&mut self, id: &str, text: &str, is_error: bool, at: Option<i64>) {
        let Some((call, mut hit)) = self.calls.remove(id) else {
            return;
        };
        let mut work = |kind, hit| self.facts.work.push(Work { kind, hit });
        match call {
            Call::Shell(command) => {
                if command.hidden {
                    self.facts.hidden.push(Hidden {
                        hit,
                        suspect: !is_error && shell::looks_failed(text),
                    });
                }
                let passed = match command.verify {
                    Verify::No => false,
                    Verify::Returned => !is_error,
                    Verify::Printed => !is_error && shell::prints_success(text),
                };
                if command.check && !is_error && !shell::looks_failed(text) {
                    // The code it proved is the code at its start: keep the call's time.
                    let kind = if passed {
                        WorkKind::Verified
                    } else {
                        WorkKind::Checked
                    };
                    work(kind, hit);
                }
                if command.commit && !is_error {
                    hit.at = at.or(hit.at);
                    work(WorkKind::Commit, hit);
                }
            }
            Call::Commit if !is_error => {
                hit.at = at.or(hit.at);
                work(WorkKind::Commit, hit);
            }
            Call::Edit if !is_error => work(WorkKind::Edit, hit),
            Call::Read(path) if !is_error => {
                let reads = self.facts.reads.entry(path).or_default();
                reads.hits.push(hit);
                reads.chars += text.chars().count() as u64;
            }
            _ => {}
        }
    }
}

/// The command line of a shell call: a string, or an argument list (`bash -lc "…"`).
pub(super) fn command_text(input: &Value) -> Option<String> {
    let command = [&input["command"], &input["cmd"]]
        .into_iter()
        .find(|v| !v.is_null())?;
    if let Some(text) = command.as_str() {
        return Some(text.to_owned());
    }
    let words: Vec<&str> = command
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    match words.as_slice() {
        [_, flag, text] if matches!(*flag, "-c" | "-lc" | "-Command") => Some((*text).to_owned()),
        words => Some(words.join(" ")),
    }
}

/// A Codex answer that says the command still runs. Only the lines before `Output:` are
/// Codex's own.
fn still_runs(text: &str) -> bool {
    text.lines()
        .take_while(|line| *line != "Output:")
        .any(|line| line.starts_with("Process running with session ID"))
}

/// The files an edit call names.
fn edited(name: &str, input: &str) -> Vec<String> {
    static HEADER: LazyLock<Option<Regex>> = LazyLock::new(|| {
        // omp `@@:open path` and `[path#hash]`, Codex `*** Update File: path`.
        Regex::new(
            r"(?m)^(?:@@:open (?P<a>.+)|\[(?P<b>[^\]\n#]+)#[^\]\n]*\]|\*\*\* (?:Add|Update|Delete) File: (?P<c>.+))$",
        )
        .ok()
    });
    let args = serde_json::from_str::<Value>(input).ok();
    if let Some(args) = &args
        && let Some(path) = ["path", "file_path", "notebook_path"]
            .iter()
            .find_map(|key| args[*key].as_str())
    {
        return vec![path.to_owned()];
    }
    let patch = args
        .as_ref()
        .and_then(|args| args["input"].as_str())
        .unwrap_or(if name == "apply_patch" { input } else { "" });
    HEADER
        .as_ref()
        .map(|re| {
            re.captures_iter(patch)
                .filter_map(|found| {
                    let path = found
                        .name("a")
                        .or_else(|| found.name("b"))
                        .or_else(|| found.name("c"))?;
                    Some(path.as_str().trim().to_owned())
                })
                .collect()
        })
        .unwrap_or_default()
}

/// An omp read path without its line selector (`a.md:10-20`, `a.md:raw:5`).
fn without_selector(path: &str) -> &str {
    static SELECTOR: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"(?::(?:raw|-?\d[\d,+-]*))+$").ok());
    SELECTOR
        .as_ref()
        .and_then(|re| re.find(path))
        .map_or(path, |found| &path[..found.start()])
}

fn is_document(path: &str) -> bool {
    let lower = path.to_lowercase();
    lower.ends_with(".md") || lower.ends_with(".txt")
}

/// `/a`, `C:/a` or `~/a`, after [`slashes`].
fn is_absolute(path: &str) -> bool {
    path.starts_with(['/', '~']) || path.as_bytes().get(1) == Some(&b':')
}

#[cfg(test)]
mod tests {
    use super::*;

    const OMP: &str = include_str!("../../tests/fixtures/agent_review/omp.jsonl");
    const CLAUDE: &str = include_str!("../../tests/fixtures/agent_review/claude.jsonl");
    const CODEX: &str = include_str!("../../tests/fixtures/agent_review/codex.jsonl");

    fn projects() -> Vec<(String, Vec<String>)> {
        vec![("C:/repo".into(), vec!["sh scripts/verify.sh".into()])]
    }

    fn read(format: &UsageFormat, subagent: bool, text: &str) -> FileFacts {
        let projects = projects();
        let mut reader = FactsReader::new(format, subagent, &projects).unwrap();
        for line in text.lines() {
            reader.line(line.as_bytes());
        }
        reader.finish()
    }

    fn omp(lines: &[Value]) -> FileFacts {
        let mut text = String::from("{\"type\":\"session\",\"cwd\":\"C:\\\\repo\"}\n");
        for line in lines {
            text.push_str(&line.to_string());
            text.push('\n');
        }
        read(&UsageFormat::OmpJsonl, false, &text)
    }

    fn call(id: &str, name: &str, arguments: Value) -> Value {
        serde_json::json!({"type": "message", "message": {"role": "assistant", "content": [
            {"type": "toolCall", "id": id, "name": name, "arguments": arguments}]}})
    }

    fn result(id: &str, text: &str, is_error: bool) -> Value {
        serde_json::json!({"type": "message", "message": {"role": "toolResult", "toolCallId": id,
            "isError": is_error, "content": [{"type": "text", "text": text}]}})
    }

    fn kinds(facts: &FileFacts) -> Vec<WorkKind> {
        facts.work.iter().map(|work| work.kind).collect()
    }

    /// The same story told by each agent: a review request, a hidden check that failed, a code
    /// edit, a verify, a commit, a request for a clearer answer.
    #[test]
    fn the_three_formats_give_the_same_facts() {
        let omp = read(&UsageFormat::OmpJsonl, false, OMP);
        assert_eq!(omp.folder.as_deref(), Some("C:/repo"));
        assert_eq!(omp.prompts.len(), 2);
        assert_eq!(omp.reviews.iter().map(|h| h.turn).collect::<Vec<_>>(), [1]);
        assert_eq!(omp.unclear.iter().map(|h| h.turn).collect::<Vec<_>>(), [2]);
        assert_eq!(omp.responses, 6);
        assert!(matches!(
            omp.hidden.as_slice(),
            [Hidden { suspect: true, .. }]
        ));
        assert_eq!(
            kinds(&omp),
            [WorkKind::Edit, WorkKind::Verified, WorkKind::Commit]
        );
        let document = &omp.reads["docs/PROGRESS.md"];
        assert_eq!(
            (document.hits.len(), document.hits[0].turn, document.chars),
            (1, 1, 5)
        );
        assert_eq!(read(&UsageFormat::ClaudeJsonl, false, CLAUDE), omp);
        // Codex reads files through shell commands, so it has no reads.
        let codex = read(&UsageFormat::CodexJsonl, false, CODEX);
        let without_reads = FileFacts {
            reads: BTreeMap::new(),
            ..omp
        };
        assert_eq!(codex, without_reads);
    }

    #[test]
    fn failure_text_at_the_end_of_a_long_output_is_seen() {
        let output = format!("{}\ntest result: FAILED", "x".repeat(200_000));
        let facts = omp(&[
            call(
                "1",
                "bash",
                serde_json::json!({"command": "cargo test | tail"}),
            ),
            result("1", &output, false),
        ]);
        assert!(facts.hidden[0].suspect);
    }

    #[test]
    fn a_background_verify_counts_when_its_job_ends() {
        let start = serde_json::json!({"type": "message", "message": {"role": "toolResult",
            "toolCallId": "1", "isError": false, "details": {"async": {"state": "running"}},
            "content": [{"type": "text", "text": "Started job"}]}});
        let verify = call(
            "1",
            "bash",
            serde_json::json!({"command": "sh scripts/verify.sh"}),
        );
        let done = |text: &str| {
            serde_json::json!({"type": "custom", "customType": "job_result", "data": {
                "toolCallId": "1", "toolName": "bash",
                "result": {"content": [{"type": "text", "text": text}]}}})
        };
        assert_eq!(kinds(&omp(&[verify.clone(), start.clone()])), []);
        assert_eq!(
            kinds(&omp(&[verify.clone(), start.clone(), done("ok")])),
            [WorkKind::Verified]
        );
        assert_eq!(
            kinds(&omp(&[verify, start, done("test result: FAILED")])),
            []
        );
    }

    #[test]
    fn a_printed_exit_code_decides_a_verify() {
        let run = |output: &str| {
            let command = "sh scripts/verify.sh > v.log 2>&1; echo \"exit $?\"";
            kinds(&omp(&[
                call("1", "bash", serde_json::json!({ "command": command })),
                result("1", output, false),
            ]))
        };
        assert_eq!(run("exit 0"), [WorkKind::Verified]);
        assert_eq!(run("exit 1"), []);
    }

    #[test]
    fn a_clean_check_is_recorded_even_when_a_pipe_hides_its_exit_code() {
        let run = |command: &str, output: &str, is_error| {
            kinds(&omp(&[
                call("1", "bash", serde_json::json!({ "command": command })),
                result("1", output, is_error),
            ]))
        };
        assert_eq!(run("cargo test -p x", "ok", false), [WorkKind::Checked]);
        assert_eq!(run("cargo test | tail", "ok", false), [WorkKind::Checked]);
        assert_eq!(run("cargo test | tail", "2 failed", false), []);
        assert_eq!(run("cargo test", "", true), []);
        assert_eq!(run("ls", "ok", false), []);
        assert_eq!(
            run("sh scripts/verify.sh", "ok", false),
            [WorkKind::Verified]
        );
    }

    /// The start of a background command answers without an error; its end is not in the call's
    /// result, so it proves nothing.
    #[test]
    fn a_background_start_is_no_success_in_claude_and_codex() {
        let claude = |input: Value, extra: Value| {
            let call = serde_json::json!({"type": "assistant", "cwd": "C:\\repo", "message": {
                "content": [{"type": "tool_use", "id": "1", "name": "Bash", "input": input}]}});
            let answer = serde_json::json!({"type": "user", "toolUseResult": extra, "message": {
                "content": [{"type": "tool_result", "tool_use_id": "1", "content": "started"}]}});
            kinds(&read(
                &UsageFormat::ClaudeJsonl,
                false,
                &format!("{call}\n{answer}"),
            ))
        };
        let command = "sh scripts/verify.sh";
        let plain = serde_json::json!({ "command": command });
        assert_eq!(claude(plain.clone(), Value::Null), [WorkKind::Verified]);
        assert_eq!(
            claude(plain, serde_json::json!({"backgroundTaskId": "b1"})),
            []
        );
        let asked = serde_json::json!({"command": command, "run_in_background": true});
        assert_eq!(claude(asked, Value::Null), []);

        let codex = |status: &str| {
            let meta = serde_json::json!({"type": "session_meta", "payload": {"cwd": "C:\\repo"}});
            let call = serde_json::json!({"type": "response_item", "payload": {
                "type": "function_call", "call_id": "1", "name": "exec_command",
                "arguments": format!("{{\"cmd\":\"{command}\"}}")}});
            let answer = serde_json::json!({"type": "response_item", "payload": {
                "type": "function_call_output", "call_id": "1",
                "output": format!("Wall time: 1 s\n{status}\nOutput:\nProcess running with session ID 1")}});
            kinds(&read(
                &UsageFormat::CodexJsonl,
                false,
                &format!("{meta}\n{call}\n{answer}"),
            ))
        };
        assert_eq!(codex("Process exited with code 0"), [WorkKind::Verified]);
        assert_eq!(codex("Process running with session ID 7"), []);
    }

    #[test]
    fn only_successful_edits_of_project_code_count() {
        let edit = |input: &str| {
            kinds(&omp(&[
                call("1", "edit", serde_json::json!({ "input": input })),
                result("1", "ok", false),
            ]))
        };
        assert_eq!(edit("[src/a.rs#1f]\nx"), [WorkKind::Edit]);
        assert_eq!(
            edit("@@:open docs/a.md\nx\n@@:open src/b.rs\ny"),
            [WorkKind::Edit]
        );
        assert_eq!(edit("@@:open docs/a.md\nx"), []);
        assert_eq!(edit("@@:open C:/other/b.rs\nx"), []);
        assert_eq!(edit("@@:open local://plan.rs\nx"), []);
        let failed = omp(&[
            call("1", "write", serde_json::json!({"path": "src/a.rs"})),
            result("1", "no", true),
        ]);
        assert_eq!(kinds(&failed), []);
    }

    #[test]
    fn reads_of_one_document_add_up_whatever_the_selector() {
        let mut lines = Vec::new();
        for (id, path) in [
            ("1", "docs/P.md"),
            ("2", "C:\\repo\\docs\\P.md:5-9"),
            ("3", "docs/P.md:raw"),
        ] {
            lines.push(call(id, "read", serde_json::json!({ "path": path })));
            lines.push(result(id, "đủ", false));
        }
        lines.push(call(
            "4",
            "read",
            serde_json::json!({"path": "skill://x.md"}),
        ));
        lines.push(result("4", "no", false));
        let facts = omp(&lines);
        assert_eq!(facts.reads.len(), 1);
        let document = &facts.reads["docs/P.md"];
        assert_eq!((document.hits.len(), document.chars), (3, 6));
    }

    #[test]
    fn words_that_are_not_the_users_are_not_prompts() {
        let task = serde_json::json!({"type": "message", "message": {"role": "user",
            "attribution": "agent", "content": [{"type": "text", "text": "review it"}]}});
        let facts = omp(&[task]);
        assert!(facts.prompts.is_empty() && facts.reviews.is_empty());
        let sub = read(&UsageFormat::OmpJsonl, true, OMP);
        assert!(sub.prompts.is_empty() && sub.reads.is_empty());
        assert_eq!((sub.responses, sub.work.len()), (0, 3));
    }

    #[test]
    fn a_folder_has_one_spelling() {
        assert_eq!(slashes(r"c:\repo\"), "C:/repo");
        assert_eq!(slashes("/home/đ/"), "/home/đ");
        assert_eq!(slashes(""), "");
    }

    #[test]
    fn a_run_without_a_user_is_marked() {
        let one_shot = |format, line: &str| read(&format, false, line).one_shot;
        assert!(one_shot(
            UsageFormat::ClaudeJsonl,
            r#"{"type":"user","entrypoint":"sdk-cli"}"#
        ));
        assert!(!one_shot(
            UsageFormat::ClaudeJsonl,
            r#"{"type":"user","entrypoint":"cli"}"#
        ));
        assert!(one_shot(
            UsageFormat::CodexJsonl,
            r#"{"type":"session_meta","payload":{"source":"exec"}}"#
        ));
        assert!(!one_shot(
            UsageFormat::CodexJsonl,
            r#"{"type":"session_meta","payload":{"source":"cli"}}"#
        ));
    }

    #[test]
    fn broken_lines_are_skipped() {
        let text = format!("{{\n\n[1]\nnull\n{OMP}{{\"type\":");
        assert_eq!(
            read(&UsageFormat::OmpJsonl, false, &text),
            read(&UsageFormat::OmpJsonl, false, OMP)
        );
    }

    /// Facts are stored in the database: they must not hold what was said.
    #[test]
    fn facts_hold_no_transcript_text() {
        let json = serde_json::to_string(&read(&UsageFormat::OmpJsonl, false, OMP)).unwrap();
        assert!(OMP.contains("MARKER"));
        assert!(!json.contains("MARKER"), "{json}");
    }

    #[test]
    fn a_folder_is_not_inside_one_with_a_longer_name() {
        assert_eq!(inside("C:/repo/a", "c:/Repo"), Some("a"));
        assert_eq!(inside("C:/repo", "C:/repo"), Some(""));
        assert_eq!(inside("C:/repo-2/a", "C:/repo"), None);
        assert_eq!(inside("C:/đ", "C:/x1"), None);
    }
}
