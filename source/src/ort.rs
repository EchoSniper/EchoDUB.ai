// Numeric ONNX binding. Graph outputs own their OrtValues. Input descriptors borrow
// slices or previous OrtValues for exactly one synchronous invocation.
use super::*;
use std::{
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
    release: unsafe extern "C" fn(*mut Raw, usize),
    pub device: String,
    index: i32,
}
impl Runtime {
    pub fn load(gpu: bool) -> Res<Rc<Self>> {
        unsafe {
            let mut libs = vec![];
            let mut index = -1;
            let mut device = "CPU".to_string();
            #[cfg(windows)]
            let bridge = library(root().join("native/echo_ort.dll"))?;
            #[cfg(not(windows))]
            let bridge = library(PathBuf::from(
                std::env::var_os("ECHO_DUB_BRIDGE").ok_or("Set ECHO_DUB_BRIDGE")?,
            ))?;
            let adapter: unsafe extern "C" fn(u32, *mut c_char, i32, *mut u32, *mut u64) -> i32 =
                sym(&bridge, c"echo_adapter")?;
            if gpu {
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
            #[cfg(windows)]
            let ort = {
                let accelerated = if index >= 0 {
                    let win = PathBuf::from(
                        std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()),
                    );
                    library(win.join("System32/DirectML.dll"))
                        .and_then(|platform| {
                            libs.push(platform);
                            library(root().join("native/dml/onnxruntime.dll"))
                        })
                        .ok()
                } else {
                    None
                };
                if let Some(l) = accelerated {
                    l
                } else {
                    index = -1;
                    device = "CPU".into();
                    library(root().join("native/ort/onnxruntime.dll"))?
                }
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
                .chars()
                .take(500)
                .collect())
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
        #[cfg(windows)]
        let p: Vec<u16> = {
            use std::os::windows::ffi::OsStrExt;
            path.as_os_str().encode_wide().chain([0]).collect()
        };
        #[cfg(not(windows))]
        let p = CString::new(path.to_string_lossy().as_bytes()).map_err(msg)?;
        let mut handle = null_mut();
        let mut accelerated = gpu && self.index >= 0;
        let mut open = |device| {
            self.check(unsafe { (self.open)(p.as_ptr().cast(), threads, device, &mut handle) })
        };
        if accelerated && open(self.index).is_err() {
            accelerated = false;
        }
        if !accelerated {
            open(-1)
                .map_err(|e| format!("{} · {e}", path.file_name().unwrap().to_string_lossy()))?
        }
        let names = |v: Vec<String>| {
            v.into_iter()
                .map(|s| CString::new(s).unwrap())
                .collect::<Vec<_>>()
        };
        let ins = names(inputs);
        let outs = names(outputs);
        Ok(Graph {
            rt: self.clone(),
            handle,
            accelerated,
            inp: ins.iter().map(|x| x.as_ptr()).collect(),
            out: outs.iter().map(|x| x.as_ptr()).collect(),
            _names: (ins, outs),
        })
    }
}
pub struct Graph {
    rt: Rc<Runtime>,
    handle: Ptr,
    pub accelerated: bool,
    inp: Vec<*const c_char>,
    out: Vec<*const c_char>,
    _names: (Vec<CString>, Vec<CString>),
}
impl Drop for Graph {
    fn drop(&mut self) {
        unsafe { (self.rt.close)(self.handle) }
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
    pub fn scalar(s: &'a [i64]) -> Self {
        Self::from(s, &[], 7)
    }
}
pub struct Outputs(Vec<Raw>, Rc<Runtime>);
impl Drop for Outputs {
    fn drop(&mut self) {
        unsafe { (self.1.release)(self.0.as_mut_ptr(), self.0.len()) }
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
        let mut out = Outputs(vec![EMPTY; self.out.len()], self.rt.clone());
        self.rt.check(unsafe {
            (self.rt.run)(
                self.handle,
                args.len(),
                self.inp.as_ptr(),
                args.as_ptr().cast(),
                self.out.len(),
                self.out.as_ptr(),
                out.0.as_mut_ptr(),
            )
        })?;
        Ok(out)
    }
}
pub fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|x| x.to_string()).collect()
}
