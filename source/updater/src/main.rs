#![cfg_attr(windows, windows_subsystem = "windows")]
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{self, Cursor, Read},
    path::{Path, PathBuf},
};
use zip::ZipArchive;
const PAYLOAD: &[u8] = include_bytes!(env!("ECHO_BUNDLE"));
const PLAYER: &str = "Echo's Dub Lab.exe";
const ENGINE: &str = "native/EchoEngine.exe";
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
fn hash(path: &Path) -> Result<String, String> {
    let mut f = fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut h = Sha256::new();
    io::copy(&mut f, &mut h).map_err(err)?;
    Ok(format!("{:x}", h.finalize()))
}
fn regular(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(m) => {
            let mut linked = m.is_symlink();
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                linked |= m.file_attributes() & 0x400 != 0;
            }
            if linked {
                return Err(format!(
                    "Choose a fully local installation. Linked path {}",
                    path.display()
                ));
            }
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(err(e)),
    }
    Ok(())
}
fn apply(root: &Path) -> Result<PathBuf, String> {
    regular(root)?;
    for n in ["native", PLAYER, ENGINE] {
        regular(&root.join(n))?;
    }
    let key = format!(
        "{} {}",
        hash(&root.join(PLAYER))?,
        hash(&root.join(ENGINE))?
    );
    let mut z = ZipArchive::new(Cursor::new(PAYLOAD)).map_err(err)?;
    let mut keys = String::new();
    z.by_name("_versions")
        .map_err(err)?
        .read_to_string(&mut keys)
        .map_err(err)?;
    if !keys.lines().any(|k| k == key) {
        return Err("This updater accepts the original 2.2, 2.2.1 or 2.3.0 player and engine together. If you have already updated, open Help in the player to see its version. No files changed.".into());
    }
    let mut list = vec![];
    for i in 0..z.len() {
        let entry = z.by_index(i).map_err(err)?;
        if entry.name() == "_versions" {
            continue;
        }
        let rel = entry
            .enclosed_name()
            .ok_or("Invalid update entry")?
            .to_path_buf();
        if rel
            .components()
            .any(|c| !matches!(c, std::path::Component::Normal(_)))
            || [
                "models",
                "jobs",
                "tmp",
                "cache",
                "logs",
                "settings.json",
                "native/cuda",
            ]
            .iter()
            .any(|p| rel.starts_with(p))
        {
            return Err("Invalid update destination".into());
        }
        for ancestor in rel.ancestors() {
            regular(&root.join(ancestor))?;
        }
        if root.join(&rel).is_dir() {
            return Err(format!("A directory is in the way. {}", rel.display()));
        }
        list.push((i, rel));
    }
    let tag = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(err)?
        .as_millis();
    let backup = root.join(format!("Echo-backup-{tag}"));
    fs::create_dir(&backup).map_err(err)?;
    let stage = backup.join("Staged");
    let original = backup.join("Before");
    // Check ZIP CRCs and write all staged files before touching the existing player.
    for (i, rel) in &list {
        let target = stage.join(rel);
        for base in [&stage, &original, root] {
            fs::create_dir_all(base.join(rel).parent().unwrap()).map_err(err)?;
        }
        let mut src = z.by_index(*i).map_err(err)?;
        let mut dst = fs::File::create_new(&target).map_err(err)?;
        let n = io::copy(&mut src, &mut dst).map_err(err)?;
        if n != src.size() {
            return Err("Incomplete staged file. The installed player is unchanged.".into());
        }
        dst.sync_all().map_err(err)?;
    }
    let mut replaced = Vec::new();
    for (_, rel) in &list {
        let dest = root.join(rel);
        let prior = original.join(rel);
        let install = || -> io::Result<()> {
            if dest.try_exists()? {
                fs::rename(&dest, &prior)?;
            }
            Ok(())
        };
        let result = install().and_then(|_| {
            replaced.push(rel);
            fs::rename(stage.join(rel), &dest)
        });
        if let Err(e) = result {
            let mut restored = true;
            for path in replaced.into_iter().rev() {
                let dest = root.join(path);
                let old = original.join(path);
                if dest.is_file() {
                    restored &= fs::rename(&dest, stage.join(path)).is_ok();
                }
                if old.is_file() {
                    restored &= fs::rename(old, dest).is_ok();
                }
            }
            return Err(format!("Update stopped at {}. {e}\nClose Echo and any running checks. {}\nBackup folder: {}",rel.display(),
              if restored{"Prior files restored."}else{"Some files could not be restored automatically."},backup.display()));
        }
    }
    let _ = fs::remove_dir_all(&stage);
    Ok(original)
}
#[cfg(windows)]
fn main() {
    use std::{
        mem::{size_of, zeroed},
        os::windows::ffi::{OsStrExt, OsStringExt},
        ptr::null_mut,
    };
    use windows_sys::Win32::UI::{Controls::Dialogs::*, WindowsAndMessaging::*};
    let wide = |s: &str| {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain([0])
            .collect::<Vec<_>>()
    };
    let title = wide("Echo's Dub Lab 2.4.0 update");
    let show = |s: &str, flags: u32| unsafe {
        MessageBoxW(null_mut(), wide(s).as_ptr(), title.as_ptr(), flags)
    };
    let filter = wide("Existing Echo's Dub Lab player\0Echo's Dub Lab.exe\0");
    let prompt = wide("Choose your existing 2.2, 2.2.1 or 2.3.0 player");
    let mut path = vec![0u16; 32768];
    unsafe {
        let mut d: OPENFILENAMEW = zeroed();
        d.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        d.lpstrFile = path.as_mut_ptr();
        d.nMaxFile = path.len() as u32;
        d.lpstrFilter = filter.as_ptr();
        d.lpstrTitle = prompt.as_ptr();
        d.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER;
        if GetOpenFileNameW(&mut d) == 0 {
            return;
        }
    }
    let file = PathBuf::from(std::ffi::OsString::from_wide(
        &path[..path.iter().position(|&x| x == 0).unwrap()],
    ));
    if file.file_name() != Some(std::ffi::OsStr::new(PLAYER)) {
        show(
            "Choose Echo's Dub Lab.exe in the installed folder.",
            MB_ICONWARNING,
        );
        return;
    }
    let Some(root) = file.parent() else { return };
    if show(&format!("Update this installation to 2.4.0?\n\n{}\n\nClose Echo and running checks first. This update backs up replaced files and keeps your models, CUDA files, settings and jobs.",root.display()),MB_YESNO|MB_ICONQUESTION)!=IDYES{return;}
    match apply(root) {
        Ok(path) => {
            show(&format!("Updated to 2.4.0. Open Echo's Dub Lab.exe from your usual folder.\n\nPrevious files saved in {}",path.display()),MB_ICONINFORMATION);
        }
        Err(e) => {
            show(&e, MB_ICONERROR);
        }
    }
}
#[cfg(not(windows))]
fn main() {
    let root = std::env::args_os().nth(1).unwrap();
    match apply(Path::new(&root)) {
        Ok(p) => println!("Updated. {}", p.display()),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    }
}
