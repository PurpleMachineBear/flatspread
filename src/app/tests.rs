//! Drives the whole app through its HTTP interface.

use super::aim::{Aim, Pending};
use super::api::{App, Desk};
use super::book::{Book, Place, Shot, Status, ENGINE};
use super::library::{Library, Wanted};
use super::reader;
use super::scanner::{Opener, Scanner};
use super::steps::Word;
use super::turn::TurnDetector;
use super::{msg, Changes};
use crate::device::{Event, Queue, Source};
use crate::json::{obj, Json};
use crate::sys::fault::{self, Kind};
use crate::{jpeg, sim, sys};
use std::fs;
use std::io::{Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn sheet(x0: usize) -> Vec<u8> {
    let (w, h) = (1600, 1200);
    let mut p = Vec::with_capacity(w * h * 3);
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        let page = x > 300 && x < 1300 && y > 60 && y < 1140;
        let ink = page && y % 40 < 9 && x > 400 + x0 && x < 1200 && (x / 13) % 3 != 0;
        p.extend([if ink { 40 } else if page { 225 } else { 16 }; 3]);
    }
    jpeg::encode(&p, w, h, 3, 88).unwrap()
}

struct Dir(PathBuf);
impl Dir {
    fn new() -> Dir {
        let d = std::env::temp_dir().join(format!("flatspread-test-{}", sys::random_hex(8)));
        fs::create_dir(&d).unwrap();
        Dir(d)
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct Client {
    app: Arc<App>,
    host: String,
    dir: Dir,
}
impl Drop for Client {
    fn drop(&mut self) {
        self.app.quit();
    }
}

fn start(open: Opener) -> Client {
    start_in(Dir::new(), open)
}
fn start_in(dir: Dir, open: Opener) -> Client {
    start_reading(dir, open, None)
}
fn start_reading(dir: Dir, open: Opener, reading: Option<reader::Setup>) -> Client {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let host = l.local_addr().unwrap().to_string();
    let app = App::start(dir.0.clone(), open, Desk { show: |_| {}, open: |_| {}, trash, folder: Some(elsewhere) }, l, reading).unwrap_or_else(|e| panic!("{e}"));
    Client { app, host, dir }
}
/// Somebody who wants another folder at first, and later changes their mind.
fn elsewhere(from: &std::path::Path) -> Option<PathBuf> {
    let to = from.with_file_name("mine");
    (from.is_dir() && from.ends_with("exports") && fs::create_dir_all(&to).is_ok()).then_some(to)
}
/// Like the real trash, takes the folder away and keeps it.
fn trash(p: &std::path::Path) -> Result<(), String> {
    fs::rename(p, p.with_extension("trash")).map_err(|e| e.to_string())
}
fn none() -> Opener {
    Arc::new(|| Err("no scanner".into()))
}

struct Answer {
    code: u16,
    head: String,
    body: Vec<u8>,
}
impl Answer {
    fn json(&self) -> Json {
        Json::parse(&self.body).unwrap()
    }
    fn str(&self, k: &str) -> String {
        match self.json().get(k) {
            Some(Json::Str(s)) => s.clone(),
            v => panic!("{k} is {v:?}"),
        }
    }
}

/// Sends raw bytes and reads every answer until the server hangs up.
fn raw(host: &str, b: &[u8]) -> Vec<u8> {
    let mut c = TcpStream::connect(host).unwrap();
    c.set_read_timeout(Some(Duration::from_secs(20))).unwrap();
    let _ = c.write_all(b);
    let _ = c.shutdown(Shutdown::Write);
    let mut o = Vec::new();
    let _ = c.read_to_end(&mut o);
    o
}
fn split(b: &[u8]) -> Answer {
    let n = b.windows(4).position(|w| w == b"\r\n\r\n").expect("no answer");
    let head = String::from_utf8(b[..n].to_vec()).unwrap();
    Answer { code: head[9..12].parse().unwrap(), head, body: b[n + 4..].to_vec() }
}

impl Client {
    fn send(&self, method: &str, path: &str, headers: &str, body: &[u8]) -> Answer {
        let h = format!("{method} {path} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\nContent-Length: {}\r\n{headers}\r\n", self.host, body.len());
        split(&raw(&self.host, &[h.as_bytes(), body].concat()))
    }
    fn crumb(&self, token: &str) -> String {
        format!("flatspread{}={token}", self.host.rsplit(':').next().unwrap())
    }
    fn cookie(&self) -> String {
        format!("Cookie: a=b; {}\r\n", self.crumb(&self.app.token))
    }
    fn get(&self, path: &str) -> Answer {
        self.send("GET", path, &self.cookie(), b"")
    }
    fn post(&self, path: &str, body: &[u8]) -> Answer {
        self.send("POST", &format!("/api/{path}"), &self.cookie(), body)
    }
    fn book(&self, title: &str) -> String {
        self.post("books", obj([("title", title.into())]).write(false).as_bytes()).str("id")
    }
    fn import(&self, book: &str, b: &[u8]) -> String {
        self.post(&format!("books/{book}/import"), b).str("id")
    }
    fn wait(&self, book: &str, ok: impl Fn(&Book) -> bool) -> Book {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end {
            let b = self.app.lib.snapshot(book).unwrap_or_else(|e| panic!("{}", e.msg));
            if ok(&b) {
                return b;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out");
    }
}

/// A photo that was asked for, in the place of another if one is named
fn photo_for(book: &str, replace: &str) -> Pending {
    Aim { book: book.into(), ..Aim::default() }.ask(replace, false)
}

fn done(n: usize) -> impl Fn(&Book) -> bool {
    move |b| b.there().count() == n && b.there().all(|s| s.status == Status::Done)
}
/// The photos of the book, without those that were taken out
fn there(b: &Book) -> Vec<String> {
    b.there().map(|s| s.id.clone()).collect()
}

#[test]
fn book_lifecycle() {
    let c = start(none());
    let id = c.book("測試/書 ../x");
    for i in 0..3 {
        c.import(&id, &sheet(i * 30));
    }
    assert_eq!(c.post(&format!("books/{id}/import"), b"junk").code, 400);
    let first = c.wait(&id, done(3)).shots[0].id.clone();
    let mut order: Vec<String> = c.wait(&id, done(3)).shots.iter().map(|s| format!("\"{}\"", s.id)).collect();
    order.rotate_left(1);
    assert_eq!(c.post(&format!("books/{id}/order"), format!("{{\"shots\":[{}]}}", order.join(",")).as_bytes()).code, 200);
    assert_eq!(c.post(&format!("books/{id}/mark"), format!("{{\"pages\":[\"{first}/S\"],\"hidden\":true}}").as_bytes()).code, 200);
    assert_eq!(c.post(&format!("books/{id}/options"), b"{\"options\":{\"color\":\"bw\",\"flatten\":true,\"quality\":86}}").code, 200);
    let b = c.wait(&id, |b| done(3)(b) && b.shots.iter().all(|s| s.mode == "bw"));
    assert!(b.shots[2].id == first && b.shots[2].pages[0].hidden, "order or hidden flag lost");

    let e = c.post(&format!("books/{id}/export"), b"{}");
    assert_eq!(e.json().get("pages"), Some(&Json::Num("2".into())));
    let path = PathBuf::from(e.str("path"));
    assert_eq!(path.parent(), Some(c.dir.0.join("exports").as_path()), "export escaped");
    let pdf = fs::read(&path).unwrap();
    assert!(pdf.starts_with(b"%PDF-") && pdf.windows(11).filter(|w| w == b"/Type/Page/").count() == 2);
    assert_ne!(c.post(&format!("books/{id}/export"), b"{}").str("path"), e.str("path"), "overwritten");

    assert_eq!(c.post(&format!("books/{id}/remove"), format!("{{\"shots\":[\"{first}\"]}}").as_bytes()).code, 200);
    assert!(c.dir.0.join(&id).join("raw").join(format!("{first}.jpg")).exists(), "original not kept");
    let locked = Library::open(&c.dir.0, Arc::default(), None).err();
    assert_eq!(locked.as_deref(), Some(msg::IN_USE));
    c.app.quit();
    let copy = Dir::new();
    assert!(std::process::Command::new("cp").arg("-R").arg(c.dir.0.join(&id)).arg(&copy.0).status().unwrap().success());
    let l = Library::open(&copy.0, Arc::default(), None).unwrap();
    assert_eq!(l.list().iter().map(|b| b.pages).collect::<Vec<_>>(), [2]);
    assert!(!c.dir.0.join(&id).join(".working").exists());
    l.close();
}

/// The number printed on a page is the same in other colours: what is to be checked does not get
/// fewer for a while and more again, whenever one looks.
#[test]
fn numbers_stay_while_pages_are_made_again() {
    let c = start(none());
    let id = c.book("n");
    (0..4).for_each(|i| drop(c.import(&id, &sheet(i * 30))));
    let b = c.wait(&id, done(4));
    for (s, n) in b.shots.iter().zip([10, 11, 14, 15]) {
        let p = &s.pages[0];
        let t = format!("{{\"lines\":[{{\"text\":\"{n}\",\"at\":[{},{},1,0,30],\"cut\":[0,20,40]}}]}}", p.w / 2, p.h * 97 / 100);
        fs::write(c.dir.0.join(&id).join("pages").join(format!("{}_r{}_0{}", s.id, s.made, reader::EXT)), t).unwrap();
    }
    let look = || { let s = c.get(&format!("/api/state?book={id}")).json(); ["printed", "gaps"].map(|k| s.get(k).unwrap().write(false)) };
    let was = look();
    assert!(was[0].contains(":14") && was[1].contains("\"from\":11,\"to\":14"), "{was:?}");
    for color in ["bw", "gray"] {
        c.post(&format!("books/{id}/options"), format!("{{\"options\":{{\"color\":\"{color}\"}}}}").as_bytes());
        while !c.wait(&id, |_| true).shots.iter().all(|s| s.status == Status::Done && s.mode == color) {
            assert_eq!(look(), was);
            std::thread::sleep(Duration::from_millis(2)); // every look takes one of the ports there are
        }
        assert_eq!(look(), was);
    }
    // A page beside the gap is turned, for a table that lies on its side: its number then stands at
    // the side, where nothing or something else may be read.
    let s = &b.shots[3];
    let own = |o: &str| c.post(&format!("books/{id}/options"), format!("{{\"own\":[{{\"shot\":\"{}\"{o}}}]}}", s.id).as_bytes()).code;
    for (turn, text) in [(90, "15"), (270, "S1"), (90, "77")] {
        assert_eq!(own(&format!(",\"options\":{{\"flatten\":true,\"turn\":{turn},\"quality\":86}}")), 200);
        let now = c.wait(&id, done(4));
        let (now, p) = (&now.shots[3], &now.shots[3].pages[0]);
        assert_eq!(look(), was);
        let t = format!("{{\"lines\":[{{\"text\":\"{text}\",\"at\":[{},{},0,1,30],\"cut\":[0,20,40]}}]}}", p.w * 3 / 100, p.h / 2);
        fs::write(c.dir.0.join(&id).join("pages").join(format!("{}_r{}_0{}", now.id, now.made, reader::EXT)), t).unwrap();
        assert_eq!(look(), was, "{turn} {text}");
    }
    // Found fine at the page behind it, it stays so when that one is left out: it is not told of the
    // next one instead. Fingers on the page have nothing to do with it.
    let mark = |what: &str| assert_eq!(c.post(&format!("books/{id}/mark"), what.as_bytes()).code, 200);
    let at = &b.shots[2].id;
    mark(&format!("{{\"fine\":[\"{at}/S covered\"]}}"));
    assert_eq!(look(), was);
    mark(&format!("{{\"fine\":[\"{at}/11>14\"]}}"));
    assert_eq!(look(), [was[0].clone(), "[]".into()]);
    mark(&format!("{{\"pages\":[\"{at}/S\"],\"hidden\":true}}"));
    assert_eq!(look()[1], "[]");
}

/// Half a photo is shown as what there is of it, in a file that every browser can show.
#[test]
fn a_torn_photo_is_shown_whole() {
    let c = start(none());
    let id = c.book("t");
    let whole = sheet(0);
    let (a, b) = (c.import(&id, &whole), c.import(&id, &whole[..whole.len() * 2 / 3]));
    let made = c.wait(&id, done(2));
    assert_eq!(made.shots.iter().map(|s| s.pages.iter().any(|p| p.torn)).collect::<Vec<_>>(), [false, true]);
    assert!(c.get(&format!("/raw/{id}/{a}")).body == whole, "a whole photo is not touched");
    let shown = jpeg::decode_photo(&c.get(&format!("/raw/{id}/{b}")).body).unwrap();
    assert!(shown.3 && (shown.1, shown.2) == (1600, 1200));
}

#[test]
fn outsiders_are_refused() {
    let c = start(none());
    let own = c.cookie();
    let state = |h: &str| c.send("GET", "/api/state", h, b"").code;
    assert_eq!(state(""), 403);
    assert_eq!(state(&format!("Cookie: {}\r\n", c.crumb(""))), 403);
    let wrong: String = c.app.token.chars().map(|c| if c == '0' { '1' } else { '0' }).collect();
    assert_eq!(state(&format!("Cookie: {}\r\n", c.crumb(&wrong))), 403); // of the right length
    assert_eq!(state(&format!("{own}Origin: http://evil.example\r\n")), 403);
    assert_eq!(state(&own), 200);
    assert_eq!(state(&format!("{own}Origin: http://{}\r\n", c.host)), 200);
    let evil = format!("GET /api/state HTTP/1.1\r\nHost: evil.example\r\n{own}\r\n");
    assert_eq!(split(&raw(&c.host, evil.as_bytes())).code, 403);
    for p in ["/raw/..%2f..%2fetc/passwd", "/raw/../../etc/passwd", "/page/..%2f../x/0/0/full", "/nothing", "/api/nothing"] {
        assert_eq!(c.get(p).code, 404, "{p}");
    }
    assert_eq!(c.send("GET", &format!("/?t={}x", c.app.token), "", b"").code, 403);
    let hello = c.send("GET", &format!("/?t={}", c.app.token), "", b"");
    assert!(hello.code == 200 && hello.head.contains("HttpOnly; SameSite=Strict") && String::from_utf8(hello.body).unwrap().contains("url=/"));
    assert_eq!(c.send("POST", "/", &own, b"").code, 405);
    let page = c.get("/");
    assert!(page.code == 200 && page.head.contains("Content-Security-Policy") && page.head.contains("text/html; charset=utf-8"));
}

/// A browser gives both the cookies of both, and what the second one sets replaces nothing.
#[test]
fn two_at_once_do_not_shut_each_other_out() {
    let (a, b) = (start(none()), start(none()));
    let set = |c: &Client| {
        let head = c.send("GET", &format!("/?t={}", c.app.token), "", b"").head;
        head.lines().find_map(|l| l.strip_prefix("Set-Cookie: ")).unwrap().split(';').next().unwrap().to_string()
    };
    let (x, y) = (set(&a), set(&b));
    assert_ne!(x.split('=').next(), y.split('=').next());
    for c in [&a, &b] {
        assert_eq!(c.send("GET", "/api/state", &format!("Cookie: {x}; {y}\r\n"), b"").code, 200);
    }
}

#[test]
fn malformed_requests_are_refused() {
    let c = start(none());
    let (h, k) = (format!("Host: {}\r\n", c.host), c.cookie());
    for r in [
        "nonsense\r\n\r\n".to_string(),
        format!("GET / HTTP/1.1\r\n{k}\r\n"),
        format!("GET / HTTP/1.1\r\n{h}{h}{k}\r\n"),
        format!("GET / HTTP/2\r\n{h}{k}\r\n"),
        format!("GET /%zz HTTP/1.1\r\n{h}{k}\r\n"),
        format!("GET /%ff HTTP/1.1\r\n{h}{k}\r\n"),
        format!("GET /%+f HTTP/1.1\r\n{h}{k}\r\n"),
        format!("GET / HTTP/1.1\r\n{h}{k}Bad Header: x\r\n\r\n"),
        format!("POST /api/books HTTP/1.1\r\n{h}{k}Transfer-Encoding: chunked\r\n\r\n0\r\n\r\n"),
        format!("POST /api/books HTTP/1.1\r\n{h}{k}Content-Length: -1\r\n\r\n"),
        format!("POST /api/books HTTP/1.1\r\n{h}{k}Content-Length: 2\r\nContent-Length: 3\r\n\r\n{{}}"),
        format!("GET / HTTP/1.1\r\n{h}{k}X: {}\r\n\r\n", "x".repeat(20_000)),
    ] {
        assert_eq!(split(&raw(&c.host, r.as_bytes())).code, 400, "{}", &r[..r.len().min(200)]);
    }
    assert!(raw(&c.host, b"GET / HT").is_empty());
    for j in ["", "[", "{\"title\":3}", "7"] {
        assert_eq!(c.post("books", j.as_bytes()).code, 400, "{j}");
    }
    // Two requests on one connection.
    let two = format!("POST /api/books HTTP/1.1\r\n{h}{k}Content-Length: 2\r\n\r\n{{}}GET /api/state HTTP/1.1\r\n{h}{k}\r\n");
    let both = String::from_utf8(raw(&c.host, two.as_bytes())).unwrap();
    assert_eq!(both.matches("HTTP/1.1 200 OK").count(), 2);
    // Those that ended make room for others.
    (0..100).for_each(|_| assert_eq!(c.get("/api/nothing").code, 404));
}

#[test]
fn oversized_import_is_refused() {
    let c = start(none());
    let id = c.book("big");
    let mut b = sheet(0);
    b.resize(b.len() + (80 << 20), 0);
    let a = c.post(&format!("books/{id}/import"), &b);
    assert_eq!((a.code, a.str("error").as_str()), (400, msg::TOO_LARGE));
    // A cut-off upload must not be stored either.
    let head = format!("POST /api/books/{id}/import HTTP/1.1\r\nHost: {}\r\n{}Content-Length: 999999\r\n\r\n", c.host, c.cookie());
    raw(&c.host, &[head.as_bytes(), &sheet(0)].concat());
    assert!(c.app.lib.snapshot(&id).is_ok_and(|b| b.shots.is_empty()));
}

#[test]
fn scan_and_reshoot() {
    let d = Dir::new();
    for i in 0..2 {
        fs::write(d.0.join(format!("{i}.jpg")), sheet(i * 120)).unwrap();
    }
    let c = start(Arc::new(move || sim::open(&d.0)));
    let id = c.book("x");
    let shoot = |r: &str| c.post("scanner/shoot", obj([("book", id.as_str().into()), ("replace", r.into())]).write(false).as_bytes());
    assert_eq!(shoot("").str("error"), msg::NOT_CONNECTED);
    assert_eq!(c.post("scanner/connect", b"{}").code, 200);
    let (f, n) = c.app.scan.frame(0, Duration::from_secs(10)).expect("no preview");
    assert!(n > 0 && jpeg::size(&f).is_ok());
    assert_eq!(c.get("/preview?seq=0").code, 200);
    assert_eq!(shoot("").code, 200);
    let old = c.wait(&id, done(1)).shots[0].id.clone();
    assert_eq!(shoot(&old).code, 200);
    let b = c.wait(&id, |b| done(1)(b) && b.shots[0].id != old);
    let (new, made) = (b.shots[0].id.clone(), b.shots[0].made);
    let t = c.get(&format!("/page/{id}/{new}/{made}/0/thumb"));
    assert!(t.code == 200 && t.head.contains("image/jpeg") && t.head.contains("immutable") && jpeg::size(&t.body).is_ok());
    let half = c.get(&format!("/page/{id}/{new}/{made}/0/tile"));
    let ((w, h), (tw, th)) = (jpeg::size(&half.body).unwrap(), jpeg::size(&t.body).unwrap());
    assert!(half.head.contains("immutable") && (w, h) == (tw.div_ceil(2), th.div_ceil(2)));
    assert_eq!(c.get(&format!("/page/{id}/{new}/{made}/9/thumb")).code, 404);
    assert_eq!(c.get(&format!("/page/{id}/{new}/9/0/tile")).code, 404);
    assert_eq!(c.get(&format!("/raw/{id}/{new}")).body, fs::read(c.app.lib.photo_path(&id, &new, ".jpg")).unwrap());
    c.post("scanner/disconnect", b"{}");
}

#[derive(Default)]
struct Fake {
    q: Queue,
    late: Mutex<Option<Vec<u8>>>, // a photo still on its way when asked to close
    takes: Mutex<Option<(Vec<u8>, Vec<u8>)>>, // instead of the sheet
    lit: Mutex<Vec<i64>>,
}
impl Source for Fake {
    fn events(&self) -> &Queue {
        &self.q
    }
    fn shoot(&self) -> Result<(), String> {
        let (photo, laser) = self.takes.lock().unwrap().clone().unwrap_or_else(|| (sheet(0), sheet(0)));
        self.q.push(Event::Photo(photo));
        std::thread::sleep(Duration::from_millis(200));
        self.q.push(Event::Laser(laser));
        Ok(())
    }
    fn light(&self, step: i64) -> Result<(), String> {
        self.lit.lock().unwrap().push(step);
        Ok(())
    }
    fn close(&self) {
        if let Some(b) = self.late.lock().unwrap().take() {
            self.q.push(Event::Photo(b));
        }
        self.q.close();
    }
}
fn faked() -> (Arc<Fake>, Client) {
    let f = Arc::new(Fake::default());
    let s: Arc<dyn Source> = f.clone();
    let c = start(Arc::new(move || Ok(s.clone())));
    c.post("scanner/connect", b"{}");
    until("the scanner is not connected", || sys::lock(&c.app.scan.state).link == super::scanner::Link::On);
    (f, c)
}

/// The photo must wait for its laser image, be processed once, and keep both originals.
#[test]
fn laser_image_joins_its_photo() {
    let (f, c) = faked();
    let id = c.book("x");
    f.q.push(Event::Calib(b"calibration".to_vec()));
    std::thread::sleep(Duration::from_millis(50));
    c.post("scanner/shoot", obj([("book", id.as_str().into())]).write(false).as_bytes());
    let b = c.wait(&id, done(1));
    assert!(b.shots[0].laser && b.shots[0].pages.iter().all(|p| !p.laser), "made without a laser image, or with one that is none");
    assert!(c.dir.0.join(&id).join("raw").join(format!("{}.laser.jpg", b.shots[0].id)).exists());
    assert_eq!(fs::read(c.dir.0.join(&id).join("laser-calibration.bin")).unwrap(), b"calibration");
    // The brightness stays within its range, and is there again with the next connection.
    c.post("scanner/light", b"{\"light\":-2}");
    c.post("scanner/light", b"{\"light\":99}");
    c.post("scanner/disconnect", b"{}");
    let end = Instant::now() + Duration::from_secs(5);
    while f.lit.lock().unwrap()[..] != [-2, 5, 5] {
        assert!(Instant::now() < end, "{:?}", f.lit.lock().unwrap());
        c.post("scanner/connect", b"{}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A laser image that comes while its photo is being processed, or after, is still used.
#[test]
fn a_late_laser_image_is_used() {
    let (photo, laser) = crate::core::tests::pair();
    let d = Dir::new();
    let l = Library::open(&d.0, Arc::default(), None).unwrap();
    let id = l.create("x").ok().unwrap().id;
    for gap in [0, 15, 1500] {
        let s = l.add(&id, &photo, Place::End, true, Duration::ZERO).ok().unwrap().id;
        std::thread::sleep(Duration::from_millis(gap));
        l.add_laser(&id, &s, &laser, None).ok().unwrap();
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            let b = l.snapshot(&id).ok().unwrap();
            let k = b.shots.iter().find(|k| k.id == s).unwrap();
            if k.status == Status::Done && k.pages.iter().all(|p| p.laser) {
                break;
            }
            assert!(Instant::now() < end, "laser image ignored after {gap} ms");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    l.close();
}

/// A photo belongs to the book it was taken for, even if another one is open when it arrives.
#[test]
fn a_photo_stays_with_its_book() {
    let (f, c) = faked();
    let (a, b) = (c.book("a"), c.book("b"));
    let end = Instant::now() + Duration::from_secs(5);
    while sys::lock(&c.app.scan.state).link != super::scanner::Link::On && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    sys::lock(&c.app.scan.state).pending = Some(photo_for(&a, ""));
    c.app.scan.aim(|a| a.open(&b));
    f.q.push(Event::Photo(sheet(0)));
    c.wait(&a, done(1));
    f.q.push(Event::Photo(sheet(0))); // the button on the scanner
    c.wait(&b, done(1));
    assert_eq!(c.app.lib.snapshot(&a).ok().unwrap().shots.len(), 1);
}

/// Photos that never made it into book.json, and pages lost to a power cut, come back.
#[test]
fn losses_are_repaired_at_the_next_start() {
    let c = start(none());
    let id = c.book("x");
    let ids: Vec<_> = (0..3).map(|i| c.import(&id, &sheet(i * 40))).collect();
    c.wait(&id, done(3));
    c.app.quit();
    let copy = Dir::new();
    assert!(std::process::Command::new("cp").arg("-R").arg(c.dir.0.join(&id)).arg(&copy.0).status().unwrap().success());
    let dir = copy.0.join(&id);
    let mut b = Book::read(&fs::read(dir.join("book.json")).unwrap()).unwrap();
    b.shots.sort_by(|a, b| a.id.cmp(&b.id));
    let lost = b.shots.remove(1).id.clone();
    assert!(ids.contains(&lost));
    fs::write(dir.join("book.json"), b.write().write(true)).unwrap();
    let page = dir.join("pages").join(format!("{}_r{}_0.jpg", b.shots[0].id, b.shots[0].made));
    fs::write(&page, b"").unwrap();
    fs::write(dir.join("raw").join("20260102-000000-abcdef.jpg"), b"junk").unwrap();
    let l = Library::open(&copy.0, Arc::default(), None).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while !done(3)(&l.snapshot(&id).ok().unwrap()) {
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(10));
    }
    let b = l.snapshot(&id).ok().unwrap();
    assert!(b.shots[1].id == lost && fs::metadata(page).unwrap().len() > 0);
    assert!(l.export(&id, &Wanted::default()).is_ok_and(|e| e.pages == 3));
    l.close();
}

/// A disk that refuses for a while neither strands captures nor condemns them. As long as it does,
/// what was changed counts, and it is told that this is in memory only.
#[test]
fn a_full_disk_is_survived() {
    use std::os::unix::fs::PermissionsExt;
    let c = start(none());
    let id = c.book("x");
    c.import(&id, &sheet(0));
    c.wait(&id, done(1));
    let dir = c.dir.0.join(&id);
    let allow = |d: &std::path::Path, m| fs::set_permissions(d, fs::Permissions::from_mode(m)).unwrap();
    allow(&dir, 0o555);
    if fs::write(dir.join("x"), b"").is_ok() {
        return; // root may write anywhere, as in many containers
    }
    let until = |what: &str, ok: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(20);
        while !ok() {
            assert!(Instant::now() < end, "waited for: {what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let saved = || Book::read(&fs::read(dir.join("book.json")).unwrap()).unwrap();
    assert_eq!(c.post(&format!("books/{id}/options"), b"{\"options\":{\"color\":\"gray\",\"quality\":86}}").code, 200);
    let b = c.wait(&id, done(1));
    assert_eq!(b.shots[0].mode, "gray");
    assert!(c.app.lib.trouble().is_some() && c.app.at_stake().is_some());
    assert!(saved().options != c.app.lib.snapshot(&id).ok().unwrap().options);
    allow(&dir, 0o755);
    until("it is saved without being asked", &|| saved().shots[0].mode == "gray");
    until("all is well", &|| c.app.lib.trouble().is_none() && c.app.at_stake().is_none());

    allow(&dir.join("pages"), 0o555);
    c.import(&id, &sheet(40));
    until("the pages find no room", &|| c.app.lib.trouble().is_some());
    assert_eq!(c.app.lib.snapshot(&id).ok().unwrap().shots[1].status, Status::Queued);
    assert!(c.app.at_stake().is_none(), "the photo itself is on the disk");
    allow(&dir.join("pages"), 0o755);
    c.wait(&id, done(2));
    until("all is well again", &|| c.app.lib.trouble().is_none());
}

/// Quitting right after a capture stores the photo and leaves it queued or finished.
#[test]
fn quitting_keeps_the_last_photo() {
    let (f, c) = faked();
    let id = c.book("x");
    c.app.scan.aim(|a| a.open(&id));
    let end = Instant::now() + Duration::from_secs(5);
    while sys::lock(&c.app.scan.state).link != super::scanner::Link::On && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(5));
    }
    *f.late.lock().unwrap() = Some(sheet(0));
    c.app.quit();
    let b = Book::read(&fs::read(c.dir.0.join(&id).join("book.json")).unwrap()).unwrap();
    assert_eq!(b.shots.len(), 1);
    assert!(c.app.lib.photo_path(&id, &b.shots[0].id, ".jpg").exists());
}

fn play(d: &mut TurnDetector, now: &mut Instant, f: &[u8], n: usize) -> usize {
    (0..n)
        .filter(|_| {
            *now += Duration::from_millis(100);
            d.see(f, *now)
        })
        .count()
}

#[test]
fn turn_detector() {
    let (a, b, hand) = (sheet(0), sheet(300), sheet(900));
    let (mut d, mut now) = (TurnDetector::default(), Instant::now());
    let mut play = |f: &[u8], n| (play(&mut d, &mut now, f, n), d.same_page());
    assert_eq!(play(&hand, 3).0 + play(&a, 20).0, 1, "first page");
    assert_eq!(play(&a, 50).0, 0, "still page");
    assert_eq!(play(&hand, 3).0 + play(&a, 20).0, 0, "hand over the same page");
    assert_eq!(play(&hand, 3).0, 0);
    assert_eq!(play(&b, 20), (1, true), "page turn");
    assert!(!play(&hand, 1).1, "the captured page is gone");
}

/// One corner still coming down must hold the capture back, but not for ever.
#[test]
fn turn_detector_waits_for_the_whole_page() {
    let page = |corner: u8| {
        let (w, h) = (1536, 1152);
        let mut p = vec![230u8; w * h * 3];
        for y in 960..1100 {
            p[(y * w + 100) * 3..(y * w + 240) * 3].fill(corner);
        }
        jpeg::encode(&p, w, h, 3, 90).unwrap()
    };
    let (moving, mut d, mut now) = ([page(150), page(170)], TurnDetector::default(), Instant::now());
    play(&mut d, &mut now, &page(230), 1);
    play(&mut d, &mut now, &sheet(0), 1);
    for i in 0..12 {
        assert_eq!(play(&mut d, &mut now, &moving[i % 2], 1), 0, "fired while a corner moves");
    }
    assert_eq!(play(&mut d, &mut now, &moving[0], 8), 1, "never fired on the settled page");
    let mut d = TurnDetector::default();
    play(&mut d, &mut now, &sheet(0), 1);
    assert!((0..25).any(|i| play(&mut d, &mut now, &moving[i % 2], 1) == 1), "blocked for ever");
}

#[test]
fn blurred_capture_is_retried_in_place() {
    let d = Dir::new();
    let l = Library::open(&d.0, Arc::default(), None).unwrap();
    let s = Scanner::new(l.clone(), none(), Arc::default());
    s.aim(|a| {
        a.open("b");
        a.switch(true);
    });
    s.set_last("b", "x");
    let retry = || sys::lock(&s.state).retry.clone();
    s.processed("b", "old", true);
    s.processed("b", "x", false);
    assert_eq!(retry(), None);
    s.processed("b", "x", true);
    assert_eq!(retry().as_deref(), Some("x"));
    // A retake stays with its book.
    s.aim(|a| a.open("b"));
    assert!(retry().is_some());
    s.aim(|a| {
        a.open("a");
        a.switch(true);
    });
    assert!(retry().is_none());
    s.set_last("a", "x");
    sys::lock(&s.state).retries = 2;
    s.processed("a", "x", true);
    assert_eq!(retry(), None, "retries must end");
    l.close();
}

#[test]
fn turning_a_page_keeps_the_spread() {
    let c = start(none());
    let id = c.book("x");
    c.import(&id, &sheet(0));
    let s = c.wait(&id, done(1)).shots[0].clone();
    assert_eq!(s.dpi, 0.0, "nobody knows how large it is");
    let mut fine = sheet(0);
    fine[13..16].copy_from_slice(&[2, 0, 236]); // it says 236 dots per cm itself
    let other = c.book("y");
    c.import(&other, &fine);
    assert!((c.wait(&other, done(1)).shots[0].dpi - 599.4).abs() < 0.1);
    c.post(&format!("books/{id}/options"), format!("{{\"own\":[{{\"shot\":\"{}\",\"options\":{{\"flatten\":true,\"turn\":90,\"quality\":86}}}}]}}", s.id).as_bytes());
    let t = c.wait(&id, done(1)).shots[0].clone();
    assert_eq!(t.pages.len(), s.pages.len());
    assert!(t.pages[0].w > t.pages[0].h && s.pages[0].h > s.pages[0].w);
    c.post(&format!("books/{id}/options"), format!("{{\"own\":[{{\"shot\":\"{}\"}}]}}", s.id).as_bytes());
    let b = c.wait(&id, done(1));
    assert!(b.shots[0].over.is_none() && b.shots[0].made == s.made, "it looks as it did");
}

#[test]
fn remove_can_be_undone() {
    let c = start(none());
    let id = c.book("undo");
    let ids: Vec<String> = (0..3).map(|i| c.import(&id, &sheet(i * 40))).collect();
    c.wait(&id, done(3));
    let mid = &ids[1..2];
    let post = |what: &str| c.post(&format!("books/{id}/{what}"), &list("shots", mid, "")).code;
    assert_eq!((post("remove"), post("restore")), (200, 200));
    let b = c.wait(&id, done(3));
    assert!(b.shots[1].id == mid[0] && !b.shots[1].pages.is_empty());
    assert_eq!(post("restore"), 200); // by two windows at once, say
    assert_eq!(c.wait(&id, done(3)).shots.len(), 3, "it is there twice");
    let none = format!("books/{id}/restore");
    assert_eq!(c.post(&none, br#"{"shots":["20260101-000000-000000"]}"#).code, 404);
    // The other way: what was done last is taken back, and says what it was.
    let steps = |k: &str| match c.get(&format!("/api/state?book={id}")).json().get("steps").and_then(|s| s.get(k)) {
        Some(Json::Arr(v)) => v.iter().map(|s| s.write(false)).collect::<Vec<_>>(),
        v => panic!("{v:?}"),
    };
    let n = c.post(&format!("books/{id}/remove"), &list("shots", mid, ",\"say\":[\"Removed\"],\"at\":[\"x\"]")).json().get("step").unwrap().write(false);
    assert_eq!(steps("undo")[0], format!("{{\"n\":{n},\"what\":\"\",\"say\":[\"Removed\"],\"at\":[\"x\"]}}"));
    let turn = |way: &str, body: &str| c.post(&format!("books/{id}/{way}"), body.as_bytes());
    assert_eq!(turn("undo", &format!("{{\"step\":{n}}}")).json().get("say").unwrap().write(false), "[\"Removed\"]");
    assert_eq!((there(&c.wait(&id, done(3))), steps("redo").len()), (ids.clone(), 1));
    // The same message again, from another window: nothing else is taken back instead.
    assert_eq!(turn("undo", &format!("{{\"step\":{n}}}")).code, 404);
    assert_eq!((turn("redo", "{}").code, there(&c.wait(&id, done(2)))), (200, vec![ids[0].clone(), ids[2].clone()]));
    assert_eq!(turn("redo", "{}").code, 404);
}

/// The body of a request about some captures or pages.
fn list(key: &str, v: &[String], more: &str) -> Vec<u8> {
    let v: Vec<String> = v.iter().map(|s| format!("\"{s}\"")).collect();
    format!("{{\"{key}\":[{}]{more}}}", v.join(",")).into_bytes()
}

/// A selection can be exported and removed, and that undone.
#[test]
fn selections() {
    let c = start(none());
    let id = c.book("x");
    let ids: Vec<String> = (0..5).map(|i| c.import(&id, &sheet(i * 30))).collect();
    c.wait(&id, done(5));
    let order = |id: &str| there(&c.app.lib.snapshot(id).ok().unwrap());
    let page = |i: usize| format!("{}/0", ids[i]);
    let export = |body: &[u8]| c.post(&format!("books/{id}/export"), body);

    let e = export(&list("pages", &[page(1), page(2), page(4)], ""));
    assert_eq!(e.json().get("pages"), Some(&Json::Num("3".into())));
    assert!(e.str("path").ends_with("/x p2-3,5.pdf"), "{}", e.str("path"));
    // One that is left out stays out, even among those that are named.
    assert_eq!(c.post(&format!("books/{id}/mark"), &list("pages", &[format!("{}/S", ids[1])], ",\"hidden\":true")).code, 200);
    assert_eq!(export(&list("pages", &[page(1), page(2)], "")).json().get("pages"), Some(&Json::Num("1".into())));
    assert_eq!(export(&list("pages", &[page(1)], "")).str("error"), msg::NO_PAGES);
    assert_eq!(c.post(&format!("books/{id}/mark"), &list("pages", &[format!("{}/S", ids[1])], ",\"hidden\":false")).code, 200);
    assert_eq!(export(&list("pages", &[], "")).code, 400);
    assert_eq!(export(&list("pages", &["x".into()], "")).code, 400);
    // The small file holds the same pages at the same size.
    let size = |a: &Answer| fs::read(a.str("path")).unwrap();
    let boxes = |b: &[u8]| String::from_utf8_lossy(b).split("/MediaBox").skip(1).map(|t| t[..t.find(']').unwrap()].to_string()).collect::<Vec<_>>();
    let (full, small) = (size(&export(b"{}")), size(&export(b"{\"small\":true}")));
    assert!(small.len() < full.len() && boxes(&small).len() == 5, "{} {}", small.len(), full.len());
    assert_eq!(boxes(&small), boxes(&full));
    assert!(boxes(&full).iter().all(|b| *b == boxes(&full)[0]), "sheets differ: {:?}", boxes(&full));

    let two = [ids[1].clone(), ids[3].clone()];
    assert_eq!(c.post(&format!("books/{id}/remove"), &list("shots", &two, "")).code, 200);
    assert_eq!(order(&id), [&ids[0], &ids[2], &ids[4]].map(|s| s.clone()));
    assert_eq!(c.post(&format!("books/{id}/restore"), &list("shots", &two, "")).code, 200);
    assert_eq!(order(&id), ids);
    c.wait(&id, done(5));
}

/// Books written by the earlier version keep every field, known or not.
#[test]
fn old_books_survive() {
    let t = r#"{
 "id": "20260102-115028-a1b2c3",
 "title": "書 \"x\"",
 "created": "2026-01-02T11:50:28.442401-08:00",
 "options": {
  "pages": "auto",
  "color": "color",
  "flatten": true,
  "fingers": true,
  "edges": true,
  "specks": true,
  "swapLR": false,
  "rotate": 0,
  "turn": 0,
  "quality": 86,
  "trim": 0.008
 },
 "shots": [
  {
   "id": "20260102-115030-000001",
   "added": "2026-01-02T11:50:30-08:00",
   "status": "done",
   "pages": [],
   "rev": 0,
   "ms": 90,
   "dpi": 385,
   "laser": true,
   "engine": 3,
   "mode": "color",
   "later": [
    1.50
   ]
  }
 ],
 "note": null
}"#;
    let new = t.replacen("{\n", "{\n \"format\": 1,\n", 1).replace("\"rev\": 0,\n", "\"rev\": 0,\n   \"made\": 0,\n   \"way\": 0,\n").replace("\"trim\": 0.008\n", "\"trim\": 0.008,\n  \"odd\": 7\n");
    let odd = t.replace("\"trim\": 0.008\n", "\"trim\": 0.008,\n  \"odd\": 7\n");
    assert_eq!(Book::read(odd.as_bytes()).unwrap().write().write(true), new);
    assert_eq!(Book::read(new.as_bytes()).unwrap().write().write(true), new);
    assert!(Book::read(new.replace("\"format\": 1", "\"format\": 2").as_bytes()).is_none(), "a later format");
    for evil in ["../../../victim/holiday", "/etc/passwd", ""] {
        assert!(Book::read(t.replace("20260102-115030-000001", evil).as_bytes()).is_none(), "{evil}");
        assert!(Book::read(t.replace("\"mode\": \"color\",", &format!("\"mode\": \"color\", \"under\": [\"{evil}\"],")).as_bytes()).is_none(), "{evil}");
    }
    let d = Dir::new();
    let dir = d.0.join("20260102-115028-a1b2c3");
    fs::create_dir_all(dir.join("raw")).unwrap();
    fs::write(dir.join("book.json"), t.replace("\"engine\": 3,\n", "")).unwrap();
    let broken = d.0.join("20260102-000000-ffffff");
    fs::create_dir(&broken).unwrap();
    fs::write(broken.join("book.json"), &t[..200]).unwrap();
    let c = start_in(d, none());
    let b = c.wait("20260102-115028-a1b2c3", |b| b.shots[0].status == Status::Error);
    assert!(!b.shots[0].error.is_empty(), "an old engine means new pages");
    assert!(String::from_utf8(c.get("/api/state").body).unwrap().contains("\"broken\":[\"20260102-000000-ffffff\"]"));
    assert_eq!(fs::read(broken.join("book.json")).unwrap(), t.as_bytes()[..200]);
}

#[test]
fn only_failures_that_may_pass_are_tried_again() {
    let c = start(none());
    let id = c.book("x");
    let empty = jpeg::encode(&vec![9; 1200 * 900 * 3], 1200, 900, 3, 86).unwrap();
    let shot = c.import(&id, &empty);
    let b = c.wait(&id, |b| b.shots[0].status == Status::Error);
    assert_eq!((b.shots[0].engine, b.shots[0].error.as_str()), (ENGINE, crate::core::layout::NO_PAGE));
    fs::remove_file(c.dir.0.join(&id).join("raw").join(format!("{shot}.jpg"))).unwrap();
    c.post(&format!("books/{id}/options"), br#"{"options":{"color":"bw","flatten":true,"quality":86}}"#);
    assert_eq!(c.wait(&id, |b| b.shots[0].status == Status::Error && b.shots[0].error != crate::core::layout::NO_PAGE).shots[0].engine, 0);
}

/// What another program wrote into a book stays, whatever is done then, and a photo that comes
/// meanwhile is in the book after the next start.
#[test]
fn foreign_changes_are_not_overwritten() {
    let c = start(none());
    let id = c.book("x");
    let p = c.dir.0.join(&id).join("book.json");
    let b = fs::read_to_string(&p).unwrap().replace("\"x\"", "\"theirs\"");
    fs::write(&p, &b).unwrap();
    let a = c.post(&format!("books/{id}/title"), b"{\"title\":\"y\"}");
    assert_eq!((a.code, a.str("error").as_str()), (409, msg::CHANGED));
    let shot = c.app.lib.add(&id, &sheet(0), Place::End, true, Duration::ZERO).ok().unwrap();
    assert!(shot.saved.is_err_and(|e| e.msg == msg::CHANGED));
    // One that is imported stays where it is, and whoever does that is told so.
    assert_eq!(c.post(&format!("books/{id}/import"), &sheet(40)).str("error"), msg::CHANGED);
    c.app.quit();
    assert_eq!(fs::read_to_string(&p).unwrap(), b);
    let c = start_in(copy_of(&c, &id), none());
    let b = c.wait(&id, done(1));
    assert!(b.title == "theirs" && b.shots[0].id == shot.id);
}

/// A capture that brings the program down twice is not tried again.
#[test]
fn a_crashing_capture_is_given_up() {
    let c = start(none());
    let id = c.book("x");
    let shot = c.import(&id, &sheet(0));
    c.wait(&id, done(1));
    c.app.quit();
    let p = c.dir.0.join(&id).join("book.json");
    let t = fs::read_to_string(&p).unwrap().replace("\"done\"", "\"queued\"");
    let copy = Dir::new();
    let to = copy.0.join(&id);
    fs::create_dir_all(to.join("raw")).unwrap();
    fs::write(to.join("book.json"), t).unwrap();
    // Two were in work at the time.
    fs::write(to.join(".working"), format!("20260102-115030-000001 1\n{shot} 2\n")).unwrap();
    let l = Library::open(&copy.0, Arc::<Changes>::default(), None).unwrap();
    let s = l.snapshot(&id).ok().unwrap().shots[0].clone();
    assert_eq!((s.status, s.error.as_str()), (Status::Error, msg::CRASHED));
    l.close();
    // The app itself notes what it begins, before it does, and counts on from the last time.
    let c = start(none());
    let id = c.book("y");
    let noted = |l: &Library, shot: &str, to: &std::path::Path, n: usize| {
        let end = Instant::now() + Duration::from_secs(20);
        while !fs::read_to_string(to.join(".working")).is_ok_and(|t| t == format!("{shot} {n}\n")) {
            assert!(!done(1)(&l.snapshot(&id).ok().unwrap()) && Instant::now() < end, "start {n} was not noted");
        }
    };
    let shot = c.import(&id, &crate::core::tests::pair().0); // large, so that there is time to look
    noted(&c.app.lib, &shot, &c.dir.0.join(&id), 1);
    c.wait(&id, done(1));
    c.app.quit();
    let copy = Dir::new();
    let to = copy.0.join(&id);
    ["raw", "pages"].iter().for_each(|d| fs::create_dir_all(to.join(d)).unwrap());
    fs::copy(c.app.lib.photo_path(&id, &shot, ".jpg"), to.join("raw").join(format!("{shot}.jpg"))).unwrap();
    fs::write(to.join("book.json"), fs::read_to_string(c.dir.0.join(&id).join("book.json")).unwrap().replace("\"done\"", "\"queued\"")).unwrap();
    fs::write(to.join(".working"), format!("{shot} 1\n")).unwrap();
    let l = Library::open(&copy.0, Arc::default(), None).unwrap();
    noted(&l, &shot, &to, 2);
    l.close();
}

/// Every message the server can send is translated by the interface.
#[test]
fn messages_are_translated() {
    let js = include_str!("../../ui/app.js");
    for m in [msg::NOT_FOUND, msg::NOT_CONNECTED, msg::STILL_BUSY, msg::NO_PAGES, msg::TOO_LARGE, msg::CANCELLED, msg::CHANGED, msg::CRASHED, msg::EXPORTING, msg::STOPPED, msg::UNSAVED, crate::device::assembler::DAMAGED, crate::device::usb::GONE, crate::device::usb::ABSENT] {
        assert!(js.contains(&format!("'{m}'")), "{m}");
    }
}

/// Text gets into the PDF. A page that brings the reader down goes without, and takes no other
/// page's text with it.
#[test]
fn exports_can_be_searched() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Dir::new();
    let program = dir.0.join("reader.sh");
    let script = r#"#!/bin/sh
echo '{}'
while read -r p; do
  echo "$p" >> "$2/asked"
  [ -s "$p" ] || exit 1
  if echo "$p" | grep -q "$(cat "$2/bad")"; then exit 1; fi
  echo '{"lines":[{"text":"書 x","at":[100,100,1,0,30],"cut":[0,30,40,60]}]}'
done
"#;
    fs::write(&program, script).unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let models = dir.0.clone();
    // The book is made without a reader first, to learn the name of the capture to choke on.
    let c = start_in(dir, none());
    let id = c.book("x");
    let ids: Vec<String> = (0..4).map(|i| c.import(&id, &sheet(i * 30))).collect();
    c.wait(&id, done(4));
    let plain = c.post(&format!("books/{id}/export"), b"{}");
    assert_eq!((plain.json().get("pages"), plain.json().get("read")), (Some(&Json::Num("4".into())), Some(&Json::Num("0".into()))));
    c.app.quit();
    let copy = Dir::new();
    assert!(std::process::Command::new("cp").arg("-R").arg(c.dir.0.join(&id)).arg(&copy.0).status().unwrap().success());
    fs::write(models.join("bad"), &ids[1]).unwrap();

    let d = start_reading(copy, none(), Some(reader::Setup { program, models: models.clone() }));
    let e = d.post(&format!("books/{id}/export"), b"{}");
    assert_eq!((e.json().get("pages"), e.json().get("read")), (Some(&Json::Num("4".into())), Some(&Json::Num("3".into()))));
    let pdf = fs::read(e.str("path")).unwrap();
    let count = |t: &[u8]| pdf.windows(t.len()).filter(|w| *w == t).count();
    assert_eq!((count(b"/Font<</T"), count(b"/FontFile2"), count(b"<66F8")), (3, 1, 3));
    let asked = || fs::read_to_string(models.join("asked")).unwrap().lines().count();
    let before = asked();
    assert_eq!(d.post(&format!("books/{id}/export"), b"{}").json().get("read"), Some(&Json::Num("3".into())));
    assert_eq!(asked(), before, "read again");

    // Text stays with a page that is taken out: it may come back.
    let texts = || fs::read_dir(d.dir.0.join(&id).join("pages")).unwrap().filter(|f| f.as_ref().unwrap().file_name().to_string_lossy().ends_with(reader::EXT)).count();
    assert_eq!(texts(), 3);
    assert_eq!(d.post(&format!("books/{id}/remove"), format!("{{\"shots\":[\"{}\"]}}", ids[0]).as_bytes()).code, 200);
    assert_eq!(texts(), 3);
}

#[test]
fn settings_outlive_the_app() {
    let dir = Dir::new();
    let root = dir.0.clone();
    let c = start_in(dir, none());
    let page = |c: &Client| String::from_utf8(c.get("/").body).unwrap();
    assert!(page(&c).contains("<html lang=\"en\">"));
    assert_eq!(c.post("settings", br#"{"lang":"zh-TW","turn":"90"}"#).code, 200);
    assert_eq!(c.post("settings", br#"{"book":"20260101-0000-abcdef"}"#).code, 200);
    let head = r#"<html lang="zh-Hant" data-book="20260101-0000-abcdef" data-turn="90">"#;
    assert!(page(&c).contains(head));
    for odd in [&br#"{"book":"\"><script>"}"#[..], br#"{"lang":"\"x"}"#, br#"{"turn":"45"}"#, br#"{"turn":90}"#, br#"{"else":"1"}"#, b"[]", b""] {
        assert_eq!(c.post("settings", odd).code, 400);
    }
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    c.app.quit();
    let kept = super::settings::Settings::open(&root);
    assert_eq!((kept.get("turn"), kept.get("lang")), ("90".into(), "zh-TW".into()));
    drop(l);
    crate::lang::choose(["en"]);
}

/// Every text of the page is translated, and no translation is left over.
#[test]
fn translations_are_complete() {
    let (page, code, table) = (include_str!("../../ui/index.html"), include_str!("../../ui/app.js"), include_str!("../../ui/lang.js"));
    let mut sets = table.split("': {\n").skip(1).map(|t| t[..t.find("\n  },").unwrap()].lines().map(|l| l.trim()[1..].split("': '").next().unwrap().to_string()).collect::<Vec<_>>());
    let first = sets.next().unwrap();
    assert!(first.len() > 100);
    for s in sets {
        assert_eq!(s, first);
    }
    for t in &first {
        assert!(page.contains(t.as_str()) || code.contains(t.as_str()), "unused: {t}");
    }
    for part in code.split("t('").skip(1).filter_map(|p| p.split('\'').next()).filter(|p| p.contains(' ') && !p.contains('=')) {
        assert!(first.iter().any(|t| t == part), "not translated: {part}");
    }
}

/// A photo asked for by hand must not make the page turn detector take the same page again.
#[test]
fn a_photo_by_hand_is_not_repeated() {
    let (a, b, hand) = (sheet(0), sheet(300), sheet(900));
    let (mut d, mut now) = (TurnDetector::default(), Instant::now());
    assert_eq!(play(&mut d, &mut now, &hand, 2) + play(&mut d, &mut now, &a, 20), 1);
    play(&mut d, &mut now, &hand, 2);
    play(&mut d, &mut now, &b, 1); // turned, and Space comes before the detector
    d.taken(&b);
    assert_eq!(play(&mut d, &mut now, &b, 20), 0);
    assert_eq!(play(&mut d, &mut now, &hand, 3) + play(&mut d, &mut now, &b, 20), 0);
    assert_eq!(play(&mut d, &mut now, &hand, 3) + play(&mut d, &mut now, &a, 20), 1);
    d.taken(b"no picture");
}

/// Brighter light is no page turn; a page turned before or after it is one.
#[test]
fn a_change_of_brightness_takes_no_photo() {
    let dim = |x: usize| {
        let (mut p, w, h) = jpeg::decode(&sheet(x), 1).unwrap();
        p.iter_mut().for_each(|v| *v = (*v as f64 * 0.7) as u8);
        jpeg::encode(&p, w, h, 3, 90).unwrap()
    };
    let (a, b, hand) = (sheet(0), sheet(300), sheet(900));
    let (mut d, mut now) = (TurnDetector::default(), Instant::now());
    assert_eq!(play(&mut d, &mut now, &hand, 2) + play(&mut d, &mut now, &a, 20), 1);
    d.relit(now);
    assert_eq!(play(&mut d, &mut now, &a, 5) + play(&mut d, &mut now, &dim(0), 60), 0);
    // Still the page that was captured, also after a hand.
    assert_eq!(play(&mut d, &mut now, &dim(900), 2) + play(&mut d, &mut now, &dim(0), 20), 0);
    assert_eq!(play(&mut d, &mut now, &dim(900), 2) + play(&mut d, &mut now, &dim(300), 20), 1);
    // Turned first, and then the light is changed before the page lies still.
    play(&mut d, &mut now, &dim(900), 2);
    d.relit(now);
    assert_eq!(play(&mut d, &mut now, &a, 60), 1);
    // Two presses, one soon after the other.
    d.relit(now);
    play(&mut d, &mut now, &dim(0), 3);
    d.relit(now);
    assert_eq!(play(&mut d, &mut now, &a, 60), 0);
    assert_eq!(play(&mut d, &mut now, &hand, 2) + play(&mut d, &mut now, &b, 20), 1);
}

/// A retake replaces its capture whoever triggers it, and can be taken back.
#[test]
fn a_retake_goes_in_place_and_back() {
    let (f, c) = faked();
    let id = c.book("x");
    let old = c.import(&id, &sheet(0));
    let next = c.import(&id, &sheet(40));
    c.wait(&id, done(2));
    let at = |k: &str| Json::parse(&c.get(&format!("/api/state?book={id}")).body).unwrap().get("scanner").unwrap().get(k).cloned();
    assert_eq!(c.post("scanner/target", format!("{{\"book\":\"{id}\",\"replace\":\"{old}\"}}").as_bytes()).code, 200);
    assert_eq!(at("retake"), Some(old.as_str().into()));
    f.q.push(Event::Photo(sheet(80))); // the button on the scanner
    let b = c.wait(&id, |b| done(2)(b) && b.shots[0].id != old);
    assert_eq!((b.shots[1].id.as_str(), at("retake")), (next.as_str(), Some("".into())));
    f.q.push(Event::Photo(sheet(80))); // the next one is a new page again
    let b = c.wait(&id, done(3));
    let new = b.shots[0].id.clone();
    // The retake goes back, and the new page stays.
    let steps = c.get(&format!("/api/state?book={id}")).json().get("steps").unwrap().get("undo").cloned();
    let Some(Json::Arr(steps)) = steps else { panic!("{steps:?}") };
    let took = steps.iter().find(|s| s.get("what") == Some(&"took".into())).unwrap();
    assert_eq!(c.post(&format!("books/{id}/undo"), format!("{{\"step\":{}}}", took.get("n").unwrap().write(false)).as_bytes()).code, 200);
    let b = c.wait(&id, done(3));
    assert!(b.shots[0].id == old && b.shots.iter().all(|s| s.id != new) && b.shots.len() == 3);
    assert_eq!(c.post(&format!("books/{id}/redo"), b"{}").code, 200);
    assert_eq!(c.wait(&id, done(3)).shots[0].id, new);
}

/// Every window hears once of every photo that the scanner took, however many came since it last
/// asked, and what each of them did.
#[test]
fn a_window_hears_of_every_photo() {
    let (f, c) = faked();
    let id = c.book("x");
    let news = |since: &str| {
        let s = Json::parse(&c.get(&format!("/api/state?book={id}{since}")).body).unwrap();
        let Some(Json::Arr(v)) = s.get("taken") else { panic!("{s:?}") };
        let n = s.get("scanner").and_then(|s| s.get("taken")).unwrap().write(false);
        let one = |t: &Json| ["shot", "was", "before", "auto", "lost"].map(|k| match t.get(k).unwrap() {
            Json::Str(s) => s.clone(),
            v => v.write(false),
        });
        (n, v.iter().map(one).collect::<Vec<_>>())
    };
    let target = |k: String| assert_eq!(c.post("scanner/target", format!("{{\"book\":\"{id}\"{k}}}").as_bytes()).code, 200);
    target(String::new());
    // One that has just been opened only learns where to go on from.
    f.q.push(Event::Photo(sheet(0)));
    let first = c.wait(&id, done(1)).shots[0].id.clone();
    until("it is counted", || news("").0 == "1");
    assert!(news("").1.is_empty());
    assert_eq!(news("&since=0").1.len(), 1);
    target(format!(",\"replace\":\"{first}\""));
    f.q.push(Event::Photo(sheet(40)));
    until("it is counted", || news("").0 == "2");
    target(format!(",\"before\":\"{first}\"")); // whatever took its place since
    f.q.push(Event::Photo(sheet(80)));
    until("it is counted", || news("").0 == "3");
    let b = c.wait(&id, done(2));
    let (one, two) = (b.shots[1].id.clone(), b.shots[0].id.clone());
    let no = || "false".to_string();
    assert_eq!(news("&since=1").1, [[one, first.clone(), String::new(), no(), no()], [two.clone(), String::new(), first, no(), no()]]);
    assert_eq!(news("&since=2").1[0][0], two);
    assert!(news("&since=3").1.is_empty());
}

/// Between pressing the button and the photo, the page to be replaced is removed: the photo goes
/// where that page was. And if nothing says any more where that is, one is told so.
#[test]
fn a_retake_of_a_page_removed_meanwhile_goes_where_it_was() {
    let (f, c) = faked();
    let id = c.book("x");
    let old: Vec<String> = [0, 40, 80].iter().map(|&x| c.import(&id, &sheet(x))).collect();
    c.wait(&id, done(3));
    sys::lock(&c.app.scan.state).pending = Some(photo_for(&id, &old[1]));
    assert_eq!(c.post(&format!("books/{id}/remove"), &list("shots", &old[1..2], "")).code, 200);
    f.q.push(Event::Photo(sheet(120)));
    let b = there(&c.wait(&id, done(3)));
    assert_eq!((&b[0], &b[2]), (&old[0], &old[2]));
    let last = || sys::lock(&c.app.scan.state).taken.back().map(|t| (t.n, t.shot.clone(), t.was.clone(), t.lost));
    until("it is counted", || last().is_some());
    assert_eq!(last(), Some((1, b[1].clone(), String::new(), false)));
    // The page comes back beside the one that was put there.
    assert_eq!(c.post(&format!("books/{id}/restore"), &list("shots", &old[1..2], "")).code, 200);
    let ids = there(&c.wait(&id, done(4)));
    assert!(ids[0] == old[0] && ids[3] == old[2] && ids[1..3].contains(&old[1]), "{ids:?}");
    // For one that this book never had there is no place.
    sys::lock(&c.app.scan.state).pending = Some(photo_for(&id, "20200101-000000-000000"));
    f.q.push(Event::Photo(sheet(160)));
    let b = c.wait(&id, done(5));
    until("it is counted", || last().unwrap().0 == 2);
    assert_eq!(last(), Some((2, b.shots[4].id.clone(), String::new(), true)));
}

/// A book that was made for something goes when that is undone, but not with a page in it that
/// somebody has removed. Those that the undo itself took out come back with it.
#[test]
fn a_book_goes_only_when_nothing_is_lost_with_it() {
    let c = start(none());
    let id = c.book("x");
    let shot = [c.import(&id, &sheet(0))];
    c.wait(&id, done(1));
    let toss = || c.post(&format!("books/{id}/trash"), b"{\"empty\":true}").code;
    let post = |what: &str, body: &[u8]| assert_eq!(c.post(&format!("books/{id}/{what}"), body).code, 200, "{what}");
    assert_eq!(toss(), 400);
    post("remove", &list("shots", &shot, ""));
    assert_eq!(toss(), 400);
    post("undo", b"{}");
    post("undo", b"{}"); // and now the photo itself
    assert_eq!(toss(), 200);
    assert!(c.app.lib.snapshot(&id).is_err());
    post("untrash", b"{}");
    post("restore", &list("shots", &shot, ""));
    assert_eq!(c.wait(&id, done(1)).shots[0].id, shot[0]);
}

/// An undo of new settings also reaches pages that were removed since and put back, so that they
/// are as they were. Nothing is made anew for that: the pages are still there.
#[test]
fn an_undo_brings_back_the_pages_themselves() {
    let c = start(none());
    let id = c.book("x");
    let ids: Vec<String> = [0, 40].iter().map(|&x| c.import(&id, &sheet(x))).collect();
    let was = c.wait(&id, done(2));
    let gray = crate::core::Options { color: crate::core::pipeline::ColorMode::Gray, ..Default::default() };
    let own = ids.iter().map(|s| (s.clone(), Some(gray.clone()))).collect();
    let step = c.app.lib.dress(&id, super::book::Looks { all: None, own }, Word::default()).ok().unwrap();
    c.wait(&id, |b| done(2)(b) && b.shots[1].mode == "gray");
    let times = |b: &Book| b.shots.iter().map(|s| (s.ms, s.made, s.mode.clone())).collect::<Vec<_>>();
    c.app.lib.turn(&id, true, Some(step)).ok().unwrap();
    let b = c.app.lib.snapshot(&id).ok().unwrap();
    assert!(done(2)(&b) && b.shots.iter().all(|s| s.over.is_none()) && times(&b) == times(&was), "{:?}", b.shots);
    c.app.lib.turn(&id, false, None).ok().unwrap();
    assert!(done(2)(&c.app.lib.snapshot(&id).ok().unwrap()), "made a second time");
    // Taken out before that is undone, too.
    c.app.lib.remove(&id, &ids[..1], Word::default()).ok().unwrap();
    (0..2).for_each(|_| drop(c.app.lib.turn(&id, true, None).ok().unwrap()));
    assert_eq!(times(&c.wait(&id, done(2))), times(&was));
}

/// What a lamp hides in a retake is looked up in the photo it replaced.
#[test]
fn a_retake_remembers_the_photo_before() {
    let glossy = |at: usize| {
        let (w, h) = (3000, 2250);
        let px = |i: usize| {
            let (x, y) = (i % w, i / w);
            let page = x > 560 && x < 2440 && y > 110 && y < 2140;
            let ink = page && y % 75 < 17 && x > 750 && x < 2250 && (x / 25 * 7 + y / 75 * 11) % 17 % 3 != 0;
            [if page && x.abs_diff(1500) < 100 && y.abs_diff(at) < 120 { 255 } else if ink { 40 } else if page { 215 } else { 16 }; 3]
        };
        jpeg::encode(&(0..w * h).flat_map(px).collect::<Vec<_>>(), w, h, 3, 90).unwrap()
    };
    let c = start(none());
    let id = c.book("x");
    let old = c.import(&id, &glossy(700));
    let b = c.wait(&id, done(1));
    assert!(b.shots[0].pages[0].glare && b.shots[0].under.is_empty());
    let new = c.app.lib.add(&id, &glossy(1500), Place::Of(&old), false, Duration::ZERO).ok().unwrap().id;
    let whole = |b: &Book| b.shots.iter().any(|s| s.id == new && s.status == Status::Done && !s.pages[0].glare && s.under == [old.clone()]);
    c.wait(&id, whole);
    let gray = crate::core::Options { color: crate::core::pipeline::ColorMode::Gray, ..Default::default() };
    c.app.lib.set_options(&id, &new, Some(gray)).ok().unwrap(); // made again
    c.wait(&id, |b| b.shots[0].mode == "gray" && whole(b));
    (0..2).for_each(|_| drop(c.app.lib.turn(&id, true, None).ok().unwrap()));
    c.wait(&id, |b| done(1)(b) && b.shots[0].id == old && b.shots[0].pages[0].glare);
}

/// Without a book, the first photo starts one.
#[test]
fn a_photo_without_a_book_starts_one() {
    let (f, c) = faked();
    f.q.push(Event::Photo(sheet(0)));
    let end = Instant::now() + Duration::from_secs(10);
    let id = loop {
        let id = sys::lock(&c.app.scan.state).aim.book.clone();
        if !id.is_empty() {
            break id;
        }
        assert!(Instant::now() < end);
        std::thread::sleep(Duration::from_millis(5));
    };
    c.wait(&id, done(1));
    f.q.push(Event::Photo(sheet(40)));
    c.wait(&id, done(2));
}

/// However many photos ask for a book at the same time: there is one for all of them.
#[test]
fn photos_without_a_book_share_one() {
    for gone in [false, true].repeat(10) {
        let (_f, c) = faked();
        if gone {
            sys::lock(&c.app.scan.state).aim.book = "20260101-000000-000000".into();
        }
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| assert_eq!(c.post("scanner/shoot", b"{\"book\":\"\"}").code, 200));
            }
        });
        assert!(matches!(c.get("/api/state?book=").json().get("books"), Some(Json::Arr(b)) if b.len() == 1));
    }
}

/// Pages set apart follow the settings of the book, except for what was changed on them.
#[test]
fn own_settings_follow_the_book() {
    use crate::core::{layout::PageMode, pipeline::ColorMode, Options};
    // Every one of them.
    let (old, new) = (Options::default(), Options { pages: PageMode::Single, color: ColorMode::Gray, flatten: false, fingers: false, edges: false, specks: false, swap_lr: true, rotate: 90, turn: 180, quality: 70, trim: 0.02 });
    let mut own = old.clone();
    super::book::follow(&mut own, &old, &new);
    assert!(own == new);
    let c = start(none());
    let id = c.book("x");
    let ids: Vec<String> = (0..2).map(|i| c.import(&id, &sheet(i * 40))).collect();
    c.wait(&id, done(2));
    let set = |shot: &str, color: &str, turn: u32, specks: bool| {
        let o = format!("{{\"options\":{{\"flatten\":true,\"fingers\":true,\"edges\":true,\"specks\":{specks},\"color\":\"{color}\",\"turn\":{turn},\"quality\":86,\"trim\":0.008}}}}");
        let o = look_of(shot, o);
        assert_eq!(c.post(&format!("books/{id}/options"), o.as_bytes()).code, 200);
        c.wait(&id, done(2))
    };
    let b = set(&ids[0], "color", 90, true);
    assert!(b.shots[0].over.is_some() && b.shots[1].over.is_none());
    let b = set("", "gray", 0, true);
    assert_eq!((b.shots[0].mode.as_str(), b.shots[1].mode.as_str()), ("gray", "gray"));
    assert!(b.shots[0].over.as_ref().is_some_and(|o| o.turn == 90) && b.shots[0].pages[0].w > b.shots[0].pages[0].h);
    let b = set("", "gray", 90, true); // the book now looks like that page
    assert!(b.shots.iter().all(|s| s.over.is_none()));
}

/// Settings for the whole book, or for one capture of it
fn look_of(shot: &str, o: String) -> String {
    if shot.is_empty() { o } else { format!("{{\"own\":[{{\"shot\":\"{shot}\",{}]}}", &o[1..]) }
}

/// Black and white pages have their bits beside them, and every page knows its place in the photo. A
/// look for one page of a pair, which some earlier versions had, is no more, but the book opens.
#[test]
fn pages_have_all_their_files() {
    let c = start(none());
    let id = c.book("x");
    let shot = c.import(&id, &sheet(0));
    c.wait(&id, done(1));
    let look = |color: &str| {
        c.post(&format!("books/{id}/options"), look_of(&shot, format!("{{\"options\":{{\"pages\":\"double\",\"color\":\"{color}\",\"quality\":86,\"trim\":0.008}}}}")).as_bytes());
        c.wait(&id, done(1)).shots[0].clone()
    };
    let has = |s: &Shot, i: usize, e: &str| c.app.lib.page_path(&id, &shot, s.made, i, e).exists();
    let s = look("gray");
    assert!(s.pages.len() == 2 && !has(&s, 0, ".bits"));
    let s = look("bw");
    assert!(has(&s, 0, ".bits") && has(&s, 1, ".bits"));
    let map = |i: usize| c.get(&format!("/page/{id}/{shot}/{}/{i}/map", s.made));
    assert!(map(1).code == 200 && matches!(map(1).json(), Json::Arr(v) if v.len() == 50));
    assert_eq!(map(2).code, 404);
    let e = c.post(&format!("books/{id}/export"), b"{}");
    assert!(e.code == 200 && fs::read(e.str("path")).unwrap().windows(14).any(|w| w == b"CCITTFaxDecode"));
    c.app.quit();
    let copy = copy_of(&c, &id);
    let file = copy.0.join(&id).join("book.json");
    let t = fs::read_to_string(&file).unwrap().replace("\"trim\": 0.008", "\"trim\": 0.008, \"each\": [{}, {\"color\": \"gray\", \"turn\": 90}]");
    fs::write(&file, t).unwrap();
    let c = start_in(copy, none());
    let b = c.wait(&id, done(1));
    assert!(b.shots[0].pages.len() == 2 && b.shots[0].pages.iter().all(|p| p.h > p.w));
}

/// What was taken out is still in the book after a restart, and goes back to its place whatever
/// came in since.
#[test]
fn removed_pages_wait_to_be_put_back() {
    let d = Dir::new();
    let l = Library::open(&d.0, Arc::default(), None).unwrap();
    let id = l.create("x").ok().unwrap().id;
    let add = |x: usize| l.add(&id, &sheet(x), Place::End, true, Duration::ZERO).ok().unwrap().id;
    let s: Vec<String> = (0..5).map(|i| add(i * 40)).collect();
    l.remove(&id, &s[1..3], Word::default()).ok().unwrap();
    let new = add(240);
    l.close();
    drop(l);
    let l = Library::open(&d.0, Arc::default(), None).unwrap();
    let now = || l.snapshot(&id).ok().unwrap();
    assert_eq!(there(&now()), [&s[0], &s[3], &s[4], &new].map(String::clone));
    l.restore(&id, &s[2..3], Word::default()).ok().unwrap();
    l.restore(&id, &s[1..2], Word::default()).ok().unwrap();
    assert_eq!(there(&now()), [&s[0], &s[1], &s[2], &s[3], &s[4], &new].map(String::clone));
    l.close();
}

/// Earlier versions kept what was taken out in a list of its own, with its place in the whole order.
/// The first of them noted only its neighbours: such a photo goes where its time puts it.
#[test]
fn removed_pages_of_earlier_versions_have_a_place() {
    let mut b = Book::new("20260102-115028-a1b2c3", "x".into(), "2026-01-02T11:50:28.0+00:00".into(), Default::default());
    for i in 0..5 {
        b.enter(Shot::new(format!("20260102-11503{i}-000001"), b.created.clone(), 300.0, false), Place::End);
    }
    let all: Vec<String> = b.shots.iter().map(|s| s.id.clone()).collect();
    b.take_out(&[all[1].clone(), all[2].clone(), all[4].clone()], false);
    let text = b.write().write(true);
    let ids = |b: &Book| (b.shots.iter().map(|s| s.id.clone()).collect::<Vec<_>>(), b.shots.iter().map(|s| s.gone.is_some()).collect::<Vec<_>>());
    let want = (all, vec![false, true, true, false, true]);
    assert_eq!(text.matches("\"at\":").count(), 3);
    assert_eq!(ids(&Book::read(text.as_bytes()).unwrap()), want);
    let old = text.replace("\"at\":", "\"after\": \"x\", \"was\":");
    for b in [Book::read(old.as_bytes()).unwrap(), Book::salvage(old.as_bytes(), "", b.created.clone(), String::new())] {
        assert_eq!(ids(&b), want);
        assert_eq!(ids(&Book::read(b.write().write(true).as_bytes()).unwrap()), want);
    }
}

/// The versions before that noted `at` among those still in the book, and what was beside it. Whatever
/// was taken out, in whichever order: it has its old place again.
#[test]
fn removed_pages_go_back_beside_what_was_there() {
    let id = |c: char| format!("20260102-11503{}-000001", 9 - (c as u8 - b'a')); // the names tell another order
    let whole = |s: &str| {
        let mut b = Book::new("20260102-115028-a1b2c3", "x".into(), "2026-01-02T11:50:28.0+00:00".into(), Default::default());
        s.chars().for_each(|c| drop(b.enter(Shot::new(id(c), b.created.clone(), 300.0, false), Place::End)));
        b
    };
    let shots = |s: &str| if let Some(Json::Arr(v)) = whole(s).write().get("shots") { v.clone() } else { Vec::new() };
    let mut ways = vec![(String::from("abcde"), Vec::<Json>::new())];
    let mut n = 0;
    while let Some((there, removed)) = ways.pop() {
        let Json::Obj(mut j) = whole(&there).write() else { panic!() };
        j.push(("removed".into(), Json::Arr(removed.clone())));
        let r = Book::read(Json::Obj(j).write(false).as_bytes()).unwrap();
        assert_eq!(r.shots.iter().map(|s| s.id.clone()).collect::<Vec<_>>(), "abcde".chars().map(id).collect::<Vec<_>>(), "{there} is left");
        assert_eq!(r.there().count(), there.len());
        n += 1;
        for (at, c) in there.char_indices() {
            let beside = |i: Option<usize>| i.and_then(|i| there.chars().nth(i)).map_or(String::new(), id);
            let one = obj([("at", at.into()), ("after", beside(at.checked_sub(1)).as_str().into()), ("before", beside(Some(at + 1)).as_str().into()), ("shot", shots(&c.to_string())[0].clone())]);
            ways.push((there.replace(c, ""), removed.iter().cloned().chain([one]).collect()));
        }
    }
    assert_eq!(n, 1 + 5 + 20 + 60 + 120 + 120);
}

/// Pages that can be made again keep nothing off the disk that cannot, in whichever book they are.
#[test]
fn what_can_be_made_again_gives_way() {
    let d = Dir::new();
    let l = Library::read(&d.0, Arc::default(), None).unwrap();
    let [id, other] = ["x", "y"].map(|t| l.create(t).ok().unwrap().id);
    let s = l.add(&other, &sheet(0), Place::End, true, Duration::ZERO).ok().unwrap().id;
    let old = l.page_path(&other, &s, 5, 0, ".jpg");
    let full = |all: bool, f: &dyn Fn() -> bool| {
        fs::write(&old, b"an earlier look").unwrap();
        fault::plan(Some((0, if all { Kind::Full } else { Kind::Once })));
        let ok = f();
        fault::over();
        assert!(!old.exists(), "it is still there");
        assert_eq!(ok, !all);
    };
    for all in [true, false] {
        full(all, &|| l.add(&id, &sheet(40), Place::End, true, Duration::ZERO).is_ok());
        full(all, &|| l.rename(&id, "z", Word::default()).is_ok() && !l.unsaved());
    }
    assert_eq!(l.snapshot(&id).ok().unwrap().shots.len(), 1);
}

/// A book may be thrown away while photos for it wait for room. They go to one new book, together.
#[test]
fn photos_that_wait_stay_together() {
    use std::os::unix::fs::PermissionsExt;
    let (f, c) = faked();
    let id = c.book("x");
    c.app.scan.aim(|a| a.open(&id));
    let raw = c.dir.0.join(&id).join("raw");
    fs::set_permissions(&raw, fs::Permissions::from_mode(0o555)).unwrap();
    let waiting = || sys::lock(&c.app.scan.state).unsaved.len();
    for n in 0..2 {
        f.q.push(Event::Photo(sheet(n * 40)));
        until("it does not wait", || waiting() == n + 1);
    }
    c.app.lib.discard(&id, false).ok().unwrap();
    c.app.scan.forget(&id);
    for _ in 0..5 {
        fault::plan(Some((2, Kind::Full))); // room for a small file, but not for a photo
        c.app.scan.waiting();
        fault::over();
    }
    assert!(c.app.lib.list().len() <= 1, "{} books", c.app.lib.list().len());
    until("they still wait", || c.app.scan.waiting() == 0);
    fs::set_permissions(&raw, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(c.app.lib.list().iter().map(|b| c.app.lib.snapshot(&b.id).ok().unwrap().shots.len()).collect::<Vec<_>>(), [2]);
}

/// How a photo looks is found fine for that photo, also where another one takes its place at the
/// same time. What is left out, and jumps of the numbers, belong to the page.
#[test]
fn a_retake_is_not_fine_before_it_was_seen() {
    let d = Dir::new();
    let l = Library::read(&d.0, Arc::default(), None).unwrap();
    let id = l.create("x").ok().unwrap().id;
    let a = l.add(&id, &sheet(0), Place::End, true, Duration::ZERO).ok().unwrap().id;
    l.add(&id, &sheet(40), Place::Of(&a), true, Duration::ZERO).ok().unwrap();
    l.mark(&id, &[(a.clone(), "L".into())], true, &[(a.clone(), "L blurred".into()), (a, "13>20".into())], Word::default()).ok().unwrap();
    let b = l.snapshot(&id).ok().unwrap();
    assert_eq!((&b.shots[0].fine[..], &b.shots[0].out[..]), (&["13>20".to_string()][..], &["L".to_string()][..]));
}

/// Whichever file of a page is lost, the page is made again.
#[test]
fn a_page_with_a_file_lost_is_made_again() {
    let c = start(none());
    let id = c.book("x");
    c.import(&id, &sheet(0));
    let b = c.wait(&id, done(1));
    c.app.quit();
    for ext in [".jpg", ".thumb.jpg", ".map"] {
        for gone in [true, false] {
            let d = copy_of(&c, &id);
            let l = Library::read(&d.0, Arc::default(), None).unwrap();
            let at = |l: &Library| l.snapshot(&id).ok().unwrap().shots[0].status;
            assert_eq!(at(&l), Status::Done);
            let p = l.page_path(&id, &b.shots[0].id, b.shots[0].made, 0, ext);
            drop(l);
            if gone { fs::remove_file(&p) } else { fs::write(&p, b"") }.unwrap();
            assert_eq!(at(&Library::read(&d.0, Arc::default(), None).unwrap()), Status::Queued, "without {ext}");
        }
    }
}

/// Somebody who asks for a retake while a photo is still on its way gets both.
#[test]
fn a_photo_on_its_way_does_not_end_a_retake() {
    let (f, c) = faked();
    let id = c.book("x");
    let old = c.import(&id, &sheet(0));
    c.wait(&id, done(1));
    let target = |replace: &str| assert_eq!(c.post("scanner/target", format!("{{\"book\":\"{id}\",\"replace\":\"{replace}\"}}").as_bytes()).code, 200);
    sys::lock(&c.app.scan.state).pending = Some(photo_for(&id, ""));
    target(&old);
    f.q.push(Event::Photo(sheet(40)));
    let b = c.wait(&id, done(2));
    assert_eq!((b.shots[0].id.as_str(), sys::lock(&c.app.scan.state).aim.retake.as_str()), (old.as_str(), old.as_str()));
    f.q.push(Event::Photo(sheet(80)));
    let b = c.wait(&id, |b| done(2)(b) && b.shots[0].id != old);
    assert!(b.shots[0].under == [old] && sys::lock(&c.app.scan.state).aim.retake.is_empty());
}

/// After a break in the connection the page that was captured last is known again.
#[test]
fn a_new_connection_does_not_repeat_a_page() {
    let (a, b, mut now) = (sheet(0), sheet(300), Instant::now());
    let mut d = TurnDetector::default();
    assert_eq!(play(&mut d, &mut now, &a, 20), 1);
    let mut d = d.anew();
    assert_eq!(play(&mut d, &mut now, &a, 20), 0, "the same page twice");
    assert_eq!(play(&mut d.anew(), &mut now, &b, 20), 1, "a page turned meanwhile");
}

/// What the user decided about a page stays, and nobody is warned twice.
#[test]
fn a_warning_can_be_dismissed() {
    let c = start(none());
    let id = c.book("x");
    let (half, w, h) = jpeg::decode(&sheet(0), 2).unwrap();
    let s = c.import(&id, &jpeg::encode(&half, w, h, 3, 90).unwrap());
    c.wait(&id, done(1));
    let mark = |k: &str, what: &str, more: &str| c.post(&format!("books/{id}/mark"), &list(k, &[format!("{s}/{what}")], more)).code;
    let page = |b: &Book| (b.shots[0].pages[0].fine, b.shots[0].pages[0].hidden);
    // This photo is small. As long as nobody has said that this is fine, nothing else will do.
    for f in ["13>20", "S blurred", "S covered", "S cut", "S glare"] {
        assert_eq!((mark("fine", f, ""), page(&c.app.lib.snapshot(&id).ok().unwrap())), (200, (false, false)), "{f}");
    }
    assert_eq!(mark("fine", "S tiny", ""), 200);
    assert_eq!(page(&c.app.lib.snapshot(&id).ok().unwrap()), (true, false));
    c.app.lib.set_options(&id, "", Some(crate::core::Options { specks: false, ..Default::default() })).ok().unwrap();
    assert!(page(&c.wait(&id, |b| done(1)(b))).0, "forgotten when the page was made again");
    assert_eq!(mark("pages", "S", ",\"hidden\":true"), 200);
    let b = c.app.lib.snapshot(&id).ok().unwrap();
    assert_eq!((page(&b), b.shots[0].fine.join(",")), ((true, true), "13>20,L blurred,L covered,L cut,L glare,L tiny,R blurred,R covered,R cut,R glare,R tiny".into()));
    // It can be undone, and there is nothing else that can be fine.
    (0..3).for_each(|_| assert_eq!(c.post(&format!("books/{id}/undo"), b"{}").code, 200));
    assert_eq!(page(&c.wait(&id, done(1))), (false, false));
    assert_eq!([mark("fine", "S", ""), mark("fine", "M tiny", ""), mark("fine", "S odd", ""), mark("fine", "1>", ""), mark("fine", "a>2", "")], [400; 5]);
    assert_eq!(c.post(&format!("books/{id}/mark"), &list("fine", &["nothing/S tiny".into()], "")).code, 404);
}

/// The list of books shows covers; a book that goes to the trash leaves it.
#[test]
fn books_have_covers_and_can_be_thrown_away() {
    let c = start(none());
    let (id, empty) = (c.book("x"), c.book("y"));
    let s = c.import(&id, &sheet(0));
    let made = c.wait(&id, done(1)).shots[0].made;
    let books = || match c.get("/api/state").json().get("books") {
        Some(Json::Arr(v)) => v.clone(),
        v => panic!("{v:?}"),
    };
    let find = |id: &str| books().into_iter().find(|b| b.get("id") == Some(&id.into())).unwrap();
    assert_eq!(find(&id).get("cover"), Some(&format!("{id}/{s}/{made}/0").as_str().into()));
    assert_eq!(c.get(&format!("/page/{id}/{s}/{made}/0/thumb")).code, 200);
    assert!(!matches!(find(&empty).get("cover"), Some(Json::Str(s)) if !s.is_empty()));
    assert_eq!(c.post(&format!("books/{id}/folder"), b"{}").code, 200);
    let post = |what: &str| c.post(&format!("books/{id}/{what}"), b"{}").code;
    c.app.scan.aim(|a| {
        a.open(&id);
        a.switch(true);
    });
    assert_eq!((post("trash"), post("trash"), books().len()), (200, 404, 1));
    // The scanner lets go of it, and until the app ends it can come back whole.
    assert!(sys::lock(&c.app.scan.state).aim.book.is_empty() && !sys::lock(&c.app.scan.state).aim.auto);
    assert_eq!((post("untrash"), post("untrash")), (200, 404));
    assert_eq!(c.wait(&id, done(1)).shots[0].made, made);
    assert_eq!(post("trash"), 200);
    c.app.quit();
    let bin = c.dir.0.join(&id).with_extension("trash");
    assert!(!c.dir.0.join(&id).exists() && bin.join("raw").join(format!("{s}.jpg")).exists() && !bin.join(".trash").exists());
}

/// Only the file exported last can be shown or opened.
#[test]
fn the_exported_file_can_be_shown() {
    let c = start(none());
    let id = c.book("x");
    c.import(&id, &sheet(0));
    c.wait(&id, done(1));
    let go = |what: &str| c.post(&format!("exported/{what}"), b"{}").code;
    assert_eq!((go("show"), go("open")), (404, 404));
    assert_eq!(c.post(&format!("books/{id}/export"), b"{}").code, 200);
    assert_eq!((go("show"), go("open"), go("delete")), (200, 200, 404));
}

/// Exports go where somebody wants them. What is there already stays as it is, whatever it is called,
/// and also what comes there while the export runs.
#[test]
fn exports_go_into_the_folder_that_was_chosen() {
    let c = start(none());
    let id = c.book("x");
    c.import(&id, &sheet(0));
    c.wait(&id, done(1));
    let place = || PathBuf::from(c.get("/api/state").json().get("exports").and_then(|e| e.get("dir")).and_then(Json::as_str).unwrap().to_string());
    assert_eq!(place(), c.dir.0.join("exports"));
    // Only the panel says where, not whoever can send requests.
    assert_eq!(c.post("settings", b"{\"exports\":\"/tmp\"}").code, 400);
    for _ in 0..2 {
        assert_eq!(c.post("exports/choose", b"{}").code, 200); // the second time it is cancelled
        assert_eq!(place(), c.dir.0.join("mine"));
    }
    assert!(!String::from_utf8_lossy(&c.get("/").body).contains("mine"), "the path went into the page");
    let theirs = ["x.pdf", "x.pdf.tmp", "x (3).pdf", "other.tmp"].map(|n| c.dir.0.join("mine").join(n));
    for p in &theirs {
        fs::write(p, "theirs").unwrap();
    }
    std::os::unix::fs::symlink("/nowhere", c.dir.0.join("mine/x (4).pdf")).unwrap();
    let export = |what: &str| c.post(&format!("books/{id}/export"), what.as_bytes());
    let made: Vec<_> = (0..2).map(|_| export("{}").str("path")).chain([export("{\"pictures\":true}").str("path")]).map(|p| p[p.rfind('/').unwrap() + 1..].to_string()).collect();
    assert_eq!(made, ["x (2).pdf", "x (5).pdf", "x"]);
    assert!(theirs.iter().all(|p| fs::read(p).unwrap() == b"theirs") && fs::read_link(c.dir.0.join("mine/x (4).pdf")).is_ok(), "written over");
    assert_eq!(fs::read_dir(c.dir.0.join("mine")).unwrap().count(), 8, "something was left behind");
    // It is known the next time, and nothing in it is swept away.
    c.app.quit();
    let d = start_in(copy_all(&c), none());
    assert!(theirs.iter().all(|p| p.exists()));
    assert_eq!(d.get("/api/state").json().get("exports").and_then(|e| e.get("dir")).and_then(Json::as_str), c.dir.0.join("mine").to_str());
    // One that is away, as with its disk, is not made anew.
    fs::rename(c.dir.0.join("mine"), c.dir.0.join("away")).unwrap();
    assert_eq!(d.post(&format!("books/{id}/export"), b"{}").str("error"), msg::NO_FOLDER);
    assert!(!c.dir.0.join("mine").exists());
    // Then another one can be chosen, beginning in our own.
    assert_eq!(d.post("exports/choose", b"{}").code, 200);
    assert_eq!(d.get("/api/state").json().get("exports").and_then(|e| e.get("dir")).and_then(Json::as_str), d.dir.0.join("mine").to_str());
}

/// A copy of the whole library
fn copy_all(c: &Client) -> Dir {
    let d = Dir::new();
    for e in fs::read_dir(&c.dir.0).unwrap().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')) {
        assert!(std::process::Command::new("cp").arg("-R").arg(e.path()).arg(&d.0).status().unwrap().success());
    }
    d
}

/// A copy of one book, in a library of its own.
fn copy_of(c: &Client, id: &str) -> Dir {
    let d = Dir::new();
    assert!(std::process::Command::new("cp").arg("-R").arg(c.dir.0.join(id)).arg(&d.0).status().unwrap().success());
    d
}
fn until(what: &str, ok: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !ok() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A book that is thrown away while its pages are made leaves nothing behind that is told to be
/// wrong, and they are made once it is brought back.
#[test]
fn a_book_may_go_while_its_pages_are_made() {
    let c = start(none());
    for wait in [0, 5, 20, 60, 120] {
        let id = c.book("x");
        for i in 0..4 {
            c.import(&id, &sheet(i * 40));
        }
        std::thread::sleep(Duration::from_millis(wait));
        c.app.lib.discard(&id, false).ok().unwrap();
        until("somebody still works", || {
            assert_eq!(c.app.lib.trouble(), None);
            c.app.lib.at_rest()
        });
        c.app.lib.unbin(&id).ok().unwrap();
        c.wait(&id, done(4));
    }
}

/// Pages that cannot be made again stay as they were.
#[test]
fn finished_pages_outlive_a_failure() {
    let c = start(none());
    let id = c.book("x");
    let s = c.import(&id, &sheet(0));
    let made = c.wait(&id, done(1)).shots[0].made;
    c.app.quit();
    let copy = copy_of(&c, &id);
    let dir = copy.0.join(&id);
    let old = fs::read(dir.join("pages").join(format!("{s}_r{made}_0.jpg"))).unwrap();
    fs::remove_file(dir.join("raw").join(format!("{s}.jpg"))).unwrap();
    fs::write(dir.join("raw/left.jpg.tmp"), b"half").unwrap();
    let t = fs::read_to_string(dir.join("book.json")).unwrap();
    fs::write(dir.join("book.json"), t.replace(&format!("\"engine\": {ENGINE}"), "\"engine\": 1").replace(&made.to_string(), "7")).unwrap();
    for e in ["jpg", "thumb.jpg", "map"] {
        fs::rename(dir.join("pages").join(format!("{s}_r{made}_0.{e}")), dir.join("pages").join(format!("{s}_r7_0.{e}"))).unwrap();
    }
    fs::remove_file(dir.join("pages").join(format!("{s}_r{made}_.json"))).unwrap();
    let c = start_in(copy, none());
    let b = c.wait(&id, |b| b.shots[0].status == Status::Done);
    assert_eq!((b.shots[0].rev, b.shots[0].made, b.shots[0].pages.len()), (made, 7, 1));
    assert!(!b.shots[0].error.is_empty() && !dir.join("raw/left.jpg.tmp").exists());
    assert_eq!(c.get(&format!("/page/{id}/{s}/7/0/full")).body, old);
    assert_eq!(c.post(&format!("books/{id}/export"), b"{}").code, 200);
}

/// A photo for which the disk has no room waits in memory, with its laser image, and automatic
/// capture stops. One for a book that is gone starts another.
#[test]
fn a_photo_without_room_waits() {
    use std::os::unix::fs::PermissionsExt;
    let (f, c) = faked();
    let id = c.book("x");
    f.q.push(Event::Calib(b"calibration".to_vec()));
    c.app.scan.aim(|a| {
        a.open(&id);
        a.switch(true);
    });
    let raw = c.dir.0.join(&id).join("raw");
    let allow = |m| fs::set_permissions(&raw, fs::Permissions::from_mode(m)).unwrap();
    allow(0o555);
    if fs::write(raw.join("x"), b"").is_ok() {
        return; // root may write anywhere
    }
    let waiting = || sys::lock(&c.app.scan.state).unsaved.len();
    f.q.push(Event::Photo(sheet(0)));
    f.q.push(Event::Laser(sheet(0)));
    f.q.push(Event::Photo(sheet(40)));
    until("not kept", || waiting() == 2);
    {
        let s = sys::lock(&c.app.scan.state);
        assert!(!s.aim.auto && !s.error.is_empty());
    }
    allow(0o755);
    let b = c.wait(&id, done(2));
    until("still waiting", || waiting() == 0);
    assert!(b.shots[0].laser && !b.shots[1].laser && sys::lock(&c.app.scan.state).error.is_empty());
    assert_eq!(fs::read(raw.join(format!("{}.jpg", b.shots[0].id))).unwrap(), sheet(0));

    c.app.lib.discard(&id, false).ok().unwrap(); // behind the scanner's back
    f.q.push(Event::Photo(sheet(80)));
    until("no new book", || c.app.lib.list().iter().any(|b| b.id != id && b.pages == 1));
}

/// Whatever becomes of book.json, a capture and its laser image are on disk.
#[test]
fn a_changed_book_costs_no_capture() {
    let (f, c) = faked();
    let id = c.book("x");
    let p = c.dir.0.join(&id).join("book.json");
    let t = fs::read(&p).unwrap();
    fs::write(&p, &t).unwrap(); // touched, but the same
    assert_eq!(c.post(&format!("books/{id}/title"), b"{\"title\":\"y\"}").code, 200);
    fs::write(&p, [&t[..], b"\n"].concat()).unwrap();
    c.app.scan.aim(|a| {
        a.open(&id);
        a.switch(true);
    });
    f.q.push(Event::Photo(sheet(0)));
    f.q.push(Event::Laser(sheet(0)));
    let files = || fs::read_dir(c.dir.0.join(&id).join("raw")).unwrap().count();
    until("not on disk", || files() == 2);
    assert!(!sys::lock(&c.app.scan.state).aim.auto && sys::lock(&c.app.scan.state).error == msg::CHANGED);
    c.app.quit();
    let c = start_in(copy_of(&c, &id), none());
    assert!(c.wait(&id, done(1)).shots[0].laser);
}

/// A book whose book.json is gone comes back by itself, one with a damaged file when asked to.
#[test]
fn books_are_rebuilt_from_their_photos() {
    let c = start(none());
    let id = c.book("Title");
    for i in 0..2 {
        c.import(&id, &sheet(i * 40));
    }
    let b = c.wait(&id, done(2));
    c.app.quit();
    let copy = copy_of(&c, &id);
    fs::remove_file(copy.0.join(&id).join("book.json")).unwrap();
    let d = start_in(copy, none());
    assert_eq!(d.wait(&id, done(2)).shots[1].id, b.shots[1].id);

    let copy = copy_of(&c, &id);
    let file = copy.0.join(&id).join("book.json");
    let bad = fs::read_to_string(&file).unwrap().replacen(&b.shots[0].added, "yesterday", 1);
    fs::write(&file, &bad).unwrap();
    let d = start_in(copy, none());
    assert!(d.app.lib.snapshot(&id).is_err());
    assert_eq!(d.post(&format!("books/{id}/rescue"), b"{}").code, 200);
    let n = d.wait(&id, done(2));
    assert_eq!((n.title.as_str(), n.shots[1].made, d.app.lib.broken().len()), ("Title", b.shots[1].made, 0));
    assert_eq!(fs::read_to_string(d.dir.0.join(&id).join("book.damaged-1.json")).unwrap(), bad);
    assert_eq!(d.post(&format!("books/{id}/rescue"), b"{}").code, 404);
}

/// A program that reads text but never answers.
fn stuck(dir: &Dir) -> reader::Setup {
    use std::os::unix::fs::PermissionsExt;
    let program = dir.0.join("stuck.sh");
    fs::write(&program, "#!/bin/sh\necho '{}'\nexec sleep 300\n").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    reader::Setup { program, models: dir.0.clone() }
}

/// One export runs at a time. It can be stopped, also by quitting, and then leaves nothing.
#[test]
fn an_export_can_be_stopped() {
    let tools = Dir::new();
    let c = start_reading(Dir::new(), none(), Some(stuck(&tools)));
    let id = c.book("x");
    c.import(&id, &sheet(0));
    c.wait(&id, done(1));
    let export = || c.post(&format!("books/{id}/export"), b"{}");
    let left = || fs::read_dir(c.dir.0.join("exports")).map_or(0, |d| d.count());
    let running = || matches!(c.get(&format!("/api/state?book={id}")).json().get("exporting"), Some(Json::Obj(_)));
    std::thread::scope(|t| {
        let first = t.spawn(export);
        until("not running", running);
        assert_eq!(export().str("error"), msg::EXPORTING);
        assert_eq!(c.post("exporting/stop", b"{}").code, 200);
        assert_eq!(first.join().unwrap().str("error"), msg::STOPPED);
        assert!(!running() && left() == 0);
        let second = t.spawn(export);
        until("not running", running);
        let t = Instant::now();
        c.app.quit();
        assert!(t.elapsed() < Duration::from_secs(5), "quitting took {:?}", t.elapsed());
        assert_eq!(second.join().unwrap().str("error"), msg::STOPPED);
    });
    assert_eq!(left(), 0);
}

/// Pages may change while they are exported: the file gets them as they were, also where the disk
/// is full and what is not needed has to go.
#[test]
fn an_export_keeps_the_pages_it_began_with() {
    let tools = Dir::new();
    let c = start_reading(Dir::new(), none(), Some(stuck(&tools)));
    let id = c.book("x");
    let ids: Vec<String> = (0..2).map(|i| c.import(&id, &sheet(i * 40))).collect();
    let b = c.wait(&id, done(2));
    let file = |b: &Book, k: usize| c.app.lib.page_path(&id, &ids[k], b.shots[k].made, 0, ".jpg");
    std::thread::scope(|t| {
        let first = t.spawn(|| c.post(&format!("books/{id}/export"), b"{}"));
        until("not running", || c.app.lib.exporting().is_some());
        c.post(&format!("books/{id}/options"), look_of(&ids[0], "{\"options\":{\"color\":\"gray\",\"quality\":86}}".into()).as_bytes());
        c.post(&format!("books/{id}/remove"), &list("shots", &ids[1..2], ""));
        c.wait(&id, |b| done(1)(b) && b.shots[0].mode == "gray");
        c.app.lib.make_room();
        assert!((0..2).all(|k| file(&b, k).exists()), "taken away from the export");
        c.post("exporting/stop", b"{}");
        assert_eq!(first.join().unwrap().str("error"), msg::STOPPED);
    });
    until("what nobody needs stays", || {
        c.app.lib.make_room(); // the photo may still be in work
        !file(&b, 0).exists()
    });
    assert!(file(&c.app.lib.snapshot(&id).ok().unwrap(), 0).exists());
}

/// Pages also come as pictures, under a name of one's own.
#[test]
fn pages_are_exported_as_pictures() {
    let c = start(none());
    let id = c.book("x");
    for i in 0..3 {
        c.import(&id, &sheet(i * 40));
    }
    let b = c.wait(&id, done(3));
    let e = c.post(&format!("books/{id}/export"), "{\"pictures\":true,\"name\":\"書/1\"}".as_bytes());
    let dir = PathBuf::from(e.str("path"));
    assert!(dir.ends_with("exports/書-1") && e.json().get("pages") == Some(&Json::Num("3".into())));
    let mut names: Vec<_> = fs::read_dir(&dir).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    names.sort();
    assert_eq!(names, ["001.jpg", "002.jpg", "003.jpg"]);
    // The picture is that of the page, and says how large it is.
    let (out, page) = (fs::read(dir.join("002.jpg")).unwrap(), fs::read(c.app.lib.page_path(&id, &b.shots[1].id, b.shots[1].made, 0, ".jpg")).unwrap());
    let dpi = 300u16.to_be_bytes(); // nobody knows better
    assert_eq!((&out[..13], &out[18..]), (&page[..13], &page[18..]));
    assert_eq!(out[13..18], [1, dpi[0], dpi[1], dpi[0], dpi[1]]);
    let again = c.post(&format!("books/{id}/export"), "{\"name\":\"書/1\"}".as_bytes());
    assert!(again.str("path").ends_with("/書-1.pdf"));
}

/// Photos that do not say how large the paper is come from any camera, in any size. Their pages are
/// as large as one another in the PDF, and as those the scanner knows, if there are some. The file
/// a photo comes from is known as long as the photo is.
#[test]
fn pages_are_as_large_whatever_camera_took_them() {
    let c = start(none());
    let small = |k: usize| { let (pix, w, h) = jpeg::decode(&sheet(0), k).unwrap(); jpeg::encode(&pix, w, h, 3, 90).unwrap() };
    for sizes in [vec![1, 2, 1], vec![2, 1, 4], vec![2, 2, 1, 4, 1]] {
        let id = c.book("x");
        for (i, k) in sizes.iter().enumerate() {
            c.post(&format!("books/{id}/import?name=%E9%A0%81%20{i}.jpg"), &small(*k));
        }
        let b = c.wait(&id, done(sizes.len()));
        assert!(b.shots.iter().enumerate().all(|(i, s)| s.name == format!("頁 {i}.jpg")), "{:?}", b.shots);
        let p = fs::read(c.post(&format!("books/{id}/export"), b"{}").str("path")).unwrap();
        let boxes: Vec<Vec<f64>> = String::from_utf8_lossy(&p).split("/MediaBox").skip(1).map(|t| t[t.find('[').unwrap() + 1..t.find(']').unwrap()].split_whitespace().map(|v| v.parse().unwrap()).collect()).collect();
        assert_eq!(boxes.len(), sizes.len());
        assert!(boxes.iter().all(|m| (m[2] / boxes[0][2] - 1.0).abs() < 0.03 && (m[3] / boxes[0][3] - 1.0).abs() < 0.01), "{sizes:?}: {boxes:?}");
    }
}

/// A page forgotten the first time goes where it belongs, the next one to the end, and a page
/// that was left out of the export stays so when it is taken again.
#[test]
fn captures_go_where_they_belong() {
    let (f, c) = faked();
    let id = c.book("x");
    let ids: Vec<String> = (0..3).map(|i| c.import(&id, &sheet(i * 40))).collect();
    c.wait(&id, done(3));
    let order = || there(&c.app.lib.snapshot(&id).ok().unwrap());
    c.app.scan.aim(|a| {
        a.open(&id);
        a.place("", &ids[1]);
    });
    for n in 4..6 {
        f.q.push(Event::Photo(sheet(n * 20)));
        c.wait(&id, done(n));
    }
    let now = order();
    assert_eq!((&now[0], &now[2], &now[3]), (&ids[0], &ids[1], &ids[2]));

    assert_eq!(c.post(&format!("books/{id}/mark"), &list("pages", &[format!("{}/S", ids[1])], ",\"hidden\":true")).code, 200);
    c.app.scan.aim(|a| a.place(&ids[1], ""));
    f.q.push(Event::Photo(sheet(7)));
    let b = c.wait(&id, |b| done(5)(b) && b.shots[2].id != ids[1]);
    assert!(b.shots[2].pages[0].hidden && b.shots[2].under == [ids[1].clone()]);
    // The place is found by the one that was there, too.
    c.app.scan.aim(|a| a.place("", &ids[1]));
    f.q.push(Event::Photo(sheet(9)));
    assert_eq!(c.wait(&id, done(6)).shots[3].id, b.shots[2].id);
}

/// The shutter pressed twice in a hurry takes one photo.
#[test]
fn a_second_press_is_the_same_photo() {
    #[derive(Default)]
    struct Slow(Queue, std::sync::atomic::AtomicUsize);
    impl Source for Slow {
        fn events(&self) -> &Queue {
            &self.0
        }
        fn shoot(&self) -> Result<(), String> {
            self.1.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(())
        }
        fn light(&self, _: i64) -> Result<(), String> {
            Ok(())
        }
        fn close(&self) {
            self.0.close();
        }
    }
    let f = Arc::new(Slow::default());
    let s: Arc<dyn Source> = f.clone();
    let c = start(Arc::new(move || Ok(s.clone())));
    c.post("scanner/connect", b"{}");
    let id = c.book("x");
    until("not connected", || sys::lock(&c.app.scan.state).link == super::scanner::Link::On);
    let press = || c.post("scanner/shoot", obj([("book", id.as_str().into())]).write(false).as_bytes()).code;
    let taken = || f.1.load(std::sync::atomic::Ordering::SeqCst);
    assert_eq!((press(), press(), taken()), (200, 200, 1));
    f.0.push(Event::Photo(sheet(0)));
    c.wait(&id, done(1));
    assert_eq!((press(), taken()), (200, 2));
}

/// Idle connections of others do not keep the interface out.
#[test]
fn strangers_do_not_block_the_way() {
    let c = start(none());
    let idle: Vec<TcpStream> = (0..120).map(|_| TcpStream::connect(&c.host).unwrap()).collect();
    for mut s in &idle[60..] {
        let _ = s.write_all(b"G");
    }
    for _ in 0..5 {
        assert_eq!(c.get("/api/state").code, 200);
    }
    // One that sends a letter now and then is not listened to for long.
    let mut slow = TcpStream::connect(&c.host).unwrap();
    slow.set_read_timeout(Some(Duration::from_millis(1))).unwrap();
    let t = Instant::now();
    let mut b = [0];
    while !matches!(slow.read(&mut b), Ok(0)) {
        assert!(t.elapsed() < Duration::from_secs(12), "still open");
        if slow.write_all(b"G").is_err() {
            break;
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// The page that opens the interface is for this user's eyes only, and goes when the app does.
#[test]
fn the_entrance_is_private() {
    use std::os::unix::fs::PermissionsExt;
    let c = start(none());
    let p = c.app.entrance().unwrap();
    assert_eq!(p.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    assert!(fs::read_to_string(&p).unwrap().contains(&c.app.url()));
    c.app.quit();
    assert!(!p.exists());
}

/// Photos from a telephone say how it was held.
#[test]
fn photos_stand_upright() {
    let photo = sheet(0);
    let with = |little: bool, o: u16| {
        let two = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let four = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let mut e = b"Exif\0\0".to_vec();
        e.extend(if little { b"II" } else { b"MM" });
        e.extend(two(42));
        e.extend(four(8));
        e.extend(two(2));
        for (tag, v) in [(0x10f, 7), (0x112, o)] {
            e.extend(two(tag));
            e.extend(two(3));
            e.extend(four(1));
            e.extend(two(v));
            e.extend(two(0));
        }
        let mut b = photo[..2].to_vec();
        b.extend([0xff, 0xe1]);
        b.extend((e.len() as u16 + 2).to_be_bytes());
        b.extend(e);
        b.extend(&photo[2..]);
        b
    };
    use crate::jpeg::turned;
    assert_eq!([1, 3, 6, 8].map(|o| turned(&with(true, o))), [0, 180, 90, 270]);
    assert_eq!((turned(&with(false, 6)), turned(&photo), turned(&photo[..5]), turned(b"")), (90, 0, 0, 0));
    let cut = with(true, 6);
    for n in 0..200 {
        turned(&cut[..n]);
    }
    let c = start(none());
    let id = c.book("x");
    c.import(&id, &photo);
    c.import(&id, &with(true, 6));
    let b = c.wait(&id, done(2));
    let (p, q) = (&b.shots[0].pages[0], &b.shots[1].pages[0]);
    assert!((p.w - q.h).abs() < 12 && (p.h - q.w).abs() < 12, "{}x{} {}x{}", p.w, p.h, q.w, q.h);
}

/// Many changes at once share their saves, and none of them is lost on the way to the disk.
#[test]
fn changes_made_at_once_are_all_saved() {
    let d = Dir::new();
    let l = Library::open(&d.0, Arc::default(), None).unwrap();
    let id = l.create("x").ok().unwrap().id;
    let ids: Vec<String> = std::thread::scope(|s| {
        let all: Vec<_> = (0..8).map(|t| {
            let (l, id) = (&l, &id);
            s.spawn(move || {
                (0..3).map(|_| {
                    let new = l.add(id, &sheet(t), Place::End, false, Duration::ZERO).ok().unwrap();
                    assert!(new.saved.is_ok());
                    // What it returns from is on the disk.
                    let text = fs::read_to_string(l.dir(id).join("book.json")).unwrap();
                    assert!(text.contains(&new.id), "returned before it was saved");
                    new.id
                }).collect::<Vec<_>>()
            })
        }).collect();
        all.into_iter().flat_map(|t| t.join().unwrap()).collect()
    });
    l.rename(&id, "y", Word::default()).ok().unwrap();
    l.close();
    let there = Book::read(&fs::read(l.dir(&id).join("book.json")).unwrap()).unwrap();
    assert!(there.title == "y" && ids.iter().all(|i| there.page(i).is_some()) && there.shots.len() == ids.len());
    assert!(there.write() == l.snapshot(&id).ok().unwrap().write());
    // Somebody else's change is still noticed.
    fs::write(l.dir(&id).join("book.json"), there.write().write(false)).unwrap();
    assert!(l.rename(&id, "z", Word::default()).err().is_some_and(|e| e.code == 409));
}

/// Everything known of a page and a capture is there again after a restart.
#[test]
fn marks_survive_a_restart() {
    let flags = ["finger", "covered", "blurred", "glare", "torn", "cut", "laser"];
    let seen = ["finger", "covered", "laser"]; // looks fine, or is known to be so; that it failed is, too
    let page = |on: &str| format!("{{\"side\":\"L\",\"w\":3000,\"h\":4,{},\"hidden\":true,\"fine\":{}}}", flags.map(|f| format!("\"{f}\":{}", f == on)).join(","), seen.contains(&on));
    let look = "{\"pages\":\"double\",\"color\":\"bw\",\"flatten\":true,\"fingers\":false,\"edges\":true,\"specks\":false,\"swapLR\":true,\"rotate\":90,\"turn\":180,\"quality\":70,\"trim\":0.02}";
    let shot = format!("{{\"id\":\"20260102-115030-000001\",\"added\":\"2026-01-02T11:50:30Z\",\"status\":\"error\",\"name\":\"1.jpg\",\"error\":\"why\",\"pages\":[{}],\"override\":{look},\"rev\":3,\"made\":2,\"way\":90,\"ms\":90,\"dpi\":411.5,\"laser\":true,\"engine\":8,\"mode\":\"bw\",\"under\":[\"20260102-115029-000002\",\"20260102-115029-000001\"],\"out\":[\"L\"],\"fine\":[\"13>20\",\"L covered\",\"L error\"]}}", flags.map(page).join(","));
    let t = format!("{{\"format\":1,\"id\":\"20260102-115028-a1b2c3\",\"title\":\"x\",\"created\":\"2026-01-02T11:50:28Z\",\"options\":{look},\"shots\":[{shot}]}}");
    let b = Book::read(t.as_bytes()).unwrap();
    assert_eq!(b.write().write(false), t);
    let s = &b.shots[0];
    let is = |k: usize| [s.pages[k].finger, s.pages[k].covered, s.pages[k].blurred, s.pages[k].glare, s.pages[k].torn, s.pages[k].cut, s.pages[k].laser];
    (0..7).for_each(|k| assert_eq!(is(k), std::array::from_fn(|i| i == k), "{}", flags[k]));
    let o = s.over.as_ref().unwrap();
    assert!(s.status == Status::Error && s.under == ["20260102-115029-000002", "20260102-115029-000001"] && o.swap_lr && !o.fingers && o.rotate == 90 && o.turn == 180);
}

/// Laser image and calibration stay with a photo that is taken out before they come. A book whose
/// folder the trash refuses is there again at the next start.
#[test]
fn originals_stay_with_their_photo() {
    let d = Dir::new();
    let l = Library::open(&d.0, Arc::default(), None).unwrap();
    let id = l.create("x").ok().unwrap().id;
    let ids: Vec<String> = (0..2).map(|i| l.add(&id, &sheet(i * 40), Place::End, true, Duration::from_secs(20)).ok().unwrap().id).collect();
    l.remove(&id, &ids[1..], Word::default()).ok().unwrap(); // while its pages wait for the laser image
    assert!(l.export(&id, &Wanted::default()).is_err_and(|e| e.msg == msg::STILL_BUSY), "exported with pages missing");
    ids.iter().for_each(|s| l.add_laser(&id, s, s.as_bytes(), Some(b"calibration")).ok().unwrap());
    let wait = |n: usize| while !done(n)(&l.snapshot(&id).ok().unwrap()) { std::thread::sleep(Duration::from_millis(5)) };
    wait(1);
    l.restore(&id, &ids[1..], Word::default()).ok().unwrap();
    wait(2);
    for (i, s) in l.snapshot(&id).ok().unwrap().shots.iter().enumerate() {
        assert!(s.laser && fs::read(l.photo_path(&id, &s.id, ".laser.jpg")).unwrap() == s.id.as_bytes());
        assert!(fs::read(l.photo_path(&id, &s.id, ".jpg")).unwrap() == sheet(i * 40), "a photo was changed");
    }
    assert_eq!(fs::read(l.dir(&id).join("laser-calibration.bin")).unwrap(), b"calibration");
    l.discard(&id, false).ok().unwrap();
    l.empty_bin(|_| Err("no room".into()));
    l.close();
    drop(l);
    let l = Library::open(&d.0, Arc::default(), None).unwrap();
    assert!(l.snapshot(&id).is_ok_and(|b| b.shots.len() == 2));
    l.close();
}

/// Earlier versions moved the photos of pages that were taken out to a folder of their own. They
/// are found there, shown, and put back.
#[test]
fn photos_of_earlier_versions_are_found() {
    let c = start(none());
    let id = c.book("x");
    let ids: Vec<String> = (0..2).map(|i| c.import(&id, &sheet(i * 40))).collect();
    c.wait(&id, done(2));
    c.app.lib.remove(&id, &ids[1..], Word::default()).ok().unwrap();
    c.app.quit();
    let copy = copy_of(&c, &id);
    let dir = copy.0.join(&id);
    fs::create_dir_all(dir.join("removed")).unwrap();
    fs::rename(dir.join("raw").join(format!("{}.jpg", ids[1])), dir.join("removed").join(format!("{}.jpg", ids[1]))).unwrap();
    fs::remove_dir_all(dir.join("pages")).unwrap();
    let c = start_in(copy, none());
    assert_eq!(c.get(&format!("/removed/{id}/{}/full", ids[1])).code, 200);
    c.app.lib.restore(&id, &ids[1..], Word::default()).ok().unwrap();
    c.wait(&id, done(2));
    assert_eq!(c.get(&format!("/raw/{id}/{}", ids[1])).body, sheet(40));
}

/// A retake keeps the settings of the capture it replaces, and knows all those before it. Whichever
/// is shown, a start finds every photo in one page only.
#[test]
fn retakes_keep_their_settings_and_history() {
    let d = Dir::new();
    let l = Library::open(&d.0, Arc::default(), None).unwrap();
    let id = l.create("x").ok().unwrap().id;
    let wait = |l: &Library| loop {
        let b = l.snapshot(&id).ok().unwrap();
        if done(1)(&b) {
            break b.shots[0].clone();
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    let add = |at: Place| l.add(&id, &sheet(0), at, true, Duration::ZERO).ok().unwrap().id;
    let first = add(Place::End);
    wait(&l);
    l.set_options(&id, &first, Some(crate::core::Options { turn: 90, ..Default::default() })).ok().unwrap();
    wait(&l);
    let second = add(Place::Of(&first));
    let third = add(Place::Of(&second));
    let s = wait(&l);
    assert!(s.over.as_ref().is_some_and(|o| o.turn == 90) && s.pages[0].w > s.pages[0].h, "settings lost");
    assert_eq!(s.under, [second.clone(), first]);
    l.turn(&id, true, None).ok().unwrap();
    assert_eq!(wait(&l).id, second);
    l.close();
    drop(l);
    let l = Library::open(&d.0, Arc::default(), None).unwrap();
    assert_eq!(there(&l.snapshot(&id).ok().unwrap()), [second], "{third} came back");
    let files = fs::read_dir(d.0.join(&id).join("pages")).unwrap().flatten().filter(|f| f.file_name().to_string_lossy().ends_with("_0.jpg")).count();
    assert_eq!(files, 1, "pages nobody can see fill the disk");
    l.close();
}

/// With automatic capture on, a blurred photo is taken again in its place, twice at most, and
/// never when another page lies there by now.
#[test]
fn a_blurred_photo_is_taken_again() {
    let (f, c) = faked();
    let id = c.book("x");
    f.q.push(Event::Calib(b"none".to_vec())); // so that photos wait for their laser image
    *f.takes.lock().unwrap() = Some(crate::core::tests::moving(24, 24));
    c.app.scan.aim(|a| {
        a.open(&id);
        a.switch(true);
    });
    let show = |jpg: &[u8], n: usize| (0..n).for_each(|_| {
        let seen = c.app.scan.frame(u64::MAX, Duration::ZERO).map_or(0, |f| f.1);
        f.q.push(Event::Preview(jpg.to_vec()));
        c.app.scan.frame(seen, Duration::from_secs(10));
        std::thread::sleep(Duration::from_millis(110)); // frames that follow sooner are not looked at
    });
    let retries = || sys::lock(&c.app.scan.state).retries;
    show(&sheet(900), 3);
    let end = Instant::now() + Duration::from_secs(30);
    while retries() < 2 {
        assert!(Instant::now() < end, "not taken again: {:?}", c.app.lib.snapshot(&id).ok().unwrap().shots);
        show(&sheet(0), 1);
    }
    show(&sheet(0), 3);
    let b = c.wait(&id, done(1));
    assert!(b.shots[0].under.len() == 2 && b.shots[0].pages[0].blurred && !b.shots[0].pages[1].blurred, "{:?}", b.shots);
    // The hand is there for the next page before a photo is found to be blurred.
    show(&sheet(900), 3);
    while c.app.lib.snapshot(&id).ok().unwrap().shots.len() < 2 {
        assert!(Instant::now() < end, "the next page was not taken");
        show(&sheet(300), 1);
    }
    [900, 700, 900, 700].iter().for_each(|&x| { show(&sheet(x), 1); });
    while sys::lock(&c.app.scan.state).retry.is_none() && retries() == 0 {
        assert!(Instant::now() < end, "it was not to be taken again");
        std::thread::sleep(Duration::from_millis(20));
    }
    [900, 700].iter().for_each(|&x| { show(&sheet(x), 1); });
    assert_eq!(retries(), 0, "another page is put in its place");
}

/// A PDF holds the pages as they are: in their colours, at their size, and each at the outer edge
/// of its sheet. The small one has fewer pixels, and nothing else changes.
#[test]
fn an_export_says_what_the_pages_say() {
    let d = Dir::new();
    let id = "20260102-115028-a1b2c3";
    let to = d.0.join(id);
    ["raw", "pages"].iter().for_each(|p| fs::create_dir_all(to.join(p)).unwrap());
    // Side, width and brightness at the border of the pages of every capture.
    let shots: [(&str, u32, &[(&str, usize, u8)]); 3] = [("color", 400, &[("L", 1000, 255), ("R", 1040, 255)]), ("color", 400, &[("L", 1040, 255), ("R", 1000, 255)]), ("gray", 400, &[("L", 1020, 90)])];
    let made = super::book::name(&super::book::read_options(Json::parse(b"{\"quality\":86}").unwrap()).unwrap().0, false);
    let mut all = Vec::new();
    for (k, (mode, dpi, pages)) in shots.iter().enumerate() {
        let shot = format!("20260102-11503{k}-000001");
        let page = pages.iter().enumerate().map(|(i, &(side, w, light))| {
            let put = |ext: &str, b: &[u8]| fs::write(to.join("pages").join(format!("{shot}_r{made}_{i}{ext}")), b).unwrap();
            put(".jpg", &jpeg::encode(&vec![light; w * 1500], w, 1500, 1, 90).unwrap());
            put(".thumb.jpg", &jpeg::encode(&vec![light; w / 4 * 375], w / 4, 375, 1, 90).unwrap());
            put(".map", b"[]");
            format!("{{\"side\":\"{side}\",\"w\":{w},\"h\":1500}}")
        });
        let page = page.collect::<Vec<_>>().join(",");
        all.push(format!("{{\"id\":\"{shot}\",\"added\":\"2026-01-02T11:50:30Z\",\"status\":\"done\",\"pages\":[{page}],\"dpi\":{dpi},\"rev\":{made},\"made\":{made},\"engine\":{ENGINE},\"mode\":\"{mode}\"}}"));
    }
    all.push(format!("{{\"id\":\"20260102-115039-000001\",\"added\":\"2026-01-02T11:50:39Z\",\"status\":\"error\",\"error\":\"{}\",\"rev\":{made},\"engine\":{ENGINE}}}", crate::core::layout::NO_PAGE));
    fs::write(to.join("book.json"), format!("{{\"id\":\"{id}\",\"title\":\"x\",\"created\":\"2026-01-02T11:50:28Z\",\"options\":{{\"quality\":86}},\"shots\":[{}]}}", all.join(","))).unwrap();
    fs::write(to.join("pages").join(format!("20260102-115030-000001_r{made}_0.text.json")), r#"{"lines":[{"text":"x","at":[100,200,1,0,30],"cut":[0,40]}]}"#).unwrap();
    let l = Library::open(&d.0, Arc::default(), None).unwrap();
    let export = |small: bool| {
        let e = l.export(id, &Wanted { small, ..Default::default() }).ok().unwrap();
        assert_eq!((e.pages, e.read, e.failed), (5, 1, 1));
        let t: String = fs::read(&e.path).unwrap().iter().map(|&b| b as char).collect();
        let find = |from: &str, to: &str| t.split(from).skip(1).map(|t| t.split(to).next().unwrap().to_string()).collect::<Vec<_>>();
        (find("/MediaBox[", "]"), find("\n1 0 0 1 ", " cm"), find("/Subtype/Image/Width ", "/"), find("/ColorSpace/", "/"), find("\nBT", "ET"))
    };
    let (full, small) = (export(false), export(true));
    assert_eq!(full.0, ["0 0 187.200 270.000", "0 0 187.200 270.000", "0 0 187.200 270.000", "0 0 187.200 270.000", "0 0 183.600 270.000"], "sizes: more white beside a dark page would show");
    assert_eq!(full.1, ["0.000 0.000", "0.000 0.000", "0.000 0.000", "7.200 0.000", "0.000 0.000"], "places");
    assert_eq!(full.3, ["DeviceRGB", "DeviceRGB", "DeviceRGB", "DeviceRGB", "DeviceGray"]);
    assert_eq!((&full.2[..], &small.2[..]), (&["1000", "1040", "1040", "1000", "1020"].map(String::from)[..], &["375", "390", "390", "375", "383"].map(String::from)[..]));
    assert_eq!((&small.0, &small.1, &small.3, &small.4), (&full.0, &full.1, &full.3, &full.4));
    let names: Vec<_> = fs::read_dir(d.0.join("exports")).unwrap().map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    assert!(names.len() == 2 && names.contains(&"x.pdf".to_string()) && names.iter().any(|n| n.starts_with("x") && n.contains(['s', '小'])), "told apart by name: {names:?}");
    assert!(fs::read(d.0.join("exports/x.pdf")).unwrap().windows(16).any(|w| w == b"/Title<FEFF0078>"), "the file says what it is");
    l.close();
}

/// A photo that is gone from the disk is told of, and keeps no other from being brought back.
#[test]
fn what_can_be_brought_back_is() {
    let c = start(none());
    let id = c.book("x");
    let ids: Vec<String> = (0..2).map(|i| c.import(&id, &sheet(i * 40))).collect();
    c.wait(&id, done(2));
    c.app.lib.remove(&id, &ids, Word::default()).ok().unwrap();
    c.app.quit();
    let copy = copy_of(&c, &id);
    fs::remove_dir_all(copy.0.join(&id).join("pages")).unwrap();
    fs::remove_file(copy.0.join(&id).join("raw").join(format!("{}.jpg", ids[0]))).unwrap();
    let c = start_in(copy, none());
    c.app.lib.restore(&id, &ids, Word::default()).ok().unwrap();
    let b = c.wait(&id, |b| b.there().count() == 2 && b.shots.iter().all(|s| s.status != Status::Queued));
    assert_eq!(b.shots.iter().map(|s| s.status).collect::<Vec<_>>(), [Status::Error, Status::Done]);
}

/// A new version makes all pages again, with the settings and marks they have, and leaves none of
/// the old ones behind. So does one that finds the bits of a black and white page missing.
#[test]
fn a_new_version_makes_the_pages_again() {
    let c = start(none());
    let id = c.book("x");
    c.post(&format!("books/{id}/options"), br#"{"options":{"color":"bw","flatten":true,"quality":86}}"#);
    let ids: Vec<_> = (0..3).map(|i| c.import(&id, &sheet(i * 40))).collect();
    let was = c.wait(&id, done(3));
    assert_eq!(c.post(&format!("books/{id}/mark"), &list("pages", &[format!("{}/S", ids[1])], ",\"hidden\":true")).code, 200);
    c.app.quit();
    let copy = copy_of(&c, &id);
    let dir = copy.0.join(&id);
    let pages = |d: &Dir, of: &str| {
        let mut v: Vec<_> = fs::read_dir(d.0.join(&id).join("pages")).unwrap().flatten().map(|f| f.file_name().into_string().unwrap()).filter(|n| n.starts_with(of)).collect();
        v.sort();
        v
    };
    // The second one as an earlier version has left it, under a name that it gave
    let made = was.shots[1].made;
    let had = pages(&copy, &ids[1]);
    for n in &had {
        if n.ends_with(".json") { fs::remove_file(dir.join("pages").join(n)) } else { fs::rename(dir.join("pages").join(n), dir.join("pages").join(n.replace(&format!("_r{made}"), "_r3"))) }.unwrap();
    }
    let mut b = Book::read(&fs::read(dir.join("book.json")).unwrap()).unwrap();
    let s = b.shot(1);
    (s.engine, s.made, s.rev) = (ENGINE - 1, 3, 3);
    fs::write(dir.join("book.json"), b.write().write(true)).unwrap();
    fs::remove_file(dir.join("pages").join(format!("{}_r{}_0.bits", ids[2], was.shots[2].made))).unwrap();
    let d = start_in(copy, none());
    let now = d.wait(&id, done(3));
    assert!(now.shots.iter().all(|s| s.engine == ENGINE && s.mode == "bw" && s.made == made));
    assert_eq!(now.shots.iter().map(|s| s.pages[0].hidden).collect::<Vec<_>>(), [false, true, false]);
    d.app.quit();
    // The old ones go with the start after that.
    let copy = copy_of(&d, &id);
    let l = Library::open(&copy.0, Arc::default(), None).unwrap();
    assert_eq!(pages(&copy, &ids[1]), had);
    assert!(pages(&copy, &ids[2]).contains(&format!("{}_r{made}_0.bits", ids[2])));
    l.close();
}

/// Left out stays what was left out as a whole. A mark on one page of two says nothing about the
/// only one there is later.
#[test]
fn marks_follow_the_pages() {
    let c = start(none());
    let id = c.book("x");
    let pages = |n: &str| format!("{{\"options\":{{\"pages\":\"{n}\",\"flatten\":true,\"quality\":86}}}}");
    c.post(&format!("books/{id}/options"), pages("double").as_bytes());
    let ids: Vec<_> = (0..2).map(|i| c.import(&id, &sheet(i * 40))).collect();
    let b = c.wait(&id, done(2));
    assert!(b.shots.iter().all(|s| s.pages.len() == 2), "{:?}", b.shots);
    let out = [format!("{}/L", ids[0]), format!("{}/L", ids[1]), format!("{}/R", ids[1])];
    assert_eq!(c.post(&format!("books/{id}/mark"), &list("pages", &out, ",\"hidden\":true")).code, 200);
    c.post(&format!("books/{id}/options"), pages("single").as_bytes());
    let b = c.wait(&id, done(2));
    let marks = |b: &Book| b.shots.iter().map(|s| s.pages.iter().map(|p| p.hidden).collect::<Vec<_>>()).collect::<Vec<_>>();
    assert_eq!(marks(&b), [vec![false], vec![true]]);
    // With two pages again, it is the same one that is left out, also after a restart, in the
    // other order and upside down.
    c.app.quit();
    let copy = copy_of(&c, &id);
    let c = start_in(copy, none());
    let set = |more: &str| {
        c.post(&format!("books/{id}/options"), format!("{{\"options\":{{\"pages\":\"double\",\"flatten\":true,\"quality\":86{more}}}}}").as_bytes());
        let b = c.wait(&id, |b| done(2)(b));
        (b.shots[0].pages[0].side.clone(), marks(&b))
    };
    let (both, left, right) = (vec![true, true], vec![true, false], vec![false, true]);
    assert_eq!(set(""), ("L".into(), vec![left.clone(), both.clone()]));
    assert_eq!(set(",\"swapLR\":true"), ("R".into(), vec![right.clone(), both.clone()]));
    assert_eq!(set(",\"rotate\":180"), ("L".into(), vec![right, both.clone()]));
    assert_eq!(set(""), ("L".into(), vec![left, both]));
}

/// A photo that was asked for long ago never came. The next one has nothing to do with it.
#[test]
fn a_photo_that_never_came_is_forgotten() {
    let (f, c) = faked();
    let (a, b) = (c.book("a"), c.book("b"));
    let shot = c.import(&a, &sheet(300));
    c.wait(&a, done(1));
    until("the scanner is there", || sys::lock(&c.app.scan.state).link == super::scanner::Link::On);
    let Some(asked) = Instant::now().checked_sub(Duration::from_secs(16)) else { return };
    sys::lock(&c.app.scan.state).pending = Some(Pending { asked, ..photo_for(&a, &shot) });
    c.app.scan.aim(|a| a.open(&b));
    f.q.push(Event::Photo(sheet(0)));
    c.wait(&b, done(1));
    let a = c.app.lib.snapshot(&a).ok().unwrap();
    assert!(a.shots.len() == 1 && a.shots[0].id == shot && a.shots[0].under.is_empty(), "{:?}", a.shots);
}
