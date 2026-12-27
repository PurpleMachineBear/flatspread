//! The neural networks (PP-OCRv5): Core ML on macOS, ONNX Runtime elsewhere.

use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::path::Path;

/// Finds text: a normalised picture in, the chance of text for every pixel out.
pub trait Detect: Send {
    fn run(&mut self, x: &mut [f32], w: usize, h: usize) -> Result<Vec<f32>, String>;
}

/// Reads strips of text 48 pixels high. For every eighth column it names the likeliest letter
/// (0 = none) and its chance.
pub trait Read: Send {
    /// The number of strips and the width that suit strips up to `w` wide.
    fn shape(&self, w: usize) -> (usize, usize);
    fn run(&mut self, x: &mut [f32], n: usize, w: usize) -> Result<(Vec<i32>, Vec<f32>), String>;
}

/// The widest strip there is.
pub const WIDEST: usize = 2880;
pub const HIGH: usize = 48;
/// Empty columns after a strip. With less the reader misses spaces, a fifth of them without any.
const AFTER: usize = 320;

pub fn open(models: &Path) -> Result<(Box<dyn Detect>, Box<dyn Read>), String> {
    #[cfg(all(target_os = "macos", not(test)))]
    if models.join("det.mlmodelc").exists() {
        return coreml::open(models);
    }
    onnx::open(models)
}

#[cfg(all(target_os = "macos", not(test)))] // the object file is linked into the app only
mod coreml {
    use super::*;

    extern "C" {
        fn ocrOpen(path: *const c_char, units: c_int, why: *mut c_char, room: isize) -> *mut c_void;
        fn ocrRun(m: *mut c_void, x: *mut f32, dims: *const isize, results: c_int, names: *const *const c_char, out: *const *mut c_void, counts: *const isize, why: *mut c_char, room: isize) -> c_int;
        fn ocrClose(m: *mut c_void);
    }
    /// On the graphics processor the same models are no faster and take four times the memory.
    const NEURAL: c_int = 3;

    struct Model(*mut c_void);
    unsafe impl Send for Model {} // Core ML models may be used from any thread
    impl Drop for Model {
        fn drop(&mut self) {
            unsafe { ocrClose(self.0) }
        }
    }

    impl Model {
        fn open(p: &Path) -> Result<Model, String> {
            let name = CString::new(p.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
            let mut why = [0u8; 400];
            let m = unsafe { ocrOpen(name.as_ptr(), NEURAL, why.as_mut_ptr() as *mut c_char, 400) };
            if m.is_null() { Err(text(&why)) } else { Ok(Model(m)) }
        }

        fn run<const N: usize>(&self, x: &mut [f32], dims: [usize; 4], out: [(&CStr, *mut c_void, usize); N]) -> Result<(), String> {
            assert_eq!(x.len(), dims.iter().product::<usize>());
            let mut why = [0u8; 400];
            let (names, to, counts) = (out.map(|o| o.0.as_ptr()), out.map(|o| o.1), out.map(|o| o.2 as isize));
            let ok = unsafe { ocrRun(self.0, x.as_mut_ptr(), dims.map(|d| d as isize).as_ptr(), N as c_int, names.as_ptr(), to.as_ptr(), counts.as_ptr(), why.as_mut_ptr() as *mut c_char, 400) };
            if ok == 0 { Err(text(&why)) } else { Ok(()) }
        }
    }

    fn text(b: &[u8]) -> String {
        CStr::from_bytes_until_nul(b).map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()
    }

    struct Finder(Model);
    impl Detect for Finder {
        fn run(&mut self, x: &mut [f32], w: usize, h: usize) -> Result<Vec<f32>, String> {
            let mut map = vec![0f32; w * h];
            self.0.run(x, [1, 3, h, w], [(c"map", map.as_mut_ptr() as *mut c_void, w * h)])?;
            Ok(map)
        }
    }

    /// The model knows only these sizes, for the sake of the Neural Engine.
    const WIDTHS: [usize; 6] = [320, 640, 960, 1280, 1920, WIDEST];
    struct Reader(Model);
    impl Read for Reader {
        fn shape(&self, w: usize) -> (usize, usize) {
            (4, WIDTHS.into_iter().find(|&k| k >= w + AFTER).unwrap_or(WIDEST))
        }
        fn run(&mut self, x: &mut [f32], n: usize, w: usize) -> Result<(Vec<i32>, Vec<f32>), String> {
            let count = n * w / 8;
            let (mut ids, mut prob) = (vec![0i32; count], vec![0f32; count]);
            self.0.run(x, [n, 3, HIGH, w], [(c"ids", ids.as_mut_ptr() as *mut c_void, count), (c"prob", prob.as_mut_ptr() as *mut c_void, count)])?;
            Ok((ids, prob))
        }
    }

    pub fn open(models: &Path) -> Result<(Box<dyn Detect>, Box<dyn Read>), String> {
        let det = Model::open(&models.join("det.mlmodelc"))?;
        let rec = Model::open(&models.join("rec.mlmodelc"))?;
        Ok((Box::new(Finder(det)), Box::new(Reader(rec))))
    }
}

/// ONNX Runtime is loaded only if it is installed; nothing else in the app needs it.
mod onnx {
    use super::*;
    use std::ptr::{null, null_mut};
    use std::sync::Arc;

    extern "C" {
        fn dlopen(name: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    type P = *mut c_void;
    /// Its functions stand in a table that only ever grows at the end.
    struct Api {
        table: *const P,
        env: P,
        memory: P,
        lib: P,
    }
    unsafe impl Send for Api {}
    unsafe impl Sync for Api {}

    macro_rules! call {
        ($a:expr, $i:literal, ($($t:ty),*), $($v:expr),*) => {{
            let f: unsafe extern "C" fn($($t),*) -> P = std::mem::transmute(*$a.table.add($i));
            $a.check(f($($v),*))
        }};
    }
    const GET_ERROR_MESSAGE: usize = 2;
    const RELEASE_STATUS: usize = 93;
    const RELEASE_VALUE: usize = 96;
    const RELEASE_SHAPE: usize = 99;
    const FLOAT: c_int = 1;

    impl Api {
        fn load() -> Result<Arc<Api>, String> {
            let own = std::env::var("FLATSPREAD_ONNXRUNTIME").ok();
            let names = own.iter().map(|s| s.as_str()).chain(["libonnxruntime.so.1", "libonnxruntime.so"]);
            unsafe {
                const NOW: c_int = 2;
                let lib = names.filter_map(|n| CString::new(n).ok()).map(|n| dlopen(n.as_ptr(), NOW)).find(|l| !l.is_null()).ok_or("ONNX Runtime is not installed")?;
                let base = dlsym(lib, c"OrtGetApiBase".as_ptr());
                if base.is_null() {
                    return Err("not an ONNX Runtime".into());
                }
                let base: unsafe extern "C" fn() -> *const [P; 2] = std::mem::transmute(base);
                let get: unsafe extern "C" fn(u32) -> *const P = std::mem::transmute((*base())[0]);
                let table = get(11); // 2022; later versions still offer it
                if table.is_null() {
                    return Err("ONNX Runtime is too old".into());
                }
                let mut a = Api { table, env: null_mut(), memory: null_mut(), lib };
                let (mut env, mut memory) = (null_mut(), null_mut());
                call!(a, 3, (c_int, *const c_char, *mut P), 3, c"flatspread".as_ptr(), &mut env)?;
                call!(a, 69, (c_int, c_int, *mut P), 1, 0, &mut memory)?;
                (a.env, a.memory) = (env, memory);
                Ok(Arc::new(a))
            }
        }

        unsafe fn check(&self, status: P) -> Result<(), String> {
            if status.is_null() {
                return Ok(());
            }
            let text: unsafe extern "C" fn(P) -> *const c_char = std::mem::transmute(*self.table.add(GET_ERROR_MESSAGE));
            let m = CStr::from_ptr(text(status)).to_string_lossy().into_owned();
            self.release(RELEASE_STATUS, status);
            Err(m)
        }
        unsafe fn release(&self, i: usize, p: P) {
            let f: unsafe extern "C" fn(P) = std::mem::transmute(*self.table.add(i));
            f(p)
        }
    }

    struct Session {
        a: Arc<Api>,
        s: P,
    }
    unsafe impl Send for Session {}

    impl Session {
        fn open(a: &Arc<Api>, p: &Path) -> Result<Session, String> {
            let name = CString::new(p.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
            unsafe {
                let (mut o, mut s) = (null_mut(), null_mut());
                call!(a, 10, (*mut P), &mut o)?;
                // It would keep the memory of every size of picture it has seen.
                call!(a, 17, (P), o)?;
                call!(a, 19, (P), o)?;
                // Only builds for NVIDIA cards have this one.
                let cuda = dlsym(a.lib, c"OrtSessionOptionsAppendExecutionProvider_CUDA".as_ptr());
                if !cuda.is_null() {
                    let f: unsafe extern "C" fn(P, c_int) -> P = std::mem::transmute(cuda);
                    let _ = a.check(f(o, 0)); // without a card, the processor does it
                }
                call!(a, 7, (P, *const c_char, P, *mut P), a.env, name.as_ptr(), o, &mut s)?;
                Ok(Session { a: a.clone(), s })
            }
        }

        fn run(&mut self, x: &mut [f32], dims: [usize; 4], count: usize) -> Result<Output<'_>, String> {
            assert_eq!(x.len(), dims.iter().product::<usize>());
            let a = &self.a;
            unsafe {
                let mut v = null_mut();
                let d = dims.map(|d| d as i64);
                call!(a, 49, (P, *mut f32, usize, *const i64, usize, c_int, *mut P), a.memory, x.as_mut_ptr(), x.len() * 4, d.as_ptr(), 4, FLOAT, &mut v)?;
                let mut out = null_mut();
                let r = call!(a, 9, (P, P, *const *const c_char, *const P, usize, *const *const c_char, usize, *mut P), self.s, null_mut(), &c"x".as_ptr(), &v, 1, &c"fetch_name_0".as_ptr(), 1, &mut out);
                a.release(RELEASE_VALUE, v);
                r?;
                let mut o = Output { a, v: out, data: null() };
                let (mut shape, mut n) = (null_mut(), 0usize);
                call!(a, 65, (P, *mut P), out, &mut shape)?;
                let r = call!(a, 64, (P, *mut usize), shape, &mut n);
                a.release(RELEASE_SHAPE, shape);
                r?;
                if n != count {
                    return Err("unexpected result".into());
                }
                call!(a, 51, (P, *mut *const f32), out, &mut o.data)?;
                Ok(o)
            }
        }
    }

    struct Output<'a> {
        a: &'a Api,
        v: P,
        data: *const f32,
    }
    impl Drop for Output<'_> {
        fn drop(&mut self) {
            unsafe { self.a.release(RELEASE_VALUE, self.v) }
        }
    }
    impl Output<'_> {
        fn get(&self, n: usize) -> &[f32] {
            unsafe { std::slice::from_raw_parts(self.data, n) }
        }
    }

    impl Detect for Session {
        fn run(&mut self, x: &mut [f32], w: usize, h: usize) -> Result<Vec<f32>, String> {
            Ok(Session::run(self, x, [1, 3, h, w], w * h)?.get(w * h).to_vec())
        }
    }

    struct Reader(Session, usize);
    impl Read for Reader {
        fn shape(&self, w: usize) -> (usize, usize) {
            (1, (w + AFTER).next_multiple_of(8))
        }
        fn run(&mut self, x: &mut [f32], n: usize, w: usize) -> Result<(Vec<i32>, Vec<f32>), String> {
            let (steps, letters) = (n * w / 8, self.1);
            let o = self.0.run(x, [n, 3, HIGH, w], steps * letters)?;
            let best = |p: &[f32]| p.iter().enumerate().fold((0, f32::MIN), |b, (i, &v)| if v > b.1 { (i as i32, v) } else { b });
            Ok(o.get(steps * letters).chunks_exact(letters).map(best).unzip())
        }
    }

    pub fn open(models: &Path) -> Result<(Box<dyn Detect>, Box<dyn Read>), String> {
        let letters = super::super::alphabet().len() + 1;
        let a = Api::load()?;
        Ok((Box::new(Session::open(&a, &models.join("det.onnx"))?), Box::new(Reader(Session::open(&a, &models.join("rec.onnx"))?, letters))))
    }
}
