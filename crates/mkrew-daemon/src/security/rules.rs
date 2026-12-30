//! The source rules shipped with Mkrew: `security-rules/{mkrew,third-party}` (spec 8.6, 8.7).

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use mkrew_protocol::security::Category;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    pub folders: Vec<PathBuf>,
    pub ids: HashSet<String>,
    /// Those that come with Mkrew. Only their messages are known to quote no source.
    pub shipped: HashSet<String>,
    /// The shipped files with their rules.
    files: Vec<(PathBuf, Vec<(String, Category)>)>,
    /// The user's folder.
    own: Option<PathBuf>,
    /// Over every rule file: another set makes another base scan.
    pub hash: String,
}

/// Reads the rule sets in `folders` and the user's `own`; one without a rule file is an error, so a
/// broken install is not taken for clean code.
pub fn load(mut folders: Vec<PathBuf>, own: Option<PathBuf>) -> io::Result<Rules> {
    let (mut ids, mut shipped, mut sha) = (HashSet::new(), HashSet::new(), Sha256::new());
    let mut shipped_files = Vec::new();
    let of_mkrew = folders.len();
    folders.extend(own.clone());
    for (n, folder) in folders.iter().enumerate() {
        let mut files = Vec::new();
        collect(folder, &mut files)?;
        if files.is_empty() {
            let message = format!("no rules in {}", folder.display());
            return Err(io::Error::new(io::ErrorKind::NotFound, message));
        }
        files.sort();
        for file in files {
            let text = std::fs::read_to_string(&file)?;
            for id in text.lines().filter_map(rule_id) {
                if n < of_mkrew {
                    shipped.insert(id.clone());
                } else {
                    // The user's rule may have the name of a shipped one.
                    shipped.remove(&id);
                }
                ids.insert(id);
            }
            sha.update((text.len() as u64).to_le_bytes());
            sha.update(text.as_bytes());
            if n < of_mkrew {
                let ids = text.lines().filter_map(rule_id);
                shipped_files.push((file, ids.zip(categories(&text)).collect()));
            }
        }
    }
    Ok(Rules {
        folders,
        ids,
        shipped,
        files: shipped_files,
        own,
        hash: sha.finalize().iter().map(|b| format!("{b:02x}")).collect(),
    })
}

impl Rules {
    /// The folders and the single files that find `chosen`. The user's folder is always whole: how
    /// its files name a weakness is not known, so what they find is sorted out afterwards.
    pub fn pick(&self, chosen: &[Category]) -> (Vec<PathBuf>, Vec<PathBuf>) {
        if chosen.is_empty() {
            return (self.folders.clone(), Vec::new());
        }
        let files = (self.files.iter())
            .filter(|(_, rules)| rules.iter().any(|(_, c)| c.is_in(chosen)))
            .map(|(file, _)| file.clone())
            .collect();
        (self.own.iter().cloned().collect(), files)
    }

    /// The rules whose silence proves something after a scan for `chosen`. Not those of the user
    /// when it was limited: a match may have been dropped as another category.
    pub fn proving(&self, chosen: &[Category]) -> HashSet<String> {
        if chosen.is_empty() {
            return self.ids.clone();
        }
        (self.files.iter().flat_map(|(_, rules)| rules))
            .filter(|(id, c)| c.is_in(chosen) && self.shipped.contains(id))
            .map(|(id, _)| id.clone())
            .collect()
    }
}

/// The categories of the rules in a shipped file, from its `cwe:` lines.
fn categories(text: &str) -> Vec<Category> {
    let number = |line: &str| {
        let value = line.trim().strip_prefix("cwe:")?.trim().trim_matches('"');
        let digits = value.strip_prefix("CWE-")?;
        let end = digits.find(|c: char| !c.is_ascii_digit());
        digits[..end.unwrap_or(digits.len())].parse().ok()
    };
    (text.lines())
        .filter_map(number)
        .map(|cwe| Category::of_cwe(Some(cwe)))
        .collect()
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
    use mkrew_protocol::security::Scanner;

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
        let own = load(vec![shipped().join("mkrew")], None).unwrap();
        assert_eq!(own.ids.len(), 14);
        assert!(own.ids.iter().all(|id| id.starts_with("mkrew-")));
        let free = load(vec![shipped().join("third-party")], None).unwrap();
        assert_eq!(free.ids.len(), 273);
        for id in LEFT_OUT {
            assert!(!free.ids.contains(id), "{id}");
        }
        assert_ne!(own.hash, free.hash);
        assert!(load(vec![shipped().join("mkrew").join("no-such-set")], None).is_err());
    }

    /// A rule without a category would run in no limited scan, and nobody would see it.
    #[test]
    fn every_shipped_rule_has_a_category_and_every_source_category_a_rule() {
        let folders = vec![shipped().join("mkrew"), shipped().join("third-party")];
        let rules = load(folders, None).unwrap();
        for (file, of) in &rules.files {
            let text = std::fs::read_to_string(file).unwrap();
            let ids = text.lines().filter_map(rule_id).count();
            assert_eq!(of.len(), ids, "{}", file.display());
        }
        let source = |c: &Category| c.scanner() == Scanner::Opengrep;
        for category in Category::ALL.into_iter().filter(source) {
            let (folders, files) = rules.pick(&[category]);
            assert!(folders.is_empty());
            assert!(!files.is_empty(), "{category:?}");
            assert!(files.len() < rules.files.len(), "{category:?}");
        }
    }

    #[test]
    fn the_rules_of_the_user_run_in_every_scan_of_the_source() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("own.yml"), "rules:\n  - id: mine\n").unwrap();
        let own = dir.path().to_owned();
        let rules = load(vec![shipped().join("mkrew")], Some(own.clone())).unwrap();
        let (folders, files) = rules.pick(&[Category::Xss]);
        assert_eq!(folders, [own]);
        assert_eq!(files.len(), 2, "{files:?}");
        assert_eq!(rules.pick(&[]), (rules.folders.clone(), vec![]));
        assert!(rules.proving(&[]).contains("mine"));
        let proving = rules.proving(&[Category::Xss]);
        assert!(proving.contains("mkrew-cross-site-scripting"));
        assert!(!proving.contains("mine"), "its match may be dropped");
        assert!(!proving.contains("mkrew-sql-injection"), "it did not run");
    }

    #[test]
    fn a_rule_of_the_user_is_not_a_shipped_one_even_with_its_name() {
        let dir = tempfile::tempdir().unwrap();
        let text = "rules:\n  - id: mine\n  - id: mkrew-fastapi-sql-injection\n";
        std::fs::write(dir.path().join("own.yml"), text).unwrap();
        let shipped = vec![shipped().join("mkrew")];
        let rules = load(shipped, Some(dir.path().to_owned())).unwrap();
        assert_eq!((rules.ids.len(), rules.shipped.len()), (15, 13));
        assert!(!rules.shipped.contains("mkrew-fastapi-sql-injection"));
        assert_eq!(rules.folders.len(), 2);
    }

    /// The app splits a message of Mkrew into title, problem and fix (`security_view.rs`).
    #[test]
    fn mkrew_messages_say_what_follows_and_how_to_fix_it() {
        let mut files = Vec::new();
        collect(&shipped().join("mkrew"), &mut files).unwrap();
        let mut seen = 0;
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            for rest in text.split("message: >-").skip(1) {
                let message = rest.split("metadata:").next().unwrap();
                let words: Vec<&str> = message.split_whitespace().collect();
                let message = words.join(" ");
                let (problem, fix) = message.split_once(". ").unwrap();
                assert!(problem.contains(", so "), "{message}");
                assert!(fix.ends_with('.'), "{message}");
                seen += 1;
            }
        }
        assert_eq!(seen, 14);
    }

    /// A message with a metavariable would carry source text, even a password, into the database.
    /// GPL files are not shipped. Mkrew's own rules need no license line.
    #[test]
    fn rules_quote_no_source_and_have_an_allowed_license() {
        let mut files = Vec::new();
        collect(&shipped().join("third-party"), &mut files).unwrap();
        collect(&shipped().join("mkrew"), &mut files).unwrap();
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let free = !file.starts_with(shipped().join("mkrew"));
            let license = text.lines().find(|l| l.contains("License:"));
            let allowed = [
                "MIT",
                "Apache 2.0",
                "GNU Lesser General Public License v3.0",
            ];
            assert!(
                !free || license.is_some_and(|l| allowed.iter().any(|a| l.contains(a))),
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
