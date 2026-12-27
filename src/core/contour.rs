//! Finds pages on a desk that is about as bright as paper, by the edges around them.

use super::img::*;
use super::layout::Pt;
use crate::par;

/// The slope that an edge of paper has at least; the folds of a white sheet stay below.
const EDGE: u8 = 9;

/// How steeply brightness and colour change, 0 to 255.
fn slopes(m: &Img) -> Vec<u8> {
    let (w, h) = (m.w, m.h);
    let mut a = vec![[0f32; 3]; w * h];
    par::rows_mut(&mut a, w, |y0, out| {
        for (o, p) in out.iter_mut().zip(m.pix[y0 * w * 3..].chunks_exact(3)) {
            let (y, cb, cr) = ycc(p);
            *o = [y as f32, 1.5 * cb as f32, 1.5 * cr as f32];
        }
    });
    let mut b = vec![[0f32; 3]; w * h];
    let soft = |from: &[[f32; 3]], to: &mut [[f32; 3]], dx: usize, dy: usize| {
        par::rows_mut(to, w, |y0, out| {
            for (i, o) in out.iter_mut().enumerate() {
                let (x, y) = (i % w, y0 + i / w);
                let c = &from[y * w + x];
                let p = &from[y.saturating_sub(dy) * w + x.saturating_sub(dx)];
                let n = &from[(y + dy).min(h - 1) * w + (x + dx).min(w - 1)];
                for k in 0..3 {
                    o[k] = (p[k] + 2.0 * c[k] + n[k]) * 0.25;
                }
            }
        });
    };
    for _ in 0..2 {
        soft(&a, &mut b, 1, 0);
        soft(&b, &mut a, 0, 1);
    }
    let mut g = vec![0u8; w * h];
    par::rows_mut(&mut g, w, |y0, out| {
        for (i, o) in out.iter_mut().enumerate() {
            let (x, y) = (i % w, y0 + i / w);
            let (l, r) = (&a[y * w + x.saturating_sub(1)], &a[y * w + (x + 1).min(w - 1)]);
            let (u, d) = (&a[y.saturating_sub(1) * w + x], &a[(y + 1).min(h - 1) * w + x]);
            let s: f32 = (0..3).map(|k| (r[k] - l[k]).powi(2) + (d[k] - u[k]).powi(2)).sum();
            *o = s.sqrt() as u8;
        }
    });
    g
}

const DESK: u8 = 1;
const PAPER: u8 = 2;

/// Lets what is known spread to where nothing is, gentle slopes first. `wet` holds by slope the
/// places it spreads from.
fn flood(of: &mut [u8], mut wet: Vec<Vec<u32>>, g: &[u8], w: usize) {
    let n = of.len();
    for level in 0..256 {
        while let Some(i) = wet[level].pop() {
            let (i, x) = (i as usize, i as usize % w);
            let mut run = |j: usize| {
                if of[j] == 0 {
                    of[j] = of[i];
                    wet[level.max(g[j] as usize)].push(j as u32);
                }
            };
            if x > 0 {
                run(i - 1);
            }
            if x < w - 1 {
                run(i + 1);
            }
            if i >= w {
                run(i - w);
            }
            if i + w < n {
                run(i + w);
            }
        }
    }
}

/// The paper in the middle of the picture. The picture is flooded from its border and from its
/// middle, gentle slopes first; the floods meet along the strongest closed line between them.
/// If that line is no edge of paper, says whether there is any print in the picture.
///
/// `book` are places known to lie on it, in image widths. With some in the margins, the frame of
/// a picture can no longer pass for the edge of the page, however much stronger it is.
pub fn paper(m: &Img, book: &[Pt]) -> Result<Vec<bool>, bool> {
    let (w, h) = (m.w, m.h);
    let g = slopes(m);
    let mut of = vec![0u8; w * h];
    let mut wet: Vec<Vec<u32>> = vec![Vec::new(); 256];
    let r = (w / 100).max(2);
    for y in 0..h {
        for x in 0..w {
            let rim = x < r || y < r || x >= w - r || y >= h - r;
            if rim || (x * 5 / w == 2 && y * 5 / h == 2) {
                of[y * w + x] = if rim { DESK } else { PAPER };
                wet[0].push((y * w + x) as u32);
            }
        }
    }
    for p in book {
        let i = (p.y * w as f64) as usize * w + (p.x * w as f64) as usize;
        if of.get(i) == Some(&0) {
            of[i] = PAPER;
            wet[0].push(i as u32);
        }
    }
    flood(&mut of, wet, &g, w);
    let (mut line, mut steep) = (0, 0);
    // How the lightest spots nearby differ from one side of the line to the other.
    let mut apart = [Vec::new(), Vec::new(), Vec::new()];
    let far = (w / 100).max(4);
    for i in w + 1..w * (h - 1) - 1 {
        if of[i] == PAPER && [i - 1, i + 1, i - w, i + w].iter().any(|&j| of[j] == DESK) {
            line += 1;
            steep += (g[i] >= EDGE) as usize;
            let (x, y) = (i % w, i / w);
            let mut best = [(-1i32, 0i32, 0i32); 2];
            for y in [y.saturating_sub(far), y, (y + far).min(h - 1)] {
                for x in [x.saturating_sub(far), x, (x + far).min(w - 1)] {
                    let j = y * w + x;
                    let c = ycc(&m.pix[j * 3..j * 3 + 3]);
                    let b = &mut best[(of[j] == PAPER) as usize];
                    if g[j] < EDGE && c.0 as i32 > b.0 {
                        *b = (c.0 as i32, c.1 as i32, c.2 as i32);
                    }
                }
            }
            let (d, p) = (best[0], best[1]);
            if d.0 >= 0 && p.0 >= 0 {
                for (a, v) in apart.iter_mut().zip([p.0 - d.0, p.1 - d.1, p.2 - d.2]) {
                    a.push(v as f64);
                }
            }
        }
    }
    // Around a block of print or a frame the paper is the same on both sides.
    let apart: f64 = apart.map(|mut a| percentile_mut(&mut a, 0.5).abs()).iter().sum();
    if steep * 10 > line * 7 && apart >= 5.0 {
        return Ok(of.iter().map(|&o| o == PAPER).collect());
    }
    let sharp = g.iter().filter(|&&v| v >= 4 * EDGE).count();
    Err(sharp * 200 > g.len())
}

/// What may be more of the page above and below it: a dark band of print has a stronger edge on
/// its inside than towards the desk, but one just as sharp there, and it is as thick everywhere.
pub fn bands(m: &Img, page: &[bool]) -> Vec<Vec<usize>> {
    let (w, h) = (m.w, m.h);
    let g = slopes(m);
    let (r, gap) = ((w / 100).max(2), (w / 150).max(3) as isize);
    // The first and the last row of the page in every column that shows most of it.
    let span = |x: usize| Some([(0..h).find(|y| page[y * w + x])? as isize, (0..h).rfind(|y| page[y * w + x])? as isize]);
    let spans: Vec<(usize, [isize; 2])> = (r..w - r).filter_map(|x| Some((x, span(x)?))).collect();
    let tall = spans.iter().map(|(_, [a, b])| b - a).max().unwrap_or(0);
    let spans: Vec<_> = spans.into_iter().filter(|(_, [a, b])| (b - a) * 3 > tall * 2).collect();
    let mut found = Vec::new();
    for dir in [-1, 1] {
        let row = |x: usize, y: isize| y as usize * w + x;
        let ends: Vec<(usize, isize)> = spans.iter().map(|&(x, s)| (x, s[(dir > 0) as usize])).collect();
        let mut of: Vec<u8> = page.iter().map(|&p| if p { PAPER } else { 0 }).collect();
        let mut wet: Vec<Vec<u32>> = vec![Vec::new(); 256];
        let mut start = |i: usize, what: u8| if of[i] == 0 {
            of[i] = what;
            wet[0].push(i as u32);
        };
        (0..w * h).filter(|i| { let (x, y) = (i % w, i / w); x < r || y < r || x >= w - r || y >= h - r }).for_each(|i| start(i, DESK));
        for &(x, y) in &ends {
            (1..=gap).map(|k| y + k * dir).filter(|y| (0..h as isize).contains(y)).for_each(|y| start(row(x, y), PAPER));
        }
        flood(&mut of, wet, &g, w);
        let thick: Vec<isize> = ends.iter().map(|&(x, y)| (1..).find(|k| { let y = y + k * dir; y < 0 || y >= h as isize || of[row(x, y)] != PAPER }).unwrap() - 1).collect();
        let mut by: Vec<f64> = thick.iter().map(|&t| t as f64).collect();
        if by.is_empty() {
            continue;
        }
        let (thin, most) = (percentile_mut(&mut by, 0.2), percentile_mut(&mut by, 0.9));
        let sharp = ends.iter().zip(&thick).filter(|(&(x, y), t)| (0..3).map(|k| y + (*t + k) * dir).any(|y| (0..h as isize).contains(&y) && g[row(x, y)] >= EDGE)).count();
        if most > 1.5 * gap as f64 && thin > 0.6 * most && sharp * 10 > ends.len() * 8 {
            found.push(ends.iter().zip(&thick).filter(|(_, &t)| t as f64 <= 1.2 * most).flat_map(|(&(x, y), &t)| (1..=t).map(move |k| row(x, y + k * dir))).collect());
        }
    }
    found
}
