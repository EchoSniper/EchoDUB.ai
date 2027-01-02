// One bank per video/track session. Only the best reference for a label is
// enrolled. No speaker audio or embeddings are written to disk.
use super::{
    ort::{names, Graph, Input},
    *,
};
use rustfft::{num_complex::Complex32, FftPlanner};
pub struct Person {
    label: String,
    offset: usize,
    embedding: Vec<f32>,
    pub prompt: Vec<i32>,
    pub reference: Vec<f32>,
    pub pitch: f32,
    pub energy: f32,
}
pub struct Bank {
    graph: Graph,
    people: Vec<Person>,
    filters: Vec<Vec<(usize, f32)>>,
}
pub fn rms(x: &[f32]) -> f32 {
    (x.iter().map(|s| s * s).sum::<f32>() / x.len().max(1) as f32).sqrt()
}
pub fn pitch(x: &[f32]) -> f32 {
    let mut estimates = vec![];
    // 16 kHz input. Track strong periodic windows only and prefer the first
    // local correlation maximum to reduce octave errors.
    for frame in x.windows(800).step_by(400) {
        if rms(frame) < 0.006 {
            continue;
        }
        let mut max = 0.0;
        let mut period = 0;
        for lag in 36..215 {
            let (mut energy, mut dot) = (0.000001, 0.);
            for k in (0..560).step_by(3) {
                let (a, b) = (frame[k], frame[k + lag]);
                energy += a * a + b * b;
                dot += a * b;
            }
            let score = 2. * dot / energy;
            if score > max {
                max = score;
                period = lag;
            }
            if max > 0.72 && score < max - 0.06 {
                break;
            }
        }
        if max > 0.57 {
            estimates.push(16000. / period as f32)
        }
    }
    estimates.sort_by(f32::total_cmp);
    estimates.get(estimates.len() / 2).copied().unwrap_or(0.)
}
impl Bank {
    pub fn open(rt: &std::rc::Rc<ort::Runtime>, dir: &Path) -> Res<Self> {
        let graph = rt.graph(
            &dir.join("voxceleb_resnet34.onnx"),
            1,
            false,
            names(&["feats"]),
            names(&["embs"]),
        )?;
        let mel = |h: f32| (1. + h / 700.).ln();
        let step = (mel(8000.) - mel(20.)) / 81.;
        let filters = (1..=80)
            .map(|m| {
                let center = mel(20.) + m as f32 * step;
                (0..257)
                    .filter_map(|i| {
                        let w = 1. - (mel(i as f32 * 31.25) - center).abs() / step;
                        (w > 0.).then_some((i, w))
                    })
                    .collect()
            })
            .collect();
        Ok(Self {
            graph,
            people: vec![],
            filters,
        })
    }
    fn embed(&self, x: &[f32]) -> Res<Vec<f32>> {
        let mut features = vec![];
        let mut fft = FftPlanner::<f32>::new();
        let plan = fft.plan_fft_forward(512);
        let mut buf = [Complex32::default(); 512];
        let mut mean = [0.; 80];
        for frame in x.windows(400).step_by(160) {
            let dc = frame.iter().sum::<f32>() / 400.;
            let mut prev = frame[0] - dc;
            buf.fill(Complex32::default());
            for (i, &v) in frame.iter().enumerate() {
                let y = v - dc;
                buf[i].re = 32768.
                    * (y - 0.97 * prev)
                    * (0.54 - 0.46 * (std::f32::consts::TAU * i as f32 / 399.).cos());
                prev = y;
            }
            plan.process(&mut buf);
            for (i, band) in self.filters.iter().enumerate() {
                let v = band
                    .iter()
                    .map(|&(k, w)| buf[k].norm_sqr() * w)
                    .sum::<f32>()
                    .max(1e-7)
                    .ln();
                mean[i] += v;
                features.push(v);
            }
        }
        let frames = features.len() / 80;
        if frames < 10 {
            return Ok(vec![]);
        }
        for (i, x) in features.iter_mut().enumerate() {
            *x -= mean[i % 80] / frames as f32
        }
        let result = self.graph.run(&[Input::f(&features, &[1, frames, 80])])?;
        let vec = result.float(0)?;
        let length = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
        if vec.len() != 256 || !length.is_finite() || length < 1e-6 {
            return Err("Invalid speaker embedding".into());
        }
        Ok(vec.iter().map(|x| x / length).collect())
    }
    pub fn identify(
        &mut self,
        voice: &voice::Voice,
        label: &str,
        sample: &[f32],
        excluded: &[usize],
        offset: usize,
    ) -> Res<usize> {
        if !label.is_empty() {
            if let Some(i) = self.people.iter().position(|p| p.label == label) {
                return Ok(i);
            }
        }
        if voice::peak(sample) < 0.0003 || sample.len() < 4800 {
            return Err("No usable vocal reference".into());
        }
        let audio = media::pcm16k(sample);
        let embedding = self.embed(&audio)?;
        if label.is_empty() && !embedding.is_empty() {
            let best = self
                .people
                .iter()
                .enumerate()
                .filter(|(i, _)| !excluded.contains(i))
                .map(|(i, p)| {
                    let similarity: f32 =
                        p.embedding.iter().zip(&embedding).map(|(a, b)| a * b).sum();
                    (i, similarity)
                })
                .max_by(|a, b| a.1.total_cmp(&b.1));
            if let Some((i, score)) = best {
                if score >= 0.40 {
                    return Ok(i);
                }
            }
        }
        if self.people.len() >= 64 {
            return Err("More than 64 speaker profiles in one session".into());
        }
        let prompt = voice.prompt(sample)?;
        if prompt.is_empty() {
            return Err("Voice reference could not be encoded".into());
        }
        let index = self.people.len();
        self.people.push(Person {
            label: label.to_owned(),
            offset,
            prompt,
            embedding,
            reference: sample.to_vec(),
            pitch: pitch(&audio),
            energy: rms(sample),
        });
        Ok(index)
    }
    // Record only timings and labels. Re-encode from source on resume.
    pub fn map(&self) -> Vec<Value> {
        self.people
            .iter()
            .map(|p| json!([p.offset, p.reference.len() / 48, p.label]))
            .collect()
    }
    pub fn person(&self, i: usize) -> &Person {
        &self.people[i]
    }
}
#[test]
fn fundamental() {
    let x: Vec<f32> = (0..16000)
        .map(|i| (i as f32 * std::f32::consts::TAU / 80.).sin() * 0.3)
        .collect();
    assert!((pitch(&x) - 200.).abs() < 1.);
    assert_eq!(pitch(&[0.; 1200]), 0.);
}
