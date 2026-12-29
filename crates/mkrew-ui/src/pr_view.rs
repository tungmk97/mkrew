//! Rules of the pull request views (GitHub PRs, GitLab MRs), tested without drawing.

pub mod connect;
pub mod list;

use mkrew_protocol::ForgeKind;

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
    fn each_host_has_its_own_names() {
        assert_eq!(number(ForgeKind::Github, 12), "#12");
        assert_eq!(number(ForgeKind::Gitlab, 12), "!12");
        assert_eq!(noun(ForgeKind::Github), "PR");
        assert_eq!(noun(ForgeKind::Gitlab), "MR");
    }
}
