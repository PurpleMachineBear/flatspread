//! Reads the text on finished pages. It runs in a process of its own, so that the memory of the
//! neural networks is gone as soon as there is nothing left to read.

mod engine;

use crate::core::img::{components, shrink, Img};
use crate::json::obj;
use crate::text::{self, Line};
use crate::{jpeg, par};
use engine::{Detect, Read, HIGH};
use std::io::{BufRead, Write};
use std::path::Path;
use std::sync::mpsc::sync_channel;

/// The page is searched for text at this size, upright or lying.
const LONG: usize = 1600;
const SHORT: usize = 1216;

pub fn alphabet() -> Vec<char> {
    include_str!("alphabet.txt").lines().map(|l| l.chars().next().unwrap_or(' ')).collect()
}

/// A slanted rectangle around one line of text, in pixels.
#[derive(Clone, Copy, Debug)]
struct Strip {
    x: f64, // where the middle of the line starts
    y: f64,
    dx: f64, // which way it runs
    dy: f64,
    long: f64,
    high: f64,
}

/// Reads file names line by line and answers each with one line, in order.
pub fn serve(models: &Path) {
    let mut out = std::io::stdout();
    let (mut find, mut read) = match engine::open(models) {
        Ok(e) => e,
        Err(e) => {
            let _ = writeln!(out, "{}", obj([("error", e.into())]).write(false));
            return;
        }
    };
    // The next page is searched while this one is read.
    let (tx, rx) = sync_channel(0);
    std::thread::spawn(move || {
        for name in std::io::stdin().lock().lines().map_while(Result::ok) {
            if tx.send(look(&mut *find, Path::new(&name))).is_err() {
                return;
            }
        }
    });
    let letters = alphabet();
    if writeln!(out, "{{}}").is_err() {
        return; // the greeting says that the models are ready
    }
    for page in rx {
        let r = page.and_then(|cuts| recognise(&mut *read, &letters, cuts));
        let r = r.map_or_else(|e| obj([("error", e.into())]).write(false), |l| text::write(&l));
        if writeln!(out, "{r}").is_err() {
            break;
        }
    }
    // Some versions of ONNX Runtime crash when they are taken down in the usual way.
    extern "C" {
        fn _exit(code: i32) -> !;
    }
    let _ = out.flush();
    unsafe { _exit(0) }
}

fn look(find: &mut dyn Detect, file: &Path) -> Result<Vec<Cut>, String> {
    let (pix, w, h) = jpeg::decode(&std::fs::read(file).map_err(|e| e.to_string())?, 1)?;
    let m = Img { w, h, pix };
    let small = shrink(&m, LONG.min(SHORT * w.max(h) / w.min(h)));
    let s = small.as_ref().unwrap_or(&m);
    let (cw, ch) = if w > h { (LONG, SHORT) } else { (SHORT, LONG) };
    let mut x = vec![0f32; cw * ch * 3];
    for (c, plane) in x.chunks_exact_mut(cw * ch).enumerate() {
        let (mean, dev) = ([0.485, 0.456, 0.406][c], [0.229, 0.224, 0.225][c]);
        let level: Vec<f32> = (0..256).map(|v| (v as f32 / 255.0 - mean) / dev).collect();
        for (row, from) in plane.chunks_exact_mut(cw).zip(s.pix.chunks_exact(s.w * 3)) {
            row.iter_mut().zip(from.chunks_exact(3)).for_each(|(o, p)| *o = level[p[2 - c] as usize]);
        }
    }
    let map = find.run(&mut x, cw, ch)?;
    let k = w as f64 / s.w as f64;
    drop(x);
    let strips: Vec<_> = components(&map.iter().map(|&v| v > 0.3).collect::<Vec<_>>(), cw, ch).iter().filter_map(|c| strip(c, &map, cw, k)).collect();
    Ok(par::map(strips.len(), |i| cut_out(&m, strips[i])))
}

/// Fits a strip around one spot of the map, which marks only the core of the line.
fn strip(spot: &[usize], map: &[f32], w: usize, k: f64) -> Option<Strip> {
    let n = spot.len() as f64;
    if spot.iter().map(|&p| map[p] as f64).sum::<f64>() < 0.6 * n {
        return None;
    }
    let at = |&p: &usize| ((p % w) as f64 + 0.5, (p / w) as f64 + 0.5);
    let (mut lo, mut hi, mut mid) = ((f64::MAX, f64::MAX), (0f64, 0f64), (0.0, 0.0));
    for (x, y) in spot.iter().map(at) {
        lo = (lo.0.min(x), lo.1.min(y));
        hi = (hi.0.max(x), hi.1.max(y));
        mid = (mid.0 + x / n, mid.1 + y / n);
    }
    let (bw, bh) = (hi.0 - lo.0 + 1.0, hi.1 - lo.1 + 1.0);
    let down = bh > bw * 1.5;
    // The slope across the line, for lines long enough to show one.
    let slope = if bw.max(bh) > 4.0 * bw.min(bh) {
        let (mut uu, mut uv) = (0.0, 0.0);
        for (x, y) in spot.iter().map(at) {
            let (u, v) = if down { (y - mid.1, x - mid.0) } else { (x - mid.0, y - mid.1) };
            uu += u * u;
            uv += u * v;
        }
        (uv / uu).clamp(-0.2, 0.2)
    } else {
        0.0
    };
    let r = (1.0 + slope * slope).sqrt();
    let (dx, dy) = if down { (slope / r, 1.0 / r) } else { (1.0 / r, slope / r) };
    let (mut a, mut b) = ((f64::MAX, f64::MIN), (f64::MAX, f64::MIN));
    for (x, y) in spot.iter().map(at) {
        let (x, y) = (x - mid.0, y - mid.1);
        let (u, v) = (x * dx + y * dy, y * dx - x * dy);
        a = (a.0.min(u), a.1.max(u));
        b = (b.0.min(v), b.1.max(v));
    }
    let (long, high) = (a.1 - a.0 + 1.0, b.1 - b.0 + 1.0);
    if long.min(high) < 4.0 {
        return None;
    }
    let grow = long * high * 1.5 / (2.0 * (long + high));
    let (u, v) = (a.0 - 0.5 - grow, (b.0 + b.1) / 2.0);
    Some(Strip { x: (mid.0 + u * dx - v * dy) * k, y: (mid.1 + u * dy + v * dx) * k, dx, dy, long: (long + 2.0 * grow) * k, high: (high + 2.0 * grow) * k })
}

/// A strip straightened to `n` columns of the reader's height, as planes of blue, green and red.
struct Cut {
    s: Strip,
    n: usize,
    pix: Vec<u8>,
}

impl Cut {
    /// Where there is no print between the first and the last, from column to column.
    fn gaps(&self) -> Vec<(f64, f64)> {
        let n = self.n;
        let m = &self.pix[HIGH * n..2 * HIGH * n]; // green
        let mut count = [0usize; 256];
        m.iter().for_each(|&v| count[v as usize] += 1);
        let tone = |f: f64| {
            let mut s = 0;
            count.iter().position(|c| { s += c; s as f64 >= f * m.len() as f64 }).unwrap_or(255) as f64
        };
        let (ink, paper) = (tone(0.02), tone(0.7));
        let dark = ink + (paper - ink) * 0.55;
        let mut print = vec![false; n];
        // The lines above and below may reach in, and a rule under the print leaves no gaps.
        for row in m.chunks_exact(n).take(HIGH - 4).skip(4) {
            if row.iter().filter(|&&v| (v as f64) < dark).count() * 10 <= n * 7 {
                row.iter().zip(&mut print).for_each(|(&v, p)| *p |= (v as f64) < dark);
            }
        }
        let ends: Vec<usize> = (0..n).filter(|&x| print[x]).collect();
        ends.windows(2).filter(|e| e[1] > e[0] + 1).map(|e| (e[0] as f64 + 1.0, e[1] as f64)).collect()
    }
}

fn cut_out(m: &Img, s: Strip) -> Cut {
    let n = ((s.long * HIGH as f64 / s.high).round() as usize).clamp(8, engine::WIDEST);
    let mut out = vec![0u8; n * HIGH * 3];
    let (ku, kv) = (s.long / n as f64, s.high / HIGH as f64);
    let (nu, nv) = (ku.ceil().clamp(1.0, 8.0) as usize, kv.ceil().clamp(1.0, 8.0) as usize);
    let share = 1.0 / (nu * nv) as f32;
    for j in 0..HIGH {
        for i in 0..n {
            let mut sum = [0f32; 3];
            for b in 0..nv {
                let v = (j as f64 + (b as f64 + 0.5) / nv as f64) * kv - s.high / 2.0;
                for a in 0..nu {
                    let u = (i as f64 + (a as f64 + 0.5) / nu as f64) * ku;
                    let x = (s.x + u * s.dx - v * s.dy - 0.5).clamp(0.0, (m.w - 1) as f64);
                    let y = (s.y + u * s.dy + v * s.dx - 0.5).clamp(0.0, (m.h - 1) as f64);
                    let (x0, y0) = (x as usize, y as usize);
                    let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
                    let (x1, y1) = ((x0 + 1).min(m.w - 1), (y0 + 1).min(m.h - 1));
                    let (p, q, r, t) = (m.at(x0, y0), m.at(x1, y0), m.at(x0, y1), m.at(x1, y1));
                    for c in 0..3 {
                        let top = p[c] as f32 + (q[c] as f32 - p[c] as f32) * fx;
                        let low = r[c] as f32 + (t[c] as f32 - r[c] as f32) * fx;
                        sum[c] += top + (low - top) * fy;
                    }
                }
            }
            for c in 0..3 {
                out[(c * HIGH + j) * n + i] = (sum[2 - c] * share + 0.5) as u8;
            }
        }
    }
    Cut { s, n, pix: out }
}

fn recognise(read: &mut dyn Read, letters: &[char], mut todo: Vec<Cut>) -> Result<Vec<Line>, String> {
    todo.sort_by_key(|c| std::cmp::Reverse(c.n)); // strips of like length go together
    let mut lines = Vec::new();
    while !todo.is_empty() {
        let (n, w) = read.shape(todo[0].n);
        let group: Vec<_> = todo.drain(..n.min(todo.len())).collect();
        let mut x = vec![0f32; n * 3 * HIGH * w];
        for (o, g) in x.chunks_exact_mut(3 * HIGH * w).zip(&group) {
            for (o, g) in o.chunks_exact_mut(w).zip(g.pix.chunks_exact(g.n)) {
                o.iter_mut().zip(g).for_each(|(o, &v)| *o = v as f32 / 127.5 - 1.0);
            }
        }
        let (ids, prob) = read.run(&mut x, n, w)?;
        let steps = w / 8;
        lines.extend(group.iter().enumerate().filter_map(|(i, g)| line(&ids[i * steps..][..steps], &prob[i * steps..][..steps], letters, g)));
    }
    Ok(in_reading_order(lines))
}

/// The reader names a letter this much further on than where its middle is, measured on 50,000
/// pairs of letters and the paper between them.
const LATE: f64 = 5.0;

/// Joins the reader's columns to letters: a letter stands for as long as it is named.
fn line(ids: &[i32], prob: &[f32], letters: &[char], c: &Cut) -> Option<Line> {
    let (s, n) = (&c.s, c.n as f64);
    let (mut text, mut sure, mut last) = (Vec::<(char, f64)>::new(), 0.0, 0);
    let mut first = 0;
    for (i, (&id, &p)) in ids.iter().zip(prob).enumerate() {
        let at = |i: usize| ((i as f64 + 0.5) * 8.0 - LATE).min(n);
        if id > 0 && id == last {
            text.last_mut().unwrap().1 = (at(first) + at(i)) / 2.0;
        } else if id > 0 {
            text.push((*letters.get(id as usize - 1)?, at(i)));
            sure += p;
            first = i;
        }
        last = id;
    }
    if text.iter().all(|l| l.0 == ' ') || sure < 0.5 * text.len() as f32 {
        return None;
    }
    space(&mut text, &c.gaps());
    let (text, mid): (String, Vec<f64>) = text.into_iter().map(|(l, x)| (l, x / n * s.long)).unzip();
    let count = mid.len();
    let half = if count > 1 { (mid[count - 1] - mid[0]) / (count - 1) as f64 / 2.0 } else { s.high.min(s.long) / 2.0 };
    let mut cut = vec![(mid[0] - half).max(0.0)];
    cut.extend(mid.windows(2).map(|m| (m[0] + m[1]) / 2.0));
    cut.push((mid[count - 1] + half).min(s.long));
    Some(Line { text, cut, x: s.x, y: s.y, dx: s.dx, dy: s.dy, high: s.high })
}

/// The reader leaves out a tenth of the spaces between words, but the paper there shows. Adds them
/// to letters and their middles, from the `gaps` without print in the line.
fn space(text: &mut Vec<(char, f64)>, gaps: &[(f64, f64)]) {
    let alone = |c: char| c != ' ' && c < '\u{250}'; // of a script that puts spaces between words
    let mut steps: Vec<f64> = text.windows(2).filter(|p| alone(p[0].0) && alone(p[1].0)).map(|p| p[1].1 - p[0].1).collect();
    if steps.len() < 4 {
        return;
    }
    steps.sort_by(f64::total_cmp);
    let step = steps[steps.len() / 2];
    let wide: Vec<(f64, f64)> = gaps.iter().filter(|g| g.1 - g.0 >= 0.45 * step).map(|g| ((g.0 + g.1) / 2.0, g.1 - g.0)).collect();
    let near = 0.25 * step;
    // Whether a space has been read between two letters where there is no gap. It belongs to one
    // next to it then.
    let stray = |a: Option<&(char, f64)>, s: Option<&(char, f64)>, b: Option<&(char, f64)>| match (a, s, b) {
        (Some(a), Some((' ', _)), Some(b)) => !wide.iter().any(|g| a.1 + near <= g.0 && g.0 <= b.1 - near),
        _ => false,
    };
    let mut new = Vec::new();
    for &(at, width) in &wide {
        let k = text.partition_point(|l| l.1 <= at);
        if k == 0 || k == text.len() {
            continue;
        }
        let (a, b) = (text[k - 1], text[k]);
        // A narrow figure has as much paper around it, and none belongs before a comma.
        let close = a.0.is_ascii_digit() && b.0.is_ascii_digit() || ".,;:!?)]}%".contains(b.0) || "([{".contains(a.0);
        if !alone(a.0) || !alone(b.0) || width < step * if close { 1.2 } else if a.0 == '1' || b.0 == '1' { 0.8 } else { 0.0 } {
            continue;
        }
        let get = |i: usize| text.get(i);
        let before = at - a.1 < near && k >= 3 && stray(get(k - 3), get(k - 2), get(k - 1));
        let after = b.1 - at < near && stray(get(k), get(k + 1), get(k + 2));
        if !before && !after {
            new.push((k, at));
        }
    }
    new.dedup_by_key(|n| n.0);
    new.into_iter().rev().for_each(|(k, at)| text.insert(k, (' ', at)));
}

/// Left, top, right and bottom.
type Frame = [f64; 4];

fn in_reading_order(lines: Vec<Line>) -> Vec<Line> {
    let down = |l: &Line| l.dy > l.dx;
    let count = |d: bool| lines.iter().filter(|l| down(l) == d).map(|l| l.text.chars().count()).sum::<usize>();
    let vertical = count(true) > count(false);
    let frame = |l: &Line| {
        let end = *l.cut.last().unwrap();
        let (x, y, r) = (l.x + end * l.dx, l.y + end * l.dy, l.high / 2.0);
        let f = if down(l) { [l.x.min(x) - r, l.y, l.x.max(x) + r, y] } else { [l.x, l.y.min(y) - r, x, l.y.max(y) + r] };
        // Vertical text is read from the right. Seen from the side, that is top to bottom again.
        if vertical { [f[1], -f[2], f[3], -f[0]] } else { f }
    };
    let frames: Vec<Frame> = lines.iter().map(frame).collect();
    let mut order = Vec::new();
    arrange((0..lines.len()).collect(), &frames, &mut order);
    let mut lines: Vec<_> = lines.into_iter().map(Some).collect();
    order.into_iter().filter_map(|i| lines[i].take()).collect()
}

/// Cuts a page into columns and blocks until only single rows are left.
fn arrange(ids: Vec<usize>, f: &[Frame], out: &mut Vec<usize>) {
    let median = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    };
    if ids.len() < 2 {
        return out.extend(ids);
    }
    let high = median(ids.iter().map(|&i| f[i][3] - f[i][1]).collect());
    // The widest empty stripe, as its size and middle.
    let gap = |a: usize| {
        let mut v: Vec<_> = ids.iter().map(|&i| (f[i][a], f[i][a + 2])).collect();
        v.sort_by(|p, q| p.0.total_cmp(&q.0));
        let (mut end, mut best) = (v[0].1, (0.0, 0.0));
        for (s, e) in v {
            if s - end > best.0 {
                best = (s - end, (s + end) / 2.0);
            }
            end = end.max(e);
        }
        best
    };
    let split = |a: usize, at: f64| ids.iter().partition::<Vec<usize>, _>(|&&i| f[i][a] < at);
    let (size, at) = gap(0);
    if size > 0.7 * high {
        // Columns of prose are read one after the other, but the cells of a table row by row.
        let (l, r) = split(0, at);
        let prose = |v: &[usize]| v.len() > 2 && median(v.iter().map(|&i| f[i][2] - f[i][0]).collect()) > 8.0 * high;
        if prose(&l) && prose(&r) {
            arrange(l, f, out);
            return arrange(r, f, out);
        }
    }
    let (size, at) = gap(1);
    if size > 0.0 {
        let (t, b) = split(1, at);
        arrange(t, f, out);
        return arrange(b, f, out);
    }
    // Lines that overlap in height: take rows as they come.
    let mut ids = ids;
    let mid = |i: usize| (f[i][1] + f[i][3]) / 2.0;
    ids.sort_by(|&a, &b| mid(a).total_cmp(&mid(b)));
    while !ids.is_empty() {
        let row = mid(ids[0]) + 0.5 * high;
        let n = ids.iter().take_while(|&&i| mid(i) < row).count().max(1);
        let mut r: Vec<_> = ids.drain(..n).collect();
        r.sort_by(|&a, &b| f[a][0].total_cmp(&f[b][0]));
        out.extend(r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Text at a slope must be cut out straight, whichever way it runs.
    #[test]
    fn strips_follow_the_line() {
        for (down, slope) in [(false, 0.0), (false, 0.06), (false, -0.1), (true, 0.0), (true, 0.05)] {
            // A dark bar whose first quarter is black, on white paper.
            let (w, h) = (900, 900);
            let mut m = Img::scratch(w, h);
            let mut map = vec![0f32; w * h];
            for y in 0..h {
                for x in 0..w {
                    let (u, v) = if down { (y as f64, x as f64) } else { (x as f64, y as f64) };
                    let on = (100.0..800.0).contains(&u) && (v - 450.0 - slope * (u - 450.0)).abs() < 20.0;
                    m.pix[(y * w + x) * 3..][..3].fill(if !on { 255 } else if u < 275.0 { 0 } else { 120 });
                    map[y * w + x] = on as u8 as f32;
                }
            }
            let c = components(&map.iter().map(|&v| v > 0.3).collect::<Vec<_>>(), w, h);
            let s = strip(&c[0], &map, w, 1.0).unwrap();
            let Cut { n, pix, .. } = cut_out(&m, s);
            let at = |u: f64, v: f64| pix[(v * HIGH as f64) as usize * n + (u * n as f64) as usize];
            let part = 700.0 / s.long; // the bar's share of the strip
            for u in [0.1, 0.5, 0.9] {
                let u = 0.5 + (u - 0.5) * part;
                assert!(at(u, 0.5) < 128 && at(u, 0.03) > 240 && at(u, 0.97) > 240, "{down} {slope} at {u}: {} {} {}", at(u, 0.03), at(u, 0.5), at(u, 0.97));
            }
            assert!(at(0.5 - 0.4 * part, 0.5) < 10, "it runs the wrong way");
        }
    }

    #[test]
    fn repeated_columns_are_one_letter() {
        let s = Strip { x: 0.0, y: 0.0, dx: 1.0, dy: 0.0, long: 160.0, high: 48.0 };
        let ids = [0, 1, 1, 1, 0, 1, 2, 2, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let c = |n| Cut { s, n, pix: vec![255; n * HIGH * 3] };
        let l = line(&ids, &[0.9; 20], &['甲', 'b', 'c', 'd', 'e', 'f', 'g'], &c(160)).unwrap();
        assert_eq!(l.text, "甲甲bg");
        assert_eq!(l.cut.len(), 5);
        assert!(l.cut.windows(2).all(|c| c[0] < c[1]), "{:?}", l.cut);
        assert!(line(&ids, &[0.3; 20], &['x'; 9], &c(160)).is_none(), "guesses are left out");
        assert!(line(&[0; 9], &[0.9; 9], &['x'; 9], &c(72)).is_none());
    }

    /// Spaces that the reader has left out are seen in the picture, wherever it says the letters
    /// are, as long as that is not off by half a letter. None is made up.
    #[test]
    fn words_are_kept_apart() {
        let cases = [
            ("So she was considering in her own mind", "Soshewas considering inherown mind"),
            ("waistcoat-pocket, and looked at it", "waistcoat-pocket,andlookedat it"),
            ("figures 11 and 1911 stay", "figures11 and1911 stay"),
            ("in Section 1.1, we (as in 1) show", "inSection1.1,we (as in1)show"),
            ("nothing to do here", "nothing to do here"),
        ];
        for (full, read) in cases {
            for off in [-5i32, -2, 0, 2, 5] {
                // Letters of all widths, as they are printed, and between words a little more paper.
                let (mut x, mut mids, mut print) = (6usize, Vec::new(), Vec::new());
                for c in full.chars() {
                    let wide = match c { ' ' => { x += 7; continue } 'i' | 'l' | 't' | '1' | ',' | '.' | '-' => 5, 'm' | 'w' => 19, _ => 12 };
                    let side = if c == '1' { 4 } else { 1 };
                    print.push((x + side, x + side + wide));
                    mids.push((c, x + side + wide / 2));
                    x += wide + 2 * side;
                }
                let n = (x + 6).div_ceil(8) * 8;
                let mut c = Cut { s: Strip { x: 0.0, y: 0.0, dx: 1.0, dy: 0.0, long: n as f64, high: 48.0 }, n, pix: vec![250; n * HIGH * 3] };
                for (a, b) in print {
                    for y in 12..36 {
                        (a..b).filter(|x| (x + y) % 3 == 0).for_each(|x| (0..3).for_each(|p| c.pix[(p * HIGH + y) * n + x] = 20));
                    }
                }
                // What the reader says: the letters without the spaces that it misses.
                let mut left = mids.iter();
                let mut text: Vec<(char, f64)> = Vec::new();
                for r in read.chars() {
                    let at = if r == ' ' { text.last().unwrap().1 + 8.0 } else { left.next().unwrap().1 as f64 + off as f64 * 0.5 };
                    text.push((r, at));
                }
                space(&mut text, &c.gaps());
                assert_eq!(text.iter().map(|l| l.0).collect::<String>(), full, "{off}");
                assert!(text.windows(2).all(|t| t[0].1 <= t[1].1), "{text:?}");
            }
        }
        // Scripts without spaces get none.
        let mut t: Vec<(char, f64)> = "武陵人捕魚為業，緣溪行".chars().enumerate().map(|(i, c)| (c, i as f64 * 40.0)).collect();
        space(&mut t, &(0..10).map(|i| (i as f64 * 40.0 + 10.0, i as f64 * 40.0 + 30.0)).collect::<Vec<_>>());
        assert!(t.iter().all(|c| c.0 != ' '));
    }

    #[test]
    fn reading_order() {
        let l = |t: &str, x: f64, y: f64, long: f64, down: bool| Line { text: t.into(), cut: vec![0.0, long], x, y, dx: !down as u8 as f64, dy: down as u8 as f64, high: 20.0 };
        let text = |v: Vec<Line>| in_reading_order(v).into_iter().map(|l| l.text).collect::<String>();
        // A headline over two columns.
        let mut v = vec![l("H", 0.0, 0.0, 900.0, false)];
        for i in 0..4 {
            v.push(l(&(i + 5).to_string(), 500.0, 50.0 + i as f64 * 30.0, 400.0, false));
            v.push(l(&(i + 1).to_string(), 0.0, 50.0 + i as f64 * 30.0, 400.0, false));
        }
        assert_eq!(text(v), "H12345678");
        // A table: short cells, row by row.
        let v = (0..9).map(|i| l(&i.to_string(), (8 - i) as f64 % 3.0 * 200.0, (8 - i) as f64 / 3.0 * 30.0, 60.0, false)).collect::<Vec<_>>();
        let rows = text(v.into_iter().map(|l| Line { y: (l.y / 30.0).floor() * 30.0, ..l }).collect());
        assert_eq!(rows, "876543210");
        // Vertical lines start at the right.
        let v = (0..5).map(|i| l(&i.to_string(), i as f64 * 40.0, 10.0, 600.0, true)).collect();
        assert_eq!(text(v), "43210");
    }

    #[test]
    fn the_alphabet_is_whole() {
        let a = alphabet();
        assert_eq!((a.len(), a.last()), (18384, Some(&' ')));
        assert!(include_str!("alphabet.txt").lines().all(|l| (1..3).contains(&l.chars().count())), "only flags have two");
    }
}
