//! A two-tool MCP server over stdio: `see` the desktop and `act` on it.
//!
//! The model says what should be true; this makes it so, checks it, and
//! speaks up only when it cannot. See PATTERNS.md.

use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::mpsc::RecvTimeoutError;
use std::thread::sleep;
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::overlay::{self, Answer};
use crate::ui::{Control, Named, Ui, clip, squash};
use crate::{busy, desktop, form, home, trace};

/// Words on a button that make pressing it hard to take back.
const RISKY: &[&str] = &[
    "send",
    "delete",
    "remove",
    "erase",
    "pay",
    "buy",
    "purchase",
    "checkout",
    "submit",
    "publish",
    "post",
    "transfer",
    "format",
    "uninstall",
    "place order",
    "empty recycle bin",
    "sign out",
    "log out",
    "apply now",
    "send application",
    "finish application",
];

const TAKEN_OVER: &str = "the user took over. Stop now and say where you got to.";

/// Programs that can run anything at all.
const SHELLS: &[&str] = &["cmd", "powershell", "pwsh", "wt", "regedit", "bash", "wsl"];

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

/// A step the user has to agree to first.
struct Threshold {
    what: String,
    /// The act and its object, if "always" makes sense for it.
    habit: Option<(&'static str, String)>,
}

struct Server {
    ui: Ui,
    /// The monitor that picture coordinates refer to.
    monitor: RECT,
    /// Shared with the front end: `turn`, `confirm`, `acted` and `outcome`.
    state: Option<PathBuf>,
    /// The turn the current batch of steps belongs to.
    turn: Option<String>,
    glide: Duration,
    ask_seconds: u32,
    ring: Option<overlay::Overlay>,
    /// The window opened for this round, which is all it may put input into.
    mine: Option<HWND>,
    /// The program the model last saw. Input meant for it goes nowhere else.
    facing: String,
    /// Thumbnail of the last picture the model was given.
    shown: Vec<u8>,
    /// Rounds need proof and leave a path. A single task needs neither.
    looping: bool,
    acted: Duration,
    /// How much of what the user added has reached the model.
    read_up_to: u32,
    /// Time spent at the door, which is not acting.
    held: Duration,
    /// The way taken so far, by name, each step with the site it was on.
    /// None once a step had no lasting name.
    way: Option<Vec<(String, Went)>>,
    /// Sites whose path the model has been given.
    guided: Vec<String>,
    /// What was on the page just before the last final press.
    before_press: Option<String>,
}

/// One step of a way worth taking again.
#[derive(Clone, PartialEq, Debug)]
enum Went {
    Fill(String),
    Click(String),
    Key(String),
    Wait,
    Proof(String),
}

/// What an earlier path knew a drop-down to offer.
fn known_options(path: &str, name: &str) -> Option<Vec<String>> {
    let (_, after) = path.split_once(&format!("{name:?} one of ["))?;
    let (options, _) = after.split_once(']')?;
    Some(options.split(" | ").map(String::from).collect())
}

/// `fill "Email", "Phone"; click "Next"; wait`, in the order it was done.
fn tell_way(way: &[Went], lists: &HashMap<String, Vec<String>>) -> String {
    let field = |name: &String| match lists.get(name) {
        Some(options) => format!("{name:?} one of [{}]", options.join(" | ")),
        None => format!("{name:?}"),
    };
    let mut out: Vec<String> = Vec::new();
    let mut filling = false;
    for step in way {
        match step {
            Went::Fill(name) if filling => {
                let last = out.last_mut().expect("a fill came before");
                *last += &format!(", {}", field(name));
            }
            Went::Fill(name) => out.push(format!("fill {}", field(name))),
            Went::Click(name) => out.push(format!("click {name:?}")),
            Went::Key(combo) => out.push(format!("key {combo}")),
            Went::Wait if out.last().is_none_or(|l| l == "wait") => {}
            Went::Wait => out.push("wait".into()),
            Went::Proof(text) => out.push(format!("finish done, proof {text:?}")),
        }
        filling = matches!(step, Went::Fill(_));
    }
    out.join("; ")
}

impl Server {
    /// The front end names the turn that may act, and removes it to stop us.
    fn allowed(&self) -> Option<String> {
        std::fs::read_to_string(self.state.as_ref()?.join("turn")).ok()
    }

    fn stopped(&self) -> bool {
        self.state.is_some() && (self.turn.is_none() || self.allowed() != self.turn)
    }

    fn note(&self, name: &str, text: &str) {
        if let Some(dir) = &self.state {
            let _ = std::fs::write(dir.join(name), text);
        }
    }

    // ------------------------------------------------------------ seeing

    fn look(&mut self, image: bool, full: bool, find: Option<&str>) -> Vec<Value> {
        self.facing = desktop::program(self.ui.window());
        self.monitor = desktop::monitor();
        let mut text = trace::time("view", || self.ui.view(full, find));
        let place = self.ui.place();
        if !self.ui.address.is_empty()
            && !self.guided.contains(&place)
            && let Some(path) = home::path(&place)
        {
            text += &format!("path that worked on this site last time: {path}\n");
            self.guided.push(place);
        }
        // Custom-drawn programs say almost nothing, so fall back to pixels.
        // Not from behind another window, though: they would be its pixels.
        let image = (image || (find.is_none() && self.ui.sparse())) && self.ui.eyes.is_none();
        let mut content = Vec::new();
        let glance = if image { desktop::glance() } else { Vec::new() };
        if image && !full && desktop::alike(&glance, &self.shown) {
            text += "the picture has not changed\n";
        } else if image {
            self.shown = glance;
            let (width, height) = desktop::view_size(self.monitor);
            text += &format!("picture: {width}x{height}, x and y refer to it\n");
            content.push(json!({"type": "image", "mimeType": "image/jpeg",
                "data": STANDARD.encode(desktop::screenshot(self.monitor))}));
        }
        content.insert(0, json!({"type": "text", "text": text}));
        content
    }

    fn to_screen(&self, x: i64, y: i64) -> (i32, i32) {
        let (width, _) = desktop::view_size(self.monitor);
        let scale = (self.monitor.right - self.monitor.left) as f64 / width as f64;
        (
            self.monitor.left + (x as f64 * scale) as i32,
            self.monitor.top + (y as f64 * scale) as i32,
        )
    }

    /// The control a step means: by number, or by its exact name.
    fn element(&mut self, step: &Value) -> Result<Option<u32>, String> {
        if let Some(id) = step["el"].as_u64() {
            return Ok(Some(id as u32));
        }
        let Some(name) = step["el"].as_str() else {
            return Ok(None);
        };
        if let Ok(id) = name.trim_matches(['[', ']']).parse() {
            return Ok(Some(id));
        }
        // By name, a step can be meant for a page that is still arriving.
        let start = Instant::now();
        loop {
            self.ui.refresh();
            match self.ui.named(name) {
                Named::Control(id) => return Ok(Some(id)),
                Named::Several | Named::Question(_) => {
                    return Err(format!("{name:?} fits several things: use a number"));
                }
                Named::Nothing if start.elapsed() > ms(1500) || self.stopped() => {
                    return Err(format!("nothing here is called {name:?}"));
                }
                Named::Nothing => sleep(ms(50)),
            }
        }
    }

    /// Where a step points: a control that has just been proved, or a spot.
    fn target(&mut self, step: &Value) -> Result<(i32, i32), String> {
        if let Some(id) = self.element(step)? {
            return self.ui.aim(id);
        }
        match (step["x"].as_i64(), step["y"].as_i64()) {
            (Some(x), Some(y)) => Ok(self.to_screen(x, y)),
            _ => Err("this step needs `el`, or `x` and `y`".into()),
        }
    }

    // ------------------------------------------------------------ asking

    fn threshold(
        &mut self,
        action: &str,
        step: &Value,
        target: Option<&Control>,
    ) -> Option<Threshold> {
        let flagged = step["confirm"].as_str().filter(|s| !s.is_empty());
        let text = step["text"].as_str().unwrap_or("");
        let press = |c: &Control| Threshold {
            what: format!("press {:?}", clip(&c.name, 80)),
            habit: Some(("click", c.name.clone())),
        };
        let found = match action {
            "click" | "double_click" => {
                target.filter(|c| pressable(c) && risky(&c.name)).map(press)
            }
            "key" => {
                let combo = text.to_lowercase();
                if combo.contains("shift") && combo.contains("del") {
                    Some(Threshold {
                        what: "delete permanently (Shift+Delete)".into(),
                        habit: None,
                    })
                } else if sends(&combo) {
                    self.behind_enter()
                } else {
                    None
                }
            }
            "open" if runs_code(&text.to_lowercase()) => Some(Threshold {
                what: format!("open {text}"),
                habit: Some(("open", text.into())),
            }),
            _ => None,
        };
        match (found, flagged) {
            (Some(t), Some(why)) => Some(Threshold {
                what: format!("{} ({why})", t.what),
                ..t
            }),
            (None, Some(why)) => Some(Threshold {
                what: why.into(),
                habit: target.map(|c| ("click", c.name.clone())),
            }),
            (found, None) => found,
        }
    }

    /// Enter presses the focused button, or sends whatever a field belongs to.
    fn behind_enter(&mut self) -> Option<Threshold> {
        let focused = self.ui.focused()?;
        let button = if pressable(&focused) {
            Some(focused)
        } else if focused.kind == "edit" || focused.kind == "group" {
            self.ui.refresh();
            self.ui
                .controls
                .values()
                .find(|c| c.enabled && pressable(c) && risky(&c.name))
                .cloned()
        } else {
            None
        };
        let button = button.filter(|b| risky(&b.name))?;
        Some(Threshold {
            what: format!("press Enter, which may {:?}", clip(&button.name, 80)),
            habit: Some(("enter", button.name)),
        })
    }

    fn consent(&mut self, asked: Threshold) -> Result<(), String> {
        self.ui.refresh();
        let place = self.ui.place();
        let habit = asked
            .habit
            .map(|(act, name)| home::permission(&place, act, &name));
        if habit.as_deref().is_some_and(home::is_allowed) {
            return Ok(());
        }
        self.note("confirm", "");
        let window = unsafe { GetForegroundWindow() };
        let answer = overlay::ask(
            &format!("Allow Claude to {}?", asked.what),
            &format!("In {place}: {}", clip(&desktop::title(window), 100)),
            habit
                .as_ref()
                .map(|_| "It will not ask again for exactly this, here."),
            self.ask_seconds,
        );
        desktop::activate(window);
        // Time to let go of the mouse before moving it counts as a takeover.
        if matches!(answer, Answer::Once | Answer::Always) {
            sleep(ms(700));
        }
        if let Some(dir) = &self.state {
            let _ = std::fs::remove_file(dir.join("confirm"));
        }
        match answer {
            Answer::Once => Ok(()),
            Answer::Always => {
                if let Some(habit) = habit {
                    home::allow(&habit);
                }
                Ok(())
            }
            Answer::No => Err(format!(
                "the user said no to: {}. Do not try it another way.",
                asked.what
            )),
            Answer::Nobody => Err(format!(
                "nobody was there to approve: {}. Leave it undone, do not try it another way.",
                asked.what
            )),
        }
    }

    /// How many times the user has added to the task, and whether the latest
    /// took something back.
    fn added(&self) -> (u32, bool) {
        let read = |dir: &PathBuf| std::fs::read_to_string(dir.join("added")).ok();
        let text = self.state.as_ref().and_then(read).unwrap_or_default();
        let (count, back) = text.split_once(' ').unwrap_or((&text, ""));
        (count.parse().unwrap_or(0), back == "back")
    }

    /// A turn that has begun since the last call began with all that was said.
    fn catch_up(&mut self) {
        let read = |dir: &PathBuf| std::fs::read_to_string(dir.join("read")).ok();
        let read = self.state.as_ref().and_then(read);
        let read = read.and_then(|r| r.parse().ok()).unwrap_or(0);
        self.read_up_to = self.read_up_to.max(read);
    }

    /// Nothing final happens while the user is still talking, nor on a plan made
    /// before the last thing they said.
    fn heard_out(&mut self) -> Result<(), String> {
        self.catch_up();
        let start = Instant::now();
        if let Some(talking) = self.state.as_ref().map(|dir| dir.join("talking")) {
            while talking.exists() && !self.stopped() {
                if start.elapsed() > ms(30_000) {
                    return Err("the user is still talking. Wait for them, then try again".into());
                }
                sleep(ms(20));
            }
        }
        if self.added().0 > self.read_up_to {
            return Err("held back: the user has added something since you planned this. Read it, and do this only if it still holds".into());
        }
        Ok(())
    }

    /// Nothing is sent with a hole in it.
    fn complete(&mut self) -> Result<(), String> {
        self.ui.refresh();
        let mut holes: Vec<(u32, String)> = self
            .ui
            .controls
            .iter()
            .filter(|(_, c)| {
                c.invalid && c.is_field()
                    || c.required && c.value.is_empty() && matches!(c.kind, "edit" | "combobox")
            })
            .map(|(id, c)| (*id, format!("[{id}] {:?}", c.name)))
            .collect();
        holes.sort();
        if holes.is_empty() {
            return Ok(());
        }
        let list: Vec<String> = holes.into_iter().map(|(_, line)| line).collect();
        Err(format!(
            "not pressed: still empty or invalid: {}",
            list.join(", ")
        ))
    }

    /// Nothing is sent with a question in it that the model does not know of.
    fn no_surprises(&mut self) -> Result<(), String> {
        let new = self.ui.surprises();
        if new.is_empty() {
            return Ok(());
        }
        Err(format!(
            "not pressed: this page also has questions you have not seen: {}. Settle them, then press again",
            new.join("; ")
        ))
    }

    fn went(&mut self, step: Went) {
        let place = self.ui.place();
        if let Some(way) = &mut self.way {
            way.push((place, step));
        }
    }

    /// Notes a step under a name that will still mean the same next time.
    fn went_by(&mut self, id: Option<u32>, step: fn(String) -> Went) {
        match id.and_then(|id| self.ui.lasting_name(id)) {
            Some(name) => self.went(step(name)),
            None => self.way = None,
        }
    }

    /// Keeps the way through each site for the next item of a loop.
    fn keep_way(&mut self, proof: &str) {
        let Some(mut way) = self.way.clone() else {
            return;
        };
        let Some((last, _)) = way.last().cloned() else {
            return;
        };
        way.push((last, Went::Proof(proof.into())));
        let mut places: Vec<String> = way.iter().map(|(place, _)| place.clone()).collect();
        places.dedup();
        for place in places.into_iter().filter(|p| p.contains('.')) {
            let steps = way.iter().filter(|(p, _)| *p == place);
            let steps: Vec<Went> = steps.map(|(_, step)| step.clone()).collect();
            let before = home::path(&place).unwrap_or_default();
            for step in &steps {
                if let Went::Fill(name) = step
                    && !self.ui.lists.contains_key(name)
                    && let Some(options) = known_options(&before, name)
                {
                    self.ui.lists.insert(name.clone(), options);
                }
            }
            if steps.iter().any(|s| matches!(s, Went::Fill(_))) {
                home::keep_path(&place, &tell_way(&steps, &self.ui.lists));
            }
        }
    }

    // ------------------------------------------------------------ acting

    fn step(&mut self, step: &Value) -> Result<(), String> {
        let action = step["do"].as_str().ok_or("missing `do`")?;
        let text = step["text"].as_str().unwrap_or("");
        let id = self.element(step)?;
        let control = match id {
            Some(id) => Some(self.ui.find_again(id)?),
            None => match (step["x"].as_i64(), step["y"].as_i64()) {
                (Some(x), Some(y)) => {
                    let (x, y) = self.to_screen(x, y);
                    self.ui.at(x, y)
                }
                _ => None,
            },
        };
        if let Some(asked) = self.threshold(action, step, control.as_ref()) {
            if matches!(action, "click" | "key") {
                self.complete()?;
                self.no_surprises()?;
            }
            self.heard_out()?;
            self.consent(asked)?;
            self.heard_out()?;
            if self.looping {
                self.before_press = Some(self.ui.all_words());
            }
            self.note("pressed", "");
        }
        // Noted before it happens: afterwards the page may be another one.
        match action {
            "click" => {
                // An answer to a question in plain text is kept as that question.
                let name = id.and_then(|id| self.ui.lasting_name(id));
                let own = control.as_ref().map(|c| squash(&c.name));
                let answer = name.is_some() && name.as_deref().map(squash) != own;
                self.went_by(id, if answer { Went::Fill } else { Went::Click });
            }
            "key" => self.went(Went::Key(text.into())),
            "double_click" | "right_click" | "drag" | "type" => self.way = None,
            _ => {}
        }
        match action {
            "click" | "double_click" | "right_click" => {
                let (x, y) = self.target(step)?;
                desktop::move_to(x, y, self.glide);
                if self.stopped() {
                    return Err(TAKEN_OVER.into());
                }
                desktop::click(
                    action == "right_click",
                    if action == "double_click" { 2 } else { 1 },
                );
                if let Some(id) = id {
                    self.ui.has_answered(id);
                }
            }
            "drag" => {
                let (Some(x), Some(y)) = (step["to_x"].as_i64(), step["to_y"].as_i64()) else {
                    return Err("drag needs `to_x` and `to_y`".into());
                };
                let from = self.target(step)?;
                desktop::drag(from, self.to_screen(x, y), self.glide);
            }
            "scroll" => {
                let m = self.monitor;
                let middle = ((m.left + m.right) / 2, (m.top + m.bottom) / 2);
                let (x, y) = if control.is_some() {
                    self.target(step)?
                } else {
                    middle
                };
                desktop::move_to(x, y, self.glide);
                desktop::scroll(step["amount"].as_i64().unwrap_or(-5).clamp(-100, 100) as i32);
            }
            "fill" => return self.fill(step),
            "type" => self.type_text(step, text)?,
            "key" => desktop::press(text)?,
            "open" => {
                if text.to_lowercase().contains(".mach9") {
                    return Err("Mach Nine's own settings are the user's to change".into());
                }
                desktop::open(text)?;
            }
            "focus" => desktop::focus(text)?,
            "wait" => {
                self.went(Went::Wait);
                return self.wait(step, text);
            }
            "point" => {
                let (x, y) = self.target(step)?;
                self.ring = Some(overlay::ring(x, y, text, Duration::from_secs(8)));
                return Ok(());
            }
            "remember" => {
                self.note("confirm", "");
                let answer =
                    overlay::ask("Remember this from now on?", text, None, self.ask_seconds);
                if let Some(dir) = &self.state {
                    let _ = std::fs::remove_file(dir.join("confirm"));
                }
                if answer != Answer::Once {
                    return Err("the user did not want that remembered".into());
                }
                return home::remember(text).map_err(|e| e.to_string());
            }
            "finish" => {
                self.heard_out()?;
                let status = step["status"].as_str().unwrap_or("");
                if !matches!(status, "done" | "empty" | "failed" | "ask") {
                    return Err("finish needs `status`: done, empty, failed or ask".into());
                }
                let say = step["say"].as_str().unwrap_or("");
                if status == "done" && (self.looping || !text.is_empty()) {
                    self.proven(text)?;
                    if self.looping {
                        self.keep_way(text);
                    }
                }
                if !self.looping && say.is_empty() {
                    return Err("finish needs `say`: what to tell the user".into());
                }
                let text = if self.looping { text } else { say };
                self.note("outcome", &format!("{status}\t{text}"));
                return Ok(());
            }
            other => return Err(format!("unknown step {other:?}")),
        }
        // Aiming waits for things to hold still; this only lets the input land.
        sleep(ms(25));
        Ok(())
    }

    /// Proof has to be there, and has to be new since the last final press.
    fn proven(&mut self, text: &str) -> Result<(), String> {
        if text.trim().len() < 4 {
            return Err("`done` needs proof: words copied from the screen".into());
        }
        let wanted = squash(text);
        if self
            .before_press
            .as_ref()
            .is_some_and(|b| b.contains(&wanted))
        {
            return Err(format!(
                "{text:?} was on the page before it was sent, so it proves nothing"
            ));
        }
        let start = Instant::now();
        // New since the press is what counts, whether or not it is in sight.
        let sent = self.before_press.is_some();
        while !self.ui.shows(text) && !(sent && self.ui.all_words().contains(&wanted)) {
            if start.elapsed() > ms(2000) || self.stopped() {
                return Err(format!(
                    "{text:?} is not on screen, so it does not prove this is done"
                ));
            }
            sleep(ms(60));
        }
        Ok(())
    }

    fn fill(&mut self, step: &Value) -> Result<(), String> {
        let fields = step["fields"].as_object().ok_or("fill needs `fields`")?;
        let mut wrong = Vec::new();
        // Top to bottom, as a person would: one answer can reveal the next field.
        let number = |key: &str| key.trim_matches(['[', ']']).parse::<u32>().ok();
        let (mut numbered, mut named): (Vec<_>, Vec<_>) =
            fields.iter().partition(|(key, _)| number(key).is_some());
        numbered.sort_by_key(|(key, _)| number(key));
        for (key, value) in numbered {
            if self.stopped() {
                return Err(TAKEN_OVER.into());
            }
            let id = number(key).unwrap_or(0);
            let name = self.ui.lasting_name(id);
            let result = trace::time(&format!("fill [{id}]"), || {
                form::fill(&mut self.ui, id, value)
            });
            match (result, name) {
                (Err(error), _) => wrong.push(error),
                (Ok(()), Some(name)) => self.went(Went::Fill(name)),
                (Ok(()), None) => self.way = None,
            }
        }
        // By name, the topmost that is there comes next. The rest may be waiting
        // for an answer to bring them up, but not for long.
        let mut since = Instant::now();
        while !named.is_empty() {
            if self.stopped() {
                return Err(TAKEN_OVER.into());
            }
            self.ui.refresh();
            let height = |key: &str| match self.ui.named(key) {
                Named::Control(id) => self.ui.place_of(id),
                Named::Question(answers) => self.ui.place_of(answers[0]),
                Named::Several | Named::Nothing => usize::MAX,
            };
            let heights: Vec<usize> = named.iter().map(|(key, _)| height(key)).collect();
            let top = (0..named.len()).min_by_key(|&i| heights[i]).unwrap_or(0);
            if heights[top] == usize::MAX {
                if since.elapsed() < ms(1200) {
                    sleep(ms(50));
                    continue;
                }
                for (key, value) in named.drain(..) {
                    if let Err(error) = form::fill_named(&mut self.ui, key, value) {
                        wrong.push(error);
                    }
                }
                break;
            }
            let (key, value) = named.remove(top);
            let result = trace::time(&format!("fill {key:?}"), || {
                form::fill_named(&mut self.ui, key, value)
            });
            match result {
                Ok(Ok(())) => self.went(Went::Fill(key.clone())),
                Ok(Err(error)) | Err(error) => wrong.push(error),
            }
            since = Instant::now();
        }
        if wrong.is_empty() {
            return Ok(());
        }
        Err(format!(
            "{} of {} fields took; {}",
            fields.len() - wrong.len(),
            fields.len(),
            wrong.join("; ")
        ))
    }

    fn type_text(&mut self, step: &Value, text: &str) -> Result<(), String> {
        if !step["el"].is_null() || !step["x"].is_null() {
            let (x, y) = self.target(step)?;
            desktop::move_to(x, y, self.glide);
            desktop::click(false, 1);
            sleep(ms(30));
        }
        let before = self.ui.focused();
        if before.as_ref().is_some_and(|c| c.password) {
            return Err("that is a password field: ask the user to fill it in".into());
        }
        desktop::type_text(text, || !self.stopped());
        // Where the field can be read, make sure the words arrived.
        if let Some(field) = before.filter(|c| c.kind == "edit") {
            let start = Instant::now();
            loop {
                let Some(now) = crate::ui::value_now(&field) else {
                    return Ok(());
                };
                let bare = |s: &str| {
                    s.chars()
                        .filter(|c| c.is_alphanumeric())
                        .collect::<String>()
                        .to_lowercase()
                };
                if bare(&now).contains(&bare(text)) {
                    return Ok(());
                }
                if start.elapsed() > ms(500) {
                    // Some fields, such as terminals, never show what they hold.
                    if now.is_empty() || self.stopped() {
                        return Ok(());
                    }
                    return Err(format!("the field reads {:?} after typing", clip(&now, 80)));
                }
                sleep(ms(20));
            }
        }
        Ok(())
    }

    /// Watches for something without bothering the model.
    fn wait(&mut self, step: &Value, text: &str) -> Result<(), String> {
        let gone = step["gone"].as_bool().unwrap_or(false);
        let most = ms(step["ms"].as_u64().unwrap_or(15_000).min(1_800_000));
        if text.is_empty() {
            self.ui.ready(most, || !self.stopped());
            return Ok(());
        }
        let start = Instant::now();
        let mut away: Option<Instant> = None;
        let mut woken = false;
        while start.elapsed() < most {
            if self.stopped() {
                return Err(TAKEN_OVER.into());
            }
            let look = Instant::now();
            let there = self.ui.shows(text);
            if there && !gone {
                if woken {
                    trace::time("filled after wake", || ());
                }
                return Ok(());
            }
            // Now and then a new browser window draws nothing until it has lost
            // the front and got it back.
            if !there && !gone && !woken && start.elapsed() > ms(1200) {
                woken = true;
                self.ui.refresh();
                if self.ui.sparse() {
                    trace::time("wake", overlay::wake);
                }
            }
            // Something about to appear is not the same as something finished.
            away = if there { None } else { away.or(Some(look)) };
            if gone && away.is_some_and(|since| since.elapsed() > ms(1500)) {
                return Ok(());
            }
            // Never spend more than a third of the time looking.
            sleep((look.elapsed() * 2).clamp(ms(40), ms(1000)));
        }
        let state = if gone {
            "is still on screen"
        } else {
            "did not appear"
        };
        Err(format!("{text:?} {state} after {} s", most.as_secs()))
    }

    /// Waits at the door until the front end says that the hands are free, then
    /// brings this round's own window to the front.
    fn take_the_wheel(&mut self) -> Result<(), String> {
        if let Some(dir) = &self.state {
            let start = Instant::now();
            let (hold, turn) = (dir.join("hold"), dir.join("turn"));
            while hold.exists() && turn.exists() {
                sleep(ms(5));
            }
            self.held += start.elapsed();
        }
        self.turn = self.allowed();
        if self.ui.eyes.is_none() || self.stopped() {
            return Ok(());
        }
        self.ui.eyes = None;
        match self.mine {
            Some(mine) if !desktop::bring(mine) => {
                Err("the window of this round is gone or will not come to the front".into())
            }
            _ => Ok(()),
        }
    }

    /// Keeps the front until a new window has begun to say what is in it. One
    /// that is covered before that may never do so, and now and then one draws
    /// nothing at all until it has lost the front and got it back.
    fn see_it_alive(&mut self, window: HWND) {
        let start = Instant::now();
        let mut woken = 0;
        while start.elapsed() < ms(5000) && !self.stopped() {
            self.ui.refresh();
            if self.ui.address.contains("://") {
                return;
            }
            if start.elapsed() > ms(1500 * (woken + 1)) {
                woken += 1;
                desktop::bring(window);
                trace::time("wake new window", overlay::wake);
            }
            sleep(ms(20));
        }
    }

    /// Whether the window in front is another round's, or one that was already
    /// there. What a step of ours opens is ours too.
    fn astray(&self, there: &[isize]) -> Option<String> {
        let mine = self.mine?;
        let front = unsafe { GetForegroundWindow() };
        (front != mine && there.contains(&(front.0 as isize))).then(|| desktop::title(front))
    }

    /// Opens the page the front end named, and leaves it what the model would
    /// have been told, so that the first turn can begin with it.
    fn running_start(&mut self) {
        let Some(dir) = self.state.clone() else {
            return;
        };
        let Ok(wanted) = std::fs::read_to_string(dir.join("open")) else {
            return;
        };
        let _ = std::fs::remove_file(dir.join("open"));
        self.turn = self.allowed();
        // An address, and a place on the desk if it is to have its own window.
        let (address, slot) = match wanted.split_once('\n') {
            Some((address, slot)) => (address.to_string(), slot.parse::<usize>().ok()),
            None => (wanted, None),
        };
        let start = Instant::now();
        if slot.is_none() {
            self.ui.refresh();
        }
        let front = || unsafe { GetForegroundWindow() };
        let before = (front(), self.ui.address.clone());
        let opened = match slot {
            Some(slot) => {
                let window = trace::time("open apart", || desktop::open_apart(&address, slot));
                window.map(|window| {
                    self.mine = Some(window);
                    self.ui.eyes = Some(window);
                    trace::time("alive", || self.see_it_alive(window));
                    self.note("placed", &(window.0 as isize).to_string());
                })
            }
            None => desktop::open(&address),
        };
        let text = match opened {
            Ok(()) => {
                // In a new tab of the same window, the old page is there for a
                // moment yet, and may well be another job on the same site.
                let host = crate::ui::host(&address);
                while !self.stopped() && start.elapsed() < ms(8000) {
                    self.ui.ready(ms(8000), || !self.stopped());
                    self.ui.refresh();
                    let now = &self.ui.address;
                    let arrived = *now == address || (front(), now.clone()) != before;
                    // It may also have sent us on to another site.
                    let there = crate::ui::host(now) == host || start.elapsed() > ms(2500);
                    if arrived && there && !self.ui.sparse() {
                        break;
                    }
                    sleep(ms(50));
                }
                let view = self.look(false, true, None);
                view[0]["text"].as_str().unwrap_or("").to_string()
            }
            Err(error) => format!("it did not open: {error}\n"),
        };
        self.acted += start.elapsed();
        self.note("acted", &self.acted.as_millis().to_string());
        // In one move, so that a half-written view is never read.
        self.note("opened.part", &text);
        let _ = std::fs::rename(dir.join("opened.part"), dir.join("opened"));
    }

    /// Runs steps in order and stops at the first that fails.
    fn act(&mut self, arguments: &Value) -> (Vec<Value>, bool) {
        let Some(steps) = arguments["steps"].as_array() else {
            return (
                vec![json!({"type": "text", "text": "`steps` is missing"})],
                true,
            );
        };
        if let Err(error) = self.take_the_wheel() {
            return (vec![json!({"type": "text", "text": error})], true);
        }
        let there: Vec<isize> = desktop::windows()
            .iter()
            .map(|(w, _)| w.0 as isize)
            .collect();
        let window = unsafe { GetForegroundWindow() };
        let before = if self.ui.sparse() {
            busy::look()
        } else {
            Vec::new()
        };
        let mut done = 0;
        let mut failure = None;
        let mut program = desktop::program(window);
        if !self.facing.is_empty() {
            program = self.facing.clone();
        }
        for step in steps {
            let front = desktop::program(unsafe { GetForegroundWindow() });
            let moving = matches!(
                step["do"].as_str(),
                Some("open" | "focus" | "wait" | "finish")
            );
            let steps_so_far = self.way.as_ref().map_or(0, Vec::len);
            self.catch_up();
            let (added, back) = self.added();
            let result = if back && added > self.read_up_to {
                Err("the user has just taken something back: read it before going on".into())
            } else if self.stopped() {
                Err(TAKEN_OVER.to_string())
            } else if let (Some(title), false) = (self.astray(&there), moving) {
                Err(format!(
                    "{title:?} came to the front of this round's window"
                ))
            } else if front != program && !moving {
                // Never type into a window that pushed itself in front.
                Err(format!("{front} came to the front instead of {program}"))
            } else {
                trace::time(&format!("step {}", step["do"]), || self.step(step))
            };
            // Going somewhere else on purpose makes that this round's window.
            if self.mine.is_some()
                && result.is_ok()
                && matches!(step["do"].as_str(), Some("open" | "focus"))
            {
                self.mine = Some(unsafe { GetForegroundWindow() });
            }
            if step["do"] != "wait" {
                program = desktop::program(unsafe { GetForegroundWindow() });
            }
            if let Err(error) = result {
                // What did not work is not part of the way. The fields of a form
                // that did take are.
                if let Some(way) = self.way.as_mut().filter(|_| step["do"] != "fill") {
                    way.truncate(steps_so_far);
                }
                failure = Some(error);
                break;
            }
            done += 1;
        }
        let mut summary = format!("did {done}/{} steps", steps.len());
        if let Some(failure) = &failure {
            summary += &format!("; step {} failed: {failure}", done + 1);
        }
        let mut content = vec![json!({"type": "text", "text": summary})];
        let only_finish = steps.last().is_some_and(|s| s["do"] == "finish") && failure.is_none();
        if !only_finish {
            trace::time("ready", || {
                self.ui.ready(ms(8000), || !self.stopped());
                if !before.is_empty() && self.ui.sparse() {
                    trace::time("busy", || busy::wait_until_done(&before, ms(10_000)));
                }
            });
            let moved = window != unsafe { GetForegroundWindow() } || HWND::default() == window;
            if moved {
                self.ui.forget();
            }
            content.extend(self.look(arguments["image"].as_bool().unwrap_or(false), false, None));
        }
        (content, failure.is_some())
    }
}

fn pressable(control: &Control) -> bool {
    matches!(control.kind, "button" | "menuitem" | "link")
}

/// Whether a key press can trigger whatever has the focus.
fn sends(combo: &str) -> bool {
    let last = combo.rsplit('+').next().unwrap_or("").trim();
    matches!(last, "enter" | "return" | "space") && !combo.contains("shift")
}

fn risky(name: &str) -> bool {
    let words = name
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let padded = format!(" {words} ");
    RISKY.iter().any(|r| padded.contains(&format!(" {r} ")))
}

/// Whether opening this (lower-case) target could run something unexpected:
/// a shell, a script, or a program picked by path rather than by name.
fn runs_code(target: &str) -> bool {
    let file = target.rsplit(['\\', '/']).next().unwrap_or(target);
    let script = [
        ".bat", ".cmd", ".ps1", ".vbs", ".js", ".wsf", ".hta", ".scr", ".reg", ".msi", ".lnk",
    ];
    script.iter().any(|end| file.ends_with(end))
        || (file.ends_with(".exe") && file != target)
        || SHELLS.contains(&file.trim_end_matches(".exe"))
}

fn tools() -> Value {
    json!([
        {
            "name": "see",
            "description": "Read the front window in full: numbered controls and text. `find` searches it, including what is off screen. `image` adds a picture.",
            "inputSchema": {"type": "object", "properties": {
                "find": {"type": "string"},
                "image": {"type": "boolean"}
            }}
        },
        {
            "name": "act",
            "description": "Run steps in order, stopping at the first that fails, then report what changed on screen. Put every step you can predict in one call.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "steps": {"type": "array", "items": {
                        "type": "object",
                        "properties": {
                            "do": {"enum": ["fill", "click", "double_click", "right_click", "type", "key", "wait", "open", "focus", "scroll", "drag", "point", "remember", "finish"]},
                            "el": {"type": ["integer", "string"], "description": "control number, or its exact name"},
                            "fields": {"type": "object", "description": "fill: control number (or exact name, or question) to value. Text, true/false, an option's name (also for a group), a list of them, or a full file path for an upload button."},
                            "text": {"type": "string", "description": "type: the text. key: e.g. ctrl+s. wait: words you are sure will appear, or none to wait until the page is ready. open: app, file or URL. focus: part of a window title. point: caption. remember: a lasting preference. finish: proof, words quoted from the screen."},
                            "say": {"type": "string", "description": "finish: one short sentence for the user"},
                            "gone": {"type": "boolean", "description": "wait until the words are gone"},
                            "ms": {"type": "integer", "description": "longest wait"},
                            "x": {"type": "integer", "description": "picture position, only when no number fits"},
                            "y": {"type": "integer"},
                            "to_x": {"type": "integer"},
                            "to_y": {"type": "integer"},
                            "amount": {"type": "integer", "description": "scroll notches, negative is down"},
                            "confirm": {"type": "string", "description": "set when the step sends, deletes, buys or is hard to undo: what it will do"},
                            "status": {"enum": ["done", "empty", "failed", "ask"]}
                        },
                        "required": ["do"]
                    }},
                    "image": {"type": "boolean"}
                },
                "required": ["steps"]
            }
        }
    ])
}

fn setting(name: &str, otherwise: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(otherwise)
}

pub fn serve() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mut server = Server {
        ui: Ui::new().expect("Windows UI Automation is unavailable"),
        monitor: desktop::monitor(),
        state: std::env::var_os("MACH9_DIR").map(PathBuf::from),
        turn: None,
        glide: ms(setting("MACH9_MOUSE_MS", 0)),
        ask_seconds: setting("MACH9_ASK_SECONDS", 0) as u32,
        ring: None,
        mine: None,
        facing: String::new(),
        shown: Vec::new(),
        looping: std::env::var_os("MACH9_LOOP").is_some(),
        acted: Duration::ZERO,
        read_up_to: 0,
        held: Duration::ZERO,
        way: Some(Vec::new()),
        guided: Vec::new(),
        before_press: None,
    };
    let mut out = std::io::stdout().lock();
    let (sender, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            let _ = sender.send(line);
        }
    });
    loop {
        // Between calls, the front end may ask for a page to be opened.
        let line = match lines.recv_timeout(ms(10)) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => {
                server.running_start();
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        // Notifications carry no id and want no answer.
        let Some(id) = message.get("id") else {
            continue;
        };
        let params = &message["params"];
        let answer = match message["method"].as_str() {
            Some("initialize") => Ok(json!({
                "protocolVersion": params["protocolVersion"],
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "mach9", "version": env!("CARGO_PKG_VERSION")}
            })),
            Some("ping") => Ok(json!({})),
            Some("tools/list") => Ok(json!({"tools": tools()})),
            Some("tools/call") => {
                let arguments = &params["arguments"];
                let start = Instant::now();
                let (content, failed) = match params["name"].as_str() {
                    Some("see") => {
                        let image = arguments["image"].as_bool().unwrap_or(false);
                        if image {
                            let _ = server.take_the_wheel();
                        }
                        let find = arguments["find"].as_str().filter(|f| !squash(f).is_empty());
                        (server.look(image, true, find), false)
                    }
                    Some("act") => server.act(arguments),
                    _ => (vec![json!({"type": "text", "text": "unknown tool"})], true),
                };
                server.acted += start.elapsed() - std::mem::take(&mut server.held);
                server.note("acted", &server.acted.as_millis().to_string());
                // What was added until now travels back with this answer.
                server.read_up_to = server.added().0;
                Ok(json!({"content": content, "isError": failed}))
            }
            _ => Err(json!({"code": -32601, "message": "method not found"})),
        };
        let reply = match answer {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error}),
        };
        let _ = writeln!(out, "{reply}");
        let _ = out.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risky_names_match_whole_words_only() {
        for name in [
            "Send",
            "Delete (Del)",
            "Place order",
            "Submit application",
            "Send message",
        ] {
            assert!(risky(name), "{name}");
        }
        for name in ["Sender details", "Postpone", "Seven", "Next", "Save draft"] {
            assert!(!risky(name), "{name}");
        }
    }

    #[test]
    fn opening_code_needs_a_yes_but_apps_and_links_do_not() {
        for target in [
            "cmd",
            "powershell.exe",
            r"c:\tools\thing.exe",
            "setup.msi",
            r"d:\a\run.ps1",
        ] {
            assert!(runs_code(target), "{target}");
        }
        for target in [
            "calc",
            "notepad.exe",
            "https://example.com",
            "ms-settings:",
            r"c:\notes.txt",
        ] {
            assert!(!runs_code(target), "{target}");
        }
    }

    #[test]
    fn a_way_is_told_in_order_and_without_answers() {
        let way = [
            Went::Wait,
            Went::Fill("Email".into()),
            Went::Fill("Say \"hi\"".into()),
            Went::Click("Next".into()),
            Went::Wait,
            Went::Wait,
            Went::Fill("Why?".into()),
            Went::Proof("Thank you".into()),
        ];
        assert_eq!(
            tell_way(
                &way,
                &HashMap::from([("Why?".into(), vec!["a".into(), "b".into()])])
            ),
            r#"fill "Email", "Say \"hi\""; click "Next"; wait; fill "Why?" one of [a | b]; finish done, proof "Thank you""#
        );
    }

    #[test]
    fn what_a_list_offers_is_not_forgotten_by_the_next_round() {
        let path = r#"fill "City", "Gender" one of [Male | Decline (he/him)], "Pet"; wait"#;
        let known = known_options(path, "Gender").unwrap();
        assert_eq!(known, ["Male", "Decline (he/him)"]);
        assert!(known_options(path, "City").is_none() && known_options(path, "Pet").is_none());
    }

    #[test]
    fn enter_and_space_can_send_but_shift_enter_cannot() {
        assert!(sends("enter") && sends("ctrl+enter") && sends("space"));
        assert!(!sends("shift+enter") && !sends("tab") && !sends("ctrl+s"));
    }
}
