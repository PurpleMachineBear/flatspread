//! What a lamp hides on glossy paper, or a finger, can be seen in an earlier photo of the same page,
//! if the book or the hand lay a little differently then. The two pages are flat by now, so what is
//! left between them is a small shift and stretch, measured on the print around the gap. Where that
//! print does not agree, nothing is taken over.
use super::img::*;
use crate::par;

/// Side of the squares in which gaps are noted, in pixels of the page.
pub const CELL: usize = 16;
/// How far around a gap its surroundings are compared, in squares.
const RING: usize = 24;
/// Pages are placed on the sheet this precisely at worst, in squares.
const REACH: isize = 20;

/// A clean page, and where it is hidden.
pub struct Sight {
    pub m: Img,
    pub gaps: Vec<bool>,
    pub hand: Vec<bool>, // which of them are below a finger
    pub dpi: Option<f64>,
}

impl Sight {
    pub fn cells(m: &Img) -> (usize, usize) {
        (m.w.div_ceil(CELL), m.h.div_ceil(CELL))
    }

    /// The gaps with what is spoilt around them. The specks around a lamp were wiped, perhaps with
    /// some print; the shade of a finger is part of the gap already.
    fn hidden(&self) -> Vec<bool> {
        let (w, h) = Sight::cells(&self.m);
        let part = |hand: bool, r: usize| dilate(&self.gaps.iter().zip(&self.hand).map(|(&g, &h)| g && h == hand).collect::<Vec<_>>(), w, h, r, true);
        part(false, 5).iter().zip(part(true, 1)).map(|(a, b)| a | b).collect()
    }
}

/// A smaller gray copy; what is hidden counts as unknown.
struct Low {
    w: usize,
    h: usize,
    v: Vec<f32>,
}

impl Low {
    fn new(s: &Sight, hidden: &[bool], q: usize) -> Low {
        let (w, h, across) = (s.m.w / q, s.m.h / q, Sight::cells(&s.m).0);
        let mut v = vec![0f32; w * h];
        par::rows_mut(&mut v, w, |y0, out| {
            for (j, out) in out.chunks_exact_mut(w).enumerate() {
                let y = (y0 + j) * q;
                for (i, o) in out.iter_mut().enumerate() {
                    *o = if hidden[y / CELL * across + i * q / CELL] {
                        f32::NAN
                    } else {
                        let px = |r: usize| &s.m.pix[((y + r) * s.m.w + i * q) * 3..][..q * 3];
                        (0..q).flat_map(px).map(|&v| v as u32).sum::<u32>() as f32 / (3 * q * q) as f32
                    };
                }
            }
        });
        Low { w, h, v }
    }

    /// Brightness and slopes between pixels, not a number where unknown.
    fn at(&self, x: f64, y: f64) -> [f64; 3] {
        if !(x >= 0.0 && y >= 0.0 && x < (self.w - 1) as f64 && y < (self.h - 1) as f64) {
            return [f64::NAN; 3];
        }
        let (i, j) = (x as usize, y as usize);
        let (fx, fy) = (x - i as f64, y - j as f64);
        let v = |i: usize, j: usize| self.v[j * self.w + i] as f64;
        let (a, b, c, d) = (v(i, j), v(i + 1, j), v(i, j + 1), v(i + 1, j + 1));
        let (l, r, t, u) = (a + (c - a) * fy, b + (d - b) * fy, a + (b - a) * fx, c + (d - c) * fx);
        [l + (r - l) * fx, r - l, u - t]
    }
}

/// From a place on the new page to the same on the old one, as a smooth surface around `mid`: both
/// were flattened on their own, each a little differently. Then how the brightness there becomes
/// the one here.
#[derive(Clone)]
struct Way {
    mid: (f64, f64),
    x: [f64; N],
    y: [f64; N],
    light: [f64; 2],
}

/// Terms of the surface: a shift, stretches and bends.
const N: usize = 10;
/// The distance at which all of them are of one size, in pixels.
const SIZE: f64 = (RING * CELL) as f64;
/// How much print it takes to believe in a bend.
const HOLD: f64 = 100.0;

impl Way {
    fn terms(&self, x: f64, y: f64) -> [f64; N] {
        let (u, v) = ((x - self.mid.0) / SIZE, (y - self.mid.1) / SIZE);
        [1.0, u, v, u * u, u * v, v * v, u * u * u, u * u * v, u * v * v, v * v * v]
    }

    fn to(&self, x: f64, y: f64) -> (f64, f64) {
        let t = self.terms(x, y);
        let sum = |p: &[f64; N]| p.iter().zip(t).map(|(p, t)| p * t).sum::<f64>();
        (x + sum(&self.x), y + sum(&self.y))
    }

    /// How well both agree at the places `on` of a copy at `1 / q`: their correlation, and the
    /// contrast of the print there. `close` tells for each place how much it matters. `None` if
    /// there is too little to compare.
    fn agree(&self, a: &Low, b: &Low, on: &[(usize, usize)], close: &[f64], q: usize) -> Option<(f64, f64)> {
        let half = (q as f64 - 1.0) / 2.0;
        let sums = par::map(on.len().div_ceil(4096), |k| {
            let mut s = [0.0; 6];
            for (&(i, j), close) in on.iter().zip(close).skip(k * 4096).take(4096) {
                let (x, y) = self.to((i * q) as f64 + half, (j * q) as f64 + half);
                let (u, v) = (a.v[j * a.w + i] as f64, b.at((x - half) / q as f64, (y - half) / q as f64)[0]);
                if u.is_finite() && v.is_finite() {
                    s.iter_mut().zip([1.0, u, v, u * u, v * v, u * v]).for_each(|(s, t)| *s += close * t);
                }
            }
            s
        });
        let s = sums.iter().fold([0.0; 6], |mut t, s| {
            t.iter_mut().zip(s).for_each(|(t, s)| *t += s);
            t
        });
        let n = s[0];
        let all: f64 = close.iter().sum();
        if n < 0.5 * all || n * (on.len() as f64) < 30.0 * all {
            return None;
        }
        let (a, b, ab) = (s[3] / n - s[1] * s[1] / n / n, s[4] / n - s[2] * s[2] / n / n, s[5] / n - s[1] * s[2] / n / n);
        Some((ab / (a.max(0.0) * b.max(0.0)).sqrt().max(1.0), a.max(0.0).sqrt()))
    }

    /// Brings both pages together by least squares, print that differs aside. `close` tells for each
    /// place how much it matters.
    fn refine(&mut self, a: &Low, b: &Low, on: &[(usize, usize)], close: &[f64], q: usize) -> Option<()> {
        let half = (q as f64 - 1.0) / 2.0;
        const ALL: usize = 2 * N + 2;
        let mut s = 40.0;
        for _ in 0..12 {
            let me = &*self;
            let sums = par::map(on.len().div_ceil(2048), |k| {
                let (mut m, mut off) = ([[0.0; ALL + 1]; ALL], Vec::new());
                for (&(i, j), close) in on.iter().zip(close).skip(k * 2048).take(2048) {
                    let (x0, y0) = ((i * q) as f64 + half, (j * q) as f64 + half);
                    let (x, y) = me.to(x0, y0);
                    let ([v, dx, dy], t) = (b.at((x - half) / q as f64, (y - half) / q as f64), a.v[j * a.w + i] as f64);
                    if !(v + dx + dy + t).is_finite() {
                        continue;
                    }
                    let e = t - me.light[0] * v - me.light[1];
                    let terms = me.terms(x0, y0);
                    let (gx, gy) = (me.light[0] * dx / q as f64, me.light[0] * dy / q as f64);
                    let mut r = [e; ALL + 1];
                    for (k, t) in terms.iter().enumerate() {
                        (r[k], r[N + k]) = (gx * t, gy * t);
                    }
                    (r[2 * N], r[2 * N + 1]) = (v / 100.0, 1.0);
                    let z = e / (4.5 * s);
                    let k = if z.abs() < 1.0 { close * (1.0 - z * z) * (1.0 - z * z) } else { 0.0 };
                    for (m, l) in m.iter_mut().zip(r) {
                        m.iter_mut().zip(r).for_each(|(m, r)| *m += k * l * r);
                    }
                    // Most of a page is blank. How well both agree shows at the edges of print.
                    if gx.abs() + gy.abs() > 4.0 / q as f64 {
                        off.push(e.abs());
                    }
                }
                (m, off)
            });
            let mut m = vec![vec![0.0; ALL + 1]; ALL];
            let mut off = Vec::new();
            for (part, o) in sums {
                m.iter_mut().zip(part).for_each(|(m, p)| m.iter_mut().zip(p).for_each(|(m, p)| *m += p));
                off.extend(o);
            }
            if off.len() < 30 {
                return None;
            }
            // Where there is no print to tell, nothing changes; a page hardly stretches or bends.
            for (k, row) in m.iter_mut().enumerate() {
                row[k] += s * s * if k >= 2 * N || k % N == 0 { 1.0 } else if k % N < 3 { 30.0 } else { HOLD };
            }
            let d = eliminate(m)?;
            s = 1.48 * percentile_mut(&mut off, 0.5) + 2.0;
            (0..N).for_each(|k| (self.x[k], self.y[k]) = (self.x[k] + d[k], self.y[k] + d[N + k]));
            (self.light[0], self.light[1]) = (self.light[0] + d[2 * N] / 100.0, self.light[1] + d[2 * N + 1]);
            if d[..2 * N].iter().all(|d| d.abs() < 0.02) {
                break;
            }
        }
        Some(())
    }
}

/// Whether both show the same page, by blocks all over it: two pages may share a picture or a frame
/// that a gap lies in, but not all their text. `at` gives the way for a shift from where the pages
/// as a whole fit best, around the middle of a block. `None` if there is too little print to tell.
fn same(coarse: &(Low, Low), fine: &(Low, Low), at: &(dyn Fn(f64, f64, (f64, f64)) -> Way + Sync)) -> Option<bool> {
    const BLOCK: usize = 192; // in pixels: some lines of text
    let (w, h) = (coarse.0.w * 8 / BLOCK, coarse.0.h * 8 / BLOCK);
    let some: Vec<(usize, usize)> = (0..h).flat_map(|j| (0..w).map(move |i| (i, j))).filter(|(i, j)| (i + j) % 2 == 0).collect();
    let fits = par::map(some.len(), |k| {
        let (x0, y0) = (some[k].0 * BLOCK, some[k].1 * BLOCK);
        let mid = ((x0 + BLOCK / 2) as f64, (y0 + BLOCK / 2) as f64);
        let on = |a: &Low, q: usize| (y0 / q..(y0 + BLOCK) / q).flat_map(|j| (x0 / q..(x0 + BLOCK) / q).map(move |i| (i, j))).filter(|(i, j)| a.v[j * a.w + i].is_finite()).collect::<Vec<_>>();
        let (a, b) = coarse;
        let seen = on(a, 8);
        let all = vec![1.0; BLOCK * BLOCK / 16];
        if seen.len() < BLOCK * BLOCK / 128 || at(0.0, 0.0, mid).agree(a, b, &seen, &all[..seen.len()], 8)?.1 < 12.0 {
            return None; // hidden, or blank
        }
        let near = (-4..=4).flat_map(|y| (-4..=4).map(move |x| at((x * 8) as f64, (y * 8) as f64, mid)));
        let mut way = near.filter_map(|way| Some((way.agree(a, b, &seen, &all[..seen.len()], 8)?.0, way))).max_by(|a, b| a.0.total_cmp(&b.0))?.1;
        way.refine(a, b, &seen, &all[..seen.len()], 8);
        let (a, b) = fine;
        let seen = on(a, 4);
        way.refine(a, b, &seen, &all[..seen.len()], 4);
        Some(way.agree(a, b, &seen, &all[..seen.len()], 4)?.0)
    });
    let fits: Vec<f64> = fits.into_iter().flatten().collect();
    // The lowest quarter of the blocks ends at 0.92 or more on real retakes, at 0.86 on small print
    // without a laser, and at 0.52 or less on other pages, also those that share a picture.
    (fits.len() >= 4).then(|| 4 * fits.iter().filter(|r| **r > 0.65).count() >= 3 * fits.len())
}

/// Fills the gaps of `new` with what `old` shows there.
pub fn mend(new: &mut Sight, old: &Sight) {
    let ((w, h), (ow, _)) = (Sight::cells(&new.m), Sight::cells(&old.m));
    if new.m.w.min(new.m.h).min(old.m.w).min(old.m.h) < 40 * CELL {
        return;
    }
    let (hidden, unseen) = (new.hidden(), old.hidden());
    let ratio = match (new.dpi, old.dpi) {
        (Some(a), Some(b)) => clamp(b / a, 0.9, 1.1),
        _ => 1.0,
    };
    let low = |q: usize| (Low::new(new, &hidden, q), Low::new(old, &unseen, q));
    let start = |mid: (f64, f64), dx: f64, dy: f64| {
        let k = ratio - 1.0;
        let (mut x, mut y) = ([0.0; N], [0.0; N]);
        (x[0], x[1], y[0], y[2]) = (dx + k * mid.0, k * SIZE, dy + k * mid.1, k * SIZE);
        Way { mid, x, y, light: [1.0, 0.0] }
    };
    // First as a whole, by the lines of text and pictures.
    let (a, b) = low(CELL);
    let all: Vec<(usize, usize)> = (0..a.h).flat_map(|j| (0..a.w).map(move |i| (i, j))).collect();
    let best = |way: &dyn Fn(isize, isize) -> Way, r: isize, a: &Low, b: &Low, on: &[(usize, usize)], close: &[f64], q: usize| {
        let shifts = (-r..=r).flat_map(|y| (-r..=r).map(move |x| (x, y)));
        shifts.filter_map(|(x, y)| Some((way(x, y).agree(a, b, on, close, q)?.0, x, y))).max_by(|a, b| a.0.total_cmp(&b.0))
    };
    let at = |x: isize, y: isize| start((0.0, 0.0), (x * CELL as isize) as f64, (y * CELL as isize) as f64);
    let Some((whole, x, y)) = best(&at, REACH, &a, &b, &all, &vec![1.0; all.len()], CELL) else { return };
    let (x, y) = ((x * CELL as isize) as f64, (y * CELL as isize) as f64);
    let levels = [(CELL, (a, b)), (8, low(8)), (4, low(4))];
    if same(&levels[1].1, &levels[2].1, &|i, j, mid| start(mid, x + i, y + j)) == Some(false) {
        return;
    }
    let mut filled = vec![None; w * h];
    let mut ways: Vec<Way> = Vec::new();
    for gap in components(&hidden, w, h) {
        if gap.iter().all(|&k| !new.gaps[k]) {
            continue;
        }
        let mut own = vec![false; w * h];
        gap.iter().for_each(|&k| own[k] = true);
        // It is at the seam that both have to fit.
        let mut close = vec![0.0; w * h];
        for (r, k) in [(RING, 0.03), (RING * 2 / 3, 0.1), (RING / 3, 0.4), (RING / 6, 1.0)] {
            close.iter_mut().zip(dilate(&own, w, h, r, true)).filter(|c| c.1).for_each(|(c, _)| *c = k);
        }
        let n = gap.len() as f64;
        let mid = gap.iter().fold((0.0, 0.0), |m, &k| (m.0 + (k % w * CELL) as f64 / n, m.1 + (k / w * CELL) as f64 / n));
        let mut way = start(mid, x, y);
        let mut sure = None;
        for (q, (a, b)) in &levels {
            let on: Vec<(usize, usize)> = (0..a.h).flat_map(|j| (0..a.w).map(move |i| (i, j))).filter(|(i, j)| close[j * q / CELL * w + i * q / CELL] > 0.0 && a.v[j * a.w + i].is_finite()).collect();
            let part: Vec<f64> = on.iter().map(|(i, j)| close[j * q / CELL * w + i * q / CELL]).collect();
            if *q == CELL {
                let at = |i: isize, j: isize| start(mid, x + (i * CELL as isize) as f64, y + (j * CELL as isize) as f64);
                if let Some((_, i, j)) = best(&at, 2, a, b, &on, &part, CELL) {
                    way = at(i, j);
                }
            }
            let mut finer = way.clone();
            if finer.refine(a, b, &on, &vec![1.0; on.len()], *q).is_some() {
                way = finer;
            }
            sure = way.agree(a, b, &on, &part, *q);
            // The paper may have bent just there.
            let mut finer = way.clone();
            if *q == 4 && finer.refine(a, b, &on, &part, *q).is_some() {
                let own = finer.agree(a, b, &on, &part, *q);
                if own.is_some_and(|o| sure.is_none_or(|s| o.0 > s.0)) {
                    (way, sure) = (finer, own);
                }
            }
        }
        // Blank paper all around tells nothing, but then the page as a whole does.
        if !sure.is_some_and(|(r, print)| r > 0.87 || print < 6.0 && whole > 0.8) {
            continue;
        }
        for k in gap {
            let seen = [(0, 0), (CELL, 0), (0, CELL), (CELL, CELL)].iter().all(|(i, j)| {
                let (x, y) = way.to((k % w * CELL + i) as f64, (k / w * CELL + j) as f64);
                x >= 1.0 && y >= 1.0 && x < old.m.w as f64 - 2.0 && y < old.m.h as f64 - 2.0 && !unseen[y as usize / CELL * ow + x as usize / CELL]
            });
            if seen {
                filled[k] = Some(ways.len());
                new.gaps[k] = false;
            }
        }
        ways.push(way);
    }
    if ways.is_empty() {
        return;
    }
    // Both pages run into one another within a square.
    let part = |i: isize, j: isize| (i >= 0 && j >= 0 && i < w as isize && j < h as isize && filled[j as usize * w + i as usize].is_some()) as u8 as f64;
    let edge = dilate(&filled.iter().map(|f| f.is_some()).collect::<Vec<_>>(), w, h, 1, true);
    let width = new.m.w;
    par::rows_mut(&mut new.m.pix, width * 3, |y0, out| {
        for (n, row) in out.chunks_exact_mut(width * 3).enumerate() {
            let (j, y) = ((y0 + n) / CELL, (y0 + n) % CELL);
            for i in (0..w).filter(|i| edge[j * w + i]) {
                let around = (j.saturating_sub(1)..(j + 2).min(h)).flat_map(|b| (i.saturating_sub(1)..(i + 2).min(w)).map(move |a| b * w + a));
                let Some(way) = filled[j * w + i].or_else(|| around.filter_map(|k| filled[k]).next()).map(|f| &ways[f]) else { continue };
                for x in 0..CELL.min(width - i * CELL) {
                    // Bilinear between the middles of squares.
                    let (u, v) = ((x as f64 + 0.5) / CELL as f64 - 0.5, (y as f64 + 0.5) / CELL as f64 - 0.5);
                    let (a, b) = (i as isize + u.floor() as isize, j as isize + v.floor() as isize);
                    let (fu, fv) = (u - u.floor(), v - v.floor());
                    let k = (part(a, b) * (1.0 - fu) + part(a + 1, b) * fu) * (1.0 - fv) + (part(a, b + 1) * (1.0 - fu) + part(a + 1, b + 1) * fu) * fv;
                    if k <= 0.0 {
                        continue;
                    }
                    let (sx, sy) = way.to((i * CELL + x) as f64, (j * CELL + y) as f64);
                    let from = cubic(&old.m, sx, sy);
                    for (p, f) in row[(i * CELL + x) * 3..][..3].iter_mut().zip(from) {
                        *p = (*p as f64 * (1.0 - k) + clamp(way.light[0] * f + way.light[1], 0.0, 255.0) * k + 0.5) as u8;
                    }
                }
            }
        }
    });
}

/// The colour between pixels, sharp.
fn cubic(m: &Img, x: f64, y: f64) -> [f64; 3] {
    let weights = |t: f64| [((2.0 - t) * t - 1.0) * t / 2.0, ((3.0 * t - 5.0) * t * t + 2.0) / 2.0, ((4.0 - 3.0 * t) * t + 1.0) * t / 2.0, (t - 1.0) * t * t / 2.0];
    let (i, j) = (x.floor(), y.floor());
    let (a, b) = (weights(x - i), weights(y - j));
    let mut o = [0.0; 3];
    for (n, b) in b.iter().enumerate() {
        let r = (j as isize + n as isize - 1).clamp(0, m.h as isize - 1) as usize;
        for (k, a) in a.iter().enumerate() {
            let c = (i as isize + k as isize - 1).clamp(0, m.w as isize - 1) as usize;
            o.iter_mut().zip(m.at(c, r)).for_each(|(o, &p)| *o += a * b * p as f64);
        }
    }
    o.map(|v| clamp(v, 0.0, 255.0))
}
