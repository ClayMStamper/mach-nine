//! What Mach Nine itself puts on screen: the "driving" banner, the ring that
//! points something out, and the question it asks before a risky step.

use std::sync::Once;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

/// Keeps its windows on screen until dropped or until its lifetime ends.
pub struct Overlay(u32, isize);

impl Overlay {
    /// Changes what a caption says, in place.
    pub fn say(&self, text: &str) {
        if self.0 == 0 {
            return;
        }
        let window = HWND(self.1 as *mut _);
        let (_, width) = fitted(text);
        unsafe {
            let _ = SetWindowTextW(window, &HSTRING::from(text));
            let left = (GetSystemMetrics(SM_CXSCREEN) - width) / 2;
            let _ = SetWindowPos(
                window,
                None,
                left,
                8,
                width,
                40,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }
}

/// What fits on one line, and how wide that is.
fn fitted(text: &str) -> (String, i32) {
    let text = crate::ui::clip(text, 110);
    let width = (text.chars().count() as i32 * 11 + 48).min(1240);
    (text, width)
}

impl Drop for Overlay {
    fn drop(&mut self) {
        if self.0 == 0 {
            return;
        }
        unsafe {
            let _ = PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Windows die with the thread that made them, so each overlay gets its own.
fn show(
    lifetime: Option<Duration>,
    build: impl FnOnce() -> Option<HWND> + Send + 'static,
) -> Overlay {
    let (ready, started) = mpsc::channel();
    thread::spawn(move || unsafe {
        let mut message = MSG::default();
        // Creates the message queue before anyone can post WM_QUIT to it.
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        let window = build().map_or(0, |w| w.0 as isize);
        if let Some(lifetime) = lifetime {
            SetTimer(None, 0, lifetime.as_millis() as u32, None);
        }
        let _ = ready.send((GetCurrentThreadId(), window));
        while GetMessageW(&mut message, None, 0, 0).0 > 0 && message.message != WM_TIMER {
            DispatchMessageW(&message);
        }
    });
    let (thread, window) = started.recv().unwrap_or((0, 0));
    Overlay(thread, window)
}

fn window(class: PCWSTR, text: &str, style: u32, x: i32, y: i32, w: i32, h: i32) -> Option<HWND> {
    unsafe {
        let window = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT,
            class,
            &HSTRING::from(text),
            WS_POPUP | WINDOW_STYLE(style),
            x,
            y,
            w,
            h,
            None,
            None,
            None,
            None,
        )
        .ok()?;
        let _ = SetLayeredWindowAttributes(window, COLORREF(0), 230, LWA_ALPHA);
        let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
        Some(window)
    }
}

fn caption(text: &str, center_x: i32, top: i32) -> Option<HWND> {
    const CENTERED_BOTH_WAYS: u32 = 0x201; // SS_CENTER | SS_CENTERIMAGE
    let (text, width) = fitted(text);
    let label = window(
        w!("STATIC"),
        &text,
        CENTERED_BOTH_WAYS,
        center_x - width / 2,
        top,
        width,
        40,
    )?;
    unsafe {
        let font = CreateFontW(
            -20,
            0,
            0,
            0,
            600,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            0,
            w!("Segoe UI"),
        );
        SendMessageW(
            label,
            WM_SETFONT,
            Some(WPARAM(font.0 as usize)),
            Some(LPARAM(1)),
        );
        let _ = ShowWindow(label, SW_SHOWNOACTIVATE);
    }
    Some(label)
}

/// A status line at the top of the primary monitor.
pub fn banner(text: &str, lifetime: Option<Duration>) -> Overlay {
    // The app says it in its own place.
    if crate::front::bar().is_some() {
        return Overlay(0, 0);
    }
    let text = text.to_string();
    show(lifetime, move || {
        let width = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        caption(&text, width / 2, 8)
    })
}

/// A red circle around a point, with an optional label under it.
pub fn ring(x: i32, y: i32, text: &str, lifetime: Duration) -> Overlay {
    const RADIUS: i32 = 40;
    static REGISTER: Once = Once::new();

    unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe { DefWindowProcW(h, m, w, l) }
    }

    let text = text.to_string();
    show(Some(lifetime), move || unsafe {
        REGISTER.call_once(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(procedure),
                hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
                hbrBackground: CreateSolidBrush(COLORREF(0x0030_30ff)), // 0x00BBGGRR
                lpszClassName: w!("MachNineRing"),
                ..Default::default()
            };
            RegisterClassW(&class);
        });
        let size = RADIUS * 2;
        if let Some(circle) = window(
            w!("MachNineRing"),
            "",
            0,
            x - RADIUS,
            y - RADIUS,
            size,
            size,
        ) {
            let outer = CreateEllipticRgn(0, 0, size, size);
            let inner = CreateEllipticRgn(6, 6, size - 6, size - 6);
            CombineRgn(Some(outer), Some(outer), Some(inner), RGN_DIFF);
            let _ = DeleteObject(inner.into());
            SetWindowRgn(circle, Some(outer), true); // the window now owns `outer`
            let _ = ShowWindow(circle, SW_SHOWNOACTIVATE);
        }
        if !text.is_empty() {
            caption(&text, x, y + RADIUS + 8);
        }
        None
    })
}

// ---------------------------------------------------------------- asking

#[derive(PartialEq, Clone, Copy, Debug)]
pub enum Answer {
    Once,
    Always,
    No,
    /// Nobody answered in time.
    Nobody,
}

/// Takes the front for a moment with a speck of our own, then gives it back.
/// Never through the desktop or another program, where a stray key could land.
pub fn wake() {
    unsafe {
        let window = GetForegroundWindow();
        let speck = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            w!("Static"),
            w!(""),
            WS_POPUP | WS_VISIBLE,
            0,
            0,
            1,
            1,
            None,
            None,
            None,
            None,
        );
        if let Ok(speck) = speck {
            crate::desktop::activate(speck);
            std::thread::sleep(std::time::Duration::from_millis(120));
            crate::desktop::activate(window);
            let _ = DestroyWindow(speck);
        }
    }
}

/// Asks the user. The model cannot answer: its only hand is this program,
/// which is busy waiting here. `No` is the default, and Esc means no.
pub fn ask(question: &str, detail: &str, always: Option<&str>, seconds: u32) -> Answer {
    const ONCE: i32 = 101;
    const ALWAYS: i32 = 102;
    const NO: i32 = 2; // IDCANCEL

    unsafe extern "system" fn tick(
        window: HWND,
        message: u32,
        elapsed: WPARAM,
        _: LPARAM,
        limit: isize,
    ) -> windows::core::HRESULT {
        if message == TDN_CREATED.0 as u32 {
            unsafe {
                let _ = SetWindowPos(
                    window,
                    Some(HWND_TOPMOST),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE,
                );
                let _ = SetForegroundWindow(window);
            }
        }
        if message == TDN_TIMER.0 as u32 && limit > 0 && elapsed.0 as isize >= limit * 1000 {
            unsafe {
                let _ = PostMessageW(
                    Some(window),
                    TDM_CLICK_BUTTON.0 as u32,
                    WPARAM(2),
                    LPARAM(0),
                );
            }
        }
        windows::core::HRESULT(0)
    }

    let (question, detail) = (HSTRING::from(question), HSTRING::from(detail));
    let always = always.map(|a| HSTRING::from(format!("Always allow this\n{a}")));
    let mut buttons = vec![TASKDIALOG_BUTTON {
        nButtonID: ONCE,
        pszButtonText: w!("Allow once"),
    }];
    if let Some(always) = &always {
        buttons.push(TASKDIALOG_BUTTON {
            nButtonID: ALWAYS,
            pszButtonText: PCWSTR(always.as_ptr()),
        });
    }
    buttons.push(TASKDIALOG_BUTTON {
        nButtonID: NO,
        pszButtonText: w!("Do not allow"),
    });
    let config = TASKDIALOGCONFIG {
        cbSize: size_of::<TASKDIALOGCONFIG>() as u32,
        dwFlags: TDF_CALLBACK_TIMER | TDF_USE_COMMAND_LINKS | TDF_ALLOW_DIALOG_CANCELLATION,
        pszWindowTitle: w!("Mach Nine"),
        Anonymous1: TASKDIALOGCONFIG_0 {
            pszMainIcon: TD_WARNING_ICON,
        },
        pszMainInstruction: PCWSTR(question.as_ptr()),
        pszContent: PCWSTR(detail.as_ptr()),
        cButtons: buttons.len() as u32,
        pButtons: buttons.as_ptr(),
        nDefaultButton: NO,
        pfCallback: Some(tick),
        lpCallbackData: seconds as isize,
        ..Default::default()
    };
    let start = std::time::Instant::now();
    let mut pressed = NO;
    // Who answered, for the record: a person, or some other program.
    static LAST: AtomicU8 = AtomicU8::new(0);
    unsafe extern "system" fn by_mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if code >= 0 && w.0 as u32 == WM_LBUTTONDOWN {
                let mouse = &*(l.0 as *const MSLLHOOKSTRUCT);
                LAST.store(1 + (mouse.flags & LLMHF_INJECTED != 0) as u8, Relaxed);
            }
            CallNextHookEx(None, code, w, l)
        }
    }
    unsafe extern "system" fn by_key(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if code >= 0 && w.0 as u32 == WM_KEYDOWN {
                let key = &*(l.0 as *const KBDLLHOOKSTRUCT);
                LAST.store(3 + (key.flags.0 & LLKHF_INJECTED.0 != 0) as u8, Relaxed);
            }
            CallNextHookEx(None, code, w, l)
        }
    }
    LAST.store(0, Relaxed);
    let hooks = unsafe {
        [
            SetWindowsHookExW(WH_MOUSE_LL, Some(by_mouse), None, 0),
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(by_key), None, 0),
        ]
    };
    let shown = unsafe { TaskDialogIndirect(&config, Some(&mut pressed), None, None) };
    for hook in hooks.into_iter().flatten() {
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
    let last = [
        "nothing",
        "a hand on the mouse",
        "a program's click",
        "a hand on the keyboard",
        "a program's key",
    ];
    crate::trace::event(
        "asked",
        serde_json::json!({"button": pressed, "ms": start.elapsed().as_millis() as u64,
            "shown": shown.is_ok(), "last input": last[LAST.load(Relaxed) as usize]}),
    );
    match pressed {
        ONCE => Answer::Once,
        ALWAYS => Answer::Always,
        _ if seconds > 0 && start.elapsed().as_secs() >= seconds as u64 => Answer::Nobody,
        _ => Answer::No,
    }
}
