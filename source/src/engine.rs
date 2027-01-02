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
    known_languages: std::collections::HashMap<usize, i32>,
    captions: Vec<media::Caption>,
    regions: Vec<(usize, usize)>,
    repeats: Vec<coverage::Repeat>,
    speech: Option<speech::Speech>,
    detector: ort::Graph,
    stems: stems::Stems,
    bank: speakers::Bank,
    american: american::American,
    converter: tone::Converter,
    direct: bool,
    voice: voice::Voice,
    pending: (usize, Vec<f32>),
    job: String,
    edits: Value,
    keep_until: usize,
    replace_until: usize,
    batch: bool,
    verify_words: bool,
    screen: bool,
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
        let cuda = opts["cuda"] == true;
        let voice_gpu = cuda || opts["voice_gpu"] == true;
        status("native", "Checking the local audio engine");
        let rt = Runtime::on(voice_gpu, cuda)?;
        let sub = opts["subtitle"].as_i64().unwrap_or(-1);
        let ext = opts["external"].as_str().unwrap_or("");
        let captions = if sub == -2 {
            let o = ocr::scan(&path)?;
            media::captions(&path, -1, &o.to_string_lossy())?
        } else if sub >= 0 || !ext.is_empty() {
            media::captions(&path, sub, ext)?
        } else {
            vec![]
        };
        let translate = captions.is_empty() || captions.iter().any(media::Caption::source_language);
        let quality = opts["quality"].as_u64().unwrap_or(0).min(2) as usize;
        let available = models::dir().join(models::ASR[quality]).is_file();
        let models = models::verify(translate || available, quality)?;
        let speech = if translate || available {
            status("speech", models::ASR[quality]);
            Some(speech::Speech::load(
                &models.join(models::ASR[quality]),
                opts["gpu"] == true,
                cuda,
            )?)
        } else {
            None
        };
        status("detector", "Loading speech detection");
        let detector = rt.graph(
            &models.join("silero_vad.onnx"),
            1,
            false,
            names(&["input", "state", "sr"]),
            names(&["output", "stateN"]),
        )?;
        let checking = opts["batch"] == true && opts["verify_words"] != false;
        let mut clips = vec![];
        let regions = if checking {
            coverage::scan(&path, track, duration, &detector, &mut clips)?
        } else {
            vec![]
        };
        let captions = coverage::arrange(&captions, &regions);
        let repeats = coverage::repeats(&captions, &clips);
        drop(clips);
        if checking {
            let dir = line::folder(&line::job(opts));
            let planned = captions.iter().map(|c| (c.a, c.b)).collect::<Vec<_>>();
            let data =
                json!({"duration":duration,"speech":regions,"planned":planned,"repeated":repeats});
            line::save(&dir.join("Source-scan.json"), data.to_string().as_bytes())?;
        }
        status("detector", "Loading vocal separation");
        let mut stems = stems::Stems::open(&rt, &models, opts["cpu_separation"] == true)?;
        let mut bank = speakers::Bank::open(&rt, &models)?;
        status("voice", "Loading English voice converter");
        let converter = tone::Converter::open(&rt, &models)?;
        let american = american::American::open(&rt, &models, voice_gpu)?;
        let voice = voice::Voice::open(&rt, &models, voice_gpu)?;
        if let Some(people) = opts["resume"]["voices"].as_array() {
            for (i, p) in people.iter().enumerate() {
                let (t, n, label) = (
                    p[0].as_u64().ok_or("Missing speaker time")? as usize,
                    p[1].as_u64().ok_or("Missing speaker range")? as usize,
                    p[2].as_str().ok_or("Missing speaker label")?,
                );
                if i >= 64 || n > 5500 || t >= duration || n > duration - t {
                    return Err("Invalid checkpoint reference".into());
                }
                status(
                    "voice",
                    &format!("Restoring voice {} of {}", i + 1, people.len()),
                );
                let data = stems.get(&path, track, t, n)?;
                let x = data
                    .chunks_exact(2)
                    .map(|x| (x[0] + x[1]) * 0.5)
                    .collect::<Vec<_>>();
                let index = bank.identify(&voice, label, &x, &(0..i).collect::<Vec<_>>(), t)?;
                if index != i {
                    return Err("Speaker checkpoint mismatch".into());
                }
            }
        }
        send(
            json!({"event":"ready","device":speech.as_ref().map(|s|s.device.as_str()).unwrap_or("English subtitles"),"voice":if american.accelerated() || opts["direct"]==true {voice.device.clone()}else{"CPU".to_owned()}}),
        );
        let job = line::job(opts);
        let edits = line::edits(&job)?;
        Ok(Self {
            job,
            edits,
            path,
            duration,
            track,
            language,
            known_languages: serde_json::from_value(opts["resume"]["languages"].clone())
                .unwrap_or_default(),
            captions,
            regions,
            repeats,
            speech,
            detector,
            stems,
            bank,
            american,
            converter,
            direct: opts["direct"] == true,
            voice,
            pending: (0, vec![]),
            keep_until: 0,
            replace_until: 0,
            batch: opts["batch"] == true,
            verify_words: opts["verify_words"]
                .as_bool()
                .unwrap_or(opts["batch"] == true),
            screen: sub == -2,
        })
    }
    fn checkpoint(&self, at: usize, safe: bool) {
        if self.batch {
            send(
                json!({"event":"checkpoint","cursor":at,"safe":safe,"voices":self.bank.map(),"languages":self.known_languages}),
            );
        }
    }
    fn block(&mut self, start: usize) -> Res<()> {
        if start >= self.duration {
            return Err("Request outside video".into());
        }
        let limit = 20000.min(self.duration - start);
        let contiguous = self.pending.0 == start;
        status("read", "Scanning source audio for uncued and quiet voices");
        let source_mix = media::pcm16k(&media::read(&self.path, self.track, start, limit)?);
        if voice::peak(&source_mix) < 0.00001
            && !self.captions.is_empty()
            && (!contiguous || self.pending.1.is_empty() && self.replace_until <= start)
            && !self
                .captions
                .iter()
                .any(|c| c.a < start + limit && c.b > start)
        {
            self.pending = (start + limit, vec![]);
            self.keep_until = 0;
            self.replace_until = 0;
            self.checkpoint(start + limit, true);
            let mut out = io::stdout().lock();
            writeln!(out,"{}",json!({"event":"block","start":start,"end":start+limit,"partial":false,"cues":[],"bytes":0,"stem_bytes":limit*192})).map_err(msg)?;
            out.write_all(&vec![0u8; limit * 192])
                .and_then(|_| out.flush())
                .map_err(msg)?;
            return Ok(());
        }
        status("read", "Separating dialogue and background");
        let mut vocals = self.stems.get(&self.path, self.track, start, limit)?;
        let mono: Vec<_> = vocals
            .chunks_exact(2)
            .map(|v| (v[0] + v[1]) * 0.5)
            .collect();
        let audio = media::pcm16k(&mono);
        let mut spans = voice::detect(&self.detector, &audio)?;
        let peak = voice::peak(&audio);
        // A quiet line following a loud one cannot be rescued by whole-block gain.
        spans.extend(voice::coverage(&self.detector, &source_mix)?);
        // Local gain matters after loud speech too.
        let tracked = coverage::local(&self.regions, start, limit);
        for &(a, b) in &tracked {
            if !spans.iter().any(|&(x, y)| x < b && y > a) && b > a + 200 {
                spans.push((a, b));
            }
        }
        if peak > 0.0001 {
            spans.extend(voice::coverage(&self.detector, &audio)?);
        }
        let spans = voice::reconcile(spans);
        if !self.batch && self.verify_words && !self.captions.is_empty() {
            let absolute = spans
                .iter()
                .map(|(a, b)| (start + *a, start + *b))
                .collect::<Vec<_>>();
            let first = self.captions.partition_point(|c| c.a < start);
            let end = self.captions.partition_point(|c| c.a < start + limit);
            if first < end
                && self.captions[first..end]
                    .iter()
                    .all(|c| c.b <= start + limit)
            {
                let locally = coverage::arrange(&self.captions[first..end], &absolute);
                self.captions.splice(first..end, locally);
            }
        }
        let mut gaps = std::collections::BTreeSet::new();
        let mut voice_ids = std::collections::HashMap::new();
        let (length, raw) = if self.captions.is_empty() {
            let asr = self.speech.as_mut().unwrap();
            let spans = voice::phrases(&audio, &spans);
            let length = media::boundary(limit, &spans);
            let mut raw = vec![];
            // Silero owns the clock. A long leading pause in a Whisper window
            // used to put hallucinated English at the start of that pause.
            for &(a, b) in spans.iter().filter(|s| s.0 < length) {
                let b = b.min(length);
                if b <= a {
                    continue;
                }
                status(
                    "translate",
                    &format!("Translating speech at {:.1} s", (start + a) as f32 / 1000.),
                );
                // Identify before recognition. Very short utterances alone
                // are weak language probes, especially after a long pause.
                let actor = retry(start + a, start + b, "", || {
                    self.bank.identify(
                        &self.voice,
                        "",
                        &mono[a * 48..b.min(a + 5500) * 48],
                        &[],
                        start + a,
                    )
                })
                .unwrap_or(usize::MAX);
                if actor != usize::MAX {
                    voice_ids.insert((a, b), actor);
                }
                let lang = if self.language == 0 && b - a < 1500 {
                    self.known_languages.get(&actor).copied().unwrap_or(0)
                } else {
                    self.language
                };
                let sample = &audio[a * 16..b * 16];
                let text = if b - a <= 1100 {
                    match recover(asr, sample, lang) {
                        Ok(text) => text,
                        Err(why) => {
                            audit(start + a, start + b, "unclear_short_speech", "", &why)?;
                            UNTRANSLATED.to_owned()
                        }
                    }
                } else {
                    region(asr, sample, lang, start + a, start + b, "")
                        .unwrap_or_else(|_| UNTRANSLATED.to_owned())
                };
                if lang == 0 {
                    if let Some(code) = asr.detected() {
                        self.known_languages.insert(actor, code);
                    }
                }
                raw.push((a, b, text));
            }
            if raw.is_empty() && peak > 0.003 {
                audit(
                    start,
                    start + length,
                    "no_speech",
                    "",
                    "No confirmed speech after vocal separation and detection",
                )?;
            }
            (length, raw)
        } else {
            let active = self
                .captions
                .iter()
                .filter(|c| c.a < start + limit && c.b > start)
                .collect::<Vec<_>>();
            let mut raw = active
                .iter()
                .filter(|c| c.a >= start || !contiguous)
                .map(|c| (c.a.saturating_sub(start), c.b - start, c.text.clone()))
                .collect::<Vec<_>>();
            let mut covered = active
                .iter()
                .map(|c| (c.a.saturating_sub(start), c.b - start))
                .collect::<Vec<_>>();
            covered.sort_unstable();
            for (a, b) in sync::missing(&spans, &covered) {
                if a >= limit || b <= a || (contiguous && a == 0 && self.replace_until > start) {
                    continue;
                }
                gaps.insert((a, b));
                raw.push((a, b, "[unclear]".to_string()));
            }
            raw.sort_by_key(|c| c.0);
            let length = sync::cut(limit, &raw, &spans);
            (length, raw)
        };
        let lines = media::lines(raw, &spans, length, !self.captions.is_empty());
        let mut mix = if contiguous {
            std::mem::take(&mut self.pending.1)
        } else {
            vec![]
        };
        mix.resize(mix.len().max(length * 48), 0.);
        let mut cues = vec![];
        let mut sent = 0;
        if !contiguous {
            self.keep_until = 0;
        }
        let carry = if contiguous {
            self.replace_until.saturating_sub(start)
        } else {
            0
        };
        self.replace_until = start + sync::protect_gaps(&mut vocals, &lines, &spans, carry);
        if self.keep_until > start {
            keep(&mut vocals, 0, (self.keep_until - start).min(limit));
        }
        // Freeze only ranges to which no future cue can contribute.
        let publish = |a: usize, b: usize, cues: &[Value], mix: &[f32], vocals: &[f32]| {
            let pcm: Vec<u8> = mix[a * 48..b * 48]
                .iter()
                .copied()
                .flat_map(encode_mix)
                .collect();
            let stem: Vec<u8> = vocals[a * 96..b * 96]
                .iter()
                .flat_map(|x| ((x * 32767.).round() as i16).to_le_bytes())
                .collect();
            let header = json!({"event":"block","start":start+a,"end":start+b,"partial":b<length,"cues":cues,"bytes":pcm.len(),"stem_bytes":stem.len()});
            let mut output = io::stdout().lock();
            if writeln!(output, "{header}")
                .and_then(|_| output.write_all(&pcm))
                .and_then(|_| output.write_all(&stem))
                .and_then(|_| output.flush())
                .is_err()
            {
                std::process::exit(0)
            }
        };
        let mut actors: Vec<(usize, usize)> = vec![];
        for (i, (a, b, words)) in lines.iter().enumerate() {
            let (a, b) = (*a, (*b).min(self.duration - start));
            let (left, right) = sync::turn(&lines, i, &spans);
            let right = right.min(b);
            let room = right.saturating_sub(left);
            let next = lines.get(i + 1).map(|c| c.0).unwrap_or(length);
            status(
                "synthesize",
                &format!("Matching voice {} of {}", i + 1, lines.len()),
            );
            let stop = right.min(limit).min(left + 5500);
            let overlap = spans.iter().any(|&(l, r)| l < right && r > left);
            if !overlap {
                audit(start + a, start + b, "no_vad_match", words, "check timing")?;
            }
            let occurrence = lines[..i]
                .iter()
                .filter(|c| c.0 == a && c.2 == *words)
                .count();
            let caption = self
                .captions
                .iter()
                .filter(|c| c.a.max(start) == a + start && c.b > start && c.text == *words)
                .nth(occurrence);
            let label = caption.map_or("", |c| c.who.as_str());
            // Prefer clean, longer references in the current analysis window.
            let anchor = if label.is_empty() {
                None
            } else {
                self.captions
                    .iter()
                    .filter(|c| c.who == label && c.a >= start && c.b <= start + limit)
                    .filter(|c| {
                        !self
                            .captions
                            .iter()
                            .any(|d| d.who != label && d.b > c.a && d.a < c.b)
                    })
                    .map(|c| {
                        (
                            c.a,
                            &mono[(c.a - start) * 48..(c.b.min(c.a + 5500) - start) * 48],
                        )
                    })
                    .filter(|(_, s)| voice::peak(s) > 0.003)
                    .max_by_key(|(_, s)| s.chunks(960).filter(|x| speakers::rms(x) > 0.004).count())
            };
            let current = &mono[left * 48..stop * 48];
            let (ra, rb) = sync::reference(&lines, i, (left, stop), &spans);
            let solo = &mono[ra * 48..rb * 48];
            let (timestamp, enrollment) = anchor.unwrap_or(if voice::peak(solo) > 0.003 {
                (start + ra, solo)
            } else {
                (start + left, current)
            });
            let excluded: Vec<_> = actors
                .iter()
                .filter(|(end, _)| *end > a)
                .map(|s| s.1)
                .collect();
            let id = format!(
                "{}-{}-{}-{occurrence}",
                start + a,
                start + b,
                &line::digest(words.as_bytes())[..10]
            );
            let choice = &self.edits[&id];
            let skip = choice["skip"] == true;
            let manual = choice["text"].as_str().filter(|s| !s.trim().is_empty());
            let source = words;
            let missing = gaps.contains(&(a, b));
            let mut recovery = String::new();
            let translated = if let Some(t) = manual {
                media::canonical_markers(t)
            } else if missing
                && !skip
                && self
                    .repeats
                    .iter()
                    .any(|r| r.0.abs_diff(start + a) < 260 && r.1.abs_diff(start + b) < 350)
            {
                let same = self
                    .repeats
                    .iter()
                    .find(|r| r.0.abs_diff(start + a) < 260 && r.1.abs_diff(start + b) < 350)
                    .unwrap();
                recovery = format!(
                    "Repeated recording matched the subtitle at {} ms. Check this recovery.",
                    same.2
                );
                same.3.clone()
            } else if missing && !skip {
                status(
                    "translate",
                    &format!(
                        "Checking missing subtitle at {:.3} s",
                        (start + a) as f32 / 1000.
                    ),
                );
                let sample = &audio[left * 16..right.min(limit) * 16];
                let outcome = match self.speech.as_mut() {
                    Some(asr) if voice::peak(sample) > 0.0003 => {
                        recover(asr, sample, self.language)
                    }
                    _ => Err("Missing recognizer or no clear separated voice".to_owned()),
                };
                match outcome {
                    Ok(text) => {
                        recovery =
                            "Missing subtitle recovered from audio. Confirm translation.".into();
                        text
                    }
                    Err(why) => {
                        recovery = format!("Missing subtitle. {why}");
                        "[unclear]".into()
                    }
                }
            } else if caption.is_some_and(media::Caption::source_language) {
                let lang = if words.chars().any(|v| ('가'..='힣').contains(&v)) {
                    2
                } else {
                    1
                };
                region(
                    self.speech.as_mut().unwrap(),
                    &audio[left * 16..right.min(limit) * 16],
                    lang,
                    start + a,
                    start + b,
                    words,
                )
                .unwrap_or_else(|_| UNTRANSLATED.to_owned())
            } else {
                words.clone()
            };
            let identification = if skip || line::narration(&translated).is_empty() {
                Err("No spoken words".to_string())
            } else if let Some(&id) = voice_ids.get(&(a, b)) {
                Ok(id)
            } else {
                retry(start + a, start + b, words, || {
                    self.bank
                        .identify(&self.voice, label, enrollment, &excluded, timestamp)
                })
            };
            let extra = 0usize;
            let actor = identification.as_ref().ok().copied();
            if let Some(index) = actor {
                actors.push((b, index));
            }
            let live_pitch = speakers::pitch(&media::pcm16k(current));
            let revision = choice["revision"].as_u64().unwrap_or(0);
            let self_is_ocr = self.screen;
            let mut take = line::render(&translated, room, skip, |text, pass| {
                if self_is_ocr && !overlap {
                    return Err(
                        "On-screen text without matching speech. Check whether it is a sign."
                            .into(),
                    );
                }
                let index = identification.as_ref().copied().map_err(|e| e.clone())?;
                let reference = self.bank.person(index);
                if text == UNTRANSLATED {
                    return Err("Missing translation".into());
                }
                let direct = self.direct && pass == 0;
                let retry = pass == 2 || revision % 2 == 1;
                let prompt = if direct {
                    &reference.prompt[..]
                } else {
                    self.converter.guide(reference.pitch, retry)
                };
                let guide = if direct {
                    None
                } else {
                    let base = self.american.say(text, reference.pitch, retry)?;
                    if let Some(ref wav) = base {
                        let (on, off) = line::active(wav);
                        let ratio = off.saturating_sub(on) as f32 / room.max(1) as f32;
                        if pass == 0 && ratio < 0.86 {
                            self.american.at_rate(
                                text,
                                reference.pitch,
                                (0.84 * ratio).clamp(
                                    if text.split_whitespace().count() == 1 {
                                        0.48
                                    } else {
                                        0.56
                                    },
                                    0.82,
                                ),
                            )?
                        } else if pass == 2 && ratio > 1.13 {
                            self.american.at_rate(text, reference.pitch, 1.02)?
                        } else {
                            base
                        }
                    } else {
                        base
                    }
                };
                let speech = match guide {
                    Some(x) => x,
                    None => {
                        self.voice
                            .say(text, prompt, ((room + extra) as f32 / 1000.).max(1.25))?
                    }
                };
                if voice::looping(&speech) {
                    return Err("Repeated speech frames".into());
                }
                if direct {
                    Ok(speech)
                } else {
                    self.converter
                        .transfer(&speech, index, reference, live_pitch)
                }
            });
            let mut heard = String::new();
            let mut checked = false;
            let mut guide_used = false;
            let can_guide =
                !skip && !line::narration(&translated).is_empty() && (!self_is_ocr || overlap);
            let fallback_pitch = actor
                .map(|id| self.bank.person(id).pitch)
                .unwrap_or_else(|| if live_pitch > 50. { live_pitch } else { 165. });
            if self.verify_words && can_guide && take.samples.is_empty() && self.speech.is_some() {
                let saved = take.reason.clone();
                let mut alternate = line::render(&translated, room, false, |text, pass| {
                    let rate = if pass == 2 {
                        1.06
                    } else if line::tokens(text).len() == 1 && room > 760 {
                        0.5
                    } else {
                        0.88
                    };
                    self.american
                        .at_rate(text, fallback_pitch, rate)?
                        .ok_or_else(|| "No complete guide pronunciation".into())
                });
                take.attempts.append(&mut alternate.attempts);
                if !alternate.samples.is_empty() {
                    guide_used = true;
                    take.spoken = alternate.spoken;
                    take.samples = alternate.samples;
                    take.tempo = alternate.tempo;
                    take.reason.clear();
                } else {
                    take.reason = format!("{saved} Guide failed. {}", alternate.reason);
                }
            }
            if self.verify_words && !take.samples.is_empty() {
                status(
                    "synthesize",
                    &format!(
                        "Checking spoken words for line {} of {}",
                        i + 1,
                        lines.len()
                    ),
                );
                if let Some(asr) = self.speech.as_mut() {
                    let expected = line::tokens(&take.spoken);
                    let read = asr.readback(&take.samples);
                    checked = read
                        .as_ref()
                        .is_ok_and(|t| !expected.is_empty() && line::tokens(t) == expected);
                    heard = read.unwrap_or_else(|e| format!("Recognition failed. {e}"));
                    take.attempts
                        .push(json!({"stage":"readback","heard":heard,"match":checked}));
                    if !checked {
                        // A conversion can obscure consonants. Try an independent American
                        // pronunciation, keeping every word and fitting the same slot.
                        let pitch = fallback_pitch;
                        let mut alternate =
                            line::render(&translated, room, false, |words, pass| {
                                let rate = if pass == 2 {
                                    1.02
                                } else if expected.len() == 1 && room >= 840 {
                                    0.48
                                } else {
                                    0.84
                                };
                                self.american
                                    .at_rate(words, pitch, rate)?
                                    .ok_or_else(|| "No exact pronunciation guide".to_string())
                            });
                        if !alternate.samples.is_empty() {
                            let test = asr.readback(&alternate.samples);
                            let ok = test
                                .as_ref()
                                .is_ok_and(|t| !expected.is_empty() && line::tokens(t) == expected);
                            let heard2 =
                                test.unwrap_or_else(|e| format!("Recognition failed. {e}"));
                            alternate
                                .attempts
                                .push(json!({"stage":"guide_readback","heard":heard2,"match":ok}));
                            if ok {
                                checked = true;
                                guide_used = true;
                                heard = heard2;
                                take.samples = alternate.samples;
                                take.tempo = alternate.tempo;
                            }
                        }
                        take.attempts.extend(alternate.attempts);
                        if !checked {
                            take.reason=format!("Could not verify every word. Recognizer heard {heard:?}. Original kept for review.");
                            take.samples.clear();
                            take.spoken.clear();
                        }
                    }
                } else {
                    take.reason = "Speech checker unavailable. Verify this line.".into();
                }
            }
            let mut pos = left;
            let failed = take.samples.is_empty();
            // A deliberate marker means no narration. Unresolved automatic gaps
            // still preserve their source until a user confirms an edit.
            let deliberate = failed
                && !skip
                && line::narration(&translated).is_empty()
                && translated.contains("[unclear]")
                && (manual.is_some()
                    || caption
                        .is_some_and(|c| !c.source_language() && c.text.contains("[unclear]")));
            if !recovery.is_empty() {
                take.reason = format!("{} {}", recovery, take.reason).trim().to_owned();
            }
            let event = if skip {
                "skipped"
            } else if deliberate {
                "unclear_only"
            } else if translated.contains("[unclear]") && !failed {
                take.reason = "Unclear words left out of the voice".into();
                "unclear"
            } else if failed {
                "kept_original"
            } else if self.verify_words && !checked {
                "unchecked"
            } else if missing && manual.is_none() {
                "recovered"
            } else {
                "dubbed"
            };
            if deliberate {
                status(
                    "synthesize",
                    &format!("Unclear marker at {} ms. No generated voice.", start + a),
                );
            } else if failed {
                let (mut protect_start, mut protect_end) = (left, right);
                for &(x, y) in &spans {
                    if x >= right || y <= left {
                        continue;
                    }
                    if left <= x + 300 {
                        protect_start = protect_start.min(x)
                    }
                    if y <= right + 300 {
                        protect_end = protect_end.max(y)
                    }
                }
                keep(&mut vocals, protect_start, protect_end.min(limit));
                self.keep_until = self.keep_until.max(start + protect_end);
                status(
                    "synthesize",
                    &format!("Original kept at {} ms. {}", start + a, take.reason),
                );
            } else {
                let energy = actor
                    .map(|n| self.bank.person(n).energy)
                    .unwrap_or_else(|| speakers::rms(current));
                let emphasis = (speakers::rms(current) / energy.max(0.0001))
                    .powf(0.28)
                    .clamp(0.65, 1.28)
                    .min(0.96 / voice::peak(&take.samples).max(0.001));
                for v in &mut take.samples {
                    *v *= emphasis;
                }
                if !label.is_empty() || self.captions.len() > 0 {
                    pos = aligned(left, right, take.samples.len().div_ceil(48), &spans);
                }
            }
            let x = &take.samples;
            let end = pos * 48 + x.len();
            if end > mix.len() {
                mix.resize(end, 0.);
            }
            for (dst, v) in mix[pos * 48..end].iter_mut().zip(x) {
                *dst += v;
            }
            let voice_end = pos + x.len().div_ceil(48);
            let who = actor.map(|n| n + 1);
            let (first, last) = line::active(x);
            let actual_start = start + pos + first;
            let actual_end = start + pos + last;
            let mut event = event;
            if event == "dubbed"
                && (actual_start > start + left + 100 || actual_end + 150 < start + right)
            {
                event = "timing_review";
                take.reason = "Voice is shorter than the cue. Check the timing.".into();
            }
            let record = json!({"job":self.job,"id":id,"event":event,"start":start+a,"end":start+b,"slot_ms":room,"audio_window":[start+left,start+right],
                "source":caption.map(|_|source),"translation":translated,"spoken":take.spoken,"speaker":who,"label":label,
                "voice_start":start+pos,"voice_end":start+voice_end,"available_silence_ms":extra,
                "borrowed_ms":voice_end.saturating_sub(b),"speed":take.tempo,"attempts":take.attempts,
                "reason":take.reason,"revision":revision,"output_samples":x.len(),"vad_match":overlap,"gap":missing,"heard":heard,"verified":checked,"guide_used":guide_used,"active_ms":[actual_start,actual_end]});
            if let Err(e) = line::log("dialogue.jsonl", record) {
                status("synthesize", &format!("Cannot write review log: {e}"));
            }
            cues.push(json!([
                start + a,
                start + b,
                translated,
                start + voice_end,
                x.len(),
                voice::peak(x),
                who,
                take.spoken,
                start + pos,
                event,
                id,
                extra,
                start + left,
                start + right,
                source,
                missing,
                take.reason,
                heard,
                checked,
                guide_used,
                actual_start,
                actual_end
            ]));
            if next < length && next - sent >= 2700 && next >= voice_end {
                publish(sent, next, &cues, &mix, &vocals);
                cues.clear();
                sent = next;
            }
        }
        let end = start + length;
        self.checkpoint(
            end,
            end == self.duration
                || (mix.len() <= length * 48
                    && self.keep_until <= end
                    && self.replace_until <= end),
        );
        publish(sent, length, &cues, &mix, &vocals);
        self.pending = (start + length, mix.split_off(length * 48));
        Ok(())
    }
}
const UNTRANSLATED: &str = "[unclear]";
// A VAD hit alone is not a transcript. Require agreement without feeding a proposed translation back.
fn recover(asr: &mut speech::Speech, audio: &[f32], language: i32) -> Res<String> {
    let mut first = String::new();
    for (pad, target, wide) in [(3200, 0.72, false), (6400, 0.46, true)] {
        let mut x = vec![0.; pad];
        let gain = (target / voice::peak(audio).max(0.001)).min(24.);
        x.extend(audio.iter().map(|v| v * gain));
        x.resize(x.len().max(32000) + 8000, 0.);
        let t = asr
            .translate(&x, language, "", wide)?
            .iter()
            .map(|r| media::clean(&r.2))
            .collect::<Vec<_>>()
            .join(" ");
        let words = line::tokens(&t);
        if words.is_empty()
            || words.len() > audio.len() / 1600 + 2
            || !t.chars().any(|c| c.is_ascii_alphabetic())
        {
            return Err("No reliable translation".into());
        }
        if !wide {
            first = t;
        } else if words != line::tokens(&first) {
            return Err(format!(
                "Recognition disagreed ({first:?} / {t:?}). Check original audio."
            ));
        }
    }
    Ok(first)
}
// Suppress subtraction of the original stereo vocals on a flagged cue.
// A zero dub plus zero subtraction is the original soundtrack at the default mix.
fn keep(vocals: &mut [f32], a: usize, b: usize) {
    let n = vocals.len() / 96;
    for i in a.saturating_sub(8)..(b + 8).min(n) {
        let weight = if i < a {
            (a - i) as f32 / 8.
        } else if i >= b {
            (i - b) as f32 / 8.
        } else {
            0.
        };
        for v in &mut vocals[i * 96..(i + 1) * 96] {
            *v *= weight;
        }
    }
}
fn aligned(a: usize, b: usize, n: usize, spans: &[(usize, usize)]) -> usize {
    if n >= b.saturating_sub(a) {
        return a;
    }
    spans
        .iter()
        .filter(|(l, r)| *l < b && *r > a)
        .map(|&(l, _)| l)
        .next()
        .filter(|l| *l <= a + 320)
        .map(|l| l.saturating_sub(25).max(a).min(b - n))
        .unwrap_or(a)
}
#[test]
fn protect() {
    let mut vox = vec![0.5; 100 * 96];
    keep(&mut vox, 10, 90);
    assert!(vox[10 * 96..90 * 96].iter().all(|v| *v == 0.));
    assert_eq!(vox[0], 0.5);
    assert_eq!(aligned(210, 1300, 500, &[(430, 1100)]), 405);
    assert_eq!(aligned(210, 1300, 1080, &[(430, 1100)]), 220);
}
fn region(
    asr: &mut speech::Speech,
    audio: &[f32],
    lang: i32,
    a: usize,
    b: usize,
    hint: &str,
) -> Res<String> {
    let mut attempt = 0;
    retry(a, b, hint, || {
        status("translate", "Translating isolated speech");
        attempt += 1;
        let mut samples = vec![0.; if attempt == 1 { 3200 } else { 6400 }];
        let gain =
            ((if attempt == 1 { 0.72 } else { 0.45 }) / voice::peak(audio).max(0.001)).min(16.);
        samples.extend(audio.iter().map(|s| s * gain));
        samples.resize(samples.len().max(32000) + 8000, 0.);
        let text = asr
            .translate(&samples, lang, hint, attempt > 1)?
            .into_iter()
            .map(|v| media::clean(&v.2))
            .collect::<Vec<_>>()
            .join(" ");
        if text.trim().is_empty() || !text.chars().any(|c| c.is_ascii_alphabetic()) {
            return Err("No English translation for detected speech".into());
        }
        Ok(text)
    })
}
// Limit only peaks near full scale when multiple speakers overlap.
fn encode_mix(x: f32) -> [u8; 2] {
    let y = if x.abs() > 0.90 {
        x.signum() * (0.9 + 0.099 * ((x.abs() - 0.90) / 0.099).tanh())
    } else {
        x
    };
    ((y * 32767.).round() as i16).to_le_bytes()
}
#[test]
fn overlap_limiter() {
    assert!(i16::from_le_bytes(encode_mix(1.7)) < 32767);
    assert_eq!(i16::from_le_bytes(encode_mix(0.5)), 16384);
    assert_eq!(
        i16::from_le_bytes(encode_mix(-1.5)),
        -i16::from_le_bytes(encode_mix(1.5))
    );
}
fn audit(a: usize, b: usize, kind: &str, text: &str, reason: &str) -> Res<()> {
    let dir = root().join("logs");
    std::fs::create_dir_all(&dir).map_err(msg)?;
    let mut log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("dialogue.jsonl"))
        .map_err(msg)?;
    writeln!(
        log,
        "{}",
        json!({"start":a,"end":b,"event":kind,"text":text,"reason":reason})
    )
    .map_err(msg)
}
fn retry<T>(a: usize, b: usize, words: &str, mut f: impl FnMut() -> Res<T>) -> Res<T> {
    match f() {
        Ok(v) => Ok(v),
        Err(err) => {
            audit(a, b, "retry", words, &err)?;
            status("synthesize", &format!("Retrying dialogue at {a} ms"));
            match f() {
                Ok(v) => Ok(v),
                Err(why) => {
                    audit(a, b, "failed", words, &why)?;
                    Err(format!(
                        "Dialogue at {a} ms failed twice. {why}. See logs/dialogue.jsonl"
                    ))
                }
            }
        }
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
            "Use a diagnostic clip up to two minutes long. Open longer videos in Echo's Dub Lab.exe."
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
    let external = args
        .iter()
        .position(|k| k == "--external")
        .and_then(|i| args.get(i + 1))
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let expected = if has("--subs") || !external.is_empty() {
        media::captions(&info.path, 0, &external)?
    } else {
        vec![]
    };
    let cfg = json!({"options":{"duration":dur,"path":info.path,"track":0,"external":external,"subtitle":if has("--subs"){0}else{-1},"language":if has("--ko"){"ko"}else{"ja"},"quality":if has("--medium"){1}else if has("--large"){2}else{0},"gpu":has("--gpu")||has("--cuda"),"cuda":has("--cuda"),"cpu_separation":has("--cpu-separation"),"voice_gpu":has("--voice-gpu")||has("--cuda"),"direct":has("--direct"),"verify_words":has("--verify-words")}});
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
    let edits = line::edits(&line::job(&cfg["options"]))?;
    let mut remaining = expected;
    let mut count = 0;
    let mut actors = std::collections::BTreeMap::<String, u64>::new();
    for v in sess.timeline.cues() {
        let a = v[0].as_u64().unwrap();
        let b = v[1].as_u64().unwrap();
        let end = v[3].as_u64().unwrap();
        let samples = v[4].as_u64().unwrap_or(0);
        let pos = v[8].as_u64().unwrap_or(a);
        let limit = b + v[11].as_u64().unwrap_or(0);
        let original = v[9] == "kept_original" || v[9] == "skipped";
        if original && !has("--allow-original") {
            return Err(format!(
                "Original audio kept for {a} ms. See logs/dialogue.jsonl"
            ));
        }
        if original {
            // A retained line must suppress neither the original nor the surrounding music.
            let range = v[12].as_u64().unwrap_or(a)..v[13].as_u64().unwrap_or(b);
            let mut difference = vec![0u8; (range.end - range.start) as usize * 192];
            sess.timeline.fill_stem(range.start * 48, &mut difference);
            if samples != 0 || difference.iter().any(|&n| n != 0) {
                return Err(format!("Original partly removed at {a} ms"));
            }
        }
        let marker = v[9] == "unclear_only";
        if marker && (samples != 0 || !line::narration(v[2].as_str().unwrap_or("")).is_empty()) {
            return Err(format!("Unexpected audio on unclear marker at {a} ms."));
        }
        if !original
            && !marker
            && (pos >= end
                || end > limit
                || end > dur
                || samples < 2400
                || samples.div_ceil(48) != end - pos
                || v[5].as_f64().unwrap_or(0.) < 0.005
                || !pcm[pos as usize * 96..end as usize * 96]
                    .iter()
                    .any(|&n| n != 0))
        {
            return Err(format!("No usable, complete output for cue at {a} ms."));
        }
        if !original && v[7] != line::narration(v[2].as_str().unwrap_or("")) {
            return Err(format!("Wording changed at {a} ms"));
        }
        if v[15] == true {
            if !has("--allow-gaps") {
                return Err(format!(
                    "Speech without a subtitle at {a} ms. Review the detected line."
                ));
            }
        } else if has("--subs") || !external.is_empty() {
            let index = remaining
                .iter()
                .position(|c| {
                    c.a as u64 == a
                        && (c.b as u64).min(dur) == b
                        && v[14] == c.text
                        && (c.source_language()
                            || v[2] == c.text
                            || edits[v[10].as_str().unwrap()]["text"] == v[2])
                })
                .ok_or_else(|| format!("Unexpected or repeated line at {a} ms"))?;
            let expected = remaining.remove(index);
            if !original && !marker && !expected.who.is_empty() {
                let person = v[6].as_u64().ok_or("Missing speaker assignment")?;
                if *actors.entry(expected.who).or_insert(person) != person {
                    return Err(format!("Inconsistent named speaker at {a} ms"));
                }
            }
        }
        println!(
            "{}  {}  {}  {} samples  speaker {}  spoken {}  {}",
            a, b, v[2], samples, v[6], v[7], v[9]
        );
        count += 1;
    }
    if !remaining.is_empty() {
        return Err(format!(
            "{} missing cues. First at {} ms.",
            remaining.len(),
            remaining[0].a
        ));
    }
    if pcm
        .chunks_exact(2)
        .any(|p| matches!(i16::from_le_bytes([p[0], p[1]]), i16::MIN | i16::MAX))
    {
        return Err("Saturated dub samples".into());
    }
    if has("--fixture")
        && (count != 13 || actors.len() != 2 || actors.get("AKI") == actors.get("MIN"))
    {
        return Err(format!(
            "Expected 13 dialogue cues and two named speakers. Found {count}, {actors:?}"
        ));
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
