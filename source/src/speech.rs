// Whisper.cpp 1.9.6 native ABI.
// The worker owns the loaded Whisper module for the lifetime of this object.
use super::*;

use std::ffi::{c_char, c_void, CStr, CString};

type Ptr = *mut c_void;
type Str = *const c_char;
#[repr(C)]
struct Context {
    gpu: u8,
    flash: u8,
    device: i32,
    dtw: u8,
    preset: i32,
    top: i32,
    heads: usize,
    head: Ptr,
    memory: usize,
}
#[repr(C)]
struct Full {
    strategy: i32,
    threads: i32,
    context: i32,
    offset: i32,
    duration: i32,
    translate: u8,
    no_context: u8,
    no_ts: u8,
    one: u8,
    print: [u8; 4],
    tokens: u8,
    threshold: f32,
    sum: f32,
    length: i32,
    split: u8,
    max_tokens: i32,
    debug: u8,
    audio_context: i32,
    tdrz: u8,
    regex: Str,
    prompt: Str,
    carry: u8,
    prompt_tokens: Ptr,
    token_count: i32,
    language: Str,
    detect: u8,
    blank: u8,
    non_speech: u8,
    temperature: f32,
    initial_ts: f32,
    length_penalty: f32,
    temperature_step: f32,
    entropy: f32,
    logprob: f32,
    no_speech: f32,
    best: i32,
    beam: i32,
    patience: f32,
    callbacks: [Ptr; 10],
    grammar: Ptr,
    rules: usize,
    start: usize,
    penalty: f32,
    vad: u8,
    path: Str,
    level: f32,
    min_speech: i32,
    min_silence: i32,
    max_speech: f32,
    pad: i32,
    overlap: f32,
}
const _: () = {
    assert!(std::mem::size_of::<Context>() == 48);
    assert!(std::mem::size_of::<Full>() == 304);
    assert!(std::mem::offset_of!(Full, language) == 104);
    assert!(std::mem::offset_of!(Full, translate) == 20);
};
#[derive(Clone, Copy)]
#[repr(C)]
pub struct Api {
    version: unsafe extern "C" fn() -> Str,
    context: unsafe extern "C" fn() -> Context,
    open: unsafe extern "C" fn(Str, Context) -> Ptr,
    buffer: unsafe extern "C" fn(*const u8, usize, Context) -> Ptr,
    params: unsafe extern "C" fn(i32) -> Full,
    run: unsafe extern "C" fn(Ptr, Full, *const f32, i32) -> i32,
    count: unsafe extern "C" fn(Ptr) -> i32,
    begin: unsafe extern "C" fn(Ptr, i32) -> i64,
    end: unsafe extern "C" fn(Ptr, i32) -> i64,
    text: unsafe extern "C" fn(Ptr, i32) -> Str,
    quiet: unsafe extern "C" fn(Ptr, i32) -> f32,
    free: unsafe extern "C" fn(Ptr),
}
pub struct Speech {
    api: Api,
    ctx: Ptr,
    pub device: String,
    _library: Library,
}
impl Drop for Speech {
    fn drop(&mut self) {
        unsafe { (self.api.free)(self.ctx) }
    }
}
#[cfg(windows)]
fn vulkan() -> Res<(Library, i32, String)> {
    let dir = root().join("native/vulkan");
    let lib = library(dir.join("whisper.dll"))?;
    let reg = library(dir.join("ggml-whisper.dll"))?;
    let base = library(dir.join("ggml-base-whisper.dll"))?;
    let mut best = (false, 0usize);
    let mut chosen = (-1, String::new());
    let mut index = 0;
    unsafe {
        let count: unsafe extern "C" fn() -> usize = sym(&reg, c"ggml_backend_dev_count")?;
        let get: unsafe extern "C" fn(usize) -> Ptr = sym(&reg, c"ggml_backend_dev_get")?;
        let kind: unsafe extern "C" fn(Ptr) -> i32 = sym(&base, c"ggml_backend_dev_type")?;
        let desc: unsafe extern "C" fn(Ptr) -> Str = sym(&base, c"ggml_backend_dev_description")?;
        let mem: unsafe extern "C" fn(Ptr, *mut usize, *mut usize) =
            sym(&base, c"ggml_backend_dev_memory")?;
        for i in 0..count() {
            let d = get(i);
            if d.is_null() || !matches!(kind(d), 1 | 2) {
                continue;
            }
            let (mut free, mut total) = (0, 0);
            mem(d, &mut free, &mut total);
            let p = desc(d);
            let name = if p.is_null() {
                "Vulkan".into()
            } else {
                CStr::from_ptr(p).to_string_lossy().to_string()
            };
            let score = (
                ["nvidia", "geforce", "quadro", "tesla"]
                    .iter()
                    .any(|q| name.to_ascii_lowercase().contains(q)),
                total,
            );
            if chosen.0 < 0 || score > best {
                best = score;
                chosen = (index, format!("{name} · Vulkan"))
            }
            index += 1;
        }
    }
    if chosen.0 < 0 {
        return Err("No compatible Vulkan GPU.".into());
    }
    Ok((lib, chosen.0, chosen.1))
}
impl Speech {
    pub fn load(path: &Path, gpu: bool) -> Res<Self> {
        status(
            "speech",
            if gpu {
                "Checking NVIDIA and Vulkan devices"
            } else {
                "Opening CPU translation"
            },
        );
        #[cfg(windows)]
        let (lib, device, label) = match gpu.then(vulkan).and_then(Result::ok) {
            Some(v) => v,
            None => (
                library(root().join("native/cpu/whisper.dll"))?,
                -1,
                "CPU".to_owned(),
            ),
        };
        #[cfg(not(windows))]
        let (lib, device, label) = (library("libwhisper.so")?, -1i32, "CPU".to_owned());
        let filename = CString::new(path.to_string_lossy().as_bytes()).map_err(msg)?;
        status("speech", &format!("Loading Whisper · {label}"));
        unsafe {
            let api = Api {
                version: sym(&lib, c"whisper_version")?,
                context: sym(&lib, c"whisper_context_default_params")?,
                open: sym(&lib, c"whisper_init_from_file_with_params")?,
                buffer: sym(&lib, c"whisper_init_from_buffer_with_params")?,
                params: sym(&lib, c"whisper_full_default_params")?,
                run: sym(&lib, c"whisper_full")?,
                count: sym(&lib, c"whisper_full_n_segments")?,
                begin: sym(&lib, c"whisper_full_get_segment_t0")?,
                end: sym(&lib, c"whisper_full_get_segment_t1")?,
                text: sym(&lib, c"whisper_full_get_segment_text")?,
                quiet: sym(&lib, c"whisper_full_get_segment_no_speech_prob")?,
                free: sym(&lib, c"whisper_free")?,
            };
            if !CStr::from_ptr((api.version)())
                .to_bytes()
                .starts_with(b"1.9.6")
            {
                return Err("Whisper library version mismatch.".into());
            }
            let mut c = (api.context)();
            c.gpu = (device >= 0) as u8;
            c.device = device.max(0);
            c.flash = 0;
            let ctx = if cfg!(windows) && !filename.as_bytes().is_ascii() {
                let bytes = std::fs::read(path).map_err(msg)?;
                (api.buffer)(bytes.as_ptr(), bytes.len(), c)
            } else {
                (api.open)(filename.as_ptr(), c)
            };
            if ctx.is_null() {
                return Err(format!(
                    "Whisper could not initialize on {label}. Try CPU mode."
                ));
            }
            Ok(Self {
                ctx,
                api,
                device: label,
                _library: lib,
            })
        }
    }
    pub fn translate(&mut self, audio: &[f32], language: i32) -> Res<Vec<(usize, usize, String)>> {
        let s = self;
        let samples = audio.as_ptr();
        let len = audio.len() as i32;
        if len < 1 || len > 16000 * 60 {
            return Err("Invalid translation window.".into());
        }
        unsafe {
            let a = &s.api;
            let mut p = (a.params)(0);
            p.threads = std::thread::available_parallelism()
                .map(|n| n.get().saturating_sub(1).clamp(1, 6) as i32)
                .unwrap_or(2);
            p.translate = 1;
            p.no_context = 1;
            p.non_speech = 1;
            p.print = [0; 4];
            p.temperature_step = 0.;
            p.best = 1;
            p.language = match language {
                1 => c"ja",
                2 => c"ko",
                _ => c"auto",
            }
            .as_ptr();
            if (a.run)(s.ctx, p, samples, len) != 0 {
                return Err("Whisper translation failed.".into());
            }
            let mut output = vec![];
            for i in 0..(a.count)(s.ctx).clamp(0, 2048) {
                if (a.quiet)(s.ctx, i) > 0.85 {
                    continue;
                }
                let t = (a.text)(s.ctx, i);
                if t.is_null() {
                    continue;
                }
                let text = CStr::from_ptr(t).to_string_lossy();
                output.push((
                    ((a.begin)(s.ctx, i) * 10 - 200).max(0) as usize,
                    ((a.end)(s.ctx, i) * 10 - 200).max(0) as usize,
                    text.trim().to_owned(),
                ));
            }
            Ok(output)
        }
    }
}
