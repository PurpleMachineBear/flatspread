//! Talks to the scanner: live preview, captures and a few safe controls.

pub mod assembler;
pub mod bridge;
pub mod usb;

use crate::sys::lock;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// The largest brightness step either way; 0 is the scanner's usual level.
pub const MAX_LIGHT: i64 = 5;

pub enum Event {
    Preview(Vec<u8>), // JPEG preview frame
    Photo(Vec<u8>),   // full-resolution JPEG
    Laser(Vec<u8>),   // laser image belonging to the photo just sent
    Calib(Vec<u8>),   // laser calibration blob
    Info(Vec<u8>),    // text, e.g. firmware version
    Error(Vec<u8>),   // text
    Status(Vec<u8>),  // raw packet from the control interrupt endpoint, e.g. a button
    Level(Vec<u8>),   // exposure and gain, one byte each, when they change
}

impl Event {
    pub fn error(m: impl Into<String>) -> Event {
        Event::Error(m.into().into_bytes())
    }
    fn parts(&self) -> (u8, &[u8]) {
        match self {
            Event::Preview(b) => (b'P', b),
            Event::Photo(b) => (b'F', b),
            Event::Laser(b) => (b'L', b),
            Event::Calib(b) => (b'C', b),
            Event::Info(b) => (b'I', b),
            Event::Error(b) => (b'E', b),
            Event::Status(b) => (b'B', b),
            Event::Level(b) => (b'X', b),
        }
    }
    fn from(kind: u8, b: Vec<u8>) -> Option<Event> {
        Some(match kind {
            b'P' => Event::Preview(b),
            b'F' => Event::Photo(b),
            b'L' => Event::Laser(b),
            b'C' => Event::Calib(b),
            b'I' => Event::Info(b),
            b'E' => Event::Error(b),
            b'B' => Event::Status(b),
            b'X' => Event::Level(b),
            _ => return None,
        })
    }
}

/// A connected scanner (or a stand-in).
pub trait Source: Send + Sync {
    fn events(&self) -> &Queue; // closed when the source ends
    fn shoot(&self) -> Result<(), String>;
    fn light(&self, step: i64) -> Result<(), String>; // -MAX_LIGHT to MAX_LIGHT
    /// Asks the source to end. Captures already taken still arrive before the queue closes.
    fn close(&self);
}

/// Waiting events: the newest preview only, but every capture. Pushing never blocks, because
/// it happens inside USB callbacks.
#[derive(Default)]
pub struct Queue {
    state: Mutex<State>,
    wake: Condvar,
}

#[derive(Default)]
struct State {
    preview: Option<Vec<u8>>,
    rest: VecDeque<Event>,
    closed: bool,
}

const MOST: usize = 256; // several minutes of the fastest scanning

impl Queue {
    pub fn push(&self, e: Event) {
        let mut s = lock(&self.state);
        if s.closed {
            return;
        }
        match e {
            Event::Preview(b) => s.preview = Some(b),
            _ if s.rest.len() == MOST => s.rest.push_back(Event::error("captures arrive faster than they can be saved")),
            _ if s.rest.len() > MOST => return,
            e => s.rest.push_back(e),
        }
        self.wake.notify_one();
    }

    /// The next event, or None once the source has ended.
    pub fn next(&self) -> Option<Event> {
        let mut s = lock(&self.state);
        loop {
            if let Some(e) = s.rest.pop_front() {
                return Some(e);
            }
            if s.closed {
                return None;
            }
            if let Some(b) = s.preview.take() {
                return Some(Event::Preview(b));
            }
            s = self.wake.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }

    pub fn close(&self) {
        lock(&self.state).closed = true;
        self.wake.notify_all();
    }

    /// Waits until the source has ended.
    pub fn wait_closed(&self, most: Duration) -> bool {
        let end = Instant::now() + most;
        while !lock(&self.state).closed {
            if Instant::now() >= end {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Previews may be skipped, captures never, and what was taken still comes after the end.
    #[test]
    fn captures_wait_in_order_and_previews_do_not() {
        let kinds = |q: &Queue| std::iter::from_fn(|| q.next()).map(|e| (e.parts().0 as char, e.parts().1.first().copied().unwrap_or(0))).collect::<Vec<_>>();
        let q = Queue::default();
        for i in 0..9 {
            q.push(Event::Preview(vec![i]));
        }
        assert!(matches!(q.next(), Some(Event::Preview(b)) if b == [8]), "an old picture");
        for i in 0..100 {
            q.push(if i % 2 == 0 { Event::Photo(vec![i]) } else { Event::Laser(vec![i]) });
        }
        q.close();
        q.push(Event::Photo(vec![200]));
        assert_eq!(kinds(&q), (0..100).map(|i| (if i % 2 == 0 { 'F' } else { 'L' }, i)).collect::<Vec<_>>());
        // It says so once when it has to give up on some, instead of filling the memory.
        let q = Queue::default();
        (0..MOST + 50).for_each(|_| q.push(Event::Photo(vec![1])));
        q.close();
        let k = kinds(&q);
        assert!(k.len() == MOST + 1 && k[MOST].0 == 'E' && k[..MOST].iter().all(|k| k.0 == 'F'));
    }
}
