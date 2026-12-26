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
    let mut hash = DefaultHasher::new();
    (control.kind, &control.name).hash(&mut hash);
    hash.finish()
}

/// What fits, in order. What is on screen has first claim on the room, and
/// what is scrolled out of sight shares the rest, from the end nearest to it.
fn within(lines: &[(bool, String)], most: usize) -> (String, usize) {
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
    (out, keep.iter().filter(|k| !**k).count())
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

pub struct Ui {
    uia: IUIAutomation,
    cache: IUIAutomationCacheRequest,
    wanted: IUIAutomationCondition,
    /// The same, but only what is on screen now. A long chat has thousands of
    /// controls scrolled out of sight.
    in_sight: IUIAutomationCondition,
    numbers: HashMap<Vec<i32>, u32>,
    /// What is on screen now, by number.
    pub controls: HashMap<u32, Control>,
    /// Everything ever numbered: a control may come back from behind a dialog.
    known: HashMap<u32, Control>,
    told: Option<Told>,
    /// Marks of everything visible at the last reading.
    seen: HashSet<u64>,
    /// How many pieces of text were in sight, besides the title.
    texts: usize,
    pub address: String,
}

impl Ui {
    pub fn new() -> Result<Self> {
        unsafe {
            let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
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
            Ok(Ui {
                uia,
                cache,
                wanted,
                in_sight,
                numbers: HashMap::new(),
                controls: HashMap::new(),
                known: HashMap::new(),
                told: None,
                seen: HashSet::new(),
                texts: 0,
                address: String::new(),
            })
        }
    }

    // ------------------------------------------------------------ reading

    fn fetch(
        &self,
        root: &IUIAutomationElement,
        which: &IUIAutomationCondition,
    ) -> Result<Vec<(Vec<i32>, Control)>> {
        let mut out = Vec::new();
        unsafe {
            let found = root.FindAllBuildCache(TreeScope_Descendants, which, &self.cache)?;
            for i in 0..found.Length()? {
                let element = found.GetElement(i)?;
                if let Some(control) = read(&element) {
                    out.push((ints(&element, UIA_RuntimeIdPropertyId), control));
                }
            }
        }
        Ok(out)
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
        let window = unsafe { GetForegroundWindow() };
        let mut all = Vec::new();
        let fetch = |root: HWND| {
            let element = unsafe { self.uia.ElementFromHandle(root) };
            element
                .and_then(|e| self.fetch(&e, which))
                .unwrap_or_default()
        };
        // In the middle of a redraw Windows may answer with nothing at all.
        // That is a failure to look, not an empty screen.
        for _ in 0..8 {
            all = fetch(window);
            if !all.is_empty() {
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
        let mut in_form = false;
        let mut recent: Vec<(RECT, String)> = Vec::new();
        let mut text = String::new();
        self.controls.clear();
        self.seen = found
            .iter()
            .filter(|(_, c)| c.visible)
            .map(|(_, c)| mark(c))
            .collect();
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
        Reading {
            window: window.0 as isize,
            lines,
            address,
        }
    }

    /// Whether the window says too little in words to be worked by them alone.
    /// The frame around it (close, minimize, an address bar) does not count.
    pub fn sparse(&self) -> bool {
        let frame = [
            "minimize",
            "maximize",
            "restore",
            "close",
            "address and search bar",
            "",
        ];
        let controls = self
            .controls
            .values()
            .filter(|c| !frame.contains(&squash(&c.name).as_str()));
        !self.seen.is_empty() && controls.count() + self.texts < 3
    }

    /// Refreshes the controls without telling the model anything.
    pub fn refresh(&mut self) {
        self.read_window(false);
    }

    /// The host of a web page, or the program's name.
    pub fn place(&self) -> String {
        match host(&self.address) {
            Some(host) => host,
            None => desktop::program(unsafe { GetForegroundWindow() }),
        }
    }

    // ------------------------------------------------------------ telling

    /// Describes the screen: in full the first time, then only what changed.
    pub fn view(&mut self, full: bool, find: Option<&str>) -> String {
        let reading = self.read_window(find.is_some());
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
        let whole = self.whole(&reading);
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
            }
        }
        if said == whole {
            let others: Vec<String> = desktop::windows()
                .into_iter()
                .filter(|(w, _)| w.0 as isize != reading.window)
                .map(|(_, t)| clip(&t, 50))
                .take(12)
                .collect();
            header += &format!("other windows: {}\n", others.join(" | "));
        }
        self.told = Some(Told {
            window: reading.window,
            controls,
            texts,
        });
        header + &said
    }

    fn whole(&self, reading: &Reading) -> String {
        let tabs = reading
            .lines
            .iter()
            .filter(|l| matches!(l, Line::Control(id) if self.controls[id].kind == "tab"))
            .count();
        let mut lines: Vec<(bool, String)> = Vec::new();
        let mut hidden = 0;
        let mut last_name = String::new();
        for line in &reading.lines {
            let in_sight = match line {
                Line::Text(_) => true,
                Line::Control(id) => self.controls[id].visible,
            };
            let line = match line {
                Line::Text(text) => format!("{:?}\n", clip(text, 400)),
                Line::Control(id) => {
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
        }
        let (mut out, left_out) = within(&lines, MAX_VIEW);
        hidden += left_out;
        if hidden > 0 {
            out += &format!("({hidden} more not listed; use see with find)\n");
        }
        out
    }

    fn matching(&self, reading: &Reading, query: &str) -> String {
        let query = query.to_lowercase();
        let mut out = String::new();
        for line in &reading.lines {
            let line = match line {
                Line::Text(text) => format!("{text:?}\n"),
                Line::Control(id) => format!("[{id}] {}\n", self.controls[id].describe(true)),
            };
            if line.to_lowercase().contains(&query) && out.len() + line.len() < MAX_VIEW {
                out += &line;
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

    /// Whether some text or control name is on screen right now.
    pub fn shows(&mut self, wanted: &str) -> bool {
        let wanted = squash(wanted);
        let mut all = String::new();
        for (_, c) in self.glance().1 {
            if c.visible {
                all += &c.name;
                all.push(' ');
                if c.kind != "document" && !c.password {
                    all += &c.value;
                    all.push(' ');
                }
            }
        }
        squash(&all).contains(&wanted)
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
            busy |= emptied && start.elapsed() < Duration::from_secs(6);
            let now = hash.finish();
            if !busy && last == Some(now) {
                return true;
            }
            last = Some(now);
            sleep(Duration::from_millis(60));
        }
        false
    }

    // ------------------------------------------------------------ touching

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
        let mut control = self.find_again(id)?;
        if !control.enabled {
            return Err(format!("[{id}] {:?} is disabled", control.name));
        }
        if !control.visible {
            scroll_to(&control);
        }
        // Still, in view, and on top. Things in the way are often just leaving.
        let start = Instant::now();
        let mut nudged = false;
        let mut proofs = 0;
        let (x, y) = loop {
            sleep(Duration::from_millis(16));
            let next = self.find_again(id)?;
            let still = next.rect == control.rect && next.visible;
            control = next;
            let (x, y) = control.center();
            // Browsers answer the first time from a rough sketch and look
            // properly in the background, so only a repeated answer counts.
            proofs = if still && self.lands_on(&control, x, y) {
                proofs + 1
            } else {
                0
            };
            if proofs == 3 {
                return Ok((x, y));
            }
            // It may be only half in view, with its middle past the edge.
            if !nudged && start.elapsed() > Duration::from_millis(200) {
                nudged = true;
                scroll_to(&control);
            }
            if start.elapsed() > Duration::from_millis(1000) {
                if still {
                    break (x, y);
                }
                return Err(format!(
                    "[{id}] {:?} will not hold still or come into view",
                    control.name
                ));
            }
        };
        let under = unsafe {
            self.uia
                .ElementFromPoint(POINT { x, y })
                .and_then(|e| e.CurrentName())
        };
        let under = under.map(|n| text_of(&n)).unwrap_or_default();
        Err(format!(
            "[{id}] {:?} is covered by {:?}",
            control.name,
            clip(&under, 80)
        ))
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

    /// Options currently offered by any open list.
    pub fn options(&self) -> Vec<Control> {
        self.glance()
            .1
            .into_iter()
            .map(|(_, c)| c)
            .filter(|c| c.kind == "item" && c.visible && !c.name.is_empty())
            .collect()
    }
}

pub fn scroll_to(control: &Control) {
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

pub fn focus(control: &Control) -> bool {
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
fn host(address: &str) -> Option<String> {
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
    let password = flag(element, UIA_IsPasswordPropertyId);
    let has_value = flag(element, UIA_IsValuePatternAvailablePropertyId);
    Some(Control {
        kind,
        name: string(element, UIA_NamePropertyId),
        value: if has_value && !password {
            string(element, UIA_ValueValuePropertyId)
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
    fn what_is_on_screen_is_never_crowded_out() {
        let mut lines: Vec<(bool, String)> = (0..500)
            .map(|i| (false, format!("[{i}] button (off screen)\n")))
            .collect();
        lines.push((true, "\"the reply\"\n".into()));
        lines.push((false, "[501] button \"Submit\" (off screen)\n".into()));
        let (out, left_out) = within(&lines, 400);
        assert!(
            out.len() <= 400 && out.contains("the reply") && out.contains("Submit"),
            "{out}"
        );
        assert_eq!(out.lines().count() + left_out, lines.len());
        // With room for all, nothing changes.
        assert_eq!(within(&lines, 100_000).1, 0);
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
