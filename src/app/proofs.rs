//! Rules that must hold whatever is done in whatever order.
//!
//! These are no examples: every state that can be reached is visited. The books are changed by the
//! code of the app itself, not by a model of it. What bounds them is the number of photos and of
//! steps to undo, which is small. docs/verification.md says how far each goes.

use super::book::{carry, decide, dress, Book, Looks, PageInfo, Shot, Status};
use super::library::unused;
use crate::core::{pipeline::ColorMode, Options};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};

/// Visits everything that can be reached from `first`. `next` lists what can be done in a state and
/// what comes of it, and `rule` says what is wrong with a state. Returns how many there are, or
/// panics with the shortest way to one that breaks a rule.
fn everywhere<S: Clone, K: Eq + Hash>(first: S, key: impl Fn(&S) -> K, next: impl Fn(&S) -> Vec<(String, S)>, rule: impl Fn(&S) -> Result<(), String>) -> usize {
    // Of each state only two sums over all of it are kept. That two states share both does not happen.
    let sums = |s: &S| {
        let k = key(s);
        [1u8, 2].map(|salt| {
            let mut h = DefaultHasher::new();
            (salt, &k).hash(&mut h);
            h.finish()
        })
    };
    // The latest first: that way few of them wait at a time, and there may be many millions.
    let mut seen = HashSet::from([sums(&first)]);
    let mut open = vec![first.clone()];
    while let Some(s) = open.pop() {
        if rule(&s).is_err() {
            shortest(first, sums, next, rule);
        }
        open.extend(next(&s).into_iter().map(|n| n.1).filter(|t| seen.insert(sums(t))));
    }
    println!("{} states", seen.len());
    seen.len()
}

/// Panics with the shortest way to a state that breaks a rule. There has to be one.
fn shortest<S>(first: S, sums: impl Fn(&S) -> [u64; 2], next: impl Fn(&S) -> Vec<(String, S)>, rule: impl Fn(&S) -> Result<(), String>) -> ! {
    let mut from: Vec<(usize, String)> = vec![(0, String::new())];
    let mut seen = HashSet::from([sums(&first)]);
    let mut open = VecDeque::from([(0, first)]);
    while let Some((mut n, s)) = open.pop_front() {
        if let Err(e) = rule(&s) {
            let mut way = Vec::new();
            while n > 0 {
                way.push(from[n].1.as_str());
                n = from[n].0;
            }
            way.reverse();
            panic!("{e}\nafter: {}", way.join(", "));
        }
        for (what, t) in next(&s) {
            if seen.insert(sums(&t)) {
                from.push((n, what));
                open.push_back((from.len() - 1, t));
            }
        }
    }
    unreachable!("a rule was broken, but is not when it is looked for again")
}

/// How many steps the longest checks go: four by itself, which takes seconds, and more if asked to,
/// which takes minutes.
fn deep() -> usize {
    std::env::var("PROOF_DEPTH").map_or(4, |d| d.parse().unwrap())
}

fn shot(id: &str) -> Shot {
    Shot::new(id.into(), String::new(), 0.0, false)
}
fn book(n: usize) -> Book {
    let mut b = Book::salvage(b"", "", String::new(), String::new());
    b.shots = (0..n).map(|i| shot(&((b'a' + i as u8) as char).to_string())).collect();
    b
}
fn ids<'a>(v: impl IntoIterator<Item = &'a Shot>) -> String {
    v.into_iter().map(|s| s.id.as_str()).collect()
}
type Key = (String, Vec<(usize, String, String, String, bool)>);
fn key(b: &Book) -> Key {
    (ids(&b.shots), b.removed.iter().map(|r| (r.at, r.after.clone(), r.before.clone(), r.shot.id.clone(), r.undone)).collect())
}

/// Pages are taken out and put back in any order, and moved in between.
///
/// * No photo is lost, and none is there twice.
/// * Taking one out, or putting one back, changes nothing about the order of all the others,
///   whether they are in the book or not. So however many go, whatever is put back when, they come
///   back to where they were.
#[test]
fn removed_pages_always_come_back_to_their_place() {
    let photos = 4;
    let all = ids(&book(photos).shots);
    let next = |b: &Book| {
        let mut v = Vec::new();
        for i in 0..b.shots.len() {
            let mut t = b.clone();
            t.take_out(i, false);
            v.push((format!("take {} out", b.shots[i].id), t));
        }
        for k in 0..b.removed.len() {
            let mut t = b.clone();
            t.put_back(k, &[]);
            v.push((format!("put {} back", b.removed[k].shot.id), t));
        }
        for i in 1..b.shots.len() {
            let mut t = b.clone();
            t.shots.swap(i - 1, i);
            v.push((format!("swap {} and {}", b.shots[i - 1].id, b.shots[i].id), t));
        }
        v
    };
    let rule = |b: &Book| {
        let mut there: Vec<char> = (ids(&b.shots) + &ids(b.removed.iter().map(|r| &r.shot))).chars().collect();
        there.sort();
        if there.into_iter().collect::<String>() != all {
            return Err(format!("not every photo is there once: {:?}", key(b)));
        }
        let order = |b: &Book| ids(b.whole().iter().map(|a| a.1));
        for (what, t) in next(b).into_iter().filter(|n| !n.0.starts_with("swap")) {
            if order(b) != order(&t) {
                return Err(format!("{:?} has the order {}, but {what} makes it {}", key(b), order(b), order(&t)));
            }
        }
        Ok(())
    };
    let n = everywhere(book(photos), key, next, rule);
    assert!(n > 500, "only {n} states");
}

/// What was decided about a page stays with it, however the photo is divided, turned or read. An
/// undo brings back what held before, also if the photo was divided differently since.
#[test]
fn marks_always_stay_with_their_page() {
    #[derive(Clone)]
    struct S {
        shot: Shot,
        two: bool,
        turned: i64,
        back: bool,
        // What the user knows: whether the page at the left of the photo and that at the right are
        // left out, and are fine. One page over both is so if both are.
        out: [bool; 2],
        done: Vec<(Vec<String>, [bool; 2])>, // what held before each mark
    }
    // What the pipeline makes of a photo. Which page of the photo is where is said by `core`.
    let make = |s: &mut S| {
        let page = |side: &str| PageInfo { side: side.into(), ..Default::default() };
        let mut v = if s.two { vec![page("L"), page("R")] } else { vec![page("S")] };
        if s.back {
            v.reverse();
        }
        let way = s.turned;
        s.shot.renew(v, way);
    };
    // The page at this side of the photo is shown as this one.
    let shown = |s: &S, left: bool| s.shot.pages.iter().position(|p| p.side == "S" || (p.side == "L") == (left != (s.turned >= 180))).unwrap();
    let next = |s: &S| {
        let mut v = Vec::new();
        let mut look = |what: &str, f: &dyn Fn(&mut S)| {
            let mut t = s.clone();
            f(&mut t);
            make(&mut t);
            v.push((what.to_string(), t));
        };
        look("one page or two", &|t| t.two = !t.two);
        look("turn", &|t| t.turned = (t.turned + 90) % 360);
        look("turn over", &|t| t.turned = (t.turned + 180) % 360);
        look("read the other way", &|t| t.back = !t.back);
        // The place is named by whoever looked at the pages, which may be other ones by now.
        for (place, on) in ["L", "R", "S"].into_iter().flat_map(|p| [(p, true), (p, false)]).filter(|_| s.done.len() < 3) {
            let mut t = s.clone();
            t.done.push((s.shot.out.clone(), s.out));
            decide(&mut t.shot.out, place, on);
            t.shot.marked();
            for (k, side) in ["L", "R"].into_iter().enumerate() {
                if place == "S" || place == side {
                    t.out[k] = on;
                }
            }
            v.push((format!("{} {place}", if on { "leave out" } else { "take in" }), t));
        }
        let mut t = s.clone();
        if let Some((out, known)) = t.done.pop() {
            (t.shot.out, t.out) = (out, known);
            t.shot.marked();
            v.push(("undo".into(), t));
        }
        v
    };
    let rule = |s: &S| {
        let want: Vec<bool> = (0..s.shot.pages.len()).map(|i| [true, false].into_iter().enumerate().filter(|(_, left)| shown(s, *left) == i).all(|(k, _)| s.out[k])).collect();
        let is: Vec<bool> = s.shot.pages.iter().map(|p| p.hidden).collect();
        if want == is { Ok(()) } else { Err(format!("left out are {is:?}, not {want:?}")) }
    };
    let mut first = S { shot: shot("a"), two: true, turned: 0, back: false, out: [false; 2], done: Vec::new() };
    make(&mut first);
    let key = |s: &S| (s.two, s.turned, s.back, s.out, s.done.clone(), s.shot.out.clone(), s.shot.pages.iter().map(|p| p.hidden).collect::<Vec<_>>());
    let n = everywhere(first, key, next, rule);
    assert!(n > 1000, "only {n} states");
}

/// Whatever is done, undo brings back exactly the order there was before, and redo exactly the one
/// there was after it, all the way back and forth.
///
/// As in the interface, both hand over the order they want, and something new ends a redo.
///
/// A book that was started for these photos can be taken away again as soon as they are all undone,
/// but never while it is the only place where a page is that somebody has removed.
#[test]
fn undo_and_redo_return_to_the_very_order() {
    #[derive(Clone, PartialEq, Eq, Hash)]
    enum Did {
        Came(String),
        Went(String),
        Back(String, bool), // and whether an undo had taken it out
        Moved,
    }
    #[derive(Clone, PartialEq, Eq, Hash)]
    struct Step {
        did: Did,
        was: String,
        is: String,
    }
    #[derive(Clone)]
    struct S {
        book: Book,
        done: Vec<Step>,
        undone: Vec<Step>,
        made: u8,
    }
    let deep = deep(); // steps that are remembered
    let gone = |b: &Book, id: &str| b.removed.iter().position(|r| r.shot.id == id).unwrap();
    let order = |to: &str| to.chars().map(String::from).collect::<Vec<_>>();
    let put = |b: &mut Book, to: &str| b.shots.sort_by_key(|s| to.find(&s.id).unwrap_or(usize::MAX));
    let next = |s: &S| {
        let mut v = Vec::new();
        let is = ids(&s.book.shots);
        if s.done.len() < deep {
            let mut step = |what: String, did: Did, f: &dyn Fn(&mut S)| {
                let mut t = s.clone();
                f(&mut t);
                t.undone.clear();
                t.done.push(Step { did, was: is.clone(), is: ids(&t.book.shots) });
                v.push((what, t));
            };
            if s.made < 4 {
                let id = ((b'a' + s.made) as char).to_string();
                step(format!("{id} comes"), Did::Came(id.clone()), &|t| {
                    t.book.shots.push(shot(&id));
                    t.made += 1;
                });
            }
            for (i, x) in s.book.shots.iter().enumerate() {
                step(format!("{} goes", x.id), Did::Went(x.id.clone()), &|t| drop(t.book.take_out(i, false)));
                if i > 0 {
                    step(format!("{} to the front", x.id), Did::Moved, &|t| t.book.shots[..=i].rotate_right(1));
                }
                if i > 0 && i + 1 < is.len() {
                    step(format!("{} to the end", x.id), Did::Moved, &|t| t.book.shots[i..].rotate_left(1));
                }
            }
            for (k, r) in s.book.removed.iter().enumerate().filter(|(_, r)| !s.undone.iter().any(|u| u.did == Did::Came(r.shot.id.clone()))) {
                step(format!("{} back from the list", r.shot.id), Did::Back(r.shot.id.clone(), r.undone), &|t| {
                    t.book.put_back(k, &[]);
                });
            }
        }
        let mut turn = |what: &str, back: bool| {
            let mut t = s.clone();
            let Some(x) = (if back { t.done.pop() } else { t.undone.pop() }) else { return };
            let to = if back { &x.was } else { &x.is };
            match (&x.did, back) {
                (Did::Came(id), true) => drop(t.book.take_out(t.book.find(id).unwrap(), true)),
                (Did::Back(id, undone), true) => drop(t.book.take_out(t.book.find(id).unwrap(), *undone)),
                (Did::Went(id), false) => drop(t.book.take_out(t.book.find(id).unwrap(), false)),
                (Did::Came(id) | Did::Back(id, _), false) | (Did::Went(id), true) => {
                    t.book.put_back(gone(&t.book, id), &order(to));
                }
                (Did::Moved, _) => put(&mut t.book, to),
            }
            if back { t.undone.push(x) } else { t.done.push(x) }
            v.push((what.to_string(), t));
        };
        turn("undo", true);
        turn("redo", false);
        v
    };
    let rule = |s: &S| {
        let is = ids(&s.book.shots);
        let last = |id: &str| s.done.iter().rev().find(|x| matches!(&x.did, Did::Came(i) | Did::Went(i) | Did::Back(i, _) if i == id));
        let missed = s.book.removed.iter().any(|r| matches!(last(&r.shot.id), Some(Step { did: Did::Went(_), .. })));
        if s.book.bare() != (is.is_empty() && !missed) {
            return Err(format!("the book {} go, with {:?}", if missed { "may" } else { "may not" }, key(&s.book)));
        }
        match (s.done.last(), s.undone.last()) {
            (Some(x), _) if x.is != is => Err(format!("this is {is}, but it was {}", x.is)),
            (_, Some(x)) if x.was != is => Err(format!("this is {is}, but it was {}", x.was)),
            _ => Ok(()),
        }
    };
    let first = S { book: book(0), done: Vec::new(), undone: Vec::new(), made: 0 };
    let n = everywhere(first, |s| (key(&s.book), s.done.clone(), s.undone.clone()), next, rule);
    assert!(n > 10_000, "only {n} states");
}

/// What can be left out of the way the files of a page are looked after. Each has been a mistake
/// once, or could be the next one.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Without {
    Nothing,
    /// Files are deleted while others bring captures back.
    Lock,
    /// Whoever made the pages deletes all that are older or newer, without looking at the book.
    Looking,
    /// What a failure leaves is not deleted.
    Sweeping,
    /// A capture comes back without a look at whether its pages are still there.
    Checking,
    /// An export does not keep the pages it is going to write.
    Holding,
}

/// Pages are made, deleted, read and exported by several threads at once, while somebody changes
/// how they look, takes the photo out and puts it back. Every order in which their steps can
/// follow each other is tried.
///
/// * The files of the pages that are shown are there, always.
/// * So are those of an export, until it is done.
/// * When all have finished, no other files are left, and nothing waits to be made.
///
/// Here the threads are a model: one letter for each step that others can come between. What they
/// do to the book is the code of the app.
fn pages_and_their_files(without: Without) -> usize {
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum Worker {
        Idle,
        Makes(i64),
        Made(i64),
        Failed(i64),
        Entered(i64), // the book has them, the older ones may go
        Refused(i64), // it has no use for them
    }
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum Reader {
        Idle,
        Reads(i64),
        Wrote(i64),
        Free(i64), // no export was in work
    }
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum Export {
        None,
        Begins,
        Writes(i64),
        Ended,
    }
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum Who {
        Worker,
        User,
        Export,
    }
    #[derive(Clone)]
    struct S {
        book: Book, // with a single photo
        files: BTreeSet<i64>,
        texts: BTreeSet<i64>,
        jobs: Vec<i64>,
        to_read: Vec<i64>,
        worker: Worker,
        reader: Reader,
        export: Export,
        user: bool,                      // has taken the photo out, and not yet tidied up
        lock: Option<Who>,               // `moving`
        looked: Vec<(Who, Book)>,        // who is about to delete, and what the book was when they looked
        left: u8,                        // what the user is still going to do
        exports: u8,
    }
    let state = |b: &Book| {
        let of = |s: &Shot| (s.rev, s.made, s.status as u8);
        (b.shots.iter().map(of).collect::<Vec<_>>(), b.removed.iter().map(|r| of(&r.shot)).collect::<Vec<_>>())
    };
    let next = |s: &S| {
        let mut v: Vec<(String, S)> = Vec::new();
        let mut step = |what: &str, f: &dyn Fn(&mut S)| {
            let mut t = s.clone();
            f(&mut t);
            v.push((what.to_string(), t));
        };
        let free = s.lock.is_none();
        let held = matches!(s.export, Export::Begins | Export::Writes(_)) && without != Without::Holding;
        let redo = |t: &mut S| {
            t.book.shots[0].redo();
            t.jobs.push(t.book.shots[0].rev);
            t.left -= 1;
        };
        // The user
        if s.left > 0 && !s.user {
            if !s.book.shots.is_empty() {
                step("change the look", &redo);
                if free {
                    step("take the photo out", &|t| {
                        t.book.take_out(0, false);
                        (t.user, t.lock) = (true, Some(Who::User));
                        t.left -= 1;
                    });
                }
            } else if free {
                step("put it back", &|t| {
                    let s = &mut t.book.removed[0].shot;
                    if !t.files.contains(&s.made) && without != Without::Checking {
                        s.made = -1;
                    }
                    t.book.put_back(0, &[]);
                    redo(t);
                });
            }
        }
        // Whoever deletes files looks at the book first, and then does it.
        let turn = |who: Who, done: &dyn Fn(&mut S), step: &mut dyn FnMut(&str, &dyn Fn(&mut S))| {
            let name = match who {
                Who::Worker => "the worker",
                Who::User => "the one who took it out",
                Who::Export => "the export",
            };
            let end = |t: &mut S| {
                if t.lock == Some(who) {
                    t.lock = None;
                }
                done(t);
            };
            if let Some(i) = s.looked.iter().position(|l| l.0 == who) {
                step(&format!("{name} deletes"), &|t| {
                    let b = t.looked.remove(i).1;
                    t.files.retain(|&rev| !unused(&b, "a", rev));
                    t.texts.retain(|&rev| !unused(&b, "a", rev));
                    end(t);
                });
            } else if free || s.lock == Some(who) || without == Without::Lock {
                if held {
                    step(&format!("{name} leaves it to the export"), &end);
                } else {
                    step(&format!("{name} looks what to delete"), &|t| {
                        if t.lock.is_none() {
                            t.lock = Some(who);
                        }
                        t.looked.push((who, t.book.clone()));
                    });
                }
            }
        };
        if s.user {
            turn(Who::User, &|t| t.user = false, &mut step);
        }
        // The worker. Two of them never have the same photo.
        match s.worker {
            Worker::Idle => {
                if let Some(&rev) = s.jobs.first() {
                    step("a job is taken", &|t| {
                        t.jobs.remove(0);
                        if t.book.shots.first().is_some_and(|s| s.rev == rev && s.status == Status::Queued) {
                            t.worker = Worker::Makes(rev);
                        }
                    });
                }
            }
            Worker::Makes(rev) => {
                step("pages are written", &|t| {
                    t.files.insert(rev);
                    t.worker = Worker::Made(rev);
                });
                step("half of them are written", &|t| {
                    t.files.insert(rev);
                    t.worker = Worker::Failed(rev);
                });
            }
            Worker::Made(rev) => step("they are entered", &|t| {
                let s = t.book.shots.first_mut().filter(|s| s.rev == rev);
                t.worker = if let Some(s) = s {
                    s.renew(vec![PageInfo { side: "S".into(), ..Default::default() }], 0);
                    (s.status, s.made) = (Status::Done, rev);
                    Worker::Entered(rev)
                } else {
                    Worker::Refused(rev)
                };
            }),
            Worker::Failed(rev) => step("the failure is entered", &|t| {
                if let Some(s) = t.book.shots.first_mut().filter(|s| s.rev == rev) {
                    s.failed(String::new(), 0);
                }
                t.worker = Worker::Refused(rev);
            }),
            Worker::Refused(rev) => step("they are deleted", &|t| {
                if without != Without::Sweeping {
                    t.files.remove(&rev);
                }
                t.worker = Worker::Idle;
            }),
            Worker::Entered(rev) if without == Without::Looking => step("the worker keeps only its own", &|t| {
                t.files.retain(|&f| f == rev);
                t.worker = Worker::Idle;
            }),
            Worker::Entered(rev) => {
                let done = |t: &mut S| {
                    if t.book.shots.first().is_some_and(|s| s.made == rev) {
                        t.to_read.push(rev);
                    }
                    t.worker = Worker::Idle;
                };
                turn(Who::Worker, &done, &mut step);
            }
        }
        // The one who reads the text, and writes that next to the page
        match s.reader {
            Reader::Idle => {
                if let Some(&rev) = s.to_read.first() {
                    step("a page is read", &|t| {
                        t.to_read.remove(0);
                        t.reader = if t.files.contains(&rev) { Reader::Reads(rev) } else { Reader::Idle };
                    });
                }
            }
            Reader::Reads(rev) => step("its text is written", &|t| {
                t.texts.insert(rev);
                t.reader = Reader::Wrote(rev);
            }),
            Reader::Wrote(rev) => step("is there an export?", &|t| t.reader = if held { Reader::Idle } else { Reader::Free(rev) }),
            Reader::Free(rev) => step("is it for the page as it is now?", &|t| {
                if !t.book.shots.first().is_some_and(|s| s.made == rev && s.status == Status::Done) {
                    t.texts.remove(&rev);
                }
                t.reader = Reader::Idle;
            }),
        }
        // The export
        match s.export {
            Export::None if s.exports > 0 => step("an export begins", &|t| {
                t.export = Export::Begins;
                t.exports -= 1;
            }),
            Export::None => {}
            Export::Begins => step("it notes the pages", &|t| {
                let s = t.book.shots.first().filter(|s| s.status == Status::Done);
                t.export = s.map_or(Export::Ended, |s| Export::Writes(s.made));
            }),
            Export::Writes(_) => step("it is done", &|t| t.export = Export::Ended),
            Export::Ended => turn(Who::Export, &|t| t.export = Export::None, &mut step),
        }
        v
    };
    let rule = |s: &S| {
        let shown = s.book.shots.first().map(|s| s.made).filter(|m| *m >= 0);
        if let Some(rev) = shown.filter(|rev| !s.files.contains(rev)) {
            return Err(format!("the pages shown are {rev}, the files {:?}", s.files));
        }
        if let Export::Writes(rev) = s.export {
            if !s.files.contains(&rev) {
                return Err(format!("the export writes {rev}, the files are {:?}", s.files));
            }
        }
        let rest = s.jobs.is_empty() && s.to_read.is_empty() && s.worker == Worker::Idle && s.reader == Reader::Idle && s.export == Export::None && !s.user;
        if rest {
            let stale = |v: &BTreeSet<i64>| v.iter().any(|&rev| Some(rev) != shown);
            if stale(&s.files) || stale(&s.texts) {
                return Err(format!("the pages shown are {shown:?}, but the files {:?} and texts {:?} stay", s.files, s.texts));
            }
            if s.book.shots.iter().any(|s| s.status == Status::Queued) {
                return Err("nobody makes the pages".into());
            }
        }
        Ok(())
    };
    let first = S {
        book: book(1),
        files: BTreeSet::new(),
        texts: BTreeSet::new(),
        jobs: vec![0],
        to_read: Vec::new(),
        worker: Worker::Idle,
        reader: Reader::Idle,
        export: Export::None,
        user: false,
        lock: None,
        looked: Vec::new(),
        left: 3,
        exports: 1,
    };
    let key = |s: &S| (state(&s.book), s.files.clone(), s.texts.clone(), (s.jobs.clone(), s.to_read.clone()), (s.worker, s.reader, s.export, s.user, s.lock), s.looked.iter().map(|l| (l.0, state(&l.1))).collect::<Vec<_>>(), (s.left, s.exports));
    everywhere(first, key, next, rule)
}

#[test]
fn files_are_there_as_long_as_somebody_needs_them() {
    let n = pages_and_their_files(Without::Nothing);
    assert!(n > 10_000, "only {n} states");
}

/// A proof that nothing can break shows nothing. Without any one of the precautions there has to be
/// a way to a mistake.
#[test]
fn every_precaution_is_needed() {
    for w in [Without::Lock, Without::Looking, Without::Sweeping, Without::Checking, Without::Holding] {
        let r = std::panic::catch_unwind(|| pages_and_their_files(w));
        let why = r.expect_err(&format!("it does without {w:?} as well"));
        println!("without {w:?}: {}\n", why.downcast_ref::<String>().unwrap());
    }
}

/// While photos move to another book, their pages can be marked, made anew and taken again, in
/// either book.
/// Whatever comes when:
///
/// * Each photo is in one book only, as it was left last, and an undo brings back the order.
/// * For pages that are to be made, somebody is going to make them, in the book where they are.
/// * No two make files of the same name, even if a photo goes and comes back meanwhile.
#[test]
fn photos_that_move_are_never_lost_doubled_or_outdated() {
    #[derive(Clone)]
    struct S {
        from: Book,
        to: Book,
        seen: Option<Vec<Shot>>, // what the one who moves them has looked at
        back: bool,
        known: BTreeMap<char, Vec<String>>, // the marks as they were set last, by the first letter of the photo
        left: u8,
        jobs: Vec<(bool, String, i64)>, // whether in the other book, of which photo, and which number
        looks: u8,
        moves: u8,
    }
    let list = |b: &Book| b.shots.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    let mut start = book(3);
    start.shots.iter_mut().for_each(|s| (s.status, s.made) = (Status::Done, s.rev));
    let order = list(&start);
    let first = |id: &str| id.chars().next().unwrap(); // one taken again is called a', and its place is that of a
    let there = |s: &S| -> Vec<(bool, String)> { [(false, &s.from), (true, &s.to)].iter().flat_map(|(there, b)| list(b).into_iter().map(|id| (*there, id))).collect() };
    fn at(s: &mut S, there: bool) -> &mut Book {
        if there { &mut s.to } else { &mut s.from }
    }
    let next = |s: &S| {
        let mut v = Vec::new();
        for (there, id) in there(s).iter().filter(|_| s.left > 0) {
            for place in ["L", "R"] {
                let mut t = s.clone();
                let shot = at(&mut t, *there).shot(id).unwrap();
                let on = !shot.out.iter().any(|o| o == place);
                decide(&mut shot.out, place, on);
                let out = shot.out.clone();
                t.known.insert(first(id), out);
                t.left -= 1;
                v.push((format!("mark {id}/{place}"), t));
            }
        }
        for (there, id) in there(s).iter().filter(|_| s.looks > 0) {
            let mut t = s.clone();
            t.looks -= 1;
            let shot = at(&mut t, *there).shot(id).unwrap();
            shot.redo();
            let rev = shot.rev;
            t.jobs.push((*there, id.clone(), rev));
            v.push((format!("{id} is to look different"), t));
            // As in `Library::add`
            let mut t = s.clone();
            t.looks -= 1;
            let b = at(&mut t, *there);
            let i = b.find(id).unwrap();
            let new = Shot { under: [&[id.clone()], &b.shots[i].under[..]].concat(), out: b.shots[i].out.clone(), ..super::proofs::shot(&format!("{id}'")) };
            t.jobs.push((*there, new.id.clone(), new.rev));
            at(&mut t, *there).replace(i, new);
            v.push((format!("{id} is taken again"), t));
        }
        for (k, (there, id, rev)) in s.jobs.iter().enumerate() {
            let mut t = s.clone();
            t.jobs.remove(k);
            // As in `Library::run`: only who finds the photo waiting for just these pages enters them.
            if let Some(x) = at(&mut t, *there).shot(id).filter(|x| x.rev == *rev && x.status == Status::Queued) {
                (x.status, x.made) = (Status::Done, *rev);
            }
            v.push((format!("{id} number {rev} is made in the {} book", if *there { "other" } else { "first" }), t));
        }
        let (a, b) = if s.back { (&s.to, &s.from) } else { (&s.from, &s.to) };
        let mut t = s.clone();
        if let Some(seen) = t.seen.take() {
            let (mut a, mut b) = (a.clone(), b.clone());
            let done = carry(&mut a, &mut b, &seen, if s.back { &order } else { &[] });
            t.back ^= done;
            if done {
                let busy = b.shots.iter().filter(|x| x.status == Status::Queued && seen.iter().any(|s| s.id == x.id));
                t.jobs.extend(busy.map(|x| (!s.back, x.id.clone(), x.rev)));
            }
            (t.from, t.to) = if s.back { (b, a) } else { (a, b) };
            v.push((if done { "they move" } else { "one has changed" }.into(), t));
        } else if s.moves > 0 {
            for some in 1..1 << a.shots.len() {
                let mut t = t.clone();
                t.moves -= 1;
                t.seen = Some(a.shots.iter().enumerate().filter(|(i, _)| some >> i & 1 == 1).map(|(_, s)| s.clone()).collect());
                v.push((format!("look at {}", ids(t.seen.as_ref().unwrap())), t));
            }
        }
        v
    };
    let rule = |s: &S| {
        let mut all: Vec<String> = there(s).iter().map(|(_, id)| first(id).to_string()).collect();
        all.sort();
        if all != order {
            return Err(format!("in the books are {:?} and {:?}", list(&s.from), list(&s.to)));
        }
        if let Some(x) = s.from.shots.iter().chain(&s.to.shots).find(|x| x.out != s.known[&first(&x.id)]) {
            return Err(format!("{} is marked {:?}, not {:?}", x.id, x.out, s.known[&first(&x.id)]));
        }
        if s.from.shots.windows(2).any(|w| first(&w[0].id) > first(&w[1].id)) {
            return Err(format!("the order is {:?}", list(&s.from)));
        }
        for (there, x) in s.from.shots.iter().map(|x| (false, x)).chain(s.to.shots.iter().map(|x| (true, x))) {
            if x.status == Status::Queued && !s.jobs.contains(&(there, x.id.clone(), x.rev)) {
                return Err(format!("nobody makes {} number {}", x.id, x.rev));
            }
        }
        if s.jobs.iter().enumerate().any(|(k, j)| s.jobs[..k].contains(j)) {
            return Err(format!("two make the same: {:?}", s.jobs));
        }
        Ok(())
    };
    let known = order.iter().map(|id| (first(id), Vec::new())).collect();
    let sorted = |v: &[(bool, String, i64)]| {
        let mut v = v.to_vec();
        v.sort();
        v
    };
    let all = |v: &[Shot]| v.iter().map(|s| (s.id.clone(), s.out.clone(), s.rev, s.made)).collect::<Vec<_>>();
    let key = |s: &S| (all(&s.from.shots), all(&s.to.shots), s.seen.as_deref().map(all), s.back, (s.left, s.looks, s.moves), sorted(&s.jobs));
    let n = everywhere(S { from: start, to: book(0), seen: None, back: false, known, left: 2, jobs: Vec::new(), looks: 2, moves: deep() as u8 - 2 }, key, next, rule);
    assert!(n > 1000, "only {n} states");
}

/// An undo brings back the settings of the book and all looks of their own, also where photos were
/// taken out, put back or taken again in between, before or after. Redo makes the same of it again.
#[test]
fn looks_come_back_exactly() {
    type Seen = (String, BTreeMap<String, String>); // the book, and the look of each photo
    #[derive(Clone)]
    enum Did {
        Look(Looks), // what held at the other side of the step
        Went(String),
        Again(String, String),
    }
    #[derive(Clone)]
    struct S {
        book: Book,
        gone: Vec<Shot>,
        done: Vec<(Did, Seen, String)>, // with how it was before, and its name
        undone: Vec<(Did, Seen, String)>,
        now: Option<Seen>, // how it should be
        new: u8,
    }
    // All that can be seen of it now or later
    let all = |b: &Book, gone: &[Shot]| -> Seen {
        let look = |o: &Options| (o.color == ColorMode::Gray, o.rotate, o.each.map(|e| e.turn));
        let v = b.shots.iter().chain(b.removed.iter().map(|r| &r.shot)).chain(gone).map(|s| (s.id.clone(), format!("{:?}", s.over.as_ref().map(look))));
        (format!("{} {:?}", ids(&b.shots), look(&b.options)), v.collect())
    };
    let put = |t: &mut S, l: &Looks| dress(&mut t.book, &mut t.gone.iter_mut().collect::<Vec<_>>(), l.clone());
    let again = |t: &mut S, was: &str, is: &str| {
        let i = t.gone.iter().position(|s| s.id == is).unwrap();
        let s = t.gone.remove(i);
        let i = t.book.find(was).unwrap();
        let old = t.book.replace(i, s);
        t.gone.push(old);
    };
    let next = |s: &S| {
        let mut v = Vec::new();
        let is = all(&s.book, &s.gone);
        if s.done.len() < 3 {
            let mut step = |what: String, f: &dyn Fn(&mut S) -> Did| {
                let mut t = s.clone();
                let did = f(&mut t);
                t.done.push((did, is.clone(), what.clone()));
                t.undone.clear();
                t.now = None;
                v.push((what, t));
            };
            let look = |o: &Options, k: usize| {
                let mut o = o.clone();
                match k {
                    0 => o.color = if o.color == ColorMode::Gray { ColorMode::Clean } else { ColorMode::Gray },
                    1 => o.rotate = (o.rotate + 180) % 360,
                    _ => o.each[0].turn = (o.each[0].turn + 90) % 180,
                }
                o
            };
            for k in 0..2 {
                step(format!("book {k}"), &|t| {
                    let l = Looks { all: Some(look(&t.book.options, k)), own: Vec::new() };
                    Did::Look(put(t, &l))
                });
            }
            for x in &s.book.shots {
                for k in 0..4 {
                    step(format!("{} {k}", x.id), &|t| {
                        let l = Looks { all: None, own: vec![(x.id.clone(), (k < 3).then(|| look(x.over.as_ref().unwrap_or(&t.book.options), k)))] };
                        Did::Look(put(t, &l))
                    });
                }
                step(format!("{} goes", x.id), &|t| Did::Went(t.book.take_out(t.book.find(&x.id).unwrap(), false)));
                if s.new < 2 {
                    step(format!("{} is taken again", x.id), &|t| {
                        let id = ((b'x' + t.new) as char).to_string();
                        t.new += 1;
                        t.gone.push(Shot { over: x.over.clone(), under: vec![x.id.clone()], ..shot(&id) });
                        again(t, &x.id, &id);
                        Did::Again(x.id.clone(), id)
                    });
                }
            }
        }
        for back in [true, false] {
            let mut t = s.clone();
            let Some((mut did, to, what)) = (if back { t.done.pop() } else { t.undone.pop() }) else { continue };
            match (&mut did, back) {
                (Did::Look(other), _) => *other = put(&mut t, other),
                (Did::Went(id), true) => drop(t.book.put_back(t.book.removed.iter().position(|r| r.shot.id == *id).unwrap(), &[])),
                (Did::Went(id), false) => drop(t.book.take_out(t.book.find(id).unwrap(), false)),
                (Did::Again(was, id), true) => again(&mut t, id, was),
                (Did::Again(was, id), false) => again(&mut t, was, id),
            }
            t.now = Some(to);
            if back { t.undone.push((did, is.clone(), what)) } else { t.done.push((did, is.clone(), what)) }
            v.push((if back { "undo" } else { "redo" }.into(), t));
        }
        v
    };
    // A photo that was not there before may be there now, among those that can come back.
    let rule = |s: &S| {
        let is = all(&s.book, &s.gone);
        match &s.now {
            Some(to) if to.0 != is.0 || to.1.iter().any(|(id, look)| is.1.get(id) != Some(look)) => Err(format!("it is  {is:?}\nbut was {to:?}")),
            _ => Ok(()),
        }
    };
    let first = S { book: book(2), gone: Vec::new(), done: Vec::new(), undone: Vec::new(), now: None, new: 0 };
    let steps = |v: &[(Did, Seen, String)]| v.iter().map(|(_, was, what)| (was.clone(), what.clone())).collect::<Vec<_>>();
    let n = everywhere(first, |s| (all(&s.book, &s.gone), steps(&s.done), steps(&s.undone), s.now.clone(), s.new), next, rule);
    assert!(n > 1000, "only {n} states");
}
