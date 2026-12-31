use super::*;

use SessionState::*;

/// Fake clock: a fixed origin plus millisecond offsets.
struct Clock(Instant);

impl Clock {
    fn at(&self, ms: u64) -> Instant {
        self.0 + Duration::from_millis(ms)
    }
}

fn clock() -> Clock {
    Clock(Instant::now())
}

fn config(mode: StateMode) -> StateConfig {
    StateConfig {
        mode,
        idle_after_ms: 3000,
        needs_input_patterns: vec![r"(?i)do you want to".into(), r"(?i)\(y/n\)".into()],
    }
}

fn machine(mode: StateMode) -> StateMachine {
    StateMachine::new(&config(mode)).unwrap()
}

const BUSY: &[&str] = &["Compiling mkrew v0.1.0", "  building..."];
const PROMPT: &[&str] = &["Wrote 3 files.", "Do you want to proceed? (y/n)", "", "   "];

#[test]
fn starts_in_starting_and_stays_without_output() {
    let c = clock();
    let mut m = machine(StateMode::Screen);
    assert_eq!(m.state(), Starting);
    assert_eq!(m.tick(c.at(60_000), &[]), None);
    assert_eq!(m.state(), Starting);
    assert_eq!(m.next_deadline(), None);
}

#[test]
fn output_then_quiet_goes_working_then_idle() {
    let c = clock();
    let mut m = machine(StateMode::Screen);
    assert_eq!(m.on_output(c.at(0), BUSY), Some(Working));
    assert_eq!(m.on_output(c.at(1000), BUSY), None);
    assert_eq!(m.next_deadline(), Some(c.at(4000)));
    assert_eq!(m.tick(c.at(3999), BUSY), None);
    assert_eq!(m.tick(c.at(4000), BUSY), Some(Idle));
    assert_eq!(m.next_deadline(), None);
    assert_eq!(m.on_output(c.at(5000), BUSY), Some(Working));
}

#[test]
fn prompt_on_screen_is_needs_input_immediately() {
    let c = clock();
    let mut m = machine(StateMode::Screen);
    m.on_output(c.at(0), BUSY);
    assert_eq!(m.on_output(c.at(100), PROMPT), Some(NeedsInput));
    // Stays needs_input while the prompt is visible, even after idle_after_ms.
    assert_eq!(m.tick(c.at(10_000), PROMPT), None);
    assert_eq!(m.state(), NeedsInput);
}

#[test]
fn answered_prompt_returns_to_working_then_idle() {
    let c = clock();
    let mut m = machine(StateMode::Screen);
    m.on_output(c.at(0), PROMPT);
    // TUI redraw: the prompt is gone from the screen.
    assert_eq!(m.on_output(c.at(500), BUSY), Some(Working));
    assert_eq!(m.tick(c.at(3500), BUSY), Some(Idle));
}

#[test]
fn prompt_appearing_without_new_output_is_detected_on_tick() {
    let c = clock();
    let mut m = machine(StateMode::Screen);
    m.on_output(c.at(0), BUSY);
    assert_eq!(m.tick(c.at(200), PROMPT), Some(NeedsInput));
}

#[test]
fn patterns_only_match_the_screen_tail() {
    let c = clock();
    let mut m = machine(StateMode::Screen);
    let mut screen = vec!["Do you want to proceed? (y/n)"];
    screen.extend(std::iter::repeat_n("log line", PATTERN_TAIL_LINES));
    assert_eq!(m.on_output(c.at(0), &screen), Some(Working));
    screen.pop();
    assert_eq!(m.on_output(c.at(10), &screen), Some(NeedsInput));
}

#[test]
fn the_screen_is_read_only_by_screen_modes_and_not_just_after_a_hook() {
    let c = clock();
    assert!(machine(StateMode::Screen).screen_active(c.at(0)));
    assert!(!machine(StateMode::Hook).screen_active(c.at(0)));

    let mut m = machine(StateMode::HookScreen);
    assert!(m.screen_active(c.at(0)));
    m.on_hook(c.at(100), HookEvent::Busy);
    assert!(!m.screen_active(c.at(100)));
    assert!(!m.screen_active(c.at(100) + HOOK_PRIORITY - Duration::from_millis(1)));
    assert!(m.screen_active(c.at(100) + HOOK_PRIORITY));
    // A `screen` profile ignores hooks: its screen is always read.
    let mut m = machine(StateMode::Screen);
    m.on_hook(c.at(100), HookEvent::Busy);
    assert!(m.screen_active(c.at(100)));
    m.on_exit();
    assert!(!m.screen_active(c.at(200)));
}

#[test]
fn hook_only_ignores_the_screen_until_turned_off() {
    let c = clock();
    let mut m = machine(StateMode::HookScreen);
    assert_eq!(m.on_output(c.at(0), BUSY), Some(Working));
    assert_eq!(m.tick(c.at(3000), BUSY), Some(Idle));

    // No hook was ever seen: the screen's `idle` would stay forever, so it becomes `unknown`.
    assert_eq!(m.set_hook_only(true), Some(Unknown));
    assert!(!m.screen_active(c.at(4000)));
    // Output and a prompt on screen no longer move the state.
    assert_eq!(m.on_output(c.at(4000), BUSY), None);
    assert_eq!(m.on_output(c.at(4100), PROMPT), None);
    assert_eq!(m.tick(c.at(60_000), PROMPT), None);
    assert_eq!(m.state(), Unknown);

    // Off again: the profile's own mode reads the screen at once.
    assert_eq!(m.set_hook_only(false), None);
    assert!(m.screen_active(c.at(5000)));
    assert_eq!(m.on_output(c.at(5000), BUSY), Some(Working));
    assert_eq!(m.next_deadline(), Some(c.at(8000)));
    assert_eq!(m.tick(c.at(8000), BUSY), Some(Idle));
}

#[test]
fn hook_only_state_follows_hooks_and_schedules_no_screen_check() {
    let c = clock();
    let mut m = machine(StateMode::HookScreen);
    assert_eq!(
        m.set_hook_only(true),
        None,
        "`starting` is not a screen guess"
    );
    // The first output leaves `starting` for `unknown`, as a `hook` profile does.
    assert_eq!(m.on_output(c.at(0), BUSY), Some(Unknown));
    assert_eq!(m.on_hook(c.at(100), HookEvent::Busy), Some(Working));
    assert_eq!(m.on_output(c.at(200), BUSY), None);
    assert_eq!(m.next_deadline(), None);
    // Long after the hook window and idle_after, a quiet screen does not end `working`.
    let late = c.at(100) + HOOK_PRIORITY + Duration::from_secs(60);
    assert_eq!(m.tick(late, BUSY), None);
    assert_eq!(m.state(), Working);
    assert_eq!(m.on_hook(late, HookEvent::Done), Some(Done));
}

#[test]
fn hook_only_keeps_a_state_a_hook_set() {
    let c = clock();
    let mut m = machine(StateMode::HookScreen);
    assert_eq!(m.on_hook(c.at(0), HookEvent::Busy), Some(Working));
    // A hook vouches for `working`: turning hook-only on keeps it.
    assert_eq!(m.set_hook_only(true), None);
    assert_eq!(m.state(), Working);
}

#[test]
fn multiline_patterns_see_joined_tail() {
    let cfg = StateConfig {
        needs_input_patterns: vec![r"Allow\?\n❯ 1\. Yes".into()],
        ..config(StateMode::Screen)
    };
    let c = clock();
    let mut m = StateMachine::new(&cfg).unwrap();
    assert_eq!(
        m.on_output(c.at(0), &["Allow?", "❯ 1. Yes", "  2. No"]),
        Some(NeedsInput)
    );
}

#[test]
fn no_patterns_never_needs_input() {
    let cfg = StateConfig {
        needs_input_patterns: vec![],
        ..config(StateMode::Screen)
    };
    let c = clock();
    let mut m = StateMachine::new(&cfg).unwrap();
    assert_eq!(m.on_output(c.at(0), PROMPT), Some(Working));
    assert_eq!(m.tick(c.at(3000), PROMPT), Some(Idle));
}

#[test]
fn invalid_pattern_is_an_error() {
    let cfg = StateConfig {
        needs_input_patterns: vec!["(unclosed".into()],
        ..config(StateMode::Screen)
    };
    assert!(StateMachine::new(&cfg).is_err());
}

#[test]
fn exit_is_terminal() {
    let c = clock();
    let mut m = machine(StateMode::HookScreen);
    m.on_output(c.at(0), BUSY);
    assert_eq!(m.on_exit(), Some(Exited));
    assert_eq!(m.on_exit(), None);
    assert_eq!(m.on_output(c.at(10), PROMPT), None);
    assert_eq!(m.tick(c.at(10_000), BUSY), None);
    assert_eq!(m.on_hook(c.at(10_000), HookEvent::Busy), None);
    assert_eq!(m.state(), Exited);
}

#[test]
fn exit_from_starting() {
    let mut m = machine(StateMode::Screen);
    assert_eq!(m.on_exit(), Some(Exited));
}

#[test]
fn hook_events_take_priority_for_ten_seconds() {
    let c = clock();
    let mut m = machine(StateMode::HookScreen);
    m.on_output(c.at(0), BUSY);
    assert_eq!(m.on_hook(c.at(1000), HookEvent::Done), Some(Done));
    // Screen activity inside the window is ignored.
    assert_eq!(m.on_output(c.at(2000), PROMPT), None);
    assert_eq!(m.tick(c.at(10_999), PROMPT), None);
    assert_eq!(m.state(), Done);
    // After the window the screen is trusted again.
    assert_eq!(m.tick(c.at(11_000), PROMPT), Some(NeedsInput));
}

#[test]
fn the_screen_ends_needs_input_only_for_agents_that_do_not_report_the_answer() {
    let c = clock();
    // Claude, Copilot: no hook fires on an approval, so the screen has to end the wait.
    let mut m = machine(StateMode::HookScreen);
    m.on_hook(c.at(0), HookEvent::NeedsInput);
    assert_eq!(m.on_output(c.at(11_000), BUSY), Some(Working));

    // omp: a redraw or a long quiet time is not an answer.
    let mut m = machine(StateMode::HookScreen);
    m.on_hook(c.at(0), HookEvent::Asking);
    assert_eq!(m.on_output(c.at(60_000), BUSY), None);
    assert_eq!(m.tick(c.at(3_600_000), BUSY), None);
    assert_eq!(m.state(), NeedsInput);
    // The answer brings the screen back after the usual hook window.
    assert_eq!(m.on_hook(c.at(3_600_000), HookEvent::Busy), Some(Working));
    assert_eq!(m.tick(c.at(3_610_000), BUSY), Some(Idle));

    // A question that ends with its turn, or with the process, does not hold either.
    m.on_hook(c.at(3_620_000), HookEvent::Asking);
    assert_eq!(m.on_hook(c.at(3_621_000), HookEvent::Done), Some(Done));
    assert!(m.screen_active(c.at(3_631_000)));
    m.on_hook(c.at(3_632_000), HookEvent::Asking);
    assert_eq!(m.on_exit(), Some(Exited));
}

#[test]
fn done_is_not_downgraded_to_idle_by_quiet_screen() {
    let c = clock();
    let mut m = machine(StateMode::HookScreen);
    m.on_hook(c.at(0), HookEvent::Done);
    assert_eq!(m.tick(c.at(60_000), BUSY), None);
    assert_eq!(m.state(), Done);
}

#[test]
fn hook_events_map_to_states() {
    let c = clock();
    let mut m = machine(StateMode::Hook);
    assert_eq!(m.on_hook(c.at(0), HookEvent::Busy), Some(Working));
    assert_eq!(m.on_hook(c.at(1), HookEvent::NeedsInput), Some(NeedsInput));
    assert_eq!(m.on_hook(c.at(2), HookEvent::Done), Some(Done));
}

#[test]
fn screen_mode_ignores_hooks() {
    let c = clock();
    let mut m = machine(StateMode::Screen);
    assert_eq!(m.on_hook(c.at(0), HookEvent::Done), None);
    assert_eq!(m.on_output(c.at(1), BUSY), Some(Working));
}

#[test]
fn hook_mode_ignores_screen_but_leaves_starting() {
    let c = clock();
    let mut m = machine(StateMode::Hook);
    assert_eq!(m.on_output(c.at(0), PROMPT), Some(Unknown));
    assert_eq!(m.on_output(c.at(1), PROMPT), None);
    assert_eq!(m.tick(c.at(60_000), PROMPT), None);
    assert_eq!(m.next_deadline(), None);
    assert_eq!(m.on_hook(c.at(60_001), HookEvent::Busy), Some(Working));
    assert_eq!(m.next_deadline(), None);
}

#[test]
fn delivery_policy() {
    for s in [Idle, Done, NeedsInput, Unknown] {
        assert!(can_deliver(s), "{s:?}");
    }
    for s in [Starting, Working, Exited] {
        assert!(!can_deliver(s), "{s:?}");
    }
}

#[test]
fn queue_holds_while_working_and_delivers_on_idle() {
    let mut q = SendQueue::default();
    q.push(Ulid::new(), "y".into());
    assert_eq!(q.pop(Working), None);
    assert_eq!(q.pop(Starting), None);
    assert_eq!(q.len(), 1);
    assert_eq!(q.pop(Idle).as_deref(), Some("y"));
    assert!(q.is_empty());
}

#[test]
fn queue_delivers_one_message_at_a_time() {
    let mut q = SendQueue::default();
    q.push(Ulid::new(), "first".into());
    q.push(Ulid::new(), "second".into());
    assert_eq!(q.pop(NeedsInput).as_deref(), Some("first"));
    // No output yet: the agent has not picked it up, so the second waits.
    assert_eq!(q.pop(NeedsInput), None);
    q.on_output();
    assert_eq!(q.pop(Working), None);
    assert_eq!(q.pop(Done).as_deref(), Some("second"));
}

#[test]
fn queue_never_delivers_to_exited() {
    let mut q = SendQueue::default();
    q.push(Ulid::new(), "y".into());
    assert_eq!(q.pop(Exited), None);
    assert_eq!(q.len(), 1);
}

#[test]
fn queue_removes_only_texts_not_yet_written() {
    let mut q = SendQueue::default();
    let (first, second) = (Ulid::new(), Ulid::new());
    q.push(first, "first".into());
    q.push(second, "second".into());
    assert!(q.remove(second));
    assert!(!q.contains(second));
    assert!(!q.remove(second));
    assert_eq!(q.pop(Idle).as_deref(), Some("first"));
    // Written: too late to remove.
    assert!(!q.remove(first));
    assert!(q.is_empty());
}

#[test]
fn queue_lists_items_in_delivery_order() {
    let mut q = SendQueue::default();
    let (a, b) = (Ulid::new(), Ulid::new());
    q.push(a, "a".into());
    q.push(b, "b".into());
    let items: Vec<_> = q.items().collect();
    assert_eq!(items, [(a, "a"), (b, "b")]);
}

#[test]
fn machine_and_queue_together() {
    let c = clock();
    let mut m = machine(StateMode::Screen);
    let mut q = SendQueue::default();
    m.on_output(c.at(0), BUSY);
    q.push(Ulid::new(), "y".into());
    q.push(Ulid::new(), "next".into());
    assert_eq!(q.pop(m.state()), None);
    m.on_output(c.at(100), PROMPT);
    assert_eq!(q.pop(m.state()).as_deref(), Some("y"));
    // Line-based prompt: the echoed answer keeps the prompt in the tail for a while.
    let answered = ["Do you want to proceed? (y/n) y", "step 1"];
    m.on_output(c.at(200), &answered);
    q.on_output();
    assert_eq!(m.state(), NeedsInput);
    // Delivery is not stuck: the prompt is still showing, so the next message goes out.
    assert_eq!(q.pop(m.state()).as_deref(), Some("next"));
    let later = [
        "Do you want to proceed? (y/n) y",
        "step 1",
        "step 2",
        "step 3",
        "step 4",
    ];
    assert_eq!(m.on_output(c.at(300), &later), Some(Working));
    assert_eq!(m.tick(c.at(3300), &later), Some(Idle));
}

#[test]
fn deadline_is_never_in_the_past_after_a_noop_tick() {
    let c = clock();
    // Prompt visible: needs_input has no deadline (only output clears it).
    let mut m = machine(StateMode::Screen);
    m.on_output(c.at(0), PROMPT);
    assert_eq!(m.tick(c.at(10_000), PROMPT), None);
    assert_eq!(m.next_deadline(), None);

    // Hook window: the deadline waits for it to end.
    let mut m = machine(StateMode::HookScreen);
    m.on_output(c.at(0), BUSY);
    m.on_hook(c.at(1000), HookEvent::Busy);
    let deadline = m.next_deadline().unwrap();
    assert_eq!(deadline, c.at(11_000));
    assert_eq!(m.tick(c.at(3000), BUSY), None);
    assert_eq!(m.tick(deadline, BUSY), Some(Idle));
}

#[test]
fn hook_busy_decays_to_idle_after_the_priority_window() {
    let c = clock();
    let mut m = machine(StateMode::HookScreen);
    m.on_output(c.at(0), BUSY);
    m.on_hook(c.at(0), HookEvent::Busy);
    assert_eq!(m.tick(c.at(9_999), BUSY), None);
    assert_eq!(m.tick(c.at(10_000), BUSY), Some(Idle));
}

#[test]
fn omp_profile_spinner_redraws_are_working_and_quiet_is_idle() {
    // The shipped profile with no hook yet: screen detection decides, no patterns, idle after 3 s (SPEC §6).
    let src = include_str!("../../../../agents/omp.toml");
    let profile =
        crate::profile::parse_profile("omp", std::path::Path::new("omp.toml"), src).unwrap();
    let mut m = StateMachine::new(&profile.state).unwrap();
    let c = clock();
    // A spinner redraws one line in place every 80 ms.
    let frames = ["⠋ Thinking", "⠙ Thinking", "⠹ Thinking", "⠸ Thinking"];
    assert_eq!(m.on_output(c.at(0), &[frames[0]]), Some(Working));
    for (i, frame) in frames.iter().cycle().take(20).enumerate() {
        let at = c.at(80 * i as u64);
        assert_eq!(m.on_output(at, &["> explain the build", frame]), None);
        assert_eq!(m.tick(at, &[frame]), None);
    }
    // Last frame at 1520 ms; idle 3 s later. No patterns: a "(y/n)" never means needs_input.
    let quiet = &["> explain the build", "✔ Thinking", "Proceed? (y/n)"];
    assert_eq!(m.tick(c.at(4519), quiet), None);
    assert_eq!(m.tick(c.at(4520), quiet), Some(Idle));
    assert_eq!(m.on_output(c.at(6000), &["⠋ Editing"]), Some(Working));
}
