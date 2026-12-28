//! The few things the standard library lacks: local time, signals, randomness, durable files.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::UnsafeCell;
use std::ffi::{c_char, c_int, c_long, c_void};
use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

/// Locks even after a panic elsewhere: every critical section here leaves the data usable.
pub fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[repr(C)]
struct Tm {
    sec: c_int,
    min: c_int,
    hour: c_int,
    mday: c_int,
    mon: c_int,
    year: c_int,
    wday: c_int,
    yday: c_int,
    isdst: c_int,
    gmtoff: c_long,
    zone: *const c_char,
}

extern "C" {
    fn localtime_r(t: *const c_long, tm: *mut Tm) -> *mut Tm;
    fn pthread_sigmask(how: c_int, set: *const SigSet, old: *mut SigSet) -> c_int;
    fn sigemptyset(set: *mut SigSet) -> c_int;
    fn sigaddset(set: *mut SigSet, sig: c_int) -> c_int;
    fn signal(sig: c_int, handler: usize) -> usize;
    fn mmap(at: *mut c_void, n: usize, prot: c_int, flags: c_int, fd: c_int, off: i64) -> *mut c_void;
    fn munmap(at: *mut c_void, n: usize) -> c_int;
    fn sigwait(set: *const SigSet, sig: *mut c_int) -> c_int;
}

/// Maps large blocks directly and keeps some of the freed ones for the next: to get fresh memory
/// from the system takes ten times as long as to clear used memory. `release` gives it all back.
/// The system allocators would keep hundreds of megabytes for themselves, and that of newer
/// versions of macOS does not even give them back when asked to.
pub struct Alloc;

const LARGE: usize = 1 << 16;
const KEEP: usize = 96 << 20;

/// Freed blocks, the oldest first.
struct Kept {
    n: usize,
    sum: usize,
    of: [(usize, usize); 256],
}

struct Shelf {
    busy: AtomicBool,
    kept: UnsafeCell<Kept>,
}
// SAFETY: `with` lets in one thread at a time.
unsafe impl Sync for Shelf {}

static SHELF: Shelf = Shelf { busy: AtomicBool::new(false), kept: UnsafeCell::new(Kept { n: 0, sum: 0, of: [(0, 0); 256] }) };

impl Shelf {
    /// A lock of its own, as those of the library may allocate. Nothing in `f` may.
    fn with<R>(&self, f: impl FnOnce(&mut Kept) -> R) -> R {
        while self.busy.compare_exchange_weak(false, true, Ordering::Acquire, Ordering::Relaxed).is_err() {
            std::hint::spin_loop();
        }
        // SAFETY: `busy` was free and is ours now.
        let r = f(unsafe { &mut *self.kept.get() });
        self.busy.store(false, Ordering::Release);
        r
    }
}

impl Kept {
    fn take(&mut self, i: usize) -> (usize, usize) {
        let one = self.of[i];
        self.of.copy_within(i + 1..self.n, i);
        self.n -= 1;
        self.sum -= one.1;
        one
    }
}

/// Gives back all the memory kept for later.
pub fn release() {
    while let Some((p, n)) = SHELF.with(|k| (k.n > 0).then(|| k.take(0))) {
        // SAFETY: a block on the shelf belongs to nobody.
        unsafe { munmap(p as *mut c_void, n) };
    }
}

/// How much is mapped for a large block: sizes in steps of an eighth, so that one fits more often.
fn room(l: &Layout) -> Option<usize> {
    if l.size() < LARGE || l.align() > 4096 {
        return None;
    }
    l.size().checked_next_multiple_of((l.size().next_power_of_two() / 16).max(1 << 14))
}

/// A large block, and whether it was used before.
fn block(n: usize) -> (*mut u8, bool) {
    if let Some((p, _)) = SHELF.with(|k| (0..k.n).rev().find(|&i| k.of[i].1 == n).map(|i| k.take(i))) {
        return (p as *mut u8, true);
    }
    const READ_WRITE: c_int = 3;
    const PRIVATE_ANON: c_int = if cfg!(target_os = "macos") { 0x1002 } else { 0x22 };
    // SAFETY: a new map touches nothing that exists.
    let p = unsafe { mmap(std::ptr::null_mut(), n, READ_WRITE, PRIVATE_ANON, -1, 0) };
    (if p as isize == -1 { std::ptr::null_mut() } else { p as *mut u8 }, false)
}

// SAFETY: a block's layout alone decides which side made it, and fresh maps are zero.
unsafe impl GlobalAlloc for Alloc {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        room(&l).map_or_else(|| System.alloc(l), |n| block(n).0)
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        let Some(n) = room(&l) else { return System.alloc_zeroed(l) };
        let (p, used) = block(n);
        if used {
            p.write_bytes(0, l.size());
        }
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        let Some(n) = room(&l) else { return System.dealloc(p, l) };
        let own = (p as usize, n);
        loop {
            // What has waited longest makes room, back to the system.
            let out = SHELF.with(|k| {
                if n > KEEP {
                    return Some(own);
                }
                if k.n == k.of.len() || k.sum + n > KEEP {
                    return Some(k.take(0));
                }
                k.of[k.n] = own;
                k.n += 1;
                k.sum += n;
                None
            });
            let Some((q, m)) = out else { return };
            munmap(q as *mut c_void, m);
            if q == own.0 {
                return;
            }
        }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        let new = Layout::from_size_align_unchecked(n, l.align());
        let rooms = (room(&l), room(&new));
        if rooms == (None, None) {
            return System.realloc(p, l, n);
        }
        if rooms.0 == rooms.1 {
            return p;
        }
        let q = self.alloc(new);
        if !q.is_null() {
            std::ptr::copy_nonoverlapping(p, q, l.size().min(n));
            self.dealloc(p, l);
        }
        q
    }
}

/// Room for sigset_t on every supported system.
#[repr(C, align(8))]
struct SigSet([u64; 16]);

/// A local time.
pub struct Now {
    tm: Tm,
    nanos: u32,
}

pub fn now() -> Now {
    local(SystemTime::now())
}

pub fn local(t: SystemTime) -> Now {
    let d = t.duration_since(UNIX_EPOCH).unwrap_or_default();
    let t = d.as_secs() as c_long;
    // SAFETY: Tm matches struct tm of macOS and Linux, and all-zero is valid.
    let tm = unsafe {
        let mut tm = std::mem::zeroed();
        localtime_r(&t, &mut tm);
        tm
    };
    Now { tm, nanos: d.subsec_nanos() }
}

impl Now {
    /// 20260102-115028
    pub fn compact(&self) -> String {
        let t = &self.tm;
        format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.year + 1900, t.mon + 1, t.mday, t.hour, t.min, t.sec)
    }
    /// Millionths since the second began.
    pub fn micros(&self) -> u32 {
        self.nanos / 1000
    }
    /// 2026-01-02 11:50
    pub fn minute(&self) -> String {
        let t = &self.tm;
        format!("{:04}-{:02}-{:02} {:02}:{:02}", t.year + 1900, t.mon + 1, t.mday, t.hour, t.min)
    }
    /// 2026-01-02T11:50:28.442401-08:00
    pub fn rfc3339(&self) -> String {
        let t = &self.tm;
        let mut s = format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", t.year + 1900, t.mon + 1, t.mday, t.hour, t.min, t.sec);
        let frac = format!("{:09}", self.nanos);
        let frac = frac.trim_end_matches('0');
        if !frac.is_empty() {
            s += &format!(".{frac}");
        }
        let o = t.gmtoff / 60;
        if o == 0 {
            return s + "Z";
        }
        s + &format!("{}{:02}:{:02}", if o < 0 { '-' } else { '+' }, o.abs() / 60, o.abs() % 60)
    }
}

/// The instant an RFC 3339 time stands for, in nanoseconds since 1970.
pub fn parse_time(s: &str) -> Option<i128> {
    let b = s.as_bytes();
    if !s.is_ascii() || b.len() < 20 || b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    let n = |r: std::ops::Range<usize>| s.get(r).filter(|t| t.bytes().all(|c| c.is_ascii_digit()))?.parse::<i64>().ok();
    let (y, m, d, h, mi, sec) = (n(0..4)?, n(5..7)?, n(8..10)?, n(11..13)?, n(14..16)?, n(17..19)?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || mi > 59 || sec > 59 {
        return None;
    }
    let mut i = 19;
    let mut nanos = 0;
    if b[i] == b'.' {
        let e = (i + 1..b.len()).find(|&k| !b[k].is_ascii_digit())?;
        nanos = format!("{:0<9.9}", &s[i + 1..e]).parse().ok()?;
        i = e;
    }
    let off = match b[i] {
        b'Z' if b.len() == i + 1 => 0,
        c @ (b'+' | b'-') if b.len() == i + 6 && b[i + 3] == b':' => (n(i + 1..i + 3)? * 60 + n(i + 4..i + 6)?) * if c == b'-' { -60 } else { 60 },
        _ => return None,
    };
    // Days since 1970, counting years from March.
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let days = 365 * y + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * m + 2) / 5 + d - 1 - 719468;
    Some((days * 86400 + h * 3600 + mi * 60 + sec - off) as i128 * 1_000_000_000 + nanos as i128)
}

/// Random bytes in hex; there is no safe fallback, so failure stops the program.
pub fn random_hex(n: usize) -> String {
    let mut b = vec![0u8; n];
    File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).expect("no random numbers");
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// Runs f once when the user or the system asks the program to stop. Asked again, it stops at
/// once. Call this before any thread starts, because threads inherit the signal mask.
pub fn on_quit(f: impl FnOnce() + Send + 'static) {
    const SIG_BLOCK: c_int = if cfg!(target_os = "macos") { 1 } else { 0 };
    let mut set = SigSet([0; 16]);
    // SAFETY: SigSet is large enough for sigset_t.
    unsafe {
        sigemptyset(&mut set);
        for sig in [2, 15] {
            signal(sig, 0); // SIGINT and SIGTERM, even where the shell chose to ignore them
            sigaddset(&mut set, sig);
        }
        pthread_sigmask(SIG_BLOCK, &set, std::ptr::null_mut());
    }
    std::thread::spawn(move || {
        let mut sig = 0;
        unsafe { sigwait(&set, &mut sig) };
        std::thread::spawn(f);
        unsafe { sigwait(&set, &mut sig) };
        std::process::exit(1);
    });
}

/// A command that can be interrupted: children would inherit what `on_quit` holds back.
pub fn command(program: impl AsRef<OsStr>) -> Command {
    const SIG_SETMASK: c_int = if cfg!(target_os = "macos") { 3 } else { 2 };
    let mut c = Command::new(program);
    // SAFETY: both calls are allowed between fork and exec.
    unsafe {
        c.pre_exec(|| {
            let mut none = SigSet([0; 16]);
            sigemptyset(&mut none);
            pthread_sigmask(SIG_SETMASK, &none, std::ptr::null_mut());
            Ok(())
        })
    };
    c
}

/// A path as part of an address.
#[cfg(any(test, not(target_os = "macos")))]
pub fn percent(b: &[u8]) -> String {
    b.iter().map(|&b| if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Replaces a file in one step.
pub fn write_atomic(path: &Path, b: &[u8]) -> io::Result<()> {
    replace(path, b, false)
}

/// write_atomic for things that cannot be made again: it survives a power cut.
pub fn write_durable(path: &Path, b: &[u8]) -> io::Result<()> {
    replace(path, b, true)?;
    sync_folder(path);
    Ok(())
}

/// Makes a file from write_atomic survive a power cut.
pub fn sync(path: &Path) -> io::Result<()> {
    settle(&File::open(path)?)?;
    sync_folder(path);
    Ok(())
}

fn sync_folder(path: &Path) {
    if fault::dry() {
        return;
    }
    if let Some(d) = path.parent().and_then(|d| File::open(d).ok()) {
        let _ = d.sync_all(); // not every file system can
    }
}

/// Puts a file's bytes on the disk before anything written later. On a Mac the sync of the folder
/// that follows empties the disk's own memory, once for both.
fn settle(f: &File) -> io::Result<()> {
    if fault::dry() {
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        use std::os::fd::AsRawFd;
        extern "C" {
            fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
        }
        const F_BARRIERFSYNC: c_int = 85;
        if unsafe { fcntl(f.as_raw_fd(), F_BARRIERFSYNC) } != -1 {
            return Ok(());
        }
    }
    f.sync_all()
}

/// `fs::rename`, `fs::remove_file`, and the start of anything that takes room, for what books are
/// made of. Tests can have the disk be full or the app end at any of them, see `fault`.
pub fn rename(a: &Path, b: &Path) -> io::Result<()> {
    fault::step(false)?;
    fs::rename(a, b)?;
    // If both are the same file already, the system does nothing and says that it has.
    if a != b && fs::symlink_metadata(a).is_ok() { fs::remove_file(a) } else { Ok(()) }
}
pub fn delete(p: &Path) -> io::Result<()> {
    fault::step(false)?;
    fs::remove_file(p)
}
pub fn fill() -> io::Result<()> {
    fault::step(true)
}

#[cfg(not(test))]
mod fault {
    #[inline(always)]
    pub fn step(_: bool) -> std::io::Result<()> {
        Ok(())
    }
    #[inline(always)]
    pub fn dry() -> bool {
        false
    }
}

/// What can go wrong with the disk, on purpose, for what this thread does.
#[cfg(test)]
pub mod fault {
    use std::cell::{Cell, RefCell};
    use std::io;

    #[derive(Clone, Copy, PartialEq, Debug)]
    pub enum Kind {
        Ends, // the app, right before it
        Full, // from then on there is no room
        Shut, // from then on nothing can be changed
        Once, // only this one fails
    }
    thread_local! {
        static AT: Cell<Option<(usize, Kind)>> = const { Cell::new(None) };
        static STEPS: Cell<Option<usize>> = const { Cell::new(None) };
        static DRY: Cell<bool> = const { Cell::new(false) };
        static OTHERS: RefCell<Option<Box<dyn FnMut(usize)>>> = const { RefCell::new(None) };
    }
    /// What somebody else does meanwhile, right before each step.
    pub fn meanwhile(f: Option<Box<dyn FnMut(usize)>>) {
        OTHERS.set(f);
    }
    /// Counts from here, and has it happen at the step with number `at`.
    pub fn plan(at: Option<(usize, Kind)>) {
        AT.set(at);
        STEPS.set(Some(0));
        DRY.set(true);
    }
    /// Everything works again. Returns how many steps there were.
    pub fn over() -> usize {
        AT.set(None);
        STEPS.replace(None).unwrap_or(0)
    }
    /// Such a test does without what only a power cut would need.
    pub fn dry() -> bool {
        DRY.get()
    }
    pub fn step(takes_room: bool) -> io::Result<()> {
        let Some(n) = STEPS.get() else { return Ok(()) };
        STEPS.set(Some(n + 1));
        OTHERS.with_borrow_mut(|f| {
            if let Some(f) = f {
                f(n);
            }
        });
        match AT.get() {
            Some((at, Kind::Ends)) if n == at => std::panic::resume_unwind(Box::new("the app ends")),
            Some((at, Kind::Full)) if n >= at && takes_room => Err(io::Error::from_raw_os_error(28)),
            Some((at, Kind::Shut)) if n >= at => Err(io::Error::from_raw_os_error(13)),
            Some((at, Kind::Once)) if n == at => Err(io::Error::from_raw_os_error(5)),
            _ => Ok(()),
        }
    }
}

fn replace(path: &Path, b: &[u8], sync: bool) -> io::Result<()> {
    let mut t = path.as_os_str().to_owned();
    t.push(".tmp");
    let write = || {
        fill()?;
        let mut f = File::create(&t)?;
        f.write_all(b)?;
        if sync {
            settle(&f)?;
        }
        rename(Path::new(&t), path)
    };
    // Half a file on a full disk would take the room that other files need.
    write().inspect_err(|_| drop(fs::remove_file(&t)))
}

/// Returns freed memory to the system.
pub fn trim_heap() {
    #[cfg(target_os = "macos")]
    {
        extern "C" {
            fn malloc_zone_pressure_relief(zone: *mut c_void, goal: usize) -> usize;
        }
        unsafe { malloc_zone_pressure_relief(std::ptr::null_mut(), 0) };
    }
    #[cfg(all(target_os = "linux", target_env = "gnu"))]
    {
        extern "C" {
            fn malloc_trim(pad: usize) -> c_int;
        }
        unsafe { malloc_trim(0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Large blocks come back used, but never look it where that matters.
    #[test]
    fn large_blocks_are_used_again() {
        std::thread::scope(|s| {
            for t in 1..=4u8 {
                s.spawn(move || {
                    for i in 0..200 {
                        let n = LARGE + (i * 7919 * t as usize) % if i % 4 == 0 { 60 * LARGE } else { 3 * LARGE };
                        let mut v = vec![0u8; n];
                        assert!(v.iter().step_by(509).all(|&b| b == 0) && v[n - 1] == 0, "a dirty block");
                        v.fill(t);
                        v.reserve_exact(LARGE / 2 * (i % 3));
                        v.resize(n + LARGE / 2 * (i % 3), t);
                        v.truncate(n / 2);
                        v.shrink_to_fit();
                        assert!(v.len() == n / 2 && v.iter().step_by(251).all(|&b| b == t), "another's block");
                        if i % 50 == 0 {
                            release();
                        }
                    }
                });
            }
        });
        SHELF.with(|k| assert!(k.sum <= KEEP && k.sum == k.of[..k.n].iter().map(|b| b.1).sum::<usize>()));
    }

    #[test]
    fn times() {
        assert_eq!(parse_time("1970-01-01T00:00:00Z"), Some(0));
        assert_eq!(parse_time("2026-01-02T11:50:28.442401-08:00"), Some(1767383428_442401000));
        assert_eq!(parse_time("2024-02-29T23:59:59.5+05:30"), Some(1709231399_500000000));
        for s in ["", "2026-01-02", "2026-13-01T00:00:00Z", "2026-01-02T11:50:28", "2026-01-02T11:50:28.", "2026-01-02T11:50:28-0800"] {
            assert_eq!(parse_time(s), None, "{s}");
        }
        let t = parse_time(&now().rfc3339()).unwrap();
        let real = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos() as i128;
        assert!((t - real).abs() < 1_000_000_000);
    }
}
