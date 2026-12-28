//! Has finished pages read in the background, and keeps the text next to them.

use super::book::Status;
use super::library::Library;
use crate::sys::{self, lock};
use crate::text;
use std::collections::{HashSet, VecDeque};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};

/// Reading costs next to nothing where a neural processor does it. Elsewhere it waits until the
/// text is needed.
const EAGER: bool = cfg!(target_os = "macos");
/// How long the models stay loaded with nothing to do.
const IDLE: Duration = Duration::from_secs(20);
/// Loading takes longest the first time, when macOS prepares the models for its processors.
const LOADING: Duration = Duration::from_secs(240);
const READING: Duration = Duration::from_secs(90);
/// Pages handed over at a time, so that searching and reading overlap.
const AHEAD: usize = 3;

pub const EXT: &str = ".text.json";

#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Leaf {
    pub book: String,
    pub shot: String,
    pub rev: i64,
    pub page: usize,
}

/// Where the models are, and how to start the process that uses them.
pub struct Setup {
    pub program: PathBuf,
    pub models: PathBuf,
}

#[derive(Default)]
struct State {
    list: VecDeque<Leaf>, // the first ones may be in work already
    failed: HashSet<Leaf>,
    broken: bool, // nothing can be read at all
    closed: bool,
}

impl State {
    /// Somebody waits for these. They go before all others but those already handed over.
    fn first(&mut self, pages: &HashSet<&Leaf>) {
        let at = self.list.len().min(AHEAD);
        let (mine, others): (Vec<_>, Vec<_>) = self.list.split_off(at).into_iter().partition(|p| pages.contains(p));
        self.list.extend(mine.into_iter().chain(others));
    }
}

#[derive(Default)]
pub struct Reader {
    setup: Option<Setup>,
    state: Mutex<State>,
    wake: Condvar,
}

impl Reader {
    pub fn new(setup: Option<Setup>) -> Reader {
        Reader { setup, ..Default::default() }
    }

    fn on(&self, s: &State) -> bool {
        self.setup.is_some() && !s.broken && !s.closed
    }

    /// Notes finished pages, to be read when it suits.
    pub fn later(&self, l: &Library, new: impl IntoIterator<Item = Leaf>) {
        if EAGER {
            self.add(l, new);
        }
    }

    fn add(&self, l: &Library, new: impl IntoIterator<Item = Leaf>) {
        let mut s = lock(&self.state);
        if !self.on(&s) {
            return;
        }
        for p in new {
            if !s.failed.contains(&p) && !s.list.contains(&p) && !file(l, &p).exists() {
                s.list.push_back(p);
            }
        }
        self.wake.notify_all();
    }

    /// The pages of a book that are going to be read.
    pub fn queue(&self, book: &str) -> HashSet<Leaf> {
        let s = lock(&self.state);
        if self.on(&s) { s.list.iter().filter(|p| p.book == book).cloned().collect() } else { HashSet::new() }
    }

    /// Waits until these pages are read or cannot be, or until `stop`. `tell` hears how many are
    /// left.
    pub fn wait(&self, l: &Library, pages: &[Leaf], stop: &dyn Fn() -> bool, tell: &dyn Fn(usize)) {
        self.add(l, pages.iter().cloned());
        let pages: HashSet<&Leaf> = pages.iter().collect();
        let mut s = lock(&self.state);
        s.first(&pages);
        loop {
            let left = if self.on(&s) { s.list.iter().filter(|p| pages.contains(p)).count() } else { 0 };
            if left == 0 || stop() {
                return;
            }
            drop(s);
            tell(left);
            s = lock(&self.state);
            if stop() || self.on(&s) && s.list.iter().filter(|p| pages.contains(p)).count() != left {
                continue;
            }
            s = self.wake.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Has everybody who waits look again.
    pub fn look(&self) {
        drop(lock(&self.state));
        self.wake.notify_all();
    }

    pub fn close(&self) {
        lock(&self.state).closed = true;
        self.wake.notify_all();
    }

    /// Works until `close`. `changed` hears about every page.
    pub fn work(&self, l: &Library, changed: impl Fn()) {
        let Some(setup) = &self.setup else { return };
        let mut helper: Option<Helper> = None;
        let mut sent: VecDeque<Leaf> = VecDeque::new();
        let mut again: Option<Leaf> = None; // brought the helper down once
        loop {
            // Hand over what there is, then wait for one answer.
            let next: Vec<Leaf> = {
                let mut s = lock(&self.state);
                while s.list.is_empty() && self.on(&s) {
                    let (g, t) = self.wake.wait_timeout(s, IDLE).unwrap_or_else(|e| e.into_inner());
                    s = g;
                    if t.timed_out() && s.list.is_empty() {
                        helper = None; // gives back the memory of the models
                    }
                }
                if !self.on(&s) {
                    return;
                }
                // After a failure go one at a time, to tell which page it is.
                let most = if again.is_some() { 1 } else { AHEAD };
                s.list.iter().take(most).skip(sent.len()).cloned().collect()
            };
            if helper.is_none() {
                match Helper::start(setup, &|| lock(&self.state).closed) {
                    Ok(h) => helper = Some(h),
                    Err(e) => {
                        let mut s = lock(&self.state);
                        if s.closed {
                            return;
                        }
                        eprintln!("flatspread: reading text: {e}");
                        s.broken = true;
                        s.list.clear();
                        drop(s);
                        self.wake.notify_all();
                        return changed();
                    }
                }
            }
            let h = helper.as_mut().unwrap();
            for p in next {
                h.send(&l.page_path(&p.book, &p.shot, p.rev, p.page, ".jpg"));
                sent.push_back(p);
            }
            let Some(p) = sent.front().cloned() else { continue };
            let gone = match h.answer(READING, &|| lock(&self.state).closed) {
                Some(a) => {
                    if text::read(a.as_bytes()).is_none() {
                        lock(&self.state).failed.insert(p.clone());
                    } else if sys::write_atomic(&file(l, &p), a.as_bytes()).is_err() {
                        // No room: it is read when somebody needs it, or at the next start.
                    } else if !current(l, &p) {
                        let _ = std::fs::remove_file(file(l, &p)); // replaced meanwhile
                    }
                    true
                }
                None => {
                    (helper, sent) = (None, VecDeque::new());
                    let twice = again.as_ref() == Some(&p);
                    if twice {
                        lock(&self.state).failed.insert(p.clone());
                    } else {
                        again = Some(p.clone());
                    }
                    twice
                }
            };
            if gone {
                sent.pop_front();
                again = None;
                let mut s = lock(&self.state);
                if s.list.front() == Some(&p) {
                    s.list.pop_front();
                }
                drop(s);
                self.wake.notify_all();
                changed();
            }
        }
    }
}

pub fn file(l: &Library, p: &Leaf) -> PathBuf {
    l.page_path(&p.book, &p.shot, p.rev, p.page, EXT)
}

fn current(l: &Library, p: &Leaf) -> bool {
    l.held(&p.book) || l.snapshot(&p.book).is_ok_and(|b| b.shots.iter().any(|s| s.id == p.shot && s.made == p.rev && s.status == Status::Done))
}

struct Helper {
    child: Child,
    to: ChildStdin,
    from: Receiver<String>,
}

impl Helper {
    fn start(s: &Setup, stop: &dyn Fn() -> bool) -> Result<Helper, String> {
        let mut child = sys::command(&s.program).arg("-read-text").arg(&s.models).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        let (to, out) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
        let (tx, from) = channel();
        std::thread::spawn(move || {
            for l in BufReader::new(out).lines().map_while(Result::ok) {
                if tx.send(l).is_err() {
                    return;
                }
            }
        });
        let h = Helper { child, to, from };
        match h.answer(LOADING, stop).as_deref() {
            Some("{}") => Ok(h),
            Some(e) => Err(e.into()),
            None => Err("the text reader did not start".into()),
        }
    }
    fn send(&mut self, p: &Path) {
        let _ = writeln!(self.to, "{}", p.display()); // a dead helper shows in its answer
    }
    /// Waits for a line, but neither longer than `most` nor when the app wants to end.
    fn answer(&self, most: Duration, stop: &dyn Fn() -> bool) -> Option<String> {
        let end = Instant::now() + most;
        loop {
            match self.from.recv_timeout(Duration::from_millis(100)) {
                Ok(l) => return Some(l),
                Err(RecvTimeoutError::Timeout) if Instant::now() < end && !stop() => {}
                Err(_) => return None,
            }
        }
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Finds the models next to the program or where they are built.
pub fn setup() -> Option<Setup> {
    let program = std::env::current_exe().ok()?.canonicalize().ok()?;
    let near = program.parent()?;
    let models = ["../Resources/models", "models", "../../models", "/usr/share/flatspread/models"].iter().map(|p| near.join(p)).find(|p| p.join("det.mlmodelc").exists() || p.join("det.onnx").exists())?;
    Some(Setup { program, models })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An export does not wait for the text of all other books.
    #[test]
    fn what_somebody_waits_for_is_read_first() {
        let leaf = |book: &str, page| Leaf { book: book.into(), shot: "s".into(), rev: 0, page };
        let mut s = State { list: (0..9).map(|i| leaf("a", i)).chain([leaf("b", 0), leaf("b", 1)]).collect(), ..Default::default() };
        let mine = [leaf("a", 1), leaf("b", 1), leaf("b", 0), leaf("a", 7)];
        s.first(&mine.iter().collect());
        let order: Vec<_> = s.list.iter().map(|p| (p.book.as_str(), p.page)).collect();
        assert_eq!(order, [("a", 0), ("a", 1), ("a", 2), ("a", 7), ("b", 0), ("b", 1), ("a", 3), ("a", 4), ("a", 5), ("a", 6), ("a", 8)]);
        s.list.truncate(2);
        s.first(&mine.iter().collect());
        assert_eq!(s.list.len(), 2);
    }
}
