use crate::{data, read_json, sanitize_slug, utc_stamps};
use serde_json::{json, Value};
use std::{fs, path::Path};

mod url_import;

const MAX_BYTES: usize = 256 * 1024;

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn parse_frontmatter(raw: &str) -> (Option<String>, Option<String>, String) {
    let trimmed = raw.trim();
    if let Some(rest) = trimmed
        .strip_prefix("---\r\n")
        .or_else(|| trimmed.strip_prefix("---\n"))
    {
        if let Some(end) = rest.find("\n---") {
            let header = &rest[..end];
            let body = rest[end + 4..].trim_start_matches(['\r', '\n']).trim();
            let mut name = None;
            let mut description = None;
            for line in header.lines() {
                if let Some((k, v)) = line.split_once(':') {
                    let val = v.trim().trim_matches(['"', '\'']).to_owned();
                    if val.is_empty() {
                        continue;
                    }
                    match k.trim().to_ascii_lowercase().as_str() {
                        "name" => name = Some(val),
                        "description" => description = Some(val),
                        _ => (),
                    }
                }
            }
            return (name, description, body.to_owned());
        }
    }
    (None, None, trimmed.to_owned())
}

pub fn list_in(dir: &Path) -> Result<Vec<Value>, String> {
    let ext_dir = dir.join("extensions");
    if !ext_dir.is_dir() {
        return Ok(Vec::new());
    }
    let mut items = Vec::new();
    for entry in fs::read_dir(&ext_dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            if let Some(v) = read_json(&path) {
                items.push(v);
            }
        }
    }
    items.sort_by(|a, b| {
        a["name"]
            .as_str()
            .unwrap_or("")
            .to_lowercase()
            .cmp(&b["name"].as_str().unwrap_or("").to_lowercase())
    });
    Ok(items)
}

fn parse_extension(filename: &str, content: &str) -> Result<Value, String> {
    if content.len() > MAX_BYTES {
        return Err("Skill or plugin file exceeds 256 KiB.".into());
    }
    if content.trim().is_empty() {
        return Err("Skill or plugin file is empty.".into());
    }
    let (iso, _) = utc_stamps();
    let lower = filename.to_ascii_lowercase();
    let record = if lower.ends_with(".json") {
        let parsed: Value =
            serde_json::from_str(content).map_err(|e| format!("Invalid plugin JSON: {e}"))?;
        let obj = parsed.as_object().ok_or("Plugin manifest must be a JSON object.")?;
        let name = obj
            .get("name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or("Plugin manifest requires a non-empty \"name\".")?;
        let kind = match obj.get("kind").and_then(Value::as_str) {
            Some("skill") => "skill",
            _ => "plugin",
        };
        let instructions = obj
            .get("instructions")
            .or_else(|| obj.get("system"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_owned();
        let prompts = obj
            .get("prompts")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if instructions.is_empty() && prompts.is_empty() {
            return Err("Plugin must define \"instructions\" or \"prompts\".".into());
        }
        let id = sanitize_slug(name, "plugin");
        json!({
            "id": id,
            "kind": kind,
            "name": name,
            "version": obj.get("version").and_then(Value::as_str).unwrap_or("1.0.0"),
            "description": obj.get("description").and_then(Value::as_str).unwrap_or(""),
            "instructions": instructions,
            "prompts": prompts,
            "enabled": true,
            "installedAt": iso,
            "sourceFile": filename
        })
    } else if lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".txt") {
        let (fm_name, fm_desc, body) = parse_frontmatter(content);
        if body.is_empty() {
            return Err("Skill instructions cannot be empty.".into());
        }
        let fallback = Path::new(filename)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("skill");
        let name = fm_name.unwrap_or_else(|| fallback.to_owned());
        let id = sanitize_slug(&name, "skill");
        json!({
            "id": id,
            "kind": "skill",
            "name": name,
            "version": "1.0.0",
            "description": fm_desc.unwrap_or_default(),
            "instructions": body,
            "prompts": [],
            "enabled": true,
            "installedAt": iso,
            "sourceFile": filename
        })
    } else {
        return Err("Unsupported format. Install a .json plugin or .md skill file.".into());
    };

    let id = record["id"].as_str().unwrap_or("ext").to_owned();
    if !valid_id(&id) {
        return Err("Invalid extension identifier.".into());
    }
    Ok(record)
}

pub fn install_in(
    dir: &Path,
    filename: &str,
    content: &str,
) -> Result<Value, String> {
    let mut record = parse_extension(filename, content)?;
    let id = record["id"].as_str().ok_or("Missing extension identifier.")?;
    let ext_dir = dir.join("extensions");
    fs::create_dir_all(&ext_dir).map_err(|e| e.to_string())?;
    let target = ext_dir.join(format!("{id}.json"));
    let temp = ext_dir.join(format!("{id}.tmp"));
    let file = fs::File::create(&temp).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&file, &record).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(&temp, &target).map_err(|e| e.to_string())?;
    record["path"] = json!(target.display().to_string());
    Ok(record)
}

pub fn toggle_in(dir: &Path, id: &str, enabled: bool) -> Result<Value, String> {
    if !valid_id(id) {
        return Err("Invalid extension identifier.".into());
    }
    let target = dir.join("extensions").join(format!("{id}.json"));
    let mut record = read_json(&target).ok_or("Extension not found.")?;
    record["enabled"] = Value::Bool(enabled);
    let temp = dir.join("extensions").join(format!("{id}.tmp"));
    let file = fs::File::create(&temp).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(&file, &record).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(&temp, &target).map_err(|e| e.to_string())?;
    Ok(record)
}

pub fn remove_in(dir: &Path, id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err("Invalid extension identifier.".into());
    }
    let target = dir.join("extensions").join(format!("{id}.json"));
    match fs::remove_file(&target) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

#[tauri::command]
pub async fn list_extensions() -> Result<Vec<Value>, String> {
    tauri::async_runtime::spawn_blocking(|| list_in(data()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn preview_url_extension(url: String) -> Result<Value, String> {
    // Include DNS lookup in the caller's deadline. The worker can only return a preview.
    let task = tauri::async_runtime::spawn_blocking(move || url_import::fetch(&url));
    tokio::time::timeout(std::time::Duration::from_secs(12), task)
        .await
        .map_err(|_| "Extension download timed out.")?
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn install_extension(filename: String, content: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || install_in(data(), &filename, &content))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn toggle_extension(id: String, enabled: bool) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || toggle_in(data(), &id, enabled))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn remove_extension(id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || remove_in(data(), &id))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skill_and_plugin_lifecycle() {
        let dir = std::env::temp_dir().join(format!("pumice-ext-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();

        let skill = install_in(
            &dir,
            "SKILL.md",
            "---\nname: rust-audit\ndescription: Strict Rust review\n---\nCheck unsafe blocks.",
        )
        .unwrap();
        assert_eq!(skill["id"], "rust-audit");
        assert_eq!(skill["kind"], "skill");
        assert_eq!(skill["description"], "Strict Rust review");
        assert_eq!(skill["instructions"], "Check unsafe blocks.");

        let plugin = install_in(
            &dir,
            "sql-helper.json",
            r#"{"name":"SQL Helper","version":"1.2.0","description":"Query tools","instructions":"Prefer parameterized SQL.","prompts":[{"name":"Explain query","body":"Explain {{sql}}"}]}"#,
        )
        .unwrap();
        assert_eq!(plugin["id"], "sql-helper");
        assert_eq!(plugin["kind"], "plugin");
        assert_eq!(plugin["prompts"].as_array().unwrap().len(), 1);

        let all = list_in(&dir).unwrap();
        assert_eq!(all.len(), 2);

        let toggled = toggle_in(&dir, "rust-audit", false).unwrap();
        assert_eq!(toggled["enabled"], false);

        assert!(remove_in(&dir, "../escape").is_err());
        assert!(install_in(&dir, "bad.exe", "nope").is_err());
        assert!(install_in(&dir, "huge.md", &"a".repeat(MAX_BYTES + 1)).is_err());

        remove_in(&dir, "rust-audit").unwrap();
        assert_eq!(list_in(&dir).unwrap().len(), 1);

        fs::remove_dir_all(dir).unwrap();
    }
}
