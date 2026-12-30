//! Rules of the pull request views (GitHub PRs, GitLab MRs), tested without drawing.

pub mod connect;
pub mod data;
pub mod draft;
pub mod list;
pub mod page;
pub mod pane;
pub mod reply;
pub mod rows;
pub mod submit;

use std::collections::HashSet;

use mkrew_protocol::{ForgeKind, PrRef};

/// The pull requests with a request of one kind on its way: a second one is not sent, from
/// whichever pane.
#[derive(Default)]
pub struct OnePerPr(HashSet<PrRef>);

impl OnePerPr {
    /// `false`: one runs already.
    pub fn begin(&mut self, pr: &PrRef) -> bool {
        !self.0.contains(pr) && self.0.insert(pr.clone())
    }

    pub fn end(&mut self, pr: &PrRef) {
        self.0.remove(pr);
    }

    pub fn running(&self, pr: &PrRef) -> bool {
        self.0.contains(pr)
    }
}

/// Whether a refusal of `forge.remove` is the one the user may override. The daemon answers
/// every refusal with the same code, so only its words tell (`server/forge.rs`).
pub fn asks_to_delete(refusal: &str) -> bool {
    refusal.contains("unsent comment") && refusal.ends_with("of this account will be deleted")
}

/// What is asked before a removal when this window holds unsent texts, which the daemon does
/// not know. Its own drafts it names itself, with its refusal.
pub fn window_question(replies: usize, drafts: usize) -> Option<String> {
    (replies + drafts > 0).then(|| format!("{}.", unsent_comments(replies, drafts)))
}

/// What removing an account says about the typed replies it deletes.
pub fn unsent_comments(replies: usize, drafts: usize) -> String {
    format!(
        "{} of this account will be deleted",
        named_unsent(replies, drafts)
    )
}

fn named_unsent(replies: usize, drafts: usize) -> String {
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
    both.join(" and ")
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
    fn one_request_of_a_kind_per_pull_request() {
        let pr = |number| PrRef {
            account_id: ulid::Ulid::from_parts(1, 1),
            path: "acme/shop".into(),
            number,
        };
        let mut running = OnePerPr::default();
        assert!(running.begin(&pr(12)));
        assert!(!running.begin(&pr(12)));
        assert!(running.running(&pr(12)) && !running.running(&pr(13)));
        assert!(running.begin(&pr(13)));
        running.end(&pr(12));
        assert!(running.begin(&pr(12)));
    }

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
    fn a_window_with_unsent_texts_asks_for_them_and_claims_no_other() {
        assert_eq!(window_question(0, 0), None);
        assert_eq!(
            window_question(2, 0).as_deref(),
            Some("2 unsent replies of this account will be deleted.")
        );
        assert_eq!(
            window_question(1, 1).as_deref(),
            Some("1 unsent reply and 1 unsent draft comment of this account will be deleted.")
        );
    }

    #[test]
    fn each_host_has_its_own_names() {
        assert_eq!(number(ForgeKind::Github, 12), "#12");
        assert_eq!(number(ForgeKind::Gitlab, 12), "!12");
        assert_eq!(noun(ForgeKind::Github), "PR");
        assert_eq!(noun(ForgeKind::Gitlab), "MR");
    }
}
