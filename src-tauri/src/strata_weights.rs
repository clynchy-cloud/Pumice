//! Resolve Strata model data, never a profile, script, or whole directory.
use crate::{discover, read_json, scan};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

fn argument<'a>(profile: &'a Value, key: &str) -> Option<&'a str> {
    profile["args"]
        .as_array()?
        .windows(2)
        .find(|pair| pair[0] == key)?[1]
        .as_str()
}

fn paths(profile: &Value) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for key in [
        "--native",
        "--native-dense-gguf",
        "--ple-gguf",
        "--model",
        "-m",
    ] {
        if let Some(path) = argument(profile, key).map(PathBuf::from) {
            if path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf"))
            {
                files.push(path);
            }
        }
    }
    if let Some(map) = profile["own_gguf_files"].as_object() {
        for (key, value) in map {
            if key.starts_with("shard") {
                if let Some(path) = value.as_str().map(PathBuf::from) {
                    if path
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("gguf"))
                    {
                        files.push(path);
                    }
                }
            }
        }
    }
    if let Some(pack) = argument(profile, "--pack").map(Path::new) {
        if scan::regular(pack)
            && read_json(&pack.join(".strata-prepared.json"))
                .is_some_and(|m| m["tool"] == "iq_pack")
        {
            for name in ["dense.bin", "experts.bin"] {
                files.push(pack.join(name));
            }
        }
    }
    files
}

pub fn missing(profile: &Value) -> bool {
    let files = paths(profile);
    !files.is_empty()
        && files
            .iter()
            .all(|p| p.is_absolute() && matches!(p.try_exists(), Ok(false)))
}

fn weights(profile: &Value) -> BTreeMap<String, PathBuf> {
    let mut files = BTreeMap::new();
    let mut add = |path: PathBuf| {
        if scan::regular(&path) && path.is_file() {
            if let Ok(full) = fs::canonicalize(&path) {
                files.insert(full.to_string_lossy().to_lowercase(), path);
            }
        }
    };
    for path in paths(profile) {
        let Some(parent) = path.parent().filter(|dir| scan::regular(dir)) else {
            continue;
        };
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if discover::shard(name).is_some() {
            for entry in fs::read_dir(parent).into_iter().flatten().flatten() {
                let other = entry.file_name();
                if other
                    .to_str()
                    .is_some_and(|n| discover::same_model(name, n))
                {
                    add(entry.path());
                }
            }
        } else {
            add(path);
        }
    }
    files
}

pub fn resolve(base: &Path, file: &str) -> Result<Vec<PathBuf>, String> {
    let mut profiles = Vec::new();
    for group in ["launch", "install"] {
        let dir = base.join(group);
        if !dir.try_exists().map_err(|e| e.to_string())? {
            continue;
        }
        if !scan::regular(&dir) {
            return Err("Cannot verify Strata profile folder.".into());
        }
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let name = entry.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            if !lower.ends_with(".json")
                || [".choices.json", ".tune.json", ".bak.json"]
                    .iter()
                    .any(|end| lower.ends_with(end))
            {
                continue;
            }
            if !scan::regular(&entry.path()) {
                return Err("Cannot verify linked Strata profile.".into());
            }
            let profile = read_json(&entry.path())
                .ok_or("Cannot verify Strata profiles for shared weights.")?;
            profiles.push((format!("{group}/{name}"), profile));
        }
    }
    let (_, selected) = profiles
        .iter()
        .find(|(id, _)| id == file)
        .ok_or("Strata model unavailable. Rescan first.")?;
    let mut targets = BTreeMap::new();
    let mut shared = BTreeMap::new();
    for (id, other) in &profiles {
        let same = selected["model_name"]
            .as_str()
            .is_some_and(|n| !n.is_empty() && other["model_name"] == n)
            && argument(selected, "--pack") == argument(other, "--pack");
        if id == file || same {
            targets.extend(weights(other));
        } else {
            shared.extend(weights(other));
        }
    }
    targets.retain(|key, _| !shared.contains_key(key));
    if targets.is_empty() {
        return Err(
            "No exclusive local weights found. Check shared or missing files in Strata.".into(),
        );
    }
    Ok(targets.into_values().collect())
}
