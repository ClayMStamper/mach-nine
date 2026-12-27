//! Smooth shapes and text on see-through windows that no click can hit.

use std::sync::Once;

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

/// Red, green, blue and how solid.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Color(pub u8, pub u8, pub u8, pub u8);

#[derive(Clone, Copy, PartialEq)]
pub enum Weight {
    Plain,
    Bold,
}

/// Left, top, right, bottom.
type Area = (f32, f32, f32, f32);
type Point = (f32, f32);

pub struct Canvas {
    pub width: i32,
    pub height: i32,
    /// Blue, green, red, alpha, with the colors already dimmed by the alpha.
    pixels: Vec<[u8; 4]>,
}

/// How far a point is outside a rectangle with round corners; negative inside.
fn outside(p: Point, (l, t, r, b): Area, round: f32) -> f32 {
    let round = round.min((r - l) / 2.0).min((b - t) / 2.0).max(0.0);
    let dx = ((l + r) / 2.0 - p.0).abs() - (r - l) / 2.0 + round;
    let dy = ((t + b) / 2.0 - p.1).abs() - (b - t) / 2.0 + round;
    let corner = (dx.max(0.0).powi(2) + dy.max(0.0).powi(2)).sqrt();
    corner + dx.max(dy).min(0.0) - round
}

fn from_line(p: Point, a: Point, b: Point) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let along = ((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy).max(1e-6);
    let along = along.clamp(0.0, 1.0);
    (p.0 - a.0 - dx * along).hypot(p.1 - a.1 - dy * along)
}

impl Canvas {
    pub fn new(width: i32, height: i32) -> Self {
        // No screen is larger, and nothing is worth more memory than that.
        let (width, height) = (width.clamp(1, 8192), height.clamp(1, 8192));
        Canvas {
            width,
            height,
            pixels: vec![[0; 4]; (width * height) as usize],
        }
    }

    fn blend(&mut self, x: i32, y: i32, color: Color, cover: f32) {
        let alpha = cover.clamp(0.0, 1.0) * color.3 as f32 / 255.0;
        if alpha <= 0.0 {
            return;
        }
        let pixel = &mut self.pixels[(y * self.width + x) as usize];
        let over = [color.2, color.1, color.0, 255];
        for (now, new) in pixel.iter_mut().zip(over) {
            *now = (new as f32 * alpha + *now as f32 * (1.0 - alpha)).round() as u8;
        }
    }

    /// Paints wherever `distance` says that a point is inside, softly at the edge.
    fn shape(&mut self, area: Area, color: Color, distance: impl Fn(Point) -> f32) {
        let clamp = |v: f32, most: i32| (v as i32).clamp(0, most);
        let (left, right) = (
            clamp(area.0 - 1.0, self.width),
            clamp(area.2 + 2.0, self.width),
        );
        let (top, bottom) = (
            clamp(area.1 - 1.0, self.height),
            clamp(area.3 + 2.0, self.height),
        );
        for y in top..bottom {
            for x in left..right {
                let d = distance((x as f32 + 0.5, y as f32 + 0.5));
                self.blend(x, y, color, 0.5 - d);
            }
        }
    }

    pub fn fill(&mut self, area: Area, round: f32, color: Color) {
        self.shape(area, color, |p| outside(p, area, round));
    }

    /// A line of this thickness just inside the edge.
    pub fn outline(&mut self, area: Area, round: f32, thick: f32, color: Color) {
        let edge = |p| (outside(p, area, round) + thick / 2.0).abs() - thick / 2.0;
        // The inside of a large frame is empty: only its four sides are looked at.
        let (l, t, r, b) = area;
        let reach = (thick + round.max(0.0)).ceil() + 1.0;
        if b - t <= 2.0 * reach + 2.0 {
            return self.shape(area, color, edge);
        }
        // Whole rows, so that no pixel is painted twice.
        let (upper, lower) = ((t + reach).floor(), (b - reach).floor());
        let rows = |from: f32, to: f32| from as i32..to as i32;
        for (rows, sides) in [
            (rows(t.floor(), upper), false),
            (rows(upper, lower), true),
            (rows(lower, b.ceil()), false),
        ] {
            for y in rows.start.max(0)..rows.end.min(self.height) {
                let (left, right) = (l.floor() as i32, r.ceil() as i32);
                let side = reach as i32;
                for x in left.max(0)..right.min(self.width) {
                    if sides && x >= left + side && x < right - side {
                        continue;
                    }
                    let d = edge((x as f32 + 0.5, y as f32 + 0.5));
                    self.blend(x, y, color, 0.5 - d);
                }
            }
        }
    }

    pub fn stroke(&mut self, a: Point, b: Point, thick: f32, color: Color) {
        let h = thick / 2.0;
        let area = (
            a.0.min(b.0) - h,
            a.1.min(b.1) - h,
            a.0.max(b.0) + h,
            a.1.max(b.1) + h,
        );
        self.shape(area, color, |p| from_line(p, a, b) - h);
    }

    /// A filled shape with corners, made larger by `grow` on every side.
    pub fn polygon(&mut self, points: &[Point], grow: f32, color: Color) {
        let all = |f: fn(f32, f32) -> f32, x: bool| {
            let values = points.iter().map(|p| if x { p.0 } else { p.1 });
            values.reduce(f).unwrap_or(0.0)
        };
        let area = (
            all(f32::min, true) - grow,
            all(f32::min, false) - grow,
            all(f32::max, true) + grow,
            all(f32::max, false) + grow,
        );
        let sides = || (0..points.len()).map(|i| (points[i], points[(i + 1) % points.len()]));
        self.shape(area, color, |p| {
            let near = sides()
                .map(|(a, b)| from_line(p, a, b))
                .fold(f32::MAX, f32::min);
            let crossed = sides().filter(|(a, b)| {
                (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0
            });
            let inside = crossed.count() % 2 == 1;
            (if inside { -near } else { near }) - grow
        });
    }

    /// One line of text, shortened to fit, in the middle of the area's height.
    pub fn text(&mut self, text: &str, area: Area, size: f32, weight: Weight, color: Color) {
        let (left, top) = (area.0.round() as i32, area.1.round() as i32);
        let (w, h) = (
            (area.2 - area.0).ceil() as i32,
            (area.3 - area.1).ceil() as i32,
        );
        if w <= 0 || h <= 0 || text.is_empty() {
            return;
        }
        let Some(sheet) = Sheet::new(w, h) else {
            return;
        };
        unsafe {
            let font = SelectObject(sheet.dc, font(size, weight).into());
            SetBkMode(sheet.dc, TRANSPARENT);
            SetTextColor(sheet.dc, COLORREF(0xff_ffff));
            let mut units: Vec<u16> = text.encode_utf16().collect();
            let mut r = RECT {
                left: 0,
                top: 0,
                right: w,
                bottom: h,
            };
            let how = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS;
            DrawTextW(sheet.dc, &mut units, &mut r, how);
            let _ = GdiFlush();
            SelectObject(sheet.dc, font);
        }
        let ink = sheet.pixels();
        for y in 0..h {
            for x in 0..w {
                let (at_x, at_y) = (left + x, top + y);
                if (0..self.width).contains(&at_x) && (0..self.height).contains(&at_y) {
                    let cover = ink[(y * w + x) as usize][1] as f32 / 255.0;
                    self.blend(at_x, at_y, color, cover);
                }
            }
        }
    }

    /// A piece of it, for a window of its own.
    pub fn part(&self, x: i32, y: i32, width: i32, height: i32) -> Canvas {
        let mut part = Canvas::new(width, height);
        for (row, line) in part.pixels.chunks_mut(part.width as usize).enumerate() {
            for (column, pixel) in line.iter_mut().enumerate() {
                let (x, y) = (x + column as i32, y + row as i32);
                if (0..self.width).contains(&x) && (0..self.height).contains(&y) {
                    *pixel = self.pixels[(y * self.width + x) as usize];
                }
            }
        }
        part
    }

    /// Everything that is painted at all, in runs from left to right.
    fn runs(&self) -> Vec<RECT> {
        let mut runs: Vec<RECT> = Vec::new();
        for (y, row) in self.pixels.chunks(self.width as usize).enumerate() {
            let mut x = 0;
            while x < row.len() {
                let seen = |p: &[u8; 4]| p[3] > 0;
                let Some(from) = row[x..].iter().position(seen).map(|n| x + n) else {
                    break;
                };
                let to = row[from..].iter().position(|p| !seen(p));
                let to = to.map_or(row.len(), |n| from + n);
                runs.push(RECT {
                    left: from as i32,
                    top: y as i32,
                    right: to as i32,
                    bottom: y as i32 + 1,
                });
                x = to;
            }
        }
        runs
    }

    fn region(&self) -> Option<HRGN> {
        let runs = self.runs();
        let head = RGNDATAHEADER {
            dwSize: size_of::<RGNDATAHEADER>() as u32,
            iType: RDH_RECTANGLES,
            nCount: runs.len() as u32,
            nRgnSize: 0,
            rcBound: RECT {
                left: 0,
                top: 0,
                right: self.width,
                bottom: self.height,
            },
        };
        // The header, and the rectangles right behind it: eight numbers, then four each.
        let mut data: Vec<i32> = Vec::with_capacity(8 + runs.len() * 4);
        data.extend([head.dwSize as i32, head.iType as i32, head.nCount as i32, 0]);
        for r in std::iter::once(&head.rcBound).chain(&runs) {
            data.extend([r.left, r.top, r.right, r.bottom]);
        }
        let region =
            unsafe { ExtCreateRegion(None, (data.len() * 4) as u32, data.as_ptr().cast()) };
        (!region.is_invalid()).then_some(region)
    }

    /// How high text is when it is broken into lines of this width.
    pub fn measure_lines(text: &str, size: f32, width: f32) -> f32 {
        let Some(sheet) = Sheet::new(1, 1) else {
            return 0.0;
        };
        let mut r = RECT {
            right: width as i32,
            ..Default::default()
        };
        unsafe {
            let font = SelectObject(sheet.dc, font(size, Weight::Plain).into());
            let mut units: Vec<u16> = text.encode_utf16().collect();
            let how = DT_CALCRECT | DT_WORDBREAK | DT_NOPREFIX | DT_EDITCONTROL;
            DrawTextW(sheet.dc, &mut units, &mut r, how);
            SelectObject(sheet.dc, font);
        }
        r.bottom as f32
    }

    /// Copies it into a window that is being painted.
    pub fn onto(&self, dc: HDC) {
        if let Some(mut sheet) = Sheet::new(self.width, self.height) {
            sheet.pixels_mut().copy_from_slice(&self.pixels);
            unsafe {
                let from = Some(sheet.dc);
                let _ = BitBlt(dc, 0, 0, self.width, self.height, from, 0, 0, SRCCOPY);
            }
        }
    }

    pub fn measure(text: &str, size: f32, weight: Weight) -> f32 {
        let Some(sheet) = Sheet::new(1, 1) else {
            return 0.0;
        };
        let mut extent = SIZE::default();
        unsafe {
            let font = SelectObject(sheet.dc, font(size, weight).into());
            let units: Vec<u16> = text.encode_utf16().collect();
            let _ = GetTextExtentPoint32W(sheet.dc, &units, &mut extent);
            SelectObject(sheet.dc, font);
        }
        extent.cx as f32
    }
}

/// Fonts are kept: there are only a few sizes of them.
pub fn font(size: f32, weight: Weight) -> HFONT {
    thread_local! {
        static FONTS: std::cell::RefCell<Vec<((i32, bool), HFONT)>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    let key = (size.round() as i32, weight == Weight::Bold);
    FONTS.with_borrow_mut(|fonts| {
        if let Some((_, font)) = fonts.iter().find(|(k, _)| *k == key) {
            return *font;
        }
        let font = unsafe {
            CreateFontW(
                -key.0,
                0,
                0,
                0,
                if key.1 { 600 } else { 400 },
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                ANTIALIASED_QUALITY,
                0,
                w!("Segoe UI"),
            )
        };
        fonts.push((key, font));
        font
    })
}

/// A picture in memory that Windows can draw into.
struct Sheet {
    dc: HDC,
    bitmap: HBITMAP,
    before: HGDIOBJ,
    bits: *mut [u8; 4],
    count: usize,
}

impl Sheet {
    fn new(width: i32, height: i32) -> Option<Self> {
        unsafe {
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height, // from the top down
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits = std::ptr::null_mut();
            let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)
            else {
                let _ = DeleteDC(dc);
                return None;
            };
            let before = SelectObject(dc, bitmap.into());
            Some(Sheet {
                dc,
                bitmap,
                before,
                bits: bits.cast(),
                count: (width * height) as usize,
            })
        }
    }

    fn pixels(&self) -> &[[u8; 4]] {
        unsafe { std::slice::from_raw_parts(self.bits, self.count) }
    }

    fn pixels_mut(&mut self) -> &mut [[u8; 4]] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.count) }
    }
}

impl Drop for Sheet {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.before);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

// ---------------------------------------------------------------- windows

/// A window that shows one canvas, over everything, in nobody's way. It belongs to
/// the thread that made it.
pub struct Pane {
    window: HWND,
    at: Option<(i32, i32)>,
    visible: std::cell::Cell<bool>,
    opacity: u8,
}

impl Pane {
    pub fn new() -> Option<Self> {
        static REGISTER: Once = Once::new();
        unsafe extern "system" fn procedure(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(h, m, w, l) }
        }
        unsafe {
            REGISTER.call_once(|| {
                let class = WNDCLASSW {
                    lpfnWndProc: Some(procedure),
                    hInstance: GetModuleHandleW(None).unwrap_or_default().into(),
                    lpszClassName: w!("MachNineShow"),
                    ..Default::default()
                };
                RegisterClassW(&class);
            });
            let window = CreateWindowExW(
                WS_EX_TOPMOST
                    | WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_LAYERED
                    | WS_EX_TRANSPARENT,
                w!("MachNineShow"),
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            )
            .ok()?;
            // For looking at the show itself, it can be let into pictures.
            if std::env::var_os("MACH9_SHOW_IN_PICTURES").is_none() {
                let hidden = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
                if let Err(error) = hidden {
                    // It would be in the model's pictures, so there is no show.
                    let why = error.to_string();
                    crate::trace::event("no show", serde_json::json!({"why": why}));
                    let _ = DestroyWindow(window);
                    return None;
                }
            }
            Some(Pane {
                window,
                at: None,
                visible: false.into(),
                opacity: 255,
            })
        }
    }

    pub fn drawn(&self) -> bool {
        self.at.is_some()
    }

    /// It has to be painted anew before it shows again.
    pub fn forget(&mut self) {
        self.at = None;
    }

    pub fn put(&mut self, canvas: &Canvas, x: i32, y: i32) {
        let Some(mut sheet) = Sheet::new(canvas.width, canvas.height) else {
            return;
        };
        sheet.pixels_mut().copy_from_slice(&canvas.pixels);
        let (at, size) = (
            POINT { x, y },
            SIZE {
                cx: canvas.width,
                cy: canvas.height,
            },
        );
        let blend = self.blend();
        unsafe {
            let _ = UpdateLayeredWindow(
                self.window,
                None,
                Some(&at),
                Some(&size),
                Some(sheet.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
        // Where nothing is painted there is no window either, whoever asks.
        let region = canvas.region();
        unsafe { SetWindowRgn(self.window, region, false) };
        self.at = Some((x, y));
        self.show();
    }

    fn blend(&self) -> BLENDFUNCTION {
        BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: self.opacity,
            AlphaFormat: AC_SRC_ALPHA as u8,
        }
    }

    pub fn set_opacity(&mut self, opacity: f32) {
        let opacity = (opacity.clamp(0.0, 1.0) * 255.0) as u8;
        if std::mem::replace(&mut self.opacity, opacity) != opacity && self.drawn() {
            let blend = self.blend();
            unsafe {
                let _ = UpdateLayeredWindow(
                    self.window,
                    None,
                    None,
                    None,
                    None,
                    None,
                    COLORREF(0),
                    Some(&blend),
                    ULW_ALPHA,
                );
            }
        }
    }

    pub fn move_to(&mut self, x: i32, y: i32) {
        if self.at != Some((x, y)) {
            self.at = Some((x, y));
            let how = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
            let _ = unsafe { SetWindowPos(self.window, None, x, y, 0, 0, how) };
        }
        self.show();
    }

    fn show(&self) {
        if !self.visible.replace(true) {
            let _ = unsafe { ShowWindow(self.window, SW_SHOWNOACTIVATE) };
        }
    }

    pub fn hide(&self) {
        if self.visible.replace(false) {
            let _ = unsafe { ShowWindow(self.window, SW_HIDE) };
        }
    }

    /// Over whatever has come up since, such as an open list.
    pub fn raise(&self) {
        let how = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
        let _ = unsafe { SetWindowPos(self.window, Some(HWND_TOPMOST), 0, 0, 0, 0, how) };
    }
}

/// Lets the windows of this thread answer what Windows asks of them.
pub fn pump() {
    let mut message = MSG::default();
    unsafe {
        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&message);
        }
    }
}

fn monitor_of(x: i32, y: i32) -> HMONITOR {
    unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) }
}

pub fn monitor_at(x: i32, y: i32) -> RECT {
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = unsafe { GetMonitorInfoW(monitor_of(x, y), &mut info) };
    info.rcMonitor
}

/// How much larger than usual things are drawn on that monitor.
pub fn scale_at(x: i32, y: i32) -> f32 {
    let (mut dpi, mut same) = (96, 96);
    let _ = unsafe { GetDpiForMonitor(monitor_of(x, y), MDT_EFFECTIVE_DPI, &mut dpi, &mut same) };
    dpi as f32 / 96.0
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: Color = Color(255, 0, 0, 255);

    fn at(c: &Canvas, x: i32, y: i32) -> [u8; 4] {
        c.pixels[(y * c.width + x) as usize]
    }

    #[test]
    fn shapes_are_where_they_should_be() {
        let mut c = Canvas::new(100, 60);
        c.fill((10.0, 10.0, 90.0, 50.0), 12.0, RED);
        assert_eq!(at(&c, 50, 30), [0, 0, 255, 255]);
        assert_eq!(at(&c, 11, 11)[3], 0, "the corner is round");
        assert_eq!(at(&c, 5, 30)[3], 0);
        let mut c = Canvas::new(100, 60);
        c.outline((0.0, 0.0, 100.0, 60.0), 8.0, 3.0, RED);
        assert_eq!(at(&c, 1, 30)[3], 255);
        assert_eq!(at(&c, 98, 30)[3], 255);
        assert_eq!(at(&c, 50, 1)[3], 255);
        assert_eq!(at(&c, 50, 58)[3], 255);
        assert_eq!(at(&c, 50, 30)[3], 0, "a frame is empty inside");
        let mut c = Canvas::new(40, 40);
        c.polygon(&[(5.0, 5.0), (35.0, 5.0), (5.0, 35.0)], 0.0, RED);
        assert_eq!(at(&c, 10, 10)[3], 255);
        assert_eq!(at(&c, 33, 33)[3], 0);
    }

    #[test]
    fn a_frame_has_a_hole_in_it() {
        let mut c = Canvas::new(200, 60);
        c.outline((0.0, 0.0, 200.0, 60.0), 8.0, 3.0, RED);
        let region = c.region().unwrap();
        let has = |x, y| unsafe { PtInRegion(region, x, y) }.as_bool();
        assert!(has(1, 30) && has(100, 1) && has(198, 30));
        assert!(!has(100, 30) && !has(20, 20) && !has(0, 0));
        assert!(Canvas::new(20, 20).runs().is_empty());
        assert_eq!(at(&c.part(190, 20, 20, 20), 8, 5)[3], 255);
        assert_eq!(at(&c.part(190, 20, 20, 20), 15, 5)[3], 0, "past the edge");
        let _ = unsafe { DeleteObject(region.into()) };
    }

    #[test]
    fn colors_are_dimmed_by_what_shows_through() {
        let mut c = Canvas::new(3, 3);
        c.fill((0.0, 0.0, 3.0, 3.0), 0.0, Color(200, 100, 50, 128));
        let [b, g, r, a] = at(&c, 1, 1);
        assert!((127..=129).contains(&a));
        assert!((99..=101).contains(&r) && (49..=51).contains(&g) && (24..=26).contains(&b));
    }

    #[test]
    fn text_is_written_and_kept_within_its_area() {
        let mut c = Canvas::new(120, 30);
        c.text(
            &"wide words ".repeat(20),
            (10.0, 0.0, 60.0, 30.0),
            14.0,
            Weight::Plain,
            RED,
        );
        let inked = |x: std::ops::Range<i32>| {
            x.flat_map(|x| (0..30).map(move |y| (x, y)))
                .any(|(x, y)| at(&c, x, y)[3] > 0)
        };
        assert!(inked(10..60) && !inked(0..10) && !inked(60..120));
        assert!(Canvas::measure("wide", 14.0, Weight::Bold) > 10.0);
        c.text(
            "漢字 🎉 ",
            (-50.0, -5.0, 400.0, 90.0),
            14.0,
            Weight::Bold,
            RED,
        );
    }

    #[test]
    fn nothing_that_is_painted_breaks_it() {
        crate::chance::often(300, |c| {
            let mut n = || c.below(400) as f32 - 150.0;
            let mut canvas = Canvas::new(n() as i32, n() as i32);
            let area = (n(), n(), n(), n());
            canvas.fill(area, n(), RED);
            canvas.outline(area, n(), n(), RED);
            canvas.stroke((n(), n()), (n(), n()), n(), RED);
            canvas.polygon(&[(n(), n()), (n(), n()), (n(), n())], n(), RED);
        });
    }
}
