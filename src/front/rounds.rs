//! Loops. Each round has an empty conversation, and the ledger, not the model,
//! remembers what is finished.
//!
//! In a list of addresses, one round acts while the next is already open in a
//! window of its own and being thought about. Its plan waits at the door: only
//! one round at a time is let through to the mouse and keyboard.

use std::collections::VecDeque;

use super::*;
use crate::home::{Ledger, Past};

/// Rounds under way at once: the one acting and the one thinking.
const ABREAST: usize = 2;

/// A round whose page is open, or opening, but which may not act yet.
struct Ahead {
    pilot: Pilot,
    item: String,
    words: String,
    window: Option<isize>,
    /// It needs the front no longer: its window is up, or never will be.
    settled: bool,
    told: bool,
    /// How many things the user has said to it since it was told.
    added: u32,
    /// What its Claude has said so far, for when its time comes.
    heard: VecDeque<Event>,
}

impl Ahead {
    fn hear(&mut self, event: Event) {
        match event {
            Event::Placed(_, window) => {
                self.window = Some(window);
                self.settled = true;
            }
            Event::Opened(_, view) => {
                self.settled = true;
                self.told = true;
                let task = with_page(&self.words, view);
                self.pilot
                    .say(json!({"type": "user", "message": {"role": "user", "content": task}}));
            }
            other => self.heard.push_back(other),
        }
    }
}

impl Event {
    fn from(&self) -> Option<u32> {
        match self {
            Event::Claude(number, _)
            | Event::ClaudeGone(number)
            | Event::Placed(number, _)
            | Event::Opened(number, _) => Some(*number),
            _ => None,
        }
    }
}

/// Gives an event to the round ahead that it is about, or gives it back.
fn route(event: Event, line: &mut VecDeque<Ahead>) -> Option<Event> {
    let number = event.from();
    match line.iter_mut().find(|a| Some(a.pilot.number) == number) {
        Some(ahead) => {
            ahead.hear(event);
            None
        }
        None => Some(event),
    }
}

enum Prepared {
    Yes,
    /// The user stepped in meanwhile.
    Disturbed,
    /// Its window never came. Nothing has been done in it.
    Stuck,
}

struct Line {
    waiting: VecDeque<Ahead>,
    /// Processes that have started and been told nothing.
    warm: VecDeque<Pilot>,
    opened: usize,
    /// Said while a window was on its way up, and not passed on yet.
    said: VecDeque<String>,
    /// All that the user has said since the list began. It holds for every
    /// item that is still to come.
    standing: Vec<String>,
}

/// The task for an item, with what the user has said since.
fn with_standing(words: String, standing: &[String]) -> String {
    if standing.is_empty() {
        return words;
    }
    format!(
        "{words}\n\n(The user has said this since the list began. It holds for this item as far as it fits; the latest wins.)\n- {}",
        standing.join("\n- ")
    )
}

impl Line {
    /// Takes in what the user says while the list is under way: it goes to the
    /// round that is acting, to the one that is planning, and to all to come.
    fn direct(&mut self, session: &mut Session, words: String) {
        crate::trace::event("directed", json!({"characters": words.chars().count()}));
        let under_way = session.busy.is_some() && DRIVING.load(SeqCst);
        match session.held.as_mut() {
            Some(task) => {
                println!("  + {words}");
                *task += &format!("\n\n(The user adds:) {words}");
            }
            None if under_way => session.add(&words),
            None => println!("  + {words}"),
        }
        for ahead in &mut self.waiting {
            if ahead.told {
                ahead.added += 1;
                let note = format!("{} more", ahead.added);
                let _ = std::fs::write(ahead.pilot.state.join("added"), note);
                let words = format!("(The user adds, while you work:) {words}");
                ahead
                    .pilot
                    .say(json!({"type": "user", "message": {"role": "user", "content": words}}));
            } else {
                ahead.words += &format!("\n\n(The user adds:) {words}");
            }
        }
        self.standing.push(words);
    }

    /// Opens the page of an item and sees its window into place.
    fn prepare(
        &mut self,
        session: &mut Session,
        events: &Receiver<Event>,
        item: String,
        words: String,
    ) -> Result<Prepared, String> {
        let hire = |session: &mut Session| session.hire().map_err(|e| e.to_string());
        let pilot = match self.warm.pop_front() {
            Some(pilot) => pilot,
            None => hire(session)?,
        };
        let write = |name: &str, text: &str| std::fs::write(pilot.state.join(name), text);
        let turn = format!("round {}", pilot.number);
        write("hold", "")
            .and_then(|()| write("turn", &turn))
            .map_err(|e| e.to_string())?;
        let page = page_of(&item).unwrap_or(&item);
        write("item", &item).map_err(|e| e.to_string())?;
        pilot.open(page, Some(self.opened), session.events.clone());
        self.opened += 1;
        self.waiting.push_back(Ahead {
            pilot,
            item,
            words,
            window: None,
            settled: false,
            told: false,
            added: 0,
            heard: VecDeque::new(),
        });
        let start = Instant::now();
        while self.waiting.back().is_some_and(|a| !a.settled) {
            if start.elapsed() > Duration::from_secs(20) {
                self.waiting.pop_back();
                return Ok(Prepared::Stuck);
            }
            let Ok(event) = events.recv_timeout(Duration::from_millis(100)) else {
                continue;
            };
            match route(event, &mut self.waiting) {
                Some(Event::TakeOver(_) | Event::Hotkey) => return Ok(Prepared::Disturbed),
                Some(Event::Typed(line)) if line.starts_with(ORDER) => {
                    // Nothing is under way that could be held: only an end counts.
                    if line[ORDER.len_utf8()..] == *"stop" {
                        return Ok(Prepared::Disturbed);
                    }
                    session.obey(&line[ORDER.len_utf8()..]);
                }
                Some(Event::Typed(words)) if ears::says_stop(&words) => {
                    return Ok(Prepared::Disturbed);
                }
                Some(Event::Typed(words)) => {
                    let words = heed_pace(&words);
                    if !words.is_empty() {
                        self.said.push_back(words.to_string());
                    }
                }
                _ => {}
            }
        }
        Ok(Prepared::Yes)
    }

    /// The next round becomes the one at the wheel. It is still held.
    fn step_up(
        &mut self,
        session: &mut Session,
    ) -> Option<(String, Option<isize>, VecDeque<Event>)> {
        let next = self.waiting.pop_front()?;
        let last = std::mem::replace(&mut session.pilot, next.pilot);
        if last.fresh {
            self.warm.push_back(last);
        }
        session.stepped_up = false;
        session.context = 0;
        session.held = (!next.told).then_some(next.words);
        session.added = next.added;
        session.total_added = next.added;
        session.last_added = self.standing.last().cloned().unwrap_or_default();
        session.turns += 1;
        session.set_off();
        Some((next.item, next.window, next.heard))
    }
}

/// Windows a round opened, which nobody has done anything in.
fn close(window: Option<isize>) {
    if let Some(window) = window {
        desktop::close(HWND(window as *mut _));
    }
}

/// The items in a list, and those that are there again with other notes.
pub fn items_of(file: &Path) -> Result<(Vec<String>, Vec<String>), String> {
    let text = home::read_text(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let (mut items, mut twice) = (Vec::<String>::new(), Vec::new());
    let lines = text.lines().map(str::trim);
    for line in lines.filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let name = home::known_as(line);
        match items.iter().find(|i| home::known_as(i) == name) {
            None => items.push(line.to_string()),
            Some(first) if first != line => twice.push(name.to_string()),
            Some(_) => {}
        }
    }
    Ok((items, twice))
}

pub fn run(session: &mut Session, events: &Receiver<Event>) -> Result<i32, String> {
    let mut line = Line {
        waiting: VecDeque::new(),
        warm: VecDeque::new(),
        opened: 0,
        said: VecDeque::new(),
        standing: Vec::new(),
    };
    let mind = session.options.mind.clone();
    let result = go_through(session, events, &mut line);
    session.options.mind = mind;
    session.spare = None;
    // However it ended, the user gets their desktop back.
    DRIVING.store(false, SeqCst);
    // Opened early and never begun: the next run opens them again.
    for ahead in line.waiting.drain(..) {
        close(ahead.window);
    }
    session.banner = None;
    session.restore();
    result
}

fn go_through(
    session: &mut Session,
    events: &Receiver<Event>,
    line: &mut Line,
) -> Result<i32, String> {
    let task = session.options.task.clone();
    let (ledger, mut items): (Ledger, VecDeque<String>) = match &session.options.each {
        Some(file) => {
            let (items, twice) = items_of(file)?;
            for item in twice {
                println!("  ! {item} is in the list twice; only the first is done");
            }
            (Ledger::beside(file), items.into())
        }
        None => {
            let rounds = session.options.repeat.unwrap_or(1);
            let ledger = Ledger::of_task(&task);
            (ledger, (1..=rounds).map(|n| format!("round {n}")).collect())
        }
    };
    let each = session.options.each.is_some();
    let mut tally: Vec<(&str, String)> = Vec::new();
    if each {
        items.retain(|item| match ledger.past(item) {
            Past::Finished => false,
            Past::Never => true,
            Past::Uncertain => {
                println!(
                    "  ? {item}: may have gone through before, so it is left for you to check"
                );
                tally.push(("uncertain", item.clone()));
                false
            }
        });
    }
    println!(
        "Mach Nine · {} to do · ledger: {}",
        items.len(),
        ledger.path().display()
    );
    let own_window = |item: &String| page_of(item).and_then(desktop::page_window).is_some();
    let abreast =
        each && !session.options.one_by_one && items.len() > 1 && items.iter().all(own_window);
    if abreast {
        // The first process is already warm: it goes to the head of the line.
        let extra = session.hire().map_err(|e| e.to_string())?;
        let first = std::mem::replace(&mut session.pilot, extra);
        line.warm.push_back(first);
        session.clear_the_desk();
    }
    let (all, mut count) = (items.len(), 0);
    let mut failures = 0;
    let mut left_open = 0;
    let mut first = true;
    let mut disturbed = false;
    // Put at the end of the list for a second try.
    let mut again = std::collections::HashSet::new();
    // What the usual mind failed at.
    let mut for_stronger = VecDeque::new();
    loop {
        if items.is_empty()
            && line.waiting.is_empty()
            && !for_stronger.is_empty()
            && let Some((model, effort)) = session.options.mind.stuck.take()
        {
            session.options.mind = Mind {
                model,
                effort,
                stuck: None,
            };
            items = std::mem::take(&mut for_stronger);
            line.warm.clear();
            session.spare = None;
            failures = 0;
        }
        let (item, window, mut heard);
        if abreast {
            DRIVING.store(true, SeqCst);
            while line.waiting.len() < ABREAST
                && !disturbed
                && let Some(item) = items.pop_front()
            {
                let words = with_standing(task.replace("{}", &item), &line.standing);
                match line.prepare(session, events, item.clone(), words)? {
                    Prepared::Yes => {}
                    Prepared::Disturbed => disturbed = true,
                    Prepared::Stuck if again.insert(item.clone()) => items.push_back(item),
                    Prepared::Stuck => {
                        println!("  failed: {item}: its window never came up");
                        let note = "its window never came up";
                        ledger
                            .write("failed", &item, note)
                            .map_err(|e| format!("cannot write the ledger: {e}"))?;
                        tally.push(("failed", item));
                    }
                }
            }
            while let Some(words) = line.said.pop_front() {
                line.direct(session, words);
            }
            if disturbed {
                println!("\nStopped. Run the same command to carry on where this left off.");
                break;
            }
            // Ready for the round after next, if there is one.
            if line.warm.is_empty() && !items.is_empty() {
                line.warm
                    .push_back(session.hire().map_err(|e| e.to_string())?);
            }
            let Some(next) = line.step_up(session) else {
                break;
            };
            (item, window, heard) = next;
            println!("\n▸ {item}");
            ledger
                .write("started", &item, "")
                .map_err(|e| format!("cannot write the ledger: {e}"))?;
            count += 1;
            session.label(count, all);
            // Only now may it touch anything.
            let _ = std::fs::remove_file(session.pilot.state.join("hold"));
        } else {
            let Some(next) = items.pop_front() else {
                break;
            };
            (item, window, heard) = (next, None, VecDeque::new());
            if !std::mem::take(&mut first) {
                session
                    .fresh_desk(!items.is_empty())
                    .map_err(|e| e.to_string())?;
            } else if !items.is_empty() {
                session.spare = Some(session.hire().map_err(|e| e.to_string())?);
            }
            println!("\n▸ {item}");
            let mut words = if each {
                task.replace("{}", &item)
            } else {
                task.clone()
            };
            if !each {
                let done = ledger.notes(60);
                if !done.is_empty() {
                    words += &format!(
                        "\n\nAlready finished in earlier rounds, do not repeat:\n{}",
                        done.join("\n")
                    );
                }
            }
            words = with_standing(words, &line.standing);
            ledger
                .write("started", &item, "")
                .map_err(|e| format!("cannot write the ledger: {e}"))?;
            count += 1;
            session.label(count, all);
            let page = each.then(|| page_of(&item)).flatten();
            let _ = std::fs::write(session.pilot.state.join("item"), &item);
            session.begin(&words, page);
        }
        let result = loop {
            let event = match heard.pop_front() {
                Some(event) => event,
                None => events.recv().map_err(|e| e.to_string())?,
            };
            let Some(event) = route(event, &mut line.waiting) else {
                continue;
            };
            let event = match event {
                Event::Typed(line) if line.starts_with(ORDER) => {
                    session.obey(&line[ORDER.len_utf8()..]);
                    if !DRIVING.load(SeqCst) && !session.paused && session.held.take().is_some() {
                        break json!({"is_error": true});
                    }
                    continue;
                }
                Event::Typed(words) if !ears::says_stop(&words) => {
                    let words = heed_pace(&words);
                    if !words.is_empty() {
                        line.direct(session, words.to_string());
                    }
                    continue;
                }
                Event::Typed(_) => {
                    session.stop(Takeover::Told);
                    if session.held.take().is_some() {
                        break json!({"is_error": true});
                    }
                    continue;
                }
                other => other,
            };
            match session.follow(event, true) {
                Ok(Some(result)) => break result,
                Ok(None) => {}
                Err(error) => {
                    println!("  ✗ {error}");
                    break json!({"is_error": true});
                }
            }
        };
        let stepped_up = session.stepped_up;
        let undisturbed = session.finish((!result.is_null()).then_some(&result));
        let pressed = session.pilot.state.join("pressed").exists();
        let outcome = session.pilot.read("outcome").unwrap_or_default();
        let (status, proof) = outcome.split_once('\t').unwrap_or(("", ""));
        // Anything short of proof, after pressing something final, is uncertain.
        let status = match status {
            "done" => "done",
            "empty" => "empty",
            _ if pressed => "uncertain",
            _ if !undisturbed => "stopped",
            "ask" => "ask",
            // The user can finish it from where it is. Another try would cost as much.
            _ if session.set_aside.is_some() => "ask",
            _ => "failed",
        };
        let note = format!("{proof} {}", session.answer);
        let note = crate::ui::clip(note.trim(), 300);
        ledger
            .write(status, &item, &note)
            .map_err(|e| format!("cannot write the ledger: {e}"))?;
        println!("  {status}: {note}");
        failures = if status == "failed" { failures + 1 } else { 0 };
        // Nothing was sent, and there is a stronger mind that has not tried: at the end
        // of the list it gets the item from the start.
        if status == "failed"
            && each
            && !stepped_up
            && failures < 3
            && let Some(stronger) = &session.options.mind.stuck
        {
            println!("  ↑ again later, with {}", mind::in_words(stronger));
            close(window);
            for_stronger.push_back(item);
            continue;
        }
        // A window still open at the end is one that needs the user.
        if status == "done" {
            close(window);
        } else {
            left_open += window.is_some() as usize;
        }
        if status == "empty" {
            break;
        }
        tally.push((status, item));
        if !undisturbed {
            println!("\nStopped. Run the same command to carry on where this left off.");
            break;
        }
        if failures == 3 {
            println!("\nThree failures in a row, so something is wrong. Stopping.");
            break;
        }
    }
    tally.extend(for_stronger.into_iter().map(|item| ("failed", item)));
    println!();
    session.tally.clear();
    for status in ["done", "ask", "uncertain", "failed", "stopped"] {
        let these: Vec<&str> = tally
            .iter()
            .filter(|(s, _)| *s == status)
            .map(|(_, i)| i.as_str())
            .collect();
        if !these.is_empty() {
            println!("{} {status}", these.len());
            let named = if status == "done" {
                String::new()
            } else {
                format!(": {}", these.join(", "))
            };
            session.tally += &format!("{} {status}{named}. ", these.len());
            if status != "done" {
                these.iter().for_each(|item| println!("  {item}"));
            }
        }
    }
    if left_open > 0 {
        println!("The windows of what is not done are still open.");
    }
    Ok(i32::from(tally.iter().any(|(s, _)| *s != "done")))
}
