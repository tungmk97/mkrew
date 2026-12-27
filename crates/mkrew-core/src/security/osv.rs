//! Reader of OSV-Scanner's JSON: one entry per package and lockfile (spec 6.1).

use mkrew_protocol::security::Impact;
use serde::Deserialize;

use super::impact;
use super::severity::{self, Rating};
use super::version::Version;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advisory {
    pub id: String,
    /// Other names, such as the CVE number.
    pub aliases: Vec<String>,
    pub summary: String,
    pub rating: Rating,
    /// The first fixed version after the installed one; `None` = no fix is known.
    pub fixed: Option<String>,
}

/// A package with known problems. A lockfile may hold several versions of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    pub lockfile: String,
    pub ecosystem: String,
    pub name: String,
    pub versions: Vec<String>,
    pub advisories: Vec<Advisory>,
    /// The lowest version that closes every advisory that has a fix.
    pub target: Option<String>,
    pub impact: Impact,
}

impl Dependency {
    /// The worst advisory; an unrated one counts only when no other is rated.
    pub fn rating(&self) -> Rating {
        let rated = self.advisories.iter().map(|a| a.rating);
        rated
            .filter(|r| r.rated)
            .max_by_key(|r| r.severity)
            .unwrap_or(Rating::NOT_RATED)
    }
}

/// The lockfiles of one run. OSV-Scanner names them only on stderr, and a broken one changes
/// neither its exit code nor its report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lockfiles {
    pub read: Vec<String>,
    pub unread: Vec<String>,
}

/// Reads OSV-Scanner's stderr. Paths come back absolute.
pub fn lockfiles(stderr: &str) -> Lockfiles {
    let mut found = Lockfiles::default();
    let mut root = "";
    for line in stderr.lines().map(str::trim) {
        if let Some(r) = line.strip_prefix("Starting filesystem walk for root: ") {
            root = r;
        } else if let Some((path, _)) =
            (line.strip_prefix("Scanned ")).and_then(|rest| rest.rsplit_once(" file and found "))
        {
            found.read.push(path.to_owned());
        } else if let Some((path, _)) = (line.strip_prefix("Error running "))
            .and_then(|rest| rest.split_once(" extractor: "))
            .and_then(|(_, rest)| rest.split_once(": could not extract"))
        {
            // This one is relative to the root of the walk, such as `C:\\`.
            found.unread.push(format!("{root}{path}"));
        }
    }
    found
}

#[derive(Deserialize)]
struct Output {
    results: Vec<SourceResult>,
}

#[derive(Deserialize)]
struct SourceResult {
    source: Source,
    #[serde(default)]
    packages: Vec<PackageResult>,
}

#[derive(Deserialize)]
struct Source {
    path: String,
}

#[derive(Deserialize)]
struct PackageResult {
    package: Package,
    #[serde(default)]
    groups: Vec<Group>,
    #[serde(default)]
    vulnerabilities: Vec<Vulnerability>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    #[serde(default)]
    version: String,
    ecosystem: String,
}

#[derive(Deserialize)]
struct Group {
    ids: Vec<String>,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    max_severity: String,
}

#[derive(Deserialize)]
struct Vulnerability {
    id: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    affected: Vec<Affected>,
}

#[derive(Deserialize)]
struct Affected {
    #[serde(default)]
    package: Option<AffectedPackage>,
    #[serde(default)]
    ranges: Vec<Range>,
}

#[derive(Deserialize)]
struct AffectedPackage {
    name: String,
    ecosystem: String,
}

#[derive(Deserialize)]
struct Range {
    #[serde(default, rename = "type")]
    kind: String,
    #[serde(default)]
    events: Vec<Event>,
}

#[derive(Deserialize)]
struct Event {
    introduced: Option<String>,
    fixed: Option<String>,
}

/// OSV-Scanner's report. The caller checks the exit code first: without network the report is
/// empty, too.
pub fn read(json: &[u8]) -> serde_json::Result<Vec<Dependency>> {
    let output: Output = serde_json::from_slice(json)?;
    let mut found: Vec<Dependency> = Vec::new();
    for result in output.results {
        for p in result.packages {
            let advisories = p.groups.iter().filter_map(|g| advisory(g, &p)).collect();
            let same = found.iter_mut().find(|d| {
                d.lockfile == result.source.path
                    && d.ecosystem == p.package.ecosystem
                    && d.name == p.package.name
            });
            match same {
                Some(d) => merge(d, p.package.version, advisories),
                None => found.push(Dependency {
                    lockfile: result.source.path.clone(),
                    ecosystem: p.package.ecosystem,
                    name: p.package.name,
                    versions: vec![p.package.version],
                    advisories,
                    target: None,
                    impact: Impact::NotAssessed,
                }),
            }
        }
    }
    found.retain(|d| !d.advisories.is_empty());
    for d in &mut found {
        d.target = highest(d.advisories.iter().filter_map(|a| a.fixed.as_deref()));
        if let Some(target) = &d.target {
            d.impact = worst(d.versions.iter().map(|v| impact::of_update(v, target)));
        }
    }
    Ok(found)
}

fn advisory(group: &Group, p: &PackageResult) -> Option<Advisory> {
    let id = group.ids.first()?;
    let known = || {
        p.vulnerabilities
            .iter()
            .filter(|v| group.ids.contains(&v.id))
    };
    let fixes: Vec<String> = known().filter_map(|v| fixed_in(v, &p.package)).collect();
    Some(Advisory {
        id: id.clone(),
        aliases: (group.aliases.iter())
            .filter(|a| *a != id)
            .cloned()
            .collect(),
        summary: known()
            .next()
            .map(|v| v.summary.clone())
            .unwrap_or_default(),
        rating: severity::of_cvss(&group.max_severity),
        fixed: highest(fixes.iter().map(String::as_str)),
    })
}

/// `affected` also lists sibling packages (`lodash-es`), so the name must match, and only the
/// range that holds the installed version counts.
fn fixed_in(v: &Vulnerability, package: &Package) -> Option<String> {
    let installed = Version::parse(&package.version)?;
    let own = v.affected.iter().filter(|a| {
        (a.package.as_ref())
            .is_some_and(|p| p.name == package.name && p.ecosystem == package.ecosystem)
    });
    // A `GIT` range holds commits, and some of them read like versions.
    for range in own.flat_map(|a| &a.ranges).filter(|r| r.kind != "GIT") {
        let mut inside = false;
        for event in &range.events {
            if let Some(from) = event.introduced.as_deref().and_then(Version::parse) {
                inside = from.compare(&installed).is_le();
            }
            if let Some(fixed) = &event.fixed
                && inside
                && Version::parse(fixed).is_some_and(|f| f.compare(&installed).is_gt())
            {
                return Some(fixed.clone());
            }
        }
    }
    None
}

/// Another version of the same package. An advisory both have keeps the higher fix, and none when
/// one of them has none.
fn merge(into: &mut Dependency, version: String, advisories: Vec<Advisory>) {
    if !into.versions.contains(&version) {
        into.versions.push(version);
    }
    for a in advisories {
        match into.advisories.iter_mut().find(|b| b.id == a.id) {
            Some(b) => {
                let both = a.fixed.as_deref().zip(b.fixed.as_deref());
                b.fixed = both.and_then(|(a, b)| highest([a, b].into_iter()));
            }
            None => into.advisories.push(a),
        }
    }
}

fn highest<'a>(versions: impl Iterator<Item = &'a str>) -> Option<String> {
    versions
        .filter_map(|text| Some((Version::parse(text)?, text)))
        .max_by(|(a, _), (b, _)| a.compare(b))
        .map(|(_, text)| text.to_owned())
}

/// `NotAssessed` for one version means nobody can say for the whole update.
fn worst(impacts: impl Iterator<Item = Impact>) -> Impact {
    let all: Vec<Impact> = impacts.collect();
    [Impact::High, Impact::NotAssessed, Impact::Low]
        .into_iter()
        .find(|i| all.contains(i))
        .unwrap_or(Impact::NotAssessed)
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::security::Severity;
    use serde_json::{Value, json};

    use super::*;

    fn vulnerability(id: &str, name: &str, events: Value) -> Value {
        json!({"id": id, "summary": format!("about {id}"), "affected": [
            {"package": {"name": "lodash-es", "ecosystem": "npm"},
             "ranges": [{"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "99.0.0"}]}]},
            {"package": {"name": name, "ecosystem": "npm"},
             "ranges": [{"type": "SEMVER", "events": events}]}]})
    }

    fn package(version: &str, groups: Value, vulnerabilities: Value) -> Value {
        json!({"package": {"name": "lodash", "version": version, "ecosystem": "npm"},
            "groups": groups, "vulnerabilities": vulnerabilities})
    }

    fn report(packages: Value) -> Vec<Dependency> {
        let json = json!({"results": [{"source": {"path": "C:/r/package-lock.json"}, "packages": packages}]});
        read(json.to_string().as_bytes()).unwrap()
    }

    #[test]
    fn one_package_is_one_update_that_closes_all_its_advisories() {
        let found = report(json!([package(
            "4.17.15",
            json!([{"ids": ["G-1"], "aliases": ["G-1", "CVE-1"], "max_severity": "5.3"},
                   {"ids": ["G-2"], "aliases": [], "max_severity": "7.2"}]),
            json!([
                vulnerability(
                    "G-1",
                    "lodash",
                    json!([{"introduced": "4.0.0"}, {"fixed": "4.17.21"}])
                ),
                vulnerability(
                    "G-2",
                    "lodash",
                    json!([{"introduced": "0"}, {"fixed": "4.17.9"},
                       {"introduced": "4.17.10"}, {"fixed": "4.17.19"}])
                )
            ]),
        )]));
        let [d] = found.as_slice() else {
            panic!("{found:?}")
        };
        assert_eq!(d.rating().severity, Severity::High);
        assert_eq!(d.advisories[0].aliases, ["CVE-1"]);
        assert_eq!(d.advisories[1].fixed.as_deref(), Some("4.17.19"));
        assert_eq!(d.target.as_deref(), Some("4.17.21"));
        assert_eq!(d.impact, Impact::Low);
    }

    /// PyPI advisories list the commits of a fix before its version.
    #[test]
    fn a_commit_is_no_version() {
        let hash = "250a6d17978f9f6ac3ac887091f2d32886fbbb0b";
        let known = json!([{"id": "G-1", "affected": [
            {"package": {"name": "lodash", "ecosystem": "npm"}, "ranges": [
                {"type": "GIT", "events": [{"introduced": "0"}, {"fixed": hash}]},
                {"type": "ECOSYSTEM", "events": [{"introduced": "0"}, {"fixed": "65.5.1"}]}]}]}]);
        let found = report(json!([package("40.0.0", json!([{"ids": ["G-1"]}]), known)]));
        assert_eq!(found[0].target.as_deref(), Some("65.5.1"));
    }

    /// One fix is no fix when another installed version has none.
    #[test]
    fn a_fix_for_one_of_two_versions_is_not_shown_as_the_fix() {
        let groups = json!([{"ids": ["G-1"]}]);
        let of = |version, events| {
            package(
                version,
                groups.clone(),
                json!([vulnerability("G-1", "lodash", events)]),
            )
        };
        let old = of("1.0.0", json!([{"introduced": "0"}]));
        let new = of(
            "4.0.0",
            json!([{"introduced": "4.0.0"}, {"fixed": "4.0.1"}]),
        );
        for both in [json!([old, new]), json!([new, old])] {
            assert_eq!(report(both)[0].advisories[0].fixed, None);
        }
    }

    #[test]
    fn without_a_fix_there_is_no_target_and_no_estimate() {
        let found = report(json!([package(
            "4.17.15",
            json!([{"ids": ["G-1"], "max_severity": ""}]),
            json!([vulnerability("G-1", "lodash", json!([{"introduced": "0"}]))]),
        )]));
        assert_eq!(found[0].rating(), Rating::NOT_RATED);
        assert_eq!(
            (found[0].target.as_ref(), found[0].impact),
            (None, Impact::NotAssessed)
        );
    }

    #[test]
    fn two_versions_in_one_lockfile_are_one_finding_with_the_worse_impact() {
        let groups = json!([{"ids": ["G-1"], "max_severity": "9.8"}]);
        let known = json!([vulnerability(
            "G-1",
            "lodash",
            json!([{"introduced": "0"}, {"fixed": "4.17.21"}])
        )]);
        let found = report(json!([
            package("4.17.15", groups.clone(), known.clone()),
            package("3.10.1", groups, known),
        ]));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].versions, ["4.17.15", "3.10.1"]);
        assert_eq!(found[0].advisories.len(), 1);
        assert_eq!(found[0].impact, Impact::High);
    }

    #[test]
    fn a_report_that_cannot_be_read_is_an_error() {
        assert!(read(b"{}").is_err());
        assert_eq!(read(br#"{"results":[]}"#).unwrap(), []);
    }

    #[test]
    fn stderr_names_the_lockfiles_that_were_read_and_those_that_were_not() {
        let stderr = "Scanning dir C:\\my repo\n\
            Starting filesystem walk for root: C:\\\n\
            Scanned C:\\my repo\\b\\package-lock.json file and found 1 package\n\
            End status: 5 dirs visited, 4 Extract calls\n\
            Error running python/uvlock extractor: my repo/c/uv.lock: could not extract: toml: line 1\n";
        let found = lockfiles(stderr);
        assert_eq!(found.read, [r"C:\my repo\b\package-lock.json"]);
        assert_eq!(found.unread, [r"C:\my repo/c/uv.lock"]);
        assert_eq!(lockfiles("No package sources found"), Lockfiles::default());
    }
}
