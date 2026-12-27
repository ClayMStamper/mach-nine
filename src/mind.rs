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

#[derive(Clone, PartialEq, Debug)]
pub struct Mind {
    pub model: String,
    pub effort: String,
}

impl Default for Mind {
    fn default() -> Self {
        Mind {
            model: "claude-sonnet-5-6".into(),
            effort: "low".into(),
        }
    }
}

pub fn is_effort(word: &str) -> bool {
    EFFORTS.iter().any(|(id, _)| *id == word)
}

impl Mind {
    /// From two words: a model and an effort.
    pub fn read(words: &str) -> Option<Self> {
        let mut words = words.split_whitespace();
        let (model, effort) = (words.next()?, words.next()?);
        let fits = is_effort(effort) && !model.starts_with('-') && words.next().is_none();
        fits.then(|| Mind {
            model: model.into(),
            effort: effort.into(),
        })
    }

    pub fn written(&self) -> String {
        format!("{} {}", self.model, self.effort)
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
                _ => {}
            }
        }
        self
    }

    pub fn keep(&self) -> std::io::Result<()> {
        std::fs::write(home::dir().join("mind.txt"), self.written())
    }

    pub fn tell(&self) -> String {
        let name = |list: &[(&str, &str)], id: &str| {
            let known = list.iter().find(|(known, _)| *known == id);
            known.map_or(id, |(_, name)| name).to_string()
        };
        let (model, effort) = (name(&MODELS, &self.model), name(&EFFORTS, &self.effort));
        format!("{model} · {effort}")
    }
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
                };
                assert_eq!(Mind::read(&mind.written()), Some(mind));
            }
        }
        // A file that was cut off or tampered with is no choice.
        for bad in ["", "claude-opus-5-6", "a b", "--x low", "a low more"] {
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
}
