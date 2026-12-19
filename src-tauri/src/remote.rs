use crate::adapters;
use serde_json::{json, Value};
use std::{io, process::{Child, Command}};
pub struct Job;
impl Job {
    pub fn release(self) {}
}
// shortcut: only the direct child can be stopped, use a process group when this platform ships
pub fn spawn_contained(cmd: &mut Command) -> io::Result<(Job, Child)> {
    Ok((Job, cmd.spawn()?))
}
pub fn graphics() -> Option<crate::engine_installer::Gpu> {
    None
}
pub fn uninstall_entry(_: &str) -> Option<(std::path::PathBuf, Option<String>)> {
    None
}
pub fn holds_model() -> bool {
    false
}
pub fn current_kind() -> Option<adapters::Kind> {
    adapters::endpoint()
}
pub fn require_running() -> Result<(), String> {
    adapters::running()
}
#[tauri::command]
pub async fn control(file: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        adapters::change(adapters::endpoint().ok_or("Select an HTTP server")?, file)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn inspect() -> Result<Value, String> {
    snapshot()
}
pub fn snapshot() -> Result<Value, String> {
    let mut s = adapters::status()?;
    s["ram"] = json!(null);
    s["vram"] = json!(null);
    Ok(s)
}
#[tauri::command]
pub fn quit(app: tauri::AppHandle, keep: bool) {
    let _ = keep;
    app.exit(0)
}
