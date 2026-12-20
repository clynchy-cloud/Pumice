use crate::{data, LOCK};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
type Result<T> = std::result::Result<T, String>;
const VERSION: u64 = 1;
const META: [&str; 6] = ["id", "title", "tags", "pinned", "folderId", "projectId"];
fn err(e: impl ToString) -> String {
    e.to_string()
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn id(chat: &Value) -> Result<&str> {
    let s = chat["id"].as_str().ok_or("Missing chat ID")?;
    if s.is_empty()
        || s.len() > 128
        || !s
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err("Invalid chat ID".into());
    }
    Ok(s)
}
fn read(path: &Path) -> Result<Value> {
    serde_json::from_slice(&fs::read(path).map_err(err)?).map_err(err)
}
fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    atomic_with(path, |file| file.write_all(bytes).map_err(err))
}
pub(crate) fn atomic_with<T>(path: &Path, write: impl FnOnce(&mut fs::File) -> Result<T>) -> Result<T> {
    let mut nonce=[0u8;16];
    getrandom::fill(&mut nonce).map_err(err)?;
    let temp=path.with_extension(format!("writing-{}",u128::from_le_bytes(nonce)));
    let mut file=fs::File::create_new(&temp).map_err(err)?;
    let result = write(&mut file).and_then(|value| {
        file.sync_all().map_err(err)?;
        Ok(value)
    });
    drop(file);
    let result = result.and_then(|value| {
        fs::rename(&temp, path).map_err(err)?;
        Ok(value)
    });
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
fn walk(v: &mut Value, f: &mut impl FnMut(&mut Value) -> Result<()>) -> Result<()> {
    match v {
        Value::Array(items) => {
            for x in items {
                walk(x, f)?
            }
        }
        Value::Object(obj) if obj.get("image").is_some_and(Value::is_boolean) && obj.contains_key("name") && obj.contains_key("data") => f(v)?,
        Value::Object(obj) => {
            for x in obj.values_mut() {
                walk(x, f)?
            }
        }
        _ => (),
    }
    Ok(())
}
fn image_ext(prefix: &str) -> Option<&'static str> {
    match prefix.to_ascii_lowercase().as_str() {
        "data:image/png;base64" => Some("png"),
        "data:image/jpeg;base64" => Some("jpg"),
        "data:image/webp;base64" => Some("webp"),
        "data:image/gif;base64" => Some("gif"),
        _ => None,
    }
}
fn encode(dir: &Path, chat: &mut Value) -> Result<()> {
    walk(chat, &mut |item| {
        let Some(value) = item["data"].as_str() else {
            return Err("Attachment missing data".into());
        };
        let (mime, bytes, ext) = if item["image"] == true {
            let (prefix, raw) = value.split_once(',').ok_or("Invalid data URL")?;
            let ext = image_ext(prefix).ok_or("Unknown image format")?;
            (prefix, STANDARD.decode(raw).map_err(err)?, ext)
        } else {
            ("", value.as_bytes().to_vec(), "txt")
        };
        let key = format!("{}.{ext}", hash(&bytes));
        let path = dir.join("blobs").join(&key);
        if !path.exists() {
            atomic(&path, &bytes)?
        }
        if fs::read(path).map_err(err)? != bytes {
            return Err("Blob verification failed".into());
        }
        item["data"] = json!({"blob":key,"prefix":mime});
        Ok(())
    })
}
fn hydrate(dir: &Path, chat: &mut Value) -> Result<()> {
    walk(chat, &mut |item| {
        let key = item["data"]["blob"].as_str().ok_or("Invalid blob")?;
        let (digest, ext) = key.split_once('.').ok_or("Missing blob extension")?;
        if digest.len() != 64
            || !digest.bytes().all(|b| b.is_ascii_hexdigit())
            || !matches!(ext, "png" | "jpg" | "gif" | "webp" | "txt")
        {
            return Err("Invalid blob key".into());
        }
        let bytes = fs::read(dir.join("blobs").join(key)).map_err(err)?;
        if hash(&bytes) != digest {
            return Err("Attachment integrity check failed".into());
        }
        item["data"] = if ext == "txt" {
            json!(String::from_utf8(bytes).map_err(err)?)
        } else {
            let prefix = item["data"]["prefix"]
                .as_str()
                .ok_or("Missing image prefix")?;
            if image_ext(prefix) != Some(ext) {
                return Err("Invalid image prefix".into());
            }
            json!(format!("{prefix},{}", STANDARD.encode(bytes)))
        };
        Ok(())
    })
}
fn index(dir: &Path) -> Result<Value> {
    let p = dir.join("index.json");
    if !p.try_exists().map_err(err)? {
        return Ok(Value::Null);
    }
    let v = read(&p)?;
    if v["schemaVersion"] != VERSION || !v["chats"].is_array() || !v["revision"].is_u64() {
        return Err("Unsupported or damaged workspace index".into());
    }
    let mut seen=HashSet::new();
    for row in v["chats"].as_array().unwrap(){
        let key=id(row)?;
        if row["_lazy"]!=true || !seen.insert(key.to_ascii_lowercase()) ||
            !row["_hash"].as_str().is_some_and(|h|h.len()==64 && h.bytes().all(|b|b.is_ascii_hexdigit())){
            return Err("Invalid chat metadata. Restore a verified backup.".into())
        }
    }
    Ok(v)
}
fn chat_path(dir: &Path, row: &Value) -> Result<PathBuf> {
    Ok(dir.join("chats").join(format!("{}.json", id(row)?)))
}
fn overlay(chat: &mut Value, row: &Value) {
    for k in META {
        if let Some(x) = row.get(k) {
            chat[k] = x.clone()
        } else {
            chat.as_object_mut().unwrap().remove(k);
        }
    }
}
// index.json is the commit point. A crash before commit leaves the previous
// version addressable by its digest, even during a multi-chat restore.
fn load(dir: &Path, row: &Value, with_files: bool) -> Result<Value> {
    let path = chat_path(dir, row)?;
    let digest = row["_hash"].as_str().ok_or("Missing chat digest")?;
    for candidate in [path.clone(), path.with_extension("previous")] {
        if let Ok(bytes) = fs::read(&candidate) {
            if hash(&bytes) != digest {
                continue;
            }
            let mut chat: Value = serde_json::from_slice(&bytes).map_err(err)?;
            if id(&chat)? != id(row)? {
                return Err("Mismatched chat ID".into());
            }
            if candidate != path {
                atomic(&path, &bytes)?
            }
            overlay(&mut chat, row);
            if with_files {
                hydrate(dir, &mut chat)?
            }
            return Ok(chat);
        }
    }
    Err(format!("Chat {} failed integrity verification", id(row)?))
}
fn commit(dir: &Path, state: &Value, old: &Value, verify: bool) -> Result<()> {
    for sub in ["chats", "blobs"] {
        fs::create_dir_all(dir.join(sub)).map_err(err)?
    }
    let mut next = Value::Object(
        state
            .as_object()
            .ok_or("Invalid workspace")?
            .iter()
            .filter(|(key, _)| key.as_str() != "chats")
            .map(|(key, v)| (key.clone(), v.clone()))
            .collect(),
    );
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    let old_rows = old["chats"]
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default();
    let lookup: std::collections::HashMap<_, _> = old_rows
        .iter()
        .filter_map(|r| Some((r["id"].as_str()?, r)))
        .collect();
    for source in state["chats"].as_array().ok_or("Missing chat list")? {
        let key = id(source)?;
        if !seen.insert(key.to_lowercase()) {
            return Err("Duplicate chat ID".into());
        }
        if verify && source["_lazy"]==true{return Err("Cannot restore an incomplete chat".into())}
        let previous = lookup.get(key).copied();
        let mut row = if source["_lazy"] == true {
            previous
                .ok_or("Cannot save unloaded chat without a record")?
                .clone()
        } else {
            let mut chat = source.clone();
            encode(dir, &mut chat)?;
            let bytes = serde_json::to_vec(&chat).map_err(err)?;
            let digest = hash(&bytes);
            let path = chat_path(dir, source)?;
            let changed = previous.is_none_or(|p| p["_hash"] != digest);
            if changed || (verify && fs::read(&path).map_or(true, |v| hash(&v) != digest)) {
                if let Some(prev) = previous {
                    match load(dir, prev, false) {
                        Ok(_) => atomic(
                            &path.with_extension("previous"),
                            &fs::read(&path).map_err(err)?,
                        )?,
                        Err(e) if !verify => return Err(e),
                        Err(_) => {
                            // A verified restore may repair a corrupt record. Preserve its bytes separately.
                            if let Ok(bad) = fs::read(&path) {
                                atomic(
                                    &path.with_extension(format!("damaged-{}", hash(&bad))),
                                    &bad,
                                )?;
                            }
                        }
                    }
                }
                atomic(&path, &bytes)?;
            }
            let preview = source["turns"][0]["text"]
                .as_str()
                .or_else(|| source["draft"].as_str())
                .unwrap_or("");
            json!({"_hash":digest,"_lazy":true,"_preview":preview.chars().take(64).collect::<String>()})
        };
        overlay(&mut row, source);
        if verify && load(dir, &row, true)? != *source {
            return Err("Migration verification failed".into());
        }
        rows.push(row);
    }
    next["schemaVersion"] = json!(VERSION);
    next["chats"] = json!(rows);
    atomic(
        &dir.join("index.json"),
        &serde_json::to_vec(&next).map_err(err)?,
    )?;
    // The index no longer names deleted chats, so remove their files too. Backups keep full copies.
    for row in old_rows {
        let Ok(key) = id(row) else { continue };
        if seen.contains(&key.to_lowercase()) {
            continue;
        }
        if let Ok(path) = chat_path(dir, row) {
            for stale in [path.clone(), path.with_extension("previous")] {
                let _ = fs::remove_file(stale);
            }
            let damaged = format!("{key}.damaged-");
            for entry in fs::read_dir(dir.join("chats")).into_iter().flatten().flatten() {
                if entry.file_name().to_string_lossy().starts_with(&damaged) {
                    let _ = fs::remove_file(entry.path());
                }
            }
        }
    }
    Ok(())
}
pub(crate) fn migrate(dir: &Path) -> Result<Value> {
    let idx = index(dir)?;
    if !idx.is_null() {
        return Ok(idx);
    }
    let source = dir.join("workspace.json");
    if !source.try_exists().map_err(err)? {
        return Ok(Value::Null);
    }
    // Independent launches can race before the single-instance plugin takes over.
    // Recheck the commit point after acquiring an OS lock that releases on crash.
    let lease = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join(".migration.lock"))
        .map_err(err)?;
    lease.lock().map_err(err)?;
    let committed = index(dir)?;
    if !committed.is_null() {
        return Ok(committed);
    }
    let bytes = fs::read(&source).map_err(err)?;
    let state: Value = serde_json::from_slice(&bytes).map_err(err)?;
    if !state["revision"].is_u64() {
        return Err("Invalid legacy revision".into());
    }
    let backup = dir.join("workspace.json.migrated.bak");
    if !backup.try_exists().map_err(err)? {
        atomic(&backup, &bytes)?
    }
    if fs::read(&backup).map_err(err)? != bytes {
        return Err("Migration backup mismatch. Original preserved.".into());
    }
    commit(dir, &state, &Value::Null, true)?;
    index(dir)
}
pub fn workspace_in(dir: &Path, all: bool) -> Result<Value> {
    let mut value = migrate(dir)?;
    if value.is_null() {
        return Ok(value);
    }
    let active = value["active"].clone();
    for row in value["chats"].as_array_mut().unwrap() {
        if all || row["id"] == active {
            *row = load(dir, row, true)?
        }
    }
    Ok(value)
}
pub fn save_in(dir: &Path, state: &Value) -> Result<()> {
    let idx = migrate(dir)?;
    if state["revision"].as_u64() != idx["revision"].as_u64().unwrap_or(0).checked_add(1) {
        return Err("Workspace changed in another window. Reopen Pumice.".into());
    }
    commit(dir, state, &idx, false)
}
pub fn restore(dir: &Path, state: &Value) -> Result<()> {
    let idx = index(dir).unwrap_or(Value::Null);
    commit(dir, state, &idx, true)
}
#[tauri::command]
pub async fn load_chat(chat_id: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = LOCK.lock().map_err(err)?;
        let idx = index(data())?;
        let row = idx["chats"]
            .as_array()
            .ok_or("Missing index")?
            .iter()
            .find(|r| r["id"] == chat_id)
            .ok_or("Unknown chat")?;
        load(data(), row, true)
    })
    .await
    .map_err(err)?
}
#[tauri::command]
pub async fn search_chats(query: String) -> Result<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = LOCK.lock().map_err(err)?;
        let needle = query.to_lowercase();
        let idx = index(data())?;
        let mut ids = vec![];
        for row in idx["chats"].as_array().into_iter().flatten() {
            let c = load(data(), row, false)?;
            if [&c["summary"], &c["draft"]]
                .into_iter()
                .chain(
                    c["turns"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|t| &t["text"]),
                )
                .any(|s| {
                    s.as_str()
                        .is_some_and(|v| v.to_lowercase().contains(&needle))
                })
            {
                ids.push(id(row)?.to_owned())
            }
        }
        Ok(ids)
    })
    .await
    .map_err(err)?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn failed_atomic_writes_leave_no_temporary_files() {
        let dir = data().join("atomic-failure");
        fs::create_dir_all(dir.join("occupied")).unwrap();
        let path = dir.join("settings.json");
        atomic(&path, b"original").unwrap();
        let failed: Result<()> = atomic_with(&path, |file| {
            file.write_all(b"partial").map_err(err)?;
            Err("write failed".into())
        });
        assert!(failed.is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        assert!(atomic(&dir.join("occupied"), b"cannot replace directory").is_err());
        assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
    }
    #[test]
    fn tool_arguments_are_not_attachments(){
        let mut chat=json!({"turns":[{"steps":[{"args":{"image":"reference","name":"test"}}]}]});
        let copy=chat.clone();
        encode(Path::new("."),&mut chat).unwrap();
        assert_eq!(chat,copy);
    }
    #[test]
    fn stored_image_prefix_is_checked() {
        let dir = std::env::temp_dir().join(format!("pumice-prefix-{}", std::process::id()));
        fs::create_dir_all(dir.join("blobs")).unwrap();
        let original = json!({"files":[{"name":"pic","data":"data:image/png;base64,YWJj","image":true}]});
        let mut stored = original.clone();
        encode(&dir, &mut stored).unwrap();
        let mut good = stored.clone();
        hydrate(&dir, &mut good).unwrap();
        assert_eq!(good, original);
        for prefix in ["data:text/html;base64", "data:image/svg+xml;base64", "data:image/gif;base64", "https://example.com/?"] {
            let mut bad = stored.clone();
            bad["files"][0]["data"]["prefix"] = json!(prefix);
            assert!(hydrate(&dir, &mut bad).is_err(), "{prefix}");
        }
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn concurrent_migration() {
        let dir = std::env::temp_dir().join(format!("pumice-parallel-{}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let fixture = json!({"revision":3,"active":"c","chats":[{"id":"c","draft":"hello"}]});
        fs::write(
            dir.join("workspace.json"),
            serde_json::to_vec(&fixture).unwrap(),
        )
        .unwrap();
        let start = std::sync::Barrier::new(6);
        std::thread::scope(|s| {
            for _ in 0..6 {
                s.spawn(|| {
                    start.wait();
                    assert_eq!(workspace_in(&dir, true).unwrap()["chats"], fixture["chats"]);
                });
            }
        });
        assert_eq!(
            read(&dir.join("workspace.json.migrated.bak")).unwrap(),
            fixture
        );
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn migration() {
        let dir = std::env::temp_dir().join(format!(
            "pumice-storage-{}-{}",
            std::process::id(),
            crate::utc_stamps().1
        ));
        fs::create_dir(&dir).unwrap();
        let fixture = json!({"revision":4,"active":"a","chats":[{"id":"a","turns":[{"files":[{"name":"pic","data":"data:image/png;base64,YWJj","image":true}]}]},{"id":"b","files":[{"name":"copy","data":"data:image/png;base64,YWJj","image":true}]}]});
        let bytes = serde_json::to_vec(&fixture).unwrap();
        fs::write(dir.join("workspace.json"), &bytes).unwrap();
        let mut initial = workspace_in(&dir, false).unwrap();
        assert_eq!(initial["chats"][0], fixture["chats"][0]);
        assert_eq!(initial["chats"][1]["_lazy"], true);
        assert_eq!(
            fs::read(dir.join("workspace.json.migrated.bak")).unwrap(),
            bytes
        );
        assert_eq!(workspace_in(&dir, true).unwrap()["chats"], fixture["chats"]);
        assert_eq!(fs::read_dir(dir.join("blobs")).unwrap().count(), 1);
        initial["chats"][0]["draft"] = json!("changed");
        initial["revision"] = json!(5);
        let old = fs::read(dir.join("index.json")).unwrap();
        save_in(&dir, &initial).unwrap();
        assert!(!dir.join("chats/b.previous").exists());
        fs::write(dir.join("index.json"), old).unwrap();
        assert_eq!(workspace_in(&dir, true).unwrap()["chats"], fixture["chats"]);
        assert!(save_in(&dir, &json!({"revision":5,"chats":[{"id":"../bad"}]})).is_err());
        fs::write(dir.join("chats/b.json"), b"damaged").unwrap();
        assert!(workspace_in(&dir, true).is_err());
        restore(&dir, &fixture).unwrap();
        assert_eq!(workspace_in(&dir, true).unwrap()["chats"], fixture["chats"]);
        let mut kept = workspace_in(&dir, false).unwrap();
        kept["chats"] = json!([kept["chats"][0].clone()]);
        kept["revision"] = json!(5);
        save_in(&dir, &kept).unwrap();
        assert!(dir.join("chats/a.json").exists());
        assert!(!dir.join("chats/b.json").exists() && !dir.join("chats/b.previous").exists());
        fs::remove_dir_all(dir).unwrap()
    }
    #[test]
    #[ignore = "Only use a disposable workspace copy"]
    fn copy_migration() {
        let dir = PathBuf::from(std::env::var_os("PUMICE_MIGRATION_FIXTURE").unwrap());
        let original = read(&dir.join("workspace.json")).unwrap();
        let mut result = workspace_in(&dir, true).unwrap();
        result.as_object_mut().unwrap().remove("schemaVersion");
        assert_eq!(result, original);
        assert_eq!(
            workspace_in(&dir, true).unwrap()["chats"],
            original["chats"]
        );
    }
}
