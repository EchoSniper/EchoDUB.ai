use super::*;
use sha2::{Digest, Sha256};
use std::{fs, io::BufRead};
pub fn digest(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub fn job(opts: &Value) -> String {
    let meta = |p: &Value| {
        p.as_str()
            .and_then(|s| fs::metadata(s).ok())
            .map(|m| format!("{}:{:?}", m.len(), m.modified().ok()))
    };
    let id = json!([
        opts["path"],
        meta(&opts["path"]),
        opts["track"].as_u64().unwrap_or(0),
        opts["external"].as_str().unwrap_or(""),
        meta(&opts["external"]),
        opts["subtitle"].as_i64().unwrap_or(-1)
    ]);
    digest(id.to_string().as_bytes())[..20].into()
}
pub fn folder(id: &str) -> PathBuf {
    root().join("jobs").join(id)
}
pub fn save(path: &Path, data: &[u8]) -> Res<()> {
    fs::create_dir_all(path.parent().ok_or("Missing directory")?).map_err(msg)?;
    let tmp = path.with_extension(format!("{}.part", std::process::id()));
    let mut f = fs::File::create(&tmp).map_err(msg)?;
    f.write_all(data).and_then(|_| f.sync_all()).map_err(msg)?;
    drop(f);
    fs::rename(tmp, path).map_err(msg)
}
pub fn log(name: &str, v: Value) -> Res<()> {
    let dir = root().join("logs");
    fs::create_dir_all(&dir).map_err(msg)?;
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(name))
        .map_err(msg)?;
    let mut row = v.to_string();
    row.push('\n');
    f.write_all(row.as_bytes()).map_err(msg)
}
pub fn edits(job: &str) -> Res<Value> {
    let path = folder(job).join("edits.json");
    if !path.is_file() {
        return Ok(json!({}));
    }
    let v: Value = serde_json::from_slice(&fs::read(path).map_err(msg)?).map_err(msg)?;
    if !v.is_object() {
        return Err("Invalid edits file".into());
    }
    Ok(v)
}
pub fn review(key: &str, all: bool) -> Res<()> {
    if key.len() != 20 || !key.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("Select a video first.".into());
    }
    let mut records = std::collections::BTreeMap::new();
    let path = root().join("logs/dialogue.jsonl");
    if path.exists() {
        for line in io::BufReader::new(fs::File::open(path).map_err(msg)?).lines() {
            let Ok(v) = serde_json::from_str::<Value>(&line.map_err(msg)?) else {
                continue;
            };
            if v["job"] == key {
                let id = v["id"].as_str().unwrap_or_default().to_string();
                if !all && v["event"] == "dubbed" {
                    records.remove(&id);
                } else {
                    records.insert(id, v);
                }
            }
        }
    }
    let mut rows = records.into_values().collect::<Vec<_>>();
    rows.sort_by_key(|v| v["start"].as_u64());
    let mut changes = edits(key)?;
    let ask = || -> Res<String> {
        let mut s = String::new();
        io::stdin().read_line(&mut s).map_err(msg)?;
        Ok(s.trim().to_owned())
    };
    loop {
        println!(
            "\nEcho's Dub Lab | {}\n",
            if all {
                "Edit English dialogue"
            } else {
                "Flagged lines"
            }
        );
        for (i, v) in rows.iter().enumerate() {
            println!(
                "{}   {} ms   {}   {}   {}",
                i + 1,
                v["start"],
                v["translation"],
                v["reason"],
                changes[v["id"].as_str().unwrap()]
            );
        }
        if rows.is_empty() {
            println!("No matching lines for this source. Start a dub first. Press Enter to close.");
            ask()?;
            break;
        }
        println!("Select a line number. Press Enter to close.");
        let response = ask()?;
        if response.is_empty() {
            break;
        }
        let Some(row) = response
            .parse::<usize>()
            .ok()
            .and_then(|i| i.checked_sub(1))
            .and_then(|i| rows.get(i))
        else {
            continue;
        };
        let id = row["id"].as_str().unwrap();
        println!("Slot {} ms. Original {}. Translation {}\n{}\n[E]dit English    [R]etry    [S]kip and keep original    [Enter] Back",row["slot_ms"],row["source"],row["translation"],row["attempts"]);
        let command = ask()?.to_ascii_lowercase();
        let mut text = changes[id]["text"].as_str().unwrap_or_default().to_string();
        match command.as_str() {
            "e" => {
                println!("New English wording");
                text = ask()?;
                if text.trim().is_empty() || text.chars().count() > 450 {
                    println!("Use 1 to 450 characters.");
                    continue;
                }
            }
            "r" | "s" => (),
            _ => continue,
        }
        let revision = changes[id]["revision"].as_u64().unwrap_or(0) + 1;
        changes[id] =
            json!({"text":text,"skip":command=="s","revision":revision,"start":row["start"]});
        save(
            &folder(key).join("edits.json"),
            changes.to_string().as_bytes(),
        )?;
        println!("Saved. Restart the dub before this cue or run Render again to apply.");
    }
    Ok(())
}
pub struct Take {
    pub samples: Vec<f32>,
    pub spoken: String,
    pub attempts: Vec<Value>,
    pub reason: String,
    pub tempo: f64,
}
// Caption text remains immutable. Only the pronunciation copy loses the marker.
pub fn narration(text: &str) -> String {
    let text = text.replace("[unclear]", " ");
    if !text.chars().any(char::is_alphanumeric) {
        return String::new();
    }
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" ,", ",")
        .replace(" .", ".")
        .replace(" !", "!")
        .replace(" ?", "?")
}
pub fn tokens(text: &str) -> Vec<String> {
    let mut words = vec![];
    let mut current = String::new();
    for c in text.chars().chain([' ']) {
        if c.is_alphanumeric() {
            current.extend(c.to_lowercase());
        } else if c == '’' || c == '\'' {
            if !current.is_empty() {
                current.push('\'');
            }
        } else if !current.is_empty() {
            words.push(current.trim_end_matches('\'').to_string());
            current.clear();
        }
    }
    words
}
// Conservative edge trimming with margins, never trim internal pauses.
fn trim(x: &[f32]) -> &[f32] {
    // Derive the trim from the same 5 ms RMS bins used for reporting.
    // Retain consonant margins and never cut the middle of the utterance.
    let (on, off) = active(x);
    if off <= on {
        return x;
    }
    &x[(on * 48).saturating_sub(576)..((off + 14) * 48).min(x.len())]
}
pub fn render(
    words: &str,
    ms: usize,
    skip: bool,
    mut say: impl FnMut(&str, usize) -> Res<Vec<f32>>,
) -> Take {
    let mut take = Take {
        samples: vec![],
        spoken: String::new(),
        attempts: vec![],
        reason: String::new(),
        tempo: 1.,
    };
    if skip {
        take.reason = "User kept original".into();
        return take;
    }
    if ms == 0 {
        take.reason = "No speech slot".into();
        return take;
    }
    let capacity = ms * 48;
    let speech = narration(words);
    if speech.is_empty() {
        take.reason = "Unclear speech. No words sent to the voice model.".into();
        return take;
    }
    let text = speech.as_str();
    let mut best: Option<Vec<f32>> = None;
    for pass in [0, 2] {
        let mut result = say(text, pass);
        if let Ok(ref x) = result {
            if x.len() < 2400
                || voice::peak(x) < 0.002
                || !x.iter().all(|v| v.is_finite())
                || voice::looping(x)
            {
                result = Err("Empty, invalid or repeating voice".into())
            }
        }
        match result {
            Ok(x) => {
                let n = x.len();
                take.attempts.push(json!({"pass":pass,"text":text,"generated_ms":n as f64/48.,"generated_samples":n,"required_tempo":n as f64/(ms*48) as f64}));
                let candidate = trim(&x);
                if best.as_ref().is_none_or(|v| {
                    candidate.len().abs_diff(capacity) < v.len().abs_diff(capacity)
                        || v.len() * 10 > capacity * 13 && candidate.len() < v.len()
                }) {
                    best = Some(candidate.to_vec());
                }
                if candidate.len() <= capacity {
                    break;
                }
            }
            Err(why) => {
                take.attempts
                    .push(json!({"pass":pass,"text":text,"error":why}));
                take.reason = why;
            }
        }
    }
    let Some(x) = best else {
        return take;
    };
    let n = x.len();
    match media::fit_measured(x, capacity) {
        Ok((x, rate)) if x.len() >= 2400 && voice::peak(&x) >= 0.005 => {
            take.spoken = speech;
            let (on, off) = active(&x);
            let mut accepted = (x, rate);
            // A soft onset can only become measurable after normalization.
            // A single corrective fit is allowed before the unprompted word check.
            if on > 50 || off + 95 < ms {
                let clip = trim(&accepted.0);
                if clip.len() >= 9600 && clip.len() + 1920 < capacity && rate > 0.81 {
                    if let Ok((y, f)) = media::fit_measured(clip.to_vec(), capacity) {
                        let (a, b) = active(&y);
                        if (0.79999..=1.30001).contains(&(rate * f))
                            && b > a
                            && a + ms.saturating_sub(b) + 12 < on + ms.saturating_sub(off)
                            && !voice::looping(&y)
                        {
                            take.attempts.push(json!({"stage":"correct_timing","before_ms":[on,off],"after_ms":[a,b]}));
                            accepted = (y, rate * f);
                        }
                    }
                }
            }
            take.samples = accepted.0;
            take.tempo = accepted.1;
            take.reason.clear();
        }
        Ok(_) => take.reason = "Speech became silent during timing".into(),
        Err(e) => take.reason = format!("{e} Generated {n} samples for {capacity} available."),
    }
    take
}
#[test]
fn too_fast_then_next_line() {
    let gen = |n| {
        (0..n)
            .map(|i| (i as f32 * 0.022).sin() * 0.25)
            .collect::<Vec<_>>()
    };
    let t = render("It is too long.", 496, false, |_, _| Ok(gen(80640)));
    assert!(t.samples.is_empty() && t.reason.contains("tempo"));
    assert_eq!(t.attempts.len(), 2);
    assert_eq!(t.attempts[1]["text"], "It is too long.");
    let y = render("Hello!", 1200, false, |_, _| Ok(gen(36000)));
    assert!(!y.samples.is_empty() && y.samples.len() <= 1200 * 48);
    let m = render("[unclear]", 1000, false, |_, _| {
        panic!("Never pronounce the marker")
    });
    assert!(m.samples.is_empty());
    let y = render("I [unclear] do not know.", 1000, false, |t, _| {
        assert_eq!(t, "I do not know.");
        Ok(gen(48000))
    });
    assert_eq!(y.spoken, "I do not know.");
    assert_ne!(tokens("It is"), tokens("It's"));
    assert_eq!(tokens("You're here!"), tokens("you’re here."));
}

pub fn active(x: &[f32]) -> (usize, usize) {
    let threshold = (voice::peak(x) * 0.01).max(0.0002);
    let mut bins = x
        .chunks(240)
        .enumerate()
        .filter(|(_, v)| speakers::rms(v) > threshold)
        .map(|(i, _)| i);
    let Some(i) = bins.next() else { return (0, 0) };
    (
        i * 5,
        ((bins.last().unwrap_or(i) + 1) * 5).min(x.len().div_ceil(48)),
    )
}
#[test]
fn activity_edges() {
    let mut v = vec![0.; 48000];
    v[480..47040].fill(0.5);
    assert_eq!(active(&v), (10, 980));
    assert_eq!(active(&[]), (0, 0));
}

#[test]
fn timing_and_trim_share_a_clock() {
    let mut x = vec![0.0; 48000];
    x[1920..2160].fill(0.0043);
    x[9600..38400].fill(0.5);
    assert_eq!(active(&x), (200, 800));
    let cut = trim(&x);
    assert!(cut.len() >= 600 * 48 && cut.len() < 630 * 48);
    assert!(active(cut).0 <= 15);
}
