//! The neural networks (PP-OCRv5): Core ML on macOS, OpenVINO or ONNX Runtime elsewhere.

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
/// Fixed widths for accelerators that compile a model per shape (Neural Engine, Intel GPU).
const WIDTHS: [usize; 6] = [320, 640, 960, 1280, 1920, WIDEST];

pub fn open(models: &Path) -> Result<(Box<dyn Detect>, Box<dyn Read>), String> {
    #[cfg(all(target_os = "macos", not(test)))]
    if models.join("det.mlmodelc").exists() {
        return coreml::open(models);
    }
    if let Some(r) = openvino::open(models) {
        return r;
    }
    onnx::open(models)
}

fn best_letters(out: &[f32], letters: usize) -> (Vec<i32>, Vec<f32>) {
    let best = |p: &[f32]| p.iter().enumerate().fold((0, f32::MIN), |b, (i, &v)| if v > b.1 { (i as i32, v) } else { b });
    out.chunks_exact(letters).map(best).unzip()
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
            Ok(best_letters(o.get(steps * letters), letters))
        }
    }

    pub fn open(models: &Path) -> Result<(Box<dyn Detect>, Box<dyn Read>), String> {
        let letters = super::super::alphabet().len() + 1;
        let a = Api::load()?;
        Ok((Box::new(Session::open(&a, &models.join("det.onnx"))?), Box::new(Reader(Session::open(&a, &models.join("rec.onnx"))?, letters))))
    }
}

/// OpenVINO runs the same ONNX models on an Intel GPU when installed.
mod openvino {
    use super::*;
    use std::collections::HashMap;
    use std::ptr::{null, null_mut};
    use std::sync::{Arc, Mutex};

    extern "C" {
        fn dlopen(name: *const c_char, mode: c_int) -> *mut c_void;
        fn dlsym(lib: *mut c_void, name: *const c_char) -> *mut c_void;
    }

    type P = *mut c_void;
    const F32: c_int = 4;

    #[repr(C)]
    struct AvailableDevices {
        devices: *mut *mut c_char,
        size: usize,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Dim {
        min: i64,
        max: i64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct PartialShape {
        rank: Dim,
        dims: *mut Dim,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Shape {
        rank: i64,
        dims: *mut i64,
    }
    #[repr(C)]
    struct Property {
        key: *const c_char,
        value: *const c_void,
    }

    struct Api {
        core: P,
        compile_lock: Mutex<()>,
        last_err: Option<unsafe extern "C" fn() -> *const c_char>,
        err_info: Option<unsafe extern "C" fn(c_int) -> *const c_char>,
        core_free: unsafe extern "C" fn(P),
        read_model: unsafe extern "C" fn(P, *const c_char, *const c_char, *mut P) -> c_int,
        model_free: unsafe extern "C" fn(P),
        ps_static: unsafe extern "C" fn(i64, *const i64, *mut PartialShape) -> c_int,
        ps_free: unsafe extern "C" fn(*mut PartialShape),
        reshape: unsafe extern "C" fn(P, PartialShape) -> c_int,
        compile: unsafe extern "C" fn(P, P, *const c_char, usize, *mut P, ...) -> c_int,
        compile_props: Option<unsafe extern "C" fn(P, P, *const c_char, usize, *const Property, *mut P) -> c_int>,
        cm_free: unsafe extern "C" fn(P),
        create_req: unsafe extern "C" fn(P, *mut P) -> c_int,
        req_free: unsafe extern "C" fn(P),
        shape_create: unsafe extern "C" fn(i64, *const i64, *mut Shape) -> c_int,
        shape_free: unsafe extern "C" fn(*mut Shape) -> c_int,
        tensor_from_host: unsafe extern "C" fn(c_int, Shape, P, *mut P) -> c_int,
        tensor_free: unsafe extern "C" fn(P),
        set_input: unsafe extern "C" fn(P, P) -> c_int,
        infer: unsafe extern "C" fn(P) -> c_int,
        get_output: unsafe extern "C" fn(P, *mut P) -> c_int,
        tensor_size: unsafe extern "C" fn(P, *mut usize) -> c_int,
        tensor_data: unsafe extern "C" fn(P, *mut P) -> c_int,
    }
    unsafe impl Send for Api {}
    unsafe impl Sync for Api {}

    impl Drop for Api {
        fn drop(&mut self) {
            if !self.core.is_null() {
                unsafe { (self.core_free)(self.core) }
            }
        }
    }

    unsafe fn sym<T>(lib: P, name: &CStr) -> Result<T, String> {
        let p = dlsym(lib, name.as_ptr());
        if p.is_null() {
            return Err(format!("OpenVINO symbol {} is missing", name.to_string_lossy()));
        }
        Ok(std::mem::transmute_copy(&p))
    }

    unsafe fn opt_sym<T>(lib: P, name: &CStr) -> Option<T> {
        let p = dlsym(lib, name.as_ptr());
        (!p.is_null()).then(|| std::mem::transmute_copy(&p))
    }

    impl Api {
        fn load() -> Option<Result<(Arc<Api>, CString), String>> {
            let own = std::env::var("FLATSPREAD_OPENVINO").ok().filter(|s| !s.is_empty());
            let explicit = own.is_some();
            let names: Vec<&str> = match &own {
                Some(p) => vec![p.as_str()],
                None => vec!["libopenvino_c.so"],
            };
            unsafe {
                const NOW: c_int = 2;
                let lib = names.iter().filter_map(|n| CString::new(*n).ok()).map(|n| dlopen(n.as_ptr(), NOW)).find(|l| !l.is_null());
                let Some(lib) = lib else {
                    return explicit.then(|| Err("FLATSPREAD_OPENVINO could not be loaded".into()));
                };
                match Self::init(lib, explicit) {
                    Ok(Some(v)) => Some(Ok(v)),
                    Ok(None) => None,
                    Err(e) => explicit.then_some(Err(e)),
                }
            }
        }

        unsafe fn init(lib: P, explicit: bool) -> Result<Option<(Arc<Api>, CString)>, String> {
            let core_create: unsafe extern "C" fn(*mut P) -> c_int = sym(lib, c"ov_core_create")?;
            let get_devices: unsafe extern "C" fn(P, *mut AvailableDevices) -> c_int = sym(lib, c"ov_core_get_available_devices")?;
            let free_devices: unsafe extern "C" fn(*mut AvailableDevices) -> c_int = sym(lib, c"ov_available_devices_free")?;
            let mut core = null_mut();
            let api = Api {
                core: null_mut(),
                compile_lock: Mutex::new(()),
                last_err: opt_sym(lib, c"ov_get_last_err_msg"),
                err_info: opt_sym(lib, c"ov_get_error_info"),
                core_free: sym(lib, c"ov_core_free")?,
                read_model: sym(lib, c"ov_core_read_model")?,
                model_free: sym(lib, c"ov_model_free")?,
                ps_static: sym(lib, c"ov_partial_shape_create_static")?,
                ps_free: sym(lib, c"ov_partial_shape_free")?,
                reshape: sym(lib, c"ov_model_reshape_single_input")?,
                compile: sym(lib, c"ov_core_compile_model")?,
                compile_props: opt_sym(lib, c"ov_core_compile_model_props"),
                cm_free: sym(lib, c"ov_compiled_model_free")?,
                create_req: sym(lib, c"ov_compiled_model_create_infer_request")?,
                req_free: sym(lib, c"ov_infer_request_free")?,
                shape_create: sym(lib, c"ov_shape_create")?,
                shape_free: sym(lib, c"ov_shape_free")?,
                tensor_from_host: sym(lib, c"ov_tensor_create_from_host_ptr")?,
                tensor_free: sym(lib, c"ov_tensor_free")?,
                set_input: sym(lib, c"ov_infer_request_set_input_tensor")?,
                infer: sym(lib, c"ov_infer_request_infer")?,
                get_output: sym(lib, c"ov_infer_request_get_output_tensor")?,
                tensor_size: sym(lib, c"ov_tensor_get_size")?,
                tensor_data: sym(lib, c"ov_tensor_data")?,
            };
            api.check(core_create(&mut core))?;
            let mut api = api;
            api.core = core;

            let mut list = AvailableDevices { devices: null_mut(), size: 0 };
            api.check(get_devices(api.core, &mut list))?;
            let devices: Vec<String> = if list.devices.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(list.devices, list.size)
                    .iter()
                    .filter(|p| !p.is_null())
                    .map(|&p| CStr::from_ptr(p).to_string_lossy().into_owned())
                    .collect()
            };
            let _ = free_devices(&mut list);

            let want = std::env::var("FLATSPREAD_OPENVINO_DEVICE").ok().filter(|s| !s.is_empty());
            let device = match want {
                Some(d) => d,
                None if devices.iter().any(|d| d == "GPU" || d.starts_with("GPU.")) => "GPU".into(),
                None => {
                    return if explicit {
                        Err(format!("OpenVINO found no GPU (available: {})", devices.join(", ")))
                    } else {
                        Ok(None)
                    };
                }
            };
            let device = CString::new(device).map_err(|e| e.to_string())?;
            Ok(Some((Arc::new(api), device)))
        }

        unsafe fn check(&self, status: c_int) -> Result<(), String> {
            if status == 0 {
                return Ok(());
            }
            if let Some(f) = self.last_err {
                let p = f();
                if !p.is_null() {
                    let s = CStr::from_ptr(p).to_string_lossy();
                    if !s.is_empty() {
                        return Err(s.into_owned());
                    }
                }
            }
            if let Some(f) = self.err_info {
                let p = f(status);
                if !p.is_null() {
                    return Err(CStr::from_ptr(p).to_string_lossy().into_owned());
                }
            }
            Err(format!("OpenVINO error {status}"))
        }
    }

    struct Compiled {
        api: Arc<Api>,
        cm: P,
        req: P,
    }
    unsafe impl Send for Compiled {}
    impl Drop for Compiled {
        fn drop(&mut self) {
            unsafe {
                (self.api.req_free)(self.req);
                (self.api.cm_free)(self.cm);
            }
        }
    }

    struct Output<'a> {
        api: &'a Api,
        tensor: P,
        data: *const f32,
    }
    impl Drop for Output<'_> {
        fn drop(&mut self) {
            unsafe { (self.api.tensor_free)(self.tensor) }
        }
    }
    impl Output<'_> {
        fn get(&self, n: usize) -> &[f32] {
            unsafe { std::slice::from_raw_parts(self.data, n) }
        }
    }

    /// Compiles each static shape on first use; dynamic GPU shapes recompile kernels per width.
    struct Model {
        api: Arc<Api>,
        path: CString,
        device: CString,
        /// The detector overflows half precision (GPU default), so it runs in 32-bit floats.
        f32_only: bool,
        built: HashMap<[usize; 4], Compiled>,
    }

    impl Model {
        fn new(api: &Arc<Api>, path: &Path, device: &CString, f32_only: bool) -> Result<Model, String> {
            let path = CString::new(path.to_string_lossy().as_bytes()).map_err(|e| e.to_string())?;
            Ok(Model { api: api.clone(), path, device: device.clone(), f32_only, built: HashMap::new() })
        }

        fn compile(&self, dims: [usize; 4]) -> Result<Compiled, String> {
            let _guard = self.api.compile_lock.lock().unwrap();
            let d = dims.map(|v| v as i64);
            unsafe {
                let mut m = null_mut();
                self.api.check((self.api.read_model)(self.api.core, self.path.as_ptr(), null(), &mut m))?;
                let mut ps = PartialShape { rank: Dim { min: 0, max: 0 }, dims: null_mut() };
                let r = self.api.check((self.api.ps_static)(4, d.as_ptr(), &mut ps)).and_then(|()| {
                    let r = self.api.check((self.api.reshape)(m, ps));
                    (self.api.ps_free)(&mut ps);
                    r
                });
                let mut cm = null_mut();
                let r = r.and_then(|()| {
                    let st = if self.f32_only {
                        if let Some(f) = self.api.compile_props {
                            let prop = Property { key: c"INFERENCE_PRECISION_HINT".as_ptr(), value: c"f32".as_ptr() as *const c_void };
                            f(self.api.core, m, self.device.as_ptr(), 1, &prop, &mut cm)
                        } else {
                            (self.api.compile)(self.api.core, m, self.device.as_ptr(), 2, &mut cm, c"INFERENCE_PRECISION_HINT".as_ptr(), c"f32".as_ptr())
                        }
                    } else {
                        (self.api.compile)(self.api.core, m, self.device.as_ptr(), 0, &mut cm)
                    };
                    self.api.check(st)
                });
                (self.api.model_free)(m);
                r?;
                let mut req = null_mut();
                if let Err(e) = self.api.check((self.api.create_req)(cm, &mut req)) {
                    (self.api.cm_free)(cm);
                    return Err(e);
                }
                Ok(Compiled { api: self.api.clone(), cm, req })
            }
        }

        fn run(&mut self, x: &mut [f32], dims: [usize; 4], count: usize) -> Result<Output<'_>, String> {
            assert_eq!(x.len(), dims.iter().product::<usize>());
            if !self.built.contains_key(&dims) {
                let c = self.compile(dims)?;
                self.built.insert(dims, c);
            }
            let req = self.built[&dims].req;
            let a = &self.api;
            let d = dims.map(|v| v as i64);
            unsafe {
                let mut shape = Shape { rank: 0, dims: null_mut() };
                a.check((a.shape_create)(4, d.as_ptr(), &mut shape))?;
                let mut tin = null_mut();
                let r = a.check((a.tensor_from_host)(F32, shape, x.as_mut_ptr() as P, &mut tin));
                let _ = (a.shape_free)(&mut shape);
                r?;
                let r = a.check((a.set_input)(req, tin)).and_then(|()| a.check((a.infer)(req)));
                (a.tensor_free)(tin);
                r?;
                let mut tout = null_mut();
                a.check((a.get_output)(req, &mut tout))?;
                let mut o = Output { api: a, tensor: tout, data: null() };
                let mut n = 0usize;
                a.check((a.tensor_size)(tout, &mut n))?;
                if n != count {
                    return Err("unexpected result".into());
                }
                let mut ptr = null_mut();
                a.check((a.tensor_data)(tout, &mut ptr))?;
                o.data = ptr as *const f32;
                Ok(o)
            }
        }
    }

    impl Detect for Model {
        fn run(&mut self, x: &mut [f32], w: usize, h: usize) -> Result<Vec<f32>, String> {
            Ok(Model::run(self, x, [1, 3, h, w], w * h)?.get(w * h).to_vec())
        }
    }

    struct Reader(Model, usize);
    impl Read for Reader {
        fn shape(&self, w: usize) -> (usize, usize) {
            (4, WIDTHS.into_iter().find(|&k| k >= w + AFTER).unwrap_or(WIDEST))
        }
        fn run(&mut self, x: &mut [f32], n: usize, w: usize) -> Result<(Vec<i32>, Vec<f32>), String> {
            let (steps, letters) = (n * w / 8, self.1);
            let o = self.0.run(x, [n, 3, HIGH, w], steps * letters)?;
            Ok(best_letters(o.get(steps * letters), letters))
        }
    }

    pub fn open(models: &Path) -> Option<Result<(Box<dyn Detect>, Box<dyn Read>), String>> {
        let (a, device) = match Api::load()? {
            Ok(v) => v,
            Err(e) => return Some(Err(e)),
        };
        let letters = super::super::alphabet().len() + 1;
        let open = || -> Result<(Box<dyn Detect>, Box<dyn Read>), String> {
            Ok((
                Box::new(Model::new(&a, &models.join("det.onnx"), &device, true)?),
                Box::new(Reader(Model::new(&a, &models.join("rec.onnx"), &device, false)?, letters)),
            ))
        };
        Some(open())
    }
}
