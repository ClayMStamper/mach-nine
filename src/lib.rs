//! Mach Nine: fast desktop control for Claude, on top of the Claude CLI.
//!
//! `mach9` has two roles. `mach9` is the front end that drives `claude`.
//! `mach9 mcp` is the tool server `claude` starts to see and act on the desktop.

#[cfg(not(windows))]
compile_error!("Mach Nine only runs on Windows.");

mod bar;
mod busy;
#[cfg(test)]
mod chance;
mod desktop;
mod ears;
mod form;
mod front;
mod go;
mod home;
mod mcp;
mod mind;
mod overlay;
mod pace;
mod paint;
mod rest;
mod saved;
mod setup;
mod show;
mod trace;
mod ui;
mod watch;

use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};

/// Screenshot pixels, element rectangles and cursor positions must all agree.
fn see_real_pixels() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
}

/// What `mach9-app` does: a box to type into, over the same program.
pub fn app() {
    see_real_pixels();
    trace::start("bar");
    desktop::live_no_longer_than_parent();
    bar::run();
}

/// What `mach9` does.
pub fn main() {
    see_real_pixels();
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "trace") {
        return trace::show(args.get(1).map(String::as_str));
    }
    // Words that people and models try first must not be taken for a task.
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--version" | "-V" | "version"] => {
            return println!("mach9 {}", env!("CARGO_PKG_VERSION"));
        }
        ["say"] => {
            eprintln!("Say what? For example: mach9 say \"use the other resume from now on\"");
            std::process::exit(2);
        }
        ["say", ref words @ ..] => {
            if front::say(&words.join(" ")) {
                return println!("Passed on.");
            }
            eprintln!("Nothing took it: no Mach Nine is running, or it is too old to listen.");
            std::process::exit(1);
        }
        ["pace" | "speed"] => return println!("{}", pace::tell(pace::now())),
        ["pace" | "speed", ref words @ ..] => {
            let words = words.join(" ");
            let how = pace::named(&words).map(pace::Change::To);
            let Some(how) = how.or_else(|| pace::understood(&words)) else {
                eprintln!("How fast? For example: mach9 pace half, 30%, slower or full");
                std::process::exit(2);
            };
            match pace::settle(how) {
                Ok(percent) => return println!("{}, from now on", pace::tell(percent)),
                Err(error) => {
                    eprintln!("Could not keep that: {error}");
                    std::process::exit(1);
                }
            }
        }
        ["install" | "uninstall"] => {
            let done = match args[0].as_str() {
                "install" => setup::install(),
                _ => setup::uninstall(),
            };
            match done {
                Ok(said) => return println!("{said}"),
                Err(error) => {
                    eprintln!("{error}");
                    std::process::exit(1);
                }
            }
        }
        ["minds"] => return println!("{}", mind::report()),
        ["guide" | "--guide"] => {
            use std::io::Write;
            // Whoever reads it may close the pipe early.
            let _ = std::io::stdout().write_all(include_bytes!("../GUIDE.md"));
            return;
        }
        _ => {}
    }
    if let [act, window] = args.as_slice()
        && act == "raise"
        && window.parse::<isize>().is_ok()
    {
        std::process::exit(desktop::raise(window));
    }
    let first = args.first().map(String::as_str);
    let role = first
        .filter(|r| ["mcp", "watch"].contains(r))
        .unwrap_or("front");
    trace::start(role);
    desktop::live_no_longer_than_parent();
    match role {
        "mcp" => {
            mcp::serve();
            desktop::leave(0);
        }
        _ => front::run(args),
    }
}
