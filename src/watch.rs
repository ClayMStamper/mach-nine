//! Show it once: watches the user do something by hand and writes it down by
//! name, for `--like` to do again with other details.
//!
//! It does not log keys. It notes what a field held before and after, the
//! controls that were pressed, and shortcuts. Password fields are never read.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, Control, Ui, clip};
use crate::{desktop, home, overlay};

enum Deed {
    Click(POINT, bool),
    Key(String),
    Done,
}

static DEEDS: OnceLock<Sender<Deed>> = OnceLock::new();

/// Tests have no hands of their own.
fn counts(injected: bool) -> bool {
    static ALL: OnceLock<bool> = OnceLock::new();
    !injected || *ALL.get_or_init(|| std::env::var_os("MACH9_WATCH_ALL").is_some())
}

fn note(deed: Deed) {
    if let Some(deeds) = DEEDS.get() {
        let _ = deeds.send(deed);
    }
}

unsafe extern "system" fn on_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if code >= 0 {
            let mouse = &*(l.0 as *const MSLLHOOKSTRUCT);
            let right = w.0 as u32 == WM_RBUTTONDOWN;
            if (right || w.0 as u32 == WM_LBUTTONDOWN) && counts(mouse.flags & LLMHF_INJECTED != 0)
            {
                note(Deed::Click(mouse.pt, right));
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

/// A shortcut or a key that does something. Plain typing is not looked at.
fn shortcut(key: VIRTUAL_KEY) -> Option<String> {
    let down = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) } < 0;
    let (ctrl, alt, shift) = (down(VK_CONTROL), down(VK_MENU), down(VK_SHIFT));
    let win = down(VK_LWIN) || down(VK_RWIN);
    let name = match key {
        VK_RETURN => "enter".to_string(),
        VK_ESCAPE => "escape".into(),
        VK_DELETE if ctrl || shift => "delete".into(),
        k if (VK_F1.0..=VK_F12.0).contains(&k.0) => format!("f{}", k.0 - VK_F1.0 + 1),
        // AltGr is Ctrl and Alt together, and types ordinary letters.
        k if (win || ctrl != alt) && (b'0' as u16..=b'Z' as u16).contains(&k.0) => {
            (k.0 as u8 as char).to_lowercase().to_string()
        }
        _ => return None,
    };
    let mut combo = String::new();
    for (held, part) in [
        (ctrl, "ctrl+"),
        (alt, "alt+"),
        (shift, "shift+"),
        (win, "win+"),
    ] {
        if held {
            combo += part;
        }
    }
    Some(combo + &name)
}

unsafe extern "system" fn on_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let pressed = w.0 as u32 == WM_KEYDOWN || w.0 as u32 == WM_SYSKEYDOWN;
        if code >= 0 && pressed {
            let key = &*(l.0 as *const KBDLLHOOKSTRUCT);
            if counts(key.flags.0 & LLKHF_INJECTED.0 != 0)
                && let Some(combo) = shortcut(VIRTUAL_KEY(key.vkCode as u16))
            {
                note(Deed::Key(combo));
            }
        }
        CallNextHookEx(None, code, w, l)
    }
}

fn hook() {
    thread::spawn(|| unsafe {
        let modifiers = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
        if RegisterHotKey(None, 1, modifiers, '9' as u32).is_err() {
            eprintln!("Ctrl+Alt+9 is taken by another program; press Ctrl+C to give up instead.");
        }
        let _keys = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), None, 0);
        let _mouse = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), None, 0);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if message.message == WM_HOTKEY {
                note(Deed::Done);
            }
        }
    });
}

/// A field the user is in, and what it held when they came to it.
struct Field {
    control: Control,
    label: String,
    before: String,
    now: String,
}

struct Watcher {
    ui: Ui,
    lines: Vec<String>,
    place: String,
    title: String,
    field: Option<Field>,
    /// What each field held when it was first seen, or last written down.
    held: HashMap<String, String>,
    /// What was under the pointer just before it was pressed: by the time a
    /// click is looked into, it may have taken the page away.
    hover: Option<(POINT, Option<Control>, Option<String>)>,
}

impl Watcher {
    fn write(&mut self, line: String) {
        // The latest word on a field is the one that counts.
        let subject = |l: &str| {
            l.strip_prefix("set ")
                .and_then(|l| l.split("\" to ").next().map(String::from))
        };
        if let (Some(last), Some(new)) = (self.lines.last(), subject(&line))
            && subject(last).as_ref() == Some(&new)
        {
            self.lines.pop();
        }
        println!("  {line}");
        self.lines.push(line);
    }

    fn look_around(&mut self) {
        self.ui.refresh();
        for control in self.ui.controls.values() {
            if matches!(control.kind, "edit" | "combobox") && !control.password {
                let held = self.held.entry(control.name.clone());
                held.or_insert_with(|| control.value.clone());
            }
        }
        let window = unsafe { GetForegroundWindow() };
        let title = desktop::title(window);
        if title.is_empty() || title == self.title {
            return;
        }
        self.title = title.clone();
        let place = self.ui.place();
        if place != self.place || !self.lines.last().is_some_and(|l| l.starts_with("in ")) {
            self.place = place.clone();
            self.write(format!("in {place}, window {:?}", clip(&title, 100)));
        }
    }

    fn look_at_field(&mut self) {
        let focused = self.ui.focused();
        if let Some(field) = &mut self.field {
            let same = focused
                .as_ref()
                .is_some_and(|f| self.ui.same(f, &field.control));
            if let Some(now) = ui::value_now(&field.control) {
                field.now = now;
            }
            if same {
                return;
            }
            self.leave_field();
        }
        let Some(control) = focused else { return };
        if !matches!(control.kind, "edit" | "combobox") {
            return;
        }
        if control.password {
            let line = format!(
                "the user typed into {:?}, a password",
                clip(&control.name, 80)
            );
            if self.lines.last() != Some(&line) {
                self.write(line);
            }
            return;
        }
        let now = ui::value_now(&control).unwrap_or_default();
        let before = self.held.get(&control.name).unwrap_or(&now).clone();
        self.field = Some(Field {
            label: control.name.clone(),
            now,
            before,
            control,
        });
    }

    /// Writes down what was put into the field, if anything was.
    fn leave_field(&mut self) {
        let Some(field) = self.field.take() else {
            return;
        };
        self.held.insert(field.label.clone(), field.now.clone());
        if field.now != field.before && field.label != "Address and search bar" {
            self.write(format!(
                "set {} {:?} to {:?}",
                field.control.kind, field.label, field.now
            ));
        } else if field.now != field.before {
            self.write(format!("go to {:?}", field.now));
        }
    }

    fn hovered(&mut self) {
        let mut at = POINT::default();
        unsafe {
            let _ = GetCursorPos(&mut at);
        }
        if self.hover.as_ref().is_some_and(|(p, _, _)| *p == at) {
            return;
        }
        let control = self.ui.meant_at(at.x, at.y);
        let question = control.as_ref().and_then(|c| self.question(c));
        self.hover = Some((at, control, question));
    }

    /// For one of several answers, what is being asked.
    fn question(&mut self, control: &Control) -> Option<String> {
        if !matches!(control.kind, "radio" | "checkbox" | "button") {
            return None;
        }
        let id = self.ui.id_of(control)?;
        let name = self.ui.lasting_name(id)?;
        (name != control.name).then_some(name)
    }

    /// Whether a list of options is open under the user's hand.
    fn choosing(&self) -> bool {
        let focused = self.ui.focused();
        focused.is_some_and(|f| matches!(f.kind, "item" | "combobox"))
            && !self.ui.options().is_empty()
    }

    fn clicked(&mut self, at: POINT, right: bool) {
        // The pointer may have jumped here, so look now unless it was seen here.
        let near = |p: &POINT| (p.x - at.x).abs() <= 3 && (p.y - at.y).abs() <= 3;
        let (control, question) = match self.hover.take() {
            Some((p, control, question)) if near(&p) => (control, question),
            _ => {
                let control = self.ui.meant_at(at.x, at.y);
                let question = control.as_ref().and_then(|c| self.question(c));
                (control, question)
            }
        };
        let verb = if right { "right-click" } else { "click" };
        let Some(control) = control else {
            self.write(format!("{verb} on something without a name"));
            return;
        };
        let name = clip(&control.name, 200);
        match control.kind {
            // What is put into it is what matters.
            "edit" | "combobox" => {}
            "checkbox" => {
                thread::sleep(Duration::from_millis(80));
                let on = ui::is_on(&control) == Some(true);
                let state = if on { "on" } else { "off" };
                match question {
                    Some(q) => self.write(format!("for {q:?}, turn {name:?} {state}")),
                    None => self.write(format!("turn {name:?} {state}")),
                }
            }
            kind => match question {
                Some(q) => self.write(format!("answer {q:?} with {name:?}")),
                None => self.write(format!("{verb} {kind} {name:?}")),
            },
        }
    }

    fn watch(&mut self, deeds: &Receiver<Deed>) {
        let mut looked = Instant::now() - Duration::from_secs(1);
        loop {
            match deeds.recv_timeout(Duration::from_millis(25)) {
                Ok(Deed::Done) => {
                    self.look_at_field();
                    self.leave_field();
                    return;
                }
                Ok(Deed::Click(at, right)) => {
                    // Picking from an open list ends in the value it leaves.
                    if self.choosing() {
                        continue;
                    }
                    // First what was typed, then what was pressed.
                    self.look_at_field();
                    self.leave_field();
                    self.clicked(at, right);
                }
                Ok(Deed::Key(combo)) => {
                    let choosing = !combo.contains('+') && self.choosing();
                    if combo == "ctrl+alt+9" || combo == "ctrl+a" || choosing {
                        continue;
                    }
                    self.look_at_field();
                    self.leave_field();
                    self.write(format!("press {combo}"));
                }
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.look_at_field();
            self.hovered();
            if looked.elapsed() > Duration::from_millis(250) {
                looked = Instant::now();
                self.look_around();
            }
        }
    }
}

fn file_of(name: &str) -> Option<PathBuf> {
    let plain = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_alphanumeric() || " -_".contains(c));
    plain.then(|| home::dir().join("shown").join(format!("{name}.txt")))
}

/// What the user showed under this name.
pub fn shown(name: &str) -> Result<String, String> {
    let file = file_of(name).ok_or("a name has only letters, digits, spaces and dashes")?;
    let text = std::fs::read_to_string(&file).map_err(|_| {
        format!("nothing was shown under {name:?}. Show it with: mach9 watch {name}")
    })?;
    Ok(text.chars().take(20_000).collect())
}

/// `mach9 watch <name>`: until Ctrl+Alt+9.
pub fn run(name: &str) -> Result<(), String> {
    let file = file_of(name).ok_or("a name has only letters, digits, spaces and dashes")?;
    let (sender, deeds) = channel();
    let _ = DEEDS.set(sender);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let ui = Ui::new().map_err(|e| e.message())?;
    hook();
    println!("Watching. Do it once by hand, then press Ctrl+Alt+9.");
    println!("What you put into fields is written down, except passwords.");
    let _banner = overlay::banner("● Watching · do it once, then press Ctrl+Alt+9", None);
    let mut watcher = Watcher {
        ui,
        lines: Vec::new(),
        place: String::new(),
        title: String::new(),
        field: None,
        held: HashMap::new(),
        hover: None,
    };
    watcher.watch(&deeds);
    if watcher.lines.is_empty() {
        return Err("nothing was done, so nothing was kept".into());
    }
    let text = watcher.lines.join("\n") + "\n";
    let folder = file.parent().ok_or("no folder for it")?;
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::write(&file, text))
        .map_err(|e| e.to_string())?;
    println!(
        "Kept in {}. Read it, and change what you like.",
        file.display()
    );
    println!("Do it again with: mach9 --like \"{name}\" \"with these details: ...\"");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_lead_out_of_the_folder() {
        assert!(file_of("weekly report-2").is_some());
        for name in ["", "../rules", "a/b", r"a\b", "c:", "x.txt"] {
            assert!(file_of(name).is_none(), "{name}");
        }
    }
}
