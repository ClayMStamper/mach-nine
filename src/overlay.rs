//! Click-through drawings on top of the desktop: the "driving" banner and the
//! ring that points something out. Both are left out of screenshots.

use std::sync::Once;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, PCWSTR, w};

/// Keeps its windows on screen until dropped or until its lifetime ends.
pub struct Overlay(u32);

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

/// Windows die with the thread that made them, so each overlay gets its own.
fn show(lifetime: Option<Duration>, build: impl FnOnce() + Send + 'static) -> Overlay {
    let (ready, started) = mpsc::channel();
    thread::spawn(move || unsafe {
        let mut message = MSG::default();
        // Creates the message queue before anyone can post WM_QUIT to it.
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
        build();
        if let Some(lifetime) = lifetime {
            SetTimer(None, 0, lifetime.as_millis() as u32, None);
        }
        let _ = ready.send(GetCurrentThreadId());
        while GetMessageW(&mut message, None, 0, 0).0 > 0 && message.message != WM_TIMER {
            DispatchMessageW(&message);
        }
    });
    Overlay(started.recv().unwrap_or(0))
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

fn caption(text: &str, center_x: i32, top: i32) {
    const CENTERED_BOTH_WAYS: u32 = 0x201; // SS_CENTER | SS_CENTERIMAGE
    let width = (text.chars().count() as i32 * 11 + 48).min(900);
    let Some(label) = window(
        w!("STATIC"),
        text,
        CENTERED_BOTH_WAYS,
        center_x - width / 2,
        top,
        width,
        40,
    ) else {
        return;
    };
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
}

/// A status line at the top of the primary monitor.
pub fn banner(text: &str, lifetime: Option<Duration>) -> Overlay {
    let text = text.to_string();
    show(lifetime, move || {
        let width = unsafe { GetSystemMetrics(SM_CXSCREEN) };
        caption(&text, width / 2, 8);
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
    })
}
