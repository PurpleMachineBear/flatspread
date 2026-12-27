//! The privileged helper relays one USB source over a local socket. Its client can only take a
//! photo, step the brightness, or quit.

use super::{assembler::MAX_FRAME, Event, Queue, Source, MAX_LIGHT};
use std::ffi::c_int;
use std::io::{self, Read, Write};
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::Arc;
use std::time::Duration;

const SHOOT: u8 = b'S';
const QUIT: u8 = b'Q';
const LIGHT: u8 = b'f'; // 'a' to 'k': brightness -5 to +5

extern "C" {
    fn getpeereid(fd: c_int, uid: *mut u32, gid: *mut u32) -> c_int;
    fn geteuid() -> u32;
}

/// This process's user.
pub fn uid() -> u32 {
    unsafe { geteuid() }
}

/// The user at the other end of a connection.
#[cfg(target_os = "macos")]
pub fn peer(c: &UnixStream) -> Option<u32> {
    use std::os::fd::AsRawFd;
    let (mut u, mut g) = (0, 0);
    (unsafe { getpeereid(c.as_raw_fd(), &mut u, &mut g) } == 0).then_some(u)
}
/// Elsewhere the app opens the scanner itself, and the helper serves nobody.
#[cfg(not(target_os = "macos"))]
pub fn peer(_: &UnixStream) -> Option<u32> {
    None
}

fn write_event(w: &mut impl Write, e: &Event) -> io::Result<()> {
    let (kind, b) = e.parts();
    let n = (b.len() as u32).to_be_bytes();
    w.write_all(&[kind, n[0], n[1], n[2], n[3]])?;
    w.write_all(b)
}

fn read_event(r: &mut impl Read) -> io::Result<Event> {
    let mut h = [0u8; 5];
    r.read_exact(&mut h)?;
    let n = u32::from_be_bytes([h[1], h[2], h[3], h[4]]) as usize;
    if n > MAX_FRAME {
        return Err(io::Error::other("event too large"));
    }
    let mut b = Vec::new();
    if r.by_ref().take(n as u64).read_to_end(&mut b)? < n {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Event::from(h[0], b).ok_or_else(|| io::Error::other("unknown event"))
}

/// Tells the app why the helper cannot serve it.
pub fn refuse(mut conn: UnixStream, why: &str) {
    let _ = write_event(&mut conn, &Event::error(why));
}

/// Runs in the helper until the app or the scanner goes away.
pub fn serve(mut conn: UnixStream, src: Arc<dyn Source>) -> io::Result<()> {
    let mut commands = conn.try_clone()?;
    let s = src.clone();
    std::thread::spawn(move || {
        let mut b = [0u8; 1];
        while commands.read_exact(&mut b).is_ok() && b[0] != QUIT {
            let step = b[0] as i64 - LIGHT as i64;
            let _ = match b[0] {
                SHOOT => s.shoot(),
                _ if step.abs() <= MAX_LIGHT => s.light(step),
                _ => Ok(()),
            };
        }
        s.close();
    });
    // The queue ends only after the last capture, so quitting loses none.
    while let Some(e) = src.events().next() {
        if let Err(e) = write_event(&mut conn, &e) {
            src.close();
            src.events().wait_closed(Duration::from_secs(8));
            return Err(e);
        }
    }
    conn.shutdown(Shutdown::Both)
}

struct Client {
    conn: UnixStream,
    q: Arc<Queue>,
}

/// Wraps the app side of a bridge connection.
pub fn client(conn: UnixStream) -> io::Result<Arc<dyn Source>> {
    let q = Arc::new(Queue::default());
    let (mut r, events) = (io::BufReader::with_capacity(1 << 16, conn.try_clone()?), q.clone());
    std::thread::spawn(move || {
        loop {
            match read_event(&mut r) {
                Ok(e) => events.push(e),
                Err(e) => {
                    if e.kind() != io::ErrorKind::UnexpectedEof {
                        events.push(Event::error(e.to_string()));
                    }
                    break;
                }
            }
        }
        events.close();
    });
    Ok(Arc::new(Client { conn, q }))
}

impl Client {
    fn send(&self, b: u8) -> Result<(), String> {
        (&self.conn).write_all(&[b]).map_err(|_| "scanner disconnected".into())
    }
}

impl Source for Client {
    fn events(&self) -> &Queue {
        &self.q
    }
    fn shoot(&self) -> Result<(), String> {
        self.send(SHOOT)
    }
    fn light(&self, step: i64) -> Result<(), String> {
        self.send((LIGHT as i64 + step.clamp(-MAX_LIGHT, MAX_LIGHT)) as u8)
    }
    fn close(&self) {
        // The helper answers by sending what is left and hanging up.
        if self.send(QUIT).is_err() || !self.q.wait_closed(Duration::from_secs(9)) {
            let _ = self.conn.shutdown(Shutdown::Both);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    struct Fake {
        q: Queue,
        did: std::sync::Mutex<mpsc::Sender<i64>>,
    }
    impl Source for Fake {
        fn events(&self) -> &Queue {
            &self.q
        }
        fn shoot(&self) -> Result<(), String> {
            self.did.lock().unwrap().send(100).map_err(|e| e.to_string())
        }
        fn light(&self, n: i64) -> Result<(), String> {
            self.did.lock().unwrap().send(n).map_err(|e| e.to_string())
        }
        fn close(&self) {
            self.q.push(Event::Photo(vec![7; 3_000_000])); // still on its way when asked to stop
            self.q.close();
        }
    }

    #[test]
    fn round_trip() {
        let (a, b) = UnixStream::pair().unwrap();
        let (tx, rx) = mpsc::channel();
        let f = Arc::new(Fake { q: Queue::default(), did: tx.into() });
        let s: Arc<dyn Source> = f.clone();
        let t = std::thread::spawn(move || serve(a, s));
        let c = client(b).unwrap();
        f.q.push(Event::Photo(b"hello".to_vec()));
        assert!(matches!(c.events().next(), Some(Event::Photo(b)) if b == b"hello"));
        c.shoot().unwrap();
        c.light(-99).unwrap();
        let next = || rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!((next(), next()), (100, -MAX_LIGHT));
        c.close();
        assert!(matches!(c.events().next(), Some(Event::Photo(b)) if b.len() == 3_000_000), "the last photo was lost");
        assert!(c.events().next().is_none());
        t.join().unwrap().unwrap();
        assert!(c.shoot().is_err());
    }

    #[test]
    fn a_dead_helper_ends_the_source() {
        let (a, b) = UnixStream::pair().unwrap();
        let c = client(b).unwrap();
        drop(a);
        assert!(c.events().next().is_none());
        c.close();
    }
}
