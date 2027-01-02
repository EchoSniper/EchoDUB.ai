mod american;
mod coverage;
mod cuda;
mod diagnostic;
mod engine;
mod line;
mod media;
mod models;
mod ocr;
mod ort;
mod render;
mod session;
mod speakers;
mod speech;
mod stems;
mod sync;
mod timeline;
mod tone;
#[cfg(windows)]
mod ui;
mod voice;
use libloading::Library;
use serde_json::{json, Value};
use std::{
    ffi::{CStr, CString},
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
};
type Res<T> = Result<T, String>;
fn msg(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn root() -> PathBuf {
    #[cfg(not(windows))]
    if let Some(p) = std::env::var_os("ECHO_NATIVE_ROOT") {
        return p.into();
    }
    let current = std::env::current_exe().unwrap();
    let dir = current.parent().unwrap();
    if cfg!(windows)
        && dir.file_name().is_some_and(|s| s == "native")
        && current
            .file_name()
            .is_some_and(|s| s.to_string_lossy().eq_ignore_ascii_case("EchoEngine.exe"))
    {
        dir.parent().unwrap().to_owned()
    } else {
        dir.to_owned()
    }
}
fn command(path: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(path);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}
fn library(path: impl AsRef<Path>) -> Res<Library> {
    let p = path.as_ref();
    #[cfg(windows)]
    let l =
        unsafe { libloading::os::windows::Library::load_with_flags(p, 0x1100) }.map(Library::from);
    #[cfg(not(windows))]
    let l = unsafe { Library::new(p) };
    l.map_err(|e|format!("Could not load {} ({e}). Extract the entire ZIP. Check the Microsoft Visual C++ x64 runtime.",p.file_name().unwrap_or_default().to_string_lossy()))
}
unsafe fn sym<T: Copy>(l: &Library, k: &CStr) -> Res<T> {
    l.get::<T>(k.to_bytes_with_nul())
        .map(|s| *s)
        .map_err(|e| format!("Missing function {} ({e})", k.to_string_lossy()))
}
fn send(v: Value) {
    let mut out = io::stdout().lock();
    if writeln!(out, "{v}").and_then(|_| out.flush()).is_err() {
        std::process::exit(0)
    }
}
fn status(stage: &str, label: &str) {
    diagnostic::record(stage, label);
    send(json!({"event":"status","stage":stage,"text":label}))
}
fn portable() -> Res<()> {
    diagnostic::init();
    let folder = root();
    let tmp = folder.join("tmp");
    let cache = folder.join("cache");
    for d in [&tmp, &cache, &folder.join("logs")] {
        std::fs::create_dir_all(d)
            .map_err(|e| format!("Extract Echo's Dub Lab to a writable folder. {e}"))?;
    }
    for name in ["TMP", "TEMP", "TMPDIR"] {
        std::env::set_var(name, &tmp)
    }
    for name in ["XDG_CACHE_HOME", "CUDA_CACHE_PATH", "HF_HOME", "TORCH_HOME"] {
        std::env::set_var(name, &cache)
    }
    std::env::set_var("HF_HUB_OFFLINE", "1");
    Ok(())
}
#[cfg(windows)]
pub fn player() {
    ui::init();
    if let Err(e) = portable() {
        ui::fatal(&e);
        return;
    }
    if let Err(e) = ui::run(std::env::args_os().nth(1).map(PathBuf::from)) {
        ui::fatal(&e);
        std::process::exit(1)
    }
}
pub fn cli() {
    #[cfg(windows)]
    ui::init();
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mode = args.first().and_then(|s| s.to_str()).unwrap_or("");
    let result = portable().and_then(|_| match mode {
        "--render" => render::run(&args),
        "--system-check" => diagnostic::check(&args),
        "--setup" => models::setup(if args.iter().any(|s| s == "--medium") {
            1
        } else if args.iter().any(|s| s == "--large") {
            2
        } else {
            0
        }),
        "--install-cuda" => cuda::install(),
        "--worker" => engine::worker(),
        "--ocr" => args
            .get(1)
            .ok_or_else(|| "Missing video".to_string())
            .and_then(|p| ocr::scan(Path::new(p)))
            .map(|p| println!("{}", p.display())),
        "--review" | "--edit" => line::review(
            args.get(1).and_then(|s| s.to_str()).unwrap_or(""),
            mode == "--edit",
        ),
        "--benchmark" => engine::bench(),
        "--self-test" => engine::test(&args),
        _ => Err("Start Echo's Dub Lab.exe or run this tool with --self-test.".into()),
    });
    if let Err(ref e) = result {
        diagnostic::trace(e);
        if mode == "--worker" {
            send(json!({"event":"error","text":e}));
        } else {
            eprintln!("{e}");
        }
    }
    if args.iter().any(|s| s == "--console") {
        println!("Press Enter to close.");
        let _ = io::stdin().read_line(&mut String::new());
    }
    if result.is_err() {
        std::process::exit(1)
    }
}
