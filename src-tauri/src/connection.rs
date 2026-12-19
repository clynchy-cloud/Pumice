use crate::{adapters, data};
use serde_json::{json, Value};
use std::path::PathBuf;
#[cfg(not(windows))]
pub const CREATE_NO_WINDOW: u32 = 0;
#[cfg(not(windows))]
pub trait ProcessFlags {
    fn creation_flags(&mut self, _: u32) -> &mut Self {
        self
    }
}
#[cfg(not(windows))]
impl ProcessFlags for std::process::Command {}
#[cfg(windows)]
pub fn windows_tool(name: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").expect("Windows system directory"))
        .join("System32")
        .join(name)
}
#[cfg(windows)]
pub fn powershell() -> PathBuf {
    windows_tool(r"WindowsPowerShell\v1.0\powershell.exe")
}
#[cfg(not(windows))]
pub fn powershell() -> PathBuf {
    PathBuf::from("pwsh")
}
// Settings load once per launch. A folder picked in Discover applies straight away.
static GGUF: std::sync::RwLock<Option<PathBuf>> = std::sync::RwLock::new(None);
pub fn path(key: &str) -> Option<PathBuf> {
    if key == "gguf" {
        if let Some(folder) = GGUF.read().ok().and_then(|p| p.clone()) {
            return Some(folder);
        }
    }
    adapters::settings()[key]
        .as_str()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}
#[tauri::command]
pub fn connection_info() -> Value {
    let mut config = adapters::settings().clone();
    config["first"] = json!(!data().join("connections.json").exists());
    config
}
#[tauri::command]
pub async fn pick_path(folder: bool) -> Result<Option<PathBuf>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let dlg = rfd::FileDialog::new();
        if folder {
            dlg.pick_folder()
        } else {
            dlg.add_filter("Engine", &["exe", "cmd"]).pick_file()
        }
    })
    .await
    .map_err(|e| e.to_string())
}
#[tauri::command]
pub async fn probe() -> Result<Vec<Value>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let c = crate::transport::client(2)?;
        let mut results = vec![];
        for (port, path, kind) in [
            (8080, "/v1/models", "compatible"),
            (1234, "/api/v1/models", "studio"),
            (11434, "/api/tags", "ollama"),
        ] {
            let url = format!("http://127.0.0.1:{port}");
            let get = |p: &str| {
                c.get(format!("{url}{p}"))
                    .send()
                    .ok()?
                    .error_for_status()
                    .ok()?
                    .json::<Value>()
                    .ok()
            };
            if let Some(info) = get(path) {
                if !info["data"].is_array() && !info["models"].is_array() {
                    continue;
                }
                let mut detected = kind;
                if port == 8080 {
                    if crate::transport::identify().is_some() {
                        detected = "managed"
                    } else if get("/props")
                        .is_some_and(|v| v["default_generation_settings"].is_object())
                    {
                        detected = "llama"
                    }
                }
                results.push(json!({"kind":detected,"url":url}))
            }
        }
        Ok(results)
    })
    .await
    .map_err(|e| e.to_string())?
}
// Saving one folder must not rewrite engine fields or credentials.
fn store_folder(file: &std::path::Path, key: &str, folder: &str) -> Result<(), String> {
    let mut config = if file.try_exists().map_err(|e| e.to_string())? {
        crate::read_json(file).ok_or("Cannot read connection settings")?
    } else {
        json!({"kind":"managed"})
    };
    let object = config.as_object_mut().ok_or("Invalid connection settings")?;
    let folder = folder.trim();
    if folder.is_empty() {
        object.remove(key);
    } else if std::path::Path::new(folder).is_absolute() {
        object.insert(key.into(), json!(folder));
    } else {
        return Err(format!("Use an absolute {key} path"));
    }
    crate::tools::write_atomic(file, &config)
}
#[tauri::command]
pub fn configure_backup(folder: String) -> Result<(), String> {
    store_folder(&data().join("connections.json"), "backup", &folder)
}
#[tauri::command]
pub async fn pick_gguf_folder() -> Result<Option<PathBuf>, String> {
    let Some(folder) = pick_path(true).await? else {
        return Ok(None);
    };
    if crate::boundary::skip(&folder) {
        return Err("Choose a regular folder, not a link or junction.".into());
    }
    let text = folder.to_str().ok_or("Choose a folder with a readable name.")?;
    store_folder(&data().join("connections.json"), "gguf", text)?;
    *GGUF.write().map_err(|_| "Settings unavailable")? = Some(folder.clone());
    Ok(Some(folder))
}

#[tauri::command]
pub fn configure(config: Value, secret: Option<String>, clear: bool) -> Result<(), String> {
    let kind = config["kind"].as_str().ok_or("Choose an engine")?;
    if !matches!(
        kind,
        "managed" | "ollama" | "studio" | "llama" | "compatible" | "strata" | "basalt"
    ) {
        return Err("Invalid engine".into());
    }
    let mut clean = json!({"kind":kind,"context":config["context"].as_u64().filter(|n|(256..=16777216).contains(n))});
    if kind != "managed" {
        let url = config["url"].as_str().ok_or("Server URL required")?.trim();
        adapters::validate(url)?;
        clean["url"] = json!(url);
    }
    for key in [
        "models",
        "profiles",
        "backup",
        "strata",
        "strataData",
        "basalt",
        "gguf",
        "llamaBinary",
    ] {
        if let Some(v) = config[key]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if !std::path::Path::new(v).is_absolute() {
                return Err(format!("Use an absolute path for {key}"));
            }
            clean[key] = json!(v)
        }
    }
    if let Some(url) = clean["url"].as_str() {
        let key = secret.as_deref().unwrap_or("").trim();
        crate::credentials::save(url, key, clear)?;
        let old = crate::read_json(&data().join("connections.json")).unwrap_or_default();
        clean["auth"] =
            json!(!clear && (!key.is_empty() || old["url"] == url && old["auth"] == true));
    }
    crate::tools::write_atomic(&data().join("connections.json"), &clean)
}

// Managed engines share one loopback port.
#[cfg(not(test))]
pub fn port() -> u16 {
    8080
}
// Tests pick a free port, so a live engine on 8080 is neither touched nor in the way.
#[cfg(test)]
pub fn port() -> u16 {
    static PORT: std::sync::OnceLock<u16> = std::sync::OnceLock::new();
    *PORT.get_or_init(|| match std::env::var("PUMICE_TEST_PORT") {
        Ok(v) => v.parse().expect("PUMICE_TEST_PORT must be a port number"),
        Err(_) => std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn storing_a_folder_keeps_other_settings() {
        let dir = std::env::temp_dir().join(format!("pumice-folder-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).unwrap();
        let file = dir.join("connections.json");
        let models = std::env::temp_dir().display().to_string();
        store_folder(&file, "gguf", &models).unwrap();
        assert_eq!(crate::read_json(&file).unwrap(), json!({"kind":"managed","gguf":models}));
        let before = json!({"kind":"ollama","url":"http://127.0.0.1:1","backup":"B"});
        std::fs::write(&file, before.to_string()).unwrap();
        store_folder(&file, "gguf", &models).unwrap();
        let mut after = before;
        after["gguf"] = json!(models);
        assert_eq!(crate::read_json(&file).unwrap(), after);
        assert!(store_folder(&file, "gguf", "relative").is_err());
        std::fs::write(&file, "{").unwrap();
        assert!(store_folder(&file, "gguf", &models).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
