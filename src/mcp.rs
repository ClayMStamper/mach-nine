//! A two-tool MCP server over stdio: `see` the desktop and `act` on it.
//!
//! The model says what should be true; this makes it so, checks it, and
//! speaks up only when it cannot. See PATTERNS.md.

use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::mpsc::RecvTimeoutError;
use std::thread::sleep;
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::desktop::TAKEN_OVER;
use crate::overlay::{self, Answer};
use crate::saved::{self, Answer as Saved};
use crate::ui::{self, Control, Named, Ui, clip, squash};
use crate::{busy, desktop, form, go, home, show, trace};

/// Of these, the ones that also stand over a part of a page.
const HEADINGS_TOO: &[&str] = &["pay", "post", "format", "transfer"];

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
    "order now",
    "confirm order",
    "confirm purchase",
    "subscribe",
    "unsubscribe",
    "donate",
    "withdraw",
    "discard",
    "overwrite",
    "replace",
    "factory reset",
    "reset this pc",
    "shut down",
    "restart",
    "close account",
    "deactivate",
    "senden",
    "absenden",
    "löschen",
    "kaufen",
    "bezahlen",
    "envoyer",
    "supprimer",
    "acheter",
    "enviar",
    "eliminar",
    "borrar",
    "comprar",
    "pagar",
    "excluir",
    "invia",
    "elimina",
];

/// Programs that can run anything at all.
const SHELLS: &[&str] = &[
    "cmd",
    "powershell",
    "pwsh",
    "powershell_ise",
    "wt",
    "regedit",
    "bash",
    "wsl",
    "mshta",
    "wscript",
    "cscript",
    "rundll32",
    "msiexec",
    "reg",
    "schtasks",
    "sc",
    "diskpart",
];

/// Programs in which Enter runs whatever has been typed.
const TERMINALS: &[&str] = &[
    "windowsterminal",
    "windowsterminalpreview",
    "openconsole",
    "conhost",
    "cmd",
    "powershell",
    "pwsh",
    "powershell_ise",
    "wsl",
    "bash",
    "mintty",
    "alacritty",
    "wezterm-gui",
    "putty",
];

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
    /// The monitor that is being worked on.
    monitor: RECT,
    /// What the last picture showed, which its x and y refer to.
    pictured: Option<RECT>,
    /// The control that the last failure was about.
    sore: Option<u32>,
    /// What the user has saved for this round, and the window it is for.
    saved: Vec<Saved>,
    round: HWND,
    /// What has been put in of it, or was filled in by the model instead.
    put: HashSet<(String, String)>,
    /// What the model knows will be put in.
    promised: HashSet<(String, String)>,
    /// What the model has filled in, by name.
    own: HashSet<String>,
    /// Shared with the front end: `turn`, `confirm`, `acted` and `outcome`.
    state: Option<PathBuf>,
    /// The turn the current batch of steps belongs to.
    turn: Option<String>,
    /// Which step of the call is under way.
    number: usize,
    ask_seconds: u32,
    ring: Option<overlay::Overlay>,
    /// The window opened for this round, which is all it may put input into.
    mine: Option<HWND>,
    /// The window the model last saw, and its program. Input meant for it goes
    /// nowhere else.
    facing: String,
    faced: HWND,
    /// What was last typed, which is what Enter would run in a terminal.
    typed: String,
    /// What the steps of this call have been asked to read on their way.
    reads: Vec<Value>,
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
    /// Where a press was held back over nothing but doubts, and which.
    doubted: Option<(String, Vec<String>)>,
    /// What was on the page just before the last final press.
    before_press: Option<String>,
    /// When something was last done that may bring up another page.
    stirred: Option<Instant>,
}

/// One step of a way worth taking again.
#[derive(Clone, PartialEq, Debug)]
enum Went {
    Fill(String),
    /// Put in from what the user has saved.
    Saved(String),
    Click(String),
    Key(String),
    Wait,
    Proof(String),
}

/// What an earlier path knew a drop-down to offer.
fn known_options(path: &str, name: &str) -> Option<Vec<String>> {
    let start = format!("{name:?} one of [");
    // A quote mark inside a longer name is not where this one begins.
    let mut found = path.match_indices(&start);
    let (at, _) = found.find(|(at, _)| !path[..*at].ends_with('\\'))?;
    let after = &path[at + start.len()..];
    let (options, _) = after.split_once(']')?;
    Some(options.split(" | ").map(String::from).collect())
}

/// An option without what a path uses for itself. It is still found by it.
fn plain_option(option: &str) -> String {
    let option = option.replace('[', "(").replace(']', ")").replace('|', "/");
    clip(&option, 200)
}

/// `fill "Email", "Phone"; click "Next"; wait`, in the order it was done.
fn tell_way(way: &[Went], lists: &HashMap<String, Vec<String>>) -> String {
    let field = |name: &String| match lists.get(name) {
        Some(options) => {
            let options: Vec<String> = options.iter().map(|o| plain_option(o)).collect();
            format!("{name:?} one of [{}]", options.join(" | "))
        }
        None => format!("{name:?}"),
    };
    let mut out: Vec<String> = Vec::new();
    let (mut filling, mut saved) = (false, false);
    for step in way {
        match step {
            Went::Saved(name) if saved => {
                let last = out.last_mut().expect("one came before");
                *last += &format!(", {name:?}");
            }
            Went::Saved(name) => out.push(format!("saved {name:?}")),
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
        saved = matches!(step, Went::Saved(_));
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

    /// Lets typing, however long, stop when this turn is over.
    fn act_for_turn(&self) {
        let file = self.state.as_ref().map(|dir| dir.join("turn"));
        desktop::act_for(file.map(|file| (file, self.turn.clone().unwrap_or_default())));
    }

    fn note(&self, name: &str, text: &str) {
        if let Some(dir) = &self.state {
            let _ = std::fs::write(dir.join(name), text);
        }
    }

    // ------------------------------------------------------------ seeing

    fn look(&mut self, image: bool, full: bool, find: Option<&str>) -> Vec<Value> {
        self.faced = self.ui.window();
        self.facing = desktop::program(self.faced);
        self.monitor = desktop::monitor();
        let mut text = trace::time("view", || self.ui.view(full, find));
        if trace::may_record(self.faced.0 as isize) {
            trace::event("told", json!({"text": text}));
        }
        let place = self.ui.place();
        if !self.ui.address.is_empty()
            && !self.guided.contains(&place)
            && let Some(path) = home::path(&place)
        {
            // Without what was saved then, it has to be filled in like the rest.
            let path = if self.saved.is_empty() {
                path.replace("saved \"", "fill \"")
            } else {
                path
            };
            text += &format!("path that worked on this site last time: {path}\n");
            self.guided.push(place);
        }
        text += &self.promise();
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
            let picture = desktop::screenshot(self.monitor);
            self.pictured = Some(self.monitor);
            // An empty picture would be refused, and the whole conversation with it.
            if picture.is_empty() {
                text += "there is no picture: no monitor is on\n";
            } else {
                text += &format!("picture: {width}x{height}, x and y refer to it\n");
                content.push(json!({"type": "image", "mimeType": "image/jpeg",
                    "data": STANDARD.encode(picture)}));
            }
        }
        content.insert(0, json!({"type": "text", "text": text}));
        content
    }

    fn to_screen(&self, x: i64, y: i64) -> Result<(i32, i32), String> {
        on_monitor(self.pictured.unwrap_or(self.monitor), x, y)
    }

    /// A picture of one control and what is around it: a tenth of the tokens of the
    /// whole screen, which every later turn would read again.
    fn look_at(&mut self, id: u32) -> Result<Vec<Value>, String> {
        if self.ui.eyes.is_some() {
            return Err("there are no pictures from behind another window".into());
        }
        let mut control = self.ui.find_again(id)?;
        if !control.visible {
            crate::ui::scroll_to(&control);
            sleep(ms(200));
            control = self.ui.find_again(id)?;
        }
        self.monitor = desktop::monitor();
        let around = close_up(control.rect, self.monitor)
            .ok_or_else(|| format!("[{id}] is not on the screen"))?;
        let picture = trace::time("close-up", || desktop::screenshot(around));
        if picture.is_empty() {
            return Err("there is no picture: no monitor is on".into());
        }
        self.pictured = Some(around);
        let (width, height) = desktop::view_size(around);
        let text = format!(
            "[{id}] {:?} and what is around it: {width}x{height}. x and y now refer to this picture alone\n",
            control.name
        );
        Ok(vec![
            json!({"type": "text", "text": text}),
            json!({"type": "image", "mimeType": "image/jpeg", "data": STANDARD.encode(picture)}),
        ])
    }

    /// What `see` gives.
    fn see(&mut self, arguments: &Value) -> (Vec<Value>, bool) {
        self.wait_while_paused();
        let image = arguments["image"].as_bool().unwrap_or(false);
        let pointed = !arguments["el"].is_null();
        if image || pointed {
            let _ = self.take_the_wheel();
        }
        if pointed {
            let seen = self
                .element(arguments)
                .and_then(|id| id.ok_or_else(|| "`el` is a number or a name".to_string()))
                .and_then(|id| self.look_at(id));
            return match seen {
                Ok(content) => (content, false),
                Err(error) => (vec![json!({"type": "text", "text": error})], true),
            };
        }
        // After a failure, what is wanted is nearly always the thing that failed.
        if image
            && let Some(id) = self.sore.take()
            && let Ok(mut content) = self.look_at(id)
        {
            let more = "This is where it went wrong. For the whole screen, ask once more.\n";
            content.push(json!({"type": "text", "text": more}));
            return (content, false);
        }
        let find = arguments["find"].as_str().filter(|f| !squash(f).is_empty());
        (self.look(image, true, find), false)
    }

    // ------------------------------------------------------------ saved answers

    /// The same field of the same page.
    fn slot(&self, name: &str) -> (String, String) {
        (self.ui.address.clone(), saved::plain(name))
    }

    /// Where saved answers are still to go in, in the window of this round.
    fn owed(&self) -> Vec<saved::Place> {
        let front = self.ui.window();
        if self.saved.is_empty() || self.before_press.is_some() || front != self.round {
            return Vec::new();
        }
        let mut owed = saved::places(&self.ui, &self.saved);
        owed.retain(|p| !self.put.contains(&self.slot(&p.name)));
        owed
    }

    /// Tells the model what it need not fill in.
    fn promise(&mut self) -> String {
        let owed = self.owed();
        let new: Vec<_> = owed
            .into_iter()
            .filter(|p| !self.promised.contains(&self.slot(&p.name)))
            .collect();
        if new.is_empty() {
            return String::new();
        }
        for place in &new {
            let slot = self.slot(&place.name);
            self.promised.insert(slot);
        }
        let list: Vec<String> = new
            .iter()
            .map(|p| format!("{:?} = {}", clip(&p.name, 80), clip(&p.answer.value, 60)))
            .collect();
        format!(
            "saved answers, put in by the program with your next step, so leave them out: {}\n",
            list.join("; ")
        )
    }

    /// Notes what the model fills in itself, which goes before what was saved.
    fn note_own(&mut self, steps: &[Value]) {
        if self.saved.is_empty() {
            return;
        }
        let keys = steps.iter().filter_map(|s| s["fields"].as_object());
        for key in keys.flat_map(|f| f.keys()) {
            let number = key.trim_matches(['[', ']']).parse::<u32>().ok();
            let name = match number {
                Some(id) => self.ui.lasting_name(id).or_else(|| {
                    let c = self.ui.controls.get(&id)?;
                    Some(c.name.clone())
                }),
                None => Some(key.clone()),
            };
            if let Some(name) = name {
                self.own.insert(saved::plain(&name));
            }
        }
    }

    /// Puts in the saved answers that this page asks for, once each.
    fn put_in_saved(&mut self) -> Result<(), String> {
        if self.saved.is_empty() || self.before_press.is_some() {
            return Ok(());
        }
        self.ui.refresh();
        let mut wrong = Vec::new();
        // One answer can bring up another question.
        for _ in 0..40 {
            self.wait_while_paused();
            if self.stopped() {
                return Err(TAKEN_OVER.into());
            }
            let mut owed = self.owed().into_iter();
            let own = |p: &saved::Place| {
                let answers = |n: &String| p.answer.is_for(n);
                self.own.contains(&saved::plain(&p.name)) || self.own.iter().any(answers)
            };
            let Some(place) = owed.find(|p| !own(p)) else {
                break;
            };
            let slot = self.slot(&place.name);
            self.put.insert(slot);
            let value = place.answer.as_value();
            show::note(&format!("Saved: {}", clip(&place.name, 60)));
            let result = trace::time("saved", || {
                if place.question {
                    form::fill_named(&mut self.ui, &place.name, &value).and_then(|r| r)
                } else {
                    form::fill(&mut self.ui, place.id, &value)
                }
            });
            match result {
                Ok(()) => self.went(Went::Saved(place.name)),
                Err(error) => {
                    self.sore = Some(place.id);
                    wrong.push(error);
                }
            }
            self.ui.refresh();
        }
        if wrong.is_empty() {
            return Ok(());
        }
        Err(format!(
            "a saved answer did not go in, so see to it yourself: {}",
            wrong.join("; ")
        ))
    }

    /// The control a step means: by number, or by its exact name.
    fn element(&mut self, step: &Value) -> Result<Option<u32>, String> {
        if let Some(id) = whole(&step["el"]).filter(|_| !step["el"].is_string()) {
            let id = u32::try_from(id).map_err(|_| format!("there is no [{id}]"))?;
            return Ok(Some(id));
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
        match (whole(&step["x"]), whole(&step["y"])) {
            (Some(x), Some(y)) => self.to_screen(x, y),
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
            "click" | "double_click" => target
                .filter(|c| pressable(c) && risky(&c.name))
                .filter(|c| !(is_heading_too(&c.name) && self.ui.unfolds(c)))
                .map(press),
            "key" => {
                let combo = text.to_lowercase();
                if let Some(run) = self.would_run(&combo) {
                    Some(run)
                } else if combo.contains("shift") && combo.contains("del") {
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
            // A new line in a terminal is Enter.
            "type" if text.trim_end_matches(' ').contains(['\n', '\r']) => {
                self.typed = text.trim().to_string();
                self.would_run("enter")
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

    /// Enter in a terminal, the Run box or the Start menu runs what was typed.
    fn would_run(&self, combo: &str) -> Option<Threshold> {
        let front = unsafe { GetForegroundWindow() };
        let program = desktop::program(front);
        let typed = clip(&self.typed, 200);
        let runs = if TERMINALS.contains(&program.as_str()) {
            sends(combo) || combo.contains("ctrl+m") || combo.contains("ctrl+j")
        } else {
            let launcher = matches!(program.as_str(), "searchhost" | "startmenuexperiencehost")
                || program == "explorer" && desktop::class(front) == "#32770";
            let typed = typed.to_lowercase();
            let first = typed.split_whitespace().next().unwrap_or("");
            launcher && sends(combo) && (runs_code(&typed) || runs_code(first))
        };
        runs.then(|| Threshold {
            what: format!("run {typed:?} in {program}"),
            habit: None,
        })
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
        self.note("confirm", &std::process::id().to_string());
        show::ask();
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
        // Moving the mouse counts as a takeover again once the hand that answered has
        // let go of it. One that took longer than a moment had stopped the whole list.
        if matches!(answer, Answer::Once | Answer::Always) {
            desktop::until_still(ms(700), ms(6000));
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

    /// While the user is telling us something, their box is in front and not the
    /// window that is being worked in. So nothing is done, nor looked at.
    fn wait_while_paused(&self) {
        let Some(dir) = &self.state else {
            return;
        };
        let pause = dir.join("pause");
        if !pause.exists() {
            return;
        }
        show::note("Paused: you have the word");
        self.note("paused", "");
        trace::time("paused", || {
            while pause.exists() && !self.stopped() {
                sleep(ms(25));
            }
        });
        let _ = std::fs::remove_file(dir.join("paused"));
    }

    /// Nothing is sent with a hole in it. But a page may show an answer that it
    /// does not tell of, or call one wrong that has long been put right. Where
    /// that is possible, the model looks for itself, and its second press counts.
    /// The page has the last word anyway: it does not send with a hole either.
    fn complete(&mut self) -> Result<(), String> {
        self.ui.refresh();
        let settled = self.ui.settled_radios();
        let mut holes: Vec<(u32, String, bool)> = Vec::new();
        for (id, c) in &self.ui.controls {
            let empty = c.value.is_empty() && matches!(c.kind, "edit" | "combobox");
            let wrong = c.invalid && c.is_field() && !settled.contains(id);
            if !(wrong || c.required && empty) {
                continue;
            }
            let list = c.kind == "combobox";
            let answered = !empty || list && self.ui.worn(c).is_some();
            if answered && !wrong {
                continue;
            }
            holes.push((*id, format!("[{id}] {:?}", c.name), answered || list));
        }
        for id in self.ui.open_pairs() {
            holes.push((id, format!("[{id}] Yes or No: neither is on"), true));
        }
        if let Some(line) = self.other_files() {
            holes.push((u32::MAX, line, true));
        }
        holes.sort();
        self.sore = holes
            .first()
            .map(|h| h.0)
            .filter(|id| *id != u32::MAX)
            .or(self.sore);
        if holes.is_empty() {
            self.doubted = None;
            return Ok(());
        }
        let certain = holes.iter().any(|(_, _, doubtful)| !doubtful);
        let list: Vec<String> = holes.into_iter().map(|(_, line, _)| line).collect();
        let named = list.join(", ");
        let here = Some((self.ui.address.clone(), list));
        if certain {
            self.doubted = None;
            return Err(format!("not pressed: still empty or invalid: {named}"));
        }
        if self.doubted == here {
            trace::event(
                "pressed in doubt",
                json!({"fields": here.map(|h| h.1.len())}),
            );
            self.doubted = None;
            return Ok(());
        }
        self.doubted = here;
        Err(format!(
            "not pressed: these look empty or are marked wrong: {named}. Look at each with \
             `see` and `el`: put right what is, and if all do show the right answer, press again"
        ))
    }

    /// A page that shows some document, and not one that this item is to go with.
    /// Hosts put in what they kept from another time, even after ours.
    fn other_files(&self) -> Option<String> {
        let files = self.saved.iter().map(|s| std::path::Path::new(&s.value));
        let files = files.filter(|p| p.is_absolute());
        let name = |p: &std::path::Path| p.file_name().map(|n| squash(&n.to_string_lossy()));
        let ours: Vec<String> = files.filter_map(name).collect();
        if ours.is_empty() {
            return None;
        }
        let words = self.ui.all_words();
        let others: Vec<String> = ui::documents(&words)
            .into_iter()
            .filter(|d| !ours.iter().any(|o| o.ends_with(d.as_str())))
            .collect();
        (!others.is_empty()).then(|| {
            format!(
                "the page shows {}, but this item goes with {}",
                others.join(", "),
                ours.join(", ")
            )
        })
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
        // The page is there by now, and nothing on it has been pressed yet.
        if matches!(action, "fill" | "click" | "key") {
            self.put_in_saved()?;
        }
        self.sore = id;
        let control = match id {
            Some(id) => Some(self.ui.find_again(id)?),
            None => match (whole(&step["x"]), whole(&step["y"])) {
                (Some(x), Some(y)) => {
                    let (x, y) = self.to_screen(x, y)?;
                    self.ui.at(x, y)
                }
                _ => None,
            },
        };
        let points = matches!(
            action,
            "click" | "double_click" | "right_click" | "drag" | "type" | "scroll"
        );
        if let Some(control) = control.as_ref().filter(|_| points) {
            let what = if action == "type" { text } else { "" };
            show::visit(&self.ui, control, what);
        }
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
        if !matches!(
            action,
            "wait" | "read" | "point" | "remember" | "scroll" | "focus" | "finish"
        ) {
            self.stirred = Some(Instant::now());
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
                self.ui.misled = false;
                let (x, y) = match (self.target(step), &control) {
                    (Ok(point), _) => point,
                    (Err(_), Some(control)) if self.ui.misled && action == "click" => {
                        if self.stopped() {
                            return Err(TAKEN_OVER.into());
                        }
                        if !crate::ui::invoke(control) {
                            return Err(format!("{:?} would not act", control.name));
                        }
                        if let Some(id) = id {
                            self.ui.has_answered(id);
                        }
                        return Ok(());
                    }
                    (Err(error), _) => return Err(error),
                };
                desktop::move_to(x, y, Duration::ZERO);
                show::arrive();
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
                let (Some(x), Some(y)) = (whole(&step["to_x"]), whole(&step["to_y"])) else {
                    return Err("drag needs `to_x` and `to_y`".into());
                };
                let from = self.target(step)?;
                desktop::drag(from, self.to_screen(x, y)?, Duration::ZERO);
            }
            "scroll" => {
                let m = self.monitor;
                let middle = ((m.left + m.right) / 2, (m.top + m.bottom) / 2);
                let (x, y) = if control.is_some() {
                    self.target(step)?
                } else {
                    middle
                };
                desktop::move_to(x, y, Duration::ZERO);
                desktop::scroll(whole(&step["amount"]).unwrap_or(-5).clamp(-100, 100) as i32);
            }
            "fill" => return self.fill(step),
            "type" => {
                self.typed = text.trim().to_string();
                self.type_text(step, text)?;
            }
            "key" => {
                let front = unsafe { GetForegroundWindow() };
                desktop::press(text)?;
                // These bring up something else, which what follows is meant for.
                let combo = text.to_lowercase();
                if ["win", "cmd", "meta", "super", "alt+tab", "alt+f4"]
                    .iter()
                    .any(|k| combo.contains(k))
                {
                    let start = Instant::now();
                    while unsafe { GetForegroundWindow() } == front && start.elapsed() < ms(600) {
                        sleep(ms(15));
                    }
                }
            }
            "open" => {
                if text.to_lowercase().contains(".mach9") {
                    return Err("Mach Nine's own settings are the user's to change".into());
                }
                desktop::open(text)?;
            }
            "focus" => {
                go::to(&mut self.ui, text)?;
                let front = self.ui.window();
                if desktop::is_browser(front) {
                    self.see_it_alive(front, ms(400), ms(2500));
                }
            }
            "read" => {
                self.ui.ready(ms(4000), || !self.stopped());
                // A page in a tab that was asleep takes a moment to draw.
                let start = Instant::now();
                self.ui.refresh();
                // The browser around it says enough by itself to look like something.
                let browser = desktop::is_browser(self.ui.window());
                while (self.ui.sparse() || browser && !self.ui.address.contains("://"))
                    && start.elapsed() < ms(1500)
                    && !self.stopped()
                {
                    sleep(ms(60));
                    self.ui.refresh();
                }
                let find = Some(text).filter(|t| !squash(t).is_empty());
                self.ui.page_only = true;
                let read = self.look(false, true, find);
                self.ui.page_only = false;
                self.reads.extend(read);
                return Ok(());
            }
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
                // What the user says during a list already holds for the rest of
                // it, and nobody may be there to answer. The work goes on.
                if self.looping {
                    self.reads.push(json!({"type": "text", "text": "Nothing was kept for later runs, and nobody was asked. What the user said while this list runs holds for this item and all after it. Follow it and go on."}));
                    return Ok(());
                }
                self.note("confirm", &std::process::id().to_string());
                show::ask();
                let answer =
                    overlay::ask("Remember this from now on?", text, None, self.ask_seconds);
                if let Some(dir) = &self.state {
                    let _ = std::fs::remove_file(dir.join("confirm"));
                }
                if answer != Answer::Once {
                    let why = match answer {
                        Answer::Nobody => "Nobody answered, so it was not kept for later.",
                        _ => "The user chose not to keep it for later.",
                    };
                    self.reads.push(json!({"type": "text", "text": format!("{why} That says nothing about the task: do it as the user asked.")}));
                    return Ok(());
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
                let mut text = text.to_string();
                if status == "done" && (self.looping || !text.is_empty()) {
                    text = self.proven(&text)?;
                    if self.looping {
                        self.keep_way(&text);
                    }
                }
                let text = text.as_str();
                if !self.looping && say.is_empty() {
                    return Err("finish needs `say`: what to tell the user".into());
                }
                // Without proof, the reason is all that the user has to go by.
                let text = if self.looping && !text.is_empty() {
                    text
                } else {
                    say
                };
                self.note("outcome", &format!("{status}\t{text}"));
                return Ok(());
            }
            "list" => {
                self.heard_out()?;
                if self.looping {
                    return Err("this is one item of a list already: do it, then `finish`".into());
                }
                let items = step["items"].as_array().map_or(&[][..], Vec::as_slice);
                let items: Vec<&str> = items.iter().filter_map(Value::as_str).collect();
                let fits = |i: &&str| !i.trim().is_empty() && !i.contains('\n');
                if items.len() < 2 || !items.iter().all(fits) {
                    return Err("list needs `items`: two or more, each one line".into());
                }
                if !text.contains("{}") {
                    return Err(
                        "list needs `text`: the task for one item, with {} in its place".into(),
                    );
                }
                self.note("list", &json!({"items": items, "text": text}).to_string());
                self.note(
                    "outcome",
                    &format!("list\t{} to do, each by itself.", items.len()),
                );
                return Ok(());
            }
            other => return Err(format!("unknown step {other:?}")),
        }
        // Aiming waits for things to hold still; this only lets the input land.
        sleep(ms(25));
        Ok(())
    }

    /// Proof has to be there, and has to be new since the last final press. Of several
    /// wordings one is enough, but only right after such a press: nobody saw them
    /// first. Gives back the one that was there.
    fn proven(&mut self, text: &str) -> Result<String, String> {
        let several = either(text).count() > 1;
        let sent = self.before_press.is_some();
        if several && !sent {
            return Err(
                "nothing was sent just now, so give the words that are on the screen".into(),
            );
        }
        let least = if several { 12 } else { 4 };
        let mut wanted: Vec<&str> = either(text).filter(|t| t.len() >= least).collect();
        if wanted.is_empty() {
            return Err("`done` needs proof: words copied from the screen".into());
        }
        let before = self.before_press.clone().unwrap_or_default();
        wanted.retain(|t| !before.contains(&squash(t)));
        if wanted.is_empty() {
            return Err(format!(
                "{text:?} was on the page before it was sent, so it proves nothing"
            ));
        }
        let start = Instant::now();
        loop {
            for one in &wanted {
                // New since the press is what counts, whether or not it is in sight.
                let there =
                    self.ui.shows(one) || sent && self.ui.all_words().contains(&squash(one));
                // Guessed words can be part of the opposite.
                if there && !(several && is_denied(&self.ui.all_words(), &squash(one))) {
                    return Ok(one.to_string());
                }
            }
            if start.elapsed() > ms(2000) || self.stopped() {
                return Err(format!(
                    "{text:?} is not on screen, so it does not prove this is done"
                ));
            }
            sleep(ms(60));
        }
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
            self.wait_while_paused();
            if self.stopped() {
                return Err(TAKEN_OVER.into());
            }
            let id = number(key).unwrap_or(0);
            let name = self.ui.lasting_name(id);
            show::start(&format!("{}/{key}", self.number), key);
            let result = trace::time(&format!("fill [{id}]"), || {
                form::fill(&mut self.ui, id, value)
            });
            show::end(result.is_ok());
            match (result, name) {
                (Err(error), _) => {
                    self.sore = Some(id);
                    wrong.push(error);
                }
                (Ok(()), Some(name)) => self.went(Went::Fill(name)),
                (Ok(()), None) => self.way = None,
            }
        }
        // By name, the topmost that is there comes next. The rest may be waiting
        // for an answer to bring them up, but not for long.
        let mut since = Instant::now();
        while !named.is_empty() {
            self.wait_while_paused();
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
                    show::start(&format!("{}/{key}", self.number), key);
                    let result = form::fill_named(&mut self.ui, key, value);
                    show::end(matches!(result, Ok(Ok(()))));
                    if let Err(error) = result {
                        wrong.push(error);
                    }
                }
                break;
            }
            let (key, value) = named.remove(top);
            show::start(&format!("{}/{key}", self.number), key);
            let result = trace::time(&format!("fill {key:?}"), || {
                form::fill_named(&mut self.ui, key, value)
            });
            show::end(matches!(result, Ok(Ok(()))));
            match result {
                Ok(Ok(())) => self.went(Went::Fill(key.clone())),
                Ok(Err(error)) | Err(error) => {
                    self.sore = match self.ui.named(key) {
                        Named::Control(id) => Some(id),
                        Named::Question(answers) => answers.first().copied(),
                        Named::Several | Named::Nothing => self.sore,
                    };
                    wrong.push(error);
                }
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
            desktop::move_to(x, y, Duration::ZERO);
            show::arrive();
            desktop::click(false, 1);
            sleep(ms(30));
        }
        let before = self.ui.focused();
        if before.as_ref().is_some_and(|c| c.password) {
            return Err("that is a password field: ask the user to fill it in".into());
        }
        let field = before.as_ref().filter(|c| c.kind == "edit");
        let solid = |s: &str| s.split_whitespace().collect::<String>();
        let first = field.and_then(crate::ui::value_now);
        // A long document takes long to read, and one that changes what it is given
        // never holds just that.
        let mut hopeless = first.as_ref().is_none_or(|v| v.len() > 50_000);
        desktop::type_seeing(text, &mut |so_far| {
            let field = field.filter(|_| !hopeless)?;
            let (start, wanted) = (Instant::now(), solid(so_far));
            let mut last = None;
            while start.elapsed() < ms(600) {
                let now = crate::ui::value_now(field)?;
                if solid(&now).contains(&wanted) {
                    return Some(0);
                }
                last = Some(now);
                sleep(ms(5));
            }
            let lost = end_lost(first.as_deref()?, &last?, so_far);
            hopeless = lost.is_none();
            lost
        })?;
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

    /// Whether words are on the page, in sight or not. After a final press,
    /// only what is new since then counts.
    fn is_further_down(&mut self, text: &str) -> bool {
        let words = self.ui.all_words();
        let before = self.before_press.as_deref().unwrap_or("");
        either(text)
            .map(squash)
            .any(|t| !t.is_empty() && words.contains(&t) && !before.contains(&t))
    }

    /// Watches for something without bothering the model.
    fn wait(&mut self, step: &Value, text: &str) -> Result<(), String> {
        let gone = step["gone"].as_bool().unwrap_or(false);
        let most = ms(whole(&step["ms"]).unwrap_or(15_000).clamp(0, 1_800_000) as u64);
        if text.is_empty() {
            self.ui.ready(most, || !self.stopped());
            return Ok(());
        }
        let start = Instant::now();
        // A long page has it, only not in sight. Just after something was done, the next
        // page may have the same words where this one had them, so not at once then.
        let settled = self.stirred.is_none_or(|t| t.elapsed() > ms(4000));
        let mut away: Option<Instant> = None;
        let mut woken = false;
        while start.elapsed() < most {
            self.wait_while_paused();
            if self.stopped() {
                return Err(TAKEN_OVER.into());
            }
            let look = Instant::now();
            let there = if gone {
                self.ui.shows(text)
            } else {
                either(text).any(|t| self.ui.shows(t))
                    || ((settled || start.elapsed() > ms(4000)) && self.is_further_down(text))
            };
            if there && !gone {
                if woken {
                    trace::time("filled after wake", || ());
                }
                return Ok(());
            }
            // The form is gone and the page has long come to rest: it has said what it
            // has to say, in other words than these.
            if !gone && self.before_press.is_some() && start.elapsed() > ms(3000) {
                let quiet = self.ui.ready(ms(300), || !self.stopped());
                self.ui.refresh();
                let form = self.ui.has_form();
                if quiet && !form && self.ui.says_something() {
                    return Err(format!(
                        "{text:?} did not appear, but the form is gone and the page says something else: read it"
                    ));
                }
                let words = self.ui.all_words();
                let before = self.before_press.as_deref().unwrap_or("");
                let (now, at) = ui::complaints(&words);
                if form && now > ui::complaints(before).0 {
                    let from = at.unwrap_or(0).saturating_sub(60);
                    let from = (from..).find(|i| words.is_char_boundary(*i)).unwrap_or(0);
                    return Err(format!(
                        "the page did not take it, and says: {:?}",
                        clip(&words[from..], 240)
                    ));
                }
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
        let state = if away.is_some() && gone {
            "has only just gone, and may come back,"
        } else if gone {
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
        self.act_for_turn();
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
    fn see_it_alive(&mut self, window: HWND, patience: Duration, most: Duration) {
        let start = Instant::now();
        let mut woken = 0;
        while start.elapsed() < most && !self.stopped() {
            self.ui.refresh();
            if self.ui.address.contains("://") {
                return;
            }
            if start.elapsed() > patience * (woken + 1) {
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
        let other = front != mine && !desktop::related(front, mine);
        (other && there.contains(&(front.0 as isize))).then(|| desktop::title(front))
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
        self.act_for_turn();
        // An address, and a place on the desk if it is to have its own window.
        let (address, slot) = match wanted.split_once('\n') {
            Some((address, slot)) => (address.to_string(), slot.parse::<usize>().ok()),
            None => (wanted, None),
        };
        let start = Instant::now();
        let item = std::fs::read_to_string(dir.join("item")).unwrap_or_default();
        self.saved = saved::all(&item);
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
                    trace::time("alive", || self.see_it_alive(window, ms(1500), ms(5000)));
                    self.note("placed", &(window.0 as isize).to_string());
                })
            }
            None => {
                let host = crate::ui::host(&address).unwrap_or_default();
                show::note(&format!("Opening {host}…"));
                desktop::open(&address)
            }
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
                self.round = self.ui.window();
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
        let steps = match steps_of(arguments) {
            Ok(steps) => steps,
            Err(error) => return (vec![json!({"type": "text", "text": error})], true),
        };
        let steps = &steps;
        self.reads.clear();
        self.sore = None;
        self.wait_while_paused();
        self.note_own(steps);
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
        let mut expected = window;
        if !self.facing.is_empty() {
            program = self.facing.clone();
            expected = self.faced;
        }
        desktop::input_was_refused();
        let named = |key: &str| {
            let id = key.trim_matches(['[', ']']).parse::<u32>().ok()?;
            let name = &self.ui.controls.get(&id)?.name;
            (!name.is_empty()).then(|| name.clone())
        };
        let label = self.state.as_ref().map(|dir| dir.join("label"));
        let label = label.and_then(|file| std::fs::read_to_string(file).ok());
        let place = label.map_or(String::new(), |l| format!("{l} · ")) + &self.ui.place();
        show::plan(place, show::steps_of(steps, named));
        for (number, step) in steps.iter().enumerate() {
            self.number = number;
            self.wait_while_paused();
            let action = step["do"].as_str().unwrap_or("?");
            let front = unsafe { GetForegroundWindow() };
            let moving = matches!(
                step["do"].as_str(),
                Some("open" | "focus" | "wait" | "finish" | "read" | "remember")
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
            } else if let (Some(why), false) = (
                pushed_in(expected, &program, front, number == 0, &there),
                moving,
            ) {
                // Never type into a window that pushed itself in front.
                Err(why)
            } else if !moving && action != "point" && desktop::out_of_reach(front) {
                Err(format!(
                    "{program} runs as administrator, and Windows lets no input through to it from here: ask the user to do this part"
                ))
            } else {
                let span = trace::begin(&format!("step {action}"), json!({"number": number + 1}));
                desktop::meant_for((!moving).then(|| (expected, there.clone())));
                let own = action != "fill";
                if own {
                    show::start(&number.to_string(), action);
                }
                let result = self.step(step);
                if own {
                    show::end(result.is_ok());
                }
                let lost = self.ui.lost();
                desktop::meant_for(None);
                let result = match result {
                    // Nothing was found because the window is gone, which is
                    // what the model has to know.
                    Err(error) if lost && !presses(action) => Err(format!(
                        "the window this was for is no longer in front, so nothing more was put in. {error}"
                    )),
                    Ok(()) if desktop::input_was_refused() => Err(
                        "Windows refused the input: the PC is locked, or asks for an administrator"
                            .into(),
                    ),
                    other => other,
                };
                span.end(match &result {
                    Ok(()) => json!("ok"),
                    Err(error) if trace::full() => json!({"error": error}),
                    Err(_) => json!({"error": "see the reply"}),
                });
                result
            };
            // Going somewhere else on purpose makes that this round's window.
            if self.mine.is_some()
                && result.is_ok()
                && matches!(step["do"].as_str(), Some("open" | "focus"))
            {
                self.mine = Some(unsafe { GetForegroundWindow() });
            }
            if step["do"] != "wait" {
                let front = unsafe { GetForegroundWindow() };
                let new = !there.contains(&(front.0 as isize));
                if follows(action, expected, &program, front, new) {
                    expected = front;
                    program = desktop::program(front);
                }
            }
            if let Err(error) = result {
                trace::evidence(if trace::full() { &error } else { action });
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
        show::finish_beat();
        self.wait_while_paused();
        show::note("Looking at what changed…");
        let mut summary = format!("did {done}/{} steps", steps.len());
        if let Some(failure) = &failure {
            summary += &format!("; step {} failed: {failure}", done + 1);
        }
        let mut content = vec![json!({"type": "text", "text": summary})];
        content.append(&mut self.reads);
        let last = steps.last().map(|s| &s["do"]);
        let told = last.is_some_and(|d| *d == "finish" || *d == "read") && failure.is_none();
        if !told {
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
            let image = arguments["image"].as_bool().unwrap_or(false);
            let sore = self.sore.filter(|_| image && failure.is_some());
            content.extend(self.look(image && sore.is_none(), false, None));
            if let Some(Ok(close)) = sore.map(|id| self.look_at(id)) {
                content.extend(close);
            }
        }
        show::note("Claude is thinking…");
        (content, failure.is_some())
    }
}

/// The steps of a call, forgiving a list that was sent as text, or one step
/// that was sent without a list.
fn steps_of(arguments: &Value) -> Result<Vec<Value>, String> {
    let steps = match &arguments["steps"] {
        Value::String(text) => serde_json::from_str(text).unwrap_or(Value::Null),
        other => other.clone(),
    };
    let steps = match steps {
        Value::Array(steps) => steps,
        step @ Value::Object(_) => vec![step],
        _ => return Err("`steps` must be a list of steps".into()),
    };
    match steps.iter().position(|s| !s.is_object()) {
        Some(at) => Err(format!("step {} is not a step: nothing was done", at + 1)),
        None => Ok(steps),
    }
}

/// Whether words are only there to say that it is not so.
fn is_denied(all: &str, wanted: &str) -> bool {
    let mut places = all.match_indices(wanted).peekable();
    places.peek().is_some()
        && places.all(|(at, _)| {
            let before = all[..at].split_whitespace().rev().take(3);
            let mut before = before.map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()));
            before.any(|w| {
                matches!(
                    w,
                    "not" | "never" | "cannot" | "unable" | "failed" | "before" | "once" | "after"
                ) || w.ends_with("n't")
                    || w.ends_with("n’t")
            })
        })
}

/// The wordings of which any will do.
fn either(text: &str) -> impl Iterator<Item = &str> {
    text.split(" | ").map(str::trim).filter(|t| !t.is_empty())
}

fn whole(value: &Value) -> Option<i64> {
    match value {
        Value::Number(n) => n.as_i64().or_else(|| {
            let n = n.as_f64()?.round();
            (n.abs() < 1e9).then_some(n as i64)
        }),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

/// A place in the picture, on the screen. Outside the picture there is nothing
/// that anybody can have meant.
fn on_monitor(monitor: RECT, x: i64, y: i64) -> Result<(i32, i32), String> {
    let (width, height) = desktop::view_size(monitor);
    if !(0..width as i64).contains(&x) || !(0..height as i64).contains(&y) {
        return Err(format!(
            "{x},{y} is outside the picture, which is {width}x{height}"
        ));
    }
    let scale = (monitor.right - monitor.left) as f64 / width as f64;
    Ok((
        monitor.left + (x as f64 * scale) as i32,
        monitor.top + (y as f64 * scale) as i32,
    ))
}

/// The part of the monitor that shows a control with its label and what is said
/// about it, for some 200 tokens.
fn close_up(control: RECT, monitor: RECT) -> Option<RECT> {
    const MOST: (i32, i32) = (600, 280);
    let axis = |from: i32, to: i32, before: i32, after: i32, most: i32, low: i32, high: i32| {
        let size = (to - from + before + after)
            .clamp(most / 2, most)
            .min(high - low);
        let start = (from - before).clamp(low, high - size);
        (start, start + size)
    };
    let m = monitor;
    let (x, y) = (
        (control.left + control.right) / 2,
        (control.top + control.bottom) / 2,
    );
    let there = (m.left..m.right).contains(&x) && (m.top..m.bottom).contains(&y);
    let (left, right) = axis(control.left, control.right, 30, 30, MOST.0, m.left, m.right);
    let (top, bottom) = axis(control.top, control.bottom, 60, 70, MOST.1, m.top, m.bottom);
    there.then_some(RECT {
        left,
        top,
        right,
        bottom,
    })
}

fn presses(action: &str) -> bool {
    matches!(
        action,
        "click" | "double_click" | "right_click" | "key" | "drag"
    )
}

/// Whether the window in front after a step is where the next one belongs.
/// A press may lead somewhere else. Filling in and typing never do: if another
/// window is in front after those, theirs has closed or was pushed aside.
fn follows(action: &str, before: HWND, program: &str, front: HWND, new: bool) -> bool {
    if front == before || desktop::related(front, before) {
        return true;
    }
    let same = || desktop::program(front) == program;
    match action {
        "open" | "focus" | "read" => true,
        _ if presses(action) => new || same() || desktop::is_up(before),
        _ => new && same(),
    }
}

/// Why the window in front is not one that the next step can be meant for.
fn pushed_in(
    expected: HWND,
    program: &str,
    front: HWND,
    first: bool,
    there: &[isize],
) -> Option<String> {
    if front == expected {
        return None;
    }
    let now = desktop::program(front);
    if now != program {
        return Some(format!("{now} came to the front instead of {program}"));
    }
    // The same program. A dialog belongs to its window. But one that was there
    // all along, or that came up since the model last looked, is not what it
    // means, even if the one it does mean has closed.
    let stranger = first || there.contains(&(front.0 as isize));
    (stranger && !desktop::related(front, expected)).then(|| {
        format!(
            "another window of {program} is in front now: {:?}",
            clip(&desktop::title(front), 80)
        )
    })
}

fn pressable(control: &Control) -> bool {
    matches!(control.kind, "button" | "menuitem" | "link")
}

/// Whether a key press can trigger whatever has the focus.
fn sends(combo: &str) -> bool {
    desktop::chords(combo).iter().any(|chord| {
        let last = chord.last().map_or("", String::as_str);
        // Alt+S is how some mail programs send.
        let sends = matches!(last, "enter" | "return" | "space" | "spacebar")
            || last == "s" && chord.iter().any(|k| k == "alt");
        sends && !chord.iter().any(|k| k == "shift")
    })
}

fn risky(name: &str) -> bool {
    risks(name).next().is_some()
}

/// Whether all that is risky about a name are words that are headings as well:
/// "Pay, résumé and odds", "Job post", "Format". What only unfolds something
/// and is called that is no cause for alarm. "Submit" always is.
fn is_heading_too(name: &str) -> bool {
    risks(name).all(|r| HEADINGS_TOO.contains(&r))
}

fn risks(name: &str) -> impl Iterator<Item = &'static str> {
    let words = name
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let padded = format!(" {words} ");
    RISKY
        .iter()
        .copied()
        .filter(move |r| padded.contains(&format!(" {r} ")))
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
            "description": "Read the front window in full: numbered controls and text. `find` searches it, including what is off screen. `el` gives a small picture of one control and what is around it. `image` adds the whole screen, at ten times the cost.",
            "inputSchema": {"type": "object", "properties": {
                "find": {"type": "string"},
                "el": {"type": ["integer", "string"]},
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
                            "do": {"enum": ["fill", "click", "double_click", "right_click", "type", "key", "wait", "open", "focus", "scroll", "drag", "read", "point", "remember", "list", "finish"]},
                            "el": {"type": ["integer", "string"], "description": "control number, or its exact name"},
                            "fields": {"type": "object", "description": "fill: control number (or exact name, or question) to value. Text, true/false, an option's name (also for a group), a list of them, or a full file path for an upload button."},
                            "text": {"type": "string", "description": "type: the text. key: e.g. ctrl+s. wait: words you are sure will appear, or several joined by ' | ' of which any will do, or none to wait until the page is ready. open: app, file or URL. focus: part of the title of a window or a tab, in any program. read: words to look for, or none for the whole window. point: caption. remember: a lasting preference. list: the task for one item, with {}. finish: proof, words quoted from the screen, or the same several as in the wait before it."},
                            "items": {"type": "array", "items": {"type": "string"}, "description": "list: one line for each item"},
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
        pictured: None,
        sore: None,
        saved: Vec::new(),
        round: HWND::default(),
        put: HashSet::new(),
        promised: HashSet::new(),
        own: HashSet::new(),
        state: std::env::var_os("MACH9_DIR").map(PathBuf::from),
        turn: None,
        number: 0,
        ask_seconds: setting("MACH9_ASK_SECONDS", 0) as u32,
        ring: None,
        mine: None,
        facing: String::new(),
        faced: HWND::default(),
        typed: String::new(),
        reads: Vec::new(),
        shown: Vec::new(),
        looping: std::env::var_os("MACH9_LOOP").is_some(),
        acted: Duration::ZERO,
        read_up_to: 0,
        held: Duration::ZERO,
        way: Some(Vec::new()),
        doubted: None,
        guided: Vec::new(),
        before_press: None,
        stirred: None,
    };
    show::open(server.state.clone());
    let mut out = std::io::stdout().lock();
    let (sender, lines) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().split(b'\n').map_while(Result::ok) {
            // One bad byte is no reason to stop listening.
            let _ = sender.send(String::from_utf8_lossy(&line).into_owned());
        }
    });
    loop {
        // Between calls, the front end may ask for a page to be opened.
        let line = match lines.recv_timeout(ms(10)) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => {
                let work = AssertUnwindSafe(|| server.running_start());
                if catch_unwind(work).is_err() {
                    server.note("opened", "the page did not open\n");
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => {
                trace::event("nobody is asking any more", json!({}));
                break;
            }
        };
        let Ok(message) = serde_json::from_str::<Value>(&line) else {
            trace::event("not json", json!({"length": line.len()}));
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
                server.note("working", "");
                let name = params["name"].as_str().unwrap_or("?");
                let span = trace::begin(&format!("call {name}"), trace::bare(arguments));
                let work = AssertUnwindSafe(|| match params["name"].as_str() {
                    Some("see") => server.see(arguments),
                    Some("act") => server.act(arguments),
                    _ => (vec![json!({"type": "text", "text": "unknown tool"})], true),
                });
                // Whatever goes wrong in one call, the next one gets its chance.
                let (content, failed) = catch_unwind(work).unwrap_or_else(|_| {
                    let text = "Mach Nine itself failed at that. Look again, and go another way";
                    (vec![json!({"type": "text", "text": text})], true)
                });
                let size: usize = content
                    .iter()
                    .map(|c| c["text"].as_str().map_or(0, str::len))
                    .sum();
                let pictures = content.iter().filter(|c| c["type"] == "image").count();
                span.end(json!({"failed": failed, "characters": size, "pictures": pictures}));
                if let Some(dir) = &server.state {
                    let _ = std::fs::remove_file(dir.join("working"));
                }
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

/// How many UTF-16 units of the end of what was typed are missing from a field, if
/// that is all that is wrong with it.
fn end_lost(before: &str, now: &str, typed: &str) -> Option<usize> {
    let plain = |s: &str| desktop::one_line_end(s).replace('\u{a0}', " ");
    let (before, now, typed) = (plain(before), plain(now), plain(typed));
    let came = now.chars().count().checked_sub(before.chars().count())?;
    let all = typed.chars().count();
    let there: String = typed.chars().take(came).collect();
    let missing: String = typed.chars().skip(came).collect();
    (came < all && now.contains(&there)).then(|| missing.encode_utf16().count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_close_up_holds_the_control_and_stays_small_and_on_the_monitor() {
        let rect = |left, top, right, bottom| RECT {
            left,
            top,
            right,
            bottom,
        };
        let m = rect(-1920, 0, 0, 1080);
        for c in [
            rect(-1900, 10, -1400, 50),
            rect(-30, 1060, -5, 1078),
            rect(-1200, 500, -1180, 520),
            rect(-1920, 0, 0, 1080),
        ] {
            let r = close_up(c, m).unwrap();
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            assert!(w <= 600 && h <= 280 && w * h / 750 < 230, "{w}x{h}");
            assert!(r.left >= m.left && r.right <= m.right && r.top >= 0 && r.bottom <= 1080);
            if c.right - c.left < 540 {
                assert!(
                    r.left <= c.left
                        && r.right >= c.right
                        && r.top <= c.top
                        && r.bottom >= c.bottom
                );
            }
        }
        assert!(close_up(rect(10, 10, 20, 20), m).is_none());
    }

    #[test]
    fn words_that_say_the_opposite_are_no_proof() {
        let all = |s: &str| is_denied(s, "successfully submitted");
        assert!(all(
            "your application was not successfully submitted. try again"
        ));
        assert!(all("once successfully submitted, you hear from us"));
        assert!(all("it wasn't successfully submitted"));
        assert!(!all("your application was successfully submitted"));
        assert!(!all("not yet? it was successfully submitted"));
        assert!(!all("nothing of the kind"));
    }

    #[test]
    fn a_path_tells_saved_answers_apart() {
        let way = [
            Went::Saved("Email".into()),
            Went::Saved("Phone".into()),
            Went::Fill("Why us?".into()),
            Went::Click("Submit".into()),
        ];
        assert_eq!(
            tell_way(&way, &HashMap::new()),
            r#"saved "Email", "Phone"; fill "Why us?"; click "Submit""#
        );
    }

    #[test]
    fn only_a_lost_end_is_typed_again() {
        for (before, now, typed, lost) in [
            ("one", "one\rsecond ", "\nsecond line, ", Some(6)),
            ("one", "one", "ab🎉", Some(4)),
            ("one end", "one ab end", "ab cd", Some(2)),
            ("one", "one ab", " ab", None),
            ("one", "one acd", " abcd", None),
            ("selected", "ab", "abcd", None),
            ("", "Ab", "abc", None),
        ] {
            assert_eq!(end_lost(before, now, typed), lost, "{now:?} {typed:?}");
        }
    }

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
    fn only_words_that_are_headings_too_may_be_let_off() {
        for name in ["Pay, résumé and odds", "Job post", "Format"] {
            assert!(risky(name) && is_heading_too(name), "{name}");
        }
        for name in ["Submit", "Delete post", "Place order", "Pay and submit"] {
            assert!(risky(name) && !is_heading_too(name), "{name}");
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
    fn a_way_tells_what_every_list_offers_whatever_that_is() {
        crate::chance::often(3000, |c| {
            let names: Vec<String> = (0..1 + c.below(4))
                .map(|i| format!("{i} {}", c.text(4)))
                .collect();
            let mut lists = HashMap::new();
            for name in &names {
                let options: Vec<String> = (0..1 + c.below(4))
                    .map(|i| format!("{i}{}", c.text(3)))
                    .collect();
                lists.insert(name.clone(), options);
            }
            let way: Vec<Went> = names.iter().cloned().map(Went::Fill).collect();
            let told = tell_way(&way, &lists);
            for name in &names {
                let known = known_options(&told, name).expect(&told);
                assert_eq!(known.len(), lists[name].len(), "{told}");
                for (known, real) in known.iter().zip(&lists[name]) {
                    assert_eq!(*known, plain_option(real), "{told}");
                }
            }
        });
    }

    #[test]
    fn no_step_however_mangled_breaks_the_reading_of_it() {
        crate::chance::often(3000, |c| {
            let step = json!({"do": c.text(2), "el": c.text(2), "text": c.text(4), "x": c.text(1), "ms": c.text(1)});
            let text = step.to_string();
            let cut: String = text
                .chars()
                .take(c.below(text.chars().count() + 1))
                .collect();
            let _ = steps_of(&json!({"steps": cut}));
            assert_eq!(
                steps_of(&json!({"steps": format!("[{text}]")})),
                Ok(vec![step.clone()])
            );
            let _ = (
                whole(&step["x"]),
                risky(&c.text(4)),
                runs_code(&c.text(4)),
                sends(&c.text(4)),
            );
        });
    }

    #[test]
    fn what_a_list_offers_is_not_forgotten_by_the_next_round() {
        let quoted = r#"fill "The \"Pet" one of [a | b], "Pet" one of [c]"#;
        assert_eq!(known_options(quoted, "Pet"), Some(vec!["c".to_string()]));
        let path = r#"fill "City", "Gender" one of [Male | Decline (he/him)], "Pet"; wait"#;
        let known = known_options(path, "Gender").unwrap();
        assert_eq!(known, ["Male", "Decline (he/him)"]);
        assert!(known_options(path, "City").is_none() && known_options(path, "Pet").is_none());
    }

    #[test]
    fn enter_and_space_can_send_but_shift_enter_cannot() {
        assert!(sends("enter") && sends("ctrl+enter") && sends("space"));
        assert!(!sends("shift+enter") && !sends("tab") && !sends("ctrl+s"));
        // However it is written, and wherever in a row of keys it stands.
        for combo in [
            "Enter",
            "ctrl + enter",
            "tab tab enter",
            "enter tab",
            "alt+s",
            "spacebar",
        ] {
            assert!(sends(combo), "{combo}");
        }
        assert!(!sends("") && !sends("ctrl+alt+shift+s") && !sends("alt+down"));
    }

    #[test]
    fn steps_are_taken_however_they_come_but_never_by_halves() {
        let one = json!({"do": "wait"});
        for steps in [json!([one]), json!(one), json!("[{\"do\": \"wait\"}]")] {
            assert_eq!(steps_of(&json!({"steps": steps})), Ok(vec![one.clone()]));
        }
        for wrong in [
            json!(null),
            json!(3),
            json!("wait"),
            json!([one, "wait"]),
            json!([null]),
        ] {
            assert!(steps_of(&json!({"steps": wrong})).is_err(), "{wrong}");
        }
        assert!(steps_of(&json!({})).is_err() && steps_of(&json!(null)).is_err());
        assert_eq!(steps_of(&json!({"steps": []})), Ok(vec![]));
    }

    #[test]
    fn numbers_are_whole_and_places_are_in_the_picture() {
        for (value, number) in [
            (json!(3), Some(3)),
            (json!(3.4), Some(3)),
            (json!(" 12 "), Some(12)),
            (json!(-5), Some(-5)),
            (json!(1e300), None),
            (json!("x"), None),
            (json!(null), None),
            (json!(true), None),
        ] {
            assert_eq!(whole(&value), number, "{value}");
        }
        // A second monitor, left of the first and twice as wide as the picture.
        let monitor = RECT {
            left: -2732,
            top: 100,
            right: 0,
            bottom: 1636,
        };
        assert_eq!(on_monitor(monitor, 0, 0), Ok((-2732, 100)));
        assert_eq!(on_monitor(monitor, 1365, 767), Ok((-2, 1634)));
        for (x, y) in [(1366, 0), (0, 768), (-1, 5), (5, -1), (i64::MAX, 0)] {
            assert!(on_monitor(monitor, x, y).is_err(), "{x},{y}");
        }
        assert!(on_monitor(RECT::default(), 0, 0).is_err());
    }
}
