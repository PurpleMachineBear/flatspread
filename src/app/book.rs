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

#[derive(Clone, Debug)]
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
    pub ms: i64,
    pub dpi: f64,
    pub laser: bool,
    pub engine: i64,
    pub mode: String, // colour mode the pages were made with
    pub under: Vec<String>, // captures this one took the place of, the latest first
    pub out: Vec<String>, // where its pages left out of exports lie, whatever pages there are now
    pub extra: Extra,
}

/// A capture that was taken out of the book, and where it was.
#[derive(Clone, Debug)]
pub struct Removed {
    pub at: usize,
    pub after: String, // its neighbours then
    pub before: String,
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

fn write_options(o: &Options, more: &Extra) -> Json {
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
/// capture has its own.
pub fn follow(own: &mut Options, old: &Options, new: &Options) {
    macro_rules! each { ($($k:ident)*) => { $(if own.$k == old.$k { own.$k = new.$k; })* } }
    each!(pages color flatten fingers edges specks swap_lr rotate turn quality trim each);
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
        Shot { id, added, status: Status::Queued, error: String::new(), pages: Vec::new(), over: None, more: Vec::new(), rev: 0, made: -1, ms: 0, dpi, laser, engine: 0, mode: String::new(), under: Vec::new(), out: Vec::new(), extra: Vec::new() }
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
            ms: f.int("ms"),
            dpi: f.f64("dpi"),
            laser: f.bool("laser"),
            engine: f.int("engine"),
            mode: f.str("mode"),
            under: strings(f.arr("under")),
            out: strings(f.arr("out")),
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
            ("ms", self.ms.into()),
            ("dpi", self.dpi.into()),
            ("laser", self.laser.into()),
            ("engine", self.engine.into()),
            ("mode", self.mode.as_str().into()),
        ]);
        if !self.under.is_empty() {
            known.push(("under", Json::Arr(self.under.iter().map(|s| s.as_str().into()).collect())));
        }
        if !self.out.is_empty() {
            known.push(("out", Json::Arr(self.out.iter().map(|s| s.as_str().into()).collect())));
        }
        object(known, &self.extra)
    }
    /// The colour mode page i was made with.
    pub fn mode_of(&self, i: usize) -> ColorMode {
        let own = self.pages.get(i).map_or("", |p| p.mode.as_str());
        color_of(if own.is_empty() { &self.mode } else { own }).unwrap_or(ColorMode::Clean)
    }
    /// Notes which pages are left out of exports, so that it holds for pages made anew as well.
    pub fn note(&mut self, rotate: i64) {
        self.out = self.pages.iter().filter(|p| p.hidden).map(|p| lying(&p.side, rotate).to_string()).collect();
    }
    /// Whether the page at this side is left out. One page over the whole photo is so if both are.
    pub fn leaves_out(&self, side: &str, rotate: i64) -> bool {
        let is = |s: &str| self.out.iter().any(|o| o == s);
        is("S") || if side == "S" { is("L") && is("R") } else { is(lying(side, rotate)) }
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
        Some(Removed { at: f.int("at").try_into().ok()?, after: f.str("after"), before: f.str("before"), shot: Shot::read(f.take("shot")?)? })
    }
    fn write(&self) -> Json {
        object(vec![("at", self.at.into()), ("after", self.after.as_str().into()), ("before", self.before.as_str().into()), ("shot", self.shot.write())], &Vec::new())
    }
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
        for s in k.shots.iter_mut().chain(k.removed.iter_mut().map(|r| &mut r.shot)).filter(|s| s.out.is_empty()) {
            s.note(s.over.as_ref().unwrap_or(&k.options).rotate); // earlier versions kept it with the pages only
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
        self.find(shot).or_else(|| self.shots.iter().position(|s| s.under.iter().any(|u| u == shot)))
    }
    /// Takes out the capture at place `i`, and remembers its neighbours.
    pub fn take_out(&mut self, i: usize) {
        let id = |k: Option<usize>| k.and_then(|k| self.shots.get(k)).map_or(String::new(), |s| s.id.clone());
        let (after, before) = (id(i.checked_sub(1)), id(Some(i + 1)));
        let shot = self.shots.remove(i);
        self.removed.push(Removed { at: i, after, before, shot });
    }
    /// Puts capture `k` of those taken out back to where it was, and returns the place.
    pub fn put_back(&mut self, k: usize) -> usize {
        // The whole order, with those taken out in it. The latest goes first: the neighbours noted
        // for it are in the book, and those noted for the ones before may be among those after.
        let mut all: Vec<(Option<usize>, &Shot)> = self.shots.iter().map(|s| (None, s)).collect();
        for (n, r) in self.removed.iter().enumerate().rev() {
            let find = |id: &str| all.iter().position(|a| a.1.id == id).or_else(|| all.iter().position(|a| a.1.under.iter().any(|u| u == id)));
            let i = find(&r.before).or_else(|| find(&r.after).map(|i| i + 1)).unwrap_or(r.at.min(all.len()));
            all.insert(i, (Some(n), &r.shot));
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
