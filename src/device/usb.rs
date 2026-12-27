//! Minimal UVC capture for the CZUR scanner over libusb: isochronous or bulk.
//!
//! Any thread that makes a libusb call may end up running the callbacks, so everything they
//! touch is atomic or behind a mutex, and nothing here forms a `&mut` to shared state.

use super::assembler::Assembler;
use super::{Event, Queue, Source, MAX_LIGHT};
use crate::sys::lock;
use std::ffi::{c_char, c_int, c_long, c_uchar, c_uint, c_void, CStr};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

const VID: u16 = 0x04fc;
const PID: u16 = 0x6333;
const UNIT: u16 = 1;
const PREVIEW_W: usize = 1536;
const PREVIEW_H: usize = 1152;
const TRANSFERS: usize = 16;
const PACKETS: usize = 32;

pub const GONE: &str = "scanner disconnected";
pub const ABSENT: &str = "scanner not found or held by another program";

mod ffi {
    use super::*;

    #[repr(C)]
    pub struct Packet {
        pub length: c_uint,
        pub actual: c_uint,
        pub status: c_int,
    }
    #[repr(C)]
    pub struct Transfer {
        pub dev: *mut c_void,
        pub flags: u8,
        pub endpoint: c_uchar,
        pub kind: c_uchar,
        pub timeout: c_uint,
        pub status: c_int,
        pub length: c_int,
        pub actual: c_int,
        pub callback: Option<extern "C" fn(*mut Transfer)>,
        pub user: *mut c_void,
        pub buffer: *mut c_uchar,
        pub packets: c_int,
        pub packet: [Packet; 0],
    }
    #[repr(C)]
    pub struct Endpoint {
        pub len: u8,
        pub kind: u8,
        pub address: u8,
        pub attributes: u8,
        pub max_packet: u16,
        pub interval: u8,
        pub refresh: u8,
        pub synch: u8,
        pub extra: *const c_uchar,
        pub extra_len: c_int,
    }
    #[repr(C)]
    pub struct Setting {
        pub len: u8,
        pub kind: u8,
        pub number: u8,
        pub alternate: u8,
        pub endpoints: u8,
        pub class: u8,
        pub subclass: u8,
        pub protocol: u8,
        pub name: u8,
        pub endpoint: *const Endpoint,
        pub extra: *const c_uchar,
        pub extra_len: c_int,
    }
    #[repr(C)]
    pub struct Interface {
        pub setting: *const Setting,
        pub settings: c_int,
    }
    #[repr(C)]
    pub struct Config {
        pub len: u8,
        pub kind: u8,
        pub total: u16,
        pub interfaces: u8,
        pub value: u8,
        pub name: u8,
        pub attributes: u8,
        pub power: u8,
        pub interface: *const Interface,
        pub extra: *const c_uchar,
        pub extra_len: c_int,
    }
    /// struct timeval; the padding covers the shorter microseconds of macOS.
    #[repr(C)]
    pub struct Timeval {
        pub sec: c_long,
        #[cfg(target_os = "macos")]
        pub usec: i32,
        #[cfg(not(target_os = "macos"))]
        pub usec: c_long,
    }

    // build.rs has the C compiler check the same numbers against libusb.h.
    const _: () = {
        use std::mem::{offset_of, size_of};
        assert!(offset_of!(Transfer, callback) == 32 && offset_of!(Transfer, packets) == 56 && offset_of!(Transfer, packet) == 60);
        assert!(size_of::<Packet>() == 12);
        assert!(offset_of!(Endpoint, max_packet) == 4 && size_of::<Endpoint>() == 32);
        assert!(offset_of!(Setting, endpoint) == 16 && size_of::<Setting>() == 40);
        assert!(size_of::<Interface>() == 16);
        assert!(offset_of!(Config, interface) == 16 && size_of::<Config>() == 40);
    };

    #[cfg_attr(target_os = "macos", link(name = "usb-1.0", kind = "static"), link(name = "IOKit", kind = "framework"), link(name = "CoreFoundation", kind = "framework"), link(name = "Security", kind = "framework"))]
    #[cfg_attr(not(target_os = "macos"), link(name = "usb-1.0"))]
    extern "C" {
        pub fn libusb_init(ctx: *mut *mut c_void) -> c_int;
        pub fn libusb_exit(ctx: *mut c_void);
        pub fn libusb_error_name(e: c_int) -> *const c_char;
        pub fn libusb_open_device_with_vid_pid(ctx: *mut c_void, vid: u16, pid: u16) -> *mut c_void;
        pub fn libusb_close(h: *mut c_void);
        pub fn libusb_get_device(h: *mut c_void) -> *mut c_void;
        pub fn libusb_set_auto_detach_kernel_driver(h: *mut c_void, on: c_int) -> c_int;
        pub fn libusb_get_active_config_descriptor(dev: *mut c_void, c: *mut *const Config) -> c_int;
        pub fn libusb_free_config_descriptor(c: *const Config);
        pub fn libusb_claim_interface(h: *mut c_void, n: c_int) -> c_int;
        pub fn libusb_release_interface(h: *mut c_void, n: c_int) -> c_int;
        pub fn libusb_set_interface_alt_setting(h: *mut c_void, n: c_int, alt: c_int) -> c_int;
        pub fn libusb_control_transfer(h: *mut c_void, kind: u8, req: u8, val: u16, idx: u16, b: *mut c_uchar, n: u16, ms: c_uint) -> c_int;
        pub fn libusb_alloc_transfer(packets: c_int) -> *mut Transfer;
        pub fn libusb_free_transfer(t: *mut Transfer);
        pub fn libusb_submit_transfer(t: *mut Transfer) -> c_int;
        pub fn libusb_cancel_transfer(t: *mut Transfer) -> c_int;
        pub fn libusb_handle_events_timeout_completed(ctx: *mut c_void, tv: *mut Timeval, done: *mut c_int) -> c_int;
    }
}
use ffi::*;

const COMPLETED: c_int = 0;
const TIMED_OUT: c_int = 2;
const NO_DEVICE: c_int = 5;
const ISO: u8 = 1;
const BULK: u8 = 2;
const INTERRUPT: u8 = 3;

fn check(what: &str, r: c_int) -> Result<c_int, String> {
    if r < 0 {
        let name = unsafe { CStr::from_ptr(libusb_error_name(r)) };
        return Err(format!("{what}: {}", name.to_string_lossy()));
    }
    Ok(r)
}

/// What the callbacks use. It lives until no transfer can call back any more.
struct Shared {
    q: Queue,
    asm: Mutex<Assembler>,
    live: AtomicI32, // transfers in flight, video and status
    video: AtomicI32,
    stop: AtomicBool,
    gone: AtomicBool,
    want: Mutex<Want>,
    wake: Condvar,
    due: Mutex<Option<Instant>>, // when a photo was asked for that has not come yet
}

#[derive(Default)]
struct Want {
    shoot: bool,
    light: Option<i64>,
    stop: bool,
}

impl Shared {
    fn payload(&self, a: &mut Assembler, p: &[u8]) {
        a.payload(p, Instant::now(), &mut |e| self.push(e));
    }
    fn push(&self, e: Event) {
        if matches!(e, Event::Photo(_)) {
            *lock(&self.due) = None;
        }
        self.q.push(e);
    }
    /// Whether a capture is on its way.
    fn expecting(&self) -> bool {
        lock(&self.asm).receiving() || lock(&self.due).is_some_and(|t| t.elapsed() < Duration::from_secs(4))
    }
    fn flush(&self, force: bool) {
        lock(&self.asm).flush(Instant::now(), force, &mut |e| self.push(e));
    }
}

/// The open device. Handles are plain pointers that libusb allows any thread to use.
struct Device {
    ctx: *mut c_void,
    h: *mut c_void,
    s: Arc<Shared>,
    transfers: Vec<*mut Transfer>,
    video_if: c_int,
    alt: c_int,
    claimed: Vec<c_int>,
}
unsafe impl Send for Device {}
unsafe impl Sync for Device {}

extern "C" fn video_done(t: *mut Transfer) {
    // SAFETY: libusb passes the transfer we submitted; its user pointer is a Shared that
    // outlives every transfer.
    unsafe {
        let s = &*((*t).user as *const Shared);
        if (*t).status == COMPLETED {
            let ok = catch_unwind(AssertUnwindSafe(|| {
                let mut a = lock(&s.asm);
                if (*t).kind != ISO {
                    return s.payload(&mut a, std::slice::from_raw_parts((*t).buffer, (*t).actual.max(0) as usize));
                }
                let packets = std::slice::from_raw_parts(&raw const (*t).packet as *const Packet, (*t).packets as usize);
                let mut at = 0;
                for p in packets {
                    if p.status == COMPLETED && p.actual > 0 && p.actual <= p.length {
                        s.payload(&mut a, std::slice::from_raw_parts((*t).buffer.add(at), p.actual as usize));
                    } else if p.status != COMPLETED {
                        a.lose();
                    }
                    at += p.length as usize;
                }
            }));
            if ok.is_err() {
                s.gone.store(true, SeqCst);
            }
        } else if (*t).status == NO_DEVICE {
            s.gone.store(true, SeqCst);
        }
        if !s.stop.load(SeqCst) && !s.gone.load(SeqCst) && libusb_submit_transfer(t) == 0 {
            return;
        }
        s.video.fetch_sub(1, SeqCst);
        s.live.fetch_sub(1, SeqCst);
    }
}

/// Buttons and control changes arrive on the control interface's interrupt endpoint.
extern "C" fn status_done(t: *mut Transfer) {
    // SAFETY: as in video_done.
    unsafe {
        let s = &*((*t).user as *const Shared);
        if (*t).status == COMPLETED && (*t).actual > 0 {
            let b = std::slice::from_raw_parts((*t).buffer, (*t).actual as usize).to_vec();
            let _ = catch_unwind(AssertUnwindSafe(|| s.q.push(Event::Status(b))));
        }
        let fine = matches!((*t).status, COMPLETED | TIMED_OUT);
        if fine && !s.stop.load(SeqCst) && !s.gone.load(SeqCst) && libusb_submit_transfer(t) == 0 {
            return;
        }
        s.live.fetch_sub(1, SeqCst);
    }
}

/// Every setting of every interface.
unsafe fn settings<'a>(d: *const Config) -> impl Iterator<Item = &'a Setting> {
    let all: &'a [Interface] = std::slice::from_raw_parts((*d).interface, (*d).interfaces as usize);
    all.iter().filter(|i| i.settings > 0).flat_map(|i| std::slice::from_raw_parts(i.setting, i.settings as usize))
}
unsafe fn endpoints(s: &Setting) -> &[Endpoint] {
    if s.endpoints == 0 { &[] } else { std::slice::from_raw_parts(s.endpoint, s.endpoints as usize) }
}

/// Something that is read from the scanner again and again, for its changes.
#[derive(Default)]
struct Watch {
    last: Vec<u8>,
    failed: u8,
}
impl Watch {
    /// A scanner that does not answer is left alone.
    fn silent(&self) -> bool {
        self.failed >= 5
    }
    fn changed(&mut self, now: Result<Vec<u8>, String>) -> Option<Vec<u8>> {
        let Ok(now) = now else {
            self.failed += 1;
            return None;
        };
        self.failed = 0;
        (now != self.last).then(|| {
            self.last.clone_from(&now);
            now
        })
    }
}

struct Mode {
    interface: u8,
    endpoint: u8,
    format: u8,
    frame: u8,
}

/// Finds the MJPEG format and the preview frame size in the streaming descriptors.
unsafe fn find_mode(d: *const Config) -> Option<Mode> {
    let s = settings(d).find(|s| s.alternate == 0 && s.class == 14 && s.subclass == 2)?;
    let mut m = Mode { interface: s.number, endpoint: 0, format: 0, frame: 0 };
    if s.extra_len <= 0 {
        return None;
    }
    let mut e = std::slice::from_raw_parts(s.extra, s.extra_len as usize);
    let mut format = 0;
    while e.len() > 2 && e[0] >= 3 && e[0] as usize <= e.len() {
        let (x, rest) = e.split_at(e[0] as usize);
        match x[2] {
            1 if x.len() > 6 => m.endpoint = x[6],
            6 if x.len() > 3 => format = x[3], // MJPEG format
            4 | 16 => format = 0,              // other formats
            7 if format != 0 && x.len() >= 9 && x[5..9] == [PREVIEW_W as u8, (PREVIEW_W >> 8) as u8, PREVIEW_H as u8, (PREVIEW_H >> 8) as u8] => (m.format, m.frame) = (format, x[3]),
            _ => {}
        }
        e = rest;
    }
    (m.frame != 0 && m.endpoint != 0).then_some(m)
}

impl Device {
    fn control(&self, kind: u8, req: u8, val: u16, idx: u16, b: &mut [u8]) -> c_int {
        unsafe { libusb_control_transfer(self.h, kind, req, val, idx, b.as_mut_ptr(), b.len() as u16, 2000) }
    }
    fn set(&self, sel: u16, b: &[u8]) -> Result<(), String> {
        let r = self.control(0x21, 0x01, sel << 8, UNIT << 8, &mut b.to_vec());
        check(&format!("control 0x{sel:02x}"), r).map(|_| ())
    }
    fn get(&self, sel: u16, n: usize) -> Result<Vec<u8>, String> {
        let mut b = vec![0u8; n];
        let r = check(&format!("control 0x{sel:02x}"), self.control(0xa1, 0x81, sel << 8, UNIT << 8, &mut b))?;
        b.truncate(r as usize);
        Ok(b)
    }

    fn open() -> Result<Device, String> {
        let s = Shared {
            q: Queue::default(),
            asm: Mutex::new(Assembler::new(PREVIEW_W)),
            live: AtomicI32::new(0),
            video: AtomicI32::new(0),
            stop: AtomicBool::new(false),
            gone: AtomicBool::new(false),
            want: Mutex::default(),
            wake: Condvar::new(),
            due: Mutex::default(),
        };
        let mut d = Device { ctx: null_mut(), h: null_mut(), s: Arc::new(s), transfers: Vec::new(), video_if: 0, alt: 0, claimed: Vec::new() };
        unsafe {
            check("libusb", libusb_init(&mut d.ctx))?;
            d.h = libusb_open_device_with_vid_pid(d.ctx, VID, PID);
            if d.h.is_null() {
                return Err(ABSENT.into());
            }
            libusb_set_auto_detach_kernel_driver(d.h, 1);
            let mut c = null();
            check("descriptor", libusb_get_active_config_descriptor(libusb_get_device(d.h), &mut c))?;
            let r = d.start(c);
            libusb_free_config_descriptor(c);
            r?;
        }
        Ok(d)
    }

    unsafe fn start(&mut self, c: *const Config) -> Result<(), String> {
        let m = find_mode(c).ok_or(format!("preview mode {PREVIEW_W}x{PREVIEW_H} not offered"))?;
        check("claim control", libusb_claim_interface(self.h, 0))?;
        self.claimed.push(0);
        self.video_if = m.interface as c_int;
        check("claim video", libusb_claim_interface(self.h, self.video_if))?;
        self.claimed.push(self.video_if);

        let mut p = [0u8; 26];
        (p[0], p[2], p[3]) = (1, m.format, m.frame);
        p[4..8].copy_from_slice(&500_000u32.to_le_bytes()); // 20 fps
        for (kind, req, val) in [(0x21, 0x01, 0x100), (0xa1, 0x81, 0x100), (0x21, 0x01, 0x200)] {
            check("negotiate", self.control(kind, req, val, m.interface as u16, &mut p))?;
        }
        let want = u32::from_le_bytes([p[22], p[23], p[24], p[25]]) as usize;

        let (mut size, mut iso) = (0, false);
        for s in settings(c).filter(|s| s.number == m.interface) {
            for e in endpoints(s).iter().filter(|e| e.address == m.endpoint) {
                if e.attributes & 3 == BULK {
                    (size, iso, self.alt) = (want, false, s.alternate as c_int);
                    continue;
                }
                let n = (e.max_packet as usize & 0x7ff) * (1 + (e.max_packet as usize >> 11 & 3));
                // Smallest bandwidth that satisfies the device, else the largest there is.
                if size == 0 || (size < want && n > size) || (n >= want && n < size) {
                    (size, self.alt) = (n, s.alternate as c_int);
                }
                iso = true;
            }
        }
        if size == 0 || size > 8 << 20 {
            return Err("no usable video endpoint".into());
        }
        if iso {
            check("bandwidth", libusb_set_interface_alt_setting(self.h, self.video_if, self.alt))?;
        }
        if let Some(e) = settings(c).filter(|s| s.alternate == 0 && s.number == 0).flat_map(|s| endpoints(s)).find(|e| e.attributes & 3 == INTERRUPT && e.address & 0x80 != 0) {
            let n = e.max_packet as usize & 0x7ff;
            if (1..=64).contains(&n) {
                let r = self.submit(e.address, INTERRUPT, n, 0, 0, status_done); // only for buttons
                self.s.q.push(Event::Status(format!("listening for buttons: {r:?}").into_bytes()));
            }
        }
        let mut last = Ok(());
        for _ in 0..TRANSFERS {
            let (kind, packets) = if iso { (ISO, PACKETS) } else { (BULK, 0) };
            let r = self.submit(m.endpoint, kind, size, packets, 5000, video_done);
            if r.is_ok() {
                self.s.video.fetch_add(1, SeqCst);
            }
            last = last.and(r);
        }
        if self.s.video.load(SeqCst) <= 0 {
            return last.and(Err("stream: no transfers".into()));
        }
        Ok(())
    }

    unsafe fn submit(&mut self, endpoint: u8, kind: u8, size: usize, packets: usize, timeout: c_uint, callback: extern "C" fn(*mut Transfer)) -> Result<(), String> {
        let t = libusb_alloc_transfer(packets as c_int);
        if t.is_null() {
            return Err("stream: out of memory".into());
        }
        let len = size * packets.max(1);
        let buffer = Box::into_raw(vec![0u8; len].into_boxed_slice()) as *mut u8;
        (*t).dev = self.h;
        (*t).endpoint = endpoint;
        (*t).kind = kind;
        (*t).timeout = timeout;
        (*t).buffer = buffer;
        (*t).length = len as c_int;
        (*t).packets = packets as c_int;
        (*t).user = Arc::as_ptr(&self.s) as *mut c_void;
        (*t).callback = Some(callback);
        for i in 0..packets {
            (*(&raw mut (*t).packet as *mut Packet).add(i)).length = size as c_uint;
        }
        self.transfers.push(t);
        self.s.live.fetch_add(1, SeqCst);
        check("stream", libusb_submit_transfer(t)).map(|_| ()).inspect_err(|_| {
            self.s.live.fetch_sub(1, SeqCst);
        })
    }

    /// Handles USB events for up to a tenth of a second.
    fn poll(&self) {
        let mut tv = Timeval { sec: 0, usec: 100_000 };
        unsafe { libusb_handle_events_timeout_completed(self.ctx, &mut tv, null_mut()) };
    }

    /// Reads the version, enables the buttons and fetches the laser calibration.
    fn setup(&self) {
        let q = &self.s.q;
        if self.set(0x1d, &frame(0x40, &[0x7a, 0x10])).is_ok() {
            if let Some(v) = self.get(0x1d, 0x40).ok().and_then(|b| b.split(|&c| c == b'"').nth(1).map(|v| v.to_vec())) {
                q.push(Event::Info(v));
            }
        }
        if let Err(e) = self.set(0x14, &frame(0x100, &[0x7a, 0x10, 0x9e, 1, 0xa7])) {
            q.push(Event::error(e)); // hardware button and pedal
        }
        q.push(match self.calibration() {
            Ok(b) => Event::Calib(b),
            Err(e) => Event::error(format!("laser calibration: {e}")),
        });
    }

    fn calibration(&self) -> Result<Vec<u8>, String> {
        const N: usize = 0x1000;
        self.set(0x18, &frame(N, &[0, 0x10]))?;
        let b = self.get(0x18, N)?;
        if b.len() < 2 {
            return Err("no length".into());
        }
        let size = u16::from_le_bytes([b[0], b[1]]) as usize;
        self.set(0x18, &frame(N, &[0, 0x20]))?;
        let mut out = Vec::new();
        while out.len() < size {
            let b = self.get(0x18, N.min(size - out.len()))?;
            if b.is_empty() {
                return Err("short read".into());
            }
            out.extend(b);
        }
        Ok(out)
    }

    /// Carries out requests, one at a time, until asked to stop.
    fn controls(&self) {
        self.setup();
        // The keys show 7a 60 while the shutter key is down; what the other keys show is not known,
        // so every change is handed on to be written down.
        let (mut keys, mut level) = (Watch::default(), Watch::default());
        let (mut look, mut manual) = (Instant::now(), false);
        loop {
            let mut w = lock(&self.s.want);
            while !w.stop && !w.shoot && w.light.is_none() {
                if keys.silent() && level.silent() {
                    w = self.s.wake.wait(w).unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                w = self.s.wake.wait_timeout(w, Duration::from_millis(100)).unwrap_or_else(|e| e.into_inner()).0;
                if w.stop || w.shoot || w.light.is_some() {
                    break;
                }
                drop(w);
                // Not while a photo is on its way.
                if !self.s.expecting() {
                    if let Some(b) = (!keys.silent()).then(|| keys.changed(self.get(0x03, 8))).flatten() {
                        self.s.q.push(Event::Status([b"keys ", &b[..]].concat()));
                    }
                    if !level.silent() && look.elapsed() >= LOOK {
                        look = Instant::now();
                        if let Some(b) = level.changed(self.get(0x1a, 256).and_then(|b| level_of(&b))) {
                            self.s.q.push(Event::Level(b));
                        }
                    }
                }
                w = lock(&self.s.want);
            }
            if w.stop {
                drop(w);
                if manual {
                    let _ = self.set(0x0f, &by_hand(false)); // for whoever uses the scanner next
                }
                return;
            }
            let (light, shoot) = (w.light.take(), std::mem::take(&mut w.shoot));
            drop(w);
            if let Some(step) = light {
                manual = step != 0;
                if let Err(e) = light_frames(step).iter().try_for_each(|b| self.set(0x0f, b)) {
                    self.s.q.push(Event::error(e));
                }
            }
            if shoot {
                *lock(&self.s.due) = Some(Instant::now());
                if let Err(e) = self.set(0x0a, &[0x7a, 0x10, 0xa9, 0, 0xa7]) {
                    *lock(&self.s.due) = None;
                    self.s.q.push(Event::error(e));
                }
            }
        }
    }

    fn run(self) {
        let s = self.s.clone();
        std::thread::scope(|t| {
            t.spawn(|| {
                let _ = catch_unwind(AssertUnwindSafe(|| self.controls()));
            });
            let mut asked = None; // when it was asked to stop
            loop {
                if lock(&s.want).stop {
                    let asked: &Instant = asked.get_or_insert_with(Instant::now);
                    if s.gone.load(SeqCst) || !s.expecting() || asked.elapsed() > Duration::from_secs(3) {
                        break;
                    }
                }
                self.poll();
                if s.video.load(SeqCst) <= 0 || s.gone.load(SeqCst) {
                    s.q.push(Event::error(GONE));
                    s.end();
                }
                s.flush(false);
            }
        });
        s.flush(true); // a photo may still be waiting for its laser image
        drop(self);
        s.flush(true);
        s.q.close();
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        self.s.stop.store(true, SeqCst);
        unsafe {
            for &t in &self.transfers {
                libusb_cancel_transfer(t);
            }
            let end = Instant::now() + Duration::from_secs(3);
            while self.s.live.load(SeqCst) > 0 && Instant::now() < end {
                self.poll();
            }
            if self.s.live.load(SeqCst) > 0 {
                std::mem::forget(self.s.clone()); // a transfer may still call back: leave it all
                return;
            }
            for &t in &self.transfers {
                drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut((*t).buffer, (*t).length as usize)));
                libusb_free_transfer(t);
            }
            if self.alt != 0 {
                libusb_set_interface_alt_setting(self.h, self.video_if, 0);
            }
            for &i in &self.claimed {
                libusb_release_interface(self.h, i);
            }
            if !self.h.is_null() {
                libusb_close(self.h);
            }
            if !self.ctx.is_null() {
                libusb_exit(self.ctx);
            }
        }
    }
}

impl Shared {
    fn end(&self) {
        lock(&self.want).stop = true;
        self.wake.notify_all();
    }
}

fn frame(n: usize, b: &[u8]) -> Vec<u8> {
    let mut o = b.to_vec();
    o.resize(n, 0);
    o
}

/// Whether the exposure is set by hand; else the scanner has its own way.
fn by_hand(on: bool) -> [u8; 5] {
    [0x7a, 0x10, 0x99, if on { 2 } else { 0 }, 0xa7]
}

/// Sets the exposure: 2000 is the usual value, and smaller ones lie toward the bright end. A value
/// is meant for exposure by hand, so that is switched on first, and off again at 0.
fn light_frames(step: i64) -> [Vec<u8>; 2] {
    let v = (2000 - 350 * step.clamp(-MAX_LIGHT, MAX_LIGHT)) as u16;
    let value = vec![0x7a, 0x30, 0xb9, v as u8, (v >> 8) as u8, 0xa7];
    if step == 0 { [value, by_hand(false).into()] } else { [by_hand(true).into(), value] }
}

/// How the scanner exposes now: exposure and gain, in units of its own.
fn level_of(b: &[u8]) -> Result<Vec<u8>, String> {
    b.get(5..7).map(|b| b.to_vec()).ok_or_else(|| "no level".into())
}
const LOOK: Duration = Duration::from_secs(1);

struct Usb(Arc<Shared>);

/// Connects directly to the scanner. On macOS this needs root.
pub fn open() -> Result<Arc<dyn Source>, String> {
    let d = Device::open()?;
    let s = d.s.clone();
    std::thread::spawn(move || d.run());
    Ok(Arc::new(Usb(s)))
}

impl Source for Usb {
    fn events(&self) -> &Queue {
        &self.0.q
    }
    fn shoot(&self) -> Result<(), String> {
        lock(&self.0.want).shoot = true;
        self.0.wake.notify_all();
        Ok(())
    }
    fn light(&self, step: i64) -> Result<(), String> {
        lock(&self.0.want).light = Some(step); // only the newest level matters
        self.0.wake.notify_all();
        Ok(())
    }
    fn close(&self) {
        self.0.end();
        self.0.q.wait_closed(Duration::from_secs(8));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// By hand first and then the value; at 0 the scanner gets its own way back.
    #[test]
    fn exposure_is_switched_before_it_is_set() {
        let (on, off) = ([0x7a, 0x10, 0x99, 2, 0xa7], [0x7a, 0x10, 0x99, 0, 0xa7]);
        assert_eq!(light_frames(1), [on.to_vec(), vec![0x7a, 0x30, 0xb9, 0x72, 0x06, 0xa7]]);
        assert_eq!(light_frames(-1)[0], on);
        assert_eq!(light_frames(0), [vec![0x7a, 0x30, 0xb9, 0xd0, 0x07, 0xa7], off.to_vec()]);
        assert_eq!(level_of(&[0, 0, 0, 0, 0, 33, 4, 9]), Ok(vec![33, 4]));
        assert!(level_of(&[0; 6]).is_err());
    }

    fn shared() -> Arc<Shared> {
        Arc::new(Shared { q: Queue::default(), asm: Mutex::new(Assembler::new(160)), live: AtomicI32::new(1), video: AtomicI32::new(1), stop: AtomicBool::new(true), gone: AtomicBool::new(false), want: Mutex::default(), wake: Condvar::new(), due: Mutex::default() })
    }

    /// A finished transfer with gaps and nonsense lengths gives exactly the frame sent.
    #[test]
    fn iso_packets_become_a_frame() {
        let p: Vec<u8> = (0..160 * 120 * 3).map(|i| (i * 7) as u8).collect();
        let jpg = crate::jpeg::encode(&p, 160, 120, 3, 80).unwrap();
        let s = shared();
        const STRIDE: usize = 1024;
        let n = jpg.chunks(1000).len() * 2 + 1;
        unsafe {
            let t = libusb_alloc_transfer(n as c_int);
            let mut buf = vec![0u8; STRIDE * n];
            let packet = &raw mut (*t).packet as *mut Packet;
            for i in 0..n {
                *packet.add(i) = Packet { length: STRIDE as c_uint, actual: 0, status: 0 };
            }
            let count = jpg.chunks(1000).len();
            for (i, c) in jpg.chunks(1000).enumerate() {
                let at = i * 2 * STRIDE; // every second slot stays empty
                buf[at] = 12;
                buf[at + 1] = if i == count - 1 { 2 } else { 0 };
                buf[at + 12..at + 12 + c.len()].copy_from_slice(c);
                (*packet.add(i * 2)).actual = c.len() as c_uint + 12;
            }
            (*packet.add(n - 1)).actual = STRIDE as c_uint + 1; // beyond the slot
            ((*t).kind, (*t).packets, (*t).buffer, (*t).user) = (ISO, n as c_int, buf.as_mut_ptr(), Arc::as_ptr(&s) as *mut c_void);
            video_done(t);
            libusb_free_transfer(t);
        }
        assert_eq!(s.live.load(SeqCst), 0);
        assert!(matches!(s.q.next(), Some(Event::Preview(b)) if b == jpg));
    }

    #[test]
    fn light_stays_within_its_range() {
        let level = |n: i64| { let f = light_frames(n); let v = &f[(n != 0) as usize]; i64::from(u16::from_le_bytes([v[3], v[4]])) };
        assert!(level(1) < level(0) && level(0) < level(-1));
        assert_eq!((level(99), level(-99)), (level(MAX_LIGHT), level(-MAX_LIGHT)));
        assert!(level(MAX_LIGHT) > 0);
    }

    /// A pressed button is handed on; a scanner that has gone ends the stream.
    #[test]
    fn buttons_and_the_end_are_noticed() {
        let s = shared();
        s.live.store(2, SeqCst);
        unsafe {
            let t = libusb_alloc_transfer(0);
            let mut buf = [2u8, 1, 0, 7];
            ((*t).kind, (*t).status, (*t).actual, (*t).buffer, (*t).user) = (INTERRUPT, COMPLETED, 4, buf.as_mut_ptr(), Arc::as_ptr(&s) as *mut c_void);
            status_done(t);
            assert!(matches!(s.q.next(), Some(Event::Status(b)) if b == buf));
            (*t).status = NO_DEVICE;
            video_done(t);
            libusb_free_transfer(t);
        }
        assert!(s.gone.load(SeqCst));
        assert_eq!((s.live.load(SeqCst), s.video.load(SeqCst)), (0, 0));
    }

    #[test]
    fn changes_are_told_once() {
        let mut k = Watch::default();
        let mut see = |b: &[u8]| k.changed(Ok(b.to_vec()));
        assert_eq!(see(&[0; 8]), Some(vec![0; 8]));
        assert_eq!(see(&[0; 8]), None);
        assert!(see(&[0x7a, 0x60, 0, 0, 0, 0, 0, 0]).is_some() && see(&[0; 8]).is_some());
        (0..4).for_each(|_| assert!(k.changed(Err(String::new())).is_none() && !k.silent()));
        assert!(k.changed(Ok(vec![0; 8])).is_none(), "one answer in between is enough");
        (0..5).for_each(|_| assert!(k.changed(Err(String::new())).is_none()));
        assert!(k.silent());
    }

    /// The preview size is looked up among the frames of the MJPEG format only.
    #[test]
    fn the_preview_mode_is_found() {
        let size = |w: usize, h: usize| [w as u8, (w >> 8) as u8, h as u8, (h >> 8) as u8];
        let frame = |kind: u8, n: u8, s: [u8; 4]| [&[10, 0x24, kind, n, 0][..], &s, &[0]].concat();
        let find = |extra: &[u8]| unsafe {
            let of = |number, subclass, extra: &[u8]| Setting { len: 9, kind: 4, number, alternate: 0, endpoints: 0, class: 14, subclass, protocol: 0, name: 0, endpoint: null(), extra: extra.as_ptr(), extra_len: extra.len() as c_int };
            let (a, b) = (of(0, 1, &[]), of(1, 2, extra));
            let all = [Interface { setting: &a, settings: 1 }, Interface { setting: null(), settings: 0 }, Interface { setting: &b, settings: 1 }];
            find_mode(&Config { len: 9, kind: 2, total: 0, interfaces: 3, value: 1, name: 0, attributes: 0, power: 0, interface: all.as_ptr(), extra: null(), extra_len: 0 }).map(|m| (m.interface, m.endpoint, m.format, m.frame))
        };
        let head = [7u8, 0x24, 1, 2, 0, 0, 0x81];
        let want = size(PREVIEW_W, PREVIEW_H);
        let raw = [&[4u8, 0x24, 4, 1][..], &frame(7, 9, want)].concat(); // another format
        let mjpeg = [&[4u8, 0x24, 6, 2][..], &frame(7, 1, size(640, 480)), &frame(7, 3, want)].concat();
        assert_eq!(find(&[&head[..], &raw, &mjpeg].concat()), Some((1, 0x81, 2, 3)));
        assert_eq!(find(&[&head[..], &raw].concat()), None);
        assert_eq!(find(&mjpeg), None, "no endpoint");
        assert_eq!(find(&[]), None);
        let all = [&head[..], &raw, &mjpeg].concat();
        for n in 0..all.len() {
            find(&all[..n]); // cut short: must not read beyond
        }
    }
}
