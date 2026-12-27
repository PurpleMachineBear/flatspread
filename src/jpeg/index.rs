//! A camera writes a photo as one long run of codes, each of which can only be read once the one
//! before it is known. This finds where every row of blocks starts, on all cores, so that all
//! cores can then decode their own part and nothing else.
//!
//! A reader that starts anywhere soon falls into step with the right codes. So each core starts
//! at a guess, and its findings count from the place where its neighbour arrives at one of them.

use crate::par;

const PEEK: usize = 12;
const EOB: u32 = 64;

/// The codes of one table: by the next 16 bits (length and symbol), and by the next PEEK bits
/// (how far to go for one symbol, and for as many as are certain).
struct Codes {
    all: Vec<u16>,
    fast: Vec<u32>,
    code: [(u16, u8); 256], // and back: the code of each symbol, and its length
}

impl Codes {
    fn new(counts: &[u8], symbols: &[u8]) -> Option<Self> {
        let (mut all, mut code) = (vec![0u16; 1 << 16], [(0u16, 0u8); 256]);
        let (mut next, mut s) = (0usize, symbols.iter());
        for len in 1..=16 {
            for _ in 0..counts[len - 1] {
                let &v = s.next()?;
                let to = next + (1 << (16 - len));
                all.get_mut(next..to)?.fill((len as u16) << 8 | v as u16);
                code[v as usize] = ((next >> (16 - len)) as u16, len as u8);
                next = to;
            }
        }
        let step = |v: u16| {
            let (run, size) = ((v >> 4 & 15) as u32, (v & 15) as u32);
            ((v >> 8) as u32 + size, if size > 0 || run == 15 { run + 1 } else { EOB })
        };
        let fast = (0..1usize << PEEK).map(|at| {
            let v = all[at << (16 - PEEK)];
            if v == 0 || v >> 8 > PEEK as u16 {
                return 0;
            }
            let (one, on) = step(v);
            let (mut bits, mut skip) = (one, on);
            while skip < EOB && bits < PEEK as u32 {
                let v = all[at << (16 - PEEK + bits as usize) & 0xFFFF];
                if v == 0 || (v >> 8) as u32 + bits > PEEK as u32 {
                    break;
                }
                let (more, on) = step(v);
                if on < EOB && skip + on >= EOB {
                    break;
                }
                (bits, skip) = (bits + more, if on == EOB { skip | EOB } else { skip + on });
            }
            one | on << 8 | bits << 16 | skip << 24
        });
        let fast = fast.collect();
        Some(Codes { all, fast, code })
    }
}

/// What the header says about the codes.
struct Plan {
    dc: Vec<Codes>,
    ac: Vec<Codes>,
    blocks: Vec<(usize, usize, usize)>, // of one unit: component, and which tables
    high: usize,                        // rows of pixels in a unit
    across: usize,
    down: usize,
    height_at: usize,
    data: usize,
}

fn plan(b: &[u8]) -> Option<Plan> {
    let (mut dc, mut ac): ([Option<Codes>; 4], [Option<Codes>; 4]) = Default::default();
    let (mut parts, mut size, mut height_at) = (Vec::new(), (0, 0), 0);
    let mut at = 2;
    loop {
        let &[0xFF, m, h, l] = b.get(at..at + 4)? else { return None };
        let end = at + 2 + ((h as usize) << 8 | l as usize);
        let s = b.get(at + 4..end)?;
        match m {
            0xC4 => {
                let mut s = s;
                while !s.is_empty() {
                    let n = s.get(1..17)?.iter().map(|&n| n as usize).sum::<usize>();
                    let c = Codes::new(&s[1..17], s.get(17..17 + n)?)?;
                    *(if s[0] >> 4 == 0 { &mut dc } else { &mut ac }).get_mut(s[0] as usize & 15)? = Some(c);
                    s = &s[17 + n..];
                }
            }
            0xC0 => {
                if s.len() != 15 || s[0] != 8 || s[5] != 3 {
                    return None;
                }
                height_at = at + 5;
                size = ((s[3] as usize) << 8 | s[4] as usize, (s[1] as usize) << 8 | s[2] as usize);
                parts = s[6..].chunks_exact(3).map(|p| (p[0], p[1] as usize >> 4, p[1] as usize & 15)).collect();
            }
            0xDD if s != [0, 0] => return None,
            0xDA => {
                if s.len() != 10 || s[0] != 3 || s[7..] != [0, 63, 0] || height_at == 0 {
                    return None;
                }
                let mut blocks = Vec::new();
                for (c, p) in parts.iter().enumerate() {
                    if s[1 + 2 * c] != p.0 || !(1..=2).contains(&p.1) || !(1..=2).contains(&p.2) {
                        return None;
                    }
                    let t = s[2 + 2 * c] as usize;
                    blocks.extend(vec![(c, t >> 4 & 3, t & 3); p.1 * p.2]);
                }
                if !blocks.iter().all(|b| dc[b.1].is_some() && ac[b.2].is_some()) {
                    return None;
                }
                let (wide, high) = (8 * parts.iter().map(|p| p.1).max()?, 8 * parts.iter().map(|p| p.2).max()?);
                let fill = |t: [Option<Codes>; 4]| t.into_iter().map(|c| c.or_else(|| Codes::new(&[0; 16], &[])).unwrap()).collect();
                return Some(Plan { dc: fill(dc), ac: fill(ac), blocks, high, across: size.0.div_ceil(wide), down: size.1.div_ceil(high), height_at, data: end });
            }
            0xC1..=0xCF => return None,
            _ => {}
        }
        at = end;
    }
}

/// The codes without the zero that follows each 255, up to the end marker.
fn codes(b: &[u8]) -> Option<Vec<u8>> {
    let mut o = Vec::with_capacity(b.len() + 16);
    let mut from = 0;
    loop {
        let at = from + find_ff(&b[from..])?;
        match b.get(at + 1)? {
            0 => o.extend_from_slice(&b[from..=at]),
            0xD9 => {
                o.extend_from_slice(&b[from..at]);
                break;
            }
            _ => return None,
        }
        from = at + 2;
    }
    o.extend([0; 16]);
    Some(o)
}

fn find_ff(b: &[u8]) -> Option<usize> {
    let words = b.chunks_exact(16);
    let n = words.clone().take_while(|w| w.iter().fold(0, |m, &v| v.max(m)) < 255).count() * 16;
    b[n..].iter().position(|&v| v == 255).map(|i| n + i)
}

/// Where a unit starts, in bits, and the brightness of the blocks before it.
#[derive(Clone, Copy, Default)]
struct Mark {
    at: u32,
    dc: [i16; 3],
}

/// Steps over one unit. None if there is no such code.
#[inline(always)]
fn step(p: &Plan, b: &[u8], m: Mark) -> Option<Mark> {
    let Mark { mut at, mut dc } = m;
    let see = |at: u32| Some(u64::from_be_bytes(b.get(at as usize / 8..)?.first_chunk::<8>().copied()?) << (at & 7));
    for &(c, d, a) in &p.blocks {
        let (d, a) = (&p.dc[d], &p.ac[a]);
        let mut x = see(at)?;
        let v = d.all[(x >> 48) as usize] as u32;
        let (len, size) = (v >> 8, v & 255);
        if v == 0 || size > 11 {
            return None;
        }
        if size > 0 {
            let v = (x << len >> (64 - size)) as i32;
            dc[c] = dc[c].wrapping_add((if v >> (size - 1) == 0 { v - (1 << size) + 1 } else { v }) as i16);
        }
        let mut used = len + size;
        let mut k = 1;
        while k < 64 {
            if used > 31 {
                at += used;
                x = see(at)?;
                used = 0;
            }
            let y = x << used;
            let f = a.fast[(y >> (64 - PEEK)) as usize];
            let (bits, on) = (f >> 16 & 255, f >> 24);
            if f != 0 && k + (on & 63) < 64 {
                (used, k) = (used + bits, k + on);
            } else if f != 0 {
                (used, k) = (used + (f & 255), k + (f >> 8 & 255));
            } else {
                let v = a.all[(y >> 48) as usize] as u32;
                if v == 0 {
                    return None;
                }
                let (run, size) = (v >> 4 & 15, v & 15);
                (used, k) = (used + (v >> 8) + size, if size > 0 || run == 15 { k + run + 1 } else { 64 });
            }
        }
        at += used;
    }
    Some(Mark { at, dc })
}

pub struct Index {
    plan: Plan,
    codes: Vec<u8>,
    rows: Vec<Mark>, // and the end
}

pub fn index(b: &[u8]) -> Option<Index> {
    let p = plan(b)?;
    let codes = codes(&b[p.data..])?;
    let bits = (codes.len() - 16) as u32 * 8;
    let last = bits.checked_sub(7)?; // no unit is as short as what may be left over at the end
    let n = (codes.len() / 50_000).clamp(1, par::threads()) as u32;
    let from = |i: u32| (bits as u64 * i as u64 / n as u64) as u32 & !7;
    let parts = par::map(n as usize, |i| {
        let (mut m, end) = (Mark { at: from(i as u32), dc: [0; 3] }, from(i as u32 + 1).min(last));
        let mut v = Vec::with_capacity(p.across * p.down / n as usize * 2);
        while m.at < end {
            v.push(m);
            match step(&p, &codes, m) {
                Some(to) => m = to,
                None if i == 0 => return (v, None),
                None => {
                    v.clear();
                    m.at += 1;
                }
            }
        }
        (v, Some(m))
    });
    // Put them together. `m` is where the truth has got to, `count` how many units lie before it.
    let (mut rows, mut count, mut m) = (Vec::with_capacity(p.down + 1), 0, Mark::default());
    for (v, end) in &parts {
        let mut k = v.partition_point(|x| x.at < m.at);
        while v.get(k).is_some_and(|x| x.at != m.at) {
            if count % p.across == 0 {
                rows.push(m);
            }
            (m, count) = (step(&p, &codes, m)?, count + 1);
            k += v[k..].partition_point(|x| x.at < m.at);
        }
        let Some(first) = v.get(k) else { continue };
        let add = |x: &Mark| Mark { at: x.at, dc: std::array::from_fn(|c| x.dc[c].wrapping_sub(first.dc[c]).wrapping_add(m.dc[c])) };
        let mut r = count.next_multiple_of(p.across) - count + k;
        while r < v.len() {
            rows.push(add(&v[r]));
            r += p.across;
        }
        count += v.len() - k;
        m = add(end.as_ref()?);
    }
    while m.at < last {
        if count % p.across == 0 {
            rows.push(m);
        }
        (m, count) = (step(&p, &codes, m)?, count + 1);
    }
    rows.push(m);
    (count == p.across * p.down && m.at <= bits).then_some(Index { plan: p, codes, rows })
}

impl Index {
    pub fn rows(&self) -> usize {
        self.plan.down
    }
    pub fn high(&self) -> usize {
        self.plan.high
    }

    /// A picture of its own with the rows of units [a, b), and how many rows of pixels to leave
    /// out at its top. What touches the band belongs to it as well, because colours are smoothed
    /// over the edge.
    pub fn band(&self, jpg: &[u8], h: usize, a: usize, b: usize) -> Option<(Vec<u8>, usize)> {
        let p = &self.plan;
        let (top, low) = (a.saturating_sub(1), (b + 1).min(p.down));
        let (from, to) = (self.rows[top], self.rows[low]);
        let mut data = if top > 0 { self.lead(from)? } else { Vec::new() };
        let mut at = from.at as usize / 8;
        if from.at % 8 > 0 {
            *data.last_mut()? |= self.codes[at] & 0xFF >> (from.at % 8);
            at += 1;
        }
        data.extend_from_slice(&self.codes[at..(to.at as usize).div_ceil(8)]);
        let lead = (top > 0) as usize;
        let mut o = Vec::with_capacity(p.data + data.len() + data.len() / 32 + 2);
        o.extend_from_slice(&jpg[..p.data]);
        let high = (lead * p.high + (low * p.high).min(h) - top * p.high) as u16;
        o[p.height_at..][..2].copy_from_slice(&high.to_be_bytes());
        let mut rest = &data[..];
        while let Some(n) = find_ff(rest) {
            o.extend_from_slice(&rest[..=n]);
            o.push(0);
            rest = &rest[n + 1..];
        }
        o.extend_from_slice(rest);
        o.extend([0xFF, 0xD9]);
        Some((o, (lead + a - top) * p.high))
    }

    /// A row of empty units that ends at the same bit of a byte as the row before `m`, and
    /// leaves the brightness where that row left it.
    fn lead(&self, m: Mark) -> Option<Vec<u8>> {
        let p = &self.plan;
        let mut left = m.dc.map(i32::from);
        let mut out: Vec<(u32, u32)> = Vec::with_capacity(p.across * p.blocks.len() * 3); // bits and how many
        let whole = |t: &Codes, s: usize| Some(t.code[s]).filter(|c| c.1 > 0).map(|c| (c.0 as u32, c.1 as u32));
        for _ in 0..p.across {
            for &(c, d, a) in &p.blocks {
                let mut size = 32 - left[c].unsigned_abs().leading_zeros();
                while size > 0 && whole(&p.dc[d], size as usize).is_none() {
                    size -= 1;
                }
                let most = (1i32 << size) - 1;
                let v = left[c].clamp(-most, most);
                // the size may have shrunk, and then v is the largest number of the smaller size
                left[c] -= v;
                out.push(whole(&p.dc[d], size as usize)?);
                out.push(((if v < 0 { v + most } else { v }) as u32, size));
                out.push(whole(&p.ac[a], 0)?);
            }
        }
        if left != [0; 3] {
            return None;
        }
        // One number more in some of the blocks moves the end to the right bit.
        let short = (m.at - out.iter().map(|o| o.1).sum::<u32>() % 8 + 8) % 8;
        if short > 0 {
            let a = &p.ac[p.blocks[0].2];
            let (s, n) = (0..255usize).filter(|s| s & 15 > 0 && a.code[*s].1 > 0).find_map(|s| (1..8).find(|n| n * (a.code[s].1 as u32 + (s as u32 & 15)) % 8 == short).map(|n| (s, n)))?;
            let (code, len) = whole(a, s)?;
            for unit in (0..n as usize).rev() {
                let at = unit * p.blocks.len() * 3 + 2;
                out.splice(at..at, [(code, len), (0, s as u32 & 15)]);
            }
        }
        let (mut o, mut acc, mut n) = (Vec::with_capacity(p.across * 8), 0u64, 0u32);
        for (v, len) in out {
            (acc, n) = (acc << len | v as u64, n + len);
            while n >= 8 {
                n -= 8;
                o.push((acc >> n) as u8);
            }
        }
        if n > 0 {
            o.push((acc << (8 - n)) as u8);
        }
        Some(o)
    }
}
