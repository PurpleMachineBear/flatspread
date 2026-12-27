//! Rebuilds JPEG frames from UVC payloads and separates stills from preview.

use super::Event;
use std::time::{Duration, Instant};

pub const MAX_FRAME: usize = 64 << 20;
pub const DAMAGED: &str = "part of the photo was lost on the way";

const FID: u8 = 0x01;
const EOF: u8 = 0x02;
const STI: u8 = 0x20;
const ERR: u8 = 0x40;

pub struct Assembler {
    buf: Vec<u8>,
    fid: u8,
    started: bool,
    still: bool,
    broken: bool,
    preview_w: usize,
    lost: bool,             // data is missing from this frame
    photo: Option<Photo>,   // waiting for its laser image
    late: bool,             // the last photo went on without one
}

struct Photo {
    jpg: Vec<u8>,
    at: Instant,
    lost: bool,
}

impl Assembler {
    pub fn new(preview_w: usize) -> Self {
        Assembler { buf: Vec::new(), fid: 0, started: false, still: false, broken: false, preview_w, lost: false, photo: None, late: false }
    }

    /// Consumes one UVC payload (header plus data).
    pub fn payload(&mut self, p: &[u8], now: Instant, emit: &mut dyn FnMut(Event)) {
        let [n, f, ..] = *p else { return };
        let n = n as usize;
        if n < 2 || n > p.len() {
            return;
        }
        if self.started && f & FID != self.fid {
            self.finish(now, emit); // the end marker was lost
        }
        if !self.started {
            (self.started, self.fid) = (true, f & FID);
        }
        self.still |= f & STI != 0;
        self.broken |= f & ERR != 0;
        if self.buf.len() + p.len() - n > MAX_FRAME {
            self.broken = true;
            self.buf.clear();
        }
        self.buf.extend_from_slice(&p[n..]);
        if f & EOF != 0 {
            self.finish(now, emit);
        }
    }

    /// Notes that part of the frame did not arrive.
    pub fn lose(&mut self) {
        self.lost |= self.started;
    }

    /// Whether a capture is coming in right now.
    pub fn receiving(&self) -> bool {
        self.started && self.still
    }

    fn finish(&mut self, now: Instant, emit: &mut dyn FnMut(Event)) {
        // The finished frame is handed on, so the next one starts in a buffer of like size.
        let room = (self.buf.len() + self.buf.len() / 8).min(1 << 20);
        let mut b = std::mem::replace(&mut self.buf, Vec::with_capacity(room));
        let (still, broken, lost) = (self.still, self.broken, self.lost);
        (self.still, self.broken, self.lost, self.started) = (false, false, false, false);
        if broken || !b.starts_with(&[0xff, 0xd8]) {
            return;
        }
        let Some(end) = b.windows(2).rposition(|w| w == [0xff, 0xd9]) else { return }; // truncated
        b.truncate(end + 2);
        let Some((w, _)) = jpeg_size(&b) else { return };
        if !still && w <= self.preview_w {
            self.flush(now, false, emit);
            return emit(Event::Preview(b));
        }
        // A capture is the photo followed by a laser image of the preview's size.
        if w <= self.preview_w {
            if self.photo.is_some() || self.late {
                self.flush(now, true, emit);
                emit(Event::Laser(b));
            }
            self.late = false;
            return;
        }
        self.flush(now, true, emit);
        (self.photo, self.late) = (Some(Photo { jpg: b, at: now, lost }), false);
    }

    /// Releases a photo whose laser image never came.
    pub fn flush(&mut self, now: Instant, force: bool, emit: &mut dyn FnMut(Event)) {
        if let Some(p) = self.photo.take_if(|p| force || now.duration_since(p.at) > Duration::from_secs(2)) {
            self.late = true;
            emit(Event::Photo(p.jpg));
            if p.lost {
                emit(Event::error(DAMAGED));
            }
        }
    }
}

/// Reads the dimensions from a JPEG header. The privileged helper uses this small reader
/// instead of a whole image library.
pub fn jpeg_size(b: &[u8]) -> Option<(usize, usize)> {
    let mut i = 2;
    loop {
        while *b.get(i)? == 0xff && *b.get(i + 1)? == 0xff {
            i += 1; // padding
        }
        let s = b.get(i..i + 4)?;
        let n = u16::from_be_bytes([s[2], s[3]]) as usize;
        match (s[0], s[1]) {
            (0xff, 0xc0..=0xc2) => {
                let d = b.get(i + 5..i + 9)?;
                let (h, w) = (u16::from_be_bytes([d[0], d[1]]) as usize, u16::from_be_bytes([d[2], d[3]]) as usize);
                return (w > 0 && h > 0).then_some((w, h));
            }
            (0xff, 0xda | 0xd9) => return None,
            (0xff, _) if n >= 2 => i += 2 + n,
            _ => return None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::jpeg;

    fn jpg(w: usize, h: usize, noise: u8) -> Vec<u8> {
        let p: Vec<u8> = (0..w * h * 3).map(|i| ((i * 7) as u8).wrapping_mul(noise)).collect();
        jpeg::encode(&p, w, h, 3, 80).unwrap()
    }

    struct Rig {
        a: Assembler,
        got: Vec<(u8, Vec<u8>)>,
        now: Instant,
    }
    impl Rig {
        fn new() -> Rig {
            Rig { a: Assembler::new(160), got: Vec::new(), now: Instant::now() }
        }
        fn send(&mut self, p: &[u8]) {
            let got = &mut self.got;
            self.a.payload(p, self.now, &mut |e| got.push((e.parts().0, e.parts().1.to_vec())));
        }
        fn feed(&mut self, b: &[u8], fid: u8, flags: u8, eof: bool) {
            let n = b.chunks(1000).len();
            for (i, c) in b.chunks(1000).enumerate() {
                let f = fid | flags | if eof && i == n - 1 { EOF } else { 0 };
                self.send(&[&[12, f, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0], c].concat());
            }
        }
        fn flush(&mut self, force: bool) {
            let got = &mut self.got;
            self.a.flush(self.now, force, &mut |e| got.push((e.parts().0, e.parts().1.to_vec())));
        }
    }

    #[test]
    fn separates_preview_photo_and_laser() {
        let mut r = Rig::new();
        let (prev, big, laser) = (jpg(160, 120, 0), jpg(640, 480, 1), jpg(160, 120, 1));
        r.feed(&prev, 0, 0, true);
        r.feed(&big, 1, STI, true);
        r.feed(&laser, 0, STI, true);
        r.feed(&prev, 1, 0, true);
        assert!(r.got == [(b'P', prev.clone()), (b'F', big), (b'L', laser), (b'P', prev)]);
    }

    #[test]
    fn survives_loss_and_errors() {
        let mut r = Rig::new();
        let p = jpg(160, 120, 0);
        r.feed(&p, 0, 0, false); // end marker lost; frame id flips next
        r.feed(&p, 1, 0, true); // good
        r.feed(&p, 0, ERR, true); // device reports an error
        r.feed(&p[..p.len() / 2], 1, 0, true); // truncated
        r.send(&[200, 0, 1]); // nonsense header
        r.send(&[]);
        r.feed(&p, 0, 0, true); // good
        assert_eq!(r.got.len(), 3);
    }

    #[test]
    fn a_photo_without_laser_is_released() {
        let mut r = Rig::new();
        r.feed(&jpg(640, 480, 1), 0, STI, true);
        r.flush(false);
        assert!(r.got.is_empty(), "released too early");
        r.now += Duration::from_secs(3);
        r.flush(false);
        assert_eq!(r.got[0].0, b'F');
        r.feed(&jpg(640, 480, 1), 1, STI, true);
        r.flush(true); // the scanner is going away
        assert_eq!(r.got.len(), 2);
    }

    #[test]
    fn a_late_laser_image_is_no_page() {
        let mut r = Rig::new();
        let laser = jpg(160, 120, 1);
        r.feed(&laser, 1, STI, true); // belongs to nothing
        r.feed(&jpg(640, 480, 1), 0, STI, true);
        r.now += Duration::from_secs(3);
        r.flush(false);
        r.feed(&laser, 1, STI, true);
        r.feed(&laser, 0, STI, true); // one is enough
        assert_eq!(r.got.iter().map(|g| g.0).collect::<Vec<_>>(), *b"FL");
    }

    #[test]
    fn a_damaged_photo_is_kept_and_reported() {
        let mut r = Rig::new();
        let b = jpg(640, 480, 1);
        r.feed(&b[..2000], 0, STI, false);
        assert!(r.a.receiving());
        r.a.lose();
        r.feed(&b[2000..], 0, STI, true);
        r.flush(true);
        r.feed(&b, 1, STI, true);
        r.flush(true);
        assert_eq!(r.got.iter().map(|g| g.0).collect::<Vec<_>>(), *b"FEF");
    }

    #[test]
    fn sizes_agree_with_the_library() {
        for (w, h) in [(16, 16), (1536, 1152), (333, 77)] {
            let b = jpg(w, h, 1);
            assert_eq!(jpeg_size(&b), Some((w, h)));
            for n in 0..200 {
                let _ = jpeg_size(&b[..n]); // must not panic
            }
        }
    }
}
