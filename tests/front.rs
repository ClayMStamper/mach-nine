//! The front end on Claude's worst days, with an understudy in its place: no
//! model, no pages, and nothing pressed or typed anywhere.
//!
//!     cargo test --release --test front -- --ignored --test-threads 1

mod common;
use common::*;
use serde_json::{Value, json};
use std::process::Stdio;
use std::time::{Duration, Instant};

fn finish(status: &str, say: &str) -> Value {
    json!({"act": [{"do": "finish", "status": status, "text": say, "say": say}]})
}

/// Every process that the logs of this case know of.
fn processes(stage: &Stage, role: &str) -> Vec<u32> {
    let files = std::fs::read_dir(&stage.case.folder).unwrap().flatten();
    let names = files.map(|f| f.file_name().to_string_lossy().to_string());
    let of = |name: String| {
        let mut parts = name.strip_suffix(&format!("-{role}.jsonl"))?.split('-');
        parts.nth(1)?.parse().ok()
    };
    names.filter_map(of).collect()
}

fn is_running(id: u32) -> bool {
    let list = std::process::Command::new("tasklist")
        .args(["/FI", &format!("PID eq {id}")])
        .output();
    String::from_utf8_lossy(&list.unwrap().stdout).contains("mach9")
}

#[test]
#[ignore = "takes the wheel"]
fn noise_between_the_lines_is_not_the_end_of_them() {
    let stage = Stage::new(
        json!([{"do": [{"raw": "Warning: something"}, {"raw": ""}, {"raw": "{\"half\": "},
        {"bytes": [255, 254, 0, 200]}, {"raw": "[1, 2]"}, {"raw": "null"}, {"raw": "{\"type\": 7}"},
        {"raw": "{\"type\": \"assistant\"}"}, {"big": 3_000_000}, finish("done", "All good.")]}]),
    );
    let shown = stage.play(&["go"], &[]);
    assert!(
        shown.code == 0 && shown.text.contains("All good."),
        "{}: {:.300}",
        shown.code,
        shown.text
    );
}

#[test]
#[ignore = "takes the wheel"]
fn a_claude_that_dies_costs_one_item_and_not_the_list() {
    let stage = Stage::new(json!([{"when": "bad", "do": [{"say": "hm"}, {"die": 9}]},
        {"when": "pressed", "do": [{"touch": "pressed"}, {"die": 9}]},
        {"do": [finish("ask", "needs you")]}]));
    let list = stage.list("# a comment\none\nbad\n\none\npressed\ntwo\n");
    let shown = stage.play(&["--each", &list, "do {}"], &[]);
    let ended: Vec<(String, String)> = stage
        .ledger()
        .into_iter()
        .filter(|(s, _)| s != "started")
        .collect();
    let want = [
        ("ask", "one"),
        ("failed", "bad"),
        ("uncertain", "pressed"),
        ("ask", "two"),
    ];
    assert_eq!(
        ended,
        want.map(|(a, b)| (a.to_string(), b.to_string())),
        "{}",
        shown.text
    );
    assert_eq!(shown.code, 1);
    // What may have gone through is not tried again. The rest is.
    let shown = stage.play(&["--each", &list, "do {}"], &[]);
    assert!(
        shown.text.contains("? pressed") && shown.text.contains("3 to do"),
        "{}",
        shown.text
    );
    assert_eq!(
        stage
            .ledger()
            .iter()
            .filter(|(s, i)| s == "started" && i == "pressed")
            .count(),
        1
    );
}

#[test]
#[ignore = "takes the wheel"]
fn three_failures_in_a_row_end_a_list() {
    let stage = Stage::new(json!([{"do": [{"error": "You have reached your limit"}]}]));
    let list = stage.list("a\nb\nc\nd\ne\n");
    let shown = stage.play(&["--each", &list, "do {}"], &[]);
    assert_eq!(
        stage.ledger().iter().filter(|(s, _)| s == "failed").count(),
        3,
        "{}",
        shown.text
    );
    assert!(
        shown.text.contains("reached your limit") && shown.code == 1,
        "{}",
        shown.text
    );
}

#[test]
#[ignore = "takes the wheel"]
fn a_silent_claude_is_given_up_but_a_long_wait_is_not() {
    let mut stage = Stage::new(json!([{"when": "silent", "do": ["hang"]},
        {"do": [{"act": [{"do": "wait", "text": "words that never come", "ms": 4000}]}, finish("ask", "waited")]}]));
    stage.env.push(("MACH9_SILENCE_MS".into(), "1500".into()));
    let list = stage.list("silent\npatient\n");
    let shown = stage.play(&["--each", &list, "do {}"], &[]);
    let ended: Vec<String> = stage
        .ledger()
        .into_iter()
        .map(|(s, _)| s)
        .filter(|s| s != "started")
        .collect();
    assert_eq!(ended, ["failed", "ask"], "{}", shown.text);
    assert!(shown.took < Duration::from_secs(15), "{:?}", shown.took);
}

#[test]
#[ignore = "takes the wheel"]
fn no_claude_or_one_without_hands_is_said_plainly() {
    let mut stage = Stage::new(json!([{"do": ["no_tools"]}]));
    let shown = stage.play(&["go"], &[]);
    assert!(
        shown.code == 1 && shown.text.contains("without the desktop tools"),
        "{}",
        shown.text
    );
    stage
        .env
        .push(("MACH9_CLAUDE".into(), "no-such-program".into()));
    let shown = stage.play(&["go"], &[]);
    assert!(
        shown.code == 1 && shown.text.contains("Could not start the Claude CLI"),
        "{}",
        shown.text
    );
    let shown = stage.play(&["--nonsense"], &[]);
    assert!(
        shown.code == 2 && shown.text.contains("unknown option"),
        "{}",
        shown.text
    );
}

#[test]
#[ignore = "takes the wheel"]
fn another_claude_takes_over_from_one_that_died() {
    let stage = Stage::new(
        json!([{"when": "first", "do": [finish("done", "First is done.")]},
        {"when": "second", "do": [{"die": 1}]}, {"when": "third", "do": [finish("done", "Third is done.")]}]),
    );
    let shown = stage.play(
        &[],
        &[
            (300, "first"),
            (2500, "second"),
            (3000, "third"),
            (3000, "exit"),
        ],
    );
    for part in ["First is done.", "Starting another", "Third is done."] {
        assert!(shown.text.contains(part), "no {part:?} in {}", shown.text);
    }
    assert_eq!(shown.code, 0);
}

#[test]
#[ignore = "takes the wheel"]
fn nothing_outlives_the_front_end() {
    let stage =
        Stage::new(json!([{"do": [{"act": [{"do": "wait", "text": "never", "ms": 60000}]}]}]));
    let mut child = stage.command(&["go"]).stdin(Stdio::null()).spawn().unwrap();
    let start = Instant::now();
    // In the middle of a step.
    while !stage.case.story().contains("┌ step wait") {
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{}",
            stage.case.story()
        );
        std::thread::sleep(Duration::from_millis(100));
    }
    let state = std::env::temp_dir().join(format!("mach9-{}-0", child.id()));
    assert!(state.exists());
    child.kill().unwrap();
    child.wait().unwrap();
    std::thread::sleep(Duration::from_millis(700));
    let hands = processes(&stage, "mcp");
    assert!(
        hands.len() == 1 && !hands.iter().any(|id| is_running(*id)),
        "{hands:?}"
    );
    let story = stage.case.story();
    assert!(
        story.contains("UNFINISHED") && story.contains("orphaned"),
        "{story}"
    );
    // And the next run tidies up after it.
    let stage = Stage::new(json!([{"do": [finish("done", "Fine.")]}]));
    assert_eq!(stage.play(&["go"], &[]).code, 0);
    assert!(!state.exists());
}

#[test]
#[ignore = "takes the wheel"]
fn a_list_saved_by_an_old_powershell_is_read() {
    let stage = Stage::new(
        json!([{"when": "Zoë", "do": [finish("ask", "found")]}, {"do": [{"error": "wrong item"}]}]),
    );
    let list = stage.list("");
    let wide: Vec<u8> = "\u{feff}Zoë\tone\r\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    std::fs::write(&list, wide).unwrap();
    let shown = stage.play(&["--each", &list, "do {}"], &[]);
    assert_eq!(
        stage.ledger().last().unwrap(),
        &("ask".to_string(), "Zoë one".to_string()),
        "{}",
        shown.text
    );
}

#[test]
#[ignore = "takes the wheel"]
fn the_usual_log_tells_what_happened_and_not_what_was_said() {
    let secret = "cobalt-otter-1842";
    let stage = Stage::new(
        json!([{"do": [{"say": secret}, {"act": [{"do": "wait", "text": secret, "ms": 50}]},
        {"see": {"find": secret}}, {"act": [{"do": "fill", "fields": {"99999": secret}}]}, finish("done", secret)]}]),
    );
    let mut command = stage.command(&[&format!("say {secret}")]);
    assert!(
        command
            .env_remove("MACH9_TRACE")
            .output()
            .unwrap()
            .status
            .success()
    );
    let mut all = String::new();
    for file in std::fs::read_dir(stage.home.join("log")).unwrap().flatten() {
        all += &std::fs::read_to_string(file.path()).unwrap();
    }
    assert!(!all.contains(secret), "{all}");
    for part in [
        "step wait",
        // The step itself is refused if a window out of reach is in front.
        "\"do\":\"fill\"",
        "call see",
        "round over",
        "\"error\"",
    ] {
        assert!(all.contains(part), "no {part:?} in {all}");
    }
}

/// Runs a list, and says something to it from elsewhere after a while.
fn directed(stage: &Stage, list: &str, after: u64, words: &str) -> (Shown, std::process::Output) {
    std::thread::scope(|scope| {
        let said = scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(after));
            stage.command(&["say", words]).output().unwrap()
        });
        let shown = stage.play(&["--each", list, "do {}"], &[]);
        (shown, said.join().unwrap())
    })
}

#[test]
#[ignore = "takes the wheel"]
fn a_list_takes_directions_without_starting_over() {
    // The first item has already planned its end when the words come.
    let stage = Stage::new(json!([
        {"when": "the blue one", "do": [finish("ask", "went by the new word")]},
        {"do": [{"act": [{"do": "wait", "text": "words that never come", "gone": false, "ms": 1},
            {"do": "finish", "status": "ask", "say": "too soon"}]},
            {"act": [{"do": "wait", "ms": 1}]}, {"wait": 6000}, finish("ask", "went by the old word")]}]));
    let list = stage.list("first\nsecond\nthird\n");
    let (shown, said) = directed(&stage, &list, 4000, "use the blue one");
    assert!(said.status.success(), "{said:?}\n{}", shown.text);
    assert!(shown.text.contains("+ use the blue one"), "{}", shown.text);
    let ends: Vec<_> = stage
        .ledger()
        .into_iter()
        .filter(|(s, _)| s != "started")
        .collect();
    assert_eq!(ends.len(), 3, "{}", shown.text);
    assert!(ends.iter().all(|(s, _)| s == "ask"), "{}", shown.text);
    // The first is asked again with the words, the rest are told from the start,
    // and the reason is kept.
    assert_eq!(
        shown.text.matches("ask: went by the new word").count(),
        3,
        "{}",
        shown.text
    );
    assert!(!shown.text.contains("ask: too soon"), "{}", shown.text);
}

#[test]
#[ignore = "takes the wheel"]
fn what_was_planned_before_the_last_word_is_held_back() {
    let stage = Stage::new(json!([{"do": [
        {"act": [{"do": "wait", "text": "words that never come", "gone": true, "ms": 30}]},
        {"act": [{"do": "wait", "ms": 1}]},
        {"wait": 6000},
        finish("ask", "before reading"),
        finish("ask", "after reading")]}]));
    let list = stage.list("only\n");
    let (shown, said) = directed(&stage, &list, 4000, "one more thing");
    assert!(said.status.success(), "{said:?}");
    assert!(shown.text.contains("held back"), "{}", shown.text);
    assert!(shown.text.contains("ask: after reading"), "{}", shown.text);
}

#[test]
#[ignore = "takes the wheel"]
fn a_list_can_be_told_to_stop_from_elsewhere() {
    let stage = Stage::new(json!([{"do": [{"wait": 20000}, finish("ask", "never")]}]));
    let list = stage.list("first\nsecond\n");
    let (shown, said) = directed(&stage, &list, 4000, "stop");
    assert!(said.status.success(), "{said:?}");
    let ledger = stage.ledger();
    assert!(
        ledger.iter().any(|(s, i)| s == "stopped" && i == "first"),
        "{}",
        shown.text
    );
    assert!(!ledger.iter().any(|(_, i)| i == "second"), "{ledger:?}");
    // With nobody there, it says so.
    let said = stage.command(&["say", "hello"]).output().unwrap();
    assert_eq!(said.status.code(), Some(1), "{said:?}");
}

fn minds(stage: &Stage) -> Vec<String> {
    let told = std::fs::read_to_string(stage.home.join("minds")).unwrap_or_default();
    told.lines().map(String::from).collect()
}

/// Done, with nothing on screen that has to prove it.
fn said(what: &str) -> Value {
    json!({"act": [{"do": "finish", "status": "done", "say": what}]})
}

/// A call that fails at once: there is no such step.
fn misfire() -> Value {
    json!({"act": [{"do": "no such step"}]})
}

#[test]
#[ignore = "takes the wheel"]
fn who_is_stuck_twice_makes_way_for_a_stronger_mind() {
    let stage = Stage::new(json!([
        {"when": "once", "do": [misfire(), said("First is done.")]},
        {"when": "twice", "do": [misfire(), misfire(), misfire(), said("Second is done.")]},
        {"do": [said("Third is done.")]},
    ]));
    let shown = stage.play(
        &["--profile", "thrifty"],
        &[
            (700, "once"),
            (3500, "twice"),
            (5000, "again"),
            (3000, "exit"),
        ],
    );
    let (small, big) = ("claude-haiku-5-5", "claude-sonnet-5-6");
    // One misfire is nothing. After two the other takes over, once, and for that task.
    assert_eq!(
        minds(&stage),
        [&format!("{small} low"), big, "low", small, "low"],
        "{}",
        shown.text
    );
    assert_eq!(
        shown.text.matches("takes over").count(),
        1,
        "{}",
        shown.text
    );
    let runs = std::fs::read_to_string(stage.home.join("runs.tsv")).unwrap();
    let last =
        |n: usize| -> Vec<&str> { runs.lines().nth(n).unwrap().split('\t').skip(7).collect() };
    assert_eq!(last(0)[..4], ["task", "done", "1", "0"]);
    assert_eq!(last(1)[..4], ["task", "done", "3", "1"]);
    assert_eq!(last(2)[..4], ["task", "done", "0", "0"]);
}

#[test]
#[ignore = "takes the wheel"]
fn what_failed_is_done_again_by_a_stronger_mind_but_never_what_was_sent() {
    let stage = Stage::new(json!([
        {"when": "bad", "do": [finish("failed", "could not")]},
        {"when": "pressed", "do": [{"touch": "pressed"}, finish("failed", "no word")]},
        {"do": [finish("ask", "needs you")]},
    ]));
    let list = stage.list("bad\npressed\ngood\n");
    let shown = stage.play(&["--profile", "thrifty", "--each", &list, "do {}"], &[]);
    let ledger = stage.ledger();
    let begun = |item: &str| {
        ledger
            .iter()
            .filter(|(s, i)| s == "started" && i == item)
            .count()
    };
    assert_eq!(
        (begun("bad"), begun("pressed"), begun("good")),
        (2, 1, 1),
        "{}",
        shown.text
    );
    assert_eq!(ledger.last().unwrap().0, "failed");
    assert_eq!(minds(&stage).last().unwrap(), "claude-sonnet-5-6 low");
    // It is reported once.
    assert!(shown.text.contains("1 failed\n  bad"), "{}", shown.text);
    // Without a stronger one there is no second try.
    let stage = Stage::new(json!([{"do": [finish("failed", "could not")]}]));
    let list = stage.list("bad\n");
    stage.play(&["--each", &list, "do {}"], &[]);
    assert_eq!(
        stage
            .ledger()
            .iter()
            .filter(|(s, _)| s == "started")
            .count(),
        1
    );
}

#[test]
#[ignore = "takes the wheel"]
fn a_long_conversation_is_not_carried_into_the_next_task() {
    let script = json!([
        // It is told in short what came before.
        {"when": "The answer was: The first.", "do": [said("The second, knowing the first.")]},
        {"when": "one", "do": [said("The first.")]},
        {"do": [said("The second, knowing nothing.")]},
    ]);
    for (long, says, sessions) in [
        ("50", "knowing the first", 2),
        ("5000", "knowing nothing", 1),
    ] {
        let mut stage = Stage::new(script.clone());
        stage.env.push(("MACH9_LONG".into(), long.into()));
        let shown = stage.play(&[], &[(700, "one"), (2500, "two"), (3500, "exit")]);
        assert!(shown.text.contains(says), "{long}: {}", shown.text);
        assert_eq!(minds(&stage).len(), sessions, "{long}");
    }
}

#[test]
#[ignore = "takes the wheel"]
fn a_task_for_many_is_handed_on_as_a_list() {
    let stage = Stage::new(json!([
        // It is told the old task as well, so this comes first.
        {"when": "3 ask: bird, fish, cat", "do": [said("I know how it went.")]},
        {"when": "do them all", "do": [
            {"act": [{"do": "list", "text": "no place for it", "items": ["a", "b"]}]},
            {"act": [{"do": "list", "text": "Do {} for Ada.", "items": ["bird", "fish", "cat"]}]}]},
        {"when": "Do fish for Ada.", "do": [finish("ask", "fish needs you")]},
        // An item cannot be made into a list again.
        {"when": "Do cat for Ada.", "do": [
            {"act": [{"do": "list", "text": "{}", "items": ["x", "y"]}]}, finish("ask", "cat needs you")]},
        {"when": "Do bird for Ada.", "do": [finish("ask", "bird needs you")]},
        {"do": [said("I know nothing.")]},
    ]));
    let shown = stage.play(
        &[],
        &[
            (700, "do them all"),
            (9000, "how did it go?"),
            (3000, "exit"),
        ],
    );
    for part in [
        "with {} in its place",
        "3 to do",
        "already: do it",
        "3 ask",
        "I know how it went.",
    ] {
        assert!(shown.text.contains(part), "no {part:?} in {}", shown.text);
    }
    assert_eq!(shown.code, 0);
}
