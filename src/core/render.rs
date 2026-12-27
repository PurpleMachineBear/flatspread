use super::img::*;
use super::layout::{bilerp, Pt, Sheet};
use crate::{buf::Buf, par, px};

/// Terms of a smooth surface over a page: across it, without the level ones, and down it.
const NU: usize = 7;
const NV: usize = 5;
/// Points of the grid that holds it.
pub const GX: usize = 33;
pub const GY: usize = 17;

impl Sheet {
    /// Resamples a page from the source in a single pass, so sharpness is lost only once.
    pub fn render(&self, src: &Img, w: usize, h: usize) -> Img {
        const STEP: usize = px::STEP;
        let (gw, gh) = (w.div_ceil(STEP) + 1, h.div_ceil(STEP) + 1);
        let sw = src.w as f64;
        let mut grid = vec![(0f32, 0f32); gw * gh];
        par::rows_mut(&mut grid, gw, |j0, out| {
            for (k, g) in out.iter_mut().enumerate() {
                let (i, j) = (k % gw, j0 + k / gw);
                let p = self.at(((i * STEP) as f64 + 0.5) / w as f64, ((j * STEP) as f64 + 0.5) / h as f64);
                *g = ((p.x * sw - 0.5) as f32, (p.y * sw - 0.5) as f32);
            }
        });
        let (gx, gy): (Vec<f32>, Vec<f32>) = grid.into_iter().unzip();
        let mut o = Img::scratch(w, h);
        par::rows_mut(&mut o.pix, w * 3, |y, out| px::render(&src.pix, src.w, src.h, out, w, y, &gx, &gy, gw));
        o
    }

    /// Adds a smooth vertical displacement; it is kept constant within `edge` of the border.
    fn bend(&mut self, c: &[f64], edge: f64) {
        let old = self.shift.take();
        let cell = |j: usize, i: usize| {
            let (u, v) = (i as f64 / (GX - 1) as f64, j as f64 / (GY - 1) as f64);
            let d = dot(&waves(clamp(u, 0.02, 0.98), clamp(v, edge, 1.0 - edge)), c);
            d + old.as_ref().map_or(0.0, |g| bilerp(g, u, v + d))
        };
        self.shift = Some((0..GY).map(|j| (0..GX).map(|i| cell(j, i)).collect()).collect());
    }

    /// Fits the text to straight, level lines. What the laser and the outline say is the starting
    /// point. Neighbouring pieces of the page then say how far the lines shift between them, from
    /// words to half a page wide and from single lines to many, all in one set of equations; no
    /// size of print needs its own setting. The scatter of the answers decides how far to believe
    /// them, and a page whose pieces contradict each other, a picture, stays as it was measured.
    /// Returns whether there was text to go by.
    pub fn align(&mut self, src: &Img) -> bool {
        const STRIPS: usize = 32;
        const H: usize = 1500;
        const HF: f64 = H as f64;
        let w = ((HF * self.w / self.h) as usize).max(200);
        let loose = if self.laser { 0.01 } else { 0.04 }; // share of the page height, broadest wave
        let prior: Vec<f64> = (0..NU * NV).map(|k| loose * HF / ((1 + k % NU) * (1 + k / NU)) as f64).collect();
        let mut read = false;
        for (reach, widths) in [(14, &[1usize, 2][..]), (8, &[1, 2, 4]), (5, &[1, 2, 4, 8])] {
            let prof = profiles(&ink_map(&self.render(src, w, H)), w, H, STRIPS);
            let mut pairs = Vec::new();
            for &n in widths {
                for i in (0..=STRIPS - 2 * n).step_by((n / 2).max(1)) {
                    for part in [3.5, 16.0, 34.0] {
                        let tall = (HF / part) as usize;
                        pairs.extend((H / 25..H - H / 25 - tall).step_by(tall / 2).map(|y| (i, n, y, tall)));
                    }
                }
            }
            // Neighbouring strips added up, once for all pieces of the same width.
            let sides: Vec<Vec<f64>> = par::map(widths.len() * STRIPS, |k| {
                let (n, i) = (widths[k / STRIPS], k % STRIPS);
                let mut sum = vec![0.0; if i + n <= STRIPS { H } else { 0 }];
                if !sum.is_empty() {
                    prof[i * H..(i + n) * H].chunks_exact(H).for_each(|p| sum.iter_mut().zip(p).for_each(|(s, p)| *s += p / n as f64));
                }
                sum
            });
            let found = par::map(pairs.len(), |k| {
                let (i, n, y, tall) = pairs[k];
                let of = widths.iter().position(|&w| w == n).unwrap() * STRIPS;
                match_profiles(&sides[of + i][y..][..tall], &sides[of + i + n][y - reach..][..tall + 2 * reach], reach)
            });
            let mut seen = Vec::new();
            for (&(i, n, y, tall), &(d, sure)) in pairs.iter().zip(&found).filter(|p| p.1 .1 > 0.0) {
                if self.laser && d.abs() > 1.0 + 0.1 * (n * w / STRIPS) as f64 {
                    continue; // steeper than measured paper can be off: the outline of a picture
                }
                let at = |i: usize| (i as f64 + n as f64 / 2.0) / STRIPS as f64;
                seen.push(((at(i), at(i + n), (y as f64 + tall as f64 / 2.0) / HF), d, sure));
            }
            if seen.len() < 150 {
                return read; // a few words say nothing about a page
            }
            let between = |a: f64, b: f64, v: f64| waves(b, v).iter().zip(waves(a, v)).map(|(b, a)| b - a).collect();
            let rows: Vec<Vec<f64>> = seen.iter().map(|&((a, b, v), ..)| between(a, b, v)).collect();
            // Where there is nothing to read, the paper stays as it was.
            let give = if self.laser { 4.0 } else { 12.0 };
            let still = |k: usize| -> Vec<f64> { between((k % 8) as f64 / 8.0, (k % 8 + 1) as f64 / 8.0, (k / 8) as f64 / 8.0) };
            let hold: Vec<Vec<f64>> = (0..72).map(|k| still(k).iter().map(|v| v / give).collect()).collect();
            let (off, sure): (Vec<f64>, Vec<f64>) = seen.iter().map(|s| (s.1, s.2 * 0.25)).unzip(); // the pieces overlap
            let Some((c, agree)) = weigh(&rows, &off, &sure, &prior, &hold) else { return read };
            if agree < 0.5 {
                return read;
            }
            self.bend(&c.iter().map(|c| c / HF).collect::<Vec<_>>(), 0.06);
            read = true;
        }
        read
    }

    /// Sets the sides of blocks of print upright: margins, frames, rules, pictures. How they lean
    /// in each part of the page gives a smooth sideways displacement, which leaves lines of text
    /// as level as they are. The stems of letters would be everywhere, but they are too short:
    /// the camera's compression turns them towards its own columns.
    pub fn plumb(&mut self, src: &Img) {
        const H: usize = 1500;
        const HF: f64 = H as f64;
        const STEP: usize = 12;
        let w = ((HF * self.w / self.h) as usize).max(200);
        let mask: Vec<bool> = ink_map(&self.render(src, w, H)).iter().map(|&v| v > 0.3).collect();
        // Frames, rules and pictures.
        let sides = par::map(2, |k| if k == 0 { upright(&morph(&mask, w, H, 12, true), w, H, usize::MAX) } else { upright(&mask, w, H, 7) });
        let sides: Vec<Vec<Pt>> = sides.into_iter().flatten().map(|s| s.iter().step_by(STEP).map(|&(x, y)| Pt { x: x as f64, y: y as f64 }).collect()).collect();
        let ends = ends(&mask, w, H);
        let prior: Vec<f64> = (0..LU * LV).map(|k| 0.03 * HF / ((1 + k % LU) * (1 + k / LU)) as f64).collect();
        // Where there is nothing to see, the page stays as it was, or leans a little like the rest.
        let hold: Vec<Vec<f64>> = (0..64)
            .map(|k| {
                let (u, v) = ((k % 8) as f64 / 7.0, (k / 8) as f64 / 8.0);
                let mut r: Vec<f64> = leans(u, v + 0.125).iter().zip(leans(u, v)).map(|(b, a)| (b - a) / 3.0).collect();
                r[0] *= 0.25;
                r
            })
            .collect();
        let lean = |c: &[f64], p: Pt| dot(&leans((p.x + 0.5) / w as f64, (p.y + 0.5) / HF), c);
        let mut c = vec![0.0; LU * LV];
        // Which ends of lines belong together shows better with every round.
        for near in [3.0, 2.0, 1.5] {
            let (mut rows, mut off, mut sure) = (Vec::new(), Vec::new(), Vec::new());
            let mut add = |some: &[Pt], trust: f64| {
                let n = some.len() as f64;
                let mean = some.iter().fold(0.0, |s, p| s + p.x) / n;
                let own: Vec<Vec<f64>> = some.iter().map(|p| leans((p.x + 0.5) / w as f64, (p.y + 0.5) / HF)).collect();
                let level: Vec<f64> = (0..LU * LV).map(|t| own.iter().fold(0.0, |s, r| s + r[t]) / n).collect();
                for (r, p) in own.iter().zip(some) {
                    rows.push(r.iter().zip(&level).map(|(r, m)| r - m).collect());
                    off.push(p.x - mean);
                    sure.push(trust);
                }
            };
            for side in &sides {
                add(side, 0.25);
            }
            for ends in &ends {
                let now: Vec<Pt> = ends.iter().map(|p| Pt { x: p.x - lean(&c, *p), y: p.y }).collect();
                for m in margins(&now, near, HF) {
                    add(&m.iter().map(|&i| ends[i]).collect::<Vec<_>>(), 1.0);
                }
            }
            if rows.len() < 8 {
                break;
            }
            // A page that moved after the lasers had seen it leans more than others ever do.
            let solve = |give: f64| {
                let prior: Vec<f64> = prior.iter().map(|p| p * give).collect();
                let hold: Vec<Vec<f64>> = hold.iter().map(|r| r.iter().map(|v| v / give).collect()).collect();
                weigh(&rows, &off, &sure, &prior, &hold)
            };
            let strict = solve(1.0).filter(|r| r.1 >= 0.5);
            let Some((new, _)) = strict.or_else(|| if rows.len() < 60 { None } else { solve(6.0).filter(|r| r.1 >= 0.7) }) else { break };
            c = new;
        }
        if c.iter().all(|&c| c == 0.0) {
            return;
        }
        const G: usize = 17;
        let cell = |k: usize| dot(&leans((k % G) as f64 / (G - 1) as f64, (k / G) as f64 / (G - 1) as f64), &c) / w as f64;
        self.lean = Some((0..G).map(|j| (0..G).map(|i| cell(j * G + i)).collect()).collect());
    }
}

/// Where the lines of print begin, and where they end. The lines have to be level.
fn ends(mask: &[bool], w: usize, h: usize) -> [Vec<Pt>; 2] {
    struct Bit {
        x0: usize,
        x1: usize,
        y0: usize,
        y1: usize,
    }
    let mut bits: Vec<Bit> = components(mask, w, h)
        .iter()
        .map(|c| {
            let b = Bit { x0: w, x1: 0, y0: h, y1: 0 };
            c.iter().fold(b, |b, p| Bit { x0: b.x0.min(p % w), x1: b.x1.max(p % w + 1), y0: b.y0.min(p / w), y1: b.y1.max(p / w + 1) })
        })
        .filter(|b| (2..h / 22).contains(&(b.y1 - b.y0)) && b.x1 - b.x0 < w / 6)
        .collect();
    bits.sort_by_key(|b| b.x0);
    // Every letter joins the line whose last letter it stands beside.
    struct Line {
        x0: f64,
        x1: usize,
        y0: usize,
        y1: usize,
        n: usize,
        high: usize,
    }
    let (mut open, mut done): (Vec<Line>, Vec<Line>) = (Vec::new(), Vec::new());
    for b in &bits {
        let high = b.y1 - b.y0;
        let mut i = 0;
        while i < open.len() {
            if b.x0 > open[i].x1 + 2 * open[i].high.max(8) {
                done.push(open.swap_remove(i));
            } else {
                i += 1;
            }
        }
        let shared = |l: &Line| b.y1.min(l.y1).saturating_sub(b.y0.max(l.y0));
        match open.iter_mut().max_by_key(|l| shared(l)).filter(|l| 2 * shared(l) >= high.min(l.y1 - l.y0)) {
            Some(l) => {
                l.x1 = l.x1.max(b.x1);
                l.n += 1;
                if high >= l.high {
                    (l.y0, l.y1, l.high) = (b.y0, b.y1, high);
                }
            }
            None if high > 3 => open.push(Line { x0: b.x0 as f64, x1: b.x1, y0: b.y0, y1: b.y1, n: 1, high }),
            None => {} // a hyphen ends a line, but begins none
        }
    }
    done.append(&mut open);
    done.retain(|l| l.n > 2 && l.high > 6);
    let at = |x: fn(&Line) -> f64| done.iter().map(|l| Pt { x: x(l), y: (l.y0 + l.y1) as f64 / 2.0 }).collect();
    [at(|l| l.x0), at(|l| l.x1 as f64 - 1.0)]
}

/// Groups of points that stand on one nearly upright, at most gently curved line each, as the
/// ends of lines do at a margin, however much lies between them. Ends that merely happen to
/// fall into place are fewer than those around them that do not.
fn margins(p: &[Pt], near: f64, h: f64) -> Vec<Vec<usize>> {
    let mut free: Vec<usize> = (0..p.len()).collect();
    let mut found = Vec::new();
    loop {
        // Two points and how far the line between them bulges.
        let mut best = (0.0, 0, 0, 0.0);
        let miss = |q: usize, i: usize, j: usize, bulge: f64| {
            let t = (p[q].y - p[i].y) / (p[j].y - p[i].y);
            (p[q].x - p[i].x - t * (p[j].x - p[i].x) - bulge * 4.0 * t * (1.0 - t)).abs()
        };
        for (k, &i) in free.iter().enumerate() {
            for &j in &free[k + 1..] {
                let (dx, dy) = (p[j].x - p[i].x, p[j].y - p[i].y);
                if dy.abs() < h / 8.0 || dx.abs() > 0.06 * dy.abs() {
                    continue;
                }
                let most = 0.02 * dy * dy / h;
                let steps = (most / near) as i32;
                for b in -steps..=steps {
                    let bulge = b as f64 * near;
                    let n: f64 = free.iter().map(|&q| (1.0 - (miss(q, i, j, bulge) / near).powi(2)).max(0.0)).sum();
                    let n = n - 0.5 * b.abs() as f64;
                    // A lone point far from the others would bend anything.
                    let held = || {
                        let with = |k: usize| free.iter().filter(|&&q| (p[q].y - p[k].y).abs() < dy.abs() / 4.0 && miss(q, i, j, bulge) <= near).count();
                        with(i) > 2 && with(j) > 2
                    };
                    if n > best.0 && (b == 0 || held()) {
                        best = (n, i, j, bulge);
                    }
                }
            }
        }
        let (_, i, j, bulge) = best;
        let on: Vec<usize> = free.iter().copied().filter(|&q| i != j && miss(q, i, j, bulge) <= near).collect();
        let (lo, hi) = on.iter().fold((h, 0f64), |(a, b), &i| (a.min(p[i].y), b.max(p[i].y)));
        if on.len() < 5 || hi - lo < h / 8.0 {
            return found;
        }
        let around = (0..p.len()).filter(|&q| miss(q, i, j, bulge) < h / 30.0 && (lo..=hi).contains(&p[q].y)).count();
        free.retain(|i| !on.contains(i));
        if on.len() * 5 >= around * 2 {
            found.push(on);
        }
    }
}

/// Terms of a sideways displacement over the page; those which do not change down the page,
/// a stretch, cannot be seen.
const LU: usize = 4;
const LV: usize = 3;
fn leans(u: f64, v: f64) -> Vec<f64> {
    (0..LU * LV).map(|k| legendre(k % LU, 2.0 * u - 1.0) * legendre(1 + k / LU, 2.0 * v - 1.0)).collect()
}

/// The straight, nearly upright sides of dark areas, or, for a finite width, the thin lines
/// among them: their points. A side goes on below an indented line or a blank one, a line below
/// one that crosses it.
fn upright(m: &[bool], w: usize, h: usize, thin: usize) -> Vec<Vec<(usize, usize)>> {
    let line = thin < w;
    // How far one may move in a row, be hidden, how long and how complete it has to be.
    let (step, gap, long, whole) = if line { (1, 5, h * 3 / 40, 0.85) } else { (3, h / 15, h / 10, 0.5) };
    let mut done = Vec::new();
    for right in [false, true] {
        if line && !right {
            continue; // one side is enough
        }
        let mut live: Vec<Vec<(usize, usize)>> = Vec::new();
        for y in 0..=h {
            let mut here: Vec<usize> = Vec::new();
            if y < h {
                let row = &m[y * w..][..w];
                let mut from = 0;
                for x in w / 25..w - w / 25 {
                    if row[x] != row[x - 1] {
                        if row[x] != right && (row[x] || x - from <= thin) {
                            here.push(x);
                        }
                        from = x;
                    }
                }
            }
            live.retain_mut(|c| {
                let (x, last) = c[c.len() - 1];
                let reach = step + (y - last) / 20;
                if let Some(k) = (0..here.len()).min_by_key(|&k| here[k].abs_diff(x)).filter(|&k| here[k].abs_diff(x) <= reach) {
                    c.push((here.swap_remove(k), y));
                    return true;
                }
                let on = y < h && y - last <= gap;
                if !on && last - c[0].1 >= long && c.len() as f64 > whole * (last - c[0].1) as f64 {
                    done.push(std::mem::take(c));
                }
                on
            });
            live.extend(here.into_iter().map(|x| vec![(x, y)]));
        }
    }
    let long = h as f64 / 400.0;
    done.retain(|c| {
        let (x, t): (Vec<f64>, Vec<f64>) = c.iter().map(|&(x, y)| (x as f64, y as f64 / 100.0)).unzip();
        let f = robust_poly(&t, &x, if t[t.len() - 1] - t[0] > long { 2 } else { 1 }, 0.7);
        let miss: Vec<f64> = t.iter().zip(&x).map(|(&t, x)| (x - polyval(&f, t)).abs()).collect();
        (x[x.len() - 1] - x[0]).abs() < 12.0 * (t[t.len() - 1] - t[0]) && percentile(&miss, 0.5) < 1.2 && percentile(&miss, 0.8) < 3.0
    });
    done
}

/// The amount of ink in every row of `n` vertical strips.
fn profiles(ink: &[f64], w: usize, h: usize, n: usize) -> Vec<f64> {
    let sw = w / n;
    let mut prof = vec![0f64; n * h];
    par::rows_mut(&mut prof, h, |i0, out| {
        for (k, p) in out.chunks_exact_mut(h).enumerate() {
            let x = (i0 + k) * sw;
            for (y, p) in p.iter_mut().enumerate() {
                *p = ink[y * w + x..y * w + x + sw].iter().fold(0.0, |s, v| s + v);
            }
        }
    });
    prof
}

fn legendre(n: usize, x: f64) -> f64 {
    let (mut a, mut b) = (1.0, x);
    for k in 1..=n {
        (a, b) = (b, ((2 * k + 1) as f64 * x * b - k as f64 * a) / (k + 1) as f64);
    }
    a
}

/// Products of Legendre polynomials over the page, leaving out those that are level across it.
fn waves(u: f64, v: f64) -> Vec<f64> {
    (0..NU * NV).map(|k| legendre(1 + k % NU, 2.0 * u - 1.0) * legendre(k / NU, 2.0 * v - 1.0)).collect()
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).fold(0.0, |s, (a, b)| s + a * b)
}

/// The vertical offset of b relative to a and a confidence 0..1. b has `reach` rows more than a
/// at both ends.
fn match_profiles(a: &[f64], b: &[f64], reach: usize) -> (f64, f64) {
    const MOST: usize = 32;
    let (wide, n) = (2 * reach + 1, a.len() as f64);
    let (sa, aa) = a.iter().fold((0.0, 0.0), |(s, q), p| (s + p, q + p * p));
    // Row by row for all offsets at once; within each the sums still grow from top to bottom.
    let (mut sb, mut bb, mut ab) = ([0f64; MOST], [0f64; MOST], [0f64; MOST]);
    for (p, q) in a.iter().zip(b.windows(wide)) {
        for (((q, sb), bb), ab) in q.iter().zip(&mut sb).zip(&mut bb).zip(&mut ab) {
            *sb += q;
            *bb += q * q;
            *ab += p * q;
        }
    }
    let mut sc = vec![0.0; wide];
    let mut best = 0;
    for i in 0..wide {
        let (sb, bb, ab) = (sb[i], bb[i], ab[i]);
        let (va, vb) = (aa - sa * sa / n, bb - sb * sb / n);
        if va / n < 4.0 || vb / n < 4.0 {
            return (0.0, 0.0); // not enough ink in this window
        }
        sc[i] = (ab - sa * sb / n) / (va * vb).sqrt() - 0.004 * i.abs_diff(reach) as f64;
        if sc[i] > sc[best] {
            best = i;
        }
    }
    if best == 0 || best == sc.len() - 1 || sc[best] < 0.45 {
        return (0.0, 0.0);
    }
    let (l, c, r) = (sc[best - 1], sc[best], sc[best + 1]);
    let d = l - 2.0 * c + r;
    let off = best as f64 - reach as f64 + if d < 0.0 { 0.5 * (l - r) / d } else { 0.0 };
    (off, clamp((c - 0.45) / 0.35, 0.0, 1.0))
}

/// Local background minus luminance, clipped, so shading does not matter.
pub fn ink_map(m: &Img) -> Buf<f64> {
    let mut g = Buf::<u8>::new(m.w * m.h);
    par::rows_mut(&mut g, m.w, |y, out| {
        for (o, p) in out.iter_mut().zip(m.pix[y * m.w * 3..].chunks_exact(3)) {
            *o = luma(p) as u8;
        }
    });
    let mut o = box_mean(&g, m.w, m.h, 12);
    par::rows_mut(&mut o, m.w, |y, out| {
        for (o, &g) in out.iter_mut().zip(&g[y * m.w..]) {
            *o = (*o - g as f64 - 12.0).max(0.0).min(60.0) / 60.0;
        }
    });
    o
}

/// The mean of the square around every pixel.
pub fn box_mean(g: &[u8], w: usize, h: usize, r: usize) -> Buf<f64> {
    let mut o = Buf::<f64>::new(w * h);
    par::rows_mut(&mut o, w, |a, out| {
        // Sums of the columns over the rows in reach, and then of those from the left.
        let mut col = vec![0u32; w];
        let mut sum = vec![0u32; w + 1];
        let line = |y: usize| &g[y * w..][..w];
        for y in a.saturating_sub(r)..(a + r).min(h) {
            col.iter_mut().zip(line(y)).for_each(|(c, &v)| *c += v as u32);
        }
        for (i, row) in out.chunks_exact_mut(w).enumerate() {
            let y = a + i;
            let (y0, y1) = (y.saturating_sub(r), h.min(y + r + 1));
            if y + r < h {
                col.iter_mut().zip(line(y + r)).for_each(|(c, &v)| *c += v as u32);
            }
            if y > r && i > 0 {
                col.iter_mut().zip(line(y - r - 1)).for_each(|(c, &v)| *c -= v as u32);
            }
            let mut t = 0;
            sum[1..].iter_mut().zip(&col).for_each(|(s, c)| {
                t += c;
                *s = t;
            });
            let mut one = |x: usize| {
                let (x0, x1) = (x.saturating_sub(r), w.min(x + r + 1));
                row[x] = (sum[x1] - sum[x0]) as f64 / ((y1 - y0) * (x1 - x0)) as f64;
            };
            // Away from the sides all boxes are of one size, and many can be done at once.
            let (a, b) = if w > 2 * r { (r, w - r) } else { (w, w) };
            (0..a).chain(b..w).for_each(&mut one);
            let area = ((y1 - y0) * (2 * r + 1)) as f64;
            let ends = sum[..b - a].iter().zip(&sum[(2 * r + 1).min(w)..]);
            row[a..b].iter_mut().zip(ends).for_each(|(o, (s, e))| *o = (e - s) as f64 / area);
        }
    });
    o
}
