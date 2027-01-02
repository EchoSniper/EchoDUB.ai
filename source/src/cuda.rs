// Windows CUDA binaries are optional and downloaded only during explicit setup.
// Archive names and SHA-256 digests are compiled in. Never extract arbitrary paths.
use super::*;
use std::fs::{self, File};
pub fn dir() -> PathBuf {
    root().join("native/cuda")
}
const FRAGMENT: &str = "ggml-cuda-whisper.dll";
const REQUIRED: &[&str] = &[
    "whisper.dll",
    "ggml-base-whisper.dll",
    "ggml-whisper.dll",
    FRAGMENT,
    "ggml-cpu-whisper.dll",
    "onnxruntime.dll",
    "onnxruntime_providers_shared.dll",
    "onnxruntime_providers_cuda.dll",
    "cudart64_12.dll",
    "cublas64_12.dll",
    "cublasLt64_12.dll",
    "cufft64_11.dll",
    "cudnn64_9.dll",
    "cudnn_ops64_9.dll",
    "cudnn_graph64_9.dll",
    "cudnn_heuristic64_9.dll",
    "cudnn_engines_precompiled64_9.dll",
    "cudnn_engines_runtime_compiled64_9.dll",
    "cudnn_cnn64_9.dll",
    "nvrtc-builtins64_126.dll",
    "nvrtc64_120_0.dll",
];
fn packages() -> Vec<Value> {
    serde_json::from_str(include_str!("../cuda.json")).unwrap()
}
pub fn ready() -> bool {
    let d = dir();
    let Ok(raw) = fs::read(d.join("installed.json")) else {
        return false;
    };
    let Ok(v) = serde_json::from_slice::<Value>(&raw) else {
        return false;
    };
    let Some(files) = v["files"].as_object() else {
        return false;
    };
    v["version"] == line::digest(include_bytes!("../cuda.json"))
        && REQUIRED.iter().all(|name| files.contains_key(*name))
        && files.iter().all(|(k, len)| {
            d.join(k)
                .metadata()
                .is_ok_and(|m| Some(m.len()) == len.as_u64())
        })
}
pub fn install() -> Res<()> {
    let d = dir();
    fs::create_dir_all(&d).map_err(msg)?;
    if !models::safe(&d) {
        return Err("Cannot use a linked CUDA directory".into());
    }
    if ready() {
        println!("CUDA runtime already installed.");
        return Ok(());
    }
    let mut files = json!({});
    let archive_list = packages();
    for (i, item) in archive_list.iter().enumerate() {
        let name = item["name"].as_str().unwrap();
        let kind = item["kind"].as_str().unwrap();
        let len = item["size"].as_u64().unwrap();
        let sha = item["sha256"].as_str().unwrap();
        let file = root().join("cache").join(format!("{name}.part"));
        if !models::safe(&file) {
            return Err("Cannot use a linked archive".into());
        }
        println!("\nCUDA {}/{}  {name}", i + 1, archive_list.len());
        if !models::valid(&file, len, sha)? {
            models::fetch(&file, item["url"].as_str().unwrap(), len, |n| {
                print!("\rDownloading {} / {} MB", n / 1000000, len / 1000000);
                let _ = io::stdout().flush();
            })?;
            if !models::valid(&file, len, sha)? {
                let _ = fs::remove_file(&file);
                return Err(format!("Download checksum mismatch for {name}"));
            }
        }
        let mut archive = zip::ZipArchive::new(File::open(&file).map_err(msg)?).map_err(msg)?;
        let mut found = 0;
        for j in 0..archive.len() {
            let mut entry = archive.by_index(j).map_err(msg)?;
            let entry_name = entry.name().to_owned();
            let path = entry_name.as_str();
            let fragment = matches!(kind, "part1" | "part2");
            if fragment {
                if path != "tools/fragment.bin" {
                    continue;
                }
            } else if !path.ends_with(".dll")
                || !match kind {
                    "bin" => path.contains("/bin/"),
                    "whisper" => path.starts_with("build/win-x64/"),
                    "ort" => {
                        path.starts_with("runtimes/win-x64/native/") && !path.contains("tensorrt")
                    }
                    _ => false,
                }
            {
                continue;
            }
            let base = if fragment {
                FRAGMENT
            } else {
                path.rsplit('/').next().unwrap()
            };
            if !base
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
            {
                return Err("Bad DLL name".into());
            }
            let target = d.join(base);
            let tmp = target.with_extension("dll.part");
            if !models::safe(&target) || !models::safe(&tmp) {
                return Err("Cannot write through linked DLL".into());
            }
            let mut dst = if kind == "part2" {
                fs::OpenOptions::new().append(true).open(&tmp)
            } else {
                File::create(&tmp)
            }
            .map_err(msg)?;
            io::copy(&mut entry, &mut dst).map_err(msg)?;
            dst.sync_all().map_err(msg)?;
            drop(dst);
            found += 1;
            if kind == "part1" {
                continue;
            }
            if fragment
                && !models::valid(
                    &tmp,
                    681588736,
                    "2b07506e7e4c1e0a9885e0d07a003df5ca96b3496d2661fefc630990651082c7",
                )?
            {
                return Err("Whisper CUDA fragment assembly failed".into());
            }
            files[base] = json!(tmp.metadata().map_err(msg)?.len());
            fs::rename(&tmp, &target).map_err(msg)?;
        }
        if found == 0 {
            return Err(format!("No DLLs found in {name}"));
        }
        drop(archive);
        fs::remove_file(file).map_err(msg)?;
    }
    line::save(
        &d.join("installed.json"),
        json!({"version":line::digest(include_bytes!("../cuda.json")),"files":files})
            .to_string()
            .as_bytes(),
    )?;
    if !ready() {
        return Err("Incomplete CUDA installation. Run Setup.cmd again.".into());
    }
    println!(
        "Ready. {} CUDA runtime files installed. Run System check to test this PC.",
        files.as_object().unwrap().len()
    );
    Ok(())
}
#[cfg(windows)]
pub fn enable() -> Res<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::*;
    if !ready() {
        return Err("CUDA files missing. Run Setup.cmd and choose NVIDIA CUDA.".into());
    }
    let prior = std::env::var_os("PATH").unwrap_or_default();
    let paths = std::iter::once(dir()).chain(std::env::split_paths(&prior));
    if let Ok(local) = std::env::join_paths(paths) {
        std::env::set_var("PATH", local)
    }
    let name: Vec<u16> = dir().as_os_str().encode_wide().chain([0]).collect();
    unsafe {
        if SetDefaultDllDirectories(LOAD_LIBRARY_SEARCH_DEFAULT_DIRS) == 0
            || AddDllDirectory(name.as_ptr()).is_null()
        {
            return Err(io::Error::last_os_error().to_string());
        }
    }
    library(
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_default())
            .join("System32/nvcuda.dll"),
    )
    .map_err(|e| format!("Check your NVIDIA driver. {e}"))?;
    Ok(())
}
#[cfg(not(windows))]
pub fn enable() -> Res<()> {
    Err("CUDA was requested. This build only provides CUDA on Windows x64.".into())
}

// cuDNN 9 loads the heuristic and engine modules later than the main DLL.
// Keep handles alive in the worker and use the installation's absolute paths.
#[cfg(windows)]
pub fn preload() -> Vec<Library> {
    let base = dir();
    let mut keep = Vec::new();
    for name in [
        "cudart64_12.dll",
        "cublasLt64_12.dll",
        "cublas64_12.dll",
        "cufft64_11.dll",
        "nvrtc64_120_0.dll",
        "cudnn64_9.dll",
        "cudnn_graph64_9.dll",
        "cudnn_ops64_9.dll",
        "cudnn_cnn64_9.dll",
        "cudnn_heuristic64_9.dll",
        "cudnn_engines_precompiled64_9.dll",
        "cudnn_engines_runtime_compiled64_9.dll",
    ] {
        match library(base.join(name)) {
            Ok(dll) => {
                if name == "cudnn64_9.dll" {
                    unsafe {
                        if let Ok(version) =
                            sym::<unsafe extern "system" fn() -> usize>(&dll, c"cudnnGetVersion")
                        {
                            diagnostic::record(
                                "cuda_loader",
                                &format!("cuDNN reports version {}", version()),
                            );
                        }
                    }
                }
                keep.push(dll);
            }
            Err(e) => status(
                "device",
                &format!("CUDA component {name} could not be preloaded. {e}"),
            ),
        }
    }
    diagnostic::record(
        "cuda_loader",
        &format!(
            "Preloaded {} of 12 acceleration libraries from native/cuda.",
            keep.len()
        ),
    );
    keep
}
#[cfg(not(windows))]
pub fn preload() -> Vec<Library> {
    Vec::new()
}
