//! The "Fix with agent" dialog (SPEC §20Q): the parts without GPUI.

use mkrew_protocol::security::{Finding, FixCheck, FixParams, Impact};
use ulid::Ulid;

/// The first three of `names`, then how many more: the dialog must not outgrow the window.
pub fn few(names: &[String]) -> String {
    const SHOWN: usize = 3;
    let shown = names[..names.len().min(SHOWN)].join(", ");
    match names.len().saturating_sub(SHOWN) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

pub struct FixDialog {
    pub project_id: Ulid,
    pub findings: Vec<Finding>,
    /// `None` = the workspace's default agent.
    pub agent: Option<String>,
    pub worktree: bool,
    /// The agent reads a file that holds a secret (`prompt::reads_secret`).
    pub secret: bool,
    pub allow_secrets: bool,
    /// `None` = Git has not answered yet.
    pub check: Option<FixCheck>,
    /// The request is on its way.
    pub busy: bool,
    pub error: Option<String>,
}

impl FixDialog {
    pub fn new(project_id: Ulid, findings: Vec<Finding>, secret: bool) -> Self {
        Self {
            project_id,
            findings,
            agent: None,
            worktree: true,
            secret,
            allow_secrets: false,
            check: None,
            busy: false,
            error: None,
        }
    }

    pub fn checked(&mut self, check: Result<FixCheck, String>) {
        match check {
            Ok(check) => {
                self.check = Some(check);
                self.worktree = self.can_worktree();
            }
            Err(error) => self.error = Some(error),
        }
    }

    pub fn can_worktree(&self) -> bool {
        (self.check.as_ref()).is_some_and(|check| check.worktree && check.missing.is_empty())
    }

    /// Findings whose fix may break much.
    pub fn risky(&self) -> impl Iterator<Item = &Finding> {
        (self.findings.iter()).filter(|f| f.impact.impact == Impact::High)
    }

    /// Why it cannot start; `None` = it can.
    pub fn blocked(&self) -> Option<&'static str> {
        if self.busy {
            Some("Starting the agent…")
        } else if self.check.is_none() && self.error.is_some() {
            Some("Close and try again")
        } else if self.check.is_none() {
            Some("Reading the Git state…")
        } else if self.secret && !self.allow_secrets {
            Some("Allow the agent to read the secret first")
        } else {
            None
        }
    }

    pub fn params(&self) -> Option<FixParams> {
        self.blocked().is_none().then(|| FixParams {
            project_id: self.project_id,
            finding_ids: self.findings.iter().map(|f| f.id).collect(),
            agent_profile: self.agent.clone(),
            worktree: self.worktree,
            allow_secrets: self.allow_secrets,
        })
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::security::*;

    use super::*;

    fn finding(detail: Detail) -> Finding {
        Finding {
            id: Ulid::new(),
            project_id: Ulid::nil(),
            detail,
            severity: Severity::High,
            rated: true,
            impact: ImpactReport::estimated(Impact::High),
            handling: Handling::Open,
            ignore_reason: None,
            confidence: Confidence::Suspected,
            place: Place {
                path: ".env".into(),
                start_line: 1,
                end_line: 1,
            },
            new_in_branch: None,
            first_seen: 0,
            last_seen: 0,
            fix: None,
        }
    }

    #[test]
    fn it_starts_only_when_everything_is_answered() {
        let secret = finding(Detail::Secret { rule: "aws".into() });
        let mut dialog = FixDialog::new(Ulid::nil(), vec![secret.clone()], true);
        assert_eq!(dialog.risky().count(), 1);
        assert!(dialog.params().is_none(), "Git has not answered");
        dialog.checked(Ok(FixCheck {
            worktree: true,
            missing: Vec::new(),
        }));
        assert!(dialog.params().is_none(), "the secret is not allowed");
        dialog.allow_secrets = true;
        let params = dialog.params().unwrap();
        assert!(params.worktree && params.allow_secrets);
        assert_eq!(params.finding_ids, [secret.id]);
        dialog.busy = true;
        assert!(dialog.params().is_none());
    }

    #[test]
    fn a_long_list_of_files_is_cut() {
        let names: Vec<String> = ["a", "b", "c", "d", "e"].map(str::to_owned).into();
        assert_eq!(few(&names[..3]), "a, b, c");
        assert_eq!(few(&names), "a, b, c and 2 more");
    }

    #[test]
    fn code_that_is_not_committed_is_fixed_in_the_workspace() {
        let detail = Detail::Source {
            rules: Vec::new(),
            cwe: None,
            message: String::new(),
            flow: Vec::new(),
        };
        let mut dialog = FixDialog::new(Ulid::nil(), vec![finding(detail)], false);
        dialog.checked(Ok(FixCheck {
            worktree: true,
            missing: vec!["a.py".into()],
        }));
        assert!(!dialog.can_worktree());
        assert!(!dialog.params().unwrap().worktree);
    }
}
