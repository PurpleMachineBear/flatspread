use super::img::*;
use super::laser::{lerp, Relief};
use super::layout::{bend, unbend, Edge, Outline, Pt, Sheet, Side, FOCAL_RATIO as F, SHEET_COLS};

const N: usize = 512; // columns of paper
const CX: f64 = 0.5;

/// The paper under one laser line, in equal steps of paper: x, y, z in space.
struct Row {
    p: Vec<[f64; 3]>,
    length: f64,
}

/// Lines that differ by a larger part of the width do not run between the same two edges.
pub(super) const APART: f64 = 0.05;

/// The width of the paper, if the lines agree on it well enough to be told what each has too much.
fn agreed(lengths: [f64; 3]) -> Option<f64> {
    let width = percentile(&lengths, 0.5);
    let (lo, hi) = lengths.iter().fold((f64::MAX, 0f64), |(a, b), &v| (a.min(v), b.max(v)));
    (hi - lo <= APART * width).then_some(width)
}

/// Where a place on the paper, so far from its outer edge, is on a line that reads `len` for
/// `width`. What the line has too much or too little is beside the edges, a third of it at the
/// outer one: all between them keeps its size, and print that stands upright stays so.
pub(super) fn place(a: f64, width: f64, len: f64) -> f64 {
    const OUTER: f64 = 0.35;
    const REACH: f64 = 1.5;
    let out = OUTER * (len - width);
    let gut = len - width - out;
    let (near, far) = (REACH * out.abs(), REACH * gut.abs());
    if a < near {
        a * (near + out) / near
    } else if a <= width - far {
        a + out
    } else {
        len - (width - a) * (far + gut) / far
    }
}

impl Row {
    /// Lays the paper, of this length, out so that equal steps are equal places on a page of this width.
    fn lay(&mut self, len: f64, width: f64, side: Side) {
        let old = std::mem::take(&mut self.p);
        let turn = |t: f64| if side == Side::Left { t } else { 1.0 - t };
        self.p = (0..=N)
            .map(|i| {
                let t = clamp(turn(place(turn(i as f64 / N as f64) * width, width, len) / len), 0.0, 1.0) * N as f64;
                let j = (t as usize).min(N - 1);
                std::array::from_fn(|c| old[j][c] + (old[j + 1][c] - old[j][c]) * (t - j as f64))
            })
            .collect();
    }
}

/// A column of paper: a straight line in space, x and z as functions of y - yc.
#[derive(Clone, Copy)]
struct Column {
    x0: f64,
    xs: f64,
    z0: f64,
    zs: f64,
}

struct View {
    cy: f64,
    yc: f64,
}
impl View {
    fn depth(&self, c: Column, y: f64) -> f64 {
        (c.z0 + c.zs * (y - self.yc)).max(0.5)
    }
    fn project(&self, c: Column, y: f64) -> Pt {
        let z = self.depth(c, y);
        let (x, y) = bend((c.x0 + c.xs * (y - self.yc)) / z, y / z);
        Pt { x: CX + x, y: self.cy + y }
    }
}

/// Reconstructs one page as a surface in space from the measured lines and unrolls it. Unlike
/// the outline it copes with fingers over the page border and with pages that bulge more at one
/// end. l and r are the side edges. None when the lines do not cover the page well enough.
pub fn laser_sheet(rel: &Relief, o: &Outline, l: Edge, r: Edge, side: Side) -> Option<Sheet> {
    let n = o.w as f64;
    let cy = o.h as f64 / n / 2.0;
    let mut rows: Vec<Row> = (0..rel.line.len()).filter_map(|k| unroll(rel, k, |y| l.at(y * n) / n, |y| r.at(y * n) / n, cy, side, o)).collect();
    if rows.len() < 2 {
        return None;
    }
    let lengths: Vec<f64> = rows.iter().map(|r| r.length).collect();
    let mut width = percentile(&lengths, 0.5);
    if lengths.iter().any(|v| (v / width - 1.0).abs() > 0.06) {
        return None; // the lines disagree: something else is in view
    }
    if let (Some(long), [a, b, c], true) = (rel.long, &lengths[..], side != Side::Single) {
        let own = [a / long[0], b / long[1], c / long[2]];
        if let Some(w) = agreed(own) {
            width = w;
            rows.iter_mut().zip(own).for_each(|(r, len)| r.lay(len, w, side));
        }
    }
    let q = rows.len() as f64;
    let view = View { cy, yc: rows.iter().fold(0.0, |s, r| s + r.p[N / 2][1] / q) };
    let mut cols = Vec::with_capacity(N + 1);
    for i in 0..=N {
        let (mut sy, mut syy, mut sx, mut sxy, mut sz, mut szy) = (0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        for r in &rows {
            let [x, y, z] = r.p[i];
            let y = y - view.yc;
            sy += y;
            syy += y * y;
            sx += x;
            sxy += x * y;
            sz += z;
            szy += z * y;
        }
        let d = q * syy - sy * sy;
        if d < 1e-9 {
            return None;
        }
        let xs = clamp((q * sxy - sy * sx) / d, -0.3, 0.3);
        let zs = clamp((q * szy - sy * sz) / d, -0.35, 0.35);
        cols.push(Column { xs, zs, x0: (sx - xs * sy) / q, z0: (sz - zs * sy) / q });
    }
    let mut top = Border::fit(&view, &cols, o, (l, r), &o.top, &o.hid[0], 0.0)?;
    let mut bot = Border::fit(&view, &cols, o, (l, r), &o.bot, &o.hid[1], 1.0)?;
    // A hand or finger over one border only ever shortens the paper there. Trust the clearer
    // border for direction and take the full extent of the other.
    const ENOUGH: f64 = 0.7;
    let k = |b: &Border| polyval(&b.c, 1.0) - polyval(&b.c, 0.0);
    // Both borders are square to the columns, which is all there is to go by when none is in the picture.
    let square = -width * cols.iter().map(|c| c.xs).sum::<f64>() / cols.len() as f64;
    if top.support == 0.0 && bot.support == 0.0 {
        top.follow(square, false);
        bot.follow(square, true);
    } else if bot.support < ENOUGH && top.support > bot.support {
        bot.follow(k(&top), true);
    } else if top.support < ENOUGH && bot.support > top.support {
        top.follow(k(&bot), false);
    }
    top.bend(false);
    bot.bend(true);
    // However askew the book lies, its pages have right angles.
    if [&top, &bot].iter().any(|b| (k(b) - square).abs() > 0.15 * width) {
        return None;
    }
    let h = polyval(&bot.c, 0.5) - polyval(&top.c, 0.5);
    if !(h >= 0.08) {
        return None;
    }
    let (mut tp, mut md, mut bt, mut near) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for i in 0..SHEET_COLS {
        let u = i as f64 / (SHEET_COLS - 1) as f64;
        let c = cols[(u * N as f64 + 0.5) as usize];
        let (a, b) = (polyval(&top.c, u), polyval(&bot.c, u));
        tp.push(view.project(c, a));
        md.push(view.project(c, (a + b) / 2.0));
        bt.push(view.project(c, b));
        near.push(c.z0);
    }
    let closest = near.iter().copied().fold(f64::INFINITY, f64::min);
    let mag = 1.0 / ((closest + percentile(&near, 0.5)) / 2.0); // keep native sampling density
    Some(Sheet { top: tp, mid: Some(md), bot: bt, w: width * mag, h: h * mag, side, shift: None, laser: true, lean: None, scale: Some(mag), hand: false, deep: Some(near), ends: [Vec::new(), Vec::new()], sure: [false; 4] })
}

/// Follows line k across the page: position in space for equal steps of paper.
fn unroll(rel: &Relief, k: usize, le: impl Fn(f64) -> f64, re: impl Fn(f64) -> f64, cy: f64, side: Side, o: &Outline) -> Option<Row> {
    let t = &rel.line[k];
    let w = rel.w as f64;
    let line = |x: f64| lerp(&t.y, x * w - 0.5) / w;
    let (mut x0, mut x1) = (le(line(0.3)), re(line(0.7)));
    for _ in 0..3 {
        (x0, x1) = (le(line(clamp(x0, 0.0, 1.0))), re(line(clamp(x1, 0.0, 1.0))));
    }
    if !(x1 - x0 >= 0.08) || x0 < 0.0 || x1 > 1.0 {
        return None;
    }
    let span = &t.ok[(x0 * w) as usize..(x1 * w) as usize];
    if span.iter().filter(|&&o| o).count() * 10 < span.len() * 6 {
        return None;
    }
    // A line that runs beside the page tells of the desk.
    let on = |x: usize| (o.top[x] as f64..=o.bot[x] as f64).contains(&(line((x as f64 + 0.5) / o.w as f64) * o.w as f64));
    let (from, to) = ((x0 * o.w as f64) as usize, (x1 * o.w as f64) as usize);
    if (from..to).filter(|&x| on(x)).count() * 10 < (to - from) * 8 {
        return None;
    }
    const M: usize = 1024;
    let mut p: Vec<[f64; 3]> = (0..=M)
        .map(|i| x0 + (x1 - x0) * i as f64 / M as f64)
        .map(|x| [x, line(x), lerp(&t.depth, x * w - 0.5)])
        .collect();
    // At the outer edge the line drops to the desk: continue the paper's own slope.
    const E: usize = M / 40;
    const G: usize = M / 12;
    let mut fix = |at: &dyn Fn(usize) -> usize| {
        for c in [1, 2] {
            let d = (p[at(E)][c] - p[at(E + G)][c]) / G as f64;
            for i in 0..E {
                p[at(i)][c] = p[at(E)][c] + d * (E - i) as f64;
            }
        }
    };
    if side != Side::Right {
        fix(&|i| i);
    }
    if side != Side::Left {
        fix(&|i| M - i);
    }
    let mut s = vec![0.0; M + 1];
    for i in 0..=M {
        let [x, y, z] = p[i];
        let (x, y) = unbend(x - CX, y - cy);
        p[i] = [x * z, y * z, z];
        if i > 0 {
            s[i] = s[i - 1] + hypot(p[i][0] - p[i - 1][0], F * (p[i][2] - p[i - 1][2]));
        }
    }
    let mut j = 0;
    let even = (0..=N).map(|i| {
        let a = s[M] * i as f64 / N as f64;
        while j < M - 1 && s[j + 1] < a {
            j += 1;
        }
        let t = clamp((a - s[j]) / (s[j + 1] - s[j]).max(1e-12), 0.0, 1.0);
        std::array::from_fn(|c| p[j][c] + (p[j + 1][c] - p[j][c]) * t)
    });
    Some(Row { p: even.collect(), length: s[M] })
}

/// The straight line that the most points are close to, by trying pairs of them.
fn common_line(t: &[f64], y: &[f64], tol: f64) -> Vec<f64> {
    let some: Vec<usize> = (0..t.len()).step_by((t.len() / 40).max(1)).collect();
    let mut best = (0, 0.0, 0.0);
    for (n, &a) in some.iter().enumerate() {
        for &b in some.iter().skip(n + 6) {
            let k = (y[b] - y[a]) / (t[b] - t[a]);
            let c = y[a] - k * t[a];
            let on = t.iter().zip(y).filter(|(t, y)| (c + k * **t - **y).abs() < tol).count();
            if on > best.0 {
                best = (on, c, k);
            }
        }
    }
    let on: Vec<(f64, f64)> = t.iter().zip(y).map(|(t, y)| (*t, *y)).filter(|(t, y)| (best.1 + best.2 * t - y).abs() < tol).collect();
    if on.len() < 8 {
        return vec![best.1, best.2];
    }
    let (t, y): (Vec<f64>, Vec<f64>) = on.into_iter().unzip();
    robust_poly(&t, &y, 1, FINE)
}

/// The gentle bend that most points agree on, tried through every three of some.
fn common_bend(t: &[f64], y: &[f64], tol: f64, most: f64) -> Option<Vec<f64>> {
    let some: Vec<usize> = (0..24).map(|i| i * (t.len() - 1) / 23).collect();
    let mut best = (0, vec![]);
    for (n, &a) in some.iter().enumerate() {
        for (m, &b) in some.iter().enumerate().skip(n + 4) {
            for &c in some.iter().skip(m + 4) {
                let (ab, bc) = ((y[b] - y[a]) / (t[b] - t[a]), (y[c] - y[b]) / (t[c] - t[b]));
                let q = (bc - ab) / (t[c] - t[a]);
                if q.abs() > 4.0 * most {
                    continue; // it strays q/4 from its chord
                }
                let p = [y[a] - ab * t[a] + q * t[a] * t[b], ab - q * (t[a] + t[b]), q];
                let on = t.iter().zip(y).filter(|(&t, &y)| (p[0] + t * (p[1] + t * p[2]) - y).abs() < tol).count();
                if on > best.0 {
                    best = (on, p.to_vec());
                }
            }
        }
    }
    let on = t.iter().zip(y).map(|(t, y)| (*t, *y)).filter(|(t, y)| (polyval(&best.1, *t) - y).abs() < tol);
    let (t, y): (Vec<f64>, Vec<f64>) = on.unzip();
    (t.len() > 20).then(|| robust_poly(&t, &y, 2, FINE))
}

/// The top or bottom of the paper, which is straight once unrolled.
struct Border {
    c: Vec<f64>, // y in space over the page width
    p: Vec<(f64, f64)>,
    support: f64, // fraction of the visible edge that agrees
    out: Vec<(f64, f64)>, // where the paper goes on beyond the picture
}

impl Border {
    fn fit(view: &View, cols: &[Column], o: &Outline, (l, r): (Edge, Edge), v: &[isize], hid: &[bool], off: f64) -> Option<Border> {
        let n = o.w as f64;
        let paper_y = |c: Column| {
            let (mut y, mut under, mut out, mut side) = (view.yc, false, false, false);
            for _ in 0..4 {
                let at = view.project(c, y).x;
                let x = (at * n) as isize;
                if x < 0 || x >= o.w as isize || o.top[x as usize] > o.bot[x as usize] {
                    return None;
                }
                y = unbend(at - CX, (v[x as usize] as f64 + off) / n - view.cy).1 * view.depth(c, y);
                under = hid[x as usize];
                let end = v[x as usize] as f64;
                side = at * n - l.at(end) < 0.004 * n || r.at(end) - at * n < 0.004 * n;
                out = v[x as usize] < 3 || v[x as usize] >= o.h as isize - 3;
            }
            // Where a page lies askew, what is highest beyond its corner is the side.
            (!side).then_some((y, under, out))
        };
        let seen: Vec<(f64, (f64, bool, bool))> = (N / 50..=N - N / 50).step_by(2).filter_map(|i| Some((i as f64 / N as f64, paper_y(cols[i])?))).collect();
        if seen.len() < 40 {
            return None;
        }
        // Where the paper runs out of the picture its border is not to be seen.
        let (out, mut seen): (Vec<_>, Vec<_>) = seen.into_iter().map(|(t, (y, under, out))| (t, y, under, out)).partition(|s| s.3);
        let place = |p: &[(f64, f64, bool, bool)]| p.iter().map(|s| (s.0, s.1)).collect::<Vec<_>>();
        if out.len() > seen.len() {
            if seen.len() < 40 {
                seen.clear();
            }
            return Some(Border { c: Vec::new(), p: place(&seen), out: place(&out), support: 0.0 });
        }
        let out = place(&out);
        // Nothing is known of the paper below a hand.
        let all = seen.len() as f64;
        if seen.iter().filter(|s| !s.2).count() >= 40 {
            seen.retain(|s| !s.2);
        }
        let (t, y): (Vec<f64>, Vec<f64>) = seen.into_iter().map(|s| (s.0, s.1)).unzip();
        let p = t.iter().copied().zip(y.iter().copied()).collect();
        let near = |c: &[f64], tol: f64| t.iter().zip(&y).filter(|(t, y)| (polyval(c, **t) - **y).abs() < tol).count() as f64;
        let mut c = robust_poly(&t, &y, 1, FINE);
        // With much else in view at one end, the line that most points agree on is better.
        let most = common_line(&t, &y, 0.003);
        if near(&most, 0.004) > near(&c, 0.004) + 0.1 * all {
            c = most;
        }
        // The edge of the paper is straight, so a well-supported gentle bend shows how far the
        // surface departs from the lines up there; follow it.
        let edge: Vec<f64> = v.iter().filter(|&&e| e >= 0 && e < o.h as isize).map(|&e| e as f64).collect();
        let level = percentile(&edge, 0.5);
        if level > 3.0 && level < o.h as f64 - 4.0 {
            let d = robust_poly(&t, &y, 3, FINE);
            let bend = (0..21).map(|i| i as f64 / 20.0).fold(0.0, |b: f64, u| b.max((polyval(&d, u) - polyval(&c, u)).abs()));
            let agree = near(&d, 0.0025);
            if agree > 0.75 * all && bend < 0.02 {
                return Some(Border { c: d, support: agree / all, out, p });
            }
        }
        if near(&c, 0.004) < 0.75 * all {
            if let Some(b) = common_bend(&t, &y, 0.003, 0.02).filter(|b| near(b, 0.004) > near(&c, 0.004) + 0.1 * all) {
                c = b;
            }
        }
        Some(Border { support: near(&c, 0.004) / all, out, c, p })
    }

    /// Takes the direction k, at the place most of this border is at, or else at its full extent.
    /// Where the paper goes on beyond the picture, the line may turn a little to have that inside
    /// and still follow what is seen.
    fn follow(&mut self, k: f64, bottom: bool) {
        const NEAR: f64 = 0.003;
        let fit = |k: f64| {
            let level = |p: &[(f64, f64)]| {
                let mut y: Vec<f64> = p.iter().map(|(t, y)| y - k * t).collect();
                y.sort_by(f64::total_cmp);
                y
            };
            let (seen, out) = (level(&self.p), level(&self.out));
            let below = |y: &[f64], v: f64| y.partition_point(|&o| o < v);
            let near = |v: f64| below(&seen, v + NEAR) - below(&seen, v - NEAR);
            let far = percentile(if seen.is_empty() { &out } else { &seen }, if bottom { 0.93 } else { 0.07 });
            let at = seen.iter().copied().max_by_key(|&v| near(v)).filter(|&v| near(v) * 5 > seen.len() * 2).unwrap_or(far);
            (near(at) + if bottom { below(&out, at + NEAR) } else { out.len() - below(&out, at - NEAR) }, at)
        };
        let turns = if self.out.is_empty() || self.p.is_empty() { 0 } else { 30 };
        let all = (self.p.len() + self.out.len()) as f64;
        let score = |d: i32| fit(k + d as f64 * 0.002).0 as f64 / all - 0.006 * d.abs() as f64;
        let d = (-turns..=turns).max_by(|&a, &b| score(a).total_cmp(&score(b))).unwrap_or(0);
        let k = k + d as f64 * 0.002;
        self.c = vec![fit(k).1, k];
    }

    /// Where part of the paper is beyond the picture, the border follows what is seen of it there,
    /// and is straight elsewhere, with all the paper that is seen inside.
    fn bend(&mut self, bottom: bool) {
        if self.out.is_empty() || self.p.is_empty() {
            return;
        }
        let line = |t: f64| polyval(&self.c, t);
        let outer = |a: f64, b: f64| if bottom { a.max(b) } else { a.min(b) };
        // What is far beyond the line is an arm.
        const FAR: f64 = 0.025;
        let seen = self.p.iter().filter(|(t, y)| (y - line(*t)).abs() < FAR).copied();
        let out = self.out.iter().map(|&(t, y)| (t, outer(y, line(t)))).filter(|(t, y)| (y - line(*t)).abs() < FAR);
        let (t, y): (Vec<f64>, Vec<f64>) = seen.chain(out).unzip();
        self.c = robust_poly(&t, &y, 3, FINE);
    }
}
