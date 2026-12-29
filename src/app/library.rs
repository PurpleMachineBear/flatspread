//! Books as plain folders.
//!
//! Photos are never changed, moved or deleted. What is made of a photo has a name that says of which
//! photo and with which look, so it is right as long as it is there. While the app runs it only
//! makes such files; at a start those go that no book names any more.

use super::book::*;
use super::reader::{self, Leaf, Reader};
use super::steps::{Step, Steps, Word};
use super::{msg, numbers, Changes, Fail};
use crate::core::{self, layout::NO_PAGE, pipeline::ColorMode, Options, Page, Shape};
use crate::json::{obj, Json};
use crate::lang::say;
use crate::sys::{self, delete, lock, rename, write_atomic, write_durable};
use crate::{buf, jpeg, par, pdf, text};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// The scanner's resolution on the desk at full width. Pages measured by laser know their own.
pub const NATIVE_DPI: f64 = NATIVE_W as f64 * 25.4 / core::layout::VIEW;
const NATIVE_W: usize = 7424;

const CALIBRATION: &str = "laser-calibration.bin";

/// Marks the folder of a book that was thrown away.
pub(super) const BIN: &str = ".trash";

/// The ending of what is noted beside a photo until its book is saved: where in it the photo goes.
const PLACE: &str = "place";

/// How long the memory of the last job is kept for the next one.
const IDLE: Duration = Duration::from_secs(3);

/// How long after what the disk refused it is tried again.
const AGAIN: Duration = Duration::from_secs(3);

type Res<T> = Result<T, Fail>;
type Stamp = Option<(SystemTime, u64)>;

pub struct Library {
    pub root: PathBuf,
    books: Mutex<HashMap<String, Open>>,
    saving: Mutex<()>, // held while a book.json is written; taken before `jobs`, and that before `books`
    broken: Mutex<Vec<String>>, // folders whose book.json cannot be read; never written to
    bin: Mutex<Vec<Open>>,      // books to go to the trash when the app ends
    exporting: Mutex<Option<Progress>>,
    printed: Mutex<HashMap<Leaf, Vec<i64>>>, // numbers seen on pages
    paper: Mutex<HashMap<(String, String), Vec<i64>>>, // the same by the photo and the half of it, whatever is made of that
    jobs: Mutex<Jobs>,
    wake: Condvar,
    changes: Arc<Changes>,
    done: Mutex<Option<Done>>,
    workers: Mutex<Vec<JoinHandle<()>>>,
    pub reader: Reader,
    _guard: File, // locked while the library is open
}

/// How far the export in work is.
#[derive(Clone)]
pub struct Progress {
    pub book: String,
    pub of: usize,
    pub read: usize,    // pages whose text is there
    pub written: usize, // pages in the file
    stop: Arc<AtomicBool>,
}

/// What an export is to hold and how.
#[derive(Default)]
pub struct Wanted {
    pub pages: Option<Vec<(String, usize)>>, // None: all that are not left out
    pub small: bool,                         // less resolution, for a file to send around
    pub pictures: bool,                      // a folder of JPEG files instead of a PDF
    pub name: String,                        // of the file; empty: that of the book
    pub dir: Option<PathBuf>,                // where to; None: into the library
}

/// A photo that is on disk by now.
pub struct Added {
    pub was: Option<String>, // the capture whose place it took
    pub lost: bool,          // it is at the end, because the capture that was to say where is not there
    pub id: String,
    pub step: u64, // see `Steps`
    pub saved: Res<()>, // whether book.json knows about it; else the next start enters it
}

/// Why a page could not be made: because of its photo, or the disk had no room for it.
enum Why {
    Photo(String),
    Disk(String),
}

/// Hears about every finished capture: book, shot, blurred.
type Done = Arc<dyn Fn(&str, &str, bool) + Send + Sync>;

struct Open {
    book: Book,
    steps: Steps,
    stamp: Stamp, // book.json as we last wrote or read it
    text: u64,    // a hash of what it held then
    made: u64,    // changes so far, and how many of them are on the disk
    saved: u64,
    writing: bool, // book.json is changing right now, and by us
    why: String,   // what keeps it from being saved, which is tried again
}

impl Open {
    fn new(book: Book, stamp: Stamp, text: u64) -> Self {
        Open { book, steps: Steps::default(), stamp, text, made: 0, saved: 0, writing: false, why: String::new() }
    }
}

/// What the list of books shows.
pub struct Entry {
    pub id: String,
    pub title: String,
    pub created: String,
    pub pages: usize,
    pub cover: Option<Leaf>,
}

/// What is to be done follows from the books: a photo that is in one, and whose pages are not made
/// as it is to look now. So nothing can be forgotten, done twice or be out of date.
#[derive(Default)]
struct Jobs {
    now: Vec<Job>,                      // in work
    soon: HashMap<Job, (Wish, Instant)>, // those that go before others, and not before when
    idle: Option<Instant>,              // when to give memory back
    again: Option<Instant>,             // when to save again what could not be saved
    stuck: HashMap<String, (Instant, String)>, // books whose pages found no room: when to try again, and why
    closed: bool,
}

/// A book, and a photo in it
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
struct Job {
    book: String,
    shot: String,
}

/// What goes first: the capture just taken, then what somebody changed, then all that is old.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Wish {
    New,
    Changed,
    Old,
    /// It may have brought the program down, which another one in work would be blamed for.
    Alone,
}

impl Jobs {
    /// Takes the next one of `all` that may be done now.
    fn next(&mut self, all: &[Job], t: Instant) -> Option<Job> {
        let wish = |j: &Job| self.soon.get(j).map_or(Wish::Old, |s| s.0);
        if self.now.iter().any(|j| wish(j) == Wish::Alone) {
            return None;
        }
        // Two at the same one would do the same.
        let free = |j: &&Job| self.due(j).is_none_or(|d| d <= t) && (wish(j) != Wish::Alone || self.now.is_empty()) && !self.now.contains(j);
        let j = all.iter().filter(free).min_by_key(|j| wish(j))?.clone();
        self.now.push(j.clone());
        Some(j)
    }

    /// When to look again, if nobody calls. What is due but not free waits for the one in work.
    fn look(&self, all: &[Job], now: Instant) -> Option<Instant> {
        all.iter().filter_map(|j| self.due(j)).chain(self.idle).chain(self.again).filter(|&t| t > now).min()
    }

    /// When it may be done, if not at once.
    fn due(&self, j: &Job) -> Option<Instant> {
        self.stuck.get(&j.book).map(|s| s.0).max(self.soon.get(j).map(|s| s.1))
    }
}

pub fn is_id(s: &str) -> bool {
    (4..=40).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_digit() || c.is_ascii_lowercase() || c == b'-')
}

/// A name that sorts by time, so that the files alone tell the order. Its last digit is random.
fn new_id() -> String {
    static LAST: Mutex<(String, u32)> = Mutex::new((String::new(), 0));
    let mut last = lock(&LAST);
    let now = sys::now();
    let (t, chance) = (now.compact(), u32::from_str_radix(&sys::random_hex(1), 16).unwrap_or(0));
    let mut n = now.micros() * 16 + chance % 16;
    if last.0 == t {
        n = n.max(last.1 + 1);
    }
    *last = (t.clone(), n);
    format!("{t}-{n:06x}")
}

fn stamp(p: &Path) -> Stamp {
    let m = fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn hash(b: &[u8]) -> u64 {
    use std::hash::Hasher;
    let mut h = std::hash::DefaultHasher::new();
    h.write(b);
    h.finish()
}

/// Puts a file in another place as well: complete, or not at all.
fn also(a: &Path, b: &Path) -> io::Result<()> {
    let mut t = b.as_os_str().to_owned();
    t.push(".tmp");
    let t = PathBuf::from(t);
    let _ = fs::remove_file(&t);
    sys::fill()?;
    if fs::hard_link(a, &t).is_err() {
        fs::copy(a, &t).and_then(|_| File::options().write(true).open(&t)?.sync_all()).inspect_err(|_| drop(fs::remove_file(&t)))?;
    }
    rename(&t, b).inspect_err(|_| drop(fs::remove_file(&t)))?;
    let _ = fs::remove_file(&t); // it stays if both were the same file already
    Ok(())
}

/// Holds the library for this program alone.
fn hold(root: &Path) -> Result<File, String> {
    let own = root.join(".lock");
    let open = |p: &Path| File::options().create(true).truncate(false).write(true).open(p).map_err(|e| format!("{}: {e}", p.display()));
    let f = open(&own)?;
    match f.try_lock() {
        Ok(()) => return Ok(f),
        Err(fs::TryLockError::WouldBlock) => return Err(msg::IN_USE.into()),
        Err(fs::TryLockError::Error(_)) => {}
    }
    // Some network folders know no locks. This keeps out at least others on this computer.
    let name = root.canonicalize().unwrap_or(root.into());
    let f = open(&std::env::temp_dir().join(format!("flatspread-{:016x}.lock", hash(name.as_os_str().as_encoded_bytes()))))?;
    match f.try_lock() {
        Err(fs::TryLockError::WouldBlock) => Err(msg::IN_USE.into()),
        _ => Ok(f),
    }
}

/// How fine a small file is, in pixels to an inch: print is still good to read.
const SMALL: f64 = 150.0;

/// How many eighths of its size a page has in a small file. If nobody knows how large the page is,
/// it is taken for a sheet of A4.
fn eighths(dpi: f64) -> usize {
    ((SMALL / dpi * 8.0 - 0.3).ceil() as usize).clamp(1, 8)
}

/// A page on its way into a PDF.
struct Sheet {
    w: usize,
    h: usize,
    dpi: f64,
    mode: ColorMode,
    image: Vec<u8>,
    pix: (usize, usize), // the size of the image, which may be smaller
    words: Option<Vec<text::Line>>,
}

/// What is known from the numbers printed on the pages
pub struct Numbers {
    pub printed: Vec<(String, i64)>, // the number of each page where it was found
    pub gaps: Vec<GapAt>,            // where they do not go on
    pub reading: usize,              // so many pages are still to be read
}

/// One of them, told of a page
pub struct GapAt {
    pub page: String,
    pub from: i64,
    pub to: i64,
    pub steps: Vec<String>, // what to note as fine, each with its photo; see `mark`
}

pub struct Export {
    pub path: PathBuf,
    pub bytes: u64,
    pub pages: usize,
    pub failed: usize, // captures left out because they could not be processed
    pub read: usize,   // pages whose text can be searched
}

impl Library {
    pub fn open(root: &Path, changes: Arc<Changes>, reading: Option<reader::Setup>) -> Result<Arc<Library>, String> {
        let l = Arc::new(Library::read(root, changes, reading)?);
        let (a, b) = (l.clone(), l.clone());
        // One photo does not keep many cores busy all the time.
        for a in std::iter::repeat_n(a, if par::threads() < 8 { 1 } else { 2 }) {
            lock(&l.workers).push(std::thread::spawn(move || a.work()));
        }
        for id in l.list() {
            if let Ok(book) = l.snapshot(&id.id) {
                l.reader.later(&l, leaves(&book));
            }
        }
        lock(&l.workers).push(std::thread::spawn(move || b.reader.work(&b, || b.changes.bump())));
        Ok(l)
    }

    /// `open` without anybody who makes pages yet.
    pub fn read(root: &Path, changes: Arc<Changes>, reading: Option<reader::Setup>) -> Result<Library, String> {
        let fail = |e: io::Error| format!("{}: {e}", root.display());
        fs::create_dir_all(root).map_err(fail)?;
        let guard = hold(root)?;
        let l = Library { root: root.into(), books: Mutex::default(), saving: Mutex::default(), broken: Mutex::default(), bin: Mutex::default(), exporting: Mutex::default(), printed: Mutex::default(), paper: Mutex::default(), jobs: Mutex::default(), wake: Condvar::new(), changes, done: Mutex::default(), workers: Mutex::default(), reader: Reader::new(reading), _guard: guard };
        for e in fs::read_dir(root).map_err(fail)?.flatten().filter(|e| e.path().is_dir()) {
            if let Some(id) = e.file_name().to_str().filter(|id| is_id(id)) {
                l.take_in(id);
            }
        }
        lock(&l.broken).sort();
        l.sweep(&root.join("exports"));
        Ok(l)
    }

    /// Reads one book from the disk. One that cannot be read is noted, and one that was thrown away
    /// last time, when the app ended before it could go, is not listed.
    ///
    /// Photos that it does not know had just come when the app ended, or could not be entered. They
    /// are entered now. `proofs.rs` has the app end at every step of whatever changes a book.
    fn take_in(&self, id: &str) {
        let d = self.dir(id);
        let file = d.join("book.json");
        let (at, text) = (stamp(&file), fs::read(&file));
        let book = match &text {
            Ok(b) => Book::read(b).filter(|b| b.id == id),
            // Without the file, the photos still make a book.
            Err(e) if e.kind() == io::ErrorKind::NotFound && self.photos(id).is_empty() => return,
            Err(e) if e.kind() == io::ErrorKind::NotFound => Some(self.salvaged(id, b"")),
            Err(_) => None,
        };
        let Some(book) = book else { return lock(&self.broken).push(id.into()) };
        for d in ["raw", "pages"].map(|n| d.join(n)) {
            let _ = fs::create_dir_all(&d);
            self.sweep(&d);
        }
        let mut o = Open::new(book, at, hash(&text.unwrap_or_default()));
        self.adopt_all(&mut o);
        self.clear(&o.book, &[]);
        if d.join(BIN).exists() {
            return lock(&self.bin).push(o);
        }
        self.resume(o);
        if self.save(id, u64::MAX).is_ok() {
            // The book itself knows by now where they go.
            for f in fs::read_dir(d.join("raw")).into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|e| e == PLACE)) {
                let _ = delete(&f.path());
            }
        }
    }

    /// Enters what lies there of a book that does not know it.
    fn adopt_all(&self, o: &mut Open) {
        for photo in self.photos(&o.book.id) {
            if o.book.page(&photo).is_none() {
                o.made += self.adopt(&mut o.book, photo) as u64;
            }
        }
    }

    /// The photos of a book, in the order in which they came. Earlier versions put those that were
    /// taken out into a folder of their own; what their books do not know of these stays there.
    fn photos(&self, book: &str) -> Vec<String> {
        let names = fs::read_dir(self.dir(book).join("raw")).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
        let mut v: Vec<String> = names.filter_map(|n| n.strip_suffix(".jpg").map(String::from)).filter(|n| is_id(n)).collect();
        v.sort();
        v
    }

    /// What a damaged or missing book.json still tells about a book. Its photos are entered later.
    fn salvaged(&self, id: &str, text: &[u8]) -> Book {
        let made = fs::metadata(self.dir(id)).and_then(|m| m.created().or(m.modified())).unwrap_or_else(|_| SystemTime::now());
        let t = sys::local(made);
        let day = |a: usize, b: usize| id.get(a..b).filter(|d| d.bytes().all(|c| c.is_ascii_digit()));
        let title = match (day(0, 4), day(4, 6), day(6, 8), day(9, 11), day(11, 13)) {
            (Some(y), Some(m), Some(d), Some(h), Some(n)) => format!("{y}-{m}-{d} {h}:{n}"),
            _ => t.minute(),
        };
        Book::salvage(text, id, t.rfc3339(), title)
    }

    /// Makes a book again whose book.json cannot be read: from what of it is good, and the photos.
    /// The damaged file is kept beside.
    pub fn rescue(&self, id: &str) -> Res<()> {
        if !lock(&self.broken).iter().any(|b| b == id) {
            return Err(Fail::not_found());
        }
        let d = self.dir(id);
        let file = d.join("book.json");
        let text = fs::read(&file).unwrap_or_default();
        let aside = (1..).map(|i| d.join(format!("book.damaged-{i}.json"))).find(|p| !p.exists()).unwrap();
        also(&file, &aside)?;
        write_durable(&file, self.salvaged(id, &text).write().write(true).as_bytes())?;
        lock(&self.broken).retain(|b| b != id);
        self.take_in(id);
        self.changes.bump();
        Ok(())
    }

    /// Removes what a sudden end left half written. Nobody else writes here.
    fn sweep(&self, dir: &Path) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().ends_with(".tmp") {
                let _ = if e.path().is_dir() { fs::remove_dir_all(e.path()) } else { fs::remove_file(e.path()) };
            }
        }
    }

    /// Deletes the pages that the book does not name, except those of photos that are `busy`. Only
    /// at a start, or where the disk is full: whoever goes back to an earlier look finds them.
    fn clear(&self, b: &Book, busy: &[String]) {
        for e in fs::read_dir(self.dir(&b.id).join("pages")).into_iter().flatten().flatten() {
            if needless(&e.file_name().to_string_lossy(), b, busy) {
                let _ = delete(&e.path());
            }
        }
    }

    /// Adds a photo that is on disk but was never entered, because the app ended, the disk was full
    /// or another program had changed the book.
    fn adopt(&self, book: &mut Book, id: String) -> bool {
        let file = self.photo_path(&book.id, &id, ".jpg");
        let head = File::open(&file).and_then(|f| { let mut b = Vec::new(); f.take(1 << 18).read_to_end(&mut b).map(|_| b) }).unwrap_or_default();
        let Ok((w, h)) = jpeg::size(&head) else { return false };
        let at = fs::metadata(&file).and_then(|m| m.modified()).unwrap_or_else(|_| SystemTime::now());
        let laser = self.photo_path(&book.id, &id, ".laser.jpg").exists();
        let shot = Shot::new(id.clone(), sys::local(at).rfc3339(), dpi_of(&head, w.max(h), laser), laser);
        let note = fs::read_to_string(file.with_extension(PLACE)).unwrap_or_default();
        match Place::read(&note) {
            Place::End => {
                // Names start with the time, so this is where it would have been.
                let i = book.shots.iter().rposition(|s| s.id < id).map_or(0, |i| i + 1);
                book.shots.insert(i, Arc::new(shot));
            }
            place => drop(book.enter(shot, place)),
        }
        true
    }

    /// Whether every page of a finished photo is there; a power cut can lose them.
    fn complete(&self, book: &str, shot: &str, name: i64, pages: usize, bits: bool) -> bool {
        let has = |i, ext| fs::metadata(self.page_path(book, shot, name, i, ext)).is_ok_and(|m| m.len() > 0);
        (0..pages).all(|i| [".jpg", ".thumb.jpg", ".map"].iter().all(|e| has(i, e)) && (!bits || has(i, ".bits")))
    }

    /// The pages with this name, if they have been made. What tells of them is written last.
    fn known(&self, book: &str, shot: &str, name: i64) -> Option<Made> {
        let m = Made::read(&fs::read(self.made_path(book, shot, name)).ok()?)?;
        self.complete(book, shot, name, m.pages.len(), m.mode == color_name(ColorMode::Bw)).then_some(m)
    }

    /// See `Shot::check`.
    fn check(&self, book: &str, s: &mut Arc<Shot>) {
        let lost = s.made >= 0 && !self.complete(book, &s.id, s.made, s.pages.len(), s.color() == ColorMode::Bw);
        let laser = s.laser || self.photo_path(book, &s.id, ".laser.jpg").exists();
        Shot::check(s, lost, laser);
    }

    /// See `Book::ask`.
    fn ask(&self, b: &mut Book, was: Option<&Book>) -> (Vec<String>, bool) {
        let id = b.id.clone();
        b.ask(was, |s| self.check(&id, s), |shot, name| self.known(&id, shot, name))
    }

    /// Lists a book, after a look at what is there of it.
    fn resume(&self, mut o: Open) {
        let id = o.book.id.clone();
        self.ask(&mut o.book, None);
        for (shot, times) in self.crashes(&id, "", 0) {
            let Some(i) = o.book.now(&shot).filter(|&i| o.book.shots[i].status == Status::Queued) else { continue };
            if times >= 2 {
                o.book.shot(i).failed(msg::CRASHED.into(), false);
            } else {
                self.hurry(&id, &shot, Wish::Alone, Duration::ZERO);
            }
        }
        lock(&self.books).insert(id, o);
        self.call();
    }

    /// Notes which captures are being worked on, so that one that brings the program down cannot
    /// do so at every start: `more` is 1 when work on one begins and -1 when it is over. Returns
    /// those noted before and how often each was started.
    fn crashes(&self, book: &str, shot: &str, more: i32) -> Vec<(String, u32)> {
        static ONE: Mutex<()> = Mutex::new(());
        let _one = lock(&ONE);
        let p = self.dir(book).join(".working");
        let old: Vec<(String, u32)> = fs::read_to_string(&p).unwrap_or_default().lines().filter_map(|l| {
            let (shot, n) = l.trim().split_once(' ')?;
            Some((shot.to_string(), n.parse().ok()?))
        }).collect();
        if more == 0 {
            return old;
        }
        let mut new = old.clone();
        new.retain(|c| c.0 != shot);
        if more > 0 {
            new.push((shot.into(), old.iter().find(|c| c.0 == shot).map_or(0, |c| c.1) + 1));
        }
        let _ = if new.is_empty() { fs::remove_file(&p) } else { fs::write(&p, new.iter().map(|(s, n)| format!("{s} {n}\n")).collect::<String>()) };
        old
    }

    /// Ends after the pages in work; the rest is made next time.
    pub fn close(&self) {
        lock(&self.jobs).closed = true;
        self.wake.notify_all();
        self.stop_export();
        self.reader.close();
        for t in std::mem::take(&mut *lock(&self.workers)) {
            let _ = t.join();
        }
        self.catch_up();
        let end = Instant::now() + Duration::from_secs(5);
        while lock(&self.exporting).is_some() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10)); // it takes its unfinished file away
        }
    }

    pub fn on_done(&self, f: Done) {
        *lock(&self.done) = Some(f);
    }

    /// Has a photo go before others, but not before `wait` is over.
    fn hurry(&self, book: &str, shot: &str, wish: Wish, wait: Duration) {
        lock(&self.jobs).soon.insert(Job { book: book.into(), shot: shot.into() }, (wish, Instant::now() + wait));
        self.wake.notify_all();
    }
    /// Has those who make pages look what there is to do. They hold `jobs` while they look, so none
    /// of them misses this.
    fn call(&self) {
        drop(lock(&self.jobs));
        self.wake.notify_all();
    }
    /// The photos whose pages are to be made, the latest book first.
    fn to_do(&self) -> Vec<Job> {
        let books = lock(&self.books);
        let mut all: Vec<_> = books.iter().flat_map(|(id, o)| o.book.there().filter(|s| s.status == Status::Queued).map(move |s| (id, s))).collect();
        all.sort_by(|a, b| b.0.cmp(a.0));
        all.into_iter().map(|(book, s)| Job { book: book.clone(), shot: s.id.clone() }).collect()
    }

    pub fn dir(&self, book: &str) -> PathBuf {
        self.root.join(book)
    }
    pub fn page_path(&self, book: &str, shot: &str, name: i64, page: usize, ext: &str) -> PathBuf {
        self.dir(book).join("pages").join(format!("{shot}_r{name}_{page}{ext}"))
    }
    fn made_path(&self, book: &str, shot: &str, name: i64) -> PathBuf {
        self.dir(book).join("pages").join(format!("{shot}_r{name}_.json"))
    }
    /// Where a photo is, or its laser image. Earlier versions put some elsewhere.
    pub fn photo_path(&self, book: &str, shot: &str, ext: &str) -> PathBuf {
        let [raw, removed] = ["raw", "removed"].map(|d| self.dir(book).join(d).join(format!("{shot}{ext}")));
        if !raw.exists() && removed.exists() { removed } else { raw }
    }

    /// Sees that the first `made` changes to a book are on the disk. One save takes along every
    /// change made until it starts, so of many threads that wait here only the next one writes.
    /// What the disk refuses stays as it is in the app, and is tried again. What another program
    /// has written is never overwritten.
    fn save(&self, id: &str, made: u64) -> Res<()> {
        let _one = lock(&self.saving);
        let (text, all) = match lock(&self.books).get_mut(id) {
            Some(o) if o.saved < made.min(o.made) => {
                self.same(o).inspect_err(|e| o.why.clone_from(&e.msg))?;
                o.writing = true;
                (o.book.write().write(true), o.made)
            }
            _ => return Ok(()),
        };
        let p = self.dir(id).join("book.json");
        let r = self.with_room(|| write_durable(&p, text.as_bytes())).map(|_| (stamp(&p), hash(text.as_bytes()))).map_err(Fail::from);
        if let Some(o) = lock(&self.books).get_mut(id) {
            o.writing = false;
            match &r {
                Ok(now) => {
                    (o.stamp, o.text) = *now;
                    o.saved = all;
                    o.why.clear();
                }
                Err(e) => o.why.clone_from(&e.msg),
            }
        }
        if r.is_err() {
            lock(&self.jobs).again = Some(Instant::now() + AGAIN);
            self.wake.notify_all();
        }
        r.map(|_| ())
    }

    /// Saves what could not be saved before.
    pub fn catch_up(&self) {
        let late: Vec<String> = lock(&self.books).iter().filter(|(_, o)| o.saved < o.made).map(|(id, _)| id.clone()).collect();
        late.iter().for_each(|id| drop(self.save(id, u64::MAX)));
        self.changes.bump();
    }

    /// What the disk refuses, if anything: a book cannot be saved, or there is no room for pages.
    /// Both are tried again until it works.
    pub fn trouble(&self) -> Option<String> {
        let unsaved = lock(&self.books).values().map(|o| &o.why).find(|w| !w.is_empty()).cloned();
        unsaved.or_else(|| lock(&self.jobs).stuck.values().next().map(|s| s.1.clone()))
    }

    #[cfg(test)]
    pub fn at_rest(&self) -> bool {
        lock(&self.jobs).now.is_empty() && self.to_do().is_empty()
    }

    /// Whether something would be lost if the app ended now.
    pub fn unsaved(&self) -> bool {
        lock(&self.books).values().any(|o| o.saved < o.made && !o.why.is_empty())
    }

    pub fn create(&self, title: &str) -> Res<Book> {
        let now = sys::now();
        let title = title.trim();
        let title = if title.is_empty() { now.minute() } else { title.to_string() };
        let book = Book::new(&new_id(), title, now.rfc3339(), Options::default());
        let (text, d) = (book.write().write(true), self.dir(&book.id));
        let file = d.join("book.json");
        let write = || {
            ["raw", "pages"].iter().try_for_each(|n| fs::create_dir_all(d.join(n)))?;
            write_durable(&file, text.as_bytes())
        };
        write().inspect_err(|_| drop(fs::remove_dir_all(&d)))?;
        lock(&self.books).insert(book.id.clone(), Open::new(book.clone(), stamp(&file), hash(text.as_bytes())));
        self.changes.bump();
        Ok(book)
    }

    pub fn snapshot(&self, id: &str) -> Res<Book> {
        lock(&self.books).get(id).map(|o| o.book.clone()).ok_or_else(Fail::not_found)
    }

    /// Every book, newest first.
    pub fn list(&self) -> Vec<Entry> {
        let entry = |b: &Book| Entry { id: b.id.clone(), title: b.title.clone(), created: b.created.clone(), pages: leaves(b).count(), cover: leaves(b).next() };
        let mut v: Vec<_> = lock(&self.books).values().map(|o| entry(&o.book)).collect();
        v.sort_by_key(|b| std::cmp::Reverse((sys::parse_time(&b.created), b.id.clone())));
        v
    }
    pub fn broken(&self) -> Vec<String> {
        lock(&self.broken).clone()
    }

    /// Whether nobody else has changed the book.json of a book.
    fn same(&self, o: &Open) -> Res<()> {
        let file = self.dir(&o.book.id).join("book.json");
        // A backup or a sync may touch the file without changing it.
        if !o.writing && o.stamp != stamp(&file) && !fs::read(&file).is_ok_and(|b| hash(&b) == o.text) {
            return Err(Fail { code: 409, msg: msg::CHANGED.into() });
        }
        Ok(())
    }

    /// Changes a copy of a book and puts it in place, asks for the pages that it takes, and tells
    /// listeners. Returns which change this was, for `save`.
    fn apply<T>(&self, id: &str, f: impl FnOnce(&mut Book, &mut Steps) -> Res<T>) -> Res<(T, u64)> {
        let mut books = lock(&self.books);
        let done = books.get_mut(id).ok_or_else(Fail::not_found).and_then(|o| {
            self.same(o).inspect_err(|e| o.why.clone_from(&e.msg))?;
            let mut new = o.book.clone();
            let r = f(&mut new, &mut o.steps)?;
            let (asked, found) = self.ask(&mut new, Some(&o.book));
            (o.book, o.made) = (new, o.made + 1);
            Ok((r, o.made, asked, found.then(|| o.book.clone())))
        });
        drop(books);
        self.changes.bump();
        let (r, made, asked, found) = done?;
        if !asked.is_empty() {
            let mut q = lock(&self.jobs);
            for shot in asked {
                q.soon.entry(Job { book: id.into(), shot }).or_insert((Wish::Changed, Instant::now()));
            }
        }
        self.wake.notify_all();
        if let Some(b) = found {
            self.reader.later(self, leaves(&b)); // whose text may not have been read
        }
        Ok((r, made))
    }

    /// `apply`, and returns when that is saved. If the disk refuses, the change holds all the same,
    /// and `trouble` says so until it is saved.
    fn edit<T>(&self, id: &str, f: impl FnOnce(&mut Book, &mut Steps) -> Res<T>) -> Res<T> {
        let (r, made) = self.apply(id, f)?;
        let _ = self.save(id, made);
        Ok(r)
    }

    /// See `Steps::decide`.
    fn decide(&self, id: &str, word: Word, f: impl FnOnce(&mut Book) -> Res<()>) -> Res<u64> {
        self.edit(id, |b, steps| steps.decide(b, word, f))
    }

    /// Takes back the last step, or the one `asked` for, or does the last one again that was taken
    /// back. Returns the step.
    pub fn turn(&self, id: &str, back: bool, asked: Option<u64>) -> Res<Json> {
        self.edit(id, |b, steps| {
            Ok(if back { steps.undo(b, asked) } else { steps.redo(b) }.ok_or_else(Fail::not_found)?.view())
        })
    }

    /// The steps of a book: what would be done again next, and all that can be taken back now
    pub fn steps(&self, id: &str) -> Json {
        lock(&self.books).get(id).map_or(Json::Null, |o| obj([("undo", Json::Arr(o.steps.open().map(Step::view).collect())), ("redo", Json::Arr(o.steps.again().map(Step::view).into_iter().collect()))]))
    }

    /// Stores a photo and has its pages made, allowing `wait` for its laser image to follow.
    pub fn add(&self, book: &str, jpg: &[u8], place: Place, scanned: bool, wait: Duration) -> Res<Added> {
        self.add_named("", book, jpg, place, scanned, wait, 0)
    }

    /// The same with the name of the file it comes from. It joins the step `with`, if that is the
    /// last one: photos that are brought in together go together.
    #[allow(clippy::too_many_arguments)]
    pub fn add_named(&self, name: &str, book: &str, jpg: &[u8], place: Place, scanned: bool, wait: Duration, with: u64) -> Res<Added> {
        let (w, h) = jpeg::size(jpg).map_err(Fail::bad)?;
        self.snapshot(book)?;
        let mut s = Shot::new(new_id(), sys::now().rfc3339(), dpi_of(jpg, w.max(h), scanned), false);
        s.name = name.chars().take(255).collect();
        let id = s.id.clone();
        let raw = self.photo_path(book, &id, ".jpg");
        let note = raw.with_extension(PLACE);
        if let Some(at) = place.write() {
            let _ = write_atomic(&note, at.as_bytes());
        }
        self.with_room(|| write_atomic(&raw, jpg)).inspect_err(|_| drop(delete(&note)))?;
        self.hurry(book, &id, Wish::New, wait);
        let entered = self.apply(book, |b, steps| {
            let (was, lost) = b.enter(s, place);
            let old = was.as_ref().map(|w| w.id.clone());
            Ok((old, lost, steps.came(&id, was, with)))
        });
        if let (Err(_), false) = (&entered, scanned) {
            // Whoever imports it still has it, and will do so again.
            let _ = (delete(&raw), delete(&note));
            return Err(entered.unwrap_err());
        }
        // Its pages are made meanwhile. The photo goes to the disk before the book that names it.
        let kept = sys::sync(&raw).map_err(Fail::from);
        let ((was, lost, step), saved) = match entered {
            Ok((r, made)) => (r, self.save(book, made)),
            Err(e) => ((None, false, 0), Err(e)),
        };
        if saved.is_ok() {
            let _ = delete(&note);
        }
        Ok(Added { was, lost, id, step, saved: saved.and(kept) })
    }

    /// Attaches the laser image that follows a photo, and the calibration for later use.
    pub fn add_laser(&self, book: &str, shot: &str, jpg: &[u8], calib: Option<&[u8]>) -> Res<()> {
        let file = self.photo_path(book, shot, ".laser.jpg");
        write_atomic(&file, jpg)?;
        if let Some(c) = calib {
            write_atomic(&self.dir(book).join(CALIBRATION), c)?;
        }
        self.hurry(book, shot, Wish::New, Duration::ZERO);
        // If it is not the one that is shown, or the book was thrown away, `check` finds the file.
        let has = |b: &mut Book, _: &mut Steps| {
            b.shots.iter().position(|s| s.id == shot).map(|i| b.shot(i).laser = true).ok_or_else(Fail::not_found)
        };
        self.edit(book, has).or_else(|e| if e.code == 404 { Ok(()) } else { Err(e) })?;
        Ok(sys::sync(&file)?)
    }

    /// Takes photos out of a book, or puts them back.
    pub fn remove(&self, book: &str, shots: &[String], word: Word) -> Res<u64> {
        self.with(book, shots, word, |b| b.take_out(shots, false))
    }
    pub fn restore(&self, book: &str, shots: &[String], word: Word) -> Res<u64> {
        self.with(book, shots, word, |b| b.put_back(shots))
    }
    /// Another window may have done it already. That is fine, as long as there are such pages.
    fn with(&self, book: &str, shots: &[String], word: Word, f: impl FnOnce(&mut Book) -> bool) -> Res<u64> {
        self.decide(book, word, |b| if f(b) || shots.iter().any(|s| b.page(s).is_some()) { Ok(()) } else { Err(Fail::not_found()) })
    }

    /// Takes a book off the list, or with `bare` only one that nobody would miss. Its folder goes to
    /// the trash when the app ends, so that until then `unbin` can bring it back whole.
    pub fn discard(&self, book: &str, bare: bool) -> Res<()> {
        let _ = self.save(book, u64::MAX); // a full disk is no reason to keep it
        let _one = lock(&self.saving);
        let mut books = lock(&self.books);
        let o = books.get(book).ok_or_else(Fail::not_found)?;
        if bare && !o.book.bare() {
            return Err(Fail::bad(msg::NOT_EMPTY));
        }
        sys::fill()?;
        fs::write(self.dir(book).join(BIN), b"")?;
        lock(&self.bin).extend(books.remove(book));
        drop(books);
        self.changes.bump();
        Ok(())
    }

    /// What is to go to the trash and holds any photo, the latest first.
    pub fn binned(&self) -> Vec<(String, String)> {
        lock(&self.bin).iter().rev().filter(|o| !o.book.shots.is_empty()).map(|o| (o.book.id.clone(), o.book.title.clone())).collect()
    }

    /// Brings back a book from `discard`.
    pub fn unbin(&self, book: &str) -> Res<()> {
        let mut o = {
            let mut bin = lock(&self.bin);
            let i = bin.iter().position(|o| o.book.id == book).ok_or_else(Fail::not_found)?;
            delete(&self.dir(book).join(BIN))?;
            bin.remove(i)
        };
        self.adopt_all(&mut o); // one may have come at the very moment when the book went
        self.resume(o);
        let _ = self.save(book, u64::MAX); // nobody tried while it was away
        self.reader.later(self, leaves(&self.snapshot(book)?));
        self.changes.bump();
        Ok(())
    }

    /// Moves what was thrown away to the trash with `put`. A book that cannot go there is listed
    /// again at the next start.
    pub fn empty_bin(&self, put: fn(&Path) -> Result<(), String>) {
        for o in std::mem::take(&mut *lock(&self.bin)) {
            let d = self.dir(&o.book.id);
            // One that never had a photo is nothing that anybody would look for in the trash.
            let bare = ["raw", "removed"].iter().all(|s| fs::read_dir(d.join(s)).map_or(true, |mut d| d.next().is_none()));
            if delete(&d.join(BIN)).is_ok() {
                if let Err(e) = if bare { fs::remove_dir_all(&d).map_err(|e| e.to_string()) } else { put(&d) } {
                    eprintln!("flatspread: {}: {e}", d.display());
                }
            }
        }
    }

    /// Puts the photos in the order of `ids`. Those it does not name are newer, and come last.
    pub fn arrange(&self, book: &str, ids: &[String], word: Word) -> Res<u64> {
        self.decide(book, word, |b| {
            b.arrange(ids);
            Ok(())
        })
    }

    /// Changes the whole book (shot == "") or one photo.
    #[cfg(test)]
    pub fn set_options(&self, book: &str, shot: &str, new: Option<Options>) -> Res<u64> {
        let new = if shot.is_empty() { Looks { all: new, own: vec![] } } else { Looks { all: None, own: vec![(shot.into(), new)] } };
        self.dress(book, new, Word::default())
    }

    /// Changes the settings of the book, or gives photos their own, or both, all at once.
    pub fn dress(&self, book: &str, new: Looks, word: Word) -> Res<u64> {
        self.decide(book, word, |b| if dress(b, new) { Ok(()) } else { Err(Fail::not_found()) })
    }

    /// Decides whether the pages at these places of photos are left out of exports, and notes what
    /// about photos is `fine`; see `accept`.
    pub fn mark(&self, book: &str, pages: &[(String, String)], out: bool, fine: &[(String, String)], word: Word) -> Res<u64> {
        self.decide(book, word, |b| {
            let mut any = false;
            for ((shot, what), seen) in pages.iter().map(|p| (p, false)).chain(fine.iter().map(|f| (f, true))) {
                let Some(i) = b.now(shot) else { continue };
                let s = b.shot(i);
                if seen {
                    // How another photo looks, which took its place meanwhile, nobody has seen.
                    if s.id == *shot || what.contains('>') {
                        accept(&mut s.fine, what);
                    }
                } else {
                    decide(&mut s.out, what, out);
                }
                s.marked();
                any = true;
            }
            if any { Ok(()) } else { Err(Fail::not_found()) }
        })
    }

    pub fn rename(&self, book: &str, title: &str, word: Word) -> Res<u64> {
        if title.trim().is_empty() {
            return Err(Fail::bad("title required"));
        }
        self.decide(book, word, |b| {
            b.title = title.trim().into();
            Ok(())
        })
    }

    fn work(&self) {
        let mut q = lock(&self.jobs);
        while !q.closed {
            if q.again.take_if(|t| *t <= Instant::now()).is_some() {
                drop(q);
                self.catch_up();
                q = lock(&self.jobs);
                continue;
            }
            // The same time below, or what gets due in between would wait for ever.
            let now = Instant::now();
            let all = self.to_do();
            if let Some(j) = q.next(&all, now) {
                drop(q);
                let done = self.run(&j);
                q = lock(&self.jobs);
                q.now.retain(|n| *n != j);
                if done {
                    q.idle = Some(Instant::now() + IDLE);
                }
                self.wake.notify_all(); // what had to wait for this one
                continue;
            }
            if q.now.is_empty() && q.idle.is_some_and(|t| t <= now) {
                q.idle = None;
                drop(q);
                buf::release();
                sys::trim_heap();
                q = lock(&self.jobs);
                continue;
            }
            q = match q.look(&all, now) {
                Some(t) => self.wake.wait_timeout(q, t - now).unwrap_or_else(|e| e.into_inner()).0,
                None => self.wake.wait(q).unwrap_or_else(|e| e.into_inner()),
            };
        }
    }

    /// Makes the pages of one photo. Returns false if there was nothing to do.
    fn run(&self, j: &Job) -> bool {
        let asked = lock(&self.books).get(&j.book).and_then(|o| {
            let s = o.book.there().find(|s| s.id == j.shot && s.status == Status::Queued)?;
            Some((s.rev, o.book.look(s).clone(), s.laser, s.under.clone()))
        });
        let Some((name, mut o, laser, under)) = asked else { return false }; // taken out meanwhile
        if let Err(why) = self.ready(j) {
            self.put_off(j, why);
            return false;
        }
        o.normalize();
        // It may have been made already, when it could not be entered.
        let r = if let Some(m) = self.known(&j.book, &j.shot, name) { Ok(m) } else {
            self.crashes(&j.book, &j.shot, 1);
            let r = catch_unwind(AssertUnwindSafe(|| self.process(j, name, &o, laser, &under))).unwrap_or_else(|e| {
                let why = e.downcast_ref::<String>().map(|s| s.as_str()).or(e.downcast_ref::<&str>().copied()).unwrap_or("unknown");
                Err(Why::Photo(format!("processing failed: {why}")))
            });
            self.crashes(&j.book, &j.shot, -1);
            r
        };
        let r = match r {
            Ok(m) => Ok(m),
            Err(Why::Photo(e)) => Err(e),
            Err(Why::Disk(e)) => {
                self.make_room();
                self.put_off(j, e);
                return true;
            }
        };
        let blurred = r.as_ref().is_ok_and(|m| m.pages.iter().any(|p| p.blurred || p.torn));
        let entered = self.edit(&j.book, |b, _| {
            // Something else may be asked for by now. Then these pages wait until somebody goes back to them.
            let Some(i) = b.shots.iter().position(|s| s.id == j.shot && s.waits(name)) else { return Ok(false) };
            match r {
                Ok(m) => b.shot(i).enter(name, m),
                Err(e) => {
                    let again = e != NO_PAGE;
                    b.shot(i).failed(e, again);
                }
            }
            Ok(true)
        });
        match entered {
            Ok(_) => {}
            Err(e) if e.code == 404 => return true, // the book was thrown away
            // Another program is at the book.
            Err(e) => {
                self.put_off(j, e.msg);
                return true;
            }
        }
        {
            let mut q = lock(&self.jobs);
            q.soon.remove(j);
            if q.stuck.remove(&j.book).is_some() {
                self.wake.notify_all();
            }
        }
        if let Ok(b) = self.snapshot(&j.book) {
            self.reader.later(self, leaves(&b).filter(|p| p.shot == j.shot));
        }
        self.changes.bump();
        let f = lock(&self.done).clone();
        if let Some(f) = f {
            f(&j.book, &j.shot, blurred);
        }
        true
    }

    /// Whether the pages of a photo can be entered into its book, and if there was no room for
    /// others before, whether there is now.
    fn ready(&self, j: &Job) -> Result<(), String> {
        lock(&self.books).get(&j.book).map_or(Ok(()), |o| self.same(o)).map_err(|e| e.msg)?;
        if lock(&self.jobs).stuck.contains_key(&j.book) {
            let p = self.dir(&j.book).join("pages").join("room");
            write_atomic(&p, &vec![1; 8 << 20]).and_then(|_| delete(&p)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Tries a photo again later, and until then no other one of that book.
    fn put_off(&self, j: &Job, why: String) {
        lock(&self.jobs).stuck.insert(j.book.clone(), (Instant::now() + AGAIN, why));
        self.changes.bump();
    }

    /// Deletes pages that were only kept for somebody who goes back to them, of all books.
    pub(super) fn make_room(&self) {
        let q = lock(&self.jobs); // nobody begins with another one meanwhile
        let books = lock(&self.books);
        if lock(&self.exporting).is_none() {
            let busy: Vec<_> = q.now.iter().map(|j| j.shot.clone()).collect();
            books.values().for_each(|o| self.clear(&o.book, &busy));
        }
    }

    /// Writes what cannot be made again. Where that fails, it is tried once more without the pages
    /// that can.
    fn with_room(&self, write: impl Fn() -> io::Result<()>) -> io::Result<()> {
        write().or_else(|_| {
            self.make_room();
            write()
        })
    }

    /// Works out the pages of one capture. Also says how many milliseconds that took.
    fn make(&self, j: &Job, o: &Options, laser: bool, under: &[String]) -> Result<(Vec<Page>, i64), String> {
        let get = |shot: &str, ext: &str| fs::read(self.photo_path(&j.book, shot, ext));
        let raw = get(&j.shot, ".jpg").map_err(|e| e.to_string())?;
        // Imported photos have no laser image, and the scanner may have sent none.
        let laser = if laser { get(&j.shot, ".laser.jpg").ok() } else { None };
        let calib = fs::read(self.dir(&j.book).join(CALIBRATION)).ok();
        let near = laser.as_ref().map_or(Vec::new(), |_| self.near(j));
        let older = |k: usize| under.iter().take(OLDER).nth(k).and_then(|s| Some((get(s, ".jpg").ok()?, get(s, ".laser.jpg").ok())));
        let mut o = o.clone();
        if laser.is_none() {
            o.rotate = (o.rotate + jpeg::turned(&raw)) % 360; // a photo from a telephone
        }
        let (mut pages, t) = core::process(&raw, laser.as_deref(), calib.as_deref(), &near, &older, &o).map_err(|e| if e == NO_PAGE && jpeg::cut(&raw) { "jpeg: cut off".into() } else { e })?;
        // Whatever shows the photo turns it as the camera says.
        let shown = jpeg::turned(&raw);
        pages.iter_mut().flat_map(|p| &mut p.map).for_each(|p| (p.x, p.y) = match shown {
            90 => (1.0 - p.y, p.x),
            180 => (1.0 - p.x, 1.0 - p.y),
            270 => (p.y, 1.0 - p.x),
            _ => (p.x, p.y),
        });
        Ok((pages, t.total.as_millis() as i64))
    }

    fn process(&self, j: &Job, name: i64, o: &Options, laser: bool, under: &[String]) -> Result<Made, Why> {
        let (pages, ms) = self.make(j, o, laser, under).map_err(Why::Photo)?;
        let dpi = pages.iter().find_map(|p| p.dpi);
        for r in par::map(pages.len(), |i| self.store(j, name, i, &pages[i])) {
            r?;
        }
        let info = |p: Page| PageInfo { side: p.side.code().into(), w: p.w as i64, h: p.h as i64, finger: p.finger, covered: p.covered, blurred: p.blurred, glare: p.glare, torn: p.torn, cut: p.cut, laser: p.laser, ..Default::default() };
        let m = Made { pages: pages.into_iter().map(info).collect(), way: o.rotate, ms, dpi, mode: color_name(o.color).into() };
        write_atomic(&self.made_path(&j.book, &j.shot, name), m.write().write(false).as_bytes()).map_err(|e| Why::Disk(e.to_string()))?;
        Ok(m)
    }

    /// The shapes of the pages around a capture, the nearest first.
    fn near(&self, j: &Job) -> Vec<Shape> {
        const REACH: usize = 10;
        let books = lock(&self.books);
        let Some((b, i)) = books.get(&j.book).and_then(|o| Some((&o.book, o.book.there().position(|s| s.id == j.shot)?))) else { return Vec::new() };
        let mut some: Vec<(usize, PathBuf)> = Vec::new();
        for (k, s) in b.there().enumerate().filter(|(k, s)| *k != i && k.abs_diff(i) <= REACH && s.engine == ENGINE && s.status == Status::Done) {
            some.extend((0..s.pages.len()).map(|p| (k.abs_diff(i), self.page_path(&j.book, &s.id, s.made, p, ".shape"))));
        }
        drop(books);
        some.sort_by_key(|s| s.0);
        some.iter().filter_map(|s| Shape::read(&fs::read(&s.1).ok()?, ENGINE as u32)).collect()
    }

    /// Writes one finished page and its thumbnail.
    fn store(&self, j: &Job, name: i64, i: usize, p: &Page) -> Result<(), Why> {
        let put = |ext: &str, b: &[u8]| write_atomic(&self.page_path(&j.book, &j.shot, name, i, ext), b).map_err(|e| Why::Disk(e.to_string()));
        put(".jpg", &p.jpeg)?;
        if let Some(b) = &p.bits {
            put(".bits", b)?;
        }
        if let Some(s) = &p.shape {
            put(".shape", &s.save(ENGINE as u32))?;
        }
        put(".map", &map_text(p))?;
        let (pix, w, h) = jpeg::decode(&p.jpeg, 4).map_err(Why::Photo)?;
        put(".thumb.jpg", &jpeg::encode(&pix, w, h, 3, 75).map_err(Why::Photo)?)
    }

    /// Whether the file of this photo ends too early or is damaged.
    pub fn torn(&self, book: &str, shot: &str) -> bool {
        self.snapshot(book).is_ok_and(|b| b.there().any(|s| s.id == shot && s.pages.iter().any(|p| p.torn)))
    }

    /// What the numbers printed on the pages of a book say, by the pages whose text was read by now.
    pub fn numbers(&self, b: &Book) -> Numbers {
        let queue = self.reader.queue(&b.id);
        let mut seen = lock(&self.printed);
        let mut paper = lock(&self.paper);
        if seen.len() > 1 << 14 {
            (seen.clear(), paper.clear()); // pages of long ago
        }
        let (mut names, mut pages, mut reading) = (Vec::new(), Vec::new(), 0);
        let half = |s: &Shot, p: &PageInfo| (s.id.clone(), lying(&p.side, s.way).to_string());
        for s in b.there() {
            if s.status != Status::Done && s.made < 0 {
                names.extend([(&s.id, 0), (&s.id, 1)]); // nobody knows yet how many there are
                pages.extend([(true, None), (true, None)]);
                continue;
            }
            for (page, p) in s.pages.iter().enumerate() {
                let leaf = Leaf { book: b.id.clone(), shot: s.id.clone(), rev: s.made, page };
                if !seen.contains_key(&leaf) {
                    if let Some(t) = fs::read(reader::file(self, &leaf)).ok().and_then(|b| text::read(&b)) {
                        let on_side = b.look(s).turn != 0;
                        let mut n = numbers::printed(&t, (p.w as f64, p.h as f64), on_side);
                        // On its side a number is hard to read. It is still the one that was there before.
                        if on_side {
                            n.extend(paper.get(&half(s, p)).into_iter().flatten());
                            n.sort_unstable();
                            n.dedup();
                        }
                        paper.insert(half(s, p), n.clone());
                        seen.insert(leaf.clone(), n);
                    }
                }
                names.push((&s.id, page));
                // Made again in other colours, it is still the same paper.
                let known = seen.get(&leaf).or_else(|| paper.get(&half(s, p))).cloned();
                let waits = queue.contains(&leaf); // besides pages that were made again since
                reading += waits as usize;
                pages.push((p.hidden, if known.is_none() && waits { None } else { Some(known.unwrap_or_default()) }));
            }
        }
        let (own, mut gaps) = numbers::follow(&pages);
        // Whichever page it was told of, it is noted with the photo that it leads to.
        let shots: HashMap<&str, &Arc<Shot>> = b.there().map(|s| (s.id.as_str(), s)).collect();
        gaps.retain(|g| !g.fine(|at, step| shots[names[at].0.as_str()].fine.iter().any(|f| f == step)));
        let name = |i: usize| format!("{}/{}", names[i].0, names[i].1);
        Numbers {
            printed: own.iter().enumerate().filter_map(|(i, n)| Some((name(i), (*n)?))).collect(),
            gaps: gaps.into_iter().map(|g| {
                let steps = g.steps.iter().map(|(at, step)| format!("{}/{step}", names[*at].0)).collect();
                GapAt { page: name(g.at), from: g.from, to: g.to, steps }
            }).collect(),
            reading,
        }
    }

    /// Ends the export in work, which leaves nothing behind.
    pub fn stop_export(&self) {
        if let Some(p) = &*lock(&self.exporting) {
            p.stop.store(true, SeqCst);
        }
        self.reader.look();
    }

    /// The export in work, if there is one.
    pub fn exporting(&self) -> Option<Progress> {
        lock(&self.exporting).clone()
    }

    /// Writes pages into a new file, or a folder of pictures. One at a time.
    pub fn export(&self, book: &str, want: &Wanted) -> Res<Export> {
        self.snapshot(book)?;
        // A folder that somebody chose is not made anew: its disk may only be away.
        let there = || if want.dir.as_ref().is_none_or(|d| d.is_dir()) { Ok(()) } else { Err(Fail::bad(msg::NO_FOLDER)) };
        there()?;
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut now = lock(&self.exporting);
            if now.is_some() {
                return Err(Fail::bad(msg::EXPORTING));
            }
            *now = Some(Progress { book: book.into(), of: 0, read: 0, written: 0, stop: stop.clone() });
        }
        struct Over<'a>(&'a Library);
        impl Drop for Over<'_> {
            fn drop(&mut self) {
                *lock(&self.0.exporting) = None;
                self.0.changes.bump();
            }
        }
        let _over = Over(self);
        let b = self.snapshot(book)?; // no page of it goes from now on
        let pick = want.pages.as_deref();
        let (mut seen, mut spans, mut n) = (Vec::new(), Vec::new(), 0);
        for s in b.there() {
            let named = |i: usize| pick.is_none_or(|p| p.iter().any(|(id, k)| *id == s.id && *k == i));
            if s.status == Status::Queued && (pick.is_none() || (0..2).any(named)) {
                return Err(Fail::bad(msg::STILL_BUSY));
            }
            // A page left out stays so, whoever names it.
            for (i, _) in s.pages.iter().enumerate().filter(|(_, p)| s.status == Status::Done && !p.hidden) {
                n += 1; // the number the interface shows
                if named(i) {
                    seen.push((&**s, i));
                    match spans.last_mut() {
                        Some((_, b)) if *b + 1 == n => *b = n,
                        _ => spans.push((n, n)),
                    }
                }
            }
        }
        if seen.is_empty() {
            return Err(Fail::bad(msg::NO_PAGES));
        }
        let go_on = || if stop.load(SeqCst) { Err(Fail::bad(msg::STOPPED)) } else { Ok(()) };
        let tell = |f: &dyn Fn(&mut Progress)| {
            lock(&self.exporting).as_mut().map(f);
            self.changes.bump();
        };
        tell(&|p| (p.of, p.read) = (seen.len(), if want.pictures { seen.len() } else { 0 }));
        if !want.pictures {
            let leaf = |&(s, page): &(&Shot, usize)| Leaf { book: b.id.clone(), shot: s.id.clone(), rev: s.made, page };
            self.reader.wait(self, &seen.iter().map(leaf).collect::<Vec<_>>(), &|| stop.load(SeqCst), &|left| tell(&|p| p.read = p.of - left));
            go_on()?;
            tell(&|p| p.read = p.of);
        }
        let failed = if pick.is_some() { 0 } else { b.there().filter(|s| s.status == Status::Error).count() };
        there()?;
        let dir = want.dir.clone().unwrap_or_else(|| self.root.join("exports"));
        if want.dir.is_none() {
            fs::create_dir_all(&dir)?;
        }
        let typed = file_name(&want.name).and_then(|n| bare(&n, want.pictures));
        let own = typed.is_some();
        let mut name = typed.or(file_name(&b.title).and_then(|n| bare(&n, want.pictures))).unwrap_or(b.id.clone());
        if pick.is_some() && !own {
            let part: Vec<String> = spans.iter().map(|(a, b)| if a == b { a.to_string() } else { format!("{a}-{b}") }).collect();
            let part = part.join(",");
            name += &if part.len() <= 24 { format!(" p{part}") } else { format!(" {}p", seen.len()) };
        }
        let title = name.clone();
        if want.small && !own {
            name += say([" (small)", "（小）", "（小）"]);
        }
        let wrote = |k: usize| tell(&|p| p.written += k);
        let (path, (bytes, read)) = put_new(&dir, &name, (!want.pictures).then_some(".pdf"), |tmp| {
            let done = if want.pictures { self.write_pictures(&b, &seen, want.small, tmp, &go_on, &wrote) } else { self.write_pdf(&b, &title, &seen, want.small, tmp, &go_on, &wrote) }?;
            go_on()?;
            Ok(done)
        })?;
        Ok(Export { bytes, path, pages: seen.len(), failed, read })
    }

    /// Returns the size and the number of pages that can be searched.
    fn write_pdf(&self, b: &Book, title: &str, seen: &[(&Shot, usize)], small: bool, to: &Path, go_on: &dyn Fn() -> Res<()>, wrote: &dyn Fn(usize)) -> Res<(u64, usize)> {
        // Pages of one book lie on sheets of one size, each at its outer edge.
        let dots = dots(b);
        let points = |&(s, i): &(&Shot, usize)| (s.pages[i].w as f64 * 72.0 / dots(s), s.pages[i].h as f64 * 72.0 / dots(s));
        let plain = par::map(seen.len(), |k| self.white_border(&b.id, seen[k].0, seen[k].1));
        let some: Vec<_> = seen.iter().zip(&plain).filter(|p| *p.1).map(|p| points(p.0)).collect();
        let mut sizes = pdf::alike(&some).into_iter();
        let sheets: Vec<Option<pdf::Sheet>> = (seen.iter().zip(&plain))
            .map(|((s, i), &plain)| {
                let left = match s.pages[*i].side.as_str() {
                    "L" if b.look(s).turn == 0 => 0.0,
                    "R" if b.look(s).turn == 0 => 1.0,
                    _ => 0.5,
                };
                if plain { sizes.next().map(|(w, h)| pdf::Sheet { w, h, left }) } else { None }
            })
            .collect();
        let mut w = pdf::Writer::new(BufWriter::with_capacity(1 << 20, File::create(to)?))?;
        let mut read = 0;
        for (part, on) in seen.chunks(16).zip(sheets.chunks(16)) {
            go_on()?;
            for (sheet, on) in par::map(part.len(), |k| self.sheet(&b.id, part[k].0, part[k].1, small, dots(part[k].0))).into_iter().zip(on) {
                let Sheet { w: width, h, dpi, mode, image, pix, words } = sheet?;
                read += words.is_some() as usize;
                let image = match mode {
                    ColorMode::Bw => pdf::Image::Bits(&image),
                    ColorMode::Gray => pdf::Image::Gray(&image),
                    _ => pdf::Image::Color(&image),
                };
                w.add((width, h), dpi, (image, pix), &words.unwrap_or_default(), *on)?;
            }
            wrote(part.len());
        }
        let f = w.finish(title)?.into_inner().map_err(|e| e.into_error())?;
        f.sync_all()?;
        Ok((f.metadata()?.len(), read))
    }

    /// One JPEG file for each page, in a folder.
    fn write_pictures(&self, b: &Book, seen: &[(&Shot, usize)], small: bool, to: &Path, go_on: &dyn Fn() -> Res<()>, wrote: &dyn Fn(usize)) -> Res<(u64, usize)> {
        let digits = seen.len().to_string().len().max(3);
        let dots = dots(b);
        let mut bytes = 0;
        for (i, part) in seen.chunks(16).enumerate() {
            go_on()?;
            let put = |k: usize| -> Res<u64> {
                let (s, page) = part[k];
                let (mut b, mut dpi) = (fs::read(self.page_path(&b.id, &s.id, s.made, page, ".jpg"))?, dots(s));
                if small {
                    let n = eighths(dpi);
                    let (pix, w, h) = jpeg::decode_eighths(&b, n).map_err(Fail::bad)?;
                    b = jpeg::encode(&pix, w, h, 3, 70).map_err(Fail::bad)?;
                    dpi *= n as f64 / 8.0;
                }
                jpeg::set_dpi(&mut b, dpi);
                fs::write(to.join(format!("{:0digits$}.jpg", i * 16 + k + 1)), &b)?;
                Ok(b.len() as u64)
            };
            for r in par::map(part.len(), put) {
                bytes += r?;
            }
            wrote(part.len());
        }
        Ok((bytes, 0))
    }

    /// Whether a page is white at its border, so that more white beside it does not show.
    fn white_border(&self, book: &str, s: &Shot, i: usize) -> bool {
        let Ok((pix, w, h)) = fs::read(self.page_path(book, &s.id, s.made, i, ".thumb.jpg")).map_err(|e| e.to_string()).and_then(|b| jpeg::decode(&b, 1)) else { return false };
        let rim = (0..w * h).filter(|p| (p % w).min(p / w).min(w - 1 - p % w).min(h - 1 - p / w) < 2);
        let (n, white) = rim.fold((0, 0), |(n, k), p| (n + 1, k + pix[p * 3..p * 3 + 3].iter().all(|&v| v > 240) as usize));
        white * 20 >= n * 19
    }

    /// Gets one page ready for the PDF.
    fn sheet(&self, book: &str, s: &Shot, i: usize, small: bool, dpi: f64) -> Res<Sheet> {
        let get = |ext| fs::read(self.page_path(book, &s.id, s.made, i, ext));
        let mode = s.color();
        let words = get(reader::EXT).ok().and_then(|b| text::read(&b));
        let (w, h) = (s.pages[i].w as usize, s.pages[i].h as usize);
        let mut pix = (w, h);
        let mut image = get(if mode == ColorMode::Bw { ".bits" } else { ".jpg" })?;
        if small && mode != ColorMode::Bw {
            let n = eighths(dpi);
            let (rgb, sw, sh) = jpeg::decode_eighths(&image, n).map_err(Fail::bad)?;
            image = if mode == ColorMode::Gray { jpeg::encode(&rgb.iter().step_by(3).copied().collect::<Vec<_>>(), sw, sh, 1, 70) } else { jpeg::encode(&rgb, sw, sh, 3, 70) }.map_err(Fail::bad)?;
            pix = (sw, sh);
        }
        Ok(Sheet { w, h, dpi, mode, image, pix, words })
    }

    /// Notes a raw button packet, so that keys nobody has documented can be identified.
    pub fn log_device(&self, b: &[u8]) {
        let Ok(mut f) = File::options().create(true).append(true).open(self.root.join("device.log")) else { return };
        if f.metadata().is_ok_and(|m| m.len() < 1 << 20) {
            let text = std::str::from_utf8(b).ok().filter(|t| !t.is_empty() && !t.contains(char::is_control)).map(str::to_string);
            let text = text.unwrap_or_else(|| {
                let (name, b) = b.strip_prefix(b"keys ").map_or(("", b), |b| ("keys ", b));
                b.iter().fold(name.to_string(), |s, b| s + &format!("{b:02x} "))
            });
            let _ = writeln!(f, "{} {}", sys::now().rfc3339(), text.trim_end());
        }
    }
}

/// Puts something new into a folder in which others have things as well: a file with that ending, or
/// a folder of files. `make` fills it. Nothing that is there is ever written over, also if it came
/// just now: a name is taken by making something new with it, which only one can do. If it fails,
/// nothing is left behind.
pub fn put_new<T>(dir: &Path, name: &str, file: Option<&str>, make: impl FnOnce(&Path) -> Res<T>) -> Res<(PathBuf, T)> {
    let take = |more: &str| -> io::Result<PathBuf> {
        let end = file.unwrap_or("");
        for i in 1.. {
            let p = dir.join(if i == 1 { format!("{name}{end}{more}") } else { format!("{name} ({i}){end}{more}") });
            sys::fill()?;
            match if file.is_some() { File::create_new(&p).map(drop) } else { fs::create_dir(&p) } {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                r => return r.map(|_| p),
            }
        }
        unreachable!()
    };
    let tmp = take(".tmp")?;
    let r = make(&tmp).and_then(|done| {
        let path = take("")?;
        // What takes its place there is empty and ours.
        if let Err(e) = sys::fill().and_then(|_| fs::rename(&tmp, &path)) {
            let _ = if file.is_some() { fs::remove_file(&path) } else { fs::remove_dir(&path) };
            return Err(e.into());
        }
        Ok((path, done))
    });
    if r.is_err() {
        let _ = if file.is_some() { fs::remove_file(&tmp) } else { fs::remove_dir_all(&tmp) };
    }
    r
}

/// The pages an export would hold.
fn leaves(b: &Book) -> impl Iterator<Item = Leaf> + '_ {
    let of = |s: &Shot, i| Leaf { book: b.id.clone(), shot: s.id.clone(), rev: s.made, page: i };
    b.there().filter(|s| s.status == Status::Done).flat_map(move |s| s.pages.iter().enumerate().filter(|(_, p)| !p.hidden).map(move |(i, _)| of(s, i)))
}

fn map_text(p: &Page) -> Vec<u8> {
    let v: Vec<String> = p.map.iter().flat_map(|p| [p.x, p.y]).map(|v| format!("{v:.4}")).collect();
    format!("[{}]", v.join(",")).into_bytes()
}

/// How many dots of the pages of a capture make an inch of paper. Where a photo does not say, its
/// pages are taken to be as high as the others of the book, whatever camera took them.
fn dots(b: &Book) -> impl Fn(&Shot) -> f64 {
    let options = b.options.clone();
    let high = move |s: &Shot| {
        s.pages.first().map_or(0.0, |p| (if s.over.as_ref().unwrap_or(&options).turn % 180 == 0 { p.h } else { p.w }) as f64)
    };
    let made = |said: bool| b.there().filter(move |s| s.status == Status::Done && (s.dpi > 0.0) == said && !s.pages.is_empty());
    let middle = |mut v: Vec<f64>| {
        v.sort_by(f64::total_cmp);
        v.get(v.len() / 2).copied()
    };
    let usual = middle(made(true).map(|s| high(s) / s.dpi).collect()).or_else(|| middle(made(false).map(|s| high(s) / 300.0).collect()));
    move |s| if s.dpi > 0.0 { s.dpi } else { usual.filter(|_| high(s) > 0.0).map_or(300.0, |u| high(s) / u) }
}

/// Decides the printed size, or 0 where nothing tells it. Only the scanner has a known scale.
fn dpi_of(jpg: &[u8], long: usize, scanned: bool) -> f64 {
    if scanned || long == NATIVE_W {
        return NATIVE_DPI * long as f64 / NATIVE_W as f64;
    }
    // JFIF header: marker, "JFIF", version, unit (1 = inch, 2 = cm), density
    if jpg.len() > 18 && &jpg[6..11] == b"JFIF\0" && jpg[13] != 0 {
        let d = u16::from_be_bytes([jpg[14], jpg[15]]) as f64 * if jpg[13] == 2 { 2.54 } else { 1.0 };
        if (150.0..=2400.0).contains(&d) {
            return d;
        }
    }
    0.0
}

/// A name without the end that is put to it anyway, which somebody may have typed as well
fn bare(name: &str, pictures: bool) -> Option<String> {
    let ends: &[&str] = if pictures { &[".jpg", ".jpeg"] } else { &[".pdf"] };
    let low = name.to_ascii_lowercase();
    let n = ends.iter().find(|e| low.ends_with(**e)).map_or(name, |e| name[..name.len() - e.len()].trim_end_matches(['.', ' ']));
    (!n.is_empty()).then(|| n.into())
}

/// Turns a title into a file name, if anything usable is left of it.
fn file_name(title: &str) -> Option<String> {
    let mut o = String::new();
    for c in title.chars() {
        if !(c < ' ' || r#"/\:*?"<>|"#.contains(c)) {
            o.push(c);
        } else if !o.ends_with('-') {
            o.push('-');
        }
    }
    let o: String = o.trim_start_matches(['.', ' ']).chars().take(70).collect();
    let o = o.trim_end_matches(['.', ' ']);
    (!o.is_empty()).then(|| o.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(book: &str, shot: &str) -> Job {
        Job { book: book.into(), shot: shot.into() }
    }

    /// The photo just taken goes first, none is worked on twice at once, and what may bring the
    /// program down is worked on alone.
    #[test]
    fn order_of_work() {
        let now = Instant::now();
        let mut all: Vec<Job> = ["old", "bad", "set", "new", "late"].iter().map(|s| job("b", s)).collect();
        let mut j = Jobs::default();
        for (shot, wish, wait) in [("bad", Wish::Alone, 0), ("set", Wish::Changed, 0), ("new", Wish::New, 0), ("late", Wish::New, 60)] {
            j.soon.insert(job("b", shot), (wish, now + Duration::from_secs(wait)));
        }
        let mut next = |done: &str| {
            j.now.retain(|n| n.shot != done);
            all.retain(|n| n.shot != done);
            j.next(&all, now).map(|n| n.shot)
        };
        assert_eq!(next("").as_deref(), Some("new"));
        assert_eq!(next("").as_deref(), Some("set"));
        assert_eq!(next("set").as_deref(), Some("old"), "`bad` has to wait for all others");
        assert_eq!(next("old"), None);
        assert_eq!(next("new").as_deref(), Some("bad"));
        all.push(job("b", "more"));
        assert!(j.next(&all, now).is_none(), "nothing else beside `bad`");
        (j.now.clear(), all.retain(|n| n.shot != "bad"));
        assert_eq!(j.next(&all, now).map(|n| n.shot).as_deref(), Some("more"));
        assert!(j.next(&all, now).is_none() && j.look(&all, now).is_some(), "`late` is not due");
    }

    /// Whatever there is to do: somebody does it, is at something else first, or knows when to look
    /// again. So nothing is left lying, also if it gets due at the very moment of the look.
    #[test]
    fn no_work_is_left_lying() {
        let now = Instant::now() + Duration::from_secs(9);
        let times = [now - Duration::from_secs(1), now, now + Duration::from_nanos(1), now + Duration::from_secs(1)];
        for all in 0..4usize.pow(4) {
            let time = |i: u32| times[all / 4usize.pow(i) % 4];
            for (kind, busy) in [Wish::New, Wish::Alone].into_iter().flat_map(|w| [None, Some("a"), Some("other")].map(|b| (w, b))) {
                let list = [job("a", "a"), job("b", "b")];
                let mut j = Jobs { soon: HashMap::from([(list[0].clone(), (kind, time(0))), (list[1].clone(), (Wish::Old, time(1)))]), ..Jobs::default() };
                j.now.extend(busy.map(|b| job(b, b)));
                j.stuck.extend([("a".into(), (time(2), String::new())), ("b".into(), (time(3), String::new()))]);
                assert!(j.next(&list, now).is_some() || !j.now.is_empty() || j.look(&list, now).is_some(), "{all} {busy:?}");
            }
        }
    }

    #[test]
    fn names() {
        assert_eq!(file_name("測試/書 ../x").as_deref(), Some("測試-書 ..-x"));
        assert_eq!(file_name(" .. "), None);
        for (name, pdf, pictures) in [("書.pdf", "書", "書.pdf"), ("a.b.PDF", "a.b", "a.b.PDF"), ("一.jpg", "一.jpg", "一"), ("x.JPEG", "x.JPEG", "x"), ("pdf", "pdf", "pdf"), ("書 .pdf", "書", "書 .pdf")] {
            assert_eq!((bare(name, false).as_deref(), bare(name, true).as_deref()), (Some(pdf), Some(pictures)));
        }
        assert_eq!((bare(".pdf", false), bare(".jpg", true)), (None, None));
        assert_eq!(file_name(&"長".repeat(200)).unwrap().len(), 210); // file systems allow 255 bytes
        assert!(is_id("20260102-115028-a1b2c3") && !is_id("../x") && !is_id("abc") && !is_id("ABCD"));
    }
}
