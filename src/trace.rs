//! The black box. Every process of a run writes what it does, as it does it, to
//! a file of its own, one JSON object a line, on a clock they all share. A run
//! that hangs or dies has still told how far it got.
//!
//! By default it goes to `~/.mach9/log`, and holds names and timings but never
//! what was typed or read. `MACH9_TRACE=<folder>` is for tests: everything goes
//! there, contents and pictures of the front window included.
//!
//! `mach9 trace` reads it back: see `report`.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Instant, SystemTime};

use serde_json::{Value, json};
use windows::Win32::System::Diagnostics::Debug::{EXCEPTION_POINTERS, SetUnhandledExceptionFilter};

struct Box_ {
    file: std::fs::File,
    folder: PathBuf,
    full: bool,
}

static BOX: OnceLock<Option<Box_>> = OnceLock::new();
static NEXT: AtomicU64 = AtomicU64::new(1);
/// Files kept in the default folder, and how much one may hold.
const KEEP: usize = 60;
const MOST: u64 = 8 * 1024 * 1024;
static WRITTEN: AtomicU64 = AtomicU64::new(0);

/// Milliseconds since 1970: the same clock in every process.
fn now() -> f64 {
    let now = SystemTime::UNIX_EPOCH.elapsed().unwrap_or_default();
    (now.as_secs_f64() * 1_000_000.0).round() / 1000.0
}

/// Begins recording for this process. A panic is recorded like all else.
pub fn start(role: &str) {
    let open = || {
        let given = std::env::var_os("MACH9_TRACE").map(PathBuf::from);
        let full = given.is_some();
        let folder = given.unwrap_or_else(|| crate::home::dir().join("log"));
        std::fs::create_dir_all(&folder).ok()?;
        if !full {
            prune(&folder);
        }
        let name = format!("{:013.0}-{}-{role}.jsonl", now(), std::process::id());
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(folder.join(name))
            .ok()?;
        Some(Box_ { file, folder, full })
    };
    let _ = BOX.set(open());
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        event(
            "panic",
            json!({"what": info.to_string(),
            "trace": std::backtrace::Backtrace::force_capture().to_string()}),
        );
        before(info);
    }));
    unsafe {
        SetUnhandledExceptionFilter(Some(crashed));
    }
    event(
        "start",
        json!({"role": role, "version": env!("CARGO_PKG_VERSION")}),
    );
}

/// The last word of a process that Windows is about to end. Where it was, as a
/// distance from the start of the program, can be looked up in the same build.
unsafe extern "system" fn crashed(about: *const EXCEPTION_POINTERS) -> i32 {
    unsafe {
        let record = &*(*about).ExceptionRecord;
        let here = crashed as *const () as usize;
        event(
            "crash",
            json!({"code": format!("{:x}", record.ExceptionCode.0),
            "at": format!("{:x}", record.ExceptionAddress as usize), "this": format!("{here:x}"),
            "trace": std::backtrace::Backtrace::force_capture().to_string()}),
        );
    }
    0 // go on as if nobody had asked
}

fn prune(folder: &Path) {
    let mut files: Vec<PathBuf> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    files.sort();
    for old in &files[..files.len().saturating_sub(KEEP)] {
        let _ = std::fs::remove_file(old);
    }
}

/// Whether contents may be recorded, and not only names and timings.
pub fn full() -> bool {
    matches!(BOX.get(), Some(Some(b)) if b.full)
}

pub fn event(kind: &str, mut about: Value) {
    let Some(Some(b)) = BOX.get() else { return };
    if !b.full && WRITTEN.load(Relaxed) > MOST {
        return;
    }
    if !about.is_object() {
        about = json!({"is": about});
    }
    about["t"] = now().into();
    about["k"] = kind.into();
    let line = format!("{about}\n");
    WRITTEN.fetch_add(line.len() as u64, Relaxed);
    // One write a line, unbuffered: what was written survives whatever is next.
    let _ = (&b.file).write_all(line.as_bytes());
}

/// Times small work that is done often.
pub fn time<T>(name: &str, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = work();
    event("span", json!({"name": name, "ms": ms(start)}));
    out
}

fn ms(start: Instant) -> f64 {
    (start.elapsed().as_secs_f64() * 10_000.0).round() / 10.0
}

/// Work that could hang: its beginning is written down before it is begun.
pub struct Span {
    id: u64,
    name: String,
    start: Instant,
    ended: bool,
}

pub fn begin(name: &str, about: Value) -> Span {
    let id = NEXT.fetch_add(1, Relaxed);
    event("begin", json!({"id": id, "name": name, "about": about}));
    Span {
        id,
        name: name.to_string(),
        start: Instant::now(),
        ended: false,
    }
}

impl Span {
    pub fn end(mut self, how: Value) {
        self.close(how);
    }

    fn close(&mut self, how: Value) {
        if !std::mem::replace(&mut self.ended, true) {
            let (id, name, ms) = (self.id, &self.name, ms(self.start));
            event("end", json!({"id": id, "name": name, "ms": ms, "how": how}));
        }
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        self.close(json!("dropped"));
    }
}

/// Arguments of a call with everything typed or read taken out.
pub fn bare(arguments: &Value) -> Value {
    if full() {
        return arguments.clone();
    }
    fn hide(value: &Value) -> Value {
        match value {
            Value::String(s) => json!(format!("<{} chars>", s.chars().count())),
            Value::Array(a) => json!(format!("<{} items>", a.len())),
            other => other.clone(),
        }
    }
    let mut out = arguments.clone();
    for step in out["steps"].as_array_mut().into_iter().flatten() {
        if let Some(fields) = step.get_mut("fields").and_then(Value::as_object_mut) {
            fields.values_mut().for_each(|v| *v = hide(v));
        }
        for key in ["text", "say", "confirm"] {
            // Which key it was tells nothing. Any other words might.
            let plain = step["do"] == "key";
            if step[key].is_string() && !(key == "text" && plain) {
                step[key] = hide(&step[key]);
            }
        }
    }
    if out["find"].is_string() {
        out["find"] = hide(&out["find"]);
    }
    out
}

/// Whether a window may be recorded. A test names those that were there before
/// it began, which are the user's and nobody's business.
pub fn may_record(window: isize) -> bool {
    static NOT: OnceLock<Vec<isize>> = OnceLock::new();
    let not = NOT.get_or_init(|| {
        let given = std::env::var("MACH9_NOT_OURS").unwrap_or_default();
        given.split(',').filter_map(|w| w.parse().ok()).collect()
    });
    full() && !not.contains(&window)
}

/// What the desktop looked like when something went wrong.
pub fn evidence(why: &str) {
    if BOX.get().is_none_or(|b| b.is_none()) {
        return;
    }
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let front = unsafe { GetForegroundWindow() };
    let mut about = json!({"why": why, "program": crate::desktop::program(front),
        "class": crate::desktop::class(front), "window": front.0 as isize});
    if full() {
        let all: Vec<String> = crate::desktop::windows()
            .into_iter()
            .map(|(w, _)| format!("{:x} {}", w.0 as isize, crate::desktop::program(w)))
            .collect();
        about["windows"] = all.into();
    }
    if may_record(front.0 as isize) {
        about["title"] = crate::desktop::title(front).into();
        if let Some(Some(b)) = BOX.get() {
            let picture = format!("{:013.0}-{}.jpg", now(), std::process::id());
            let rect = crate::desktop::front_window();
            let _ = std::fs::write(b.folder.join(&picture), crate::desktop::screenshot(rect));
            about["picture"] = picture.into();
        }
    }
    event("evidence", about);
}

// ---------------------------------------------------------------- reading it back

/// Files of the latest run in a folder: those begun within its last stretch, or
/// all of them in a folder that a test had to itself.
fn files(at: &Path) -> Vec<PathBuf> {
    if at.is_file() {
        return vec![at.to_path_buf()];
    }
    let mut files: Vec<PathBuf> = std::fs::read_dir(at)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "jsonl"))
        .collect();
    files.sort();
    if at.ends_with("log") {
        let front = files
            .iter()
            .rposition(|f| f.to_string_lossy().ends_with("-front.jsonl"));
        files.drain(..front.unwrap_or(0));
    }
    files
}

pub fn percentile(sorted: &[f64], p: f64) -> f64 {
    match sorted.len() {
        0 => 0.0,
        n => sorted[((n as f64 * p).ceil() as usize).clamp(1, n) - 1],
    }
}

/// Names without the parts that differ each time, so that like is put with like.
fn sort_of(name: &str) -> &str {
    name.split(" [")
        .next()
        .unwrap_or(name)
        .split(" \"")
        .next()
        .unwrap_or(name)
}

pub struct Report {
    pub text: String,
    /// Per kind of work: how often, and the 50th and 95th percentile and most.
    pub spans: BTreeMap<String, (usize, f64, f64, f64)>,
    pub failures: usize,
    pub unfinished: usize,
}

/// Puts the files of a run together: what happened, what was begun and never
/// ended, where it was silent, and what took how long.
pub fn report(at: &Path) -> Report {
    let mut events: Vec<(f64, String, Value)> = Vec::new();
    for file in files(at) {
        let name = file
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let who = name.split_once('-').map_or("?", |(_, who)| who).to_string();
        let text = std::fs::read(&file).unwrap_or_default();
        for line in String::from_utf8_lossy(&text).lines() {
            // The last line of a process that was killed may be half a line.
            if let Ok(event) = serde_json::from_str::<Value>(line) {
                events.push((event["t"].as_f64().unwrap_or(0.0), who.clone(), event));
            }
        }
    }
    events.sort_by(|a, b| a.0.total_cmp(&b.0));
    let zero = events.first().map_or(0.0, |e| e.0);
    let mut out = String::new();
    let mut took: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    let mut open: BTreeMap<(String, u64), (f64, String)> = BTreeMap::new();
    let mut failures = 0;
    let mut last: BTreeMap<String, f64> = BTreeMap::new();
    for (t, who, event) in &events {
        let at = (t - zero) / 1000.0;
        let kind = event["k"].as_str().unwrap_or("");
        let name = event["name"].as_str().unwrap_or("");
        let id = (who.clone(), event["id"].as_u64().unwrap_or(0));
        // Silence in the middle of something is where a hang would be.
        let busy = open.keys().any(|(w, _)| w == who);
        if let Some(before) = last.insert(who.clone(), *t)
            && busy
            && t - before > 1500.0
        {
            out += &format!(
                "{at:9.3}  {who:<14} … silent for {:.1} s\n",
                (t - before) / 1000.0
            );
        }
        let shown = |v: &Value| {
            let text = match v {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                other => other.to_string(),
            };
            crate::ui::clip(&text, 220)
        };
        match kind {
            "span" => {
                let ms = event["ms"].as_f64().unwrap_or(0.0);
                took.entry(sort_of(name).to_string()).or_default().push(ms);
            }
            "begin" => {
                out += &format!("{at:9.3}  {who:<14} ┌ {name} {}\n", shown(&event["about"]));
                open.insert(id, (*t, name.to_string()));
            }
            "end" => {
                open.remove(&id);
                let ms = event["ms"].as_f64().unwrap_or(0.0);
                took.entry(sort_of(name).to_string()).or_default().push(ms);
                let how = &event["how"];
                let bad = how["error"].is_string();
                failures += bad as usize;
                let mark = if bad { "✗" } else { "└" };
                out += &format!(
                    "{at:9.3}  {who:<14} {mark} {name} {ms:.0} ms {}\n",
                    shown(how)
                );
            }
            _ => {
                failures += matches!(kind, "panic" | "crash") as usize;
                let mut rest = event.clone();
                if let Some(rest) = rest.as_object_mut() {
                    rest.remove("t");
                    rest.remove("k");
                }
                out += &format!("{at:9.3}  {who:<14} · {kind} {}\n", shown(&rest));
            }
        }
    }
    let end = events.last().map_or(0.0, |e| e.0);
    let unfinished = open.len();
    for ((who, _), (t, name)) in open {
        out += &format!(
            "UNFINISHED  {who} began {name} at {:.3} and had not ended it {:.1} s later\n",
            (t - zero) / 1000.0,
            (end - t) / 1000.0
        );
    }
    let mut spans = BTreeMap::new();
    out += &format!(
        "\n{:<28}{:>7}{:>9}{:>9}{:>9}{:>10}\n",
        "ms", "times", "median", "95%", "most", "in all"
    );
    for (name, mut all) in took {
        all.sort_by(f64::total_cmp);
        let sum: f64 = all.iter().sum();
        let (mid, high, most) = (
            percentile(&all, 0.5),
            percentile(&all, 0.95),
            all[all.len() - 1],
        );
        out += &format!(
            "{name:<28}{:>7}{mid:>9.1}{high:>9.1}{most:>9.1}{sum:>10.0}\n",
            all.len()
        );
        spans.insert(name, (all.len(), mid, high, most));
    }
    out += &format!(
        "\n{} events, {failures} failed, {unfinished} unfinished\n",
        events.len()
    );
    Report {
        text: out,
        spans,
        failures,
        unfinished,
    }
}

/// Every test of a suite, the ones with something to tell first, and what each
/// kind of work took over all of them.
fn suite(at: &Path, cases: &[PathBuf]) -> String {
    let mut told: Vec<(usize, String)> = Vec::new();
    let mut all: BTreeMap<String, Vec<(usize, f64, f64, f64)>> = BTreeMap::new();
    for case in cases {
        let report = report(case);
        let name = case.file_name().unwrap_or_default().to_string_lossy();
        let slow = report.spans.iter().filter(|(n, _)| n.starts_with("step"));
        let slow = slow.max_by(|a, b| a.1.3.total_cmp(&b.1.3));
        let slow = slow.map_or(String::new(), |(n, s)| format!("slowest {n} {:.0} ms", s.3));
        let died = report.text.matches("· crash").count() + report.text.matches("· panic").count();
        told.push((
            died * 1000 + report.unfinished,
            format!(
                "{name:<66}{:>4} refused{:>3} cut off{died:>3} died  {slow}\n",
                report.failures, report.unfinished
            ),
        ));
        for (name, span) in report.spans {
            all.entry(name).or_default().push(span);
        }
    }
    told.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut out = format!("{} tests in {}\n\n", cases.len(), at.display());
    out.extend(told.into_iter().map(|(_, line)| line));
    out += &format!(
        "\n{:<28}{:>7}{:>16}{:>12}{:>9}\n",
        "ms", "times", "usual median", "worst 95%", "most"
    );
    for (name, spans) in all {
        let times: usize = spans.iter().map(|s| s.0).sum();
        let mut medians: Vec<f64> = spans.iter().map(|s| s.1).collect();
        medians.sort_by(f64::total_cmp);
        let worst =
            |of: fn(&(usize, f64, f64, f64)) -> f64| spans.iter().map(of).fold(0.0, f64::max);
        out += &format!(
            "{name:<28}{times:>7}{:>16.1}{:>12.1}{:>9.1}\n",
            percentile(&medians, 0.5),
            worst(|s| s.2),
            worst(|s| s.3)
        );
    }
    out
}

/// `mach9 trace [folder or file]`: the latest run, unless told otherwise. A
/// folder of folders is a suite of tests.
pub fn show(at: Option<&str>) {
    let at = at.map_or_else(|| crate::home::dir().join("log"), PathBuf::from);
    let entries = std::fs::read_dir(&at).into_iter().flatten().flatten();
    let mut cases: Vec<PathBuf> = entries.map(|e| e.path()).filter(|p| p.is_dir()).collect();
    cases.sort();
    if cases.is_empty() {
        print!("{}", report(&at).text);
    } else {
        print!("{}", suite(&at, &cases));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, files: &[(&str, &str)]) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("mach9-trace-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        for (name, text) in files {
            std::fs::write(folder.join(name), text).unwrap();
        }
        folder
    }

    #[test]
    fn a_run_that_died_tells_what_it_was_doing() {
        let folder = folder(
            "died",
            &[
                (
                    "0000000000001-10-front.jsonl",
                    "{\"t\":1000,\"k\":\"start\"}\n{\"t\":9000,\"k\":\"told\"}\n",
                ),
                (
                    "0000000000002-11-mcp.jsonl",
                    concat!(
                        "{\"t\":2000,\"k\":\"begin\",\"id\":1,\"name\":\"call act\",\"about\":{}}\n",
                        "{\"t\":2100,\"k\":\"begin\",\"id\":2,\"name\":\"step fill\"}\n",
                        "{\"t\":6000,\"k\":\"span\",\"name\":\"fill [7]\",\"ms\":12.5}\n",
                        "{\"t\":6100,\"k\":\"end\",\"id\":2,\"name\":\"step fill\",\"ms\":4000,\"how\":{\"error\":\"no\"}}\n",
                        "{\"t\":6200,\"k\":\"beg"
                    ),
                ),
            ],
        );
        let report = report(&folder);
        assert_eq!(
            (report.failures, report.unfinished),
            (1, 1),
            "{}",
            report.text
        );
        for part in [
            "silent for 3.9 s",
            "UNFINISHED  11-mcp began call act",
            "✗ step fill 4000 ms",
        ] {
            assert!(
                report.text.contains(part),
                "{part} is not in\n{}",
                report.text
            );
        }
        assert_eq!(report.spans["fill"], (1, 12.5, 12.5, 12.5));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn nothing_at_all_is_a_report_too() {
        let report = report(Path::new("no such folder"));
        assert_eq!((report.failures, report.unfinished), (0, 0));
    }

    #[test]
    fn percentiles_are_of_things_that_happened() {
        let all: Vec<f64> = (1..=20).map(f64::from).collect();
        assert_eq!(
            (
                percentile(&all, 0.5),
                percentile(&all, 0.95),
                percentile(&all, 1.0)
            ),
            (10.0, 19.0, 20.0)
        );
        assert_eq!((percentile(&[], 0.5), percentile(&[3.0], 0.0)), (0.0, 3.0));
    }

    #[test]
    fn what_was_typed_is_not_written_down() {
        // Outside a test folder, that is: here nothing has been started at all.
        let bare = bare(&json!({"steps": [
            {"do": "fill", "fields": {"Email": "ada@example.test", "7": ["a", "b"], "8": true}},
            {"do": "type", "text": "my secret"}, {"do": "key", "text": "ctrl+s"},
            {"do": "finish", "say": "sent to Bob"}, {"do": "wait", "text": "Dear Bob"}, {"do": "focus", "text": "Bob - Mail"}, {"do": "click", "confirm": "pay Bob"}], "find": "Bob"}));
        let text = bare.to_string();
        for secret in ["ada@", "secret", "Bob"] {
            assert!(!text.contains(secret), "{text}");
        }
        for kept in ["Email", "ctrl+s", "<9 chars>", "<2 items>", "true"] {
            assert!(text.contains(kept), "{kept}: {text}");
        }
    }
}
