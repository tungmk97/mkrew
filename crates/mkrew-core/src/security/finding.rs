//! From matches to findings: one finding is one change to make (spec 6.1, 6.4).
//!
//! Paths are relative to the scanned folder here, with `/`.

use std::collections::HashMap;

use mkrew_protocol::security::Place;
use sha2::{Digest, Sha256};

use super::osv::Dependency;
use super::parse::{SecretMatch, SourceMatch};
use super::severity::Rating;

/// Rule ids of Mkrew's own rules start with this.
const OWN_RULE: &str = "mkrew-";
/// Hard-coded credentials: the matched line holds the secret, so it is never hashed.
const CREDENTIAL_CWES: [u32; 4] = [259, 321, 522, 798];

/// A source problem: every match at one line with one CWE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFinding {
    pub fingerprint: String,
    pub rules: Vec<String>,
    pub cwe: Option<u32>,
    pub message: String,
    pub rating: Rating,
    pub place: Place,
    pub flow: Vec<Place>,
    /// Hash of all matched lines: a verdict holds only while it is the same. `None` for a
    /// credential.
    pub code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretFinding {
    pub fingerprint: String,
    pub rule: String,
    pub place: Place,
}

/// Merges `matches` and names them. `lines` gives the text of a place; `None` when the file cannot
/// be read any more.
pub fn of_source(
    mut matches: Vec<SourceMatch>,
    lines: impl Fn(&Place) -> Option<String>,
) -> Vec<SourceFinding> {
    // Equal lines are counted from the top of the file, so the order must not depend on the scanner.
    matches.sort_by(|a, b| order(&a.place, &a.rule).cmp(&order(&b.place, &b.rule)));
    let mut found: Vec<SourceFinding> = Vec::new();
    let mut index: HashMap<(String, u32, String), usize> = HashMap::new();
    for m in matches {
        let key = (m.place.path.clone(), m.place.start_line, class(&m));
        match index.get(&key) {
            Some(&i) => add(&mut found[i], m),
            None => {
                index.insert(key, found.len());
                found.push(SourceFinding {
                    fingerprint: String::new(),
                    rules: vec![m.rule],
                    cwe: m.cwe,
                    message: m.message,
                    rating: m.rating,
                    place: m.place,
                    flow: m.flow,
                    code: None,
                });
            }
        }
    }
    let mut seen = Counter::default();
    for f in &mut found {
        let class = f.cwe.map_or_else(|| f.rules[0].clone(), |c| c.to_string());
        let secret = f.cwe.is_some_and(|c| CREDENTIAL_CWES.contains(&c));
        let text = if secret { None } else { lines(&f.place) };
        let first = text.as_deref().and_then(|t| t.lines().next());
        let first = first.map(|line| hash(&[&normal(line)])).unwrap_or_default();
        f.code = text.map(|t| hash(&[&normal(&t)]));
        f.fingerprint = seen.name(&["source", &class, &f.place.path, &first]);
    }
    found
}

pub fn of_secrets(mut matches: Vec<SecretMatch>) -> Vec<SecretFinding> {
    matches.sort_by(|a, b| order(&a.place, &a.rule).cmp(&order(&b.place, &b.rule)));
    let mut seen = Counter::default();
    let named = matches.into_iter().map(|m| SecretFinding {
        fingerprint: seen.name(&["secret", &m.rule, &m.place.path]),
        rule: m.rule,
        place: m.place,
    });
    named.collect()
}

/// `lockfile` is relative to the scanned folder. The versions are not part of the name: an update
/// that does not help keeps the finding.
pub fn dependency_fingerprint(d: &Dependency, lockfile: &str) -> String {
    hash(&["dependency", &d.ecosystem, &d.name, lockfile])
}

fn order<'a>(place: &'a Place, rule: &'a str) -> (&'a str, u32, &'a str) {
    (&place.path, place.start_line, rule)
}

/// What makes two matches the same problem: the CWE, or the rule when it names none.
fn class(m: &SourceMatch) -> String {
    m.cwe.map_or_else(|| m.rule.clone(), |c| c.to_string())
}

fn add(into: &mut SourceFinding, m: SourceMatch) {
    let own = |rule: &str| rule.starts_with(OWN_RULE);
    if own(&m.rule) && !into.rules.iter().any(|r| own(r)) {
        into.message = m.message;
        into.flow.clone_from(&m.flow);
    }
    if into.flow.is_empty() {
        into.flow = m.flow;
    }
    into.place.end_line = into.place.end_line.max(m.place.end_line);
    if (m.rating.severity, m.rating.rated) > (into.rating.severity, into.rating.rated) {
        into.rating = m.rating;
    }
    if !into.rules.contains(&m.rule) {
        into.rules.push(m.rule);
    }
}

/// Formatting alone does not make a new finding.
fn normal(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// SHA-256 over the parts, each with its length, so `["ab", "c"]` and `["a", "bc"]` differ.
fn hash(parts: &[&str]) -> String {
    let mut sha = Sha256::new();
    for part in parts {
        sha.update((part.len() as u64).to_le_bytes());
        sha.update(part.as_bytes());
    }
    sha.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Tells equal findings of one file apart: the first, the second, ...
#[derive(Default)]
struct Counter(HashMap<String, u32>);

impl Counter {
    fn name(&mut self, parts: &[&str]) -> String {
        let base = hash(parts);
        let n = self.0.entry(base.clone()).or_insert(0);
        *n += 1;
        hash(&[&base, &n.to_string()])
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::security::Severity;

    use super::*;

    fn found(rule: &str, cwe: Option<u32>, line: u32, severity: Severity) -> SourceMatch {
        SourceMatch {
            rule: rule.into(),
            cwe,
            message: format!("text of {rule}"),
            rating: Rating {
                severity,
                rated: true,
            },
            place: Place {
                path: "api/run.py".into(),
                start_line: line,
                end_line: line,
            },
            flow: Vec::new(),
        }
    }

    fn of(file: &str, matches: Vec<SourceMatch>) -> Vec<SourceFinding> {
        let all: Vec<&str> = file.lines().collect();
        of_source(matches, |p| {
            let lines = all.get(p.start_line as usize - 1..p.end_line as usize)?;
            Some(lines.join("\n"))
        })
    }

    #[test]
    fn rules_at_one_line_with_one_cwe_are_one_finding() {
        let found = of(
            "run(x)",
            vec![
                found("free-shell", Some(78), 1, Severity::Critical),
                found("mkrew-command", Some(78), 1, Severity::High),
                found("other", Some(95), 1, Severity::Low),
            ],
        );
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].rules, ["free-shell", "mkrew-command"]);
        assert_eq!(found[0].message, "text of mkrew-command");
        assert_eq!(found[0].rating.severity, Severity::Critical);
    }

    #[test]
    fn moved_and_reformatted_code_keeps_its_name_and_changed_code_does_not() {
        let at = |line| vec![found("r", Some(78), line, Severity::High)];
        let before = of("run(a,  b)", at(1));
        let moved = of("import x\n\n    run(a, b)", at(3));
        assert_eq!(before[0].fingerprint, moved[0].fingerprint);
        let changed = of("run(a, c)", at(1));
        assert_ne!(before[0].fingerprint, changed[0].fingerprint);
    }

    #[test]
    fn a_rule_update_keeps_the_name() {
        let old = of("run(a)", vec![found("free", Some(78), 1, Severity::High)]);
        let new = of(
            "run(a)",
            vec![found("mkrew-command", Some(78), 1, Severity::Low)],
        );
        assert_eq!(old[0].fingerprint, new[0].fingerprint);
    }

    #[test]
    fn equal_lines_stay_apart_in_any_scanner_order() {
        let file = "run(a)\nrun(a)";
        let m = |line| found("r", Some(78), line, Severity::High);
        let up = of(file, vec![m(1), m(2)]);
        assert_ne!(up[0].fingerprint, up[1].fingerprint);
        assert_eq!(up, of(file, vec![m(2), m(1)]));
    }

    #[test]
    fn another_matched_line_changes_the_code_but_not_the_name() {
        let mut m = found("r", Some(78), 1, Severity::High);
        m.place.end_line = 2;
        let a = of("run(\n a)", vec![m.clone()]);
        let b = of("run(\n b)", vec![m]);
        assert_eq!(a[0].fingerprint, b[0].fingerprint);
        assert_ne!(a[0].code, b[0].code);
    }

    /// A hash of a short password can be guessed, so the line must not have any influence.
    #[test]
    fn a_credential_leaves_no_trace_of_its_text() {
        let m = || vec![found("free-password", Some(798), 1, Severity::High)];
        let a = of("password = 'one'", m());
        assert_eq!(a, of("password = 'two'", m()));
        assert_eq!(a[0].code, None);
    }

    #[test]
    fn secrets_of_one_rule_in_one_file_stay_apart() {
        let secret = |line| SecretMatch {
            rule: "aws".into(),
            place: Place {
                path: "key.py".into(),
                start_line: line,
                end_line: line,
            },
        };
        let both = of_secrets(vec![secret(9), secret(2)]);
        assert_ne!(both[0].fingerprint, both[1].fingerprint);
        assert_eq!(
            both[0].fingerprint,
            of_secrets(vec![secret(5)])[0].fingerprint
        );
    }

    /// The names are stored: this value must never change.
    #[test]
    fn the_hash_is_the_same_in_every_build() {
        assert_eq!(hash(&["ab", "c"]).len(), 64);
        assert_ne!(hash(&["ab", "c"]), hash(&["a", "bc"]));
        assert_eq!(
            hash(&[]),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
