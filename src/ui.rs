//! What is on screen, as words: controls that keep one number for life, text,
//! and views that say only what changed.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::thread::sleep;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, SAFEARRAY};
use windows::Win32::System::Ole::{SafeArrayAccessData, SafeArrayGetUBound, SafeArrayUnaccessData};
use windows::Win32::System::Variant::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows::core::{BSTR, Result};

use crate::desktop;

/// A view longer than this is trimmed; `find` reaches the rest.
const MAX_VIEW: usize = 9000;

const PROPERTIES: &[UIA_PROPERTY_ID] = &[
    UIA_RuntimeIdPropertyId,
    UIA_NamePropertyId,
    UIA_ControlTypePropertyId,
    UIA_BoundingRectanglePropertyId,
    UIA_IsOffscreenPropertyId,
    UIA_IsPasswordPropertyId,
    UIA_IsEnabledPropertyId,
    UIA_HasKeyboardFocusPropertyId,
    UIA_ValueValuePropertyId,
    UIA_ValueIsReadOnlyPropertyId,
    UIA_IsValuePatternAvailablePropertyId,
    UIA_ToggleToggleStatePropertyId,
    UIA_IsTogglePatternAvailablePropertyId,
    UIA_SelectionItemIsSelectedPropertyId,
    UIA_IsSelectionItemPatternAvailablePropertyId,
    UIA_AriaPropertiesPropertyId,
];

#[derive(Clone)]
pub struct Control {
    pub handle: IUIAutomationElement,
    pub kind: &'static str,
    pub name: String,
    pub value: String,
    pub rect: RECT,
    pub visible: bool,
    pub enabled: bool,
    pub focused: bool,
    pub password: bool,
    pub required: bool,
    pub invalid: bool,
    /// More than one line. It may be a rich text box, which shows what is set
    /// directly but never tells its page, so these are always typed into.
    pub multiline: bool,
    /// A plain drop-down: it takes only values it already has.
    pub closed_list: bool,
    /// For things that can be on or off.
    pub on: Option<bool>,
}

impl Control {
    pub fn center(&self) -> (i32, i32) {
        (
            (self.rect.left + self.rect.right) / 2,
            (self.rect.top + self.rect.bottom) / 2,
        )
    }

    pub fn is_field(&self) -> bool {
        matches!(
            self.kind,
            "edit" | "combobox" | "checkbox" | "radio" | "slider"
        )
    }

    fn describe(&self, full: bool) -> String {
        let mut line = format!(
            "{} {:?}",
            self.kind,
            clip(&self.name, if full { 300 } else { 90 })
        );
        if self.password {
            line += " (password)";
        } else if !self.value.is_empty() && (full || !matches!(self.kind, "link" | "document")) {
            line += &format!(" ={:?}", clip(&self.value, if full { 400 } else { 90 }));
        }
        match self.on {
            Some(true) => line += " (on)",
            Some(false) if self.kind != "tab" && self.kind != "item" => line += " (off)",
            _ => {}
        }
        for (flag, word) in [
            (!self.enabled, " (disabled)"),
            (self.required && self.value.is_empty(), " (required)"),
            (self.invalid, " (invalid)"),
            (self.focused, " (focused)"),
            (!self.visible, " (off screen)"),
        ] {
            if flag {
                line += word;
            }
        }
        line
    }
}

fn kind_of(control: i32) -> Option<&'static str> {
    #[allow(non_upper_case_globals)] // Windows names its constants this way
    Some(match UIA_CONTROLTYPE_ID(control) {
        UIA_ButtonControlTypeId | UIA_SplitButtonControlTypeId => "button",
        UIA_CheckBoxControlTypeId => "checkbox",
        UIA_ComboBoxControlTypeId => "combobox",
        UIA_EditControlTypeId => "edit",
        UIA_SpinnerControlTypeId => "spinner",
        UIA_HyperlinkControlTypeId => "link",
        UIA_ListItemControlTypeId | UIA_DataItemControlTypeId => "item",
        UIA_MenuItemControlTypeId => "menuitem",
        UIA_RadioButtonControlTypeId => "radio",
        UIA_TabItemControlTypeId => "tab",
        UIA_TreeItemControlTypeId => "treeitem",
        UIA_DocumentControlTypeId => "document",
        UIA_SliderControlTypeId => "slider",
        UIA_GroupControlTypeId => "group",
        UIA_TextControlTypeId => "text",
        UIA_ProgressBarControlTypeId => "progress",
        UIA_StatusBarControlTypeId => "status",
        _ => return None,
    })
}

fn mark(control: &Control) -> u64 {
    mark_of(control.kind, &control.name)
}

fn mark_of(kind: &str, name: &str) -> u64 {
    let mut hash = DefaultHasher::new();
    (kind, name).hash(&mut hash);
    hash.finish()
}

/// One of several pages that share a window.
#[derive(Clone)]
pub struct Tab {
    pub window: HWND,
    pub name: String,
    pub control: Control,
}

/// Buttons of the window itself, not of what is in it.
const FRAME: &[&str] = &["minimize", "maximize", "restore", "close"];

/// The last sentence of a run of text, which is what the controls after it are about.
fn tail(text: &str) -> &str {
    let text = text.trim();
    let body = text.trim_end_matches(['?', '*', '.', '!', ' ']);
    let start = [". ", "! ", "? ", "* "]
        .iter()
        .filter_map(|end| body.rfind(end).map(|at| at + end.len()))
        .max();
    &text[start.unwrap_or(0)..]
}

/// A question in plain text, and the buttons that answer it.
struct Asked {
    question: String,
    /// The small print between the two, if there is any.
    about: String,
    /// Marked as one that has to be answered.
    starred: bool,
    answers: Vec<u32>,
}

impl Asked {
    fn asks(&self) -> bool {
        self.starred || self.question.ends_with(['?', '*'])
    }
}

/// A question without the marks at its end, which some leave out.
fn bare_question(text: &str) -> &str {
    text.trim_end_matches(['?', '*', '✱', ' '])
}

/// Only their order says what belongs together. The star of a field that has to
/// be filled in may be a text of its own, and small print may follow it: the
/// question is what stands before the star.
fn questions_in(order: &[Line], is_button: impl Fn(u32) -> bool) -> Vec<Asked> {
    let mut out: Vec<Asked> = Vec::new();
    let mut asking = false;
    for line in order {
        match line {
            Line::Text(text) => {
                let open = out.last_mut().filter(|q| asking && q.answers.is_empty());
                if matches!(text.trim(), "*" | "(required)" | "Required") {
                    if let Some(last) = open {
                        last.starred = true;
                    }
                    continue;
                }
                if let Some(last) = open.filter(|q| q.starred) {
                    last.about = squash(tail(text));
                    continue;
                }
                out.push(Asked {
                    question: squash(tail(text)),
                    about: String::new(),
                    starred: false,
                    answers: Vec::new(),
                });
                asking = true;
            }
            Line::Control(id) => {
                asking &= is_button(*id);
                if asking && let Some(last) = out.last_mut() {
                    last.answers.push(*id);
                }
            }
        }
    }
    out.retain(|q| (2..=8).contains(&q.answers.len()));
    out
}

/// What a name on the screen turned out to stand for.
#[derive(Debug, PartialEq)]
pub enum Named {
    Control(u32),
    /// A question in plain text, answered by one of the buttons after it.
    Question(Vec<u32>),
    Several,
    Nothing,
}

/// What fits, in order. What is on screen has first claim on the room, and
/// what is scrolled out of sight shares the rest, from the end nearest to it.
fn within(lines: &[(bool, String)], most: usize) -> (String, Vec<bool>) {
    let mut room = most;
    let mut keep = vec![false; lines.len()];
    let mut claim = |i: usize| {
        if lines[i].1.len() <= room {
            room -= lines[i].1.len();
            keep[i] = true;
        }
    };
    (0..lines.len())
        .filter(|&i| lines[i].0)
        .for_each(&mut claim);
    let first = lines.iter().position(|l| l.0).unwrap_or(0);
    let last = lines.iter().rposition(|l| l.0).unwrap_or(0);
    let mut unseen: Vec<usize> = (0..lines.len()).filter(|&i| !lines[i].0).collect();
    // Below the fold comes before what was already scrolled past.
    unseen.sort_by_key(|&i| {
        if i > last {
            i - last
        } else {
            lines.len() + i.abs_diff(first)
        }
    });
    unseen.into_iter().for_each(&mut claim);
    let out = lines
        .iter()
        .zip(&keep)
        .filter(|(_, k)| **k)
        .map(|(l, _)| l.1.as_str())
        .collect();
    (out, keep)
}

fn words(controls: &[(Vec<i32>, Control)]) -> String {
    let mut all = String::new();
    for (_, c) in controls {
        all += &c.name;
        all.push(' ');
        if c.kind != "document" && !c.password {
            all += &c.value;
            all.push(' ');
        }
    }
    squash(&all)
}

fn says_busy(control: &Control) -> bool {
    let name = squash(&control.name);
    let word = [
        "loading",
        "please wait",
        "submitting",
        "processing",
        "uploading",
        "saving",
    ]
    .iter()
    .any(|w| name.starts_with(w));
    // A finished progress bar may stay on the page.
    word && name.len() < 40 || control.kind == "progress" && !control.value.starts_with("100")
}

#[derive(Clone)]
enum Line {
    Control(u32),
    Text(String),
}

/// One reading of the foreground window.
struct Reading {
    window: isize,
    lines: Vec<Line>,
    /// Web address of the page, when there is one.
    address: String,
}

/// What the model has already been told, so it need not be told again.
struct Told {
    window: isize,
    controls: HashMap<u32, String>,
    texts: HashSet<String>,
}

/// How long any window has to say what tabs it has.
const MOST_FOR_TABS: Duration = Duration::from_millis(1200);

fn lock<T>(shared: &std::sync::Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(|e| e.into_inner())
}

fn fetch(
    cache: &IUIAutomationCacheRequest,
    root: &IUIAutomationElement,
    which: &IUIAutomationCondition,
) -> Result<Vec<(Vec<i32>, Control)>> {
    let mut out = Vec::new();
    unsafe {
        let found = root.FindAllBuildCache(TreeScope_Descendants, which, cache)?;
        for i in 0..found.Length()? {
            let element = found.GetElement(i)?;
            if let Some(control) = read(&element) {
                out.push((ints(&element, UIA_RuntimeIdPropertyId), control));
            }
        }
    }
    Ok(out)
}

/// The tabs of a window itself, which are not those that a page in it draws.
fn tabs(uia: &IUIAutomation, cache: &IUIAutomationCacheRequest, window: HWND) -> Vec<Tab> {
    let find = || unsafe {
        let root = uia.ElementFromHandle(window)?;
        let kind = number(UIA_TabItemControlTypeId.0);
        let which = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &kind)?;
        let found = fetch(cache, &root, &which)?;
        let walker = uia.RawViewWalker()?;
        let in_page = |control: &Control| {
            let mut above = control.handle.clone();
            for _ in 0..12 {
                let Ok(parent) = walker.GetParentElement(&above) else {
                    return false;
                };
                let kind = parent.CurrentControlType();
                if kind.is_ok_and(|k| k == UIA_DocumentControlTypeId) {
                    return true;
                }
                above = parent;
            }
            false
        };
        // Tabs that are level with one another are in the same strip.
        let mut strips: HashMap<(i32, i32), bool> = HashMap::new();
        let mut tabs = Vec::new();
        for (_, control) in found {
            let level = (control.rect.top, control.rect.bottom);
            let page = *strips.entry(level).or_insert_with(|| in_page(&control));
            if !page && !control.name.trim().is_empty() {
                tabs.push(control);
            }
        }
        Result::Ok(tabs)
    };
    let tabs = find().unwrap_or_default().into_iter();
    tabs.map(|control| Tab {
        window,
        name: control.name.clone(),
        control,
    })
    .collect()
}

pub struct Ui {
    /// A window to read although another is in front. None means the front.
    pub eyes: Option<HWND>,
    uia: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    wanted: IUIAutomationCondition,
    /// The same, but only what is on screen now. A long chat has thousands of
    /// controls scrolled out of sight.
    in_sight: IUIAutomationCondition,
    /// Only what lists are made of.
    items: IUIAutomationCondition,
    numbers: HashMap<Vec<i32>, u32>,
    /// What is on screen now, by number.
    pub controls: HashMap<u32, Control>,
    /// Everything ever numbered: a control may come back from behind a dialog.
    known: HashMap<u32, Control>,
    told: Option<Told>,
    /// Marks of every control and question the model has ever been told of.
    aware: HashSet<u64>,
    /// Controls the model has given a value.
    answered: HashSet<u32>,
    /// What some drop-downs offer, by name, learned by asking for what they do not.
    pub lists: HashMap<String, Vec<String>>,
    /// The latest reading, in order.
    order: Vec<Line>,
    /// Marks of everything visible at the last reading.
    seen: HashSet<u64>,
    /// The same with everything scrolled out of sight.
    held: HashSet<u64>,
    /// How many pieces of text were in sight, besides the title.
    texts: usize,
    pub address: String,
    /// Where the page is in its window, if there is one.
    page: Option<RECT>,
    /// Tabs found when last looked for, in any window.
    pub tabs_seen: Vec<Tab>,
    /// Windows that have been asked for their tabs and have not answered yet.
    unanswered: std::sync::Arc<std::sync::Mutex<HashSet<isize>>>,
    /// Tell only of the page, and nothing of the browser around it.
    pub page_only: bool,
    /// The last thing aimed at could not be proved: its frame gives no answer.
    pub misled: bool,
}

impl Ui {
    pub fn new() -> Result<Self> {
        unsafe {
            // Windows waits 20 s for a program that does not answer, such as one
            // that is closing. Nothing worth reading takes that long.
            let patient: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)?;
            let _ = patient.SetConnectionTimeout(1500);
            let _ = patient.SetTransactionTimeout(5000);
            let uia: IUIAutomation = windows::core::Interface::cast(&patient)?;
            let cache = uia.CreateCacheRequest()?;
            for property in PROPERTIES {
                cache.AddProperty(*property)?;
            }
            // Filtering at the source is far quicker than fetching everything.
            let types = [
                UIA_ButtonControlTypeId,
                UIA_SplitButtonControlTypeId,
                UIA_CheckBoxControlTypeId,
                UIA_ComboBoxControlTypeId,
                UIA_EditControlTypeId,
                UIA_SpinnerControlTypeId,
                UIA_HyperlinkControlTypeId,
                UIA_ListItemControlTypeId,
                UIA_DataItemControlTypeId,
                UIA_MenuItemControlTypeId,
                UIA_RadioButtonControlTypeId,
                UIA_TabItemControlTypeId,
                UIA_TreeItemControlTypeId,
                UIA_DocumentControlTypeId,
                UIA_SliderControlTypeId,
                UIA_GroupControlTypeId,
                UIA_TextControlTypeId,
                UIA_ProgressBarControlTypeId,
                UIA_StatusBarControlTypeId,
            ];
            let conditions = types
                .iter()
                .map(|t| {
                    let value = number(t.0);
                    uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &value)
                        .map(Some)
                })
                .collect::<Result<Vec<_>>>()?;
            let wanted = uia.CreateOrConditionFromNativeArray(&conditions)?;
            let shown =
                uia.CreatePropertyCondition(UIA_IsOffscreenPropertyId, &VARIANT::from(false))?;
            let in_sight = uia.CreateAndCondition(&wanted, &shown)?;
            let item = number(UIA_ListItemControlTypeId.0);
            let items = uia.CreatePropertyCondition(UIA_ControlTypePropertyId, &item)?;
            Ok(Ui {
                eyes: None,
                items,
                uia,
                cache,
                wanted,
                in_sight,
                numbers: HashMap::new(),
                controls: HashMap::new(),
                known: HashMap::new(),
                told: None,
                aware: HashSet::new(),
                answered: HashSet::new(),
                lists: HashMap::new(),
                order: Vec::new(),
                seen: HashSet::new(),
                held: HashSet::new(),
                texts: 0,
                address: String::new(),
                page: None,
                tabs_seen: Vec::new(),
                unanswered: Default::default(),
                page_only: false,
                misled: false,
            })
        }
    }

    pub fn window(&self) -> HWND {
        self.eyes
            .unwrap_or_else(|| unsafe { GetForegroundWindow() })
    }

    /// Whether another window that was there all along has taken the place of
    /// the one this step is for.
    pub fn lost(&self) -> bool {
        self.is_other(self.window())
    }

    fn is_other(&self, front: HWND) -> bool {
        self.eyes.is_none() && desktop::is_elsewhere(front)
    }

    // ------------------------------------------------------------ reading

    fn fetch(
        &self,
        root: &IUIAutomationElement,
        which: &IUIAutomationCondition,
    ) -> Result<Vec<(Vec<i32>, Control)>> {
        fetch(&self.cache, root, which)
    }

    /// Everything in the foreground window and the menus it has open.
    fn gather(&self) -> (HWND, Vec<(Vec<i32>, Control)>) {
        crate::trace::time("gather", || self.gather_now(&self.wanted))
    }

    /// Only what is on screen, which is all that waiting needs.
    fn glance(&self) -> (HWND, Vec<(Vec<i32>, Control)>) {
        crate::trace::time("glance", || self.gather_now(&self.in_sight))
    }

    fn gather_now(&self, which: &IUIAutomationCondition) -> (HWND, Vec<(Vec<i32>, Control)>) {
        let window = self.window();
        if self.is_other(window) {
            return (window, Vec::new());
        }
        let mut all = Vec::new();
        let fetch = |root: HWND| {
            let element = unsafe { self.uia.ElementFromHandle(root) };
            element
                .and_then(|e| self.fetch(&e, which))
                .unwrap_or_default()
        };
        // In the middle of a redraw Windows may answer with nothing at all.
        // That is a failure to look, not an empty screen. A page without a list
        // open, though, is nothing special.
        let tries = if which == &self.items { 1 } else { 8 };
        for _ in 0..tries {
            all = fetch(window);
            if !all.is_empty() || tries == 1 {
                break;
            }
            sleep(Duration::from_millis(40));
        }
        for popup in desktop::popups(window) {
            all.extend(fetch(popup));
        }
        (window, all)
    }

    fn number_for(&mut self, key: Vec<i32>, control: &Control) -> u32 {
        // Some programs give no identity; what it is and where will have to do.
        let key = if key.is_empty() {
            let mut stand_in = vec![-1, control.rect.left, control.rect.top];
            stand_in.extend(control.name.encode_utf16().take(12).map(i32::from));
            stand_in
        } else {
            key
        };
        let next = self.numbers.len() as u32 + 1;
        *self.numbers.entry(key).or_insert(next)
    }

    fn read_window(&mut self, everything: bool) -> Reading {
        let (window, found) = self.gather();
        let mut lines: Vec<Line> = Vec::new();
        let mut address = String::new();
        let mut page = None;
        let mut in_form = false;
        let mut recent: Vec<(RECT, String)> = Vec::new();
        let mut text = String::new();
        self.controls.clear();
        self.seen = found
            .iter()
            .filter(|(_, c)| c.visible)
            .map(|(_, c)| mark(c))
            .collect();
        self.held = found.iter().map(|(_, c)| mark(c)).collect();
        let title = squash(&desktop::title(window));
        self.texts = found
            .iter()
            .filter(|(_, c)| c.visible && c.kind == "text" && !squash(&c.name).is_empty())
            .filter(|(_, c)| !title.contains(&squash(&c.name)))
            .count();
        for (key, control) in found {
            if control.kind == "document" {
                if address.is_empty() && control.value.contains("://") {
                    address = control.value.clone();
                    page = Some(control.rect);
                }
                continue;
            }
            if control.kind == "text" {
                let inside = recent
                    .iter()
                    .any(|(r, n)| contains(r, &control.rect) && n.contains(control.name.trim()));
                if (control.visible || everything) && !inside && !control.name.trim().is_empty() {
                    if text.len() > 300 {
                        lines.push(Line::Text(std::mem::take(&mut text)));
                    }
                    if !text.is_empty() {
                        text.push(' ');
                    }
                    text += control.name.trim();
                }
                continue;
            }
            // Cells and bullets are only containers for text unless selectable.
            if (control.kind == "item" && control.on.is_none())
                || (matches!(control.kind, "group" | "status") && control.name.trim().is_empty())
            {
                continue;
            }
            in_form |= control.is_field();
            let reachable = control.visible
                || everything
                || control.is_field()
                || (in_form && matches!(control.kind, "button" | "group"));
            if !reachable {
                continue;
            }
            // A label is already told as its field's name.
            if let Some(rest) = text.strip_suffix(control.name.trim()) {
                text = rest.trim_end().to_string();
            }
            if !text.is_empty() {
                lines.push(Line::Text(std::mem::take(&mut text)));
            }
            recent.push((control.rect, control.name.clone()));
            if recent.len() > 4 {
                recent.remove(0);
            }
            let id = self.number_for(key, &control);
            self.known.insert(id, control.clone());
            self.controls.insert(id, control);
            lines.push(Line::Control(id));
        }
        if !text.is_empty() {
            lines.push(Line::Text(text));
        }
        self.address = address.clone();
        self.page = page;
        self.order = lines.clone();
        Reading {
            window: window.0 as isize,
            lines,
            address,
        }
    }

    /// Whether the window says too little in words to be worked by them alone.
    /// The frame around it (close, minimize, an address bar) does not count.
    pub fn sparse(&self) -> bool {
        let controls = self.controls.values().filter(|c| {
            let name = squash(&c.name);
            !name.is_empty() && name != "address and search bar" && !FRAME.contains(&name.as_str())
        });
        !self.seen.is_empty() && controls.count() + self.texts < 3
    }

    /// Whether the page has anything to fill in, the browser's own bar aside.
    pub fn has_form(&self) -> bool {
        self.controls.values().any(|c| {
            let size = (c.rect.right - c.rect.left).min(c.rect.bottom - c.rect.top);
            c.is_field() && size > 2 && !self.is_around_page(c)
        })
    }

    /// Pairs of Yes and No buttons of which neither is on, by the first of each.
    pub fn open_pairs(&self) -> Vec<u32> {
        let ids: Vec<u32> = self
            .order
            .iter()
            .filter_map(|line| match line {
                Line::Control(id) => Some(*id),
                Line::Text(_) => None,
            })
            .collect();
        let off = |id: u32, name: &str| {
            let c = &self.controls[&id];
            c.kind == "button" && c.enabled && c.on == Some(false) && squash(&c.name) == name
        };
        ids.windows(2)
            .filter(|two| off(two[0], "yes") && off(two[1], "no"))
            .map(|two| two[0])
            .collect()
    }

    /// Whether there is any text in sight, besides the title.
    pub fn says_something(&self) -> bool {
        self.texts > 0
    }

    /// Refreshes the controls without telling the model anything.
    pub fn refresh(&mut self) {
        self.read_window(false);
    }

    /// The host of a web page, or the program's name.
    pub fn place(&self) -> String {
        match host(&self.address) {
            Some(host) => host,
            None => desktop::program(self.window()),
        }
    }

    // ------------------------------------------------------------ telling

    /// Describes the screen: in full the first time, then only what changed.
    pub fn view(&mut self, full: bool, find: Option<&str>) -> String {
        let before = std::mem::take(&mut self.held);
        let mut reading = self.read_window(find.is_some());
        // What replaced a long form may have come up above where it was scrolled to.
        if self.sparse() && find.is_none() {
            reading = self.read_window(true);
        }
        let title = desktop::title(HWND(reading.window as *mut _));
        let mut header = format!("window: {title}\n");
        if let Some(host) = host(&reading.address) {
            header += &format!("site: {host}\n");
        }
        if let Some(query) = find {
            return header + &self.matching(&reading, query);
        }
        let controls: HashMap<u32, String> = reading
            .lines
            .iter()
            .filter_map(|l| match l {
                Line::Control(id) => Some((*id, self.controls[id].describe(false))),
                Line::Text(_) => None,
            })
            .collect();
        let texts: HashSet<String> = reading
            .lines
            .iter()
            .filter_map(|l| match l {
                Line::Text(t) => Some(t.clone()),
                Line::Control(_) => None,
            })
            .collect();
        if self.page_only {
            // What the browser has around the page is the same for every page.
            reading.lines.retain(|line| match line {
                Line::Control(id) => !self.is_around_page(&self.controls[id]),
                Line::Text(_) => true,
            });
        }
        let (whole, mut listed) = self.whole(&reading);
        let mut said = whole.clone();
        if let Some(told) = self
            .told
            .as_ref()
            .filter(|t| !full && t.window == reading.window)
        {
            let changes = changes(told, &reading, &controls);
            // A page that was replaced is clearer told afresh.
            if changes.len() < whole.len() * 2 / 3 {
                said = changes;
                listed = controls.keys().copied().collect();
            }
        }
        // Much went and nothing came: what came may be out of sight.
        if said != whole && said.contains("gone: ") && !said.contains("\n+ ") {
            let all = self.gather().1;
            let new = all.iter().map(|(_, c)| c).filter(|c| {
                !c.visible
                    && c.kind == "text"
                    && c.name.trim().len() > 12
                    && !before.contains(&mark(c))
            });
            for text in new.take(5) {
                said += &format!("+ (out of sight) {:?}\n", clip(&text.name, 300));
            }
        }
        if said == whole && !self.page_only {
            let others: Vec<String> = desktop::windows()
                .into_iter()
                .filter(|(w, _)| w.0 as isize != reading.window)
                .map(|(_, t)| clip(&t, 50))
                .take(12)
                .collect();
            header += &format!("other windows: {}\n", others.join(" | "));
        }
        for id in listed {
            self.aware.insert(mark(&self.controls[&id]));
        }
        for asked in self.questions() {
            self.aware.insert(mark_of("question", &asked.question));
        }
        self.told = Some(Told {
            window: reading.window,
            controls,
            texts,
        });
        header + &said
    }

    /// The screen in full, and which controls that mentions.
    fn whole(&self, reading: &Reading) -> (String, HashSet<u32>) {
        let tabs = reading
            .lines
            .iter()
            .filter(|l| matches!(l, Line::Control(id) if self.controls[id].kind == "tab"))
            .count();
        let mut lines: Vec<(bool, String)> = Vec::new();
        let mut ids: Vec<Option<u32>> = Vec::new();
        let mut hidden = 0;
        let mut last_name = String::new();
        for line in &reading.lines {
            let in_sight = match line {
                Line::Text(_) => true,
                Line::Control(id) => self.controls[id].visible,
            };
            let mut listed = None;
            let line = match line {
                Line::Text(text) => format!("{:?}\n", clip(text, 400)),
                Line::Control(id) => {
                    listed = Some(*id);
                    let c = &self.controls[id];
                    // A long tab strip, and the little buttons that hang off a
                    // named row ("Pin X", "More options for X"), are noise.
                    let extra_tab = c.kind == "tab" && tabs > 8 && c.on != Some(true);
                    let accessory = c.kind == "button"
                        && last_name.len() > 3
                        && c.name.len() > last_name.len()
                        && c.name.contains(&last_name);
                    if c.kind != "button" {
                        last_name = c.name.clone();
                    }
                    if extra_tab || accessory {
                        hidden += 1;
                        continue;
                    }
                    format!("[{id}] {}\n", c.describe(false))
                }
            };
            lines.push((in_sight, line));
            ids.push(listed);
        }
        let (mut out, kept) = within(&lines, MAX_VIEW);
        hidden += kept.iter().filter(|k| !**k).count();
        if hidden > 0 {
            out += &format!("({hidden} more not listed; use see with find)\n");
        }
        let listed = ids.into_iter().zip(kept);
        let listed = listed.filter(|(_, kept)| *kept).filter_map(|(id, _)| id);
        (out, listed.collect())
    }

    // ------------------------------------------------------------ names

    /// Questions asked in plain text, each with the buttons that answer it.
    /// Nothing but their order on the page says that they belong together.
    fn questions(&self) -> Vec<Asked> {
        questions_in(&self.order, |id| {
            let c = &self.controls[&id];
            c.kind == "button" && !FRAME.contains(&squash(&c.name).as_str())
        })
    }

    /// Everything on the page that may be asking for something, as it is called.
    pub fn asked_names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        for line in &self.order {
            match line {
                Line::Control(id) => {
                    let c = &self.controls[id];
                    if self.takes(*id, false) {
                        names.push(c.name.clone());
                    }
                }
                Line::Text(text) => names.push(tail(text).to_string()),
            }
        }
        names.extend(self.questions().into_iter().map(|q| q.question));
        let mut seen = HashSet::new();
        names.retain(|n| !n.trim().is_empty() && seen.insert(squash(n)));
        names
    }

    /// Whether an answer can go in here, or a file.
    pub fn takes(&self, id: u32, file: bool) -> bool {
        let Some(c) = self.controls.get(&id).filter(|c| c.enabled) else {
            return false;
        };
        if file {
            c.kind == "group" || is_file_field(c) || takes_a_file(c)
        } else {
            c.kind == "group" || c.is_field() && c.kind != "radio"
        }
    }

    /// The button to press for a file, when this is the invisible field behind
    /// it. Such a field is there for the page alone: a click never reaches it.
    pub fn button_behind(&self, id: u32) -> Option<u32> {
        let field = self.controls.get(&id)?;
        let size = |c: &Control| (c.rect.right - c.rect.left).min(c.rect.bottom - c.rect.top);
        if size(field) > 4 {
            return None;
        }
        let after = self.order.iter().skip(self.place_of(id) + 1);
        let controls = after.filter_map(|line| match line {
            Line::Control(id) => Some(*id),
            Line::Text(_) => None,
        });
        // The next few only, and never one that takes a file away.
        controls.take(3).find(|id| {
            let c = &self.controls[id];
            size(c) > 4 && (c.rect.top - field.rect.top).abs() < 300 && takes_a_file(c)
        })
    }

    /// Finds what a name stands for in the latest reading. A name that fits two
    /// things fits neither.
    pub fn named(&self, name: &str) -> Named {
        let name = squash(name);
        // Half of what is on a screen has no name. That is not one to go by.
        if name.is_empty() {
            return Named::Nothing;
        }
        let mut found: Vec<u32> = Vec::new();
        for line in &self.order {
            if let Line::Control(id) = line
                && squash(&self.controls[id].name) == name
            {
                found.push(*id);
            }
        }
        // A field is meant before a button or a link that shares its name.
        let field = |id: &&u32| {
            let c = &self.controls[id];
            c.is_field() || c.kind == "group"
        };
        let fields: Vec<u32> = found.iter().filter(field).copied().collect();
        if !fields.is_empty() {
            found = fields;
        }
        // A heading around one field may share its name, but for a star. The field is
        // what takes text.
        let group = |id: &u32| self.controls[id].kind == "group";
        if !found.is_empty() {
            let mut all = found.clone();
            if found.iter().all(group) {
                let starred = |id: &u32| {
                    let c = &self.controls[id];
                    matches!(c.kind, "edit" | "combobox")
                        && bare_question(&squash(&c.name)) == bare_question(&name)
                };
                let ids = self.order.iter().filter_map(|line| match line {
                    Line::Control(id) => Some(*id),
                    Line::Text(_) => None,
                });
                all.extend(ids.filter(starred));
            }
            let text = |id: &&u32| matches!(self.controls[id].kind, "edit" | "combobox");
            let mut texts = all.iter().filter(text);
            if let (Some(&one), None) = (texts.next(), texts.next()) {
                let inner = &self.controls[&one].rect;
                let around = |id: &u32| {
                    let r = &self.controls[id].rect;
                    group(id) && r.top <= inner.top && r.bottom >= inner.bottom
                };
                if all.iter().all(|id| *id == one || around(id)) {
                    found = vec![one];
                }
            }
        }
        match found[..] {
            [only] => return Named::Control(only),
            [] => {}
            _ => return Named::Several,
        }
        match self.nearly_named(&name)[..] {
            [only] => return Named::Control(only),
            [] => {}
            _ => return Named::Several,
        }
        let wanted = tail(&name);
        let mut asked = self.questions();
        let wanted = bare_question(wanted);
        let is_it = |q: &str| bare_question(q) == wanted;
        asked.retain(|q| !wanted.is_empty() && (is_it(&q.question) || is_it(&q.about)));
        match asked.len() {
            0 => self.said_before(wanted),
            1 => Named::Question(asked.remove(0).answers),
            _ => Named::Several,
        }
    }

    /// Fields that go by this name but for a star at its end, and file fields,
    /// whose name goes on with what their button says and what they hold.
    fn nearly_named(&self, name: &str) -> Vec<u32> {
        let wanted = bare_question(name);
        let ids = self.order.iter().filter_map(|line| match line {
            Line::Control(id) => Some(*id),
            Line::Text(_) => None,
        });
        let fits = |id: &u32| {
            let c = &self.controls[id];
            let own = squash(&c.name);
            let starred = (c.is_field() || c.kind == "group") && bare_question(&own) == wanted;
            let goes_on = own.strip_prefix(wanted);
            let goes_on = goes_on.is_some_and(|r| !r.starts_with(char::is_alphanumeric));
            starred || is_file_field(c) && goes_on
        };
        if wanted.is_empty() {
            return Vec::new();
        }
        let found: Vec<u32> = ids.filter(fits).collect();
        // The group around a file field shares its name, and knows its buttons.
        let groups: Vec<u32> = found
            .iter()
            .copied()
            .filter(|id| self.controls[id].kind == "group")
            .collect();
        let within = |group: u32| {
            let around = &self.controls[&group].rect;
            let mut all = found.iter();
            all.all(|id| *id == group || contains(around, &self.controls[id].rect))
        };
        match groups[..] {
            [only] if within(only) => groups,
            _ => found,
        }
    }

    /// Fields without a name of their own, by the question in plain text that
    /// stands before them: one field, or the round buttons that answer it.
    fn said_before(&self, wanted: &str) -> Named {
        let lines: Vec<Said> = self
            .order
            .iter()
            .map(|line| match line {
                Line::Text(text) => Said::Text(squash(text)),
                Line::Control(id) => {
                    let c = &self.controls[id];
                    match c.kind {
                        "radio" => Said::Choice(*id, squash(&c.name)),
                        "edit" | "combobox" if c.name.trim().is_empty() => Said::Nameless(*id),
                        _ => Said::Other,
                    }
                }
            })
            .collect();
        said_before(&lines, wanted)
    }

    /// The name to call a control by next time, if one name is enough: its own,
    /// or that of the question it answers.
    pub fn lasting_name(&self, id: u32) -> Option<String> {
        let own = &self.controls.get(&id)?.name;
        if self.named(own) == Named::Control(id) {
            return Some(own.clone());
        }
        let mut asked = self.questions().into_iter();
        if let Some(Asked { question, .. }) = asked.find(|q| q.answers.contains(&id)) {
            return matches!(self.named(&question), Named::Question(_)).then_some(question);
        }
        // One of the choices of a question that is a group.
        let choice = &self.controls[&id];
        let mut groups = self.controls.iter().filter(|(_, c)| {
            matches!(choice.kind, "radio" | "checkbox")
                && c.kind == "group"
                && contains(&c.rect, &choice.rect)
        });
        let (group, control) = groups.next()?;
        (groups.next().is_none() && self.named(&control.name) == Named::Control(*group))
            .then(|| control.name.clone())
    }

    /// Whether this is a button that answers a question in plain text.
    pub fn is_answer(&self, id: u32) -> bool {
        self.questions()
            .iter()
            .any(|q| q.asks() && q.answers.contains(&id))
    }

    /// How far down the page a control or an answer is.
    pub fn place_of(&self, id: u32) -> usize {
        let mut order = self.order.iter();
        order
            .position(|l| matches!(l, Line::Control(i) if *i == id))
            .unwrap_or(usize::MAX)
    }

    /// Whether this belongs to the browser and not to the page in it.
    fn is_around_page(&self, control: &Control) -> bool {
        let (x, y) = control.center();
        self.page.is_some_and(|page| {
            let in_page =
                (page.left..page.right).contains(&x) && (page.top..page.bottom).contains(&y);
            control.visible && !in_page
        })
    }

    pub fn has_answered(&mut self, id: u32) {
        self.answered.insert(id);
        let mut asked = self.questions().into_iter();
        if let Some(Asked { question, .. }) = asked.find(|q| q.answers.contains(&id)) {
            self.aware.insert(mark_of("question", &question));
        }
    }

    /// Questions on the page that the model has neither been told of nor
    /// answered. They come with an answer to another, or with a new form.
    pub fn surprises(&self) -> Vec<String> {
        let answered: Vec<&Control> = self
            .answered
            .iter()
            .filter_map(|id| self.controls.get(id))
            .collect();
        let mut out = Vec::new();
        for line in &self.order {
            let Line::Control(id) = line else { continue };
            let c = &self.controls[id];
            let size = (c.rect.right - c.rect.left).min(c.rect.bottom - c.rect.top);
            let known = self.answered.contains(id)
                || self.aware.contains(&mark(c))
                // The choices of a question, or the parts of a date.
                || answered.iter().any(|a| contains(&a.rect, &c.rect));
            if c.is_field() && c.enabled && size > 2 && !known && !self.is_around_page(c) {
                out.push(format!("[{id}] {}", c.describe(false)));
            }
        }
        // Round buttons can be drawn by the page, and themselves be next to nothing.
        // Then it is the question around them that is new.
        for line in &self.order {
            let Line::Control(id) = line else { continue };
            let group = &self.controls[id];
            if group.kind != "group" || group.name.trim().is_empty() {
                continue;
            }
            let mut choices = self.controls.values();
            let choices: Vec<&Control> = choices
                .by_ref()
                .filter(|c| c.kind == "radio" && contains(&group.rect, &c.rect))
                .collect();
            let tiny =
                |c: &&&Control| (c.rect.right - c.rect.left).min(c.rect.bottom - c.rect.top) <= 2;
            let open = !choices.is_empty() && choices.iter().all(|c| c.on != Some(true));
            let known = self.answered.contains(id) || self.aware.contains(&mark(group));
            if open && !known && choices.iter().any(|c| tiny(&c)) {
                out.push(format!("[{id}] {}", group.describe(false)));
            }
        }
        for asked in self.questions() {
            let asks = asked.asks();
            let Asked {
                question, answers, ..
            } = asked;
            if asks && !self.aware.contains(&mark_of("question", &question)) {
                out.push(format!("{question:?} {answers:?}"));
            }
        }
        out
    }

    fn matching(&mut self, reading: &Reading, query: &str) -> String {
        let query = query.to_lowercase();
        let mut out = String::new();
        for line in &reading.lines {
            let about = line;
            let line = match line {
                Line::Text(text) => format!("{text:?}\n"),
                Line::Control(id) => format!("[{id}] {}\n", self.controls[id].describe(true)),
            };
            if line.to_lowercase().contains(&query) && out.len() + line.len() < MAX_VIEW {
                out += &line;
                if let Line::Control(id) = about {
                    self.aware.insert(mark(&self.controls[id]));
                }
            }
        }
        if out.is_empty() {
            format!("nothing here matches {query:?}\n")
        } else {
            out
        }
    }

    /// The next view will be told in full.
    pub fn forget(&mut self) {
        self.told = None;
    }

    /// Whether some text or control name is on screen right now. If next to
    /// nothing is, whether it is just out of sight.
    pub fn shows(&mut self, wanted: &str) -> bool {
        let wanted = squash(wanted);
        let in_sight = self.glance().1;
        let some = in_sight.iter().filter(|(_, c)| c.kind == "text").count();
        words(&in_sight).contains(&wanted) || some < 4 && words(&self.gather().1).contains(&wanted)
    }

    /// Every word on the page, in sight or not.
    pub fn all_words(&self) -> String {
        words(&self.gather().1)
    }

    /// Waits until the words and controls hold still and nothing says it is
    /// busy. Adverts, spinners and carets move only pixels, so they do not count.
    pub fn ready(&self, most: Duration, keep_going: impl Fn() -> bool) -> bool {
        let start = Instant::now();
        let mut last = None;
        while start.elapsed() < most && keep_going() {
            let (window, all) = self.glance();
            let mut hash = DefaultHasher::new();
            (window.0 as isize).hash(&mut hash);
            let mut busy = false;
            for (_, c) in all.iter().filter(|(_, c)| c.visible) {
                busy |= says_busy(c);
                (c.kind, &c.name, &c.value, c.enabled, c.on).hash(&mut hash);
            }
            // A page that lost most of what it had and gained nothing is not
            // finished, only empty. Give what comes next a while to arrive.
            let now: HashSet<u64> = all
                .iter()
                .filter(|(_, c)| c.visible)
                .map(|(_, c)| mark(c))
                .collect();
            let emptied = now.len() * 2 < self.seen.len() && now.is_subset(&self.seen);
            busy |= emptied && start.elapsed() < Duration::from_secs(6) && !self.has_news();
            let now = hash.finish();
            if !busy && last == Some(now) {
                return true;
            }
            last = Some(now);
            sleep(Duration::from_millis(60));
        }
        false
    }

    /// Whether the page holds words that were not there before, in sight or not.
    fn has_news(&self) -> bool {
        let said = |c: &Control| c.kind == "text" && c.name.trim().len() > 12 && !says_busy(c);
        let all = self.gather().1;
        all.iter()
            .any(|(_, c)| said(c) && !self.held.contains(&mark(c)))
    }

    // ------------------------------------------------------------ touching

    /// Whether pressing this only shows or hides something else on the page.
    pub fn unfolds(&self, control: &Control) -> bool {
        unsafe {
            control
                .handle
                .GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                    UIA_ExpandCollapsePatternId,
                )
                .and_then(|p| p.CurrentExpandCollapseState())
        }
        .is_ok_and(|state| state != ExpandCollapseState_LeafNode)
    }

    /// Finds a control again just before it is used, and makes sure it is
    /// still the thing the model was looking at.
    pub fn find_again(&mut self, id: u32) -> std::result::Result<Control, String> {
        let known = self
            .known
            .get(&id)
            .cloned()
            .ok_or_else(|| format!("there is no [{id}]"))?;
        let fresh = unsafe { known.handle.BuildUpdatedCache(&self.cache) }
            .ok()
            .and_then(|e| read(&e));
        if let Some(now) = fresh {
            if now.name != known.name || now.kind != known.kind {
                return Err(format!(
                    "[{id}] was {:?} but is now {:?}",
                    known.name, now.name
                ));
            }
            return Ok(now);
        }
        // The page redrew itself. Accept a replacement only if it is the only one.
        self.refresh();
        let mut same = self
            .controls
            .values()
            .filter(|c| c.kind == known.kind && c.name == known.name);
        match (same.next(), same.next()) {
            (Some(only), None) => Ok(only.clone()),
            _ => Err(format!("[{id}] {:?} is gone", known.name)),
        }
    }

    /// Brings a control into view, waits for it to hold still, and proves that
    /// a click there would land on it. Returns the point.
    pub fn aim(&mut self, id: u32) -> std::result::Result<(i32, i32), String> {
        let control = self.find_again(id)?;
        self.aim_at(control, Some(id))
    }

    /// The same for a control that was never given a number, such as an option
    /// of a list that has just opened.
    pub fn aim_at(
        &mut self,
        mut control: Control,
        id: Option<u32>,
    ) -> std::result::Result<(i32, i32), String> {
        let label = match id {
            Some(id) => format!("[{id}] {:?}", control.name),
            None => format!("{:?}", control.name),
        };
        if !control.enabled {
            return Err(format!("{label} is disabled"));
        }
        if !control.visible {
            scroll_to(&control);
        }
        // Still, in view, and on top. Things in the way are often just leaving.
        let start = Instant::now();
        let mut nudged = false;
        let mut proofs = 0;
        // A browser tells late of a page that has scrolled. For that while things are
        // not where it says, and all its answers agree with one another. Asked then
        // what is at some spot, it can give that answer for good. So nothing is asked
        // before the page rests, and if it does not help, then about another spot.
        let (mut spot, mut misses, mut since) = (0, 0, start);
        let new = control.kind == "item";
        let mut history = String::new();
        self.misled = false;
        let (x, y) = loop {
            sleep(Duration::from_millis(16));
            let next = match id {
                Some(id) => self.find_again(id)?,
                None => unsafe { control.handle.BuildUpdatedCache(&self.cache) }
                    .ok()
                    .and_then(|e| read(&e))
                    .ok_or_else(|| format!("{label} is gone"))?,
            };
            let still = next.rect == control.rect && next.visible;
            control = next;
            let rests = still && crate::rest::is_at_rest(control.rect, new);
            let (x, y) = spot_on(control.rect, spot);
            if rests {
                let before = start.elapsed();
                let lands = self.lands_on(&control, x, y);
                history += &format!("{lands} {:?}; ", start.elapsed() - before);
                (proofs, misses) = if lands {
                    (proofs + 1, 0)
                } else {
                    (0, misses + 1)
                };
                // Browsers answer the first time from a rough sketch and look
                // properly in the background, so only a repeated answer counts.
                // At another spot that begins anew, and there it takes more.
                let sure = proofs >= 5 && since.elapsed() > Duration::from_millis(150);
                if proofs == 3 && spot == 0 || sure {
                    let ms = start.elapsed().as_millis() as u64;
                    if ms > 200 {
                        crate::trace::event(
                            "aimed late",
                            serde_json::json!({"ms": ms, "kind": control.kind}),
                        );
                    }
                    if spot > 0 {
                        crate::trace::event("aimed beside", serde_json::json!({"spot": spot}));
                    }
                    return Ok((x, y));
                }
                // Twice the frame's own page, at two spots, and it stays with that.
                if misses == 3 && spot >= 1 && self.is_its_own_frame(&control, x, y) {
                    self.misled = true;
                    return Err(format!(
                        "{label} cannot be found by the pointer in its frame"
                    ));
                }
                if misses == 4 {
                    (spot, misses, since) = (spot + 1, 0, Instant::now());
                }
            } else {
                history += &format!("{:?} {}; ", control.rect, control.visible);
                (proofs, misses) = (0, 0);
            }
            // It may be only half in view, with its middle past the edge, or under
            // a bar that stays where it is.
            let unseen = !control.visible && start.elapsed() > Duration::from_millis(700);
            if !nudged && (spot == 2 || unseen) {
                nudged = true;
                scroll_to(&control);
            }
            // A machine under load answers slowly. Being right twice in a second
            // is no reason to give up; being wrong at one spot after another is.
            if spot >= 5 || start.elapsed() > Duration::from_millis(3500) {
                if still {
                    break (x, y);
                }
                return Err(format!("{label} will not hold still or come into view"));
            }
        };
        let hit = unsafe { self.uia.ElementFromPoint(POINT { x, y }) };
        let kind = hit
            .as_ref()
            .ok()
            .and_then(|e| unsafe { e.CurrentControlType() }.ok());
        let under = hit.and_then(|e| unsafe { e.CurrentName() });
        let under = under.map(|n| text_of(&n)).unwrap_or_default();
        let r = control.rect;
        // Sizes and places only: enough to tell why, and nothing of what it says.
        crate::trace::event(
            "aimed in vain",
            serde_json::json!({"kind": control.kind, "wide": r.right - r.left, "high": r.bottom - r.top,
                "at": [x, y], "proofs": proofs, "spots": spot + 1, "under": kind.map(|k| k.0)}),
        );
        if crate::trace::may_record(self.window().0 as isize) {
            crate::trace::event("covered", self.who_is_at(&control, x, y));
            crate::trace::event("aim", serde_json::json!(history));
        }
        Err(format!("{label} is covered by {:?}", clip(&under, 80)))
    }

    /// Whether what is said to be at that spot is nothing but the page of the very
    /// frame that the control is in. Once the page around a frame of another site
    /// has scrolled, Edge can go on giving that answer for good.
    fn is_its_own_frame(&self, control: &Control, x: i32, y: i32) -> bool {
        unsafe {
            let (Ok(walker), Ok(hit)) = (
                self.uia.RawViewWalker(),
                self.uia.ElementFromPoint(POINT { x, y }),
            ) else {
                return false;
            };
            let mut pages = Vec::new();
            let mut at = control.handle.clone();
            for _ in 0..60 {
                let Ok(parent) = walker.GetParentElement(&at) else {
                    break;
                };
                let kind = parent.CurrentControlType();
                if kind.is_ok_and(|t| t == UIA_DocumentControlTypeId) {
                    pages.push(parent.clone());
                }
                at = parent;
            }
            let same = |a: &IUIAutomationElement| {
                self.uia.CompareElements(a, &hit).is_ok_and(|s| s.as_bool())
            };
            pages.len() > 1 && same(&pages[0])
        }
    }

    /// Presses it with the mouse, once it is proved that this will land on it. If
    /// its frame keeps that from being proved, the control itself is told to act,
    /// which can reach nothing else.
    pub fn press(&mut self, control: &Control, id: Option<u32>) -> std::result::Result<(), String> {
        self.misled = false;
        let aimed = match id {
            Some(id) => self.aim(id),
            None => self.aim_at(control.clone(), None),
        };
        match aimed {
            Ok((x, y)) => {
                desktop::move_to(x, y, Duration::ZERO);
                desktop::click(false, 1);
                Ok(())
            }
            // An option is not told to: that takes the focus, which closes its list.
            Err(_) if self.misled && control.kind != "item" && invoke(control) => Ok(()),
            Err(error) => Err(error),
        }
    }

    /// For the record: what was asked for, and all that was there instead.
    fn who_is_at(&self, control: &Control, x: i32, y: i32) -> serde_json::Value {
        let tell = |e: &IUIAutomationElement| unsafe {
            let e = e.BuildUpdatedCache(&self.cache).ok()?;
            let r = e.CachedBoundingRectangle().unwrap_or_default();
            let id = ints(&e, UIA_RuntimeIdPropertyId);
            let kind = integer(&e, UIA_ControlTypePropertyId);
            let name = clip(&string(&e, UIA_NamePropertyId), 40);
            Some(format!(
                "{kind} {name:?} {id:?} {},{} {},{}",
                r.left, r.top, r.right, r.bottom
            ))
        };
        let mut found = Vec::new();
        unsafe {
            if let (Ok(walker), Ok(mut at)) = (
                self.uia.RawViewWalker(),
                self.uia.ElementFromPoint(POINT { x, y }),
            ) {
                for _ in 0..8 {
                    found.push(tell(&at));
                    let Ok(parent) = walker.GetParentElement(&at) else {
                        break;
                    };
                    at = parent;
                }
            }
        }
        let same = unsafe {
            let hit = self.uia.ElementFromPoint(POINT { x, y });
            hit.and_then(|h| self.uia.CompareElements(&h, &control.handle))
        };
        serde_json::json!({"wanted": tell(&control.handle), "at": [x, y], "found": found,
            "same": format!("{same:?}")})
    }

    /// The thing under the point must be the control, inside it, around it, or
    /// (as with a styled label over a hidden radio button) its close neighbour.
    fn lands_on(&self, control: &Control, x: i32, y: i32) -> bool {
        unsafe {
            let Ok(walker) = self.uia.RawViewWalker() else {
                return false;
            };
            let up = |from: &IUIAutomationElement, levels: usize| {
                let mut chain = vec![from.clone()];
                while chain.len() <= levels {
                    match walker.GetParentElement(&chain[chain.len() - 1]) {
                        Ok(parent) => chain.push(parent),
                        Err(_) => break,
                    }
                }
                chain
            };
            let same = |a: &IUIAutomationElement, b: &IUIAutomationElement| {
                self.uia.CompareElements(a, b).is_ok_and(|s| s.as_bool())
            };
            let Ok(hit) = self.uia.ElementFromPoint(POINT { x, y }) else {
                return false;
            };
            let above = up(&hit, 8);
            if above.iter().any(|e| same(e, &control.handle)) {
                return true;
            }
            // A browser draws its own boxes (an alert, a request) over the page,
            // but asked what is there it says: the page.
            let page = |e: &IUIAutomationElement| {
                let kind = e.CurrentControlType();
                kind.is_ok_and(|t| t == UIA_DocumentControlTypeId)
            };
            let own = up(&control.handle, 12);
            let frame = |e: &IUIAutomationElement| {
                let kind = e.CurrentControlType();
                kind.is_ok_and(|t| t == UIA_WindowControlTypeId)
            };
            let same_window = own
                .iter()
                .rev()
                .find(|e| frame(e))
                .is_some_and(|window| up(&hit, 40).iter().any(|e| same(e, window)));
            if above.iter().any(page) && !own.iter().any(page) && same_window {
                return true;
            }
            // Neighbours share a small wrapper. Sharing the page means nothing:
            // so does whatever is covering it.
            let snug = |e: &IUIAutomationElement| {
                let r = e.CurrentBoundingRectangle().unwrap_or_default();
                let page = e
                    .CurrentControlType()
                    .is_ok_and(|t| t == UIA_DocumentControlTypeId);
                !page && r.right - r.left <= 600 && r.bottom - r.top <= 90
            };
            let around = up(&control.handle, 2);
            around[1..]
                .iter()
                .filter(|e| snug(e))
                .any(|e| above[..above.len().min(3)].iter().any(|h| same(e, h)))
        }
    }
    /// The tabs of several windows, asked all at once: most answer at once, and
    /// one that does not must not hold up the rest. Some never answer at all, and
    /// keep whoever asked them busy for good. Those are left behind, and not asked
    /// again for as long as that lasts.
    pub fn tabs_of(&self, windows: &[HWND]) -> Vec<Tab> {
        struct Across<T>(T);
        // The automation client may be used from any thread.
        unsafe impl<T> Send for Across<T> {}
        let (tell, told) = std::sync::mpsc::channel();
        let mut waiting: HashSet<usize> = HashSet::new();
        for (i, window) in windows.iter().enumerate() {
            let id = window.0 as isize;
            if !lock(&self.unanswered).insert(id) {
                continue;
            }
            waiting.insert(i);
            let ours = Across((
                self.uia.clone(),
                self.cache.clone(),
                self.unanswered.clone(),
                tell.clone(),
                *window,
            ));
            std::thread::spawn(move || {
                let ours = ours;
                let Across((uia, cache, unanswered, tell, window)) = ours;
                let found = tabs(&uia, &cache, window);
                lock(&unanswered).remove(&id);
                let _ = tell.send((i, Across(found)));
            });
        }
        drop(tell);
        let start = Instant::now();
        let mut found = Vec::new();
        while !waiting.is_empty() {
            let left = MOST_FOR_TABS.saturating_sub(start.elapsed());
            let Ok((i, Across(tabs))) = told.recv_timeout(left) else {
                break;
            };
            waiting.remove(&i);
            found.push((i, tabs));
            let ms = start.elapsed().as_millis() as u64;
            if ms > 250 {
                let program = desktop::program(windows[i]);
                crate::trace::event(
                    "slow window",
                    serde_json::json!({"program": program, "ms": ms}),
                );
            }
        }
        for i in waiting {
            let window = windows[i];
            crate::trace::event(
                "window without an answer",
                serde_json::json!({"program": desktop::program(window), "class": desktop::class(window)}),
            );
        }
        found.sort_by_key(|(i, _)| *i);
        found.into_iter().flat_map(|(_, tabs)| tabs).collect()
    }

    /// What a tab is called now, if it is still there. It may be another page by
    /// now, and some browsers put news of the page into the name.
    pub fn name_now(&self, tab: &Tab) -> Option<String> {
        let now = unsafe { tab.control.handle.BuildUpdatedCache(&self.cache) };
        now.ok().and_then(|e| read(&e)).map(|now| now.name)
    }

    pub fn is_chosen(&self, tab: &Tab) -> bool {
        is_on(&tab.control) == Some(true)
    }

    pub fn choose_tab(&mut self, tab: &Tab) {
        if !switch(&tab.control)
            && let Ok((x, y)) = self.aim_at(tab.control.clone(), None)
        {
            desktop::move_to(x, y, Duration::ZERO);
            desktop::click(false, 1);
        }
    }

    pub fn focused(&self) -> Option<Control> {
        unsafe {
            self.uia
                .GetFocusedElementBuildCache(&self.cache)
                .ok()
                .and_then(|e| read(&e))
        }
    }

    pub fn at(&self, x: i32, y: i32) -> Option<Control> {
        unsafe {
            self.uia
                .ElementFromPointBuildCache(POINT { x, y }, &self.cache)
                .ok()
                .and_then(|e| read(&e))
        }
    }

    pub fn same(&self, a: &Control, b: &Control) -> bool {
        unsafe { self.uia.CompareElements(&a.handle, &b.handle) }.is_ok_and(|s| s.as_bool())
    }

    /// Whether a control is still on the page. One that has gone may go on
    /// answering, and says that it is empty.
    pub fn is_there(&self, control: &Control) -> bool {
        let now = unsafe { control.handle.BuildUpdatedCache(&self.cache) };
        now.ok().and_then(|e| read(&e)).is_some_and(|now| {
            now.name == control.name
                && now.rect.right > now.rect.left
                && now.rect.bottom > now.rect.top
        })
    }

    /// The thing a person would say is at this point: the button, not the words
    /// on it.
    pub fn meant_at(&self, x: i32, y: i32) -> Option<Control> {
        unsafe {
            let walker = self.uia.RawViewWalker().ok()?;
            let mut element = self.uia.ElementFromPoint(POINT { x, y }).ok()?;
            let mut text = None;
            for _ in 0..5 {
                let control = element
                    .BuildUpdatedCache(&self.cache)
                    .ok()
                    .and_then(|e| read(&e));
                if let Some(control) = control.filter(|c| !c.name.trim().is_empty()) {
                    match control.kind {
                        "document" => break,
                        "text" | "group" | "status" => text = text.or(Some(control)),
                        _ => return Some(control),
                    }
                }
                element = walker.GetParentElement(&element).ok()?;
            }
            text
        }
    }

    /// Everything in the last reading that could be pressed, with the question it
    /// answers if it is one of several answers.
    pub fn pressables(&self) -> Vec<(Control, Option<String>)> {
        let all = self
            .controls
            .iter()
            .filter(|(_, c)| c.visible && c.kind != "group" && !c.name.trim().is_empty());
        let few = self.controls.len() < 400;
        let question = |id: u32, c: &Control| {
            let answer = few && matches!(c.kind, "radio" | "checkbox" | "button");
            let name = if answer { self.lasting_name(id) } else { None };
            name.filter(|n| *n != c.name)
        };
        all.map(|(id, c)| (c.clone(), question(*id, c))).collect()
    }

    /// Choices inside a named group, for "answer this question with Yes".
    pub fn choices(&self, group: &Control) -> Vec<Control> {
        self.fetch(&group.handle, &self.wanted)
            .unwrap_or_default()
            .into_iter()
            .map(|(_, c)| c)
            .filter(|c| matches!(c.kind, "radio" | "checkbox" | "button" | "item"))
            .collect()
    }

    /// The pieces of a field made of several, such as a date.
    pub fn parts(&self, field: &Control) -> Vec<Control> {
        let pieces = self
            .fetch(&field.handle, &self.wanted)
            .unwrap_or_default()
            .into_iter()
            .map(|(_, c)| c);
        pieces.filter(|c| c.kind == "edit").collect()
    }

    /// Whether a drop-down now wears this answer: as its value, in its name, or
    /// written in the same box, as searching ones do beside an empty input.
    pub fn wears(&self, control: &Control, answer: &str) -> bool {
        let answer = squash(answer);
        if value_now(control).is_some_and(|v| squash(&v) == answer) {
            return true;
        }
        let now = unsafe { control.handle.BuildUpdatedCache(&self.cache) };
        let Some(now) = now.ok().and_then(|e| read(&e)) else {
            return false;
        };
        let name = squash(&now.name);
        if name != squash(&control.name) && format!(" {name} ").contains(&format!(" {answer} ")) {
            return true;
        }
        let r = now.rect;
        let (_, seen) = self.glance();
        let mut row: Vec<&Control> = seen
            .iter()
            .map(|(_, c)| c)
            .filter(|c| {
                let beside = c.rect.left < r.right + 40 && c.rect.right > r.left - 40;
                let level = c.rect.top < r.bottom && c.rect.bottom > r.top;
                c.kind == "text" && beside && level
            })
            .collect();
        row.sort_by_key(|c| c.rect.left);
        let row: Vec<String> = row.iter().map(|c| squash(&c.name)).collect();
        // "+" and "1" may be two pieces of text.
        row.iter().any(|said| says_answer(said, &answer))
            || row
                .windows(2)
                .any(|two| two[0] == "+" && says_answer(&two.concat(), &answer))
    }

    /// The answer that a searching drop-down shows beside its input, which itself
    /// stays empty. Read from the whole page: it may have been scrolled away.
    pub fn worn(&self, control: &Control) -> Option<String> {
        let hint = [UIA_FullDescriptionPropertyId, UIA_HelpTextPropertyId];
        let hint = hint.map(|id| squash(&string_now(&control.handle, id)));
        let (_, all) = self.gather();
        let mut texts = all.iter().filter(|(_, c)| c.kind == "text");
        let answer = texts.find(|(_, c)| is_worn(control, c, &hint))?;
        Some(answer.1.name.trim().to_string())
    }

    /// The number of a control found some other way.
    pub fn id_of(&mut self, control: &Control) -> Option<u32> {
        self.refresh();
        let same = |c: &Control| unsafe {
            c.name == control.name
                && self
                    .uia
                    .CompareElements(&c.handle, &control.handle)
                    .is_ok_and(|s| s.as_bool())
        };
        let mut all = self.controls.iter();
        all.find(|(_, c)| same(c)).map(|(id, _)| *id)
    }

    /// The first edit box in front whose name begins like this. Reading a whole
    /// file dialog means reading a whole folder.
    pub fn box_named(&self, start: &str) -> Option<Control> {
        unsafe {
            let window = self.uia.ElementFromHandle(GetForegroundWindow()).ok()?;
            let kind = number(UIA_EditControlTypeId.0);
            let edits = self
                .uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &kind)
                .ok()?;
            let all = self.fetch(&window, &edits).ok()?;
            let mut all = all.into_iter().map(|(_, c)| c);
            all.find(|c| c.name.starts_with(start))
        }
    }

    /// What lists in a web page hold. A browser has lists of its own, such as
    /// tabs and bookmarks, which are nobody's answer to anything.
    fn page_items(&self) -> Option<Vec<(Vec<i32>, Control)>> {
        let window = self.window();
        let mut all: Vec<(Vec<i32>, Control)> = Vec::new();
        unsafe {
            let root = self.uia.ElementFromHandle(window).ok()?;
            let kind = number(UIA_DocumentControlTypeId.0);
            let documents = self
                .uia
                .CreatePropertyCondition(UIA_ControlTypePropertyId, &kind)
                .ok()?;
            let mut pages = self.fetch(&root, &documents).ok()?;
            pages.retain(|(_, d)| host(&d.value).is_some());
            if pages.is_empty() {
                return None;
            }
            // A frame is a page within a page, so the same item can come twice.
            let mut seen = HashSet::new();
            for (_, page) in pages {
                let items = self.fetch(&page.handle, &self.items).unwrap_or_default();
                all.extend(
                    items
                        .into_iter()
                        .filter(|(key, _)| seen.insert(key.clone())),
                );
            }
            for popup in desktop::popups(window) {
                if let Ok(root) = self.uia.ElementFromHandle(popup) {
                    all.extend(self.fetch(&root, &self.items).unwrap_or_default());
                }
            }
        }
        Some(all)
    }

    /// Scrolls whatever a control is in, smoothly, until it is easy to see. This
    /// asks the page itself: a wheel could turn over the value of a field.
    /// Says where the control is on the way there.
    pub fn ease_into_view(&self, control: &Control, over: Duration, tell: &mut dyn FnMut(RECT)) {
        let scroller = || unsafe {
            let walker = self.uia.RawViewWalker().ok()?;
            let mut above = control.handle.clone();
            for _ in 0..40 {
                above = walker.GetParentElement(&above).ok()?;
                let pattern = above
                    .GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
                    .ok()
                    .filter(|p| p.CurrentVerticallyScrollable().is_ok_and(|v| v.as_bool()));
                if let Some(pattern) = pattern {
                    return Some((above, pattern));
                }
            }
            None
        };
        let goal = scroller().and_then(|(page, pattern)| unsafe {
            let (page, at) = (
                page.CurrentBoundingRectangle().ok()?,
                control.handle.CurrentBoundingRectangle().ok()?,
            );
            let now = pattern.CurrentVerticalScrollPercent().ok()?;
            let seen = pattern.CurrentVerticalViewSize().ok()?;
            let tall = |r: RECT| (r.top as f64, r.bottom as f64);
            let goal = scroll_goal(tall(page), tall(at), now, seen)?;
            let high = tall(page).1 - tall(page).0;
            // How far one percent moves things on the screen.
            let way = (high * 100.0 / seen - high) / 100.0;
            Some((pattern, now, goal, at, way))
        });
        let Some((pattern, now, goal, at, way)) = goal else {
            if !control.visible {
                scroll_to(control);
            }
            return;
        };
        let start = Instant::now();
        loop {
            let t = (start.elapsed().as_secs_f64() / over.as_secs_f64().max(0.001)).min(1.0);
            let to = now + (goal - now) * t * t * (3.0 - 2.0 * t);
            // Minus one leaves the other direction as it is.
            crate::rest::stir(true);
            if unsafe { pattern.SetScrollPercent(-1.0, to) }.is_err() {
                return scroll_to(control);
            }
            let moved = ((now - to) * way).round() as i32;
            tell(RECT {
                top: at.top + moved,
                bottom: at.bottom + moved,
                ..at
            });
            if t >= 1.0 {
                return;
            }
            sleep(Duration::from_millis(12));
        }
    }

    /// Options currently offered by any open list, those scrolled out of its
    /// sight included: half a list is worse than none.
    ///
    /// Pages are built of lists as well: a question can be an item, and so can each
    /// of its answers. What can be selected is an option. Where nothing can be, it
    /// is whatever was not there `before` the list opened.
    pub fn options(&self, before: &HashSet<Vec<i32>>) -> Vec<Control> {
        let mut all = self.list_items();
        all.retain(|(_, c)| {
            c.kind == "item" && !c.name.is_empty() && (c.visible || c.on.is_some())
        });
        if all.iter().any(|(_, c)| c.on.is_some()) {
            all.retain(|(_, c)| c.on.is_some());
        } else {
            all.retain(|(key, _)| !before.contains(key));
        }
        all.into_iter().map(|(_, c)| c).collect()
    }

    fn list_items(&self) -> Vec<(Vec<i32>, Control)> {
        self.page_items()
            .unwrap_or_else(|| self.gather_now(&self.items).1)
    }

    /// The items that are there now, before a list is opened.
    pub fn items_now(&self) -> HashSet<Vec<i32>> {
        self.list_items().into_iter().map(|(key, _)| key).collect()
    }

    /// Round buttons of which one is on, so that none of them is unanswered. The
    /// page says so at once, but of the others it is told only later, or never.
    pub fn settled_radios(&self) -> HashSet<u32> {
        let mut settled = HashSet::new();
        let mut run: Vec<u32> = Vec::new();
        let mut close = |run: &mut Vec<u32>| {
            if run.iter().any(|id| self.controls[id].on == Some(true)) {
                settled.extend(run.iter().copied());
            }
            run.clear();
        };
        for line in &self.order {
            match line {
                Line::Control(id) if self.controls[id].kind == "radio" => run.push(*id),
                // The words of a choice, and not yet the next question.
                Line::Text(text)
                    if run
                        .last()
                        .is_some_and(|id| squash(&self.controls[id].name) == squash(text)) => {}
                _ => close(&mut run),
            }
        }
        close(&mut run);
        settled
    }
}

/// A file field, by what a browser has it say, in English at least.
pub fn is_file_field(control: &Control) -> bool {
    control.kind == "button" && squash(&control.name).ends_with("no file chosen")
}

/// A button that asks for a file, and not one that takes a file away.
pub fn takes_a_file(control: &Control) -> bool {
    let name = squash(&control.name);
    let says = |words: &[&str]| words.iter().any(|w| name.contains(w));
    control.kind == "button"
        && says(&[
            "upload", "attach", "choose", "browse", "select", "replace", "add",
        ])
        && !says(&["delete", "remove", "autofill"])
}

/// A button that takes away the file that is there.
pub fn takes_file_away(control: &Control) -> bool {
    let name = squash(&control.name);
    control.kind == "button"
        && ["delete", "remove", "clear"]
            .iter()
            .any(|w| name.contains(w))
}

/// Names of documents in the words of a page.
pub fn documents(words: &str) -> Vec<String> {
    let ends = [".pdf", ".docx", ".doc", ".rtf", ".odt"];
    let tidy = |w: &str| w.trim_matches(|c: char| !c.is_alphanumeric()).to_string();
    let mut names: Vec<String> = words
        .split_whitespace()
        // An address leads to a document. It does not show one that is attached.
        .filter(|w| !w.contains('/'))
        .map(tidy)
        .filter(|w| ends.iter().any(|e| w.len() > e.len() && w.ends_with(e)))
        .collect();
    names.sort();
    names.dedup();
    names
}

/// What a page says when it does not take a form: how often, and where first.
pub fn complaints(words: &str) -> (usize, Option<usize>) {
    let says = [
        "needs correct",
        "corrections",
        "is required",
        "are required",
        "missing entry",
        "missing required",
        "please correct",
        "please fix",
        "please complete",
        "can't be blank",
        "is invalid",
        "is not valid",
    ];
    let found = says.iter().map(|s| words.matches(s).count()).sum();
    (found, says.iter().filter_map(|s| words.find(s)).min())
}

/// What a line of the page is to a question in plain text before it.
enum Said {
    Text(String),
    Choice(u32, String),
    Nameless(u32),
    Other,
}

fn said_before(lines: &[Said], wanted: &str) -> Named {
    // A short name could be the end of any sentence.
    if wanted.chars().count() < 8 {
        return Named::Nothing;
    }
    let asks = |text: &str| {
        let before = bare_question(text).strip_suffix(wanted);
        before.is_some_and(|b| !b.ends_with(char::is_alphanumeric))
    };
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if !matches!(line, Said::Text(text) if asks(text)) {
            continue;
        }
        let mut choices = Vec::new();
        let mut last = "";
        for next in &lines[at + 1..] {
            match next {
                Said::Nameless(id) if choices.is_empty() => {
                    found.push(Named::Control(*id));
                    break;
                }
                Said::Choice(id, name) => {
                    choices.push(*id);
                    last = name;
                }
                Said::Text(text) if !choices.is_empty() && text == last => {}
                _ => break,
            }
        }
        if choices.len() > 1 {
            found.push(Named::Question(choices));
        }
    }
    match found.len() {
        0 => Named::Nothing,
        1 => found.remove(0),
        _ => Named::Several,
    }
}

/// Whether a drop-down that shows this has that answer. A list of countries may
/// show no more of its choice than a flag and the number to dial.
fn says_answer(said: &str, answer: &str) -> bool {
    let dials = said.len() > 1
        && said.starts_with('+')
        && said[1..].chars().all(|c| c.is_ascii_digit())
        && answer.rsplit(' ').next() == Some(said);
    said == answer || dials
}

/// Where a page has to scroll to so that something at `at` is easy to see, both
/// in percent of its way, or none if it is easy to see already.
fn scroll_goal(page: (f64, f64), at: (f64, f64), now: f64, seen: f64) -> Option<f64> {
    let ((top, bottom), (from, to)) = (page, at);
    let high = bottom - top;
    // `seen` is how much of the whole page is in sight, in percent.
    if high < 1.0 || !(0.1..99.9).contains(&seen) || !(0.0..=100.0).contains(&now) {
        return None;
    }
    let easy = from >= top + high * 0.12 && to <= top + high * 0.72;
    if easy {
        return None;
    }
    let way = high * 100.0 / seen - high;
    let middle = (from + to) / 2.0;
    // Something taller than the page begins at its top.
    let off = if to - from > high * 0.6 {
        from - (top + high * 0.1)
    } else {
        middle - (top + high * 0.42)
    };
    let goal = (now + off * 100.0 / way).clamp(0.0, 100.0);
    ((goal - now).abs() * way / 100.0 > 4.0).then_some(goal)
}

/// Whether this text is the answer in the box of that drop-down, and not its
/// label, an invitation to choose, or something of its neighbour.
fn is_worn(control: &Control, text: &Control, hint: &[String]) -> bool {
    let (r, t) = (control.rect, text.rect);
    let level = t.top < r.bottom && t.bottom > r.top;
    // The answer stands before the place to type, or on it.
    // Beside a picture, such as a flag, it may follow a place to type that has
    // shrunk to nothing.
    let room = if r.right - r.left < 60 { 40 } else { 0 };
    let inside = t.right > r.left - 40 && t.left < r.right + room;
    let (said, name) = (squash(&text.name), squash(&control.name));
    let invites = [
        "select",
        "choose",
        "pick ",
        "search",
        "type ",
        "enter ",
        "start typing",
        "please ",
    ];
    level
        && inside
        && said.chars().any(char::is_alphanumeric)
        && !name.starts_with(&said)
        && !invites.iter().any(|i| said.starts_with(i))
        && !said.ends_with("...")
        && !said.ends_with('…')
        && !hint.contains(&said)
}

/// The middle of something, or one of a few other places on it.
fn spot_on(r: RECT, number: u32) -> (i32, i32) {
    let (x, y) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
    let across = ((r.right - r.left) / 5).min(14);
    let down = ((r.bottom - r.top) / 5).min(6);
    let (a, d) = [(0, 0), (1, 1), (-1, -1), (1, -1), (-1, 1)][number as usize % 5];
    (x + a * across, y + d * down)
}

pub fn scroll_to(control: &Control) {
    crate::rest::stir(true);
    unsafe {
        if let Ok(pattern) = control
            .handle
            .GetCurrentPatternAs::<IUIAutomationScrollItemPattern>(UIA_ScrollItemPatternId)
        {
            let _ = pattern.ScrollIntoView();
        }
    }
}

pub fn set_value(control: &Control, value: &str) -> bool {
    crate::rest::stir(false);
    unsafe {
        control
            .handle
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .and_then(|p| p.SetValue(&BSTR::from(value)))
            .is_ok()
    }
}

pub fn value_now(control: &Control) -> Option<String> {
    unsafe {
        control
            .handle
            .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            .and_then(|p| p.CurrentValue())
            .map(|v| text_of(&v))
            .ok()
            .or_else(|| {
                let bare = control.kind == "edit" && control.multiline;
                bare.then(|| written_in(&control.handle)).flatten()
            })
    }
}

/// The text of a box that has text but no value.
fn written_in(element: &IUIAutomationElement) -> Option<String> {
    unsafe {
        element
            .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            .and_then(|p| p.DocumentRange())
            .and_then(|r| r.GetText(20_000))
            .map(|t| text_of(&t).trim_end().to_string())
            .ok()
    }
}

pub fn is_on(control: &Control) -> Option<bool> {
    unsafe {
        if let Ok(p) = control
            .handle
            .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
        {
            return p.CurrentIsSelected().ok().map(|b| b.as_bool());
        }
        control
            .handle
            .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            .and_then(|p| p.CurrentToggleState())
            .map(|s| s == ToggleState_On)
            .ok()
    }
}

pub fn switch(control: &Control) -> bool {
    unsafe {
        if let Ok(p) = control
            .handle
            .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(UIA_SelectionItemPatternId)
        {
            return p.Select().is_ok();
        }
        control
            .handle
            .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
            .and_then(|p| p.Toggle())
            .is_ok()
    }
}

/// Tells a control to do what a press of it would, without any mouse.
pub fn invoke(control: &Control) -> bool {
    crate::rest::stir(false);
    crate::trace::event("told to act", serde_json::json!({"kind": control.kind}));
    unsafe {
        if let Ok(p) = control
            .handle
            .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
        {
            return p.Invoke().is_ok();
        }
        control
            .handle
            .GetCurrentPatternAs::<IUIAutomationLegacyIAccessiblePattern>(
                UIA_LegacyIAccessiblePatternId,
            )
            .and_then(|p| p.DoDefaultAction())
            .is_ok()
    }
}

pub fn focus(control: &Control) -> bool {
    crate::rest::stir(false);
    unsafe { control.handle.SetFocus().is_ok() }
}

/// What the model must be told to know this screen, given what it knows.
fn changes(told: &Told, reading: &Reading, controls: &HashMap<u32, String>) -> String {
    let mut out = String::new();
    for line in &reading.lines {
        match line {
            Line::Control(id) => match told.controls.get(id) {
                None => out += &format!("+ [{id}] {}\n", controls[id]),
                Some(before) if *before != controls[id] => {
                    out += &format!("~ [{id}] {}\n", controls[id]);
                }
                _ => {}
            },
            Line::Text(text) if !told.texts.contains(text) => {
                out += &format!("+ {:?}\n", clip(text, 400));
            }
            Line::Text(_) => {}
        }
    }
    let mut gone: Vec<u32> = told
        .controls
        .keys()
        .filter(|id| !controls.contains_key(id))
        .copied()
        .collect();
    gone.sort_unstable();
    if !gone.is_empty() {
        out += &format!("gone: {}\n", ranges(&gone));
    }
    if out.is_empty() {
        "nothing changed\n".into()
    } else {
        format!("changes since the last view:\n{out}")
    }
}

fn ranges(ids: &[u32]) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    while i < ids.len() {
        let start = i;
        while i + 1 < ids.len() && ids[i + 1] == ids[i] + 1 {
            i += 1;
        }
        out.push(if start == i {
            format!("{}", ids[i])
        } else {
            format!("{}-{}", ids[start], ids[i])
        });
        i += 1;
    }
    out.join(" ")
}

/// `host:port` of a web address.
pub fn host(address: &str) -> Option<String> {
    let (scheme, rest) = address.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?.rsplit('@').next()?;
    (scheme.starts_with("http") && !host.is_empty()).then(|| host.to_lowercase())
}

pub fn clip(text: &str, most: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match flat.char_indices().nth(most) {
        Some((end, _)) => format!("{}…", &flat[..end]),
        None => flat,
    }
}

/// Lower case with every run of space made one, for comparing what is read.
pub fn squash(text: &str) -> String {
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn contains(outer: &RECT, inner: &RECT) -> bool {
    outer.left <= inner.left + 1
        && outer.top <= inner.top + 1
        && outer.right + 1 >= inner.right
        && outer.bottom + 1 >= inner.bottom
}

// ---------------------------------------------------------------- raw values

fn text_of(text: &BSTR) -> String {
    String::from_utf16_lossy(text)
}

fn number(value: i32) -> VARIANT {
    let mut out = VARIANT::default();
    unsafe {
        (*out.Anonymous.Anonymous).vt = VT_I4;
        (*out.Anonymous.Anonymous).Anonymous.lVal = value;
    }
    out
}

fn property<T>(
    element: &IUIAutomationElement,
    id: UIA_PROPERTY_ID,
    read: impl FnOnce(VARENUM, &VARIANT_0_0_0) -> Option<T>,
) -> Option<T> {
    unsafe {
        let mut value = element.GetCachedPropertyValue(id).ok()?;
        let out = read(
            value.Anonymous.Anonymous.vt,
            &value.Anonymous.Anonymous.Anonymous,
        );
        let _ = VariantClear(&mut value);
        out
    }
}

/// Asked afresh, for what is not read along with everything else.
fn string_now(element: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> String {
    unsafe {
        let Ok(mut value) = element.GetCurrentPropertyValue(id) else {
            return String::new();
        };
        let inner = &value.Anonymous.Anonymous;
        let said = (inner.vt == VT_BSTR).then(|| text_of(&inner.Anonymous.bstrVal));
        let _ = VariantClear(&mut value);
        said.unwrap_or_default()
    }
}

fn string(element: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> String {
    property(element, id, |vt, v| {
        (vt == VT_BSTR).then(|| unsafe { text_of(&v.bstrVal) })
    })
    .unwrap_or_default()
}

fn integer(element: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> i32 {
    property(element, id, |vt, v| {
        (vt == VT_I4).then_some(unsafe { v.lVal })
    })
    .unwrap_or_default()
}

fn flag(element: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> bool {
    property(element, id, |vt, v| {
        (vt == VT_BOOL).then_some(unsafe { v.boolVal.0 != 0 })
    })
    .unwrap_or_default()
}

fn ints(element: &IUIAutomationElement, id: UIA_PROPERTY_ID) -> Vec<i32> {
    property(element, id, |vt, v| unsafe {
        if vt.0 & VT_ARRAY.0 == 0 {
            return None;
        }
        let array: *const SAFEARRAY = v.parray;
        let count = SafeArrayGetUBound(array, 1).ok()? + 1;
        let mut data = std::ptr::null_mut();
        SafeArrayAccessData(array, &mut data).ok()?;
        let out = std::slice::from_raw_parts(data as *const i32, count.max(0) as usize).to_vec();
        let _ = SafeArrayUnaccessData(array);
        Some(out)
    })
    .unwrap_or_default()
}

fn read(element: &IUIAutomationElement) -> Option<Control> {
    let mut kind = kind_of(integer(element, UIA_ControlTypePropertyId))?;
    let aria_text = string(element, UIA_AriaPropertiesPropertyId);
    let aria = |name: &str| aria_text.split(';').any(|p| p == format!("{name}=true"));
    let selectable = flag(element, UIA_IsSelectionItemPatternAvailablePropertyId);
    let toggles = flag(element, UIA_IsTogglePatternAvailablePropertyId);
    // Number and date boxes are fields too, if they take a value.
    if kind == "spinner" {
        kind = "edit";
    }
    // A button that opens a list of answers is a drop-down in all but name.
    if kind == "button" && aria_text.contains("haspopup=listbox") {
        kind = "combobox";
    }
    // A bare rich text box says it is a group, of all things.
    let bare = kind == "group" && aria("multiline");
    if bare {
        kind = "edit";
    }
    let password = flag(element, UIA_IsPasswordPropertyId);
    let has_value = flag(element, UIA_IsValuePatternAvailablePropertyId);
    // The page of a text editor calls itself a document, as web pages do.
    let page = kind == "document"
        && has_value
        && !flag(element, UIA_ValueIsReadOnlyPropertyId)
        && host(&string(element, UIA_ValueValuePropertyId)).is_none();
    if page {
        kind = "edit";
    }
    Some(Control {
        kind,
        name: string(element, UIA_NamePropertyId),
        value: if has_value && !password {
            string(element, UIA_ValueValuePropertyId)
        } else if bare {
            written_in(element).unwrap_or_default()
        } else {
            String::new()
        },
        rect: unsafe { element.CachedBoundingRectangle().unwrap_or_default() },
        visible: !flag(element, UIA_IsOffscreenPropertyId),
        enabled: flag(element, UIA_IsEnabledPropertyId),
        focused: flag(element, UIA_HasKeyboardFocusPropertyId),
        password,
        required: aria("required"),
        invalid: aria("invalid"),
        multiline: aria("multiline") || page,
        closed_list: aria_text.contains("haspopup=menu") && aria_text.contains("setsize="),
        on: if selectable {
            Some(flag(element, UIA_SelectionItemIsSelectedPropertyId))
        } else if toggles {
            Some(integer(element, UIA_ToggleToggleStatePropertyId) == 1)
        } else {
            None
        },
        handle: element.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_scrolls_to_where_a_field_is_easy_to_see() {
        let page = (100.0, 1100.0);
        // A quarter of the page is in sight, so it has 3000 to go.
        assert_eq!(scroll_goal(page, (400.0, 440.0), 0.0, 25.0), None);
        let goal = scroll_goal(page, (1500.0, 1540.0), 0.0, 25.0).unwrap();
        let after = 1520.0 - goal * 30.0;
        assert!((after - 520.0).abs() < 1.0, "{after}");
        assert_eq!(scroll_goal(page, (9000.0, 9040.0), 50.0, 25.0), Some(100.0));
        assert_eq!(
            scroll_goal(page, (90.0, 130.0), 0.0, 25.0),
            None,
            "it is at the top"
        );
        assert_eq!(scroll_goal(page, (1500.0, 1540.0), 0.0, 100.0), None);
        assert_eq!(scroll_goal(page, (1500.0, 1540.0), -1.0, 25.0), None);
        assert_eq!(scroll_goal((5.0, 5.0), (1500.0, 1540.0), 0.0, 25.0), None);
    }

    #[test]
    fn what_is_on_screen_is_never_crowded_out() {
        let mut lines: Vec<(bool, String)> = (0..500)
            .map(|i| (false, format!("[{i}] button (off screen)\n")))
            .collect();
        lines.push((true, "\"the reply\"\n".into()));
        lines.push((false, "[501] button \"Submit\" (off screen)\n".into()));
        let count = |kept: Vec<bool>| kept.iter().filter(|k| !**k).count();
        let (out, kept) = within(&lines, 400);
        assert!(
            out.len() <= 400 && out.contains("the reply") && out.contains("Submit"),
            "{out}"
        );
        assert_eq!(out.lines().count() + count(kept), lines.len());
        // With room for all, nothing changes.
        assert_eq!(count(within(&lines, 100_000).1), 0);
    }

    #[test]
    fn a_star_of_its_own_is_not_the_question() {
        let text = |t: &str| Line::Text(t.into());
        // As a hosted form tells it: label, star, small print, buttons.
        let order = [
            text("Are you legally authorized to work in the United States?"),
            text("*"),
            Line::Control(1),
            Line::Control(2),
            text("Prior employment here"),
            text("*"),
            text("Have you worked for us in the last 10 years?"),
            Line::Control(3),
            Line::Control(4),
            text("Location"),
            text("*"),
            text("City and state"),
            Line::Control(50),
            text("Old style question? *"),
            Line::Control(5),
            Line::Control(6),
            text("Note"),
            text("Do you like tea?"),
            Line::Control(7),
            Line::Control(8),
        ];
        let asked = questions_in(&order, |id| id < 50);
        let short: Vec<(&str, bool, &[u32])> = asked
            .iter()
            .map(|q| (q.question.as_str(), q.asks(), &q.answers[..]))
            .collect();
        assert_eq!(
            short,
            [
                (
                    "are you legally authorized to work in the united states?",
                    true,
                    &[1, 2][..]
                ),
                ("prior employment here", true, &[3, 4]),
                ("old style question? *", true, &[5, 6]),
                ("do you like tea?", true, &[7, 8]),
            ]
        );
        assert_eq!(
            asked[1].about,
            "have you worked for us in the last 10 years?"
        );
    }

    #[test]
    fn whatever_the_screen_says_it_can_be_told() {
        crate::chance::often(3000, |c| {
            let text = c.text(12);
            let most = c.below(20);
            let clipped = clip(&text, most);
            assert!(clipped.chars().count() <= most + 1, "{text:?} {most}");
            assert_eq!(squash(&squash(&text)), squash(&text), "{text:?}");
            assert!(text.trim().ends_with(tail(&text)), "{text:?}");
            if let Some(host) = host(&text) {
                assert!(!host.is_empty() && !host.contains('/'), "{text:?}");
            }
        });
    }

    #[test]
    fn spots_stay_on_what_is_pressed() {
        for (w, h) in [(13, 13), (80, 56), (600, 36), (2, 2)] {
            let r = RECT {
                left: 100,
                top: 200,
                right: 100 + w,
                bottom: 200 + h,
            };
            assert_eq!(spot_on(r, 0), (100 + w / 2, 200 + h / 2));
            for n in 0..12 {
                let (x, y) = spot_on(r, n);
                assert!(
                    x >= r.left && x < r.right && y >= r.top && y < r.bottom,
                    "{n}: {x},{y}"
                );
            }
        }
    }

    #[test]
    fn what_changed_is_enough_to_know_the_whole() {
        crate::chance::often(2000, |c| {
            let some = |c: &mut crate::chance::Chance| -> HashMap<u32, String> {
                let ids = (0..c.below(30))
                    .map(|_| 1 + c.below(40) as u32)
                    .collect::<HashSet<_>>();
                ids.into_iter()
                    .map(|id| (id, format!("v{}", c.below(4))))
                    .collect()
            };
            let (before, now) = (some(c), some(c));
            let told = Told {
                window: 1,
                controls: before.clone(),
                texts: HashSet::new(),
            };
            let mut ids: Vec<u32> = now.keys().copied().collect();
            ids.sort();
            let lines = ids.into_iter().map(Line::Control).collect();
            let reading = Reading {
                window: 1,
                address: String::new(),
                lines,
            };
            // Do as a reader would, and end up with the same screen.
            let mut known = before;
            for line in changes(&told, &reading, &now).lines() {
                if let Some(gone) = line.strip_prefix("gone: ") {
                    for range in gone.split(' ') {
                        let (from, to) = range.split_once('-').unwrap_or((range, range));
                        for id in from.parse::<u32>().unwrap()..=to.parse().unwrap() {
                            assert!(known.remove(&id).is_some(), "{id} was not there");
                        }
                    }
                } else if let Some((id, value)) = line.get(3..).and_then(|l| l.split_once("] ")) {
                    known.insert(id.parse().unwrap(), value.to_string());
                }
            }
            assert_eq!(known, now);
        });
    }

    #[test]
    fn a_view_never_outgrows_its_room_and_sight_comes_first() {
        crate::chance::often(1500, |c| {
            let lines: Vec<(bool, String)> = (0..c.below(60))
                .map(|_| {
                    (
                        c.below(2) == 0,
                        format!("{}\n", c.text(6).replace(['\n', '\r'], " ")),
                    )
                })
                .collect();
            let most = c.below(400);
            let (out, kept) = within(&lines, most);
            assert!(out.len() <= most);
            // Nothing out of sight is told while something in sight that is no
            // longer was left out.
            let least_out = lines
                .iter()
                .zip(&kept)
                .filter(|(l, k)| l.0 && !**k)
                .map(|(l, _)| l.1.len())
                .min();
            let unseen: usize = lines
                .iter()
                .zip(&kept)
                .filter(|(l, k)| !l.0 && **k)
                .map(|(l, _)| l.1.len())
                .sum();
            assert!(
                least_out
                    .is_none_or(|l| l > unseen || unseen == 0 || l > most - (out.len() - unseen))
            );
        });
    }

    #[test]
    fn documents_and_complaints_are_found_in_the_words_of_a_page() {
        let page = "resume/cv ada-cv.pdf https://host.test/races.pdf remove (old letter.docx) see a.pdf. pdf, doc";
        assert_eq!(documents(page), ["a.pdf", "ada-cv.pdf", "letter.docx"]);
        assert_eq!(complaints("full name is required for work").0, 1);
        assert_eq!(complaints("thank you for applying"), (0, None));
    }

    #[test]
    fn a_number_to_dial_stands_for_its_country_only_at_the_end() {
        assert!(says_answer("united states +1", "united states +1"));
        assert!(says_answer("+1", "united states +1"));
        assert!(!says_answer("+1", "united kingdom +44"));
        assert!(!says_answer("+1", "united states"));
        assert!(!says_answer("+", "a +"));
        assert!(!says_answer("states", "united states"));
    }

    #[test]
    fn a_field_without_a_name_goes_by_the_question_before_it() {
        let text = |t: &str| Said::Text(t.into());
        let choice = |id, name: &str| Said::Choice(id, name.into());
        let page = [
            text("which location are you applying for?"),
            Said::Nameless(6),
            text("do you require sponsorship? ✱"),
            Said::Nameless(7),
            text("is this a hybrid role? ✱"),
            choice(11, "yes"),
            text("yes"),
            choice(12, "no"),
            text("no how did you hear about us? ✱"),
            choice(13, "a friend"),
            choice(14, "the news"),
            text("anything we should know?"),
            Said::Other,
            Said::Nameless(15),
        ];
        let of = |wanted| said_before(&page, wanted);
        assert_eq!(of("which location are you applying for"), Named::Control(6));
        assert_eq!(of("do you require sponsorship"), Named::Control(7));
        assert_eq!(of("is this a hybrid role"), Named::Question(vec![11, 12]));
        assert_eq!(
            of("how did you hear about us"),
            Named::Question(vec![13, 14])
        );
        // Something else stands between, or it is only part of a word or too short.
        assert_eq!(of("anything we should know"), Named::Nothing);
        assert_eq!(of("rid role"), Named::Nothing);
        assert_eq!(of("w did you hear about us"), Named::Nothing);
        let twice = [
            text("your location"),
            Said::Nameless(1),
            text("your location"),
            Said::Nameless(2),
        ];
        assert_eq!(said_before(&twice, "your location"), Named::Several);
    }

    #[test]
    fn hosts_come_from_web_addresses_only() {
        assert_eq!(
            host("https://jobs.ashbyhq.com/a?b"),
            Some("jobs.ashbyhq.com".into())
        );
        assert_eq!(
            host("http://127.0.0.1:4000/x"),
            Some("127.0.0.1:4000".into())
        );
        // Everything before an @ is a disguise, not the host.
        assert_eq!(host("https://good.com@evil.com/"), Some("evil.com".into()));
        assert_eq!(host("file:///c:/x.html"), None);
        assert_eq!(host("Untitled"), None);
    }

    #[test]
    fn a_question_is_the_last_thing_said_before_its_answers() {
        for (text, asked) in [
            (
                "ada.pdf attached. Are you authorized?",
                "Are you authorized?",
            ),
            ("Are you authorized? *", "Are you authorized? *"),
            ("One? Two?", "Two?"),
            ("Plain", "Plain"),
            ("", ""),
        ] {
            assert_eq!(tail(text), asked);
        }
    }

    #[test]
    fn ids_that_went_are_told_as_ranges() {
        assert_eq!(ranges(&[1, 2, 3, 7, 9, 10]), "1-3 7 9-10");
        assert_eq!(ranges(&[4]), "4");
    }

    #[test]
    fn only_differences_are_told() {
        let told = Told {
            window: 1,
            controls: HashMap::from([(1, "a".into()), (2, "b".into()), (3, "c".into())]),
            texts: HashSet::from(["old".to_string()]),
        };
        let reading = Reading {
            window: 1,
            address: String::new(),
            lines: vec![
                Line::Control(1),
                Line::Control(2),
                Line::Control(4),
                Line::Text("old".into()),
                Line::Text("new".into()),
            ],
        };
        let now = HashMap::from([(1, "a".into()), (2, "B".into()), (4, "d".into())]);
        assert_eq!(
            changes(&told, &reading, &now),
            "changes since the last view:\n~ [2] B\n+ [4] d\n+ \"new\"\ngone: 3\n"
        );
    }
}
