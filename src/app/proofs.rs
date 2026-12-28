//! Rules that must hold whatever is done in whatever order.
//!
//! These are no examples: every state that can be reached is visited. The books are changed by the
//! code of the app itself, not by a model of it. What bounds them is the number of photos and of
//! steps to undo, which is small. docs/verification.md says how far each goes.

use super::book::{accept, carry, decide, dress, lying, Book, Looks, PageInfo, Place, Shot, Status, FLAWS};
use super::library::{unused, Library};
use super::Fail;
use crate::core::{pipeline::ColorMode, Options};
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
    for _ in 0..FAR {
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
const FAR: usize = 20_000;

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
type Key = (String, Vec<(usize, String, bool)>);
fn key(b: &Book) -> Key {
    (ids(&b.shots), b.removed.iter().map(|r| (r.place, r.shot.id.clone(), r.undone)).collect())
}

/// Pages come, are taken out and put back in any order, and moved in between.
///
/// * No photo is lost, and none is there twice.
/// * A new one is behind all others, also behind those that were taken out before it came.
/// * Taking one out, or putting one back, changes nothing about the order of all the others,
///   whether they are in the book or not. Nor does moving one to another book. So however many
///   go, whatever is put back when, they come back to where they were.
#[test]
fn removed_pages_always_come_back_to_their_place() {
    let count = |(b, other): &(Book, Book)| b.shots.len() + b.removed.len() + other.shots.len();
    let next = |(b, other): &(Book, Book)| {
        let mut v = Vec::new();
        let n = count(&(b.clone(), other.clone()));
        if n < 5 {
            let mut t = b.clone();
            t.enter(book(n + 1).shots.remove(n), Place::End);
            v.push(("a new one".into(), (t, other.clone())));
        }
        for i in 0..b.shots.len() {
            let mut t = b.clone();
            t.take_out(i, false);
            v.push((format!("take {} out", b.shots[i].id), (t, other.clone())));
            let (mut t, mut o) = (b.clone(), other.clone());
            assert!(carry(&mut t, &mut o, &b.shots[i..=i], &[]));
            v.push((format!("move {} to the other book", b.shots[i].id), (t, o)));
        }
        for k in 0..b.removed.len() {
            let mut t = b.clone();
            t.put_back(k);
            v.push((format!("put {} back", b.removed[k].shot.id), (t, other.clone())));
        }
        for i in 1..b.shots.len() {
            let mut t = b.clone();
            t.shots.swap(i - 1, i);
            v.push((format!("swap {} and {}", b.shots[i - 1].id, b.shots[i].id), (t, other.clone())));
        }
        v
    };
    let rule = |s: &(Book, Book)| {
        let (b, other) = s;
        let mut there: Vec<char> = (ids(&b.shots) + &ids(b.removed.iter().map(|r| &r.shot)) + &ids(&other.shots)).chars().collect();
        there.sort();
        if there.into_iter().collect::<String>() != ids(&book(count(s)).shots) {
            return Err(format!("not every photo is there once: {:?}", key(b)));
        }
        let order = |b: &Book| b.order().concat();
        for (what, (t, o)) in next(s).into_iter().filter(|n| !n.0.starts_with("swap")) {
            let new = if what == "a new one" { ids(&book(count(s) + 1).shots).split_off(count(s)) } else { String::new() };
            if order(b).replace(|c| ids(&o.shots).contains(c), "") + &new != order(&t) {
                return Err(format!("{:?} has the order {}, but {what} makes it {}", key(b), order(b), order(&t)));
            }
        }
        Ok(())
    };
    let n = everywhere((book(3), book(0)), |(b, o)| (key(b), ids(&o.shots)), next, rule);
    assert!(n > 500, "only {n} states");
}

/// An order may be asked for by somebody who has not heard yet that a photo was taken again, however
/// often, or that one came or went. Every page is where they saw it then, and only what is new comes last.
#[test]
fn an_order_that_comes_late_is_still_understood() {
    let n = 4;
    let orders = (0..n).fold(vec![String::new()], |v, _| v.iter().flat_map(|s| ids(&book(n).shots).chars().filter(|c| !s.contains(*c)).map(|c| format!("{s}{c}")).collect::<Vec<_>>()).collect());
    assert_eq!(orders.len(), 24);
    for order in &orders {
        for (again, went, times) in (0..1 << n).flat_map(|a| (0..=n).flat_map(move |w| [(a, w, 1), (a, w, 6)])) {
            let mut b = book(n);
            let last = "'".repeat(times);
            for i in (0..n).filter(|i| again >> i & 1 == 1) {
                let id = b.shots[i].id.clone();
                for k in 1..=times {
                    b.enter(shot(&format!("{id}{}", &last[..k])), Place::Of(&id));
                }
            }
            b.enter(shot("new"), Place::End);
            if went < n {
                b.take_out(went, false);
            }
            b.arrange(&order.chars().map(String::from).collect::<Vec<_>>());
            let want = |all: bool| order.chars().map(|c| (c as usize - 'a' as usize, c)).filter(|(i, _)| all || *i != went).map(|(i, c)| if again >> i & 1 == 1 { format!("{c}{last}") } else { c.to_string() }).collect::<String>() + "new";
            assert_eq!((ids(&b.shots), b.order().concat()), (want(false), want(true)), "asked for {order}, with {again:b} taken again {times} times and {went} gone");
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
    const NOW: &str = "2026-01-02T11:50:30Z";
    let mut n = 0;
    for (first, then) in ["L", "R", "S"].into_iter().flat_map(|a| ["L", "R", "S"].map(|b| (a, b))) {
        for (seen, now) in (0..1 << FLAWS.len()).flat_map(|a| (0..1 << FLAWS.len()).map(move |b| (a, b))) {
            let way = if (seen + now) % 3 == 0 { 180 } else { 0 };
            let mut s = Shot::new("20260102-115030-000001".into(), NOW.into(), 0.0, false);
            s.fine = vec!["13>20".into()];
            FLAWS.iter().enumerate().filter(|f| seen >> f.0 & 1 == 1).for_each(|(_, f)| accept(&mut s.fine, &format!("{} {f}", lying(first, way))));
            s.error = if now & failed > 0 { "why".into() } else { String::new() };
            s.renew(vec![page(then, now)], way);
            let covers = halves(then, way).iter().all(|h| halves(first, way).contains(h));
            let want = now > 0 && now & !(if covers { seen } else { 0 }) == 0;
            assert_eq!(s.pages[0].fine, want, "{first} with {seen:b}, then {then} with {now:b}");
            // Nor does a restart change that.
            let kept = s.fine.clone();
            let mut b = Book::salvage(b"", "20260102-115028-a1b2c3", NOW.into(), String::new());
            b.shots.push(s.clone());
            let mut b = Book::read(b.write().write(false).as_bytes()).unwrap();
            assert_eq!((&b.shots[0].fine, b.shots[0].pages[0].fine), (&kept, want));
            s.redo();
            assert!(s.fine.contains(&"13>20".to_string()) && s.pages[0].fine == (now & !failed > 0 && covers && now & !failed & !seen == 0));
            s.failed("again".into(), 1);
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

/// Whatever is done, undo brings back exactly the order there was before, and redo exactly the one
/// there was after it, all the way back and forth. That holds for the pages in both books as well
/// as for the places to which those would come back that were taken out.
///
/// As in the interface, pages that are moved, or come back from the other book, are told the order
/// there was, and something new ends a redo. All others have to know their place by themselves.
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
        Sent(String), // to the other book
    }
    #[derive(Clone, PartialEq, Eq, Hash)]
    struct Step {
        did: Did,
        at: usize, // in which book
        was: [String; 2],
        is: [String; 2],
    }
    #[derive(Clone)]
    struct S {
        books: [Book; 2],
        done: Vec<Step>,
        undone: Vec<Step>,
        made: u8,
    }
    let gone = |b: &Book, id: &str| b.removed.iter().position(|r| r.shot.id == id).unwrap();
    let order = |to: &str| to.chars().map(String::from).collect::<Vec<_>>();
    let orders = |s: &S| [0, 1].map(|k| s.books[k].order().concat());
    let send = |s: &mut S, from: usize, id: &str, to: &str| {
        let [a, b] = &mut s.books;
        let (a, b) = if from == 0 { (a, b) } else { (b, a) };
        let seen = [a.shot(id).unwrap().clone()];
        assert!(carry(a, b, &seen, &order(to)));
        a.arrived(|_| true);
    };
    // So many steps are remembered, and so many photos are taken.
    let next = |s: &S, deep: usize, photos: u8| {
        let mut v = Vec::new();
        let all = orders(s);
        for (at, b) in s.books.iter().enumerate().filter(|_| s.done.len() < deep) {
            let is = ids(&b.shots);
            let mut step = |what: String, did: Did, f: &dyn Fn(&mut S)| {
                let mut t = s.clone();
                f(&mut t);
                t.undone.clear();
                t.done.push(Step { did, at, was: all.clone(), is: orders(&t) });
                v.push((if at == 0 { what } else { what + " in the other book" }, t));
            };
            if s.made < photos {
                let id = ((b'a' + s.made) as char).to_string();
                step(format!("{id} comes"), Did::Came(id.clone()), &|t| {
                    t.books[at].enter(shot(&id), Place::End);
                    t.made += 1;
                });
            }
            for (i, x) in b.shots.iter().enumerate() {
                step(format!("{} goes", x.id), Did::Went(x.id.clone()), &|t| drop(t.books[at].take_out(i, false)));
                step(format!("{} is sent away", x.id), Did::Sent(x.id.clone()), &|t| send(t, at, &x.id, ""));
                let rest = is.replace(&x.id, "");
                if i > 0 {
                    step(format!("{} to the front", x.id), Did::Moved, &|t| t.books[at].arrange(&order(&format!("{}{rest}", x.id))));
                }
                if i > 0 && i + 1 < is.len() {
                    step(format!("{} to the end", x.id), Did::Moved, &|t| t.books[at].arrange(&order(&format!("{rest}{}", x.id))));
                }
            }
            for (k, r) in b.removed.iter().enumerate().filter(|(_, r)| !s.undone.iter().any(|u| u.did == Did::Came(r.shot.id.clone()))) {
                step(format!("{} back from the list", r.shot.id), Did::Back(r.shot.id.clone(), r.undone), &|t| {
                    t.books[at].put_back(k);
                });
            }
        }
        let mut turn = |what: &str, back: bool| {
            let mut t = s.clone();
            let Some(mut x) = (if back { t.done.pop() } else { t.undone.pop() }) else { return };
            // Where it is to come back to later on is as it was just before.
            *(if back { &mut x.is } else { &mut x.was }) = all.clone();
            let (at, to) = (x.at, if back { &x.was } else { &x.is });
            let b = &mut t.books[at];
            match (&x.did, back) {
                (Did::Came(id), true) => drop(b.take_out(b.find(id).unwrap(), true)),
                (Did::Back(id, undone), true) => drop(b.take_out(b.find(id).unwrap(), *undone)),
                (Did::Went(id), false) => drop(b.take_out(b.find(id).unwrap(), false)),
                (Did::Came(id) | Did::Back(id, _), false) | (Did::Went(id), true) => drop(b.put_back(gone(b, id))),
                (Did::Moved, _) => b.arrange(&order(&to[at])),
                (Did::Sent(id), true) => send(&mut t, 1 - at, id, &to[at]),
                (Did::Sent(id), false) => send(&mut t, at, id, &to[1 - at]),
            }
            if back { t.undone.push(x) } else { t.done.push(x) }
            v.push((what.to_string(), t));
        };
        turn("undo", true);
        turn("redo", false);
        v
    };
    let rule = |s: &S| {
        for (at, b) in s.books.iter().enumerate() {
            let last = |id: &str| s.done.iter().rev().find(|x| x.at == at && matches!(&x.did, Did::Came(i) | Did::Went(i) | Did::Back(i, _) if i == id));
            let missed = b.removed.iter().any(|r| matches!(last(&r.shot.id), Some(Step { did: Did::Went(_), .. })));
            if b.bare() != (b.shots.is_empty() && !missed) {
                return Err(format!("the book {} go, with {:?}", if missed { "may" } else { "may not" }, key(b)));
            }
        }
        // What came later, and was undone, is among those taken out now.
        let now = orders(s);
        for to in s.done.last().map(|x| &x.is).into_iter().chain(s.undone.last().map(|x| &x.was)) {
            let is = [0, 1].map(|k| now[k].replace(|c| !to[k].contains(c), ""));
            if is != *to {
                return Err(format!("this is {is:?}, but it was {to:?}"));
            }
        }
        Ok(())
    };
    let first = S { books: [book(0), book(0)], done: Vec::new(), undone: Vec::new(), made: 0 };
    far(first.clone(), |s| next(s, 12, 6), rule);
    let n = everywhere(first, |s| (key(&s.books[0]), key(&s.books[1]), s.done.clone(), s.undone.clone()), |s| next(s, deep(), 3), rule);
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
                    t.book.put_back(0);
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
                (Did::Went(id), true) => drop(t.book.put_back(t.book.removed.iter().position(|r| r.shot.id == *id).unwrap())),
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

/// A library on the disk whose photos go by letters: the last byte of the file is one.
struct Desk {
    root: PathBuf,
    lib: Option<Library>,
    next: u8,
    replaced: Option<String>,
    moved: Option<(String, Vec<String>, Vec<String>)>, // where to, which, and the order before
}

/// Everything that puts photos somewhere else
const DEEDS: [&str; 14] = ["take one", "take one before b", "take b again", "take b again in the other book", "take that back", "remove b", "remove b and c", "put back", "move b and c", "move b to a new book", "move them back", "sort", "throw the other book away", "bring it back"];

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
    /// Two books: a, b, c and d are in the first one, y and z in the other. A page of b is left out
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
                if x == b'b' {
                    l.mark(&id, &[(new, "L".into())], true, &[]).ok().unwrap();
                }
            }
        }
        Desk { root, lib: Some(l), next: b'm', replaced: None, moved: None }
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
        Desk { lib: None, root, next: b'm', replaced: None, moved: None }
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
        let named = |x: char| first.shots.iter().find(|s| letter(&l.raw_path(&first.id, &s.id)) == x).map(|s| s.id.clone());
        let mut take = |at: Place| {
            self.next += 1;
            l.add(&first.id, &photo(self.next), at, true, Default::default()).map(|a| a.was)
        };
        Some(match deed {
            "take one" => take(Place::End).map(|_| ()),
            "take one before b" => take(Place::Before(&named('b')?)).map(|_| ()),
            "take b again" => take(Place::Of(&named('b')?)).map(|was| self.replaced = was),
            "take b again in the other book" => {
                let (to, went, _) = self.moved.as_ref()?;
                let id = l.snapshot(to).ok()?.shots.iter().find(|s| went.contains(&s.id))?.id.clone();
                self.next += 1;
                l.add(to, &photo(self.next), Place::Of(&id), true, Default::default()).map(|_| ())
            }
            "take that back" => l.restore(&first.id, &[self.replaced.take()?]),
            "remove b" => l.remove(&first.id, &[named('b')?], false).map(|_| ()),
            "remove b and c" => l.remove(&first.id, &[named('b')?, named('c')?], false).map(|_| ()),
            "put back" => l.restore(&first.id, &[first.removed.last()?.shot.id.clone()]),
            "move b and c" | "move b to a new book" => {
                let (to, some) = if deed == "move b and c" { (other?.id, vec![named('b')?, named('c')?]) } else { (String::new(), vec![named('b')?]) };
                l.transfer(&first.id, &some, &to, "new", &[]).map(|m| self.moved = Some((m.to, m.shots, m.order)))
            }
            "move them back" => {
                let (from, some, order) = self.moved.take()?;
                l.transfer(&from, &some, &first.id, "", &order).map(|_| ())
            }
            "sort" => l.arrange(&first.id, &first.shots.iter().rev().map(|s| s.id.clone()).collect::<Vec<_>>()),
            "throw the other book away" => l.discard(&other?.id, false),
            _ => l.unbin(&l.binned().first()?.0),
        })
    }
    /// What is in which book, in its order; what was taken out is in brackets where it was, and a
    /// star is on what is left out of exports.
    fn view(&self) -> BTreeMap<String, String> {
        let l = self.lib.as_ref().unwrap();
        let mut v = BTreeMap::new();
        for b in l.list() {
            let b = l.snapshot(&b.id).ok().unwrap();
            // A disk that refuses everything may not have let it go to its place; `rule` is about that.
            let file = |s: &Shot, d: [&str; 2]| d.map(|d| letter(&self.root.join(&b.id).join(d).join(format!("{}.jpg", s.id)))).into_iter().find(|&x| x != '?').unwrap_or('?');
            let mark = |s: &Shot| if s.out.is_empty() { "" } else { "*" };
            let all: String = b.whole().into_iter().filter(|a| !b.sent.iter().any(|r| r.shot.id == a.1.id)).map(|(there, s)| if there { format!("{}{}", file(s, ["raw", "removed"]), mark(s)) } else { format!("({}{})", file(s, ["removed", "raw"]), mark(s)) }).collect();
            if !all.is_empty() {
                v.insert(b.title.clone(), all); // an empty one may be left of a move that did not come to pass
            }
        }
        v
    }
    fn files(&self, book: &str, dir: &str) -> BTreeSet<String> {
        fs::read_dir(self.root.join(book).join(dir)).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).filter(|n| !n.ends_with(".place")).collect()
    }
    /// Each photo is in one place, its files are there as well, and no others are.
    fn rule(&self) -> Result<(), String> {
        let l = self.lib.as_ref().unwrap();
        let mut seen = String::new();
        for b in l.list() {
            let b = l.snapshot(&b.id).ok().unwrap();
            let (raw, removed) = (self.files(&b.id, "raw"), self.files(&b.id, "removed"));
            for (some, files, others, name) in [(b.shots.iter().collect::<Vec<_>>(), &raw, &removed, "raw"), (b.removed.iter().map(|r| &r.shot).collect(), &removed, &raw, "removed")] {
                for s in some {
                    let x = letter(&self.root.join(&b.id).join(name).join(format!("{}.jpg", s.id)));
                    if x == '?' || others.contains(&format!("{}.jpg", s.id)) {
                        return Err(format!("a photo of {} is not where it belongs, which is {name}: {raw:?} {removed:?}", b.title));
                    }
                    if s.laser != files.contains(&format!("{}.laser.jpg", s.id)) {
                        return Err(format!("the laser image of {x} is not with it: {raw:?} {removed:?}"));
                    }
                    seen.push(x);
                }
            }
            if let Some(f) = raw.iter().find(|f| b.find(f.split('.').next().unwrap()).is_none()) {
                return Err(format!("{f} is left over in {}", b.title));
            }
        }
        let once: BTreeSet<char> = seen.chars().collect();
        if once.len() < seen.len() {
            return Err(format!("there twice: {seen}"));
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
        let dirs = fs::read_dir(&self.root).unwrap().flatten().flat_map(|b| ["raw", "removed"].map(|d| b.path().join(d)));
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
/// stopped at any step as well.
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
            for m in 0..more {
                let mut e = left.copy_files();
                fault::plan(Some((m, Kind::Ends)));
                let _ = catch_unwind(AssertUnwindSafe(|| drop(read(&e.root))));
                fault::over();
                e.again();
                let w = check(&e, &format!(", and then at {m}"))?;
                if v != w {
                    return Err(format!("{way:?}, ended at {k}, and then at {m}: it is {w:?}, not {v:?}"));
                }
            }
            n += 1 + more;
        }
        Ok(n)
    });
    println!("{n} ends");
    assert!(n > 1000, "only {n}");
}

/// The disk can be full from any step on, or refuse everything, or only that one step may fail.
///
/// * What reports a failure has changed nothing.
/// * What was done holds, although it cannot be saved: each photo is there once.
/// * If the app ends then, no photo is lost or there twice, and each book is as it was at some time
///   before or after one of the steps.
/// * If there is room again instead, all is saved as it is by then.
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
                if let (Kind::Full | Kind::Once, Err(e)) = (kind, d.rule()) {
                    return tell(format!("{e}\n  {is:?} became {:?}", d.view()));
                }
                let v = d.view();
                // What was moved out of a book is home again if the other one was not saved. All
                // else in it is as it was at some time, and so is what came home.
                let only = |v: &str, some: &str| v.split_inclusive(|_| true).fold((String::new(), false), |(s, on), c| if c == "*" && on || some.contains(c) && c != "*" { (s + c, true) } else { (s, false) }).0;
                let home = |b: &str| {
                    let Some(v) = v.get(b) else { return false };
                    let had = || seen.iter().filter_map(|s| s.get(b));
                    had().any(|s| only(v, s) == *s && {
                        let more = v.replace(|c| c != '*' && s.contains(c), "");
                        had().any(|t| only(t, &more) == only(v, &more) && only(v, &more).len() == only(&more, &more).len())
                    })
                };
                if let Some(b) = is.keys().chain(v.keys()).find(|b| kind != Kind::Shut && !seen.iter().any(|s| s.get(*b) == v.get(*b)) && !home(b)) {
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
            }
        }
        Ok(n)
    });
    println!("{n} times");
    assert!(n > 1000, "only {n}");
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
