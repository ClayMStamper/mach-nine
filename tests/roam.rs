//! Going from window to window and tab to tab, in programs of every kind.
//!
//!     cargo test --profile quick --test roam -- --ignored --test-threads 1
//!
//! `MACH9_SEED` picks another walk, `MACH9_MOVES` a longer one. A walk that
//! fails names its seed. Everything here is opened by the tests themselves.

mod common;
use common::*;
use serde_json::{Value, json};
use std::process::Command;
use std::time::Duration;

fn setting(name: &str, otherwise: u64) -> u64 {
    std::env::var(name)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(otherwise)
}

struct Chance(u64);

impl Chance {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 11) as usize % n
    }
}

/// Starts something that goes its own way from there.
fn launch(program: &str, with: &std::path::Path) {
    use std::process::Stdio;
    let mut command = Command::new(program);
    // Left open, it would hold on to our output for as long as it lives.
    command.stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = command.arg(with).spawn().unwrap();
    std::thread::spawn(move || child.wait());
}

/// Somewhere to go, and words that are only there.
struct Place {
    title: String,
    words: String,
}

struct Town {
    places: Vec<Place>,
    _site: Site,
    _browsers: Vec<Browser>,
    _desk: Desk,
}

const TITLES: &[&str] = &[
    "Ledger 1",
    "Ledger 10",
    "Ledger 11",
    "Größe & Gewicht",
    "設定",
    "Quarterly report (draft)",
    "Report",
    "a+b=c",
    "50% off",
    "\u{1f389} Party plans",
];

fn town(tools: &mut Tools) -> Town {
    Desk::sweep("roamfolder - ");
    let desk = Desk::clear(&["CabinetWClass", "title:Calculator"]);
    let site = Site::start();
    let page = |i: usize| {
        site.url(&format!(
            "/desk/{}/{}",
            for_address(TITLES[i]),
            for_address(&format!("The word here is zebra{i:02}x"))
        ))
    };
    let halves = [
        (0..5).map(page).collect::<Vec<_>>(),
        (5..10).map(page).collect(),
    ];
    let browsers: Vec<Browser> = halves.iter().map(|h| Browser::with_tabs(h)).collect();
    let mut places: Vec<Place> = TITLES
        .iter()
        .enumerate()
        .map(|(i, t)| Place {
            title: t.to_string(),
            words: format!("zebra{i:02}x"),
        })
        .collect();
    let folder = tools.home.join("roamfolder");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("giraffe-list.txt"), "a list").unwrap();
    launch("explorer", &folder);
    places.push(Place {
        title: "roamfolder".into(),
        words: "giraffe-list".into(),
    });
    let _ = Command::new("cmd")
        .args(["/c", "start", "calculator:"])
        .status();
    places.push(Place {
        title: "Calculator".into(),
        words: "Display is".into(),
    });
    for place in &places {
        tools.go_to(&place.title);
    }
    Town {
        places,
        _site: site,
        _browsers: browsers,
        _desk: desk,
    }
}

fn go_and_read(tools: &mut Tools, place: &Place) -> Reply {
    let r = tools.act(json!([{"do": "focus", "text": place.title}, {"do": "read"}]));
    assert!(
        !r.failed && r.text.contains(&place.words),
        "going to {:?}: {}",
        place.title,
        r.text
    );
    r
}

#[test]
#[ignore = "drives the desktop"]
fn any_tab_of_any_window_is_one_step_away() {
    let mut tools = Tools::start("");
    let town = town(&mut tools);
    let seed = setting("MACH9_SEED", 9);
    let mut chance = Chance(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    println!("seed {seed}");
    let mut times = Vec::new();
    for _ in 0..setting("MACH9_MOVES", 40) {
        let place = &town.places[chance.below(town.places.len())];
        times.push(go_and_read(&mut tools, place).took.as_millis());
    }
    times.sort();
    println!(
        "{} moves, median {} ms, 95% {} ms, most {} ms",
        times.len(),
        times[times.len() / 2],
        times[times.len() * 95 / 100],
        times[times.len() - 1]
    );
    assert!(times[times.len() / 2] < 900, "{times:?}");
}

#[test]
#[ignore = "drives the desktop"]
fn one_call_goes_through_them_all() {
    let mut tools = Tools::start("");
    let town = town(&mut tools);
    let steps: Vec<Value> = town
        .places
        .iter()
        .flat_map(|p| {
            [
                json!({"do": "focus", "text": p.title}),
                json!({"do": "read"}),
            ]
        })
        .collect();
    let r = tools.act(json!(steps));
    assert!(!r.failed, "{}", r.text);
    // In the order they were asked for.
    let found: Vec<usize> = town
        .places
        .iter()
        .map(|p| r.text.find(&p.words).expect(&p.words))
        .collect();
    assert!(found.is_sorted(), "{found:?}");
    println!(
        "{} places in {:?}, {} characters",
        found.len(),
        r.took,
        r.text.len()
    );
    // Only what was looked for, when that is all that is wanted.
    let r =
        tools.act(json!([{"do": "focus", "text": "Report"}, {"do": "read", "text": "zebra06x"}]));
    assert!(
        !r.failed && r.text.contains("zebra06x") && !r.text.contains("Keep"),
        "{}",
        r.text
    );
}

#[test]
#[ignore = "drives the desktop"]
fn a_window_put_away_comes_back_and_one_that_is_gone_is_said_to_be() {
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::*;
    let mut tools = Tools::start("");
    let town = town(&mut tools);
    let folder = windows()
        .into_iter()
        .find(|w| w.class == "CabinetWClass" && w.title.contains("roamfolder"))
        .unwrap();
    let handle = HWND(folder.handle as *mut _);
    for how in [SW_MINIMIZE, SW_MAXIMIZE, SW_MINIMIZE] {
        let _ = unsafe { ShowWindow(handle, how) };
        std::thread::sleep(Duration::from_millis(300));
        let place = town
            .places
            .iter()
            .find(|p| p.title == "roamfolder")
            .unwrap();
        go_and_read(&mut tools, place);
    }
    let _ = unsafe { PostMessageW(Some(handle), WM_CLOSE, WPARAM(0), LPARAM(0)) };
    std::thread::sleep(Duration::from_millis(600));
    let r =
        tools.act(json!([{"do": "focus", "text": "roamfolder"}, {"do": "type", "text": "oops"}]));
    // Said, with what there is instead, and nothing typed anywhere.
    assert!(
        r.failed
            && r.text.contains("did 0/2")
            && r.text.contains("no window or tab")
            && r.text.contains("Ledger 10"),
        "{}",
        r.text
    );
}

#[test]
#[ignore = "drives the desktop"]
fn what_is_typed_goes_where_it_was_sent_and_stays_there() {
    let mut tools = Tools::start("");
    let town = town(&mut tools);
    // A note on every page, all in one call, then read them all back.
    let mut steps = Vec::new();
    for (i, title) in TITLES.iter().enumerate() {
        steps.push(json!({"do": "focus", "text": title}));
        steps.push(json!({"do": "fill", "fields": {"Note": format!("note {i} é")}}));
    }
    let r = tools.act(json!(steps));
    assert!(!r.failed, "{}", r.text);
    for (i, title) in TITLES.iter().enumerate().rev() {
        let r = tools.act(json!([{"do": "focus", "text": title}, {"do": "read"}]));
        assert!(
            r.text.contains(&format!("note {i} é")),
            "{title}: {}",
            r.text
        );
    }
    // And sums in between.
    let r = tools.act(json!([{"do": "focus", "text": "Calculator"}, {"do": "key", "text": "escape"}, {"do": "type", "text": "47*89="},
        {"do": "focus", "text": "Ledger 10"}, {"do": "focus", "text": "Calculator"}, {"do": "read"}]));
    assert!(
        !r.failed && r.text.replace(',', "").contains("4183"),
        "{}",
        r.text
    );
    drop(town);
}

#[test]
#[ignore = "drives the desktop"]
fn another_window_of_the_same_program_gets_no_input_either() {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let mut tools = Tools::start("");
    let town = town(&mut tools);
    go_and_read(&mut tools, &town.places[0]);
    let mine = unsafe { GetForegroundWindow() }.0 as isize;
    // Somebody else brings up the other browser window.
    let mut other = Tools::start("");
    other.go_to(&town.places[7].title);
    for step in [
        json!({"do": "type", "text": "9"}),
        json!({"do": "key", "text": "9"}),
    ] {
        let r = tools.act(json!([step]));
        assert!(
            r.failed && r.text.contains("another window of msedge"),
            "{}",
            r.text
        );
        // Having seen it, the same input is meant for it. So go back first.
        go_and_read(&mut tools, &town.places[0]);
        assert_eq!(unsafe { GetForegroundWindow() }.0 as isize, mine);
        other.go_to(&town.places[7].title);
    }
}

#[test]
#[ignore = "drives the desktop"]
fn a_text_editor_is_a_field_like_any_other() {
    // All its windows are one program, and what the user has not saved is in there.
    if windows().iter().any(|w| w.class == "Notepad") {
        println!("SKIPPED: the user has Notepad open");
        return;
    }
    let mut tools = Tools::start("");
    let desk = Desk::clear(&["Notepad"]);
    let file = tools.home.join("mach9-roam-note.txt");
    std::fs::write(&file, "The word here is okapi77").unwrap();
    launch("notepad", &file);
    tools.go_to("mach9-roam-note");
    let r = tools.act(json!([{"do": "read"}]));
    assert!(r.text.contains("okapi77"), "{}", r.text);
    let r = tools.act(json!([{"do": "key", "text": "ctrl+end"}, {"do": "type", "text": "\nsecond line, 漢字 🎉"}, {"do": "key", "text": "ctrl+s"}]));
    if r.failed {
        tools.act(
            json!([{"do": "focus", "text": "mach9-roam-note"}, {"do": "key", "text": "ctrl+s"},
            {"do": "key", "text": "ctrl+w"}]),
        );
        panic!("{}", r.text);
    }
    std::thread::sleep(Duration::from_millis(500));
    let saved = std::fs::read_to_string(&file)
        .unwrap()
        .replace("\r\n", "\n")
        .replace('\r', "\n");
    // Only our own tab: whatever else Notepad had open is not ours.
    let front = windows()
        .into_iter()
        .find(|w| w.class == "Notepad")
        .unwrap();
    assert!(front.title.contains("mach9-roam-note"), "{}", front.title);
    tools.act(json!([{"do": "focus", "text": "mach9-roam-note"}, {"do": "key", "text": "ctrl+w"}]));
    drop(desk);
    assert_eq!(saved, "The word here is okapi77\nsecond line, 漢字 🎉");
}

/// A browser can be read before the page in it can. That must not pass for the page.
#[test]
#[ignore = "drives the desktop"]
fn the_first_look_at_a_new_window_finds_its_page() {
    let site = Site::start();
    for i in 0..setting("MACH9_MOVES", 6) {
        let urls: Vec<String> = ["Topaz", "Beryl", "Onyx"]
            .iter()
            .map(|n| site.url(&format!("/desk/{n}{i}/holds{n}{i}")))
            .collect();
        let _browser = Browser::with_tabs(&urls);
        // Another one covers it, and nobody has looked at it yet.
        let _over = Browser::open(&site.url("/desk/Cover/nothing"));
        while !windows()
            .iter()
            .any(|w| w.title.contains(&format!("Topaz{i}")))
            || !windows().iter().any(|w| w.title.starts_with("Cover"))
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(1500));
        let mut tools = Tools::start("");
        let steps: Vec<Value> = ["Topaz", "Beryl", "Onyx"]
            .iter()
            .flat_map(|n| {
                [
                    json!({"do": "focus", "text": format!("{n}{i}")}),
                    json!({"do": "read"}),
                ]
            })
            .collect();
        let r = tools.act(json!(steps));
        for name in ["Topaz", "Beryl", "Onyx"] {
            assert!(
                r.text.contains(&format!("holds{name}{i}")),
                "{name}{i}: {}",
                r.text
            );
        }
        println!("three new tabs in {:?}", r.took);
    }
}

/// The browser around a page asks nothing, though it has a field of its own.
/// A window that never answers, as of a program that has frozen. It has to go
/// with its test: whoever asks a window of its own process waits without end.
struct Frozen(
    std::sync::mpsc::Sender<()>,
    Option<std::thread::JoinHandle<()>>,
);

impl Drop for Frozen {
    fn drop(&mut self) {
        let _ = self.0.send(());
        let _ = self.1.take().map(std::thread::JoinHandle::join);
    }
}

fn frozen() -> Frozen {
    use windows::Win32::UI::WindowsAndMessaging::*;
    let (tell, told) = std::sync::mpsc::channel();
    let (thaw, thawed) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        let window = unsafe {
            CreateWindowExW(
                WS_EX_NOACTIVATE,
                windows::core::w!("Static"),
                windows::core::w!("Asleep for good"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                40,
                40,
                300,
                120,
                None,
                None,
                None,
                None,
            )
        };
        tell.send(window.is_ok()).unwrap();
        // It has a queue, and nobody will ever look into it.
        let _ = thawed.recv();
        if let Ok(window) = window {
            let _ = unsafe { DestroyWindow(window) };
        }
    });
    assert!(told.recv().unwrap());
    Frozen(thaw, Some(thread))
}

/// One frozen program once kept a search for a tab busy for nine minutes.
#[test]
#[ignore = "drives the desktop"]
fn a_frozen_window_holds_nothing_up() {
    let site = Site::start();
    let _browser = Browser::with_tabs(&[site.url("/desk/One/two"), site.url("/desk/Three/four")]);
    let mut tools = Tools::start("");
    tools.go_to("Three");
    let _frozen = frozen();
    let times: Vec<Duration> = (0..3)
        .map(|_| {
            let r = tools.act(json!([{"do": "focus", "text": "zz no such window zz"}]));
            assert!(r.failed && r.text.contains("Asleep for good"), "{}", r.text);
            r.took
        })
        .collect();
    println!("{times:?}");
    assert!(
        // Around 2 s with a dozen windows open. It was nine minutes.
        times.iter().all(|t| *t < Duration::from_millis(3000)),
        "{times:?}"
    );
    let r = tools.act(json!([{"do": "focus", "text": "One"}, {"do": "read"}]));
    assert!(!r.failed, "{}", r.text);
}

#[test]
#[ignore = "drives the desktop"]
fn an_address_bar_is_not_a_question_on_the_page() {
    let site = Site::start();
    let mut tools = Tools::start(&format!("127.0.0.1:{} | click | save codes\n", site.port));
    let _browser = Browser::with_tabs(&[site.url("/desk/One/two"), site.url("/collect/Elm")]);
    tools.go_to("Collected codes");
    let r = tools.act(json!([{"do": "focus", "text": "One"}, {"do": "read"}, {"do": "focus", "text": "Collected codes"}, {"do": "read"},
        {"do": "fill", "fields": {"Elm code": "1234"}}, {"do": "click", "el": "Save codes", "confirm": "save"}, {"do": "wait", "text": "Codes saved"}]));
    assert!(!r.failed, "{}", r.text);
    assert_eq!(
        site.received(),
        [("codes".to_string(), json!({"Elm": "1234"}))]
    );
}

/// The whole loop with Claude in it: codes are scattered over tabs of two
/// browser windows and a folder, and all belong in one form.
#[test]
#[ignore = "drives the desktop and uses your Claude plan"]
fn claude_gathers_what_is_scattered() {
    let runs = setting("MACH9_RUNS", 1);
    let mut exact = 0;
    for run in 0..runs {
        let seed = setting("MACH9_SEED", 1) + run;
        let mut chance = Chance(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let mut names = vec![
            "Alder", "Birch", "Cedar", "Dogwood", "Elm", "Fir", "Ginkgo", "Hazel", "Juniper",
            "Larch",
        ];
        while names.len() > 6 {
            names.remove(chance.below(names.len()));
        }
        for i in (1..names.len()).rev() {
            names.swap(i, chance.below(i + 1));
        }
        let codes: Vec<String> = names
            .iter()
            .map(|_| (1000 + chance.below(9000)).to_string())
            .collect();
        let stage = Stage::new(json!([]));
        let desk = Desk::clear(&["CabinetWClass"]);
        let site = Site::start();
        // Claude asks before it saves anything. This is the yes to that.
        std::fs::write(
            stage.home.join("allowed.txt"),
            format!("127.0.0.1:{} | click | save codes\n", site.port),
        )
        .unwrap();
        let page = |i: usize| {
            site.url(&format!(
                "/desk/{}/{}",
                names[i],
                for_address(&format!("The {} code is {}.", names[i], codes[i]))
            ))
        };
        let form = names
            .iter()
            .map(|n| for_address(n))
            .collect::<Vec<_>>()
            .join("/");
        let first = Browser::with_tabs(&[page(0), page(1), page(2)]);
        let second = Browser::with_tabs(&[page(3), site.url(&format!("/collect/{form}")), page(4)]);
        let folder = stage.home.join(names[5]);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(format!("code {}.txt", codes[5])), "").unwrap();
        launch("explorer", &folder);
        std::thread::sleep(Duration::from_secs(4));
        let task = format!(
            "Six codes are on screen in different places. {} each have a browser tab of that name, in one of two windows. \
             The code for {} is in the name of the file in the folder window of that name. Enter all six in the tab \"Collected codes\" \
             and press Save codes. These are local practice pages.",
            names[..5].join(", "),
            names[5]
        );
        let start = std::time::Instant::now();
        let mut command = stage.command(&[&task]);
        let output = command
            .env_remove("MACH9_CLAUDE")
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap();
        let took = start.elapsed().as_secs_f32();
        let want: serde_json::Map<String, Value> = names
            .iter()
            .zip(&codes)
            .map(|(n, c)| (n.to_string(), json!(c)))
            .collect();
        let received = site.received();
        let ok = received.len() == 1 && received[0].1 == Value::Object(want.clone());
        exact += ok as u64;
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        println!("--- seed {seed}: exact={ok} {took:.1}s\n{text}");
        if !ok {
            println!("wanted {want:?}\nreceived {received:?}");
        }
        let summary = text
            .lines()
            .rev()
            .find(|l| l.contains(" turns "))
            .unwrap_or("")
            .trim()
            .to_string();
        let log = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("tests/bench-roam.tsv");
        use std::io::Write;
        writeln!(
            log.unwrap(),
            "{}\t{seed}\t{ok}\t{took:.1}\t{summary}",
            std::env::var("MACH9_LABEL").unwrap_or("dev".into())
        )
        .unwrap();
        drop((first, second, desk));
    }
    assert_eq!(exact, runs, "every code has to end up in its place, once");
}

/// A real notification that stays, with the keyboard in it. Windows gives it that
/// for Win+Shift+V, or when the window in front closes, and then no program gets
/// the front by asking for it. It goes with its test.
struct Notification(std::process::Child);

impl Notification {
    fn show() -> Self {
        use windows::Win32::UI::Input::KeyboardAndMouse::*;
        let script = r#"
$null = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
$null = [Windows.Data.Xml.Dom.XmlDocument, Windows.Data.Xml.Dom, ContentType = WindowsRuntime]
$x = New-Object Windows.Data.Xml.Dom.XmlDocument
$x.LoadXml('<toast scenario="reminder"><visual><binding template="ToastGeneric"><text>Mach Nine test</text><text>This goes away by itself.</text></binding></visual><actions><action content="OK" arguments="ok"/></actions><audio silent="true"/></toast>')
$t = New-Object Windows.UI.Notifications.ToastNotification $x
$n = [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier('{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe')
$n.Show($t)
$null = [Console]::In.ReadLine()
$n.Hide($t)
Start-Sleep -Milliseconds 300"#;
        let child = Command::new("powershell.exe")
            .args(["-NoProfile", "-Command", script])
            .stdin(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        let it = Notification(child);
        for _ in 0..8 {
            std::thread::sleep(Duration::from_millis(1000));
            let keys = [VK_LWIN, VK_SHIFT, VK_V];
            unsafe {
                keys.iter()
                    .for_each(|k| keybd_event(k.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0));
                keys.iter()
                    .rev()
                    .for_each(|k| keybd_event(k.0 as u8, 0, KEYEVENTF_KEYUP, 0));
            }
            std::thread::sleep(Duration::from_millis(400));
            if it.has_the_front() {
                break;
            }
        }
        it
    }

    fn has_the_front(&self) -> bool {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let mut name = [0; 64];
        let n = unsafe { GetClassNameW(GetForegroundWindow(), &mut name) };
        String::from_utf16_lossy(&name[..n as usize]) == "Windows.UI.Core.CoreWindow"
    }
}

impl Drop for Notification {
    fn drop(&mut self) {
        drop(self.0.stdin.take());
        let _ = self.0.wait();
    }
}

/// It once made every window out of reach for minutes. And a page that opened
/// meanwhile, and so never had the keyboard, did not say what was in it.
#[test]
#[ignore = "drives the desktop"]
fn a_notification_that_keeps_the_keyboard_is_got_past() {
    let site = Site::start();
    for round in 0..3 {
        let notification = Notification::show();
        let _browser = Browser::open(&site.url("/odd?second"));
        std::thread::sleep(Duration::from_millis(2500));
        assert!(notification.has_the_front(), "nothing to get past");
        let mut tools = Tools::start("");
        let r = tools.act(json!([{"do": "focus", "text": "Odd fields"},
            {"do": "fill", "fields": {"Notes": "read"}}]));
        let story = tools.case.story();
        let has = |what: &str| story.contains(what);
        println!(
            "round {round}: long way {}, clicked {}, woken {}; {:?} {}",
            has("brought the long way"),
            has("\"helped\":3"),
            has("wake new window"),
            r.took,
            r.text.lines().next().unwrap()
        );
        assert!(!r.failed, "{}", r.text);
    }
}
