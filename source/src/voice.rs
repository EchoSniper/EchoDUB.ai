// MOSS-TTS-Nano 100M inference for the pinned models. The prompt is made from
// the current speaker's isolated audio and held only in the worker.
use super::{
    ort::{names, Graph, Input as In, Runtime},
    *,
};
use sentencepiece_rs::SentencePieceProcessor;
use std::{fs, rc::Rc};
const VQ: usize = 16;
const BOOK: usize = 1024;
const WIDTH: usize = 1 + VQ;
pub struct Voice {
    pre: Graph,
    step: Graph,
    sample: Graph,
    encode: Graph,
    decode: Graph,
    text: SentencePieceProcessor,
    prefix: Vec<i32>,
    suffix: Vec<i32>,
    assistant: Vec<i32>,
    rng: u128,
    pub device: String,
}
// Standard PCG XSL RR 128/64 stream with the same seed (1234) as v1.
fn random(state: &mut u128) -> f32 {
    *state = state
        .wrapping_mul(47026247687942121848144207491837523525)
        .wrapping_add(107381791681050441119675421997145146149);
    let x = ((*state as u64) ^ ((*state >> 64) as u64)).rotate_right((*state >> 122) as u32);
    (((x >> 11) as f64 * (1. / 9007199254740992.)) as f32).min(0.99999994)
}
fn read(path: PathBuf) -> Res<Value> {
    serde_json::from_slice(&fs::read(path).map_err(msg)?).map_err(msg)
}
pub fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0f32, |a, b| a.max(b.abs()))
}
impl Voice {
    pub fn open(rt: &Rc<Runtime>, dir: &Path, gpu: bool) -> Res<Self> {
        let t = dir.join("MOSS-TTS-Nano-100M-ONNX");
        let c = dir.join("MOSS-Audio-Tokenizer-Nano-ONNX");
        let cfg = read(t.join("browser_poc_manifest.json"))?;
        let meta = read(t.join("tts_browser_onnx_meta.json"))?;
        let tokens = |name: &str| {
            cfg["prompt_templates"][name]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_i64().unwrap() as i32)
                .collect::<Vec<_>>()
        };
        let keys = |name: &str| {
            meta["onnx"][name]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_owned())
                .collect()
        };
        let threads = std::thread::available_parallelism()
            .map(|n| (n.get() / 2).clamp(1, 3))
            .unwrap_or(2) as i32;
        let load = |stage: &str, title: &str, path: PathBuf, inputs, outputs| {
            status(stage, &format!("{title}  ·  {}", rt.device));
            rt.graph(&path, threads, gpu, inputs, outputs)
        };
        let pre = load(
            "voice_context",
            "Voice 1/5  ·  Speech context",
            t.join("moss_tts_prefill.onnx"),
            names(&["input_ids", "attention_mask"]),
            keys("prefill_output_names"),
        )?;
        let step = load(
            "voice_decoder",
            "Voice 2/5  ·  Speech decoder",
            t.join("moss_tts_decode_step.onnx"),
            keys("decode_input_names"),
            keys("decode_output_names"),
        )?;
        let sample = load(
            "voice_sampler",
            "Voice 3/5  ·  Voice generation",
            t.join("moss_tts_local_fixed_sampled_frame.onnx"),
            keys("local_fixed_sampled_frame_input_names"),
            keys("local_fixed_sampled_frame_output_names"),
        )?;
        let encode = load(
            "voice_encoder",
            "Voice 4/5  ·  Speaker analysis",
            c.join("moss_audio_tokenizer_encode.onnx"),
            names(&["waveform", "input_lengths"]),
            names(&["audio_codes", "audio_code_lengths"]),
        )?;
        let decode = load(
            "voice_output",
            "Voice 5/5  ·  Audio output",
            c.join("moss_audio_tokenizer_decode_full.onnx"),
            names(&["audio_codes", "audio_code_lengths"]),
            names(&["audio", "audio_lengths"]),
        )?;
        status("voice_text", "Loading the English tokenizer");
        let text = SentencePieceProcessor::open(t.join("tokenizer.model")).map_err(msg)?;
        let device = match [&pre, &step, &sample, &encode, &decode]
            .iter()
            .filter(|g| g.accelerated())
            .count()
        {
            0 => "CPU".into(),
            5 => rt.device.clone(),
            _ => format!("{} + CPU", rt.device),
        };
        Ok(Self {
            pre,
            step,
            sample,
            encode,
            decode,
            text,
            prefix: tokens("user_prompt_prefix_token_ids"),
            suffix: tokens("user_prompt_after_reference_token_ids"),
            assistant: tokens("assistant_prompt_prefix_token_ids"),
            rng: 29299324949094424543410418505067287561,
            device,
        })
    }
    pub fn prompt(&self, x: &[f32]) -> Res<Vec<i32>> {
        if x.len() < 4800 || peak(x) < 0.001 {
            return Ok(vec![]);
        }
        let mean = x.iter().sum::<f32>() / x.len() as f32;
        let mut mono = x.iter().map(|v| v - mean).collect::<Vec<_>>();
        let gain = (0.85 / peak(&mono).max(0.001)).min(12.);
        mono.iter_mut().for_each(|x| *x *= gain);
        if mono.len() < 48000 {
            mono.resize(48000, 0.);
        }
        let n = mono.len();
        mono.extend_from_within(..);
        let out = self
            .encode
            .run(&[In::f(&mono, &[1, 2, n]), In::i(&[n as i32], &[1])])?;
        let len = out.integer(1, 0)?;
        if !(0..=256).contains(&len) {
            return Err("Bad prompt length.".into());
        }
        (0..len as usize * VQ).map(|i| out.integer(0, i)).collect()
    }
    pub fn say(&mut self, words: &str, prompt: &[i32], seconds: f32) -> Res<Vec<f32>> {
        if prompt.is_empty() {
            return Ok(vec![]);
        }
        let mut text = words.split_whitespace().collect::<Vec<_>>().join(" ");
        if !text.ends_with(['.', '!', '?', '…', '。', '！', '？']) {
            text.push('.')
        }
        let ids = self.text.encode_to_ids(&text).map_err(msg)?;
        if ids.len() > 256 {
            return Err("Line exceeds 256 text tokens. Split this subtitle.".into());
        }
        let mut rows = Vec::with_capacity(WIDTH * 256);
        fn write_text(rows: &mut Vec<i32>, tokens: impl IntoIterator<Item = i32>) {
            for token in tokens {
                rows.push(token);
                rows.extend([1024; VQ]);
            }
        }
        write_text(&mut rows, self.prefix.iter().copied().chain([6]));
        for frame in prompt.chunks_exact(VQ) {
            rows.push(8);
            rows.extend_from_slice(frame)
        }
        write_text(
            &mut rows,
            [7].into_iter()
                .chain(self.suffix.iter().copied())
                .chain(ids.into_iter().map(|v| v as i32))
                .chain(self.assistant.iter().copied())
                .chain([6]),
        );
        let n = rows.len() / WIDTH;
        let mut cache = self
            .pre
            .run(&[In::i(&rows, &[1, n, WIDTH]), In::i(&vec![1; n], &[1, n])])?;
        let limit = ((12.5
            * (seconds * 1.8 + 1.).max(1.4 + words.split_whitespace().count() as f32 * 0.6))
        .ceil() as usize)
            .clamp(70, 250);
        let mut codes = Vec::with_capacity(limit * VQ);
        let mut seen = vec![0; VQ * BOOK];
        let mut next = [9; WIDTH];
        for i in 0..limit {
            let draws: [f32; WIDTH] = std::array::from_fn(|_| random(&mut self.rng));
            let picked = self.sample.run(&[
                cache.last_hidden()?,
                In::i(&seen, &[1, VQ, BOOK]),
                In::f(&draws[..1], &[1]),
                In::f(&draws[1..], &[1, VQ]),
            ])?;
            if picked.integer(0, 0)? == 0 {
                break;
            }
            for ch in 0..VQ {
                let code = picked.integer(1, ch)?;
                if (code as usize) < BOOK {
                    seen[ch * BOOK + code as usize] = 1
                }
                next[ch + 1] = code;
                codes.push(code)
            }
            if i + 1 < limit {
                let len = [(n + i) as i32];
                let mut inputs = Vec::with_capacity(26);
                inputs.extend([In::i(&next, &[1, 1, WIDTH]), In::i(&len, &[1])]);
                // Reuse the previous key/value storage instead of copying every layer.
                inputs.extend(cache.history());
                cache = self.step.run(&inputs)?;
            }
        }
        if codes.len() == limit * VQ {
            return Err("Speech decoder did not finish the utterance".into());
        }
        if codes.is_empty() {
            return Ok(vec![]);
        }
        drop(cache);
        let n = codes.len() / VQ;
        let result = self
            .decode
            .run(&[In::i(&codes, &[1, n, VQ]), In::i(&[n as i32], &[1])])?;
        let data = result.float(0)?;
        let stride = data.len() / 2;
        let length = (result.integer(1, 0)? as usize).min(stride);
        let x: Vec<_> = (0..length)
            .map(|i| {
                let x = (data[i] + data[stride + i]) * 0.5;
                if x.is_finite() {
                    x
                } else {
                    0.
                }
            })
            .collect();
        let threshold = (peak(&x) * 0.02).max(0.0005);
        let Some(first) = x.iter().position(|v| v.abs() > threshold) else {
            return Ok(vec![]);
        };
        let end = x.iter().rposition(|v| v.abs() > threshold).unwrap();
        Ok(x[first.saturating_sub(1680)..(end + 2880).min(x.len())].to_vec())
    }
}
pub fn detect(graph: &Graph, x: &[f32]) -> Res<Vec<(usize, usize)>> {
    detect_at(graph, x, 0.4, 128, 240)
}
fn detect_at(
    graph: &Graph,
    x: &[f32],
    threshold: f32,
    minimum: usize,
    join: usize,
) -> Res<Vec<(usize, usize)>> {
    let mut buf = [0f32; 576];
    let mut state = [0f32; 256];
    let mut regions: Vec<(usize, usize)> = vec![];
    for (i, part) in x.chunks(512).enumerate() {
        buf.copy_within(512..576, 0);
        buf[64..].fill(0.);
        buf[64..64 + part.len()].copy_from_slice(part);
        let o = graph.run(&[
            In::f(&buf, &[1, 576]),
            In::f(&state, &[2, 1, 128]),
            In::scalar(&[16000]),
        ])?;
        state.copy_from_slice(o.float(1)?);
        if o.float(0)?[0] < threshold {
            continue;
        }
        let a = i * 32;
        if let Some((_, b)) = regions.last_mut() {
            if a <= *b + join {
                *b = a + 32;
                continue;
            }
        }
        regions.push((a, a + 32))
    }
    Ok(regions
        .into_iter()
        .filter(|(a, b)| b - a >= minimum)
        .map(|(a, b)| (a.saturating_sub(90), (b + 110).min(x.len() / 16)))
        .collect())
}
#[test]
fn sampling_matches_seed() {
    let mut s = 29299324949094424543410418505067287561;
    assert!((random(&mut s) - 0.97669977).abs() < 1e-6);
    assert!((random(&mut s) - 0.38019574).abs() < 1e-6)
}

// Reject digital loops before time fitting. Three almost identical, active
// waveform periods are unlikely in speech. Do not suppress repeated words.
pub fn looping(x: &[f32]) -> bool {
    let energy: Vec<_> = x
        .chunks_exact(480)
        .map(|part| speakers::rms(part))
        .collect();
    for lag in 10..=48 {
        for start in (0..energy.len().saturating_sub(3 * lag) + 1).step_by(2) {
            if start + 3 * lag > energy.len() {
                break;
            }
            let check = &energy[start..start + lag];
            if peak(check) < 0.012 || !check.iter().any(|v| *v < peak(check) * 0.6) {
                continue;
            }
            if (0..2 * lag).any(|i| (energy[start + i] - energy[start + i + lag]).abs() > 0.0001) {
                continue;
            }
            let off = start * 480;
            if (0..2 * lag * 480)
                .step_by(8)
                .all(|j| (x[off + j] - x[off + lag * 480 + j]).abs() < 0.0001)
            {
                return true;
            }
        }
    }
    false
}
#[test]
fn catches_repeated_frames() {
    let mut syllable = vec![0.; 9600];
    for (j, s) in syllable[480..4800].iter_mut().enumerate() {
        *s = (j as f32 * 0.076).sin() * 0.5;
    }
    assert!(looping(&syllable.repeat(3)));
    assert!(!looping(&syllable.repeat(2)));
    assert!(!looping(&[0.; 48000]));
}

// Union the two VAD passes, including partial overlaps. When a short syllable
// straddles a low-energy consonant, neither pass alone may cover the word.
pub fn reconcile(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    ranges.sort_unstable();
    let mut out: Vec<(usize, usize)> = vec![];
    for (a, b) in ranges {
        if let Some((l, r)) = out.last_mut() {
            let gap = a.saturating_sub(*r);
            if a <= *r || (gap <= 210 && (*r - *l < 500 || b - a < 500)) {
                *r = (*r).max(b);
                continue;
            }
        }
        out.push((a, b))
    }
    out
}
#[test]
fn quiet_syllables_stay_together() {
    let spans = vec![
        (65464, 65824),
        (66008, 66560),
        (65520, 66060),
        (66780, 67980),
    ];
    assert_eq!(reconcile(spans), vec![(65464, 66560), (66780, 67980)]);
    assert_eq!(
        reconcile(vec![(65464, 65824), (66008, 66560)]),
        vec![(65464, 66560)]
    );
    assert_eq!(reconcile(vec![(0, 880), (990, 2300)]).len(), 2);
}

// The moving gain is only for detection. It never feeds the saved soundtrack.
fn sensitivity(x: &[f32]) -> Vec<f32> {
    let mut sums = Vec::with_capacity(x.len() + 1);
    let mut sum = 0f64;
    sums.push(sum);
    for &v in x {
        sum += f64::from(v) * f64::from(v);
        sums.push(sum);
    }
    x.iter()
        .enumerate()
        .map(|(i, &v)| {
            let (a, b) = (i.saturating_sub(4000), (i + 4000).min(x.len()));
            let rms = ((sums[b] - sums[a]) / (b - a) as f64).sqrt() as f32;
            (v * (0.07 / (rms + 0.0001)).clamp(1., 9.)).clamp(-0.95, 0.95)
        })
        .collect()
}
pub fn coverage(graph: &Graph, x: &[f32]) -> Res<Vec<(usize, usize)>> {
    if peak(x) < 0.0001 {
        return Ok(vec![]);
    }
    let mut result = detect_at(graph, x, 0.50, 128, 128)?;
    let rescanned = detect_at(graph, &sensitivity(x), 0.50, 160, 128)?;
    for (a, b) in rescanned {
        if !result.iter().any(|&(l, r)| l < b && r > a) {
            result.push((a, b));
        }
    }
    Ok(reconcile(result))
}
#[test]
fn quiet_after_loud() {
    let mut x = vec![0.4; 16000];
    x.extend(vec![0.003; 16000]);
    let y = sensitivity(&x);
    assert_eq!(x[28000], 0.003);
    assert!(y[28000] > 0.025);
    assert!((x[2000] - y[2000]).abs() < 0.0001);
}

// Whole spans can hide a greeting if Silero bridges the pause before a louder line.
// Only split unscripted speech, inside a quiet valley with activity on both sides.
pub fn phrases(audio: &[f32], spans: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut result = vec![];
    for &(a, b) in spans {
        // In short phrases a 140 ms dip can be a mid-word consonant.
        // Preserve sentence context for the recognizer.
        if b <= a + 2500 || b > audio.len() / 16 {
            result.push((a, b));
            continue;
        }
        let energy = audio[a * 16..b * 16]
            .chunks_exact(160)
            .map(|s| (s.iter().map(|v| v * v).sum::<f32>() / 160.).sqrt())
            .collect::<Vec<_>>();
        let threshold = (peak(&energy) * 0.035).clamp(0.00045, 0.010);
        let mut start = a;
        let mut i = 0;
        while i < energy.len() {
            if energy[i] >= threshold {
                i += 1;
                continue;
            }
            let first = i;
            while i < energy.len() && energy[i] < threshold {
                i += 1;
            }
            if i - first < 14 || a + first * 10 < start + 500 || b < a + i * 10 + 500 {
                continue;
            }
            if peak(&energy[first.saturating_sub(35)..first]) < threshold * 3.
                || peak(&energy[i..(i + 35).min(energy.len())]) < threshold * 3.
            {
                continue;
            }
            let split = a + (i + first) * 5;
            result.push((start, split));
            start = split;
        }
        result.push((start, b));
    }
    result
}

#[test]
fn split_pauses_without_cutting_out_samples() {
    let mut x = vec![0.25; 3 * 16000];
    x[800 * 16..960 * 16].fill(0.003);
    x[1660 * 16..1760 * 16].fill(0.);
    x[2300 * 16..2460 * 16].fill(0.);
    assert_eq!(
        phrases(&x, &[(0, 3000)]),
        vec![(0, 880), (880, 2380), (2380, 3000)]
    );
    assert_eq!(phrases(&[0.; 48000], &[(0, 3000)]), vec![(0, 3000)]);
}

#[test]
fn preserve_short_sentence_context() {
    let mut x = vec![0.2; 2 * 16000];
    x[1200 * 16..1360 * 16].fill(0.);
    assert_eq!(phrases(&x, &[(0, 2000)]), vec![(0, 2000)]);
}
