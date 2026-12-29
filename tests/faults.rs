//! Things going wrong on purpose. Each of these has to end in the right result
//! or in a plain refusal: never in silence, and never in the wrong place.
//!
//!     cargo test --profile quick --test faults -- --ignored --test-threads 1

mod common;
use common::*;
use serde_json::{Value, json};
use std::process::Command;
use std::time::{Duration, Instant};

fn odd() -> (Site, Browser, Tools) {
    let site = Site::start();
    let mut tools = Tools::start("");
    let browser = Browser::open(&site.url("/odd"));
    tools.go_to("Odd fields");
    let ready = tools.act(json!([{"do": "wait", "text": "Report"}]));
    assert!(!ready.failed, "{}", ready.text);
    (site, browser, tools)
}

fn report(site: &Site, tools: &mut Tools) -> Value {
    let before = site.received().len();
    let r = tools.act(json!([{"do": "click", "el": "Report"}, {"do": "wait", "text": "Reported in full", "ms": 3000}]));
    assert!(!r.failed, "{}", r.text);
    let start = Instant::now();
    while site.received().len() == before && start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(20));
    }
    site.received().last().unwrap().1.clone()
}

/// Keeping a preference is never a reason to stop, or to think that the user
/// said no: in a list nobody may be there to answer.
#[test]
#[ignore = "drives the desktop"]
fn a_preference_in_the_middle_of_a_list_holds_nothing_up() {
    let (site, _browser, mut tools) = odd();
    let start = Instant::now();
    let r = tools.act(json!([
        {"do": "remember", "text": "My email is now ada.new@example.test"},
        {"do": "fill", "fields": {"Short code": "ABC"}}
    ]));
    assert!(!r.failed, "{}", r.text);
    assert!(r.text.contains("holds for this item"), "{}", r.text);
    assert!(
        start.elapsed() < Duration::from_secs(2),
        "it waited for an answer"
    );
    assert_eq!(report(&site, &mut tools)["short"], "ABC");
}

#[test]
#[ignore = "drives the desktop"]
fn every_odd_field_is_either_right_or_reported() {
    let (site, _browser, mut tools) = odd();
    let long = "All work and no play. ".repeat(180);
    // Field, value, whether it can be done, and what the page then holds.
    let cases: Vec<(&str, Value, bool, &str, Value)> = vec![
        ("Short code", json!("ABC"), true, "short", json!("ABC")),
        ("Shouting", json!("quiet"), false, "", Value::Null),
        ("Shouting", json!("LOUD"), true, "shout", json!("LOUD")),
        ("Forgetful", json!("remember"), false, "forget", json!("")),
        ("Fixed", json!("changed"), false, "fixed", json!("as is")),
        ("Asleep", json!("hello"), false, "asleep", json!("")),
        ("Amount", json!("lots"), false, "", Value::Null),
        ("Amount", json!(7), true, "amount", json!("7")),
        ("Twin", json!("which?"), false, "twin1", json!("")),
        ("", json!("nobody"), false, "nameless", json!("")),
        ("Plan", json!("Pro"), true, "plan", json!("Pro")),
        ("Plan", json!("Basic, yearly"), true, "plan", json!("y1")),
        ("Plan", json!("Gold"), false, "plan", json!("y1")),
        (
            "Land",
            json!("United States"),
            true,
            "land",
            json!("United States"),
        ),
        (
            "Letter",
            json!("Dear all,\n\nTwo  spaces\tand a tab.\r\nBye 🎉"),
            true,
            "",
            Value::Null,
        ),
        ("Notes", json!(long), true, "notes", json!(long)),
        ("Notes", json!(""), true, "notes", json!("")),
        ("Notes", json!("one\rtwo"), true, "notes", json!("one\ntwo")),
        (
            "Hidden depths",
            json!("found"),
            true,
            "deep",
            json!("found"),
        ),
        ("Do you smoke?", json!("No"), true, "smoke", json!("No")),
        ("Do you drive?", json!(true), true, "drive", json!("Yes")),
        (
            "Do you drive?",
            json!("Sometimes"),
            false,
            "drive",
            json!("Yes"),
        ),
        ("Do you drive?", json!(""), false, "drive", json!("Yes")),
        ("No such field", json!("x"), false, "", Value::Null),
        ("Shouting", json!({"a": 1}), false, "", Value::Null),
        ("Shouting", json!(null), false, "", Value::Null),
    ];
    let mut wrong = Vec::new();
    for (field, value, can, _, _) in &cases {
        let r = tools.act(json!([{"do": "fill", "fields": {*field: value}}]));
        if r.failed == *can {
            wrong.push(format!(
                "{field:?} = {}: {}",
                crate_clip(&value.to_string()),
                crate_clip(&r.text)
            ));
        }
    }
    // The last word on each is what the page must hold.
    let held = report(&site, &mut tools);
    let told = cases.iter().filter(|c| !c.3.is_empty());
    let last: std::collections::HashMap<&str, &Value> = told.map(|c| (c.3, &c.4)).collect();
    for (id, want) in last {
        if held[id] != *want && !(id == "notes" && held[id] == json!("one\ntwo")) {
            wrong.push(format!(
                "the page holds {id} = {}",
                crate_clip(&held[id].to_string())
            ));
        }
    }
    let rich = held["rich"].as_str().unwrap().replace('\u{a0}', " ");
    if !(rich.contains("Two  spaces    and a tab.") && rich.contains("Bye 🎉")) {
        wrong.push(format!("the letter reads {rich:?}"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

fn crate_clip(text: &str) -> String {
    text.chars().take(260).collect()
}

#[test]
#[ignore = "drives the desktop"]
fn an_alert_in_the_way_is_seen_and_stops_what_follows() {
    let (site, _browser, mut tools) = odd();
    let r = tools.act(json!([{"do": "click", "el": "Show alert"}, {"do": "wait", "text": "An alert is in the way", "ms": 3000}]));
    assert!(
        !r.failed && r.text.contains("alert is in the way"),
        "{}",
        r.text
    );
    let r = tools.act(json!([{"do": "click", "el": "Report"}]));
    assert!(r.failed, "{}", r.text);
    assert!(site.received().is_empty());
    let r = tools.act(json!([{"do": "click", "el": "OK"}, {"do": "click", "el": "Report"}, {"do": "wait", "text": "Reported in full"}]));
    assert!(!r.failed, "{}", r.text);
}

#[test]
#[ignore = "drives the desktop"]
fn a_window_that_arrives_in_the_middle_of_a_text_gets_none_of_it() {
    let (site, _browser, mut tools) = odd();
    let desk = Desk::clear(&["title:Calculator"]);
    let _ = Command::new("cmd")
        .args(["/c", "start", "calculator:"])
        .status();
    std::thread::sleep(Duration::from_millis(1500));
    tools.go_to("Calculator");
    tools.act(json!([{"do": "key", "text": "escape"}]));
    tools.go_to("Odd fields");
    let digits = "1234567890".repeat(600);
    let mut other = Tools::start("");
    let intruder = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(900));
        other.go_to("Calculator");
        other
    });
    let r = tools.act(json!([{"do": "type", "el": "Notes", "text": digits}]));
    assert!(
        r.failed && r.text.contains("came to the front after"),
        "{}",
        crate_clip(&r.text)
    );
    let mut other = intruder.join().unwrap();
    let shown = other.act(json!([{"do": "read"}])).text;
    // At most the few keys that were already on their way.
    let line = shown
        .lines()
        .find(|l| l.contains("Display is"))
        .unwrap_or("")
        .replace(',', "");
    let digits: usize = line.chars().filter(char::is_ascii_digit).count();
    assert!(digits <= 16, "{line}");
    tools.go_to("Odd fields");
    let notes = report(&site, &mut tools)["notes"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        !notes.is_empty() && notes.len() < 6000 && "1234567890".repeat(600).starts_with(&notes),
        "{}",
        notes.len()
    );
    drop(desk);
}

#[test]
#[ignore = "drives the desktop"]
fn a_key_that_is_held_down_does_not_turn_words_into_commands() {
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let (site, _browser, mut tools) = odd();
    let press = |key: VIRTUAL_KEY, flags| {
        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        unsafe { SendInput(&[input], size_of::<INPUT>() as i32) };
    };
    let mut wrong = Vec::new();
    for key in [VK_LCONTROL, VK_LSHIFT, VK_LMENU] {
        tools.act(json!([{"do": "fill", "fields": {"Notes": ""}}, {"do": "click", "el": "Notes"}]));
        press(key, KEYBD_EVENT_FLAGS(0));
        let r = tools.act(json!([{"do": "type", "text": "wasps"}]));
        press(key, KEYEVENTF_KEYUP);
        let held = report(&site, &mut tools)["notes"].clone();
        if r.failed || held != "wasps" {
            wrong.push(format!("{key:?}: {held} {}", crate_clip(&r.text)));
        }
    }
    assert!(wrong.is_empty(), "{wrong:?}");
}

#[test]
#[ignore = "drives the desktop"]
fn nothing_runs_in_a_terminal_without_a_yes() {
    let mut tools = Tools::start("");
    let desk = Desk::clear(&["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS"]);
    let mark = tools.home.join("ran.txt");
    let _ = Command::new("cmd")
        .args([
            "/c",
            "start",
            "conhost.exe",
            "cmd",
            "/k",
            "title mach9-terminal",
        ])
        .status();
    tools.go_to("mach9-terminal");
    let line = format!("echo ran > \"{}\"", mark.display());
    for steps in [
        json!([{"do": "type", "text": line}, {"do": "key", "text": "enter"}]),
        json!([{"do": "key", "text": "escape"}, {"do": "type", "text": format!("{line}\n")}]),
        json!([{"do": "key", "text": "escape"}, {"do": "type", "text": line}, {"do": "key", "text": "tab enter"}]),
        json!([{"do": "key", "text": "escape"}, {"do": "type", "text": line}, {"do": "key", "text": "ctrl+m"}]),
    ] {
        let r = tools.act(steps.clone());
        std::thread::sleep(Duration::from_millis(300));
        assert!(
            r.failed && r.text.contains("nobody was there"),
            "{steps}: {}",
            crate_clip(&r.text)
        );
        assert!(!mark.exists(), "{steps} ran");
    }
    drop(desk);
}

#[test]
#[ignore = "drives the desktop"]
fn a_window_that_closes_under_a_plan_ends_the_plan() {
    let (site, browser, mut tools) = odd();
    let closing = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        drop(browser);
    });
    let start = Instant::now();
    let steps: Vec<Value> = (0..200)
        .map(|i| json!({"do": "fill", "fields": {"Notes": format!("text {i}")}}))
        .collect();
    let r = tools.act(json!(steps));
    closing.join().unwrap();
    assert!(
        r.failed && start.elapsed() < Duration::from_secs(15),
        "{:?} {}",
        start.elapsed(),
        crate_clip(&r.text)
    );
    // And the server is as good as new.
    let _again = Browser::open(&site.url("/odd"));
    tools.go_to("Odd fields");
    assert!(
        !tools
            .act(json!([{"do": "fill", "fields": {"Notes": "back"}}]))
            .failed
    );
}

/// The window behind has a field of the same name. Once the one in front closes,
/// nothing that was meant for it may arrive there. A single key can have been on
/// its way already, which nobody can call back; then the model is told.
#[test]
#[ignore = "drives the desktop"]
fn what_was_meant_for_a_closed_window_never_lands_in_the_next_one() {
    let site = Site::start();
    let _behind = Browser::open(&site.url("/odd?behind"));
    let mut tools = Tools::start("");
    tools.go_to("Odd fields");
    assert!(
        !tools
            .act(json!([{"do": "fill", "fields": {"Notes": "mine"}}]))
            .failed
    );
    // Windows does not always let a new window come to the front, and then it is not
    // the one that is filled in and closed.
    let mut front = None;
    for _ in 0..3 {
        drop(front.take());
        front = Some(Browser::open(&site.url("/odd?front")));
        std::thread::sleep(Duration::from_millis(1500));
        if tools.see().text.contains("/odd?front") {
            break;
        }
    }
    assert!(
        tools.see().text.contains("/odd?front"),
        "the window to close is not in front, so nothing was tested"
    );
    // At another moment every time: between two keys is the worst one.
    let now = std::time::SystemTime::UNIX_EPOCH.elapsed().unwrap();
    let after = Duration::from_micros(400_000 + now.subsec_micros() as u64 % 200_000);
    println!("closing after {after:?}");
    let closing = std::thread::spawn(move || {
        std::thread::sleep(after);
        drop(front);
    });
    let steps: Vec<Value> = (0..200)
        .map(|i| json!({"do": "fill", "fields": {"Notes": format!("stray {i}")}}))
        .collect();
    let r = tools.act(json!(steps));
    closing.join().unwrap();
    assert!(r.failed, "{}", crate_clip(&r.text));
    std::thread::sleep(Duration::from_millis(300));
    tools.go_to("Odd fields");
    let notes = report(&site, &mut tools)["notes"].clone();
    let notes = notes.as_str().unwrap();
    println!("the one behind has {notes:?}");
    let stray = notes.strip_prefix("mine").map(|s| s.chars().count());
    assert!(
        stray == Some(0) || stray == Some(1) && r.text.contains("may have landed there"),
        "{notes:?}: {}",
        crate_clip(&r.text)
    );
}

#[test]
#[ignore = "drives the desktop"]
fn no_call_however_mangled_goes_unanswered() {
    let (_site, _browser, mut tools) = odd();
    let odd_values = [
        json!(null),
        json!(""),
        json!(-1),
        json!(1e40),
        json!([]),
        json!({}),
        json!("🎉\u{0}"),
        json!(true),
        json!("[7]"),
        json!(4294967296u64),
    ];
    let mut slowest = Duration::ZERO;
    for (i, value) in odd_values.iter().enumerate() {
        let other = &odd_values[(i * 7 + 3) % odd_values.len()];
        for step in [
            json!({"do": value}),
            json!({"do": "fill", "fields": value}),
            json!({"do": "fill", "fields": {"99999": value}}),
            json!({"do": "wait", "text": "never here", "ms": -3, "gone": value}),
            json!({"do": "finish", "status": value, "say": other}),
            json!({"do": "focus", "text": other}),
            json!({"do": "read", "text": "zzz"}),
            value.clone(),
        ] {
            let r = tools.act(json!([step]));
            assert!(
                !r.text.is_empty() && !r.text.contains("Mach Nine itself failed"),
                "{step}: {}",
                r.text
            );
            slowest = slowest.max(r.took);
        }
        let r = tools.call("see", json!({"find": value, "image": other}));
        assert!(!r.text.is_empty());
    }
    println!("slowest answer {slowest:?}");
    assert!(slowest < Duration::from_secs(5));
    // Whole lines of rubbish are passed over.
    for line in [
        "",
        "{",
        "null",
        "[]",
        "{\"id\": 5}",
        "{\"id\": 6, \"method\": \"no/such\"}",
    ] {
        tools.say_raw(line.as_bytes());
    }
    tools.say_raw(&[0xff, 0xfe, 0x00, 0x7b]);
    // Two of those had a number, and those two are answered.
    assert!(tools.hear_raw().contains("\"id\":5") && tools.hear_raw().contains("\"id\":6"));
    assert!(tools.see().text.contains("Odd fields"));
}

/// Many threads ask many programs at once, some of them just closing.
#[test]
#[ignore = "drives the desktop"]
fn looking_through_every_window_never_brings_the_server_down() {
    let site = Site::start();
    let rounds = std::env::var("MACH9_MOVES")
        .ok()
        .and_then(|m| m.parse().ok())
        .unwrap_or(4);
    for round in 0..rounds {
        let mut tools = Tools::start("");
        let browser = Browser::with_tabs(&[site.url("/desk/One/two"), site.url("/desk/Two/three")]);
        let closing = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500 + 150 * (round % 9)));
            drop(browser);
        });
        for _ in 0..6 {
            let r = tools.act(json!([{"do": "focus", "text": "no window has this name"}]));
            assert!(
                r.failed && r.text.contains("no window or tab"),
                "{}",
                r.text
            );
        }
        closing.join().unwrap();
    }
}

/// Needs a window of a program that runs as administrator, and cannot open one by
/// itself. If there is none, it says so. It rests the pointer on it, no more.
#[test]
#[ignore = "drives the desktop"]
fn a_window_run_as_administrator_gives_way() {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic, SetCursorPos};
    let site = Site::start();
    let _browser = Browser::open(&site.url("/desk/Pebble/two"));
    let mut tools = Tools::start("");
    tools.go_to("Pebble");
    let above = windows().into_iter().find(|w| {
        let window = HWND(w.handle as *mut _);
        out_of_reach(window) && !unsafe { IsIconic(window) }.as_bool()
    });
    let Some(above) = above else {
        println!("NOT TESTED: no window of an administrator's program is open");
        return;
    };
    let window = HWND(above.handle as *mut _);
    let mut held = 0;
    for _ in 0..4 {
        // It may well be told that it can do nothing there.
        tools.act(json!([{"do": "focus", "text": above.title}]));
        // Something in front of it closes, and Windows gives it the front.
        drop(Browser::open(&site.url("/desk/Passing/by")));
        let mut at = RECT::default();
        unsafe {
            let _ = GetWindowRect(window, &mut at);
            let _ = SetCursorPos((at.left + at.right) / 2, (at.top + at.bottom) / 2);
        }
        std::thread::sleep(Duration::from_millis(300));
        held += (front() == above.handle) as u32;
        let mut other = Tools::start("");
        let r = other.act(json!([{"do": "focus", "text": "Pebble"}, {"do": "read"}]));
        println!("{:?} failed: {}", r.took, r.failed);
        assert!(!r.failed && r.text.contains("two"), "{}", r.text);
    }
    println!("{} held the front {held} of 4 times", above.title);
}

/// Windows does not always let a program bring a window to the front. One that has
/// just begun may.
#[test]
#[ignore = "drives the desktop"]
fn a_window_comes_forward_even_if_windows_refuses() {
    let site = Site::start();
    let desk = Desk::clear(&["CabinetWClass"]);
    let _one = Browser::with_tabs(&[site.url("/desk/Pebble/two"), site.url("/desk/Flint/three")]);
    let _two = Browser::open(&site.url("/desk/Marble/four"));
    unsafe { std::env::set_var("MACH9_REFUSED", "1") };
    let mut tools = Tools::start("");
    unsafe { std::env::remove_var("MACH9_REFUSED") };
    let folder = tools.home.join("refusedfolder");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("quartz.txt"), "five").unwrap();
    let mut child = std::process::Command::new("explorer")
        .arg(&folder)
        .spawn()
        .unwrap();
    std::thread::spawn(move || child.wait());
    tools.go_to("refusedfolder");
    for _ in 0..3 {
        for (name, holds) in [
            ("Pebble", "two"),
            ("Marble", "four"),
            ("Flint", "three"),
            ("refusedfolder", "quartz"),
        ] {
            let r = tools.act(json!([{"do": "focus", "text": name}, {"do": "read"}]));
            println!("{name} {:?}", r.took);
            assert!(!r.failed && r.text.contains(holds), "{name}: {}", r.text);
        }
    }
    drop(desk);
}

/// Some tool servers stayed behind for ever, caught in what Windows does at the end.
#[test]
#[ignore = "drives the desktop"]
fn a_tool_server_is_gone_when_nobody_asks_any_more() {
    use std::io::{BufRead, BufReader, Write};
    use std::process::Stdio;
    let case = Case::open();
    for n in 0..20 {
        let mut server = mach9()
            .arg("mcp")
            .env("MACH9_TRACE", &case.folder)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = server.stdin.take().unwrap();
        let call = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
            "params": {"name": "see", "arguments": {}}});
        writeln!(input, "{call}").unwrap();
        let mut line = String::new();
        let mut output = BufReader::new(server.stdout.take().unwrap());
        output.read_line(&mut line).unwrap();
        assert!(line.contains("result"), "{line}");
        drop(input);
        let start = Instant::now();
        while server.try_wait().unwrap().is_none() {
            if start.elapsed() > Duration::from_secs(3) {
                let _ = server.kill();
                panic!("number {n} is still there");
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}
