//! Books as plain folders. Originals are never modified, and removed ones are only moved.

use super::book::*;
use super::reader::{self, Leaf, Reader};
use super::{msg, numbers, Changes, Fail};
use crate::core::{self, layout::{Side, NO_PAGE}, pipeline::ColorMode, Options, Page, Shape};
use crate::lang::say;
use crate::sys::{self, delete, lock, rename, write_atomic, write_durable};
use crate::{buf, jpeg, par, pdf, text};
use std::collections::{BTreeSet, HashMap, VecDeque};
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
pub const ENGINE: i64 = 12;

const CALIBRATION: &str = "laser-calibration.bin";

/// Marks the folder of a book that was thrown away.
const BIN: &str = ".trash";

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
    saving: Mutex<()>, // held while a book.json is written, and taken before `books`
    moving: Mutex<()>, // held while captures go or come back together with their files, before all others
    broken: Mutex<Vec<String>>, // folders whose book.json cannot be read; never written to
    bin: Mutex<Vec<Open>>,      // books to go to the trash when the app ends
    exporting: Mutex<Option<Progress>>,
    mapping: Mutex<()>, // held while the map of an older page is made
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
    stamp: Stamp,                // book.json as we last wrote or read it
    text: u64,                   // a hash of what it held then
    gone: HashMap<String, Gone>, // captures replaced in this session, for undo
    made: u64,                   // changes so far, and how many of them are on the disk
    saved: u64,
    writing: bool, // book.json is changing right now, and by us
    why: String,   // what keeps it from being saved, which is tried again
}

impl Open {
    fn new(book: Book, stamp: Stamp, text: u64) -> Self {
        Open { book, stamp, text, gone: HashMap::new(), made: 0, saved: 0, writing: false, why: String::new() }
    }
}

/// What came of `Library::transfer`
pub struct Moved {
    pub to: String,
    pub shots: Vec<String>, // those that went
    pub pages: usize,
    pub order: Vec<String>, // of the book that they left, before that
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
    again: Option<Instant>, // when to save again what could not be saved
    stuck: HashMap<String, (Instant, String)>, // books whose pages found no room: when to try again, and why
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
    fn next(&mut self, t: Instant) -> Option<Job> {
        if self.now.iter().any(|j| j.wish == Wish::Alone) {
            return None;
        }
        // The same one twice would write the same files.
        let free = |j: &Job| self.due(j) <= t && (j.wish != Wish::Alone || self.now.is_empty()) && !self.now.iter().any(|n| (&n.book, &n.shot) == (&j.book, &j.shot));
        let i = (0..self.list.len()).filter(|&i| free(&self.list[i])).min_by_key(|&i| self.list[i].wish)?;
        let j = self.list.remove(i)?;
        self.now.push(j.clone());
        Some(j)
    }

    /// When to look again, if nobody calls. What is due but not free waits for the one in work.
    fn look(&self, now: Instant) -> Option<Instant> {
        self.list.iter().map(|j| self.due(j)).chain(self.idle).chain(self.again).filter(|&t| t > now).min()
    }

    /// When it may be done.
    fn due(&self, j: &Job) -> Instant {
        self.stuck.get(&j.book).map_or(j.from, |s| s.0.max(j.from))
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
        let l = Library { root: root.into(), books: Mutex::default(), saving: Mutex::default(), moving: Mutex::default(), broken: Mutex::default(), bin: Mutex::default(), exporting: Mutex::default(), mapping: Mutex::default(), printed: Mutex::default(), paper: Mutex::default(), jobs: Mutex::default(), wake: Condvar::new(), changes, done: Mutex::default(), workers: Mutex::default(), reader: Reader::new(reading), _guard: guard };
        let mut ids: Vec<String> = fs::read_dir(root).map_err(fail)?.flatten().filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|id| is_id(id)).collect();
        ids.sort();
        let mut all: Vec<Open> = ids.into_iter().filter_map(|id| l.take_in(id)).collect();
        l.sort_out(&mut all.iter_mut().collect::<Vec<_>>());
        for o in all {
            l.show(o);
        }
        l.sweep(&root.join("exports"));
        Ok(l)
    }

    /// Lists a book that was read, or not if it was thrown away last time, when the app ended
    /// before it could go.
    fn show(&self, o: Open) {
        let (id, made) = (o.book.id.clone(), o.made);
        if self.dir(&id).join(BIN).exists() {
            return lock(&self.bin).push(o);
        }
        self.resume(o);
        let _ = self.save(&id, made);
    }

    /// Reads one book from disk. One that cannot be read is noted.
    fn take_in(&self, id: String) -> Option<Open> {
        let d = self.dir(&id);
        let file = d.join("book.json");
        let (at, text) = (stamp(&file), fs::read(&file));
        let book = match &text {
            Ok(b) => Book::read(b).filter(|b| b.id == id),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                // Without the file, the photos still make a book.
                if !self.found(&id).raw.iter().any(|f| f.ends_with(".jpg")) {
                    return None;
                }
                Some(self.salvaged(&id, b""))
            }
            Err(_) => None,
        };
        let Some(book) = book else {
            lock(&self.broken).push(id);
            return None;
        };
        for d in ["raw", "pages", "removed"] {
            let _ = fs::create_dir_all(self.dir(&id).join(d));
            self.sweep(&self.dir(&id).join(d));
        }
        Some(Open::new(book, at, hash(&text.unwrap_or_default())))
    }

    /// The photos that are in the folders of a book.
    fn found(&self, book: &str) -> Found {
        let names = |d: &str| fs::read_dir(self.dir(book).join(d)).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.ends_with(".jpg") && is_id(whose(n))).collect();
        Found { raw: names("raw"), removed: names("removed") }
    }

    /// Whatever the app was at when it ended, and whatever the disk had no room for: has each photo
    /// be in one book, enters those that no book knows, and puts files where they belong. `proofs.rs`
    /// has it end at every step of all that changes books.
    fn sort_out(&self, all: &mut [&mut Open]) {
        let look = |all: &[&mut Open]| -> Vec<Found> { all.iter().map(|o| self.found(&o.book.id)).collect() };
        let unsure: BTreeSet<String> = lock(&self.broken).iter().map(|id| self.found(id)).flat_map(|f| f.raw.into_iter().chain(f.removed)).collect();
        let mut changed = one_place(&mut all.iter_mut().map(|o| &mut o.book).collect::<Vec<_>>());
        // Those that an undo knows belong to no page now.
        for o in all.iter() {
            o.gone.keys().filter(|id| o.book.holds(id) != Some(true)).for_each(|id| drop(self.put_away(&o.book.id, id)));
        }
        let mut found = look(all);
        let new = unknown(&all.iter().map(|o| &o.book).collect::<Vec<_>>(), &found, &unsure);
        for (k, id) in new {
            changed[k] |= self.adopt(&mut all[k].book, id);
        }
        let mut tidy = BTreeSet::new();
        let place = |(k, out): (usize, bool), file: &str| self.dir(&all[k].book.id).join(if out { "removed" } else { "raw" }).join(file);
        let books: Vec<&Book> = all.iter().map(|o| &o.book).collect();
        // Where one is to go, another one may be that has to go first.
        for _ in 0..3 {
            for s in strays(&books, &found, &unsure) {
                let is = place(s.is, &s.file);
                let size = |p: &Path| fs::metadata(p).map(|m| m.len()).ok();
                let _ = match s.twin.map(|t| place(t, &s.file)) {
                    None => rename(&is, &place(s.to, &s.file)),
                    Some(t) if size(&t) == size(&is) => delete(&is),
                    Some(_) => Ok(()),
                };
                tidy.insert(s.is.0);
            }
            found = books.iter().map(|b| self.found(&b.id)).collect();
        }
        for (k, o) in all.iter_mut().enumerate() {
            o.made += changed[k] as u64;
            for f in fs::read_dir(self.dir(&o.book.id).join("raw")).into_iter().flatten().flatten().filter(|f| f.path().extension().is_some_and(|e| e == PLACE)) {
                if !changed[k] {
                    let _ = delete(&f.path()); // the book itself knows by now
                }
            }
            if tidy.contains(&k) && !self.held(&o.book.id) {
                self.clear(&o.book, &[]);
            }
        }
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
        let mut b = Book::salvage(text, id, t.rfc3339(), title);
        let files = self.found(id);
        for file in files.removed.iter().filter(|f| f.strip_suffix(".jpg") == Some(whose(f)) && b.holds(whose(f)).is_none()).collect::<Vec<_>>() {
            // Names start with the time, so this is where it was at first.
            let after = files.raw.range(..file.clone()).next_back().map(|f| whose(f));
            if let Some(shot) = self.photo(id, "removed", whose(file)) {
                b.rearrange(|b, all| {
                    all.insert(after.and_then(|a| all.iter().position(|id| id == a)).map_or(0, |i| i + 1), shot.id.clone());
                    b.removed.push(Removed { place: 0, undone: false, shot });
                });
            }
        }
        b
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
        let _one = lock(&self.moving);
        if let Some(mut o) = self.take_in(id.into()) {
            {
                let mut books = lock(&self.books);
                self.sort_out(&mut books.values_mut().chain([&mut o]).collect::<Vec<_>>());
            }
            self.show(o);
        }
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

    /// A capture made from the photo in this folder of a book.
    fn photo(&self, book: &str, folder: &str, id: &str) -> Option<Shot> {
        let dir = self.dir(book).join(folder);
        let file = dir.join(format!("{id}.jpg"));
        let head = File::open(&file).and_then(|f| { let mut b = Vec::new(); f.take(1 << 18).read_to_end(&mut b).map(|_| b) }).unwrap_or_default();
        let (w, h) = jpeg::size(&head).ok()?;
        let at = fs::metadata(&file).and_then(|m| m.modified()).unwrap_or_else(|_| SystemTime::now());
        let laser = dir.join(format!("{id}.laser.jpg")).exists();
        Some(Shot::new(id.into(), sys::local(at).rfc3339(), dpi_of(&head, w.max(h), laser), laser))
    }

    /// Adds a photo that is on disk but was never entered, because the app ended, the disk was full
    /// or another program had changed the book.
    fn adopt(&self, book: &mut Book, id: String) -> bool {
        let Some(shot) = self.photo(&book.id, "raw", &id) else { return false };
        let at = fs::read_to_string(self.raw_path(&book.id, &id).with_extension(PLACE)).unwrap_or_default();
        match Place::read(&at) {
            Place::End => {
                // Names start with the time, so this is where it would have been.
                let i = book.shots.iter().rfind(|s| s.id < id).and_then(|s| book.place(&s.id)).map_or(0, |i| i + 1);
                book.insert(i, shot);
            }
            place => drop(book.enter(shot, place)),
        }
        true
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
        self.catch_up();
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
    /// What the disk refuses stays as it is in the app, and is tried again.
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
        let mut books = lock(&self.books);
        let Some(mut o) = books.remove(id) else { return r.map(|_| ()) };
        o.writing = false;
        o.why.clear();
        match &r {
            Ok(now) => {
                ((o.stamp, o.text), o.saved) = (*now, all);
                // What moved here is on the disk, so where it was needs no note of it any more.
                if o.made == all {
                    for from in books.values_mut().filter(|b| b.book.sent.iter().any(|r| o.book.holds(&r.shot.id).is_some())) {
                        from.book.arrived(|id| o.book.holds(id).is_some());
                        from.made += 1;
                    }
                }
            }
            Err(e) => {
                o.why.clone_from(&e.msg);
                lock(&self.jobs).again = Some(Instant::now() + AGAIN);
                self.wake.notify_all();
            }
        }
        books.insert(id.into(), o);
        r.map(|_| ())
    }

    /// Saves what could not be saved before. When all is, files are put where they belong.
    pub fn catch_up(&self) {
        let _one = lock(&self.moving);
        let late = || lock(&self.books).iter().filter(|(_, o)| o.saved < o.made).map(|(id, _)| id.clone()).collect::<Vec<_>>();
        // One that is saved may tell another one so.
        for _ in 0..2 {
            late().iter().for_each(|id| drop(self.save(id, u64::MAX)));
        }
        if late().is_empty() {
            let mut books = lock(&self.books);
            let mut bin = lock(&self.bin);
            self.sort_out(&mut books.values_mut().chain(bin.iter_mut()).collect::<Vec<_>>());
            books.values().for_each(|o| self.reader.later(self, leaves(&o.book)));
        }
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
        let q = lock(&self.jobs);
        q.list.is_empty() && q.now.is_empty()
    }

    /// Whether something would be lost if the app ended now.
    pub fn unsaved(&self) -> bool {
        lock(&self.books).values().any(|o| o.saved < o.made && !o.why.is_empty())
    }

    pub fn create(&self, title: &str) -> Res<Book> {
        self.create_with(title, Options::default())
    }
    fn create_with(&self, title: &str, options: Options) -> Res<Book> {
        let now = sys::now();
        let title = title.trim();
        let title = if title.is_empty() { now.minute() } else { title.to_string() };
        let book = Book { id: new_id(), title, created: now.rfc3339(), options, more: Vec::new(), shots: Vec::new(), removed: Vec::new(), sent: Vec::new(), extra: Vec::new() };
        let mut o = Open::new(book.clone(), None, 0);
        let text = o.book.write().write(true);
        let write = || {
            for d in ["raw", "pages", "removed"] {
                fs::create_dir_all(self.dir(&book.id).join(d))?;
            }
            self.write(&book.id, &text)
        };
        (o.stamp, o.text) = write().inspect_err(|_| drop(fs::remove_dir_all(self.dir(&book.id))))?;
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
    /// If the disk refuses, the change holds all the same, and `trouble` says so until it is saved.
    fn edit<T>(&self, id: &str, f: impl FnOnce(&mut Open) -> Res<T>) -> Res<T> {
        self.edit_then(id, f, |_| ())
    }

    /// `edit` that goes on with `next` as soon as the change is in place.
    fn edit_then<T>(&self, id: &str, f: impl FnOnce(&mut Open) -> Res<T>, next: impl FnOnce(&T)) -> Res<T> {
        let (r, made) = {
            let mut books = lock(&self.books);
            let mut new = match self.copy(&books, id) {
                Ok(new) => new,
                Err(e) => {
                    if let Some(o) = books.get_mut(id) {
                        o.why.clone_from(&e.msg);
                    }
                    drop(books);
                    self.changes.bump();
                    return Err(e);
                }
            };
            let (r, made) = (f(&mut new)?, new.made);
            books.insert(id.into(), new);
            (r, made)
        };
        self.changes.bump();
        next(&r);
        let _ = self.save(id, made);
        Ok(r)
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

    /// A copy of a book to be changed and put in its place.
    fn copy(&self, books: &HashMap<String, Open>, id: &str) -> Res<Open> {
        let o = books.get(id).ok_or_else(Fail::not_found)?;
        self.same(o)?;
        Ok(Open { book: o.book.clone(), gone: o.gone.clone(), made: o.made + 1, why: o.why.clone(), ..*o })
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
        self.add_named("", book, jpg, place, scanned, wait)
    }

    /// The same with the name of the file it comes from
    pub fn add_named(&self, name: &str, book: &str, jpg: &[u8], place: Place, scanned: bool, wait: Duration) -> Res<Added> {
        let (w, h) = jpeg::size(jpg).map_err(Fail::bad)?;
        self.snapshot(book)?;
        let mut s = Shot::new(new_id(), sys::now().rfc3339(), dpi_of(jpg, w.max(h), scanned), false);
        s.name = name.chars().take(255).collect();
        let id = s.id.clone();
        let raw = self.raw_path(book, &id);
        let note = raw.with_extension(PLACE);
        let _one = lock(&self.moving);
        if let Some(at) = place.write() {
            let _ = write_atomic(&note, at.as_bytes());
        }
        write_atomic(&raw, jpg).inspect_err(|_| drop(delete(&note)))?;
        let (mut old, mut lost, mut kept) = (None, false, Ok(()));
        let enter = |o: &mut Open| {
            let was;
            (was, lost) = o.book.enter(s, place);
            if let Some((at, shot)) = was {
                old = Some(shot.id.clone());
                o.gone.insert(shot.id.clone(), Gone { at, shot, by: id.clone() });
            }
            Ok(())
        };
        // Its pages are made while the photo goes to the disk, which comes before the book.
        let entered = self.edit_then(book, enter, |_| {
            self.enqueue(book, &id, 0, Wish::New, wait);
            kept = sys::sync(&raw);
        });
        if let (Err(_), false) = (&entered, scanned) {
            // Whoever imports it still has it, and will do so again.
            let _ = (delete(&raw), delete(&note));
            return Err(entered.unwrap_err());
        }
        if let Some(old) = &old {
            self.retire(book, &[old]);
        }
        let saved = entered.and_then(|_| self.saved(book));
        if saved.is_ok() {
            let _ = delete(&note);
        }
        Ok(Added { was: old, lost, id, saved: saved.and(kept.map_err(Fail::from)) })
    }

    /// Whether the disk has all changes of a book.
    fn saved(&self, book: &str) -> Res<()> {
        match lock(&self.books).get(book) {
            Some(o) if o.saved < o.made && !o.why.is_empty() => Err(Fail { code: 500, msg: o.why.clone() }),
            _ => Ok(()),
        }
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

    /// Moves the originals of captures to the book's "removed" folder; nothing is destroyed. If the
    /// app ends before the book is saved, or half way, the next start puts them where that says.
    fn retire(&self, book: &str, shots: &[&str]) {
        shots.iter().for_each(|s| drop(self.put_away(book, s)));
        self.tidy(book, shots);
    }
    fn put_away(&self, book: &str, shot: &str) -> io::Result<()> {
        let d = self.dir(book);
        let go = |n: String| if d.join("raw").join(&n).exists() { rename(&d.join("raw").join(&n), &d.join("removed").join(&n)) } else { Ok(()) };
        [format!("{shot}.jpg"), format!("{shot}.laser.jpg")].map(go).into_iter().collect()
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
        if let Ok(b) = self.snapshot(book) {
            self.clear(&b, shots);
        }
    }
    fn clear(&self, b: &Book, shots: &[&str]) {
        let shots: BTreeSet<&str> = shots.iter().copied().collect();
        for e in fs::read_dir(self.dir(&b.id).join("pages")).into_iter().flatten().flatten() {
            let n = e.file_name().to_string_lossy().into_owned();
            let Some((shot, r)) = n.split_once("_r") else { continue };
            let Some(rev) = r.split('_').next().and_then(|r| r.parse::<i64>().ok()) else { continue };
            if (shots.is_empty() || shots.contains(shot)) && unused(b, shot, rev) {
                let _ = delete(&e.path());
            }
        }
    }

    /// Takes captures out of a book. One taken again meanwhile goes in its stead, and one that is
    /// gone is left out. `undone` says that this takes back their capture. Returns those that went.
    pub fn remove(&self, book: &str, shots: &[String], undone: bool) -> Res<Vec<String>> {
        let _one = lock(&self.moving);
        let take = |o: &mut Open| {
            let went: Vec<String> = shots.iter().filter_map(|s| o.book.now(s).map(|i| o.book.take_out(i, undone))).collect();
            if went.is_empty() { Err(Fail::not_found()) } else { Ok(went) }
        };
        self.edit_then(book, take, |went| self.retire(book, &went.iter().map(String::as_str).collect::<Vec<_>>()))
    }

    /// Brings back captures that were removed, or replaced since the app started, named in the
    /// order they went. One that took the place of another goes in turn, and can be brought back
    /// just the same.
    pub fn restore(&self, book: &str, shots: &[String]) -> Res<()> {
        let _one = lock(&self.moving);
        let (mut out, mut failed) = (Vec::new(), None);
        self.edit_and_run(book, Wish::Changed, |o, run| {
            for shot in shots.iter().rev() {
                if o.book.find(shot).is_some() {
                    continue; // somebody was faster
                }
                // One whose photo cannot be had must not keep the others from coming back.
                let d = self.dir(book);
                let back = |n: String| match d.join("raw").join(&n) {
                    there if there.exists() => Ok(()), // it could not be put away
                    there => rename(&d.join("removed").join(&n), &there),
                };
                let taken = o.book.removed.iter().position(|r| r.shot.id == *shot);
                let known = taken.is_some() || o.gone.contains_key(shot);
                let laser = format!("{shot}.laser.jpg"); // not all have one
                let all = || back(format!("{shot}.jpg")).and_then(|_| if d.join("removed").join(&laser).exists() { back(laser.clone()) } else { Ok(()) });
                if let Err(e) = if known { all().map_err(Fail::from) } else { Err(Fail::not_found()) } {
                    if known {
                        let _ = self.put_away(book, shot); // both of them or none
                    }
                    if ["raw", "removed"].iter().any(|f| d.join(f).join(format!("{shot}.jpg")).exists()) {
                        failed = Some(e);
                    } else {
                        // Somebody emptied the folder, so it is gone for good.
                        failed = Some(Fail { code: 404, ..e });
                        o.book.rearrange(|b, _| b.removed.retain(|r| r.shot.id != *shot));
                    }
                    continue;
                }
                let mut again = |s: &mut Shot| {
                    if !self.complete(book, s) {
                        s.made = -1; // its pages were deleted when it went
                    }
                    s.redo();
                    run.push((s.id.clone(), s.rev));
                };
                if let Some(k) = taken {
                    let i = o.book.put_back(k);
                    again(&mut o.book.shots[i]);
                    continue;
                }
                let Some(Gone { at, shot: mut s, by }) = o.gone.remove(shot) else { continue };
                // Nothing in the saved book will name the one that goes now, so its photo has to be
                // away before that. If it stays, so does everything.
                if o.book.find(&by).is_some() {
                    if let Err(e) = self.put_away(book, &by) {
                        for n in ["", ".laser"] {
                            let _ = back(format!("{by}{n}.jpg"));
                        }
                        let _ = self.put_away(book, shot);
                        failed = Some(e.into());
                        o.gone.insert(shot.clone(), Gone { at, shot: s, by });
                        continue;
                    }
                }
                again(&mut s);
                match o.book.find(&by) {
                    Some(i) => {
                        let newer = o.book.replace(i, s);
                        out.push(newer.id.clone());
                        o.gone.insert(newer.id.clone(), Gone { at: i, shot: newer, by: shot.clone() });
                    }
                    None => {
                        let i = o.book.place(&by).or_else(|| o.book.place(&o.book.shots.get(at)?.id));
                        o.book.insert(i.unwrap_or(usize::MAX), s);
                    }
                }
            }
            Ok(())
        })?;
        if !out.is_empty() {
            self.tidy(book, &out.iter().map(String::as_str).collect::<Vec<_>>());
        }
        failed.map_or(Ok(()), Err)
    }

    /// Moves captures to another book, or to a new one if `to` is empty. They keep the look they
    /// have. One taken again meanwhile goes in its stead, and one that is gone is left out. `order`
    /// is what the other book is to look like afterwards, for an undo; else they come last.
    pub fn transfer(&self, from: &str, shots: &[String], to: &str, title: &str, order: &[String]) -> Res<Moved> {
        let _one = lock(&self.moving);
        let b = self.snapshot(from)?;
        if from == to || !shots.iter().any(|s| b.now(s).is_some()) {
            return Err(Fail::not_found());
        }
        let new = to.is_empty();
        let to = if new { self.create_with(title, b.options.clone())?.id } else { self.snapshot(to)?.id };
        // Whoever marks one of them just now has it go as marked.
        let r = loop {
            match self.carry(from, shots, &to, order) {
                Ok(None) => continue,
                Ok(Some(moved)) => break Ok(moved),
                Err(e) => break Err(e),
            }
        };
        if new && r.is_err() {
            let _ = self.discard(&to, true);
        }
        r
    }

    /// Carries out one attempt of `transfer`. Returns nothing if somebody changed one of them.
    fn carry(&self, from: &str, shots: &[String], to: &str, order: &[String]) -> Res<Option<Moved>> {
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
        let undo = || copied.iter().for_each(|f| drop(delete(f)));
        for f in files.iter().chain(&stay) {
            let (a, b) = (src.join(f), dst.join(f));
            if a.exists() {
                also(&a, &b).inspect_err(|_| undo())?;
            }
        }
        for d in ["raw", "removed", "pages"] {
            let _ = File::open(dst.join(d)).and_then(|d| d.sync_all());
        }
        // They leave one book and enter the other in one step, which others see before or after.
        let mut busy = Vec::new();
        let (made, was) = {
            let mut books = lock(&self.books);
            let both = self.copy(&books, from).and_then(|a| Ok((a, self.copy(&books, to)?)));
            let (mut a, mut b) = both.inspect_err(|_| undo())?;
            let was = a.book.order();
            if !carry(&mut a.book, &mut b.book, &seen, order) {
                undo();
                return Ok(None);
            }
            let made = (a.made, b.made);
            busy.extend(b.book.shots.iter().filter(|s| s.status == Status::Queued && shots.contains(&s.id)).map(|s| (s.id.clone(), s.rev)));
            books.insert(from.into(), a);
            books.insert(to.into(), b);
            (made, was)
        };
        busy.iter().for_each(|(s, rev)| self.enqueue(to, s, *rev, Wish::Changed, Duration::ZERO));
        self.changes.bump();
        // If one of them cannot be saved now, the files go when it is.
        if self.save(to, made.1).is_ok() & self.save(from, made.0).is_ok() {
            files.iter().filter(|f| *f != Path::new(CALIBRATION) && !f.starts_with("pages")).map(|f| src.join(f)).filter(|f| f.exists()).for_each(|f| drop(delete(&f)));
        }
        self.tidy(from, &shots.iter().map(String::as_str).collect::<Vec<_>>()); // also what was read since
        self.reader.later(self, leaves(&self.snapshot(to)?).filter(|p| shots.contains(&p.shot)));
        Ok(Some(Moved { to: to.into(), shots, pages: seen.iter().map(|s| s.pages.len().max(1)).sum(), order: was }))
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
        lock(&self.bin).iter().rev().filter(|o| !o.book.shots.is_empty() || !o.book.removed.is_empty()).map(|o| (o.book.id.clone(), o.book.title.clone())).collect()
    }

    /// Brings back a book from `discard`.
    pub fn unbin(&self, book: &str) -> Res<()> {
        let o = {
            let mut bin = lock(&self.bin);
            let i = bin.iter().position(|o| o.book.id == book).ok_or_else(Fail::not_found)?;
            delete(&self.dir(book).join(BIN))?;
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
            if delete(&d.join(BIN)).is_ok() {
                if let Err(e) = if bare { fs::remove_dir_all(&d).map_err(|e| e.to_string()) } else { put(&d) } {
                    eprintln!("flatspread: {}: {e}", d.display());
                }
            }
        }
    }

    /// Puts the captures in the order of `ids`. Those it does not name are newer, and come last.
    pub fn arrange(&self, book: &str, ids: &[String]) -> Res<()> {
        self.edit(book, |o| Ok(o.book.arrange(ids)))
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

    /// Decides whether the pages at these places of captures are left out of exports, and notes what
    /// about captures is `fine`; see `accept`.
    /// Returns what held before for each of the captures, which `unmark` takes to undo it.
    pub fn mark(&self, book: &str, pages: &[(String, String)], out: bool, fine: &[(String, String)]) -> Res<Vec<Marks>> {
        self.edit(book, |o| {
            let mut was: Vec<Marks> = Vec::new();
            for ((shot, what), seen) in pages.iter().map(|p| (p, false)).chain(fine.iter().map(|f| (f, true))) {
                let Some(i) = o.book.now(shot) else { continue };
                let s = &mut o.book.shots[i];
                if !was.iter().any(|w| w.shot == s.id) {
                    was.push(Marks { shot: s.id.clone(), out: s.out.clone(), fine: s.fine.clone() });
                }
                if seen {
                    accept(&mut s.fine, what);
                } else {
                    decide(&mut s.out, what, out);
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
            if q.again.take_if(|t| *t <= Instant::now()).is_some() {
                drop(q);
                self.catch_up();
                q = lock(&self.jobs);
                continue;
            }
            // The same time below, or what gets due in between would wait for ever.
            let now = Instant::now();
            if let Some(j) = q.next(now) {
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
            q = match q.look(now) {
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
        let Some(mut o) = options else {
            // Removed or superseded while waiting. There may be nothing left that needs room.
            let mut q = lock(&self.jobs);
            if !q.list.iter().any(|n| n.book == j.book) && q.stuck.remove(&j.book).is_some() {
                self.changes.bump();
            }
            return false;
        };
        if let Err(why) = self.ready(j) {
            self.put_off(j, why);
            return false;
        }
        o.normalize();
        self.crashes(&j.book, &j.shot, 1);
        let r = catch_unwind(AssertUnwindSafe(|| self.process(j, &o))).unwrap_or_else(|e| {
            let why = e.downcast_ref::<String>().map(|s| s.as_str()).or(e.downcast_ref::<&str>().copied()).unwrap_or("unknown");
            Err(Why::Photo(format!("processing failed: {why}")))
        });
        self.crashes(&j.book, &j.shot, -1);
        let sweep = || {
            for e in fs::read_dir(self.dir(&j.book).join("pages")).into_iter().flatten().flatten() {
                if e.file_name().to_string_lossy().starts_with(&format!("{}_r{}_", j.shot, j.rev)) {
                    let _ = delete(&e.path());
                }
            }
        };
        let r = match r {
            Ok(r) => Ok(r),
            Err(Why::Photo(e)) => Err(e),
            Err(Why::Disk(e)) => {
                sweep();
                self.put_off(j, e);
                return true;
            }
        };
        let blurred = r.as_ref().is_ok_and(|(p, ..)| p.iter().any(|p| p.blurred || p.torn));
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
            // Failed or superseded meanwhile: these pages will never be shown.
            Ok(false) => sweep(),
            // The book was thrown away. If it is brought back, they are made again.
            Err(e) if e.code == 404 => {
                sweep();
                return true;
            }
            // Another program is at the book.
            Err(e) => {
                sweep();
                self.put_off(j, e.msg);
                return true;
            }
        }
        if lock(&self.jobs).stuck.remove(&j.book).is_some() {
            self.wake.notify_all();
            self.changes.bump();
        }
        let f = lock(&self.done).clone();
        if let Some(f) = f {
            f(&j.book, &j.shot, blurred);
        }
        true
    }

    /// Whether the pages of a capture can be entered into its book, and if there was no room for
    /// others before, whether there is now.
    fn ready(&self, j: &Job) -> Result<(), String> {
        lock(&self.books).get(&j.book).map_or(Ok(()), |o| self.same(o)).map_err(|e| e.msg)?;
        if lock(&self.jobs).stuck.contains_key(&j.book) {
            let p = self.dir(&j.book).join("pages").join("room");
            write_atomic(&p, &vec![1; 8 << 20]).and_then(|_| delete(&p)).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Tries a capture again later, and until then no other one of that book.
    fn put_off(&self, j: &Job, why: String) {
        let mut q = lock(&self.jobs);
        q.stuck.insert(j.book.clone(), (Instant::now() + AGAIN, why));
        q.list.push_back(j.clone());
        drop(q);
        self.changes.bump();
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
            under.iter().take(OLDER).nth(k).and_then(|s| Some((get(format!("{s}.jpg"))?, get(format!("{s}.laser.jpg")))))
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

    fn process(&self, j: &Job, o: &Options) -> Result<(Vec<PageInfo>, i64, Option<f64>), Why> {
        let (pages, ms) = self.make(j, o).map_err(Why::Photo)?;
        let dpi = pages.iter().find_map(|p| p.dpi);
        for r in par::map(pages.len(), |i| self.store(j, i, &pages[i])) {
            r?;
        }
        let own = |p: &Page| Some(color_name(o.of(p.side).color)).filter(|c| *c != color_name(o.color)).unwrap_or_default().to_string();
        let info = |p: Page| PageInfo { mode: own(&p), side: p.side.code().into(), w: p.w as i64, h: p.h as i64, finger: p.finger, covered: p.covered, blurred: p.blurred, glare: p.glare, torn: p.torn, cut: p.cut, laser: p.laser, ..Default::default() };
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
    fn store(&self, j: &Job, i: usize, p: &Page) -> Result<(), Why> {
        let put = |ext: &str, b: &[u8]| write_atomic(&self.page_path(&j.book, &j.shot, j.rev, i, ext), b).map_err(|e| Why::Disk(e.to_string()));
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
        self.snapshot(book).is_ok_and(|b| b.shots.iter().any(|s| s.id == shot && s.pages.iter().any(|p| p.torn)))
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
        for s in &b.shots {
            if s.status != Status::Done && s.made < 0 {
                names.extend([(&s.id, 0), (&s.id, 1)]); // nobody knows yet how many there are
                pages.extend([(true, None), (true, None)]);
                continue;
            }
            for (page, p) in s.pages.iter().enumerate() {
                let leaf = Leaf { book: b.id.clone(), shot: s.id.clone(), rev: s.made, page };
                if !seen.contains_key(&leaf) {
                    if let Some(t) = fs::read(reader::file(self, &leaf)).ok().and_then(|b| text::read(&b)) {
                        let on_side = turned(&b.options, s, p) != 0;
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
        let shots: HashMap<&str, &Shot> = b.shots.iter().map(|s| (s.id.as_str(), s)).collect();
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
    b.shots.iter().filter(|s| s.status == Status::Done).flat_map(move |s| s.pages.iter().enumerate().filter(|(_, p)| !p.hidden).map(move |(i, _)| of(s, i)))
}

fn map_text(p: &Page) -> Vec<u8> {
    let v: Vec<String> = p.map.iter().flat_map(|p| [p.x, p.y]).map(|v| format!("{v:.4}")).collect();
    format!("[{}]", v.join(",")).into_bytes()
}

/// How far somebody turned a page.
fn turned(book: &Options, s: &Shot, p: &PageInfo) -> i64 {
    let side = [Side::Left, Side::Right].into_iter().find(|k| k.code() == p.side).unwrap_or(Side::Single);
    s.over.as_ref().unwrap_or(book).of(side).turn
}

/// How many dots of the pages of a capture make an inch of paper. Where a photo does not say, its
/// pages are taken to be as high as the others of the book, whatever camera took them.
fn dots(b: &Book) -> impl Fn(&Shot) -> f64 {
    let options = b.options.clone();
    let high = move |s: &Shot| {
        s.pages.first().map_or(0.0, |p| (if turned(&options, s, p) % 180 == 0 { p.h } else { p.w }) as f64)
    };
    let made = |said: bool| b.shots.iter().filter(move |s| s.status == Status::Done && (s.dpi > 0.0) == said && !s.pages.is_empty());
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

    /// The photo just taken goes first, none is worked on twice at once, and what may bring the
    /// program down is worked on alone.
    #[test]
    fn order_of_work() {
        let job = |shot: &str, wish, wait| Job { book: "b".into(), shot: shot.into(), rev: 0, wish, from: Instant::now() + Duration::from_secs(wait) };
        let mut j = Jobs { list: [job("old", Wish::Old, 0), job("bad", Wish::Alone, 0), job("set", Wish::Changed, 0), job("new", Wish::New, 0), job("new", Wish::New, 0), job("late", Wish::New, 60)].into(), ..Jobs::default() };
        let mut next = |done: &str| {
            j.now.retain(|n| n.shot != done);
            j.next(Instant::now()).map(|n| n.shot)
        };
        assert_eq!(next("").as_deref(), Some("new"));
        assert_eq!(next("").as_deref(), Some("set"));
        assert_eq!(next("set").as_deref(), Some("old"), "the other `new` has to wait");
        assert_eq!(next("new").as_deref(), Some("new"));
        assert_eq!(next("old"), None, "`bad` has to wait for all others");
        assert_eq!(next("new").as_deref(), Some("bad"));
        j.list.push_back(job("more", Wish::New, 0));
        assert!(j.next(Instant::now()).is_none(), "nothing else beside `bad`");
        j.now.clear();
        assert_eq!(j.next(Instant::now()).map(|n| n.shot).as_deref(), Some("more"));
        assert!(j.next(Instant::now()).is_none() && j.list.len() == 1, "`late` is not due");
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
                let job = |shot: &str, wish, from| Job { book: shot.into(), shot: shot.into(), rev: 0, wish, from };
                let mut j = Jobs { list: [job("a", kind, time(0)), job("b", Wish::Old, time(1))].into(), ..Jobs::default() };
                j.now.extend(busy.map(|b| job(b, Wish::Old, now)));
                j.stuck.extend([("a".into(), (time(2), String::new())), ("b".into(), (time(3), String::new()))]);
                assert!(j.next(now).is_some() || !j.now.is_empty() || j.look(now).is_some(), "{all} {busy:?}");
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
