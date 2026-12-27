use super::contour;
use super::img::*;
use super::laser::{lerp, Relief, CAMERA, DROP};
use super::render::box_mean;
use super::surface::laser_sheet;
use crate::par;

/// Width of the desk in the picture, in mm, from books of known size.
pub const VIEW: f64 = 458.0;
/// Focal length / image width of the overhead camera.
pub const FOCAL_RATIO: f64 = (CAMERA + DROP) / VIEW;

/// How much the lens bends straight lines, from lines of print near the corners.
const LENS: f64 = -0.018;

/// Where a point would be seen through a perfect lens. Image widths from the centre.
pub fn unbend(x: f64, y: f64) -> (f64, f64) {
    let k = 1.0 - LENS * (x * x + y * y);
    (x * k, y * k)
}
/// The reverse.
pub fn bend(x: f64, y: f64) -> (f64, f64) {
    let (mut a, mut b) = (x, y);
    for _ in 0..4 {
        let k = 1.0 - LENS * (a * a + b * b);
        (a, b) = (x / k, y / k);
    }
    (a, b)
}

#[derive(Clone, Copy, Default, Debug)]
pub struct Pt {
    pub x: f64,
    pub y: f64,
}
impl Pt {
    /// The point a fraction k of the way to b.
    pub fn to(self, b: Pt, k: f64) -> Pt {
        Pt { x: self.x + (b.x - self.x) * k, y: self.y + (b.y - self.y) * k }
    }
}

/// Which page of an open book a sheet is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Left,
    Right,
    Single,
}
impl Side {
    pub fn code(self) -> &'static str {
        match self {
            Side::Left => "L",
            Side::Right => "R",
            Side::Single => "S",
        }
    }

    /// The same page of a book that is turned upside down.
    pub fn other(self) -> Side {
        match self {
            Side::Left => Side::Right,
            Side::Right => Side::Left,
            Side::Single => Side::Single,
        }
    }
}

pub type Grid = Vec<Vec<f64>>;

/// One physical page: straight columns running between a top and a bottom curve.
/// Coordinates are fractions of the source width, so they apply at any decode scale.
#[derive(Clone)]
pub struct Sheet {
    pub top: Vec<Pt>, // column endpoints, evenly spaced along the paper surface
    pub bot: Vec<Pt>,
    pub mid: Option<Vec<Pt>>, // halfway points, for paper that is not level top to bottom
    pub w: f64,               // flattened size, in source widths
    pub h: f64,
    pub side: Side,
    pub shift: Option<Grid>,
    pub laser: bool, // flattened with measured heights
    pub lean: Option<Grid>, // u offsets, from the sides of blocks of print
    pub scale: Option<f64>, // sampling density where measured: 1 is that of the desk
    pub hand: bool,         // a hand lies on much of it
    pub deep: Option<Vec<f64>>, // how far the columns are from the camera (desk = 1), where measured
    pub ends: [Vec<Pt>; 2], // where the page ends at the left and right on the photo, downwards
    pub sure: [bool; 4], // whether paper was seen to reach the left, top, right and bottom
}

pub const SHEET_COLS: usize = 257;

/// The photo as if it had been exposed properly, if it was not: exposure is one factor for all of
/// it, and what follows is about how bright and how coloured things are.
fn lift(m: &Img) -> Option<Img> {
    const WHITE: f64 = 130.0; // less than in any photo that was exposed well
    let mut lit: Vec<f64> = m.pix.chunks_exact(3).step_by(7).map(luma).collect();
    let k = WHITE / percentile_mut(&mut lit, 0.98).max(WHITE / 3.0);
    if k <= 1.0 {
        return None;
    }
    let to: Vec<u8> = (0..256).map(|v| (v as f64 * k).min(255.0) as u8).collect();
    let mut o = Img::scratch(m.w, m.h);
    par::rows_mut(&mut o.pix, m.w * 3, |y, out| out.iter_mut().zip(&m.pix[y * m.w * 3..]).for_each(|(o, &v)| *o = to[v as usize]));
    Some(o)
}

/// Whether the rim of the picture is not dark. Then brightness says little about where the paper
/// is, and the desk must not be taken for the colour of paper.
fn bright_desk(m: &Img) -> bool {
    let (w, h, r) = (m.w, m.h, (m.w / 120).max(2));
    let mut lit: Vec<f64> = m.pix.chunks_exact(3).step_by(7).map(luma).collect();
    let dark = (0.25 * percentile_mut(&mut lit, 0.85)).max(24.0); // a dark cover says nothing about the desk
    let rim = rim(w, h, r).step_by(3);
    let (all, lit) = rim.fold((0, 0), |(n, k), i| (n + 1, k + (luma(&m.pix[i * 3..i * 3 + 3]) > dark) as i32));
    lit * 5 > all * 2
}

/// The pixels less than `r` from the border, row by row.
fn rim(w: usize, h: usize, r: usize) -> impl Iterator<Item = usize> {
    (0..h).flat_map(move |y| {
        let whole = y < r || y >= h - r || 2 * r >= w;
        (y * w..y * w + if whole { w } else { r }).chain(if whole { 0..0 } else { (y + 1) * w - r..(y + 1) * w })
    })
}

/// How bright the desk is at most, where it is dark, at every pixel. The lamps light its middle
/// more than its border, so what can be seen of it is followed inwards from there, and a smooth
/// surface through that tells what it would be under the book.
fn dark_desk(m: &Img) -> Vec<u8> {
    const CELL: usize = 12;
    const OVER: f64 = 14.0;
    let (w, h, r) = (m.w, m.h, (m.w / 120).max(2));
    let top = |i: usize| *m.pix[i * 3..i * 3 + 3].iter().max().unwrap() as f64;
    let border = percentile_mut(&mut rim(w, h, r).step_by(3).map(top).collect::<Vec<_>>(), 0.5);
    let (cw, ch) = (w / CELL, h / CELL);
    let cells: Vec<f64> = par::map(cw * ch, |k| {
        let (x, y) = (k % cw * CELL, k / cw * CELL);
        percentile_mut(&mut (y..y + CELL).step_by(2).flat_map(|y| (x..x + CELL).step_by(2).map(move |x| top(y * w + x))).collect::<Vec<_>>(), 0.5)
    });
    let mut seen = vec![false; cw * ch];
    let mut next: Vec<usize> = rim(cw, ch, 1).filter(|&k| (cells[k] - border).abs() < OVER).collect();
    next.iter().for_each(|&k| seen[k] = true);
    while let Some(k) = next.pop() {
        for e in [(k % cw > 0).then(|| k - 1), (k % cw + 1 < cw).then(|| k + 1), k.checked_sub(cw), (k + cw < cw * ch).then(|| k + cw)].into_iter().flatten() {
            if !seen[e] && (cells[e] - cells[k]).abs() < 4.0 && cells[e] < border + 3.0 * OVER {
                seen[e] = true;
                next.push(e);
            }
        }
    }
    let row = |x: f64, y: f64| {
        let (u, v) = (2.0 * x / w as f64 - 1.0, 2.0 * y / h as f64 - 1.0);
        [1.0, u, v, u * u, u * v, v * v]
    };
    let at = |k: usize| row(((k % cw) as f64 + 0.5) * CELL as f64, ((k / cw) as f64 + 0.5) * CELL as f64);
    let on: Vec<usize> = (0..cw * ch).filter(|&k| seen[k]).collect();
    let rows: Vec<Vec<f64>> = on.iter().map(|&k| at(k).to_vec()).collect();
    let off: Vec<f64> = on.iter().map(|&k| cells[k] - border).collect();
    let fit = weigh(&rows, &off, &vec![1.0; on.len()], &[40.0; 6], &[]).map_or(vec![0.0; 6], |f| f.0);
    // On a black mat even black print stands out.
    let mut stray: Vec<f64> = rows.iter().zip(&off).map(|(r, v)| (r.iter().zip(&fit).map(|(a, b)| a * b).sum::<f64>() - v).abs()).collect();
    let over = clamp(5.0 + 2.0 * percentile_mut(&mut stray, 0.95), 8.0, OVER);
    let mut o = vec![0; w * h];
    par::rows_mut(&mut o, w, |y0, out| {
        for (k, o) in out.iter_mut().enumerate() {
            let v = row((k % w) as f64, (y0 + k / w) as f64).iter().zip(&fit).fold(border, |s, (a, b)| s + a * b);
            *o = (clamp(v, border.min(8.0), border + 3.0 * OVER) + over) as u8;
        }
    });
    o
}

/// The outermost points of an area, clockwise from its top left.
fn corners(c: &[usize], w: usize) -> [Pt; 4] {
    [(-1, -1), (1, -1), (1, 1), (-1, 1)].map(|(a, b)| {
        let i = c.iter().max_by_key(|&&i| a * (i % w) as isize + b * (i / w) as isize).map_or(0, |&i| i);
        Pt { x: (i % w) as f64, y: (i / w) as f64 }
    })
}

/// Whether an area is as good as a rectangle, a little askew, within the picture.
fn square(c: &[usize], w: usize, h: usize) -> bool {
    let rim = c.iter().filter(|&&i| i % w < 3 || i % w >= w - 3 || i / w < 3 || i / w >= h - 3).count();
    if c.is_empty() || rim > w / 40 {
        return false;
    }
    let p = corners(c, w);
    let area: f64 = (0..4).map(|i| p[i].x * p[(i + 1) % 4].y - p[(i + 1) % 4].x * p[i].y).sum::<f64>() / 2.0;
    (c.len() as f64 / area - 1.0).abs() < 0.06
}

/// Marks skin-toned pixels, compared with what white paper looks like.
pub fn skin_mask(m: &Img) -> Vec<bool> {
    let (mut ys, mut cbs, mut crs) = (Vec::new(), Vec::new(), Vec::new());
    let middle = bright_desk(m);
    for (i, p) in m.pix.chunks_exact(3).enumerate().step_by(17) {
        let (y, cb, cr) = ycc(p);
        if y > 110.0 && (!middle || (i % m.w * 4 / m.w + 1) / 2 == 1 && (i / m.w * 4 / m.h + 1) / 2 == 1) {
            ys.push(y);
            cbs.push(cb);
            crs.push(cr);
        }
    }
    // The lamps are the scanner's own: on 286 photos of white paper these were -6 to 2 and -3 to
    // 3. What is more coloured than some light in the room can make it is brown paper.
    let pb = clamp(percentile_mut(&mut cbs, 0.5), -8.0, 4.0);
    let pr = clamp(percentile_mut(&mut crs, 0.5), -4.0, 5.0);
    let py = percentile_mut(&mut ys, 0.5).max(110.0);
    let mut o = vec![(false, false); m.w * m.h];
    par::rows_mut(&mut o, m.w, |y0, out| {
        for (o, p) in out.iter_mut().zip(m.pix[y0 * m.w * 3..].chunks_exact(3)) {
            let (y, cb, cr) = ycc(p);
            // In less light, or on darker skin, all differences are as much smaller.
            let k = (y / py).min(1.0);
            let (dr, db) = (cr - pr * k, cb - pb * k);
            o.0 = y > 45.0 && y < 240.0 && dr > 9.0 && dr < (0.7 * y).min(60.0) && db < -4.0 && db > -55.0 && dr > -0.35 * db && p[0] > p[1] && p[1] as i32 + 12 > p[2] as i32
                || y > 90.0 && cb < -55.0 && cr.abs() < 45.0 // yellow finger cot
                || y > 14.0 && y <= 45.0 && cr > 6.0 && cr > 0.3 * y && cb < -0.1 * y; // a hand in the shade, only lit by itself
            o.1 = o.0 && (dr > 0.11 * y || cb < -55.0 || y <= 45.0);
        }
    });
    // A finger casts a red glow on the paper before it. That is far paler than skin is.
    let (o, sure): (Vec<bool>, Vec<bool>) = o.into_iter().unzip();
    let near = dilate(&morph(&sure, m.w, m.h, 1, false), m.w, m.h, m.w / 150, true);
    let o: Vec<bool> = o.iter().zip(&near).map(|(a, b)| a & b).collect();
    let mut o = morph(&o, m.w, m.h, 1, false);
    paper_like_skin(m, &mut o);
    if !middle {
        gloves(m, py, &mut o);
    }
    o
}

/// Hands are not all of one colour, and some wear gloves. But any hand comes in from the border of
/// the picture, over the desk and onto the paper: what it looks like on the desk tells the rest.
fn gloves(m: &Img, paper: f64, skin: &mut [bool]) {
    let (w, h) = (m.w, m.h);
    let look = |i: usize| {
        let (y, cb, cr) = ycc(&m.pix[i * 3..i * 3 + 3]);
        [y, cb / y.max(24.0), cr / y.max(24.0)]
    };
    let rim = |i: usize| i % w < w / 40 || i % w + w / 40 >= w || i / w < w / 40 || i / w + w / 40 >= h;
    let edge: Vec<usize> = (0..w * h).filter(|&i| rim(i)).collect();
    let median = |of: &[usize]| [0, 1, 2].map(|c| percentile_mut(&mut of.iter().step_by(3).map(|&i| look(i)[c]).collect::<Vec<_>>(), 0.5));
    let desk = median(&edge);
    let is_desk = |v: [f64; 3]| (v[0] - desk[0]).abs() < 10.0 + 0.3 * desk[0] && (v[0] < 24.0 || (v[1] - desk[1]).abs() < 0.12 && (v[2] - desk[2]).abs() < 0.12);
    let is_paper = |v: [f64; 3]| v[0] > 0.55 * paper && v[1].abs() < 0.12 && v[2].abs() < 0.12;
    if is_paper(desk) || edge.iter().filter(|&&i| is_desk(look(i))).count() * 2 < edge.len() {
        return;
    }
    let mut on = vec![false; w * h];
    edge.iter().for_each(|&i| { let v = look(i); on[i] = !is_desk(v) && !is_paper(v) });
    let on = morph(&on, w, h, w / 200, false);
    let whole = morph(&on, w, h, w / 60, true);
    for c in components(&whole, w, h) {
        // A mark on a page that ends there has paper beside it, an arm has the desk on both sides.
        let deep = |i: usize| [i % w, w - 1 - i % w, i / w, h - 1 - i / w];
        let side = (0..4).max_by_key(|&k| c.iter().filter(|&&i| deep(i)[k] < 4).count()).unwrap_or(0);
        let along = |i: usize| if side < 2 { i / w } else { i % w };
        let line = || c.iter().filter(|&&i| on[i] && deep(i)[side] < 4).map(|&i| along(i));
        let (Some(a), Some(b)) = (line().min(), line().max()) else { continue };
        let bare = |from: usize| {
            let all = (from..from + 4).flat_map(|k| (0..4).map(move |d| match side { 0 => (d, k), 1 => (w - 1 - d, k), 2 => (k, d), _ => (k, h - 1 - d) }));
            let on: Vec<usize> = all.filter(|p| p.0 < w && p.1 < h).map(|(x, y)| y * w + x).collect();
            on.iter().filter(|&&i| skin[i] || is_desk(look(i))).count() * 2 >= on.len()
        };
        if b - a < w / 40 || b - a > w / 3 || !bare(a.saturating_sub(w / 100)) || !bare(b + w / 100) {
            continue;
        }
        if c.iter().filter(|&&i| skin[i]).count() * 5 > c.len() * 4 {
            continue; // known already
        }
        let own = median(&c);
        let mut same = vec![false; w * h];
        par::rows_mut(&mut same, w, |y0, out| out.iter_mut().enumerate().for_each(|(k, o)| {
            let v = look(y0 * w + k);
            *o = v[0] > 0.4 * own[0] && v[0] < 2.2 * own[0] && !is_desk(v) && !is_paper(v) && (v[1] - own[1]).abs() < 0.09 && (v[2] - own[2]).abs() < 0.09;
        }));
        let same = morph(&same, w, h, w / 200, false);
        let Some(arm) = components(&same, w, h).into_iter().find(|a| a.iter().any(|i| c.binary_search(i).is_ok())) else { continue };
        let mut mine = vec![false; w * h];
        arm.iter().for_each(|&i| mine[i] = true);
        let beside = dilate(&mine, w, h, w / 100, true);
        if (0..w * h).filter(|&i| beside[i] && !mine[i] && is_paper(look(i))).count() < w / 40 {
            continue; // it lies beside the page
        }
        arm.iter().for_each(|&i| skin[i] = true);
    }
}

/// Paper may have the colour of skin, too: brown endpapers, pink forms, old novels. But an arm as
/// wide as that comes in from the border of the picture, and a sheet of paper lies within it.
fn paper_like_skin(m: &Img, skin: &mut [bool]) {
    const BINS: usize = 32;
    const NEAR: f64 = 0.045;
    let (w, h) = (m.w, m.h);
    let hue = |i: usize| {
        let (y, cb, cr) = ycc(&m.pix[i * 3..i * 3 + 3]);
        (y, cb / y.max(1.0), cr / y.max(1.0))
    };
    for _ in 0..3 {
        let mut hist = vec![0usize; BINS * BINS];
        let bin = |v: f64| clamp((v + 0.6) / 1.2 * BINS as f64, 0.0, BINS as f64 - 1.0) as usize;
        let some = (0..w * h).step_by(5).filter(|&i| skin[i]);
        some.for_each(|i| { let (_, b, r) = hue(i); hist[bin(b) * BINS + bin(r)] += 1 });
        let top = (0..BINS * BINS).max_by_key(|&k| hist[k]).unwrap_or(0);
        if hist[top] * 5 * 200 < w * h {
            return;
        }
        let mid = |k: usize| (k as f64 + 0.5) / BINS as f64 * 1.2 - 0.6;
        let (b0, r0) = (mid(top / BINS), mid(top % BINS));
        // All that is of this colour, whether it was taken for skin or not.
        let mut same = vec![false; w * h];
        par::rows_mut(&mut same, w, |y0, out| out.iter_mut().enumerate().for_each(|(k, o)| {
            let (y, b, r) = hue(y0 * w + k);
            *o = y > 45.0 && (b - b0).abs() < NEAR && (r - r0).abs() < NEAR;
        }));
        let wide = morph(&morph(&same, w, h, w / 100, true), w, h, w / 20, false);
        let core = components(&wide, w, h).into_iter().max_by_key(|c| c.len()).unwrap_or_default();
        let rim = core.iter().filter(|&&i| i % w < 4 || i % w + 4 >= w || i / w < 4 || i / w + 4 >= h).count();
        if core.len() * 12 < w * h || rim * 10 > w {
            return;
        }
        let mut page = vec![false; w * h];
        core.iter().for_each(|&i| page[i] = true);
        let page = dilate(&page, w, h, w / 100, true);
        // A finger that lies on it is of another colour yet.
        par::rows_mut(skin, w, |y0, out| out.iter_mut().enumerate().filter(|s| *s.1).for_each(|(k, s)| {
            let (_, b, r) = hue(y0 * w + k);
            *s = !(page[y0 * w + k] && (b - b0).abs() < 1.5 * NEAR && (r - r0).abs() < 1.5 * NEAR);
        }));
    }
}

fn otsu(g: &[u8]) -> usize {
    let mut some = [[0u32; 256]; 4];
    for v in g.chunks(4) {
        v.iter().zip(&mut some).for_each(|(&v, s)| s[v as usize] += 1);
    }
    let hist: [f64; 256] = std::array::from_fn(|k| some.iter().map(|s| s[k] as f64).sum());
    let total = g.len() as f64;
    let sum = hist.iter().enumerate().fold(0.0, |s, (i, n)| s + i as f64 * n);
    let (mut wb, mut sb, mut best, mut t) = (0.0, 0.0, 0.0, 128);
    for (i, &n) in hist.iter().enumerate() {
        wb += n;
        sb += i as f64 * n;
        if wb == 0.0 || wb == total {
            continue;
        }
        let d = sb / wb - (sum - sb) / (total - wb);
        let v = wb * (total - wb) * d * d;
        if v > best {
            (best, t) = (v, i);
        }
    }
    t
}

/// A nearly vertical line: x = c0 + c1*y.
#[derive(Clone, Copy, Debug)]
pub struct Edge(pub f64, pub f64);
impl Edge {
    pub fn at(self, y: f64) -> f64 {
        self.0 + self.1 * y
    }
}

/// How many pages a capture holds.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PageMode {
    Auto,
    Single,
    Double,
}

pub const NO_PAGE: &str = "no page found: keep the whole page in view, on a surface of another color";

/// Topmost and bottommost paper pixel of every column of the small image.
#[derive(Clone)]
pub struct Outline {
    pub w: usize,
    pub h: usize,
    pub top: Vec<isize>,
    pub bot: Vec<isize>,
    pub hid: [Vec<bool>; 2], // where a hand lies on the top and on the bottom
    pub bright: bool, // whether the desk is
}

/// What a small image shows.
pub struct Found {
    pub sheets: Vec<Sheet>,
    /// Where a hand or a finger cot is seen, which may have pages below it.
    pub hands: Vec<bool>,
}

/// Locates the pages in a small image.
pub fn detect(m: &Img, mode: PageMode, rel: Option<&Relief>) -> Result<Found, String> {
    let lifted = lift(m);
    let m = lifted.as_ref().unwrap_or(m);
    let coloured = skin_mask(m);
    let mut faces = portraits(&coloured, m.w, m.h);
    let all = faces.len();
    let found = look(m, mode, rel, &coloured, &mut faces);
    if faces.len() < all { look(m, mode, rel, &coloured, &mut faces) } else { found }
}

/// Leaves only the `faces` that are printed on the pages. If any is not, it was a hand, and what
/// has been found is wrong.
fn look(m: &Img, mode: PageMode, rel: Option<&Relief>, coloured: &[bool], faces: &mut Vec<Vec<usize>>) -> Result<Found, String> {
    let (w, h) = (m.w, m.h);
    let drawn = std::mem::take(faces);
    let mut g = vec![0u8; w * h];
    par::rows_mut(&mut g, w, |y, out| out.iter_mut().zip(m.pix[y * w * 3..].chunks_exact(3)).for_each(|(o, p)| *o = luma(p) as u8));
    // Shaded paper is still paper: never demand more than ~45% of typical paper brightness.
    let mut hist = [0usize; 256];
    g.iter().step_by(7).for_each(|&v| hist[v as usize] += 1);
    let (all, mut below) = (g.len().div_ceil(7), 0);
    let light = (0..256).find(|&v| { below += hist[v]; below > (0.85 * (all - 1) as f64) as usize }).unwrap_or(255);
    let th = clamp((otsu(&g) as f64).min(0.45 * light as f64), 40.0, 150.0);
    let mut coloured = coloured.to_vec();
    drawn.iter().flatten().for_each(|&i| coloured[i] = false);
    let mut skin = coloured.clone();
    // Cloth has bright threads. A light spot counts only close to where all is as light.
    let solid = |lit: &[u8], least: &(dyn Fn(usize) -> f64 + Sync)| -> Vec<bool> {
        let around = box_mean(lit, w, h, 3);
        let mut own = vec![false; w * h];
        par::rows_mut(&mut own, w, |y, out| out.iter_mut().enumerate().for_each(|(x, o)| *o = lit[y * w + x] as f64 > least(y * w + x)));
        let mut on = own.clone();
        par::rows_mut(&mut on, w, |y, out| out.iter_mut().enumerate().for_each(|(x, o)| *o = *o && around[y * w + x] > least(y * w + x)));
        let near = dilate(&on, w, h, 3, true);
        own.iter_mut().zip(&near).zip(&skin).for_each(|((o, &n), &s)| *o &= n && !s);
        own
    };
    let r = (w / 120).max(2);
    let bright = bright_desk(m);
    // One page may lie in much less light than the other.
    let (cell, desk) = (w / 12, if bright { Vec::new() } else { dark_desk(m) });
    let (cw, ch) = (w / cell + 1, h / cell + 1);
    let least: Vec<f64> = par::map(if bright { 0 } else { cw * ch }, |k| {
        let part = |c: usize, n: usize| (c * cell).saturating_sub(cell)..((c + 1) * cell).min(n);
        let lit = part(k / cw, h).step_by(3).flat_map(|y| part(k % cw, w).step_by(3).map(move |x| y * w + x));
        let mut lit: Vec<f64> = lit.filter(|&i| g[i] > desk[i].max(40)).map(|i| g[i] as f64).collect();
        if lit.len() * 4 < cell * cell / 9 { th } else { (0.45 * percentile_mut(&mut lit, 0.85)).clamp(40.0, th) }
    });
    let least = |i: usize| {
        let (x, y) = ((i % w) as f64 / cell as f64, (i / w) as f64 / cell as f64);
        let cy = y as usize;
        let row = |cy: usize| lerp(&least[cy * cw..(cy + 1) * cw], x);
        row(cy) * (1.0 - y.fract()) + row((cy + 1).min(ch - 1)) * y.fract()
    };
    let mut paper = if bright { solid(&g, &|_| th) } else { solid(&g, &least) };
    let mut fills = false; // whether the page fills the picture
    let mut inside = Vec::new(); // what a bright desk's edges leave to the page
    if bright {
        let high = rel.map(|r| r.raised()).filter(|b| !b.is_empty());
        let edge = high.and_then(|b| contour::paper(m, &b).ok()).map_or_else(|| contour::paper(m, &[]), Ok);
        match edge {
            Ok(mut e) => {
                let page = Rim::new(&components(&e, w, h).into_iter().max_by_key(|c| c.len()).unwrap_or_default(), w, h);
                for c in contour::bands(m, &e) {
                    let same = page.flush(&Rim::new(&c, w, h));
                    if same {
                        c.into_iter().for_each(|i| e[i] = true);
                    }
                }
                paper.iter_mut().zip(&e).zip(&skin).for_each(|((p, &e), &s)| *p = e && !s);
                // Coloured print throws back most of its colour, the shadow of a book little of any.
                e.iter_mut().zip(m.pix.chunks_exact(3)).for_each(|(e, p)| *e &= p.iter().any(|&c| 2 * c as usize > light));
                inside = e;
            }
            Err(false) => return Err(NO_PAGE.into()), // an empty desk
            Err(true) => fills = true,
        }
    }
    let paper = morph(&paper, w, h, r, true); // close text
    let largest = |m: &[bool]| components(m, w, h).into_iter().max_by_key(|c| c.len()).unwrap_or_default();
    let mut big;
    let mut whole = Vec::new();
    if bright {
        big = largest(&morph(&paper, w, h, r, false)); // drop slivers
    } else {
        // On a dark desk all that is not quite as dark belongs to the book, or to a hand.
        let mut top = vec![0u8; w * h];
        par::rows_mut(&mut top, w, |y, out| out.iter_mut().zip(m.pix[y * w * 3..].chunks_exact(3)).for_each(|(o, p)| *o = p[0].max(p[1]).max(p[2])));
        let book = morph(&solid(&top, &|i| desk[i] as f64), w, h, 2, true);
        // Dark print beside the edge of a page is page, unless it is as much beside the desk.
        let mut full = paper.clone();
        let dark: Vec<bool> = book.iter().zip(&paper).map(|(&b, &p)| b && !p).collect();
        let strips: Vec<Vec<usize>> = components(&dark, w, h).into_iter().filter(|c| c.len() > r * r).collect();
        for c in &strips {
            let around = c.iter().flat_map(|&i| [i.wrapping_sub(1), i + 1, i.wrapping_sub(w), i + w]).filter(|&j| j < w * h && !dark[j]);
            let (all, in_page) = around.fold((0, 0), |(n, k), j| (n + 1, k + paper[j] as usize));
            if in_page * 5 > all * 4 {
                c.iter().for_each(|&i| full[i] = true);
            }
        }
        big = largest(&morph(&full, w, h, r, false));
        let page = Rim::new(&big, w, h);
        let least = big.len() / 100;
        for c in strips.iter().filter(|c| c.len() > least && !full[c[0]]) {
            if page.flush(&Rim::new(c, w, h)) {
                big.extend(c);
            }
        }
        // A dark cover with a light label, or a dark page beside a light one.
        whole = largest(&morph(&book, w, h, r, false));
        if whole.len() * 5 > big.len() * 6 && square(&whole, w, h) {
            big = std::mem::take(&mut whole);
        }
    }
    // Cards and receipts are small, but nothing else as small is as good as a rectangle.
    if big.len() < w * h / 12 && !(big.len() > w * h / 45 && square(&big, w, h)) {
        return Err(NO_PAGE.into());
    }
    // Pictures may have the colour of skin, but a hand reaches in from beside the page.
    let frame = corners(&big, w);
    let own = |x: f64, y: f64| within(&frame, x, y, 0.01 * w as f64);
    let of_page = |c: &Vec<usize>| c.iter().filter(|&&p| own((p % w) as f64, (p / w) as f64)).count() * 2 > c.len();
    let all = drawn.len();
    *faces = drawn.into_iter().filter(of_page).collect();
    if faces.len() < all {
        return Err(NO_PAGE.into());
    }
    for c in printed(&skin, w, h, own).into_iter().chain(faces.iter().cloned()) {
        c.iter().for_each(|&i| skin[i] = false);
        big.extend(c);
    }
    // Nor does a hand lie along all of the top or the bottom without going on beyond it, as a
    // coloured band does. The band is as wide everywhere, which a cover seen there hardly ever is.
    let page = Rim::new(&big, w, h);
    let mut bands = Vec::new();
    for (s, out) in [(0, -1), (1, 1)] {
        let mut band = vec![0; w];
        for (x, n) in band.iter_mut().enumerate().filter(|&(x, _)| page.cols[0][x] <= page.cols[1][x]) {
            let (mut y, mut gap) = (page.cols[s][x] + out, 0);
            while (0..h as isize).contains(&y) && gap <= r as isize {
                let p = y as usize * w + x;
                gap = if skin[p] && (!bright || inside.get(p) == Some(&true)) { 0 } else { gap + 1 };
                y += out;
            }
            let y = y - out * (gap + 1);
            *n = if y < 3 || y >= h as isize - 3 { 0 } else { (y - page.cols[s][x]) * out };
        }
        let on = |x: usize| band[x] > 2;
        let mut x = 0;
        while x < w {
            let from = x;
            while x < w && (x..(x + r).min(w)).any(on) {
                x += 1;
            }
            let mut wide: Vec<f64> = (from..x).map(|x| band[x] as f64).collect();
            let most = percentile_mut(&mut wide, 0.9);
            if x - from > w / 7 && percentile_mut(&mut wide, 0.2) > (0.6 * most).max(0.01 * h as f64) {
                for x in (from..x).filter(|&x| on(x)) {
                    for k in 1..=band[x] {
                        let p = (page.cols[s][x] + k * out) as usize * w + x;
                        skin[p] = false;
                        big.push(p);
                    }
                }
                bands.push((s, most > 0.02 * w as f64, (from..x).filter(|&x| on(x)).map(|x| (x, page.cols[s][x])).collect::<Vec<_>>()));
            }
            x += 1;
        }
    }
    let (mut top, mut bot) = (vec![h as isize; w], vec![-1isize; w]);
    let (mut left, mut right) = (vec![w as isize; h], vec![-1isize; h]);
    for &p in &big {
        let (x, y) = (p % w, p / w);
        top[x] = top[x].min(y as isize);
        bot[x] = bot[x].max(y as isize);
        left[y] = left[y].min(x as isize);
        right[y] = right[y].max(x as isize);
    }
    // Dark print that runs off the page looks like a cover below it, but sticks out further.
    let (mut far_top, mut far_bot) = (top.clone(), bot.clone());
    for &p in &whole {
        let (x, y) = (p % w, (p / w) as isize);
        (far_top[x], far_bot[x]) = (far_top[x].min(y), far_bot[x].max(y));
    }
    let much = (0.012 * w as f64) as isize;
    for x in 0..w {
        let (t, b) = (top[x], bot[x]);
        if t <= b && t - far_top[x] > much {
            top[x] = far_top[x];
        }
        if t <= b && far_bot[x] - b > much {
            bot[x] = far_bot[x];
        }
    }
    // Print near the border must not make such a page smaller.
    let near = (0.03 * w as f64) as usize;
    let lit = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| {
        let n = ys.clone().flat_map(|y| g[y * w..][xs.clone()].iter()).filter(|&&v| v as f64 > th).count();
        fills && n * 10 > xs.len() * ys.len() * 6
    };
    let half = |v: &[isize]| percentile(&v.iter().map(|&v| v as f64).collect::<Vec<_>>(), 0.5) as usize;
    if half(&top) < near && lit(0..w, 0..near) {
        top.fill(0);
    }
    if half(&bot) > h - near && lit(0..w, h - near..h) {
        bot.fill(h as isize - 1);
    }
    if half(&left) < near && lit(0..near, 0..h) {
        left.fill(0);
    }
    if half(&right) > w - near && lit(w - near..w, 0..h) {
        right.fill(w as isize - 1);
    }
    let arms = hands(&skin, w, h);
    let hid = |y: isize, x: usize, out: isize| (-2..w as isize / 60).any(|d| (0..h as isize).contains(&(y + d * out)) && arms[(y + d * out) as usize * w + x]);
    let hid = [(0..w).map(|x| hid(top[x], x, -1)).collect(), (0..w).map(|x| hid(bot[x], x, 1)).collect()];
    let mut o = Outline { w, h, top, bot, hid, bright };
    let tall = |x: usize| (o.bot[x] - o.top[x]) as f64;
    let mut hs: Vec<f64> = (0..w).map(tall).filter(|&v| v > 0.0).collect();
    let href = percentile_mut(&mut hs, 0.7);
    let (mut x0, mut x1) = (0, w - 1);
    while x0 < w - 1 && tall(x0) < 0.6 * href {
        x0 += 1;
    }
    while x1 > x0 && tall(x1) < 0.6 * href {
        x1 -= 1;
    }
    if x1 - x0 < w / 10 {
        return Err(NO_PAGE.into());
    }
    // Side edges, from rows in the middle of the page.
    let middle = |v: &[isize]| percentile(&v[x0..=x1].iter().map(|&v| v as f64).collect::<Vec<_>>(), 0.5) as isize;
    let (y0, y1) = (middle(&o.top), middle(&o.bot));
    let fit_side = |v: &[isize], def: usize, out: isize| {
        let seen: Vec<(isize, isize)> = (y0 + (y1 - y0) / 12..y1 - (y1 - y0) / 12).map(|y| (y, v[y as usize])).filter(|p| p.1 >= 0 && p.1 < w as isize).collect();
        if seen.len() < 10 {
            return Edge(def as f64, 0.0);
        }
        // Where a hand lies across the side, the paper seems to begin behind it and its shadow.
        let wide = |&&(y, x): &&(isize, isize)| {
            let run = (2..w as isize / 25).map(|k| x + k * out).filter(|x| (0..w as isize).contains(x));
            let (n, hit) = run.fold((0, 0), |(n, k), x| (n + 1, k + skin[y as usize * w + x as usize] as i32));
            n > 0 && hit * 10 > n * 8
        };
        let rows = if seen.iter().filter(wide).count() * 10 > seen.len() { straightest(&seen) } else { seen };
        let line = |rows: &[(isize, isize)]| {
            let (t, y): (Vec<f64>, Vec<f64>) = rows.iter().map(|&(y, x)| (y as f64 / h as f64, x as f64)).unzip();
            let c = robust_poly(&t, &y, 1, 0.7);
            Edge(c[0], c[1] / h as f64)
        };
        // Nobody lays a book down that much askew: part of the page was missed.
        Some(line(&rows)).filter(|e| e.1.abs() < 0.4).unwrap_or_else(|| line(&straightest(&rows)))
    };
    let (l, rt) = (fit_side(&left, x0, -1), fit_side(&right, x1, 1));
    let held = |e: Edge| {
        let r = w as isize / 50;
        let on = |y: isize| (-r..=r).map(|d| e.at(y as f64) as isize + d).any(|x| (0..w as isize).contains(&x) && arms[y as usize * w + x as usize]);
        (y0.max(0)..y1).filter(|&y| on(y)).count() * 50 > h
    };
    // On a stack of pages the lines tell where the open one ends, the photo tells it exactly.
    let side = |a: Edge, b: Edge, left: bool| {
        let n = w as f64;
        let brink = rel.and_then(|r| r.brink(|y| a.at(y * n) / n, |y| b.at(y * n) / n)).map(|k| Edge(k.0 * n, k.1));
        let ym = (y0 + y1) as f64 / 2.0;
        let inside = |k: &Edge| (a.at(ym) - k.at(ym)) * if left { -1.0 } else { 1.0 } > 0.004 * n;
        if let Some(k) = brink.filter(inside) {
            let (ya, yb) = (y0 as f64 + 0.15 * (y1 - y0) as f64, y1 as f64 - 0.15 * (y1 - y0) as f64);
            let (s, _, is) = seam(m, &o, k, ya, yb, 0.006, |d| 0.6 * d.abs());
            if is > 4.0 {
                return (s, None);
            }
        }
        own_side(&g, &o, rel, a, b, left, held(a))
    };
    let mut both = par::map(2, |k| if k == 0 { side(l, rt, true) } else { side(rt, l, false) }).into_iter();
    let ((l, bent_l), (rt, bent_r)) = (both.next().unwrap(), both.next().unwrap());
    // What goes on beside the page too may be the cover or another sheet below, which hardly
    // ever stick out by much.
    let near = |e: Edge, bent: &Option<Vec<Pt>>, y: f64| {
        let on = bent.iter().flatten().min_by(|a, b| (a.y * w as f64 - y).abs().total_cmp(&(b.y * w as f64 - y).abs()));
        on.map_or(e.at(y), |p| p.x * w as f64)
    };
    for (s, _, was) in bands.into_iter().filter(|b| !b.1) {
        let (Some(a), Some(b)) = (was.first(), was.last()) else { continue };
        if near(l, &bent_l, a.1 as f64) - a.0 as f64 > 0.01 * w as f64 || b.0 as f64 - near(rt, &bent_r, b.1 as f64) > 0.01 * w as f64 {
            for (x, y) in was {
                *(if s == 0 { &mut o.top[x] } else { &mut o.bot[x] }) = y;
                o.hid[s][x] = true;
            }
        }
    }
    let double = match mode {
        PageMode::Auto => {
            // How wide it is only tells what to expect: a small book may be as wide open as it is
            // tall, and a sheet may lie on its side. What makes two pages is the gutter.
            const WIDE: f64 = 1.12;
            let (n, wide) = (w as f64, (x1 - x0) as f64 / href);
            // It goes from one end of the paper to the other, which print hardly ever does.
            let runs = |e: Edge| {
                let k = 0.25 * (y1 - y0) as f64;
                let e = seam(m, &o, e, y0 as f64 + k, y1 as f64 - k, 0.03, |d| 0.04 * d.abs()).0;
                let x = clamp(e.at((y0 + y1) as f64 / 2.0), 0.0, n - 1.0) as usize;
                let (a, tall) = (o.top[x].max(0) as usize, (o.bot[x] - o.top[x]).max(0) as usize);
                let seen = |y: usize| {
                    let x = e.at(y as f64).round() as isize;
                    let at = |d: isize| &m.pix[(y * w + (x + d).clamp(0, w as isize - 1) as usize) * 3..][..3];
                    let change = |d: isize| (0..3).map(|i| (at(d - 2)[i] as i32 + at(d - 1)[i] as i32 - at(d + 1)[i] as i32 - at(d + 2)[i] as i32).abs()).max().unwrap();
                    (-2..=2).any(|d| change(d) > 16)
                };
                [(0.02, 0.1), (0.1, 0.9), (0.9, 0.98)].iter().all(|&(p, q)| {
                    let ys = a + (p * tall as f64) as usize..a + (q * tall as f64) as usize;
                    ys.clone().filter(|&y| seen(y)).count() * 10 > ys.len() * 9
                })
            };
            let straight = |v: &[isize]| {
                let (t, y): (Vec<f64>, Vec<f64>) = (x0 + w / 50..x1.saturating_sub(w / 50)).step_by(3).map(|x| (x as f64 / n, v[x] as f64)).unzip();
                let c = robust_poly(&t, &y, 1, 0.7);
                t.iter().zip(&y).filter(|p| (polyval(&c, *p.0) - p.1).abs() < 0.004 * n).count() * 10 > t.len() * 8
            };
            let rel = rel.filter(|r| r.still(x0 as f64 / n, x1 as f64 / n));
            match rel.map(|r| (r, r.spine(|y| l.at(y * n) / n, |y| rt.at(y * n) / n))) {
                Some((_, Some(e))) => wide > WIDE || wide > 0.8 && runs(Edge(e.0 * n, e.1)),
                Some((r, _)) if r.level(|y| l.at(y * n) / n, |y| rt.at(y * n) / n) => false,
                // The top and the bottom of an open book are bent.
                _ => wide > WIDE && !(straight(&o.top) && straight(&o.bot) && !runs(find_spine(&g, &o, l, rt, y0, y1))),
            }
        }
        m => m == PageMode::Double,
    };
    let make = |o: &Outline, a: Edge, b: Edge, side: Side| -> Result<Sheet, String> {
        let ym = (y0 + y1) as f64 / 2.0;
        let (a0, b0) = (a.at(ym) / w as f64, b.at(ym) / w as f64);
        // The measured slope matters most at the gutter.
        let gutter = if side == Side::Left { b0 } else { a0 };
        let rel = rel.filter(|r| r.still(a0, b0) && (side == Side::Single || r.still(gutter - 0.04, gutter + 0.04)));
        let s = rel.and_then(|r| laser_sheet(r, o, a, b, side));
        let s = s.or_else(|| outline_sheet(o, a, b, side, rel)).ok_or(NO_PAGE.to_string())?;
        // How much of the page a hand hides.
        let (mut all, mut hid) = (0, 0);
        for x in a0.min(b0).max(0.0) as usize..w {
            for y in o.top[x].max(0)..o.bot[x] {
                let inside = x as f64 > a.at(y as f64) && (x as f64) < b.at(y as f64);
                all += inside as usize;
                hid += (inside && arms[y as usize * w + x]) as usize;
            }
        }
        let line = |e: Edge| -> Vec<Pt> { [0.0, h as f64].iter().map(|&y| Pt { x: e.at(y) / w as f64, y: y / w as f64 }).collect() };
        let ends = [bent_l.clone().filter(|_| side != Side::Right).unwrap_or_else(|| line(a)), bent_r.clone().filter(|_| side != Side::Left).unwrap_or_else(|| line(b))];
        // Where the paper is seen to go on to the side of the page nearly all along, what is dark
        // there is print. A gutter has paper on both sides and proves nothing.
        let slack = 0.004 * w as f64;
        let most = |it: &mut dyn Iterator<Item = bool>| {
            let (n, k) = it.fold((0, 0), |(n, k), yes| (n + 1, k + yes as usize));
            n > 20 && k * 10 >= n * 7
        };
        let level = |line: &[Pt], seen: &[isize], hid: &[bool], out: f64| {
            most(&mut line.iter().map(|p| (clamp(p.x * w as f64, 0.0, w as f64 - 1.0) as usize, p.y * w as f64)).filter(|p| !hid[p.0]).map(|(x, y)| (seen[x] as f64 - y) * out > -slack))
        };
        let rows = (y0 + (y1 - y0) / 20).max(0) as usize..(y1 - (y1 - y0) / 20).max(0) as usize;
        let upright = |e: Edge, seen: &[isize], out: f64| most(&mut rows.clone().map(|y| seen[y] >= 0 && seen[y] < w as isize && (seen[y] as f64 - e.at(y as f64)) * out > -slack));
        let sure = [side != Side::Right && upright(a, &left, -1.0), level(&s.top, &o.top, &o.hid[0], -1.0), side != Side::Left && upright(b, &right, 1.0), level(&s.bot, &o.bot, &o.hid[1], 1.0)];
        Ok(Sheet { hand: hid * 8 > all, ends, sure, ..s })
    };
    // The outlines of the pages tell better than their corners what is printed.
    let found = |sheets: Vec<Sheet>| {
        const N: usize = 24;
        let ring = |s: &Sheet| -> Vec<Pt> {
            let at = |k: usize| k as f64 / N as f64;
            let sides = [|k| (k, 0.0), |k| (1.0, k), |k| (1.0 - k, 1.0), |k| (0.0, 1.0 - k)];
            sides.iter().flat_map(|f: &fn(f64) -> (f64, f64)| (0..N).map(|k| f(at(k)))).map(|(u, v)| s.at(u, v)).map(|p| Pt { x: p.x * w as f64, y: p.y * w as f64 }).collect()
        };
        let rings: Vec<Vec<Pt>> = sheets.iter().map(ring).collect();
        let mut hands = coloured.clone();
        let print = printed(&coloured, w, h, |x, y| rings.iter().any(|r| within(r, x, y, 0.01 * w as f64)));
        print.iter().flatten().for_each(|&i| hands[i] = false);
        // The black band around a yellow finger cot cuts its tip off.
        let near = dilate(&hands, w, h, w / 16, true);
        for c in print.iter().filter(|c| c.iter().any(|&i| near[i])) {
            let yellow = c.iter().filter(|&&i| ycc(&m.pix[i * 3..i * 3 + 3]).1 < -48.0).count();
            if yellow * 2 > c.len() {
                c.iter().for_each(|&i| hands[i] = true);
            }
        }
        Found { sheets, hands }
    };
    if !double {
        return Ok(found(vec![make(&o, l, rt, Side::Single)?]));
    }
    let n = w as f64;
    let gutter = |r: &&Relief| r.still((0.7 * x0 as f64 + 0.3 * x1 as f64) / n, (0.3 * x0 as f64 + 0.7 * x1 as f64) / n);
    let measured = rel.filter(gutter).and_then(|r| {
        let e = r.spine(|y| l.at(y * n) / n, |y| rt.at(y * n) / n)?;
        let e = Edge(e.0 * n, e.1);
        let mut ys: Vec<f64> = r.line.iter().map(|t| t.y[clamp(e.at(t.y[t.y.len() / 2]) / n * r.w as f64, 0.0, r.w as f64 - 1.0) as usize] / r.w as f64 * n).collect();
        ys.sort_by(f64::total_cmp);
        // The lines are off by some pixels, and by many only where nothing else is to be seen.
        Some(seam(m, &o, e, *ys.first()?, *ys.last()?, 0.015, |d| 0.04 * d * d).0)
    });
    let sp = measured.unwrap_or_else(|| {
        let e = find_spine(&g, &o, l, rt, y0, y1);
        // With no lines to go by the search is wider, and has to find a clear edge.
        let (ya, yb) = (y0 as f64 + 0.25 * (y1 - y0) as f64, y1 as f64 - 0.25 * (y1 - y0) as f64);
        let (s, was, is) = seam(m, &o, e, ya, yb, 0.055, |d| 0.04 * d.abs());
        if is > 20.0 && is > 1.5 * was { s } else { e }
    });
    let mut sheets = vec![make(&o, l, sp, Side::Left)?, make(&o, sp, rt, Side::Right)?];
    // The pages of a book are as tall as each other. Where one of them ends well short of the
    // other at the gutter, what was taken for its border there is print, or a hand.
    let mut o = o.clone();
    for end in [0, 1] {
        let level = |s: &Sheet| {
            let v = [&s.top, &s.bot][end];
            v[if s.side == Side::Left { v.len() - 1 - v.len() / 50 } else { v.len() / 50 }].y * n * if end == 0 { -1.0 } else { 1.0 }
        };
        let short = level(&sheets[0]) - level(&sheets[1]);
        if short.abs() < 0.009 * n {
            continue;
        }
        let (k, a, b, side) = if short < 0.0 { (0, l, sp, Side::Left) } else { (1, sp, rt, Side::Right) };
        let page: Vec<(usize, f64)> = [&sheets[k].top, &sheets[k].bot][end].iter().map(|p| (clamp(p.x * n, 0.0, n - 1.0) as usize, p.y * n)).collect();
        let v = if end == 0 { &o.top } else { &o.bot };
        let mut rest = o.clone();
        for &(x, y) in &page {
            for x in x.saturating_sub(3)..(x + 4).min(w) {
                rest.hid[end][x] |= (v[x] as f64 - y).abs() < 0.005 * n;
            }
        }
        // On a bright desk the edge of the paper may be far weaker than that of a printed band,
        // but where the other page says it is, it can still be seen.
        let mut past = o.clone();
        let mut steps = Vec::new();
        for x in page[0].0..page[page.len() - 1].0.max(page[0].0) {
            let i = page.partition_point(|p| p.0 <= x).clamp(1, page.len() - 1);
            let y = page[i].1 + short.abs() * if end == 0 { -1.0 } else { 1.0 };
            let near = (0.01 * n) as isize;
            let step = |y: isize| if y < 3 || y >= h as isize - 3 { 0 } else { (0..2).map(|d| (g[(y - 1 - d) as usize * w + x] as i32 - g[(y + 1 + d) as usize * w + x] as i32).abs()).sum::<i32>() };
            let at = (-near..=near).map(|d| y as isize + d).max_by_key(|&y| step(y)).unwrap_or(y as isize);
            steps.push(step(at) as f64);
            (if end == 0 { &mut past.top } else { &mut past.bot })[x] = at.clamp(0, h as isize - 1);
            past.hid[end][x] = false;
        }
        let seen = percentile_mut(&mut steps, 0.3);
        for new in [Some(rest), Some(past).filter(|_| bright && seen > 8.0 && short.abs() > 0.016 * n)].into_iter().flatten() {
            let Ok(s) = make(&new, a, b, side) else { continue };
            let mut both = sheets.clone();
            both[k] = s;
            let now = level(&both[0]) - level(&both[1]);
            if now.abs() < 0.4 * short.abs() {
                (sheets, o) = (both, new);
                break;
            }
        }
    }
    Ok(found(sheets))
}

/// Patches of skin colour that do not leave the page: `on` tells what belongs to it.
fn printed(skin: &[bool], w: usize, h: usize, on: impl Fn(f64, f64) -> bool) -> Vec<Vec<usize>> {
    let whole = |c: &Vec<usize>| {
        let rim = c.iter().any(|&p| p % w < 3 || p % w >= w - 3 || p / w < 3 || p / w >= h - 3);
        !rim && c.iter().step_by(3).filter(|&&p| !on((p % w) as f64, (p / w) as f64)).count() * 100 <= c.len()
    };
    components(skin, w, h).into_iter().filter(whole).collect()
}

/// Patches of skin colour that only fingers join to the rim of the photo: what is wider of a hand,
/// its palm and the arm, is that itself.
fn portraits(skin: &[bool], w: usize, h: usize) -> Vec<Vec<usize>> {
    let r = 3 * w / 100; // fingers are not as wide as 26 mm
    let wide = morph(skin, w, h, r, false);
    let palms = hands(&dilate(&wide, w, h, r, true), w, h);
    let mut own = dilate(&wide, w, h, r / 3, true);
    own.iter_mut().zip(skin).zip(&palms).for_each(|((o, &s), &p)| *o &= s && !p);
    components(&own, w, h).into_iter().filter(|c| c.len() > r * r * 3).collect()
}

/// Whether a point is inside a ring of points, or not farther from it than `near`.
fn within(ring: &[Pt], x: f64, y: f64, near: f64) -> bool {
    let mut inside = false;
    for (i, a) in ring.iter().enumerate() {
        let b = ring[(i + 1) % ring.len()];
        if (a.y > y) != (b.y > y) && x < a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y) {
            inside = !inside;
        }
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let k = clamp(((x - a.x) * dx + (y - a.y) * dy) / (dx * dx + dy * dy).max(1e-9), 0.0, 1.0);
        if hypot(a.x + k * dx - x, a.y + k * dy - y) <= near {
            return true;
        }
    }
    inside
}

/// Skin that reaches into the picture from outside, as an arm does and no printed picture.
fn hands(skin: &[bool], w: usize, h: usize) -> Vec<bool> {
    let mut o = vec![false; w * h];
    for c in components(skin, w, h) {
        let rim = c.iter().filter(|&&p| p % w < 3 || p % w >= w - 3 || p / w < 3 || p / w >= h - 3).count();
        // More than that is a desk of such a colour.
        if rim > w / 40 && rim < 3 * (w + h) / 2 {
            c.iter().for_each(|&p| o[p] = true);
        }
    }
    o
}

/// The rows, of (y, x), that lie on the one line most of them agree on.
fn straightest(rows: &[(isize, isize)]) -> Vec<(isize, isize)> {
    let some: Vec<_> = rows.iter().step_by((rows.len() / 40).max(1)).collect();
    let on = |a: (isize, isize), b: (isize, isize)| {
        rows.iter().copied().filter(move |&(y, x)| ((x - a.1) * (b.0 - a.0) - (b.1 - a.1) * (y - a.0)).abs() <= 3 * (b.0 - a.0).abs())
    };
    let pairs = some.iter().enumerate().flat_map(|(i, &&a)| some[i + 4.min(some.len() - i)..].iter().map(move |&&b| (a, b)));
    match pairs.max_by_key(|&(a, b)| on(a, b).count()) {
        Some((a, b)) => on(a, b).collect(),
        None => rows.to_vec(),
    }
}

/// Finds the side of the page itself where the pages below it, or the cover, stick out: the
/// innermost straight line that runs over the whole height of the paper, margins and all,
/// which nothing in print does, with only plain paper outside it. A finger may bend it: where
/// one is `held` against it, any line on a dark ground will do, which is given too.
fn own_side(g: &[u8], o: &Outline, rel: Option<&Relief>, e: Edge, far: Edge, left: bool, held: bool) -> (Edge, Option<Vec<Pt>>) {
    const ROWS: usize = 4; // taken together, against noise
    const PARTS: usize = 8;
    const ROWS_MOST: usize = 1024; // the picture is less than 1200 wide
    let (w, h) = (o.w as f64, o.h as f64);
    let wide = (far.at(h / 2.0) - e.at(h / 2.0)).abs();
    let dir = if left { 1.0 } else { -1.0 };
    let x = clamp(e.at(h / 2.0) + dir * 0.06 * wide, 0.0, w - 1.0) as usize;
    let (y0, y1) = (o.top[x].max(0) as usize, (o.bot[x] + 1).max(0) as usize);
    let n = y1.saturating_sub(y0) / ROWS;
    if n < 5 * PARTS || n > ROWS_MOST {
        return (e, None);
    }
    let reach = (0.13 * wide) as usize;
    let near = (0.008 * wide) as usize + 2;
    let at = |j: usize, k: isize| -> f64 {
        (0..ROWS).map(|r| {
            let y = y0 + j * ROWS + r;
            let x = e.at(y as f64) + dir * k as f64;
            g[y * o.w + clamp(x, 0.0, w - 1.0) as usize] as f64
        }).sum::<f64>() / ROWS as f64
    };
    // How brightness changes outwards at every distance from the known side, from a little outside.
    let out = (0.02 * wide) as isize;
    let cols = (out as usize) + reach;
    let d: Vec<Vec<f64>> = (0..n).map(|j| (-out..reach as isize + 2).map(|k| at(j, k - 1) - at(j, k + 1)).collect()).collect();
    // Whether it gets clearly darker, or brighter, there or right beside.
    let steps: Vec<u8> = d.iter().flat_map(|d| (0..cols).map(move |x| {
        let any = |sign: f64| x > 0 && d[x - 1..=x + 1].iter().any(|d| d * sign > 2.5);
        any(1.0) as u8 | (any(-1.0) as u8) << 1
    })).collect();
    let ends = [n / 200..n / 200 + 5, n - n / 200 - 5..n - n / 200];
    // How far from the known side a line with a slope and a bow is, from -1 to 1 down the page.
    let place = |k: isize, t: isize, b: isize, j: usize| {
        let u = (2 * j as isize - n as isize) as f64 / n as f64;
        k as f64 + t as f64 * u + b as f64 * (u * u - 1.0 / 3.0)
    };
    // How much of the page's height there is such a line in the picture, if it is one side.
    let along = |k: isize, t: isize, b: isize| -> Option<usize> {
        let mut seen = [0u8; ROWS_MOST];
        let mut missed = 0;
        for (j, s) in seen[..n].iter_mut().enumerate() {
            let x = place(k, t, b, j) as isize + out;
            *s = if (0..cols as isize).contains(&x) { steps[j * cols + x as usize] } else { 0 };
            missed += (*s == 0) as usize;
            if missed * 5 >= n {
                return None;
            }
        }
        let on = |sign: usize, j: usize| seen[j] >> sign & 1 > 0;
        // It gets darker there, or brighter, and may turn once: a black corner is darker
        // than the pages below, white paper is lighter.
        let mut sums = [0i32; 2];
        let total = [0, 1].map(|s| (0..n).filter(|&j| on(s, j)).count() as i32);
        let (mut all, mut from, mut turn_at) = (total[0], 0, 0);
        for j in 0..n {
            for s in [0, 1] {
                if sums[s] + total[1 - s] - sums[1 - s] > all {
                    (all, from, turn_at) = (sums[s] + total[1 - s] - sums[1 - s], s, j);
                }
            }
            [0, 1].into_iter().for_each(|s| sums[s] += on(s, j) as i32);
        }
        if total[1] > all {
            (all, from, turn_at) = (total[1], 0, 0);
        }
        let on = |j: &usize| if turn_at == 0 { on((total[1] > total[0]) as usize, *j) } else { on(if *j < turn_at { from } else { 1 - from }, *j) };
        // The frame of a picture stops short of the corners.
        let part = |p: usize| p * n / PARTS..(p + 1) * n / PARTS;
        let whole = ends.iter().all(|r| r.clone().filter(on).count() >= 3) && (0..PARTS).all(|p| part(p).filter(on).count() * 2 > part(p).len());
        (whole && all as usize * 5 > n * 4).then_some(all as usize)
    };
    // A printed frame turns at the corners, and between there and the ends of the paper is no line.
    let framed = |k: isize, t: isize, b: isize| {
        let turns = |v: &[isize], j: usize, sign: isize| {
            let x = |i: f64, y: f64| e.at(y) + dir * (place(k, t, b, j) + i);
            let start = x(0.0, (y0 + j * ROWS) as f64);
            let (xs, ys): (Vec<f64>, Vec<f64>) = (3..(0.06 * wide) as usize).map(|i| start + dir * i as f64)
                .filter(|&x| x >= 0.0 && x < w && (0..o.h as isize).contains(&v[x as usize])).map(|x| (x, v[x as usize] as f64)).unzip();
            if xs.len() < 8 {
                return false;
            }
            let end = robust_poly(&xs, &ys, 1, 0.7);
            let px = |x: f64, y: isize| g[clamp(y as f64, 0.0, h - 1.0) as usize * o.w + clamp(x, 0.0, w - 1.0) as usize] as f64;
            let across = |q: isize| xs.iter().filter(|&&x| {
                let y = polyval(&end, x).round() as isize + sign * q;
                (px(x, y - 1) - px(x, y + 1)).abs() > 8.0
            }).count() * 10 >= xs.len() * 9;
            let Some(q) = (5..3 * k + 10).find(|&q| across(q)) else { return false };
            let before = (2..q - 1).filter(|q| {
                let y = polyval(&end, start).round() + (sign * q) as f64;
                (-1..=1).any(|i| (px(x(i as f64 - 1.0, y), y as isize) - px(x(i as f64 + 1.0, y), y as isize)).abs() > 5.0)
            }).count();
            before as isize * 3 <= q - 3
        };
        turns(&o.top, 0, 1) || turns(&o.bot, n - 1, -1)
    };
    // A coloured strip or a ruled line may run down all of the page too. But another sheet below
    // is lower, and hardly ever in line with it: its corners lie further in than the borders of
    // the page would go on to.
    let below = |k: isize, t: isize, b: isize| {
        let inward = |v: &[isize], hid: &[bool], j: usize, sign: f64| {
            let k = place(k, t, b, j);
            let x = e.at((y0 + j * ROWS) as f64) + dir * k;
            let seen = |from: f64, to: f64| -> (Vec<f64>, Vec<f64>) {
                let (a, b) = ((x + dir * from).round(), (x + dir * to).round());
                let xs = a.min(b).max(0.0) as usize..=a.max(b).clamp(0.0, w - 1.0) as usize;
                xs.filter(|&x| !hid[x] && (0..o.h as isize).contains(&v[x])).map(|x| (x as f64 / w, v[x] as f64)).unzip()
            };
            let (page, rest) = (seen(0.006 * wide, 0.05 * wide), seen(-(k - 1.0).max(0.0), -1.0));
            if page.0.len() < 10 || rest.0.len() < 3 {
                return false;
            }
            let c = robust_poly(&page.0, &page.1, 1, 0.7);
            percentile_mut(&mut rest.0.iter().zip(&rest.1).map(|(&x, y)| (y - polyval(&c, x)) * sign).collect::<Vec<_>>(), 0.5) > 0.0025 * w
        };
        let lower = || {
            let at = |y: f64| (e.at(y * w) + dir * place(k, t, b, (((y * w - y0 as f64) / ROWS as f64).max(0.0) as usize).min(n - 1))) / w;
            let mut falls = rel.map_or(Vec::new(), |r| r.falls(at, |y| far.at(y * w) / w, k as f64 / w));
            falls.sort_by(f64::total_cmp);
            let n = falls.len();
            n > 0 && falls[n / 2] + falls[(n - 1) / 2] > 0.0036
        };
        lower() || inward(&o.top, &o.hid[0], 0, 1.0) || inward(&o.bot, &o.hid[1], n - 1, -1.0)
    };
    // The innermost, and near there the clearest.
    let search = |turn: isize, bow: isize, from: isize, to: usize| {
        let mut found: Option<(isize, isize, isize, usize)> = None;
        for k in (from..to as isize).rev() {
            if found.is_some_and(|f| f.0 > k + 3) {
                break;
            }
            let lines = (-bow..=bow).flat_map(|b| (-turn..=turn).map(move |t| (t, b))).filter_map(|(t, b)| Some((t, b, along(k, t, b)?)));
            let lines: Vec<_> = lines.filter(|l| found.is_none_or(|f| l.2 > f.3)).collect();
            let close = (k as f64) < 0.02 * wide && !lines.iter().any(|l| framed(k, l.0, l.1));
            for (t, b, all) in lines {
                if found.is_none_or(|f| all > f.3) && (close || below(k, t, b)) {
                    found = Some((k, t, b, all));
                }
            }
        }
        found
    };
    let line = |k: f64, t: isize| {
        let c1 = e.1 + dir * 2.0 * t as f64 / (n * ROWS) as f64;
        let ym = (y0 + n * ROWS / 2) as f64;
        Edge(e.at(ym) + dir * k - c1 * ym, c1)
    };
    if let Some((k, t, ..)) = search((0.01 * wide) as isize, 0, near as isize, reach) {
        return (line(k as f64, t), None);
    }
    if !held {
        return (e, None);
    }
    let Some((k, t, b, _)) = search((0.02 * wide) as isize, (0.02 * wide) as isize, 0, (0.05 * wide) as usize) else { return (e, None) };
    let path = (0..n).map(|j| { let y = (y0 + j * ROWS + ROWS / 2) as f64; Pt { x: (e.at(y) + dir * place(k, t, b, j)) / w, y: y / w } }).collect();
    // The straight side takes all of it in. What lies outside the page is left out later.
    (line(k as f64 + if b < 0 { b as f64 * 2.0 / 3.0 } else { -b as f64 / 3.0 }, t), Some(path))
}

/// The gutter once more, where the lines cross it at heights `ya` to `yb`. They cannot mistake
/// it, but the photo shows better how it goes on to both ends of the page: along the straight
/// line where the picture changes the most.
/// Looks as far as `near` widths to its sides; `price` is what so many pixels cost. Tells too how
/// much the picture changed along the line before and after.
fn seam(m: &Img, o: &Outline, e: Edge, ya: f64, yb: f64, near: f64, price: impl Fn(f32) -> f32) -> (Edge, f32, f32) {
    const STEP: usize = 2;
    let w = o.w as f64;
    let near = (near * w) as isize;
    if yb - ya < 0.1 * w {
        return (e, 0.0, 0.0);
    }
    let mid = clamp(e.at((ya + yb) / 2.0), 0.0, w - 1.0) as usize;
    let (y0, y1) = (o.top[mid].max(0) as usize, (o.bot[mid] + 1).max(0) as usize);
    let rows: Vec<usize> = (y0 + (y1 - y0.min(y1)) / 50..y1.saturating_sub((y1 - y0.min(y1)) / 50)).step_by(STEP).collect();
    let far = near + (near as f64 * 2.0 * (ya - y0 as f64).max(y1 as f64 - yb).max(0.0) / (yb - ya)) as isize + 1;
    let wide = (2 * far + 1) as usize;
    // How much the picture changes across, at every distance from the known line.
    let change: Vec<f32> = rows.iter().flat_map(|&y| {
        let x0 = e.at(y as f64).round() as isize - far;
        (0..wide as isize).map(move |k| {
            let at = |d: isize| &m.pix[(y * m.w + (x0 + k + d).clamp(0, m.w as isize - 1) as usize) * 3..][..3];
            let (a, b, c, d) = (at(-2), at(-1), at(1), at(2));
            (0..3).map(|i| (a[i] as i32 + b[i] as i32 - c[i] as i32 - d[i] as i32).abs()).max().unwrap().min(60) as f32 / 2.0
        })
    }).collect();
    let score = |a: isize, b: isize| {
        let sum: f32 = rows.iter().enumerate().map(|(j, &y)| {
            let k = far as f64 + a as f64 + (b - a) as f64 * (y as f64 - ya) / (yb - ya);
            change[j * wide + clamp(k.round(), 0.0, wide as f64 - 1.0) as usize]
        }).sum();
        sum / rows.len().max(1) as f32
    };
    let (_, a, b) = (-near..=near).flat_map(|a| (-near..=near).map(move |b| (a, b))).map(|(a, b)| (score(a, b) - price(a as f32) - price(b as f32), a, b)).fold((0.0, 0, 0), |x, y| if y.0 > x.0 { y } else { x });
    let s = e.1 + (b - a) as f64 / (yb - ya);
    (Edge(e.at(ya) + a as f64 - s * ya, s), score(0, 0), score(a, b))
}

/// Where an area begins and ends in every column and row.
struct Rim {
    w: usize,
    cols: [Vec<isize>; 2],
    rows: [Vec<isize>; 2],
}

impl Rim {
    fn new(c: &[usize], w: usize, h: usize) -> Rim {
        let (mut top, mut bot, mut left, mut right) = (vec![h as isize; w], vec![-1; w], vec![w as isize; h], vec![-1; h]);
        for &p in c {
            let (x, y) = (p % w, p / w);
            top[x] = top[x].min(y as isize);
            bot[x] = bot[x].max(y as isize);
            left[y] = left[y].min(x as isize);
            right[y] = right[y].max(x as isize);
        }
        Rim { w, cols: [top, bot], rows: [left, right] }
    }

    /// Whether a strip along one side of a page is print on it: then both of its ends are in line
    /// with the page. Those of a cover or a sheet below hardly ever are.
    fn flush(&self, strip: &Rim) -> bool {
        let line = |page: &[Vec<isize>; 2], strip: &[Vec<isize>; 2]| {
            let on = |v: &[Vec<isize>; 2]| -> Vec<usize> { (0..v[0].len()).filter(|&i| v[0][i] <= v[1][i]).collect() };
            let (p, c) = (on(page), on(strip));
            let (Some(&a), Some(&b)) = (c.first(), c.last()) else { return false };
            let (Some(&p0), Some(&p1)) = (p.first(), p.last()) else { return false };
            // The part of the page next to it.
            let (gap, far) = (self.w / 200, self.w / 12);
            let next = if a + b < p0 + p1 { b + gap..(b + far).min(p1) } else { (a.saturating_sub(far)).max(p0)..a.saturating_sub(gap) };
            let off = |s: usize| {
                let (x, y): (Vec<f64>, Vec<f64>) = next.clone().filter(|&i| page[0][i] <= page[1][i]).map(|i| (i as f64 / self.w as f64, page[s][i] as f64)).unzip();
                if x.len() < 10 {
                    return f64::MAX;
                }
                let k = robust_poly(&x, &y, 1, 0.7);
                // The strip may bend with the page: its end is where it reaches the furthest.
                let sign = if s == 0 { -1 } else { 1 };
                let far = c.iter().map(|&i| strip[s][i] * sign).max().unwrap_or(0);
                let end = c.iter().filter(|&&i| far - strip[s][i] * sign <= self.w as isize / 300);
                let mut off: Vec<f64> = end.map(|&i| (strip[s][i] as f64 - polyval(&k, i as f64 / self.w as f64)).abs()).collect();
                if off.len() > gap / 2 { percentile_mut(&mut off, 0.5) / self.w as f64 } else { f64::MAX }
            };
            next.len() > far / 2 && b - a > gap && {
                let (a, b) = (off(0), off(1));
                a.min(b) < 0.0025 && a.max(b) < 0.01
            }
        };
        line(&self.cols, &strip.cols) || line(&self.rows, &strip.rows)
    }
}

/// Looks for the gutter: a shaded valley that also pinches the page outline.
fn find_spine(g: &[u8], o: &Outline, l: Edge, r: Edge, y0: isize, y1: isize) -> Edge {
    let w = o.w as isize;
    let ym = (y0 + y1) as f64 / 2.0;
    let (a, b) = (l.at(ym), r.at(ym));
    let xa = ((a + (b - a) * 0.33) as isize).clamp(0, w - 1);
    let xb = ((a + (b - a) * 0.67) as isize).clamp(xa, w - 1);
    let find = |ya: isize, yb: isize, lo: isize, hi: isize| -> f64 {
        let n = (hi - lo + 1).max(1) as usize;
        let v = par::map(n, |i| {
            let mut col: Vec<f64> = (ya..yb).step_by(2).map(|y| g[(y * w + lo) as usize + i] as f64).collect();
            percentile_mut(&mut col, 0.75) // paper brightness, ignoring ink
        });
        // Valley depth relative to the surroundings on both sides.
        let k = (((b - a) / 18.0) as usize).max(6);
        let (mut best, mut bx) = (-1e9, (lo + n as isize / 2) as f64);
        for i in 0..n {
            let (ls, rs) = (&v[i.saturating_sub(k)..i], &v[i + 1..(i + k + 1).min(n)]);
            if ls.len() < k / 2 || rs.len() < k / 2 {
                continue;
            }
            let x = lo + i as isize;
            let depth = percentile(ls, 0.8).min(percentile(rs, 0.8)) - v[i];
            let ki = k as isize;
            let mut pinch = 0.0;
            if x - ki >= 0 && x + ki < w {
                let hgt = |x: isize| (o.bot[x as usize] - o.top[x as usize]) as f64;
                pinch = hgt(x - ki).min(hgt(x + ki)) - hgt(x);
            }
            let u = (x as f64 - (a + b) / 2.0) / (b - a);
            let s = depth + 1.5 * pinch - 60.0 * u * u;
            if s > best {
                (best, bx) = (s, x as f64);
            }
        }
        bx
    };
    let mid = find(y0 + (y1 - y0) / 10, y1 - (y1 - y0) / 10, xa, xb);
    let k = (((b - a) / 40.0) as isize).max(4);
    let (lo, hi) = (xa.max(mid as isize - k), xb.min(mid as isize + k));
    let q = (y1 - y0) / 3;
    let (u, d) = (find(y0 + q / 5, y0 + q, lo, hi), find(y1 - q, y1 - q / 5, lo, hi));
    let (yu, yd) = (y0 as f64 + 0.6 * q as f64, y1 as f64 - 0.6 * q as f64);
    if (u - d).abs() > k as f64 {
        return Edge(mid, 0.0);
    }
    let s = (d - u) / (yd - yu);
    Edge((u + d) / 2.0 - s * (yu + yd) / 2.0, s)
}

/// Fits a page edge, and falls back to simpler shapes when the edge is not a believable page
/// outline (full-frame pages, clutter, heavy shadow).
fn outline(t: &[f64], y: &[f64]) -> Vec<f64> {
    let n = t.len() as f64;
    let mut c = Vec::new();
    for d in [5, 3, 1] {
        c = robust_poly(t, y, d, 0.7);
        let (mut inside, mut lo, mut hi) = (0, f64::INFINITY, f64::NEG_INFINITY);
        let tol = 1.5 + 0.004 * n;
        for i in 0..t.len() {
            let mut v = polyval(&c, t[i]);
            inside += ((v - y[i]).abs() < tol) as usize;
            v -= c[1] * t[i]; // tilt is fine, bending is suspicious
            (lo, hi) = (lo.min(v), hi.max(v));
        }
        if inside as f64 > 0.6 * n && hi - lo < 0.16 * n {
            return c;
        }
    }
    if c[1].abs() > 0.06 * n {
        return vec![percentile(y, 0.5), 0.0];
    }
    c
}

/// Reconstructs a page from its outline, with measured distances where a line crosses it.
fn outline_sheet(o: &Outline, l: Edge, r: Edge, side: Side, rel: Option<&Relief>) -> Option<Sheet> {
    let (wf, hf) = (o.w as f64, o.h as f64);
    let (xa, xb) = (l.at(0.0).max(l.at(hf)), r.at(0.0).min(r.at(hf)));
    if !(xb - xa >= wf / 16.0) {
        return None;
    }
    let (mid, half) = ((xa + xb) / 2.0, (xb - xa) / 2.0);
    let xs = (xa as isize + 2).max(0)..=(xb as isize - 2).min(o.w as isize - 1);
    let xs: Vec<usize> = xs.map(|x| x as usize).filter(|&x| o.bot[x] > o.top[x]).collect();
    if xs.len() < 16 {
        return None;
    }
    // Nothing is known of the paper below a hand. Where one hides an end it goes on straight.
    // But the shadows on a warm desk have the colour of skin themselves.
    let fit = |v: &[isize], hid: &[bool], off: f64| {
        let at = |x: usize| (x as f64 - mid) / half;
        let clear: Vec<usize> = xs.iter().copied().filter(|&x| !hid[x]).collect();
        if o.bright || clear.len() < 16 || clear.len() * 10 < xs.len() {
            let (t, y): (Vec<f64>, Vec<f64>) = xs.iter().map(|&x| (at(x), v[x] as f64 + off)).unzip();
            return outline(&t, &y);
        }
        let (mut t, mut y): (Vec<f64>, Vec<f64>) = clear.iter().map(|&x| (at(x), v[x] as f64 + off)).unzip();
        let part = (t.len() / 4).max(8);
        let ends = [robust_poly(&t[..part], &y[..part], 1, 0.7), robust_poly(&t[t.len() - part..], &y[t.len() - part..], 1, 0.7)];
        for &x in xs.iter().filter(|&&x| x < clear[0] || x > clear[clear.len() - 1]) {
            t.push(at(x));
            y.push(polyval(&ends[(x > clear[0]) as usize], at(x)));
        }
        outline(&t, &y)
    };
    let (ct, cb) = (fit(&o.top, &o.hid[0], 0.0), fit(&o.bot, &o.hid[1], 1.0));
    let ev = |c: &[f64], x: f64| polyval(c, clamp((x - mid) / half, -1.02, 1.02));
    // Corners: intersect side lines with the curves.
    let corner = |e: Edge, c: &[f64]| {
        let mut x = e.at(polyval(c, 0.0));
        for _ in 0..4 {
            x = e.at(ev(c, x));
        }
        x
    };
    let (lt, rtp, lb, rb) = (corner(l, &ct), corner(r, &ct), corner(l, &cb), corner(r, &cb));
    const N: usize = 1024;
    let along = |c: &[f64], a: f64, b: f64| -> Vec<Pt> {
        (0..=N).map(|i| a + (b - a) * (i as f64 / N as f64)).map(|x| Pt { x, y: ev(c, x) }).collect()
    };
    let (mut tp, mut bp) = (along(&ct, lt, rtp), along(&cb, lb, rb));
    let mut hh: Vec<f64> = tp.iter().zip(&bp).map(|(a, b)| hypot(b.x - a.x, b.y - a.y)).collect();
    let mut hmin = hh.iter().copied().fold(f64::INFINITY, f64::min);
    let hmax = hh.iter().copied().fold(0.0, f64::max);
    if !(hmin >= hf / 20.0) {
        return None;
    }
    // Distance of each column from the camera, relative to the farthest one: measured by the
    // laser where possible, otherwise inferred from how large the column appears.
    let mut q: Vec<f64> = hh.iter().map(|h| hmin / h).collect();
    let mut laser = false;
    let seen = rel.map(|rel| {
        let unit = |p: Pt| Pt { x: p.x / wf, y: p.y / wf };
        (0..=N).map(|i| rel.column(unit(tp[i]), unit(bp[i]))).collect::<Vec<_>>()
    });
    if let Some(seen) = seen.filter(|s| s.iter().filter(|v| v.1).count() > N * 6 / 10) {
        laser = true;
        let mut z: Vec<f64> = seen.iter().map(|v| v.0).collect();
        // At the outer edge the line drops to the desk; continue the paper's own slope.
        const M: usize = N / 40;
        const K: usize = N / 12;
        if side != Side::Right {
            let d = (z[M] - z[M + K]) / K as f64;
            for i in 0..M {
                z[i] = z[M] + d * (M - i) as f64;
            }
        }
        if side != Side::Left {
            let d = (z[N - M] - z[N - M - K]) / K as f64;
            for i in 0..M {
                z[N - i] = z[N - M] + d * (M - i) as f64;
            }
        }
        let far = z.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        // Where the page runs out of view its visible border is the picture's, not the
        // paper's: follow a level line on the paper instead.
        let cy = hf / 2.0;
        let level = |v: &[Pt]| percentile(&v.iter().map(|p| p.y).collect::<Vec<_>>(), 0.5);
        let (cut_t, cut_b) = (level(&tp) < 3.0, level(&bp) > hf - 3.0);
        let up = (0..=N).map(|i| (tp[i].y - cy) * z[i]).fold(f64::NEG_INFINITY, f64::max);
        let dn = (0..=N).map(|i| (bp[i].y - cy) * z[i]).fold(f64::INFINITY, f64::min);
        for i in 0..=N {
            if cut_t {
                tp[i].y = cy + up / z[i];
            }
            if cut_b {
                bp[i].y = cy + dn / z[i];
            }
            hh[i] = hypot(bp[i].x - tp[i].x, bp[i].y - tp[i].y);
            q[i] = z[i] / far;
        }
        let mut flat: Vec<f64> = hh.iter().zip(&q).map(|(h, q)| h * q).collect();
        hmin = percentile_mut(&mut flat, 0.5); // every column is equally tall on real paper
    }
    // Integrate true surface length.
    let (f, cx) = (FOCAL_RATIO * wf, wf / 2.0);
    let mut arc = vec![0.0; N + 1];
    let (mut px, mut pz) = (0.0, 0.0);
    for i in 0..=N {
        let (x, z) = (((tp[i].x + bp[i].x) / 2.0 - cx) * q[i], f * (1.0 - q[i]));
        if i > 0 {
            arc[i] = arc[i - 1] + hypot(x - px, z - pz);
        }
        (px, pz) = (x, z);
    }
    let sc = 1.0 / wf;
    let unit = |p: Pt| Pt { x: p.x * sc, y: p.y * sc };
    let (mut top, mut bot) = (Vec::with_capacity(SHEET_COLS), Vec::with_capacity(SHEET_COLS));
    let mut j = 0;
    for i in 0..SHEET_COLS {
        let a = arc[N] * i as f64 / (SHEET_COLS - 1) as f64;
        while j < N - 1 && arc[j + 1] < a {
            j += 1;
        }
        let k = clamp((a - arc[j]) / (arc[j + 1] - arc[j]).max(1e-9), 0.0, 1.0);
        top.push(unit(tp[j].to(tp[j + 1], k)));
        bot.push(unit(bp[j].to(bp[j + 1], k)));
    }
    let mag = (1.0 + hmax / hmin) / 2.0; // keep close to native sampling density
    Some(Sheet { top, bot, mid: None, w: arc[N] * mag * sc, h: hmin * mag * sc, side, shift: None, laser, lean: None, scale: None, hand: false, deep: None, ends: [Vec::new(), Vec::new()], sure: [false; 4] })
}

impl Sheet {
    /// Whether a place in the photo lies on the page.
    pub fn holds(&self, x: f64, y: f64) -> bool {
        let edge = |k: usize| {
            let (a, c) = (self.top[k], self.bot[k]);
            (a.x + (c.x - a.x) * ((y - a.y) / (c.y - a.y)), a.y, c.y)
        };
        let (l, t0, b0) = edge(0);
        let (r, t1, b1) = edge(self.top.len() - 1);
        x > l && x < r && y > t0.min(t1) && y < b0.max(b1)
    }

    /// Maps page coordinates (u right, v down, both 0..1) to source fractions.
    pub fn at(&self, u: f64, v: f64) -> Pt {
        let u = match &self.lean {
            Some(g) => u + bilerp(g, u, v),
            None => u,
        };
        let v = match &self.shift {
            Some(g) => v + bilerp(g, u, v),
            None => v,
        };
        let f = clamp(u, -0.02, 1.02) * (SHEET_COLS - 1) as f64;
        let i = (f.max(0.0) as usize).min(SHEET_COLS - 2);
        let k = f - i as f64;
        let (t, b) = (self.top[i].to(self.top[i + 1], k), self.bot[i].to(self.bot[i + 1], k));
        if let Some(mid) = &self.mid {
            let m = mid[i].to(mid[i + 1], k);
            let (p, q, r) = ((1.0 - v) * (1.0 - 2.0 * v), 4.0 * v * (1.0 - v), v * (2.0 * v - 1.0));
            return Pt { x: t.x * p + m.x * q + b.x * r, y: t.y * p + m.y * q + b.y * r };
        }
        t.to(b, v)
    }

    /// Whether the picture goes on beyond the page: at the left, top, right and bottom.
    pub fn within(&self, src: &Img) -> [bool; 4] {
        let e = src.h as f64 / src.w as f64;
        let ((a, b), (c, d)) = ((self.top[0], self.top[SHEET_COLS - 1]), (self.bot[0], self.bot[SHEET_COLS - 1]));
        [a.x.max(c.x), a.y.max(b.y), 1.0 - b.x.min(d.x), e - c.y.min(d.y)].map(|far| far > 0.01)
    }
    /// Insets the page so dark rims and stacked page edges are cut off: by these parts of its
    /// size at the left, top, right and bottom.
    pub fn trim(&mut self, f: [f64; 4]) {
        if f == [0.0; 4] {
            return;
        }
        let (keep, tall) = (1.0 - f[0] - f[2], 1.0 - f[1] - f[3]);
        let base = Sheet { shift: None, lean: None, ..self.clone() };
        let line = |v: f64| -> Vec<Pt> { (0..SHEET_COLS).map(|i| base.at(f[0] + keep * i as f64 / (SHEET_COLS - 1) as f64, v)).collect() };
        self.top = line(f[1]);
        self.bot = line(1.0 - f[3]);
        self.mid = self.mid.is_some().then(|| line((1.0 + f[1] - f[3]) / 2.0));
        let inner = |g: Grid, whole: f64| -> Grid {
            let (r, c) = (g.len(), g[0].len());
            let cell = |j: usize, i: usize| bilerp(&g, f[0] + keep * i as f64 / (c - 1) as f64, f[1] + tall * j as f64 / (r - 1) as f64) / whole;
            (0..r).map(|j| (0..c).map(|i| cell(j, i)).collect()).collect()
        };
        self.deep = self.deep.take().map(|d| (0..SHEET_COLS).map(|i| lerp(&d, f[0] * (SHEET_COLS - 1) as f64 + keep * i as f64)).collect());
        self.shift = self.shift.take().map(|g| inner(g, tall));
        self.lean = self.lean.take().map(|g| inner(g, keep));
        self.w *= keep;
        self.h *= tall;
    }
}

pub fn bilerp(g: &Grid, u: f64, v: f64) -> f64 {
    let (r, c) = (g.len(), g[0].len());
    let (x, y) = (clamp(u, 0.0, 1.0) * (c - 1) as f64, clamp(v, 0.0, 1.0) * (r - 1) as f64);
    let (i, j) = ((x as usize).min(c.max(2) - 2), (y as usize).min(r.max(2) - 2));
    let (fx, fy) = (x - i as f64, y - j as f64);
    let (i2, j2) = ((i + 1).min(c - 1), (j + 1).min(r - 1));
    (g[j][i] * (1.0 - fx) + g[j][i2] * fx) * (1.0 - fy) + (g[j2][i] * (1.0 - fx) + g[j2][i2] * fx) * fy
}
