//! What a book.json holds. Fields this version does not know are kept as they are.

use super::library::is_id;
use crate::core::{layout::PageMode, pipeline::ColorMode, Options};
use crate::json::{Fields, Json};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

type Extra = Vec<(String, Json)>;

/// Rises when an older version would misread the file. It then leaves such a book alone.
const FORMAT: i64 = 1;

/// Rises when processing improves; older pages are made again from their photos.
pub const ENGINE: i64 = 13;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PageInfo {
    pub side: String,
    pub w: i64,
    pub h: i64,
    pub finger: bool,
    pub covered: bool,
    pub blurred: bool,
    pub glare: bool,
    pub torn: bool,   // the file of the photo is damaged or ends too early
    pub cut: bool,    // print goes on where the photo ends
    pub laser: bool,  // flattened with measured heights
    pub hidden: bool, // left out of exports
    pub fine: bool,   // something looks wrong with it, but somebody looked at all of that and found it fine
    pub extra: Extra,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Queued,
    Done,
    Error,
}

/// A page of the book as it lies there, which is one or two pages of paper: the photo that is shown,
/// what is decided about it, and what was made of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub id: String,
    pub name: String, // of the file it was imported from
    pub added: String,
    pub laser: bool,
    pub under: Vec<String>, // photos this one took the place of, the latest first
    pub also: Vec<String>,  // photos that took the place of this one, until that was undone

    pub gone: Option<Gone>,
    pub over: Option<Options>, // a look of its own
    pub more: Extra,           // what that holds that this version does not know
    pub out: Vec<String>, // the halves of the photo whose pages are left out of exports, whatever pages there are now
    pub fine: Vec<String>, // what somebody looked at and found fine; see `accept`

    pub rev: i64, // the name of what is asked for; see `name`
    pub status: Status,
    pub error: String,
    pub made: i64, // the name of the pages that are shown, or -1
    pub pages: Vec<PageInfo>,
    pub way: i64, // how far the photo was turned for them
    pub ms: i64,
    pub dpi: f64,
    pub engine: i64,
    pub mode: String, // colour mode the pages were made with
    pub extra: Extra,
}

/// It was taken out of the book. It keeps its place among the others, so nothing about that has to
/// be guessed when it comes back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Gone {
    pub turn: usize,  // the latest has the highest
    pub undone: bool, // an undo of its capture took it out, and not somebody who wanted it gone
}

/// All there is to say about a book. To change one is to make another one of it: photos that stay
/// as they are, are shared by both.
#[derive(Clone, Debug)]
pub struct Book {
    pub id: String,
    pub title: String,
    pub created: String,
    pub options: Options,
    pub more: Extra, // as for a photo
    pub shots: Vec<Arc<Shot>>, // in their order, those taken out as well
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
    f.take("each"); // once, the two pages of a photo could look different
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
    };
    f.done().map(|more| (o, more))
}

pub fn write_options(o: &Options, more: &Extra) -> Json {
    let pages = match o.pages {
        PageMode::Auto => "auto",
        PageMode::Single => "single",
        PageMode::Double => "double",
    };
    let known = vec![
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
    object(known, more)
}

fn object(known: Vec<(&str, Json)>, extra: &Extra) -> Json {
    Json::Obj(known.into_iter().map(|(k, v)| (k.to_string(), v)).chain(extra.iter().cloned()).collect())
}

/// Carries a change of the book's settings over to those of one capture, except where that
/// capture has its own. One that lay the other way round than the rest still does.
pub fn follow(own: &mut Options, old: &Options, new: &Options) {
    macro_rules! each { ($($k:ident)*) => { $(if own.$k == old.$k { own.$k = new.$k; })* } }
    each!(pages color flatten fingers edges specks swap_lr turn quality trim);
    own.rotate = (own.rotate - old.rotate + new.rotate).rem_euclid(360);
}

/// Settings of a book, or of photos of their own (none: those of the book)
#[derive(Clone, Default)]
pub struct Looks {
    pub all: Option<Options>,
    pub own: Vec<(String, Option<Options>)>,
}

/// Changes the settings of a book, or gives photos their own, or both. A photo that was taken again
/// meanwhile hands it to the one in its place. Returns whether anybody was there for it.
pub fn dress(b: &mut Book, new: Looks) -> bool {
    let normal = |mut o: Options| {
        o.normalize();
        o
    };
    let mut any = false;
    if let Some(new) = new.all.map(normal) {
        any = true;
        let was = std::mem::replace(&mut b.options, new.clone());
        for s in b.shots.iter_mut().filter(|s| s.over.is_some()) {
            let s = Arc::make_mut(s);
            if let Some(own) = &mut s.over {
                follow(own, &was, &new);
            }
            s.over.take_if(|own| *own == new);
        }
    }
    for (shot, own) in new.own {
        if let Some(i) = b.page(&shot) {
            any = true;
            let own = own.map(normal).filter(|o| *o != b.options);
            b.shot(i).over = own;
        }
    }
    any
}

/// The name of what is made of a photo with one look. Pages are kept under it, so whoever wants
/// that look again finds them, and nobody else ever writes there.
pub fn name(o: &Options, laser: bool) -> i64 {
    let mut o = o.clone();
    o.normalize();
    let text = format!("{ENGINE} {laser} {}", write_options(&o, &Vec::new()).write(false));
    // FNV-1a, folded to what a number in JSON can hold. Earlier versions counted, from 0.
    let h = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    ((h ^ h >> 47) & ((1 << 47) - 1) | 1 << 47) as i64
}

/// What can look wrong with a page, apart from its number.
pub const FLAWS: [&str; 7] = ["blurred", "covered", "glare", "torn", "cut", "tiny", "error"];

impl PageInfo {
    /// So small that print can hardly be read: some 80 dots to the inch
    fn tiny(&self) -> bool {
        (1..700).contains(&self.w.max(self.h))
    }
    /// What looks wrong, where the capture could not be made again if it `failed`
    fn flaws(&self, failed: bool) -> impl Iterator<Item = &'static str> {
        let is = [self.blurred, self.covered, self.glare, self.torn, self.cut, self.tiny(), failed];
        FLAWS.into_iter().zip(is).filter(|f| f.1).map(|f| f.0)
    }
    fn read(j: Json) -> Option<PageInfo> {
        let mut f = Fields::new(j);
        f.take("tiny"); // follows from the size
        f.take("mode");
        let p = PageInfo { side: f.str("side"), w: f.int("w"), h: f.int("h"), finger: f.bool("finger"), covered: f.bool("covered"), blurred: f.bool("blurred"), glare: f.bool("glare"), torn: f.bool("torn"), cut: f.bool("cut"), laser: f.bool("laser"), hidden: f.bool("hidden"), fine: f.bool("fine"), extra: Vec::new() };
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
            ("torn", self.torn.into()),
            ("cut", self.cut.into()),
            ("laser", self.laser.into()),
            ("hidden", self.hidden.into()),
            ("fine", self.fine.into()),
        ];
        if self.tiny() {
            known.push(("tiny", true.into()));
        }
        object(known, &self.extra)
    }
}

/// Whether a file with pages may go: no photo of the book shows them, and nobody is at this one.
pub fn needless(file: &str, b: &Book, busy: &[String]) -> bool {
    let Some((shot, rest)) = file.split_once("_r") else { return false };
    let Some(name) = rest.split('_').next().and_then(|r| r.parse::<i64>().ok()) else { return false };
    !busy.iter().any(|b| b == shot) && !b.shots.iter().any(|s| s.id == shot && s.made == name)
}

/// What came of the work on a photo. It is kept beside the pages as well.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub pages: Vec<PageInfo>,
    pub way: i64,
    pub ms: i64,
    pub dpi: Option<f64>, // where the size of the paper was measured
    pub mode: String,
}

impl Made {
    pub fn read(b: &[u8]) -> Option<Made> {
        let mut f = Fields::new(Json::parse(b)?);
        let dpi = f.has("dpi").then(|| f.f64("dpi"));
        let m = Made { pages: f.arr("pages").into_iter().map(PageInfo::read).collect::<Option<_>>()?, way: f.int("way"), ms: f.int("ms"), dpi, mode: f.str("mode") };
        f.done().filter(|_| !m.pages.is_empty()).map(|_| m)
    }
    pub fn write(&self) -> Json {
        let mut known = vec![("pages", Json::Arr(self.pages.iter().map(PageInfo::write).collect())), ("way", self.way.into()), ("ms", self.ms.into()), ("mode", self.mode.as_str().into())];
        known.extend(self.dpi.map(|d| ("dpi", d.into())));
        object(known, &Vec::new())
    }
}

impl Shot {
    /// A capture that waits to be processed.
    pub fn new(id: String, added: String, dpi: f64, laser: bool) -> Shot {
        Shot { id, name: String::new(), added, laser, under: Vec::new(), also: Vec::new(), gone: None, over: None, more: Vec::new(), out: Vec::new(), fine: Vec::new(), rev: -1, status: Status::Queued, error: String::new(), made: -1, pages: Vec::new(), way: 0, ms: 0, dpi, engine: 0, mode: String::new(), extra: Vec::new() }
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
            name: f.str("name"),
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
            gone: None,
            under: strings(f.arr("under")),
            also: strings(f.arr("also")),
            out: strings(f.arr("out")),
            fine: strings(f.arr("fine")),
            extra: Vec::new(),
        };
        crate::sys::parse_time(&s.added)?;
        // They become names of files, and a book may come from somebody else.
        if !s.names().all(is_id) {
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
        for (k, v) in [("name", &self.name), ("error", &self.error)] {
            if !v.is_empty() {
                known.push((k, v.as_str().into()));
            }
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
        for (k, v) in [("under", &self.under), ("also", &self.also), ("out", &self.out), ("fine", &self.fine)] {
            if !v.is_empty() {
                known.push((k, Json::Arr(v.iter().map(|s| s.as_str().into()).collect())));
            }
        }
        object(known, &self.extra)
    }
    /// The colour mode the pages were made with.
    pub fn color(&self) -> ColorMode {
        color_of(&self.mode).unwrap_or(ColorMode::Clean)
    }
    /// All photos of this page, the one that is shown first
    pub fn names(&self) -> impl Iterator<Item = &str> + Clone {
        std::iter::once(&self.id).chain(&self.under).chain(&self.also).map(String::as_str)
    }
    /// Asks for pages with this name, unless they are what it has, or they cannot be made. If they
    /// are `known`, nobody has to make them. Returns whether that was so.
    fn ask(&mut self, name: i64, known: impl FnOnce() -> Option<Made>) -> bool {
        self.rev = name;
        self.error.clear();
        self.fine.retain(|f| !f.ends_with(" error")); // the next time, it is another one
        self.status = if self.made == name { Status::Done } else { Status::Queued };
        self.marked();
        let found = if self.status == Status::Queued { known() } else { None };
        found.map(|m| self.enter(name, m)).is_some()
    }
    /// Notes what is there of a photo that was not looked after for a while. What was `lost` is made
    /// anew, and so is what may work now.
    pub fn check(s: &mut Arc<Shot>, lost: bool, laser: bool) {
        let again = !s.error.is_empty() && s.engine < ENGINE;
        if lost || again || laser != s.laser {
            let s = Arc::make_mut(s);
            (s.laser, s.rev, s.made) = (laser, -1, if lost { -1 } else { s.made });
        }
    }
    /// Whether it still waits for the pages of this name.
    pub fn waits(&self, name: i64) -> bool {
        self.rev == name && self.status == Status::Queued
    }
    /// The pages of this name are there.
    pub fn enter(&mut self, name: i64, m: Made) {
        // 385 is what earlier versions took for the resolution of the scanner.
        self.dpi = m.dpi.unwrap_or(if self.dpi == 385.0 { super::library::NATIVE_DPI } else { self.dpi });
        (self.pages, self.way, self.ms, self.mode) = (m.pages, m.way, m.ms, m.mode);
        (self.rev, self.made, self.status, self.engine) = (name, name, Status::Done, ENGINE);
        self.error.clear();
        self.marked();
    }
    /// Notes that this went wrong. Pages made before, if there are any, stay in use. It is tried
    /// `again` at the next start, unless the photo itself is to blame.
    pub fn failed(&mut self, why: String, again: bool) {
        self.status = if self.made >= 0 && !self.pages.is_empty() { Status::Done } else { Status::Error };
        (self.error, self.engine) = (why, if again { 0 } else { ENGINE });
        self.marked();
    }
    /// Has the pages show what was decided about them, which goes by where they lie in the photo.
    pub fn marked(&mut self) {
        for p in &mut self.pages {
            let place = lying(&p.side, self.way);
            p.hidden = holds(&self.out, place);
            // What nobody has seen yet is not fine, whatever else about the page is.
            let mut flaws = p.flaws(!self.error.is_empty()).peekable();
            p.fine = flaws.peek().is_some() && flaws.all(|f| halves(place).iter().all(|h| self.fine.iter().any(|s| s.split_once(' ') == Some((h, f)))));
        }
    }
    /// The same photo with what is decided about another one of this page, or about this one at
    /// another time. How a page looks is found fine for one photo only.
    pub fn decided(mut self, by: &Shot) -> Shot {
        (self.over, self.more, self.out, self.gone) = (by.over.clone(), by.more.clone(), by.out.clone(), by.gone);
        if self.id == by.id {
            self.fine.clone_from(&by.fine);
        } else {
            self.fine.retain(|f| !f.contains('>'));
            self.fine.extend(by.fine.iter().filter(|f| f.contains('>')).cloned());
            self.fine.sort();
        }
        self.marked();
        self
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

/// Notes that something is fine although it does not look it: a flaw of the page at one place, as
/// in "L blurred", or a jump of the printed numbers, as in "13>20". Only what somebody has seen is
/// fine. Whatever turns up later about the same page has to be told.
pub fn accept(set: &mut Vec<String>, what: &str) {
    match what.split_once(' ') {
        Some((place, flaw)) => set.extend(halves(place).iter().map(|h| format!("{h} {flaw}"))),
        None => set.push(what.into()),
    }
    set.sort();
    set.dedup();
}
/// Whether this is something that can be found fine
pub fn acceptable(what: &str) -> bool {
    let number = |s: &str| s.len() < 10 && s.parse::<i64>().is_ok();
    what.split_once('>').is_some_and(|(a, b)| number(a) && number(b)) || what.split_once(' ').is_some_and(|(p, f)| ["L", "R", "S"].contains(&p) && FLAWS.contains(&f))
}

/// Which page this was before the photo was turned upside down.
pub fn lying(side: &str, rotate: i64) -> &str {
    match side {
        "L" if rotate >= 180 => "R",
        "R" if rotate >= 180 => "L",
        s => s,
    }
}

fn strings(v: Vec<Json>) -> Vec<String> {
    v.iter().filter_map(|j| j.as_str().map(String::from)).collect()
}

/// Where the next capture goes.
#[derive(Clone, Copy)]
pub enum Place<'a> {
    End,
    Of(&'a str), // takes the place of this one
    Before(&'a str),
}
impl<'a> Place<'a> {
    /// As it is noted beside the photo, for the case that the book cannot be saved
    pub fn write(&self) -> Option<String> {
        match self {
            Place::End => None,
            Place::Of(id) => Some(format!("of {id}")),
            Place::Before(id) => Some(format!("before {id}")),
        }
    }
    pub fn read(s: &'a str) -> Place<'a> {
        match s.trim().split_once(' ') {
            Some(("of", id)) => Place::Of(id),
            Some(("before", id)) => Place::Before(id),
            _ => Place::End,
        }
    }
}

/// How many earlier photos are asked for what a lamp hides.
pub const OLDER: usize = 3;

impl Book {
    fn empty(id: &str, title: String, created: String) -> Book {
        Book { id: id.into(), title, created, options: Options::default(), more: Vec::new(), shots: Vec::new(), extra: Vec::new() }
    }
    pub fn new(id: &str, title: String, created: String, options: Options) -> Book {
        Book { options, ..Book::empty(id, title, created) }
    }
    pub fn read(b: &[u8]) -> Option<Book> {
        let mut f = Fields::new(Json::parse(b)?);
        if f.int("format") > FORMAT {
            return None;
        }
        let (options, more) = read_options(f.take("options").unwrap_or(Json::Null))?;
        let mut k = Book { options, more, ..Book::empty(&f.str("id"), f.str("title"), f.str("created")) };
        crate::sys::parse_time(&k.created)?;
        let there = f.arr("shots").into_iter().map(Shot::read).collect::<Option<Vec<_>>>()?;
        k.fill(there, f.arr("removed"));
        f.done().map(|extra| Book { extra, ..k })
    }
    /// Whatever can still be read of a damaged file.
    pub fn salvage(b: &[u8], id: &str, created: String, title: String) -> Book {
        let mut k = Book::empty(id, title, created);
        let Some(j) = Json::parse(b) else { return k };
        if let Some(t) = j.get("title").and_then(Json::as_str).filter(|t| !t.is_empty()) {
            k.title = t.into();
        }
        if let Some((o, more)) = j.get("options").and_then(|o| read_options(o.clone())) {
            (k.options, k.more) = (o, more);
        }
        let get = |name: &str| if let Some(Json::Arr(v)) = j.get(name) { v.clone() } else { Vec::new() };
        k.fill(get("shots").into_iter().filter_map(Shot::read).collect(), get("removed"));
        k
    }
    /// Takes in what a file lists: those in the book, and those taken out, each with its place in
    /// the whole order. Every photo belongs to one page only.
    fn fill(&mut self, there: Vec<Shot>, removed: Vec<Json>) {
        let out = removed.into_iter().enumerate().filter_map(|(turn, j)| {
            let mut f = Fields::new(j);
            let at = f.has("at").then(|| f.int("at"));
            let beside = ["after", "before"].map(|k| f.str(k));
            Some((at, beside, Shot { gone: Some(Gone { turn, undone: f.bool("undone") }), ..Shot::read(f.take("shot")?)? }))
        });
        let (there, mut out) = (there.into_iter(), out.collect::<Vec<_>>());
        let mut seen: HashSet<String> = HashSet::new();
        let mut own = |mut s: Shot| -> Option<Arc<Shot>> {
            if !seen.insert(s.id.clone()) {
                return None;
            }
            s.under.retain(|u| seen.insert(u.clone()));
            s.also.retain(|u| seen.insert(u.clone()));
            Some(Arc::new(s))
        };
        self.shots = there.filter_map(&mut own).collect();
        // Earlier versions noted what was beside it when it was taken out, and `at` counted only what
        // was still there: so it goes back from the last to the first. Now `at` is its place among all.
        if out.iter().any(|(_, beside, _)| beside.iter().any(|b| !b.is_empty())) {
            out.reverse();
            out.iter_mut().for_each(|o| o.0 = None);
        } else {
            out.sort_by_key(|o| o.0);
        }
        for (at, [after, before], s) in out {
            // Names start with the time, so without a place this is where it was at first.
            let by_time = || self.shots.iter().rposition(|o| o.id < s.id).map_or(0, |i| i + 1);
            let at = at.map(|at| at.max(0) as usize).or_else(|| self.page(&after).map(|i| i + 1)).or_else(|| self.page(&before)).unwrap_or_else(by_time);
            if let Some(s) = own(s) {
                self.shots.insert(at.min(self.shots.len()), s);
            }
        }
        // Earlier versions kept what was decided with the pages only.
        let rotate = self.options.rotate;
        for s in self.shots.iter_mut().map(Arc::make_mut) {
            if s.way < 0 {
                s.way = s.over.as_ref().map_or(rotate, |o| o.rotate);
            }
            let of = |f: fn(&PageInfo) -> bool| s.pages.iter().filter(|p| f(p)).map(|p| lying(&p.side, s.way).to_string()).collect::<Vec<_>>();
            let (out, fine) = (of(|p| p.hidden), of(|p| p.fine));
            let had = std::mem::take(&mut s.out);
            (if had.is_empty() { out } else { had }).iter().for_each(|place| decide(&mut s.out, place, true));
            // They also took all of a page to be fine, which can only mean what they knew to tell.
            let had = std::mem::take(&mut s.fine);
            for f in if had.is_empty() { fine } else { had } {
                if acceptable(&f) {
                    accept(&mut s.fine, &f);
                } else {
                    ["blurred", "covered", "glare", "error"].iter().for_each(|k| accept(&mut s.fine, &format!("{f} {k}")));
                }
            }
            s.marked();
        }
    }
    pub fn write(&self) -> Json {
        let mut known = vec![
            ("format", FORMAT.into()),
            ("id", self.id.as_str().into()),
            ("title", self.title.as_str().into()),
            ("created", self.created.as_str().into()),
            ("options", write_options(&self.options, &self.more)),
            ("shots", Json::Arr(self.there().map(|s| s.write()).collect())),
        ];
        let mut out: Vec<_> = self.shots.iter().enumerate().filter_map(|(i, s)| Some((s.gone?, i, s))).collect();
        if !out.is_empty() {
            out.sort_by_key(|o| o.0.turn);
            let removed = |(gone, i, s): (Gone, usize, &Arc<Shot>)| {
                let undone = gone.undone.then(|| ("undone", true.into()));
                object([("at", i.into())].into_iter().chain(undone).chain([("shot", s.write())]).collect(), &Vec::new())
            };
            known.push(("removed", Json::Arr(out.into_iter().map(removed).collect())));
        }
        object(known, &self.extra)
    }

    /// Those that are in the book, which is all but those taken out
    pub fn there(&self) -> impl DoubleEndedIterator<Item = &Arc<Shot>> + Clone {
        self.shots.iter().filter(|s| s.gone.is_none())
    }
    /// The page that this photo belongs to, whether or not it is the one that is shown
    pub fn page(&self, photo: &str) -> Option<usize> {
        self.shots.iter().position(|s| s.names().any(|n| n == photo))
    }
    /// The same, if it is in the book
    pub fn now(&self, photo: &str) -> Option<usize> {
        self.page(photo).filter(|&i| self.shots[i].gone.is_none())
    }
    /// One of them, to change it
    pub fn shot(&mut self, i: usize) -> &mut Shot {
        Arc::make_mut(&mut self.shots[i])
    }
    /// The settings that hold for a photo
    pub fn look<'a>(&'a self, s: &'a Shot) -> &'a Options {
        s.over.as_ref().unwrap_or(&self.options)
    }
    /// Asks for the pages that every photo in the book should have now. One that `was` not shown has
    /// to `check` first what is there of it, and pages may be `known` from before. Returns the
    /// photos whose pages are to be made, and whether some were found.
    pub fn ask(&mut self, was: Option<&Book>, check: impl Fn(&mut Arc<Shot>), known: impl Fn(&str, i64) -> Option<Made>) -> (Vec<String>, bool) {
        let usual = [false, true].map(|laser| name(&self.options, laser));
        let had: HashSet<&str> = was.iter().flat_map(|b| b.there()).map(|s| s.id.as_str()).collect();
        let (mut new, mut found) = (Vec::new(), false);
        for s in self.shots.iter_mut().filter(|s| s.gone.is_none()) {
            if !had.contains(s.id.as_str()) {
                check(s);
            }
            let want = s.over.as_ref().map_or(usual[s.laser as usize], |o| name(o, s.laser));
            if s.rev != want {
                let s = Arc::make_mut(s);
                let id = s.id.clone();
                found |= s.ask(want, || known(&id, want));
                if s.status == Status::Queued {
                    new.push(id);
                }
            }
        }
        (new, found)
    }
    /// Whether nothing would be missed if this book went: at most photos whose capture was undone.
    pub fn bare(&self) -> bool {
        self.shots.iter().all(|s| s.gone.is_some_and(|g| g.undone))
    }

    /// Enters a new photo. Returns the one that it replaced, and whether nothing says any more where
    /// it was to go: then it is at the end. It takes the place of one that was taken out, too.
    pub fn enter(&mut self, mut s: Shot, place: Place) -> (Option<Arc<Shot>>, bool) {
        let at = match place {
            Place::End => None,
            Place::Of(id) | Place::Before(id) => self.page(id),
        };
        match (place, at) {
            (Place::Of(_), Some(i)) if self.shots[i].gone.is_none() => {
                let was = self.shots[i].clone();
                // The same pages will be on it. Until they are made, this is what they are taken to be.
                s.pages = was.pages.iter().map(|p| PageInfo { side: p.side.clone(), w: p.w, h: p.h, ..Default::default() }).collect();
                s.way = was.way;
                // What a lamp hides in this photo may be seen in those before it.
                s.under = std::iter::once(&was.id).chain(&was.under).cloned().collect();
                s.also.clone_from(&was.also);
                self.shots[i] = Arc::new(s.decided(&was));
                (Some(was), false)
            }
            _ => {
                self.shots.insert(at.unwrap_or(self.shots.len()), Arc::new(s));
                (None, at.is_none() && !matches!(place, Place::End))
            }
        }
    }
    /// Takes pages out of the book, or puts them back. Returns whether that changed any.
    pub fn take_out(&mut self, photos: &[String], undone: bool) -> bool {
        let turn = self.shots.iter().filter_map(|s| s.gone).map(|g| g.turn + 1).max().unwrap_or(0);
        let some: Vec<usize> = photos.iter().filter_map(|p| self.now(p)).collect();
        some.iter().enumerate().for_each(|(k, &i)| self.shot(i).gone = Some(Gone { turn: turn + k, undone }));
        !some.is_empty()
    }
    pub fn put_back(&mut self, photos: &[String]) -> bool {
        let some: Vec<usize> = photos.iter().filter_map(|p| self.page(p)).filter(|&i| self.shots[i].gone.is_some()).collect();
        some.iter().for_each(|&i| self.shot(i).gone = None);
        !some.is_empty()
    }
    /// Puts all in this order. Whoever it does not name, such as those taken out, stays before the
    /// one that follows it, or at the end.
    pub fn arrange(&mut self, order: &[String]) {
        let place: HashMap<&str, usize> = order.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
        let mut k = usize::MAX;
        let mut all: Vec<_> = self.shots.drain(..).rev().map(|s| {
            k = s.names().find_map(|n| place.get(n).copied()).unwrap_or(k);
            (k, s)
        }).collect();
        all.reverse();
        all.sort_by_key(|a| a.0);
        self.shots = all.into_iter().map(|a| a.1).collect();
    }
}
