use super::blur::{motion, Motion};
use super::img::{brighter, clamp, darkness, percentile_mut, polyval, robust_poly, shrink, Img, FINE};
use super::layout::{skin_mask, Edge, Pt, FOCAL_RATIO};
use crate::{jpeg, par};

/// The scanner projects three horizontal red lines. A point nearer the camera moves its line
/// up the image, so each line is a direct cross-section of the book's surface.
///
/// This is a typical ET26 Pro, for pictures that come without the scanner's own calibration.
/// `base` is the laser-to-camera distance divided by the camera height.
pub struct Line {
    pub y: f64, // on the bare desk at the left image edge, in image widths
    pub slope: f64,
    pub bow: f64,
    pub base: f64,
}
pub const LINES: [Line; 3] = [
    Line { y: 0.2126, slope: 0.0087, bow: -0.0150, base: 0.690 },
    Line { y: 0.3460, slope: 0.0098, bow: -0.0254, base: 0.725 },
    Line { y: 0.4658, slope: 0.0107, bow: -0.0231, base: 0.637 }, // only falls on larger surfaces
];
impl Line {
    /// Where the line falls on the desk.
    pub fn home(&self, x: f64) -> f64 {
        self.y + self.slope * x + self.bow * ((x - 0.5) * (x - 0.5) - 0.08)
    }
}

/// Camera height in the maker's calibration, and how far the desk lies below its zero, in mm.
pub const CAMERA: f64 = 351.5;
pub const DROP: f64 = 15.5;
/// True heights above the desk for one that the maker's formula gives, for each line. Fitted to
/// the text of 90 captures of three books, each of which alone gives the same: only so is print
/// as level in the middle of a page as at its ends, and a page equally tall over its width.
const GAIN: [f64; 3] = [1.05, 1.0, 0.95];
/// How long the same paper reads along each line with that formula. Measured on print that stands
/// upright beside the gutter, on one scanner; other books give nearly the same.
const LONG: [f64; 3] = [0.9954, 0.9975, 1.0071];

/// How lines on the picture translate to heights on one particular scanner.
#[derive(Default)]
pub struct Rig {
    /// Measured by the maker for the first and the last line; the middle one has none.
    maker: Option<[[f64; 10]; 2]>,
    /// How far this scanner's lines lie from the typical place: in the middle, and per width.
    off: [(f64, f64); 3],
}

impl Rig {
    /// Reads the calibration stored in the scanner. Anything implausible gives a typical one.
    pub fn new(blob: &[u8]) -> Rig {
        Rig::read(blob).unwrap_or_default()
    }

    #[cfg(test)]
    pub fn calibrated(&self) -> bool {
        self.maker.is_some()
    }

    fn read(blob: &[u8]) -> Option<Rig> {
        let at = |i: usize| Some(f32::from_le_bytes(blob.get(i * 4..i * 4 + 4)?.try_into().ok()?) as f64);
        if !(2015.0..2100.0).contains(&at(1)?) {
            return None; // it begins with a version and the date of measurement
        }
        let mut c = [[0.0; 10]; 2];
        for (c, from) in c.iter_mut().zip([8, 28]) {
            for (i, c) in c.iter_mut().enumerate() {
                *c = at(from + i)?;
            }
        }
        let mut off = [(0.0, 0.0); 3];
        for (k, c) in [(0, &c[0]), (2, &c[1])] {
            let miss = |x: f64| {
                let home = LINES[k].home(x);
                let steps = (-60..=60).map(|i| home + i as f64 * 0.0005);
                let y = steps.min_by(|a, b| (rise(c, x, *a) + DROP).abs().total_cmp(&(rise(c, x, *b) + DROP).abs())).unwrap();
                let real = (rise(c, x, y) + DROP).abs() < 0.5 && (0..8).all(|i| rise(c, x, y - 0.01 * i as f64) + 1.0 < rise(c, x, y - 0.01 * (i + 1) as f64));
                real.then_some(y - home)
            };
            let (l, m, r) = (miss(0.1)?, miss(0.5)?, miss(0.9)?);
            off[k] = ((l + m + r) / 3.0, (r - l) / 0.8);
        }
        off[1] = ((off[0].0 + off[2].0) / 2.0, (off[0].1 + off[2].1) / 2.0);
        Some(Rig { maker: Some(c), off })
    }

    /// Where line k falls on the desk.
    pub fn home(&self, k: usize, x: f64) -> f64 {
        LINES[k].home(x) + self.off[k].0 + self.off[k].1 * (x - 0.5)
    }

    /// How long the same paper reads along each line, where that is known.
    pub fn long(&self) -> Option<[f64; 3]> {
        self.maker.map(|_| LONG)
    }

    /// Distance from the camera of whatever shows line k at a point of the picture (desk = 1).
    pub fn depth(&self, k: usize, x: f64, y: f64) -> f64 {
        match &self.maker {
            Some(c) if k != 1 => 1.0 - GAIN[k] * (rise(&c[k / 2], x, y) + DROP) / (CAMERA + DROP),
            _ => 1.0 / (1.0 + (self.home(k, x) - y) / (FOCAL_RATIO * LINES[k].base)),
        }
    }
}

/// What the ten coefficients of a line mean: height in mm above the zero of the calibration, from a
/// point in image widths.
fn rise(c: &[f64; 10], x: f64, y: f64) -> f64 {
    let (px, line) = (x * 2.0 - 1.0, y * 1536.0);
    let py = line / 576.0 - 1.0;
    (py * (c[0] * px + c[1]) + c[2] * px + c[3]) * (c[4] * line + c[5]) + px * px * (c[6] * px + c[7]) + py * py * (c[8] * py + c[9])
}

/// One measured line across the picture.
pub struct Trace {
    pub y: Vec<f64>,     // position in pixels
    pub depth: Vec<f64>, // distance from the camera (desk = 1)
    pub ok: Vec<bool>,
}

/// The measured surface.
pub struct Relief {
    pub w: usize,
    pub line: Vec<Trace>,
    pub moved: Vec<bool>, // columns of the picture, in equal parts, where the paper did not lie still
    pub long: Option<[f64; 3]>, // see `Rig::long`
}

/// Measures the red lines. `photo` is the matching ordinary picture, used to cancel red ink
/// and warm paper.
pub fn read(m: &Img, photo: &Img, rig: &Rig) -> (Option<Relief>, Option<Motion>) {
    if (photo.h as f64 / photo.w as f64 - m.h as f64 / m.w as f64).abs() > 0.01 {
        return (None, None);
    }
    let small = shrink(photo, m.w);
    let plain = small.as_ref().unwrap_or(photo);
    // In a dark photo the lines are dark as well, and `motion` would take them for print. Following
    // them needs no more light: that would only bring out the noise on coloured print.
    let k = darkness(plain, 200.0).min(4.0);
    let motion = if k > 1.1 { motion(&brighter(m, k), &brighter(plain, k)) } else { motion(m, plain) };
    let mut rel = measure(m, plain, rig);
    if let (Some(r), Some(m)) = (&mut rel, &motion) {
        r.moved.clone_from(&m.moved);
    }
    (rel, motion)
}

/// Returns None when there is no usable laser image.
pub fn decode(jpg: &[u8]) -> Option<Img> {
    let (pix, w, h) = jpeg::decode(jpg, 1).ok()?;
    (400..=4000).contains(&w).then_some(Img { w, h, pix })
}

pub fn measure(m: &Img, plain: &Img, rig: &Rig) -> Option<Relief> {
    let (w, h) = (m.w, m.h);
    let same = plain.w == w;
    let redness = |p: &[u8]| p[0] as f32 - (p[1] as f32 + p[2] as f32) / 2.0;
    let mut red = vec![0f32; w * h];
    par::rows_mut(&mut red, w, |y0, out| {
        for (k, o) in out.iter_mut().enumerate() {
            let (x, y) = (k % w, y0 + k / w);
            // The photo may be a pixel off, so subtract the reddest neighbour.
            let mut q = 0f32;
            if same {
                for yy in y.saturating_sub(1)..(y + 2).min(plain.h) {
                    q = q.max(redness(plain.at(x, yy)));
                }
            }
            *o = (redness(m.at(x, y)) - q).max(0.0);
        }
    });
    let skin = skin_mask(plain); // a line across a finger says nothing about the paper
    let wf = w as f64;
    let bands = Bands::new(&red, w, h, |k, x| rig.home(k, (x as f64 + 0.5) / wf) * wf);
    let line = par::map(LINES.len(), |k| {
        let (mut y, mut ok, cuts) = track(&red, w, h, |x| bands.of(k, x), |x, y| bands.owns(k, x, y));
        centre(m, &mut y, &ok);
        let depth: Vec<f64> = (0..w)
            .map(|x| {
                let yi = y[x] as usize;
                if same && ok[x] && yi < plain.h && (skin[yi * w + x] || skin[yi.saturating_sub(6) * w + x]) {
                    ok[x] = false;
                }
                rig.depth(k, (x as f64 + 0.5) / wf, y[x] / wf)
            })
            .collect();
        // What lies on the two sides of a cliff has nothing to do with each other. The paper on
        // the two sides of a finger does.
        let seen = |a: usize, b: usize| ok[a..b].contains(&true);
        let ends: Vec<usize> = [0].into_iter().chain(cuts).chain([w]).collect();
        let (mut smoothed, mut from) = (Vec::with_capacity(w), 0);
        for e in ends.windows(3).filter(|e| seen(e[0], e[1]) && seen(e[1], e[2])) {
            smoothed.extend(smooth(&depth[from..e[1]], &ok[from..e[1]], w));
            from = e[1];
        }
        smoothed.extend(smooth(&depth[from..], &ok[from..], w));
        Trace { depth: smoothed, y, ok }
    });
    let good: usize = line.iter().map(|t| t.ok.iter().filter(|&&o| o).count()).sum();
    (good >= w / 3).then_some(Relief { w, line, moved: Vec::new(), long: rig.long() })
}

/// Where to look for each line: anything up to about 7 cm above the desk.
struct Bands {
    w: usize,
    h: usize,
    home: [Vec<isize>; 3],
    seen: [Vec<f32>; 3], // how much light the other lines show at the same height, in blocks
}

impl Bands {
    const BLOCK: usize = 16;

    fn new(red: &[f32], w: usize, h: usize, home: impl Fn(usize, usize) -> f64) -> Bands {
        let mut b = Bands { w, h, home: std::array::from_fn(|k| (0..w).map(|x| home(k, x) as isize).collect()), seen: Default::default() };
        let (cols, rows) = (w.div_ceil(Self::BLOCK), b.up().unsigned_abs() / Self::BLOCK + 3);
        let light: [Vec<f32>; 3] = std::array::from_fn(|k| {
            let mut v = vec![0f32; cols * rows];
            for x in 0..w {
                let mut top = vec![0f32; rows];
                let (from, to) = b.of(k, x);
                (from..=to).for_each(|y| top[b.level(k, x, y)] = top[b.level(k, x, y)].max(red[y * w + x]));
                top.iter().enumerate().for_each(|(r, t)| v[r * cols + x / Self::BLOCK] += t.min(60.0) / Self::BLOCK as f32);
            }
            v
        });
        let near = |j: usize, i: usize| {
            let (r, c) = ((i / cols) as isize, (i % cols) as isize);
            let at = |r: isize, c: isize| if (0..rows as isize).contains(&r) && (0..cols as isize).contains(&c) { light[j][r as usize * cols + c as usize] } else { 0.0 };
            (r - 1..=r + 1).map(|r| at(r, c).max(at(r, c - 1) / 2.0).max(at(r, c + 1) / 2.0)).fold(0.0, f32::max)
        };
        b.seen = std::array::from_fn(|k| (0..cols * rows).map(|i| (0..3).filter(|&j| j != k).map(|j| near(j, i)).sum()).collect());
        b
    }

    fn up(&self) -> isize {
        (0.125 * self.w as f64) as isize
    }
    fn down(&self) -> isize {
        (0.012 * self.w as f64) as isize
    }
    fn of(&self, k: usize, x: usize) -> (usize, usize) {
        let c = self.home[k][x];
        ((c - self.up()).max(0) as usize, (c + self.down()).min(self.h as isize - 1) as usize)
    }
    fn level(&self, k: usize, x: usize, y: usize) -> usize {
        (self.home[k][x] + self.down() - y as isize).max(0) as usize / Self::BLOCK
    }

    /// Light in the bands of two lines is that of the upper one low down, or of the lower one high
    /// up. Whatever lies there, the other lines fall on it, too.
    fn owns(&self, k: usize, x: usize, y: usize) -> bool {
        let seen = |k: usize| self.seen[k][self.level(k, x, y) * self.w.div_ceil(Self::BLOCK) + x / Self::BLOCK];
        [k.wrapping_sub(1), k + 1].into_iter().filter(|&j| j < 3 && { let (a, b) = self.of(j, x); a <= y && y <= b }).all(|j| seen(k) + 2.0 > seen(j))
    }
}

/// Finds the best path through a band, then refines it below one pixel. It is continuous but for
/// cliffs, such as the sides of a thick book on a desk; also returns where these are.
fn track(red: &[f32], w: usize, h: usize, band: impl Fn(usize) -> (usize, usize), owns: impl Fn(usize, usize) -> bool) -> (Vec<f64>, Vec<bool>, Vec<usize>) {
    const STEP: usize = 3;
    const REACH: isize = 9; // steep paper near the spine
    const CLIFF: f32 = 200.0;
    let n = w / STEP;
    let (a0, b0) = band(0);
    let size = (b0 + 1).saturating_sub(a0);
    let (mut ys, mut ok) = (vec![0.0; w], vec![false; w]);
    if size == 0 || n == 0 {
        return (ys, ok, Vec::new());
    }
    // Brightness of a 3x3 cell.
    let at = |c: usize, s: usize| {
        let x = c * STEP + 1;
        let y = band(x).0 + s;
        if !owns(x, y) {
            return 0.0;
        }
        let mut v = 0f32;
        for yy in y.saturating_sub(1)..=(y + 1).min(h - 1) {
            for xx in x - 1..=(x + 1).min(w - 1) {
                v += red[yy * w + xx];
            }
        }
        (v / 9.0).min(60.0)
    };
    let (mut cost, mut next) = (vec![0f32; size], vec![0f32; size]);
    let mut from = vec![0i16; n * size];
    let (mut best, mut way) = (vec![0f32; size], vec![0i32; size]);
    for c in 0..n {
        best.fill(-1e30);
        way.fill(0);
        for d in -REACH..=REACH {
            let (a, b) = ((-d).max(0) as usize, (size as isize - d.max(0)).max(0) as usize);
            let before = &cost[(a as isize + d) as usize..];
            for ((best, way), v) in best[a..b.max(a)].iter_mut().zip(&mut way[a..b.max(a)]).zip(before) {
                let v = v - 1.2 * d.abs() as f32;
                let more = v > *best;
                *best = if more { v } else { *best };
                *way = if more { d as i32 } else { *way };
            }
        }
        let top = (0..size).max_by(|&a, &b| cost[a].total_cmp(&cost[b])).unwrap();
        for s in 0..size {
            let fall = cost[top] - CLIFF > best[s];
            next[s] = at(c, s) + if fall { cost[top] - CLIFF } else { best[s] };
            from[c * size + s] = if fall { top as i16 } else { (s as i32 + way[s]) as i16 };
        }
        std::mem::swap(&mut cost, &mut next);
    }
    let mut s = 0;
    for i in 0..size {
        if cost[i] > cost[s] {
            s = i;
        }
    }
    let mut path = vec![0; n];
    for c in (0..n).rev() {
        path[c] = s;
        s = from[c * size + s] as usize;
    }
    let cuts = (1..n).filter(|&c| path[c].abs_diff(path[c - 1]) > REACH as usize).map(|c| c * STEP).collect();
    for x in 0..w {
        let c = (x / STEP).min(n - 1);
        let y = band(c * STEP + 1).0 + path[c];
        let (mut sum, mut mom, mut bg) = (0.0, 0.0, 0.0);
        for yy in y.saturating_sub(3)..=(y + 3).min(h - 1) {
            let v = red[yy * w + x] as f64;
            sum += v;
            mom += v * yy as f64;
        }
        for d in [-9, -8, -7, 7, 8, 9] {
            let yy = y as isize + d;
            if yy >= 0 && (yy as usize) < h {
                bg += red[yy as usize * w + x] as f64 / 6.0;
            }
        }
        ys[x] = y as f64;
        if sum > 40.0 && sum / 7.0 > 2.5 * bg + 3.0 {
            (ys[x], ok[x]) = (mom / sum, true);
        }
    }
    (ys, ok, cuts)
}

/// Moves the found places onto the light itself. In the picture the middle of a line is burnt out
/// to white, between two bands of red that are as bright as whatever they lie on. Where the
/// middle does not show, on dark print, the bands are off by as much as elsewhere on the line.
fn centre(m: &Img, ys: &mut [f64], ok: &[bool]) {
    let core = |x: usize| -> Option<f64> {
        let y = ys[x].round() as usize;
        if !ok[x] || y < 7 || y + 7 >= m.h {
            return None;
        }
        let c: [f64; 15] = std::array::from_fn(|i| {
            let p = m.at(x, y - 7 + i);
            (p[1] as f64 + p[2] as f64) / 2.0
        });
        let i = (4..=10).max_by(|&a, &b| c[a].total_cmp(&c[b]))?;
        let from = (i - 4..i).rev().min_by(|&a, &b| c[a].total_cmp(&c[b]))?;
        let to = (i + 1..=i + 4).min_by(|&a, &b| c[a].total_cmp(&c[b]))?;
        let low = c[from].max(c[to]);
        let (n, s) = (from..=to).fold((0.0, 0.0), |(n, s), k| (n + (c[k] - low).max(0.0), s + (c[k] - low).max(0.0) * k as f64));
        (c[i] - low >= 60.0).then(|| (y - 7) as f64 + s / n)
    };
    let cores: Vec<Option<f64>> = (0..ys.len()).map(core).collect();
    let mut off: Vec<f64> = cores.iter().zip(&*ys).filter_map(|(c, y)| Some((*c)? - y)).collect();
    if off.len() * 3 < ok.iter().filter(|&&o| o).count() {
        return;
    }
    let off = percentile_mut(&mut off, 0.5);
    ys.iter_mut().zip(&cores).for_each(|(y, c)| *y = c.unwrap_or(*y + off));
}

/// Fills gaps by interpolation and removes speckle. Fitting parabolas keeps the spine sharp.
fn smooth(d: &[f64], ok: &[bool], w: usize) -> Vec<f64> {
    let r = (w / 500).max(2);
    let n = d.len();
    let mut o = d.to_vec();
    let mut last: Option<usize> = None;
    let mut v = Vec::new();
    for x in 0..n {
        if !ok[x] {
            continue;
        }
        v.clear();
        v.extend((x.saturating_sub(r)..=(x + r).min(n - 1)).filter(|&i| ok[i]).map(|i| d[i]));
        v.sort_unstable_by(f64::total_cmp);
        o[x] = v[v.len() / 2];
        match last {
            None => {
                let e = o[x];
                o[..x].fill(e);
            }
            Some(l) => {
                for i in l + 1..x {
                    o[i] = o[l] + (o[x] - o[l]) * (i - l) as f64 / (x - l) as f64;
                }
            }
        }
        last = Some(x);
    }
    if let Some(l) = last {
        let e = o[l];
        o[l + 1..].fill(e);
    }
    let r = (w / 150).max(2) as isize;
    let full = (3 * r * r + 3 * r - 1) as f64;
    let k: Vec<f64> = (-r..=r).map(|i| full - (5 * i * i) as f64).collect();
    let sum: f64 = k.iter().sum();
    let at = |x: isize| o[x.clamp(0, n as isize - 1) as usize];
    let fine: Vec<f64> = (0..n as isize).map(|x| k.iter().zip(x - r..).fold(0.0, |s, (k, x)| s + k * at(x)) / sum).collect();
    calm(&o, ok, fine, w as f64)
}

/// Takes at every place the widest parabola that still says the same as all the narrower ones:
/// next to none of the noise is left where the paper is flat, and nothing is lost at the spine.
fn calm(o: &[f64], ok: &[bool], fine: Vec<f64>, w: f64) -> Vec<f64> {
    const SAME: f64 = 0.1 / (CAMERA + DROP); // a tenth of a millimetre
    let n = o.len();
    // Sums of the powers of x, and of those times o, over what was seen before each place.
    let mut sums = vec![[0f64; 8]; n + 1];
    for i in 0..n {
        sums[i + 1] = sums[i];
        if ok[i] {
            let x = i as f64 / w;
            let p = [1.0, x, x * x, x * x * x, x * x * x * x];
            (0..5).for_each(|k| sums[i + 1][k] += p[k]);
            (0..3).for_each(|k| sums[i + 1][5 + k] += p[k] * o[i]);
        }
    }
    let radii: Vec<usize> = (0..10).map(|i| (w / 150.0 * 1.35f64.powi(i)) as usize).collect();
    let fit = |c: usize, r: usize| -> Option<f64> {
        let (a, b) = (c.saturating_sub(r), (c + r + 1).min(n));
        let q: [f64; 8] = std::array::from_fn(|k| sums[b][k] - sums[a][k]);
        if q[0] < 0.6 * (b - a) as f64 {
            return None;
        }
        // The same sums, counted from the place itself.
        let x = c as f64 / w;
        let m1 = q[1] - x * q[0];
        let m2 = q[2] - x * (2.0 * q[1] - x * q[0]);
        let m3 = q[3] - x * (3.0 * q[2] - x * (3.0 * q[1] - x * q[0]));
        let m4 = q[4] - x * (4.0 * q[3] - x * (6.0 * q[2] - x * (4.0 * q[1] - x * q[0])));
        let (t0, t1, t2) = (q[5], q[6] - x * q[5], q[7] - x * (2.0 * q[6] - x * q[5]));
        let (d0, d1, d2) = (m2 * m4 - m3 * m3, m1 * m4 - m3 * m2, m1 * m3 - m2 * m2);
        let det = q[0] * d0 - m1 * d1 + m2 * d2;
        (det.abs() > 1e-18).then(|| (t0 * d0 - m1 * (t1 * m4 - m3 * t2) + m2 * (t1 * m3 - m2 * t2)) / det)
    };
    let widest: Vec<usize> = (0..n)
        .map(|x| {
            let (mut lo, mut hi, mut best) = (f64::MIN, f64::MAX, 0);
            for (j, &r) in radii.iter().enumerate() {
                let Some(v) = fit(x, r) else { break };
                let give = SAME * (1.0 + (radii[0] as f64 / r as f64).sqrt());
                (lo, hi) = (lo.max(v - give), hi.min(v + give));
                if lo > hi {
                    break;
                }
                best = j;
            }
            best
        })
        .collect();
    // Places side by side are treated alike.
    let g = (w / 100.0) as usize;
    let around = |v: &[usize], x: usize| v[x.saturating_sub(g)..(x + g + 1).min(n)].to_vec();
    let least: Vec<usize> = (0..n).map(|x| around(&widest, x).into_iter().min().unwrap()).collect();
    (0..n)
        .map(|x| {
            let z = around(&least, x);
            let j = z.iter().sum::<usize>() as f64 / z.len() as f64;
            let at = |i: usize| if i == 0 { fine[x] } else { fit(x, radii[i.min(radii.len() - 1)]).unwrap_or(fine[x]) };
            at(j as usize) * (1.0 - j.fract()) + at(j as usize + 1) * j.fract()
        })
        .collect()
}

pub fn lerp(v: &[f64], x: f64) -> f64 {
    let x = clamp(x, 0.0, (v.len() - 1) as f64);
    let i = (x as usize).min(v.len() - 2);
    v[i] + (v[i + 1] - v[i]) * (x - i as f64)
}

impl Relief {
    /// The paper's distance along one page column (ends in image widths), and whether a line
    /// was seen on that column.
    pub fn column(&self, t: Pt, b: Pt) -> (f64, bool) {
        let w = self.w as f64;
        let (mut z, mut n, mut ok) = (0.0, 0, false);
        for l in &self.line {
            let mut x = (t.x + b.x) / 2.0;
            for _ in 0..2 {
                let i = clamp(x * w, 0.0, w - 1.0) as usize;
                let v = (l.y[i] / w - t.y) / (b.y - t.y).max(1e-6);
                x = t.x + (b.x - t.x) * clamp(v, 0.0, 1.0);
                if !(0.01..=0.99).contains(&v) {
                    x = -1.0;
                    break;
                }
            }
            if !(0.0..1.0).contains(&x) {
                continue;
            }
            let i = (x * w) as usize;
            z += lerp(&l.depth, x * w - 0.5); // steps would add false length on slopes
            n += 1;
            ok |= l.ok[i.saturating_sub(4)..=(i + 4).min(self.w - 1)].contains(&true);
        }
        if n == 0 {
            return (1.0, false);
        }
        (z / n as f64, ok)
    }

    /// Points on the lines, in image widths, that lie clearly above the desk: on the book. The
    /// desk need be neither level nor flat, but nothing of it stands out like a book.
    pub fn raised(&self) -> Vec<Pt> {
        const PARTS: usize = 128;
        const ABOVE: f64 = 3.0 / CAMERA;
        const STEP: f64 = 2.0 / CAMERA;
        let mut out = Vec::new();
        for t in &self.line {
            let part = |k: usize| k * self.w / PARTS..(k + 1) * self.w / PARTS;
            let high: Vec<Option<f64>> = (0..PARTS).map(|k| {
                let mut d: Vec<f64> = part(k).filter(|&x| t.ok[x]).map(|x| 1.0 - t.depth[x]).collect();
                (d.len() * 3 > part(k).len()).then(|| percentile_mut(&mut d, 0.5))
            }).collect();
            // The desk is like a string stretched below all of it.
            let mut desk: Vec<(f64, f64)> = Vec::new();
            for p in high.iter().enumerate().filter_map(|(k, v)| v.map(|v| (k as f64, v))) {
                while let [.., a, b] = desk[..] {
                    if (b.1 - a.1) * (p.0 - a.0) < (p.1 - a.1) * (b.0 - a.0) {
                        break;
                    }
                    desk.pop();
                }
                desk.push(p);
            }
            let on = |k: usize| {
                let (Some(v), x) = (high[k], k as f64) else { return false };
                desk.windows(2).any(|d| d[0].0 <= x && x <= d[1].0 && v > d[0].1 + (d[1].1 - d[0].1) * (x - d[0].0) / (d[1].0 - d[0].0) + ABOVE)
            };
            // Soft desks bulge, too, but a book begins and ends with a cliff, or at least steeply.
            let on: Vec<bool> = (0..PARTS).map(on).collect();
            let (near, cliff) = (self.w / 400 + 1, 0.0045 * self.w as f64);
            let place = |x: usize| x * PARTS / self.w;
            let drop = |x: usize, out: isize| {
                let (i, o) = (x.wrapping_add_signed(-out * near as isize), x.wrapping_add_signed(out * near as isize));
                t.ok[i] && t.ok[o] && on[place(i)] && t.y[o] - t.y[i] > cliff
            };
            let step = |a: usize, b: usize| on[b] && high[a].zip(high[b]).is_some_and(|(a, b)| b - a > STEP);
            let mut xs = near..self.w - near;
            let from = xs.find(|&x| drop(x, -1)).map(|x| x + 2 * near);
            let from = from.or_else(|| (0..PARTS - 2).find(|&k| step(k, k + 2)).map(|k| part(k + 3).start));
            let mut xs = near..self.w - near;
            let to = xs.rfind(|&x| drop(x, 1)).map(|x| x - 2 * near);
            let to = to.or_else(|| (2..PARTS).rev().find(|&k| step(k, k - 2)).map(|k| part(k.max(3) - 3).end));
            let (Some(from), Some(to)) = (from, to) else { continue };
            out.extend((from..to).filter(|&x| t.ok[x] && on[place(x)]).map(|x| Pt { x: (x as f64 + 0.5) / self.w as f64, y: t.y[x] / self.w as f64 }));
        }
        out
    }

    /// Whether the paper between two places, in image widths, was the same in both pictures.
    pub fn still(&self, a: f64, b: f64) -> bool {
        let n = self.moved.len() as f64;
        let moved = (0..self.moved.len()).filter(|&i| self.moved[i]).map(|i| (b.min((i + 1) as f64 / n) - a.max(i as f64 / n)).max(0.0));
        moved.sum::<f64>() <= 0.15 * (b - a)
    }

    /// Where a page lying on a stack of others ends: it goes on evenly up to its side, and from
    /// there the lines fall down the side of the stack. `e` is the outer side of the book, `far`
    /// the other one, in widths of the picture. At least two lines have to agree.
    pub fn brink(&self, e: impl Fn(f64) -> f64, far: impl Fn(f64) -> f64) -> Option<Edge> {
        const G: isize = 4;
        let w = self.w as f64;
        let mut p = Vec::new();
        for t in &self.line {
            let mid = t.y[self.w / 2] / w;
            let (a, b) = (e(mid), far(mid));
            let dir = if a < b { -1isize } else { 1 };
            let wide = (b - a).abs();
            let from = ((a - dir as f64 * 0.14 * wide) * w) as isize;
            let n = ((0.16 * wide) * w) as isize;
            let up = |x: isize| -> Option<f64> { (x >= 0 && x < self.w as isize && t.ok[x as usize]).then(|| 1.0 - t.depth[x as usize]) };
            let fall = |x: isize| Some((up(x - dir * G)? - up(x + dir * G)?) / (2 * G) as f64 * w);
            // The first steep place that leads well down.
            let deep = |x: isize| {
                let low = (0..(0.03 * w) as isize).filter_map(|k| up(x + dir * k)).fold(1.0, f64::min);
                up(x - dir * G).is_some_and(|v| v - low > 0.012)
            };
            let Some(k) = (0..n).find(|&k| fall(from + dir * k).is_some_and(|f| f > 0.9) && deep(from + dir * k)) else { continue };
            let x = from + dir * k;
            // The even part before it, carried on, and the place where the line leaves it.
            let (mut u, mut v) = (Vec::new(), Vec::new());
            for k in 2 * G..(0.05 * w) as isize {
                if let Some(y) = up(x - dir * k) {
                    (u.push(k as f64 / w), v.push(y));
                }
            }
            if u.len() < 20 {
                continue;
            }
            let c = robust_poly(&u, &v, 1, FINE);
            let left = (-2 * G..3 * G).rev().find(|&k| up(x - dir * k).is_some_and(|y| polyval(&c, k as f64 / w) - y > 0.0012));
            let Some(k) = left else { continue };
            let x = x - dir * k;
            p.push((x as f64 / w, t.y[x as usize] / w));
        }
        let (a, b) = (p.first()?, p.last()?);
        let s = (b.0 - a.0) / (b.1 - a.1);
        if p.len() < 2 || s.is_nan() || s.abs() > 0.2 || p.len() == 3 && (a.0 + s * (p[1].1 - a.1) - p[1].0).abs() > 0.006 {
            return None;
        }
        Some(Edge(a.0 - s * a.1, s))
    }

    /// How far the paper falls across a side `e` of a page, whose far side is `far`, for every
    /// line that is seen on both sides of it.
    pub fn falls(&self, e: impl Fn(f64) -> f64, far: impl Fn(f64) -> f64, wide: f64) -> Vec<f64> {
        let w = self.w as f64;
        self.line.iter().filter_map(|t| {
            let mid = t.y[self.w / 2] / w;
            let (a, b) = (e(mid) * w, far(mid));
            let dir = if a / w < b { -1.0 } else { 1.0 };
            let part = |from: f64, to: f64| -> (Vec<f64>, Vec<f64>) {
                let (p, q) = (a + dir * from * w, a + dir * to * w);
                let xs = p.min(q).max(0.0) as usize..=p.max(q).clamp(0.0, w - 1.0) as usize;
                xs.filter(|&x| t.ok[x]).map(|x| (x as f64 / w, 1.0 - t.depth[x])).unzip()
            };
            let (page, rest) = (part(-0.03, -0.005), part(0.005, wide.clamp(0.015, 0.03)));
            if page.0.len() < 12 || rest.0.len() < 6 {
                return None;
            }
            let on = |p: &(Vec<f64>, Vec<f64>)| polyval(&robust_poly(&p.0, &p.1, 1, FINE), a / w);
            Some(on(&page) - on(&rest))
        }).collect()
    }

    /// Whether the paper between two sides, in image widths, is as flat as a single sheet on a desk.
    pub fn level(&self, l: impl Fn(f64) -> f64, r: impl Fn(f64) -> f64) -> bool {
        const FLAT: f64 = 1.5 / CAMERA; // open books, thin ones too, rise by three times as much
        let w = self.w as f64;
        self.line.iter().all(|t| {
            let mid = t.y[self.w / 2] / w;
            let (a, b) = (l(mid), r(mid));
            let xs = ((a + 0.04 * (b - a)) * w).max(0.0) as usize..((b - 0.04 * (b - a)) * w).clamp(0.0, w) as usize;
            let (x, d): (Vec<f64>, Vec<f64>) = xs.clone().filter(|&x| t.ok[x]).map(|x| (x as f64 / w, t.depth[x])).unzip();
            if x.len() * 2 < xs.len() || x.len() < 20 {
                return false;
            }
            let c = robust_poly(&x, &d, 1, FINE);
            let mut off: Vec<f64> = x.iter().zip(&d).map(|(&x, d)| (polyval(&c, x) - d).abs()).collect();
            percentile_mut(&mut off, 0.95) < FLAT
        })
    }

    /// Finds the gutter: the valley between two raised pages, seen by at least two lines.
    pub fn spine(&self, l: impl Fn(f64) -> f64, r: impl Fn(f64) -> f64) -> Option<Edge> {
        let w = self.w as f64;
        let (mut xs, mut ys) = (Vec::new(), Vec::new());
        for t in &self.line {
            let d = &t.depth;
            let mid = t.y[self.w / 2] / w;
            let (a, b) = (l(mid) * w, r(mid) * w);
            let (lo, hi) = ((a + (b - a) * 0.36) as isize, (a + (b - a) * 0.64) as isize);
            let reach = ((b - a) * 0.16) as isize;
            const G: usize = 5;
            if lo - reach < 0 || hi + reach >= self.w as isize || hi <= lo || lo < G as isize || hi + G as isize >= self.w as isize {
                continue;
            }
            let (lo, hi) = (lo as usize, hi as usize);
            let mut best = lo;
            for x in lo..=hi {
                if d[x] > d[best] {
                    best = x;
                }
            }
            // The edge of a page dropping into the gutter is a cliff: unmistakable, even beside
            // a flat page where the lowest point itself is ill-defined.
            let (mut steep, mut drop) = (best, 0.0);
            for x in lo..=hi {
                let v = (d[x + G] - d[x - G]).abs();
                if v > drop {
                    (steep, drop) = (x, v);
                }
            }
            if drop > 0.006 {
                let dir = if d[steep + G] < d[steep - G] { -1 } else { 1 };
                let step = |x: &usize| (d[x + 1] - d[x - 1]).abs();
                steep = (steep..(steep + 2 * G).min(hi)).max_by(|a, b| step(a).total_cmp(&step(b))).unwrap_or(steep);
                // Walk down to the foot, so that lettering on the slope stays on its page.
                best = steep;
                while best > lo && best < hi && d[best.wrapping_add_signed(3 * dir)] - d[best] > 0.12 * drop {
                    best = best.wrapping_add_signed(dir);
                }
            } else {
                let (mut ml, mut mr) = (9f64, 9f64);
                for i in 1..=reach as usize {
                    (ml, mr) = (ml.min(d[best - i]), mr.min(d[best + i]));
                }
                if best == lo || best == hi || d[best] - ml.max(mr) < 0.005 {
                    continue; // about 2 mm
                }
            }
            xs.push(best as f64 / w);
            ys.push(t.y[best] / w);
        }
        let n = xs.len();
        if n < 2 {
            return None;
        }
        let s = (xs[n - 1] - xs[0]) / (ys[n - 1] - ys[0]);
        if n == 3 && (xs[0] + s * (ys[1] - ys[0]) - xs[1]).abs() > 0.012 || s.is_nan() || s.abs() > 0.12 {
            return None;
        }
        Some(Edge(xs[0] - s * ys[0], s))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MM: f64 = 1.0 / (CAMERA + DROP);

    /// Where print makes the laser jump by a quarter of a millimetre the paper is still flat, and where a
    /// page drops into the gutter it still drops.
    #[test]
    fn steps_are_smoothed_and_the_gutter_is_not() {
        let w = 1300;
        let truth = |x: usize| if x < 650 { 12.0 } else { 12.0 + 9.0 * (-((x - 650) as f64) / 60.0).exp() } * MM;
        let step = |x: usize| if x / 23 % 2 == 0 { 0.12 } else { -0.12 } * MM;
        let ok: Vec<bool> = (0..w).map(|x| x % 97 > 5).collect();
        let d: Vec<f64> = (0..w).map(|x| if ok[x] { truth(x) + step(x) } else { 0.0 }).collect();
        let s = smooth(&d, &ok, w);
        let off = |a: usize, b: usize| (a..b).map(|x| (s[x] - truth(x)).abs() / MM).fold(0.0, f64::max);
        assert!(off(100, 560) < 0.05 && off(1000, 1200) < 0.05, "{} {}", off(100, 560), off(1000, 1200));
        let rise = (s[656] - s[644]) / MM;
        assert!(rise > 5.0, "the gutter became {rise} mm");
    }

    /// The bands of red beside the light are as bright as the paper they lie on; the light is
    /// found between them all the same.
    #[test]
    fn a_line_is_found_at_its_core() {
        let mut m = Img::scratch(60, 40);
        for (i, p) in m.pix.chunks_exact_mut(3).enumerate() {
            let (x, y) = (i % 60, i / 60);
            // Print begins in the middle: one band is dark there.
            let v = match y {
                20 => 245,
                19 | 21 => 200,
                17 | 18 | 22 | 23 => 15,
                _ => 180,
            };
            p.copy_from_slice(&[if y >= 22 && x >= 30 { 40 } else { 230 }, v, v]);
        }
        let mut y: Vec<f64> = (0..60).map(|x| if x < 30 { 20.0 } else { 19.2 }).collect();
        centre(&m, &mut y, &[true; 60]);
        assert!(y.iter().all(|y| (y - 20.0).abs() < 0.05), "{y:?}");
    }
}
