// Exactly one child per user-initiated session. No retry transition from a terminal state.
use crate::timeline::{Block, Timeline};
use serde_json::{json, Value};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    thread,
    time::Instant,
};

enum Packet {
    Event(Value),
    Audio(Block),
    Broken(String),
}
fn decode(line: &[u8], reader: &mut impl Read) -> Result<Packet, String> {
    let body: Value =
        serde_json::from_slice(line).map_err(|_| "Could not read an engine message.")?;
    if body["event"] == "block" {
        // Only the compact timing header is JSON. Read PCM straight into
        // the buffer owned by the rolling timeline.
        let size = body["bytes"]
            .as_u64()
            .filter(|n| *n <= 20000 * 96)
            .ok_or("Invalid PCM size")? as usize;
        let mut pcm = vec![0u8; size];
        reader
            .read_exact(&mut pcm)
            .map_err(|_| "Incomplete audio from the dubbing engine.")?;
        let mut block = Block::parse(&body, pcm)?;
        let n = (block.end - block.start) * 192;
        if body["stem_bytes"].as_u64() != Some(n) {
            return Err("Mismatched vocal stem length".into());
        }
        block.stem.resize(n as usize, 0);
        reader
            .read_exact(&mut block.stem)
            .map_err(|_| "Incomplete vocal stem")?;
        Ok(Packet::Audio(block))
    } else {
        Ok(Packet::Event(body))
    }
}
struct Worker {
    child: Option<Child>,
    tx: SyncSender<Vec<u8>>,
    rx: Receiver<Packet>,
}
impl Worker {
    fn launch(config: &Value) -> Result<Self, String> {
        #[cfg(not(windows))]
        let mut cmd = Command::new(std::env::current_exe().map_err(crate::msg)?);
        #[cfg(windows)]
        let mut cmd = Command::new(crate::root().join("native/EchoEngine.exe"));
        let errors = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(crate::root().join("logs/native.log"))
            .map_err(crate::msg)?;
        cmd.current_dir(crate::root())
            .arg("--worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::from(errors));
        #[cfg(windows)]
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
        let mut child = cmd
            .spawn()
            .map_err(|e| format!("Failed to open the bundled engine. {e}"))?;
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let (tx, commands) = mpsc::sync_channel::<Vec<u8>>(2);
        let (messages, rx) = mpsc::sync_channel(8);
        thread::spawn(move || {
            for bytes in commands {
                if input
                    .write_all(&bytes)
                    .and_then(|_| input.write_all(b"\n"))
                    .and_then(|_| input.flush())
                    .is_err()
                {
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut line = Vec::with_capacity(512);
            loop {
                line.clear();
                match output
                    .by_ref()
                    .take(4 * 1024 * 1024)
                    .read_until(b'\n', &mut line)
                {
                    Ok(0) | Err(_) => break,
                    _ if line.last() != Some(&b'\n') => {
                        let _ = messages.send(Packet::Broken(
                            "Engine response too long or incomplete.".into(),
                        ));
                        break;
                    }
                    _ if !line.starts_with(b"{") => continue,
                    _ => {}
                }
                let packet = decode(&line, &mut output).unwrap_or_else(Packet::Broken);
                if messages.send(packet).is_err() {
                    break;
                }
            }
        });
        let worker = Self {
            child: Some(child),
            tx,
            rx,
        };
        worker.send(config)?;
        Ok(worker)
    }
    fn send(&self, v: &Value) -> Result<(), String> {
        self.tx
            .try_send(v.to_string().into_bytes())
            .map_err(|_| "The engine input pipe closed.".into())
    }
    fn exited(&mut self) -> String {
        match self.child.as_mut().unwrap().try_wait() {
            Ok(Some(s)) => s
                .code()
                .map(|n| format!("0x{:08X}", n as u32))
                .unwrap_or("signal".into()),
            _ => "pipe closed".into(),
        }
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            if let Ok(None) = child.try_wait() {
                // Wait outside the UI even if a driver takes a while to close.
                let _ = thread::Builder::new()
                    .name("echo-cleanup".to_owned())
                    .spawn(move || {
                        let _ = child.wait();
                    });
            }
        }
    }
}
#[derive(PartialEq, Debug, Clone, Copy)]
enum State {
    Idle,
    Starting,
    Ready,
    Busy,
    Failed,
}
pub struct Session {
    pub timeline: Timeline,

    worker: Option<Worker>,
    state: State,
    duration: u64,
    next: u64,
    stage: String,
    stage_start: Instant,
    last_sec: u64,
    deadline: u64,
    status: String,
    gpu: bool,
    voice_gpu: bool,
    started: Instant,
    log: Vec<String>,
    needs_notice: Option<Value>,
}
impl Default for Session {
    fn default() -> Self {
        Self {
            timeline: Timeline::default(),

            worker: None,
            state: State::Idle,
            duration: 0,
            next: 0,
            stage: "idle".into(),
            stage_start: Instant::now(),
            deadline: 0,
            last_sec: 0,
            status: String::new(),
            gpu: false,
            voice_gpu: false,
            started: Instant::now(),
            log: vec![],
            needs_notice: None,
        }
    }
}
impl Session {
    pub fn start(&mut self, config: &Value) {
        if self.state != State::Idle {
            return;
        }
        self.state = State::Starting;
        self.started = Instant::now();
        self.gpu = config["options"]["gpu"] == true;
        self.voice_gpu = config["options"]["voice_gpu"] == true;
        self.duration = config["options"]["duration"].as_u64().unwrap_or(0);
        self.log.push(format!(
            "Echo's Dub Lab 2.4.0 | Rust | automatic restarts 0\nGPU requested for speech={} voice={} CUDA={}",
            self.gpu, self.voice_gpu,config["options"]["cuda"]==true
        ));
        self.phase("boot", "Opening the local engine");
        let launch = || {
            if self.duration == 0 || self.duration > u32::MAX as u64 {
                return Err("Invalid video duration.".into());
            }
            Worker::launch(&config["options"])
        };
        match launch() {
            Ok(child) => {
                self.worker = Some(child);
                self.log.push("worker starts 1".into());
            }
            Err(e) => self.fail(&e, "start failure"),
        }
    }
    fn phase(&mut self, name: &str, label: &str) {
        let stage = match name {
            "boot" | "native" | "speech" | "detector" | "voice" | "translate" | "synthesize"
            | "voice_context" | "voice_decoder" | "voice_sampler" | "voice_encoder"
            | "voice_output" | "voice_text" | "download" | "validate" | "read" | "idle"
            | "device" | "ocr" | "starting" | "ready" | "prepare" => name,
            _ => "prepare",
        };
        self.status = label.to_owned();
        // Repeated Whisper probe updates must not postpone the same deadline.
        if self.stage == stage && stage == "speech" {
            return;
        }
        if self.stage != stage {
            if self.log.len() >= 30 {
                self.log.remove(1);
            }
            self.log.push(format!(
                "{:>6.1}s  {}",
                self.started.elapsed().as_secs_f32(),
                stage
            ));
        }
        self.stage = stage.into();
        self.stage_start = Instant::now();
        self.last_sec = 0;
        self.deadline = match stage {
            "boot" => 45,
            "native" => 60,
            "speech" if self.gpu => 60,
            "speech" => 90,
            "detector" => 60,
            step if step.starts_with("voice") => 150,
            "translate" => 300,
            "synthesize" => 360,
            "idle" | "ready" => 0,
            "download" | "validate" => 300,
            "read" => 120,
            _ => 90,
        };
    }
    pub fn fail(&mut self, message: &str, reason: &str) {
        if self.state == State::Failed {
            return;
        }
        crate::diagnostic::record(
            "failure",
            &format!("{} / {} / {reason} / {message}", self.stage, self.status),
        );
        self.state = State::Failed;
        self.worker.take();
        self.deadline = 0;
        self.log.push(format!(
            "{:.1}s  STOP | {} | {} | no retry",
            self.started.elapsed().as_secs_f32(),
            self.stage,
            reason
        ));
        let logs = crate::root().join("logs");
        let _ = std::fs::create_dir_all(&logs).and_then(|_| {
            std::fs::write(
                logs.join("last-error.txt"),
                format!("{message}\n\n{}", self.log.join("\n")),
            )
        });
        self.needs_notice = Some(
            json!({"event":"error","text":message,"step":self.stage,"report":self.log.join("\n")}),
        );
    }
    fn handle(&mut self, p: Packet) -> Result<Option<Value>, String> {
        match p {
            Packet::Broken(reason) => Err(reason),
            Packet::Audio(block) => {
                if self.state != State::Busy
                    || self.next != block.start
                    || block.end > self.duration
                {
                    return Err("Out-of-order audio from the dubbing engine.".into());
                }
                self.next = block.end;
                let partial = block.partial;
                self.timeline.add(block);
                self.state = if partial { State::Busy } else { State::Ready };
                self.phase(if partial { "prepare" } else { "ready" }, "Dub ready");
                Ok(Some(json!({"event":"block","partial":partial})))
            }
            Packet::Event(v) => {
                let text = v["text"].as_str().unwrap_or("");
                match v["event"].as_str().unwrap_or("") {
                    "checkpoint" => {}
                    "ready" => {
                        self.log.push(format!(
                            "Devices in use: speech={} voice={}",
                            v["device"].as_str().unwrap_or("?"),
                            v["voice"].as_str().unwrap_or("?")
                        ));
                        if self.state == State::Starting {
                            self.state = State::Ready;
                            self.phase("ready", "Ready")
                        }
                        // Device changes can also arrive during an outstanding request.
                    }
                    "status" => {
                        if let Some(name) = v["cpu_model"].as_str() {
                            self.log.push(format!("CPU / {name} / {text}"));
                        }
                        self.phase(v["stage"].as_str().unwrap_or("prepare"), text)
                    }
                    "download" => self.phase(
                        if text.contains("Downloading") {
                            "download"
                        } else {
                            "validate"
                        },
                        text,
                    ),
                    "error" => {
                        self.fail(text, text);
                        return Ok(self.needs_notice.take());
                    }
                    _ => return Err("Unknown message from the engine.".into()),
                }
                Ok(Some(v))
            }
        }
    }
    fn check_clock(&mut self) -> Option<Value> {
        if self.deadline == 0 || self.state == State::Failed {
            return None;
        }
        let sec = self.stage_start.elapsed().as_secs();
        if sec >= self.deadline {
            let note = format!("No response for {sec} seconds. Last step • {}", self.status);
            self.fail(&note, "timeout");
            return self.needs_notice.take();
        }
        if sec != self.last_sec && !matches!(self.stage.as_str(), "validate" | "download") {
            self.last_sec = sec;
            return Some(json!({"event":"elapsed","seconds":sec}));
        }
        None
    }
    pub fn poll(&mut self) -> Option<Value> {
        if let Some(n) = self.needs_notice.take() {
            return Some(n);
        }
        let result = self.worker.as_mut()?.rx.try_recv();
        match result {
            Ok(packet) => match self.handle(packet) {
                Ok(n) => n,
                Err(e) => {
                    self.fail(&e, "invalid response");
                    self.needs_notice.take()
                }
            },
            Err(TryRecvError::Empty) => self.check_clock(),
            Err(TryRecvError::Disconnected) => {
                let code = self.worker.as_mut()?.exited();
                self.fail(
                    &format!(
                        "The engine closed during this step • {} ({code})",
                        self.status
                    ),
                    &format!("exit {code}"),
                );
                self.needs_notice.take()
            }
        }
    }
    pub fn request(&mut self, pos: u64) {
        if self.state != State::Ready {
            return;
        }
        let end = self.timeline.until(pos);
        if end >= self.duration || end - pos >= 300000 {
            return;
        }
        if let Some(w) = &self.worker {
            if let Err(e) = w.send(&json!({"start":end})) {
                self.fail(&e, "request failed");
                return;
            }
            self.state = State::Busy;
            self.next = end;
            self.phase("read", "Reading the next scene");
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failure_is_terminal() {
        let mut s = Session::default();
        s.start(&json!({"options":{"duration":0}}));
        assert!(s.poll().unwrap()["event"] == "error");
        for _ in 0..1000 {
            s.start(&Value::Null);
            s.request(0);
            assert!(s.poll().is_none())
        }
        assert_eq!(s.state, State::Failed);
        assert!(s.worker.is_none());
    }
    #[test]
    fn repeated_progress_cannot_reset_whisper_timeout() {
        let mut s = Session::default();
        s.state = State::Starting;
        s.gpu = true;
        s.phase("speech", "Opening GPU");
        s.stage_start -= std::time::Duration::from_secs(61);
        s.phase("speech", "Probing hardware");
        assert_eq!(s.check_clock().unwrap()["event"], "error");
        assert!(s.check_clock().is_none());
        assert_eq!(s.state, State::Failed);
    }
}

#[test]
fn packet_bounds() {
    let mut short = &[0u8; 95][..];
    assert!(decode(
        br#"{"event":"block","start":0,"end":1,"cues":[],"bytes":96,"stem_bytes":192}"#,
        &mut short
    )
    .is_err());
    assert!(decode(
        br#"{"event":"block","start":0,"end":1,"cues":[],"bytes":999999999}"#,
        &mut short
    )
    .is_err());
    let mut bytes = &[0u8; 288][..];
    assert!(matches!(
        decode(
            br#"{"event":"block","start":0,"end":1,"cues":[],"bytes":96,"stem_bytes":192}"#,
            &mut bytes
        ),
        Ok(Packet::Audio(_))
    ));
}

// A real child closes both pipes at the voice stage. The UI must report it once
// and never infer the cause from an unrelated line written to stderr.
#[cfg(unix)]
#[test]
fn worker_exit_is_reported_once_at_correct_stage() {
    let mut s = Session::default();
    let (tx, _commands) = mpsc::sync_channel(1);
    let (events, rx) = mpsc::sync_channel(1);
    let mut child = Command::new("sh").args(["-c", "exit 17"]).spawn().unwrap();
    child.wait().unwrap();
    s.worker = Some(Worker {
        child: Some(child),
        tx,
        rx,
    });
    s.state = State::Starting;
    s.phase("voice_decoder", "Voice 2/5");
    drop(events);
    let e = s.poll().unwrap();
    assert_eq!(e["event"], "error");
    assert_eq!(e["step"], "voice_decoder");
    assert!(e["text"].as_str().unwrap().contains("0x00000011"));
    for _ in 0..1000 {
        s.start(&json!({"options":{"duration":5000}}));
        s.request(0);
        assert!(s.poll().is_none())
    }
    assert!(s.worker.is_none());
}
