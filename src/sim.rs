//! Plays back JPEG files as if they were pages under the scanner, turning one per capture. The
//! laser image of `x.jpg` is `x.laser.jpg`, if there is one.

use crate::core::img::{shrink, Img};
use crate::device::{Event, Queue, Source};
use crate::jpeg;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;
use std::time::Duration;

#[derive(Default)]
struct Sim {
    q: Queue,
    shoot: AtomicBool,
    stop: AtomicBool,
}

pub fn open(dir: &Path) -> Result<Arc<dyn Source>, String> {
    let mut files: Vec<_> = std::fs::read_dir(dir).map_err(|e| e.to_string())?.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "jpg") && !p.with_extension("").extension().is_some_and(|e| e == "laser")).collect();
    files.sort();
    if files.is_empty() {
        return Err("no JPEG files to play back".into());
    }
    let s = Arc::new(Sim::default());
    let me = s.clone();
    std::thread::spawn(move || {
        me.q.push(Event::Info(b"simulator".to_vec()));
        for f in files.iter().cycle() {
            let full = std::fs::read(f).unwrap_or_default();
            let small = preview(&full).unwrap_or_default();
            while !me.shoot.swap(false, SeqCst) {
                if me.stop.load(SeqCst) {
                    return me.q.close();
                }
                me.q.push(Event::Preview(small.clone()));
                std::thread::sleep(Duration::from_millis(100));
            }
            me.q.push(Event::Photo(full));
            if let Ok(b) = std::fs::read(f.with_extension("laser.jpg")) {
                me.q.push(Event::Laser(b));
            }
        }
    });
    Ok(s)
}

fn preview(b: &[u8]) -> Option<Vec<u8>> {
    let (pix, w, h) = jpeg::decode(b, 2).ok()?;
    let m = Img { w, h, pix };
    let m = shrink(&m, 1536).unwrap_or(m);
    jpeg::encode(&m.pix, m.w, m.h, 3, 75).ok()
}

impl Source for Sim {
    fn events(&self) -> &Queue {
        &self.q
    }
    fn shoot(&self) -> Result<(), String> {
        self.shoot.store(true, SeqCst);
        Ok(())
    }
    fn light(&self, step: i64) -> Result<(), String> {
        self.q.push(Event::Level(vec![(40 + 4 * step) as u8, 2]));
        Ok(())
    }
    fn close(&self) {
        self.stop.store(true, SeqCst);
        self.q.wait_closed(Duration::from_secs(2));
    }
}
