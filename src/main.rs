//! Mach Nine: fast desktop control for Claude, on top of the Claude CLI.
//!
//! One binary, two roles. `mach9` is the front end that drives `claude`.
//! `mach9 mcp` is the tool server `claude` starts to see and act on the desktop.

#[cfg(not(windows))]
compile_error!("Mach Nine only runs on Windows.");

mod busy;
mod desktop;
mod ears;
mod form;
mod front;
mod home;
mod mcp;
mod overlay;
mod trace;
mod ui;
mod watch;

use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

fn main() {
    // Screenshot pixels, element rectangles and cursor positions must all agree.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("mcp") => mcp::serve(),
        _ => front::run(args),
    }
}
