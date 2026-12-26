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

/// A word nobody else can know: the standard library seeds its hash tables
/// from the system's random numbers.
pub fn unguessable() -> String {
    use std::hash::{BuildHasher, Hasher, RandomState};
    let word = || RandomState::new().build_hasher().finish();
    format!("screen-{:016x}", word())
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

// ---------------------------------------------------------------- paths

/// Where the way through one site is kept. Names of steps only: never answers.
fn path_file(place: &str) -> PathBuf {
    let safe = |c: char| c.is_ascii_alphanumeric() || c == '.' || c == '-';
    let name: String = place
        .chars()
        .map(|c| if safe(c) { c } else { '_' })
        .collect();
    let dir = dir().join("paths");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("{name}.txt"))
}

pub fn path(place: &str) -> Option<String> {
    let text = std::fs::read_to_string(path_file(place)).ok()?;
    let text = text.trim().to_string();
    (!text.is_empty() && text.len() < 8000).then_some(text)
}

pub fn keep_path(place: &str, steps: &str) {
    let _ = std::fs::write(path_file(place), steps);
}

/// `browser.txt`: a program and its arguments, one per line, to open pages with
/// instead of the usual browser. `{}` stands for the address.
pub fn browser() -> Option<Vec<String>> {
    let text = std::fs::read_to_string(dir().join("browser.txt")).ok()?;
    let lines: Vec<String> = text
        .trim_start_matches('\u{feff}')
        .lines()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();
    (!lines.is_empty()).then_some(lines)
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

    /// For a repeated task. Each task has its own, or one would be told that
    /// another's work is already finished.
    pub fn of_task(task: &str) -> Self {
        // FNV-1a: the same in every version of this program.
        let mix = |h: u64, b: u8| (h ^ b as u64).wrapping_mul(0x100_0000_01b3);
        let hash = squash(task).bytes().fold(0xcbf2_9ce4_8422_2325, mix);
        Ledger(dir().join(format!("repeat-{hash:016x}.ledger.tsv")))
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
    fn each_repeated_task_has_its_own_ledger() {
        let of = |task| Ledger::of_task(task).path().to_path_buf();
        assert_eq!(of("Do the next job"), of("do the  next job"));
        assert_ne!(of("Do the next job"), of("Do the next sum"));
        // Names from a web address cannot climb out of the folder.
        let file = path_file("..\\..\\x:80/evil");
        assert_eq!(file.file_name().unwrap(), ".._.._x_80_evil.txt");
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
