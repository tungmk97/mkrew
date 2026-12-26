//! "Quit Mkrew" and "Restart Mkrew" (SPEC §20J, ADR 0134): the daemon and every session stop
//! too, unlike "Quit UI" (`quit_ui`).

use mkrew_protocol::PROTOCOL_VERSION;
use mkrew_ui::exit::{self, Way};

use crate::*;

/// How long the last saves may take before the daemon is stopped anyway.
const SAVE_GRACE: Duration = Duration::from_secs(2);
/// How long a connect under way, and before a restart the machine windows, are waited for.
const CLOSE_GRACE: Duration = Duration::from_secs(10);

impl Shell {
    /// Asks about unsaved work, then about the sessions that stop, then about a live meeting
    /// (last: ending it cannot be taken back), and ends Mkrew with its daemon.
    pub(crate) fn leave(&mut self, way: Way, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.leaving {
            return;
        }
        if self.updating {
            self.toast_info("An update is being installed; it restarts Mkrew.", cx);
            return;
        }
        let again: AfterSave = Box::new(move |shell, window, cx| shell.leave(way, window, cx));
        if self.ask_unsaved(again, window, cx) || window.has_active_prompt() {
            self.restore_window(window, cx);
            return;
        }
        let (mut agents, mut working, mut terminals) = (0, 0, 0);
        for session in self.sidebar.sessions() {
            match (session.kind, session.state) {
                (_, SessionState::Exited) => {}
                (SessionKind::Agent, state) => {
                    agents += 1;
                    working += usize::from(state == SessionState::Working);
                }
                (SessionKind::Shell, _) => terminals += 1,
            }
        }
        if agents + terminals == 0 {
            return self.stop_and_leave(way, window, cx);
        }
        self.restore_window(window, cx);
        let answer = window.prompt(
            PromptLevel::Warning,
            way.question(),
            Some(exit::prompt_detail(agents, working, terminals).as_str()),
            &[way.verb(), "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let confirmed = answer.await.ok() == Some(0);
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if confirmed {
                    shell.stop_and_leave(way, window, cx);
                } else {
                    shell.way_out_cancelled();
                }
            });
        })
        .detach();
    }

    /// The sessions may stop: sends the last saves, stops the daemon, then ends.
    fn stop_and_leave(&mut self, way: Way, window: &mut Window, cx: &mut Context<'_, Self>) {
        let again =
            move || -> AfterSave { Box::new(move |shell, w, cx| shell.stop_and_leave(way, w, cx)) };
        if self.ask_unsaved(again(), window, cx)
            || self.ask_live_meeting(again(), false, window, cx)
        {
            self.restore_window(window, cx);
            return;
        }
        self.leaving = true;
        self.toast_info(way.progress(), cx);
        self.save_before_exit(cx);
        let saves = std::mem::take(&mut self.db_flushes);
        let paths = self.paths.clone();
        cx.spawn_in(window, async move |this, cx| {
            let saved = async {
                for save in saves {
                    save.await;
                }
            };
            let late = cx.background_executor().timer(SAVE_GRACE);
            futures_lite::future::or(saved, late).await;
            // A connect under way may still start a daemon. A machine window that is still
            // closing would keep the restarted Mkrew from opening it again.
            let waiting = Instant::now();
            while waiting.elapsed() < CLOSE_GRACE {
                let Ok(busy) = this.update(cx, |shell, _| {
                    matches!(shell.status, Status::Connecting)
                        || (way == Way::Restart && shell.machines_open())
                }) else {
                    return;
                };
                if !busy {
                    break;
                }
                cx.background_executor().timer(theme::STATUS_TICK).await;
            }
            let stopped = cx
                .background_executor()
                .spawn(async move { mkrew_ui::connect::stop(&paths, PROTOCOL_VERSION) })
                .await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                shell.finish_leave(way, stopped, window, cx);
            });
        })
        .detach();
    }

    fn finish_leave(
        &mut self,
        way: Way,
        stopped: anyhow::Result<()>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Err(error) = stopped {
            return self.leave_failed(way, &error, cx);
        }
        // Typed while the daemon stopped: Mkrew stays, and connects again to save it.
        let again: AfterSave = Box::new(move |shell, window, cx| shell.leave(way, window, cx));
        if self.ask_unsaved(again, window, cx) {
            return self.stay(cx);
        }
        if way == Way::Restart
            && let Err(error) = exit::relaunch()
        {
            return self.leave_failed(way, &error, cx);
        }
        self.desktop.remove_tray();
        cx.quit();
    }

    fn leave_failed(&mut self, way: Way, error: &anyhow::Error, cx: &mut Context<'_, Self>) {
        self.stay(cx);
        self.toast_error(format!("{} failed: {error:#}", way.verb()), cx);
    }

    /// Mkrew goes on: connects again (which starts a stopped daemon).
    fn stay(&mut self, cx: &mut Context<'_, Self>) {
        self.leaving = false;
        self.way_out_cancelled();
        self.start_machines();
        if self.connection.is_none() {
            self.connect(cx);
        }
    }
}
