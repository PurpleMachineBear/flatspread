//! Owns the scanner connection, the live preview and automatic capture on page turns.

use super::book::Place;
use super::library::Library;
use super::turn::TurnDetector;
use super::{msg, Changes, Fail};
use crate::device::{Event, Source, MAX_LIGHT};
use crate::sys::lock;
use std::collections::VecDeque;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// How long a photo may take to arrive.
const PHOTO_WAIT: Duration = Duration::from_secs(15);
/// While one was asked for this lately and is not there yet, a further press of the shutter is
/// taken for the same one.
const PRESS: Duration = Duration::from_secs(4);
/// How often photos that found no room are tried again, and how many are kept in memory.
const AGAIN: Duration = Duration::from_secs(3);
const MOST_UNSAVED: usize = 16;
/// How long a photo waits for its laser image.
const LASER_WAIT: Duration = Duration::from_secs(3);

pub type Opener = Arc<dyn Fn() -> Result<Arc<dyn Source>, String> + Send + Sync>;

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Link {
    #[default]
    Off,
    Connecting,
    On,
}

#[derive(Default)]
pub struct State {
    src: Option<Arc<dyn Source>>,
    pub link: Link,
    pub info: String,
    pub error: String,
    frame: Option<Arc<Vec<u8>>>,
    seq: u64,
    pub auto: bool,
    pub light: i64,
    relit: bool, // the brightness has just been changed
    pub book: String,                  // where captures go
    pub pending: Option<Pending>, // the photo asked for
    landing: Option<String>, // the book for which one is being saved
    pub retake: String,               // the capture that the next photo replaces, whoever triggers it
    pub before: String,               // the capture that the next one is put before; empty: at the end
    calib: Option<Vec<u8>>,
    last: (String, String),     // book and shot of the newest photo, for its laser image
    pub unsaved: VecDeque<Unsaved>, // photos that found no room on the disk, the oldest first
    pub dropped: usize, // and those that found none in memory either, since the last one that was kept
    by_hand: Option<Arc<Vec<u8>>>, // the view when a photo was asked for by hand
    pub retry: Option<String>, // a blurred automatic capture to take again
    pub retries: u32,
    quitting: bool,
    turn: TurnDetector, // what was captured last, for the next connection
    pub count: u64, // of the photos since the start
    pub taken: VecDeque<Taken>, // the latest of them, for the windows, which look only now and then
}

/// What came of a photo
pub struct Taken {
    pub n: u64,
    pub book: String,
    pub shot: String,
    pub was: String,    // the capture whose place it took, if any
    pub before: String, // or that it was put before
    pub auto: bool,     // it was taken because a page was turned
    pub lost: bool,     // the page or the book it was meant for is gone
}
const REMEMBERED: usize = 1000;

/// Where the next photo belongs, whatever book is open by the time it arrives.
#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub book: String,
    pub replace: String, // the capture it takes the place of, if any
    pub before: String,  // or that it goes before
    pub auto: bool,      // a page was turned
    pub asked: Instant,
}

/// A photo that is in memory only.
#[derive(Clone)]
pub struct Unsaved {
    book: String,
    replace: String,
    before: String,
    auto: bool,
    photo: Arc<Vec<u8>>,
    laser: Option<Vec<u8>>,
    calib: Option<Vec<u8>>,
}

impl State {
    /// Whether a photo is on its way. The scanner hands it over together with its laser image,
    /// so once this ends the page may be turned. By then the photo is in its book.
    pub fn taking(&self) -> bool {
        self.landing.is_some() || self.pending.as_ref().is_some_and(|p| p.asked.elapsed() < PHOTO_WAIT)
    }
}
impl Pending {
    pub fn new(book: &str, replace: &str, before: &str, auto: bool) -> Pending {
        Pending { book: book.into(), replace: replace.into(), before: if replace.is_empty() { before.into() } else { String::new() }, auto, asked: Instant::now() }
    }
}

pub struct Scanner {
    pub state: Mutex<State>,
    wake: Condvar, // a new frame, or the end of the connection
    saving: Mutex<()>,
    starting: Mutex<()>, // a book for photos that have none
    lib: Arc<Library>,
    changes: Arc<Changes>,
    open: Opener,
}

impl Scanner {
    pub fn new(lib: Arc<Library>, open: Opener, changes: Arc<Changes>) -> Arc<Scanner> {
        Arc::new(Scanner { state: Mutex::default(), wake: Condvar::new(), saving: Mutex::default(), starting: Mutex::default(), lib, changes, open })
    }

    pub fn connect(self: &Arc<Self>) {
        {
            let mut s = lock(&self.state);
            if s.link != Link::Off || s.quitting {
                return;
            }
            s.link = Link::Connecting;
            s.error.clear();
        }
        self.changes.bump();
        let me = self.clone();
        std::thread::spawn(move || {
            let r = catch_unwind(AssertUnwindSafe(|| (me.open)())).unwrap_or_else(|_| Err("connecting failed".into()));
            let seen = match r {
                Err(e) => {
                    let mut s = lock(&me.state);
                    s.error = e;
                    std::mem::take(&mut s.turn)
                }
                Ok(src) => {
                    let (light, quit) = {
                        let mut s = lock(&me.state);
                        (s.src, s.link) = (Some(src.clone()), Link::On);
                        (s.light, s.quitting)
                    };
                    if quit {
                        src.close();
                    } else if light != 0 {
                        let _ = src.light(light);
                    }
                    me.changes.bump();
                    let mut turn = std::mem::take(&mut lock(&me.state).turn).anew();
                    while let Some(e) = src.events().next() {
                        // One bad event must not end the connection.
                        if catch_unwind(AssertUnwindSafe(|| me.handle(e, &*src, &mut turn))).is_err() {
                            lock(&me.state).landing = None;
                            me.fail("internal error while receiving from the scanner".into());
                        }
                    }
                    turn
                }
            };
            let mut s = lock(&me.state);
            (s.src, s.link, s.frame) = (None, Link::Off, None);
            s.turn = seen;
            drop(s);
            me.wake.notify_all();
            me.changes.bump();
        });
    }

    fn handle(self: &Arc<Self>, e: Event, src: &dyn Source, turn: &mut TurnDetector) {
        match e {
            Event::Preview(b) => {
                let b = Arc::new(b);
                let (auto, by_hand, relit) = {
                    let mut s = lock(&self.state);
                    s.frame = Some(b.clone());
                    s.seq += 1;
                    (s.auto, s.by_hand.take(), std::mem::take(&mut s.relit))
                };
                self.wake.notify_all();
                if let Some(view) = by_hand {
                    turn.taken(&view);
                }
                if relit {
                    turn.relit(Instant::now());
                }
                if !auto {
                    return;
                }
                let turned = turn.see(&b, Instant::now());
                let go = {
                    let mut s = lock(&self.state);
                    if turned {
                        (s.retry, s.retries) = (None, 0);
                    }
                    let again = s.retry.take_if(|_| turn.same_page());
                    s.retries += again.is_some() as u32;
                    let go = turned || again.is_some();
                    if go {
                        s.pending = Some(Pending::new(&s.book, &again.unwrap_or_default(), &s.before, true));
                    }
                    go
                };
                if go {
                    self.changes.bump();
                    let _ = src.shoot();
                }
            }
            Event::Photo(photo) => {
                let (new, wait) = {
                    let mut s = lock(&self.state);
                    // A photo that never came must not have this one put in its place.
                    let p = s.pending.take().filter(|p| p.asked.elapsed() < PHOTO_WAIT);
                    // Without one, a button at the scanner was pressed.
                    let p = p.unwrap_or_else(|| Pending::new(&s.book, &s.retake, &s.before, false));
                    // A retake holds for one photo, and so does a place in between: the next ones go
                    // to the end. But one asked for before that was is not meant by it.
                    if p.replace == s.retake {
                        s.retake.clear();
                    }
                    if p.before == s.before {
                        s.before.clear();
                    }
                    // With a calibration, this scanner sends a laser image after every photo.
                    let wait = if s.calib.is_some() { LASER_WAIT } else { Duration::ZERO };
                    (s.last, s.landing) = (Default::default(), Some(p.book.clone()));
                    (Unsaved { book: p.book, replace: p.replace, before: p.before, auto: p.auto, photo: Arc::new(photo), laser: None, calib: None }, wait)
                };
                // Those before it have to go first.
                let r = if lock(&self.state).unsaved.is_empty() { self.save(&new, wait) } else { Err(msg::UNSAVED.into()) };
                match r {
                    Ok(at) => {
                        let mut s = lock(&self.state);
                        (s.last, s.dropped) = (at, 0);
                    }
                    Err(e) => self.set_aside(new, e),
                }
                lock(&self.state).landing = None;
                self.changes.bump();
            }
            Event::Laser(b) => {
                let ((book, shot), calib) = {
                    let s = lock(&self.state);
                    (s.last.clone(), s.calib.clone())
                };
                if !shot.is_empty() {
                    if let Err(e) = self.lib.add_laser(&book, &shot, &b, calib.as_deref()) {
                        self.fail(e.msg);
                    }
                } else if let Some(u) = lock(&self.state).unsaved.back_mut().filter(|u| u.laser.is_none()) {
                    (u.laser, u.calib) = (Some(b), calib);
                }
            }
            Event::Status(b) => self.lib.log_device(&b),
            Event::Calib(b) => lock(&self.state).calib = Some(b),
            Event::Info(b) => {
                lock(&self.state).info = String::from_utf8_lossy(&b).into_owned();
                self.changes.bump();
            }
            Event::Error(b) => self.fail(String::from_utf8_lossy(&b).into_owned()),
        }
    }

    /// Enters a photo into its book and returns where it is. If the book is gone, a new one starts.
    fn save(&self, u: &Unsaved, wait: Duration) -> Result<(String, String), String> {
        let mut book = u.book.clone();
        if self.lib.snapshot(&book).is_err() {
            let was = std::mem::take(&mut lock(&self.state).book);
            if !was.is_empty() && was != book {
                lock(&self.state).book = was; // only the one asked for is gone
            }
            book = if u.book.is_empty() { self.some_book() } else { self.new_book() }.map_err(|e| e.msg)?;
        }
        let place = if !u.replace.is_empty() { Place::Of(&u.replace) } else if !u.before.is_empty() { Place::Before(&u.before) } else { Place::End };
        let new = self.lib.add(&book, &u.photo, place, true, wait).map_err(|e| e.msg)?;
        if let Err(e) = new.saved {
            lock(&self.state).auto = false;
            // It is on disk, and the next start would enter it. Until then nobody would see more.
            if e.code == 409 {
                self.fail(e.msg);
            }
        }
        let mut s = lock(&self.state);
        s.count += 1;
        let taken = Taken { n: s.count, lost: new.lost || book != u.book && !u.book.is_empty(), book: book.clone(), shot: new.id.clone(), was: new.was.unwrap_or_default(), before: u.before.clone(), auto: u.auto };
        s.taken.push_back(taken);
        if s.taken.len() > REMEMBERED {
            s.taken.pop_front();
        }
        Ok((book, new.id))
    }

    /// Keeps a photo in memory until there is room for it, and takes no more by itself.
    fn set_aside(self: &Arc<Self>, u: Unsaved, why: String) {
        let first = {
            let mut s = lock(&self.state);
            s.auto = false;
            s.error = why;
            if s.unsaved.len() < MOST_UNSAVED {
                s.unsaved.push_back(u);
                s.unsaved.len() == 1
            } else {
                s.dropped += 1; // `shoot` asks for no more, but there is a button at the scanner
                false
            }
        };
        self.changes.bump();
        if first {
            let me = self.clone();
            std::thread::spawn(move || while !me.save_again() {
                std::thread::sleep(AGAIN);
            });
        }
    }

    /// Tries the photos in memory once more. Returns whether all are saved or it is too late.
    fn save_again(&self) -> bool {
        let _one = lock(&self.saving);
        loop {
            // It waits in its place until it is saved, so that one that comes meanwhile goes behind it.
            let Some(next) = lock(&self.state).unsaved.front().cloned() else { return true };
            match self.save(&next, Duration::ZERO) {
                Ok((book, shot)) => {
                    let laser = {
                        let mut s = lock(&self.state);
                        s.error.clear();
                        let u = s.unsaved.pop_front();
                        // A laser image may still come for the last one.
                        if s.unsaved.is_empty() {
                            s.last = (book.clone(), shot.clone());
                        }
                        u.and_then(|u| Some((u.laser?, u.calib)))
                    };
                    if let Some((l, calib)) = laser {
                        let _ = self.lib.add_laser(&book, &shot, &l, calib.as_deref());
                    }
                }
                Err(why) => {
                    let mut s = lock(&self.state);
                    s.error = why;
                    return s.quitting;
                }
            }
            self.changes.bump();
        }
    }

    /// How many photos are in memory only, after another try.
    pub fn waiting(&self) -> usize {
        if lock(&self.state).unsaved.is_empty() {
            return 0;
        }
        self.save_again();
        lock(&self.state).unsaved.len()
    }

    /// Lets go of a book that was thrown away.
    pub fn forget(&self, book: &str) {
        let mut s = lock(&self.state);
        if s.book == book {
            (s.book, s.auto, s.retake, s.before) = (String::new(), false, String::new(), String::new());
            (s.retry, s.retries, s.pending) = (None, 0, None);
        }
    }

    /// Whether a photo for this book is on its way or not saved yet.
    pub fn awaits(&self, book: &str) -> bool {
        let s = lock(&self.state);
        s.taking() && (s.landing.as_deref() == Some(book) || s.pending.as_ref().is_some_and(|p| p.book == book)) || s.unsaved.iter().any(|u| u.book == book)
    }

    /// The book for a photo that is meant for none: the one that captures go to. Without one, a new
    /// one starts, and only one, however many photos ask at the same time.
    pub fn some_book(&self) -> Result<String, Fail> {
        let _one = lock(&self.starting);
        let now = lock(&self.state).book.clone();
        if self.lib.snapshot(&now).is_ok() {
            return Ok(now);
        }
        let mut s = lock(&self.state);
        if s.book == now {
            (s.book, s.before, s.retake) = Default::default(); // it is gone
        }
        drop(s);
        self.new_book()
    }

    fn new_book(&self) -> Result<String, Fail> {
        let id = self.lib.create("")?.id;
        let mut s = lock(&self.state);
        if s.book.is_empty() {
            s.book = id.clone();
        }
        Ok(id)
    }

    fn fail(&self, m: String) {
        lock(&self.state).error = m;
        self.changes.bump();
    }

    /// Sets the book that captures go to, whether page turns trigger them, and the capture that
    /// the next one replaces, if any.
    /// `before` names the one that the next capture is put before; empty: it goes to the end.
    pub fn target(&self, book: &str, auto: bool, retake: &str, before: &str) {
        let mut s = lock(&self.state);
        (s.retake, s.before) = (retake.into(), before.into());
        if s.book != book {
            (s.retry, s.retries) = (None, 0); // it belongs to the other book
        }
        (s.book, s.auto) = (book.into(), auto);
        drop(s);
        self.changes.bump();
    }

    /// Ends the connection. Photos already taken are still stored before it goes.
    pub fn disconnect(&self) {
        let src = lock(&self.state).src.clone();
        if let Some(s) = src {
            s.close();
        }
    }

    /// Disconnects for good and waits until the last photo is stored.
    pub fn quit(&self) {
        lock(&self.state).quitting = true;
        self.disconnect();
        let s = lock(&self.state);
        drop(self.wake.wait_timeout_while(s, Duration::from_secs(10), |s| s.src.is_some()));
        self.save_again();
    }

    pub fn shoot(&self, book: &str, replace: &str) -> Result<(), String> {
        let src = {
            let mut s = lock(&self.state);
            if s.src.is_some() && s.pending.as_ref().is_some_and(|p| p.asked.elapsed() < PRESS) {
                return Ok(());
            }
            if s.unsaved.len() >= MOST_UNSAVED {
                return Err(msg::NO_ROOM.into());
            }
            if s.book != book {
                s.before.clear();
                s.retake.clear();
            }
            s.book = book.into();
            let replace = if replace.is_empty() { s.retake.clone() } else { replace.into() };
            s.pending = Some(Pending::new(book, &replace, &s.before, false));
            s.error.clear();
            (s.retry, s.retries) = (None, 0);
            s.by_hand = s.frame.clone();
            s.src.clone()
        };
        self.changes.bump();
        src.ok_or(msg::NOT_CONNECTED)?.shoot()
    }

    /// Steps the brightness and remembers it for the next connection.
    pub fn light(&self, step: i64) {
        let (src, n) = {
            let mut s = lock(&self.state);
            let was = std::mem::replace(&mut s.light, step.clamp(-MAX_LIGHT, MAX_LIGHT));
            s.relit |= s.light != was;
            (s.src.clone(), s.light)
        };
        if let Some(src) = src {
            let _ = src.light(n);
        }
        self.changes.bump();
    }

    /// Hears about every finished capture. A blurred automatic one is taken again, as long as
    /// the same page is still lying there.
    pub fn processed(&self, book: &str, shot: &str, blurred: bool) {
        let mut s = lock(&self.state);
        if blurred && s.auto && s.retries < 2 && s.last == (book.into(), shot.into()) {
            s.retry = Some(shot.into());
        }
    }

    /// Waits for a preview frame other than number `seen`.
    pub fn frame(&self, seen: u64, most: Duration) -> Option<(Arc<Vec<u8>>, u64)> {
        let s = lock(&self.state);
        let s = self.wake.wait_timeout_while(s, most, |s| s.seq == seen).unwrap_or_else(|e| e.into_inner()).0;
        s.frame.clone().filter(|_| s.seq != seen).map(|f| (f, s.seq))
    }

    #[cfg(test)]
    pub fn set_last(&self, book: &str, shot: &str) {
        lock(&self.state).last = (book.into(), shot.into());
    }
}
