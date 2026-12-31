// Millisecond timestamps throughout. PCM is little-endian s16, 48 samples/ms.
use serde_json::Value;
use std::collections::VecDeque;

#[derive(Default)]
pub struct Timeline {
    blocks: VecDeque<Block>,
    bytes: usize,
}
pub struct Block {
    pub start: u64,
    pub end: u64,
    pub partial: bool,
    pcm: Vec<u8>,
    cues: Vec<Value>,
}
impl Block {
    pub fn parse(v: &Value, pcm: Vec<u8>) -> Result<Self, String> {
        let t = |name: &str| {
            v[name]
                .as_u64()
                .ok_or_else(|| "Invalid audio time".to_string())
        };
        let (start, end) = (t("start")?, t("end")?);
        if end <= start || end > u32::MAX as u64 || end - start > 20000 {
            return Err("Invalid audio range".into());
        }
        if !pcm.is_empty() && pcm.len() as u64 != (end - start) * 96 {
            return Err("Invalid audio length".into());
        }
        let cues = v["cues"].as_array().ok_or("Invalid captions")?.clone();
        if cues.len() > 512 {
            return Err("Too many captions".into());
        }
        for cue in &cues {
            if cue[0].as_u64().is_none_or(|a| a < start || a >= end)
                || cue[1].as_u64().is_none()
                || cue[2].as_str().is_none_or(|s| s.len() > 8192)
                || cue[3].as_u64().is_none()
            {
                return Err("Invalid caption".into());
            }
        }
        Ok(Self {
            start,
            end,
            pcm,
            cues,
            partial: v["partial"].as_bool().unwrap_or(false),
        })
    }
}
impl Timeline {
    pub fn add(&mut self, block: Block) {
        self.bytes += block.pcm.len();
        self.blocks.push_back(block);
        while self.bytes > 64 * 1024 * 1024 || self.blocks.len() > 512 {
            if let Some(old) = self.blocks.pop_front() {
                self.bytes -= old.pcm.len()
            } else {
                break;
            }
        }
    }
    fn at(&self, ms: u64) -> Option<&Block> {
        self.blocks
            .iter()
            .rev()
            .find(|b| b.start <= ms && ms < b.end)
    }
    pub fn until(&self, mut at: u64) -> u64 {
        while let Some(b) = self.at(at) {
            at = b.end;
        }
        at
    }
    pub fn line(&self, ms: u64) -> Option<&Value> {
        self.at(ms)?
            .cues
            .iter()
            .find(|c| c[0].as_u64().unwrap() <= ms && ms < c[1].as_u64().unwrap())
    }
    pub fn gain(&self, ms: u64, prior: f64, mix: f64) -> f64 {
        let active = |t| {
            self.line(t)
                .is_some_and(|c| t < c[3].as_u64().unwrap().saturating_add(60))
        };
        let target = if active(ms) || active(ms.saturating_add(55)) {
            mix.clamp(0., 1.)
        } else {
            1.
        };
        let next = prior + (target - prior) * if target < prior { 0.58 } else { 0.16 };
        if (target - next).abs() < 0.003 {
            target
        } else {
            next
        }
    }
    pub fn fill(&self, mut frame: u64, mut dst: &mut [u8], stereo: bool) {
        dst.fill(0);
        let stride = if stereo { 4 } else { 2 };
        while dst.len() >= stride {
            let Some(b) = self.at(frame / 48) else { break };
            let offset = (frame - b.start * 48) as usize * 2;
            let n = (dst.len() / stride).min((b.end * 48 - frame) as usize);
            if !b.pcm.is_empty() {
                let source = &b.pcm[offset..offset + 2 * n];
                if stereo {
                    for (a, b) in source.chunks_exact(2).zip(dst.chunks_exact_mut(4)) {
                        b.copy_from_slice(&[a[0], a[1], a[0], a[1]]);
                    }
                } else {
                    dst[..source.len()].copy_from_slice(source)
                }
            }
            dst = &mut dst[n * stride..];
            frame += n as u64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn windows_and_ducking() {
        let mut t = Timeline::default();
        for s in [0, 1, 4] {
            t.add(
                Block::parse(
                    &json!({"start":s,"end":s+1,"cues":[[s,s+1,"A",s+1]] }),
                    vec![s as u8; 96],
                )
                .unwrap(),
            );
        }
        assert_eq!(t.until(0), 2);
        assert_eq!(t.until(3), 3);
        let mut out = [0; 8];
        t.fill(47, &mut out, true);
        assert_eq!(out, [0, 0, 0, 0, 1, 1, 1, 1]);
        assert!(t.gain(0, 1., 0.1) < 1.);
    }
    #[test]
    fn reject_bad_blocks() {
        for end in [0, 100, 50000] {
            assert!(Block::parse(&json!({"start":0,"end":end,"cues":[]}), vec![1, 2, 3]).is_err())
        }
    }
}

#[test]
fn rolling_buffer_is_bounded_and_seekable() {
    let mut t = Timeline::default();
    for i in 0..40u64 {
        let start = i * 20000;
        let block = Block::parse(
            &serde_json::json!({"start":start,"end":start+20000,"cues":[]}),
            vec![i as u8; 20_000 * 96],
        )
        .unwrap();
        t.add(block)
    }
    assert!(t.bytes <= 64 * 1024 * 1024);
    assert_eq!(t.until(0), 0);
    assert_eq!(t.until(780000), 800000);
    let mut b = [0u8; 96];
    t.fill(780000 * 48, &mut b, false);
    assert_eq!(b, [39u8; 96]);
}
