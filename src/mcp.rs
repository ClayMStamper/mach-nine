//! A two-tool MCP server over stdio: `see` the desktop and `act` on it.
//!
//! The model says what should be true; this makes it so, checks it, and
//! speaks up only when it cannot. See PATTERNS.md.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::overlay::{self, Answer};
use crate::ui::{Control, Ui, clip, squash};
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
    /// The program the model last saw. Input meant for it goes nowhere else.
    facing: String,
    /// Thumbnail of the last picture the model was given.
    shown: Vec<u8>,
    acted: Duration,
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
        self.facing = desktop::program(unsafe { GetForegroundWindow() });
        self.monitor = desktop::monitor();
        let mut text = trace::time("view", || self.ui.view(full, find));
        // Custom-drawn programs say almost nothing, so fall back to pixels.
        let image = image || (find.is_none() && self.ui.sparse());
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

    /// Where a step points: a control that has just been proved, or a spot.
    fn target(&mut self, step: &Value) -> Result<(i32, i32), String> {
        if let Some(id) = step["el"].as_u64() {
            return self.ui.aim(id as u32);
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

    // ------------------------------------------------------------ acting

    fn step(&mut self, step: &Value) -> Result<(), String> {
        let action = step["do"].as_str().ok_or("missing `do`")?;
        let text = step["text"].as_str().unwrap_or("");
        let control = match step["el"].as_u64() {
            Some(id) => Some(self.ui.find_again(id as u32)?),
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
            }
            self.consent(asked)?;
            self.note("pressed", "");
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
            "wait" => return self.wait(step, text),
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
                let status = step["status"].as_str().unwrap_or("");
                if !matches!(status, "done" | "empty" | "failed" | "ask") {
                    return Err("finish needs `status`: done, empty, failed or ask".into());
                }
                if status == "done" && (text.trim().len() < 4 || !self.ui.shows(text)) {
                    return Err(format!(
                        "{text:?} is not on screen, so it does not prove this is done"
                    ));
                }
                self.note("outcome", &format!("{status}\t{text}"));
                return Ok(());
            }
            other => return Err(format!("unknown step {other:?}")),
        }
        // Aiming waits for things to hold still; this only lets the input land.
        sleep(ms(25));
        Ok(())
    }

    fn fill(&mut self, step: &Value) -> Result<(), String> {
        let fields = step["fields"].as_object().ok_or("fill needs `fields`")?;
        let mut wrong = Vec::new();
        // Top to bottom, as a person would: one answer can reveal the next field.
        let mut fields: Vec<(&String, &Value)> = fields.iter().collect();
        fields.sort_by_key(|(key, _)| key.trim_matches(['[', ']']).parse::<u32>().unwrap_or(0));
        for (key, value) in fields.iter().copied() {
            if self.stopped() {
                return Err(TAKEN_OVER.into());
            }
            let result = match key.trim_matches(['[', ']']).parse() {
                Ok(id) => trace::time(&format!("fill [{id}]"), || {
                    form::fill(&mut self.ui, id, value)
                }),
                Err(_) => Err(format!("{key:?} is not a control number")),
            };
            if let Err(error) = result {
                wrong.push(error);
            }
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

    /// Runs steps in order and stops at the first that fails.
    fn act(&mut self, arguments: &Value) -> (Vec<Value>, bool) {
        let Some(steps) = arguments["steps"].as_array() else {
            return (
                vec![json!({"type": "text", "text": "`steps` is missing"})],
                true,
            );
        };
        let window = unsafe { GetForegroundWindow() };
        let before = if self.ui.sparse() {
            busy::look()
        } else {
            Vec::new()
        };
        let mut done = 0;
        let mut failure = None;
        self.turn = self.allowed();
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
            let result = if self.stopped() {
                Err(TAKEN_OVER.to_string())
            } else if front != program && !moving {
                // Never type into a window that pushed itself in front.
                Err(format!("{front} came to the front instead of {program}"))
            } else {
                trace::time(&format!("step {}", step["do"]), || self.step(step))
            };
            if step["do"] != "wait" {
                program = desktop::program(unsafe { GetForegroundWindow() });
            }
            if let Err(error) = result {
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
                            "el": {"type": "integer", "description": "control number"},
                            "fields": {"type": "object", "description": "fill: control number to value. Text, true/false, an option's name (also for a group), or a full file path for an upload button."},
                            "text": {"type": "string", "description": "type: the text. key: e.g. ctrl+s. wait: words you are sure will appear, or none to wait until the page is ready. open: app, file or URL. focus: part of a window title. point: caption. remember: a lasting preference. finish: proof, quoted from the screen."},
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
        facing: String::new(),
        shown: Vec::new(),
        acted: Duration::ZERO,
    };
    let mut out = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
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
                        let find = arguments["find"].as_str().filter(|f| !squash(f).is_empty());
                        (server.look(image, true, find), false)
                    }
                    Some("act") => server.act(arguments),
                    _ => (vec![json!({"type": "text", "text": "unknown tool"})], true),
                };
                server.acted += start.elapsed();
                server.note("acted", &server.acted.as_millis().to_string());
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
    fn enter_and_space_can_send_but_shift_enter_cannot() {
        assert!(sends("enter") && sends("ctrl+enter") && sends("space"));
        assert!(!sends("shift+enter") && !sends("tab") && !sends("ctrl+s"));
    }
}
