//! A small JSON value. Numbers keep their text, so nothing changes by being read and written.

use std::fmt::Write;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Json {
    #[default]
    Null,
    Bool(bool),
    Num(String),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl From<bool> for Json {
    fn from(v: bool) -> Self {
        Json::Bool(v)
    }
}
impl From<&str> for Json {
    fn from(v: &str) -> Self {
        Json::Str(v.into())
    }
}
impl From<String> for Json {
    fn from(v: String) -> Self {
        Json::Str(v)
    }
}
impl From<i64> for Json {
    fn from(v: i64) -> Self {
        Json::Num(v.to_string())
    }
}
impl From<usize> for Json {
    fn from(v: usize) -> Self {
        Json::Num(v.to_string())
    }
}
impl From<f64> for Json {
    fn from(v: f64) -> Self {
        Json::Num(if v.is_finite() { v.to_string() } else { "0".into() })
    }
}
impl From<Vec<Json>> for Json {
    fn from(v: Vec<Json>) -> Self {
        Json::Arr(v)
    }
}

/// Builds an object: obj([("a", 1i64.into())])
pub fn obj<const N: usize>(v: [(&str, Json); N]) -> Json {
    Json::Obj(v.into_iter().map(|(k, v)| (k.into(), v)).collect())
}

const DEPTH: usize = 64;

impl Json {
    pub fn parse(b: &[u8]) -> Option<Json> {
        let mut p = Parser { s: std::str::from_utf8(b).ok()?, i: 0 };
        let v = p.value(0)?;
        p.space();
        (p.i == p.s.len()).then_some(v)
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Json::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn get(&self, k: &str) -> Option<&Json> {
        match self {
            Json::Obj(v) => v.iter().rev().find(|(n, _)| n == k).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn write(&self, indent: bool) -> String {
        let mut o = String::new();
        self.put(&mut o, indent.then_some(0));
        o
    }

    fn put(&self, o: &mut String, depth: Option<usize>) {
        let line = |o: &mut String, d: Option<usize>| {
            if let Some(d) = d {
                o.push('\n');
                o.extend(std::iter::repeat(' ').take(d));
            }
        };
        let inner = depth.map(|d| d + 1);
        match self {
            Json::Null => o.push_str("null"),
            Json::Bool(v) => o.push_str(if *v { "true" } else { "false" }),
            Json::Num(v) => o.push_str(v),
            Json::Str(v) => quote(o, v),
            Json::Arr(v) => {
                o.push('[');
                for (i, v) in v.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    line(o, inner);
                    v.put(o, inner);
                }
                if !v.is_empty() {
                    line(o, depth);
                }
                o.push(']');
            }
            Json::Obj(v) => {
                o.push('{');
                for (i, (k, v)) in v.iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    line(o, inner);
                    quote(o, k);
                    o.push_str(if depth.is_some() { ": " } else { ":" });
                    v.put(o, inner);
                }
                if !v.is_empty() {
                    line(o, depth);
                }
                o.push('}');
            }
        }
    }
}

fn quote(o: &mut String, s: &str) {
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if c < ' ' || c == '\u{2028}' || c == '\u{2029}' => write!(o, "\\u{:04x}", c as u32).unwrap(),
            c => o.push(c),
        }
    }
    o.push('"');
}

struct Parser<'a> {
    s: &'a str,
    i: usize,
}

impl Parser<'_> {
    fn peek(&self) -> Option<u8> {
        self.s.as_bytes().get(self.i).copied()
    }
    fn space(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\t' | b'\n' | b'\r')) {
            self.i += 1;
        }
    }
    fn eat(&mut self, t: &str) -> Option<()> {
        self.s[self.i..].starts_with(t).then(|| self.i += t.len())
    }

    fn value(&mut self, depth: usize) -> Option<Json> {
        if depth > DEPTH {
            return None;
        }
        self.space();
        match self.peek()? {
            b'n' => self.eat("null").map(|_| Json::Null),
            b't' => self.eat("true").map(|_| Json::Bool(true)),
            b'f' => self.eat("false").map(|_| Json::Bool(false)),
            b'"' => self.string().map(Json::Str),
            b'[' => {
                self.i += 1;
                let mut v = Vec::new();
                self.list(b']', |p| Some(v.push(p.value(depth + 1)?)))?;
                Some(Json::Arr(v))
            }
            b'{' => {
                self.i += 1;
                let mut v = Vec::new();
                self.list(b'}', |p| {
                    let k = p.string()?;
                    p.space();
                    p.eat(":")?;
                    Some(v.push((k, p.value(depth + 1)?)))
                })?;
                Some(Json::Obj(v))
            }
            _ => self.number(),
        }
    }

    fn list(&mut self, end: u8, mut item: impl FnMut(&mut Self) -> Option<()>) -> Option<()> {
        self.space();
        if self.peek()? == end {
            self.i += 1;
            return Some(());
        }
        loop {
            self.space();
            item(self)?;
            self.space();
            let c = self.peek()?;
            self.i += 1;
            if c == end {
                return Some(());
            }
            if c != b',' {
                return None;
            }
        }
    }

    fn digits(&mut self) -> Option<usize> {
        let a = self.i;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.i += 1;
        }
        (self.i > a).then_some(self.i - a)
    }

    fn number(&mut self) -> Option<Json> {
        let a = self.i;
        if self.peek() == Some(b'-') {
            self.i += 1;
        }
        let zero = self.peek() == Some(b'0');
        if self.digits()? > 1 && zero {
            return None;
        }
        if self.peek() == Some(b'.') {
            self.i += 1;
            self.digits()?;
        }
        if matches!(self.peek(), Some(b'e' | b'E')) {
            self.i += 1;
            if matches!(self.peek(), Some(b'+' | b'-')) {
                self.i += 1;
            }
            self.digits()?;
        }
        let t = &self.s[a..self.i];
        t.parse::<f64>().ok().filter(|v| v.is_finite())?;
        Some(Json::Num(t.into()))
    }

    fn hex(&mut self) -> Option<u32> {
        let t = self.s.get(self.i..self.i + 4).filter(|t| t.bytes().all(|c| c.is_ascii_hexdigit()))?;
        self.i += 4;
        u32::from_str_radix(t, 16).ok()
    }

    fn string(&mut self) -> Option<String> {
        self.eat("\"")?;
        let mut o = String::new();
        loop {
            let rest = &self.s[self.i..];
            let n = rest.find(|c| c == '"' || c == '\\' || c < ' ')?;
            o.push_str(&rest[..n]);
            self.i += n + 1;
            match rest.as_bytes()[n] {
                b'"' => return Some(o),
                b'\\' => {}
                _ => return None,
            }
            let c = self.peek()?;
            self.i += 1;
            o.push(match c {
                b'"' | b'\\' | b'/' => c as char,
                b'b' => '\u{8}',
                b'f' => '\u{c}',
                b'n' => '\n',
                b'r' => '\r',
                b't' => '\t',
                b'u' => {
                    let mut u = self.hex()?;
                    if (0xd800..0xdc00).contains(&u) && self.s[self.i..].starts_with("\\u") {
                        let back = self.i;
                        self.i += 2;
                        let lo = self.hex()?;
                        if (0xdc00..0xe000).contains(&lo) {
                            u = 0x10000 + ((u - 0xd800) << 10) + (lo - 0xdc00);
                        } else {
                            self.i = back;
                        }
                    }
                    char::from_u32(u).unwrap_or('\u{fffd}') // half a pair
                }
                _ => return None,
            });
        }
    }
}

/// Reads the fields of an object the way Go does: missing or null means the zero value, a wrong
/// type is an error, and names nobody asked for are kept in `rest`.
pub struct Fields {
    rest: Vec<(String, Json)>,
    pub bad: bool,
}

impl Fields {
    pub fn new(j: Json) -> Fields {
        match j {
            Json::Obj(rest) => Fields { rest, bad: false },
            j => Fields { rest: Vec::new(), bad: j != Json::Null },
        }
    }
    pub fn take(&mut self, k: &str) -> Option<Json> {
        let mut found = None;
        while let Some(i) = self.rest.iter().position(|(n, _)| n == k) {
            found = Some(self.rest.remove(i).1); // the last one counts
        }
        found.filter(|j| *j != Json::Null)
    }
    pub fn has(&self, k: &str) -> bool {
        self.rest.iter().any(|(n, _)| n == k)
    }
    pub fn str(&mut self, k: &str) -> String {
        match self.take(k) {
            Some(Json::Str(s)) => s,
            v => self.zero(v),
        }
    }
    pub fn bool(&mut self, k: &str) -> bool {
        match self.take(k) {
            Some(Json::Bool(b)) => b,
            v => self.zero(v),
        }
    }
    pub fn f64(&mut self, k: &str) -> f64 {
        match self.take(k) {
            Some(Json::Num(n)) => n.parse().unwrap_or(0.0),
            v => self.zero(v),
        }
    }
    pub fn int(&mut self, k: &str) -> i64 {
        match self.take(k) {
            Some(Json::Num(n)) => n.parse().unwrap_or_else(|_| {
                self.bad = true;
                0
            }),
            v => self.zero(v),
        }
    }
    pub fn arr(&mut self, k: &str) -> Vec<Json> {
        match self.take(k) {
            Some(Json::Arr(v)) => v,
            v => self.zero(v),
        }
    }
    fn zero<T: Default>(&mut self, v: Option<Json>) -> T {
        self.bad |= v.is_some();
        T::default()
    }
    /// The unknown fields, or None if something was wrong.
    pub fn done(self) -> Option<Vec<(String, Json)>> {
        (!self.bad).then_some(self.rest)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let t = "{\n \"a\": [\n  1.50,\n  -0,\n  1e3\n ],\n \"b\": {},\n \"c\": [],\n \"書\\n\\\"\": null\n}";
        assert_eq!(Json::parse(t.as_bytes()).unwrap().write(true), t);
        assert_eq!(Json::parse(br#""\ud83d\ude00\ud83dx""#), Some(Json::Str("😀\u{fffd}x".into())));
        assert_eq!(Json::from(385.0).write(false), "385");
        assert_eq!(Json::from(0.008).write(false), "0.008");
    }
    #[test]
    fn nonsense_is_refused() {
        let deep = "[".repeat(100_000);
        for t in ["", "{", "[1,]", "01", "1.", "+1", "nul", "\"\\x\"", "\"a\nb\"", "1 2", "1e999", "{\"a\" 1}", "{a:1}", "\"\\u12\"", "-", &deep] {
            assert_eq!(Json::parse(t.as_bytes()), None, "{}", &t[..t.len().min(20)]);
        }
        assert_eq!(Json::parse(b"\"\xff\""), None);
    }
}
