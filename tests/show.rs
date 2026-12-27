//! What the user sees of the work, and how fast it goes.
//!
//!     cargo test --profile quick --test show -- --ignored --test-threads 1

mod common;
use common::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::BOOL;

fn form(query: &str) -> (Site, Browser, Tools) {
    let site = Site::start();
    let allowed = format!("127.0.0.1:{} | click | submit application\n", site.port);
    let mut tools = Tools::start(&allowed);
    let browser = Browser::open(&site.url(&format!("/careers/7{query}")));
    tools.go_to("Join us");
    let ready = tools.act(json!([{"do": "wait", "text": "First Name"}]));
    assert!(!ready.failed, "{}", ready.text);
    (site, browser, tools)
}

fn answers(tools: &mut Tools) -> Value {
    let view = tools.see().text;
    let id = |label: &str| id_of(&view, label);
    json!({
        id("\"First Name"): "Ada", id("\"Last Name"): "Practice", id("\"Email"): "ada@example.test",
        id("button \"Attach"): resume(&tools.home), id("\"Country\""): "United States",
        id("group \"Which engines"): ["Unreal Engine", "Godot"],
        id("\"Why this team"): "I like fast, careful tools.",
        id("\"Anything else"): "First line\nSecond line",
        id("\"Gender\""): "Decline To Self Identify", id("checkbox \"Email me"): false})
}

fn pace(tools: &Tools, percent: &str) {
    std::fs::write(tools.home.join("pace.now"), percent).unwrap();
}

/// The windows of the show that are up: where, and whether pictures leave them out.
fn on_stage(tools: &Tools) -> Vec<(HWND, RECT, u32)> {
    stage_of(tools.process().unwrap())
}

fn stage_of(process: u32) -> Vec<(HWND, RECT, u32)> {
    unsafe extern "system" fn each(window: HWND, list: LPARAM) -> BOOL {
        unsafe {
            let (process, list) = &mut *(list.0 as *mut (u32, Vec<(HWND, RECT, u32)>));
            let (mut owner, mut name) = (0, [0u16; 40]);
            GetWindowThreadProcessId(window, Some(&mut owner));
            let long = GetClassNameW(window, &mut name) as usize;
            let ours =
                owner == *process && String::from_utf16_lossy(&name[..long]) == "MachNineShow";
            if ours && IsWindowVisible(window).as_bool() {
                let (mut at, mut hidden) = (RECT::default(), 0);
                let _ = GetWindowRect(window, &mut at);
                let _ = GetWindowDisplayAffinity(window, &mut hidden);
                list.push((window, at, hidden));
            }
        }
        BOOL(1)
    }
    let mut found = (process, Vec::new());
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut found as isize)) };
    found.1
}

#[test]
#[ignore = "drives the desktop"]
fn the_speed_is_what_was_asked_for() {
    let mut took = Vec::new();
    for percent in ["100", "50", "25"] {
        let (_site, _browser, mut tools) = form("");
        let fields = answers(&mut tools);
        pace(&tools, percent);
        let r = tools.act(json!([{"do": "fill", "fields": fields}]));
        assert!(!r.failed, "{percent}: {}", r.text);
        println!("{percent}%: {:?}", r.took);
        took.push(r.took.as_secs_f32());
        assert_eq!(tools.see().text.matches("Ada").count().min(1), 1);
    }
    assert!(
        took[1] > took[0] * 1.4 && took[1] < took[0] * 4.0,
        "{took:?}"
    );
    assert!(took[2] > took[1] * 1.5, "{took:?}");
}

/// At full speed it may cost nothing. One window across a field once cost half
/// as much again, and the certainty of what was under the pointer.
#[test]
#[ignore = "drives the desktop"]
fn at_full_speed_the_show_is_free() {
    let mut took = [Vec::new(), Vec::new()];
    for round in 0..6 {
        let with = round % 2;
        // The tests run one at a time, and only this one's tools see the setting.
        unsafe { std::env::set_var("MACH9_SHOW", with.to_string()) };
        let (_site, _browser, mut tools) = form("");
        unsafe { std::env::remove_var("MACH9_SHOW") };
        let fields = answers(&mut tools);
        let r = tools.act(json!([{"do": "fill", "fields": fields}]));
        assert!(!r.failed, "{}", r.text);
        assert_eq!(on_stage(&tools).is_empty(), with == 0);
        took[with].push(r.took.as_secs_f32());
    }
    let best = |t: &[f32]| t.iter().copied().fold(f32::MAX, f32::min);
    println!("without {:?}, with {:?}", took[0], took[1]);
    assert!(best(&took[1]) < best(&took[0]) * 1.15, "{took:?}");
}

/// Ten fields at a tenth of the speed, and then somebody has seen enough.
#[test]
#[ignore = "drives the desktop"]
fn the_speed_changes_in_the_middle_of_a_step() {
    let (_site, _browser, mut tools) = form("");
    let fields = answers(&mut tools);
    pace(&tools, "11");
    let file = tools.home.join("pace.now");
    let start = Instant::now();
    let faster = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(2500));
        std::fs::write(file, "100").unwrap();
    });
    let r = tools.act(json!([{"do": "fill", "fields": fields}]));
    faster.join().unwrap();
    println!("{:?}", start.elapsed());
    assert!(!r.failed, "{}", r.text);
    assert!(r.took > Duration::from_millis(2500), "{:?}", r.took);
    assert!(r.took < Duration::from_secs(9), "{:?}", r.took);
}

#[test]
#[ignore = "drives the desktop"]
fn stopping_does_not_wait_for_the_show() {
    let (_site, _browser, mut tools) = form("");
    let fields = answers(&mut tools);
    pace(&tools, "11");
    let turn = tools.home.join("turn");
    let stop = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        std::fs::remove_file(turn).unwrap();
        Instant::now()
    });
    let r = tools.act(
        json!([{"do": "fill", "fields": fields}, {"do": "click", "el": "Submit application"}]),
    );
    let ended = Instant::now();
    let late = ended - stop.join().unwrap();
    println!("stopped after {late:?}");
    assert!(r.failed && r.text.contains("took over"), "{}", r.text);
    assert!(late < Duration::from_millis(1500), "{late:?}");
    std::thread::sleep(Duration::from_millis(300));
    assert!(on_stage(&tools).is_empty(), "the stage is cleared");
}

/// It is over the very things that are pressed, and must be as good as not there.
#[test]
#[ignore = "drives the desktop"]
fn the_show_is_in_nobodys_way() {
    let (site, _browser, mut tools) = form("");
    let fields = answers(&mut tools);
    let r = tools.act(json!([{"do": "fill", "fields": fields}]));
    assert!(!r.failed, "{}", r.text);
    let up = on_stage(&tools);
    assert!(up.len() >= 2, "a pointer and a list at least: {}", up.len());
    for (window, at, hidden) in &up {
        assert_eq!(
            *hidden, WDA_EXCLUDEFROMCAPTURE.0,
            "it is in the model's pictures"
        );
        let middle = POINT {
            x: (at.left + at.right) / 2,
            y: (at.top + at.bottom) / 2,
        };
        let hit = unsafe { WindowFromPoint(middle) };
        assert_ne!(hit, *window, "it catches clicks");
        assert_ne!(front(), window.0 as isize);
    }
    let r = tools.act(json!([{"do": "fill", "fields": {"Will you now or in the future require sponsorship?": "No"}}]));
    println!("{}", r.text);
    // Between rounds the stage is empty, and it comes back with the next one.
    std::fs::write(tools.home.join("rest"), "").unwrap();
    std::thread::sleep(Duration::from_millis(400));
    assert!(on_stage(&tools).is_empty());
    std::fs::remove_file(tools.home.join("rest")).unwrap();
    tools.act(json!([{"do": "scroll", "amount": -3}]));
    std::thread::sleep(Duration::from_millis(100));
    assert!(!on_stage(&tools).is_empty());
    drop(site);
}

/// For a person to look at: `MACH9_PICTURES` says where the pictures go.
#[test]
#[ignore = "drives the desktop"]
fn pictures_of_the_show() {
    let Some(folder) = std::env::var_os("MACH9_PICTURES").map(std::path::PathBuf::from) else {
        return;
    };
    // The tests run one at a time, and only this one's tools see the setting.
    unsafe { std::env::set_var("MACH9_SHOW_IN_PICTURES", "1") };
    let (_site, _browser, mut tools) = form("");
    unsafe { std::env::remove_var("MACH9_SHOW_IN_PICTURES") };
    std::fs::write(tools.home.join("label"), "2 of 5").unwrap();
    let fields = answers(&mut tools);
    pace(&tools, "35");
    let over = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let done = over.clone();
    let camera = std::thread::spawn(move || {
        let mut n = 0;
        while !done.load(std::sync::atomic::Ordering::Relaxed) {
            picture(HWND(front() as *mut _), &folder.join(format!("{n:03}.bmp")));
            n += 1;
            std::thread::sleep(Duration::from_millis(200));
        }
    });
    let r = tools.act(json!([{"do": "fill", "fields": fields},
        {"do": "wait", "text": "Submit", "ms": 2000}, {"do": "scroll", "amount": -4}]));
    std::thread::sleep(Duration::from_millis(600));
    over.store(true, std::sync::atomic::Ordering::Relaxed);
    camera.join().unwrap();
    assert!(!r.failed, "{}", r.text);
}

/// What Windows says is under the pointer, which every press is checked against.
#[test]
#[ignore = "drives the desktop"]
fn the_show_is_not_under_the_pointer() {
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Accessibility::*;
    let (_site, _browser, mut tools) = form("");
    let fields = answers(&mut tools);
    let ours = tools.process().unwrap();
    let over = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let done = over.clone();
    let watcher = std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let uia: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).unwrap();
        let (mut looks, mut hits, mut slowest) = (0, 0, Duration::ZERO);
        while !done.load(std::sync::atomic::Ordering::Relaxed) {
            for (_, r, _) in stage_of(ours) {
                for (x, y) in [
                    ((r.left + r.right) / 2, (r.top + r.bottom) / 2),
                    (r.left + 12, r.top + 12),
                ] {
                    let start = Instant::now();
                    let under = uia.ElementFromPoint(POINT { x, y });
                    slowest = slowest.max(start.elapsed());
                    looks += 1;
                    hits += u32::from(
                        under.is_ok_and(|e| e.CurrentProcessId().is_ok_and(|p| p as u32 == ours)),
                    );
                }
            }
            std::thread::sleep(Duration::from_millis(3));
        }
        (looks, hits, slowest)
    });
    pace(&tools, "50");
    let r = tools.act(json!([{"do": "fill", "fields": fields}]));
    over.store(true, std::sync::atomic::Ordering::Relaxed);
    let (looks, hits, slowest) = watcher.join().unwrap();
    println!(
        "{looks} looks, {hits} saw the show, the slowest took {slowest:?}; {}",
        r.text.lines().next().unwrap()
    );
    assert!(looks > 50 && hits == 0, "{hits} of {looks}");
}
