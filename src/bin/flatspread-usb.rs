//! The only code that runs with elevated rights: scanner in, local socket out.
#![allow(dead_code)]

#[path = "../device/mod.rs"]
mod device;
#[path = "../sys.rs"]
mod sys;

use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{exit, Command};
use std::time::Duration;

fn main() {
    let mut args = std::env::args_os().skip(1);
    let (Some(sock), None) = (args.next(), args.next()) else {
        eprintln!("started by Flatspread, not by hand");
        exit(2);
    };
    let sock = Path::new(&sock);
    // The socket must sit in a private folder of the very user who answers on it.
    let owner = sock.parent().and_then(|d| d.symlink_metadata().ok()).filter(|m| m.is_dir() && m.mode() & 0o77 == 0).map(|m| m.uid());
    let Ok(conn) = UnixStream::connect(sock) else { exit(1) };
    if owner.is_none() || device::bridge::peer(&conn) != owner {
        exit(1);
    }
    // The vendor's background helper holds the scanner. Nothing is uninstalled: launchd starts
    // it again when the vendor's app asks for it.
    if cfg!(target_os = "macos") && Command::new("/bin/launchctl").args(["kill", "SIGKILL", "system/com.czur.device.helper"]).status().is_ok_and(|s| s.success()) {
        std::thread::sleep(Duration::from_millis(1500)); // let macOS attach the device again
    }
    match device::usb::open() {
        Ok(src) => drop(device::bridge::serve(conn, src)),
        Err(e) => device::bridge::refuse(conn, &e),
    }
}
