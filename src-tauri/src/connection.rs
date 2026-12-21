use crate::{adapters, data};
use serde_json::{json, Value};
use std::{collections::BTreeMap, path::PathBuf};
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
// Settings load once per launch. Folders and engines chosen through a button apply straight away.
static LIVE: std::sync::RwLock<BTreeMap<String, Option<PathBuf>>> = std::sync::RwLock::new(BTreeMap::new());
pub fn path(key: &str) -> Option<PathBuf> {
    or_default(key, chosen(key))
}
// Downloads and scanning need a GGUF folder before anyone has picked one.
fn or_default(key: &str, chosen: Option<PathBuf>) -> Option<PathBuf> {
    chosen.or_else(|| (key == "gguf").then(default_gguf))
}
pub(crate) fn default_gguf() -> PathBuf {
    data().join("models").join("gguf")
}
// The names of the fields on the settings page, for messages.
pub(crate) fn label(key: &str) -> &'static str {
    match key {
        "basalt" => "Basalt binary",
        "models" => "Basalt models",
        "strata" => "Strata launcher",
        "strataData" => "Strata data",
        "profiles" => "Strata profiles",
        "llamaBinary" => "llama-server",
        "gguf" => "GGUF models",
        "backup" => "Backup folder",
        _ => "this setting",
    }
}
// Held by tests that change the shared data folder or the live settings.
#[cfg(test)]
pub(crate) static SHARED: std::sync::Mutex<()> = std::sync::Mutex::new(());
// Earlier versions saved GGUF files in the Basalt folder when no GGUF folder was set.
#[cfg(windows)]
pub(crate) fn old_gguf_folder() -> Option<PathBuf> {
    if chosen("gguf").is_some() {
        return None;
    }
    path("models")
}
// Only what the user set, without the default.
fn chosen(key: &str) -> Option<PathBuf> {
    if let Some(chosen) = LIVE.read().ok().and_then(|live| live.get(key).cloned()) {
        return chosen;
    }
    adapters::settings()[key]
        .as_str()
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}
#[tauri::command]
pub fn connection_info() -> Value {
    let mut config = adapters::settings().clone();
    if let Ok(live) = LIVE.read() {
        for (key, path) in live.iter() {
            config[key] = json!(path);
        }
    }
    config["first"] = json!(!data().join("connections.json").exists());
    config
}
#[tauri::command]
pub async fn pick_path(window: tauri::WebviewWindow, folder: bool, initial: Option<PathBuf>) -> Result<Option<PathBuf>, String> {
    native_picker(Some(window), folder, initial).await
}

fn picker_directory(initial: Option<PathBuf>) -> Option<PathBuf> {
    initial.filter(|p| p.is_absolute() && p.is_dir())
}

async fn native_picker(window: Option<tauri::WebviewWindow>, folder: bool, initial: Option<PathBuf>) -> Result<Option<PathBuf>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut dlg = rfd::FileDialog::new();
        if let Some(owner) = window.as_ref() { dlg = dlg.set_parent(owner); }
        if let Some(dir) = picker_directory(initial) { dlg = dlg.set_directory(dir); }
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
// Saving one path must not rewrite other fields or credentials. An empty path removes the setting.
fn store_folder(file: &std::path::Path, key: &str, folder: &str) -> Result<(), String> {
    store(file, &[(key, folder)], false)
}
fn store(file: &std::path::Path, paths: &[(&str, &str)], local: bool) -> Result<(), String> {
    let mut config = if file.try_exists().map_err(|e| e.to_string())? {
        crate::read_json(file).ok_or("Cannot read connection settings")?
    } else {
        json!({"kind":"managed"})
    };
    let object = config.as_object_mut().ok_or("Invalid connection settings")?;
    for (key, folder) in paths {
        let folder = folder.trim();
        if folder.is_empty() {
            object.remove(*key);
        } else if std::path::Path::new(folder).is_absolute() {
            object.insert((*key).into(), json!(folder));
        } else {
            return Err(format!("Enter the full path for “{}”, starting with the drive.", label(key)));
        }
    }
    // An engine that Pumice starts needs the local backend. A saved server address stays in place.
    if local {
        object.insert("kind".into(), json!("managed"));
    }
    crate::tools::write_atomic(file, &config)
}
// Saves paths and starts using them without a restart.
pub(crate) fn adopt(paths: &[(&str, Option<PathBuf>)], local: bool) -> Result<(), String> {
    let mut text = Vec::new();
    for (key, path) in paths {
        let value = path.as_deref().map_or(Some(""), |p| p.to_str());
        text.push((*key, value.ok_or("Choose a folder with a readable name.")?));
    }
    store(&data().join("connections.json"), &text, local)?;
    let mut live = LIVE.write().map_err(|_| "Settings unavailable")?;
    live.extend(paths.iter().map(|(key, path)| ((*key).to_owned(), path.clone())));
    Ok(())
}
#[tauri::command]
pub fn configure_backup(folder: String) -> Result<(), String> {
    store_folder(&data().join("connections.json"), "backup", &folder)
}
#[tauri::command]
pub async fn pick_gguf_folder() -> Result<Option<PathBuf>, String> {
    pick_models("gguf").await
}
#[tauri::command]
pub async fn pick_basalt_folder() -> Result<Option<PathBuf>, String> {
    pick_models("models").await
}
async fn pick_models(key: &str) -> Result<Option<PathBuf>, String> {
    let Some(folder) = native_picker(None, true, None).await? else {
        return Ok(None);
    };
    if crate::boundary::skip(&folder) {
        return Err("Choose a regular folder, not a link or junction.".into());
    }
    adopt(&[(key, Some(folder.clone()))], false)?;
    Ok(Some(folder))
}

// Only these typed settings can become llama-server arguments.
pub fn tuning_args(profile: &Value) -> Result<Vec<String>, String> {
    let mut args = Vec::new();
    for (key, value) in profile.as_object().ok_or("Invalid llama.cpp settings")? {
        let (flag, min, max) = match key.as_str() {
            "draft" => ("--spec-draft-n-max", 1, 16),
            "experts" => ("--n-cpu-moe", 1, 1024),
            "layers" => ("--gpu-layers", 0, 1024),
            "threads" => ("--threads", 1, 512),
            "context" => ("--ctx-size", 256, 16_777_216),
            "allExperts" if value == true && profile.get("experts").is_none() => {
                args.push("--cpu-moe".into());
                continue;
            }
            "flash" if value == true => {
                args.extend(["--flash-attn".into(), "on".into()]);
                continue;
            }
            "cache" if matches!(value.as_str(), Some("q8_0" | "q5_1" | "q5_0" | "q4_1" | "q4_0")) && profile["flash"] == true => {
                for flag in ["--cache-type-k", "--cache-type-v"] {
                    args.extend([flag.into(), value.as_str().unwrap().to_owned()]);
                }
                continue;
            }
            _ => return Err(format!("Invalid llama.cpp setting: {key}. Reset this model's tuning.")),
        };
        let n = value.as_u64().filter(|n| (min..=max).contains(n))
            .ok_or_else(|| format!("{key} must be a whole number from {min} to {max}."))?;
        if key == "draft" { args.extend(["--spec-type".into(), "draft-mtp".into()]); }
        args.extend([flag.into(), n.to_string()]);
    }
    Ok(args)
}

// Only these typed settings reach a Basalt config or a Strata launch profile. Both engines use these flag names.
pub fn engine_tuning(profile: &Value, strata: bool) -> Result<Vec<(&'static str, Value)>, String> {
    let mut settings = Vec::new();
    for (key, value) in profile.as_object().ok_or("Invalid engine settings")? {
        let (flag, range) = match key.as_str() {
            "context" => ("max-context", Some((256, 16_777_216))),
            "spec" => ("spec", Some((0, 16))),
            "vramReserve" => ("vram-reserve-mib", Some((0, 262_144))),
            "ramReserve" if !strata => ("ram-reserve-mib", Some((0, 4_194_304))),
            "ramKeep" if strata => ("ram-keep-gib", Some((0, 4096))),
            "kv" if matches!(value.as_str(), Some("fp16" | "int8" | "nvfp4" | "k8v4" | "k8v5" | "fp8")) => ("kv", None),
            "drafter" if !strata && matches!(value.as_str(), Some("mtp" | "dflash2" | "dmtp")) => ("drafter", None),
            _ => return Err(format!("Invalid model setting: {key}. Reset this model's settings.")),
        };
        let value = match range {
            Some((min, max)) => json!(value.as_u64().filter(|n| (min..=max).contains(n))
                .ok_or_else(|| format!("{key} must be a whole number from {min} to {max}."))?),
            None => value.clone(),
        };
        settings.push((flag, value));
    }
    Ok(settings)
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
    if let Some(profiles) = config.get("llamaTuning") {
        for profile in profiles.as_object().ok_or("Invalid llama.cpp profiles")?.values() {
            tuning_args(profile)?;
        }
        clean["llamaTuning"] = profiles.clone();
    }
    for (key, strata) in [("basaltTuning", false), ("strataTuning", true)] {
        if let Some(profiles) = config.get(key) {
            for profile in profiles.as_object().ok_or("Invalid model settings")?.values() {
                engine_tuning(profile, strata)?;
            }
            clean[key] = profiles.clone();
        }
    }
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
                return Err(format!("Enter the full path for “{}”, starting with the drive.", label(key)));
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
    #[test]
    fn engine_tuning_is_typed_per_engine() {
        let basalt = engine_tuning(&json!({"context":65536,"kv":"int8","spec":8,"drafter":"dflash2","vramReserve":1664,"ramReserve":6144}), false).unwrap();
        assert!(basalt.contains(&("max-context", json!(65536))) && basalt.contains(&("drafter", json!("dflash2"))));
        assert!(engine_tuning(&json!({"ramKeep":5,"kv":"nvfp4","spec":0}), true).unwrap().contains(&("ram-keep-gib", json!(5))));
        for (bad, strata) in [(json!({"context":1}), false), (json!({"kv":"q4_0"}), true), (json!({"drafter":"mtp"}), true),
            (json!({"ramKeep":5}), false), (json!({"ramReserve":5}), true), (json!({"spec":17}), false), (json!({"--host":"x"}), false)] {
            assert!(engine_tuning(&bad, strata).is_err(), "{bad}");
        }
    }
    #[test]
    fn llama_tuning_is_opt_in_and_bounded() {
        assert!(tuning_args(&json!({})).unwrap().is_empty());
        let args = tuning_args(&json!({"draft":3,"experts":12,"flash":true,"cache":"q8_0","threads":8,"layers":0,"context":32768})).unwrap();
        for pair in [["--spec-type","draft-mtp"],["--spec-draft-n-max","3"],["--n-cpu-moe","12"],
            ["--flash-attn","on"],["--cache-type-k","q8_0"],["--cache-type-v","q8_0"],
            ["--threads","8"],["--gpu-layers","0"],["--ctx-size","32768"]] {
            assert!(args.windows(2).any(|w| w == pair));
        }
        assert_eq!(tuning_args(&json!({"allExperts":true})).unwrap(), ["--cpu-moe"]);
        assert!(tuning_args(&json!({"flash":true,"cache":"q5_1"})).unwrap().windows(2).any(|w| w == ["--cache-type-v","q5_1"]));
        for bad in [json!({"draft":0}),json!({"threads":1.5}),json!({"context":0}),json!({"--host":"example"}),
            json!({"experts":1,"allExperts":true}),json!({"cache":"q4_0"}),json!({"cache":"iq4_nl","flash":true}),json!({"layers":"all"})] {
            assert!(tuning_args(&bad).is_err());
        }
    }
    use super::*;
    #[test]
    fn picker_only_seeds_existing_directories() {
        let dir = std::env::temp_dir();
        assert_eq!(picker_directory(Some(dir.clone())), Some(dir));
        assert!(picker_directory(Some(std::env::current_exe().unwrap())).is_none());
        assert!(picker_directory(None).is_none());
    }

    #[test]
    fn gguf_folder_has_a_default() {
        let custom = std::env::temp_dir();
        assert_eq!(or_default("gguf", None), Some(data().join("models").join("gguf")));
        assert_eq!(or_default("gguf", Some(custom.clone())), Some(custom));
        assert_eq!(or_default("models", None), None);
    }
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
        assert!(store_folder(&file, "gguf", "relative").unwrap_err().contains("“GGUF models”"));
        // Switching to a local engine keeps the server address for later.
        store(&file, &[("llamaBinary", &models), ("gguf", "")], true).unwrap();
        assert_eq!(crate::read_json(&file).unwrap(),
            json!({"kind":"managed","url":"http://127.0.0.1:1","backup":"B","llamaBinary":models}));
        std::fs::write(&file, "{").unwrap();
        assert!(store_folder(&file, "gguf", &models).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
