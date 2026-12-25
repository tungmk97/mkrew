//! Meeting panes (ADR 0132): the Shell's state per Meeting leaf, the daemon calls that fill it
//! (`meeting.list`, `meeting.get`), and what opening, renaming, deleting and closing do.

use std::cell::Cell;
use std::rc::Rc;

use gpui::PromptLevel;
use mkrew_core::settings::MeetingSettings;
use mkrew_protocol::{
    AudioDevices, ErrorCode, Meeting, MeetingDetail, MeetingInfoParams, MeetingListParams,
    MeetingProbeParams, MeetingRef, MeetingSetKeyParams, MeetingSetParams, MeetingSource,
    MeetingStartParams, MeetingState, MeetingStatus, NO_MEETING_LIVE, Secret, SourceState,
};
use mkrew_ui::db_view::{self, Failure};
use mkrew_ui::meeting_view::{
    self, Choices, Focus, Listed, Notes, Page, ProbeStep, ProbeWanted, Retry, Setup, Summary,
    Transcript, Work,
};
use mkrew_ui::tsp::RowChange;

use crate::*;

/// One Meeting pane's state, keyed by its leaf id in `Shell.meetings`.
pub(crate) struct MeetingUi {
    /// The workspace whose tabs hold the pane.
    pub(crate) project: Ulid,
    pub(crate) page: Page,
    /// The pane's keyboard: every key of the pane arrives here, and `field` says which field
    /// gets it.
    pub(crate) focus: FocusHandle,
    pub(crate) field: Focus,
    /// The field the pane was last drawn with: see [`Shell::render_meeting_pane`].
    pub(crate) typed_in: Cell<Focus>,
    pub(crate) search: Input,
    /// Bumped by every search and list read; a timer or answer of an older one does nothing.
    pub(crate) search_serial: u64,
    /// The last answer of `meeting.list`; `None` until the first one.
    pub(crate) list: Option<Listed>,
    /// The list row the keyboard is on.
    pub(crate) cursor: Option<usize>,
    pub(crate) list_scroll: UniformListScrollHandle,
    pub(crate) setup: Option<Setup>,
    /// The form's text fields are Tab stops of their own, between its buttons.
    pub(crate) title_focus: FocusHandle,
    pub(crate) key_focus: FocusHandle,
    /// Bumped when the form is left: a late answer for it does nothing.
    setup_serial: u64,
    /// Ends the older probe loop.
    probe_serial: u64,
    /// The form listens: a probe loop runs.
    probing: bool,
    /// "Replace API key": the keyboard goes back there when the block closes.
    pub(crate) replace_focus: FocusHandle,
    pub(crate) setup_scroll: ScrollHandle,
    pub(crate) setup_drag: scrollbar::Drag,
    pub(crate) open: Option<OpenMeeting>,
    /// The daemon connection was replaced: `sync_meetings` reads the page again.
    restart: bool,
}

/// The meeting a pane shows.
pub(crate) struct OpenMeeting {
    /// Only `id` is sure until `notes.is_ready()`, which says the meeting was read.
    pub(crate) meeting: Meeting,
    pub(crate) transcript: Transcript,
    pub(crate) notes: Notes,
    /// Bumped by every edit of the notes: an older save timer does nothing.
    pub(crate) notes_serial: u64,
    pub(crate) notes_scroll: ScrollHandle,
    pub(crate) notes_drag: scrollbar::Drag,
    /// A key wrote or moved the caret: the next frame scrolls it into sight.
    pub(crate) notes_reveal: Rc<Cell<bool>>,
    /// The pane's width when it was last drawn.
    pub(crate) drawn_width: Cell<f32>,
    /// One item per row, and one for the text that is not final.
    pub(crate) rows: gpui::ListState,
    /// The height of the lines over the list; its first row keeps that much above itself.
    pub(crate) room: Rc<Cell<gpui::Pixels>>,
    /// What the rows' heights were measured with: the columns, the font and its size.
    pub(crate) drawn: Cell<Option<(bool, SharedString, gpui::Pixels)>>,
    pub(crate) rows_drag: scrollbar::Drag,
    pub(crate) title: Option<Input>,
    /// A narrow pane shows the notes tab.
    pub(crate) notes_tab: bool,
    /// A finished meeting shows its summary in place of the transcript.
    pub(crate) summary_tab: bool,
    pub(crate) summary: Summary,
    pub(crate) summary_scroll: ScrollHandle,
    pub(crate) summary_drag: scrollbar::Drag,
    /// The audio file.
    pub(crate) recording: Option<String>,
    /// The cell with a text selection: row `seq`, the Vietnamese column, the cell's text.
    pub(crate) selecting: Option<(u32, bool, Input)>,
    /// Why the last read failed.
    pub(crate) error: Option<String>,
    /// When a failed read is tried again.
    pub(crate) retry: Retry,
    /// The devices to pick from, when the live meeting's device is gone.
    pub(crate) devices: Option<AudioDevices>,
    /// The meeting was deleted while the pane showed it.
    pub(crate) gone: bool,
    /// The search it was opened from, lowercase: its words are marked in the transcript.
    pub(crate) find: Option<String>,
}

impl OpenMeeting {
    fn new(meeting: Meeting) -> Self {
        OpenMeeting {
            meeting,
            transcript: Transcript::default(),
            notes: Notes::default(),
            notes_serial: 0,
            notes_scroll: ScrollHandle::new(),
            notes_drag: scrollbar::Drag::default(),
            notes_reveal: Rc::default(),
            drawn_width: Cell::new(0.0),
            rows: new_rows(false),
            room: Rc::default(),
            drawn: Cell::new(None),
            rows_drag: scrollbar::Drag::default(),
            title: None,
            notes_tab: false,
            summary_tab: false,
            summary: Summary::default(),
            summary_scroll: ScrollHandle::new(),
            summary_drag: scrollbar::Drag::default(),
            recording: None,
            selecting: None,
            error: None,
            retry: Retry::default(),
            devices: None,
            gone: false,
            find: None,
        }
    }

    /// After a full read; a reader who scrolled up stays at the row on top.
    fn reset_rows(&mut self) {
        let count = self.transcript.rows().len() + 1;
        let (top, following) = (
            self.rows.logical_scroll_top(),
            self.rows.is_following_tail(),
        );
        self.rows.reset(count);
        if following {
            self.rows.set_follow_mode(gpui::FollowMode::Tail);
        } else if top.item_ix < count {
            self.rows.scroll_to(top);
        }
    }

    /// Tells the list what an update changed.
    pub(crate) fn tell_rows(&self, changes: Vec<RowChange>) {
        for change in changes {
            match change {
                RowChange::Splice { range, count } => self.rows.splice(range, count),
                RowChange::Remeasure(ix) => self.rows.remeasure_items(ix..ix + 1),
            }
        }
        let tail = self.transcript.rows().len();
        self.rows.remeasure_items(tail..tail + 1);
    }
}

fn new_rows(follow: bool) -> gpui::ListState {
    // Rows that were never drawn count as no height, and gpui lays out only the overdraw beyond
    // the view. With more overdraw than a view is high, a page of scrolling stays among rows
    // that have their height.
    let rows = gpui::ListState::new(
        1,
        gpui::ListAlignment::Top,
        px(theme::MEETING_LIST_OVERDRAW),
    );
    if follow {
        rows.set_follow_mode(gpui::FollowMode::Tail);
    }
    rows
}

impl Shell {
    /// Meetings need this computer's sound: Windows, and not a remote machine's window.
    pub(crate) fn meetings_available(&self) -> bool {
        cfg!(windows) && !self.target.is_machine()
    }

    /// Whether pane `key` draws the transcript of the live meeting.
    pub(crate) fn shows_live_meeting(&self, key: &PaneKey) -> bool {
        let PaneKey::Meeting(id) = key else {
            return false;
        };
        (self.meetings.get(id))
            .and_then(|ui| ui.open.as_ref())
            .is_some_and(|open| self.live.is_live(open.meeting.id))
    }

    /// The Meeting pane that has the focus of `window`.
    pub(crate) fn focused_meeting(&self, window: &Window) -> Option<Ulid> {
        match self.focused_key(window)? {
            PaneKey::Meeting(id) => Some(id),
            _ => None,
        }
    }

    /// What the tab and the drag chip of pane `id` say: its meeting's title.
    pub(crate) fn meeting_title(&self, id: Ulid) -> &str {
        (self.meetings.get(&id))
            .and_then(|ui| ui.open.as_ref())
            .map(|open| open.meeting.title.as_str())
            .filter(|title| !title.is_empty())
            .unwrap_or("Meeting")
    }

    pub(crate) fn new_meeting_pane(
        &mut self,
        meeting: Option<Ulid>,
        at: Option<(Ulid, PaneKey, Edge)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.place_meeting_leaf(Leaf::meeting(meeting), at, None, window, cx);
    }

    fn place_meeting_leaf(
        &mut self,
        leaf: Leaf,
        at: Option<(Ulid, PaneKey, Edge)>,
        project: Option<Ulid>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project_id) = (at.as_ref().map(|(project, ..)| *project))
            .or(project)
            .or_else(|| self.tab_scope(window).map(|(project, _)| project))
            .or(self.workspace_in(window))
        else {
            return;
        };
        let place = match at {
            Some((_, key, edge)) => documents::Place::Split(key, edge),
            None => {
                if !self.acts_here(project_id, window) {
                    return self.in_workspace(project_id, window, cx, move |shell, window, cx| {
                        shell.place_meeting_leaf(leaf, None, Some(project_id), window, cx);
                    });
                }
                self.views.insert(project_id, View::Terminals);
                if self.workspace_in(window) != Some(project_id) {
                    self.activate_workspace(self.space_host(window), project_id, window, cx);
                }
                documents::Place::NewTab
            }
        };
        self.place_leaf(project_id, leaf, place, window, cx);
        cx.notify();
    }

    /// The meeting commands (the keymap's and the palette's).
    pub(crate) fn meeting_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.meetings_available() {
            return;
        }
        match command {
            Command::MeetingOpen => self.open_meeting_pane(window, cx),
            Command::MeetingToggle if self.live.live().is_some() => {
                self.ask_end_meeting(window, cx);
            }
            Command::MeetingToggle => match self.focused_meeting(window) {
                Some(id) => self.show_meeting_setup(id, window, cx),
                None => {
                    // The pane's state is made once its leaf is in the layout.
                    let leaf = Leaf::meeting(None);
                    if let PaneKey::Meeting(id) = leaf.key() {
                        self.meeting_setup = Some(id);
                    }
                    self.place_meeting_leaf(leaf, None, None, window, cx);
                }
            },
            Command::MeetingStamp => {
                if let Some(id) = self.focused_meeting(window) {
                    self.stamp_meeting_notes(id, window, cx);
                }
            }
            Command::MeetingKeywords => {
                let pane = self.focused_meeting(window);
                let project = (pane.and_then(|id| self.meetings.get(&id)))
                    .map(|ui| ui.project)
                    .or_else(|| self.tab_scope(window).map(|(project, _)| project))
                    .or_else(|| self.workspace_in(window));
                if let Some(project) = project {
                    self.open_meeting_keywords(project, pane, None, window, cx);
                }
            }
            _ => {}
        }
    }

    /// Brings a Meeting pane of the shown workspace forward, or opens one.
    fn open_meeting_pane(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let project = (self.tab_scope(window).map(|(project, _)| project))
            .or_else(|| self.workspace_in(window));
        let pane = (self.meetings.iter())
            .filter(|(_, ui)| Some(ui.project) == project)
            // The live one first, then the oldest pane: the same one every time.
            .min_by_key(|(id, ui)| {
                let live =
                    (ui.open.as_ref()).is_some_and(|open| self.live.is_live(open.meeting.id));
                (!live, **id)
            })
            .map(|(id, _)| *id);
        match (project, pane) {
            (Some(project), Some(pane)) => self.show_meeting_pane(project, pane, window, cx),
            _ => self.new_meeting_pane(None, None, window, cx),
        }
    }

    /// The title bar chip: the live meeting in its workspace, in the pane that shows it or a
    /// new one.
    pub(crate) fn open_live_meeting(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(live) = self.live.live() else {
            return;
        };
        let (meeting, project) = (live.meeting.id, live.meeting.project_id);
        // Its layout may hold a pane of it already: wait for the tabs.
        if !self.tabs.contains_key(&project) {
            self.meeting_reveal = Some(project);
            if !self.acts_here(project, window) {
                return self.in_workspace(project, window, cx, |_, _, _| {});
            }
            self.views.insert(project, View::Terminals);
            self.activate_workspace(self.space_host(window), project, window, cx);
            return;
        }
        let pane = (self.meetings.iter())
            .filter(|(_, ui)| {
                ui.project == project
                    && (ui.open.as_ref()).is_some_and(|open| open.meeting.id == meeting)
            })
            .map(|(id, _)| *id)
            .min();
        match pane {
            Some(pane) => self.show_meeting_pane(project, pane, window, cx),
            None => {
                let leaf = Leaf::meeting(Some(meeting));
                self.place_meeting_leaf(leaf, None, Some(project), window, cx);
            }
        }
    }

    /// Selects the workspace and the tab of `pane` and gives it the keyboard.
    fn show_meeting_pane(
        &mut self,
        project: Ulid,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = PaneKey::Meeting(pane);
        let detached = (self.tabs.get(&project))
            .and_then(|tabs| tabs.tab_with(&key))
            .is_some_and(|tab| self.is_detached_tab(project, tab.id));
        if !detached {
            if !self.acts_here(project, window) {
                return self.in_workspace(project, window, cx, move |shell, window, cx| {
                    shell.show_meeting_pane(project, pane, window, cx);
                });
            }
            self.views.insert(project, View::Terminals);
            if self.workspace_in(window) != Some(project) {
                self.activate_workspace(self.space_host(window), project, window, cx);
            }
        }
        self.show_pane(project, &key, window, cx);
        if !detached && let Some(ui) = self.meetings.get(&pane) {
            window.focus(&ui.focus, cx);
        }
        cx.notify();
    }

    /// Every Meeting leaf of every layout has its state, and only those. A new pane reads the
    /// page its leaf names; after a new daemon connection every pane reads its page again.
    pub(crate) fn sync_meetings(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.meetings_available() {
            return;
        }
        let mut leaves: HashMap<Ulid, (Ulid, Option<Ulid>)> = HashMap::new();
        for (project, tabs) in &self.tabs {
            // Tabs still loading list no leaves yet: their panes keep their state.
            if self.loading_tabs.contains(project) {
                continue;
            }
            for tab in tabs.tabs() {
                let Some(layout) = tab.layout() else { continue };
                for key in tab.keys() {
                    if let (PaneKey::Meeting(id), Some(Leaf::Meeting { meeting, .. })) =
                        (&key, layout.leaf_of(&key))
                    {
                        leaves.insert(*id, (*project, *meeting));
                    }
                }
            }
        }
        let (tabs, loading) = (&self.tabs, &self.loading_tabs);
        let gone: Vec<Ulid> = (self.meetings.iter())
            .filter(|(id, ui)| {
                db_view::pane_is_gone(
                    leaves.contains_key(id),
                    tabs.contains_key(&ui.project),
                    loading.contains(&ui.project),
                )
            })
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            self.save_meeting_notes(id, cx);
            self.leave_meeting_setup(id, cx);
            self.meetings.remove(&id);
        }
        for (id, (project, shown)) in leaves {
            if let Some(ui) = self.meetings.get_mut(&id) {
                ui.project = project;
                if std::mem::take(&mut ui.restart) {
                    self.read_meeting_page(id, window, cx);
                    self.read_keyword_count(project, cx);
                }
                continue;
            }
            let setup = self.meeting_setup.take_if(|wanted| *wanted == id).is_some();
            let (page, open) = match shown {
                _ if setup => (Page::Setup, None),
                None => (Page::List, None),
                Some(meeting) => (
                    Page::Meeting(meeting),
                    Some(OpenMeeting::new(unread(meeting, project))),
                ),
            };
            self.meetings.insert(
                id,
                MeetingUi {
                    project,
                    page,
                    focus: cx.focus_handle(),
                    field: Focus::None,
                    typed_in: Cell::default(),
                    search: Input::default(),
                    search_serial: 0,
                    list: None,
                    cursor: None,
                    list_scroll: UniformListScrollHandle::new(),
                    setup: None,
                    title_focus: cx.focus_handle().tab_stop(true),
                    key_focus: cx.focus_handle().tab_stop(true),
                    setup_serial: 0,
                    probe_serial: 0,
                    probing: false,
                    replace_focus: cx.focus_handle().tab_stop(true),
                    setup_scroll: ScrollHandle::new(),
                    setup_drag: scrollbar::Drag::default(),
                    open,
                    restart: false,
                },
            );
            self.read_meeting_page(id, window, cx);
            // Read again for each new pane: another client may have changed them.
            self.read_keyword_count(project, cx);
        }
        self.sync_meeting_probes(window, cx);
    }

    /// A new daemon connection: the next `sync_meetings` reads every pane again.
    pub(crate) fn restart_meetings(&mut self) {
        self.live.clear_level();
        for ui in self.meetings.values_mut() {
            ui.restart = true;
            // Answers of the dead connection are stale.
            ui.search_serial += 1;
            ui.setup_serial += 1;
            ui.probe_serial += 1;
            ui.probing = false;
            if let Some(setup) = &mut ui.setup {
                setup.busy = None;
            }
        }
    }

    fn read_meeting_page(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.meetings.get_mut(&id) else {
            return;
        };
        match ui.page {
            Page::List => self.load_meeting_list(id, window, cx),
            Page::Meeting(meeting) => {
                if let Some(open) = &mut ui.open {
                    open.transcript.settle();
                }
                self.load_meeting(id, meeting, window, cx);
            }
            Page::Setup if ui.setup.is_none() => self.open_meeting_setup(id, window, cx),
            // A new connection: the form stays, what the daemon told it is asked again.
            Page::Setup => {
                self.refresh_meeting_status(window, cx);
                self.load_meeting_devices(id, window, cx);
            }
        }
    }

    /// Reads the list of the pane's workspace; a newer search drops this answer.
    pub(crate) fn load_meeting_list(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(ui) = self.meetings.get_mut(&id) else {
            return;
        };
        ui.search_serial += 1;
        let serial = ui.search_serial;
        let query = ui.search.as_str().trim().to_owned();
        let call = connection.call::<Vec<Meeting>>(Request::MeetingList(MeetingListParams {
            project_id: ui.project,
            query: (!query.is_empty()).then(|| query.clone()),
        }));
        cx.spawn_in(window, async move |this, cx| {
            let result = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                if let Some(ui) =
                    (shell.meetings.get_mut(&id)).filter(|ui| ui.search_serial == serial)
                {
                    let listed = Listed { query, result };
                    ui.cursor = meeting_view::list_cursor(ui.list.as_ref(), &listed, ui.cursor);
                    if ui.cursor == Some(0) {
                        ui.list_scroll.scroll_to_item(0, gpui::ScrollStrategy::Top);
                    }
                    ui.list = Some(listed);
                    shell.notify_meeting_panes(cx);
                }
            });
        })
        .detach();
    }

    /// The typed search changed: read the list once the typing stops.
    pub(crate) fn meeting_search_edited(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.meetings.get_mut(&id) else {
            return;
        };
        ui.search_serial += 1;
        let serial = ui.search_serial;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(theme::DB_FILTER_DELAY).await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if (shell.meetings.get(&id)).is_some_and(|ui| ui.search_serial == serial) {
                    shell.load_meeting_list(id, window, cx);
                }
            });
        })
        .detach();
    }

    /// `Try again` of a meeting that could not be read: said again if it fails again.
    pub(crate) fn retry_meeting(
        &mut self,
        id: Ulid,
        meeting: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let open = (self.meetings.get_mut(&id)).and_then(|ui| ui.open.as_mut());
        if let Some(open) = open {
            open.error = None;
            cx.notify();
        }
        self.load_meeting(id, meeting, window, cx);
    }

    /// Reads a meeting into the pane; also after a gap in its updates.
    pub(crate) fn load_meeting(
        &mut self,
        id: Ulid,
        meeting: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(open) = (self.meetings.get_mut(&id)).and_then(|ui| ui.open.as_mut()) else {
            return;
        };
        open.retry.started();
        let serial = open.transcript.start_load();
        let summary_serial = open.summary.serial();
        let call = connection.request(Request::MeetingGet(MeetingRef { id: meeting }));
        cx.spawn_in(window, async move |this, cx| {
            let detail = db_view::reply_of::<MeetingDetail>(call.await);
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                // Notes that another pane holds, or that still wait for the daemon, are newer
                // than the stored ones.
                let held = (shell.meetings.iter())
                    .filter(|(pane, _)| **pane != id)
                    .filter_map(|(_, ui)| ui.open.as_ref())
                    .find(|open| open.meeting.id == meeting && open.notes.is_ready())
                    .map(|open| open.notes.field.text().to_owned())
                    .or_else(|| shell.meeting_outbox.text(meeting).map(str::to_owned));
                let open = (shell.meetings.get_mut(&id)).and_then(|ui| ui.open.as_mut());
                let Some(open) = open.filter(|open| open.meeting.id == meeting) else {
                    return;
                };
                match detail {
                    Ok(detail) => {
                        let first = !open.notes.is_ready();
                        if !open.transcript.loaded(serial, detail.segments) {
                            return;
                        }
                        open.error = None;
                        open.meeting = detail.meeting;
                        open.recording = detail.recording;
                        (open.summary).loaded(summary_serial, detail.summary, detail.summarizing);
                        open.notes.loaded(held.unwrap_or(detail.notes));
                        open.reset_rows();
                        // A live meeting opens at its end, a finished one at its start;
                        // a search at the first row it found.
                        let found = (open.find.as_deref()).filter(|_| first).and_then(|find| {
                            meeting_view::first_match(open.transcript.rows(), find)
                        });
                        // Only the title or the notes matched: nothing is marked, so
                        // there is no step for Esc to go back.
                        if first && found.is_none() {
                            open.find = None;
                        }
                        if let Some(row) = found {
                            open.rows.scroll_to(gpui::ListOffset {
                                item_ix: row,
                                offset_in_item: px(0.),
                            });
                        } else if first && open.meeting.state == MeetingState::Live {
                            open.rows.set_follow_mode(gpui::FollowMode::Tail);
                        }
                    }
                    Err(Failure { code, message }) => {
                        if !open.transcript.load_failed(serial) {
                            return;
                        }
                        if code == Some(ErrorCode::NotFound) {
                            open.gone = true;
                        } else {
                            open.error = Some(message);
                            open.retry.failed(Instant::now());
                        }
                    }
                }
                // The tab's title comes from the meeting: the whole window, not the pane only.
                cx.notify();
            });
        })
        .detach();
    }

    /// Redraws the Meeting panes only: levels come 5 times per second, and a notify of `Shell`
    /// would paint every terminal with them (ADR 0118).
    pub(crate) fn notify_meeting_panes(&self, cx: &mut Context<'_, Self>) {
        self.notify_meeting_panes_where(cx, |_| true);
    }

    /// The panes with a meter that a level moves: the live meeting's, or the forms' while
    /// none is live (a probe).
    fn notify_meter_panes(&self, cx: &mut Context<'_, Self>) {
        let live = self.live.live().map(|live| live.meeting.id);
        self.notify_meeting_panes_where(cx, |ui| match live {
            Some(live) => (ui.open.as_ref()).is_some_and(|open| open.meeting.id == live),
            None => ui.setup.is_some(),
        });
    }

    pub(super) fn notify_meeting_panes_where(
        &self,
        cx: &mut Context<'_, Self>,
        wanted: impl Fn(&MeetingUi) -> bool,
    ) {
        let views: Vec<_> = (self.pane_views.borrow().iter())
            .filter(|(slot, _)| {
                matches!(slot.key, PaneKey::Meeting(id) if self.meetings.get(&id).is_some_and(&wanted))
            })
            .map(|(_, view)| view.clone())
            .collect();
        for view in views {
            view.update(cx, |_, cx| cx.notify());
        }
    }

    /// Shows `meeting` in `pane` and remembers it in the layout.
    pub(crate) fn open_meeting(
        &mut self,
        pane: Ulid,
        meeting: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.save_meeting_notes(pane, cx);
        self.leave_meeting_setup(pane, cx);
        let Some(ui) = self.meetings.get_mut(&pane) else {
            return;
        };
        let listed =
            (ui.list.as_ref()).and_then(|list| list.meetings().iter().find(|m| m.id == meeting));
        let known = listed
            .cloned()
            .unwrap_or_else(|| unread(meeting, ui.project));
        ui.page = Page::Meeting(meeting);
        ui.field = Focus::None;
        ui.open = Some(OpenMeeting::new(known));
        self.save_meeting_leaf(pane, Some(meeting), window, cx);
        self.load_meeting(pane, meeting, window, cx);
        self.keep_meeting_keyboard(pane, window, cx);
        cx.notify();
    }

    /// A row of the list was opened: what was searched for is marked in it.
    pub(crate) fn open_listed_meeting(
        &mut self,
        pane: Ulid,
        meeting: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let find = (self.meetings.get(&pane))
            .and_then(|ui| ui.list.as_ref())
            .filter(|list| !list.query.is_empty())
            .map(|list| list.query.to_lowercase());
        self.open_meeting(pane, meeting, window, cx);
        let open = (self.meetings.get_mut(&pane)).and_then(|ui| ui.open.as_mut());
        if let Some(open) = open {
            open.find = find;
        }
    }

    /// Back to the list of the pane, which is read again.
    pub(crate) fn show_meeting_list(
        &mut self,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.end_meeting_title(pane, true, window, cx);
        self.save_meeting_notes(pane, cx);
        self.leave_meeting_setup(pane, cx);
        let Some(ui) = self.meetings.get_mut(&pane) else {
            return;
        };
        ui.page = Page::List;
        ui.field = Focus::None;
        ui.open = None;
        self.save_meeting_leaf(pane, None, window, cx);
        self.load_meeting_list(pane, window, cx);
        self.keep_meeting_keyboard(pane, window, cx);
        cx.notify();
    }

    /// The New meeting form.
    pub(crate) fn show_meeting_setup(
        &mut self,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let focused = self.focused_meeting(window) == Some(pane);
        // A form that is there keeps what was typed.
        if let Some(ui) = (self.meetings.get(&pane)).filter(|ui| ui.setup.is_some()) {
            if focused {
                window.focus(&ui.title_focus, cx);
                cx.notify();
            }
            return;
        }
        self.end_meeting_title(pane, true, window, cx);
        self.save_meeting_notes(pane, cx);
        let Some(ui) = self.meetings.get_mut(&pane) else {
            return;
        };
        ui.page = Page::Setup;
        ui.field = Focus::None;
        ui.open = None;
        if focused {
            window.focus(&ui.title_focus, cx);
        }
        self.save_meeting_leaf(pane, None, window, cx);
        self.open_meeting_setup(pane, window, cx);
        cx.notify();
    }

    /// The control of a Meeting pane that had the keyboard is gone (End, a problem's button, a
    /// page): its pane takes it back. Nothing else moves the keyboard after a change nobody at
    /// this window asked for: a field, the palette and a prompt keep it.
    pub(crate) fn restore_meeting_keyboard(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if window.has_active_prompt() {
            return;
        }
        let Some(target) = window.focus_lost_restore_target(cx) else {
            return;
        };
        let pane = (self.meetings.values())
            .find(|ui| ui.focus == target || ui.focus.contains(&target, window));
        if let Some(ui) = pane {
            window.focus(&ui.focus, cx);
        }
    }

    /// What has the keyboard inside the pane may stay on screen after the user turned it to
    /// another page (the back arrow), or go with End: the pane takes it.
    pub(crate) fn keep_meeting_keyboard(
        &self,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !window.has_active_prompt()
            && let Some(ui) = self.meetings.get(&pane)
            && ui.focus.contains_focused(window, cx)
        {
            window.focus(&ui.focus, cx);
        }
    }

    fn save_meeting_leaf(
        &mut self,
        pane: Ulid,
        shown: Option<Ulid>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project) = self.meetings.get(&pane).map(|ui| ui.project) else {
            return;
        };
        let write = self.tabs.get_mut(&project).and_then(|tabs| {
            tabs.update_leaf(&PaneKey::Meeting(pane), |leaf| {
                if let Leaf::Meeting { meeting, .. } = leaf {
                    *meeting = shown;
                }
            })
        });
        if let Some(write) = write {
            self.save_layout(project, write, window, cx);
        }
    }

    /// Puts the caret into the title of the shown meeting, all of it selected.
    pub(crate) fn edit_meeting_title(
        &mut self,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.meetings.get_mut(&pane) else {
            return;
        };
        let Some(open) = ui.open.as_mut().filter(|open| open.notes.is_ready()) else {
            return;
        };
        let mut title = Input::from(open.meeting.title.as_str());
        title.select_all();
        open.title = Some(title);
        ui.field = Focus::Title;
        window.focus(&ui.focus, cx);
        cx.notify();
    }

    /// Ends a title edit; `save` keeps a changed, non-empty title.
    pub(crate) fn end_meeting_title(
        &mut self,
        pane: Ulid,
        save: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.meetings.get_mut(&pane) else {
            return;
        };
        let Some(open) = ui.open.as_mut() else {
            return;
        };
        // Without the daemon the typed title stays in its field: it is not thrown away.
        let typed = open.title.as_ref().map(|input| input.as_str().trim());
        let changed = typed.is_some_and(|t| !t.is_empty() && t != open.meeting.title);
        if save && changed && self.connection.is_none() {
            self.connected_or_toast(cx);
            return;
        }
        let Some(input) = open.title.take() else {
            return;
        };
        let meeting = open.meeting.id;
        ui.field = Focus::None;
        cx.notify();
        let title = input.as_str().trim();
        if !save || title.is_empty() || title == open.meeting.title {
            return;
        }
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let title = title.to_owned();
        self.rename_shown_meeting(meeting, &title);
        let call = connection.call::<()>(Request::MeetingUpdateInfo(MeetingInfoParams {
            id: meeting,
            title: Some(title),
            notes: None,
        }));
        cx.spawn_in(window, async move |this, cx| {
            if let Err(error) = call.await {
                let _ = Shell::answer(&this, cx, |shell, window, cx| {
                    shell.toast_error(format!("Cannot rename the meeting: {error:#}"), cx);
                    shell.read_meeting_page(pane, window, cx);
                });
            }
        })
        .detach();
    }

    /// Every pane says the new title at once.
    fn rename_shown_meeting(&mut self, meeting: Ulid, title: &str) {
        for ui in self.meetings.values_mut() {
            if let Some(open) = ui.open.as_mut().filter(|open| open.meeting.id == meeting) {
                title.clone_into(&mut open.meeting.title);
            }
            if let Some(Listed {
                result: Ok(list), ..
            }) = &mut ui.list
                && let Some(listed) = list.iter_mut().find(|m| m.id == meeting)
            {
                title.clone_into(&mut listed.title);
            }
        }
    }

    /// Asks, then removes a finished meeting. `pane` goes back to its list; other panes that
    /// show it say that it is gone.
    pub(crate) fn delete_meeting(
        &mut self,
        pane: Ulid,
        meeting: Ulid,
        title: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let title = meeting_view::short_title(title).into_owned();
        let answer = window.prompt(
            PromptLevel::Critical,
            &format!("Delete the meeting \"{title}\"?"),
            Some(
                "Its transcript, summary, notes and audio file go with it. Daily backups keep a \
                 copy of the text for a while.",
            ),
            &task_dialog::DELETE_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if !task_dialog::confirms_delete(answer.await.ok()) {
                return;
            }
            let connection = Shell::answer(&this, cx, |shell, _, cx| shell.connected_or_toast(cx));
            let Some(Some(connection)) = connection else {
                return;
            };
            let removed = db_view::reply_of::<()>(
                connection
                    .request(Request::MeetingRemove(MeetingRef { id: meeting }))
                    .await,
            );
            let _ = Shell::answer(&this, cx, |shell, window, cx| match removed {
                // Someone else removed it first.
                Ok(())
                | Err(Failure {
                    code: Some(ErrorCode::NotFound),
                    ..
                }) => shell.meeting_removed(pane, meeting, window, cx),
                Err(Failure { message, .. }) => {
                    shell.toast_error(format!("Cannot delete the meeting: {message}"), cx);
                }
            });
        })
        .detach();
    }

    fn meeting_removed(
        &mut self,
        pane: Ulid,
        meeting: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.meeting_outbox.forget(meeting);
        let mut lists = Vec::new();
        let mut back = false;
        for (id, ui) in &mut self.meetings {
            if let Some(Listed {
                result: Ok(list), ..
            }) = &mut ui.list
            {
                list.retain(|m| m.id != meeting);
                ui.cursor = ui.cursor.filter(|at| *at < list.len());
            }
            match ui.open.as_mut().filter(|open| open.meeting.id == meeting) {
                Some(_) if *id == pane => back = true,
                Some(open) => open.gone = true,
                None => lists.push(*id),
            }
        }
        if back {
            // Its notes go with it: nothing to send.
            if let Some(ui) = self.meetings.get_mut(&pane) {
                ui.open = None;
            }
            self.show_meeting_list(pane, window, cx);
        }
        for id in lists {
            if (self.meetings.get(&id)).is_some_and(|ui| ui.page == Page::List) {
                self.load_meeting_list(id, window, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn close_meeting_pane(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.end_meeting_title(id, true, window, cx);
        self.save_meeting_notes(id, cx);
        self.leave_meeting_setup(id, cx);
        self.meetings.remove(&id);
        // A window without meetings has leaves without state.
        let key = PaneKey::Meeting(id);
        let project = (self.tabs.iter())
            .find(|(_, tabs)| tabs.tab_with(&key).is_some())
            .map(|(project, _)| *project);
        if let Some(project) = project {
            self.remove_leaf(project, key, window, cx);
        }
    }
}

/// The New meeting form: its devices and meters, the key, and Start.
impl Shell {
    /// A fresh form with the saved choices; asks for the devices and the live meeting.
    fn open_meeting_setup(&mut self, pane: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        // A file that does not parse is listed by the palette already.
        let saved = mkrew_core::settings::load(&self.settings_file)
            .map(|settings| settings.meeting)
            .unwrap_or_default();
        let Some(ui) = self.meetings.get_mut(&pane) else {
            return;
        };
        let choices = Choices {
            output: saved.output_device,
            input: saved.input_device,
            translate: saved.translate,
            record: saved.record,
        };
        let title = chrono::Local::now().format("Meeting %H:%M").to_string();
        let mut setup = Setup::new(title, &choices);
        setup.title.select_all();
        setup.refused = self.meeting_key_refused.clone();
        setup.key_open = setup.refused.is_some();
        ui.setup = Some(setup);
        ui.setup_scroll = ScrollHandle::new();
        self.refresh_meeting_status(window, cx);
        self.load_meeting_devices(pane, window, cx);
    }

    /// Drops the form, with a typed key, and ends its meters.
    fn leave_meeting_setup(&mut self, pane: Ulid, cx: &mut Context<'_, Self>) {
        let left = (self.meetings.get_mut(&pane)).is_some_and(|ui| {
            ui.setup_serial += 1;
            ui.setup.take().is_some()
        });
        if left {
            self.stop_meeting_probe(pane, cx);
        }
    }

    /// The form of `pane` and its serial, for a request that answers later.
    fn meeting_form(&mut self, pane: Ulid) -> Option<(&mut Setup, u64)> {
        let ui = self.meetings.get_mut(&pane)?;
        Some((ui.setup.as_mut()?, ui.setup_serial))
    }

    /// Sends `request` for the form of `pane`; `done` runs only if that form is still there.
    fn meeting_form_call<T: serde::de::DeserializeOwned + 'static>(
        &mut self,
        pane: Ulid,
        request: Request,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        done: impl FnOnce(&mut Self, Result<T, String>, &mut Window, &mut Context<'_, Self>) + 'static,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some((_, serial)) = self.meeting_form(pane) else {
            return;
        };
        let call = connection.request(request);
        cx.spawn_in(window, async move |this, cx| {
            let result = db_view::reply_of::<T>(call.await).map_err(|failure| failure.message);
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if (shell.meeting_form(pane)).is_some_and(|(_, now)| now == serial) {
                    done(shell, result, window, cx);
                    shell.notify_meeting_panes(cx);
                }
            });
        })
        .detach();
    }

    /// Reads the device names and whether there is a key; the meters start, or move to the
    /// devices that are there now.
    pub(crate) fn load_meeting_devices(
        &mut self,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.meeting_form_call::<AudioDevices>(
            pane,
            Request::MeetingDevices,
            window,
            cx,
            move |shell, result, window, cx| {
                let Some((setup, _)) = shell.meeting_form(pane) else {
                    return;
                };
                let first = setup.devices.is_none();
                let restart = setup.answered(result);
                let key_only = first && setup.only_the_key_is_missing();
                // The one thing to type: the caret is there.
                if key_only
                    && let Some(ui) = shell.meetings.get(&pane)
                    && (ui.focus.is_focused(window) || ui.title_focus.is_focused(window))
                {
                    window.focus(&ui.key_focus, cx);
                }
                if restart {
                    shell.restart_meeting_probe(pane, window, cx);
                } else {
                    shell.sync_meeting_probes(window, cx);
                }
            },
        );
    }

    /// Starts and stops the forms' meters as the forms come on screen and leave it.
    pub(crate) fn sync_meeting_probes(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.meetings.values().all(|ui| ui.setup.is_none()) {
            return;
        }
        let shown = self.meetings_on_screen();
        let live = self.live.live().is_some();
        let steps: Vec<(Ulid, ProbeStep)> = (self.meetings.iter())
            .filter_map(|(id, ui)| {
                let setup = ui.setup.as_ref()?;
                let wanted = ProbeWanted {
                    on_screen: shown.contains(id),
                    ready: matches!(setup.devices, Some(Ok(_))) && setup.busy != Some(Work::Start),
                    live,
                };
                Some((*id, wanted.step(ui.probing)))
            })
            .collect();
        // Stops first: the daemon has one probe, and a stop ends whichever runs.
        for &(pane, step) in &steps {
            if step == ProbeStep::Stop {
                self.stop_meeting_probe(pane, cx);
            }
        }
        for (pane, step) in steps {
            if step == ProbeStep::Start {
                self.keep_probe(pane, window, cx);
            }
        }
    }

    /// Other devices are to be heard: what was measured goes, and a new probe starts.
    fn restart_meeting_probe(
        &mut self,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.meetings.get_mut(&pane) {
            ui.probe_serial += 1;
            ui.probing = false;
        }
        self.live.clear_level();
        self.sync_meeting_probes(window, cx);
    }

    /// Meters for the form: asks the daemon to probe the chosen devices, and again a while
    /// after each answer, until [`Self::stop_meeting_probe`] or a newer call ends it.
    // ponytail: two forms in two panes share the daemon's one probe; the newer choice wins.
    fn keep_probe(&mut self, pane: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.meetings.get_mut(&pane) else {
            return;
        };
        ui.probe_serial += 1;
        ui.probing = true;
        let serial = ui.probe_serial;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                let turn = Shell::answer(&this, cx, |shell, _, _| {
                    let ui = (shell.meetings.get(&pane)).filter(|ui| ui.probe_serial == serial)?;
                    let (output, input) = ui.setup.as_ref()?.probed();
                    let params = MeetingProbeParams {
                        output: output.to_owned(),
                        input: input.to_owned(),
                        on: true,
                    };
                    Some((shell.connection.clone()?, params))
                });
                let Some(Some((connection, params))) = turn else {
                    return;
                };
                let call = connection.request(Request::MeetingProbe(params));
                let error = db_view::reply_of::<()>(call.await)
                    .err()
                    .map(|failure| failure.message);
                let _ = Shell::answer(&this, cx, |shell, window, cx| {
                    let ui = (shell.meetings.get_mut(&pane)).filter(|u| u.probe_serial == serial);
                    if let Some(setup) = ui.and_then(|ui| ui.setup.as_mut())
                        && setup.probe_error != error
                    {
                        let failed = error.is_some();
                        setup.probe_error = error;
                        // A device that was unplugged shows in the list.
                        if failed {
                            shell.load_meeting_devices(pane, window, cx);
                        }
                        shell.notify_meeting_panes(cx);
                    }
                });
                // Levels that stop coming must not leave the meters lit.
                let mut waited = Duration::ZERO;
                while waited < theme::MEETING_PROBE_RENEW {
                    cx.background_executor()
                        .timer(theme::MEETING_STALE_TICK)
                        .await;
                    waited += theme::MEETING_STALE_TICK;
                    let _ = Shell::answer(&this, cx, |shell, _, cx| {
                        if shell.live.drop_stale(Instant::now()) {
                            shell.notify_meter_panes(cx);
                        }
                    });
                }
            }
        })
        .detach();
    }

    fn stop_meeting_probe(&mut self, pane: Ulid, cx: &mut Context<'_, Self>) {
        if let Some(ui) = self.meetings.get_mut(&pane) {
            ui.probe_serial += 1;
            ui.probing = false;
        }
        self.live.clear_level();
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let call = connection.call::<()>(Request::MeetingProbe(MeetingProbeParams {
            on: false,
            ..Default::default()
        }));
        cx.spawn(async move |_, _| {
            // Best effort: the daemon's probe ends by itself too.
            let _ = call.await;
        })
        .detach();
    }

    /// The device `name` (empty = the Windows default) for `source`.
    pub(crate) fn pick_meeting_device(
        &mut self,
        pane: Ulid,
        source: MeetingSource,
        name: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((setup, _)) = self.meeting_form(pane) else {
            return;
        };
        match source {
            MeetingSource::Client => setup.choices.output = name,
            MeetingSource::Me => setup.choices.input = name,
        }
        setup.error = None;
        setup.probe_error = None;
        self.restart_meeting_probe(pane, window, cx);
        cx.notify();
    }

    /// Stores the typed key; `then_test` tries it at once.
    pub(crate) fn save_meeting_key(
        &mut self,
        pane: Ulid,
        then_test: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((setup, _)) = self.meeting_form(pane) else {
            return;
        };
        let key = setup.key.as_str().trim().to_owned();
        if key.is_empty() || setup.busy.is_some() {
            return;
        }
        setup.busy = Some(Work::SaveKey);
        setup.tested = None;
        setup.key_saved = false;
        // A wrong key shows now, not as the call starts. One typed for a live meeting goes
        // back there instead, which says it itself.
        let then_test = then_test || setup.from_live.is_none();
        let request = Request::MeetingSetKey(MeetingSetKeyParams { key: Secret(key) });
        self.meeting_form_call::<()>(
            pane,
            request,
            window,
            cx,
            move |shell, result, window, cx| {
                let Some((setup, _)) = shell.meeting_form(pane) else {
                    return;
                };
                setup.busy = None;
                match result {
                    Ok(()) => {
                        // A new field: no undo brings the key back.
                        setup.key = Input::default();
                        setup.key_saved = true;
                        // The new key replaces the refused one for every open form.
                        shell.meeting_key_refused = None;
                        for ui in shell.meetings.values_mut() {
                            if let Some(setup) = &mut ui.setup {
                                setup.refused = None;
                            }
                        }
                        shell.notify_meeting_panes(cx);
                        shell.load_meeting_devices(pane, window, cx);
                        if then_test {
                            shell.test_meeting_key(pane, window, cx);
                        } else {
                            // The live meeting has the key now.
                            let live = shell.live.live().map(|live| live.meeting.id);
                            let back = shell
                                .meeting_form(pane)
                                .and_then(|(setup, _)| setup.returns_to(live));
                            if let Some(meeting) = back {
                                shell.open_meeting(pane, meeting, window, cx);
                            }
                        }
                    }
                    Err(error) => setup.tested = Some(Err(error)),
                }
            },
        );
        cx.notify();
    }

    /// Tries the stored key; a typed one is saved first, so that it is the one tried.
    pub(crate) fn test_meeting_key(
        &mut self,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((setup, _)) = self.meeting_form(pane) else {
            return;
        };
        if !setup.key.as_str().trim().is_empty() {
            return self.save_meeting_key(pane, true, window, cx);
        }
        if setup.busy.is_some() {
            return;
        }
        setup.busy = Some(Work::TestKey);
        setup.tested = None;
        self.meeting_form_call::<()>(
            pane,
            Request::MeetingTestKey,
            window,
            cx,
            move |shell, result, _, _| {
                if let Some((setup, _)) = shell.meeting_form(pane) {
                    setup.busy = None;
                    setup.key_tested(result);
                    // The field to fix it in is there.
                    setup.key_open |= setup.refused.is_some();
                    shell.meeting_key_refused = setup.refused.clone();
                }
            },
        );
        cx.notify();
    }

    /// Start, or nothing while the reason beside the button stands.
    pub(crate) fn start_meeting(
        &mut self,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let live = self.live.live().map(|live| live.meeting.title.clone());
        let Some(project_id) = self.meetings.get(&pane).map(|ui| ui.project) else {
            return;
        };
        let Some((setup, _)) = self.meeting_form(pane) else {
            return;
        };
        if setup.busy.is_some() || setup.refusal(live.as_deref()).is_some() {
            return;
        }
        if self.connection.is_none() {
            self.connected_or_toast(cx);
            return;
        }
        let Some((setup, _)) = self.meeting_form(pane) else {
            return;
        };
        setup.busy = Some(Work::Start);
        setup.error = None;
        let choices = setup.choices.clone();
        let params = MeetingStartParams {
            project_id,
            title: setup.title.as_str().trim().to_owned(),
            output: choices.output.clone(),
            input: choices.input.clone(),
            translate: choices.translate,
            record: choices.record,
        };
        let saved = MeetingSettings {
            output_device: choices.output,
            input_device: choices.input,
            translate: choices.translate,
            record: choices.record,
            // The form does not write it.
            recording_folder: String::new(),
        };
        if let Err(error) = mkrew_core::settings::write_meeting(&self.settings_file, &saved) {
            self.settings_write_failed("the meeting's devices", error, cx);
        }
        self.stop_meeting_probe(pane, cx);
        self.meeting_form_call::<Meeting>(
            pane,
            Request::MeetingStart(params),
            window,
            cx,
            move |shell, result, window, cx| match result {
                Ok(meeting) => shell.open_meeting(pane, meeting.id, window, cx),
                Err(error) => {
                    if let Some((setup, _)) = shell.meeting_form(pane) {
                        setup.busy = None;
                        setup.error = Some(error);
                        // A device that was unplugged shows in the list.
                        shell.load_meeting_devices(pane, window, cx);
                    }
                }
            },
        );
        cx.notify();
    }

    pub(crate) fn refresh_meeting_status(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Nowhere to show it: no chip in a remote machine's window either.
        let Some(connection) = self
            .connection
            .clone()
            .filter(|_| self.meetings_available())
        else {
            return;
        };
        let call = connection.request(Request::MeetingStatus);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(status) = db_view::reply_of::<MeetingStatus>(call.await) {
                let _ = Shell::answer(&this, cx, |shell, window, cx| {
                    shell.set_meeting_status(status, window, cx);
                });
            }
        })
        .detach();
    }

    /// `meeting.*` events, painted with the next frame: nothing waits. Only the Meeting panes
    /// are drawn again; the title bar chip's time is drawn by the 500 ms tick.
    pub(crate) fn meeting_event(
        &mut self,
        event: &Event,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.meetings_available() {
            return;
        }
        match event {
            Event::MeetingLevel(level) => {
                self.live.level(*level, Instant::now());
                self.notify_meter_panes(cx);
            }
            Event::MeetingStatus(status) => self.set_meeting_status(status.clone(), window, cx),
            Event::MeetingSummary(event) => self.meeting_summary_event(event, cx),
            Event::MeetingUpdate(update) => {
                let now = Instant::now();
                let mut again = Vec::new();
                for (pane, ui) in &mut self.meetings {
                    let Some(open) = (ui.open.as_mut()).filter(|open| open.meeting.id == update.id)
                    else {
                        continue;
                    };
                    let applied = open.transcript.apply(update.clone());
                    open.tell_rows(applied.changes);
                    if applied.gap && open.retry.allows(now) {
                        again.push(*pane);
                    }
                }
                for pane in again {
                    self.load_meeting(pane, update.id, window, cx);
                }
                let id = update.id;
                self.notify_meeting_panes_where(cx, |ui| {
                    (ui.open.as_ref()).is_some_and(|open| open.meeting.id == id)
                });
            }
            _ => {}
        }
    }

    pub(crate) fn set_meeting_status(
        &mut self,
        status: MeetingStatus,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let before = self.live.live().map(|live| live.meeting.id);
        let ended = self.live.status(status, Instant::now());
        if let Some(ended) = ended {
            self.say_if_interrupted(ended, cx);
            let mut panes = Vec::new();
            for (pane, ui) in &mut self.meetings {
                let Some(open) = ui.open.as_mut().filter(|open| open.meeting.id == ended) else {
                    continue;
                };
                open.transcript.settle();
                // Until the read says how it ended.
                open.meeting.state = MeetingState::Ended;
                open.meeting.ended_at.get_or_insert_with(status::now_ms);
                open.tell_rows(Vec::new());
                panes.push(*pane);
            }
            // The last updates may be lost, and no later one would show it.
            for pane in panes {
                self.load_meeting(pane, ended, window, cx);
            }
        }
        if before != self.live.live().map(|live| live.meeting.id) {
            let lists: Vec<Ulid> = (self.meetings.iter())
                .filter(|(_, ui)| ui.page == Page::List)
                .map(|(pane, _)| *pane)
                .collect();
            for pane in lists {
                self.load_meeting_list(pane, window, cx);
            }
        }
        // The menu of a lost device goes with the problem.
        if let Some((pane, source)) = self.meeting_menu
            && (self.meetings.get(&pane)).is_some_and(|ui| ui.setup.is_none())
            && !(self.live.live().into_iter().flat_map(|live| &live.sources))
                .any(|s| s.source == source && s.state == SourceState::DeviceLost)
        {
            self.dismiss_menus(window, cx);
        }
        self.sync_meeting_probes(window, cx);
        // The chip and the panes of every window.
        cx.notify();
    }

    /// A meeting that was live is not any more: if the recorder restarted under it, the chip
    /// would just be gone.
    fn say_if_interrupted(&mut self, meeting: Ulid, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let call = connection.request(Request::MeetingGet(MeetingRef { id: meeting }));
        cx.spawn(async move |this, cx| {
            let detail = db_view::reply_of::<MeetingDetail>(call.await);
            if let Ok(detail) = detail
                && detail.meeting.state == MeetingState::Interrupted
            {
                let _ = this.update(cx, |shell, cx| {
                    let title = meeting_view::short_title(&detail.meeting.title);
                    shell.toast_error(
                        format!(
                            "The meeting \"{title}\" was interrupted: Mkrew restarted in the background. \
                             The text up to then is saved."
                        ),
                        cx,
                    );
                });
            }
        })
        .detach();
    }

    /// The 500 ms tick: old levels go, a silent meeting is asked about, and a meeting that
    /// could not be read is read again while it is on screen.
    pub(crate) fn meeting_tick(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let now = Instant::now();
        if self.live.live().is_some() {
            if self.live.drop_stale(now) {
                self.notify_meter_panes(cx);
            }
            if self.live.ask_again(now) {
                self.refresh_meeting_status(window, cx);
            }
        }
        if self.connection.is_none() {
            return;
        }
        let due: Vec<(Ulid, Ulid)> = (self.meetings.iter_mut())
            .filter_map(|(pane, ui)| {
                let open = ui.open.as_mut()?;
                let due = open.summary.ask_again(now) || open.retry.due(now);
                due.then_some((*pane, open.meeting.id))
            })
            .collect();
        if due.is_empty() {
            return;
        }
        let shown = self.meetings_on_screen();
        for (pane, meeting) in due {
            if shown.contains(&pane) {
                self.load_meeting(pane, meeting, window, cx);
            }
        }
    }

    /// Asks first: a meeting cannot be resumed. The meeting goes on while the question stands.
    pub(crate) fn ask_end_meeting(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(meeting) = self.live.live().map(|live| live.meeting.id) else {
            return;
        };
        if self.meeting_end_out() {
            return;
        }
        // The prompt hands the keyboard back to what has it now, which may be gone by then
        // (the End button): remembered by pane.
        let held = (self.meetings.iter())
            .find(|(_, ui)| ui.focus.contains_focused(window, cx))
            .map(|(pane, _)| *pane);
        let answer = window.prompt(
            PromptLevel::Critical,
            "End the meeting?",
            Some("It cannot be resumed. The transcript is kept."),
            &["End meeting", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let end = answer.await.ok() == Some(0);
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if end {
                    shell.end_meeting(meeting, window, cx);
                }
                // End goes off and then away; it is away already if the meeting ended while
                // the question stood. Its pane takes the keyboard, unless it shows a form by
                // now: a key typed there would land in its title.
                if (end || !shell.live.is_live(meeting))
                    && let Some(ui) = held.and_then(|pane| shell.meetings.get(&pane))
                    && ui.page == Page::Meeting(meeting)
                {
                    window.focus(&ui.focus, cx);
                }
            });
        })
        .detach();
    }

    /// Sends due notes, then stops; the daemon takes up to 12 s to get the last words.
    /// `true` while an end is out.
    pub(crate) fn end_meeting(
        &mut self,
        meeting: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        // It may have ended while the question stood.
        // One that got no answer in time may be asked again.
        if self.meeting_end_out() || !self.live.is_live(meeting) {
            return self.meeting_end_out();
        }
        let Some(connection) = self.connected_or_toast(cx) else {
            return false;
        };
        let panes: Vec<Ulid> = self.meetings.keys().copied().collect();
        for pane in panes {
            self.save_meeting_notes(pane, cx);
        }
        self.meeting_ending = Some(Instant::now());
        let call = connection.request(Request::MeetingStop);
        cx.spawn_in(window, async move |this, cx| {
            let stopped = db_view::reply_of::<Meeting>(call.await);
            // Neither an answer nor an error says for sure whether the meeting ended.
            let status = connection.request(Request::MeetingStatus).await;
            let status = db_view::reply_of::<MeetingStatus>(status);
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                shell.meeting_ending = None;
                let asked = status.is_ok();
                if let Ok(status) = status {
                    shell.set_meeting_status(status, window, cx);
                } else if stopped.is_ok() {
                    // A stop that answered is proof enough.
                    shell.set_meeting_status(MeetingStatus::default(), window, cx);
                }
                // Someone else ended it first: that is what was asked.
                let failed = match stopped {
                    Err(Failure { message, .. })
                        if shell.live.is_live(meeting) || !message.contains(NO_MEETING_LIVE) =>
                    {
                        shell.toast_error(format!("Cannot end the meeting: {message}"), cx);
                        true
                    }
                    Err(_) => !asked,
                    Ok(_) => false,
                };
                shell.meeting_end_answered(!failed && !shell.live.is_live(meeting), cx);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
        true
    }

    /// Changes the live meeting: translation, a device, or nothing (try again).
    pub(crate) fn set_live_meeting(
        &mut self,
        params: MeetingSetParams,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let call = connection.call::<()>(Request::MeetingSet(params));
        cx.spawn(async move |this, cx| {
            if let Err(error) = call.await {
                let _ = this.update(cx, |shell, cx| {
                    shell.toast_error(format!("Cannot change the meeting: {error:#}"), cx);
                });
            }
        })
        .detach();
    }

    /// Reads the device names for the menu of a lost device.
    pub(crate) fn load_live_devices(
        &mut self,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let call = connection.request(Request::MeetingDevices);
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(devices) = db_view::reply_of::<AudioDevices>(call.await) {
                let _ = Shell::answer(&this, cx, |shell, _, cx| {
                    let open = (shell.meetings.get_mut(&pane)).and_then(|ui| ui.open.as_mut());
                    if let Some(open) = open {
                        open.devices = Some(devices);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// The way from a refused key to the key block: the New meeting form, with it open.
    pub(crate) fn change_meeting_key(
        &mut self,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let live = self.live.live().map(|live| live.meeting.id);
        self.show_meeting_setup(pane, window, cx);
        if let Some(ui) = self.meetings.get_mut(&pane)
            && let Some(setup) = &mut ui.setup
        {
            setup.from_live = live;
            setup.key_open = true;
            window.focus(&ui.key_focus, cx);
            cx.notify();
        }
    }
}

/// A meeting of which only the id is known yet.
fn unread(id: Ulid, project_id: Ulid) -> Meeting {
    Meeting {
        id,
        project_id,
        title: String::new(),
        started_at: 0,
        ended_at: None,
        state: MeetingState::Ended,
    }
}
