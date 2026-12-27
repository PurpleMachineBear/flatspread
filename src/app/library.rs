//! Books as plain folders. Originals are never modified, and removed ones are only moved.

use super::book::*;
use super::reader::{self, Leaf, Reader};
use super::{msg, numbers, Changes, Fail};
use crate::core::{self, layout::{Side, NO_PAGE}, pipeline::ColorMode, Options, Page, Shape};
use crate::lang::say;
use crate::sys::{self, lock, write_atomic, write_durable};
use crate::{buf, jpeg, par, pdf, text};
use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{self, BufWriter, Read, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

/// The scanner's resolution on the desk at full width. Pages measured by laser know their own.
const NATIVE_DPI: f64 = NATIVE_W as f64 * 25.4 / core::layout::VIEW;
const NATIVE_W: usize = 7424;

/// Rises when processing improves; older pages are rebuilt from their originals.
pub const ENGINE: i64 = 8;

/// How many earlier photos are asked for what a lamp hides.
const OLDER: usize = 3;

const CALIBRATION: &str = "laser-calibration.bin";

/// Marks the folder of a book that was thrown away.
const BIN: &str = ".trash";

/// How long the memory of the last job is kept for the next one.
const IDLE: Duration = Duration::from_secs(3);

type Res<T> = Result<T, Fail>;
type Stamp = Option<(SystemTime, u64)>;

pub struct Library {
    pub root: PathBuf,
    books: Mutex<HashMap<String, Open>>,
    saving: Mutex<()>, // held while a book.json is written, and taken before `books`
    moving: Mutex<()>, // held while captures go or come back together with their files, before all others
    broken: Mutex<Vec<String>>, // folders whose book.json cannot be read; never written to
    bin: Mutex<Vec<Open>>,      // books to go to the trash when the app ends
    exporting: Mutex<Option<Progress>>,
    mapping: Mutex<()>, // held while the map of an older page is made
    printed: Mutex<HashMap<Leaf, Vec<i64>>>, // numbers seen on pages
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
}

/// Where a new photo goes.
#[derive(Clone, Copy)]
pub enum Place<'a> {
    End,
    Of(&'a str),     // takes the place of this capture
    Before(&'a str),
}

/// A photo that is on disk by now.
pub struct Added {
    pub was: Option<String>, // the capture whose place it took
    pub lost: bool,          // it is at the end, because the capture that was to say where is not there
    pub id: String,
    pub saved: Res<()>, // whether book.json knows about it; else the next start enters it
}

/// Hears about every finished capture: book, shot, blurred.
type Done = Arc<dyn Fn(&str, &str, bool) + Send + Sync>;

struct Open {
    book: Book,
    stamp: Stamp,                // book.json as we last wrote or read it
    text: u64,                   // a hash of what it held then
    gone: HashMap<String, Gone>, // captures replaced in this session, for undo
    made: u64,                   // changes so far, and how many of them are on the disk
    saved: u64,
    writing: bool, // book.json is changing right now, and by us
}

impl Open {
    fn new(book: Book, stamp: Stamp, text: u64) -> Self {
        Open { book, stamp, text, gone: HashMap::new(), made: 0, saved: 0, writing: false }
    }
}

#[derive(Clone)]
struct Gone {
    at: usize,
    shot: Shot,
    by: String, // the capture that took its place
}

/// Whether the pages of this revision of a capture are neither those that the book shows nor the
/// latest. Later ones than the book knew of when it was looked at may be there by now.
pub fn unused(b: &Book, shot: &str, rev: i64) -> bool {
    b.find(shot).is_none_or(|i| rev < b.shots[i].rev && rev != b.shots[i].made)
}

/// What the user decided about the pages of a capture, by where they lie in it.
pub struct Marks {
    pub shot: String,
    pub out: Vec<String>,
    pub fine: Vec<String>,
}

/// What the list of books shows.
pub struct Entry {
    pub id: String,
    pub title: String,
    pub created: String,
    pub pages: usize,
    pub cover: Option<Leaf>,
}

#[derive(Default)]
struct Jobs {
    list: VecDeque<Job>,
    now: Vec<Job>,         // in work
    idle: Option<Instant>, // when to give memory back
    closed: bool,
}

#[derive(Clone, PartialEq)]
struct Job {
    book: String,
    shot: String,
    rev: i64,
    wish: Wish,
    from: Instant, // not before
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
    /// Takes out the next one that may be done now.
    fn next(&mut self) -> Option<Job> {
        if self.now.iter().any(|j| j.wish == Wish::Alone) {
            return None;
        }
        let t = Instant::now();
        // The same one twice would write the same files.
        let free = |j: &Job| j.from <= t && (j.wish != Wish::Alone || self.now.is_empty()) && !self.now.iter().any(|n| (&n.book, &n.shot) == (&j.book, &j.shot));
        let i = (0..self.list.len()).filter(|&i| free(&self.list[i])).min_by_key(|&i| self.list[i].wish)?;
        let j = self.list.remove(i)?;
        self.now.push(j.clone());
        Some(j)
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
    if fs::hard_link(a, &t).is_err() {
        fs::copy(a, &t).and_then(|_| File::options().write(true).open(&t)?.sync_all()).inspect_err(|_| drop(fs::remove_file(&t)))?;
    }
    fs::rename(&t, b)?;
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

fn page_file(shot: &str, rev: i64, page: usize, ext: &str) -> String {
    format!("{shot}_r{rev}_{page}{ext}")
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

pub struct Export {
    pub path: PathBuf,
    pub bytes: u64,
    pub pages: usize,
    pub failed: usize, // captures left out because they could not be processed
    pub read: usize,   // pages whose text can be searched
}

impl Library {
    pub fn open(root: &Path, changes: Arc<Changes>, reading: Option<reader::Setup>) -> Result<Arc<Library>, String> {
        let fail = |e: io::Error| format!("{}: {e}", root.display());
        fs::create_dir_all(root).map_err(fail)?;
        let guard = hold(root)?;
        let l = Library { root: root.into(), books: Mutex::default(), saving: Mutex::default(), moving: Mutex::default(), broken: Mutex::default(), bin: Mutex::default(), exporting: Mutex::default(), mapping: Mutex::default(), printed: Mutex::default(), jobs: Mutex::default(), wake: Condvar::new(), changes, done: Mutex::default(), workers: Mutex::default(), reader: Reader::new(reading), _guard: guard };
        for e in fs::read_dir(root).map_err(fail)?.flatten() {
            let id = e.file_name().to_string_lossy().into_owned();
            if is_id(&id) && e.path().is_dir() {
                l.take_in(id);
            }
        }
        l.sweep(&root.join("exports"));
        let l = Arc::new(l);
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

    /// Reads one book from disk.
    fn take_in(&self, id: String) {
        let d = self.dir(&id);
        let file = d.join("book.json");
        let (at, text) = (stamp(&file), fs::read(&file));
        let book = match &text {
            Ok(b) => Book::read(b).filter(|b| b.id == id),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                // Without the file, the photos still make a book.
                let mut b = self.salvaged(&id, b"");
                self.adopt(&mut b);
                if b.shots.is_empty() {
                    return;
                }
                Some(b)
            }
            Err(_) => None,
        };
        let Some(mut book) = book else { return lock(&self.broken).push(id) };
        for d in ["raw", "pages", "removed"] {
            let _ = fs::create_dir_all(self.dir(&id).join(d));
            self.sweep(&self.dir(&id).join(d));
        }
        self.adopt(&mut book);
        if d.join(BIN).exists() {
            // Thrown away last time, when the app ended before it could go.
            return lock(&self.bin).push(Open::new(book, at, 0));
        }
        self.resume(Open::new(book, at, hash(&text.unwrap_or_default())));
    }

    /// What a damaged or missing book.json still tells about a book.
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
        let book = self.salvaged(id, &text);
        write_durable(&file, book.write().write(true).as_bytes())?;
        lock(&self.broken).retain(|b| b != id);
        self.take_in(id.into());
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

    /// Adds photos that are on disk but were never entered, because the disk was full or
    /// another program had changed the book.
    fn adopt(&self, book: &mut Book) {
        let raw = self.dir(&book.id).join("raw");
        let mut lost: Vec<String> = fs::read_dir(&raw).into_iter().flatten().flatten().filter_map(|e| Some(e.file_name().to_str()?.strip_suffix(".jpg")?.to_string())).filter(|id| is_id(id) && book.find(id).is_none()).collect();
        lost.sort();
        for id in lost {
            let file = self.raw_path(&book.id, &id);
            let head = File::open(&file).and_then(|f| { let mut b = Vec::new(); f.take(1 << 18).read_to_end(&mut b).map(|_| b) }).unwrap_or_default();
            let Ok((w, h)) = jpeg::size(&head) else { continue };
            let at = fs::metadata(&file).and_then(|m| m.modified()).unwrap_or_else(|_| SystemTime::now());
            let laser = raw.join(format!("{id}.laser.jpg")).exists();
            // Names start with the time, so this is where it would have been.
            let i = book.shots.iter().rposition(|s| s.id < id).map_or(0, |i| i + 1);
            book.shots.insert(i, Shot::new(id, sys::local(at).rfc3339(), dpi_of(&head, w.max(h), laser), laser));
        }
    }

    /// Whether every page of a finished capture is there; a power cut can lose them.
    fn complete(&self, book: &str, s: &Shot) -> bool {
        let has = |i, ext| fs::metadata(self.page_path(book, &s.id, s.made, i, ext)).is_ok_and(|m| m.len() > 0);
        (0..s.pages.len()).all(|i| has(i, ".jpg") && (s.mode_of(i) != ColorMode::Bw || has(i, ".bits")))
    }

    /// Takes in a book from disk and queues what is unfinished or outdated.
    fn resume(&self, o: Open) {
        let Open { mut book, .. } = o;
        let crashed = self.crashes(&book.id, "", 0);
        let mut todo = Vec::new();
        for s in &mut book.shots {
            let whole = s.made < 0 || self.complete(&book.id, s);
            if !whole {
                s.made = -1;
            }
            if s.status != Status::Queued && (s.engine < ENGINE || !whole) {
                s.redo(); // failures deserve another try as well
            }
            if s.status == Status::Queued {
                let fatal = crashed.iter().find(|c| c.0 == s.id);
                if fatal.is_some_and(|c| c.1 >= 2) {
                    s.failed(msg::CRASHED.into(), ENGINE);
                    continue;
                }
                todo.push((s.id.clone(), s.rev, if fatal.is_some() { Wish::Alone } else { Wish::Old }));
            }
        }
        // A worker may start at once, and then has to find the book.
        let id = book.id.clone();
        lock(&self.books).insert(id.clone(), Open { book, ..o });
        for (shot, rev, wish) in todo {
            self.enqueue(&id, &shot, rev, wish, Duration::ZERO);
        }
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

    /// Ends after the pages in work; the rest stays queued on disk for next time.
    pub fn close(&self) {
        lock(&self.jobs).closed = true;
        self.wake.notify_all();
        self.stop_export();
        self.reader.close();
        for t in std::mem::take(&mut *lock(&self.workers)) {
            let _ = t.join();
        }
        let ids: Vec<String> = lock(&self.books).keys().cloned().collect();
        ids.iter().for_each(|id| drop(self.save(id, u64::MAX)));
        let end = Instant::now() + Duration::from_secs(5);
        while lock(&self.exporting).is_some() && Instant::now() < end {
            std::thread::sleep(Duration::from_millis(10)); // it takes its unfinished file away
        }
    }

    pub fn on_done(&self, f: Done) {
        *lock(&self.done) = Some(f);
    }

    fn enqueue(&self, book: &str, shot: &str, rev: i64, wish: Wish, wait: Duration) {
        lock(&self.jobs).list.push_back(Job { book: book.into(), shot: shot.into(), rev, wish, from: Instant::now() + wait });
        self.wake.notify_all();
    }

    pub fn dir(&self, book: &str) -> PathBuf {
        self.root.join(book)
    }
    pub fn page_path(&self, book: &str, shot: &str, rev: i64, page: usize, ext: &str) -> PathBuf {
        self.dir(book).join("pages").join(page_file(shot, rev, page, ext))
    }
    pub fn raw_path(&self, book: &str, shot: &str) -> PathBuf {
        self.dir(book).join("raw").join(format!("{shot}.jpg"))
    }

    /// Writes a book.json, and tells how to know it again.
    fn write(&self, id: &str, text: &str) -> Res<(Stamp, u64)> {
        let p = self.dir(id).join("book.json");
        write_durable(&p, text.as_bytes())?;
        Ok((stamp(&p), hash(text.as_bytes())))
    }

    /// Sees that the first `made` changes to a book are on the disk. One save takes along every
    /// change made until it starts, so of many threads that wait here only the next one writes.
    fn save(&self, id: &str, made: u64) -> Res<()> {
        let _one = lock(&self.saving);
        let (text, all) = match lock(&self.books).get_mut(id) {
            Some(o) if o.saved < made.min(o.made) => {
                o.writing = true;
                (o.book.write().write(true), o.made)
            }
            _ => return Ok(()),
        };
        let r = self.write(id, &text);
        if let Some(o) = lock(&self.books).get_mut(id) {
            o.writing = false;
            if let Ok(now) = &r {
                ((o.stamp, o.text), o.saved) = (*now, all);
            }
        }
        r.map(|_| ())
    }

    pub fn create(&self, title: &str) -> Res<Book> {
        let now = sys::now();
        let title = title.trim();
        let title = if title.is_empty() { now.minute() } else { title.to_string() };
        let book = Book { id: new_id(), title, created: now.rfc3339(), options: Options::default(), more: Vec::new(), shots: Vec::new(), removed: Vec::new(), extra: Vec::new() };
        for d in ["raw", "pages", "removed"] {
            fs::create_dir_all(self.dir(&book.id).join(d))?;
        }
        let mut o = Open::new(book.clone(), None, 0);
        let text = o.book.write().write(true);
        (o.stamp, o.text) = self.write(&book.id, &text)?;
        lock(&self.books).insert(book.id.clone(), o);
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

    /// Changes a copy of a book and puts it in place, tells listeners, and returns when it is saved.
    fn edit<T>(&self, id: &str, f: impl FnOnce(&mut Open) -> Res<T>) -> Res<T> {
        self.edit_then(id, f, |_| ())
    }

    /// `edit` that goes on with `next` as soon as the change is in place. If the disk refuses, it
    /// stays there, and the next save includes it.
    fn edit_then<T>(&self, id: &str, f: impl FnOnce(&mut Open) -> Res<T>, next: impl FnOnce(&T)) -> Res<T> {
        let (r, made) = {
            let mut books = lock(&self.books);
            let mut new = self.copy(&books, id)?;
            let (r, made) = (f(&mut new)?, new.made);
            books.insert(id.into(), new);
            (r, made)
        };
        self.changes.bump();
        next(&r);
        self.save(id, made)?;
        Ok(r)
    }

    /// A copy of a book to be changed and put in its place.
    fn copy(&self, books: &HashMap<String, Open>, id: &str) -> Res<Open> {
        let o = books.get(id).ok_or_else(Fail::not_found)?;
        let file = self.dir(id).join("book.json");
        // A backup or a sync may touch the file without changing it.
        if !o.writing && o.stamp != stamp(&file) && !fs::read(&file).is_ok_and(|b| hash(&b) == o.text) {
            return Err(Fail { code: 409, msg: msg::CHANGED.into() });
        }
        Ok(Open { book: o.book.clone(), gone: o.gone.clone(), made: o.made + 1, ..*o })
    }

    /// `edit`, then processes the captures (and revisions) that f names, saved or not.
    fn edit_and_run(&self, id: &str, wish: Wish, f: impl FnOnce(&mut Open, &mut Vec<(String, i64)>) -> Res<()>) -> Res<()> {
        let mut run = Vec::new();
        let f = |o: &mut Open| f(o, &mut run).map(|_| run);
        let next = |run: &Vec<(String, i64)>| run.iter().for_each(|(shot, rev)| self.enqueue(id, shot, *rev, wish, Duration::ZERO));
        self.edit_then(id, f, next).map(|_| ())
    }

    /// Stores an original and queues it, allowing `wait` for its laser image to follow.
    pub fn add(&self, book: &str, jpg: &[u8], place: Place, scanned: bool, wait: Duration) -> Res<Added> {
        let (w, h) = jpeg::size(jpg).map_err(Fail::bad)?;
        self.snapshot(book)?;
        let mut s = Shot::new(new_id(), sys::now().rfc3339(), dpi_of(jpg, w.max(h), scanned), false);
        let id = s.id.clone();
        let raw = self.raw_path(book, &id);
        write_atomic(&raw, jpg)?;
        let (mut old, mut lost, mut kept) = (None, false, Ok(()));
        let enter = |o: &mut Open| {
            // One for a page that was taken out meanwhile goes where that was.
            let (at, takes) = match place {
                Place::End => (None, false),
                Place::Of(id) => o.book.now(id).map_or_else(|| (o.book.place(id), false), |i| (Some(i), true)),
                Place::Before(id) => (o.book.place(id), false),
            };
            lost = at.is_none() && !matches!(place, Place::End);
            match at {
                Some(i) if takes => {
                    let was = &o.book.shots[i];
                    (s.over, s.more, s.out, s.way) = (was.over.clone(), was.more.clone(), was.out.clone(), was.way); // whether it is fine is not known
                    // The same pages will be on it, and they stay in or out of the export.
                    s.pages = was.pages.iter().map(|p| PageInfo { side: p.side.clone(), w: p.w, h: p.h, hidden: p.hidden, ..Default::default() }).collect();
                    // What a lamp hides in this photo may be seen in those before it.
                    s.under = std::iter::once(&o.book.shots[i].id).chain(&o.book.shots[i].under).take(OLDER).cloned().collect();
                    let by = s.id.clone();
                    let shot = o.book.replace(i, s);
                    old = Some(shot.id.clone());
                    o.gone.insert(shot.id.clone(), Gone { at: i, shot, by });
                }
                _ => o.book.shots.insert(at.unwrap_or(o.book.shots.len()), s),
            }
            Ok(())
        };
        let _one = lock(&self.moving);
        // Its pages are made while the photo goes to the disk, which comes before the book.
        let saved = self.edit_then(book, enter, |_| {
            self.enqueue(book, &id, 0, Wish::New, wait);
            kept = sys::sync(&raw);
        });
        let saved = saved.and(kept.map_err(Fail::from));
        // Until the book is saved, book.json still names the old one.
        if let (Ok(()), Some(old)) = (&saved, &old) {
            self.retire(book, old);
        }
        Ok(Added { was: old, lost, id, saved })
    }

    /// Attaches the laser image, and the calibration for later use. It follows its photo, which was
    /// entered in `book`, and may have been moved or removed since.
    pub fn add_laser(&self, book: &str, shot: &str, jpg: &[u8], calib: Option<&[u8]>) -> Res<()> {
        let _one = lock(&self.moving);
        let has = |b: &Book| b.find(shot).is_some() || b.removed.iter().any(|r| r.shot.id == shot);
        let now = lock(&self.books).iter().find(|(_, o)| has(&o.book)).map(|(id, _)| id.clone());
        let book = now.as_deref().unwrap_or(book); // where it is on the disk, at least
        let dir = if self.dir(book).join("removed").join(format!("{shot}.jpg")).exists() { "removed" } else { "raw" };
        let file = self.dir(book).join(dir).join(format!("{shot}.laser.jpg"));
        write_atomic(&file, jpg)?;
        if let Some(c) = calib {
            write_atomic(&self.dir(book).join(CALIBRATION), c)?;
        }
        // A capture still waiting will find the file. Otherwise it is flattened again with it.
        let waiting = lock(&self.jobs).list.iter().any(|j| j.book == book && j.shot == shot);
        self.edit_and_run(book, Wish::New, |o, run| {
            if let Some(s) = o.book.shot(shot) {
                s.laser = true;
                if !waiting {
                    s.redo();
                }
                run.push((s.id.clone(), s.rev));
            } else if let Some(r) = o.book.removed.iter_mut().find(|r| r.shot.id == shot) {
                r.shot.laser = true; // it is made again when it comes back
            }
            Ok(())
        })?;
        Ok(sys::sync(&file)?)
    }

    /// Moves the originals to the book's "removed" folder; nothing is destroyed. The book no
    /// longer refers to them by now, so a crash half way loses nothing.
    fn retire(&self, book: &str, shot: &str) {
        let d = self.dir(book);
        for n in [format!("{shot}.jpg"), format!("{shot}.laser.jpg")] {
            let _ = fs::rename(d.join("raw").join(&n), d.join("removed").join(&n));
        }
        self.tidy(book, &[shot]);
    }

    /// Whether an export is in work that needs the pages of this book as they were when it began.
    pub fn held(&self, book: &str) -> bool {
        lock(&self.exporting).as_ref().is_some_and(|p| p.book == book)
    }

    /// Deletes the pages of these captures, or of all if there are none, that are no longer used:
    /// they were made anew, or their capture is not in the book any more. That is for the book to
    /// say as it is now, not for whoever calls: others may have been faster (see `proofs.rs`).
    /// Whoever calls holds `moving`, so that none of them comes back meanwhile.
    fn tidy(&self, book: &str, shots: &[&str]) {
        if self.held(book) {
            return; // it is done when the export has ended
        }
        let Ok(b) = self.snapshot(book) else { return };
        for e in fs::read_dir(self.dir(book).join("pages")).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let Some((shot, r)) = n.split_once("_r") else { continue };
            let Some(rev) = r.split('_').next().and_then(|r| r.parse::<i64>().ok()) else { continue };
            if (shots.is_empty() || shots.contains(&shot)) && unused(&b, shot, rev) {
                let _ = fs::remove_file(e.path());
            }
        }
    }

    /// Takes captures out of a book. One taken again meanwhile goes in its stead, and one that is
    /// gone is left out. `undone` says that this takes back their capture. Returns those that went.
    pub fn remove(&self, book: &str, shots: &[String], undone: bool) -> Res<Vec<String>> {
        let _one = lock(&self.moving);
        let went = self.edit(book, |o| {
            let went: Vec<String> = shots.iter().filter_map(|s| o.book.now(s).map(|i| o.book.take_out(i, undone))).collect();
            if went.is_empty() { Err(Fail::not_found()) } else { Ok(went) }
        })?;
        went.iter().for_each(|s| self.retire(book, s));
        Ok(went)
    }

    /// Brings back captures that were removed, or replaced since the app started, named in the
    /// order they went. One that took the place of another goes in turn, and can be brought back
    /// just the same. `order` is what the book is to look like afterwards, for an undo.
    pub fn restore(&self, book: &str, shots: &[String], order: &[String]) -> Res<()> {
        let _one = lock(&self.moving);
        let (mut out, mut failed) = (Vec::new(), None);
        self.edit_and_run(book, Wish::Changed, |o, run| {
            for shot in shots.iter().rev() {
                if o.book.find(shot).is_some() {
                    continue; // somebody was faster
                }
                // One whose photo cannot be had must not keep the others from coming back.
                let d = self.dir(book);
                let back = |n: String| fs::rename(d.join("removed").join(&n), d.join("raw").join(&n));
                let taken = o.book.removed.iter().position(|r| r.shot.id == *shot);
                let known = taken.is_some() || o.gone.contains_key(shot);
                if let Err(e) = if known { back(format!("{shot}.jpg")).map_err(Fail::from) } else { Err(Fail::not_found()) } {
                    failed = Some(e);
                    if !d.join("removed").join(format!("{shot}.jpg")).exists() {
                        o.book.removed.retain(|r| r.shot.id != *shot); // somebody emptied the folder
                    }
                    continue;
                }
                let _ = back(format!("{shot}.laser.jpg"));
                let mut again = |s: &mut Shot| {
                    if !self.complete(book, s) {
                        s.made = -1; // its pages were deleted when it went
                    }
                    s.redo();
                    run.push((s.id.clone(), s.rev));
                };
                if let Some(k) = taken {
                    let i = o.book.put_back(k, order);
                    again(&mut o.book.shots[i]);
                    continue;
                }
                let Some(Gone { at, shot: mut s, by }) = o.gone.remove(shot) else { continue };
                again(&mut s);
                match o.book.find(&by) {
                    Some(i) => {
                        let newer = o.book.replace(i, s);
                        out.push(newer.id.clone());
                        o.gone.insert(newer.id.clone(), Gone { at: i, shot: newer, by: shot.clone() });
                    }
                    None => o.book.shots.insert(at.min(o.book.shots.len()), s),
                }
            }
            Ok(())
        })?;
        out.iter().for_each(|s| self.retire(book, s));
        failed.map_or(Ok(()), Err)
    }

    /// Moves captures to another book, or to a new one if `to` is empty. They keep the look they
    /// have. One taken again meanwhile goes in its stead, and one that is gone is left out. `order`
    /// is what the other book is to look like afterwards, for an undo; else they come last. Returns
    /// the book, those that went, and how many pages that are.
    pub fn transfer(&self, from: &str, shots: &[String], to: &str, title: &str, order: &[String]) -> Res<(String, Vec<String>, usize)> {
        let _one = lock(&self.moving);
        let b = self.snapshot(from)?;
        if from == to || !shots.iter().any(|s| b.now(s).is_some()) {
            return Err(Fail::not_found());
        }
        let new = to.is_empty();
        let to = if new {
            let new = self.create(title)?.id;
            self.edit(&new, |o| Ok(o.book.options = b.options.clone()))?;
            new
        } else {
            self.snapshot(to)?.id
        };
        // Whoever marks one of them just now has it go as marked.
        let r = loop {
            match self.carry(from, shots, &to, order) {
                Ok(None) => continue,
                Ok(Some((went, pages))) => break Ok((to.clone(), went, pages)),
                Err(e) => break Err(e),
            }
        };
        if new && r.is_err() {
            let _ = self.discard(&to, true);
        }
        r
    }

    /// Carries out one attempt of `transfer`. Returns nothing if somebody changed one of them.
    fn carry(&self, from: &str, shots: &[String], to: &str, order: &[String]) -> Res<Option<(Vec<String>, usize)>> {
        let b = self.snapshot(from)?;
        let shots: Vec<String> = shots.iter().filter_map(|s| Some(b.shots[b.now(s)?].id.clone())).collect();
        let seen: Vec<Shot> = b.shots.into_iter().filter(|s| shots.contains(&s.id)).collect();
        if seen.is_empty() {
            return Err(Fail::not_found());
        }
        // The files are in both places until both books are saved, so nothing can get lost.
        let (src, dst) = (self.dir(from), self.dir(to));
        let mut files: Vec<PathBuf> = vec![CALIBRATION.into()];
        for s in &seen {
            files.extend(["", ".laser"].map(|e| Path::new("raw").join(format!("{}{e}.jpg", s.id))));
        }
        files.retain(|f| f != Path::new(CALIBRATION) || !dst.join(f).exists());
        // Those they replaced come along, and stay as long as they can be brought back here.
        let kept = |s: &String| lock(&self.books).get(from).is_some_and(|o| o.gone.contains_key(s));
        let (stay, go): (Vec<&String>, Vec<&String>) = seen.iter().flat_map(|s| &s.under).partition(|s| kept(s));
        let old = |v: Vec<&String>| v.into_iter().flat_map(|s| ["", ".laser"].map(|e| Path::new("removed").join(format!("{s}{e}.jpg")))).collect::<Vec<_>>();
        let stay = old(stay);
        files.extend(old(go));
        let made = |n: &str| seen.iter().any(|s| n.starts_with(&format!("{}_r{}_", s.id, s.made)));
        let pages = fs::read_dir(src.join("pages"))?.flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| made(n));
        files.extend(pages.map(|n| Path::new("pages").join(n)));
        let copied: Vec<PathBuf> = files.iter().chain(&stay).map(|f| dst.join(f)).filter(|f| !f.exists()).collect();
        for f in files.iter().chain(&stay) {
            let (a, b) = (src.join(f), dst.join(f));
            if a.exists() {
                also(&a, &b)?;
            }
        }
        for d in ["raw", "removed", "pages"] {
            let _ = File::open(dst.join(d)).and_then(|d| d.sync_all());
        }
        // They leave one book and enter the other in one step, which others see before or after.
        let mut busy = Vec::new();
        let made = {
            let mut books = lock(&self.books);
            let (mut a, mut b) = (self.copy(&books, from)?, self.copy(&books, to)?);
            if !carry(&mut a.book, &mut b.book, &seen, order) {
                copied.iter().for_each(|f| drop(fs::remove_file(f)));
                return Ok(None);
            }
            let made = (a.made, b.made);
            busy.extend(b.book.shots.iter().filter(|s| s.status == Status::Queued && shots.contains(&s.id)).map(|s| (s.id.clone(), s.rev)));
            books.insert(from.into(), a);
            books.insert(to.into(), b);
            made
        };
        busy.iter().for_each(|(s, rev)| self.enqueue(to, s, *rev, Wish::Changed, Duration::ZERO));
        self.changes.bump();
        self.save(to, made.1)?;
        self.save(from, made.0)?;
        files.iter().filter(|f| *f != Path::new(CALIBRATION) && !f.starts_with("pages")).for_each(|f| drop(fs::remove_file(src.join(f))));
        self.tidy(from, &shots.iter().map(String::as_str).collect::<Vec<_>>()); // also what was read since
        self.reader.later(self, leaves(&self.snapshot(to)?).filter(|p| shots.contains(&p.shot)));
        Ok(Some((shots, seen.iter().map(|s| s.pages.len().max(1)).sum())))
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
        fs::write(self.dir(book).join(BIN), b"")?;
        lock(&self.bin).extend(books.remove(book));
        drop(books);
        self.changes.bump();
        Ok(())
    }

    /// What is to go to the trash and holds any photo, the latest first.
    pub fn binned(&self) -> Vec<(String, String)> {
        lock(&self.bin).iter().rev().filter(|o| !o.book.shots.is_empty() || !o.book.removed.is_empty()).map(|o| (o.book.id.clone(), o.book.title.clone())).collect()
    }

    /// Brings back a book from `discard`.
    pub fn unbin(&self, book: &str) -> Res<()> {
        let o = {
            let mut bin = lock(&self.bin);
            let i = bin.iter().position(|o| o.book.id == book).ok_or_else(Fail::not_found)?;
            fs::remove_file(self.dir(book).join(BIN))?;
            bin.remove(i)
        };
        self.resume(o);
        {
            let _one = lock(&self.moving);
            self.tidy(book, &[]); // also what was finished meanwhile
        }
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
            let bare = ["raw", "removed"].iter().all(|s| fs::read_dir(d.join(s)).is_ok_and(|mut d| d.next().is_none()));
            if fs::remove_file(d.join(BIN)).is_ok() {
                if let Err(e) = if bare { fs::remove_dir_all(&d).map_err(|e| e.to_string()) } else { put(&d) } {
                    eprintln!("flatspread: {}: {e}", d.display());
                }
            }
        }
    }

    /// Puts the captures in the order of `ids`. Those it does not name are newer, and come last.
    pub fn arrange(&self, book: &str, ids: &[String]) -> Res<()> {
        let place: HashMap<&str, usize> = ids.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
        self.edit(book, |o| Ok(o.book.shots.sort_by_key(|s| place.get(s.id.as_str()).copied().unwrap_or(usize::MAX))))
    }

    /// Changes the whole book (shot == "") or one capture, and rebuilds what changed.
    #[cfg(test)]
    pub fn set_options(&self, book: &str, shot: &str, new: Option<Options>) -> Res<()> {
        let new = if shot.is_empty() { Looks { all: new, own: vec![] } } else { Looks { all: None, own: vec![(shot.into(), new)] } };
        self.dress(book, new).map(|_| ())
    }

    /// Changes the settings of the book, or gives captures their own, or both, all at once. What
    /// looks different then is made anew. Returns what held before, which the same takes to undo it.
    pub fn dress(&self, book: &str, new: Looks) -> Res<Looks> {
        let mut old = Looks::default();
        self.edit_and_run(book, Wish::Changed, |o, run| {
            let looks = |b: &Book| b.shots.iter().map(|s| s.over.as_ref().unwrap_or(&b.options).clone()).collect::<Vec<_>>();
            let was = looks(&o.book);
            old = dress(&mut o.book, &mut o.gone.values_mut().map(|g| &mut g.shot).collect::<Vec<_>>(), new);
            if old.all.is_none() && old.own.is_empty() {
                return Err(Fail::not_found());
            }
            let now = looks(&o.book);
            for (i, s) in o.book.shots.iter_mut().enumerate() {
                if was[i] != now[i] || s.status == Status::Error && old.own.iter().any(|o| o.0 == s.id) {
                    s.redo();
                    run.push((s.id.clone(), s.rev));
                }
            }
            Ok(())
        })?;
        Ok(old)
    }

    /// Decides whether the pages at these places of captures are left out of exports, or are fine.
    /// Returns what held before for each of the captures, which `unmark` takes to undo it.
    pub fn mark(&self, book: &str, pages: &[(String, String)], out: Option<bool>, fine: Option<bool>) -> Res<Vec<Marks>> {
        self.edit(book, |o| {
            let mut was: Vec<Marks> = Vec::new();
            for (shot, place) in pages {
                let Some(i) = o.book.now(shot) else { continue };
                let s = &mut o.book.shots[i];
                if !was.iter().any(|w| w.shot == s.id) {
                    was.push(Marks { shot: s.id.clone(), out: s.out.clone(), fine: s.fine.clone() });
                }
                for (set, on) in [(&mut s.out, out), (&mut s.fine, fine)] {
                    if let Some(on) = on {
                        decide(set, place, on);
                    }
                }
                s.marked();
            }
            if was.is_empty() { Err(Fail::not_found()) } else { Ok(was) }
        })
    }

    pub fn unmark(&self, book: &str, was: Vec<Marks>) -> Res<()> {
        self.edit(book, |o| {
            for w in was {
                let Some(i) = o.book.now(&w.shot) else { continue };
                let s = &mut o.book.shots[i];
                (s.out, s.fine) = (w.out, w.fine);
                s.marked();
            }
            Ok(())
        })
    }

    pub fn rename(&self, book: &str, title: &str) -> Res<()> {
        self.edit(book, |o| {
            if title.trim().is_empty() {
                return Err(Fail::bad("title required"));
            }
            o.book.title = title.trim().into();
            Ok(())
        })
    }

    fn work(&self) {
        let mut q = lock(&self.jobs);
        while !q.closed {
            if let Some(j) = q.next() {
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
            let now = Instant::now();
            if q.now.is_empty() && q.idle.is_some_and(|t| t <= now) {
                q.idle = None;
                drop(q);
                buf::release();
                sys::trim_heap();
                q = lock(&self.jobs);
                continue;
            }
            // What is due but not free waits for the one in work.
            let next = q.list.iter().map(|j| j.from).chain(q.idle).filter(|&t| t > now).min();
            q = match next {
                Some(t) => self.wake.wait_timeout(q, t - now).unwrap_or_else(|e| e.into_inner()).0,
                None => self.wake.wait(q).unwrap_or_else(|e| e.into_inner()),
            };
        }
    }

    /// Makes the pages of one capture. Returns false if there was nothing to do.
    fn run(&self, j: &Job) -> bool {
        let options = lock(&self.books).get(&j.book).and_then(|o| {
            let s = &o.book.shots[o.book.find(&j.shot)?];
            (s.rev == j.rev && s.status == Status::Queued).then(|| s.over.as_ref().unwrap_or(&o.book.options).clone())
        });
        let Some(mut o) = options else { return false }; // removed or superseded while waiting
        o.normalize();
        self.crashes(&j.book, &j.shot, 1);
        let r = catch_unwind(AssertUnwindSafe(|| self.process(j, &o))).unwrap_or_else(|e| {
            let why = e.downcast_ref::<String>().map(|s| s.as_str()).or(e.downcast_ref::<&str>().copied()).unwrap_or("unknown");
            Err(format!("processing failed: {why}"))
        });
        self.crashes(&j.book, &j.shot, -1);
        let blurred = r.as_ref().is_ok_and(|(p, ..)| p.iter().any(|p| p.blurred));
        let current = self.edit(&j.book, |b| {
            let Some(s) = b.book.shot(&j.shot).filter(|s| s.rev == j.rev) else { return Ok(false) };
            match r {
                Err(e) => {
                    // Tried again at the next start, unless the photo itself is to blame.
                    let again = if e == NO_PAGE { ENGINE } else { 0 };
                    s.failed(e, again);
                    return Ok(false);
                }
                Ok((pages, ms, dpi)) => {
                    // 385 is what earlier versions took for the resolution of the scanner.
                    s.dpi = dpi.unwrap_or(if s.dpi == 385.0 { NATIVE_DPI } else { s.dpi });
                    s.renew(pages, o.rotate);
                    (s.status, s.ms, s.engine, s.made) = (Status::Done, ms, ENGINE, j.rev);
                    s.error.clear();
                    s.mode = color_name(o.color).into();
                }
            }
            Ok(true)
        });
        match current {
            Ok(true) => {
                {
                    let _one = lock(&self.moving);
                    self.tidy(&j.book, &[&j.shot]);
                }
                if let Ok(b) = self.snapshot(&j.book) {
                    self.reader.later(self, leaves(&b).filter(|p| p.shot == j.shot));
                }
            }
            Ok(false) => {
                // Failed or superseded meanwhile: these pages will never be shown.
                for e in fs::read_dir(self.dir(&j.book).join("pages")).into_iter().flatten().flatten() {
                    if e.file_name().to_string_lossy().starts_with(&format!("{}_r{}_", j.shot, j.rev)) {
                        let _ = fs::remove_file(e.path());
                    }
                }
            }
            Err(_) => {}
        }
        let f = lock(&self.done).clone();
        if let Some(f) = f {
            f(&j.book, &j.shot, blurred);
        }
        true
    }

    /// Works out the pages of one capture. Also says how many milliseconds that took.
    fn make(&self, j: &Job, o: &Options) -> Result<(Vec<Page>, i64), String> {
        let raw = fs::read(self.raw_path(&j.book, &j.shot)).map_err(|e| e.to_string())?;
        // Imported photos have no laser image, and the scanner may have sent none.
        let laser = fs::read(self.dir(&j.book).join("raw").join(format!("{}.laser.jpg", j.shot))).ok();
        let calib = fs::read(self.dir(&j.book).join(CALIBRATION)).ok();
        let near = laser.as_ref().map_or(Vec::new(), |_| self.near(j));
        let under = lock(&self.books).get(&j.book).and_then(|o| Some(o.book.shots[o.book.find(&j.shot)?].under.clone())).unwrap_or_default();
        let older = |k: usize| {
            let get = |n: String| ["removed", "raw", "removed"].iter().find_map(|d| fs::read(self.dir(&j.book).join(d).join(&n)).ok());
            under.get(k).and_then(|s| Some((get(format!("{s}.jpg"))?, get(format!("{s}.laser.jpg")))))
        };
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

    fn process(&self, j: &Job, o: &Options) -> Result<(Vec<PageInfo>, i64, Option<f64>), String> {
        let (pages, ms) = self.make(j, o)?;
        let dpi = pages.iter().find_map(|p| p.dpi);
        for r in par::map(pages.len(), |i| self.store(j, i, &pages[i])) {
            r?;
        }
        let own = |p: &Page| Some(color_name(o.of(p.side).color)).filter(|c| *c != color_name(o.color)).unwrap_or_default().to_string();
        let info = |p: Page| PageInfo { mode: own(&p), side: p.side.code().into(), w: p.w as i64, h: p.h as i64, finger: p.finger, covered: p.covered, blurred: p.blurred, glare: p.glare, laser: p.laser, ..Default::default() };
        Ok((pages.into_iter().map(info).collect(), ms, dpi))
    }

    /// Where the places of a page are in the photo. Pages made before these were kept get them now.
    pub fn map(&self, book: &str, shot: &str, rev: i64, page: usize) -> Option<Vec<u8>> {
        let get = || fs::read(self.page_path(book, shot, rev, page, ".map")).ok();
        if let Some(m) = get() {
            return Some(m);
        }
        let _one = lock(&self.mapping);
        if let Some(m) = get() {
            return Some(m); // made for the facing page
        }
        let b = self.snapshot(book).ok()?;
        let s = b.shots.iter().find(|s| s.id == shot && s.made == rev && s.status == Status::Done && page < s.pages.len())?;
        let mut o = s.over.clone().unwrap_or(b.options);
        o.normalize();
        let j = Job { book: book.into(), shot: shot.into(), rev, wish: Wish::Old, from: Instant::now() };
        let pages = catch_unwind(AssertUnwindSafe(|| self.make(&j, &o))).ok()?.ok()?.0;
        for (i, p) in pages.iter().enumerate() {
            write_atomic(&self.page_path(book, shot, rev, i, ".map"), &map_text(p)).ok()?;
        }
        get()
    }

    /// The shapes of the pages around a capture, the nearest first.
    fn near(&self, j: &Job) -> Vec<Shape> {
        const REACH: usize = 10;
        let books = lock(&self.books);
        let Some((b, i)) = books.get(&j.book).and_then(|o| Some((&o.book, o.book.find(&j.shot)?))) else { return Vec::new() };
        let mut some: Vec<(usize, PathBuf)> = Vec::new();
        for (k, s) in b.shots.iter().enumerate().filter(|(k, s)| *k != i && k.abs_diff(i) <= REACH && s.engine == ENGINE && s.status == Status::Done) {
            some.extend((0..s.pages.len()).map(|p| (k.abs_diff(i), self.page_path(&j.book, &s.id, s.made, p, ".shape"))));
        }
        drop(books);
        some.sort_by_key(|s| s.0);
        some.iter().filter_map(|s| Shape::read(&fs::read(&s.1).ok()?, ENGINE as u32)).collect()
    }

    /// Writes one finished page and its thumbnail.
    fn store(&self, j: &Job, i: usize, p: &Page) -> Result<(), String> {
        let put = |ext: &str, b: &[u8]| write_atomic(&self.page_path(&j.book, &j.shot, j.rev, i, ext), b).map_err(|e| e.to_string());
        put(".jpg", &p.jpeg)?;
        if let Some(b) = &p.bits {
            put(".bits", b)?;
        }
        if let Some(s) = &p.shape {
            put(".shape", &s.save(ENGINE as u32))?;
        }
        put(".map", &map_text(p))?;
        let (pix, w, h) = jpeg::decode(&p.jpeg, 4)?;
        put(".thumb.jpg", &jpeg::encode(&pix, w, h, 3, 75)?)
    }

    /// Where the numbers printed on the pages of a book do not go on as they should: the page, its
    /// number and the last one before. Counts only pages whose text was read by now.
    pub fn gaps(&self, b: &Book) -> Vec<(String, usize, numbers::Gap)> {
        let mut seen = lock(&self.printed);
        if seen.len() > 1 << 14 {
            seen.clear(); // pages of long ago
        }
        let (mut names, mut pages) = (Vec::new(), Vec::new());
        for s in &b.shots {
            if s.status != Status::Done {
                names.extend([(&s.id, 0), (&s.id, 1)]); // nobody knows yet how many there are
                pages.extend([(true, Vec::new()), (true, Vec::new())]);
                continue;
            }
            for (page, p) in s.pages.iter().enumerate() {
                let leaf = Leaf { book: b.id.clone(), shot: s.id.clone(), rev: s.made, page };
                if !seen.contains_key(&leaf) {
                    if let Some(t) = fs::read(reader::file(self, &leaf)).ok().and_then(|b| text::read(&b)) {
                        seen.insert(leaf.clone(), numbers::printed(&t, p.h as f64));
                    }
                }
                names.push((&s.id, page));
                pages.push((p.hidden, seen.get(&leaf).cloned().unwrap_or_default()));
            }
        }
        numbers::gaps(&pages).into_iter().map(|g| (names[g.at].0.clone(), names[g.at].1, g)).collect()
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
        let stop = Arc::new(AtomicBool::new(false));
        {
            let mut now = lock(&self.exporting);
            if now.is_some() {
                return Err(Fail::bad(msg::EXPORTING));
            }
            *now = Some(Progress { book: book.into(), of: 0, read: 0, written: 0, stop: stop.clone() });
        }
        struct Over<'a>(&'a Library, &'a str);
        impl Drop for Over<'_> {
            fn drop(&mut self) {
                *lock(&self.0.exporting) = None;
                let _one = lock(&self.0.moving);
                self.0.tidy(self.1, &[]);
                self.0.changes.bump();
            }
        }
        let _over = Over(self, book);
        let b = self.snapshot(book)?; // no page of it goes from now on
        let pick = want.pages.as_deref();
        let (mut seen, mut spans, mut n) = (Vec::new(), Vec::new(), 0);
        for s in &b.shots {
            let named = |i: usize| pick.is_none_or(|p| p.iter().any(|(id, k)| *id == s.id && *k == i));
            if s.status == Status::Queued && (pick.is_none() || (0..2).any(named)) {
                return Err(Fail::bad(msg::STILL_BUSY));
            }
            // A page left out stays so, whoever names it.
            for (i, _) in s.pages.iter().enumerate().filter(|(_, p)| s.status == Status::Done && !p.hidden) {
                n += 1; // the number the interface shows
                if named(i) {
                    seen.push((s, i));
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
        }
        let failed = if pick.is_some() { 0 } else { b.shots.iter().filter(|s| s.status == Status::Error).count() };
        let dir = self.root.join("exports");
        fs::create_dir_all(&dir)?;
        let mut name = file_name(&want.name).or(file_name(&b.title)).unwrap_or(b.id.clone());
        if pick.is_some() && file_name(&want.name).is_none() {
            let part: Vec<String> = spans.iter().map(|(a, b)| if a == b { a.to_string() } else { format!("{a}-{b}") }).collect();
            let part = part.join(",");
            name += &if part.len() <= 24 { format!(" p{part}") } else { format!(" {}p", seen.len()) };
        }
        let title = name.clone();
        if want.small && file_name(&want.name).is_none() {
            name += say([" (small)", "（小）", "（小）"]);
        }
        // Never overwrite an earlier export.
        let end = if want.pictures { "" } else { ".pdf" };
        let path = (1..).map(|i| dir.join(if i == 1 { format!("{name}{end}") } else { format!("{name} ({i}){end}") })).find(|p| !p.exists()).unwrap();
        let mut tmp = path.clone().into_os_string();
        tmp.push(".tmp");
        let tmp = PathBuf::from(tmp);
        let wrote = |k: usize| tell(&|p| p.written += k);
        let r = if want.pictures { self.write_pictures(&b, &seen, want.small, &tmp, &go_on, &wrote) } else { self.write_pdf(&b, &title, &seen, want.small, &tmp, &go_on, &wrote) };
        let r = r.and_then(|done| {
            go_on()?;
            fs::rename(&tmp, &path)?;
            Ok(done)
        });
        if r.is_err() {
            let _ = if want.pictures { fs::remove_dir_all(&tmp) } else { fs::remove_file(&tmp) };
        }
        r.map(|(bytes, read)| Export { bytes, path, pages: seen.len(), failed, read })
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
                let o = s.over.as_ref().unwrap_or(&b.options);
                let left = match s.pages[*i].side.as_str() {
                    "L" if o.of(Side::Left).turn == 0 => 0.0,
                    "R" if o.of(Side::Right).turn == 0 => 1.0,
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
        fs::create_dir(to)?;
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
        let mode = s.mode_of(i);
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

/// The pages an export would hold.
fn leaves(b: &Book) -> impl Iterator<Item = Leaf> + '_ {
    let of = |s: &Shot, i| Leaf { book: b.id.clone(), shot: s.id.clone(), rev: s.made, page: i };
    b.shots.iter().filter(|s| s.status == Status::Done).flat_map(move |s| s.pages.iter().enumerate().filter(|(_, p)| !p.hidden).map(move |(i, _)| of(s, i)))
}

fn map_text(p: &Page) -> Vec<u8> {
    let v: Vec<String> = p.map.iter().flat_map(|p| [p.x, p.y]).map(|v| format!("{v:.4}")).collect();
    format!("[{}]", v.join(",")).into_bytes()
}

/// How many dots of the pages of a capture make an inch of paper. Where a photo does not say, its
/// pages are taken to be as high as the others of the book.
fn dots(b: &Book) -> impl Fn(&Shot) -> f64 {
    let options = b.options.clone();
    let high = move |s: &Shot| {
        s.pages.first().map_or(0.0, |p| {
            let side = [Side::Left, Side::Right].into_iter().find(|k| k.code() == p.side).unwrap_or(Side::Single);
            (if s.over.as_ref().unwrap_or(&options).of(side).turn % 180 == 0 { p.h } else { p.w }) as f64
        })
    };
    let mut known: Vec<f64> = b.shots.iter().filter(|s| s.status == Status::Done && s.dpi > 0.0 && !s.pages.is_empty()).map(|s| high(s) / s.dpi).collect();
    known.sort_by(f64::total_cmp);
    let usual = known.get(known.len() / 2).copied();
    move |s| if s.dpi > 0.0 { s.dpi } else { usual.map_or(300.0, |u| high(s) / u) }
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
    let o: String = o.trim_matches(['.', ' ']).chars().take(70).collect();
    (!o.is_empty()).then_some(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The photo just taken goes first, none is worked on twice at once, and what may bring the
    /// program down is worked on alone.
    #[test]
    fn order_of_work() {
        let job = |shot: &str, wish, wait| Job { book: "b".into(), shot: shot.into(), rev: 0, wish, from: Instant::now() + Duration::from_secs(wait) };
        let mut j = Jobs { list: [job("old", Wish::Old, 0), job("bad", Wish::Alone, 0), job("set", Wish::Changed, 0), job("new", Wish::New, 0), job("new", Wish::New, 0), job("late", Wish::New, 60)].into(), ..Jobs::default() };
        let mut next = |done: &str| {
            j.now.retain(|n| n.shot != done);
            j.next().map(|n| n.shot)
        };
        assert_eq!(next("").as_deref(), Some("new"));
        assert_eq!(next("").as_deref(), Some("set"));
        assert_eq!(next("set").as_deref(), Some("old"), "the other `new` has to wait");
        assert_eq!(next("new").as_deref(), Some("new"));
        assert_eq!(next("old"), None, "`bad` has to wait for all others");
        assert_eq!(next("new").as_deref(), Some("bad"));
        j.list.push_back(job("more", Wish::New, 0));
        assert!(j.next().is_none(), "nothing else beside `bad`");
        j.now.clear();
        assert_eq!(j.next().map(|n| n.shot).as_deref(), Some("more"));
        assert!(j.next().is_none() && j.list.len() == 1, "`late` is not due");
    }

    #[test]
    fn names() {
        assert_eq!(file_name("測試/書 ../x").as_deref(), Some("測試-書 ..-x"));
        assert_eq!(file_name(" .. "), None);
        assert_eq!(file_name(&"長".repeat(200)).unwrap().len(), 210); // file systems allow 255 bytes
        assert!(is_id("20260102-115028-a1b2c3") && !is_id("../x") && !is_id("abc") && !is_id("ABCD"));
    }
}
