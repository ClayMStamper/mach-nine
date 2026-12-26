//! The Windows desktop: pixels, UI elements, input and windows.

use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, Result, w};

/// Widest screenshot sent to the model. Bigger costs tokens and time.
const MAX_WIDTH: i32 = 1366;
const MAX_ELEMENTS: usize = 150;

// ---------------------------------------------------------------- pixels

/// The monitor holding the window the user is working in.
pub fn monitor() -> RECT {
    unsafe {
        let monitor = MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(monitor, &mut info);
        info.rcMonitor
    }
}

/// Size of the image sent for a monitor.
pub fn view_size(rect: RECT) -> (i32, i32) {
    let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
    if w <= MAX_WIDTH {
        (w, h)
    } else {
        (MAX_WIDTH, h * MAX_WIDTH / w)
    }
}

/// Copies a screen rectangle, scaled to `w`×`h`, as top-down BGRA.
fn grab(rect: RECT, w: i32, h: i32) -> Vec<u8> {
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen = GetDC(None);
        let memory = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let previous = SelectObject(memory, bitmap.into());
        SetStretchBltMode(memory, HALFTONE);
        let _ = StretchBlt(
            memory,
            0,
            0,
            w,
            h,
            Some(screen),
            rect.left,
            rect.top,
            rect.right - rect.left,
            rect.bottom - rect.top,
            SRCCOPY,
        );
        SelectObject(memory, previous);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        GetDIBits(
            memory,
            bitmap,
            0,
            h as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        ReleaseDC(None, screen);
    }
    pixels
}

/// A JPEG of the monitor, held in memory and never written to disk.
pub fn screenshot(rect: RECT) -> Vec<u8> {
    let (w, h) = view_size(rect);
    let mut jpeg = Vec::new();
    let _ = jpeg_encoder::Encoder::new(&mut jpeg, 70).encode(
        &grab(rect, w, h),
        w as u16,
        h as u16,
        jpeg_encoder::ColorType::Bgra,
    );
    jpeg
}

/// Watches the screen locally until it stops changing, so the model is only
/// shown finished frames and nobody sleeps longer than needed.
pub fn settle(max: Duration) {
    let rect = monitor();
    let start = Instant::now();
    let mut last = grab(rect, 96, 54);
    let mut quiet = 0;
    while start.elapsed() < max && quiet < 2 {
        sleep(Duration::from_millis(50));
        let next = grab(rect, 96, 54);
        let changed = last
            .chunks(4)
            .zip(next.chunks(4))
            .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 12))
            .count();
        // A few pixels is a blinking caret, not an animation.
        quiet = if changed <= 5 { quiet + 1 } else { 0 };
        last = next;
    }
}

// ---------------------------------------------------------------- elements

pub struct Element {
    pub kind: &'static str,
    pub name: String,
    pub value: String,
    /// Centre, in screen pixels.
    pub x: i32,
    pub y: i32,
}

#[allow(non_upper_case_globals)] // Windows names its constants this way
fn kind(control: UIA_CONTROLTYPE_ID) -> Option<&'static str> {
    Some(match control {
        UIA_ButtonControlTypeId | UIA_SplitButtonControlTypeId => "button",
        UIA_CheckBoxControlTypeId => "checkbox",
        UIA_ComboBoxControlTypeId => "combobox",
        UIA_EditControlTypeId => "edit",
        UIA_HyperlinkControlTypeId => "link",
        UIA_ListItemControlTypeId | UIA_DataItemControlTypeId => "item",
        UIA_MenuItemControlTypeId => "menuitem",
        UIA_RadioButtonControlTypeId => "radio",
        UIA_TabItemControlTypeId => "tab",
        UIA_TreeItemControlTypeId => "treeitem",
        UIA_DocumentControlTypeId => "document",
        UIA_SliderControlTypeId => "slider",
        UIA_TextControlTypeId => "text",
        _ => return None,
    })
}

/// The accessibility tree: what is on screen as text, which is far quicker
/// for a model to read than pixels.
pub struct Ui(IUIAutomation);

impl Ui {
    pub fn new() -> Result<Self> {
        unsafe { CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).map(Ui) }
    }

    /// Visible controls of the foreground window.
    pub fn elements(&self, on: RECT) -> Vec<Element> {
        self.try_elements(on).unwrap_or_default()
    }

    fn try_elements(&self, on: RECT) -> Result<Vec<Element>> {
        let mut out = Vec::new();
        unsafe {
            let cache = self.0.CreateCacheRequest()?;
            for property in [
                UIA_NamePropertyId,
                UIA_ControlTypePropertyId,
                UIA_BoundingRectanglePropertyId,
                UIA_IsOffscreenPropertyId,
                UIA_IsPasswordPropertyId,
                UIA_ValueValuePropertyId,
            ] {
                cache.AddProperty(property)?;
            }
            cache.AddPattern(UIA_ValuePatternId)?;
            let root = self.0.ElementFromHandle(GetForegroundWindow())?;
            let found = root.FindAllBuildCache(
                TreeScope_Descendants,
                &self.0.ControlViewCondition()?,
                &cache,
            )?;
            for i in 0..found.Length()? {
                let element = found.GetElement(i)?;
                let Some(kind) = kind(element.CachedControlType()?) else {
                    continue;
                };
                if element.CachedIsOffscreen()?.as_bool() {
                    continue;
                }
                let r = element.CachedBoundingRectangle()?;
                let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
                if r.right <= r.left || x < on.left || x >= on.right || y < on.top || y >= on.bottom
                {
                    continue;
                }
                let name = clip(&String::from_utf16_lossy(
                    &element.CachedName().unwrap_or_default(),
                ));
                let value = if element.CachedIsPassword()?.as_bool() {
                    "(password, hidden)".to_string()
                } else {
                    element
                        .GetCachedPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        .and_then(|p| p.CachedValue())
                        .map(|v| clip(&String::from_utf16_lossy(&v)))
                        .unwrap_or_default()
                };
                let worth_listing = !name.is_empty()
                    || !value.is_empty()
                    || matches!(kind, "edit" | "document" | "combobox" | "checkbox");
                if worth_listing {
                    out.push(Element {
                        kind,
                        name,
                        value,
                        x,
                        y,
                    });
                }
            }
        }
        if out.len() > MAX_ELEMENTS {
            out.retain(|e| e.kind != "text");
            out.truncate(MAX_ELEMENTS);
        }
        Ok(out)
    }

    /// Kind and name of the control under a point.
    pub fn at(&self, x: i32, y: i32) -> Option<(&'static str, String)> {
        unsafe {
            let element = self.0.ElementFromPoint(POINT { x, y }).ok()?;
            let kind = kind(element.CurrentControlType().ok()?)?;
            Some((kind, String::from_utf16_lossy(&element.CurrentName().ok()?)))
        }
    }

    pub fn password_focused(&self) -> bool {
        unsafe {
            self.0
                .GetFocusedElement()
                .and_then(|e| e.CurrentIsPassword())
                .is_ok_and(|p| p.as_bool())
        }
    }
}

fn clip(text: &str) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(100) {
        Some((end, _)) => format!("{}…", &flat[..end]),
        None => flat,
    }
}

// ---------------------------------------------------------------- windows

pub fn title(window: HWND) -> String {
    let mut buffer = [0u16; 256];
    let length = unsafe { GetWindowTextW(window, &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

/// Titled windows the user could switch to.
pub fn windows() -> Vec<(HWND, String)> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        unsafe {
            let list = &mut *(list.0 as *mut Vec<(HWND, String)>);
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
            let tool = GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0;
            if IsWindowVisible(window).as_bool() && cloaked == 0 && !tool {
                let title = title(window);
                if !title.is_empty() && title != "Program Manager" {
                    list.push((window, title));
                }
            }
        }
        BOOL(1)
    }
    let mut list: Vec<(HWND, String)> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&raw mut list as isize));
    }
    list
}

pub fn activate(window: HWND) {
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        // Windows only lets the latest sender of input take the foreground.
        send(&[mouse(MOUSEEVENTF_MOVE, 0, 0, 0)]);
        let _ = SetForegroundWindow(window);
    }
}

pub fn focus(query: &str) -> std::result::Result<(), String> {
    let query = query.to_lowercase();
    let (window, _) = windows()
        .into_iter()
        .find(|(_, t)| !query.is_empty() && t.to_lowercase().contains(&query))
        .ok_or_else(|| format!("no window title contains {query:?}"))?;
    activate(window);
    Ok(())
}

/// Launches an app, file or URL the way the Run box would, then waits for it.
pub fn open(target: &str) -> std::result::Result<(), String> {
    let before = unsafe { GetForegroundWindow() };
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(target),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err(format!("Windows could not open {target:?}"));
    }
    let start = Instant::now();
    while unsafe { GetForegroundWindow() } == before && start.elapsed() < Duration::from_secs(5) {
        sleep(Duration::from_millis(50));
    }
    Ok(())
}

// ---------------------------------------------------------------- input

fn send(inputs: &[INPUT]) {
    unsafe {
        SendInput(inputs, size_of::<INPUT>() as i32);
    }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, dx: i32, dy: i32, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn keyboard(key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: key,
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn place(x: i32, y: i32) {
    // SendInput rather than SetCursorPos, so the event is marked as injected
    // and the front end can tell it apart from the user's own mouse.
    let (left, top, width, height) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
    };
    let normal = |at: i32, size: i32| ((at as i64 * 65536 + size as i64 / 2) / size as i64) as i32;
    send(&[mouse(
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        normal(x - left, width),
        normal(y - top, height),
        0,
    )]);
}

/// Moves the cursor, gliding so a person can follow where it is going.
pub fn move_to(x: i32, y: i32, glide: Duration) {
    let mut from = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut from);
    }
    let frames = (glide.as_millis() / 8) as i32;
    for i in 1..frames {
        place(
            from.x + (x - from.x) * i / frames,
            from.y + (y - from.y) * i / frames,
        );
        sleep(Duration::from_millis(8));
    }
    place(x, y);
}

pub fn click(right: bool, times: u32) {
    let (down, up) = if right {
        (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP)
    } else {
        (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP)
    };
    for _ in 0..times {
        send(&[mouse(down, 0, 0, 0), mouse(up, 0, 0, 0)]);
        sleep(Duration::from_millis(20));
    }
}

pub fn drag(from: (i32, i32), to: (i32, i32), glide: Duration) {
    move_to(from.0, from.1, glide);
    send(&[mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0)]);
    sleep(Duration::from_millis(50));
    move_to(to.0, to.1, glide.max(Duration::from_millis(150)));
    sleep(Duration::from_millis(50));
    send(&[mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0)]);
}

/// Positive scrolls up, negative down.
pub fn scroll(notches: i32) {
    send(&[mouse(MOUSEEVENTF_WHEEL, 0, 0, notches * 120)]);
}

/// Types text as Unicode, so keyboard layout does not matter.
/// `keep_going` is checked often enough that a long text can be interrupted.
pub fn type_text(text: &str, keep_going: impl Fn() -> bool) {
    for (i, unit) in text.replace('\r', "").encode_utf16().enumerate() {
        if i % 16 == 0 {
            if !keep_going() {
                return;
            }
            sleep(Duration::from_millis(4));
        }
        let key = match unit {
            10 => Some(VK_RETURN),
            9 => Some(VK_TAB),
            _ => None,
        };
        match key {
            Some(key) => send(&[
                keyboard(key, 0, KEYBD_EVENT_FLAGS(0)),
                keyboard(key, 0, KEYEVENTF_KEYUP),
            ]),
            None => send(&[
                keyboard(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE),
                keyboard(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
            ]),
        }
    }
}

fn parse_key(name: &str) -> Option<VIRTUAL_KEY> {
    Some(match name {
        "ctrl" | "control" => VK_CONTROL,
        "shift" => VK_SHIFT,
        "alt" => VK_MENU,
        "win" | "cmd" | "super" | "meta" => VK_LWIN,
        "enter" | "return" => VK_RETURN,
        "tab" => VK_TAB,
        "esc" | "escape" => VK_ESCAPE,
        "space" => VK_SPACE,
        "backspace" => VK_BACK,
        "delete" | "del" => VK_DELETE,
        "insert" => VK_INSERT,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" | "pgup" => VK_PRIOR,
        "pagedown" | "pgdn" => VK_NEXT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "plus" => VK_OEM_PLUS,
        "minus" => VK_OEM_MINUS,
        _ => {
            if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
                return (1..=24).contains(&n).then(|| VIRTUAL_KEY(VK_F1.0 + n - 1));
            }
            let mut chars = name.chars();
            let (c, None) = (chars.next()?, chars.next()) else {
                return None;
            };
            let code = unsafe { VkKeyScanW(c as u16) };
            if code == -1 {
                return None;
            }
            VIRTUAL_KEY(code as u16 & 0xff)
        }
    })
}

/// Presses a combination such as `ctrl+shift+t`.
pub fn press(combo: &str) -> std::result::Result<(), String> {
    let keys = combo
        .to_lowercase()
        .split('+')
        .map(|k| parse_key(k.trim()).ok_or_else(|| format!("unknown key {k:?} in {combo:?}")))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let flags = |key: VIRTUAL_KEY| {
        let extended = [
            VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_INSERT,
            VK_DELETE, VK_LWIN,
        ];
        if extended.contains(&key) {
            KEYEVENTF_EXTENDEDKEY
        } else {
            KEYBD_EVENT_FLAGS(0)
        }
    };
    let down = keys.iter().map(|&k| keyboard(k, 0, flags(k)));
    let up = keys
        .iter()
        .rev()
        .map(|&k| keyboard(k, 0, flags(k) | KEYEVENTF_KEYUP));
    send(&down.chain(up).collect::<Vec<_>>());
    Ok(())
}
