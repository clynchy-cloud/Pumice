//! Chat with Hermes Agent inside Pumice, through Hermes's own local server.
//! Hermes keeps its tools and memory; Pumice sends the conversation and shows the reply.
use serde_json::{json, Value};
use std::{
    fs,
    io::Write,
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Mutex,
    time::{Duration, Instant},
};

pub const URL: &str = "http://127.0.0.1:8642/v1/chat/completions";
/// The server this run of Pumice started, so quitting can close it.
static SERVER: Mutex<Option<Child>> = Mutex::new(None);

fn settings_file() -> Option<PathBuf> {
    std::env::var_os("HERMES_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("hermes")))
        .map(|dir| dir.join(".env"))
}

fn value<'a>(text: &'a str, name: &str) -> Option<&'a str> {
    text.lines()
        .rev()
        .find_map(|line| line.trim().strip_prefix(name)?.strip_prefix('='))
        .map(|v| v.trim().trim_matches(['"', '\'']))
        .filter(|v| !v.is_empty())
}

pub fn key() -> Result<String, String> {
    let file = settings_file().ok_or("Hermes was not found.")?;
    let text = fs::read_to_string(file).map_err(|_| "Turn Hermes on again.")?;
    value(&text, "API_SERVER_KEY")
        .map(str::to_owned)
        .ok_or_else(|| "Turn Hermes on again.".into())
}

/// The lines Hermes still needs before it will serve; its own settings stay.
fn missing(text: &str, new_key: &str) -> String {
    let mut add = String::new();
    if value(text, "API_SERVER_ENABLED") != Some("true") {
        add.push_str("API_SERVER_ENABLED=true\n");
    }
    if value(text, "API_SERVER_KEY").is_none() {
        add.push_str(&format!("API_SERVER_KEY={new_key}\n"));
    }
    add
}

fn listening() -> bool {
    let address = SocketAddr::from(([127, 0, 0, 1], 8642));
    TcpStream::connect_timeout(&address, Duration::from_millis(300)).is_ok()
}

fn start() -> Result<(), String> {
    let exe = crate::agents::find("hermes").ok_or("Hermes was not found on this PC.")?;
    let file = settings_file().ok_or("Hermes was not found.")?;
    let text = fs::read_to_string(&file).unwrap_or_default();
    let mut random = [0u8; 24];
    getrandom::fill(&mut random).map_err(|e| e.to_string())?;
    let new_key: String = random.iter().map(|b| format!("{b:02x}")).collect();
    let add = missing(&text, &new_key);
    if !add.is_empty() {
        let gap = if text.is_empty() || text.ends_with('\n') { "" } else { "\n" };
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
            .and_then(|mut f| f.write_all(format!("{gap}{add}").as_bytes()))
            .map_err(|e| format!("Could not change Hermes's settings: {e}"))?;
    }
    if listening() {
        return Ok(());
    }
    let log = fs::File::create(crate::data().join("hermes.log")).map_err(|e| e.to_string())?;
    let mut command = Command::new(exe);
    command
        .args(["gateway", "run"])
        .env("PYTHONUTF8", "1")
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|e| e.to_string())?)
        .stderr(log);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
    let child = command.spawn().map_err(|e| e.to_string())?;
    *SERVER.lock().map_err(|e| e.to_string())? = Some(child);
    let began = Instant::now();
    while began.elapsed() < Duration::from_secs(90) {
        if listening() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Err("Hermes did not start. See hermes.log in Pumice's data folder.".into())
}

/// Closes the server Pumice started, with whatever it launched.
pub fn stop() {
    let Ok(mut slot) = SERVER.lock() else { return };
    if let Some(mut child) = slot.take() {
        #[cfg(windows)]
        {
            let mut kill = Command::new("taskkill");
            kill.args(["/T", "/F", "/PID", &child.id().to_string()]);
            std::os::windows::process::CommandExt::creation_flags(&mut kill, 0x0800_0000);
            let _ = kill.output();
        }
        let _ = child.kill();
        let _ = child.wait();
    }
}

/// Hermes reports its tools in its own event shape: show them as thinking text.
/// Its token counts cover every step it took, so they would mislead the context meter.
pub fn translate(payload: String) -> String {
    let Ok(mut event) = serde_json::from_str::<Value>(&payload) else {
        return payload;
    };
    if event.get("choices").is_none() && event["tool"].is_string() {
        let text = match event["status"].as_str() {
            Some("running") => format!(
                "→ {}\n",
                event["label"].as_str().or(event["tool"].as_str()).unwrap_or_default()
            ),
            _ => String::new(),
        };
        return json!({"choices":[{"delta":{"reasoning_content":text}}]}).to_string();
    }
    if let Some(fields) = event.as_object_mut() {
        fields.remove("usage");
    }
    event.to_string()
}

#[tauri::command]
pub async fn hermes_start() -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(start)
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_are_only_added_when_missing_and_tool_events_become_text() {
        assert_eq!(missing("", "k"), "API_SERVER_ENABLED=true\nAPI_SERVER_KEY=k\n");
        assert_eq!(missing("API_SERVER_ENABLED=true\nAPI_SERVER_KEY=\"own\"\n", "k"), "");
        let tool = translate(r#"{"tool":"browse","label":"open ebay","status":"running"}"#.into());
        assert!(tool.contains("reasoning_content") && tool.contains("open ebay"));
        let last = translate(r#"{"choices":[],"usage":{"total_tokens":9}}"#.into());
        assert!(!last.contains("usage"));
        assert_eq!(translate("[DONE]".into()), "[DONE]");
    }
}
