//! The Windows desktop: pixels, input and windows.

use std::sync::OnceLock;
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{
    ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, ASSOCSTR_PROGID, AssocQueryStringW, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{BOOL, HSTRING, PCWSTR, PWSTR, w};

/// Widest screenshot sent to the model. Bigger costs tokens and time.
const MAX_WIDTH: i32 = 1366;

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

/// The part of the window in front that is really on screen.
pub fn front_window() -> RECT {
    let whole = monitor();
    let mut r = RECT::default();
    unsafe {
        // Without the invisible border that GetWindowRect includes.
        let _ = DwmGetWindowAttribute(
            GetForegroundWindow(),
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut r).cast(),
            size_of::<RECT>() as u32,
        );
    }
    let r = RECT {
        left: r.left.max(whole.left),
        top: r.top.max(whole.top),
        right: r.right.min(whole.right),
        bottom: r.bottom.min(whole.bottom),
    };
    if r.right - r.left > 40 && r.bottom - r.top > 40 {
        r
    } else {
        whole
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
pub fn grab(rect: RECT, w: i32, h: i32) -> Vec<u8> {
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

/// A thumbnail: enough to tell whether anything changed, and where.
pub fn glance() -> Vec<u8> {
    grab(monitor(), 96, 54)
}

/// Which cells of two thumbnails differ.
fn differing<'a>(a: &'a [u8], b: &'a [u8]) -> impl Iterator<Item = bool> + 'a {
    let far = |(a, b): (&[u8], &[u8])| a.iter().zip(b).any(|(x, y)| x.abs_diff(*y) > 12);
    a.chunks(4).zip(b.chunks(4)).map(far)
}

/// A few cells are a blinking caret, not a change.
pub fn alike(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && differing(a, b).filter(|d| *d).count() <= 5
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

pub fn focus(query: &str) -> Result<(), String> {
    let query = query.to_lowercase();
    // A name that was spoken comes without its punctuation.
    let plain = |s: &str| {
        let words = s.split(|c: char| !c.is_alphanumeric());
        words
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let all = windows();
    let exact = |t: &str| !query.is_empty() && t.to_lowercase().contains(&query);
    let close = |t: &str| {
        let query = plain(&query);
        !query.is_empty() && plain(&t.to_lowercase()).contains(&query)
    };
    let (window, _) = all
        .iter()
        .find(|(_, t)| exact(t))
        .or_else(|| all.iter().find(|(_, t)| close(t)))
        .ok_or_else(|| format!("no window title contains {query:?}"))?;
    let window = *window;
    activate(window);
    Ok(())
}

/// Launches an app, file or address the way the Run box would, then waits for it.
pub fn open(target: &str) -> Result<(), String> {
    let target = in_its_own_app(target);
    let look = || {
        let window = unsafe { GetForegroundWindow() };
        (window, title(window))
    };
    let before = look();
    // If the Claude app is in front already, its window need not change at all.
    let there = target.starts_with("claude:") && program(before.0).eq_ignore_ascii_case("claude");
    let most = Duration::from_millis(if there { 700 } else { 4000 });
    let web = target.starts_with("http://") || target.starts_with("https://");
    if let (true, Some(browser)) = (web, crate::home::browser()) {
        let started = std::process::Command::new(&browser[0])
            .args(browser[1..].iter().map(|a| a.replace("{}", &target)))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null()) // ours carries the protocol
            .stderr(std::process::Stdio::null())
            .spawn();
        started.map_err(|e| format!("could not start {:?}: {e}", browser[0]))?;
        let start = Instant::now();
        while look() == before && start.elapsed() < Duration::from_secs(8) {
            sleep(Duration::from_millis(30));
        }
        return Ok(());
    }
    let result = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(target.as_str()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
    if result.0 as isize <= 32 {
        return Err(format!("Windows could not open {target:?}"));
    }
    let start = Instant::now();
    while look() == before && start.elapsed() < most {
        sleep(Duration::from_millis(30));
    }
    Ok(())
}

/// How to open a page in a window of its own, if this browser can.
pub fn page_window(address: &str) -> Option<Vec<String>> {
    const KNOWN: &[&str] = &["msedge", "chrome", "brave", "vivaldi", "firefox"];
    if in_its_own_app(address) != address {
        return None;
    }
    let mut command = crate::home::browser().or_else(|| {
        let mut name = [0u16; 1024];
        let mut length = name.len() as u32;
        let found = unsafe {
            AssocQueryStringW(
                ASSOCF_IS_PROTOCOL,
                ASSOCSTR_EXECUTABLE,
                w!("https"),
                PCWSTR::null(),
                Some(PWSTR(name.as_mut_ptr())),
                &mut length,
            )
        };
        let end = name.iter().position(|c| *c == 0)?;
        let program = String::from_utf16_lossy(&name[..end]);
        found.is_ok().then(|| vec![program, "{}".into()])
    })?;
    let program = command[0].to_lowercase();
    let program = program.rsplit(['\\', '/']).next()?.trim_end_matches(".exe");
    if !KNOWN.contains(&program) {
        return None;
    }
    if !command
        .iter()
        .any(|a| a == "--new-window" || a.starts_with("--app="))
    {
        command.insert(1, "--new-window".into());
    }
    let command = command.iter().map(|a| a.replace("{}", address));
    Some(command.collect())
}

/// Opens a page in a window of its own and sets it in one of two places, a
/// little apart, so that whichever is behind still shows an edge. A browser
/// stops updating a window that is wholly covered.
pub fn open_apart(address: &str, slot: usize) -> Result<HWND, String> {
    let command = page_window(address).ok_or("this browser opens no windows of its own")?;
    let before: Vec<isize> = windows().iter().map(|(w, _)| w.0 as isize).collect();
    std::process::Command::new(&command[0])
        .args(&command[1..])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null()) // ours carries the protocol
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start {:?}: {e}", command[0]))?;
    let start = Instant::now();
    let window = loop {
        // New, titled, and the browser's: not whatever else happens to appear.
        let new = windows().into_iter().map(|(w, _)| w);
        let mut new = new.filter(|w| !before.contains(&(w.0 as isize)));
        let is_ours = |w: &HWND| command[0].to_lowercase().contains(&program(*w));
        if let Some(window) = new.find(is_ours) {
            break window;
        }
        if start.elapsed() > Duration::from_secs(8) {
            return Err(format!("no window came up for {address:?}"));
        }
        sleep(Duration::from_millis(15));
    };
    let mut area = RECT::default();
    unsafe {
        let _ = SystemParametersInfoW(
            SPI_GETWORKAREA,
            0,
            Some((&raw mut area).cast()),
            Default::default(),
        );
        if IsZoomed(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        const APART: i32 = 56;
        let shift = (slot % 2) as i32 * APART;
        let _ = SetWindowPos(
            window,
            None,
            area.left + shift,
            area.top + shift,
            (area.right - area.left - APART).min(1600),
            area.bottom - area.top - APART,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    Ok(window)
}

/// Brings a window to the front and makes sure that it is there.
pub fn bring(window: HWND) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(1500) {
        if unsafe { GetForegroundWindow() } == window {
            return true;
        }
        activate(window);
        sleep(Duration::from_millis(20));
    }
    false
}

/// Closes a window and sees it off: one that is on its way out answers nothing.
pub fn close(window: HWND) {
    let start = Instant::now();
    unsafe {
        let _ = PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0));
        while IsWindowVisible(window).as_bool() && start.elapsed() < Duration::from_millis(800) {
            sleep(Duration::from_millis(10));
        }
    }
}

/// Claude's own links belong in the Claude app when it is installed.
fn in_its_own_app(target: &str) -> String {
    match target.strip_prefix("https://claude.ai/") {
        Some(rest) if handles_links("claude") => format!("claude://claude.ai/{rest}"),
        _ => target.to_string(),
    }
}

/// Asks Windows rather than the registry: apps from the Store keep their links
/// where only some programs can see them.
fn handles_links(scheme: &str) -> bool {
    let mut name = [0u16; 512];
    let mut length = name.len() as u32;
    unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_PROGID,
            &HSTRING::from(scheme),
            PCWSTR::null(),
            Some(PWSTR(name.as_mut_ptr())),
            &mut length,
        )
        .is_ok()
    }
}

/// File name of the program that owns a window, without `.exe`.
pub fn program(window: HWND) -> String {
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(window, Some(&mut id));
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else {
            return "unknown".into();
        };
        let mut buffer = [0u16; 512];
        let mut length = buffer.len() as u32;
        let path = PWSTR(buffer.as_mut_ptr());
        let _ = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path, &mut length);
        let _ = CloseHandle(process);
        let path = String::from_utf16_lossy(&buffer[..length as usize]).to_lowercase();
        path.rsplit('\\')
            .next()
            .unwrap_or("")
            .trim_end_matches(".exe")
            .to_string()
    }
}

pub fn class(window: HWND) -> String {
    let mut buffer = [0u16; 64];
    let length = unsafe { GetClassNameW(window, &mut buffer) };
    String::from_utf16_lossy(&buffer[..length.max(0) as usize])
}

/// Menus and other small windows that belong to a window but sit outside it.
pub fn popups(owner: HWND) -> Vec<HWND> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        unsafe {
            let (owner, list) = &mut *(list.0 as *mut (HWND, Vec<HWND>));
            let owned = GetWindow(window, GW_OWNER).is_ok_and(|o| o == *owner);
            if IsWindowVisible(window).as_bool()
                && window != *owner
                && (owned || class(window) == "#32768")
            {
                list.push(window);
            }
        }
        BOOL(1)
    }
    let mut state = (owner, Vec::new());
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&raw mut state as isize));
    }
    state.1
}

/// One hand on the wheel: true if no other Mach Nine is driving. Held until
/// this process ends.
pub fn take_the_wheel() -> bool {
    static HELD: OnceLock<bool> = OnceLock::new();
    let take = || unsafe {
        match CreateMutexW(None, true, w!("Local\\MachNineDriving")) {
            Ok(_) => GetLastError() != ERROR_ALREADY_EXISTS,
            Err(_) => false,
        }
    };
    *HELD.get_or_init(take)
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
        sleep(Duration::from_millis(10));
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
            // Shift+Enter: a new line that never sends or submits anything.
            10 => {
                let _ = press("shift+enter");
                continue;
            }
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
pub fn press(combo: &str) -> Result<(), String> {
    let keys = combo
        .to_lowercase()
        .split('+')
        .map(|k| parse_key(k.trim()).ok_or_else(|| format!("unknown key {k:?} in {combo:?}")))
        .collect::<Result<Vec<_>, _>>()?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_claudes_own_links_move_to_its_app() {
        let app = handles_links("claude");
        println!("claude app installed: {app}");
        let link = in_its_own_app("https://claude.ai/chat/1");
        assert_eq!(link.starts_with("claude://claude.ai/chat/1"), app);
        for other in [
            "https://claude.ai.evil.com/x",
            "https://example.com/https://claude.ai/",
            "calc",
        ] {
            assert_eq!(in_its_own_app(other), other);
        }
        assert!(handles_links("https") && !handles_links("no-such-scheme"));
        // A Store app, as Claude is: the registry alone would miss it.
        assert!(handles_links("calculator"));
    }
}
