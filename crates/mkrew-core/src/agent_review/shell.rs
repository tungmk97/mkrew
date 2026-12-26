//! What a shell command does, as far as Agent Review needs it: does it check the code, can a
//! pipe hide that the check failed, does it commit.
//!
//! ponytail: a small splitter, not a shell parser. `$(…)` and `eval "…"` are not looked into;
//! use a real parser if the gate shows that they matter.

use std::sync::LazyLock;

use regex::Regex;

/// What one command line does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Command {
    /// It runs a build, test or lint command, or the project's verify command.
    pub check: bool,
    /// Such a command is piped to `tail` or `head`, so its exit code is lost.
    pub hidden: bool,
    /// It runs the project's verify command, and no pipe to `tail` or `head` hides the result.
    pub verify: bool,
    /// It runs `git commit`.
    pub commit: bool,
}

/// Reads `command`; `verify` holds the project's verify commands.
pub fn read(command: &str, verify: &[String]) -> Command {
    let verify: Vec<Vec<&str>> = verify
        .iter()
        .map(|v| program(v))
        .filter(|words| !words.is_empty())
        .collect();
    let guarded = command.contains("pipefail") || command.contains("PIPESTATUS");
    let mut out = Command::default();
    for stages in pipelines(command) {
        let stages: Vec<Vec<&str>> = stages.iter().map(|stage| program(stage)).collect();
        for (at, words) in stages.iter().enumerate() {
            let is_verify = verify.iter().any(|v| starts_with(words, v));
            let cut = !guarded
                && stages[at + 1..]
                    .iter()
                    .any(|next| matches!(name(next), "tail" | "head"));
            out.commit |= is_commit(words);
            if is_verify || is_check(words) {
                out.check = true;
                out.hidden |= cut;
                out.verify |= is_verify && !cut;
            }
        }
    }
    out
}

/// Text a failed check leaves in its output.
pub fn looks_failed(output: &str) -> bool {
    static FAILED: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r"test result: FAILED|error: could not compile|error\[E\d+\]|\b[1-9]\d* failed\b|npm ERR!|error TS\d+|Build FAILED|^FAIL\b|--- FAIL:",
        )
        .ok()
    });
    FAILED.as_ref().is_some_and(|re| re.is_match(output))
}

/// The pipelines of `command`, each as its stages. Quotes and here-documents are respected.
fn pipelines(command: &str) -> Vec<Vec<String>> {
    let text = without_heredocs(command);
    let mut all = Vec::new();
    let mut stages = Vec::new();
    let mut stage = String::new();
    let mut quote: Option<char> = None;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(open) = quote {
            stage.push(c);
            if c == '\\' && open == '"' {
                stage.extend(chars.next());
            } else if c == open {
                quote = None;
            }
            continue;
        }
        match c {
            '\'' | '"' => {
                quote = Some(c);
                stage.push(c);
            }
            // A line that goes on; elsewhere a Windows path separator or an escape.
            '\\' => match chars.next() {
                Some('\n') => stage.push(' '),
                Some(next) => stage.extend([c, next]),
                None => stage.push(c),
            },
            '|' if chars.peek() != Some(&'|') => {
                chars.next_if_eq(&'&');
                stages.push(std::mem::take(&mut stage));
            }
            // `2>&1`, `>&2` and `&>file` are redirections, not the end of a command.
            '&' if stage.ends_with('>') || chars.peek() == Some(&'>') => stage.push(c),
            '|' | '&' | ';' | '\n' => {
                chars.next_if_eq(&c);
                stages.push(std::mem::take(&mut stage));
                all.push(std::mem::take(&mut stages));
            }
            _ => stage.push(c),
        }
    }
    stages.push(stage);
    all.push(stages);
    all
}

/// `command` without the bodies of its here-documents: they are data.
fn without_heredocs(command: &str) -> String {
    static OPEN: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r#"(?:^|[^<])<<-?\s*['"\\]?(\w+)"#).ok());
    let mut out = String::with_capacity(command.len());
    let mut end: Option<String> = None;
    for line in command.lines() {
        if let Some(word) = &end {
            if line.trim() == word {
                end = None;
            }
            continue;
        }
        end = OPEN
            .as_ref()
            .and_then(|re| re.captures(line))
            .map(|found| found[1].to_owned());
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// The words of a stage from its program on: assignments, wrappers and interpreters before a
/// script are dropped.
fn program(stage: &str) -> Vec<&str> {
    let mut words: Vec<&str> = stage
        .split_whitespace()
        .map(|word| word.trim_matches(['(', ')', '{', '}', '"', '\'']))
        .filter(|word| !word.is_empty())
        .collect();
    loop {
        let Some(first) = words.first().copied() else {
            return words;
        };
        let assignment = first.split_once('=').is_some_and(|(name, _)| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
        let drop = match base(first) {
            _ if assignment => 1,
            "time" | "sudo" | "env" | "command" | "exec" | "npx" | "bunx" | "then" | "do"
            | "if" | "!" => 1,
            "timeout" => 2,
            "uv" | "poetry" if words.get(1) == Some(&"run") => 2,
            "python" | "python3" | "py" if words.get(1) == Some(&"-m") => 2,
            // `sh -c "…"` runs text, not a script; its words are read as they stand.
            "sh" | "bash" | "zsh" | "pwsh" | "powershell" => {
                1 + words[1..].iter().take_while(|w| w.starts_with('-')).count()
            }
            _ => return words,
        };
        words.drain(..drop.min(words.len()));
    }
}

/// The program name of a path: no folder and no `.exe`.
fn base(word: &str) -> &str {
    let file = word.rsplit(['/', '\\']).next().unwrap_or(word);
    file.strip_suffix(".exe").unwrap_or(file)
}

fn name<'a>(words: &[&'a str]) -> &'a str {
    words.first().map_or("", |word| base(word))
}

/// `words` start with the verify command `verify`; its first word may be the end of a path.
fn starts_with(words: &[&str], verify: &[&str]) -> bool {
    let (Some(first), Some(want)) = (words.first(), verify.first()) else {
        return false;
    };
    let first = first.replace('\\', "/");
    let want = want.replace('\\', "/");
    let want = want.trim_start_matches("./");
    let same = first
        .strip_suffix(want)
        .is_some_and(|before| before.is_empty() || before.ends_with('/'));
    same && words.len() >= verify.len() && words[1..verify.len()] == verify[1..]
}

fn is_check(words: &[&str]) -> bool {
    let mut args = words
        .iter()
        .skip(1)
        .copied()
        .filter(|word| !word.starts_with(['-', '+']));
    match name(words) {
        "cargo" => matches!(
            args.next(),
            Some("test" | "t" | "check" | "c" | "clippy" | "build" | "b" | "nextest")
        ),
        "npm" | "pnpm" | "yarn" | "bun" => {
            let script = match args.next() {
                Some("run" | "run-script" | "exec") => args.next(),
                first => first,
            };
            script.is_some_and(|script| {
                let task = script.split([':', '-']).next().unwrap_or(script);
                matches!(
                    task,
                    "test" | "build" | "lint" | "check" | "typecheck" | "type" | "tsc"
                )
            })
        }
        "pytest" | "tsc" => true,
        "dotnet" => matches!(args.next(), Some("test" | "build")),
        "go" => matches!(args.next(), Some("test" | "build" | "vet")),
        _ => false,
    }
}

fn is_commit(words: &[&str]) -> bool {
    if name(words) != "git" {
        return false;
    }
    let mut rest = words[1..].iter();
    while let Some(word) = rest.next() {
        match *word {
            // Options with a value before the subcommand.
            "-C" | "-c" => {
                rest.next();
            }
            option if option.starts_with('-') => {}
            subcommand => return subcommand == "commit",
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verify() -> Vec<String> {
        vec!["sh scripts/verify.sh".into()]
    }

    fn hidden(command: &str) -> bool {
        read(command, &verify()).hidden
    }

    #[test]
    fn a_check_piped_to_tail_or_head_is_hidden() {
        for command in [
            "cargo test -p x 2>&1 | tail -20",
            "cd a && RUST_LOG=x cargo +nightly clippy --all | grep warn | head",
            "npm run build |& tail",
            "pnpm test:unit | tail -5",
            "npx tsc --noEmit | head -40",
            "python -m pytest -q | tail",
            "timeout 600 dotnet test | tail -3",
            "cargo test \\\n  -p x | tail",
            "sh scripts/verify.sh | tail -5",
            "\"$PWD/tools/cargo.exe\" build | tail",
        ] {
            assert!(hidden(command), "{command}");
        }
    }

    #[test]
    fn other_commands_are_not_hidden() {
        for command in [
            "cargo test -p x",
            "cargo test > log.txt 2>&1; tail log.txt",
            "set -o pipefail; cargo test | tail",
            "cargo test | tail; echo ${PIPESTATUS[0]}",
            "cargo test || tail log.txt",
            "git log | head",
            "echo 'cargo test | tail'",
            "cargo --version | head -1",
            "cat <<'EOF' > notes.md\ncargo test | tail\nEOF",
            "cargo test | grep FAILED",
        ] {
            assert!(!hidden(command), "{command}");
        }
    }

    #[test]
    fn verify_counts_only_when_its_result_can_be_seen() {
        for command in [
            "sh scripts/verify.sh",
            "bash ./scripts/verify.sh --fast",
            "pwsh -File C:\\repo\\scripts\\verify.sh",
            "cd x; sh \"$PWD/scripts/verify.sh\" && git add .",
        ] {
            assert!(read(command, &verify()).verify, "{command}");
        }
        for command in [
            "sh scripts/verify.sh | tail",
            "cat scripts/verify.sh",
            "sh scripts/not-verify.sh",
            "cargo test",
        ] {
            assert!(!read(command, &verify()).verify, "{command}");
        }
        assert!(!read("sh scripts/verify.sh", &[]).verify);
    }

    #[test]
    fn commits_are_found_behind_git_options() {
        for command in [
            "git commit -m x",
            "git -C ../a -c user.email=x commit -F msg",
            "git add . && git commit -qm 'a; b'",
        ] {
            assert!(read(command, &[]).commit, "{command}");
        }
        for command in ["git log --grep commit", "echo git commit", "git status"] {
            assert!(!read(command, &[]).commit, "{command}");
        }
    }

    #[test]
    fn failure_text_is_told_from_success() {
        for text in [
            "test result: FAILED. 1 passed",
            "== 12 failed, 3 passed ==",
            "error[E0433]: x",
            "src/a.ts(1,2): error TS2322: x",
        ] {
            assert!(looks_failed(text), "{text}");
        }
        for text in [
            "test result: ok. 5 passed; 0 failed",
            "5 flows, 0 with issues",
        ] {
            assert!(!looks_failed(text), "{text}");
        }
    }
}
