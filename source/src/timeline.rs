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
    pub stem: Vec<u8>,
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
            stem: vec![],
            cues,
            partial: v["partial"].as_bool().unwrap_or(false),
        })
    }
}
impl Timeline {
    pub fn add(&mut self, block: Block) {
        self.bytes += block.pcm.len() + block.stem.len();
        self.blocks.push_back(block);
        while self.bytes > 128 * 1024 * 1024 || self.blocks.len() > 512 {
            if let Some(old) = self.blocks.pop_front() {
                self.bytes -= old.pcm.len() + old.stem.len()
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
        self.blocks
            .iter()
            .rev()
            .filter(|b| b.start <= ms)
            .flat_map(|b| b.cues.iter())
            .find(|c| c[0].as_u64().unwrap() <= ms && ms < c[1].as_u64().unwrap())
    }
    pub fn captions(&self, ms: u64) -> Option<String> {
        let joined = self
            .cues()
            .filter(|c| {
                if c[4].as_u64().unwrap_or(0) > 0 {
                    if let (Some(on), Some(off)) = (c[20].as_u64(), c[21].as_u64()) {
                        if off > on {
                            return on <= ms && ms < off;
                        }
                    }
                }
                c[0].as_u64().unwrap() <= ms && ms < c[1].as_u64().unwrap()
            })
            .filter_map(|c| c[2].as_str())
            .take(3)
            .collect::<Vec<_>>()
            .join("\n");
        (!joined.is_empty()).then_some(joined)
    }
    pub fn cues(&self) -> impl Iterator<Item = &Value> {
        self.blocks.iter().flat_map(|b| b.cues.iter())
    }
    pub fn fill_stem(&self, mut frame: u64, mut dst: &mut [u8]) {
        dst.fill(0);
        while dst.len() >= 4 {
            let Some(b) = self.at(frame / 48) else { break };
            let offset = (frame - b.start * 48) as usize * 4;
            let size = (dst.len() / 4).min((b.end * 48 - frame) as usize) * 4;
            if !b.stem.is_empty() {
                dst[..size].copy_from_slice(&b.stem[offset..offset + size]);
            }
            dst = &mut dst[size..];
            frame += size as u64 / 4;
        }
    }
    pub fn primed(&self, pos: u64, duration: u64) -> bool {
        self.until(pos) >= (pos + 30000).min(duration)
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
    fn crossing_blocks() {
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
        assert!(!t.primed(0, 13000));
        assert!(t.primed(0, 2));
        for b in &mut t.blocks {
            b.stem = vec![1 + b.start as u8; 192];
        }
        t.fill_stem(47, &mut out);
        assert_eq!(out, [1, 1, 1, 1, 2, 2, 2, 2]);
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
    for i in 0..80u64 {
        let start = i * 20000;
        let block = Block::parse(
            &serde_json::json!({"start":start,"end":start+20000,"cues":[]}),
            vec![i as u8; 20_000 * 96],
        )
        .unwrap();
        t.add(block)
    }
    assert!(t.bytes <= 128 * 1024 * 1024);
    assert_eq!(t.until(0), 0);
    assert_eq!(t.until(1580000), 1600000);
    let mut b = [0u8; 96];
    t.fill(1580000 * 48, &mut b, false);
    assert_eq!(b, [79u8; 96]);
}
