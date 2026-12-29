//! What the interface remembers between starts. The browser's own memory does not serve, because
//! the address of the app changes each time.

use super::library::is_id;
use crate::json::Json;
use crate::sys::{lock, write_atomic};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub struct Settings {
    file: PathBuf,
    all: Mutex<BTreeMap<String, String>>,
}

const EXPORTS: &str = "exports";

/// Where the panel for another folder begins: always in one that is there, as some panels only
/// complain about others. Our own is made for that, but one that was chosen and is away is not.
pub fn beginning<'a>(chosen: Option<&'a Path>, own: &'a Path, library: &'a Path, there: &dyn Fn(&Path) -> bool, make: &mut dyn FnMut(&Path)) -> &'a Path {
    if let Some(c) = chosen.filter(|c| there(c)) {
        return c;
    }
    if !there(own) {
        make(own);
    }
    if there(own) { own } else { library }
}

/// These values also go into the page as they are, so they must hold nothing that HTML reads.
fn fits(k: &str, v: &str) -> bool {
    match k {
        "lang" => v.len() < 20 && v.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'),
        "book" => v.is_empty() || is_id(v),
        "turn" => ["0", "90", "180", "270"].contains(&v),
        "sound" => ["on", "off"].contains(&v),
        "size" => v.parse().is_ok_and(|n: u16| (60..=400).contains(&n)),
        "left" | "tall" => v.is_empty() || v.parse().is_ok_and(|n: u8| n < 100), // where the window is divided, in percent
        _ => false,
    }
}

impl Settings {
    pub fn open(root: &Path) -> Settings {
        let file = root.join("settings.json");
        let Some(Json::Obj(v)) = std::fs::read(&file).ok().and_then(|b| Json::parse(&b)) else { return Settings { file, all: Mutex::default() } };
        let all = v.into_iter().filter_map(|(k, v)| if let Json::Str(v) = v { (fits(&k, &v) || k == EXPORTS && Path::new(&v).is_absolute()).then_some((k, v)) } else { None });
        Settings { file, all: Mutex::new(all.collect()) }
    }

    pub fn get(&self, k: &str) -> String {
        lock(&self.all).get(k).cloned().unwrap_or_default()
    }

    /// Sets some values, unless one of them makes no sense.
    pub fn set(&self, new: Vec<(String, Json)>) -> Option<std::io::Result<()>> {
        let new: Option<Vec<_>> = new.into_iter().map(|(k, v)| if let Json::Str(v) = v { fits(&k, &v).then_some((k, v)) } else { None }).collect();
        Some(self.add(new?))
    }

    /// The folder that somebody wants exports in. Only the panel for it may say so, not the page.
    pub fn set_exports(&self, dir: &Path) -> std::io::Result<()> {
        self.add(dir.to_str().map(|d| (EXPORTS.into(), d.into())).into_iter().collect())
    }
    pub fn exports(&self) -> Option<PathBuf> {
        Some(self.get(EXPORTS)).filter(|d| !d.is_empty()).map(PathBuf::from)
    }

    fn add(&self, new: Vec<(String, String)>) -> std::io::Result<()> {
        let mut all = lock(&self.all);
        all.extend(new);
        let j = Json::Obj(all.iter().map(|(k, v)| (k.clone(), v.as_str().into())).collect());
        write_atomic(&self.file, j.write(true).as_bytes())
    }

    /// The attributes that carry the values into the page.
    pub fn attributes(&self) -> String {
        lock(&self.all).iter().filter(|(k, _)| *k != "lang" && *k != EXPORTS).map(|(k, v)| format!(" data-{k}=\"{v}\"")).collect()
    }
}
