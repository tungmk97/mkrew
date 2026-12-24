//! Meeting panes (ADR 0132): the Shell's state per Meeting leaf, the daemon calls that fill it
//! (`meeting.list`, `meeting.get`), and what opening, renaming, deleting and closing do.

use gpui::PromptLevel;
use mkrew_protocol::{
    ErrorCode, Meeting, MeetingDetail, MeetingInfoParams, MeetingListParams, MeetingRef,
    MeetingState,
};
use mkrew_ui::db_view::{self, Failure};
use mkrew_ui::meeting_view::{self, Focus, Listed, Notes, Page, Setup, Transcript};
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
    pub(crate) search: Input,
    /// Bumped by every search and list read; a timer or answer of an older one does nothing.
    pub(crate) search_serial: u64,
    /// The last answer of `meeting.list`; `None` until the first one.
    pub(crate) list: Option<Listed>,
    /// The list row the keyboard is on.
    pub(crate) cursor: Option<usize>,
    pub(crate) list_scroll: UniformListScrollHandle,
    #[expect(dead_code, reason = "the New meeting form draws it")]
    pub(crate) setup: Option<Setup>,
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
    #[expect(dead_code, reason = "the notes column saves with it")]
    pub(crate) notes_serial: u64,
    #[expect(dead_code, reason = "the notes column scrolls with it")]
    pub(crate) notes_scroll: ScrollHandle,
    /// One item per row, and one for the text that is not final.
    pub(crate) rows: gpui::ListState,
    pub(crate) rows_drag: scrollbar::Drag,
    pub(crate) title: Option<Input>,
    #[expect(dead_code, reason = "a narrow pane's notes tab")]
    pub(crate) notes_tab: bool,
    /// The cell with a text selection: row `seq`, the Vietnamese column, the cell's text.
    pub(crate) selecting: Option<(u32, bool, Input)>,
    /// Why the last read failed.
    pub(crate) error: Option<String>,
    /// The meeting was deleted while the pane showed it.
    pub(crate) gone: bool,
}

impl OpenMeeting {
    fn new(meeting: Meeting) -> Self {
        OpenMeeting {
            meeting,
            transcript: Transcript::default(),
            notes: Notes::default(),
            notes_serial: 0,
            notes_scroll: ScrollHandle::new(),
            rows: new_rows(false),
            rows_drag: scrollbar::Drag::default(),
            title: None,
            notes_tab: false,
            selecting: None,
            error: None,
            gone: false,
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
    #[expect(dead_code, reason = "live updates")]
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
    let rows = gpui::ListState::new(1, gpui::ListAlignment::Top, px(theme::TSP_LIST_OVERDRAW));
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
        self.place_meeting_leaf(Leaf::meeting(meeting), at, window, cx);
    }

    fn place_meeting_leaf(
        &mut self,
        leaf: Leaf,
        at: Option<(Ulid, PaneKey, Edge)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project_id) = (at.as_ref().map(|(project, ..)| *project))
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
                        shell.place_meeting_leaf(leaf, None, window, cx);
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
            Command::MeetingOpen => self.new_meeting_pane(None, None, window, cx),
            Command::MeetingToggle => match self.focused_meeting(window) {
                Some(id) => self.show_meeting_setup(id, window, cx),
                None => {
                    // The pane's state is made once its leaf is in the layout.
                    let leaf = Leaf::meeting(None);
                    if let PaneKey::Meeting(id) = leaf.key() {
                        self.meeting_setup = Some(id);
                    }
                    self.place_meeting_leaf(leaf, None, window, cx);
                }
            },
            // The notes column types the stamp.
            _ => {}
        }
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
            self.send_meeting_notes(id, cx);
            self.meetings.remove(&id);
        }
        for (id, (project, shown)) in leaves {
            if let Some(ui) = self.meetings.get_mut(&id) {
                ui.project = project;
                if std::mem::take(&mut ui.restart) {
                    self.read_meeting_page(id, window, cx);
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
                    search: Input::default(),
                    search_serial: 0,
                    list: None,
                    cursor: None,
                    list_scroll: UniformListScrollHandle::new(),
                    setup: None,
                    open,
                    restart: false,
                },
            );
            self.read_meeting_page(id, window, cx);
        }
    }

    /// A new daemon connection: the next `sync_meetings` reads every pane again.
    pub(crate) fn restart_meetings(&mut self) {
        for ui in self.meetings.values_mut() {
            ui.restart = true;
            // Answers of the dead connection are stale.
            ui.search_serial += 1;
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
            Page::Setup => {}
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
        open.error = None;
        let serial = open.transcript.start_load();
        let call = connection.request(Request::MeetingGet(MeetingRef { id: meeting }));
        cx.spawn_in(window, async move |this, cx| {
            let detail = db_view::reply_of::<MeetingDetail>(call.await);
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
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
                        open.notes.loaded(detail.notes);
                        open.reset_rows();
                        // A live meeting opens at its end, a finished one at its start.
                        if first && open.meeting.state == MeetingState::Live {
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
        let views: Vec<_> = (self.pane_views.borrow().iter())
            .filter(|(slot, _)| matches!(slot.key, PaneKey::Meeting(_)))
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
        self.send_meeting_notes(pane, cx);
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

    /// Back to the list of the pane, which is read again.
    pub(crate) fn show_meeting_list(
        &mut self,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.end_meeting_title(pane, true, window, cx);
        self.send_meeting_notes(pane, cx);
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
        self.end_meeting_title(pane, true, window, cx);
        self.send_meeting_notes(pane, cx);
        let Some(ui) = self.meetings.get_mut(&pane) else {
            return;
        };
        ui.page = Page::Setup;
        ui.field = Focus::None;
        ui.open = None;
        self.save_meeting_leaf(pane, None, window, cx);
        self.keep_meeting_keyboard(pane, window, cx);
        cx.notify();
    }

    /// The button that had the keyboard may be gone with its page: the pane takes it back.
    pub(crate) fn keep_meeting_keyboard(
        &self,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.focused_meeting(window) == Some(pane)
            && let Some(ui) = self.meetings.get(&pane)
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
        // A long title would make a wall of the question.
        let title = match title.char_indices().nth(60) {
            Some((end, _)) => format!("{}…", title[..end].trim_end()),
            None => title.to_owned(),
        };
        let answer = window.prompt(
            PromptLevel::Critical,
            &format!("Delete the meeting \"{title}\"?"),
            Some("Its transcript and notes go with it. Daily backups keep a copy for a while."),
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

    /// Sends the notes of the shown meeting when they changed since the last send.
    fn send_meeting_notes(&mut self, pane: Ulid, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(open) = (self.meetings.get_mut(&pane)).and_then(|ui| ui.open.as_mut()) else {
            return;
        };
        let Some(notes) = open.notes.take_due() else {
            return;
        };
        let meeting = open.meeting.id;
        let call = connection.call::<()>(Request::MeetingUpdateInfo(MeetingInfoParams {
            id: meeting,
            title: None,
            notes: Some(notes),
        }));
        cx.spawn(async move |this, cx| {
            if let Err(error) = call.await {
                let _ = this.update(cx, |shell, cx| {
                    let open = (shell.meetings.get_mut(&pane)).and_then(|ui| ui.open.as_mut());
                    if let Some(open) = open.filter(|open| open.meeting.id == meeting) {
                        open.notes.failed();
                    }
                    shell.toast_error(format!("Cannot save the notes: {error:#}"), cx);
                });
            }
        })
        .detach();
    }

    pub(crate) fn close_meeting_pane(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.end_meeting_title(id, true, window, cx);
        self.send_meeting_notes(id, cx);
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
