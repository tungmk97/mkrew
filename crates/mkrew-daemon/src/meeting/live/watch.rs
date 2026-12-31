//! Notices a meeting that the user forgot to end: silence is streamed, and paid for, too.
//! New text counts as speech, not loudness: a fan would keep a meeting alive for ever.

use std::time::{Duration, Instant};

#[derive(Clone, Copy)]
pub struct Limits {
    /// Without new text for this long: warn.
    pub quiet: Duration,
    /// Without new text for this long: end the meeting.
    pub end: Duration,
    /// Live for this long: remind once, whatever is said.
    pub long: Duration,
}

/// The notifications (`hub.rs`) name these times.
pub const LIMITS: Limits = Limits {
    quiet: Duration::from_secs(10 * 60),
    end: Duration::from_secs(15 * 60),
    long: Duration::from_secs(4 * 3_600),
};

/// A longer step means the system slept; that time is not quiet time.
const STEP_MAX: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alert {
    Quiet,
    End,
    Long,
}

pub(super) struct Watch {
    limits: Limits,
    started: Instant,
    at: Instant,
    quiet: Duration,
    warned: bool,
    reminded: bool,
}

impl Watch {
    pub(super) fn new(limits: Limits, started: Instant) -> Self {
        Self {
            limits,
            started,
            at: started,
            quiet: Duration::ZERO,
            warned: false,
            reminded: false,
        }
    }

    /// New text came.
    pub(super) fn heard(&mut self) {
        self.quiet = Duration::ZERO;
        self.warned = false;
    }

    /// Time passed; it counts as quiet only while the provider is `listening`.
    pub(super) fn step(&mut self, now: Instant, listening: bool) -> Option<Alert> {
        let passed = now.saturating_duration_since(self.at).min(STEP_MAX);
        self.at = now;
        if listening {
            self.quiet += passed;
        }
        if self.quiet >= self.limits.end {
            // Said once; a meeting that is still there after this starts over.
            self.heard();
            return Some(Alert::End);
        }
        if self.quiet >= self.limits.quiet && !self.warned {
            self.warned = true;
            return Some(Alert::Quiet);
        }
        if now.saturating_duration_since(self.started) >= self.limits.long && !self.reminded {
            self.reminded = true;
            return Some(Alert::Long);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Steps once a second over `secs`, and gives the second of each alert.
    fn run(watch: &mut Watch, secs: std::ops::RangeInclusive<u64>, on: bool) -> Vec<(u64, Alert)> {
        let started = watch.started;
        secs.filter_map(|s| Some((s, watch.step(started + Duration::from_secs(s), on)?)))
            .collect()
    }

    fn watch() -> Watch {
        Watch::new(LIMITS, Instant::now())
    }

    #[test]
    fn silence_warns_after_10_minutes_and_ends_after_15() {
        let alerts = run(&mut watch(), 1..=900, true);
        assert_eq!(alerts, [(600, Alert::Quiet), (900, Alert::End)]);
    }

    #[test]
    fn new_text_starts_the_time_over() {
        let mut watch = watch();
        assert_eq!(run(&mut watch, 1..=899, true), [(600, Alert::Quiet)]);
        watch.heard();
        let alerts = run(&mut watch, 900..=1_799, true);
        assert_eq!(alerts, [(1_499, Alert::Quiet), (1_799, Alert::End)]);
    }

    #[test]
    fn an_outage_and_a_system_sleep_are_not_quiet_time() {
        let mut watch = watch();
        assert_eq!(run(&mut watch, 1..=300, true), []);
        assert_eq!(run(&mut watch, 301..=3_000, false), []);
        // A sleep of two hours counts as one second.
        assert_eq!(run(&mut watch, 10_200..=10_498, true), []);
        assert_eq!(
            run(&mut watch, 10_499..=10_499, true),
            [(10_499, Alert::Quiet)]
        );
    }

    #[test]
    fn a_long_talk_is_reminded_once_and_never_ended() {
        let mut watch = watch();
        let mut alerts = Vec::new();
        for s in 1..=30_000 {
            watch.heard();
            alerts.extend(run(&mut watch, s..=s, true));
        }
        assert_eq!(alerts, [(14_400, Alert::Long)]);
    }
}
