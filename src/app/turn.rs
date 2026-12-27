//! Notices page turns in the live preview.

use crate::jpeg;
use std::time::{Duration, Instant};

/// Fires once after a page turn has finished and the view is steady again.
#[derive(Default)]
pub struct TurnDetector {
    prev: Vec<u8>,
    shot: Vec<u8>, // the view when it last fired
    moved: bool,
    same: bool,             // steady, and still showing what was captured
    still: Option<Instant>, // since when nothing moves
    quiet: Option<Instant>, // since when only a small part of the view moves
    last: Option<Instant>,
    lit: Option<(Instant, bool)>, // when the brightness was changed, and whether the page had been captured
}

const STEADY: Duration = Duration::from_millis(400);
/// The scanner takes about a second to change its exposure.
const DIMMING: Duration = Duration::from_secs(2);
/// A hand that never rests must not block the capture for ever.
const RESTLESS: Duration = Duration::from_millis(1800);

impl TurnDetector {
    /// Hears about a photo that somebody else asked for: this view must not trigger another.
    pub fn taken(&mut self, jpg: &[u8]) {
        if let Some((g, ..)) = green(jpg) {
            (self.prev, self.shot, self.moved) = (g.clone(), g, false);
        }
    }

    /// For a new connection: remembers only what the last page captured looked like.
    pub fn anew(self) -> Self {
        TurnDetector { shot: self.shot, ..Default::default() }
    }

    /// Hears that the brightness is being changed: a view that gets lighter or darker is no page turn.
    pub fn relit(&mut self, now: Instant) {
        if !self.moved {
            let known = self.lit.filter(|(t, _)| now - *t < DIMMING).map_or_else(|| self.knows(), |(_, k)| k);
            self.lit = Some((now, known));
        }
    }

    /// Whether the view is what was captured last.
    fn knows(&self) -> bool {
        !self.shot.is_empty() && differs(&self.shot, &self.prev) < 0.012
    }

    pub fn see(&mut self, jpg: &[u8], now: Instant) -> bool {
        if self.last.is_some_and(|t| now - t < Duration::from_millis(90)) {
            return false;
        }
        self.last = Some(now);
        let Some((g, w, h)) = green(jpg) else { return false };
        if let Some((t, known)) = self.lit {
            if now - t < DIMMING {
                if known {
                    self.shot.clone_from(&g);
                }
                (self.prev, self.still, self.quiet, self.same) = (g, None, None, false);
                return false;
            }
            self.lit = None;
        }
        let (delta, settling) = (differs(&self.prev, &g), patch_moves(&self.prev, &g, w, h));
        self.same = false;
        self.prev = g;
        if delta > 0.015 {
            (self.moved, self.still, self.quiet) = (true, None, None);
            return false;
        }
        let quiet = *self.quiet.get_or_insert(now);
        if settling {
            self.still = None; // one corner of the page is still coming down
        } else {
            self.still.get_or_insert(now);
        }
        if !(self.still.is_some_and(|t| now - t >= STEADY) || now - quiet >= RESTLESS) {
            return false;
        }
        let known = self.knows();
        if !self.moved {
            self.same = known;
            return false;
        }
        self.moved = false;
        if known {
            return false; // a hand passing over an unchanged page is not a turn
        }
        self.shot = self.prev.clone();
        true
    }

    pub fn same_page(&self) -> bool {
        self.same
    }
}

fn green(jpg: &[u8]) -> Option<(Vec<u8>, usize, usize)> {
    let (pix, w, h) = jpeg::decode(jpg, 8).ok()?;
    Some((pix.chunks_exact(3).map(|p| p[1]).collect(), w, h))
}

/// The share of the view that changed.
fn differs(a: &[u8], b: &[u8]) -> f64 {
    if a.len() != b.len() {
        return 1.0;
    }
    a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 22).count() as f64 / b.len() as f64
}

/// Reports motion in any small patch of the view, too local to show in the total.
fn patch_moves(a: &[u8], b: &[u8], w: usize, h: usize) -> bool {
    const N: usize = 12;
    if a.len() != b.len() {
        return true;
    }
    (0..h / N).any(|j| {
        (0..w / N).any(|i| {
            let row = |y: usize| y * w + i * N..y * w + (i + 1) * N;
            let sum: usize = (j * N..(j + 1) * N).flat_map(|y| a[row(y)].iter().zip(&b[row(y)])).map(|(a, b)| a.abs_diff(*b) as usize).sum();
            sum > 5 * N * N
        })
    })
}
