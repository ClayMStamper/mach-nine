//! The show: what the user sees of the work. A pointer that goes from field to
//! field, a frame around the one it is at, what is being done there, and a list
//! of what has been done and what comes next.
//!
//! It is only a show. It has a thread of its own, is told what happens in passing,
//! and nothing waits for it or asks it anything: if it fails, the work goes on.
//! Nor does it ask other programs anything. A browser that is asked where a field is
//! answers slower to those who are about to press it, and sometimes wrongly.
//! Its windows let every click through and are left out of the model's pictures. None
//! ever lies across what is being pressed: even see-through and with a hole in it, one
//! window there made a browser take half as long again.
//! Slowing down is the other half, and is done by the hands themselves: see `pace`.

use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{POINT, RECT};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::UI::Accessibility::IUIAutomationElement;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::paint::{Canvas, Color, Pane, Weight};
use crate::ui::{Control, Ui, clip};
use crate::{pace, trace};

/// What one step takes at full speed, near enough. At half speed each takes two
/// of these or twice its own time, whichever is longer, and so on.
const BEAT: Duration = Duration::from_millis(85);
/// Nobody needs a page that loads slowly to load more slowly yet.
const MOST_OWN: Duration = Duration::from_millis(800);
/// How long the pointer takes to its next place when nothing waits for it.
const FLIGHT: Duration = Duration::from_millis(130);

/// The automation interfaces may be used from any thread.
struct Across<T>(T);
unsafe impl<T> Send for Across<T> {}

enum Cue {
    /// What the coming steps are, each with a key to find it by.
    Plan(String, Vec<(String, String)>),
    Start(String, String),
    /// The pointer goes to something here, in this time, to do this.
    Visit(RECT, String, Duration),
    /// It has moved, or the page has.
    Moved(RECT),
    /// A press, right where the real cursor is.
    Press(i32, i32),
    End(bool),
    /// What is going on when no step is.
    Note(String),
}

static STAGE: OnceLock<Option<Mutex<Sender<Cue>>>> = OnceLock::new();
/// When the step under way began, and how much of it was only for show.
static STEP: Mutex<Option<(Instant, Duration)>> = Mutex::new(None);
/// What was visited last. Browsers scroll by themselves to what is filled in.
static AT: Mutex<Option<Across<IUIAutomationElement>>> = Mutex::new(None);

fn lock<T>(shared: &'static Mutex<T>) -> std::sync::MutexGuard<'static, T> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

fn is_on() -> bool {
    STAGE.get().is_some_and(Option::is_some)
}

/// Opens the stage for the tool server. Nothing else puts on a show.
pub fn open(state: Option<PathBuf>) {
    STAGE.get_or_init(|| {
        if std::env::var("MACH9_SHOW").is_ok_and(|v| v == "0") {
            return None;
        }
        let (tell, told) = channel();
        std::thread::spawn(move || play(&told, state));
        Some(Mutex::new(tell))
    });
}

fn cue(cue: Cue) {
    if let Some(Some(stage)) = STAGE.get() {
        let _ = stage.lock().unwrap_or_else(|e| e.into_inner()).send(cue);
    }
}

/// Whether there is anybody to slow down for.
fn slowed() -> Option<u32> {
    STAGE.get()?.as_ref()?;
    Some(pace::now()).filter(|p| *p < pace::FULL)
}

fn stretched(time: Duration, percent: u32) -> Duration {
    time * pace::FULL / percent.max(1)
}

/// What is about to be done, in order.
pub fn plan(place: String, steps: Vec<(String, String)>) {
    cue(Cue::Plan(place, steps));
}

/// A step begins. `label` is only needed if it was not in the plan.
pub fn start(key: &str, label: &str) {
    finish_beat();
    cue(Cue::Start(key.into(), label.into()));
}

pub fn end(well: bool) {
    // Asked by the hands themselves, between one thing and the next.
    if let Some(at) = lock(&AT).take()
        && let Ok(rect) = unsafe { at.0.CurrentBoundingRectangle() }
    {
        cue(Cue::Moved(rect));
    }
    cue(Cue::End(well));
}

pub fn note(text: &str) {
    cue(Cue::Note(text.into()));
}

pub fn press() {
    let mut at = POINT::default();
    if unsafe { GetCursorPos(&mut at) }.is_ok() {
        cue(Cue::Press(at.x, at.y));
    }
}

/// The real cursor is there now. Below full speed it rests a moment before the
/// press, as a hand does, and the page can show that it is under the pointer.
pub fn arrive() {
    if slowed().is_some() {
        std::thread::sleep(Duration::from_millis(80));
    }
}

/// A question is up, and all waits for its answer.
pub fn ask() {
    cue(Cue::Note("Waiting for your answer".into()));
}

/// Takes the user along to a control that is about to be used. Below full speed
/// the page scrolls to it first, and the pointer has arrived when this returns.
/// Never call it between aiming and pressing.
pub fn visit(ui: &Ui, control: &Control, what: &str) {
    go_to(Some(ui), control, what);
}

/// The same for something in an open list, which scrolling could close.
pub fn visit_open(control: &Control, what: &str) {
    go_to(None, control, what);
}

fn go_to(ui: Option<&Ui>, control: &Control, what: &str) {
    if !is_on() {
        return;
    }
    finish_beat();
    let begun = Instant::now();
    let lead = slowed().map(|percent| stretched(BEAT, percent) * 9 / 20);
    let what = if control.password { "" } else { what };
    let over = lead.unwrap_or(FLIGHT);
    *lock(&AT) = Some(Across(control.handle.clone()));
    cue(Cue::Visit(control.rect, clip(what, 60), over));
    if let Some(lead) = lead {
        trace::time("shown", || {
            if let Some(ui) = ui {
                ui.ease_into_view(control, lead, &mut |rect| cue(Cue::Moved(rect)));
            }
            pace::hold(lead.saturating_sub(begun.elapsed()));
        });
    }
    *lock(&STEP) = Some((Instant::now(), begun.elapsed()));
}

/// Gives the step before its full time, now that it is known how long it took.
pub fn finish_beat() {
    let Some((begun, lead)) = lock(&STEP).take() else {
        return;
    };
    let Some(percent) = slowed() else {
        return;
    };
    let own = begun.elapsed().clamp(BEAT, MOST_OWN);
    let whole = stretched(own, percent);
    let rest = whole.saturating_sub(lead + begun.elapsed());
    if !rest.is_zero() {
        trace::time("shown", || pace::hold(rest));
    }
}

// ---------------------------------------------------------------- the stage

const NIGHT: Color = Color(0x14, 0x17, 0x1f, 236);
const LINE: Color = Color(0xff, 0xff, 0xff, 26);
const WHITE: Color = Color(0xf4, 0xf5, 0xf8, 255);
const DIM: Color = Color(0x9a, 0xa1, 0xb1, 255);
const AMBER: Color = Color(0xff, 0x8a, 0x3d, 255);
const GREEN: Color = Color(0x43, 0xc5, 0x7c, 255);
const RED: Color = Color(0xf0, 0x55, 0x55, 255);

#[derive(Clone, Copy, PartialEq, Debug)]
enum State {
    Waiting,
    Now,
    Done,
    Failed,
}

#[derive(Clone, Debug)]
struct Entry {
    key: String,
    label: String,
    detail: String,
    state: State,
}

/// What has been done and what comes next, in the order it happens.
#[derive(Default)]
struct Journey {
    entries: Vec<Entry>,
}

impl Journey {
    /// What was still to come belonged to a plan that is over.
    fn plan(&mut self, steps: Vec<(String, String)>) {
        self.entries.retain(|e| e.state != State::Waiting);
        let gone = self.entries.len().saturating_sub(40);
        self.entries.drain(..gone);
        self.entries
            .extend(steps.into_iter().map(|(key, label)| Entry {
                key,
                label,
                detail: String::new(),
                state: State::Waiting,
            }));
    }

    /// The one that begins moves up to where the work is.
    fn start(&mut self, key: &str, label: &str) {
        self.end(true);
        let first = self.entries.iter().position(|e| e.state == State::Waiting);
        let first = first.unwrap_or(self.entries.len());
        let found = self.entries[first..].iter().position(|e| e.key == key);
        let mut entry = match found {
            Some(at) => self.entries.remove(first + at),
            None => Entry {
                key: key.into(),
                label: label.into(),
                detail: String::new(),
                state: State::Now,
            },
        };
        entry.state = State::Now;
        self.entries.insert(first, entry);
    }

    fn now(&mut self) -> Option<&mut Entry> {
        self.entries.iter_mut().find(|e| e.state == State::Now)
    }

    fn end(&mut self, well: bool) {
        if let Some(entry) = self.now() {
            entry.state = if well { State::Done } else { State::Failed };
        }
    }

    /// The part around the present that fits, and how many come after it.
    fn part(&self, rows: usize) -> (&[Entry], usize) {
        let ahead = |e: &Entry| e.state == State::Waiting;
        let next = self.entries.iter().position(ahead);
        let next = next.unwrap_or(self.entries.len());
        let coming = (self.entries.len() - next).min(rows * 2 / 5);
        let from = (next + coming).saturating_sub(rows);
        let to = (from + rows).min(self.entries.len());
        (&self.entries[from..to], self.entries.len() - to)
    }
}

struct Stage {
    state: Option<PathBuf>,
    journey: Journey,
    place: String,
    note: String,
    percent: u32,
    /// Where the pointer is on its way.
    from: (f32, f32),
    to: (f32, f32),
    set_off: Instant,
    flight: Duration,
    /// What it is at, while it is.
    there: bool,
    rect: RECT,
    what: String,
    ended: Option<(Instant, bool)>,
    pressed: Option<Instant>,
    /// When anything was last to be seen, or none while the stage is empty.
    lit: bool,
    checked: Instant,
    stale: bool,
    left: bool,
    hand: Pane,
    /// The four sides of a frame.
    sides: [Pane; 4],
    tag: Pane,
    panel: Pane,
    drawn: (RECT, State, String),
}

fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Where in a control the pointer rests: the middle, but near the beginning of a
/// long field, where the writing starts.
fn spot(r: RECT, scale: f32) -> (f32, f32) {
    let (width, height) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    (
        r.left as f32 + (width / 2.0).min(120.0 * scale),
        r.top as f32 + (height / 2.0).min(60.0 * scale),
    )
}

fn play(cues: &Receiver<Cue>, state: Option<PathBuf>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Ok(first) = cues.recv() else {
        return;
    };
    let mut at = POINT::default();
    let _ = unsafe { GetCursorPos(&mut at) };
    let at = (at.x as f32, at.y as f32);
    let sides = [Pane::new(), Pane::new(), Pane::new(), Pane::new()];
    let [Some(top), Some(bottom), Some(left), Some(right)] = sides else {
        return;
    };
    let (Some(panel), Some(tag), Some(hand)) = (Pane::new(), Pane::new(), Pane::new()) else {
        return;
    };
    let now = Instant::now();
    let mut stage = Stage {
        state,
        journey: Journey::default(),
        place: String::new(),
        note: String::new(),
        percent: pace::now(),
        from: at,
        to: at,
        set_off: now,
        flight: Duration::ZERO,
        there: false,
        rect: RECT::default(),
        what: String::new(),
        ended: None,
        pressed: None,
        lit: false,
        checked: now,
        stale: true,
        left: false,
        hand,
        sides: [top, bottom, left, right],
        tag,
        panel,
        drawn: (RECT::default(), State::Waiting, String::new()),
    };
    stage.take(first);
    loop {
        let wait = if !stage.lit {
            Duration::from_secs(3600)
        } else if stage.moves() {
            Duration::from_millis(14)
        } else {
            Duration::from_millis(50)
        };
        match cues.recv_timeout(wait) {
            Ok(cue) => stage.take(cue),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        while let Ok(cue) = cues.try_recv() {
            stage.take(cue);
        }
        crate::paint::pump();
        stage.draw();
    }
}

impl Stage {
    fn panes(&mut self) -> [&mut Pane; 7] {
        let [a, b, c, d] = &mut self.sides;
        [a, b, c, d, &mut self.panel, &mut self.tag, &mut self.hand]
    }

    fn moves(&self) -> bool {
        self.set_off.elapsed() < self.flight
            || self.pressed.is_some_and(|p| p.elapsed() < RIPPLE)
            || self.ended.is_some_and(|(e, _)| e.elapsed() < FADE)
    }

    fn at(&self) -> (f32, f32) {
        let t = self.set_off.elapsed().as_secs_f32() / self.flight.as_secs_f32().max(0.001);
        let t = ease(t);
        // Slightly curved, as a hand moves.
        let (dx, dy) = (self.to.0 - self.from.0, self.to.1 - self.from.1);
        let bend = (t * (1.0 - t)) * 0.18;
        (
            self.from.0 + dx * t - dy * bend,
            self.from.1 + dy * t + dx * bend,
        )
    }

    fn go(&mut self, to: (f32, f32), over: Duration) {
        self.from = self.at();
        self.to = to;
        self.set_off = Instant::now();
        self.flight = over;
    }

    fn take(&mut self, cue: Cue) {
        if !self.lit {
            self.lit = true;
            self.checked = Instant::now();
            for pane in self.panes() {
                pane.forget();
            }
        }
        self.stale |= !matches!(cue, Cue::Moved(_));
        match cue {
            Cue::Plan(place, steps) => {
                self.place = place;
                self.note.clear();
                self.journey.plan(steps);
            }
            Cue::Start(key, label) => {
                self.note.clear();
                self.journey.start(&key, &label);
            }
            Cue::Visit(rect, what, over) => {
                self.there = true;
                self.rect = rect;
                self.ended = None;
                if let Some(entry) = self.journey.now()
                    && !what.is_empty()
                {
                    entry.detail = what.clone();
                }
                self.what = what;
                self.go(spot(rect, self.scale()), over);
                for pane in self.panes() {
                    pane.raise();
                }
            }
            Cue::Moved(rect) => {
                if rect != self.rect && self.there {
                    self.rect = rect;
                    let to = spot(rect, self.scale());
                    if self.set_off.elapsed() < self.flight {
                        // Still on its way: only the goal moves.
                        self.to = to;
                    } else if self.pressed.is_none_or(|p| p.elapsed() > RIPPLE) {
                        self.go(to, Duration::from_millis(60));
                    }
                }
            }
            Cue::Press(x, y) => {
                self.pressed = Some(Instant::now());
                self.go((x as f32, y as f32), Duration::from_millis(60));
            }
            Cue::End(well) => {
                self.journey.end(well);
                self.ended = Some((Instant::now(), well));
            }
            Cue::Note(text) => self.note = text,
        }
    }

    fn scale(&self) -> f32 {
        crate::paint::scale_at(self.to.0 as i32, self.to.1 as i32)
    }

    /// The front end takes `turn` away to stop us, and leaves `rest` when a round
    /// is over. Either way there is nothing left to see.
    fn over(&self) -> bool {
        let Some(dir) = &self.state else {
            return false;
        };
        !dir.join("turn").exists() || dir.join("rest").exists()
    }

    fn draw(&mut self) {
        if !self.lit {
            return;
        }
        if self.checked.elapsed() > Duration::from_millis(100) {
            self.checked = Instant::now();
            if self.over() {
                self.lit = false;
                self.there = false;
                self.journey = Journey::default();
                for pane in self.panes() {
                    pane.hide();
                }
                return;
            }
            let percent = pace::now();
            self.stale |= percent != self.percent;
            self.percent = percent;
        }
        let scale = self.scale();
        if self.ended.is_some_and(|(e, _)| e.elapsed() > FADE) {
            self.there = false;
        }
        self.draw_frame(scale);
        self.draw_hand(scale);
        if std::mem::take(&mut self.stale) {
            self.draw_panel(scale);
        }
    }

    fn draw_frame(&mut self, scale: f32) {
        let state = match self.ended {
            None => State::Now,
            Some((_, true)) => State::Done,
            Some((_, false)) => State::Failed,
        };
        let monitor = crate::paint::monitor_at(self.to.0 as i32, self.to.1 as i32);
        let r = self.rect;
        let there = self.there
            && r.right > r.left
            && r.bottom > r.top
            && r.left < monitor.right
            && r.right > monitor.left
            && r.top < monitor.bottom
            && r.bottom > monitor.top;
        if !there {
            self.sides.iter().for_each(Pane::hide);
            self.tag.hide();
            self.drawn.0 = RECT::default();
            return;
        }
        let fade = self.ended.map_or(1.0, |(e, _)| {
            1.0 - ease(e.elapsed().as_secs_f32() / FADE.as_secs_f32())
        });
        self.sides.iter_mut().for_each(|s| s.set_opacity(fade));
        self.tag.set_opacity(fade);
        if self.drawn == (r, state, self.what.clone()) {
            return;
        }
        self.drawn = (r, state, self.what.clone());
        let color = color_of(state);
        let gap = (6.0 * scale) as i32;
        // What reaches past the screen is not worth painting.
        let left = r.left.max(monitor.left) - gap;
        let top = r.top.max(monitor.top) - gap;
        let right = r.right.min(monitor.right) + gap;
        let bottom = r.bottom.min(monitor.bottom) + gap;
        let mut canvas = Canvas::new(right - left, bottom - top);
        let (w, h) = (canvas.width as f32, canvas.height as f32);
        let round = 6.0 * scale;
        let glow = Color(color.0, color.1, color.2, 60);
        canvas.outline((0.5, 0.5, w - 0.5, h - 0.5), round, 5.0 * scale, glow);
        let inside = 1.5 * scale;
        let inner = (inside, inside, w - inside, h - inside);
        canvas.outline(inner, round - inside, 2.5 * scale, color);
        // As wide as the round corners, but never as far in as the field.
        let (w, h) = (canvas.width, canvas.height);
        let deep = gap.min(h / 2);
        let strips = [
            (0, 0, w, deep),
            (0, h - deep, w, deep),
            (0, deep, gap, h - 2 * deep),
            (w - gap, deep, gap, h - 2 * deep),
        ];
        for (side, (x, y, w, h)) in self.sides.iter_mut().zip(strips) {
            side.put(&canvas.part(x, y, w, h), left + x, top + y);
        }
        if self.what.is_empty() {
            self.tag.hide();
            return;
        }
        let size = 14.0 * scale;
        let (pad, high) = (10.0 * scale, 28.0 * scale);
        let wide = Canvas::measure(&self.what, size, Weight::Bold) + 2.0 * pad;
        let wide = wide.min(420.0 * scale);
        let mut canvas = Canvas::new(wide.ceil() as i32, high.ceil() as i32);
        canvas.fill((0.0, 0.0, wide, high), 7.0 * scale, color);
        let within = (pad, 0.0, wide - pad, high);
        canvas.text(
            &self.what,
            within,
            size,
            Weight::Bold,
            Color(0x14, 0x17, 0x1f, 255),
        );
        // Names stand above a field or to its left, so this goes to the far end.
        // Beside something small are its neighbours, so there it goes below.
        let near = (3.0 * scale) as i32;
        let below = bottom + near;
        let above = top - canvas.height - near;
        let (x, y) = if right - left > canvas.width + (180.0 * scale) as i32 {
            let y = if above < monitor.top { below } else { above };
            (right - canvas.width, y)
        } else if below + canvas.height <= monitor.bottom {
            (left, below)
        } else {
            (left, above)
        };
        let x = x.min(monitor.right - canvas.width).max(monitor.left);
        let y = y.min(monitor.bottom - canvas.height).max(monitor.top);
        self.tag.put(&canvas, x, y);
    }

    fn draw_hand(&mut self, scale: f32) {
        // Just beside the spot it points at, which stays free.
        let beside = 4.0 * scale;
        let (x, y) = self.at();
        let place = ((x + beside).round() as i32, (y + beside).round() as i32);
        let pressed = self.pressed.map(|p| p.elapsed()).filter(|e| *e < RIPPLE);
        if pressed.is_none() && self.pressed.take().is_none() && self.hand.drawn() {
            self.hand.move_to(place.0, place.1);
            return;
        }
        // It gives a little when it presses, and lights up.
        let t = pressed.map_or(1.0, |p| p.as_secs_f32() / RIPPLE.as_secs_f32());
        let give = (1.0 - t) * (t * 9.0).cos().abs();
        let size = scale * (1.0 - 0.22 * give);
        let edge = 3.0 * scale;
        let whole = |n: f32| (n * scale + 2.0 * edge).ceil() as i32;
        let mut canvas = Canvas::new(whole(16.0), whole(24.6));
        let shape = [
            (0.0, 0.0),
            (0.0, 21.0),
            (5.2, 16.4),
            (8.8, 24.4),
            (12.6, 22.7),
            (9.1, 15.0),
            (15.8, 14.6),
        ];
        let shape = shape.map(|(x, y)| (edge + x * size, edge + y * size));
        canvas.polygon(&shape, 2.2 * scale, Color(0x14, 0x17, 0x1f, 255));
        canvas.polygon(&shape, 0.0, AMBER);
        if give > 0.0 {
            let light = (170.0 * give) as u8;
            canvas.polygon(&shape, 0.0, Color(255, 255, 255, light));
        }
        self.hand.put(&canvas, place.0, place.1);
    }

    fn draw_panel(&mut self, scale: f32) {
        const ROWS: usize = 10;
        let s = |n: f32| n * scale;
        let (rows, more) = self.journey.part(ROWS);
        let (width, pad, row) = (s(330.0), s(16.0), s(25.0));
        let head = s(58.0);
        let foot = s(34.0);
        let height = head + rows.len() as f32 * row + foot;
        let mut canvas = Canvas::new(width.ceil() as i32, height.ceil() as i32);
        canvas.fill((0.0, 0.0, width, height), s(12.0), NIGHT);
        canvas.outline((0.0, 0.0, width, height), s(12.0), s(1.0), LINE);
        let right = width - pad;
        let speed = pace::tell(self.percent);
        let wide = Canvas::measure(&speed, s(13.0), Weight::Bold);
        let top = (pad, s(10.0), right - wide - s(8.0), s(32.0));
        canvas.text("Mach Nine", top, s(15.0), Weight::Bold, WHITE);
        let speed_at = (right - wide - s(2.0), s(10.0), right + s(2.0), s(32.0));
        canvas.text(&speed, speed_at, s(13.0), Weight::Bold, AMBER);
        let under = (pad, s(31.0), right, s(50.0));
        canvas.text(&self.place, under, s(12.0), Weight::Plain, DIM);
        for (i, entry) in rows.iter().enumerate() {
            let y = head + i as f32 * row;
            let color = color_of(entry.state);
            if entry.state == State::Now {
                let band = (s(8.0), y, width - s(8.0), y + row);
                canvas.fill(band, s(6.0), Color(AMBER.0, AMBER.1, AMBER.2, 40));
            }
            let (cx, cy, r) = (pad + s(6.0), y + row / 2.0, s(5.0));
            let dot = (cx - r, cy - r, cx + r, cy + r);
            match entry.state {
                State::Done => {
                    canvas.stroke((cx - r, cy), (cx - r * 0.25, cy + r * 0.75), s(2.2), color);
                    canvas.stroke(
                        (cx - r * 0.25, cy + r * 0.75),
                        (cx + r, cy - r * 0.7),
                        s(2.2),
                        color,
                    );
                }
                State::Failed => {
                    let q = r * 0.75;
                    canvas.stroke((cx - q, cy - q), (cx + q, cy + q), s(2.2), color);
                    canvas.stroke((cx - q, cy + q), (cx + q, cy - q), s(2.2), color);
                }
                State::Now => canvas.fill(dot, r, color),
                State::Waiting => canvas.outline(dot, r, s(1.4), DIM),
            }
            let ink = if entry.state == State::Waiting {
                DIM
            } else {
                WHITE
            };
            let weight = if entry.state == State::Now {
                Weight::Bold
            } else {
                Weight::Plain
            };
            let from = pad + s(20.0);
            let whole = right - from;
            let mut label = Canvas::measure(&entry.label, s(13.0), weight) + s(3.0);
            if !entry.detail.is_empty() {
                label = label.min(whole * 0.6);
                let detail = (from + label + s(8.0), y, right, y + row);
                canvas.text(&entry.detail, detail, s(12.0), Weight::Plain, DIM);
            }
            let label = (from, y, from + label.min(whole), y + row);
            canvas.text(&entry.label, label, s(13.0), weight, ink);
        }
        let y = height - foot;
        let last = (pad, y, right, height - s(4.0));
        let (text, color) = if !self.note.is_empty() {
            (self.note.clone(), AMBER)
        } else if more > 0 {
            (format!("and {more} more to come"), DIM)
        } else {
            ("Move the mouse or press Esc twice to stop".into(), DIM)
        };
        canvas.text(&text, last, s(12.0), Weight::Plain, color);
        // In a corner, and in the other one if the work is there.
        let m = crate::paint::monitor_at(self.to.0 as i32, self.to.1 as i32);
        let (gap, below) = (s(18.0) as i32, s(64.0) as i32);
        let y = m.bottom - canvas.height - below;
        let x_of = |left: bool| {
            if left {
                m.left + gap
            } else {
                m.right - canvas.width - gap
            }
        };
        let covers = |left: bool| {
            let (x, r) = (x_of(left), self.rect);
            self.there
                && r.left < x + canvas.width
                && r.right > x
                && r.bottom > y
                && r.top < y + canvas.height
        };
        if covers(self.left) && !covers(!self.left) {
            self.left = !self.left;
        }
        self.panel.put(&canvas, x_of(self.left), y);
    }
}

const RIPPLE: Duration = Duration::from_millis(320);
const FADE: Duration = Duration::from_millis(380);

fn color_of(state: State) -> Color {
    match state {
        State::Waiting => DIM,
        State::Now => AMBER,
        State::Done => GREEN,
        State::Failed => RED,
    }
}

/// One line for a step, as a person would put it. Never what is typed: that is
/// only shown where it goes, once it is known not to be a secret.
pub fn label_of(step: &serde_json::Value, named: impl Fn(&str) -> Option<String>) -> String {
    let text = step["text"].as_str().unwrap_or("");
    let el = match &step["el"] {
        serde_json::Value::String(name) => named(name).or(Some(name.clone())),
        serde_json::Value::Number(number) => named(&number.to_string()),
        _ => None,
    };
    let on = |verb: &str| match &el {
        Some(name) => format!("{verb} {}", clip(name, 50)),
        None => verb.to_string(),
    };
    match step["do"].as_str().unwrap_or("?") {
        "click" => on("Press"),
        "double_click" => on("Double-click"),
        "right_click" => on("Right-click"),
        "drag" => on("Drag"),
        "type" => on("Type"),
        "scroll" => "Scroll".into(),
        "key" => format!("Press {}", clip(text, 30)),
        "open" => {
            let bare = text.split_once("://").map_or(text, |(_, rest)| rest);
            format!("Open {}", clip(bare.trim_start_matches("www."), 50))
        }
        "focus" => format!("Go to {}", clip(text, 50)),
        "read" => "Read what is there".into(),
        "wait" if text.is_empty() => "Wait until it is ready".into(),
        "wait" => {
            let first = text.split(" | ").next().unwrap_or(text);
            format!("Wait for “{}”", clip(first, 40))
        }
        "point" => "Point it out".into(),
        "remember" => "Keep a preference".into(),
        "finish" => "Check the result".into(),
        other => other.replace('_', " "),
    }
}

/// All steps of a call, with every field of a form as a step of its own.
pub fn steps_of(
    steps: &[serde_json::Value],
    named: impl Fn(&str) -> Option<String>,
) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (at, step) in steps.iter().enumerate() {
        match step["fields"].as_object().filter(|_| step["do"] == "fill") {
            Some(fields) => out.extend(fields.keys().map(|key| {
                let name = named(key).unwrap_or_else(|| key.clone());
                (format!("{at}/{key}"), clip(&name, 60))
            })),
            None => out.push((at.to_string(), label_of(step, &named))),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn states(j: &Journey) -> Vec<(String, State)> {
        let each = j.entries.iter();
        each.map(|e| (e.label.clone(), e.state)).collect()
    }

    #[test]
    fn the_journey_goes_in_the_order_it_happens() {
        let mut j = Journey::default();
        let step = |k: &str| (k.to_string(), k.to_uppercase());
        j.plan(vec![step("a"), step("b"), step("c")]);
        j.start("b", "");
        j.start("a", "");
        j.end(false);
        j.start("x", "Unplanned");
        let s = |l: &str, s| (l.to_string(), s);
        assert_eq!(
            states(&j),
            [
                s("B", State::Done),
                s("A", State::Failed),
                s("Unplanned", State::Now),
                s("C", State::Waiting)
            ]
        );
        j.end(true);
        j.plan(vec![step("d")]);
        assert_eq!(states(&j).last(), Some(&s("D", State::Waiting)));
        assert!(!states(&j).contains(&s("C", State::Waiting)));
    }

    #[test]
    fn the_present_is_always_in_the_part_that_shows() {
        crate::chance::often(2000, |c| {
            let (all, at) = (1 + c.below(60), c.below(60));
            let mut j = Journey::default();
            j.plan((0..all).map(|i| (i.to_string(), i.to_string())).collect());
            for i in 0..=at.min(all - 1) {
                j.start(&i.to_string(), "");
            }
            let (rows, more) = j.part(10);
            assert!(rows.len() <= 10);
            assert!(rows.iter().any(|e| e.state == State::Now));
            assert!(more == 0 || rows.len() == 10);
        });
    }

    #[test]
    fn what_is_typed_is_not_in_the_plan() {
        let steps = [
            json!({"do": "fill", "fields": {"[3]": "secret1", "Email": "secret2"}}),
            json!({"do": "type", "el": 4, "text": "secret3"}),
            json!({"do": "click", "el": "Next"}),
            json!({"do": "open", "text": "https://www.example.test/jobs"}),
            json!({"do": "wait", "text": "Thank you | Received"}),
            json!({"nonsense": 1}),
        ];
        let named = |key: &str| (key == "[3]" || key == "4").then(|| "Phone".to_string());
        let plan = steps_of(&steps, named);
        let labels: Vec<&str> = plan.iter().map(|(_, l)| l.as_str()).collect();
        assert!(!labels.concat().contains("secret"), "{labels:?}");
        assert_eq!(
            labels[1..],
            [
                "Phone",
                "Type Phone",
                "Press Next",
                "Open example.test/jobs",
                "Wait for “Thank you”",
                "?"
            ]
            .map(|l| l)[..]
        );
    }

    #[test]
    fn half_speed_is_twice_the_time() {
        assert_eq!(stretched(BEAT, 50), BEAT * 2);
        assert_eq!(stretched(BEAT, 25), BEAT * 4);
        assert_eq!(stretched(BEAT, 100), BEAT);
    }
}
