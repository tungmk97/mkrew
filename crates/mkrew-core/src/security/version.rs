//! Versions of packages, as far as npm and PyPI agree on them.

use std::cmp::Ordering;

/// `1.2.3`, `v1.2`, `2.0.0-rc.1`, `2.0rc1`, `1.2.post1`; anything else is not a version.
// ponytail: two pre-releases of one version compare as equal; compare their parts if a fix ever
// lands in a pre-release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    numbers: Vec<u64>,
    pre_release: bool,
}

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let mut rest = text.strip_prefix(['v', 'V']).unwrap_or(text);
        let mut numbers = Vec::new();
        loop {
            let end = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            numbers.push(rest[..end].parse().ok()?);
            rest = &rest[end..];
            match rest.strip_prefix('.') {
                Some(next) if next.starts_with(|c: char| c.is_ascii_digit()) => rest = next,
                _ => break,
            }
        }
        let tail = rest
            .trim_start_matches(['.', '-', '_'])
            .to_ascii_lowercase();
        let pre_release = if tail.is_empty() || tail.starts_with('+') || tail.starts_with("post") {
            false
        } else if rest.starts_with('-')
            || ["a", "b", "c", "rc", "dev", "pre"]
                .iter()
                .any(|p| tail.starts_with(p))
        {
            true
        } else {
            return None;
        };
        Some(Self {
            numbers,
            pre_release,
        })
    }

    /// The `i`-th number; a missing one counts as 0.
    pub fn number(&self, i: usize) -> u64 {
        self.numbers.get(i).copied().unwrap_or(0)
    }

    pub fn compare(&self, other: &Self) -> Ordering {
        let len = self.numbers.len().max(other.numbers.len());
        (0..len)
            .map(|i| self.number(i).cmp(&other.number(i)))
            .find(|o| o.is_ne())
            .unwrap_or_else(|| other.pre_release.cmp(&self.pre_release))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number_and_a_pre_release_comes_first() {
        let v = |t| Version::parse(t).unwrap();
        assert!(v("4.17.9").compare(&v("4.17.21")).is_lt());
        assert!(v("1.0").compare(&v("v1.0.0")).is_eq());
        assert!(v("2.0.0-rc.1").compare(&v("2.0.0")).is_lt());
        assert!(v("2.0rc1").compare(&v("2.0")).is_lt());
        assert!(v("1.2.post1").compare(&v("1.2")).is_eq());
        assert!(v("1.0.0+build").compare(&v("1.0.0")).is_eq());
    }

    #[test]
    fn other_text_is_not_a_version() {
        for text in ["", "latest", "file:../x", "1.x", "1.2.3 beta", "9f2c1ab"] {
            assert_eq!(Version::parse(text), None, "{text}");
        }
    }
}
