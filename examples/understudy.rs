//! Stands in for the Claude CLI in tests: it speaks the same protocol, starts
//! the same tool server, and does exactly what its script says, including the
//! things a real one does only on its worst day.
//!
//! `UNDERSTUDY` is a JSON file: `[{"when": "words in the task", "do": [...]}]`.
//! Deeds: `say`, `act` (steps), `see`, `raw` (a line), `bytes`, `touch` (a file
//! in the state folder), `wait` (ms), `hang`, `die` (exit code), `result`,
//! `error`, `no_tools`, `big` (bytes in one line).

use std::io::{BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

fn tell(value: Value) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{value}");
    let _ = out.flush();
}

struct Hands {
    child: Child,
    output: BufReader<std::process::ChildStdout>,
}

impl Hands {
    fn new(config: &Value) -> Self {
        let server = &config["mcpServers"]["mach9"];
        let env = server["env"].as_object().unwrap().iter();
        // Hidden, as the real one starts it.
        let me = std::env::current_exe().unwrap();
        let mut child = Command::new(me.with_file_name("hidden.exe"))
            .arg(server["command"].as_str().unwrap())
            .args(
                server["args"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|a| a.as_str().unwrap()),
            )
            .envs(env.map(|(k, v)| (k.clone(), v.as_str().unwrap().to_string())))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let output = BufReader::new(child.stdout.take().unwrap());
        Hands { child, output }
    }

    fn call(&mut self, name: &str, arguments: Value) -> Value {
        let request = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": name, "arguments": arguments}});
        writeln!(self.child.stdin.as_mut().unwrap(), "{request}").unwrap();
        let mut line = String::new();
        self.output.read_line(&mut line).unwrap();
        serde_json::from_str::<Value>(&line).map_or(Value::Null, |mut r| r["result"].take())
    }
}

fn is_interrupt(message: &Value) -> bool {
    message["type"] == "control_request" && message["request"]["subtype"] == "interrupt"
}

/// Which model and effort it is told to be, for the test to read.
fn become_like(what: &str) {
    let script = std::env::var("UNDERSTUDY").unwrap();
    let file = std::path::Path::new(&script).with_file_name("minds");
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(file)
        .unwrap();
    let _ = writeln!(file, "{what}");
}

/// Waits, unless told to stop. True if it was.
fn pause(messages: &Receiver<Value>, most: Duration) -> bool {
    let start = Instant::now();
    while let Some(left) = most.checked_sub(start.elapsed()) {
        match messages.recv_timeout(left) {
            Ok(message) if is_interrupt(&message) => return true,
            Ok(_) => {}
            Err(_) => return false,
        }
    }
    false
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let config = args.iter().position(|a| a == "--mcp-config").unwrap() + 1;
    let config: Value = serde_json::from_str(&args[config]).unwrap();
    let script = std::fs::read_to_string(std::env::var("UNDERSTUDY").unwrap()).unwrap();
    let script: Vec<Value> = serde_json::from_str(&script).unwrap();
    let after = |name: &str| {
        let at = args.iter().position(|a| a == name).unwrap() + 1;
        args[at].clone()
    };
    become_like(&format!("{} {}", after("--model"), after("--effort")));
    let mut hands = Hands::new(&config);
    let (sender, messages) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(message) = serde_json::from_str::<Value>(&line) {
                let asks = &message["request"];
                match asks["subtype"].as_str() {
                    Some("set_model") => become_like(asks["model"].as_str().unwrap()),
                    Some("apply_flag_settings") => {
                        become_like(asks["settings"]["effortLevel"].as_str().unwrap())
                    }
                    _ => drop(sender.send(message)),
                }
            }
        }
    });
    let mut turn = 0;
    while let Ok(message) = messages.recv() {
        if is_interrupt(&message) {
            continue;
        }
        let task = message["message"]["content"]
            .as_str()
            .unwrap_or("")
            .to_string();
        let part = script
            .iter()
            .find(|p| task.contains(p["when"].as_str().unwrap_or("")));
        let deeds = part.map_or(Vec::new(), |p| p["do"].as_array().unwrap().clone());
        let tools = if deeds.first().is_some_and(|d| d == "no_tools") {
            json!([])
        } else {
            json!(["mcp__mach9__see", "mcp__mach9__act"])
        };
        tell(json!({"type": "system", "subtype": "init", "tools": tools}));
        let mut over = false;
        for deed in deeds {
            turn += 1;
            let kind = deed.as_object().and_then(|d| d.keys().next().cloned());
            let kind = kind.or(deed.as_str().map(String::from)).unwrap_or_default();
            let about = &deed[kind.as_str()];
            let says = |content: Value| {
                tell(
                    json!({"type": "assistant", "message": {"id": format!("m{turn}"),
                    "usage": {"input_tokens": 100}, "content": [content]}}),
                );
            };
            match kind.as_str() {
                "say" => says(json!({"type": "text", "text": about})),
                "act" | "see" => {
                    let input = if kind == "act" {
                        json!({"steps": about})
                    } else {
                        about.clone()
                    };
                    says(
                        json!({"type": "tool_use", "name": format!("mcp__mach9__{kind}"), "input": input}),
                    );
                    let result = hands.call(&kind, input);
                    tell(
                        json!({"type": "user", "message": {"content": [{"type": "tool_result",
                        "is_error": result["isError"], "content": result["content"]}]}}),
                    );
                }
                "raw" => println!("{}", about.as_str().unwrap()),
                "bytes" => {
                    let bytes: Vec<u8> = about
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|b| b.as_u64().unwrap() as u8)
                        .collect();
                    let mut out = std::io::stdout().lock();
                    out.write_all(&bytes).unwrap();
                    out.write_all(b"\n").unwrap();
                }
                "big" => says(
                    json!({"type": "text", "text": "x".repeat(about.as_u64().unwrap() as usize)}),
                ),
                "touch" => {
                    let folder = config["mcpServers"]["mach9"]["env"]["MACH9_DIR"]
                        .as_str()
                        .unwrap();
                    std::fs::write(
                        std::path::Path::new(folder).join(about.as_str().unwrap()),
                        "",
                    )
                    .unwrap();
                }
                "wait" | "hang" => {
                    let most = Duration::from_millis(about.as_u64().unwrap_or(600_000));
                    if pause(&messages, most) {
                        tell(
                            json!({"type": "result", "subtype": "error_during_execution", "is_error": true}),
                        );
                        over = true;
                        break;
                    }
                }
                "die" => std::process::exit(about.as_i64().unwrap_or(1) as i32),
                "error" | "result" => {
                    let bad = kind == "error";
                    tell(
                        json!({"type": "result", "subtype": "success", "is_error": bad, "result": about}),
                    );
                    over = true;
                    break;
                }
                "no_tools" => {}
                other => panic!("no such deed: {other}"),
            }
        }
        if !over {
            tell(json!({"type": "result", "subtype": "success", "is_error": false, "result": ""}));
        }
    }
    let _ = hands.child.kill();
}
