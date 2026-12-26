//! For tests: endless awkward input, the same every time for the same seed.

pub struct Chance(u64);

/// Things that have broken programs before.
const AWKWARD: &[&str] = &[
    "",
    " ",
    "\t",
    "\n",
    "\r\n",
    "\u{a0}",
    "\u{200b}",
    "\u{feff}",
    "\u{0}",
    "é",
    "e\u{301}",
    "ß",
    "İ",
    "ﬁ",
    "漢字",
    "🎉",
    "👩‍👩‍👧",
    "\u{202e}abc",
    "]",
    "[",
    " | ",
    "|",
    "\"",
    "\\",
    "'",
    " - ",
    "://",
    "...",
    "?",
    "*",
    ". ",
    "+",
    "++",
    "=",
    "{}",
    "%s",
    "<b>",
    "-1",
    "0",
    "9999999999999999999999",
    "Submit",
    "Yes",
    "No",
    "not",
    "screen",
    "\u{10ffff}",
];

impl Chance {
    pub fn new(seed: u64) -> Self {
        Chance(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n.max(1)
    }

    pub fn one<'a, T>(&mut self, of: &'a [T]) -> &'a T {
        &of[self.below(of.len())]
    }

    pub fn text(&mut self, pieces: usize) -> String {
        let mut out = String::new();
        for _ in 0..self.below(pieces + 1) {
            match self.below(3) {
                0 => out += self.one(AWKWARD),
                1 => out.push((b'a' + self.below(26) as u8) as char),
                _ => out += [" ", "the", "Years of experience", "a", "b", "1"][self.below(6)],
            }
        }
        out
    }
}

/// Runs a check on many seeds, and says which one failed.
pub fn often(times: u64, check: impl Fn(&mut Chance) + std::panic::RefUnwindSafe) {
    // `MACH9_TIMES=50` looks fifty times as far.
    let further = std::env::var("MACH9_TIMES")
        .ok()
        .and_then(|t| t.parse().ok());
    for seed in 1..=times * further.unwrap_or(1) {
        let run = || check(&mut Chance::new(seed));
        if let Err(why) = std::panic::catch_unwind(run) {
            eprintln!("failed with seed {seed}");
            std::panic::resume_unwind(why);
        }
    }
}
