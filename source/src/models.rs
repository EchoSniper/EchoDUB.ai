// Only content pinned in the compiled manifest is downloaded, validated, or removed.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Read,
    process::Stdio,
    thread,
    time::{Duration, Instant},
};
fn list() -> Vec<Value> {
    serde_json::from_str(include_str!("../models.json")).unwrap()
}
pub fn dir() -> PathBuf {
    root().join("models")
}
fn link(p: &Path) -> bool {
    let Ok(m) = fs::symlink_metadata(p) else {
        return false;
    };
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    {
        m.is_symlink()
    }
}
pub fn safe(p: &Path) -> bool {
    !p.ancestors().take(4).any(link)
}
fn entries(d: &Path) -> Vec<(PathBuf, bool, fs::Metadata)> {
    let mut files = vec![];
    for item in list() {
        for part in [false, true] {
            let p = d.join(format!(
                "{}{}",
                item["file"].as_str().unwrap(),
                if part { ".part" } else { "" }
            ));
            if safe(&p) {
                if let Ok(m) = p.metadata() {
                    if m.is_file() {
                        files.push((p, part, m))
                    }
                }
            }
        }
    }
    files
}
pub fn size(d: &Path) -> (u64, u64) {
    entries(d).into_iter().fold((0, 0), |(a, b), (_, part, m)| {
        if part {
            (a, b + m.len())
        } else {
            (a + m.len(), b)
        }
    })
}
pub fn clear(d: &Path, all: bool, stale: bool) -> Res<u64> {
    let mut removed = 0;
    for (p, part, m) in entries(d) {
        if !part && !all {
            continue;
        }
        if stale
            && (!part
                || m.modified()
                    .ok()
                    .and_then(|v| v.elapsed().ok())
                    .unwrap_or_default()
                    .as_secs()
                    < 604800)
        {
            continue;
        }
        fs::remove_file(p).map_err(msg)?;
        removed += m.len();
    }
    Ok(removed)
}
pub fn prune() {
    let d = dir();
    let _ = clear(&d, false, true);
}
pub fn valid(path: &Path, size: u64, hash: &str) -> Res<bool> {
    if path.metadata().map(|m| m.len() != size).unwrap_or(true) {
        return Ok(false);
    }
    let mut f = fs::File::open(path).map_err(msg)?;
    let mut sha = Sha256::new();
    let mut buf = vec![0u8; 512 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(msg)?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n])
    }
    Ok(format!("{:x}", sha.finalize()) == hash)
}
pub fn fetch(part: &Path, url: &str, size: u64, report: impl Fn(u64)) -> Res<()> {
    #[cfg(windows)]
    let curl = PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()))
        .join("System32/curl.exe");
    #[cfg(not(windows))]
    let curl = "curl";
    let length = || part.metadata().map(|m| m.len()).unwrap_or_default();
    let resume = length() > 0 && length() < size;
    for use_range in [resume, false] {
        let mut cmd = command(&curl);
        cmd.args([
            "-q",
            "--fail",
            "--location",
            "--silent",
            "--show-error",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--connect-timeout",
            "25",
            "--speed-limit",
            "512",
            "--speed-time",
            "75",
            "--max-filesize",
            &size.to_string(),
            "--output",
        ])
        .arg(part);
        if use_range {
            cmd.args(["--continue-at", "-"]);
        }
        let mut child = cmd
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Cannot start Windows curl ({e})."))?;
        let mut last = 0;
        let mut tick = Instant::now();
        loop {
            if let Some(status) = child.try_wait().map_err(msg)? {
                if status.success() {
                    return Ok(());
                }
                if use_range {
                    break;
                }
                let mut reason = String::new();
                let _ = child
                    .stderr
                    .take()
                    .unwrap()
                    .take(500)
                    .read_to_string(&mut reason);
                return Err(format!(
                    "Download failed. Check your connection and free space. {reason}"
                ));
            }
            let n = length();
            if n != last {
                last = n;
                tick = Instant::now();
                report(n.min(size))
            }
            if n > size || tick.elapsed().as_secs() > 90 {
                let _ = child.kill();
                let _ = child.wait();
                return Err("The AI file download stopped or returned an unexpected size.".into());
            }
            thread::sleep(Duration::from_millis(180));
        }
    }
    Err("Unable to download AI files.".into())
}
pub const ASR: [&str; 3] = [
    "ggml-small-q5_1.bin",
    "ggml-medium-q5_0.bin",
    "ggml-large-v3-q5_0.bin",
];
fn needed(speech: bool, quality: usize) -> Vec<Value> {
    // Older caches include optional codec metadata and the streaming decoder.
    // Keep those in the maintenance whitelist but never require a fresh download.
    list()
        .into_iter()
        .filter(|v| {
            let file = v["file"].as_str().unwrap();
            (!ASR.contains(&file) || speech && file == ASR[quality])
                && !file.ends_with("codec_browser_onnx_meta.json")
                && !file.ends_with("moss_audio_tokenizer_decode_step.onnx")
        })
        .collect()
}
#[test]
fn subtitle_mode_skips_whisper() {
    assert_eq!(needed(false, 0).len(), 19);
    assert_eq!(needed(true, 0).len(), 20);
    for (id, name) in ASR.iter().enumerate() {
        assert_eq!(
            needed(true, id)
                .iter()
                .filter_map(|i| i["file"].as_str())
                .filter(|f| f.ends_with(".bin"))
                .collect::<Vec<_>>(),
            vec![*name]
        );
        assert_eq!(needed(false, id).len(), 19);
    }
    assert!(!needed(false, 0)
        .iter()
        .any(|v| v["file"] == "ggml-small-q5_1.bin"));
}
pub fn verify(speech: bool, quality: usize) -> Res<PathBuf> {
    prepare(speech, false, quality)
}
pub fn setup(quality: usize) -> Res<()> {
    println!("Checking all models for offline playback. Keep this window open.");
    prepare(true, true, quality)?;
    println!("Verified. Open Echo's Dub Lab.exe. Playback can now run offline.");
    Ok(())
}
fn prepare(speech: bool, online: bool, quality: usize) -> Res<PathBuf> {
    let d = dir();
    let mut items = needed(speech, quality);
    // A single online pass provisions Small as the quick option alongside
    // the preferred recognizer. Offline loads verify exactly what they use.
    if online && quality > 0 {
        items.extend(list().into_iter().filter(|v| v["file"] == ASR[0]));
    }
    let total: u64 = items.iter().map(|v| v["size"].as_u64().unwrap()).sum();
    let mut done = 0;
    let show = |text: &str, done: u64| {
        if online {
            print!(
                "\r{text:<24} {:>5.1}%    {} / {} MB   ",
                100. * done as f64 / total as f64,
                done / 1000000,
                total / 1000000
            );
            let _ = io::stdout().flush();
        } else {
            send(json!({"event":"download","text":text,"done":done,"total":total}))
        }
    };
    for item in items {
        let name = item["file"].as_str().unwrap();
        let path = d.join(name);
        let part = d.join(format!("{name}.part"));
        let size = item["size"].as_u64().unwrap();
        let hash = item["sha256"].as_str().unwrap();
        show("Checking AI files", done);
        if !safe(&path) {
            return Err("Cannot use a linked model path".into());
        }
        if !valid(&path, size, hash)? {
            if !safe(&path) || !safe(&part) {
                return Err("Cannot write through a model folder shortcut or junction.".into());
            }
            fs::create_dir_all(path.parent().unwrap()).map_err(msg)?;
            if !valid(&part, size, hash)? {
                if name == "MOSS-Audio-Tokenizer-Nano-ONNX/moss_audio_tokenizer_decode_full.onnx" {
                    fs::write(
                        &part,
                        include_bytes!("../assets/moss_audio_tokenizer_decode_full.onnx"),
                    )
                    .map_err(msg)?;
                } else if !online {
                    return Err(format!(
                        "Missing or changed AI file {name}. Run Setup.cmd online to repair it."
                    ));
                } else {
                    show("Downloading AI files", done);
                    fetch(&part, item["url"].as_str().unwrap(), size, |n| {
                        show("Downloading AI files", done + n)
                    })?;
                }
                if !valid(&part, size, hash)? {
                    let _ = fs::remove_file(&part);
                    return Err(format!(
                        "File verification failed for {name}. The incomplete copy was removed."
                    ));
                }
            }
            fs::rename(part, path).map_err(msg)?;
        }
        done += size
    }
    show("AI files ready", total);
    if online {
        println!();
    }
    Ok(d)
}
#[test]
fn cleanup_is_scoped() {
    let d = std::env::temp_dir().join(format!("echo-cache-test-{}", std::process::id()));
    fs::create_dir_all(&d).unwrap();
    for n in ["unrelated", "silero_vad.onnx", "silero_vad.onnx.part"] {
        fs::write(d.join(n), b"abcd").unwrap()
    }
    assert_eq!(clear(&d, false, true).unwrap(), 0);
    assert_eq!(clear(&d, false, false).unwrap(), 4);
    assert_eq!(size(&d), (4, 0));
    assert_eq!(clear(&d, true, false).unwrap(), 4);
    assert!(d.join("unrelated").exists());
    fs::remove_file(d.join("unrelated")).unwrap();
    fs::remove_dir(d).unwrap()
}
