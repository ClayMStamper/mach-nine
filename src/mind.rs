//! Which model does the thinking, and how hard it tries. Picked in the app, kept in
//! a file for its next start, and changed in a running session without losing what
//! was said there.

use crate::home;

/// What can be picked, best first, by the names people know them by.
pub const MODELS: [(&str, &str); 4] = [
    ("claude-fable-5-2", "Fable 5.2"),
    ("claude-opus-5-6", "Opus 5.6"),
    ("claude-sonnet-5-6", "Sonnet 5.6"),
    ("claude-haiku-5-5", "Haiku 5.5"),
];
pub const EFFORTS: [(&str, &str); 5] = [
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
    ("xhigh", "Extra high"),
    ("max", "Max"),
];
pub const FAST: &str = "claude-haiku-5-5";

/// A model and how hard it tries, and who takes over when that gets stuck.
///
/// Measured on practice forms (`tools/minds`): one small model for each job, with a
/// fresh start, beats a large one that hands jobs to small ones. The hand-over costs
/// more than it saves, and things go wrong in it. So there is one mind at a time, and
/// a stronger one only where there is trouble.
#[derive(Clone, PartialEq, Debug)]
pub struct Mind {
    pub model: String,
    pub effort: String,
    /// The model and effort to go on with after `TROUBLE` failed calls in a task.
    pub stuck: Option<(String, String)>,
}

/// Failed calls in one task before the stronger mind takes over. One is normal: a page
/// was slow, or a name was not quite right.
pub const TROUBLE: u32 = 2;

/// Profiles that are always there. More can be written in `~/.mach9/profiles.txt`.
const PROFILES: [(&str, &str); 3] = [
    ("Thrifty", "haiku low > sonnet low"),
    ("Balanced", "sonnet low > sonnet high"),
    ("Careful", "sonnet high > opus high"),
];
const PROFILES_FILE: &str = "\
# Profiles of your own, one on each line: a name, a model and an effort, and after >
# who takes over when that gets stuck. The part after > can be left out.
# Models: haiku, sonnet, opus, fable, or a full id. Efforts: low, medium, high, xhigh, max.
# How each has done so far, by kind of task: mach9 minds
#
# Applications: haiku medium > sonnet medium
";

impl Default for Mind {
    fn default() -> Self {
        Mind {
            model: "claude-sonnet-5-6".into(),
            effort: "low".into(),
            stuck: None,
        }
    }
}

pub fn is_effort(word: &str) -> bool {
    EFFORTS.iter().any(|(id, _)| *id == word)
}

/// `haiku` for `claude-haiku-5-5`. Anything else is taken as it is.
fn full_id(word: &str) -> String {
    let short = |id: &str| id.split('-').nth(1) == Some(&word.to_lowercase());
    let known = MODELS.iter().find(|(id, _)| short(id));
    known.map_or(word, |(id, _)| id).to_string()
}

fn pair(words: &str) -> Option<(String, String)> {
    let mut words = words.split_whitespace();
    let (model, effort) = (words.next()?, words.next()?);
    let fits = is_effort(effort) && !model.starts_with('-') && words.next().is_none();
    fits.then(|| (full_id(model), effort.to_string()))
}

fn name_of(list: &[(&str, &str)], id: &str) -> String {
    let known = list.iter().find(|(known, _)| *known == id);
    known.map_or(id, |(_, name)| name).to_string()
}

/// "Sonnet 5.6 · Low"
pub fn in_words((model, effort): &(String, String)) -> String {
    format!(
        "{} · {}",
        name_of(&MODELS, model),
        name_of(&EFFORTS, effort)
    )
}

/// All profiles: the user's own count for more than ours of the same name.
pub fn profiles() -> Vec<(String, Mind)> {
    let own = home::read_text(&home::dir().join("profiles.txt")).unwrap_or_default();
    profiles_in(&own)
}

fn profiles_in(own: &str) -> Vec<(String, Mind)> {
    let lines = own.lines().map(str::trim).filter(|l| !l.starts_with('#'));
    let own = lines.filter_map(|l| l.split_once(':'));
    let mut all: Vec<(String, Mind)> = Vec::new();
    for (name, words) in PROFILES.into_iter().chain(own) {
        let Some(mind) = Mind::read(words) else {
            continue;
        };
        let name = name.trim().to_string();
        match all.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(&name)) {
            Some(there) => there.1 = mind,
            None if name.is_empty() => {}
            None => all.push((name, mind)),
        }
    }
    all
}

/// The file with the user's own, made with a few words on how if there is none.
pub fn profiles_file() -> std::io::Result<std::path::PathBuf> {
    let path = home::dir().join("profiles.txt");
    if !path.exists() {
        std::fs::write(&path, PROFILES_FILE)?;
    }
    Ok(path)
}

impl Mind {
    /// From a model and an effort, and after `>` those for when it is stuck.
    pub fn read(words: &str) -> Option<Self> {
        let (first, then) = match words.split_once('>') {
            Some((first, then)) => (first, Some(pair(then)?)),
            None => (words, None),
        };
        let (model, effort) = pair(first)?;
        Some(Mind {
            model,
            effort,
            stuck: then,
        })
    }

    pub fn written(&self) -> String {
        let then = self.stuck.as_ref();
        let then = then.map_or(String::new(), |(m, e)| format!(" > {m} {e}"));
        format!("{} {}{then}", self.model, self.effort)
    }

    pub fn named(name: &str) -> Option<Self> {
        let mut all = profiles().into_iter();
        all.find(|(n, _)| n.eq_ignore_ascii_case(name.trim()))
            .map(|(_, mind)| mind)
    }

    /// What was picked last time, unless the app was started with something else.
    pub fn for_app(args: &[String]) -> Self {
        let kept = std::fs::read_to_string(home::dir().join("mind.txt")).ok();
        let kept = kept.and_then(|text| Mind::read(&text));
        kept.unwrap_or_default().with(args)
    }

    fn with(mut self, args: &[String]) -> Self {
        for (n, arg) in args.iter().enumerate() {
            match (arg.as_str(), args.get(n + 1)) {
                ("--fast", _) => self.model = FAST.into(),
                ("--model", Some(model)) => self.model = model.clone(),
                ("--effort", Some(effort)) if is_effort(effort) => self.effort = effort.clone(),
                ("--profile", Some(name)) => self = Mind::named(name).unwrap_or(self),
                _ => {}
            }
        }
        self
    }

    pub fn keep(&self) -> std::io::Result<()> {
        std::fs::write(home::dir().join("mind.txt"), self.written())
    }

    pub fn first(&self) -> (String, String) {
        (self.model.clone(), self.effort.clone())
    }

    /// The name of the profile that this is, if it is one.
    pub fn profile(&self) -> Option<String> {
        let mut all = profiles().into_iter();
        all.find(|(_, mind)| mind == self).map(|(name, _)| name)
    }

    pub fn tell(&self) -> String {
        self.profile().unwrap_or_else(|| in_words(&self.first()))
    }
}

/// How each profile has done, by kind of task, from `runs.tsv`.
pub fn report() -> String {
    let runs = home::read_text(&home::dir().join("runs.tsv")).unwrap_or_default();
    let known = profiles();
    let name = |written: &str| {
        let mind = Mind::read(written);
        let of = |mind: &Mind| known.iter().find(|(_, m)| m == mind).map(|p| p.0.clone());
        mind.map_or(written.to_string(), |mind| {
            of(&mind).unwrap_or_else(|| in_words(&mind.first()))
        })
    };
    table(&runs, name)
}

fn table(runs: &str, name: impl Fn(&str) -> String) -> String {
    #[derive(Default)]
    struct Sum {
        runs: usize,
        done: usize,
        failed: usize,
        trouble: u64,
        stepped_up: usize,
        seconds: Vec<f64>,
        turns: f64,
        read: f64,
        new: f64,
    }
    let mut sums: std::collections::BTreeMap<(String, String), Sum> = Default::default();
    for line in runs.lines() {
        let c: Vec<&str> = line.split('\t').collect();
        // Runs from before profiles do not say what they were for.
        let [
            _,
            _,
            seconds,
            turns,
            read,
            _,
            mind,
            kind,
            ended,
            trouble,
            up,
            new,
        ] = c[..]
        else {
            continue;
        };
        let number = |text: &str| text.parse::<f64>().unwrap_or(0.0);
        let sum = sums.entry((kind.to_string(), name(mind))).or_default();
        sum.runs += 1;
        // Asking, and answering in words, are good ends too.
        sum.done += usize::from(!matches!(ended, "failed" | "stopped"));
        sum.failed += usize::from(ended == "failed");
        sum.trouble += number(trouble) as u64;
        sum.stepped_up += usize::from(up == "1");
        sum.seconds.push(number(seconds));
        sum.turns += number(turns);
        sum.read += number(read);
        sum.new += number(new);
    }
    if sums.is_empty() {
        return "Nothing to compare yet: run something first.".into();
    }
    let mut out = format!(
        "{:<14}{:<22}{:>5}{:>6}{:>8}{:>10}{:>10}{:>9}{:>7}{:>12}{:>10}\n",
        "kind",
        "profile",
        "runs",
        "well",
        "failed",
        "misfires",
        "stepped up",
        "seconds",
        "turns",
        "tokens read",
        "new"
    );
    for ((kind, name), mut sum) in sums {
        sum.seconds.sort_by(f64::total_cmp);
        let n = sum.runs as f64;
        out += &format!(
            "{:<14}{:<22}{:>5}{:>6}{:>8}{:>10}{:>10}{:>9.1}{:>7.1}{:>12.0}{:>10.0}\n",
            crate::ui::clip(&kind, 12),
            crate::ui::clip(&name, 20),
            sum.runs,
            sum.done,
            sum.failed,
            sum.trouble,
            sum.stepped_up,
            sum.seconds[sum.seconds.len() / 2],
            sum.turns / n,
            sum.read / n,
            sum.new / n
        );
    }
    out + "\nMisfires are calls that failed. Seconds are the median, the rest is for one run.\nWhat is read again costs a twentieth of what is new, or a tenth with Haiku."
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_choice_is_read_back_as_it_was_written() {
        for (model, _) in MODELS {
            for (effort, _) in EFFORTS {
                let mind = Mind {
                    model: model.into(),
                    effort: effort.into(),
                    stuck: None,
                };
                assert_eq!(Mind::read(&mind.written()), Some(mind));
            }
        }
        // A file that was cut off or tampered with is no choice.
        for bad in [
            "",
            "claude-opus-5-6",
            "a b",
            "--x low",
            "a low more",
            "a low >",
            "a low > b",
        ] {
            assert_eq!(Mind::read(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn what_the_app_is_started_with_counts_for_more() {
        let args = |line: &str| -> Vec<String> { line.split(' ').map(String::from).collect() };
        let mind = |line| Mind::default().with(&args(line)).tell();
        assert_eq!(mind("--no-show"), "Sonnet 5.6 · Low");
        assert_eq!(mind("--fast --effort xhigh"), "Haiku 5.5 · Extra high");
        assert_eq!(mind("--model someone-else"), "someone-else · Low");
        assert_eq!(mind("--effort nonsense --model"), "Sonnet 5.6 · Low");
    }

    #[test]
    fn a_profile_says_who_takes_over() {
        let mind = Mind::read("haiku low > Sonnet medium").unwrap();
        assert_eq!(mind.first().0, "claude-haiku-5-5");
        let then = ("claude-sonnet-5-6".to_string(), "medium".to_string());
        assert_eq!(mind.stuck, Some(then));
        assert_eq!(Mind::read(&mind.written()), Some(mind));
    }

    #[test]
    fn the_users_own_profiles_come_beside_ours() {
        let own = "# a remark: haiku low\nForms: haiku medium\nthrifty: haiku high > opus low\nBroken: haiku\n: sonnet low";
        let all = profiles_in(own);
        let names: Vec<&str> = all.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(names, ["Thrifty", "Balanced", "Careful", "Forms"]);
        assert_eq!(
            all[0].1.written(),
            "claude-haiku-5-5 high > claude-opus-5-6 low"
        );
        assert_eq!(profiles_in(PROFILES_FILE).len(), 3);
    }

    #[test]
    fn runs_are_summed_by_kind_and_profile() {
        let runs = "1\tm\t9.0\t3\t9000\t4.0\n\
            2\tm\t6.0\t2\t6000\t2.0\ta low\tlist\tdone\t0\t0\t1000\n\
            3\tm\t8.0\t4\t8000\t2.0\ta low\tlist\tfailed\t2\t1\t3000\n\
            4\tm\t5.0\t1\t3000\t2.0\tb low\ttask\tsaid\t0\t0\t3000\n";
        let table = table(runs, |mind| mind.to_string());
        let row =
            |n: usize| -> Vec<&str> { table.lines().nth(n).unwrap().split_whitespace().collect() };
        assert_eq!(
            row(1)[..],
            [
                "list", "a", "low", "2", "1", "1", "2", "1", "8.0", "3.0", "7000", "2000"
            ]
        );
        assert_eq!(row(2)[..6], ["task", "b", "low", "1", "1", "0"]);
    }
}
