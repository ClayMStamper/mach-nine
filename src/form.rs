//! Filling fields: set each one directly, read it back, and say which did not take.

use std::path::Path;
use std::thread::sleep;
use std::time::{Duration, Instant};

use serde_json::Value;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::ui::{self, Control, Named, Ui, squash};
use crate::{desktop, show};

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
    // Rich text boxes keep every other space of a run as one that does not break.
    let lines = |s: &str| {
        let s = desktop::one_line_end(s).replace('\u{a0}', " ");
        s.trim_end().to_string()
    };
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
    set(ui, id, wanted)?;
    ui.has_answered(id);
    Ok(())
}

/// Fills in whatever goes by this name on the page. The outer error means that
/// nothing does, so far.
pub fn fill_named(ui: &mut Ui, name: &str, wanted: &Value) -> Result<Outcome, String> {
    match ui.named(name) {
        Named::Control(id) => Ok(fill(ui, id, wanted)),
        Named::Question(answers) => Ok(press_answer(ui, name, &answers, wanted)),
        Named::Several => Err(format!("{name:?} fits several things: use a number")),
        Named::Nothing => Err(format!("nothing here is called {name:?}")),
    }
}

/// Yes and no as plain buttons under a question. Only their colour says which
/// is chosen, so the proof is that the right one was under the pointer.
fn press_answer(ui: &mut Ui, question: &str, answers: &[u32], wanted: &Value) -> Outcome {
    let text = match wanted {
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "yes" } else { "no" }.to_string(),
        other => other.to_string(),
    };
    let all = answers.iter().filter_map(|id| ui.controls.get(id));
    let all: Vec<Control> = all.cloned().collect();
    let choice = pick(&all, &text).cloned().ok_or_else(|| {
        format!(
            "{question:?} has no single answer {text:?} ({})",
            offered(&all, &text)
        )
    })?;
    let mut ids = answers.iter().copied();
    let id = ids.find(|id| ui.controls.get(id).is_some_and(|c| c.name == choice.name));
    let id = id.ok_or("the answer moved")?;
    show::visit(ui, &choice, &choice.name);
    // A round button tells whether it is on.
    if choice.on.is_some() {
        ui::switch(&choice);
        if !until(300, || ui::is_on(&choice) == Some(true)) {
            ui.press(&choice, Some(id))?;
            if !until(400, || ui::is_on(&choice) == Some(true)) {
                return Err(format!("{question:?}: {:?} would not stay on", choice.name));
            }
        }
    } else {
        ui.press(&choice, Some(id))?;
    }
    ui.has_answered(id);
    Ok(())
}

fn set(ui: &mut Ui, id: u32, wanted: &Value) -> Outcome {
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
    if let (Value::Array(several), "group") = (wanted, control.kind) {
        return tick(ui, &control, &label, several);
    }
    let text = match wanted {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => if *b { "yes" } else { "no" }.to_string(),
        _ => return Err(format!("{label} needs text, a number, true or false")),
    };
    match control.kind {
        "checkbox" | "radio" => switch(ui, id, &label, &text),
        "group" if Path::new(&text).is_absolute() => {
            let mut buttons = ui.choices(&control);
            buttons.retain(|c| c.kind == "button");
            // The host may have put in a file of its own that it kept from another
            // time. Its place is free only once that one is gone.
            let asks = |c: &Control| ui::takes_a_file(c) || ui::is_file_field(c);
            if !buttons.iter().any(asks)
                && let Some(old) = buttons.iter().find(|c| ui::takes_file_away(c)).cloned()
            {
                let id = ui.id_of(&old).ok_or("the button of the old file moved")?;
                ui.press(&old, Some(id))?;
                until(2500, || {
                    buttons = ui.choices(&control);
                    buttons.iter().any(asks)
                });
                buttons.retain(|c| c.kind == "button");
                ui.refresh();
            }
            // Beside it there may be others, for a file from elsewhere or none.
            if buttons.len() > 1 {
                let real = buttons.iter().any(ui::is_file_field);
                buttons.retain(|c| {
                    if real {
                        ui::is_file_field(c)
                    } else {
                        ui::takes_a_file(c)
                    }
                });
            }
            match &buttons[..] {
                [only] => {
                    let id = ui.id_of(only).ok_or("the upload button moved")?;
                    attach(ui, id, &label, &text)
                }
                _ => Err(format!("{label} has no single button for a file")),
            }
        }
        "group" => answer(ui, &control, &label, &text),
        "combobox" => choose(ui, id, &control, &label, &text),
        "button" if Path::new(&text).is_absolute() => attach(ui, id, &label, &text),
        "edit" => write(ui, id, &control, &label, &text),
        // The answers to a question that was not made out are still yes and no.
        "button"
            if ui.is_answer(id)
                || matches!(squash(&control.name).as_str(), "yes" | "no")
                    && squash(&text) == squash(&control.name) =>
        {
            let meant = squash(&text) == squash(&control.name) || text == "yes" || text == "true";
            if !meant {
                return Err(format!("{label}: press the other answer instead"));
            }
            show::visit(ui, &control, &control.name);
            ui.press(&control, Some(id))
        }
        other => Err(format!("{label} is a {other}, not a field")),
    }
}

fn write(ui: &mut Ui, id: u32, control: &Control, label: &str, text: &str) -> Outcome {
    show::visit(ui, control, text);
    let parts = ui.parts(control);
    if parts.iter().any(|p| p.name.starts_with("Year")) {
        return write_date(&parts, label, text);
    }
    ui::focus(control);
    if !control.multiline
        && ui::set_value(control, text)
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
    // A tab would leave the field, and take the rest of the text with it.
    let text = &text.replace('\t', "    ");
    let old = ui::value_now(control).unwrap_or_default();
    type_over(ui, id, text)?;
    // A long text takes a while to arrive on a busy PC. As long as there is more of it
    // each time, it is on its way. A page may also stand still with the first part of it,
    // or before it took any, and the rest must not be left to land in the next field.
    let mut last = old.clone();
    let (start, mut changed) = (Instant::now(), Instant::now());
    let patience = |last: &str| {
        Duration::from_millis(if arriving(&old, last, text) {
            2500
        } else {
            400
        })
    };
    while changed.elapsed() < patience(&last) && start.elapsed().as_secs() < 15 {
        let now = ui::value_now(control).unwrap_or_default();
        if took(text, &now) {
            return Ok(());
        }
        if now != last {
            (last, changed) = (now, Instant::now());
        }
        sleep(Duration::from_millis(15));
    }
    Err(format!(
        "{label} reads {:?} after typing {text:?}",
        ui::clip(&last, 80)
    ))
}

/// What a field holds may be on its way to the text: nothing has come of it yet, or the
/// first part has.
fn arriving(old: &str, now: &str, text: &str) -> bool {
    let plain = |s: &str| {
        let s = desktop::one_line_end(s).replace('\u{a0}', " ");
        s.trim_end().to_string()
    };
    let (old, now) = (plain(old), plain(now));
    now == old || plain(text).starts_with(&now)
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
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        2 => 28 + leap as u32,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let there = (1000..=9999).contains(&year) && (1..=12).contains(&month);
    (there && (1..=days).contains(&day)).then_some([year, month, day])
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
        desktop::type_text(&format!("{number:0digits$}"))?;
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
        ui.press(&control, Some(id))?;
        if !until(300, || ui.focused().is_some_and(|f| f.name == control.name)) {
            return Err(format!(
                "[{id}] {:?} would not take the keyboard",
                control.name
            ));
        }
    }
    desktop::press("ctrl+a")?;
    // If the window closes just now, this must not be followed into the next one
    // by a key that would replace all that it has selected there.
    sleep(Duration::from_millis(12));
    if text.is_empty() {
        desktop::press("delete")?;
    } else {
        desktop::type_text(text)?;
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
    show::visit(ui, &control, if want { "On" } else { "Off" });
    ui::switch(&control);
    if until(300, || ui::is_on(&control) == Some(want)) {
        return Ok(());
    }
    ui.press(&control, Some(id))?;
    if until(400, || ui::is_on(&control) == Some(want)) {
        Ok(())
    } else {
        Err(format!("{label} would not change"))
    }
}

/// The one option that is meant, or none if that is not certain.
fn pick<'a>(options: &'a [Control], text: &str) -> Option<&'a Control> {
    let names: Vec<&str> = options.iter().map(|o| o.name.as_str()).collect();
    let one = &options[meant(&names, text)?];
    // Two that are called the same, in two places, may not be the same.
    let apart = |other: &Control| {
        let (a, b) = (&one.rect, &other.rect);
        other.visible
            && one.visible
            && (a.bottom <= b.top || b.bottom <= a.top || a.right <= b.left || b.right <= a.left)
    };
    let same = |o: &&Control| squash(&o.name) == squash(&one.name) && apart(o);
    options.iter().find(same).is_none().then_some(one)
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
    if wanted.is_empty() {
        return None;
    }
    if let Some(exact) = names.iter().position(|n| squash(n) == wanted) {
        return Some(exact);
    }
    // "Decline to self-identify" is "Decline To Self Identify".
    let plain = |s: &str| {
        let words = s.split(|c: char| !c.is_alphanumeric());
        words
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let bare = plain(&wanted);
    if !bare.is_empty()
        && let Some(same) = only(&|name| plain(name) == bare)
    {
        return Some(same);
    }
    // "Yes" is "Yes, with sponsorship". "No" is not "Not applicable".
    let begins = |name: &str| {
        let rest = name.strip_prefix(&wanted);
        rest.is_some_and(|r| !r.starts_with(char::is_alphanumeric))
    };
    if let Some(longer) = only(&begins) {
        return Some(longer);
    }
    // Among places, "Texas" is "Texas, USA", and not "Texas City, TX, USA". Only where all
    // that begin like it are places: "Yes, now" and "Yes and later" are not.
    let answer = ["yes", "no"].contains(&bare.split(' ').next().unwrap_or(""));
    let alike: Vec<String> = names
        .iter()
        .map(|n| squash(n))
        .filter(|n| begins(n))
        .collect();
    if !answer
        && alike.iter().all(|n| n.contains(','))
        && let Some(place) = only(&|name| {
            let rest = name.strip_prefix(&wanted);
            rest.is_some_and(|r| r.starts_with(','))
        })
    {
        return Some(place);
    }
    // There are many ways of not saying, and they all say the same.
    let unsaid = |s: &str| {
        let ways = [
            "decline",
            "prefer not",
            "rather not",
            "not wish to",
            "not want to",
        ];
        ways.iter().any(|way| s.contains(way))
    };
    if unsaid(&wanted)
        && let Some(same) = only(&unsaid)
    {
        return Some(same);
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

fn offered(options: &[Control], text: &str) -> String {
    let names: Vec<&str> = options.iter().map(|o| o.name.as_str()).collect();
    let near = nearest(&names, text);
    match near.len() {
        0 => "nothing was offered".into(),
        some if some < names.len() => {
            format!(
                "offered: {}, and {} more",
                near.join(", "),
                names.len() - some
            )
        }
        _ => format!("offered: {}", near.join(", ")),
    }
}

/// A dozen of the options, those that share a word with what was wanted first.
fn nearest(names: &[&str], text: &str) -> Vec<String> {
    let text = squash(text);
    let words: Vec<&str> = text.split(' ').filter(|w| w.len() > 2).collect();
    let mut names: Vec<&str> = names.to_vec();
    names.sort_by_key(|n| !squash(n).split(' ').any(|w| words.contains(&w)));
    names.iter().take(12).map(|n| ui::clip(n, 40)).collect()
}

/// A question that takes several answers: exactly these end up ticked.
fn tick(ui: &mut Ui, group: &Control, label: &str, wanted: &[Value]) -> Outcome {
    let mut choices = ui.choices(group);
    choices.retain(|c| c.kind == "checkbox");
    let mut chosen = Vec::new();
    for text in wanted {
        let text = text.as_str().unwrap_or("");
        let choice = pick(&choices, text).ok_or_else(|| {
            format!(
                "{label} has no single choice {text:?} ({})",
                offered(&choices, text)
            )
        })?;
        chosen.push(choice.name.clone());
    }
    for choice in &choices {
        let want = chosen.contains(&choice.name);
        if ui::is_on(choice) == Some(want) {
            continue;
        }
        show::visit(ui, choice, &choice.name);
        ui::switch(choice);
        if !until(300, || ui::is_on(choice) == Some(want)) {
            ui.press(choice, None)?;
            if !until(400, || ui::is_on(choice) == Some(want)) {
                return Err(format!("{label}: {:?} would not change", choice.name));
            }
        }
    }
    Ok(())
}

/// A question with its choices, answered by the name of the choice.
fn answer(ui: &mut Ui, group: &Control, label: &str, text: &str) -> Outcome {
    let choices = ui.choices(group);
    let Some(choice) = pick(&choices, text).cloned() else {
        return Err(format!(
            "{label} has no single choice {text:?} ({})",
            offered(&choices, text)
        ));
    };
    show::visit(ui, &choice, &choice.name);
    if choice.on.is_some() {
        ui::switch(&choice);
        if until(300, || ui::is_on(&choice) == Some(true)) {
            return Ok(());
        }
    }
    ui.press(&choice, None)?;
    match choice.on {
        Some(_) if !until(400, || ui::is_on(&choice) == Some(true)) => {
            Err(format!("{label}: {:?} would not stay chosen", choice.name))
        }
        _ => Ok(()),
    }
}

fn choose(ui: &mut Ui, id: u32, control: &Control, label: &str, text: &str) -> Outcome {
    if control.closed_list {
        return choose_listed(ui, control, label, text);
    }
    if ui.wears(control, text) {
        return Ok(());
    }
    show::visit(ui, control, text);
    let before = ui.items_now();
    // One that searches needs real typing, then a choice from what it offers.
    if ui::value_now(control).is_some() {
        type_over(ui, id, search_for(text))?;
        // Too much detail finds nothing, so search for the first part alone.
        if let Some((first, _)) = text.split_once(',')
            && !until(1000, || !ui.options(&before).is_empty())
        {
            type_over(ui, id, first.trim())?;
        }
    } else {
        ui.press(control, Some(id))?;
    }
    let mut seen = Vec::new();
    let mut nearly = None;
    let mut look = |ui: &Ui| {
        seen = ui.options(&before);
        let Some(option) = pick(&seen, text) else {
            nearly = None;
            return false;
        };
        // Something that only comes close may be the first of a list that is
        // still loading, with the right one yet to come.
        let now = (option.name.clone(), seen.len());
        let settled = nearly
            .as_ref()
            .is_some_and(|(before, since): &(_, Instant)| {
                *before == now && since.elapsed() > Duration::from_millis(250)
            });
        if nearly.as_ref().is_none_or(|(before, _)| *before != now) {
            nearly = Some((now, Instant::now()));
        }
        squash(&option.name) == squash(text) || settled
    };
    // One that asks a server says so while it waits.
    // Some do not, and only a list that stays empty tells. A moment more costs less
    // than another turn.
    let found = until(2500, || look(ui))
        || ui.shows("Loading") && until(6000, || look(ui))
        || ui.options(&before).is_empty() && until(2000, || look(ui));
    let found = found || pick(&seen, text).is_some();
    if !found {
        // Nothing matched the search, so see what there is without one. Some lists have
        // nothing to say then: what the search did find is worth telling.
        let found = std::mem::take(&mut seen);
        if ui::value_now(control).is_some_and(|v| !v.is_empty()) {
            type_over(ui, id, "")?;
            until(700, || {
                seen = ui.options(&before);
                !seen.is_empty()
            });
        }
        if seen.is_empty() {
            seen = found;
        }
        // The search may be stricter than we are, about a hyphen say.
        if pick(&seen, text).is_none() {
            if (1..=12).contains(&seen.len()) {
                let names = seen.iter().map(|o| ui::clip(&o.name, 40)).collect();
                ui.lists.insert(control.name.clone(), names);
            }
            let _ = desktop::press("escape");
            return Err(format!(
                "{label} has no single option {text:?} ({})",
                offered(&seen, text)
            ));
        }
    }
    if let Some(option) = pick(&seen, text) {
        show::visit_open(option, "");
    }
    // Lists refresh as they load, and a redrawn option is a different one.
    let mut last = String::new();
    for _ in 0..4 {
        sleep(Duration::from_millis(40));
        seen = ui.options(&before);
        let Some(option) = pick(&seen, text).cloned() else {
            continue;
        };
        let name = option.name.clone();
        match ui.press(&option, None) {
            Ok(()) => {
                if until(1000, || ui.wears(control, &name)) {
                    return Ok(());
                }
                forget_search(ui, id, control);
                return Err(format!("{label} does not show {name:?} after choosing it"));
            }
            // In a frame, or over something else, the browser may go on saying that
            // it is not there. The first of what a search finds is the one that
            // Enter chooses, and whether it did is seen as always.
            Err(error)
                if seen.first().is_some_and(|o| o.name == name)
                    && ui::value_now(control).is_some_and(|v| !v.is_empty())
                    // Some say that the focus is on the option they would choose.
                    && ui.focused().is_some_and(|f| {
                        ui.same(&f, control)
                            || ui.same(&f, &option)
                            || f.kind == "item" && f.name == name
                    }) =>
            {
                last = error;
                desktop::press("enter")?;
                if until(1000, || ui.wears(control, &name)) {
                    // Its list may stay, or come back, over the next question.
                    if !until(150, || ui.options(&before).is_empty()) {
                        desktop::press("escape")?;
                        until(400, || ui.options(&before).is_empty());
                        if !ui.wears(control, &name) {
                            break;
                        }
                    }
                    return Ok(());
                }
                break;
            }
            Err(error) => last = error,
        }
    }
    let _ = desktop::press("escape");
    forget_search(ui, id, control);
    Err(format!("{label}: {last}"))
}

/// What to type to find an answer in a list: all of it but the last letter. The
/// whole of it would look like the answer in the field before it is one.
fn search_for(text: &str) -> &str {
    match text.char_indices().next_back() {
        Some((last, _)) if text.chars().count() > 4 => &text[..last],
        _ => text,
    }
}

/// Takes back what was typed to search a list that then was not chosen from. Left
/// there, it would look like an answer to everyone but the page.
fn forget_search(ui: &mut Ui, id: u32, control: &Control) {
    if ui::value_now(control).is_some_and(|v| !v.is_empty()) {
        let _ = type_over(ui, id, "");
    }
}

/// A plain drop-down: open it, find the one option that is meant, choose it.
fn choose_listed(ui: &mut Ui, control: &Control, label: &str, text: &str) -> Outcome {
    let shows = |name: &str| ui::value_now(control).is_some_and(|v| squash(&v) == squash(name));
    if shows(text) {
        return Ok(());
    }
    show::visit(ui, control, text);
    if !control.visible {
        ui::scroll_to(control);
    }
    ui::focus(control);
    let page = unsafe { GetForegroundWindow() };
    let before = ui.items_now();
    desktop::press("alt+down")?;
    let mut options = Vec::new();
    until(800, || {
        options = ui.options(&before);
        !options.is_empty()
    });
    let Some(option) = pick(&options, text).cloned() else {
        desktop::press("escape")?;
        return Err(format!(
            "{label} has no single option {text:?} ({})",
            offered(&options, text)
        ));
    };
    show::visit_open(&option, "");
    // Selecting it through accessibility reports success and changes nothing;
    // the keyboard is what the page listens to.
    let place = options
        .iter()
        .position(|o| o.name == option.name)
        .unwrap_or(0);
    let press = |key: &str| {
        // An open list may be a window of its own, but never another program's.
        let front = unsafe { GetForegroundWindow() };
        if front != page && desktop::process(front) != desktop::process(page) {
            let program = desktop::program(front);
            return Err(format!("{label}: {program} came to the front"));
        }
        desktop::press(key)
    };
    press("home")?;
    for _ in 0..place {
        press("down")?;
    }
    press("enter")?;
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
    let path = &path.replace('/', "\\");
    let file = Path::new(path);
    if !file.is_file() {
        return Err(format!("{label}: there is no file {path:?}"));
    }
    let short = file.file_name().unwrap_or_default().to_string_lossy();
    let page = unsafe { GetForegroundWindow() };
    let dialog = || {
        let front = unsafe { GetForegroundWindow() };
        front != page && desktop::class(front) == "#32770"
    };
    // The field itself is often hidden behind a button or a label of the page's own
    // making, or drawn over by one. It opens the dialog when it is told to.
    let field = ui.find_again(id)?;
    let told = ui::is_file_field(&field) && {
        show::visit(ui, &field, &short);
        ui::invoke(&field) && until(2500, dialog)
    };
    if !told {
        let id = ui.button_behind(id).unwrap_or(id);
        let button = ui.find_again(id)?;
        show::visit(ui, &button, &short);
        ui.press(&button, Some(id))?;
        if !until(5000, dialog) {
            return Err(format!("{label} did not open a file dialog"));
        }
    }
    let mut name = None;
    until(4000, || {
        name = ui.box_named("File name");
        name.is_some()
    });
    let name = name.ok_or("the file dialog has no name box")?;
    show::visit_open(&name, &short);
    ui::focus(&name);
    ui::set_value(&name, path);
    if !until(500, || ui::value_now(&name).as_deref() == Some(path)) {
        let _ = desktop::press("escape");
        return Err(format!("{label}: the file dialog would not take the path"));
    }
    let window = unsafe { GetForegroundWindow() };
    // Its list of suggestions can swallow an Enter. Asking the dialog itself is
    // sooner, and cannot reach the page behind it.
    desktop::accept(window);
    let mut closed = false;
    for _ in 0..3 {
        closed = until(1300, || !dialog());
        if closed {
            break;
        }
        desktop::accept(window);
    }
    if !closed {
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
        // The start of a word is another word.
        assert_eq!(meant(&["Not applicable", "Yes"], "No"), None);
        assert_eq!(meant(&["10+ years"], "1"), None);
        assert_eq!(meant(&["1-3 years", "10+ years"], "1"), Some(0));
        // Nothing means nothing, even when there is only one to choose.
        assert_eq!(meant(&["Yes"], ""), None);
        assert_eq!(meant(&["Yes"], " - "), None);
        let gender = ["Male", "Decline To Self Identify"];
        assert_eq!(meant(&gender, "Decline to self-identify"), Some(1));
        // Punctuation alone may be all that tells two apart: then it is neither.
        assert_eq!(meant(&["C", "C#", "C++"], "c-"), None);
        for way in [
            "Decline to say",
            "Prefer not to say",
            "I do not wish to answer",
        ] {
            assert_eq!(meant(&["Male", "Decline To Self Identify"], way), Some(1));
        }
        // Not when there are two, nor when it was not asked for.
        let two = ["Decline to say", "I prefer not to answer", "Male"];
        assert_eq!(meant(&two, "Rather not"), None);
        assert_eq!(meant(&["Yes", "I prefer not to answer"], "No"), None);
        assert_eq!(meant(&["C", "C#", "C++"], "C#"), Some(1));
    }

    #[test]
    fn a_place_goes_before_those_that_begin_like_it() {
        let texas = ["Texas City, TX, USA", "Texas, USA", "Texarkana, TX, USA"];
        assert_eq!(meant(&texas, "Texas"), Some(1));
        assert_eq!(meant(&["Paris, TX, USA", "Paris, France"], "Paris"), None);
        // Not where it is no place, or may be none.
        let ways = ["Yes, with sponsorship", "Yes and no, it depends"];
        assert_eq!(meant(&ways, "Yes"), None);
        assert_eq!(meant(&["Texas, USA", "Texas or nearby"], "Texas"), None);
    }

    #[test]
    fn a_text_is_on_its_way_until_something_else_is_there() {
        let text = "I've always\n\nenjoyed it";
        for now in ["", "old", "I'v", "I've always\r\n", "I've\u{a0}always"] {
            assert!(arriving("old", now, text), "{now:?}");
        }
        for now in ["oldI'v", "I've  ", "x", "I've always been"] {
            assert_eq!(arriving("old", now, text), now == "I've  ", "{now:?}");
        }
    }

    #[test]
    fn the_order_of_a_list_never_decides_what_is_chosen() {
        let words = [
            "Yes",
            "No",
            "Yes, with sponsorship",
            "Not applicable",
            "Austin, Texas",
            "Austin, Minnesota",
            "Austin, Texas, USA",
            "1-3 years",
            "10+ years",
            "C",
            "C#",
            "C++",
            "",
            "Decline to self-identify",
        ];
        crate::chance::often(4000, |c| {
            let mut names: Vec<&str> = words.iter().copied().filter(|_| c.below(2) == 0).collect();
            let wanted = if c.below(3) == 0 {
                c.text(4)
            } else {
                c.one(&words).to_string()
            };
            let first = meant(&names, &wanted).map(|i| names[i]);
            names.reverse();
            assert_eq!(
                meant(&names, &wanted).map(|i| names[i]),
                first,
                "{wanted:?} of {names:?}"
            );
            // What is there word for word is always it.
            if !wanted.trim().is_empty() && names.contains(&wanted.as_str()) {
                assert_eq!(first, Some(wanted.as_str()));
            }
            // And no is never yes.
            let says = |s: &str, word: &str| {
                squash(s)
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|w| w == word)
            };
            if let Some(first) = first {
                assert!(
                    !(says(&wanted, "yes") && says(first, "no"))
                        && !(says(&wanted, "no") && says(first, "yes"))
                );
            }
        });
    }

    #[test]
    fn what_a_field_holds_is_only_ever_forgiven_its_line_ends() {
        crate::chance::often(4000, |c| {
            let (a, b) = (c.text(6), c.text(6));
            assert!(took(&a, &a), "{a:?}");
            if took(&a, &b) {
                let bare = |s: &str| {
                    s.chars()
                        .filter(|c| c.is_alphanumeric())
                        .collect::<String>()
                };
                assert_eq!(bare(&a), bare(&b), "{a:?} {b:?}");
            }
        });
    }

    #[test]
    fn what_is_offered_starts_with_what_comes_close() {
        let near = nearest(
            &["Male", "Female", "Decline To Self Identify"],
            "Decline to say",
        );
        assert_eq!(near[0], "Decline To Self Identify");
        assert_eq!(near.len(), 3);
    }

    #[test]
    fn dates_are_year_first_and_possible() {
        assert_eq!(date("2027-02-01"), Some([2027, 2, 1]));
        assert_eq!(date(" 2028-02-29 "), Some([2028, 2, 29]));
        for wrong in [
            "2027-02-29",
            "2100-02-29",
            "2027-04-31",
            "2027-00-10",
            "2027-01-00",
            "12027-01-01",
            "",
            "02/01/2027",
            "2027-13-01",
            "27-02-01",
            "2027-02",
            "soon",
        ] {
            assert_eq!(date(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_page_may_format_a_phone_number_but_nothing_else() {
        assert!(took("5125550147", "(512) 555-0147"));
        assert!(took("a\nb", "a\r\nb") && took("a\nb", "a\rb"));
        assert!(took("two  spaces", "two \u{a0}spaces"));
        assert!(!took("two  spaces", "two spaces"));
        assert!(!took("5125550147", "(512) 555-014"));
        assert!(!took("8", "80"));
        assert!(!took("1.5", "15"));
        assert!(!took("O'Neil", "ONeil"));
        assert!(!took("Ada", "ada"));
        assert!(!took("", "x"));
    }
}
