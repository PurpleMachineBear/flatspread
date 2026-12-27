//! Runs the image core over photos with every option set: compare OUTDIR VARIANT|"" photo.jpg...
//! Earlier photos of the same pages may be named after a plus: photo.jpg+earlier.jpg
#![allow(dead_code, unused_imports)]
#[path = "../src/buf.rs"]
mod buf;
#[path = "../src/core/mod.rs"]
mod core;
#[path = "../src/jpeg.rs"]
mod jpeg;
#[path = "../src/par.rs"]
mod par;
#[path = "../src/px.rs"]
mod px;
#[path = "../src/sys.rs"]
mod sys;
#[global_allocator]
static ALLOC: sys::Alloc = sys::Alloc;
use crate::core::{layout::PageMode, pipeline::ColorMode, Options};
use std::io::Write;

fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let d = Options::default;
    let v = [
        d(),
        Options { color: ColorMode::Bw, ..d() },
        Options { color: ColorMode::Gray, turn: 90, ..d() },
        Options { color: ColorMode::Photo, swap_lr: true, ..d() },
        Options { rotate: 90, ..d() },
        Options { rotate: 180, turn: 270, trim: 0.0, ..d() },
        Options { flatten: false, fingers: false, ..d() },
        Options { pages: PageMode::Single, edges: false, specks: false, ..d() },
        Options { pages: PageMode::Double, quality: 95, trim: 0.03, ..d() },
        Options { specks: false, ..d() },
    ];
    let mut log = std::fs::File::create(format!("{}/log", a[0])).unwrap();
    let mut sum = [0.0; 4];
    for f in &a[2..] {
        let (f, before) = f.split_once('+').map_or((f.as_str(), Vec::new()), |(f, b)| (f, b.split('+').collect()));
        let read = |f: &str| Some((std::fs::read(f).ok()?, std::fs::read(f.replace(".jpg", ".laser.jpg")).ok()));
        let older = |k: usize| before.get(k).and_then(|f| read(f));
        let (photo, laser) = read(f).unwrap();
        let calib = std::fs::read(std::path::Path::new(f).with_file_name("../laser-calibration.bin")).ok();
        let name = std::path::Path::new(f).file_stem().unwrap().to_string_lossy().to_string();
        for (k, o) in v.iter().enumerate() {
            if !a[1].is_empty() && a[1] != k.to_string() { continue; }
            match core::process(&photo, laser.as_deref(), calib.as_deref(), &[], &older, o) {
                Err(e) => writeln!(log, "{name} {k} {e}").unwrap(),
                Ok((pages, t)) => {
                    for (s, d) in sum.iter_mut().zip([t.decode, t.detect, t.render, t.total]) { *s += d.as_secs_f64() * 1e3; }
                    for (i, p) in pages.iter().enumerate() {
                        let bits = p.bits.clone().unwrap_or_default();
                        writeln!(log, "{name} {k} {} {}x{} laser={} finger={} covered={} blurred={} glare={} bits={} dpi={:.0}", p.side.code(), p.w, p.h, p.laser, p.finger, p.covered, p.blurred, p.glare, bits.len(), p.dpi.unwrap_or(0.0)).unwrap();
                        std::fs::write(format!("{}/{name}_{k}_{i}.jpg", a[0]), [&p.jpeg[..], &bits].concat()).unwrap();
                    }
                }
            }
        }
    }
    println!("decode {:.0} detect {:.0} render {:.0} total {:.0} ms", sum[0], sum[1], sum[2], sum[3]);
}
