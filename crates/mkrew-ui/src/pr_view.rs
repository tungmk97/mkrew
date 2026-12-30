//! Rules of the pull request views (GitHub PRs, GitLab MRs), tested without drawing.

pub mod connect;
pub mod data;
pub mod draft;
pub mod list;
pub mod pane;
pub mod reply;
pub mod rows;
pub mod submit;

use mkrew_protocol::ForgeKind;

/// Whether a refusal of `forge.remove` is the one the user may override. The daemon answers
/// every refusal with the same code, so only its words tell (`server/forge.rs`).
pub fn asks_to_delete(refusal: &str) -> bool {
    refusal.contains("unsent comment") && refusal.ends_with("of this account will be deleted")
}

/// What removing an account says about the typed replies it deletes.
pub fn unsent_comments(replies: usize, drafts: usize) -> String {
    let named = |count: usize, one: &str, many: &str| {
        (count > 0).then(|| format!("{count} unsent {}", if count == 1 { one } else { many }))
    };
    let both: Vec<String> = [
        named(replies, "reply", "replies"),
        named(drafts, "draft comment", "draft comments"),
    ]
    .into_iter()
    .flatten()
    .collect();
    format!("{} of this account will be deleted", both.join(" and "))
}

pub fn number(kind: ForgeKind, number: u64) -> String {
    match kind {
        ForgeKind::Github => format!("#{number}"),
        ForgeKind::Gitlab => format!("!{number}"),
    }
}
pub fn noun(kind: ForgeKind) -> &'static str {
    match kind {
        ForgeKind::Github => "PR",
        ForgeKind::Gitlab => "MR",
    }
}

/// [`noun`] in a sentence.
pub fn long_noun(kind: ForgeKind) -> &'static str {
    match kind {
        ForgeKind::Github => "pull request",
        ForgeKind::Gitlab => "merge request",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_refusal_for_unsent_comments_asks_to_delete() {
        // The daemon's words (`server/forge.rs`, `remove`).
        for n in ["1 unsent comment", "3 unsent comments"] {
            assert!(asks_to_delete(&format!(
                "{n} of this account will be deleted"
            )));
        }
        assert!(!asks_to_delete(
            "the account is kept, its token could not be deleted: no keyring"
        ));
        assert!(!asks_to_delete("database is locked"));
    }

    #[test]
    fn each_host_has_its_own_names() {
        assert_eq!(number(ForgeKind::Github, 12), "#12");
        assert_eq!(number(ForgeKind::Gitlab, 12), "!12");
        assert_eq!(noun(ForgeKind::Github), "PR");
        assert_eq!(noun(ForgeKind::Gitlab), "MR");
    }
}
