//! Per-session status display (SPEC §11): working/idle time, tab urgency, hover text
//! and the pane border. Pure; `main.rs` renders the result with [`crate::sidebar::status_display`]
//! icons and [`crate::sidebar::status_color`] colors.

use std::time::{SystemTime, UNIX_EPOCH};

use mkrew_protocol::{Session, SessionState, StateSource};
use ulid::Ulid;

use crate::sidebar::status_display;
use crate::theme::{self, Theme};

/// Dots of the loading mark (a pane being started, a voice transcription, a Jira fetch): one
/// is lit per [`theme::STATUS_TICK`]. A working session shows one still dot instead (ADR 0086).
pub const LOADING_DOTS: usize = 3;

/// Unix ms now (0 if the clock is before 1970).
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

/// The lit dot of the loading mark at `now_ms`: steps on the status tick.
pub fn loading_dot(now_ms: i64) -> usize {
    let step = theme::STATUS_TICK.as_millis().max(1) as i64;
    (now_ms.max(0) / step) as usize % LOADING_DOTS
}

/// The place (0 to `ORBIT_STEPS - 1`, clockwise from the top) of the orbit mark's dot at
/// `now_ms`: one step per status tick (ADR 0116).
pub fn orbit_step(now_ms: i64) -> i64 {
    let step = theme::STATUS_TICK.as_millis().max(1) as i64;
    (now_ms.max(0) / step) % theme::ORBIT_STEPS
}

/// The state's glyph; `working` is drawn as a still dot (`widgets::status_dot`) wherever there
/// is room for a mark.
pub fn icon(state: SessionState) -> &'static str {
    status_display(state).icon
}

/// A short duration: `12s`, `4m`, `1h 5m`, `3h`.
pub fn format_duration(ms: i64) -> String {
    let secs = ms.max(0) / 1000;
    match secs {
        0..60 => format!("{secs}s"),
        60..3600 => format!("{}m", secs / 60),
        _ => match (secs / 3600, secs % 3600 / 60) {
            (hours, 0) => format!("{hours}h"),
            (hours, minutes) => format!("{hours}h {minutes}m"),
        },
    }
}

/// How long ago `at` was in one unit, for a narrow column: `24m`, `3h`, `1d`; `None` when
/// `at` is unknown (0).
pub fn age(at: i64, now_ms: i64) -> Option<String> {
    let minutes = (now_ms - at).max(0) / 60_000;
    (at > 0).then(|| match minutes {
        0..60 => format!("{minutes}m"),
        60..1440 => format!("{}h", minutes / 60),
        _ => format!("{}d", minutes / 1440),
    })
}

/// Elapsed time while working, idle time while idle; nothing for other states.
pub fn time(state: SessionState, changed_at: i64, now_ms: i64) -> Option<String> {
    matches!(state, SessionState::Working | SessionState::Idle)
        .then(|| format_duration(now_ms - changed_at))
}

/// The status text: `working · 2m`, `needs input`, `exited (1)`.
pub fn text(state: SessionState, exit_code: Option<i32>, changed_at: i64, now_ms: i64) -> String {
    let label = status_display(state).label;
    match (state, exit_code, time(state, changed_at, now_ms)) {
        (SessionState::Exited, Some(code), _) => format!("{label} ({code})"),
        (_, _, Some(time)) => format!("{label} · {time}"),
        _ => label.to_owned(),
    }
}

/// What decided a state, as shown on hover.
pub fn source_label(source: StateSource) -> &'static str {
    match source {
        StateSource::Hook => "hook",
        StateSource::Screen => "screen",
        StateSource::Daemon => "daemon",
    }
}

/// Hover text of a status: what decided it and when, e.g. `needs input · from hook · 12s ago`.
pub fn hover(state: SessionState, source: StateSource, changed_at: i64, now_ms: i64) -> String {
    format!(
        "{} · from {} · {} ago",
        status_display(state).label,
        source_label(source),
        format_duration(now_ms - changed_at)
    )
}

/// Rank for the tab label: needs_input > done > working > idle > exited > the rest.
fn urgency(state: SessionState) -> u8 {
    match state {
        SessionState::NeedsInput => 5,
        SessionState::Done => 4,
        SessionState::Working => 3,
        SessionState::Idle => 2,
        SessionState::Exited => 1,
        SessionState::Starting | SessionState::Unknown => 0,
    }
}

/// The session in the most urgent state among a tab's panes `ids` (the first one on a tie;
/// unknown ids are skipped; `None` without known panes).
pub fn most_urgent<'a>(sessions: &'a [Session], ids: &[Ulid]) -> Option<&'a Session> {
    ids.iter()
        .filter_map(|id| sessions.iter().find(|s| s.id == *id))
        .rev()
        .max_by_key(|s| urgency(s.state))
}

/// Whether the status display changed between `last_ms` and `now_ms` (checked every
/// [`theme::STATUS_TICK`]): a working or idle session's time text changes once per second,
/// then once per minute; the sidebar's [`age`] of any live session at most once per minute.
/// Nothing animates (ADR 0086).
pub fn redraw_due(sessions: &[Session], last_ms: i64, now_ms: i64) -> bool {
    sessions.iter().any(|s| {
        let at = s.state_changed_at;
        time(s.state, at, last_ms) != time(s.state, at, now_ms)
            || (s.state != SessionState::Exited && age(at, last_ms) != age(at, now_ms))
    })
}

/// The stripe along the top of a pane: its colour and thickness in px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stripe {
    pub color: u32,
    pub width: f32,
}

/// The stripe along the top of a pane, first match wins: amber while the session needs input
/// and the session's own colour (both [`theme::PANE_ACCENT_WIDTH`], they must be seen at a
/// glance), then the faint accent when focused among several panes (one
/// [`theme::BORDER_WIDTH`] line, ADR 0117), else none (ADR 0108; a lone pane blends into
/// the frame).
pub fn pane_stripe(
    theme: &Theme,
    state: Option<SessionState>,
    color: Option<u32>,
    several: bool,
    focused: bool,
) -> Option<Stripe> {
    let thick = |color| Stripe {
        color,
        width: theme::PANE_ACCENT_WIDTH,
    };
    if state == Some(SessionState::NeedsInput) {
        Some(thick(theme.status_needs_input))
    } else if let Some(color) = color {
        Some(thick(color))
    } else if several && focused {
        Some(Stripe {
            color: theme.pane_focus_stripe,
            width: theme::BORDER_WIDTH,
        })
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SEC: i64 = 1000;

    #[test]
    fn durations_are_short() {
        assert_eq!(format_duration(0), "0s");
        assert_eq!(format_duration(-5 * SEC), "0s");
        assert_eq!(format_duration(59 * SEC + 999), "59s");
        assert_eq!(format_duration(60 * SEC), "1m");
        assert_eq!(format_duration(3599 * SEC), "59m");
        assert_eq!(format_duration(3600 * SEC), "1h");
        assert_eq!(format_duration(3900 * SEC), "1h 5m");
    }

    #[test]
    fn an_age_is_one_short_unit() {
        let now = 1_000_000 * SEC;
        let age = |secs: i64| age(now - secs * SEC, now);
        assert_eq!(age(59).as_deref(), Some("0m"));
        assert_eq!(age(24 * 60).as_deref(), Some("24m"));
        assert_eq!(age(3600 - 1).as_deref(), Some("59m"));
        assert_eq!(age(3 * 3600 + 9 * 60).as_deref(), Some("3h"));
        assert_eq!(age(24 * 3600 - 1).as_deref(), Some("23h"));
        assert_eq!(age(29 * 3600 + 30 * 60).as_deref(), Some("1d"));
        assert_eq!(super::age(0, now), None, "unknown");
    }

    #[test]
    fn working_and_idle_show_their_time() {
        let now = 1_000 * SEC;
        assert_eq!(
            text(SessionState::Working, None, now - 90 * SEC, now),
            "working · 1m"
        );
        assert_eq!(
            text(SessionState::Idle, None, now - 12 * SEC, now),
            "idle · 12s"
        );
        assert_eq!(
            text(SessionState::NeedsInput, None, now - 12 * SEC, now),
            "needs input"
        );
        assert_eq!(text(SessionState::Exited, Some(1), 0, now), "exited (1)");
        assert_eq!(text(SessionState::Exited, None, 0, now), "exited");
        assert_eq!(time(SessionState::Done, 0, now), None);
    }

    #[test]
    fn loading_dots_take_turns_one_per_tick() {
        let step = theme::STATUS_TICK.as_millis() as i64;
        let lit: Vec<usize> = (0..4).map(|i| loading_dot(i * step)).collect();
        assert_eq!(lit, [0, 1, 2, 0]);
        // Mid-tick stays on the same dot; a clock before 1970 is dot 0.
        assert_eq!(loading_dot(step + step / 2), 1);
        assert_eq!(loading_dot(-5), 0);
        assert_eq!(icon(SessionState::Idle), "○");
        assert_eq!(icon(SessionState::NeedsInput), "?");
    }

    #[test]
    fn the_orbit_dot_goes_round_one_step_per_tick() {
        let step = theme::STATUS_TICK.as_millis() as i64;
        let places: Vec<i64> = (0..=theme::ORBIT_STEPS)
            .map(|i| orbit_step(i * step))
            .collect();
        assert_eq!(places, [0, 1, 2, 3, 4, 5, 6, 7, 0]);
        assert_eq!(orbit_step(step + step / 2), 1);
        assert_eq!(orbit_step(-5), 0);
    }

    fn session(state: SessionState, changed_at: i64) -> Session {
        Session {
            id: Ulid::new(),
            task_id: None,
            project_id: Ulid::new(),
            agent_profile: "fake".into(),
            kind: mkrew_protocol::SessionKind::Agent,
            title: None,
            terminal_title: None,
            color: None,
            native_session_id: None,
            state,
            state_source: StateSource::Daemon,
            state_changed_at: changed_at,
            exit_code: None,
            cols: 80,
            rows: 24,
            started_at: 0,
            ended_at: None,
            pinned: false,
            position: 0.0,
            plan_path: None,
            tsp: mkrew_protocol::TspState::Off,
        }
    }

    #[test]
    fn tab_shows_the_most_urgent_state() {
        use SessionState::*;
        let urgent = |states: &[SessionState]| {
            let sessions: Vec<Session> = states.iter().map(|s| session(*s, 0)).collect();
            let mut ids: Vec<Ulid> = sessions.iter().map(|s| s.id).collect();
            ids.push(Ulid::new()); // not (yet) known: skipped
            most_urgent(&sessions, &ids).map(|s| s.state)
        };
        assert_eq!(urgent(&[Idle, NeedsInput, Done]), Some(NeedsInput));
        assert_eq!(urgent(&[Working, Done, Idle]), Some(Done));
        assert_eq!(urgent(&[Exited, Idle, Working]), Some(Working));
        assert_eq!(urgent(&[Exited, Idle]), Some(Idle));
        assert_eq!(urgent(&[Starting, Exited]), Some(Exited));
        assert_eq!(urgent(&[]), None);

        // A tie picks the first pane.
        let (a, b) = (session(Done, 0), session(Done, 0));
        assert_eq!(
            most_urgent(&[a.clone(), b.clone()], &[b.id, a.id]),
            Some(&b)
        );
    }

    #[test]
    fn hover_names_the_source_and_age() {
        assert_eq!(
            hover(SessionState::NeedsInput, StateSource::Hook, 0, 12 * SEC),
            "needs input · from hook · 12s ago"
        );
        assert_eq!(
            hover(SessionState::Idle, StateSource::Screen, 0, 120 * SEC),
            "idle · from screen · 2m ago"
        );
    }

    /// The 2 px stripes (needs input, a session colour).
    fn thick(color: u32) -> Option<Stripe> {
        Some(Stripe {
            color,
            width: theme::PANE_ACCENT_WIDTH,
        })
    }

    #[test]
    fn needs_input_wins_the_stripe_over_a_color_and_focus() {
        for theme in [Theme::dark(), Theme::light()] {
            let needs = Some(SessionState::NeedsInput);
            let color = Some(0x112233);
            for (several, focused) in [(false, false), (true, false), (true, true)] {
                assert_eq!(
                    pane_stripe(&theme, needs, color, several, focused),
                    thick(theme.status_needs_input),
                    "several={several} focused={focused}"
                );
            }
            assert_eq!(
                pane_stripe(&theme, needs, None, false, false),
                thick(theme.status_needs_input),
                "a lone pane needing input still shows it"
            );
        }
    }

    #[test]
    fn a_session_color_wins_the_stripe_over_focus_and_stays_thick() {
        for theme in [Theme::dark(), Theme::light()] {
            let working = Some(SessionState::Working);
            assert_eq!(
                pane_stripe(&theme, working, Some(0x112233), true, true),
                thick(0x112233),
                "focused among several: the colour, not the thin focus stripe"
            );
            assert_eq!(
                pane_stripe(&theme, working, Some(0x112233), true, false),
                thick(0x112233)
            );
            assert_eq!(
                pane_stripe(&theme, None, Some(0x112233), false, false),
                thick(0x112233),
                "a lone colored pane keeps its stripe (ADR 0037)"
            );
        }
    }

    #[test]
    fn focus_marks_a_one_pixel_stripe_only_among_several_panes() {
        for theme in [Theme::dark(), Theme::light()] {
            let working = Some(SessionState::Working);
            assert_eq!(
                pane_stripe(&theme, working, None, true, true),
                Some(Stripe {
                    color: theme.pane_focus_stripe,
                    width: theme::BORDER_WIDTH,
                })
            );
            assert_eq!(pane_stripe(&theme, working, None, true, false), None);
            assert_eq!(
                pane_stripe(&theme, working, None, false, true),
                None,
                "lone pane"
            );
            assert_eq!(pane_stripe(&theme, None, None, false, false), None);
        }
    }

    #[test]
    fn redraws_only_when_the_shown_status_changes() {
        let tick = theme::STATUS_TICK.as_millis() as i64;
        let still = [
            session(SessionState::Done, 0),
            session(SessionState::NeedsInput, 0),
            session(SessionState::Exited, 0),
        ];
        assert!(!redraw_due(&still, 0, 600 * SEC));

        // Working and idle show a time: each second under a minute, then only when the
        // minute changes. Nothing else moves while an agent works (ADR 0086).
        for state in [SessionState::Working, SessionState::Idle] {
            let sessions = [session(state, 0)];
            assert!(
                redraw_due(&sessions, 4 * SEC + 600, 5 * SEC + 100),
                "{state:?}"
            );
            assert!(
                !redraw_due(&sessions, 5 * SEC + 100, 5 * SEC + 600),
                "{state:?}"
            );
            assert!(
                !redraw_due(&sessions, 90 * SEC, 90 * SEC + tick),
                "{state:?}"
            );
            assert!(
                redraw_due(&sessions, 119 * SEC + 800, 120 * SEC + 300),
                "{state:?}"
            );
        }
    }
}
