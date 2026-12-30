//! Base64 and URL encoding.

use std::fmt::Write as _;

use base64::Engine as _;
use base64::alphabet;
use base64::engine::general_purpose::{GeneralPurpose, GeneralPurposeConfig};
use base64::engine::{DecodePaddingMode, general_purpose as engines};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

use super::ToolError;

/// How many bytes of a binary result are shown.
const HEX_BYTES: usize = 4096;

/// What decoded bytes are.
pub enum Decoded {
    Text(String),
    /// Not UTF-8: the size and a hex view of the first bytes.
    Binary {
        len: usize,
        hex: String,
    },
}

/// Reads both alphabets once `-` and `_` are mapped, padded or not.
const ANY: GeneralPurpose = GeneralPurpose::new(
    &alphabet::STANDARD,
    GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
);

pub fn base64_encode(text: &str, url_safe: bool, padding: bool) -> String {
    let engine = match (url_safe, padding) {
        (false, true) => &engines::STANDARD,
        (false, false) => &engines::STANDARD_NO_PAD,
        (true, true) => &engines::URL_SAFE,
        (true, false) => &engines::URL_SAFE_NO_PAD,
    };
    engine.encode(text)
}

/// The bytes of Base64 text in either alphabet, white space ignored.
pub(super) fn base64_bytes(text: &str) -> Result<Vec<u8>, ToolError> {
    let clean: Vec<u8> = (text.bytes())
        .filter(|b| !b.is_ascii_whitespace())
        .map(|b| match b {
            b'-' => b'+',
            b'_' => b'/',
            b => b,
        })
        .collect();
    ANY.decode(&clean).map_err(|error| {
        use base64::DecodeError::{InvalidByte, InvalidLastSymbol, InvalidLength, InvalidPadding};
        match error {
            InvalidByte(at, _) | InvalidLastSymbol(at, _) => {
                // Back to the place in the text with its white space.
                let byte = (text.bytes().enumerate())
                    .filter(|(_, b)| !b.is_ascii_whitespace())
                    .nth(at)
                    .map_or(text.len(), |(byte, _)| byte);
                ToolError::in_text("This character is not valid Base64 here.", text, byte)
            }
            InvalidLength(_) => ToolError::new("The Base64 text is cut: characters are missing."),
            InvalidPadding => ToolError::new("The = signs at the end are wrong."),
        }
    })
}

pub fn base64_decode(text: &str) -> Result<Decoded, ToolError> {
    Ok(match String::from_utf8(base64_bytes(text)?) {
        Ok(text) => Decoded::Text(text),
        Err(error) => {
            let bytes = error.into_bytes();
            Decoded::Binary {
                len: bytes.len(),
                hex: hex_view(&bytes),
            }
        }
    })
}

/// `00000010  48 65 6c …`, sixteen bytes per line.
fn hex_view(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (index, line) in bytes.chunks(16).take(HEX_BYTES / 16).enumerate() {
        if index > 0 {
            out.push('\n');
        }
        // Writing to a `String` cannot fail.
        let _ = write!(out, "{:08x} ", index * 16);
        for byte in line {
            let _ = write!(out, " {byte:02x}");
        }
    }
    out
}

/// Everything but the unreserved characters of RFC 3986.
const COMPONENT: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// `form`: a space is `+`, as in a form body.
pub fn url_encode(text: &str, form: bool) -> String {
    let encoded = utf8_percent_encode(text, COMPONENT).to_string();
    if form {
        encoded.replace("%20", "+")
    } else {
        encoded
    }
}

pub fn url_decode(text: &str, form: bool) -> Result<String, ToolError> {
    let bytes = text.as_bytes();
    // The byte at `at` and how many bytes of the text it took.
    let step = |at: usize| match bytes.get(at) {
        None => Ok(None),
        Some(b'%') => {
            let digit = |at: usize| bytes.get(at).and_then(|b| char::from(*b).to_digit(16));
            match (digit(at + 1), digit(at + 2)) {
                (Some(high), Some(low)) => Ok(Some(((high * 16 + low) as u8, 3))),
                _ => Err(ToolError::in_text(
                    "A % needs two hex digits after it.",
                    text,
                    at,
                )),
            }
        }
        Some(b'+') if form => Ok(Some((b' ', 1))),
        Some(byte) => Ok(Some((*byte, 1))),
    };
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some((byte, taken)) = step(at)? {
        out.push(byte);
        at += taken;
    }
    String::from_utf8(out).map_err(|error| {
        let mut at = 0;
        for _ in 0..error.utf8_error().valid_up_to() {
            if let Ok(Some((_, taken))) = step(at) {
                at += taken;
            }
        }
        ToolError::in_text("The decoded bytes are not UTF-8 text here.", text, at)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(decoded: Decoded) -> String {
        match decoded {
            Decoded::Text(text) => text,
            Decoded::Binary { .. } => panic!("binary"),
        }
    }

    #[test]
    fn base64_has_two_alphabets_and_optional_padding() {
        assert_eq!(base64_encode("a?>~", false, true), "YT8+fg==");
        assert_eq!(base64_encode("a?>~", true, true), "YT8-fg==");
        assert_eq!(base64_encode("a?>~", true, false), "YT8-fg");
        assert_eq!(base64_encode("a?>~", false, false), "YT8+fg");
        for encoded in ["YT8+fg==", "YT8-fg==", "YT8-fg", " YT8+\r\nfg\n"] {
            assert_eq!(text(base64_decode(encoded).unwrap()), "a?>~", "{encoded}");
        }
        assert_eq!(text(base64_decode("").unwrap()), "");
    }

    #[test]
    fn broken_base64_says_where() {
        let error = |text| base64_decode(text).err().unwrap();
        assert_eq!(error("YT8+\nf*==").at, Some((2, 2)));
        assert_eq!(error("éYT8").at, Some((1, 1)));
        assert!(error("YT8+f").message.contains("cut"));
    }

    #[test]
    fn bytes_that_are_not_text_show_as_hex() {
        let Decoded::Binary { len, hex } = base64_decode("/wABAgMEBQYHCAkKCwwNDg8Q").unwrap()
        else {
            panic!("text");
        };
        assert_eq!(len, 18);
        assert_eq!(
            hex,
            "00000000  ff 00 01 02 03 04 05 06 07 08 09 0a 0b 0c 0d 0e\n00000010  0f 10"
        );
        let long = engines::STANDARD.encode(vec![0xff; 10_000]);
        let Decoded::Binary { len, hex } = base64_decode(&long).unwrap() else {
            panic!("text");
        };
        assert_eq!((len, hex.lines().count()), (10_000, 256));
    }

    #[test]
    fn url_text_encodes_and_comes_back() {
        assert_eq!(url_encode("a b&c=é~/+", false), "a%20b%26c%3D%C3%A9~%2F%2B");
        assert_eq!(url_encode("a b+", true), "a+b%2B");
        for form in [false, true] {
            let original = "a b&c=é~/+%";
            let encoded = url_encode(original, form);
            assert_eq!(url_decode(&encoded, form).unwrap(), original);
        }
        assert_eq!(url_decode("a+b", false).unwrap(), "a+b");
        assert_eq!(url_decode("a+b", true).unwrap(), "a b");
    }

    #[test]
    fn a_broken_percent_or_text_says_where() {
        let at = |text| url_decode(text, false).unwrap_err().at;
        assert_eq!(at("é%4"), Some((1, 2)));
        assert_eq!(at("ab%"), Some((1, 3)));
        assert_eq!(at("%zz"), Some((1, 1)));
        assert_eq!(at("%41%ffb"), Some((1, 4)));
    }
}
