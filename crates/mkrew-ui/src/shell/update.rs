//! In-app update (SPEC §20K, ADR 0071): the check, the title bar button and the apply step.

use mkrew_ui::update::{self, InstallKind, Release};

use crate::*;

const CURRENT: &str = env!("CARGO_PKG_VERSION");
/// How long the update waits silently for the machine windows to quit before it says what holds
/// it up (a window asking "Save changes?" waits for its user).
const MACHINES_GRACE: Duration = Duration::from_secs(10);
/// `window.prompt` answers; Cancel is also Esc. "What's new" opens the release page and asks
/// again.
const ANSWERS: [&str; 3] = ["Update", "What's new", "Cancel"];

impl Shell {
    /// Asks GitHub for the newest release. `manual` (palette) always answers with a toast.
    pub(crate) fn check_updates(
        &mut self,
        manual: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async { update::fetch_latest() })
                .await;
            let _ = this.update(cx, |shell, cx| shell.finish_check(manual, result, cx));
        })
        .detach();
    }

    fn finish_check(
        &mut self,
        manual: bool,
        result: anyhow::Result<Option<Release>>,
        cx: &mut Context<'_, Self>,
    ) {
        match result {
            Ok(Some(release)) if update::is_newer(&release.version, CURRENT) => {
                let fresh = self
                    .update
                    .as_ref()
                    .is_none_or(|known| known.version != release.version);
                if fresh || manual {
                    self.toast_info(format!("Mkrew {} is available", release.version), cx);
                }
                self.update = Some(release);
            }
            Ok(_) if manual => self.toast_info(format!("Mkrew {CURRENT} is up to date"), cx),
            Ok(_) => {}
            Err(error) => {
                tracing::warn!("update check: {error:#}");
                if manual {
                    self.toast_error(format!("Update check failed: {error:#}"), cx);
                }
            }
        }
        cx.notify();
    }

    /// The title bar button while a newer release is known; "Updating…" shows beside it
    /// while the download runs (the tooltip says which version).
    pub(crate) fn render_update_button(
        &self,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Div> {
        let release = self.update.as_ref()?;
        let text = if self.updating {
            format!("Downloading Mkrew {}…", release.version)
        } else {
            format!("Update to Mkrew {} (you have {CURRENT})", release.version)
        };
        let button = if self.updating {
            disabled_icon_button("update", Icon::CircleArrowUp, theme.accent_text, theme)
        } else {
            icon_button_in("update", Icon::CircleArrowUp, theme.accent_text, theme).on_click(
                cx.listener(|shell, _, window, cx| {
                    shell.start_update(window, cx);
                }),
            )
        }
        .tooltip(tooltip(theme, &text, ""));
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(space::XS))
                .child(button)
                .when(self.updating, |row| {
                    row.child(
                        div()
                            .text_size(font_size::META)
                            .text_color(rgb(theme.accent_text))
                            .child("Updating…"),
                    )
                }),
        )
    }

    /// Click on the update button: confirm, download, put in place, quit (the new version opens).
    pub(crate) fn start_update(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(release) = self.update.clone() else {
            return;
        };
        let kind = update::current_install();
        let asset = update::pick_asset(
            std::env::consts::OS,
            std::env::consts::ARCH,
            &release.assets,
        )
        .cloned();
        let (InstallKind::Inno { .. } | InstallKind::MacApp { .. }, Some(asset)) = (&kind, asset)
        else {
            cx.open_url(&release.page_url);
            return;
        };
        if self.meeting_holds_update(cx) {
            return;
        }
        let again: AfterSave = Box::new(|shell, window, cx| shell.start_update(window, cx));
        if self.ask_unsaved(again, window, cx) {
            return;
        }
        let working = self
            .sidebar
            .sessions()
            .iter()
            .filter(|s| s.kind == SessionKind::Agent && s.state == SessionState::Working)
            .count();
        let detail = update::prompt_detail(working);
        let answer = window.prompt(
            PromptLevel::Warning,
            &format!("Update to Mkrew {}?", release.version),
            Some(detail.as_str()),
            &ANSWERS,
            cx,
        );
        let page_url = release.page_url.clone();
        cx.spawn_in(window, async move |this, cx| {
            let choice = answer.await.ok();
            if choice == Some(1) {
                let _ = Shell::answer(&this, cx, |shell, window, cx| {
                    cx.open_url(&page_url);
                    shell.start_update(window, cx);
                });
                return;
            }
            if choice != Some(0) {
                let _ = this.update(cx, |shell, _| shell.way_out_cancelled());
                return;
            }
            let _ = this.update(cx, |shell, cx| {
                shell.updating = true;
                cx.notify();
            });
            let dir = std::env::temp_dir().join("mkrew-update");
            let file = cx
                .background_executor()
                .spawn(async move { update::download(&asset, &dir) })
                .await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| match file {
                Ok(file) => shell.apply_update(kind, file, window, cx),
                Err(error) => shell.update_failed(&error, cx),
            });
        })
        .detach();
    }

    /// The download is there: ask about Files edits made meanwhile (the installer closes the app),
    /// then put it in place and quit. Cancel leaves the app running; a click on ⬆ starts over.
    fn apply_update(
        &mut self,
        kind: InstallKind,
        file: std::path::PathBuf,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A meeting may have started while the update was asked about or downloaded.
        if self.meeting_holds_update(cx) {
            self.end_update(cx);
            self.way_out_cancelled();
            return;
        }
        let (again_kind, again_file) = (kind.clone(), file.clone());
        let again: AfterSave = Box::new(move |shell, window, cx| {
            shell.apply_update(again_kind, again_file, window, cx);
        });
        if self.ask_unsaved(again, window, cx) {
            self.end_update(cx);
            // The update stops here; `then` may never run.
            self.way_out_cancelled();
            return;
        }
        self.updating = true;
        // The installer replaces the exe the machine windows run: they quit first, each asking
        // about its own unsaved Files changes (they start again if the update fails). The
        // installer starts only when they are all gone.
        self.close_machines();
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let waiting = Instant::now();
            let mut told = false;
            loop {
                let Ok(open) = this.update(cx, |shell, _| shell.machines_open()) else {
                    return;
                };
                if !open {
                    break;
                }
                if !told && waiting.elapsed() >= MACHINES_GRACE {
                    told = true;
                    let _ = this.update(cx, |shell, cx| {
                        shell.toast_info("Close the machine windows to install the update.", cx);
                    });
                }
                cx.background_executor().timer(theme::STATUS_TICK).await;
            }
            // And while the machine windows were quitting.
            let held = this.update(cx, |shell, cx| {
                let held = shell.meeting_holds_update(cx);
                if held {
                    shell.end_update(cx);
                    shell.way_out_cancelled();
                    shell.start_machines();
                }
                held
            });
            if held.unwrap_or(true) {
                return;
            }
            let result = cx
                .background_executor()
                .spawn(async move { update::apply(&kind, &file) })
                .await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| match result {
                Ok(()) => shell.quit_ui(window, cx),
                Err(error) => shell.update_failed(&error, cx),
            });
        })
        .detach();
    }

    fn update_failed(&mut self, error: &anyhow::Error, cx: &mut Context<'_, Self>) {
        self.end_update(cx);
        self.way_out_cancelled();
        self.start_machines();
        self.toast_error(format!("Update failed: {error:#}"), cx);
    }

    /// The app stays: connect again if the daemon went away meanwhile, since no retry runs
    /// while `updating` (an update may have stopped the daemon).
    fn end_update(&mut self, cx: &mut Context<'_, Self>) {
        self.updating = false;
        if self.connection.is_none() {
            self.connect(cx);
        }
        cx.notify();
    }

    /// Palette "Global: Install mk command" (macOS app): links the (untranslocated) bundle's `mk`
    /// where Terminal finds it (`/usr/local/bin`, else `~/.local/bin`); a toast says where, or
    /// why not.
    pub(crate) fn install_mk_command(&mut self, cx: &mut Context<'_, Self>) {
        let InstallKind::MacApp { bundle } = update::current_install() else {
            self.toast_error(
                "Open Mkrew from Mkrew.app in /Applications to install the mk command.".to_owned(),
                cx,
            );
            return;
        };
        // The update already follows a translocated copy to the real bundle; when that failed,
        // a link would dangle once the translocation ends.
        if bundle.to_string_lossy().contains("/AppTranslocation/") {
            self.toast_error(
                "Mkrew runs from a temporary copy macOS made. Move Mkrew.app to /Applications, open it again, then install the mk command.".to_owned(),
                cx,
            );
            return;
        }
        let target = bundle.join("Contents").join("MacOS").join("mk");
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let path = mkrew_core::login_path::path()
            .map(std::ffi::OsStr::to_owned)
            .or_else(|| std::env::var_os("PATH"));
        let dirs = mkrew_ui::mk_install::link_dirs(home.as_deref());
        match mkrew_ui::mk_install::install(&target, &dirs, path.as_deref()) {
            Ok(linked) => {
                let folder = linked
                    .link
                    .parent()
                    .map_or_else(String::new, |dir| dir.display().to_string());
                let mut text = format!("mk is linked at {}.", linked.link.display());
                if !linked.on_path {
                    text.push_str(&format!(
                        " Add {folder} to your PATH to use it in Terminal."
                    ));
                }
                if let Some(old) = &linked.shadowed_by {
                    text.push_str(&format!(
                        " The older link {} cannot be replaced and still wins in Terminal. In Terminal: sudo ln -sf '{}' {}",
                        old.display(),
                        target.display(),
                        old.display()
                    ));
                }
                self.toast_info(text, cx);
            }
            Err(error) => {
                tracing::warn!("install the mk command: {error}");
                self.toast_error(
                    format!(
                        "Cannot install mk: {error}. In Terminal: sudo mkdir -p /usr/local/bin && sudo ln -s '{}' /usr/local/bin/mk",
                        target.display()
                    ),
                    cx,
                );
            }
        }
    }
}
