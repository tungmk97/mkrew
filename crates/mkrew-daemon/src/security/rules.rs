//! The source rules shipped with Mkrew: `security-rules/{mkrew,third-party}` (spec 8.6, 8.7).

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    pub folders: Vec<PathBuf>,
    pub ids: HashSet<String>,
    /// Over every rule file: another set makes another base scan.
    pub hash: String,
}

/// Reads the rule sets in `folders`; one without a rule file is an error, so a broken install is
/// not taken for clean code.
pub fn load(folders: Vec<PathBuf>) -> io::Result<Rules> {
    let (mut ids, mut sha) = (HashSet::new(), Sha256::new());
    for folder in &folders {
        let mut files = Vec::new();
        collect(folder, &mut files)?;
        if files.is_empty() {
            let message = format!("no rules in {}", folder.display());
            return Err(io::Error::new(io::ErrorKind::NotFound, message));
        }
        files.sort();
        for file in files {
            let text = std::fs::read_to_string(&file)?;
            ids.extend(text.lines().filter_map(rule_id));
            sha.update((text.len() as u64).to_le_bytes());
            sha.update(text.as_bytes());
        }
    }
    Ok(Rules {
        folders,
        ids,
        hash: sha.finalize().iter().map(|b| format!("{b:02x}")).collect(),
    })
}

fn collect(folder: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(&path, files)?;
        } else if path.extension().is_some_and(|e| e == "yml" || e == "yaml") {
            files.push(path);
        }
    }
    Ok(())
}

/// `- id: name` or `- id: "name"`, at the start of a rule.
fn rule_id(line: &str) -> Option<String> {
    let id = line.trim_start().strip_prefix("- id:")?.trim();
    let id = id.trim_matches(['"', '\'']);
    (!id.is_empty()).then(|| id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Free rules that repeat Mkrew's own (spec 8.7). An update of the set must not bring one back.
    const LEFT_OUT: [&str; 17] = [
        "javascript_eval_rule-eval-with-expression",
        "javascript_react_rule-dangerouslysetinnerhtml",
        "python_eval_rule-eval",
        "python_exec_rule-exec-used",
        "python_exec_rule-os-path",
        "python_exec_rule-os-popen2",
        "python_exec_rule-subprocess-call",
        "python_exec_rule-subprocess-popen-shell-true",
        "python_exec_rule-subprocess-shell-TRUE",
        "python_sql_rule-hardcoded-sql-expression",
        "rules_lgpl_javascript_database_rule-node-knex-sqli-injection",
        "rules_lgpl_javascript_database_rule-node-sqli-injection",
        "rules_lgpl_javascript_eval_rule-eval-nodejs",
        "rules_lgpl_javascript_eval_rule-vm-code-injection",
        "rules_lgpl_javascript_exec_rule-shelljs-os-command-exec",
        "rules_lgpl_javascript_ssrf_rule-node-ssrf",
        "rules_lgpl_javascript_traversal_rule-join-resolve-path-traversal",
    ];

    fn shipped() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("security-rules")
    }

    #[test]
    fn the_shipped_sets_are_complete_and_repeat_nothing() {
        let own = load(vec![shipped().join("mkrew")]).unwrap();
        assert_eq!(own.ids.len(), 14);
        assert!(own.ids.iter().all(|id| id.starts_with("mkrew-")));
        let free = load(vec![shipped().join("third-party")]).unwrap();
        assert_eq!(free.ids.len(), 273);
        for id in LEFT_OUT {
            assert!(!free.ids.contains(id), "{id}");
        }
        assert_ne!(own.hash, free.hash);
        assert!(load(vec![shipped().join("mkrew").join("no-such-set")]).is_err());
    }

    /// A message with a metavariable would carry source text, even a password, into the database.
    /// GPL files are not shipped.
    #[test]
    fn free_rules_quote_no_source_and_have_an_allowed_license() {
        let mut files = Vec::new();
        collect(&shipped().join("third-party"), &mut files).unwrap();
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let license = text.lines().find(|l| l.contains("License:")).unwrap();
            let allowed = [
                "MIT",
                "Apache 2.0",
                "GNU Lesser General Public License v3.0",
            ];
            assert!(
                allowed.iter().any(|a| license.contains(a)),
                "{}",
                file.display()
            );
            // The key and the deeper lines after it.
            let indent = |l: &str| l.len() - l.trim_start().len();
            let mut lines = text.lines().skip_while(|l| {
                let key = l.trim_start().trim_start_matches("- ");
                !key.starts_with("message:")
            });
            let first = lines.next().unwrap();
            let rest = lines.take_while(|l| l.trim().is_empty() || indent(l) > indent(first));
            let message = std::iter::once(first)
                .chain(rest)
                .collect::<Vec<_>>()
                .join("\n");
            let named = message.split('$').skip(1).any(|rest| {
                rest.starts_with(|c: char| c.is_ascii_uppercase() || c.is_ascii_digit())
            });
            assert!(!named, "{}", file.display());
        }
    }
}
