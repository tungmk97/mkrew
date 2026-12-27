//! The pieces of a transcript behind a finding, read again only when the user asks for them.

use std::collections::{BTreeSet, HashMap};

use mkrew_protocol::agent_review::{Group, Hit};
use serde_json::Value;

use super::facts::command_text;
use super::shell;
use super::suggest::mask;
use crate::profile::UsageFormat;
use crate::thread::{self, Format, Line};

/// Characters of one excerpt; of an output, its end.
const TEXT_MAX: usize = 1_500;
const OUTPUT_MAX: usize = 500;

/// A piece of a transcript, already masked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Piece {
    pub hit: Hit,
    pub text: String,
}

/// Collects the pieces of one transcript that belong to `hits`.
pub struct ExcerptReader {
    format: Format,
    group: Group,
    turns: BTreeSet<u32>,
    times: BTreeSet<i64>,
    turn: u32,
    /// Shell calls and commits without a result: when, and what ran.
    calls: HashMap<String, (Hit, String)>,
    pieces: Vec<Piece>,
}

impl ExcerptReader {
    /// `None` for an unknown format.
    pub fn new(format: &UsageFormat, group: Group, hits: &[Hit]) -> Option<Self> {
        Some(Self {
            format: Format::of(format)?,
            group,
            turns: hits.iter().map(|hit| hit.turn).collect(),
            times: hits.iter().filter_map(|hit| hit.at).collect(),
            turn: 0,
            calls: HashMap::new(),
            pieces: Vec::new(),
        })
    }

    pub fn line(&mut self, line: &[u8]) {
        let Ok(value) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        let at = value["timestamp"].as_str().and_then(thread::stamp_ms);
        if value["customType"] == "job_result" {
            let data = &value["data"];
            let text = thread::result_text(&data["result"]["content"]);
            self.result(data["toolCallId"].as_str().unwrap_or_default(), &text, at);
            return;
        }
        let background = value["message"]["details"]["async"]["state"] == "running";
        for line in thread::decode(self.format, &value, true) {
            match line {
                Line::Prompt(prompt) if value["isSidechain"] != true => {
                    self.turn += 1;
                    // Where a long session could be split shows only in all of its prompts.
                    let wanted = match self.group {
                        Group::RepeatedReview | Group::UnclearAnswers => {
                            self.turns.contains(&self.turn)
                        }
                        Group::LongSessions => true,
                        _ => false,
                    };
                    if wanted {
                        self.keep(at, &prompt);
                    }
                }
                Line::Tool(call) => {
                    if let Some(command) = self.command(&call.name, &call.input) {
                        let hit = Hit {
                            turn: self.turn,
                            at,
                        };
                        self.calls.insert(call.id, (hit, command));
                    }
                }
                Line::Result { id, result, .. } if !background => {
                    self.result(&id, &result.text, at);
                }
                _ => {}
            }
        }
    }

    pub fn finish(self) -> Vec<Piece> {
        self.pieces
    }

    /// What a call runs, when the group is about commands and the call is one of its kind.
    fn command(&self, name: &str, input: &str) -> Option<String> {
        let commits = match self.group {
            Group::HiddenFailures => false,
            Group::CommitWithoutVerify => true,
            _ => return None,
        };
        let input: Value = serde_json::from_str(input).ok()?;
        if name == "eval" {
            let code = input["code"].as_str()?;
            return (commits && code.contains(".commit(")).then(|| code.to_owned());
        }
        let command = command_text(&input)?;
        let read = shell::read(&command, &[]);
        (if commits { read.commit } else { read.hidden }).then_some(command)
    }

    /// A hidden check is known by the time of its call, a commit by that of its result.
    fn result(&mut self, id: &str, output: &str, at: Option<i64>) {
        let Some((hit, command)) = self.calls.remove(id) else {
            return;
        };
        let wanted = [hit.at, at]
            .into_iter()
            .flatten()
            .any(|at| self.times.contains(&at));
        if wanted {
            // Masked before the cut: the rest of an address no longer looks like one.
            let text = format!(
                "$ {}\n{}",
                start(&mask(&command), TEXT_MAX - OUTPUT_MAX),
                end(&mask(output), OUTPUT_MAX)
            );
            self.pieces.push(Piece { hit, text });
        }
    }

    fn keep(&mut self, at: Option<i64>, text: &str) {
        self.pieces.push(Piece {
            hit: Hit {
                turn: self.turn,
                at,
            },
            text: start(&mask(text), TEXT_MAX),
        });
    }
}

fn start(text: &str, max: usize) -> String {
    match text.char_indices().nth(max) {
        Some((at, _)) => format!("{} […]", &text[..at]),
        None => text.to_owned(),
    }
}

fn end(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_owned();
    }
    let tail: String = text.chars().skip(count - max).collect();
    format!("[…] {tail}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const OMP: &str = include_str!("../../tests/fixtures/agent_review/omp.jsonl");

    /// 2026-01-01T00:00:00Z in epoch milliseconds.
    const T0: i64 = 1_767_225_600_000;

    fn read(group: Group, hits: &[Hit]) -> Vec<String> {
        let mut reader = ExcerptReader::new(&UsageFormat::OmpJsonl, group, hits).unwrap();
        for line in OMP.lines() {
            reader.line(line.as_bytes());
        }
        reader
            .finish()
            .into_iter()
            .map(|piece| piece.text)
            .collect()
    }

    fn hit(turn: u32, second: i64) -> Hit {
        Hit {
            turn,
            at: Some(T0 + second * 1000),
        }
    }

    #[test]
    fn a_prompt_group_gives_the_prompt_of_the_turn() {
        assert_eq!(
            read(Group::RepeatedReview, &[hit(1, 1)]),
            ["review the MARKER parser"]
        );
        assert_eq!(
            read(Group::UnclearAnswers, &[hit(2, 12)]),
            ["tôi chưa hiểu MARKER"]
        );
        assert_eq!(read(Group::LongSessions, &[hit(2, 12)]).len(), 2);
    }

    #[test]
    fn a_command_group_gives_the_command_and_the_end_of_its_output() {
        assert_eq!(
            read(Group::HiddenFailures, &[hit(1, 4)]),
            ["$ cargo test 2>&1 | tail -20\nMARKER\ntest result: FAILED"]
        );
        // The commit's time is that of its result.
        assert_eq!(
            read(Group::CommitWithoutVerify, &[hit(1, 11)]),
            ["$ git commit -m MARKER\ndone"]
        );
        assert!(read(Group::HiddenFailures, &[hit(1, 9)]).is_empty());
        assert!(read(Group::HeavyFiles, &[hit(1, 2)]).is_empty());
    }

    #[test]
    fn a_cut_leaves_no_part_of_a_secret() {
        let line = |second: u32, message: Value| {
            let time = format!("2026-01-01T00:00:{second:02}.000Z");
            serde_json::json!({"type": "message", "timestamp": time, "message": message})
                .to_string()
        };
        // The last 500 characters begin inside the address.
        let output = format!("https://x.example/reset?key=abc123def{}", " y".repeat(240));
        let lines = [
            line(
                1,
                serde_json::json!({"role": "assistant", "content": [{"type": "toolCall",
                    "id": "c", "name": "bash", "arguments": {"command": "cargo test | tail"}}]}),
            ),
            line(
                2,
                serde_json::json!({"role": "toolResult", "toolCallId": "c", "isError": false,
                    "content": [{"type": "text", "text": output}]}),
            ),
        ];
        let hits = [hit(0, 1)];
        let mut reader =
            ExcerptReader::new(&UsageFormat::OmpJsonl, Group::HiddenFailures, &hits).unwrap();
        for line in lines {
            reader.line(line.as_bytes());
        }
        let pieces = reader.finish();
        assert_eq!(pieces.len(), 1);
        assert!(!pieces[0].text.contains("abc123def"), "{}", pieces[0].text);
    }

    #[test]
    fn long_texts_are_cut_on_characters() {
        assert_eq!(start("đđđ", 2), "đđ […]");
        assert_eq!(end("đđđ", 2), "[…] đđ");
        assert_eq!((start("ab", 2), end("ab", 2)), ("ab".into(), "ab".into()));
    }
}
