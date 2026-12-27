//! The app: a box at the top of the screen to type into, and a slider under it for
//! the speed. It is only a face. Behind it runs `mach9` itself, without a window,
//! which gets what is typed on its input and says on its output what is going on.
//!
//! While something is being done the box makes itself small, lets clicks through
//! and takes no keys. Ctrl+Alt+9, or the mouse, pauses the work and brings it back.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

use serde_json::Value;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCSTR, PCWSTR, w};

use crate::front::{BREAK, ORDER};
use crate::mind::{self, EFFORTS, MODELS, Mind};
use crate::paint::{Canvas, Color, Weight, font, monitor_at, scale_at};
use crate::{desktop, home, pace, trace};

pub const CLASS: &str = "MachNineBar";

const NIGHT: Color = Color(0x17, 0x1a, 0x23, 255);
const GROOVE: Color = Color(0x2c, 0x31, 0x3f, 255);
const WHITE: Color = Color(0xf4, 0xf5, 0xf8, 255);
const DIM: Color = Color(0x9a, 0xa1, 0xb1, 255);
const AMBER: Color = Color(0xff, 0x8a, 0x3d, 255);

/// The number the icon has in the program.
const ICON: PCWSTR = PCWSTR(std::ptr::without_provenance(1));
const HEARD: u32 = WM_APP + 1;
const SUMMON: u32 = WM_APP + 2;
const KEY: u32 = WM_APP + 3;
const CHOOSE: u32 = WM_APP + 4;
const ANIMATE: usize = 1;
const CHORES: usize = 2;

/// After this long with nothing to do, the program behind it is let go. It would
/// keep a conversation nobody comes back to.
const IDLE: Duration = Duration::from_secs(600);

const TELLS: [&str; 9] = [
    "One step at a time",
    "Very slow",
    "Easy to follow",
    "Calm",
    "About half speed",
    "Brisk",
    "Quick",
    "Very quick",
    "As fast as it can",
];

/// The window that was in front before ours, where the work goes on.
static BEFORE: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Idle,
    Working,
    Paused,
}

/// Where things are, in window pixels: left, top, right, bottom.
type Area = (f32, f32, f32, f32);

/// The slider: nine notches, and a ball that grows while it is held.
struct Slider {
    /// Where the ball is, from 1 to 9, and where it is going.
    ball: f32,
    to: f32,
    grown: f32,
    held: bool,
}

impl Slider {
    fn at(&self, track: Area) -> f32 {
        track.0 + (track.2 - track.0) * (self.ball - 1.0) / 8.0
    }

    /// The notch nearest to the pointer.
    fn notch(track: Area, x: f32) -> f32 {
        let along = (x - track.0) / (track.2 - track.0).max(1.0);
        (along * 8.0).round().clamp(0.0, 8.0) + 1.0
    }

    /// One frame. False once nothing moves any more.
    fn step(&mut self) -> bool {
        let size = if self.held { 1.0 } else { 0.0 };
        self.ball += (self.to - self.ball) * 0.32;
        self.grown += (size - self.grown) * 0.28;
        let still = (self.to - self.ball).abs() < 0.004 && (size - self.grown).abs() < 0.01;
        if still {
            (self.ball, self.grown) = (self.to, size);
        }
        !still
    }
}

struct Engine {
    child: Child,
    input: Option<ChildStdin>,
    /// Lines of an earlier one may still arrive.
    number: usize,
}

impl Drop for Engine {
    /// It ends by itself when nobody can say anything to it any more.
    fn drop(&mut self) {
        self.input = None;
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(1200) {
            if self.child.try_wait().is_ok_and(|ended| ended.is_some()) {
                return;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Bar {
    window: HWND,
    edit: HWND,
    answer: HWND,
    mode: Mode,
    slider: Slider,
    /// Which model does the thinking, and how hard.
    mind: Mind,
    engine: Option<Engine>,
    started: usize,
    used: Instant,
    /// What it is doing, or how it ended.
    status: String,
    /// Whether a question to the user is open.
    asks: bool,
    /// The last lines of its output that were for people, for when it breaks down.
    lately: VecDeque<String>,
    history: Vec<String>,
    /// Which of them is in the box.
    recalled: Option<usize>,
    /// The monitor it is on.
    home: RECT,
    scale: f32,
    has_hotkey: bool,
    size: (i32, i32),
}

thread_local! {
    static BAR: RefCell<Option<Bar>> = const { RefCell::new(None) };
}

/// Does something with the bar. Windows may call back while that is going on;
/// what comes in between can be left out, since all is laid out at the end.
fn with<T>(work: impl FnOnce(&mut Bar) -> T) -> Option<T> {
    BAR.with(|bar| bar.try_borrow_mut().ok()?.as_mut().map(work))
}

fn text_of(window: HWND) -> String {
    unsafe {
        let mut units = vec![0u16; GetWindowTextLengthW(window) as usize + 1];
        let length = GetWindowTextW(window, &mut units);
        String::from_utf16_lossy(&units[..length.max(0) as usize]).replace("\r\n", "\n")
    }
}

/// The box has one kind of letter, so what would make them bold is only in the way.
fn plain(text: &str) -> String {
    text.replace("**", "").replace('`', "")
}

fn set_text(window: HWND, text: &str) {
    let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
    unsafe {
        let _ = SetWindowTextW(window, &HSTRING::from(text));
    }
}

fn bgr(c: Color) -> COLORREF {
    COLORREF(c.0 as u32 | (c.1 as u32) << 8 | (c.2 as u32) << 16)
}

fn send(window: HWND, message: u32, w: usize, l: isize) -> isize {
    unsafe { SendMessageW(window, message, Some(WPARAM(w)), Some(LPARAM(l))).0 }
}

fn contains(area: Area, x: f32, y: f32) -> bool {
    x >= area.0 && x < area.2 && y >= area.1 && y < area.3
}

pub fn run() {
    if let Ok(open) = unsafe { FindWindowW(w!("MachNineBar"), PCWSTR::null()) } {
        // Only one. It comes to the front instead.
        unsafe {
            let mut process = 0;
            GetWindowThreadProcessId(open, Some(&mut process));
            let _ = AllowSetForegroundWindow(process);
            let _ = PostMessageW(Some(open), SUMMON, WPARAM(0), LPARAM(0));
        }
        return;
    }
    let before = unsafe { GetForegroundWindow() };
    BEFORE.store(before.0 as isize, SeqCst);
    let Some(bar) = Bar::new() else {
        trace::event("no window", serde_json::json!({}));
        return;
    };
    let window = bar.window;
    BAR.with(|b| *b.borrow_mut() = Some(bar));
    with(Bar::arrange);
    unsafe {
        let _ = ShowWindow(window, SW_SHOW);
        desktop::activate(window);
    }
    with(|bar| unsafe {
        let _ = SetFocus(Some(bar.edit));
    });
    let mut message = MSG::default();
    unsafe {
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    // Out of the cell first: ending the program behind it takes a moment.
    let bar = BAR.with(|b| b.borrow_mut().take());
    drop(bar);
}

/// Notes what is in front, unless it is us or a part of Windows itself.
unsafe extern "system" fn on_front(
    _: HWINEVENTHOOK,
    _: u32,
    window: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    let class = desktop::class(window);
    let passing = [
        CLASS,
        "",
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "ForegroundStaging",
        "XamlExplorerHostIslandWindow",
        "Windows.UI.Core.CoreWindow",
        "MultitaskingViewFrame",
    ];
    if passing.contains(&class.as_str()) {
        return;
    }
    BEFORE.store(window.0 as isize, SeqCst);
    // With nothing to do it is a window like any other, and may be covered.
    with(|bar| {
        if bar.mode == Mode::Idle {
            bar.on_top(false);
        }
    });
}

unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let at = || {
        let x = (l.0 & 0xffff) as i16 as f32;
        let y = (l.0 >> 16 & 0xffff) as i16 as f32;
        (x, y)
    };
    match m {
        WM_PAINT => {
            let mut paint = PAINTSTRUCT::default();
            let dc = unsafe { BeginPaint(h, &mut paint) };
            if let Some(canvas) = with(|bar| bar.paint()) {
                canvas.onto(dc);
            }
            let _ = unsafe { EndPaint(h, &paint) };
            return LRESULT(0);
        }
        WM_ERASEBKGND => return LRESULT(1),
        WM_CTLCOLOREDIT | WM_CTLCOLORSTATIC => {
            thread_local! {
                static BACK: HBRUSH = unsafe { CreateSolidBrush(bgr(NIGHT)) };
            }
            let ink = if m == WM_CTLCOLOREDIT {
                WHITE
            } else {
                Color(0xd6, 0xda, 0xe3, 255)
            };
            unsafe {
                let dc = HDC(w.0 as *mut _);
                SetTextColor(dc, bgr(ink));
                SetBkColor(dc, bgr(NIGHT));
            }
            return LRESULT(BACK.with(|b| b.0 as isize));
        }
        WM_COMMAND if (w.0 >> 16) as u32 == EN_CHANGE => {
            // Lines may have been added. Left out while we set the text ourselves.
            with(|bar| {
                if l.0 == bar.edit.0 as isize {
                    bar.arrange();
                    if unsafe { GetWindowTextLengthW(bar.edit) } > 0 {
                        bar.warm_up();
                    }
                }
            });
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => {
            let (x, y) = at();
            with(|bar| bar.press(x, y));
            return LRESULT(0);
        }
        WM_MOUSEMOVE => {
            let (x, _) = at();
            with(|bar| bar.drag(x));
            return LRESULT(0);
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            let held = with(|bar| std::mem::take(&mut bar.slider.held));
            if held == Some(true) {
                unsafe {
                    let _ = ReleaseCapture();
                    SetTimer(Some(h), ANIMATE, 10, None);
                }
            }
            return LRESULT(0);
        }
        WM_TIMER if w.0 == ANIMATE => {
            with(Bar::animate);
            return LRESULT(0);
        }
        WM_TIMER if w.0 == CHORES => {
            with(Bar::chores);
            return LRESULT(0);
        }
        WM_ACTIVATE if w.0 as u32 & 0xffff != WA_INACTIVE => {
            with(|bar| unsafe {
                if bar.mode != Mode::Working {
                    let _ = SetFocus(Some(bar.edit));
                }
            });
            return LRESULT(0);
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            with(|bar| {
                bar.settle_on(bar.home);
                bar.arrange();
            });
            return LRESULT(0);
        }
        WM_HOTKEY | SUMMON => {
            with(Bar::summon);
            return LRESULT(0);
        }
        CHOOSE => {
            // Its menu runs a loop of its own, so the bar must not be held meanwhile.
            let shown = with(|bar| bar.can_choose().then(|| (bar.mind.clone(), bar.pill())));
            if let Some((mind, pill)) = shown.flatten()
                && let Some(mind) = pick(h, &mind, pill)
            {
                with(|bar| bar.think_with(mind));
            }
            return LRESULT(0);
        }
        KEY => {
            match VIRTUAL_KEY(w.0 as u16) {
                VK_RETURN => with(Bar::submit),
                VK_ESCAPE => with(Bar::escape),
                VK_UP => with(|bar| bar.recall(true)),
                VK_DOWN => with(|bar| bar.recall(false)),
                VK_LEFT => with(|bar| bar.nudge(-1.0)),
                VK_RIGHT => with(|bar| bar.nudge(1.0)),
                _ => None,
            };
            return LRESULT(0);
        }
        HEARD => {
            let (number, line) = *unsafe { Box::from_raw(l.0 as *mut (usize, Option<String>)) };
            with(|bar| bar.hear(number, line));
            return LRESULT(0);
        }
        WM_CLOSE => {
            with(|bar| {
                if bar.mode != Mode::Idle {
                    bar.tell(&format!("{ORDER}stop"));
                }
            });
            let _ = unsafe { DestroyWindow(h) };
            return LRESULT(0);
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// The box: Enter sends, Shift+Enter is a new line, and it says what it is for.
unsafe extern "system" fn in_edit(
    h: HWND,
    m: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    let down = |key: VIRTUAL_KEY| unsafe { GetKeyState(key.0 as i32) } < 0;
    let pass_on = |key: VIRTUAL_KEY| unsafe {
        let up = GetParent(h).unwrap_or_default();
        let _ = PostMessageW(Some(up), KEY, WPARAM(key.0 as usize), LPARAM(0));
        LRESULT(0)
    };
    match m {
        WM_KEYDOWN => match VIRTUAL_KEY(w.0 as u16) {
            VK_RETURN if !down(VK_SHIFT) => return pass_on(VK_RETURN),
            VK_ESCAPE => return pass_on(VK_ESCAPE),
            key @ (VK_UP | VK_DOWN) if send(h, EM_GETLINECOUNT, 0, 0) == 1 => return pass_on(key),
            VK_A if down(VK_CONTROL) => {
                send(h, EM_SETSEL, 0, -1);
                return LRESULT(0);
            }
            _ => {}
        },
        // Alt with left and right moves the slider without leaving the box.
        WM_SYSKEYDOWN if [VK_LEFT.0, VK_RIGHT.0].contains(&(w.0 as u16)) => {
            return pass_on(VIRTUAL_KEY(w.0 as u16));
        }
        // Alt+M opens the choice of model.
        WM_SYSKEYDOWN if w.0 == VK_M.0 as usize => {
            let up = unsafe { GetParent(h) }.ok();
            let _ = unsafe { PostMessageW(up, CHOOSE, WPARAM(0), LPARAM(0)) };
            return LRESULT(0);
        }
        WM_SYSCHAR if w.0 == b'm' as usize || w.0 == b'M' as usize => return LRESULT(0),
        // What the keys above would write besides.
        WM_CHAR if w.0 == 13 && !down(VK_SHIFT) || w.0 == 27 || w.0 == 1 => return LRESULT(0),
        // Ctrl+Backspace takes the last word.
        WM_CHAR if w.0 == 127 => {
            let (mut from, mut to) = (0u32, 0u32);
            send(h, EM_GETSEL, &raw mut from as usize, &raw mut to as isize);
            if from == to {
                let text = text_of(h).replace('\n', "\r\n");
                let units: Vec<u16> = text.encode_utf16().take(to as usize).collect();
                from = word_before(&units) as u32;
                send(h, EM_SETSEL, from as usize, to as isize);
            }
            let nothing = HSTRING::new();
            send(h, EM_REPLACESEL, 1, nothing.as_ptr() as isize);
            return LRESULT(0);
        }
        WM_PAINT if unsafe { GetWindowTextLengthW(h) } == 0 => {
            let result = unsafe { DefSubclassProc(h, m, w, l) };
            if let Some((hint, size)) = with(|bar| (bar.hint(), 17.0 * bar.scale)) {
                unsafe {
                    let dc = GetDC(Some(h));
                    let before = SelectObject(dc, font(size, Weight::Plain).into());
                    SetTextColor(dc, bgr(DIM));
                    SetBkMode(dc, TRANSPARENT);
                    let mut area = RECT::default();
                    send(h, EM_GETRECT, 0, &raw mut area as isize);
                    let mut units: Vec<u16> = hint.encode_utf16().collect();
                    let how = DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
                    DrawTextW(dc, &mut units, &mut area, how);
                    SelectObject(dc, before);
                    ReleaseDC(Some(h), dc);
                }
            }
            return result;
        }
        _ => {}
    }
    unsafe { DefSubclassProc(h, m, w, l) }
}

/// Where the last word before the end begins.
fn word_before(units: &[u16]) -> usize {
    let space = |u: &u16| [9, 10, 13, 32].contains(u);
    let end = units.iter().rposition(|u| !space(u)).map_or(0, |at| at + 1);
    let before = units[..end].iter().rposition(space);
    before.map_or(0, |at| at + 1)
}

/// The menu under the pill. Gives back the new choice, if one was made.
fn pick(window: HWND, now: &Mind, pill: Area) -> Option<Mind> {
    const MODEL: usize = 100;
    const EFFORT: usize = 200;
    const PROFILE: usize = 300;
    const STUCK: usize = 400;
    const NOBODY: usize = 499;
    const EDIT: usize = 500;
    let profiles = mind::profiles();
    // Who may take over: any but the smallest, not at efforts that take minutes.
    let stronger = MODELS.iter().filter(|(id, _)| *id != mind::FAST);
    let stronger: Vec<(String, String)> = stronger
        .flat_map(|(id, _)| ["low", "medium", "high"].map(|e| (id.to_string(), e.to_string())))
        .collect();
    dark_menus();
    let usual = Mind::default();
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let title = |name: PCWSTR| AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, name);
        let list = |first: usize, all: &[(&str, &str)], now: &str, usual: &str| {
            for (n, (id, name)) in all.iter().enumerate() {
                let more = if *id == usual { "\tusual" } else { "" };
                let line = HSTRING::from(format!("{name}{more}"));
                let _ = AppendMenuW(menu, MF_STRING, first + n, &line);
            }
            if let Some(n) = all.iter().position(|(id, _)| *id == now) {
                let (from, to, at) = (first, first + all.len() - 1, first + n);
                let how = MF_BYCOMMAND.0;
                let _ = CheckMenuRadioItem(menu, from as u32, to as u32, at as u32, how);
            }
        };
        let _ = title(w!("Profile"));
        for (n, (name, mind)) in profiles.iter().enumerate() {
            let then = mind.stuck.as_ref();
            let then = then.map_or(String::new(), |t| format!(", then {}", mind::in_words(t)));
            let who = mind::in_words(&mind.first());
            let line = HSTRING::from(format!("{name}\t{who}{then}"));
            let on = if mind == now { MF_CHECKED } else { MF_STRING };
            let _ = AppendMenuW(menu, on, PROFILE + n, &line);
        }
        let _ = AppendMenuW(menu, MF_STRING, EDIT, w!("Write your own..."));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = title(w!("Model"));
        list(MODEL, &MODELS, &now.model, &usual.model);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = title(w!("Effort"));
        list(EFFORT, &EFFORTS, &now.effort, &usual.effort);
        if let Ok(more) = CreatePopupMenu() {
            let on = |yes: bool| if yes { MF_CHECKED } else { MF_STRING };
            let _ = AppendMenuW(more, on(now.stuck.is_none()), NOBODY, w!("Nobody"));
            for (n, who) in stronger.iter().enumerate() {
                let line = HSTRING::from(mind::in_words(who));
                let _ = AppendMenuW(more, on(now.stuck.as_ref() == Some(who)), STUCK + n, &line);
            }
            let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
            // It goes with the menu that it hangs from.
            let _ = AppendMenuW(
                menu,
                MF_POPUP,
                more.0 as usize,
                w!("Who takes over when stuck"),
            );
        }
        let mut at = POINT {
            x: pill.2 as i32,
            y: pill.3 as i32 + 4,
        };
        let _ = ClientToScreen(window, &mut at);
        // Without it, a click elsewhere would leave the menu open.
        let _ = SetForegroundWindow(window);
        let how = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTALIGN | TPM_TOPALIGN;
        let picked = TrackPopupMenu(menu, how, at.x, at.y, None, window, None).0 as usize;
        let _ = DestroyMenu(menu);
        let mut mind = now.clone();
        match picked {
            0 => return None,
            EDIT => {
                let file = HSTRING::from(mind::profiles_file().ok()?.as_path());
                ShellExecuteW(None, w!("open"), &file, None, None, SW_SHOWNORMAL);
                return None;
            }
            NOBODY => mind.stuck = None,
            STUCK.. => mind.stuck = Some(stronger.get(picked - STUCK)?.clone()),
            PROFILE.. => mind = profiles.get(picked - PROFILE)?.1.clone(),
            EFFORT.. => mind.effort = EFFORTS.get(picked - EFFORT)?.0.into(),
            _ => mind.model = MODELS.get(picked.checked_sub(MODEL)?)?.0.into(),
        }
        (mind != *now).then_some(mind)
    }
}

/// Menus are light unless a program asks, and the only way to ask has no name.
/// Where it does not exist they stay light, and work the same.
fn dark_menus() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        const PREFER: usize = 135;
        const DARK: i32 = 2;
        let Ok(theme) = LoadLibraryW(w!("uxtheme.dll")) else {
            return;
        };
        let number = PCSTR(std::ptr::without_provenance(PREFER));
        if let Some(ask) = GetProcAddress(theme, number) {
            let ask: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(ask);
            ask(DARK);
        }
    });
}

impl Bar {
    fn new() -> Option<Self> {
        unsafe {
            let module: HINSTANCE = GetModuleHandleW(None).ok()?.into();
            let icon = LoadIconW(Some(module), ICON).unwrap_or_default();
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: module,
                hIcon: icon,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: w!("MachNineBar"),
                ..Default::default()
            };
            RegisterClassW(&class);
            let window = CreateWindowExW(
                WS_EX_APPWINDOW | WS_EX_TOPMOST,
                w!("MachNineBar"),
                w!("Mach Nine"),
                WS_POPUP | WS_CLIPCHILDREN | WS_MINIMIZEBOX | WS_SYSMENU,
                0,
                0,
                100,
                50,
                None,
                None,
                Some(module),
                None,
            )
            .ok()?;
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(
                window,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const round).cast(),
                size_of_val(&round) as u32,
            );
            let edge = bgr(Color(0x3a, 0x40, 0x50, 255));
            let _ = DwmSetWindowAttribute(
                window,
                DWMWA_BORDER_COLOR,
                (&raw const edge).cast(),
                size_of_val(&edge) as u32,
            );
            let child = |style: u32| {
                CreateWindowExW(
                    WINDOW_EX_STYLE(0),
                    w!("EDIT"),
                    w!(""),
                    WS_CHILD | WINDOW_STYLE(style),
                    0,
                    0,
                    10,
                    10,
                    Some(window),
                    None,
                    Some(module),
                    None,
                )
                .ok()
            };
            let lines = (ES_MULTILINE | ES_AUTOVSCROLL) as u32;
            let edit = child(lines | WS_VISIBLE.0 | WS_TABSTOP.0)?;
            let answer = child(lines | ES_READONLY as u32)?;
            send(edit, EM_SETLIMITTEXT, 60_000, 0);
            let _ = SetWindowSubclass(edit, Some(in_edit), 1, 0);
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                None,
                Some(on_front),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            SetTimer(Some(window), CHORES, 400, None);
            let mach = pace::mach(pace::now());
            let mut bar = Bar {
                window,
                edit,
                answer,
                mode: Mode::Idle,
                slider: Slider {
                    ball: mach,
                    to: mach,
                    grown: 0.0,
                    held: false,
                },
                mind: Mind::for_app(&std::env::args().skip(1).collect::<Vec<_>>()),
                engine: None,
                started: 0,
                used: Instant::now(),
                status: String::new(),
                asks: false,
                lately: VecDeque::new(),
                history: Vec::new(),
                recalled: None,
                home: RECT::default(),
                scale: 1.0,
                has_hotkey: false,
                size: (0, 0),
            };
            let mut at = POINT::default();
            let _ = GetCursorPos(&mut at);
            bar.settle_on(monitor_at(at.x, at.y));
            bar.want_hotkey(true);
            Some(bar)
        }
    }

    // ------------------------------------------------------------ looks

    fn s(&self, n: f32) -> f32 {
        n * self.scale
    }

    fn settle_on(&mut self, monitor: RECT) {
        let (x, y) = (
            (monitor.left + monitor.right) / 2,
            (monitor.top + monitor.bottom) / 2,
        );
        // It may have been unplugged.
        self.home = monitor_at(x, y);
        self.scale = scale_at(x, y);
        for (window, size) in [(self.edit, 17.0), (self.answer, 14.5)] {
            let font = font(self.s(size), Weight::Plain);
            send(window, WM_SETFONT, font.0 as usize, 1);
        }
    }

    fn hint(&self) -> &'static str {
        match self.mode {
            Mode::Paused => "Say what to change, or press Enter to go on",
            _ => "What should I do?",
        }
    }

    fn line(&self) -> f32 {
        self.s(24.0)
    }

    /// How high the box is, which grows with what is in it.
    fn box_height(&self) -> f32 {
        let lines = send(self.edit, EM_GETLINECOUNT, 0, 0).clamp(1, 8);
        lines as f32 * self.line() + self.s(30.0)
    }

    fn track(&self) -> Area {
        let y = self.box_height() + self.s(17.0);
        (self.s(62.0), y, self.pill().0 - self.s(208.0), y + 1.0)
    }

    /// Which model and effort, at the end of the row with the slider. Press for more.
    fn pill(&self) -> Area {
        let words = Canvas::measure(&self.mind.tell(), self.s(13.0), Weight::Plain);
        let wide = words.min(self.s(190.0)) + self.s(38.0);
        let right = self.size.0 as f32 - self.s(12.0);
        let middle = self.box_height() + self.s(17.0);
        (
            right - wide,
            middle - self.s(13.0),
            right,
            middle + self.s(13.0),
        )
    }

    fn paint_pill(&self, c: &mut Canvas) {
        let pill = self.pill();
        c.fill(pill, self.s(13.0), GROOVE);
        let words = (pill.0 + self.s(12.0), pill.1, pill.2 - self.s(22.0), pill.3);
        let size = self.s(13.0);
        c.text(&self.mind.tell(), words, size, Weight::Plain, WHITE);
        let (x, y) = (pill.2 - self.s(14.0), (pill.1 + pill.3) / 2.0);
        let q = self.s(3.4);
        let t = self.s(1.6);
        c.stroke((x - q, y - q * 0.5), (x, y + q * 0.5), t, DIM);
        c.stroke((x + q, y - q * 0.5), (x, y + q * 0.5), t, DIM);
    }

    fn can_choose(&self) -> bool {
        self.mode != Mode::Working
    }

    /// Holds from the next turn on, also for a task that is paused, and nothing
    /// that was said gets lost.
    fn think_with(&mut self, mind: Mind) {
        trace::event("bar", serde_json::json!({"mind": mind.written()}));
        self.mind = mind;
        if let Err(error) = self.mind.keep() {
            self.status = format!("Could not keep that choice: {error}");
        }
        self.tell(&format!("{ORDER}mind {}", self.mind.written()));
        self.arrange();
    }

    /// The round buttons at the right end of the box, from the right: close, go,
    /// and stop while there is something to stop.
    fn button(&self, n: usize) -> Area {
        let size = self.s(30.0);
        let right = self.size.0 as f32 - self.s(12.0) - n as f32 * self.s(36.0);
        let top = self.s(12.0);
        (right - size, top, right, top + size)
    }

    fn on_top(&self, top: bool) {
        let after = if top { HWND_TOPMOST } else { HWND_NOTOPMOST };
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let _ = unsafe { SetWindowPos(self.window, Some(after), 0, 0, 0, 0, how) };
    }

    /// Puts everything where it belongs for what is going on.
    fn arrange(&mut self) {
        let small = self.mode == Mode::Working;
        let width = self.s(if small { 620.0 } else { 760.0 });
        self.size.0 = width as i32;
        let pad = self.s(18.0);
        let mut height = self.s(38.0);
        let show = |window: HWND, shown: bool| unsafe {
            let how = if shown { SW_SHOWNA } else { SW_HIDE };
            let _ = ShowWindow(window, how);
        };
        let place = |window: HWND, r: Area| unsafe {
            let (x, y) = (r.0 as i32, r.1 as i32);
            let (w, h) = ((r.2 - r.0) as i32, (r.3 - r.1) as i32);
            let _ = MoveWindow(window, x, y, w, h, true);
        };
        if !small {
            let buttons = if self.mode == Mode::Paused { 3 } else { 2 };
            let right = self.button(buttons - 1).0 - self.s(10.0);
            // The width decides how many lines there are, so twice.
            for _ in 0..2 {
                let bottom = self.box_height() - self.s(14.0);
                place(self.edit, (self.s(52.0), self.s(16.0), right, bottom));
            }
            height = self.box_height() + self.s(40.0);
            if !self.status.is_empty() {
                if text_of(self.answer) != self.status {
                    set_text(self.answer, &self.status);
                }
                let wide = width - 2.0 * pad;
                let tall = Canvas::measure_lines(&self.status, self.s(14.5), wide - self.s(12.0));
                let tall = (tall + self.s(6.0)).min(self.s(300.0));
                let top = height + self.s(4.0);
                place(self.answer, (pad, top, pad + wide, top + tall));
                height = top + tall + self.s(14.0);
            }
        }
        show(self.edit, !small);
        show(self.answer, !small && !self.status.is_empty());
        self.size.1 = height as i32;
        let left = (self.home.left + self.home.right - self.size.0) / 2;
        let top = self.home.top + self.s(if small { 6.0 } else { 14.0 }) as i32;
        unsafe {
            let how = SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = SetWindowPos(self.window, None, left, top, self.size.0, self.size.1, how);
        }
        self.repaint();
    }

    fn repaint(&self) {
        let _ = unsafe { InvalidateRect(Some(self.window), None, false) };
    }

    fn paint(&self) -> Canvas {
        let (w, h) = (self.size.0 as f32, self.size.1 as f32);
        let mut c = Canvas::new(self.size.0, self.size.1);
        c.fill((-9.0, -9.0, w + 9.0, h + 9.0), 0.0, NIGHT);
        if self.mode == Mode::Working {
            let r = self.s(5.0);
            let (x, y) = (self.s(20.0), h / 2.0);
            c.fill((x - r, y - r, x + r, y + r), r, AMBER);
            let speed = pace::tell(pace::now());
            let what = if self.asks { "show it" } else { "pause" };
            let hint = format!("{speed} · Ctrl+Alt+9 to {what}");
            let wide = Canvas::measure(&hint, self.s(13.0), Weight::Plain) + self.s(4.0);
            let right = w - self.s(16.0);
            c.text(
                &hint,
                (right - wide, 0.0, right, h),
                self.s(13.0),
                Weight::Plain,
                DIM,
            );
            let doing = match self.status.as_str() {
                _ if self.asks => "Needs your answer",
                "" => "Working on it",
                status => status,
            };
            let area = (self.s(36.0), 0.0, right - wide - self.s(14.0), h);
            c.text(doing, area, self.s(14.0), Weight::Bold, WHITE);
            return c;
        }
        // The pointer of the show is also the sign of the program.
        let k = self.s(0.82);
        let shape = [
            (0.0, 0.0),
            (0.0, 21.0),
            (5.2, 16.4),
            (8.8, 24.4),
            (12.6, 22.7),
            (9.1, 15.0),
            (15.8, 14.6),
        ];
        let shape = shape.map(|(x, y)| (self.s(24.0) + x * k, self.s(18.0) + y * k));
        c.polygon(&shape, 0.0, AMBER);
        self.paint_buttons(&mut c);
        self.paint_slider(&mut c);
        self.paint_pill(&mut c);
        c
    }

    fn paint_buttons(&self, c: &mut Canvas) {
        let middle = |b: Area| ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0);
        let (x, y) = middle(self.button(0));
        let q = self.s(4.6);
        c.stroke((x - q, y - q), (x + q, y + q), self.s(1.8), DIM);
        c.stroke((x - q, y + q), (x + q, y - q), self.s(1.8), DIM);
        let go = self.button(1);
        c.fill(go, self.s(15.0), AMBER);
        let (x, y) = middle(go);
        let (q, t) = (self.s(5.0), self.s(2.4));
        c.stroke((x, y + q * 1.2), (x, y - q * 1.2), t, NIGHT);
        c.stroke((x - q, y - q * 0.2), (x, y - q * 1.2), t, NIGHT);
        c.stroke((x + q, y - q * 0.2), (x, y - q * 1.2), t, NIGHT);
        if self.mode == Mode::Paused {
            let stop = self.button(2);
            c.fill(stop, self.s(15.0), GROOVE);
            let (x, y) = middle(stop);
            let q = self.s(5.0);
            c.fill((x - q, y - q, x + q, y + q), self.s(2.0), WHITE);
        }
    }

    fn paint_slider(&self, c: &mut Canvas) {
        let track = self.track();
        let grown = self.slider.grown;
        let y = track.1;
        let half = self.s(3.0 + 3.5 * grown);
        let groove = (track.0 - half, y - half, track.2 + half, y + half);
        c.fill(groove, half, GROOVE);
        let x = self.slider.at(track);
        c.fill((groove.0, groove.1, x, groove.3), half, AMBER);
        for n in 1..=9 {
            let at = track.0 + (track.2 - track.0) * (n - 1) as f32 / 8.0;
            let r = self.s(1.3 + 0.5 * grown);
            let passed = (n as f32) < self.slider.ball;
            let dot = if passed {
                Color(0x17, 0x1a, 0x23, 120)
            } else {
                Color(0x9a, 0xa1, 0xb1, 150)
            };
            c.fill((at - r, y - r, at + r, y + r), r, dot);
        }
        // The ball grows in the hand, and has its number on it.
        let r = self.s(8.0 + 7.0 * grown);
        let halo = r + self.s(5.0 * grown);
        let glow = Color(AMBER.0, AMBER.1, AMBER.2, (90.0 * grown) as u8);
        c.fill((x - halo, y - halo, x + halo, y + halo), halo, glow);
        c.fill((x - r, y - r, x + r, y + r), r, WHITE);
        let mach = self.slider.to;
        if grown > 0.35 {
            let number = format!("{mach:.0}");
            let wide = Canvas::measure(&number, self.s(16.0), Weight::Bold);
            let ink = Color(0x17, 0x1a, 0x23, ((grown - 0.35) / 0.65 * 255.0) as u8);
            let area = (
                x - wide / 2.0,
                y - r,
                x + wide / 2.0 + 2.0,
                y + r - self.s(1.0),
            );
            c.text(&number, area, self.s(16.0), Weight::Bold, ink);
        }
        let from = track.2 + self.s(24.0);
        let (top, bottom) = (y - self.s(14.0), y + self.s(14.0));
        let name = pace::tell(pace::of_mach(mach));
        let wide = Canvas::measure(&name, self.s(14.0), Weight::Bold) + self.s(4.0);
        c.text(
            &name,
            (from, top, from + wide, bottom),
            self.s(14.0),
            Weight::Bold,
            AMBER,
        );
        let tells = TELLS[(mach.round() as usize).clamp(1, 9) - 1];
        let rest = (
            from + wide + self.s(6.0),
            top,
            self.pill().0 - self.s(8.0),
            bottom,
        );
        c.text(tells, rest, self.s(12.0), Weight::Plain, DIM);
    }

    // ------------------------------------------------------------ hands

    fn press(&mut self, x: f32, y: f32) {
        if self.mode == Mode::Working {
            return;
        }
        if contains(self.button(0), x, y) {
            let _ = unsafe { PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        } else if contains(self.button(1), x, y) {
            self.submit();
        } else if self.mode == Mode::Paused && contains(self.button(2), x, y) {
            self.escape();
        } else if contains(self.pill(), x, y) {
            let _ = unsafe { PostMessageW(Some(self.window), CHOOSE, WPARAM(0), LPARAM(0)) };
        } else {
            let t = self.track();
            let reach = self.s(17.0);
            let near = (t.0 - reach, t.1 - reach, t.2 + reach, t.1 + reach);
            if contains(near, x, y) {
                self.slider.held = true;
                unsafe { SetCapture(self.window) };
                self.drag(x);
            }
        }
    }

    fn drag(&mut self, x: f32) {
        if self.slider.held {
            self.choose(Slider::notch(self.track(), x));
        }
    }

    fn nudge(&mut self, by: f32) {
        self.choose((self.slider.to.round() + by).clamp(1.0, 9.0));
    }

    fn choose(&mut self, mach: f32) {
        if mach != self.slider.to {
            self.slider.to = mach;
            let _ = pace::settle(pace::Change::To(pace::of_mach(mach)));
        }
        unsafe { SetTimer(Some(self.window), ANIMATE, 10, None) };
    }

    fn animate(&mut self) {
        if !self.slider.step() {
            let _ = unsafe { KillTimer(Some(self.window), ANIMATE) };
        }
        self.repaint();
    }

    fn recall(&mut self, back: bool) {
        let last = self.history.len();
        let at = self.recalled.unwrap_or(last);
        let to = if back {
            at.checked_sub(1)
        } else {
            Some(at + 1)
        };
        let Some(to) = to.filter(|to| *to <= last) else {
            return;
        };
        let text = self.history.get(to).cloned().unwrap_or_default();
        self.recalled = (to < last).then_some(to);
        set_text(self.edit, &text);
        send(self.edit, EM_SETSEL, 60_000, 60_000);
        self.arrange();
    }

    fn summon(&mut self) {
        if self.mode == Mode::Working {
            return;
        }
        let mut at = POINT::default();
        let _ = unsafe { GetCursorPos(&mut at) };
        self.settle_on(monitor_at(at.x, at.y));
        self.arrange();
        self.on_top(true);
        desktop::activate(self.window);
        let _ = unsafe { SetFocus(Some(self.edit)) };
    }

    fn escape(&mut self) {
        match self.mode {
            Mode::Paused => self.tell(&format!("{ORDER}stop")),
            _ => {
                let _ = unsafe { ShowWindow(self.window, SW_MINIMIZE) };
            }
        }
    }

    fn submit(&mut self) {
        let text = text_of(self.edit).trim().to_string();
        if !text.is_empty() {
            self.history.push(text.clone());
            self.recalled = None;
            set_text(self.edit, "");
        }
        let line = text.replace('\n', &BREAK.to_string());
        if self.mode == Mode::Paused {
            self.change_to(Mode::Working);
            self.tell(&format!("{ORDER}resume {line}"));
            return;
        }
        if self.mode == Mode::Working {
            return;
        }
        if matches!(text.to_lowercase().as_str(), "exit" | "quit") {
            let _ = unsafe { PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            return;
        }
        if text.to_lowercase().starts_with("remember:") {
            self.status = match home::remember(text["remember:".len()..].trim()) {
                Ok(()) => "Kept. It holds from the next time on.".into(),
                Err(error) => format!("Could not keep that: {error}"),
            };
            // One that has started already has read the old ones.
            self.engine = None;
            self.arrange();
            return;
        }
        let (change, rest) = pace::apart(&line);
        if let Some(change) = change {
            let _ = pace::settle(change);
            self.follow_pace();
        }
        if rest.is_empty() {
            self.arrange();
            return;
        }
        let rest = rest.to_string();
        self.status.clear();
        self.warm_up();
        if self.engine.is_none() {
            self.arrange();
            return;
        }
        self.change_to(Mode::Working);
        self.tell(&rest);
    }

    fn follow_pace(&mut self) {
        let mach = pace::mach(pace::now());
        if !self.slider.held && (mach - self.slider.to).abs() > 0.01 {
            self.slider.to = mach;
            unsafe { SetTimer(Some(self.window), ANIMATE, 10, None) };
        }
    }

    // ------------------------------------------------------------ the work

    /// Between a box to type into and a line that is in nobody's way.
    fn change_to(&mut self, mode: Mode) {
        if self.mode == mode {
            return;
        }
        trace::event("bar", serde_json::json!({"mode": format!("{mode:?}")}));
        self.mode = mode;
        let small = mode == Mode::Working;
        unsafe {
            // It may be over what is worked on, and must not be in the pictures.
            let seen = std::env::var_os("MACH9_SHOW_IN_PICTURES").is_some();
            let out = if mode == Mode::Idle || seen {
                WDA_NONE
            } else {
                WDA_EXCLUDEFROMCAPTURE
            };
            let _ = SetWindowDisplayAffinity(self.window, out);
            let through = (WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE).0 as i32;
            let now = GetWindowLongW(self.window, GWL_EXSTYLE);
            let style = if small { now | through } else { now & !through };
            SetWindowLongW(self.window, GWL_EXSTYLE, style);
            if small {
                let _ = SetLayeredWindowAttributes(self.window, COLORREF(0), 240, LWA_ALPHA);
            }
            if IsIconic(self.window).as_bool() {
                let _ = ShowWindow(self.window, SW_SHOWNOACTIVATE);
            }
        }
        if mode != Mode::Idle {
            self.used = Instant::now();
        }
        self.arrange();
        self.on_top(true);
        if small && unsafe { GetForegroundWindow() } == self.window {
            // The work is in the window that was in front before.
            let before = HWND(BEFORE.load(SeqCst) as *mut _);
            let there = unsafe { IsWindow(Some(before)).as_bool() && !IsIconic(before).as_bool() };
            let to = if there {
                before
            } else {
                unsafe { GetShellWindow() }
            };
            desktop::activate(to);
        }
    }

    /// Has the program behind it ready before the first word is sent.
    fn warm_up(&mut self) {
        if self.engine.is_none() {
            self.start();
        }
    }

    fn start(&mut self) {
        // There is one hotkey, and it is wanted there now.
        self.want_hotkey(false);
        self.started += 1;
        self.lately.clear();
        self.used = Instant::now();
        let number = self.started;
        let program = std::env::current_exe().unwrap_or_default();
        let program = program.with_file_name("mach9.exe");
        let started = Command::new(&program)
            .arg("--stay")
            .args(std::env::args().skip(1))
            .args(["--mind", &self.mind.written()])
            .env("MACH9_BAR", (self.window.0 as isize).to_string())
            .env("MACH9_PARENT", std::process::id().to_string())
            .current_dir(std::env::var_os("USERPROFILE").unwrap_or(".".into()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn();
        let mut child = match started {
            Ok(child) => child,
            Err(error) => {
                self.status = format!("{} did not start: {error}", program.display());
                self.want_hotkey(true);
                return;
            }
        };
        let window = self.window.0 as isize;
        let pass_on = move |line: Option<String>| {
            let what = Box::into_raw(Box::new((number, line)));
            let window = Some(HWND(window as *mut _));
            let sent = unsafe { PostMessageW(window, HEARD, WPARAM(0), LPARAM(what as isize)) };
            if sent.is_err() {
                drop(unsafe { Box::from_raw(what) });
            }
        };
        let (out, wrong) = (child.stdout.take(), child.stderr.take());
        std::thread::spawn(move || {
            let lines = wrong
                .into_iter()
                .flat_map(|w| BufReader::new(w).split(b'\n'));
            for line in lines.map_while(Result::ok) {
                pass_on(Some(String::from_utf8_lossy(&line).trim_end().to_string()));
            }
        });
        std::thread::spawn(move || {
            let lines = out.into_iter().flat_map(|o| BufReader::new(o).split(b'\n'));
            for line in lines.map_while(Result::ok) {
                pass_on(Some(String::from_utf8_lossy(&line).trim_end().to_string()));
            }
            // What it said about why it ended comes on the other way.
            std::thread::sleep(Duration::from_millis(60));
            pass_on(None);
        });
        let input = child.stdin.take();
        self.engine = Some(Engine {
            child,
            input,
            number,
        });
    }

    fn tell(&mut self, line: &str) {
        self.used = Instant::now();
        let input = self.engine.as_mut().and_then(|e| e.input.as_mut());
        if let Some(input) = input {
            // If it is gone, its end is on the way to us.
            let _ = writeln!(input, "{line}");
            let _ = input.flush();
        }
    }

    fn hear(&mut self, number: usize, line: Option<String>) {
        if self.engine.as_ref().is_none_or(|e| e.number != number) {
            return;
        }
        let Some(line) = line else {
            return self.ended();
        };
        let Some(at) = line.find(ORDER) else {
            if !line.trim_matches([' ', '›']).is_empty() {
                self.lately.push_back(line);
                if self.lately.len() > 6 {
                    self.lately.pop_front();
                }
            }
            return;
        };
        let Ok(what) = serde_json::from_str::<Value>(&line[at + ORDER.len_utf8()..]) else {
            return;
        };
        self.used = Instant::now();
        if let Some(step) = what["step"].as_str() {
            self.status = step.to_string();
            self.repaint();
        }
        if let Some(asks) = what["asks"].as_bool() {
            trace::event("bar", serde_json::json!({"asks": asks}));
            self.asks = asks;
            self.repaint();
        }
        match what["now"].as_str() {
            Some("working") => {
                self.status.clear();
                self.change_to(Mode::Working);
                self.repaint();
            }
            Some("paused") => {
                self.status.clear();
                self.change_to(Mode::Paused);
            }
            Some("over") => {
                self.status = how_it_ended(&what);
                self.change_to(Mode::Idle);
                self.arrange();
            }
            _ => {}
        }
    }

    fn ended(&mut self) {
        self.engine = None;
        self.asks = false;
        let said: Vec<String> = self.lately.drain(..).collect();
        // With nothing under way, it has only made room for another one.
        if self.mode != Mode::Idle {
            self.status = match said.join("\n").trim() {
                "" => "Mach Nine ended without a word. Try again.".into(),
                said => said.to_string(),
            };
        }
        self.change_to(Mode::Idle);
        self.arrange();
        self.want_hotkey(true);
    }

    fn want_hotkey(&mut self, wanted: bool) {
        unsafe {
            if wanted && !self.has_hotkey {
                let keys = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
                self.has_hotkey = RegisterHotKey(Some(self.window), 1, keys, '9' as u32).is_ok();
            } else if !wanted && std::mem::take(&mut self.has_hotkey) {
                let _ = UnregisterHotKey(Some(self.window), 1);
            }
        }
    }

    /// Now and then: the speed may have been changed from elsewhere, and what
    /// is not used for long is let go.
    fn chores(&mut self) {
        self.follow_pace();
        if self.mode == Mode::Working {
            self.repaint();
        }
        if self.engine.is_none() {
            self.want_hotkey(true);
        } else if self.mode == Mode::Idle && self.used.elapsed() > IDLE {
            self.engine = None;
        }
    }
}

/// What to say when it is over: the answer, or why there is none.
fn how_it_ended(what: &Value) -> String {
    let answer = plain(what["answer"].as_str().unwrap_or("").trim());
    let state = if what["stopped"] == true {
        "Stopped."
    } else if what["failed"] == true {
        "That did not work."
    } else if answer.is_empty() {
        "Done."
    } else {
        ""
    };
    let line = what["line"].as_str().unwrap_or("");
    let parts = [state, &answer, line];
    let parts: Vec<&str> = parts.into_iter().filter(|p| !p.is_empty()).collect();
    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_slider_has_nine_notches() {
        let track = (100.0, 0.0, 500.0, 1.0);
        for (x, mach) in [
            (0.0, 1.0),
            (100.0, 1.0),
            (124.0, 1.0),
            (126.0, 2.0),
            (300.0, 5.0),
            (499.0, 9.0),
            (9000.0, 9.0),
        ] {
            assert_eq!(Slider::notch(track, x), mach, "{x}");
        }
        assert_eq!(Slider::notch((5.0, 0.0, 5.0, 1.0), 7.0), 9.0);
        for mach in 1..=9 {
            let mut s = Slider {
                ball: 9.0,
                to: mach as f32,
                grown: 1.0,
                held: false,
            };
            let frames = (0..200).take_while(|_| s.step()).count();
            assert!(frames < 60, "it comes to rest: {frames}");
            assert_eq!(Slider::notch(track, s.at(track)), mach as f32);
        }
    }

    #[test]
    fn the_end_is_told_in_words() {
        let over = |stopped, failed, answer| {
            how_it_ended(
                &json!({"stopped": stopped, "failed": failed, "answer": answer, "line": "3.1s"}),
            )
        };
        assert_eq!(over(false, false, "It is 4183."), "It is 4183.\n3.1s");
        assert_eq!(over(false, false, ""), "Done.\n3.1s");
        assert_eq!(over(true, false, ""), "Stopped.\n3.1s");
        assert_eq!(
            over(false, true, "No network"),
            "That did not work.\nNo network\n3.1s"
        );
    }

    #[test]
    fn the_last_word_is_found() {
        let at = |text: &str| word_before(&text.encode_utf16().collect::<Vec<_>>());
        assert_eq!(at("open calc"), 5);
        assert_eq!(at("open calc  "), 5);
        assert_eq!(at("open"), 0);
        assert_eq!(at("  "), 0);
        assert_eq!(at(""), 0);
    }
}
