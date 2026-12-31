use super::*;
use std::time::Instant;
pub fn bench() -> Res<()> {
    let start = Instant::now();
    let dir = models::dir();
    let rt = ort::Runtime::load(false)?;
    let x = media::read(&root().join("samples/Japanese.mkv"), 0, 900, 2200)?;
    eprintln!("before {:.3}", start.elapsed().as_secs_f32());
    let mut v = voice::Voice::open(&rt, &dir, false)?;
    eprintln!("voice {:.3}", start.elapsed().as_secs_f32());
    let p = v.prompt(&x)?;
    eprintln!("prompt {:.3}", start.elapsed().as_secs_f32());
    let line = v.say("How are you today?", &p, 2.)?;
    eprintln!(
        "line {:.3} samples {} peak {:.5}",
        start.elapsed().as_secs_f32(),
        line.len(),
        voice::peak(&line)
    );
    if line.is_empty() {
        return Err("Silent voice".into());
    }
    Ok(())
}
use super::ort::{names, Runtime};

use std::{io::BufRead, time::Duration};
struct Engine {
    path: PathBuf,
    duration: usize,
    track: usize,
    language: i32,
    captions: Vec<media::Cue>,
    speech: Option<speech::Speech>,
    detector: ort::Graph,
    voice: voice::Voice,
}
impl Engine {
    fn open(opts: &Value) -> Res<Self> {
        let path = PathBuf::from(opts["path"].as_str().ok_or("Missing video")?);
        let track = opts["track"].as_u64().unwrap_or(0) as usize;
        let duration = opts["duration"].as_u64().ok_or("Missing duration")? as usize;
        let language = match opts["language"].as_str() {
            Some("ja") => 1,
            Some("ko") => 2,
            _ => 0,
        };
        let voice_gpu = opts["voice_gpu"] == true;
        status("native", "Checking the local audio engine");
        let rt = Runtime::load(voice_gpu)?;
        let sub = opts["subtitle"].as_i64().unwrap_or(-1);
        let ext = opts["external"].as_str().unwrap_or("");
        let models = models::ensure(sub < 0 && ext.is_empty())?;
        let (speech, captions) = if sub >= 0 || !ext.is_empty() {
            status("read", "Reading English subtitles");
            (None, media::captions(&path, sub, ext)?)
        } else {
            (
                Some(speech::Speech::load(
                    &models.join("ggml-small-q5_1.bin"),
                    opts["gpu"] == true,
                )?),
                vec![],
            )
        };
        status("detector", "Loading speech detection");
        let detector = rt.graph(
            &models.join("silero_vad.onnx"),
            1,
            false,
            names(&["input", "state", "sr"]),
            names(&["output", "stateN"]),
        )?;
        let voice = voice::Voice::open(&rt, &models, voice_gpu)?;
        send(
            json!({"event":"ready","device":speech.as_ref().map(|s|s.device.as_str()).unwrap_or("English subtitles"),"voice":voice.device}),
        );
        Ok(Self {
            path,
            duration,
            track,
            language,
            captions,
            speech,
            detector,
            voice,
        })
    }
    fn block(&mut self, start: usize) -> Res<()> {
        if start >= self.duration {
            return Err("Request outside video".into());
        }
        let limit = 20000.min(self.duration - start);
        status("read", "Finding dialogue");
        let mono = media::read(&self.path, self.track, start, limit)?;
        let mut audio = media::pcm16k(&mono);
        let spans = voice::detect(&self.detector, &audio)?;
        let (length, raw) = if let Some(asr) = self.speech.as_mut() {
            let length = media::boundary(limit, &spans);
            let raw = if spans.iter().any(|&(a, _)| a + 65 < length) {
                status("translate", "Translating dialogue to English");
                audio.truncate(length * 16);
                audio.resize(audio.len().max(32000) + 15000, 0.);
                let mut padded = vec![0.; 3200];
                padded.extend_from_slice(&audio);
                asr.translate(&padded, self.language)?
            } else {
                vec![]
            };
            (length, raw)
        } else {
            let raw: Vec<_> = self
                .captions
                .iter()
                .filter(|(a, b, _)| *a < start + limit && *b > start)
                .map(|(a, b, t)| (a.saturating_sub(start), b - start, t.clone()))
                .collect();
            let length = media::boundary(
                limit,
                &raw.iter().map(|(a, b, _)| (*a, *b)).collect::<Vec<_>>(),
            );
            (length, raw)
        };
        let lines = media::lines(raw, &spans, length, self.speech.is_none());
        let mut out = vec![0u8; length * 96];
        let mut cues = vec![];
        let mut sent = 0;
        let publish = |a: usize, b: usize, cues: &[Value], out: &[u8]| {
            let pcm = if cues.is_empty() {
                &[][..]
            } else {
                &out[a * 96..b * 96]
            };
            let header = json!({"event":"block","start":start+a,"end":start+b,"partial":b<length,"cues":cues,"bytes":pcm.len()});
            let mut output = io::stdout().lock();
            if writeln!(output, "{header}")
                .and_then(|_| output.write_all(pcm))
                .and_then(|_| output.flush())
                .is_err()
            {
                std::process::exit(0)
            }
        };
        if let Some(&(a, _, _)) = lines.first() {
            if a >= 1800 {
                publish(0, a, &[], &out);
                sent = a;
            }
        }
        for (i, (a, b, words)) in lines.iter().enumerate() {
            let (a, b) = (*a, *b);
            let next = lines.get(i + 1).map(|r| r.0).unwrap_or(length);
            let stop = b.min(next).min(a + 5500);
            let room = next
                .saturating_sub(15)
                .min(b + 440)
                .min(length)
                .saturating_sub(a);
            if stop < a + 130 || room <= 120 {
                continue;
            }
            status(
                "synthesize",
                &format!("Matching voice {} of {}", i + 1, lines.len()),
            );
            let p = self.voice.prompt(&mono[a * 48..stop * 48])?;
            let x = media::fit(self.voice.say(words, &p, room as f32 / 1000.)?, room * 48)?;
            if x.is_empty() {
                continue;
            }
            for (chunk, &sample) in out[a * 96..].chunks_exact_mut(2).zip(&x) {
                chunk.copy_from_slice(&((sample * 32767.).round() as i16).to_le_bytes())
            }
            let voice_end = a + x.len() / 48;
            cues.push(json!([
                start + a,
                start + voice_end.max(b.min(next)),
                words,
                start + voice_end
            ]));
            if next < length && next - sent >= 2700 {
                publish(sent, next, &cues, &out);
                cues.clear();
                sent = next;
            }
        }
        publish(sent, length, &cues, &out);
        Ok(())
    }
}
pub fn worker() -> Res<()> {
    let input = io::stdin();
    let mut lines = input.lock().lines();
    let opts: Value =
        serde_json::from_str(&lines.next().ok_or("Missing configuration")?.map_err(msg)?)
            .map_err(msg)?;
    let mut engine = Engine::open(&opts)?;
    for line in lines {
        let v: Value = serde_json::from_str(&line.map_err(msg)?).map_err(msg)?;
        engine.block(v["start"].as_u64().ok_or("Missing position")? as usize)?;
    }
    Ok(())
}
pub fn test(args: &[std::ffi::OsString]) -> Res<()> {
    let has = |s: &str| args.iter().any(|k| k == s);
    let sample = if has("--ko") { "Korean" } else { "Japanese" };
    let path = args
        .iter()
        .position(|k| k == "--file")
        .and_then(|i| args.get(i + 1))
        .map(PathBuf::from)
        .unwrap_or_else(|| root().join(format!("samples/{sample}.mkv")));
    let info = media::probe(&path)?;
    let dur = info.duration as u64;
    if dur > 120_000 {
        return Err(
            "Use a diagnostic clip up to two minutes long. Open longer videos in Echo_DUB.exe."
                .into(),
        );
    }
    println!(
        "{sample} · {}x{} · {} fps · {} ms · {} audio · {} subtitles",
        info.width,
        info.height,
        info.fps,
        dur,
        info.audio.len(),
        info.subtitles.len()
    );
    let cfg = json!({"options":{"duration":dur,"path":info.path,"track":0,"subtitle":if has("--subs"){0}else{-1},"language":if has("--ko"){"ko"}else{"ja"},"gpu":has("--gpu"),"voice_gpu":has("--voice-gpu")}});
    let start = Instant::now();
    let mut sess = session::Session::default();
    sess.start(&cfg);
    let mut last_download = None;
    while sess.timeline.until(0) < dur {
        while let Some(v) = sess.poll() {
            if v["event"] == "error" {
                return Err(format!("{}\n{}", v["text"], v["report"]));
            }
            if v["event"] == "download" {
                let pct =
                    v["done"].as_u64().unwrap_or(0) * 100 / v["total"].as_u64().unwrap_or(1).max(1);
                if last_download != Some(pct) {
                    println!("{}  {pct}%", v["text"].as_str().unwrap_or("AI files"));
                    last_download = Some(pct);
                }
            } else if v["event"] != "elapsed" || v["seconds"].as_u64().unwrap_or(0) % 5 == 0 {
                println!("{:.2}s  {v}", start.elapsed().as_secs_f32());
                let _ = io::stdout().flush();
            }
        }
        sess.request(0);
        std::thread::sleep(Duration::from_millis(12));
    }
    let mut pcm = vec![0u8; info.duration * 96];
    sess.timeline.fill(0, &mut pcm, false);
    let mut count = 0;
    let mut prior = 0;
    for i in 0..dur {
        if let Some(v) = sess.timeline.line(i) {
            if i >= prior {
                println!("{}  {}  {}", v[0], v[1], v[2]);
                prior = v[1].as_u64().unwrap();
                count += 1;
            }
        }
    }
    if count == 0 || !pcm.iter().any(|v| *v != 0) {
        return Err("No English speech produced.".into());
    }
    println!(
        "PASS · {} line(s) · {:.2}s",
        count,
        start.elapsed().as_secs_f32()
    );
    Ok(())
}
