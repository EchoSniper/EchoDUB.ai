// US pronunciation guide for KittenTTS 0.8. Use the complete utterance only
// when every word has a pronunciation. Unknown words go to MOSS as a whole.
use super::{
    ort::{names, Graph, Input},
    *,
};
use std::collections::HashMap;
const SYMBOLS:&str="$;:,.!?¡¿—…\"«»\"\" ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyzɑɐɒæɓʙβɔɕçɗɖðʤəɘɚɛɜɝɞɟʄɡɠɢʛɦɧħɥʜɨɪʝɭɬɫɮʟɱɯɰŋɳɲɴøɵɸθœɶʘɹɺɾɻʀʁɽʂʃʈʧʉʊʋⱱʌɣɤʍχʎʏʑʐʒʔʡʕʢǀǁǂǃˈˌːˑʼʴʰʱʲʷˠˤ˞↓↑→↗↘'̩'ᵻ";
pub struct American {
    graph: Graph,
    voices: Vec<u8>,
    lexicon: HashMap<&'static str, &'static str>,
}
fn lexicon() -> HashMap<&'static str, &'static str> {
    include_str!("../assets/cmudict.dict")
        .lines()
        .filter_map(|l| l.split('#').next()?.trim().split_once(' '))
        .collect()
}
fn phones(word: &str) -> Option<String> {
    let mut s = String::new();
    for unit in word.split_whitespace() {
        if unit.ends_with('1') {
            s.push('ˈ')
        } else if unit.ends_with('2') {
            s.push('ˌ')
        }
        s.push_str(match unit.trim_end_matches(['0', '1', '2']) {
            "AA" => "ɑː",
            "AE" => "æ",
            "AH" if unit.ends_with('0') => "ə",
            "AH" => "ʌ",
            "AO" => "ɔː",
            "AW" => "aʊ",
            "AY" => "aɪ",
            "B" => "b",
            "CH" => "tʃ",
            "D" => "d",
            "DH" => "ð",
            "EH" => "ɛ",
            "ER" if unit.ends_with('0') => "ɚ",
            "ER" => "ɜː",
            "EY" => "eɪ",
            "F" => "f",
            "G" => "ɡ",
            "HH" => "h",
            "IH" => "ɪ",
            "IY" => "iː",
            "JH" => "dʒ",
            "K" => "k",
            "L" => "l",
            "M" => "m",
            "N" => "n",
            "NG" => "ŋ",
            "OW" => "oʊ",
            "OY" => "ɔɪ",
            "P" => "p",
            "R" => "ɹ",
            "S" => "s",
            "SH" => "ʃ",
            "T" => "t",
            "TH" => "θ",
            "UH" => "ʊ",
            "UW" => "uː",
            "V" => "v",
            "W" => "w",
            "Y" => "j",
            "Z" => "z",
            "ZH" => "ʒ",
            _ => return None,
        });
    }
    Some(s)
}
fn tokenize(dict: &HashMap<&str, &str>, text: &str) -> Option<Vec<i64>> {
    let mut word = String::new();
    let mut parts = vec![];
    for ch in text.to_lowercase().replace('’', "'").chars().chain([' ']) {
        if ch.is_ascii_alphabetic() || ch == '\'' {
            word.push(ch);
            continue;
        }
        if !word.is_empty() {
            let v = match word.as_str() {
                "a" => "ə".into(),
                "the" => "ðə".into(),
                "to" => "tə".into(),
                "and" => "ænd".into(),
                _ => phones(dict.get(word.as_str())?)?,
            };
            word.clear();
            parts.push(v);
        }
        if ";:,.!?—…".contains(ch) {
            parts.push(ch.to_string())
        } else if !ch.is_whitespace() && !matches!(ch, '-' | '"' | '“' | '”') {
            return None;
        }
    }
    let mut tokens = vec![0];
    for ch in parts.join(" ").chars() {
        tokens.push(
            SYMBOLS
                .chars()
                .enumerate()
                .filter(|(_, v)| *v == ch)
                .last()?
                .0 as i64,
        );
    }
    tokens.extend([10, 0]);
    (tokens.len() > 3 && tokens.len() <= 360).then_some(tokens)
}
impl American {
    pub fn open(rt: &std::rc::Rc<ort::Runtime>, models: &Path, gpu: bool) -> Res<Self> {
        let graph = rt.graph(
            &models.join("kitten_tts_nano_v0_8.onnx"),
            2,
            gpu,
            names(&["input_ids", "style", "speed"]),
            names(&["waveform"]),
        )?;
        let voices = std::fs::read(models.join("voices.npz")).map_err(msg)?;
        Ok(Self {
            graph,
            voices,
            lexicon: lexicon(),
        })
    }
    pub fn accelerated(&self) -> bool {
        self.graph.accelerated()
    }
    pub fn say(&self, text: &str, pitch: f32, retry: bool) -> Res<Option<Vec<f32>>> {
        self.at_rate(text, pitch, if retry { 0.93 } else { 0.84 })
    }
    pub fn at_rate(&self, text: &str, pitch: f32, rate: f32) -> Res<Option<Vec<f32>>> {
        let Some(ids) = tokenize(&self.lexicon, text) else {
            return Ok(None);
        };
        // Pinned, hash-checked ZIP_STORED .npy arrays: 400 x 256 f32,
        // 68-byte ZIP local header and 128-byte NumPy header per voice.
        let index = if pitch >= 170. { 3 } else { 2 };
        let base = 409796 * index + 196 + text.chars().count().min(399) * 1024;
        let style = media::floats(
            self.voices
                .get(base..base + 1024)
                .ok_or("Invalid guide style data")?,
        );
        let out = self.graph.run(&[
            Input::long(&ids, &[1, ids.len()]),
            Input::f(&style, &[1, 256]),
            Input::f(&[rate.clamp(0.48, 1.06)], &[1]),
        ])?;
        let audio = out.float(0)?;
        if audio.iter().any(|x| !x.is_finite()) {
            return Err("Invalid guide samples".into());
        }
        let threshold = (voice::peak(audio) * 0.007).max(0.0002);
        let first = audio
            .iter()
            .position(|v| v.abs() > threshold)
            .ok_or("Silent guide")?;
        let last = audio.iter().rposition(|v| v.abs() > threshold).unwrap();
        Ok(Some(tone::resample(
            &audio[first.saturating_sub(720)..(last + 1300).min(audio.len())],
            2.,
        )))
    }
}
#[test]
fn american_phonemes() {
    let dict = lexicon();
    assert_eq!(phones(dict["hey"]).unwrap(), "hˈeɪ");
    assert!(tokenize(&dict, "Shall we go for a walk?").is_some());
    assert!(tokenize(&dict, "It's a nice day.").is_some());
    assert!(tokenize(&dict, "Send 24.").is_none());
}
