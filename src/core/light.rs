//! Knows how bright white paper would be anywhere on a page, and so what is paper, what is shade
//! and what is a picture.
//!
//! The lamps are part of the scanner. How they light the desk was fitted to 230 pages of four
//! books, where it is right to 1 % for half of the paper and to 4 % for 95 % of it, given the
//! height and slope that the laser measured. What is left is one smooth surface per page.

use super::clean::{gauss, Field, Tones};
use super::img::*;
use super::laser::lerp;
use super::layout::{Pt, Sheet, Side, FOCAL_RATIO, SHEET_COLS};
use crate::par;

const CELL: usize = 12;

/// How a colour comes out: `px::tone` makes what is nearly grey quite grey.
fn shown(c: [f64; 3], t: Tones) -> [f64; 3] {
    let l = 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2];
    let d = c.iter().copied().fold(0.0, f64::max) - c.iter().copied().fold(1.0, f64::min);
    let k = clamp(d * 8.0 - 0.5, 0.0, 1.0);
    c.map(|v| t.of(l + (v - l) * k))
}

/// Logarithms of the light on white paper: overall, red to green and blue to green. By powers
/// x^i y^j over the photo, then nearness to the camera, incidence and slope.
const LAMP: [[f64; 17]; 3] = [
    [-0.2756, -0.5257, 0.2382, 0.5472, -0.0298, 0.2992, -0.0548, -0.2906, -0.0635, 0.0684, 0.1302, 0.0992, -0.5414, -0.2318, 0.6447, 0.5343, -0.0394],
    [0.0360, -0.0168, -0.0486, 0.0566, 0.0169, 0.0334, -0.0224, -0.1134, -0.0482, -0.0195, 0.1902, -0.0540, -0.0638, 0.1150, -0.0035, -0.0309, 0.0273],
    [-0.0223, -0.0178, 0.0055, -0.0691, -0.0115, 0.0565, 0.0954, 0.0154, -0.0182, -0.0044, -0.0782, 0.0375, -0.0714, -0.0560, 0.0350, 0.0014, -0.0014],
];
/// White paper in the middle of the desk at the usual brightness.
pub const WHITE: [f64; 3] = [200.0, 201.0, 193.0];

/// The light at a place on the photo, for paper at a distance from the camera (desk = 1) that
/// rises to the right by `slope`.
pub(super) fn lamp(p: Pt, deep: f64, slope: f64) -> [f64; 3] {
    let (x, y) = (2.0 * clamp(p.x, 0.0, 1.0) - 1.0, 2.0 * (clamp(p.y, 0.0, 0.75) - 0.375));
    let slope = clamp(slope, -1.5, 1.5);
    let mut terms = [0.0; 17];
    let mut n = 0;
    for i in 0..5 {
        for j in 0..5 - i {
            if i + j > 0 {
                terms[n] = x.powi(i) * y.powi(j);
                n += 1;
            }
        }
    }
    let toward = (1.0 + slope * (p.x - 0.5) / FOCAL_RATIO) / (1.0 + slope * slope).sqrt();
    (terms[14], terms[15], terms[16]) = (-deep.ln(), toward.max(0.2).ln(), slope);
    let [all, red, blue] = LAMP.map(|c| c.iter().zip(&terms).map(|(a, b)| a * b).sum::<f64>().exp());
    [all * red, all, all * blue]
}

/// The colour that most of a square is at least as dark as: paper, if there is any.
fn lightest(m: &Img, skip: Option<&[bool]>, i: usize, j: usize) -> Option<[f64; 3]> {
    let mut hist = [[0u16; 256]; 3];
    let mut n = 0;
    for y in j * CELL..m.h.min((j + 1) * CELL) {
        for x in i * CELL..m.w.min((i + 1) * CELL) {
            let k = y * m.w + x;
            if skip.is_some_and(|s| s[k]) {
                continue;
            }
            n += 1;
            for c in 0..3 {
                hist[c][m.pix[k * 3 + c] as usize] += 1;
            }
        }
    }
    (n >= CELL * CELL / 4).then(|| {
        hist.map(|h| {
            let mut s = 0;
            h.iter().position(|&q| { s += q as usize; s >= n * 4 / 5 }).unwrap_or(0) as f64
        })
    })
}

/// The terms of a smooth surface.
const T: usize = 10;

/// How a colour differs from grey: red to green and blue to green.
fn hue(c: [f64; 3], dark: f64) -> [f64; 2] {
    [((c[0] + dark) / (c[1] + dark)).ln(), ((c[2] + dark) / (c[1] + dark)).ln()]
}

fn bright(c: [f64; 3]) -> f64 {
    0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2]
}

/// A small page in squares, compared with white paper in the light of the lamps.
pub struct Lit {
    w: usize,
    h: usize,
    lamp: Vec<[f64; 3]>,
    seen: Vec<Option<[f64; 3]>>, // relative to the lamp
    off: Vec<bool>, // beyond the page
    known: bool, // the shape of the page, and so how the lamps shine on it
    fades: bool, // in print, and not for want of light
    shade: Option<Vec<[f64; 3]>>, // on what is seen now
}

impl Lit {
    /// `at` turns a place on the picture into one on the photo as the camera took it.
    pub fn new(m: &Img, s: &Sheet, at: impl Fn(Pt) -> Pt + Sync) -> Lit {
        let (w, h) = (m.w.div_ceil(CELL), m.h.div_ceil(CELL));
        let deep = |u: f64| s.deep.as_ref().map_or(1.0, |d| lerp(d, clamp(u, 0.0, 1.0) * (SHEET_COLS - 1) as f64));
        let lamp = par::map(w * h, |k| {
            let (u, v) = (((k % w) as f64 + 0.5) / w as f64, ((k / w) as f64 + 0.5) / h as f64);
            let slope = if s.deep.is_some() {
                let (a, b) = ((u - 0.023).max(0.0), (u + 0.023).min(1.0));
                let over = |u: f64| (s.at(u, v).x - 0.5) * deep(u);
                (deep(a) - deep(b)) * FOCAL_RATIO / (over(b) - over(a)).max(1e-6)
            } else {
                0.0
            };
            lamp(at(s.at(u, v)), deep(u), slope)
        });
        let mut l = Lit { w, h, lamp, seen: Vec::new(), off: vec![false; w * h], known: s.deep.is_some(), fades: false, shade: None };
        l.look(m, None, None);
        l
    }

    /// Looks at the page again, but for what is to be skipped. Some of that may lie beyond it.
    pub fn look(&mut self, m: &Img, skip: Option<&[bool]>, beyond: Option<&[bool]>) {
        let (w, lamp) = (self.w, &self.lamp);
        self.shade = None;
        self.seen = par::map(w * self.h, |k| lightest(m, skip, k % w, k / w).map(|c| [0, 1, 2].map(|i| c[i] / lamp[k][i])));
        if let Some(o) = beyond {
            self.off = (0..w * self.h).map(|k| o[(k / w * CELL + CELL / 2).min(m.h - 1) * m.w + (k % w * CELL + CELL / 2).min(m.w - 1)]).collect();
        }
    }

    /// The light of the lamps alone, for a page where shade and print cannot be told apart.
    pub fn plain(&self) -> Field {
        let v = std::array::from_fn(|c| {
            let mut seen: Vec<f64> = self.seen.iter().flatten().map(|s| s[c]).collect();
            seen.sort_by(f64::total_cmp);
            let paper = seen.get(seen.len() * 4 / 5).copied().unwrap_or(1.0);
            let mut o = gauss(&vec![0.0; self.w * self.h], self.w, self.h, 1.0);
            o.iter_mut().zip(&self.lamp).for_each(|(o, l)| *o = (l[c] * paper).max(24.0));
            o
        });
        Field { w: self.w, h: self.h, v, art: None, tint: vec![0; self.w * self.h], tints: Vec::new(), bare: vec![[1.0; 3]; self.w * self.h] }
    }

    /// Finds white paper on pages in one light: the brightest grey that covers a good part.
    pub fn white(all: &[&Lit]) -> Option<[f64; 3]> {
        const STEP: f64 = 0.02;
        const BINS: usize = 86;
        let total: usize = all.iter().map(|l| l.seen.len()).sum();
        let grey: Vec<([f64; 3], f64)> = all.iter().flat_map(|l| l.seen.iter().flatten()).filter(|&&c| hue(c, 4.0).iter().all(|h| h.abs() < 0.12)).map(|&c| (c, (clamp(bright(c), 20.0, 400.0) / 60.0).ln())).collect();
        let mut hist = [0usize; BINS];
        grey.iter().map(|g| g.1 / STEP).filter(|&b| b >= 0.0).for_each(|b| if let Some(n) = hist.get_mut(b as usize) { *n += 1 });
        let near = |k: usize| hist[k.saturating_sub(2)..(k + 3).min(BINS)].iter().sum::<usize>();
        let top = (0..BINS).rev().find(|&k| near(k) * 25 >= total.max(1))?;
        let peak = (top.saturating_sub(6)..=top).rev().max_by_key(|&k| near(k))?;
        let level = (peak as f64 + 0.5) * STEP;
        let on: Vec<[f64; 3]> = grey.iter().filter(|g| (g.1 - level).abs() < 0.05).map(|g| g.0).collect();
        let white = [0, 1, 2].map(|i| percentile_mut(&mut on.iter().map(|c| c[i]).collect::<Vec<_>>(), 0.5));
        // A little grey in a picture is paper only if it is as light as the lamps make paper. Much
        // of it is paper in another exposure.
        let usual = (bright(white) / bright(WHITE)).ln().abs() < 0.25;
        (usual || on.len() * 7 > total).then_some(white)
    }

    /// The pages of a book lie below the same lamps. Where one gets much darker from the top to
    /// the bottom than the lamps account for, and the other does not, that is printed on it.
    pub fn compare(pages: &mut [(&mut Lit, Side)], white: [f64; 3]) {
        const BANDS: usize = 6;
        // Curved paper, a hand above it and a lamp in the room make up to 0.27.
        const MOST: f64 = 0.35;
        let all: Vec<_> = pages.iter().map(|(l, side)| (&**l, *side)).collect();
        let (fall, shade): (Vec<Option<[Option<f64>; BANDS]>>, Vec<_>) = par::map(all.len(), |i| {
            let (l, side) = all[i];
            if !l.known {
                return (None, None);
            }
            let (_, tone) = l.tones(white);
            let gutter = l.gutter(side);
            let shade = l.shades(&tone, &gutter);
            let fall = std::array::from_fn(|i| {
                let mut v: Vec<f64> = (l.h * i / BANDS * l.w..l.h * (i + 1) / BANDS * l.w).filter(|&k| l.seen[k].is_some() && !gutter(k) && Self::same(Self::beside(tone[k], shade[k]))).map(|k| shade[k][0]).collect();
                (v.len() * BANDS * 10 > l.w * l.h).then(|| percentile_mut(&mut v, 0.5))
            });
            (Some(fall), Some(shade))
        }).into_iter().unzip();
        pages.iter_mut().zip(shade).for_each(|(p, s)| p.0.shade = s);
        let span = |v: &mut dyn Iterator<Item = f64>| { let (a, b) = v.fold((f64::MAX, f64::MIN), |(a, b), v| (a.min(v), b.max(v))); b - a };
        for (i, (l, _)) in pages.iter_mut().enumerate() {
            let Some(own) = &fall[i] else { continue };
            let alone = span(&mut own.iter().flatten().copied());
            // Nothing much is to be seen of paper on a page of pictures: that is no witness.
            let mate = fall.iter().enumerate().find(|(j, f)| *j != i && f.is_some_and(|f| f.iter().flatten().count() >= BANDS - 1)).and_then(|f| *f.1);
            let apart = mate.map(|m| span(&mut own.iter().zip(&m).filter_map(|(a, b)| Some((*a)? - (*b)?))));
            let other = mate.map_or(0.0, |m| span(&mut m.iter().flatten().copied()));
            if alone >= other && apart.unwrap_or(alone) > MOST {
                (l.fades, l.shade) = (true, None);
            }
        }
    }

    /// What is seen, compared with white paper, and its brightness and hues.
    fn tones(&self, white: [f64; 3]) -> (Vec<[f64; 3]>, Vec<[f64; 3]>) {
        let rel: Vec<[f64; 3]> = self.seen.iter().map(|c| c.map_or([1.0; 3], |c| [0, 1, 2].map(|i| c[i] / white[i]))).collect();
        let tone = rel.iter().map(|&c| { let [r, b] = hue(c, 0.03); [clamp(bright(c), 0.05, 3.0).ln(), r, b] }).collect();
        (rel, tone)
    }

    /// Close to the gutter darkness is shadow on paper, not a picture.
    fn gutter(&self, side: Side) -> impl Fn(usize) -> bool + Sync + use<> {
        let (w, g) = (self.w, self.w / 14 + 1);
        move |k: usize| side == Side::Left && k % w + g >= w || side == Side::Right && k % w < g
    }

    /// The colour of paper all over the page, going on below print and pictures.
    pub fn field(&self, white: [f64; 3], side: Side) -> Field {
        let (w, h) = (self.w, self.h);
        let n = w * h;
        let (rel, tone) = self.tones(white);
        let on = |k: usize| self.seen[k].is_some();
        let gutter = self.gutter(side);
        // What is left of the tone when the shade is taken away, and how far its hue is off.
        let less = |shade: &[[f64; 3]]| -> Vec<[f64; 3]> { tone.iter().zip(shade).map(|(a, b)| [0, 1, 2].map(|i| a[i] - b[i])).collect() };
        let shade = self.shade.clone().unwrap_or_else(|| if self.fades { vec![[0.0; 3]; n] } else { self.shades(&tone, &gutter) });
        let rest = less(&shade);
        let off = |k: usize| rest[k][1].abs().max(rest[k][2].abs());
        let mut other: Vec<bool> = (0..n).map(|k| on(k) && (rest[k][0] < -0.08 || off(k) >= 0.08) && !(gutter(k) && off(k) < 0.15 && tone[k][0] > -0.8) && tone[k][0] < 0.18).collect();
        self.fades(&mut other, &rest);
        // Edges alone tell how light the paper itself is. What is of one light colour is no picture.
        let is_print = |own: &[[f64; 3]], k: usize| on(k) && !(own[k][0] > -0.055 && own[k][1].abs().max(own[k][2].abs()) < 0.06);
        let mut own = self.own(&tone, &rest, &gutter, &vec![false; n]);
        let mut plain = vec![false; n];
        for c in self.even(&(0..n).map(|k| is_print(&own, k)).collect::<Vec<_>>(), &own) {
            if c.len() > 40 && one_tint(&own, &c).is_some() {
                c.iter().for_each(|&k| plain[k] = true);
            }
        }
        let art = if self.fades { vec![true; n] } else { self.pictures(&other, &rest, &plain) };
        let beside = dilate(&art, w, h, 1, true);
        if art.contains(&true) {
            own = self.own(&tone, &rest, &gutter, &beside); // edges in pictures say nothing of the paper
        }
        let light: Vec<[f64; 3]> = shade.iter().map(|s| { let all = clamp(s[0], -0.69, 0.22).exp(); [all * clamp(s[1], -0.25, 0.25).exp(), all, all * clamp(s[2], -0.25, 0.25).exp()] }).collect();
        // Compared with the paper as found so far.
        let near: Vec<[f64; 3]> = (0..n).map(|k| [0, 1, 2].map(|c| rel[k][c] / light[k][c])).collect();
        let mut print: Vec<bool> = (0..n).map(|k| !beside[k] && is_print(&own, k)).collect();
        let mut tint = vec![0u8; n];
        let mut tints: Vec<[f64; 3]> = Vec::new();
        let mut flat = vec![false; n]; // of a dark colour, but as even as a tint
        let mut shaded = Vec::new();
        for c in self.even(&print, &own) {
            // What there is of it only at the gutter is that itself.
            let inner = c.iter().filter(|&&k| !gutter(k)).count();
            let t = one_tint(&own, &c).filter(|_| tints.len() < 255);
            if inner <= 5 || inner * 4 <= c.len() || t.is_none() && c.len() <= 40 {
                continue;
            }
            // A tint is printed and ends at once. What fades into the paper is that in the shade.
            let (mut edge, mut cut) = (0, 0);
            for &k in c.iter().filter(|&&k| !gutter(k)) {
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let at = |d: isize| {
                        let (x, y) = ((k % w) as isize + d * dx, (k / w) as isize + d * dy);
                        (x >= 0 && y >= 0 && x < w as isize && y < h as isize).then(|| y as usize * w + x as usize).filter(|&k| on(k) && !beside[k] && !gutter(k))
                    };
                    if let (Some(a), Some(b)) = (at(1).filter(|&a| !print[a]), at(2)) {
                        edge += 1;
                        cut += (own[a][0].max(own[b][0]) - own[k][0] > 0.04) as usize;
                    }
                }
            }
            match t {
                Some(t) if cut * 2 >= edge => {
                    tints.push(t);
                    c.iter().for_each(|&k| tint[k] = tints.len() as u8);
                }
                Some(_) => shaded.extend(c),
                None => c.iter().for_each(|&k| flat[k] = cut * 2 >= edge),
            }
        }
        shaded.iter().for_each(|&k| print[k] = false);
        // Tints tell of the light like paper does.
        let paper: Vec<f64> = (0..n).map(|k| (tint[k] > 0 || on(k) && !beside[k] && !print[k]) as u8 as f64).collect();
        let known = paper.iter().sum::<f64>() > 0.01 * n as f64;
        // Print too dense to see the paper between is on what it is surrounded by.
        let hide: Vec<bool> = (0..n).map(|k| print[k] && tint[k] == 0).collect();
        let sees = |k: usize, dx: isize, dy: isize| {
            let (mut x, mut y) = ((k % w) as isize, (k / w) as isize);
            for _ in 0..w / 6 {
                (x, y) = (x + dx, y + dy);
                if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
                    return None;
                }
                let k = y as usize * w + x as usize;
                if !hide[k] {
                    return Some(tint[k]);
                }
            }
            None
        };
        let below: Vec<(usize, u8)> = (0..n).filter(|&k| hide[k]).filter_map(|k| {
            [((-1, 0), (1, 0)), ((0, -1), (0, 1))].into_iter().find_map(|((a, b), (c, d))| sees(k, a, b).filter(|&t| t > 0 && sees(k, c, d) == Some(t))).map(|t| (k, t))
        }).collect();
        below.iter().for_each(|&(k, t)| tint[k] = t);
        // Fill the rest by normalised diffusion at growing radii, then smooth.
        let mut v = par::map(3, |c| {
            let mut out = vec![1.0; n];
            if known {
                let num: Vec<f64> = (0..n).map(|k| near[k][c] / if tint[k] > 0 { tints[tint[k] as usize - 1][c] } else { 1.0 } * paper[k]).collect();
                let mut open = vec![true; n];
                for sg in [1.1, 2.5, 6.0, 15.0, 40.0, 120.0] {
                    let (a, b) = (gauss(&num, w, h, sg), gauss(&paper, w, h, sg));
                    for i in 0..n {
                        if open[i] && (b[i] > 0.3 || sg > 100.0 && b[i] > 1e-9) {
                            (out[i], open[i]) = (a[i] / b[i], false);
                        }
                    }
                    if !open.contains(&true) {
                        break;
                    }
                }
            }
            let mut o = gauss(&out, w, h, 1.2);
            o.iter_mut().enumerate().for_each(|(k, o)| *o = (*o * light[k][c] * white[c] * self.lamp[k][c]).max(24.0));
            o
        }).into_iter();
        let v = std::array::from_fn(|_| v.next().unwrap());
        let mut f = Field { w, h, v, art: None, tint, tints, bare: Vec::new() };
        let seen = |k: usize, c: usize| self.seen[k].map_or(1.0, |s| s[c] * self.lamp[k][c] / f.v[c][k]);
        f.bare = (0..n).map(|k| if beside[k] || flat[k] { shown([0, 1, 2].map(|i| seen(k, i).min(1.0)), if beside[k] { Tones::Picture } else { Tones::Print }) } else if f.tint[k] > 0 { f.tints[f.tint[k] as usize - 1] } else { [1.0; 3] }).collect();
        if (0..n).any(|k| !on(k)) {
            let known: Vec<bool> = (0..n).map(|k| on(k) && (!hide[k] || f.tint[k] > 0 || flat[k])).collect();
            self.spread(&mut f, &known, side);
        }
        // The edge of a tint may lie in the next square.
        let ids = f.tint.clone();
        for k in (0..n).filter(|&k| ids[k] == 0) {
            f.tint[k] = self.around(k).map(|k| ids[k]).max().unwrap_or(0);
        }
        f.art = art.contains(&true).then(|| gauss(&beside.iter().map(|&b| b as u8 as f64).collect::<Vec<_>>(), w, h, 0.8));
        f
    }

    /// Continues tints and pictures below what covers the page.
    fn spread(&self, f: &mut Field, known: &[bool], side: Side) {
        let (w, h) = (self.w, self.h);
        let mut known = known.to_vec();
        // What is beyond the page only takes after what is next to it.
        let hidden: Vec<bool> = self.seen.iter().zip(&self.off).map(|(s, off)| s.is_none() && !off).collect();
        for c in components(&hidden, w, h) {
            let mut own = vec![false; w * h];
            c.iter().for_each(|&k| own[k] = true);
            let (close, far) = (dilate(&own, w, h, 1, true), dilate(&own, w, h, 4, true));
            // What is the same on both sides goes on below: from left to right, or up and down.
            let sees = |k: usize, dx: isize, dy: isize| {
                let (mut x, mut y, mut n) = ((k % w) as isize, (k / w) as isize, 0);
                loop {
                    (x, y, n) = (x + dx, y + dy, n + 1);
                    if x < 0 || y < 0 || x >= w as isize || y >= h as isize {
                        return None;
                    }
                    let k = y as usize * w + x as usize;
                    if !close[k] {
                        return known[k].then_some((n, k));
                    }
                }
            };
            let off = |a: usize, b: usize| (0..3).map(|i| (f.bare[a][i] - f.bare[b][i]).abs()).fold(0.0, f64::max);
            let through: Vec<(usize, [f64; 3])> = (0..w * h).filter(|&k| close[k]).filter_map(|k| {
                let ends = [[sees(k, -1, 0), sees(k, 1, 0)], [sees(k, 0, -1), sees(k, 0, 1)]];
                let pair = |i: usize| {
                    let [(m, a), (n, b)] = [ends[i][0]?, ends[i][1]?];
                    // The light may be off a little on either side, or it is one of two grounds: by
                    // less at least than from what borders above and below, or left and right.
                    let apart = off(a, b);
                    let other = || ends[1 - i].iter().flatten().all(|e| off(e.1, a).min(off(e.1, b)) > 1.5 * apart);
                    let t = m as f64 / (m + n) as f64;
                    (apart < 0.15 || apart < 0.3 && other()).then(|| ((apart >= 0.06, m + n), [0, 1, 2].map(|i| f.bare[a][i] + (f.bare[b][i] - f.bare[a][i]) * t)))
                };
                Some((k, pair(0).into_iter().chain(pair(1)).min_by_key(|p| p.0)?.1))
            }).collect();
            // At the border of the page there is but one side to go by. Where edges run in from
            // there and none from above or below, they run on; and the other way round.
            let ends = |turned: bool| -> Vec<Option<usize>> {
                (0..if turned { w } else { h }).map(|i| {
                    let (first, last) = (0..if turned { h } else { w }).map(|j| if turned { j * w + i } else { i * w + j }).filter(|&k| close[k]).fold((None, 0), |(a, _), k| (a.or(Some(k)), k));
                    let (dx, dy) = if turned { (0, 1) } else { (1, 0) };
                    let (a, b) = (sees(first?, -dx, -dy), sees(last, dx, dy));
                    let ((_, e), back) = match (a, b) {
                        (Some(a), None) => (a, -1),
                        (None, Some(b)) => (b, 1),
                        _ => return None,
                    };
                    // Only plain ground runs on, not what a picture shows there.
                    let deep = sees(e, dx * back, dy * back).and_then(|(_, e)| sees(e, dx * back, dy * back))?.1;
                    (off(e, deep) < 0.06).then_some(e)
                }).collect()
            };
            let (rows, cols) = (ends(false), ends(true));
            let edges = |v: &[Option<usize>]| v.windows(3).filter(|v| matches!((v[0], v[2]), (Some(a), Some(b)) if off(a, b) > 0.2)).count();
            let on = match (edges(&rows), edges(&cols)) {
                (1.., 0) => Some(false),
                (0, 1..) => Some(true),
                _ => None,
            };
            let along: Vec<(usize, [f64; 3])> = on.map_or(Vec::new(), |turned| (0..w * h).filter(|&k| close[k]).filter_map(|k| Some((k, f.bare[if turned { cols[k % w] } else { rows[k / w] }?]))).collect());
            // A colour that reaches the far border of the page, over the margin there, does so here
            // as well, even with white paper on both sides. There is no margin at the gutter.
            let over: Vec<(usize, [f64; 3])> = [(false, &rows), (true, &cols)].into_iter().filter(|l| l.0 || side == Side::Single).flat_map(|(turned, lines)| {
                let bleeds: Vec<Option<[f64; 3]>> = lines.iter().enumerate().map(|(i, e)| {
                    let c = f.bare[(*e)?];
                    let line: Vec<usize> = (0..if turned { h } else { w }).map(|j| if turned { j * w + i } else { i * w + j }).filter(|&k| !close[k]).collect();
                    let like = |k: usize| known[k] && off(e.unwrap(), k) < 0.1;
                    let far = if line.first() == e.as_ref() { line.last() } else { line.first() };
                    (c.iter().any(|&c| c < 0.93) && like(*far?) && off(e.unwrap(), *far?) < 0.05 && line.iter().filter(|&&k| like(k)).count() * 5 >= line.len() * 4).then_some(c)
                }).collect();
                (0..w * h).filter(|&k| close[k]).filter_map(|k| Some((k, bleeds[if turned { k % w } else { k / w }]?))).collect::<Vec<_>>()
            }).collect();
            // Else it mostly lies on one ground, told a little beside it, away from its shadow.
            let mut ring: Vec<usize> = (0..w * h).filter(|&k| far[k] && !close[k] && known[k]).collect();
            let all = ring.len();
            let like = |a: usize, b: usize| (0..3).all(|i| (f.bare[a][i] - f.bare[b][i]).abs() < 0.08);
            let Some(&usual) = ring.iter().max_by_key(|&&k| ring.iter().filter(|&&j| like(k, j)).count()) else { continue };
            ring.retain(|&k| like(k, usual));
            let usual = ring.len() >= 8 && ring.len() * 5 >= all * 2;
            for k in (0..w * h).filter(|&k| usual && close[k]) {
                let (mut sum, mut n) = ([0.0; 3], 0.0);
                for &r in &ring {
                    let d = hypot((r % w) as f64 - (k % w) as f64, (r / w) as f64 - (k / w) as f64).powi(-2);
                    n += d;
                    (0..3).for_each(|i| sum[i] += d * f.bare[r][i]);
                }
                f.bare[k] = sum.map(|s| s / n);
                known[k] = true;
            }
            for (k, t) in along.into_iter().chain(through).chain(over) {
                (f.bare[k], known[k]) = (t, true);
            }
        }
        while known.contains(&false) && known.contains(&true) {
            let last = known.clone();
            for k in (0..w * h).filter(|&k| !last[k]) {
                let near: Vec<usize> = self.around(k).filter(|&k| last[k]).collect();
                if !near.is_empty() {
                    f.bare[k] = [0, 1, 2].map(|c| near.iter().map(|&k| f.bare[k][c]).sum::<f64>() / near.len() as f64);
                    known[k] = true;
                }
            }
        }
    }

    /// The light on the page as it is, compared with that expected: grown from what is as light
    /// as expected, or from what the edges alone tell to be paper. Paper is the lightest there is
    /// on a page: the more of it follows the light, and the less is lighter, the better.
    fn shades(&self, tone: &[[f64; 3]], gutter: &(dyn Fn(usize) -> bool + Sync)) -> Vec<[f64; 3]> {
        let own = self.own(tone, tone, gutter, &vec![false; tone.len()]);
        let bright = |k: usize| tone[k][0] > -0.072 && tone[k][0] < 0.095;
        let apart = |k: usize| own[k][0].abs() < 0.04 && own[k][1].abs().max(own[k][2].abs()) < 0.05;
        let from = |white: &dyn Fn(usize) -> bool| {
            let shade = self.shade(tone, &|k| !gutter(k) && white(k) && tone[k][1].abs() < 0.09 && tone[k][2].abs() < 0.09);
            let fits: i32 = (0..tone.len()).filter(|&k| self.seen[k].is_some() && !gutter(k)).map(|k| match Self::beside(tone[k], shade[k]) {
                [l, ..] if l >= 0.055 => -1,
                d => Self::same(d) as i32,
            }).sum();
            (fits, shade)
        };
        let ((a, model), (b, edges)) = (from(&bright), from(&apart));
        if a >= b { model } else { edges }
    }

    fn beside(tone: [f64; 3], shade: [f64; 3]) -> [f64; 3] {
        [0, 1, 2].map(|i| tone[i] - shade[i])
    }

    /// Whether so little beside the light may still be paper.
    fn same(d: [f64; 3]) -> bool {
        d[0].abs() < 0.055 && d[1].abs() < 0.05 && d[2].abs() < 0.06
    }

    /// Where the light is not quite as expected, it still changes smoothly over the page. Paper
    /// is what follows one such surface, found by growing it from squares that are surely white.
    /// Returns the surface for brightness and both hues.
    fn shade(&self, tone: &[[f64; 3]], white: &dyn Fn(usize) -> bool) -> Vec<[f64; 3]> {
        let (w, h) = (self.w, self.h);
        let on = |k: usize| self.seen[k].is_some();
        let mut paper: Vec<bool> = (0..w * h).map(|k| on(k) && white(k)).collect();
        if paper.iter().filter(|&&p| p).count() * 100 < w * h {
            return vec![[0.0; 3]; w * h];
        }
        let term: Vec<[f64; T]> = (0..w * h).map(|k| self.term(k)).collect();
        let (mut sum, mut rhs, mut n) = ([[0.0; T]; T], [[0.0; T]; 3], 0.0);
        let mut count = |k: usize, sign: f64, sum: &mut [[f64; T]; T], rhs: &mut [[f64; T]; 3]| {
            n += sign;
            for (a, row) in term[k].iter().zip(sum.iter_mut()) {
                row.iter_mut().zip(&term[k]).for_each(|(s, b)| *s += sign * a * b);
            }
            for (y, r) in tone[k].iter().zip(rhs.iter_mut()) {
                r.iter_mut().zip(&term[k]).for_each(|(s, b)| *s += sign * y * b);
            }
            n
        };
        let mut much = 0.0;
        (0..w * h).filter(|&k| paper[k]).for_each(|k| much = count(k, 1.0, &mut sum, &mut rhs));
        let mut fit = vec![[0.0; 3]; w * h];
        for _ in 0..40 {
            let solve = |r: &[f64; T]| {
                let hold = |i: usize| [0.0, 0.004, 0.016][(i > 0) as usize + (i > 5) as usize] * much;
                eliminate((0..T).map(|i| (0..T).map(|j| sum[i][j] + if i == j { hold(i) } else { 0.0 }).chain([r[i]]).collect()).collect())
            };
            let [Some(a), Some(b), Some(c)] = [solve(&rhs[0]), solve(&rhs[1]), solve(&rhs[2])] else { break };
            for (f, t) in fit.iter_mut().zip(&term) {
                *f = [&a, &b, &c].map(|c| c.iter().zip(t).map(|(a, b)| a * b).sum());
            }
            // Only next to what is known: the surface says little far from it.
            let near = dilate(&paper, w, h, 2, true);
            let mut changed = 0;
            for k in 0..w * h {
                let new = near[k] && on(k) && fit[k][0] > -0.69 && Self::same(Self::beside(tone[k], fit[k]));
                if new != paper[k] {
                    much = count(k, if new { 1.0 } else { -1.0 }, &mut sum, &mut rhs);
                    paper[k] = new;
                    changed += 1;
                }
            }
            if changed < 3 {
                break;
            }
        }
        fit
    }

    /// The squares next to one, and itself.
    fn around(&self, k: usize) -> impl Iterator<Item = usize> {
        let (w, h) = (self.w, self.h);
        let (x, y) = (k % w, k / w);
        (y.saturating_sub(1)..(y + 2).min(h)).flat_map(move |y| (x.saturating_sub(1)..(x + 2).min(w)).map(move |x| y * w + x))
    }

    fn term(&self, k: usize) -> [f64; T] {
        let (u, v) = (((k % self.w) as f64 + 0.5) / self.w as f64 * 2.0 - 1.0, ((k / self.w) as f64 + 0.5) / self.h as f64 * 2.0 - 1.0);
        [1.0, u, v, u * u, u * v, v * v, u * u * u, u * u * v, u * v * v, v * v * v]
    }

    /// How light the paper itself is, and its hue, without the light on it: print begins and ends
    /// at once, while light, shade and the mirrored lamps change by degrees. So of all that
    /// changes from square to square only the steps are kept and added up again over the page. A
    /// place where an edge cannot be seen does no harm, as the rest of that edge outvotes it.
    fn own(&self, tone: &[[f64; 3]], rest: &[[f64; 3]], gutter: &(dyn Fn(usize) -> bool + Sync), skip: &[bool]) -> Vec<[f64; 3]> {
        const STEP: f32 = 0.03;
        // How much each square counts that the lamps be as modelled: they are wrong by some 3 %,
        // but over large parts of the page at once.
        const HOLD: f32 = 0.0005;
        // Nor does the light change much faster than this from square to square, but in shadows.
        const SLOPE: f32 = 0.01;
        let (w, h) = (self.w, self.h);
        let n = w * h;
        let on: Vec<bool> = (0..n).map(|k| self.seen[k].is_some() && !skip[k]).collect();
        let channels = par::map(3, |c| {
            let v: Vec<f32> = (0..n).map(|k| if on[k] { clamp(rest[k][c], -1.0, 0.1) as f32 } else { 0.0 }).collect();
            let raw: Vec<f32> = rest.iter().map(|r| r[c] as f32).collect();
            // The steps from each square to the next one along a line of squares.
            let steps = |line: &dyn Fn(usize) -> usize, len: usize, to: &mut [f32], open: &mut [f32], level: bool| {
                let d: Vec<f32> = (0..len - 1).map(|i| if on[line(i)] && on[line(i + 1)] { raw[line(i + 1)] - raw[line(i)] } else { 0.0 }).collect();
                let far = |i: usize, s: isize| {
                    let [a, b, c] = [2, 3, 4].map(|k| d[(i as isize + s * k).clamp(0, d.len() as isize - 1) as usize]);
                    a.min(b).max(a.max(b).min(c))
                };
                // The slope of the light on either side is no step.
                let e: Vec<f32> = (0..d.len()).map(|i| { let (a, b) = (far(i, -1), far(i, 1)); d[i] - d[i].clamp(a.min(b).min(0.0), a.max(b).max(0.0)) }).collect();
                let much = |i: usize, sign: f32| e.get(i).is_some_and(|e| e * sign > STEP);
                for i in 0..e.len() {
                    let (k, s) = (line(i), e[i].signum());
                    // An edge may lie within a square and make two steps.
                    let step = much(i, s) || e[i].abs() > 0.3 * STEP && (much(i + 1, s) || i > 0 && much(i - 1, s));
                    // Paper gets dark towards the gutter. What gets light at once is a tint that ends.
                    let shadow = level && (gutter(line(len - 1)) && gutter(line(i + 1)) && e[i] < 0.0 || gutter(line(0)) && gutter(k) && e[i] > 0.0);
                    to[k] = if step && !shadow { e[i] } else { 0.0 };
                    open[k] = if on[k] && on[line(i + 1)] { if shadow { 1.0 } else { 1.0 / (1.0 + ((d[i] - to[k]) / SLOPE).powi(2)) } } else { 0.0 };
                }
            };
            let (mut tx, mut ty, mut ox, mut oy) = (vec![0f32; n], vec![0f32; n], vec![0f32; n], vec![0f32; n]);
            (0..h).for_each(|y| steps(&|x| y * w + x, w, &mut tx, &mut ox, true));
            (0..w).for_each(|x| steps(&|y| y * w + x, h, &mut ty, &mut oy, false));
            let (mut wx, mut wy) = (ox.clone(), oy.clone());
            let mut r = v.clone();
            for _ in 0..6 {
                gather(&mut r, &v, HOLD, w, (&wx, &tx), (&wy, &ty));
                // What does not fit counts less and less.
                let less = |e: f32| 0.01 / e.abs().max(0.01);
                for k in 0..n {
                    if ox[k] > 0.0 {
                        wx[k] = ox[k] * less(r[k + 1] - r[k] - tx[k]);
                    }
                    if oy[k] > 0.0 {
                        wy[k] = oy[k] * less(r[k + w] - r[k] - ty[k]);
                    }
                }
            }
            r
        });
        let mut out: Vec<[f64; 3]> = (0..n).map(|k| [0, 1, 2].map(|c| channels[c][k] as f64)).collect();
        // Paper is the lightest there is much of, unless all is darker than paper in the shade can be.
        let bin = |v: f64| ((v + 1.5) / 0.02).clamp(0.0, 124.0) as usize;
        let mut hist = [0usize; 125];
        let mut all = 0;
        for k in (0..n).filter(|&k| on[k] && !gutter(k)) {
            hist[bin(out[k][0])] += 1;
            all += 1;
        }
        let near = |k: usize| hist[k.saturating_sub(1)..(k + 2).min(125)].iter().sum::<usize>();
        // The tones there is much of, from the lightest down. The next one may be no more than a
        // light tint darker, with no gap between the two.
        let mut peaks: Vec<usize> = Vec::new();
        let mut at = 124;
        while at > 1 {
            if all > 50 && near(at) * 30 >= all {
                at = if near(at - 1) < near(at) { at } else if near(at - 2) < near(at - 1) { at - 1 } else { at - 2 };
                peaks.push(at);
                at = at.saturating_sub(1);
            }
            at = at.saturating_sub(1);
        }
        let Some(&most) = peaks.iter().max_by_key(|&&p| near(p)) else { return out };
        // It ends at once where the paper would else begin, and does not fade into that like light.
        let floor = (most as f64 + 0.5) * 0.02 - 1.5 - 0.05;
        let ends = |peak: usize| {
            let level = (peak as f64 + 0.5) * 0.02 - 1.5 - 0.04;
            let (mut edge, mut cut) = (0, 0);
            for k in (0..n).filter(|&k| on[k] && !gutter(k)) {
                for b in [(k % w + 1 < w).then_some(k + 1), (k + w < n).then_some(k + w)].into_iter().flatten().filter(|&b| on[b] && !gutter(b)) {
                    if (out[k][0] > level) != (out[b][0] > level) && out[k][0].min(out[b][0]) > floor {
                        edge += 1;
                        cut += ((out[k][0] - out[b][0]).abs() > 0.03) as usize;
                    }
                }
            }
            cut * 2 >= edge
        };
        let at = |peak: usize, v: &dyn Fn(usize) -> f64| percentile_mut(&mut (0..n).filter(|&k| on[k] && !gutter(k) && bin(out[k][0]).abs_diff(peak) <= 1).map(v).collect::<Vec<_>>(), 0.5);
        // The lamps must agree at least in part that the one is lighter than the other.
        let lighter = |p: usize| at(p, &|k| tone[k][0]) - at(most, &|k| tone[k][0]) > (p - most) as f64 * 0.02 * 0.4;
        let peak = peaks.iter().copied().find(|&p| p == most || ends(p) && lighter(p)).unwrap_or(most);
        let mid = |v: &dyn Fn(usize) -> f64| at(peak, v);
        let dark = mid(&|k| rest[k][0]) < -0.3 || (1..3).any(|c| mid(&|k| rest[k][c]).abs() > 0.08);
        let zero = [0, 1, 2].map(|c| if dark { mid(&|k| out[k][c] - rest[k][c]) } else { mid(&|k| out[k][c]) });
        out.iter_mut().for_each(|o| (0..3).for_each(|c| o[c] -= zero[c]));
        out
    }

    /// Areas of one colour each in what is not paper.
    fn even(&self, print: &[bool], own: &[[f64; 3]]) -> Vec<Vec<usize>> {
        let (w, h) = (self.w, self.h);
        let mut met: Vec<bool> = print.iter().map(|p| !p).collect();
        let mut out = Vec::new();
        for k in 0..w * h {
            if met[k] {
                continue;
            }
            met[k] = true;
            let mut area = vec![k];
            let mut i = 0;
            while i < area.len() {
                let a = area[i];
                i += 1;
                let next = [(a % w > 0).then(|| a - 1), (a % w + 1 < w).then(|| a + 1), a.checked_sub(w), (a + w < w * h).then(|| a + w)];
                for b in next.into_iter().flatten() {
                    if !met[b] && (0..3).all(|c| (own[a][c] - own[b][c]).abs() < 0.04) {
                        met[b] = true;
                        area.push(b);
                    }
                }
            }
            if area.len() > 5 {
                out.push(area);
            }
        }
        out
    }

    /// Tells print from shade in what is not paper by its edges: print ends at once, shade fades.
    /// Returns pictures, with whatever is white in them.
    fn pictures(&self, other: &[bool], rest: &[[f64; 3]], plain: &[bool]) -> Vec<bool> {
        let (w, h) = (self.w, self.h);
        let mut art = vec![false; w * h];
        let whole: Vec<bool> = morph(other, w, h, 2, true).iter().zip(other).map(|(a, b)| a | b).collect();
        for c in components(&whole, w, h) {
            if !self.outlined(&c, rest) {
                continue;
            }
            let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
            for &k in &c {
                (x0, x1, y0, y1) = (x0.min(k % w), x1.max(k % w), y0.min(k / w), y1.max(k / w));
            }
            // This area and a frame around it.
            let (bw, bh) = (x1 - x0 + 3, y1 - y0 + 3);
            let mut mine = vec![false; bw * bh];
            c.iter().for_each(|&k| mine[(k / w - y0 + 1) * bw + k % w - x0 + 1] = true);
            let core = c.iter().filter(|&&k| {
                let m = (k / w - y0 + 1) * bw + k % w - x0 + 1;
                [m - bw - 1, m - bw, m - bw + 1, m - 1, m + 1, m + bw - 1, m + bw, m + bw + 1].iter().all(|&m| mine[m])
            }).count();
            let (bw2, bh2) = (bw - 2, bh - 2);
            // A thin thing or a scatter of print is no picture, nor is what shows beside the page.
            let strip = (x0 == 0 || x1 == w - 1) && c.len() * 22 < bh2 * w || (y0 == 0 || y1 == h - 1) && c.len() * 33 < bw2 * w;
            if strip || c.len() * 83 < w * h || bw2.min(bh2) * 25 < 2 * w || core * 4 < c.len() {
                continue;
            }
            // Nor is a light tint.
            let strong = c.iter().filter(|&&k| rest[k][0] < -0.15 || rest[k][1].abs().max(rest[k][2].abs()) >= 0.09).count();
            if strong * 2 < c.len() || c.iter().filter(|&&k| plain[k]).count() * 4 > c.len() * 3 {
                continue;
            }
            let open: Vec<bool> = mine.iter().map(|m| !m).collect();
            for hole in components(&open, bw, bh).into_iter().filter(|c| c[0] != 0) {
                hole.iter().for_each(|&k| mine[k] = true);
            }
            // What is white in a picture belongs to it, up to its corners. But what is as light
            // beyond them, and ends at once where the picture begins, is the paper around it.
            if mine.iter().filter(|&&m| m).count() * 10 > bw2 * bh2 * 6 {
                let inside = |m: usize| (1..=bw2).contains(&(m % bw)) && (1..=bh2).contains(&(m / bw));
                let place = |m: usize| Some(m).filter(|&m| (x0 + m % bw > 0) && x0 + m % bw <= w && y0 + m / bw > 0 && y0 + m / bw <= h).map(|m| (y0 + m / bw - 1) * w + x0 + m % bw - 1).filter(|&k| self.seen[k].is_some());
                let light: Vec<bool> = (0..bw * bh).map(|m| inside(m) && !mine[m]).collect();
                for c in components(&light, bw, bh) {
                    let (mut beyond, mut within) = ((0, 0), (0, 0));
                    for (m, d) in c.iter().flat_map(|&m| [-1, 1, -(bw as isize), bw as isize].map(|d| (m, d))) {
                        let next = m.wrapping_add_signed(d);
                        let (Some(a), Some(b)) = (place(m), place(next)) else { continue };
                        let off = (0..3).map(|i| (rest[a][i] - rest[b][i]).abs()).fold(0.0, f64::max);
                        if !inside(next) {
                            beyond = (beyond.0 + 1, beyond.1 + (off > 0.025) as usize);
                        } else if mine[next] {
                            within = (within.0 + 1, within.1 + (off > 0.06) as usize);
                        }
                    }
                    if beyond.1 * 4 >= beyond.0 || within.1 * 2 <= within.0 {
                        c.iter().for_each(|&m| mine[m] = true);
                    }
                }
            }
            for y in 0..bh2 {
                for x in 0..bw2 {
                    art[(y0 + y) * w + x0 + x] |= mine[(y + 1) * bw + x + 1];
                }
            }
        }
        art
    }

    /// Takes back what paper turns into by degrees: that is a shadow, on a bent page for one,
    /// even where it reaches a picture.
    fn fades(&self, other: &mut [bool], rest: &[[f64; 3]]) {
        let (w, h) = (self.w, self.h);
        let near = |a: usize, b: usize, d: f64| (0..3).all(|i| (rest[a][i] - rest[b][i]).abs() < d);
        let sides = |k: usize| {
            let (x, y) = (k % w, k / w);
            [(x > 0, -1), (x + 1 < w, 1), (y > 0, -(w as isize)), (y + 1 < h, w as isize)].into_iter().filter(|s| s.0).map(move |s| (k.wrapping_add_signed(s.1), s.1))
        };
        let paper: Vec<bool> = (0..w * h).map(|k| self.seen[k].is_some() && !other[k]).collect();
        let mut soft = vec![false; w * h];
        let mut next: Vec<usize> = (0..w * h).filter(|&k| paper[k]).collect();
        while let Some(a) = next.pop() {
            for (b, d) in sides(a) {
                let grey = rest[b][0] > -0.6 && rest[b][1].abs().max(rest[b][2].abs()) < 0.07;
                let back = sides(a).find(|s| s.1 == -d).filter(|s| paper[s.0] || soft[s.0]);
                if other[b] && !soft[b] && grey && self.seen[b].is_some() && near(a, b, 0.045) && back.is_none_or(|s| near(s.0, b, 0.08)) {
                    soft[b] = true;
                    next.push(b);
                }
            }
        }
        // Not where it only leaked in at some spot of a sharp border.
        for c in components(&soft, w, h) {
            let meet = c.iter().flat_map(|&k| sides(k).map(move |s| (k, s.0))).filter(|&(_, b)| paper[b]);
            let (all, cut) = meet.fold((0, 0), |(n, c), (a, b)| (n + 1, c + !near(a, b, 0.045) as usize));
            if cut * 4 < all {
                c.iter().for_each(|&k| other[k] = false);
            }
        }
    }

    /// Whether an area ends at once nearly all around. If it is the whole page, whether much in
    /// it does.
    fn outlined(&self, c: &[usize], rest: &[[f64; 3]]) -> bool {
        let (w, h) = (self.w, self.h);
        let step = |a: usize, b: usize| (0..3).any(|i| (rest[a][i] - rest[b][i]).abs() > 0.06);
        let mut mine = vec![false; w * h];
        c.iter().for_each(|&k| mine[k] = true);
        let (mut edge, mut cut, mut inner) = (0, 0, 0);
        for &k in c {
            let (x, y) = ((k % w) as isize, (k / w) as isize);
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                let at = |d: isize| {
                    let (x, y) = (x + d * dx, y + d * dy);
                    (x >= 0 && y >= 0 && x < w as isize && y < h as isize).then(|| y as usize * w + x as usize).filter(|&k| self.seen[k].is_some())
                };
                let Some(next) = at(1) else { continue };
                if mine[next] {
                    inner += step(k, next) as usize;
                    continue;
                }
                edge += 1;
                cut += (step(k, next) || at(2).is_some_and(|b| step(next, b)) || at(-1).is_some_and(|b| step(b, k))) as usize;
            }
        }
        cut * 2 >= edge || c.len() * 2 > w * h && inner * 5 > c.len()
    }
}

/// The colour of an area if it is one light tint, compared with that of paper.
fn one_tint(own: &[[f64; 3]], c: &[usize]) -> Option<[f64; 3]> {
    let at = |i: usize, p: f64| percentile_mut(&mut c.iter().map(|&k| own[k][i]).collect::<Vec<_>>(), p);
    let (all, r, b) = (at(0, 0.5).exp(), at(1, 0.5).exp(), at(2, 0.5).exp());
    let g = all / (0.299 * r + 0.587 + 0.114 * b);
    let mut t = [g * r, g, g * b];
    if t.iter().all(|t| (t - all).abs() < 0.03) {
        t = [all; 3]; // light thrown back by a hand or the other page has as much of a colour
    }
    // Ink of one colour takes away some of the light and leaves the rest as it is. Where all of
    // the light is nearly as strong, it is paper.
    let (low, high) = (t[0].min(t[1]).min(t[2]), t[0].max(t[1]).max(t[2]));
    (at(0, 0.9) - at(0, 0.1) < 0.12 && (0.55..0.97).contains(&low) && high < if high - low > 0.08 { 1.04 } else { 0.97 }).then_some(t.map(|t| t.min(1.0)))
}

/// Finds the values whose differences to the right and below are closest to those asked for, each
/// with its weight, and that stay near `v` with the weight `hold`: conjugate gradients.
fn gather(r: &mut [f32], v: &[f32], hold: f32, w: usize, x: (&[f32], &[f32]), y: (&[f32], &[f32])) {
    let n = r.len();
    // The equations are those of a net of springs between neighbours: each value is pulled from the
    // left, the right, above and below, and the pulls are added up in this order.
    let (mut fx, mut fy) = (vec![0f32; n + 1], vec![0f32; n + w]);
    let mut apply = |p: &[f32], o: &mut [f32]| {
        for (gap, wt, f) in [(1, x.0, &mut fx), (w, y.0, &mut fy)] {
            f[gap..n].iter_mut().zip(&wt[..n - gap]).zip(&p[gap..n]).zip(&p[..n - gap]).for_each(|(((f, wt), b), a)| *f = wt * (b - a));
        }
        let (l, r, u, d) = (&fx[..n], &fx[1..n + 1], &fy[..n], &fy[w..n + w]);
        o[..n].iter_mut().zip(&p[..n]).zip(l).zip(r).zip(u).zip(d).for_each(|(((((o, p), l), r), u), d)| *o = hold * p + l - r + u - d);
    };
    let mut diag = vec![hold; n];
    let mut b: Vec<f32> = v.iter().map(|v| hold * v).collect();
    for (gap, (wt, t)) in [(1, x), (w, y)] {
        for k in 0..n - gap {
            diag[k] += wt[k];
            diag[k + gap] += wt[k];
            b[k] -= wt[k] * t[k];
            b[k + gap] += wt[k] * t[k];
        }
    }
    // Eight sums side by side; one after the other each would have to wait for the last.
    let dot = |a: &[f32], b: &[f32]| {
        let mut s = [0f64; 8];
        let (a, b) = (a.chunks_exact(8), b.chunks_exact(8));
        let rest: f64 = a.remainder().iter().zip(b.remainder()).map(|(a, b)| (a * b) as f64).sum();
        a.zip(b).for_each(|(a, b)| s.iter_mut().zip(a).zip(b).for_each(|((s, a), b)| *s += (a * b) as f64));
        s.iter().sum::<f64>() + rest
    };
    let mut q = vec![0f32; n];
    apply(r, &mut q);
    let mut e: Vec<f32> = b.iter().zip(&q).map(|(b, q)| b - q).collect();
    let mut z: Vec<f32> = e.iter().zip(&diag).map(|(e, d)| e / d).collect();
    let mut p = z.clone();
    let mut old = dot(&e, &z);
    let goal = 1e-6 * n as f64 * hold as f64;
    for _ in 0..300 {
        if old < goal {
            break;
        }
        apply(&p, &mut q);
        let a = (old / dot(&p, &q)) as f32;
        r.iter_mut().zip(&p).for_each(|(r, p)| *r += a * p);
        e.iter_mut().zip(&q).for_each(|(e, q)| *e -= a * q);
        z.iter_mut().zip(&e).zip(&diag).for_each(|((z, e), d)| *z = e / d);
        let new = dot(&e, &z);
        let b = (new / old) as f32;
        p.iter_mut().zip(&z).for_each(|(p, z)| *p = z + b * *p);
        old = new;
    }
}
