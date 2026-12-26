//! What outlives a conversation: rules, permissions and the ledger.
//! All plain text in `~/.mach9`, so the user can read and change any of it.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::ui::squash;

pub fn dir() -> PathBuf {
    let dir = std::env::var_os("MACH9_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("USERPROFILE").unwrap_or_default()).join(".mach9")
        });
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn append(file: &Path, line: &str) -> std::io::Result<()> {
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)?;
    writeln!(file, "{line}")?;
    file.sync_all()
}

// ---------------------------------------------------------------- rules

/// Every `.md` file in the home folder, for the prompt.
pub fn rules() -> String {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "md"))
        .collect();
    files.sort();
    let text: Vec<String> = files
        .iter()
        .filter_map(|f| std::fs::read_to_string(f).ok())
        .collect();
    text.join("\n").chars().take(20_000).collect()
}

pub fn remember(rule: &str) -> std::io::Result<()> {
    append(
        &dir().join("rules.md"),
        &format!(
            "- {}",
            rule.split_whitespace().collect::<Vec<_>>().join(" ")
        ),
    )
}

// ---------------------------------------------------------------- permissions

/// One line of `allowed.txt`: where, what act, on what.
pub fn permission(place: &str, act: &str, name: &str) -> String {
    let tidy = |s: &str| squash(s).replace('|', "/");
    format!("{} | {} | {}", tidy(place), tidy(act), tidy(name))
}

pub fn is_allowed(permission: &str) -> bool {
    std::fs::read_to_string(dir().join("allowed.txt"))
        .is_ok_and(|all| all.lines().any(|line| squash(line) == permission))
}

pub fn allow(permission: &str) {
    let _ = append(&dir().join("allowed.txt"), permission);
}

// ---------------------------------------------------------------- ledger

/// Outcomes of a loop, one line each, written before moving on.
pub struct Ledger(PathBuf);

#[derive(PartialEq, Debug)]
pub enum Past {
    Never,
    Finished,
    /// Started, and then nothing: it may or may not have gone through.
    Uncertain,
}

impl Ledger {
    pub fn beside(list: &Path) -> Self {
        Ledger(list.with_extension("ledger.tsv"))
    }

    pub fn path(&self) -> &Path {
        &self.0
    }

    /// Notes of the latest finished rounds, newest last.
    pub fn notes(&self, most: usize) -> Vec<String> {
        let text = std::fs::read_to_string(&self.0).unwrap_or_default();
        let mut notes: Vec<String> = text
            .lines()
            .filter_map(|line| {
                line.split_once("\tdone\t")?
                    .1
                    .split_once('\t')
                    .map(|(_, n)| n.to_string())
            })
            .collect();
        notes.drain(..notes.len().saturating_sub(most));
        notes
    }

    pub fn past(&self, item: &str) -> Past {
        let text = std::fs::read_to_string(&self.0).unwrap_or_default();
        let last = text.lines().rev().find_map(|line| {
            let mut parts = line.split('\t');
            let (_, status, name) = (parts.next()?, parts.next()?, parts.next()?);
            (name == item).then(|| status.to_string())
        });
        match last.as_deref() {
            Some("done") => Past::Finished,
            None | Some("failed" | "ask" | "stopped") => Past::Never,
            Some(_) => Past::Uncertain,
        }
    }

    pub fn write(&self, status: &str, item: &str, note: &str) -> std::io::Result<()> {
        let when = SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap_or_default()
            .as_secs();
        let note = note.replace(['\t', '\n', '\r'], " ");
        append(&self.0, &format!("{when}\t{status}\t{item}\t{note}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permissions_ignore_case_and_spacing_but_nothing_else() {
        let key = permission("Jobs.AshbyHQ.com", "click", " Submit  Application ");
        assert_eq!(key, "jobs.ashbyhq.com | click | submit application");
        assert_ne!(key, permission("evil.com", "click", "Submit application"));
        // A name cannot forge the separator.
        assert_eq!(permission("a", "click", "b | c"), "a | click | b / c");
    }

    #[test]
    fn a_ledger_never_repeats_what_might_have_gone_through() {
        let list = std::env::temp_dir().join(format!("mach9-ledger-{}.txt", std::process::id()));
        let ledger = Ledger::beside(&list);
        let _ = std::fs::remove_file(ledger.path());
        assert_eq!(ledger.past("one"), Past::Never);
        ledger.write("started", "one", "").unwrap();
        assert_eq!(ledger.past("one"), Past::Uncertain);
        ledger.write("done", "one", "Reference 7\nthanks").unwrap();
        assert_eq!(ledger.past("one"), Past::Finished);
        ledger.write("started", "two", "").unwrap();
        ledger.write("failed", "two", "").unwrap();
        assert_eq!(ledger.past("two"), Past::Never);
        assert_eq!(ledger.past("on"), Past::Never);
        let _ = std::fs::remove_file(ledger.path());
    }
}
