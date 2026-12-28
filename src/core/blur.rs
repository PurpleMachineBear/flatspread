use super::{img::Img, layout::{Pt, Sheet, Side}};
use crate::par;
use std::cell::Cell;

/// Compares the photo with the laser image, which shows the same pages a moment later. That says
/// how sharp each spot ought to be whatever is printed there, and whether the paper lay still.
pub struct Motion {
    size: f64, // tile size in image widths
    w: usize,
    smeared: Vec<bool>, // the photo was taken too early
    pub moved: Vec<bool>, // columns of tiles that show something else in the laser image
}

pub fn motion(laser: &Img, photo: &Img) -> Option<Motion> {
    if laser.w != photo.w || laser.h < photo.h {
        return None;
    }
    let t = photo.w / 24;
    let (w, h) = (photo.w / t, photo.h / t);
    // Photo sharpness over laser sharpness, and how alike the two are; 0 and NaN = unknown.
    let (l, _, _) = squares(laser, |p| p[0] as i32 - p[1] as i32 > 40);
    let (p, pw, ph) = squares(photo, |p| p[0] as i32 - p[2] as i32 > 45);
    let c = t / CELL;
    let tile = par::map(w * h, |i| (tile_ratio(laser, photo, i % w * t, i / w * t, t), likeness(&l, &p, pw, ph, i % w * c, i / w * c, c)));
    let around = |i: usize, f: &dyn Fn(usize)| {
        let (x, y) = (i % w, i / w);
        for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
            for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                f(yy * w + xx);
            }
        }
    };
    let smeared = (0..w * h).map(|i| {
        if tile[i].0 == 0.0 || tile[i].0 > 0.6 {
            return false;
        }
        let (known, low) = (Cell::new(0), Cell::new(0));
        around(i, &|j| {
            known.set(known.get() + (tile[j].0 > 0.0) as i32);
            low.set(low.get() + (tile[j].0 > 0.0 && tile[j].0 < 0.6) as i32);
        });
        known.get() >= 4 && low.get() * 10 >= known.get() * 7
    });
    let moved = (0..w).map(|x| {
        let near = (0..w * h).filter(|i| (i % w).abs_diff(x) <= 1).map(|i| tile[i].1).filter(|v| !v.is_nan());
        let (known, other) = near.fold((0, 0), |(n, o), v| (n + 1, o + (v < 0.6) as i32));
        known >= 5 && other * 10 > known * 6
    });
    Some(Motion { size: t as f64 / photo.w as f64, w, smeared: smeared.collect(), moved: moved.collect() })
}

/// Mean brightness of small squares, without the laser light or skin. NaN where little is left.
fn squares(m: &Img, odd: impl Fn(&[u8]) -> bool + Sync) -> (Vec<f32>, usize, usize) {
    let (w, h) = (m.w / CELL, m.h / CELL);
    let mut o = vec![f32::NAN; w * h];
    par::rows_mut(&mut o, w, |y0, out| {
        for (i, o) in out.iter_mut().enumerate() {
            let (x, y) = (i % w * CELL, (y0 + i / w) * CELL);
            let (mut s, mut n) = (0u32, 0u32);
            for r in 0..CELL {
                let from = ((y + r) * m.w + x) * 3;
                for p in m.pix[from..from + CELL * 3].chunks_exact(3) {
                    let k = !odd(p) as u32;
                    (s, n) = (s + k * p[1] as u32, n + k);
                }
            }
            if n as usize * 2 > CELL * CELL {
                *o = s as f32 / n as f32;
            }
        }
    });
    (o, w, h)
}
const CELL: usize = 8;

/// How well a tile of the photo agrees with the best place nearby in the laser image, up to 1.
/// NaN if there is nothing printed to compare. A book that slid a little keeps its shape.
fn likeness(laser: &[f32], photo: &[f32], w: usize, h: usize, x0: usize, y0: usize, t: usize) -> f64 {
    const FAR: usize = 3;
    let contrast = |s: f32, ss: f32, n: f32| (ss / n - (s / n) * (s / n)).max(0.0) / (s / n + 20.0).powi(2);
    let (mut best, mut printed) = (f32::NAN, false);
    for dy in 0..=2 * FAR {
        for dx in 0..=2 * FAR {
            if y0 + dy < FAR || x0 + dx < FAR || y0 + dy - FAR + t > h || x0 + dx - FAR + t > w {
                continue;
            }
            let (mut n, mut a, mut b, mut aa, mut bb, mut ab) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
            for y in 0..t {
                let p = &photo[(y0 + y) * w + x0..][..t];
                let l = &laser[(y0 + dy - FAR + y) * w + x0 + dx - FAR..][..t];
                for (&p, &l) in p.iter().zip(l) {
                    if !p.is_nan() && !l.is_nan() {
                        (n, a, b, aa, bb, ab) = (n + 1.0, a + p, b + l, aa + p * p, bb + l * l, ab + p * l);
                    }
                }
            }
            if n * 1.6 < (t * t) as f32 {
                continue;
            }
            let (va, vb) = (contrast(a, aa, n), contrast(b, bb, n));
            printed |= va > 9e-4 || dx == FAR && dy == FAR && vb > 9e-4;
            let both = (ab / n - a / n * (b / n)) / ((a / n + 20.0) * (b / n + 20.0));
            best = best.max(both / va.max(vb).max(1e-9));
        }
    }
    if printed { best as f64 } else { f64::NAN }
}

/// How sharp a tile of the photo is compared with the laser image; 0 = unknown. What moves one way
/// is smeared that way only, so the two directions are looked at apart, and the worse one counts.
fn tile_ratio(laser: &Img, photo: &Img, x0: usize, y0: usize, t: usize) -> f64 {
    let w = photo.w;
    let (l, p) = (&laser.pix[..], &photo.pix[..]);
    let (mut hl, mut hp) = ([0usize; 256], [0usize; 256]);
    let (mut el, mut ep) = ([0u64; 2], [0u64; 2]);
    let (mut n, mut skip) = (0usize, 0usize);
    // The laser shines on the paper around it, too, which would pass for detail across the line.
    const GLOW: usize = 6;
    let lit = |x: usize, y: usize| l[(y * w + x) * 3] as i32 - l[(y * w + x) * 3 + 1] as i32 > 40;
    let (ys, xs) = (y0.max(1)..(photo.h - 1).min(y0 + t), x0.max(1)..(w - 1).min(x0 + t));
    let mut last = vec![0; t]; // how many more rows the line above shines on
    for y in y0.saturating_sub(GLOW)..ys.start {
        xs.clone().for_each(|x| last[x - x0] = if lit(x, y) { GLOW + 1 } else { last[x - x0].max(1) - 1 });
    }
    for y in ys {
        for x in xs.clone() {
            let i = (y * w + x) * 3;
            let on = lit(x, y);
            last[x - x0] = if on { GLOW + 1 } else { last[x - x0].max(1) - 1 };
            if on || p[i] as i32 - p[i + 2] as i32 > 45 {
                skip += 1; // laser light, or skin
                continue;
            }
            if last[x - x0] > 0 || lit(x, (y + GLOW).min(photo.h - 1)) || lit(x, (y + GLOW / 2).min(photo.h - 1)) {
                continue;
            }
            n += 1;
            hl[l[i + 1] as usize] += 1;
            hp[p[i + 1] as usize] += 1;
            let grad = |q: &[u8]| {
                let a = q[i + 4].abs_diff(q[i - 2]).min(60) as u64;
                let c = q[i + 1 + w * 3].abs_diff(q[i + 1 - w * 3]).min(60) as u64;
                [a * a, c * c]
            };
            let (gl, gp) = (grad(l), grad(p));
            (0..2).for_each(|k| (el[k], ep[k]) = (el[k] + gl[k], ep[k] + gp[k]));
        }
    }
    if n == 0 || skip * 6 > n {
        return 0.0;
    }
    let at = |h: &[usize; 256], f: f64| {
        let mut s = 0;
        h.iter().position(|c| { s += c; s as f64 >= f * n as f64 }).unwrap_or(255) as f64
    };
    let (ml, mp) = (at(&hl, 0.9), at(&hp, 0.9));
    if ml < 70.0 || mp < 70.0 || at(&hl, 0.1) < 40.0 {
        return 0.0; // the mat, or the page border
    }
    let (el, ep) = (el.map(|e| e as f64 / n as f64 / ml / ml), ep.map(|e| e as f64 / n as f64 / mp / mp));
    if el[0] + el[1] < 0.004 {
        return 0.0; // blank paper
    }
    let way = |k: usize| if el[k] < 0.0015 { f64::INFINITY } else { (ep[k] / el[k]).sqrt().max(1e-3) };
    way(0).min(way(1))
}

impl Motion {
    /// Counts the smeared tiles that lie on a page.
    pub fn on(&self, s: &Sheet) -> usize {
        let on_page = |i: usize| s.holds(((i % self.w) as f64 + 0.5) * self.size, ((i / self.w) as f64 + 0.5) * self.size);
        (0..self.smeared.len()).filter(|&i| self.smeared[i] && on_page(i)).count()
    }
}

/// Whether a page is so smeared that its print would pass for shade and be cleaned away, as the
/// photo itself tells: a photo from a file has no laser image to compare it with, and a hand may
/// have moved in both. Then nothing on the page is sharp, nor is its outline.
/// That tells it from an empty page where the print of the other side shines through.
/// `low` is the page, laid flat and small.
pub fn soft(src: &Img, s: &Sheet, low: &Img) -> bool {
    let (w, h, t) = (low.w, low.h, low.w / 16);
    if t < 8 || h < 3 * t {
        return false;
    }
    let g = |x: usize, y: usize| low.pix[(y * w + x) * 3 + 1] as i32;
    let tiles: Vec<(usize, usize)> = (1..h / t - 1).flat_map(|y| (1..w / t - 1).map(move |x| (x * t, y * t))).collect();
    let tile = |&(x0, y0): &(usize, usize)| {
        let (mut mean, mut step) = (Vec::with_capacity(t * t / 4), Vec::with_capacity(t * t));
        for y in y0..y0 + t {
            for x in x0..x0 + t {
                let v = g(x, y);
                step.push((g(x + 1, y) - v).abs().max((g(x, y + 1) - v).abs()));
                if x % 2 == 0 && y % 2 == 0 {
                    mean.push((y - 2..=y + 2).flat_map(|y| (x - 2..=x + 2).map(move |x| (x, y))).map(|(x, y)| g(x, y)).sum::<i32>());
                }
            }
        }
        let n = step.len() * 98 / 100;
        let step = *step.select_nth_unstable(n).1 as f64 * 25.0;
        mean.sort_unstable();
        let (top, dark) = (mean[mean.len() * 9 / 10].max(25) as f64, mean[mean.len() / 20] as f64);
        ((top - dark) / top, step / top)
    };
    let tiles = par::map(tiles.len(), |i| tile(&tiles[i]));
    if tiles.iter().filter(|t| t.1 > 0.12).count() * 50 > tiles.len() {
        return false;
    }
    // Where no outline is to be seen, there have to be enough dark smears.
    outline(src, s).map_or_else(|| tiles.iter().filter(|t| t.0 > 0.08 && t.1 < 0.3 * t.0).count() >= 8, |sharp| sharp < 0.4)
}

/// How sharp the sharpest side of a page is: the part of the step from the desk to the paper that
/// lies within half a millimetre. It is 0.6 or more, mostly 1, on 640 pages of real books.
fn outline(src: &Img, s: &Sheet) -> Option<f64> {
    let side = |at: &dyn Fn(f64, f64) -> Pt| {
        let wide = src.w as f64;
        let (far, near) = ((0.012 * wide) as isize, (0.0008 * wide).ceil() as usize);
        let mut steps: Vec<f64> = (1..60).filter_map(|i| {
            let (a, b) = (at(i as f64 / 60.0, 0.0), at(i as f64 / 60.0, 0.02));
            let (dx, dy) = (b.x - a.x, b.y - a.y);
            let l = (dx * dx + dy * dy).sqrt().max(1e-9);
            let line = (-far..=far).map(|k| {
                let (x, y) = (a.x * wide + dx / l * k as f64, a.y * wide + dy / l * k as f64);
                (x >= 0.0 && y >= 0.0 && x < wide && y < src.h as f64).then(|| src.at(x as usize, y as usize)[1] as i32)
            }).collect::<Option<Vec<_>>>()?;
            let all = line.iter().max()? - line.iter().min()?;
            let most = line.windows(near + 1).map(|w| (w[near] - w[0]).abs()).max()?;
            (all >= 50).then_some(most as f64 / all as f64)
        }).collect();
        steps.sort_by(f64::total_cmp);
        (steps.len() >= 20).then(|| steps[steps.len() / 2])
    };
    let out = |v, d| s.at(if s.side == Side::Right { 1.0 - d } else { d }, v);
    [side(&|u, d| s.at(u, d)), side(&|u, d| s.at(u, 1.0 - d)), side(&out)].into_iter().flatten().reduce(f64::max)
}
