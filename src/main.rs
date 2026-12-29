//! Flatspread: a fast, private book-scanning app for CZUR overhead scanners.

mod app;
mod buf;
mod core;
#[allow(dead_code)] // the helper uses the other half
mod device;
mod fax;
mod jpeg;
mod json;
mod lang;
mod ocr;
mod os;
mod par;
mod pdf;
mod px;
mod sim;
mod sys;
mod text;

use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

#[global_allocator]
static ALLOC: sys::Alloc = sys::Alloc;

const USAGE: &str = "usage: flatspread [options]
  -library DIR    folder for books (default ~/Flatspread)
  -simulate DIR   play back JPEGs from this folder instead of a scanner
                  (x.laser.jpg is the laser image of x.jpg)
  -listen ADDR    loopback address (default: a free port)
  -no-window      print the address instead of opening a window";

fn main() {
    // Started by the app itself; see app/reader.rs.
    if let [_, what, models] = &std::env::args_os().collect::<Vec<_>>()[..] {
        if what == "-read-text" {
            return ocr::serve(models.as_ref());
        }
    }

    static APP: OnceLock<Arc<app::api::App>> = OnceLock::new();
    sys::on_quit(|| {
        if let Some(a) = APP.get() {
            a.quit();
        }
        os::quit();
        std::process::exit(0);
    });
    let fail = |m: &str, window: bool| -> ! {
        eprintln!("flatspread: {m}");
        if window {
            os::alert(m);
        }
        std::process::exit(1)
    };

    lang::choose(os::languages());
    let mut root = std::env::home_dir().unwrap_or_default().join("Flatspread");
    // Browsers show a cookie to every port of an address, so to the pages of others who use this
    // computer, too. Linux has millions of loopback addresses; macOS one, but a window of our own.
    let own = if cfg!(target_os = "linux") { u16::from_str_radix(&sys::random_hex(2), 16).unwrap_or(0) } else { 0 };
    let [a, b] = own.to_be_bytes();
    let (mut listen, mut play, mut window) = (format!("127.{a}.{b}.1:0"), None, true);
    let mut args = std::env::args_os().skip(1);
    while let Some(a) = args.next() {
        let a = a.to_string_lossy().into_owned();
        let Some(name) = a.strip_prefix("--").or(a.strip_prefix('-')) else { fail(USAGE, false) };
        let (name, mut given) = match name.split_once('=') {
            Some((n, v)) => (n, Some(v.into())),
            None => (name, None),
        };
        let mut value = || given.take().or_else(|| args.next()).unwrap_or_else(|| fail(USAGE, false));
        match name {
            "library" => root = value().into(),
            "simulate" => play = Some(PathBuf::from(value())),
            "listen" => listen = value().to_string_lossy().into_owned(),
            "no-window" => window = false,
            _ => fail(USAGE, false),
        }
    }

    let open: app::scanner::Opener = match play {
        Some(dir) => Arc::new(move || sim::open(&dir)),
        None => Arc::new(os::connect),
    };
    let l = TcpListener::bind(&listen).unwrap_or_else(|e| fail(&format!("{listen}: {e}"), window));
    if !l.local_addr().is_ok_and(|a| a.ip().is_loopback()) {
        fail("refusing to listen beyond this computer", window);
    }
    let a = app::api::App::start(root, open, app::api::Desk { show: os::show, open: os::open, trash: os::trash, folder: if window { os::chooser() } else { None } }, l, app::reader::setup()).unwrap_or_else(|e| fail(&e, window));
    let _ = APP.set(a.clone());
    if window {
        os::window(&a);
    } else {
        println!("{}", a.url());
        loop {
            std::thread::park(); // until a signal ends the program
        }
    }
    a.quit();
}
