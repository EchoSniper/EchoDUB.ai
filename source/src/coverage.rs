// Start from the soundtrack, independently of subtitle windows and render block edges.
use super::*;
use media::Caption;
type Span = (usize, usize);

pub fn scan(
    path: &Path,
    track: usize,
    duration: usize,
    detector: &ort::Graph,
    recordings: &mut Vec<Recording>,
) -> Res<Vec<Span>> {
    use std::io::Read;
    use std::process::Stdio;
    let mut child = media::input(path, 0)
        .args([
            "-map",
            &format!("0:a:{track}"),
            "-ac",
            "1",
            "-ar",
            "16000",
            "-af",
            "aresample=async=1:first_pts=0",
            "-f",
            "f32le",
            "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(msg)?;
    let mut stdout = child
        .stdout
        .take()
        .ok_or("Source scan could not read the soundtrack")?;
    let result = (|| -> Res<Vec<Span>> {
        let mut spans = vec![];
        let mut tail = vec![];
        // Full track, bounded storage. Seven seconds of context covers a six-second repeat across a window edge.
        for at in (0..duration).step_by(30000) {
            status(
                "read",
                &format!(
                    "Scanning source dialogue • {:.1}% • {} s",
                    100. * at as f64 / duration as f64,
                    at / 1000
                ),
            );
            let mut bytes = vec![];
            (&mut stdout)
                .take(((duration - at).min(30000) * 64) as u64)
                .read_to_end(&mut bytes)
                .map_err(msg)?;
            if bytes.is_empty() {
                break;
            }
            let offset = at - tail.len() / 16;
            tail.extend(media::floats(&bytes));
            for (a, b) in voice::coverage(detector, &tail)? {
                if b + offset > at {
                    spans.push((a + offset, (b + offset).min(duration)));
                    if recordings.len() < 4096
                        && b * 16 <= tail.len()
                        && a + offset >= at.saturating_sub(6900)
                        && (at + 30000 >= duration || (b + 80) * 16 < tail.len())
                    {
                        if let Some(r) =
                            Recording::new(a + offset, b + offset, &tail[a * 16..b * 16])
                        {
                            recordings.push(r);
                        }
                    }
                }
            }
            tail.drain(..tail.len().saturating_sub(112000));
        }
        // Drain any sub-frame remainder so the decoder can report its real exit status.
        io::copy(&mut stdout, &mut io::sink()).map_err(msg)?;
        Ok(voice::reconcile(spans))
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let exit = child.wait().map_err(msg)?;
    let spans = result?;
    if !exit.success() {
        return Err("Error decoding original track during dialogue scan".into());
    }
    status(
        "read",
        &format!("Source scan complete • {} speech regions", spans.len()),
    );
    Ok(spans)
}

// Preserve every word, including abbreviations and bracketed uncertainty markers.
// Only divide a cue with independent evidence for each proposed sentence.
fn sentences(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    let mut begin = 0;
    for (i, c) in text.char_indices() {
        if !matches!(c, '!' | '?' | '.') {
            continue;
        }
        let part = text[begin..=i].trim();
        let rest = &text[i + 1..];
        if !rest.starts_with(char::is_whitespace) {
            continue;
        }
        let word = part.split_whitespace().last().unwrap_or("");
        if c == '.'
            && (word.len() <= 2
                || word.contains("..")
                || matches!(
                    word,
                    "Dr." | "Mrs." | "Mr." | "Ms." | "Prof." | "St." | "Jr." | "Sr."
                ))
        {
            continue;
        }
        if !line::tokens(part).is_empty() {
            words.push(part);
            begin = i + 1;
        }
    }
    if !text[begin..].trim().is_empty() {
        words.push(text[begin..].trim())
    }
    words
}

pub fn arrange(input: &[Caption], spans: &[Span]) -> Vec<Caption> {
    let mut out = Vec::with_capacity(input.len());
    for (i, c) in input.iter().enumerate() {
        let (a, b) = (c.a, c.b);
        if b <= a + 1400
            || c.source_language()
            || c.text == "[unclear]"
            || (i > 0 && input[i - 1].b > a)
            || input.get(i + 1).is_some_and(|d| d.a < b)
        {
            out.push(c.clone());
            continue;
        }
        let from = spans.partition_point(|v| v.1 <= a);
        let bursts = spans[from..]
            .iter()
            .take_while(|v| v.0 < b)
            .map(|&(x, y)| (x.max(a), y.min(b)))
            .filter(|&(x, y)| y > x + 270)
            .collect::<Vec<_>>();
        if bursts.len() > 1 && bursts[0].0 <= a + 550 {
            let parts = sentences(&c.text);
            if parts.len() == bursts.len()
                && parts.len() <= 8
                && parts.iter().all(|s| !line::tokens(s).is_empty())
            {
                for (&(x, y), text) in bursts.iter().zip(parts) {
                    out.push(Caption {
                        a: x,
                        b: y,
                        who: c.who.clone(),
                        text: text.to_string(),
                    });
                }
                continue;
            }
            // A short interjection held on screen can mask a second speaker.
            // Release the later burst for recognition instead of reusing this caption.
            if parts.len() == 1
                && line::tokens(&c.text).len() <= 3
                && bursts[0].1 - a >= 500
                && bursts[1].0 >= bursts[0].1 + 800
                && bursts[1].1 >= bursts[1].0 + 450
            {
                let mut first = c.clone();
                first.b = bursts[0].1;
                out.push(first);
                continue;
            }
        }
        out.push(c.clone());
    }
    out.sort_by_key(|c| c.a);
    out
}

pub fn local(spans: &[Span], start: usize, limit: usize) -> Vec<Span> {
    let from = spans.partition_point(|v| v.1 <= start);
    spans[from..]
        .iter()
        .take_while(|v| v.0 < start + limit)
        .map(|&(a, b)| (a.saturating_sub(start), (b - start).min(limit)))
        .collect()
}

#[test]
fn long_cue_does_not_hide_a_turn() {
    let cap = |text: &str| Caption {
        a: 1000,
        b: 6600,
        who: "Alex".into(),
        text: text.into(),
    };
    let spans = [(925, 2060), (4960, 6490)];
    let x = arrange(&[cap("Hello!")], &spans);
    assert_eq!(x[0].b, 2060);
    assert_eq!(
        sync::missing(&spans, &[(x[0].a, x[0].b)]),
        vec![(4960, 6490)]
    );
    let x = arrange(&[cap("Hello! How are you?")], &spans);
    assert_eq!(x.len(), 2);
    assert_eq!(x[1].text, "How are you?");
    assert_eq!(x[1].who, "Alex");
    assert_eq!(
        arrange(&[cap("Wait! Come back!")], &[(1040, 6540)]).len(),
        1
    );
    assert_eq!(
        sentences("Dr. Kato! Wait here."),
        vec!["Dr. Kato!", "Wait here."]
    );
    assert_eq!(local(&spans, 1300, 4400), vec![(0, 760), (3660, 4400)]);
}
// Only consider another caption when the SAME recording is reused, e.g. in
// a flashback. Speaker identity, similar pitch or a language guess do not count.
pub struct Recording {
    a: usize,
    b: usize,
    anchor: usize,
    samples: Vec<f32>,
    energy: f64,
}
fn power(x: &[f32]) -> f64 {
    x.iter().map(|&v| f64::from(v).powi(2)).sum()
}
fn similarity(x: &[f32], y: &[f32]) -> f64 {
    let dot = x
        .iter()
        .zip(y)
        .map(|(&a, &b)| a as f64 * b as f64)
        .sum::<f64>();
    dot / (power(x) * power(y)).sqrt().max(1e-14)
}
impl Recording {
    fn new(a: usize, b: usize, wave: &[f32]) -> Option<Self> {
        if !(650..=6000).contains(&(b - a)) || wave.len() < 1600 {
            return None;
        }
        let anchor = wave
            .windows(2)
            .enumerate()
            .max_by(|(_, u), (_, v)| (u[0] - u[1]).abs().total_cmp(&(v[0] - v[1]).abs()))?
            .0;
        // Derivative reduces the contribution of a low frequency music bed.
        let samples = wave[anchor % 8..]
            .windows(2)
            .step_by(8)
            .map(|v| v[0] - v[1])
            .collect::<Vec<_>>();
        let energy = power(&samples);
        if energy < 0.0001 {
            return None;
        }
        Some(Self {
            a,
            b,
            anchor: anchor / 8,
            samples,
            energy,
        })
    }
    fn same(&self, other: &Self) -> bool {
        if self.anchor.abs_diff(other.anchor) > 440
            || self.samples.len().abs_diff(other.samples.len()) > 620
        {
            return false;
        }
        let left = self.anchor.min(other.anchor);
        let right = (self.samples.len() - self.anchor).min(other.samples.len() - other.anchor);
        let n = left + right;
        if n * 10 < self.samples.len().max(other.samples.len()) * 8 {
            return false;
        }
        let x = &self.samples[self.anchor - left..self.anchor + right];
        let y = &other.samples[other.anchor - left..other.anchor + right];
        if similarity(x, y) < 0.970
            || power(x) < 0.992 * self.energy
            || power(y) < 0.992 * other.energy
        {
            return false;
        }
        (0..3).all(|k| {
            similarity(
                &x[n * k / 3..n * (k + 1) / 3],
                &y[n * k / 3..n * (k + 1) / 3],
            ) >= 0.70
        })
    }
}

pub type Repeat = (usize, usize, usize, String);
pub fn repeats(caps: &[Caption], source: &[Recording]) -> Vec<Repeat> {
    if caps.is_empty() {
        return vec![];
    }
    let mut known = vec![];
    let mut missing = vec![];
    for sound in source {
        let end = caps.partition_point(|c| c.a < sound.b);
        let mut hits = caps[..end]
            .iter()
            .rev()
            .filter(|c| c.b.min(sound.b) > c.a.max(sound.a) + 120);
        if let Some(c) = hits.next() {
            if hits.next().is_none()
                && !c.source_language()
                && !c.text.contains("[unclear]")
                && c.a.abs_diff(sound.a) <= 350
                && c.b.abs_diff(sound.b) <= 500
            {
                known.push((sound, c));
            }
        } else {
            missing.push(sound);
        }
    }
    let mut out = vec![];
    for here in missing {
        let mut options = known
            .iter()
            .filter(|(reference, _)| here.same(reference))
            .map(|(_, c)| *c);
        if let Some(c) = options.next() {
            if options.all(|r| line::tokens(&r.text) == line::tokens(&c.text)) {
                out.push((here.a, here.b, c.a, c.text.clone()));
            }
        }
    }
    out
}

#[test]
fn exact_repeat_and_conflicting_subtitles() {
    let audio = (0..16000)
        .map(|i| (i as f32 * 0.0773).sin() * (1.0 - (i as f32 / 16000.)))
        .collect::<Vec<_>>();
    let softer = audio.iter().map(|s| s * 0.1).collect::<Vec<_>>();
    let a = Recording::new(0, 1000, &audio).unwrap();
    let b = Recording::new(5000, 6000, &softer).unwrap();
    let c = Recording::new(8000, 9000, &audio).unwrap();
    let voice = vec![a, b, c];
    let mut caps = vec![Caption {
        a: 0,
        b: 1000,
        text: "Stay here.".into(),
        who: String::new(),
    }];
    assert_eq!(repeats(&caps, &voice).len(), 2);
    caps.push(Caption {
        a: 5000,
        b: 6000,
        text: "Go!".into(),
        who: String::new(),
    });
    assert!(repeats(&caps, &voice).is_empty());
    let mut changed = audio.clone();
    for v in &mut changed[9500..] {
        *v = -*v;
    }
    assert!(!voice[0].same(&Recording::new(4000, 5000, &changed).unwrap()));
}
