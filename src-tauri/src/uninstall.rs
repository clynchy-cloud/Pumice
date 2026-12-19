use serde_json::Value;
pub(crate) static MUTATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
#[cfg(windows)]
pub(crate) const IN_USE: &str =
    "Model in use or engine identity uncertain. Use Free GPU or unload the engine first.";

#[cfg(windows)]
pub(crate) fn check_active(file: &str, active: Option<&str>) -> Result<(), String> {
    if let Some(current) = active {
        let current = current.to_lowercase();
        let name = file.to_lowercase();
        if current == name
            || current.starts_with("attached/")
            || (current.ends_with(".json") && name.ends_with(".gguf"))
        {
            return Err(IN_USE.into());
        }
    }
    Ok(())
}

#[cfg(windows)]
mod local {
    use super::*;
    use crate::{boundary, connection, discover};
    use serde_json::json;
    use std::{
        fs::{self, File, OpenOptions},
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
        path::{Path, PathBuf},
        sync::Mutex,
        time::{Instant, SystemTime},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FileDispositionInfo, GetFileInformationByHandle, SetFileInformationByHandle,
        BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    };
    const CHANGED: &str = "The file or its partial downloads changed. Review the details again.";
    static PENDING: Mutex<Option<(Instant, Vec<Stamp>)>> = Mutex::new(None);

    #[derive(Clone, Debug, PartialEq)]
    struct Stamp {
        path: PathBuf,
        size: u64,
        modified: SystemTime,
        identity: (u32, u32, u32),
    }
    struct Checked {
        handle: File,
        stamp: Stamp,
    }
    impl Checked {
        fn open(root: &Path, name: &str) -> Result<Self, String> {
            let path = discover::destination(root, name)?;
            if !path.is_file() || boundary::skip(&path) {
                return Err("Expected a regular local file.".into());
            }
            let handle = OpenOptions::new()
                .access_mode(DELETE | FILE_READ_ATTRIBUTES)
                .share_mode(0)
                .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                .open(&path)
                .map_err(|e| format!("Cannot open {name}: {e}. If loaded, use Free GPU first."))?;
            // Inspect the same exclusive handle that will receive the deletion request.
            let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
            if unsafe { GetFileInformationByHandle(handle.as_raw_handle(), &mut info) } == 0
                || info.nNumberOfLinks != 1
                || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
            {
                return Err("Links, junctions and shared files cannot be removed.".into());
            }
            let meta = handle.metadata().map_err(|e| e.to_string())?;
            if !meta.is_file() || meta.permissions().readonly() {
                return Err("Cannot remove a read-only or non-regular file.".into());
            }
            let canonical = fs::canonicalize(&path).map_err(|e| e.to_string())?;
            if canonical != path || canonical.file_name() != Some(std::ffi::OsStr::new(name)) {
                return Err("File name or location changed.".into());
            }
            Ok(Self {
                handle,
                stamp: Stamp {
                    path,
                    size: meta.len(),
                    modified: meta.modified().map_err(|e| e.to_string())?,
                    identity: (
                        info.dwVolumeSerialNumber,
                        info.nFileIndexHigh,
                        info.nFileIndexLow,
                    ),
                },
            })
        }
        fn remove(self) -> Result<u64, String> {
            let disposition = FILE_DISPOSITION_INFO { DeleteFile: true };
            // No second pathname lookup. Closing this handle completes the deletion.
            let ok = unsafe {
                SetFileInformationByHandle(
                    self.handle.as_raw_handle(),
                    FileDispositionInfo,
                    (&disposition as *const FILE_DISPOSITION_INFO).cast(),
                    std::mem::size_of_val(&disposition) as u32,
                )
            };
            if ok == 0 {
                return Err(format!(
                    "Cannot remove {}: {}",
                    self.stamp.path.display(),
                    std::io::Error::last_os_error()
                ));
            }
            drop(self.handle);
            Ok(self.stamp.size)
        }
    }
    fn inspect(root: &Path, file: &str) -> Result<Vec<Checked>, String> {
        if discover::safe_name(file)? != file {
            return Err("Only direct model filenames are allowed.".into());
        }
        let model = Checked::open(root, file)?;
        let mut parts = discover::known_parts(file, model.stamp.size);
        parts.push(format!("{file}.part"));
        parts.sort();
        parts.dedup();
        let mut checked = vec![model];
        for part in parts {
            let path = discover::destination(root, &part)?;
            if path.try_exists().map_err(|e| e.to_string())? {
                checked.push(Checked::open(root, &part)?)
            }
        }
        Ok(checked)
    }
    fn stamps(files: &[Checked]) -> Vec<Stamp> {
        files.iter().map(|f| f.stamp.clone()).collect()
    }
    fn remove(files: Vec<Checked>, expected: &[Stamp]) -> Result<Value, String> {
        if stamps(&files) != expected {
            return Err(CHANGED.into());
        }
        let mut files = files.into_iter();
        let mut freed = files.next().ok_or(CHANGED)?.remove()?;
        let mut warnings = vec![];
        for part in files {
            match part.remove() {
                Ok(bytes) => freed += bytes,
                Err(e) => warnings.push(e),
            }
        }
        Ok(json!({"freed":freed,"warnings":warnings}))
    }
    fn configured(file: &str) -> Result<PathBuf, String> {
        let dir = discover::model_folder(file).ok_or("No configured models directory.")?;
        let root = fs::canonicalize(&dir).map_err(|e| e.to_string())?;
        for key in ["strataData", "profiles"] {
            if connection::path(key)
                .and_then(|p| fs::canonicalize(p).ok())
                .is_some_and(|p| root.starts_with(p))
            {
                return Err("Strata directories are protected.".into());
            }
        }
        Ok(dir)
    }
    pub(super) fn cancel() {
        if let Ok(mut pending) = PENDING.lock() {
            pending.take();
        }
    }
    pub(super) fn execute(file: String, delete: bool) -> Result<Value, String> {
        let _guard = MUTATION
            .try_lock()
            .map_err(|_| "Wait for the current model transfer to finish.")?;
        let mut pending = PENDING.lock().map_err(|_| "Confirmation unavailable.")?;
        let previous = pending.take();
        let root = configured(&file)?;
        crate::engine::with_idle_model(&file, || {
            let files = inspect(&root, &file)?;
            if delete {
                let (_, expected) = previous
                    .filter(|(time, _)| time.elapsed().as_secs() < 180)
                    .ok_or("Review the model and confirm deletion first.")?;
                return remove(files, &expected);
            }
            let model = &files[0].stamp;
            let parts: Vec<_> = files[1..]
                .iter()
                .map(|c| json!({"path":c.stamp.path,"size":c.stamp.size}))
                .collect();
            let data = json!({"file":file,"path":model.path,"size":model.size,"parts":parts});
            *pending = Some((Instant::now(), stamps(&files)));
            Ok(data)
        })
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        struct Temp(PathBuf);
        impl Temp {
            fn new() -> Self {
                let path = std::env::temp_dir()
                    .join(format!("pumice-uninstall-{:x}", getrandom::u64().unwrap()));
                fs::create_dir(&path).unwrap();
                Self(path)
            }
        }
        impl Drop for Temp {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        #[test]
        fn reject_non_models_and_nested_paths() {
            let d = Temp::new();
            for name in [
                "basalt_config.json",
                "start-strata.ps1",
                "model.gguf.part",
                "weights.txt",
            ] {
                fs::write(d.0.join(name), "keep").unwrap();
                assert!(inspect(&d.0, name).is_err());
            }
            fs::create_dir(d.0.join("child")).unwrap();
            fs::write(d.0.join("child/test.gguf"), "keep").unwrap();
            for name in [
                "../x.gguf",
                "child/test.gguf",
                r"child\test.gguf",
                r"C:\model.basalt",
                "file:stream.gguf",
                "CON.gguf",
            ] {
                assert!(inspect(&d.0, name).is_err());
            }
        }
        #[test]
        fn block_linked_files_and_reparse_points() {
            let d = Temp::new();
            let other = Temp::new();
            let source = other.0.join("outside.gguf");
            fs::write(&source, "keep").unwrap();
            fs::hard_link(&source, d.0.join("alias.gguf")).unwrap();
            assert!(inspect(&d.0, "alias.gguf").is_err());
            if std::os::windows::fs::symlink_file(&source, d.0.join("sym.gguf")).is_ok() {
                assert!(inspect(&d.0, "sym.gguf").is_err());
            }
            let junction = d.0.join("link");
            let result = std::process::Command::new(crate::connection::windows_tool("cmd.exe"))
                .args(["/d", "/c", "mklink", "/J"])
                .arg(&junction)
                .arg(&other.0)
                .output()
                .unwrap();
            assert!(result.status.success());
            assert!(inspect(&junction, "outside.gguf").is_err());
            fs::remove_dir(junction).unwrap();
            assert_eq!(fs::read(source).unwrap(), b"keep");
        }
        #[test]
        fn protect_active_models() {
            for active in ["LIVE.BASALT", "attached/basalt.basalt"] {
                assert!(check_active("live.basalt", Some(active))
                    .unwrap_err()
                    .contains("Free GPU"));
            }
            assert!(check_active("test.gguf", Some("test.gguf")).is_err());
            assert!(check_active("test.gguf", Some("other.gguf")).is_ok());
        }
        #[test]
        fn delete_only_confirmed_files() {
            let d = Temp::new();
            for file in ["m.basalt", "other.gguf"] {
                let target = d.0.join(file);
                let part = d.0.join(format!("{file}.part"));
                fs::write(&target, "weights").unwrap();
                fs::write(&part, "part").unwrap();
                fs::write(d.0.join("basalt_config.json"), "keep").unwrap();
                fs::write(d.0.join("unrelated.part"), "keep").unwrap();
                let before = stamps(&inspect(&d.0, file).unwrap());
                fs::write(&target, "replacement").unwrap();
                assert!(remove(inspect(&d.0, file).unwrap(), &before).is_err());
                assert!(target.exists());
                let current = stamps(&inspect(&d.0, file).unwrap());
                assert_eq!(
                    remove(inspect(&d.0, file).unwrap(), &current).unwrap()["freed"],
                    15
                );
                assert!(!target.exists() && !part.exists());
                assert!(
                    d.0.join("basalt_config.json").exists() && d.0.join("unrelated.part").exists()
                );
            }
        }
    }
}
async fn execute(file: String, delete: bool) -> Result<Value, String> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || local::execute(file, delete))
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    {
        let _ = (file, delete);
        Err("Local model removal requires Windows.".into())
    }
}
#[tauri::command]
pub async fn model_delete_info(file: String) -> Result<Value, String> {
    execute(file, false).await
}
#[tauri::command]
pub async fn delete_model(file: String) -> Result<Value, String> {
    execute(file, true).await
}

#[tauri::command]
pub fn cancel_model_delete() {
    #[cfg(windows)]
    local::cancel();
}
