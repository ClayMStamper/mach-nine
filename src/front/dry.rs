//! A look at everything a run would go by, without doing any of it.

use super::rounds::items_of;
use super::*;
use crate::home::{Ledger, Past};

/// Files that are likely to be handed over somewhere.
const HANDED: &[&str] = &[
    ".pdf", ".docx", ".doc", ".rtf", ".odt", ".txt", ".png", ".jpg", ".jpeg", ".zip",
];

/// Says what a run would do, and what is wrong with it on lines that start with `!`.
/// Returns the exit code: 1 if anything is.
pub fn run(options: &Options) -> i32 {
    println!("Dry run: nothing is opened and nothing is touched.");
    let mut wrong = Vec::new();
    let mut texts = vec![("the task".to_string(), options.task.clone())];

    let claude = std::env::var_os("MACH9_CLAUDE").unwrap_or_else(|| "claude".into());
    let found = Command::new(claude)
        .arg("--version")
        .stdin(Stdio::null())
        .output();
    match found {
        Ok(out) if out.status.success() => {
            let version = String::from_utf8_lossy(&out.stdout).trim().to_string();
            println!("Claude CLI: {version} · {}", options.mind.tell());
        }
        _ => wrong.push("the Claude CLI does not start: install it, or set MACH9_CLAUDE".into()),
    }
    if !get_the_wheel() {
        wrong.push("another Mach Nine is open; only one can run at a time".into());
    }

    if let Some(file) = &options.each {
        match items_of(file) {
            Err(error) => wrong.push(error),
            Ok((items, twice)) => {
                let ledger = Ledger::beside(file);
                println!(
                    "\nList: {} · ledger: {}",
                    file.display(),
                    ledger.path().display()
                );
                let mut left = 0;
                for item in &items {
                    let past = match ledger.past(item) {
                        Past::Never => "to do",
                        Past::Finished => "done",
                        Past::Uncertain => "uncertain",
                    };
                    println!("  {past:<10} {item}");
                    match past {
                        "to do" => {
                            left += 1;
                            texts.push((home::known_as(item).into(), item.clone()));
                        }
                        "uncertain" => wrong.push(format!(
                            "{} may have gone through before: the user must check. It is left out",
                            home::known_as(item)
                        )),
                        _ => {}
                    }
                    if item.contains("http") && page_of(item).is_none() {
                        wrong.push(format!(
                            "{item:?} is not read as an address: notes go after \" | \""
                        ));
                    }
                }
                println!("  {left} to do");
                if left == 0 {
                    wrong.push("there is nothing to do".into());
                }
                wrong.extend(
                    twice
                        .iter()
                        .map(|t| format!("{t} is in the list twice; only the first is done")),
                );
            }
        }
    } else if options.task.is_empty() {
        wrong.push("there is no task".into());
    }

    println!(
        "\nWhat it is told about the user, from {}:",
        home::dir().display()
    );
    let mut size = 0;
    for file in home::rule_files() {
        let text = home::read_text(&file).unwrap_or_default();
        let name = file
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        println!("  {name}, {} characters", text.chars().count());
        size += text.chars().count() + 1;
        texts.push((name, text));
    }
    if size == 0 {
        println!("  nothing");
    }
    if size == 0 && options.each.is_some() {
        wrong.push("nothing about the user is kept, so it can only ask. See `mach9 guide`".into());
    }
    if size > home::MOST_RULES + 1 {
        wrong.push(format!(
            "those files hold {size} characters, and what comes after {} is not read",
            home::MOST_RULES
        ));
    }

    // Names only: what they stand for may be private.
    let answers = home::read_text(&home::dir().join("answers.txt")).unwrap_or_default();
    let saved = crate::saved::read(&answers);
    if options.each.is_some() {
        let names: Vec<&str> = saved.iter().map(|a| a.names[0].as_str()).collect();
        let names = if names.is_empty() {
            "none".into()
        } else {
            names.join(", ")
        };
        println!("\nSaved answers it puts in without Claude, from answers.txt: {names}");
        match options.limit {
            0 => println!("There is no limit to what one item may cost."),
            most => println!("An item is set aside for you after {most} tokens."),
        }
    }
    let lines = answers.lines().map(str::trim);
    let lines = lines
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .count();
    if saved.len() < lines {
        wrong.push(format!(
            "{} of the lines in answers.txt are not of the form `name = answer`, or ask for a password",
            lines - saved.len()
        ));
    }
    texts.push(("answers.txt".into(), answers));

    for (place, text) in &texts {
        let there = |path: &str| Path::new(path).is_file();
        for path in files_in(text, there).iter().filter(|p| !there(p)) {
            wrong.push(format!("{place} names a file that is not there: {path}"));
        }
    }

    let allowed = home::read_text(&home::dir().join("allowed.txt")).unwrap_or_default();
    let allowed: Vec<&str> = allowed.lines().filter(|l| !l.trim().is_empty()).collect();
    if allowed.is_empty() {
        println!("\nIt asks the user before anything final.");
    } else {
        println!("\nThe user has allowed these for good, so it does not ask before:");
        allowed.iter().for_each(|line| println!("  {line}"));
    }

    println!();
    if wrong.is_empty() {
        println!("Nothing is wrong. Without --dry-run, this starts at once.");
    }
    wrong.iter().for_each(|w| println!("! {w}"));
    i32::from(!wrong.is_empty())
}

/// Full paths of files in a text, spaces in their names included. Where one ends is
/// a guess (`Letter.docx (1).pdf`), so the first that is there is taken, if any is.
fn files_in(text: &str, there: impl Fn(&str) -> bool) -> Vec<String> {
    let mut found = Vec::new();
    for line in text.lines() {
        let mut rest = line;
        while let Some(colon) = rest.find([':']) {
            let drive = rest[..colon].chars().next_back();
            let before = rest[..colon].chars().rev().nth(1);
            let after = &rest[colon + 1..];
            let is_path = drive.is_some_and(|c| c.is_ascii_alphabetic())
                && !before.is_some_and(char::is_alphanumeric)
                && after.starts_with(['\\', '/']);
            rest = after;
            if !is_path {
                continue;
            }
            let lower = after.to_ascii_lowercase();
            let mut ends: Vec<usize> = HANDED
                .iter()
                .flat_map(|ext| lower.match_indices(ext).map(|(at, e)| at + e.len()))
                .filter(|end| {
                    let mut next = after[*end..].chars();
                    let joined = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
                    match next.next() {
                        Some('.') => !joined(next.next()),
                        c => !joined(c),
                    }
                })
                .collect();
            ends.sort();
            let drive = drive.unwrap_or('?');
            let path = |end: usize| format!("{drive}:{}", &after[..end]);
            let end = ends.iter().find(|e| there(&path(**e))).or(ends.first());
            if let Some(&end) = end {
                found.push(path(end));
                rest = &after[end..];
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_found_in_plain_sentences() {
        for (text, files) in [
            (
                r"Resume: D:\my files\Ada (3).pdf, and so on.",
                vec![r"D:\my files\Ada (3).pdf"],
            ),
            (
                r"https://a.test/x.pdf | resume: C:\a.PDF; cover letter: D:/b c/d.docx",
                vec![r"C:\a.PDF", "D:/b c/d.docx"],
            ),
            (r#""D:\v1.docx.pdf""#, vec![r"D:\v1.docx.pdf"]),
            (r"D:\v1.docx (1).pdf", vec![r"D:\v1.docx (1).pdf"]),
            ("Hours: 9:00. Folder D:\\me\\ has it all. Zoë: é", vec![]),
            ("", vec![]),
        ] {
            let there = |path: &str| path == r"D:\v1.docx (1).pdf";
            assert_eq!(files_in(text, there), files, "{text}");
        }
        crate::chance::often(2000, |c| {
            let text = format!("{}D:\\{}.pdf{}", c.text(3), c.text(4), c.text(3));
            files_in(&text, |_| false);
        });
    }
}
