//! What went wrong on real books, or in the hands of a reviewer, in the simulated scene.

use super::*;
use crate::core::clean::{clean, even, threshold, tidy, Field};
use crate::core::light::{self, Lit};
use crate::core::surface::{place, APART};

impl Scene {
    /// Prints an area of one colour on a page; places are shares of its width and height.
    fn print(&mut self, side: usize, (x0, y0, x1, y1): (f64, f64, f64, f64), c: [u8; 3]) {
        let m = &mut self.page[side];
        let (w, h) = (m.w as f64, m.h as f64);
        for y in (y0 * h) as usize..((y1 * h) as usize).min(m.h) {
            for x in (x0 * w) as usize..((x1 * w) as usize).min(m.w) {
                m.pix[(y * m.w + x) * 3..][..3].copy_from_slice(&c);
            }
        }
    }

    fn found(&self, src: &Img) -> Vec<Sheet> {
        let rel = laser::measure(&self.laser(src, 1536, 1.0, 0.0), &shrink(src, 1536).unwrap(), &Rig::default()).unwrap();
        sheets(src, PageMode::Double, Some(&rel))
    }

    /// Where a place on a sheet is on the page that was printed, in shares of that.
    fn place(&self, p: &Sheet, u: f64, v: f64) -> (f64, f64) {
        let q = p.at(u, v);
        let (side, a, b) = self.flat(q.x * self.w as f64, q.y * self.w as f64);
        let a = a / self.pw;
        // Beyond the gutter is the other page.
        (if side == 0 { 1.0 - a } else { a } + if side == 0 && p.side == Side::Right { -1.0 } else if side == 1 && p.side == Side::Left { 1.0 } else { 0.0 }, b / self.ph)
    }

    /// The corners of every sheet are those of the paper.
    fn check(&self, name: &str, found: &[Sheet]) {
        for p in found {
            assert!(p.laser, "{name}: {:?} was not measured", p.side);
            for (u, v) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0), (0.5, 0.0), (0.5, 1.0)] {
                let (x, y) = self.place(p, u, v);
                // Nothing can be seen right at the bottom of the gutter.
                let gutter = (u == 1.0) == (p.side == Side::Left) && u != 0.5;
                assert!((x - u).abs() < if gutter { 0.035 } else { 0.012 } && (y - v).abs() < 0.012, "{name}: {:?} at {u} {v} is {x:.3} {y:.3}", p.side);
            }
        }
    }
}

fn picture(p: &Page) -> Img {
    let (pix, w, h) = jpeg::decode(&p.jpeg, 1).unwrap();
    Img { w, h, pix }
}

/// The mean colour of an area.
fn mean(m: &Img, (x0, y0, x1, y1): (f64, f64, f64, f64)) -> [f64; 3] {
    let (w, h) = (m.w as f64, m.h as f64);
    let (mut sum, mut n) = ([0.0; 3], 0.0);
    for y in (y0 * h) as usize..(y1 * h) as usize {
        for x in (x0 * w) as usize..(x1 * w) as usize {
            sum.iter_mut().zip(m.at(x, y)).for_each(|(s, &v)| *s += v as f64);
            n += 1.0;
        }
    }
    sum.map(|s| s / n)
}

const BLACK: [u8; 3] = [33, 32, 33];

/// However askew the book lies, its surface is measured.
#[test]
fn a_book_may_lie_askew() {
    for tilt in [-0.17, -0.08, 0.08, 0.17] {
        let s = Scene { tilt, ..Scene::new(3000) };
        let src = s.shoot(false);
        let p = s.found(&src);
        s.check(&format!("tilt {tilt}"), &p);
        for p in &p {
            let (x, y) = s.flatness(p);
            assert!(x < 0.003 && y < 0.002, "tilt {tilt}: {x} {y}");
        }
    }
}

/// Where a page arches out of the picture, the rim of the picture is not its border.
#[test]
fn paper_may_run_out_of_the_picture() {
    for down in [-0.128, -0.14, 0.135] {
        let s = Scene { down, tilt: 0.02, ..Scene::book(3000, 0.09) };
        let src = s.shoot(false);
        for p in s.found(&src) {
            let (x, y) = s.flatness(&p);
            assert!(p.laser && x < 0.003 && y < 0.004, "{down} {:?}: {x} {y}", p.side);
            // All that the picture shows of the page is there.
            for u in [0.1, 0.5, 0.9] {
                for (v, out) in [(0.0, -1.0), (1.0, 1.0)] {
                    let y = p.at(u, v).y * s.w as f64;
                    let off = (s.place(&p, u, v).1 - v) * out;
                    assert!(off.abs() < 0.012 || y < 3.0 || y > s.h as f64 - 3.0, "{down} {:?} at {u} {v}: {off}", p.side);
                }
            }
        }
        // Nothing is made up for what the camera did not see.
        for p in run(&src) {
            let m = picture(&p);
            let v = if down < 0.0 { (0.3, 0.0, 0.7, 0.004) } else { (0.3, 0.996, 0.7, 1.0) };
            assert!(mean(&m, v).iter().all(|&c| c > 235.0), "{down} {:?}: {:?}", p.side, mean(&m, v));
        }
    }
}

/// Bands printed to the border belong to the page, on a desk as bright as paper too.
#[test]
fn printed_bands_are_kept() {
    for (name, desk, band) in [("blue on black", [18.0, 18.0, 20.0], [70, 90, 160]), ("black on white", [205.0, 204.0, 200.0], BLACK), ("red on white", [205.0, 204.0, 200.0], [170, 40, 40]), ("like skin on black", [18.0, 18.0, 20.0], [214, 150, 118])] {
        for at in [(0.0, 0.0, 1.0, 0.07), (0.0, 0.92, 1.0, 1.0)] {
            let mut s = Scene { desk, ..Scene::new(3000) };
            for side in [0, 1] {
                s.print(side, at, band);
            }
            let src = s.shoot(false);
            s.check(&format!("{name} {at:?}"), &s.found(&src));
        }
    }
}

/// A photo that came out too dark shows the same pages.
#[test]
fn a_dark_photo_shows_the_same_pages() {
    let s = Scene { light: 0.4, ..Scene::new(3000) };
    let src = s.shoot(false);
    s.check("dark", &s.found(&src));
    for p in run(&src) {
        let m = picture(&p);
        assert!(mean(&m, (0.3, 0.005, 0.7, 0.03)).iter().all(|&c| c > 240.0), "{:?} stays dark", p.side);
    }
}

/// In a dark photo the laser is as dark as the rest. It still tells the shape of the paper, and is not
/// taken for print that the photo has lost.
#[test]
fn the_laser_is_seen_in_a_dark_photo() {
    let mut s = Scene { tilt: 0.006, ..Scene::book(3000, 0.055) };
    s.page[0].pix.fill(235); // an empty page
    let src = s.shoot(false);
    let laser = s.laser(&src, 1536, 1.0, 0.0);
    for k in [1.0, 0.7, 0.5] {
        let (src, laser) = (brighter(&src, k), brighter(&laser, k));
        let (rel, blur) = laser::read(&laser, &src, &Rig::default());
        let (rel, blur) = (rel.unwrap_or_else(|| panic!("no lines at {k}")), blur.unwrap());
        for p in sheets(&src, PageMode::Double, Some(&rel)) {
            let (x, y) = s.flatness(&p);
            assert!(p.laser && x <= 0.0015 && y <= 0.003, "{:?} at {k}: {x} {y}", p.side);
            assert_eq!(blur.on(&p), 0, "{:?} at {k} passes for blurred", p.side);
        }
    }
}

/// With black print on both sides the gutter is where the paper is lowest.
#[test]
fn the_gutter_is_found_between_black_pictures() {
    let mut s = Scene::new(3000);
    s.print(0, (0.8, 0.1, 1.0, 0.9), BLACK);
    s.print(1, (0.0, 0.1, 0.25, 0.9), BLACK);
    let src = s.shoot(false);
    s.check("black gutter", &s.found(&src));
}

/// The pages of a book are as tall as each other: a hand over the lower border at the gutter
/// does not make one shorter.
#[test]
fn both_pages_are_as_tall_at_the_gutter() {
    let s = Scene::new(3000);
    let mut m = s.shoot(false);
    let w = m.w;
    for (i, p) in m.pix.chunks_exact_mut(3).enumerate() {
        let (x, y) = ((i % w) as f64 / w as f64, (i / w) as f64 / w as f64);
        // Two fingers from below, on the left page.
        if y > 0.585 && [0.40, 0.46].iter().any(|c| (x - c).abs() < 0.024 && (y > 0.60 || (x - c).hypot(y - 0.605) < 0.024)) {
            p.copy_from_slice(&[196, 142, 118]);
        }
    }
    let p = s.found(&m);
    s.check("hand below", &p);
}

/// Such a photo is read as the camera took it, and only the pages are turned.
#[test]
fn a_book_may_lie_upside_down() {
    let (photo, laser) = pair();
    let run = |rotate| process(&photo, Some(&laser), None, &[], &|_| None, &Options { rotate, ..Options::default() }).unwrap().0;
    let (a, b) = (run(0), run(180));
    assert_eq!((b.len(), b[0].side, b[1].side), (2, Side::Left, Side::Right));
    for (a, b) in a.iter().rev().zip(&b) {
        assert!(b.laser && (a.w, a.h) == (b.w, b.h));
        let (a, b) = (picture(a), picture(b));
        let n = a.w * a.h;
        let off: f64 = (0..n).step_by(97).map(|i| luma(&a.pix[i * 3..]).max(0.0) - luma(&b.pix[(n - 1 - i) * 3..])).map(f64::abs).sum::<f64>() / (n / 97) as f64;
        assert!(off < 3.0, "off by {off}");
    }
    // On its side it is turned first. Nothing is mirrored, and a page can be turned as well.
    let turned = |m: &Img, times: i64| {
        (0..times).fold(None, |t: Option<Img>, _| {
            let m = t.as_ref().unwrap_or(m); // clockwise: what was at the left comes to the top
            let mut t = blank(m.h, m.w);
            t.pix.chunks_exact_mut(3).enumerate().for_each(|(i, d)| d.copy_from_slice(m.at(i / m.h, m.h - 1 - i % m.h)));
            Some(t)
        })
    };
    let src = Scene::new(2400).shoot(false);
    let run = |m: &Img, o: Options| {
        let photo = jpeg::encode(&m.pix, m.w, m.h, 3, 95).unwrap();
        process(&photo, None, None, &[], &|_| None, &Options { pages: PageMode::Double, ..o }).unwrap().0.iter().map(picture).collect::<Vec<_>>()
    };
    let plain = run(&src, Options::default());
    for quarter in [1, 3] {
        let from = run(&turned(&src, 4 - quarter).unwrap(), Options { rotate: 90 * quarter, ..Options::default() });
        let out = run(&src, Options { turn: 90 * quarter, swap_lr: true, ..Options::default() });
        for k in 0..2 {
            for (what, a, b) in [("photo", &from[k], &plain[k]), ("page", &out[1 - k], &turned(&plain[k], quarter).unwrap())] {
                assert!(a.w.abs_diff(b.w) < 9 && a.h.abs_diff(b.h) < 9, "{what} {quarter}: {}x{}, not {}x{}", a.w, a.h, b.w, b.h);
                for (x, y) in (0..64).map(|i| ((i % 8) as f64 / 8.0, (i / 8) as f64 / 8.0)) {
                    let [a, b] = [a, b].map(|m| mean(m, (x, y, x + 0.125, y + 0.125))[1]);
                    assert!((a - b).abs() < 15.0, "{what} {quarter} at {x} {y}: {a}, not {b}");
                }
            }
        }
    }
}

/// The underside of a finger is as dark as print; print next to it stays.
#[test]
fn the_dark_side_of_a_finger_goes_with_it() {
    let mut s = Scene { finger: (0.135, 0.45), ..Scene::new(3000) };
    s.print(0, (0.0, 0.0, 1.0, 1.0), [236; 3]);
    s.print(0, (0.12, 0.70, 0.4, 0.78), BLACK);
    let clean = picture(&run(&s.shoot(false))[0]);
    let mut m = s.shoot(true);
    let w = m.w;
    let from = m.pix.to_vec();
    for (i, p) in m.pix.chunks_exact_mut(3).enumerate() {
        let (x, y) = ((i % w) as f64, (i / w) as f64);
        if s.under_finger(x, y) >= 1.0 && s.under_finger(x, y - 0.012 * w as f64) < 1.0 {
            let deep = from[i * 3] as f64 / 255.0;
            p.copy_from_slice(&[(30.0 + 50.0 * deep) as u8, (18.0 + 30.0 * deep) as u8, (12.0 + 22.0 * deep) as u8]);
        }
    }
    let p = run(&m);
    assert!(p[0].finger && !p[0].covered);
    let m = picture(&p[0]);
    let dark = |m: &Img, (y0, y1): (f64, f64)| ((y0 * m.h as f64) as usize..(y1 * m.h as f64) as usize).map(|y| (0..m.w / 2).filter(|&x| luma(m.at(x, y)) < 110.0).count()).sum::<usize>();
    assert_eq!(dark(&m, (0.2, 0.62)), 0, "some of the finger is left");
    let (is, was) = (dark(&m, (0.65, 0.85)), dark(&clean, (0.65, 0.85)));
    assert!(is.abs_diff(was) * 50 < was, "the print: {is}, not {was}");
}

/// Light tints stay on white paper, whatever the light on it; so do the tones of pictures.
#[test]
fn tints_stay_and_paper_is_white() {
    let mut s = Scene::new(3000);
    let tint = [200, 222, 236];
    s.print(0, (0.0, 0.0, 1.0, 1.0), [236; 3]);
    s.print(0, (0.2, 0.3, 0.8, 0.5), tint);
    s.print(0, (0.2, 0.6, 0.8, 0.8), [110, 110, 112]);
    let m = picture(&run(&s.shoot(false))[0]);
    let paper = mean(&m, (0.3, 0.1, 0.7, 0.2));
    assert!(paper.iter().all(|&c| c > 250.0), "{paper:?}");
    let got = mean(&m, (0.3, 0.35, 0.7, 0.45));
    // Paper is not quite grey under these lamps.
    let want = tint.map(|c| c as f64 / 236.0 * 255.0);
    assert!((0..3).all(|c| (got[c] - want[c].min(255.0)).abs() < 14.0) && got[2] - got[0] > 20.0, "tint {got:?}, not {want:?}");
    let grey = mean(&m, (0.3, 0.65, 0.7, 0.75));
    assert!(grey.iter().all(|&c| (80.0..150.0).contains(&c)), "picture {grey:?}");
}

/// Whoever keeps the colors gets cream paper as cream as the camera saw it, evenly lit, and no
/// dark border.
#[test]
fn paper_keeps_its_own_color_if_asked() {
    let mut s = Scene::new(3000);
    let cream = [236, 226, 206];
    s.print(0, (0.0, 0.0, 1.0, 1.0), cream);
    let src = s.shoot(false);
    let run = |color| process(&jpeg::encode(&src.pix, src.w, src.h, 3, 95).unwrap(), None, None, &[], &|_| None, &Options { color, ..Options::default() }).unwrap().0;
    let m = picture(&run(ColorMode::Photo)[0]);
    let places = [(0.1, 0.05, 0.3, 0.1), (0.4, 0.45, 0.6, 0.5), (0.7, 0.9, 0.9, 0.95)].map(|p| mean(&m, p));
    for got in places {
        assert!((0..3).all(|c| (got[c] / got[0] - cream[c] as f64 / cream[0] as f64).abs() < 0.05) && got[0] > 235.0, "{places:?}");
    }
    let rim = mean(&m, (0.0, 0.2, 0.004, 0.8));
    assert!(rim[0] > 215.0, "{rim:?}");
    assert!(mean(&picture(&run(ColorMode::Clean)[0]), (0.4, 0.45, 0.6, 0.5)).iter().all(|&c| c > 250.0), "else it is white");
}

/// Every setting alone and with others gives pages of the right kind and size.
#[test]
fn all_settings_work_together() {
    let s = Scene::book(3000, 0.05);
    let src = s.shoot(false);
    let jpg = |m: &Img| jpeg::encode(&m.pix, m.w, m.h, 3, 90).unwrap();
    let (photo, laser) = (jpg(&src), jpg(&s.laser(&src, 1536, 1.0, 0.0)));
    let size = |p: &Page| [p.w.min(p.h), p.w.max(p.h)];
    let plain = process(&photo, Some(&laser), None, &[], &|_| None, &Options::default()).unwrap().0;
    let mut r = Rand(11);
    for i in 0..40 {
        let o = Options {
            color: [ColorMode::Clean, ColorMode::Gray, ColorMode::Bw, ColorMode::Photo][r.below(4)],
            turn: [0, 90, 180, 270][r.below(4)],
            rotate: [0, 90, 180, 270][i % 4],
            swap_lr: r.below(2) > 0,
            flatten: r.below(4) > 0,
            fingers: r.below(2) > 0,
            edges: r.below(2) > 0,
            specks: r.below(2) > 0,
            ..Options::default()
        };
        let p = process(&photo, Some(&laser), None, &[], &|_| None, &o).unwrap_or_else(|e| panic!("{o:?}: {e}")).0;
        for p in &p {
            let (pix, w, h) = jpeg::decode(&p.jpeg, 1).unwrap();
            assert_eq!((w, h), (p.w, p.h), "{o:?}");
            assert_eq!(p.bits.is_some(), o.color == ColorMode::Bw, "{o:?}");
            if let Some(b) = &p.bits {
                let white = |i: usize| b[i / w * w.div_ceil(8) + i % w / 8] & 0x80 >> (i % w % 8) != 0;
                let other = (0..w * h).step_by(13).filter(|&i| white(i) != (pix[i * 3] > 127)).count();
                assert!(other * 13 * 200 < w * h, "{o:?}: the PDF shows something else than the picture");
            }
            if o.color == ColorMode::Gray {
                assert!(pix.chunks_exact(3).step_by(7).all(|p| p[0].abs_diff(p[1]) < 3 && p[1].abs_diff(p[2]) < 3), "{o:?}");
            }
            if o.rotate % 180 == 0 {
                assert_eq!(p.h > p.w, o.turn % 180 == 0, "{o:?}");
                let (a, b) = (size(p), size(&plain[0]));
                assert!((0..2).all(|k| a[k].abs_diff(b[k]) * 100 < b[k] * 6), "{o:?}: {a:?}, not {b:?}");
            }
        }
        assert!(o.rotate % 180 != 0 || p.len() == 2, "{o:?}: {} pages", p.len());
    }
}

/// The dots of black and white pictures are as wide as the squares that JPEG works on, so where one
/// of them is off by a little, all of them are. Whatever tone, wherever the dots begin, and for all
/// stripes that cross each other in such a square, the picture on the screen has to be far from
/// showing something else than the PDF.
#[test]
fn every_tone_of_dots_survives_the_picture() {
    let check = |what: &dyn std::fmt::Display, g: &[u8], w: usize| {
        for q in [80, 95] {
            let (pix, ..) = jpeg::decode(&jpeg::encode(g, w, g.len() / w, 1, q).unwrap(), 1).unwrap();
            let far = g.iter().zip(pix.chunks_exact(3)).map(|(g, p)| p[0].abs_diff(*g)).max().unwrap();
            assert!(far < 64, "{what}, quality {q}: off by {far}");
        }
    };
    for tone in 41..225u8 {
        let all = crate::core::clean::threshold(&vec![tone; 80 * 80], 80, 80, Some((&[1.0], 1, 1)));
        for shift in 0..64 {
            check(&format!("tone {tone}, shifted by {shift}"), &(0..64 * 64).map(|i| all[(i / 64 + shift / 8) * 80 + i % 64 + shift % 8]).collect::<Vec<_>>(), 64);
        }
    }
    let bit = |stripes: usize, k: usize| stripes << 1 >> k & 1;
    let w = 128 * 8;
    check(&"stripes", &(0..w * w).map(|i| (i % w, i / w)).map(|(x, y)| if bit(x / 8, x % 8) == bit(y / 8, y % 8) { 0 } else { 255 }).collect::<Vec<_>>(), w);
}

/// What is on a page can be found again in the photo, however either was turned.
#[test]
fn a_page_knows_its_place_in_the_photo() {
    let mut s = Scene { desk: [9.0, 9.0, 10.0], ..Scene::book(2400, 0.05) };
    s.print(1, (0.6, 0.2, 0.8, 0.5), BLACK);
    let src = s.shoot(false);
    let photo = jpeg::encode(&src.pix, src.w, src.h, 3, 92).unwrap();
    for (rotate, turn) in [(0, 0), (0, 90), (0, 180), (0, 270), (180, 90), (90, 0), (270, 180)] {
        let o = Options { rotate, turn, pages: PageMode::Double, ..Options::default() };
        let mut dark = 0;
        for p in process(&photo, None, None, &[], &|_| None, &o).unwrap().0 {
            let m = picture(&p);
            for (x, y) in (0..400).map(|k| ((k % 20) as f64 / 19.0, (k / 20) as f64 / 19.0)) {
                let (fx, fy) = (x * (MAP - 1) as f64, y * (MAP - 1) as f64);
                let (i, j) = ((fx as usize).min(MAP - 2), (fy as usize).min(MAP - 2));
                let row = |j: usize| p.map[j * MAP + i].to(p.map[j * MAP + i + 1], fx - i as f64);
                let at = row(j).to(row(j + 1), fy - j as f64);
                let (px, py) = ((x * m.w as f64) as isize, (y * m.h as f64) as isize);
                // Only well inside the block is it black on the page.
                let around = |d: isize| (-1..2).flat_map(|a| (-1..2).map(move |b| (px + a * d, py + b * d))).all(|(x, y)| x >= 0 && y >= 0 && (x as usize) < m.w && (y as usize) < m.h && m.at(x as usize, y as usize)[1] < 60);
                if around(m.w.min(m.h) as isize / 25) {
                    dark += 1;
                    let v = src.at((at.x * src.w as f64) as usize, (at.y * src.h as f64) as usize)[1];
                    assert!(v < 90, "rotate {rotate}, turn {turn}: {v} at {at:?}");
                }
            }
        }
        assert!(dark > 5, "rotate {rotate}, turn {turn}: the block was found {dark} times");
    }
}

/// Changes a photo; places are in image widths.
fn paint(m: &mut Img, f: impl Fn(f64, f64, &mut [u8])) {
    let w = m.w;
    m.pix.chunks_exact_mut(3).enumerate().for_each(|(i, p)| f((i % w) as f64 / w as f64, (i / w) as f64 / w as f64, p));
}

/// A black tab at the side of a page and a dark cover that lies below it look alike. The tab is
/// printed, the laser falls beside the cover.
#[test]
fn a_black_tab_is_kept() {
    for (x0, x1, y0, y1) in [(0.94, 1.0, 0.2, 0.4), (0.93, 1.0, 0.0, 1.0)] {
        let mut s = Scene { desk: [9.0, 9.0, 10.0], ..Scene::new(3000) };
        s.print(1, (x0, y0, x1, y1), BLACK);
        let src = s.shoot(false);
        s.check(&format!("tab {y0} to {y1}"), &s.found(&src));
        let rel = s.laser(&src, 1536, 1.0, 0.0);
        let jpg = |m: &Img| jpeg::encode(&m.pix, m.w, m.h, 3, 90).unwrap();
        let p = process(&jpg(&src), Some(&jpg(&rel)), None, &[], &|_| None, &Options::default()).unwrap().0;
        let m = picture(&p[1]);
        let dark = mean(&m, (x0 + 0.01, y0 + 0.02, 0.98, y1 - 0.02));
        assert!(dark.iter().all(|&c| c < 70.0), "tab {y0} to {y1} became {dark:?}");
    }
}

/// A picture of people is print, the hand beside it is not.
#[test]
fn a_hand_goes_and_printed_skin_stays() {
    for shade in [1.0, 0.45] {
        let mut s = Scene::new(3000);
        let skin = [206, 150, 122];
        s.print(1, (0.3, 0.3, 0.7, 0.6), skin);
        let mut m = s.shoot(false);
        paint(&mut m, |x, y, p| {
            // A thumb from the right, far from the picture.
            if x > 0.80 && ((y - 0.60).abs() < 0.02 && x > 0.82 || (x - 0.82).hypot(y - 0.60) < 0.02) {
                p.copy_from_slice(&[198.0, 146.0, 120.0].map(|c| (c * shade) as u8));
            }
        });
        let p = run(&m);
        assert_eq!((p[0].finger, p[1].finger), (false, true), "in light {shade}");
        let m = picture(&p[1]);
        let (print, thumb) = (mean(&m, (0.4, 0.35, 0.6, 0.55)), mean(&m, (0.94, 0.78, 0.99, 0.86)));
        assert!(print[0] - print[2] > 40.0 && print[2] < 190.0, "the picture is {print:?}");
        assert!(thumb.iter().all(|&c| c > 245.0), "in light {shade} the thumb left {thumb:?}");
    }
}

/// A finger throws its colour on the paper around it. That goes, the print there stays.
#[test]
fn the_glow_of_a_finger_costs_no_print() {
    let s = Scene { finger: (0.135, 0.45), ..Scene::new(3000) };
    let clean = picture(&run(&s.shoot(false))[0]);
    let mut m = s.shoot(true);
    let w = m.w as f64;
    paint(&mut m, |x, y, p| {
        let q = s.under_finger(x * w, y * w);
        if (1.0..4.0).contains(&q) {
            let k = 0.12 * (4.0 - q) / 3.0;
            p[1] = (p[1] as f64 * (1.0 - k)) as u8;
            p[2] = (p[2] as f64 * (1.0 - 1.6 * k)) as u8;
        }
    });
    let p = picture(&run(&m)[0]);
    let ink = |m: &Img, v: (f64, f64)| (0..100).map(|i| (0..100).filter(|k| luma(m.at((((0.22 + 0.0030 * *k as f64) * m.w as f64) as usize).min(m.w - 1), ((v.0 + (v.1 - v.0) * i as f64 / 100.0) * m.h as f64) as usize)) < 128.0).count()).sum::<usize>();
    let (is, was) = (ink(&p, (0.30, 0.55)), ink(&clean, (0.30, 0.55)));
    assert!(was > 300 && is.abs_diff(was) * 12 < was, "{is} dark spots, not {was}");
    let paper = mean(&p, (0.03, 0.2, 0.08, 0.6));
    assert!(paper.iter().all(|&c| c > 246.0), "{paper:?}");
}

/// A page that is black all over is a page as well.
#[test]
fn a_black_page_is_found() {
    for side in [0, 1] {
        let mut s = Scene { desk: [205.0, 204.0, 200.0], ..Scene::new(3000) };
        s.print(side, (0.0, 0.0, 1.0, 1.0), BLACK);
        s.print(side, (0.2, 0.4, 0.8, 0.5), [230; 3]);
        let src = s.shoot(false);
        s.check(&format!("black page {side}"), &s.found(&src));
    }
}

/// Below a finger goes on what it lies on, be that a band across the page or brown paper.
#[test]
fn what_a_finger_covers_goes_on_below() {
    let left = |s: &Scene| picture(&run(&s.shoot(true))[0]);
    let mut s = Scene { finger: (0.135, 0.795), ..Scene::new(3000) };
    s.print(0, (0.0, 0.9, 1.0, 1.0), [150; 3]);
    let m = left(&s);
    let (under, beside) = (mean(&m, (0.02, 0.95, 0.09, 0.98)), mean(&m, (0.3, 0.95, 0.5, 0.98)));
    assert!(beside[1] < 200.0 && (0..3).all(|c| (under[c] - beside[c]).abs() < 14.0), "the band is {beside:?}, below the finger {under:?}");
    let paper = mean(&m, (0.02, 0.84, 0.09, 0.87));
    assert!(paper.iter().all(|&c| c > 235.0), "beside the band {paper:?}");

    let mut s = Scene::new(3000);
    s.print(0, (0.0, 0.0, 1.0, 1.0), [204, 176, 132]);
    let m = left(&s);
    let (under, above, below) = (mean(&m, (0.01, 0.63, 0.09, 0.67)), mean(&m, (0.01, 0.54, 0.09, 0.57)), mean(&m, (0.01, 0.73, 0.09, 0.76)));
    let beside = [0, 1, 2].map(|c| (above[c] + below[c]) / 2.0);
    assert!(beside[0] - beside[2] > 30.0 && (0..3).all(|c| (under[c] - beside[c]).abs() < 16.0), "the page is {beside:?}, below the finger {under:?}");
}

/// Where the book lies by a hair does not decide how light a page is taken to be.
#[test]
fn tones_do_not_hang_by_a_hair() {
    let shades = |s: &mut Scene, place: (f64, f64, f64, f64)| -> Vec<f64> {
        [0.0, 0.0013, 0.0027, 0.0041, 0.0059].map(|d| {
            s.down = d;
            mean(&picture(&run(&s.shoot(false))[0]), place)[1]
        }).to_vec()
    };
    let spread = |v: &[f64]| v.iter().copied().fold(0.0, f64::max) - v.iter().copied().fold(255.0, f64::min);
    for light in [1.0, 0.7] {
        // Light panels on a grey ground, and no white paper.
        let mut s = Scene { light, ..Scene::new(3000) };
        s.print(0, (0.0, 0.0, 1.0, 1.0), [160; 3]);
        for k in 0..3 {
            let y = 0.08 + 0.3 * k as f64;
            s.print(0, (0.0, y, 0.85, y + 0.25), [218; 3]);
        }
        let ground = shades(&mut s, (0.88, 0.3, 0.93, 0.7));
        let panel = shades(&mut s, (0.2, 0.42, 0.7, 0.58));
        assert!(spread(&ground) < 12.0 && spread(&panel) < 12.0, "in light {light} the ground is {ground:?}, the panels {panel:?}");
        assert!(ground.iter().zip(&panel).all(|(g, p)| p - g > 25.0), "in light {light} the ground is {ground:?}, the panels {panel:?}");
        // A picture with a narrow white rim.
        let mut s = Scene { light, ..Scene::new(3000) };
        s.print(0, (0.0, 0.0, 1.0, 1.0), [236; 3]);
        let (w, h) = (s.page[0].w, s.page[0].h);
        for y in h / 14..h * 13 / 14 {
            for x in w / 10..w * 9 / 10 {
                let v = 90.0 + 60.0 * (x as f64 / 90.0).sin() * (y as f64 / 130.0).cos();
                s.page[0].pix[(y * w + x) * 3..][..3].copy_from_slice(&[v as u8, (v * 0.9) as u8, (v * 0.7) as u8]);
            }
        }
        let rim = shades(&mut s, (0.3, 0.02, 0.7, 0.05));
        assert!(rim.iter().all(|&v| v > 244.0), "in light {light} the rim is {rim:?}");
        let art = shades(&mut s, (0.2, 0.2, 0.8, 0.8));
        assert!(spread(&art) < 10.0, "in light {light} the picture is {art:?}");
    }
}

/// Words below a finger come back from an earlier photo in which it lay elsewhere.
#[test]
fn a_retake_shows_what_a_finger_hid() {
    let shoot = |tilt: f64, finger: Option<(f64, f64)>, seed: u64| {
        let mut s = Scene::new(3600);
        s.page = [seed, seed + 1].map(|k| pseudo_page(s.pw as usize, s.ph as usize, k));
        (s.tilt, s.finger) = (tilt, finger.unwrap_or_default());
        let m = s.shoot(finger.is_some());
        jpeg::encode(&m.pix, m.w, m.h, 3, 92).unwrap()
    };
    let look = |jpg: &[u8], older: Vec<Vec<u8>>| process(jpg, None, None, &[], &|k| Some((older.get(k)?.clone(), None)), &Options::default()).unwrap().0.remove(0);
    let new = shoot(0.012, Some((0.17, 0.42)), 31);
    let want = picture(&look(&shoot(0.012, None, 31), Vec::new()));
    let ink = |m: &Img| (0..m.w * m.h).map(|k| m.pix[k * 3 + 1] < 110).collect::<Vec<_>>();
    // Print of the page that is not to be seen, a little shift apart.
    let lost = |p: &Page| {
        let m = picture(p);
        assert!(m.w.abs_diff(want.w) < 12 && m.h.abs_diff(want.h) < 12, "{}x{}, not {}x{}", m.w, m.h, want.w, want.h);
        let (w, h) = (m.w.min(want.w), m.h.min(want.h));
        let crop = |a: &Img, v: Vec<bool>| (0..h).flat_map(|y| v[y * a.w..][..w].to_vec()).collect::<Vec<_>>();
        let (is, was) = (dilate(&crop(&m, ink(&m)), w, h, 6, true), crop(&want, ink(&want)));
        (0..w * h).filter(|&k| was[k] && !is[k] && k % w > w / 20).count()
    };
    let alone = look(&new, Vec::new());
    let bad = lost(&alone);
    assert!(alone.covered && bad > 700, "{} {bad}", alone.covered);
    let other = shoot(0.02, Some((0.16, 0.62)), 31);
    let both = look(&new, vec![other.clone()]);
    assert!(!both.covered && lost(&both) * 12 < bad, "{} {bad} became {}", both.covered, lost(&both));
    // Not from a photo with the finger at the same place, nor from another page; but from the one before.
    let same = shoot(0.012, Some((0.17, 0.42)), 31);
    let still = look(&new, vec![same.clone()]);
    assert!(still.covered && lost(&still) * 10 > bad * 9, "{} {}", still.covered, lost(&still));
    let stray = look(&new, vec![shoot(0.02, Some((0.16, 0.62)), 41)]);
    assert!(stray.covered && stray.jpeg == alone.jpeg, "another page was taken over");
    // Words from a photo that was moved while it was taken are worse than none.
    let (pix, w, h) = jpeg::decode(&other, 1).unwrap();
    let mut moved = blank(w, h);
    moved.pix.iter_mut().enumerate().for_each(|(i, p)| *p = ((0..12).map(|k| pix[(i + k * 3).min(w * h * 3 - 3 + i % 3)] as u32).sum::<u32>() / 12) as u8);
    let blurred = look(&new, vec![jpeg::encode(&moved.pix, w, h, 3, 92).unwrap()]);
    assert!(blurred.covered && blurred.jpeg == alone.jpeg, "blurred words were taken over");
    assert!(!look(&new, vec![same, other]).covered);
}

/// A page number has nothing around it, and is no dust: 1.7 x 2.5 mm are a digit of 10 points,
/// however many pixels that is.
#[test]
fn a_page_number_may_stand_alone() {
    let mut gone = Vec::new();
    for w in [7424, 4000, 3000] {
        let mut s = Scene::new(w);
        s.page.iter_mut().for_each(|p| p.pix.fill(236));
        for side in [0, 1] {
            let x = 0.45 + 0.02 * side as f64;
            s.print(side, (0.1, 0.1, 0.9, 0.5), [60, 90, 150]);
            s.print(side, (x, 0.8, x + 1.7 / 0.36 / VIEW, 0.8 + 2.5 / 0.5 / VIEW), BLACK);
            s.print(side, (0.8, 0.8, 0.8 + 0.4 / 0.36 / VIEW, 0.8 + 0.4 / 0.5 / VIEW), BLACK);
        }
        for m in run(&s.shoot(false)).iter().map(picture) {
            let dark = |x: f64| (0..m.w * m.h).any(|i| (i % m.w).abs_diff((x * m.w as f64) as usize) < m.w / 10 && (m.h * 7 / 10..m.h * 9 / 10).contains(&(i / m.w)) && m.pix[i * 3 + 1] < 128);
            assert!(!dark(0.8), "dust stays at {w}");
            if !dark(0.47) {
                gone.push(w);
            }
        }
    }
    assert!(gone.is_empty(), "no page number on photos so many pixels wide: {gone:?}");
}

/// A page that still moved when the photo was taken is marked, whichever way it went, and the one
/// that lay still is not. 40 of 3000 pixels are 6 mm: nothing can be read any more.
#[test]
fn a_blurred_page_is_noticed() {
    let seen = [(0, 0), (24, 24), (40, 0), (0, 40)].map(|(right, down)| {
        let (photo, laser) = moving(right, down);
        let p = process(&photo, Some(&laser), None, &[], &|_| None, &Options::default()).unwrap().0;
        assert!(!p[1].blurred, "the other page lay still");
        // What is smeared is not taken for paper: one has to see what went wrong.
        let m = picture(&p[0]);
        let seen = (0..m.w * m.h).filter(|i| m.pix[i * 3 + 1] < 225).count() as f64 / (m.w * m.h) as f64;
        assert!(!p[0].blurred || seen > 0.02, "{seen}");
        p[0].blurred
    });
    assert_eq!(seen, [false, true, true, true], "still, askew, sideways, down");
}

/// Small books are as wide open as they are tall, and a sheet may lie on its side: the gutter
/// tells how many pages there are, not the shape.
#[test]
fn the_gutter_makes_two_pages() {
    let count = |s: &Scene, src: &Img, laser: bool| {
        let rel = laser::measure(&s.laser(src, 1536, 1.0, 0.0), &shrink(src, 1536).unwrap(), &Rig::default()).filter(|_| laser);
        detect(&shrink(src, 1200).unwrap(), PageMode::Auto, rel.as_ref()).map(|f| f.sheets.len())
    };
    for (what, wide, tall, rise) in [("mass market", 106.0, 175.0, 0.08), ("the same, thick", 106.0, 175.0, 0.055), ("Shinsho", 103.0, 182.0, 0.08), ("A5", 148.0, 210.0, 0.03)] {
        let mut s = Scene { tilt: 0.006, ..Scene::book(3000, rise) };
        (s.pw, s.ph) = (wide / VIEW * 3000.0, tall / VIEW * 3000.0);
        s.page = [1, 2].map(|k| pseudo_page(s.pw as usize, s.ph as usize, k));
        assert_eq!(count(&s, &s.shoot(false), true), Ok(2), "{what}");
    }
    // A flat sheet with print all over it, once upright and once turned.
    let s = Scene { z: vec![0.0; 3000], arc: (0..3000).map(|x| x as f64).collect(), ..Scene::new(3000) };
    let page = pseudo_page(1300, 1840, 3);
    for (what, wide, tall) in [("upright", 1300usize, 1840usize), ("on its side", 1840, 1300)] {
        let mut m = blank(3000, 2250);
        let (x0, y0) = ((3000 - wide) / 2, (2250 - tall) / 2);
        for y in 0..2250usize {
            for x in 0..3000usize {
                let (u, v) = (x.wrapping_sub(x0), y.wrapping_sub(y0));
                let c = if u < wide && v < tall { if wide < tall { page.at(u, v) } else { page.at(v, wide - 1 - u) } } else { &[18, 18, 20][..] };
                m.pix[(y * 3000 + x) * 3..][..3].copy_from_slice(c);
            }
        }
        assert_eq!((count(&s, &m, true), count(&s, &m, false)), (Ok(1), Ok(1)), "{what}");
    }
}

/// Brown or pink paper has the colour of skin. It is a page nevertheless, and the finger on it none.
#[test]
fn paper_may_have_the_colour_of_skin() {
    for (name, c) in [("brown", [196.0, 150.0, 105.0]), ("pink", [232.0, 160.0, 172.0]), ("orange", [240.0, 150.0, 60.0])] {
        for both in [false, true] {
            let mut s = Scene::new(3000);
            for p in s.page.iter_mut().take(1 + both as usize) {
                p.pix.chunks_exact_mut(3).for_each(|p| p.iter_mut().zip(c).for_each(|(v, c)| *v = (*v as f64 * c / 236.0) as u8));
            }
            let p = run(&s.shoot(true));
            assert_eq!(p.len(), 2, "{name}");
            assert!(p[0].h as f64 > 1.2 * p[0].w as f64, "{name}: the page is {}x{}", p[0].w, p[0].h);
            let got = mean(&picture(&p[0]), (0.3, 0.02, 0.7, 0.05));
            assert!(got[0] - got[2] > 25.0, "{name} paper became {got:?}");
        }
    }
}

/// Hands are of all colours, or in gloves.
#[test]
fn any_hand_is_a_hand() {
    let s = Scene { desk: [6.0, 6.0, 7.0], ..Scene::new(3000) };
    let clean = picture(&run(&s.shoot(false))[0]);
    for (name, c) in [("fair", [205.0, 150.0, 122.0]), ("brown", [95.0, 62.0, 48.0]), ("dark", [62.0, 42.0, 35.0]), ("a black glove", [38.0, 38.0, 40.0]), ("a blue glove", [60.0, 110.0, 190.0])] {
        let mut m = s.shoot(false);
        // From the left border of the photo to 15 mm within the page.
        paint(&mut m, |x, y, p| {
            let far = (y - 0.40).hypot((x - 0.16).max(0.0));
            if far < 0.022 {
                p.iter_mut().zip(c).for_each(|(p, c)| *p = (c * (1.0 - 0.2 * far / 0.022)) as u8);
            }
        });
        let p = &run(&m)[0];
        assert!(p.finger, "{name} was not seen");
        let (got, want) = (mean(&picture(p), (0.0, 0.45, 0.09, 0.62)), mean(&clean, (0.0, 0.45, 0.09, 0.62)));
        assert!((0..3).all(|c| got[c] > want[c] - 4.0), "{name} left {got:?}, not {want:?}");
    }
}

/// Cards, photos and receipts are small, and may be without any white.
#[test]
fn small_things_are_scanned_in_their_colours() {
    let scan = |wide: f64, tall: f64, c: &dyn Fn(f64, f64) -> [f64; 3]| {
        let mut m = blank(3000, 2250);
        m.pix.fill(12);
        let (w, h) = (wide / VIEW, tall / VIEW);
        paint(&mut m, |x, y, p| {
            let (u, v) = ((x - 0.5) / w + 0.5, (y - 0.375) / h + 0.5);
            if (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v) {
                p.iter_mut().zip(c(u, v)).for_each(|(p, c)| *p = (c * 200.0) as u8);
            }
        });
        run(&m)
    };
    for (name, wide, tall) in [("card", 85.0, 54.0), ("photo", 130.0, 90.0), ("receipt", 58.0, 150.0)] {
        let p = scan(wide, tall, &|_, _| [1.0; 3]);
        assert_eq!(p.len(), 1, "{name}");
        let (got, want) = (p[0].w as f64 / p[0].h as f64, wide / tall);
        assert!((got / want - 1.0).abs() < 0.05, "{name} is {got:.2} times as wide as it is tall, not {want:.2}");
    }
    // Green below, blue above and between them a strip of grey that is no paper.
    let p = scan(148.0, 105.0, &|_, v| if v > 0.55 { [0.25, 0.42, 0.2] } else if v > 0.45 { [0.5; 3] } else { [0.3, 0.42, 0.75] });
    let got = mean(&picture(&p[0]), (0.2, 0.7, 0.8, 0.9));
    assert!((got[1] / 255.0 - 0.42).abs() < 0.07, "the green became {got:?}");
}

/// Even paper to clean, with something on it.
fn sheet(f: impl Fn(f64, f64) -> f64) -> (Img, Field) {
    let (w, h) = (1200usize, 1600usize);
    let mut m = blank(w, h);
    let mut r = Rand(11);
    m.pix.chunks_exact_mut(3).enumerate().for_each(|(i, p)| p.fill((220.0 * f((i % w) as f64, (i / w) as f64) + r.normal() * 1.5) as u8));
    let v = std::array::from_fn(|_| { let mut b = crate::buf::Buf::new(100 * 133); b.fill(220.0); b });
    (m, Field { w: 100, h: 133, v, art: None, tint: vec![0; 100 * 133], tints: Vec::new(), bare: vec![[1.0; 3]; 100 * 133] })
}

/// Pencil and pale lines stay. As much darkness that comes through from the other side is blurred.
#[test]
fn faint_writing_stays_and_what_shines_through_goes() {
    for dark in [0.09, 0.15, 0.25] {
        // Strokes of 5 pixels above, the same blurred below.
        let line = |x: f64| ((x - 300.0).rem_euclid(60.0) - 30.0).abs();
        let on = |x: f64, y: f64| (300.0..900.0).contains(&x) && (y - 400.0).abs() < 100.0;
        let below = |x: f64, y: f64| (300.0..900.0).contains(&x) && (y - 1200.0).abs() < 100.0;
        let (mut m, f) = sheet(|x, y| 1.0 - if on(x, y) && line(x) < 2.5 { dark } else if below(x, y) { 0.1 * (-line(x) * line(x) / 200.0).exp() } else { 0.0 });
        clean(&mut m, &f, None, 100, 133, ColorMode::Clean, [false; 4]);
        tidy(&mut m, [0.0; 4], true, Some(&f), 8.0);
        let at = |y: usize| (0..10).map(|k| (328..333).map(|x| m.at(x + 60 * k, y)[1] as f64).sum::<f64>() / 5.0).sum::<f64>() / 10.0;
        let (own, other) = (at(400), at(1200));
        assert!(own < 255.0 * (1.0 - 0.75 * dark), "a stroke {dark} darker than paper became {own:.0}");
        assert!(other > 250.0, "what shines through became {other:.0}");
        assert!(mean(&m, (0.1, 0.45, 0.9, 0.6))[1] > 254.0);
    }
}

/// Of a pale letter one part may be black enough for a mark, and the rest not: it is no dust.
#[test]
fn pale_letters_are_not_cut_to_pieces() {
    let mut m = blank(1200, 1600);
    m.pix.fill(255);
    // A stroke across four squares, darker in the middle; and a grain of dust.
    let mut dot = |x0: usize, x1: usize, y0: usize, y1: usize, v: u8| (y0..y1).for_each(|y| m.pix[(y * 1200 + x0) * 3..(y * 1200 + x1) * 3].fill(v));
    dot(560, 640, 800, 805, 205);
    dot(596, 602, 800, 805, 170);
    dot(400, 404, 400, 404, 90);
    tidy(&mut m, [0.0; 4], true, None, 8.0);
    assert_eq!((m.at(570, 802)[0], m.at(599, 802)[0], m.at(630, 802)[0], m.at(402, 402)[0]), (205, 170, 205, 255));
}

/// A sheet that sticks out behind the page does not draw its edge along.
#[test]
fn strays_do_not_bend_an_edge() {
    let t: Vec<f64> = (0..200).map(|i| i as f64 / 200.0).collect();
    // In image widths, as edges are given: the last tenth is another sheet, 5 mm further on.
    let y: Vec<f64> = t.iter().map(|&t| 0.1 + 0.03 * t + if t > 0.9 { 0.012 } else { 0.0 }).collect();
    let c = robust_poly(&t, &y, 1, FINE);
    assert!((polyval(&c, 1.0) - 0.13).abs() < 0.0005, "the edge ends at {:.4}", polyval(&c, 1.0));
}

/// The side of a thick book on a pale desk is a cliff: the lines are seen again far below, and
/// that of the next line may be as high in the picture. The page is even up to its very edge.
#[test]
fn a_thick_book_ends_with_a_cliff() {
    for desk in [[18.0, 18.0, 20.0], [150.0, 150.0, 152.0], [205.0, 204.0, 200.0], [175.0, 140.0, 100.0]] {
        let mut s = Scene { desk, ..Scene::book(3000, 0.02) };
        // Another 45 mm of pages lie below.
        s.z.iter_mut().for_each(|z| *z += 45.0 / VIEW * 3000.0);
        let src = s.shoot(false);
        let rel = laser::measure(&s.laser(&src, 1536, 1.0, 0.0), &shrink(&src, 1536).unwrap(), &Rig::default()).unwrap();
        for (k, l) in rel.line.iter().enumerate() {
            for x in 0..1536 {
                let y = l.y[x] / 1536.0 * 3000.0;
                let high = s.height((x as f64 + 0.5) / 1536.0 * 3000.0, y) / (FOCAL_RATIO * 3000.0);
                let (_, a, _) = s.flat((x as f64 + 0.5) / 1536.0 * 3000.0, y);
                // On the page up to 1.5 mm from its edge.
                if a > 0.1 * s.pw && (a < s.pw - 1.5 / VIEW * 3000.0 || a > s.pw + 4.0 / VIEW * 3000.0 && desk[0] > 100.0) {
                    assert!((1.0 - l.depth[x] - high).abs() < 0.004, "line {k} at {x} on {desk:?}: {:.4}, not {high:.4}", 1.0 - l.depth[x]);
                }
            }
        }
        let found = s.found(&src);
        s.check("a thick book", &found);
    }
}

/// A frame printed close to the edge of the paper is no edge of a sheet, though it is as straight.
#[test]
fn a_frame_is_not_the_edge_of_the_paper() {
    for mm in [4.0, 7.0] {
        let mut s = Scene::new(3000);
        let (dx, dy) = (mm / VIEW * 3000.0 / s.pw, mm / VIEW * 3000.0 / s.ph);
        let (tx, ty) = (dx * 0.25, dy * 0.25);
        for side in [0, 1] {
            let black = [28, 28, 30];
            s.print(side, (dx, dy, 1.0 - dx, dy + ty), black);
            s.print(side, (dx, 1.0 - dy - ty, 1.0 - dx, 1.0 - dy), black);
            s.print(side, (dx, dy, dx + tx, 1.0 - dy), black);
            s.print(side, (1.0 - dx - tx, dy, 1.0 - dx, 1.0 - dy), black);
        }
        let src = s.shoot(false);
        s.check("framed", &s.found(&src));
        for (p, left) in run(&src).iter().zip([true, false]) {
            let m = picture(p);
            // The outer rule is there, in the middle and at both ends.
            for v in [0.1, 0.5, 0.9] {
                let dark = (0..m.w * 12 / 100).any(|x| m.at(if left { x } else { m.w - 1 - x }, (v * m.h as f64) as usize)[1] < 90);
                assert!(dark, "{mm} mm: the frame is gone at {v} of page {left}");
            }
        }
    }
}

/// A face printed at the edge of a page stays, even where a finger touches it.
#[test]
fn a_finger_on_a_face_is_told_from_it() {
    let skin = [200, 145, 118];
    let mut s = Scene::new(3000);
    s.desk = [8.0, 8.0, 9.0];
    s.print(0, (0.0, 0.25, 0.4, 0.75), skin);
    let mut m = s.shoot(false);
    paint(&mut m, |x, y, p| {
        let far = (y - 0.40).hypot((x - 0.17).max(0.0));
        if far < 0.022 {
            p.iter_mut().zip([188.0, 130.0, 104.0]).for_each(|(p, c)| *p = (c * (1.0 - 0.35 * far / 0.022)) as u8);
        }
    });
    let p = &run(&m)[0];
    let m = picture(p);
    for (what, at) in [("above", (0.1, 0.30, 0.35, 0.42)), ("beside", (0.25, 0.45, 0.38, 0.55)), ("below", (0.1, 0.62, 0.35, 0.72))] {
        let got = mean(&m, at);
        assert!(got[0] - got[2] > 40.0 && got[0] < 252.0, "the face {what} the finger became {got:?}");
    }
}

/// The lamps shine alike on both pages. What only one of them gets darker by, from its top to its
/// bottom, is printed, and white letters on it stay. What both do is the light.
#[test]
fn a_page_may_fade_in_print() {
    let (w, h) = (600, 860);
    let sheet = |x: f64, side| {
        let line = |y: f64| (0..SHEET_COLS).map(|i| Pt { x: x + 0.35 * i as f64 / (SHEET_COLS - 1) as f64, y }).collect::<Vec<_>>();
        Sheet { top: line(0.1), mid: None, bot: line(0.6), w: 0.35, h: 0.5, side, shift: None, laser: true, lean: None, scale: None, hand: false, deep: Some(vec![0.97; SHEET_COLS]), ends: [Vec::new(), Vec::new()], sure: [true; 4] }
    };
    let title = |x: usize, y: usize| (250..320).contains(&y) && (100..500).contains(&x) && x / 25 % 2 == 0;
    let shot = |shade: f64, print: [f64; 2]| {
        let sheets = [sheet(0.14, Side::Left), sheet(0.51, Side::Right)];
        let lows: Vec<Img> = sheets.iter().zip(print).map(|(s, print)| {
            let mut m = Img::scratch(w, h);
            for (k, p) in m.pix.chunks_exact_mut(3).enumerate() {
                let (x, y) = (k % w, k / w);
                let l = light::lamp(s.at(x as f64 / w as f64, y as f64 / h as f64), 0.97, 0.0);
                let down = y as f64 / h as f64;
                let ink = (-shade * down).exp() * if title(x, y) { 1.0 } else { (-print * down).exp() };
                p.iter_mut().zip(l).zip(light::WHITE).for_each(|((p, l), c)| *p = (l * c * ink) as u8);
            }
            m
        }).collect();
        let mut lit: Vec<Lit> = sheets.iter().zip(&lows).map(|(s, m)| Lit::new(m, s, |p| p)).collect();
        let white = Lit::white(&lit.iter().collect::<Vec<_>>()).unwrap();
        Lit::compare(&mut lit.iter_mut().zip([Side::Left, Side::Right]).collect::<Vec<_>>(), white);
        lit.iter().zip(&lows).zip([Side::Left, Side::Right]).map(|((l, m), side)| even(m, &l.field(white, side))).collect::<Vec<_>>()
    };
    let at = |m: &Img, x: usize, y: usize| m.at(x, y)[1];
    let pages = shot(0.0, [0.5, 0.0]);
    assert!(at(&pages[0], 300, 800) < 170, "the grey at the bottom became {}", at(&pages[0], 300, 800));
    assert!(at(&pages[0], 312, 285).abs_diff(at(&pages[0], 288, 285)) > 12, "the title is gone: {} on {}", at(&pages[0], 312, 285), at(&pages[0], 288, 285));
    assert!(at(&pages[1], 300, 800) > 226, "white paper became {}", at(&pages[1], 300, 800));
    for (i, m) in shot(0.45, [0.0, 0.0]).iter().enumerate() {
        assert!(at(m, 300, 800) > 215, "the shade on page {i} stays: {}", at(m, 300, 800));
    }
}

/// Fingers held together are as wide as a printed face, and only a wrist in the shade joins them to
/// the rim of the photo. But they lie beside the page.
#[test]
fn fingers_side_by_side_are_no_face() {
    let mut s = Scene::new(3000);
    s.desk = [8.0, 8.0, 9.0];
    let mut m = s.shoot(false);
    let edge = (0..m.w).find(|&x| m.at(x, m.w * 2 / 5)[1] > 100).unwrap() as f64 / m.w as f64;
    let clear = picture(&run(&m)[0]);
    paint(&mut m, |x, y, p| {
        let off = (y - 0.40).abs();
        let hand = x < edge - 0.095 && off < 0.012 || (edge - 0.09..edge - 0.005).contains(&x) && off < 0.042 || (off - 0.004).hypot((x - edge - 0.03).max(0.0)) < 0.022 && x > edge - 0.02;
        if hand {
            p.iter_mut().zip([188.0, 130.0, 104.0]).for_each(|(p, c)| *p = (c * (1.0 - 5.0 * off)) as u8);
        }
    });
    let pages = run(&m);
    let got = picture(&pages[0]);
    assert!(pages[0].finger && got.w.abs_diff(clear.w) * 100 < clear.w, "{} {} wide, not {}", pages[0].finger, got.w, clear.w);
    let red = got.pix.chunks_exact(3).filter(|p| p[0] as i32 > p[2] as i32 + 40).count();
    assert!(red * 2000 < got.w * got.h, "{red} of {} are still skin", got.w * got.h);
}

/// Black and white keeps the palest pencil, but makes no black bar of a pale band, nor of the
/// edge of a tint.
#[test]
fn pencil_is_black_and_a_band_is_not() {
    let mut s = Scene::new(4000);
    let blank = s.page[1].at(5, 5);
    let paper: [u8; 3] = std::array::from_fn(|c| blank[c]);
    let pale = |k: f64| paper.map(|p| (p as f64 * k) as u8);
    s.print(1, (0.1, 0.28, 0.9, 0.80), paper);
    s.print(1, (0.3, 0.30, 0.8, 0.302), pale(0.88));
    s.print(1, (0.3, 0.40, 0.8, 0.411), pale(0.88));
    s.print(1, (0.3, 0.50, 0.8, 0.70), pale(0.86));
    let m = s.shoot(false);
    let jpg = |m: &Img| jpeg::encode(&m.pix, m.w, m.h, 3, 95).unwrap();
    let pages = process(&jpg(&m), Some(&jpg(&s.laser(&m, 1536, 1.0, 0.0))), None, &[], &|_| None, &Options { color: ColorMode::Bw, ..Options::default() }).unwrap().0;
    let got = picture(&pages[1]);
    let black = |v0: f64, v1: f64| {
        let rows = (v0 * got.h as f64) as usize..(v1 * got.h as f64) as usize;
        let col = |x: usize| rows.clone().filter(|&y| got.at(x, y)[1] < 128).count();
        (got.w * 35 / 100..got.w * 75 / 100).map(col).collect::<Vec<_>>()
    };
    let line = black(0.28, 0.32);
    assert!(line.iter().filter(|&&n| n > 1).count() * 100 > line.len() * 95, "the line is broken");
    for (what, v) in [("band", (0.38, 0.435)), ("tint", (0.48, 0.72))] {
        let n = black(v.0, v.1);
        assert!(n.iter().all(|&n| n < got.h / 250), "the {what} is up to {} black", n.iter().max().unwrap());
    }
}

/// What is filled stays so in black and white, as light as it is, and so do pictures. What stands in
/// it can be read, be it white or black, and the paper around it is bare.
#[test]
fn tones_stay_in_black_and_white() {
    let (w, h) = (640, 480);
    let white = |o: &[u8], xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| ys.clone().flat_map(|y| xs.clone().map(move |x| (x, y))).filter(|&(x, y)| o[y * w + x] == 255).count() as f64 / (xs.len() * ys.len()) as f64;
    let want = |v: f64| ((v - 40.0) / 185.0).clamp(0.0, 1.0);
    for v in 100..=168u8 {
        let (x0, y0) = (90 + v as usize % 11, 70 + v as usize % 7);
        let g: Vec<u8> = (0..w * h).map(|k| (k % w, k / w)).map(|(x, y)| match (x, y) {
            _ if !(x0..x0 + 400).contains(&x) || !(y0..y0 + 300).contains(&y) => 255,
            _ if (x0 + 60..x0 + 66).contains(&x) => 255,
            _ if (x0 + 120..x0 + 126).contains(&x) => 20,
            _ => v,
        }).collect();
        let o = threshold(&g, w, h, None);
        let part = white(&o, x0 + 160..x0 + 384, y0 + 16..y0 + 272);
        assert!((part - want(v as f64)).abs() < 0.03, "{v} becomes {part:.2} white");
        for (what, xs, part) in [("white", 60..66, 1.0), ("black", 120..126, 0.0)] {
            assert_eq!(white(&o, x0 + xs.start..x0 + xs.end, y0..y0 + 300), part, "{what} on {v}");
        }
        assert_eq!((white(&o, 0..x0, 0..h), white(&o, x0 + 400..w, 0..h), white(&o, 0..w, y0 + 300..h)), (1.0, 1.0, 1.0));
    }
    // A picture has every tone there is.
    let g: Vec<u8> = (0..w * h).map(|k| (k % w * 256 / w) as u8).collect();
    let o = threshold(&g, w, h, Some((&vec![1.0; 48], 8, 6)));
    for x in (0..w).step_by(64) {
        let part = white(&o, x..x + 64, 0..h);
        assert!((part - (x..x + 64).map(|x| want((x * 256 / w) as f64)).sum::<f64>() / 64.0).abs() < 0.03, "{part:.2} white at {x}");
    }
    // On a page as it is photographed, for every way to turn it
    let mut s = Scene::new(3000);
    s.print(1, (0.3, 0.40, 0.7, 0.60), [50, 100, 170]);
    s.print(1, (0.3, 0.70, 0.7, 0.715), [120, 150, 180]);
    let m = s.shoot(false);
    for turn in [0, 90] {
        let page = picture(&process(&jpeg::encode(&m.pix, m.w, m.h, 3, 95).unwrap(), None, None, &[], &|_| None, &Options { color: ColorMode::Bw, turn, ..Options::default() }).unwrap().0[1]);
        let part = |u: [f64; 2], v: [f64; 2]| {
            let (u, v) = if turn == 0 { (u, v) } else { ([1.0 - v[1], 1.0 - v[0]], u) };
            let at = |r: [f64; 2], n: usize| (r[0] * n as f64) as usize..(r[1] * n as f64) as usize;
            let all: Vec<bool> = at(v, page.h).flat_map(|y| at(u, page.w).map(move |x| (x, y))).map(|(x, y)| page.at(x, y)[1] > 127).collect();
            all.iter().filter(|w| **w).count() as f64 / all.len() as f64
        };
        for (what, v) in [("box", [0.43, 0.57]), ("bar", [0.704, 0.711])] {
            let part = part([0.4, 0.6], v);
            assert!((0.1..0.8).contains(&part), "turned by {turn}, the {what} is {part:.2} white");
        }
    }
}

/// A pale band is there as a whole, also where its edge is soft for a while.
#[test]
fn a_pale_band_has_no_gaps() {
    let (mut m, f) = sheet(|x, y| {
        let soft = if (500.0..700.0).contains(&x) { 14.0 } else { 1.0 };
        let band = clamp((36.0 + soft / 2.0 - (y - 418.0).abs() * 2.0) / soft / 2.0 + 0.25, 0.0, 1.0);
        1.0 - if (100.0..1100.0).contains(&x) { 0.10 * band } else { 0.0 }
    });
    clean(&mut m, &f, None, 100, 133, ColorMode::Clean, [false; 4]);
    let least = (150..1050).map(|x| (405..431).filter(|&y| m.at(x, y)[1] < 245).count()).min().unwrap();
    assert!(least > 22, "the band is {least} high");
}

/// A dark dot alone is dust. One at the edge of a pale band is part of that, which is not cut out.
#[test]
fn dust_is_not_cut_out_of_a_band() {
    let mut m = blank(1200, 1600);
    m.pix.fill(255);
    for (i, p) in m.pix.chunks_exact_mut(3).enumerate() {
        let (x, y) = ((i % 1200) as f64, (i / 1200) as f64);
        let dot = |y0: f64| (x - 600.0).hypot(y - y0) < 2.5;
        p.fill(if dot(401.0) || dot(1200.0) { 90 } else if (400.0..436.0).contains(&y) && (100.0..1100.0).contains(&x) { 240 } else { 255 });
    }
    tidy(&mut m, [0.0; 4], true, None, 8.0);
    assert!((400..436).all(|y| (560..640).all(|x| m.at(x, y)[1] <= 240)), "there is a hole in the band");
    assert!((1180..1220).all(|y| (560..640).all(|x| m.at(x, y)[1] == 255)), "the dust is still there");
}

fn copy(m: &Img) -> Img {
    let mut c = Img::scratch(m.w, m.h);
    c.pix.copy_from_slice(&m.pix);
    c
}

/// The mean over a square around every pixel from column `x0` to `x1`, twice.
fn smear(m: &Img, (x0, x1): (usize, usize), r: usize) -> Img {
    let mut o = copy(m);
    for _ in 0..2 {
        for down in [false, true] {
            let from = copy(&o);
            par::rows_mut(&mut o.pix, m.w * 3, |y0, out| {
                for (i, d) in out.iter_mut().enumerate().filter(|(i, _)| (x0..x1).contains(&(i / 3 % m.w))) {
                    let (x, y) = (i / 3 % m.w, y0 + i / 3 / m.w);
                    let at = |k: usize| if down { from.at(x, (y + k).saturating_sub(r).min(m.h - 1)) } else { from.at((x + k).saturating_sub(r).min(m.w - 1), y) };
                    *d = ((0..=2 * r).map(|k| at(k)[i % 3] as usize).sum::<usize>() / (2 * r + 1)) as u8;
                }
            });
        }
    }
    o
}

/// Of a photo that did not come in whole, the pages are made, and marked.
#[test]
fn a_photo_cut_short_is_marked() {
    let s = Scene::new(2600);
    let m = s.shoot(false);
    let jpg = jpeg::encode(&m.pix, m.w, m.h, 3, 90).unwrap();
    let look = |b: &[u8]| process(b, None, None, &[], &|_| None, &Options::default()).map(|p| p.0);
    assert!(look(&jpg).unwrap().iter().all(|p| !p.torn));
    for part in [5, 8, 9] {
        let p = look(&jpg[..jpg.len() * part / 10]).unwrap_or_default();
        assert!(!p.is_empty() && p.iter().all(|p| p.torn), "{part} tenths of it");
    }
}

/// Where a photo ends amid the print, that is said, whichever side it is. It is not said of a page
/// that is there as a whole, nor where the photo ends in its margin.
#[test]
fn print_cut_off_is_marked() {
    let s = Scene::new(2600);
    let m = s.shoot(false);
    let (w, h) = (m.w as f64, m.h as f64);
    // The borders of the book in the photo
    let on = |x: usize, y: usize| luma(m.at(x, y)) > 90.0;
    let (l, r) = ((0..m.w).find(|&x| on(x, m.h / 2)).unwrap() as f64 / w, (0..m.w).rfind(|&x| on(x, m.h / 2)).unwrap() as f64 / w);
    let (t, b) = ((0..m.h).find(|&y| on(m.w / 4, y)).unwrap() as f64 / h, (0..m.h).rfind(|&y| on(m.w / 4, y)).unwrap() as f64 / h);
    let look = |x0: f64, y0: f64, x1: f64, y1: f64| {
        let [x0, x1] = [x0, x1].map(|v| (v * w) as usize);
        let [y0, y1] = [y0, y1].map(|v| (v * h) as usize);
        let mut c = Img::scratch(x1 - x0, y1 - y0);
        c.pix.chunks_exact_mut((x1 - x0) * 3).zip(y0..).for_each(|(o, y)| o.copy_from_slice(&m.pix[(y * m.w + x0) * 3..(y * m.w + x1) * 3]));
        process_img(&c, &Options { pages: PageMode::Double, ..Options::default() }).unwrap().iter().map(|p| p.cut).collect::<Vec<_>>()
    };
    assert_eq!(look(0.0, 0.0, 1.0, 1.0), [false, false]);
    let (wide, tall) = ((r - l) / 2.0, b - t);
    for part in [0.2, 0.3] {
        assert_eq!(look(l + wide * part, 0.0, 1.0, 1.0), [true, false], "left {part}");
        assert_eq!(look(0.0, 0.0, r - wide * part, 1.0), [false, true], "right {part}");
    }
    for part in [0.02, 0.04] {
        assert_eq!(look(l + wide * part, 0.0, 1.0, 1.0), [false, false], "the left margin, {part}");
        assert_eq!(look(0.0, t + tall * part, 1.0, 1.0), [false, false], "the upper margin, {part}");
    }
    // Between two lines nothing shows it, but few places are.
    let seen = (0..12).filter(|k| look(0.0, t + tall * (0.2 + 0.013 * *k as f64), 1.0, 1.0).contains(&true)).count();
    assert!(seen >= 6, "{seen}");
}

/// Print that is smeared beyond reading passes for shade and would be cleaned away, and a photo
/// from a file has no laser image that tells. An empty page is not called blurred, neither where
/// the print of its other side shines through.
#[test]
fn a_page_is_never_lost_in_silence() {
    let mut s = Scene::new(3000);
    let o = Options { pages: PageMode::Double, ..Options::default() };
    let look = |m: &Img| process_img(m, &o).unwrap();
    let dark = |p: &Page| { let m = picture(p); m.pix.iter().filter(|&&v| v < 225).count() as f64 / m.pix.len() as f64 };
    let still = s.shoot(false);
    assert!(look(&still).iter().all(|p| !p.blurred));
    for r in [15, 25] {
        let p = look(&smear(&still, (0, s.w / 2), r));
        assert_eq!([p[0].blurred, p[1].blurred], [true, false], "smeared by {r}");
        assert!(dark(&p[0]) > 0.02, "what is left of the print cannot be seen: {}", dark(&p[0]));
    }
    let back = &s.page[1];
    let mut ghost = smear(back, (0, back.w), 4);
    for row in ghost.pix.chunks_exact_mut(back.w * 3) {
        (0..back.w / 2).for_each(|x| (0..3).for_each(|c| row.swap(x * 3 + c, (back.w - 1 - x) * 3 + c)));
        row.iter_mut().for_each(|v| *v = (236.0 - (236.0 - (*v as f64).min(236.0)) * 0.14) as u8);
    }
    s.page[0] = ghost;
    let p = look(&s.shoot(false));
    assert!(p.iter().all(|p| !p.blurred), "print that shines through is not blurred");
    s.page[0].pix.fill(236);
    assert!(look(&s.shoot(false)).iter().all(|p| !p.blurred), "nor is nothing");
}

/// Whatever the lines read, up to where they are no longer believed: a place on the paper keeps its
/// order, the edges stay the edges, and between them nothing is stretched, so that what stands
/// upright there does so afterwards.
#[test]
fn what_a_line_reads_too_much_stays_beside_the_edges() {
    for w in 1..=8 {
        let width = 0.1 * w as f64;
        for d in -100..=100 {
            let len = width * (1.0 + APART * d as f64 / 100.0);
            let at: Vec<f64> = (0..=1000).map(|i| place(width * i as f64 / 1000.0, width, len)).collect();
            assert!(at[0].abs() < 1e-12 && (at[1000] - len).abs() < 1e-12, "{width} {len}: the edges");
            assert!(at.windows(2).all(|p| p[1] > p[0]), "{width} {len}: the order");
            let step = |i: usize| (at[i + 1] - at[i]) * 1000.0 / width;
            assert!((60..940).all(|i| (step(i) - 1.0).abs() < 1e-6), "{width} {len}: stretched");
        }
    }
}

/// Lines that differ by too much have not met the same two edges, as beside a page that rolls away
/// at the gutter. The page is then as if nothing were known of how long they read. Where they
/// agree, one that reads too much beside the gutter no longer bends the whole page.
#[test]
fn lines_are_told_their_length_only_if_they_agree() {
    let mut s = Scene::book(3000, 0.055);
    s.tilt = 0.006;
    let src = s.shoot(false);
    let small = shrink(&src, 1536).unwrap();
    let mut rel = laser::measure(&s.laser(&src, 1536, 1.0, 0.0), &small, &Rig::default()).unwrap();
    assert!(rel.long.is_none(), "nothing is known of a scanner that has no calibration");
    let places = |rel: &Relief| -> Vec<Vec<Pt>> {
        let all = sheets(&src, PageMode::Double, Some(rel));
        assert!(all.len() == 2 && all.iter().all(|p| p.laser));
        all.iter().map(|p| (0..81).map(|i| p.at((i % 9) as f64 / 8.0, (i / 9) as f64 / 8.0)).collect()).collect()
    };
    let far = |a: &[Vec<Pt>], b: &[Vec<Pt>]| a.iter().flatten().zip(b.iter().flatten()).fold(0f64, |m, (a, b)| m.max((a.x - b.x).hypot(a.y - b.y)));
    let plain = places(&rel);
    let mut with = |long: [f64; 3]| {
        rel.long = Some(long);
        places(&rel)
    };
    for long in [[0.96, 1.0, 1.03], [1.03, 1.0, 0.96], [0.94, 1.0, 1.0], [1.0, 1.0, 1.07]] {
        assert_eq!(far(&plain, &with(long)), 0.0, "{long:?} is believed");
    }
    assert!(far(&plain, &with([1.0; 3])) < 0.0005);
    assert!(far(&plain, &with([0.98, 1.0, 1.02])) > 0.002, "lines that agree are not told");

    // The last line reads 2 % too long, all of it beside the gutter: the middle of the page stays.
    rel.long = None;
    let spine = plain[0][8 + 4 * 9].x;
    for (x, d) in rel.line[2].depth.iter_mut().enumerate() {
        let off = ((x as f64 + 0.5) / rel.w as f64 - spine).abs() * VIEW;
        *d -= 0.022 * (-(off / 9.0 - 1.0).powi(2) * 4.0).exp();
    }
    let middle = |all: Vec<Vec<Pt>>| -> f64 {
        let e: Vec<f64> = all.iter().zip(&plain).flat_map(|(a, b)| (0..81).filter(|i| (2..7).contains(&(i % 9))).map(|i| a[i].x - b[i].x).collect::<Vec<_>>()).collect();
        let m = e.iter().sum::<f64>() / e.len() as f64;
        (e.iter().map(|e| (e - m).powi(2)).sum::<f64>() / e.len() as f64).sqrt()
    };
    let before = middle(places(&rel));
    rel.long = Some([1.0; 3]);
    let after = middle(places(&rel));
    println!("the middle moves by {before:.5} without and {after:.5} with it");
    assert!(after < 0.7 * before);
}
