//! How fast to go, from Mach 1 to Mach 9. At Mach 9, full speed, nothing is ever held back. Below that every
//! step takes as many times longer as the user asked for, so that they can follow:
//! twice as long at half speed, which is Mach 4.5.
//! It lives in a file, so it can be changed from anywhere, in the middle of a step.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::home;

pub const FULL: u32 = 100;
const LEAST: u32 = 11;
/// Where `slower` and `faster` stop on their way: every other Mach.
const NOTCHES: [u32; 5] = [LEAST, 33, 56, 78, FULL];

pub fn of_mach(mach: f32) -> u32 {
    ((mach * 100.0 / 9.0).round() as u32).clamp(LEAST, FULL)
}

pub fn mach(percent: u32) -> f32 {
    // To the nearest tenth, so that Mach 4 is not 3.96.
    (percent as f32 * 0.9).round() / 10.0
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Change {
    To(u32),
    Times(f32),
    Faster,
    Slower,
}

impl Change {
    fn from(self, now: u32) -> u32 {
        let to = match self {
            Change::To(percent) => percent,
            Change::Times(times) => (now as f32 * times).round() as u32,
            Change::Faster => NOTCHES.into_iter().find(|n| *n > now).unwrap_or(FULL),
            Change::Slower => {
                let below = NOTCHES.into_iter().rev().find(|n| *n < now);
                below.unwrap_or(LEAST)
            }
        };
        to.clamp(LEAST, FULL)
    }
}

/// The words of an order about speed, if that is all they are. One that says
/// anything else is about the task, however fast something in it may be.
pub fn understood(phrase: &str) -> Option<Change> {
    let phrase = phrase.to_lowercase().replace('%', " percent ");
    let words = phrase.split(|c: char| c.is_whitespace() || ",;:!?-–—\"()".contains(c));
    let words = words.map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()));
    let words: Vec<&str> = words.filter(|w| !w.is_empty()).collect();
    let count = |word: &str| {
        let names = [
            "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
        ];
        let named = names
            .iter()
            .position(|n| *n == word)
            .map(|n| n as f32 + 1.0);
        let number = named.or_else(|| word.parse().ok());
        number.filter(|n| (1.0..=9.0).contains(n))
    };
    let mut at = None;
    let (mut part, mut speed, mut fast, mut way) = (None, false, false, 0);
    let (mut top, mut times, mut too, mut not) = (false, None, false, false);
    let (mut up, mut percent) = (false, false);
    for (i, word) in words.iter().enumerate() {
        if *word == "mach" {
            continue;
        }
        // "Mach nine" may only be our name, so it counts for least.
        if i > 0
            && words[i - 1] == "mach"
            && let Some(mach) = count(word)
        {
            at = Some(of_mach(mach));
            continue;
        }
        match *word {
            "speed" | "pace" | "throttle" => speed = true,
            "fast" | "quick" | "quickly" => fast = true,
            "faster" | "quicker" => way = 1,
            "slow" | "slower" | "slowly" => way = -1,
            "half" => part = Some(50),
            "third" => part = Some(33),
            "quarter" => part = Some(25),
            "quarters" if i > 0 && words[i - 1] == "three" => part = Some(75),
            "three" if words.get(i + 1) == Some(&"quarters") => {}
            "full" | "max" | "maximum" | "top" | "normal" | "usual" | "regular" => top = true,
            "double" | "twice" => times = Some(2.0),
            "too" => too = true,
            "not" | "don't" => not = true,
            "up" => up = true,
            "percent" => percent = true,
            "down" | "please" | "ok" | "okay" | "now" | "go" | "going" | "run" | "at" | "to"
            | "of" | "your" | "the" | "a" | "an" | "it" | "it's" | "that" | "that's" | "this"
            | "is" | "you're" | "you" | "are" | "can" | "could" | "let's" | "set" | "make"
            | "bit" | "little" | "lot" | "much" | "as" | "so" | "back" | "just" | "and"
            | "claude" | "keep" | "drive" | "work" | "again" | "by" | "in" | "with" | "one"
            | "wait" | "hey" => {}
            number => match (number.parse().ok(), count(number)) {
                (Some(n), _) if (10..=100).contains(&n) => part = Some(n),
                (_, Some(mach)) if speed || words.contains(&"speed") => part = Some(of_mach(mach)),
                _ => return None,
            },
        }
    }
    let change = match (part, way) {
        _ if not && (fast || way == 1) => Change::Slower,
        _ if not => return None,
        _ if too && fast => Change::Slower,
        _ if too && way == -1 => Change::Faster,
        _ if too => return None,
        (Some(part), _) if fast => Change::Times(part as f32 / 100.0),
        // A number alone could be an answer to anything.
        (Some(part), way) if speed || percent && way != 0 => Change::To(part),
        (Some(_), _) => return None,
        (None, -1) => times.map_or(Change::Slower, |t| Change::Times(1.0 / t)),
        (None, 1) => times.map_or(Change::Faster, Change::Times),
        _ if times.is_some() && (speed || fast) => Change::Times(times?),
        _ if top && speed || fast => Change::To(FULL),
        _ if up && speed => Change::Faster,
        _ => Change::To(at?),
    };
    Some(change)
}

/// An order about speed at the beginning or the end of what was said, and the
/// rest, which is about something else.
pub fn apart(words: &str) -> (Option<Change>, &str) {
    if let Some(change) = understood(words) {
        return (Some(change), "");
    }
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    for between in [", and ", ". ", ", ", "; ", " and ", " - "] {
        let found = words.match_indices(between);
        cuts.extend(found.map(|(at, _)| (at, at + between.len())));
    }
    cuts.sort_by_key(|(at, to)| (*at, std::cmp::Reverse(*to)));
    for (at, to) in cuts {
        if let Some(change) = understood(&words[to..]) {
            return (Some(change), words[..at].trim());
        }
        if let Some(change) = understood(&words[..at]) {
            return (Some(change), words[to..].trim());
        }
    }
    (None, words)
}

/// What follows `--pace`: `5` for Mach 5, `half`, `30%`.
pub fn named(words: &str) -> Option<u32> {
    let bare = words.trim().parse::<f32>().ok();
    let bare = bare.filter(|n| (1.0..=9.0).contains(n)).map(of_mach);
    bare.or_else(|| match understood(&format!("{words} speed"))? {
        change @ Change::To(_) => Some(change.from(FULL)),
        _ => None,
    })
}

pub fn tell(percent: u32) -> String {
    let mach = mach(percent);
    if mach.fract() == 0.0 {
        format!("Mach {mach:.0}")
    } else {
        format!("Mach {mach:.1}")
    }
}

/// What holds for every run, and what holds right now.
fn usual() -> PathBuf {
    home::dir().join("pace.txt")
}

fn current() -> PathBuf {
    home::dir().join("pace.now")
}

fn read(file: PathBuf) -> Option<u32> {
    let text = std::fs::read_to_string(file).ok()?;
    named(text.trim())
}

/// Half a number must never be read, so it is put in place in one move.
fn write(file: PathBuf, percent: u32) -> std::io::Result<()> {
    std::fs::create_dir_all(home::dir())?;
    let draft = file.with_extension(format!("{}.part", std::process::id()));
    std::fs::write(&draft, format!("{percent}%"))?;
    std::fs::rename(&draft, &file)
}

/// A run begins at the speed it was given, or else at the user's usual one.
pub fn begin(given: Option<u32>) {
    let _ = write(current(), given.or_else(|| read(usual())).unwrap_or(FULL));
}

pub fn now() -> u32 {
    read(current()).or_else(|| read(usual())).unwrap_or(FULL)
}

/// For the run under way.
pub fn change(how: Change) -> u32 {
    let (before, to) = (now(), how.from(now()));
    let _ = write(current(), to);
    crate::trace::event("pace", serde_json::json!({"from": before, "to": to}));
    to
}

/// For the run under way and all later ones.
pub fn settle(how: Change) -> std::io::Result<u32> {
    let to = change(how);
    write(usual(), to).map(|()| to)
}

/// Lets time pass, unless the user stops us or asks for full speed.
pub fn hold(time: Duration) {
    let start = Instant::now();
    let mut looks = 0;
    while let Some(left) = time.checked_sub(start.elapsed()) {
        std::thread::sleep(left.min(Duration::from_millis(15)));
        looks += 1;
        if looks % 6 == 0 && (now() == FULL || crate::desktop::stopped()) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_about_speed_are_understood() {
        for (words, change) in [
            ("Okay, go half of your max speed.", Change::To(50)),
            ("half speed", Change::To(50)),
            ("go at half speed please", Change::To(50)),
            ("half of full speed", Change::To(50)),
            ("three quarters speed", Change::To(75)),
            ("quarter speed", Change::To(25)),
            ("30% speed", Change::To(30)),
            ("set the speed to 30 percent", Change::To(30)),
            ("full speed", Change::To(100)),
            ("back to normal speed", Change::To(100)),
            ("go as fast as you can", Change::To(100)),
            ("slow down", Change::Slower),
            ("Slow down a bit!", Change::Slower),
            ("slower", Change::Slower),
            ("that's too fast", Change::Slower),
            ("not so fast", Change::Slower),
            ("too slow", Change::Faster),
            ("speed up", Change::Faster),
            ("a little faster please", Change::Faster),
            ("mach 4", Change::To(44)),
            ("go to Mach five, please", Change::To(56)),
            ("Mach 4.5.", Change::To(50)),
            ("go mach nine", Change::To(100)),
            ("Mach Nine, slow down", Change::Slower),
            ("Mach Nine, go at half speed", Change::To(50)),
            ("speed 3", Change::To(33)),
            ("twice as fast", Change::Times(2.0)),
            ("half as fast", Change::Times(0.5)),
            ("twice as slow", Change::Times(0.5)),
        ] {
            assert_eq!(understood(words), Some(change), "{words}");
        }
    }

    #[test]
    fn what_is_about_the_task_is_left_alone() {
        for words in [
            "",
            "stop",
            "yes",
            "50",
            "50%",
            "half",
            "set the raise to 50%",
            "use half the text",
            "put 100 as the top salary",
            "the car's max speed is 200",
            "I type 90 words a minute, fast",
            "speed",
            "normal",
            "go back",
            "go up",
            "300% speed",
            "mach 12",
            "mach",
            "5",
            "nine",
            "do not use the fast lane",
            "set it to 40",
            "choose the regular one",
        ] {
            assert_eq!(understood(words), None, "{words}");
        }
    }

    #[test]
    fn the_rest_of_a_sentence_still_counts() {
        assert_eq!(
            apart("use the other phone number, and go at half speed"),
            (Some(Change::To(50)), "use the other phone number")
        );
        assert_eq!(
            apart("Slow down. The pay is 100, not 90"),
            (Some(Change::Slower), "The pay is 100, not 90")
        );
        assert_eq!(apart("half speed"), (Some(Change::To(50)), ""));
        let task = "open calc and add 50, 60 and 70";
        assert_eq!(apart(task), (None, task));
    }

    #[test]
    fn every_change_stays_in_bounds() {
        assert_eq!(Change::Slower.from(100), 78);
        assert_eq!(Change::Slower.from(50), 33);
        assert_eq!(Change::Slower.from(11), 11);
        assert_eq!(Change::Faster.from(100), 100);
        assert_eq!(Change::Faster.from(33), 56);
        assert_eq!(Change::Times(2.0).from(80), 100);
        assert_eq!(Change::To(1).from(50), 11);
        for (words, percent) in [
            ("half", 50),
            ("30%", 30),
            ("full", 100),
            ("5", 56),
            ("9", 100),
            ("50", 50),
            ("100%", 100),
        ] {
            assert_eq!(named(words), Some(percent), "{words}");
        }
        for wrong in ["", "0", "2000", "slower", "banana"] {
            assert_eq!(named(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn every_mach_is_told_as_what_it_is() {
        for n in 1..=9 {
            assert_eq!(tell(of_mach(n as f32)), format!("Mach {n}"));
        }
        assert_eq!(tell(50), "Mach 4.5");
        for percent in LEAST..=FULL {
            assert_eq!(named(&format!("{percent}%")), Some(percent));
        }
    }

    #[test]
    fn nothing_that_is_said_breaks_it() {
        crate::chance::often(4000, |c| {
            let words = c.text(8);
            let (change, rest) = apart(&words);
            assert!(rest.len() <= words.len());
            if let Some(change) = change {
                assert!((LEAST..=FULL).contains(&change.from(50)));
            } else {
                assert_eq!(rest, words);
            }
        });
    }
}
