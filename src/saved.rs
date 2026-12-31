//! Answers that need no thought. `~/.mach9/answers.txt` has one on each line:
//!
//! ```text
//! Email | Email address = ada@example.test
//! *authorized to work*in the United States* = Yes
//! ```
//!
//! On the left is what a form calls it, word for word but for case and stars. `*`
//! stands for anything. In a list they go in without the model typing them; it is
//! told beforehand which goes where, and has the last word.

use std::path::Path;

use serde_json::Value;

use crate::home;
use crate::ui::{Named, Ui, squash};

#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    /// What it may be called, as compared.
    pub names: Vec<String>,
    pub value: String,
}

/// Other names for the same plain thing. Nothing that speaks for the user is here:
/// what a declaration means depends on every word of it.
const SAME: &[&[&str]] = &[
    &["first name", "legal first name", "given name"],
    &["last name", "legal last name", "family name", "surname"],
    &[
        "full name",
        "legal name",
        "full legal name",
        "your name",
        "name",
    ],
    &["email", "email address", "e-mail", "your email"],
    &["phone", "phone number", "mobile phone", "mobile number"],
    &[
        "linkedin",
        "linkedin url",
        "linkedin profile",
        "linkedin profile url",
        "linkedin link",
    ],
    &[
        "resume",
        "resume/cv",
        "cv",
        "resume / cv",
        "cv/resume",
        "resume or cv",
        "upload resume",
    ],
    &["cover letter", "upload cover letter"],
];

/// A name as it is compared: without the marks around it.
pub fn plain(name: &str) -> String {
    let name = squash(name);
    let bare = |s: &str| {
        s.trim_end_matches(['?', '*', '✱', ':', ' ', '.', '…'])
            .to_string()
    };
    // A drop-down may say what it shows as part of its name.
    let ends = [
        " (required)",
        " select one",
        " select an option",
        " choose one",
        " select",
    ];
    let mut name = bare(&name);
    while let Some(short) = ends.iter().find_map(|end| name.strip_suffix(end)) {
        name = bare(short);
    }
    name
}

fn names_of(left: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for name in left.split(" | ") {
        let wild = name.contains('*');
        let name = if wild { squash(name) } else { plain(name) };
        // So short a pattern would fit half the form.
        let said = name.chars().filter(|c| c.is_alphanumeric()).count();
        if said == 0 || wild && said < 8 {
            continue;
        }
        let same = SAME.iter().find(|s| s.contains(&name.as_str()));
        names.push(name);
        names.extend(
            same.into_iter()
                .flat_map(|s| s.iter().map(|n| n.to_string())),
        );
    }
    let mut seen = std::collections::HashSet::new();
    names.retain(|n| seen.insert(n.clone()));
    names
}

pub fn read(text: &str) -> Vec<Answer> {
    let lines = text.lines().map(str::trim);
    let lines = lines.filter(|l| !l.is_empty() && !l.starts_with('#'));
    let answers = lines.filter_map(|line| {
        let (left, value) = line.split_once(" = ")?;
        let (names, value) = (names_of(left), value.trim().to_string());
        let secret = |n: &String| n.contains("password") || n.contains("passcode");
        (!names.is_empty() && !value.is_empty() && !names.iter().any(secret))
            .then_some(Answer { names, value })
    });
    answers.collect()
}

/// The files that the line of an item names, which go before the usual ones.
pub fn of_item(item: &str) -> Vec<Answer> {
    let Some((_, notes)) = item.split_once(" | ") else {
        return Vec::new();
    };
    let pieces = notes.split([';', '|']).filter_map(|p| p.split_once(':'));
    let files = pieces.filter_map(|(name, value)| {
        let (name, value) = (plain(name), value.trim());
        let known = matches!(name.as_str(), "resume" | "cv" | "cover letter");
        (known && Path::new(value).is_absolute()).then(|| Answer {
            names: names_of(&name),
            value: value.to_string(),
        })
    });
    files.collect()
}

/// All there are for an item, the more particular first.
pub fn all(item: &str) -> Vec<Answer> {
    let mut all = of_item(item);
    let usual = home::read_text(&home::dir().join("answers.txt")).unwrap_or_default();
    for answer in read(&usual) {
        // One that the line has given is settled.
        let given = all
            .iter()
            .any(|a| a.names.iter().any(|n| answer.names.contains(n)));
        if !given || !Path::new(&answer.value).is_absolute() {
            all.push(answer);
        }
    }
    all
}

fn fits(pattern: &str, name: &str) -> bool {
    let mut pieces = pattern.split('*');
    let first = pieces.next().unwrap_or("");
    let Some(mut rest) = name.strip_prefix(first) else {
        return false;
    };
    let mut pieces: Vec<&str> = pieces.collect();
    let Some(last) = pieces.pop() else {
        return rest.is_empty();
    };
    for piece in pieces {
        let Some(at) = rest.find(piece) else {
            return false;
        };
        rest = &rest[at + piece.len()..];
    }
    rest.ends_with(last)
}

impl Answer {
    /// Whether this is the answer to what goes by that name.
    pub fn is_for(&self, name: &str) -> bool {
        let name = plain(name);
        self.names.iter().any(|n| {
            if n.contains('*') {
                fits(n, &name) || fits(n, &format!("{name}?"))
            } else {
                *n == name
            }
        })
    }

    pub fn as_value(&self) -> Value {
        Value::String(self.value.clone())
    }
}

/// Where a saved answer belongs on the page as it was last read.
#[derive(Clone)]
pub struct Place {
    /// What the page calls it.
    pub name: String,
    pub id: u32,
    /// It is the first of the buttons or choices under a question.
    pub question: bool,
    pub answer: Answer,
}

/// Only what is certain: an answer that fits two things, or a thing with two
/// answers, is left to the model. So is a page that asks for a password.
pub fn places(ui: &Ui, answers: &[Answer]) -> Vec<Place> {
    if answers.is_empty() || ui.controls.values().any(|c| c.password) {
        return Vec::new();
    }
    let asked = ui.asked_names();
    let mut places: Vec<Place> = Vec::new();
    let mut disputed = Vec::new();
    for answer in answers {
        let file = Path::new(&answer.value).is_absolute();
        let plainly = answer.names.iter().filter(|n| !n.contains('*'));
        let fitting = asked.iter().filter(|n| answer.is_for(n));
        let mut found: Vec<(String, u32, bool)> = Vec::new();
        let mut certain = true;
        for name in plainly.chain(fitting) {
            let one = match ui.named(name) {
                // "Website" may be a box to tick, for where one heard of the job.
                Named::Control(id)
                    if ui.controls[&id].kind == "checkbox"
                        && !matches!(
                            plain(&answer.value).as_str(),
                            "yes" | "no" | "true" | "false"
                        ) =>
                {
                    continue;
                }
                Named::Control(id) if ui.takes(id, file) => {
                    (ui.controls[&id].name.clone(), id, false)
                }
                Named::Question(ids) if file => {
                    // "Resume", and under it: attach, from elsewhere, or by hand.
                    let mut takers = ids.iter().filter(|id| ui.takes(**id, true));
                    match (takers.next(), takers.next()) {
                        (Some(id), None) => (name.clone(), *id, false),
                        _ => continue,
                    }
                }
                Named::Question(ids) => (name.clone(), ids[0], true),
                Named::Several => {
                    certain = false;
                    break;
                }
                Named::Control(_) | Named::Nothing => continue,
            };
            if !found.iter().any(|f| f.1 == one.1) {
                found.push(one);
            }
        }
        let [(name, id, question)] = &found[..] else {
            continue;
        };
        if !certain {
            continue;
        }
        if let Some(other) = places.iter().find(|p| p.id == *id) {
            if other.answer.value != answer.value {
                disputed.push(*id);
            }
            continue;
        }
        places.push(Place {
            name: name.clone(),
            id: *id,
            question: *question,
            answer: answer.clone(),
        });
    }
    places.retain(|p| !disputed.contains(&p.id));
    places.sort_by_key(|p| ui.place_of(p.id));
    places
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_go_by_the_whole_name() {
        let all = read(
            "# mine\nFirst Name = Ada\nEmail = a@b.test\nResume = D:\\a.pdf\n\
             *authorized to work*in the United States* = Yes\nnothing here\n* = all\n\
             City | Current city = Austin = Texas\nPassword = x\n",
        );
        let of = |name: &str| {
            let mut found = all
                .iter()
                .filter(|a| a.is_for(name))
                .map(|a| a.value.as_str());
            (found.next(), found.next())
        };
        assert_eq!(of("First Name*"), (Some("Ada"), None));
        assert_eq!(of("Legal first name"), (Some("Ada"), None));
        assert_eq!(of("Email address ✱"), (Some("a@b.test"), None));
        assert_eq!(
            of("Current city* Select One"),
            (Some("Austin = Texas"), None)
        );
        assert_eq!(
            of("Current city (required) Select...").0,
            Some("Austin = Texas")
        );
        assert_eq!(of("RESUME/CV"), (Some("D:\\a.pdf"), None));
        assert_eq!(of("Current City"), (Some("Austin = Texas"), None));
        let us = "Are you legally authorized to work in the United States?";
        assert_eq!(of(us), (Some("Yes"), None));
        assert_eq!(
            of("Are you authorized to work lawfully in the United States for us?").0,
            Some("Yes")
        );
        for other in [
            "Are you authorized to work in Canada?",
            "First Name of your referee",
            "Emails about openings",
            "Email me about other openings",
            "Name of your school",
            "Password",
            "",
        ] {
            assert_eq!(of(other), (None, None), "{other}");
        }
    }

    #[test]
    fn what_the_line_names_goes_first() {
        let item = "https://a.test/1 | resume: D:\\x\\Tools.pdf; Why us: Because; cover letter: D:\\x\\L.pdf; sponsorship: No";
        let all = of_item(item);
        assert_eq!(all.len(), 2, "{all:?}");
        assert!(all[0].is_for("Resume/CV*") && all[0].value == "D:\\x\\Tools.pdf");
        assert!(all[1].is_for("Cover Letter") && all[1].value == "D:\\x\\L.pdf");
        assert!(of_item("https://a.test/1").is_empty());
    }

    #[test]
    fn a_star_stands_for_anything_and_nothing() {
        assert!(fits("a*c", "abc") && fits("a*c", "ac") && fits("*b*", "abc"));
        assert!(!fits("a*c", "abcd") && !fits("b*", "abc") && !fits("a*b*b", "ab"));
    }
}
