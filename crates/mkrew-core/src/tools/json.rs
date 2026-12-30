//! JSON: only the white space between tokens changes, so key order, duplicate keys, the digits of
//! numbers and the escapes in strings stay as typed.

use serde::de::IgnoredAny;

use super::{OUTPUT_LIMIT, ToolError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Indent {
    Two,
    Four,
    Tab,
}

impl Indent {
    fn text(self) -> &'static str {
        match self {
            Indent::Two => "  ",
            Indent::Four => "    ",
            Indent::Tab => "\t",
        }
    }
}

pub fn format(text: &str, indent: Indent) -> Result<String, ToolError> {
    lay_out(text, Some(indent.text()))
}

pub fn minify(text: &str) -> Result<String, ToolError> {
    lay_out(text, None)
}

/// `text` as one JSON string, with its quotes.
pub fn escape(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// The text of one JSON string, with or without its outer quotes.
pub fn unescape(text: &str) -> Result<String, ToolError> {
    let string = text.trim();
    let lead = text.len() - text.trim_start().len();
    let quoted;
    // `before`: how many bytes of what is parsed are not the user's.
    let (parsed, before) = if string.len() > 1 && string.starts_with('"') && string.ends_with('"') {
        (string, 0)
    } else {
        quoted = format!("\"{string}\"");
        (quoted.as_str(), 1)
    };
    serde_json::from_str(parsed).map_err(|error| {
        let (message, at) = problem(&error, parsed);
        let at = (lead + at).saturating_sub(before);
        ToolError::in_text(message, text, at.min(lead + string.len()))
    })
}

/// `serde_json`'s message without its place, and the byte of `text` it is about.
fn problem(error: &serde_json::Error, text: &str) -> (String, usize) {
    let message = error.to_string();
    let message = message.split(" at line ").next().unwrap_or_default();
    let mut chars = message.chars();
    let message = chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect::<String>())
        .unwrap_or_default();
    let before = text.split_inclusive('\n').take(error.line().max(1) - 1);
    let start: usize = before.map(str::len).sum();
    // Column 0 is the line break before the line.
    let at = (start + error.column()).saturating_sub(1);
    // For a control character the reader stands on it or right before it.
    let control = |at: &usize| text.as_bytes().get(*at).is_some_and(|byte| *byte < 0x20);
    let at = if message.starts_with("Control character") {
        [at, at + 1].into_iter().find(control).unwrap_or(at)
    } else {
        at
    };
    (message, at)
}

/// Checks `text`, then writes its tokens with the white space of `indent` (`None`: none).
fn lay_out(text: &str, indent: Option<&str>) -> Result<String, ToolError> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    // `IgnoredAny` skips values without recursion: a deep text cannot overflow the stack.
    serde_json::from_str::<IgnoredAny>(text).map_err(|error| {
        let (message, at) = problem(&error, text);
        ToolError::in_text(message, text, at)
    })?;
    let bytes = text.as_bytes();
    let next_token = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        at
    };
    let mut out = String::with_capacity(text.len());
    let mut depth = 0usize;
    let mut at = next_token(0);
    let line = |out: &mut String, depth: usize| match indent {
        // Checked before writing: the indent of a deep text grows with its square.
        Some(step) if out.len() + step.len() * depth > OUTPUT_LIMIT => Err(ToolError::too_long()),
        Some(step) => {
            out.push('\n');
            for _ in 0..depth {
                out.push_str(step);
            }
            Ok(())
        }
        None => Ok(()),
    };
    while let Some(&byte) = bytes.get(at) {
        let mut end = at + 1;
        match byte {
            b'{' | b'[' => {
                out.push(char::from(byte));
                let inside = next_token(end);
                match bytes.get(inside) {
                    Some(&close @ (b'}' | b']')) => {
                        out.push(char::from(close));
                        end = inside + 1;
                    }
                    _ => {
                        depth += 1;
                        line(&mut out, depth)?;
                    }
                }
            }
            b'}' | b']' => {
                depth = depth.saturating_sub(1);
                line(&mut out, depth)?;
                out.push(char::from(byte));
            }
            b',' => {
                out.push(',');
                line(&mut out, depth)?;
            }
            b':' => out.push_str(if indent.is_some() { ": " } else { ":" }),
            b'"' => {
                while let Some(&inner) = bytes.get(end) {
                    end += if inner == b'\\' { 2 } else { 1 };
                    if inner == b'"' {
                        break;
                    }
                }
                out.push_str(text.get(at..end).unwrap_or_default());
            }
            _ => {
                let more = |b: &u8| !b.is_ascii_whitespace() && !b",:]}".contains(b);
                while bytes.get(end).is_some_and(more) {
                    end += 1;
                }
                out.push_str(text.get(at..end).unwrap_or_default());
            }
        }
        at = next_token(end);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_white_space_changes() {
        let text = " { \"b\" : 12345678901234567890.10 , \"b\":1,\n\"\\u0061\\\"\": -0.0e+5 } ";
        assert_eq!(
            minify(text).unwrap(),
            "{\"b\":12345678901234567890.10,\"b\":1,\"\\u0061\\\"\":-0.0e+5}"
        );
        assert_eq!(
            format(text, Indent::Tab).unwrap(),
            "{\n\t\"b\": 12345678901234567890.10,\n\t\"b\": 1,\n\t\"\\u0061\\\"\": -0.0e+5\n}"
        );
    }

    #[test]
    fn empty_containers_stay_on_one_line_and_strings_keep_their_brackets() {
        assert_eq!(
            format("{\"a\":[ ],\"b\":{},\"c\":[1,\"x{, :\\\\\"]}", Indent::Two).unwrap(),
            "{\n  \"a\": [],\n  \"b\": {},\n  \"c\": [\n    1,\n    \"x{, :\\\\\"\n  ]\n}"
        );
        assert_eq!(format(" true ", Indent::Four).unwrap(), "true");
        assert_eq!(minify("\u{feff}[1]").unwrap(), "[1]");
    }

    #[test]
    fn a_formatted_text_formats_to_itself() {
        let once = format("[{\"a\":[1,{\"b\":null}]},\"é\"]", Indent::Two).unwrap();
        assert_eq!(format(&once, Indent::Two).unwrap(), once);
        assert_eq!(minify(&once).unwrap(), "[{\"a\":[1,{\"b\":null}]},\"é\"]");
    }

    #[test]
    fn an_error_points_at_the_character() {
        let at = |text| format(text, Indent::Two).unwrap_err().at;
        assert_eq!(at("{\"é\": x}"), Some((1, 7)));
        assert_eq!(at("{\n  \"é\": 1,\n  \"b\" 2\n}"), Some((3, 7)));
        assert_eq!(at("[1] [2]"), Some((1, 5)));
        assert_eq!(at("[\"a\tb\"]"), Some((1, 4)));
        assert_eq!(at("[\"a\nb\"]"), Some((1, 4)));
        assert!(at("[1,").is_some());
        assert!(at("").is_some());
        assert!(at("{} // note").is_some());
        let error = minify("[secret]").unwrap_err();
        assert!(!error.message.contains("secret"), "{}", error.message);
        assert!(!error.message.contains("line"), "{}", error.message);
    }

    #[test]
    fn a_deep_text_neither_overflows_the_stack_nor_fills_the_memory() {
        let deep = "[".repeat(100_000) + &"]".repeat(100_000);
        assert_eq!(minify(&deep).unwrap(), deep);
        let error = format(&deep, Indent::Two).unwrap_err();
        assert_eq!(error, ToolError::too_long());
    }

    #[test]
    fn strings_escape_and_come_back() {
        let text = "a \"b\"\n\\c\té";
        assert_eq!(escape(text), "\"a \\\"b\\\"\\n\\\\c\\té\"");
        assert_eq!(unescape(&escape(text)).unwrap(), text);
        assert_eq!(unescape("{\\\"a\\\":1}").unwrap(), "{\"a\":1}");
        assert_eq!(unescape("").unwrap(), "");
        assert_eq!(unescape("ab\\q").unwrap_err().at, Some((1, 4)));
        assert_eq!(unescape("\n\n  ab\\q").unwrap_err().at, Some((3, 6)));
        assert_eq!(unescape(" \"ab\\q\"").unwrap_err().at, Some((1, 6)));
        assert_eq!(unescape("a\nb").unwrap_err().at, Some((1, 2)));
    }
}
