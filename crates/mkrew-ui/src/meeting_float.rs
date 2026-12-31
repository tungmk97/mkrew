//! The floating transcript without its window (ADR 0153): what a row shows, the lines about its
//! state, and where it opens.

use gpui::{Bounds, Pixels, point, px, size};
use serde::{Deserialize, Serialize};

use crate::detached::SavedBounds;
use crate::theme;
use crate::window_place::{self, Placement};

/// What a row shows. It changes this window only, not the meeting's translation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    Both,
    Original,
    Translation,
}

impl Language {
    pub fn next(self) -> Self {
        match self {
            Self::Both => Self::Original,
            Self::Original => Self::Translation,
            Self::Translation => Self::Both,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Both => "EN + VI",
            Self::Original => "EN",
            Self::Translation => "VI",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Self::Both => "Showing the original and the translation",
            Self::Original => "Showing the original only",
            Self::Translation => "Showing the translation only",
        }
    }
}

/// One text of a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    Original,
    Translation,
}

/// The text of a row, and the one under it. A row without a translation ("Me", or one that is
/// still being translated) shows its original: no row is empty.
pub fn cells(language: Language, translated: bool) -> (Cell, Option<Cell>) {
    match (language, translated) {
        (Language::Both, true) => (Cell::Original, Some(Cell::Translation)),
        (Language::Translation, true) => (Cell::Translation, None),
        (Language::Original, _) | (_, false) => (Cell::Original, None),
    }
}

/// A line over the words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notice {
    NotConnected,
    Ended,
    /// Windows refused to hide the window from a shared screen.
    Exposed,
    /// A later read failed: words may be missing.
    Unread(String),
    Problem(String),
}

/// The lines to show, the most important first. Without the daemon the rest is a guess.
pub fn notices(
    connected: bool,
    live: bool,
    exposed: bool,
    unread: Option<String>,
    problem: Option<String>,
) -> Vec<Notice> {
    let state = match (connected, live) {
        (false, _) => Some(Notice::NotConnected),
        (true, false) => Some(Notice::Ended),
        (true, true) => problem.map(Notice::Problem),
    };
    (exposed.then_some(Notice::Exposed).into_iter())
        .chain(unread.filter(|_| connected).map(Notice::Unread))
        .chain(state)
        .collect()
}

/// What `windows.json` keeps of the window.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedFloat {
    pub bounds: SavedBounds,
    #[serde(default)]
    pub language: Language,
}

/// Where the window opens: its saved place while a display shows it, else the bottom right of
/// the display that holds `near` (Mkrew's window).
pub fn opening_bounds(
    saved: Option<&SavedBounds>,
    near: Bounds<Pixels>,
    displays: &[Bounds<Pixels>],
    primary: Option<Bounds<Pixels>>,
) -> Bounds<Pixels> {
    let wanted = match saved {
        Some(saved) => window_place::saved_rect(saved),
        None => {
            let center = near.center();
            let display = (displays.iter().copied())
                .find(|display| display.contains(&center))
                .or(primary)
                .unwrap_or(near);
            let size = size(
                px(theme::MEETING_FLOAT_WIDTH),
                px(theme::MEETING_FLOAT_HEIGHT),
            );
            let margin = px(theme::MEETING_FLOAT_MARGIN);
            let origin = point(
                display.right() - size.width - margin,
                display.bottom() - size.height - margin,
            );
            Bounds::new(origin, size)
        }
    };
    let least = size(
        px(theme::MEETING_FLOAT_MIN_WIDTH),
        px(theme::MEETING_FLOAT_MIN_HEIGHT),
    );
    let fitted = window_place::restored(wanted, Placement::Windowed, least, displays, primary);
    Placement::of(fitted).1
}

#[cfg(test)]
mod tests;
