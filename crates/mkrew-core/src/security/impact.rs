//! What an update may break, judged from version numbers alone (spec 7).

use mkrew_protocol::security::Impact;

use super::version::Version;

/// Never `None`: a version number cannot promise that nothing changes.
pub fn of_update(from: &str, to: &str) -> Impact {
    let (Some(from), Some(to)) = (Version::parse(from), Version::parse(to)) else {
        return Impact::NotAssessed;
    };
    if to.compare(&from).is_le() {
        return Impact::NotAssessed;
    }
    // Below 1.0 the first number that is not 0 plays the part of the major version.
    let part = (0..2).find(|&i| from.number(i) != 0).unwrap_or(2);
    if (0..=part).all(|i| from.number(i) == to.number(i)) {
        Impact::Low
    } else {
        Impact::High
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_of_the_leading_number_is_high() {
        for (from, to, impact) in [
            ("4.17.15", "4.17.21", Impact::Low),
            ("4.17.15", "4.18.0", Impact::Low),
            ("1.9.0", "2.0.0", Impact::High),
            ("0.21.0", "0.21.4", Impact::Low),
            ("0.21.0", "0.22.0", Impact::High),
            ("0.9.0", "1.0.0", Impact::High),
            ("0.0.3", "0.0.4", Impact::High),
            ("2.0.0", "2.0.0", Impact::NotAssessed),
            ("2.0.0", "1.9.0", Impact::NotAssessed),
            ("main", "1.0.0", Impact::NotAssessed),
        ] {
            assert_eq!(of_update(from, to), impact, "{from} -> {to}");
        }
    }
}
