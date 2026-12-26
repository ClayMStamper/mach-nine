//! Is this window done, or still busy? For windows that are only pixels.
//!
//! A small convolutional network looks at the screen before the act, the screen
//! now, and how the last third of a second moved. It is trained by
//! `train/contest.py`, where it beat the best hand-written rule.

use std::collections::VecDeque;
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::desktop;

const W: usize = 160;
const H: usize = 90;
const FRAMES: usize = 8;
/// How long an emptied window may take to fill again.
const EMPTY: Duration = Duration::from_secs(5);
const STILL: Duration = Duration::from_secs(3);
const STEP: Duration = Duration::from_millis(45);

/// Channels in, channels out, kernel size. Every layer halves the picture.
const LAYERS: [(usize, usize, usize); 4] = [(4, 8, 5), (8, 16, 3), (16, 24, 3), (24, 32, 3)];

fn weights() -> impl Iterator<Item = f32> {
    include_bytes!("busy.bin")
        .chunks_exact(4)
        .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

/// Above zero means busy.
fn score(mut x: Vec<f32>) -> f32 {
    let all: Vec<f32> = weights().collect();
    let mut rest = &all[..];
    let mut take = |n: usize| {
        let (these, others) = rest.split_at(n);
        rest = others;
        these
    };
    let (mut w, mut h) = (W, H);
    for (from, to, k) in LAYERS {
        let kernel = take(to * from * k * k);
        let bias = take(to);
        let pad = k / 2;
        let (nw, nh) = (w.div_ceil(2), h.div_ceil(2));
        let mut out = vec![0f32; to * nw * nh];
        for t in 0..to {
            for ny in 0..nh {
                for nx in 0..nw {
                    let mut sum = bias[t];
                    for f in 0..from {
                        for ky in 0..k {
                            let y = ny * 2 + ky;
                            if y < pad || y - pad >= h {
                                continue;
                            }
                            for kx in 0..k {
                                let x_at = nx * 2 + kx;
                                if x_at < pad || x_at - pad >= w {
                                    continue;
                                }
                                sum += kernel[((t * from + f) * k + ky) * k + kx]
                                    * x[(f * h + y - pad) * w + x_at - pad];
                            }
                        }
                    }
                    out[(t * nh + ny) * nw + nx] = sum.max(0.0);
                }
            }
        }
        (x, w, h) = (out, nw, nh);
    }
    let strongest = x
        .chunks(w * h)
        .map(|c| c.iter().copied().fold(0.0, f32::max));
    let last = LAYERS[3].1;
    let mut total = 0.0;
    for (a, b) in strongest.zip(take(last)) {
        total += a * b;
    }
    total + take(1)[0]
}

fn features(before: &[f32], frames: &VecDeque<Vec<f32>>) -> Vec<f32> {
    let mut out = before.to_vec();
    out.extend(&frames[frames.len() - 1]);
    let (mut mean, mut most) = (vec![0f32; W * H], vec![0f32; W * H]);
    for i in 1..frames.len() {
        for p in 0..W * H {
            let moved = (frames[i][p] - frames[i - 1][p]).abs();
            mean[p] += moved * 4.0 / (frames.len() - 1) as f32;
            most[p] = most[p].max(moved);
        }
    }
    out.extend(mean);
    out.extend(most);
    out
}

/// Whether the parts that hold still lost most of the detail they had: the old
/// page is gone and the new one has not come. Adverts move, so they do not count.
fn emptied(seen: &[f32]) -> bool {
    let (before, rest) = seen.split_at(W * H);
    let (now, moving) = (&rest[..W * H], &rest[2 * W * H..]);
    let detail = |picture: &[f32]| {
        (0..W * (H - 1))
            .filter(|&i| moving[i] < 0.03 && i % W < W - 1)
            .filter(|&i| {
                let (right, below) = (picture[i + 1], picture[i + W]);
                (picture[i] - right).abs().max((picture[i] - below).abs()) > 0.05
            })
            .count()
    };
    let had = detail(before);
    had > 60 && detail(now) * 4 < had
}

pub fn look() -> Vec<f32> {
    let pixels = desktop::grab(desktop::front_window(), W as i32, H as i32);
    pixels
        .chunks(4)
        .map(|p| (p[0] as f32 * 0.114 + p[1] as f32 * 0.587 + p[2] as f32 * 0.299) / 255.0)
        .collect()
}

/// `MACH9_RECORD=<folder>` keeps what it saw, for training on real windows.
fn record(seen: &[f32], busy: f32) {
    if let Some(folder) = std::env::var_os("MACH9_RECORD") {
        let when = std::time::SystemTime::UNIX_EPOCH
            .elapsed()
            .unwrap_or_default()
            .as_millis();
        let bytes: Vec<u8> = seen
            .iter()
            .map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8)
            .collect();
        let _ = std::fs::write(
            std::path::Path::new(&folder).join(format!("{when}_{busy:.2}.raw")),
            bytes,
        );
    }
}

/// Watches until the window looks done, or `most` has passed.
pub fn wait_until_done(before: &[f32], most: Duration) {
    let start = Instant::now();
    let mut frames = VecDeque::new();
    let mut done = 0;
    let mut moved = Instant::now();
    while start.elapsed() < most {
        let tick = Instant::now();
        frames.push_back(look());
        // Waiting shows itself by moving. Whatever this looks like, a picture
        // that has been still this long is not going anywhere.
        if let [.., a, b] = frames.make_contiguous()
            && a.iter().zip(b.iter()).any(|(a, b)| (a - b).abs() > 0.03)
        {
            moved = Instant::now();
        }
        if moved.elapsed() > STILL {
            return;
        }
        if frames.len() > FRAMES {
            frames.pop_front();
        }
        if frames.len() == FRAMES {
            let seen = features(before, &frames);
            let busy = score(seen.clone());
            record(&seen, busy);
            let empty = start.elapsed() < EMPTY && emptied(&seen);
            done = if busy < 0.0 && !empty { done + 1 } else { 0 };
            // One opinion can be a fluke; three in a row rarely are.
            if done == 3 {
                return;
            }
        }
        sleep(STEP.saturating_sub(tick.elapsed()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_empty_window_is_not_a_finished_one() {
        // Stripes, then the same with an advert, then only the advert.
        let stripes = |i: usize| if (i / W) % 6 < 3 { 0.2 } else { 0.8 };
        let page: Vec<f32> = (0..W * H).map(stripes).collect();
        let blank = vec![0.2; W * H];
        let advert: Vec<f32> = (0..W * H)
            .map(|i| if i < W * 8 { 0.5 } else { 0.0 })
            .collect();
        let seen = |now: &[f32]| [&page[..], now, &advert, &advert].concat();
        assert!(emptied(&seen(&blank)));
        assert!(!emptied(&seen(&page)));
        // The same page in other colours is still a page.
        let darker: Vec<f32> = page.iter().map(|v| v * 0.5).collect();
        assert!(!emptied(&seen(&darker)));
        // A window that was empty to begin with has nothing to lose.
        assert!(!emptied(&[&blank[..], &blank, &advert, &advert].concat()));
    }

    #[test]
    fn it_agrees_with_the_one_that_was_trained() {
        let examples = include_bytes!("../tests/ground/busy_examples.bin");
        let scores: Vec<f32> = examples
            .chunks(4 * W * H)
            .map(|e| score(e.iter().map(|b| *b as f32 / 255.0).collect()))
            .collect();
        println!("{scores:?}");
        assert!(scores[0] > 0.0 && scores[1] < 0.0, "{scores:?}");
    }

    #[test]
    fn every_weight_is_used() {
        let conv: usize = LAYERS.iter().map(|(f, t, k)| f * t * k * k + t).sum();
        assert_eq!(weights().count(), conv + LAYERS[3].1 + 1);
    }
}
