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

fn append(path: &Path, line: &str) -> std::io::Result<()> {
    // A crash can leave half a line, which must not swallow the next one.
    let torn = std::fs::read(path).is_ok_and(|all| all.last().is_some_and(|b| *b != b'\n'));
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let line = format!("{}{line}\n", if torn { "\n" } else { "" });
    file.write_all(line.as_bytes())?;
    file.sync_all()
}

/// Text as people save it: `>` in an old PowerShell writes UTF-16, and Notepad
/// may put a mark in front.
pub fn read_text(path: &Path) -> std::io::Result<String> {
    Ok(decode(&std::fs::read(path)?))
}

fn decode(bytes: &[u8]) -> String {
    let wide = |of: fn([u8; 2]) -> u16| {
        let units = bytes[2..].as_chunks::<2>().0.iter().map(|p| of(*p));
        String::from_utf16_lossy(&units.collect::<Vec<u16>>())
    };
    match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into(),
        _ => String::from_utf8_lossy(bytes).into(),
    }
}

/// Folders of runs that ended without a chance to tidy up.
pub fn sweep(temp: &Path) {
    for entry in std::fs::read_dir(temp).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let mut parts = name.split('-');
        let (Some("mach9"), Some(id), Some(_), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if id.parse().is_ok_and(|id| !crate::desktop::is_running(id)) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

// ---------------------------------------------------------------- rules

/// How many characters of the user's own files go with every task.
pub const MOST_RULES: usize = 20_000;

/// Every `.md` file in the home folder.
pub fn rule_files() -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir())
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "md"))
        .collect();
    files.sort();
    files
}

/// What is in them, for the prompt.
pub fn rules() -> String {
    let files = rule_files();
    let text: Vec<String> = files.iter().filter_map(|f| read_text(f).ok()).collect();
    text.join("\n").chars().take(MOST_RULES).collect()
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
    read_text(&dir().join("allowed.txt"))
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
    // In one move: half a path would lead astray.
    let (file, part) = (path_file(place), path_file(&format!("{place}.part")));
    if std::fs::write(&part, steps).is_ok() {
        let _ = std::fs::rename(part, file);
    }
}

/// `browser.txt`: a program and its arguments, one per line, to open pages with
/// instead of the usual browser. `{}` stands for the address.
pub fn browser() -> Option<Vec<String>> {
    let text = read_text(&dir().join("browser.txt")).ok()?;
    let lines: Vec<String> = text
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

/// What an item is known by. An address can be followed by ` | ` and notes for that
/// item, and changing those must not make it a new one.
pub fn known_as(item: &str) -> &str {
    let web = item.starts_with("https://") || item.starts_with("http://");
    match item.split_once(" | ") {
        Some((address, _)) if web => address.trim(),
        _ => item,
    }
}

/// An item as the ledger has it: tabs are what it divides its lines with.
fn in_a_line(item: &str) -> String {
    item.replace(['\t', '\n', '\r'], " ")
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
        // A ledger that cannot be read is no reason to do it all again.
        let text = match read_text(&self.0) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Past::Never,
            Err(_) => return Past::Uncertain,
        };
        let item = in_a_line(known_as(item));
        let last = text.lines().rev().find_map(|line| {
            let mut parts = line.split('\t');
            let (_, status, name) = (parts.next()?, parts.next()?, parts.next()?);
            (known_as(name) == item).then(|| status.to_string())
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
        let (item, note) = (in_a_line(known_as(item)), in_a_line(note));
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

    fn ledger(name: &str) -> Ledger {
        let list = std::env::temp_dir().join(format!("mach9test-{name}-{}", std::process::id()));
        let ledger = Ledger::beside(&list);
        let _ = std::fs::remove_file(ledger.path());
        ledger
    }

    #[test]
    fn an_item_with_tabs_in_it_is_not_done_twice() {
        let ledger = ledger("tabs");
        let item = "https://a.test/1\tAda\tEngineer";
        ledger.write("done", item, "thanks").unwrap();
        assert_eq!(ledger.past(item), Past::Finished);
        assert_eq!(ledger.past("https://a.test/1"), Past::Never);
        let _ = std::fs::remove_file(ledger.path());
    }

    #[test]
    fn notes_do_not_make_an_item_a_new_one() {
        let ledger = ledger("notes");
        let address = "https://a.test/jobs/1";
        ledger
            .write("done", &format!("{address} | resume: D:\\a.pdf"), "thanks")
            .unwrap();
        for item in [
            address.to_string(),
            format!("{address} | resume: D:\\b.pdf"),
        ] {
            assert_eq!(ledger.past(&item), Past::Finished, "{item}");
        }
        assert_eq!(ledger.past("https://a.test/jobs/12"), Past::Never);
        // Only an address has notes. Elsewhere a bar may be all that sets two apart.
        assert_eq!(known_as("Ada | Engineer"), "Ada | Engineer");
        assert_eq!(known_as("https://a.test/?a=1|2"), "https://a.test/?a=1|2");
        let _ = std::fs::remove_file(ledger.path());
    }

    #[test]
    fn a_line_cut_short_by_a_crash_does_not_swallow_the_next() {
        let ledger = ledger("torn");
        ledger.write("done", "one", "").unwrap();
        let whole = std::fs::read(ledger.path()).unwrap();
        // Wherever it was cut, the next line is still read.
        for cut in 0..whole.len() {
            std::fs::write(ledger.path(), &whole[..cut]).unwrap();
            ledger.write("done", "two", "").unwrap();
            assert_eq!(ledger.past("two"), Past::Finished, "cut at {cut}");
        }
        let _ = std::fs::remove_file(ledger.path());
    }

    #[test]
    fn a_ledger_that_cannot_be_read_starts_nothing() {
        let ledger = ledger("folder");
        std::fs::create_dir_all(ledger.path()).unwrap();
        assert_eq!(ledger.past("one"), Past::Uncertain);
        let _ = std::fs::remove_dir(ledger.path());
    }

    #[test]
    fn lists_are_read_however_they_were_saved() {
        let text = "Zoë\nb";
        let little: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let big: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        assert_eq!(decode(&[&[0xff, 0xfe][..], &little].concat()), text);
        assert_eq!(decode(&[&[0xfe, 0xff][..], &big].concat()), text);
        assert_eq!(
            decode(&[&[0xef, 0xbb, 0xbf][..], text.as_bytes()].concat()),
            text
        );
        assert_eq!(decode(text.as_bytes()), text);
        assert_eq!(decode(&[0xff, 0xfe, 0x41]), "");
        assert_eq!(decode(b"caf\xe9"), "caf\u{fffd}");
        assert_eq!(decode(b""), "");
    }

    #[test]
    fn only_folders_of_runs_that_are_over_are_swept() {
        let temp = std::env::temp_dir().join(format!("mach9test-sweep-{}", std::process::id()));
        let mut brief = std::process::Command::new("cmd")
            .args(["/c", "exit"])
            .spawn()
            .unwrap();
        let gone = brief.id();
        brief.wait().unwrap();
        let ours = std::process::id();
        let names = [
            format!("mach9-{gone}-0"),
            format!("mach9-{ours}-0"),
            "mach9-home-1".into(),
            "mach9-notes".into(),
            format!("other-{gone}-0"),
        ];
        for name in &names {
            std::fs::create_dir_all(temp.join(name)).unwrap();
        }
        sweep(&temp);
        let left: Vec<bool> = names.iter().map(|n| temp.join(n).exists()).collect();
        assert_eq!(left, [false, true, true, true, true]);
        let _ = std::fs::remove_dir_all(temp);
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
