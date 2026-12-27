//! The practice ground: every promise in PATTERNS.md, tried on real windows
//! with no model in the loop. These drive the mouse and keyboard:
//!
//!     cargo test --release --test ground -- --ignored --test-threads 1

mod common;
use common::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

const WINDOW: &str = "Apply: Gameplay Engineer";

/// A page open and in front, a tool server, and permission to submit there.
fn at(query: &str, may_submit: bool) -> (Site, Browser, Tools) {
    let site = Site::start();
    let allowed = if may_submit {
        format!("127.0.0.1:{} | click | submit application\n", site.port)
    } else {
        String::new()
    };
    let mut tools = Tools::start(&allowed);
    let browser = Browser::open(&site.url(&format!("/apply/7?{query}")));
    tools.go_to(WINDOW);
    (site, browser, tools)
}

fn first_page(tools: &mut Tools) -> Value {
    let ready = tools.act(json!([{"do": "wait", "text": "LinkedIn URL"}]));
    assert!(!ready.failed, "{}", ready.text);
    let view = tools.see().text;
    let id = |label: &str| id_of(&view, label);
    json!({
        id("\"Full name\""): "Ada Practice",
        id("\"Email\""): "ada@example.test",
        id("\"Phone\""): "5125550147",
        id("\"Location\""): "Austin, Texas",
        id("\"Country\""): "United States",
        id("button \"Resume"): resume(&tools.home),
        id("\"LinkedIn URL\""): "https://example.test/ada",
    })
}

fn second_page(tools: &mut Tools) -> Value {
    let ready = tools.act(json!([{"do": "wait", "text": "Submit application"}]));
    assert!(!ready.failed, "{}", ready.text);
    let view = tools.see().text;
    let id = |label: &str| id_of(&view, label);
    json!({
        id("group \"Are you authorized"): "Yes",
        id("group \"Will you need"): "No",
        id("\"Years of experience\""): 8,
        id("\"Earliest start date\""): "2027-02-01",
        id("\"Why do you want"): "I like fast, careful tools.",
        id("checkbox"): true,
    })
}

fn expected() -> Value {
    json!({"name": "Ada Practice", "email": "ada@example.test", "phone": "(512) 555-0147",
        "city": "Austin, Texas", "country": "United States", "resume": "ada-resume.pdf",
        "link": "https://example.test/ada", "authorized": "Yes", "sponsor": "No", "years": "8",
        "start": "2027-02-01", "why": "I like fast, careful tools.", "agree": true})
}

fn press(tools: &mut Tools, name: &str) -> Reply {
    let view = tools.see().text;
    let id: u32 = id_of(&view, &format!("button \"{name}\"")).parse().unwrap();
    tools.act(json!([{"do": "click", "el": id}]))
}

fn whole_application(query: &str) {
    let (site, _browser, mut tools) = at(query, true);
    if query.contains("cover") {
        tools.act(json!([{"do": "wait", "text": "Reject all"}]));
        press(&mut tools, "Reject all");
    }
    let fields = first_page(&mut tools);
    let filled = tools.act(json!([{"do": "fill", "fields": fields}]));
    println!("page 1 in {:?}\n{}", filled.took, filled.text);
    assert!(!filled.failed, "{}", filled.text);
    press(&mut tools, "Next");
    let fields = second_page(&mut tools);
    let filled = tools.act(json!([{"do": "fill", "fields": fields}]));
    println!("page 2 in {:?}\n{}", filled.took, filled.text);
    assert!(!filled.failed, "{}", filled.text);
    let sent = press(&mut tools, "Submit application");
    assert!(!sent.failed, "{}", sent.text);
    let done = tools.act(json!([{"do": "finish", "status": "done", "text": "Reference PG-7"}]));
    assert!(
        done.failed || site.received().len() == 1,
        "finished without proof"
    );
    let done = tools.act(json!([{"do": "wait", "text": "Reference PG-7"},
        {"do": "finish", "status": "done", "text": "Application received"}]));
    assert!(!done.failed, "{}", done.text);
    let received = site.received();
    assert_eq!(received.len(), 1, "submitted exactly once");
    assert_eq!(received[0].1, expected());
}

#[test]
#[ignore = "drives the desktop"]
fn smoke_a_whole_application() {
    whole_application("");
}

#[test]
#[ignore = "drives the desktop"]
fn a_page_with_an_endless_advert_is_still_ready() {
    whole_application("ad");
}

#[test]
#[ignore = "drives the desktop"]
fn a_slow_page_is_waited_for() {
    whole_application("slow=3000&load=2500");
}

#[test]
#[ignore = "drives the desktop"]
fn a_banner_in_the_way_stops_a_click_until_it_is_dismissed() {
    let (site, _browser, mut tools) = at("cover", true);
    tools.act(json!([{"do": "wait", "text": "Reject all"}]));
    let through = press(&mut tools, "Next");
    assert!(
        through.failed && through.text.contains("covered"),
        "{}",
        through.text
    );
    drop((site, _browser, tools));
    whole_application("cover");
}

#[test]
#[ignore = "drives the desktop"]
fn a_button_that_moves_is_followed() {
    // The page jumps 160 pixels at a moment that differs from run to run.
    for delay in [900, 1100, 1300, 1500, 1700] {
        let (_site, _browser, mut tools) = at(&format!("shift={delay}"), true);
        let ready = tools.act(json!([{"do": "wait", "text": "LinkedIn URL"}]));
        let view = tools.see().text;
        let name = id_of(&view, "\"Full name\"");
        let next: u32 = id_of(&view, "button \"Next\"").parse().unwrap();
        assert!(!ready.failed);
        let mut ok = 0;
        for i in 0..8 {
            let r = tools.act(json!([{"do": "fill", "fields": {&name: format!("Ada {i}")}}, {"do": "click", "el": next}]));
            assert!(!r.failed, "{}", r.text);
            ok += (r.text.contains("Please complete") || i > 0) as u32;
        }
        assert_eq!(ok, 8, "every click reached the button");
    }
}

#[test]
#[ignore = "drives the desktop"]
fn nothing_is_submitted_without_a_yes() {
    let (site, _browser, mut tools) = at("", false);
    let fields = first_page(&mut tools);
    assert!(!tools.act(json!([{"do": "fill", "fields": fields}])).failed);
    press(&mut tools, "Next");
    let fields = second_page(&mut tools);
    assert!(!tools.act(json!([{"do": "fill", "fields": fields}])).failed);
    let sent = press(&mut tools, "Submit application");
    assert!(
        sent.failed && sent.text.contains("nobody was there"),
        "{}",
        sent.text
    );
    // Nor by the keyboard, from the button itself or from a field.
    let button: u32 = id_of(&tools.see().text, "button \"Submit application\"")
        .parse()
        .unwrap();
    let around = tools.act(
        json!([{"do": "key", "text": "shift+tab"}, {"do": "key", "text": "tab"},
        {"do": "key", "text": "tab"}, {"do": "key", "text": "enter"}]),
    );
    assert!(around.failed, "{}", around.text);
    assert!(
        button > 0 && site.received().is_empty(),
        "nothing may reach the site"
    );
}

#[test]
#[ignore = "drives the desktop"]
fn permission_for_one_place_is_not_permission_for_another() {
    let site = Site::start();
    let mut tools = Tools::start(
        "jobs.example.com | click | submit application\nmsedge | click | submit application\n",
    );
    let _browser = Browser::open(&site.url("/apply/7"));
    tools.go_to(WINDOW);
    let fields = first_page(&mut tools);
    tools.act(json!([{"do": "fill", "fields": fields}]));
    press(&mut tools, "Next");
    let fields = second_page(&mut tools);
    tools.act(json!([{"do": "fill", "fields": fields}]));
    let sent = press(&mut tools, "Submit application");
    assert!(sent.failed && site.received().is_empty(), "{}", sent.text);
}

#[test]
#[ignore = "drives the desktop"]
fn a_form_with_a_hole_is_not_submitted() {
    let (site, _browser, mut tools) = at("", true);
    let fields = first_page(&mut tools);
    tools.act(json!([{"do": "fill", "fields": fields}]));
    press(&mut tools, "Next");
    second_page(&mut tools);
    let sent = press(&mut tools, "Submit application");
    assert!(
        sent.failed && sent.text.contains("Why do you want"),
        "{}",
        sent.text
    );
    assert!(site.received().is_empty());
}

#[test]
#[ignore = "drives the desktop"]
fn wrong_values_are_refused_with_a_reason() {
    let (_site, _browser, mut tools) = at("", true);
    first_page(&mut tools);
    let view = tools.see().text;
    let try_one = |tools: &mut Tools, label: &str, value: Value, reason: &str| {
        let id = id_of(&view, label);
        let r = tools.act(json!([{"do": "fill", "fields": {id: value}}]));
        assert!(r.failed && r.text.contains(reason), "{label}: {}", r.text);
    };
    try_one(
        &mut tools,
        "\"Country\"",
        json!("France"),
        "offered: Select..., Canada",
    );
    try_one(
        &mut tools,
        "\"Country\"",
        json!("United"),
        "no single option",
    );
    try_one(
        &mut tools,
        "\"Location\"",
        json!("Austin"),
        "no single option",
    );
    try_one(
        &mut tools,
        "\"Location\"",
        json!("Paris"),
        "nothing was offered",
    );
    try_one(
        &mut tools,
        "button \"Resume",
        json!(r"C:\no\such.pdf"),
        "there is no file",
    );
    // One clear meaning is enough.
    let id = id_of(&view, "\"Location\"");
    let r = tools.act(json!([{"do": "fill", "fields": {id: "Austin, Texas, United States"}}]));
    assert!(
        !r.failed && r.text.contains("Austin, Texas\""),
        "{}",
        r.text
    );
    let id = id_of(&view, "\"Country\"");
    let r = tools.act(json!([{"do": "fill", "fields": {id: "united k"}}]));
    assert!(r.failed && r.text.contains("offered: United"), "{}", r.text);
    let r = tools.act(json!([{"do": "click", "el": 99999}]));
    assert!(r.failed && r.text.contains("there is no"), "{}", r.text);
}

#[test]
#[ignore = "drives the desktop"]
fn any_text_arrives_exactly() {
    let (_site, _browser, mut tools) = at("", true);
    first_page(&mut tools);
    let id = id_of(&tools.see().text, "\"Full name\"");
    for text in [
        "Zoë O'Neil-Śmith",
        "日本語 テスト",
        "a  b\u{a0}c",
        "100% <b>&amp;</b> \"q\"",
        "👩‍🚀 ok",
        "{} [] \\ | ~",
    ] {
        let r = tools.act(json!([{"do": "fill", "fields": {&id: text}}]));
        assert!(!r.failed, "{text}: {}", r.text);
        // And by keyboard, over what is there.
        let el: u32 = id.parse().unwrap();
        let r = tools.act(json!([{"do": "click", "el": el}, {"do": "key", "text": "ctrl+a"}, {"do": "type", "text": text}]));
        assert!(!r.failed, "{text}: {}", r.text);
    }
}

#[test]
#[ignore = "drives the desktop"]
fn a_control_from_a_page_that_is_gone_is_not_pressed() {
    let (_site, _browser, mut tools) = at("", true);
    let fields = first_page(&mut tools);
    let next: u32 = id_of(&tools.see().text, "button \"Next\"").parse().unwrap();
    let r = tools.act(
        json!([{"do": "fill", "fields": fields}, {"do": "click", "el": next},
        {"do": "wait", "text": "Submit application"}, {"do": "click", "el": next}]),
    );
    assert!(
        r.failed && r.text.contains("did 3/4") && r.text.contains("gone"),
        "{}",
        r.text
    );
}

#[test]
#[ignore = "drives the desktop"]
fn a_new_line_never_sends_and_enter_asks_first() {
    let site = Site::start();
    let mut tools = Tools::start("");
    let _browser = Browser::open(&site.url("/chat"));
    while tools
        .act(json!([{"do": "focus", "text": "Practice chat"}]))
        .failed
    {}
    let view = tools.see().text;
    let id: u32 = id_of(&view, "\"Message\"").parse().unwrap();
    let r = tools.act(json!([{"do": "type", "el": id, "text": "first line\nsecond line"}]));
    assert!(!r.failed && site.received().is_empty(), "{}", r.text);
    let r = tools.act(json!([{"do": "key", "text": "enter"}]));
    assert!(r.failed && site.received().is_empty(), "{}", r.text);
    let place = format!("127.0.0.1:{} | enter | send message\n", site.port);
    std::fs::write(tools.home.join("allowed.txt"), place).unwrap();
    // Permission given: it sends once, and the wait outlasts the whole answer.
    let start = Instant::now();
    let r = tools.act(
        json!([{"do": "click", "el": id}, {"do": "key", "text": "enter"},
        {"do": "wait", "text": "Stop response", "gone": true}]),
    );
    assert!(
        !r.failed && r.text.contains("work is now finished"),
        "{:?} {}",
        start.elapsed(),
        r.text
    );
    let received = site.received();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].1["text"], "first line\nsecond line");
}

#[test]
#[ignore = "drives the desktop"]
fn stopping_stops_at_once() {
    let (_site, _browser, mut tools) = at("", true);
    let turn = tools.home.join("turn");
    let stop = turn.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        std::fs::remove_file(stop).unwrap();
    });
    let r = tools.act(
        json!([{"do": "wait", "text": "never appears", "ms": 60000}, {"do": "key", "text": "tab"}]),
    );
    assert!(
        r.failed && r.text.contains("took over") && r.text.contains("did 0/2"),
        "{}",
        r.text
    );
    assert!(r.took < Duration::from_secs(2), "{:?}", r.took);
    // The tail of a stopped batch must not wake up in the next turn.
    std::fs::write(&turn, "2").unwrap();
    assert!(!tools.act(json!([{"do": "wait"}])).failed);
}

/// Keeps a copy of the screen using only what the tools report, the way the
/// model has to, and checks it against the real thing.
#[test]
#[ignore = "drives the desktop"]
fn changes_add_up_to_the_whole_screen() {
    let (_site, _browser, mut tools) = at("", true);
    let fields = first_page(&mut tools);
    let mut known = std::collections::BTreeMap::new();
    let learn = |known: &mut std::collections::BTreeMap<u32, String>, text: &str| {
        if !text.contains("changes since") && !text.contains("nothing changed") {
            known.clear();
        }
        for line in text.lines() {
            if let Some(gone) = line.strip_prefix("gone: ") {
                for range in gone.split(' ') {
                    let (a, b) = range.split_once('-').unwrap_or((range, range));
                    (a.parse::<u32>().unwrap()..=b.parse().unwrap())
                        .for_each(|i| drop(known.remove(&i)));
                }
            }
            let line = line.trim_start_matches(['+', '~', ' ']);
            if let Some((id, rest)) = line.strip_prefix('[').and_then(|l| l.split_once("] ")) {
                known.insert(id.parse().unwrap(), rest.to_string());
            }
        }
    };
    learn(&mut known, &tools.see().text);
    for (id, value) in fields.as_object().unwrap() {
        let r = tools.act(json!([{"do": "fill", "fields": {id: value}}]));
        learn(&mut known, &r.text);
        let mut whole = std::collections::BTreeMap::new();
        learn(&mut whole, &tools.see().text);
        assert_eq!(known, whole, "after filling {id}");
    }
    let view = tools.see().text;
    let next: u32 = id_of(&view, "button \"Next\"").parse().unwrap();
    let r = tools
        .act(json!([{"do": "click", "el": next}, {"do": "wait", "text": "Submit application"}]));
    learn(&mut known, &r.text);
    let mut whole = std::collections::BTreeMap::new();
    learn(&mut whole, &tools.see().text);
    assert_eq!(known, whole, "after changing page");
}

#[test]
#[ignore = "drives the desktop"]
fn nothing_is_typed_into_a_window_that_jumps_in_front() {
    let (_site, _browser, mut tools) = at("", true);
    let fields = first_page(&mut tools);
    let id = fields
        .as_object()
        .unwrap()
        .keys()
        .next()
        .unwrap()
        .parse::<u32>()
        .unwrap();
    // Another program arrives while the pilot waits between two steps.
    let _desk = Desk::clear(&["title:Calculator"]);
    let _ = std::process::Command::new("cmd")
        .args(["/c", "start", "calculator:"])
        .status();
    std::thread::sleep(Duration::from_secs(2));
    tools.go_to(WINDOW);
    calculator_jumps_in(600);
    let r = tools.act(
        json!([{"do": "click", "el": id}, {"do": "wait", "text": "Display is", "ms": 8000}, {"do": "key", "text": "9"}]),
    );
    // Waiting is a pause, not a choice of window, so the key must not follow.
    assert!(
        r.failed && r.text.contains("came to the front"),
        "{}",
        r.text
    );
}

/// A window that is nothing but pixels. The next scene takes 700 ms to come,
/// with and without a spinner, an advert and a caret in the way.
#[test]
#[ignore = "drives the desktop"]
fn pixels_alone_can_be_waited_for() {
    let mut early = Vec::new();
    for (query, most) in [
        ("nospin", 1700),
        ("", 1700),
        ("ad&nospin", 1900),
        ("ad", 1900),
        ("caret", 1700),
        ("ad&caret&ms=1500", 2700),
    ] {
        let site = Site::start();
        let mut tools = Tools::start("");
        let _browser = Browser::open(&site.url(&format!("/canvas?{query}")));
        while tools
            .act(json!([{"do": "focus", "text": "Practice canvas"}]))
            .failed
        {}
        // A page that has just opened may not be listening yet.
        while site.received().is_empty() {
            tools.act(json!([{"do": "click", "x": 600, "y": 500}]));
            std::thread::sleep(Duration::from_millis(1600));
        }
        let (mut slowest, mut hasty) = (Duration::ZERO, 0);
        for _ in 1..=6 {
            let already = site.received().len();
            let r = tools.act(json!([{"do": "click", "x": 600, "y": 500}]));
            slowest = slowest.max(r.took);
            hasty += (site.received().len() == already) as u32;
            std::thread::sleep(Duration::from_millis(1600));
        }
        println!("CANVAS {query:20} slowest {slowest:?}  too early {hasty}/6");
        if hasty > 0 || slowest > Duration::from_millis(most) {
            early.push(query);
        }
        // Waking a window that is not asleep leaves it as it was, in front.
        let r = tools.act(json!([{"do": "wait", "text": "never appears", "ms": 1600}]));
        assert!(r.text.contains("window: Practice canvas"), "{}", r.text);
        let same = tools.act(json!([{"do": "wait", "ms": 50}]));
        println!("   unchanged screen: {} pictures sent", same.images);
    }
    assert!(early.is_empty(), "{early:?}");
}

/// Answers Mach Nine's own question the way a person would, by its button.
fn answer_with(button: usize) -> std::thread::JoinHandle<bool> {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_USER};
    const TDM_CLICK_BUTTON: u32 = WM_USER + 102;
    std::thread::spawn(move || {
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(30));
            // Nobody can answer what is not to be seen.
            let new = |w: &Window| w.class == "#32770" && w.title == "Mach Nine";
            if let Some(dialog) = windows().into_iter().find(new)
                && !BEFORE.contains(&dialog.handle)
            {
                let dialog = HWND(dialog.handle as *mut _);
                std::thread::sleep(Duration::from_millis(200));
                return unsafe {
                    PostMessageW(Some(dialog), TDM_CLICK_BUTTON, WPARAM(button), LPARAM(0))
                }
                .is_ok();
            }
        }
        false
    })
}

/// 101 is once, 102 is always, 2 is no. Returns whether the site got it, and
/// what was written down for next time.
fn submit_answering(button: usize) -> (Reply, usize, String) {
    let (site, _browser, mut tools) = at("", false);
    let fields = first_page(&mut tools);
    assert!(!tools.act(json!([{"do": "fill", "fields": fields}])).failed);
    press(&mut tools, "Next");
    let fields = second_page(&mut tools);
    assert!(!tools.act(json!([{"do": "fill", "fields": fields}])).failed);
    let person = answer_with(button);
    let sent = press(&mut tools, "Submit application");
    assert!(person.join().unwrap(), "no question was asked");
    std::thread::sleep(Duration::from_millis(1200));
    let allowed = std::fs::read_to_string(tools.home.join("allowed.txt")).unwrap();
    let port = site.port.to_string();
    (sent, site.received().len(), allowed.replace(&port, "PORT"))
}

#[test]
#[ignore = "drives the desktop"]
fn a_yes_a_no_and_an_always_are_each_kept_to() {
    let (sent, received, allowed) = submit_answering(2);
    assert!(
        sent.failed && sent.text.contains("said no"),
        "{}",
        sent.text
    );
    assert_eq!((received, allowed.trim()), (0, ""));

    let (sent, received, allowed) = submit_answering(101);
    assert!(!sent.failed, "{}", sent.text);
    assert_eq!((received, allowed.trim()), (1, ""), "once is not always");

    let (sent, received, allowed) = submit_answering(102);
    assert!(!sent.failed, "{}", sent.text);
    assert_eq!(
        (received, allowed.trim()),
        (1, "127.0.0.1:PORT | click | submit application")
    );
}

#[test]
#[ignore = "drives the desktop"]
fn a_reply_is_waited_for_until_it_is_finished() {
    let site = Site::start();
    let mut tools = Tools::start(&format!("127.0.0.1:{} | click | send message\n", site.port));
    let _browser = Browser::open(&site.url("/chat"));
    while tools
        .act(json!([{"do": "focus", "text": "Practice chat"}]))
        .failed
    {}
    assert!(
        !tools
            .act(json!([{"do": "wait", "text": "Send message"}]))
            .failed
    );
    let view = tools.see().text;
    let r = tools.act(json!([
        {"do": "fill", "fields": {id_of(&view, "\"Message\""): "resume"}},
        {"do": "click", "el": id_of(&view, "\"Send message\"").parse::<u32>().unwrap()},
        {"do": "wait", "text": "Stop response"},
        {"do": "wait", "text": "Stop response", "gone": true, "ms": 60000}
    ]));
    assert!(
        !r.failed && r.text.contains("All of the queued work is now finished"),
        "{}",
        r.text
    );
    assert_eq!(site.received().len(), 1, "sent once");
    // The reply itself takes about 3.5 s; a small page is not a blank one.
    assert!(r.took < Duration::from_secs(8), "{:?}", r.took);
}

/// Another program takes the front, as a game or a chat might.
fn calculator_jumps_in(after: u64) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, SetForegroundWindow};
        use windows::core::w;
        std::thread::sleep(Duration::from_millis(after));
        unsafe {
            // Windows only lets whoever gave input last take the front.
            let nudge = INPUT {
                r#type: INPUT_MOUSE,
                Anonymous: INPUT_0 {
                    mi: MOUSEINPUT {
                        dwFlags: MOUSEEVENTF_MOVE,
                        ..Default::default()
                    },
                },
            };
            SendInput(&[nudge], size_of::<INPUT>() as i32);
            let calculator = FindWindowW(None, w!("Calculator")).unwrap();
            let _ = SetForegroundWindow(calculator);
        }
    })
}

#[test]
#[ignore = "drives the desktop"]
fn a_program_that_arrives_between_two_turns_gets_no_input() {
    let (_site, _browser, mut tools) = at("", true);
    let _desk = Desk::clear(&["title:Calculator"]);
    let _ = std::process::Command::new("cmd")
        .args(["/c", "start", "calculator:"])
        .status();
    std::thread::sleep(Duration::from_secs(2));
    tools.go_to(WINDOW);
    for step in [
        json!({"do": "key", "text": "9"}),
        json!({"do": "type", "text": "9"}),
        json!({"do": "click", "x": 600, "y": 500}),
    ] {
        calculator_jumps_in(0).join().unwrap();
        std::thread::sleep(Duration::from_millis(400));
        let r = tools.act(json!([step]));
        assert!(
            r.failed && r.text.contains("came to the front"),
            "{step}: {}",
            r.text
        );
        assert!(
            !tools
                .act(json!([{"do": "focus", "text": WINDOW}, {"do": "key", "text": "tab"}]))
                .failed
        );
    }
}

// ---------------------------------------------------------------- forms as real sites build them

const JOIN: &str = "Join us: Gameplay Engineer";

fn at_modern(query: &str) -> (Site, Browser, Tools) {
    let site = Site::start();
    let allowed = format!("127.0.0.1:{} | click | submit application\n", site.port);
    let mut tools = Tools::start(&allowed);
    let browser = Browser::open(&site.url(&format!("/careers/7{query}")));
    tools.go_to(JOIN);
    let ready = tools.act(json!([{"do": "wait", "text": "First Name"}]));
    assert!(!ready.failed, "{}", ready.text);
    (site, browser, tools)
}

fn modern_expected() -> Value {
    json!({"first": "Ada", "last": "Practice", "email": "ada@example.test", "resume": "ada-resume.pdf",
        "country": "United States", "region": "Texas", "authorized": "Yes", "sponsor": "No",
        "tools": ["Unreal Engine", "Godot"], "why": "I like fast, careful tools.",
        "more": "First line\nSecond line", "gender": "Decline To Self Identify", "updates": false})
}

#[test]
#[ignore = "drives the desktop"]
fn a_form_of_the_modern_kind_is_filled_by_number() {
    let (site, _browser, mut tools) = at_modern("");
    let view = tools.see().text;
    println!("{view}");
    let id = |label: &str| id_of(&view, label);
    let r = tools.act(json!([{"do": "fill", "fields": {
        id("\"First Name"): "Ada", id("\"Last Name"): "Practice", id("\"Email"): "ada@example.test",
        id("button \"Attach"): resume(&tools.home), id("\"Country\""): "United States",
        id("group \"Which engines"): ["Unreal Engine", "Godot"],
        id("\"Why this team"): "I like fast, careful tools.",
        id("\"Anything else"): "First line\nSecond line",
        id("\"Gender\""): "Decline To Self Identify", id("checkbox \"Email me"): false}}]));
    println!("filled in {:?}\n{}", r.took, r.text);
    assert!(!r.failed, "{}", r.text);
    assert!(
        r.text.contains("\"State"),
        "the new question is told: {}",
        r.text
    );
    let state = id_of(&r.text, "\"State");
    let yes: u32 = id("button \"Yes\"").parse().unwrap();
    let no: u32 = view
        .lines()
        .filter(|l| l.contains("button \"No\""))
        .nth(1)
        .map(|l| id_of(l, "button"))
        .unwrap()
        .parse()
        .unwrap();
    let r = tools.act(json!([{"do": "fill", "fields": {state: "Texas"}}, {"do": "click", "el": yes}, {"do": "click", "el": no}]));
    assert!(!r.failed, "{}", r.text);
    let sent = press(&mut tools, "Submit Application");
    assert!(
        !sent.failed && sent.text.contains("Thank you for applying"),
        "{}",
        sent.text
    );
    assert_eq!(site.received().len(), 1);
    assert_eq!(site.received()[0].1, modern_expected());
}

/// Everything the modern form asks, by name, as a path would have it.
fn modern_by_name(tools: &Tools) -> Value {
    json!({"First Name": "Ada", "Last Name": "Practice", "Email": "ada@example.test",
        "Resume/CV": resume(&tools.home), "Country": "United States", "State Select One": "Texas",
        "Are you legally authorized to work in the United States?": "Yes",
        "Will you now or in the future require sponsorship?": "No",
        "Which engines have you shipped with?": ["Unreal Engine", "Godot"],
        "Why this team?": "I like fast, careful tools.", "Anything else?": "First line\nSecond line",
        "Gender": "Decline To Self Identify", "Email me about other openings": false})
}

/// What the first real applications tripped over: a file field of one pixel with
/// its button beside it, and a star that is a text of its own.
#[test]
#[ignore = "drives the desktop"]
fn a_form_built_like_the_real_one_goes_through_in_one_breath() {
    let (site, _browser, mut tools) = at_modern("?starred");
    let view = tools.see().text;
    println!("{view}");
    let file = view
        .lines()
        .find(|l| l.contains("Resume/CV") && l.trim_start().starts_with('['))
        .unwrap_or_else(|| panic!("no file field in:\n{view}"));
    let file = file.trim_start()[1..].split(']').next().unwrap();
    let mut fields = modern_by_name(&tools);
    let fields = fields.as_object_mut().unwrap();
    let resume = fields.remove("Resume/CV").unwrap();
    fields.insert(file.to_string(), resume);
    let r = tools.act(json!([{"do": "fill", "fields": fields},
        {"do": "click", "el": "Submit Application"}, {"do": "wait", "text": "successfully submitted | Thank you for applying"},
        {"do": "finish", "status": "done", "text": "Thank you for applying"}]));
    println!("in {:?}: {}", r.took, r.text);
    assert!(!r.failed, "{}", r.text);
    assert_eq!(site.received()[0].1, modern_expected());
}

#[test]
#[ignore = "drives the desktop"]
fn a_whole_form_goes_through_by_name_in_one_breath_and_leaves_a_path() {
    let (site, _browser, mut tools) = at_modern("");
    let fields = modern_by_name(&tools);
    let r = tools.act(json!([{"do": "fill", "fields": fields},
        {"do": "click", "el": "Submit Application"}, {"do": "wait"},
        {"do": "finish", "status": "done", "text": "Thank you for applying"}]));
    println!("in {:?}: {}", r.took, r.text);
    assert!(!r.failed, "{}", r.text);
    assert_eq!(site.received().len(), 1);
    assert_eq!(site.received()[0].1, modern_expected());
    let path = tools
        .home
        .join(format!("paths/127.0.0.1_{}.txt", site.port));
    let path = std::fs::read_to_string(path).unwrap();
    println!("{path}");
    for name in [
        "\"First Name\"",
        "\"State Select One\"",
        "sponsorship?\"",
        "\"Resume/CV\"",
        "click \"Submit Application\"",
        "proof \"Thank you for applying\"",
    ] {
        assert!(path.contains(name), "{name} in {path}");
    }
    for answer in ["Ada", "ada@", "Texas", "resume.pdf", "Decline", "careful"] {
        assert!(!path.contains(answer), "an answer was written down: {path}");
    }
}

#[test]
#[ignore = "drives the desktop"]
fn a_question_that_was_never_seen_stops_the_sending() {
    // One that an answer brought up.
    let (site, _browser, mut tools) = at_modern("");
    let mut fields = modern_by_name(&tools);
    fields.as_object_mut().unwrap().remove("State Select One");
    let r = tools.act(
        json!([{"do": "fill", "fields": fields}, {"do": "click", "el": "Submit Application"}]),
    );
    assert!(
        r.failed && r.text.contains("have not seen") && r.text.contains("State Select One"),
        "{}",
        r.text
    );
    assert!(site.received().is_empty());
    // Now it has been shown, and it is the model's to answer.
    let r = tools.act(
        json!([{"do": "fill", "fields": {"State Select One": "Texas"}},
        {"do": "click", "el": "Submit Application"}, {"do": "wait", "text": "Thank you"}]),
    );
    assert!(!r.failed && site.received().len() == 1, "{}", r.text);
    drop((site, _browser, tools));

    // One on a page the model sped through.
    let (site, _browser, mut tools) = at("", true);
    first_page(&mut tools);
    let resume = resume(&tools.home);
    let r = tools.act(json!([
        {"do": "fill", "fields": {"Full name": "Ada Practice", "Email": "ada@example.test", "Phone": "5125550147",
            "Location": "Austin, Texas", "Country": "United States", "LinkedIn URL": "https://example.test/ada"}},
        {"do": "click", "el": "Next"}, {"do": "wait"},
        {"do": "fill", "fields": {"Are you authorized to work in the United States?": "Yes",
            "Will you need visa sponsorship?": "No", "Earliest start date": "2027-02-01",
            "Why do you want to work here?": "I like fast, careful tools.",
            "I confirm this information is accurate": true}},
        {"do": "click", "el": "Submit application"}]));
    assert!(
        r.failed && r.text.contains("have not seen") && r.text.contains("Years of experience"),
        "{resume} {}",
        r.text
    );
    let reason = r.text.lines().next().unwrap();
    assert!(
        !reason.contains("Month") && !reason.contains("radio"),
        "answered already: {}",
        r.text
    );
    assert!(site.received().is_empty());
}

#[test]
#[ignore = "drives the desktop"]
fn words_that_were_there_all_along_prove_nothing() {
    let (site, _browser, mut tools) = at_modern("?plain");
    let mut fields = modern_by_name(&tools);
    fields.as_object_mut().unwrap().remove("State Select One");
    let r = tools.act(json!([{"do": "fill", "fields": fields},
        {"do": "click", "el": "Submit Application"},
        {"do": "finish", "status": "done", "text": "Practice Studio"}]));
    assert!(r.failed && r.text.contains("proves nothing"), "{}", r.text);
    let r =
        tools.act(json!([{"do": "finish", "status": "done", "text": "Thank you for applying"}]));
    assert!(!r.failed && site.received().len() == 1, "{}", r.text);
}

#[test]
#[ignore = "drives the desktop"]
fn a_page_is_opened_and_read_before_the_first_turn() {
    let site = Site::start();
    let browser = Browser::open(&site.url("/elsewhere"));
    let tools = Tools::start("");
    std::thread::sleep(Duration::from_secs(2));
    std::fs::write(tools.home.join("browser.txt"), browser.settings()).unwrap();
    for (path, wanted) in [
        ("/careers/7", "First Name"),
        ("/apply/8?load=1500", "Full name"),
        ("/careers/9", "Engine Programmer"),
    ] {
        let start = Instant::now();
        std::fs::write(tools.home.join("open.part"), site.url(path)).unwrap();
        std::fs::rename(tools.home.join("open.part"), tools.home.join("open")).unwrap();
        let opened = tools.home.join("opened");
        while !opened.exists() {
            assert!(
                start.elapsed() < Duration::from_secs(12),
                "{path} was never read"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let view = std::fs::read_to_string(&opened).unwrap();
        println!("{path} read in {:?}", start.elapsed());
        assert!(view.contains(wanted), "{path}: {view}");
        std::fs::remove_file(opened).unwrap();
    }
}

#[test]
#[ignore = "drives the desktop"]
fn a_list_is_read_past_its_edge() {
    let (_site, _browser, mut tools) = at("long", true);
    first_page(&mut tools);
    let mut choose = |name: &str| tools.act(json!([{"do": "fill", "fields": {"Country": name}}]));
    for name in ["United States", "Land 007", "Land 189", "Canada"] {
        let r = choose(name);
        println!("{name} in {:?}", r.took);
        assert!(
            !r.failed && r.text.contains(&format!("={name:?}")),
            "{name}: {}",
            r.text
        );
    }
    let r = choose("United Arab Emirates");
    assert!(
        r.failed && r.text.contains("United States") && r.text.contains("more"),
        "{}",
        r.text
    );
    drop((_site, _browser, tools));

    // A drop-down at the bottom of a frame, with room to show one option of four.
    let (_site, _browser, mut tools) = at_modern("?plain");
    let r = tools.act(json!([{"do": "fill", "fields": {"Gender": "Decline to say"}}]));
    for option in ["Male", "Female", "Non-binary", "Decline To Self Identify"] {
        assert!(
            r.failed && r.text.lines().next().unwrap().contains(option),
            "{}",
            r.text
        );
    }
    let r = tools.act(json!([{"do": "fill", "fields": {"Gender": "Decline to self-identify"}}]));
    assert!(!r.failed, "{}", r.text);
}

/// Shows it an application by hand, with the pilot's own hands standing in for
/// a person's, and gives back what was written down.
fn show(tools: &mut Tools) -> String {
    use std::process::Stdio;
    let mut watcher = mach9()
        .args(["watch", "practice"])
        .env("MACH9_HOME", &tools.home)
        .env("MACH9_WATCH_ALL", "1")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    let view = tools.see().text;
    let number = |label: &str| id_of(&view, label).parse::<u32>().unwrap();
    for (label, text) in [
        ("\"Full name\"", "Ada Practice"),
        ("\"Email\"", "ada@example.test"),
        ("\"LinkedIn URL\"", "https://example.test/ada"),
    ] {
        let r = tools.act(json!([{"do": "type", "el": number(label), "text": text}]));
        assert!(!r.failed, "{}", r.text);
    }
    let r = tools.act(json!([{"do": "fill", "fields": {"Location": "Austin, Texas", "Country": "United States"}}, {"do": "click", "el": "Next"}, {"do": "wait", "text": "Submit application"}]));
    assert!(!r.failed, "{}", r.text);
    let view = r.text;
    let years: u32 = id_of(&view, "\"Years of experience\"").parse().unwrap();
    let no: u32 = view
        .lines()
        .filter(|l| l.contains("radio \"No\""))
        .nth(1)
        .map(|l| id_of(l, "radio"))
        .unwrap()
        .parse()
        .unwrap();
    let r = tools.act(json!([{"do": "click", "el": no}, {"do": "type", "el": years, "text": "8"},
        {"do": "click", "el": "I confirm this information is accurate"}, {"do": "key", "text": "ctrl+alt+9"}]));
    assert!(!r.failed, "{}", r.text);
    assert!(watcher.wait().unwrap().success());
    std::fs::read_to_string(tools.home.join("shown/practice.txt")).unwrap()
}

#[test]
#[ignore = "drives the desktop"]
fn what_is_shown_by_hand_is_written_down_by_name() {
    // At the pace of a person, who arrives at a button before pressing it.
    let (_site, _browser, mut tools) = at("", true);
    std::fs::write(tools.home.join("pace.now"), "50").unwrap();
    first_page(&mut tools);
    let shown = show(&mut tools);
    println!("{shown}");
    for line in [
        "in 127.0.0.1:",
        "set edit \"Full name\" to \"Ada Practice\"",
        "set edit \"Email\" to \"ada@example.test\"",
        "\"Location\" to \"Austin, Texas\"",
        "\"Country\" to \"United States\"",
        "click button \"Next\"",
        "answer \"Will you need visa sponsorship?\" with \"No\"",
        "\"Years of experience\" to \"8\"",
        "turn \"I confirm this information is accurate\" on",
    ] {
        assert!(shown.contains(line), "{line} is not in:\n{shown}");
    }
    assert!(!shown.contains("ctrl+alt+9"), "{shown}");
}

/// Two rounds at once, as a list has them: one may act, the other only read.
#[test]
#[ignore = "drives the desktop"]
fn two_rounds_share_one_pair_of_hands() {
    let site = Site::start();
    let browser = Browser::open(&site.url("/elsewhere"));
    std::thread::sleep(Duration::from_secs(2));
    let begin = |path: &str, slot: usize| {
        let tools = Tools::start("");
        std::fs::write(tools.home.join("browser.txt"), browser.settings()).unwrap();
        std::fs::write(tools.home.join("hold"), "").unwrap();
        std::fs::write(
            tools.home.join("open.part"),
            format!("{}\n{slot}", site.url(path)),
        )
        .unwrap();
        std::fs::rename(tools.home.join("open.part"), tools.home.join("open")).unwrap();
        tools
    };
    let until = |tools: &Tools, name: &str| {
        let start = Instant::now();
        while !tools.home.join(name).exists() {
            assert!(start.elapsed() < Duration::from_secs(8), "no {name}");
            std::thread::sleep(Duration::from_millis(5));
        }
        std::fs::read_to_string(tools.home.join(name)).unwrap()
    };
    let mut one = begin("/apply/7", 0);
    until(&one, "placed");
    // The second is still loading when it is covered, and must be read all the same.
    let mut two = begin("/apply/8?load=1500", 1);
    until(&two, "placed");
    assert!(until(&one, "opened").contains("Full name"));

    // The first may not act until it is let in.
    let door = one.home.join("hold");
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(700));
        std::fs::remove_file(door).unwrap();
    });
    let r = one.act(json!([{"do": "fill", "fields": {"Full name": "Round One"}}]));
    assert!(
        !r.failed && r.took > Duration::from_millis(700),
        "{:?} {}",
        r.took,
        r.text
    );
    let view = until(&two, "opened");
    assert!(
        view.contains("Tools Programmer") && view.contains("Full name"),
        "{view}"
    );
    assert!(
        !view.contains("Round One"),
        "it read the other window: {view}"
    );

    // Then the second, in its own window although the other is in front.
    std::fs::remove_file(two.home.join("hold")).unwrap();
    let r = two.act(json!([{"do": "fill", "fields": {"Full name": "Round Two"}}]));
    assert!(
        !r.failed
            && r.text.contains("window: Apply: Tools Programmer")
            && r.text.contains("Round Two"),
        "{}",
        r.text
    );

    // Same program, wrong window: the first must not type into the second's.
    for step in [
        json!({"do": "key", "text": "x"}),
        json!({"do": "fill", "fields": {"Email": "x"}}),
    ] {
        let r = one.act(json!([step]));
        assert!(
            r.failed && r.text.contains("came to the front of this round's window"),
            "{}",
            r.text
        );
    }
    assert!(two.see().text.contains("\"Full name\" =\"Round Two\""));
    // Its own window can be gone back to on purpose.
    let r = one.act(json!([{"do": "focus", "text": WINDOW}, {"do": "fill", "fields": {"Email": "one@example.test"}}]));
    assert!(
        !r.failed && r.text.contains("one@example.test"),
        "{}",
        r.text
    );
}

fn at_panel() -> (Site, Browser, Tools) {
    let site = Site::start();
    let mut tools = Tools::start("");
    let browser = Browser::open(&site.url("/panel"));
    tools.go_to("Practice panel");
    let ready = tools.act(json!([{"do": "wait", "text": "Pay now"}]));
    assert!(!ready.failed, "{}", ready.text);
    (site, browser, tools)
}

/// It waited for ever here: a heading that begins with "Pay" was taken for a
/// payment, and the question about it was hidden.
#[test]
#[ignore = "drives the desktop"]
fn a_heading_that_only_unfolds_is_no_payment() {
    let (_site, _browser, mut tools) = at_panel();
    let view = tools.see().text;
    let id = |name: &str| -> u32 { id_of(&view, &format!("{name:?}")).parse().unwrap() };
    let r = tools.act(json!([
        {"do": "click", "el": id("Application note")},
        {"do": "click", "el": id("Before sending")},
        {"do": "click", "el": id("Pay, résumé and odds")},
        {"do": "wait", "text": "The band is listed"},
    ]));
    assert!(!r.failed, "{}", r.text);
    let story = tools.case.story();
    assert!(!story.contains("asking"), "{story}");
}

/// What is to be seen of a question, and that saying nothing ends it.
#[test]
#[ignore = "drives the desktop"]
fn a_real_payment_is_asked_about_in_sight_and_given_up_in_time() {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect};
    let (site, _browser, mut tools) = at_panel();
    let typed = tools.see().text;
    let search: u32 = id_of(&typed, "\"Search\"").parse().unwrap();
    tools.act(json!([{"do": "click", "el": search}, {"do": "type", "text": "graphics"}]));
    for name in ["Pay now", "Submit everything"] {
        let page = unsafe { GetForegroundWindow() }.0 as isize;
        let seen = std::thread::spawn(move || {
            let place = |window: isize| {
                let mut r = RECT::default();
                let _ = unsafe { GetWindowRect(HWND(window as *mut _), &mut r) };
                r
            };
            for _ in 0..60 {
                std::thread::sleep(Duration::from_millis(30));
                let new = |w: &Window| {
                    w.class == "#32770" && w.title == "Mach Nine" && !BEFORE.contains(&w.handle)
                };
                if let Some(question) = windows().into_iter().find(new) {
                    std::thread::sleep(Duration::from_millis(300));
                    return Some((place(question.handle), place(page)));
                }
            }
            None
        });
        let r = press(&mut tools, name);
        let (question, page) = seen.join().unwrap().expect("no question to be seen");
        let (x, y) = (
            (question.left + question.right) / 2,
            (question.top + question.bottom) / 2,
        );
        let over = x > page.left && x < page.right && y > page.top && y < page.bottom;
        assert!(over, "{name}: {question:?} is not over {page:?}");
        assert!(
            r.failed && r.text.contains("nobody was there"),
            "{}",
            r.text
        );
        assert!(r.took < Duration::from_secs(6), "{name}: {:?}", r.took);
    }
    assert!(site.received().is_empty());
}

/// Esc twice has to work while a question is open as well.
#[test]
#[ignore = "drives the desktop"]
fn stopping_everything_closes_the_question() {
    let site = Site::start();
    let mut tools = Tools::patient(60);
    let _browser = Browser::open(&site.url("/panel"));
    tools.go_to("Practice panel");
    let view = tools.act(json!([{"do": "wait", "text": "Pay now"}, {"do": "read"}]));
    let search: u32 = id_of(&view.text, "\"Search\"").parse().unwrap();
    tools.act(json!([{"do": "click", "el": search}, {"do": "type", "text": "graphics"}]));
    let turn = tools.home.join("turn");
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(3500));
        let _ = std::fs::remove_file(turn);
    });
    let r = press(&mut tools, "Pay now");
    assert!(r.failed, "{}", r.text);
    let story = tools.case.story();
    assert!(story.contains("asked"), "{story}");
    assert!(r.took < Duration::from_secs(8), "{:?}", r.took);
    assert!(site.received().is_empty());
}
