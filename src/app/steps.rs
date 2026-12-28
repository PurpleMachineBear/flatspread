//! What was done to a book, and how it is taken back.
//!
//! There are two kinds of steps. What somebody decides is taken back by returning to the book as it
//! was before, with whatever has come since. What came, a photo, is taken back by taking it out
//! again. Neither has to know what else was done.

use super::book::{Book, Gone, Shot};
use super::Fail;
use crate::json::{obj, Json};
use std::sync::Arc;

/// Books share what they have in common, so many steps cost little.
const KEPT: usize = 1000;

#[derive(Clone)]
enum Turn {
    Was(Book),               // before somebody decided something
    Came(Vec<String>),       // new pages
    Took(String, Arc<Shot>), // this photo took the place of that one
}

#[derive(Clone)]
pub struct Step {
    n: u64,
    word: Word,
    turn: Turn,
}

/// What a step is called, in words of the interface, and the pages that it is about
#[derive(Clone, Default)]
pub struct Word {
    pub say: Json,
    pub at: Vec<String>,
}

impl Step {
    fn came(&self) -> bool {
        matches!(self.turn, Turn::Came(_))
    }
    pub fn view(&self) -> Json {
        let what = match &self.turn {
            Turn::Was(_) => "",
            Turn::Came(_) => "came",
            Turn::Took(..) => "took",
        };
        obj([("n", (self.n as i64).into()), ("what", what.into()), ("say", self.word.say.clone()), ("at", Json::Arr(self.word.at.iter().map(|s| s.as_str().into()).collect()))])
    }
    /// Takes it back, or does it again, which is the same: afterwards it leads to where the book was.
    fn turn(&mut self, book: &mut Book) {
        match &mut self.turn {
            Turn::Was(was) => {
                let new = back_to(was, book);
                *was = std::mem::replace(book, new);
            }
            Turn::Came(photos) => {
                if !book.take_out(photos, true) {
                    book.put_back(photos);
                }
            }
            Turn::Took(photo, was) => {
                let Some(i) = book.page(photo) else { return };
                let now = book.shots[i].clone();
                book.shots[i] = Arc::new(instead(&now, was));
                (*photo, *was) = (was.id.clone(), now);
            }
        }
    }
}

/// Another photo of the same page is shown again, looking as was decided meanwhile.
fn instead(now: &Shot, was: &Shot) -> Shot {
    let mut s = was.clone().decided(now);
    s.also = now.names().filter(|n| *n != s.id && !s.under.iter().any(|u| u == n)).map(String::from).collect();
    s
}

fn undone(s: &Shot) -> bool {
    s.gone.is_some_and(|g| g.undone)
}

/// The book with all that was decided as it was once, and all that has come since as it is now.
pub fn back_to(was: &Book, now: &Book) -> Book {
    let mut b = Book { extra: now.extra.clone(), ..was.clone() };
    let mut next = None;
    for s in now.shots.iter().rev() {
        match s.names().find_map(|n| b.page(n)) {
            Some(i) if Arc::ptr_eq(&b.shots[i], s) => {}
            Some(i) => {
                let mut new = Shot::clone(s).decided(&b.shots[i]);
                // That it came, or that this was undone, is nothing that was decided.
                if [s, &b.shots[i]].iter().any(|s| undone(s)) {
                    new.gone = s.gone;
                }
                b.shots[i] = Arc::new(new);
            }
            // A new one stays before the one that follows it, or at the end.
            None => {
                let i = next.and_then(|n| b.page(n)).unwrap_or(b.shots.len());
                b.shots.insert(i, s.clone());
            }
        }
        next = Some(s.id.as_str());
    }
    b
}

#[derive(Clone, Default)]
pub struct Steps {
    count: u64,
    done: Vec<Step>,
    undone: Vec<Step>,
}

impl Steps {
    fn add(&mut self, turn: Turn, word: Word) -> u64 {
        self.count += 1;
        self.undone.clear();
        if self.done.len() == KEPT {
            self.done.remove(0);
        }
        self.done.push(Step { n: self.count, word, turn });
        self.count
    }
    /// Does what somebody decided. Returns the number of this step, or 0 if it changes nothing.
    pub fn decide(&mut self, b: &mut Book, word: Word, f: impl FnOnce(&mut Book) -> Result<(), Fail>) -> Result<u64, Fail> {
        let mut was = b.clone();
        f(b)?;
        // Whoever puts back a photo whose capture was undone can only take it out again.
        for s in was.shots.iter_mut().filter(|s| undone(s) && b.now(&s.id).is_some()) {
            Arc::make_mut(s).gone = s.gone.map(|g| Gone { undone: false, ..g });
        }
        Ok(if alike(&was, b) { 0 } else { self.add(Turn::Was(was), word) })
    }
    /// Notes a photo that came, as part of the step `with` if that is the last one, or one that took
    /// the place of another.
    pub fn came(&mut self, photo: &str, was: Option<Arc<Shot>>, with: u64) -> u64 {
        let word = Word { say: Json::Null, at: vec![photo.into()] };
        match (was, self.done.last_mut().filter(|s| s.n == with)) {
            (None, Some(Step { n, word, turn: Turn::Came(all) })) => {
                (all.push(photo.into()), word.at.push(photo.into()));
                self.undone.clear();
                *n
            }
            (None, _) => self.add(Turn::Came(vec![photo.into()]), word),
            (Some(was), _) => self.add(Turn::Took(photo.into(), was), word),
        }
    }
    /// Those that can be taken back now, the last one first: all that came, and what was done just
    /// before. New pages do not depend on what was decided before, nor that on them.
    pub fn open(&self) -> impl Iterator<Item = &Step> {
        let came = self.done.iter().rev().take_while(|s| s.came()).count();
        self.done.iter().rev().take(came + 1)
    }
    /// Takes back the last one, or the one `asked` for.
    pub fn undo(&mut self, book: &mut Book, asked: Option<u64>) -> Option<&Step> {
        let back = self.open().position(|s| asked.is_none_or(|n| n == s.n))?;
        let mut s = self.done.remove(self.done.len() - 1 - back);
        s.turn(book);
        self.undone.push(s);
        self.undone.last()
    }
    /// What is done again next, if anything
    pub fn again(&self) -> Option<&Step> {
        self.undone.last()
    }
    pub fn redo(&mut self, book: &mut Book) -> Option<&Step> {
        let mut s = self.undone.pop()?;
        s.turn(book);
        self.done.push(s);
        self.done.last()
    }
}

/// Whether two books are the same as far as somebody decides about them.
fn alike(a: &Book, b: &Book) -> bool {
    let of = |s: &Shot| (s.id.clone(), s.gone.is_some(), s.over.clone(), s.out.clone(), s.fine.clone());
    a.title == b.title && a.options == b.options && a.shots.len() == b.shots.len() && a.shots.iter().zip(&b.shots).all(|(s, t)| Arc::ptr_eq(s, t) || of(s) == of(t))
}
