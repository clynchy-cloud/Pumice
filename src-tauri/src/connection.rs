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
pub fn path(key: &str) -> Option<PathBuf> {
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
// Saving the backup destination must not rewrite engine fields or credentials.
#[tauri::command]
pub fn configure_backup(folder: String) -> Result<(), String> {
    let path = data().join("connections.json");
    let mut config = if path.try_exists().map_err(|e| e.to_string())? {
        crate::read_json(&path).ok_or("Cannot read connection settings")?
    } else {
        json!({"kind":"managed"})
    };
    let object = config.as_object_mut().ok_or("Invalid connection settings")?;
    let folder = folder.trim();
    if folder.is_empty() {
        object.remove("backup");
    } else if std::path::Path::new(folder).is_absolute() {
        object.insert("backup".into(), json!(folder));
    } else {
        return Err("Use an absolute backup path".into());
    }
    crate::tools::write_atomic(&path, &config)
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
