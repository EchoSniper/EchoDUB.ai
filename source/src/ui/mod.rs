mod audio;
mod draw;
use super::*;
use audio::Sound;
use std::{
    cell::RefCell,
    mem::{size_of, zeroed},
    os::windows::ffi::OsStringExt,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver},
    thread,
    time::Instant,
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{
        Diagnostics::Debug::*, JobObjects::*, LibraryLoader::GetModuleHandleW,
        Threading::GetCurrentProcess,
    },
    UI::{
        Controls::Dialogs::*,
        Shell::{DragAcceptFiles, DragFinish, DragQueryFileW},
        WindowsAndMessaging::*,
    },
};
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn note(w: HWND, body: &str, title: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(w, wide(body).as_ptr(), wide(title).as_ptr(), flags) }
}
pub fn fatal(e: &str) {
    note(null_mut(), e, "Echo's Dub Lab", MB_ICONERROR);
}
pub fn init() {
    unsafe {
        SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX | SEM_NOOPENFILEERRORBOX);
        // An unshared handle is held by the OS for the lifetime of this process.
        // Descendants such as FFmpeg also stop on an unexpected parent exit.
        let job = CreateJobObjectW(null(), null());
        if !job.is_null() {
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            if SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            ) == 0
                || AssignProcessToJobObject(job, GetCurrentProcess()) == 0
            {
                CloseHandle(job);
            }
        }
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Act {
    Open,
    Files,
    VoiceMode,
    Tools,
    Check,
    Help,
    Japanese,
    Korean,
    Play,
    Back,
    Forward,
    Seek,
    Volume,
    Mix,
    Background,
    DubLevel,
    Captions,
    Full,
    Audio,
    Language,
    Source,
    Device,
    Dub,
    Details,
}
struct Zone(RECT, Act);
struct App {
    w: HWND,
    icon: HICON,
    zones: Vec<Zone>,
    hover: Option<Act>,
    surface: draw::Surface,
    info: Option<media::Info>,
    loading: Option<Receiver<Res<media::Info>>>,
    pipes: Option<media::Playback>,
    sound: Option<Sound>,
    playing: bool,
    position: usize,
    waiting: bool,
    volume: f64,
    mix: f64,
    bg: f64,
    dublevel: f64,
    cc: bool,
    direct: bool,
    check_live: bool,
    language: usize,
    track: usize,
    sub: i64,
    external: String,
    device: usize,
    quality: usize,
    dub: Option<session::Session>,
    phase: String,
    devices: String,
    cpu_models: Vec<String>,
    details: String,
    elapsed: u64,
    full: Option<WINDOWPLACEMENT>,
    last_move: Instant,
    last_draw: Instant,
    dirty: bool,
}
const LANG: [&str; 3] = ["Auto detect", "Japanese", "Korean"];
const DEV: [&str; 6] = [
    "CPU only",
    "GPU translation",
    "GPU voice",
    "GPU both",
    "NVIDIA CUDA",
    "CUDA + CPU split",
];
fn clock(ms: usize) -> String {
    let t = ms / 1000;
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{:02}:{:02}", t / 60, t % 60)
    }
}
fn pref_path() -> Option<PathBuf> {
    Some(root().join("settings.json"))
}
impl App {
    fn new(w: HWND, icon: HICON) -> Self {
        let pref: Value = pref_path()
            .and_then(|p| std::fs::read(p).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        Self {
            w,
            icon,
            zones: vec![],
            hover: None,
            surface: draw::Surface::default(),
            info: None,
            loading: None,
            pipes: None,
            sound: None,
            playing: false,
            position: 0,
            waiting: false,
            volume: pref["volume"].as_f64().unwrap_or(0.85).clamp(0., 1.),
            mix: pref["mix"].as_f64().unwrap_or(0.).clamp(0., 1.),
            bg: pref["bg"].as_f64().unwrap_or(1.).clamp(0., 1.),
            dublevel: pref["dublevel"].as_f64().unwrap_or(1.).clamp(0., 1.),
            cc: pref["cc"] != false,
            direct: pref["direct"] == true,
            check_live: pref["check_live"] != false,
            language: 0,
            track: 0,
            sub: -1,
            external: String::new(),
            quality: pref["quality"]
                .as_u64()
                .unwrap_or(if models::dir().join(models::ASR[1]).is_file() {
                    1
                } else {
                    0
                })
                .min(2) as usize,
            device: pref["device"]
                .as_u64()
                .unwrap_or(if cuda::ready() { 4 } else { 0 })
                .min(5) as usize,
            dub: None,
            phase: "Open a video to get started".into(),
            devices: String::new(),
            cpu_models: vec![],
            details: String::new(),
            elapsed: 0,
            full: None,
            last_move: Instant::now(),
            last_draw: Instant::now(),
            dirty: true,
        }
    }
    fn save(&self) {
        if let Some(p) = pref_path() {
            let _ = std::fs::create_dir_all(p.parent().unwrap());
            let _ = std::fs::write(
                p,
                json!({"quality":self.quality,"device":self.device,"volume":self.volume,"mix":self.mix,"bg":self.bg,"dublevel":self.dublevel,"cc":self.cc,"check_live":self.check_live,"direct":self.direct})
                    .to_string(),
            );
        }
    }
    fn dur(&self) -> usize {
        self.info.as_ref().map(|i| i.duration).unwrap_or(0)
    }
    fn ahead(&self) -> usize {
        self.dub
            .as_ref()
            .map(|s| s.timeline.until(self.position as u64) as usize - self.position)
            .unwrap_or(0)
    }
    fn stop_dub(&mut self) {
        self.dub = None;
        self.waiting = false;
        self.devices.clear();
        self.cpu_models.clear();
        self.elapsed = 0;
        self.phase = "Original audio".into()
    }
    fn open(&mut self, p: PathBuf) {
        self.stop_dub();
        self.info = None;
        self.playing = false;
        self.sound = None;
        self.pipes = None;
        self.track = 0;
        self.position = 0;
        self.sub = -1;
        self.external.clear();
        self.details.clear();
        self.language = 0;
        let (tx, rx) = mpsc::channel();
        self.loading = Some(rx);
        self.phase = "Opening video…".into();
        self.dirty = true;
        thread::spawn(move || {
            let _ = tx.send(media::probe(&p));
        });
    }
    fn seek(&mut self, pos: usize) -> Res<()> {
        let Some(info) = &self.info else {
            return Ok(());
        };
        self.sound = None;
        self.pipes = None;
        self.position = pos.min(info.duration.saturating_sub(120));
        self.pipes = Some(media::Playback::new(info, self.track, self.position)?);
        self.waiting = self.dub.is_some();
        self.dirty = true;
        Ok(())
    }
    fn play(&mut self) -> Res<()> {
        if self.info.is_none() {
            return Ok(());
        }
        if self.position >= self.dur() {
            self.seek(0)?
        }
        if self.pipes.is_none() {
            self.seek(self.position)?
        }
        self.playing = !self.playing;
        if let Some(s) = &mut self.sound {
            s.pause(!self.playing || self.waiting)
        }
        Ok(())
    }
    fn options(&self) -> Res<Value> {
        let info = self.info.as_ref().ok_or("Open a video first.")?;
        Ok(
            json!({"quality":self.quality,"duration":info.duration,"path":info.path,"language":(["auto","ja","ko"][self.language]),"track":self.track,"subtitle":self.sub,"direct":self.direct,"external":self.external,"gpu":self.device>=4||self.device&1!=0,"voice_gpu":self.device>=4||self.device&2!=0,"cuda":self.device>=4,"cpu_separation":self.device==5,"levels":[self.bg,self.mix,self.dublevel]}),
        )
    }
    fn console(&self, mode: &str) -> Command {
        use std::os::windows::process::CommandExt;
        let mut cmd = Command::new(root().join("native/EchoEngine.exe"));
        cmd.current_dir(root()).arg(mode).creation_flags(0x10);
        cmd
    }
    fn tools(&mut self) -> Res<()> {
        let Some(action) = menu(
            self.w,
            &[
                "Review flagged lines…".into(),
                "Render / resume with word checks…".into(),
                "Cancel render after last checkpoint".into(),
                "Open output folder".into(),
                "Open diagnostic logs".into(),
                "Edit any English line…".into(),
                "Open timing and word report".into(),
                "Quick render without word checks…".into(),
                "Open finished audio checks".into(),
                "Open unclear timestamps".into(),
                "Open final mix transcript".into(),
            ],
            usize::MAX,
        ) else {
            return Ok(());
        };
        if action == 4 {
            command(
                PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default())
                    .join("explorer.exe"),
            )
            .arg(root().join("logs"))
            .spawn()
            .map_err(msg)?;
            return Ok(());
        }
        let options = self.options()?;
        let key = line::job(&options);
        let dir = line::folder(&key);
        std::fs::create_dir_all(&dir).map_err(msg)?;
        match action {
            0 | 5 => {
                self.console(if action == 0 { "--review" } else { "--edit" })
                    .arg(key)
                    .spawn()
                    .map_err(msg)?;
            }
            6 | 8 | 9 | 10 => {
                let path = dir.join(match action {
                    8 => "Check.txt",
                    9 => "Unclear.txt",
                    10 => "Mix-check.tsv",
                    _ => "Review.tsv",
                });
                if !path.is_file() {
                    return Err("Render this video to create its timing and word report.".into());
                }
                command(
                    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default())
                        .join("System32/notepad.exe"),
                )
                .arg(path)
                .spawn()
                .map_err(msg)?;
            }
            1 | 7 => {
                let mut options = options;
                options["verify_words"] = json!(action == 1);
                if self.dub.is_some() {
                    return Err("Stop the live dub before rendering.".into());
                }
                if self.playing {
                    self.play()?;
                }
                let path = dir.join("render.json");
                line::save(&path, options.to_string().as_bytes())?;
                self.console("--render")
                    .arg(path)
                    .arg("--console")
                    .spawn()
                    .map_err(msg)?;
            }
            2 => {
                line::save(&dir.join("cancel"), b"stop")?;
            }
            3 => {
                command(
                    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default())
                        .join("explorer.exe"),
                )
                .arg(dir)
                .spawn()
                .map_err(msg)?;
            }
            _ => {}
        }
        Ok(())
    }
    fn toggle_dub(&mut self) -> Res<()> {
        if self.dub.is_some() {
            self.stop_dub();
            return self.seek(self.position);
        }
        if self.info.is_none() {
            if let Some(p) = choose(self.w, false) {
                self.open(p)
            }
            return Ok(());
        }
        let p = if self.position >= self.dur() {
            0
        } else {
            self.position
        };
        self.seek(p)?;
        let mut live = self.options()?;
        live["verify_words"] = json!(self.check_live);
        let cfg = json!({"options":live});
        let mut session = session::Session::default();
        self.phase = "Starting local engine".into();
        self.devices.clear();
        self.cpu_models.clear();
        self.details.clear();
        self.elapsed = 0;
        session.start(&cfg);
        self.dub = Some(session);
        self.playing = true;
        self.waiting = true;
        Ok(())
    }
    fn engine(&mut self) {
        let Some(session) = self.dub.as_mut() else {
            return;
        };
        while let Some(v) = session.poll() {
            self.dirty = true;
            let text = v["text"].as_str().unwrap_or("");
            if v["event"] != "elapsed" {
                self.elapsed = 0
            }
            match v["event"].as_str().unwrap_or("") {
                "download" => {
                    let total = v["total"].as_u64().unwrap_or(1).max(1);
                    let n = v["done"].as_u64().unwrap_or(0);
                    self.phase = format!(
                        "{text}  ·  {:.1}%  ·  {} / {} MB",
                        n as f64 * 100. / total as f64,
                        n / 1000000,
                        total / 1000000
                    );
                }
                "status" => {
                    self.phase = text.into();
                    if let Some(name) = v["cpu_model"].as_str() {
                        if !self.cpu_models.iter().any(|s| s == name) {
                            self.cpu_models.push(name.to_string());
                        }
                    }
                }
                "ready" => {
                    self.devices = format!(
                        "Translation  {}     ·     Voice  {}",
                        v["device"].as_str().unwrap_or("?"),
                        v["voice"].as_str().unwrap_or("?")
                    );
                    self.phase = "Ready".into()
                }
                "elapsed" => self.elapsed = v["seconds"].as_u64().unwrap_or(0),
                "block" => self.phase = "English dub ready".into(),
                "error" => {
                    self.details = format!("{}\n\n{}", text, v["report"].as_str().unwrap_or(""));
                    self.stop_dub();
                    self.playing = false;
                    if let Some(s) = self.sound.as_mut() {
                        s.pause(true)
                    }
                    let _ = self.seek(self.position);
                    self.phase = "Dub stopped. See details or play the original audio.".into();
                    return;
                }
                _ => (),
            }
        }
        session.request(self.position as u64)
    }
    fn tick(&mut self) -> Res<()> {
        if let Some(rx) = &self.loading {
            match rx.try_recv() {
                Ok(result) => {
                    self.loading = None;
                    let info = result?;
                    if let Some(i) = info
                        .audio
                        .iter()
                        .position(|s| s.contains("JPN") || s.contains("KOR"))
                    {
                        self.track = i
                    }
                    self.language = language_for(&info.audio[self.track]);
                    (self.sub, self.external) = media::preferred(&info);
                    self.info = Some(info);
                    self.phase = "Original audio".into();
                    self.seek(0)?;
                    self.playing = true;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.loading = None;
                    return Err("Could not inspect this file.".into());
                }
                _ => {}
            }
        }
        self.engine();
        let dur = self.dur();
        let Some(p) = &mut self.pipes else {
            return Ok(());
        };
        if let Some(s) = &mut self.sound {
            self.position = self
                .position
                .max((p.base + s.position(&p.audio)).min(p.submitted));
            if p.submitted >= dur && s.empty() {
                self.position = dur;
                self.playing = false;
                self.waiting = false;
                self.dirty = true;
                self.sound = None;
                return Ok(());
            }
        }
        self.dirty |= p.picture(self.position)?;
        if !self.playing || p.image.is_empty() {
            return Ok(());
        }
        if self.sound.is_none() {
            self.sound = Some(Sound::open()?)
        }
        let s = self.sound.as_mut().unwrap();
        let t = self.dub.as_ref().map(|d| &d.timeline);
        if self.waiting && t.is_some_and(|t| !t.primed(self.position as u64, dur as u64)) {
            s.pause(true);
            return Ok(());
        }
        while s.room() && !p.behind(self.position) {
            let before = p.submitted;
            let Some(buf) = p.mix(t, dur, self.volume, [self.bg, self.mix, self.dublevel])? else {
                break;
            };
            s.push(buf, p.submitted - before)?;
        }
        let waiting = s.empty() && p.submitted < dur;
        self.dirty |= self.waiting != waiting;
        self.waiting = waiting;
        s.pause(waiting);
        Ok(())
    }
    fn error(&mut self, e: String) {
        self.playing = false;
        self.stop_dub();
        self.pipes = None;
        self.sound = None;
        self.phase = "Playback stopped. See details.".into();
        self.details = e;
        self.dirty = true
    }
}
fn language_for(s: &str) -> usize {
    if s.contains("JPN") || s.contains(" JA ") {
        1
    } else if s.contains("KOR") || s.contains(" KO ") {
        2
    } else {
        0
    }
}
fn choose(owner: HWND, subs: bool) -> Option<PathBuf> {
    unsafe {
        let filter = wide(if subs {
            "Subtitles\0*.srt;*.vtt;*.ass;*.ssa\0All files\0*.*\0"
        } else {
            "Video files\0*.mkv;*.mp4;*.m4v;*.ts;*.avi;*.webm;*.mov;*.wmv;*.flv;*.mpg;*.mpeg;*.m2ts\0All files\0*.*\0"
        });
        let mut path = vec![0u16; 32768];
        let mut d: OPENFILENAMEW = zeroed();
        d.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        d.hwndOwner = owner;
        d.lpstrFilter = filter.as_ptr();
        d.lpstrFile = path.as_mut_ptr();
        d.nMaxFile = path.len() as u32;
        d.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER;
        if GetOpenFileNameW(&mut d) == 0 {
            return None;
        }
        let n = path.iter().position(|v| *v == 0)?;
        Some(std::ffi::OsString::from_wide(&path[..n]).into())
    }
}
fn menu(owner: HWND, items: &[String], current: usize) -> Option<usize> {
    unsafe {
        let m = CreatePopupMenu();
        for (i, s) in items.iter().enumerate() {
            AppendMenuW(
                m,
                if i == current { MF_CHECKED } else { MF_STRING },
                i + 1,
                wide(&s.replace('&', "&&")).as_ptr(),
            );
        }
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        let out = TrackPopupMenu(
            m,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            owner,
            null(),
        );
        DestroyMenu(m);
        (out as usize).checked_sub(1)
    }
}
impl App {
    fn files(&mut self) -> Res<()> {
        let d = models::dir();
        let (model, parts) = models::size(&d);
        let items = [
            format!("Show location    ·    {} MB saved", model / 1000000),
            format!("Clear incomplete downloads    ·    {} MB", parts / 1000000),
            "Remove downloaded AI files…".to_owned(),
            "Speech translation  ·  Whisper Small  ·  faster".to_owned(),
            "Speech translation  ·  Whisper Medium  ·  recommended".to_owned(),
            "Speech translation  ·  Large V3  ·  optional".to_owned(),
        ];
        let Some(action) = menu(self.w, &items, self.quality + 3) else {
            return Ok(());
        };
        if action == 0 {
            note(self.w,&format!("{}\n\nThe AI files stay here for offline use. Playback uses memory. Exports and OCR files stay under jobs. Old unfinished model downloads are cleared after seven days.",d.display()),"AI files",MB_OK|MB_ICONINFORMATION);
            if d.is_dir() {
                let _ = command(
                    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()))
                        .join("explorer.exe"),
                )
                .arg(d)
                .spawn();
            }
            return Ok(());
        }
        if self.dub.is_some() {
            note(
                self.w,
                "Stop the dub before changing models.",
                "AI files",
                MB_OK,
            );
            return Ok(());
        }
        if action >= 3 {
            let id = action - 3;
            if id >= models::ASR.len() {
                return Ok(());
            }
            if !d.join(models::ASR[id]).is_file() {
                note(
                    self.w,
                    if id == 2 {
                        "Large V3 is optional. Run Setup.cmd --large to install it while online."
                    } else {
                        "Run Setup.cmd to install the selected translation model."
                    },
                    "AI files",
                    MB_OK | MB_ICONINFORMATION,
                );
                return Ok(());
            }
            self.quality = id;
            self.save();
            return Ok(());
        }
        let all = action == 2;
        let prompt = if all {
            "Remove the downloaded AI files? Run Setup.cmd again before dubbing."
        } else {
            "Delete incomplete downloads? Any interrupted file will start over."
        };
        if note(
            self.w,
            &format!("{prompt}\n\n{}", d.display()),
            "AI files",
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
        ) == IDYES
        {
            match models::clear(&d, all, false) {
                Ok(n) => {
                    note(
                        self.w,
                        &format!("Removed {} MB.", n / 1000000),
                        "AI files",
                        MB_OK,
                    );
                }
                Err(e) => {
                    note(self.w, &e, "Could not finish cleanup", MB_ICONERROR);
                }
            }
        }
        Ok(())
    }
    fn fullscreen(&mut self) {
        unsafe {
            let w = self.w;
            if let Some(place) = self.full.take() {
                SetWindowLongW(w, GWL_STYLE, (WS_OVERLAPPEDWINDOW | WS_VISIBLE) as i32);
                SetWindowPlacement(w, &place);
                SetWindowPos(
                    w,
                    null_mut(),
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
                );
            } else {
                let mut place: WINDOWPLACEMENT = zeroed();
                place.length = size_of::<WINDOWPLACEMENT>() as u32;
                let mut mon: MONITORINFO = zeroed();
                mon.cbSize = size_of::<MONITORINFO>() as u32;
                if GetWindowPlacement(w, &mut place) != 0
                    && GetMonitorInfoW(MonitorFromWindow(w, MONITOR_DEFAULTTONEAREST), &mut mon)
                        != 0
                {
                    let r = mon.rcMonitor;
                    self.full = Some(place);
                    SetWindowLongW(w, GWL_STYLE, (WS_POPUP | WS_VISIBLE) as i32);
                    SetWindowPos(
                        w,
                        HWND_TOP,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_FRAMECHANGED,
                    );
                }
            }
            self.last_move = Instant::now();
            self.dirty = true;
        }
    }
    fn hide(&self) -> bool {
        self.full.is_some()
            && self.playing
            && !self.waiting
            && self.last_move.elapsed().as_millis() > 2500
    }
    fn hit(&self, x: i32, y: i32) -> Option<&Zone> {
        self.zones
            .iter()
            .rev()
            .find(|z| x >= z.0.left && x < z.0.right && y >= z.0.top && y < z.0.bottom)
    }
    fn act(&mut self, a: Act, f: f64) -> Res<()> {
        use Act::*;
        self.dirty = true;
        self.last_move = Instant::now();
        if self.dub.is_some() && matches!(a, Device | Audio | Language | Source | VoiceMode) {
            note(
                self.w,
                "Click Stop dub before changing voices, languages or devices.",
                "Echo's Dub Lab",
                MB_OK,
            );
            return Ok(());
        }
        match a {
            Open => {
                if let Some(p) = choose(self.w, false) {
                    self.open(p)
                }
            }
            Japanese => self.open(root().join("samples/Japanese.mkv")),
            Korean => self.open(root().join("samples/Korean.mkv")),
            Files => self.files()?,
            Tools => self.tools()?,
            Check => {
                if self.dub.is_some() {
                    return Err("Stop the dub before running System check.".into());
                }
                let mut cmd = self.console("--system-check");
                match self.device {
                    4 | 5 => {
                        cmd.arg("--cuda");
                        if self.device == 5 {
                            cmd.arg("--cpu-separation");
                        }
                    }
                    3 => {
                        cmd.args(["--gpu", "--voice-gpu"]);
                    }
                    2 => {
                        cmd.arg("--voice-gpu");
                    }
                    1 => {
                        cmd.arg("--gpu");
                    }
                    _ => {}
                }
                if self.quality > 0 {
                    cmd.arg(if self.quality == 1 {
                        "--medium"
                    } else {
                        "--large"
                    });
                }
                cmd.arg("--console").spawn().map_err(msg)?;
            }
            VoiceMode => {
                if let Some(i) = menu(
                    self.w,
                    &[
                        "English first  ·  transfer tone".into(),
                        "Direct match  ·  original accent may carry over".into(),
                        if self.check_live {
                            "Live word checks  ·  On  ·  click to turn off".into()
                        } else {
                            "Live word checks  ·  Off  ·  click to turn on".into()
                        },
                    ],
                    usize::from(self.direct),
                ) {
                    if i == 2 {
                        self.check_live = !self.check_live;
                    } else {
                        self.direct = i == 1;
                    }
                    self.save()
                }
            }
            Help => {
                note(self.w,"Run Setup.cmd once. Open a local file, choose the audio track and language, then start the English dub. English subtitles lock the wording. Missing speech is checked against the soundtrack. The voice menu controls live word checks. They take extra time. Checked exports always run them.\n\nMaster controls overall level. BG is the background. Original controls source voices under the dub. Dub controls English speech.\n\nSelect NVIDIA CUDA after Setup for GPU acceleration. System check tests your selection. Choose NVIDIA CUDA with CPU separation to bypass cuDNN for Spleeter only. If a model switches, the playback bar lists CPU stages.\n\nEnglish source selects a subtitle track, on-screen English OCR or a subtitle file. Review / render checks each English take and the finished stereo mix. Quick render skips word checks. Check.txt lists warnings. Unclear.txt lists timestamps. English.srt follows the voice. Keep the player open during export.\n\nSpace   Play or pause\nLeft / Right   Seek 10 seconds\nUp / Down   Volume\nO   Open video\nD   Start or stop dub\nC   English captions\nF   Full screen\nEsc   Leave full screen\n\nEcho's Dub Lab 2.4.0   ·   Rust   ·   GPL v3","Player help",MB_OK);
            }
            Details => {
                note(
                    self.w,
                    &self.details,
                    "Echo's Dub Lab diagnostics",
                    MB_OK | MB_ICONINFORMATION,
                );
            }
            Play => self.play()?,
            Back => self.seek(self.position.saturating_sub(10000))?,
            Forward => self.seek(self.position + 10000)?,
            Seek => self.seek((self.dur() as f64 * f) as usize)?,
            Volume => self.volume = f.clamp(0., 1.),
            Background => self.bg = f.clamp(0., 1.),
            DubLevel => self.dublevel = f.clamp(0., 1.),
            Mix => self.mix = f.clamp(0., 1.),
            Captions => self.cc = !self.cc,
            Full => self.fullscreen(),
            Dub => self.toggle_dub()?,
            Device => {
                if let Some(i) = menu(
                    self.w,
                    &[
                        "CPU only".into(),
                        "GPU translation  ·  CPU voice".into(),
                        "CPU translation  ·  GPU voice".into(),
                        "Vulkan translation  ·  DirectML voice".into(),
                        "NVIDIA CUDA  ·  automatic plan recovery".into(),
                        "NVIDIA CUDA  ·  CPU separation".into(),
                    ],
                    self.device,
                ) {
                    self.device = i;
                    self.save()
                }
            }
            Language => {
                if let Some(i) = menu(self.w, &LANG.map(String::from), self.language) {
                    self.language = i
                }
            }
            Audio => {
                if let Some(info) = &self.info {
                    if let Some(i) = menu(self.w, &info.audio, self.track) {
                        self.track = i;
                        self.language = language_for(&info.audio[i]);
                        self.seek(self.position)?
                    }
                }
            }
            Source => {
                if let Some(info) = &self.info {
                    let mut opts = vec![String::from("Translate speech")];
                    opts.extend(
                        info.subtitles
                            .iter()
                            .map(|(_, s)| format!("Use text  ·  {s}")),
                    );
                    opts.push("Read on-screen English (OCR)…".into());
                    opts.push("Open a subtitle file…".into());
                    let active = if !self.external.is_empty() {
                        opts.len() - 1
                    } else if self.sub == -2 {
                        opts.len() - 2
                    } else {
                        info.subtitles
                            .iter()
                            .position(|(i, _)| *i as i64 == self.sub)
                            .map(|i| i + 1)
                            .unwrap_or(0)
                    };
                    if let Some(i) = menu(self.w, &opts, active) {
                        if i + 1 == opts.len() {
                            if let Some(p) = choose(self.w, true) {
                                self.external = p.to_string_lossy().into_owned();
                                self.sub = -1
                            }
                        } else {
                            self.external.clear();
                            self.sub = if i + 2 == opts.len() {
                                -2
                            } else if i == 0 {
                                -1
                            } else {
                                info.subtitles[i - 1].0 as i64
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
    fn dispatch(&mut self, m: u32, k: usize, l: isize) -> Option<isize> {
        let x = l as i16 as i32;
        let y = (l >> 16) as i16 as i32;
        let mut action = None;
        match m {
            WM_PAINT => {
                self.paint();
                return Some(0);
            }
            WM_ERASEBKGND => return Some(1),
            WM_SIZE => {
                self.dirty = true;
            }
            WM_TIMER => {
                if let Err(e) = self.tick() {
                    self.error(e)
                }
                if self.full.is_some() && self.zones.len() > 1 && self.hide() {
                    self.dirty = true
                }
                if self.dirty
                    || ((self.playing || self.dub.is_some())
                        && self.last_draw.elapsed().as_millis() >= 240)
                {
                    unsafe {
                        InvalidateRect(self.w, null(), 0);
                    }
                }
                return Some(0);
            }
            WM_DROPFILES => unsafe {
                let drop = k as _;
                let mut buf = vec![0u16; 32768];
                let n = DragQueryFileW(drop, 0, buf.as_mut_ptr(), 32768) as usize;
                DragFinish(drop);
                if n > 0 && n < buf.len() {
                    self.open(std::ffi::OsString::from_wide(&buf[..n]).into());
                }
            },
            WM_MOUSEMOVE => {
                let old = self.hover;
                let hidden = self.hide();
                self.last_move = Instant::now();
                self.hover = self.hit(x, y).map(|z| z.1);
                self.dirty |= self.hover != old || hidden;
                if k & 1 != 0 {
                    if let Some(Zone(
                        r,
                        a @ (Act::Volume | Act::Mix | Act::Background | Act::DubLevel),
                    )) = self.hit(x, y)
                    {
                        action = Some((*a, (x - r.left) as f64 / (r.right - r.left).max(1) as f64))
                    }
                }
            }
            WM_SETCURSOR if (l & 65535) == 1 => unsafe {
                SetCursor(LoadCursorW(
                    null_mut(),
                    if self.hide() {
                        IDC_ARROW
                    } else if self.hover.is_some() {
                        IDC_HAND
                    } else {
                        IDC_ARROW
                    },
                ));
                return Some(1);
            },
            WM_LBUTTONDOWN => {
                if let Some(Zone(r, a)) = self.hit(x, y) {
                    action = Some((*a, (x - r.left) as f64 / (r.right - r.left).max(1) as f64))
                }
            }
            WM_LBUTTONDBLCLK => {
                if self.hit(x, y).is_some_and(|z| z.1 == Act::Play) {
                    action = Some((Act::Full, 0.))
                }
            }
            WM_KEYDOWN => {
                if (l & (1 << 30)) == 0 || (37..=40).contains(&k) {
                    action = match k {
                        32 => Some((Act::Play, 0.)),
                        37 => Some((Act::Back, 0.)),
                        39 => Some((Act::Forward, 0.)),
                        38 => Some((Act::Volume, self.volume + 0.05)),
                        40 => Some((Act::Volume, self.volume - 0.05)),
                        67 => Some((Act::Captions, 0.)),
                        79 => Some((Act::Open, 0.)),
                        68 => Some((Act::Dub, 0.)),
                        70 | 122 => Some((Act::Full, 0.)),
                        27 if self.full.is_some() => Some((Act::Full, 0.)),
                        _ => None,
                    }
                }
            }
            _ => return None,
        }
        if let Some((a, f)) = action {
            if let Err(e) = self.act(a, f) {
                self.error(e)
            }
        }
        if self.dirty {
            unsafe {
                InvalidateRect(self.w, null(), 0);
            }
        }
        Some(0)
    }
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
unsafe extern "system" fn wndproc(w: HWND, m: u32, k: usize, l: isize) -> isize {
    match m {
        WM_GETMINMAXINFO => {
            let p = &mut *(l as *mut MINMAXINFO);
            p.ptMinTrackSize = POINT { x: 944, y: 554 };
            return 0;
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        _ => (),
    }
    let result = APP.with(|slot| slot.try_borrow_mut().ok()?.as_mut()?.dispatch(m, k, l));
    result.unwrap_or_else(|| DefWindowProcW(w, m, k, l))
}
pub fn run(path: Option<PathBuf>) -> Res<()> {
    unsafe {
        let name = wide("EchoDUB.Rust.v2");
        let h = GetModuleHandleW(null());
        let icon = LoadIconW(h, 1usize as _);
        let mut wc: WNDCLASSW = zeroed();
        wc.style = CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS;
        wc.lpfnWndProc = Some(wndproc);
        wc.hInstance = h;
        wc.hIcon = icon;
        wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
        wc.lpszClassName = name.as_ptr();
        if RegisterClassW(&wc) == 0 {
            return Err(msg(io::Error::last_os_error()));
        }
        let width = (GetSystemMetrics(SM_CXSCREEN) - 96).clamp(944, 1190);
        let height = (GetSystemMetrics(SM_CYSCREEN) - 106).clamp(554, 842);
        let w = CreateWindowExW(
            0,
            name.as_ptr(),
            wide("Echo's Dub Lab").as_ptr(),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            width,
            height,
            null_mut(),
            null_mut(),
            h,
            null(),
        );
        if w.is_null() {
            return Err(msg(io::Error::last_os_error()));
        }
        let mut app = App::new(w, icon);
        if let Some(p) = path {
            app.open(p)
        }
        APP.with(|s| *s.borrow_mut() = Some(app));
        DragAcceptFiles(w, 1);
        if SetTimer(w, 1, 15, None) == 0 {
            return Err("Could not initialize the player clock.".into());
        }
        ShowWindow(w, SW_SHOW);
        UpdateWindow(w);
        thread::spawn(models::prune);
        let mut m: MSG = zeroed();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        APP.with(|s| {
            if let Some(app) = s.borrow_mut().take() {
                app.save()
            }
        });
        Ok(())
    }
}
