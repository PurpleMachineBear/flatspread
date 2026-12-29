//! Rules that must hold whatever is done in whatever order.
//!
//! These are no examples: every state that can be reached is visited. The books are changed by the
//! code of the app itself, not by a model of it. What bounds them is the number of photos and of
//! steps to undo, which is small. docs/verification.md says how far each goes.

use super::aim::{Aim, Pending};
use super::book::{accept, decide, dress, lying, needless, Book, Looks, Made, PageInfo, Place, Shot, Status, FLAWS};
use super::library::Library;
use super::settings::beginning;
use super::steps::{Steps, Word};
use super::Fail;
use crate::core::{pipeline::ColorMode, Options};
use crate::json::Json;
use crate::sys::fault::{self, Kind};
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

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

/// Long ways picked at random, always the same ones, for what takes more steps than can all be tried.
/// Undo and redo come many at a time, as when somebody holds the keys. A sample proves nothing.
fn far<S: Clone>(first: S, next: impl Fn(&S) -> Vec<(String, S)>, rule: impl Fn(&S) -> Result<(), String>) {
    let mut seed = 1u64;
    let mut below = |n: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % n
    };
    for _ in 0..if deep() > 4 { 20_000 } else { 4_000 } {
        let (mut s, mut way, mut turn) = (first.clone(), Vec::new(), ("", 0));
        while way.len() < 60 {
            let mut all = next(&s);
            if turn.1 == 0 {
                turn = [("", 1 + below(8)), ("undo", 1 + below(12)), ("redo", 1 + below(12))][below(3)];
            }
            turn.1 -= 1;
            let some: Vec<usize> = (0..all.len()).filter(|&i| if turn.0.is_empty() { all[i].0 != "undo" && all[i].0 != "redo" } else { all[i].0 == turn.0 }).collect();
            if some.is_empty() {
                turn.1 = 0;
                if all.is_empty() {
                    break;
                }
                continue;
            }
            let (what, t) = all.swap_remove(some[below(some.len())]);
            way.push(what);
            if let Err(e) = rule(&t) {
                panic!("{e}\nafter: {}", way.join(", "));
            }
            s = t;
        }
    }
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

const NOW: &str = "2026-01-02T11:50:30Z";
fn shot(id: &str) -> Shot {
    Shot::new(id.into(), NOW.into(), 0.0, false)
}
/// Photos go by letters here, each four times, as short as a name can be.
fn long(letter: char) -> String {
    letter.to_string().repeat(4)
}
fn book(n: usize) -> Book {
    let mut b = Book::new("20260102-115028-a1b2c3", "x".into(), NOW.into(), Options::default());
    ('a'..).take(n).for_each(|c| drop(b.enter(shot(&long(c)), Place::End)));
    b
}
/// The photos in the book, by their letters
fn ids(b: &Book) -> String {
    b.there().map(|s| &s.id[..1]).collect()
}
/// All of its order, with those that were taken out
fn order(b: &Book) -> String {
    b.shots.iter().map(|s| &s.id[..1]).collect()
}

/// What somebody or the scanner can do to a book
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
enum Op {
    /// A photo comes: behind all others, or before this one.
    Comes(char, Option<char>),
    /// A photo takes the place of this one.
    Again(char, char),
    Remove(char),
    PutBack(char),
    /// The pages that are in the book, in a new order
    Sort(String),
    LeaveOut(char),
    Accept(char),
    Color,
    Turn(char),
}

/// Does it with the functions of the app.
fn act(b: &mut Book, steps: &mut Steps, op: &Op) {
    let one = |c: char| [long(c)];
    let came = |b: &mut Book, steps: &mut Steps, c: char, place: Place| {
        let was = b.enter(shot(&long(c)), place).0;
        steps.came(&long(c), was, 0);
    };
    match op {
        Op::Comes(c, None) => came(b, steps, *c, Place::End),
        Op::Comes(c, Some(x)) => came(b, steps, *c, Place::Before(&long(*x))),
        Op::Again(c, x) => came(b, steps, *c, Place::Of(&long(*x))),
        _ => {
            let r = steps.decide(b, Word::default(), |b| {
                match op {
                    Op::Remove(x) => drop(b.take_out(&one(*x), false)),
                    Op::PutBack(x) => drop(b.put_back(&one(*x))),
                    Op::Sort(s) => b.arrange(&s.chars().map(long).collect::<Vec<_>>()),
                    Op::LeaveOut(x) | Op::Accept(x) => {
                        let s = b.now(&long(*x)).map(|i| b.shot(i)).unwrap();
                        if matches!(op, Op::Accept(_)) { accept(&mut s.fine, "L blurred") } else { decide(&mut s.out, "L", true) }
                        s.marked();
                    }
                    Op::Color => {
                        let color = if b.options.color == ColorMode::Gray { ColorMode::Clean } else { ColorMode::Gray };
                        dress(b, Looks { all: Some(Options { color, ..b.options.clone() }), own: Vec::new() });
                    }
                    Op::Turn(x) => {
                        let mut o = b.look(&b.shots[b.now(&long(*x)).unwrap()]).clone();
                        o.turn = (o.turn + 90) % 180;
                        dress(b, Looks { all: None, own: vec![(long(*x), Some(o))] });
                    }
                    _ => {}
                }
                Ok(())
            });
            assert!(r.is_ok());
        }
    }
}

/// All that was decided about a book, and in it
fn decided(b: &Book) -> String {
    let look = |o: &Options| format!("{:?}{}", o.color, o.turn);
    let one = |s: &Shot| format!("{}{}{}{}{}", &s.id[..1], if s.gone.is_some() { "-" } else { "" }, s.over.as_ref().map(look).unwrap_or_default(), s.out.concat(), s.fine.concat());
    format!("{} {}", look(&b.options), b.shots.iter().map(|s| one(s)).collect::<Vec<_>>().join(" "))
}

/// An undo leaves the book as if that step had never been done. This is checked in the plainest way
/// there is: all other steps are done once more, from the beginning.
///
/// Photos come and are taken again; pages are taken out, put back, sorted, left out, found fine and
/// turned, and the colours of the book change. Any of it can be taken back and done again, also
/// what came before the last photos, as when somebody presses the button of a message while the
/// next page is taken. Meanwhile pages get finished.
///
/// * After an undo the book is as if there had been only the other steps, and after a redo as if
///   there had been this one as well. A photo that came is still known then, as one taken out.
/// * No photo is lost, and none belongs to two pages.
/// * What was made of a photo is never replaced by something older.
/// * All of it is there again after a restart.
#[test]
fn an_undone_step_was_never_done() {
    #[derive(Clone)]
    struct S {
        book: Book,
        steps: Steps,
        log: Vec<(Op, Is)>, // all that was ever done
        done: Vec<usize>,   // which of that can be taken back, and which done again
        undone: Vec<usize>,
        taken: usize,
        made: BTreeMap<String, i64>, // when the pages of each photo were made last
        time: i64,
    }
    #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
    enum Is {
        Done,
        Undone,
        Gone, // nobody can do it again
    }
    let first = || (book(2), Steps::default());
    let next = |s: &S, deep: usize, photos: usize, times: i64| {
        let mut v = Vec::new();
        // Pages go by the photo they had first, which they keep whatever is taken back.
        let page = |s: &Shot| s.under.last().unwrap_or(&s.id).chars().next().unwrap();
        let there: String = s.book.there().map(|s| page(s)).collect();
        let mut ops = Vec::new();
        if s.done.len() < deep {
            if s.taken < photos {
                let new = (b'a' + s.taken as u8) as char;
                ops.push(Op::Comes(new, None));
                ops.extend(there.chars().flat_map(|x| [Op::Comes(new, Some(x)), Op::Again(new, x)]));
            }
            ops.extend(there.chars().flat_map(|x| [Op::Remove(x), Op::LeaveOut(x), Op::Accept(x), Op::Turn(x)]));
            ops.extend(s.book.shots.iter().filter(|s| s.gone.is_some()).map(|s| Op::PutBack(page(s))));
            ops.extend(there.chars().skip(1).map(|x| Op::Sort(format!("{x}{}", there.replace(x, "")))));
            ops.push(Op::Color);
        }
        for op in ops {
            let mut t = s.clone();
            let n = t.steps.open().count();
            act(&mut t.book, &mut t.steps, &op);
            // What changes nothing is no step.
            if decided(&t.book) == decided(&s.book) {
                assert_eq!(t.steps.open().count(), n);
                continue;
            }
            t.taken += matches!(op, Op::Comes(..) | Op::Again(..)) as usize;
            for i in t.undone.drain(..) {
                t.log[i].1 = Is::Gone;
            }
            t.done.push(t.log.len());
            t.log.push((op.clone(), Is::Done));
            v.push((format!("{op:?}"), t));
        }
        // The last step, or one before photos that came since
        let numbers: Vec<u64> = s.steps.open().filter_map(|x| x.view().get("n")?.write(false).parse().ok()).collect();
        for (k, n) in numbers.iter().enumerate() {
            let mut t = s.clone();
            let i = t.done.remove(s.done.len() - 1 - k);
            assert!(t.steps.undo(&mut t.book, if k == 0 { None } else { Some(*n) }).is_some());
            t.undone.push(i);
            t.log[i].1 = Is::Undone;
            v.push((if k == 0 { "undo".into() } else { format!("undo {:?}", s.log[i].0) }, t));
        }
        assert_eq!(numbers.is_empty(), s.done.is_empty());
        let mut t = s.clone();
        if t.steps.redo(&mut t.book).is_some() {
            let i = t.undone.pop().unwrap();
            t.done.push(i);
            t.log[i].1 = Is::Done;
            v.push(("redo".into(), t));
        }
        if s.time < times {
            for i in 0..s.book.shots.len() {
                let mut t = s.clone();
                t.time += 1;
                let x = t.book.shot(i);
                x.enter(i as i64, Made { pages: vec![PageInfo { side: "S".into(), ..Default::default() }], way: 0, ms: t.time, dpi: None, mode: String::new() });
                t.made.insert(x.id.clone(), t.time);
                v.push((format!("{} is finished", t.book.shots[i].id), t));
            }
        }
        v
    };
    let rule = |s: &S| {
        let (mut b, mut steps) = first();
        for (op, is) in &s.log {
            if *is == Is::Done {
                act(&mut b, &mut steps, op);
            } else if let Op::Comes(c, _) = op {
                act(&mut b, &mut steps, op);
                b.take_out(&[long(*c)], true);
            }
        }
        if decided(&b) != decided(&s.book) {
            return Err(format!("the book is\n  {}\nand not\n  {}", decided(&s.book), decided(&b)));
        }
        // What somebody has taken out is never told from a capture that was undone by mistake.
        let undone = |x: &Shot| s.log.iter().any(|l| l.1 != Is::Done && matches!(l.0, Op::Comes(c, _) if x.id.starts_with(c) || x.under.iter().any(|u| u.starts_with(c))));
        if let Some(x) = s.book.shots.iter().find(|x| x.gone.is_some_and(|g| g.undone) && !undone(x)) {
            return Err(format!("{} counts as undone", x.id));
        }
        let mut all: Vec<char> = s.book.shots.iter().flat_map(|s| s.names()).map(|n| n.chars().next().unwrap()).collect();
        all.sort();
        if !all.iter().copied().eq(('a'..).take(s.taken)) {
            return Err(format!("the photos are {all:?}"));
        }
        if let Some(x) = s.book.shots.iter().find(|x| x.ms != s.made.get(&x.id).copied().unwrap_or(0)) {
            return Err(format!("{} shows pages of the time {}, but there are newer ones: {:?}", x.id, x.ms, s.made));
        }
        let again = Book::read(s.book.write().write(false).as_bytes()).unwrap();
        let names = |b: &Book| b.shots.iter().map(|s| s.names().collect::<Vec<_>>().join(",")).collect::<Vec<_>>();
        if (decided(&again), names(&again)) != (decided(&s.book), names(&s.book)) {
            return Err(format!("after a restart it is\n  {}\nand not\n  {}", decided(&again), decided(&s.book)));
        }
        Ok(())
    };
    let (b, steps) = first();
    let first = S { book: b, steps, log: Vec::new(), done: Vec::new(), undone: Vec::new(), taken: 2, made: BTreeMap::new(), time: 0 };
    far(first.clone(), |s| next(s, 12, 7, 0), rule);
    let list = |s: &S, v: &[usize]| v.iter().map(|&i| s.log[i].0.clone()).collect::<Vec<_>>();
    let known = |s: &S| s.log.iter().filter(|l| l.1 != Is::Gone || matches!(l.0, Op::Comes(..))).cloned().collect::<Vec<_>>();
    let key = |s: &S| (known(s), list(s, &s.done), list(s, &s.undone), s.made.clone(), decided(&s.book), s.book.shots.iter().map(|x| (x.under.clone(), x.also.clone())).collect::<Vec<_>>());
    let n = everywhere(first, key, |s| next(s, 3, deep() - 1, 1), rule);
    assert!(n > 10_000, "only {n} states");
}

/// Turned pages are captured only when somebody wants that and the book lies open where it goes on.
/// What the next photo is for holds for that photo and no other.
#[test]
fn a_photo_goes_where_it_was_meant_to() {
    #[derive(Clone)]
    struct Is {
        aim: Aim,
        wants: bool,                         // what the switch was set to last
        place: Option<(&'static str, char)>, // the book and the page that somebody opened, and has not left since
        coming: Option<(Pending, &'static str, Option<(&'static str, char)>)>, // a photo, and where it has to go
        away: bool,                          // the book lies open somewhere else than at its end
    }
    let first = Is { aim: Aim::default(), wants: false, place: None, coming: None, away: false };
    let next = |s: &Is| {
        let mut all = Vec::new();
        let mut does = |what: String, f: &dyn Fn(&mut Is)| {
            let mut t = s.clone();
            f(&mut t);
            all.push((what, t));
        };
        for book in ["x", "y"] {
            does(format!("open {book}"), &|t| {
                if t.aim.book != book {
                    (t.place, t.away) = (None, false);
                }
                t.aim.open(book);
            });
        }
        let book = if s.aim.book == "x" { "x" } else { "y" };
        if !s.aim.book.is_empty() {
            for (what, how) in [("retake", 'r'), ("insert", 'b')] {
                for page in ["1", "2"] {
                    does(format!("{what} {page}"), &|t| {
                        t.aim.place(if how == 'r' { page } else { "" }, if how == 'b' { page } else { "" });
                        (t.place, t.away) = (Some((page, how)), true);
                    });
                }
            }
            does("cancel".into(), &|t| {
                t.aim.place("", "");
                (t.place, t.away) = (None, false);
            });
        }
        for on in [true, false] {
            does(format!("switch {on}"), &|t| {
                t.aim.switch(on);
                t.wants = on;
                t.away &= t.place.is_some(); // whoever switches it on has gone back
            });
            does(format!("pause {on}"), &|t| t.aim.paused = on);
        }
        if s.coming.is_none() && !s.aim.book.is_empty() {
            does("press".into(), &|t| t.coming = Some((t.aim.ask("", false), book, t.place)));
            if s.aim.watches() {
                does("turn a page".into(), &|t| t.coming = Some((t.aim.ask("", true), book, None)));
            }
        }
        if let Some((p, _, meant)) = &s.coming {
            for end in [true, false] {
                does(format!("it arrives, end {end}"), &|t| {
                    t.aim.arrived(p);
                    t.aim.entered(&p.book, end);
                    if p.book == t.aim.book {
                        if *meant == t.place {
                            t.place = None;
                        }
                        t.away &= !(end && t.place.is_none());
                    }
                    t.coming = None;
                });
            }
        }
        all
    };
    let rule = |s: &Is| {
        let a = &s.aim;
        let is = |ok: bool, what: &str| if ok { Ok(()) } else { Err(format!("{what}: {a:?}, wanted {}, away {}", s.wants, s.away)) };
        is(!a.watches() || s.wants && !s.away && !a.paused, "a turned page is captured although nobody wants that now")?;
        is(a.auto || s.away || !s.wants, "nothing is captured although it was switched on")?;
        is(a.held == (s.wants && s.away), "it is not known whether to go on by itself")?;
        is((a.retake.as_str(), a.before.as_str()) == match s.place { Some((p, 'r')) => (p, ""), Some((p, _)) => ("", p), None => ("", "") }, "what the next photo is for is forgotten, or holds for one more")?;
        if let Some((p, book, meant)) = &s.coming {
            let to = match p.place() { Place::Of(p) => Some((p, 'r')), Place::Before(p) => Some((p, 'b')), Place::End => None };
            is(p.book == *book && to == *meant, "a photo goes where it was not meant to")?;
        }
        Ok(())
    };
    let key = |s: &Is| (s.aim.clone(), s.wants, s.place, s.away, s.coming.as_ref().map(|(p, b, m)| (p.book.clone(), p.replace.clone(), p.before.clone(), *b, *m)));
    everywhere(first, key, next, rule);
}

/// An order may be asked for by somebody who has not heard yet that a photo was taken again, however
/// often, or that one came or went. Every page is where they saw it then, and only what is new comes last.
#[test]
fn an_order_that_comes_late_is_still_understood() {
    let n = 4;
    let orders = (0..n).fold(vec![String::new()], |v, _| v.iter().flat_map(|s| ids(&book(n)).chars().filter(|c| !s.contains(*c)).map(|c| format!("{s}{c}")).collect::<Vec<_>>()).collect());
    assert_eq!(orders.len(), 24);
    for asked in &orders {
        for (again, went, times) in (0..1 << n).flat_map(|a| (0..=n).flat_map(move |w| [(a, w, 1), (a, w, 6)])) {
            let mut b = book(n);
            let (mut new, mut last) = ('e'.., BTreeMap::new());
            for c in ('a'..).take(n).enumerate().filter(|(i, _)| again >> i & 1 == 1).map(|c| c.1) {
                let mut was = long(c);
                for _ in 0..times {
                    let to = new.next().unwrap();
                    b.enter(shot(&long(to)), Place::Of(&was));
                    (was, _) = (long(to), last.insert(c, to));
                }
            }
            let new = new.next().unwrap();
            b.enter(shot(&long(new)), Place::End);
            let gone = ('a'..).take(n).nth(went);
            if let Some(c) = gone {
                assert!(b.take_out(&[long(c)], false));
            }
            b.arrange(&asked.chars().map(long).collect::<Vec<_>>());
            let want = |all: bool| asked.chars().filter(|c| all || Some(*c) != gone).map(|c| *last.get(&c).unwrap_or(&c)).chain([new]).collect::<String>();
            assert_eq!((ids(&b), order(&b)), (want(false), want(true)), "asked for {asked}, with {again:b} taken again {times} times and {went} gone");
        }
    }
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
        // left out. One page over both is so if both are.
        out: [bool; 2],
        done: Vec<(Shot, [bool; 2])>, // how it was before each mark
    }
    // What the pipeline makes of a photo. Which page of the photo is where is said by `core`.
    let make = |s: &mut S| {
        let page = |side: &str| PageInfo { side: side.into(), ..Default::default() };
        let mut v = if s.two { vec![page("L"), page("R")] } else { vec![page("S")] };
        if s.back {
            v.reverse();
        }
        let way = s.turned;
        s.shot.enter(0, Made { pages: v, way, ms: 0, dpi: None, mode: String::new() });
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
            t.done.push((s.shot.clone(), s.out));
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
        if let Some((was, known)) = t.done.pop() {
            (t.shot, t.out) = (t.shot.decided(&was), known);
            v.push(("undo".into(), t));
        }
        v
    };
    let rule = |s: &S| {
        let want: Vec<bool> = (0..s.shot.pages.len()).map(|i| [true, false].into_iter().enumerate().filter(|(_, left)| shown(s, *left) == i).all(|(k, _)| s.out[k])).collect();
        let is: Vec<bool> = s.shot.pages.iter().map(|p| p.hidden).collect();
        if want == is { Ok(()) } else { Err(format!("left out are {is:?}, not {want:?}")) }
    };
    let mut first = S { shot: shot(&long('a')), two: true, turned: 0, back: false, out: [false; 2], done: Vec::new() };
    make(&mut first);
    let key = |s: &S| (s.two, s.turned, s.back, s.out, s.done.iter().map(|d| (d.0.out.clone(), d.1)).collect::<Vec<_>>(), s.shot.out.clone(), s.shot.pages.iter().map(|p| p.hidden).collect::<Vec<_>>());
    let n = everywhere(first, key, next, rule);
    assert!(n > 1000, "only {n} states");
}

/// Only what somebody has seen is fine: a page that was found fine is marked again as soon as
/// anything else turns out to be wrong with it, however the photo is divided or turned by then,
/// and never for what was seen. That it could not be made again is told each time.
#[test]
fn only_what_was_seen_is_fine() {
    let page = |side: &str, flaws: usize| {
        let on = |f: &str| flaws >> FLAWS.iter().position(|x| *x == f).unwrap() & 1 == 1;
        PageInfo { side: side.into(), blurred: on("blurred"), covered: on("covered"), glare: on("glare"), torn: on("torn"), cut: on("cut"), w: if on("tiny") { 600 } else { 900 }, ..Default::default() }
    };
    let failed = 1 << FLAWS.iter().position(|x| *x == "error").unwrap();
    // The halves of the photo that a page covers which is shown as this one
    let halves = |side: &str, way: i64| if side == "S" { vec![0, 1] } else { vec![((side == "R") != (way >= 180)) as usize] };
    let mut n = 0;
    for (first, then) in ["L", "R", "S"].into_iter().flat_map(|a| ["L", "R", "S"].map(|b| (a, b))) {
        for (seen, now) in (0..1 << FLAWS.len()).flat_map(|a| (0..1 << FLAWS.len()).map(move |b| (a, b))) {
            let way = if (seen + now) % 3 == 0 { 180 } else { 0 };
            let mut s = Shot::new("20260102-115030-000001".into(), NOW.into(), 0.0, false);
            s.fine = vec!["13>20".into()];
            FLAWS.iter().enumerate().filter(|f| seen >> f.0 & 1 == 1).for_each(|(_, f)| accept(&mut s.fine, &format!("{} {f}", lying(first, way))));
            let made = |k: usize| Made { pages: vec![page(then, k)], way, ms: 0, dpi: None, mode: String::new() };
            s.enter(1, made(now));
            if now & failed > 0 {
                s.failed("why".into(), true);
            }
            let covers = halves(then, way).iter().all(|h| halves(first, way).contains(h));
            let want = now > 0 && now & !(if covers { seen } else { 0 }) == 0;
            assert_eq!(s.pages[0].fine, want, "{first} with {seen:b}, then {then} with {now:b}");
            // Nor does a restart change that.
            let kept = s.fine.clone();
            let mut b = book(0);
            b.enter(s.clone(), Place::End);
            let mut b = Book::read(b.write().write(false).as_bytes()).unwrap();
            assert_eq!((&b.shots[0].fine, b.shots[0].pages[0].fine), (&kept, want));
            let mut again = book(0);
            again.enter(s, Place::End);
            again.ask(None, |_| {}, |_, _| None);
            let s = again.shot(0);
            assert!(s.fine.contains(&"13>20".to_string()) && s.pages[0].fine == (now & !failed > 0 && covers && now & !failed & !seen == 0));
            s.failed("again".into(), true);
            assert!(!s.pages[0].fine, "a failure was not told");
            // Taken again, it may look wrong as before, but what is missing before it is the same.
            if seen == now {
                b.enter(Shot::new("20260102-115031-000002".into(), NOW.into(), 0.0, false), Place::Of(&s.id));
                assert_eq!(b.shots[0].fine, ["13>20"]);
            }
            n += 1;
        }
    }
    assert_eq!(n, 9 << 14);
}

/// What can be left out of the way the files of pages are looked after. Each has been a mistake
/// once, or could be the next one.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Without {
    Nothing,
    /// Pages are entered without a look at what is asked for by now.
    Waiting,
    /// Pages count as made as soon as some of their files are there.
    Marker,
    /// What is in work is deleted as well where the disk is full.
    Busy,
    /// So are the pages that an export is going to write.
    Holding,
    /// A photo is shown again without a look at whether its pages are still there.
    Checking,
    /// Pages are made although they are there.
    Knowing,
}

/// Pages are made, shown, exported, and deleted where the disk is full, by several threads at once,
/// while somebody changes how they look, takes the photo out or again, and takes any of that back.
/// The app may end at any time. Every order in which their steps can follow each other is tried.
///
/// * The files of the pages that are shown are there, always, and all of them.
/// * So are those of an export, until it is done.
/// * When all have finished, the pages are those that were asked for last.
///
/// Here the threads and the files are a model: one letter for each step that others can come
/// between. What is decided is decided by the code of the app.
fn pages_and_their_files(without: Without, left: usize) -> usize {
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    enum At {
        Begun,
        Half,
        Whole,
    }
    #[derive(Clone, PartialEq, Eq, Hash)]
    enum Export {
        None,
        Begins,
        Writes(Vec<(String, i64)>),
    }
    #[derive(Clone)]
    struct S {
        book: Book, // with a single page
        steps: Steps,
        files: BTreeMap<(String, i64), bool>, // of which photo with which name, and whether that is all of them
        worker: Option<(String, i64, At)>,    // more of them would be at other photos
        export: Export,
        left: usize, // what the user is still going to do
        exports: u8,
        full: u8,
        ends: u8,
    }
    let made = || Made { pages: vec![PageInfo { side: "S".into(), ..Default::default() }], way: 0, ms: 0, dpi: None, mode: String::new() };
    let ask = |t: &mut S, was: Option<&Book>| {
        let whole = |id: &str, name: i64| t.files.get(&(id.to_string(), name)).copied();
        let check = |s: &mut std::sync::Arc<Shot>| {
            if without != Without::Checking {
                Shot::check(s, s.made >= 0 && whole(&s.id, s.made) != Some(true), false);
            }
        };
        t.book.ask(was, check, |id, name| whole(id, name).filter(|all| *all || without == Without::Marker).map(|_| made()));
    };
    let clear = |t: &mut S, busy: &[String]| {
        let book = &t.book;
        t.files.retain(|(id, name), _| !needless(&format!("{id}_r{name}_0.jpg"), book, busy));
    };
    let next = |s: &S| {
        let mut v: Vec<(String, S)> = Vec::new();
        let mut step = |what: &str, f: &dyn Fn(&mut S)| {
            let mut t = s.clone();
            f(&mut t);
            v.push((what.to_string(), t));
        };
        // The user. Whatever changes the book asks for the pages at once.
        if s.left > 0 {
            let mut user = |what: &str, f: &dyn Fn(&mut S)| step(what, &|t| {
                f(t);
                t.left -= 1;
                ask(t, Some(&s.book));
            });
            let shown = s.book.there().next().and_then(|s| s.id.chars().next());
            if let Some(x) = shown {
                user("change the look", &|t| act(&mut t.book, &mut t.steps, &Op::Color));
                user("take it out", &|t| act(&mut t.book, &mut t.steps, &Op::Remove(x)));
                let new = (b'a' + s.book.shots[0].names().count() as u8) as char;
                user("take it again", &|t| act(&mut t.book, &mut t.steps, &Op::Again(new, x)));
            }
            if s.book.shots[0].gone.is_some() {
                user("put it back", &|t| act(&mut t.book, &mut t.steps, &Op::PutBack('a')));
            }
            if s.steps.open().next().is_some() {
                user("undo", &|t| assert!(t.steps.undo(&mut t.book, None).is_some()));
            }
            if s.steps.again().is_some() {
                user("redo", &|t| assert!(t.steps.redo(&mut t.book).is_some()));
            }
        }
        // The worker
        let busy: Vec<String> = s.worker.iter().map(|w| w.0.clone()).filter(|_| without != Without::Busy).collect();
        match &s.worker {
            None => {
                if let Some(x) = s.book.there().find(|x| x.status == Status::Queued) {
                    // They may be there from another time, and are left alone then.
                    let whole = s.files.get(&(x.id.clone(), x.rev)) == Some(&true) && without != Without::Knowing;
                    step("work begins", &|t| t.worker = Some((x.id.clone(), x.rev, if whole { At::Whole } else { At::Begun })));
                }
            }
            Some((id, name, At::Begun)) => step("some pages are written", &|t| {
                t.files.insert((id.clone(), *name), false);
                t.worker = Some((id.clone(), *name, At::Half));
            }),
            Some((id, name, At::Half)) => {
                step("all pages are written", &|t| {
                    // If somebody has deleted the first ones, these are not all.
                    let all = t.files.contains_key(&(id.clone(), *name));
                    t.files.insert((id.clone(), *name), all);
                    t.worker = Some((id.clone(), *name, At::Whole));
                });
                if s.full > 0 && s.export == Export::None {
                    step("it finds no room", &|t| {
                        t.full -= 1;
                        clear(t, &busy);
                        t.worker = None;
                    });
                }
            }
            Some((id, name, At::Whole)) => step("the pages are entered", &|t| {
                if let Some(i) = t.book.shots.iter().position(|s| s.id == *id && (s.waits(*name) || without == Without::Waiting)) {
                    t.book.shot(i).enter(*name, made());
                }
                t.worker = None;
            }),
        }
        // Another one, at another book
        if s.full > 0 && (s.export == Export::None || without == Without::Holding) {
            step("another photo finds no room", &|t| {
                t.full -= 1;
                clear(t, &busy);
            });
        }
        match &s.export {
            Export::None if s.exports > 0 => step("an export begins", &|t| (t.export, t.exports) = (Export::Begins, t.exports - 1)),
            Export::None => {}
            Export::Begins => step("it notes the pages", &|t| t.export = Export::Writes(t.book.there().filter(|s| s.status == Status::Done).map(|s| (s.id.clone(), s.made)).collect())),
            Export::Writes(_) => step("it is done", &|t| t.export = Export::None),
        }
        if s.ends > 0 {
            for lost in s.files.keys().map(Some).chain([None]) {
                step(if lost.is_some() { "the power goes, and a file with it, and the app starts" } else { "the app ends and starts" }, &|t| {
                    (t.ends, t.worker, t.export, t.steps) = (t.ends - 1, None, Export::None, Steps::default());
                    if let Some(f) = lost {
                        t.files.insert(f.clone(), false);
                    }
                    t.book = Book::read(t.book.write().write(false).as_bytes()).unwrap();
                    clear(t, &[]);
                    ask(t, None);
                });
            }
        }
        v
    };
    let rule = |s: &S| {
        let whole = |id: &str, name: i64| s.files.get(&(id.to_string(), name)) == Some(&true);
        if let Some(x) = s.book.there().find(|x| x.made >= 0 && !whole(&x.id, x.made)) {
            return Err(format!("the pages shown are {} {}, the files {:?}", x.id, x.made, s.files));
        }
        if let Export::Writes(pages) = &s.export {
            if let Some(p) = pages.iter().find(|p| !whole(&p.0, p.1)) {
                return Err(format!("the export writes {p:?}, the files are {:?}", s.files));
            }
        }
        if s.worker.is_none() {
            if let Some(x) = s.book.there().find(|x| x.status != Status::Queued && x.made != super::book::name(s.book.look(x), false)) {
                return Err(format!("nobody makes the pages of {}, which shows {}", x.id, x.made));
            }
        }
        Ok(())
    };
    let mut first = S { book: book(1), steps: Steps::default(), files: BTreeMap::new(), worker: None, export: Export::None, left, exports: 1, full: 1, ends: 1 };
    ask(&mut first, None);
    let shots = |b: &Book| b.shots.iter().map(|s| (s.id.clone(), s.under.clone(), s.also.clone(), s.rev, s.made, s.status as u8, s.gone.is_some())).collect::<Vec<_>>();
    let steps = |s: &Steps| (s.open().count(), s.again().is_some());
    // Where an undo leads to is part of a state as well.
    let trail = |s: &S| {
        let (mut b, mut t, mut v) = (s.book.clone(), s.steps.clone(), Vec::new());
        while t.undo(&mut b, None).is_some() {
            v.push(decided(&b));
        }
        let (mut b, mut t) = (s.book.clone(), s.steps.clone());
        while t.redo(&mut b).is_some() {
            v.push(decided(&b));
        }
        v
    };
    let key = |s: &S| (shots(&s.book), decided(&s.book), steps(&s.steps), trail(s), s.files.clone(), s.worker.clone(), s.export.clone(), (s.left, s.exports, s.full, s.ends));
    everywhere(first, key, next, rule)
}

#[test]
fn files_are_there_as_long_as_somebody_needs_them() {
    let n = pages_and_their_files(Without::Nothing, deep());
    assert!(n > 10_000, "only {n} states");
}

/// A proof that nothing can break shows nothing. Without any one of the precautions there has to be
/// a way to a mistake.
#[test]
fn every_precaution_is_needed() {
    for (w, steps) in [(Without::Waiting, 4), (Without::Marker, 4), (Without::Busy, 4), (Without::Holding, 4), (Without::Checking, 4), (Without::Knowing, 5)] {
        let r = std::panic::catch_unwind(|| pages_and_their_files(w, steps));
        let why = r.expect_err(&format!("it does without {w:?} as well"));
        println!("without {w:?}: {}\n", why.downcast_ref::<String>().unwrap());
    }
}

/// A library on the disk whose photos go by letters: the last byte of the file is one.
struct Desk {
    root: PathBuf,
    lib: Option<Library>,
    next: u8,
}

/// Everything that changes a book or where it is
const DEEDS: [&str; 12] = ["take one", "take one before b", "take b again", "undo", "redo", "remove b", "remove b and c", "put back", "leave b out", "sort", "throw the other book away", "bring it back"];

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn photo(letter: u8) -> Vec<u8> {
    let mut b = crate::jpeg::encode(&[200; 16 * 16 * 3], 16, 16, 3, 80).unwrap();
    b.push(letter);
    b
}
fn letter(p: &Path) -> char {
    fs::read(p).ok().and_then(|b| b.last().copied()).map_or('?', char::from)
}
fn read(root: &Path) -> Library {
    // Another test that starts a program right now holds our lock for the moment until it runs.
    for _ in 0..200 {
        match Library::read(root, Default::default(), None) {
            Err(e) if e == super::msg::IN_USE => std::thread::sleep(std::time::Duration::from_millis(5)),
            r => return r.unwrap(),
        }
    }
    panic!("the library stays locked");
}

impl Desk {
    fn folder() -> PathBuf {
        static N: AtomicUsize = AtomicUsize::new(0);
        std::env::temp_dir().join(format!("flatspread-proof-{}-{}", std::process::id(), N.fetch_add(1, SeqCst)))
    }
    /// Two books: a, b, c and d are in the first one, y and z in the other. A page of c is left out
    /// of exports, and b and c have laser images.
    fn new() -> Desk {
        let root = Desk::folder();
        let l = read(&root);
        for (title, letters) in [("first", "abcd"), ("other", "yz")] {
            let id = l.create(title).ok().unwrap().id;
            for x in letters.bytes() {
                let new = l.add(&id, &photo(x), Place::End, true, Default::default()).ok().unwrap().id;
                if b"bc".contains(&x) {
                    l.add_laser(&id, &new, &photo(x), None).ok().unwrap();
                }
                if x == b'c' {
                    l.mark(&id, &[(new, "L".into())], true, &[], Word::default()).ok().unwrap();
                }
            }
        }
        Desk { root, lib: Some(l), next: b'm' }
    }
    /// The same on a disk of its own. Files are never written to, so they need no copies.
    fn copy(&self) -> Desk {
        let mut d = self.copy_files();
        d.again();
        d
    }
    /// Only the files, for a start that is yet to come
    fn copy_files(&self) -> Desk {
        fn go(a: &Path, b: &Path) {
            fs::create_dir_all(b).unwrap();
            for e in fs::read_dir(a).unwrap().flatten() {
                let to = b.join(e.file_name());
                if e.path().is_dir() { go(&e.path(), &to) } else if e.path().extension().is_some_and(|e| e == "tmp") { fs::copy(e.path(), to).map(|_| ()).unwrap() } else if e.file_name() != ".lock" { fs::hard_link(e.path(), to).unwrap() }
            }
        }
        let root = Desk::folder();
        go(&self.root, &root);
        Desk { lib: None, root, next: b'm' }
    }
    fn book(&self, title: &str) -> Option<Book> {
        let l = self.lib.as_ref().unwrap();
        l.list().into_iter().find(|b| b.title == title).map(|b| l.snapshot(&b.id).ok().unwrap())
    }
    /// Does one of `DEEDS`, or returns nothing if there is nothing to do.
    fn does(&mut self, deed: &str) -> Option<Result<(), Fail>> {
        let first = self.book("first")?;
        let other = self.book("other");
        let l = self.lib.as_ref().unwrap();
        let named = |x: char| first.there().find(|s| letter(&l.photo_path(&first.id, &s.id, ".jpg")) == x).map(|s| s.id.clone());
        let mut take = |at: Place| {
            self.next += 1;
            l.add(&first.id, &photo(self.next), at, true, Default::default()).map(|_| ())
        };
        let (word, any) = (Word::default(), |k: &str| matches!(l.steps(&first.id).get(k), Some(Json::Arr(v)) if !v.is_empty()));
        Some(match deed {
            "take one" => take(Place::End),
            "import one" => {
                self.next += 1;
                l.add(&first.id, &photo(self.next), Place::End, false, Default::default()).map(|_| ())
            }
            "take one before b" => take(Place::Before(&named('b')?)),
            "take b again" => take(Place::Of(&named('b')?)),
            "undo" | "redo" if !any(deed) => return None,
            "undo" | "redo" => l.turn(&first.id, deed == "undo", None).map(|_| ()),
            "remove b" => l.remove(&first.id, &[named('b')?], word).map(|_| ()),
            "remove b and c" => l.remove(&first.id, &[named('b')?, named('c')?], word).map(|_| ()),
            "put back" => l.restore(&first.id, &[first.shots.iter().rfind(|s| s.gone.is_some())?.id.clone()], word).map(|_| ()),
            "leave b out" => l.mark(&first.id, &[(named('b')?, "L".into())], true, &[], word).map(|_| ()),
            "sort" => l.arrange(&first.id, &first.there().map(|s| s.id.clone()).rev().collect::<Vec<_>>(), word).map(|_| ()),
            "throw the other book away" => l.discard(&other?.id, false),
            _ => l.unbin(&l.binned().first()?.0),
        })
    }
    /// What is in which book, in its order; what was taken out is in brackets where it was, and a
    /// star is on what is left out of exports.
    fn view(&self) -> BTreeMap<String, String> {
        let l = self.lib.as_ref().unwrap();
        let one = |b: &Book, s: &Shot| {
            let x = format!("{}{}", letter(&l.photo_path(&b.id, &s.id, ".jpg")), if s.out.is_empty() { "" } else { "*" });
            if s.gone.is_some() { format!("({x})") } else { x }
        };
        l.list().into_iter().map(|b| l.snapshot(&b.id).ok().unwrap()).map(|b| (b.title.clone(), b.shots.iter().map(|s| one(&b, s)).collect())).collect()
    }
    /// Each photo on the disk belongs to one page, its laser image is known, and nothing is named
    /// that is not there.
    fn rule(&self) -> Result<(), String> {
        let l = self.lib.as_ref().unwrap();
        for b in l.list().iter().map(|b| l.snapshot(&b.id).ok().unwrap()) {
            let files: BTreeSet<String> = fs::read_dir(self.root.join(&b.id).join("raw")).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).filter(|n| !n.ends_with(".place")).collect();
            let known: Vec<&str> = b.shots.iter().flat_map(|s| s.names()).collect();
            let there: Vec<&str> = files.iter().filter(|f| !f.contains(".laser")).filter_map(|f| f.strip_suffix(".jpg")).collect();
            let mut sorted = known.clone();
            sorted.sort();
            if sorted != there {
                return Err(format!("{} knows {known:?}, but there are {files:?}", b.title));
            }
            if let Some(s) = b.shots.iter().find(|s| s.laser != files.contains(&format!("{}.laser.jpg", s.id))) {
                return Err(format!("the laser image of {} is there, or is not: {files:?}", s.id));
            }
        }
        Ok(())
    }
    /// Ends the app without a word, and starts it again.
    fn again(&mut self) {
        self.lib = None;
        self.lib = Some(read(&self.root));
    }
    /// All letters whose photo is on the disk, wherever.
    fn letters(&self) -> BTreeSet<char> {
        let dirs = fs::read_dir(&self.root).unwrap().flatten().map(|b| b.path().join("raw"));
        dirs.flat_map(|d| fs::read_dir(d).into_iter().flatten().flatten()).filter(|e| e.path().extension().is_some_and(|e| e == "jpg")).map(|e| letter(&e.path())).collect()
    }
}

/// Runs `f` for each of these on all cores. It says what went wrong.
fn each<T: Sync>(all: &[T], f: impl Fn(&T) -> Result<usize, String> + Sync) -> usize {
    let (at, n) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let bad = std::sync::Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(2, |n| n.get().min(4)) {
            s.spawn(|| {
                fault::plan(None);
                fault::over();
                while let Some(x) = all.get(at.fetch_add(1, SeqCst)) {
                    match f(x) {
                        Ok(k) => drop(n.fetch_add(k, SeqCst)),
                        Err(e) => bad.lock().unwrap().push(e),
                    }
                }
            });
        }
    });
    let mut bad = bad.into_inner().unwrap();
    bad.sort_by_key(|b| b.len());
    assert!(bad.is_empty(), "{} things go wrong, such as\n{}", bad.len(), bad[..bad.len().min(12)].join("\n"));
    n.into_inner()
}

/// All that can be done one after the other, this many times
fn deeds(many: usize) -> Vec<Vec<&'static str>> {
    let mut all: Vec<Vec<&str>> = vec![vec![]];
    for _ in 0..many {
        all = all.iter().flat_map(|w| DEEDS.iter().map(|d| [&w[..], &[d]].concat())).collect();
    }
    all
}

/// This is no model: the app itself changes real files, and is stopped at every single step of it.
/// After the next start it either has done what it was at, or has not begun: every photo is there
/// once, in its place, in the right book, and marked as before. The same holds if that start is
/// stopped at any step as well, or the disk refuses something then.
#[test]
fn it_may_end_at_any_step() {
    let start = Desk::new();
    let long = if deep() > 4 { 3 } else { 2 };
    let n = each(&(1..=long).flat_map(deeds).collect::<Vec<_>>(), |way| {
        let (last, before) = way.split_last().unwrap();
        let run = |at: Option<(usize, Kind)>| -> Option<(Desk, BTreeMap<String, String>, bool, usize)> {
            let mut d = start.copy();
            for w in before {
                d.does(w)?.ok().unwrap();
            }
            let was = d.view();
            fault::plan(at);
            let r = catch_unwind(AssertUnwindSafe(|| d.does(last)));
            let steps = fault::over();
            if let Ok(r) = &r {
                r.as_ref()?;
            }
            Some((d, was, r.is_ok(), steps))
        };
        let Some((mut d, was, _, steps)) = run(None) else { return Ok(0) };
        let is = d.view();
        d.rule().map_err(|e| format!("{way:?}: {e}"))?;
        d.again();
        if d.view() != is {
            return Err(format!("{way:?}: it was {is:?}, and after a start it is {:?}", d.view()));
        }
        let mut n = 1;
        for k in 0..steps {
            let (mut d, ..) = run(Some((k, Kind::Ends))).unwrap();
            d.lib = None;
            let there = d.letters();
            let left = d.copy_files();
            let check = |d: &Desk, what: &str| {
                let v = d.view();
                d.rule().map_err(|e| format!("{way:?}, ended at {k}{what}: {e}\n  {v:?}"))?;
                if v != was && v != is {
                    return Err(format!("{way:?}, ended at {k}{what}: it is {v:?}\n  and neither {was:?}\n  nor {is:?}"));
                }
                if d.letters() != there {
                    return Err(format!("{way:?}, ended at {k}{what}: of {there:?} only {:?} are left", d.letters()));
                }
                Ok(v)
            };
            fault::plan(None);
            d.again();
            let more = fault::over();
            let v = check(&d, "")?;
            for (m, kind) in (0..more).flat_map(|m| [Kind::Ends, Kind::Full, Kind::Shut, Kind::Once].map(|k| (m, k))) {
                let mut e = left.copy_files();
                fault::plan(Some((m, kind)));
                let _ = catch_unwind(AssertUnwindSafe(|| e.again()));
                fault::over();
                let same = |e: &Desk, what: &str| {
                    let what = format!(", and then {kind:?} at {m}{what}");
                    let w = check(e, &what)?;
                    if v == w { Ok(()) } else { Err(format!("{way:?}, ended at {k}{what}: it is {w:?}, not {v:?}")) }
                };
                if kind != Kind::Ends {
                    same(&e, "")?;
                }
                e.again();
                same(&e, ", and once more")?;
                n += 1;
            }
            n += 1;
        }
        Ok(n)
    });
    println!("{n} ends");
    assert!(n > 500, "only {n}");
}

/// The disk can be full from any step on, or refuse everything, or only that one step may fail.
///
/// * What reports a failure has changed nothing.
/// * What was done holds, although it cannot be saved: each photo is there once.
/// * If the app ends then, no photo is lost or there twice, and each book is as it was at some time
///   before or after one of the steps.
/// * If there is room again instead, all is saved as it is by then, also if the book is thrown away.
#[test]
fn the_disk_may_be_full_from_any_step() {
    let start = Desk::new();
    let long = if deep() > 4 { 3 } else { 2 };
    let n = each(&(1..=long).flat_map(deeds).collect::<Vec<_>>(), |way| {
        let mut n = 0;
        for kind in [Kind::Full, Kind::Shut, Kind::Once] {
            for k in 0.. {
                let mut d = start.copy();
                let tell = |e: String| Err(format!("{way:?}, {kind:?} from {k}: {e}"));
                fault::plan(Some((k, kind)));
                let mut there = d.letters();
                let (mut bad, mut failed) = (None, false);
                let mut seen = vec![d.view()];
                for w in way {
                    let was = d.view();
                    match d.does(w) {
                        None if failed => {} // that would have been the first step for it
                        None => {
                            fault::over();
                            return Ok(0);
                        }
                        Some(Ok(())) => {
                            there = d.letters();
                            seen.push(d.view());
                        }
                        Some(Err(e)) => {
                            failed = true;
                            if d.view() != was {
                                bad = Some(format!("{w} fails with {}, but {was:?} is {:?}", e.msg, d.view()));
                            }
                        }
                    }
                }
                let steps = fault::over();
                if let Some(e) = bad {
                    return tell(e);
                }
                if k >= steps {
                    break; // it was never reached
                }
                n += 1;
                let is = d.view();
                // One way: it ends.
                d.again();
                if let Err(e) = d.rule() {
                    return tell(format!("{e}\n  {is:?} became {:?}", d.view()));
                }
                let v = d.view();
                // Where nothing can be saved any more, a photo that came is still entered, but without
                // what was done between.
                let known = |b: &str| seen.iter().any(|s| s.get(b) == v.get(b));
                if let Some(b) = is.keys().chain(v.keys()).find(|b| kind == Kind::Once && !known(b)) {
                    return tell(format!("{b} was never as it is in {v:?}, but {seen:?}"));
                }
                if d.letters() != there {
                    return tell(format!("of {there:?} only {:?} are left", d.letters()));
                }
                // The other: there is room again. The same once more, as the app was ended above.
                let mut e = start.copy();
                fault::plan(Some((k, kind)));
                way.iter().for_each(|w| drop(e.does(w)));
                fault::over();
                let l = e.lib.as_ref().unwrap();
                l.catch_up();
                if l.trouble().is_some() || l.unsaved() {
                    return tell(format!("{:?} stays", l.trouble()));
                }
                let v = e.view();
                if v != is {
                    return tell(format!("it was {is:?}, but is {v:?}"));
                }
                if let Err(x) = e.rule() {
                    return tell(format!("with room again, {x}"));
                }
                e.again();
                if e.view() != v {
                    return tell(format!("{v:?} was not saved, it is {:?}", e.view()));
                }
                // Or the book is thrown away then, and somebody gets it out of the trash.
                let mut e = start.copy();
                fault::plan(Some((k, kind)));
                way.iter().for_each(|w| drop(e.does(w)));
                fault::over();
                let id = e.book("first").unwrap().id;
                e.lib.as_ref().unwrap().discard(&id, false).ok().unwrap();
                e.lib = None;
                fs::remove_file(e.root.join(id).join(super::library::BIN)).unwrap();
                e.again();
                if e.view().get("first") != is.get("first") {
                    return tell(format!("thrown away as {is:?}, it is {:?}", e.view()));
                }
                // Or that happens at once, and there is room again only while it is away.
                let mut e = start.copy();
                fault::plan(Some((k, kind)));
                way.iter().for_each(|w| drop(e.does(w)));
                fault::over();
                let (id, l) = (e.book("first").unwrap().id, e.lib.as_ref().unwrap());
                let block = e.root.join(&id).join("book.json.tmp");
                fs::create_dir(&block).unwrap();
                l.discard(&id, false).ok().unwrap();
                fs::remove_dir(&block).unwrap();
                l.unbin(&id).ok().unwrap();
                if l.unsaved() || l.trouble().is_some() {
                    return tell(format!("got back, {:?} stays", l.trouble()));
                }
                e.again();
                if e.view().get("first") != is.get("first") {
                    return tell(format!("got back as {is:?}, it is {:?}", e.view()));
                }
            }
        }
        Ok(n)
    });
    println!("{n} times");
    assert!(n > 1000, "only {n}");
}

/// Another program may change a book at any time between two things that are done to it, also while
/// some of these could not be saved.
///
/// * What it wrote stays, whatever is done then, and also when the app ends.
/// * Whoever changes that book afterwards is told that it was not done.
/// * A photo that comes meanwhile is in the book after the next start, and none is lost. One that
///   is refused leaves nothing behind.
#[test]
fn what_another_program_writes_stays() {
    let start = Desk::new();
    let imports = DEEDS.iter().map(|d| vec![*d, "import one"]).chain([vec!["import one"], vec!["import one", "import one"]]);
    let n = each(&(1..=2).flat_map(deeds).chain(imports).collect::<Vec<_>>(), |way| {
        let mut n = 0;
        // Before one of them, or behind all; with a disk that took what came before, or did not
        for (k, shut) in (0..=way.len()).flat_map(|k| [(k, false), (k, true)]) {
            let mut d = start.copy();
            let tell = |e: String| Err(format!("{way:?}, changed before step {k}{}: {e}", if shut { ", unsaved" } else { "" }));
            let id = d.book("first").unwrap().id;
            let file = d.root.join(&id).join("book.json");
            let mut theirs = Vec::new();
            let mut change = || {
                theirs = String::from_utf8(fs::read(&file).unwrap()).unwrap().replace("\"first\"", "\"theirs\"").into_bytes();
                fs::remove_file(&file).unwrap(); // it is shared with the copies
                fs::write(&file, &theirs).unwrap();
            };
            if shut {
                fault::plan(Some((0, Kind::Shut)));
            }
            for (i, w) in way.iter().enumerate() {
                if i == k {
                    fault::over();
                    change();
                }
                let was = d.letters();
                match d.does(w) {
                    None => {
                        fault::over();
                        return Ok(0);
                    }
                    Some(Err(_)) if d.letters() != was => return tell(format!("{w} was refused, but of {was:?} it made {:?}", d.letters())),
                    Some(Ok(())) if i >= k && !["take", "throw", "bring"].iter().any(|x| w.starts_with(x)) => return tell(format!("{w} counts as done")),
                    _ => {}
                }
            }
            if k == way.len() {
                fault::over();
                change();
            }
            let there = d.letters();
            d.lib.as_ref().unwrap().catch_up();
            if fs::read(&file).unwrap() != theirs {
                return tell("it was written over".into());
            }
            d.again();
            if let Err(e) = d.rule() {
                return tell(e);
            }
            if d.letters() != there || d.book("theirs").is_none() {
                return tell(format!("it is {:?}", d.view()));
            }
            n += 1;
        }
        Ok(n)
    });
    println!("{n} times");
    assert!(n > 100, "only {n}");
}

/// The panel for the folder of exports always begins in one that is there: in the chosen one if it
/// can. Only our own is ever made for that.
#[test]
fn the_panel_for_exports_begins_where_something_is() {
    let [mine, own, library] = ["/disk/mine", "/library/exports", "/library"].map(Path::new);
    type Begin<'a> = dyn Fn(Option<&'a Path>, &dyn Fn(&Path) -> bool, &mut dyn FnMut(&Path)) -> &'a Path + 'a;
    let wrong = |begin: &Begin| {
        let mut wrong = 0;
        for case in 0..16 {
            let [chosen, away, made, full] = [1, 2, 4, 8].map(|b| case & b != 0);
            let there = std::cell::RefCell::new(BTreeSet::from([library]));
            there.borrow_mut().extend([(!away).then_some(mine), made.then_some(own)].into_iter().flatten());
            let mut anew = vec![];
            let from = begin(chosen.then_some(mine), &|p| there.borrow().contains(p), &mut |p| {
                anew.push(p.to_path_buf());
                if !full && p == own {
                    there.borrow_mut().insert(own);
                }
            });
            let right = there.borrow().contains(from) && anew.iter().all(|p| p == own) && (from == mine) == (chosen && !away) && (from != library || full);
            wrong += !right as usize;
        }
        wrong
    };
    assert_eq!(wrong(&|c, there, make| beginning(c, own, library, there, make)), 0);
    // The check notices what each precaution is for.
    assert!(wrong(&|c, _, _| c.unwrap_or(own)) > 0, "it goes where nothing is");
    assert!(wrong(&|c, there, make| beginning(c, own, library, &|p| p == mine || there(p), make)) > 0, "a disk that is away counts as there");
    assert!(wrong(&|c, there, _| beginning(c, own, library, there, &mut |_| ())) > 0, "our own is not made");
}

/// What is put into somebody's folder harms nothing there: neither what was there before nor what
/// came at any moment meanwhile, whatever fails. It gets a name of its own. If it does not get
/// there, nothing of it stays; if the app ends amid it, nothing but its own unfinished file.
#[test]
fn an_export_harms_nothing_that_is_there() {
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Is {
        Nothing,
        File,
        Folder,
        Link, // to nowhere
    }
    use Is::*;
    let what = |p: &Path| match fs::symlink_metadata(p) {
        Err(_) => String::new(),
        Ok(m) if m.is_symlink() => "a link".into(),
        Ok(m) if m.is_dir() => format!("a folder of {:?}", fs::read_dir(p).unwrap().flatten().map(|e| fs::read_to_string(e.path()).unwrap()).collect::<Vec<_>>()),
        Ok(_) => format!("a file: {}", fs::read_to_string(p).unwrap()),
    };
    // Somebody else, too, makes only what is not there yet.
    fn put(p: &Path, is: Is) {
        let _ = match is {
            Nothing => return,
            File => fs::File::create_new(p).and_then(|mut f| std::io::Write::write_all(&mut f, b"theirs")),
            Folder => fs::create_dir(p).and_then(|_| fs::write(p.join("1.jpg"), "theirs")),
            Link => std::os::unix::fs::symlink("/nowhere", p),
        };
    }
    let some = |end: Option<&str>| {
        let (root, mut n) = (Desk::folder(), 0);
        let names: Vec<String> = ["x", "x (2)"].iter().flat_map(|x| ["", ".tmp"].map(|t| format!("{x}{}{t}", end.unwrap_or("")))).collect();
        let mut run = |first: &[Is; 4], comes: Option<(usize, usize, Is)>, bad: Option<(usize, Kind)>| -> usize {
            n += 1;
            let _ = fs::remove_dir_all(&root);
            fs::create_dir(&root).unwrap();
            let at: Vec<PathBuf> = names.iter().map(|n| root.join(n)).collect();
            at.iter().zip(first).for_each(|(p, is)| put(p, *is));
            let theirs = std::rc::Rc::new(std::cell::RefCell::new(at.iter().map(|p| what(p)).collect::<Vec<_>>()));
            if let Some((step, k, is)) = comes {
                let (p, theirs) = (at[k].clone(), theirs.clone());
                fault::meanwhile(Some(Box::new(move |n| {
                    if n == step && fs::symlink_metadata(&p).is_err() {
                        put(&p, is);
                        theirs.borrow_mut()[k] = if is == File { "a file: theirs".into() } else if is == Link { "a link".into() } else { "a folder of [\"theirs\"]".into() };
                    }
                })));
            }
            fault::plan(bad);
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                super::library::put_new(&root, "x", end, |tmp| {
                    crate::sys::fill()?;
                    let to = if end.is_some() { tmp.to_path_buf() } else { tmp.join("1.jpg") };
                    fs::write(to, "ours")?;
                    crate::sys::fill()?;
                    Ok(())
                })
            }));
            let steps = fault::over();
            fault::meanwhile(None);
            let theirs = theirs.borrow();
            let tell = |e: &str| panic!("{e}: {names:?} were {first:?}, {comes:?} came, {bad:?}; now {:?}", at.iter().map(|p| what(p)).collect::<Vec<_>>());
            if at.iter().zip(theirs.iter()).any(|(p, t)| !t.is_empty() && what(p) != *t) {
                tell("something was harmed");
            }
            let ours: Vec<PathBuf> = fs::read_dir(&root).unwrap().flatten().map(|e| e.path()).filter(|p| at.iter().zip(theirs.iter()).all(|(q, t)| t.is_empty() || p != q)).collect();
            let whole = if end.is_some() { "a file: ours" } else { "a folder of [\"ours\"]" };
            match r {
                Ok(Ok((p, ()))) if ours != [p.clone()] || what(&p) != whole || p.to_string_lossy().ends_with(".tmp") => tell("it is not there, or something else is"),
                Ok(Err(_)) if bad.is_none() => tell("it failed for no reason"),
                Ok(Err(_)) if !ours.is_empty() => tell("something was left behind"),
                Err(_) if ours.iter().any(|p| what(p) == whole && !p.to_string_lossy().ends_with(".tmp")) => tell("it is there, though the app had ended"),
                Err(_) if ours.iter().filter(|p| !p.to_string_lossy().ends_with(".tmp")).any(|p| !["a file: ", "a folder of []"].contains(&what(p).as_str())) => tell("half of it is there as if it were all"),
                _ => {}
            }
            steps
        };
        for i in 0..256 {
            let first = [0, 2, 4, 6].map(|k| [Nothing, File, Folder, Link][i >> k & 3]);
            let steps = run(&first, None, None);
            for step in 0..steps {
                for kind in [Kind::Ends, Kind::Full, Kind::Once] {
                    run(&first, None, Some((step, kind)));
                }
                for k in 0..4 {
                    for is in [File, Folder, Link] {
                        run(&first, Some((step, k, is)), None);
                        // Both, where that adds anything
                        if first.iter().all(|f| [Nothing, File].contains(f)) && is != Link {
                            for later in step..steps + 2 {
                                for kind in [Kind::Ends, Kind::Once] {
                                    run(&first, Some((step, k, is)), Some((later, kind)));
                                }
                            }
                        }
                    }
                }
            }
        }
        let _ = fs::remove_dir_all(&root);
        n
    };
    let n = some(Some(".pdf")) + some(None);
    println!("{n} times");
    assert!(n > 50_000, "only {n}");
}
