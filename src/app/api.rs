//! The addresses the interface uses, and who may use them.

use super::book::{acceptable, read_options, write_options, Looks, Place};
use super::http::{self, Body, Handler, Request, Response};
use super::library::{is_id, Library, Marks, Wanted};
use super::reader::Setup;
use super::scanner::{Link, Opener, Scanner};
use super::settings::Settings;
use super::{msg, Changes, Fail};
use crate::core::Options;
use crate::jpeg;
use crate::json::{obj, Fields, Json};
use crate::lang;
use crate::sys::{lock, random_hex};
use std::fs::{self, File};
use std::io::Write;
use std::net::TcpListener;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Once};
use std::time::Duration;

const PAGE: &str = include_str!("../../ui/index.html");
const FILES: [(&str, &str, &str); 3] = [
    ("app.css", "text/css; charset=utf-8", include_str!("../../ui/app.css")),
    ("lang.js", "text/javascript; charset=utf-8", include_str!("../../ui/lang.js")),
    ("app.js", "text/javascript; charset=utf-8", include_str!("../../ui/app.js")),
];

const MAX_PHOTO: usize = 80 << 20;
const MAX_REQUEST: usize = 1 << 20;

/// What the app asks of the desktop around it.
#[derive(Clone, Copy)]
pub struct Desk {
    pub show: fn(&Path), // in the file manager
    pub open: fn(&Path),
    pub trash: fn(&Path) -> Result<(), String>,
    pub folder: Option<fn(&Path) -> Option<PathBuf>>, // asks for a folder, beginning at this one, if that is possible here
}

pub struct App {
    pub lib: Arc<Library>,
    pub scan: Arc<Scanner>,
    pub token: String,
    settings: Settings,
    changes: Arc<Changes>,
    host: String,
    desk: Desk,
    exported: Mutex<(usize, Option<PathBuf>)>, // how many exports are done, and the newest one
    quit: Once,
}

impl App {
    /// Opens the library and starts answering on l.
    pub fn start(root: PathBuf, open: Opener, desk: Desk, l: TcpListener, reading: Option<Setup>) -> Result<Arc<App>, String> {
        let changes = Arc::new(Changes::default());
        let lib = Library::open(&root, changes.clone(), reading)?;
        let settings = Settings::open(&root);
        let chosen = settings.get("lang");
        if !chosen.is_empty() {
            lang::choose([chosen]);
        }
        let scan = Scanner::new(lib.clone(), open, changes.clone());
        let s = scan.clone();
        lib.on_done(Arc::new(move |book, shot, blurred| s.processed(book, shot, blurred)));
        let host = l.local_addr().map_err(|e| e.to_string())?.to_string();
        // The token keeps other local pages and users out.
        let a = Arc::new(App { lib, scan, token: random_hex(16), settings, changes, host, desk, exported: Mutex::default(), quit: Once::new() });
        a.lib.empty_bin(a.desk.trash); // left from a sudden end
        let h = a.clone();
        std::thread::spawn(move || http::serve(l, h));
        Ok(a)
    }

    pub fn url(&self) -> String {
        format!("http://{}/?t={}", self.host, self.token)
    }

    fn door(&self) -> PathBuf {
        self.lib.root.join(".open.html")
    }

    /// A page that leads to the interface and that only this user can read. A browser's command
    /// line, with the token in it, would show to everybody on this computer.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub fn entrance(&self) -> std::io::Result<PathBuf> {
        use std::os::unix::fs::OpenOptionsExt;
        let p = self.door();
        let _ = std::fs::remove_file(&p);
        let mut f = File::options().write(true).create_new(true).mode(0o600).open(&p)?;
        write!(f, "<!doctype html><meta charset=\"utf-8\"><title>Flatspread</title><meta http-equiv=\"refresh\" content=\"0;url={}\">", self.url())?;
        Ok(p)
    }

    /// Stores what the scanner still sends and finishes the page in work.
    pub fn quit(&self) {
        self.quit.call_once(|| {
            self.scan.quit();
            self.lib.close();
            self.lib.empty_bin(self.desk.trash);
            let _ = std::fs::remove_file(self.door());
            if let Some(m) = self.at_stake() {
                eprintln!("flatspread: {m}");
            }
        });
    }

    /// What would be lost if the app ended now, because the disk does not take it.
    pub fn at_stake(&self) -> Option<String> {
        let n = self.scan.waiting();
        if self.lib.unsaved() {
            self.lib.catch_up();
        }
        if n > 0 {
            let m = lang::say([
                "Photos not saved yet, which are only in memory: {n}. If Flatspread quits now, they are lost.",
                "有 {n} 張照片還沒有存檔，只在記憶體裡。現在結束 Flatspread，這些照片就會遺失。",
                "有 {n} 张照片还没有保存，只在内存里。现在退出 Flatspread，这些照片就会丢失。",
            ]);
            return Some(m.replace("{n}", &n.to_string()));
        }
        let m = lang::say([
            "The latest changes could not be saved yet. If Flatspread quits now, they are lost.",
            "最近的變更還沒有存檔。現在結束 Flatspread，這些變更就會遺失。",
            "最近的更改还没有保存。现在退出 Flatspread，这些更改就会丢失。",
        ]);
        self.lib.unsaved().then(|| m.to_string())
    }

    /// Where exports go
    fn exports(&self) -> PathBuf {
        self.settings.exports().unwrap_or_else(|| self.lib.root.join("exports"))
    }

    fn same(&self, t: &str) -> bool {
        let (a, b) = (t.as_bytes(), self.token.as_bytes());
        a.len() == b.len() && a.iter().zip(b).fold(0, |d, (a, b)| std::hint::black_box(d | (a ^ b))) == 0
    }

    fn api(&self, r: &Request, path: &[&str]) -> Result<Json, Fail> {
        let ok = || obj([("ok", true.into())]);
        let fields = || Json::parse(&r.body).map(Fields::new).ok_or_else(|| Fail::bad("invalid request"));
        let whole = |f: Fields| f.done().map(|_| ()).ok_or_else(|| Fail::bad("invalid request"));
        match (r.method.as_str(), path) {
            ("GET", ["state"]) => Ok(self.state(r.query("book"), r.query("since").parse().ok())),
            ("POST", ["settings"]) => {
                fields()?.done().and_then(|v| self.settings.set(v)).ok_or_else(|| Fail::bad("invalid request"))??;
                lang::choose([self.settings.get("lang")].into_iter().filter(|l| !l.is_empty()).chain([lang::now().into()]));
                Ok(ok())
            }
            ("POST", ["books"]) => {
                let mut f = fields()?;
                let title = f.str("title");
                whole(f)?;
                Ok(self.lib.create(&title)?.write())
            }
            ("POST", ["books", b, "title"]) => {
                let mut f = fields()?;
                let title = f.str("title");
                whole(f)?;
                self.lib.rename(b, &title).map(|_| ok())
            }
            ("POST", ["books", b, "options"]) => {
                let mut f = fields()?;
                let (all, own) = (f.take("options"), f.arr("own"));
                whole(f)?;
                let read = |o: Json| read_options(o).map(|o| o.0).ok_or_else(wrong);
                let own = own.into_iter().map(|j| {
                    let mut f = Fields::new(j);
                    let (shot, o) = (f.str("shot"), f.take("options"));
                    whole(f)?;
                    Ok((shot, o.map(read).transpose()?))
                });
                let own = own.collect::<Result<_, Fail>>()?;
                let was = self.lib.dress(b, Looks { all: all.map(read).transpose()?, own })?;
                // It can be sent back as it is.
                let look = |o: Option<Options>| ("options", o.map_or(Json::Null, |o| write_options(&o, &Vec::new())));
                let own = was.own.into_iter().map(|(shot, o)| obj([("shot", shot.into()), look(o)])).collect();
                Ok(obj([("was", obj([look(was.all), ("own", Json::Arr(own))]))]))
            }
            ("POST", ["books", b, "import"]) => {
                let at = match (r.query("before"), r.query("replace")) {
                    ("", "") => Place::End,
                    ("", id) => Place::Of(id),
                    (id, _) => Place::Before(id),
                };
                let new = self.lib.add_named(r.query("name"), b, &r.body, at, false, Duration::ZERO)?;
                Ok(obj([("id", new.id.into()), ("was", new.was.unwrap_or_default().into())]))
            }
            ("POST", ["books", b, what @ ("remove" | "restore" | "order")]) => {
                let mut f = fields()?;
                let shots = names(f.arr("shots"))?;
                let undone = *what == "remove" && f.bool("undone");
                whole(f)?;
                match *what {
                    "remove" => return Ok(obj([("shots", list(self.lib.remove(b, &shots, undone)?))])),
                    "restore" => self.lib.restore(b, &shots)?,
                    _ => self.lib.arrange(b, &shots)?,
                }
                Ok(ok())
            }
            ("POST", ["books", b, "transfer"]) => {
                let mut f = fields()?;
                let (shots, to, title, order) = (names(f.arr("shots"))?, f.str("to"), f.str("title"), names(f.arr("order"))?);
                whole(f)?;
                let m = self.lib.transfer(b, &shots, &to, &title, &order)?;
                Ok(obj([("id", m.to.into()), ("shots", list(m.shots)), ("pages", m.pages.into()), ("order", list(m.order))]))
            }
            ("POST", ["books", b, "mark"]) => {
                let mut f = fields()?;
                let (pages, hidden, fine, was) = (f.arr("pages"), f.bool("hidden"), f.arr("fine"), f.arr("was"));
                whole(f)?;
                if !was.is_empty() {
                    let read = |j: Json| {
                        let mut f = Fields::new(j);
                        let m = Marks { shot: f.str("shot"), out: sides(f.arr("out"))?, fine: names(f.arr("fine"))? };
                        whole(f)?;
                        if m.fine.iter().all(|w| acceptable(w)) { Ok(m) } else { Err(wrong()) }
                    };
                    return self.lib.unmark(b, was.into_iter().map(read).collect::<Result<_, _>>()?).map(|_| ok());
                }
                // Named by where they lie in the photo, "capture/L", which holds whatever pages are
                // found in it by now.
                let of = |v: Vec<Json>, fits: fn(&str) -> bool| {
                    let two = |s: String| s.split_once('/').filter(|p| fits(p.1)).map(|(s, p)| (s.to_string(), p.to_string()));
                    names(v)?.into_iter().map(|s| two(s).ok_or_else(wrong)).collect::<Result<Vec<_>, _>>()
                };
                let was = self.lib.mark(b, &of(pages, is_side)?, hidden, &of(fine, acceptable)?)?;
                Ok(obj([("was", Json::Arr(was.into_iter().map(|m| obj([("shot", m.shot.into()), ("out", list(m.out)), ("fine", list(m.fine))])).collect()))]))
            }
            ("POST", ["books", b, "folder"]) => {
                self.lib.snapshot(b)?;
                (self.desk.show)(&self.lib.dir(b));
                Ok(ok())
            }
            ("POST", ["books", b, "trash"]) => {
                let mut f = fields()?;
                let empty = f.bool("empty"); // unless there is a photo in it by now, or on its way
                whole(f)?;
                if empty && self.scan.awaits(b) {
                    return Err(Fail::bad(msg::NOT_EMPTY));
                }
                self.lib.discard(b, empty)?;
                self.scan.forget(b);
                Ok(ok())
            }
            ("POST", ["books", b, "untrash"]) => self.lib.unbin(b).map(|_| ok()),
            ("POST", ["books", b, "rescue"]) => self.lib.rescue(b).map(|_| ok()),
            ("POST", ["books", b, "export"]) => {
                let mut f = fields()?;
                let want = Wanted { pages: f.has("pages").then(|| places(f.arr("pages"))).transpose()?, small: f.bool("small"), pictures: f.bool("pictures"), name: f.str("name"), dir: self.settings.exports() };
                whole(f)?;
                let e = self.lib.export(b, &want)?;
                {
                    let mut done = lock(&self.exported);
                    *done = (done.0 + 1, Some(e.path.clone()));
                }
                Ok(obj([("path", e.path.to_string_lossy().into_owned().into()), ("bytes", (e.bytes as i64).into()), ("pages", e.pages.into()), ("failed", e.failed.into()), ("read", e.read.into())]))
            }
            ("POST", ["exporting", "stop"]) => {
                self.lib.stop_export();
                Ok(ok())
            }
            ("POST", ["exported", "folder"]) => {
                let dir = self.exports();
                if self.settings.exports().is_none() {
                    fs::create_dir_all(&dir)?;
                } else if !dir.is_dir() {
                    return Err(Fail::bad(msg::NO_FOLDER));
                }
                // The newest file in it, if the folder is ours, and else the one exported last
                let new = || fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).max_by_key(|p| p.metadata().and_then(|m| m.modified()).ok());
                let last = lock(&self.exported).1.clone().filter(|p| p.parent() == Some(&dir) && p.exists());
                (self.desk.show)(&last.or_else(|| if self.settings.exports().is_none() { new() } else { None }).unwrap_or(dir));
                Ok(ok())
            }
            ("POST", ["exports", "choose"]) => {
                let ask = self.desk.folder.ok_or_else(Fail::not_found)?;
                if let Some(dir) = ask(&self.exports()).filter(|d| d.is_absolute() && d.is_dir()) {
                    self.settings.set_exports(&dir)?;
                    self.changes.bump();
                }
                Ok(ok())
            }
            ("POST", ["exported", what]) => {
                let path = lock(&self.exported).1.clone().filter(|p| p.exists()).ok_or_else(Fail::not_found)?;
                match *what {
                    "show" => (self.desk.show)(&path),
                    "open" => (self.desk.open)(&path),
                    _ => return Err(Fail::not_found()),
                }
                Ok(ok())
            }
            ("POST", ["scanner", what]) => {
                let mut f = fields()?;
                let (book, replace, before, auto, light) = (f.str("book"), f.str("replace"), f.str("before"), f.bool("auto"), f.int("light"));
                whole(f)?;
                match *what {
                    "connect" => self.scan.connect(),
                    "disconnect" => self.scan.disconnect(),
                    "target" => self.scan.target(&book, auto, &replace, &before), // for buttons and automatic captures
                    "light" => self.scan.light(light),
                    "shoot" => {
                        if lock(&self.scan.state).link != Link::On {
                            return Err(Fail::bad(msg::NOT_CONNECTED));
                        }
                        let book = if book.is_empty() { self.scan.some_book()? } else { self.lib.snapshot(&book)?.id };
                        self.scan.shoot(&book, &replace).map_err(Fail::bad)?;
                    }
                    _ => return Err(Fail::not_found()),
                }
                Ok(ok())
            }
            _ => Err(Fail::not_found()),
        }
    }

    /// `since`: the number of the last photo that the window has heard of
    fn state(&self, book: &str, since: Option<u64>) -> Json {
        // Before the book, so that whatever photo is named here is in there.
        let (scanner, taken) = {
            let s = lock(&self.scan.state);
            let link = match s.link {
                Link::Off => "off",
                Link::Connecting => "connecting",
                Link::On => "on",
            };
            let scanner = obj([("status", link.into()), ("info", s.info.as_str().into()), ("error", s.error.as_str().into()), ("auto", s.auto.into()), ("light", s.light.into()), ("book", s.book.as_str().into()), ("retake", s.retake.as_str().into()), ("before", s.before.as_str().into()), ("taking", s.taking().into()), ("unsaved", s.unsaved.len().into()), ("dropped", s.dropped.into()), ("taken", (s.count as i64).into())]);
            let new = s.taken.iter().filter(|t| since.is_some_and(|n| t.n > n));
            let taken: Vec<Json> = new.map(|t| obj([("n", (t.n as i64).into()), ("book", t.book.as_str().into()), ("shot", t.shot.as_str().into()), ("was", t.was.as_str().into()), ("before", t.before.as_str().into()), ("auto", t.auto.into()), ("lost", t.lost.into())])).collect();
            (scanner, taken)
        };
        let books = self.lib.list().into_iter().map(|b| {
            let cover = b.cover.map_or(String::new(), |c| format!("{}/{}/{}/{}", c.book, c.shot, c.rev, c.page));
            obj([("id", b.id.into()), ("title", b.title.into()), ("created", b.created.into()), ("pages", b.pages.into()), ("cover", cover.into())])
        });
        let binned = self.lib.binned().into_iter().map(|(id, title)| obj([("id", id.into()), ("title", title.into())]));
        let broken = self.lib.broken().into_iter().map(Json::from);
        let mut v = vec![("books".to_string(), Json::Arr(books.collect())), ("scanner".into(), scanner), ("taken".into(), Json::Arr(taken)), ("binned".into(), Json::Arr(binned.collect())), ("broken".into(), Json::Arr(broken.collect()))];
        if let Ok(b) = self.lib.snapshot(book) {
            let n = self.lib.numbers(&b);
            let gaps = n.gaps.into_iter().map(|(page, g)| obj([("page", page.into()), ("from", g.from.into()), ("to", g.to.into()), ("steps", list(g.steps))]));
            v.push(("gaps".into(), Json::Arr(gaps.collect())));
            v.push(("printed".into(), Json::Obj(n.printed.into_iter().map(|(page, n)| (page, n.into())).collect())));
            v.push(("reading".into(), n.reading.into()));
            v.push(("order".into(), list(b.order())));
            v.push(("book".into(), b.write()));
        }
        // A window that was opened anew while an export ran hears by the count that it is done.
        if let (n, Some(path)) = &*lock(&self.exported) {
            v.push(("exported".into(), obj([("n", (*n).into()), ("name", path.file_name().unwrap_or_default().to_string_lossy().into_owned().into())])));
        }
        v.push(("exports".into(), obj([("dir", self.exports().to_string_lossy().into_owned().into()), ("choose", self.desk.folder.is_some().into())])));
        if let Some(why) = self.lib.trouble() {
            v.push(("trouble".into(), why.into()));
        }
        if let Some(p) = self.lib.exporting() {
            v.push(("exporting".into(), obj([("book", p.book.into()), ("of", p.of.into()), ("read", p.read.into()), ("written", p.written.into())])));
        }
        Json::Obj(v)
    }

    /// Tells the page whenever something changed.
    fn events(&self) -> Response {
        let c = self.changes.clone();
        let mut seen = c.after(u64::MAX, Duration::ZERO);
        let send = move |out: &mut std::net::TcpStream| {
            out.write_all(b"data: hello\n\n")?;
            loop {
                let n = c.after(seen, Duration::from_secs(15));
                out.write_all(if n == seen { b": keep\n\n" } else { b"data: change\n\n" })?;
                seen = n;
                std::thread::sleep(Duration::from_millis(10)); // merge bursts
            }
        };
        Response { code: 200, headers: vec![("Content-Type", "text/event-stream".into()), ("Cache-Control", "no-store".into())], body: Body::Stream(Box::new(send)) }
    }

    fn route(&self, r: &Request) -> Response {
        let path: Vec<&str> = r.path.iter().map(|s| s.as_str()).collect();
        let missing = || Response::text(404, "404 page not found");
        if r.method != "GET" && !(r.method == "POST" && path[0] == "api") {
            return Response::text(405, "Method Not Allowed");
        }
        match path[..] {
            ["api", "events"] => self.events(),
            ["api", ref rest @ ..] => {
                let (code, j) = match self.api(r, rest) {
                    Ok(j) => (200, j),
                    Err(e) => (e.code, obj([("error", e.msg.into())])),
                };
                Response::new(code, "application/json", j.write(false)).with("Cache-Control", "no-store")
            }
            ["preview"] => match self.scan.frame(r.query("seq").parse().unwrap_or(0), Duration::from_secs(3)) {
                Some((b, n)) => Response { code: 200, headers: vec![("Content-Type", "image/jpeg".into()), ("X-Seq", n.to_string()), ("Cache-Control", "no-store".into())], body: Body::Shared(b) },
                None => Response { code: 204, headers: Vec::new(), body: Body::Bytes(Vec::new()) },
            },
            ["page", b, s, rev, n, "map"] if is_id(b) && is_id(s) => {
                let (Ok(rev), Ok(n)) = (rev.parse::<i64>(), n.parse::<usize>()) else { return missing() };
                self.lib.map(b, s, rev, n).map(|m| Response::new(200, "application/json", m)).unwrap_or_else(missing)
            }
            ["page", b, s, rev, n, size] if is_id(b) && is_id(s) => {
                let (Ok(rev), Ok(n)) = (rev.parse::<i64>(), n.parse::<usize>()) else { return missing() };
                let file = self.lib.page_path(b, s, rev, n, if size == "full" { ".jpg" } else { ".thumb.jpg" });
                // A page file never changes: a new revision gets a new name.
                if size == "tile" { smaller(&file, 2) } else { image(&file) }.map(|r| r.with("Cache-Control", "private, max-age=31536000, immutable")).unwrap_or_else(missing)
            }
            // What a browser makes of half a file is up to it, and some show nothing at all.
            ["raw", b, s] if is_id(b) && is_id(s) => {
                let file = self.lib.raw_path(b, s);
                if self.lib.torn(b, s) { smaller(&file, 1) } else { image(&file) }.unwrap_or_else(missing)
            }
            ["removed", b, s, "full"] if is_id(b) && is_id(s) => smaller(&self.lib.dir(b).join("removed").join(format!("{s}.jpg")), 2).unwrap_or_else(missing),
            ["removed", b, s] if is_id(b) && is_id(s) => smaller(&self.lib.dir(b).join("removed").join(format!("{s}.jpg")), 8).unwrap_or_else(missing),
            [""] => {
                let head = format!("<html lang=\"{}\"{}>", lang::now(), self.settings.attributes());
                Response::new(200, "text/html; charset=utf-8", PAGE.replacen("<html lang=\"en\">", &head, 1)).with("Cache-Control", "no-cache")
            }
            ["favicon.ico"] => Response { code: 204, headers: Vec::new(), body: Body::Bytes(Vec::new()) },
            [name] => FILES.iter().find(|f| f.0 == name).map(|f| Response::new(200, f.1, f.2).with("Cache-Control", "no-cache")).unwrap_or_else(missing),
            _ => missing(),
        }
    }
}

fn names(v: Vec<Json>) -> Result<Vec<String>, Fail> {
    v.into_iter().map(|j| if let Json::Str(s) = j { Some(s) } else { None }).collect::<Option<_>>().ok_or_else(|| Fail::bad("invalid request"))
}

fn wrong() -> Fail {
    Fail::bad("invalid request")
}
fn list(v: Vec<String>) -> Json {
    Json::Arr(v.into_iter().map(Json::from).collect())
}
fn is_side(s: &str) -> bool {
    matches!(s, "L" | "R" | "S")
}
fn sides(v: Vec<Json>) -> Result<Vec<String>, Fail> {
    names(v).and_then(|v| if v.iter().all(|s| is_side(s)) { Ok(v) } else { Err(wrong()) })
}

/// Pages, written as "capture/number".
fn places(v: Vec<Json>) -> Result<Vec<(String, usize)>, Fail> {
    let place = |s: String| s.split_once('/').and_then(|(s, i)| Some((s.to_string(), i.parse().ok()?)));
    names(v)?.into_iter().map(|s| place(s).ok_or_else(|| Fail::bad("invalid request"))).collect()
}

fn image(p: &Path) -> Option<Response> {
    let f = File::open(p).ok()?;
    Some(Response { code: 200, headers: vec![("Content-Type", "image/jpeg".into())], body: Body::File(f) })
}

/// A picture at 1/k of its size, for the many on screen at once: unpacked, one of half the size
/// takes a quarter of the memory.
fn smaller(p: &Path, k: usize) -> Option<Response> {
    let (pix, w, h) = jpeg::decode(&fs::read(p).ok()?, k).ok()?;
    Some(Response { code: 200, headers: vec![("Content-Type", "image/jpeg".into())], body: Body::Bytes(jpeg::encode(&pix, w, h, 3, 85).ok()?) })
}

impl Handler for App {
    /// Blocks DNS rebinding, cross-site requests and callers without the token.
    fn admit(&self, r: &Request) -> Result<usize, Response> {
        let foreign = r.header("origin").is_some_and(|o| o.strip_prefix("http://") != Some(&self.host));
        if r.header("host") != Some(&self.host) || foreign {
            return Err(Response::text(403, "forbidden"));
        }
        if r.path == [""] && self.same(r.query("t")) {
            let cookie = format!("flatspread={}; Path=/; HttpOnly; SameSite=Strict", self.token);
            // This page goes on by itself: a browser that came from a file would not show the
            // cookie after a mere redirect.
            let go = "<!doctype html><title>Flatspread</title><meta http-equiv=\"refresh\" content=\"0;url=/\">";
            return Err(Response::new(200, "text/html; charset=utf-8", go).with("Set-Cookie", cookie).with("Cache-Control", "no-store"));
        }
        if !r.cookie("flatspread").is_some_and(|c| self.same(c)) {
            return Err(Response::text(403, "Open Flatspread from the app."));
        }
        Ok(if r.path.last().is_some_and(|p| p == "import") { MAX_PHOTO } else { MAX_REQUEST })
    }

    fn too_large(&self, _: &Request) -> Response {
        Response::new(400, "application/json", obj([("error", msg::TOO_LARGE.into())]).write(false))
    }

    fn handle(&self, r: Request) -> Response {
        catch_unwind(AssertUnwindSafe(|| self.route(&r))).unwrap_or_else(|_| Response::new(500, "application/json", r#"{"error":"internal error"}"#))
    }
}
