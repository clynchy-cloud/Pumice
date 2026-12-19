use crate::{create_unique, data, portable_id, put_state, read_json, read_state, snapshot, tools::write_atomic, utc_stamps, backups, LOCK};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

struct Entry {
    name: String,
    path: PathBuf,
    modified: SystemTime,
    size: u64,
}

// Newest first. Exports and foreign files are ignored.
fn entries(dir: &Path, prefix: &str) -> Vec<Entry> {
    let mut list: Vec<_> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let meta = e.metadata().ok()?;
            (meta.is_file() && (name.starts_with(prefix) || (prefix == "pumice-" && name.starts_with("basalt-"))) && name.ends_with(".json")).then_some(())?;
            Some(Entry { name, path: e.path(), modified: meta.modified().ok()?, size: meta.len() })
        })
        .collect();
    list.sort_by(|a, b| b.modified.cmp(&a.modified).then(b.name.cmp(&a.name)));
    list
}

fn safety_dir(dir: &Path) -> PathBuf {
    dir.join("restore-points")
}

fn auto_backup_in(dir: &Path, dest: &Path, stem: &str, interval: Duration, keep: usize) -> Result<Value, String> {
    let full = interval.as_millis() as u64;
    let current = crate::storage::migrate(dir)?;
    if current.is_null() {
        return Ok(json!({"path": null, "nextMs": full}));
    }
    let prefix = format!("{stem}-");
    if let Some(last) = entries(dest, &prefix).first() {
        let age = last.modified.elapsed().unwrap_or_default();
        if age < interval {
            return Ok(json!({"path": null, "nextMs": (interval - age).as_millis() as u64}));
        }
        // Identical copies would push real history out of the rotation.
        if read_json(&last.path).is_some_and(|v| v["revision"] == current["revision"]) {
            return Ok(json!({"path": null, "nextMs": full}));
        }
    }
    let path = snapshot(dir, dest, stem)?;
    for old in entries(dest, &prefix).into_iter().skip(keep.max(1)) {
        let _ = fs::remove_file(old.path);
    }
    Ok(json!({"path": path, "nextMs": full}))
}

fn restore_in(dir: &Path, dest: &Path, name: &str) -> Result<(), String> {
    // Match against the listing so a name can never point outside the backup folders.
    let source = entries(dest, "pumice-")
        .into_iter()
        .chain(entries(&safety_dir(dir), "pumice-"))
        .find(|e| e.name == name)
        .ok_or("Backup not found. The drive may be offline.")?;
    let mut state = read_json(&source.path).ok_or("This backup is unreadable.")?;
    let saved = state["revision"].as_u64().ok_or("This file is not a Pumice workspace.")?;
    if !state["chats"].is_array() {
        return Err("This file is not a Pumice workspace.".into());
    }
    let live = dir.join("index.json");
    if live.exists() {
        // Byte copy, so even a damaged workspace is preserved.
        let stem = format!("pumice-before-restore-{}", utc_stamps().1);
        let (path, file) = create_unique(&safety_dir(dir), &stem, "json")?;
        drop(file);
        if let Ok(previous)=read_state(dir){write_atomic(&path,&previous)?;}else{fs::copy(&live,path).map_err(|e|e.to_string())?;}
    }
    let current = read_state(dir).ok().and_then(|v| v["revision"].as_u64()).unwrap_or(0);
    let object = state.as_object_mut().ok_or("This file is not a Pumice workspace.")?;
    object.remove("backupMetadata");
    object.insert("revision".into(), json!(saved.max(current).checked_add(1).ok_or("Invalid backup revision")?));
    put_state(dir, &state)
}

async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(job).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn auto_backup(hours: u64, keep: usize) -> Result<Value, String> {
    blocking(move || {
        let _guard=LOCK.lock().map_err(|e|e.to_string())?;
        let interval = Duration::from_secs(hours.clamp(1, 720) * 3600);
        // Each workspace rotates only its own copies in the shared folder.
        let stem = portable_id().map_or("pumice-auto".into(), |id| format!("pumice-{id}"));
        auto_backup_in(data(), backups(), &stem, interval, keep)
    })
    .await
}

#[tauri::command]
pub async fn list_backups() -> Result<Vec<Value>, String> {
    blocking(|| {
        let mut all = entries(backups(), "pumice-");
        all.extend(entries(&safety_dir(data()), "pumice-"));
        all.sort_by(|a, b| b.modified.cmp(&a.modified));
        Ok(all
            .into_iter()
            .map(|e| {
                let at = e.modified.duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64;
                json!({"name": e.name, "path": e.path, "at": at, "size": e.size})
            })
            .collect())
    })
    .await
}

#[tauri::command]
pub async fn restore_backup(name: String) -> Result<(), String> {
    blocking(move || {
        let _guard = LOCK.lock().map_err(|e| e.to_string())?;
        restore_in(data(), backups(), &name)
    })
    .await
}

// Journal for the response being streamed. Null removes it.
#[tauri::command]
pub async fn journal_save(entry: Value) -> Result<(), String> {
    blocking(move || {
        let path = data().join("inflight.json");
        if !entry.is_null() {
            return write_atomic(&path, &entry);
        }
        match fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
            _ => Ok(()),
        }
    })
    .await
}

#[tauri::command]
pub async fn journal_load() -> Result<Value, String> {
    blocking(|| Ok(read_json(&data().join("inflight.json")).unwrap_or_default())).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::write_state;

    #[test]
    fn rotation_and_restore() {
        let root = std::env::temp_dir().join(format!("pumice-recovery-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (dir, dest) = (root.join("data"), root.join("backups"));
        fs::create_dir_all(&dir).unwrap();
        let state = |rev: u64, chat: &str| json!({"revision": rev, "selected": "", "chats": [{"id":chat}]});

        // Nothing saved yet, then an offline drive.
        assert!(auto_backup_in(&dir, &dest, "pumice-auto", Duration::ZERO, 2).unwrap()["path"].is_null());
        write_state(&dir, &state(1, "one")).unwrap();
        assert!(auto_backup_in(&dir, &root.join("gone/backups"), "pumice-auto", Duration::ZERO, 2).is_err());

        let first = auto_backup_in(&dir, &dest, "pumice-auto", Duration::ZERO, 2).unwrap()["path"].clone();
        assert!(first.is_string());
        // Unchanged workspace and not-yet-due intervals write nothing.
        assert!(auto_backup_in(&dir, &dest, "pumice-auto", Duration::ZERO, 2).unwrap()["path"].is_null());
        write_state(&dir, &state(2, "two")).unwrap();
        let waiting = auto_backup_in(&dir, &dest, "pumice-auto", Duration::from_secs(3600), 2).unwrap();
        assert!(waiting["path"].is_null() && waiting["nextMs"].as_u64().unwrap() <= 3_600_000);

        // Rotation removes old automatic copies and never a manual one.
        let manual = snapshot(&dir, &dest, "pumice").unwrap();
        for rev in 3..6 {
            std::thread::sleep(Duration::from_millis(20));
            write_state(&dir, &state(rev, "later")).unwrap();
            assert!(auto_backup_in(&dir, &dest, "pumice-auto", Duration::ZERO, 2).unwrap()["path"].is_string());
        }
        let kept: Vec<_> = entries(&dest, "pumice-auto-")
            .iter()
            .map(|e| read_json(&e.path).unwrap()["revision"].as_u64().unwrap())
            .collect();
        assert_eq!(kept, [5, 4]);
        auto_backup_in(&dir, &dest, "pumice-portable-1", Duration::ZERO, 1).unwrap();
        assert_eq!(entries(&dest, "pumice-auto-").len(), 2);
        assert!(Path::new(&manual).exists());

        // Restore keeps a safety copy and advances the revision past both sides.
        let name = Path::new(&manual).file_name().unwrap().to_str().unwrap();
        assert!(restore_in(&dir, &dest, "../data/workspace.json").is_err());
        restore_in(&dir, &dest, name).unwrap();
        let restored = read_state(&dir).unwrap();
        assert_eq!(restored["chats"], json!([{"id":"two"}]));
        assert_eq!(restored["revision"], 6);
        assert!(restored["backupMetadata"].is_null());
        assert_eq!(entries(&safety_dir(&dir), "pumice-before-restore-").len(), 1);

        // A damaged workspace can still be restored, and its bytes survive.
        fs::write(dir.join("index.json"), b"{broken").unwrap();
        restore_in(&dir, &dest, name).unwrap();
        assert_eq!(read_state(&dir).unwrap()["chats"], json!([{"id":"two"}]));
        assert!(entries(&safety_dir(&dir), "pumice-").iter().any(|e| fs::read(&e.path).unwrap() == b"{broken"));

        // Legacy backups remain restorable but never enter the new rotation.
        fs::copy(&manual, dest.join("basalt-auto-legacy.json")).unwrap();
        restore_in(&dir, &dest, "basalt-auto-legacy.json").unwrap();
        assert_eq!(entries(&dest, "pumice-auto-").len(), 2);

        // A damaged backup never replaces live data.
        fs::write(dest.join("pumice-bad.json"), b"{").unwrap();
        assert!(restore_in(&dir, &dest, "pumice-bad.json").is_err());
        assert_eq!(read_state(&dir).unwrap()["chats"], json!([{"id":"two"}]));
        fs::remove_dir_all(root).unwrap();
    }
}
