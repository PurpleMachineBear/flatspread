//! What a book.json holds. Fields this version does not know are kept as they are.

use super::library::is_id;
use crate::core::{layout::PageMode, pipeline::{ColorMode, Own}, Options};
use crate::json::{Fields, Json};

type Extra = Vec<(String, Json)>;

/// Rises when an older version would misread the file. It then leaves such a book alone.
const FORMAT: i64 = 1;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageInfo {
    pub side: String,
    pub w: i64,
    pub h: i64,
    pub finger: bool,
    pub covered: bool,
    pub blurred: bool,
    pub glare: bool,
    pub laser: bool,  // flattened with measured heights
    pub hidden: bool, // left out of exports
    pub fine: bool,   // somebody looked at the warning and found nothing wrong
    pub mode: String, // its colour mode, if not that of the capture
    pub extra: Extra,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Queued,
    Done,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub id: String,
    pub added: String,
    pub status: Status,
    pub error: String,
    pub pages: Vec<PageInfo>,
    pub over: Option<Options>, // settings for this capture alone
    pub more: Extra,           // what they hold that this version does not know
    pub rev: i64,
    pub made: i64, // the revision whose pages are there, or -1
    pub way: i64,  // how far the photo was turned for them
    pub ms: i64,
    pub dpi: f64,
    pub laser: bool,
    pub engine: i64,
    pub mode: String, // colour mode the pages were made with
    pub under: Vec<String>, // captures this one took the place of, the latest first
    pub out: Vec<String>, // the halves of the photo whose pages are left out of exports, whatever pages there are now
    pub fine: Vec<String>, // and those that are fine although they do not look it
    pub extra: Extra,
}

/// A capture that was taken out of the book, and where it was.
#[derive(Clone, Debug)]
pub struct Removed {
    pub at: usize,
    pub after: String, // its neighbours then
    pub before: String,
    pub undone: bool, // an undo of its capture took it out, and not somebody who wanted it gone
    pub shot: Shot,
}

#[derive(Clone, Debug)]
pub struct Book {
    pub id: String,
    pub title: String,
    pub created: String,
    pub options: Options,
    pub more: Extra, // as for a capture
    pub shots: Vec<Shot>,
    pub removed: Vec<Removed>, // the latest last
    pub extra: Extra,
}

pub fn color_name(c: ColorMode) -> &'static str {
    match c {
        ColorMode::Clean => "color",
        ColorMode::Gray => "gray",
        ColorMode::Bw => "bw",
        ColorMode::Photo => "photo",
    }
}

fn color_of(name: &str) -> Option<ColorMode> {
    [ColorMode::Clean, ColorMode::Gray, ColorMode::Bw, ColorMode::Photo].into_iter().find(|&c| color_name(c) == name)
}

/// Reads settings; a missing field counts as off or zero. What is not known comes along.
pub fn read_options(j: Json) -> Option<(Options, Extra)> {
    let mut f = Fields::new(j);
    let o = Options {
        pages: match f.str("pages").as_str() {
            "single" => PageMode::Single,
            "double" => PageMode::Double,
            _ => PageMode::Auto,
        },
        color: color_of(&f.str("color")).unwrap_or(ColorMode::Clean),
        flatten: f.bool("flatten"),
        fingers: f.bool("fingers"),
        edges: f.bool("edges"),
        specks: f.bool("specks"),
        swap_lr: f.bool("swapLR"),
        rotate: f.int("rotate"),
        turn: f.int("turn"),
        quality: f.int("quality"),
        trim: f.f64("trim"),
        each: {
            let mut e = f.arr("each").into_iter().map(|j| {
                let mut f = Fields::new(j);
                Own { color: color_of(&f.str("color")), turn: f.int("turn") }
            });
            std::array::from_fn(|_| e.next().unwrap_or_default())
        },
    };
    f.done().map(|more| (o, more))
}

pub fn write_options(o: &Options, more: &Extra) -> Json {
    let pages = match o.pages {
        PageMode::Auto => "auto",
        PageMode::Single => "single",
        PageMode::Double => "double",
    };
    let mut known = vec![
        ("pages", pages.into()),
        ("color", color_name(o.color).into()),
        ("flatten", o.flatten.into()),
        ("fingers", o.fingers.into()),
        ("edges", o.edges.into()),
        ("specks", o.specks.into()),
        ("swapLR", o.swap_lr.into()),
        ("rotate", o.rotate.into()),
        ("turn", o.turn.into()),
        ("quality", o.quality.into()),
        ("trim", o.trim.into()),
    ];
    if o.each != <[Own; 2]>::default() {
        let own = |e: &Own| object(e.color.map(|c| ("color", color_name(c).into())).into_iter().chain((e.turn != 0).then(|| ("turn", e.turn.into()))).collect(), &Vec::new());
        known.push(("each", Json::Arr(o.each.iter().map(own).collect())));
    }
    object(known, more)
}

fn object(known: Vec<(&str, Json)>, extra: &Extra) -> Json {
    Json::Obj(known.into_iter().map(|(k, v)| (k.to_string(), v)).chain(extra.iter().cloned()).collect())
}

/// Carries a change of the book's settings over to those of one capture, except where that
/// capture has its own. One that lay the other way round than the rest still does.
pub fn follow(own: &mut Options, old: &Options, new: &Options) {
    macro_rules! each { ($($k:ident)*) => { $(if own.$k == old.$k { own.$k = new.$k; })* } }
    each!(pages color flatten fingers edges specks swap_lr turn quality trim each);
    let was = own.rotate;
    own.rotate = (was - old.rotate + new.rotate).rem_euclid(360);
    if (was >= 180) != (own.rotate >= 180) {
        own.each.swap(0, 1); // the left page is the right one now
    }
}

/// Settings of a book, or of captures of their own (none: those of the book)
#[derive(Clone, Default)]
pub struct Looks {
    pub all: Option<Options>,
    pub own: Vec<(String, Option<Options>)>,
}

/// Changes the settings of a book, or gives captures their own, or both, also those taken out of it
/// and those `gone` because they were taken again: they may come back. Returns what held before,
/// which the same takes to undo it.
pub fn dress(b: &mut Book, gone: &mut [&mut Shot], new: Looks) -> Looks {
    let normal = |mut o: Options| {
        o.normalize();
        o
    };
    let mut old = Looks::default();
    if let Some(new) = new.all.map(normal) {
        let was = std::mem::replace(&mut b.options, new.clone());
        for s in b.shots.iter_mut().chain(b.removed.iter_mut().map(|r| &mut r.shot)).chain(gone.iter_mut().map(|s| &mut **s)) {
            if let Some(own) = &mut s.over {
                old.own.push((s.id.clone(), Some(own.clone())));
                follow(own, &was, &new);
                s.over.take_if(|own| *own == new);
            }
        }
        old.all = Some(was);
    }
    for (shot, new) in new.own {
        // One that was taken again meanwhile hands it to the one in its place. Only what undoes a
        // change of the whole book names each of them by itself.
        let s = match if old.all.is_some() { b.find(&shot) } else { b.now(&shot) } {
            Some(i) => &mut b.shots[i],
            None => match b.removed.iter_mut().map(|r| &mut r.shot).chain(gone.iter_mut().map(|s| &mut **s)).find(|s| s.id == shot) {
                Some(s) => s,
                None => continue,
            },
        };
        let was = std::mem::replace(&mut s.over, new.map(normal).filter(|n| *n != b.options));
        if !old.own.iter().any(|o| o.0 == s.id) {
            old.own.push((s.id.clone(), was));
        }
    }
    old
}

impl PageInfo {
    fn read(j: Json) -> Option<PageInfo> {
        let mut f = Fields::new(j);
        let p = PageInfo { side: f.str("side"), w: f.int("w"), h: f.int("h"), finger: f.bool("finger"), covered: f.bool("covered"), blurred: f.bool("blurred"), glare: f.bool("glare"), laser: f.bool("laser"), hidden: f.bool("hidden"), fine: f.bool("fine"), mode: f.str("mode"), extra: Vec::new() };
        f.done().map(|extra| PageInfo { extra, ..p })
    }
    fn write(&self) -> Json {
        let mut known = vec![
            ("side", self.side.as_str().into()),
            ("w", self.w.into()),
            ("h", self.h.into()),
            ("finger", self.finger.into()),
            ("covered", self.covered.into()),
            ("blurred", self.blurred.into()),
            ("glare", self.glare.into()),
            ("laser", self.laser.into()),
            ("hidden", self.hidden.into()),
            ("fine", self.fine.into()),
        ];
        if !self.mode.is_empty() {
            known.push(("mode", self.mode.as_str().into()));
        }
        object(known, &self.extra)
    }
}

impl Shot {
    /// A capture that waits to be processed.
    pub fn new(id: String, added: String, dpi: f64, laser: bool) -> Shot {
        Shot { id, added, status: Status::Queued, error: String::new(), pages: Vec::new(), over: None, more: Vec::new(), rev: 0, made: -1, way: 0, ms: 0, dpi, laser, engine: 0, mode: String::new(), under: Vec::new(), out: Vec::new(), fine: Vec::new(), extra: Vec::new() }
    }
    fn read(j: Json) -> Option<Shot> {
        let mut f = Fields::new(j);
        let status = match f.str("status").as_str() {
            "done" => Status::Done,
            "error" => Status::Error,
            _ => Status::Queued,
        };
        let made = f.has("made").then(|| f.int("made"));
        let (over, more) = f.take("override").map(|j| read_options(j).map(|(o, e)| (Some(o), e))).unwrap_or_else(|| Some((None, Vec::new())))?;
        let rev = f.int("rev");
        let s = Shot {
            id: f.str("id"),
            added: f.str("added"),
            status,
            error: f.str("error"),
            pages: f.arr("pages").into_iter().map(PageInfo::read).collect::<Option<_>>()?,
            over,
            more,
            rev,
            made: made.unwrap_or(if status == Status::Done { rev } else { -1 }),
            way: if f.has("way") { f.int("way") } else { -1 },
            ms: f.int("ms"),
            dpi: f.f64("dpi"),
            laser: f.bool("laser"),
            engine: f.int("engine"),
            mode: f.str("mode"),
            under: strings(f.arr("under")),
            out: strings(f.arr("out")),
            fine: strings(f.arr("fine")),
            extra: Vec::new(),
        };
        crate::sys::parse_time(&s.added)?;
        // They become names of files, and a book may come from somebody else.
        if !is_id(&s.id) || !s.under.iter().all(|u| is_id(u)) {
            return None;
        }
        f.done().map(|extra| Shot { extra, ..s })
    }
    fn write(&self) -> Json {
        let status = match self.status {
            Status::Queued => "queued",
            Status::Done => "done",
            Status::Error => "error",
        };
        let mut known = vec![("id", self.id.as_str().into()), ("added", self.added.as_str().into()), ("status", status.into())];
        if !self.error.is_empty() {
            known.push(("error", self.error.as_str().into()));
        }
        known.push(("pages", Json::Arr(self.pages.iter().map(PageInfo::write).collect())));
        if let Some(o) = &self.over {
            known.push(("override", write_options(o, &self.more)));
        }
        known.extend([
            ("rev", self.rev.into()),
            ("made", self.made.into()),
            ("way", self.way.into()),
            ("ms", self.ms.into()),
            ("dpi", self.dpi.into()),
            ("laser", self.laser.into()),
            ("engine", self.engine.into()),
            ("mode", self.mode.as_str().into()),
        ]);
        if !self.under.is_empty() {
            known.push(("under", Json::Arr(self.under.iter().map(|s| s.as_str().into()).collect())));
        }
        for (k, v) in [("out", &self.out), ("fine", &self.fine)] {
            if !v.is_empty() {
                known.push((k, Json::Arr(v.iter().map(|s| s.as_str().into()).collect())));
            }
        }
        object(known, &self.extra)
    }
    /// The colour mode page i was made with.
    pub fn mode_of(&self, i: usize) -> ColorMode {
        let own = self.pages.get(i).map_or("", |p| p.mode.as_str());
        color_of(if own.is_empty() { &self.mode } else { own }).unwrap_or(ColorMode::Clean)
    }
    /// Puts pages in place that were made anew, with the photo turned this far.
    pub fn renew(&mut self, pages: Vec<PageInfo>, way: i64) {
        (self.pages, self.way) = (pages, way);
        self.marked();
    }
    /// Has the pages show what was decided about them, which goes by where they lie in the photo.
    pub fn marked(&mut self) {
        for p in &mut self.pages {
            let place = lying(&p.side, self.way);
            (p.hidden, p.fine) = (holds(&self.out, place), holds(&self.fine, place));
        }
    }
    /// Asks for the pages to be made again.
    pub fn redo(&mut self) {
        self.rev += 1;
        self.status = Status::Queued;
        self.error.clear();
    }
    /// Notes that this went wrong. Pages made before, if there are any, stay in use.
    pub fn failed(&mut self, why: String, engine: i64) {
        self.status = if self.made >= 0 && !self.pages.is_empty() { Status::Done } else { Status::Error };
        (self.error, self.engine) = (why, engine);
    }
}

/// The two halves of the photo that a page covers, or the one
fn halves(place: &str) -> &[&'static str] {
    match place {
        "L" => &["L"],
        "R" => &["R"],
        _ => &["L", "R"],
    }
}

/// Whether what was decided holds for the page at this place, for all of it.
fn holds(set: &[String], place: &str) -> bool {
    halves(place).iter().all(|h| set.iter().any(|s| s == h))
}

/// Decides it for the page at one place. What was decided about others stays.
pub fn decide(set: &mut Vec<String>, place: &str, on: bool) {
    for h in halves(place) {
        set.retain(|s| s != h);
        if on {
            set.push(h.to_string());
        }
    }
    set.sort();
}

/// Which page this was before the photo was turned upside down.
fn lying(side: &str, rotate: i64) -> &str {
    match side {
        "L" if rotate >= 180 => "R",
        "R" if rotate >= 180 => "L",
        s => s,
    }
}

fn strings(v: Vec<Json>) -> Vec<String> {
    v.iter().filter_map(|j| j.as_str().map(String::from)).collect()
}

impl Removed {
    fn read(j: Json) -> Option<Removed> {
        let mut f = Fields::new(j);
        Some(Removed { at: f.int("at").try_into().ok()?, after: f.str("after"), before: f.str("before"), undone: f.bool("undone"), shot: Shot::read(f.take("shot")?)? })
    }
    fn write(&self) -> Json {
        let mut known = vec![("at", self.at.into()), ("after", self.after.as_str().into()), ("before", self.before.as_str().into())];
        if self.undone {
            known.push(("undone", true.into()));
        }
        known.push(("shot", self.shot.write()));
        object(known, &Vec::new())
    }
}

/// Where a capture belongs for this order to come of it: behind the nearest one that precedes it
/// there, or else before the nearest that follows. `find` says where a capture is, or the one that
/// took its place. The order may name one that this one has taken the place of, too.
fn spot(order: &[String], shot: &Shot, find: impl Fn(&str) -> Option<usize>) -> Option<usize> {
    let i = std::iter::once(&shot.id).chain(&shot.under).find_map(|id| order.iter().position(|o| o == id))?;
    order[..i].iter().rev().find_map(|o| find(o)).map(|n| n + 1).or_else(|| order[i + 1..].iter().find_map(|o| find(o)))
}
/// Finds a capture among these, or the one that took its place.
fn among<'a>(shots: impl Iterator<Item = &'a Shot> + Clone, id: &str) -> Option<usize> {
    shots.clone().position(|s| s.id == id).or_else(|| shots.clone().position(|s| s.under.iter().any(|u| u == id)))
}

/// Moves captures from one book to another, provided that they still are as they were `seen`;
/// otherwise nothing changes. They keep the look they have. `order` says where they belong there,
/// for an undo; without it they come last. Pages still to be made are made there, under a new
/// number, so that whoever is at them in the old book does not get in the way of that.
pub fn carry(from: &mut Book, to: &mut Book, seen: &[Shot], order: &[String]) -> bool {
    if !seen.iter().all(|s| from.shots.contains(s)) {
        return false;
    }
    from.shots.retain(|s| !seen.contains(s));
    for s in seen {
        let mut s = s.clone();
        s.over = Some(s.over.unwrap_or_else(|| from.options.clone())).filter(|own| *own != to.options);
        if s.status == Status::Queued {
            s.redo();
        }
        let i = spot(order, &s, |id| to.now(id)).unwrap_or(to.shots.len());
        to.shots.insert(i, s);
    }
    true
}

impl Book {
    pub fn read(b: &[u8]) -> Option<Book> {
        let mut f = Fields::new(Json::parse(b)?);
        if f.int("format") > FORMAT {
            return None;
        }
        let (options, more) = read_options(f.take("options").unwrap_or(Json::Null))?;
        let mut k = Book { id: f.str("id"), title: f.str("title"), created: f.str("created"), options, more, shots: f.arr("shots").into_iter().map(Shot::read).collect::<Option<_>>()?, removed: f.arr("removed").into_iter().filter_map(Removed::read).collect(), extra: Vec::new() };
        crate::sys::parse_time(&k.created)?;
        // Earlier versions kept them with the pages only.
        for s in k.shots.iter_mut().chain(k.removed.iter_mut().map(|r| &mut r.shot)) {
            if s.way < 0 {
                s.way = s.over.as_ref().unwrap_or(&k.options).rotate;
            }
            for (set, f) in [(&mut s.out, (|p| p.hidden) as fn(&PageInfo) -> bool), (&mut s.fine, |p| p.fine)] {
                let mut had = std::mem::take(set);
                if had.is_empty() {
                    had = s.pages.iter().filter(|p| f(p)).map(|p| lying(&p.side, s.way).to_string()).collect();
                }
                had.iter().for_each(|place| decide(set, place, true));
            }
        }
        f.done().map(|extra| Book { extra, ..k })
    }
    /// Whatever can still be read of a damaged file.
    pub fn salvage(b: &[u8], id: &str, created: String, title: String) -> Book {
        let mut k = Book { id: id.into(), title, created, options: Options::default(), more: Vec::new(), shots: Vec::new(), removed: Vec::new(), extra: Vec::new() };
        let Some(j) = Json::parse(b) else { return k };
        if let Some(t) = j.get("title").and_then(Json::as_str).filter(|t| !t.is_empty()) {
            k.title = t.into();
        }
        if let Some((o, more)) = j.get("options").and_then(|o| read_options(o.clone())) {
            (k.options, k.more) = (o, more);
        }
        if let Some(Json::Arr(v)) = j.get("shots") {
            for s in v.iter().filter_map(|s| Shot::read(s.clone())) {
                if k.find(&s.id).is_none() {
                    k.shots.push(s);
                }
            }
        }
        k
    }
    pub fn write(&self) -> Json {
        let mut known = vec![
            ("format", FORMAT.into()),
            ("id", self.id.as_str().into()),
            ("title", self.title.as_str().into()),
            ("created", self.created.as_str().into()),
            ("options", write_options(&self.options, &self.more)),
            ("shots", Json::Arr(self.shots.iter().map(Shot::write).collect())),
        ];
        if !self.removed.is_empty() {
            known.push(("removed", Json::Arr(self.removed.iter().map(Removed::write).collect())));
        }
        object(known, &self.extra)
    }
    pub fn find(&self, shot: &str) -> Option<usize> {
        self.shots.iter().position(|s| s.id == shot)
    }
    /// Finds a capture, or the one that took its place.
    pub fn now(&self, shot: &str) -> Option<usize> {
        among(self.shots.iter(), shot)
    }
    /// Where this capture is or, if it was taken out, where it would be.
    pub fn place(&self, shot: &str) -> Option<usize> {
        self.now(shot).or_else(|| {
            let whole = self.whole();
            let i = whole.iter().position(|a| a.1.id == shot || a.1.under.iter().any(|u| u == shot))?;
            Some(whole[..i].iter().filter(|a| a.0.is_none()).count())
        })
    }
    /// Puts another capture in the place of the one at `i`, which it returns. Who had that for a
    /// neighbour has this one now.
    pub fn replace(&mut self, i: usize, shot: Shot) -> Shot {
        for r in &mut self.removed {
            for near in [&mut r.after, &mut r.before] {
                if *near == self.shots[i].id {
                    near.clone_from(&shot.id);
                }
            }
        }
        std::mem::replace(&mut self.shots[i], shot)
    }
    /// Takes out the capture at place `i`, and remembers its neighbours and whether that was an undo.
    pub fn take_out(&mut self, i: usize, undone: bool) -> String {
        let id = |k: Option<usize>| k.and_then(|k| self.shots.get(k)).map_or(String::new(), |s| s.id.clone());
        let (after, before) = (id(i.checked_sub(1)), id(Some(i + 1)));
        let shot = self.shots.remove(i);
        let gone = shot.id.clone();
        self.removed.push(Removed { at: i, after, before, undone, shot });
        gone
    }
    /// Whether nothing would be missed if this book went: at most photos whose capture was undone.
    /// They come back with it when that is done again.
    pub fn bare(&self) -> bool {
        self.shots.is_empty() && self.removed.iter().all(|r| r.undone)
    }
    /// The whole order, with those taken out in it, whose number comes along.
    pub fn whole(&self) -> Vec<(Option<usize>, &Shot)> {
        // The latest goes first: the neighbours noted for it are in the book, and those noted for
        // the ones before may be among those after.
        let mut all: Vec<(Option<usize>, &Shot)> = self.shots.iter().map(|s| (None, s)).collect();
        for (n, r) in self.removed.iter().enumerate().rev() {
            let find = |id: &str| among(all.iter().map(|a| a.1), id);
            let i = find(&r.before).or_else(|| find(&r.after).map(|i| i + 1)).unwrap_or(r.at.min(all.len()));
            all.insert(i, (Some(n), &r.shot));
        }
        all
    }
    /// Puts capture `k` of those taken out back to where it was, and returns the place. Its
    /// neighbours then may have been moved apart since. Who knows the order that is to come of it
    /// gives that, or an empty one.
    pub fn put_back(&mut self, k: usize, order: &[String]) -> usize {
        let mut all = self.whole();
        if !order.is_empty() {
            let i = all.iter().position(|a| a.0 == Some(k)).unwrap();
            let me = all.remove(i);
            // Counted among all, also those taken out
            let there: Vec<usize> = (0..all.len()).filter(|&i| all[i].0.is_none()).collect();
            let to = spot(order, me.1, |id| among(there.iter().map(|&i| all[i].1), id).map(|n| there[n]));
            all.insert(to.unwrap_or(i), me);
        }
        let at = all.iter().take_while(|a| a.0 != Some(k)).filter(|a| a.0.is_none()).count();
        // From now on this one is a neighbour, too.
        let mut near = Vec::new();
        for (i, (n, _)) in all.iter().enumerate() {
            let Some(n) = n.filter(|&n| n != k) else { continue };
            let there = |a: &&(Option<usize>, &Shot)| a.0.is_none_or(|m| m == k || m > n);
            let id = |a: Option<&(Option<usize>, &Shot)>| a.map_or(String::new(), |a| a.1.id.clone());
            near.push((n, id(all[..i].iter().rev().find(there)), id(all[i + 1..].iter().find(there))));
        }
        for (n, after, before) in near {
            (self.removed[n].after, self.removed[n].before) = (after, before);
        }
        let shot = self.removed.remove(k).shot;
        self.shots.insert(at, shot);
        at
    }
    pub fn shot(&mut self, shot: &str) -> Option<&mut Shot> {
        self.shots.iter_mut().find(|s| s.id == shot)
    }
}
