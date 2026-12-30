//! Unix times and dates, in both directions.

use std::fmt::Display;

use chrono::{
    DateTime, LocalResult, NaiveDate, NaiveDateTime, Offset as _, SecondsFormat, TimeZone, Utc,
};

use super::{Row, ToolError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Seconds,
    Millis,
    Micros,
    Nanos,
}

impl Unit {
    pub const ALL: [Unit; 4] = [Unit::Seconds, Unit::Millis, Unit::Micros, Unit::Nanos];

    pub fn name(self) -> &'static str {
        match self {
            Unit::Seconds => "s",
            Unit::Millis => "ms",
            Unit::Micros => "µs",
            Unit::Nanos => "ns",
        }
    }

    fn per_second(self) -> i64 {
        match self {
            Unit::Seconds => 1,
            Unit::Millis => 1_000,
            Unit::Micros => 1_000_000,
            Unit::Nanos => 1_000_000_000,
        }
    }

    /// The unit a number of this size has: seconds reach the year 5138 here.
    fn of(number: i64) -> Unit {
        match number.unsigned_abs() {
            0..100_000_000_000 => Unit::Seconds,
            100_000_000_000..100_000_000_000_000 => Unit::Millis,
            100_000_000_000_000..100_000_000_000_000_000 => Unit::Micros,
            _ => Unit::Nanos,
        }
    }
}

/// One reading of the text.
pub struct Moment {
    /// The unit a number was read in; `None` for a date.
    pub unit: Option<Unit>,
    /// Unix milliseconds.
    pub at_ms: i64,
    pub rows: Vec<Row>,
}

/// The row that says how far a moment is from now.
pub const RELATIVE: &str = "Relative";

/// Reads a Unix time (`unit`, else by its size) or a date. A local time that a clock change
/// repeats has two moments.
pub fn read<Tz: TimeZone>(
    text: &str,
    unit: Option<Unit>,
    now_ms: i64,
    tz: &Tz,
) -> Result<Vec<Moment>, ToolError>
where
    Tz::Offset: Display,
{
    let text = text.trim();
    let range = out_of_range;
    let digits = text.strip_prefix('-').unwrap_or(text);
    if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
        let number: i64 = text.parse().map_err(|_| range())?;
        let unit = unit.unwrap_or_else(|| Unit::of(number));
        let per = unit.per_second();
        let nanos = number.rem_euclid(per) * (1_000_000_000 / per);
        let at = u32::try_from(nanos)
            .ok()
            .and_then(|nanos| DateTime::from_timestamp(number.div_euclid(per), nanos))
            .ok_or_else(range)?;
        return Ok(vec![moment(at, Some(unit), now_ms, tz)?]);
    }
    let text = text.replacen(' ', "T", 1);
    if let Ok(at) = DateTime::parse_from_rfc3339(&text) {
        return Ok(vec![moment(at.to_utc(), None, now_ms, tz)?]);
    }
    let local = ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M"]
        .iter()
        .find_map(|format| NaiveDateTime::parse_from_str(&text, format).ok())
        .or_else(|| {
            let date = NaiveDate::parse_from_str(&text, "%Y-%m-%d").ok()?;
            date.and_hms_opt(0, 0, 0)
        })
        .ok_or_else(|| {
            ToolError::new("Not a time. Use a Unix time, or a date such as 2026-12-30 14:05.")
        })?;
    let found = match tz.from_local_datetime(&local) {
        LocalResult::Single(at) => vec![at],
        LocalResult::Ambiguous(first, second) => vec![first, second],
        LocalResult::None => {
            return Err(ToolError::new(
                "This local time does not exist: the clock skipped it.",
            ));
        }
    };
    (found.into_iter())
        .map(|at| moment(at.to_utc(), None, now_ms, tz))
        .collect()
}

fn out_of_range() -> ToolError {
    ToolError::new("This time is outside the range of dates.")
}

fn moment<Tz: TimeZone>(
    at: DateTime<Utc>,
    unit: Option<Unit>,
    now_ms: i64,
    tz: &Tz,
) -> Result<Moment, ToolError>
where
    Tz::Offset: Display,
{
    // At the ends of the range the local time can be past it, and writing it would panic.
    let offset = tz.offset_from_utc_datetime(&at.naive_utc()).fix();
    (at.naive_utc().checked_add_offset(offset)).ok_or_else(out_of_range)?;
    let ms = at.timestamp_millis();
    Ok(Moment {
        unit,
        at_ms: ms,
        rows: vec![
            Row::new("Seconds", at.timestamp().to_string()),
            Row::new("Milliseconds", ms.to_string()),
            Row::new("UTC", at.to_rfc3339_opts(SecondsFormat::AutoSi, true)),
            Row::new(
                "Local",
                at.with_timezone(tz)
                    .to_rfc3339_opts(SecondsFormat::AutoSi, false),
            ),
            Row::new(RELATIVE, distance(ms, now_ms)),
        ],
    })
}

/// How far `at_ms` is from now, in its largest unit: "3 hours ago", "in 20 minutes".
pub fn distance(at_ms: i64, now_ms: i64) -> String {
    let seconds = at_ms.abs_diff(now_ms) / 1_000;
    let (count, name) = match seconds {
        0 => return "now".to_owned(),
        1..60 => (seconds, "second"),
        60..3_600 => (seconds / 60, "minute"),
        3_600..86_400 => (seconds / 3_600, "hour"),
        86_400..31_536_000 => (seconds / 86_400, "day"),
        _ => (seconds / 31_536_000, "year"),
    };
    let plural = if count == 1 { "" } else { "s" };
    if at_ms < now_ms {
        format!("{count} {name}{plural} ago")
    } else {
        format!("in {count} {name}{plural}")
    }
}

#[cfg(test)]
mod tests {
    use chrono_tz::Europe::Berlin;

    use super::*;

    const NOW: i64 = 1_700_000_000_000;

    fn one(text: &str, unit: Option<Unit>) -> Moment {
        let mut found = read(text, unit, NOW, &Berlin).unwrap();
        assert_eq!(found.len(), 1);
        found.remove(0)
    }

    fn value(moment: &Moment, label: &str) -> String {
        let row = moment.rows.iter().find(|row| row.label == label).unwrap();
        row.value.clone()
    }

    #[test]
    fn a_number_gets_its_unit_from_its_size() {
        for (text, unit) in [
            ("1700000000", Unit::Seconds),
            ("1700000000000", Unit::Millis),
            ("1700000000000000", Unit::Micros),
            (" 1700000000000000000\n", Unit::Nanos),
        ] {
            let moment = one(text, None);
            assert_eq!(moment.unit, Some(unit));
            assert_eq!(value(&moment, "UTC"), "2023-11-14T22:13:20Z");
            assert_eq!(value(&moment, "Local"), "2023-11-14T23:13:20+01:00");
            assert_eq!(value(&moment, "Seconds"), "1700000000");
            assert_eq!(value(&moment, "Relative"), "now");
        }
        let forced = one("1700000000", Some(Unit::Millis));
        assert_eq!(value(&forced, "UTC"), "1970-01-20T16:13:20Z");
        assert_eq!(value(&one("-1", None), "UTC"), "1969-12-31T23:59:59Z");
        let before = one("-1500", Some(Unit::Millis));
        assert_eq!(value(&before, "UTC"), "1969-12-31T23:59:58.500Z");
        assert_eq!(value(&before, "Milliseconds"), "-1500");
    }

    #[test]
    fn a_date_is_local_without_an_offset() {
        assert_eq!(
            value(&one("2023-11-14", None), "UTC"),
            "2023-11-13T23:00:00Z"
        );
        for text in [
            "2023-11-14 23:13:20",
            "2023-11-14T22:13:20Z",
            "2023-11-15 05:13:20+07:00",
        ] {
            assert_eq!(value(&one(text, None), "Seconds"), "1700000000", "{text}");
        }
        assert_eq!(
            value(&one("2023-11-14 23:13", None), "Seconds"),
            "1699999980"
        );
    }

    #[test]
    fn a_clock_change_skips_one_hour_and_repeats_another() {
        let skipped = read("2024-03-31 02:30", None, NOW, &Berlin).err().unwrap();
        assert!(skipped.message.contains("skipped"));
        let twice = read("2024-10-27 02:30", None, NOW, &Berlin).unwrap();
        let utc: Vec<String> = twice.iter().map(|moment| value(moment, "UTC")).collect();
        assert_eq!(utc, ["2024-10-27T00:30:00Z", "2024-10-27T01:30:00Z"]);
    }

    #[test]
    fn nonsense_and_far_times_are_errors_that_do_not_quote_the_text() {
        for text in ["", "-", "secret", "2023-13-01", "99999999999999999999999"] {
            let error = read(text, None, NOW, &Berlin).err().unwrap();
            assert!(!error.message.contains("secret"));
        }
        assert!(read("9000000000000000000", Some(Unit::Seconds), NOW, &Berlin).is_err());
        // The last UTC second is a time in UTC and past the range in Vietnam; the first one is
        // the other way round in the Americas.
        let (first, last) = (DateTime::<Utc>::MIN_UTC, DateTime::<Utc>::MAX_UTC);
        for (at, zone) in [
            (last, chrono_tz::Asia::Ho_Chi_Minh),
            (first, chrono_tz::America::New_York),
        ] {
            let text = at.timestamp().to_string();
            let seconds = Some(Unit::Seconds);
            assert!(read(&text, seconds, NOW, &zone).is_err());
            assert!(read(&text, seconds, NOW, &Utc).is_ok());
        }
    }

    #[test]
    fn distances_use_their_largest_unit() {
        let at = |seconds: i64| distance(NOW + seconds * 1000, NOW);
        assert_eq!(at(0), "now");
        assert_eq!(at(-1), "1 second ago");
        assert_eq!(at(1200), "in 20 minutes");
        assert_eq!(at(-3 * 3600), "3 hours ago");
        assert_eq!(at(86_400 * 2), "in 2 days");
        assert_eq!(at(-86_400 * 800), "2 years ago");
        assert!(distance(i64::MIN, i64::MAX).ends_with("years ago"));
    }
}
