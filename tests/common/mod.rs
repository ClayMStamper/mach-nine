//! The practice ground: a local mock site, a throwaway browser and a direct
//! line to the tool server. Nothing here touches the user's own browser profile.
#![allow(dead_code)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

pub const ROLE: &str = "Gameplay Engineer";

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

pub struct Browser {
    child: Child,
    profile: PathBuf,
}

impl Browser {
    /// Opens a page in its own window with an empty, temporary profile.
    pub fn open(url: &str) -> Self {
        let stamp = std::time::SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap()
            .as_nanos();
        let profile = std::env::temp_dir().join(format!("mach9-ground-{stamp}"));
        let child = Command::new(r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe")
            .arg(format!("--app={url}"))
            .arg(format!("--user-data-dir={}", profile.display()))
            .args([
                "--no-first-run",
                "--disable-sync",
                "--window-size=1100,900",
                "--window-position=80,40",
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("Edge is installed");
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
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    pub home: PathBuf,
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
        let stamp = std::time::SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap()
            .as_nanos();
        let home = std::env::temp_dir().join(format!("mach9-home-{stamp}"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(home.join("allowed.txt"), allowed).unwrap();
        std::fs::write(home.join("turn"), "1").unwrap();
        let mut child = Command::new(env!("CARGO_BIN_EXE_mach9"))
            .arg("mcp")
            .env("MACH9_DIR", &home)
            .env("MACH9_HOME", &home)
            .env("MACH9_ASK_SECONDS", "2")
            .env("MACH9_LOOP", "1")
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
        }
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

    pub fn see(&mut self) -> Reply {
        self.call("see", json!({}))
    }
}

impl Drop for Tools {
    fn drop(&mut self) {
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
