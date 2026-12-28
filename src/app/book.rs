//! What a book.json holds. Fields this version does not know are kept as they are.

use super::library::is_id;
use crate::core::{layout::PageMode, pipeline::{ColorMode, Own}, Options};
use crate::json::{Fields, Json};
use std::collections::{BTreeSet, HashMap};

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
    pub torn: bool,   // the file of the photo is damaged or ends too early
    pub cut: bool,    // print goes on where the photo ends
    pub laser: bool,  // flattened with measured heights
    pub hidden: bool, // left out of exports
    pub fine: bool,   // something looks wrong with it, but somebody looked at all of that and found it fine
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
    pub name: String, // of the file it was imported from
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
    pub moves: i64, // how often it went to another book; see `one_place`
    pub under: Vec<String>, // captures this one took the place of, the latest first
    pub out: Vec<String>, // the halves of the photo whose pages are left out of exports, whatever pages there are now
    pub fine: Vec<String>, // what somebody looked at and found fine; see `accept`
    pub extra: Extra,
}

/// A capture that was taken out of the book. It keeps its place in the whole order, which is that
/// of all captures, whether they are in the book or not. So nothing about it has to be guessed from
/// its neighbours, who come, go and move just the same.
#[derive(Clone, Debug)]
pub struct Removed {
    pub place: usize,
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
    pub sent: Vec<Removed>,    // moved to another book, which is not on the disk like that yet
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
        let p = PageInfo { side: f.str("side"), w: f.int("w"), h: f.int("h"), finger: f.bool("finger"), covered: f.bool("covered"), blurred: f.bool("blurred"), glare: f.bool("glare"), torn: f.bool("torn"), cut: f.bool("cut"), laser: f.bool("laser"), hidden: f.bool("hidden"), fine: f.bool("fine"), mode: f.str("mode"), extra: Vec::new() };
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
        if !self.mode.is_empty() {
            known.push(("mode", self.mode.as_str().into()));
        }
        object(known, &self.extra)
    }
}

impl Shot {
    /// A capture that waits to be processed.
    pub fn new(id: String, added: String, dpi: f64, laser: bool) -> Shot {
        Shot { id, name: String::new(), added, status: Status::Queued, error: String::new(), pages: Vec::new(), over: None, more: Vec::new(), rev: 0, made: -1, way: 0, ms: 0, dpi, laser, engine: 0, mode: String::new(), moves: 0, under: Vec::new(), out: Vec::new(), fine: Vec::new(), extra: Vec::new() }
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
            moves: f.int("moves"),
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
        if self.moves != 0 {
            known.push(("moves", self.moves.into()));
        }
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
            p.hidden = holds(&self.out, place);
            // What nobody has seen yet is not fine, whatever else about the page is.
            let mut flaws = p.flaws(!self.error.is_empty()).peekable();
            p.fine = flaws.peek().is_some() && flaws.all(|f| halves(place).iter().all(|h| self.fine.iter().any(|s| s.split_once(' ') == Some((h, f)))));
        }
    }
    /// Asks for the pages to be made again.
    pub fn redo(&mut self) {
        self.rev += 1;
        self.status = Status::Queued;
        self.error.clear();
        self.fine.retain(|f| !f.ends_with(" error")); // the next time, it is another one
        self.marked();
    }
    /// Notes that this went wrong. Pages made before, if there are any, stay in use.
    pub fn failed(&mut self, why: String, engine: i64) {
        self.status = if self.made >= 0 && !self.pages.is_empty() { Status::Done } else { Status::Error };
        (self.error, self.engine) = (why, engine);
        self.marked();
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

impl Removed {
    /// Earlier versions noted the neighbours instead, which come along.
    fn read(j: Json) -> Option<(Removed, Option<[String; 2]>)> {
        let mut f = Fields::new(j);
        let near = f.take("after").map(|a| [a.as_str().unwrap_or_default().to_string(), f.str("before")]);
        Some((Removed { place: f.int("at").try_into().ok()?, undone: f.bool("undone"), shot: Shot::read(f.take("shot")?)? }, near))
    }
    fn write(&self) -> Json {
        let mut known = vec![("at", self.place.into())];
        if self.undone {
            known.push(("undone", true.into()));
        }
        known.push(("shot", self.shot.write()));
        object(known, &Vec::new())
    }
}

/// Where an order names a capture, or one that it has taken the place of.
fn named(order: &[String]) -> impl Fn(&Shot) -> Option<usize> + '_ {
    let place: HashMap<&str, usize> = order.iter().enumerate().map(|(i, s)| (s.as_str(), i)).collect();
    move |shot| std::iter::once(&shot.id).chain(&shot.under).find_map(|id| place.get(id.as_str()).copied())
}
/// Finds a capture among these, or the one that took its place.
fn among<'a>(shots: impl Iterator<Item = &'a Shot> + Clone, id: &str) -> Option<usize> {
    shots.clone().position(|s| s.id == id).or_else(|| shots.clone().position(|s| s.under.iter().any(|u| u == id)))
}

/// Moves captures from one book to another, provided that they still are as they were `seen`;
/// otherwise nothing changes. They keep the look they have. `order` says where they belong there,
/// for an undo; without it they come last. Pages still to be made are made there, under a new
/// number, so that whoever is at them in the old book does not get in the way of that. The old book
/// keeps a note of them until the other one is on the disk.
pub fn carry(from: &mut Book, to: &mut Book, seen: &[Shot], order: &[String]) -> bool {
    if !seen.iter().all(|s| from.shots.contains(s)) {
        return false;
    }
    for s in seen {
        let mut s = s.clone();
        s.moves += 1;
        from.rearrange(|b, _| {
            b.shots.retain(|o| o.id != s.id);
            b.sent.push(Removed { place: 0, undone: false, shot: s.clone() });
        });
        s.over = Some(s.over.unwrap_or_else(|| from.options.clone())).filter(|own| *own != to.options);
        if s.status == Status::Queued {
            s.redo();
        }
        to.arrived(|id| id == s.id || s.under.iter().any(|u| u == id)); // it may have been taken again there
        // Behind the nearest one that precedes it in that order, or else before the next one.
        let i = named(order)(&s).and_then(|i| order[..i].iter().rev().find_map(|id| to.place(id)).map(|n| n + 1).or_else(|| order[i + 1..].iter().find_map(|id| to.place(id))));
        to.insert(i.unwrap_or(usize::MAX), s);
    }
    true
}

/// Where the next capture goes.
#[derive(Clone, Copy)]
pub enum Place<'a> {
    End,
    Of(&'a str), // takes the place of this capture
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
const OLDER: usize = 3;

/// The files in the folders of a book: those of its pages, and those of what was taken out
#[derive(Clone, Default, Debug)]
pub struct Found {
    pub raw: BTreeSet<String>,
    pub removed: BTreeSet<String>,
}
/// A file that is not where the books say. Places are a book, and whether it is in the folder for
/// what was taken out.
#[derive(Debug, PartialEq)]
pub struct Stray {
    pub file: String,
    pub is: (usize, bool),
    pub to: (usize, bool),
    pub twin: Option<(usize, bool)>, // the book that it belongs to has it already, here
}

/// The capture whose file this is
pub fn whose(file: &str) -> &str {
    file.split('.').next().unwrap_or_default()
}

/// Sees that each capture is in one book, after an end at any moment: a move changes two books,
/// and maybe only one of them was saved. The one that got it last has it. Returns which changed.
pub fn one_place(books: &mut [&mut Book]) -> Vec<bool> {
    // How often it was moved at most, and whether a book has it like that, or only a note of it
    let mut last: HashMap<String, (i64, bool)> = HashMap::new();
    for (s, has) in books.iter().flat_map(|b| b.whole().into_iter().map(|a| (a.1, !b.sent.iter().any(|r| r.shot.id == a.1.id)))) {
        let n = last.entry(s.id.clone()).or_default();
        *n = (s.moves, has).max(*n);
    }
    let mut changed = Vec::new();
    for b in books {
        let was = (b.shots.len(), b.removed.len(), b.sent.len());
        b.rearrange(|b, _| {
            b.shots.retain(|s| s.moves == last[&s.id].0);
            b.removed.retain(|r| r.shot.moves == last[&r.shot.id].0);
            // The other book was not saved with it, so it stays.
            for r in std::mem::take(&mut b.sent) {
                if last.get_mut(&r.shot.id).is_some_and(|n| *n == (r.shot.moves, false) && !std::mem::replace(&mut n.1, true)) {
                    b.shots.push(r.shot);
                }
            }
        });
        changed.push(was != (b.shots.len(), b.removed.len(), 0));
    }
    changed
}

/// Photos that no book knows, and in which they are: what had just come when the app ended. Files
/// in folders that cannot be told about are `unsure`, and nothing is done about these.
pub fn unknown(books: &[&Book], found: &[Found], unsure: &BTreeSet<String>) -> Vec<(usize, String)> {
    let mut seen = BTreeSet::new();
    let mut v = Vec::new();
    for (k, f) in found.iter().enumerate() {
        for file in f.raw.iter().filter(|f| f.strip_suffix(".jpg") == Some(whose(f)) && !unsure.contains(*f)) {
            if !books.iter().any(|b| b.holds(whose(file)).is_some()) && seen.insert(file) {
                v.push((k, whose(file).to_string()));
            }
        }
    }
    v
}

/// The files that are not where they belong. What no book knows stays: nothing is destroyed.
pub fn strays(books: &[&Book], found: &[Found], unsure: &BTreeSet<String>) -> Vec<Stray> {
    let mut v = Vec::new();
    for (k, f) in found.iter().enumerate() {
        for (out, file) in f.raw.iter().map(|f| (false, f)).chain(f.removed.iter().map(|f| (true, f))).filter(|f| !unsure.contains(f.1)) {
            let to = match books[k].holds(whose(file)) {
                Some(there) => (k, !there),
                // What was replaced or taken out is kept in both books.
                None if out => continue,
                None => match books.iter().enumerate().find_map(|(o, b)| Some((o, !b.holds(whose(file))?))) {
                    Some(o) => o,
                    None => continue,
                },
            };
            if to != (k, out) {
                let twin = [false, true].into_iter().find(|&out| if out { &found[to.0].removed } else { &found[to.0].raw }.contains(file));
                v.push(Stray { file: file.clone(), is: (k, out), to, twin: twin.filter(|_| to.0 != k).map(|out| (to.0, out)) });
            }
        }
    }
    v
}

impl Book {
    pub fn read(b: &[u8]) -> Option<Book> {
        let mut f = Fields::new(Json::parse(b)?);
        if f.int("format") > FORMAT {
            return None;
        }
        let (options, more) = read_options(f.take("options").unwrap_or(Json::Null))?;
        let mut k = Book { id: f.str("id"), title: f.str("title"), created: f.str("created"), options, more, shots: f.arr("shots").into_iter().map(Shot::read).collect::<Option<_>>()?, removed: Vec::new(), sent: f.arr("sent").into_iter().filter_map(Removed::read).map(|r| r.0).collect(), extra: Vec::new() };
        k.list_removed(f.arr("removed"));
        crate::sys::parse_time(&k.created)?;
        // Earlier versions kept them with the pages only.
        for s in k.shots.iter_mut().chain(k.removed.iter_mut().map(|r| &mut r.shot)) {
            if s.way < 0 {
                s.way = s.over.as_ref().unwrap_or(&k.options).rotate;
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
        f.done().map(|extra| Book { extra, ..k })
    }
    /// Whatever can still be read of a damaged file.
    pub fn salvage(b: &[u8], id: &str, created: String, title: String) -> Book {
        let mut k = Book { id: id.into(), title, created, options: Options::default(), more: Vec::new(), shots: Vec::new(), removed: Vec::new(), sent: Vec::new(), extra: Vec::new() };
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
        let get = |name: &str| if let Some(Json::Arr(v)) = j.get(name) { v.clone() } else { Vec::new() };
        k.sent = get("sent").into_iter().filter_map(Removed::read).map(|r| r.0).collect();
        k.list_removed(get("removed"));
        k.rearrange(|b, _| b.removed.retain(|r| !b.shots.iter().any(|s| s.id == r.shot.id)));
        k
    }
    /// Reads those taken out. For those that earlier versions noted, the place is what can be told
    /// from the neighbours. The latest goes first: its own are in the book, and those of the ones
    /// before may be among those after.
    fn list_removed(&mut self, list: Vec<Json>) {
        let (removed, near): (Vec<_>, Vec<_>) = list.into_iter().filter_map(Removed::read).unzip();
        if near.iter().any(Option::is_some) {
            let mut all: Vec<&Shot> = self.shots.iter().collect();
            for (r, near) in removed.iter().zip(&near).rev() {
                let find = |k: usize| near.as_ref().and_then(|n| among(all.iter().copied(), &n[k]));
                all.insert(find(1).or_else(|| find(0).map(|i| i + 1)).unwrap_or(r.place.min(all.len())), &r.shot);
            }
            let all: Vec<String> = all.into_iter().map(|s| s.id.clone()).collect();
            self.removed = removed;
            self.rearrange(|_, now| *now = all);
        } else {
            self.removed = removed;
        }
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
        if !self.sent.is_empty() {
            known.push(("sent", Json::Arr(self.sent.iter().map(Removed::write).collect())));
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
    /// Whether a capture is among the pages, or was taken out or replaced
    pub fn holds(&self, shot: &str) -> Option<bool> {
        if self.find(shot).is_some() {
            return Some(true);
        }
        let known = |s: &Shot| s.id == shot || s.under.iter().any(|u| u == shot);
        self.shots.iter().chain(self.removed.iter().map(|r| &r.shot)).any(known).then_some(false)
    }
    /// Enters a new capture. Returns the place of the one that it replaced, and that one, and
    /// whether the one that was to say where is not there: then it is at the end.
    pub fn enter(&mut self, mut s: Shot, place: Place) -> (Option<(usize, Shot)>, bool) {
        // One for a page that was taken out meanwhile goes where that was.
        // The place is one among the pages if it takes that, or else one in the whole order.
        let (at, takes) = match place {
            Place::End => (None, false),
            Place::Of(id) => self.now(id).map_or_else(|| (self.place(id), false), |i| (Some(i), true)),
            Place::Before(id) => (self.place(id), false),
        };
        let lost = at.is_none() && !matches!(place, Place::End);
        match at {
            Some(i) if takes => {
                let was = &self.shots[i];
                (s.over, s.more, s.out, s.way) = (was.over.clone(), was.more.clone(), was.out.clone(), was.way);
                s.fine = was.fine.iter().filter(|f| f.contains('>')).cloned().collect(); // what lies between the pages is the same, but not how they look
                // The same pages will be on it, and they stay in or out of the export.
                s.pages = was.pages.iter().map(|p| PageInfo { side: p.side.clone(), w: p.w, h: p.h, hidden: p.hidden, ..Default::default() }).collect();
                // What a lamp hides in this photo may be seen in those before it.
                s.under = std::iter::once(&was.id).chain(&was.under).take(OLDER).cloned().collect();
                (Some((i, self.replace(i, s))), lost)
            }
            Some(i) => {
                self.insert(i, s);
                (None, lost)
            }
            None => {
                self.shots.push(s);
                (None, lost)
            }
        }
    }
    /// Every change of who is in the book, who is not, and in which order. `f` gets the names of all
    /// in the whole order. Whatever it does to them and to the lists, the captures are in the order
    /// of the names afterwards, and those that are out of the book have their places in it.
    pub fn rearrange<T>(&mut self, f: impl FnOnce(&mut Book, &mut Vec<String>) -> T) -> T {
        let mut all: Vec<String> = self.whole().into_iter().map(|a| a.1.id.clone()).collect();
        let r = f(self, &mut all);
        let there: BTreeSet<&String> = self.shots.iter().chain(self.out().map(|r| &r.shot)).map(|s| &s.id).collect();
        let place: HashMap<String, usize> = all.iter().filter(|id| there.contains(id)).enumerate().map(|(i, id)| (id.clone(), i)).collect();
        let place = |s: &Shot| place.get(&s.id).copied().unwrap_or(usize::MAX);
        self.shots.sort_by_key(place);
        self.removed.iter_mut().chain(&mut self.sent).for_each(|r| r.place = place(&r.shot));
        r
    }
    /// Those that are not in the book: taken out, or on the way to another one
    fn out(&self) -> impl Iterator<Item = &Removed> {
        self.removed.iter().chain(&self.sent)
    }
    /// The whole order, and whether they are in the book.
    pub fn whole(&self) -> Vec<(bool, &Shot)> {
        let mut all: Vec<(bool, &Shot)> = self.shots.iter().map(|s| (true, s)).collect();
        let mut out: Vec<&Removed> = self.out().collect();
        out.sort_by_key(|r| r.place);
        for r in out {
            all.insert(r.place.min(all.len()), (false, &r.shot));
        }
        all
    }
    /// The names in the whole order, for an undo to come back to
    pub fn order(&self) -> Vec<String> {
        self.whole().into_iter().filter(|a| a.0 || !self.sent.iter().any(|r| r.shot.id == a.1.id)).map(|a| a.1.id.clone()).collect()
    }
    /// Puts all in this order, those that were taken out as well. Whoever it does not name stays
    /// before the one that follows it, or at the end.
    pub fn arrange(&mut self, order: &[String]) {
        let (named, mut k) = (named(order), usize::MAX);
        let mut all: Vec<(usize, String)> = self.whole().into_iter().rev().map(|(_, s)| {
            k = named(s).unwrap_or(k);
            (k, s.id.clone())
        }).collect();
        all.reverse();
        all.sort_by_key(|a| a.0);
        self.rearrange(|_, now| *now = all.into_iter().map(|a| a.1).collect());
    }
    /// Where this capture is in the whole order, or the one that took its place.
    pub fn place(&self, shot: &str) -> Option<usize> {
        among(self.whole().into_iter().map(|a| a.1), shot)
    }
    /// Puts a capture at this place in the whole order.
    pub fn insert(&mut self, place: usize, shot: Shot) {
        self.rearrange(|b, all| {
            all.insert(place.min(all.len()), shot.id.clone());
            b.shots.push(shot);
        });
    }
    /// Puts another capture in the place of the one at `i`, which it returns.
    pub fn replace(&mut self, i: usize, shot: Shot) -> Shot {
        std::mem::replace(&mut self.shots[i], shot)
    }
    /// Takes out the capture at `i`, and notes whether that was an undo.
    pub fn take_out(&mut self, i: usize, undone: bool) -> String {
        self.rearrange(|b, _| {
            let shot = b.shots.remove(i);
            let gone = shot.id.clone();
            b.removed.push(Removed { place: 0, undone, shot });
            gone
        })
    }
    /// Puts capture `k` of those taken out back to where it was, and returns where that is now.
    pub fn put_back(&mut self, k: usize) -> usize {
        let id = self.removed[k].shot.id.clone();
        self.rearrange(|b, _| {
            let shot = b.removed.remove(k).shot;
            b.shots.push(shot);
        });
        self.find(&id).unwrap()
    }
    /// The other book is on the disk with these, so there is no need to know of them here any more.
    pub fn arrived(&mut self, there: impl Fn(&str) -> bool) {
        self.rearrange(|b, _| b.sent.retain(|r| !there(&r.shot.id)));
    }
    /// Whether nothing would be missed if this book went: at most photos whose capture was undone.
    /// They come back with it when that is done again.
    pub fn bare(&self) -> bool {
        self.shots.is_empty() && self.sent.is_empty() && self.removed.iter().all(|r| r.undone)
    }
    pub fn shot(&mut self, shot: &str) -> Option<&mut Shot> {
        self.shots.iter_mut().find(|s| s.id == shot)
    }
}
