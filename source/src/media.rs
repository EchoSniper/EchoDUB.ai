use super::*;
use std::process::Stdio;
pub fn ffmpeg() -> Command {
    #[cfg(windows)]
    let mut cmd = command(root().join("native/ffmpeg.exe"));
    #[cfg(not(windows))]
    let mut cmd = command("ffmpeg");
    cmd.args([
        "-nostdin",
        "-hide_banner",
        "-loglevel",
        "error",
        "-threads",
        "3",
        "-filter_threads",
        "2",
        "-protocol_whitelist",
        "file,pipe",
    ]);
    cmd
}
fn input(path: &Path, ms: usize) -> Command {
    let mut c = ffmpeg();
    c.args(["-ss", &format!("{:.3}", ms as f64 / 1000.), "-i"])
        .arg(path);
    c
}
pub fn read(path: &Path, track: usize, ms: usize, duration: usize) -> Res<Vec<f32>> {
    let o = input(path, ms)
        .args([
            "-t",
            &format!("{:.3}", duration as f64 / 1000.),
            "-map",
            &format!("0:a:{track}"),
            "-ac",
            "1",
            "-ar",
            "48000",
            "-af",
            "aresample=async=1:first_pts=0",
            "-f",
            "f32le",
            "pipe:1",
        ])
        .output()
        .map_err(msg)?;
    if !o.status.success() {
        return Err(format!(
            "Audio decode failed. {}",
            String::from_utf8_lossy(&o.stderr)
                .chars()
                .take(230)
                .collect::<String>()
        ));
    }
    let mut x = floats(&o.stdout);
    x.resize(duration * 48, 0.);
    Ok(x)
}
fn floats(data: &[u8]) -> Vec<f32> {
    data.chunks_exact(4)
        .map(|v| f32::from_le_bytes(v.try_into().unwrap()))
        .collect()
}

pub type Cue = (usize, usize, String);
#[derive(Clone, Debug)]
pub struct Info {
    pub path: PathBuf,
    pub duration: usize,
    pub width: usize,
    pub height: usize,
    pub fps: f64,
    pub audio: Vec<String>,
    pub subtitles: Vec<(usize, String)>,
}
fn stamp(s: &str) -> Option<usize> {
    let mut v = s.trim().split(':').rev();
    let sec = v.next()?.replace(',', ".").parse::<f64>().ok()?;
    let m = v.next()?.parse::<usize>().ok()?;
    let h = v.next().unwrap_or("0").parse::<usize>().ok()?;
    if h > 1200 || m > 10000 || !(0.0..60.1).contains(&sec) {
        return None;
    }
    Some((h * 60 + m) * 60000 + (sec * 1000.).round() as usize)
}
fn probe_output(path: &Path, log: &str) -> Res<Info> {
    let mut duration = 0;
    let (mut w, mut h, mut fps) = (0, 0, 24.0);
    let (mut audio, mut subtitles) = (vec![], vec![]);
    let mut sub = 0;
    for l in log.lines().map(str::trim) {
        if let Some(s) = l.strip_prefix("Duration: ") {
            duration = stamp(
                s.split(", start")
                    .next()
                    .unwrap()
                    .split(',')
                    .next()
                    .unwrap(),
            )
            .unwrap_or(0);
            continue;
        }
        if !l.starts_with("Stream #0:") {
            continue;
        }
        let lang = l
            .split(": ")
            .next()
            .and_then(|s| s.split_once('('))
            .and_then(|(_, s)| s.split_once(')'))
            .map(|(lang, _)| lang.to_uppercase())
            .unwrap_or_default();
        let label = |i: usize, s: &str| {
            format!(
                "{}  {}  {}",
                i + 1,
                lang,
                s.split_whitespace()
                    .next()
                    .unwrap_or("")
                    .trim_end_matches(',')
            )
        };
        if let Some((_, s)) = l.split_once(": Audio: ") {
            audio.push(label(audio.len(), s))
        }
        if let Some((_, s)) = l.split_once(": Subtitle: ") {
            if ["subrip", "ass", "ssa", "webvtt", "text", "mov_text"]
                .iter()
                .any(|v| s.starts_with(v))
            {
                subtitles.push((sub, label(sub, s)))
            }
            sub += 1
        }
        if let Some((_, s)) = l.split_once(": Video: ") {
            if w > 0 || s.contains("attached pic") {
                continue;
            }
            for item in s.split(',').map(str::trim) {
                if let Some((a, b)) = item.split_whitespace().next().unwrap_or("").split_once('x') {
                    if let (Ok(x), Ok(y)) = (a.parse::<usize>(), b.parse::<usize>()) {
                        if x > 0 && y > 0 && x <= 32768 && y <= 32768 {
                            w = x;
                            h = y
                        }
                    }
                }
                if let Some(v) = item.strip_suffix(" fps") {
                    fps = v.parse::<f64>().unwrap_or(24.).clamp(1., 60.)
                }
            }
        }
    }
    if w == 0 || h == 0 || duration == 0 || audio.is_empty() {
        return Err("Choose a local video with an audio track and a known duration.".to_string());
    }
    let scale = (1920. / w as f64).min(1080. / h as f64).min(1.);
    let even = |x: usize| ((x as f64 * scale / 2.).round() as usize * 2).max(2);
    Ok(Info {
        path: path.to_owned(),
        duration,
        width: even(w),
        height: even(h),
        fps,
        audio,
        subtitles,
    })
}
pub fn probe(path: &Path) -> Res<Info> {
    if !path.is_file() {
        return Err("File not found. Choose a local video.".into());
    }
    let path = if path.is_relative() {
        std::env::current_dir().map_err(msg)?.join(path)
    } else {
        path.to_owned()
    };
    let o = ffmpeg()
        .args(["-loglevel", "info", "-i"])
        .arg(&path)
        .output()
        .map_err(|e| format!("Cannot start FFmpeg. Extract the full folder. {e}"))?;
    probe_output(&path, &String::from_utf8_lossy(&o.stderr))
}
fn clean(text: &str) -> String {
    if text.contains(['♪', '♫', '♬']) {
        return String::new();
    }
    let mut out = String::new();
    let mut end = None;
    for c in text.chars() {
        if let Some(d) = end {
            if c == d {
                end = None
            }
            continue;
        }
        end = match c {
            '[' => Some(']'),
            '(' => Some(')'),
            '{' => Some('}'),
            '<' => Some('>'),
            _ => None,
        };
        if end.is_none() {
            out.push(c)
        } else {
            out.push(' ')
        }
    }
    let out = out
        .replace("\\N", " ")
        .replace("&amp;", "&")
        .replace("’", "'")
        .replace('…', "...")
        .replace('—', ", ");
    let mut line = out
        .trim_matches([' ', '-', '–'])
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if let Some((name, rest)) = line.split_once(':') {
        if name.len() < 22 && name.chars().all(|c| c.is_ascii_uppercase() || c == ' ') {
            line = rest.trim().to_owned()
        }
    }
    if !line.chars().any(|c| c.is_ascii_alphabetic())
        || [
            "subtitles by",
            "translated by",
            "timing by",
            "thank you for watching",
            "thanks for watching",
            "www.",
            "http",
            "typesetting",
        ]
        .iter()
        .any(|v| line.to_ascii_lowercase().starts_with(v))
    {
        String::new()
    } else {
        line.chars().take(500).collect()
    }
}
fn parse_srt(text: &str) -> Vec<Cue> {
    let mut lines = vec![];
    for group in text.replace('\r', "").split("\n\n") {
        let mut iter = group.lines();
        let Some((a, b)) = iter.find_map(|l| l.split_once("-->")) else {
            continue;
        };
        if let (Some(a), Some(b)) = (stamp(a), stamp(b.split_whitespace().next().unwrap_or(""))) {
            let t = clean(&iter.collect::<Vec<_>>().join(" "));
            if a < b && !t.is_empty() {
                lines.push((a, b, t))
            }
        }
    }
    lines.sort_unstable();
    lines
}
pub fn captions(video: &Path, sub: i64, external: &str) -> Res<Vec<Cue>> {
    let path = if external.is_empty() {
        video
    } else {
        Path::new(external)
    };
    if !external.is_empty() && path.metadata().map_err(msg)?.len() > 32_000_000 {
        return Err("Choose a smaller subtitle file.".into());
    }
    let map = format!("0:s:{}", if external.is_empty() { sub } else { 0 });
    let o = ffmpeg()
        .arg("-i")
        .arg(path)
        .args(["-map", &map, "-f", "srt", "-fs", "32000000", "pipe:1"])
        .output()
        .map_err(msg)?;
    let lines = parse_srt(&String::from_utf8_lossy(&o.stdout));
    if !o.status.success() || lines.is_empty() {
        return Err(
            "No English text dialogue found. Try translating audio or selecting an English SRT."
                .into(),
        );
    }
    Ok(lines)
}
pub fn pcm16k(samples: &[f32]) -> Vec<f32> {
    let mut f: [f32; 61] = std::array::from_fn(|i| {
        let z = (i as f32 - 30.) * std::f32::consts::PI;
        if i == 30 {
            1.
        } else {
            (z * 0.302).sin() / (z * 0.302) * (0.5 + 0.5 * (z / 30.).cos())
        }
    });
    let total = f.iter().sum::<f32>();
    f.iter_mut().for_each(|v| *v /= total);
    let mut x = vec![0.; samples.len() + 60];
    x[30..samples.len() + 30].copy_from_slice(samples);
    x.windows(61)
        .step_by(3)
        .map(|w| f.iter().zip(w).map(|(a, b)| a * b).sum())
        .collect()
}
pub fn boundary(limit: usize, spans: &[(usize, usize)]) -> usize {
    if limit <= 18500 {
        return limit;
    }
    if !spans.iter().any(|&(a, b)| a < 14500 && 14500 < b) {
        return 14500;
    }
    spans
        .iter()
        .flat_map(|&(a, b)| [a, b])
        .filter(|v| (10400..=18900).contains(v))
        .min_by_key(|n| n.abs_diff(14500))
        .unwrap_or(14500)
}
pub fn lines(raw: Vec<Cue>, spans: &[(usize, usize)], limit: usize, subs: bool) -> Vec<Cue> {
    let mut cues: Vec<Cue> = vec![];
    for (a, b, text) in raw {
        let words = clean(&text);
        if words.is_empty() || a >= limit {
            continue;
        }
        let mut groups: Vec<(usize, usize)> = vec![];
        for &(l, r) in spans {
            let (p, q) = (l.max(a), r.min(b).min(limit));
            if q <= p + 65 {
                continue;
            }
            if let Some(last) = groups.last_mut() {
                if p < last.1 + 180 {
                    last.1 = q;
                    continue;
                }
            }
            groups.push((p, q))
        }
        if groups.is_empty() {
            continue;
        }
        let (begin, end) = (groups[0].0, groups.last().unwrap().1);
        if end < begin + 155 {
            continue;
        }
        if let Some((p, q, _)) = cues.last() {
            if begin < *p + 140 {
                if end - begin <= q - p {
                    continue;
                }
                cues.pop();
            }
        }
        if cues
            .last()
            .is_some_and(|(_, q, t)| *q + 100 > begin && t == &words)
        {
            continue;
        }
        let sentences: Vec<_> = words
            .split_inclusive(['!', '?', '.'])
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .collect();
        if !subs
            && groups.len() > 1
            && sentences.len() == groups.len()
            && groups.iter().all(|(p, q)| q - p > 350)
        {
            for ((p, q), s) in groups.into_iter().zip(sentences) {
                cues.push((p, q, s.into()))
            }
        } else {
            cues.push((begin, end, words))
        }
    }
    cues
}
pub fn fit(mut x: Vec<f32>, capacity: usize) -> Res<Vec<f32>> {
    if x.is_empty() || capacity == 0 {
        return Ok(vec![]);
    }
    if x.len() > capacity {
        let mut filters = vec![];
        let mut f = x.len() as f64 / capacity as f64 * 1.01;
        while f > 1.0001 {
            let step = f.min(2.);
            filters.push(format!("atempo={step:.6}"));
            f /= step
        }
        let mut c = ffmpeg()
            .args([
                "-f",
                "f32le",
                "-ar",
                "48000",
                "-ac",
                "1",
                "-i",
                "pipe:0",
                "-af",
                &filters.join(","),
                "-f",
                "f32le",
                "pipe:1",
            ])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(msg)?;
        let mut input = c.stdin.take().unwrap();
        let data: Vec<u8> = x.iter().flat_map(|f| f.to_le_bytes()).collect();
        let tx = std::thread::spawn(move || input.write_all(&data));
        let o = c.wait_with_output().map_err(msg)?;
        tx.join()
            .map_err(|_| "Audio filter stopped")?
            .map_err(msg)?;
        if !o.status.success() {
            return Err("Could not fit the English speech to the scene.".into());
        }
        x = floats(&o.stdout);
        x.truncate(capacity);
    }
    if x.is_empty() {
        return Ok(x);
    }
    let rms = (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    let g = (0.94 / (voice::peak(&x) + 1e-6))
        .min(0.135 / (rms + 1e-6))
        .min(8.);
    let n = x.len();
    let ramp = (n / 2).clamp(1, 720);
    for (i, s) in x.iter_mut().enumerate() {
        *s *= g * (i.min(n - 1 - i).min(ramp) as f32 / ramp as f32)
    }
    Ok(x)
}
#[test]
fn timing() {
    assert_eq!(stamp("01:01:03,234"), Some(3663234));
    assert_eq!(boundary(20000, &[(1000, 15700)]), 15700);
    assert_eq!(parse_srt("1\r\n00:00:01,500 --> 00:00:03,300\r\n<i>Hello.</i>\r\n\r\n2\r\n00:00:04,000 --> 00:00:05,005\r\n[music]").len(),1);
    assert!(lines(vec![(0, 3000, "Hello".into())], &[], 3000, false).is_empty());
}

// Each decoder owns a small pool of reusable frames. A full pipe backpressures
// FFmpeg while paused or while a dub is catching up. Drop cancels a seek.
use std::{
    io::Read,
    process::Child,
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    thread,
};
pub struct Pipe {
    child: Child,
    rx: Receiver<(Vec<u8>, usize)>,
    pool: SyncSender<Vec<u8>>,
    pub eof: bool,
    pub frames: usize,
}
impl Pipe {
    fn spawn(mut cmd: Command, size: usize, depth: usize) -> Res<Self> {
        let mut child = cmd
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(msg)?;
        let mut source = child.stdout.take().unwrap();
        let (send, rx) = mpsc::sync_channel(depth);
        let (pool, free) = mpsc::sync_channel(depth + 2);
        for _ in 0..depth + 2 {
            pool.send(vec![0u8; size]).unwrap()
        }
        thread::spawn(move || {
            while let Ok(mut buf) = free.recv() {
                let mut n = 0;
                while n < size {
                    match source.read(&mut buf[n..]) {
                        Ok(0) | Err(_) => break,
                        Ok(k) => n += k,
                    }
                }
                if n == 0 {
                    break;
                }
                if n < size {
                    buf[n..].fill(0)
                }
                if send.send((buf, n)).is_err() || n < size {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            rx,
            pool,
            eof: false,
            frames: 0,
        })
    }
    pub fn take(&mut self) -> Res<Option<Vec<u8>>> {
        if self.eof {
            return Ok(None);
        }
        match self.rx.try_recv() {
            Ok((buf, n)) => {
                self.frames += 1;
                if n < buf.len() && buf.len() > 3840 {
                    return Err("An incomplete video frame was received.".into());
                }
                Ok(Some(buf))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => {
                self.eof = true;
                if self.frames == 0
                    || self
                        .child
                        .try_wait()
                        .ok()
                        .flatten()
                        .is_some_and(|s| !s.success())
                {
                    Err("FFmpeg stopped. Try a different file or audio track.".into())
                } else {
                    Ok(None)
                }
            }
        }
    }
    pub fn give(&self, buf: Vec<u8>) {
        if !buf.is_empty() {
            let _ = self.pool.try_send(buf);
        }
    }
}
impl Drop for Pipe {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
pub struct Playback {
    pub video: Pipe,
    pub audio: Pipe,
    pub base: usize,
    pub submitted: usize,
    pub image: Vec<u8>,
    fps: f64,
    pub gain: f64,
}
impl Playback {
    pub fn new(info: &Info, track: usize, base: usize) -> Res<Self> {
        if track >= info.audio.len() {
            return Err("Invalid audio track.".into());
        }
        let mut v = input(&info.path, base);
        let f = format!(
            "fps=fps={:.6}:start_time=0,scale={}:{}:flags=fast_bilinear,format=bgra",
            info.fps, info.width, info.height
        );
        v.args([
            "-map", "0:V:0", "-an", "-sn", "-vf", &f, "-threads", "1", "-c:v", "rawvideo",
            "-pix_fmt", "bgra", "-f", "rawvideo", "pipe:1",
        ]);
        let mut a = input(&info.path, base);
        a.args([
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
        ]);
        Ok(Self {
            video: Pipe::spawn(v, info.width * info.height * 4, 3)?,
            audio: Pipe::spawn(a, 3840, 9)?,
            base,
            submitted: base,
            image: vec![],
            fps: info.fps,
            gain: 1.0,
        })
    }
    pub fn picture(&mut self, ms: usize) -> Res<bool> {
        let want = (ms.saturating_sub(self.base) as f64 * self.fps / 1000.).floor() as usize;
        let mut changed = false;
        while self.video.frames <= want {
            let Some(buf) = self.video.take()? else { break };
            self.video.give(std::mem::replace(&mut self.image, buf));
            changed = true;
        }
        Ok(changed)
    }
    pub fn behind(&self, ms: usize) -> bool {
        !self.video.eof
            && (ms.saturating_sub(self.base) as f64)
                > self.video.frames as f64 * 1000. / self.fps + 120.
    }
    pub fn mix(
        &mut self,
        timeline: Option<&timeline::Timeline>,
        length: usize,
        level: f64,
        original: f64,
    ) -> Res<Option<Vec<u8>>> {
        let pos = self.submitted;
        let stop = (pos + 20).min(length);
        if pos >= length || timeline.is_some_and(|t| t.until(pos as u64) < stop as u64) {
            return Ok(None);
        }
        let mut data = match self.audio.take()? {
            Some(x) => x,
            None if self.audio.eof => vec![0; 3840],
            None => return Ok(None),
        };
        let old = self.gain;
        let mut english = [0u8; 1920];
        if let Some(t) = timeline {
            self.gain = t.gain(pos as u64, self.gain, original);
            t.fill(pos as u64 * 48, &mut english, false);
        } else {
            self.gain = 1.
        }
        for (i, frame) in data.chunks_exact_mut(4).enumerate() {
            let mix = old + (self.gain - old) * (i + 1) as f64 / 960.;
            let dub = i16::from_le_bytes([english[i * 2], english[i * 2 + 1]]) as f64;
            for ch in frame.chunks_exact_mut(2) {
                let sample = ((i16::from_le_bytes([ch[0], ch[1]]) as f64 * mix + dub) * level)
                    .round() as i16;
                ch.copy_from_slice(&sample.to_le_bytes());
            }
        }
        self.submitted = stop;
        Ok(Some(data))
    }
}
#[test]
fn playback_real_clip() {
    let path = root().join("samples/Japanese.mkv");
    let info = probe(&path).unwrap();
    for from in [0, 1520] {
        let mut p = Playback::new(&info, 0, from).unwrap();
        let mut sound = false;
        let start = std::time::Instant::now();
        while p.submitted < from + 2200 {
            assert!(start.elapsed().as_secs() < 20);
            p.picture(p.submitted).unwrap();
            if !p.image.is_empty() && !p.behind(p.submitted) {
                if let Some(data) = p.mix(None, info.duration, 0.7, 0.2).unwrap() {
                    sound |= data.iter().any(|v| *v != 0);
                    p.audio.give(data);
                    continue;
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert!(sound);
        assert!(p.video.frames > 45);
        assert!(p.image.iter().any(|v| *v != 0))
    }
}
