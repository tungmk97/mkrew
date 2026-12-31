//! The Security tab and the Finding pane (SPEC §20Q): the parts without GPUI.

use std::collections::BTreeSet;

use mkrew_protocol::security::{
    Category, Confidence, Detail, Finding, Fix, FixState, Handling, Impact, ImpactBasis,
    RULES_COVER, Scan, Scanner, ScannerRun, ScannerState, SecurityList, SecurityStatus, Severity,
};
use ulid::Ulid;

use crate::text_box::Input;

/// Lines shown before and after the marked ones.
const CONTEXT: u32 = 3;
/// A finding may span a whole file.
const MAX_MARKED: u32 = 30;
/// Stands for every line of a file that holds a secret.
pub const MASK: &str = "••••••••";

/// Which findings the list shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Show {
    #[default]
    Open,
    Fixed,
    Ignored,
}

pub struct SecurityView {
    pub project_id: Ulid,
    /// `None` = loading.
    pub list: Option<Result<SecurityList, String>>,
    pub filter: Input,
    /// The categories on the list; empty = all.
    pub only: Vec<Category>,
    /// What the next scan looks for (empty = everything); `None` = the same as the last one.
    scan_for: Option<Vec<Category>>,
    pub show: Show,
    /// The row under the keyboard; it follows the finding, not the position.
    pub selected: Option<Ulid>,
    /// The open findings picked for a fix, also those the filter hides.
    pub marked: BTreeSet<Ulid>,
    /// The names of the files that were not read are open.
    pub details: bool,
    /// Git reported a change after the last scan ended.
    // ponytail: only seen while the app runs; compare tree hashes in the daemon if that is not enough.
    pub code_changed: bool,
}

/// One line of the list: a heading with its count, or an index into the findings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Heading(&'static str, usize),
    Finding(usize),
}

/// What the tab shows under its header.
#[derive(Debug, PartialEq, Eq)]
pub enum Body<'a> {
    Loading,
    Failed(&'a str),
    /// Never scanned, and there are scanners to download.
    Install,
    NeverScanned,
    /// The first scan: nothing to show yet.
    FirstScan(&'a Scan),
    /// Rows to show, or a word on why there are none.
    List,
}

impl SecurityView {
    pub fn new(project_id: Ulid) -> Self {
        Self {
            project_id,
            list: None,
            filter: Input::default(),
            only: Vec::new(),
            scan_for: None,
            show: Show::Open,
            selected: None,
            marked: BTreeSet::new(),
            details: false,
            code_changed: false,
        }
    }

    /// A failed refresh keeps the list that is on screen: `Err` gives the error back for a toast.
    pub fn loaded(&mut self, list: Result<SecurityList, String>) -> Result<(), String> {
        if let (Err(error), Some(Ok(_))) = (&list, &self.list) {
            return Err(error.clone());
        }
        let last = |list: &SecurityList| list.last.as_ref().map(|scan| scan.id);
        let before = self.found().and_then(last);
        if list.as_ref().ok().and_then(last) != before {
            self.code_changed = false;
            self.details = false;
        }
        self.list = Some(list);
        let open: BTreeSet<Ulid> = (self.found().into_iter())
            .flat_map(|list| &list.findings)
            .filter(|f| shows(Show::Open, f))
            .map(|f| f.id)
            .collect();
        self.marked.retain(|id| open.contains(id));
        Ok(())
    }

    /// What the next scan looks for; empty = everything.
    pub fn scan_for(&self) -> &[Category] {
        let last = || self.found()?.last.as_ref();
        match &self.scan_for {
            Some(chosen) => chosen,
            None => last().map_or(&[], |scan| &scan.categories),
        }
    }

    /// Adds or removes a category of the next scan; `None` = everything.
    pub fn choose_scan(&mut self, category: Option<Category>) {
        let mut chosen = self.scan_for().to_vec();
        choose(&mut chosen, category);
        self.scan_for = Some(chosen);
    }

    /// Adds or removes a category of the list; `None` = all.
    pub fn choose_only(&mut self, category: Option<Category>) {
        choose(&mut self.only, category);
    }

    /// The categories the list can show with the number of their findings, and those it is limited
    /// to.
    pub fn categories(&self) -> Vec<(Category, usize)> {
        let count = |category| {
            let findings = self.found().map_or(&[][..], |list| &list.findings);
            let of = |f: &&Finding| shows(self.show, f) && Category::of(&f.detail) == category;
            findings.iter().filter(of).count()
        };
        (Category::ALL.into_iter())
            .map(|category| (category, count(category)))
            .filter(|(category, n)| *n > 0 || self.only.contains(category))
            .collect()
    }

    /// The list is limited by words or by categories.
    fn filtered(&self) -> bool {
        !self.filter.as_str().trim().is_empty() || !self.only.is_empty()
    }

    /// Picks the selected row; one that the filter hides stays as it is.
    pub fn toggle_selected(&mut self) {
        let shown = self.shown_in(None);
        if let Some(id) = self.selected.filter(|id| shown.contains(id)) {
            self.toggle_mark(id);
        }
    }

    pub fn toggle_mark(&mut self, id: Ulid) {
        if !self.marked.remove(&id) {
            self.marked.insert(id);
        }
    }

    /// The open findings under the filter, of the group `title` or of all.
    fn shown_in(&self, title: Option<&str>) -> Vec<Ulid> {
        let Some(list) = self.found().filter(|_| self.show == Show::Open) else {
            return Vec::new();
        };
        let mut here = true;
        (self.rows().into_iter())
            .filter_map(|row| match row {
                Row::Heading(heading, _) => {
                    here = title.is_none_or(|title| title == heading);
                    None
                }
                Row::Finding(at) => here.then(|| list.findings[at].id),
            })
            .collect()
    }

    /// Every shown finding of the group `title` is picked.
    pub fn group_marked(&self, title: &str) -> bool {
        let shown = self.shown_in(Some(title));
        !shown.is_empty() && shown.iter().all(|id| self.marked.contains(id))
    }

    /// Picks the shown findings of a group (`None` = of all), or none when all are picked.
    pub fn mark_shown(&mut self, title: Option<&str>) {
        let shown = self.shown_in(title);
        if shown.iter().all(|id| self.marked.contains(id)) {
            for id in &shown {
                self.marked.remove(id);
            }
        } else {
            self.marked.extend(shown);
        }
    }

    /// What "Fix with agent" takes: the picks, else the selected row; the worst first.
    pub fn to_fix(&self) -> Vec<Finding> {
        let wanted = |f: &&Finding| {
            if self.marked.is_empty() {
                self.selected == Some(f.id)
            } else {
                self.marked.contains(&f.id)
            }
        };
        let mut found: Vec<Finding> = (self.found().into_iter())
            .flat_map(|list| &list.findings)
            .filter(|f| shows(Show::Open, f))
            .filter(wanted)
            .cloned()
            .collect();
        found.sort_by_key(|f| std::cmp::Reverse(f.severity));
        found
    }

    pub fn found(&self) -> Option<&SecurityList> {
        self.list.as_ref()?.as_ref().ok()
    }

    pub fn finding(&self, id: Ulid) -> Option<&Finding> {
        self.found()?.findings.iter().find(|f| f.id == id)
    }

    /// `git.changed`. During a scan it says nothing: the scan itself makes and removes a worktree.
    pub fn git_changed(&mut self) {
        let ended = (self.found()).is_some_and(|list| list.active.is_none() && list.last.is_some());
        self.code_changed |= ended;
    }

    /// Open findings that are new in this branch: the count on the tab.
    pub fn badge(&self) -> usize {
        let new = |f: &&Finding| f.handling == Handling::Open && f.new_in_branch == Some(true);
        (self.found()).map_or(0, |list| list.findings.iter().filter(new).count())
    }

    pub fn count(&self, show: Show) -> usize {
        (self.found()).map_or(0, |list| {
            list.findings.iter().filter(|f| shows(show, f)).count()
        })
    }

    /// The findings under the filter, the worst first, in groups.
    pub fn rows(&self) -> Vec<Row> {
        let Some(list) = self.found() else {
            return Vec::new();
        };
        let words = self.filter.as_str().trim().to_lowercase();
        let mut shown: Vec<usize> = (0..list.findings.len())
            .filter(|&at| shows(self.show, &list.findings[at]))
            .filter(|&at| words.is_empty() || matches(&list.findings[at], &words))
            .filter(|&at| Category::of(&list.findings[at].detail).is_in(&self.only))
            .collect();
        shown.sort_by(|&a, &b| {
            let (a, b) = (&list.findings[a], &list.findings[b]);
            (group(self.show, a).0.cmp(&group(self.show, b).0))
                .then(b.severity.cmp(&a.severity))
                .then_with(|| a.place.path.cmp(&b.place.path))
                .then(a.place.start_line.cmp(&b.place.start_line))
        });
        let mut rows = Vec::with_capacity(shown.len() + 2);
        for part in shown.chunk_by(|&a, &b| {
            group(self.show, &list.findings[a]) == group(self.show, &list.findings[b])
        }) {
            let title = group(self.show, &list.findings[part[0]]).1;
            rows.push(Row::Heading(title, part.len()));
            rows.extend(part.iter().map(|&at| Row::Finding(at)));
        }
        rows
    }

    /// Moves the selection by one finding; returns its row. Headings are passed over.
    pub fn step(&mut self, down: bool) -> Option<usize> {
        let rows = self.rows();
        let list = self.found()?;
        let at: Vec<(usize, Ulid)> = (rows.iter().enumerate())
            .filter_map(|(row, kind)| match kind {
                Row::Finding(at) => Some((row, list.findings[*at].id)),
                Row::Heading(..) => None,
            })
            .collect();
        let now = at.iter().position(|(_, id)| Some(*id) == self.selected);
        let next = match (now, down) {
            (None, _) => 0,
            (Some(now), true) => (now + 1).min(at.len() - 1),
            (Some(now), false) => now.saturating_sub(1),
        };
        let &(row, id) = at.get(next)?;
        self.selected = Some(id);
        Some(row)
    }

    pub fn body(&self, status: Option<&SecurityStatus>) -> Body<'_> {
        let list = match &self.list {
            None => return Body::Loading,
            Some(Err(error)) => return Body::Failed(error),
            Some(Ok(list)) => list,
        };
        match (&list.last, &list.active) {
            (None, Some(scan)) => Body::FirstScan(scan),
            (None, None) if status.is_some_and(missing_scanners) => Body::Install,
            (None, None) => Body::NeverScanned,
            (Some(_), _) => Body::List,
        }
    }

    /// What Enter opens: the selected finding, or the first one if the filter hides that.
    pub fn picked(&self) -> Option<Ulid> {
        let found = &self.found()?.findings;
        let ids: Vec<Ulid> = (self.rows().into_iter())
            .filter_map(|row| match row {
                Row::Finding(at) => Some(found.get(at)?.id),
                Row::Heading(..) => None,
            })
            .collect();
        (self.selected.filter(|id| ids.contains(id))).or_else(|| ids.first().copied())
    }

    /// What the rules cover, beside an empty list: without it unchecked code looks clean.
    pub fn coverage(&self) -> Option<&'static str> {
        let all = self.show == Show::Open && !self.filtered();
        all.then_some(RULES_COVER)
    }

    /// Why the list has no rows. "No findings" only after a complete scan.
    pub fn nothing(&self) -> &'static str {
        let last = self.found().and_then(|list| list.last.as_ref());
        let complete = last.is_some_and(|scan| gaps(scan).is_empty());
        let absent =
            |scan: &Scan| (scan.scanners.iter()).all(|s| s.state == ScannerState::NothingToCheck);
        let limited = last.is_some_and(|scan| !scan.categories.is_empty());
        match self.show {
            _ if self.filtered() => "No matching findings",
            Show::Fixed => "No fixed findings",
            Show::Ignored => "No ignored findings",
            Show::Open if last.is_some_and(absent) => "Nothing to check",
            Show::Open if !complete => "Nothing found in what was checked.",
            Show::Open if limited => "Nothing found in the scanned categories.",
            Show::Open if self.found().is_some_and(|l| !l.findings.is_empty()) => {
                "No open findings"
            }
            Show::Open => "No findings",
        }
    }
}

fn choose(chosen: &mut Vec<Category>, category: Option<Category>) {
    let Some(category) = category else {
        return chosen.clear();
    };
    if chosen.contains(&category) {
        chosen.retain(|c| *c != category);
    } else {
        chosen.push(category);
        *chosen = Category::normal(std::mem::take(chosen));
    }
}

/// The word on a button for `chosen`.
pub fn categories_label(chosen: &[Category]) -> String {
    match chosen {
        [] => "All categories".to_owned(),
        [one] => one.label().to_owned(),
        more => format!("{} categories", more.len()),
    }
}

/// What a scan is limited to, after its age; empty = it looks for everything.
pub fn limited(scan: &Scan) -> String {
    let names: Vec<&str> = scan.categories.iter().map(|c| c.label()).collect();
    if names.is_empty() {
        return String::new();
    }
    format!(" · Only {}", names.join(", "))
}

fn shows(show: Show, f: &Finding) -> bool {
    match show {
        Show::Open => f.handling == Handling::Open,
        Show::Fixed => f.handling == Handling::Fixed,
        Show::Ignored => f.handling == Handling::Ignored,
    }
}

/// The order and the title of the group of `f`.
fn group(show: Show, f: &Finding) -> (u8, &'static str) {
    match (show, f.new_in_branch) {
        (Show::Fixed, _) => (0, "Fixed"),
        (Show::Ignored, _) => (0, "Ignored"),
        (Show::Open, Some(true)) => (0, "New in this branch"),
        (Show::Open, Some(false)) => (1, "Existing"),
        (Show::Open, None) => (2, "Findings"),
    }
}

fn matches(f: &Finding, words: &str) -> bool {
    let has = |text: &str| text.to_lowercase().contains(words);
    has(&explain(f).title) || has(&f.place.path) || has(severity_word(f))
}

/// A scanner is missing that Mkrew can download.
pub fn missing_scanners(status: &SecurityStatus) -> bool {
    (status.scanners.iter()).any(|s| !s.installed && s.custom.is_none() && s.download.is_some())
}

/// Not one scanner is there: a scan cannot start before a download.
pub fn no_scanner(status: &SecurityStatus) -> bool {
    missing_scanners(status) && !status.scanners.iter().any(|s| s.installed)
}

/// What a finding says, in parts.
#[derive(Debug, PartialEq, Eq)]
pub struct Text {
    pub title: String,
    pub problem: String,
    pub fix: Option<String>,
}

pub fn explain(f: &Finding) -> Text {
    match &f.detail {
        Detail::Source { rules, message, .. } => {
            // Rule files wrap their messages.
            let words: Vec<&str> = message.split_whitespace().collect();
            let message = words.join(" ");
            let (first, rest) = match message.split_once(". ") {
                Some((first, rest)) => (first, rest.trim()),
                None => (message.trim_end_matches('.'), ""),
            };
            // Mkrew's own rules read "<what happens>, so <what follows>. <how to fix it>."; a test
            // in the daemon's `security/rules.rs` keeps them so.
            if rules.iter().any(|rule| rule.starts_with("mkrew-")) && !rest.is_empty() {
                return Text {
                    title: first.split(", so ").next().unwrap_or(first).to_owned(),
                    problem: format!("{first}."),
                    fix: Some(rest.to_owned()),
                };
            }
            let title = match first {
                "" => rules.first().map_or("Source problem", String::as_str),
                first => first,
            };
            Text {
                title: title.to_owned(),
                problem: message,
                fix: None,
            }
        }
        Detail::Secret { rule } => Text {
            title: format!("Secret in the code: {}", rule.replace(['-', '_'], " ")),
            problem: "This line looks like a password, a key or a token. Anyone who can read the \
                      repository, or its history, can use it."
                .to_owned(),
            fix: Some(
                "Revoke it and make a new one: removing the line does not remove it from the \
                 history. Keep the new one outside the repository, for example in an environment \
                 variable."
                    .to_owned(),
            ),
        },
        Detail::Dependency {
            name,
            versions,
            advisories,
            target,
            ..
        } => {
            let versions = versions.join(", ");
            let problems = match advisories.len() {
                1 => "1 known problem".to_owned(),
                n => format!("{n} known problems"),
            };
            Text {
                title: format!("{name} {versions}: {problems}"),
                problem: format!("{name} {versions} has {problems}."),
                fix: Some(match target {
                    Some(target) => format!("Update {name} to {target}."),
                    None => "No version without these problems is known.".to_owned(),
                }),
            }
        }
    }
}

pub fn severity_word(f: &Finding) -> &'static str {
    match f.severity {
        _ if !f.rated => "Not rated",
        Severity::Low => "Low",
        Severity::Medium => "Medium",
        Severity::High => "High",
        Severity::Critical => "Critical",
    }
}

pub fn impact_word(impact: Impact) -> &'static str {
    match impact {
        Impact::NotAssessed => "Not assessed",
        Impact::None => "None",
        Impact::Low => "Low",
        Impact::Medium => "Medium",
        Impact::High => "High",
    }
}

/// How anybody knows the impact of the fix.
pub fn impact_basis(basis: Option<ImpactBasis>) -> &'static str {
    match basis {
        None => "Nobody has checked yet what this fix may break.",
        Some(ImpactBasis::Estimated) => "Estimated from the version numbers, not from your code.",
        Some(ImpactBasis::Assessed) => "An agent read the code that uses it.",
        Some(ImpactBasis::Tested) => "An agent ran tests with the fix applied.",
    }
}

pub fn confidence_word(confidence: Confidence) -> &'static str {
    match confidence {
        Confidence::Suspected => "Suspected",
        Confidence::Confirmed => "Confirmed",
        Confidence::LikelyFalsePositive => "Likely a false alarm",
    }
}

/// How far a fix is. `running`: its agent works or asks something.
pub fn fix_word(fix: &Fix, running: bool) -> &'static str {
    match fix.state {
        _ if running => "Fixing…",
        FixState::Unchecked => "Fix not checked",
        FixState::StillThere => "Still there after the fix",
        FixState::Fixed => "Fixed in task",
    }
}

/// `export.py:42`; a package has only its lockfile.
pub fn place_label(f: &Finding) -> String {
    let name = f.place.path.rsplit('/').next().unwrap_or(&f.place.path);
    match f.detail {
        Detail::Dependency { .. } => name.to_owned(),
        _ => format!("{name}:{}", f.place.start_line),
    }
}

/// `api/export.py:42`, from the workspace folder.
pub fn place_path(f: &Finding) -> String {
    match f.detail {
        Detail::Dependency { .. } => f.place.path.clone(),
        _ => format!("{}:{}", f.place.path, f.place.start_line),
    }
}

/// What a scanner looks at.
pub fn area(scanner: Scanner) -> &'static str {
    match scanner {
        Scanner::Opengrep => "Code",
        Scanner::OsvScanner => "Dependencies",
        Scanner::Gitleaks => "Secrets",
    }
}

pub fn state_word(state: ScannerState) -> &'static str {
    match state {
        ScannerState::Queued => "Waiting",
        ScannerState::Running => "Checking…",
        ScannerState::Done => "Done",
        ScannerState::Partial => "Not complete",
        ScannerState::NothingToCheck => "Nothing to check",
        ScannerState::Failed => "Failed",
        ScannerState::Canceled => "Stopped",
    }
}

/// What the scan did not check, one line for each scanner; empty = it is complete.
pub fn gaps(scan: &Scan) -> Vec<String> {
    let line = |run: &ScannerRun| {
        let area = area(run.scanner);
        let note = run.note.trim();
        let text = match (run.state, run.unread.len()) {
            (ScannerState::Done | ScannerState::NothingToCheck, _) => return None,
            (ScannerState::Canceled, _) => format!("{area}: stopped."),
            (ScannerState::Queued | ScannerState::Running, _) => format!("{area}: did not end."),
            (ScannerState::Failed, _) if note.is_empty() => format!("{area}: failed."),
            (ScannerState::Partial, 0) if note.is_empty() => format!("{area}: not complete."),
            (_, 0) | (ScannerState::Failed, _) => format!("{area}: {note}"),
            (_, n) => {
                let files = if n == 1 { "file" } else { "files" };
                let why = match run.scanner {
                    Scanner::Opengrep => " (over 300 KB, or not readable)",
                    _ => "",
                };
                format!("{area}: {n} {files} not read{why}.")
            }
        };
        Some(text)
    };
    scan.scanners.iter().filter_map(line).collect()
}

/// What was not there to check, in words: "No findings" says nothing about it.
pub fn absent(scan: &Scan) -> Vec<&str> {
    let noted = |run: &ScannerRun| run.state == ScannerState::Done && !run.note.is_empty();
    (scan.scanners.iter())
        .filter(|run| run.state == ScannerState::NothingToCheck || noted(run))
        .map(|run| match run.scanner {
            _ if !run.note.is_empty() => run.note.as_str(),
            Scanner::Opengrep => "No code in a language the rules know.",
            Scanner::OsvScanner => "No package list to check.",
            Scanner::Gitleaks => "No files to search for secrets.",
        })
        .collect()
}

/// A line of the code around a finding. `text` is masked where it may hold a secret.
#[derive(Debug, PartialEq, Eq)]
pub struct CodeLine {
    pub number: u32,
    pub text: String,
    pub marked: bool,
}

/// The lines around `f` in `text`, the file as it is now; `None`: the file ends before them.
/// If a finding says that this file holds a secret, no line of it is shown: after an edit the
/// secret is in another line than the scan found.
pub fn code(text: &str, f: &Finding, all: &[Finding]) -> Option<Vec<CodeLine>> {
    let (start, end) = (f.place.start_line.max(1), f.place.end_line);
    let end = end.clamp(start, start.saturating_add(MAX_MARKED - 1));
    let secret = hidden(f, all);
    let first = start.saturating_sub(CONTEXT).max(1);
    let lines: Vec<CodeLine> = (first..=end.saturating_add(CONTEXT))
        .zip(text.lines().skip(first as usize - 1))
        .map(|(number, line)| CodeLine {
            number,
            text: if secret { MASK } else { line }.to_owned(),
            marked: (start..=end).contains(&number),
        })
        .collect();
    lines.iter().any(|line| line.marked).then_some(lines)
}

/// The file of `f` holds a secret, so its text is not shown.
fn hidden(f: &Finding, all: &[Finding]) -> bool {
    (all.iter()).any(|other| other.place.path == f.place.path && other.detail.holds_secret())
}

/// `0:42`, `3:05`.
pub fn elapsed(from: i64, now: i64) -> String {
    let seconds = (now - from).max(0) / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::security::{Download, ImpactReport, Place, ScannerInfo};

    use super::*;

    fn source(path: &str, line: u32, severity: Severity, new: Option<bool>) -> Finding {
        Finding {
            id: Ulid::new(),
            project_id: Ulid::nil(),
            detail: Detail::Source {
                rules: vec!["mkrew-fastapi-sql-injection".into()],
                cwe: Some(89),
                message: "Data from a request is part of the SQL text, so a caller can change the \
                          query. Keep the SQL text fixed and pass the value as a bound parameter."
                    .into(),
                flow: vec![],
            },
            severity,
            rated: true,
            impact: ImpactReport::estimated(Impact::NotAssessed),
            handling: Handling::Open,
            ignore_reason: None,
            confidence: Confidence::Suspected,
            place: Place {
                path: path.into(),
                start_line: line,
                end_line: line,
            },
            new_in_branch: new,
            first_seen: 0,
            last_seen: 0,
            fix: None,
        }
    }

    fn scan(states: [ScannerState; 3]) -> Scan {
        let scanners = [Scanner::Opengrep, Scanner::OsvScanner, Scanner::Gitleaks];
        Scan {
            id: Ulid::new(),
            project_id: Ulid::nil(),
            task_id: None,
            started_at: 0,
            ended_at: Some(1),
            scanners: (scanners.into_iter().zip(states))
                .map(|(scanner, state)| ScannerRun {
                    scanner,
                    state,
                    note: String::new(),
                    unread: vec![],
                })
                .collect(),
            categories: vec![],
            base_note: None,
        }
    }

    fn view(findings: Vec<Finding>) -> SecurityView {
        let mut view = SecurityView::new(Ulid::nil());
        let list = SecurityList {
            active: None,
            last: Some(scan([ScannerState::Done; 3])),
            findings,
        };
        view.loaded(Ok(list)).unwrap();
        view
    }

    fn paths(view: &SecurityView) -> Vec<String> {
        let findings = &view.found().unwrap().findings;
        (view.rows().iter())
            .map(|row| match row {
                Row::Heading(title, n) => format!("{title} {n}"),
                Row::Finding(at) => place_label(&findings[*at]),
            })
            .collect()
    }

    #[test]
    fn new_ones_come_first_and_then_the_worst() {
        let mut ignored = source("z.py", 1, Severity::Critical, Some(true));
        ignored.handling = Handling::Ignored;
        let mut view = view(vec![
            source("old.py", 1, Severity::Critical, Some(false)),
            source("b.py", 9, Severity::High, Some(true)),
            source("b.py", 2, Severity::High, Some(true)),
            source("a.py", 1, Severity::Critical, Some(true)),
            ignored,
        ]);
        assert_eq!(
            paths(&view),
            [
                "New in this branch 3",
                "a.py:1",
                "b.py:2",
                "b.py:9",
                "Existing 1",
                "old.py:1"
            ]
        );
        assert_eq!(view.badge(), 3);
        view.filter.insert("OLD");
        assert_eq!(paths(&view), ["Existing 1", "old.py:1"]);
        view.filter = Input::default();
        view.show = Show::Ignored;
        assert_eq!(paths(&view), ["Ignored 1", "z.py:1"]);
    }

    #[test]
    fn the_list_can_be_limited_to_categories() {
        let mut secret = source("keys.env", 1, Severity::High, Some(true));
        secret.detail = Detail::Secret { rule: "key".into() };
        let mut fixed = secret.clone();
        fixed.id = Ulid::new();
        fixed.handling = Handling::Fixed;
        let sql = source("a.py", 1, Severity::High, Some(true));
        let mut view = view(vec![sql, secret.clone(), fixed]);
        use Category::{Injection, Secrets, Xss};
        assert_eq!(view.categories(), [(Injection, 1), (Secrets, 1)]);
        view.choose_only(Some(Secrets));
        assert_eq!(paths(&view), ["New in this branch 1", "keys.env:1"]);
        // Ctrl+A picks what is on the list.
        view.mark_shown(None);
        assert_eq!(view.marked, BTreeSet::from([secret.id]));
        // The words count, too.
        view.filter.insert("a.py");
        assert!(view.rows().is_empty());
        assert_eq!(view.nothing(), "No matching findings");
        view.filter = Input::default();
        view.choose_only(Some(Xss));
        assert_eq!(view.categories().len(), 3, "a chosen one can be removed");
        view.choose_only(None);
        assert_eq!(view.rows().len(), 3);
        view.show = Show::Fixed;
        assert_eq!(view.categories(), [(Secrets, 1)]);
    }

    #[test]
    fn the_next_scan_looks_for_the_same_until_the_user_changes_it() {
        use Category::{Secrets, Xss};
        let mut view = SecurityView::new(Ulid::nil());
        assert!(view.scan_for().is_empty());
        let mut last = scan([ScannerState::Done; 3]);
        last.categories = vec![Xss];
        assert_eq!(limited(&last), " · Only XSS");
        let list = SecurityList {
            last: Some(last),
            ..Default::default()
        };
        view.loaded(Ok(list)).unwrap();
        assert_eq!(view.nothing(), "Nothing found in the scanned categories.");
        assert_eq!(view.scan_for(), [Xss]);
        view.choose_scan(Some(Secrets));
        assert_eq!(view.scan_for(), [Xss, Secrets]);
        view.choose_scan(Some(Xss));
        view.choose_scan(Some(Secrets));
        assert!(view.scan_for().is_empty(), "nothing chosen is everything");
    }

    #[test]
    fn picks_follow_the_open_findings() {
        let a = source("a.py", 1, Severity::High, Some(true));
        let b = source("b.py", 1, Severity::Critical, Some(false));
        let mut view = view(vec![a.clone(), b.clone()]);
        let ids =
            |view: &SecurityView| -> Vec<Ulid> { view.to_fix().iter().map(|f| f.id).collect() };
        assert!(ids(&view).is_empty());
        view.selected = Some(a.id);
        assert_eq!(ids(&view), [a.id], "without a pick, the selected row");
        view.mark_shown(None);
        assert_eq!(ids(&view), [b.id, a.id], "the worst first");
        view.mark_shown(Some("Existing"));
        assert_eq!(ids(&view), [a.id]);
        assert!(view.group_marked("New in this branch"));
        assert!(!view.group_marked("Existing"));
        // A pick that the filter hides stays.
        view.filter.insert("b.py");
        view.mark_shown(None);
        assert_eq!(ids(&view), [b.id, a.id]);
        view.toggle_mark(a.id);
        assert_eq!(ids(&view), [b.id]);

        let mut fixed = b.clone();
        fixed.handling = Handling::Fixed;
        let list = SecurityList {
            active: None,
            last: Some(scan([ScannerState::Done; 3])),
            findings: vec![a, fixed],
        };
        view.selected = None;
        view.loaded(Ok(list)).unwrap();
        assert!(ids(&view).is_empty());
    }

    #[test]
    fn the_selection_stays_on_its_finding_and_skips_headings() {
        let first = source("b.py", 1, Severity::High, Some(true));
        let last = source("c.py", 1, Severity::High, Some(false));
        let mut view = view(vec![first.clone(), last.clone()]);
        assert_eq!((view.step(true), view.selected), (Some(1), Some(first.id)));
        assert_eq!((view.step(true), view.selected), (Some(3), Some(last.id)));
        assert_eq!(view.step(true), Some(3));
        // Another scan puts one before it.
        let worse = source("a.py", 1, Severity::Critical, Some(true));
        let list = SecurityList {
            active: None,
            last: Some(scan([ScannerState::Done; 3])),
            findings: vec![worse, first.clone(), last.clone()],
        };
        view.loaded(Ok(list)).unwrap();
        assert_eq!((view.step(false), view.selected), (Some(2), Some(first.id)));
        view.filter.insert("no such");
        assert_eq!(view.step(true), None);
    }

    #[test]
    fn a_scan_with_gaps_never_says_no_findings() {
        let mut view = view(vec![]);
        assert_eq!(view.nothing(), "No findings");
        for state in [
            ScannerState::Partial,
            ScannerState::Failed,
            ScannerState::Canceled,
        ] {
            let last = scan([state, ScannerState::Done, ScannerState::NothingToCheck]);
            assert_eq!(gaps(&last).len(), 1, "{state:?}");
            let list = SecurityList {
                active: None,
                last: Some(last),
                findings: vec![],
            };
            view.loaded(Ok(list)).unwrap();
            assert_eq!(view.nothing(), "Nothing found in what was checked.");
            assert_eq!(view.body(None), Body::List);
        }
        let mut last = scan([
            ScannerState::Partial,
            ScannerState::Done,
            ScannerState::Done,
        ]);
        last.scanners[0].unread = vec!["big.py".into()];
        assert_eq!(
            gaps(&last),
            ["Code: 1 file not read (over 300 KB, or not readable)."]
        );
    }

    #[test]
    fn what_was_not_there_is_said() {
        let last = scan([
            ScannerState::NothingToCheck,
            ScannerState::Done,
            ScannerState::Done,
        ]);
        assert!(gaps(&last).is_empty());
        assert_eq!(absent(&last), ["No code in a language the rules know."]);
        let mut limited = scan([ScannerState::Done; 3]);
        limited.scanners[0].note = "Some code has no rule.".into();
        assert!(gaps(&limited).is_empty());
        assert_eq!(absent(&limited), ["Some code has no rule."]);
    }

    #[test]
    fn the_tab_says_what_the_next_step_is() {
        let mut view = SecurityView::new(Ulid::nil());
        assert_eq!(view.body(None), Body::Loading);
        assert_eq!(view.loaded(Err("gone".into())), Ok(()));
        assert_eq!(view.body(None), Body::Failed("gone"));
        view.loaded(Ok(SecurityList::default())).unwrap();
        assert_eq!(view.body(None), Body::NeverScanned);
        let mut status = SecurityStatus {
            scanners: vec![ScannerInfo {
                scanner: Scanner::Gitleaks,
                installed: false,
                custom: None,
                download: Some(Download {
                    version: "1".into(),
                    license: "MIT".into(),
                    url: String::new(),
                    size: 1,
                }),
            }],
            ..Default::default()
        };
        assert_eq!(view.body(Some(&status)), Body::Install);
        assert!(no_scanner(&status));
        // With one of them a scan can start, but the other one is still offered.
        let mut other = status.scanners[0].clone();
        other.installed = true;
        status.scanners.push(other);
        assert_eq!(view.body(Some(&status)), Body::Install);
        assert!(!no_scanner(&status));
        status.scanners[0].installed = true;
        assert_eq!(view.body(Some(&status)), Body::NeverScanned);
        assert!(!no_scanner(&status));
        let first = scan([ScannerState::Queued; 3]);
        let list = SecurityList {
            active: Some(first.clone()),
            ..Default::default()
        };
        view.loaded(Ok(list)).unwrap();
        assert_eq!(view.body(None), Body::FirstScan(&first));
        let list = SecurityList {
            last: Some(scan([ScannerState::NothingToCheck; 3])),
            ..Default::default()
        };
        view.loaded(Ok(list)).unwrap();
        assert_eq!(view.body(None), Body::List);
        assert_eq!(view.nothing(), "Nothing to check");
        // A list that is on screen stays when a refresh fails.
        assert_eq!(view.loaded(Err("gone".into())), Err("gone".into()));
        assert_eq!(view.body(None), Body::List);
    }

    #[test]
    fn code_changed_counts_from_the_end_of_a_scan_to_the_next_one() {
        let mut view = view(vec![]);
        let mut list = view.found().unwrap().clone();
        list.active = Some(scan([ScannerState::Running; 3]));
        view.loaded(Ok(list.clone())).unwrap();
        view.git_changed();
        assert!(!view.code_changed);
        list.active = None;
        view.loaded(Ok(list.clone())).unwrap();
        view.git_changed();
        // The same scan again, for example after an ignore.
        view.loaded(Ok(list.clone())).unwrap();
        assert!(view.code_changed);
        list.last = Some(scan([ScannerState::Done; 3]));
        view.loaded(Ok(list)).unwrap();
        assert!(!view.code_changed);
    }

    #[test]
    fn a_message_is_split_only_when_mkrew_wrote_it() {
        let mut f = source("a.py", 1, Severity::High, None);
        assert_eq!(
            explain(&f),
            Text {
                title: "Data from a request is part of the SQL text".into(),
                problem: "Data from a request is part of the SQL text, so a caller can change the \
                          query."
                    .into(),
                fix: Some(
                    "Keep the SQL text fixed and pass the value as a bound parameter.".into()
                ),
            }
        );
        let message = "Weak hash, so it breaks. Use another one.";
        let wrapped = "Weak hash,\n  so it breaks. Use\nanother one.\n";
        f.detail = Detail::Source {
            rules: vec!["python_md5".into()],
            cwe: None,
            message: wrapped.into(),
            flow: vec![],
        };
        let text = explain(&f);
        assert_eq!(text.title, "Weak hash, so it breaks");
        assert_eq!((text.problem.as_str(), text.fix), (message, None));
    }

    #[test]
    fn a_file_with_a_secret_shows_no_text_even_after_an_edit() {
        let f = source("app.env", 5, Severity::High, None);
        let mut secret = source("app.env", 3, Severity::High, None);
        secret.detail = Detail::Secret { rule: "key".into() };
        let all = [f.clone(), secret.clone()];
        // A line was added above after the scan: the secret is in line 4 now.
        let text = "new\n1\n2\nKEY=hunter2\n4\n5\n6\n";
        for shown in [&f, &secret] {
            let lines = code(text, shown, &all).unwrap();
            assert!(lines.iter().all(|l| l.text == MASK), "{lines:?}");
            let marked = lines.iter().find(|l| l.marked).unwrap();
            assert_eq!(marked.number, shown.place.start_line);
        }
        for cwe in [259, 321, 522, 798] {
            let mut f = f.clone();
            f.detail = Detail::Source {
                rules: vec![],
                cwe: Some(cwe),
                message: String::new(),
                flow: vec![],
            };
            let lines = code(text, &f, std::slice::from_ref(&f)).unwrap();
            assert!(lines.iter().all(|l| l.text == MASK), "{cwe}");
        }
    }

    #[test]
    fn code_shows_the_lines_around_a_problem() {
        let f = source("a.py", 5, Severity::High, None);
        let mut secret = source("b.env", 5, Severity::High, None);
        secret.detail = Detail::Secret { rule: "key".into() };
        let all = [f.clone(), secret];
        let lines = code("1\n2\n3\n4\n5\n6\n7\n8\n9\n", &f, &all).unwrap();
        let shown: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(shown, ["2", "3", "4", "5", "6", "7", "8"]);
        assert_eq!(lines.iter().find(|l| l.marked).unwrap().number, 5);
        assert_eq!(code("1\n2\n3\n", &f, &all), None);
    }

    #[test]
    fn enter_opens_a_finding_that_is_listed() {
        let first = source("a.py", 1, Severity::High, Some(true));
        let last = source("b.py", 1, Severity::High, Some(true));
        let mut view = view(vec![first.clone(), last.clone()]);
        view.selected = Some(first.id);
        assert_eq!(view.picked(), Some(first.id));
        view.filter.insert("b.py");
        assert_eq!(view.picked(), Some(last.id));
        view.filter.insert("no such");
        assert_eq!(view.picked(), None);
    }

    #[test]
    fn an_empty_result_says_what_the_rules_cover() {
        let mut view = view(vec![]);
        assert!(view.coverage().is_some_and(|text| text.contains("FastAPI")));
        view.show = Show::Fixed;
        assert_eq!(view.coverage(), None);
    }

    #[test]
    fn a_program_of_the_user_is_never_downloaded() {
        let mut status = SecurityStatus {
            scanners: vec![ScannerInfo {
                scanner: Scanner::Gitleaks,
                installed: false,
                custom: Some("C:/no/such.exe".into()),
                download: Some(Download {
                    version: "1".into(),
                    license: "MIT".into(),
                    url: String::new(),
                    size: 1,
                }),
            }],
            ..Default::default()
        };
        assert!(!missing_scanners(&status));
        status.scanners[0].custom = None;
        assert!(missing_scanners(&status));
    }
}
