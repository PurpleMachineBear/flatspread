//! What the next photo is for, and whether a turned page is captured by itself.

use super::book::Place;
use std::time::Instant;

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Aim {
    pub book: String,   // where captures go
    pub retake: String, // the capture that the next photo replaces, whoever triggers it
    pub before: String, // or the one that it is put before; without both it goes to the end
    pub auto: bool,     // a turned page is captured
    pub held: bool,     // the same is wanted, once the book lies open where it ended before
    pub paused: bool,   // somebody looks at pages, or shows something: nothing under the camera is a page
}

/// Where a photo that was asked for belongs, whatever is open by the time it arrives.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Pending {
    pub book: String,
    pub replace: String, // the capture it takes the place of, if any
    pub before: String,  // or that it goes before
    pub auto: bool,      // a page was turned
    pub asked: Instant,
}

impl Pending {
    pub fn place(&self) -> Place<'_> {
        match (self.replace.as_str(), self.before.as_str()) {
            ("", "") => Place::End,
            ("", id) => Place::Before(id),
            (id, _) => Place::Of(id),
        }
    }
}

impl Aim {
    fn waits(&self) -> bool {
        !self.retake.is_empty() || !self.before.is_empty()
    }
    /// Whether turned pages are captured right now.
    pub fn watches(&self) -> bool {
        self.auto && !self.paused
    }
    /// Captures go to this book from now on. What was meant for a page of another one is over.
    pub fn open(&mut self, book: &str) {
        if self.book != book {
            self.place("", "");
            self.book = book.into();
        }
    }
    /// The next photo takes the place of a page, or goes before one. Somebody has to open the book
    /// there, so turned pages count for nothing until it lies open at its end again. Without
    /// either, all is as it was.
    pub fn place(&mut self, retake: &str, before: &str) {
        (self.retake, self.before) = (retake.into(), if retake.is_empty() { before.into() } else { String::new() });
        let on = self.auto || self.held;
        (self.auto, self.held) = if self.waits() { (false, on) } else { (on, false) };
    }
    /// Somebody switches it on or off.
    pub fn switch(&mut self, on: bool) {
        let waits = self.waits();
        (self.auto, self.held) = (on && !waits, on && waits);
    }
    /// A photo is asked for. `again`: the capture whose place it takes, if that is not the one waited for
    pub fn ask(&self, again: &str, auto: bool) -> Pending {
        let retake = if again.is_empty() { &self.retake } else { again };
        let before = if retake.is_empty() { self.before.clone() } else { String::new() };
        Pending { book: self.book.clone(), replace: retake.into(), before, auto, asked: Instant::now() }
    }
    /// It arrives. What was waited for holds for one photo, but not for one that was asked for before.
    pub fn arrived(&mut self, p: &Pending) {
        if p.book == self.book && p.replace == self.retake && p.before == self.before {
            (self.retake, self.before) = Default::default();
        }
    }
    /// It is in this book now. At the `end` of it one goes on as before.
    pub fn entered(&mut self, book: &str, end: bool) {
        if end && book == self.book && !self.waits() {
            self.auto |= std::mem::take(&mut self.held);
        }
    }
}
