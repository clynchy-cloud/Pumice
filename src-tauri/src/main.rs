#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod adapters;
mod agents;
mod boundary;
mod connection;
mod credentials;
mod desktop;
mod discover;
#[cfg(windows)]
mod engine;
#[cfg(not(windows))]
#[path = "remote.rs"]
mod engine;
mod engine_installer;
mod hermes;
mod extensions;
mod knowledge;
mod uninstall;
#[cfg(windows)]
mod listener;
#[cfg(windows)]
mod scan;
#[cfg(windows)]
mod strata_weights;
mod preview;
mod three_files;
mod recovery;
mod speech;
mod storage;
mod tools;
mod transport;
mod updates;
mod workspace;
use serde_json::{json, Value};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{LazyLock, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};

fn backups() -> &'static Path {
    static PATH: LazyLock<PathBuf> =
        LazyLock::new(|| connection::path("backup").unwrap_or_else(|| data().join("backups")));
    &PATH
}
static LOCK: Mutex<()> = Mutex::new(());
// A portable.txt beside the exe keeps every file in that folder. So does a data folder,
// except the default one, which sits beside the exe in a normal installation.
fn portable_data(dir: &Path, default: &Path) -> Option<PathBuf> {
    let data = dir.join("data");
    let installed = || matches!((data.canonicalize(), default.canonicalize()), (Ok(a), Ok(b)) if a == b);
    (dir.join("portable.txt").is_file() || (data.is_dir() && !installed())).then_some(data)
}
static PORTABLE: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
    let dir = std::env::current_exe().ok()?.parent()?.to_owned();
    if let Some(data) = portable_data(&dir, &DEFAULT_DATA) {
        return Some(data);
    }
    let project = dir.ancestors().nth(3)?;
    (project.join("src-tauri/Cargo.toml").is_file() && project.join("data").is_dir())
        .then(|| project.join("data"))
});
// Tells portable folders apart from each other and from the main app.
fn portable_id() -> Option<String> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hash = DefaultHasher::new();
    PORTABLE.as_deref()?.hash(&mut hash);
    Some(format!("portable-{:x}", hash.finish()))
}
static DEFAULT_DATA: LazyLock<PathBuf> = LazyLock::new(|| {
    if cfg!(test) {
        return std::env::temp_dir().join(format!("pumice-test-{}", std::process::id()));
    }
    std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|v| PathBuf::from(v).join(".local/share")))
        .expect("No user data directory")
        .join("Pumice")
        .join("data")
});
fn data() -> &'static Path {
    if cfg!(test) {
        return &DEFAULT_DATA;
    }
    PORTABLE.as_deref().unwrap_or(&DEFAULT_DATA)
}

fn utc_stamps() -> (String, String) {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let hour = rem / 3600;
    let min = (rem % 3600) / 60;
    let sec = rem % 60;
    // Civil date from Unix days (Howard Hinnant algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    (
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}Z"),
        format!("{year:04}{month:02}{day:02}-{hour:02}{min:02}{sec:02}"),
    )
}

fn sanitize_slug(input: &str, fallback: &str) -> String {
    let mut out = String::new();
    let mut dash = false;
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            dash = false;
        } else if !out.is_empty() && !dash {
            out.push('-');
            dash = true;
        }
        if out.len() >= 48 {
            break;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        fallback.to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn create_unique(dir: &Path, stem: &str, ext: &str) -> Result<(PathBuf, fs::File), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    for n in 0u32..1000 {
        let name = if n == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem}-{n}.{ext}")
        };
        let path = dir.join(name);
        match fs::File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
    Err("Could not allocate a unique filename.".into())
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

// GGUF files directly inside a folder. A split model is one entry, named by its first shard.
fn gguf_models(folder: &Path) -> Vec<Value> {
    let mut sets: std::collections::BTreeMap<String, Vec<(String, u64)>> = Default::default();
    for item in fs::read_dir(folder).into_iter().flatten().flatten() {
        let file = item.file_name().to_string_lossy().into_owned();
        if !file.to_lowercase().ends_with(".gguf")
            || discover::auxiliary(&file)
            || boundary::skip(&item.path())
        {
            continue;
        }
        let Some(meta) = item.metadata().ok().filter(|m| m.is_file()) else {
            continue;
        };
        let key = discover::shard(&file)
            .map_or(file.clone(), |(stem, _, of)| format!("{stem}-{of}"));
        sets.entry(key.to_lowercase()).or_default().push((file, meta.len()));
    }
    sets.into_values()
        .map(|mut files| {
            files.sort();
            let file = files[0].0.clone();
            let (name, shards) = discover::shard(&file)
                .map_or((file.clone(), 1), |(stem, _, of)| (format!("{stem}.gguf"), of));
            json!({"engine":"llama.cpp","name":name,"file":file,"local":cfg!(windows),
                "quant":quant_of(&file),"size":files.iter().map(|f|f.1).sum::<u64>(),
                "shards":shards,"found":files.len()})
        })
        .collect()
}
fn quant_of(file: &str) -> Option<String> {
    Some(discover::quant(file)).filter(|q| q != "Other")
}

fn models() -> Vec<Value> {
    let mut list = Vec::new();
    if let Some(basalt) = connection::path("models") {
        let config = read_json(&basalt.join("basalt_config.json")).unwrap_or_default();
        for entry in fs::read_dir(basalt).into_iter().flatten().flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if file.to_lowercase().ends_with(".basalt") && entry.path().is_file() && !boundary::skip(&entry.path()) {
                let alias = config["models"]
                    .as_array()
                    .and_then(|a| a.iter().find(|m| m["model"].as_str().and_then(|s|Path::new(s).file_name())==entry.path().file_name()))
                    .and_then(|m| m["alias"].as_str());
                list.push(json!({"engine":engine_installer::basalt_label(),"name":alias.unwrap_or(&file),"file":file,"local":cfg!(windows),
                    "quant":quant_of(&file),"size":entry.metadata().ok().map(|m|m.len())}));
            }
        }
    }
    if let Some(folder) = connection::path("gguf") {
        list.extend(gguf_models(&folder));
    }
    let mut seen = HashSet::new();
    let mut weights = HashSet::new();
    let Some(base) = connection::path("profiles") else {
        return list;
    };
    for folder in ["launch", "install"] {
        for entry in fs::read_dir(base.join(folder))
            .into_iter()
            .flatten()
            .flatten()
        {
            let file = entry.file_name().to_string_lossy().into_owned();
            let lower = file.to_lowercase();
            if !lower.ends_with(".json")
                || [".choices.json", ".tune.json", ".bak.json"]
                    .iter()
                    .any(|s| lower.ends_with(s))
            {
                continue;
            }
            let Some(profile) = read_json(&entry.path()) else {
                continue;
            };
            #[cfg(windows)]
            if strata_weights::missing(&profile) {
                continue;
            }
            let id = profile["model_name"].as_str().unwrap_or(&file);
            let args = profile["args"].as_array();
            let argument = |key: &str| args?.windows(2).find(|a| a[0] == key)?[1].as_str();
            let identity = argument("--native")
                .zip(argument("--ple-gguf"))
                .map(|(native, ple)| {
                    let digest = argument("--pack")
                        .and_then(|dir| read_json(&Path::new(dir).join(".strata-prepared.json")))
                        .and_then(|v| v["source"]["digest"].as_str().map(String::from))
                        .unwrap_or_default();
                    (native.to_lowercase(), ple.to_lowercase(), digest)
                });
            // shortcut: only profiles with a prepared pack report a size, read the GGUF shards if packless profiles appear.
            let size = argument("--pack")
                .and_then(|dir| read_json(&Path::new(dir).join(".strata-prepared.json")))
                .and_then(|v| v["source"]["size"].as_u64());
            if seen.insert(id.to_lowercase()) && identity.is_none_or(|key| weights.insert(key)) {
                list.push(json!({"engine":"Strata","local":cfg!(windows),"modelId":id,"name":profile["display_name"].as_str().unwrap_or(id),"file":format!("{folder}/{file}"),"size":size}));
            }
        }
    }
    list
}

fn read_state(dir: &Path) -> Result<Value, String> {
    storage::workspace_in(dir, true)
}
fn write_state(dir: &Path, state: &Value) -> Result<(), String> {
    storage::save_in(dir, state)
}
fn put_state(dir: &Path, state: &Value) -> Result<(), String> {
    storage::restore(dir, state)
}
#[tauri::command]
async fn workspace() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let _guard = LOCK.lock().map_err(|e| e.to_string())?;
        storage::workspace_in(data(), false)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
async fn save(state: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = LOCK.lock().map_err(|e| e.to_string())?;
        write_state(data(), &state)?;
        Ok(json!(true))
    })
    .await
    .map_err(|e| e.to_string())?
}

fn snapshot(dir: &Path, dest: &Path, stem: &str) -> Result<String, String> {
    if !dest.parent().is_some_and(Path::is_dir) {
        return Err("Backup drive unavailable. Local data stays on this device.".into());
    }
    let mut data = read_state(dir)?;
    if data.is_null() {
        return Err("Nothing saved yet.".into());
    }
    let (iso, compact) = utc_stamps();
    if let Some(obj) = data.as_object_mut() {
        let chat_count = obj
            .get("chats")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        let selected = obj
            .get("selected")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        obj.insert(
            "backupMetadata".into(),
            json!({
                "backedUpAt": iso,
                "appVersion": env!("CARGO_PKG_VERSION"),
                "selectedModel": selected,
                "chatCount": chat_count
            }),
        );
    }
    let (path, file) = create_unique(dest, &format!("{stem}-{compact}"), "json")?;
    serde_json::to_writer_pretty(&file, &data).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

fn write_export(dest: &Path, name: &str, ext: &str, content: &str) -> Result<String, String> {
    if !matches!(ext, "md" | "json") {
        return Err("Unsupported export format.".into());
    }
    if !dest.parent().is_some_and(Path::is_dir) {
        return Err("Backup drive unavailable. Active chats remain on this device.".into());
    }
    let (_, compact) = utc_stamps();
    let slug = sanitize_slug(name, "chat");
    let exports_dir = dest.join("exports");
    let (path, mut file) = create_unique(&exports_dir, &format!("{slug}-{compact}"), ext)?;
    file.write_all(content.as_bytes())
        .map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

fn write_archive(dir: &Path, chat_id: &str, archive: &Value) -> Result<String, String> {
    let (_, compact) = utc_stamps();
    let slug = sanitize_slug(chat_id, "chat");
    let archives_dir = dir.join("archives");
    let (path, file) = create_unique(
        &archives_dir,
        &format!("compaction-{slug}-{compact}"),
        "json",
    )?;
    serde_json::to_writer_pretty(&file, archive).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    Ok(path.display().to_string())
}

#[tauri::command]
async fn backup() -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let _guard = LOCK.lock().map_err(|e| e.to_string())?;
        snapshot(data(), backups(), "pumice")
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn export_chat(name: String, ext: String, content: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || write_export(backups(), &name, &ext, &content))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn backup_available() -> bool {
    backups().parent().is_some_and(Path::is_dir)
}

#[tauri::command]
async fn archive_compaction(chat_id: String, archive: Value) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || write_archive(data(), &chat_id, &archive))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
fn notify_attention(window: tauri::Window) {
    let _ = window.request_user_attention(Some(tauri::UserAttentionType::Informational));
}

fn main() {
    use tauri::Manager;
    let mut context = tauri::generate_context!();
    if let Some(id) = portable_id() {
        // Separate browser profile and single-instance name for each portable folder.
        std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", data().join("webview"));
        context.config_mut().identifier += &format!(".{id}");
    }
    // A sandboxed child can still receive WebView2 initialization scripts.
    // Require a per-launch capability delivered to the app document alone.
    let mut random = [0u8; 32];
    getrandom::fill(&mut random).expect("OS randomness unavailable");
    let token: String = random.iter().map(|v| format!("{v:02x}")).collect();
    // The second window gets a private message channel, never the desktop IPC token.
    getrandom::fill(&mut random).expect("OS randomness unavailable");
    let quick: String = random.iter().map(|v| format!("{v:02x}")).collect();
    let local = if cfg!(debug_assertions) {
        "http://127.0.0.1:1420"
    } else if cfg!(windows) {
        "http://tauri.localhost"
    } else {
        "tauri://localhost"
    };
    let bootstrap = format!(
        r#"if(window.top===window && location.href.startsWith('{local}/')){{
          const main=location.pathname==='/'||location.pathname==='/index.html';
          if(main)Object.defineProperty(window,'__pumiceWindow',{{value:'{token}'}});
          if(main||location.pathname==='/quick.html')Object.defineProperty(window,'__pumiceQuick',{{value:'{quick}'}});
        }}"#
    );
    let commands: Box<dyn Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync> =
        Box::new(tauri::generate_handler![
            uninstall::model_delete_info,
            uninstall::delete_model,
            uninstall::cancel_model_delete,
            discover::discover_search,
            discover::discover_files,
            discover::speed_inputs,
            discover::discover_download,
            discover::discover_cancel,
            discover::open_repo,
            discover::open_link,
            engine_installer::engine_catalog,
            engine_installer::engine_release,
            engine_installer::engine_install,
            engine_installer::engine_use,
            engine_installer::engine_remove,
            engine_installer::engine_check,
            engine_installer::engine_link,
            connection::connection_info,
            connection::configure,
            connection::configure_backup,
            connection::pick_path,
            connection::pick_gguf_folder,
            connection::pick_basalt_folder,
            connection::probe,
            adapters::models,
            agents::agent_list,
            agents::agent_connect,
            agents::agent_disconnect,
            hermes::hermes_start,
            preview::stage_preview,
            workspace,
            storage::load_chat,
            storage::search_chats,
            save,
            backup,
            export_chat,
            backup_available,
            archive_compaction,
            updates::check_update,
            updates::install_update,
            notify_attention,
            extensions::list_extensions,
            extensions::preview_url_extension,
            extensions::install_extension,
            extensions::toggle_extension,
            extensions::remove_extension,
            knowledge::memory_list,
            knowledge::memory_save,
            knowledge::kb_list,
            knowledge::kb_create,
            knowledge::kb_update,
            knowledge::kb_delete,
            knowledge::kb_ingest_path,
            knowledge::kb_ingest_upload,
            knowledge::kb_remove_doc,
            knowledge::kb_search,
            knowledge::dense::kb_embedding_settings,
            knowledge::dense::kb_embedding_test,
            knowledge::dense::kb_reindex,
            workspace::ws_tree,
            workspace::ws_read,
            workspace::ws_write,
            workspace::ws_snapshots,
            workspace::ws_rollback,
            workspace::ws_run_command,
            tools::tool_permissions_get,
            tools::tool_permissions_save,
            tools::mcp_config_get,
            tools::mcp_config_save,
            tools::mcp_list_tools,
            tools::mcp_call_tool,
            tools::tool_execute,
            tools::edit_file,
            tools::run_command,
            tools::tool_cancel,
            tools::workflows_get,
            tools::workflows_save,
            recovery::auto_backup,
            recovery::list_backups,
            recovery::restore_backup,
            recovery::journal_save,
            recovery::journal_load,
            speech::transcribe,
            speech::speak,
            speech::voice_ready,
            speech::voice_install,
            desktop::set_shortcut,
            desktop::set_mini,
            desktop::show_window,
            desktop::hide_window,
            engine::control,
            engine::inspect,
            engine::quit,
            transport::proxy,
            transport::stream,
            transport::stop,
            transport::count
        ]);
    tauri::Builder::default()
        .plugin(
            tauri::plugin::Builder::<tauri::Wry>::new("main-guard")
                .js_init_script(bootstrap)
                .build(),
        )
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            desktop::show(app)
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            #[cfg(windows)]
            app.handle().plugin(tauri_plugin_updater::Builder::new().build())?;
            Ok(desktop::tray(app)?)
        })
        .on_window_event(|window, event| {
            if window.label() != "main" { return; }
            if let tauri::WindowEvent::Resized(_) = event {
                if let Some(view) = window.get_webview_window("main") {
                    desktop::set_active(&view, !window.is_minimized().unwrap_or(false));
                }
            }
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if desktop::close_requested(window.app_handle()) {
                    api.prevent_close();
                }
            }
        })
        .register_uri_scheme_protocol("preview", |_, request| preview::serve(request))
        .invoke_handler(move |invoke| {
            if invoke.message.webview().label() != "main"
                || invoke
                    .message
                    .headers()
                    .get("x-pumice-window")
                    .is_none_or(|h| h.as_bytes() != token.as_bytes())
            {
                invoke
                    .resolver
                    .reject("This frame cannot call desktop commands.");
                return true;
            }
            commands(invoke)
        })
        .run(context)
        .expect("Could not start Pumice");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installed_copies_are_not_portable() {
        let dir = std::env::temp_dir().join(format!("pumice-portable-test-{}", std::process::id()));
        let (app, other) = (dir.join("Pumice"), dir.join("Other"));
        let default = app.join("data");
        for path in [&default, &other] {
            fs::create_dir_all(path).unwrap();
        }
        // The installer's folder also holds the default data folder.
        assert_eq!(portable_data(&app, &default), None);
        assert_eq!(portable_data(&other, &default), None);
        fs::create_dir(other.join("data")).unwrap();
        assert_eq!(portable_data(&other, &default), Some(other.join("data")));
        fs::write(app.join("portable.txt"), "").unwrap();
        assert_eq!(portable_data(&app, &default), Some(default.clone()));
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn workspace_and_backup() {
        let dir = std::env::temp_dir().join(format!("pumice-backup-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        let state = json!({"revision":1,"selected":"local.basalt","chats":[{"id":"hello"}]});
        write_state(&dir, &state).unwrap();
        assert!(write_state(&dir, &state).is_err());
        assert!(snapshot(&dir, &dir.join("absent/backups"), "pumice").is_err());
        let copy = snapshot(&dir, &dir.join("backup"), "pumice").unwrap();
        let parsed = read_json(Path::new(&copy)).unwrap();
        assert_eq!(parsed["revision"], 1);
        assert_eq!(parsed["chats"], json!([{"id":"hello"}]));
        assert_eq!(parsed["backupMetadata"]["chatCount"], 1);
        assert_eq!(parsed["backupMetadata"]["selectedModel"], "local.basalt");
        assert!(parsed["backupMetadata"]["backedUpAt"]
            .as_str()
            .unwrap()
            .ends_with('Z'));
        write_state(&dir, &json!({"revision":2,"chats":[]})).unwrap();
        fs::write(dir.join("index.json"), b"{").unwrap();
        assert!(write_state(&dir, &json!({"revision":1})).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn split_models_are_one_entry() {
        let dir = std::env::temp_dir().join(format!("pumice-split-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        for (file, size) in [
            ("m-Q4_K_M-00002-of-00002.gguf", 30),
            ("m-Q4_K_M-00001-of-00002.gguf", 10),
            ("half-Q8_0-00002-of-00003.gguf", 5),
            ("single.gguf", 7),
            ("mmproj-F16.gguf", 3),
            ("mtp-m-Q8_0.gguf", 3),
        ] {
            fs::write(dir.join(file), vec![0; size]).unwrap();
        }
        let list = gguf_models(&dir);
        assert_eq!(list.len(), 3);
        assert_eq!(list[0]["found"], 1);
        assert_eq!(list[0]["shards"], 3);
        assert_eq!(list[1]["file"], "m-Q4_K_M-00001-of-00002.gguf");
        assert_eq!(list[1]["name"], "m-Q4_K_M.gguf");
        assert_eq!(list[1]["size"], 40);
        assert_eq!(list[1]["quant"], "Q4_K_M");
        assert_eq!(list[2]["quant"], Value::Null);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn exports_and_archives() {
        let dir = std::env::temp_dir().join(format!("pumice-export-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir(&dir).unwrap();
        // Offline drive gracefully fails
        assert!(write_export(&dir.join("missing/backups"), "Chat?", "md", "# Hi").is_err());
        // Unsupported ext rejected
        assert!(write_export(&dir.join("backups"), "Chat", "exe", "bad").is_err());
        // Valid Markdown & JSON exports with slug sanitization and unique naming
        let md1 = write_export(&dir.join("backups"), "Fix: Bug / #1", "md", "# Fix").unwrap();
        let md2 = write_export(&dir.join("backups"), "Fix: Bug / #1", "md", "# Fix 2").unwrap();
        assert_ne!(md1, md2);
        assert!(md1.contains("fix-bug-1-"));
        assert_eq!(fs::read_to_string(&md1).unwrap(), "# Fix");
        let js = write_export(&dir.join("backups"), "???", "json", "{}").unwrap();
        assert!(js.contains("chat-"));
        // Compaction archive saved locally
        let arc = write_archive(&dir, "chat-abc", &json!({"turns":[1,2]})).unwrap();
        assert_eq!(read_json(Path::new(&arc)), Some(json!({"turns":[1,2]})));
        fs::remove_dir_all(dir).unwrap();
    }
}
