//! Starts a program the way Claude starts its tools: told to keep its first window
//! hidden. Windows then hides the first ordinary window, whatever that may be.

use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation};
use windows::Win32::System::Threading::*;
use windows::core::PWSTR;

fn main() {
    use std::os::windows::io::AsRawHandle;
    let line: Vec<String> = std::env::args()
        .skip(1)
        .map(|a| format!("\"{a}\""))
        .collect();
    let mut line: Vec<u16> = line.join(" ").encode_utf16().chain([0]).collect();
    let ends = [
        HANDLE(std::io::stdin().as_raw_handle()),
        HANDLE(std::io::stdout().as_raw_handle()),
        HANDLE(std::io::stderr().as_raw_handle()),
    ];
    let mut started = PROCESS_INFORMATION::default();
    let mut code = 1;
    unsafe {
        for end in ends {
            let inherit = HANDLE_FLAGS(HANDLE_FLAG_INHERIT.0);
            let _ = SetHandleInformation(end, inherit.0, inherit);
        }
        let how = STARTUPINFOW {
            cb: size_of::<STARTUPINFOW>() as u32,
            dwFlags: STARTF_USESHOWWINDOW | STARTF_USESTDHANDLES,
            wShowWindow: 0,
            hStdInput: ends[0],
            hStdOutput: ends[1],
            hStdError: ends[2],
            ..Default::default()
        };
        let line = Some(PWSTR(line.as_mut_ptr()));
        let flags = CREATE_NO_WINDOW;
        CreateProcessW(
            None,
            line,
            None,
            None,
            true,
            flags,
            None,
            None,
            &how,
            &mut started,
        )
        .expect("it could not be started");
        WaitForSingleObject(started.hProcess, INFINITE);
        let _ = GetExitCodeProcess(started.hProcess, &mut code);
    }
    std::process::exit(code as i32);
}
