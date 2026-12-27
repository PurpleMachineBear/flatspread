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

/// These values also go into the page as they are, so they must hold nothing that HTML reads.
fn fits(k: &str, v: &str) -> bool {
    match k {
        "lang" => v.len() < 20 && v.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-'),
        "book" => v.is_empty() || is_id(v),
        "turn" => ["0", "90", "180", "270"].contains(&v),
        "sound" => ["on", "off"].contains(&v),
        "size" => v.parse().is_ok_and(|n: u16| (60..=400).contains(&n)),
        _ => false,
    }
}

impl Settings {
    pub fn open(root: &Path) -> Settings {
        let file = root.join("settings.json");
        let Some(Json::Obj(v)) = std::fs::read(&file).ok().and_then(|b| Json::parse(&b)) else { return Settings { file, all: Mutex::default() } };
        let all = v.into_iter().filter_map(|(k, v)| if let Json::Str(v) = v { fits(&k, &v).then_some((k, v)) } else { None });
        Settings { file, all: Mutex::new(all.collect()) }
    }

    pub fn get(&self, k: &str) -> String {
        lock(&self.all).get(k).cloned().unwrap_or_default()
    }

    /// Sets some values, unless one of them makes no sense.
    pub fn set(&self, new: Vec<(String, Json)>) -> Option<std::io::Result<()>> {
        let new: Option<Vec<_>> = new.into_iter().map(|(k, v)| if let Json::Str(v) = v { fits(&k, &v).then_some((k, v)) } else { None }).collect();
        let mut all = lock(&self.all);
        all.extend(new?);
        let j = Json::Obj(all.iter().map(|(k, v)| (k.clone(), v.as_str().into())).collect());
        Some(write_atomic(&self.file, j.write(true).as_bytes()))
    }

    /// The attributes that carry the values into the page.
    pub fn attributes(&self) -> String {
        lock(&self.all).iter().filter(|(k, _)| *k != "lang").map(|(k, v)| format!(" data-{k}=\"{v}\"")).collect()
    }
}
