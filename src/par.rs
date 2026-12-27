//! A small persistent thread pool. Several jobs may run at once, and a job may start others.

use std::any::Any;
use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

struct Job {
    work: *const (dyn Fn(usize, usize) + Sync),
    rows: usize,
    chunk: usize,
    next: AtomicUsize,
    state: Mutex<State>,
    idle: Condvar,
}

#[derive(Default)]
struct State {
    helpers: usize,
    panic: Option<Box<dyn Any + Send>>,
}

// SAFETY: `work` is Sync, and `rows` does not return while a helper may still use it.
unsafe impl Send for Job {}
unsafe impl Sync for Job {}

impl Job {
    fn run(&self) {
        loop {
            let a = self.next.fetch_add(self.chunk, Ordering::Relaxed);
            if a >= self.rows {
                return;
            }
            // SAFETY: see above.
            unsafe { (*self.work)(a, (a + self.chunk).min(self.rows)) };
        }
    }
    fn open(&self) -> bool {
        self.next.load(Ordering::Relaxed) < self.rows
    }
}

struct Pool {
    jobs: Mutex<Vec<Arc<Job>>>,
    wake: Condvar,
    size: usize,
}

fn pool() -> &'static Pool {
    static P: OnceLock<&'static Pool> = OnceLock::new();
    P.get_or_init(|| {
        let n = std::thread::available_parallelism().map_or(1, |n| n.get());
        let p: &'static Pool = Box::leak(Box::new(Pool { jobs: Mutex::default(), wake: Condvar::new(), size: n }));
        for _ in 1..n {
            // With fewer helpers the work is only slower: callers always take part.
            let _ = std::thread::Builder::new().name("rows".into()).spawn(move || helper(p));
        }
        p
    })
}

fn helper(p: &'static Pool) {
    let mut q = p.jobs.lock().unwrap();
    loop {
        let Some(j) = q.iter().find(|j| j.open()).cloned() else {
            q = p.wake.wait(q).unwrap();
            continue;
        };
        j.state.lock().unwrap().helpers += 1; // while the queue is locked, so `rows` sees it
        drop(q);
        let r = catch_unwind(AssertUnwindSafe(|| j.run()));
        let mut s = j.state.lock().unwrap();
        if let Err(e) = r {
            j.next.store(j.rows, Ordering::Relaxed);
            s.panic.get_or_insert(e);
        }
        s.helpers -= 1;
        if s.helpers == 0 {
            j.idle.notify_all();
        }
        drop(s);
        q = p.jobs.lock().unwrap();
    }
}

pub fn threads() -> usize {
    pool().size
}

/// Work that is worth another thread: waking one up takes about a tenth of that.
const WORTH: Duration = Duration::from_micros(40);

/// Runs f over [0, h) in pieces on as many cores as it is worth. A panic in any piece reaches
/// the caller.
pub fn rows(h: usize, f: impl Fn(usize, usize) + Sync) {
    let p = pool();
    if h == 0 {
        return;
    }
    if p.size == 1 || h == 1 {
        return f(0, h);
    }
    let work: &(dyn Fn(usize, usize) + Sync) = &f;
    // SAFETY: only the lifetime is erased; helpers are gone before f is.
    let work: &'static (dyn Fn(usize, usize) + Sync) = unsafe { std::mem::transmute(work) };
    let chunk = (h / (p.size * 4)).max(1);
    // With many pieces the first one tells how much work there is.
    let (mut first, mut helpers) = (0, h.div_ceil(chunk) - 1);
    if h >= p.size * 4 {
        let t = Instant::now();
        f(0, chunk);
        first = chunk;
        helpers = helpers.min((t.elapsed() * (h / chunk) as u32).div_duration_f32(WORTH) as usize);
        if helpers == 0 {
            return f(first, h);
        }
    }
    let j = Arc::new(Job { work, rows: h, chunk, next: AtomicUsize::new(first), state: Mutex::default(), idle: Condvar::new() });
    p.jobs.lock().unwrap().push(j.clone());
    if helpers + 1 >= p.size {
        p.wake.notify_all();
    } else {
        (0..helpers).for_each(|_| p.wake.notify_one());
    }
    let mine = catch_unwind(AssertUnwindSafe(|| j.run()));
    p.jobs.lock().unwrap().retain(|x| !Arc::ptr_eq(x, &j)); // nobody can join from here on
    let mut s = j.state.lock().unwrap();
    while s.helpers > 0 {
        s = j.idle.wait(s).unwrap();
    }
    if let Some(e) = s.panic.take().or(mine.err()) {
        drop(s);
        resume_unwind(e);
    }
}

struct Raw<T>(*mut T);
unsafe impl<T: Send> Sync for Raw<T> {}
impl<T> Raw<T> {
    fn at(&self, i: usize) -> *mut T {
        unsafe { self.0.add(i) }
    }
}

/// Like `rows`, handing each piece the matching part of `out`, which has `row` items per row.
pub fn rows_mut<T: Send>(out: &mut [T], row: usize, f: impl Fn(usize, &mut [T]) + Sync) {
    assert!(row > 0 && out.len() % row == 0);
    let p = Raw(out.as_mut_ptr());
    rows(out.len() / row, |a, b| {
        // SAFETY: pieces never overlap and lie within out.
        f(a, unsafe { std::slice::from_raw_parts_mut(p.at(a * row), (b - a) * row) })
    });
}

/// Computes n values side by side.
pub fn map<T: Send>(n: usize, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let mut o: Vec<Option<T>> = (0..n).map(|_| None).collect();
    rows_mut(&mut o, 1, |a, s| s.iter_mut().enumerate().for_each(|(i, v)| *v = Some(f(a + i))));
    o.into_iter().map(|v| v.unwrap()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn covers_every_row_once_even_when_nested() {
        let v = map(9, |k| {
            let mut o = vec![0u32; 1000 + k];
            rows_mut(&mut o, 1, |a, s| s.iter_mut().enumerate().for_each(|(i, v)| *v += (a + i) as u32));
            o.iter().enumerate().all(|(i, &v)| v == i as u32)
        });
        assert!(v.iter().all(|&v| v));
    }
    #[test]
    fn panics_reach_the_caller_and_the_pool_survives() {
        for _ in 0..50 {
            assert!(catch_unwind(|| rows(500, |_, b| assert!(b < 250))).is_err());
        }
        // One bad piece, whoever gets it.
        for _ in 0..100 {
            let bad = |a: usize, b: usize| {
                std::thread::sleep(Duration::from_micros(100));
                assert!(!(a..b).contains(&400));
            };
            assert!(catch_unwind(|| rows(500, bad)).is_err());
        }
        assert_eq!(map(100, |i| i).iter().sum::<usize>(), 4950);
    }
}
