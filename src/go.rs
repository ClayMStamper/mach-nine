//! Getting to a window or a tab by what it is called, wherever it is.

use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::ui::{Tab, Ui, clip, squash};
use crate::{desktop, trace};

/// How well a title fits what was asked for. Less is better.
pub fn fit(title: &str, query: &str) -> Option<u8> {
    let (title, query) = (squash(title), squash(query));
    // A name that was spoken comes without its punctuation.
    let plain = |s: &str| {
        let words = s.split(|c: char| !c.is_alphanumeric());
        words
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    if query.is_empty() {
        return None;
    }
    let (bare_title, bare) = (plain(&title), plain(&query));
    // Two letters, or the number of a control, are part of almost anything.
    let vague = bare.is_ascii() && bare.chars().filter(|c| c.is_alphabetic()).count() < 3;
    // "Report - Notepad" is called Report, and is in Notepad.
    let parts = |s: &str| {
        let one = s
            .replace(" — ", " - ")
            .replace(" – ", " - ")
            .replace(" | ", " - ");
        one.split(" - ").any(|p| p.trim() == query)
    };
    if title == query {
        Some(0)
    } else if parts(&title) {
        Some(1)
    } else if whole_words(&title, &query) {
        Some(2)
    } else if vague {
        None
    } else if !bare.is_empty() && format!(" {bare_title} ").contains(&format!(" {bare} ")) {
        Some(3)
    } else if title.contains(&query) {
        // "page 1" in "page 10", or the start of a longer word.
        Some(4)
    } else if !bare.is_empty() && bare_title.contains(&bare) {
        Some(5)
    } else {
        None
    }
}

/// Whether the words are there and are not part of longer ones.
fn whole_words(title: &str, query: &str) -> bool {
    let joins = |a: Option<char>, b: Option<char>| {
        a.is_some_and(char::is_alphanumeric) && b.is_some_and(char::is_alphanumeric)
    };
    title.match_indices(query).any(|(at, _)| {
        let (before, after) = (&title[..at], &title[at + query.len()..]);
        !joins(before.chars().next_back(), query.chars().next())
            && !joins(query.chars().next_back(), after.chars().next())
    })
}

/// The best fit, and of equals the first.
pub fn best<'a>(titles: impl Iterator<Item = &'a str>, query: &str) -> Option<(u8, usize)> {
    let fits = titles
        .enumerate()
        .filter_map(|(i, t)| Some((fit(t, query)?, i)));
    fits.min()
}

/// Brings a window to the front, or the tab of one.
pub fn to(ui: &mut Ui, query: &str) -> Result<(), String> {
    if squash(query).is_empty() {
        return Err("focus needs part of a title in `text`".into());
    }
    let windows = desktop::windows();
    let window = best(windows.iter().map(|(_, t)| t.as_str()), query);
    // Tabs take longer to find, so not when a window is called just that, nor
    // when a tab is where it was the last time.
    let sure = window.is_some_and(|(fit, _)| fit <= 1);
    if !sure {
        let known = std::mem::take(&mut ui.tabs_seen);
        let open = |t: &&Tab| windows.iter().any(|(w, _)| *w == t.window);
        let known: Vec<Tab> = known.iter().filter(open).cloned().collect();
        let tab = best(known.iter().map(|t| t.name.as_str()), query);
        let tab = tab
            .filter(|(fit, _)| *fit <= 1)
            .map(|(_, at)| known[at].clone());
        ui.tabs_seen = known;
        if let Some(tab) = tab.filter(|t| {
            ui.name_now(t)
                .and_then(|n| fit(&n, query))
                .is_some_and(|f| f <= 1)
        }) {
            return to_tab(ui, &tab);
        }
    }
    let tabs = if sure {
        Vec::new()
    } else {
        all_tabs(ui, &windows, query)
    };
    let tab = best(tabs.iter().map(|t| t.name.as_str()), query);
    match (window, tab) {
        (Some((fit, at)), tab) if tab.is_none_or(|(t, _)| fit <= t) => {
            let (window, title) = &windows[at];
            up(*window, title)
        }
        (_, Some((_, at))) => to_tab(ui, &tabs[at]),
        _ => Err(format!(
            "no window or tab is called {query:?}. {}",
            there_are(&windows, &tabs)
        )),
    }
}

fn up(window: HWND, title: &str) -> Result<(), String> {
    if desktop::bring(window) {
        return Ok(());
    }
    Err(format!(
        "{title:?} will not come to the front: {} stays there",
        desktop::program(unsafe { GetForegroundWindow() })
    ))
}

fn to_tab(ui: &mut Ui, tab: &Tab) -> Result<(), String> {
    up(tab.window, &desktop::title(tab.window))?;
    let start = Instant::now();
    let before = desktop::title(tab.window);
    let mut asked = 0;
    // A tab strip that has just come up may not listen the first time.
    while start.elapsed() < Duration::from_millis(1500) {
        if ui.is_chosen(tab) {
            // The title follows a moment later, and says that the page is up. Not
            // which: a tab may be called more than its page is.
            while asked > 0
                && desktop::title(tab.window) == before
                && start.elapsed() < Duration::from_millis(500)
            {
                sleep(Duration::from_millis(10));
            }
            return Ok(());
        }
        if start.elapsed() >= Duration::from_millis(400 * asked) {
            if asked == 0 {
                crate::show::visit_open(&tab.control, "");
            }
            asked += 1;
            ui.choose_tab(tab);
        }
        sleep(Duration::from_millis(20));
    }
    Err(format!("the tab {:?} would not come up", tab.name))
}

/// Windows of programs that are known for their tabs.
const TABBED: &[&str] = &[
    "Chrome_WidgetWin_1",
    "MozillaWindowClass",
    "CabinetWClass",
    "Notepad",
    "CASCADIA_HOSTING_WINDOW_CLASS",
];

/// Every tab there is, or enough of them: programs that are not known for tabs
/// are only asked if nobody else has one like it.
fn all_tabs(ui: &mut Ui, windows: &[(HWND, String)], query: &str) -> Vec<Tab> {
    let known = |w: &HWND| TABBED.contains(&desktop::class(*w).as_str());
    let (likely, others): (Vec<HWND>, Vec<HWND>) = windows.iter().map(|(w, _)| *w).partition(known);
    let mut tabs = trace::time("find tabs", || ui.tabs_of(&likely));
    if best(tabs.iter().map(|t| t.name.as_str()), query).is_none() {
        tabs.extend(trace::time("find more tabs", || ui.tabs_of(&others)));
    }
    // One tab is the window itself.
    let lone: Vec<HWND> = windows
        .iter()
        .map(|(w, _)| *w)
        .filter(|w| tabs.iter().filter(|t| t.window == *w).count() == 1)
        .collect();
    tabs.retain(|t| !lone.contains(&t.window));
    ui.tabs_seen = tabs.clone();
    tabs
}

fn there_are(windows: &[(HWND, String)], tabs: &[Tab]) -> String {
    let some = |names: Vec<&str>| {
        let names: Vec<String> = names.iter().take(25).map(|n| clip(n, 50)).collect();
        names.join(" | ")
    };
    let mut out = format!(
        "windows: {}",
        some(windows.iter().map(|(_, t)| t.as_str()).collect())
    );
    if !tabs.is_empty() {
        out += &format!(
            "; tabs: {}",
            some(tabs.iter().map(|t| t.name.as_str()).collect())
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_that_is_meant_comes_first() {
        let titles = [
            "page 10 - Personal - Microsoft Edge",
            "My page 1 notes.txt - Notepad",
            "page 1 - Personal - Microsoft Edge",
            "Calculator",
        ];
        let pick = |q: &str| best(titles.iter().copied(), q).map(|(_, i)| i);
        for (query, found) in [
            ("page 1", Some(2)),
            ("Page 10", Some(0)),
            ("notes", Some(1)),
            ("calc", Some(3)),
            ("notepad", Some(1)),
            ("page 1 notes txt", Some(1)),
            ("  CALCULATOR ", Some(3)),
            ("page 2", None),
            ("", None),
            ("  ", None),
            ("...", None),
            ("0", None),
            ("[1]", None),
            ("ge", None),
        ] {
            assert_eq!(pick(query), found, "{query:?}");
        }
    }

    #[test]
    fn a_title_always_finds_itself() {
        crate::chance::often(4000, |c| {
            let titles: Vec<String> = (0..1 + c.below(6)).map(|_| c.text(6)).collect();
            let wanted = c.one(&titles).clone();
            let found = best(titles.iter().map(String::as_str), &wanted);
            if squash(&wanted).is_empty() {
                assert_eq!(found, None);
            } else {
                let (fit, at) = found.unwrap();
                assert!(
                    fit == 0 && squash(&titles[at]) == squash(&wanted),
                    "{wanted:?} {titles:?}"
                );
            }
        });
    }

    #[test]
    fn words_in_other_scripts_have_edges_too() {
        assert_eq!(fit("Größe 1", "größe"), Some(2));
        assert_eq!(fit("Größen", "größe"), Some(4));
        assert_eq!(fit("漢字テスト", "漢字"), Some(4));
        assert_eq!(fit("設定", "設定"), Some(0));
        assert_eq!(fit("🎉 party", "🎉"), Some(2));
    }
}
