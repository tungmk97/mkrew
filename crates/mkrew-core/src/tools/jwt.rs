//! Reads a JWT. Nothing is verified.

use super::encode::base64_bytes;
use super::json::{self, Indent};
use super::{Row, ToolError};

pub struct Jwt {
    /// Formatted JSON.
    pub header: String,
    /// Formatted JSON; `None` for an encrypted token.
    pub payload: Option<String>,
    /// `iat`, `nbf` and `exp`, in Unix seconds.
    pub times: Vec<(&'static str, i64)>,
}

pub fn decode(text: &str) -> Result<Jwt, ToolError> {
    // A token copied from a terminal or a mail can be broken over lines.
    let text = text.trim();
    let text = match text.get(..7) {
        Some(scheme) if scheme.eq_ignore_ascii_case("bearer ") => text.get(7..).unwrap_or_default(),
        _ => text,
    };
    let parts: Vec<&str> = text.split('.').collect();
    let (header, payload) = match parts.as_slice() {
        [header, payload, _] => (header, Some(payload)),
        [header, _, _, _, _] => (header, None),
        _ => {
            return Err(ToolError::new(
                "A JWT has three parts with a dot between them.",
            ));
        }
    };
    let header = part(header, "header")?;
    let payload = payload.map(|text| part(text, "payload")).transpose()?;
    let times = (payload.as_deref()).map(times).unwrap_or_default();
    Ok(Jwt {
        header,
        payload,
        times,
    })
}

fn part(text: &str, name: &str) -> Result<String, ToolError> {
    let bytes = base64_bytes(text)
        .map_err(|_| ToolError::new(format!("The {name} is not valid Base64.")))?;
    (String::from_utf8(bytes).ok())
        .and_then(|text| json::format(&text, Indent::Two).ok())
        .ok_or_else(|| ToolError::new(format!("The {name} is not JSON.")))
}

fn times(payload: &str) -> Vec<(&'static str, i64)> {
    let Ok(payload) = serde_json::from_str::<serde_json::Value>(payload) else {
        return Vec::new();
    };
    ["iat", "nbf", "exp"]
        .into_iter()
        .filter_map(|name| {
            let value = payload.get(name)?;
            // Some issuers write fractions of a second.
            let seconds = value
                .as_i64()
                .or(value.as_f64().map(|n| n.floor() as i64))?;
            Some((name, seconds))
        })
        .collect()
}

/// `iat`, `nbf` and `exp` as rows: the local time, and what it means now.
pub fn time_rows<Tz: chrono::TimeZone>(
    times: &[(&'static str, i64)],
    now_ms: i64,
    tz: &Tz,
) -> Vec<Row>
where
    Tz::Offset: std::fmt::Display,
{
    (times.iter())
        .map(|&(name, seconds)| {
            let Some(at) = chrono::DateTime::from_timestamp(seconds, 0) else {
                return Row::new(name, "outside the range of dates");
            };
            let ms = at.timestamp_millis();
            let distance = super::time::distance(ms, now_ms);
            let note = match (name, ms <= now_ms) {
                ("iat", _) => format!("issued {distance}"),
                ("nbf", true) => format!("valid since {distance}"),
                ("nbf", false) => format!("not valid yet, starts {distance}"),
                (_, true) => format!("expired {distance}"),
                (_, false) => format!("expires {distance}"),
            };
            Row {
                note: Some(note),
                ..Row::new(
                    name,
                    at.with_timezone(tz)
                        .format("%Y-%m-%d %H:%M:%S %:z")
                        .to_string(),
                )
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::encode::base64_encode;
    use super::*;

    fn token(payload: &str) -> String {
        format!(
            "{}.{}.c2ln",
            base64_encode("{\"alg\":\"HS256\"}", true, false),
            base64_encode(payload, true, false)
        )
    }

    fn error(text: &str) -> String {
        decode(text).err().unwrap().message
    }

    #[test]
    fn a_token_shows_both_parts_and_its_times() {
        let token = token("{\"sub\":\"é\",\"exp\":1700003600,\"iat\":1700000000.9}");
        for text in [
            token.clone(),
            format!("Bearer {token}\n"),
            format!("bearer  {token}"),
        ] {
            let jwt = decode(&text).unwrap();
            assert_eq!(jwt.header, "{\n  \"alg\": \"HS256\"\n}");
            assert!(jwt.payload.unwrap().contains("\"sub\": \"é\""));
            assert_eq!(jwt.times, [("iat", 1_700_000_000), ("exp", 1_700_003_600)]);
        }
    }

    #[test]
    fn an_encrypted_token_has_only_its_header() {
        let header = base64_encode("{\"enc\":\"A256GCM\"}", true, false);
        let jwt = decode(&format!("{header}.a.b.c.d")).unwrap();
        assert!(jwt.header.contains("A256GCM"));
        assert!(jwt.payload.is_none() && jwt.times.is_empty());
    }

    #[test]
    fn broken_tokens_say_which_part_and_never_quote_it() {
        assert!(error("abc").contains("three parts"));
        assert!(error("").contains("three parts"));
        assert!(error("*.e30.x").contains("header"));
        let not_json = base64_encode("secret", true, false);
        let message = error(&format!("e30.{not_json}.x"));
        assert!(message.contains("payload") && !message.contains("secret"));
        assert!(decode(&token("[]")).unwrap().times.is_empty());
    }

    #[test]
    fn times_say_what_they_mean_now() {
        let now = 1_700_000_000_000;
        let notes = |times: &[(&'static str, i64)]| -> Vec<String> {
            (time_rows(times, now, &chrono::Utc).into_iter())
                .map(|row| row.note.unwrap_or(row.value))
                .collect()
        };
        assert_eq!(
            notes(&[("iat", 1_699_996_400), ("nbf", 1_699_996_400)]),
            ["issued 1 hour ago", "valid since 1 hour ago"]
        );
        assert_eq!(
            notes(&[("nbf", 1_700_000_060), ("exp", 1_700_001_200)]),
            ["not valid yet, starts in 1 minute", "expires in 20 minutes"]
        );
        assert_eq!(notes(&[("exp", 1_699_989_200)]), ["expired 3 hours ago"]);
        assert_eq!(notes(&[("exp", i64::MAX)]), ["outside the range of dates"]);
        let rows = time_rows(
            &[("exp", 1_700_000_000)],
            now,
            &chrono_tz::Asia::Ho_Chi_Minh,
        );
        assert_eq!(rows[0].value, "2023-11-15 05:13:20 +07:00");
    }
}
