// Numeric ONNX binding. Graph outputs own their OrtValues. Input descriptors borrow
// slices or previous OrtValues for exactly one synchronous invocation.
use super::*;
use std::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_void},
    marker::PhantomData,
    ptr::null_mut,
    rc::Rc,
};
type Ptr = *mut c_void;
#[repr(C)]
#[derive(Clone, Copy)]
struct Raw {
    data: Ptr,
    count: usize,
    kind: i32,
    rank: i32,
    shape: [i64; 16],
    owner: Ptr,
}
const EMPTY: Raw = Raw {
    data: null_mut(),
    count: 0,
    kind: 0,
    rank: 0,
    shape: [0; 16],
    owner: null_mut(),
};
const _: () = assert!(std::mem::size_of::<Raw>() == 160);
pub struct Runtime {
    _libs: Vec<Library>,
    error: unsafe extern "C" fn() -> *const c_char,
    open: unsafe extern "C" fn(*const c_void, i32, i32, *mut Ptr) -> i32,
    close: unsafe extern "C" fn(Ptr),
    run: unsafe extern "C" fn(
        Ptr,
        usize,
        *const *const c_char,
        *const Raw,
        usize,
        *const *const c_char,
        *mut Raw,
    ) -> i32,
    profile: unsafe extern "C" fn(Ptr, *mut c_char, usize) -> i32,
    release: unsafe extern "C" fn(*mut Raw, usize),
    pub device: String,
    index: i32,
}
impl Runtime {
    pub fn load(gpu: bool) -> Res<Rc<Self>> {
        Self::on(gpu, false)
    }
    pub fn on(gpu: bool, cuda: bool) -> Res<Rc<Self>> {
        if cuda {
            cuda::enable()?
        }
        unsafe {
            let mut libs = if cuda { cuda::preload() } else { vec![] };
            let mut index = -1;
            let mut device = "CPU".to_string();
            #[cfg(windows)]
            let bridge = library(root().join("native/echo_ort.dll"))?;
            #[cfg(not(windows))]
            let bridge = library(PathBuf::from(
                std::env::var_os("ECHO_DUB_BRIDGE").ok_or("Set ECHO_DUB_BRIDGE")?,
            ))?;
            let abi: unsafe extern "C" fn() -> i32 = sym(&bridge, c"echo_bridge_version")
                .map_err(|_| "Update native/echo_ort.dll together with EchoEngine.exe (2.4.0).")?;
            if abi() != 221 {
                return Err("Mismatched ONNX bridge. Extract the complete 2.4.0 update.".into());
            }
            let adapter: unsafe extern "C" fn(u32, *mut c_char, i32, *mut u32, *mut u64) -> i32 =
                sym(&bridge, c"echo_adapter")?;
            if cuda {
                index = -2;
                device = "NVIDIA CUDA 0".into()
            } else if gpu {
                let mut best = (false, 0u64);
                for i in 0..32 {
                    let (mut name, mut vendor, mut mem) = ([0i8; 512], 0, 0u64);
                    match adapter(i, name.as_mut_ptr(), 512, &mut vendor, &mut mem) {
                        0 => break,
                        1 => {
                            let score = (vendor == 0x10de, mem);
                            if index < 0 || score > best {
                                index = i as i32;
                                best = score;
                                device = format!(
                                    "{} · DirectML",
                                    CStr::from_ptr(name.as_ptr()).to_string_lossy()
                                )
                            }
                        }
                        _ => continue,
                    }
                }
            }
            if gpu && index == -1 {
                return Err("DirectML was requested, but no adapter was available. Choose a device explicitly.".into());
            }
            #[cfg(windows)]
            let ort = if cuda {
                library(cuda::dir().join("onnxruntime.dll"))?
            } else if index >= 0 {
                let win = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default());
                libs.push(library(win.join("System32/DirectML.dll"))?);
                library(root().join("native/dml/onnxruntime.dll"))?
            } else {
                library(root().join("native/ort/onnxruntime.dll"))?
            };
            #[cfg(not(windows))]
            let ort = library(PathBuf::from(
                std::env::var_os("ECHO_DUB_ORT_LIBRARY").ok_or("Set ECHO_DUB_ORT_LIBRARY")?,
            ))?;
            let base: unsafe extern "system" fn() -> Ptr = sym(&ort, c"OrtGetApiBase")?;
            let append: Ptr = if index >= 0 {
                sym(&ort, c"OrtSessionOptionsAppendExecutionProvider_DML")?
            } else {
                null_mut()
            };
            let init: unsafe extern "C" fn(Ptr, Ptr) -> i32 = sym(&bridge, c"echo_init")?;
            let this = Self {
                error: sym(&bridge, c"echo_error")?,
                open: sym(&bridge, c"echo_open")?,
                close: sym(&bridge, c"echo_close")?,
                run: sym(&bridge, c"echo_run")?,
                profile: sym(&bridge, c"echo_profile")?,
                release: sym(&bridge, c"echo_release")?,
                device,
                index,
                _libs: {
                    libs.push(bridge);
                    libs.push(ort);
                    libs
                },
            };
            this.check(init(base(), append))?;
            Ok(Rc::new(this))
        }
    }
    fn check(&self, v: i32) -> Res<()> {
        if v == 0 {
            Ok(())
        } else {
            Err(unsafe { CStr::from_ptr((self.error)()) }
                .to_string_lossy()
                .into_owned())
        }
    }
    pub fn graph(
        self: &Rc<Self>,
        path: &Path,
        threads: i32,
        gpu: bool,
        inputs: Vec<String>,
        outputs: Vec<String>,
    ) -> Res<Graph> {
        let backend = if self.index == CUDA || (gpu && self.index >= 0) {
            self.index
        } else {
            CPU
        };
        self.graph_on(path, threads, backend, inputs, outputs)
    }
    pub fn cpu_graph(
        self: &Rc<Self>,
        path: &Path,
        threads: i32,
        inputs: Vec<String>,
        outputs: Vec<String>,
    ) -> Res<Graph> {
        self.graph_on(path, threads, CPU, inputs, outputs)
    }
    fn graph_on(
        self: &Rc<Self>,
        path: &Path,
        threads: i32,
        backend: i32,
        inputs: Vec<String>,
        outputs: Vec<String>,
    ) -> Res<Graph> {
        let names = |v: Vec<String>| {
            v.into_iter()
                .map(|s| CString::new(s).unwrap())
                .collect::<Vec<_>>()
        };
        let ins = names(inputs);
        let outs = names(outputs);
        let graph = Graph {
            rt: self.clone(),
            path: path.to_owned(),
            threads,
            session: RefCell::new(None),
            backend: Cell::new(backend),
            label: path
                .file_name()
                .ok_or("Missing ONNX name")?
                .to_string_lossy()
                .into_owned(),
            inp: ins.iter().map(|x| x.as_ptr()).collect(),
            out: outs.iter().map(|x| x.as_ptr()).collect(),
            _names: (ins, outs),
        };
        graph.open()?;
        Ok(graph)
    }
}

const CPU: i32 = -1;
const CUDA: i32 = -2;
const CUDA_COMPAT: i32 = -3;
fn plan_error(message: &str) -> bool {
    let s = message.to_ascii_lowercase();
    if [
        "illegal memory access",
        "device-side assert",
        "out of memory",
        "invalid device ordinal",
        "cuda_error_illegal_address",
    ]
    .iter()
    .any(|k| s.contains(k))
    {
        return false;
    }
    s.contains("heuristic_query_failed")
        || (s.contains("cudnn")
            && [
                "create_execution_plans",
                "failed to initialize cudnn frontend",
                "op not supported by cudnn frontend",
                "execution_plan_creation_failed",
                "no execution plans support",
                "cudnn_status_sublibrary_loading_failed",
            ]
            .iter()
            .any(|k| s.contains(k)))
}
fn retry_backend(current: i32, message: &str) -> Option<i32> {
    if !plan_error(message) {
        return None;
    }
    match current {
        CUDA => Some(CUDA_COMPAT),
        CUDA_COMPAT => Some(CPU),
        _ => None,
    }
}
pub fn cpu_notice(label: &str, why: &str) {
    let short = match label {
        "spleeter_fast.fp16.onnx" => "Separation",
        "silero_vad.onnx" => "Speech detection",
        "kitten_tts_nano_v0_8.onnx" => "English voice",
        "tone_encoder.onnx" | "tone_converter.onnx" => "Voice conversion",
        v => v.trim_end_matches(".onnx"),
    };
    let text = format!("{short} on CPU. {why} Other models keep their selected devices.");
    diagnostic::record("device", &format!("{label} / {text}"));
    send(json!({"event":"status","stage":"device","text":text,"cpu_model":short}));
}
// Values returned by a graph can be passed back as the next invocation's inputs.
// Keep their owning ORT session alive until the last such value has been freed.
struct SessionHandle {
    rt: Rc<Runtime>,
    handle: Ptr,
    measured: Cell<bool>,
}
impl Drop for SessionHandle {
    fn drop(&mut self) {
        unsafe { (self.rt.close)(self.handle) }
    }
}
pub struct Graph {
    rt: Rc<Runtime>,
    path: PathBuf,
    threads: i32,
    session: RefCell<Option<Rc<SessionHandle>>>,
    backend: Cell<i32>,
    label: String,
    inp: Vec<*const c_char>,
    out: Vec<*const c_char>,
    _names: (Vec<CString>, Vec<CString>),
}
impl Graph {
    pub fn accelerated(&self) -> bool {
        self.backend.get() != CPU
    }
    fn device(&self) -> &str {
        match self.backend.get() {
            CPU => "CPU",
            CUDA_COMPAT => "NVIDIA CUDA 0 (alternate plan)",
            _ => &self.rt.device,
        }
    }
    fn open_once(&self) -> Res<()> {
        #[cfg(windows)]
        let p: Vec<u16> = {
            use std::os::windows::ffi::OsStrExt;
            self.path.as_os_str().encode_wide().chain([0]).collect()
        };
        #[cfg(not(windows))]
        let p = CString::new(self.path.to_string_lossy().as_bytes()).map_err(msg)?;
        let mut handle = null_mut();
        diagnostic::record("open", &format!("{} on {}", self.label, self.device()));
        self.rt.check(unsafe {
            (self.rt.open)(
                p.as_ptr().cast(),
                self.threads,
                self.backend.get(),
                &mut handle,
            )
        })?;
        self.session.replace(Some(Rc::new(SessionHandle {
            rt: self.rt.clone(),
            handle,
            measured: Cell::new(false),
        })));
        Ok(())
    }
    fn open(&self) -> Res<()> {
        loop {
            match self.open_once() {
                Ok(()) => return Ok(()),
                Err(e) if self.change_plan(&e) => continue,
                Err(e) => {
                    return Err(format!(
                        "{} on {} failed to initialize. {e}",
                        self.label,
                        self.device()
                    ))
                }
            }
        }
    }
    fn change_plan(&self, message: &str) -> bool {
        let Some(next) = retry_backend(self.backend.get(), message) else {
            return false;
        };
        let before = self.device().to_owned();
        diagnostic::record(
            "cuda_retry",
            &format!("{} on {before} / {message}", self.label),
        );
        if let Some(old) = self.session.take() {
            if !old.measured.get() {
                let _ = self.kernels(old.handle);
            }
        }
        self.backend.set(next);
        if next == CPU {
            cpu_notice(
                &self.label,
                "Both CUDA convolution plans failed. Retrying the same input.",
            );
        } else {
            status(
                "device",
                &format!(
                    "{} / cuDNN plan failed. Retrying this input with the alternate CUDA plan.",
                    self.label
                ),
            );
        }
        true
    }
}
#[repr(transparent)]
#[derive(Clone, Copy)]
pub struct Input<'a>(Raw, PhantomData<&'a [u8]>);
impl<'a> Input<'a> {
    fn from<T>(s: &'a [T], dims: &[usize], kind: i32) -> Self {
        assert_eq!(s.len(), dims.iter().product::<usize>());
        let mut t = Raw {
            data: s.as_ptr() as Ptr,
            count: std::mem::size_of_val(s),
            kind,
            rank: dims.len() as i32,
            ..EMPTY
        };
        for (i, d) in dims.iter().enumerate() {
            t.shape[i] = *d as i64
        }
        Self(t, PhantomData)
    }
    pub fn f(s: &'a [f32], d: &[usize]) -> Self {
        Self::from(s, d, 1)
    }
    pub fn i(s: &'a [i32], d: &[usize]) -> Self {
        Self::from(s, d, 6)
    }
    pub fn long(s: &'a [i64], shape: &[usize]) -> Self {
        Self::from(s, shape, 7)
    }
    pub fn length(s: &'a [i64; 1]) -> Self {
        Self::from(s, &[1], 7)
    }
    pub fn scalar(s: &'a [i64]) -> Self {
        Self::from(s, &[], 7)
    }
}
pub struct Outputs(Vec<Raw>, Rc<SessionHandle>);
impl Drop for Outputs {
    fn drop(&mut self) {
        unsafe { (self.1.rt.release)(self.0.as_mut_ptr(), self.0.len()) }
    }
}
impl Outputs {
    pub fn float(&self, i: usize) -> Res<&[f32]> {
        let r = &self.0[i];
        if r.kind != 1 || r.data.is_null() {
            return Err("Expected floating-point audio.".into());
        }
        Ok(unsafe { std::slice::from_raw_parts(r.data.cast(), r.count) })
    }
    pub fn last_hidden(&self) -> Res<Input<'_>> {
        let t = self.0[0];
        let h = t.shape[t.rank as usize - 1] as usize;
        let f = self.float(0)?;
        Ok(Input::f(&f[f.len() - h..], &[1, h]))
    }
    pub fn integer(&self, i: usize, pos: usize) -> Res<i32> {
        let t = &self.0[i];
        if pos >= t.count || t.data.is_null() {
            return Err("Audio token out of range.".into());
        }
        unsafe {
            match t.kind {
                6 => Ok(*t.data.cast::<i32>().add(pos)),
                7 => Ok(*t.data.cast::<i64>().add(pos) as i32),
                9 => Ok(*t.data.cast::<u8>().add(pos) as i32),
                _ => Err(format!("Unexpected token type {}", t.kind)),
            }
        }
    }
    pub fn history(&self) -> impl Iterator<Item = Input<'_>> {
        self.0[1..].iter().map(|t| {
            assert_eq!(t.kind, 1);
            Input(
                Raw {
                    count: t.count * 4,
                    owner: null_mut(),
                    ..*t
                },
                PhantomData,
            )
        })
    }
}
impl Graph {
    pub fn run(&self, args: &[Input<'_>]) -> Res<Outputs> {
        if self.inp.len() != args.len() {
            return Err("Model input count mismatch".into());
        }
        // Never advance the stream, resample a tile or re-run the worker.
        // Recovery is monotonic per graph: CUDA -> alternate CUDA -> CPU.
        loop {
            match self.run_once(args) {
                Ok(out) => return Ok(out),
                Err(e) if self.change_plan(&e) => {
                    self.open()?;
                }
                Err(e) => {
                    return Err(format!(
                        "{} inference on {} failed. {e}",
                        self.label,
                        self.device()
                    ))
                }
            }
        }
    }
    fn run_once(&self, args: &[Input<'_>]) -> Res<Outputs> {
        let session = self
            .session
            .borrow()
            .clone()
            .ok_or("Session could not be opened. See the first error in logs/stages.jsonl.")?;
        let out_len = self.out.len();
        let mut out = Outputs(vec![EMPTY; out_len], session.clone());
        self.rt.check(unsafe {
            (self.rt.run)(
                session.handle,
                args.len(),
                self.inp.as_ptr(),
                args.as_ptr().cast(),
                out_len,
                self.out.as_ptr(),
                out.0.as_mut_ptr(),
            )
        })?;
        if !session.measured.replace(true) {
            if !self.accelerated() {
                diagnostic::record("device", &format!("{} executed on CPU", self.label));
            } else {
                let details = self
                    .kernels(session.handle)
                    .unwrap_or_else(|e| format!("WARNING placement unknown. {e}"));
                let report = format!("{} requested {}. {details}", self.label, self.device());
                if details.contains("CPU")
                    || details.contains("WARNING")
                    || self.backend.get() == CUDA_COMPAT
                {
                    status("device", &report)
                } else {
                    diagnostic::record("device", &report)
                }
            }
        }
        Ok(out)
    }
    fn kernels(&self, handle: Ptr) -> Res<String> {
        let mut path = [0i8; 1024];
        self.rt
            .check(unsafe { (self.rt.profile)(handle, path.as_mut_ptr(), path.len()) })?;
        let file = PathBuf::from(
            unsafe { CStr::from_ptr(path.as_ptr()) }
                .to_string_lossy()
                .as_ref(),
        );
        let raw = std::fs::read(&file).map_err(msg)?;
        if file.starts_with("tmp") {
            let _ = std::fs::remove_file(file);
        }
        let items: Vec<Value> = serde_json::from_slice(&raw).map_err(msg)?;
        let mut counts = std::collections::BTreeMap::new();
        for event in &items {
            if let Some(provider) = event["args"]["provider"].as_str().filter(|s| !s.is_empty()) {
                *counts.entry(provider).or_insert(0usize) += 1;
            }
        }
        if counts.is_empty() {
            return Err("No kernel evidence".into());
        }
        Ok(format!("First run kernels {counts:?}"))
    }
}
pub fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}

#[cfg(test)]
mod recovery_tests {
    use super::*;
    const ERROR:&str="Conv node drums/node_conv2d_2: Failed to initialize CUDNN Frontend. CUDNN_FE failure 8: HEURISTIC_QUERY_FAILED; GPU=0; line=225; expr=s_.cudnn_fe_graph->create_execution_plans";
    #[test]
    fn plan_retry_is_bounded() {
        assert_eq!(retry_backend(CUDA, ERROR), Some(CUDA_COMPAT));
        assert_eq!(retry_backend(CUDA_COMPAT, ERROR), Some(CPU));
        assert_eq!(retry_backend(CPU, ERROR), None);
        assert_eq!(retry_backend(0, ERROR), None)
    }
    #[test]
    fn never_mask_other_failures() {
        for text in [
            "invalid dimensions",
            "CUDA out of memory",
            "device-side assert",
            "cuDNN frontend illegal memory access HEURISTIC_QUERY_FAILED",
            "model could not be loaded",
        ] {
            assert_eq!(retry_backend(CUDA, text), None)
        }
    }
    #[test]
    fn recognize_long_paths() {
        let s = format!(
            "{} CUDNN_FE failure 8: HEURISTIC_QUERY_FAILED",
            "x".repeat(1024)
        );
        assert!(plan_error(&s));
    }
}
