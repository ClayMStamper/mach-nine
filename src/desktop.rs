//! The Windows desktop: pixels, input and windows.

use std::cell::Cell;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, INFINITE, OpenProcess, OpenProcessToken, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
    WaitForSingleObject,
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
    let mut pixels = vec![0u8; (w.max(0) * h.max(0) * 4) as usize];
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
    // With no monitor there is no picture, rather than an empty one.
    if w < 1 || h < 1 {
        return Vec::new();
    }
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
            // The user's own way to talk to us is no place to work in.
            let ours = class(window) == crate::bar::CLASS;
            if IsWindowVisible(window).as_bool() && cloaked == 0 && !tool && !ours {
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

pub fn activate(window: HWND) -> bool {
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        // Windows only lets the latest sender of input take the foreground.
        send(&[mouse(MOUSEEVENTF_MOVE, 0, 0, 0)]);
        // Tests can have it refused, as Windows does when it likes.
        std::env::var_os("MACH9_REFUSED").is_none() && SetForegroundWindow(window).as_bool()
    }
}

/// Has a new process bring a window to the front. Windows drops our input while a
/// program run as administrator is in front, and then refuses us; but it lets
/// every process that has just begun come to the front once.
fn send_someone_new(window: HWND) -> i32 {
    let Ok(program) = std::env::current_exe() else {
        return 0;
    };
    let ended = std::process::Command::new(program)
        .args(["raise", &(window.0 as isize).to_string()])
        .env_remove("MACH9_REFUSED")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null()) // ours carries the protocol
        .stderr(std::process::Stdio::null())
        .creation_flags(windows::Win32::System::Threading::CREATE_NO_WINDOW.0)
        .status();
    ended.ok().and_then(|e| e.code()).unwrap_or(0)
}

/// What that process does. If even that is refused, it restores a speck of its own,
/// which makes it the program in front, and that one may hand the front on.
/// Says which of the two it took, or 0.
pub fn raise(window: &str) -> i32 {
    let Ok(window) = window.parse::<isize>() else {
        return 0;
    };
    let window = HWND(window as *mut _);
    let there = || {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(60) {
            if unsafe { GetForegroundWindow() } == window {
                return true;
            }
            sleep(Duration::from_millis(5));
        }
        false
    };
    activate(window);
    if there() {
        return 1;
    }
    unsafe {
        let style = WS_POPUP | WS_MINIMIZEBOX | WS_SYSMENU;
        let (class, name) = (w!("Static"), w!(""));
        let speck = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            name,
            style,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        );
        let Ok(speck) = speck else {
            return 0;
        };
        let _ = ShowWindow(speck, SW_SHOWMINIMIZED);
        let _ = ShowWindow(speck, SW_RESTORE);
        let _ = SetForegroundWindow(window);
        let done = there();
        let _ = DestroyWindow(speck);
        if done { 2 } else { 0 }
    }
}

/// Launches an app, file or address the way the Run box would, then waits for it.
pub fn open(target: &str) -> Result<(), String> {
    let target = in_its_own_app(target);
    let look = || {
        let window = unsafe { GetForegroundWindow() };
        (window, title(window))
    };
    let before = look();
    let all_before = windows();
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
        await_page(&browser[0], &all_before, Duration::from_secs(8));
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
    if let (true, Some(command)) = (web, page_window(&target)) {
        await_page(&command[0], &all_before, most);
        return Ok(());
    }
    let start = Instant::now();
    while look() == before && start.elapsed() < most {
        // Windows may keep a new window behind the one in use.
        let behind = |w: &HWND| *w != before.0 && !all_before.iter().any(|(b, _)| b == w);
        if start.elapsed() > Duration::from_millis(500)
            && let Some(new) = windows().into_iter().map(|(w, _)| w).find(behind)
        {
            bring(new);
            break;
        }
        sleep(Duration::from_millis(30));
    }
    Ok(())
}

/// Waits until a window of this browser is new or shows something else, and sees to
/// it that it is in front. Whatever else comes to the front is not the page.
fn await_page(browser: &str, before: &[(HWND, String)], most: Duration) {
    let browser = browser.to_lowercase();
    let is_page = |w: HWND| browser.contains(&program(w).to_lowercase());
    let start = Instant::now();
    while start.elapsed() < most {
        let front = unsafe { GetForegroundWindow() };
        let changed: Vec<HWND> = windows()
            .into_iter()
            .filter(|w| !before.contains(w) && is_page(w.0))
            .map(|(w, _)| w)
            .collect();
        if changed.contains(&front) {
            return;
        }
        // Windows may keep a new window behind the one in use.
        let new = |w: &&HWND| !before.iter().any(|(b, _)| b == *w);
        if start.elapsed() > Duration::from_millis(500)
            && let Some(page) = changed.iter().find(new).or(changed.first())
        {
            bring(*page);
            return;
        }
        sleep(Duration::from_millis(30));
    }
}

const BROWSERS: &[&str] = &["msedge", "chrome", "brave", "vivaldi", "firefox"];

pub fn is_browser(window: HWND) -> bool {
    BROWSERS.contains(&program(window).to_lowercase().as_str())
}

/// How to open a page in a window of its own, if this browser can.
pub fn page_window(address: &str) -> Option<Vec<String>> {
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
    if !BROWSERS.contains(&program) {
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
/// Somewhere on its title bar where a click does nothing but bring it forward: no
/// tab, no button, and nothing else on top.
fn bare_title(window: HWND) -> Option<(i32, i32)> {
    // Being on top is free to all; only the keyboard is not. Topmost and back
    // again leaves it above the others and no longer than that.
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_SHOWNOACTIVATE);
        }
        let as_it_is = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let pinned = GetWindowLongW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
        let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, as_it_is);
        if !pinned {
            let _ = SetWindowPos(window, Some(HWND_NOTOPMOST), 0, 0, 0, 0, as_it_is);
        }
    }
    let mut r = RECT::default();
    unsafe { GetWindowRect(window, &mut r) }.ok()?;
    for y in [16, 10, 24, 32] {
        for x in (r.left + 12..r.right - 12).rev().step_by(16) {
            let y = r.top + y;
            let on_top = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) };
            if on_top != window {
                continue;
            }
            let at = LPARAM(((y as u16 as u32) << 16 | x as u16 as u32) as isize);
            let mut part = 0;
            let answered = unsafe {
                SendMessageTimeoutW(
                    window,
                    WM_NCHITTEST,
                    WPARAM(0),
                    at,
                    SMTO_ABORTIFHUNG,
                    100,
                    Some(&mut part),
                )
            };
            if answered.0 == 0 {
                return None;
            }
            if part as u32 == HTCAPTION {
                return Some((x, y));
            }
        }
    }
    None
}

pub fn bring(window: HWND) -> bool {
    let start = Instant::now();
    let mut around = 0;
    while start.elapsed() < Duration::from_millis(2500) {
        // One that has just been put away can still have the front.
        if unsafe { GetForegroundWindow() == window && !IsIconic(window).as_bool() } {
            return true;
        }
        let allowed = activate(window);
        sleep(Duration::from_millis(20));
        // Refused. One that is being restored often takes the front too, but that
        // can be seen, so it comes second.
        if start.elapsed() > Duration::from_millis(100 + 500 * around) {
            around += 1;
            let mut helped = -1;
            // A notification of Windows can hold the keyboard, and then refuses
            // every request there is. It gives way to a click, as for anybody.
            let bare = (around >= 3 && !stopped()).then(|| bare_title(window));
            if let Some((x, y)) = bare.flatten() {
                helped = 3;
                move_to(x, y, Duration::ZERO);
                send(&[
                    mouse(MOUSEEVENTF_LEFTDOWN, 0, 0, 0),
                    mouse(MOUSEEVENTF_LEFTUP, 0, 0, 0),
                ]);
            } else if around % 2 == 1 {
                helped = send_someone_new(window);
            } else {
                let zoomed = unsafe { IsZoomed(window) }.as_bool();
                unsafe {
                    let _ = ShowWindow(window, SW_MINIMIZE);
                    let _ = ShowWindow(window, if zoomed { SW_SHOWMAXIMIZED } else { SW_RESTORE });
                }
            }
            crate::trace::event(
                "brought the long way",
                serde_json::json!({"allowed": allowed, "helped": helped, "try": around}),
            );
            // Restoring is animated, and asking again at once would undo it.
            let asked = Instant::now();
            while asked.elapsed() < Duration::from_millis(250)
                && unsafe { GetForegroundWindow() } != window
            {
                sleep(Duration::from_millis(10));
            }
        }
    }
    let front = unsafe { GetForegroundWindow() };
    let front = program(front);
    crate::trace::event("not brought", serde_json::json!({"front": front}));
    false
}

/// Presses the default button of a dialog, whatever has the focus.
pub fn accept(dialog: HWND) {
    const OK: usize = 1;
    unsafe {
        let _ = PostMessageW(Some(dialog), WM_COMMAND, WPARAM(OK), LPARAM(0));
    }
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
    let id = process(window);
    let name = program_of(id);
    if name != "applicationframehost" {
        return name;
    }
    // Calculator, Settings and their like all live in the same frame. Which one
    // it is, the window inside knows.
    unsafe extern "system" fn each(window: HWND, found: LPARAM) -> BOOL {
        let (frame, inside) = unsafe { &mut *(found.0 as *mut (u32, u32)) };
        let owner = process(window);
        if owner != *frame && class(window) == "Windows.UI.Core.CoreWindow" {
            *inside = owner;
        }
        BOOL::from(*inside == 0)
    }
    let mut found = (id, 0u32);
    unsafe {
        let _ = EnumChildWindows(Some(window), Some(each), LPARAM(&raw mut found as isize));
    }
    if found.1 == 0 {
        name
    } else {
        program_of(found.1)
    }
}

pub fn process(window: HWND) -> u32 {
    let mut id = 0;
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut id));
    }
    id
}

fn program_of(id: u32) -> String {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else {
            return "unknown".into();
        };
        let mut buffer = [0u16; 512];
        let mut length = buffer.len() as u32;
        let path = PWSTR(buffer.as_mut_ptr());
        let named = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, path, &mut length);
        let _ = CloseHandle(process);
        if named.is_err() {
            return "unknown".into();
        }
        let path = String::from_utf16_lossy(&buffer[..length as usize]).to_lowercase();
        path.rsplit('\\')
            .next()
            .unwrap_or("")
            .trim_end_matches(".exe")
            .to_string()
    }
}

/// Whether a window belongs to a program with more rights than ours. Windows
/// drops input sent to it, and tells nobody.
pub fn out_of_reach(window: HWND) -> bool {
    let elevated = |process| unsafe {
        let mut token = Default::default();
        // Not even allowed to ask: that is an answer.
        if OpenProcessToken(process, TOKEN_QUERY, &mut token).is_err() {
            return true;
        }
        let mut answer = TOKEN_ELEVATION::default();
        let mut length = 0;
        let size = size_of::<TOKEN_ELEVATION>() as u32;
        let into = Some((&raw mut answer).cast());
        let asked = GetTokenInformation(token, TokenElevation, into, size, &mut length);
        let _ = CloseHandle(token);
        asked.is_ok() && answer.TokenIsElevated != 0
    };
    static WE_ARE: OnceLock<bool> = OnceLock::new();
    if *WE_ARE.get_or_init(|| elevated(unsafe { GetCurrentProcess() })) {
        return false;
    }
    let id = process(window);
    let asked = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) };
    asked.is_ok_and(|process| {
        let higher = elevated(process);
        let _ = unsafe { CloseHandle(process) };
        higher
    })
}

/// Whether two windows belong together, as a dialog and its owner do.
pub fn related(a: HWND, b: HWND) -> bool {
    unsafe { GetAncestor(a, GA_ROOTOWNER) == GetAncestor(b, GA_ROOTOWNER) }
}

/// Whether a window is there to be worked in.
pub fn is_up(window: HWND) -> bool {
    unsafe { IsWindowVisible(window).as_bool() && !IsIconic(window).as_bool() }
}

/// A tool server without a front end has nobody to stop it, and a watcher
/// without one holds on to the hotkey. `MACH9_PARENT` is a process id.
pub fn live_no_longer_than_parent() {
    let parent = std::env::var("MACH9_PARENT").ok();
    let Some(id) = parent.and_then(|id| id.parse::<u32>().ok()) else {
        return;
    };
    std::thread::spawn(move || {
        unsafe {
            if let Ok(parent) = OpenProcess(PROCESS_SYNCHRONIZE, false, id) {
                WaitForSingleObject(parent, INFINITE);
            }
        }
        crate::trace::event("orphaned", serde_json::json!({"parent": id}));
        leave(3);
    });
}

/// Ends a process that has read other windows. The usual way has Windows clear up
/// its accessibility library first, and that can go round in circles for ever.
/// Every answer is flushed when it is given. Doing it here would wait for the thread
/// that answers, and an orphan would stay until its step was over.
pub fn leave(code: u32) -> ! {
    unsafe {
        use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        let _ = TerminateProcess(GetCurrentProcess(), code);
    }
    std::process::exit(code as i32)
}

pub fn is_running(id: u32) -> bool {
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, id) else {
            return false;
        };
        let waiting = WaitForSingleObject(process, 0) != windows::Win32::Foundation::WAIT_OBJECT_0;
        let _ = CloseHandle(process);
        waiting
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
/// this process ends. Waits this long for another to let go.
pub fn take_the_wheel(patience: Duration) -> bool {
    let start = Instant::now();
    loop {
        unsafe {
            match CreateMutexW(None, true, w!("Local\\MachNineDriving")) {
                Ok(wheel) if GetLastError() == ERROR_ALREADY_EXISTS => {
                    let _ = CloseHandle(wheel);
                }
                Ok(_) => return true,
                Err(_) => {}
            }
        }
        if start.elapsed() >= patience {
            return false;
        }
        sleep(Duration::from_millis(50));
    }
}

// ---------------------------------------------------------------- input

thread_local! {
    static LOST: Cell<bool> = const { Cell::new(false) };
}

/// The turn that input is being sent for: a file and what it must say.
static TURN: Mutex<Option<(PathBuf, String)>> = Mutex::new(None);

pub fn act_for(turn: Option<(PathBuf, String)>) {
    *TURN.lock().unwrap_or_else(|e| e.into_inner()) = turn;
}

/// The window that the step under way is for, and those that were there with it.
static MEANT: Mutex<Option<(isize, Vec<isize>)>> = Mutex::new(None);

pub fn meant_for(window: Option<(HWND, Vec<isize>)>) {
    let window = window.map(|(w, there)| (w.0 as isize, there));
    *MEANT.lock().unwrap_or_else(|e| e.into_inner()) = window;
}

/// Whether another window that was there all along has taken the place of the one
/// that this is for. A field of the same name may be waiting in it, with the
/// keyboard in it already, so nothing but the window itself can tell.
pub fn is_elsewhere(front: HWND) -> bool {
    let meant = MEANT.lock().unwrap_or_else(|e| e.into_inner());
    meant.as_ref().is_some_and(|(window, there)| {
        front.0 as isize != *window
            && there.contains(&(front.0 as isize))
            && !related(front, HWND(*window as *mut _))
    })
}

/// Whether the user has stopped us, however deep in some step we are.
pub fn stopped() -> bool {
    let turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let turn = turn.as_ref();
    turn.is_some_and(|(file, says)| std::fs::read_to_string(file).ok().as_ref() != Some(says))
}

/// Whether Windows has refused input since this was last asked, as it does
/// while the PC is locked or a prompt for an administrator is up.
pub fn input_was_refused() -> bool {
    LOST.replace(false)
}

fn send(inputs: &[INPUT]) {
    let sent = unsafe { SendInput(inputs, size_of::<INPUT>() as i32) };
    if (sent as usize) < inputs.len() {
        LOST.set(true);
    }
}

/// Lets go of keys that are held down, by the user or by anything else: with
/// Ctrl down, words are commands.
/// Waits until the pointer has stayed where it is for `quiet`, but no longer than `most`.
pub fn until_still(quiet: Duration, most: Duration) {
    let at = || {
        let mut at = POINT::default();
        let _ = unsafe { GetCursorPos(&mut at) };
        (at.x, at.y)
    };
    let (start, mut last, mut since) = (Instant::now(), at(), Instant::now());
    while since.elapsed() < quiet && start.elapsed() < most {
        std::thread::sleep(Duration::from_millis(30));
        let now = at();
        if now != last {
            (last, since) = (now, Instant::now());
        }
    }
}

fn free_hands() {
    let held = [
        VK_LSHIFT,
        VK_RSHIFT,
        VK_LCONTROL,
        VK_RCONTROL,
        VK_LMENU,
        VK_RMENU,
        VK_LWIN,
        VK_RWIN,
    ];
    for key in held {
        if unsafe { GetAsyncKeyState(key.0 as i32) } < 0 {
            crate::trace::event("let go", serde_json::json!({"key": key.0}));
            send(&[keyboard(key, 0, KEYEVENTF_KEYUP)]);
        }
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
    if frames > 1 {
        // Arrive, then press, as a hand does.
        sleep(Duration::from_millis(80));
    }
}

pub fn click(right: bool, times: u32) {
    // With Ctrl held down, a link would open somewhere else.
    free_hands();
    crate::show::press();
    // What appears because of it may push the rest of the page away.
    crate::rest::stir(false);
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
    crate::rest::stir(true);
    send(&[mouse(MOUSEEVENTF_WHEEL, 0, 0, notches * 120)]);
}

/// Windows of the Start menu hand typing on to one another.
fn is_start(window: HWND) -> bool {
    matches!(
        program(window).as_str(),
        "searchhost" | "searchapp" | "startmenuexperiencehost"
    )
}

/// How long an idle Notepad takes to look at a character that no key types, with
/// room to spare: at 8 ms most texts lost one, at 16 one in twelve, at 30 none.
const LATE: Duration = Duration::from_millis(30);

/// The key that types a character on the layout of the window in front, for
/// programs that lose track of characters without one. Browsers do not, and
/// there a layout could only get in the way.
fn key_for(unit: u16, layout: HKL) -> Option<(VIRTUAL_KEY, bool)> {
    let code = unsafe { VkKeyScanExW(unit, layout) } as u16;
    let (key, held) = (VIRTUAL_KEY(code & 0xff), code >> 8);
    // Only a plain key, or one with Shift. Never one that waits for another.
    let waits =
        unsafe { MapVirtualKeyExW(key.0 as u32, MAPVK_VK_TO_CHAR, Some(layout)) } >> 31 != 0;
    (code != u16::MAX && held <= 1 && !waits).then_some((key, held == 1))
}

/// The layout to type with, or none if characters are to be sent as they are.
fn layout_of(window: HWND) -> Option<HKL> {
    if matches!(
        class(window).as_str(),
        "Chrome_WidgetWin_1" | "MozillaWindowClass"
    ) {
        return None;
    }
    let layout = unsafe { GetKeyboardLayout(GetWindowThreadProcessId(window, None)) };
    // Chinese, Japanese and Korean compose words out of keys.
    let composes = matches!(layout.0 as usize & 0x3ff, 0x04 | 0x11 | 0x12);
    let capitals = unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1 != 0;
    (!composes && !capitals).then_some(layout)
}

/// The same text with one kind of line end.
pub fn one_line_end(text: &str) -> String {
    text.replace("\r\n", "\n").replace('\r', "\n")
}

/// Types text as Unicode, so keyboard layout does not matter. Stops when told
/// to, and when another window comes to the front: the rest is not meant for it.
pub fn type_text(text: &str) -> Result<(), String> {
    type_seeing(text, &mut |_| None)
}

/// The same, for a field that can be read. `lost` waits until everything typed so
/// far is there, and says how many UTF-16 units of its end never came, or `None`
/// if it cannot tell. Time alone does not tell: a program may be busy with what
/// came before, and Notepad now and then drops the end of a burst.
pub fn type_seeing(text: &str, lost: &mut dyn FnMut(&str) -> Option<usize>) -> Result<(), String> {
    let text = one_line_end(text);
    let front = unsafe { GetForegroundWindow() };
    let units: Vec<u16> = text.encode_utf16().collect();
    free_hands();
    let layout = layout_of(front);
    let so_far = |to: usize| String::from_utf16_lossy(&units[..to]);
    let mut again = 0;
    let mut i = 0;
    loop {
        // Programs with a layout are not browsers, and those are the ones that lose
        // characters. Each burst is looked at before the next.
        let late = |u: u16| u != 9 && u != 10 && layout.is_some_and(|l| key_for(u, l).is_none());
        let second = |at: usize| units.get(at).is_some_and(|u| (0xdc00..0xe000).contains(u));
        let next_late = units.get(i).is_some_and(|u| late(*u));
        let was_late = i > 0 && late(units[i - 1]);
        if i > 0 && layout.is_some() && !second(i) {
            let burst = i % 16 == 0 || i == units.len();
            if burst || next_late || was_late {
                match lost(&so_far(i)) {
                    Some(0) => {}
                    Some(n) if again < 5 => {
                        again += 1;
                        i -= n.min(i);
                        crate::trace::event("typed again", serde_json::json!({"units": n}));
                        continue;
                    }
                    _ if next_late || was_late => sleep(LATE),
                    _ => {}
                }
            }
        } else if second(i) && layout.is_some() {
            // The two halves of one character go together.
            sleep(LATE);
        }
        let Some(&unit) = units.get(i) else {
            return Ok(());
        };
        if i % 16 == 0 {
            if stopped() {
                return Err(TAKEN_OVER.into());
            }
            sleep(Duration::from_millis(4));
        }
        // Before every key: a window can close between any two of them.
        let now = unsafe { GetForegroundWindow() };
        if is_elsewhere(now) || now != front && !(is_start(now) && is_start(front)) {
            // A key that is on its way when a window closes goes to the next one of
            // the same program, and nothing that is looked at beforehand can tell.
            let last = match i {
                0 => "",
                _ => ". The last character may have landed there: look, and put it right",
            };
            return Err(format!(
                "{} came to the front after {i} of {} characters, so the rest was not typed{last}",
                program(now),
                units.len()
            ));
        }
        i += 1;
        let key = match unit {
            // Shift+Enter: a new line that never sends or submits anything.
            10 => {
                press("shift+enter")?;
                continue;
            }
            9 => Some(VK_TAB),
            _ => None,
        };
        let plain = layout.and_then(|l| key_for(unit, l));
        match key.map(|k| (k, false)).or(plain) {
            Some((key, shift)) => {
                let shift = |flags| shift.then(|| keyboard(VK_SHIFT, 0, flags));
                let mut all: Vec<INPUT> = shift(KEYBD_EVENT_FLAGS(0)).into_iter().collect();
                all.push(keyboard(key, 0, KEYBD_EVENT_FLAGS(0)));
                all.push(keyboard(key, 0, KEYEVENTF_KEYUP));
                all.extend(shift(KEYEVENTF_KEYUP));
                send(&all);
            }
            None if layout.is_some() => {
                // No key has this one. Such programs look at the character late,
                // so the next must not have arrived by then.
                send(&[keyboard(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE)]);
                send(&[keyboard(
                    VIRTUAL_KEY(0),
                    unit,
                    KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                )]);
            }
            None => send(&[
                keyboard(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE),
                keyboard(VIRTUAL_KEY(0), unit, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP),
            ]),
        }
    }
}

pub const TAKEN_OVER: &str = "the user took over. Stop now and say where you got to.";

/// A key by name, and whether it takes Shift to type it.
fn parse_key(name: &str) -> Option<(VIRTUAL_KEY, bool)> {
    let key = match name {
        "ctrl" | "control" => VK_CONTROL,
        "shift" => VK_SHIFT,
        "alt" => VK_MENU,
        "win" | "cmd" | "super" | "meta" | "windows" => VK_LWIN,
        "enter" | "return" => VK_RETURN,
        "tab" => VK_TAB,
        "esc" | "escape" => VK_ESCAPE,
        "space" | "spacebar" => VK_SPACE,
        "backspace" => VK_BACK,
        "delete" | "del" => VK_DELETE,
        "insert" | "ins" => VK_INSERT,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" | "pgup" | "page_up" => VK_PRIOR,
        "pagedown" | "pgdn" | "page_down" => VK_NEXT,
        "up" | "arrowup" => VK_UP,
        "down" | "arrowdown" => VK_DOWN,
        "left" | "arrowleft" => VK_LEFT,
        "right" | "arrowright" => VK_RIGHT,
        "plus" => VK_OEM_PLUS,
        "minus" => VK_OEM_MINUS,
        "menu" | "apps" => VK_APPS,
        "printscreen" | "prtsc" => VK_SNAPSHOT,
        _ => {
            if let Some(n) = name.strip_prefix('f').and_then(|n| n.parse::<u16>().ok()) {
                let there = (1..=24).contains(&n);
                return there.then(|| (VIRTUAL_KEY(VK_F1.0 + n - 1), false));
            }
            let mut chars = name.chars();
            let (c, None) = (chars.next()?, chars.next()) else {
                return None;
            };
            let code = unsafe { VkKeyScanW(u16::try_from(c as u32).ok()?) };
            if code == -1 {
                return None;
            }
            return Some((VIRTUAL_KEY(code as u16 & 0xff), code as u16 & 0x100 != 0));
        }
    };
    Some((key, false))
}

/// The names in `ctrl+shift+t`, or in several combinations one after another,
/// as in `ctrl+k ctrl+s`.
pub fn chords(combo: &str) -> Vec<Vec<String>> {
    let mut tidy = combo.trim().to_lowercase();
    while tidy.contains(" +") || tidy.contains("+ ") {
        tidy = tidy.replace(" +", "+").replace("+ ", "+");
    }
    let one = |chord: &str| {
        // The plus key itself: `ctrl++`, or a bare `+`.
        let (chord, plus) = match chord.strip_suffix('+') {
            Some(rest) if rest.is_empty() || rest.ends_with('+') => (rest, true),
            _ => (chord, false),
        };
        let mut keys: Vec<String> = Vec::new();
        if !chord.is_empty() {
            let chord = if plus {
                &chord[..chord.len() - 1]
            } else {
                chord
            };
            keys.extend(chord.split('+').map(String::from));
        }
        if plus {
            keys.push("plus".into());
        }
        keys
    };
    tidy.split_whitespace().map(one).collect()
}

fn keys_of(chord: &[String], combo: &str) -> Result<Vec<VIRTUAL_KEY>, String> {
    let mut keys = Vec::new();
    for name in chord {
        let found = parse_key(name).ok_or_else(|| format!("unknown key {name:?} in {combo:?}"))?;
        if found.1 && !keys.contains(&VK_SHIFT) {
            keys.push(VK_SHIFT);
        }
        keys.push(found.0);
    }
    Ok(keys)
}

/// Presses a combination such as `ctrl+shift+t`, or several in turn.
pub fn press(combo: &str) -> Result<(), String> {
    let chords = chords(combo);
    if chords.is_empty() {
        return Err("there is no key in that".into());
    }
    // All of them have to make sense before the first is pressed.
    let chords: Vec<Vec<VIRTUAL_KEY>> = chords
        .iter()
        .map(|c| keys_of(c, combo))
        .collect::<Result<_, _>>()?;
    let flags = |key: VIRTUAL_KEY| {
        let extended = [
            VK_UP,
            VK_DOWN,
            VK_LEFT,
            VK_RIGHT,
            VK_HOME,
            VK_END,
            VK_PRIOR,
            VK_NEXT,
            VK_INSERT,
            VK_DELETE,
            VK_LWIN,
            VK_APPS,
            VK_SNAPSHOT,
        ];
        if extended.contains(&key) {
            KEYEVENTF_EXTENDEDKEY
        } else {
            KEYBD_EVENT_FLAGS(0)
        }
    };
    for (i, keys) in chords.iter().enumerate() {
        if stopped() {
            return Err(TAKEN_OVER.into());
        }
        if i > 0 {
            sleep(Duration::from_millis(30));
        }
        // Only before the first: that one may be what leads somewhere else.
        let front = unsafe { GetForegroundWindow() };
        if i == 0 && is_elsewhere(front) {
            return Err(format!("{} came to the front", program(front)));
        }
        let moves = [
            VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_UP, VK_DOWN, VK_SPACE, VK_TAB,
        ];
        if keys.iter().any(|k| moves.contains(k)) {
            crate::rest::stir(true);
        }
        free_hands();
        let down = keys.iter().map(|&k| keyboard(k, 0, flags(k)));
        let up = keys.iter().rev();
        let up = up.map(|&k| keyboard(k, 0, flags(k) | KEYEVENTF_KEYUP));
        send(&down.chain(up).collect::<Vec<_>>());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combinations_are_read_the_ways_people_write_them() {
        let read = |c: &str| {
            let all = chords(c).iter().map(|k| k.join(",")).collect::<Vec<_>>();
            all.join(" / ")
        };
        for (combo, keys) in [
            ("ctrl+s", "ctrl,s"),
            ("Ctrl + Shift + T", "ctrl,shift,t"),
            ("ctrl+k ctrl+s", "ctrl,k / ctrl,s"),
            ("ctrl++", "ctrl,plus"),
            ("+", "plus"),
            ("tab tab enter", "tab / tab / enter"),
            ("  ", ""),
        ] {
            assert_eq!(read(combo), keys, "{combo:?}");
        }
    }

    #[test]
    fn a_key_that_takes_shift_gets_it_and_nonsense_gets_nothing() {
        let keys = |c: &str| keys_of(&chords(c)[0], c);
        assert_eq!(
            keys("ctrl+a").unwrap(),
            [VK_CONTROL, VIRTUAL_KEY(b'A' as u16)]
        );
        let digit_free = keys("ctrl+?").unwrap();
        assert!(
            digit_free.len() == 3 && digit_free[1] == VK_SHIFT,
            "{digit_free:?}"
        );
        // Asked for already, it is not pressed twice.
        assert_eq!(keys("shift+?").unwrap().len(), 2);
        for wrong in [
            "ctrl+foo",
            "f25",
            "f0",
            "hyper+x",
            "ctrl+\u{1f600}",
            "ctrl++s",
            "+s",
        ] {
            assert!(keys(wrong).is_err(), "{wrong}");
        }
        assert!(press("").is_err() && press("ctrl+nothing").is_err());
    }

    #[test]
    fn no_combination_can_break_it() {
        crate::chance::often(4000, |c| {
            let combo = c.text(5);
            for chord in chords(&combo) {
                assert!(!chord.is_empty(), "{combo:?}");
                let _ = keys_of(&chord, &combo);
            }
        });
    }

    #[test]
    fn no_monitor_means_no_picture() {
        let none = RECT::default();
        assert_eq!(view_size(none), (0, 0));
        assert!(screenshot(none).is_empty() && grab(none, 0, 0).is_empty());
    }

    #[test]
    fn a_parent_that_is_gone_is_known_to_be() {
        assert!(is_running(std::process::id()));
        let mut brief = std::process::Command::new("cmd")
            .args(["/c", "exit"])
            .spawn()
            .unwrap();
        let id = brief.id();
        brief.wait().unwrap();
        assert!(!is_running(id));
    }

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
