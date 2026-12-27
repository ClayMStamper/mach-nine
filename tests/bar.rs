//! The app, from what is typed into its box to the answer under it, with an
//! understudy for Claude.
//!
//!     cargo test --profile quick --test bar -- --ignored --test-threads 1

mod common;
use common::*;
use serde_json::{Value, json};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::Controls::{EM_REPLACESEL, EM_SETSEL};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, w};

struct App {
    child: Child,
    window: HWND,
    edit: HWND,
    answer: HWND,
    stage: Stage,
}

fn wait_for(what: &str, seconds: u64, mut there: impl FnMut() -> bool) {
    let start = Instant::now();
    while !there() {
        assert!(
            start.elapsed() < Duration::from_secs(seconds),
            "never: {what}"
        );
        std::thread::sleep(Duration::from_millis(15));
    }
}

fn text_of(window: HWND) -> String {
    let mut units = vec![0u16; 4000];
    let (w, l) = (WPARAM(units.len()), LPARAM(units.as_mut_ptr() as isize));
    let length = unsafe { SendMessageW(window, WM_GETTEXT, Some(w), Some(l)) };
    String::from_utf16_lossy(&units[..length.0 as usize]).replace("\r\n", "\n")
}

impl App {
    fn open(script: Value, env: &[(&str, &str)]) -> Self {
        let mut stage = Stage::new(script);
        for (name, value) in env {
            stage.env.push((name.to_string(), value.to_string()));
        }
        let as_before = stage.command(&[]);
        let mut command = Command::new(env!("CARGO_BIN_EXE_mach9-app"));
        for (name, value) in as_before.get_envs() {
            command.env(name, value.unwrap());
        }
        let child = command.stdin(Stdio::null()).spawn().unwrap();
        let mut window = HWND::default();
        wait_for("its window", 10, || {
            let found = unsafe { FindWindowW(w!("MachNineBar"), None) };
            window = found.unwrap_or_default();
            !window.is_invalid() && unsafe { IsWindowVisible(window) }.as_bool()
        });
        let next = |after| unsafe { FindWindowExW(Some(window), after, w!("EDIT"), None) }.unwrap();
        let edit = next(None);
        App {
            child,
            window,
            edit,
            answer: next(Some(edit)),
            stage,
        }
    }

    fn write(&self, text: &str) {
        let text = HSTRING::from(text);
        let l = LPARAM(text.as_ptr() as isize);
        // As typing does, unlike setting the text: the box is told of it.
        let all = Some(LPARAM(-1));
        unsafe {
            SendMessageW(self.edit, EM_SETSEL, Some(WPARAM(0)), all);
            SendMessageW(self.edit, EM_REPLACESEL, Some(WPARAM(1)), Some(l));
        }
    }

    fn key(&self, key: VIRTUAL_KEY) {
        let w = WPARAM(key.0 as usize);
        unsafe { PostMessageW(Some(self.edit), WM_KEYDOWN, w, LPARAM(1)) }.unwrap();
    }

    fn enter(&self, text: &str) {
        self.write(text);
        self.key(VK_RETURN);
    }

    fn is_working(&self) -> bool {
        let style = unsafe { GetWindowLongW(self.window, GWL_EXSTYLE) } as u32;
        style & WS_EX_TRANSPARENT.0 != 0
    }

    fn has_box(&self) -> bool {
        unsafe { IsWindowVisible(self.edit) }.as_bool()
    }

    fn answers(&self, text: &str) {
        wait_for(text, 20, || {
            !self.is_working() && text_of(self.answer).contains(text)
        });
    }

    fn mouse(&self, message: u32, x: i32, y: i32) {
        let l = LPARAM((y << 16 | x & 0xffff) as isize);
        unsafe { PostMessageW(Some(self.window), message, WPARAM(1), l) }.unwrap();
    }

    fn size(&self) -> (i32, i32) {
        let mut r = RECT::default();
        unsafe { GetClientRect(self.window, &mut r) }.unwrap();
        (r.right, r.bottom)
    }

    fn pace(&self) -> String {
        std::fs::read_to_string(self.stage.home.join("pace.now")).unwrap_or_default()
    }

    /// The middle of the slider's line, with nothing under it.
    fn slider_y(&self) -> i32 {
        self.size().1 * 71 / 94
    }
}

impl Drop for App {
    fn drop(&mut self) {
        let _ = unsafe { PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(4) {
            if self.child.try_wait().unwrap().is_some() {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn summon() {
    let key = |key: VIRTUAL_KEY, flags| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let (down, up) = (KEYBD_EVENT_FLAGS(0), KEYEVENTF_KEYUP);
    let nine = VIRTUAL_KEY(b'9' as u16);
    let keys = [
        key(VK_CONTROL, down),
        key(VK_MENU, down),
        key(nine, down),
        key(nine, up),
        key(VK_MENU, up),
        key(VK_CONTROL, up),
    ];
    unsafe { SendInput(&keys, size_of::<INPUT>() as i32) };
}

/// The question Mach Nine has open, if it can be seen.
fn question() -> Option<HWND> {
    let ours =
        |w: &Window| w.class == "#32770" && w.title == "Mach Nine" && !BEFORE.contains(&w.handle);
    let found = windows().into_iter().find(ours)?;
    Some(HWND(found.handle as *mut _))
}

/// All the way from the box, with the tools started hidden as Claude does it: the
/// question is there to be seen, comes back if it is lost, and an answer goes on.
#[test]
#[ignore = "takes the wheel"]
fn a_question_never_waits_unseen() {
    const TDM_CLICK_BUTTON: u32 = WM_USER + 102;
    let risky = json!({"do": "wait", "ms": 1, "confirm": "press a practice button"});
    let app = App::open(
        json!([{"when": "go", "do": [{"act": [risky, finish("Pressed.")]}]}]),
        &[("MACH9_ASK_SECONDS", "0")],
    );
    app.enter("go");
    wait_for("the question", 6, || question().is_some());
    let asked = question().unwrap();
    // Lost behind something, or hidden by who knows what.
    let _ = unsafe { ShowWindowAsync(asked, SW_HIDE) };
    wait_for("it to go", 2, || question().is_none());
    wait_for("it to come back", 3, || question().is_some());
    // The shortcut brings it to the front instead of pausing.
    let other = Browser::open(&Site::start().url("/desk/In-front/of-it"));
    wait_for("another window in front", 8, || front() != asked.0 as isize);
    std::thread::sleep(Duration::from_millis(500));
    summon();
    wait_for("the question in front", 4, || front() == asked.0 as isize);
    assert!(app.is_working(), "it is not paused");
    drop(other);
    let (button, none) = (WPARAM(101), LPARAM(0));
    unsafe { PostMessageW(Some(asked), TDM_CLICK_BUTTON, button, none) }.unwrap();
    app.answers("Pressed.");
    let story = app.stage.case.story();
    assert!(
        story.contains("{\"asks\":true}") && story.contains("{\"asks\":false}"),
        "{story}"
    );
}

/// Words that are on no screen, not even one that shows this file.
fn nowhere() -> String {
    format!(
        "zq{}x{}",
        std::process::id(),
        7919 * std::process::id() as u64
    )
}

fn finish(say: &str) -> Value {
    json!({"do": "finish", "status": "ask", "say": say})
}

#[test]
#[ignore = "takes the wheel"]
fn from_the_box_to_the_answer() {
    let app = App::open(
        json!([
        {"when": "first line\nsecond line", "do": [{"act": [{"do": "wait", "text": nowhere(), "gone": true, "ms": 1800}, finish("Both lines came.")]}]},
        {"when": "again", "do": [{"act": [finish("And **again**.")]}]}]),
        &[],
    );
    assert!(app.has_box() && !app.is_working());
    let one = app.size().1;
    app.write("first line\r\nsecond line");
    wait_for("room for two lines", 2, || app.size().1 > one);
    app.key(VK_RETURN);
    wait_for("working", 5, || app.is_working());
    assert!(!app.has_box());
    assert_ne!(front(), app.window.0 as isize, "it hands the front on");
    let mut hidden = 0;
    unsafe { GetWindowDisplayAffinity(app.window, &mut hidden) }.unwrap();
    assert_eq!(hidden, WDA_EXCLUDEFROMCAPTURE.0);
    app.answers("Both lines came.");
    assert!(app.has_box() && text_of(app.edit).is_empty());
    app.enter("again");
    app.answers("And again.");
    // The arrow brings back what was asked before.
    app.key(VK_UP);
    app.key(VK_UP);
    wait_for("the first one", 2, || {
        text_of(app.edit) == "first line\nsecond line"
    });
}

/// The box comes back in the middle of the work, which waits, and hears of it.
#[test]
#[ignore = "takes the wheel"]
fn the_user_can_change_their_mind_on_the_way() {
    let slow = json!({"do": "wait", "text": nowhere(), "gone": true, "ms": 1000});
    let steps = json!([slow, slow, slow, slow, finish("As it was first said.")]);
    let app = App::open(
        json!([
        {"when": "the other phone", "do": [{"act": [finish("With the other phone.")]}]},
        {"when": "go", "do": [{"act": steps}]}]),
        &[],
    );
    app.enter("go");
    wait_for("working", 5, || app.is_working());
    std::thread::sleep(Duration::from_millis(1500));
    let asked = Instant::now();
    summon();
    wait_for("the box", 5, || {
        app.has_box() && front() == app.window.0 as isize
    });
    println!("the box was there after {:?}", asked.elapsed());
    // As long as it takes: nothing goes on behind it.
    std::thread::sleep(Duration::from_millis(5000));
    assert!(app.has_box() && !text_of(app.answer).contains("first said"));
    app.enter("use the other phone, and go at half speed");
    wait_for("working", 5, || app.is_working());
    app.answers("With the other phone.");
    assert_eq!(app.pace(), "50%");
    // And stopping from the box.
    app.enter("go");
    wait_for("working", 5, || app.is_working());
    std::thread::sleep(Duration::from_millis(800));
    summon();
    wait_for("the box", 5, || app.has_box());
    app.key(VK_ESCAPE);
    app.answers("Stopped.");
}

#[test]
#[ignore = "takes the wheel"]
fn the_slider_goes_from_mach_1_to_mach_9() {
    let app = App::open(json!([{"do": [{"act": [finish("ok")]}]}]), &[]);
    let ((w, _), y) = (app.size(), app.slider_y());
    app.mouse(WM_LBUTTONDOWN, w * 62 / 700, y);
    let mut seen = Vec::new();
    let start = Instant::now();
    while app.pace() != "11%" {
        let now = (app.pace(), app.size(), app.slider_y());
        if seen.last() != Some(&now) {
            seen.push(now);
        }
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "never Mach 1: {seen:?}, pressed at {y} of {w}"
        );
    }
    app.mouse(WM_MOUSEMOVE, w * 270 / 700, y + 40);
    wait_for("Mach 5", 2, || app.pace() == "56%");
    app.mouse(WM_MOUSEMOVE, w - 5, y);
    wait_for("Mach 9", 2, || app.pace() == "100%");
    app.mouse(WM_LBUTTONUP, w - 5, y);
    std::thread::sleep(Duration::from_millis(100));
    app.mouse(WM_MOUSEMOVE, w * 270 / 700, y);
    std::thread::sleep(Duration::from_millis(150));
    assert_eq!(app.pace(), "100%", "it has been let go");
    app.enter("go to mach 3");
    wait_for("Mach 3", 2, || app.pace() == "33%");
    assert!(!app.is_working(), "that is not for Claude");
    // It holds for the next run too, and the box can be told of it from elsewhere.
    let usual = std::fs::read_to_string(app.stage.home.join("pace.txt")).unwrap();
    assert_eq!(usual, "33%");
}

/// Open all day and mostly idle, it must not keep others from the mouse.
#[test]
#[ignore = "takes the wheel"]
fn an_idle_app_makes_way_for_another_run() {
    let app = App::open(json!([{"do": [{"act": [finish("fine")]}]}]), &[]);
    app.enter("go");
    app.answers("fine");
    let shown = app.stage.play(&["go"], &[]);
    assert!(
        shown.code == 0 && shown.text.contains("fine"),
        "{}",
        shown.text
    );
    app.enter("go on");
    app.answers("fine");
}

#[test]
#[ignore = "takes the wheel"]
fn it_says_why_nothing_happens() {
    let app = App::open(json!([]), &[("MACH9_CLAUDE", "no-such-program")]);
    app.enter("go");
    app.answers("Could not start the Claude CLI");
    assert!(app.has_box());
    drop(app);
    let app = App::open(json!([{"do": [{"say": "hm"}, {"die": 9}]}]), &[]);
    app.enter("go");
    app.answers("exited");
}

/// For a person to look at: `MACH9_PICTURES` says where the pictures go.
#[test]
#[ignore = "takes the wheel"]
fn pictures_of_the_app() {
    let Some(folder) = std::env::var_os("MACH9_PICTURES").map(std::path::PathBuf::from) else {
        return;
    };
    let slow = json!({"do": "wait", "text": nowhere(), "gone": true, "ms": 1500});
    let app = App::open(
        json!([{"do": [{"act": [slow, slow, finish("Calculator shows 4,183, which is 47 times 89. I left it open.")]}]}]),
        &[("MACH9_SHOW_IN_PICTURES", "1")],
    );
    let shot = |name: &str| {
        std::thread::sleep(Duration::from_millis(450));
        picture(app.window, &folder.join(format!("{name}.bmp")));
    };
    shot("1-idle");
    let ((w, _), y) = (app.size(), app.slider_y());
    app.mouse(WM_LBUTTONDOWN, w * 370 / 700, y);
    shot("2-held");
    app.mouse(WM_LBUTTONUP, w * 370 / 700, y);
    app.write("Open Calculator, work out 47 times 89,\r\nand tell me what it shows");
    shot("3-written");
    app.key(VK_RETURN);
    wait_for("working", 5, || app.is_working());
    std::thread::sleep(Duration::from_millis(500));
    shot("4-working");
    summon();
    wait_for("the box", 5, || app.has_box());
    shot("5-paused");
    app.key(VK_RETURN);
    app.answers("4,183");
    shot("6-over");
}
