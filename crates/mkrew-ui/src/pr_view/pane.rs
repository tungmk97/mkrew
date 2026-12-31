//! What one pull request pane shows, without drawing or asking: the shell sends the requests and
//! hands the answers in.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use mkrew_core::forge::quote_of;
use mkrew_core::settings::DiffMode;
use mkrew_protocol::files::{ChangedFile, Commit};
use mkrew_protocol::{
    LineRef, PrAnchor, PrCommit, PrDetail, PrDraft, PrFiles, PrRef, PrReview, PrThread, RepoRef,
    SendState, Task,
};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use ulid::Ulid;

use crate::docs::Shown;
use crate::git_view;
use crate::markdown::{Block, BlockKind, Run};
use crate::pr_view::reply::answer_lost;
use crate::pr_view::rows::{self, Pick, Row};
use crate::theme::space;

/// The daemon's words for a `since` commit that is not an ancestor of the head
/// (`forge/diff.rs`); only the words tell this refusal from another one.
pub const REWRITTEN: &str = "The branch was rewritten since your last review.";

/// The daemon's words when the head asked for is not the head any more (`ForgeError::HeadMoved`).
pub const HEAD_MOVED: &str = "the pull request has new commits";

/// Why nothing can be picked on the diff of one commit or of the changes since a review.
pub const NOT_ALL_CHANGES: &str = "Show all changes to comment.";

/// Said instead of a resolve or reopen whose thread was off screen.
pub const THREAD_SHOWN_FIRST: &str = "Going to the thread. Run the command again once you see it.";

/// Why the drafts cannot be changed while the review is on its way (the daemon's words).
pub const LOCKED: &str = "This review is being sent; wait until Mkrew has checked what arrived.";

/// What the Checkout button of a pull request is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckoutButton {
    Checkout,
    Running,
    /// The task of an earlier checkout still has its worktree. `project` is the task's own:
    /// an earlier checkout may have been made from another workspace on the repository.
    Open {
        task: Ulid,
        project: Ulid,
    },
}

/// `task` is what `forge.pr` names: it may be gone since, or without its worktree. `tasks`
/// are those of every workspace.
pub fn checkout_button(running: bool, task: Option<Ulid>, tasks: &[Task]) -> CheckoutButton {
    if running {
        return CheckoutButton::Running;
    }
    let found = task.and_then(|id| tasks.iter().find(|task| task.id == id));
    match found.filter(|task| task.worktree_path.is_some()) {
        Some(task) => CheckoutButton::Open {
            task: task.id,
            project: task.project_id,
        },
        None => CheckoutButton::Checkout,
    }
}

/// What "Open worktree" says when the worktree is in another workspace than the pane's.
pub fn opens_in<'a>(
    task_project: Ulid,
    pane_project: Ulid,
    mut names: impl Iterator<Item = (Ulid, &'a str)>,
) -> Option<String> {
    (task_project != pane_project).then(|| {
        let name = names.find(|(id, _)| *id == task_project);
        format!("Opens in {}.", name.map_or("another workspace", |n| n.1))
    })
}

/// What a checkout says when the daemon's answer to it did not arrive.
pub const CHECKOUT_UNKNOWN: &str = "The connection to the daemon was lost. Mkrew does not know \
                                    whether the checkout was made; it looks again once the \
                                    daemon is back.";

/// What a failed checkout says.
pub fn checkout_failed(error: String) -> String {
    if answer_lost(&error) {
        CHECKOUT_UNKNOWN.to_owned()
    } else {
        error
    }
}

/// The notice to draw: a worktree that is there settles whether a checkout was made.
pub fn notice_shown(notice: Option<&str>, checkout: CheckoutButton) -> Option<&str> {
    let settled = matches!(checkout, CheckoutButton::Open { .. });
    notice.filter(|text| !(settled && *text == CHECKOUT_UNKNOWN))
}

/// Whether the worktree with the history `log`, asked for at most `limit` commits, lacks
/// `head`, the head of the pull request with the `commits`. Commits of the user on top of the
/// head are not "older". An empty log says nothing. A full one without the head says "older"
/// only when it reaches an earlier commit of the pull request: the head descends from those,
/// so it would have been listed first.
pub fn older_checkout(head: &str, log: &[Commit], limit: u32, commits: &[PrCommit]) -> bool {
    let holds = |sha: &str| log.iter().any(|commit| commit.hash == sha);
    !log.is_empty()
        && !holds(head)
        && (log.len() < limit as usize || commits.iter().any(|commit| holds(&commit.sha)))
}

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

pub const NO_THREAD: &str = "No thread is picked. Go to one with ] or [ in Files.";
pub const NOT_RESOLVABLE: &str = "This comment cannot be resolved.";
pub const RESOLVED: &str = "This thread is resolved already.";
pub const NOT_RESOLVED: &str = "This thread is not resolved.";

pub const RESOLVING: &str = "The thread is being changed already.";

/// What an answer of `forge.files` is by now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Current,
    /// Another request for the files went out since.
    Overtaken,
    /// Its connection is gone.
    Lost,
}

/// Why the command Resolve (`resolve`) or Reopen cannot act on `thread`; `running`: a change of
/// it is on its way.
pub fn resolve_refused(
    thread: Option<&PrThread>,
    resolve: bool,
    running: bool,
) -> Option<&'static str> {
    let Some(thread) = thread else {
        return Some(NO_THREAD);
    };
    if !thread.resolvable {
        return Some(NOT_RESOLVABLE);
    }
    if running {
        return Some(RESOLVING);
    }
    (thread.resolved == resolve).then_some(if resolve { RESOLVED } else { NOT_RESOLVED })
}

/// The first line of a comment as plain text, for the line of a folded thread.
pub fn first_line(blocks: &[Block]) -> Option<String> {
    let line = |text: &str| {
        (text.lines().map(str::trim))
            .find(|line| !line.is_empty())
            .map(str::to_owned)
    };
    let runs = |runs: &[Run]| line(&runs.iter().map(|r| r.text.as_str()).collect::<String>());
    blocks.iter().find_map(|block| match &block.kind {
        BlockKind::Heading { runs: text, .. } | BlockKind::Paragraph(text) => runs(text),
        BlockKind::List { items, .. } => items.iter().find_map(|item| first_line(&item.blocks)),
        BlockKind::Quote { blocks, .. } => first_line(blocks),
        BlockKind::Table { head, .. } => head.cells.iter().find_map(|cell| runs(cell)),
        BlockKind::Code { text, .. } | BlockKind::Html(text) | BlockKind::FrontMatter(text) => {
            line(text)
        }
        BlockKind::Rule => None,
    })
}

/// An image without a text makes no run and would not show at all: here it is called "image",
/// which is then the link to it.
fn name_images(body: &str) -> Cow<'_, str> {
    if !body.contains("![") {
        return Cow::Borrowed(body);
    }
    let mut empty = Vec::new();
    let mut open = None;
    for (event, range) in Parser::new(body).into_offset_iter() {
        match event {
            Event::Start(Tag::Image { .. }) => open = Some(range.start),
            // After the `![`.
            Event::End(TagEnd::Image) => empty.extend(open.take().map(|start| start + 2)),
            _ => open = None,
        }
    }
    let mut named = body.to_owned();
    for at in empty.into_iter().rev() {
        named.insert_str(at, "image");
    }
    Cow::Owned(named)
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

/// One item of the Overview's list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverviewItem {
    Description,
    Reviewers,
    /// One check, so a long list of them scrolls check by check.
    Job(usize),
    /// "Conversation", and whether nothing follows under it.
    Heading {
        empty: bool,
    },
    Thread(String),
    /// A typed reply whose thread is gone.
    Gone(String),
    DraftsHeading,
    Draft(Ulid),
}

/// The items of the Overview from top to bottom; `threads` are those of the conversation and
/// then the orphans.
pub fn overview_blocks<'a>(
    reviewers: bool,
    jobs: usize,
    threads: impl IntoIterator<Item = &'a str>,
    gone: impl IntoIterator<Item = &'a str>,
    drafts: impl IntoIterator<Item = Ulid>,
) -> Vec<OverviewItem> {
    let mut blocks = vec![OverviewItem::Description];
    blocks.extend(reviewers.then_some(OverviewItem::Reviewers));
    blocks.extend((0..jobs).map(OverviewItem::Job));
    let heading = blocks.len();
    blocks.push(OverviewItem::Heading { empty: false });
    blocks.extend((threads.into_iter()).map(|thread| OverviewItem::Thread(thread.to_owned())));
    blocks.extend((gone.into_iter()).map(|thread| OverviewItem::Gone(thread.to_owned())));
    let empty = blocks.len() == heading + 1;
    blocks[heading] = OverviewItem::Heading { empty };
    let mut drafts = drafts.into_iter().peekable();
    if drafts.peek().is_some() {
        blocks.push(OverviewItem::DraftsHeading);
        blocks.extend(drafts.map(OverviewItem::Draft));
    }
    blocks
}

/// The item of an Overview of `len` items that Tab from outside the list enters at.
pub fn walk_start(back: bool, len: usize) -> Option<usize> {
    match back {
        true => len.checked_sub(1),
        false => (len > 0).then_some(0),
    }
}

/// How far into an item taller than the view to scroll, to show a control at its top or, as
/// the buttons of a card are, at its bottom.
pub fn tall_offset(item: f32, view: f32, top: bool) -> f32 {
    if top { 0.0 } else { (item - view).max(0.0) }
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
    let mut shown = Shown::from_text(&name_images(body));
    resolve(&mut shown.blocks, page);
    shown
}

/// One row of the file tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeRow {
    /// A folder; `name` joins the folders that hold nothing but the next one.
    Folder {
        path: String,
        name: String,
        depth: usize,
        open: bool,
    },
    /// The file `index` of the list.
    File {
        index: usize,
        name: String,
        depth: usize,
    },
}

impl TreeRow {
    /// What the row says, and how deep it is.
    pub fn label(&self) -> (String, usize) {
        match self {
            TreeRow::Folder { name, depth, .. } | TreeRow::File { name, depth, .. } => {
                (name.clone(), *depth)
            }
        }
    }
}

#[derive(Default)]
struct Folder<'a> {
    folders: BTreeMap<&'a str, Folder<'a>>,
    files: BTreeMap<&'a str, usize>,
}

impl Folder<'_> {
    fn rows(&self, at: &str, depth: usize, closed: &HashSet<String>, rows: &mut Vec<TreeRow>) {
        for (name, mut folder) in &self.folders {
            let mut name = (*name).to_owned();
            while folder.files.is_empty() && folder.folders.len() == 1 {
                for (next, inner) in &folder.folders {
                    name.push('/');
                    name.push_str(next);
                    folder = inner;
                }
            }
            let path = format!("{at}{name}");
            let open = !closed.contains(&path);
            let inside = open.then(|| format!("{path}/"));
            rows.push(TreeRow::Folder {
                path,
                name,
                depth,
                open,
            });
            if let Some(inside) = inside {
                folder.rows(&inside, depth + 1, closed, rows);
            }
        }
        rows.extend(self.files.iter().map(|(name, &index)| TreeRow::File {
            index,
            name: (*name).to_owned(),
            depth,
        }));
    }
}

/// The changed files as a tree: folders first, each level by name. `closed` holds the paths of
/// the folders that hide what is in them.
pub fn tree(files: &[ChangedFile], closed: &HashSet<String>) -> Vec<TreeRow> {
    let mut root = Folder::default();
    for (index, file) in files.iter().enumerate() {
        let mut folder = &mut root;
        let mut rest = file.path.as_str();
        while let Some((name, inside)) = rest.split_once('/') {
            folder = folder.folders.entry(name).or_default();
            rest = inside;
        }
        folder.files.insert(rest, index);
    }
    let mut rows = Vec::new();
    root.rows("", 0, closed, &mut rows);
    rows
}

/// Viewed marks on their way: one request per file at a time, because the daemon may finish two
/// quick ones in the wrong order. Only the last wish is sent after the running one.
#[derive(Debug, Default)]
pub struct ViewedQueue(HashMap<String, (bool, bool)>);

impl ViewedQueue {
    /// The user wants `path` marked or not; what to send now.
    pub fn toggle(&mut self, path: &str, on: bool) -> Option<(String, bool)> {
        if let Some((_, wanted)) = self.0.get_mut(path) {
            *wanted = on;
            return None;
        }
        self.0.insert(path.to_owned(), (on, on));
        Some((path.to_owned(), on))
    }

    /// What the box of `path` shows, when the daemon last said `known`.
    pub fn shown(&self, path: &str, known: bool) -> bool {
        self.0.get(path).map_or(known, |(_, wanted)| *wanted)
    }

    /// What the running request of `path` asks for.
    fn sent(&self, path: &str) -> Option<bool> {
        self.0.get(path).map(|(sent, _)| *sent)
    }

    /// The running request of `path` ended; what to send next. A refusal drops every wish.
    pub fn answered(&mut self, path: &str, got: Result<(), ()>) -> Option<(String, bool)> {
        let (sent, wanted) = self.0.get_mut(path)?;
        if got.is_ok() && sent != wanted {
            *sent = *wanted;
            return Some((path.to_owned(), *wanted));
        }
        self.0.remove(path);
        None
    }
}

/// A key of the menu of files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeKey {
    Up,
    Down,
    Left,
    Right,
}

/// Opens the folders over `path`; returns whether one was closed.
fn open_to(closed: &mut HashSet<String>, path: &str) -> bool {
    let before = closed.len();
    closed.retain(|folder| {
        !(path.strip_prefix(folder.as_str())).is_some_and(|rest| rest.starts_with('/'))
    });
    closed.len() != before
}

/// The diffs a pane keeps.
pub const DIFFS_KEPT: usize = 8;

/// What a diff answer is for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffKey {
    pub target: Target,
    pub head: String,
    pub path: String,
}

/// The diff of the selected file.
pub enum DiffState<'a> {
    Shown(&'a Rc<git_view::Shown>),
    Failed(&'a str),
    /// Not there yet.
    Waiting,
}

/// Where `n` or `p` went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Stay,
    /// To another hunk of the shown diff.
    Hunk,
    /// To another file; [`PrPane::settle_hunk`] finds the hunk once its diff is there.
    File,
}

/// Where `]` or `[` went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Jump {
    Stay,
    /// To a card of the shown diff.
    Row(Row),
    /// To another file; [`PrPane::settle_thread`] finds the card once its diff is there.
    File,
}

/// The card a pane is on its way to.
enum Goal {
    Thread(String),
    /// The first (`true`) or last open thread of the file.
    End(bool),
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
    /// The rows of the file tree, and the files in the order of the tree with all folders open.
    tree: Vec<TreeRow>,
    order: Vec<usize>,
    closed: HashSet<String>,
    /// The selected file is viewed and its diff was opened all the same.
    unfolded: bool,
    viewed_queue: ViewedQueue,
    /// The paths the daemon has marked, and the head of the marks on their way.
    marks: HashSet<String>,
    viewed_head: String,
    /// The daemon refused the head of the list: it is old until the list is read again.
    moved: bool,
    /// The last [`DIFFS_KEPT`] diffs, the one used last at the end.
    diffs: Vec<(DiffKey, Rc<git_view::Shown>)>,
    diff_asked: Option<DiffKey>,
    diff_error: Option<(DiffKey, String)>,
    /// The current hunk of the shown diff.
    hunk: Option<usize>,
    /// `n` (`true`) or `p` went to a file whose diff is not there yet.
    pending_hunk: Option<bool>,
    /// Counts the reconnects: a `forge.pr` answer of an earlier one is dropped.
    epoch: u64,
    files_serial: u64,
    review_serial: u64,
    /// Counts the `forge.pr` requests; `detail_heard` is the last one whose answer is shown.
    detail_serial: u64,
    detail_heard: u64,
    /// The head the files of the target were asked for.
    files_asked: Option<String>,
    /// The `since` commit is not in the branch any more.
    rewritten: bool,
    /// The thread to open once the detail has it.
    wanted: Option<String>,
    /// The thread to scroll to in the Overview.
    reveal: Option<String>,
    at_thread: Option<String>,
    goal: Option<Goal>,
    /// The resolved threads the user opened.
    opened: HashSet<String>,
    /// The ones the user folded: a kept reply does not open them.
    folded: HashSet<String>,
    /// The head and the files of the whole PR as they were listed last.
    whole: Option<(String, Vec<ChangedFile>)>,
    /// The drafts of the pull request without their texts: what places their cards.
    drafts: Vec<PrDraft>,
    /// What the cards of the drafts showed: their hash, and whether the review was locked.
    drafts_drawn: (u64, bool),
    /// A submit of this window runs: the drafts cannot be changed meanwhile.
    pub submitting: bool,
    /// The lines picked in the shown diff.
    pick: Option<Pick>,
    /// The end of the pick the arrows move is its first line.
    pick_head_first: bool,
    /// The outdated draft the next click on a line puts there.
    pub placing: Option<Ulid>,
    revision: u64,
    texts: HashMap<String, Text>,
    shown: bool,
}

/// A number no pane had before: an answer asked for by an earlier pane of the same leaf
/// ("Open again"), or before a reconnect, is told apart from one of this pane.
fn next_epoch() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed)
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
            tree: Vec::new(),
            order: Vec::new(),
            closed: HashSet::new(),
            unfolded: false,
            viewed_queue: ViewedQueue::default(),
            marks: HashSet::new(),
            viewed_head: String::new(),
            moved: false,
            diffs: Vec::new(),
            diff_asked: None,
            diff_error: None,
            hunk: None,
            pending_hunk: None,
            epoch: next_epoch(),
            files_serial: 0,
            review_serial: 0,
            detail_serial: 0,
            detail_heard: 0,
            files_asked: None,
            rewritten: false,
            wanted: None,
            reveal: None,
            at_thread: None,
            goal: None,
            opened: HashSet::new(),
            folded: HashSet::new(),
            whole: None,
            drafts: Vec::new(),
            drafts_drawn: (0, false),
            submitting: false,
            pick: None,
            pick_head_first: false,
            placing: None,
            revision: 0,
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
        self.moved
            || !matches!(self.target, Target::Commit(_))
                && (self.files.as_ref().zip(self.detail.as_ref()))
                    .is_some_and(|(files, detail)| files.head != detail.summary.head)
    }

    /// The daemon refused `head` as old: the pull request and its files are read again.
    pub fn head_moved(&mut self, head: &str) {
        if (self.files.as_ref()).is_none_or(|files| files.head == head) {
            self.moved = true;
            self.files_asked = None;
        }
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
        self.epoch = next_epoch();
        self.files_serial += 1;
        self.review_serial += 1;
        self.files_asked = None;
        self.viewed_queue = ViewedQueue::default();
        self.diff_asked = None;
        self.diff_error = None;
        // A running submit is over with its connection.
        self.submitting = false;
    }

    /// A `forge.pr` request goes out; the serial of its answer.
    pub fn ask_detail(&mut self) -> u64 {
        self.detail_serial += 1;
        self.detail_serial
    }

    /// The answer to the request `serial`; returns whether something drawn changed. One to a
    /// request older than the one shown is dropped. The order is that of the requests, not of
    /// `loaded_at`, which follows a clock that can be set back.
    pub fn detail_answered(&mut self, serial: u64, got: Result<PrDetail, String>) -> bool {
        if serial < self.detail_heard {
            return false;
        }
        if got.is_ok() {
            self.detail_heard = serial;
        }
        self.detail_loaded(got)
    }

    /// Takes an answer of `forge.pr`. A failure keeps what is shown.
    fn detail_loaded(&mut self, got: Result<PrDetail, String>) -> bool {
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
        self.revision += 1;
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
        self.moved = false;
        self.tree.clear();
        self.order.clear();
        self.leave_file();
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

    /// What the answer to the request `serial` of the connection `epoch` is.
    pub fn files_answer(&self, epoch: u64, serial: u64) -> Answer {
        if epoch != self.epoch {
            Answer::Lost
        } else if serial != self.files_serial {
            Answer::Overtaken
        } else {
            Answer::Current
        }
    }

    /// The answer of `forge.files`; returns whether something drawn changed.
    pub fn files_loaded(&mut self, serial: u64, got: Result<PrFiles, String>) -> bool {
        if serial != self.files_serial {
            return false;
        }
        match got {
            Ok(mut files) => {
                let marks: HashSet<String> =
                    std::mem::take(&mut files.viewed).into_iter().collect();
                // What is on its way was asked for another diff.
                if files.head != self.viewed_head {
                    self.viewed_queue = ViewedQueue::default();
                }
                let moved = std::mem::replace(&mut self.moved, false);
                if self.target == Target::Whole {
                    self.file_count = Some(files.files.len());
                    let new = (&files.head, &files.files);
                    if self.whole.as_ref().map(|(head, list)| (head, list)) != Some(new) {
                        self.whole = Some((files.head.clone(), files.files.clone()));
                    }
                }
                let same = self.files.as_ref() == Some(&files) && self.marks == marks;
                self.marks = marks;
                let cleared = self.files_error.take().is_some();
                if !same {
                    if (self.files.as_ref()).is_some_and(|old| old.head != files.head) {
                        self.leave_file();
                    }
                    self.files = Some(files);
                    self.aim();
                    self.lay_out();
                    self.touch_diff();
                }
                self.drop_hidden_pick();
                moved || cleared || !same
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

    /// Brings on screen what draws the card of a draft at `anchor`: its file in the diff of the
    /// whole pull request, else the Overview, which lists it.
    pub fn go_to_draft(&mut self, anchor: Option<&PrAnchor>) {
        let file = anchor
            .zip(self.whole_files())
            .and_then(|(anchor, files)| rows::file_of(anchor, files))
            .map(str::to_owned);
        let Some(file) = file else {
            self.section = Section::Overview;
            return;
        };
        self.section = Section::Files;
        self.show(Target::Whole);
        self.select(&file);
        // A closed diff draws no card.
        self.unfold();
    }

    pub fn select(&mut self, path: &str) {
        let listed = (self.files()).is_none_or(|files| files.iter().any(|f| f.path == path));
        if !listed || self.selected.as_deref() == Some(path) {
            return;
        }
        self.selected = Some(path.to_owned());
        self.leave_file();
        self.touch_diff();
        // The row of the selected file is never hidden.
        if open_to(&mut self.closed, path) {
            self.lay_out();
        }
    }

    /// The kept diff of what is on screen was used now.
    fn touch_diff(&mut self) {
        if let Some(at) = (self.diffs.iter()).position(|(key, _)| self.is_current(key)) {
            let used = self.diffs.remove(at);
            self.diffs.push(used);
        }
    }

    /// What belongs to the diff on screen is forgotten.
    fn leave_file(&mut self) {
        self.unfolded = false;
        self.pick = None;
        self.hunk = None;
        self.pending_hunk = None;
        self.at_thread = None;
        self.goal = None;
    }

    /// The tree and the order of the files; the first file is selected when the selected one is
    /// not listed.
    fn lay_out(&mut self) {
        let Some(files) = &self.files else {
            return;
        };
        self.order = (tree(&files.files, &HashSet::new()).iter())
            .filter_map(|row| match row {
                TreeRow::File { index, .. } => Some(*index),
                TreeRow::Folder { .. } => None,
            })
            .collect();
        let listed = |path: &String| files.files.iter().any(|f| f.path == *path);
        let picked = !self.selected.as_ref().is_some_and(listed);
        if picked {
            self.selected = (self.order.first()).map(|&at| files.files[at].path.clone());
            if let Some(path) = &self.selected {
                open_to(&mut self.closed, path);
            }
        }
        self.tree = tree(&files.files, &self.closed);
        if picked {
            self.leave_file();
        }
    }

    /// The row of the tree that holds the selected file.
    pub fn selected_row(&self) -> Option<usize> {
        let files = self.files()?;
        let path = self.selected.as_deref()?;
        (self.tree.iter()).position(
            |row| matches!(row, TreeRow::File { index, .. } if files[*index].path == path),
        )
    }

    /// A key of the menu of files on row `at`: up and down select the file they reach, left and
    /// right fold. Returns the row the key leaves the menu on.
    pub fn tree_key(&mut self, at: usize, key: TreeKey) -> usize {
        let Some(last) = self.tree.len().checked_sub(1) else {
            return 0;
        };
        let at = at.min(last);
        let to = match (key, &self.tree[at]) {
            (TreeKey::Up, _) => at.saturating_sub(1),
            (TreeKey::Down, _) => (at + 1).min(last),
            (TreeKey::Left, TreeRow::Folder { path, open, .. }) if *open => {
                let path = path.clone();
                self.toggle_folder(&path);
                return at;
            }
            (TreeKey::Right, TreeRow::Folder { path, open, .. }) if !*open => {
                let path = path.clone();
                self.toggle_folder(&path);
                return at;
            }
            (TreeKey::Left, row) => {
                let depth = row.label().1;
                return (self.tree[..at].iter())
                    .rposition(|row| row.label().1 < depth)
                    .unwrap_or(at);
            }
            (TreeKey::Right, _) => return at,
        };
        if let TreeRow::File { index, .. } = self.tree[to]
            && let Some(path) = (self.files()).map(|files| files[index].path.clone())
        {
            self.select(&path);
        }
        to
    }

    pub fn tree_rows(&self) -> &[TreeRow] {
        &self.tree
    }

    /// Opens or closes the folder `path`.
    pub fn toggle_folder(&mut self, path: &str) {
        if !self.closed.remove(path) {
            self.closed.insert(path.to_owned());
        }
        self.lay_out();
    }

    /// The selected file, and its place in the order of the tree.
    pub fn selected_file(&self) -> Option<(usize, &ChangedFile)> {
        let files = self.files()?;
        let path = self.selected.as_deref()?;
        (self.order.iter().enumerate())
            .map(|(at, &index)| (at, &files[index]))
            .find(|(_, file)| file.path == path)
    }

    /// The path at `at` in the order of the tree.
    fn path_at(&self, at: usize) -> Option<&str> {
        let index = *self.order.get(at)?;
        Some(self.files()?.get(index)?.path.as_str())
    }

    /// The path of the previous or next file of the tree.
    fn neighbour(&self, forward: bool) -> Option<&str> {
        let next = match self.selected_file() {
            Some((at, _)) if forward => Some(at + 1),
            Some((at, _)) => at.checked_sub(1),
            None => Some(0),
        };
        self.path_at(next?)
    }

    /// Whether [`Self::step_file`] has somewhere to go.
    pub fn can_step(&self, forward: bool) -> bool {
        self.neighbour(forward).is_some()
    }

    /// The previous or next file of the tree; `false` at its ends.
    pub fn step_file(&mut self, forward: bool) -> bool {
        let Some(path) = self.neighbour(forward).map(str::to_owned) else {
            return false;
        };
        self.select(&path);
        true
    }

    pub fn hunk(&self) -> Option<usize> {
        self.hunk
    }

    /// `n` / `p`: the next or previous hunk; past the last one the next file that is not
    /// viewed, without wrapping at the ends. A viewed file's hidden diff and a failed one are
    /// passed; a diff on its way waits.
    pub fn step_hunk(&mut self, forward: bool) -> Step {
        if !self.collapsed() {
            let count = match self.diff() {
                DiffState::Shown(shown) => shown.diff.hunks.len(),
                DiffState::Failed(_) => 0,
                DiffState::Waiting => return Step::Stay,
            };
            let next = match (self.hunk, forward) {
                (None, true) => Some(0),
                (None, false) => count.checked_sub(1),
                (Some(hunk), true) => Some(hunk + 1),
                (Some(hunk), false) => hunk.checked_sub(1),
            };
            if let Some(next) = next.filter(|next| *next < count) {
                self.hunk = Some(next);
                return Step::Hunk;
            }
        }
        let Some((at, _)) = self.selected_file() else {
            return Step::Stay;
        };
        let unviewed = |at: &usize| self.path_at(*at).is_some_and(|path| !self.viewed(path));
        let next = if forward {
            (at + 1..self.order.len()).find(unviewed)
        } else {
            (0..at).rev().find(unviewed)
        };
        let Some(path) = next.and_then(|at| self.path_at(at)).map(str::to_owned) else {
            return Step::Stay;
        };
        self.select(&path);
        self.pending_hunk = Some(forward);
        Step::File
    }

    /// The hunk to scroll to, once, after `n` or `p` went to a file and its diff is there.
    pub fn settle_hunk(&mut self) -> Option<usize> {
        let forward = self.pending_hunk?;
        let DiffState::Shown(shown) = self.diff() else {
            return None;
        };
        let count = shown.diff.hunks.len();
        self.pending_hunk = None;
        self.hunk = match forward {
            true => (count > 0).then_some(0),
            false => count.checked_sub(1),
        };
        self.hunk
    }

    /// Whether `path` is marked as viewed, as the box shows it.
    pub fn viewed(&self, path: &str) -> bool {
        let known = self.files.is_some() && self.marks.contains(path);
        self.target.takes_comments() && self.viewed_queue.shown(path, known)
    }

    /// The number of files of the list that are marked as viewed.
    pub fn viewed_count(&self) -> usize {
        let files = self.files().unwrap_or_default();
        files.iter().filter(|f| self.viewed(&f.path)).count()
    }

    /// Why nothing can be marked: a mark is for the diff of the list on screen.
    pub fn viewed_blocked(&self) -> Option<&'static str> {
        if !self.target.takes_comments() {
            Some("Viewed marks are kept for all changes only.")
        } else if self.files.is_none() {
            Some("The files are not loaded yet.")
        } else if self.files_stale() {
            Some("This list is of an older commit.")
        } else {
            None
        }
    }

    /// The head of the marks on their way, which their requests name.
    pub fn viewed_head(&self) -> &str {
        &self.viewed_head
    }

    /// The user marks `path` or takes the mark away; what to send now. Only the whole pull
    /// request has marks.
    pub fn toggle_viewed(&mut self, path: &str) -> Option<(String, bool)> {
        if self.viewed_blocked().is_some() {
            return None;
        }
        if let Some(files) = &self.files {
            self.viewed_head.clone_from(&files.head);
        }
        let on = !self.viewed(path);
        if self.selected.as_deref() == Some(path) {
            self.unfolded = false;
            // The hunk and the pick belong to the diff that is about to collapse.
            if on {
                self.hunk = None;
                self.pick = None;
            }
        }
        self.viewed_queue.toggle(path, on)
    }

    /// `forge.set_viewed` of `path` for `head` ended; what to send next.
    pub fn viewed_answered(
        &mut self,
        path: &str,
        head: &str,
        got: Result<(), ()>,
    ) -> Option<(String, bool)> {
        if head != self.viewed_head {
            return None;
        }
        if let (Ok(()), Some(on), Some(files)) = (got, self.viewed_queue.sent(path), &self.files)
            && files.head == head
        {
            if on {
                self.marks.insert(path.to_owned());
            } else {
                self.marks.remove(path);
            }
        }
        let next = self.viewed_queue.answered(path, got);
        // A refused toggle may close the diff again.
        self.drop_hidden_pick();
        next
    }

    /// A closed diff has no picked line and no current hunk.
    fn drop_hidden_pick(&mut self) {
        if self.collapsed() {
            (self.pick, self.hunk) = (None, None);
        }
    }

    /// After `v` marked the selected file `path`: the next file that is not viewed, wrapping.
    pub fn next_unviewed(&mut self, path: &str) {
        if self.selected.as_deref() != Some(path) || !self.viewed(path) {
            return;
        }
        let Some((at, _)) = self.selected_file() else {
            return;
        };
        let next = (1..self.order.len())
            .filter_map(|by| self.path_at((at + by) % self.order.len()))
            .find(|path| !self.viewed(path))
            .map(str::to_owned);
        if let Some(next) = next {
            self.select(&next);
        }
    }

    /// The selected file is viewed and its diff is closed.
    pub fn collapsed(&self) -> bool {
        !self.unfolded && self.selected.as_deref().is_some_and(|p| self.viewed(p))
    }

    /// "Show diff": opens the selected viewed file until another one is selected.
    pub fn unfold(&mut self) {
        self.unfolded = true;
    }

    fn is_current(&self, key: &DiffKey) -> bool {
        self.selected.as_deref() == Some(key.path.as_str())
            && self.target == key.target
            && (self.files.as_ref()).is_some_and(|files| files.head == key.head)
    }

    pub fn diff(&self) -> DiffState<'_> {
        if let Some((_, shown)) = self.diffs.iter().find(|(key, _)| self.is_current(key)) {
            return DiffState::Shown(shown);
        }
        match &self.diff_error {
            Some((key, error)) if self.is_current(key) => DiffState::Failed(error),
            _ => DiffState::Waiting,
        }
    }

    /// The diff to ask for. A list of an older head asks nothing: the daemon would answer with
    /// the diff of the new one.
    pub fn diff_due(&self) -> Option<DiffKey> {
        let head = &self.files.as_ref()?.head;
        let path = self.selected.as_ref()?;
        let known = self.diff_asked.as_ref().is_some_and(|k| self.is_current(k));
        if known || self.files_stale() || !matches!(self.diff(), DiffState::Waiting) {
            return None;
        }
        Some(DiffKey {
            target: self.target.clone(),
            head: head.clone(),
            path: path.clone(),
        })
    }

    /// A `forge.diff` request goes out.
    pub fn ask_diff(&mut self, key: DiffKey) {
        self.diff_asked = Some(key);
    }

    /// A failed diff becomes due again.
    pub fn retry_diff(&mut self) {
        self.diff_error = None;
    }

    /// The answer of `forge.diff`; returns whether something drawn changed. One for another
    /// file, target or head is at most kept.
    pub fn diff_loaded(&mut self, key: DiffKey, got: Result<Rc<git_view::Shown>, String>) -> bool {
        if self.diff_asked.as_ref() == Some(&key) {
            self.diff_asked = None;
        }
        let current = self.is_current(&key);
        match got {
            Ok(shown) => {
                self.diffs.retain(|(kept, _)| *kept != key);
                if self.diffs.len() == DIFFS_KEPT {
                    let oldest = (self.diffs.iter()).position(|(kept, _)| !self.is_current(kept));
                    self.diffs.remove(oldest.unwrap_or(0));
                }
                self.diffs.push((key, shown));
            }
            // Not an error to show: the pull request is read again.
            Err(error) if current && error == HEAD_MOVED => self.head_moved(&key.head),
            Err(error) if current => self.diff_error = Some((key, error)),
            Err(_) => {}
        }
        current
    }

    /// The rows of the diff of the selected file with its cards. Lines of one commit or of the
    /// changes since a review are not the lines the threads are on.
    pub fn thread_rows(&self, shown: &git_view::Shown, mode: DiffMode) -> Vec<Row> {
        let path = self.selected.as_deref().unwrap_or_default();
        let files = self.files().unwrap_or_default();
        let head = self.files.as_ref().map_or("", |f| f.head.as_str());
        let drafts = match self.target.takes_comments() {
            true => self.drafts.as_slice(),
            false => &[],
        };
        rows::layout(shown, mode, files, path, head, self.threads(), drafts)
    }

    /// The drafts as they are now, and the hash of what their cards show. The list is laid out
    /// and measured again only when one of them changed.
    pub fn set_drafts(&mut self, drafts: Vec<PrDraft>, drawn: u64) -> bool {
        let drawn = (drawn, self.locked());
        let same = self.drafts == drafts && self.drafts_drawn == drawn;
        if !same {
            self.drafts = drafts;
            self.drafts_drawn = drawn;
            self.revision += 1;
        }
        !same
    }

    /// The review a submit or Unlock returned: newer than every one asked for before.
    pub fn apply_review(&mut self, review: PrReview) -> bool {
        let serial = self.ask_review();
        self.review_loaded(serial, review)
    }

    /// The files of the whole pull request, asked for beside what the pane shows: the comments
    /// are sent against their head.
    pub fn whole_loaded(&mut self, files: PrFiles) {
        self.file_count = Some(files.files.len());
        self.whole = Some((files.head, files.files));
    }

    /// Whether `serial` is of the last review asked for.
    pub fn review_current(&self, serial: u64) -> bool {
        serial == self.review_serial
    }

    /// The head of the files of the whole pull request, once they are listed.
    pub fn whole_head(&self) -> Option<&str> {
        self.whole.as_ref().map(|(head, _)| head.as_str())
    }

    /// The files of the whole pull request, once they are listed.
    pub fn whole_files(&self) -> Option<&[ChangedFile]> {
        self.whole.as_ref().map(|(_, files)| files.as_slice())
    }

    /// Why no comment can be written on the diff on screen.
    pub fn comment_blocked(&self) -> Option<&'static str> {
        if !self.target.takes_comments() {
            Some(NOT_ALL_CHANGES)
        } else if self.locked() {
            Some(LOCKED)
        } else {
            None
        }
    }

    /// Whether the review is on its way, so its drafts cannot be changed.
    pub fn locked(&self) -> bool {
        self.submitting
            || (self.review.as_ref())
                .is_some_and(|r| matches!(r.state, SendState::Sending | SendState::Unknown))
    }

    /// Brings the card of `thread` where it is drawn: in Files its closed file is opened.
    pub fn bring_thread(&mut self, thread: &str) {
        if self.section == Section::Files {
            self.unfold();
        } else {
            self.open_thread(thread.to_owned());
        }
    }

    /// The draft being placed and where the picked line puts it; placing is then over.
    pub fn place_picked(&mut self) -> Option<(Ulid, PrAnchor, String, String)> {
        // Only a line that is on screen.
        let draft = self.placing.filter(|_| self.section == Section::Files)?;
        let (anchor, quote, head) = self.anchor_of(self.pick?)?;
        (self.placing, self.pick) = (None, None);
        Some((draft, anchor, quote, head))
    }

    /// Goes to `section`.
    pub fn set_section(&mut self, section: Section) {
        self.section = section;
        // A draft is placed on a line of the diff, in Files only.
        if section != Section::Files {
            self.placing = None;
        }
    }

    /// Why "Show all changes" does nothing.
    pub fn show_all_refused(&self) -> Option<&'static str> {
        if self.detail.is_none() {
            Some(NOT_LOADED)
        } else {
            (self.target == Target::Whole).then_some(ALL_SHOWN)
        }
    }

    pub fn pick(&self) -> Option<Pick> {
        self.pick
    }

    pub fn clear_pick(&mut self) {
        self.pick = None;
    }

    /// A click on a line of the shown diff; `extend` with Shift.
    pub fn pick_line(&mut self, line: LineRef, extend: bool) {
        if self.comment_blocked().is_some() {
            return;
        }
        let now = self.pick;
        let next = match self.diff() {
            DiffState::Shown(shown) => rows::pick(&shown.diff, now, line, extend),
            _ => return,
        };
        // The clicked end is the one the arrows move from here on.
        self.pick_head_first = next.start != next.end && next.start.number() == line.number();
        self.pick = Some(next);
    }

    /// ↓ / ↑ over the shown diff: one line is picked and moves over every line, removed ones
    /// too. With `extend` (Shift) the pick grows or shrinks on its side, inside its hunk. With
    /// nothing picked, the first changed line of the current hunk. Returns the row to bring
    /// into view.
    pub fn step_pick(&mut self, down: bool, extend: bool, mode: DiffMode) -> Option<Row> {
        if self.comment_blocked().is_some() || self.collapsed() {
            return None;
        }
        let DiffState::Shown(shown) = self.diff() else {
            return None;
        };
        let lines: Vec<(usize, LineRef)> = (shown.diff.hunks.iter().enumerate())
            .flat_map(|(hunk, h)| {
                h.lines.iter().map(move |line| {
                    let line = LineRef {
                        old: line.old_line,
                        new: line.new_line,
                    };
                    (hunk, line)
                })
            })
            .collect();
        let now = self.pick.and_then(|pick| {
            let head = if self.pick_head_first {
                pick.start
            } else {
                pick.end
            };
            let at = lines.iter().position(|(_, line)| {
                line.side() == head.side() && line.number() == head.number()
            })?;
            Some((pick, at))
        });
        let (pick, head) = match now {
            None => {
                let hunk = self.hunk.unwrap_or(0);
                let of_hunk = |(at, _): &&(usize, LineRef)| *at == hunk;
                let changed =
                    |(_, line): &&(usize, LineRef)| line.old.is_none() || line.new.is_none();
                let (_, line) = (lines.iter().filter(of_hunk).find(changed))
                    .or_else(|| lines.iter().find(of_hunk))
                    .or_else(|| lines.first())?;
                (rows::pick(&shown.diff, None, *line, false), *line)
            }
            Some((_, at)) if !extend => {
                let next = if down {
                    (at + 1).min(lines.len() - 1)
                } else {
                    at.saturating_sub(1)
                };
                let line = lines[next].1;
                (rows::pick(&shown.diff, None, line, false), line)
            }
            Some((pick, at)) => {
                let (hunk, head) = lines[at];
                let fits =
                    |&&(of, line): &&(usize, LineRef)| of == hunk && line.side() == head.side();
                let next = if down {
                    lines[at + 1..].iter().find(fits)
                } else {
                    lines[..at].iter().rev().find(fits)
                };
                let &(_, line) = next?;
                let still = if self.pick_head_first {
                    pick.end
                } else {
                    pick.start
                };
                let alone = rows::pick(&shown.diff, None, still, false);
                (rows::pick(&shown.diff, Some(alone), line, true), line)
            }
        };
        let row = rows::diff_row(shown, mode, head);
        self.pick_head_first = pick.start != pick.end && pick.start.number() == head.number();
        self.pick = Some(pick);
        row
    }

    /// Where a comment on `pick` of the selected file goes: its anchor, quote and head.
    pub fn anchor_of(&self, pick: Pick) -> Option<(PrAnchor, String, String)> {
        let (_, file) = self.selected_file()?;
        let DiffState::Shown(shown) = self.diff() else {
            return None;
        };
        let quote = quote_of(&shown.diff, pick.start, pick.end)?;
        let anchor = PrAnchor {
            old_path: file.old_path.clone().unwrap_or_else(|| file.path.clone()),
            new_path: file.path.clone(),
            start: pick.start,
            end: pick.end,
            start_at: None,
            end_at: None,
        };
        Some((anchor, quote, self.files.as_ref()?.head.clone()))
    }

    fn threads(&self) -> &[PrThread] {
        match &self.detail {
            Some(detail) if self.target.takes_comments() => &detail.threads,
            _ => &[],
        }
    }

    /// How many open threads each listed file has; a file without one is not in the map. One
    /// pass over the threads, so a frame asks once and not once per file.
    pub fn open_thread_counts(&self) -> HashMap<&str, usize> {
        let files = self.files().unwrap_or_default();
        let mut counts = HashMap::new();
        for path in (self.threads().iter())
            .filter(|t| !t.resolved)
            .filter_map(|t| rows::file_of(t.anchor.as_ref()?, files))
        {
            *counts.entry(path).or_insert(0) += 1;
        }
        counts
    }

    /// `]` / `[`: the next or previous open thread, over the files in the order of the tree,
    /// without wrapping at the ends. `top` is the first row on screen, where the search starts
    /// when no thread of the file was gone to.
    pub fn step_thread(&mut self, forward: bool, mode: DiffMode, top: usize) -> Jump {
        let Some((at, _)) = self.selected_file() else {
            return Jump::Stay;
        };
        match self.diff() {
            DiffState::Shown(shown) => {
                let rows = self.thread_rows(shown, mode);
                let current = (self.at_thread.as_deref())
                    .and_then(|id| rows.iter().position(|row| rows::thread_of(row) == Some(id)));
                let from = match current {
                    Some(current) => current + usize::from(forward),
                    // A closed diff was not scrolled.
                    None if self.collapsed() && forward => 0,
                    None if self.collapsed() => rows.len(),
                    None => top,
                };
                if let Some(found) = rows::next_open(&rows, self.threads(), from, !forward) {
                    self.at_thread = rows::thread_of(&rows[found]).map(str::to_owned);
                    self.unfolded = true;
                    return Jump::Row(rows[found].clone());
                }
            }
            DiffState::Waiting => return Jump::Stay,
            DiffState::Failed(_) => {}
        }
        let counts = self.open_thread_counts();
        let open = |at: &usize| {
            self.path_at(*at)
                .is_some_and(|path| counts.contains_key(path))
        };
        let next = if forward {
            (at + 1..self.order.len()).find(open)
        } else {
            (0..at).rev().find(open)
        };
        let Some(path) = next.and_then(|at| self.path_at(at)).map(str::to_owned) else {
            return Jump::Stay;
        };
        self.select(&path);
        self.goal = Some(Goal::End(forward));
        Jump::File
    }

    /// The card to scroll to, once, when a thread was asked for or `]` went to another file and
    /// its diff is there.
    pub fn settle_thread(&mut self, mode: DiffMode) -> Option<Row> {
        let goal = self.goal.as_ref()?;
        let DiffState::Shown(shown) = self.diff() else {
            return None;
        };
        let rows = self.thread_rows(shown, mode);
        let found = match goal {
            Goal::End(true) => rows::next_open(&rows, self.threads(), 0, false),
            Goal::End(false) => rows::next_open(&rows, self.threads(), rows.len(), true),
            Goal::Thread(id) => rows.iter().position(|row| rows::thread_of(row) == Some(id)),
        };
        self.goal = None;
        let row = rows.into_iter().nth(found?)?;
        self.at_thread = rows::thread_of(&row).map(str::to_owned);
        self.unfolded = true;
        Some(row)
    }

    /// The thread `]`, `[` or a notification went to last in the shown file.
    pub fn at_thread(&self) -> Option<&str> {
        self.at_thread.as_deref()
    }

    /// The threads on lines of files that are not in the pull request's diff (a push dropped or
    /// reverted them). Nothing is said before the list of the whole PR is known for its head.
    pub fn orphans(&self) -> Vec<&PrThread> {
        let Some(detail) = &self.detail else {
            return Vec::new();
        };
        (detail.threads.iter())
            .filter(|t| !t.comments.is_empty() && self.is_orphan(t))
            .collect()
    }

    fn is_orphan(&self, thread: &PrThread) -> bool {
        let known = (self.whole.as_ref()).filter(|(head, _)| {
            !self.moved && (self.detail.as_ref()).is_some_and(|d| d.summary.head == *head)
        });
        (thread.anchor.as_ref().zip(known))
            .is_some_and(|(anchor, (_, files))| rows::file_of(anchor, files).is_none())
    }

    /// The thread asked for goes to its file, or to the Overview when the diff has none.
    fn aim(&mut self) {
        let Some(Goal::Thread(id)) = &self.goal else {
            return;
        };
        let thread = (self.detail.as_ref()).and_then(|d| d.threads.iter().find(|t| t.id == *id));
        let Some(thread) = thread else {
            return;
        };
        if self.is_orphan(thread) {
            self.reveal = Some(id.clone());
            self.section = Section::Overview;
            self.goal = None;
            return;
        }
        let files = (self.files.as_ref()).map_or(&[][..], |f| f.files.as_slice());
        let path = (thread.anchor.as_ref())
            .and_then(|anchor| rows::file_of(anchor, files))
            .map(str::to_owned);
        if let Some(path) = path
            && self.selected.as_ref() != Some(&path)
        {
            // Not through `select`, which forgets where it was going.
            let opened = open_to(&mut self.closed, &path);
            self.selected = Some(path);
            self.unfolded = false;
            self.hunk = None;
            self.pending_hunk = None;
            if opened {
                self.lay_out();
            }
        }
    }

    /// A thread that gets resolved is one line again.
    pub fn fold_thread(&mut self, id: &str) {
        self.opened.remove(id);
        self.folded.insert(id.to_owned());
    }

    /// The thread was reopened or is being answered: what folded it is over.
    pub fn forget_fold(&mut self, id: &str) {
        self.folded.remove(id);
    }

    /// Whether the card of `thread` shows everything: a resolved one is one line until opened,
    /// unless it `keeps` something of the user and was not hidden since.
    pub fn thread_open(&self, thread: &PrThread, keeps: bool) -> bool {
        !thread.resolved
            || self.opened.contains(&thread.id)
            || keeps && !self.folded.contains(&thread.id)
    }

    /// Opens or folds a resolved thread; `open` is how it is drawn now.
    pub fn toggle_thread(&mut self, id: &str, open: bool) {
        if open {
            self.fold_thread(id);
        } else {
            self.folded.remove(id);
            self.opened.insert(id.to_owned());
        }
    }

    /// Counts the changes of the detail and of its texts: cards may have another height.
    pub fn revision(&self) -> u64 {
        self.revision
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
                let resolved = thread.resolved;
                self.section = Section::Files;
                self.show(Target::Whole);
                self.select(&path);
                self.goal = self.wanted.clone().map(Goal::Thread);
                if resolved && let Some(id) = &self.wanted {
                    self.folded.remove(id);
                    self.opened.insert(id.clone());
                }
            }
            None => self.section = Section::Overview,
        }
        self.reveal = self.wanted.take();
        self.aim();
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
        let comments = (detail.threads.iter())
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
                self.revision += 1;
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
pub struct Opening(HashMap<(Ulid, PrRef), Wanted>);

#[derive(Debug, Default)]
struct Wanted {
    /// A leaf is being made.
    placing: bool,
    thread: Option<String>,
}

impl Opening {
    /// Whether a pane is to be made; `false` while one is on its way. The last thread asked for
    /// counts.
    pub fn begin(&mut self, project: Ulid, pr: &PrRef, thread: Option<String>) -> bool {
        let wanted = self.0.entry((project, pr.clone())).or_default();
        if thread.is_some() {
            wanted.thread = thread;
        }
        !std::mem::replace(&mut wanted.placing, true)
    }

    /// The leaf is there and its pane is not yet: `thread` waits for the pane.
    pub fn keep(&mut self, project: Ulid, pr: &PrRef, thread: Option<String>) {
        if thread.is_some() {
            self.0.entry((project, pr.clone())).or_default().thread = thread;
        }
    }

    /// The pane is there; returns the thread to show in it.
    pub fn arrived(&mut self, project: Ulid, pr: &PrRef) -> Option<String> {
        self.0.remove(&(project, pr.clone()))?.thread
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

/// The thread "Fold or open" acts on: the resolved one of the reply `field`, else the topmost
/// resolved card on screen (`top` says where a card is). A further press goes on to the next one
/// down from `last`, so every one of them is reachable. With none on screen, `picked` (of `]` /
/// `[`).
pub fn fold_target<'a>(
    field: Option<&'a PrThread>,
    picked: Option<&'a PrThread>,
    threads: &'a [PrThread],
    top: impl Fn(&str) -> Option<f32>,
    last: Option<&str>,
) -> Result<&'a PrThread, &'static str> {
    let mut shown: Vec<(&PrThread, f32)> = (threads.iter())
        .filter(|t| t.resolved)
        .filter_map(|t| Some((t, top(&t.id)?)))
        .collect();
    shown.sort_by(|a, b| a.1.total_cmp(&b.1));
    let next = (shown.iter().position(|(t, _)| Some(t.id.as_str()) == last))
        .map_or(0, |at| (at + 1) % shown.len());
    (field.filter(|t| t.resolved))
        .or_else(|| shown.get(next).map(|(t, _)| *t))
        .or_else(|| picked.filter(|t| t.resolved))
        .ok_or(if field.or(picked).is_some() {
            NOT_RESOLVED
        } else {
            NO_THREAD
        })
}

pub const NOT_LOADED: &str = "The pull request is not loaded yet.";
pub const ALL_SHOWN: &str = "All changes are shown already.";

/// Whether the part of an element between `top` and `bottom` that the eye gets, the part
/// inside `from..to`, is more than a sliver.
pub fn visible_enough(top: f32, bottom: f32, from: f32, to: f32) -> bool {
    let seen = bottom.min(to) - top.max(from);
    seen > 0.0 && seen >= (bottom - top).min(space::M)
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::files::{ChangeKind, ChangedFile, DiffLine, DiffLineKind, FileDiff, Hunk};
    use mkrew_protocol::{
        CiState, PrAnchor, PrComment, PrCommit, PrDetail, PrFiles, PrLimits, PrRef, PrReview,
        PrState, PrSummary, PrThread, RepoRef, TaskStatus,
    };
    use ulid::Ulid;

    use super::*;
    use crate::pr_view::rows::Inline;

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
    fn resolve_and_reopen_say_why_they_cannot_run() {
        let mut thread = PrThread {
            id: "t".into(),
            anchor: None,
            outdated: false,
            resolvable: true,
            resolved: false,
            comments: Vec::new(),
        };
        assert_eq!(resolve_refused(None, true, false), Some(NO_THREAD));
        assert_eq!(resolve_refused(Some(&thread), true, false), None);
        assert_eq!(
            resolve_refused(Some(&thread), false, false),
            Some(NOT_RESOLVED)
        );
        assert_eq!(resolve_refused(Some(&thread), true, true), Some(RESOLVING));
        thread.resolved = true;
        assert_eq!(resolve_refused(Some(&thread), true, false), Some(RESOLVED));
        assert_eq!(resolve_refused(Some(&thread), false, false), None);
        thread.resolvable = false;
        assert_eq!(
            resolve_refused(Some(&thread), false, false),
            Some(NOT_RESOLVABLE)
        );
    }

    #[test]
    fn the_folded_line_is_plain_text() {
        let line = |source| first_line(&parse("https://git.example.com/a", source).blocks);
        assert_eq!(
            line("**Please** fix `retry` in [the client](https://x.test).\n\nMore.").as_deref(),
            Some("Please fix retry in the client.")
        );
        assert_eq!(line("- one\n- two").as_deref(), Some("one"));
        assert_eq!(line("> quoted *words*").as_deref(), Some("quoted words"));
        assert_eq!(line("## Head").as_deref(), Some("Head"));
        assert_eq!(line("```rust\nlet a;\n```").as_deref(), Some("let a;"));
        assert_eq!(line("").as_deref(), None);
    }

    #[test]
    fn an_image_without_a_text_shows_as_a_link() {
        let shown = parse(
            "https://git.example.com/a",
            "![](https://git.example.com/s.png)\n\n`![](kept)`",
        );
        assert_eq!(first_line(&shown.blocks).as_deref(), Some("image"));
        let BlockKind::Paragraph(runs) = &shown.blocks[0].kind else {
            panic!("{:?}", shown.blocks);
        };
        assert!(runs[0].link.is_some());
        assert_eq!(first_line(&shown.blocks[1..]).as_deref(), Some("![](kept)"));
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
        // The answer to an older request comes late.
        let (first, second) = (pane.ask_detail(), pane.ask_detail());
        let mut shown = detail(12);
        shown.loaded_at = 20;
        assert!(!pane.detail_answered(second, Ok(shown)));
        let mut old = detail(12);
        old.loaded_at = 50;
        old.summary.title = "Stale".into();
        assert!(!pane.detail_answered(first, Ok(old)));
        assert!(!pane.detail_answered(first, Err("late".into())));
        // The clock was set back: a later request still wins.
        let third = pane.ask_detail();
        let mut set_back = detail(12);
        set_back.loaded_at = 1;
        set_back.summary.title = "Set back".into();
        assert!(pane.detail_answered(third, Ok(set_back)));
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
    fn open_threads_are_counted_per_listed_file() {
        let mut with = detail(12);
        with.threads = vec![
            on_line("one", "a.rs", false),
            on_line("two", "a.rs", false),
            on_line("done", "b.rs", true),
            on_line("gone", "not-listed.rs", false),
        ];
        let mut pane = loaded_pane();
        pane.detail_loaded(Ok(with));
        assert_eq!(pane.open_thread_counts(), HashMap::from([("a.rs", 2)]));
    }

    #[test]
    fn the_overview_goes_from_the_description_to_the_drafts() {
        let draft = Ulid::from_parts(1, 7);
        assert_eq!(
            overview_blocks(true, 2, ["t", "orphan"], ["gone"], [draft]),
            [
                OverviewItem::Description,
                OverviewItem::Reviewers,
                OverviewItem::Job(0),
                OverviewItem::Job(1),
                OverviewItem::Heading { empty: false },
                OverviewItem::Thread("t".into()),
                OverviewItem::Thread("orphan".into()),
                OverviewItem::Gone("gone".into()),
                OverviewItem::DraftsHeading,
                OverviewItem::Draft(draft),
            ]
        );
        assert_eq!(
            overview_blocks(false, 0, [], [], []),
            [
                OverviewItem::Description,
                OverviewItem::Heading { empty: true }
            ]
        );
    }

    #[test]
    fn tab_enters_the_overview_at_an_end_and_never_an_empty_one() {
        assert_eq!(walk_start(false, 0), None);
        assert_eq!(walk_start(true, 0), None);
        assert_eq!(walk_start(false, 3), Some(0));
        assert_eq!(walk_start(true, 3), Some(2));
    }

    #[test]
    fn a_tall_item_shows_the_end_that_has_the_control() {
        assert_eq!(tall_offset(900.0, 400.0, false), 500.0);
        assert_eq!(tall_offset(900.0, 400.0, true), 0.0);
        assert_eq!(tall_offset(300.0, 400.0, false), 0.0);
    }

    /// A thread on new line 1 of `path`.
    fn on_line(id: &str, path: &str, resolved: bool) -> PrThread {
        let line = mkrew_protocol::LineRef {
            old: None,
            new: Some(1),
        };
        PrThread {
            id: id.into(),
            anchor: Some(PrAnchor {
                old_path: path.into(),
                new_path: path.into(),
                start: line,
                end: line,
                start_at: None,
                end_at: None,
            }),
            outdated: false,
            resolvable: true,
            resolved,
            comments: vec![PrComment {
                id: format!("c-{id}"),
                author: Some("minh".into()),
                body: "Why?".into(),
                created_at: 0,
                mine: false,
                system: false,
            }],
        }
    }

    fn with_threads(paths: &[&str], threads: Vec<PrThread>) -> PrPane {
        let mut pane = pane_with(paths);
        let mut with = detail(12);
        with.loaded_at = 20;
        with.threads = threads;
        pane.detail_loaded(Ok(with));
        pane
    }

    fn card(id: &str) -> Row {
        Row::Inline(Inline::Thread(id.into()))
    }

    #[test]
    fn the_brackets_go_through_the_open_threads_of_all_files() {
        let mode = DiffMode::Unified;
        let threads = vec![
            on_line("t1", "a.rs", false),
            on_line("done", "b.rs", true),
            on_line("t2", "c.rs", false),
        ];
        let mut pane = with_threads(&["a.rs", "b.rs", "c.rs"], threads);
        // Nothing is known of the file before its diff is there.
        assert_eq!(pane.step_thread(true, mode, 0), Jump::Stay);
        answer(&mut pane, 1);
        assert_eq!(pane.step_thread(true, mode, 0), Jump::Row(card("t1")));
        assert_eq!(pane.at_thread(), Some("t1"));
        assert_eq!(pane.step_thread(true, mode, 0), Jump::File);
        assert_eq!(pane.selected(), Some("c.rs"));
        assert_eq!(pane.settle_thread(mode), None);
        answer(&mut pane, 1);
        assert_eq!(pane.settle_thread(mode), Some(card("t2")));
        assert_eq!(pane.settle_thread(mode), None);
        assert_eq!(pane.step_thread(true, mode, 0), Jump::Stay);
        assert_eq!(pane.step_thread(false, mode, 0), Jump::File);
        assert_eq!(pane.selected(), Some("a.rs"));
        assert_eq!(pane.settle_thread(mode), Some(card("t1")));
        assert_eq!(pane.step_thread(false, mode, 0), Jump::Stay);
    }

    #[test]
    fn a_thread_asked_for_is_scrolled_to_and_shown_unfolded() {
        let mode = DiffMode::Split;
        let mut pane = with_threads(&["a.rs", "b.rs"], vec![on_line("done", "b.rs", true)]);
        pane.toggle_viewed("b.rs");
        pane.open_thread("done".into());
        assert_eq!(pane.selected(), Some("b.rs"));
        answer(&mut pane, 1);
        assert_eq!(pane.settle_thread(mode), Some(card("done")));
        assert!(!pane.collapsed());
        let done = on_line("done", "b.rs", true);
        assert!(pane.thread_open(&done, false));
        pane.toggle_thread("done", true);
        assert!(!pane.thread_open(&done, false));
        assert!(pane.thread_open(&on_line("t1", "a.rs", false), false));
    }

    #[test]
    fn one_commit_shows_no_threads() {
        let mut pane = with_threads(&["a.rs"], vec![on_line("t1", "a.rs", false)]);
        pane.show(Target::Commit("c1".into()));
        let serial = pane.ask_files();
        pane.files_loaded(serial, Ok(files(&["a.rs"])));
        answer(&mut pane, 1);
        assert_eq!(pane.step_thread(true, DiffMode::Unified, 0), Jump::Stay);
    }

    #[test]
    fn the_comments_on_lines_are_parsed_too() {
        let mut pane = with_threads(&["a.rs"], vec![on_line("t1", "a.rs", false)]);
        assert!(pane.unparsed().iter().any(|(id, _)| id == "c-t1"));
    }

    #[test]
    fn a_resolved_thread_stays_open_while_its_reply_is_kept_until_hidden() {
        let mut pane = loaded_pane();
        let done = on_line("done", "a.rs", true);
        assert!(!pane.thread_open(&done, false));
        assert!(pane.thread_open(&done, true));
        // Hidden by the user, then opened again.
        pane.toggle_thread("done", true);
        assert!(!pane.thread_open(&done, true));
        pane.toggle_thread("done", false);
        assert!(pane.thread_open(&done, false));
        pane.fold_thread("done");
        assert!(!pane.thread_open(&done, true));
    }

    #[test]
    fn a_reopened_thread_or_one_answered_again_is_not_folded_any_more() {
        let mut pane = loaded_pane();
        let done = on_line("done", "a.rs", true);
        pane.fold_thread("done");
        assert!(!pane.thread_open(&done, true));
        pane.forget_fold("done");
        assert!(pane.thread_open(&done, true));
        assert!(!pane.thread_open(&done, false));
    }

    #[test]
    fn a_thread_of_a_renamed_file_opens_the_closed_folder_over_it() {
        let thread = on_line("t1", "src/old.rs", false);
        let mut pane = with_threads(&["z.rs"], vec![thread]);
        let mut listed = files(&["src/new.rs", "z.rs"]);
        listed.files[0].kind = mkrew_protocol::files::ChangeKind::Renamed;
        listed.files[0].old_path = Some("src/old.rs".into());
        let serial = pane.ask_files();
        pane.files_loaded(serial, Ok(listed));
        pane.select("z.rs");
        pane.toggle_folder("src");
        assert_eq!(pane.tree_rows().len(), 2);
        pane.open_thread("t1".into());
        assert_eq!(pane.selected(), Some("src/new.rs"));
        assert_eq!(pane.selected_row(), Some(1));
    }

    #[test]
    fn threads_on_files_outside_the_diff_are_named_once_the_list_is_known() {
        let gone = on_line("gone", "z.rs", false);
        let here = on_line("here", "a.rs", false);
        let at = RepoRef {
            project_id: Ulid::from_parts(1, 1),
            repo: String::new(),
        };
        let mut pane = PrPane::new(pr(12), at);
        let mut with = detail(12);
        with.threads = vec![here, gone];
        pane.detail_loaded(Ok(with.clone()));
        let serial = pane.ask_files();
        assert!(pane.orphans().is_empty());
        pane.files_loaded(serial, Ok(files(&["a.rs"])));
        let ids = |pane: &PrPane| -> Vec<String> {
            pane.orphans().iter().map(|t| t.id.clone()).collect()
        };
        assert_eq!(ids(&pane), ["gone"]);
        // Another target does not take them away.
        pane.show(Target::Commit("c1".into()));
        assert_eq!(ids(&pane), ["gone"]);
        // A list of an older head says nothing.
        with.loaded_at = 20;
        with.summary.head = "h2".into();
        pane.detail_loaded(Ok(with));
        assert!(pane.orphans().is_empty());
    }

    #[test]
    fn a_thread_outside_the_diff_opens_the_overview() {
        let at = RepoRef {
            project_id: Ulid::from_parts(1, 1),
            repo: String::new(),
        };
        let mut with = detail(12);
        with.threads = vec![on_line("gone", "z.rs", false)];
        // Asked before the files are known, and after.
        let mut pane = PrPane::new(pr(12), at);
        pane.open_thread("gone".into());
        pane.detail_loaded(Ok(with));
        pane.take_reveal();
        let serial = pane.ask_files();
        pane.files_loaded(serial, Ok(files(&["a.rs"])));
        assert_eq!(pane.section, Section::Overview);
        assert_eq!(pane.take_reveal().as_deref(), Some("gone"));
        pane.section = Section::Files;
        pane.open_thread("gone".into());
        assert_eq!(pane.section, Section::Overview);
        assert_eq!(pane.take_reveal().as_deref(), Some("gone"));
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
    fn the_whole_pull_request_is_listed_again_without_changing_the_screen() {
        let mut pane = loaded_pane();
        pane.show(Target::Commit("c1".into()));
        let serial = pane.ask_files();
        pane.files_loaded(serial, Ok(files(&["a.rs"])));
        let shown = pane.files().map(<[_]>::len);
        let mut whole = files(&["a.rs", "b.rs", "c.rs"]);
        whole.head = "h2".into();
        pane.whole_loaded(whole);
        assert_eq!(pane.whole_head(), Some("h2"));
        assert_eq!(pane.file_count(), Some(3));
        assert_eq!(pane.files().map(<[_]>::len), shown);
        assert_eq!(*pane.target(), Target::Commit("c1".into()));
    }

    #[test]
    fn the_review_of_a_submit_answer_wins_over_one_asked_before() {
        let mut pane = loaded_pane();
        let asked = pane.ask_review();
        let mut review = PrReview {
            pr: pr(12),
            summary: String::new(),
            verdict: Default::default(),
            state: SendState::Partial,
            message: None,
            drafts: Vec::new(),
            other_drafts: None,
        };
        assert!(pane.apply_review(review.clone()));
        review.state = SendState::Draft;
        assert!(!pane.review_loaded(asked, review));
        assert_eq!(pane.review().map(|r| r.state), Some(SendState::Partial));
    }

    #[test]
    fn a_reconnect_unlocks_the_drafts_of_a_running_submit() {
        let mut pane = loaded_pane();
        pane.submitting = true;
        assert!(pane.locked());
        pane.reset();
        assert!(!pane.locked());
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
        // A thread asked for while the leaf is there and its pane is not yet: kept for it, and
        // the next open is not taken to be on its way.
        opening.keep(a, &pr(12), Some("t2".into()));
        opening.keep(a, &pr(12), None);
        assert!(opening.begin(a, &pr(12), None));
        assert_eq!(opening.arrived(a, &pr(12)).as_deref(), Some("t2"));
        opening.keep(a, &pr(12), Some("t3".into()));
        assert_eq!(opening.arrived(a, &pr(12)).as_deref(), Some("t3"));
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

    fn changed(paths: &[&str]) -> Vec<ChangedFile> {
        files(paths).files
    }

    fn pane_with(paths: &[&str]) -> PrPane {
        let mut pane = loaded_pane();
        let serial = pane.ask_files();
        pane.files_loaded(serial, Ok(files(paths)));
        pane
    }

    fn diff(path: &str, hunks: u32) -> Rc<git_view::Shown> {
        let hunk = |at: u32| Hunk {
            old_start: at * 10 + 1,
            old_lines: 1,
            new_start: at * 10 + 1,
            new_lines: 1,
            header: String::new(),
            lines: vec![DiffLine {
                kind: DiffLineKind::Context,
                text: "x".into(),
                old_line: Some(at * 10 + 1),
                new_line: Some(at * 10 + 1),
                no_newline: false,
                crlf: false,
            }],
        };
        Rc::new(git_view::Shown::new(FileDiff {
            path: path.into(),
            old_path: None,
            binary: false,
            too_large: false,
            added: 0,
            removed: 0,
            hunks: (0..hunks).map(hunk).collect(),
        }))
    }

    /// The daemon answers the diff that is due with `hunks` hunks.
    fn answer(pane: &mut PrPane, hunks: u32) {
        let key = pane.diff_due().expect("a diff is due");
        pane.ask_diff(key.clone());
        let shown = diff(&key.path, hunks);
        assert!(pane.diff_loaded(key, Ok(shown)));
    }

    #[test]
    fn the_arrows_reach_every_line_and_shift_keeps_one_side() {
        let mut pane = loaded_pane();
        let line = |kind, old_line, new_line| DiffLine {
            kind,
            text: "x".into(),
            old_line,
            new_line,
            no_newline: false,
            crlf: false,
        };
        use DiffLineKind::{Add, Context, Del};
        let key = pane.diff_due().unwrap();
        pane.ask_diff(key.clone());
        let shown = git_view::Shown::new(FileDiff {
            path: key.path.clone(),
            old_path: None,
            binary: false,
            too_large: false,
            added: 2,
            removed: 1,
            hunks: vec![Hunk {
                old_start: 1,
                old_lines: 3,
                new_start: 1,
                new_lines: 4,
                header: String::new(),
                lines: vec![
                    line(Context, Some(1), Some(1)),
                    line(Del, Some(2), None),
                    line(Add, None, Some(2)),
                    line(Add, None, Some(3)),
                    line(Context, Some(3), Some(4)),
                ],
            }],
        });
        assert!(pane.diff_loaded(key, Ok(Rc::new(shown))));
        let mut step = |down, extend| {
            pane.step_pick(down, extend, DiffMode::Unified);
            let pick = pane.pick().unwrap();
            let side = |l: LineRef| (l.side(), l.number());
            (side(pick.start), side(pick.end))
        };
        use mkrew_protocol::DiffSide::{New, Old};
        let one = |side, n| ((side, n), (side, n));
        // The first changed line: the removed one.
        assert_eq!(step(true, false), one(Old, 2));
        assert_eq!(step(false, false), one(New, 1));
        assert_eq!(step(true, false), one(Old, 2));
        assert_eq!(step(true, false), one(New, 2));
        // Shift grows over new lines only, and shrinks back to the line it started on.
        assert_eq!(step(true, true), ((New, 2), (New, 3)));
        assert_eq!(step(true, true), ((New, 2), (New, 4)));
        assert_eq!(step(true, true), ((New, 2), (New, 4)));
        assert_eq!(step(false, true), ((New, 2), (New, 3)));
        assert_eq!(step(false, true), one(New, 2));
        assert_eq!(step(false, true), ((New, 1), (New, 2)));
    }

    #[test]
    fn a_pick_becomes_the_anchor_of_a_comment_and_goes_with_its_file() {
        let mut pane = loaded_pane();
        answer(&mut pane, 1);
        let line = mkrew_protocol::LineRef {
            old: Some(1),
            new: Some(1),
        };
        pane.pick_line(line, false);
        let (anchor, quote, head) = pane.anchor_of(pane.pick().unwrap()).unwrap();
        assert_eq!((anchor.new_path.as_str(), anchor.start), ("a.rs", line));
        assert_eq!((quote.as_str(), head.as_str()), ("x", "h1"));
        pane.select("b.rs");
        assert_eq!(pane.pick(), None);
        // No comments on one commit.
        assert_eq!(pane.comment_blocked(), None);
        pane.show(Target::Commit("c1".into()));
        assert_eq!(pane.comment_blocked(), Some(NOT_ALL_CHANGES));
        pane.pick_line(line, false);
        assert_eq!(pane.pick(), None);
    }

    #[test]
    fn folders_with_one_child_are_one_row() {
        let files = changed(&["src/db/a.rs", "src/db/b.rs", "docs/x/y/z.md", "Cargo.toml"]);
        let names: Vec<(String, usize)> = tree(&files, &HashSet::new())
            .iter()
            .map(TreeRow::label)
            .collect();
        assert_eq!(
            names,
            [
                ("docs/x/y".into(), 0),
                ("z.md".into(), 1),
                ("src/db".into(), 0),
                ("a.rs".into(), 1),
                ("b.rs".into(), 1),
                ("Cargo.toml".into(), 0)
            ]
        );
        let closed = HashSet::from(["src/db".to_owned()]);
        assert_eq!(tree(&files, &closed).len(), 4);
    }

    #[test]
    fn quick_viewed_toggles_are_sent_one_after_another() {
        let mut queue = ViewedQueue::default();
        assert_eq!(queue.toggle("a.rs", true), Some(("a.rs".into(), true)));
        assert_eq!(queue.toggle("a.rs", false), None);
        assert_eq!(queue.toggle("a.rs", true), None);
        assert_eq!(queue.toggle("a.rs", false), None);
        // Only the last wish follows, and the box shows it at once.
        assert!(!queue.shown("a.rs", true));
        assert_eq!(queue.answered("a.rs", Ok(())), Some(("a.rs".into(), false)));
        assert_eq!(queue.answered("a.rs", Ok(())), None);
    }

    #[test]
    fn a_refused_toggle_goes_back() {
        let mut queue = ViewedQueue::default();
        queue.toggle("a.rs", true);
        assert_eq!(queue.answered("a.rs", Err(())), None);
        assert!(!queue.shown("a.rs", false));
    }

    #[test]
    fn a_marked_file_stays_marked_after_the_answer_and_v_goes_on() {
        let mut pane = pane_with(&["a.rs", "b.rs", "c.rs"]);
        assert_eq!(pane.toggle_viewed("a.rs"), Some(("a.rs".into(), true)));
        pane.next_unviewed("a.rs");
        assert_eq!(pane.selected(), Some("b.rs"));
        assert_eq!(pane.viewed_answered("a.rs", "h1", Ok(())), None);
        assert!(pane.viewed("a.rs"));
        pane.select("a.rs");
        assert!(pane.collapsed());
        pane.unfold();
        assert!(!pane.collapsed());
        // A commit has no viewed marks.
        pane.show(Target::Commit("c1".into()));
        assert_eq!(pane.toggle_viewed("b.rs"), None);
    }

    #[test]
    fn step_file_follows_the_tree_and_stops_at_both_ends() {
        let mut pane = pane_with(&["z.rs", "src/a.rs"]);
        pane.select("src/a.rs");
        assert!(!pane.step_file(false));
        assert!(pane.step_file(true));
        assert_eq!(pane.selected(), Some("z.rs"));
        assert!(!pane.step_file(true));
        assert_eq!(pane.selected(), Some("z.rs"));
    }

    #[test]
    fn stepping_an_empty_list_does_nothing() {
        let mut pane = pane_with(&[]);
        assert!(!pane.step_file(true));
        assert!(!pane.step_file(false));
        assert_eq!(pane.step_hunk(true), Step::Stay);
        assert_eq!(pane.step_hunk(false), Step::Stay);
        assert_eq!(pane.selected(), None);
    }

    #[test]
    fn step_hunk_goes_through_the_hunks_then_the_files() {
        let mut pane = pane_with(&["a.rs", "b.rs"]);
        pane.select("a.rs");
        // Still loading: the key waits.
        assert_eq!(pane.step_hunk(true), Step::Stay);
        answer(&mut pane, 2);
        assert_eq!(pane.step_hunk(true), Step::Hunk);
        assert_eq!(pane.hunk(), Some(0));
        assert_eq!(pane.step_hunk(true), Step::Hunk);
        assert_eq!(pane.step_hunk(true), Step::File);
        assert_eq!(pane.settle_hunk(), None);
        assert_eq!(pane.selected(), Some("b.rs"));
        answer(&mut pane, 1);
        assert_eq!(pane.settle_hunk(), Some(0));
        // The last hunk of the last file.
        assert_eq!(pane.step_hunk(true), Step::Stay);
        assert_eq!(pane.step_hunk(false), Step::File);
        // Its diff is kept, so the last hunk is there at once.
        assert_eq!(pane.settle_hunk(), Some(1));
        assert_eq!(pane.step_hunk(false), Step::Hunk);
        // The first hunk of the first file.
        assert_eq!(pane.step_hunk(false), Step::Stay);
        assert_eq!((pane.selected(), pane.hunk()), (Some("a.rs"), Some(0)));
    }

    #[test]
    fn a_diff_of_another_file_or_head_is_kept_but_never_shown() {
        let mut pane = pane_with(&["a.rs", "b.rs"]);
        let a = pane.diff_due().unwrap();
        pane.ask_diff(a.clone());
        assert_eq!(pane.diff_due(), None);
        pane.select("b.rs");
        assert!(!pane.diff_loaded(a, Ok(diff("a.rs", 1))));
        assert!(matches!(pane.diff(), DiffState::Waiting));
        pane.select("a.rs");
        assert!(matches!(pane.diff(), DiffState::Shown(_)));
        // New commits: the list is of an older head, so nothing is asked until it is read.
        let mut new = detail(12);
        new.summary.head = "h2".into();
        new.loaded_at = 20;
        pane.detail_loaded(Ok(new));
        pane.select("b.rs");
        assert_eq!(pane.diff_due(), None);
        let serial = pane.ask_files();
        let mut list = files(&["a.rs", "b.rs"]);
        list.head = "h2".into();
        pane.files_loaded(serial, Ok(list));
        pane.select("a.rs");
        assert!(matches!(pane.diff(), DiffState::Waiting));
        assert_eq!(pane.diff_due().unwrap().head, "h2");
    }

    #[test]
    fn only_the_last_diffs_are_kept() {
        let paths: Vec<String> = (0..=DIFFS_KEPT).map(|at| format!("{at}.rs")).collect();
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let mut pane = pane_with(&paths);
        for path in &paths {
            pane.select(path);
            answer(&mut pane, 1);
        }
        pane.select(paths[1]);
        assert_eq!(pane.diff_due(), None);
        pane.select(paths[0]);
        assert!(pane.diff_due().is_some());
    }

    /// Detail and files of a push: the head is `head` now.
    fn pushed(pane: &mut PrPane, head: &str) {
        let mut new = detail(12);
        new.summary.head = head.into();
        new.loaded_at = 20;
        pane.detail_loaded(Ok(new));
    }

    fn reloaded(pane: &mut PrPane, head: &str, paths: &[&str]) {
        let serial = pane.ask_files();
        let mut list = files(paths);
        list.head = head.into();
        pane.files_loaded(serial, Ok(list));
    }

    #[test]
    fn nothing_is_marked_on_a_stale_list_or_without_one() {
        let mut pane = pane_with(&["a.rs", "b.rs"]);
        assert_eq!(pane.viewed_blocked(), None);
        pushed(&mut pane, "h2");
        assert!(pane.viewed_blocked().is_some());
        assert_eq!(pane.toggle_viewed("a.rs"), None);
        assert!(!pane.viewed("a.rs"));
        // "Show all changes": the file is still selected, its list is not there.
        pane.show(Target::Commit("c1".into()));
        pane.show(Target::Whole);
        assert_eq!(pane.selected(), Some("a.rs"));
        assert!(pane.viewed_blocked().is_some());
        assert_eq!(pane.toggle_viewed("a.rs"), None);
    }

    #[test]
    fn a_mark_of_an_older_head_is_not_sent_on_and_not_shown() {
        let mut pane = pane_with(&["a.rs"]);
        assert_eq!(pane.toggle_viewed("a.rs"), Some(("a.rs".into(), true)));
        assert_eq!(pane.toggle_viewed("a.rs"), None);
        assert_eq!(pane.toggle_viewed("a.rs"), None);
        assert_eq!(pane.viewed_head(), "h1");
        pushed(&mut pane, "h2");
        reloaded(&mut pane, "h2", &["a.rs"]);
        // The answer for h1 says nothing about the diff of h2.
        assert_eq!(pane.viewed_answered("a.rs", "h1", Ok(())), None);
        assert!(!pane.viewed("a.rs"));
    }

    #[test]
    fn a_refusal_for_new_commits_reloads_without_an_error() {
        let mut pane = pane_with(&["a.rs"]);
        let key = pane.diff_due().unwrap();
        pane.ask_diff(key.clone());
        assert!(pane.diff_loaded(key, Err(HEAD_MOVED.into())));
        assert!(matches!(pane.diff(), DiffState::Waiting));
        assert!(pane.files_stale() && pane.files_due());
        assert_eq!(pane.diff_due(), None);
        assert_eq!(pane.toggle_viewed("a.rs"), None);
        reloaded(&mut pane, "h1", &["a.rs"]);
        assert!(!pane.files_stale());
        assert!(pane.diff_due().is_some());
        // A late refusal for an older head leaves the list alone.
        pane.head_moved("h0");
        assert!(!pane.files_stale());
    }

    #[test]
    fn the_diff_on_screen_is_never_evicted_and_a_hit_counts_as_use() {
        let paths: Vec<String> = (0..DIFFS_KEPT + 2).map(|at| format!("{at}.rs")).collect();
        let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
        let mut pane = pane_with(&paths);
        // The first request answers last.
        pane.select(paths[DIFFS_KEPT]);
        let late = pane.diff_due().unwrap();
        pane.ask_diff(late.clone());
        for path in &paths[..DIFFS_KEPT] {
            pane.select(path);
            answer(&mut pane, 1);
        }
        pane.select(paths[0]);
        pane.diff_loaded(late, Ok(diff(paths[DIFFS_KEPT], 1)));
        assert!(matches!(pane.diff(), DiffState::Shown(_)));
        // 0.rs was used again, so 1.rs is the oldest and went.
        pane.select(paths[2]);
        assert_eq!(pane.diff_due(), None);
        pane.select(paths[1]);
        assert!(pane.diff_due().is_some());
    }

    #[test]
    fn a_newly_picked_file_is_never_in_a_closed_folder() {
        let mut pane = pane_with(&["src/a.rs", "src/b.rs"]);
        pane.toggle_folder("src");
        assert_eq!(pane.tree_rows().len(), 1);
        let serial = pane.ask_files();
        pane.files_loaded(serial, Ok(files(&["src/c.rs"])));
        assert_eq!(pane.selected(), Some("src/c.rs"));
        assert_eq!(pane.selected_row(), Some(1));
    }

    #[test]
    fn the_menu_of_files_is_walked_and_folded_by_keys() {
        let mut pane = pane_with(&["src/a.rs", "src/b.rs", "z.rs"]);
        // Rows: src, a.rs, b.rs, z.rs.
        assert_eq!(pane.selected_row(), Some(1));
        assert_eq!(pane.tree_key(1, TreeKey::Down), 2);
        assert_eq!(pane.selected(), Some("src/b.rs"));
        // Left on a file goes to its folder, again closes it.
        assert_eq!(pane.tree_key(2, TreeKey::Left), 0);
        assert_eq!(pane.tree_key(0, TreeKey::Left), 0);
        assert_eq!(pane.tree_rows().len(), 2);
        assert_eq!(pane.tree_key(0, TreeKey::Up), 0);
        assert_eq!(pane.tree_key(0, TreeKey::Right), 0);
        assert_eq!(pane.tree_rows().len(), 4);
        assert_eq!(pane.tree_key(3, TreeKey::Down), 3);
    }

    #[test]
    fn previous_and_next_end_with_the_list() {
        let mut pane = pane_with(&["a.rs", "b.rs"]);
        assert!(!pane.can_step(false) && pane.can_step(true));
        pane.select("b.rs");
        assert!(pane.can_step(false) && !pane.can_step(true));
    }

    #[test]
    fn a_pane_made_anew_takes_no_answer_of_the_one_before() {
        let mut old = loaded_pane();
        let (epoch, serial) = (old.epoch(), old.ask_files());
        let mut new = loaded_pane();
        new.ask_files();
        assert_ne!(new.epoch(), epoch);
        assert_ne!(new.files_answer(epoch, serial), Answer::Current);
    }

    #[test]
    fn a_reconnect_asks_again_what_was_on_its_way() {
        let mut pane = pane_with(&["a.rs"]);
        let key = pane.diff_due().unwrap();
        pane.ask_diff(key.clone());
        pane.toggle_viewed("a.rs");
        let (epoch, files_serial) = (pane.epoch(), pane.ask_files());
        pane.reset();
        assert_ne!(pane.epoch(), epoch);
        assert!(!pane.files_loaded(files_serial, Ok(files(&["b.rs"]))));
        assert!(pane.files_due());
        assert_eq!(pane.diff_due(), Some(key));
        // The mark that was on its way is not shown as sent, and can be asked again.
        assert!(!pane.viewed("a.rs"));
        assert_eq!(pane.toggle_viewed("a.rs"), Some(("a.rs".into(), true)));
    }

    #[test]
    fn n_on_a_collapsed_file_goes_to_the_next_one() {
        let mut pane = pane_with(&["a.rs", "b.rs"]);
        pane.toggle_viewed("a.rs");
        assert!(pane.collapsed());
        assert_eq!(pane.step_hunk(true), Step::File);
        assert_eq!(pane.selected(), Some("b.rs"));
    }

    #[test]
    fn the_checkout_button_has_three_states() {
        let id = Ulid::from_parts(5, 1);
        let task = |worktree: Option<&str>| Task {
            id,
            project_id: Ulid::from_parts(1, 1),
            title: "Review #12: Add retry".into(),
            prompt: String::new(),
            agent_profile: None,
            status: TaskStatus::Todo,
            position: 1.0,
            checkpoint: None,
            error_flag: false,
            worktree: true,
            worktree_path: worktree.map(str::to_owned),
            branch: worktree.map(|_| "mkrew/review".to_owned()),
            fanout_of: None,
            created_at: 0,
            updated_at: 0,
        };
        let there = [task(Some("/w"))];
        assert_eq!(checkout_button(false, None, &[]), CheckoutButton::Checkout);
        assert_eq!(checkout_button(true, None, &[]), CheckoutButton::Running);
        assert_eq!(
            checkout_button(false, Some(id), &there),
            CheckoutButton::Open {
                task: id,
                project: Ulid::from_parts(1, 1),
            }
        );
        // Deleted, or its worktree removed: a checkout makes a new one.
        assert_eq!(
            checkout_button(false, Some(id), &[]),
            CheckoutButton::Checkout
        );
        assert_eq!(
            checkout_button(false, Some(id), &[task(None)]),
            CheckoutButton::Checkout
        );
    }

    #[test]
    fn a_checkout_of_another_workspace_opens_there() {
        let (here, there) = (Ulid::from_parts(1, 1), Ulid::from_parts(1, 2));
        let names = [(here, "api"), (there, "web")];
        assert_eq!(opens_in(here, here, names.into_iter()), None);
        assert_eq!(
            opens_in(there, here, names.into_iter()).as_deref(),
            Some("Opens in web.")
        );
        // Not listed (yet): the press still goes to it.
        assert_eq!(
            opens_in(there, here, std::iter::empty()).as_deref(),
            Some("Opens in another workspace.")
        );
    }

    #[test]
    fn a_checkout_whose_answer_was_lost_is_not_known_until_its_worktree_is_seen() {
        let lost = checkout_failed(crate::client::CLOSED_BEFORE_REPLY.into());
        assert_eq!(lost, CHECKOUT_UNKNOWN);
        assert_eq!(checkout_failed("git said no".into()), "git said no");
        let open = CheckoutButton::Open {
            task: Ulid::from_parts(5, 1),
            project: Ulid::from_parts(1, 1),
        };
        assert_eq!(
            notice_shown(Some(&lost), CheckoutButton::Checkout),
            Some(CHECKOUT_UNKNOWN)
        );
        assert_eq!(notice_shown(Some(&lost), open), None);
        assert_eq!(
            notice_shown(Some("It has conflicts."), open),
            Some("It has conflicts.")
        );
    }

    #[test]
    fn a_checkout_without_the_head_in_its_log_is_older() {
        let commit = |hash: &str| Commit {
            hash: hash.into(),
            parents: Vec::new(),
            author_name: "lan".into(),
            author_email: "lan@git.example.com".into(),
            authored_at: 0,
            summary: "Add retry".into(),
            body: String::new(),
        };
        // The commits of the pull request; "h2" is its head.
        let prs: Vec<PrCommit> = ["h1", "h2"]
            .map(|sha| PrCommit {
                sha: sha.into(),
                title: String::new(),
                author: "minh".into(),
                created_at: 0,
            })
            .into();
        let older = |log: &[&str]| {
            let log: Vec<Commit> = log.iter().map(|hash| commit(hash)).collect();
            older_checkout("h2", &log, 3, &prs)
        };
        // The head is there, also under commits of the user.
        assert!(!older(&["h2", "h1"]));
        assert!(!older(&["mine", "h2", "h1"]));
        // A complete log without it.
        assert!(older(&["h1"]));
        assert!(!older(&[]));
        // A log cut at its limit: an earlier commit of the pull request below the user's own
        // shows that the head is not above it.
        assert!(older(&["mine", "more", "h1"]));
        // Nothing of the pull request in it: the head may lie further down, or the branch was
        // rewritten.
        assert!(!older(&["c3", "c2", "c1"]));
    }

    #[test]
    fn a_draft_is_brought_on_screen_where_its_card_is_drawn() {
        let line = LineRef {
            old: None,
            new: Some(1),
        };
        let anchor = |path: &str| PrAnchor {
            old_path: path.into(),
            new_path: path.into(),
            start: line,
            end: line,
            start_at: None,
            end_at: None,
        };
        let mut pane = loaded_pane();
        pane.section = Section::Commits;
        pane.go_to_draft(Some(&anchor("b.rs")));
        assert_eq!(
            (pane.section, pane.selected()),
            (Section::Files, Some("b.rs"))
        );
        // A general one, and one of a file the diff lost: the Overview lists them.
        pane.go_to_draft(None);
        assert_eq!(pane.section, Section::Overview);
        pane.section = Section::Files;
        pane.go_to_draft(Some(&anchor("gone.rs")));
        assert_eq!(pane.section, Section::Overview);
        // One commit of the pull request shows no comments.
        pane.show(Target::Commit("c1".into()));
        pane.go_to_draft(Some(&anchor("a.rs")));
        assert_eq!(
            (pane.section, pane.target(), pane.selected()),
            (Section::Files, &Target::Whole, Some("a.rs"))
        );
    }

    #[test]
    fn an_answer_for_the_files_is_current_overtaken_or_of_a_lost_connection() {
        let mut pane = loaded_pane();
        let epoch = pane.epoch();
        let first = pane.ask_files();
        assert_eq!(pane.files_answer(epoch, first), Answer::Current);
        let second = pane.ask_files();
        assert_eq!(pane.files_answer(epoch, first), Answer::Overtaken);
        pane.reset();
        assert_eq!(pane.files_answer(epoch, second), Answer::Lost);
    }

    fn one_line_diff(pane: &mut PrPane) {
        answer(pane, 1);
    }

    fn viewed(pane: &mut PrPane, path: &str) {
        pane.toggle_viewed(path).unwrap();
    }

    #[test]
    fn nothing_is_picked_in_a_closed_diff() {
        let mut pane = loaded_pane();
        one_line_diff(&mut pane);
        pane.step_pick(true, false, DiffMode::Unified);
        assert!(pane.pick().is_some());
        viewed(&mut pane, "a.rs");
        assert!(pane.collapsed());
        assert_eq!(pane.pick(), None);
        assert_eq!(pane.step_pick(true, false, DiffMode::Unified), None);
        assert_eq!(pane.pick(), None);
    }

    #[test]
    fn a_card_brought_on_screen_opens_its_viewed_file() {
        let line = LineRef {
            old: None,
            new: Some(1),
        };
        let anchor = PrAnchor {
            old_path: "a.rs".into(),
            new_path: "a.rs".into(),
            start: line,
            end: line,
            start_at: None,
            end_at: None,
        };
        let mut pane = loaded_pane();
        pane.section = Section::Files;
        viewed(&mut pane, "a.rs");
        assert!(pane.collapsed());
        pane.go_to_draft(Some(&anchor));
        assert!(!pane.collapsed(), "a draft");
        let mut pane = loaded_pane();
        pane.section = Section::Files;
        viewed(&mut pane, "a.rs");
        pane.bring_thread("t1");
        assert!(!pane.collapsed(), "a thread");
    }

    #[test]
    fn a_click_picks_the_other_end_up_for_the_arrows() {
        let mut pane = loaded_pane();
        answer_lines(&mut pane);
        let new = |n| LineRef {
            old: None,
            new: Some(n),
        };
        // Up from line 3: the first line of the pick is the one that moves.
        pane.pick_line(new(3), false);
        pane.step_pick(false, true, DiffMode::Unified);
        // Clicked anew, then Shift+click down: the last line moves.
        pane.pick_line(new(1), false);
        pane.pick_line(new(2), true);
        pane.step_pick(true, true, DiffMode::Unified);
        let pick = pane.pick().unwrap();
        assert_eq!((pick.start.number(), pick.end.number()), (1, 3));
    }

    #[test]
    fn the_picked_line_places_the_moved_draft_once() {
        let mut pane = loaded_pane();
        answer_lines(&mut pane);
        let draft = Ulid::from_parts(3, 3);
        pane.section = Section::Files;
        pane.placing = Some(draft);
        assert_eq!(pane.place_picked(), None, "nothing picked yet");
        assert_eq!(pane.placing, Some(draft));
        pane.step_pick(true, false, DiffMode::Unified);
        let (id, anchor, _, head) = pane.place_picked().unwrap();
        assert_eq!(
            (id, anchor.new_path.as_str(), head.as_str()),
            (draft, "a.rs", "h1")
        );
        assert_eq!((pane.placing, pane.pick()), (None, None));
    }

    /// Three added lines in the diff of the selected file.
    fn answer_lines(pane: &mut PrPane) {
        let key = pane.diff_due().unwrap();
        pane.ask_diff(key.clone());
        let line = |n| DiffLine {
            kind: DiffLineKind::Add,
            text: "x".into(),
            old_line: None,
            new_line: Some(n),
            no_newline: false,
            crlf: false,
        };
        let shown = git_view::Shown::new(FileDiff {
            path: key.path.clone(),
            old_path: None,
            binary: false,
            too_large: false,
            added: 3,
            removed: 0,
            hunks: vec![Hunk {
                old_start: 0,
                old_lines: 0,
                new_start: 1,
                new_lines: 3,
                header: String::new(),
                lines: vec![line(1), line(2), line(3)],
            }],
        });
        assert!(pane.diff_loaded(key, Ok(Rc::new(shown))));
    }

    #[test]
    fn a_sliver_of_a_card_is_not_on_screen() {
        // A row 28 high in a view from 0 to 500.
        assert!(visible_enough(100.0, 128.0, 0.0, 500.0));
        assert!(!visible_enough(498.0, 526.0, 0.0, 500.0));
        assert!(!visible_enough(-26.0, 2.0, 0.0, 500.0));
        assert!(visible_enough(480.0, 508.0, 0.0, 500.0));
        // A long text needs a line of it, not the whole.
        assert!(visible_enough(486.0, 900.0, 0.0, 500.0));
        // A short one is seen when all of it is.
        assert!(visible_enough(10.0, 18.0, 0.0, 500.0));
        assert!(!visible_enough(498.0, 506.0, 0.0, 500.0));
    }

    #[test]
    fn leaving_the_files_ends_placing() {
        let mut pane = loaded_pane();
        answer_lines(&mut pane);
        pane.section = Section::Files;
        pane.placing = Some(Ulid::from_parts(3, 3));
        pane.step_pick(true, false, DiffMode::Unified);
        pane.set_section(Section::Overview);
        assert_eq!(pane.placing, None);
        assert_eq!(pane.place_picked(), None);
        // Also when something else than the tabs left the Files: no line is on screen.
        pane.section = Section::Files;
        pane.placing = Some(Ulid::from_parts(3, 3));
        pane.section = Section::Overview;
        assert_eq!(pane.place_picked(), None);
    }

    #[test]
    fn fold_takes_the_topmost_resolved_card_on_screen_and_then_the_next_one() {
        let thread = |id, resolved| on_line(id, "a.rs", resolved);
        // Listed in another order than they stand on screen.
        let all = [
            thread("open", false),
            thread("away", true),
            thread("low", true),
            thread("high", true),
        ];
        let top = |id: &str| match id {
            "open" => Some(0.0),
            "high" => Some(10.0),
            "low" => Some(200.0),
            _ => None,
        };
        let got = |field, picked, last| {
            fold_target(field, picked, &all, top, last).map(|t| t.id.as_str())
        };
        assert_eq!(got(None, Some(&all[0]), None), Ok("high"));
        assert_eq!(got(None, None, Some("high")), Ok("low"));
        assert_eq!(got(None, None, Some("low")), Ok("high"));
        assert_eq!(got(None, None, Some("away")), Ok("high"));
        // The reply field being typed in says which one; an off-screen pick does not.
        assert_eq!(got(Some(&all[1]), None, None), Ok("away"));
        assert_eq!(got(None, Some(&all[1]), None), Ok("high"));
        let none = |_: &str| None;
        let got = |picked| fold_target(None, picked, &all, none, None).map(|t| t.id.as_str());
        assert_eq!(got(Some(&all[1])), Ok("away"));
        assert_eq!(got(Some(&all[0])), Err(NOT_RESOLVED));
        assert_eq!(got(None), Err(NO_THREAD));
    }

    #[test]
    fn show_all_changes_says_why_it_does_nothing() {
        let at = RepoRef {
            project_id: Ulid::from_parts(1, 1),
            repo: String::new(),
        };
        assert_eq!(PrPane::new(pr(12), at).show_all_refused(), Some(NOT_LOADED));
        let mut pane = loaded_pane();
        assert_eq!(pane.show_all_refused(), Some(ALL_SHOWN));
        pane.show(Target::Commit("c1".into()));
        assert_eq!(pane.show_all_refused(), None);
    }

    #[test]
    fn a_viewed_mark_of_the_host_takes_the_pick() {
        let mut pane = loaded_pane();
        answer_lines(&mut pane);
        pane.step_pick(true, false, DiffMode::Unified);
        let mut listed = files(&["a.rs", "b.rs"]);
        listed.viewed = vec!["a.rs".into()];
        let serial = pane.ask_files();
        pane.files_loaded(serial, Ok(listed));
        assert!(pane.collapsed());
        assert_eq!(pane.pick(), None);
    }
}
