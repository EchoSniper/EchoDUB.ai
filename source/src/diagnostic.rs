use super::*;
use std::{
    ffi::c_void,
    sync::OnceLock,
    time::{SystemTime, UNIX_EPOCH},
};
#[cfg(windows)]
fn rss() -> Option<usize> {
    #[link(name = "kernel32")]
    extern "system" {
        fn K32GetProcessMemoryInfo(proc: *mut c_void, count: *mut usize, cb: u32) -> i32;
    }
    // PROCESS_MEMORY_COUNTERS on Win64: cb, page faults, peak working set, working set ...
    let mut data = [0usize; 10];
    data[0] = 80;
    unsafe {
        (K32GetProcessMemoryInfo(
            windows_sys::Win32::System::Threading::GetCurrentProcess(),
            data.as_mut_ptr(),
            80,
        ) != 0)
            .then_some(data[2] / 1048576)
    }
}
#[cfg(not(windows))]
fn rss() -> Option<usize> {
    Some(
        std::fs::read_to_string("/proc/self/status")
            .ok()?
            .lines()
            .find(|s| s.starts_with("VmRSS:"))?
            .split_whitespace()
            .nth(1)?
            .parse::<usize>()
            .ok()?
            / 1024,
    )
}
fn vram() -> Option<[u64; 2]> {
    static LIB: OnceLock<Option<Library>> = OnceLock::new();
    unsafe {
        let lib = LIB
            .get_or_init(|| {
                #[cfg(windows)]
                let l = library(
                    PathBuf::from(std::env::var_os("SystemRoot")?).join("System32/nvml.dll"),
                )
                .ok()?;
                #[cfg(not(windows))]
                let l = library("libnvidia-ml.so.1").ok()?;
                let init: unsafe extern "C" fn() -> i32 = sym(&l, c"nvmlInit_v2").ok()?;
                (init() == 0).then_some(l)
            })
            .as_ref()?;
        let dev: unsafe extern "C" fn(u32, *mut *mut c_void) -> i32 =
            sym(lib, c"nvmlDeviceGetHandleByIndex_v2").ok()?;
        let mem: unsafe extern "C" fn(*mut c_void, *mut u64) -> i32 =
            sym(lib, c"nvmlDeviceGetMemoryInfo").ok()?;
        let mut p = std::ptr::null_mut();
        let mut m = [0u64; 3];
        if dev(0, &mut p) != 0 || mem(p, m.as_mut_ptr()) != 0 {
            return None;
        }
        Some([m[2] / 1048576, m[0] / 1048576])
    }
}
pub fn record(stage: &str, text: &str) {
    let _ = line::log(
        "stages.jsonl",
        json!({"unix_ms":SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis(),"pid":std::process::id(),"stage":stage,"message":text,"process_ram_mib":rss(),"gpu0_used_total_mib":vram()}),
    );
}
pub fn trace(what: &str) {
    let _ = line::log(
        "errors.jsonl",
        json!({"pid":std::process::id(),"failure":what,"backtrace":std::backtrace::Backtrace::force_capture().to_string()}),
    );
}
pub fn init() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        trace(&info.to_string());
        previous(info)
    }));
}
pub fn check(args: &[std::ffi::OsString]) -> Res<()> {
    println!("Echo's Dub Lab 2.4.0  |  System check\nLocal engine, models, translation, vocal separation, voice conversion and timing.\nCUDA files ready = {}   RAM in use = {:?} MiB    GPU 0 used/total = {:?} MiB",cuda::ready(),rss(),vram());
    let log = root().join("logs/stages.jsonl");
    let first = log.metadata().map_or(0, |m| m.len());
    let result = engine::test(args);
    if let Ok(mut f) = std::fs::File::open(log) {
        use std::io::{Read, Seek, SeekFrom};
        let mut raw = String::new();
        if f.seek(SeekFrom::Start(first)).is_ok() {
            let _ = f.read_to_string(&mut raw);
        }
        println!("Model placements and memory readings from this check");
        let changes = raw
            .lines()
            .filter_map(|s| serde_json::from_str::<Value>(s).ok())
            .filter(|r| r["stage"] == "device")
            .filter_map(|v| {
                v["message"]
                    .as_str()
                    .filter(|t| t.contains("Other models keep their selected devices."))
                    .map(str::to_owned)
            })
            .collect::<Vec<_>>();
        let rows = raw
            .lines()
            .rev()
            .filter(|l| l.contains("\"stage\":\"device\""))
            .take(16)
            .collect::<Vec<_>>();
        for row in rows.into_iter().rev() {
            println!("{row}")
        }
        for s in changes {
            println!("\nCPU placement / {s}");
        }
        if result.is_ok() {
            println!("\nSystem check completed. Model placement details are in logs/stages.jsonl.");
        }
    }
    result
}
