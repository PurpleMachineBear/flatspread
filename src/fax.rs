//! CCITT Group 4: the compact lossless format for black and white pages.

const WHITE: &str = "00110101 000111 0111 1000 1011 1100 1110 1111 10011 10100 00111 01000 001000 000011 110100 110101 101010 101011 0100111 0001100 0001000 0010111 0000011 0000100 0101000 0101011 0010011 0100100 0011000 00000010 00000011 00011010 00011011 00010010 00010011 00010100 00010101 00010110 00010111 00101000 00101001 00101010 00101011 00101100 00101101 00000100 00000101 00001010 00001011 01010010 01010011 01010100 01010101 00100100 00100101 01011000 01011001 01011010 01011011 01001010 01001011 00110010 00110011 00110100 11011 10010 010111 0110111 00110110 00110111 01100100 01100101 01101000 01100111 011001100 011001101 011010010 011010011 011010100 011010101 011010110 011010111 011011000 011011001 011011010 011011011 010011000 010011001 010011010 011000 010011011";
const BLACK: &str = "0000110111 010 11 10 011 0011 0010 00011 000101 000100 0000100 0000101 0000111 00000100 00000111 000011000 0000010111 0000011000 0000001000 00001100111 00001101000 00001101100 00000110111 00000101000 00000010111 00000011000 000011001010 000011001011 000011001100 000011001101 000001101000 000001101001 000001101010 000001101011 000011010010 000011010011 000011010100 000011010101 000011010110 000011010111 000001101100 000001101101 000011011010 000011011011 000001010100 000001010101 000001010110 000001010111 000001100100 000001100101 000001010010 000001010011 000000100100 000000110111 000000111000 000000100111 000000101000 000001011000 000001011001 000000101011 000000101100 000001011010 000001100110 000001100111 0000001111 000011001000 000011001001 000001011011 000000110011 000000110100 000000110101 0000001101100 0000001101101 0000001001010 0000001001011 0000001001100 0000001001101 0000001110010 0000001110011 0000001110100 0000001110101 0000001110110 0000001110111 0000001010010 0000001010011 0000001010100 0000001010101 0000001011010 0000001011011 0000001100100 0000001100101";
const LONG: &str = "00000001000 00000001100 00000001101 000000010010 000000010011 000000010100 000000010101 000000010110 000000010111 000000011100 000000011101 000000011110 000000011111";

type Code = (u32, u32); // bits, length

struct Bits {
    out: Vec<u8>,
    acc: u64,
    n: u32,
}
impl Bits {
    fn put(&mut self, (v, n): Code) {
        self.acc = self.acc << n | v as u64;
        self.n += n;
        while self.n >= 8 {
            self.n -= 8;
            self.out.push((self.acc >> self.n) as u8);
        }
    }
}

struct Tables([Vec<Code>; 2]);
impl Tables {
    fn new() -> Self {
        let read = |t: &str| t.split(' ').chain(LONG.split(' ')).map(|c| (u32::from_str_radix(c, 2).unwrap(), c.len() as u32)).collect();
        Tables([read(WHITE), read(BLACK)])
    }
    fn run(&self, o: &mut Bits, black: bool, mut n: usize) {
        let t = &self.0[black as usize];
        while n >= 2560 + 64 {
            o.put(t[63 + 40]);
            n -= 2560;
        }
        if n >= 64 {
            o.put(t[63 + n / 64]);
            n %= 64;
        }
        o.put(t[n]);
    }
}

/// Finds the first pixel at or after x whose colour is not `white`.
fn change(row: &[u8], w: usize, x: usize, white: bool) -> usize {
    let flip = if white { 0xff } else { 0 };
    let mut i = x / 8;
    if x >= w {
        return w;
    }
    let mut b = (row[i] ^ flip) & (0xff >> (x % 8));
    while b == 0 {
        i += 1;
        if i == row.len() {
            return w;
        }
        b = row[i] ^ flip;
    }
    (i * 8 + b.leading_zeros() as usize).min(w)
}

/// Compresses packed rows, 1 = white.
pub fn encode(bits: &[u8], w: usize) -> Vec<u8> {
    let tables = Tables::new();
    let mut o = Bits { out: Vec::new(), acc: 0, n: 0 };
    let st = w.div_ceil(8);
    let blank = vec![0xffu8; st];
    let mut above = &blank[..];
    for row in bits.chunks_exact(st) {
        let (mut a0, mut white, mut first) = (0, true, true);
        while a0 < w {
            let a1 = change(row, w, a0, white);
            // b1: the first change above, right of a0, to the colour opposite ours.
            let mut b1 = a0;
            if !(first && (above[0] & 0x80 != 0) != white) {
                b1 = if (above[a0 / 8] << (a0 % 8) & 0x80 != 0) == white {
                    change(above, w, a0, white)
                } else {
                    change(above, w, change(above, w, a0, !white), white)
                };
            }
            let b2 = change(above, w, b1, !white);
            if b2 < a1 {
                o.put((1, 4)); // pass
                a0 = b2;
                first = false;
                continue;
            }
            let v = a1 as isize - b1 as isize;
            if v.abs() <= 3 {
                o.put([(2, 7), (2, 6), (2, 3), (1, 1), (3, 3), (3, 6), (3, 7)][(v + 3) as usize]);
                a0 = a1;
                white = !white;
            } else {
                let a2 = change(row, w, a1, !white);
                o.put((1, 3)); // horizontal
                tables.run(&mut o, !white, a1 - a0);
                tables.run(&mut o, white, a2 - a1);
                a0 = a2;
            }
            first = false;
        }
        above = row;
    }
    for _ in 0..2 {
        o.put((1, 12)); // end of block
    }
    o.put((0, 7));
    o.out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::tests::Rand;

    /// Undoes `encode`, following the standard's flow chart rather than the code above.
    fn decode(b: &[u8], w: usize, h: usize) -> Vec<u8> {
        let t = Tables::new();
        let at = std::cell::Cell::new(0);
        let peek = |n: u32| (0..n as usize).fold(0u32, |v, i| v << 1 | (b.get((at.get() + i) / 8).map_or(0, |c| c >> (7 - (at.get() + i) % 8) & 1)) as u32);
        let run = |black: usize| {
            let mut sum = 0;
            loop {
                let k = t.0[black].iter().position(|&(v, n)| peek(n) == v).expect("no code");
                at.set(at.get() + t.0[black][k].1 as usize);
                sum += if k < 64 { k } else { (k - 63) * 64 };
                if k < 64 {
                    return sum;
                }
            }
        };
        let (mut above, mut out) = (vec![true; w], Vec::new());
        for _ in 0..h {
            let (mut row, mut white) = (Vec::with_capacity(w), true);
            while row.len() < w {
                let a0 = row.len() as isize - row.is_empty() as isize; // starts before the line
                let px = |i: isize| if i < 0 { true } else { above[i as usize] };
                let b1 = (a0 + 1..w as isize).find(|&i| px(i) != white && px(i - 1) == white).map_or(w, |i| i as usize);
                let b2 = (b1..w).find(|&i| above[i] == white).unwrap_or(w);
                let modes = [(1, 1, 0), (3, 3, 1), (2, 3, -1), (3, 6, 2), (2, 6, -2), (3, 7, 3), (2, 7, -3)];
                if let Some(m) = modes.iter().find(|m| peek(m.1) == m.0) {
                    at.set(at.get() + m.1 as usize);
                    row.resize((b1 as isize + m.2) as usize, white);
                    white = !white;
                } else if peek(3) == 1 {
                    at.set(at.get() + 3);
                    for k in 0..2 {
                        let n = run((white == (k == 1)) as usize);
                        row.resize(row.len() + n, white == (k == 0));
                    }
                } else {
                    assert_eq!(peek(4), 1, "unknown mode");
                    at.set(at.get() + 4);
                    row.resize(b2, white);
                }
            }
            assert_eq!(row.len(), w);
            for c in row.chunks(8) {
                out.push(c.iter().enumerate().fold(0, |v, (i, &p)| v | (p as u8) << (7 - i)));
            }
            above = row;
        }
        assert_eq!(peek(24), 0x001001);
        out
    }

    pub fn picture(w: usize, h: usize, r: &mut Rand) -> Vec<u8> {
        let st = w.div_ceil(8);
        let mut b = vec![0u8; st * h];
        let (kind, mut row) = (r.below(4), vec![true; w]);
        for y in 0..h {
            for x in 0..w {
                row[x] = match kind {
                    0 => r.below(2) == 0,
                    1 => (x / (1 + y) + y) % 2 == 0,
                    2 => r.below(200) != 0,
                    _ => row[x] ^ (r.below(50) == 0),
                };
                b[y * st + x / 8] |= (row[x] as u8) << (7 - x % 8);
            }
        }
        b
    }

    #[test]
    fn round_trip() {
        let mut r = Rand(5);
        for w in (1..70).chain([2559, 2560, 2623, 2624, 5200, 7000]) {
            let h = 1 + r.below(30);
            let b = picture(w, h, &mut r);
            assert!(decode(&encode(&b, w), w, h) == b, "{w}x{h}");
        }
    }

    /// Writes samples for an unrelated decoder: G4_OUT.
    #[test]
    fn samples() {
        let Ok(d) = std::env::var("G4_OUT") else { return };
        let mut r = Rand(9);
        for (i, w) in (1..90).chain([700, 2560, 2623, 2624, 5200, 7000]).enumerate() {
            let h = 1 + r.below(200);
            let b = picture(w, h, &mut r);
            std::fs::write(format!("{d}/{i}_{w}_{h}.g4"), encode(&b, w)).unwrap();
            std::fs::write(format!("{d}/{i}_{w}_{h}.raw"), b).unwrap();
        }
    }
}
