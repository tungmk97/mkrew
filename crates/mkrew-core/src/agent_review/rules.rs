//! From the facts of many sessions to findings.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::facts::{FileFacts, Hit, WorkKind};
use crate::profile::UsageFormat;

pub const HIDDEN_MIN: usize = 5;
pub const HIDDEN_SESSIONS: usize = 2;
pub const REVIEWS_MIN: usize = 3;
pub const LONG_MESSAGES: usize = 400;
pub const LONG_DAYS: usize = 3;
pub const HEAVY_SESSIONS: usize = 5;
pub const HEAVY_BYTES: u64 = 16 * 1024;
pub const UNCLEAR_MIN: usize = 3;
pub const UNCLEAR_SESSIONS: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    HiddenFailures,
    RepeatedReview,
    LongSessions,
    HeavyFiles,
    CommitWithoutVerify,
    UnclearAnswers,
}

impl Group {
    pub const ALL: [Self; 6] = [
        Self::HiddenFailures,
        Self::RepeatedReview,
        Self::LongSessions,
        Self::HeavyFiles,
        Self::CommitWithoutVerify,
        Self::UnclearAnswers,
    ];

    /// Why `format` cannot show this group; `None` when it can.
    pub fn not_measured(self, format: &UsageFormat) -> Option<&'static str> {
        (self == Self::HeavyFiles && *format == UsageFormat::CodexJsonl)
            .then_some("Codex reads files through shell commands")
    }
}

/// One session: the main transcript and its subagents'.
#[derive(Debug, Clone, PartialEq)]
pub struct Session {
    /// The main transcript's file name without its extension.
    pub id: String,
    pub format: UsageFormat,
    /// The project folder, chosen by the caller from the working folder.
    pub project: String,
    pub main: FileFacts,
    /// Each with its file name without the extension.
    pub subagents: Vec<(String, FileFacts)>,
}

impl Session {
    /// Every transcript, the main one first, with the subagent's name.
    fn files(&self) -> impl Iterator<Item = (Option<&str>, &FileFacts)> {
        let subagents = self.subagents.iter();
        std::iter::once((None, &self.main))
            .chain(subagents.map(|(name, facts)| (Some(name.as_str()), facts)))
    }

    /// The last activity of the session, subagents included.
    pub fn end(&self) -> Option<i64> {
        self.files().filter_map(|(_, file)| file.end).max()
    }

    pub fn messages(&self) -> usize {
        self.main.prompts.len() + self.main.responses as usize
    }

    /// Commits of code with no check at all after the last code edit before them, each with the
    /// subagent that made it; and how many had only a check narrower than the full verify.
    fn unverified_commits(&self) -> (Vec<(Option<&str>, Hit)>, usize) {
        let mut work: Vec<_> = self
            .files()
            .flat_map(|(agent, file)| file.work.iter().map(move |work| (agent, work)))
            .collect();
        // Stable: lines without a time keep their order in the file.
        work.sort_by_key(|(_, work)| work.hit.at);
        let (mut dirty, mut checked, mut verified) = (false, false, false);
        let (mut found, mut narrow) = (Vec::new(), 0);
        for (agent, work) in work {
            match work.kind {
                WorkKind::Edit => (dirty, checked, verified) = (true, false, false),
                WorkKind::Checked => checked = true,
                WorkKind::Verified => verified = true,
                WorkKind::Commit => {
                    if dirty && !verified {
                        if checked {
                            narrow += 1;
                        } else {
                            found.push((agent, work.hit));
                        }
                    }
                    dirty = false;
                }
            }
        }
        (found, narrow)
    }
}

/// The agent committed after the hidden failure at `failed` with no clean check in between.
fn committed_after(file: &FileFacts, failed: Hit) -> bool {
    let after = |kinds: &[WorkKind]| {
        file.work
            .iter()
            .filter(|work| kinds.contains(&work.kind) && work.hit.at > failed.at)
            .filter_map(|work| work.hit.at)
            .min()
    };
    let clean = after(&[WorkKind::Checked, WorkKind::Verified]);
    after(&[WorkKind::Commit]).is_some_and(|commit| clean.is_none_or(|clean| commit < clean))
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Project(String),
    All,
}

/// The turns of one transcript behind a finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub session: String,
    /// The subagent whose transcript it is; `None` for the main one.
    pub agent: Option<String>,
    pub hits: Vec<Hit>,
}

/// A document that costs context in many sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeavyFile {
    pub path: String,
    pub sessions: usize,
    /// Characters returned to the agent, over all sessions.
    pub chars: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub group: Group,
    pub scope: Scope,
    /// Hidden checks, review prompts, long sessions, heavy files, commits or unclear prompts.
    pub count: usize,
    /// Hidden checks whose output looks failed, followed by a commit with no clean check.
    pub suspects: usize,
    /// Commits checked only by something narrower than the full verify; not in `count`.
    pub narrow: usize,
    pub evidence: Vec<Evidence>,
    pub files: Vec<HeavyFile>,
}

impl Finding {
    /// How many sessions the evidence comes from.
    pub fn sessions(&self) -> usize {
        sessions_of(&self.evidence)
    }
}

fn sessions_of(evidence: &[Evidence]) -> usize {
    let ids: BTreeSet<&str> = evidence.iter().map(|e| e.session.as_str()).collect();
    ids.len()
}

/// What the rules need from outside the transcripts.
pub struct Context<'a> {
    /// The local day of a time in epoch milliseconds, as any number that differs per day.
    pub day: &'a dyn Fn(i64) -> i64,
    /// The size of a document of a project; `None` when it is gone.
    pub bytes: &'a dyn Fn(&str, &str) -> Option<u64>,
}

/// The findings of `sessions`, by group, each project before "All projects".
pub fn findings(sessions: &[Session], context: &Context<'_>) -> Vec<Finding> {
    let mut projects: BTreeMap<&str, Vec<&Session>> = BTreeMap::new();
    for session in sessions {
        projects.entry(&session.project).or_default().push(session);
    }
    let mut all = Vec::new();
    for group in Group::ALL {
        let found: Vec<Finding> = projects
            .iter()
            .filter_map(|(project, sessions)| {
                let sessions: Vec<&Session> = sessions
                    .iter()
                    .copied()
                    .filter(|session| group.not_measured(&session.format).is_none())
                    .collect();
                finding(group, project, &sessions, context)
            })
            .collect();
        let total = (found.len() > 1).then(|| Finding {
            group,
            scope: Scope::All,
            count: found.iter().map(|f| f.count).sum(),
            suspects: found.iter().map(|f| f.suspects).sum(),
            narrow: found.iter().map(|f| f.narrow).sum(),
            evidence: found.iter().flat_map(|f| f.evidence.clone()).collect(),
            files: found.iter().flat_map(|f| f.files.clone()).collect(),
        });
        all.extend(found);
        all.extend(total);
    }
    all
}

fn finding(
    group: Group,
    project: &str,
    sessions: &[&Session],
    context: &Context<'_>,
) -> Option<Finding> {
    let (mut suspects, mut narrow) = (0, 0);
    let mut files = Vec::new();
    let evidence: Vec<Evidence> = match group {
        Group::HiddenFailures => gather(sessions, |session| {
            let mut hits = Vec::new();
            for (agent, file) in session.files() {
                for hidden in &file.hidden {
                    suspects += usize::from(hidden.suspect && committed_after(file, hidden.hit));
                    hits.push((agent, hidden.hit));
                }
            }
            hits
        }),
        Group::RepeatedReview => gather(sessions, |session| {
            let reviews = &session.main.reviews;
            if reviews.len() >= REVIEWS_MIN {
                main_hits(reviews)
            } else {
                Vec::new()
            }
        }),
        Group::LongSessions => gather(sessions, |session| {
            let days: BTreeSet<i64> = session
                .main
                .prompts
                .iter()
                .filter_map(|hit| hit.at.map(context.day))
                .collect();
            let long = session.messages() > LONG_MESSAGES || days.len() >= LONG_DAYS;
            let last = session.main.prompts.last().copied().unwrap_or_default();
            long.then_some((None, last)).into_iter().collect()
        }),
        Group::HeavyFiles => {
            files = heavy_files(project, sessions, context);
            Vec::new()
        }
        Group::CommitWithoutVerify => gather(sessions, |session| {
            if !session.main.verify_known {
                return Vec::new();
            }
            let (hits, checked) = session.unverified_commits();
            narrow += checked;
            hits
        }),
        Group::UnclearAnswers => gather(sessions, |session| main_hits(&session.main.unclear)),
    };
    let count = if group == Group::HeavyFiles {
        files.len()
    } else {
        evidence.iter().map(|e| e.hits.len()).sum()
    };
    let enough = match group {
        Group::HiddenFailures => {
            suspects > 0 || (count >= HIDDEN_MIN && sessions_of(&evidence) >= HIDDEN_SESSIONS)
        }
        Group::UnclearAnswers => count >= UNCLEAR_MIN && sessions_of(&evidence) >= UNCLEAR_SESSIONS,
        _ => count > 0,
    };
    enough.then(|| Finding {
        group,
        scope: Scope::Project(project.to_owned()),
        count,
        suspects,
        narrow,
        evidence,
        files,
    })
}

/// The hits of each session, one entry per transcript.
fn gather<'a>(
    sessions: &[&'a Session],
    mut hits: impl FnMut(&'a Session) -> Vec<(Option<&'a str>, Hit)>,
) -> Vec<Evidence> {
    let mut all = Vec::new();
    for session in sessions {
        let mut by_agent: BTreeMap<Option<&str>, Vec<Hit>> = BTreeMap::new();
        for (agent, hit) in hits(session) {
            by_agent.entry(agent).or_default().push(hit);
        }
        all.extend(by_agent.into_iter().map(|(agent, hits)| Evidence {
            session: session.id.clone(),
            agent: agent.map(str::to_owned),
            hits,
        }));
    }
    all
}

/// Hits in the main transcript.
fn main_hits(hits: &[Hit]) -> Vec<(Option<&'static str>, Hit)> {
    hits.iter().map(|hit| (None, *hit)).collect()
}

/// Documents read in at least half of the sessions, the most expensive first.
fn heavy_files(project: &str, sessions: &[&Session], context: &Context<'_>) -> Vec<HeavyFile> {
    let mut reads: BTreeMap<&str, (usize, u64)> = BTreeMap::new();
    for session in sessions {
        for (path, read) in &session.main.reads {
            let entry = reads.entry(path).or_default();
            entry.0 += 1;
            entry.1 += read.chars;
        }
    }
    let mut files: Vec<HeavyFile> = reads
        .into_iter()
        .filter(|(_, (count, _))| *count >= HEAVY_SESSIONS && count * 2 >= sessions.len())
        .filter_map(|(path, (count, chars))| {
            let bytes = (context.bytes)(project, path).filter(|bytes| *bytes >= HEAVY_BYTES)?;
            Some(HeavyFile {
                path: path.to_owned(),
                sessions: count,
                chars,
                bytes,
            })
        })
        .collect();
    files.sort_by_key(|file| std::cmp::Reverse(file.chars));
    files
}

#[cfg(test)]
mod tests {
    use super::super::facts::{Hidden, Reads, Work};
    use super::*;

    const DAY: i64 = 86_400_000;

    fn hit(at: i64) -> Hit {
        Hit {
            turn: 1,
            at: Some(at),
        }
    }

    fn session(id: &str, project: &str, main: FileFacts) -> Session {
        Session {
            id: id.into(),
            format: UsageFormat::OmpJsonl,
            project: project.into(),
            main,
            subagents: Vec::new(),
        }
    }

    fn run(sessions: &[Session]) -> Vec<Finding> {
        findings(
            sessions,
            &Context {
                day: &|at| at / DAY,
                bytes: &|_, path| (path != "gone.md").then_some(20_000),
            },
        )
    }

    fn hidden(count: i64, suspect: bool) -> FileFacts {
        FileFacts {
            hidden: (0..count)
                .map(|at| Hidden {
                    hit: hit(at),
                    suspect,
                })
                .collect(),
            // The agent goes on to commit without another check.
            work: vec![Work {
                kind: WorkKind::Commit,
                hit: hit(1_000),
            }],
            ..FileFacts::default()
        }
    }

    fn work(kinds: &[(WorkKind, i64)]) -> FileFacts {
        FileFacts {
            verify_known: true,
            work: kinds
                .iter()
                .map(|&(kind, at)| Work { kind, hit: hit(at) })
                .collect(),
            ..FileFacts::default()
        }
    }

    #[test]
    fn hidden_checks_need_five_in_two_sessions_or_one_suspect() {
        assert!(run(&[session("a", "p", hidden(9, false))]).is_empty());
        assert!(
            run(&[
                session("a", "p", hidden(2, false)),
                session("b", "p", hidden(2, false))
            ])
            .is_empty()
        );
        let found = run(&[
            session("a", "p", hidden(4, false)),
            session("b", "p", hidden(1, false)),
        ]);
        assert_eq!((found.len(), found[0].count, found[0].suspects), (1, 5, 0));
        assert_eq!(run(&[session("a", "p", hidden(1, true))])[0].suspects, 1);
    }

    /// The agent saw the failure when a clean check follows; only a commit without one is bad.
    #[test]
    fn a_suspect_counts_only_when_a_commit_follows_without_a_clean_check() {
        use WorkKind::{Checked, Commit, Verified};
        let suspects = |after: &[(WorkKind, i64)]| {
            let facts = FileFacts {
                work: work(after).work,
                ..hidden(1, true)
            };
            run(&[session("a", "p", facts)])
                .first()
                .map_or(0, |found| found.suspects)
        };
        assert_eq!(suspects(&[(Commit, 5)]), 1);
        assert_eq!(suspects(&[(Checked, 3), (Commit, 5)]), 0);
        assert_eq!(suspects(&[(Verified, 3), (Commit, 5)]), 0);
        assert_eq!(suspects(&[]), 0);
        // A check before the failure, or after the commit, proves nothing.
        assert_eq!(suspects(&[(Checked, -1), (Commit, 5), (Checked, 6)]), 1);
    }

    #[test]
    fn a_narrower_check_is_enough_but_counted() {
        use WorkKind::{Checked, Commit, Edit, Verified};
        let run = |kinds: &[(WorkKind, i64)]| {
            let found = run(&[session("a", "p", work(kinds))]);
            found.first().map(|found| (found.count, found.narrow))
        };
        assert_eq!(run(&[(Edit, 1), (Checked, 2), (Commit, 3)]), None);
        assert_eq!(run(&[(Checked, 1), (Edit, 2), (Commit, 3)]), Some((1, 0)));
        let both = [
            (Edit, 1),
            (Checked, 2),
            (Commit, 3),
            (Edit, 4),
            (Commit, 5),
            (Edit, 6),
            (Checked, 7),
            (Verified, 8),
            (Commit, 9),
        ];
        assert_eq!(run(&both), Some((1, 1)));
    }

    #[test]
    fn all_projects_appears_when_two_have_the_finding() {
        let found = run(&[
            session("a", "p", hidden(1, true)),
            session("b", "q", hidden(2, true)),
        ]);
        let scopes: Vec<_> = found.iter().map(|f| (f.scope.clone(), f.count)).collect();
        assert_eq!(
            scopes,
            [
                (Scope::Project("p".into()), 1),
                (Scope::Project("q".into()), 2),
                (Scope::All, 3)
            ]
        );
    }

    #[test]
    fn reviews_count_per_session() {
        let facts = |n: i64| FileFacts {
            reviews: (0..n).map(hit).collect(),
            ..FileFacts::default()
        };
        assert!(run(&[session("a", "p", facts(2)), session("b", "p", facts(2))]).is_empty());
        assert_eq!(run(&[session("a", "p", facts(3))])[0].count, 3);
    }

    #[test]
    fn a_session_is_long_by_messages_or_by_days() {
        let facts = |responses: u32, days: &[i64]| FileFacts {
            responses,
            prompts: days.iter().map(|day| hit(day * DAY)).collect(),
            ..FileFacts::default()
        };
        assert!(run(&[session("a", "p", facts(399, &[1]))]).is_empty());
        assert_eq!(run(&[session("a", "p", facts(400, &[1]))]).len(), 1);
        assert!(run(&[session("a", "p", facts(9, &[1, 1, 2]))]).is_empty());
        assert_eq!(run(&[session("a", "p", facts(9, &[1, 2, 5]))]).len(), 1);
    }

    #[test]
    fn heavy_files_are_read_in_half_of_the_sessions_and_still_exist() {
        let reads = |path: &str| FileFacts {
            reads: [(path.to_owned(), Reads { count: 1, chars: 7 })].into(),
            ..FileFacts::default()
        };
        let sessions = |path: &str, with: usize, without: usize| -> Vec<Session> {
            (0..with)
                .map(|_| session("a", "p", reads(path)))
                .chain((0..without).map(|_| session("b", "p", FileFacts::default())))
                .collect()
        };
        let found = run(&sessions("P.md", 5, 5));
        assert_eq!(
            (found[0].files[0].sessions, found[0].files[0].chars),
            (5, 35)
        );
        assert!(run(&sessions("P.md", 5, 6)).is_empty());
        assert!(run(&sessions("P.md", 4, 0)).is_empty());
        assert!(run(&sessions("gone.md", 5, 0)).is_empty());
        let mut codex = sessions("P.md", 5, 0);
        for session in &mut codex {
            session.format = UsageFormat::CodexJsonl;
        }
        assert!(run(&codex).is_empty());
    }

    #[test]
    fn a_commit_needs_a_verify_after_the_last_edit() {
        use WorkKind::{Commit, Edit, Verified};
        let count = |main: FileFacts, subagents: Vec<FileFacts>| {
            let mut one = session("a", "p", main);
            one.subagents = subagents
                .into_iter()
                .map(|facts| ("Impl".to_owned(), facts))
                .collect();
            run(&[one]).first().map_or(0, |found| found.count)
        };
        assert_eq!(
            count(work(&[(Edit, 1), (Verified, 2), (Commit, 3)]), vec![]),
            0
        );
        assert_eq!(
            count(work(&[(Verified, 1), (Edit, 2), (Commit, 3)]), vec![]),
            1
        );
        // No code changed since the last commit: a docs-only commit.
        assert_eq!(count(work(&[(Commit, 3)]), vec![]), 0);
        assert_eq!(
            count(
                work(&[(Edit, 1), (Verified, 2), (Commit, 3), (Commit, 4)]),
                vec![]
            ),
            0
        );
        // The subagent edits and commits, the main agent verified too early.
        assert_eq!(
            count(
                work(&[(Verified, 1)]),
                vec![work(&[(Edit, 2), (Commit, 3)])]
            ),
            1
        );
        // The subagent verified between the main agent's edit and commit.
        assert_eq!(
            count(
                work(&[(Edit, 1), (Commit, 3)]),
                vec![work(&[(Verified, 2)])]
            ),
            0
        );
        let mut unknown = work(&[(Edit, 1), (Commit, 2)]);
        unknown.verify_known = false;
        assert_eq!(count(unknown, vec![]), 0);
    }

    #[test]
    fn evidence_names_the_subagent() {
        let mut one = session("a", "p", hidden(1, true));
        one.subagents = vec![("Impl".into(), hidden(2, false))];
        let found = run(&[one]).remove(0);
        let from: Vec<_> = found
            .evidence
            .iter()
            .map(|e| (e.agent.as_deref(), e.hits.len()))
            .collect();
        assert_eq!(from, [(None, 1), (Some("Impl"), 2)]);
        assert_eq!((found.count, found.sessions()), (3, 1));
    }

    #[test]
    fn unclear_answers_need_two_sessions() {
        let facts = |n: i64| FileFacts {
            unclear: (0..n).map(hit).collect(),
            ..FileFacts::default()
        };
        assert!(run(&[session("a", "p", facts(4))]).is_empty());
        assert_eq!(
            run(&[session("a", "p", facts(2)), session("b", "p", facts(1))])[0].count,
            3
        );
    }
}
