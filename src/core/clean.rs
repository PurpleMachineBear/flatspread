use super::img::*;
use super::layout::Side;
use super::pipeline::ColorMode;
use super::render::{box_mean, ink_map};
use crate::{buf::Buf, par, px};

/// Divides out the lighting so colours can be judged against white paper.
pub fn even(m: &Img, f: &Field) -> Img {
    let mut o = Img::scratch(m.w, m.h);
    let place = |x: usize, n: usize, cells: usize| {
        let g = clamp((x as f64 + 0.5) / n as f64 * cells as f64 - 0.5, 0.0, (cells - 1) as f64);
        (g as usize, (g as usize + 1).min(cells - 1), g - (g as usize) as f64)
    };
    par::rows_mut(&mut o.pix, m.w * 3, |y0, out| {
        for (k, d) in out.chunks_exact_mut(3).enumerate() {
            let (x, y) = (k % m.w, y0 + k / m.w);
            let (i, i2, kx) = place(x, m.w, f.w);
            let (j, j2, ky) = place(y, m.h, f.h);
            let p = m.at(x, y);
            for c in 0..3 {
                let q = &f.v[c];
                let bg = (q[j * f.w + i] * (1.0 - kx) + q[j * f.w + i2] * kx) * (1.0 - ky) + (q[j2 * f.w + i] * (1.0 - kx) + q[j2 * f.w + i2] * kx) * ky;
                d[c] = (p[c] as f64 * 230.0 / bg).min(255.0) as u8;
            }
        }
    });
    o
}

/// Marks skin and the yellow finger cots supplied with the scanner, on an evenly lit page where
/// paper is neutral (about 230).
fn touch_mask(m: &Img) -> (Vec<bool>, Vec<bool>) {
    let mark = |test: fn(f64, f64, f64) -> bool| {
        let mut o = vec![false; m.w * m.h];
        par::rows_mut(&mut o, m.w, |y, out| {
            for (o, p) in out.iter_mut().zip(m.pix[y * m.w * 3..].chunks_exact(3)) {
                let (y, cb, cr) = ycc(p);
                *o = test(y, cb, cr);
            }
        });
        morph(&morph(&o, m.w, m.h, 1, false), m.w, m.h, 3, true)
    };
    (
        // Skin is clearly redder AND darker than paper; a warm shadow is only one of these.
        mark(|y, cb, cr| y > 45.0 && y < 200.0 && cr > 15.0 && cr < 70.0 && cb < -7.0 && cr > -0.35 * cb),
        mark(|y, cb, cr| y > 90.0 && cb < -48.0 && cr.abs() < 38.0),
    )
}

/// Finds fingers that enter the page from its border, on an evenly lit small page, where the
/// photo shows a `hand` that comes from beside it. Returns their mask and whether text appears
/// to run underneath.
pub fn finger_mask(m: &Img, side: Side, hand: &[bool]) -> Option<(Vec<bool>, bool)> {
    let (w, h) = (m.w, m.h);
    if !hand.contains(&true) {
        return None;
    }
    let (skin, cot) = touch_mask(m);
    let mut mask = vec![false; w * h];
    let mut found = false;
    let bd = (w / 50).max(3);
    let from_beside = |c: &[usize]| {
        let at = |&&p: &&usize| {
            let (x, y) = (p % w, p / w);
            // The gutter side never holds a finger; warm shading there is not skin.
            x < bd && side != Side::Right || x >= w - bd && side != Side::Left || y < bd || y >= h - bd
        };
        c.iter().filter(at).count() >= 4
    };
    let near = dilate(hand, w, h, w / 60, true);
    for c in components(&skin, w, h) {
        if c.len() < w * h / 8000 || c.len() > w * h / 5 || c.iter().filter(|&&p| near[p]).count() * 2 < c.len() || !from_beside(&c) {
            continue;
        }
        c.iter().for_each(|&p| mask[p] = true);
        found = true;
    }
    // A shiny nail, or a tip on dark print, is only told in the photo. A finger is no thin line.
    let thick = morph(hand, w, h, (w / 120).max(2), false);
    for c in components(&thick, w, h) {
        if (w * h / 4000..w * h / 5).contains(&c.len()) && from_beside(&c) {
            c.iter().for_each(|&p| mask[p] = true);
            found = true;
        }
    }
    // Finger cots: yellow with dark grip dots. The dots tell them apart from yellow artwork.
    for c in components(&dilate(&cot, w, h, w / 18 / 2, true), w, h) {
        found |= c.iter().any(|&p| near[p]) && add_cot(m, &cot, &c, bd, &mut mask);
    }
    if !found {
        return None;
    }
    // Its underside is as dark as print. But it lies along the finger all the way from beside the
    // page, has light paper around it, and what light it gets comes through skin.
    let touch = dilate(&mask, w, h, 4, true);
    let reach = dilate(&mask, w, h, w / 10, true);
    let far = dilate(&mask, w, h, w / 10 - 2, true);
    let mut dark = reach;
    dark.iter_mut().zip(&mask).zip(m.pix.chunks_exact(3)).for_each(|((d, &m), p)| *d = *d && !m && luma(p) < 100.0);
    for c in components(&dark, w, h) {
        let beyond = c.iter().filter(|&&p| !far[p] && (bd..w - bd).contains(&(p % w))).count();
        let sum = |k: usize| c.iter().map(|&p| m.pix[p * 3 + k] as usize).sum::<usize>();
        if c.iter().filter(|&&p| touch[p]).count() > w / 50 && beyond < w / 100 && from_beside(&c) && sum(0) * 4 > sum(2) * 5 + 8 * c.len() {
            c.iter().for_each(|&p| mask[p] = true);
        }
    }
    let ink = ink_map(m);
    let mut covered = hides_text(&ink, &mask, w, h);
    // Clear the soft shadow around the finger too, but leave any lettering there alone.
    let core = dilate(&mask, w, h, 3, true);
    // Close gaps in it: its shaded underside is too dark to count as skin.
    let r = w / 60;
    let shut = dilate(&dilate(&core, w, h, r, true), w, h, r, false);
    let core: Vec<bool> = core.iter().zip(&shut).map(|(&a, &b)| a || b).collect();
    let ring = dilate(&mask, w, h, (w / 70).max(4), true);
    let hidden: Vec<bool> = (0..w * h).map(|i| ink[i] > 0.3 && core[i] && !mask[i]).collect();
    let mut letters: Vec<bool> = (0..w * h).map(|i| ink[i] > 0.3 && !core[i]).collect();
    // The shade around a finger may stand out like print. Beside a finger away from the text
    // it can be nothing else; elsewhere it is grey and never as black as print.
    let close = dilate(&core, w, h, 4, true);
    let clear: Vec<bool> = letters.iter().zip(&close).map(|(&l, &c)| l && !c).collect();
    // A letter at its tip stands in a line with others. The page then says so: more may be below.
    let in_line = |c: &[usize]| {
        let (mut x0, mut x1, mut y0, mut y1) = (w, 0, h, 0);
        for &p in c {
            (x0, x1, y0, y1) = (x0.min(p % w), x1.max(p % w), y0.min(p / w), y1.max(p / w));
        }
        let (a, b) = (x0.saturating_sub(w / 60), (x1 + w / 60).min(w - 1));
        c.len() > 2 && y1 - y0 < w / 28 && x1 - x0 < w / 28 && (y0..=y1).map(|y| clear[y * w + a..=y * w + b].iter().filter(|&&l| l).count()).sum::<usize>() > 3
    };
    // One so close to it that it goes with it is told of, too.
    covered |= components(&hidden, w, h).iter().any(|c| in_line(c));
    for c in components(&letters, w, h) {
        let dark = c.iter().map(|&p| luma(&m.pix[p * 3..])).fold(255.0, f64::min);
        let hue: usize = c.iter().map(|&p| m.pix[p * 3].abs_diff(m.pix[p * 3 + 2]) as usize).sum();
        let clings = c.iter().filter(|&&p| close[p]).count() * 10 >= c.len() * 7;
        if clings && in_line(&c) {
            covered = true;
        } else if clings && (!covered || dark > 45.0) || dark > 90.0 && hue < 40 * c.len() {
            c.iter().for_each(|&p| letters[p] = false);
        }
    }
    let letters = dilate(&letters, w, h, 2, true);
    for i in 0..w * h {
        mask[i] = core[i] || ring[i] && !letters[i];
    }
    // The dark outline between a finger and the paper leaves long streaks hugging the finger.
    let hug = dilate(&core, w, h, (w / 28).max(6), true);
    let mut ls: Vec<f64> = m.pix.chunks_exact(3).step_by(11).map(luma).collect();
    let shade = 0.955 * percentile_mut(&mut ls, 0.6);
    let mut dark = vec![false; w * h];
    par::rows_mut(&mut dark, w, |y, out| out.iter_mut().zip(y * w..).for_each(|(o, i)| *o = !core[i] && !letters[i] && luma(&m.pix[i * 3..]) < shade));
    // Rules cut shade to pieces, but it is one.
    let soft: Vec<bool> = (0..w * h).map(|p| dark[p] && luma(&m.pix[p * 3..]) > 0.6 * shade).collect();
    let mut whole = morph(&soft, w, h, 4, true);
    whole.iter_mut().zip(&soft).zip(&letters).for_each(|((o, s), l)| *o = *s || *o && *l);
    let whole = components(&whole, w, h).into_iter().map(|c| c.into_iter().filter(|&p| soft[p]).collect());
    for c in components(&dark, w, h).into_iter().chain(whole) {
        let (mut x0, mut x1, mut y0, mut y1, mut inside, mut touch, mut sum, mut hue) = (w, 0, h, 0, 0, false, 0.0, 0.0);
        for &p in &c {
            (x0, x1, y0, y1) = (x0.min(p % w), x1.max(p % w), y0.min(p / w), y1.max(p / w));
            inside += hug[p] as usize;
            touch |= ring[p];
            let q = &m.pix[p * 3..][..3];
            sum += luma(q);
            hue += q[0].abs_diff(q[2]) as f64;
        }
        // Its cast shadow reaches further, but is soft, almost grey and stays in the margin.
        let n = c.len() as f64;
        let cast = sum > 0.6 * shade * n && hue < 60.0 * n && (x1 < w / 4 || x0 > w - w / 4) && c.len() < w * h / 12;
        if touch && (y1 - y0 > w / 18 && inside * 10 > c.len() * 8 || cast) {
            for &p in &c {
                for d in [0, -1, 1, -(w as isize), w as isize] {
                    let q = p as isize + d;
                    if q >= 0 && q < (w * h) as isize && !letters[q as usize] {
                        mask[q as usize] = true;
                    }
                }
            }
        }
    }
    // The same on a tint or a picture, where all is as dark as shade is on paper.
    for c in components(&core, w, h) {
        let mut own = vec![false; w * h];
        c.iter().for_each(|&p| own[p] = true);
        let (close, far) = (dilate(&own, w, h, w / 20, true), dilate(&own, w, h, w / 12, true));
        let mut hist = [0usize; 256];
        (0..w * h).filter(|&p| far[p] && !close[p] && !letters[p]).for_each(|p| hist[luma(&m.pix[p * 3..]) as usize] += 1);
        let near = |v: usize| hist[v - v / 12..(v + v / 12 + 1).min(256)].iter().sum::<usize>();
        let ground = (0..=255).max_by_key(|&v| near(v)).unwrap_or(255);
        if ground > 215 || near(ground) * 5 < hist.iter().sum::<usize>() * 2 {
            continue;
        }
        let ground = ground as f64;
        let shade: Vec<bool> = (0..w * h).map(|p| close[p] && !letters[p] && luma(&m.pix[p * 3..]) < 0.93 * ground).collect();
        for c in components(&dilate(&shade, w, h, 1, true), w, h) {
            if c.len() > 20 && c.iter().any(|&p| mask[p]) {
                c.iter().filter(|&&p| !letters[p]).for_each(|&p| mask[p] = true);
            }
        }
    }
    Some((mask, covered))
}

/// Adds one patch of yellow to the mask if it is a finger cot reaching in from the border.
fn add_cot(m: &Img, cot: &[bool], c: &[usize], bd: usize, mask: &mut [bool]) -> bool {
    let (w, h, r) = (m.w, m.h, m.w / 18);
    let mut span: Vec<Option<(usize, usize)>> = vec![None; h]; // first and last yellow pixel per row
    let (mut yellow, mut touch_l, mut touch_r) = (0, false, false);
    for &p in c.iter().filter(|&&p| cot[p]) {
        yellow += 1;
        let (x, y) = (p % w, p / w);
        let (a, b) = span[y].unwrap_or((x, x));
        span[y] = Some((a.min(x), b.max(x)));
        touch_l |= x < bd * 2;
        touch_r |= x >= w - bd * 2;
    }
    if yellow < w * h / 2500 {
        return false;
    }
    // With only its tip on the page, the black band with grip dots reaches the border instead.
    let mut banded = false;
    if !(touch_l || touch_r) {
        let (mut n, mut black) = ([0; 2], [0; 2]);
        for (y, s) in span.iter().enumerate() {
            let Some((a, b)) = *s else { continue };
            for (k, x) in (0..a).map(|x| (0, x)).chain((b + 1..w).map(|x| (1, x))) {
                n[k] += 1;
                black[k] += (luma(&m.pix[(y * w + x) * 3..]) < 70.0) as usize;
            }
        }
        let rows = span.iter().flatten().count();
        let band = |k: usize| n[k] < rows * w / 8 && black[k] * 5 > n[k];
        (touch_l, touch_r) = (band(0), band(1));
        banded = true;
    }
    if !(touch_l || touch_r) {
        return false;
    }
    // Rows between yellow rows belong to the cot too (the pale band and dots).
    let (Some(y0), Some(y1)) = (span.iter().position(|s| s.is_some()), span.iter().rposition(|s| s.is_some())) else { return false };
    let mut reach = vec![0; h]; // how far the cot extends in from the border
    for y in y0..=y1 {
        for s in span[y0.max(y.saturating_sub(r / 2))..=y1.min(y + r / 2)].iter().flatten() {
            reach[y] = reach[y].max(if touch_l { s.1 + 1 } else { w - s.0 });
        }
    }
    // Keep only the bulge: a yellow cover strip beside the page may join the cot.
    let mut peak = y0;
    for y in y0..=y1 {
        if reach[y] > reach[peak] {
            peak = y;
        }
    }
    let (mut a, mut b) = (peak, peak);
    while a > y0 && reach[a - 1] * 5 > reach[peak] * 2 {
        a -= 1;
    }
    while b < y1 && reach[b + 1] * 5 > reach[peak] * 2 {
        b += 1;
    }
    let area = |y: usize| {
        let x = if touch_l { 0 } else { w - reach[y] };
        y * w + x..y * w + x + reach[y]
    };
    let (mut n, mut dots) = (0, 0);
    for p in (a..=b).flat_map(area) {
        n += 1;
        dots += (luma(&m.pix[p * 3..]) < 90.0) as usize;
    }
    let deep = reach[peak];
    if dots * if banded { 10 } else { 50 } < n || deep < w / 50 || deep > w / 3 || b - a > h / 3 {
        return false;
    }
    (a..=b).flat_map(area).for_each(|p| mask[p] = true);
    true
}

/// Reports whether a finger reaches inside the block of text at its own height. A finger in a
/// blank area with no lettering beside it or just above or below is harmless.
fn hides_text(ink: &[f64], finger: &[bool], w: usize, h: usize) -> bool {
    let near = dilate(finger, w, h, (w / 50).max(5), true);
    let mut guard = near.clone();
    let bd = (w / 50).max(3);
    // Dark areas running off the page are the mat showing past its edge, not print.
    let solid: Vec<bool> = ink[..w * h].iter().map(|&v| v > 0.25).collect();
    for c in components(&solid, w, h) {
        let rim = c.iter().filter(|&&p| p % w < 2 || p / w < 2 || p % w >= w - 2 || p / w >= h - 2).count();
        if rim >= w / 40 {
            c.iter().for_each(|&p| guard[p] = true);
        }
    }
    // Lettering, and the first and last of it on every row with enough of it.
    let mut print = vec![false; w * h];
    let mut text: Vec<Option<(usize, usize)>> = vec![None; h];
    for y in bd..h.saturating_sub(bd) {
        let (mut a, mut b, mut n) = (w, 0, 0);
        for x in bd..w - bd {
            let i = y * w + x;
            if ink[i] > 0.4 && !guard[i] {
                print[i] = true;
                (a, b, n) = (a.min(x), b.max(x), n + 1);
            }
        }
        if n >= 4 {
            text[y] = Some((a, b));
        }
    }
    let (Some(y0), Some(y1)) = (text.iter().position(|t| t.is_some()), text.iter().rposition(|t| t.is_some())) else { return false };
    // Lettering close by: beside the finger, or on the neighbouring line above or below.
    let mut beside = vec![false; h];
    for y in 0..h {
        let row = &near[y * w..(y + 1) * w];
        let (Some(a), Some(b)) = (row.iter().position(|&v| v), row.iter().rposition(|&v| v)) else { continue };
        let n = print[y * w + a.saturating_sub(w / 16)..y * w + w.min(b + w / 16)].iter().filter(|&&v| v).count();
        if n >= 2 {
            beside[y.saturating_sub(h / 60)..=(y + h / 60).min(h - 1)].fill(true);
        }
    }
    let (mut inside, reach) = (0, h / 6);
    for y in y0.saturating_sub(h / 40)..=(y1 + h / 40).min(h - 1) {
        if !beside[y] || !finger[y * w..(y + 1) * w].contains(&true) {
            continue;
        }
        let (mut l, mut r): (Vec<f64>, Vec<f64>) = text[y.saturating_sub(reach)..=(y + reach).min(h - 1)].iter().flatten().map(|&(a, b)| (a as f64, b as f64)).unzip();
        if l.len() < h / 90 {
            continue; // no text near this height
        }
        let (a, b) = (percentile_mut(&mut l, 0.12) as usize + w / 150, percentile_mut(&mut r, 0.88) as usize);
        inside += (a..b.saturating_sub(w / 150)).filter(|x| finger[y * w + x]).count();
    }
    inside > w * h / 25000
}

/// A coarse per-channel paper colour estimate.
pub struct Field {
    pub w: usize,
    pub h: usize,
    pub v: [Buf<f64>; 3],
    pub art: Option<Buf<f64>>, // how much of each square is a picture, whose tones are to be kept
    pub tint: Vec<u8>, // which of the tints is printed below each square, 0 for none
    pub tints: Vec<[f64; 3]>, // compared with paper
    pub bare: Vec<[f64; 3]>, // what each square would look like without print, compared with paper
}

impl Field {
    /// What a square, of w x h over the page, looks like without print. There is no telling in a
    /// picture.
    fn ground(&self, k: usize, w: usize, h: usize) -> Option<[u8; 3]> {
        let k = (k / w * self.h / h) * self.w + k % w * self.w / w;
        let tint = self.tint[k];
        let c = if tint > 0 { self.tints[tint as usize - 1] } else { self.bare[k] };
        let tint = if c.iter().all(|&c| c > 0.97) { [255; 3] } else { c.map(|t| (t.min(1.0) * 255.0 + 0.5) as u8) };
        self.art.as_ref().is_none_or(|a| a[k] <= 0.6).then_some(tint)
    }
}

pub fn gauss(v: &[f64], w: usize, h: usize, s: f64) -> Buf<f64> {
    let r = (s * 2.5).ceil() as usize;
    let k: Vec<f64> = (0..=r).map(|i| (-((i * i) as f64) / (2.0 * s * s)).exp()).collect();
    // Filters lines of n values and returns them side by side, so two passes restore the order.
    let pass = |v: &[f64], n: usize| {
        let lines = v.len() / n;
        let mut side = Buf::<f64>::new(v.len()); // place by place, as the sums need them
        par::rows_mut(&mut side, lines, |j0, out| {
            for (j, out) in out.chunks_exact_mut(lines).enumerate() {
                out.iter_mut().zip(v[j0 + j..].iter().step_by(n)).for_each(|(o, &v)| *o = v);
            }
        });
        let mut out = Buf::<f64>::new(v.len());
        par::rows_mut(&mut out, lines, |i0, out| {
            for (o, out) in out.chunks_exact_mut(lines).enumerate() {
                out.fill(0.0);
                let i = i0 + o;
                let mut t = 0.0;
                for j in i.saturating_sub(r)..=(i + r).min(n - 1) {
                    let q = k[i.abs_diff(j)];
                    t += q;
                    out.iter_mut().zip(&side[j * lines..]).for_each(|(o, v)| *o += q * v);
                }
                out.iter_mut().for_each(|o| *o /= t);
            }
        });
        out
    };
    pass(&pass(v, w), h)
}

/// How light paper is where tones stay as they are: what shines more is still seen.
pub const PAPER: f64 = 250.0;

/// What becomes of tones.
#[derive(Clone, Copy, PartialEq)]
pub enum Tones {
    Print,   // paper white and ink black
    Picture, // natural, on white paper
    Photo,   // as they are
    Faint,   // pencil and pale lines, no paler than they are
    Drawn,   // the same where there is only black and white
}

impl Tones {
    /// How light something comes out, for how light it is; both compared with paper.
    pub fn of(self, r: f64) -> f64 {
        match self {
            Tones::Photo => return r * PAPER / 255.0,
            Tones::Picture => return clamp((r - 0.03) / 0.94, 0.0, 1.0),
            Tones::Faint => return clamp((r - 0.16) / (0.97 - 0.16), 0.0, 1.0),
            Tones::Drawn => return clamp((r - 0.75) / (0.925 - 0.75), 0.0, 1.0),
            Tones::Print => {}
        }
        // Ink deepens; anything within ~13% of paper (grain, show-through) becomes white.
        let v = clamp((r - 0.16) / (0.87 - 0.16), 0.0, 1.0);
        clamp(v * (1.0 + 0.25 * (1.0 - v) * (v - 0.35)), 0.0, 1.0)
    }
}

/// The same for bytes, where 256 is paper. Brighter than this table is white.
fn tone_curve(t: Tones) -> [u8; 256] {
    let half = if t == Tones::Photo { 0.0 } else { 0.5 };
    std::array::from_fn(|i| (t.of(i as f64 / 256.0) * 255.0 + half) as u8)
}

/// The same for print on a tint: that is kept as even as white paper is elsewhere.
fn tint_curve(t: f64) -> [u8; 256] {
    let ink = tone_curve(Tones::Print);
    std::array::from_fn(|i| {
        let r = i as f64 / 256.0;
        if r <= t {
            return (ink[(r / t * 256.0).min(255.0) as usize] as f64 * t + 0.5) as u8;
        }
        (255.0 * (t + (1.0 - t) * clamp((r - t) / (1.0 - t) * 2.0 - 0.4, 0.0, 1.0)) + 0.5) as u8
    })
}

/// Faint writing: pencil, ruled lines, pale ink. What shines through from the other side of the
/// paper may be as dark, but the paper blurs it, while a stroke on this side is sharp.
struct Faint {
    w: usize,
    h: usize,
    v: Vec<f32>, // how surely there is some, by squares of `SIDE` pixels
}

impl Faint {
    const SIDE: usize = 8;
    /// By how much a stroke is darker than what is close to it, compared with white paper. Grain
    /// and the other side of the paper stay below 0.013, on the thinnest paper below 0.028.
    const SHARP: [f64; 2] = [0.022, 0.036];
    /// Next to anything darker than this it is the soft edge of real print.
    const PRINT: [f64; 2] = [0.62, 0.72];

    /// `open` tells for places on the page, from 0 to 1, how sure it is that nothing else shows.
    /// With `thin` there are strokes only, no bands.
    fn find(m: &Img, f: &Field, thin: bool, open: impl Fn(f64, f64) -> f64) -> Option<Faint> {
        const HALF: usize = Faint::SIDE / 2;
        const PAD: usize = 5;
        let (w, h) = (m.w / 2, m.h / 2);
        if w < 4 * PAD || h < 4 * PAD {
            return None;
        }
        // How light it is compared with paper, which is 250, on a page of half the size.
        let mut small = Buf::new(w * h);
        par::rows_mut(&mut small, w, |y0, out| {
            let mut gain = vec![0u16; w];
            for (k, out) in out.chunks_exact_mut(w).enumerate() {
                let y = y0 + k;
                if k == 0 || y % HALF == 0 {
                    let (j, j2, ky) = between(y / HALF * HALF, h, f.h);
                    let line: Vec<f64> = (0..f.w).map(|i| 1024000.0 / (f.v[1][j * f.w + i] * (1.0 - ky) + f.v[1][j2 * f.w + i] * ky)).collect();
                    gain.iter_mut().enumerate().for_each(|(x, g)| {
                        let (i, i2, kx) = between(x, w, f.w);
                        *g = (line[i] * (1.0 - kx) + line[i2] * kx).min(65535.0) as u16;
                    });
                }
                let row = |y: usize| &m.pix[y * m.w * 3..][..w * 6];
                px::halve(row(2 * y), row(2 * y + 1), &gain, out);
            }
        });
        // How much lighter it is 4 pixels around than 1 pixel around, and the darkest and the
        // lightest, by squares.
        let (cw, ch) = (w / HALF, h / HALF);
        let mut cells = vec![(0i16, 0u8, 0u8); cw * ch];
        par::rows_mut(&mut cells, cw, |j0, out| {
            let mut col = [vec![0u16; w], vec![0u16; w]];
            let (mut most, mut least, mut light) = (vec![0i16; w], vec![0u8; w], vec![0u8; w]);
            let row = |y: usize| &small[y * w..][..w];
            for (k, out) in out.chunks_exact_mut(cw).enumerate() {
                most.fill(0);
                least.fill(255);
                light.fill(0);
                for y in (j0 + k) * HALF..(j0 + k + 1) * HALF {
                    least.iter_mut().zip(row(y)).for_each(|(l, &v)| *l = (*l).min(v));
                    light.iter_mut().zip(row(y)).for_each(|(l, &v)| *l = (*l).max(v));
                    if y < PAD || y + PAD >= h {
                        continue;
                    }
                    for (col, r) in col.iter_mut().zip([4, 1]) {
                        col.fill(0);
                        (y - r..=y + r).for_each(|y| col.iter_mut().zip(row(y)).for_each(|(s, &v)| *s += v as u16));
                    }
                    let near = |r: usize, k: usize| &col[(r == 1) as usize][PAD - r + k..][..w - 2 * PAD];
                    let far: [&[u16]; 9] = std::array::from_fn(|k| near(4, k));
                    let own: [&[u16]; 3] = std::array::from_fn(|k| near(1, k));
                    for (x, o) in most[PAD..w - PAD].iter_mut().enumerate() {
                        let s: u16 = far[0][x] + far[1][x] + far[2][x] + far[3][x] + far[4][x] + far[5][x] + far[6][x] + far[7][x] + far[8][x];
                        let t: u16 = own[0][x] + own[1][x] + own[2][x];
                        *o = (*o).max(s.wrapping_sub(9 * t) as i16);
                    }
                }
                for (i, o) in out.iter_mut().enumerate() {
                    let at = i * HALF..(i + 1) * HALF;
                    *o = (most[at.clone()].iter().copied().max().unwrap_or(0), least[at.clone()].iter().copied().min().unwrap_or(255), light[at].iter().copied().max().unwrap_or(255));
                }
            }
        });
        let ramp = |v: f64, [a, b]: [f64; 2]| clamp((v - a) / (b - a), 0.0, 1.0);
        let print: Vec<f64> = (0..cw * ch).map(|k| ramp(around(k, cw, ch).map(|k| cells[k].1).min().unwrap_or(255) as f64 / 250.0, Self::PRINT)).collect();
        let sharp: Vec<f64> = cells.iter().zip(&print).map(|(c, p)| p * ramp(c.0 as f64 / (81.0 * 250.0), Self::SHARP)).collect();
        // A line that is sure in one place is so all along.
        let mut on = vec![false; cw * ch];
        for c in components(&sharp.iter().map(|&s| s > 0.0).collect::<Vec<_>>(), cw, ch) {
            if c.iter().any(|&k| sharp[k] == 1.0) {
                c.iter().for_each(|&k| on[k] = true);
            }
        }
        if !on.contains(&true) {
            return None;
        }
        // A pale strip between two edges goes along with them.
        let mut on = dilate(&dilate(&on, cw, ch, 4, true), cw, ch, 3, false);
        let holes = components(&on.iter().map(|o| !o).collect::<Vec<_>>(), cw, ch);
        holes.iter().filter(|c| c.len() <= 25).flatten().for_each(|&k| on[k] = true);
        // So does the rest of a patch that is mostly found, where its edge is not as sharp.
        let full: Vec<bool> = cells.iter().map(|c| c.2 < 238).collect();
        let mut rest = vec![false; cw * ch];
        for c in components(&full, cw, ch) {
            let n = c.iter().filter(|&&k| on[k]).count();
            if n < c.len() && n * 2 > c.len() {
                c.iter().for_each(|&k| rest[k] = true);
            }
        }
        if rest.contains(&true) {
            on.iter_mut().zip(dilate(&rest, cw, ch, 1, true)).for_each(|(o, r)| *o |= r);
        }
        if thin {
            let mut wide: Vec<bool> = (0..cw * ch).map(|k| f.tint[k / cw * f.h / ch * f.w + k % cw * f.w / cw] > 0).collect();
            for k in (0..cw * (ch - 1)).filter(|k| k % cw + 1 < cw) {
                let four = [k, k + 1, k + cw, k + cw + 1];
                if four.iter().all(|&k| full[k] && on[k]) {
                    four.iter().for_each(|&k| wide[k] = true);
                }
            }
            let wide = dilate(&wide, cw, ch, 3, true);
            on.iter_mut().zip(&wide).for_each(|(o, &w)| *o &= !w);
        }
        let v = (0..cw * ch).map(|k| {
            // Tints and pictures have their own ways.
            let (x, y) = ((k % cw) * f.w / cw, (k / cw) * f.h / ch);
            if !on[k] || f.tint[y * f.w + x] > 0 || f.art.as_ref().is_some_and(|a| a[y * f.w + x] > 0.1) {
                return 0.0;
            }
            open((k % cw) as f64 / cw as f64, (k / cw) as f64 / ch as f64) as f32
        }).collect();
        Some(Faint { w: cw, h: ch, v })
    }

    /// Whether there is any in a row of the page.
    fn any(&self, y: usize) -> bool {
        let j = y / Self::SIDE;
        self.v[j.saturating_sub(1).min(self.h - 1) * self.w..(j + 2).min(self.h) * self.w].iter().any(|&v| v > 0.0)
    }

    /// Mixes a row of the page, as it was, back in where there is something.
    #[allow(clippy::too_many_arguments)]
    fn row(&self, y: usize, out: &mut [u8], raw: &[u8], inv: &[f32], fw: usize, cell: &[u32], frac: &[f32], lut: &[u8; 256]) {
        let part = |x: usize| (x as f32 + 0.5) / Self::SIDE as f32 - 0.5;
        let gy = part(y).max(0.0);
        let (j, ky) = ((gy as usize).min(self.h - 1), gy.fract());
        let line = |j: usize| &self.v[j.min(self.h - 1) * self.w..][..self.w];
        let (a, b) = (line(j), line(j + 1));
        let mut kept = [0; Self::SIDE * 3];
        // Runs between the middles of two squares, where the weight is linear.
        for i in 0..=self.w {
            let of = |i: usize| a[i.min(self.w - 1)] * (1.0 - ky) + b[i.min(self.w - 1)] * ky;
            let (l, r) = (of(i.saturating_sub(1)), of(i));
            let from = (i * Self::SIDE).saturating_sub(Self::SIDE / 2);
            let to = (i * Self::SIDE + Self::SIDE / 2).min(cell.len());
            if l == 0.0 && r == 0.0 || from >= to {
                continue;
            }
            let kept = &mut kept[..(to - from) * 3];
            kept.copy_from_slice(&raw[from * 3..to * 3]);
            px::tone(kept, inv, fw, &cell[from..to], &frac[from..to], lut);
            for (x, (p, q)) in (from..to).zip(out[from * 3..to * 3].chunks_exact_mut(3).zip(kept.chunks_exact(3))) {
                let k = ((l + (r - l) * (part(x) + 1.0 - i as f32).clamp(0.0, 1.0)) * 256.0) as i32;
                p.iter_mut().zip(q).for_each(|(p, &q)| *p = (*p as i32 + ((q as i32 - *p as i32).min(0) * k >> 8)) as u8);
            }
        }
    }
}

/// The two of `cells` cells that a place out of n lies between, and how far it is on the way.
fn between(x: usize, n: usize, cells: usize) -> (usize, usize, f64) {
    let g = clamp((x as f64 + 0.5) * cells as f64 / n as f64 - 0.5, 0.0, (cells - 1) as f64);
    (g as usize, (g as usize + 1).min(cells - 1), g.fract())
}

/// Evens the light, whitens paper and paints out fingers, in place. `rim` tells at which sides,
/// from the left on, something other than the page may show.
pub fn clean(m: &mut Img, f: &Field, finger: Option<&[bool]>, fw: usize, fh: usize, mode: ColorMode, rim: [bool; 4]) {
    let photo = mode == ColorMode::Photo;
    let lut = tone_curve(if photo { Tones::Photo } else { Tones::Print });
    let art = f.art.as_ref().filter(|_| !photo).map(|a| (a, tone_curve(Tones::Picture)));
    let tints: Vec<[[u8; 256]; 3]> = f.tints.iter().filter(|_| !photo).map(|t| t.map(tint_curve)).collect();
    let white = if photo { PAPER } else { 255.0 };
    let faint = if photo {
        None
    } else {
        // The side of a page below, the gutter and the shadow of a finger look like faint lines.
        let close = finger.map(|b| dilate(b, fw, fh, fw / 25, true));
        Faint::find(m, f, mode == ColorMode::Bw, |u, v| {
            let tall = m.h as f64 / m.w as f64;
            let deep = [u, v * tall, 1.0 - u, (1.0 - v) * tall].iter().zip(rim).filter(|s| s.1).fold(1.0, |d: f64, s| d.min(*s.0));
            let hidden = close.as_ref().is_some_and(|c| c[((v * fh as f64) as usize).min(fh - 1) * fw + ((u * fw as f64) as usize).min(fw - 1)]);
            if hidden { 0.0 } else { clamp((deep - 0.022) / 0.01, 0.0, 1.0) }
        })
    };
    let pale = tone_curve(if mode == ColorMode::Bw { Tones::Drawn } else { Tones::Faint });
    let soft = finger.map(|b| gauss(&b.iter().map(|&b| b as u8 as f64).collect::<Vec<_>>(), fw, fh, 1.5));
    let (w, h) = (m.w, m.h);
    let fx = f.w as f32 / w as f32;
    let at = |x: usize| ((x as f32 + 0.5) * fx - 0.5).max(0.0);
    let cell: Vec<u32> = (0..w).map(|x| (at(x) as u32).min(f.w as u32 - 1)).collect();
    let frac: Vec<f32> = (0..w).map(|x| at(x) - cell[x] as f32).collect();
    par::rows_mut(&mut m.pix, w * 3, |y0, out| {
        let mut inv = vec![0f32; f.w * 3];
        for (i, row) in out.chunks_exact_mut(w * 3).enumerate() {
            let y = y0 + i;
            let gy = clamp((y as f64 + 0.5) * f.h as f64 / h as f64 - 0.5, 0.0, (f.h - 1) as f64);
            let j = gy as usize;
            let (j2, ky) = ((j + 1).min(f.h - 1), gy - j as f64);
            for c in 0..3 {
                for i in 0..f.w {
                    inv[c * f.w + i] = (65536.0 / (f.v[c][j * f.w + i] * (1.0 - ky) + f.v[c][j2 * f.w + i] * ky)) as f32;
                }
            }
            // Rows of squares, to the nearest one.
            let j0 = y * f.h / h;
            let ids = &f.tint[j0 * f.w..][..f.w];
            let tinted = !tints.is_empty() && ids.iter().any(|&t| t > 0);
            let some = faint.as_ref().filter(|f| f.any(y));
            let raw = (tinted || some.is_some()).then(|| row.to_vec());
            if photo {
                even_row(row, &inv, f.w, &cell, &frac, &lut);
            } else if let Some((art, soft)) = &art {
                let part: Vec<f32> = (0..f.w).map(|i| (art[j * f.w + i] * (1.0 - ky) + art[j2 * f.w + i] * ky) as f32).collect();
                if part.iter().all(|&p| p > 0.99) {
                    px::tone(row, &inv, f.w, &cell, &frac, soft);
                } else if part.iter().all(|&p| p < 0.01) {
                    px::tone(row, &inv, f.w, &cell, &frac, &lut);
                } else {
                    let mut kept = row.to_vec();
                    px::tone(row, &inv, f.w, &cell, &frac, &lut);
                    px::tone(&mut kept, &inv, f.w, &cell, &frac, soft);
                    for (x, (p, q)) in row.chunks_exact_mut(3).zip(kept.chunks_exact(3)).enumerate() {
                        let i = cell[x] as usize;
                        let k = ((part[i] + (part[(i + 1).min(f.w - 1)] - part[i]) * frac[x]) * 256.0) as i32;
                        if k > 2 {
                            p.iter_mut().zip(q).for_each(|(p, &q)| *p = (*p as i32 + (((q as i32 - *p as i32) * k) >> 8)) as u8);
                        }
                    }
                }
            } else {
                px::tone(row, &inv, f.w, &cell, &frac, &lut);
            }
            if let (Some(f2), Some(raw)) = (some, &raw) {
                f2.row(y, row, raw, &inv, f.w, &cell, &frac, &pale);
            }
            if let Some(raw) = raw.filter(|_| tinted) {
                for (x, (p, q)) in row.chunks_exact_mut(3).zip(raw.chunks_exact(3)).enumerate() {
                    let id = ids[x * f.w / w] as usize;
                    if id > 0 {
                        let (i, lut) = (cell[x] as usize, &tints[id - 1]);
                        let i2 = (i + 1).min(f.w - 1);
                        for c in 0..3 {
                            let inv = &inv[c * f.w..(c + 1) * f.w];
                            let r = (q[c] as f32 * (inv[i] + (inv[i2] - inv[i]) * frac[x])) as usize >> 8;
                            p[c] = lut[c][r.min(255)];
                        }
                    }
                }
            }
            let Some(soft) = &soft else { continue };
            let soft = &soft[y * fh / h * fw..][..fw];
            if soft.iter().all(|&s| s <= 0.02) {
                continue;
            }
            for (x, p) in row.chunks_exact_mut(3).enumerate() {
                let s = soft[x * fw / w];
                if s > 0.02 {
                    let s = (s * 1.8).min(1.0);
                    let i = cell[x] as usize;
                    let i2 = (i + 1).min(f.w - 1);
                    for (c, v) in p.iter_mut().enumerate() {
                        let at = |j: usize| f.bare[j * f.w + i][c] * (1.0 - frac[x] as f64) + f.bare[j * f.w + i2][c] * frac[x] as f64;
                        let below = white * (at(j) * (1.0 - ky) + at(j2) * ky);
                        *v = (*v as f64 * (1.0 - s) + below * s) as u8;
                    }
                }
            }
        }
    });
}

/// Like px::tone, but keeps the colours as they are.
fn even_row(row: &mut [u8], inv: &[f32], fw: usize, cell: &[u32], frac: &[f32], lut: &[u8; 256]) {
    for (x, p) in row.chunks_exact_mut(3).enumerate() {
        let i = cell[x] as usize;
        let i2 = (i + 1).min(fw - 1);
        for (c, v) in p.iter_mut().enumerate() {
            let q = &inv[c * fw..(c + 1) * fw];
            let g = q[i] + (q[i2] - q[i]) * frac[x];
            let r = (*v as f32 * g) as usize >> 8;
            *v = if r < 256 { lut[r] } else { (r.min(511) as f64 / 256.0 * 250.0).min(255.0) as u8 };
        }
    }
}

/// Converts to one channel.
pub fn to_gray(m: &Img) -> Buf<u8> {
    let mut g = Buf::new(m.w * m.h);
    par::rows_mut(&mut g, m.w, |y, out| {
        for (o, p) in out.iter_mut().zip(m.pix[y * m.w * 3..].chunks_exact(3)) {
            *o = ((77 * p[0] as u32 + 150 * p[1] as u32 + 29 * p[2] as u32 + 128) >> 8) as u8;
        }
    });
    g
}

/// The dots that a tone is made of where there is only black and white: round ones, in rows aslant,
/// that grow until they are one. Single dots spread evenly would be finer, but the PDF would become
/// several times as large, and a copy of the print dark.
struct Screen([u8; 64]);

impl Screen {
    const BLACK: f64 = 40.0; // print in a picture stays black,
    const WHITE: f64 = 225.0; // and the paper around it white

    /// How light a place has to be to become white: the farther from the middle of a dot, the less.
    fn new() -> Screen {
        let at = |k: usize| {
            let wave = |v: usize| (std::f64::consts::FRAC_PI_4 * v as f64).cos();
            wave(k % 8 + k / 8 + 1) + wave(k % 8 + 8 - k / 8)
        };
        let mut all: Vec<usize> = (0..64).collect();
        all.sort_by(|&a, &b| at(a).total_cmp(&at(b)));
        let mut o = [0; 64];
        for (n, k) in all.into_iter().enumerate() {
            o[k] = (Self::BLACK + (Self::WHITE - Self::BLACK) * (n as f64 + 0.5) / 64.0) as u8;
        }
        Screen(o)
    }
    fn of(&self, g: u8, x: usize, y: usize) -> u8 {
        if g > self.0[y % 8 * 8 + x % 8] { 255 } else { 0 }
    }
}

/// Makes a crisp black and white page using a local mean. `art` tells how much of each square of w x h is a picture: that
/// keeps its tones, and so does what is printed in one color all over, in which something may stand
/// in white.
pub fn threshold(g: &[u8], w: usize, h: usize, art: Option<(&[f64], usize, usize)>) -> Buf<u8> {
    const SIDE: usize = 8;
    let mean = box_mean(g, w, h, (w / 90).max(8));
    let screen = Screen::new();
    // Neither paper nor ink, all over a square
    let (cw, ch) = (w.div_ceil(SIDE), h.div_ceil(SIDE));
    let mut full = vec![false; cw * ch];
    par::rows_mut(&mut full, cw, |j0, out| {
        for (k, o) in out.iter_mut().enumerate() {
            let (x, y) = (k % cw * SIDE, (j0 + k / cw) * SIDE);
            *o = (y..(y + SIDE).min(h)).all(|y| g[y * w..][x..(x + SIDE).min(w)].iter().all(|g| (96..=170).contains(g)));
        }
    });
    let full = dilate(&full, cw, ch, 1, true);
    let mut o = Buf::new(w * h);
    par::rows_mut(&mut o, w, |y0, out| {
        for (i, out) in out.chunks_exact_mut(w).enumerate() {
            let y = y0 + i;
            let art = art.map(|(a, aw, ah)| (&a[y * ah / h * aw..][..aw], aw));
            let full = &full[y / SIDE * cw..][..cw];
            for (x, (o, (&g, &mean))) in out.iter_mut().zip(g[y * w..].iter().zip(&mean[y * w..])).enumerate() {
                *o = if art.is_some_and(|(a, aw)| a[x * aw / w] >= 0.5) {
                    screen.of(g, x, y)
                } else if g >= 205 {
                    255
                } else if g as f64 <= mean * 0.86 || g <= 95 {
                    0
                } else if full[x / SIDE] && mean < 190.0 {
                    screen.of(g, x, y)
                } else {
                    255
                };
            }
        }
    });
    o
}

const CELL: usize = 16; // the page is tidied in squares of so many pixels

type Ground = [Option<[u8; 3]>]; // of each square, but for those in pictures

/// Clears a square of all that is darker than its ground, unless a picture is to be kept there.
fn white(m: &mut Img, ground: &Ground, i: usize, j: usize) {
    let Some(c) = ground[j * m.w.div_ceil(CELL) + i] else { return };
    for y in j * CELL..m.h.min((j + 1) * CELL) {
        m.pix[(y * m.w + i * CELL) * 3..(y * m.w + m.w.min((i + 1) * CELL)) * 3].chunks_exact_mut(3).for_each(|p| {
            // The edge of a tint may lie within the square: what is white there stays so.
            if p.iter().zip(&c).any(|(p, c)| p < c) {
                p.copy_from_slice(&c);
            }
        });
    }
}

/// Whether a line down the side of a page was printed there, solid or in dashes. Print is black,
/// upright, straight and of one width, with paper on both sides. What the gutter or the side of
/// the page below leaves is grey, ragged or leans.
fn is_rule(m: &Img, xs: std::ops::Range<usize>, ys: std::ops::Range<usize>) -> bool {
    let xs = xs.start.saturating_sub(4)..(xs.end + 4).min(m.w);
    if xs.start == 0 || xs.end == m.w {
        return false;
    }
    let (mut y, mut x, mut wide, mut lit) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for row in ys.step_by(4) {
        let dark = |x: &usize| m.at(*x, row)[1] < 190;
        let (n, sum) = xs.clone().filter(dark).fold((0, 0), |(n, s), x| (n + 1, s + x));
        if n > 0 {
            y.push(row as f64 / m.w as f64);
            x.push(sum as f64 / n as f64 / m.w as f64);
            wide.push(n as f64);
            lit.push(xs.clone().map(|x| m.at(x, row)[1]).min().unwrap() as f64);
        }
    }
    if y.len() < 12 {
        return false;
    }
    let c = robust_poly(&y, &x, 1, FINE);
    let mut off: Vec<f64> = x.iter().zip(&y).map(|(x, y)| (x - c[0] - c[1] * y).abs()).collect();
    let width = percentile_mut(&mut wide, 0.5);
    let mut spread: Vec<f64> = wide.iter().map(|w| (w - width).abs()).collect();
    c[1].abs() < 0.008 && percentile_mut(&mut off, 0.5) < 0.000135 && percentile_mut(&mut spread, 0.5) <= 0.25 * width && percentile_mut(&mut lit, 0.9) < 60.0
}

/// Whitens some squares and those around them, on request out to the left or right border.
#[allow(clippy::too_many_arguments)]
fn wipe(m: &mut Img, ground: &Ground, ink: &mut [bool], gone: &mut [bool], c: &[usize], w: usize, h: usize, left: Option<bool>) {
    for &p in c {
        let (x, y) = (p % w, p / w);
        let from = if left == Some(true) { 0 } else { x.saturating_sub(1) };
        let to = if left == Some(false) { w } else { (x + 2).min(w) };
        for y in y.saturating_sub(1)..(y + 2).min(h) {
            for x in from..to {
                white(m, ground, x, y);
                ink[y * w + x] = false;
                gone[y * w + x] = true;
            }
        }
    }
}

/// A square and those that touch it.
fn around(p: usize, w: usize, h: usize) -> impl Iterator<Item = usize> {
    let (x, y) = (p % w, p / w);
    (y.saturating_sub(1)..(y + 2).min(h)).flat_map(move |y| (x.saturating_sub(1)..(x + 2).min(w)).map(move |x| y * w + x))
}

/// The least x and y, and one more than the greatest.
fn bounds(c: &[usize], w: usize) -> (usize, usize, usize, usize) {
    c.iter().fold((usize::MAX, usize::MAX, 0, 0), |(x0, y0, x1, y1), &p| (x0.min(p % w), y0.min(p / w), x1.max(p % w + 1), y1.max(p / w + 1)))
}

/// Whitens the faint grey that is left along the border where a page bends away from the light.
/// Printed greys are coloured, have print beside them or reach further into the page.
fn shade(m: &mut Img, ground: &Ground, ink: &mut [bool], gone: &[bool], w: usize, h: usize) {
    let depth = |x: usize, y: usize| x.min(y).min(w - 1 - x).min(h - 1 - y);
    let (mw, mh, most) = (m.w, m.h, w / 9);
    let mut grey = vec![false; w * h];
    par::rows_mut(&mut grey, w, |j0, out| {
        for (p, o) in out.iter_mut().enumerate() {
            let (i, j) = (p % w, j0 + p / w);
            if ink[j * w + i] || depth(i, j) > most {
                continue;
            }
            let (mut n, mut sum) = (0, [0u32; 3]);
            for y in (j * CELL..mh.min((j + 1) * CELL)).step_by(2) {
                for x in (i * CELL..mw.min((i + 1) * CELL)).step_by(2) {
                    let c = m.at(x, y);
                    (0..3).for_each(|k| sum[k] += c[k] as u32);
                    n += 1;
                }
            }
            let of = ground[j * w + i].unwrap_or([255; 3]);
            let sum: [u32; 3] = std::array::from_fn(|k| sum[k] * 255 / of[k].max(1) as u32);
            let (lo, hi) = (sum.iter().min().unwrap(), sum.iter().max().unwrap());
            *o = *lo < 251 * n && hi - lo < 14 * n;
        }
    });
    // First with the side of the paper in it, as long as that is little and close to the border.
    for ink_too in [true, false] {
        let some: Vec<bool> = grey.iter().zip(ink.iter()).map(|(g, i)| *g || ink_too && *i).collect();
        for c in components(&some, w, h) {
            let deep = c.iter().map(|p| depth(p % w, p / w)).max().unwrap_or(0);
            let touch = c.iter().filter(|&&p| depth(p % w, p / w) <= 2 || around(p, w, h).any(|q| gone[q])).count();
            let dark = c.iter().filter(|&&p| ink[p]).count();
            let beside = c.iter().filter(|&&p| around(p, w, h).any(|q| ink[q])).count();
            let shade = if ink_too { dark > 0 && dark * 2 <= c.len() && c.len() >= 12 && deep <= w / 28 } else { beside * 4 <= c.len() && deep < most };
            if touch < 3 || !shade {
                continue;
            }
            for q in c.iter().flat_map(|&p| around(p, w, h)) {
                if ink_too || !ink[q] {
                    white(m, ground, q % w, q / w);
                    (ink[q], grey[q]) = (false, false);
                }
            }
        }
    }
}

/// Removes specks and dark or coloured junk that hugs the page border. It runs on the cleaned
/// page, where paper is white. `rim` tells how deep there can be any at the left, top, right and
/// bottom, in widths of the page. What reaches further is print. Pictures stay as they are. `mm`
/// is how many pixels make a millimetre.
pub fn tidy(m: &mut Img, rim: [f64; 4], specks: bool, light: Option<&Field>, mm: f64) {
    let edges = rim.map(|r| r > 0.0);
    let (w, h) = (m.w.div_ceil(CELL), m.h.div_ceil(CELL));
    let ground: Vec<Option<[u8; 3]>> = (0..w * h).map(|k| light.map_or(Some([255; 3]), |f| f.ground(k, w, h))).collect();
    let (mw, mh) = (m.w, m.h);
    let mut mark = vec![(false, false); w * h]; // any mark; mostly covered
    par::rows_mut(&mut mark, w, |j0, out| {
        let mut n = vec![0u32; w];
        for (k, out) in out.chunks_exact_mut(w).enumerate() {
            let rows = (j0 + k) * CELL..mh.min((j0 + k + 1) * CELL);
            n.fill(0);
            for y in rows.clone() {
                for (n, p) in n.iter_mut().zip(m.pix[y * mw * 3..(y + 1) * mw * 3].chunks(CELL * 3)) {
                    *n += px::marks(p);
                }
            }
            // On a tint print is what is darker than that.
            for (i, n) in n.iter_mut().enumerate() {
                if let Some(c) = ground[(j0 + k) * w + i].filter(|c| *c != [255; 3]) {
                    let least = c.map(|c| c as u32 * 190 / 255);
                    *n = rows.clone().map(|y| m.pix[(y * mw + i * CELL) * 3..(y * mw + mw.min((i + 1) * CELL)) * 3].chunks_exact(3).filter(|p| (0..3).any(|c| (p[c] as u32) < least[c])).count() as u32).sum();
                }
            }
            for (i, o) in out.iter_mut().enumerate() {
                let t = rows.len() * (mw.min((i + 1) * CELL) - i * CELL);
                *o = (n[i] >= 2, n[i] as usize * 10 > t * 4);
            }
        }
    });
    let (mut ink, solid): (Vec<bool>, Vec<bool>) = mark.into_iter().unzip();
    let depth = |x: usize, y: usize| {
        let d = [x, y, w - 1 - x, h - 1 - y];
        (0..4).filter(|&k| edges[k]).map(|k| d[k]).min().unwrap_or(w)
    };
    let on = |x: usize, y: usize| depth(x, y) == 0;
    let reach = rim.map(|r| (r * w as f64).round() as usize);
    let at_rim = |x: usize, y: usize| [x, y, w - 1 - x, h - 1 - y].iter().zip(&reach).any(|(d, r)| *r > 0 && d <= r);
    if edges != [false; 4] {
        let mut print = vec![false; w * h]; // that runs off the page
        let mut gone = vec![false; w * h];
        // Junk goes on out to the border, if faintly. Print has paper around it.
        let first = ink.clone();
        let outer = |x: usize, y: usize| match [x, y, w - 1 - x, h - 1 - y] {
            [d, ..] if edges[0] && d == depth(x, y) => (0..x).all(|x| first[y * w + x]),
            [_, d, ..] if edges[1] && d == depth(x, y) => (0..y).all(|y| first[y * w + x]),
            [_, _, d, _] if edges[2] && d == depth(x, y) => (x + 1..w).all(|x| first[y * w + x]),
            _ => (y + 1..h).all(|y| first[y * w + x]),
        };
        for c in components(&solid, w, h) {
            let (mut touch, mut close, mut deep, mut out) = (0, 0, 0, 0);
            for &p in &c {
                let (x, y) = (p % w, p / w);
                touch += on(x, y) as usize;
                let o = outer(x, y) as usize;
                out += o;
                close += (1..=2).contains(&depth(x, y)) as usize * o;
                deep = deep.max(x.min(y).min(w - 1 - x).min(h - 1 - y));
            }
            let (x0, y0, x1, y1) = bounds(&c, w);
            let corner = (x0 <= 1 && edges[0] || x1 + 1 >= w && edges[2]) && (y0 <= 1 && edges[1] || y1 + 1 >= h && edges[3]);
            if touch == 0 && (close >= 8 || corner && c.len() >= 8) {
                touch = close.max(deep);
            }
            // Bleeding pictures and lines reach well into the page; junk stays at the rim.
            let line = (deep >= 2 * touch || out * 2 < c.len()) && deep > w / 50;
            let far = c.iter().any(|&p| !at_rim(p % w, p / w));
            if touch == 0 || line || far || c.len() > w * h / 12 {
                c.iter().filter(|_| touch > 0).flat_map(|&p| around(p, w, h)).for_each(|q| print[q] = true);
                continue;
            }
            wipe(m, &ground, &mut ink, &mut gone, &c, w, h, None);
        }
        // The gutter, or the side of the page below: a long thin line close to the side. It may
        // be broken into dashes, but those are thinner than any letter.
        let near = [0, 2].map(|k| reach[k].min(w / 28).max(2));
        let mut side = [None; 2]; // where such a line stands
        for reach in [0, 2] {
            let line = |p: usize| (p / w).saturating_sub(reach)..(p / w + reach + 1).min(h);
            let joined: Vec<bool> = (0..w * h).map(|p| line(p).any(|y| ink[y * w + p % w])).collect();
            for c in components(&joined, w, h) {
                let (x0, y0, x1, y1) = bounds(&c, w);
                let (tall, left) = (y1 - y0, x1 <= near[0] + 1);
                if !(left && edges[0] || x0 + 1 + near[1] >= w && edges[2]) || c.len() > tall * 3 {
                    continue;
                }
                let mut rows: Vec<usize> = c.iter().filter(|&&p| ink[p]).map(|p| p / w).collect();
                let all = rows.len();
                rows.sort_unstable();
                rows.dedup();
                if tall < h / if reach > 0 { 10 } else { 14 } || reach > 0 && all * 5 > rows.len() * 9 {
                    continue;
                }
                if is_rule(m, x0 * CELL..(x1 * CELL).min(m.w), y0 * CELL..(y1 * CELL).min(m.h)) {
                    continue;
                }
                let at = &mut side[!left as usize];
                *at = Some(at.map_or(if left { x1 } else { x0 }, |x: usize| if left { x.max(x1) } else { x.min(x0) }));
                wipe(m, &ground, &mut ink, &mut gone, &c, w, h, Some(left));
            }
        }
        // Its fainter parts, and all beyond it.
        let beyond = |x0: usize, x1: usize| side[0].is_some_and(|x| x1 <= x + 1) || side[1].is_some_and(|x| x0 + 1 >= x);
        if side != [None; 2] {
            for c in components(&ink, w, h) {
                let (x0, _, x1, _) = bounds(&c, w);
                if beyond(x0, x1) {
                    wipe(m, &ground, &mut ink, &mut gone, &c, w, h, None);
                }
            }
            for p in (0..w * h).filter(|p| beyond(p % w, p % w + 1)) {
                if !around(p, w, h).any(|q| ink[q]) {
                    white(m, &ground, p % w, p / w);
                    gone[p] = true;
                }
            }
        }
        // Thin leftovers and shade right on the rim.
        for p in 0..w * h {
            let (i, j) = (p % w, p / w);
            if on(i, j) && !print[p] {
                white(m, &ground, i, j);
                ink[p] = false;
            }
        }
        shade(m, &ground, &mut ink, &gone, w, h);
    }
    if !specks {
        return;
    }
    // Of pale writing only parts are dark enough to be a mark. What is left of it is near them.
    let mut pale = vec![0u16; w * h];
    par::rows_mut(&mut pale, w, |j0, out| {
        for (k, n) in out.iter_mut().enumerate() {
            let (i, j) = (k % w, j0 + k / w);
            if ground[j * w + i] == Some([255; 3]) {
                let row = |y: usize| (y * mw + i * CELL) * 3..(y * mw + mw.min((i + 1) * CELL)) * 3;
                *n = (j * CELL..mh.min((j + 1) * CELL)).flat_map(|y| m.pix[row(y)].chunks_exact(3)).filter(|p| p.iter().any(|&v| v < PALE)).count() as u16;
            }
        }
    });
    let s = w + 1;
    let mut sum = vec![0i32; s * (h + 1)];
    for y in 0..h {
        let mut t = 0;
        for x in 0..w {
            t += (ink[y * w + x] || pale[y * w + x] >= STROKE) as i32;
            sum[(y + 1) * s + x + 1] = sum[y * s + x + 1] + t;
        }
    }
    let count = |x0: usize, y0: usize, x1: usize, y1: usize| {
        let (x1, y1) = (x1.min(w), y1.min(h));
        sum[y1 * s + x1] - sum[y0 * s + x1] - sum[y1 * s + x0] + sum[y0 * s + x0]
    };
    // A lone mark with nothing nearby is dust, not punctuation. But a page number stands alone, too,
    // and so do the dots of a diagram: these have more ink than any dust, or many are alike.
    const DUST: f64 = 0.5; // mm² of solid black. The most that was seen in 560 pages is 0.45.
    const RIM: f64 = 4.0; // so many mm from the border there is no print that stands alone
    const DOT: f64 = 0.05;
    const PALE: u8 = 235;
    const STROKE: u16 = 12; // so many pixels of a square of 256 are in the faintest of strokes
    const MANY: usize = 9; // of dust hardly ever more than three are alike
    let mut lone = Vec::new();
    for c in components(&dilate(&ink, w, h, 1, true), w, h) {
        let (x0, y0, x1, y1) = bounds(&c, w);
        if x1 - x0 > 4 || y1 - y0 > 4 || count(x0.saturating_sub(4), y0.saturating_sub(3), x1 + 4, y1 + 3) != count(x0, y0, x1, y1) {
            continue;
        }
        let (mut black, mut dark, mut out) = (0.0, vec![], 0);
        for y in y0 * CELL..mh.min(y1 * CELL) {
            for x in x0 * CELL..mw.min(x1 * CELL) {
                let Some(of) = ground[y / CELL * w + x / CELL] else { continue };
                let v = m.at(x, y).iter().zip(&of).map(|(&v, &g)| v as f64 / g.max(1) as f64).fold(1.0, f64::min);
                if v < 0.75 {
                    black += 1.0 - v;
                    dark.push(y * mw + x);
                } else if v < 0.98 && ([x0 * CELL, x1 * CELL - 1].contains(&x) || [y0 * CELL, y1 * CELL - 1].contains(&y)) {
                    out += 1;
                }
            }
        }
        // Dust ends in there, soft edge and all. A pale band or line goes on, and the mark is part of it.
        if out > 6 {
            continue;
        }
        let (a, b, c, d) = if dark.is_empty() { (0, 0, 0, 0) } else { bounds(&dark, mw) };
        let (wide, tall) = (c - a, d - b);
        let dot = wide.max(tall) * 2 < wide.min(tall) * 5 && black > 0.4 * (wide * tall) as f64;
        let rim = (a.min(b).min(mw - c).min(mh - d) as f64) < RIM * mm;
        lone.push(((x0, y0, x1, y1), if rim { 0.0 } else { black / (mm * mm) }, dot));
    }
    let mut dots: Vec<f64> = lone.iter().filter(|l| l.2 && l.1 > DOT).map(|l| l.1).collect();
    dots.sort_by(f64::total_cmp);
    let many = |v: f64| dots.partition_point(|&d| d <= v * 1.3) - dots.partition_point(|&d| d < v / 1.3) >= MANY;
    for ((x0, y0, x1, y1), black, dot) in &lone {
        if *black > DUST || *dot && *black > DOT && many(*black) {
            continue;
        }
        for y in *y0..*y1 {
            for x in *x0..*x1 {
                white(m, &ground, x, y);
            }
        }
    }
}
