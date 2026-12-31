use mkrew_protocol::{
    CiState, DiffLine, DiffLineKind, FileDiff, ForgeRemote, Hunk, LineRef, PrAnchor, PrComment,
    PrDetail, PrDraft, PrLimits, PrRef, PrReviewer, PrState, PrSummary, PrThread, ReviewState,
};
use ulid::Ulid;

use super::*;

#[test]
fn remotes_of_every_form_give_host_and_path() {
    let cases = [
        (
            "https://github.com/acme/shop.git",
            "github.com",
            "acme/shop",
            false,
        ),
        (
            "https://lan@Git.Example.com/a/b/shop/",
            "git.example.com",
            "a/b/shop",
            false,
        ),
        (
            "ssh://git@git.example.com:2222/a/b/shop.git",
            "git.example.com",
            "a/b/shop",
            true,
        ),
        (
            "git@GitHub-Work:acme/shop.git",
            "GitHub-Work",
            "acme/shop",
            true,
        ),
        ("airlift:acme/shop", "airlift", "acme/shop", true),
    ];
    for (url, host, path, ssh) in cases {
        let got = parse_remote(url).unwrap_or_else(|| panic!("{url}"));
        assert_eq!(
            (got.host.as_str(), got.path.as_str(), got.ssh),
            (host, path, ssh),
            "{url}"
        );
    }
    for url in [
        r"C:\repos\shop",
        "C:/repos/shop",
        "../shop",
        "/srv/shop.git",
        "file:///srv/shop",
        "https://github.com/",
        "-oProxyCommand=x:acme/shop",
        "git@a;b:acme/shop",
        "git@$(x):acme/shop",
        "git@a b:acme/shop",
    ] {
        assert_eq!(parse_remote(url), None, "{url}");
    }
}

#[test]
fn upstream_wins_unless_the_user_chose() {
    let remote = |name: &str| ForgeRemote {
        name: name.into(),
        host: "github.com".into(),
        path: format!("{name}/shop"),
        port: None,
        http: false,
    };
    let remotes = [remote("fork"), remote("origin"), remote("upstream")];
    assert_eq!(pick_remote(&remotes, None).unwrap().name, "upstream");
    assert_eq!(pick_remote(&remotes[..2], None).unwrap().name, "origin");
    assert_eq!(pick_remote(&remotes, Some("fork")).unwrap().name, "fork");
    // A choice whose remote is gone falls back.
    assert_eq!(
        pick_remote(&remotes, Some("gone")).unwrap().name,
        "upstream"
    );
}

fn line(kind: DiffLineKind, text: &str, old: Option<u32>, new: Option<u32>) -> DiffLine {
    DiffLine {
        kind,
        text: text.into(),
        old_line: old,
        new_line: new,
        no_newline: false,
        crlf: false,
    }
}

/// `fn pay` starts at new line `at`; `retry()` replaces `send()`.
fn diff(at: u32) -> FileDiff {
    FileDiff {
        path: "src/pay.rs".into(),
        hunks: vec![Hunk {
            old_start: 10,
            old_lines: 3,
            new_start: at,
            new_lines: 3,
            header: String::new(),
            lines: vec![
                line(DiffLineKind::Context, "fn pay() {", Some(10), Some(at)),
                line(DiffLineKind::Del, "    send();", Some(11), None),
                line(DiffLineKind::Add, "    retry();", None, Some(at + 1)),
                line(DiffLineKind::Context, "}", Some(12), Some(at + 2)),
            ],
        }],
        ..FileDiff::default()
    }
}

fn draft(start: LineRef, end: LineRef, quote: &str) -> PrDraft {
    PrDraft {
        id: Ulid::from_parts(1, 1),
        author: "user".into(),
        body: "why?".into(),
        finished: true,
        anchor: Some(PrAnchor {
            old_path: "src/pay.rs".into(),
            new_path: "src/pay.rs".into(),
            start,
            end,
            start_at: None,
            end_at: None,
        }),
        quote: quote.into(),
        head: "old".into(),
        diff_hash: Some("h1".into()),
        outdated: false,
    }
}

const ADDED: LineRef = LineRef {
    old: None,
    new: Some(11),
};

#[test]
fn a_draft_follows_its_lines_to_a_new_head() {
    let moved = reanchor(
        &draft(ADDED, ADDED, "    retry();"),
        &diff(30),
        Some("h2"),
        "new",
    );
    let anchor = moved.anchor.unwrap();
    assert_eq!(
        anchor.start,
        LineRef {
            old: None,
            new: Some(31)
        }
    );
    assert_eq!(
        (
            moved.head.as_str(),
            moved.diff_hash.as_deref(),
            moved.outdated
        ),
        ("new", Some("h2"), false)
    );
}

#[test]
fn a_removed_line_is_searched_on_the_old_side() {
    let removed = LineRef {
        old: Some(11),
        new: None,
    };
    let moved = reanchor(
        &draft(removed, removed, "    send();"),
        &diff(30),
        Some("h2"),
        "new",
    );
    assert_eq!(moved.anchor.unwrap().start, removed);
    assert!(!moved.outdated);
}

#[test]
fn a_removed_line_never_moves_to_the_new_side() {
    let removed = LineRef {
        old: Some(11),
        new: None,
    };
    // `send();` stays in the file now: it is context, not a removal.
    let before = draft(removed, removed, "    send();");
    let mut kept = diff(10);
    kept.hunks[0].lines[1] = line(DiffLineKind::Context, "    send();", Some(11), Some(11));
    let after = reanchor(&before, &kept, Some("h2"), "new");
    assert!(after.outdated);
    assert_eq!(after.anchor, before.anchor);
}

#[test]
fn a_context_line_with_the_same_text_does_not_hide_the_removal() {
    let removed = LineRef {
        old: Some(11),
        new: None,
    };
    let mut both = diff(10);
    both.hunks[0].lines.push(line(
        DiffLineKind::Context,
        "    send();",
        Some(13),
        Some(13),
    ));
    let moved = reanchor(
        &draft(removed, removed, "    send();"),
        &both,
        Some("h2"),
        "new",
    );
    assert!(!moved.outdated);
    assert_eq!(moved.anchor.unwrap().end, removed);
}

#[test]
fn an_unchanged_diff_keeps_even_an_ambiguous_quote() {
    let end = LineRef {
        old: Some(12),
        new: Some(12),
    };
    let mut twice = diff(10);
    twice.hunks.push(twice.hunks[0].clone());
    assert!(!reanchor(&draft(end, end, "}"), &twice, Some("h1"), "new").outdated);
    assert!(reanchor(&draft(end, end, "}"), &twice, Some("h2"), "new").outdated);
}

#[test]
fn a_gone_line_makes_the_draft_outdated_and_keeps_its_place() {
    let before = draft(ADDED, ADDED, "    gone();");
    let after = reanchor(&before, &diff(10), Some("h2"), "new");
    assert!(after.outdated);
    assert_eq!((after.anchor, after.head), (before.anchor, before.head));
}

#[test]
fn a_quote_is_the_picked_side_only() {
    let first = LineRef {
        old: Some(10),
        new: Some(10),
    };
    let last = LineRef {
        old: Some(12),
        new: Some(12),
    };
    assert_eq!(
        quote_of(&diff(10), first, last).unwrap(),
        "fn pay() {\n    retry();\n}"
    );
    assert_eq!(
        quote_of(
            &diff(10),
            ADDED,
            LineRef {
                old: None,
                new: Some(99)
            }
        ),
        None
    );
}

fn summary(number: u64) -> PrSummary {
    PrSummary {
        pr: PrRef {
            account_id: Ulid::from_parts(1, 2),
            path: "acme/shop".into(),
            number,
        },
        title: format!("PR {number}"),
        author: Some("minh".into()),
        url: String::new(),
        state: PrState::Open,
        draft: false,
        source_branch: "a".into(),
        target_branch: "main".into(),
        head: "h".into(),
        updated_at: 0,
        ci: CiState::Passed,
        open_threads: None,
        needs_me: false,
        mine: false,
    }
}

#[test]
fn the_web_port_of_a_remote_is_kept_and_an_ssh_port_never() {
    for (url, port) in [
        ("https://gitlab.example.com:8443/acme/shop.git", Some(8443)),
        ("http://lan@gitlab.example.com:8080/acme/shop", Some(8080)),
        ("https://gitlab.example.com:443/acme/shop", None),
        ("http://gitlab.example.com:80/acme/shop", None),
        ("https://gitlab.example.com/acme/shop", None),
        ("ssh://git@gitlab.example.com:2222/acme/shop.git", None),
        ("git@gitlab.example.com:acme/shop.git", None),
    ] {
        let got = parse_remote(url).unwrap_or_else(|| panic!("{url}"));
        assert_eq!(got.port, port, "{url}");
    }
}

#[test]
fn a_connect_form_starts_with_http_for_a_plain_http_remote() {
    for (url, address) in [
        ("http://git.lan:8080/acme/shop", "http://git.lan:8080"),
        ("http://git.lan/acme/shop", "http://git.lan"),
        ("https://git.lan:8443/acme/shop", "git.lan:8443"),
        ("git@git.lan:acme/shop.git", "git.lan"),
    ] {
        let url = parse_remote(url).unwrap();
        let remote = ForgeRemote {
            name: "origin".into(),
            host: url.host,
            path: url.path,
            port: url.port,
            http: url.http,
        };
        assert_eq!(remote.address(), address);
    }
}

#[test]
fn a_list_reports_new_review_requests_and_own_failed_ci_once() {
    let old = [
        summary(1),
        PrSummary {
            mine: true,
            ..summary(2)
        },
        PrSummary {
            needs_me: true,
            ..summary(3)
        },
    ];
    let new = [
        PrSummary {
            needs_me: true,
            ..summary(1)
        },
        PrSummary {
            mine: true,
            ci: CiState::Failed,
            ..summary(2)
        },
        PrSummary {
            needs_me: true,
            ..summary(3)
        },
        PrSummary {
            ci: CiState::Failed,
            ..summary(4)
        },
    ];
    let kinds = |news: Vec<News>| {
        news.into_iter()
            .map(|n| (n.pr.number, n.kind))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        kinds(list_news(Some(&old), &new)),
        [(1, NewsKind::ReviewAsked), (2, NewsKind::CiFailed)]
    );
    assert!(list_news(Some(&new), &new).is_empty());
    // The first load of a repository is not news.
    assert!(list_news(None, &new).is_empty());
}

fn detail(threads: Vec<PrThread>, reviewers: Vec<PrReviewer>) -> PrDetail {
    PrDetail {
        summary: summary(1),
        description: String::new(),
        base_sha: "b".into(),
        start_sha: "s".into(),
        reviewers,
        jobs: vec![],
        commits: vec![],
        threads,
        limits: PrLimits::default(),
        loaded_at: 0,
        reviewed_head: None,
        checkout_task: None,
    }
}

#[test]
fn answers_in_my_threads_and_requested_changes_are_news() {
    let comment = |id: &str, author: &str| PrComment {
        id: id.into(),
        author: Some(author.into()),
        body: "x".into(),
        created_at: 0,
        mine: author == "lan",
        system: false,
    };
    let thread = |id: &str, comments: Vec<PrComment>| PrThread {
        id: id.into(),
        anchor: None,
        outdated: false,
        resolvable: true,
        resolved: false,
        comments,
    };
    let old = detail(
        vec![
            thread("t1", vec![comment("1", "lan")]),
            thread("t2", vec![comment("2", "minh")]),
        ],
        vec![],
    );
    let new = detail(
        vec![
            thread("t1", vec![comment("1", "lan"), comment("3", "minh")]),
            thread("t2", vec![comment("2", "minh"), comment("4", "hoa")]),
        ],
        vec![PrReviewer {
            login: "minh".into(),
            state: ReviewState::ChangesRequested,
        }],
    );
    let news = detail_news(Some(&old), &new, "lan");
    assert_eq!(news.len(), 1, "t2 is not my thread and this PR is not mine");
    assert_eq!(
        (news[0].kind, news[0].thread.as_deref()),
        (NewsKind::Answered, Some("t1"))
    );

    let mine = |mut d: PrDetail| {
        d.summary.mine = true;
        d
    };
    // Owning the PR does not make t2 mine.
    let news = detail_news(Some(&mine(old.clone())), &mine(new), "lan");
    assert_eq!(
        news.iter()
            .map(|n| (n.kind, n.thread.as_deref()))
            .collect::<Vec<_>>(),
        [
            (NewsKind::Answered, Some("t1")),
            (NewsKind::ChangesRequested, None)
        ]
    );

    // My own comment and the host's are not answers.
    let system = PrComment {
        system: true,
        ..comment("6", "minh")
    };
    let quiet = detail(
        vec![thread(
            "t1",
            vec![comment("1", "lan"), comment("5", "lan"), system],
        )],
        vec![],
    );
    assert!(detail_news(Some(&old), &quiet, "lan").is_empty());
}

#[test]
fn counters_are_those_before_the_line_is_counted() {
    let at = |old, new| counters(&diff(20), LineRef { old, new });
    // A context line, a removed one, the added one after it, and the context after both.
    assert_eq!(at(Some(10), Some(20)), Some((10, 20)));
    assert_eq!(at(Some(11), None), Some((11, 21)));
    assert_eq!(at(None, Some(21)), Some((12, 21)));
    assert_eq!(at(Some(12), Some(22)), Some((12, 22)));
    assert_eq!(at(None, Some(99)), None);
}

#[test]
fn a_new_file_counts_its_old_side_from_zero() {
    let mut new = diff(1);
    new.hunks[0].old_start = 0;
    new.hunks[0].lines = vec![
        line(DiffLineKind::Add, "a", None, Some(1)),
        line(DiffLineKind::Add, "b", None, Some(2)),
    ];
    let second = LineRef {
        old: None,
        new: Some(2),
    };
    assert_eq!(counters(&new, second), Some((0, 2)));
}

#[test]
fn a_draft_that_is_not_outdated_has_the_counters_of_its_lines() {
    let before = draft(ADDED, ADDED, "    retry();");
    // Moved, and left where it is by an unchanged diff.
    for (at, hash, wanted) in [(30, "h2", (12, 31)), (10, "h1", (12, 11))] {
        let after = reanchor(&before, &diff(at), Some(hash), "new");
        let anchor = after.anchor.unwrap();
        assert_eq!(
            (anchor.start_at, anchor.end_at),
            (Some(wanted), Some(wanted))
        );
    }
}

#[test]
fn the_folder_of_an_install_is_stripped_from_http_paths_only() {
    let base = "https://example.com/gitlab";
    assert_eq!(api_path(base, "gitlab/acme/shop", false), "acme/shop");
    assert_eq!(api_path(base, "acme/shop", false), "acme/shop");
    let root = "https://example.com";
    assert_eq!(api_path(root, "acme/shop", false), "acme/shop");
    // A group may have the folder's name; SSH knows no folder.
    assert_eq!(api_path(base, "gitlab/shop", true), "gitlab/shop");
}
