//! Only an explicit Rescan searches for new models outside configured folders.
use crate::{boundary, connection, data, engine_installer, gguf_models};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
};
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};

struct Found {
    path: PathBuf,
    row: Value,
}
static FOUND: LazyLock<Mutex<Vec<Found>>> = LazyLock::new(|| {
    let paths = saved(&library());
    Mutex::new(if paths.is_empty() {
        Vec::new()
    } else {
        restore(paths, &roots())
    })
});

fn library() -> PathBuf {
    data().join("model-library.json")
}

fn saved(file: &Path) -> Vec<PathBuf> {
    fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

fn persist(file: &Path, items: &[Found]) -> Result<(), String> {
    let mut paths: Vec<_> = items.iter().map(|item| item.path.clone()).collect();
    // Keep references on unplugged drives even when another scan runs.
    for path in saved(file) {
        if path.is_absolute()
            && !path.to_string_lossy().starts_with(r"\\")
            && path.ancestors().last().is_some_and(|root| !root.exists())
        {
            paths.push(path);
        }
    }
    paths.sort();
    paths.dedup();
    crate::storage::atomic_with(file, |out| {
        serde_json::to_writer(out, &paths).map_err(|e| e.to_string())
    })
}

fn scanned_row(dir: &Path, mut row: Value) -> Option<Found> {
    let name = row["file"].as_str()?;
    if crate::discover::safe_name(name).ok()? != name {
        return None;
    }
    let path = dir.join(name);
    let digest = Sha256::digest(dir.to_string_lossy().to_lowercase().as_bytes());
    row["file"] = json!(format!("scan/{digest:x}/{name}"));
    row["local"] = json!(true);
    Some(Found { path, row })
}

// Trust neither metadata nor model IDs from disk. Only restore known paths in scan roots.
fn restore(paths: Vec<PathBuf>, roots: &[PathBuf]) -> Vec<Found> {
    let mut seen = HashSet::new();
    paths
        .into_iter()
        .filter_map(|path| {
            let dir = path.parent()?;
            let name = path.file_name()?.to_str()?;
            if !roots.iter().any(|root| dir.starts_with(root))
                || !regular(&path)
                || !seen.insert(path.to_string_lossy().to_lowercase())
            {
                return None;
            }
            let meta = fs::metadata(&path).ok().filter(|m| m.is_file())?;
            let row = if name.to_ascii_lowercase().ends_with(".basalt") {
                json!({"file":name,"name":name,"engine":engine_installer::basalt_label(),
                "quant":crate::quant_of(name),"size":meta.len()})
            } else if !name.to_ascii_lowercase().ends_with(".gguf")
                || crate::discover::auxiliary(name)
            {
                return None;
            } else if crate::discover::shard(name).is_some() {
                gguf_models(dir)
                    .into_iter()
                    .find(|row| row["file"] == name)?
            } else {
                json!({"file":name,"name":name,"engine":"llama.cpp","quant":crate::quant_of(name),
                "size":meta.len(),"shards":1,"found":1})
            };
            scanned_row(dir, row)
        })
        .collect()
}

fn roots() -> Vec<PathBuf> {
    let mut roots = vec![data().join("models"), connection::default_gguf()];
    roots.extend(["models", "gguf"].into_iter().filter_map(connection::path));
    if let Some(home) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        for sub in [
            "Models",
            "Downloads",
            "Documents/Models",
            "Desktop/Models",
            ".lmstudio/models",
            ".cache/lm-studio/models",
            ".cache/huggingface/hub",
            ".cache/llama.cpp",
            ".ollama/models",
            "Jan/models",
            ".jan/models",
            "AppData/Local/nomic.ai/GPT4All",
            "AppData/Roaming/Jan/data/models",
        ] {
            roots.push(home.join(sub));
        }
    }
    for key in [
        "HF_HUB_CACHE",
        "LLAMA_CACHE",
        "OLLAMA_MODELS",
        "LM_STUDIO_MODELS",
    ] {
        roots.extend(std::env::var_os(key).map(PathBuf::from));
    }
    if let Some(home) = std::env::var_os("HF_HOME") {
        roots.push(PathBuf::from(home).join("hub"));
    }
    let drives = unsafe { GetLogicalDrives() };
    for i in 0..26 {
        if drives & (1 << i) == 0 {
            continue;
        }
        let drive = format!("{}:\\", (b'A' + i) as char);
        let wide: Vec<_> = drive.encode_utf16().chain([0]).collect();
        // Local removable or fixed volumes only.
        if !matches!(unsafe { GetDriveTypeW(wide.as_ptr()) }, 2 | 3) {
            continue;
        }
        for sub in [
            "models",
            "GGUF",
            "LLM",
            "LLMs",
            "AI/models",
            "AI/LLMs",
            "Downloads",
            "LM Studio/models",
            "llama.cpp/models",
            "text-generation-webui/models",
            "OllamaModels",
            "huggingface/hub",
        ] {
            roots.push(Path::new(&drive).join(sub));
        }
    }
    roots
}

pub(crate) fn regular(path: &Path) -> bool {
    path.is_absolute()
        && !path.to_string_lossy().starts_with(r"\\")
        && !path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        && !path.ancestors().any(boundary::skip)
}

fn search(roots: Vec<PathBuf>) -> Vec<Found> {
    let mut queue: VecDeque<_> = roots
        .into_iter()
        .filter(|p| regular(p))
        .map(|p| (p, 0))
        .collect();
    let mut seen = HashSet::new();
    let mut found = Vec::new();
    let mut budget = 100_000usize;
    while let Some((dir, depth)) = queue.pop_front() {
        if budget == 0 || seen.len() >= 4096 {
            break;
        }
        if !seen.insert(dir.to_string_lossy().to_lowercase()) || boundary::skip(&dir) {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut rows = Vec::new();
        let mut gguf = false;
        for entry in entries.flatten().take(budget) {
            budget -= 1;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let lower = name.to_ascii_lowercase();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                if depth < 6
                    && queue.len() < 4096
                    && !name.starts_with('.')
                    && !matches!(
                        lower.as_str(),
                        "node_modules"
                            | "target"
                            | "blobs"
                            | "prepared"
                            | "mtp"
                            | "adapters"
                            | "projector"
                    )
                    && !boundary::skip(&entry.path())
                {
                    queue.push_back((entry.path(), depth + 1));
                }
            } else if kind.is_file() && lower.ends_with(".gguf") {
                gguf = true;
            } else if kind.is_file() && lower.ends_with(".basalt") && !boundary::skip(&entry.path())
            {
                rows.push(
                    json!({"file":name,"name":name,"engine":engine_installer::basalt_label(),
                    "quant":crate::quant_of(&name),"size":entry.metadata().ok().map(|m|m.len())}),
                );
            }
        }
        if gguf {
            rows.extend(gguf_models(&dir));
        }
        found.extend(rows.into_iter().filter_map(|row| scanned_row(&dir, row)));
    }
    found
}

pub fn extend(rows: &mut Vec<Value>, rescan: bool) -> Result<(), String> {
    let fresh = rescan.then(|| search(roots()));
    let mut cache = FOUND.lock().map_err(|_| "Model scan unavailable")?;
    if let Some(results) = fresh {
        *cache = results;
        persist(&library(), &cache).map_err(|e| format!("Could not save the model list: {e}"))?;
    }
    let gguf = connection::path("gguf");
    let basalt = connection::path("models");
    let legacy = connection::old_gguf_folder();
    let mut promoted = HashSet::new();
    for item in cache.iter() {
        let configured = if item.row["engine"] == "llama.cpp" {
            &gguf
        } else {
            &basalt
        };
        if configured.as_ref().is_some_and(|p| {
            item.path
                .parent()
                .is_some_and(|d| d.as_os_str().eq_ignore_ascii_case(p.as_os_str()))
        }) {
            continue;
        }
        if item.path.parent() == legacy.as_deref() {
            promoted.insert(
                item.path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default(),
            );
        }
        rows.push(item.row.clone());
    }
    rows.retain(|row| {
        row["storageOnly"] != true || !promoted.contains(row["file"].as_str().unwrap_or_default())
    });
    Ok(())
}

pub fn forget(file: &str) {
    if let Ok(mut cache) = FOUND.lock() {
        let before = cache.len();
        cache.retain(|item| item.row["file"] != file);
        if before != cache.len() {
            let _ = persist(&library(), &cache);
        }
    }
}

// Never use an IPC argument as a path. Recheck every component at load time.
pub fn lookup(id: &str) -> Result<(Value, PathBuf), String> {
    let cache = FOUND.lock().map_err(|_| "Model scan unavailable")?;
    let item = cache
        .iter()
        .find(|f| f.row["file"] == id && regular(&f.path) && f.path.is_file())
        .ok_or("Model unavailable. Click Rescan and try again.")?;
    Ok((item.row.clone(), item.path.clone()))
}

#[cfg(test)]
pub fn fixture(dir: &Path) -> String {
    let item = search(vec![dir.to_owned()]).pop().unwrap();
    let id = item.row["file"].as_str().unwrap().to_owned();
    FOUND.lock().unwrap().push(item);
    id
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restart_restores_known_models_without_discovering_new_ones() {
        let root = data().join("library-test");
        let dir = root.join("models");
        fs::create_dir_all(&dir).unwrap();
        let file = root.join("model-library.json");
        let roots = vec![dir.clone()];
        fs::write(dir.join("first.gguf"), b"old").unwrap();
        fs::write(dir.join("second.basalt"), b"weights").unwrap();
        let first = search(roots.clone());
        persist(&file, &first).unwrap();
        fs::write(dir.join("new.gguf"), b"new").unwrap();
        let restored = restore(saved(&file), &roots);
        assert_eq!(restored.len(), 2);
        for item in &first {
            assert!(restored.iter().any(|old| old.row == item.row));
        }
        assert_eq!(search(roots.clone()).len(), 3);
        fs::remove_file(dir.join("first.gguf")).unwrap();
        let mut paths = saved(&file);
        fs::write(root.join("outside.gguf"), b"outside").unwrap();
        paths.extend([root.join("outside.gguf"), dir.join("../outside.gguf")]);
        let remaining = restore(paths, &roots);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].row["name"], "second.basalt");
        persist(&file, &[]).unwrap();
        assert!(saved(&file).is_empty());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn nested_models_are_local_and_deduplicated() {
        let root = data().join("scan-fixture");
        let child = root.join("author").join("model");
        fs::create_dir_all(&child).unwrap();
        for name in [
            "m-00001-of-00002.gguf",
            "m-00002-of-00002.gguf",
            "mmproj-m.gguf",
            "a.gguf.part",
        ] {
            fs::write(child.join(name), b"test").unwrap();
        }
        fs::write(root.join("m.basalt"), b"test").unwrap();
        let rows = search(vec![root.clone(), child]);
        assert_eq!(rows.len(), 2);
        assert!(rows.iter().all(|m| m.row["local"] == true));
        assert!(rows
            .iter()
            .any(|m| m.row["found"] == 2 && m.row["size"] == 8));
        assert!(lookup("scan/../fake.gguf").is_err());
        fs::remove_dir_all(root).unwrap();
    }
}
