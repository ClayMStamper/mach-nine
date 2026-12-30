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
            // Two presses, two reports: of the field, then of the button. A late one
            // is not a stray one.
            let sent = std::time::Instant::now();
            while site.received().len() < before + 2 && sent.elapsed().as_millis() < 1500 {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            if sent.elapsed().as_millis() > 150 {
                println!("press {n}: told after {:?}", sent.elapsed());
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            let landed = site
                .received()
                .get(before + 1..)
                .and_then(|l| l.last().cloned());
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

/// The pieces of the hosts' own markup, on a page and in another site's frame.
fn at_host(framed: bool, talkative: bool) -> (Site, Browser, Tools) {
    let site = Site::start();
    let allowed = ["127.0.0.1", "localhost"]
        .map(|host| format!("{host}:{} | click | submit application\n", site.port))
        .concat();
    let mut tools = Tools::start(&allowed);
    let path = if framed {
        format!("/framed/{}", site.port)
    } else {
        "/host".to_string()
    };
    let url = site.url(&path);
    let browser = if talkative {
        Browser::open_talkative(&url)
    } else {
        Browser::open(&url)
    };
    tools.go_to("Join us");
    let ready = tools.act(json!([{"do": "wait", "text": "Submit application"}]));
    assert!(!ready.failed, "{}", ready.text);
    (site, browser, tools)
}

/// Every field alone, so that one fault does not hide the next.
fn faults_of(tools: &mut Tools) -> Vec<String> {
    let cv = json!(resume(&tools.home));
    let mut wrong = Vec::new();
    let view = tools.see().text;
    println!("{view}");
    let fields = [
        ("Full name", json!("Ada Practice")),
        (
            "Which location are you applying for?",
            json!("Foster City, CA"),
        ),
        ("Do you require sponsorship?", json!("Yes")),
        ("Gender", json!("Male")),
        ("Racei", json!("White (Not Hispanic or Latino)")),
        ("I am aware that this is a hybrid role.", json!("Yes")),
        ("How did you hear about us?", json!("News outlet")),
        ("Resume/CV", cv.clone()),
        ("Transcript", cv.clone()),
        ("Cover Letter", cv.clone()),
        ("Portfolio", cv),
        ("Country", json!("United States +1")),
        ("School", json!("Texas State University")),
    ];
    for (name, value) in fields {
        let r = tools.act(json!([{"do": "fill", "fields": {name: value}}]));
        let line = r.text.lines().next().unwrap_or("").to_string();
        println!("   {name:42} {:>5} ms  {line}", r.took.as_millis());
        if r.failed {
            wrong.push(format!("{name}: {line}"));
        }
    }
    wrong
}

fn host_goes_through(framed: bool, talkative: bool) {
    let (site, _browser, mut tools) = at_host(framed, talkative);
    let mut wrong = faults_of(&mut tools);
    let r = tools.act(json!([{"do": "click", "el": "Submit application"},
        {"do": "wait", "text": "Application Received", "ms": 4000}]));
    if r.failed {
        wrong.push(r.text.lines().next().unwrap().to_string());
    }
    let all = sent(&site);
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    assert_eq!(all.len(), 1);
    let cv = "ada-resume.pdf";
    let right = json!({"name": "Ada Practice", "place": "Foster City, CA", "visa": "Yes",
        "gender": "Male", "race": "White (Not Hispanic or Latino)", "hybrid": "Yes",
        "heard": "News outlet", "country": "United States +1", "school": "Texas State University",
        "files": {"lever": cv, "green": cv, "cover": cv, "matter": cv}});
    assert_eq!(all[0].1, right);
}

#[test]
#[ignore = "drives the desktop"]
fn the_hosts_own_markup_goes_through() {
    host_goes_through(false, false);
}

#[test]
#[ignore = "drives the desktop"]
fn a_form_in_another_sites_frame_goes_through() {
    host_goes_through(true, false);
}

/// A page is laid out with lists too. Their items were counted as options of the
/// drop-down that was open, so the answer after the right one was chosen.
#[test]
#[ignore = "drives the desktop"]
fn items_of_the_page_are_no_options() {
    host_goes_through(false, true);
}

#[test]
#[ignore = "drives the desktop"]
fn a_talkative_frame_goes_through() {
    host_goes_through(true, true);
}

/// What was typed to find an answer reads like the answer. A list that closes and
/// takes nothing was reported as filled in, and the form went out without it.
#[test]
#[ignore = "drives the desktop"]
fn a_choice_that_is_not_taken_is_no_success() {
    let site = Site::start();
    let mut tools = Tools::start("");
    let _browser = Browser::open(&site.url("/host?deaf"));
    tools.go_to("Join us");
    tools.act(json!([{"do": "wait", "text": "Submit application"}]));
    for (name, value) in [
        ("Country", "United States +1"),
        ("School", "Texas State University"),
    ] {
        let r = tools.act(json!([{"do": "fill", "fields": {name: value}}]));
        assert!(r.failed, "{name}: {}", r.text);
        let view = tools.see().text;
        let line = view.lines().find(|l| l.contains(&format!("\"{name}")));
        let line = line.unwrap_or_else(|| panic!("no {name} in {view}"));
        assert!(!line.contains(value), "left in the field: {line}");
    }
}

/// Round buttons count as answered once one of them is on, and not before.
#[test]
#[ignore = "drives the desktop"]
fn round_buttons_without_an_answer_are_still_missed() {
    let (site, _browser, mut tools) = at_host(false, true);
    let heard = "How did you hear about us?";
    let r = tools.act(json!([{"do": "fill", "fields": {
        "I am aware that this is a hybrid role.": "Yes"}},
        {"do": "click", "el": "Submit application"}]));
    let said = r.text.lines().next().unwrap().to_string();
    assert!(
        r.failed && said.contains("Word of mouth") && said.contains("News outlet"),
        "{said}"
    );
    assert!(
        !said.contains("\"Yes\"") && !said.contains("\"No\""),
        "{said}"
    );
    tools.act(json!([{"do": "fill", "fields": {heard: "News outlet"}}]));
    let r = tools.act(json!([{"do": "click", "el": "Submit application"}]));
    let said = r.text.lines().next().unwrap();
    assert!(!said.contains("Word of mouth"), "{said}");
    assert!(sent(&site).is_empty());
}

fn at_host_with(query: &str) -> (Site, Browser, Tools) {
    let site = Site::start();
    let allowed = format!("127.0.0.1:{} | click | submit application\n", site.port);
    let mut tools = Tools::start(&allowed);
    let browser = Browser::open(&site.url(&format!("/host?{query}")));
    tools.go_to("Join us");
    let ready = tools.act(json!([{"do": "wait", "text": "Submit application"}]));
    assert!(!ready.failed, "{}", ready.text);
    (site, browser, tools)
}

/// A host put in an old file that it had kept. The one button there took that away,
/// and was pressed as if it asked for a new one. The number to dial was in two pieces.
#[test]
#[ignore = "drives the desktop"]
fn a_file_the_host_kept_is_replaced() {
    let (_site, _browser, mut tools) = at_host_with("kept");
    let cv = json!(resume(&tools.home));
    assert!(tools.see().text.contains("Remove file"));
    for (name, value) in [("Cover Letter", cv), ("Country", json!("United States +1"))] {
        let r = tools.act(json!([{"do": "fill", "fields": {name: value}}]));
        println!("   {name}: {} ms", r.took.as_millis());
        assert!(!r.failed, "{name}: {}", r.text);
    }
    let view = tools.see().text;
    assert!(
        !view.contains("old-letter.pdf") && view.contains("ada-resume.pdf"),
        "{view}"
    );
}

/// A page that keeps its form and complains was watched to the end of the wait.
#[test]
#[ignore = "drives the desktop"]
fn a_complaint_after_submit_is_heard_at_once() {
    let (_site, _browser, mut tools) = at_host_with("picky");
    faults_of(&mut tools);
    let r = tools.act(json!([{"do": "click", "el": "Submit application"},
        {"do": "wait", "text": "Application Received", "ms": 20000}]));
    let line = r.text.lines().next().unwrap();
    println!("   {} ms: {line}", r.took.as_millis());
    assert!(r.failed && line.contains("needs corrections"), "{line}");
    assert!(r.took.as_millis() < 9000, "{} ms", r.took.as_millis());
}

/// The page stood still while a long answer was on its way in, and the half of it that
/// was there was called a failure. What came next must not get the other half.
#[test]
#[ignore = "drives the desktop"]
fn a_long_answer_may_take_its_time() {
    let (_site, _browser, mut tools) = at_host_with("stall");
    let long = "I've always enjoyed the point where separate systems come together. ".repeat(12);
    let long = format!("{}\n\nThat is why.", long.trim_end());
    let r = tools.act(json!([{"do": "fill", "fields": {
        "Why us?": long, "Anything else?": "No, thank you"}}]));
    println!(
        "   {} ms: {}",
        r.took.as_millis(),
        r.text.lines().next().unwrap()
    );
    assert!(!r.failed, "{}", r.text);
    let view = tools.see().text;
    assert!(view.contains("\"No, thank you\""), "{view}");
    let r = tools.act(json!([{"do": "read", "text": "Why us"}]));
    assert!(!r.failed, "{}", r.text);
}

/// A search for a state finds towns that begin like it. The state is meant, and where
/// nothing is for certain, the reply says what there was to choose from.
#[test]
#[ignore = "drives the desktop"]
fn a_state_is_found_among_towns() {
    let (_site, _browser, mut tools) = at_host_with("stall");
    let fill = |tools: &mut Tools, name: &str, value: &str| {
        let r = tools.act(json!([{"do": "fill", "fields": {name: value}}]));
        let line = r.text.lines().next().unwrap().to_string();
        println!("   {value}: {} ms: {line}", r.took.as_millis());
        (r.failed, line)
    };
    let home = "Where do you live?";
    let (failed, said) = fill(&mut tools, home, "Paris");
    assert!(
        failed && said.contains("Paris, France") && said.contains("Paris, TX"),
        "{said}"
    );
    let (failed, said) = fill(&mut tools, home, "Texas");
    assert!(!failed, "{said}");
    let view = tools.see().text;
    assert!(view.contains("\"Texas, USA\""), "{view}");
}

/// A heading has the name of the one field under it. The field is meant.
#[test]
#[ignore = "drives the desktop"]
fn a_field_goes_before_the_heading_around_it() {
    let (_site, _browser, mut tools) = at_host_with("stall");
    println!("{}", tools.see().text);
    let r = tools.act(json!([{"do": "fill", "fields": {"Phone": "5125550147"}}]));
    assert!(!r.failed, "{}", r.text);
}
