//! Pull requests (spec 2026-12-26, ADR 0139): the pure rules. No network, no git.

use std::collections::{HashMap, HashSet};

use mkrew_protocol::{
    CiState, DiffSide, FileDiff, ForgeRemote, LineRef, PrDetail, PrDraft, PrRef, PrSummary,
    ReviewState,
};

#[cfg(test)]
mod tests;

/// A git remote on a host. When `ssh`, `host` may still be an alias, so it keeps its case
/// (SSH `Host` patterns are case-sensitive); an http(s) host is lower case.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteUrl {
    pub host: String,
    pub path: String,
    pub ssh: bool,
    /// The port of an http or https remote, when it is not the scheme's own. An ssh port says
    /// nothing about the web address.
    pub port: Option<u16>,
    /// The remote's own scheme is plain http.
    pub http: bool,
}

/// `None` for local paths and anything that names no repository on a host.
pub fn parse_remote(url: &str) -> Option<RemoteUrl> {
    let url = url.trim();
    let (authority, path, web_port) = if let Some((scheme, rest)) = url.split_once("://") {
        // The scheme's own port; `None` for ssh.
        let web_port = match scheme.to_ascii_lowercase().as_str() {
            "https" => Some(443),
            "http" => Some(80),
            "ssh" | "git+ssh" => None,
            _ => return None,
        };
        let (authority, path) = rest.split_once('/')?;
        (authority, path, web_port)
    } else {
        // `user@host:path`; one letter before `:` is a Windows drive.
        let (authority, path) = url.split_once(':')?;
        if authority.len() < 2 || authority.contains(['/', '\\']) {
            return None;
        }
        (authority, path, None)
    };
    let ssh = web_port.is_none();
    let mut named = authority.rsplit('@').next()?.split(':');
    let host = named.next()?;
    let port = web_port.and_then(|own: u16| {
        let port = named.next()?.parse().ok()?;
        (port != own).then_some(port)
    });
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    // The host goes to `ssh -G`: a leading `-` would be an option, and other characters can
    // reach the shell of a `Match exec` in the user's config.
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-');
    if host.is_empty() || host.starts_with('-') || !host.chars().all(plain) || !path.contains('/') {
        return None;
    }
    Some(RemoteUrl {
        host: if ssh {
            host.to_owned()
        } else {
            host.to_ascii_lowercase()
        },
        path: path.to_owned(),
        ssh,
        port,
        http: web_port == Some(80),
    })
}

/// `https://git.example.com:8443` -> `git.example.com`.
pub fn host_of(base_url: &str) -> &str {
    let rest = base_url
        .split_once("://")
        .map_or(base_url, |(_, rest)| rest);
    rest.split(['/', ':']).next().unwrap_or(rest)
}

/// The path the API knows: an http remote of an install below a folder starts with the folder.
/// An SSH path never does.
pub fn api_path<'a>(base_url: &str, path: &'a str, ssh: bool) -> &'a str {
    if ssh {
        return path;
    }
    let folder = base_url
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('/'));
    folder
        .and_then(|(_, folder)| path.strip_prefix(folder)?.strip_prefix('/'))
        .unwrap_or(path)
}

/// The user's choice, else `upstream`, else `origin`, else the first by name.
pub fn pick_remote<'a>(
    remotes: &'a [ForgeRemote],
    chosen: Option<&str>,
) -> Option<&'a ForgeRemote> {
    let named = |name: &str| remotes.iter().find(|r| r.name == name);
    chosen
        .and_then(named)
        .or_else(|| named("upstream"))
        .or_else(|| named("origin"))
        .or_else(|| remotes.iter().min_by(|a, b| a.name.cmp(&b.name)))
}

/// The lines one side of `diff` shows, in order, hunk by hunk.
fn side_lines(diff: &FileDiff, side: DiffSide) -> Vec<Vec<(LineRef, &str)>> {
    diff.hunks
        .iter()
        .map(|hunk| {
            hunk.lines
                .iter()
                .map(|l| {
                    (
                        LineRef {
                            old: l.old_line,
                            new: l.new_line,
                        },
                        l.text.as_str(),
                    )
                })
                .filter(|(at, _)| match side {
                    DiffSide::Old => at.old.is_some(),
                    DiffSide::New => at.new.is_some(),
                })
                .collect()
        })
        .collect()
}

/// The text from `start` to `end` on the side of `end`; `None` when a line is not in one hunk.
pub fn quote_of(diff: &FileDiff, start: LineRef, end: LineRef) -> Option<String> {
    side_lines(diff, end.side()).iter().find_map(|lines| {
        let first = lines.iter().position(|(at, _)| *at == start)?;
        let last = lines.iter().position(|(at, _)| *at == end)?;
        let picked = lines.get(first..=last)?;
        Some(
            picked
                .iter()
                .map(|(_, text)| *text)
                .collect::<Vec<_>>()
                .join("\n"),
        )
    })
}

/// The old and new line counters of `diff` where it shows `line`, before that line is counted:
/// GitLab names a diff line by them.
pub fn counters(diff: &FileDiff, line: LineRef) -> Option<(u32, u32)> {
    diff.hunks.iter().find_map(|hunk| {
        let (mut old, mut new) = (hunk.old_start, hunk.new_start);
        for shown in &hunk.lines {
            if (shown.old_line, shown.new_line) == (line.old, line.new) {
                return Some((old, new));
            }
            old += u32::from(shown.old_line.is_some());
            new += u32::from(shown.new_line.is_some());
        }
        None
    })
}

/// `draft` at `head`: unmoved when its file's diff is the same text, moved when its quote is in
/// the new diff exactly once, ending on the same side, else outdated at its old place.
pub fn reanchor(draft: &PrDraft, diff: &FileDiff, diff_hash: Option<&str>, head: &str) -> PrDraft {
    let mut next = draft.clone();
    let Some(anchor) = &mut next.anchor else {
        head.clone_into(&mut next.head);
        return next;
    };
    let same = !draft.outdated && diff_hash.is_some() && draft.diff_hash.as_deref() == diff_hash;
    if !same {
        let quote: Vec<&str> = draft.quote.split('\n').collect();
        let side = anchor.end.side();
        // The old side also shows context lines, which are on the new side.
        let sides = side_lines(diff, side);
        let mut found = sides.iter().flat_map(|lines| {
            lines
                .windows(quote.len())
                .filter(|w| {
                    w[w.len() - 1].0.side() == side
                        && w.iter().map(|(_, text)| *text).eq(quote.iter().copied())
                })
                .map(|w| (w[0].0, w[w.len() - 1].0))
        });
        let (Some((start, end)), None) = (found.next(), found.next()) else {
            next.outdated = true;
            return next;
        };
        anchor.start = start;
        anchor.end = end;
        next.outdated = false;
    }
    anchor.start_at = counters(diff, anchor.start);
    anchor.end_at = counters(diff, anchor.end);
    head.clone_into(&mut next.head);
    next.diff_hash = diff_hash.map(str::to_owned);
    next
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewsKind {
    ReviewAsked,
    Answered,
    ChangesRequested,
    CiFailed,
}

/// Something that needs the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct News {
    pub pr: PrRef,
    pub title: String,
    pub kind: NewsKind,
    pub thread: Option<String>,
}

fn news(summary: &PrSummary, kind: NewsKind, thread: Option<String>) -> News {
    News {
        pr: summary.pr.clone(),
        title: summary.title.clone(),
        kind,
        thread,
    }
}

/// `old` `None` = the first load, which is never news.
pub fn list_news(old: Option<&[PrSummary]>, new: &[PrSummary]) -> Vec<News> {
    let Some(old) = old else { return Vec::new() };
    let before: HashMap<u64, &PrSummary> = old.iter().map(|p| (p.pr.number, p)).collect();
    let mut out = Vec::new();
    for pr in new {
        let was = before.get(&pr.pr.number);
        if pr.needs_me && !was.is_some_and(|w| w.needs_me) {
            out.push(news(pr, NewsKind::ReviewAsked, None));
        }
        if pr.mine && pr.ci == CiState::Failed && was.is_some_and(|w| w.ci != CiState::Failed) {
            out.push(news(pr, NewsKind::CiFailed, None));
        }
    }
    out
}

/// A thread is the user's when they wrote in it.
pub fn detail_news(old: Option<&PrDetail>, new: &PrDetail, login: &str) -> Vec<News> {
    let Some(old) = old else { return Vec::new() };
    let known: HashSet<&str> = old
        .threads
        .iter()
        .flat_map(|t| &t.comments)
        .map(|c| c.id.as_str())
        .collect();
    let mut out = Vec::new();
    for thread in &new.threads {
        let involved = thread.comments.iter().any(|c| c.mine);
        let answered = thread
            .comments
            .iter()
            .any(|c| !c.mine && !c.system && !known.contains(c.id.as_str()));
        if involved && answered {
            out.push(news(
                &new.summary,
                NewsKind::Answered,
                Some(thread.id.clone()),
            ));
        }
    }
    let asked = |detail: &PrDetail| {
        detail
            .reviewers
            .iter()
            .any(|r| r.login != login && r.state == ReviewState::ChangesRequested)
    };
    if new.summary.mine && asked(new) && !asked(old) {
        out.push(news(&new.summary, NewsKind::ChangesRequested, None));
    }
    out
}
