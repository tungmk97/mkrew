//! Per-session state machine and send-queue policy (SPEC §6, §8).
//!
//! Pure: no clock, no I/O. The daemon passes `now` and the last lines of the session's emulated
//! screen into every call, so tests drive it with a fake clock.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use mkrew_protocol::SessionState;
use regex::Regex;
use ulid::Ulid;

use crate::profile::{StateConfig, StateMode};

/// After a hook event, screen detection is suppressed for this long (SPEC §6).
pub const HOOK_PRIORITY: Duration = Duration::from_secs(10);

/// How many trailing non-blank screen lines `needs_input_patterns` are matched against.
/// Small on purpose: an answered prompt must scroll out of this window for the session to
/// leave `needs_input`. The daemon builds only these rows (`Emulator::tail_to_cursor`) of the screen up to the cursor row.
pub const PATTERN_TAIL_LINES: usize = 4;

/// What an agent hook reported. Hooks arrive in M3; the machine already honours them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookEvent {
    Busy,
    /// The agent asks, but no hook says when the user answered: after [`HOOK_PRIORITY`] the
    /// screen may end `needs_input`.
    NeedsInput,
    /// The agent asks and its next hook ends the wait: the screen is not read until then.
    Asking,
    Done,
}

/// State detection for one session.
#[derive(Debug)]
pub struct StateMachine {
    mode: StateMode,
    idle_after: Duration,
    patterns: Vec<Regex>,
    state: SessionState,
    last_output: Option<Instant>,
    last_hook: Option<Instant>,
    /// Set while an omp native surface is live: the screen text stays still then, so state
    /// comes from hooks only (spec 2026-11-23 section 6.5).
    hook_only: bool,
    /// The last hook was [`HookEvent::Asking`].
    asking: bool,
}

impl StateMachine {
    /// Compiles the profile's patterns. They were validated at parse time, so this only fails
    /// for a hand-built [`StateConfig`].
    pub fn new(config: &StateConfig) -> Result<Self, regex::Error> {
        let patterns = config
            .needs_input_patterns
            .iter()
            .map(|p| Regex::new(p))
            .collect::<Result<_, _>>()?;
        Ok(Self {
            mode: config.mode,
            idle_after: Duration::from_millis(config.idle_after_ms),
            patterns,
            state: SessionState::Starting,
            last_output: None,
            last_hook: None,
            hook_only: false,
            asking: false,
        })
    }

    pub fn state(&self) -> SessionState {
        self.state
    }

    /// The PTY produced output; `screen` is the emulated screen after feeding it.
    /// Returns the new state if it changed.
    pub fn on_output(&mut self, now: Instant, screen: &[&str]) -> Option<SessionState> {
        self.last_output = Some(now);
        if !self.screen_active(now) {
            // Hook-only profiles still leave `starting` once the process shows signs of life.
            if self.state == SessionState::Starting && !self.uses_screen() {
                return self.set(SessionState::Unknown);
            }
            return None;
        }
        let next = if self.needs_input(screen) {
            SessionState::NeedsInput
        } else {
            SessionState::Working
        };
        self.set(next)
    }

    /// Periodic check with the current screen; detects quiet periods and prompts.
    /// Only `working` decays to `idle`: `needs_input` and `done` change through output or hooks.
    /// A hook `Busy` is trusted for [`HOOK_PRIORITY`] only; after that a quiet screen means idle.
    pub fn tick(&mut self, now: Instant, screen: &[&str]) -> Option<SessionState> {
        if !self.screen_active(now) {
            return None;
        }
        if self.needs_input(screen) {
            return self.set(SessionState::NeedsInput);
        }
        let quiet = self
            .last_output
            .is_some_and(|t| now.saturating_duration_since(t) >= self.idle_after);
        if quiet && self.state == SessionState::Working {
            return self.set(SessionState::Idle);
        }
        None
    }

    /// When the daemon should call [`tick`](Self::tick) next to notice the idle transition.
    /// Never earlier than the end of the hook-priority window, so ticking at it makes progress.
    pub fn next_deadline(&self) -> Option<Instant> {
        if self.state != SessionState::Working || !self.uses_screen() {
            return None;
        }
        let idle_at = self.last_output? + self.idle_after;
        let hook_end = self.last_hook.map(|t| t + HOOK_PRIORITY);
        Some(hook_end.map_or(idle_at, |h| h.max(idle_at)))
    }

    /// An agent hook fired. Ignored unless the profile's mode includes hooks.
    pub fn on_hook(&mut self, now: Instant, event: HookEvent) -> Option<SessionState> {
        if self.mode == StateMode::Screen || self.state == SessionState::Exited {
            return None;
        }
        self.last_hook = Some(now);
        self.asking = event == HookEvent::Asking;
        self.set(match event {
            HookEvent::Busy => SessionState::Working,
            HookEvent::NeedsInput | HookEvent::Asking => SessionState::NeedsInput,
            HookEvent::Done => SessionState::Done,
        })
    }

    /// The process exited. Terminal: every later event is ignored.
    pub fn on_exit(&mut self) -> Option<SessionState> {
        self.set(SessionState::Exited)
    }

    /// While `on`, the screen is never read, whatever the mode: state comes from hooks only,
    /// and [`next_deadline`](Self::next_deadline) is `None`. The daemon turns it on when an omp
    /// native surface goes live and off when it closes or falls back (spec 2026-11-23
    /// section 6.5). Turning it on before any hook arrived drops a state the screen guessed
    /// (`working`, `idle`, `needs_input`) to `unknown`, since no screen change will ever end it;
    /// returns that change for the daemon to apply.
    pub fn set_hook_only(&mut self, on: bool) -> Option<SessionState> {
        self.hook_only = on;
        let guessed = matches!(
            self.state,
            SessionState::Working | SessionState::Idle | SessionState::NeedsInput
        );
        if on && self.last_hook.is_none() && guessed {
            self.set(SessionState::Unknown)
        } else {
            None
        }
    }

    fn uses_screen(&self) -> bool {
        self.mode != StateMode::Hook && !self.hook_only
    }

    /// Whether the machine reads the screen at `now`: the mode includes `screen`, no hook
    /// fired in the last [`HOOK_PRIORITY`], no [`HookEvent::Asking`] waits for its answer and
    /// the process has not exited. When `false`,
    /// building the screen text for [`on_output`](Self::on_output) is wasted work.
    pub fn screen_active(&self, now: Instant) -> bool {
        let hook_recent = self.mode != StateMode::Screen
            && self
                .last_hook
                .is_some_and(|t| now.saturating_duration_since(t) < HOOK_PRIORITY);
        self.uses_screen() && !hook_recent && !self.asking && self.state != SessionState::Exited
    }

    fn needs_input(&self, screen: &[&str]) -> bool {
        if self.patterns.is_empty() {
            return false;
        }
        // Fill the tail back to front so it reads top-down without a reversed Vec.
        let mut tail = [""; PATTERN_TAIL_LINES];
        let mut n = 0;
        for line in screen
            .iter()
            .rev()
            .map(|l| l.trim_end())
            .filter(|l| !l.is_empty())
            .take(PATTERN_TAIL_LINES)
        {
            n += 1;
            tail[PATTERN_TAIL_LINES - n] = line;
        }
        let text = tail[PATTERN_TAIL_LINES - n..].join("\n");
        self.patterns.iter().any(|p| p.is_match(&text))
    }

    fn set(&mut self, next: SessionState) -> Option<SessionState> {
        if self.state == next || self.state == SessionState::Exited {
            return None;
        }
        self.state = next;
        Some(next)
    }
}

/// Whether a `session.send` may be written to the PTY in this state (SPEC §8).
/// `unknown` delivers too: otherwise a session we cannot read would never get input.
pub fn can_deliver(state: SessionState) -> bool {
    matches!(
        state,
        SessionState::Idle | SessionState::Done | SessionState::NeedsInput | SessionState::Unknown
    )
}

/// Messages waiting for the session to become ready. Delivers one message at a time: after a
/// pop, the next one waits for PTY output (the agent reacting), which also lets the state
/// machine see the session busy again before the next delivery check.
#[derive(Debug, Default)]
pub struct SendQueue {
    pending: VecDeque<(Ulid, String)>,
    in_flight: bool,
}

impl SendQueue {
    /// Queues `text` under its `send_id` (SPEC §20B.2).
    pub fn push(&mut self, id: Ulid, text: String) {
        self.pending.push_back((id, text));
    }

    /// Removes a waiting text; `false` once it was popped for the writer (or never queued).
    pub fn remove(&mut self, id: Ulid) -> bool {
        let before = self.pending.len();
        self.pending.retain(|(queued, _)| *queued != id);
        self.pending.len() != before
    }

    pub fn contains(&self, id: Ulid) -> bool {
        self.pending.iter().any(|(queued, _)| *queued == id)
    }

    /// The waiting texts in delivery order.
    pub fn items(&self) -> impl Iterator<Item = (Ulid, &str)> {
        self.pending.iter().map(|(id, text)| (*id, text.as_str()))
    }

    /// The PTY produced output: a delivered message has been picked up.
    pub fn on_output(&mut self) {
        self.in_flight = false;
    }

    /// The next message to write, if `state` allows delivery.
    pub fn pop(&mut self, state: SessionState) -> Option<String> {
        if self.in_flight || !can_deliver(state) {
            return None;
        }
        let (_, text) = self.pending.pop_front()?;
        self.in_flight = true;
        Some(text)
    }

    /// A popped text still waits for the output that shows the agent took it.
    pub fn in_flight(&self) -> bool {
        self.in_flight
    }

    pub fn len(&self) -> usize {
        self.pending.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

#[cfg(test)]
mod tests;
