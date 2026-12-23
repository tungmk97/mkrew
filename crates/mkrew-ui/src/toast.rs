//! In-app toasts (SPEC §14): a short queue of messages drawn bottom-right over the content.
//! Pure: the time is passed in, so the tests need no clock. `shell/toasts.rs` draws it and
//! the status tick expires it.

use std::time::Instant;

use crate::theme::{TOAST_DURATION, motion};

/// Most toasts shown at once; a new one past this drops the oldest.
pub const MAX_VISIBLE: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Info,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    /// Never reused, so a late click on ✕ cannot close a newer toast.
    pub id: u64,
    pub kind: Kind,
    pub text: String,
    /// It is dropped by the first [`Toasts::expire`] at or after this time.
    pub expires: Instant,
    /// The pointer is over it: it does not expire; leaving restarts the full time.
    pub hovered: bool,
}

/// The shown toasts, oldest first.
#[derive(Debug, Default)]
pub struct Toasts {
    next_id: u64,
    items: Vec<Toast>,
    /// Hidden ones fading out in their place, and since when.
    leaving: Vec<(Toast, Instant)>,
    last_error: Option<String>,
}

impl Toasts {
    /// Shows `text`. The same kind and text as a toast already shown restarts that one instead
    /// of stacking a copy (a failure that repeats); past [`MAX_VISIBLE`] the oldest goes.
    pub fn push(&mut self, kind: Kind, text: impl Into<String>, now: Instant) {
        let text = text.into();
        if kind == Kind::Error {
            self.last_error = Some(text.clone());
        }
        // Overflow of an `Instant` is not reachable in practice; if it ever were, the toast
        // would just hide at the next tick.
        let expires = now.checked_add(TOAST_DURATION).unwrap_or(now);
        if let Some(shown) = self
            .items
            .iter_mut()
            .find(|toast| toast.kind == kind && toast.text == text)
        {
            shown.expires = expires;
            return;
        }
        self.leaving
            .retain(|(toast, _)| toast.kind != kind || toast.text != text);
        self.next_id += 1;
        self.items.push(Toast {
            id: self.next_id,
            kind,
            text,
            expires,
            hovered: false,
        });
        if self.items.len() > MAX_VISIBLE {
            let oldest = self.items.remove(0);
            self.leaving.push((oldest, now));
        }
    }

    /// The ✕ of toast `id`. False when it is already gone.
    pub fn dismiss(&mut self, id: u64, now: Instant) -> bool {
        self.hide(|toast| toast.id == id, now)
    }

    /// Moves the toasts `goes` picks to the leaving ones.
    fn hide(&mut self, goes: impl Fn(&Toast) -> bool, now: Instant) -> bool {
        let before = self.items.len();
        let (gone, kept) = std::mem::take(&mut self.items).into_iter().partition(goes);
        self.items = kept;
        let gone: Vec<Toast> = gone;
        self.leaving
            .extend(gone.into_iter().map(|toast| (toast, now)));
        self.items.len() != before
    }

    /// The pointer entered (`true`) or left (`false`) toast `id`. Leaving restarts its time.
    pub fn set_hovered(&mut self, id: u64, hovered: bool, now: Instant) {
        if let Some(toast) = self.items.iter_mut().find(|toast| toast.id == id) {
            if toast.hovered && !hovered {
                toast.expires = now.checked_add(TOAST_DURATION).unwrap_or(now);
            }
            toast.hovered = hovered;
        }
    }

    /// Drops what has expired by `now` (a hovered one stays). True when something went (the
    /// window needs a redraw).
    pub fn expire(&mut self, now: Instant) -> bool {
        self.hide(|toast| !toast.hovered && toast.expires <= now, now)
    }

    /// Some toast is fading out: [`Toasts::purge`] has to run once it ended.
    pub fn is_leaving(&self) -> bool {
        !self.leaving.is_empty()
    }

    /// Drops the leaving toasts whose fade ended by `now`. True when one went.
    pub fn purge(&mut self, now: Instant) -> bool {
        let before = self.leaving.len();
        (self.leaving).retain(|(_, since)| now.duration_since(*since) < motion::SLOW);
        self.leaving.len() != before
    }

    pub fn items(&self) -> &[Toast] {
        &self.items
    }

    /// The shown and the leaving (`true`) toasts, oldest first.
    pub fn drawn(&self) -> Vec<(&Toast, bool)> {
        let leaving = self.leaving.iter().map(|(toast, _)| (toast, true));
        let mut drawn: Vec<_> = (self.items.iter().map(|toast| (toast, false)))
            .chain(leaving)
            .collect();
        drawn.sort_by_key(|(toast, _)| toast.id);
        drawn
    }

    /// The text of the newest error toast shown this run, kept after the toast hid ("Copy last
    /// error").
    pub fn last_error(&self) -> Option<&str> {
        self.last_error.as_deref()
    }

    /// "Dismiss notifications": every toast goes.
    pub fn clear(&mut self) {
        self.items.clear();
        self.leaving.clear();
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;
    use crate::theme::TOAST_DURATION;

    fn later(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    fn texts(toasts: &Toasts) -> Vec<&str> {
        toasts
            .items()
            .iter()
            .map(|toast| toast.text.as_str())
            .collect()
    }

    #[test]
    fn a_toast_hides_exactly_when_toast_duration_has_passed() {
        let base = Instant::now();
        let mut toasts = Toasts::default();
        toasts.push(Kind::Error, "Cannot save the theme", base);
        assert!(!toasts.expire(base + TOAST_DURATION - Duration::from_millis(1)));
        assert_eq!(texts(&toasts), ["Cannot save the theme"]);
        assert!(toasts.expire(base + TOAST_DURATION));
        assert!(toasts.items().is_empty());
        assert!(
            !toasts.expire(base + TOAST_DURATION * 2),
            "nothing left to drop"
        );
    }

    #[test]
    fn the_oldest_toast_expires_first_and_the_newer_one_keeps_its_own_time() {
        let base = Instant::now();
        let half = TOAST_DURATION / 2;
        let mut toasts = Toasts::default();
        toasts.push(Kind::Info, "a", base);
        toasts.push(Kind::Info, "b", base + half);
        assert!(toasts.expire(base + TOAST_DURATION));
        assert_eq!(texts(&toasts), ["b"]);
        assert!(toasts.expire(base + half + TOAST_DURATION));
        assert!(toasts.items().is_empty());
    }

    #[test]
    fn a_full_stack_drops_the_oldest_and_a_repeat_drops_nothing() {
        let base = Instant::now();
        let mut toasts = Toasts::default();
        for text in ["a", "b", "c", "d"] {
            toasts.push(Kind::Error, text, base);
        }
        assert_eq!(toasts.items().len(), MAX_VISIBLE);
        assert_eq!(texts(&toasts), ["b", "c", "d"], "the oldest went");
        let ids: Vec<u64> = toasts.items().iter().map(|toast| toast.id).collect();
        toasts.push(Kind::Error, "b", later(base, 1));
        let again: Vec<u64> = toasts.items().iter().map(|toast| toast.id).collect();
        assert_eq!(again, ids, "a repeat of a shown message drops nobody");
    }

    #[test]
    fn the_same_message_restarts_its_toast_instead_of_stacking() {
        let base = Instant::now();
        let mut toasts = Toasts::default();
        toasts.push(Kind::Error, "Cannot follow in Zed: not found", base);
        let first = toasts.items()[0].id;
        let again = later(base, 3_000);
        toasts.push(Kind::Error, "Cannot follow in Zed: not found", again);
        assert_eq!(toasts.items().len(), 1);
        assert_eq!(toasts.items()[0].id, first);
        assert!(
            !toasts.expire(base + TOAST_DURATION),
            "restarted: the first start no longer counts"
        );
        assert!(toasts.expire(again + TOAST_DURATION));
        // The same words with another kind are another message.
        toasts.push(Kind::Info, "x", base);
        toasts.push(Kind::Error, "x", base);
        assert_eq!(toasts.items().len(), 2);
    }

    #[test]
    fn dismiss_removes_only_its_toast_and_a_late_click_is_harmless() {
        let base = Instant::now();
        let mut toasts = Toasts::default();
        toasts.push(Kind::Info, "a", base);
        toasts.push(Kind::Info, "b", base);
        let a = toasts.items()[0].id;
        assert!(toasts.dismiss(a, base));
        assert_eq!(texts(&toasts), ["b"]);
        assert!(
            !toasts.dismiss(a, base),
            "already gone: expired or clicked twice"
        );
        assert_eq!(texts(&toasts), ["b"]);
        toasts.push(Kind::Info, "c", base);
        assert_ne!(toasts.items()[1].id, a, "ids are never reused");
    }

    #[test]
    fn a_hovered_toast_stays_and_leaving_restarts_the_full_time() {
        let base = Instant::now();
        let mut toasts = Toasts::default();
        toasts.push(Kind::Error, "a", base);
        let id = toasts.items()[0].id;
        toasts.set_hovered(id, true, later(base, 1_000));
        assert!(!toasts.expire(base + TOAST_DURATION * 10), "paused");
        let left = base + TOAST_DURATION * 10;
        toasts.set_hovered(id, false, left);
        assert!(!toasts.expire(left + TOAST_DURATION - Duration::from_millis(1)));
        assert!(toasts.expire(left + TOAST_DURATION));
        // A late event for a gone toast is harmless.
        toasts.set_hovered(id, false, left);
    }

    #[test]
    fn the_last_error_outlives_its_toast() {
        let base = Instant::now();
        let mut toasts = Toasts::default();
        assert_eq!(toasts.last_error(), None);
        toasts.push(Kind::Info, "Copied", base);
        assert_eq!(toasts.last_error(), None, "an info toast is not an error");
        toasts.push(Kind::Error, "Cannot save the theme", base);
        toasts.push(Kind::Error, "Cannot push", base);
        assert_eq!(toasts.last_error(), Some("Cannot push"));
        toasts.expire(base + TOAST_DURATION);
        assert!(toasts.items().is_empty());
        assert_eq!(
            toasts.last_error(),
            Some("Cannot push"),
            "kept after it hid"
        );
    }

    #[test]
    fn clear_drops_every_toast() {
        let base = Instant::now();
        let mut toasts = Toasts::default();
        toasts.push(Kind::Error, "a", base);
        toasts.push(Kind::Info, "b", base);
        toasts.clear();
        assert!(toasts.items().is_empty());
        assert_eq!(toasts.last_error(), Some("a"));
    }

    #[test]
    fn a_hidden_toast_leaves_in_its_place_and_a_repeat_replaces_it() {
        let base = Instant::now();
        let mut toasts = Toasts::default();
        toasts.push(Kind::Error, "one", base);
        toasts.push(Kind::Error, "two", base);
        let one = toasts.items()[0].id;
        toasts.dismiss(one, base);
        let drawn = |toasts: &Toasts| -> Vec<(String, bool)> {
            (toasts.drawn().into_iter())
                .map(|(toast, leaving)| (toast.text.clone(), leaving))
                .collect()
        };
        assert_eq!(
            drawn(&toasts),
            [("one".into(), true), ("two".into(), false)]
        );
        toasts.push(Kind::Error, "one", base);
        assert_eq!(
            drawn(&toasts),
            [("two".into(), false), ("one".into(), false)]
        );
        toasts.expire(base + TOAST_DURATION);
        assert!(!toasts.purge(base + TOAST_DURATION), "still fading");
        assert!(toasts.purge(base + TOAST_DURATION + motion::SLOW));
        assert!(toasts.drawn().is_empty() && !toasts.is_leaving());
        // One past the most shown fades out too.
        for text in ["a", "b", "c", "d"] {
            toasts.push(Kind::Info, text, base);
        }
        assert_eq!(toasts.items().len(), MAX_VISIBLE);
        assert_eq!(drawn(&toasts)[0], ("a".into(), true));
    }
}
