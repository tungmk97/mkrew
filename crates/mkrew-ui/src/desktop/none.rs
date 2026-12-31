//! Everything but Windows: nothing to show or hide, and no tray, so `has_tray` is false. On
//! macOS the window's ✕ hides the app anyway (`desktop::can_hide_on_close`, the Dock icon
//! brings it back); elsewhere it quits. The badge goes to the Dock on macOS
//! (`desktop::set_dock_badge`).

use super::TrayEvent;
use crate::attention::{Icon, TrayMenu};
use crate::launch::Jump;

pub struct Os;

impl Os {
    /// The receiver is closed at once: there is no tray to listen to.
    pub fn new(_id: &str, _tray_icon: bool) -> (Self, async_channel::Receiver<TrayEvent>) {
        (Self, async_channel::unbounded::<TrayEvent>().1)
    }

    pub fn attach(&mut self, _window: &gpui::Window) {}

    pub fn detach(&mut self, _window: &gpui::Window) {}

    pub fn has_tray(&self) -> bool {
        false
    }

    pub fn set_badge(&mut self, count: usize, _bg: u32, _ink: u32) {
        super::set_dock_badge(count);
    }

    pub fn reapply_badge(&self) {}

    pub fn flash(&mut self, _on: bool) {}

    pub fn set_tray(&self, _icon: Icon, _rgb: u32, _menu: TrayMenu) {}

    pub fn remove_tray(&self) {}

    pub fn hide_window(&mut self) {}

    pub fn show_window(&mut self) {}
}

// ponytail: gpui 0.3.7 writes plain text and images only, so formatted copy is Windows only; add
// NSPasteboard here when Mkrew is released for macOS.
/// `false`: the caller copies the plain text.
pub fn copy_rich(_text: &str, _html: &str) -> bool {
    false
}

/// Nothing to hide or show here (no tray: a window's ✕ ends the app).
pub fn set_window_shown(_window: &gpui::Window, _shown: bool) {}

/// The floating transcript is Windows only (SPEC §20O).
pub fn set_topmost(_window: &gpui::Window, _on: bool) {}

/// `false`: nothing hides a window here.
pub fn set_hidden_from_capture(_window: &gpui::Window, _hidden: bool) -> bool {
    false
}

pub fn add_resize_border(_window: &gpui::Window) {}

/// gpui-pre 0.3.7 exposes no reduced-motion setting here: motion stays on.
pub fn reduce_motion() -> bool {
    false
}

pub fn raise(_key: &str, _jump: Option<&Jump>) -> bool {
    false
}

pub fn running(_key: &str) -> bool {
    false
}
