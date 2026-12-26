//! Filling fields: set each one directly, read it back, and say which did not take.

use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::Value;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::desktop;
use crate::ui::{self, Control, Ui, squash};

type Outcome = Result<(), String>;

fn until(most: u64, mut done: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    loop {
        if done() {
            return true;
        }
        if start.elapsed() > Duration::from_millis(most) {
            return false;
        }
        sleep(Duration::from_millis(15));
    }
}

/// Equal, or the same letters and digits in a format the page imposed,
/// as when 5125550147 becomes (512) 555-0147.
pub fn took(wanted: &str, now: &str) -> bool {
    let bare = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_lowercase()
    };
    let lines = |s: &str| s.replace("\r\n", "\n").trim_end().to_string();
    if lines(wanted) == lines(now) {
        return true;
    }
    // Only phone-like values may differ in punctuation: elsewhere it matters.
    let phone = !wanted.is_empty()
        && wanted
            .chars()
            .all(|c| c.is_ascii_digit() || " +-().".contains(c))
        && wanted.chars().filter(char::is_ascii_digit).count() >= 7;
    phone && bare(wanted) == bare(now)
}

pub fn fill(ui: &mut Ui, id: u32, wanted: &Value) -> Outcome {
    let control = ui.find_again(id)?;
    let label = format!("[{id}] {:?}", control.name);
    if !control.enabled {
        return Err(format!("{label} is disabled"));
    }
    if control.password {
        return Err(format!(
            "{label} is a password field: ask the user to fill it in"
        ));
    }
    let text = match wanted {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => if *b { "yes" } else { "no" }.to_string(),
        _ => return Err(format!("{label} needs text, a number, true or false")),
    };
    match control.kind {
        "checkbox" | "radio" => switch(ui, id, &label, &text),
        "group" => answer(ui, &control, &label, &text),
        "combobox" => choose(ui, id, &control, &label, &text),
        "button" if Path::new(&text).is_absolute() => attach(ui, id, &label, &text),
        "edit" => write(ui, id, &control, &label, &text),
        other => Err(format!("{label} is a {other}, not a field")),
    }
}

fn write(ui: &mut Ui, id: u32, control: &Control, label: &str, text: &str) -> Outcome {
    let parts = ui.parts(control);
    if parts.iter().any(|p| p.name.starts_with("Year")) {
        return write_date(&parts, label, text);
    }
    ui::focus(control);
    if ui::set_value(control, text)
        && until(150, || {
            ui::value_now(control).is_some_and(|v| took(text, &v))
        })
    {
        // Give the page a moment to object: some undo what they did not see typed.
        sleep(Duration::from_millis(10));
        if ui::value_now(control).is_some_and(|v| took(text, &v)) {
            return Ok(());
        }
    }
    type_over(ui, id, text)?;
    let mut last = String::new();
    if until(400, || {
        last = ui::value_now(control).unwrap_or_default();
        took(text, &last)
    }) {
        return Ok(());
    }
    Err(format!(
        "{label} reads {:?} after typing {text:?}",
        ui::clip(&last, 80)
    ))
}

/// Year, month and day of `2027-02-01`.
fn date(text: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = text
        .trim()
        .split('-')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let [year, month, day] = parts[..] else {
        return None;
    };
    (year >= 1000 && (1..=12).contains(&month) && (1..=31).contains(&day))
        .then_some([year, month, day])
}

/// A date box is three boxes. Going by their names, not their order, means the
/// day and the month cannot be swapped by the user's region.
fn write_date(parts: &[Control], label: &str, text: &str) -> Outcome {
    let [year, month, day] =
        date(text).ok_or_else(|| format!("{label} needs a date like 2027-02-01"))?;
    for (name, number, digits) in [("Month", month, 2), ("Day", day, 2), ("Year", year, 4)] {
        let part = parts.iter().find(|p| p.name.starts_with(name));
        let part = part.ok_or_else(|| format!("{label} has no {name} part"))?;
        ui::focus(part);
        desktop::type_text(&format!("{number:0digits$}"), || true);
        if !until(300, || {
            ui::value_now(part).and_then(|v| v.parse().ok()) == Some(number)
        }) {
            return Err(format!(
                "{label}: {name} reads {:?}",
                ui::value_now(part).unwrap_or_default()
            ));
        }
    }
    Ok(())
}

/// Real keystrokes, for fields that will not be set directly.
fn type_over(ui: &mut Ui, id: u32, text: &str) -> Outcome {
    let control = ui.find_again(id)?;
    if !control.visible {
        ui::scroll_to(&control);
    }
    ui::focus(&control);
    if !until(300, || {
        ui.focused()
            .is_some_and(|f| f.name == control.name && f.kind == control.kind)
    }) {
        let (x, y) = ui.aim(id)?;
        desktop::move_to(x, y, Duration::ZERO);
        desktop::click(false, 1);
        if !until(300, || ui.focused().is_some_and(|f| f.name == control.name)) {
            return Err(format!(
                "[{id}] {:?} would not take the keyboard",
                control.name
            ));
        }
    }
    desktop::press("ctrl+a")?;
    if text.is_empty() {
        desktop::press("delete")?;
    } else {
        desktop::type_text(text, || true);
    }
    Ok(())
}

fn switch(ui: &mut Ui, id: u32, label: &str, text: &str) -> Outcome {
    let want = match text.to_lowercase().as_str() {
        "yes" | "true" | "on" => true,
        "no" | "false" | "off" => false,
        _ => return Err(format!("{label} takes true or false")),
    };
    let control = ui.find_again(id)?;
    if ui::is_on(&control) == Some(want) {
        return Ok(());
    }
    if control.kind == "radio" && !want {
        return Err(format!(
            "{label}: choose another option instead of turning this one off"
        ));
    }
    ui::switch(&control);
    if until(300, || ui::is_on(&control) == Some(want)) {
        return Ok(());
    }
    let (x, y) = ui.aim(id)?;
    desktop::move_to(x, y, Duration::ZERO);
    desktop::click(false, 1);
    if until(400, || ui::is_on(&control) == Some(want)) {
        Ok(())
    } else {
        Err(format!("{label} would not change"))
    }
}

/// The one option that is meant, or none if that is not certain.
fn pick<'a>(options: &'a [Control], text: &str) -> Option<&'a Control> {
    let names: Vec<&str> = options.iter().map(|o| o.name.as_str()).collect();
    meant(&names, text).map(|i| &options[i])
}

fn meant(names: &[&str], text: &str) -> Option<usize> {
    let wanted = squash(text);
    let only = |fits: &dyn Fn(&str) -> bool| {
        let mut found = (0..names.len()).filter(|&i| fits(&squash(names[i])));
        match (found.next(), found.next()) {
            (Some(one), None) => Some(one),
            _ => None,
        }
    };
    if let Some(exact) = names.iter().position(|n| squash(n) == wanted) {
        return Some(exact);
    }
    if let Some(longer) = only(&|name| name.starts_with(&wanted)) {
        return Some(longer);
    }
    // "Austin, Texas, United States" means "Austin, Texas". Only for lists of
    // places like this: elsewhere a dropped word can reverse the meaning.
    let parts = |s: &str| {
        s.split(',')
            .map(|p| p.trim().to_string())
            .collect::<Vec<_>>()
    };
    let wanted = parts(&wanted);
    only(&|name| {
        let name = parts(name);
        let shorter = name.len().min(wanted.len());
        shorter >= 2 && name[..shorter] == wanted[..shorter]
    })
}

fn offered(options: &[Control]) -> String {
    let names: Vec<String> = options
        .iter()
        .take(12)
        .map(|o| ui::clip(&o.name, 40))
        .collect();
    if names.is_empty() {
        "nothing was offered".into()
    } else {
        format!("offered: {}", names.join(", "))
    }
}

/// A question with its choices, answered by the name of the choice.
fn answer(ui: &mut Ui, group: &Control, label: &str, text: &str) -> Outcome {
    let choices = ui.choices(group);
    let Some(choice) = pick(&choices, text).cloned() else {
        return Err(format!(
            "{label} has no single choice {text:?} ({})",
            offered(&choices)
        ));
    };
    if choice.on.is_some() {
        ui::switch(&choice);
        if until(300, || ui::is_on(&choice) == Some(true)) {
            return Ok(());
        }
    }
    ui::scroll_to(&choice);
    ui.refresh();
    let id = ui
        .controls
        .iter()
        .find(|(_, c)| c.name == choice.name && c.kind == choice.kind && c.rect == choice.rect)
        .map(|(id, _)| *id)
        .ok_or_else(|| format!("{label}: {:?} moved", choice.name))?;
    let (x, y) = ui.aim(id)?;
    desktop::move_to(x, y, Duration::ZERO);
    desktop::click(false, 1);
    match choice.on {
        Some(_) if !until(400, || ui::is_on(&choice) == Some(true)) => {
            Err(format!("{label}: {:?} would not stay chosen", choice.name))
        }
        _ => Ok(()),
    }
}

fn choose(ui: &mut Ui, id: u32, control: &Control, label: &str, text: &str) -> Outcome {
    let settled = |c: &Control| ui::value_now(c).is_some_and(|v| squash(&v) == squash(text));
    if control.closed_list {
        return choose_listed(ui, control, label, text);
    }
    // One that searches needs real typing, then a choice from what it offers.
    if ui::value_now(control).is_some() {
        type_over(ui, id, text)?;
        // Too much detail finds nothing, so search for the first part alone.
        if let Some((first, _)) = text.split_once(',')
            && !until(1000, || !ui.options().is_empty())
        {
            type_over(ui, id, first.trim())?;
        }
    } else {
        let (x, y) = ui.aim(id)?;
        desktop::move_to(x, y, Duration::ZERO);
        desktop::click(false, 1);
    }
    let mut seen = Vec::new();
    let found = until(2500, || {
        seen = ui.options();
        pick(&seen, text).is_some()
    });
    if !found {
        let _ = desktop::press("escape");
        return Err(format!(
            "{label} has no single option {text:?} ({})",
            offered(&seen)
        ));
    }
    // Lists refresh as they load, so choose from the latest.
    sleep(Duration::from_millis(60));
    seen = ui.options();
    let option = pick(&seen, text).ok_or_else(|| format!("{label}: the list changed"))?;
    let (x, y) = option.center();
    if ui
        .at(x, y)
        .is_none_or(|under| !squash(&option.name).contains(&squash(&under.name)))
    {
        return Err(format!("{label}: {:?} is covered", option.name));
    }
    let name = option.name.clone();
    desktop::move_to(x, y, Duration::ZERO);
    desktop::click(false, 1);
    let shown = |c: &Control| ui::value_now(c).is_some_and(|v| squash(&v) == squash(&name));
    let closed = until(800, || pick(&ui.options(), &name).is_none());
    if shown(control) || settled(control) || (closed && ui::value_now(control).is_none()) {
        Ok(())
    } else {
        Err(format!("{label} does not show {name:?} after choosing it"))
    }
}

/// A plain drop-down: open it, find the one option that is meant, choose it.
fn choose_listed(ui: &mut Ui, control: &Control, label: &str, text: &str) -> Outcome {
    let shows = |name: &str| ui::value_now(control).is_some_and(|v| squash(&v) == squash(name));
    if shows(text) {
        return Ok(());
    }
    if !control.visible {
        ui::scroll_to(control);
    }
    ui::focus(control);
    desktop::press("alt+down")?;
    let mut options = Vec::new();
    until(800, || {
        options = ui.options();
        !options.is_empty()
    });
    let Some(option) = pick(&options, text).cloned() else {
        desktop::press("escape")?;
        return Err(format!(
            "{label} has no single option {text:?} ({})",
            offered(&options)
        ));
    };
    // Selecting it through accessibility reports success and changes nothing;
    // the keyboard is what the page listens to.
    let place = options
        .iter()
        .position(|o| o.name == option.name)
        .unwrap_or(0);
    desktop::press("home")?;
    for _ in 0..place {
        desktop::press("down")?;
    }
    desktop::press("enter")?;
    if until(500, || shows(&option.name)) {
        return Ok(());
    }
    let _ = desktop::press("escape");
    Err(format!(
        "{label} reads {:?} after choosing {:?}",
        ui::value_now(control).unwrap_or_default(),
        option.name
    ))
}

/// A file field: press it, and answer the Windows file dialog.
fn attach(ui: &mut Ui, id: u32, label: &str, path: &str) -> Outcome {
    let file = Path::new(path);
    if !file.is_file() {
        return Err(format!("{label}: there is no file {path:?}"));
    }
    let (x, y) = ui.aim(id)?;
    let page = unsafe { GetForegroundWindow() };
    desktop::move_to(x, y, Duration::ZERO);
    desktop::click(false, 1);
    let dialog = || {
        let front = unsafe { GetForegroundWindow() };
        front != page && desktop::class(front) == "#32770"
    };
    if !until(5000, dialog) {
        return Err(format!("{label} did not open a file dialog"));
    }
    let is_name = |c: &Control| c.kind == "edit" && c.name.starts_with("File name");
    let mut name = None;
    until(4000, || {
        ui.refresh();
        name = ui.controls.values().find(|c| is_name(c)).cloned();
        name.is_some()
    });
    let name = name.ok_or("the file dialog has no name box")?;
    ui::focus(&name);
    ui::set_value(&name, path);
    if !until(500, || ui::value_now(&name).is_some_and(|v| v == path)) {
        let _ = desktop::press("escape");
        return Err(format!("{label}: the file dialog would not take the path"));
    }
    desktop::press("enter")?;
    if !until(4000, || !dialog()) {
        let _ = desktop::press("escape");
        return Err(format!("{label}: the file dialog refused {path:?}"));
    }
    let wanted = file
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    if until(2000, || ui.shows(&wanted)) {
        Ok(())
    } else {
        Err(format!("{label} does not show {wanted:?}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_option_is_chosen_only_when_it_is_the_one_meant() {
        let places = ["Austin, Texas", "Austin, Minnesota", "Houston, Texas"];
        assert_eq!(meant(&places, "austin,  texas"), Some(0));
        assert_eq!(meant(&places, "Austin, Texas, United States"), Some(0));
        assert_eq!(meant(&places, "Austin"), None);
        assert_eq!(
            meant(
                &["Austin, Texas, USA", "Austin, Minnesota, USA"],
                "Austin, Texas"
            ),
            Some(0)
        );
        assert_eq!(meant(&["Yes", "No"], "Not applicable"), None);
        assert_eq!(meant(&["Yes", "Yes, with sponsorship"], "Yes"), Some(0));
        assert_eq!(
            meant(
                &["I have a disability", "I do not have a disability"],
                "have a disability"
            ),
            None
        );
        assert_eq!(meant(&[], "x"), None);
    }

    #[test]
    fn dates_are_year_first_and_possible() {
        assert_eq!(date("2027-02-01"), Some([2027, 2, 1]));
        for wrong in ["02/01/2027", "2027-13-01", "27-02-01", "2027-02", "soon"] {
            assert_eq!(date(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_page_may_format_a_phone_number_but_nothing_else() {
        assert!(took("5125550147", "(512) 555-0147"));
        assert!(took("a\nb", "a\r\nb"));
        assert!(!took("5125550147", "(512) 555-014"));
        assert!(!took("8", "80"));
        assert!(!took("1.5", "15"));
        assert!(!took("O'Neil", "ONeil"));
        assert!(!took("Ada", "ada"));
        assert!(!took("", "x"));
    }
}
