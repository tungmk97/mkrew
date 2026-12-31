//! The page of all pull requests: which lines it shows, where the keyboard goes, what
//! `Ctrl+Shift+9` does and where a linked pull request opens.

use std::collections::HashMap;

use gpui::UniformListScrollHandle;
use mkrew_core::forge::api_path;
use mkrew_protocol::{ForgeRepo, PrList, PrRef, PrSummary, RepoRef};
use ulid::Ulid;

use super::list::{by_repo, grouped, pick_project};
use crate::board::View;
use crate::text_box::Input;

/// The page's segments.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Section {
    #[default]
    NeedsReview,
    Mine,
    All,
}

impl Section {
    pub const ALL: [Section; 3] = [Section::NeedsReview, Section::Mine, Section::All];

    pub fn title(self) -> &'static str {
        match self {
            Section::NeedsReview => "Needs my review",
            Section::Mine => "Mine",
            Section::All => "All",
        }
    }
}

/// The page, one for all workspaces; what the user did in it is kept over a reconnect.
#[derive(Default)]
pub struct PrPage {
    pub section: Section,
    pub filter: Input,
    /// The filter has the keyboard; it shares the focus with the list.
    pub typing: bool,
    pub picked: Option<PrRef>,
    pub scroll: UniformListScrollHandle,
    /// Rebuilt when what they are made of changes (`PrData`).
    pub(super) lines: Vec<Line>,
    pub(super) counts: [usize; 3],
}

impl PrPage {
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// What each of [`Section::ALL`] holds under the filter.
    pub fn counts(&self) -> [usize; 3] {
        self.counts
    }
}

/// One line of the page.
#[derive(Debug, Clone)]
pub enum Line {
    /// The head of a repository's block.
    Repo {
        account_id: Ulid,
        path: String,
    },
    Pr(Box<PrSummary>),
}

/// The blocks of `section` under `text`, one per repository and account, and what each section
/// holds. A block without a line is left out.
pub fn lines(lists: &[PrList], section: Section, text: &str) -> (Vec<Line>, [usize; 3]) {
    let mut repos = by_repo(lists);
    // The daemon's order changes as single workspaces are refreshed.
    repos.sort_by_key(|repo| (repo.account_id, repo.path));
    let (mut lines, mut counts) = (Vec::new(), [0; 3]);
    for repo in repos {
        let [review, mine, others] = grouped(repo.prs, text).map(|(_, prs)| prs);
        let all = review.len() + mine.len() + others.len();
        for (count, more) in counts.iter_mut().zip([review.len(), mine.len(), all]) {
            *count += more;
        }
        let shown = match section {
            Section::NeedsReview => review,
            Section::Mine => mine,
            Section::All => [review, mine, others].concat(),
        };
        if shown.is_empty() {
            continue;
        }
        lines.push(Line::Repo {
            account_id: repo.account_id,
            path: repo.path.to_owned(),
        });
        lines.extend(shown.into_iter().map(|pr| Line::Pr(Box::new(pr.clone()))));
    }
    (lines, counts)
}

/// The pull request one step from `at`, stopping at the ends; with nothing picked, the first
/// (down) or the last (up).
pub fn step(lines: &[Line], at: Option<&PrRef>, down: bool) -> Option<usize> {
    let takes = |i: &usize| matches!(lines[*i], Line::Pr(_));
    let now = at.and_then(|at| {
        (lines.iter()).position(|line| matches!(line, Line::Pr(pr) if pr.pr == *at))
    });
    let next = match (now, down) {
        (None, true) => (0..lines.len()).find(takes),
        (None, false) => (0..lines.len()).rev().find(takes),
        (Some(now), true) => (now + 1..lines.len()).find(takes),
        (Some(now), false) => (0..now).rev().find(takes),
    };
    next.or(now)
}

/// Where `Ctrl+Shift+9` goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// The right panel's pull requests tab.
    Tab,
    /// The page of all pull requests.
    Page,
    /// From the page to the terminals.
    Back,
}

pub fn shortcut(view: View, tab_on_screen: bool) -> Step {
    match view {
        View::PullRequests => Step::Back,
        _ if tab_on_screen => Step::Page,
        _ => Step::Tab,
    }
}

pub const NO_ACCOUNT: &str =
    "Cannot open this pull request: its account is not connected to this workspace.";

/// The repository a link to `pr` opens in, from the answer of `forge.repos`. `listed` is the
/// base URL of the account as it is listed; before the accounts are, `asked` is what asking
/// for them said.
pub fn link_repo(
    repos: Result<Vec<ForgeRepo>, String>,
    pr: &PrRef,
    listed: Option<&str>,
    asked: Result<Option<String>, String>,
) -> Result<RepoRef, String> {
    let repos = repos.map_err(|error| format!("Cannot open the pull request: {error}"))?;
    let base_url = match listed {
        Some(listed) => Some(listed.to_owned()),
        None => asked.map_err(|error| {
            format!("Cannot open the pull request: the accounts could not be read: {error}")
        })?,
    };
    base_url
        .and_then(|base_url| repo_of(&repos, pr, &base_url))
        .ok_or_else(|| NO_ACCOUNT.to_owned())
}

/// The repository of `repos` that `pr` is of, through the remote and account in use;
/// `base_url` is that account's. A remote does not say whether it is SSH, so the folder of an
/// install may or may not be at the start of its path: a remote with the exact path wins.
pub fn repo_of(repos: &[ForgeRepo], pr: &PrRef, base_url: &str) -> Option<RepoRef> {
    let found = |is_of: &dyn Fn(&str) -> bool| {
        (repos.iter()).find(|repo| {
            repo.account_id == Some(pr.account_id)
                && (repo.remotes.iter())
                    .any(|r| Some(&r.name) == repo.remote.as_ref() && is_of(&r.path))
        })
    };
    found(&|path| path == pr.path)
        .or_else(|| found(&|path| api_path(base_url, path, false) == pr.path))
        .map(|repo| repo.at.clone())
}

/// Where a row of the page opens: of the listed workspaces that have its repository, the one on
/// screen, else the last used one.
pub fn place_of(
    lists: &[PrList],
    pr: &PrRef,
    current: Option<Ulid>,
    used: &HashMap<Ulid, u64>,
    listed: impl Fn(Ulid) -> bool,
) -> Option<RepoRef> {
    let mut repo = (by_repo(lists).into_iter()).find(|repo| {
        repo.account_id == pr.account_id && repo.path.eq_ignore_ascii_case(&pr.path)
    })?;
    repo.places.retain(|at| listed(at.project_id));
    pick_project(&repo.places, current, used).cloned()
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use mkrew_protocol::{
        CiState, ForgeRemote, ForgeRepo, PrList, PrRef, PrState, PrSummary, RepoRef,
    };
    use ulid::Ulid;

    use super::*;
    use crate::board::View;

    fn pr(path: &str, number: u64, change: impl FnOnce(&mut PrSummary)) -> PrSummary {
        let mut pr = PrSummary {
            pr: PrRef {
                account_id: Ulid::from_parts(1, 1),
                path: path.into(),
                number,
            },
            title: format!("Change {number}"),
            author: Some("minh".into()),
            url: String::new(),
            state: PrState::Open,
            draft: false,
            source_branch: "fix/backoff".into(),
            target_branch: "main".into(),
            head: "h1".into(),
            updated_at: number as i64,
            ci: CiState::None,
            open_threads: None,
            needs_me: false,
            mine: false,
        };
        change(&mut pr);
        pr
    }

    fn list(project: u64, path: &str, prs: Vec<PrSummary>) -> PrList {
        PrList {
            at: RepoRef {
                project_id: Ulid::from_parts(1, project.into()),
                repo: String::new(),
            },
            account_id: Ulid::from_parts(1, 1),
            path: path.into(),
            prs,
            loaded_at: 0,
        }
    }

    fn shown(lines: &[Line]) -> Vec<String> {
        (lines.iter())
            .map(|line| match line {
                Line::Repo { path, .. } => path.clone(),
                Line::Pr(pr) => pr.pr.number.to_string(),
            })
            .collect()
    }

    fn lists() -> Vec<PrList> {
        let shop = || {
            vec![
                pr("acme/shop", 12, |p| p.needs_me = true),
                pr("acme/shop", 3, |p| p.mine = true),
                pr("acme/shop", 4, |_| ()),
            ]
        };
        vec![
            list(1, "acme/shop", shop()),
            list(2, "acme/shop", shop()),
            list(3, "acme/api", vec![pr("acme/api", 7, |p| p.mine = true)]),
        ]
    }

    #[test]
    fn a_repository_of_two_workspaces_is_one_block() {
        let lists = lists();
        let (lines, counts) = lines(&lists, Section::All, "");
        assert_eq!(
            shown(&lines),
            ["acme/api", "7", "acme/shop", "12", "3", "4"]
        );
        assert_eq!(counts, [1, 2, 4]);
    }

    #[test]
    fn a_section_and_the_filter_leave_no_empty_block() {
        let lists = lists();
        let (mine, _) = lines(&lists, Section::Mine, "");
        assert_eq!(shown(&mine), ["acme/api", "7", "acme/shop", "3"]);
        let (review, counts) = lines(&lists, Section::NeedsReview, "change 12");
        assert_eq!(shown(&review), ["acme/shop", "12"]);
        assert_eq!(counts, [1, 0, 1]);
        assert!(lines(&lists, Section::All, "nothing").0.is_empty());
    }

    #[test]
    fn the_keyboard_skips_the_heads_and_stops_at_the_ends() {
        let lists = lists();
        let (lines, _) = lines(&lists, Section::Mine, "");
        assert_eq!(step(&lines, None, true), Some(1));
        assert_eq!(step(&lines, None, false), Some(3));
        let at = lists[2].prs[0].pr.clone();
        assert_eq!(step(&lines, Some(&at), true), Some(3));
        assert_eq!(step(&lines, Some(&at), false), Some(1));
    }

    #[test]
    fn the_shortcut_goes_to_the_tab_then_the_page_and_back() {
        assert_eq!(shortcut(View::Terminals, false), Step::Tab);
        assert_eq!(shortcut(View::Board, false), Step::Tab);
        assert_eq!(shortcut(View::Terminals, true), Step::Page);
        assert_eq!(shortcut(View::PullRequests, false), Step::Back);
    }

    fn hosted(name: &str, path: &str, account: Option<u64>) -> ForgeRepo {
        ForgeRepo {
            at: RepoRef {
                project_id: Ulid::from_parts(1, 1),
                repo: name.into(),
            },
            remotes: ["fork", "origin"]
                .into_iter()
                .map(|remote| ForgeRemote {
                    name: remote.into(),
                    host: "git.example.com".into(),
                    path: if remote == "origin" { path } else { "lan/shop" }.into(),
                    port: None,
                    http: false,
                })
                .collect(),
            remote: Some("origin".into()),
            accounts: Vec::new(),
            account_id: account.map(|n| Ulid::from_parts(1, n.into())),
        }
    }

    const ROOT: &str = "https://git.example.com";

    #[test]
    fn a_linked_pr_opens_in_the_repository_that_has_it() {
        let repos = [
            hosted("lib", "acme/lib", Some(1)),
            hosted("web", "acme/shop", Some(1)),
        ];
        let linked = pr("acme/shop", 12, |_| ()).pr;
        assert_eq!(repo_of(&repos, &linked, ROOT), Some(repos[1].at.clone()));
        // The account is gone, or another one is in use now.
        let gone = [hosted("web", "acme/shop", None)];
        assert_eq!(repo_of(&gone, &linked, ROOT), None);
        let other = [hosted("web", "acme/shop", Some(2))];
        assert_eq!(repo_of(&other, &linked, ROOT), None);
    }

    #[test]
    fn the_exact_path_wins_over_one_under_the_folder_of_the_install() {
        let repos = [
            hosted("folder", "gitlab/acme/shop", Some(1)),
            hosted("exact", "acme/shop", Some(1)),
        ];
        let linked = pr("acme/shop", 12, |_| ()).pr;
        let base = "https://git.example.com/gitlab";
        assert_eq!(repo_of(&repos, &linked, base), Some(repos[1].at.clone()));
    }

    /// An install below a folder: an HTTP remote starts with it, an SSH one does not.
    #[test]
    fn the_folder_of_an_install_does_not_hide_the_repository() {
        let base = "https://git.example.com/gitlab";
        let linked = pr("acme/shop", 12, |_| ()).pr;
        for (path, base) in [
            ("gitlab/acme/shop", base),
            ("acme/shop", base),
            ("acme/shop", ROOT),
        ] {
            let repos = [hosted("web", path, Some(1))];
            assert_eq!(
                repo_of(&repos, &linked, base),
                Some(repos[0].at.clone()),
                "{path} on {base}"
            );
        }
        for path in [
            "gitlab/acme/shop-api",
            "gitlab/team/acme/shop",
            "acme/shop2",
        ] {
            assert_eq!(
                repo_of(&[hosted("web", path, Some(1))], &linked, base),
                None
            );
        }
        // Without a folder `gitlab` is a group like any other.
        let grouped = [hosted("web", "gitlab/acme/shop", Some(1))];
        assert_eq!(repo_of(&grouped, &linked, ROOT), None);
    }

    #[test]
    fn a_row_opens_only_in_a_workspace_that_is_still_listed() {
        let lists = lists();
        let linked = pr("acme/shop", 12, |_| ()).pr;
        let (one, two) = (Ulid::from_parts(1, 1), Ulid::from_parts(1, 2));
        let used = HashMap::from([(one, 1), (two, 2)]);
        let at = |listed: &[Ulid]| {
            place_of(&lists, &linked, None, &used, |id| listed.contains(&id))
                .map(|at| at.project_id)
        };
        assert_eq!(at(&[one, two]), Some(two));
        assert_eq!(
            at(&[one]),
            Some(one),
            "the last used one is archived or gone"
        );
        assert_eq!(at(&[]), None);
    }

    #[test]
    fn a_link_tells_accounts_that_cannot_be_read_from_one_that_is_not_connected() {
        let pr = PrRef {
            account_id: Ulid::from_parts(1, 1),
            path: "acme/shop".into(),
            number: 12,
        };
        let repos = || Ok(Vec::new());
        assert_eq!(
            link_repo(repos(), &pr, None, Err("database is locked".into())),
            Err(
                "Cannot open the pull request: the accounts could not be read: database is locked"
                    .into()
            )
        );
        assert_eq!(
            link_repo(repos(), &pr, None, Ok(None)),
            Err(NO_ACCOUNT.into())
        );
        assert_eq!(
            link_repo(
                repos(),
                &pr,
                Some("https://git.example.com"),
                Err("late".into())
            ),
            Err(NO_ACCOUNT.into())
        );
    }
}
