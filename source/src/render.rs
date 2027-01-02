// Reuse the same supervised worker, DSP and timeline as live playback.
// The durable offset never advances past a partially published chunk or voice tail.
use super::*;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom},
    process::{Child, Stdio},
    time::Duration,
};
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn resume(path: &Path, bytes: u64) -> Res<File> {
    let mut f = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)
        .map_err(msg)?;
    if f.metadata().map_err(msg)?.len() < bytes {
        return Err(
            "Checkpoint data incomplete. Move the partial job folder aside and start a new export."
                .into(),
        );
    }
    f.set_len(bytes).map_err(msg)?;
    f.seek(SeekFrom::Start(bytes)).map_err(msg)?;
    Ok(f)
}
fn stamp(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3600000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}
fn mix(mut src: Vec<u8>, t: &timeline::Timeline, pos: u64, gain: [f64; 3]) -> Vec<u8> {
    let mut vocal = vec![0u8; src.len()];
    let mut dub = vec![0u8; src.len() / 2];
    t.fill(pos * 48, &mut dub, false);
    t.fill_stem(pos * 48, &mut vocal);
    let read = |s: &[u8]| i16::from_le_bytes([s[0], s[1]]) as f64;
    for ((stereo, stem), d) in src
        .chunks_exact_mut(4)
        .zip(vocal.chunks_exact(4))
        .zip(dub.chunks_exact(2))
    {
        for (s, v) in stereo.chunks_exact_mut(2).zip(stem.chunks_exact(2)) {
            s.copy_from_slice(&media::combine(read(s), read(v), read(d), gain).to_le_bytes());
        }
    }
    src
}
fn logfile() -> Res<Stdio> {
    Ok(Stdio::from(
        OpenOptions::new()
            .append(true)
            .create(true)
            .open(root().join("logs/native.log"))
            .map_err(msg)?,
    ))
}
fn cancel(at: u64) -> Res<()> {
    println!(
        "Cancelled. Resume from {} by selecting Render again.",
        stamp(at)
    );
    diagnostic::record("cancel", &stamp(at));
    Ok(())
}
pub fn run(args: &[std::ffi::OsString]) -> Res<()> {
    let config = args.get(1).ok_or("Missing render settings")?;
    let mut opts: Value = serde_json::from_slice(&fs::read(config).map_err(msg)?).map_err(msg)?;
    let path = PathBuf::from(opts["path"].as_str().ok_or("Select a video")?);
    let info = media::probe(&path)?;
    let duration = info.duration as u64;
    opts["duration"] = json!(duration);
    let track = opts["track"].as_u64().unwrap_or(0);
    if track >= info.audio.len() as u64 {
        return Err("Unknown audio track".into());
    }
    let gain = std::array::from_fn(|i| {
        opts["levels"][i]
            .as_f64()
            .unwrap_or([1., 0., 1.][i])
            .clamp(0., 1.)
    });
    let key = line::job(&opts);
    let dir = line::folder(&key);
    fs::create_dir_all(&dir).map_err(msg)?;
    let mut guard = OpenOptions::new();
    guard.write(true).truncate(false).create(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        guard.share_mode(0);
    }
    let _guard = guard
        .open(dir.join("render.lock"))
        .map_err(|e| format!("A render may be running for this file. {e}"))?;
    let fingerprint = line::digest(
        json!([env!("CARGO_PKG_VERSION"), key, opts, line::edits(&key)?])
            .to_string()
            .as_bytes(),
    );
    let state = dir.join("state.json");
    let raw = dir.join("partial.pcm");
    let subtitles = dir.join("Source-timing.srt");
    let report = dir.join("Review.tsv");
    let stop = dir.join("cancel");
    if stop.exists() {
        fs::remove_file(&stop).map_err(msg)?;
    }
    let old: Value = fs::read(&state)
        .ok()
        .and_then(|x| serde_json::from_slice(&x).ok())
        .unwrap_or(Value::Null);
    let mut cursor = 0;
    let mut number = 0;
    let mut text_offset = 0;
    let mut flags = 0;
    let mut report_offset = 0;
    if old["fingerprint"] == fingerprint
        && old["cursor"].as_u64().is_some_and(|n| n <= duration)
        && raw.is_file()
        && subtitles.is_file()
        && report.is_file()
        && old["report_bytes"].is_u64()
    {
        cursor = old["cursor"].as_u64().unwrap();
        number = old["count"].as_u64().unwrap_or(0);
        flags = old["flagged"].as_u64().unwrap_or(0);
        text_offset = old["text_bytes"].as_u64().unwrap_or(0);
        report_offset = old["report_bytes"].as_u64().unwrap();
        opts["resume"] = old;
    } else if state.exists() {
        fs::remove_file(&state).map_err(msg)?;
    }
    let mut committed = cursor;
    let mut audio = resume(&raw, cursor * 192)?;
    let mut cc = resume(&subtitles, text_offset)?;
    let mut review = resume(&report, report_offset)?;
    if report_offset == 0 {
        writeln!(review,"\u{FEFF}Cue\tStart\tEnd\tStatus\tSubtitle\tVoice script\tRecognized English\tWord match\tVoice starts\tVoice ends\tGuide voice\tUnsubtitled speech\tNotes").map_err(msg)?;
    }
    println!("Echo's Dub Lab | Export\n{}\nStarting at {} of {}. Use Review / render to cancel. Keep the player open.",dir.display(),stamp(cursor),stamp(duration));
    diagnostic::record("render", &format!("Job {key}, starting at {cursor} ms"));
    if cursor < duration {
        let mut decoder = Process(
            media::input(&path, cursor as usize)
                .args([
                    "-map",
                    &format!("0:a:{track}"),
                    "-vn",
                    "-sn",
                    "-af",
                    "aresample=async=1:first_pts=0",
                    "-ac",
                    "2",
                    "-ar",
                    "48000",
                    "-f",
                    "s16le",
                    "pipe:1",
                ])
                .stdout(Stdio::piped())
                .stderr(logfile()?)
                .spawn()
                .map_err(msg)?,
        );
        opts["batch"] = json!(true);
        let mut sess = session::Session::default();
        sess.start(&json!({"options":opts}));
        let mut checkpoint = Value::Null;
        let mut eof = false;
        while cursor < duration {
            if stop.exists() {
                return cancel(committed);
            }
            while let Some(event) = sess.poll() {
                match event["event"].as_str().unwrap_or_default() {
                    "error" => return Err(format!("{}\n{}", event["text"], event["report"])),
                    "checkpoint" => checkpoint = event,
                    "status" => println!("{}", event["text"].as_str().unwrap_or("")),
                    "ready" => {
                        println!("Translation {}  Voice {}", event["device"], event["voice"])
                    }
                    "block" if event["partial"] != true => {
                        let end = sess.timeline.until(cursor);
                        if end <= cursor || end > duration || checkpoint["cursor"] != end {
                            return Err("Invalid render checkpoint".into());
                        }
                        let size = ((end - cursor) * 192) as usize;
                        let mut bytes = Vec::with_capacity(size);
                        if !eof {
                            decoder
                                .0
                                .stdout
                                .as_mut()
                                .unwrap()
                                .take(size as u64)
                                .read_to_end(&mut bytes)
                                .map_err(msg)?;
                            if bytes.len() != size {
                                if !decoder.0.wait().map_err(msg)?.success() {
                                    return Err(
                                        "Source audio decoder failed. See logs/native.log.".into(),
                                    );
                                }
                                eof = true;
                                diagnostic::record(
                                    "read",
                                    &format!(
                                        "Audio ends before video. Padding from {} ms",
                                        cursor + bytes.len() as u64 / 192
                                    ),
                                );
                            }
                        }
                        bytes.resize(size, 0);
                        audio
                            .write_all(&mix(bytes, &sess.timeline, cursor, gain))
                            .map_err(msg)?;
                        for c in sess
                            .timeline
                            .cues()
                            .filter(|c| c[0].as_u64().is_some_and(|x| x >= cursor && x < end))
                        {
                            let a = c[0].as_u64().unwrap();
                            let b = c[1].as_u64().unwrap();
                            number += 1;
                            let muted = gain[2] <= 0.0;
                            let has_voice = c[4].as_u64().unwrap_or(0) > 0;
                            if has_voice
                                && (c[7] != line::narration(c[2].as_str().unwrap_or(""))
                                    || c[8].as_u64().unwrap_or(0) < a
                                    || c[3].as_u64().unwrap_or(u64::MAX) > b)
                            {
                                return Err(format!(
                                    "Inconsistent cue timing or script at {}. Export data kept.",
                                    stamp(a)
                                ));
                            }
                            let state = if muted {
                                "dub_muted"
                            } else {
                                c[9].as_str().unwrap_or("review")
                            };
                            flags += u64::from(state != "dubbed");
                            let timing = |idx: usize| {
                                if has_voice {
                                    stamp(c[idx].as_u64().unwrap_or(a))
                                } else {
                                    String::new()
                                }
                            };
                            let field = |idx: usize| safe_field(c[idx].as_str().unwrap_or(""));
                            let words = if c[18] == true {
                                "yes"
                            } else if field(17).is_empty() {
                                "unchecked"
                            } else {
                                "no"
                            };
                            writeln!(review,"{number}\t{}\t{}\t{state}\t{}\t{}\t{}\t{words}\t{}\t{}\t{}\t{}\t{}",
                                stamp(a),stamp(b),field(2),field(7),field(17),timing(20),timing(21),c[19],c[15],field(16)).map_err(msg)?;
                            writeln!(
                                cc,
                                "{number}\n{} --> {}\n{}\n",
                                stamp(a),
                                stamp(b),
                                c[2].as_str().unwrap_or("")
                            )
                            .map_err(msg)?;
                        }
                        cursor = end;
                        if checkpoint["safe"] == true {
                            audio.sync_data().map_err(msg)?;
                            cc.sync_data().map_err(msg)?;
                            review.sync_data().map_err(msg)?;
                            checkpoint["report_bytes"] =
                                json!(review.stream_position().map_err(msg)?);
                            checkpoint["fingerprint"] = json!(fingerprint);
                            checkpoint["text_bytes"] = json!(cc.stream_position().map_err(msg)?);
                            checkpoint["count"] = json!(number);
                            checkpoint["flagged"] = json!(flags);
                            line::save(&state, checkpoint.to_string().as_bytes())?;
                            committed = cursor;
                        }
                        println!(
                            "{:5.1}%    {}    {number} lines    {flags} flagged",
                            100. * cursor as f64 / duration as f64,
                            stamp(cursor)
                        );
                        io::stdout().flush().map_err(msg)?;
                    }
                    _ => {}
                }
            }
            sess.request(cursor);
            std::thread::sleep(Duration::from_millis(8));
        }
    }
    drop(audio);
    drop(cc);
    drop(review);
    if stop.exists() {
        return cancel(committed);
    }
    let measurements = fs::read_to_string(&report).map_err(msg)?;
    let source_clock = fs::read_to_string(&subtitles).map_err(msg)?;
    let timed = voice_timed(&measurements, &source_clock)?;
    let primary = dir.join("English.partial.srt");
    line::save(&primary, timed.as_bytes())?;
    println!("Writing English MKV with original video stream...");
    let out = dir.join("English.mkv");
    let pending = dir.join("English.partial.mkv");
    let mut cmd = media::ffmpeg();
    cmd.arg("-y")
        .arg("-i")
        .arg(&path)
        .args(["-f", "s16le", "-ar", "48000", "-ac", "2", "-i"])
        .arg(&raw);
    if number > 0 {
        cmd.arg("-i").arg(&primary);
    }
    cmd.args([
        "-map",
        "0:V:0",
        "-map",
        "1:a:0",
        "-c:v",
        "copy",
        "-c:a",
        "flac",
        "-metadata:s:a:0",
        "language=eng",
    ]);
    if number > 0 {
        cmd.args([
            "-map",
            "2:s:0",
            "-c:s",
            "srt",
            "-metadata:s:s:0",
            "language=eng",
        ]);
    }
    let mut proc = Process(cmd.arg(&pending).stderr(logfile()?).spawn().map_err(msg)?);
    loop {
        if stop.exists() {
            return cancel(committed);
        }
        if let Some(code) = proc.0.try_wait().map_err(msg)? {
            if !code.success() {
                return Err(format!(
                    "MKV mux failed ({code}). See logs/native.log. Audio retained for resume."
                ));
            }
            break;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    println!("Checking every audio sample and embedded caption...");
    if !verify_export(&pending, &raw, &primary, number, &stop)? {
        return cancel(committed);
    }
    if line::job(&opts) != key {
        return Err("Source changed during export. Open the updated file and render again.".into());
    }
    if !check_mix(&dir, &opts, &raw, &stop, &measurements, &source_clock)? {
        return cancel(committed);
    }
    if stop.exists() {
        return cancel(committed);
    }
    line::save(&dir.join("Voice-timed.srt"), timed.as_bytes())?;
    fs::rename(&primary, dir.join("English.srt")).map_err(msg)?;
    fs::rename(&pending, &out).map_err(msg)?;
    fs::remove_file(&state).map_err(msg)?;
    fs::remove_file(&raw).map_err(msg)?;
    println!(
        "Finished {}. {number} lines, {flags} flagged before mixing. Open Check.txt for final results.",
        out.display()
    );
    diagnostic::record(
        "exported",
        &format!("Job {key}, {number} lines, {flags} flagged"),
    );
    Ok(())
}

fn safe_field(text: &str) -> String {
    let mut value = text.replace(['\t', '\r', '\n'], " ");
    if value.trim_start().starts_with(['=', '+', '-', '@']) {
        value.insert(0, '\'');
    }
    value
}
fn subtitle_rows(text: &str) -> Vec<String> {
    text.replace('\r', "")
        .split("\n\n")
        .filter_map(|s| s.trim().split_once('\n').map(|v| v.1.to_string()))
        .collect()
}
// A lossless audio stream can be compared byte-for-byte. Stay bounded even
// on long files. Keep the last checkpoint if validation or disk IO fails.
fn verify_export(movie: &Path, raw: &Path, srt: &Path, count: u64, stop: &Path) -> Res<bool> {
    let mut decoded = Process(
        media::ffmpeg()
            .arg("-i")
            .arg(movie)
            .args([
                "-map",
                "0:a:0",
                "-vn",
                "-sn",
                "-c:a",
                "pcm_s16le",
                "-f",
                "s16le",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .stderr(logfile()?)
            .spawn()
            .map_err(msg)?,
    );
    let mut stream = decoded
        .0
        .stdout
        .take()
        .ok_or("Cannot decode the exported audio")?;
    let mut source = File::open(raw).map_err(msg)?;
    let mut a = vec![0u8; 1024 * 1024];
    let mut b = vec![0u8; a.len()];
    let mut total = 0u64;
    loop {
        if stop.exists() {
            return Ok(false);
        }
        let n = source.read(&mut a).map_err(msg)?;
        if n == 0 {
            break;
        }
        stream
            .read_exact(&mut b[..n])
            .map_err(|e| format!("Audio ended early near {}. {e}", stamp(total / 192)))?;
        if a[..n] != b[..n] {
            return Err(format!(
                "Exported audio differs near {}. Original render data retained.",
                stamp(total / 192)
            ));
        }
        total += n as u64;
    }
    if stream.read(&mut b[..1]).map_err(msg)? != 0 || !decoded.0.wait().map_err(msg)?.success() {
        return Err(
            "Exported audio length or decoder status failed verification. See logs/native.log."
                .into(),
        );
    }
    if count > 0 {
        let out = media::ffmpeg()
            .arg("-i")
            .arg(movie)
            .args(["-map", "0:s:0", "-c:s", "copy", "-f", "srt", "pipe:1"])
            .output()
            .map_err(msg)?;
        let expected = subtitle_rows(&fs::read_to_string(srt).map_err(msg)?);
        let actual = subtitle_rows(&String::from_utf8(out.stdout).map_err(msg)?);
        if !out.status.success() || actual != expected || actual.len() as u64 != count {
            return Err(format!("Subtitle verification failed. Expected {count} cues, decoded {}. Check timing and text in English.partial.srt. Render data retained.",actual.len()));
        }
    }
    println!(
        "Verified {} stereo frames and {count} embedded cues.",
        total / 4
    );
    Ok(true)
}
#[test]
fn reporting() {
    assert_eq!(safe_field("=1\n2"), "'=1 2");
    assert_eq!(
        subtitle_rows("1\r\na --> b\r\n[unclear]\r\n\r\n"),
        vec!["a --> b\n[unclear]"]
    );
}

// The primary SRT and embedded track follow audible speech.
// Unvoiced markers and protected source lines keep their scheduled clocks.
fn voice_timed(report: &str, srt: &str) -> Res<String> {
    let text = subtitle_rows(srt);
    let mut rows = Vec::new();
    for (n, line) in report.lines().skip(1).enumerate() {
        let cols = line.split('\t').collect::<Vec<_>>();
        if cols.len() != 13 {
            return Err("Incomplete timing record".into());
        }
        let (_, words) = text
            .get(n)
            .and_then(|s| s.split_once('\n'))
            .ok_or("Missing cue during timing validation")?;
        let (a, b) = if cols[8].is_empty() || cols[8] >= cols[9] {
            (cols[1], cols[2])
        } else {
            (cols[8], cols[9])
        };
        rows.push((a, b, words));
    }
    if text.len() != rows.len() {
        return Err("Timing report count differs from SRT".into());
    }
    rows.sort_by_key(|row| row.0);
    Ok(rows
        .into_iter()
        .enumerate()
        .map(|(i, (a, b, s))| format!("{}\n{a} --> {b}\n{s}\n\n", i + 1))
        .collect::<String>())
}
#[test]
fn alternative_clock_keeps_unclear() {
    let report="header\n1\t00:00:01,000\t00:00:02,500\tunclear_only\t[unclear]\t\t\tunchecked\t\t\tfalse\tfalse\tnote\n";
    let srt = "1\n00:00:01,000 --> 00:00:02,500\n[unclear]\n\n";
    assert_eq!(voice_timed(report, srt).unwrap(), srt);
    assert!(voice_timed("header", srt).is_err());
}

fn millis(s: &str) -> Res<u64> {
    let mut n = s.split([':', ',']);
    let mut part = || {
        n.next()
            .and_then(|v| v.parse::<u64>().ok())
            .ok_or_else(|| "Invalid report timestamp".to_owned())
    };
    let (h, m, s, f) = (part()?, part()?, part()?, part()?);
    if h > 1200 || m > 59 || s > 59 || f > 999 || n.next().is_some() {
        return Err("Out of range report timestamp".into());
    }
    Ok(((h * 60 + m) * 60 + s) * 1000 + f)
}

// Read the exact stereo PCM that passed bit-for-bit comparison against the
// decoded MKV. Never grade an original-language fallback as English.
fn check_mix(
    dir: &Path,
    opts: &Value,
    raw: &Path,
    stop: &Path,
    report: &str,
    original: &str,
) -> Res<bool> {
    use std::fmt::Write as _;
    let checking = opts["verify_words"] != false;
    let mut audio = File::open(raw).map_err(msg)?;
    let duration = audio.metadata().map_err(msg)?.len() / 192;
    let cues = subtitle_rows(original);
    let mut check = String::new();
    let mut unclear = String::new();
    let mut table =
        String::from("\u{FEFF}Cue\tStart\tEnd\tExpected English\tHeard in mix\tResult\n");
    let mut slots = vec![];
    let mut confirmed = 0usize;
    let mut total = 0usize;
    let mut concerns = 0usize;
    let mut missing = 0usize;
    let mut source_gaps = 0usize;
    let mut transcriber = None;
    let quality = opts["quality"].as_u64().unwrap_or(0).min(2) as usize;
    let model = models::dir().join(models::ASR[quality]);
    if checking && !cues.is_empty() && model.is_file() {
        let cuda = opts["cuda"] == true;
        if cuda {
            cuda::enable()?;
        }
        match models::verify(true, quality)
            .and_then(|_| speech::Speech::load(&model, cuda || opts["gpu"] == true, cuda))
        {
            Ok(s) => {
                println!("Checking the final stereo mix on {}.", s.device);
                transcriber = Some(s);
            }
            Err(why) => {
                writeln!(check, "Final recognizer unavailable. {why}").unwrap();
                diagnostic::record("final_readback", &why);
            }
        }
    }
    for (i, row) in report.lines().skip(1).enumerate() {
        if stop.exists() {
            return Ok(false);
        }
        let c = row.split('\t').collect::<Vec<_>>();
        if c.len() != 13 || i >= cues.len() {
            return Err("Incomplete final report".into());
        }
        let (a, b) = (millis(c[1])?, millis(c[2])?);
        let subtitle = cues[i].split_once('\n').ok_or("Missing subtitle")?.1;
        let script = line::narration(subtitle);
        let (on, off) = if c[8].is_empty() {
            (a, b)
        } else {
            (millis(c[8])?, millis(c[9])?)
        };
        if on < a || off > b || off <= on || off > duration {
            return Err(format!("Invalid voice clock at {}", c[1]));
        }
        slots.push((a, b, c[11] == "true"));
        let when = format!("{} – {}", stamp(on), stamp(off));
        if subtitle.contains("[unclear]") {
            writeln!(unclear, "{} – {}    {}", c[1], c[2], subtitle).unwrap();
        }
        let mut heard = String::new();
        if !script.is_empty() {
            total += 1;
        }
        let result = if script.is_empty() {
            "marker only"
        } else if c[3] == "dub_muted" || c[8].is_empty() {
            missing += 1;
            "no English voice"
        } else if off - on > 58_000 {
            "long cue, check manually"
        } else if let Some(ref mut model) = transcriber {
            println!("Final mix • {} of {} • {}", i + 1, cues.len(), stamp(on));
            let from = on.saturating_sub(20).max(a);
            let until = (off + 24).min(b);
            let mut buf = vec![0u8; ((until - from) * 192) as usize];
            audio
                .seek(SeekFrom::Start(from * 192))
                .and_then(|_| audio.read_exact(&mut buf))
                .map_err(msg)?;
            let samples = buf
                .chunks_exact(4)
                .map(|k| {
                    (i16::from_le_bytes([k[0], k[1]]) as f32
                        + i16::from_le_bytes([k[2], k[3]]) as f32)
                        / 65536.
                })
                .collect::<Vec<_>>();
            if speakers::rms(&samples) < 0.0002 {
                missing += 1;
                "silent mix"
            } else {
                heard = model
                    .readback(&samples)
                    .unwrap_or_else(|e| format!("Readback error. {e}"));
                if !line::tokens(&script).is_empty()
                    && line::tokens(&script) == line::tokens(&heard)
                {
                    confirmed += 1;
                    "match"
                } else {
                    "check mix"
                }
            }
        } else {
            "unchecked"
        };
        writeln!(
            table,
            "{}\t{}\t{}\t{}\t{}\t{}",
            i + 1,
            stamp(on),
            stamp(off),
            safe_field(&script),
            safe_field(&heard),
            result
        )
        .unwrap();
        if c[3] != "dubbed" || (checking && result != "match") || result == "no English voice" {
            concerns += 1;
            writeln!(
                check,
                "{when}    {}    {result}\n  {}  {}",
                c[3], subtitle, c[12]
            )
            .unwrap();
            if result == "check mix" {
                writeln!(check, "  Heard in mix    {}", safe_field(&heard)).unwrap();
            }
        }
    }
    if checking {
        let scan: Value =
            serde_json::from_slice(&fs::read(dir.join("Source-scan.json")).map_err(msg)?)
                .map_err(msg)?;
        let planned: Vec<(u64, u64)> =
            serde_json::from_value(scan["planned"].clone()).map_err(msg)?;
        let speech: Vec<(u64, u64)> =
            serde_json::from_value(scan["speech"].clone()).map_err(msg)?;
        let mut counts = std::collections::HashMap::new();
        for &(a, b, added) in &slots {
            if !added {
                *counts.entry((a, b)).or_insert(0usize) += 1;
            }
        }
        for (a, b) in planned {
            let n = counts.entry((a, b.min(duration))).or_default();
            if *n == 0 {
                writeln!(
                    check,
                    "{} – {}    Expected subtitle missing from the render.",
                    stamp(a),
                    stamp(b)
                )
                .unwrap();
                source_gaps += 1;
            } else {
                *n -= 1;
            }
        }
        for (a, b) in speech {
            if b <= a + 220 {
                continue;
            }
            let end = slots.partition_point(|v| v.0 < b);
            if !slots[..end]
                .iter()
                .rev()
                .any(|&(x, y, _)| y.min(b) > x.max(a) + 75)
            {
                writeln!(
                    check,
                    "{} – {}    Detected speech without a matching subtitle. Check the original.",
                    stamp(a),
                    stamp(b)
                )
                .unwrap();
                source_gaps += 1;
            }
        }
    }
    if unclear.is_empty() {
        unclear = "No [unclear] markers in this export.\n".into();
    }
    let summary = if checking {
        format!("{} cues. {confirmed}/{total} voiced scripts matched in the finished mix. {missing} missing or muted. {concerns} cues to review. {source_gaps} coverage warnings.",cues.len())
    } else {
        format!("Quick render. {} cues. {missing} missing or muted. {concerns} cues to review. Final word and full-track coverage checks were off.",cues.len())
    };
    println!("{summary}");
    if check.is_empty() {
        check =
            "No additional flags. Automatic checks can miss quiet or overlapping words.\n".into();
    }
    line::save(&dir.join("Mix-check.tsv"), table.as_bytes())?;
    line::save(&dir.join("Unclear.txt"), unclear.as_bytes())?;
    line::save(
        &dir.join("Check.txt"),
        format!(
            "Echo's Dub Lab 2.4.0\n{summary}\n\n{check}\nUnclear subtitle intervals\n{unclear}"
        )
        .as_bytes(),
    )?;
    Ok(true)
}
#[test]
fn clocks_are_reversible() {
    for v in [0, 1, 975, 29196, 65500, 3600123, 359999999] {
        assert_eq!(millis(&stamp(v)).unwrap(), v);
    }
    assert!(millis("00:00:99,000").is_err());
}
