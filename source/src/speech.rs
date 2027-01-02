// Whisper.cpp 1.9.6 native ABI.
// The worker owns the loaded Whisper module for the lifetime of this object.
use super::*;

use std::ffi::{c_char, c_void, CStr, CString};

type Ptr = *mut c_void;
static BACKEND: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());
unsafe extern "C" fn native_log(_: i32, text: *const c_char, _: Ptr) {
    if text.is_null() {
        return;
    }
    let s = CStr::from_ptr(text).to_string_lossy();
    let _ = io::stderr().write_all(s.as_bytes());
    if s.contains("whisper_backend_init_gpu:") {
        if let Ok(mut record) = BACKEND.lock() {
            *record = s.trim().to_owned();
        }
    }
}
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
    detected: unsafe extern "C" fn(Ptr) -> i32,
    code: unsafe extern "C" fn(i32) -> Str,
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
fn accelerator(cuda: bool) -> Res<(Library, i32, String)> {
    let dir = if cuda {
        cuda::dir()
    } else {
        root().join("native/vulkan")
    };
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
                chosen = (
                    index,
                    format!("{name} · {}", if cuda { "CUDA" } else { "Vulkan" }),
                );
                if cuda && score.0 {
                    break;
                }
            }
            index += 1;
        }
    }
    if chosen.0 < 0 || (cuda && !best.0) {
        return Err(format!(
            "No compatible {} GPU.",
            if cuda { "NVIDIA CUDA" } else { "Vulkan" }
        ));
    }
    Ok((lib, chosen.0, chosen.1))
}
impl Speech {
    pub fn load(path: &Path, gpu: bool, cuda: bool) -> Res<Self> {
        status(
            "speech",
            if cuda {
                "Checking NVIDIA CUDA translation"
            } else if gpu {
                "Checking NVIDIA and Vulkan devices"
            } else {
                "Opening CPU translation"
            },
        );
        #[cfg(windows)]
        let (lib, device, label) = match (gpu || cuda).then(|| accelerator(cuda)).transpose()? {
            Some(v) => v,
            None => (
                library(root().join("native/cpu/whisper.dll"))?,
                -1,
                "CPU".to_owned(),
            ),
        };
        #[cfg(not(windows))]
        let (lib, device, label) = (library("libwhisper.so")?, -1i32, "CPU".to_owned());
        #[cfg(not(windows))]
        if gpu || cuda {
            return Err("GPU translation unavailable on this platform".into());
        }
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
                detected: sym(&lib, c"whisper_full_lang_id")?,
                code: sym(&lib, c"whisper_lang_str")?,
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
            let set: unsafe extern "C" fn(unsafe extern "C" fn(i32, *const c_char, Ptr), Ptr) =
                sym(&lib, c"whisper_log_set")?;
            set(native_log, std::ptr::null_mut());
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
            let report = BACKEND.lock().map(|v| v.clone()).unwrap_or_default();
            if device >= 0
                && (!report.contains("using ")
                    || !report
                        .to_ascii_lowercase()
                        .contains(if cuda { "cuda" } else { "vulkan" }))
            {
                (api.free)(ctx);
                return Err(format!("Whisper did not confirm the requested GPU {label}. {report} See logs/native.log."));
            }
            diagnostic::record("device", &format!("Whisper {label}. {report}"));
            Ok(Self {
                ctx,
                api,
                device: label,
                _library: lib,
            })
        }
    }
    pub fn detected(&self) -> Option<i32> {
        unsafe {
            let id = (self.api.detected)(self.ctx);
            if id < 0 {
                return None;
            }
            let code = (self.api.code)(id);
            if code.is_null() {
                return None;
            }
            match CStr::from_ptr(code).to_bytes() {
                b"ja" => Some(1),
                b"ko" => Some(2),
                _ => None,
            }
        }
    }
    // Read the isolated English take with no supplied text or previous context.
    pub fn readback(&mut self, audio: &[f32]) -> Res<String> {
        let mut x = vec![0f32; 4000];
        let mono = media::pcm16k(audio);
        let gain = (0.72 / voice::peak(&mono).max(0.001)).min(20.);
        x.extend(mono.iter().map(|s| gain * s));
        x.resize((x.len() + 12800).max(40000), 0.);
        let words = self.translate(&x, 3, "", false)?;
        Ok(words
            .iter()
            .map(|v| v.2.as_str())
            .collect::<Vec<_>>()
            .join(" "))
    }
    pub fn translate(
        &mut self,
        audio: &[f32],
        language: i32,
        hint: &str,
        full: bool,
    ) -> Res<Vec<(usize, usize, String)>> {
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
            p.translate = u8::from(language != 3);
            if language == 3 {
                p.one = 1;
                p.no_ts = 1;
            }
            // Use full context on retry. Source-language subtitles supply a
            // transcription hint as well as the exact time range.
            if !full {
                p.audio_context = (len / 320 + 128).clamp(512, 1500);
            }
            let prompt = CString::new(hint).map_err(msg)?;
            if !hint.is_empty() && !full {
                p.prompt = prompt.as_ptr();
            }
            p.no_context = 1;
            p.non_speech = 1;
            p.print = [0; 4];
            p.temperature_step = 0.;
            p.best = 1;
            p.language = match language {
                1 => c"ja",
                2 => c"ko",
                3 => c"en",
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
