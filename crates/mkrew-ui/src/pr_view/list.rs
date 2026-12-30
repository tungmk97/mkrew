//! What the lists of pull requests show: groups, filter, account notes and repositories.

use std::collections::{HashMap, HashSet};

use mkrew_core::forge::host_of;
use mkrew_protocol::{AccountState, ForgeAccount, PrList, PrRef, PrState, PrSummary, RepoRef};
use ulid::Ulid;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    NeedsReview,
    Mine,
    Others,
}

impl Group {
    pub const ALL: [Group; 3] = [Group::NeedsReview, Group::Mine, Group::Others];
    pub fn title(self) -> &'static str {
        match self {
            Group::NeedsReview => "Needs my review",
            Group::Mine => "Mine",
            Group::Others => "Others",
        }
    }
}

pub fn group(pr: &PrSummary) -> Group {
    if pr.mine {
        Group::Mine
    } else if pr.needs_me && !pr.draft && pr.state == PrState::Open {
        Group::NeedsReview
    } else {
        Group::Others
    }
}

/// Every word of `text` is in the number, title, author or source branch.
pub fn matches(pr: &PrSummary, text: &str) -> bool {
    let number = pr.pr.number.to_string();
    let author = pr.author.as_deref().unwrap_or_default();
    let fields = [&*number, &pr.title, author, &pr.source_branch].map(str::to_lowercase);
    text.to_lowercase()
        .split_whitespace()
        .map(|word| word.trim_start_matches(['#', '!']))
        .all(|word| fields.iter().any(|field| field.contains(word)))
}

pub fn grouped<'a>(prs: &'a [PrSummary], text: &str) -> [(Group, Vec<&'a PrSummary>); 3] {
    Group::ALL.map(|wanted| {
        let mut found: Vec<&PrSummary> = prs
            .iter()
            .filter(|p| group(p) == wanted && matches(p, text))
            .collect();
        found.sort_by_key(|p| std::cmp::Reverse(p.updated_at));
        (wanted, found)
    })
}

pub fn needs_me(prs: &[PrSummary]) -> usize {
    prs.iter()
        .filter(|p| group(p) == Group::NeedsReview)
        .count()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteAction {
    Retry,
    SignIn,
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub text: String,
    pub action: Option<NoteAction>,
}

/// One line of the PRs tab.
#[derive(Debug, Clone)]
pub enum Row {
    Heading {
        group: Group,
        count: usize,
        open: bool,
    },
    Pr(Box<PrSummary>),
}

/// The lines of `lists` under `text`: each PR once, empty groups left out. "Others" is folded
/// until `others_open` or a filter.
pub fn rows(lists: &[&PrList], text: &str, others_open: bool) -> Vec<Row> {
    let mut groups: [Vec<&PrSummary>; 3] = Default::default();
    let mut seen = HashSet::new();
    for list in lists {
        for (into, (_, found)) in groups.iter_mut().zip(grouped(&list.prs, text)) {
            into.extend(found.into_iter().filter(|pr| seen.insert(&pr.pr)));
        }
    }
    let mut out = Vec::new();
    for (group, mut found) in Group::ALL.into_iter().zip(groups) {
        if found.is_empty() {
            continue;
        }
        found.sort_by_key(|pr| std::cmp::Reverse(pr.updated_at));
        let open = group != Group::Others || others_open || !text.trim().is_empty();
        out.push(Row::Heading {
            group,
            count: found.len(),
            open,
        });
        if open {
            out.extend(found.into_iter().map(|pr| Row::Pr(Box::new(pr.clone()))));
        }
    }
    out
}

/// A line the keyboard can be on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Pick {
    Pr(PrRef),
    /// The heading of "Others", which folds.
    Others,
}

impl Row {
    pub fn pick(&self) -> Option<Pick> {
        match self {
            Row::Pr(pr) => Some(Pick::Pr(pr.pr.clone())),
            Row::Heading {
                group: Group::Others,
                ..
            } => Some(Pick::Others),
            Row::Heading { .. } => None,
        }
    }

    fn is(&self, pick: &Pick) -> bool {
        match (self, pick) {
            (Row::Pr(pr), Pick::Pr(at)) => pr.pr == *at,
            (
                Row::Heading {
                    group: Group::Others,
                    ..
                },
                Pick::Others,
            ) => true,
            _ => false,
        }
    }
}

/// The line one step from `at`, stopping at the ends; with nothing picked, the first (down) or
/// the last (up).
pub fn step(rows: &[Row], at: Option<&Pick>, down: bool) -> Option<usize> {
    let takes =
        |i: &usize| !matches!(rows[*i], Row::Heading { group, .. } if group != Group::Others);
    let now = at.and_then(|at| rows.iter().position(|row| row.is(at)));
    let next = match (now, down) {
        (None, true) => (0..rows.len()).find(takes),
        (None, false) => (0..rows.len()).rev().find(takes),
        (Some(now), true) => (now + 1..rows.len()).find(takes),
        (Some(now), false) => (0..now).rev().find(takes),
    };
    next.or(now)
}

/// The line above a list or a PR of an account that does not answer; `time` formats Unix ms.
pub fn note(account: &ForgeAccount, time: impl Fn(i64) -> String) -> Option<Note> {
    let host = host_of(&account.base_url);
    let (text, action) = match account.state {
        AccountState::Ok => return None,
        AccountState::Offline => (format!("{host} is offline."), Some(NoteAction::Retry)),
        AccountState::SignedOut => (
            format!("{host} does not accept the sign-in any more."),
            Some(NoteAction::SignIn),
        ),
        AccountState::Limited => (
            format!("{host} asks to wait before the next request."),
            None,
        ),
        AccountState::Untrusted => (
            format!("This computer does not trust the certificate of {host}."),
            Some(NoteAction::Retry),
        ),
    };
    let since = account
        .synced_at
        .map(|at| format!(" Showing data from {}.", time(at)));
    Some(Note {
        text: text + &since.unwrap_or_default(),
        action,
    })
}

/// One repository on one host, and where it is in Mkrew.
pub struct RepoGroup<'a> {
    pub account_id: Ulid,
    pub path: &'a str,
    pub places: Vec<RepoRef>,
    pub prs: &'a [PrSummary],
}

pub fn by_repo(lists: &[PrList]) -> Vec<RepoGroup<'_>> {
    let mut out: Vec<RepoGroup<'_>> = Vec::new();
    for list in lists {
        match out
            .iter_mut()
            .find(|g| g.account_id == list.account_id && g.path.eq_ignore_ascii_case(&list.path))
        {
            Some(group) => group.places.push(list.at.clone()),
            None => out.push(RepoGroup {
                account_id: list.account_id,
                path: &list.path,
                places: vec![list.at.clone()],
                prs: &list.prs,
            }),
        }
    }
    out
}

/// The workspace on screen, else the last used one, else the first.
pub fn pick_project<'a>(
    places: &'a [RepoRef],
    current: Option<Ulid>,
    used: &HashMap<Ulid, u64>,
) -> Option<&'a RepoRef> {
    if let Some(here) = places.iter().find(|p| Some(p.project_id) == current) {
        return Some(here);
    }
    // `max_by_key` takes the last of equals; reversed, the first place wins a tie.
    places
        .iter()
        .rev()
        .max_by_key(|p| used.get(&p.project_id).copied().unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use mkrew_protocol::{
        AccountState, CiState, ForgeAccount, ForgeKind, PrList, PrRef, PrState, PrSummary, RepoRef,
        TokenSource,
    };
    use ulid::Ulid;

    use super::*;

    fn pr(number: u64, change: impl FnOnce(&mut PrSummary)) -> PrSummary {
        let mut pr = PrSummary {
            pr: PrRef {
                account_id: Ulid::from_parts(1, 1),
                path: "acme/shop".into(),
                number,
            },
            title: "Add retry".into(),
            author: Some("minh".into()),
            url: "https://git.example.com/acme/shop/-/merge_requests/12".into(),
            state: PrState::Open,
            draft: false,
            source_branch: "fix/backoff".into(),
            target_branch: "main".into(),
            head: "h1".into(),
            updated_at: 0,
            ci: CiState::None,
            open_threads: None,
            needs_me: false,
            mine: false,
        };
        change(&mut pr);
        pr
    }

    #[test]
    fn the_tab_lists_the_groups_with_others_folded_until_a_filter_asks() {
        let list = |prs| PrList {
            at: RepoRef {
                project_id: Ulid::from_parts(1, 9),
                repo: String::new(),
            },
            account_id: Ulid::from_parts(1, 1),
            path: "acme/shop".into(),
            prs,
            loaded_at: 0,
        };
        let first = list(vec![
            pr(12, |p| p.needs_me = true),
            pr(3, |p| p.title = "Old thing".into()),
        ]);
        // Two repositories of one path share the PRs; a second account adds its own.
        let second = list(vec![pr(12, |p| p.needs_me = true)]);
        let shown = |text: &str, open: bool| -> Vec<String> {
            rows(&[&first, &second], text, open)
                .into_iter()
                .map(|row| match row {
                    Row::Heading { group, count, open } => {
                        format!("{} {count} {open}", group.title())
                    }
                    Row::Pr(pr) => pr.pr.number.to_string(),
                })
                .collect()
        };
        assert_eq!(
            shown("", false),
            ["Needs my review 1 true", "12", "Others 1 false"]
        );
        assert_eq!(
            shown("", true),
            ["Needs my review 1 true", "12", "Others 1 true", "3"]
        );
        assert_eq!(shown("old", false), ["Others 1 true", "3"]);
        assert!(shown("nothing like it", false).is_empty());
    }

    #[test]
    fn the_keyboard_walks_the_prs_and_the_others_heading() {
        let list = PrList {
            at: RepoRef {
                project_id: Ulid::from_parts(1, 9),
                repo: String::new(),
            },
            account_id: Ulid::from_parts(1, 1),
            path: "acme/shop".into(),
            prs: vec![pr(12, |p| p.mine = true), pr(3, |_| ())],
            loaded_at: 0,
        };
        // "Mine 1", !12, "Others 1" folded.
        let rows = rows(&[&list], "", false);
        let first = step(&rows, None, true).unwrap();
        assert_eq!(first, 1);
        let at = rows[first].pick();
        assert_eq!(at, Some(Pick::Pr(list.prs[0].pr.clone())));
        assert_eq!(step(&rows, at.as_ref(), true), Some(2));
        assert_eq!(step(&rows, Some(&Pick::Others), true), Some(2));
        assert_eq!(step(&rows, Some(&Pick::Others), false), Some(1));
        // A row that is gone (filtered, merged) counts as none.
        let gone = Pick::Pr(pr(99, |_| ()).pr);
        assert_eq!(step(&rows, Some(&gone), false), Some(2));
    }

    #[test]
    fn a_pr_is_in_one_group() {
        assert_eq!(group(&pr(1, |p| p.needs_me = true)), Group::NeedsReview);
        assert_eq!(
            group(&pr(1, |p| {
                p.needs_me = true;
                p.draft = true
            })),
            Group::Others
        );
        assert_eq!(group(&pr(1, |p| p.mine = true)), Group::Mine);
        assert_eq!(
            group(&pr(1, |p| {
                p.mine = true;
                p.needs_me = true
            })),
            Group::Mine
        );
        assert_eq!(group(&pr(1, |_| ())), Group::Others);
        for state in [PrState::Merged, PrState::Closed] {
            let done = pr(1, |p| {
                p.needs_me = true;
                p.state = state
            });
            assert_eq!(group(&done), Group::Others, "{state:?}");
        }
    }

    #[test]
    fn the_filter_finds_number_title_author_and_branch() {
        let pr = pr(12, |_| ());
        for text in [
            "", " ", "12", "#12", "!12", "RETRY", "minh", "add min", "backoff",
        ] {
            assert!(matches(&pr, text), "{text:?}");
        }
        for text in ["13", "lan", "add lan"] {
            assert!(!matches(&pr, text), "{text:?}");
        }
    }

    #[test]
    fn groups_are_newest_first_and_counted() {
        let prs = vec![
            pr(1, |p| {
                p.needs_me = true;
                p.updated_at = 1
            }),
            pr(2, |p| {
                p.needs_me = true;
                p.updated_at = 2
            }),
            pr(3, |_| ()),
        ];
        let groups = grouped(&prs, "");
        let numbers: Vec<Vec<u64>> = groups
            .iter()
            .map(|(_, prs)| prs.iter().map(|p| p.pr.number).collect())
            .collect();
        assert_eq!(numbers, [vec![2, 1], vec![], vec![3]]);
        assert_eq!(needs_me(&prs), 2);
    }

    #[test]
    fn groups_keep_only_what_the_filter_matches() {
        let prs = vec![
            pr(1, |p| p.needs_me = true),
            pr(2, |p| {
                p.needs_me = true;
                p.author = Some("lan".into())
            }),
            pr(3, |p| p.mine = true),
            pr(4, |p| p.author = Some("lan".into())),
        ];
        let numbers: Vec<Vec<u64>> = grouped(&prs, "lan")
            .iter()
            .map(|(_, prs)| prs.iter().map(|p| p.pr.number).collect())
            .collect();
        assert_eq!(numbers, [vec![2], vec![], vec![4]]);
    }

    #[test]
    fn an_account_that_is_down_says_why_and_what_to_do() {
        let account = |state, synced_at| ForgeAccount {
            id: Ulid::from_parts(1, 1),
            kind: ForgeKind::Gitlab,
            base_url: "https://git.example.com".into(),
            login: "lan".into(),
            version: None,
            source: TokenSource::Keyring,
            created_at: 0,
            state,
            message: None,
            synced_at,
        };
        let time = |_| "14:20".to_owned();
        assert_eq!(note(&account(AccountState::Ok, Some(1)), time), None);
        assert_eq!(
            note(&account(AccountState::Offline, Some(1)), time),
            Some(Note {
                text: "git.example.com is offline. Showing data from 14:20.".into(),
                action: Some(NoteAction::Retry),
            })
        );
        assert_eq!(
            note(&account(AccountState::Offline, None), time)
                .unwrap()
                .text,
            "git.example.com is offline."
        );
        assert_eq!(
            note(&account(AccountState::SignedOut, Some(1)), time)
                .unwrap()
                .action,
            Some(NoteAction::SignIn)
        );
        assert_eq!(
            note(&account(AccountState::Limited, None), time),
            Some(Note {
                text: "git.example.com asks to wait before the next request.".into(),
                action: None,
            })
        );
        assert_eq!(
            note(&account(AccountState::Untrusted, None), time),
            Some(Note {
                text: "This computer does not trust the certificate of git.example.com.".into(),
                action: Some(NoteAction::Retry),
            })
        );
    }

    #[test]
    fn the_page_groups_by_repository_and_opens_the_last_used_workspace() {
        let (a, b) = (Ulid::from_parts(1, 7), Ulid::from_parts(1, 8));
        let list = |project_id| PrList {
            at: RepoRef {
                project_id,
                repo: String::new(),
            },
            account_id: Ulid::from_parts(1, 1),
            path: "acme/shop".into(),
            prs: vec![pr(1, |_| ())],
            loaded_at: 0,
        };
        let lists = [list(a), list(b)];
        // Hosts ignore case in a path, and so does a remote typed by hand.
        let typed = PrList {
            path: "Acme/Shop".into(),
            ..list(b)
        };
        assert_eq!(by_repo(&[list(a), typed]).len(), 1);
        let groups = by_repo(&lists);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].places.len(), 2);
        let used = HashMap::from([(b, 5_u64)]);
        assert_eq!(
            pick_project(&groups[0].places, None, &used)
                .unwrap()
                .project_id,
            b
        );
        assert_eq!(
            pick_project(&groups[0].places, Some(a), &used)
                .unwrap()
                .project_id,
            a
        );
        assert_eq!(
            pick_project(&groups[0].places, None, &HashMap::new())
                .unwrap()
                .project_id,
            a
        );
    }
}
