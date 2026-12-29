//! Rules of the pull request views (GitHub PRs, GitLab MRs), tested without drawing.

pub mod connect;
pub mod data;
pub mod draft;
pub mod list;
pub mod pane;
pub mod reply;
pub mod rows;

use mkrew_protocol::ForgeKind;

/// Whether a refusal of `forge.remove` is the one the user may override. The daemon answers
/// every refusal with the same code, so only its words tell (`server/forge.rs`).
pub fn asks_to_delete(refusal: &str) -> bool {
    refusal.contains("unsent comment") && refusal.ends_with("of this account will be deleted")
}

/// What removing an account says about the typed replies it deletes.
pub fn unsent_replies(count: usize) -> String {
    let replies = if count == 1 { "reply" } else { "replies" };
    format!("{count} unsent {replies} of this account will be deleted")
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
