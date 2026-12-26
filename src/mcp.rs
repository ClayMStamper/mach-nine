//! A two-tool MCP server over stdio: `see` the desktop and `act` on it.
//!
//! The speed comes from `act`: it takes a whole list of steps and returns the
//! resulting screen, so one model turn does what would otherwise take ten.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::thread::sleep;
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use windows::Win32::Foundation::RECT;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

use crate::{desktop, overlay};

/// Words on a button that make a click worth a second look.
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
];

const TAKEN_OVER: &str = "the user took over. Stop now and say where you got to.";

/// Programs that can run anything at all.
const SHELLS: &[&str] = &["cmd", "powershell", "pwsh", "wt", "regedit", "bash", "wsl"];

/// What the model last saw. Its coordinates are relative to this.
struct View {
    monitor: RECT,
    elements: Vec<desktop::Element>,
}

impl View {
    /// From a point in the picture to a point on the screen.
    fn to_screen(&self, x: i64, y: i64) -> (i32, i32) {
        let (width, _) = desktop::view_size(self.monitor);
        let scale = (self.monitor.right - self.monitor.left) as f64 / width as f64;
        (
            self.monitor.left + (x as f64 * scale) as i32,
            self.monitor.top + (y as f64 * scale) as i32,
        )
    }

    fn to_view(&self, x: i32, y: i32) -> (i32, i32) {
        let (width, _) = desktop::view_size(self.monitor);
        let scale = width as f64 / (self.monitor.right - self.monitor.left) as f64;
        (
            ((x - self.monitor.left) as f64 * scale) as i32,
            ((y - self.monitor.top) as f64 * scale) as i32,
        )
    }
}

struct Server {
    ui: desktop::Ui,
    view: View,
    /// Shared with the front end: the `turn` and `confirm` files.
    state: Option<PathBuf>,
    /// The turn the current batch of steps belongs to.
    turn: Option<String>,
    glide: Duration,
    ring: Option<overlay::Overlay>,
}

impl Server {
    /// The front end names the turn that may act, and removes it to stop us.
    fn allowed(&self) -> Option<String> {
        std::fs::read_to_string(self.state.as_ref()?.join("turn")).ok()
    }

    fn stopped(&self) -> bool {
        self.state.is_some() && (self.turn.is_none() || self.allowed() != self.turn)
    }

    /// Glides to a point, unless the user takes over on the way.
    fn reach(&self, x: i32, y: i32) -> Result<(), String> {
        desktop::move_to(x, y, self.glide);
        if self.stopped() {
            return Err(TAKEN_OVER.into());
        }
        Ok(())
    }

    /// Takes a fresh view and describes it as MCP content blocks.
    fn look(&mut self, image: bool) -> Vec<Value> {
        let monitor = desktop::monitor();
        self.view = View {
            monitor,
            elements: self.ui.elements(monitor),
        };
        let front = unsafe { GetForegroundWindow() };
        let others: Vec<String> = desktop::windows()
            .into_iter()
            .filter(|(w, _)| *w != front)
            .map(|(_, t)| t)
            .take(12)
            .collect();
        let (width, height) = desktop::view_size(monitor);
        let mut text = format!(
            "window: {}\nother windows: {}\nview: {width}x{height}\n",
            desktop::title(front),
            others.join(" | ")
        );
        for (i, e) in self.view.elements.iter().enumerate() {
            let (x, y) = self.view.to_view(e.x, e.y);
            text += &format!("[{}] {} {:?}", i + 1, e.kind, e.name);
            if !e.value.is_empty() {
                text += &format!(" ={:?}", e.value);
            }
            text += &format!(" @{x},{y}\n");
        }
        // Custom-drawn apps expose almost nothing, so fall back to pixels.
        let image = image || self.view.elements.len() < 6;
        let mut content = vec![json!({"type": "text", "text": text})];
        if image {
            let jpeg = desktop::screenshot(monitor);
            content.push(
                json!({"type": "image", "data": STANDARD.encode(jpeg), "mimeType": "image/jpeg"}),
            );
        }
        content
    }

    /// The screen point a step refers to, if it refers to one.
    fn target(&self, step: &Value) -> Result<Option<(i32, i32)>, String> {
        if let Some(number) = step["el"].as_u64() {
            let element = (number as usize)
                .checked_sub(1)
                .and_then(|i| self.view.elements.get(i))
                .ok_or_else(|| format!("there is no element {number} in the latest view"))?;
            return Ok(Some((element.x, element.y)));
        }
        Ok(match (step["x"].as_i64(), step["y"].as_i64()) {
            (Some(x), Some(y)) => Some(self.view.to_screen(x, y)),
            _ => None,
        })
    }

    /// Why this step needs the user's say-so, if it does.
    fn risk(&self, action: &str, step: &Value, target: Option<(i32, i32)>) -> Option<String> {
        if let Some(why) = step["confirm"].as_str().filter(|s| !s.is_empty()) {
            return Some(why.to_string());
        }
        let text = step["text"].as_str().unwrap_or("").to_lowercase();
        match action {
            "click" | "double_click" => {
                let (kind, name) = match step["el"].as_u64() {
                    Some(n) => {
                        let e = self.view.elements.get((n as usize).checked_sub(1)?)?;
                        (e.kind, e.name.clone())
                    }
                    None => self.ui.at(target?.0, target?.1)?,
                };
                (matches!(kind, "button" | "menuitem" | "link") && risky(&name))
                    .then(|| format!("click the {kind} {name:?}"))
            }
            "key" if text.contains("shift") && text.contains("del") => {
                Some("permanently delete with Shift+Delete".to_string())
            }
            "open" if runs_code(&text) => Some(format!("open {text}")),
            _ => None,
        }
    }

    /// Blocks on a dialog. The model cannot click it: this server is the only
    /// way it has to click anything, and it is busy waiting.
    fn confirm(&self, what: &str) -> Result<(), String> {
        let flag = self.state.as_ref().map(|dir| dir.join("confirm"));
        if let Some(flag) = &flag {
            let _ = std::fs::write(flag, "");
        }
        let previous = unsafe { GetForegroundWindow() };
        let answer = unsafe {
            MessageBoxW(
                None,
                &HSTRING::from(format!(
                    "Claude wants to:\n\n{what}\n\nOK allows it. Cancel blocks it."
                )),
                w!("Mach Nine"),
                MB_OKCANCEL | MB_DEFBUTTON2 | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND,
            )
        };
        desktop::activate(previous);
        // Time to let go of the mouse before moving it counts as a takeover.
        sleep(Duration::from_millis(1000));
        if let Some(flag) = &flag {
            let _ = std::fs::remove_file(flag);
        }
        if answer == IDOK {
            Ok(())
        } else {
            Err(format!(
                "the user blocked this: {what}. Do not try it another way."
            ))
        }
    }

    fn step(&mut self, step: &Value) -> Result<(), String> {
        let action = step["do"].as_str().ok_or("missing `do`")?;
        let text = step["text"].as_str().unwrap_or("");
        let target = self.target(step)?;
        if let Some(why) = self.risk(action, step, target) {
            self.confirm(&why)?;
        }
        let need = || target.ok_or_else(|| format!("{action} needs `el`, or `x` and `y`"));
        match action {
            "click" | "double_click" | "right_click" => {
                let (x, y) = need()?;
                self.reach(x, y)?;
                let times = if action == "double_click" { 2 } else { 1 };
                desktop::click(action == "right_click", times);
            }
            "drag" => {
                let (Some(x), Some(y)) = (step["to_x"].as_i64(), step["to_y"].as_i64()) else {
                    return Err("drag needs `to_x` and `to_y`".into());
                };
                desktop::drag(need()?, self.view.to_screen(x, y), self.glide);
            }
            "scroll" => {
                let m = self.view.monitor;
                let (x, y) = target.unwrap_or(((m.left + m.right) / 2, (m.top + m.bottom) / 2));
                self.reach(x, y)?;
                desktop::scroll(step["amount"].as_i64().unwrap_or(-3).clamp(-100, 100) as i32);
            }
            "type" => {
                if self.ui.password_focused() {
                    return Err("that is a password field: ask the user to fill it in".into());
                }
                desktop::type_text(text, || !self.stopped());
            }
            "key" => desktop::press(text)?,
            "open" => desktop::open(text)?,
            "focus" => desktop::focus(text)?,
            "wait" => {
                let ms = step["ms"].as_u64().unwrap_or(500).min(10_000);
                let until = Instant::now() + Duration::from_millis(ms);
                while Instant::now() < until && !self.stopped() {
                    sleep(Duration::from_millis(50));
                }
            }
            "point" => {
                let (x, y) = need()?;
                self.ring = Some(overlay::ring(x, y, text, Duration::from_secs(8)));
            }
            other => return Err(format!("unknown step {other:?}")),
        }
        if !matches!(action, "wait" | "point") {
            desktop::settle(Duration::from_millis(1500));
        }
        Ok(())
    }

    /// Runs steps in order and stops at the first that fails.
    fn act(&mut self, arguments: &Value) -> (Vec<Value>, bool) {
        let Some(steps) = arguments["steps"].as_array() else {
            return (
                vec![json!({"type": "text", "text": "`steps` is missing"})],
                true,
            );
        };
        let mut done = 0;
        let mut failure = None;
        self.turn = self.allowed();
        for step in steps {
            if self.stopped() {
                failure = Some(TAKEN_OVER.into());
                break;
            }
            if let Err(error) = self.step(step) {
                failure = Some(error);
                break;
            }
            done += 1;
        }
        let mut summary = format!("did {done}/{} steps", steps.len());
        let failed = failure.is_some();
        if let Some(failure) = failure {
            summary += &format!("; step {} failed: {failure}", done + 1);
        }
        let mut content = vec![json!({"type": "text", "text": summary})];
        content.extend(self.look(arguments["image"].as_bool().unwrap_or(false)));
        (content, failed)
    }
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
            "description": "List the windows and the controls on screen. Set image for a screenshot too.",
            "inputSchema": {
                "type": "object",
                "properties": {"image": {"type": "boolean"}}
            }
        },
        {
            "name": "act",
            "description": "Run steps in order, then return the new view. Put every step you can predict in one call.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "steps": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "do": {"enum": ["click", "double_click", "right_click", "drag", "scroll", "type", "key", "open", "focus", "wait", "point"]},
                                "el": {"type": "integer", "description": "element number from the latest view"},
                                "x": {"type": "integer", "description": "view pixels, when no el fits"},
                                "y": {"type": "integer"},
                                "to_x": {"type": "integer", "description": "drag end"},
                                "to_y": {"type": "integer"},
                                "text": {"type": "string", "description": "type: the text. key: e.g. ctrl+s. open: app, file or URL. focus: part of a window title. point: caption."},
                                "amount": {"type": "integer", "description": "scroll notches, negative is down"},
                                "ms": {"type": "integer", "description": "wait"},
                                "confirm": {"type": "string", "description": "set when the step sends, deletes, buys or is hard to undo: say what it will do"}
                            },
                            "required": ["do"]
                        }
                    },
                    "image": {"type": "boolean"}
                },
                "required": ["steps"]
            }
        }
    ])
}

pub fn serve() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let glide = std::env::var("MACH9_MOUSE_MS")
        .ok()
        .and_then(|v| v.parse().ok());
    let mut server = Server {
        ui: desktop::Ui::new().expect("Windows UI Automation is unavailable"),
        view: View {
            monitor: desktop::monitor(),
            elements: Vec::new(),
        },
        state: std::env::var_os("MACH9_DIR").map(PathBuf::from),
        turn: None,
        glide: Duration::from_millis(glide.unwrap_or(60)),
        ring: None,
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
        let result = match message["method"].as_str() {
            Some("initialize") => json!({
                "protocolVersion": params["protocolVersion"],
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "mach9", "version": env!("CARGO_PKG_VERSION")}
            }),
            Some("ping") => json!({}),
            Some("tools/list") => json!({"tools": tools()}),
            Some("tools/call") => {
                let arguments = &params["arguments"];
                let (content, failed) = match params["name"].as_str() {
                    Some("see") => {
                        let image = arguments["image"].as_bool().unwrap_or(false);
                        (server.look(image), false)
                    }
                    Some("act") => server.act(arguments),
                    _ => (vec![json!({"type": "text", "text": "unknown tool"})], true),
                };
                json!({"content": content, "isError": failed})
            }
            _ => {
                let error = json!({"code": -32601, "message": "method not found"});
                let _ = writeln!(
                    out,
                    "{}",
                    json!({"jsonrpc": "2.0", "id": id, "error": error})
                );
                let _ = out.flush();
                continue;
            }
        };
        let _ = writeln!(
            out,
            "{}",
            json!({"jsonrpc": "2.0", "id": id, "result": result})
        );
        let _ = out.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn risky_names_match_whole_words_only() {
        assert!(risky("Send"));
        assert!(risky("Delete (Del)"));
        assert!(risky("Place order"));
        assert!(!risky("Sender details"));
        assert!(!risky("Postpone"));
        assert!(!risky("Seven"));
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
    fn view_coordinates_scale_with_the_monitor() {
        let view = View {
            monitor: RECT {
                left: -2732,
                top: 0,
                right: 0,
                bottom: 1536,
            },
            elements: Vec::new(),
        };
        assert_eq!(view.to_screen(683, 384), (-1366, 768));
        assert_eq!(view.to_view(-1366, 768), (683, 384));
    }
}
