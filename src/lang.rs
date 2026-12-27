//! The language of the app, and the few texts shown outside its page. The page has its own table
//! in ui/lang.js.

use std::sync::Mutex;

const ALL: [&str; 3] = ["en", "zh-Hant", "zh-Hans"];
static NOW: Mutex<usize> = Mutex::new(0);

/// Picks the first of these languages, such as `zh_TW.UTF-8` or `en-GB`, that the app speaks.
pub fn choose<S: AsRef<str>>(wanted: impl IntoIterator<Item = S>) {
    let k = wanted.into_iter().find_map(|w| {
        let w = w.as_ref().replace('_', "-").to_lowercase();
        let mut parts = w.split(['-', '.', '@']);
        match parts.next()? {
            "en" => Some(0),
            "zh" => Some(if parts.any(|p| ["hant", "tw", "hk", "mo"].contains(&p)) { 1 } else { 2 }),
            _ => None,
        }
    });
    *crate::sys::lock(&NOW) = k.unwrap_or(0);
}

pub fn now() -> &'static str {
    say(ALL)
}

/// The text for the present language, out of one for each in the order of `ALL`.
pub fn say(t: [&'static str; ALL.len()]) -> &'static str {
    t[*crate::sys::lock(&NOW)]
}

#[test]
fn languages() {
    for (w, l) in [("zh-Hant-TW", "zh-Hant"), ("zh_HK.UTF-8", "zh-Hant"), ("zh-Hans-CN", "zh-Hans"), ("zh", "zh-Hans"), ("en_GB.UTF-8", "en"), ("fr-FR,zh-TW", "en"), ("C.UTF-8", "en")] {
        choose([w]);
        assert_eq!(now(), l, "{w}");
    }
    choose(["ja-JP", "zh-TW", "en"]);
    assert_eq!(now(), "zh-Hant");
    choose([""]);
}
