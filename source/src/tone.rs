// English-first synthesis. The reference voice is used only for the target
// tone embedding. OpenVoice runs at 22,050 Hz with a 256-sample hop.
use super::{
    ort::{names, Graph, Input},
    *,
};
use rustfft::{num_complex::Complex32, FftPlanner};
pub struct Converter {
    encoder: Graph,
    convert: Graph,
    targets: std::collections::HashMap<usize, Vec<f32>>,
    low: Vec<i32>,
    high: Vec<i32>,
    alt_low: Vec<i32>,
    alt_high: Vec<i32>,
}
pub fn resample(x: &[f32], ratio: f64) -> Vec<f32> {
    let n = (x.len() as f64 * ratio).round() as usize;
    let cutoff = ratio.min(1.) as f32 * 0.96;
    (0..n)
        .map(|i| {
            let p = i as f64 / ratio;
            let a = p as isize;
            let mut sum = 0.;
            let mut weight = 0.;
            for j in (a - 23).max(0)..(a + 25).min(x.len() as isize) {
                let t = (j as f64 - p) as f32 * std::f32::consts::PI;
                let w = if t.abs() < 1e-5 {
                    cutoff
                } else {
                    (t * cutoff).sin() / t
                } * (0.5 + 0.5 * (t / 24.).cos());
                sum += w * x[j as usize];
                weight += w;
            }
            sum / weight.max(0.00001)
        })
        .collect()
}
fn spectrum(raw: &[f32]) -> Res<Vec<f32>> {
    if raw.len() < 2400 || voice::peak(raw) < 0.0003 {
        return Err("No usable audio for tone conversion".into());
    }
    let x = resample(raw, 22050. / 48000.);
    let amp = (0.85 / voice::peak(&x).max(0.001)).min(20.);
    let mut audio = Vec::with_capacity(x.len() + 768);
    audio.extend(x[1..=384].iter().rev().copied());
    audio.extend_from_slice(&x);
    audio.extend(x[x.len() - 385..x.len() - 1].iter().rev().copied());
    let mut spectrum = Vec::new();
    let mut plan = FftPlanner::<f32>::new();
    let fft = plan.plan_fft_forward(1024);
    let mut buf = [Complex32::default(); 1024];
    let win: [f32; 1024] = std::array::from_fn(|j| {
        amp * (0.5 - 0.5 * (std::f32::consts::TAU * j as f32 / 1024.).cos())
    });
    for frame in audio.windows(1024).step_by(256) {
        for j in 0..1024 {
            buf[j] = Complex32::new(frame[j] * win[j], 0.);
        }
        fft.process(&mut buf);
        spectrum.extend(buf[..513].iter().map(|v| (v.norm_sqr() + 1e-6).sqrt()));
    }
    Ok(spectrum)
}
impl Converter {
    pub fn open(rt: &std::rc::Rc<ort::Runtime>, models: &Path) -> Res<Self> {
        let encoder = rt.graph(
            &models.join("tone_encoder.onnx"),
            1,
            false,
            names(&["spec_t"]),
            names(&["tone"]),
        )?;
        let convert = rt.graph(
            &models.join("tone_converter.onnx"),
            3,
            false,
            names(&["spec", "lengths", "source", "target", "tau"]),
            names(&["audio"]),
        )?;
        let manifest: Value = serde_json::from_slice(
            &std::fs::read(models.join("MOSS-TTS-Nano-100M-ONNX/browser_poc_manifest.json"))
                .map_err(msg)?,
        )
        .map_err(msg)?;
        let guide = |name: &str| -> Res<Vec<i32>> {
            let item = manifest["builtin_voices"]
                .as_array()
                .and_then(|list| list.iter().find(|v| v["voice"] == name))
                .ok_or("Missing English guide")?;
            let frames: Vec<[i32; 16]> =
                serde_json::from_value(item["prompt_audio_codes"].clone()).map_err(msg)?;
            Ok(frames.into_iter().flatten().collect())
        };
        Ok(Self {
            encoder,
            convert,
            targets: Default::default(),
            low: guide("Adam")?,
            high: guide("Bella")?,
            alt_low: guide("Nathan")?,
            alt_high: guide("Ava")?,
        })
    }
    pub fn guide(&self, pitch: f32, alt: bool) -> &[i32] {
        match (pitch >= 170., alt) {
            (true, true) => &self.alt_high,
            (false, true) => &self.alt_low,
            (true, false) => &self.high,
            (false, false) => &self.low,
        }
    }
    fn encode(&self, spec: &[f32]) -> Res<Vec<f32>> {
        let out = self
            .encoder
            .run(&[Input::f(spec, &[1, spec.len() / 513, 513])])?;
        let tone = out.float(0)?;
        if tone.len() != 256 || !tone.iter().all(|v| v.is_finite()) {
            return Err("Invalid tone embedding".into());
        }
        Ok(tone.to_vec())
    }
    pub fn transfer(
        &mut self,
        x: &[f32],
        actor: usize,
        person: &speakers::Person,
        live_pitch: f32,
    ) -> Res<Vec<f32>> {
        if !self.targets.contains_key(&actor) {
            let target = self.encode(&spectrum(&person.reference)?)?;
            self.targets.insert(actor, target);
        }
        let spec = spectrum(x)?;
        let frames = spec.len() / 513;
        let source = self.encode(&spec)?;
        let mut freq = vec![0.; spec.len()];
        for (i, &v) in spec.iter().enumerate() {
            freq[i % 513 * frames + i / 513] = v;
        }
        let out = self.convert.run(&[
            Input::f(&freq, &[1, 513, frames]),
            Input::length(&[frames as i64]),
            Input::f(&source, &[1, 256, 1]),
            Input::f(&self.targets[&actor], &[1, 256, 1]),
            Input::f(&[0.18], &[1]),
        ])?;
        let audio = out.float(0)?;
        if audio.len() < 1024 || audio.iter().any(|v| !v.is_finite()) {
            return Err("Invalid converted voice".into());
        }
        // A small correction preserves intonation. Large shifts sound unnatural.
        let guide_pitch = speakers::pitch(&media::pcm16k(x));
        let target = if live_pitch > 0. && person.pitch > 0. {
            0.7 * person.pitch + 0.3 * live_pitch
        } else {
            person.pitch
        };
        let factor = if guide_pitch > 0. && target > 0. {
            (target / guide_pitch).clamp(0.91, 1.1)
        } else {
            1.
        };
        Ok(resample(audio, 48000. / 22050. / factor as f64))
    }
}
#[test]
fn silence_and_rate() {
    assert!(spectrum(&[0.; 4800]).is_err());
    let data = resample(&[0.25; 4800], 22050. / 48000.);
    assert_eq!(data.len(), 2205);
    assert!(data.iter().all(|v| (v - 0.25).abs() < 0.00001));
}
