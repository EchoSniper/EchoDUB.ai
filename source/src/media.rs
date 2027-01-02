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
pub fn input(path: &Path, ms: usize) -> Command {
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
pub fn floats(data: &[u8]) -> Vec<f32> {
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
    let mut subtitle_meta = false;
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
            if subtitle_meta {
                if let Some((field, text)) = l.split_once(':') {
                    if field.trim().eq_ignore_ascii_case("title") {
                        if let Some((_, label)) = subtitles.last_mut() {
                            let label: &mut String = label;
                            label.push_str("  ");
                            label.extend(text.trim().chars().take(75));
                        }
                    }
                }
            }
            continue;
        }
        subtitle_meta = false;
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
                let mut name = label(sub, s);
                if s.contains("(forced)") {
                    name.push_str(" forced");
                }
                if s.contains("(default)") {
                    name.push_str(" default");
                }
                subtitles.push((sub, name));
                subtitle_meta = true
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
pub fn canonical_markers(text: &str) -> String {
    let mut result = String::new();
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        if ch == '[' {
            let after = chars.as_str();
            if let Some(tail) = after
                .get(..8)
                .filter(|t| t.eq_ignore_ascii_case("unclear]"))
            {
                result.push_str("[unclear]");
                chars = after[tail.len()..].chars();
                continue;
            }
        }
        result.push(ch)
    }
    result
}
pub fn clean(text: &str) -> String {
    if text.contains(['♪', '♫', '♬']) {
        return String::new();
    }
    let mut out = String::new();
    let mut end = None;
    let mut bracket = String::new();
    for c in text.chars() {
        if let Some(d) = end {
            if c == d {
                if d == ']' && bracket.trim().eq_ignore_ascii_case("unclear") {
                    out.push_str("[unclear] ");
                }
                bracket.clear();
                end = None
            } else if d == ']' && bracket.len() < 32 {
                bracket.push(c);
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
        .replace("[unclear] ,", "[unclear],")
        .replace("[unclear] .", "[unclear].")
        .replace("[unclear] !", "[unclear]!")
        .replace("[unclear] ?", "[unclear]?");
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
    if !line.chars().any(|c| c.is_alphabetic())
        || [
            "subtitles by",
            "translated by",
            "timing by",
            "www.",
            "http",
            "typesetting",
        ]
        .iter()
        .any(|v| line.to_ascii_lowercase().starts_with(v))
    {
        String::new()
    } else {
        line
    }
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caption {
    pub a: usize,
    pub b: usize,
    pub text: String,
    pub who: String,
}
impl Caption {
    pub fn source_language(&self) -> bool {
        self.text.chars().any(
            |c| matches!(c,'\u{3040}'..='\u{30ff}'|'\u{3400}'..='\u{9fff}'|'\u{ac00}'..='\u{d7af}'),
        )
    }
}
fn caption(a: usize, b: usize, text: &str, actor: &str, style: &str) -> Option<Caption> {
    let text = text.trim();
    let style = style.to_lowercase();
    let lower = text.to_lowercase();
    if b <= a
        || style.split(|c: char| !c.is_alphabetic()).any(|s| {
            matches!(
                s,
                "sign"
                    | "signs"
                    | "lyrics"
                    | "karaoke"
                    | "title"
                    | "credits"
                    | "typesetting"
                    | "op"
                    | "ed"
                    | "songs"
                    | "song"
            )
        })
        || [
            "[sign",
            "sign:",
            "(sign)",
            "<c.sign",
            "on-screen text:",
            "onscreen:",
            "title card:",
        ]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
        || text.contains("{\\p1")
        || text.contains("{\\p2")
    {
        return None;
    }
    let mut who = actor.trim();
    if who.is_empty() {
        if let Some((_, tail)) = text.split_once("<v ") {
            who = tail.split('>').next().unwrap_or("").trim();
        } else if let Some((label, _)) = text.split_once(':') {
            let name = label
                .rsplit(['>', '}'])
                .next()
                .unwrap_or("")
                .trim_matches([' ', '-']);
            if name.len() <= 32
                && name
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c == ' ' || c == '-')
            {
                who = name;
            }
        }
    }
    let text = clean(&text.replace("\\h", " ").replace("\\n", " "));
    if text.is_empty() {
        return None;
    }
    Some(Caption {
        a,
        b,
        text,
        who: who.to_uppercase(),
    })
}
// Strip non-dialogue rows separately. A music row should never remove
// dialogue sharing its timestamp. Keep split voices and wrapped sentences.
fn rows<'a>(s: &'a str) -> Vec<&'a str> {
    let mut out = vec![];
    for row in s.lines() {
        let row = row.trim();
        if row.is_empty() || row.contains(['♪', '♫', '♬']) {
            continue;
        }
        let mut cuts = row
            .match_indices("<v ")
            .map(|(pos, _)| pos)
            .collect::<Vec<_>>();
        if cuts.len() > 1 {
            cuts[0] = 0;
            cuts.push(row.len());
            for part in cuts.windows(2) {
                out.push(row[part[0]..part[1]].trim())
            }
        } else {
            out.push(row)
        }
    }
    out
}
fn parse_srt(text: &str) -> Vec<Caption> {
    let mut lines = vec![];
    let normalized = text
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    for group in normalized.split("\n\n") {
        if matches!(
            group.split_whitespace().next(),
            Some("NOTE" | "STYLE" | "REGION")
        ) {
            continue;
        }
        let mut iter = group.lines();
        let Some((a, b)) = iter.find_map(|l| l.split_once("-->")) else {
            continue;
        };
        if let (Some(a), Some(b)) = (stamp(a), stamp(b.split_whitespace().next().unwrap_or(""))) {
            let body = iter.collect::<Vec<_>>().join("\n");
            let raw = rows(&body);
            if raw.len() > 1
                && raw.iter().all(|t| {
                    let t = t.trim_start();
                    t.starts_with(['-', '–', '—'])
                        || t.contains("<v ")
                        || t.split_once(':').is_some_and(|(label, _)| {
                            label.len() < 30
                                && label.chars().all(|c| c.is_ascii_uppercase() || c == ' ')
                        })
                })
            {
                lines.extend(raw.into_iter().filter_map(|t| caption(a, b, t, "", "")));
            } else {
                lines.extend(caption(a, b, &raw.join(" "), "", ""))
            }
        }
    }
    lines.sort_by_key(|c| c.a);
    lines
}
fn parse_ass(text: &str) -> Vec<Caption> {
    let mut out = vec![];
    let mut fields = "layer,start,end,style,name,marginl,marginr,marginv,effect,text"
        .split(',')
        .map(str::to_owned)
        .collect::<Vec<_>>();
    let mut events = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            events = line.eq_ignore_ascii_case("[events]");
            continue;
        }
        if !events {
            continue;
        }
        let Some((kind, tail)) = line.split_once(':') else {
            continue;
        };
        if kind.eq_ignore_ascii_case("format") {
            fields = tail.split(',').map(|s| s.trim().to_lowercase()).collect();
            continue;
        }
        if !kind.eq_ignore_ascii_case("dialogue") {
            continue;
        }
        let cols = tail
            .splitn(fields.len(), ',')
            .map(str::trim)
            .collect::<Vec<_>>();
        let get = |name: &str| {
            fields
                .iter()
                .position(|s| s == name)
                .and_then(|i| cols.get(i).copied())
                .unwrap_or("")
        };
        if let (Some(a), Some(b)) = (stamp(get("start")), stamp(get("end"))) {
            let actor = if get("name").is_empty() {
                get("actor")
            } else {
                get("name")
            };
            let text = get("text");
            let joined = text.replace("\\N", "\n").replace("\\n", "\n");
            let parts = rows(&joined);
            if parts.len() > 1
                && parts.iter().all(|p| {
                    p.starts_with(['-', '–', '—'])
                        || p.split_once(':').is_some_and(|(n, _)| {
                            n.len() < 30 && n.chars().all(|c| c.is_ascii_uppercase() || c == ' ')
                        })
                })
            {
                out.extend(
                    parts
                        .into_iter()
                        .filter_map(|t| caption(a, b, t, "", get("style"))),
                );
            } else {
                out.extend(caption(a, b, &parts.join(" "), actor, get("style")))
            }
        }
    }
    out.sort_by_key(|c| c.a);
    out
}
pub fn captions(video: &Path, sub: i64, external: &str) -> Res<Vec<Caption>> {
    let bytes = if external.is_empty() {
        let extract = |args: &[&str]| {
            ffmpeg()
                .arg("-i")
                .arg(video)
                .args(["-map", &format!("0:s:{sub}")])
                .args(args)
                .args(["-fs", "32000000", "pipe:1"])
                .output()
                .map_err(msg)
        };
        let mut o = extract(&["-c:s", "copy", "-f", "ass"])?;
        if !o.status.success() {
            o = extract(&["-c:s", "copy", "-f", "webvtt"])?
        }
        if !o.status.success() {
            o = extract(&["-f", "srt"])?
        }
        if !o.status.success() {
            return Err(
                "Cannot read this subtitle track. Choose a text track or external file.".into(),
            );
        }
        o.stdout
    } else {
        let path = Path::new(external);
        if path.metadata().map_err(msg)?.len() > 32000000 {
            return Err("Choose a smaller subtitle file.".into());
        }
        std::fs::read(path).map_err(msg)?
    };
    let decoded = if bytes.starts_with(&[255, 254]) || bytes.starts_with(&[254, 255]) {
        String::from_utf16(
            &bytes[2..]
                .chunks_exact(2)
                .map(|p| {
                    if bytes[0] == 255 {
                        u16::from_le_bytes([p[0], p[1]])
                    } else {
                        u16::from_be_bytes([p[0], p[1]])
                    }
                })
                .collect::<Vec<_>>(),
        )
        .map_err(msg)?
    } else {
        String::from_utf8(bytes).map_err(|_| "Save subtitles as UTF-8 or UTF-16.")?
    };
    let text = decoded.trim_start_matches('\u{feff}');
    let mut lines = if text
        .lines()
        .any(|s| s.trim().eq_ignore_ascii_case("[Events]"))
    {
        parse_ass(text)
    } else {
        parse_srt(text)
    };
    lines.sort_by_key(|c| c.a);
    lines.dedup();
    if lines.is_empty() {
        return Err("No readable dialogue. Select another file or translate the audio.".into());
    }
    Ok(lines)
}
#[test]
fn subtitle_sources() {
    let a=parse_ass("[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Signs,,0,0,0,,Title\nDialogue: 0,0:00:01.00,0:00:02.00,Default,Aki,0,0,0,,{\\b1}Hi, you!");
    let b = parse_srt("WEBVTT\n\n00:01.000 --> 00:02.000 align:start\n<v AKI>Hi, you!</v>");
    assert_eq!(a, b);
    assert_eq!(a[0].who, "AKI");
    assert_eq!(a[0].text, "Hi, you!");
    assert!(caption(1, 2, "안녕하세요!", "", "")
        .unwrap()
        .source_language());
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
        let words = if subs { text } else { clean(&text) };
        if words.is_empty() || a >= limit {
            continue;
        }
        if subs {
            cues.push((a, b, words));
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
            cues.push((a, b.min(limit).max(a + 1), words));
            continue;
        }
        let (begin, end) = (groups[0].0, groups.last().unwrap().1);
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
#[cfg(test)]
pub fn fit(x: Vec<f32>, capacity: usize) -> Res<Vec<f32>> {
    fit_measured(x, capacity).map(|a| a.0)
}
pub fn fit_measured(x: Vec<f32>, capacity: usize) -> Res<(Vec<f32>, f64)> {
    if x.is_empty() || capacity == 0 {
        return Ok((vec![], 1.));
    }
    if x.len() > capacity || (x.len() >= 9600 && x.len() * 100 < capacity * 99) {
        let source = x;
        let expanding = source.len() < capacity;
        let guard = (capacity / 80).min(480);
        let mut requested = source.len() as f64 / (capacity - guard).max(1) as f64;
        let mut best: Option<(Vec<f32>, f64, usize)> = None;
        for _ in 0..3 {
            let mut x = source.clone();
            // Supply silence for atempo's final overlap. Only trim the silent pad.
            x.resize(x.len() + 2400, 0.);
            let mut filters = vec![];
            let mut f = requested;
            if source.len() as f64 / capacity as f64 > 1.30 {
                return Err(format!(
                    "Line requires {f:.2}x tempo. Shorten its text or extend its slot"
                ));
            }
            let rate = f.clamp(0.80, 1.30);
            f = rate;
            if rate <= 1.0001 {
                if rate >= 0.999 && source.len() <= capacity {
                    break;
                }
                filters.push(format!("atempo={rate:.6}"));
            }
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
            let mut result = floats(&o.stdout);
            // Estimate the audible end after the filter. Always retry from the
            // original waveform so successive fits do not compound distortion.
            let last = result
                .iter()
                .rposition(|v| v.abs() > 0.00015)
                .map_or(0, |i| i + 1);
            if last > capacity {
                if rate >= 1.30 {
                    break;
                }
                requested = rate * ((last + 480) as f64 / capacity as f64).max(1.01);
                continue;
            }
            result.truncate(capacity);
            let (_, end) = line::active(&result);
            let error = capacity.saturating_sub(end * 48);
            if best.as_ref().is_none_or(|v| error < v.2) {
                best = Some((result, rate, error));
            }
            if error <= 48 * 35 || rate <= 0.8001 || end == 0 {
                break;
            }
            requested = rate * (end * 48 + 864) as f64 / capacity as f64;
        }
        if let Some((x, rate, _)) = best {
            return normalize(x).map(|x| (x, rate));
        }
        if expanding {
            return normalize(source).map(|x| (x, 1.));
        }
        return Err("Could not fit speech without cutting the final word".into());
    }
    normalize(x).map(|x| (x, 1.))
}
fn normalize(mut x: Vec<f32>) -> Res<Vec<f32>> {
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
    assert_eq!(
        lines(vec![(0, 3000, "Hello".into())], &[], 3000, false).len(),
        1
    );
    let slots = vec![(50, 2300, "Yes".to_owned()), (150, 850, "Hey!".to_owned())];
    assert_eq!(lines(slots.clone(), &[], 1500, true), slots);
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
    gain: Option<[f64; 3]>,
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
            audio: Pipe::spawn(a, 3840, 16)?,
            base,
            submitted: base,
            image: vec![],
            fps: info.fps,
            gain: None,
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
        levels: [f64; 3],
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
        let mut english = [0u8; 1920];
        let mut stem = [0u8; 3840];
        let gains = if let Some(t) = timeline {
            t.fill(pos as u64 * 48, &mut english, false);
            t.fill_stem(pos as u64 * 48, &mut stem);
            levels
        } else {
            [1., 1., 0.]
        };
        let gains = gains.map(|x| x * level);
        let old = self.gain.replace(gains).unwrap_or(gains);
        for (i, frame) in data.chunks_exact_mut(4).enumerate() {
            let g = std::array::from_fn(|j| old[j] + (gains[j] - old[j]) * (i + 1) as f64 / 960.);
            let dub = i16::from_le_bytes([english[i * 2], english[i * 2 + 1]]) as f64;
            for (j, ch) in frame.chunks_exact_mut(2).enumerate() {
                let k = 4 * i + 2 * j;
                let vocal = i16::from_le_bytes([stem[k], stem[k + 1]]) as f64;
                let src = i16::from_le_bytes([ch[0], ch[1]]) as f64;
                let sample = combine(src, vocal, dub, g);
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
                if let Some(data) = p.mix(None, info.duration, 0.7, [1., 0., 1.]).unwrap() {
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

pub fn combine(src: f64, vocal: f64, dub: f64, [bg, orig, dub_gain]: [f64; 3]) -> i16 {
    let x = (src - vocal) * bg + vocal * orig + dub * dub_gain;
    if dub_gain == 0. && bg == orig {
        return x.round() as i16;
    }
    let y = if x.abs() > 30000. {
        x.signum() * (30000. + 2767. * ((x.abs() - 30000.) / 2767.).tanh())
    } else {
        x
    };
    y.round() as i16
}
#[test]
fn level_controls() {
    assert_eq!(combine(900., 500., 100., [1., 0., 1.]), 500);
    assert_eq!(combine(900., 500., 100., [0., 0.5, 0.]), 250);
    assert_eq!(combine(900., 500., 100., [0., 0., 0.4]), 40);
    for x in -32768..=32767 {
        assert_eq!(combine(x as f64, -14342., 3000., [1., 1., 0.]), x as i16);
    }
}

#[test]
fn marker_survives_parsing_and_grouping() {
    let v=parse_srt("1\n00:00:01,000 --> 00:00:02,000\n<i>MIN: Say [UNCLEAR] now!</i>\n\n2\n00:00:03,000 --> 00:00:04,000\n[unclear]");
    assert_eq!(v.len(), 2);
    assert_eq!(v[0].text, "Say [unclear] now!");
    assert_eq!(v[1].text, "[unclear]");
    assert_eq!(clean("[Music] Look [unclear]!"), "Look [unclear]!");
    assert_eq!(clean("It’s fine…"), "It’s fine…");
    assert_eq!(clean("[crowd]"), "");
}
#[test]
fn no_cut_off() {
    assert!(fit(vec![0.1; 48000], 12000).is_err());
    let wave = (0..60000).map(|n| (n as f32 * 0.02).sin()).collect();
    let out = fit(wave, 48000).unwrap();
    assert!(out.len() <= 48000 && out.len() > 39000);
    assert_eq!(out.last(), Some(&0.));
}

// Never auto-select a graphics-only or forced signs track over dialogue.
fn signs(label: &str) -> bool {
    label
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .any(|v| matches!(v, "signs" | "songs" | "lyrics" | "forced" | "karaoke"))
}
pub fn preferred(info: &Info) -> (i64, String) {
    let mut external = vec![];
    let stem = info
        .path
        .file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    if let Some(parent) = info.path.parent() {
        if let Ok(list) = std::fs::read_dir(parent) {
            for entry in list.flatten() {
                let p = entry.path();
                let name = p
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                let Some(suffix) = name.strip_prefix(&stem) else {
                    continue;
                };
                if !suffix.is_empty() && !suffix.starts_with('.') || signs(suffix) {
                    continue;
                }
                let ext = p
                    .extension()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_lowercase();
                let priority = match ext.as_str() {
                    "ass" | "ssa" => 3,
                    "vtt" => 2,
                    "srt" => 1,
                    _ => continue,
                };
                let eng = suffix
                    .split(['.', '-', '_'])
                    .any(|w| matches!(w, "en" | "eng" | "english"));
                if eng || suffix.is_empty() {
                    external.push((eng, priority, p));
                }
            }
        }
    }
    external.sort();
    external.reverse();
    let file = external.iter().find(|(_, _, p)| p.is_file());
    if let Some((true, _, p)) = file {
        return (-1, p.to_string_lossy().into_owned());
    }
    if let Some((i, _)) = info
        .subtitles
        .iter()
        .filter(|(_, s)| {
            !signs(s)
                && s.to_lowercase()
                    .split(|c: char| !c.is_alphanumeric())
                    .any(|name| matches!(name, "eng" | "en" | "english"))
        })
        .max_by_key(|(_, s)| (s.contains("default"), s.contains("ass")))
    {
        return (*i as i64, String::new());
    }
    if let Some((_, _, p)) = file {
        return (-1, p.to_string_lossy().into_owned());
    }
    (-1, String::new())
}
#[test]
fn embedded_language() {
    let info=probe_output(Path::new("nonexistent/sample.mkv"),"Duration: 00:01:00.00, start: 0.0\nStream #0:0: Video: h264, 640x360, 24 fps\nStream #0:1(jpn): Audio: aac\nStream #0:2: Subtitle: hdmv_pgs_subtitle\nStream #0:3(eng): Subtitle: ass (default)\ntitle : Signs & Songs\nStream #0:4(eng): Subtitle: subrip").unwrap();
    assert_eq!(preferred(&info).0, 2);
}

#[test]
fn preserve_spoken_rows_over_music() {
    let rows=parse_srt("WEBVTT\n\n00:01.000 --> 00:02.000\n♪ music ♪\nHello.\n   \n00:03.000 --> 00:05.000\n<v MIN>Hi.</v> <v AKI>Wait!</v>");
    assert_eq!(rows.len(), 3);
    assert_eq!(
        (&rows[0].text[..], &rows[1].who[..], &rows[2].text[..]),
        ("Hello.", "MIN", "Wait!")
    );
    let ass = parse_ass(
        "[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Default,MIN,0,0,0,,♪ song ♪\\NGo now.",
    );
    assert_eq!(ass[0].text, "Go now.");
    assert_eq!(ass[0].who, "MIN");
}
