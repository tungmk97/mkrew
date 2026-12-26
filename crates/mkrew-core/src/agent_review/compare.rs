//! Before and after a change (spec section 10): averages per session, never a cause.

use mkrew_protocol::agent_review::{Comparison, Group, Scope, Trend};

use super::rules::{Session, not_measured};

/// "Before" covers this long before the change.
pub const BEFORE_MS: i64 = 30 * 86_400_000;
/// A smaller change than this part of the old value is no clear change.
const CLEAR: f64 = 0.2;

/// Compares the sessions of `scope` around `applied_at`. `file` is the document of a heavy
/// file finding.
pub fn compare(
    sessions: &[Session],
    group: Group,
    scope: &Scope,
    applied_at: i64,
    file: Option<&str>,
) -> Comparison {
    let (mut before, mut after) = (Vec::new(), Vec::new());
    for session in sessions {
        let in_scope = match scope {
            Scope::All => true,
            Scope::Project(project) => session.project == *project,
        };
        let judged = group != Group::CommitWithoutVerify || session.main.verify_known;
        let (Some(start), Some(end)) = (session.main.start, session.end()) else {
            continue;
        };
        if !in_scope || !judged || not_measured(group, &session.format).is_some() {
            continue;
        }
        if end < applied_at && end >= applied_at - BEFORE_MS {
            before.push(value(group, session, file));
        } else if start > applied_at {
            after.push(value(group, session, file));
        }
    }
    let (old, new) = (average(&before), average(&after));
    let trend = if before.len().min(after.len()) < Comparison::MIN_SESSIONS {
        Trend::NotEnough
    } else if (new - old).abs() < CLEAR * old || new == old {
        Trend::NoClearChange
    } else if new < old {
        Trend::Lower
    } else {
        Trend::Higher
    };
    Comparison {
        before_sessions: before.len(),
        after_sessions: after.len(),
        before: old,
        after: new,
        trend,
    }
}

fn average(values: &[f64]) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.iter().sum::<f64>() / values.len() as f64
}

fn value(group: Group, session: &Session, file: Option<&str>) -> f64 {
    match group {
        Group::HiddenFailures => {
            let files = session.files();
            files.map(|(_, file)| file.hidden.len()).sum::<usize>() as f64
        }
        Group::RepeatedReview => session.main.reviews.len() as f64,
        Group::LongSessions => session.messages() as f64,
        Group::HeavyFiles => {
            let reads = file.and_then(|file| session.main.reads.get(file));
            reads.map_or(0.0, |reads| reads.chars as f64)
        }
        Group::CommitWithoutVerify => session.unverified_commits().0.len() as f64,
        Group::UnclearAnswers => session.main.unclear.len() as f64,
    }
}

#[cfg(test)]
mod tests {
    use super::super::facts::{FileFacts, Hit};
    use super::*;
    use crate::profile::UsageFormat;

    const AT: i64 = 100 * 86_400_000;

    /// A session from `start` to `end` (days from the change) with `reviews` review prompts.
    fn session(start: i64, end: i64, reviews: usize) -> Session {
        Session {
            id: "s".into(),
            format: UsageFormat::OmpJsonl,
            project: "p".into(),
            main: FileFacts {
                start: Some(AT + start * 86_400_000),
                end: Some(AT + end * 86_400_000),
                reviews: vec![Hit::default(); reviews],
                ..FileFacts::default()
            },
            subagents: Vec::new(),
        }
    }

    fn run(before: &[usize], after: &[usize]) -> Comparison {
        let old = before.iter().map(|n| session(-3, -2, *n));
        let new = after.iter().map(|n| session(1, 2, *n));
        // Across the date, and more than 30 days before it: in no side.
        let left_out = [session(-1, 1, 90), session(-40, -31, 90)];
        let all: Vec<Session> = old.chain(new).chain(left_out).collect();
        compare(
            &all,
            Group::RepeatedReview,
            &Scope::Project("p".into()),
            AT,
            None,
        )
    }

    #[test]
    fn the_sides_are_averages_without_the_sessions_across_the_date() {
        let found = run(&[4, 4, 4, 4, 4], &[1, 1, 1, 1, 6]);
        assert_eq!((found.before_sessions, found.after_sessions), (5, 5));
        assert_eq!((found.before, found.after), (4.0, 2.0));
        assert_eq!(found.trend, Trend::Lower);
    }

    #[test]
    fn a_small_change_or_few_sessions_say_nothing() {
        assert_eq!(run(&[4; 4], &[1; 5]).trend, Trend::NotEnough);
        assert_eq!(run(&[10; 5], &[9; 5]).trend, Trend::NoClearChange);
        assert_eq!(run(&[10; 5], &[8; 5]).trend, Trend::Lower);
        assert_eq!(run(&[0; 5], &[0; 5]).trend, Trend::NoClearChange);
        assert_eq!(run(&[0; 5], &[1; 5]).trend, Trend::Higher);
    }

    #[test]
    fn another_project_is_not_compared() {
        let sessions = vec![session(-3, -2, 1); 5];
        let scope = Scope::Project("q".into());
        let found = compare(&sessions, Group::RepeatedReview, &scope, AT, None);
        assert_eq!(found.before_sessions, 0);
        let all = compare(&sessions, Group::RepeatedReview, &Scope::All, AT, None);
        assert_eq!(all.before_sessions, 5);
    }
}
