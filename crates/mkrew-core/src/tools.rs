//! Small developer tools (SPEC §20T): text in, a result or an error with its place out.
//!
//! Pure: the clock, the time zone and random bytes are arguments. The input can hold tokens and
//! customer data, so an error message never quotes it, and nothing here slices it with a plain
//! index (a failed slice panics with the text, and panics are logged).

pub mod encode;
pub mod generate;
pub mod hash;
pub mod json;
pub mod jwt;
pub mod time;

/// The longest input of a tool, in bytes.
pub const INPUT_LIMIT: usize = 5 * 1024 * 1024;
/// The longest result, in bytes.
pub const OUTPUT_LIMIT: usize = 20 * 1024 * 1024;

/// Why a tool has no result.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{message}")]
pub struct ToolError {
    pub message: String,
    /// Line and column, from 1, in characters.
    pub at: Option<(usize, usize)>,
}

impl ToolError {
    pub fn new(message: impl Into<String>) -> ToolError {
        ToolError {
            message: message.into(),
            at: None,
        }
    }

    /// An error at byte `byte` of `text`.
    pub fn in_text(message: impl Into<String>, text: &str, byte: usize) -> ToolError {
        ToolError {
            message: message.into(),
            at: Some(place(text, byte)),
        }
    }

    pub(crate) fn too_long() -> ToolError {
        ToolError::new("The result is over 20 MiB.")
    }
}

/// One line of a result that is a list.
#[derive(Clone, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub value: String,
    pub note: Option<String>,
}

impl Row {
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Row {
        Row {
            label: label.into(),
            value: value.into(),
            note: None,
        }
    }
}

/// Line and column (from 1, in characters) of byte `byte` of `text`; past the end is the end.
fn place(text: &str, byte: usize) -> (usize, usize) {
    let (mut line, mut column) = (1, 1);
    for (at, c) in text.char_indices() {
        // Inside a character: that character.
        if at + c.len_utf8() > byte {
            break;
        }
        if c == '\n' {
            line += 1;
            column = 1;
        } else {
            column += 1;
        }
    }
    (line, column)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_counts_characters_not_bytes() {
        assert_eq!(place("éa\nbüx", 0), (1, 1));
        assert_eq!(place("éa\nbüx", 1), (1, 1));
        assert_eq!(place("éa\nbüx", 2), (1, 2));
        assert_eq!(place("éa\nbüx", 7), (2, 3));
        assert_eq!(place("ab", 99), (1, 3));
        assert_eq!(place("", 0), (1, 1));
    }
}
