//! The Chat mode of an agent pane (ADR 0104): the transcript's turns as messages, tool rows,
//! thinking, a plan card, a question card and a subagent tray. The pane's docked composer sits
//! under it (`pane_frame`). The model is `mkrew_ui::chat`; this file only draws it.

use mkrew_core::thread::ToolCall;
use mkrew_ui::chat;
use mkrew_ui::thread_view::{Page, PageItem, Seek};

use crate::*;

/// A keyboard stop of the chat page (Tab reaches it, Enter / Space press it).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Stop {
    /// The "earlier turns" link.
    Earlier,
    /// The toggle of a tool or thinking row.
    Row(chat::RowKey),
    /// "Answer in terminal" of the question card.
    Answer,
}

/// The stops of the page in page order, on screen or not (the list draws only some turns), and
/// their focus handles (kept while their row is there).
#[derive(Default)]
pub(crate) struct Stops {
    handles: HashMap<Stop, FocusHandle>,
    order: Vec<Stop>,
}

impl Stops {
    /// The handle of `stop`.
    fn handle(&mut self, stop: Stop, cx: &mut App) -> FocusHandle {
        (self.handles.entry(stop))
            .or_insert_with(|| cx.focus_handle().tab_stop(true))
            .clone()
    }

    /// Drops the handles of stops that are not on the page any more.
    fn end(&mut self) {
        let order: HashSet<&Stop> = self.order.iter().collect();
        self.handles.retain(|stop, _| order.contains(stop));
    }

    /// The stop that has the keyboard.
    fn focused(&self, window: &Window) -> Option<Stop> {
        (self.handles.iter())
            .find(|(_, handle)| handle.is_focused(window))
            .map(|(stop, _)| *stop)
    }

    /// Where Tab (`forward`) or Shift+Tab goes from the stop that has the keyboard, if any.
    fn go(
        &self,
        window: &Window,
        forward: bool,
        list: &FocusHandle,
        composer: &FocusHandle,
    ) -> (FocusHandle, Option<Stop>) {
        let focused = self.focused(window);
        let at = self.order.iter().position(|stop| Some(*stop) == focused);
        let (to, stop) = match chat::tab_to(self.order.len(), at, forward) {
            chat::TabTo::Stop(i) => {
                let stop = self.order.get(i).copied();
                (stop.and_then(|stop| self.handles.get(&stop)), stop)
            }
            chat::TabTo::List => (Some(list), None),
            chat::TabTo::Composer => (None, None),
        };
        (to.unwrap_or(composer).clone(), stop)
    }
}

/// What one pane in Chat mode remembers.
pub(crate) struct ChatUi {
    /// Expanded tool and thinking rows.
    pub(crate) open: HashSet<chat::RowKey>,
    /// The virtual list of turns, one item each; it follows the end until scrolled up.
    pub(crate) rows: gpui::ListState,
    /// The key of the first item and a handle per item: a turn whose stop has the keyboard is
    /// drawn even when it is scrolled out of view.
    turns: RefCell<(u64, Vec<FocusHandle>)>,
    /// The shape of the page the items were last drawn from.
    shape: Cell<chat::Turns>,
    /// The theme and fonts the items were measured with.
    measured: RefCell<Option<(Theme, theme::Fonts)>>,
    /// The stop Tab moved to: it asks the list to bring it into view, once.
    reveal: Rc<Cell<Option<Stop>>>,
    /// The selected text, inside one message.
    pub(crate) selecting: Option<(chat::MsgKey, mkrew_ui::preview_select::Selection)>,
    /// Where each message's text was painted last frame (for hit-testing a press).
    pub(crate) hits: RefCell<HashMap<chat::MsgKey, preview::Hits>>,
    /// The Tab stops of the page.
    pub(crate) stops: RefCell<Stops>,
}

impl ChatUi {
    pub(crate) fn new() -> Self {
        Self {
            open: HashSet::new(),
            rows: new_turn_list(),
            turns: RefCell::default(),
            shape: Cell::default(),
            measured: RefCell::default(),
            reveal: Rc::default(),
            selecting: None,
            hits: RefCell::default(),
            stops: RefCell::default(),
        }
    }

    fn stop(&self, stop: Stop, cx: &mut App) -> FocusHandle {
        self.stops.borrow_mut().handle(stop, cx)
    }

    /// Turn `key` changed: its height is measured again when it comes into view.
    fn remeasure_turn(&self, key: u64) {
        let (first, handles) = &*self.turns.borrow();
        if let Some(item) = (key.checked_sub(*first))
            .and_then(|item| usize::try_from(item).ok())
            .filter(|item| *item < handles.len())
        {
            self.rows.remeasure_items(item..item + 1);
        }
    }

    /// A new page of the transcript: the list keeps the height of a turn it does not draw.
    pub(crate) fn page_changed(&self, page: &Page) {
        for key in chat::stale_turns(self.shape.get(), chat::Turns::of(page)) {
            self.remeasure_turn(key);
        }
    }

    /// Makes the list's items the `count` turns from key `first`, keeping those that stay.
    fn sync_turns(&self, first: u64, count: usize, cx: &mut App) {
        let (was, handles) = &mut *self.turns.borrow_mut();
        for (range, added) in chat::turn_splices((*was, handles.len()), (first, count)) {
            let new: Vec<_> = (0..added).map(|_| cx.focus_handle()).collect();
            (self.rows).splice_focusable(range.clone(), new.iter().cloned().map(Some));
            handles.splice(range, new);
        }
        *was = first;
    }

    /// Scrolls to turn `key` when it is not on screen.
    fn reveal_turn(&self, key: u64) {
        let (first, handles) = &*self.turns.borrow();
        let Some(item) = (key.checked_sub(*first))
            .and_then(|item| usize::try_from(item).ok())
            .filter(|item| *item < handles.len())
        else {
            return;
        };
        if self.rows.item_is_above_viewport(item) != Some(false)
            || self.rows.item_is_below_viewport(item) != Some(false)
        {
            self.scroll_to_turn(item);
        }
    }

    /// Puts item `item` at the top of the list, which stops following the end.
    fn scroll_to_turn(&self, item: usize) {
        self.rows.pause_following_tail();
        self.rows.scroll_to(gpui::ListOffset {
            item_ix: item,
            offset_in_item: px(0.),
        });
    }
}

fn new_turn_list() -> gpui::ListState {
    let rows = gpui::ListState::new(0, gpui::ListAlignment::Top, px(theme::TSP_LIST_OVERDRAW));
    rows.set_follow_mode(gpui::FollowMode::Tail);
    rows
}

impl Shell {
    /// Sessions on screen in any window (the Space window's tab and the detached ones').
    pub(crate) fn visible_sessions(&self) -> Vec<Ulid> {
        (self.hosted_sessions().into_iter())
            .map(|(_, session)| session)
            .collect()
    }

    /// `info`'s pane can show Chat. Never on a pane with the omp view switch: there the
    /// Terminal | Chat switch relaunches omp instead ([`Shell::view_switch`]).
    pub(crate) fn chat_available(&self, info: &Session) -> bool {
        let has_transcript = (self.usages.get(info.id)).is_some_and(|u| u.transcript.is_some());
        chat::available(info.kind, &info.agent_profile, has_transcript, info.tsp)
            && self.view_switch(info).is_none()
    }

    /// The TSP state the pane's Terminal | Chat switch relaunches omp with (ADR 0121), for a
    /// live agent that reported its conversation id; `None`: no such switch.
    pub(crate) fn view_switch(&self, info: &Session) -> Option<bool> {
        if info.kind != SessionKind::Agent
            || info.native_session_id.is_none()
            || self.is_exited(info.id)
        {
            return None;
        }
        let saved = self.tabs.values().find_map(|tabs| tabs.tsp_of(info.id));
        mkrew_ui::tsp::view_switch(info.tsp, saved)
    }

    /// Restarts omp in `session`'s pane with TSP `tsp` (`session.relaunch`, ADR 0121): the
    /// same conversation, in the same pane, which keeps the choice.
    fn relaunch(
        &mut self,
        session: Ulid,
        tsp: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        if !self.relaunching.insert(session) {
            return;
        }
        self.toast_info(
            if tsp {
                "Restarting omp in the chat view…"
            } else {
                "Restarting omp in its terminal view…"
            },
            cx,
        );
        let relaunched = connection.call::<SessionSpawnResult>(Request::SessionRelaunch(
            SessionRelaunchParams {
                session_id: session,
                tsp,
            },
        ));
        cx.spawn_in(window, async move |this, cx| {
            let relaunched = relaunched.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                shell.relaunching.remove(&session);
                match relaunched {
                    // The daemon put the new session in the old pane.
                    Ok(new) => {
                        shell.focus_session_pane(new.session_id);
                        shell.focus_pane(window, cx);
                    }
                    Err(error) => {
                        tracing::warn!(%session, "session.relaunch failed: {error:#}");
                        shell.toast_error(format!("Cannot restart omp: {error:#}"), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `info`'s pane shows Chat: its saved mode (the layout leaf), else `[ui] chat_default`.
    pub(crate) fn chat_on(&self, info: &Session) -> bool {
        let saved = self.tabs.values().find_map(|tabs| tabs.chat_of(info.id));
        chat::effective(self.chat_available(info), saved, self.chat_default)
    }

    pub(crate) fn chat_session(&self, session: Ulid) -> bool {
        (self.sidebar.sessions().iter())
            .find(|s| s.id == session)
            .is_some_and(|info| self.chat_on(info))
    }

    /// `session` has a pane in some tab, in Chat mode (on screen or not).
    fn has_chat_pane(&self, session: Ulid) -> bool {
        self.tabs
            .values()
            .any(|tabs| tabs.tab_of(session).is_some())
            && self.chat_session(session)
    }

    /// The panes on screen in Chat mode, with their agents' native ids.
    pub(crate) fn chat_panes(&self) -> Vec<(Ulid, Option<String>)> {
        let visible = self.visible_sessions();
        (self.sidebar.sessions().iter())
            .filter(|s| visible.contains(&s.id) && self.chat_on(s))
            .map(|s| (s.id, s.native_session_id.clone()))
            .collect()
    }

    /// Keeps the Chat state of the panes on screen and of the Chat panes off screen (another
    /// tab or a file tab in front: back on screen they show where they were scrolled to), drops
    /// the rest, and shows each Chat pane's composer (a Chat pane always has it). Status tick.
    /// Returns whether anything a pane draws changed (a new state or a newly shown composer),
    /// so the caller redraws at once.
    pub(crate) fn sync_chats(&mut self, panes: &[(Ulid, Option<String>)]) -> bool {
        let before = self.chats.len();
        let kept: Vec<Ulid> = (self.chats.keys().copied())
            .filter(|id| panes.iter().any(|(pane, _)| pane == id) || self.has_chat_pane(*id))
            .collect();
        self.chats.retain(|id, _| kept.contains(id));
        let mut changed = self.chats.len() != before;
        for (id, _) in panes {
            if !self.chats.contains_key(id) {
                self.chats.insert(*id, ChatUi::new());
                changed = true;
            }
            changed |= self.composers.shown(*id).is_none();
            self.composers.open(*id);
        }
        changed
    }

    /// The visible Chat panes where an agent works or a subagent runs: the elapsed time of the
    /// composer and the loading dots move on the status tick (ADR 0086: no looping animation),
    /// which renders those panes again (ADR 0118).
    pub(crate) fn chat_animating(&self) -> Vec<Ulid> {
        (self.chats.keys().copied())
            .filter(|id| {
                !self.is_exited(*id)
                    && ((self.sidebar.sessions().iter())
                        .any(|s| s.id == *id && s.state == SessionState::Working)
                        || (self.reads.get(id))
                            .and_then(|read| read.page.as_ref())
                            .is_some_and(|page| chat::subagent_runs(page)))
            })
            .collect()
    }

    pub(crate) fn toggle_chat_row(
        &mut self,
        session: Ulid,
        key: chat::RowKey,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.chats.get_mut(&session) {
            if !ui.open.remove(&key) {
                ui.open.insert(key);
            }
            ui.remeasure_turn(key.0);
            cx.notify();
        }
    }

    /// Saves `on` as `session`'s mode in its tab layout and gives the pane the keyboard.
    pub(crate) fn set_chat(
        &mut self,
        session: Ulid,
        on: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((project, _)) = self.tab_of_session(session) else {
            return;
        };
        let write = (self.tabs.get_mut(&project)).and_then(|tabs| tabs.set_chat(session, Some(on)));
        if on {
            self.composers.enter_chat(session);
        } else {
            // It may hide the composer.
            self.handed_off.set(None);
            self.composers.leave_chat(session);
        }
        if let Some(write) = write {
            self.save_layout(project, write, window, cx);
        }
        self.focus_session_pane(session);
        self.focus_pane(window, cx);
        self.sync_thread(cx);
        cx.notify();
    }

    /// The user picked Terminal or Chat for `session`'s pane (the switch, Ctrl+Alt+T, the
    /// palette): saves it on the pane and as `[ui] chat_default`, so new agent panes and the
    /// next start use the last pick (ADR 0105). Panes with no saved mode follow the default,
    /// so they are pinned to their current mode first and do not flip with it.
    pub(crate) fn pick_chat(
        &mut self,
        session: Ulid,
        on: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.set_chat(session, on, window, cx);
        let Some(default) = chat::default_after_pick(self.chat_default, on) else {
            return;
        };
        // Legacy leaves (no saved mode) follow the default, so they are pinned to their
        // current mode first and do not flip. New agent panes are born pinned
        // (`place_session`); only workspaces not opened this session keep legacy leaves.
        let modes: HashMap<Ulid, bool> = (self.sidebar.sessions().iter())
            .filter(|s| self.chat_available(s))
            .map(|s| (s.id, self.chat_on(s)))
            .collect();
        let writes: Vec<_> = (self.tabs.iter_mut())
            .flat_map(|(project, tabs)| {
                (tabs.pin_unset(|id| modes.get(&id).copied()).into_iter())
                    .map(|write| (*project, write))
                    .collect::<Vec<_>>()
            })
            .collect();
        for (project, write) in writes {
            self.save_layout(project, write, window, cx);
        }
        match mkrew_core::settings::write_ui_value(
            &self.settings_file,
            "chat_default",
            &default.to_string(),
        ) {
            Err(error) => self.settings_write_failed("the chat default", error, cx),
            Ok(()) => {
                // Now, not at the next mtime poll (or window focus).
                self.settings_modified = std::fs::metadata(&self.settings_file)
                    .and_then(|m| m.modified())
                    .ok();
                self.apply_settings_file(window, cx);
            }
        }
    }

    /// The pane's Terminal | Chat switch (the title bar, Ctrl+Alt+T, the palette): relaunches
    /// omp in the other view on a pane with the omp view switch, else Chat <-> Terminal when it
    /// can show Chat.
    pub(crate) fn toggle_view(
        &mut self,
        session: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let found = (self.sidebar.sessions().iter())
            .find(|s| s.id == session)
            .map(|info| {
                let chat = self.chat_available(info).then(|| self.chat_on(info));
                (self.view_switch(info), chat)
            });
        match found {
            Some((Some(tsp), _)) => self.relaunch(session, tsp, window, cx),
            Some((None, Some(on))) => self.pick_chat(session, !on, window, cx),
            _ => {}
        }
    }

    /// The Chat page of `session`'s pane: the turns (scrolling, following the end), the subagent
    /// tray and the question card. `is_focused`: this pane has the keyboard, so its list takes
    /// `chat_focus`. The composer is not part of it: `pane_frame` docks it below.
    pub(crate) fn render_chat(
        &self,
        session: Ulid,
        is_focused: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(ui) = self.chats.get(&session) else {
            return div().size_full().into_any_element();
        };
        let page = self
            .reads
            .get(&session)
            .and_then(|read| read.page.as_deref());
        if let Some(page) = page {
            (ui.hits.borrow_mut()).retain(|key, _| key.0 >= page.first_turn);
        }
        let (working, recap) = self.chat_status(session);
        let view = chat::view(page, &ui.open, recap, working);
        // The turns were measured with another theme or font: measure them again (the list
        // itself sees a new width).
        let fonts = cx.global::<theme::Fonts>();
        let stale = (ui.measured.borrow().as_ref()).is_none_or(|(t, f)| t != theme || f != fonts);
        if stale {
            ui.measured.replace(Some((theme.clone(), fonts.clone())));
            ui.rows.remeasure();
        }
        ui.shape.set(page.map(chat::Turns::of).unwrap_or_default());
        if view.turns.is_empty() {
            ui.sync_turns(0, 0, cx);
            *ui.stops.borrow_mut() = Stops::default();
            return message(
                theme,
                None,
                "No messages yet. Type below to start.".into(),
                None,
            )
            .size_full()
            .into_any_element();
        }
        ui.sync_turns(
            view.turns.first().map_or(0, |turn| turn.key),
            view.turns.len(),
            cx,
        );
        {
            let mut stops = ui.stops.borrow_mut();
            stops.order.clear();
            stops.order.extend(view.earlier.then_some(Stop::Earlier));
            let rows = view.turns.iter().flat_map(chat::stop_rows);
            stops.order.extend(rows.map(Stop::Row));
            stops
                .order
                .extend(view.question.is_some().then_some(Stop::Answer));
            for i in 0..stops.order.len() {
                let stop = stops.order[i];
                stops.handle(stop, cx);
            }
            stops.end();
        }
        // A turn asked for by Agent Review: shown once the transcript is read to its end.
        if let Some((id, Seek::Show(key))) = self.wanted_turn()
            && id == session
            && let Some(item) = view.turns.iter().position(|turn| turn.key == key)
        {
            self.review.wanted.take();
            ui.scroll_to_turn(item);
        }
        let question = view.question.as_ref().map(|question| {
            let stop = ui.stop(Stop::Answer, cx);
            chat_question(session, question, &stop, theme, cx)
        });
        // Scrolled up from the end, a quiet chevron button jumps back down.
        let following = ui.rows.is_following_tail();
        let list = {
            let shell = cx.entity().downgrade();
            let theme = theme.clone();
            gpui::list(ui.rows.clone(), move |item, _, cx| {
                shell
                    .update(cx, |shell, cx| shell.chat_item(session, item, &theme, cx))
                    .unwrap_or_else(|_| div().into_any_element())
            })
            .size_full()
        };
        // The list follows the end again only while it lays out (the user scrolled back to the
        // bottom); the button was drawn before that: draw again.
        let rows = ui.rows.clone();
        let redraw = gpui::canvas(
            move |_, window, _| {
                if rows.is_following_tail() != following {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0();
        div()
            .size_full()
            .flex()
            .flex_col()
            .when(is_focused, |el| el.track_focus(&self.chat_focus))
            .on_key_down(cx.listener(Self::chat_key_down))
            .child(
                // The list and its floating button share one box, so the button never covers
                // the tray or the question card below.
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(
                        div()
                            .id(SharedString::from(format!("chat-list-{session}")))
                            .size_full()
                            // A press on a message stops here; any other press ends the
                            // selection, so a drag cannot extend an old one.
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |shell, _: &MouseDownEvent, _, cx| {
                                    shell.chat_clear_selection(session, cx);
                                }),
                            )
                            .on_mouse_move(cx.listener(
                                move |shell, event: &MouseMoveEvent, _, cx| {
                                    if event.dragging() {
                                        shell.chat_drag(session, event.position, cx);
                                    }
                                },
                            ))
                            .font_family(theme.ui_font_family.clone())
                            .text_size(font_size::BODY)
                            .text_color(rgb(theme.text))
                            .child(list),
                    )
                    .child(redraw)
                    .when(!following, |el| {
                        el.child(
                            div()
                                .absolute()
                                .left_0()
                                .right_0()
                                .bottom(px(space::S))
                                .child(chat_column(
                                    div().flex().justify_end().child(
                                        scroll_end_button("chat-scroll-end", theme)
                                            .tooltip(tooltip(
                                                theme,
                                                "Scroll to the latest message",
                                                "End",
                                            ))
                                            .on_press(
                                                true,
                                                cx.listener(move |shell, _, _, cx| {
                                                    if let Some(ui) = shell.chats.get(&session) {
                                                        ui.rows.set_follow_mode(
                                                            gpui::FollowMode::Tail,
                                                        );
                                                    }
                                                    cx.notify();
                                                }),
                                            ),
                                    ),
                                )),
                        )
                    }),
            )
            .when(!view.tray.is_empty(), |el| {
                el.child(chat_tray(&view.tray, theme))
            })
            .children(question)
            .into_any_element()
    }

    /// Whether `session`'s agent works, and omp's newest recap: what its turns are drawn with.
    fn chat_status(&self, session: Ulid) -> (bool, Option<&mkrew_protocol::Recap>) {
        let working = (self.sidebar.sessions().iter())
            .any(|s| s.id == session && s.state == SessionState::Working);
        let recap = self
            .reads
            .get(&session)
            .and_then(|read| read.recap.as_ref());
        (working, recap)
    }

    /// Item `index` of `session`'s turn list: that turn in the page's column, the "earlier
    /// turns" link above the first. Drawn by the list, only for turns on screen.
    fn chat_item(
        &self,
        session: Ulid,
        index: usize,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let empty = || div().into_any_element();
        let (Some(ui), Some(page)) = (
            self.chats.get(&session),
            (self.reads.get(&session)).and_then(|read| read.page.as_deref()),
        ) else {
            return empty();
        };
        let (working, recap) = self.chat_status(session);
        let Some(turn) = chat::turn(page, index, &ui.open, recap, working) else {
            return empty();
        };
        let Some(handle) = ui.turns.borrow().1.get(index).cloned() else {
            return empty();
        };
        let earlier = (index == 0 && page.truncated).then(|| {
            let stop = ui.stop(Stop::Earlier, cx);
            keyboard_stop(
                meta_line(theme, "Earlier turns: Open transcript".into())
                    .id(SharedString::from(format!("chat-earlier-{session}"))),
                &stop,
                theme,
            )
            .pressable(Look::Text, true, theme)
            .on_press(
                true,
                cx.listener(move |shell, _, _, cx| shell.open_transcript(session, cx)),
            )
            .relative()
            .child(reveal_mark(&ui.reveal, Stop::Earlier))
        });
        let key = turn.key;
        let body = arrive(
            SharedString::from(format!("turn-arrive-{session}-{key}")),
            self.arrivals.fresh(("turn", session, key), Instant::now()),
            div().child(self.chat_turn(session, Some(page), index, &turn, theme, cx)),
        );
        chat_column(
            div()
                .flex()
                .flex_col()
                .gap(px(space::XL))
                .when(index == 0, |el| el.pt(px(space::L)))
                .pb(px(if index + 1 == page.turns.len() {
                    space::L
                } else {
                    space::XL
                }))
                .children(earlier)
                .child(body),
        )
        .track_focus(&handle)
        .into_any_element()
    }

    /// Keys of the chat list: arrows, PageUp / PageDown, Home and End scroll; Esc, Enter and Tab
    /// go back to the composer. Other keys (shortcuts) go on to the keymap.
    pub(crate) fn chat_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(session) = self.focused_session(window) else {
            return;
        };
        if matches!(editor::edit_key(&event.keystroke), Some(EditKey::Copy)) {
            cx.stop_propagation();
            let text = self.chats.get(&session).and_then(|ui| {
                let page = self.reads.get(&session)?.page.clone()?;
                chat::copy_text(&page, ui.selecting)
            });
            if let Some(text) = text {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            return;
        }
        if !event.keystroke.modifiers.modified()
            && event.keystroke.key == "escape"
            && let Some(ui) = self.chats.get_mut(&session)
            && ui
                .selecting
                .take_if(|(_, selection)| !selection.is_empty())
                .is_some()
        {
            cx.stop_propagation();
            cx.notify();
            return;
        }
        let m = event.keystroke.modifiers;
        if event.keystroke.key == "tab" && !(m.control || m.alt || m.platform) {
            if let Some(ui) = self.chats.get(&session) {
                let (to, stop) = (ui.stops.borrow()).go(
                    window,
                    !m.shift,
                    &self.chat_focus,
                    &self.composer_focus,
                );
                // A stop of a turn out of view: its turn is brought back, then the stop
                // itself (a turn may be taller than the list).
                match stop {
                    Some(Stop::Row(key)) => ui.reveal_turn(key.0),
                    Some(Stop::Earlier) => ui.reveal_turn(ui.turns.borrow().0),
                    Some(Stop::Answer) | None => {}
                }
                ui.reveal.set(stop);
                if matches!(stop, Some(Stop::Row(_) | Stop::Earlier)) {
                    // Still at its end (`reveal_turn` did not scroll): off it, else the list
                    // follows again, as a pause alone, within 1 px of the end, is undone at the
                    // next layout. Not after a scroll: gpui counts turns not measured yet as
                    // 0 px high, so `scroll_by` would land on another turn.
                    if ui.rows.is_following_tail() {
                        ui.rows.scroll_by(px(-theme::CHAT_UNFOLLOW_NUDGE));
                    }
                }
                cx.stop_propagation();
                window.focus(&to, cx);
                cx.notify();
            }
            return;
        }
        if event.keystroke.modifiers.modified() {
            return;
        }
        let Some(ui) = self.chats.get(&session) else {
            return;
        };
        let page = ui.rows.viewport_bounds().size.height;
        let step = px(theme::CHAT_SCROLL_STEP);
        match event.keystroke.key.as_str() {
            "up" => ui.rows.scroll_by(-step),
            "down" => ui.rows.scroll_by(step),
            "pageup" => ui.rows.scroll_by(-page),
            "pagedown" => ui.rows.scroll_by(page),
            "home" => ui.scroll_to_turn(0),
            "end" => ui.rows.set_follow_mode(gpui::FollowMode::Tail),
            // A stop that has the keyboard presses itself on Enter (gpui clicks it on release).
            "enter" if ui.stops.borrow().focused(window).is_some() => return,
            "escape" | "enter" => {
                cx.stop_propagation();
                window.focus(&self.composer_focus, cx);
                cx.notify();
                return;
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// A press on a message: the pane and the list get the keyboard (Ctrl+C, Esc), the caret
    /// goes under the pointer (Shift extends, a double click takes the word).
    fn chat_press(
        &mut self,
        session: Ulid,
        key: chat::MsgKey,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        self.focus_session_pane(session);
        window.focus(&self.chat_focus, cx);
        let at = self.chats.get(&session).and_then(|ui| {
            ui.hits
                .borrow()
                .get(&key)
                .and_then(|hits| hits.hit(event.position))
        });
        let page = self.reads.get(&session).and_then(|read| read.page.clone());
        let current = self.chats.get(&session).and_then(|ui| ui.selecting);
        let pressed = at.zip(page).and_then(|(at, page)| {
            let shown = chat::text_of(&page, key)?;
            Some(chat::press(
                current,
                key,
                shown,
                at,
                event.modifiers.shift,
                event.click_count,
            ))
        });
        if let Some(ui) = self.chats.get_mut(&session) {
            ui.selecting = pressed;
        }
        cx.notify();
    }

    /// A press in the list that is not on a message: no selection to drag from.
    fn chat_clear_selection(&mut self, session: Ulid, cx: &mut Context<'_, Self>) {
        if let Some(ui) = self.chats.get_mut(&session)
            && ui.selecting.take().is_some()
        {
            cx.notify();
        }
    }

    /// A drag over the list extends the selection to the text nearest the pointer, in the
    /// selection's own message (so it reaches the message's start or end past its edge).
    fn chat_drag(&mut self, session: Ulid, position: Point<Pixels>, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.chats.get_mut(&session) else {
            return;
        };
        let Some((key, selection)) = ui.selecting.as_mut() else {
            return;
        };
        // A turn scrolled out of view is not drawn and its hits are old: the drag takes the
        // message's end or start, as it does past a drawn message's edge.
        let item = usize::try_from(key.0.saturating_sub(ui.turns.borrow().0)).unwrap_or(0);
        let above = ui.rows.item_is_above_viewport(item) == Some(true);
        let at = if above || ui.rows.item_is_below_viewport(item) == Some(true) {
            (self.reads.get(&session))
                .and_then(|read| read.page.as_deref())
                .and_then(|page| chat::text_of(page, *key))
                .and_then(mkrew_ui::preview_select::select_all)
                .map(|all| if above { all.head } else { all.anchor })
        } else {
            (ui.hits.borrow())
                .get(&*key)
                .and_then(|hits| hits.hit(position))
        };
        if let Some(at) = at {
            selection.head = at;
            cx.notify();
        }
    }

    /// One turn: the prompt bubble (right), then its rows (`space::M` apart), then the plan
    /// card if it has one.
    fn chat_turn(
        &self,
        session: Ulid,
        page: Option<&Page>,
        index: usize,
        turn: &chat::ChatTurn<'_>,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(chat_ui) = self.chats.get(&session) else {
            return div().into_any_element();
        };
        let rows: Vec<_> = turn
            .rows
            .iter()
            .map(|row| match row {
                chat::Row::Text { item } => {
                    match page
                        .and_then(|page| page.turns.get(index))
                        .and_then(|turn| turn.items.get(*item))
                    {
                        Some(PageItem::Text(shown)) => {
                            let key = (turn.key, *item);
                            let hits = chat_ui.hits.borrow_mut().entry(key).or_default().clone();
                            let selection = chat_ui
                                .selecting
                                .filter(|(selected, _)| *selected == key)
                                .map(|(_, selection)| selection);
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(space::M))
                                .line_height(relative(theme::doc::CHAT_LINE_HEIGHT))
                                .children(preview::message(
                                    shown,
                                    selection,
                                    &hits,
                                    preview::Flavor::Chat { session },
                                    theme,
                                ))
                                .on_mouse_down(
                                    MouseButton::Left,
                                    cx.listener(
                                        move |shell, event: &MouseDownEvent, window, cx| {
                                            shell.chat_press(session, key, event, window, cx);
                                        },
                                    ),
                                )
                                .into_any_element()
                        }
                        _ => div().into_any_element(),
                    }
                }
                chat::Row::Activity {
                    key,
                    thought,
                    summary,
                    children,
                    open,
                    ..
                } => {
                    let head = div()
                        .flex()
                        .items_center()
                        .min_w_0()
                        .gap(px(space::XS))
                        .children(thought.clone().map(|t| div().flex_none().italic().child(t)))
                        .when(thought.is_some() && !summary.is_empty(), |el| {
                            el.child(div().flex_none().child("·"))
                        })
                        .when(!summary.is_empty(), |el| {
                            el.child(div().flex_1().min_w_0().truncate().child(summary.clone()))
                        })
                        .into_any_element();
                    let body = open.then(|| {
                        let rows: Vec<_> = children
                            .iter()
                            .map(|child| self.chat_child(session, chat_ui, child, theme, cx))
                            .collect();
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(space::XS))
                            .pl(px(space::L))
                            .children(rows)
                            .into_any_element()
                    });
                    chat_disclosure(
                        (session, *key),
                        *open,
                        head,
                        move || body.unwrap_or_else(|| div().into_any_element()),
                        chat_ui,
                        theme,
                        cx,
                    )
                }
                chat::Row::Recap { text } => chat_recap(text, theme),
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(space::M))
            .child(prompt_bubble(turn.prompt.to_owned(), None, theme))
            .children(rows)
            .children(turn.plan.as_deref().map(|steps| chat_plan(steps, theme)))
            .into_any_element()
    }

    /// A row inside an open activity row: a thinking block (opens to its text unless it is
    /// redacted) or a tool call (opens to its arguments and result).
    fn chat_child(
        &self,
        session: Ulid,
        chat_ui: &ChatUi,
        child: &chat::Child<'_>,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        match child {
            chat::Child::Thinking {
                key,
                text,
                ms,
                open,
            } if !text.is_empty() => {
                let link =
                    (*open && chat::body_cut(text)).then(|| cut_link(session, *key, theme, cx));
                chat_disclosure(
                    (session, *key),
                    *open,
                    div()
                        .italic()
                        .child(chat::thinking_label(*ms))
                        .into_any_element(),
                    move || {
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(space::XS))
                            .child(
                                div()
                                    .p(px(space::S))
                                    .rounded(px(radius::SMALL))
                                    .bg(rgb(theme.surface))
                                    .italic()
                                    .text_size(font_size::META)
                                    .text_color(rgb(theme.text_muted))
                                    .child((*text).to_owned()),
                            )
                            .children(link)
                            .into_any_element()
                    },
                    chat_ui,
                    theme,
                    cx,
                )
            }
            // Redacted thinking: the time only, nothing to open.
            chat::Child::Thinking { ms, .. } => div()
                .pl(px(theme::BORDER_WIDTH + theme::ICON_SIZE_SMALL + space::XS))
                .italic()
                .text_size(font_size::META)
                .text_color(rgb(theme.text_muted))
                .child(chat::thinking_label(*ms))
                .into_any_element(),
            chat::Child::Tool { key, call, open } => chat_disclosure(
                (session, *key),
                *open,
                div()
                    .flex()
                    .gap(px(space::S))
                    .min_w_0()
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight(weight::MEDIUM))
                            .child(call.name.clone()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_family(theme.terminal_font_family.clone())
                            .child(call.target.clone()),
                    )
                    .into_any_element(),
                {
                    let link = (*open
                        && (chat::body_cut(&call.input)
                            || call
                                .result
                                .as_ref()
                                .is_some_and(|r| chat::body_cut(&r.text))))
                    .then(|| cut_link(session, *key, theme, cx));
                    move || tool_body(call, link, theme).into_any_element()
                },
                chat_ui,
                theme,
                cx,
            ),
        }
    }
}

/// A row that opens and closes: `head` always, `body` (built only then) while open; a click
/// on the head toggles.
fn chat_disclosure(
    (session, key): (Ulid, chat::RowKey),
    open: bool,
    head: gpui::AnyElement,
    body: impl FnOnce() -> gpui::AnyElement,
    chat_ui: &ChatUi,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::AnyElement {
    let stop = chat_ui.stop(Stop::Row(key), cx);
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .child(
            keyboard_stop(
                div().id(SharedString::from(format!(
                    "chat-row-{session}-{}-{}-{}",
                    key.0, key.1, key.2
                ))),
                &stop,
                theme,
            )
            .flex()
            .items_center()
            .gap(px(space::XS))
            .text_size(font_size::META)
            .text_color(rgb(theme.text_muted))
            .pressable(Look::Text, true, theme)
            .on_press(
                true,
                cx.listener(move |shell, _, _, cx| shell.toggle_chat_row(session, key, cx)),
            )
            .relative()
            .child(reveal_mark(&chat_ui.reveal, Stop::Row(key)))
            .child(icon_svg(
                if open {
                    Icon::ChevronDown
                } else {
                    Icon::ChevronRight
                },
                theme::ICON_SIZE_SMALL,
                theme.text_muted,
            ))
            .child(head),
        )
        .when(open, |el| el.child(body()))
        .into_any_element()
}

/// Monospace text on a faint block (arguments, results, thinking).
fn mono_block(text: String, color: u32, theme: &Theme) -> gpui::Div {
    div()
        .p(px(space::S))
        .rounded(px(radius::SMALL))
        .bg(rgb(theme.surface))
        .font_family(theme.terminal_font_family.clone())
        .text_size(font_size::META)
        .text_color(rgb(color))
        .child(text)
}

/// An open tool row: the arguments, then the result (`danger_text` when it is an error).
fn tool_body(call: &ToolCall, link: Option<gpui::AnyElement>, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .pl(px(space::L))
        .when(!call.input.is_empty(), |el| {
            el.child(mono_block(call.input.clone(), theme.text_muted, theme))
        })
        .child(match &call.result {
            Some(result) => mono_block(
                if result.text.is_empty() {
                    "(no output)".to_owned()
                } else {
                    result.text.clone()
                },
                if result.is_error {
                    theme.danger_text
                } else {
                    theme.text
                },
                theme,
            ),
            None => div()
                .text_size(font_size::META)
                .text_color(rgb(theme.text_muted))
                .child("No result yet."),
        })
        .children(link)
}

/// "Open transcript" under a body the reader cut: the whole text is in the transcript.
fn cut_link(
    session: Ulid,
    key: chat::RowKey,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::AnyElement {
    meta_line(theme, "Open transcript".into())
        .id(SharedString::from(format!(
            "chat-cut-{session}-{}-{}-{}",
            key.0, key.1, key.2
        )))
        .pressable(Look::Text, true, theme)
        .on_press(
            true,
            cx.listener(move |shell, _, _, cx| shell.open_transcript(session, cx)),
        )
        .into_any_element()
}

/// The plan card: a mark per step (ring, half ring, check); the step in progress in the text
/// color, the others muted.
fn chat_plan(steps: &[chat::PlanRow<'_>], theme: &Theme) -> gpui::AnyElement {
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .p(px(space::M))
        .rounded(px(radius::CARD))
        .border(px(theme::BORDER_WIDTH))
        .border_color(rgb(theme.divider))
        .bg(rgb(theme.card))
        .child(
            div()
                .text_size(font_size::META)
                .text_color(rgb(theme.text_muted))
                .child("Plan"),
        )
        .children(steps.iter().map(|step| {
            let (icon, color) = match step.mark {
                chat::PlanMark::Todo => (Icon::Circle, theme.text_muted),
                chat::PlanMark::Doing => (Icon::CircleHalf, theme.text),
                chat::PlanMark::Done => (Icon::Check, theme.text_muted),
            };
            div()
                .flex()
                .items_start()
                .gap(px(space::S))
                .child(icon_svg(icon, theme::ICON_SIZE_SMALL, color))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(rgb(color))
                        .child(step.text.to_owned()),
                )
        }))
        .into_any_element()
}

/// The subagent tray: a chip per subagent with its description and the working dot or a check.
fn chat_tray(chips: &[chat::Chip<'_>], theme: &Theme) -> gpui::AnyElement {
    div()
        .flex_none()
        .py(px(space::S))
        .border_t(px(theme::BORDER_WIDTH))
        .border_color(rgb(theme.divider))
        .font_family(theme.ui_font_family.clone())
        .text_size(font_size::META)
        .child(chat_column(
            div()
                .flex()
                .flex_wrap()
                .gap(px(space::S))
                .children(chips.iter().map(|chip| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::XS))
                        .px(px(space::S))
                        .py(px(space::XS))
                        .rounded_full()
                        .bg(rgb(theme.card))
                        .child(if chip.done {
                            icon_svg(Icon::Check, theme::ICON_SIZE_SMALL, theme.success_text)
                                .into_any_element()
                        } else {
                            status_dot(theme.status_working, false).into_any_element()
                        })
                        .child(
                            div()
                                .text_color(rgb(theme.text))
                                .child(chip.description.to_owned()),
                        )
                        .when(!chip.subagent_type.is_empty(), |el| {
                            el.child(
                                div()
                                    .text_color(rgb(theme.text_muted))
                                    .child(chip.subagent_type.to_owned()),
                            )
                        })
                })),
        ))
        .into_any_element()
}

/// The pending question: its text, its options as a list, and a button that switches the pane
/// to Terminal, where the answer is typed (the card never types for the user).
fn chat_question(
    session: Ulid,
    question: &chat::QuestionCard<'_>,
    stop: &FocusHandle,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::AnyElement {
    let card = div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(space::S))
        .p(px(space::M))
        .rounded(px(radius::CARD))
        .border(px(theme::BORDER_WIDTH))
        .border_color(rgb(theme.status_needs_input))
        .bg(rgb(theme.card))
        .font_family(theme.ui_font_family.clone())
        .text_size(font_size::BODY)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::XS))
                .text_size(font_size::META)
                .font_weight(FontWeight(weight::SEMIBOLD))
                .text_color(rgb(theme.status_needs_input))
                .child(format!(
                    "{} Waiting for your answer",
                    sidebar::status_display(SessionState::NeedsInput).icon
                )),
        )
        .child(
            div()
                .font_weight(FontWeight(weight::MEDIUM))
                .text_color(rgb(theme.text))
                .child(question.text.to_owned()),
        )
        .children(question.options.iter().map(|option| {
            div()
                .text_color(rgb(theme.text_muted))
                .child(format!("• {option}"))
        }))
        .child(
            div().flex().child(
                keyboard_stop(
                    div().id(SharedString::from(format!("chat-answer-{session}"))),
                    stop,
                    theme,
                )
                .px(px(space::M))
                .py(px(space::XS))
                .rounded(px(radius::CHIP))
                .bg(rgb(theme.surface_raised))
                .text_color(rgb(theme.text))
                .pressable_on(Look::Raised, theme.surface_raised, theme)
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.set_chat(session, false, window, cx);
                    }),
                )
                .child("Answer in terminal"),
            ),
        );
    chat_column(card).pb(px(space::M)).into_any_element()
}

/// Inside the stop `stop`: when Tab just moved there (`reveal`), its bounds ask the list to
/// scroll them into view.
fn reveal_mark(reveal: &Rc<Cell<Option<Stop>>>, stop: Stop) -> impl IntoElement + use<> {
    let reveal = reveal.clone();
    gpui::canvas(
        move |bounds, window, _| {
            if reveal.get() == Some(stop) {
                reveal.set(None);
                // With room around it: the composer's meter lies over the list's last pixels.
                window.request_autoscroll(bounds.dilate(px(space::XL)));
            }
        },
        |_, (), _, _| {},
    )
    .absolute()
    .size_full()
}

/// `el` as a Tab stop on `handle` with the focus ring: a 1 px border, transparent at rest, so
/// the ring shifts nothing (like `DialogControl::focus_stop`, with a handle the page owns).
fn keyboard_stop(
    el: gpui::Stateful<gpui::Div>,
    handle: &FocusHandle,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let ring = rgb(theme.focus_ring);
    el.border(px(theme::BORDER_WIDTH))
        .border_color(gpui::transparent_black())
        .rounded(px(radius::SMALL))
        .track_focus(handle)
        .focus_visible(move |style| style.border_color(ring))
}

/// `el` in the Chat page's centered column: at most [`theme::CHAT_COLUMN_WIDTH`] wide with
/// `space::XL` at both sides.
pub(crate) fn chat_column(el: impl IntoElement) -> gpui::Div {
    page_column(el, Some(theme::CHAT_COLUMN_WIDTH), false)
}

/// The user's prompt as Tern's bubble: at the right, at most `CHAT_PROMPT_MAX_FRACTION` of the
/// column and `CHAT_PROMPT_MAX_WIDTH` px wide, `layer[1]` fill, radii 12/12/4/12. `head`: a
/// group name and the row (copy, rewind, time of an omp prompt) drawn under the bubble, right
/// aligned in META `text_subtle`, visible only while the pointer is over the prompt.
pub(crate) fn prompt_bubble(
    body: impl IntoElement,
    head: Option<(gpui::SharedString, gpui::AnyElement)>,
    theme: &Theme,
) -> gpui::Div {
    let bubble = div()
        .max_w(px(theme::CHAT_PROMPT_MAX_WIDTH))
        .px(px(space::L))
        .py(px(space::S))
        .rounded(px(radius::LARGE))
        .rounded_br(px(radius::SMALL))
        .bg(gpui::rgba(theme.layer[1]))
        .text_size(font_size::BODY)
        .line_height(relative(theme::UI_LINE_HEIGHT))
        .child(body);
    let column = div()
        .max_w(relative(theme::CHAT_PROMPT_MAX_FRACTION))
        .min_w_0()
        .flex()
        .flex_col()
        .items_end()
        .child(bubble);
    let column = match head {
        Some((group, head)) => column.group(group.clone()).child(
            div()
                .pt(px(space::XS))
                .text_size(font_size::META)
                .text_color(rgb(theme.text_subtle))
                .opacity(theme::opacity::HIDDEN)
                .group_hover(group, |style| style.opacity(theme::opacity::FULL))
                .child(head),
        ),
        None => column,
    };
    div().w_full().flex().justify_end().child(column)
}

/// `el` with `space::XL` at both sides, at most `max` wide and centered (`None`: as wide as the
/// pane, an omp surface's transcript like Tern's); `bounded`: the column is as tall as its parent
/// leaves it (a flex column whose content may shrink and scroll inside), not as tall as its content.
pub(crate) fn page_column(el: impl IntoElement, max: Option<f32>, bounded: bool) -> gpui::Div {
    let outer = div().w_full().flex().justify_center();
    let inner = div()
        .w_full()
        .when_some(max, |el, max| el.max_w(px(max)))
        .px(px(theme::CHAT_COLUMN_PADDING));
    if bounded {
        outer
            .min_h_0()
            .child(inner.min_h_0().flex().flex_col().child(el))
    } else {
        outer.child(inner.child(el))
    }
}

/// omp's recap: the history icon and the text in italic muted.
fn chat_recap(text: &str, theme: &Theme) -> gpui::AnyElement {
    div()
        .flex()
        .items_start()
        .gap(px(space::S))
        .text_color(rgb(theme.text_muted))
        .child(div().flex_none().child(icon_svg(
            Icon::History,
            theme::ICON_SIZE_SMALL,
            theme.text_muted,
        )))
        .child(div().flex_1().min_w_0().italic().child(text.to_owned()))
        .into_any_element()
}
