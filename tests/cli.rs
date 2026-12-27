//! Starts the finished program the way people and the system do.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::process::{Command, Output, Stdio};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_flatspread")).args(args).output().unwrap()
}

#[test]
fn wrong_arguments_are_explained() {
    for a in [&["-nonsense"][..], &["stray"], &["-library"], &["-no-window", "-listen"]] {
        let o = run(a);
        assert_eq!(o.status.code(), Some(1), "{a:?}");
        assert!(String::from_utf8_lossy(&o.stderr).contains("usage: "), "{a:?}");
    }
}

#[test]
fn only_this_computer_is_served() {
    for a in ["0.0.0.0:0", "nowhere"] {
        let o = run(&["-no-window", "-listen", a]);
        assert!(o.status.code() == Some(1) && o.stdout.is_empty(), "{a}");
    }
}

/// It prints its address, answers there, keeps out whoever does not know the key, and ends
/// cleanly when told to.
#[test]
fn it_starts_answers_and_quits() {
    let dir = std::env::temp_dir().join(format!("cli-test-{}", std::process::id()));
    let mut p = Command::new(env!("CARGO_BIN_EXE_flatspread")).arg("-no-window").arg(format!("--library={}", dir.display())).stdout(Stdio::piped()).spawn().unwrap();
    let mut line = String::new();
    BufReader::new(p.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let (host, path) = line.trim().strip_prefix("http://").unwrap().split_once('/').unwrap();
    let get = |path: &str| {
        let mut c = TcpStream::connect(host).unwrap();
        write!(c, "GET /{path} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n").unwrap();
        let mut s = Vec::new();
        let _ = c.read_to_end(&mut s);
        String::from_utf8_lossy(&s).into_owned()
    };
    let first = get(path);
    assert!(first.starts_with("HTTP/1.1 200") || first.starts_with("HTTP/1.1 30"), "{first}");
    assert!(get("api/state").starts_with("HTTP/1.1 403"));
    assert!(Command::new("kill").arg(p.id().to_string()).status().unwrap().success());
    assert_eq!(p.wait().unwrap().code(), Some(0));
    assert!(dir.is_dir());
    std::fs::remove_dir_all(dir).unwrap();
}
