//! Severity of a finding (spec 6.2).

use mkrew_protocol::security::Severity;

/// A severity and whether the scanner gave one; `Medium, not rated` when it did not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rating {
    pub severity: Severity,
    pub rated: bool,
}

impl Rating {
    pub const NOT_RATED: Self = Self {
        severity: Severity::Medium,
        rated: false,
    };

    fn rated(severity: Severity) -> Self {
        Self {
            severity,
            rated: true,
        }
    }
}

/// A source rule: its `security-severity` word wins over its level.
pub fn of_rule(word: Option<&str>, level: Option<&str>) -> Rating {
    let by_word = word.and_then(|w| match w.trim().to_ascii_lowercase().as_str() {
        "critical" => Some(Severity::Critical),
        "high" => Some(Severity::High),
        "medium" => Some(Severity::Medium),
        "low" | "info" => Some(Severity::Low),
        _ => None,
    });
    let by_level = || match level?.trim().to_ascii_uppercase().as_str() {
        "ERROR" => Some(Severity::High),
        "WARNING" => Some(Severity::Medium),
        "INFO" => Some(Severity::Low),
        _ => None,
    };
    by_word
        .or_else(by_level)
        .map_or(Rating::NOT_RATED, Rating::rated)
}

/// An advisory's CVSS score as OSV-Scanner writes it, for example `"7.2"`; empty = no score.
pub fn of_cvss(score: &str) -> Rating {
    match score.trim().parse::<f32>() {
        Ok(s) if (0.0..=10.0).contains(&s) => Rating::rated(match s {
            s if s >= 9.0 => Severity::Critical,
            s if s >= 7.0 => Severity::High,
            s if s >= 4.0 => Severity::Medium,
            _ => Severity::Low,
        }),
        _ => Rating::NOT_RATED,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_word_of_a_rule_wins_over_its_level_in_any_case() {
        assert_eq!(
            of_rule(Some("CRITICAL"), Some("INFO")).severity,
            Severity::Critical
        );
        assert_eq!(of_rule(Some("Info"), Some("ERROR")).severity, Severity::Low);
        assert_eq!(of_rule(None, Some("ERROR")).severity, Severity::High);
        assert_eq!(
            of_rule(Some("odd"), Some("WARNING")).severity,
            Severity::Medium
        );
        assert_eq!(of_rule(None, None), Rating::NOT_RATED);
    }

    #[test]
    fn cvss_limits_belong_to_the_higher_level() {
        let level = |s| of_cvss(s).severity;
        assert_eq!(level("9.0"), Severity::Critical);
        assert_eq!(level("8.9"), Severity::High);
        assert_eq!(level("7.0"), Severity::High);
        assert_eq!(level("6.9"), Severity::Medium);
        assert_eq!(level("4.0"), Severity::Medium);
        assert_eq!(level("3.9"), Severity::Low);
        for unknown in ["", "NaN", "11", "-1", "high"] {
            assert_eq!(of_cvss(unknown), Rating::NOT_RATED, "{unknown}");
        }
    }
}
