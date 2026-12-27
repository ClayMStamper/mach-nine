//! Forms as the big application hosts build them, and what tripped over them.
//!
//!     cargo test --profile quick --test hosted -- --ignored --test-threads 1

mod common;
use common::*;
use serde_json::{Value, json};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{PCWSTR, w};

fn at_hosted(query: &str) -> (Site, Browser, Tools) {
    let site = Site::start();
    let allowed = format!("127.0.0.1:{} | click | submit application\n", site.port);
    let mut tools = Tools::start(&allowed);
    let browser = Browser::open(&site.url(&format!("/careers/7?hosted&plain{query}")));
    tools.go_to("Join us");
    let ready = tools.act(json!([{"do": "wait", "text": "First Name"}]));
    assert!(!ready.failed, "{}", ready.text);
    (site, browser, tools)
}

fn maximize() {
    unsafe {
        let window = FindWindowW(PCWSTR::null(), w!("Join us: Gameplay Engineer")).unwrap();
        let _ = ShowWindow(window, SW_MAXIMIZE);
    }
    std::thread::sleep(std::time::Duration::from_millis(500));
}

fn pace(tools: &Tools, percent: &str) {
    std::fs::write(tools.home.join("pace.now"), percent).unwrap();
}

const MAY: &str = "Are you legally authorized to work in the United States?";
const VISA: &str = "Will you now or in the future require sponsorship?";

fn answers(tools: &Tools) -> Value {
    json!({"First Name": "Ada", "Last Name": "Practice", "Email": "ada@example.test",
        "Resume/CV": resume(&tools.home), "Country": "United States", MAY: "Yes", VISA: "No",
        "Gender": "Decline To Self Identify"})
}

fn sent(site: &Site) -> Vec<(String, Value)> {
    let all = site.received();
    println!("   sent: {all:?}");
    all
}

/// A list that shows its answer beside an input that stays empty was taken for
/// unanswered, and the button never pressed.
#[test]
#[ignore = "drives the desktop"]
fn a_hosted_form_goes_through() {
    for (percent, large) in [("100", false), ("33", true)] {
        let (site, _browser, mut tools) = at_hosted("");
        if large {
            maximize();
        }
        pace(&tools, percent);
        let fields = answers(&tools);
        let r = tools.act(
            json!([{"do": "fill", "fields": fields}, {"do": "click", "el": "Submit Application"},
            {"do": "wait", "text": "Thank you for applying", "ms": 5000}]),
        );
        println!("{percent}%: {:?}", r.took);
        assert!(!r.failed, "{percent}%: {}", r.text);
        let all = sent(&site);
        assert_eq!(all.len(), 1);
        let all = all[0].1.to_string();
        for part in [
            "United States",
            "Decline To Self Identify",
            "ada-resume.pdf",
        ] {
            assert!(all.contains(part), "{part} in {all}");
        }
    }
}

/// What is really missing is still named, and only that. A second press is the
/// model's word against ours, and then the page's own check decides.
#[test]
#[ignore = "drives the desktop"]
fn a_list_without_an_answer_is_still_missed() {
    let (site, _browser, mut tools) = at_hosted("&needed");
    let mut fields = answers(&tools);
    fields.as_object_mut().unwrap().remove("Gender");
    let press = json!({"do": "click", "el": "Submit Application"});
    let r = tools.act(json!([{"do": "fill", "fields": fields}, press]));
    assert!(r.failed && r.text.contains("not pressed"), "{}", r.text);
    let said = r.text.lines().next().unwrap();
    assert!(
        said.contains("Gender") && !said.contains("Country"),
        "{said}"
    );
    assert!(sent(&site).is_empty());
    let r = tools
        .act(json!([press, {"do": "wait", "text": "This field is required: gender", "ms": 3000}]));
    assert!(!r.failed, "{}", r.text);
    assert!(sent(&site).is_empty(), "the page itself does not send it");
    let r = tools.act(
        json!([{"do": "fill", "fields": {"Gender": "Female"}}, press,
        {"do": "wait", "text": "Thank you for applying", "ms": 5000}]),
    );
    assert!(!r.failed, "{}", r.text);
    assert_eq!(sent(&site).len(), 1);
}

/// A field to type into that is empty is no matter of opinion.
#[test]
#[ignore = "drives the desktop"]
fn an_empty_field_never_goes_out() {
    let press = json!({"do": "click", "el": "Submit Application"});
    let (site, _browser, mut tools) = at_hosted("");
    let mut fields = answers(&tools);
    fields.as_object_mut().unwrap().remove("Email");
    tools.act(json!([{"do": "fill", "fields": fields}]));
    for _ in 0..3 {
        let r = tools.act(json!([press]));
        assert!(r.failed && r.text.contains("Email"), "{}", r.text);
    }
    assert!(sent(&site).is_empty());
}

/// Trying other spots must never end in pressing what lies on top.
#[test]
#[ignore = "drives the desktop"]
fn what_is_under_a_veil_is_not_pressed() {
    for percent in ["100", "33"] {
        let (site, _browser, mut tools) = at_hosted("&veil");
        pace(&tools, percent);
        for el in ["Yes", "Attach", "Submit Application"]
            .iter()
            .cycle()
            .take(6)
        {
            let view = tools.see().text;
            let id = id_of(&view, &format!("button \"{el}\""));
            let r = tools
                .act(json!([{"do": "click", "el": id.parse::<u32>().unwrap(), "confirm": "test"}]));
            assert!(r.failed, "{el}: {}", r.text);
        }
        assert!(sent(&site).is_empty(), "it pressed the veil");
    }
}

/// The page says where every press landed. Just after a scroll Edge tells of the
/// places from before, and version 1.0 pressed there, or refused to press at all:
/// more so below full speed, where there are pauses for that to happen in.
#[test]
#[ignore = "drives the desktop"]
fn every_press_lands_where_it_was_meant_to() {
    let mut wrong = Vec::new();
    for percent in ["100", "44", "33"] {
        let (site, _browser, mut tools) = at_hosted("&witness");
        pace(&tools, percent);
        let fields = answers(&tools);
        let filled = tools.act(json!([{"do": "fill", "fields": fields}]));
        assert!(!filled.failed, "{}", filled.text);
        let view = tools.see().text;
        let buttons = view.lines().filter_map(|l| {
            let (id, rest) = l.trim_start().strip_prefix('[')?.split_once(']')?;
            let ours = rest.contains("button \"Yes\"") || rest.contains("button \"No\"");
            ours.then(|| id.parse().unwrap())
        });
        let buttons: Vec<u32> = buttons.collect();
        assert_eq!(buttons.len(), 4, "{view}");
        for n in 0..12 {
            let at = n * 3 % 4;
            let away = match n % 3 {
                0 => json!({"do": "key", "text": "Home"}),
                1 => json!({"do": "scroll", "x": 600, "y": 500, "amount": 9}),
                _ => json!({"do": "scroll", "x": 600, "y": 500, "amount": 3}),
            };
            let before = site.received().len();
            let r = tools.act(json!([{"do": "click", "el": "Last Name"}, away,
                {"do": "click", "el": buttons[at]}]));
            std::thread::sleep(std::time::Duration::from_millis(150));
            let landed = site.received()[before..].last().cloned();
            if r.failed || landed.as_ref().is_none_or(|l| l.1["pick"] != json!(at)) {
                let line = r.text.lines().next().unwrap().to_string();
                wrong.push(format!("{percent}% press {n} on {at}: {landed:?} {line}"));
            }
        }
        let beside = tools.case.story().matches("aimed beside").count();
        println!("{percent}%: 12 presses, {beside} of all aims beside the middle");
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
