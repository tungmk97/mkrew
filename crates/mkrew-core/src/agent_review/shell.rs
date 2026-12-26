//! What a shell command does, as far as Agent Review needs it: does it check the code, can a
//! pipe hide that the check failed, does it commit.
//!
//! ponytail: a small splitter, not a shell parser. `$(…)` and `eval "…"` are not looked into;
//! use a real parser if the gate shows that they matter.

use std::sync::LazyLock;

use regex::Regex;

/// How the result of the project's verify command can be known.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Verify {
    /// It did not run, or its exit code is lost.
    #[default]
    No,
    /// The whole command fails when the verify fails.
    Returned,
    /// A later command prints `$?`: see [`prints_success`].
    Printed,
}

/// What one command line does.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Command {
    /// It runs a build, test or lint command, or the project's verify command.
    pub check: bool,
    /// Such a command is piped to `tail` or `head`, so its exit code is lost.
    pub hidden: bool,
    pub verify: Verify,
    /// It runs `git commit`.
    pub commit: bool,
}

/// Commands joined by `|`.
#[derive(Default)]
struct Pipeline {
    stages: Vec<String>,
    /// `&&` follows: the next pipeline runs only when this one succeeds.
    and: bool,
    /// `&` follows: nothing waits for its exit code.
    background: bool,
}

/// Reads `command`; `verify` holds the project's verify commands. One may be a chain
/// (`cargo clippy && cargo test`).
pub fn read(command: &str, verify: &[String]) -> Command {
    let chains: Vec<Vec<Pipeline>> = verify.iter().map(|chain| pipelines(chain)).collect();
    let chains: Vec<Vec<Vec<&str>>> = chains
        .iter()
        .map(|chain| {
            let parts = chain.iter().filter_map(|part| part.stages.first());
            parts
                .map(|stage| program(stage))
                .filter(|words| !words.is_empty())
                .collect()
        })
        .filter(|chain: &Vec<_>| !chain.is_empty())
        .collect();
    let pipefail = command.contains("pipefail");
    let guarded = pipefail || command.contains("PIPESTATUS");
    let pipelines = pipelines(command);
    let all: Vec<Vec<Vec<&str>>> = pipelines
        .iter()
        .map(|pipeline| pipeline.stages.iter().map(|stage| program(stage)).collect())
        .collect();

    let mut out = Command::default();
    for stages in &all {
        for (at, words) in stages.iter().enumerate() {
            out.commit |= is_commit(words);
            let part = chains.iter().flatten().any(|part| starts_with(words, part));
            if part || is_check(words) {
                out.check = true;
                out.hidden |= !guarded
                    && stages[at + 1..]
                        .iter()
                        .any(|next| matches!(name(next), "tail" | "head"));
            }
        }
    }

    // `set -e`: a failure ends the script, so every separator works like `&&`.
    let stops = all
        .first()
        .and_then(|stages| stages.first())
        .is_some_and(|words| {
            name(words) == "set" && words.iter().any(|w| w.starts_with('-') && w.contains('e'))
        });
    let goes_on = |at: usize| stops || pipelines[at].and;
    // The pipeline `at` runs `part`, and its exit code is the pipeline's.
    let runs = |at: usize, part: &[&str]| {
        let stages = &all[at];
        stages.iter().enumerate().any(|(stage, words)| {
            starts_with(words, part) && (pipefail || stage + 1 == stages.len())
        })
    };
    for chain in &chains {
        for start in 0..all.len() {
            let end = start + chain.len();
            let found = end <= all.len()
                && (start..end).zip(chain).all(|(at, part)| runs(at, part))
                && (start..end - 1).all(goes_on)
                && !pipelines[end - 1].background;
            if !found {
                continue;
            }
            // Empty pipelines (a trailing newline or comment) run nothing.
            let last = (end..all.len())
                .rev()
                .find(|&at| all[at].iter().any(|words| !words.is_empty()))
                .unwrap_or(end - 1);
            if (end - 1..last).all(goes_on) {
                out.verify = Verify::Returned;
            } else if out.verify == Verify::No
                && pipelines
                    .get(end)
                    .is_some_and(|next| next.stages.iter().any(|stage| stage.contains("$?")))
            {
                out.verify = Verify::Printed;
            }
        }
    }
    out
}

/// The output of a [`Verify::Printed`] command says that the exit code was 0.
pub fn prints_success(output: &str) -> bool {
    static ZERO: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(r"(?im)\b(?:exit|code|status|verify)(?:[\w-]| code)*\W{1,3}0\s*$").ok()
    });
    ZERO.as_ref().is_some_and(|re| re.is_match(output))
}

/// Text a failed check leaves in its output.
pub fn looks_failed(output: &str) -> bool {
    static FAILED: LazyLock<Option<Regex>> = LazyLock::new(|| {
        Regex::new(
            r"test result: FAILED|error: could not compile|error\[E\d+\]|\b[1-9]\d* failed\b|npm ERR!|error TS\d+|Build FAILED|^FAIL\b|--- FAIL:|(?im:\b(?:exit|code|status|verify)(?:[\w-]| code)*\W{1,3}[1-9]\d*\s*$)",
        )
        .ok()
    });
    FAILED.as_ref().is_some_and(|re| re.is_match(output))
}

/// The pipelines of `command`. Quotes, comments and here-documents are respected.
fn pipelines(command: &str) -> Vec<Pipeline> {
    let text = without_heredocs(command);
    let mut all = Vec::new();
    let mut current = Pipeline::default();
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
            '#' if stage.is_empty() || stage.ends_with(char::is_whitespace) => {
                while chars.next_if(|c| *c != '\n').is_some() {}
            }
            // A line that goes on; elsewhere a Windows path separator or an escape.
            '\\' => match chars.next() {
                Some('\n') => stage.push(' '),
                Some(next) => stage.extend([c, next]),
                None => stage.push(c),
            },
            '|' if chars.peek() != Some(&'|') => {
                chars.next_if_eq(&'&');
                current.stages.push(std::mem::take(&mut stage));
            }
            // `2>&1`, `>&2` and `&>file` are redirections, not the end of a command.
            '&' if stage.ends_with('>') || chars.peek() == Some(&'>') => stage.push(c),
            '|' | '&' | ';' | '\n' => {
                let double = chars.next_if_eq(&c).is_some();
                current.stages.push(std::mem::take(&mut stage));
                current.and = c == '&' && double;
                current.background = c == '&' && !double;
                // The line end after `&&` does not end the chain.
                if current.and {
                    while chars.next_if(|c| c.is_whitespace()).is_some() {}
                }
                all.push(std::mem::take(&mut current));
            }
            _ => stage.push(c),
        }
    }
    current.stages.push(stage);
    all.push(current);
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
    same && words.len() >= verify.len()
        && words[1..verify.len()] == verify[1..]
        // `sh -c "verify | tail"`: the quoted text has its own pipe or separator.
        && !words[verify.len()..].iter().any(|word| matches!(*word, "|" | "||" | ";"))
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
            assert_eq!(
                read(command, &verify()).verify,
                Verify::Returned,
                "{command}"
            );
        }
        for command in [
            "sh scripts/verify.sh | tail",
            "cat scripts/verify.sh",
            "sh scripts/not-verify.sh",
            "cargo test",
        ] {
            assert_eq!(read(command, &verify()).verify, Verify::No, "{command}");
        }
        assert_eq!(read("sh scripts/verify.sh", &[]).verify, Verify::No);
    }

    #[test]
    fn a_verify_whose_exit_code_is_lost_does_not_count() {
        for command in [
            "sh scripts/verify.sh 2>&1 | tee v.log",
            "sh scripts/verify.sh | grep -v warn",
            "{ sh scripts/verify.sh; } 2>&1 | tail -5",
            "(cd x && sh scripts/verify.sh) | tail",
            "bash -c \"sh scripts/verify.sh | tail\"",
            "sh scripts/verify.sh > v.log 2>&1; tail v.log",
            "sh scripts/verify.sh || true",
            "sh scripts/verify.sh &",
            "sh scripts/verify.sh\ngit commit -m x",
        ] {
            assert_eq!(read(command, &verify()).verify, Verify::No, "{command}");
        }
        for command in [
            "set -o pipefail; sh scripts/verify.sh | tee v.log",
            "set -euo pipefail\nsh scripts/verify.sh\ngit commit -m x",
            "sh scripts/verify.sh && git add . && git commit -m x",
        ] {
            assert_eq!(
                read(command, &verify()).verify,
                Verify::Returned,
                "{command}"
            );
        }
    }

    #[test]
    fn a_printed_exit_code_is_read_from_the_output() {
        for command in [
            "sh scripts/verify.sh > v.log 2>&1; echo \"exit $?\"; tail v.log",
            "sh scripts/verify.sh; code=$?; echo \"code=$code\"",
        ] {
            assert_eq!(
                read(command, &verify()).verify,
                Verify::Printed,
                "{command}"
            );
        }
        for text in ["exit 0", "a\nVERIFY-EXIT 0\nb", "code=0", "exit code: 0"] {
            assert!(prints_success(text), "{text}");
        }
        for text in ["exit 1", "exit 101", "", "0 warnings", "Diff in a.rs"] {
            assert!(!prints_success(text), "{text}");
        }
    }

    #[test]
    fn a_verify_command_can_be_a_chain() {
        let chain = vec!["cargo clippy && cargo test".to_owned()];
        let verify = |command| read(command, &chain).verify;
        assert_eq!(verify("cargo clippy && cargo test"), Verify::Returned);
        assert_eq!(
            verify("cd a && cargo clippy --all && cargo test -p x"),
            Verify::Returned
        );
        assert_eq!(verify("cargo test"), Verify::No);
        assert_eq!(verify("cargo clippy; cargo test"), Verify::No);
        assert_eq!(verify("cargo clippy && cargo test | tail"), Verify::No);
    }

    #[test]
    fn a_comment_does_not_open_a_quote() {
        let command = "# don't skip this\nsh scripts/verify.sh # it's slow";
        assert_eq!(read(command, &verify()).verify, Verify::Returned);
        assert!(!hidden("cargo test # | tail"));
        assert!(hidden("echo a#b 'c # d' && cargo test | tail"));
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
            "a\nexit 101\nb",
            "code=1",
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
