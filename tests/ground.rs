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
    let start = Instant::now();
    while tools.act(json!([{"do": "focus", "text": WINDOW}])).failed {
        assert!(start.elapsed() < Duration::from_secs(20), "the browser never opened");
    }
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
    assert!(done.failed || site.received().len() == 1, "finished without proof");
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
