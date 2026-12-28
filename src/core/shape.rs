//! What the text of one page shows about the shape of the paper helps the pages near it.
//!
//! The lasers see three lines only. What lies between them, how the hand presses the book, how
//! the paper is held, changes little from one page to the next. A page with text shows what the
//! lasers missed; a page of pictures cannot, and starts from what the pages near it have shown.
//!
//! A page lends only what it has shown by itself. If it passed on what was lent to it, small errors
//! would add up from page to page, and after a hundred pages lines would be bent that were straight.

use super::layout::{Grid, Sheet, Side};
use super::render::{GX, GY};

/// How far one page departs from what the lasers say. Lengths are in image widths on the desk.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub side: Side,
    w: f32,
    h: f32,
    up: Vec<f32>, // on a grid of GX by GY
}

/// Pages asked for one shape.
const NEAR: usize = 4;

impl Shape {
    /// None for a page whose size was not measured.
    pub fn of(s: &Sheet) -> Option<Shape> {
        let (k, g) = (s.scale?, s.shift.as_ref()?);
        let (w, h) = (s.w / k, s.h / k);
        Some(Shape { side: s.side, w: w as f32, h: h as f32, up: g.iter().flatten().map(|v| (v * h) as f32).collect() })
    }

    /// Gives a page the shape that the nearest ones like it have in common; `near` begins with
    /// the nearest. A single one is not enough: it may have been held in its own way. Returns
    /// whether there was something to give.
    pub fn lend(near: &[Shape], s: &mut Sheet) -> bool {
        let Some(k) = s.scale else { return false };
        let (w, h) = ((s.w / k) as f32, (s.h / k) as f32);
        let like: Vec<&Shape> = near.iter().filter(|n| n.side == s.side && (n.h / h - 1.0).abs() < 0.03 && (n.w / w - 1.0).abs() < 0.08).take(NEAR).collect();
        if like.len() < 2 || s.shift.is_some() {
            return false;
        }
        let mid = |i: usize| {
            let mut v: Vec<f32> = like.iter().map(|n| n.up[i]).collect();
            v.sort_unstable_by(f32::total_cmp);
            ((v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.0 / h) as f64
        };
        s.shift = Some((0..GY).map(|j| (0..GX).map(|i| mid(j * GX + i)).collect()).collect::<Grid>());
        true
    }

    pub fn save(&self, version: u32) -> Vec<u8> {
        let head = [version, self.side as u32, self.w.to_bits(), self.h.to_bits()];
        head.into_iter().chain(self.up.iter().map(|v| v.to_bits())).flat_map(u32::to_le_bytes).collect()
    }

    /// Reads what `save` wrote. Shapes from another version, or damaged ones, are not used.
    pub fn read(b: &[u8], version: u32) -> Option<Shape> {
        let v: Vec<u32> = b.chunks_exact(4).map(|b| u32::from_le_bytes(b.try_into().unwrap())).collect();
        if b.len() != 4 * (4 + GX * GY) || v[0] != version {
            return None;
        }
        let side = [Side::Left, Side::Right, Side::Single].into_iter().find(|s| *s as u32 == v[1])?;
        let f: Vec<f32> = v[2..].iter().map(|&v| f32::from_bits(v)).collect();
        let sane = f[0] > 0.0 && f[1] > 0.0 && f[2..].iter().all(|v| v.abs() < 0.05);
        sane.then(|| Shape { side, w: f[0], h: f[1], up: f[2..].to_vec() })
    }
}

#[cfg(test)]
mod tests {
    use super::super::layout::Pt;
    use super::*;

    fn sheet(side: Side, w: f64, up: Option<f64>) -> Sheet {
        let line = |y: f64| (0..64).map(|i| Pt { x: i as f64 / 100.0, y }).collect::<Vec<_>>();
        let shift = up.map(|u| vec![vec![u; GX]; GY]);
        Sheet { top: line(0.1), mid: None, bot: line(0.5), w: w * 1.5, h: 0.6 * 1.5, side, shift, laser: true, lean: None, scale: Some(1.5), hand: false, deep: None, ends: [Vec::new(), Vec::new()], sure: [false; 4] }
    }

    #[test]
    fn pages_near_lend_what_they_have_in_common() {
        let of = |side, w, up| Shape::of(&sheet(side, w, Some(up))).unwrap();
        let near = [of(Side::Right, 0.4, 0.9), of(Side::Left, 0.4, 0.010), of(Side::Left, 0.5, 0.9), of(Side::Left, 0.41, 0.012), of(Side::Left, 0.4, 0.4)];
        let lent = |near: &[Shape], up| {
            let mut s = sheet(Side::Left, 0.4, up);
            Shape::lend(near, &mut s);
            s.shift.map(|g| (g[0][0] * 1e4).round() / 1e4)
        };
        assert_eq!(lent(&near, None), Some(0.012), "the middle of three; other sides and sizes do not count");
        assert_eq!(lent(&near[..3], None), None, "one page alone teaches nothing");
        assert_eq!(lent(&near, Some(0.5)), Some(0.5), "what a page shows itself counts more");
    }

    #[test]
    fn shapes_come_back_from_the_disk() {
        let s = Shape::of(&sheet(Side::Right, 0.4, Some(0.02))).unwrap();
        let b = s.save(6);
        assert_eq!(Shape::read(&b, 6), Some(s));
        assert_eq!(Shape::read(&b, 7), None, "another version");
        assert_eq!(Shape::read(&b[..b.len() - 4], 6), None, "cut short");
        assert_eq!(Shape::read(&b.iter().map(|b| !b).collect::<Vec<_>>(), 6), None, "damaged");
    }
}
