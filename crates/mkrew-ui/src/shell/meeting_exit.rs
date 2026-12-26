//! The way out of Mkrew (Quit, the last window, the tray, an update) and the live meeting
//! (ADR 0132). The questions come in one order: the prompt draft, the keywords, the files, the
//! notes (`ask_unsaved`), and last the live meeting, since ending it cannot be taken back.
//! Also what else waits for the end of a meeting: an update and a workspace's removal.

use std::time::Instant;

use gpui::{PromptButton, PromptLevel};
use mkrew_ui::meeting_view::{self, Leaving};

use super::confirm_prompt::{END_FAILED, END_SAVED, END_STUCK, ENDING_TITLE, MeetingEndDialog};
use crate::*;

/// "Keep transcribing" first: Enter destroys nothing. Esc is Cancel.
const LEAVE_ANSWERS: [&str; 3] = ["Keep transcribing", "End meeting", "Cancel"];
/// The same when the daemon stops too, so nothing could keep transcribing.
const STOP_ANSWERS: [&str; 2] = ["End meeting", "Cancel"];

impl Shell {
    /// Every question before Mkrew ends; `again` runs the whole way out after an answer.
    /// `true` while a question is open or was just opened.
    pub(crate) fn ask_before_exit(
        &mut self,
        again: fn(&mut Shell, &mut Window, &mut Context<'_, Shell>),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        self.ask_unsaved(Box::new(again), window, cx)
            || self.ask_live_meeting(Box::new(again), true, window, cx)
    }

    /// Since how long `meeting.stop` is out.
    fn meeting_end_age(&self) -> Option<Duration> {
        self.meeting_ending.map(|since| since.elapsed())
    }

    /// An end is out and still within the time the daemon takes.
    pub(crate) fn meeting_end_out(&self) -> bool {
        (self.meeting_end_age()).is_some_and(|age| age < theme::MEETING_END_WAIT)
    }

    /// A live meeting asks before the app ends: End meeting, Keep transcribing (the daemon
    /// goes on without a window; not offered when the daemon stops too, `can_keep` false) or
    /// Cancel.
    pub(crate) fn ask_live_meeting(
        &mut self,
        then: AfterSave,
        can_keep: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let leaving = self.live.leaving(self.meeting_end_age());
        // Without a connection the meeting cannot be ended from here: a daemon that stops saves
        // its text by itself.
        if leaving == Leaving::Go || (!can_keep && self.connection.is_none()) {
            return false;
        }
        // Another question is open (Alt+F4 reaches here): answer it first.
        if window.has_active_prompt() {
            return true;
        }
        match leaving {
            Leaving::Wait => self.wait_for_meeting_end(then, window, cx),
            Leaving::Stuck => self.ask_meeting_stuck(then, window, cx),
            Leaving::Ask => self.ask_keep_or_end(then, can_keep, window, cx),
            Leaving::Go => return false,
        }
        true
    }

    fn ask_keep_or_end(
        &mut self,
        then: AfterSave,
        can_keep: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(live) = self.live.live() else {
            return;
        };
        let meeting = live.meeting.id;
        let title = meeting_view::short_title(&live.meeting.title);
        let detail = if !can_keep {
            format!("\"{title}\" is live. It ends and is saved before Mkrew stops.")
        } else if self.connection.is_some() {
            format!("\"{title}\" is live. Mkrew can transcribe without its window.")
        } else {
            format!("\"{title}\" may still be live: Mkrew is not connected to it.")
        };
        let (question, answers): (&str, &[&str]) = if can_keep {
            ("Keep the meeting going?", &LEAVE_ANSWERS)
        } else {
            ("End the meeting?", &STOP_ANSWERS)
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            question,
            Some(detail.as_str()),
            answers,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            // As an index of `LEAVE_ANSWERS`.
            let choice = (answer.await.ok()).map(|at| if can_keep { at } else { at + 1 });
            let _ = Shell::answer(&this, cx, |shell, window, cx| match choice {
                Some(0) => {
                    shell.live.keep_transcribing();
                    then(shell, window, cx);
                }
                Some(1) => shell.end_meeting_then(meeting, then, window, cx),
                _ => {
                    shell.way_out_cancelled();
                    shell.back_to_notes(window, cx);
                }
            });
        })
        .detach();
    }

    /// Ends `meeting`; `then` runs once it is saved. If another one is live by now, `then`
    /// asks about that one instead of ending it.
    fn end_meeting_then(
        &mut self,
        meeting: Ulid,
        then: AfterSave,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.live.is_live(meeting) {
            return then(self, window, cx);
        }
        if self.end_meeting(meeting, window, cx) {
            self.wait_for_meeting_end(then, window, cx);
        } else {
            self.way_out_cancelled();
        }
    }

    /// Says that the meeting is ending, while `meeting.stop` is out. "Stay open" calls the way
    /// out off; the meeting still ends. Without an answer in time it becomes a question.
    fn wait_for_meeting_end(
        &mut self,
        then: AfterSave,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let answer = window.prompt(
            PromptLevel::Info,
            ENDING_TITLE,
            Some("Mkrew closes when the meeting is saved."),
            &[PromptButton::cancel("Stay open")],
            cx,
        );
        let since = self.meeting_ending;
        let left =
            theme::MEETING_END_WAIT.saturating_sub(self.meeting_end_age().unwrap_or_default());
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(left).await;
            let _ = this.update(cx, |shell, cx| {
                if since.is_some() && shell.meeting_ending == since {
                    cx.set_global(MeetingEndDialog(END_STUCK));
                }
            });
        })
        .detach();
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.ok();
            let _ = Shell::answer(&this, cx, |shell, window, cx| match answer {
                Some(END_SAVED) => then(shell, window, cx),
                Some(END_STUCK) => shell.ask_meeting_stuck(then, window, cx),
                _ => {
                    shell.way_out_cancelled();
                    shell.back_to_notes(window, cx);
                }
            });
        })
        .detach();
    }

    /// The daemon takes longer than it ever should: waiting must not be the only way.
    fn ask_meeting_stuck(
        &mut self,
        then: AfterSave,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let answer = window.prompt(
            PromptLevel::Warning,
            "The meeting has not ended yet",
            Some("Mkrew may still be saving it."),
            &["Keep waiting", "Close anyway"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await.ok();
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if choice == Some(1) {
                    shell.live.keep_transcribing();
                    then(shell, window, cx);
                } else if !shell.live.leaving(None).eq(&Leaving::Go)
                    && shell.meeting_ending.is_some()
                {
                    // A new time to wait in.
                    shell.meeting_ending = Some(Instant::now());
                    shell.wait_for_meeting_end(then, window, cx);
                } else if shell.live.live().is_none() {
                    then(shell, window, cx);
                } else {
                    // The end failed meanwhile, and said so.
                    shell.way_out_cancelled();
                }
            });
        })
        .detach();
    }

    /// `meeting.stop` answered: the waiting dialog, if one is open, goes.
    pub(crate) fn meeting_end_answered(&mut self, saved: bool, cx: &mut Context<'_, Self>) {
        cx.set_global(MeetingEndDialog(if saved { END_SAVED } else { END_FAILED }));
    }

    /// Mkrew stays after all (a question was cancelled, an update stopped): the choices made on
    /// the way out are taken back.
    pub(crate) fn way_out_cancelled(&mut self) {
        self.meeting_outbox.stayed();
        self.live.stayed();
    }

    /// The update restarts the recorder, so it waits for the end of the live meeting. A
    /// recorder that is gone holds nothing back.
    pub(crate) fn meeting_holds_update(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let live = self.live.live().is_some() && self.connection.is_some();
        if live {
            self.toast_info("End the meeting before the update.", cx);
        }
        live
    }

    /// A workspace is not removed from under its live meeting (the daemon refuses too).
    pub(crate) fn meeting_holds_workspace(
        &mut self,
        project: Ulid,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let live = (self.live.live()).is_some_and(|live| live.meeting.project_id == project);
        if live {
            self.toast_info("End the meeting first.", cx);
        }
        live
    }
}
