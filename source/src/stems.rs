// Keep one decoder across tiles. Per-tile input seeks cause sub-millisecond
// PTS errors that leave a comb-filtered original voice in the background.
use super::{
    ort::{Graph, Input},
    *,
};
use rustfft::{num_complex::Complex32, FftPlanner};
use std::collections::VecDeque;
const N: usize = 4096;
const H: usize = 1024;
const B: usize = 1024;
const T: usize = 512;
const PLANE: usize = 2 * T * B;
const STEP: usize = 10000;
const BLEND: usize = 200;
const PAD: usize = 39690; // 900 ms at 44.1 kHz
const SAMPLES: usize = (T - 1) * H + N;
use std::{
    io::Read,
    process::{Child, Stdio},
};
struct Stream {
    child: Child,
    tail: Vec<f32>,
}
impl Drop for Stream {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Stream {
    fn new(path: &Path, track: usize, start: usize) -> Res<Self> {
        let child = media::input(path, start)
            .args([
                "-map",
                &format!("0:a:{track}"),
                "-vn",
                "-sn",
                "-ac",
                "2",
                "-ar",
                "44100",
                "-af",
                "aresample=48000:async=1:first_pts=0,aresample=44100",
                "-f",
                "f32le",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(msg)?;
        Ok(Self {
            child,
            tail: vec![0.; PAD * 2],
        })
    }
    fn next(&mut self) -> Res<Vec<f32>> {
        let mut data = std::mem::take(&mut self.tail);
        let count = (SAMPLES * 2 - data.len()) * 4;
        let mut incoming = Vec::with_capacity(count);
        self.child
            .stdout
            .as_mut()
            .unwrap()
            .take(count as u64)
            .read_to_end(&mut incoming)
            .map_err(msg)?;
        if incoming.len() < count && !self.child.wait().map_err(msg)?.success() {
            return Err("Audio decoding stopped in the separator".into());
        }
        data.extend(media::floats(&incoming));
        data.resize(SAMPLES * 2, 0.);
        self.tail = data[441000 * 2..].to_vec();
        Ok(data)
    }
}
pub struct Stems {
    graph: Graph,
    origin: usize,
    clock: usize,
    stream: Option<Stream>,
    cache: VecDeque<(usize, Vec<f32>)>,
}
impl Stems {
    pub fn open(rt: &std::rc::Rc<ort::Runtime>, models: &Path, force_cpu: bool) -> Res<Self> {
        let model = models.join("spleeter_fast.fp16.onnx");
        let inputs = ort::names(&["x"]);
        let outputs = ort::names(&["estimates"]);
        let graph = if force_cpu {
            ort::cpu_notice(
                "spleeter_fast.fp16.onnx",
                "CPU separation was explicitly selected.",
            );
            rt.cpu_graph(&model, 3, inputs, outputs)?
        } else {
            rt.graph(&model, 3, false, inputs, outputs)?
        };
        Ok(Self {
            graph,
            origin: 0,
            clock: 0,
            stream: None,
            cache: VecDeque::new(),
        })
    }
    fn tile(&mut self, path: &Path, track: usize, start: usize) -> Res<&[f32]> {
        if let Some(i) = self.cache.iter().position(|c| c.0 == start) {
            return Ok(&self.cache[i].1);
        }
        if self.stream.is_none() || self.clock != start {
            self.stream = Some(Stream::new(path, track, self.origin + start)?);
        }
        let mut data = self.stream.as_mut().unwrap().next()?;
        self.clock = start + STEP;
        let window: Vec<_> = (0..N)
            .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / N as f32).cos())
            .collect();
        let mut planner = FftPlanner::<f32>::new();
        let fwd = planner.plan_fft_forward(N);
        let inv = planner.plan_fft_inverse(N);
        let mut spectrum = vec![Complex32::default(); PLANE];
        let mut temp = vec![Complex32::default(); N];
        let mut scratch = vec![
            Complex32::default();
            fwd.get_inplace_scratch_len()
                .max(inv.get_inplace_scratch_len())
        ];
        for (i, band) in spectrum.chunks_exact_mut(B).enumerate() {
            let offset = i % T * H;
            for j in 0..N {
                temp[j] = Complex32::new(window[j] * data[2 * (offset + j) + i / T], 0.);
            }
            fwd.process_with_scratch(&mut temp, &mut scratch);
            band.copy_from_slice(&temp[..B]);
        }
        // Lift very quiet tiles only for mask estimation. Always apply the
        // mask to the original complex spectrum so the mixer keeps source gain.
        let peak = voice::peak(&data);
        let gain = if peak < 0.10 {
            (0.5 / peak.max(0.001)).min(16.)
        } else {
            1.
        };
        let mag: Vec<_> = spectrum.iter().map(|z| z.norm() * gain).collect();
        let o = self.graph.run(&[Input::f(&mag, &[2, 1, T, B])])?;
        let stems = o.float(0)?;
        if stems.len() != 4 * PLANE || !stems.iter().all(|s| s.is_finite()) {
            return Err("Invalid separator output".into());
        }
        data.fill(0.);
        for (i, band) in spectrum.chunks_exact(B).enumerate() {
            let offset = i % T * H;
            temp.fill(Complex32::default());
            for k in 0..B {
                let j = i * B + k;
                let weight = stems[j].powi(2)
                    / (1e-10 + (0..4).map(|s| stems[j + s * PLANE].powi(2)).sum::<f32>());
                temp[k] = band[k] * weight;
                if k > 0 {
                    temp[N - k] = temp[k].conj();
                }
            }
            inv.process_with_scratch(&mut temp, &mut scratch);
            for j in 0..N {
                data[2 * (offset + j) + i / T] += temp[j].re * window[j] / (N as f32 * 1.5);
            }
        }
        // The vocal estimate is band limited below 11.025 kHz. Resample at
        // exact rational positions to keep both channels aligned with playback.
        let mut tile = Vec::with_capacity((STEP + BLEND) * 96);
        for j in 0..(STEP + BLEND) * 48 {
            let i = PAD + j * 147 / 160;
            let t = (j * 147 % 160) as f32 / 160.;
            for c in 0..2 {
                let [a, b, d, e] = [i - 1, i, i + 1, i + 2].map(|k| data[2 * k + c]);
                tile.push(
                    b + 0.5
                        * t
                        * (d - a + t * (2. * a - 5. * b + 4. * d - e + t * (3. * (b - d) + e - a))),
                );
            }
        }
        if self.cache.len() >= 4 {
            self.cache.pop_front();
        }
        self.cache.push_back((start, tile));
        Ok(&self.cache.back().unwrap().1)
    }
    pub fn get(
        &mut self,
        path: &Path,
        track: usize,
        start: usize,
        duration: usize,
    ) -> Res<Vec<f32>> {
        if self.stream.is_none()
            || start < self.origin
            || start - self.origin >= self.clock
            || start - self.origin
                < self
                    .cache
                    .front()
                    .map_or(0, |x| x.0 + usize::from(x.0 > 0) * BLEND)
        {
            self.stream = None;
            self.cache.clear();
            self.origin = start;
            self.clock = 0;
        }
        let start = start - self.origin;
        let mut result = Vec::with_capacity(duration * 96);
        let mut pos = start;
        while pos < start + duration {
            let base = pos / STEP * STEP;
            let stop = (base + STEP).min(start + duration);
            let first = result.len();
            let x = self.tile(path, track, base)?;
            result.extend_from_slice(&x[(pos - base) * 96..(stop - base) * 96]);
            if base != 0 && pos < base + BLEND {
                let prev = self.tile(path, track, base - STEP)?;
                for (i, sample) in result[first..]
                    .iter_mut()
                    .take((base + BLEND - pos) * 96)
                    .enumerate()
                {
                    let k = (pos - base) * 96 + i;
                    let ratio = (k / 2) as f32 / (BLEND * 48) as f32;
                    *sample = prev[STEP * 96 + k] * (1. - ratio) + *sample * ratio;
                }
            }
            pos = stop;
        }
        Ok(result)
    }
}
