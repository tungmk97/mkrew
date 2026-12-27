//! The E2E pane's state (spec 2026-12-26 §9): which run and case show, and what can run. Pure.

use mkrew_core::e2e::{Kind, one_line, rerun_scope};
use mkrew_protocol::{E2eActive, E2eCase, E2eRun, E2eRunRow, E2eRuns, E2eShot};
use ulid::Ulid;

use crate::split::FileKey;
use crate::text_box::Input;

/// Marks a screenshot in the media cache; no workspace path starts like this.
const SHOT: &str = "e2e-run://";

#[derive(Debug, Default)]
pub struct E2ePane {
    pub runs: Option<E2eRuns>,
    /// Why the last request failed; the results stay.
    pub error: Option<String>,
    pub all_branches: bool,
    /// The selected run's name.
    pub run: Option<String>,
    /// The user picked `run`: an older one, or any while a run was active.
    pinned: bool,
    /// A newer run arrived while `pinned`.
    pub fresh: bool,
    pub report: Option<Result<E2eRun, String>>,
    case: Option<String>,
    pub picked_viewport: Option<String>,
    pub failed_only: bool,
    pub filter: Input,
    /// A narrow pane shows the case instead of the list.
    pub in_case: bool,
    /// Unix ms of the last change in the target's folder, seen while the pane is open.
    pub edited_at: Option<i64>,
    serial: u64,
    /// The answer of `serial` is still out.
    waiting: bool,
    /// Something changed while it was: ask once more after it.
    again: bool,
    /// How often the user picked a run.
    picks: u64,
    /// The session of a run this pane started: its result is selected even over a picked run.
    follow_next: Option<Ulid>,
}

impl E2ePane {
    /// The model of another target: empty, but no answer still out for this one matches it.
    pub fn retargeted(&self) -> E2ePane {
        E2ePane {
            serial: self.serial,
            ..E2ePane::default()
        }
    }

    /// The number of a new `e2e.runs`, or `None` while one is out: then
    /// [`Self::take_again`] asks for one more after its answer.
    pub fn ask(&mut self) -> Option<u64> {
        if self.waiting {
            self.again = true;
            return None;
        }
        self.waiting = true;
        self.serial += 1;
        Some(self.serial)
    }

    pub fn take_again(&mut self) -> bool {
        !self.waiting && std::mem::take(&mut self.again)
    }

    /// The connection was replaced: no answer still out counts.
    pub fn drop_answers(&mut self) {
        self.serial += 1;
        (self.waiting, self.again) = (false, false);
    }

    /// What [`Self::started`] needs from the time of the start.
    pub fn picks(&self) -> u64 {
        self.picks
    }

    /// A run this pane started is under way, unless the user picked a run since the click.
    pub fn started(&mut self, picks: u64, session_id: Ulid) {
        if self.picks == picks {
            self.follow_next = Some(session_id);
        }
    }

    /// The answer of request `serial`. Returns the run whose report has to be loaded.
    pub fn runs_loaded(&mut self, serial: u64, got: Result<E2eRuns, String>) -> Option<String> {
        if serial != self.serial {
            return None;
        }
        self.waiting = false;
        match got {
            Err(error) => {
                self.error = Some(error);
                None
            }
            Ok(runs) => {
                self.error = None;
                let before = self.newest();
                let ended = (runs.active.as_ref())
                    .filter(|active| active.ended.is_some())
                    .map(|active| active.session_id);
                self.runs = Some(runs);
                // Run names start with a time stamp, so a later run compares greater.
                if self.follow_next.is_some() && self.newest() > before {
                    (self.pinned, self.follow_next) = (false, None);
                } else if ended.is_some() && ended == self.follow_next {
                    // It ended without a report: the next new run is not this pane's.
                    self.follow_next = None;
                }
                let load = self.follow();
                let after = self.newest();
                self.fresh |= self.pinned && after != self.run && after > before;
                load
            }
        }
    }

    /// The newest run of the shown rows.
    fn newest(&self) -> Option<String> {
        self.rows().first().map(|row| row.run.clone())
    }

    /// Selects the newest run unless the user holds one that is still shown. Returns the selected
    /// run while it has no good report.
    fn follow(&mut self) -> Option<String> {
        let newest = self.newest();
        let held =
            self.pinned && (self.rows().iter()).any(|row| Some(&row.run) == self.run.as_ref());
        if held {
            self.fresh &= newest != self.run;
        } else {
            self.pinned = false;
            self.fresh = false;
            if newest != self.run {
                self.select(newest);
            }
        }
        match self.report() {
            Some(_) => None,
            None => self.run.clone(),
        }
    }

    fn select(&mut self, run: Option<String>) {
        self.run = run;
        self.report = None;
        self.picked_viewport = None;
    }

    pub fn pick_run(&mut self, run: &str) {
        self.picks += 1;
        self.follow_next = None;
        let newest = self.rows().first().is_some_and(|row| row.run == run);
        // An active run's result must not take the place of a picked one.
        self.pinned = !newest || self.running().is_some();
        if self.run.as_deref() == Some(run) && self.report().is_some() {
            return;
        }
        self.fresh = false;
        self.select(Some(run.to_owned()));
    }

    /// "New results": returns the run to load.
    pub fn show_newest(&mut self) -> Option<String> {
        self.pinned = false;
        self.follow()
    }

    /// Shows all branches or the target's; returns the run to load.
    pub fn set_all_branches(&mut self, on: bool) -> Option<String> {
        self.all_branches = on;
        self.follow()
    }

    /// The report of `run`. The selected case stays when the report has it and this is a reload
    /// of the same run, or nothing failed, or it failed there too; else the first failure shows.
    /// A failed reload keeps the good report.
    pub fn run_loaded(&mut self, run: &str, got: Result<E2eRun, String>) {
        // `select` drops the report, so a good one here is of this run.
        let reload = self.report().is_some();
        if self.run.as_deref() != Some(run) || (reload && got.is_err()) {
            return;
        }
        self.report = Some(got);
        if self.report().is_none() {
            return;
        }
        let kept = self
            .case()
            .is_some_and(|case| reload || Kind::of(&case.result).fails() || self.failed() == 0);
        if !kept {
            self.case = self.cases().first().map(|case| case.id.clone());
        }
    }

    /// The runs of the target's branch and the broken ones, or all.
    pub fn rows(&self) -> Vec<&E2eRunRow> {
        let Some(runs) = &self.runs else {
            return Vec::new();
        };
        let all = self.all_branches || runs.branch.is_none();
        (runs.runs.iter())
            // A broken report has no branch; its reason has to show.
            .filter(|row| all || row.problem.is_some() || row.branch == runs.branch)
            .collect()
    }

    pub fn report(&self) -> Option<&E2eRun> {
        self.report.as_ref()?.as_ref().ok()
    }

    /// The report's cases under the filters, failures first, then its own order.
    pub fn cases(&self) -> Vec<&E2eCase> {
        let Some(run) = self.report() else {
            return Vec::new();
        };
        (self.case_order().into_iter())
            .map(|ix| &run.cases[ix])
            .collect()
    }

    /// Where in the report the [`Self::cases`] are: what a virtual list keeps.
    pub fn case_order(&self) -> Vec<usize> {
        let words = self.filter.as_str().trim().to_lowercase();
        let all = self.report().map_or(&[][..], |run| &run.cases);
        let mut order: Vec<usize> = (all.iter().enumerate())
            .filter(|(_, case)| !self.failed_only || Kind::of(&case.result).fails())
            .filter(|(_, case)| {
                words.is_empty()
                    || [&case.id, &case.title, &case.feature]
                        .iter()
                        .any(|text| text.to_lowercase().contains(&words))
            })
            .map(|(ix, _)| ix)
            .collect();
        order.sort_by_key(|&ix| !Kind::of(&all[ix].result).fails());
        order
    }

    /// The case list and its filter field are on the pane.
    pub fn has_list(&self) -> bool {
        self.report().is_some() && !self.rows().is_empty()
    }

    pub fn case(&self) -> Option<&E2eCase> {
        let id = self.case.as_deref()?;
        self.report()?.cases.iter().find(|case| case.id == id)
    }

    pub fn pick_case(&mut self, id: &str) {
        self.case = Some(id.to_owned());
        self.picked_viewport = None;
    }

    /// ↑ / ↓ in the shown list; returns the newly selected row, `None` when nothing changed.
    pub fn step(&mut self, by: isize) -> Option<usize> {
        let cases = self.cases();
        let last = cases.len().checked_sub(1)?;
        let at = (cases.iter()).position(|case| Some(&case.id) == self.case.as_ref());
        let to = at.map_or(0, |at| at.saturating_add_signed(by).min(last));
        let id = cases[to].id.clone();
        if self.case.as_ref() == Some(&id) {
            return None;
        }
        self.pick_case(&id);
        Some(to)
    }

    /// The viewport of the shown case: the picked one, the one its marks are about, or a
    /// failed one.
    pub fn viewport(&self) -> Option<&str> {
        let case = self.case()?;
        (self.picked_viewport.as_deref())
            .or(case.marks_viewport.as_deref())
            .or_else(|| {
                let failed = (case.viewports.iter()).find(|(_, word)| Kind::of(word).fails());
                Some(failed.or(case.viewports.first())?.0.as_str())
            })
    }

    pub fn shots(&self) -> Vec<&E2eShot> {
        let (Some(case), Some(viewport)) = (self.case(), self.viewport()) else {
            return Vec::new();
        };
        (case.shots.iter())
            .filter(|shot| shot.viewport == viewport)
            .collect()
    }

    pub fn failed(&self) -> usize {
        (self.report().into_iter())
            .flat_map(|run| &run.cases)
            .filter(|case| Kind::of(&case.result).fails())
            .count()
    }

    /// The scope that runs the shown run's failed cases again, or why there is none.
    pub fn rerun_or_why(&self) -> Result<Vec<String>, &'static str> {
        const NONE: &str = "No failed cases in this run";
        const CANNOT: &str = "Cannot rerun these cases";
        match &self.report {
            Some(Ok(run)) => {
                let scope = rerun_scope(run);
                match self.failed() {
                    _ if !scope.is_empty() => Ok(scope),
                    0 => Err(NONE),
                    // Too many failures without a feature to name leave nothing to ask for.
                    _ => Err(CANNOT),
                }
            }
            Some(Err(_)) => Err(CANNOT),
            None if self.run.is_some() || (self.runs.is_none() && self.error.is_none()) => {
                Err("The results are still loading")
            }
            None => Err(NONE),
        }
    }

    /// Why no run can start, or `None` when [`Self::can_run`].
    pub fn cannot_run(&self) -> Option<&'static str> {
        let Some(runs) = &self.runs else {
            return Some(match self.error {
                Some(_) => "Cannot read the e2e folder",
                None => "The results are still loading",
            });
        };
        if !runs.harness {
            Some("There is no e2e/ folder")
        } else if !runs.installed {
            Some("Run `npm ci` in e2e/ first")
        } else if self.running().is_some() {
            Some("A run is going on")
        } else {
            None
        }
    }

    /// The scope of "Rerun failed" now, or why it is disabled.
    pub fn rerun_now(&self) -> Result<Vec<String>, &'static str> {
        match self.cannot_run() {
            Some(why) => Err(why),
            None => self.rerun_or_why(),
        }
    }

    pub fn running(&self) -> Option<&E2eActive> {
        (self.runs.as_ref()?.active.as_ref()).filter(|active| active.ended.is_none())
    }

    pub fn can_run(&self) -> bool {
        self.cannot_run().is_none()
    }

    /// The target has another commit than the shown run, or was edited after it ended.
    pub fn code_changed(&self) -> bool {
        let (Some(runs), Some(run)) = (&self.runs, self.report()) else {
            return false;
        };
        let ended = run
            .row
            .started_at
            .saturating_add_unsigned(run.row.duration_ms);
        // Git may lengthen a short sha; an empty one matches any.
        let other = matches!((&runs.head, &run.row.sha),
            (Some(head), Some(sha)) if !head.starts_with(sha) && !sha.starts_with(head));
        other || self.edited_at.is_some_and(|at| at > ended)
    }
}

/// The code a run tested, one text per state: `web, e2e: main a1b2c3d dirty`. Repositories that
/// were at the same state share one, and a run of `e2e/` alone needs no name.
pub fn code_labels(row: &E2eRunRow) -> Vec<String> {
    let state = |branch: &Option<String>, sha: &Option<String>, dirty: bool| {
        let mut parts: Vec<&str> = [branch, sha].into_iter().flatten().map(|s| &**s).collect();
        if dirty {
            parts.push("dirty");
        }
        if parts.is_empty() {
            parts.push("not in git");
        }
        one_line(&parts.join(" ")).into_owned()
    };
    let own = state(&row.branch, &row.sha, row.dirty);
    if row.repos.is_empty() {
        return vec![own];
    }
    let mut groups: Vec<(String, String)> = vec![(own, "e2e".into())];
    for repo in &row.repos {
        let (state, name) = (
            state(&repo.branch, &repo.sha, repo.dirty),
            one_line(&repo.name),
        );
        match groups.iter_mut().find(|(known, _)| *known == state) {
            Some((_, names)) => {
                names.push_str(", ");
                names.push_str(&name);
            }
            None => groups.push((state, name.into_owned())),
        }
    }
    (groups.into_iter())
        .map(|(state, names)| format!("{names}: {state}"))
        .collect()
}

/// Why the expected lines of `case` have no mark on `viewport`; `None` when they have one.
pub fn marks_note(case: &E2eCase, viewport: &str) -> Option<String> {
    Some(match case.marks_viewport.as_deref() {
        Some(marked) if marked == viewport => return None,
        Some(marked) => format!("The line marks are for the {marked} viewport."),
        None if case.viewports.is_empty() => {
            "This case was not run, so its lines have no mark.".into()
        }
        None => "The report does not say which viewport its line marks are for.".into(),
    })
}

/// The media cache's name of a screenshot.
pub fn shot_key(run: &str, path: &str, task: Option<Ulid>) -> FileKey {
    FileKey::new(format!("{SHOT}{run}/{path}"), task)
}

/// The run and path of a [`shot_key`]; `None` for a file of the workspace.
pub fn shot_of(file: &FileKey) -> Option<(&str, &str)> {
    file.path.strip_prefix(SHOT)?.split_once('/')
}

/// The shot before or after `path`; `None` at the ends.
pub fn next_shot(shots: &[&E2eShot], path: &str, forward: bool) -> Option<String> {
    let at = shots.iter().position(|shot| shot.path == path)?;
    let to = if forward { at + 1 } else { at.checked_sub(1)? };
    shots.get(to).map(|shot| shot.path.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(run: &str, branch: &str) -> E2eRunRow {
        E2eRunRow {
            run: run.into(),
            branch: Some(branch.into()),
            sha: Some("aaaaaaa".into()),
            started_at: 1_000,
            duration_ms: 500,
            ..E2eRunRow::default()
        }
    }

    #[test]
    fn every_repository_of_a_run_is_named_once_per_state() {
        let mut row = row("r", "main");
        assert_eq!(code_labels(&row), ["main aaaaaaa"]);
        let repo = |name: &str, sha: Option<&str>, dirty| mkrew_protocol::E2eRepo {
            name: name.into(),
            branch: sha.map(|_| "main".into()),
            sha: sha.map(Into::into),
            dirty,
        };
        row.repos = vec![
            repo("be", Some("bbbbbbb"), true),
            repo("fe", Some("aaaaaaa"), false),
            repo("docs", None, false),
        ];
        assert_eq!(
            code_labels(&row),
            [
                "e2e, fe: main aaaaaaa",
                "be: main bbbbbbb dirty",
                "docs: not in git"
            ]
        );
    }

    fn runs(rows: Vec<E2eRunRow>) -> E2eRuns {
        E2eRuns {
            harness: true,
            installed: true,
            branch: Some("main".into()),
            head: Some("aaaaaaa".into()),
            runs: rows,
            ..E2eRuns::default()
        }
    }

    fn case(id: &str, result: &str) -> E2eCase {
        E2eCase {
            id: id.into(),
            title: format!("Title of {id}"),
            result: result.into(),
            ..E2eCase::default()
        }
    }

    fn load(pane: &mut E2ePane, rows: Vec<E2eRunRow>) -> Option<String> {
        let serial = pane.ask().unwrap();
        pane.runs_loaded(serial, Ok(runs(rows)))
    }

    fn shown(cases: Vec<E2eCase>) -> E2ePane {
        let mut pane = E2ePane::default();
        assert_eq!(
            load(&mut pane, vec![row("r1", "main")]).as_deref(),
            Some("r1")
        );
        pane.run_loaded(
            "r1",
            Ok(E2eRun {
                row: row("r1", "main"),
                cases,
                ..E2eRun::default()
            }),
        );
        pane
    }

    #[test]
    fn the_newest_run_opens_on_its_first_failure() {
        let pane = shown(vec![
            case("A-001", "PASS"),
            case("A-002", "FAIL"),
            case("A-003", "NOT RUN"),
        ]);
        let ids: Vec<&str> = pane.cases().iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["A-002", "A-003", "A-001"]);
        assert_eq!(pane.case().unwrap().id, "A-002");
        assert_eq!(
            (pane.failed(), pane.rerun_or_why().unwrap_or_default()),
            (2, vec!["A-002".to_owned(), "A-003".to_owned()])
        );
    }

    #[test]
    fn a_new_run_replaces_the_newest_one() {
        let mut pane = shown(vec![case("A-001", "PASS")]);
        let next = load(&mut pane, vec![row("r2", "main"), row("r1", "main")]);
        assert_eq!(next.as_deref(), Some("r2"));
        assert!(!pane.fresh);
    }

    #[test]
    fn a_picked_run_stays_when_a_new_one_arrives() {
        let mut pane = E2ePane::default();
        load(&mut pane, vec![row("r2", "main"), row("r1", "main")]);
        pane.pick_run("r1");
        pane.run_loaded("r1", Ok(E2eRun::default()));
        assert_eq!(
            load(
                &mut pane,
                vec![row("r3", "main"), row("r2", "main"), row("r1", "main")]
            ),
            None
        );
        assert_eq!((pane.run.as_deref(), pane.fresh), (Some("r1"), true));
        assert_eq!(pane.show_newest().as_deref(), Some("r3"));
        assert!(!pane.fresh);
        // A deleted run gives way to the newest.
        pane.pick_run("r1");
        assert_eq!(
            load(&mut pane, vec![row("r3", "main")]).as_deref(),
            Some("r3")
        );
    }

    #[test]
    fn an_answer_of_an_older_request_is_dropped() {
        let mut pane = shown(vec![case("A-001", "PASS")]);
        let old = pane.ask().unwrap();
        pane.drop_answers();
        let new = pane.ask().unwrap();
        assert_eq!(pane.runs_loaded(old, Ok(runs(vec![]))), None);
        assert_eq!(pane.rows().len(), 1);
        // A failure keeps what is shown and says why.
        pane.runs_loaded(new, Err("gone".into()));
        assert_eq!(
            (pane.rows().len(), pane.error.as_deref()),
            (1, Some("gone"))
        );
        // A report of a run that is no longer selected.
        pane.run_loaded("r0", Ok(E2eRun::default()));
        assert_eq!(pane.cases().len(), 1);
    }

    #[test]
    fn other_branches_show_on_request_or_without_a_branch() {
        let mut pane = E2ePane::default();
        load(&mut pane, vec![row("r2", "other"), row("r1", "main")]);
        assert_eq!(pane.rows().len(), 1);
        assert_eq!(pane.run.as_deref(), Some("r1"));
        pane.all_branches = true;
        assert_eq!(pane.rows().len(), 2);
        pane.all_branches = false;
        pane.runs.as_mut().unwrap().branch = None;
        assert_eq!(pane.rows().len(), 2);
    }

    #[test]
    fn filters_and_arrows_agree_on_the_list() {
        let mut pane = shown(vec![
            case("A-001", "PASS"),
            case("A-002", "FAIL"),
            case("B-001", "PASS"),
        ]);
        pane.step(1);
        assert_eq!(pane.case().unwrap().id, "A-001");
        pane.step(5);
        assert_eq!(pane.case().unwrap().id, "B-001");
        pane.filter.insert("a-0");
        assert_eq!(pane.cases().len(), 2);
        // The selected case is filtered out: an arrow starts at the top.
        pane.step(1);
        assert_eq!(pane.case().unwrap().id, "A-002");
        pane.failed_only = true;
        assert_eq!(pane.cases().len(), 1);
    }

    #[test]
    fn the_failed_viewport_shows_first() {
        let mut failed = case("A-001", "FAIL");
        failed.viewports = vec![
            ("390x844".into(), "FAIL".into()),
            ("1440x900".into(), "PASS".into()),
        ];
        failed.marks_viewport = Some("390x844".into());
        let shot = |viewport: &str, name: &str| E2eShot {
            viewport: viewport.into(),
            line: Some(1),
            path: format!("shots/A-001/{viewport}/{name}.png"),
        };
        failed.shots = vec![
            shot("1440x900", "01"),
            shot("390x844", "01"),
            shot("390x844", "02"),
        ];
        let mut pane = shown(vec![failed]);
        assert_eq!(pane.viewport(), Some("390x844"));
        let shots = pane.shots();
        assert_eq!(shots.len(), 2);
        let next = next_shot(&shots, "shots/A-001/390x844/01.png", true);
        assert_eq!(next.as_deref(), Some("shots/A-001/390x844/02.png"));
        assert_eq!(next_shot(&shots, "shots/A-001/390x844/01.png", false), None);
        pane.picked_viewport = Some("1440x900".into());
        assert_eq!(pane.shots().len(), 1);
    }

    #[test]
    fn changed_code_is_a_new_commit_or_a_later_edit() {
        let mut pane = shown(vec![]);
        assert!(!pane.code_changed());
        pane.edited_at = Some(1_400);
        assert!(!pane.code_changed(), "edited while it ran");
        pane.edited_at = Some(1_600);
        assert!(pane.code_changed());
        pane.edited_at = None;
        pane.runs.as_mut().unwrap().head = Some("bbbbbbb".into());
        assert!(pane.code_changed());
    }

    #[test]
    fn a_run_goes_on_until_it_ended() {
        let mut pane = shown(vec![]);
        assert!(pane.can_run());
        let mut active = E2eActive {
            session_id: ulid::Ulid::new(),
            scope: vec!["smoke".into()],
            started_at: 0,
            ended: None,
        };
        pane.runs.as_mut().unwrap().active = Some(active.clone());
        assert!(!pane.can_run());
        active.ended = Some(vec!["port busy".into()]);
        pane.runs.as_mut().unwrap().active = Some(active);
        assert!(pane.can_run());
        pane.runs.as_mut().unwrap().installed = false;
        assert!(!pane.can_run());
    }

    #[test]
    fn a_shot_key_is_no_file_of_the_workspace() {
        let key = shot_key("r1", "shots/A/v/01.png", None);
        assert_eq!(shot_of(&key), Some(("r1", "shots/A/v/01.png")));
        assert_eq!(shot_of(&FileKey::new("shots/A/v/01.png", None)), None);
    }

    fn report(cases: Vec<E2eCase>) -> Result<E2eRun, String> {
        Ok(E2eRun {
            cases,
            ..E2eRun::default()
        })
    }

    #[test]
    fn a_broken_row_shows_on_every_branch() {
        let broken = E2eRunRow {
            run: "r2".into(),
            problem: Some("Cannot read this report".into()),
            ..E2eRunRow::default()
        };
        let mut pane = E2ePane::default();
        load(&mut pane, vec![broken, row("r1", "main")]);
        assert_eq!(pane.rows().len(), 2);
    }

    #[test]
    fn a_failed_or_lost_report_loads_again() {
        let mut pane = E2ePane::default();
        let rows = || vec![row("r2", "main"), row("r1", "main")];
        load(&mut pane, rows());
        // Lost: no answer arrived.
        assert_eq!(load(&mut pane, rows()).as_deref(), Some("r2"));
        pane.run_loaded("r2", Err("gone".into()));
        assert_eq!(load(&mut pane, rows()).as_deref(), Some("r2"));
        // Pinned.
        pane.pick_run("r1");
        pane.run_loaded("r1", Err("gone".into()));
        assert_eq!(load(&mut pane, rows()).as_deref(), Some("r1"));
        pane.run_loaded("r1", report(vec![case("A-001", "PASS")]));
        assert_eq!(load(&mut pane, rows()), None);
        // A failed reload keeps the good report.
        pane.run_loaded("r1", Err("gone".into()));
        assert_eq!(pane.cases().len(), 1);
    }

    #[test]
    fn only_a_newer_run_is_new_results() {
        let mut pane = E2ePane::default();
        load(
            &mut pane,
            vec![row("r3", "main"), row("r2", "main"), row("r1", "main")],
        );
        pane.pick_run("r1");
        load(
            &mut pane,
            vec![row("r3", "main"), row("r2", "main"), row("r1", "main")],
        );
        assert!(!pane.fresh, "unchanged list");
        load(&mut pane, vec![row("r2", "main"), row("r1", "main")]);
        assert!(!pane.fresh, "newest deleted");
        load(
            &mut pane,
            vec![row("r4", "other"), row("r2", "main"), row("r1", "main")],
        );
        assert!(!pane.fresh, "hidden branch");
        load(&mut pane, vec![row("r5", "main"), row("r1", "main")]);
        assert!(pane.fresh);
        load(&mut pane, vec![row("r1", "main")]);
        assert!(!pane.fresh, "nothing newer is left");
    }

    #[test]
    fn the_selected_case_survives_reloads_and_passing_runs() {
        let mut pane = shown(vec![case("A-001", "PASS"), case("A-002", "FAIL")]);
        let selected = |pane: &E2ePane| pane.case().unwrap().id.clone();
        pane.pick_case("A-001");
        pane.picked_viewport = Some("390x844".into());
        pane.pick_run("r1");
        assert!(pane.report().is_some(), "shown already");
        assert_eq!(pane.picked_viewport.as_deref(), Some("390x844"));
        pane.run_loaded(
            "r1",
            report(vec![case("A-001", "PASS"), case("A-002", "FAIL")]),
        );
        assert_eq!(selected(&pane), "A-001");

        // Another run without failures; a failed load in between changes nothing.
        load(&mut pane, vec![row("r2", "main"), row("r1", "main")]);
        pane.run_loaded("r2", Err("gone".into()));
        pane.pick_run("r2");
        assert!(pane.report.is_none(), "a failed report loads again");
        pane.run_loaded(
            "r2",
            report(vec![case("A-002", "PASS"), case("A-001", "PASS")]),
        );
        assert_eq!(selected(&pane), "A-001");

        // With failures it stays only if it failed there too.
        load(&mut pane, vec![row("r3", "main")]);
        pane.run_loaded(
            "r3",
            report(vec![case("A-001", "PASS"), case("A-002", "FAIL")]),
        );
        assert_eq!(selected(&pane), "A-002");
        load(&mut pane, vec![row("r4", "main")]);
        pane.run_loaded(
            "r4",
            report(vec![case("A-001", "FAIL"), case("A-002", "FAIL")]),
        );
        assert_eq!(selected(&pane), "A-002");
    }

    #[test]
    fn the_newest_run_picked_while_one_runs_stays() {
        let mut pane = shown(vec![]);
        pane.runs.as_mut().unwrap().active = Some(E2eActive {
            session_id: ulid::Ulid::new(),
            scope: vec!["smoke".into()],
            started_at: 0,
            ended: None,
        });
        pane.pick_run("r1");
        assert_eq!(
            load(&mut pane, vec![row("r2", "main"), row("r1", "main")]),
            None
        );
        assert_eq!((pane.run.as_deref(), pane.fresh), (Some("r1"), true));
    }

    #[test]
    fn a_longer_short_sha_is_the_same_commit() {
        let mut pane = shown(vec![]);
        let mut changed = |head: &str, sha: &str| {
            pane.runs.as_mut().unwrap().head = Some(head.into());
            let mut run = E2eRun::default();
            run.row.sha = Some(sha.into());
            pane.report = Some(Ok(run));
            pane.code_changed()
        };
        assert!(!changed("aaaaaaab", "aaaaaaa"));
        assert!(!changed("aaaaaaa", "aaaaaaab"));
        assert!(!changed("", "aaaaaaa"));
        assert!(!changed("aaaaaaa", ""));
        assert!(changed("aaaaaaab", "aaaaaaac"));
    }

    #[test]
    fn all_branches_keeps_the_picked_run() {
        let mut pane = E2ePane::default();
        load(
            &mut pane,
            vec![row("r3", "other"), row("r2", "main"), row("r1", "main")],
        );
        pane.pick_run("r1");
        pane.run_loaded("r1", report(vec![]));
        assert_eq!(pane.set_all_branches(true), None);
        assert_eq!((pane.run.as_deref(), pane.fresh), (Some("r1"), false));
        assert_eq!(pane.set_all_branches(false), None);
        assert_eq!(pane.run.as_deref(), Some("r1"));
        // A picked run of another branch leaves with the filter.
        pane.set_all_branches(true);
        pane.pick_run("r3");
        assert_eq!(pane.set_all_branches(false).as_deref(), Some("r2"));
    }

    #[test]
    fn a_new_target_does_not_take_an_answer_of_the_old_one() {
        let mut old = E2ePane::default();
        let late = old.ask().unwrap();
        // A to B to A: two new models.
        let mut pane = old.retargeted().retargeted();
        pane.ask();
        assert_eq!(
            pane.runs_loaded(late, Ok(runs(vec![row("r1", "main")]))),
            None
        );
        assert!(pane.runs.is_none());
    }

    #[test]
    fn rerun_says_why_it_cannot() {
        let loading = Err("The results are still loading");
        let mut pane = E2ePane::default();
        assert_eq!(pane.rerun_or_why(), loading);
        load(&mut pane, vec![row("r1", "main")]);
        assert_eq!(pane.rerun_or_why(), loading);
        pane.run_loaded("r1", Err("broken".into()));
        assert_eq!(pane.rerun_or_why(), Err("Cannot rerun these cases"));
        load(&mut pane, Vec::new());
        assert_eq!(pane.rerun_or_why(), Err("No failed cases in this run"));
        assert_eq!(
            shown(vec![case("A-1", "PASS")]).rerun_or_why(),
            Err("No failed cases in this run")
        );
        assert_eq!(
            shown(vec![case("A-1", "FAIL")]).rerun_or_why(),
            Ok(vec!["A-1".to_owned()])
        );
    }

    #[test]
    fn a_disabled_run_button_says_why() {
        let mut pane = E2ePane::default();
        assert_eq!(pane.cannot_run(), Some("The results are still loading"));
        let serial = pane.ask().unwrap();
        pane.runs_loaded(serial, Err("gone".into()));
        assert_eq!(pane.cannot_run(), Some("Cannot read the e2e folder"));
        let mut pane = shown(vec![case("A-001", "PASS")]);
        assert_eq!(pane.cannot_run(), None);
        assert_eq!(pane.rerun_now(), Err("No failed cases in this run"));
        pane.runs.as_mut().unwrap().installed = false;
        assert_eq!(pane.rerun_now(), Err("Run `npm ci` in e2e/ first"));
        let runs = pane.runs.as_mut().unwrap();
        runs.installed = true;
        runs.active = Some(E2eActive {
            session_id: Ulid::nil(),
            scope: Vec::new(),
            started_at: 0,
            ended: None,
        });
        assert_eq!(pane.rerun_now(), Err("A run is going on"));
    }

    #[test]
    fn unmarked_lines_say_why() {
        let mut two = case("A-001", "FAIL");
        two.viewports = vec![
            ("desktop".into(), "FAIL".into()),
            ("mobile".into(), "PASS".into()),
        ];
        two.marks_viewport = Some("desktop".into());
        assert_eq!(marks_note(&two, "desktop"), None);
        assert_eq!(
            marks_note(&two, "mobile").as_deref(),
            Some("The line marks are for the desktop viewport.")
        );
        // Two failed viewports: the report does not say.
        two.marks_viewport = None;
        assert_eq!(
            marks_note(&two, "mobile").as_deref(),
            Some("The report does not say which viewport its line marks are for.")
        );
        assert_eq!(
            marks_note(&case("A-002", "MANUAL"), "").as_deref(),
            Some("This case was not run, so its lines have no mark.")
        );
    }

    #[test]
    fn the_filter_exists_with_the_list_and_keys_say_where_they_landed() {
        let mut pane = E2ePane::default();
        assert!(!pane.has_list());
        load(&mut pane, vec![row("r1", "main")]);
        assert!(!pane.has_list(), "the report is loading");
        pane.run_loaded("r1", Err("broken".into()));
        assert!(!pane.has_list());
        let mut pane = shown(vec![case("A-001", "PASS"), case("A-002", "FAIL")]);
        assert!(pane.has_list());
        assert_eq!(pane.case_order(), [1, 0]);
        assert_eq!(pane.step(1), Some(1));
        // A held ↓ on the last row changes nothing.
        assert_eq!(pane.step(1), None);
        assert_eq!(pane.case().unwrap().id, "A-001");
        pane.filter.insert("nothing");
        assert_eq!(pane.step(1), None);
    }

    /// r2 and r1, r1 picked and shown.
    fn on_an_older_run() -> E2ePane {
        let mut pane = E2ePane::default();
        load(&mut pane, vec![row("r2", "main"), row("r1", "main")]);
        pane.pick_run("r1");
        pane.run_loaded("r1", report(vec![case("A-001", "FAIL")]));
        pane
    }

    fn three() -> Vec<E2eRunRow> {
        vec![row("r3", "main"), row("r2", "main"), row("r1", "main")]
    }

    #[test]
    fn it_selects_the_run_it_started_from_an_older_one() {
        let mut pane = on_an_older_run();
        pane.started(pane.picks(), Ulid::new());
        // No newer run yet: it does not jump to the newest one that exists.
        load(&mut pane, vec![row("r2", "main"), row("r1", "main")]);
        assert_eq!(pane.run.as_deref(), Some("r1"));
        assert_eq!(load(&mut pane, three()).as_deref(), Some("r3"));
        assert!(!pane.fresh);
    }

    #[test]
    fn a_pick_meanwhile_keeps_the_picked_run() {
        // After the start answered, and between the click and its answer.
        for before_the_answer in [false, true] {
            let mut pane = on_an_older_run();
            let picks = pane.picks();
            if before_the_answer {
                pane.pick_run("r1");
                pane.started(picks, Ulid::new());
            } else {
                pane.started(picks, Ulid::new());
                pane.pick_run("r1");
            }
            assert_eq!(load(&mut pane, three()), None);
            assert_eq!((pane.run.as_deref(), pane.fresh), (Some("r1"), true));
        }
    }

    #[test]
    fn a_run_that_ends_without_a_report_changes_nothing() {
        let mut pane = on_an_older_run();
        let session_id = Ulid::new();
        pane.started(pane.picks(), session_id);
        let mut ended = runs(vec![row("r2", "main"), row("r1", "main")]);
        ended.active = Some(E2eActive {
            session_id,
            scope: vec!["smoke".into()],
            started_at: 0,
            ended: Some(Vec::new()),
        });
        let serial = pane.ask().unwrap();
        pane.runs_loaded(serial, Ok(ended));
        assert_eq!(pane.run.as_deref(), Some("r1"));
        // A later run, say from a terminal, is not the one this pane started.
        load(&mut pane, three());
        assert_eq!((pane.run.as_deref(), pane.fresh), (Some("r1"), true));
    }

    #[test]
    fn one_request_is_out_and_one_more_follows_it() {
        let mut pane = E2ePane::default();
        let first = pane.ask().unwrap();
        assert_eq!((pane.ask(), pane.ask()), (None, None));
        pane.runs_loaded(first, Ok(runs(vec![])));
        assert!(pane.take_again());
        assert!(!pane.take_again());
        let second = pane.ask().unwrap();
        pane.runs_loaded(second, Err("gone".into()));
        assert!(!pane.take_again(), "nothing came meanwhile");
        // A lost connection forgets what was out and waited for.
        let lost = pane.ask().unwrap();
        pane.ask();
        pane.drop_answers();
        assert!(!pane.take_again());
        assert!(pane.ask().is_some_and(|serial| serial != lost));
    }
}
