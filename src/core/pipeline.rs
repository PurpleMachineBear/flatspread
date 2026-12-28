use super::blur::{soft, Motion};
use super::clean::*;
use super::glare;
use super::img::*;
use crate::buf::Buf;
use super::laser::{self, Relief, Rig};
use super::layout::{detect, Found, PageMode, Pt, Sheet, Side, SHEET_COLS, VIEW};
use super::light::{self, Lit};
use super::mend::{self, Sight};
use super::shape::Shape;
use crate::{jpeg, par};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The look of the finished page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ColorMode {
    Clean, // white paper, colours kept
    Gray,
    Bw,
    Photo, // even lighting only
}

#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub pages: PageMode,
    pub color: ColorMode,
    pub flatten: bool,
    pub fingers: bool,
    pub edges: bool,  // remove junk along the page border
    pub specks: bool, // remove isolated dust
    pub swap_lr: bool, // right-to-left books
    pub rotate: i64,  // 0, 90, 180, 270 applied to the capture
    pub turn: i64,    // the same, applied to the finished pages
    pub quality: i64,
    pub trim: f64, // fraction removed from each side
    pub each: [Own; 2], // what the left and the right page of a pair have for themselves
}

/// The look of one page, where it differs from that of the pair.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Own {
    pub color: Option<ColorMode>,
    pub turn: i64, // on top of that of the pair
}

impl Default for Options {
    fn default() -> Self {
        Options { pages: PageMode::Auto, color: ColorMode::Clean, flatten: true, fingers: true, edges: true, specks: true, swap_lr: false, rotate: 0, turn: 0, quality: 86, trim: 0.008, each: Default::default() }
    }
}

impl Options {
    /// Rejects nonsense from callers.
    pub fn normalize(&mut self) {
        if !(40..=98).contains(&self.quality) {
            self.quality = 86;
        }
        self.trim = if self.trim.is_nan() { 0.0 } else { clamp(self.trim, 0.0, 0.1) };
        let quarters = |v: &mut i64| *v = (*v / 90 % 4 * 90).rem_euclid(360);
        [&mut self.rotate, &mut self.turn].into_iter().for_each(quarters);
        self.each.iter_mut().for_each(|e| quarters(&mut e.turn));
    }

    /// The settings that hold for one page.
    pub fn of(&self, side: Side) -> Options {
        let mut o = self.clone();
        if side != Side::Single {
            let own = self.each[(side == Side::Right) as usize];
            (o.color, o.turn) = (own.color.unwrap_or(o.color), (o.turn + own.turn) % 360);
        }
        o
    }
}

/// Enough places for the way a page is bent.
pub const MAP: usize = 5;

/// A finished page.
#[derive(Clone)]
pub struct Page {
    pub side: Side,
    pub w: usize,
    pub h: usize,
    pub jpeg: Vec<u8>,
    pub bits: Option<Vec<u8>>, // packed 1-bit rows (1 = white) in black and white
    pub finger: bool,
    pub laser: bool,   // the surface was measured, not inferred
    pub covered: bool, // a finger probably hides text
    pub blurred: bool, // the page was still moving, or out of focus
    pub glare: bool,   // a lamp is mirrored in glossy paper
    pub torn: bool,    // the file of the photo is damaged or ends too early
    pub cut: bool,     // print goes on where the photo ends
    pub dpi: Option<f64>, // where the size of the paper was measured
    pub shape: Option<Shape>, // from the text of this page, for others
    pub map: Vec<Pt>, // where a grid of MAP by MAP places on it is in the photo, as shares of its sides
}

#[derive(Default, Clone, Copy)]
pub struct Timing {
    pub decode: Duration,
    pub detect: Duration,
    pub render: Duration,
    pub total: Duration,
}

/// Runs the whole pipeline on one JPEG capture and its laser image, if there is one, with the
/// calibration of the scanner that took it. `near` are shapes of other pages, the nearest first.
///
/// `older` gives earlier photos of the same pages with their laser images, the latest first. They
/// are asked for only if a lamp or a finger hides something in this one.
pub fn process(jpg: &[u8], laser: Option<&[u8]>, calib: Option<&[u8]>, near: &[Shape], older: Older, o: &Options) -> Result<(Vec<Page>, Timing), String> {
    let mut o = o.clone();
    o.normalize();
    // The lines and the lamps are where they are, whichever way up the book lies: such a photo is
    // read as it is, and only the pages are turned.
    let head = o.rotate == 180;
    if head {
        (o.rotate, o.turn) = (0, (o.turn + 180) % 360);
        o.each.swap(0, 1);
    }
    let mut tm = Timing::default();
    let t0 = Instant::now();
    let mut made = open(jpg, laser, calib, near, &o, &mut tm)?;
    for k in 0.. {
        if made.iter().all(|m| !m.hidden()) {
            break;
        }
        let Some((jpg, laser)) = older(k) else { break };
        let Ok(old) = open(&jpg, laser.as_deref(), calib, near, &o, &mut Timing::default()) else { continue };
        if old.len() == made.len() {
            for (new, old) in made.iter_mut().zip(&old).filter(|(n, o)| n.hidden() && n.page.side == o.page.side && !o.page.blurred && !o.page.torn) {
                mend::mend(&mut new.sight, &old.sight);
                new.look();
            }
        }
    }
    let t = Instant::now();
    let mut pages = par::map(made.len(), |i| made[i].save(&o.of(made[i].page.side))).into_iter().collect::<Result<Vec<_>, _>>()?;
    if head {
        pages.reverse();
        pages.iter_mut().for_each(|p| p.side = p.side.other());
    }
    tm.render += t.elapsed();
    tm.total = t0.elapsed();
    Ok((pages, tm))
}

/// See `process`.
pub type Older<'a> = &'a dyn Fn(usize) -> Option<(Vec<u8>, Option<Vec<u8>>)>;

/// From the files to pages that are clean, but not yet turned and packed.
fn open(jpg: &[u8], laser: Option<&[u8]>, calib: Option<&[u8]>, near: &[Shape], o: &Options, tm: &mut Timing) -> Result<Vec<Made>, String> {
    let t0 = Instant::now();
    let (photo, lit) = std::thread::scope(|s| {
        let lit = laser.filter(|_| o.rotate == 0).map(|l| s.spawn(|| laser::decode(l)));
        let photo = jpeg::decode_photo(jpg);
        (photo, lit.and_then(|t| t.join().unwrap_or(None)))
    });
    let (pix, w, h, whole) = photo?;
    let mut src = Img { w, h, pix };
    let (rel, blur) = lit.as_ref().map_or((None, None), |l| laser::read(l, &src, &calib.map(Rig::new).unwrap_or_default()));
    let glare = glare::clear(&mut src, lit.as_ref(), o.color != ColorMode::Photo);
    drop(lit);
    let turned = src.h as f64 / src.w as f64;
    let glare: Vec<Pt> = glare.into_iter().map(|Pt { x, y }| match o.rotate {
        90 => Pt { x: 1.0 - y / turned, y: x / turned },
        270 => Pt { x: y / turned, y: (1.0 - x) / turned },
        _ => Pt { x, y },
    }).collect();
    let src = rotate(src, o.rotate);
    tm.decode = t0.elapsed();
    let mut made = make(&src, rel.filter(|_| o.flatten).as_ref(), blur.as_ref(), &glare, near, o, tm)?;
    made.iter_mut().for_each(|m| m.page.torn = !whole);
    Ok(made)
}

/// The pages of a picture in memory.
#[cfg(test)]
pub fn process_img(src: &Img, o: &Options) -> Result<Vec<Page>, String> {
    make(src, None, None, &[], &[], o, &mut Timing::default())?.into_iter().map(|m| m.save(&o.of(m.page.side))).collect()
}

fn make(src: &Img, rel: Option<&Relief>, blur: Option<&Motion>, glare: &[Pt], near: &[Shape], o: &Options, tm: &mut Timing) -> Result<Vec<Made>, String> {
    let t = Instant::now();
    let small = shrink(src, 1200);
    let wide = small.as_ref().unwrap_or(src).w;
    let Found { sheets, hands } = detect(small.as_ref().unwrap_or(src), o.pages, rel)?;
    let mut sheets: Vec<(Sheet, Option<Shape>)> = sheets.into_iter().map(|s| (s, None)).collect();
    drop(small);
    if o.flatten {
        let mid = shrink(src, 3000);
        let mid = mid.as_ref().unwrap_or(src);
        par::rows_mut(&mut sheets, 1, |_, s| {
            for (s, shape) in s {
                // What it lends is what it shows by itself.
                let mut own = s.clone();
                if own.align(mid) {
                    *shape = Shape::of(&own);
                }
                if Shape::lend(near, s) {
                    s.align(mid);
                } else {
                    *s = own;
                }
                // The sides of a page that fills the picture are upright as they are.
                let [l, t, r, b] = s.within(mid);
                if t || b || l && r {
                    s.plumb(mid);
                }
            }
        });
    }
    // Both pages of a book are printed at one scale.
    if let Some(top) = sheets.iter().filter_map(|s| s.0.scale).reduce(f64::max) {
        for (s, _) in &mut sheets {
            if let Some(own) = s.scale.replace(top) {
                (s.w, s.h) = (s.w * top / own, s.h * top / own);
            }
        }
    }
    tm.detect = t.elapsed();
    let t = Instant::now();
    if o.swap_lr && sheets.len() == 2 {
        sheets.swap(0, 1);
    }
    let mut laid = par::map(sheets.len(), |i| lay(sheets[i].0.clone(), src, o)).into_iter().collect::<Result<Vec<_>, _>>()?;
    let white = Lit::white(&laid.iter().map(|l| &l.lit).collect::<Vec<_>>()).unwrap_or(light::WHITE);
    Lit::compare(&mut laid.iter_mut().map(|l| (&mut l.lit, l.s.side)).collect::<Vec<_>>(), white);
    let laid: Vec<Mutex<Option<Laid>>> = laid.into_iter().map(|l| Mutex::new(Some(l))).collect();
    let pages = par::map(sheets.len(), |i| {
        let (sheet, shape) = &sheets[i];
        let smeared = blur.map_or(0, |b| b.on(sheet));
        let l = laid[i].lock().unwrap_or_else(|e| e.into_inner()).take().unwrap();
        let lost = soft(src, sheet, &l.low);
        let mut m = finish(l, (src.w, src.h), white, (smeared >= 6 || lost, lost), glare, (&hands, wide), &o.of(sheet.side));
        m.page.shape = shape.clone();
        m.page.cut = cut(src, sheet);
        m.look();
        m
    });
    tm.render = t.elapsed();
    Ok(pages)
}

/// A page before it is packed.
struct Made {
    sight: Sight,
    page: Page,
    art: Option<(Buf<f64>, usize, usize)>, // where there are pictures, for black and white
}

impl Made {
    /// Whether a lamp hides enough to matter, or a finger perhaps some text.
    fn hidden(&self) -> bool {
        self.page.glare || self.page.covered
    }

    /// Notes what is still hidden.
    fn look(&mut self) {
        let (mut lamp, mut hand) = (0, 0);
        self.sight.gaps.iter().zip(&self.sight.hand).filter(|g| *g.0).for_each(|(_, &h)| if h { hand += 1 } else { lamp += 1 });
        self.page.glare = lamp >= 40;
        let all = self.sight.hand.iter().filter(|&&h| h).count();
        self.page.covered &= all == 0 || hand * 10 > all;
    }

    fn save(&self, o: &Options) -> Result<Page, String> {
        let mut p = self.page.clone();
        let turned;
        let m = if o.turn == 0 && o.color != ColorMode::Bw {
            &self.sight.m
        } else {
            let mut c = Img::scratch(self.sight.m.w, self.sight.m.h);
            if o.color == ColorMode::Bw {
                let g = threshold(&to_gray(&self.sight.m), c.w, c.h, self.art.as_ref().map(|(a, w, h)| (&a[..], *w, *h)));
                c.pix.chunks_exact_mut(3).zip(g.iter()).for_each(|(p, &g)| p.fill(g));
            } else {
                c.pix.copy_from_slice(&self.sight.m.pix);
            }
            turned = rotate(c, o.turn);
            &turned
        };
        (p.w, p.h) = (m.w, m.h);
        let end = MAP - 1;
        p.map = (0..MAP * MAP).map(|k| (k % MAP, k / MAP)).map(|(x, y)| match o.turn {
            90 => (y, end - x),
            180 => (end - x, end - y),
            270 => (end - y, x),
            _ => (x, y),
        }).map(|(x, y)| self.page.map[y * MAP + x]).collect();
        p.jpeg = match o.color {
            ColorMode::Gray => jpeg::encode(&to_gray(m), m.w, m.h, 1, o.quality as i32)?,
            ColorMode::Bw => {
                let g = to_gray(m);
                p.bits = Some(pack(&g, m.w));
                jpeg::encode(&g, m.w, m.h, 1, 80)?
            }
            _ => jpeg::encode(&m.pix, m.w, m.h, 3, o.quality as i32)?,
        };
        Ok(p)
    }
}

/// A page that is flat, but as the camera saw it.
struct Laid {
    s: Sheet,
    desk: [bool; 4], // where there is some beyond the page: left, top, right, bottom
    m: Img,
    low: Img,
    lit: Lit,
}

fn lay(mut s: Sheet, src: &Img, o: &Options) -> Result<Laid, String> {
    // Where the picture ends before the page does, there is no desk to be cleaned away.
    let desk = s.within(src);
    s.trim(desk.map(|d| if d { o.trim } else { 0.0 }));
    let (w, h) = ((s.w * src.w as f64).round() as usize, (s.h * src.w as f64).round() as usize);
    if w < 32 || h < 32 || w.saturating_mul(h) > 120_000_000 {
        return Err(format!("unreasonable page size {w}x{h}"));
    }
    let m = s.render(src, w, h);
    let low = shrink(&m, 900).unwrap_or_else(|| {
        let mut c = Img::scratch(m.w, m.h);
        c.pix.copy_from_slice(&m.pix);
        c
    });
    let e = src.h as f64 / src.w as f64;
    let lit = Lit::new(&low, &s, |Pt { x, y }| match o.rotate {
        90 => Pt { x: y / e, y: (1.0 - x) / e },
        270 => Pt { x: 1.0 - y / e, y: x / e },
        _ => Pt { x, y },
    });
    Ok(Laid { s, desk, m, low, lit })
}

/// `white` is the tone of the paper, `glare` lists where lamps are mirrored in the photo and
/// `hands` marks what covers it, with the width of that mask. `wide` is that of the photo.
fn finish(l: Laid, photo: (usize, usize), white: [f64; 3], (blurred, lost): (bool, bool), glare: &[Pt], hands: (&[bool], usize), o: &Options) -> Made {
    let Laid { s, desk, mut m, low, mut lit } = l;
    let mut p = Page { side: s.side, w: m.w, h: m.h, jpeg: Vec::new(), bits: None, finger: false, laser: s.laser, covered: false, blurred, glare: false, torn: false, cut: false, dpi: s.scale.map(|k| k * photo.0 as f64 * 25.4 / VIEW), shape: None, map: Vec::new() };
    p.map = (0..MAP * MAP).map(|k| s.at((k % MAP) as f64 / (MAP - 1) as f64, (k / MAP) as f64 / (MAP - 1) as f64)).map(|Pt { x, y }| (x, y * photo.0 as f64 / photo.1 as f64)).map(|(x, y)| match o.rotate {
        90 => Pt { x: y, y: 1.0 - x },
        270 => Pt { x: 1.0 - y, y: x },
        _ => Pt { x, y },
    }).collect();
    // What is not of the page: a hand, and the desk beyond its border.
    let outside = Some(beyond(&s, photo.1 as f64 / photo.0 as f64, low.w, low.h)).filter(|o| o.iter().filter(|&&o| o).count() * 2000 > o.len());
    let mut mask = outside.clone();
    let mut paper = None;
    let hand = if o.fingers { over(&s, hands, low.w, low.h) } else { Vec::new() };
    let mut below = Vec::new();
    if hand.contains(&true) {
        let first = lit.field(white, s.side);
        if let Some((fm, covered)) = finger_mask(&even(&low, &first), s.side, &hand) {
            (p.finger, p.covered) = (true, covered);
            below = fm.clone();
            mask = Some(mask.map_or(fm.clone(), |m| m.iter().zip(&fm).map(|(a, b)| a | b).collect()));
        }
        paper = Some(first).filter(|_| mask.is_none());
    }
    let paper = paper.unwrap_or_else(|| {
        if mask.is_some() {
            lit.look(&low, mask.as_deref(), outside.as_deref());
        }
        lit.field(white, s.side)
    });
    if s.hand {
        (p.finger, p.covered) = (true, true);
        below = dilate(&over(&s, hands, low.w, low.h), low.w, low.h, low.w / 60, true);
    }
    // Smeared print is pale, and would be taken for paper, or even for shade. It has to be seen
    // what went wrong.
    let paper = if lost { lit.plain() } else { paper };
    let color = if blurred { ColorMode::Photo } else { o.color };
    clean(&mut m, &paper, mask.as_deref(), low.w, low.h, color, desk.map(|d| d && o.edges));
    // Desk can only show by as much as the outline may be off.
    let rim = std::array::from_fn(|k| if !desk[k] || !o.edges { 0.0 } else if s.sure[k] { 0.02 } else { 1.0 / 9.0 });
    let mm = m.w as f64 / (s.w * VIEW);
    tidy(&mut m, rim, o.specks && color != ColorMode::Photo, Some(&paper), mm);
    if o.color == ColorMode::Photo {
        // The light is even now, and the paper gets its own color back.
        let top = white.iter().fold(1.0, |a: f64, &b| a.max(b));
        let own: [[u8; 256]; 3] = white.map(|w| std::array::from_fn(|i| (i.min(PAPER as usize) as f64 * w / top + 0.5) as u8));
        par::rows_mut(&mut m.pix, m.w * 3, |_, out| out.chunks_exact_mut(3).for_each(|p| p.iter_mut().zip(&own).for_each(|(v, own)| *v = own[*v as usize])));
    }
    let mut gaps = gaps(&s, &m, glare);
    let (w, h) = Sight::cells(&m);
    let mut hand = vec![false; w * h];
    below.iter().enumerate().filter(|b| *b.1).for_each(|(k, _)| hand[(k / low.w * h / low.h) * w + k % low.w * w / low.w] = true);
    gaps.iter_mut().zip(&hand).for_each(|(g, h)| *g |= h);
    let art = paper.art.filter(|_| color == ColorMode::Bw).map(|a| (a, paper.w, paper.h));
    Made { sight: Sight { m, gaps, hand, dpi: p.dpi }, page: p, art }
}

/// Whether print goes on where the photo ends: right at its border there are strokes, with as much
/// paper between them as there is between those of letters.
fn cut(src: &Img, s: &Sheet) -> bool {
    let end = SHEET_COLS - 1;
    let inner: Vec<f64> = (0..400).map(|k| s.at((k % 20) as f64 / 19.0, (k / 20) as f64 / 19.0)).map(|p| luma(src.at(((p.x * src.w as f64) as usize).min(src.w - 1), ((p.y * src.w as f64) as usize).min(src.h - 1)))).collect();
    let paper = percentile(&inner, 0.8);
    let rim = src.w / 600 + 1;
    let sides = [(s.top[0].y, s.bot[0].y), (s.top[0].x, s.top[end].x), (s.top[end].y, s.bot[end].y), (s.bot[0].x, s.bot[end].x)];
    sides.into_iter().zip(s.within(src)).enumerate().filter(|(_, (_, desk))| !desk).any(|(k, ((a, b), _))| {
        let long = if k % 2 == 0 { src.h } else { src.w };
        let [a, b] = [a, b].map(|v| (v.max(0.0) * src.w as f64) as usize);
        let line: Vec<f64> = (a..b.min(long)).map(|i| luma(match k {
            0 => src.at(rim, i),
            1 => src.at(i, rim),
            2 => src.at(src.w - 1 - rim, i),
            _ => src.at(i, src.h - 1 - rim),
        })).collect();
        let part = line.len() / 40;
        if part < 8 {
            return false;
        }
        let near: Vec<f64> = line.chunks(part).map(|c| percentile(c, 0.9)).collect();
        let lit = |i: usize| near[(i / part).saturating_sub(1)..near.len().min(i / part + 2)].iter().fold(0.0, |m: f64, &v| m.max(v));
        let tone: Vec<f64> = line.iter().enumerate().map(|(i, v)| if lit(i) < 0.6 * paper { 0.0 } else { v / lit(i) }).collect();
        let strokes = tone.chunk_by(|a, b| (*a < 0.7) == (*b < 0.7)).filter(|c| c[0] < 0.7 && c[0] > 0.0 && c.len() * 25 < line.len()).count();
        strokes >= 6 && tone.iter().filter(|&&t| t > 0.85).count() * 2 > tone.len()
    })
}

/// What lies beyond the sides of the page, where straightened lines of print can draw it in, or
/// beyond the photo, which is `tall` as a share of its width.
fn beyond(s: &Sheet, tall: f64, w: usize, h: usize) -> Vec<bool> {
    const RIM: f64 = 0.0005;
    let mut o = vec![false; w * h];
    par::rows_mut(&mut o, w, |y0, out| {
        for (k, o) in out.iter_mut().enumerate() {
            let (x, y) = (k % w, y0 + k / w);
            let left = x < w / 2;
            let path = &s.ends[!left as usize];
            let side = x.min(w - 1 - x) <= w / 8 && path.len() > 1;
            if !side && y.min(h - 1 - y) > h / 8 {
                continue;
            }
            let p = s.at((x as f64 + 0.5) / w as f64, (y as f64 + 0.5) / h as f64);
            if p.x < RIM || p.x > 1.0 - RIM || p.y < RIM || p.y > tall - RIM {
                *o = true;
            }
            if !side || *o {
                continue;
            }
            let i = path.partition_point(|e| e.y < p.y).clamp(1, path.len() - 1);
            let (a, b) = (path[i - 1], path[i]);
            let edge = a.to(b, clamp((p.y - a.y) / (b.y - a.y), 0.0, 1.0)).x;
            // The gutter itself is dark, and as wide as this.
            let gutter = s.side == Side::Left && !left || s.side == Side::Right && left;
            let near = if gutter { 0.0025 } else { 0.0 };
            *o = if left { p.x < edge + near } else { p.x > edge - near };
        }
    });
    o
}

/// Where a hand lies on the page.
fn over(s: &Sheet, (hands, wide): (&[bool], usize), w: usize, h: usize) -> Vec<bool> {
    if !hands.contains(&true) {
        return vec![false; w * h];
    }
    let mut o = vec![false; w * h];
    par::rows_mut(&mut o, w, |y0, out| {
        for (k, o) in out.iter_mut().enumerate() {
            let Pt { x, y } = s.at(((k % w) as f64 + 0.5) / w as f64, ((y0 + k / w) as f64 + 0.5) / h as f64);
            let (x, y) = ((x * wide as f64) as isize, (y * wide as f64) as isize);
            *o = (0..wide as isize).contains(&x) && y >= 0 && hands.get(y as usize * wide + x as usize) == Some(&true);
        }
    });
    o
}

/// Where on the page the lamps are mirrored.
fn gaps(s: &Sheet, m: &Img, glare: &[Pt]) -> Vec<bool> {
    const FINE: f64 = 464.0; // squares across the photo, as in `glare`
    let (w, h) = Sight::cells(m);
    let mut out = vec![false; w * h];
    let tall = glare.iter().map(|p| (p.y * FINE) as usize + 2).max().unwrap_or(0);
    let mut on = vec![false; (FINE as usize + 1) * tall];
    glare.iter().for_each(|p| on[(p.y * FINE).round() as usize * (FINE as usize + 1) + (p.x * FINE).round() as usize] = true);
    if tall > 0 {
        for (k, o) in out.iter_mut().enumerate() {
            let at = |k: usize, n: usize| (k as f64 + 0.5) * mend::CELL as f64 / n as f64;
            let Pt { x, y } = s.at(at(k % w, m.w), at(k / w, m.h));
            let (i, j) = ((x * FINE - 0.5).round(), (y * FINE - 0.5).round());
            *o = i >= 0.0 && j >= 0.0 && i <= FINE && (j as usize) < tall && on[j as usize * (FINE as usize + 1) + i as usize];
        }
    }
    out
}

/// Packs a black and white picture into rows of bits, 1 = white.
fn pack(g: &[u8], w: usize) -> Vec<u8> {
    let st = w.div_ceil(8);
    let mut o = vec![0u8; st * (g.len() / w)];
    par::rows_mut(&mut o, st, |y0, out| {
        for (row, g) in out.chunks_exact_mut(st).zip(g[y0 * w..].chunks_exact(w)) {
            for (x, &v) in g.iter().enumerate() {
                if v > 127 {
                    row[x / 8] |= 0x80 >> (x & 7);
                }
            }
        }
    });
    o
}
