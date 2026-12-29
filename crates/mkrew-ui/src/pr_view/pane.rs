//! What one pull request pane shows, without drawing or asking: the shell sends the requests and
//! hands the answers in.

use std::collections::HashMap;
use std::rc::Rc;

use mkrew_protocol::files::ChangedFile;
use mkrew_protocol::{PrDetail, PrFiles, PrRef, PrReview, PrThread, RepoRef};
use ulid::Ulid;

use crate::docs::Shown;
use crate::markdown::{Block, BlockKind, Run};

/// The daemon's words for a `since` commit that is not an ancestor of the head
/// (`forge/diff.rs`); only the words tell this refusal from another one.
pub const REWRITTEN: &str = "The branch was rewritten since your last review.";

/// The key of the description among the parsed texts; comment ids are never empty.
pub const DESCRIPTION: &str = "";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    Overview,
    Files,
    Commits,
}

/// What the Files section compares.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Target {
    #[default]
    Whole,
    Since(String),
    Commit(String),
}

impl Target {
    /// Comments and viewed marks exist for the whole PR only.
    pub fn takes_comments(&self) -> bool {
        *self == Target::Whole
    }
}

/// Whether "Changes since my last review" is offered.
#[derive(Debug, PartialEq, Eq)]
pub enum Since {
    Hidden,
    /// The head of that review.
    Offer(String),
}

pub fn since(detail: &PrDetail) -> Since {
    match &detail.reviewed_head {
        Some(head) if *head != detail.summary.head => Since::Offer(head.clone()),
        _ => Since::Hidden,
    }
}

/// The comments that are on no line and the events of the host, oldest first.
pub fn conversation(detail: &PrDetail) -> Vec<&PrThread> {
    let mut general: Vec<&PrThread> = (detail.threads.iter())
        .filter(|t| t.anchor.is_none() && !t.comments.is_empty())
        .collect();
    general.sort_by_key(|t| t.comments[0].created_at);
    general
}

/// Where a link of a description or comment goes: web addresses as they are, a relative one
/// against the web address `page` of the pull request, every other scheme nowhere.
pub fn link(page: &str, dest: &str) -> Option<String> {
    fn scheme(url: &str) -> Option<&str> {
        let (scheme, _) = url.split_once(':')?;
        let named = !scheme.is_empty()
            && (scheme.chars()).all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c));
        named.then_some(scheme)
    }
    let web = |url: &str| {
        scheme(url)
            .is_some_and(|s| s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https"))
    };
    let dest = dest.trim();
    if web(dest) {
        return Some(dest.to_owned());
    }
    if dest.is_empty() || scheme(dest).is_some() || !web(page) {
        return None;
    }
    let (scheme, rest) = page.split_once("://")?;
    if let Some(other_host) = dest.strip_prefix("//") {
        return Some(format!("{scheme}://{other_host}"));
    }
    let page = page.split(['?', '#']).next().unwrap_or(page);
    if dest.starts_with('#') || dest.starts_with('?') {
        return Some(format!("{page}{dest}"));
    }
    let host = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    let origin = &page[..scheme.len() + "://".len() + host.len()];
    if dest.starts_with('/') {
        return Some(format!("{origin}{dest}"));
    }
    let folder = match page[origin.len()..].rfind('/') {
        Some(at) => &page[..=origin.len() + at],
        None => return Some(format!("{origin}/{dest}")),
    };
    Some(format!("{folder}{dest}"))
}

fn resolve(blocks: &mut [Block], page: &str) {
    let runs = |runs: &mut Vec<Run>| {
        for run in runs {
            if let Some(dest) = run.link.take() {
                run.link = link(page, &dest);
            }
        }
    };
    for block in blocks {
        match &mut block.kind {
            BlockKind::Heading { runs: text, .. } | BlockKind::Paragraph(text) => runs(text),
            BlockKind::List { items, .. } => {
                for item in items {
                    resolve(&mut item.blocks, page);
                }
            }
            BlockKind::Quote { blocks, .. } => resolve(blocks, page),
            BlockKind::Table { head, rows, .. } => {
                for row in std::iter::once(head).chain(rows) {
                    row.cells.iter_mut().for_each(runs);
                }
            }
            BlockKind::Code { .. }
            | BlockKind::Rule
            | BlockKind::Html(_)
            | BlockKind::FrontMatter(_) => {}
        }
    }
}

/// A description or comment as drawn. Slow: call it off the UI thread.
pub fn parse(page: &str, body: &str) -> Shown {
    let mut shown = Shown::from_text(body);
    resolve(&mut shown.blocks, page);
    shown
}

struct Text {
    body: String,
    shown: Option<Rc<Shown>>,
}

/// One pull request as one pane shows it.
pub struct PrPane {
    pub at: RepoRef,
    pub pr: PrRef,
    pub section: Section,
    target: Target,
    detail: Option<PrDetail>,
    detail_error: Option<String>,
    review: Option<PrReview>,
    files: Option<PrFiles>,
    files_error: Option<String>,
    /// The number of files of the whole PR, once they were read.
    file_count: Option<usize>,
    selected: Option<String>,
    /// Counts the reconnects: a `forge.pr` answer of an earlier one is dropped.
    epoch: u64,
    files_serial: u64,
    review_serial: u64,
    /// The head the files of the target were asked for.
    files_asked: Option<String>,
    /// The `since` commit is not in the branch any more.
    rewritten: bool,
    /// The thread to open once the detail has it.
    wanted: Option<String>,
    /// The thread to scroll to.
    reveal: Option<String>,
    texts: HashMap<String, Text>,
    shown: bool,
}

impl PrPane {
    pub fn new(pr: PrRef, at: RepoRef) -> PrPane {
        PrPane {
            at,
            pr,
            section: Section::Overview,
            target: Target::Whole,
            detail: None,
            detail_error: None,
            review: None,
            files: None,
            files_error: None,
            file_count: None,
            selected: None,
            epoch: 0,
            files_serial: 0,
            review_serial: 0,
            files_asked: None,
            rewritten: false,
            wanted: None,
            reveal: None,
            texts: HashMap::new(),
            shown: false,
        }
    }

    /// The pane is `shown` or not; returns whether it just came on screen, so it is loaded
    /// (spec §7).
    pub fn on_screen(&mut self, shown: bool) -> bool {
        !std::mem::replace(&mut self.shown, shown) && shown
    }

    /// Whether the files listed are of an older head. Those of one commit do not change.
    pub fn files_stale(&self) -> bool {
        !matches!(self.target, Target::Commit(_))
            && (self.files.as_ref().zip(self.detail.as_ref()))
                .is_some_and(|(files, detail)| files.head != detail.summary.head)
    }

    pub fn detail(&self) -> Option<&PrDetail> {
        self.detail.as_ref()
    }

    pub fn detail_error(&self) -> Option<&str> {
        self.detail_error.as_deref()
    }

    pub fn review(&self) -> Option<&PrReview> {
        self.review.as_ref()
    }

    pub fn target(&self) -> &Target {
        &self.target
    }

    pub fn files(&self) -> Option<&[ChangedFile]> {
        self.files.as_ref().map(|f| f.files.as_slice())
    }

    pub fn files_error(&self) -> Option<&str> {
        self.files_error.as_deref()
    }

    pub fn file_count(&self) -> Option<usize> {
        self.file_count
    }

    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    pub fn rewritten(&self) -> bool {
        self.rewritten
    }

    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// The connection is lost: what is shown stays, answers on their way are dropped and
    /// everything is asked again.
    pub fn reset(&mut self) {
        self.shown = false;
        self.epoch += 1;
        self.files_serial += 1;
        self.review_serial += 1;
        self.files_asked = None;
    }

    /// The answer of `forge.pr`; returns whether something drawn changed. A failure keeps what
    /// is shown, and a copy older than it is ignored.
    pub fn detail_loaded(&mut self, got: Result<PrDetail, String>) -> bool {
        let mut new = match got {
            Ok(new) => new,
            Err(error) => {
                if self.detail_error.as_ref() == Some(&error) {
                    return false;
                }
                self.detail_error = Some(error);
                return true;
            }
        };
        if (self.detail.as_ref()).is_some_and(|old| old.loaded_at > new.loaded_at) {
            return false;
        }
        let cleared = self.detail_error.take().is_some();
        if let Some(old) = &mut self.detail {
            // When it was loaded is not drawn.
            let loaded_at = std::mem::replace(&mut new.loaded_at, old.loaded_at);
            if *old == new {
                old.loaded_at = loaded_at;
                return cleared;
            }
            new.loaded_at = loaded_at;
            if old.reviewed_head != new.reviewed_head {
                self.rewritten = false;
            }
        }
        let gone = matches!(&self.target,
            Target::Commit(sha) if !new.commits.iter().any(|c| c.sha == *sha));
        self.detail = Some(new);
        if gone {
            self.show(Target::Whole);
        }
        self.apply_wanted();
        true
    }

    /// Compares `target` from now on; its files are not read yet.
    pub fn show(&mut self, target: Target) {
        if self.target == target {
            return;
        }
        self.target = target;
        self.files = None;
        self.files_error = None;
        self.files_asked = None;
        self.files_serial += 1;
    }

    /// Whether the files were not asked for this target at this head.
    pub fn files_due(&self) -> bool {
        (self.detail.as_ref()).is_some_and(|d| self.files_asked.as_ref() != Some(&d.summary.head))
    }

    /// Files that could not be read become due again.
    pub fn retry_files(&mut self) {
        if self.files_error.is_some() {
            self.files_asked = None;
        }
    }

    /// A `forge.files` request goes out; the serial of its answer.
    pub fn ask_files(&mut self) -> u64 {
        // A failure of before is not what happens now.
        self.files_error = None;
        self.files_asked = self.detail.as_ref().map(|d| d.summary.head.clone());
        self.files_serial += 1;
        self.files_serial
    }

    /// The answer of `forge.files`; returns whether something drawn changed.
    pub fn files_loaded(&mut self, serial: u64, got: Result<PrFiles, String>) -> bool {
        if serial != self.files_serial {
            return false;
        }
        match got {
            Ok(files) => {
                if self.target == Target::Whole {
                    self.file_count = Some(files.files.len());
                }
                let listed = |path: &String| files.files.iter().any(|f| f.path == *path);
                if !self.selected.as_ref().is_some_and(listed) {
                    self.selected = files.files.first().map(|f| f.path.clone());
                }
                let same = self.files.as_ref() == Some(&files);
                let cleared = self.files_error.take().is_some();
                self.files = Some(files);
                cleared || !same
            }
            Err(error) if error == REWRITTEN && matches!(self.target, Target::Since(_)) => {
                self.rewritten = true;
                self.show(Target::Whole);
                true
            }
            Err(error) => {
                let same = self.files_error.as_ref() == Some(&error);
                self.files_error = Some(error);
                !same
            }
        }
    }

    pub fn ask_review(&mut self) -> u64 {
        self.review_serial += 1;
        self.review_serial
    }

    /// The answer of `forge.review`; returns whether something drawn changed.
    pub fn review_loaded(&mut self, serial: u64, review: PrReview) -> bool {
        if serial != self.review_serial || self.review.as_ref() == Some(&review) {
            return false;
        }
        self.review = Some(review);
        true
    }

    pub fn select(&mut self, path: &str) {
        let listed = (self.files()).is_none_or(|files| files.iter().any(|f| f.path == path));
        if listed {
            self.selected = Some(path.to_owned());
        }
    }

    /// Shows thread `id`: Files and its file for one on a line, else the Overview.
    pub fn open_thread(&mut self, id: String) {
        self.wanted = Some(id);
        self.apply_wanted();
    }

    fn apply_wanted(&mut self) {
        let Some(id) = &self.wanted else {
            return;
        };
        let thread = (self.detail.as_ref()).and_then(|d| d.threads.iter().find(|t| t.id == *id));
        let Some(thread) = thread else {
            return;
        };
        match thread.anchor.as_ref().map(|a| a.new_path.clone()) {
            Some(path) => {
                self.section = Section::Files;
                self.show(Target::Whole);
                self.select(&path);
            }
            None => self.section = Section::Overview,
        }
        self.reveal = self.wanted.take();
    }

    /// The thread to scroll to, once.
    pub fn take_reveal(&mut self) -> Option<String> {
        self.reveal.take()
    }

    /// The texts of the detail that are not parsed as they are now, by comment id
    /// ([`DESCRIPTION`] for the description); each is returned once. Texts that are gone are
    /// forgotten.
    pub fn unparsed(&mut self) -> Vec<(String, String)> {
        let Some(detail) = &self.detail else {
            return Vec::new();
        };
        let mut old = std::mem::take(&mut self.texts);
        let comments = (conversation(detail).into_iter())
            .flat_map(|t| &t.comments)
            .filter(|c| !c.system)
            .map(|c| (c.id.as_str(), c.body.as_str()));
        let mut due = Vec::new();
        for (id, body) in
            std::iter::once((DESCRIPTION, detail.description.as_str())).chain(comments)
        {
            let mut text = old.remove(id).unwrap_or(Text {
                body: String::new(),
                shown: None,
            });
            if text.body != body {
                body.clone_into(&mut text.body);
                due.push((id.to_owned(), body.to_owned()));
            }
            self.texts.insert(id.to_owned(), text);
        }
        due
    }

    /// Returns whether `shown` is of the text as it still is.
    pub fn parsed(&mut self, id: &str, body: &str, shown: Shown) -> bool {
        match self.texts.get_mut(id) {
            Some(text) if text.body == body => {
                text.shown = Some(Rc::new(shown));
                true
            }
            _ => false,
        }
    }

    /// The parsed text of `id`; the one of the body before, while the new one is parsed.
    pub fn text(&self, id: &str) -> Option<&Rc<Shown>> {
        self.texts.get(id)?.shown.as_ref()
    }
}

/// Pull requests whose pane is on its way, so a second open makes no second one. The value is
/// the thread to show in it.
#[derive(Debug, Default)]
pub struct Opening(HashMap<(Ulid, PrRef), Option<String>>);

impl Opening {
    /// Whether a pane is to be made; `false` while one is on its way. The last thread asked for
    /// counts.
    pub fn begin(&mut self, project: Ulid, pr: &PrRef, thread: Option<String>) -> bool {
        let mut new = false;
        let wanted = self.0.entry((project, pr.clone())).or_insert_with(|| {
            new = true;
            None
        });
        if thread.is_some() {
            *wanted = thread;
        }
        new
    }

    /// The pane is there; returns the thread to show in it.
    pub fn arrived(&mut self, project: Ulid, pr: &PrRef) -> Option<String> {
        self.0.remove(&(project, pr.clone())).flatten()
    }

    /// A tab of `project` could not be made.
    pub fn failed(&mut self, project: Ulid) {
        self.0.retain(|(of, _), _| *of != project);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }
}

/// Which pull request the daemon was told the user looks at (`forge.viewing`): one for the
/// connection, from the active window.
#[derive(Debug, Default)]
pub struct Viewing {
    /// The window that has it, and the PR.
    sent: Option<(u64, PrRef)>,
}

impl Viewing {
    /// `window` is gone, which another window or app may not notice; what to send.
    pub fn closed(&mut self, window: u64) -> Option<Option<PrRef>> {
        (self.sent.take_if(|(owner, _)| *owner == window)).map(|_| None)
    }

    /// `window` has `pr` focused (`None`: another kind of pane) and is `active` or not; what to
    /// send, when that changed.
    pub fn update(
        &mut self,
        window: u64,
        active: bool,
        pr: Option<&PrRef>,
    ) -> Option<Option<PrRef>> {
        match pr.filter(|_| active) {
            Some(pr) => {
                let same = self.sent.as_ref().is_some_and(|(_, sent)| sent == pr);
                self.sent = Some((window, pr.clone()));
                (!same).then(|| Some(pr.clone()))
            }
            // An active window without one takes it back, and so does the window that had it.
            None => {
                let takes_back =
                    (self.sent.as_ref()).is_some_and(|(owner, _)| active || *owner == window);
                takes_back.then(|| {
                    self.sent = None;
                    None
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::files::{ChangeKind, ChangedFile};
    use mkrew_protocol::{
        CiState, PrAnchor, PrComment, PrCommit, PrDetail, PrFiles, PrLimits, PrRef, PrReview,
        PrState, PrSummary, PrThread, RepoRef,
    };
    use ulid::Ulid;

    use super::*;

    fn pr(number: u64) -> PrRef {
        PrRef {
            account_id: Ulid::from_parts(1, 2),
            path: "acme/shop".into(),
            number,
        }
    }

    fn files(paths: &[&str]) -> PrFiles {
        PrFiles {
            head: "h1".into(),
            files: (paths.iter())
                .map(|path| ChangedFile {
                    path: (*path).into(),
                    old_path: None,
                    kind: ChangeKind::Modified,
                    added: Some(1),
                    removed: Some(0),
                })
                .collect(),
            viewed: Vec::new(),
        }
    }

    fn detail(number: u64) -> PrDetail {
        PrDetail {
            summary: PrSummary {
                pr: pr(number),
                title: "Add retry".into(),
                author: Some("minh".into()),
                url: "https://git.example.com/acme/shop/-/merge_requests/12".into(),
                state: PrState::Open,
                draft: false,
                source_branch: "retry".into(),
                target_branch: "main".into(),
                head: "h1".into(),
                updated_at: 0,
                ci: CiState::Passed,
                open_threads: None,
                needs_me: false,
                mine: false,
            },
            description: String::new(),
            base_sha: "b1".into(),
            start_sha: "b1".into(),
            reviewers: Vec::new(),
            jobs: Vec::new(),
            commits: vec![PrCommit {
                sha: "c1".into(),
                title: "First".into(),
                author: "minh".into(),
                created_at: 0,
            }],
            threads: Vec::new(),
            limits: PrLimits::default(),
            loaded_at: 10,
            reviewed_head: None,
            checkout_task: None,
        }
    }

    fn loaded_pane() -> PrPane {
        let at = RepoRef {
            project_id: Ulid::from_parts(1, 1),
            repo: String::new(),
        };
        let mut pane = PrPane::new(pr(12), at);
        pane.detail_loaded(Ok(detail(12)));
        let serial = pane.ask_files();
        pane.files_loaded(serial, Ok(files(&["a.rs", "b.rs"])));
        pane
    }

    #[test]
    fn an_answer_for_another_target_is_dropped() {
        let at = RepoRef {
            project_id: Ulid::from_parts(1, 1),
            repo: String::new(),
        };
        let mut pane = PrPane::new(pr(12), at);
        let first = pane.ask_files();
        pane.show(Target::Commit("c1".into()));
        let second = pane.ask_files();
        assert!(!pane.files_loaded(first, Ok(files(&["a.rs"]))));
        assert!(pane.files_loaded(second, Ok(files(&["b.rs"]))));
        assert_eq!(pane.files().unwrap()[0].path, "b.rs");
    }

    #[test]
    fn a_reload_keeps_section_file_and_a_failed_one_keeps_the_data() {
        let mut pane = loaded_pane();
        pane.section = Section::Files;
        pane.select("b.rs");
        pane.detail_loaded(Err("git.example.com cannot be reached".into()));
        assert!(pane.detail().is_some());
        let serial = pane.ask_files();
        pane.files_loaded(serial, Ok(files(&["a.rs", "b.rs"])));
        assert_eq!(
            (pane.section, pane.selected()),
            (Section::Files, Some("b.rs"))
        );
        let serial = pane.ask_files();
        pane.files_loaded(serial, Ok(files(&["a.rs"])));
        assert_eq!(pane.selected(), Some("a.rs"));
    }

    #[test]
    fn changes_since_the_last_review_need_a_moved_head() {
        let mut detail = detail(12);
        assert_eq!(since(&detail), Since::Hidden);
        detail.reviewed_head = Some(detail.summary.head.clone());
        assert_eq!(since(&detail), Since::Hidden);
        detail.reviewed_head = Some("old".into());
        assert_eq!(since(&detail), Since::Offer("old".into()));
    }

    #[test]
    fn only_a_drawn_difference_redraws_and_an_older_answer_is_ignored() {
        let mut pane = loaded_pane();
        let mut same = detail(12);
        same.loaded_at = 20;
        assert!(!pane.detail_loaded(Ok(same)));
        let mut old = detail(12);
        old.loaded_at = 5;
        old.summary.title = "Stale".into();
        assert!(!pane.detail_loaded(Ok(old)));
        assert!(pane.detail_loaded(Err("offline".into())));
        assert!(!pane.detail_loaded(Err("offline".into())));
        let mut new = detail(12);
        new.loaded_at = 30;
        new.summary.title = "Add retries".into();
        assert!(pane.detail_loaded(Ok(new)));
    }

    #[test]
    fn a_new_head_asks_for_the_files_again() {
        let mut pane = loaded_pane();
        assert!(!pane.files_due());
        let mut moved = detail(12);
        moved.loaded_at = 20;
        moved.summary.head = "h2".into();
        pane.detail_loaded(Ok(moved));
        assert!(pane.files_due());
        // The old ones stay on screen meanwhile.
        assert!(pane.files().is_some());
        pane.ask_files();
        assert!(!pane.files_due());
    }

    #[test]
    fn a_commit_that_left_the_pull_request_is_not_shown_any_more() {
        let mut pane = loaded_pane();
        pane.show(Target::Commit("c1".into()));
        let mut rewritten = detail(12);
        rewritten.loaded_at = 20;
        rewritten.commits[0].sha = "c2".into();
        pane.detail_loaded(Ok(rewritten));
        assert_eq!(*pane.target(), Target::Whole);
    }

    #[test]
    fn a_rewritten_branch_disables_changes_since_the_last_review() {
        let mut pane = loaded_pane();
        pane.show(Target::Since("old".into()));
        let serial = pane.ask_files();
        pane.files_loaded(serial, Err(REWRITTEN.into()));
        assert!(pane.rewritten());
        assert_eq!(*pane.target(), Target::Whole);
        assert_eq!(pane.files_error(), None);
    }

    #[test]
    fn a_thread_on_a_line_opens_its_file_and_a_general_one_the_overview() {
        let thread = |id: &str, path: Option<&str>| PrThread {
            id: id.into(),
            anchor: path.map(|path| PrAnchor {
                old_path: path.into(),
                new_path: path.into(),
                start: mkrew_protocol::LineRef {
                    old: None,
                    new: Some(1),
                },
                end: mkrew_protocol::LineRef {
                    old: None,
                    new: Some(1),
                },
                start_at: None,
                end_at: None,
            }),
            outdated: false,
            resolvable: true,
            resolved: false,
            comments: vec![PrComment {
                id: format!("{id}-1"),
                author: Some("lan".into()),
                body: "Why?".into(),
                created_at: 0,
                mine: false,
                system: false,
            }],
        };
        let mut pane = loaded_pane();
        // Asked before the detail has it: applied when it arrives.
        pane.open_thread("t1".into());
        let mut with = detail(12);
        with.loaded_at = 20;
        with.threads = vec![thread("t1", Some("b.rs")), thread("t2", None)];
        pane.detail_loaded(Ok(with));
        assert_eq!(
            (pane.section, pane.selected()),
            (Section::Files, Some("b.rs"))
        );
        pane.open_thread("t2".into());
        assert_eq!(pane.section, Section::Overview);
        assert_eq!(pane.take_reveal().as_deref(), Some("t2"));
        assert_eq!(pane.take_reveal(), None);
    }

    #[test]
    fn links_of_a_description_resolve_on_the_web_only() {
        let page = "https://git.example.com/acme/shop/-/merge_requests/12";
        let to = |dest: &str| link(page, dest);
        assert_eq!(
            to("https://docs.example.com/a").as_deref(),
            Some("https://docs.example.com/a")
        );
        assert_eq!(
            to("/acme/shop/-/issues/3").as_deref(),
            Some("https://git.example.com/acme/shop/-/issues/3")
        );
        assert_eq!(
            to("13").as_deref(),
            Some("https://git.example.com/acme/shop/-/merge_requests/13")
        );
        assert_eq!(
            to("#note_4").as_deref(),
            Some("https://git.example.com/acme/shop/-/merge_requests/12#note_4")
        );
        for dest in [
            "javascript:alert(1)",
            "file:///etc/passwd",
            "mailto:a@b",
            "",
        ] {
            assert_eq!(to(dest), None, "{dest}");
        }
        assert_eq!(link("ssh://git.example.com/a", "b"), None);
    }

    #[test]
    fn a_text_is_parsed_once_per_body_and_its_links_resolved_or_dropped() {
        let mut pane = loaded_pane();
        let mut with = detail(12);
        with.loaded_at = 20;
        with.description = "- [run](javascript:x) [doc](13)".into();
        pane.detail_loaded(Ok(with.clone()));
        let due = pane.unparsed();
        assert_eq!(due.len(), 1);
        assert!(pane.unparsed().is_empty());
        let (id, body) = &due[0];
        let shown = parse(&with.summary.url, body);
        let mut links = Vec::new();
        crate::markdown::walk(&shown.blocks, &mut |block| {
            if let BlockKind::Paragraph(runs) = &block.kind {
                links.extend(runs.iter().filter_map(|r| r.link.clone()));
            }
        });
        assert_eq!(
            links,
            ["https://git.example.com/acme/shop/-/merge_requests/13"]
        );
        assert!(!pane.parsed(id, "another body", parse("", "another body")));
        assert!(pane.parsed(id, body, shown));
        assert!(pane.text(DESCRIPTION).is_some());
    }

    #[test]
    fn a_failed_reload_after_a_push_keeps_the_old_list_and_says_it_is_old() {
        let mut pane = loaded_pane();
        assert!(!pane.files_stale());
        let mut moved = detail(12);
        moved.loaded_at = 20;
        moved.summary.head = "h2".into();
        pane.detail_loaded(Ok(moved));
        let serial = pane.ask_files();
        assert!(pane.files_loaded(serial, Err("cannot fetch".into())));
        assert_eq!(pane.files().unwrap().len(), 2);
        assert_eq!(pane.files_error(), Some("cannot fetch"));
        assert!(pane.files_stale());
        // Asked again: no error while it runs.
        let serial = pane.ask_files();
        assert_eq!(pane.files_error(), None);
        let mut new = files(&["a.rs"]);
        new.head = "h2".into();
        assert!(pane.files_loaded(serial, Ok(new)));
        assert!(!pane.files_stale());
        // The files of one commit are the same at every head.
        pane.show(Target::Commit("c1".into()));
        let serial = pane.ask_files();
        pane.files_loaded(serial, Ok(files(&["a.rs"])));
        assert!(!pane.files_stale());
    }

    #[test]
    fn answers_of_an_earlier_connection_are_dropped() {
        let mut pane = loaded_pane();
        let epoch = pane.epoch();
        let files_serial = pane.ask_files();
        let review_serial = pane.ask_review();
        pane.reset();
        // What the shell compares a `forge.pr` answer with.
        assert_ne!(pane.epoch(), epoch);
        assert!(!pane.files_loaded(files_serial, Ok(files(&["late.rs"]))));
        assert!(!pane.review_loaded(
            review_serial,
            PrReview {
                pr: pr(12),
                summary: "late".into(),
                verdict: Default::default(),
                state: Default::default(),
                message: None,
                drafts: Vec::new(),
                other_drafts: None,
            }
        ));
        assert_eq!(pane.files().unwrap()[0].path, "a.rs");
        assert!(pane.review().is_none());
        assert!(pane.files_due());
    }

    #[test]
    fn a_pane_loads_each_time_it_comes_on_screen() {
        let mut pane = loaded_pane();
        assert!(pane.on_screen(true));
        assert!(!pane.on_screen(true));
        assert!(!pane.on_screen(false));
        assert!(pane.on_screen(true));
        pane.reset();
        assert!(pane.on_screen(true));
    }

    #[test]
    fn a_pr_is_opened_once_until_its_leaf_is_there_or_failed() {
        let (a, b) = (Ulid::from_parts(1, 1), Ulid::from_parts(1, 2));
        let mut opening = Opening::default();
        assert!(opening.begin(a, &pr(12), None));
        assert!(!opening.begin(a, &pr(12), Some("t1".into())));
        assert!(!opening.begin(a, &pr(12), None));
        assert!(opening.begin(b, &pr(12), None));
        assert!(opening.begin(a, &pr(13), None));
        assert_eq!(opening.arrived(a, &pr(12)).as_deref(), Some("t1"));
        assert!(opening.begin(a, &pr(12), None));
        opening.failed(a);
        assert!(opening.begin(a, &pr(13), None));
        assert!(!opening.begin(b, &pr(12), None));
        opening.clear();
        assert!(opening.begin(b, &pr(12), None));
    }

    #[test]
    fn closing_the_window_that_has_the_focused_pr_takes_it_back() {
        let mut viewing = Viewing::default();
        viewing.update(1, true, Some(&pr(12)));
        assert_eq!(viewing.closed(2), None);
        assert_eq!(viewing.closed(1), Some(None));
        assert_eq!(viewing.closed(1), None);
        assert_eq!(viewing.update(2, true, Some(&pr(12))), Some(Some(pr(12))));
    }

    #[test]
    fn the_focused_pr_is_told_once_and_taken_back_when_its_window_loses_focus() {
        let mut viewing = Viewing::default();
        assert_eq!(viewing.update(1, true, None), None);
        assert_eq!(viewing.update(1, true, Some(&pr(12))), Some(Some(pr(12))));
        assert_eq!(viewing.update(1, true, Some(&pr(12))), None);
        // Another window that is not active says nothing.
        assert_eq!(viewing.update(2, false, Some(&pr(13))), None);
        assert_eq!(viewing.update(1, false, Some(&pr(12))), Some(None));
        assert_eq!(viewing.update(2, true, Some(&pr(13))), Some(Some(pr(13))));
    }
}
