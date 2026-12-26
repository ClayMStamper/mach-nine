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
        let output = Command::new(env!("CARGO_BIN_EXE_mach9"))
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
