//! Just enough HTTP/1.1 for one browser on this computer.

use crate::sys::lock;
use std::collections::VecDeque;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const MAX_HEAD: u64 = 16 << 10;
const MAX_CONNECTIONS: usize = 96;
/// Connections that have not shown yet that they may ask. Beyond this the oldest is closed: a
/// browser speaks at once, so it is not among those that wait.
const MAX_STRANGERS: usize = 32;
/// How long a connection may sit there until all of its next question has come.
const IDLE: Duration = Duration::from_secs(8);

pub struct Request {
    pub method: String,
    pub path: Vec<String>, // decoded segments
    query: Vec<(String, String)>,
    headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }
    pub fn query(&self, name: &str) -> &str {
        self.query.iter().find(|(n, _)| n == name).map_or("", |(_, v)| v)
    }
    pub fn cookie(&self, name: &str) -> Option<&str> {
        self.headers.iter().filter(|(n, _)| n == "cookie").flat_map(|(_, v)| v.split(';')).filter_map(|c| c.trim().split_once('=')).find(|(n, _)| *n == name).map(|(_, v)| v)
    }
}

pub enum Body {
    Bytes(Vec<u8>),
    Shared(Arc<Vec<u8>>),
    File(std::fs::File),
    /// Sends until the client goes away.
    Stream(Box<dyn FnOnce(&mut TcpStream) -> io::Result<()>>),
}

pub struct Response {
    pub code: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Body,
}

impl Response {
    pub fn new(code: u16, kind: &str, body: impl Into<Vec<u8>>) -> Response {
        Response { code, headers: vec![("Content-Type", kind.into())], body: Body::Bytes(body.into()) }
    }
    pub fn text(code: u16, m: &str) -> Response {
        Response::new(code, "text/plain; charset=utf-8", format!("{m}\n"))
    }
    pub fn with(mut self, k: &'static str, v: impl Into<String>) -> Response {
        self.headers.push((k, v.into()));
        self
    }
}

pub trait Handler: Send + Sync {
    /// Decides from the head alone whether to go on. Returns the largest body to accept.
    fn admit(&self, r: &Request) -> Result<usize, Response>;
    fn too_large(&self, r: &Request) -> Response;
    fn handle(&self, r: Request) -> Response;
}

pub fn serve(l: TcpListener, h: Arc<dyn Handler>) {
    let (open, strangers) = (Arc::new(AtomicUsize::new(0)), Arc::new(Mutex::new(VecDeque::new())));
    for (id, c) in l.incoming().enumerate() {
        let Ok(c) = c else {
            std::thread::sleep(Duration::from_millis(50)); // out of file handles, most likely
            continue;
        };
        if open.load(SeqCst) >= MAX_CONNECTIONS {
            continue; // hangs up
        }
        let Ok(twin) = c.try_clone() else { continue };
        let old = {
            let mut s = lock(&strangers);
            s.push_back((id, twin));
            if s.len() > MAX_STRANGERS { s.pop_front() } else { None }
        };
        if let Some((_, c)) = old {
            let _ = c.shutdown(Shutdown::Both);
        }
        open.fetch_add(1, SeqCst);
        let (h, count) = (h.clone(), Count(open.clone()));
        let known = Known(id, strangers.clone());
        let _ = std::thread::Builder::new().name("http".into()).spawn(move || {
            let _count = count;
            let _ = connection(c, &*h, &known);
        });
    }
}

struct Count(Arc<AtomicUsize>);
impl Drop for Count {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

/// Takes a connection off the list of strangers.
struct Known(usize, Arc<Mutex<VecDeque<(usize, TcpStream)>>>);
impl Known {
    fn now(&self) {
        lock(&self.1).retain(|s| s.0 != self.0);
    }
}
impl Drop for Known {
    fn drop(&mut self) {
        self.now();
    }
}

/// Reads from a connection, but not beyond a time.
struct Timed {
    from: TcpStream,
    end: Option<Instant>,
}
impl Read for Timed {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if let Some(end) = self.end {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(io::ErrorKind::TimedOut.into());
            }
            self.from.set_read_timeout(Some(left))?;
        }
        self.from.read(b)
    }
}

fn connection(mut out: TcpStream, h: &dyn Handler, known: &Known) -> io::Result<()> {
    out.set_nodelay(true)?;
    out.set_write_timeout(Some(Duration::from_secs(30)))?;
    let mut r = BufReader::with_capacity(1 << 16, Timed { from: out.try_clone()?, end: None });
    loop {
        r.get_mut().end = Some(Instant::now() + IDLE);
        let (mut q, len, close) = match head(&mut r)? {
            Head::End => return Ok(()),
            Head::Bad => {
                r.get_mut().end = None;
                send(&mut out, Response::text(400, "bad request"), true)?;
                return hang_up(&mut r, &out);
            }
            Head::Good(q, len, close) => (q, len, close),
        };
        r.get_mut().end = None;
        let refuse = match h.admit(&q) {
            Err(r) => Some(r),
            Ok(most) if len > most as u64 => Some(h.too_large(&q)),
            Ok(_) => None,
        };
        if let Some(a) = refuse {
            // Whatever body follows is not wanted, so the connection cannot be used again.
            send(&mut out, a, close || len > 0)?;
            if close || len > 0 {
                return hang_up(&mut r, &out);
            }
            continue;
        }
        known.now();
        out.set_read_timeout(Some(Duration::from_secs(60)))?;
        r.by_ref().take(len).read_to_end(&mut q.body)?;
        if (q.body.len() as u64) < len {
            return Ok(()); // the client gave up
        }
        if send(&mut out, h.handle(q), close)? {
            return out.shutdown(Shutdown::Both);
        }
    }
}

/// Closing with unread data would reset the connection and lose the answer, so read on a while.
fn hang_up(r: &mut impl Read, out: &TcpStream) -> io::Result<()> {
    out.shutdown(Shutdown::Write)?;
    out.set_read_timeout(Some(Duration::from_secs(2)))?;
    let (end, mut b) = (Instant::now() + Duration::from_secs(20), vec![0u8; 1 << 16]);
    while Instant::now() < end && r.read(&mut b)? > 0 {}
    Ok(())
}

enum Head {
    End,
    Bad,
    Good(Request, u64, bool),
}

fn head(r: &mut impl BufRead) -> io::Result<Head> {
    let mut r = r.take(MAX_HEAD);
    let mut line = || -> io::Result<Option<String>> {
        let mut b = Vec::new();
        r.read_until(b'\n', &mut b)?;
        if b.pop() != Some(b'\n') {
            return Ok(None);
        }
        if b.last() == Some(&b'\r') {
            b.pop();
        }
        Ok(String::from_utf8(b).ok())
    };
    let Some(first) = line()? else { return Ok(Head::End) };
    let mut p = first.split(' ');
    let (Some(method), Some(target), Some(version), None) = (p.next(), p.next(), p.next(), p.next()) else { return Ok(Head::Bad) };
    if !version.starts_with("HTTP/1.") || !target.starts_with('/') {
        return Ok(Head::Bad);
    }
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let path = path[1..].split('/').map(|s| decode(s, false)).collect::<Option<Vec<_>>>();
    let query = query.split('&').map(|s| s.split_once('=').unwrap_or((s, ""))).map(|(k, v)| Some((decode(k, true)?, decode(v, true)?))).collect::<Option<Vec<_>>>();
    let (Some(path), Some(query)) = (path, query) else { return Ok(Head::Bad) };
    let mut q = Request { method: method.into(), path, query, headers: Vec::new(), body: Vec::new() };
    loop {
        match line()? {
            None => return Ok(Head::Bad),
            Some(l) if l.is_empty() => break,
            Some(l) => match l.split_once(':') {
                Some((k, v)) if !k.is_empty() && !k.contains([' ', '\t']) => q.headers.push((k.to_ascii_lowercase(), v.trim().into())),
                _ => return Ok(Head::Bad),
            },
        }
    }
    let count = |n: &str| q.headers.iter().filter(|(k, _)| k == n).count();
    if count("host") != 1 || count("transfer-encoding") > 0 || count("content-length") > 1 {
        return Ok(Head::Bad);
    }
    let len = match q.header("content-length") {
        None => 0,
        Some(v) if !v.is_empty() && v.bytes().all(|c| c.is_ascii_digit()) => match v.parse() {
            Ok(n) => n,
            Err(_) => return Ok(Head::Bad),
        },
        Some(_) => return Ok(Head::Bad),
    };
    let close = version == "HTTP/1.0" || q.header("connection").is_some_and(|c| c.eq_ignore_ascii_case("close"));
    Ok(Head::Good(q, len, close))
}

fn decode(s: &str, plus: bool) -> Option<String> {
    let (b, mut o, mut i) = (s.as_bytes(), Vec::with_capacity(s.len()), 0);
    while i < b.len() {
        match b[i] {
            b'%' => {
                let h = s.get(i + 1..i + 3).filter(|h| h.bytes().all(|c| c.is_ascii_hexdigit()))?;
                o.push(u8::from_str_radix(h, 16).ok()?);
                i += 2;
            }
            b'+' if plus => o.push(b' '),
            c => o.push(c),
        }
        i += 1;
    }
    String::from_utf8(o).ok()
}

/// Sends an answer. Returns true if the connection is finished.
fn send(out: &mut TcpStream, r: Response, close: bool) -> io::Result<bool> {
    let reason = match r.code {
        200 => "OK",
        204 => "No Content",
        303 => "See Other",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        _ => "Internal Server Error",
    };
    let len = match &r.body {
        Body::Bytes(b) => Some(b.len() as u64),
        Body::Shared(b) => Some(b.len() as u64),
        Body::File(f) => Some(f.metadata()?.len()),
        Body::Stream(_) => None,
    };
    let close = close || len.is_none();
    let mut h = format!("HTTP/1.1 {} {reason}\r\n", r.code);
    h += "Content-Security-Policy: default-src 'self'; img-src 'self' blob:; style-src 'self' 'unsafe-inline'\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n";
    for (k, v) in &r.headers {
        h += &format!("{k}: {v}\r\n");
    }
    if let Some(n) = len.filter(|_| r.code != 204) {
        h += &format!("Content-Length: {n}\r\n");
    }
    h += if close { "Connection: close\r\n\r\n" } else { "\r\n" };
    let mut h = h.into_bytes();
    match r.body {
        Body::Bytes(b) => {
            h.extend(b);
            out.write_all(&h)?;
        }
        Body::Shared(b) => {
            out.write_all(&h)?;
            out.write_all(&b)?;
        }
        Body::File(f) => {
            out.write_all(&h)?;
            io::copy(&mut f.take(len.unwrap_or(0)), out)?;
        }
        Body::Stream(f) => {
            out.write_all(&h)?;
            f(out)?;
        }
    }
    Ok(close)
}
