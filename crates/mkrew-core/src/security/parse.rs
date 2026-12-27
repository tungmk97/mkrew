//! Readers of the scanners' output. Paths stay as the scanner wrote them.

use mkrew_protocol::security::Place;
use serde::Deserialize;
use serde_json::Value;

use super::severity::{self, Rating};

/// One match of a source rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceMatch {
    pub rule: String,
    /// The first CWE number of the rule, for example `78`.
    pub cwe: Option<u32>,
    pub message: String,
    pub rating: Rating,
    pub place: Place,
    /// Where the data comes from, when the rule follows data.
    pub flow: Vec<Place>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceReport {
    pub matches: Vec<SourceMatch>,
    pub scanned: Vec<String>,
    /// Files that were not read completely. They are in `scanned` too.
    pub unread: Vec<String>,
    /// A problem that names no file, such as a rule that does not parse.
    pub other_errors: usize,
}

/// One secret. The matched text is never read from the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretMatch {
    pub rule: String,
    pub place: Place,
}

#[derive(Deserialize)]
struct Opengrep {
    results: Vec<OpengrepResult>,
    errors: Vec<OpengrepError>,
    paths: OpengrepPaths,
}

#[derive(Deserialize)]
struct OpengrepPaths {
    scanned: Vec<String>,
}

/// `message` holds source text and `type` is a string or a list, so neither is read.
#[derive(Deserialize)]
struct OpengrepError {
    #[serde(default)]
    path: Option<String>,
}

#[derive(Deserialize)]
struct Line {
    line: u32,
}

#[derive(Deserialize)]
struct Location {
    path: String,
    start: Line,
    end: Line,
}

impl From<Location> for Place {
    fn from(l: Location) -> Self {
        Self {
            path: l.path,
            start_line: l.start.line,
            end_line: l.end.line,
        }
    }
}

#[derive(Deserialize)]
struct OpengrepResult {
    check_id: String,
    #[serde(flatten)]
    location: Location,
    extra: OpengrepExtra,
}

#[derive(Deserialize)]
struct OpengrepExtra {
    #[serde(default)]
    message: String,
    #[serde(default)]
    severity: Option<String>,
    #[serde(default)]
    metadata: Value,
    #[serde(default)]
    dataflow_trace: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    location: Location,
}

/// Opengrep's `--json`.
pub fn opengrep(json: &[u8]) -> serde_json::Result<SourceReport> {
    let output: Opengrep = serde_json::from_slice(json)?;
    let mut unread: Vec<String> = Vec::new();
    let mut other_errors = 0;
    for error in output.errors {
        match error.path {
            Some(path) if !unread.contains(&path) => unread.push(path),
            Some(_) => {}
            None => other_errors += 1,
        }
    }
    let matches = output.results.into_iter().map(|r| {
        let meta = &r.extra.metadata;
        SourceMatch {
            cwe: first_cwe(&meta["cwe"]),
            rating: severity::of_rule(
                meta["security-severity"].as_str(),
                r.extra.severity.as_deref(),
            ),
            rule: r.check_id,
            message: r.extra.message,
            place: r.location.into(),
            flow: (r.extra.dataflow_trace.into_iter())
                .map(|s| s.location.into())
                .collect(),
        }
    });
    Ok(SourceReport {
        matches: matches.collect(),
        scanned: output.paths.scanned,
        unread,
        other_errors,
    })
}

/// `"CWE-78"`, `"CWE-78: text"` or a list of these.
fn first_cwe(value: &Value) -> Option<u32> {
    let text = value.as_str().or_else(|| value.get(0)?.as_str())?;
    let rest = text.trim().strip_prefix("CWE-")?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

#[derive(Deserialize)]
struct Sarif {
    runs: Vec<SarifRun>,
}

#[derive(Deserialize)]
struct SarifRun {
    #[serde(default)]
    results: Vec<SarifResult>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SarifResult {
    rule_id: String,
    locations: Vec<SarifLocation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SarifLocation {
    physical_location: Physical,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Physical {
    artifact_location: Artifact,
    region: Region,
}

/// The path is not percent-encoded, although the field is called `uri`.
#[derive(Deserialize)]
struct Artifact {
    uri: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Region {
    start_line: u32,
    end_line: u32,
}

/// Gitleaks' SARIF report.
pub fn gitleaks(json: &[u8]) -> serde_json::Result<Vec<SecretMatch>> {
    let sarif: Sarif = serde_json::from_slice(json)?;
    let results = sarif.runs.into_iter().flat_map(|run| run.results);
    Ok(results
        .filter_map(|r| {
            let at = r.locations.into_iter().next()?.physical_location;
            Some(SecretMatch {
                rule: r.rule_id,
                place: Place {
                    path: at.artifact_location.uri,
                    start_line: at.region.start_line,
                    end_line: at.region.end_line,
                },
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::security::Severity;
    use serde_json::json;

    use super::*;

    const MARKER: &str = "s0urce-text";

    /// The fields and shapes Opengrep 2.2.0 wrote for a small FastAPI file.
    fn opengrep_output() -> Vec<u8> {
        let at = |line: u32| json!({"line": line, "col": 5, "offset": 9});
        json!({
            "version": "2.2.0",
            "results": [{
                "check_id": "mkrew-fastapi-command-injection",
                "path": "C:\\repo\\api\\run.py", "start": at(7), "end": at(8),
                "extra": {
                    "metavars": {"$X": {"abstract_content": MARKER}},
                    "message": "Data from a request reaches a shell command",
                    "metadata": {"cwe": "CWE-78", "security-severity": "Critical"},
                    "severity": "ERROR", "lines": MARKER, "fingerprint": MARKER,
                    "dataflow_trace": [{"kind": "source", "content": MARKER, "children": [],
                        "location": {"path": "C:\\repo\\api\\run.py", "start": at(5), "end": at(5)}}],
                },
            }],
            "errors": [
                {"type": "Syntax error", "level": "warn", "code": 3, "path": "a.py", "message": MARKER},
                {"type": ["PartialParsing", [{"path": "b.ts"}]], "level": "warn", "path": "b.ts", "message": MARKER},
                {"type": "Syntax error", "level": "warn", "path": "a.py", "message": MARKER},
                {"type": "Rule parse error", "level": "error", "message": MARKER},
            ],
            "paths": {"scanned": ["C:\\repo\\api\\run.py", "a.py", "b.ts"]},
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn opengrep_keeps_places_and_drops_source_text() {
        let report = opengrep(&opengrep_output()).unwrap();
        let [found] = report.matches.as_slice() else {
            panic!("{report:?}")
        };
        assert_eq!(found.cwe, Some(78));
        assert_eq!(found.rating.severity, Severity::Critical);
        assert_eq!((found.place.start_line, found.place.end_line), (7, 8));
        assert_eq!(found.flow[0].start_line, 5);
        assert!(!format!("{report:?}").contains(MARKER));
    }

    /// Exit code 0 with these errors must not look like a complete scan.
    #[test]
    fn opengrep_names_each_file_it_could_not_read_once() {
        let report = opengrep(&opengrep_output()).unwrap();
        assert_eq!(report.unread, ["a.py", "b.ts"]);
        assert_eq!(report.other_errors, 1);
    }

    #[test]
    fn output_without_the_expected_fields_is_an_error_not_an_empty_report() {
        assert!(opengrep(b"{}").is_err());
        assert!(opengrep(b"").is_err());
        assert!(gitleaks(b"{}").is_err());
    }

    #[test]
    fn cwe_is_read_from_text_and_lists() {
        assert_eq!(first_cwe(&json!("CWE-89: SQL")), Some(89));
        assert_eq!(first_cwe(&json!(["CWE-79", "CWE-80"])), Some(79));
        assert_eq!(first_cwe(&json!(null)), None);
    }

    #[test]
    fn gitleaks_keeps_rule_and_place_only() {
        let sarif = json!({"runs": [{"results": [{
            "ruleId": "aws-access-token", "message": {"text": MARKER},
            "locations": [{"physicalLocation": {
                "artifactLocation": {"uri": "C:/repo/a%20b/key.py"},
                "region": {"startLine": 1, "startColumn": 8, "endLine": 1, "endColumn": 27,
                    "snippet": {"text": MARKER}}}}],
            "partialFingerprints": {"author": MARKER, "email": MARKER},
        }]}]});
        let found = gitleaks(sarif.to_string().as_bytes()).unwrap();
        assert_eq!(found[0].rule, "aws-access-token");
        assert_eq!(found[0].place.path, "C:/repo/a%20b/key.py");
        assert!(!format!("{found:?}").contains(MARKER));
        assert_eq!(gitleaks(br#"{"runs":[{"results":[]}]}"#).unwrap(), []);
    }
}
