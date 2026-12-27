//! When a finding that a scan did not report counts as fixed (spec 8.5).

use std::collections::HashSet;

/// What one scanner covered in one scan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Coverage {
    /// The scanner ended as Done or Partial.
    pub finished: bool,
    /// A file changed while the scan ran.
    pub tree_changed: bool,
    /// Rules of this run. `None` when the scanner does not report by rule.
    pub rules: Option<HashSet<String>>,
    pub read: HashSet<String>,
    /// Files it could not read completely; they may be in `read`, too.
    pub unread: HashSet<String>,
}

/// `exists`: the file is still on disk.
pub fn is_fixed(rules: &[String], path: &str, exists: bool, c: &Coverage) -> bool {
    let rules_ran = |known: &HashSet<String>| rules.iter().all(|r| known.contains(r));
    c.finished
        && !c.tree_changed
        && c.rules.as_ref().is_none_or(rules_ran)
        && !c.unread.contains(path)
        && (!exists || c.read.contains(path))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|&i| i.to_owned()).collect()
    }

    fn full() -> Coverage {
        Coverage {
            finished: true,
            tree_changed: false,
            rules: Some(set(&["r", "s"])),
            read: set(&["a.py", "b.py"]),
            unread: set(&["b.py"]),
        }
    }

    #[test]
    fn a_read_or_deleted_file_closes_its_finding() {
        assert!(is_fixed(&["r".into()], "a.py", true, &full()));
        assert!(is_fixed(&["r".into()], "gone.py", false, &full()));
    }

    #[test]
    fn anything_not_proven_leaves_the_finding_open() {
        let rules = ["r".to_owned()];
        let closes = |c: &Coverage, path| is_fixed(&rules, path, true, c);
        assert!(!closes(&full(), "b.py"), "a file read in part");
        assert!(!closes(&full(), "big.py"), "a file that was skipped");
        let failed = Coverage {
            finished: false,
            ..full()
        };
        assert!(!closes(&failed, "a.py"));
        assert!(!is_fixed(&rules, "gone.py", false, &failed));
        let changed = Coverage {
            tree_changed: true,
            ..full()
        };
        assert!(!closes(&changed, "a.py"));
        let removed = ["r".to_owned(), "old-rule".to_owned()];
        assert!(!is_fixed(&removed, "a.py", true, &full()));
    }
}
