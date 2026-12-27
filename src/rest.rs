//! Whether the page has come to rest, and can be believed about where things are.
//!
//! A browser moves its page at once and tells of it up to half a second later. For
//! that while everything it says of places is old, and all of it agrees with itself.
//! The screen is not late. So a picture is kept from before each thing that could
//! move a page, and as long as nothing has moved there is nothing to wait for.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

use crate::desktop;

/// Edge took up to 525 ms.
const LATE: Duration = Duration::from_millis(620);
/// How soon a page begins to move, if it does.
const BEGINS: Duration = Duration::from_millis(100);
/// Pixels of the screen to one of the picture.
const COARSE: i32 = 4;

#[derive(Clone, Default)]
struct Picture {
    window: isize,
    at: RECT,
    wide: usize,
    grey: Vec<u8>,
}

struct Stir {
    before: Picture,
    lately: Picture,
    /// When something was last done, or last seen to move.
    last: Instant,
    /// Whether that was meant to move the page.
    scrolled: bool,
}

static STIR: Mutex<Option<Stir>> = Mutex::new(None);

fn stirred() -> MutexGuard<'static, Option<Stir>> {
    STIR.lock().unwrap_or_else(|e| e.into_inner())
}

fn look() -> Picture {
    let at = desktop::front_window();
    let (w, h) = ((at.right - at.left) / COARSE, (at.bottom - at.top) / COARSE);
    if w < 1 || h < 1 {
        return Picture::default();
    }
    let pixels = desktop::grab(at, w, h);
    let grey = pixels.as_chunks::<4>().0.iter();
    Picture {
        window: unsafe { GetForegroundWindow() }.0 as isize,
        at,
        wide: w as usize,
        grey: grey
            .map(|p| ((p[0] as u32 + 2 * p[1] as u32 + p[2] as u32) / 4) as u8)
            .collect(),
    }
}

/// Something is about to be done that may move the page.
pub fn stir(scrolls: bool) {
    let now = Instant::now();
    let mut stir = stirred();
    match &mut *stir {
        // What is still under way began with the picture from then.
        Some(s) if s.last.elapsed() < LATE => {
            s.last = now;
            s.scrolled |= scrolls;
        }
        _ => {
            let before = look();
            *stir = Some(Stir {
                lately: before.clone(),
                before,
                last: now,
                scrolled: scrolls,
            });
        }
    }
}

/// Whether a thing can be believed to be where it is said to be. `new` is for
/// what was not there before, such as what a list offers.
pub fn is_at_rest(thing: RECT, new: bool) -> bool {
    let mut stir = stirred();
    let Some(s) = &mut *stir else {
        return true;
    };
    let now = look();
    if now.window != s.before.window || now.at != s.before.at {
        // Another window, of which nothing is known from before.
        let waited = s.last.elapsed() > LATE;
        if waited {
            *stir = None;
        }
        return waited;
    }
    if has_shifted(&s.lately, &now) {
        s.last = Instant::now();
    }
    let place = !new || s.scrolled;
    let moved = has_shifted(&s.before, &now) || place && looks_different(&s.before, &now, thing);
    s.lately = now;
    if !moved {
        return s.last.elapsed() > BEGINS;
    }
    let waited = s.last.elapsed() > LATE;
    if waited {
        *stir = None;
    }
    waited
}

/// Whether most of what was to be seen is no longer on the same height. A list
/// that opens, a letter that is typed or a caret leaves the rest as it was.
fn has_shifted(before: &Picture, now: &Picture) -> bool {
    if before.wide != now.wide || before.grey.len() != now.grey.len() || before.wide == 0 {
        return true;
    }
    let rows = before
        .grey
        .chunks(before.wide)
        .zip(now.grey.chunks(now.wide));
    let (mut told, mut same) = (0, 0);
    for (a, b) in rows {
        let (low, high) = a.iter().fold((255, 0), |(l, h), v| (l.min(*v), h.max(*v)));
        if high - low < 24 {
            continue;
        }
        told += 1;
        let differ = a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 12);
        same += u32::from(differ.count() * 100 <= a.len());
    }
    if told < 8 {
        return before.grey != now.grey;
    }
    same * 100 < told * 40
}

/// Whether the place itself looks different, leaving out its edge.
fn looks_different(before: &Picture, now: &Picture, place: RECT) -> bool {
    let rows = now.grey.len() / now.wide.max(1);
    let across = |v: i32| ((v - now.at.left) / COARSE).clamp(0, now.wide as i32) as usize;
    let down = |v: i32| ((v - now.at.top) / COARSE).clamp(0, rows as i32) as usize;
    let (left, right) = (across(place.left + 4), across(place.right - 4));
    let (top, bottom) = (down(place.top + 4), down(place.bottom - 4));
    let mut differ = 0;
    for y in top..bottom {
        for x in left..right {
            let i = y * now.wide + x;
            differ += u32::from(before.grey[i].abs_diff(now.grey[i]) > 16);
        }
    }
    differ > 2
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A page of text lines, this far down.
    fn page(off: usize) -> Picture {
        let (wide, high) = (200, 150);
        let line = |x: usize, y: usize| {
            let y = y + off;
            if y % 10 < 3 && (x * 7 + y / 10 * 13) % 11 < 6 {
                30
            } else {
                250
            }
        };
        Picture {
            window: 1,
            at: RECT {
                left: 0,
                top: 0,
                right: 800,
                bottom: 600,
            },
            wide,
            grey: (0..wide * high).map(|i| line(i % wide, i / wide)).collect(),
        }
    }

    fn with(mut p: Picture, x: usize, y: usize, w: usize, h: usize, grey: u8) -> Picture {
        for r in y..y + h {
            p.grey[r * p.wide + x..r * p.wide + x + w].fill(grey);
        }
        p
    }

    #[test]
    fn a_page_that_scrolls_is_told_from_one_that_changes() {
        let still = page(0);
        for off in [3, 10, 25, 70] {
            assert!(has_shifted(&still, &page(off)), "{off}");
        }
        assert!(!has_shifted(&still, &page(0)));
        assert!(
            !has_shifted(&still, &with(page(0), 40, 40, 1, 5, 0)),
            "a caret"
        );
        assert!(
            !has_shifted(&still, &with(page(0), 20, 50, 150, 60, 255)),
            "an open list"
        );
        // A bar that stays where it is does not make it rest.
        let bar = |p| with(with(p, 0, 0, 200, 14, 90), 10, 4, 30, 5, 250);
        assert!(has_shifted(&bar(page(0)), &bar(page(33))));
    }

    #[test]
    fn a_place_that_looks_different_is_no_proof() {
        let place = RECT {
            left: 100,
            top: 200,
            right: 180,
            bottom: 256,
        };
        assert!(!looks_different(&page(0), &page(0), place));
        assert!(looks_different(&page(0), &page(4), place));
        // Something beside it is not its business, and neither is its edge.
        assert!(!looks_different(
            &page(0),
            &with(page(0), 60, 50, 40, 14, 0),
            place
        ));
        // Half outside the window, or wholly.
        for top in [-30, 590, 900] {
            looks_different(
                &page(0),
                &page(4),
                RECT {
                    top,
                    bottom: top + 56,
                    ..place
                },
            );
        }
    }
}
