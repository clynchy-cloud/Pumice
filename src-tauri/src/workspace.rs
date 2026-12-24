use crate::{data, engine, read_json, sanitize_slug, utc_stamps};
use serde_json::{json, Value};
use std::{
    fs,

    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::Mutex,
    thread,
    time::{Duration, Instant},
};

const MAX_READ_BYTES: usize = 512 * 1024;
const MAX_TREE_ENTRIES: usize = 400;
const CMD_TIMEOUT_SECS: u64 = 30;
static WS_LOCK: Mutex<()> = Mutex::new(());

fn skip_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".git" | "node_modules" | "target" | "dist" | ".venv" | "__pycache__" | ".next" | ".sdk" | ".cache"
    )
}

fn canonical_root(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Workspace directory is required.".into());
    }
    let root = fs::canonicalize(Path::new(trimmed))
        .map_err(|e| format!("Workspace directory unavailable: {e}"))?;
    if !root.is_dir() {
        return Err("Workspace path must be a directory.".into());
    }
    Ok(root)
}

fn resolve_inside(root: &Path, rel: &str) -> Result<(PathBuf, String), String> {
    let cleaned = rel.trim().replace('\\', "/");
    if cleaned.is_empty() {
        return Err("Relative file path required.".into());
    }
    let rel_path = Path::new(&cleaned);
    let mut normalized = PathBuf::new();
    for comp in rel_path.components() {
        match comp {
            Component::Normal(s) => normalized.push(s),
            Component::CurDir => (),
            _ => return Err("Path escapes workspace directory.".into()),
        }
    }
    if normalized.as_os_str().is_empty() {
        return Err("Invalid file path.".into());
    }
    let full=crate::boundary::inside(root,&normalized)?;
    let rel_str = normalized.to_string_lossy().replace('\\', "/");
    Ok((full, rel_str))
}

fn walk_tree(root: &Path, dir: &Path, count: &mut usize) -> Vec<Value> {
    if *count >= MAX_TREE_ENTRIES {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    let mut files = Vec::new();
    for entry in entries.flatten() {
        if crate::boundary::skip(&entry.path()){continue}
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = entry.path();
        if path.is_dir() {
            if !skip_dir(&name) {
                dirs.push((name, path));
            }
        } else if path.is_file() {
            files.push((name, path));
        }
    }
    dirs.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));
    files.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()));

    let mut out = Vec::new();
    for (name, path) in dirs {
        if *count >= MAX_TREE_ENTRIES {
            break;
        }
        *count += 1;
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let children = walk_tree(root, &path, count);
        out.push(json!({"name": name, "path": rel, "dir": true, "children": children}));
    }
    for (name, path) in files {
        if *count >= MAX_TREE_ENTRIES {
            break;
        }
        *count += 1;
        let rel = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        out.push(json!({"name": name, "path": rel, "dir": false}));
    }
    out
}

pub fn tree_in(raw_root: &str) -> Result<Value, String> {
    let root = canonical_root(raw_root)?;
    let mut count = 0;
    let entries = walk_tree(&root, &root, &mut count);
    let display = root.display().to_string();
    let clean = display.strip_prefix(r"\\?\").unwrap_or(&display);
    Ok(json!({
        "root": clean,
        "truncated": count >= MAX_TREE_ENTRIES,
        "entries": entries
    }))
}

pub fn read_in(raw_root: &str, rel: &str) -> Result<Value, String> {
    let root = canonical_root(raw_root)?;
    let (full, rel_str) = resolve_inside(&root, rel)?;
    let meta = fs::metadata(&full).map_err(|e| format!("Cannot read {rel_str}: {e}"))?;
    if meta.len() as usize > MAX_READ_BYTES {
        return Err(format!("{rel_str} exceeds 512 KiB editor limit."));
    }
    let bytes = fs::read(&full).map_err(|e| e.to_string())?;
    let content =
        String::from_utf8(bytes).map_err(|_| format!("{rel_str} is binary or non-UTF-8."))?;
    Ok(json!({"path": rel_str, "content": content}))
}

fn snapshots_dir(data_dir: &Path, root: &Path) -> PathBuf {
    use sha2::{Digest,Sha256};
    let key=format!("{:x}",Sha256::digest(root.as_os_str().as_encoded_bytes()));
    data_dir.join("snapshots").join(key)
}

fn replace_verified(root: &Path, full: &Path, content: &str) -> Result<(), String> {
    use std::io::Read;
    crate::boundary::replace(root, full, content.as_bytes())?;
    let rel = full.strip_prefix(root).map_err(|_| "Outside workspace")?;
    let checked = crate::boundary::inside(root, rel)?;
    let mut saved = Vec::new();
    fs::File::open(checked).and_then(|file| file.take(content.len() as u64 + 1).read_to_end(&mut saved))
        .map_err(|e| format!("File written but could not verify the saved content: {e}"))?;
    if saved != content.as_bytes() {
        return Err("File changed during verification. Read it again before editing.".into());
    }
    Ok(())
}

pub fn write_in(
    data_dir: &Path,
    raw_root: &str,
    rel: &str,
    content: &str,
    reason: &str,
) -> Result<Value, String> {
    if content.len() > MAX_READ_BYTES {
        return Err("File content exceeds 512 KiB.".into());
    }
    let root = canonical_root(raw_root)?;
    let (full, rel_str) = resolve_inside(&root, rel)?;
    let existed = full.exists();
    let previous = if existed {
        if fs::metadata(&full).map_err(|e|e.to_string())?.len()>MAX_READ_BYTES as u64{return Err("Existing file exceeds snapshot size limit".into())}
        Some(fs::read_to_string(&full).map_err(|_|"Cannot create a text snapshot")?)
    } else {
        None
    };

    let (snap_id,iso)=snapshot(data_dir,&root,&rel_str,reason,previous)?;
    replace_verified(&root, &full, content)?;
    Ok(json!({"path":rel_str,"snapshotId":snap_id,"at":iso,"verified":true}))
}

pub fn edit_in(data_dir: &Path, raw_root: &str, rel: &str, old: &str, new: &str, all: bool) -> Result<Value, String> {
    let _guard = WS_LOCK.lock().map_err(|e| e.to_string())?;
    if old.is_empty() { return Err("old_text cannot be empty".into()); }
    let root = canonical_root(raw_root)?;
    let (full, path) = resolve_inside(&root, rel)?;
    let mut previous = String::new();
    use std::io::Read;
    fs::File::open(&full).map_err(|e| e.to_string())?
        .take(MAX_READ_BYTES as u64 + 1).read_to_string(&mut previous).map_err(|e| e.to_string())?;
    if previous.len() > MAX_READ_BYTES { return Err("File exceeds 512 KiB editor limit.".into()); }
    let count = previous.matches(old).count();
    if count == 0 { return Err("Text to replace was not found in the file".into()); }
    if !all && previous.find(old) != previous.rfind(old) {
        return Err("Multiple occurrences of old_text found; be more specific or set all_occurrences to true".into());
    }
    if new.len().saturating_sub(old.len()).saturating_mul(count) > MAX_READ_BYTES - previous.len() {
        return Err("File content exceeds 512 KiB.".into());
    }
    let updated = previous.replace(old, new);
    let (id, at) = snapshot(data_dir, &root, &path, "tool-edit", Some(previous))?;
    replace_verified(&root, &full, &updated)?;
    Ok(json!({"path":path,"snapshotId":id,"at":at,"replacements":count,"verified":true}))
}

pub fn snapshot_before_delete(data_dir:&Path,raw_root:&str,rel:&str,prev:&str)->Result<(),String>{
    if prev.len()>MAX_READ_BYTES{return Err("File exceeds snapshot size limit".into())}
    let root=canonical_root(raw_root)?;
    snapshot(data_dir,&root,rel,"pre-delete",Some(prev.to_owned())).map(|_|())
}

fn snapshot(data_dir:&Path,root:&Path,rel_str:&str,reason:&str,previous:Option<String>)->Result<(String,String),String>{
    let existed=previous.is_some();
    // Automatic snapshot before mutating workspace file.
    let (iso, compact) = utc_stamps();
    let snap_dir = snapshots_dir(data_dir, &root);
    fs::create_dir_all(&snap_dir).map_err(|e| e.to_string())?;
    let snap_id = format!(
        "{}-{}-{}",
        compact,
        sanitize_slug(&rel_str, "file"),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    );
    let snap_path = snap_dir.join(format!("{snap_id}.json"));
    let snap = json!({
        "id": snap_id,
        "at": iso,
        "path": rel_str,
        "reason": reason,
        "existed": existed,
        "previous": previous
    });
    let sf = fs::File::create_new(&snap_path).map_err(|e| e.to_string())?;
    serde_json::to_writer(&sf, &snap).map_err(|e| e.to_string())?;
    sf.sync_all().map_err(|e| e.to_string())?;

    Ok((snap_id,iso))
}

pub fn list_snapshots_in(data_dir: &Path, raw_root: &str) -> Result<Vec<Value>, String> {
    let root = canonical_root(raw_root)?;
    let dir = snapshots_dir(data_dir, &root);
    if !dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut list = Vec::new();
    for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
        let p = entry.path();
        if p.extension().and_then(|e| e.to_str()) == Some("json") {
            if let Some(v) = read_json(&p) {
                list.push(json!({
                    "id": v["id"],
                    "at": v["at"],
                    "path": v["path"],
                    "reason": v["reason"],
                    "existed": v["existed"]
                }));
            }
        }
    }
    list.sort_by(|a, b| {
        b["id"]
            .as_str()
            .unwrap_or("")
            .cmp(a["id"].as_str().unwrap_or(""))
    });
    list.truncate(40);
    Ok(list)
}

// Whole PC edits are filed under their drive, so gather every drive and name it in the path.
fn drive_snapshots(data_dir: &Path) -> Vec<Value> {
    let mut all = Vec::new();
    for drive in ('A'..='Z').map(|letter| format!("{letter}:/")) {
        for mut snap in list_snapshots_in(data_dir, &drive).unwrap_or_default() {
            snap["path"] = json!(format!("{drive}{}", snap["path"].as_str().unwrap_or("")));
            all.push(snap);
        }
    }
    all.sort_by(|a, b| b["at"].as_str().cmp(&a["at"].as_str()));
    all.truncate(40);
    all
}

pub fn rollback_in(data_dir: &Path, raw_root: &str, snap_id: &str) -> Result<Value, String> {
    if !snap_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        || snap_id.is_empty()
    {
        return Err("Invalid snapshot id.".into());
    }
    let root = canonical_root(raw_root)?;
    let snap_path = snapshots_dir(data_dir, &root).join(format!("{snap_id}.json"));
    let snap = read_json(&snap_path).ok_or("Snapshot not found.")?;
    let rel = snap["path"].as_str().ok_or("Corrupt snapshot.")?;
    let (full, rel_str) = resolve_inside(&root, rel)?;
    if snap["existed"].as_bool() == Some(true) {
        let prev = snap["previous"].as_str().ok_or("Snapshot content missing.")?;
        if let Some(parent) = full.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        crate::boundary::replace(&root,&full,prev.as_bytes())?;
        Ok(json!({"path": rel_str, "restored": true, "content": prev}))
    } else {
        if full.exists() {
            fs::remove_file(&full).map_err(|e| e.to_string())?;
        }
        Ok(json!({"path": rel_str, "restored": false, "deleted": true}))
    }
}

// Drain a pipe while the child runs. Retain only bounded output.
pub fn drain_capped(mut pipe:impl std::io::Read+Send+'static,cap:usize)->std::sync::mpsc::Receiver<String>{
    let (tx,rx)=std::sync::mpsc::channel();
    thread::spawn(move||{
        let mut buf=[0;8192];
        let mut bytes=Vec::new();
        while let Ok(n)=pipe.read(&mut buf){
            if n==0{break}
            bytes.extend_from_slice(&buf[..n.min(cap-bytes.len())]);
        }
        let _=tx.send(String::from_utf8_lossy(&bytes).into_owned());
    });
    rx
}

pub fn run_command_in(raw_root: &str, cmd_text: &str) -> Result<Value, String> {
    run_command_for(raw_root, cmd_text, Duration::from_secs(CMD_TIMEOUT_SECS))
}

fn run_command_for(raw_root: &str, cmd_text: &str, limit: Duration) -> Result<Value, String> {
    let trimmed = cmd_text.trim();
    if trimmed.is_empty() {
        return Err("Command is empty.".into());
    }
    let root = canonical_root(raw_root)?;
    let mut cmd = Command::new(crate::connection::powershell());
    cmd.current_dir(&root)
        .args(["-NoProfile", "-NonInteractive", "-Command", trimmed])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (job, mut child) = engine::spawn_contained(&mut cmd)
        .map_err(|e| format!("Failed to start command: {e}"))?;

    let out=drain_capped(child.stdout.take().ok_or("Missing stdout")?,131072);
    let err=drain_capped(child.stderr.take().ok_or("Missing stderr")?,131072);
    let deadline = Instant::now() + limit;
    let mut timed_out = false;
    loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(_) => break,
            None => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    timed_out = true;
                    break;
                }
                thread::sleep(Duration::from_millis(40));
            }
        }
    }
    // A finished command may leave an app or server open on purpose. A timed-out one may not.
    if timed_out { drop(job) } else { job.release() }
    let code=child.wait().map_err(|e|e.to_string())?.code().unwrap_or(-1);
    let stdout=out.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
    let stderr=err.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
    Ok(json!({
        "code": code,
        "timedOut": timed_out,
        "stdout": stdout.chars().take(32_000).collect::<String>(),
        "stderr": stderr.chars().take(16_000).collect::<String>()
    }))
}

#[tauri::command]
pub async fn ws_tree(root: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || tree_in(&root))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn ws_read(root: String, path: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || read_in(&root, &path))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn ws_write(
    root: String,
    path: String,
    content: String,
    reason: Option<String>, approved:bool,
) -> Result<Value, String> {
    if !approved{return Err("Approval required".into())}
    tauri::async_runtime::spawn_blocking(move || {
        let _g = WS_LOCK.lock().map_err(|e| e.to_string())?;
        write_in(
            data(),
            &root,
            &path,
            &content,
            reason.as_deref().unwrap_or("edit"),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn ws_snapshots(root: String) -> Result<Vec<Value>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _g = WS_LOCK.lock().map_err(|e| e.to_string())?;
        if root == "*" {
            return Ok(drive_snapshots(data()));
        }
        list_snapshots_in(data(), &root)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn ws_rollback(root: String, id: String,approved:bool) -> Result<Value, String> {
    if !approved{return Err("Approval required".into())}
    tauri::async_runtime::spawn_blocking(move || {
        let _g = WS_LOCK.lock().map_err(|e| e.to_string())?;
        rollback_in(data(), &root, &id)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn ws_run_command(root: String, command: String,approved:bool) -> Result<Value, String> {
    if !approved{return Err("Approval required".into())}
    tauri::async_runtime::spawn_blocking(move || run_command_in(&root, &command))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn descendants_end_only_on_timeout() {
        let dir = std::env::temp_dir().join(format!("pumice-ws-tree-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let root = dir.to_str().unwrap();
        // Starts a detached process and waits until it has recorded its process ID.
        let spawn = |name: &str| format!(
            "Start-Process powershell -WindowStyle Hidden -ArgumentList '-NoProfile','-Command','Set-Content {name} $PID; Start-Sleep 30'; while(!(Get-Content {name} -ErrorAction Ignore)){{Start-Sleep -Milliseconds 50}}"
        );
        let alive = |name: &str| {
            thread::sleep(Duration::from_millis(500));
            let id = fs::read_to_string(dir.join(name)).unwrap();
            let check = format!("$p=Get-Process -Id {} -ErrorAction Ignore; [bool]$p; if($p){{$p|Stop-Process -Force}}", id.trim());
            run_command_in(root, &check).unwrap()["stdout"].as_str().unwrap().trim() == "True"
        };
        let kept = run_command_in(root, &spawn("kept")).unwrap();
        assert_eq!(kept["timedOut"], false);
        assert!(alive("kept"));
        let killed = run_command_for(root, &format!("{}; Start-Sleep 60", spawn("killed")), Duration::from_secs(5)).unwrap();
        assert_eq!(killed["timedOut"], true);
        assert!(!alive("killed"));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn workspace_fs_snapshots_rollback_and_terminal() {
        let base = std::env::temp_dir().join(format!("pumice-ws-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let repo = base.join("repo");
        let data = base.join("data");
        fs::create_dir_all(repo.join("src")).unwrap();
        fs::create_dir_all(&data).unwrap();
        fs::write(repo.join("src/app.ts"), "export const v = 1\n").unwrap();
        let root_str = repo.to_str().unwrap();

        let tree = tree_in(root_str).unwrap();
        assert_eq!(tree["entries"].as_array().unwrap().len(), 1);
        assert!(read_in(root_str, "../escape.txt").is_err());

        let r1 = read_in(root_str, "src/app.ts").unwrap();
        assert_eq!(r1["content"], "export const v = 1\n");

        // Write creates automatic snapshot
        let w1 = write_in(&data, root_str, "src/app.ts", "export const v = 2\n", "ai-diff").unwrap();
        let snap_id = w1["snapshotId"].as_str().unwrap().to_owned();
        assert_eq!(read_in(root_str, "src/app.ts").unwrap()["content"], "export const v = 2\n");

        let snaps = list_snapshots_in(&data, root_str).unwrap();
        assert_eq!(snaps.len(), 1);

        // Rollback restores original file content
        let rb = rollback_in(&data, root_str, &snap_id).unwrap();
        assert_eq!(rb["restored"], true);
        assert_eq!(read_in(root_str, "src/app.ts").unwrap()["content"], "export const v = 1\n");

        // Approved terminal command runs inside workspace root
        let cmd = run_command_in(root_str, "Write-Output 'WS_OK'").unwrap();
        assert_eq!(cmd["code"], 0);
        assert!(cmd["stdout"].as_str().unwrap().contains("WS_OK"));
        let big=run_command_in(root_str,"Write-Output ('a' * 100000)").unwrap();
        assert_eq!(big["timedOut"],false);
        assert_eq!(big["stdout"].as_str().unwrap().len(),32000);

        fs::remove_dir_all(base).unwrap();
    }
}
