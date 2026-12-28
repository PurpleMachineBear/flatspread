//! The local app: books on disk, the scanner, and a loopback-only HTTP API with its interface.

pub mod aim;
pub mod api;
mod book;
pub mod http;
pub mod library;
pub mod numbers;
pub mod reader;
pub mod scanner;
pub mod settings;
pub mod steps;
#[cfg(test)]
mod proofs;
#[cfg(test)]
mod tests;
pub mod turn;

use crate::sys::lock;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// Error texts the interface puts in better words; app.js lists the same ones.
pub mod msg {
    pub const NOT_FOUND: &str = "not found";
    pub const NOT_CONNECTED: &str = "scanner is not connected";
    pub const STILL_BUSY: &str = "pages are still being processed";
    pub const NO_PAGES: &str = "no pages to export";
    pub const TOO_LARGE: &str = "photo too large";
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub const CANCELLED: &str = "authorization cancelled";
    pub const CHANGED: &str = "the book was changed by another program";
    pub const IN_USE: &str = "another Flatspread is using this library";
    pub const CRASHED: &str = "processing stopped the program twice";
    pub const EXPORTING: &str = "another export is still running";
    pub const NO_FOLDER: &str = "the folder for exports is not there";
    pub const STOPPED: &str = "the export was stopped";
    pub const UNSAVED: &str = "photos could not be saved yet";
    pub const NO_ROOM: &str = "no room for more photos";
    pub const NOT_EMPTY: &str = "the book has pages";
}

pub struct Fail {
    pub code: u16,
    pub msg: String,
}

impl Fail {
    pub fn bad(m: impl Into<String>) -> Fail {
        Fail { code: 400, msg: m.into() }
    }
    pub fn not_found() -> Fail {
        Fail { code: 404, msg: msg::NOT_FOUND.into() }
    }
}
impl From<std::io::Error> for Fail {
    fn from(e: std::io::Error) -> Fail {
        Fail { code: 500, msg: e.to_string() }
    }
}

/// Counts changes, so that any number of listeners can wait for the next one.
#[derive(Default)]
pub struct Changes {
    n: Mutex<u64>,
    wake: Condvar,
}

impl Changes {
    pub fn bump(&self) {
        *lock(&self.n) += 1;
        self.wake.notify_all();
    }
    /// Waits until the count differs from `seen` and returns it.
    pub fn after(&self, seen: u64, most: Duration) -> u64 {
        let g = lock(&self.n);
        let r = self.wake.wait_timeout_while(g, most, |n| *n == seen);
        *r.unwrap_or_else(|e| e.into_inner()).0
    }
}
