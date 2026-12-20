use serde_json::Value;
pub(crate) static MUTATION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
#[cfg(windows)]
pub(crate) const IN_USE: &str =
    "Model in use or engine identity uncertain. Use Free GPU or unload the engine first.";

#[cfg(windows)]
pub(crate) fn check_active(file: &str, active: Option<&str>) -> Result<(), String> {
    if let Some(current) = active {
        let current = if current.starts_with("scan/") { current.rsplit('/').next().unwrap_or(current) } else { current };
        let current = current.to_lowercase();
        let name = if file.starts_with("scan/") { file.rsplit('/').next().unwrap_or(file) } else { file };
        let name = name.to_lowercase();
        if crate::discover::same_model(&current, &name)
            || name.ends_with(".json")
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
        let mut names = vec![file.to_owned()];
        if discover::shard(file).is_some() {
            for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
                let name = entry.map_err(|e| e.to_string())?.file_name();
                let name = name.to_string_lossy().into_owned();
                if name != file && discover::same_model(&name, file) {
                    names.push(name);
                }
            }
            names[1..].sort();
        }
        let mut checked = vec![];
        let mut parts = vec![];
        for name in &names {
            let model = Checked::open(root, name)?;
            parts.extend(discover::known_parts(name, model.stamp.size));
            parts.push(format!("{name}.part"));
            checked.push(model);
        }
        parts.sort();
        parts.dedup();
        for part in parts {
            let path = discover::destination(root, &part)?;
            if path.try_exists().map_err(|e| e.to_string())? {
                checked.push(Checked::open(root, &part)?)
            }
        }
        Ok(checked)
    }
    fn describe(file: &str, files: &[Checked]) -> Value {
        let list = |partial: bool| -> Vec<Value> {
            files
                .iter()
                .filter(|c| c.stamp.path.extension().is_some_and(|e| e == "part") == partial)
                .map(|c| json!({"path":c.stamp.path,"size":c.stamp.size}))
                .collect()
        };
        let model = list(false);
        let size: u64 = model.iter().filter_map(|f| f["size"].as_u64()).sum();
        json!({"file":file,"path":files[0].stamp.path,"size":size,"files":model,"parts":list(true)})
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
    // The model menu also lists GGUF files that an earlier version saved in the Basalt folder.
    fn located(file: &str, dir: PathBuf, old: Option<PathBuf>) -> PathBuf {
        let has = |root: &Path| discover::destination(root, file).is_ok_and(|p| p.is_file());
        old.filter(|old| file.to_lowercase().ends_with(".gguf") && !has(&dir) && has(old))
            .unwrap_or(dir)
    }
    fn review(file: &str) -> Result<(String, Vec<Checked>), String> {
        if file.starts_with("scan/") {
            let (_, path) = crate::scan::lookup(file)?;
            let name = path.file_name().and_then(|n| n.to_str()).ok_or(CHANGED)?;
            let parent = path.parent().ok_or(CHANGED)?;
            return Ok((name.to_owned(), inspect(parent, name)?));
        }
        if file.starts_with("launch/") || file.starts_with("install/") {
            let base = connection::path("profiles").ok_or("Missing Strata profile folder.")?;
            let row = crate::models().into_iter()
                .find(|row| row["engine"] == "Strata" && row["file"] == file).ok_or(CHANGED)?;
            let paths = crate::strata_weights::resolve(&base, file)?;
            let files = checked_weights(&paths)?;
            return Ok((row["name"].as_str().unwrap_or("Strata").to_owned(), files));
        }
        Ok((file.to_owned(), inspect(&configured(file)?, file)?))
    }
    fn checked_weights(paths: &[PathBuf]) -> Result<Vec<Checked>, String> {
        paths.iter().map(|path| {
            let name = path.file_name().and_then(|n| n.to_str()).ok_or(CHANGED)?;
            if !crate::scan::regular(path) || !discover::windows_safe(name)
                || !(name.to_ascii_lowercase().ends_with(".gguf") || matches!(name, "dense.bin" | "experts.bin")) {
                return Err(CHANGED.into());
            }
            Checked::open(path.parent().ok_or(CHANGED)?, name)
        }).collect()
    }
    fn configured(file: &str) -> Result<PathBuf, String> {
        let dir = discover::model_folder(file).ok_or("No configured models directory.")?;
        let dir = located(file, dir, connection::old_gguf_folder());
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
        crate::engine::with_idle_model(&file, || {
            let (label, files) = review(&file)?;
            if delete {
                let (_, expected) = previous
                    .filter(|(time, _)| time.elapsed().as_secs() < 180)
                    .ok_or("Review the model and confirm deletion first.")?;
                let result = remove(files, &expected)?;
                crate::scan::forget(&file);
                return Ok(result);
            }
            let data = describe(&label, &files);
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
        #[test]
        fn finds_gguf_files_saved_by_earlier_versions() {
            let (new, old) = (Temp::new(), Temp::new());
            let find = |old: Option<&Temp>| located("m.gguf", new.0.clone(), old.map(|t| t.0.clone()));
            assert_eq!(find(Some(&old)), new.0);
            fs::write(old.0.join("m.gguf"), "old").unwrap();
            assert_eq!(find(Some(&old)), old.0);
            assert_eq!(find(None), new.0);
            fs::write(new.0.join("m.gguf"), "new").unwrap();
            assert_eq!(find(Some(&old)), new.0);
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
        fn scanned_model_requires_a_known_id_and_matching_file() {
            let d = Temp::new();
            let path = d.0.join("m.gguf");
            fs::write(&path, b"first").unwrap();
            let id = crate::scan::fixture(&d.0);
            assert!(review("scan/unknown/m.gguf").is_err());
            let (name, files) = review(&id).unwrap();
            assert_eq!(name,"m.gguf");
            let expected = stamps(&files);
            drop(files);
            fs::write(&path, b"second").unwrap();
            assert!(remove(review(&id).unwrap().1, &expected).is_err());
            let (_, files) = review(&id).unwrap();
            let expected = stamps(&files);
            assert_eq!(remove(files, &expected).unwrap()["freed"],6);
            crate::scan::forget(&id);
            assert!(!path.exists());
            assert!(review(&id).is_err());
        }
        #[test]
        fn strata_weights_preserve_shared_files_and_profiles() {
            let d = Temp::new();
            let dir = d.0.join("launch");
            let pack = d.0.join("packs").join("a");
            fs::create_dir_all(&dir).unwrap();
            fs::create_dir_all(&pack).unwrap();
            let shared = d.0.join("shared.gguf");
            let own = d.0.join("own.gguf");
            let profile = dir.join("a.json");
            let marker = pack.join(".strata-prepared.json");
            fs::write(&marker,json!({"tool":"iq_pack"}).to_string()).unwrap();
            fs::write(&shared,b"shared").unwrap();
            fs::write(&own,b"own").unwrap();
            fs::write(pack.join("dense.bin"),b"dense").unwrap();
            fs::write(pack.join("other.bin"),b"other").unwrap();
            fs::write(&profile,json!({"model_name":"a","args":["--pack",pack,"--native",own,"--ple-gguf",shared]}).to_string()).unwrap();
            fs::write(dir.join("b.json"),json!({"model_name":"b","args":["--native",shared]}).to_string()).unwrap();
            let resolve = |id| crate::strata_weights::resolve(&d.0,id);
            assert!(resolve("launch/../a.json").is_err());
            let paths = resolve("launch/a.json").unwrap();
            assert_eq!(paths.len(),2);
            let files = checked_weights(&paths).unwrap();
            let expected = stamps(&files);
            assert_eq!(remove(files,&expected).unwrap()["freed"],8);
            assert!(!own.exists() && !pack.join("dense.bin").exists());
            assert!(profile.exists() && marker.exists() && shared.exists() && pack.join("other.bin").exists());
        }
        #[test]
        fn protect_active_models() {
            assert!(check_active("scan/abc/live.gguf",Some("scan/abc/live.gguf")).is_err());
            assert!(check_active("launch/a.json",Some("install/b.json")).is_err());
            for active in ["LIVE.BASALT", "attached/basalt.basalt"] {
                assert!(check_active("live.basalt", Some(active))
                    .unwrap_err()
                    .contains("Free GPU"));
            }
            assert!(check_active("test.gguf", Some("test.gguf")).is_err());
            assert!(check_active("test.gguf", Some("other.gguf")).is_ok());
            assert!(check_active("m-00002-of-00002.gguf", Some("m-00001-of-00002.gguf")).is_err());
        }
        #[test]
        fn delete_every_shard() {
            let d = Temp::new();
            let shards = [1, 2, 3].map(|n| format!("m-Q4_0-{n:05}-of-00003.gguf"));
            let keep = ["m-Q4_0-00001-of-00002.gguf", "m-Q8_0-00001-of-00003.gguf", "m-Q4_0.gguf"];
            for name in shards.iter().map(String::as_str).chain(keep) {
                fs::write(d.0.join(name), "weights").unwrap();
            }
            fs::write(d.0.join(format!("{}.part", shards[1])), "part").unwrap();
            let files = inspect(&d.0, &shards[0]).unwrap();
            let data = describe(&shards[0], &files);
            assert_eq!(data["size"], 21);
            assert_eq!(data["files"].as_array().unwrap().len(), 3);
            assert_eq!(data["parts"].as_array().unwrap().len(), 1);
            let expected = stamps(&files);
            // Files that were not in the reviewed list block the deletion.
            assert!(remove(files, &expected[..3]).is_err());
            let result = remove(inspect(&d.0, &shards[0]).unwrap(), &expected).unwrap();
            assert_eq!(result, json!({"freed":25,"warnings":[]}));
            assert_eq!(fs::read_dir(&d.0).unwrap().count(), keep.len());
            assert!(keep.iter().all(|name| d.0.join(name).exists()));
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
