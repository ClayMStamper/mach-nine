//! What keeps an application cheap: answers that go in without Claude, small
//! pictures, and an end to what costs too much. Practice pages only.

mod common;
use common::*;
use serde_json::{Value, json};

const ANSWERS: &str = "Full name = Ada Practice\nEmail = ada@example.test\nPhone = 5125550147\n\
    Location = Austin, Texas\nCountry = United States\nLinkedIn = https://example.test/ada\n\
    *authorized to work in the United States* = Yes\n*need visa sponsorship* = No\n\
    Years of experience = 8\nEarliest start date = 2027-02-01\n\
    I confirm this information is accurate = Yes\n";

/// A list of practice applications, with saved answers and a Claude that does this.
fn applying(answers: &str, script: Value, pages: &[&str]) -> (Site, Browser, Stage, String) {
    let site = Site::start();
    let stage = Stage::new(script);
    let cv = resume(&stage.home);
    std::fs::write(
        stage.home.join("answers.txt"),
        format!("{answers}Resume = {cv}\n"),
    )
    .unwrap();
    let allowed = format!("127.0.0.1:{} | click | submit application\n", site.port);
    std::fs::write(stage.home.join("allowed.txt"), allowed).unwrap();
    let browser = Browser::open(&site.url("/elsewhere"));
    std::fs::write(stage.home.join("browser.txt"), browser.settings()).unwrap();
    std::thread::sleep(std::time::Duration::from_secs(2));
    let items: Vec<String> = pages.iter().map(|p| site.url(p)).collect();
    let list = stage.list(&items.join("\n"));
    (site, browser, stage, list)
}

fn whole() -> Value {
    json!({"name": "Ada Practice", "email": "ada@example.test", "phone": "(512) 555-0147",
        "city": "Austin, Texas", "country": "United States", "resume": "ada-resume.pdf",
        "link": "https://example.test/ada", "authorized": "Yes", "sponsor": "No", "years": "8",
        "start": "2027-02-01", "why": "I like fast, careful tools.", "agree": true})
}

/// The one answer that is not saved, and the presses.
fn rest(more: Value) -> Value {
    let mut fields = json!({"Why do you want to work here?": "I like fast, careful tools."});
    fields
        .as_object_mut()
        .unwrap()
        .extend(more.as_object().unwrap().clone());
    json!([{"do": "click", "el": "Next"}, {"do": "fill", "fields": fields},
        {"do": "click", "el": "Submit application"},
        {"do": "wait", "text": "Application received"},
        {"do": "finish", "status": "done", "text": "Application received"}])
}

#[test]
#[ignore = "drives the desktop"]
fn saved_answers_go_in_on_every_page() {
    let (site, _browser, stage, list) = applying(
        ANSWERS,
        json!([{"do": [{"act": rest(json!({}))}]}]),
        &["/apply/7", "/apply/8"],
    );
    let shown = stage.play(&["--each", &list, "apply at {}"], &[]);
    println!("{}", shown.text);
    let sent = site.received();
    assert_eq!(sent.len(), 2, "{}", shown.text);
    for (_, sent) in sent {
        assert_eq!(sent, whole());
    }
    // The path tells what was saved from what was not, and holds no answer.
    let folder = stage.home.join("paths");
    let file = std::fs::read_dir(folder).unwrap().next().unwrap().unwrap();
    let path = std::fs::read_to_string(file.path()).unwrap();
    assert!(
        path.contains("saved \"Full name\"") && path.contains("fill \"Why do you"),
        "{path}"
    );
    assert!(
        !path.contains("Ada") && !path.contains("5125550147"),
        "{path}"
    );
}

#[test]
#[ignore = "drives the desktop"]
fn what_claude_fills_in_goes_before_what_is_saved() {
    let mut act =
        rest(json!({"Years of experience": "9", "Will you need visa sponsorship?": "Yes"}));
    let first = json!({"do": "fill", "fields": {"Phone": "5125550199"}});
    act.as_array_mut().unwrap().insert(0, first);
    let (site, _browser, stage, list) =
        applying(ANSWERS, json!([{"do": [{"act": act}]}]), &["/apply/7"]);
    let shown = stage.play(&["--each", &list, "apply at {}"], &[]);
    let mut want = whole();
    want["phone"] = json!("(512) 555-0199");
    want["years"] = json!("9");
    want["sponsor"] = json!("Yes");
    let sent = site.received();
    assert_eq!(sent.len(), 1, "{}", shown.text);
    assert_eq!(sent[0].1, want);
}

/// Nothing is guessed: a question that is worded otherwise stays open, and the
/// form does not go out with it.
#[test]
#[ignore = "drives the desktop"]
fn an_answer_to_something_else_is_not_used() {
    let answers = ANSWERS.replace("in the United States*", "in Canada*");
    let (site, _browser, stage, list) = applying(
        &answers,
        json!([{"do": [{"act": rest(json!({}))}, {"say": "stuck"}]}]),
        &["/apply/7"],
    );
    let shown = stage.play(&["--each", &list, "apply at {}"], &[]);
    println!("{}", shown.text);
    assert!(site.received().is_empty(), "{}", shown.text);
    assert!(shown.text.contains("authorized to work"), "{}", shown.text);
}

/// One that does not go in is said, and is not tried for ever.
#[test]
#[ignore = "drives the desktop"]
fn a_saved_answer_that_does_not_fit_is_said_once() {
    let answers = ANSWERS.replace("= United States\n", "= Atlantis\n");
    let (site, _browser, stage, list) = applying(
        &answers,
        json!([{"do": [{"act": rest(json!({}))},
            {"act": [{"do": "fill", "fields": {"Country": "Canada"}}]}, {"act": rest(json!({}))}]}]),
        &["/apply/7"],
    );
    let shown = stage.play(&["--each", &list, "apply at {}"], &[]);
    println!("{}", shown.text);
    assert_eq!(
        shown.text.matches("did not go in").count(),
        1,
        "{}",
        shown.text
    );
    let sent = site.received();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].1["country"], "Canada");
}

#[test]
#[ignore = "takes the wheel"]
fn an_item_that_costs_too_much_is_set_aside() {
    // Every turn of this one reads 100 tokens.
    let looks =
        json!([{"see": {}}, {"see": {}}, {"see": {}}, {"see": {}}, {"see": {}}, {"see": {}}]);
    let mut pressed = looks.as_array().unwrap().clone();
    pressed.insert(0, json!({"touch": "pressed"}));
    let done = json!([{"act": [{"do": "finish", "status": "ask", "say": "mine"}]}]);
    let script =
        json!([{"when": "dear", "do": looks}, {"when": "sent", "do": pressed}, {"do": done}]);
    let stage = Stage::new(script);
    let list = stage.list("dear\nsent\ncheap\n");
    let shown = stage.play(&["--each", &list, "--limit", "300", "do {}"], &[]);
    println!("{}", shown.text);
    let ended: Vec<(String, String)> = stage
        .ledger()
        .into_iter()
        .filter(|(s, _)| s != "started")
        .collect();
    let want = [("ask", "dear"), ("uncertain", "sent"), ("ask", "cheap")];
    assert_eq!(ended, want.map(|(a, b)| (a.to_string(), b.to_string())));
    assert!(
        shown.text.matches("set aside after").count() >= 2,
        "{}",
        shown.text
    );
    assert!(shown.text.contains("mine"), "{}", shown.text);
    // Without a limit it goes on to the end.
    let list = stage.list("dear again\n");
    let shown = stage.play(&["--each", &list, "--limit", "0", "do {}"], &[]);
    assert!(!shown.text.contains("set aside"), "{}", shown.text);
}

#[test]
#[ignore = "takes the wheel"]
fn what_keeps_going_wrong_is_given_up() {
    let miss = |n: u32| json!({"act": [{"do": "click", "el": format!("Button {n}")}]});
    let script = json!([
        {"when": "stuck", "do": [miss(1), miss(2), miss(3), miss(4), miss(5)]},
        {"when": "varied", "do": [miss(1), {"act": [{"do": "no such step"}]}, miss(2),
            {"act": [{"do": "finish", "status": "ask", "say": "mine"}]}]}
    ]);
    let stage = Stage::new(script);
    let list = stage.list("stuck\nvaried\n");
    let shown = stage.play(&["--each", &list, "do {}"], &[]);
    println!("{}", shown.text);
    assert_eq!(
        shown.text.matches("went wrong 3 times").count(),
        2,
        "{}",
        shown.text
    );
    assert!(shown.text.contains("mine"), "{}", shown.text);
}

#[test]
#[ignore = "drives the desktop"]
fn a_picture_shows_what_failed_and_no_more() {
    let site = Site::start();
    let mut tools = Tools::start("");
    let _browser = Browser::open(&site.url("/apply/7"));
    tools.go_to("Apply: Gameplay Engineer");
    tools.act(json!([{"do": "wait", "text": "Country"}]));
    let size = |text: &str| {
        let line = text
            .lines()
            .find(|l| l.contains("refer to"))
            .unwrap()
            .to_string();
        let words = line.split([' ', '.', ':', ',']);
        let mut sizes = words.filter_map(|w| {
            let (w, h) = w.split_once('x')?;
            Some((w.parse::<i32>().ok()?, h.parse::<i32>().ok()?))
        });
        sizes.next_back().unwrap()
    };
    let small = |r: &Reply| {
        let (w, h) = size(&r.text);
        r.images == 1 && w <= 600 && h <= 280 && r.text.lines().count() < 5
    };
    let one = tools.call("see", json!({"el": "LinkedIn URL"}));
    assert!(!one.failed && small(&one), "{}", one.text);
    let wrong = tools.act(json!([{"do": "fill", "fields": {"Country": "Atlantis"}}]));
    assert!(wrong.failed && wrong.images == 0, "{}", wrong.text);
    let near = tools.call("see", json!({"image": true}));
    assert!(
        small(&near) && near.text.contains("Country"),
        "{}",
        near.text
    );
    let all = tools.call("see", json!({"image": true}));
    assert!(all.images == 1 && size(&all.text).0 > 1000, "{}", all.text);
    let gone = tools.call("see", json!({"el": "No such thing"}));
    assert!(gone.failed && gone.images == 0, "{}", gone.text);
    // A place in a small picture is that place on the screen.
    let el = tools.call("see", json!({"el": "Full name"}));
    let (w, h) = size(&el.text);
    let r = tools.act(json!([{"do": "type", "x": w / 2, "y": h / 2 - 5, "text": "Ada"}]));
    assert!(!r.failed && r.text.contains("Ada"), "{}", r.text);
}

/// The page says that it went through, in words that nobody thought of.
#[test]
#[ignore = "drives the desktop"]
fn other_words_than_expected_are_said_soon() {
    let mut act = rest(json!({}));
    act[3]["text"] = json!("successfully submitted | thank you for applying");
    act[4]["text"] = act[3]["text"].clone();
    let end = json!([{"do": "finish", "status": "done", "text": "Application received"}]);
    let script = json!([{"do": [{"act": act}, {"act": end}]}]);
    let (site, _browser, stage, list) = applying(ANSWERS, script, &["/apply/7"]);
    let shown = stage.play(&["--each", &list, "apply at {}"], &[]);
    println!("{} {:?}", shown.text, shown.took);
    assert_eq!(site.received().len(), 1);
    assert!(shown.text.contains("the form is gone"), "{}", shown.text);
    assert_eq!(stage.ledger().last().unwrap().0, "done");
    assert!(shown.took.as_secs() < 16, "{:?}", shown.took);
}

/// "Website" was a box to tick, for where one heard of the job. The saved address did
/// not go into it, and that cost a turn on a real form.
#[test]
#[ignore = "drives the desktop"]
fn a_saved_address_is_nothing_to_tick() {
    let steps = json!([{"do": "fill", "fields": {"Anything else?": "No"}},
        {"do": "finish", "status": "ask", "say": "enough"}]);
    let answers = "Full name = Ada Practice\nWebsite = https://example.test/ada\n";
    let (site, _browser, stage, list) =
        applying(answers, json!([{"do": [{"act": steps}]}]), &["/host?stall"]);
    let shown = stage.play(&["--each", &list, "apply at {}"], &[]);
    println!("{}", shown.text);
    assert!(!shown.text.contains("did not go in"), "{}", shown.text);
    assert!(shown.text.contains("enough"), "{}", shown.text);
    assert!(site.received().is_empty());
}
