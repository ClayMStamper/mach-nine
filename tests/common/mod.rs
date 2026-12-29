//! The practice ground: a local mock site, a throwaway browser and a direct
//! line to the tool server. Nothing here touches the user's own browser profile.
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

pub const ROLE: &str = "Gameplay Engineer";

/// Mach Nine, as every test starts it: it goes when the test does, and records
/// nothing of the windows that were there before.
pub fn mach9() -> Command {
    // Another build, to compare with.
    let exe = std::env::var("MACH9_EXE").unwrap_or(env!("CARGO_BIN_EXE_mach9").into());
    let mut command = Command::new(exe);
    let not_ours: Vec<String> = BEFORE.iter().map(|w| w.to_string()).collect();
    command
        .env("MACH9_PARENT", std::process::id().to_string())
        .env("MACH9_NOT_OURS", not_ours.join(","));
    command
}

/// Windows that were there before any test began. They are the user's.
pub static BEFORE: std::sync::LazyLock<Vec<isize>> = std::sync::LazyLock::new(|| {
    take_turns();
    windows().into_iter().map(|w| w.handle).collect()
});

/// There is one mouse, so one test program at a time. Windows gives the turn
/// back when the program ends, however it ends.
fn take_turns() {
    use windows::Win32::Foundation::{WAIT_ABANDONED, WAIT_OBJECT_0};
    use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject};
    // Held by a thread that never ends: a mutex belongs to its thread.
    let (sender, taken) = std::sync::mpsc::channel();
    thread::spawn(move || {
        let name = windows::core::w!("Local\\MachNineTests");
        let got = unsafe { WaitForSingleObject(CreateMutexW(None, false, name).unwrap(), 180_000) };
        let _ = sender.send(got == WAIT_OBJECT_0 || got == WAIT_ABANDONED);
        loop {
            thread::park();
        }
    });
    assert!(taken.recv().unwrap(), "another test program has the mouse");
}

pub struct Window {
    pub handle: isize,
    pub title: String,
    pub class: String,
}

pub fn windows() -> Vec<Window> {
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> windows::core::BOOL {
        let list = unsafe { &mut *(list.0 as *mut Vec<Window>) };
        let mut text = [0u16; 256];
        if unsafe { IsWindowVisible(window) }.as_bool() {
            let length = unsafe { GetWindowTextW(window, &mut text) } as usize;
            let title = String::from_utf16_lossy(&text[..length]);
            let length = unsafe { GetClassNameW(window, &mut text) } as usize;
            let class = String::from_utf16_lossy(&text[..length]);
            if !title.is_empty() {
                list.push(Window {
                    handle: window.0 as isize,
                    title,
                    class,
                });
            }
        }
        true.into()
    }
    let mut list: Vec<Window> = Vec::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut list as isize)) };
    list
}

pub fn front() -> isize {
    unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() }.0 as isize
}

/// Whether a window belongs to a program that runs as administrator.
pub fn out_of_reach(window: windows::Win32::Foundation::HWND) -> bool {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Security::*;
    use windows::Win32::System::Threading::*;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    let mut id = 0;
    unsafe {
        GetWindowThreadProcessId(window, Some(&mut id));
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else {
            return false;
        };
        let mut token = Default::default();
        let asked = OpenProcessToken(process, TOKEN_QUERY, &mut token);
        let _ = CloseHandle(process);
        if asked.is_err() {
            return true;
        }
        let mut answer = TOKEN_ELEVATION::default();
        let (at, size) = (&raw mut answer, size_of::<TOKEN_ELEVATION>() as u32);
        let told = GetTokenInformation(token, TokenElevation, Some(at.cast()), size, &mut 0);
        let _ = CloseHandle(token);
        told.is_ok() && answer.TokenIsElevated != 0
    }
}

fn close(window: isize) {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
    let _ = unsafe { PostMessageW(Some(HWND(window as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
}

/// Apps a test opens for itself. When it is over, windows of these kinds that
/// were not there when it began are closed, and no others.
pub struct Desk {
    kinds: Vec<&'static str>,
    before: Vec<isize>,
}

impl Desk {
    /// `kinds` are window classes, or `title:` and a whole title.
    pub fn clear(kinds: &[&'static str]) -> Self {
        LazyLock::force(&BEFORE);
        Desk {
            kinds: kinds.to_vec(),
            before: windows().iter().map(|w| w.handle).collect(),
        }
    }

    /// Closes what an earlier run left behind when it was cut off. Only for titles
    /// that nothing but these tests would ever make.
    pub fn sweep(title: &str) {
        for window in windows().iter().filter(|w| w.title.starts_with(title)) {
            close(window.handle);
        }
        thread::sleep(Duration::from_millis(300));
    }

    pub fn new_windows(&self) -> Vec<Window> {
        let ours = |w: &Window| {
            let kind = |k: &&str| {
                k.strip_prefix("title:")
                    .map_or(w.class == *k, |t| w.title == t)
            };
            !self.before.contains(&w.handle) && self.kinds.iter().any(kind)
        };
        windows().into_iter().filter(ours).collect()
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        for window in self.new_windows() {
            close(window.handle);
        }
        thread::sleep(Duration::from_millis(200));
    }
}

/// What a test leaves behind for whoever has to find out why it failed:
/// `target/forensics/<test>`, with every process's log and pictures of the
/// windows it worked in. It stays on this PC and git never sees it.
pub struct Case {
    pub folder: PathBuf,
    name: String,
    start: Instant,
}

impl Case {
    pub fn open() -> Self {
        LazyLock::force(&BEFORE);
        let name = test_name();
        let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("target/forensics");
        // A test may play several cases, and any of them may be the one that matters.
        static CASES: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let mut cases = CASES.lock().unwrap_or_else(|e| e.into_inner());
        let earlier = cases.iter().filter(|c| **c == name).count();
        cases.push(name.clone());
        let folder = target.join(if earlier == 0 {
            name.clone()
        } else {
            format!("{name}-{}", earlier + 1)
        });
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        Case {
            folder,
            name,
            start: Instant::now(),
        }
    }

    /// The story so far, as `mach9 trace` tells it.
    pub fn story(&self) -> String {
        let told = Command::new(env!("CARGO_BIN_EXE_mach9"))
            .arg("trace")
            .arg(&self.folder)
            .output();
        String::from_utf8_lossy(&told.unwrap().stdout).into_owned()
    }
}

impl Drop for Case {
    fn drop(&mut self) {
        let bad = thread::panicking();
        let story = self.story();
        let _ = std::fs::write(self.folder.join("story.txt"), &story);
        if bad {
            let lines: Vec<&str> = story.lines().collect();
            eprintln!("--- the last of {}", self.folder.display());
            lines[lines.len().saturating_sub(70)..]
                .iter()
                .for_each(|l| eprintln!("{l}"));
        }
        let results = self.folder.with_file_name("results.tsv");
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(results)
        {
            let now = std::time::SystemTime::UNIX_EPOCH
                .elapsed()
                .unwrap()
                .as_secs();
            let took = self.start.elapsed().as_secs_f32();
            let last = story.lines().last().unwrap_or("");
            let _ = writeln!(
                file,
                "{now}\t{}\t{}\t{took:.1}\t{last}",
                self.name,
                if bad { "FAILED" } else { "ok" }
            );
        }
    }
}

/// The test that is running. On the main thread, which has no such name, it is
/// read from the calls that led here.
fn test_name() -> String {
    match thread::current().name() {
        Some(name) if name != "main" => name.replace("::", "-"),
        _ => {
            let trace = std::backtrace::Backtrace::force_capture().to_string();
            let ours = trace
                .lines()
                .filter_map(|l| l.split_once(": "))
                .map(|(_, f)| f.trim());
            let mut ours = ours.filter(|f| {
                f.starts_with("ground::")
                    || f.starts_with("front::")
                    || f.starts_with("bench::")
                    || f.starts_with("roam::")
                    || f.starts_with("faults::")
                    || f.starts_with("hosted::")
            });
            let own = ours
                .rfind(|f| !f.contains("::common::"))
                .unwrap_or("unknown");
            own.trim_end_matches("::{{closure}}").replace("::", "-")
        }
    }
}

/// Serves the pages and remembers every submission, in order.
pub struct Site {
    pub port: u16,
    received: Arc<Mutex<Vec<(String, Value)>>>,
}

impl Site {
    pub fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let received = Arc::new(Mutex::new(Vec::new()));
        let log = received.clone();
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let log = log.clone();
                thread::spawn(move || answer(stream, &log));
            }
        });
        Site { port, received }
    }

    pub fn url(&self, path: &str) -> String {
        format!("http://127.0.0.1:{}{path}", self.port)
    }

    pub fn received(&self) -> Vec<(String, Value)> {
        self.received.lock().unwrap().clone()
    }
}

/// The job a page is about, by the first digit after its folder.
fn role(path: &str) -> &'static str {
    match path.split('/').nth(2).and_then(|id| id.chars().next()) {
        Some('8') => "Tools Programmer",
        Some('9') => "Engine Programmer",
        _ => ROLE,
    }
}

fn answer(mut stream: TcpStream, log: &Mutex<Vec<(String, Value)>>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut first = String::new();
    let _ = reader.read_line(&mut first);
    let mut length = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
            break;
        }
        if let Some(value) = line.to_lowercase().strip_prefix("content-length:") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let path = first.split(' ').nth(1).unwrap_or("/").to_string();
    let body = if let Some(id) = path.strip_prefix("/submit/") {
        let mut bytes = vec![0; length];
        let _ = reader.read_exact(&mut bytes);
        let value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        log.lock().unwrap().push((id.to_string(), value));
        "ok".to_string()
    } else if path.starts_with("/apply/") {
        include_str!("../ground/apply.html").replace("__ROLE__", role(&path))
    } else if path.starts_with("/careers/") {
        // Hosted forms sit in a frame inside the company's own page.
        let (page, query) = path.split_once('?').unwrap_or((&path, ""));
        let query = if query.is_empty() {
            String::new()
        } else {
            format!("?{query}")
        };
        include_str!("../ground/careers.html")
            .replace("__ROLE__", role(&path))
            .replace("__ID__", page.rsplit('/').next().unwrap_or(""))
            .replace("__QUERY__", &query)
    } else if path.starts_with("/modern/") {
        include_str!("../ground/modern.html").to_string()
    } else if path.starts_with("/host") {
        include_str!("../ground/host.html").to_string()
    } else if let Some(port) = path.strip_prefix("/framed/") {
        // Another name for the same place is another site to the browser, which
        // then keeps the frame in a process of its own, as it does with real hosts.
        format!(
            "<!doctype html><meta charset=utf-8><title>Join us: Host form</title><style>body{{margin:0;font:16px system-ui}}iframe{{border:0;width:760px;height:2400px;float:right}}</style><h1>Practice Studio</h1><iframe title=Application src=\"http://localhost:{port}/host\"></iframe><p>About the role.</p>"
        )
    } else if path == "/panel" {
        include_str!("../ground/panel.html").into()
    } else if let Some(about) = path.strip_prefix("/desk/") {
        // A page that is only there to be found: `/desk/<title>/<words>`.
        let (title, words) = about.split_once('/').unwrap_or((about, ""));
        let (title, words) = (plain(title), plain(words));
        format!(
            "<!doctype html><meta charset=utf-8><title>{title}</title><h1>{title}</h1><p>{words}</p><p>This is a local test page with nothing else on it.</p><label>Note <input name=note></label> <button>Keep</button>"
        )
    } else if let Some(names) = path.strip_prefix("/collect/") {
        let names: Vec<String> = names.split('/').map(plain).collect();
        let fields: String = names
            .iter()
            .map(|n| format!("<p><label>{n} code <input required name=\"{n}\"></label></p>"))
            .collect();
        format!(
            "<!doctype html><meta charset=utf-8><title>Collected codes</title><h1>Collected codes</h1><form id=f>{fields}<button>Save codes</button></form><p id=said></p><script>f.onsubmit = async e => {{ e.preventDefault(); await fetch('/submit/codes', {{method: 'POST', body: JSON.stringify(Object.fromEntries(new FormData(f)))}}); said.textContent = 'Codes saved. Thank you.' }}</script>"
        )
    } else if path.starts_with("/odd") {
        include_str!("../ground/odd.html").to_string()
    } else if path.starts_with("/canvas") {
        include_str!("../ground/canvas.html").to_string()
    } else if path.starts_with("/chat") {
        include_str!("../ground/chat.html").to_string()
    } else {
        "<title>nothing</title>".to_string()
    };
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

/// Everything started into it ends with this process, even if that is killed.
fn into_our_job(child: &Child) {
    use std::os::windows::io::AsRawHandle;
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::JobObjects::*;
    static JOB: LazyLock<isize> = LazyLock::new(|| unsafe {
        let job = CreateJobObjectW(None, None).unwrap();
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = size_of_val(&limits) as u32;
        let kind = JobObjectExtendedLimitInformation;
        SetInformationJobObject(job, kind, (&raw const limits).cast(), size).unwrap();
        job.0 as isize
    });
    let _ =
        unsafe { AssignProcessToJobObject(HANDLE(*JOB as *mut _), HANDLE(child.as_raw_handle())) };
}

/// A piece of an address as it was before it was put in one.
fn plain(piece: &str) -> String {
    let mut bytes = Vec::new();
    let mut rest = piece.as_bytes();
    while let [first, after @ ..] = rest {
        let hex = after.get(..2).and_then(|h| std::str::from_utf8(h).ok());
        match hex
            .and_then(|h| u8::from_str_radix(h, 16).ok())
            .filter(|_| *first == b'%')
        {
            Some(byte) => (bytes.push(byte), rest = &after[2..]).1,
            None => (bytes.push(*first), rest = after).1,
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

pub fn for_address(text: &str) -> String {
    let safe = |b: u8| b.is_ascii_alphanumeric() || b"-_.".contains(&b);
    let one = |b: u8| {
        if safe(b) {
            (b as char).to_string()
        } else {
            format!("%{b:02X}")
        }
    };
    text.bytes().map(one).collect()
}

pub struct Browser {
    child: Child,
    profile: PathBuf,
}

impl Browser {
    /// Opens a page in its own window with an empty, temporary profile.
    pub fn open(url: &str) -> Self {
        Self::start(&[&format!("--app={url}")])
    }

    /// The same, telling all that it can, as it does for a screen reader. Then
    /// even the items that a page is laid out with have names.
    pub fn open_talkative(url: &str) -> Self {
        Self::start(&["--force-renderer-accessibility", &format!("--app={url}")])
    }

    /// An ordinary window with these pages as its tabs.
    pub fn with_tabs(urls: &[String]) -> Self {
        let mut args = vec!["--new-window"];
        args.extend(urls.iter().map(String::as_str));
        Self::start(&args)
    }

    fn start(args: &[&str]) -> Self {
        let stamp = std::time::SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap()
            .as_nanos();
        let profile = std::env::temp_dir().join(format!("mach9-ground-{stamp}"));
        let child = Command::new(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")
            .arg(format!("--user-data-dir={}", profile.display()))
            .args([
                "--no-first-run",
                "--disable-sync",
                "--window-size=1100,900",
                "--window-position=80,40",
            ])
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("Edge is installed");
        into_our_job(&child);
        Browser { child, profile }
    }
}

impl Browser {
    /// What `browser.txt` has to say for pages to open beside this window, in
    /// the same throwaway profile.
    pub fn settings(&self) -> String {
        format!(
            "C:\\Program Files (x86)\\Microsoft\\Edge\\Application\\msedge.exe\n--app={{}}\n--user-data-dir={}\n--no-first-run\n--window-size=1100,900\n",
            self.profile.display()
        )
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        // Only the process tree started above.
        let _ = Command::new("taskkill")
            .args(["/T", "/F", "/PID", &self.child.id().to_string()])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = self.child.wait();
        for _ in 0..20 {
            if std::fs::remove_dir_all(&self.profile).is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
    }
}

/// The tool server, spoken to directly: no model, so runs are repeatable.
pub struct Tools {
    pub child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    pub home: PathBuf,
    pub case: Case,
}

pub struct Reply {
    pub text: String,
    pub failed: bool,
    pub images: usize,
    pub took: Duration,
}

impl Tools {
    /// `allowed` seeds the permissions a user would have granted by hand.
    pub fn start(allowed: &str) -> Self {
        Self::begin(allowed, 2)
    }

    /// One whose questions stay open for this many seconds.
    pub fn patient(seconds: u32) -> Self {
        Self::begin("", seconds)
    }

    fn begin(allowed: &str, seconds: u32) -> Self {
        let stamp = std::time::SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap()
            .as_nanos();
        let home = std::env::temp_dir().join(format!("mach9-home-{stamp}"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("allowed.txt"), allowed).unwrap();
        std::fs::write(home.join("turn"), "1").unwrap();
        let case = Case::open();
        // Started hidden, as Claude does it.
        let exe = Path::new(env!("CARGO_BIN_EXE_mach9"));
        let mut hidden = mach9();
        let as_is = std::mem::replace(
            &mut hidden,
            Command::new(exe.with_file_name("examples").join("hidden.exe")),
        );
        for (name, value) in as_is.get_envs() {
            hidden.env(name, value.unwrap_or_default());
        }
        let mut child = hidden
            .arg(exe)
            .arg("mcp")
            .env("MACH9_DIR", &home)
            .env("MACH9_HOME", &home)
            .env("MACH9_ASK_SECONDS", seconds.to_string())
            .env("MACH9_LOOP", "1")
            .env("MACH9_TRACE", &case.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Tools {
            child,
            input,
            output,
            home,
            case,
        }
    }

    /// The tool server itself. `child` is only what started it.
    pub fn process(&self) -> Option<u32> {
        let files = std::fs::read_dir(&self.case.folder).ok()?.flatten();
        let mut names = files.map(|f| f.file_name().to_string_lossy().to_string());
        names.find_map(|n| {
            let name = n.strip_suffix("-mcp.jsonl")?;
            name.rsplit('-').next()?.parse().ok()
        })
    }

    pub fn call(&mut self, name: &str, arguments: Value) -> Reply {
        let start = Instant::now();
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                             "params": {"name": name, "arguments": arguments}});
        writeln!(self.input, "{request}").unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        let reply: Value = serde_json::from_str(&line).unwrap();
        let content = reply["result"]["content"].as_array().unwrap().clone();
        let text: Vec<&str> = content.iter().filter_map(|c| c["text"].as_str()).collect();
        Reply {
            text: text.join("\n"),
            failed: reply["result"]["isError"] == true,
            images: content.iter().filter(|c| c["type"] == "image").count(),
            took: start.elapsed(),
        }
    }

    pub fn act(&mut self, steps: Value) -> Reply {
        self.call("act", json!({"steps": steps}))
    }

    pub fn say_raw(&mut self, line: &[u8]) {
        self.input.write_all(line).unwrap();
        self.input.write_all(b"\n").unwrap();
    }

    pub fn hear_raw(&mut self) -> String {
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        line
    }

    /// Goes to a window that is still opening.
    pub fn go_to(&mut self, title: &str) {
        let start = Instant::now();
        loop {
            let there = self.act(json!([{"do": "focus", "text": title}]));
            if !there.failed {
                return;
            }
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "{title:?} never came up: {}",
                there.text
            );
            thread::sleep(Duration::from_millis(100));
        }
    }

    pub fn see(&mut self) -> Reply {
        self.call("see", json!({}))
    }
}

impl Drop for Tools {
    fn drop(&mut self) {
        // It would go on to the end of its step otherwise.
        if let Some(id) = self.process() {
            let _ = Command::new("taskkill")
                .args(["/F", "/PID", &id.to_string()])
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// The number shown for a control, e.g. `id_of(&view, "edit \"Email\"")`.
pub fn id_of(view: &str, label: &str) -> String {
    view.lines()
        .find(|l| l.contains("] ") && l.contains(label))
        .and_then(|l| l.split('[').nth(1)?.split(']').next())
        .unwrap_or_else(|| panic!("no {label:?} in:\n{view}"))
        .to_string()
}

pub fn resume(home: &Path) -> String {
    let file = home.join("ada-resume.pdf");
    std::fs::write(&file, "%PDF-1.4 practice").unwrap();
    file.display().to_string()
}

/// The whole front end with an understudy for Claude, who does what it is told.
pub struct Stage {
    pub home: PathBuf,
    pub case: Case,
    script: PathBuf,
    pub env: Vec<(String, String)>,
}

pub struct Shown {
    pub text: String,
    pub code: i32,
    pub took: Duration,
}

impl Stage {
    pub fn new(script: Value) -> Self {
        let stamp = std::time::SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap()
            .as_nanos();
        let home = std::env::temp_dir().join(format!("mach9-home-{stamp}"));
        std::fs::create_dir_all(&home).unwrap();
        let file = home.join("script.json");
        std::fs::write(&file, script.to_string()).unwrap();
        Stage {
            home,
            case: Case::open(),
            script: file,
            env: Vec::new(),
        }
    }

    pub fn command(&self, args: &[&str]) -> Command {
        let exe = Path::new(env!("CARGO_BIN_EXE_mach9"));
        let mut command = mach9();
        command
            .args(args)
            .env("MACH9_HOME", &self.home)
            .env("MACH9_TRACE", &self.case.folder)
            .env("MACH9_ASK_SECONDS", "2")
            .env(
                "MACH9_CLAUDE",
                exe.with_file_name("examples").join("understudy.exe"),
            )
            .env("UNDERSTUDY", &self.script)
            .envs(self.env.iter().cloned())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        command
    }

    /// Runs it to its end, typing these lines, and does not wait for ever.
    pub fn play(&self, args: &[&str], typed: &[(u64, &str)]) -> Shown {
        let start = Instant::now();
        let mut child = self.command(args).spawn().unwrap();
        let mut input = child.stdin.take().unwrap();
        let typed: Vec<(u64, String)> = typed.iter().map(|(ms, l)| (*ms, l.to_string())).collect();
        thread::spawn(move || {
            for (after, line) in typed {
                thread::sleep(Duration::from_millis(after));
                let _ = writeln!(input, "{line}");
            }
        });
        let id = child.id();
        let done = Arc::new(Mutex::new(false));
        let over = done.clone();
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(40));
            if !*over.lock().unwrap() {
                let _ = Command::new("taskkill")
                    .args(["/T", "/F", "/PID", &id.to_string()])
                    .output();
            }
        });
        let output = child.wait_with_output().unwrap();
        *done.lock().unwrap() = true;
        let text = [&output.stdout[..], &output.stderr[..]].concat();
        Shown {
            text: String::from_utf8_lossy(&text).into_owned(),
            code: output.status.code().unwrap_or(-1),
            took: start.elapsed(),
        }
    }

    pub fn list(&self, lines: &str) -> String {
        let file = self.home.join("list.txt");
        std::fs::write(&file, lines).unwrap();
        file.display().to_string()
    }

    /// Status and item of every line in the ledger beside the list.
    pub fn ledger(&self) -> Vec<(String, String)> {
        let text = std::fs::read_to_string(self.home.join("list.ledger.tsv")).unwrap_or_default();
        let part = |l: &str, n: usize| l.split('\t').nth(n).unwrap_or("").to_string();
        text.lines().map(|l| (part(l, 1), part(l, 2))).collect()
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

/// A picture of one of our own windows: what is around it is nobody's business.
pub fn picture(window: windows::Win32::Foundation::HWND, file: &Path) {
    use windows::Win32::Foundation::RECT;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
    unsafe {
        let mut r = RECT::default();
        let _ = GetWindowRect(window, &mut r);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let screen = GetDC(None);
        let dc = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let before = SelectObject(dc, bitmap.into());
        let _ = BitBlt(dc, 0, 0, w, h, Some(screen), r.left, r.top, SRCCOPY);
        SelectObject(dc, before);
        let mut info = BITMAPINFO::default();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        (info.bmiHeader.biWidth, info.bmiHeader.biHeight) = (w, h);
        (info.bmiHeader.biPlanes, info.bmiHeader.biBitCount) = (1, 32);
        let mut pixels = vec![0u8; (w * h * 4) as usize];
        GetDIBits(
            dc,
            bitmap,
            0,
            h as u32,
            Some(pixels.as_mut_ptr().cast()),
            &mut info,
            DIB_RGB_COLORS,
        );
        let mut out = b"BM".to_vec();
        out.extend((54 + pixels.len() as u32).to_le_bytes());
        out.extend([0; 4]);
        out.extend(54u32.to_le_bytes());
        out.extend(40u32.to_le_bytes());
        out.extend(w.to_le_bytes());
        out.extend(h.to_le_bytes());
        out.extend([1, 0, 32, 0]);
        out.extend([0; 24]);
        out.extend(pixels);
        std::fs::write(file, out).unwrap();
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        ReleaseDC(None, screen);
    }
}
