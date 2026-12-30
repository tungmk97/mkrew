//! Audio, video, PDF and AVIF in a media view (SPEC §12A, ADR 0146): the OS web view shows the
//! file with its own controls, over the view's body. Windows only, on files of this computer.

use crate::shell::browser::host_active;
use crate::shell::media_pane::{MediaPane, MediaSlot};
use crate::*;
use mkrew_ui::browser::{NativeView, PageEvent, Parent, file_url, keys};
use mkrew_ui::media::Kind;

/// Runs before a tab's page: its file waits for Play (a restored tab must not start to sound).
const HOLD: &str = r#"new MutationObserver((_, seen) => {
  const media = document.querySelector("video");
  if (media) { media.autoplay = false; seen.disconnect(); }
}).observe(document, { childList: true, subtree: true });"#;

const TOGGLE: &str =
    r#"(m => m && (m.paused ? m.play() : m.pause()))(document.querySelector("video"))"#;

/// The player of one media view; it goes, and its sound with it, when the view goes.
pub(crate) struct Player {
    /// Names its page's events (`Shell.page_events`).
    id: Ulid,
    /// The window its page is a child of.
    host: HostId,
    /// The page, once built, or why there is none.
    page: Option<Result<NativeView, String>>,
    /// The page has the keyboard.
    keys: bool,
}

impl Player {
    fn native(&self) -> Option<&NativeView> {
        self.page.as_ref()?.as_ref().ok()
    }

    /// The keyboard goes back to the window if the page has it.
    pub(crate) fn give_keys_back(&mut self) {
        if std::mem::take(&mut self.keys)
            && let Some(native) = self.native()
        {
            native.focus_parent();
        }
    }
}

impl Shell {
    /// Why such files do not show in Mkrew here, if so.
    fn play_blocked(&self) -> Option<String> {
        if let Some(name) = self.machine_name() {
            return Some(mkrew_ui::machines::opens_local_files_only(name));
        }
        // ponytail: WKWebView reads no `file://` page through `load_url` (as `open_html_page`)
        // and Linux has no web view; a custom protocol would give macOS the player.
        if cfg!(not(windows)) {
            return Some("This file opens in its default app.".into());
        }
        (mkrew_ui::browser::available().err()).map(|reason| reason.to_string())
    }

    /// The views of files that play which `host` shows now.
    fn shown_players(&self, host: HostId, window: &Window) -> Vec<MediaSlot> {
        let mut shown: Vec<MediaSlot> = (self.tab_scope(window))
            .and_then(|(project, tab_id)| {
                Some((project, self.tabs.get(&project)?.tab(tab_id)?.shown()))
            })
            .into_iter()
            .flat_map(|(project_id, keys)| {
                keys.into_iter().filter_map(move |key| match key {
                    PaneKey::File(file) => Some(MediaSlot {
                        project_id,
                        file,
                        floating: false,
                    }),
                    _ => None,
                })
            })
            .collect();
        if self.view(host) == View::Terminals {
            shown.extend(
                (self.floating.as_ref())
                    .filter(|floating| floating.host == host)
                    .map(|floating| floating.slot()),
            );
        }
        shown.retain(|slot| Kind::of(&slot.file.path) == Some(Kind::Page));
        shown
    }

    /// Something GPUI draws is over `slot`'s page: the page hides (it paints above GPUI).
    fn player_covered(&self, slot: &MediaSlot, cx: &App) -> bool {
        if slot.floating {
            self.page_covered(cx)
        } else {
            self.browser_overlay(cx)
        }
    }

    /// Runs at the start of `host`'s render, like `prepare_browsers`: builds the players this
    /// window shows and hides its others.
    pub(crate) fn prepare_players(
        &mut self,
        host: HostId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let shown = self.shown_players(host, window);
        let hidden: Vec<MediaSlot> = (self.media_panes.iter())
            .filter(|(slot, pane)| {
                pane.player.as_ref().is_some_and(|p| p.host == host)
                    && (!shown.contains(slot) || self.player_covered(slot, cx))
            })
            .map(|(slot, _)| slot.clone())
            .collect();
        for slot in &hidden {
            if let Some(player) = self.player_mut(slot) {
                player.give_keys_back();
                if let Some(native) = player.native() {
                    native.set_shown(false);
                }
            }
        }
        if self.play_blocked().is_some() {
            return;
        }
        for slot in shown {
            // A page built in another window is built again here (ADR 0111).
            let has = (self.media_panes.get(&slot))
                .is_none_or(|pane| pane.player.as_ref().is_some_and(|p| p.host == host));
            if !has {
                self.build_player(slot, host, window, cx);
            }
        }
    }

    fn player_mut(&mut self, slot: &MediaSlot) -> Option<&mut Player> {
        self.media_panes.get_mut(slot)?.player.as_mut()
    }

    fn build_player(
        &mut self,
        slot: MediaSlot,
        host: HostId,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let path = self.target_file(slot.project_id, slot.file.task, &slot.file.path);
        let keys = self.player_keys();
        let Some(pane) = self.media_panes.get_mut(&slot) else {
            return;
        };
        let id = Ulid::new();
        let player = pane.player.insert(Player {
            id,
            host,
            page: None,
            keys: false,
        });
        let (parent, path) = match (Parent::of(window), path) {
            (Ok(parent), Some(path)) => (parent, path),
            (Err(error), _) => {
                player.page = Some(Err(error));
                return;
            }
            (_, None) => {
                player.page = Some(Err("Cannot read this file.".into()));
                return;
            }
        };
        let mut script = keys::init_script(&keys);
        if !slot.floating {
            script.push_str(HOLD);
        }
        let dark = theme::slot_is_dark(cx.theme().mode, theme::os_dark(window));
        let data_dir = self.paths.data_dir.join("WebView2");
        let events = self.page_events.clone();
        let window_id = window.window_handle().window_id();
        // Built from a task, with nothing borrowed (see `Parent`).
        cx.spawn(async move |this, cx| {
            if slot.floating {
                // The page would take the second click of a double click, and stepping through
                // a folder would build one per file.
                cx.background_executor()
                    .timer(theme::MEDIA_PLAY_DELAY)
                    .await;
            }
            let wanted = this.update(cx, |shell, _| {
                shell.player_mut(&slot).is_some_and(|p| p.id == id)
            });
            let open = cx.update(|cx| {
                cx.windows()
                    .iter()
                    .any(|window| window.window_id() == window_id)
            });
            if !wanted.unwrap_or(false) || !open {
                return;
            }
            let page = if path.is_file() {
                NativeView::build(
                    &parent,
                    id,
                    &file_url(&path.to_string_lossy()),
                    script,
                    dark,
                    Some(&data_dir),
                    events,
                )
            } else {
                Err("This file was removed.".into())
            };
            if let Err(error) = &page {
                tracing::warn!(%id, "media: cannot build the player: {error}");
            }
            let _ = this.update(cx, |shell, cx| {
                // A view closed or moved meanwhile drops the page.
                if let Some(player) = shell.player_mut(&slot).filter(|p| p.id == id) {
                    player.page = Some(page);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The combos a player's page posts back: those of a browser page, and Esc.
    fn player_keys(&self) -> Vec<String> {
        let mut keys = keys::forwarded(&self.keymap);
        keys.push("escape".into());
        keys
    }

    /// What the page of player `id` reported (`page_event`): only one on screen in the active
    /// window has a say.
    pub(crate) fn player_event(&mut self, id: Ulid, event: PageEvent, cx: &mut Context<'_, Self>) {
        let found = self.media_panes.iter_mut().find_map(|(slot, pane)| {
            let player = pane.player.as_mut().filter(|player| player.id == id)?;
            Some((slot.clone(), player))
        });
        let Some((slot, player)) = found else {
            return;
        };
        let host = player.host;
        if !player.native().is_some_and(NativeView::is_shown)
            || !host_active(host, &self.space_handles, &self.window_handles, cx)
        {
            return;
        }
        match event {
            PageEvent::Focus => {
                player.keys = true;
                if !slot.floating {
                    self.focus_pane_key(slot.project_id, &PaneKey::File(slot.file.clone()));
                }
                self.in_window(host, cx, move |shell, window, cx| {
                    if let Some(pane) = shell.media_panes.get(&slot) {
                        window.focus(&pane.focus, cx);
                    }
                });
            }
            PageEvent::Key(name) if player.keys => {
                self.in_window(host, cx, move |shell, window, cx| {
                    if name == "escape" {
                        if slot.floating {
                            shell.close_floating(window, cx);
                        }
                        return;
                    }
                    if shell.focused_media(window).as_ref() != Some(&slot)
                        || !keys::forwarded(&shell.keymap).contains(&name)
                    {
                        return;
                    }
                    let command = gpui::Keystroke::parse(&name)
                        .ok()
                        .and_then(|keystroke| shell.keymap.forwarded_command(&keystroke));
                    if let Some(command) = command {
                        shell.run(&Run(command), window, cx);
                    }
                });
            }
            _ => return,
        }
        cx.notify();
    }

    /// Space in the floating preview: play or pause.
    pub(crate) fn toggle_floating_play(&self) {
        let player = (self.floating.as_ref())
            .and_then(|floating| self.media_panes.get(&floating.slot()))
            .and_then(|pane| pane.player.as_ref());
        if let Some(native) = player.and_then(Player::native) {
            native.script(TOGGLE);
        }
    }

    /// The body of a media view whose file plays.
    pub(crate) fn render_player(
        &self,
        slot: &MediaSlot,
        pane: Option<&MediaPane>,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let page = pane
            .and_then(|pane| pane.player.as_ref())
            .and_then(|player| player.page.as_ref());
        let reason = match (self.play_blocked(), page) {
            (Some(reason), _) => reason,
            (None, Some(Err(error))) => error.clone(),
            (None, Some(Ok(native))) => {
                return div()
                    .flex_1()
                    .min_h_0()
                    // The page is square: it stays inside the preview's round corners.
                    .m(px(space::L))
                    .child(native.surface(!self.player_covered(slot, cx)))
                    .into_any_element();
            }
            (None, None) => {
                return message(theme, None, "Loading…".into(), None)
                    .flex_1()
                    .into_any_element();
            }
        };
        let path = (self.machine_name().is_none())
            .then(|| self.target_file(slot.project_id, slot.file.task, &slot.file.path))
            .flatten();
        message(theme, None, reason.into(), None)
            .flex_1()
            .children(path.map(|path| {
                button("media-default-app", "Open in default app", theme, true)
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_with_system(&path)))
            }))
            .into_any_element()
    }
}
