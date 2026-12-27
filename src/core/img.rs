use crate::{buf::Buf, par, px};

/// Packed 8-bit RGB.
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub pix: Buf<u8>,
}

impl Img {
    /// An image with undefined contents.
    pub fn scratch(w: usize, h: usize) -> Img {
        Img { w, h, pix: Buf::new(w * h * 3) }
    }
    pub fn at(&self, x: usize, y: usize) -> &[u8] {
        &self.pix[(y * self.w + x) * 3..][..3]
    }
}

/// Box-filters the image so its longest side is at most `size`; None if it already is.
pub fn shrink(m: &Img, size: usize) -> Option<Img> {
    let s = m.w.max(m.h) as f64 / size as f64;
    if s <= 1.0 {
        return None;
    }
    let w = ((m.w as f64 / s) as usize).max(1);
    let h = ((m.h as f64 / s) as usize).max(1);
    let mut o = Img::scratch(w, h);
    par::rows_mut(&mut o.pix, w * 3, |y, out| px::shrink(&m.pix, m.w, m.h, out, w, h, y));
    Some(o)
}

pub fn luma(p: &[u8]) -> f64 {
    0.299 * p[0] as f64 + 0.587 * p[1] as f64 + 0.114 * p[2] as f64
}

/// By how much a photo has to be made brighter for its lightest parts to be as light as `white`:
/// exposure is one factor for all of it.
pub fn darkness(m: &Img, white: f64) -> f64 {
    let mut lit: Vec<f64> = m.pix.chunks_exact(3).step_by(7).map(luma).collect();
    white / percentile_mut(&mut lit, 0.98).max(1.0)
}

pub fn brighter(m: &Img, k: f64) -> Img {
    let to: Vec<u8> = (0..256).map(|v| (v as f64 * k).min(255.0) as u8).collect();
    let mut o = Img::scratch(m.w, m.h);
    par::rows_mut(&mut o.pix, m.w * 3, |y, out| out.iter_mut().zip(&m.pix[y * m.w * 3..]).for_each(|(o, &v)| *o = to[v as usize]));
    o
}

pub fn ycc(p: &[u8]) -> (f64, f64, f64) {
    let (r, g, b) = (p[0] as f64, p[1] as f64, p[2] as f64);
    (0.299 * r + 0.587 * g + 0.114 * b, -0.1687 * r - 0.3313 * g + 0.5 * b, 0.5 * r - 0.4187 * g - 0.0813 * b)
}

/// v limited to a..b.
pub fn clamp(v: f64, a: f64, b: f64) -> f64 {
    v.min(b).max(a)
}

pub fn percentile(v: &[f64], p: f64) -> f64 {
    percentile_mut(&mut v.to_vec(), p)
}

/// percentile for a slice whose order no longer matters.
pub fn percentile_mut(v: &mut [f64], p: f64) -> f64 {
    if v.is_empty() {
        return 0.0;
    }
    let k = (clamp(p, 0.0, 1.0) * (v.len() - 1) as f64) as usize;
    *v.select_nth_unstable_by(k, f64::total_cmp).1
}

/// Pixel lists of the 4-connected true regions, by their first pixels, and in rows within.
///
/// Works on whole stretches of a row: those that touch one of the row above join its region.
pub fn components(m: &[bool], w: usize, h: usize) -> Vec<Vec<usize>> {
    let mut runs: Vec<(usize, usize)> = Vec::new(); // from and to, over the whole picture
    let mut up: Vec<usize> = Vec::new(); // an earlier stretch of the same region, or itself
    fn root(up: &mut [usize], mut k: usize) -> usize {
        while up[k] != k {
            up[k] = up[up[k]];
            k = up[k];
        }
        k
    }
    let (mut above, mut row) = (0, 0); // where the stretches of the last row and of this one begin
    for y in 0..h {
        let line = &m[y * w..][..w];
        let mut x = 0;
        loop {
            x = next(line, x, true);
            if x == w {
                break;
            }
            let end = next(line, x, false);
            let (a, b, me) = (y * w + x, y * w + end, runs.len());
            up.push(me);
            while above < row && runs[above].1 + w <= a {
                above += 1;
            }
            for k in (above..row).take_while(|&k| runs[k].0 + w < b) {
                let (p, q) = (root(&mut up, k), root(&mut up, me));
                up[p.max(q)] = p.min(q);
            }
            runs.push((a, b));
            x = end;
        }
        (above, row) = (row, runs.len());
    }
    let mut size = vec![0; runs.len()];
    for k in 0..runs.len() {
        size[root(&mut up, k)] += runs[k].1 - runs[k].0;
    }
    let mut out: Vec<Vec<usize>> = Vec::new();
    let mut place = vec![0; runs.len()];
    for (k, &(a, b)) in runs.iter().enumerate() {
        let r = root(&mut up, k);
        if r == k {
            place[k] = out.len();
            out.push(Vec::with_capacity(size[k]));
        }
        out[place[r]].extend(a..b);
    }
    out
}

/// The first place from `x` on that is `want`, or the end.
fn next(line: &[bool], x: usize, want: bool) -> usize {
    let mut at = x;
    // Eight at a time where nothing changes.
    for c in line[x..].chunks_exact(8) {
        if c.iter().fold(false, |a, &v| a | (v == want)) {
            break;
        }
        at += 8;
    }
    line[at..].iter().position(|&v| v == want).map_or(line.len(), |k| at + k)
}

/// Grows (or, with want=false, erodes) a mask by a square radius.
///
/// Each pass doubles how far a pixel has looked, so even wide squares take few of them, and every
/// pass is one `or` of whole vectors.
pub fn dilate(m: &[bool], w: usize, h: usize, r: usize, want: bool) -> Vec<bool> {
    let or = |o: &mut [bool], a: &[bool], b: &[bool]| o.iter_mut().zip(a).zip(b).for_each(|((o, a), b)| *o = a | b);
    let span = 2 * r + 1;
    let mut mid = vec![false; w * h];
    par::rows_mut(&mut mid, w, |y0, out| {
        let (mut a, mut b) = (vec![false; w + 2 * r], vec![false; w + 2 * r]);
        for (o, inp) in out.chunks_exact_mut(w).zip(m[y0 * w..].chunks_exact(w)) {
            a[..r].fill(false);
            a[w + r..].fill(false);
            a[r..w + r].iter_mut().zip(inp).for_each(|(a, &v)| *a = v == want);
            let mut len = 1;
            while 2 * len <= span {
                let n = a.len() - len;
                or(&mut b[..n], &a[..n], &a[len..]);
                b[n..].copy_from_slice(&a[n..]);
                std::mem::swap(&mut a, &mut b);
                len *= 2;
            }
            or(o, &a[..w], &a[span - len..][..w]);
        }
    });
    // The same from row to row, with empty rows above and below.
    let mut a = vec![false; m.len() + 2 * r * w];
    a[r * w..][..m.len()].copy_from_slice(&mid);
    let mut b = vec![false; a.len()];
    let mut len = 1;
    while 2 * len <= span {
        par::rows_mut(&mut b, w, |y, o| {
            let near = &a[y * w..][..o.len()];
            let far = &a[((y + len) * w).min(a.len())..];
            let n = far.len().min(o.len());
            or(&mut o[..n], &near[..n], &far[..n]);
            o[n..].copy_from_slice(&near[n..]);
        });
        std::mem::swap(&mut a, &mut b);
        len *= 2;
    }
    let mut out = mid;
    par::rows_mut(&mut out, w, |y, o| {
        o.iter_mut().zip(&a[y * w..]).zip(&a[(y + span - len) * w..]).for_each(|((o, a), b)| *o = (a | b) == want);
    });
    out
}

/// Opens (want=false) or closes (want=true) a mask.
pub fn morph(m: &[bool], w: usize, h: usize, r: usize, want: bool) -> Vec<bool> {
    dilate(&dilate(m, w, h, r, want), w, h, r, !want)
}

const TERMS: usize = 6;

/// Weighted least squares for a polynomial of degree d in t.
pub fn polyfit(t: &[f64], y: &[f64], w: &[f64], d: usize) -> Vec<f64> {
    let n = d + 1;
    assert!(n <= TERMS);
    let mut a = [[0.0; TERMS + 1]; TERMS];
    for k in 0..t.len() {
        if w[k] == 0.0 {
            continue;
        }
        let mut pw = [0.0; 2 * TERMS];
        let mut p = w[k];
        for v in &mut pw[..2 * n] {
            *v = p;
            p *= t[k];
        }
        for i in 0..n {
            for j in 0..n {
                a[i][j] += pw[i + j];
            }
            a[i][n] += pw[i] * y[k];
        }
    }
    for i in 0..n {
        a[i][i] += 1e-9;
        let mut p = i;
        for r in i + 1..n {
            if a[r][i].abs() > a[p][i].abs() {
                p = r;
            }
        }
        a.swap(i, p);
        if a[i][i] == 0.0 {
            return vec![0.0; n];
        }
        let pivot = a[i];
        for (r, row) in a[..n].iter_mut().enumerate() {
            if r != i {
                let f = row[i] / pivot[i];
                for c in i..=n {
                    row[c] -= f * pivot[c];
                }
            }
        }
    }
    (0..n).map(|i| a[i][n] / a[i][i]).collect()
}

pub fn polyval(c: &[f64], t: f64) -> f64 {
    c.iter().rev().fold(0.0, |v, k| v * t + k)
}

/// How far an edge may stray and still be the same edge, in image widths: about half a millimetre.
pub const FINE: f64 = 0.001;

/// Fits with Tukey reweighting so fingers and nicks do not bend the curve. What is off by less
/// than `least`, in the units of `y`, always counts.
pub fn robust_poly(t: &[f64], y: &[f64], d: usize, least: f64) -> Vec<f64> {
    let mut w = vec![1.0; t.len()];
    let mut res = vec![0.0; t.len()];
    let mut c = Vec::new();
    for it in 0..12 {
        c = polyfit(t, y, &w, if it < 3 { d.min(2) } else { d });
        for i in 0..t.len() {
            res[i] = (y[i] - polyval(&c, t[i])).abs();
        }
        let mut s = (percentile(&res, 0.5) * 1.4826).max(least) * 4.0;
        if it < 3 {
            s *= 2.0;
        }
        for i in 0..t.len() {
            let u = res[i] / s;
            w[i] = if u < 1.0 { (1.0 - u * u) * (1.0 - u * u) } else { 0.0 };
        }
    }
    c
}

/// Weighs measurements against what was expected: the most likely coefficients when each one is
/// around zero, give or take `prior`, and each combination in `hold` too, give or take 1. The
/// scatter of the measurements need not be known, and strays do not count. Also gives the share
/// of measurements that agree.
pub fn weigh(rows: &[Vec<f64>], y: &[f64], w: &[f64], prior: &[f64], hold: &[Vec<f64>]) -> Option<(Vec<f64>, f64)> {
    const PART: usize = 256;
    let n = prior.len();
    let mut known = vec![vec![0.0; n + 1]; n];
    for i in 0..n {
        known[i][i] = 1.0 / (prior[i] * prior[i]);
        for r in hold {
            (i..n).for_each(|j| known[i][j] += r[i] * r[j]);
        }
    }
    let mut trust = w.to_vec();
    let mut s = percentile(&y.iter().map(|v| v.abs()).collect::<Vec<_>>(), 0.5) * 1.48 + 0.3;
    let (mut c, mut agree) = (vec![0.0; n], 0.0);
    for _ in 0..10 {
        let sums = par::map(rows.len().div_ceil(PART), |p| {
            let mut a = vec![0.0; n * (n + 1)];
            for k in p * PART..((p + 1) * PART).min(rows.len()) {
                let (r, q) = (&rows[k][..n], trust[k] / (s * s));
                if q > 0.0 {
                    for (i, a) in a.chunks_exact_mut(n + 1).enumerate() {
                        let k0 = q * r[i];
                        a[i..n].iter_mut().zip(&r[i..]).for_each(|(a, r)| *a += k0 * r);
                        a[n] += k0 * y[k];
                    }
                }
            }
            a
        });
        let mut a = known.clone();
        for s in sums {
            for (a, s) in a.iter_mut().zip(s.chunks_exact(n + 1)) {
                a.iter_mut().zip(s).for_each(|(a, s)| *a += s);
            }
        }
        for i in 0..n {
            for j in 0..i {
                a[i][j] = a[j][i];
            }
        }
        let old = std::mem::replace(&mut c, eliminate(a)?);
        let miss: Vec<f64> = rows.iter().zip(y).map(|(r, y)| (y - r.iter().zip(&c).fold(0.0, |s, (a, b)| s + a * b)).abs()).collect();
        s = 1.48 * percentile(&miss, 0.5) + 0.05;
        let (mut near, mut all) = (0.0, 0.0);
        for ((t, m), w) in trust.iter_mut().zip(&miss).zip(w) {
            let u = m / (4.5 * s);
            *t = if u < 1.0 { w * (1.0 - u * u) * (1.0 - u * u) } else { 0.0 };
            near += if *m < 1.5 { *w } else { 0.0 };
            all += w;
        }
        agree = near / all;
        if c.iter().zip(&old).all(|(a, b)| (a - b).abs() < 0.02) {
            break;
        }
    }
    Some((c, agree))
}

/// Solves equations whose matrix is symmetric and positive.
pub fn eliminate(mut a: Vec<Vec<f64>>) -> Option<Vec<f64>> {
    let n = a.len();
    for i in 0..n {
        if !(a[i][i] > 1e-12) {
            return None;
        }
        let (up, down) = a.split_at_mut(i + 1);
        let p = &up[i];
        for r in down {
            let k = r[i] / p[i];
            for j in i..=n {
                r[j] -= k * p[j];
            }
        }
    }
    let mut c = vec![0.0; n];
    for i in (0..n).rev() {
        c[i] = (a[i][n] - (i + 1..n).fold(0.0, |s, j| s + a[i][j] * c[j])) / a[i][i];
    }
    Some(c)
}

/// Length of a vector, computed the same way on every platform.
pub fn hypot(a: f64, b: f64) -> f64 {
    let (a, b) = (a.abs(), b.abs());
    let (p, q) = if a < b { (b, a) } else { (a, b) };
    if p == 0.0 {
        return 0.0;
    }
    let q = q / p;
    p * (1.0 + q * q).sqrt()
}

/// Turns the picture clockwise by 0, 90, 180 or 270 degrees.
pub fn rotate(m: Img, deg: i64) -> Img {
    if deg == 0 {
        return m;
    }
    let (w, h) = if deg == 180 { (m.w, m.h) } else { (m.h, m.w) };
    let mut o = Img::scratch(w, h);
    par::rows_mut(&mut o.pix, w * 3, |y0, out| {
        for (i, row) in out.chunks_exact_mut(w * 3).enumerate() {
            let y = y0 + i;
            for (x, d) in row.chunks_exact_mut(3).enumerate() {
                let (sx, sy) = match deg {
                    90 => (y, m.h - 1 - x),
                    180 => (m.w - 1 - x, m.h - 1 - y),
                    _ => (m.w - 1 - y, x),
                };
                d.copy_from_slice(m.at(sx, sy));
            }
        }
    });
    o
}
