//! libjpeg-turbo: fast decode, scaled decode and encode, on all cores for large images.

#[path = "jpeg/index.rs"] // also when an example includes this file
mod index;

use crate::{buf::Buf, par};
use std::ffi::{c_char, c_int, c_uchar, c_ulong, c_void, CStr};
use std::ptr;
use std::sync::atomic::{AtomicBool, Ordering};

type Handle = *mut c_void;

#[cfg_attr(target_os = "macos", link(name = "turbojpeg", kind = "static"))]
#[cfg_attr(not(target_os = "macos"), link(name = "turbojpeg"))]
extern "C" {
    fn tjInitDecompress() -> Handle;
    fn tjInitCompress() -> Handle;
    fn tjDestroy(h: Handle) -> c_int;
    fn tjDecompressHeader3(h: Handle, b: *const c_uchar, n: c_ulong, w: *mut c_int, ht: *mut c_int, ss: *mut c_int, cs: *mut c_int) -> c_int;
    fn tjDecompress2(h: Handle, b: *const c_uchar, n: c_ulong, dst: *mut c_uchar, w: c_int, pitch: c_int, ht: c_int, pf: c_int, flags: c_int) -> c_int;
    fn tjCompress2(h: Handle, src: *const c_uchar, w: c_int, pitch: c_int, ht: c_int, pf: c_int, out: *mut *mut c_uchar, n: *mut c_ulong, ss: c_int, q: c_int, flags: c_int) -> c_int;
    fn tjFree(b: *mut c_uchar);
    fn tjGetErrorStr2(h: Handle) -> *const c_char;
    fn tjGetErrorCode(h: Handle) -> c_int;
}

const RGB: c_int = 0;
const GRAY: c_int = 6;
const FASTDCT: c_int = 2048;
/// How to turn pixels into waves and back. The fast way of libjpeg-turbo for Intel processors reckons
/// with 16 bits, which is too few for black on white in some patterns, as the dots of a printed
/// picture: such squares have black and white in the wrong places. `every_tone_of_dots…` shows it.
const DCT: c_int = if cfg!(target_arch = "x86_64") { 4096 } else { FASTDCT };
const WARNING: c_int = 0;
const MAX_PIXELS: usize = 200_000_000;

struct Turbo(Handle);
impl Turbo {
    fn new(f: unsafe extern "C" fn() -> Handle) -> Result<Self, String> {
        let h = unsafe { f() };
        if h.is_null() {
            return Err("jpeg: init failed".into());
        }
        Ok(Turbo(h))
    }
    fn error(&self) -> String {
        format!("jpeg: {}", unsafe { CStr::from_ptr(tjGetErrorStr2(self.0)) }.to_string_lossy())
    }
}
impl Drop for Turbo {
    fn drop(&mut self) {
        unsafe { tjDestroy(self.0) };
    }
}

/// Reads the dimensions from a JPEG header.
pub fn size(b: &[u8]) -> Result<(usize, usize), String> {
    if b.len() < 4 {
        return Err("jpeg: too short".into());
    }
    let t = Turbo::new(tjInitDecompress)?;
    let (mut w, mut h, mut ss, mut cs) = (0, 0, 0, 0);
    if unsafe { tjDecompressHeader3(t.0, b.as_ptr(), b.len() as c_ulong, &mut w, &mut h, &mut ss, &mut cs) } != 0 {
        return Err(t.error());
    }
    if w <= 0 || h <= 0 || w as usize * h as usize > MAX_PIXELS {
        return Err(format!("jpeg: unsupported size {w}x{h}"));
    }
    Ok((w as usize, h as usize))
}

/// Notes in a file made by `encode` how many pixels there are to an inch.
pub fn set_dpi(b: &mut [u8], dpi: f64) {
    if let Some(head) = b.get_mut(2..20).filter(|h| h.starts_with(b"\xff\xe0\0\x10JFIF\0")) {
        let d = (dpi.round() as u16).to_be_bytes();
        head[11..16].copy_from_slice(&[1, d[0], d[1], d[0], d[1]]);
    }
}

/// How far a camera says its photo has to be turned clockwise to stand upright.
pub fn turned(b: &[u8]) -> i64 {
    let tag = || -> Option<u16> {
        let mut at = 2;
        loop {
            let (mark, n) = (*b.get(at + 1)?, u16::from_be_bytes([*b.get(at + 2)?, *b.get(at + 3)?]) as usize);
            if b[at] != 0xff || mark == 0xda {
                return None;
            }
            let part = b.get(at + 4..at + 2 + n)?;
            at += 2 + n;
            let Some(tiff) = part.strip_prefix(b"Exif\0\0").filter(|_| mark == 0xe1) else { continue };
            let small = tiff.starts_with(b"II");
            let two = |i: usize| Some(tiff.get(i..i + 2)?).map(|v| if small { u16::from_le_bytes([v[0], v[1]]) } else { u16::from_be_bytes([v[0], v[1]]) });
            let four = |i: usize| Some(if small { two(i)? as usize | (two(i + 2)? as usize) << 16 } else { (two(i)? as usize) << 16 | two(i + 2)? as usize });
            let list = four(4)?;
            return (0..two(list)? as usize).map(|k| list + 2 + 12 * k).find(|&e| two(e) == Some(0x112)).and_then(|e| two(e + 8));
        }
    };
    match tag() {
        Some(3) => 180,
        Some(6) => 90,
        Some(8) => 270,
        _ => 0,
    }
}

/// Whether a photo ends too early or is damaged, although something of it can be shown.
pub fn cut(b: &[u8]) -> bool {
    let Ok((w, h)) = size(b) else { return true };
    let Ok(t) = Turbo::new(tjInitDecompress) else { return false };
    let (w, h) = (w.div_ceil(8), h.div_ceil(8));
    let mut pix = vec![0u8; w * h * 3];
    unsafe { tjDecompress2(t.0, b.as_ptr(), b.len() as c_ulong, pix.as_mut_ptr(), w as c_int, (w * 3) as c_int, h as c_int, RGB, DCT) != 0 }
}

/// Returns packed RGB at 1/denom scale (denom 1, 2, 4 or 8).
pub fn decode(b: &[u8], denom: usize) -> Result<(Buf<u8>, usize, usize), String> {
    let (w, h) = size(b)?;
    if denom == 1 && w * h > 4_000_000 {
        if let Some(p) = decode_parts(b, w, h).or_else(|| decode_bands(b, w, h)) {
            return Ok((p, w, h));
        }
    }
    decode_to(b, (w.div_ceil(denom), h.div_ceil(denom)))
}

/// A whole photo, and whether all of it was there: what is missing or damaged is gray or black.
pub fn decode_photo(b: &[u8]) -> Result<(Buf<u8>, usize, usize, bool), String> {
    let (w, h) = size(b)?;
    if w * h > 4_000_000 {
        // Whoever has found the way through all of its codes knows that they are there.
        if let Some(p) = decode_parts(b, w, h) {
            return Ok((p, w, h, true));
        }
    }
    decode(b, 1).map(|(p, w, h)| (p, w, h, !cut(b)))
}

/// The same at so many eighths of its size.
pub fn decode_eighths(b: &[u8], n: usize) -> Result<(Buf<u8>, usize, usize), String> {
    let (w, h) = size(b)?;
    if n == 8 { decode(b, 1) } else { decode_to(b, ((w * n).div_ceil(8), (h * n).div_ceil(8))) }
}

fn decode_to(b: &[u8], (w, h): (usize, usize)) -> Result<(Buf<u8>, usize, usize), String> {
    let t = Turbo::new(tjInitDecompress)?;
    let mut pix = Buf::<u8>::new(w * h * 3);
    pix.fill(0); // a damaged file must not show an earlier picture
    let r = unsafe { tjDecompress2(t.0, b.as_ptr(), b.len() as c_ulong, pix.as_mut_ptr(), w as c_int, (w * 3) as c_int, h as c_int, RGB, DCT) };
    if r != 0 && unsafe { tjGetErrorCode(t.0) } != WARNING {
        return Err(t.error());
    }
    Ok((pix, w, h))
}

/// Decodes a camera's photo on all cores: first they find the way through its codes, then each
/// decodes a part of it.
fn decode_parts(b: &[u8], w: usize, h: usize) -> Option<Buf<u8>> {
    if par::threads() < 2 || !cfg!(turbo3) {
        return None;
    }
    let x = index::index(b)?;
    let each = x.rows().div_ceil(par::threads()).max(4);
    let mut pix = Buf::<u8>::new(w * h * 3);
    let failed = AtomicBool::new(false);
    let mut parts: Vec<_> = pix.chunks_mut(each * x.high() * w * 3).collect();
    par::rows_mut(&mut parts, 1, |i, s| {
        for (i, dst) in (i..).zip(s) {
            let rows = dst.len() / (w * 3);
            let ok = x.band(b, h, i * each, ((i + 1) * each).min(x.rows())).is_some_and(|(j, top)| decode_band(&j, dst, w, top, rows));
            failed.fetch_or(!ok, Ordering::Relaxed);
        }
    });
    (!failed.into_inner()).then_some(pix)
}

/// Decodes a large image on several cores, or returns None if that is not possible.
fn decode_bands(b: &[u8], w: usize, h: usize) -> Option<Buf<u8>> {
    let n = par::threads().min(6);
    if n < 2 || !cfg!(turbo3) {
        return None;
    }
    // Later bands also have to read past everything before them, so they get fewer rows.
    let cut = |i: usize| {
        let f = i as f64 / n as f64;
        if i == n { h } else { (f * (1.25 - 0.25 * f) * h as f64) as usize & !15 }
    };
    let mut pix = Buf::<u8>::new(w * h * 3);
    let failed = AtomicBool::new(false);
    std::thread::scope(|s| {
        let mut rest = &mut pix[..];
        for i in 0..n {
            let (y0, y1) = (cut(i), cut(i + 1));
            let (part, more) = rest.split_at_mut((y1 - y0) * w * 3);
            rest = more;
            let failed = &failed;
            let mut work = move || {
                if !decode_band(b, part, w, y0, y1 - y0) {
                    failed.store(true, Ordering::Relaxed);
                }
            };
            if i == n - 1 {
                work();
            } else {
                s.spawn(work);
            }
        }
    });
    (!failed.into_inner()).then_some(pix)
}

/// Decodes rows [y, y+h). Entropy coding is sequential, but the rows before the band skip the
/// expensive transform and colour conversion, so bands can run side by side.
#[cfg(turbo3)]
fn decode_band(b: &[u8], dst: &mut [u8], w: usize, y: usize, h: usize) -> bool {
    #[repr(C)]
    struct Region {
        x: c_int,
        y: c_int,
        w: c_int,
        h: c_int,
    }
    extern "C" {
        fn tj3Set(h: Handle, p: c_int, v: c_int) -> c_int;
        fn tj3Get(h: Handle, p: c_int) -> c_int;
        fn tj3DecompressHeader(h: Handle, b: *const c_uchar, n: usize) -> c_int;
        fn tj3SetCroppingRegion(h: Handle, r: Region) -> c_int;
        fn tj3Decompress8(h: Handle, b: *const c_uchar, n: usize, dst: *mut c_uchar, pitch: c_int, pf: c_int) -> c_int;
    }
    const P_FASTDCT: c_int = 10;
    const P_PROGRESSIVE: c_int = 12;
    let Ok(t) = Turbo::new(tjInitDecompress) else { return false };
    assert_eq!(dst.len(), w * h * 3);
    let r = Region { x: 0, y: y as c_int, w: w as c_int, h: h as c_int };
    unsafe {
        tj3Set(t.0, P_FASTDCT, (DCT == FASTDCT) as c_int);
        tj3DecompressHeader(t.0, b.as_ptr(), b.len()) == 0
            && tj3Get(t.0, P_PROGRESSIVE) != 1
            && tj3SetCroppingRegion(t.0, r) == 0
            && tj3Decompress8(t.0, b.as_ptr(), b.len(), dst.as_mut_ptr(), (w * 3) as c_int, RGB) == 0
    }
}
#[cfg(not(turbo3))]
fn decode_band(_: &[u8], _: &mut [u8], _: usize, _: usize, _: usize) -> bool {
    false
}

/// A buffer owned by libjpeg-turbo.
struct Out(*mut c_uchar, usize);
unsafe impl Send for Out {}
impl std::ops::Deref for Out {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.0, self.1) }
    }
}
impl Drop for Out {
    fn drop(&mut self) {
        unsafe { tjFree(self.0) }
    }
}

/// Compresses packed RGB (channels 3) or gray (channels 1). Large images are cut into strips
/// that are compressed side by side and joined with restart markers.
pub fn encode(pix: &[u8], w: usize, h: usize, channels: usize, quality: i32) -> Result<Vec<u8>, String> {
    if w == 0 || h == 0 || pix.len() < w * h * channels {
        return Err("jpeg: bad buffer".into());
    }
    let plain = || one(pix, w, h, channels, quality).map(|o| o.to_vec());
    let mcu = if channels == 1 { 8 } else { 16 };
    let n = par::threads().min(h / 128);
    if n < 2 || w > 65535 || h > 65535 {
        return plain();
    }
    let rows = (h / n + mcu) / mcu; // MCU rows per strip
    let interval = rows * w.div_ceil(mcu);
    if interval > 65535 {
        return plain();
    }
    let part = par::map(h.div_ceil(rows * mcu), |i| {
        let y0 = i * rows * mcu;
        one(&pix[y0 * w * channels..], w, (rows * mcu).min(h - y0), channels, quality)
    });
    let part = part.into_iter().collect::<Result<Vec<_>, _>>()?;
    let mut out = Vec::with_capacity(16 + part.iter().map(|p| p.len()).sum::<usize>());
    for (i, p) in part.iter().enumerate() {
        let Some((sof, sos, data)) = segments(p) else { return plain() };
        if i == 0 {
            out.extend_from_slice(&p[..sos]);
            out[sof + 5..sof + 7].copy_from_slice(&(h as u16).to_be_bytes());
            out.extend_from_slice(&[0xff, 0xdd, 0, 4, (interval >> 8) as u8, interval as u8]);
            out.extend_from_slice(&p[sos..data]);
        } else {
            out.extend_from_slice(&[0xff, 0xd0 | ((i - 1) & 7) as u8]);
        }
        out.extend_from_slice(&p[data..p.len() - 2]);
    }
    out.extend_from_slice(&[0xff, 0xd9]);
    Ok(out)
}

/// Finds the frame header, the scan header and the start of the compressed data.
fn segments(p: &[u8]) -> Option<(usize, usize, usize)> {
    let (mut i, mut sof) = (2, 0);
    while i + 4 <= p.len() && p[i] == 0xff {
        let n = (p[i + 2] as usize) << 8 | p[i + 3] as usize;
        match p[i + 1] {
            0xc0 => sof = i,
            0xda => return (sof != 0 && i + 2 + n <= p.len() - 2).then_some((sof, i, i + 2 + n)),
            _ => {}
        }
        i += 2 + n;
    }
    None
}

fn one(pix: &[u8], w: usize, h: usize, channels: usize, quality: i32) -> Result<Out, String> {
    assert!(pix.len() >= w * h * channels);
    let t = Turbo::new(tjInitCompress)?;
    let (pf, ss) = if channels == 1 { (GRAY, 3) } else { (RGB, 2) }; // 4:2:0
    let (mut out, mut n) = (ptr::null_mut(), 0);
    let r = unsafe { tjCompress2(t.0, pix.as_ptr(), w as c_int, (w * channels) as c_int, h as c_int, pf, &mut out, &mut n, ss, quality, DCT) };
    let o = if out.is_null() { return Err(t.error()) } else { Out(out, n as usize) };
    if r != 0 {
        return Err(t.error());
    }
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: usize, h: usize, ch: usize) -> Vec<u8> {
        (0..w * h * ch)
            .map(|i| {
                let (x, y, c) = (i / ch % w, i / ch / w, i % ch);
                (128.0 + 90.0 * ((x * (c + 1)) as f64 / 37.0).sin() * (y as f64 / 23.0).cos() + (x * y % 17) as f64) as u8
            })
            .collect()
    }

    /// A photo that ends too early, or from whose middle something was lost, is never taken for a
    /// whole one, wherever that was. What counts as whole shows every pixel.
    #[test]
    fn a_damaged_photo_is_noticed() {
        for (w, h) in [(2592, 1944), (640, 480)] {
            let jpg = one(&picture(w, h, 3), w, h, 3, 86).unwrap();
            let all = decode_photo(&jpg).unwrap();
            assert!(all.3);
            let mut noticed = 0;
            for k in 1..60 {
                let (at, gone) = (jpg.len() * k / 60, 512 * (1 + k % 5));
                let hole = [&jpg[..at], &jpg[(at + gone).min(jpg.len() - 2)..]].concat();
                for b in [&jpg[..at], &hole] {
                    if let Ok(p) = decode_photo(b) {
                        assert!(!p.3 || p.0[..] == all.0[..], "{w}x{h}: cut at {at} of {}, and nobody noticed", jpg.len());
                        noticed += !p.3 as usize;
                    }
                }
            }
            assert!(noticed > 80, "{noticed}");
        }
    }

    /// Work shared between cores must not change a single pixel.
    #[test]
    fn parallel_coding_is_exact() {
        for (w, h, ch) in [(2853, 3773, 3), (2853, 3773, 1), (2000, 2049, 3), (3001, 1537, 3), (640, 300, 3), (40, 257, 1)] {
            let p = picture(w, h, ch);
            let one = one(&p, w, h, ch, 86).unwrap();
            let many = encode(&p, w, h, ch, 86).unwrap();
            assert_eq!(size(&many), Ok((w, h)));
            let (a, b) = (decode(&one, 1).unwrap(), decode(&many, 1).unwrap());
            assert!(a.1 == w && a.2 == h && a.0[..] == b.0[..], "joined strips differ at {w}x{h}x{ch}");
            if ch == 3 && cfg!(turbo3) {
                assert!(decode_parts(&one, w, h).unwrap()[..] == decode_bands(&one, w, h).unwrap()[..], "parts differ at {w}x{h}");
                assert!(index::index(&one[..one.len() / 2]).is_none() && index::index(&many).is_none());
            }
            assert_eq!(decode(&one, 8).unwrap().0.len(), w.div_ceil(8) * h.div_ceil(8) * 3);
        }
    }

    #[test]
    fn damaged_files_do_no_harm() {
        let j = encode(&picture(2600, 2400, 3), 2600, 2400, 3, 86).unwrap();
        for n in [0, 1, 100, j.len() / 3, j.len() - 40] {
            assert!(decode(&j[..n], 1).map_or(true, |d| d.0.len() == 2600 * 2400 * 3));
        }
        if !cfg!(turbo3) {
            return;
        }
        // Whatever a few wrong bytes make of a photo, all cores together see the same as one.
        let j = one(&picture(1200, 901, 3), 1200, 901, 3, 86).unwrap();
        let (mut seed, mut read) = (7u64, 0);
        let mut any = |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed as usize % n };
        for k in 0..400 {
            let mut b = j.to_vec();
            for _ in 0..1 + k % 3 {
                let at = if k % 2 == 0 { any(700) } else { any(b.len()) };
                b[at] = any(256) as u8;
            }
            if k % 7 == 0 {
                b.drain(any(j.len() / 2)..).take(1 + any(9)).count();
            }
            let Ok((w, h)) = size(&b) else { continue };
            if w * h > 4_000_000 {
                continue;
            }
            if let (Some(a), Some(b)) = (decode_parts(&b, w, h), decode_bands(&b, w, h)) {
                assert!(a[..] == b[..], "another picture");
                read += 1;
            }
        }
        assert!(read > 20, "{read}");
    }
}
