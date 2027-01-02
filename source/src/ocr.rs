// An explicit opt-in for English text burned into the lower third of a frame.
// Process samples sequentially without exporting frames.
use super::*;
use std::{
    ffi::{c_char, c_void},
    io::Read,
    process::Stdio,
};
type Handle = *mut c_void;
struct Reader {
    p: Handle,
    free: unsafe extern "C" fn(Handle),
    image: unsafe extern "C" fn(Handle, *const u8, i32, i32, i32, i32),
    text: unsafe extern "C" fn(Handle) -> *mut c_char,
    confidence: unsafe extern "C" fn(Handle) -> i32,
    release: unsafe extern "C" fn(*mut c_char),
    _lib: Library,
}
impl Drop for Reader {
    fn drop(&mut self) {
        unsafe { (self.free)(self.p) }
    }
}
const W: usize = 960;
const H: usize = 184;
impl Reader {
    fn open() -> Res<Self> {
        let d = root().join("native/ocr");
        #[cfg(windows)]
        let lib = library(d.join("tesseract50.dll"))?;
        #[cfg(not(windows))]
        let lib = library("libtesseract.so.5")?;
        let path = CString::new(d.to_string_lossy().as_bytes()).map_err(msg)?;
        unsafe {
            let create: unsafe extern "C" fn() -> Handle = sym(&lib, c"TessBaseAPICreate")?;
            let init: unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> i32 =
                sym(&lib, c"TessBaseAPIInit3")?;
            let mode: unsafe extern "C" fn(Handle, i32) = sym(&lib, c"TessBaseAPISetPageSegMode")?;
            let free = sym(&lib, c"TessBaseAPIDelete")?;
            let image = sym(&lib, c"TessBaseAPISetImage")?;
            let text = sym(&lib, c"TessBaseAPIGetUTF8Text")?;
            let confidence = sym(&lib, c"TessBaseAPIMeanTextConf")?;
            let release = sym(&lib, c"TessDeleteText")?;
            let p = create();
            if p.is_null() {
                return Err("Could not create OCR reader".into());
            }
            let reader = Self {
                p,
                free,
                image,
                text,
                confidence,
                release,
                _lib: lib,
            };
            if init(p, path.as_ptr(), c"eng".as_ptr()) != 0 {
                return Err("Cannot load native/ocr/eng.traineddata".into());
            }
            mode(p, 6);
            Ok(reader)
        }
    }
    fn read(&self, x: &[u8]) -> Option<(String, i32)> {
        unsafe {
            (self.image)(self.p, x.as_ptr(), W as i32, H as i32, 1, W as i32);
            let p = (self.text)(self.p);
            if p.is_null() {
                return None;
            }
            let raw = CStr::from_ptr(p).to_string_lossy().to_string();
            (self.release)(p);
            let confidence = (self.confidence)(self.p);
            let t = raw
                .lines()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            if confidence < 55
                || t.len() > 240
                || t.lines().count() > 3
                || !t.chars().any(|x| x.is_ascii_alphabetic())
            {
                return None;
            }
            Some((t, confidence))
        }
    }
}
fn stamp(ms: usize) -> String {
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}
fn near(a: &str, b: &str) -> bool {
    let key = |s: &str| {
        s.to_ascii_lowercase()
            .bytes()
            .filter(|v| v.is_ascii_alphanumeric())
            .collect::<Vec<_>>()
    };
    let (a, b) = (key(a), key(b));
    if a == b {
        return true;
    }
    if a.len() < 8 || a.len().abs_diff(b.len()) > 2 {
        return false;
    }
    let mut dist: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut prev = dist[0];
        dist[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let q = dist[j + 1];
            dist[j + 1] = (q.min(dist[j]) + 1).min(prev + usize::from(x != y));
            prev = q;
        }
    }
    dist[b.len()] <= 2
}
pub fn scan(path: &Path) -> Res<PathBuf> {
    let target =
        line::folder(&line::job(&json!({"path":path,"subtitle":-2}))).join("screen.en.srt");
    if target.is_file() {
        return Ok(target);
    }
    let dur = media::probe(path)?.duration;
    status("read", "Reading English text in the picture · CPU");
    let reader = Reader::open()?;
    let mut child = media::ffmpeg()
        .arg("-i")
        .arg(path)
        .args([
            "-map",
            "0:V:0",
            "-an",
            "-sn",
            "-vf",
            "fps=5,scale=960:540:flags=bilinear,crop=960:184:0:356,format=gray",
            "-f",
            "rawvideo",
            "-pix_fmt",
            "gray",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(msg)?;
    let mut pipe = child.stdout.take().unwrap();
    let mut buf = vec![0u8; W * H];
    let mut prior = vec![255u8; buf.len()];
    let mut last = None;
    let mut index = 0;
    let mut rows: Vec<(usize, usize, String, i32, usize)> = vec![];
    loop {
        match pipe.read_exact(&mut buf) {
            Ok(()) => (),
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => break,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(msg(e));
            }
        }
        let time = index * 200;
        index += 1;
        if index % 50 == 1 {
            status(
                "read",
                &format!("Reading on-screen English · {}%", time * 100 / dur.max(1)),
            );
        }
        let mut count = 0;
        let mut changed = 0;
        for (v, old) in buf.iter_mut().zip(&mut prior) {
            *v = if *v > 184 { 0 } else { 255 };
            count += usize::from(*v == 0);
            changed += usize::from(*old != *v);
            *old = *v;
        }
        if !(50..42000).contains(&count) {
            last = None;
            continue;
        }
        if changed > 36 || last.is_none() || index % 10 == 1 {
            last = reader.read(&buf);
        }
        let Some((text, confidence)) = &last else {
            continue;
        };
        if let Some((_, end, previous, score, frames)) = rows.last_mut() {
            if time <= *end + 200 && near(previous, text) {
                *end = (time + 200).min(dur);
                *frames += 1;
                if *confidence > *score {
                    *previous = text.clone();
                    *score = *confidence;
                }
                continue;
            }
        }
        rows.push((time, (time + 200).min(dur), text.clone(), *confidence, 1));
    }
    if !child.wait().map_err(msg)?.success() {
        return Err("Video decode failed during OCR".into());
    }
    let mut out = String::new();
    for (i, (a, b, t, _, _)) in rows
        .into_iter()
        .filter(|v| v.4 >= 2 || v.3 >= 92)
        .enumerate()
    {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            stamp(a),
            stamp(b),
            t
        ));
    }
    if out.is_empty() {
        return Err("No readable English subtitles in the lower third. Choose a subtitle file or Translate speech.".into());
    }
    line::save(&target, out.as_bytes())?;
    Ok(target)
}
#[test]
fn ocr_merge() {
    assert!(near("How are you?", "How are you!"));
    assert!(!near("Wait!", "What?"));
}
