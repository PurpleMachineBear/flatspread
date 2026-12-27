//! Recognised text and where it stands on a page.

use crate::json::{obj, Fields, Json};

/// A line of text. Its middle starts at (x, y) and runs in the direction (dx, dy); vertical
/// lines run downwards.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub text: String,
    /// Where each letter starts, and where the last one ends, along the line.
    pub cut: Vec<f64>,
    pub x: f64,
    pub y: f64,
    pub dx: f64,
    pub dy: f64,
    pub high: f64,
}

fn num(v: f64, k: f64) -> Json {
    ((v * k).round() / k).into()
}

pub fn write(lines: &[Line]) -> String {
    let line = |l: &Line| {
        obj([
            ("text", l.text.as_str().into()),
            ("at", Json::Arr(vec![num(l.x, 10.0), num(l.y, 10.0), num(l.dx, 1e4), num(l.dy, 1e4), num(l.high, 10.0)])),
            ("cut", Json::Arr(l.cut.iter().map(|&c| num(c, 10.0)).collect())),
        ])
    };
    obj([("lines", Json::Arr(lines.iter().map(line).collect()))]).write(false)
}

pub fn read(b: &[u8]) -> Option<Vec<Line>> {
    let nums = |v: Vec<Json>| v.iter().map(|v| if let Json::Num(n) = v { n.parse().ok() } else { None }).collect::<Option<Vec<f64>>>();
    let line = |j: Json| {
        let mut f = Fields::new(j);
        let (text, at, cut) = (f.str("text"), nums(f.arr("at"))?, nums(f.arr("cut"))?);
        f.done()?;
        let [x, y, dx, dy, high] = at[..] else { return None };
        (cut.len() == text.chars().count() + 1).then_some(Line { text, cut, x, y, dx, dy, high })
    };
    let mut f = Fields::new(Json::parse(b)?);
    if !f.has("lines") {
        return None;
    }
    let l = f.arr("lines").into_iter().map(line).collect::<Option<_>>()?;
    f.done().map(|_| l)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn round_trip() {
        let l = Line { text: "書 x".into(), cut: vec![0.0, 10.5, 12.0, 20.0], x: 5.0, y: 6.1, dx: 0.9999, dy: 0.01, high: 11.0 };
        assert_eq!(read(write(&[l.clone(), l.clone()]).as_bytes()), Some(vec![l.clone(), l]));
        assert_eq!(read(b"{\"lines\":[]}"), Some(vec![]));
        for t in ["{}", "", "{\"error\":\"x\"}", "{\"lines\":[{\"text\":\"a\",\"at\":[1,2,3,4,5],\"cut\":[1]}]}"] {
            assert_eq!(read(t.as_bytes()), None, "{t}");
        }
    }
}
