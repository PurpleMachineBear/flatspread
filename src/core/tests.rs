//! Checks the core on simulated books whose true shape is known.

use super::img::*;
use super::laser::{self, Relief, Rig, LINES};
use super::layout::*;
use super::pipeline::*;
use super::shape::Shape;
use super::Options;
use crate::{jpeg, par};
use std::f64::consts::PI;

mod cases;

pub struct Rand(pub u64);
impl Rand {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let z = (self.0 ^ self.0 >> 30).wrapping_mul(0xbf58476d1ce4e5b9);
        let z = (z ^ z >> 27).wrapping_mul(0x94d049bb133111eb);
        z ^ z >> 31
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
    fn normal(&mut self) -> f64 {
        (-2.0 * (1.0 - self.unit()).ln()).sqrt() * (2.0 * PI * self.unit()).cos()
    }
}

fn blank(w: usize, h: usize) -> Img {
    let mut m = Img::scratch(w, h);
    m.pix.fill(0);
    m
}

fn pseudo_page(w: usize, h: usize, seed: u64) -> Img {
    let mut r = Rand(seed);
    let mut m = blank(w, h);
    m.pix.fill(236);
    let put = |m: &mut Img, x0: usize, y0: usize, x1: usize, y1: usize| {
        for y in y0..y1.min(h) {
            for x in x0..x1.min(w) {
                m.pix[(y * w + x) * 3..][..3].copy_from_slice(&[35, 33, 34]);
            }
        }
    };
    let (lh, mg) = (h / 42, w / 9);
    for l in 3..38 {
        if l % 9 == 8 || (l > 20 && l < 28 && seed % 2 == 0) {
            continue;
        }
        let (y, mut x) = (l * lh, mg);
        while x < w - mg {
            for _ in 0..2 + r.below(7) {
                if x >= w - mg {
                    break;
                }
                let g = lh * 2 / 5;
                let up = if r.below(3) == 0 { g / 2 } else { 0 };
                put(&mut m, x, y - g - up, x + (g / 6).max(2), y);
                let bar = (g / 7).max(2);
                if r.below(2) == 0 {
                    put(&mut m, x, y - g, x + g / 2, y - g + bar);
                } else {
                    put(&mut m, x, y - bar, x + g / 2, y);
                }
                x += g * 3 / 4 + 1;
            }
            x += lh / 3;
        }
    }
    if seed % 2 == 0 {
        for y in 21 * lh..27 * lh {
            for x in mg * 2..w - mg * 2 {
                m.pix[(y * w + x) * 3..][..3].copy_from_slice(&[(60 + 120 * x / w) as u8, (90 + 60 * (y % lh) / lh) as u8, 150]);
            }
        }
    }
    m
}

/// A simulated open book under an overhead camera.
struct Scene {
    w: usize,
    h: usize,
    arc: Vec<f64>, // surface length and height by physical distance from the spine
    z: Vec<f64>,
    pw: f64, // flat page size
    ph: f64,
    page: [Img; 2],
    tilt: f64,
    cot: bool,
    finger: (f64, f64), // centre, as fractions of width and height
    ghost: bool,        // blank paper is where the finger would be
    focal: f64,
    desk: [f64; 3],
    light: f64, // exposure
    down: f64,  // how far the book lies from the middle of the picture, in image widths
    warp: f64, // how far the middle of the page strays from what its edges say, in page heights
}

impl Scene {
    fn new(w: usize) -> Scene {
        Scene::book(w, 0.055)
    }
    /// A book whose pages arch by about `rise` image widths.
    fn book(w: usize, rise: f64) -> Scene {
        let f = w as f64;
        let z: Vec<f64> = (0..w).map(|i| i as f64 / f).map(|x| f * rise * (1.0 - (-x / 0.035).exp()) * (-x / 0.3).exp()).collect();
        let mut arc = vec![0.0; w];
        for i in 1..w {
            arc[i] = arc[i - 1] + 1f64.hypot(z[i] - z[i - 1]);
        }
        let (pw, ph) = (f * 0.36, f * 0.5);
        let page = [1, 2].map(|s| pseudo_page(pw as usize, ph as usize, s));
        Scene { w, h: w * 3 / 4, arc, z, pw, ph, page, tilt: 0.012, cot: false, finger: (0.135, 0.60), ghost: false, focal: FOCAL_RATIO, desk: [18.0, 18.0, 20.0], light: 1.0, down: 0.0, warp: 0.0 }
    }

    /// Maps a source pixel to flat page coordinates.
    fn flat(&self, x: f64, y: f64) -> (usize, f64, f64) {
        let f = self.focal * self.w as f64;
        let w = self.w as f64;
        let (dx, dy) = unbend(x / w - 0.5, (y - self.h as f64 / 2.0) / w);
        let (dx, dy) = (dx * w, (dy - self.down) * w);
        let (s, c) = self.tilt.sin_cos();
        let (dx, dy) = (dx * c + dy * s, dy * c - dx * s);
        let (mut z, mut i, mut px) = (0.0, 0, dx.abs());
        for _ in 0..25 {
            px = dx.abs() * (1.0 - z / f);
            i = (px as usize).min(self.z.len() - 2);
            z = self.z[i] + (self.z[i + 1] - self.z[i]) * (px - i as f64);
        }
        let (a, b) = (self.arc[i] + (self.arc[i + 1] - self.arc[i]) * (px - i as f64), dy * (1.0 - z / f) + self.ph / 2.0);
        let (u, v) = (a / self.pw, b / self.ph);
        ((dx > 0.0) as usize, a, b + self.warp * self.ph * (4.0 * u + 1.0).sin() * 4.0 * v * (1.0 - v))
    }
    fn on_page(&self, a: f64, b: f64) -> bool {
        a < self.pw && b > 0.0 && b < self.ph
    }
    fn ink(&self, side: usize, a: f64, b: f64) -> &[u8] {
        let p = &self.page[side];
        let u = if side == 0 { self.pw - a } else { a };
        p.at((u as usize).min(p.w - 1), (b as usize).min(p.h - 1))
    }
    fn under_finger(&self, x: f64, y: f64) -> f64 {
        let w = self.w as f64;
        ((x - self.finger.0 * w) / (0.06 * w)).powi(2) + ((y - self.finger.1 * self.h as f64) / (0.022 * w)).powi(2)
    }

    fn shoot(&self, finger: bool) -> Img {
        let mut m = blank(self.w, self.h);
        let w = self.w as f64;
        par::rows_mut(&mut m.pix, self.w * 3, |y0, out| {
            for (y, row) in out.chunks_exact_mut(self.w * 3).enumerate() {
                let y = y + y0;
                let mut r = Rand(y as u64);
                for (x, d) in row.chunks_exact_mut(3).enumerate() {
                    let (fx, fy) = (x as f64, y as f64);
                    let (side, a, b) = self.flat(fx, fy);
                    let lamp = (0.72 + 0.28 * (2.6 * fx / w + 0.3).sin()) * (0.85 + 0.15 * fy / self.h as f64);
                    let mut c = self.desk.map(|c| c * if c > 100.0 { lamp } else { 1.0 });
                    if self.on_page(a, b) {
                        let p = if self.ghost && self.under_finger(fx, fy) < 1.0 { &[236; 3] } else { self.ink(side, a, b) };
                        let l = lamp * (1.0 - 0.5 * (-a / (0.012 * w)).exp());
                        c = [p[0] as f64 * l, p[1] as f64 * l * 0.97, p[2] as f64 * l * 0.92];
                    }
                    let q = ((fx - 0.15 * w) / (0.045 * w)).powi(2) + ((fy - 0.62 * self.h as f64) / (0.026 * w)).powi(2);
                    if self.cot && q < 1.0 {
                        c = if x * 160 / self.w % 2 == 0 && y * 160 / self.w % 2 == 0 { [25.0, 25.0, 20.0] } else { [225.0, 200.0, 25.0] };
                    }
                    let q = self.under_finger(fx, fy);
                    if finger && q < 1.0 {
                        c = [205.0, 150.0, 122.0].map(|v| v * (1.0 - 0.25 * q));
                    }
                    for k in 0..3 {
                        d[k] = (c[k] * self.light + r.normal() * 2.5) as u8;
                    }
                }
            }
        });
        m
    }

    fn height(&self, x: f64, y: f64) -> f64 {
        let (_, a, b) = self.flat(x, y);
        if !self.on_page(a, b) {
            return 0.0;
        }
        self.z[self.arc.partition_point(|&v| v < a).saturating_sub(1).min(self.z.len() - 2)]
    }

    /// Draws the lines where they physically land; `base` and `off` are unknown rig errors.
    fn laser(&self, plain: &Img, w: usize, base: f64, off: f64) -> Img {
        let mut m = shrink(plain, w).unwrap();
        let (k, f) = (self.w as f64 / w as f64, self.focal * self.w as f64);
        for l in &LINES {
            for x in 0..w {
                let y0 = (l.home(x as f64 / w as f64) + off) * self.w as f64;
                let mut y = y0;
                for _ in 0..12 {
                    y = y0 - f * l.base * base * (f / (f - self.height(x as f64 * k, y)) - 1.0);
                }
                y /= k;
                for yy in (y as usize - 3)..=(y as usize + 3) {
                    let g = (-(yy as f64 - y).powi(2) / 1.6).exp();
                    let p = &mut m.pix[(yy * w + x) * 3..][..3];
                    p[0] = (p[0] as f64 + 90.0 * g) as u8;
                    if p[0] == 255 {
                        for c in &mut p[1..] {
                            *c = (*c as f64 * (1.0 - 0.3 * g)) as u8; // clipped red
                        }
                    }
                }
            }
        }
        m
    }

    /// RMS deviation from a perfect flat page, in fractions of the page width.
    fn flatness(&self, p: &Sheet) -> (f64, f64) {
        let (mut us, mut vs, mut aa, mut bb) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for i in 0..441 {
            let (u, v) = (0.05 + 0.045 * (i % 21) as f64, 0.05 + 0.045 * (i / 21) as f64);
            let q = p.at(u, v);
            let (_, a, b) = self.flat(q.x * self.w as f64, q.y * self.w as f64);
            us.push(u);
            vs.push(v);
            aa.push(a);
            bb.push(b);
        }
        // What an affine map cannot explain.
        let rms = |t: &[f64], o: &[f64], y: &[f64]| {
            let one = vec![1.0; t.len()];
            let mut r = y.to_vec();
            for _ in 0..30 {
                for z in [t, o] {
                    let c = polyfit(z, &r, &one, 1);
                    r.iter_mut().zip(z).for_each(|(r, z)| *r -= polyval(&c, *z));
                }
            }
            (r.iter().map(|v| v * v).sum::<f64>() / r.len() as f64).sqrt() / self.pw
        };
        (rms(&us, &vs, &aa), rms(&vs, &us, &bb))
    }
    /// How far lines of text stray from straight, level and parallel ones.
    fn bow(&self, p: &Sheet) -> f64 {
        const N: usize = 21;
        let at = |i: usize| 0.05 + 0.045 * i as f64;
        let mut sum = 0.0;
        for j in 0..N {
            let row: Vec<f64> = (0..N)
                .map(|i| {
                    let q = p.at(at(i), at(j));
                    self.flat(q.x * self.w as f64, q.y * self.w as f64).2
                })
                .collect();
            let mean = row.iter().sum::<f64>() / N as f64;
            sum += row.iter().map(|b| (b - mean) * (b - mean)).sum::<f64>();
        }
        (sum / (N * N) as f64).sqrt() / self.pw
    }
}

fn run(m: &Img) -> Vec<Page> {
    process_img(m, &Options::default()).unwrap()
}
fn sheets(m: &Img, mode: PageMode, rel: Option<&Relief>) -> Vec<Sheet> {
    let s = detect(&shrink(m, 1200).unwrap(), mode, rel).unwrap().sheets;
    assert_eq!(s.len(), 2);
    s
}

#[test]
fn flattens_known_geometry() {
    let s = Scene::new(3000);
    let src = s.shoot(false);
    for mut p in sheets(&src, PageMode::Auto, None) {
        p.align(&src);
        let (x, y) = s.flatness(&p);
        println!("{:?} dx {x:.4} dy {y:.4}", p.side);
        assert!(y <= 0.0025 && x <= 0.008, "{:?} not flat: {x} {y}", p.side);
        assert!((p.w / p.h / (s.pw / s.ph) - 1.0).abs() < 0.03, "aspect ratio");
    }
}

/// The true focal length is not known exactly; geometry must tolerate a wrong guess.
#[test]
fn tolerates_focal_error() {
    for k in [0.8, 1.25] {
        let s = Scene { focal: FOCAL_RATIO * k, ..Scene::new(3000) };
        let src = s.shoot(false);
        for mut p in sheets(&src, PageMode::Auto, None) {
            p.align(&src);
            p.plumb(&src);
            let (x, y) = s.flatness(&p);
            assert!(y <= 0.004 && x <= 0.012, "focal x{k} {:?}: {x} {y}", p.side);
        }
    }
}

#[test]
fn laser_flattening() {
    for (name, rise, tall, base, off, want, improve) in [
        ("exact rig", 0.055, false, 1.0, 0.0, 0.0012, false),
        ("thick book", 0.12, false, 1.0, 0.0, 0.002, false),
        ("rig 12% off", 0.055, false, 1.12, 0.004, 0.002, false),
        ("edges out of view", 0.055, true, 1.0, 0.0, 0.002, true),
        ("thick, edges hidden", 0.12, true, 1.0, 0.0, 0.003, true),
    ] {
        let mut s = Scene::book(3000, rise);
        s.tilt = 0.006;
        if tall {
            s.ph = s.w as f64 * 0.9; // taller than the view: the outline says nothing
            s.page = [1, 2].map(|k| pseudo_page(s.pw as usize, s.ph as usize, k));
        }
        let src = s.shoot(false);
        let rel = laser::measure(&s.laser(&src, 1536, base, off), &shrink(&src, 1536).unwrap(), &Rig::default()).expect(name);
        for (a, b) in sheets(&src, PageMode::Double, Some(&rel)).iter().zip(sheets(&src, PageMode::Double, None)) {
            let ((x, y), (without, _)) = (s.flatness(a), s.flatness(&b));
            println!("{name} {:?} dx {x:.4} dy {y:.4}, outline only {without:.4}", a.side);
            assert!(a.laser && x <= want && y <= 0.003 && (!improve || x <= without * 0.6), "{name} {:?}: {x} {y} {without}", a.side);
        }
    }
}

#[test]
fn pictures_without_lines_give_none() {
    let m = shrink(&Scene::new(3000).shoot(false), 1536).unwrap();
    assert!(laser::measure(&m, &m, &Rig::default()).is_none());
}

#[test]
fn finger_is_removed_and_flagged() {
    let s = Scene::new(3000);
    for f in [false, true] {
        let p = run(&s.shoot(f));
        assert_eq!((p[0].finger, p[1].finger, p[0].covered), (f, false, f));
    }
}

#[test]
fn paper_turns_white() {
    for p in run(&Scene::new(3000).shoot(false)) {
        let (pix, w, h) = jpeg::decode(&p.jpeg, 4).unwrap();
        let white = pix.chunks_exact(3).filter(|p| p[0] > 245).count();
        assert!(white * 10 > w * h * 6, "{:?} is not clean", p.side);
    }
}

#[test]
fn garbage_is_refused() {
    for b in [&b""[..], b"\xff", b"not a jpeg at all"] {
        assert!(process(b, None, None, &[], &|_| None, &Options::default()).is_err());
    }
    assert!(process_img(&blank(800, 600), &Options::default()).is_err());
}

/// A warm shadow over text must never be mistaken for a finger: that would erase words.
#[test]
fn warm_shadow_is_not_a_finger() {
    let mut m = Scene::new(3000).shoot(false);
    let w = m.w;
    for (i, p) in m.pix.chunks_exact_mut(3).enumerate() {
        let d = (((i % w) as f64 - 480.0) / 420.0).powi(2) + (((i / w) as f64 - 1700.0) / 420.0).powi(2);
        if d < 1.0 {
            p[1] = (p[1] as f64 * (1.0 - 0.06 * (1.0 - d))) as u8;
            p[2] = (p[2] as f64 * (1.0 - 0.18 * (1.0 - d))) as u8;
        }
    }
    assert!(run(&m).iter().all(|p| !p.finger));
}

#[test]
fn finger_cot() {
    let p = run(&Scene { cot: true, ..Scene::new(3000) }.shoot(false));
    assert!(p[0].finger && !p[1].finger);
    let (pix, ..) = jpeg::decode(&p[0].jpeg, 8).unwrap();
    assert!(pix.chunks_exact(3).all(|p| ycc(p).1 >= -40.0), "yellow left");
}

/// Whenever a finger overlaps words, the page must be flagged, wherever the finger is.
#[test]
fn covered_text_is_always_flagged() {
    let (mut flagged, mut extra) = (0, 0);
    for i in 0..24 {
        let mut s = Scene::new(2600);
        s.page[0] = pseudo_page(s.pw as usize, s.ph as usize, 2 * i + 21);
        s.tilt = (i % 5) as f64 * 0.006 - 0.012;
        s.finger = (0.105 + 0.012 * (i % 6) as f64, 0.24 + 0.024 * i as f64);
        let hid = (0..s.w * s.h)
            .filter(|k| {
                let (x, y) = ((k % s.w) as f64, (k / s.w) as f64);
                if s.under_finger(x, y) >= 1.0 {
                    return false;
                }
                let (side, a, b) = s.flat(x, y);
                side == 0 && s.on_page(a, b) && s.ink(0, a, b)[0] < 60
            })
            .count();
        let p = run(&s.shoot(true));
        assert!(hid <= 60 || p[0].covered, "finger at {:?} hid {hid} px of ink without a warning", s.finger);
        if hid > 60 {
            flagged += 1;
        } else if p[0].covered {
            extra += 1;
        }
    }
    assert!(flagged >= 5 && extra <= 6, "warnings are not useful: {flagged}, extra {extra}");
}

/// Lettering that is seen beside a finger stays, or the page says that some is missing.
#[test]
fn what_is_seen_beside_a_finger_is_not_lost_unsaid() {
    let mut r = Rand(7);
    let mut lost = Vec::new();
    for i in 0..60 {
        let mut s = Scene::new(3000);
        s.page[0] = pseudo_page(s.pw as usize, s.ph as usize, 2 * i + 21);
        s.tilt = 0.012 * (r.unit() - 0.5);
        // Its tip ends where the lines begin, a little before or behind.
        s.finger = (0.118 + 0.03 * r.unit(), 0.22 + 0.55 * r.unit());
        let page = |m: &Img| {
            let p = run(m).swap_remove(0);
            let (pix, w, h) = jpeg::decode(&p.jpeg, 1).unwrap();
            (pix, w, h, p.covered)
        };
        let (pix, w, h, covered) = page(&s.shoot(true));
        s.ghost = true;
        let (seen, w0, h0, _) = page(&s.shoot(false));
        assert!(w.abs_diff(w0) < 12 && h.abs_diff(h0) < 12);
        let near = |d: usize, n: usize| d.saturating_sub(6)..(d + 7).min(n);
        let gone = (0..h.min(h0)).flat_map(|y| (0..w.min(w0)).map(move |x| (x, y))).filter(|&(x, y)| seen[(y * w0 + x) * 3] < 100 && near(y, h).all(|y| near(x, w).all(|x| pix[(y * w + x) * 3] > 200))).count();
        if gone > 8 && !covered {
            lost.push((s.finger, gone));
        }
    }
    assert!(lost.is_empty(), "print is gone beside the finger at {lost:?}");
}

/// A photo of a curved book and its laser image, as JPEGs.
pub fn pair() -> (Vec<u8>, Vec<u8>) {
    let s = Scene::book(7424, 0.05);
    let src = s.shoot(false);
    let l = s.laser(&src, 1536, 1.0, 0.0);
    let jpg = |m: &super::img::Img| crate::jpeg::encode(&m.pix, m.w, m.h, 3, 90).unwrap();
    (jpg(&src), jpg(&l))
}

/// The same, taken while the left page moved by so many of 3000 pixels.
pub fn moving(right: usize, down: usize) -> (Vec<u8>, Vec<u8>) {
    let s = Scene::new(3000);
    let [still, mut src] = [(); 2].map(|_| s.shoot(false));
    let l = s.laser(&src, 1536, 1.0, 0.0);
    let n = right.max(down).max(1);
    par::rows_mut(&mut src.pix, s.w * 3, |y0, out| {
        for (i, d) in out.iter_mut().enumerate().filter(|(i, _)| i / 3 % s.w < s.w / 2) {
            let (x, y) = (i / 3 % s.w, y0 + i / 3 / s.w);
            *d = ((0..n).map(|k| still.at(x.saturating_sub(k * right / n), y.saturating_sub(k * down / n))[i % 3] as usize).sum::<usize>() / n) as u8;
        }
    });
    let jpg = |m: &Img| crate::jpeg::encode(&m.pix, m.w, m.h, 3, 90).unwrap();
    (jpg(&src), jpg(&l))
}

/// A calibration as the scanner stores it, for a scanner like `LINES`.
fn blob() -> Vec<u8> {
    let mut v = vec![0f32; 41508 / 4];
    v[..5].copy_from_slice(&[0.1, 2026.0, 1.0, 2.0, 3.0]);
    v[8..18].copy_from_slice(&[0.091127, -17.689, 0.21555, -7.7788, 0.01357, 10.744, -0.00021249, -1.9276, -60.283, -81.397]);
    v[28..38].copy_from_slice(&[0.17236, -7.1233, 0.1044, 1.7063, -0.004413, 29.73, -0.00095869, -3.5562, -98.537, -144.5]);
    v.iter().flat_map(|v| v.to_le_bytes()).collect()
}

#[test]
fn reads_the_makers_calibration() {
    let (own, typical) = (Rig::new(&blob()), Rig::default());
    assert!(own.calibrated() && !typical.calibrated());
    for k in 0..3 {
        for x in [0.05, 0.4, 0.95] {
            for up in [0.0, 0.03, 0.07] {
                let y = LINES[k].home(x) - up;
                let (a, b) = (own.depth(k, x, y), typical.depth(k, x, y));
                assert!((a - b).abs() < 0.004, "line {k} at {x}, {up}: {a} {b}");
            }
        }
    }
    // A scanner whose lines lie elsewhere carries the middle line along.
    let mut b = blob();
    for at in [15, 35] {
        let c = f32::from_le_bytes(b[(at - 4) * 4..][..4].try_into().unwrap());
        b[(at - 4) * 4..][..4].copy_from_slice(&(c - 0.3).to_le_bytes());
    }
    let moved = Rig::new(&b);
    assert!(moved.calibrated() && (moved.home(1, 0.5) - LINES[1].home(0.5)).abs() > 0.002);
    // Anything odd is not believed.
    let mut wild = blob();
    wild[9 * 4..][..4].copy_from_slice(&(17f32).to_le_bytes());
    for b in [&b""[..], &blob()[..100], &vec![0; 41508], &vec![255; 41508], &wild] {
        assert!(!Rig::new(b).calibrated());
    }
}

#[test]
fn knows_the_size_of_the_paper() {
    let s = Scene::new(3000);
    let src = s.shoot(false);
    let code = |m: &Img| jpeg::encode(&m.pix, m.w, m.h, 3, 95).unwrap();
    let o = Options { pages: PageMode::Double, trim: 0.0, ..Options::default() };
    let (pages, _) = process(&code(&src), Some(&code(&s.laser(&src, 1536, 1.0, 0.0))), Some(&blob()), &[], &|_| None, &o).unwrap();
    assert_eq!(pages[0].dpi, pages[1].dpi);
    for p in pages {
        let real = s.ph / s.w as f64 * VIEW / 25.4;
        let printed = p.h as f64 / p.dpi.unwrap();
        assert!((printed / real - 1.0).abs() < 0.015, "{printed} inches, not {real}");
    }
}

#[test]
fn pictures_are_not_taken_for_text() {
    let mut r = Rand(5);
    let mut s = Scene::new(3000);
    for m in &mut s.page {
        for _ in 0..70 {
            let (x, y, size, c) = (r.below(m.w), r.below(m.h), 20 + r.below(m.w / 5), 60 + r.below(150) as u8);
            for yy in y.saturating_sub(size)..(y + size).min(m.h) {
                for xx in x.saturating_sub(size)..(x + size).min(m.w) {
                    if xx.abs_diff(x).pow(2) + yy.abs_diff(y).pow(2) < size * size {
                        m.pix[(yy * m.w + xx) * 3..][..3].fill(c);
                    }
                }
            }
        }
    }
    let src = s.shoot(false);
    let rel = laser::measure(&s.laser(&src, 1536, 1.0, 0.0), &shrink(&src, 1536).unwrap(), &Rig::default()).unwrap();
    for p in sheets(&src, PageMode::Double, Some(&rel)) {
        let mut a = p.clone();
        a.align(&src);
        let (before, after) = (s.bow(&p), s.bow(&a));
        assert!(after < before + 0.001, "{:?}: {before} became {after}", p.side);
    }
}

#[test]
fn text_corrects_the_laser() {
    let s = Scene { warp: 0.004, tilt: 0.006, ..Scene::new(3000) };
    let src = s.shoot(false);
    let rel = laser::measure(&s.laser(&src, 1536, 1.03, 0.001), &shrink(&src, 1536).unwrap(), &Rig::default()).unwrap();
    for p in sheets(&src, PageMode::Double, Some(&rel)) {
        let mut a = p.clone();
        a.align(&src);
        let (before, after) = (s.bow(&p), s.bow(&a));
        assert!(after < 0.0006 && before > 0.002, "{:?}: {before} became {after}", p.side);
    }
}

/// Where the outer lower part of a page was measured wrongly, margins lean there and only there.
#[test]
fn sides_of_print_stand_upright() {
    let mut s = Scene::new(3000);
    let off = |x: f64, y: f64| 0.1 * (1.0 - x) * (y - 0.3).max(0.0).powi(2); // shares of the page
    for m in &mut s.page {
        let (w, old) = (m.w, m.pix.to_vec());
        for (i, p) in m.pix.chunks_exact_mut(3).enumerate() {
            let (x, y) = (i % w, i / w);
            let from = x as f64 + off(x as f64 / w as f64, y as f64 / m.h as f64) * w as f64;
            p.copy_from_slice(&old[(y * w + (from as usize).min(w - 1)) * 3..][..3]);
        }
    }
    let src = s.shoot(false);
    for mut p in sheets(&src, PageMode::Double, None) {
        p.align(&src);
        let lean = |p: &Sheet| {
            let mut most = 0f64;
            for u in [0.15, 0.4, 0.6, 0.85] {
                let place = |v: f64| {
                    let q = p.at(u, v);
                    let (side, a, b) = s.flat(q.x * s.w as f64, q.y * s.w as f64);
                    let x = if side == 0 { 1.0 - a / s.pw } else { a / s.pw };
                    x + off(x, b / s.ph)
                };
                let x: Vec<f64> = (2..19).map(|k| place(k as f64 / 20.0)).collect();
                most = most.max(x.iter().copied().fold(f64::MIN, f64::max) - x.iter().copied().fold(f64::MAX, f64::min));
            }
            most
        };
        let before = lean(&p);
        p.plumb(&src);
        let after = lean(&p);
        println!("{:?}: {before:.4} became {after:.4}", p.side);
        assert!(before > 0.02 && after < before / 2.0, "{:?}: {before} became {after}", p.side);
    }
}

/// The pages below stick out beside the one on top. They lie farther from the camera and so look
/// smaller, which is how they are told from a dark strip printed along the side of a page.
#[test]
fn stack_of_pages_is_left_out() {
    const OUT: usize = 90;
    let s = Scene::book(3000, 0.1);
    let plain = s.shoot(false);
    let draw = |deep: f64, line: u8| {
        let mut m = Img::scratch(plain.w, plain.h);
        m.pix.copy_from_slice(&plain.pix);
        let side: Vec<Option<usize>> = m.pix.chunks_exact(plain.w * 3).map(|row| (0..plain.w).find(|&x| row[x * 3] > 70).filter(|&x| x > 100 && x < plain.w / 4)).collect();
        let on: Vec<usize> = (0..plain.h).filter(|&y| side[y].is_some()).collect();
        let (y0, y1) = (on[0] as f64, on[on.len() - 1] as f64);
        for y in on {
            let row = &mut m.pix[y * plain.w * 3..][..plain.w * 3];
            for k in 5..OUT {
                let less = deep * k as f64 / OUT as f64;
                if y as f64 > y0 + less && (y as f64) < y1 - less {
                    row[(side[y].unwrap() - k) * 3..][..3].fill(if k % 9 < 2 { line } else { 140 });
                }
            }
        }
        m
    };
    // Its height above the desk, as the camera sees it.
    let deep = plain.h as f64 / 2.0 * s.z[(s.pw * 0.97) as usize] / (s.focal * s.w as f64);
    let left = |m: &Img| { let s = sheets(m, PageMode::Double, None); [0.2, 0.8].map(|v| s[0].at(0.0, v).x) };
    let (a, stack, strip) = (left(&plain), left(&draw(deep, 95)), left(&draw(0.0, 140)));
    for i in 0..2 {
        assert!((a[i] - stack[i]).abs() < 0.004, "{} became {}, deep {deep}", a[i], stack[i]);
        assert!(a[i] - strip[i] > 0.02, "{} became {}", a[i], strip[i]);
    }
}

/// Pages are found on desks as bright as paper; where there is only a desk, none are.
#[test]
fn pages_are_found_on_bright_desks() {
    let s = Scene::new(3000);
    let dark = shrink(&s.shoot(false), 1200).unwrap();
    let place = |p: &[Sheet]| -> Vec<Pt> { p.iter().flat_map(|p| [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(u, v)| p.at(u, v))).collect() };
    let want = place(&detect(&dark, PageMode::Auto, None).unwrap().sheets);
    for desk in [[176.0, 132.0, 88.0], [150.0, 150.0, 150.0], [90.0, 130.0, 190.0], [226.0, 224.0, 220.0f64]] {
        let k = s.w as f64 / dark.w as f64;
        let paint = |book: bool| {
            let mut m = blank(dark.w, dark.h);
            let mut r = Rand(7);
            for (i, p) in m.pix.chunks_exact_mut(3).enumerate() {
                let (x, y) = ((i % dark.w) as f64, (i / dark.w) as f64);
                let on = |x: f64, y: f64| {
                    let (_, a, b) = s.flat(x * k, y * k);
                    s.on_page(a, b)
                };
                if book && on(x, y) {
                    p.copy_from_slice(&dark.pix[i * 3..i * 3 + 3]);
                    continue;
                }
                let near = if book && on(x - 3.0, y - 3.0) { 0.6 } else { 1.0 }; // the book's shadow
                let wave = 1.0 - 0.15 * (x / 300.0).sin() * (y / 200.0).cos();
                for (p, c) in p.iter_mut().zip(desk) {
                    *p = (c * wave * near + r.normal() * 1.5).clamp(0.0, 255.0) as u8;
                }
            }
            m
        };
        let got = place(&detect(&paint(true), PageMode::Auto, None).unwrap().sheets);
        assert_eq!(got.len(), want.len(), "{desk:?}");
        for (a, b) in want.iter().zip(&got) {
            assert!((a.x - b.x).hypot(a.y - b.y) < 0.01, "{desk:?}: {a:?} became {b:?}");
        }
        assert_eq!(detect(&paint(false), PageMode::Auto, None).err().as_deref(), Some(NO_PAGE), "{desk:?}");
    }
}

/// A page that is turned between the photo and its laser image must not lend its shape to the
/// page on the photo. The other side is still measured.
#[test]
fn a_page_turned_too_early_is_not_measured() {
    let s = Scene::new(3000);
    let src = s.shoot(false);
    let plain = shrink(&src, 1536).unwrap();
    let still = s.laser(&src, 1536, 1.0, 0.0);
    let mut turned = Img::scratch(still.w, still.h);
    let half = still.w / 2;
    for y in 0..still.h {
        for x in 0..still.w {
            let from = if x < half { (x * 7 / 10, (y + 90).min(still.h - 1)) } else { (x, y) }; // other print, elsewhere
            turned.pix[(y * still.w + x) * 3..][..3].copy_from_slice(still.at(from.0, from.1));
        }
    }
    let used = |lit: &Img| {
        let (rel, _) = laser::read(lit, &plain, &Rig::default());
        detect(&shrink(&src, 1200).unwrap(), PageMode::Double, rel.as_ref()).unwrap().sheets.iter().map(|p| p.laser).collect::<Vec<_>>()
    };
    assert_eq!(used(&still), [true, true]);
    assert_eq!(used(&turned), [false, true]);
}

/// The gutter leaves a long thin line beside the page. A frame or text farther in stays.
#[test]
fn a_line_along_the_gutter_is_wiped() {
    let mut m = blank(1600, 2200);
    m.pix.fill(255);
    let dot = |m: &mut Img, x: usize, y: usize| m.pix[(y * 1600 + x) * 3..][..3].fill(60);
    for y in 0..900 {
        (0..4).for_each(|k| dot(&mut m, 1550 + y / 40 + k, y)); // the gutter, drifting off the page
        (0..4).for_each(|k| dot(&mut m, 1400 + k, 600 + y)); // a rule
        (0..4).for_each(|k| dot(&mut m, 60 + y / 5 * 5 / 4 + k, 1600 + y % 5)); // print near the other side
    }
    super::clean::tidy(&mut m, [1.0 / 9.0; 4], true, None, 16.0);
    let dark = |x0: usize, x1: usize, y0: usize, y1: usize| (y0..y1).any(|y| (x0..x1).any(|x| m.at(x, y)[0] < 200));
    assert!(!dark(1500, 1600, 0, 2200) && dark(1395, 1410, 600, 620) && dark(1395, 1410, 1480, 1500) && dark(60, 100, 1600, 1606));
}

/// What is printed at the border of a page stays: lines that run off it, dashes along it. Shade,
/// the dashes that the gutter leaves and dark slivers go.
#[test]
fn print_at_the_border_stays_and_junk_goes() {
    let mut m = blank(1600, 2200);
    m.pix.fill(255);
    let mut fill = |x0: usize, x1: usize, y0: usize, y1: usize, v: u8| (y0..y1).for_each(|y| m.pix[(y * 1600 + x0) * 3..(y * 1600 + x1) * 3].fill(v));
    (0..450).for_each(|y| fill(1300 + y * 2 / 3, (1330 + y * 2 / 3).min(1600), y, y + 1, 20)); // a line across a corner
    fill(1562, 1574, 900, 1900, 20); // a rule
    (0..200).for_each(|y| fill(0, 30 + y / 4, 1990 + y, 1991 + y, 232)); // shade in a corner
    (1200..1900).step_by(20).for_each(|y| fill(20 + y / 60, 24 + y / 60, y, y + 10, 150)); // the gutter
    fill(1570, 1600, 1950, 2150, 40); // the desk
    super::clean::tidy(&mut m, [1.0 / 9.0; 4], true, None, 16.0);
    let dark = |x0: usize, x1: usize, y0: usize, y1: usize| (y0..y1).flat_map(|y| (x0..x1).map(move |x| (x, y))).filter(|&(x, y)| m.at(x, y)[0] < 250).count();
    let line: usize = (0..450).map(|y| dark(1300 + y * 2 / 3, (1330 + y * 2 / 3).min(1600), y, y + 1)).sum();
    let drawn: usize = (0..450).map(|y| 30.min(300 - y * 2 / 3)).sum();
    assert_eq!((line, dark(1562, 1574, 900, 1900)), (drawn, 12 * 1000), "print was lost");
    assert_eq!((dark(0, 200, 1920, 2200), dark(0, 100, 1200, 1900), dark(1500, 1600, 1920, 2200)), (0, 0, 0), "junk was left");
    let mut m = blank(1600, 2200);
    m.pix.fill(255);
    for y in (200..1160).filter(|y| y % 80 < 40) {
        m.pix[(y * 1600 + 40) * 3..(y * 1600 + 46) * 3].fill(20); // dashes to cut along
    }
    super::clean::tidy(&mut m, [1.0 / 9.0; 4], true, None, 16.0);
    assert_eq!((200..1160).filter(|y| m.at(43, *y)[0] < 250).count(), 480, "dashes were lost");
}

/// Dark covers and brown paper on a dark desk are pages, not only what is bright on them.
#[test]
fn dark_covers_and_brown_pages_are_found_whole() {
    for (paper, panel) in [([52u8, 24, 26], [225u8, 222, 215]), ([176, 148, 116], [118, 100, 80])] {
        let mut m = blank(1200, 900);
        let mut r = Rand(3);
        for (i, p) in m.pix.chunks_exact_mut(3).enumerate() {
            let (x, y) = ((i % 1200) as f64, (i / 1200) as f64);
            let (a, b) = (x + 0.03 * y - 320.0, y - 0.03 * x - 60.0); // a little askew
            let c = match (a, b) {
                (a, b) if (100.0..440.0).contains(&a) && (150.0..560.0).contains(&b) => panel,
                (a, b) if (0.0..540.0).contains(&a) && (0.0..740.0).contains(&b) => paper,
                _ => [9, 9, 10],
            };
            (0..3).for_each(|k| p[k] = (c[k] as f64 + r.normal() * 1.5).clamp(0.0, 255.0) as u8);
        }
        let p = detect(&m, PageMode::Auto, None).unwrap().sheets;
        assert_eq!(p.len(), 1, "{paper:?}");
        for (u, v, x, y) in [(0.0, 0.0, 0.0, 0.0), (1.0, 0.0, 540.0, 0.0), (0.0, 1.0, 0.0, 740.0), (1.0, 1.0, 540.0, 740.0)] {
            let q = p[0].at(u, v);
            let (px, py) = (q.x * 1200.0, q.y * 1200.0);
            let (a, b) = (px + 0.03 * py - 320.0, py - 0.03 * px - 60.0);
            assert!((a - x).hypot(b - y) < 16.0, "{paper:?}: corner {u} {v} is at {a:.0},{b:.0}, not {x},{y}");
        }
    }
}

/// A hand flat on the left page costs neither page, and the left one is flagged.
#[test]
fn a_hand_on_a_page_costs_no_page() {
    let s = Scene::new(3000);
    let plain = s.shoot(false);
    let place = |p: &[Sheet]| -> Vec<Pt> { p.iter().flat_map(|p| [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(u, v)| p.at(u, v))).collect() };
    let want = place(&sheets(&plain, PageMode::Auto, None));
    let mut m = blank(plain.w, plain.h);
    m.pix.copy_from_slice(&plain.pix);
    for y in 0..m.h {
        for x in 0..m.w {
            // An arm from the left edge, slanting down, that ends in the middle of the page.
            let (u, v) = (x as f64 / m.w as f64, y as f64 / m.w as f64);
            if u < 0.40 && (v - 0.33 - 0.35 * u).abs() < 0.11 * (1.0 - u) {
                m.pix[(y * plain.w + x) * 3..][..3].copy_from_slice(&[196, 142, 118]);
            }
        }
    }
    let got = sheets(&m, PageMode::Auto, None);
    assert_eq!(got.iter().map(|s| s.hand).collect::<Vec<_>>(), [true, false]);
    for (a, b) in want.iter().zip(&place(&got)) {
        assert!((a.x - b.x).hypot(a.y - b.y) < 0.012, "{a:?} became {b:?}");
    }
    let p = run(&m);
    assert_eq!((p[0].covered, p[1].covered, p[1].finger), (true, false, false));
}

/// A finished page, brought in as a picture, keeps the print that stands close to its rim, and
/// no block of print is taken for the page.
#[test]
fn a_page_that_fills_the_picture_is_kept_whole() {
    for (w, h) in [(380, 580), (1500, 2100)] {
        let mut m = blank(w, h);
        m.pix.fill(255);
        let mut r = Rand(5);
        let k = w / 95;
        for line in 0..h / (4 * k) - 2 {
            let from = if line % 5 == 0 { 6 * k } else { k };
            for x in from..w - 3 * k {
                for y in 0..2 * k {
                    if (x / k + line) % 7 != 0 && r.unit() < 0.45 {
                        m.pix[(((line * 4 + 4) * k + y) * w + x) * 3..][..3].fill(20);
                    }
                }
            }
        }
        let count = |m: &Img, x1: usize| (0..m.h).map(|y| (0..x1).filter(|&x| m.at(x, y)[0] < 128).count()).sum::<usize>();
        let had = count(&m, w / 20);
        let p = run(&m);
        assert_eq!(p.len(), 1);
        let (pix, pw, ph) = jpeg::decode(&p[0].jpeg, 1).unwrap();
        let left = count(&Img { w: pw, h: ph, pix }, pw / 20);
        assert!(pw + 3 >= w && ph + 3 >= h && left * 10 > had * 8, "{w}x{h} became {pw}x{ph}, {left} of {had} dark spots");
    }
}

/// A lamp mirrored in glossy paper leaves white spots and, from sharpening, black ones.
#[test]
fn specks_in_glare_go_and_print_stays() {
    let s = Scene::book(7424, 0.05);
    let clean = s.shoot(false);
    let mut lit = s.laser(&clean, 1536, 1.0, 0.0);
    let mut same = Img::scratch(clean.w, clean.h);
    same.pix.copy_from_slice(&clean.pix);
    assert!(super::glare::clear(&mut same, Some(&lit), true).is_empty() && *same.pix == *clean.pix);
    let spot = |x: f64, y: f64| (x - 0.3).abs() < 0.018 && (y - 0.35).abs() < 0.04; // shares of the width
    let mut r = Rand(3);
    let mut m = same;
    let mut specks = vec![false; m.w * m.h];
    for (y, x) in (0..m.h / 5).flat_map(|y| (0..m.w / 5).map(move |x| (y * 5, x * 5))) {
        let v = match r.below(10) {
            _ if !spot(x as f64 / 7424.0, y as f64 / 7424.0) => continue,
            0..=5 => 255,
            6..=7 => 0,
            _ => continue,
        };
        for k in (0..25).map(|k| (y + k / 5) * m.w + x + k % 5) {
            m.pix[k * 3..][..3].fill(v);
            specks[k] = v == 0;
        }
    }
    // The second picture is brighter there, and its print is still dark.
    for y in 0..lit.h {
        for x in (0..lit.w).filter(|&x| spot(x as f64 / 1536.0, y as f64 / 1536.0)) {
            let p = &mut lit.pix[(y * 1536 + x) * 3..][..3];
            match p[1] {
                121.. => p.fill(200 + r.below(55) as u8),
                v => p.fill(v / 2), // the scanner sharpens this one too
            }
        }
    }
    let ink: Vec<bool> = clean.pix.chunks_exact(3).map(|p| p[1] < 110).collect();
    let by_ink = dilate(&ink, m.w, m.h, 15, true);
    let count = |m: &Img, on: &dyn Fn(usize) -> bool| (0..m.w * m.h).filter(|&k| on(k) && m.pix[k * 3 + 1] < 110).count() as f64;
    let (junk, print) = (|k: usize| specks[k] && !by_ink[k], |k: usize| ink[k] && spot((k % 7424) as f64 / 7424.0, (k / 7424) as f64 / 7424.0));
    let before = (count(&m, &junk), count(&m, &print));
    let found = super::glare::clear(&mut m, Some(&lit), true);
    let after = (count(&m, &junk), count(&m, &print));
    assert!(before.0 > 5000.0 && before.1 > 5000.0, "{before:?}");
    assert!(after.0 < 0.05 * before.0 && after.1 > 0.95 * before.1, "{before:?} became {after:?}");
    assert!(found.len() > 100 && found.iter().all(|p| (p.x - 0.3).abs() < 0.03 && (p.y - 0.35).abs() < 0.06));
}

/// Print under a lamp comes back from an earlier photo of the same page, and only from that.
#[test]
fn a_retake_shows_what_a_lamp_hid() {
    const W: usize = 4640;
    let shoot = |tilt: f64, seed: u64, spot: Option<(f64, f64)>| {
        let mut s = Scene::new(W);
        s.tilt = tilt;
        s.page = [seed, seed + 1].map(|k| pseudo_page(s.pw as usize, s.ph as usize, k));
        let mut m = s.shoot(false);
        let mut r = Rand(seed);
        for k in 0..W * m.h {
            let (x, y) = ((k % W) as f64 / W as f64, (k / W) as f64 / W as f64);
            if spot.is_some_and(|(u, v)| ((x - u) / 0.02).powi(2) + ((y - v) / 0.04).powi(2) < 1.0) && r.below(10) < 8 {
                m.pix[k * 3..][..3].fill(255);
            }
        }
        jpeg::encode(&m.pix, m.w, m.h, 3, 92).unwrap()
    };
    let look = |jpg: &[u8], older: super::pipeline::Older| {
        let p = process(jpg, None, None, &[], older, &Options::default()).unwrap().0.remove(1);
        let (pix, w, h) = jpeg::decode(&p.jpeg, 1).unwrap();
        (Img { w, h, pix }, p.glare)
    };
    let hidden = shoot(0.012, 1, Some((0.68, 0.33)));
    let (want, _) = look(&shoot(0.012, 1, None), &|_| panic!("nothing is hidden"));
    let ink = |m: &Img| m.pix.chunks_exact(3).map(|p| p[1] < 110).collect::<Vec<_>>();
    let wide = |m: &Img| dilate(&ink(m), m.w, m.h, 3, true);
    let there = |k: usize| (k % want.w).abs_diff(want.w / 2) < want.w / 3 && (k / want.w).abs_diff(want.h / 2) < want.h / 3;
    let differ = |m: &Img| {
        assert_eq!((m.w, m.h), (want.w, want.h));
        let miss = |a: Vec<bool>, b: Vec<bool>| (0..a.len()).filter(|&k| a[k] && !b[k] && there(k)).count();
        miss(ink(&want), wide(m)) + miss(ink(m), wide(&want))
    };
    let (alone, glare) = look(&hidden, &|_| None);
    let bad = differ(&alone);
    assert!(glare && bad > 2000, "{bad}");
    let other = |tilt, seed, spot| {
        let old = shoot(tilt, seed, Some(spot));
        look(&hidden, &|k| (k == 0).then(|| (old.clone(), None)))
    };
    let (both, glare) = other(0.03, 1, (0.74, 0.5));
    assert!(!glare && differ(&both) * 50 < bad, "{glare} {bad} became {}", differ(&both));
    let (same, glare) = other(0.012, 1, (0.68, 0.33));
    assert!(glare && differ(&same) <= bad * 11 / 10, "hidden in both");
    let (stray, glare) = other(0.03, 5, (0.74, 0.5));
    assert!(glare && *stray.pix == *alone.pix, "another page was taken over");
    // Two pages of a book may share a picture, and it may be there that something is hidden.
    let mut s = Scene::new(W);
    s.tilt = 0.03;
    s.page = [1, 2].map(|k| pseudo_page(s.pw as usize, s.ph as usize, k));
    let (w, h) = (s.pw as usize, s.ph as usize);
    for (k, page) in s.page.iter_mut().enumerate() {
        let other = pseudo_page(w, h, 5 + k as u64);
        for y in (0..h).filter(|y| !(h / 8..h * 5 / 8).contains(y)) {
            page.pix[y * w * 3..][..w * 3].copy_from_slice(&other.pix[y * w * 3..][..w * 3]);
        }
    }
    let m = s.shoot(false);
    let old = jpeg::encode(&m.pix, m.w, m.h, 3, 92).unwrap();
    let (mixed, glare) = look(&hidden, &|k| (k == 0).then(|| (old.clone(), None)));
    assert!(glare && *mixed.pix == *alone.pix, "a page that shares a picture was taken over");
}

/// The fast ways to grow a mask, find regions and take means do what the plain ones would.
#[test]
fn masks_regions_and_means_match_the_plain_way() {
    let mut r = Rand(9);
    for (w, h) in [(1, 1), (7, 30), (64, 9), (101, 57)] {
        for share in [2, 5, 9] {
            let m: Vec<bool> = (0..w * h).map(|_| r.below(10) < share).collect();
            let square = |k: usize, s: usize| {
                let (x, y) = (k % w, k / w);
                (y.saturating_sub(s)..(y + s + 1).min(h)).flat_map(move |b| (x.saturating_sub(s)..(x + s + 1).min(w)).map(move |a| b * w + a))
            };
            for s in [0, 1, 3, 12, 40] {
                for want in [true, false] {
                    let plain: Vec<bool> = (0..w * h).map(|k| square(k, s).any(|e| m[e] == want) == want).collect();
                    assert!(dilate(&m, w, h, s, want) == plain, "{w}x{h} by {s} {want}");
                }
                let g: Vec<u8> = (0..w * h).map(|_| r.below(256) as u8).collect();
                let mean = |k: usize| square(k, s).map(|e| g[e] as f64).sum::<f64>() / square(k, s).count() as f64;
                assert!(super::render::box_mean(&g, w, h, s).iter().enumerate().all(|(k, &v)| v == mean(k)), "{w}x{h} by {s}");
            }
            let all = components(&m, w, h);
            let mut of = vec![0; w * h]; // the region of every pixel, from one
            all.iter().enumerate().for_each(|(n, c)| c.iter().for_each(|&k| of[k] = n + 1));
            assert!(all.iter().map(|c| c.len()).sum::<usize>() == m.iter().filter(|&&v| v).count() && all.windows(2).all(|c| c[0][0] < c[1][0]));
            // Neighbours belong together, and all of a region can be reached from its first pixel.
            assert!((0..w * h).all(|k| (of[k] > 0) == m[k] && (k % w == 0 || !m[k] || !m[k - 1] || of[k] == of[k - 1]) && (k < w || !m[k] || !m[k - w] || of[k] == of[k - w])));
            for c in &all {
                let (mut seen, mut next) = (vec![false; w * h], vec![c[0]]);
                while let Some(k) = next.pop() {
                    if m[k] && !std::mem::replace(&mut seen[k], true) {
                        next.extend([(k % w > 0).then(|| k - 1), (k % w + 1 < w).then(|| k + 1), k.checked_sub(w), (k + w < w * h).then(|| k + w)].into_iter().flatten());
                    }
                }
                assert_eq!(seen.iter().filter(|&&v| v).count(), c.len());
            }
        }
    }
}

/// Whatever was lent to a page, it passes on only what it shows by itself. Else small errors add
/// up through a book: after 220 captures, lines were bent by up to 100 pixels.
#[test]
fn what_a_page_lends_does_not_depend_on_what_was_lent_to_it() {
    let read = |f: &str| std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("demo").join(f)).unwrap();
    let mut lent = 0;
    for k in 0..3 {
        let (jpg, laser) = (read(&format!("{k}.jpg")), read(&format!("{k}.laser.jpg")));
        let make = |near: &[Shape]| process(&jpg, Some(&laser), None, near, &|_| None, &Options::default()).unwrap().0;
        let alone = make(&[]);
        let own: Vec<Shape> = alone.iter().filter_map(|p| p.shape.clone()).collect();
        // The same paper, but bent in some other way
        let wild = |s: &Shape, by: f32| {
            let mut b = s.save(1);
            for (i, v) in b[16..].chunks_exact_mut(4).enumerate() {
                let old = f32::from_le_bytes(v.try_into().unwrap());
                v.copy_from_slice(&(old + by * (i % 7) as f32 / 7.0).to_le_bytes());
            }
            Shape::read(&b, 1).unwrap()
        };
        for by in [0.0005, 0.003, -0.01] {
            let near: Vec<Shape> = own.iter().flat_map(|s| [wild(s, by), wild(s, by)]).collect();
            let bent = make(&near);
            lent += bent.iter().zip(&alone).filter(|(b, a)| b.jpeg != a.jpeg).count();
            assert!(bent.iter().map(|p| &p.shape).eq(alone.iter().map(|p| &p.shape)), "photo {k}, lent {by}");
        }
    }
    assert!(lent > 0, "nothing was lent, so this says nothing");
}
