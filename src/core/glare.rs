//! Glossy paper mirrors the lamps. There the picture is burnt out, and the scanner's own sharpening
//! puts black specks between the white ones. The picture with the laser is taken a moment later at
//! a quarter of the resolution and has no such specks: what is not dark there was never printed.
use super::img::*;
use super::layout::Pt;
use crate::par;

const BURNT: u8 = 250;
const DARK: f64 = 0.55;
/// One row in so many is enough to look for it.
const ROWS: usize = 4;

/// Finds where lamps are mirrored, in units of the width of the photo, and wipes the specks there
/// if `wipe`. `lit` is the picture with the laser.
pub fn clear(m: &mut Img, lit: Option<&Img>, wipe: bool) -> Vec<Pt> {
    let cell = m.w / 464;
    if cell < 6 {
        return Vec::new();
    }
    let (w, h) = (m.w / cell, m.h / cell);
    let mut share = vec![0f32; w * h];
    par::rows_mut(&mut share, w, |j0, out| {
        for (j, out) in out.chunks_exact_mut(w).enumerate() {
            for y in ((j0 + j) * cell..(j0 + j + 1) * cell).step_by(ROWS) {
                for (o, px) in out.iter_mut().zip(m.pix[y * m.w * 3..].chunks_exact(cell * 3)) {
                    *o += px.chunks_exact(3).filter(|p| p[0] >= BURNT && p[1] >= BURNT && p[2] >= BURNT).count() as f32;
                }
            }
        }
    });
    let whole = (cell * cell.div_ceil(ROWS)) as f32;
    // A picture drawn on pure white is not burnt out.
    if share.iter().sum::<f32>() > 0.1 * whole * share.len() as f32 {
        return Vec::new();
    }
    let around = |k: usize, r: usize| {
        let (i, j) = (k % w, k / w);
        (j.saturating_sub(r)..(j + r + 1).min(h)).flat_map(move |y| (i.saturating_sub(r)..(i + r + 1).min(w)).map(move |x| y * w + x))
    };
    // Between letters a quarter may be burnt by sharpening, never more.
    let mut mean = vec![0f32; w * h];
    par::rows_mut(&mut mean, w, |y, out| out.iter_mut().enumerate().for_each(|(x, o)| *o = around(y * w + x, 2).map(|e| share[e]).sum::<f32>() / (25.0 * whole)));
    if mean.iter().all(|&v| v < 0.4) {
        return Vec::new();
    }
    let mut found = Vec::new();
    for c in components(&mean.iter().map(|&v| v > 0.15).collect::<Vec<_>>(), w, h) {
        if c.iter().all(|&k| mean[k] < 0.4) {
            continue;
        }
        found.extend(c.iter().map(|&k| Pt { x: (k % w) as f64 * cell as f64 / m.w as f64, y: (k / w) as f64 * cell as f64 / m.w as f64 }));
        if wipe {
            let grow = |r: usize| {
                let mut g = vec![false; w * h];
                c.iter().for_each(|&k| around(k, r).for_each(|e| g[e] = true));
                g
            };
            // With a second picture to go by, the thinner specks farther out can go as well.
            let r = if lit.is_some() { 6 } else { 1 };
            let (spot, near, far) = (grow(r), grow(2), grow(8));
            let ring: Vec<usize> = (0..w * h).filter(|&k| far[k] && !near[k]).collect();
            specks(m, lit, cell, w, &spot, &ring);
        }
    }
    found
}

/// Wipes the specks in the squares of `spot`, and makes nothing there brighter than the paper in
/// the squares of `ring` around it.
fn specks(m: &mut Img, lit: Option<&Img>, cell: usize, w: usize, spot: &[bool], ring: &[usize]) {
    let pixels = |k: usize, step: usize| {
        let (x0, y0) = (k % w * cell, k / w * cell);
        (y0..y0 + cell).step_by(step).flat_map(move |y| (x0..x0 + cell).step_by(step).map(move |x| (x, y)))
    };
    let mut paper = [0u8; 3];
    for (c, p) in paper.iter_mut().enumerate() {
        let mut v: Vec<f64> = ring.iter().flat_map(|&k| pixels(k, 4)).map(|(x, y)| m.at(x, y)[c] as f64).collect();
        let half = percentile_mut(&mut v, 0.5);
        // Around it a picture has many colours, paper but one.
        if v.iter().filter(|v| (**v - half).abs() < 0.12 * half).count() * 2 < v.len().max(1) {
            return;
        }
        *p = half as u8;
    }
    let top = |p: &[u8]| p[0].max(p[1]).max(p[2]) as f64;
    let white = top(&paper);
    // On a dark cover nothing tells the lamp from what is printed.
    if white < 120.0 {
        return;
    }
    let cells: Vec<usize> = (0..spot.len()).filter(|&k| spot[k]).collect();
    let (x0, x1) = (cells.iter().map(|k| k % w).min().unwrap() * cell, (cells.iter().map(|k| k % w).max().unwrap() + 1) * cell);
    let (y0, y1) = (cells[0] / w * cell, (cells[cells.len() - 1] / w + 1) * cell);
    let (bw, bh) = (x1 - x0, y1 - y0);
    let (mut dark, mut bright) = (vec![false; bw * bh], vec![false; bw * bh]);
    for (x, y) in cells.iter().flat_map(|&k| pixels(k, 1)) {
        dark[(y - y0) * bw + x - x0] = top(m.at(x, y)) < 0.75 * white;
        bright[(y - y0) * bw + x - x0] = m.at(x, y).iter().all(|&v| v >= BURNT);
    }
    let bright = dilate(&bright, bw, bh, cell / 2, true);
    // Without a second picture only the smallest marks are taken for specks.
    let mut small = vec![false; bw * bh];
    for c in components(&dark, bw, bh) {
        let (mut lo, mut hi) = ((bw, bh), (0, 0));
        for (x, y) in c.iter().map(|p| (p % bw, p / bw)) {
            (lo, hi) = ((lo.0.min(x), lo.1.min(y)), (hi.0.max(x), hi.1.max(y)));
        }
        if (hi.0 - lo.0).max(hi.1 - lo.1) * 2 < cell * 3 {
            c.iter().for_each(|&p| small[p] = true);
        }
    }
    let lit = lit.filter(|l| l.w >= 400 && l.w <= m.w).map(|l| (l, l.w as f64 / m.w as f64, shift(m, l, cell, w, ring)));
    let printed = |x: usize, y: usize| {
        let by_size = !small[(y - y0) * bw + x - x0];
        let Some((l, f, (dx, dy))) = lit else { return by_size };
        let (u, v) = ((x as f64 * f) as isize + dx, (y as f64 * f) as isize + dy);
        let mut low = f64::INFINITY;
        for (a, b) in (-1..=1).flat_map(|b| (-1..=1).map(move |a| (u + a, v + b))) {
            if a < 0 || b < 0 || a >= l.w as isize || b >= l.h as isize {
                return by_size;
            }
            let p = l.at(a as usize, b as usize);
            if p[0] as i32 * 2 - p[1] as i32 - p[2] as i32 > 80 {
                return by_size; // the laser itself
            }
            low = low.min(top(p));
        }
        low < if by_size { 0.55 } else { 0.42 } * white || low < top(m.at(x, y)) + 0.1 * white
    };
    // Print that is burnt out in the photo can still be dark in the second picture.
    let saved = |x: usize, y: usize| -> Option<[u8; 3]> {
        let (l, f, (dx, dy)) = lit?;
        let (u, v) = ((x as f64 + 0.5) * f - 0.5 + dx as f64, (y as f64 + 0.5) * f - 0.5 + dy as f64);
        if u < 1.0 || v < 1.0 || u >= l.w as f64 - 2.0 || v >= l.h as f64 - 2.0 {
            return None;
        }
        let (i, j) = (u as usize, v as usize);
        let (fu, fv) = (u - i as f64, v - j as f64);
        let mut o = [0u8; 3];
        for (c, o) in o.iter_mut().enumerate() {
            let at = |a: usize, b: usize| l.at(a, b)[c] as f64;
            *o = ((at(i, j) * (1.0 - fu) + at(i + 1, j) * fu) * (1.0 - fv) + (at(i, j + 1) * (1.0 - fu) + at(i + 1, j + 1) * fu) * fv + 0.5) as u8;
        }
        let (i, j) = ((u + 0.5) as usize, (v + 0.5) as usize);
        let around = (j - 1..j + 2).flat_map(|b| (i - 1..i + 2).map(move |a| top(l.at(a, b)))).sum::<f64>() / 9.0;
        (top(&o) < DARK * white && around < 0.7 * white).then_some(o)
    };
    let verdict: Vec<bool> = (0..bw * bh).map(|k| dark[k] && bright[k] && !printed(x0 + k % bw, y0 + k / bw)).collect();
    for (x, y) in cells.iter().flat_map(|&k| pixels(k, 1)) {
        let k = (y - y0) * bw + x - x0;
        let (gone, other) = (verdict[k], if bright[k] && !(dark[k] && !verdict[k]) { saved(x, y) } else { None });
        for (c, (v, p)) in m.pix[(y * m.w + x) * 3..][..3].iter_mut().zip(paper).enumerate() {
            *v = other.map_or(if gone { p } else { p.min(*v) }, |o| o[c].min(p));
        }
    }
}

/// How far the paper moved between the two pictures, in pixels of the second, by what surrounds
/// the glare.
fn shift(m: &Img, l: &Img, cell: usize, w: usize, ring: &[usize]) -> (isize, isize) {
    let f = l.w as f64 / m.w as f64;
    let n = (1.0 / f).round().max(1.0) as usize;
    let gray = |p: &[u8]| p.iter().map(|&v| v as i32).sum::<i32>() / 3;
    let mut at: Vec<(isize, isize, i32)> = Vec::new();
    for (i, j) in ring.iter().map(|&k| (k % w * cell, k / w * cell)) {
        let (a, b) = ((i as f64 * f).ceil() as usize, (j as f64 * f).ceil() as usize);
        for (u, v) in (b..).take_while(|v| (*v as f64) < (j + cell) as f64 * f).flat_map(|v| (a..).take_while(move |u| (*u as f64) < (i + cell) as f64 * f).map(move |u| (u, v))) {
            let (x, y) = ((u as f64 / f) as usize, (v as f64 / f) as usize);
            if x + n <= m.w && y + n <= m.h {
                let sum: i32 = (y..y + n).flat_map(|y| (x..x + n).map(move |x| (x, y))).map(|(x, y)| gray(m.at(x, y))).sum();
                at.push((u as isize, v as isize, sum / (n * n) as i32));
            }
        }
    }
    let r = (l.w / 128) as isize;
    let cost = |dx: isize, dy: isize| -> i64 {
        let off = |&(u, v, g): &(isize, isize, i32)| {
            let (u, v) = (u + dx, v + dy);
            if u < 0 || v < 0 || u >= l.w as isize || v >= l.h as isize {
                return 60;
            }
            (gray(l.at(u as usize, v as usize)) - g).abs().min(60) as i64
        };
        at.iter().map(off).sum::<i64>() + at.len() as i64 * (dx.abs() + dy.abs()) as i64 / 20
    };
    (-r..=r).flat_map(|dy| (-r..=r).map(move |dx| (dx, dy))).min_by_key(|&(dx, dy)| cost(dx, dy)).unwrap()
}
