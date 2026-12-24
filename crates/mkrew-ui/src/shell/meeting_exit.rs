//! The way out of Mkrew (Quit, the last window, the tray, an update) and the live meeting
//! (ADR 0132). The questions come in one order: the prompt draft, the keywords, the files, the
//! notes (`ask_unsaved`), and last the live meeting, since ending it cannot be taken back.

use gpui::{PromptButton, PromptLevel};
use mkrew_ui::meeting_view::Leaving;

use super::confirm_prompt::{ENDING_TITLE, MeetingEndAnswered};
use crate::*;

/// "Keep recording" first: Enter destroys nothing. Esc is Cancel.
const LEAVE_ANSWERS: [&str; 3] = ["Keep recording", "End meeting", "Cancel"];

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
            || self.ask_live_meeting(Box::new(again), window, cx)
    }

    /// A live meeting asks before the app ends: End meeting, Keep recording (the daemon goes on
    /// without a window) or Cancel.
    pub(crate) fn ask_live_meeting(
        &mut self,
        then: AfterSave,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let leaving = self.live.leaving(self.meeting_ending);
        if leaving == Leaving::Go {
            return false;
        }
        // Another question is open (Alt+F4 reaches here): answer it first.
        if window.has_active_prompt() {
            return true;
        }
        if leaving == Leaving::Wait {
            self.wait_for_meeting_end(then, window, cx);
            return true;
        }
        let Some(live) = self.live.live() else {
            return false;
        };
        // A long title would make a wall of the question.
        let title = &live.meeting.title;
        let title = match title.char_indices().nth(60) {
            Some((end, _)) => format!("{}…", title[..end].trim_end()),
            None => title.clone(),
        };
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("The meeting \"{title}\" is live."),
            Some("Mkrew can go on recording without its window."),
            &LEAVE_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await.ok();
            let _ = Shell::answer(&this, cx, |shell, window, cx| match choice {
                Some(0) => {
                    shell.live.keep_recording();
                    then(shell, window, cx);
                }
                Some(1) => shell.end_meeting_then(then, window, cx),
                _ => shell.way_out_cancelled(),
            });
        })
        .detach();
        true
    }

    /// Ends the live meeting; `then` runs once nothing is live any more.
    fn end_meeting_then(
        &mut self,
        then: AfterSave,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(meeting) = self.live.live().map(|live| live.meeting.id) else {
            return then(self, window, cx);
        };
        if self.end_meeting(meeting, window, cx) {
            self.wait_for_meeting_end(then, window, cx);
        } else {
            self.way_out_cancelled();
        }
    }

    /// Says that the meeting is ending, while `meeting.stop` is out. "Stay open" calls the way
    /// out off; the meeting still ends.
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
        cx.spawn_in(window, async move |this, cx| {
            let saved = answer.await.ok() == Some(1);
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if saved {
                    then(shell, window, cx);
                } else {
                    shell.way_out_cancelled();
                }
            });
        })
        .detach();
    }

    /// `meeting.stop` answered: the waiting dialog, if one is open, goes.
    pub(crate) fn meeting_end_answered(&mut self, saved: bool, cx: &mut Context<'_, Self>) {
        cx.set_global(MeetingEndAnswered { saved });
    }

    /// Mkrew stays after all (a question was cancelled, an update stopped): the choices made on
    /// the way out are taken back.
    pub(crate) fn way_out_cancelled(&mut self) {
        self.meeting_outbox.stayed();
        self.live.stayed();
    }

    /// The update restarts the recorder, so it waits for the end of the live meeting.
    pub(crate) fn meeting_holds_update(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let live = self.live.live().is_some();
        if live {
            self.toast_info(
                "End the meeting before the update: the update restarts the recorder.",
                cx,
            );
        }
        live
    }
}
