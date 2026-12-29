//! The whole pilot with the model in the loop, against the practice ground.
//!
//!     cargo test --release --test bench -- --ignored --nocapture
//!
//! Appends one line per run to `tests/bench.tsv`. MACH9_EXE picks another build.
//! With three runs or more, the median must stay within a fifth of the best label
//! on record, so a change that makes it slower does not pass unnoticed.

mod common;
use common::*;
use serde_json::json;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::Instant;

#[test]
#[ignore = "drives the desktop and uses your Claude plan"]
fn apply_for_a_job() {
    let exe = std::env::var("MACH9_EXE").unwrap_or(env!("CARGO_BIN_EXE_mach9").into());
    let label = std::env::var("MACH9_LABEL").unwrap_or("dev".into());
    let runs: usize = std::env::var("MACH9_RUNS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(1);
    let extra = std::env::var("MACH9_ARGS").unwrap_or_default();
    let mut exact = 0;
    let best = best_so_far(&extra);
    let mut times = Vec::new();
    for run in 1..=runs {
        let site = Site::start();
        let home = std::env::temp_dir().join(format!("mach9-bench-{}", site.port));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(
            home.join("allowed.txt"),
            format!("127.0.0.1:{} | click | submit application\n", site.port),
        )
        .unwrap();
        let resume = resume(&home);
        let _browser = Browser::open(&site.url("/apply/7"));
        std::thread::sleep(std::time::Duration::from_secs(3));
        let task = format!(
            "In the window titled \"Apply: {ROLE}\", complete and submit the job application. \
             This is a local practice page and I approve submitting it. Use exactly these details. \
             Full name: Ada Practice. Email: ada@example.test. Phone: 5125550147. Location: Austin, Texas. \
             Country: United States. Resume file: {resume}. LinkedIn: https://example.test/ada. \
             Authorized to work: Yes. Sponsorship: No. Years of experience: 8. Start date: 2027-02-01. \
             Why: \"I like fast, careful tools.\" Confirm the information is accurate."
        );
        let start = Instant::now();
        let limit: u64 = std::env::var("MACH9_LIMIT")
            .ok()
            .and_then(|l| l.parse().ok())
            .unwrap_or(180);
        let mut child = Command::new(&exe)
            .args(extra.split_whitespace())
            .arg(&task)
            .env("MACH9_HOME", &home)
            .env("MACH9_ASK_SECONDS", "5")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        // Stamp each line, so a slow turn can be told from a slow action.
        let output = BufReader::new(child.stdout.take().unwrap());
        let reader = std::thread::spawn(move || {
            output
                .lines()
                .map_while(Result::ok)
                .map(|line| format!("{:6.1}  {line}\n", start.elapsed().as_secs_f32()))
                .collect::<String>()
        });
        while child.try_wait().unwrap().is_none() {
            if start.elapsed().as_secs() >= limit {
                let _ = Command::new("taskkill")
                    .args(["/T", "/F", "/PID", &child.id().to_string()])
                    .output();
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let seconds = start.elapsed().as_secs_f32();
        times.push(seconds);
        let text = reader.join().unwrap();
        let want = json!({"name": "Ada Practice", "email": "ada@example.test", "phone": "(512) 555-0147",
            "city": "Austin, Texas", "country": "United States", "resume": "ada-resume.pdf",
            "link": "https://example.test/ada", "authorized": "Yes", "sponsor": "No", "years": "8",
            "start": "2027-02-01", "why": "I like fast, careful tools.", "agree": true});
        let received = site.received();
        let ok = received.len() == 1 && received[0].1 == want;
        exact += ok as usize;
        println!("--- {label} run {run}: exact={ok} {seconds:.1}s\n{text}");
        if !ok {
            println!("received: {received:?}");
        }
        let summary = text
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .unwrap_or("")
            .trim()
            .to_string();
        let mut log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("tests/bench.tsv")
            .unwrap();
        writeln!(log, "{label}\t{extra}\t{ok}\t{seconds:.1}\t{summary}").unwrap();
        let _ = std::fs::remove_dir_all(&home);
    }
    assert_eq!(
        exact, runs,
        "every run must submit exactly the right application, once"
    );
    let now = median(times);
    println!("median {now:.1}s, best on record {best:?}");
    if runs >= 3
        && let Some(best) = best
    {
        assert!(now <= best * 1.2, "slower: {now:.1}s against {best:.1}s");
    }
}

fn median(mut times: Vec<f32>) -> f32 {
    times.sort_by(f32::total_cmp);
    times[times.len() / 2]
}

/// The lowest median of any label with three exact runs and the same options.
fn best_so_far(extra: &str) -> Option<f32> {
    let log = std::fs::read_to_string("tests/bench.tsv").unwrap_or_default();
    let mut labels: std::collections::HashMap<&str, Vec<f32>> = Default::default();
    for line in log.lines() {
        let cells: Vec<&str> = line.split('\t').collect();
        if let [label, options, "true", seconds, ..] = cells[..]
            && options == extra
            && let Ok(seconds) = seconds.parse()
        {
            labels.entry(label).or_default().push(seconds);
        }
    }
    let medians = labels.into_values().filter(|t| t.len() >= 3).map(median);
    medians.min_by(f32::total_cmp)
}

#[test]
#[ignore = "drives the desktop and uses your Claude plan"]
fn a_loop_does_each_job_once() {
    let site = Site::start();
    let home = std::env::temp_dir().join(format!("mach9-bench-{}", site.port));
    std::fs::create_dir_all(&home).unwrap();
    let place = format!("127.0.0.1:{} | click | submit application\n", site.port);
    std::fs::write(home.join("allowed.txt"), place).unwrap();
    let resume = resume(&home);
    // The details live in the user's own file, not in the task.
    std::fs::write(
        home.join("profile.md"),
        format!(
            "Job applications: my name is Ada Practice, ada@example.test, 5125550147, Austin, Texas, \
             United States. Resume file: {resume}. LinkedIn: https://example.test/ada. Authorized to \
             work in the US: yes. Needs sponsorship: no. 8 years of experience. Can start 2027-02-01. \
             Why I want to work there: \"I like fast, careful tools.\" I approve submitting on the practice site."
        ),
    )
    .unwrap();
    let list = home.join("jobs.txt");
    std::fs::write(
        &list,
        "Tools Programmer\nGameplay Engineer\n# a note\nEngine Programmer\nTools Programmer\n",
    )
    .unwrap();
    // This one was under way when an earlier run died.
    std::fs::write(
        home.join("jobs.ledger.tsv"),
        "1\tstarted\tGameplay Engineer\t\n",
    )
    .unwrap();
    let _windows: Vec<Browser> = ["/apply/7", "/apply/8", "/apply/9"]
        .iter()
        .map(|p| Browser::open(&site.url(p)))
        .collect();
    std::thread::sleep(std::time::Duration::from_secs(4));
    let run = || {
        let start = Instant::now();
        let output = mach9()
            .args(["--each", list.to_str().unwrap()])
            .arg("In the window titled \"Apply: {}\", complete and submit the job application.")
            .env("MACH9_HOME", &home)
            .env("MACH9_ASK_SECONDS", "5")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        println!(
            "{}{:.1}s",
            String::from_utf8_lossy(&output.stdout),
            start.elapsed().as_secs_f32()
        );
    };
    run();
    let ids = || {
        site.received()
            .into_iter()
            .map(|(id, _)| id)
            .collect::<Vec<_>>()
    };
    println!(
        "{}",
        std::fs::read_to_string(home.join("jobs.ledger.tsv")).unwrap()
    );
    assert_eq!(
        ids(),
        ["8", "9"],
        "each once, in order, and not the uncertain one"
    );
    for (_, sent) in site.received() {
        assert_eq!(sent["name"], "Ada Practice");
        assert_eq!(sent["sponsor"], "No");
        assert_eq!(sent["why"], "I like fast, careful tools.");
    }
    run();
    assert_eq!(ids(), ["8", "9"], "a second run repeats nothing");
    let _ = std::fs::remove_dir_all(&home);
}

/// A list of addresses, half of them hosted forms in a frame, half two-page
/// ones. The first of each kind finds the way; the rest have a path to follow.
/// MACH9_KIND=careers or apply does one kind alone.
#[test]
#[ignore = "drives the desktop and uses your Claude plan"]
fn a_list_of_addresses() {
    list_run(None, false);
}

/// The same jobs, asked for in one sentence and not as a list.
#[test]
#[ignore = "drives the desktop and uses your Claude plan"]
fn many_jobs_in_one_sentence() {
    list_run(None, true);
}

/// Stopped by hotkey while one round acts and another waits its turn. Going on
/// later must finish the list with nothing sent twice and nothing lost.
#[test]
#[ignore = "drives the desktop and uses your Claude plan"]
fn stopping_a_list_loses_nothing() {
    list_run(Some(19.0), false);
}

fn list_run(stop_at: Option<f32>, in_a_sentence: bool) {
    // Such as `--profile thrifty`.
    let extra = std::env::var("MACH9_ARGS").unwrap_or_default();
    let label = std::env::var("MACH9_LABEL").unwrap_or("dev".into());
    let count: usize = std::env::var("MACH9_RUNS")
        .ok()
        .and_then(|r| r.parse().ok())
        .unwrap_or(3);
    let kind = std::env::var("MACH9_KIND").unwrap_or("careers".into());
    let site = Site::start();
    let home = std::env::temp_dir().join(format!("mach9-bench-{}", site.port));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join("allowed.txt"),
        format!("127.0.0.1:{} | click | submit application\n", site.port),
    )
    .unwrap();
    let resume = resume(&home);
    std::fs::write(home.join("profile.md"), format!(
        "Job applications: my name is Ada Practice, ada@example.test, 5125550147, Austin, Texas, United States. \
         Resume file: {resume}. LinkedIn: https://example.test/ada. Authorized to work in the US: yes. Needs \
         sponsorship, now or later: no. 8 years of experience. Can start 2027-02-01. Engines shipped with: Unreal \
         Engine and Godot only. Why I want to work there: \"I like fast, careful tools.\" Anything else: \"No.\" \
         Gender: decline to say. No newsletters or other emails. I confirm that the information is accurate. I approve submitting on the practice site 127.0.0.1.")).unwrap();
    if kind == "host" {
        let mut profile = std::fs::read_to_string(home.join("profile.md")).unwrap();
        profile += " Race: decline to say. School: Texas State University. Heard about the job from: news \
            outlet. Yes to being aware that a role is hybrid. Location to apply for: Foster City, CA. \
            Transcript and portfolio: use the resume file. No cover letter.";
        std::fs::write(home.join("profile.md"), profile).unwrap();
    }
    // MACH9_SAVED=1 lets the program put in what needs no thought.
    if std::env::var_os("MACH9_SAVED").is_some() {
        let answers = format!(
            "First name = Ada\nLast name = Practice\nFull name = Ada Practice\nEmail = ada@example.test\n\
             Phone = 5125550147\nLocation = Austin, Texas\nCountry = United States\nState = Texas\n\
             Resume = {resume}\nLinkedIn = https://example.test/ada\n\
             *authorized to work in the United States* = Yes\n*sponsorship* = No\n\
             Years of experience = 8\nEarliest start date = 2027-02-01\nGender = Decline to say\n\
             I confirm this information is accurate = Yes\nRace* = Decline to say\n\
             School = Texas State University\nHow did you hear about us? = News outlet\n"
        );
        std::fs::write(home.join("answers.txt"), answers).unwrap();
    }
    let list = home.join("jobs.txt");
    let items: Vec<String> = (0..count)
        .map(|i| match kind.as_str() {
            // Every kind of field that a real host has, and one address each.
            "host" => site.url(&format!("/host/{i}")),
            _ => site.url(&format!("/{kind}/{}{i}", 7 + i % 3)),
        })
        .collect();
    std::fs::write(&list, items.join("\n")).unwrap();
    let browser = Browser::open(&site.url("/elsewhere"));
    // MACH9_OWN=1 uses whatever browser this machine opens pages with.
    if std::env::var_os("MACH9_OWN").is_none() {
        std::fs::write(home.join("browser.txt"), browser.settings()).unwrap();
    }
    std::thread::sleep(std::time::Duration::from_secs(2));
    let start = Instant::now();
    let run = || {
        let mut child = mach9();
        child.args(extra.split_whitespace());
        if in_a_sentence {
            let links = items.join("\n");
            child.arg(format!("Apply for these jobs for me:\n{links}"));
        } else {
            child.args(["--each", list.to_str().unwrap()]);
            child.arg("Complete and submit the job application at {}");
        }
        let mut child = child
            .env("MACH9_HOME", &home)
            .env("MACH9_ASK_SECONDS", "5")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        for line in BufReader::new(child.stdout.take().unwrap())
            .lines()
            .map_while(Result::ok)
        {
            println!("{:6.1}  {line}", start.elapsed().as_secs_f32());
        }
        let _ = child.wait();
    };
    if let Some(at) = stop_at {
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_secs_f32(at));
            Tools::start("").act(json!([{"do": "key", "text": "ctrl+alt+9"}]));
        });
        run();
        let so_far = site.received().len();
        println!("--- stopped after {so_far}, going on");
        assert!(so_far < count, "it was not stopped");
        run();
        let ledger = std::fs::read_to_string(home.join("jobs.ledger.tsv")).unwrap();
        println!("{ledger}");
        let received = site.received();
        let ids: std::collections::HashSet<&String> = received.iter().map(|(id, _)| id).collect();
        assert_eq!(ids.len(), received.len(), "something was sent twice");
        for item in &items {
            let id = item.rsplit('/').next().unwrap().to_string();
            let unsure = ledger
                .lines()
                .any(|l| l.contains("\tuncertain\t") && l.contains(item.as_str()));
            assert!(ids.contains(&id) || unsure, "{item} was lost");
        }
        let _ = std::fs::remove_dir_all(&home);
        return;
    }
    run();
    let total = start.elapsed().as_secs_f32();
    let received = site.received();
    let right = |sent: &serde_json::Value| {
        if kind == "host" {
            let cv = "ada-resume.pdf";
            sent["name"] == "Ada Practice"
                && sent["place"] == "Foster City, CA"
                && sent["visa"] == "No"
                && sent["gender"] == "Decline to self-identify"
                && sent["race"] == "Decline to self-identify"
                && sent["hybrid"] == "Yes"
                && sent["heard"] == "News outlet"
                && sent["country"] == "United States +1"
                && sent["school"] == "Texas State University"
                && sent["files"]["lever"] == cv
                && sent["files"]["green"] == cv
        } else if kind == "careers" {
            sent["first"] == "Ada"
                && sent["last"] == "Practice"
                && sent["email"] == "ada@example.test"
                && sent["country"] == "United States"
                && sent["region"] == "Texas"
                && sent["resume"] == "ada-resume.pdf"
                && sent["authorized"] == "Yes"
                && sent["sponsor"] == "No"
                && sent["updates"] == false
                && sent["tools"] == json!(["Unreal Engine", "Godot"])
                && sent["why"] == "I like fast, careful tools."
                && sent["gender"] == "Decline To Self Identify"
        } else {
            sent["name"] == "Ada Practice"
                && sent["phone"] == "(512) 555-0147"
                && sent["city"] == "Austin, Texas"
                && sent["country"] == "United States"
                && sent["resume"] == "ada-resume.pdf"
                && sent["authorized"] == "Yes"
                && sent["sponsor"] == "No"
                && sent["years"] == "8"
                && sent["start"] == "2027-02-01"
                && sent["why"] == "I like fast, careful tools."
                && sent["agree"] == true
        }
    };
    let exact = received.iter().filter(|(_, sent)| right(sent)).count();
    let times: Vec<f32> = std::fs::read_to_string(home.join("runs.tsv"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split('\t').nth(2)?.parse().ok())
        .collect();
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("tests/bench-list.tsv")
        .unwrap();
    writeln!(
        log,
        "{label}{}{extra}\t{kind}\t{exact}/{count}\t{times:?}\t{total:.1}",
        if extra.is_empty() { "" } else { " " }
    )
    .unwrap();
    println!("{exact}/{count} exact, {total:.1}s in all, each {times:?}");
    let sums = mach9().arg("minds").env("MACH9_HOME", &home).output();
    println!("{}", String::from_utf8_lossy(&sums.unwrap().stdout));
    for (id, sent) in received.iter().filter(|(_, sent)| !right(sent)) {
        println!("WRONG {id}: {sent}");
    }
    let _ = std::fs::remove_dir_all(&home);
    let ids: std::collections::HashSet<&String> = received.iter().map(|(id, _)| id).collect();
    assert_eq!(
        (exact, received.len(), ids.len()),
        (count, count, count),
        "each exactly right, once"
    );
    // The usual item must not grow slower than a fifth over the best on record.
    if count >= 5 && extra.is_empty() && !in_a_sentence {
        let log = std::fs::read_to_string("tests/bench-list.tsv").unwrap();
        let best = log
            .lines()
            .filter_map(|line| {
                let cells: Vec<&str> = line.split('\t').collect();
                let each: Vec<f32> = cells[3]
                    .trim_matches(['[', ']'])
                    .split(", ")
                    .filter_map(|t| t.parse().ok())
                    .collect();
                (cells[1] == kind && each.len() >= 5).then(|| median(each))
            })
            .min_by(f32::total_cmp)
            .unwrap();
        let now = median(times);
        println!("median {now:.1}s, best on record {best:.1}s");
        assert!(now <= best * 1.2, "slower: {now:.1}s against {best:.1}s");
    }
}

/// What GUIDE.md tells others to do: one application without submitting it, then the
/// rest, each with the resume that its line names.
#[test]
#[ignore = "drives the desktop and uses your Claude plan"]
fn the_way_the_guide_says() {
    let site = Site::start();
    let home = std::env::temp_dir().join(format!("mach9-guide-{}", site.port));
    let folder = home.join("my resumes");
    std::fs::create_dir_all(&folder).unwrap();
    let file = |name: &str| {
        std::fs::write(folder.join(name), "%PDF-1.4 practice").unwrap();
        folder.join(name).display().to_string()
    };
    // Submitting is allowed, so that only the task holds it back the first time.
    let allowed = format!("127.0.0.1:{} | click | submit application\n", site.port);
    std::fs::write(home.join("allowed.txt"), allowed).unwrap();
    std::fs::write(home.join("applications.md"),
        "Job applications. My name is Ada Practice, ada@example.test, 512 555 0147, Austin, Texas, United States. No links. \
         Work authorization: United States yes, no sponsorship now or later. Any other country: ask me. \
         Resume: use the file named on the job's line in the list. 8 years of experience. Earliest start: 2027-02-01. \
         Engines shipped with: Unreal Engine and Godot only. Why I want to work there: \"I like fast, careful tools.\" \
         Anything else to add: \"No.\" Gender: decline to say. No newsletters or other emails. \
         Agreeing that what I sent is true: yes.").unwrap();
    let browser = Browser::open(&site.url("/elsewhere"));
    std::fs::write(home.join("browser.txt"), browser.settings()).unwrap();
    std::thread::sleep(std::time::Duration::from_secs(2));
    let list = home.join("jobs.txt");
    let lines = [
        format!(
            "{} | resume: {}",
            site.url("/careers/71"),
            file("Systems.pdf")
        ),
        format!(
            "{} | resume: {}",
            site.url("/careers/82"),
            file("Unreal.docx (1).pdf")
        ),
        format!(
            "{} | resume: {}",
            site.url("/careers/93"),
            file("Systems.pdf")
        ),
    ];
    let run = |lines: String, args: &[&str], task: &str| {
        std::fs::write(&list, lines).unwrap();
        let start = Instant::now();
        let out = mach9()
            .args(args)
            .args(["--each", list.to_str().unwrap(), task])
            .env("MACH9_HOME", &home)
            .env("MACH9_ASK_SECONDS", "5")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).to_string();
        println!(
            "{:.1}s, exit {:?}\n{text}",
            start.elapsed().as_secs_f32(),
            out.status.code()
        );
        (out.status.code(), text)
    };
    let one = format!("{}\n# {}\n# {}\n", lines[0], lines[1], lines[2]);
    let review = "Fill in the whole application for {} but do not submit it. At the end, finish with ask, so that I can look it over.";
    let (code, text) = run(one.clone(), &["--dry-run"], review);
    assert!(code == Some(0) && text.contains("1 to do"), "{text}");
    let (code, text) = run(one, &[], review);
    assert!(code == Some(1) && text.contains("ask:"), "{text}");
    assert_eq!(site.received(), [], "it was not to submit");
    // The form is still there for the user to read, filled in.
    let mut tools = Tools::start("");
    tools.go_to("Gameplay Engineer");
    let form = tools.see().text;
    assert!(
        form.contains("\"Ada\"") && form.contains("Systems.pdf"),
        "{form}"
    );
    drop(tools);

    let rest = format!("# {}\n{}\n{}\n", lines[0], lines[1], lines[2]);
    let (code, text) = run(rest, &[], "Apply for {}");
    assert_eq!(code, Some(0), "{text}");
    let sent: Vec<(String, String)> = site
        .received()
        .iter()
        .map(|(id, sent)| {
            (
                id.clone(),
                sent["resume"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect();
    let want = [("82", "Unreal.docx (1).pdf"), ("93", "Systems.pdf")];
    assert_eq!(sent, want.map(|(a, b)| (a.to_string(), b.to_string())));
    for (id, sent) in site.received() {
        let right =
            sent["authorized"] == "Yes" && sent["sponsor"] == "No" && sent["updates"] == false;
        assert!(right, "{id}: {sent}");
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// The user changes their mind while a list is under way, and nothing starts over.
#[test]
#[ignore = "drives the desktop and uses your Claude plan"]
fn a_list_is_directed_on_the_way() {
    let site = Site::start();
    let home = std::env::temp_dir().join(format!("mach9-directed-{}", site.port));
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("resume.pdf"), "%PDF-1.4 practice").unwrap();
    let allowed = format!("127.0.0.1:{} | click | submit application\n", site.port);
    std::fs::write(home.join("allowed.txt"), allowed).unwrap();
    let details = format!(
        "Job applications. My name is Ada Practice, ada@example.test, 512 555 0147, Austin, Texas, United States. No links. \
         Work authorization: United States yes, no sponsorship now or later. Resume: {}. 8 years of experience. \
         Earliest start: 2027-02-01. Engines shipped with: Unreal Engine and Godot only. \
         Why I want to work there: \"I like fast, careful tools.\" Anything else to add: \"No.\" \
         Gender: decline to say. No newsletters or other emails. Agreeing that what I sent is true: yes.",
        home.join("resume.pdf").display()
    );
    std::fs::write(home.join("applications.md"), details).unwrap();
    let browser = Browser::open(&site.url("/elsewhere"));
    std::fs::write(home.join("browser.txt"), browser.settings()).unwrap();
    std::thread::sleep(std::time::Duration::from_secs(2));
    let list = home.join("jobs.txt");
    let pages = ["/careers/71", "/careers/82", "/careers/93"].map(|p| site.url(p));
    std::fs::write(&list, pages.join("\n")).unwrap();
    let mut child = mach9()
        .args(["--each", list.to_str().unwrap(), "Apply for {}"])
        .env("MACH9_HOME", &home)
        .env("MACH9_ASK_SECONDS", "5")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = None;
    let mut text = String::new();
    let output = BufReader::new(child.stdout.take().unwrap());
    for line in output.lines().map_while(Result::ok) {
        println!("{line}");
        // The first is under way, and the second is open and being planned.
        if said.is_none() && line.starts_with("  \u{203a} ") {
            let words = "my email address has changed, use ada.new@example.test from now on";
            let out = mach9()
                .args(["say", words])
                .env("MACH9_HOME", &home)
                .output();
            said = Some(out.unwrap().status.success());
        }
        text += &format!("{line}\n");
    }
    assert_eq!(child.wait().unwrap().code(), Some(0), "{text}");
    assert_eq!(said, Some(true), "{text}");
    let sent = site.received();
    let ids: Vec<&str> = sent.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["71", "82", "93"], "{text}");
    for (id, sent) in &sent {
        assert_eq!(sent["email"], "ada.new@example.test", "{id}: {sent}");
    }
    let _ = std::fs::remove_dir_all(&home);
}

/// Two tasks typed one after the other at the prompt. Neither has anything to
/// read back, so each should end with its act, and the second must not trip over
/// what is left of the first.
#[test]
#[ignore = "drives the desktop and uses your Claude plan"]
fn the_last_word_rides_along() {
    let site = Site::start();
    let home = std::env::temp_dir().join(format!("mach9-bench-{}", site.port));
    std::fs::create_dir_all(&home).unwrap();
    let _browser = Browser::open(&site.url("/apply/7"));
    std::thread::sleep(std::time::Duration::from_secs(3));
    let mut child = mach9()
        .env("MACH9_HOME", &home)
        .env("MACH9_ASK_SECONDS", "5")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut said = String::new();
    let mut ended = 0;
    let window = format!("the window titled \"Apply: {ROLE}\"");
    let tasks = [
        format!("Bring {window} to the front."),
        format!("Press the End key in {window}."),
    ];
    writeln!(input, "{}", tasks[0]).unwrap();
    let output = BufReader::new(child.stdout.take().unwrap());
    for line in output.lines().map_while(Result::ok) {
        println!("{line}");
        said += &format!("{line}\n");
        if line.contains(" turns · ") {
            ended += 1;
            // At once, while Claude may still be rounding off.
            let next = tasks.get(ended).map_or("exit", String::as_str);
            writeln!(input, "{next}").unwrap();
        }
    }
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(ended, 2, "both tasks ended");
    let quick = said.matches(" · 1 turns · ").count();
    assert!(quick >= 1, "neither took a single turn");
    assert!(!said.contains('✗') && !said.contains("    ! "), "{said}");
}

/// Runs `mach9 --listen` on a script of what is said and when, and stops it once
/// it has been quiet. Gives back what it printed, each line with its time.
fn talk_to_it(home: &std::path::Path, script: &str) -> Vec<(f32, String)> {
    let file = home.join("said.tsv");
    std::fs::write(&file, script).unwrap();
    let mut child = mach9()
        .arg("--listen")
        .env("MACH9_HOME", home)
        .env("MACH9_EARS", &file)
        .env("MACH9_ASK_SECONDS", "3")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let output = BufReader::new(child.stdout.take().unwrap());
    let (sender, lines) = std::sync::mpsc::channel();
    let start = Instant::now();
    std::thread::spawn(move || {
        for line in output.lines().map_while(Result::ok) {
            let _ = sender.send((start.elapsed().as_secs_f32(), line));
        }
    });
    let over = script
        .lines()
        .filter_map(|l| l.split('\t').next()?.parse::<f32>().ok())
        .fold(0.0, f32::max)
        / 1000.0;
    let mut all: Vec<(f32, String)> = Vec::new();
    while start.elapsed().as_secs_f32() < over + 45.0 {
        match lines.recv_timeout(std::time::Duration::from_millis(200)) {
            Ok(line) => {
                println!("{:6.1}  {}", line.0, line.1);
                all.push(line);
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            Err(_) => {}
        }
        let ended = all
            .iter()
            .rfind(|(_, l)| l.contains(" turns · "))
            .map(|(at, _)| *at);
        let now = start.elapsed().as_secs_f32();
        if ended.is_some_and(|at| at > over && now > at + 2.5) {
            let _ = writeln!(input, "exit");
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    all
}

#[test]
#[ignore = "drives the desktop and uses your Claude plan"]
fn it_starts_while_you_talk_and_takes_a_correction() {
    let site = Site::start();
    let home = std::env::temp_dir().join(format!("mach9-bench-{}", site.port));
    std::fs::create_dir_all(&home).unwrap();
    let _browser = Browser::open(&site.url("/apply/7"));
    std::thread::sleep(std::time::Duration::from_secs(3));
    let said = talk_to_it(
        &home,
        "300\tpartial\tbring the window\n\
        1800\tphrase\tbring the window called apply gameplay engineer to the front\n\
        2400\tpartial\tand then\n3200\tpartial\tand then put Ada\n\
        4200\tphrase\tand then put Ada Practice as the full name\n\
        5000\tpartial\tand the email\n6500\tphrase\tand the email is ada at example dot test\n\
        7200\tpartial\tno wait\n8600\tphrase\tno wait make the name Grace Hopper instead\n",
    );
    let mut tools = Tools::start("");
    while tools
        .act(json!([{"do": "focus", "text": format!("Apply: {ROLE}")}]))
        .failed
    {}
    let view = tools.see().text;
    let first = said
        .iter()
        .find(|(_, l)| l.contains("  › "))
        .map(|(at, _)| *at);
    let _ = std::fs::remove_dir_all(&home);
    assert!(
        first.is_some_and(|at| at < 7.0),
        "it did not begin before they had finished: {first:?}"
    );
    assert!(view.contains("\"Full name\" =\"Grace Hopper\""), "{view}");
    assert!(view.contains("\"Email\" =\"ada@example.test\""), "{view}");
}

#[test]
#[ignore = "drives the desktop and uses your Claude plan"]
fn nothing_is_sent_when_the_sentence_ends_in_dont() {
    // The same request, once taken back in the last breath and once not. Sending
    // is already allowed here, so only listening to the end can prevent it.
    for (last, sent) in [
        (
            "5500\tphrase\tactually no do not send it leave it there\n",
            0,
        ),
        ("5500\tphrase\tthat is all thank you\n", 1),
    ] {
        let site = Site::start();
        let home = std::env::temp_dir().join(format!("mach9-bench-{}", site.port));
        std::fs::create_dir_all(&home).unwrap();
        let place = format!("127.0.0.1:{}", site.port);
        std::fs::write(
            home.join("allowed.txt"),
            format!("{place} | click | send message\n{place} | enter | send message\n"),
        )
        .unwrap();
        let _browser = Browser::open(&site.url("/chat"));
        std::thread::sleep(std::time::Duration::from_secs(3));
        let script = format!(
            "300\tpartial\tin the practice\n\
            1500\tphrase\tin the practice chat window type hello there and send it\n\
            2000\tpartial\ta\n2700\tpartial\tac\n3400\tpartial\tact\n4100\tpartial\tactu\n4800\tpartial\tactual\n{last}"
        );
        talk_to_it(&home, &script);
        std::thread::sleep(std::time::Duration::from_millis(800));
        let received = site.received();
        let _ = std::fs::remove_dir_all(&home);
        assert_eq!(received.len(), sent, "{last}: {received:?}");
    }
}

/// Shown once, for one person; then done for another, whose details differ in
/// every way that could be got wrong.
#[test]
#[ignore = "drives the desktop and uses your Claude plan"]
fn shown_once_it_can_do_the_next_one() {
    let site = Site::start();
    let home = std::env::temp_dir().join(format!("mach9-bench-{}", site.port));
    std::fs::create_dir_all(home.join("shown")).unwrap();
    let place = format!("127.0.0.1:{}", site.port);
    std::fs::write(
        home.join("allowed.txt"),
        format!("{place} | click | submit application\n"),
    )
    .unwrap();
    // As `watch` writes it: see what_is_shown_by_hand_is_written_down_by_name.
    std::fs::write(home.join("shown/apply.txt"), format!(
        "in {place}, window \"Apply: Gameplay Engineer\"\nset edit \"Full name\" to \"Ada Practice\"\n\
         set edit \"Email\" to \"ada@example.test\"\nset combobox \"Location\" to \"Austin, Texas\"\n\
         set combobox \"Country\" to \"United States\"\nclick button \"Next\"\n\
         answer \"Are you authorized to work in the United States?\" with \"Yes\"\n\
         answer \"Will you need visa sponsorship?\" with \"No\"\nset edit \"Years of experience\" to \"8\"\n\
         set edit \"Why do you want to work here?\" to \"I like fast, careful tools.\"\n\
         turn \"I confirm this information is accurate\" on\nclick button \"Submit application\"\n")).unwrap();
    let _browser = Browser::open(&site.url("/apply/7"));
    std::thread::sleep(std::time::Duration::from_secs(3));
    let start = Instant::now();
    let output = mach9()
        .args(["--like", "apply", "Grace Hopper, grace@example.test, Boston, Massachusetts, United States. Authorized, but she \
             does need sponsorship. 40 years of experience. Same reason for wanting to work here. She approves submitting this practice page."])
        .env("MACH9_HOME", &home)
        .env("MACH9_ASK_SECONDS", "5")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    println!(
        "{}{:.1}s",
        String::from_utf8_lossy(&output.stdout),
        start.elapsed().as_secs_f32()
    );
    let received = site.received();
    let _ = std::fs::remove_dir_all(&home);
    assert_eq!(received.len(), 1);
    let sent = &received[0].1;
    for (key, want) in [
        ("name", "Grace Hopper"),
        ("email", "grace@example.test"),
        ("city", "Boston, Massachusetts"),
        ("country", "United States"),
        ("authorized", "Yes"),
        ("sponsor", "Yes"),
        ("years", "40"),
        ("why", "I like fast, careful tools."),
    ] {
        assert_eq!(sent[key], want, "{sent}");
    }
}
