use crate::{data, engine, read_json, sanitize_slug, utc_stamps, workspace};
use reqwest::{blocking::Client, redirect::Policy};
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    net::IpAddr,

    path::{Component, Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};

const MAX_READ_BYTES: usize = 512 * 1024;
// The chat passes the model at most 12,000 characters of a tool result.
const READ_PART_CHARS: usize = 11_000;
const MAX_WEB_BYTES: usize = 256 * 1024;
const MAX_PY_STDOUT: usize = 16 * 1024;
const MAX_PY_STDERR: usize = 8 * 1024;
const PY_TIMEOUT_SECS: u64 = 15;
const MCP_TIMEOUT_SECS: u64 = 15;
const MAX_MCP_LINE: usize = 4 * 1024 * 1024;
const MAX_SEARCH_HITS: usize = 50;
const MAX_FOLDER_SEARCH_BYTES: u64 = 200 * 1024 * 1024;

static TOOLS_LOCK: Mutex<()> = Mutex::new(());
static ACTIVE_RUN: Mutex<Option<(String, Arc<AtomicBool>)>> = Mutex::new(None);

fn register_run(run_id: Option<&str>) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    if let Some(id) = run_id {
        if let Ok(mut slot) = ACTIVE_RUN.lock() {
            *slot = Some((id.to_owned(), Arc::clone(&flag)));
        }
    }
    flag
}

fn clear_run(run_id: Option<&str>) {
    if let Some(id) = run_id {
        if let Ok(mut slot) = ACTIVE_RUN.lock() {
            if slot.as_ref().is_some_and(|(k, _)| k == id) {
                *slot = None;
            }
        }
    }
}

pub fn cancel_active_run(run_id: Option<&str>) -> bool {
    if let Ok(slot) = ACTIVE_RUN.lock() {
        if let Some((k, flag)) = slot.as_ref() {
            if run_id.is_none() || run_id == Some(k.as_str()) {
                flag.store(true, Ordering::SeqCst);
                return true;
            }
        }
    }
    false
}

fn tools_dir(base: &Path) -> PathBuf {
    base.join("tools")
}

pub fn write_atomic(path: &Path, val: &Value) -> Result<(), String> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    crate::storage::atomic_with(path, |file| serde_json::to_writer_pretty(file, val).map_err(|e| e.to_string()))
}

// --- Permissions (data\tools\permissions.json) ---
pub fn default_permissions() -> Value {
    json!({
        "readOnly": false,
        "approvalMode": "auto",
        "fs_read": "allow",
        "fs_list": "allow",
        "fs_search": "allow",
        "fs_write": "ask",
        "edit_file": "ask",
        "fs_delete": "ask",
        "python_exec": "ask",
        "run_command": "ask",
        "web_search": "disabled",
        "web_fetch": "disabled",
        "mcp_read": "ask",
        "mcp_write": "ask"
    })
}

fn clean_permissions(input: &Value) -> Value {
    let mut clean = default_permissions();
    for (key, value) in clean.as_object_mut().unwrap() {
        if key == "readOnly" {
            *value = json!(input[key.as_str()] == true);
        } else if key == "approvalMode" {
            if matches!(input["approvalMode"].as_str(), Some("ask" | "auto" | "full")) {
                *value = input["approvalMode"].clone();
            }
        } else if matches!(input[key.as_str()].as_str(), Some("allow" | "ask" | "disabled")) {
            *value = input[key.as_str()].clone();
        }
    }
    clean
}

pub fn permissions_get_in(base: &Path) -> Value {
    let file = tools_dir(base).join("permissions.json");
    match read_json(&file) {
        Some(value) if value.is_object() => clean_permissions(&value),
        _ if matches!(file.try_exists(), Ok(false)) => default_permissions(),
        _ => {
            // An unreadable policy must not silently turn the lock off.
            let mut safe = default_permissions();
            safe["readOnly"] = json!(true);
            safe
        }
    }
}

pub fn permissions_save_in(base: &Path, perms: &Value) -> Result<Value, String> {
    let updates = perms.as_object().ok_or("Permissions must be a JSON object.")?;
    let mut clean = permissions_get_in(base);
    for (key, mode) in updates {
        if key == "approvalMode" {
            if !matches!(mode.as_str(), Some("ask" | "auto" | "full")) {
                return Err("Unknown approval mode.".into());
            }
            clean[key] = mode.clone();
        } else if key == "readOnly" && mode.is_boolean() {
            clean[key] = mode.clone();
        } else if key != "readOnly" && clean.get(key).is_some()
            && matches!(mode.as_str(), Some("allow" | "ask" | "disabled"))
        {
            clean[key] = mode.clone();
        }
    }
    write_atomic(&tools_dir(base).join("permissions.json"), &clean)?;
    Ok(clean)
}

fn authorize(perms: &Value, key: &str, server: &Value, approved: bool) -> Result<(), String> {
    let destructive = matches!(key, "fs_write" | "edit_file" | "run_command" | "fs_delete" | "python_exec" | "mcp_write");
    if destructive && perms["readOnly"] == true {
        return Err(format!("Read-only lock denied '{key}'."));
    }
    let mode = server["permissions"][key].as_str().filter(|v| matches!(*v,"allow"|"ask"|"disabled"))
        .or_else(|| perms[key].as_str()).unwrap_or("ask");
    if mode == "disabled" {
        return Err(format!("Tool '{key}' is disabled in permissions."));
    }
    // Outside Full access, MCP keeps its explicit approval even under allow, because it starts an external process.
    let ask = match perms["approvalMode"].as_str() {
        Some("full") => false,
        Some("auto") => matches!(key, "web_fetch" | "web_search"),
        _ => true,
    };
    // Full access runs a tool set to Always allow without asking, MCP included.
    let full = perms["approvalMode"] == "full" && mode == "allow";
    if !full && (ask || mode == "ask" || destructive || key == "mcp_read") && !approved {
        return Err(format!("Explicit approval required for '{key}'."));
    }
    Ok(())
}

fn check_permission(base: &Path, key: &str, approved: bool) -> Result<(), String> {
    authorize(&permissions_get_in(base), key, &Value::Null, approved)
}

// --- MCP Config & Stdio JSON-RPC Client (data\tools\mcp.json) ---
pub fn mcp_config_get_in(base: &Path) -> Value {
    read_json(&tools_dir(base).join("mcp.json"))
        .filter(|v| v["servers"].is_array())
        .unwrap_or_else(|| json!({"servers": []}))
}

pub fn mcp_config_save_in(base: &Path, cfg: &Value) -> Result<Value, String> {
    let servers = cfg["servers"]
        .as_array()
        .ok_or("MCP config requires a \"servers\" array.")?;
    let mut clean = Vec::new();
    for s in servers {
        let name = s["name"].as_str().unwrap_or("").trim();
        let command = s["command"].as_str().unwrap_or("").trim();
        if name.is_empty() || command.is_empty() {
            return Err("Each MCP server requires non-empty name and command.".into());
        }
        let id = s["id"]
            .as_str()
            .filter(|v| !v.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| sanitize_slug(name, "mcp"));
        if clean.iter().any(|existing: &Value| existing["id"] == id) {
            return Err("Each MCP server needs a unique ID. Choose another name.".into());
        }
        let mut permissions = json!({});
        for key in ["mcp_read", "mcp_write"] {
            let mode = &s["permissions"][key];
            if matches!(mode.as_str(), Some("allow" | "ask" | "disabled")) {
                permissions[key] = mode.clone();
            } else if !mode.is_null() && mode != "default" {
                return Err("Invalid MCP permission.".into());
            }
        }
        let args: Vec<String> = s["args"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(str::to_owned))
                    .collect()
            })
            .unwrap_or_default();
        let env = s["env"].as_object().cloned().unwrap_or_default();
        clean.push(json!({
            "id": id,
            "name": name,
            "command": command,
            "permissions":permissions,
            "args": args,
            "env": env,
            "enabled": s["enabled"].as_bool().unwrap_or(true)
        }));
    }
    let out = json!({"servers": clean});
    write_atomic(&tools_dir(base).join("mcp.json"), &out)?;
    mcp_sessions().retain(|(config, _)| clean.contains(config));
    Ok(out)
}

fn find_mcp_server(base: &Path, server_id: &str) -> Result<Value, String> {
    let cfg = mcp_config_get_in(base);
    cfg["servers"]
        .as_array()
        .and_then(|a| a.iter().find(|s| s["id"] == server_id))
        .cloned()
        .ok_or_else(|| format!("MCP server '{server_id}' not found."))
}

// Enough for npx, uvx and similar launchers. Other variables may hold secrets and must be set per server.
const MCP_ENV: &[&str] = &[
    "PATH", "PATHEXT", "SYSTEMROOT", "SYSTEMDRIVE", "WINDIR", "COMSPEC", "TEMP", "TMP", "USERPROFILE",
    "HOMEDRIVE", "HOMEPATH", "USERNAME", "APPDATA", "LOCALAPPDATA", "PROGRAMDATA", "PROGRAMFILES",
    "PROGRAMFILES(X86)", "PROGRAMW6432", "PROCESSOR_ARCHITECTURE", "NUMBER_OF_PROCESSORS",
    "HOME", "USER", "LOGNAME", "SHELL", "TERM", "LANG", "TMPDIR",
];

// Never trust the frontend to downgrade an MCP operation to a read.
fn read_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["read", "get", "list", "search", "fetch", "find", "lookup", "query", "inspect",
     "describe", "check", "count", "view", "show", "echo", "ping"]
        .iter().any(|word| lower.starts_with(word))
}

fn mutating_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    ["write","edit","delete","remove","create","update","insert","drop","exec","run","send","post",
     "put","patch","modify","set","kill","stop","rename","move","upload","install","append","save"]
        .iter().any(|word| lower.contains(word))
}

struct McpSession {
    _job: engine::Job,
    child: std::process::Child,
    stdin: std::process::ChildStdin,
    rx: mpsc::Receiver<Result<Value, String>>,
    next_id: u64,
}

impl Drop for McpSession {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

// One running process per server, reused until its configuration changes, a call fails or Pumice exits.
static MCP_SESSIONS: Mutex<Vec<(Value, Arc<Mutex<McpSession>>)>> = Mutex::new(Vec::new());

fn mcp_sessions() -> std::sync::MutexGuard<'static, Vec<(Value, Arc<Mutex<McpSession>>)>> {
    MCP_SESSIONS.lock().unwrap_or_else(|e| e.into_inner())
}

impl McpSession {
    fn start(server: &Value) -> Result<Self, String> {
        let command = server["command"].as_str().ok_or("Missing MCP command")?;
        let args: Vec<String> = server["args"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        let mut cmd = Command::new(command);
        cmd.args(&args)
            .env_clear()
            .envs(MCP_ENV.iter().filter_map(|k| Some((k, std::env::var_os(k)?))))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(env) = server["env"].as_object() {
            for (k, v) in env {
                if let Some(val) = v.as_str() {
                    cmd.env(k, val);
                }
            }
        }
        let (job, mut child) = engine::spawn_contained(&mut cmd)
            .map_err(|e| format!("Failed to start MCP server '{command}': {e}"))?;
        let stdin = child.stdin.take().ok_or("MCP stdin unavailable")?;
        let stdout = child.stdout.take().ok_or("MCP stdout unavailable")?;
        let (tx, rx) = mpsc::channel::<Result<Value, String>>();
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = Vec::new();
                match reader.by_ref().take(MAX_MCP_LINE as u64 + 1).read_until(b'\n', &mut line) {
                    Ok(0) => break,
                    Ok(n) if n > MAX_MCP_LINE => {
                        let _ = tx.send(Err("message exceeds 4 MiB limit.".into()));
                        break;
                    }
                    Ok(_) => {
                        if let Ok(v) = serde_json::from_slice::<Value>(&line) {
                            if tx.send(Ok(v)).is_err() {
                                break;
                            }
                        }
                    }
                    Err(e) => {
                        let _ = tx.send(Err(e.to_string()));
                        break;
                    }
                }
            }
        });
        let mut session = Self { _job: job, child, stdin, rx, next_id: 1 };
        let params = json!({
            "protocolVersion": "2024-11-05",
            "capabilities": {},
            "clientInfo": {"name": "pumice", "version": env!("CARGO_PKG_VERSION")}
        });
        session.request("initialize", params, Duration::from_secs(10), &AtomicBool::new(false))??;
        session.send(&json!({"jsonrpc": "2.0", "method": "notifications/initialized"}))?;
        Ok(session)
    }

    fn send(&mut self, msg: &Value) -> Result<(), String> {
        let mut line = serde_json::to_string(msg).map_err(|e| e.to_string())?;
        line.push('\n');
        self.stdin.write_all(line.as_bytes()).map_err(|e| format!("MCP server stopped: {e}"))?;
        self.stdin.flush().map_err(|e| format!("MCP server stopped: {e}"))
    }

    // The outer error means the process can't be trusted any more; the inner one is the server's own reply.
    fn request(&mut self, method: &str, params: Value, timeout: Duration, cancelled: &AtomicBool) -> Result<Result<Value, String>, String> {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        let deadline = Instant::now() + timeout;
        loop {
            if cancelled.load(Ordering::SeqCst) {
                return Err("MCP tool call cancelled.".into());
            }
            let rem = deadline.saturating_duration_since(Instant::now());
            if rem.is_zero() {
                return Err("MCP server timed out.".into());
            }
            match self.rx.recv_timeout(rem.min(Duration::from_millis(80))) {
                Ok(Ok(msg)) if msg["id"].as_u64() == Some(id) => {
                    if !msg["error"].is_null() {
                        let err_msg = msg["error"]["message"].as_str().unwrap_or("MCP error");
                        return Ok(Err(format!("MCP error: {err_msg}")));
                    }
                    return Ok(Ok(msg["result"].clone()));
                }
                Ok(Ok(_)) | Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Ok(Err(e)) => return Err(format!("MCP read failed: {e}")),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err("MCP server closed before responding.".into())
                }
            }
        }
    }
}

fn mcp_rpc_session(server: &Value, request: Value, cancelled: &AtomicBool, policy: Option<(&Path, &str)>) -> Result<Value, String> {
    if server["enabled"].as_bool() == Some(false) {
        return Err("MCP server is disabled.".into());
    }
    let session = {
        let mut all = mcp_sessions();
        match all.iter().find(|(config, _)| config == server) {
            Some((_, s)) => Arc::clone(s),
            None => {
                all.retain(|(config, _)| config["id"] != server["id"]);
                let s = Arc::new(Mutex::new(McpSession::start(server)?));
                all.push((server.clone(), Arc::clone(&s)));
                s
            }
        }
    };
    let mut s = session.lock().unwrap_or_else(|e| e.into_inner());
    let method = request["method"].as_str().unwrap_or_default();
    let outcome = (|| -> Result<Result<Value, String>, String> {
        if let Some((base, key)) = policy {
            let mut unverified = false;
            if key == "mcp_read" && method == "tools/call" {
                // Check the server's current declaration before sending any tool arguments.
                let list = match s.request("tools/list", json!({}), Duration::from_secs(10), cancelled)? {
                    Ok(list) => list,
                    Err(e) => return Ok(Err(e)),
                };
                let name = &request["params"]["name"];
                let Some(tool) = list["tools"].as_array().and_then(|tools| tools.iter().find(|t| t["name"] == *name)) else {
                    return Ok(Err("MCP tool not found. Discover tools again.".into()));
                };
                let hints = &tool["annotations"];
                unverified = hints["readOnlyHint"] != true;
                if hints["readOnlyHint"] == false || hints["destructiveHint"] == true
                    || (unverified && !read_name(name.as_str().unwrap_or_default())) {
                    return Ok(Err("MCP tool denied. A verified read-only declaration is required.".into()));
                }
            }
            let check = || -> Result<(), String> {
                let current = find_mcp_server(base, server["id"].as_str().ok_or("Missing server ID")?)?;
                if current != *server { return Err("MCP configuration changed. Try again.".into()); }
                let perms = permissions_get_in(base);
                if unverified && perms["readOnly"] == true {
                    return Err("Read-only lock requires an explicit MCP readOnlyHint.".into());
                }
                authorize(&perms, key, server, true)
            };
            if let Err(e) = check() {
                return Ok(Err(e));
            }
        }
        s.request(method, request["params"].clone(), Duration::from_secs(MCP_TIMEOUT_SECS), cancelled)
    })();
    outcome.unwrap_or_else(|e| {
        drop(s);
        mcp_sessions().retain(|(_, x)| !Arc::ptr_eq(x, &session));
        Err(e)
    })
}

pub fn mcp_list_tools_in(base: &Path, server_id: &str, approved: bool) -> Result<Value, String> {
    let server = find_mcp_server(base, server_id)?;
    authorize(&permissions_get_in(base), "mcp_read", &server, approved)?;
    let flag = AtomicBool::new(false);
    let res = mcp_rpc_session(
        &server,
        json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
        &flag, Some((base,"mcp_read")),
    )?;
    Ok(res)
}

pub fn mcp_call_tool_in(
    base: &Path,
    server_id: &str,
    tool_name: &str,
    arguments: Value,
    destructive: bool,
    approved: bool,
    cancelled: &AtomicBool,
) -> Result<Value, String> {
    let perm_key = if destructive || mutating_name(tool_name) { "mcp_write" } else { "mcp_read" };
    let server = find_mcp_server(base, server_id)?;
    authorize(&permissions_get_in(base), perm_key, &server, approved)?;
    mcp_rpc_session(
        &server,
        json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {"name": tool_name, "arguments": arguments}
        }),
        cancelled, Some((base,perm_key)),
    )
}

// --- Scoped Local Filesystem Tools ---
// "Whole PC" sends this as the folder. A full path then becomes its drive plus the rest, so the usual guards still apply.
const WHOLE_PC: &str = "*";

fn split_drive(path: &str) -> Result<(String, String), String> {
    let full = path.trim().trim_matches('"').replace('\\', "/");
    let bytes = full.as_bytes();
    let drive = bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
        && bytes.get(2).is_none_or(|&b| b == b'/');
    if !drive {
        return Err("Use a full path with a drive letter, like D:/folder/file.txt.".into());
    }
    Ok((format!("{}:\\", &full[..1]), full[2..].trim_matches('/').to_owned()))
}

// Results name files inside the drive; put the drive back so the model can reuse them.
fn with_drive(drive: &str, mut result: Value) -> Value {
    let add = |v: &mut Value| {
        if let Some(s) = v.as_str() {
            *v = json!(format!("{}{s}", drive.replace('\\', "/")));
        }
    };
    for key in ["path", "deleted"] {
        if let Some(v) = result.get_mut(key) { add(v); }
    }
    if let Some(hits) = result.get_mut("hits").and_then(Value::as_array_mut) {
        for hit in hits {
            if let Some(v) = hit.get_mut("path") { add(v); }
        }
    }
    result
}

fn drives(base: &Path, approved: bool) -> Result<Value, String> {
    check_permission(base, "fs_list", approved)?;
    let entries: Vec<Value> = ('A'..='Z')
        .map(|letter| format!("{letter}:"))
        .filter(|drive| Path::new(&format!("{drive}\\")).is_dir())
        .map(|drive| json!({"name": drive, "dir": true, "size": 0}))
        .collect();
    Ok(json!({"path": "", "entries": entries}))
}

fn canonical_root(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return Err("Select a workspace directory first.".into());
    }
    let root = fs::canonicalize(Path::new(trimmed))
        .map_err(|e| format!("Workspace root unavailable: {e}"))?;
    if !root.is_dir() {
        return Err("Workspace root must be a directory.".into());
    }
    Ok(root)
}

fn resolve_scoped(root: &Path, rel: &str, allow_empty: bool) -> Result<(PathBuf, String), String> {
    let cleaned = rel.trim().replace('\\', "/");
    if cleaned.is_empty() {
        if allow_empty {
            return Ok((root.to_path_buf(), String::new()));
        }
        return Err("Relative path required.".into());
    }
    let mut norm = PathBuf::new();
    for comp in Path::new(&cleaned).components() {
        match comp {
            Component::Normal(s) => norm.push(s),
            Component::CurDir => (),
            _ => return Err("Path traversal blocked: path escapes workspace root.".into()),
        }
    }
    if norm.as_os_str().is_empty() {
        if allow_empty {
            return Ok((root.to_path_buf(), String::new()));
        }
        return Err("Invalid path.".into());
    }
    let full=crate::boundary::inside(root,&norm)?;
    Ok((full, norm.to_string_lossy().replace('\\', "/")))
}

pub fn fs_list_in(base: &Path, raw_root: &str, rel: &str, approved: bool) -> Result<Value, String> {
    check_permission(base, "fs_list", approved)?;
    let root = canonical_root(raw_root)?;
    let (target, rel_str) = resolve_scoped(&root, rel, true)?;
    if !target.is_dir() {
        return Err("Target is not a directory.".into());
    }
    let mut entries = Vec::new();
    for entry in fs::read_dir(&target).map_err(|e| e.to_string())?.flatten() {
        if crate::boundary::skip(&entry.path()){continue}
        let name = entry.file_name().to_string_lossy().into_owned();
        let meta = entry.metadata().ok();
        let dir = meta.as_ref().is_some_and(|m| m.is_dir());
        let size = meta.as_ref().map(|m| m.len()).unwrap_or(0);
        entries.push(json!({"name": name, "dir": dir, "size": size}));
    }
    entries.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Ok(json!({"path": rel_str, "entries": entries}))
}

// Reads one part of a file of any size, starting at a line or at a byte offset from an earlier part.
pub fn fs_read_in(base: &Path, raw_root: &str, rel: &str, line: u64, offset: u64, approved: bool) -> Result<Value, String> {
    check_permission(base, "fs_read", approved)?;
    let root = canonical_root(raw_root)?;
    let (full, rel_str) = resolve_scoped(&root, rel, false)?;
    let fail = |e: std::io::Error| format!("Cannot read {rel_str}: {e}");
    let mut file = BufReader::new(fs::File::open(&full).map_err(fail)?);
    let size = file.get_ref().metadata().map_err(fail)?.len();
    let mut start = 0;
    for _ in 1..line {
        let skipped = file.skip_until(b'\n').map_err(fail)? as u64;
        if skipped == 0 {
            break;
        }
        start += skipped;
    }
    // Models sometimes send both. The later point is right for a jump and for reading on.
    start = start.max(offset);
    file.seek(SeekFrom::Start(start)).map_err(fail)?;
    if start >= size && start > 0 {
        return Err(format!("{rel_str} ends before that point."));
    }
    let mut bytes = Vec::new();
    file.take(READ_PART_CHARS as u64 * 4).read_to_end(&mut bytes).map_err(fail)?;
    let text = match std::str::from_utf8(&bytes) {
        Ok(text) => text,
        // The part can end in the middle of a character.
        Err(e) if e.error_len().is_none() && e.valid_up_to() > 0 => {
            std::str::from_utf8(&bytes[..e.valid_up_to()]).unwrap()
        }
        Err(_) => return Err("Binary or non-UTF-8 file.".into()),
    };
    let mut room = READ_PART_CHARS;
    let mut end = text.len();
    for (i, c) in text.char_indices() {
        // The model gets this as JSON, where some characters take more space.
        let cost = match c {
            '"' | '\\' | '\n' | '\r' | '\t' => 2,
            c if c.is_control() => 6,
            c => c.len_utf16(),
        };
        if cost > room {
            end = text[..i].rfind('\n').map_or(i, |n| n + 1);
            break;
        }
        room -= cost;
    }
    let mut out = json!({"path": rel_str, "content": &text[..end]});
    let next = start + end as u64;
    if next < size {
        out["size"] = json!(size);
        out["next_offset"] = json!(next);
        out["note"] = json!("This is only part of the file. To read on, call fs_read with offset set to next_offset. To jump to a topic, use fs_search on this file and pass the line it gives.");
    }
    Ok(out)
}

fn search_file(path: &Path, rel: &str, needle: &str, hits: &mut Vec<Value>, cancelled: &AtomicBool) -> std::io::Result<()> {
    let mut file = BufReader::with_capacity(64 * 1024, fs::File::open(path)?);
    let mut buf = Vec::new();
    let mut line = 1;
    while hits.len() < MAX_SEARCH_HITS && !cancelled.load(Ordering::Relaxed) {
        buf.clear();
        // A file can be one endless line, so take it in pieces.
        if (&mut file).take(1024 * 1024).read_until(b'\n', &mut buf)? == 0 || buf.contains(&0) {
            break;
        }
        let text = String::from_utf8_lossy(&buf);
        let text = text.trim_end_matches(['\r', '\n']);
        if let Some(at) = text.to_ascii_lowercase().find(needle) {
            let from = text[..at].char_indices().rev().nth(99).map_or(0, |(i, _)| i);
            hits.push(json!({
                "path": rel,
                "line": line,
                "text": text[from..].chars().take(200).collect::<String>()
            }));
        }
        if buf.ends_with(b"\n") {
            line += 1;
        }
    }
    Ok(())
}

fn search_walk(root: &Path, path: &Path, needle: &str, hits: &mut Vec<Value>, cancelled: &AtomicBool) {
    if hits.len() >= MAX_SEARCH_HITS || cancelled.load(Ordering::Relaxed) {
        return;
    }
    if path.is_file() {
        let rel = path.strip_prefix(root).unwrap_or(path).to_string_lossy().replace('\\', "/");
        let _ = search_file(path, &rel, needle, hits, cancelled);
        return;
    }
    let Ok(entries) = fs::read_dir(path) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        let skipped = path.is_dir()
            && matches!(
                entry.file_name().to_string_lossy().to_ascii_lowercase().as_str(),
                ".git" | "node_modules" | "target" | "dist" | ".venv" | ".sdk"
            );
        // Huge files are searched only when asked for by name.
        let huge = entry.metadata().is_ok_and(|m| m.is_file() && m.len() > MAX_FOLDER_SEARCH_BYTES);
        if !skipped && !huge && !crate::boundary::skip(&path) {
            search_walk(root, &path, needle, hits, cancelled);
        }
    }
}

pub fn fs_search_in(
    base: &Path,
    raw_root: &str,
    query: &str,
    rel: &str,
    approved: bool,
    cancelled: &AtomicBool,
) -> Result<Value, String> {
    check_permission(base, "fs_search", approved)?;
    let q = query.trim().to_ascii_lowercase();
    if q.is_empty() {
        return Err("Search query required.".into());
    }
    let root = canonical_root(raw_root)?;
    let (start, _) = resolve_scoped(&root, rel, true)?;
    let mut hits = Vec::new();
    search_walk(&root, &start, &q, &mut hits, cancelled);
    Ok(json!({"query": query, "hits": hits}))
}

pub fn fs_write_in(
    base: &Path,
    raw_root: &str,
    rel: &str,
    content: &str,
    approved: bool,
) -> Result<Value, String> {
    check_permission(base, "fs_write", approved)?;
    workspace::write_in(base, raw_root, rel, content, "tool-write")
}

pub fn fs_delete_in(
    base: &Path,
    raw_root: &str,
    rel: &str,
    approved: bool,
) -> Result<Value, String> {
    check_permission(base, "fs_delete", approved)?;
    let root = canonical_root(raw_root)?;
    let (full, rel_str) = resolve_scoped(&root, rel, false)?;
    if !full.is_file() {
        return Err(format!("File not found: {rel_str}"));
    }
    // Snapshot prior content before deleting so rollback remains possible.
    if fs::metadata(&full).map_err(|e| e.to_string())?.len() > MAX_READ_BYTES as u64 {
        return Err("File exceeds snapshot size limit".into());
    }
    let prev=fs::read_to_string(&full).map_err(|_|"Cannot back up this file for deletion")?;
    workspace::snapshot_before_delete(base,raw_root,&rel_str,&prev)?;
    crate::boundary::inside(&root,Path::new(&rel_str))?;
    fs::remove_file(&full).map_err(|e| e.to_string())?;
    let (iso, _) = utc_stamps();
    Ok(json!({"deleted": rel_str, "at": iso}))
}

// --- Optional Web Search & Webpage Extraction (disabled by default, SSRF-safe) ---
fn public_ip(ip:IpAddr)->bool{
    match ip {
        IpAddr::V4(v)=>{
            let [a,b,c,_]=v.octets();
            !(v.is_loopback()||v.is_private()||v.is_link_local()||v.is_documentation()||
                a==0||a>=224||(a==100&&(64..128).contains(&b))||
                (a==198&&matches!(b,18|19))||(a==192&&b==0&&c==0))
        }
        IpAddr::V6(v)=>{
            let s=v.segments();
            (s[0]&0xe000)==0x2000 && s[0]!=0x2002 && !(s[0]==0x2001&&(s[1]<=0x1ff||s[1]==0xdb8))
        }
    }
}
pub fn validate_public_url(url:&str)->Result<String,String>{
    let parsed=reqwest::Url::parse(url.trim()).map_err(|_|"Invalid URL")?;
    if !matches!(parsed.scheme(),"http"|"https") || !parsed.username().is_empty()||parsed.password().is_some(){
        return Err("Only HTTP(S) URLs without credentials are accepted.".into())
    }
    let host=parsed.host_str().ok_or("Missing host")?.trim_matches(['[',']']).trim_end_matches('.');
    if host=="localhost"||host.ends_with(".localhost")||host.ends_with(".local")||host.parse::<IpAddr>().is_ok_and(|ip|!public_ip(ip)){
        return Err("Blocked non-public address.".into())
    }
    Ok(parsed.into())
}

pub fn html_to_readable_text(html: &str) -> String {
    // Strip <script> and <style> blocks first.
    let mut cleaned = String::with_capacity(html.len().min(32_768));
    let bytes = html.as_bytes();
    let lower = html.to_ascii_lowercase();
    let mut i = 0;
    while i < html.len() {
        if lower[i..].starts_with("<script") {
            if let Some(end) = lower[i..].find("</script>") {
                i += end + 9;
                continue;
            }
            break;
        }
        if lower[i..].starts_with("<style") {
            if let Some(end) = lower[i..].find("</style>") {
                i += end + 8;
                continue;
            }
            break;
        }
        if bytes[i] == b'<' {
            if let Some(end) = html[i..].find('>') {
                let tag = &lower[i + 1..i + end];
                if matches!(
                    tag.split_whitespace().next().unwrap_or("").trim_start_matches('/'),
                    "p" | "div" | "br" | "li" | "h1" | "h2" | "h3" | "h4" | "tr" | "section" | "article"
                ) {
                    cleaned.push('\n');
                }
                i += end + 1;
                continue;
            }
        }
        if let Some(ch) = html[i..].chars().next() {
            cleaned.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    let decoded = cleaned
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&nbsp;", " ");
    let mut lines = Vec::new();
    for line in decoded.lines() {
        let collapsed: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if !collapsed.is_empty() {
            lines.push(collapsed);
        }
    }
    lines.join("\n").chars().take(12_000).collect()
}

pub(crate) fn check_public_addresses(addrs: &[std::net::SocketAddr]) -> Result<(), String> {
    if addrs.is_empty() || addrs.iter().any(|addr| !public_ip(addr.ip())) {
        return Err("Non-public destination".into());
    }
    Ok(())
}

// Resolve once, check every answer, then pin the connection to the checked set.
pub(crate) fn public_response(url: &str) -> Result<reqwest::blocking::Response, String> {
    use std::net::ToSocketAddrs;
    let parsed=reqwest::Url::parse(&validate_public_url(url)?).map_err(|_|"Invalid URL")?;
    let host=parsed.host_str().ok_or("Missing host")?.trim_matches(['[',']']);
    let port=parsed.port_or_known_default().ok_or("Missing port")?;
    let addrs:Vec<_>=(host,port).to_socket_addrs().map_err(|e|e.to_string())?.collect();
    check_public_addresses(&addrs)?;
    let client = Client::builder()
        .no_proxy()
        .resolve_to_addrs(host,&addrs)
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(10))
        .user_agent("Pumice/0.1 (Local Desktop Assistant)")
        .build()
        .map_err(|e| e.to_string())?;
    let resp = client
        .get(url)
        .send()
        .map_err(|e| format!("Network request failed: {e}"))?
        .error_for_status()
        .map_err(|e| format!("HTTP error: {e}"))?;
    if resp.status().is_redirection(){return Err("Redirects are disabled".into())}
    Ok(resp)
}

fn fetch_capped(url: &str) -> Result<String, String> {
    let resp = public_response(url)?;
    let mut buf = Vec::new();
    resp.take(MAX_WEB_BYTES as u64)
        .read_to_end(&mut buf)
        .map_err(|e| e.to_string())?;
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

pub fn web_fetch_in(base: &Path, url: &str, approved: bool) -> Result<Value, String> {
    check_permission(base, "web_fetch", approved)?;
    let safe_url = validate_public_url(url)?;
    let raw = fetch_capped(&safe_url)?;
    let text = html_to_readable_text(&raw);
    Ok(json!({"url": safe_url, "chars": text.len(), "text": text}))
}

pub fn web_search_in(base: &Path, query: &str, approved: bool) -> Result<Value, String> {
    check_permission(base, "web_search", approved)?;
    let q = query.trim();
    if q.is_empty() {
        return Err("Search query required.".into());
    }
    let encoded: String = q
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect();
    let url = format!("https://html.duckduckgo.com/html/?q={encoded}");
    let raw = fetch_capped(&url)?;
    let text = search_text(&raw)?;
    Ok(json!({"query": q, "text": text}))
}

fn search_text(raw: &str) -> Result<String, String> {
    if raw.contains("anomaly-modal") || raw.contains("Unfortunately, bots use DuckDuckGo too")
        || raw.contains("Please complete the following challenge") {
        return Err("DuckDuckGo requires human verification. No results returned. Try later or provide a direct webpage URL.".into());
    }
    let text = html_to_readable_text(raw);
    if text.is_empty() { return Err("DuckDuckGo returned an empty page.".into()); }
    Ok(text)
}

// --- Sandboxed Python Execution Tool ---
fn find_python() -> String {
    let uv_python = std::env::var_os("APPDATA").map(std::path::PathBuf::from).unwrap_or_default().join("uv/python");
    if let Ok(entries) = fs::read_dir(uv_python) {
        for e in entries.flatten() {
            let cand = e.path().join("python.exe");
            if cand.is_file() {
                return cand.display().to_string();
            }
        }
    }
    "python".into()
}

pub fn python_exec_in(
    base: &Path,
    code: &str,
    approved: bool,
    cancelled: &AtomicBool,
) -> Result<Value, String> {
    check_permission(base, "python_exec", approved)?;
    if code.trim().is_empty() {
        return Err("Python code is empty.".into());
    }
    if code.len() > 64 * 1024 {
        return Err("Python script exceeds 64 KiB limit.".into());
    }
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let sandbox = std::env::temp_dir().join(format!("pumice-py-sandbox-{}-{nonce}", std::process::id()));
    fs::create_dir_all(&sandbox).map_err(|e| e.to_string())?;
    let script_path = sandbox.join("run.py");
    fs::write(&script_path, code.as_bytes()).map_err(|e| e.to_string())?;

    let py = find_python();
    let mut cmd = Command::new(&py);
    cmd.current_dir(&sandbox)
        // Explicit environment allowlist — strips user secrets, tokens, API keys.
        .env_clear()
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("PYTHONNOUSERSITE", "1")
        .env("TEMP", &sandbox)
        .env("TMP", &sandbox);
    for key in ["SYSTEMROOT", "WINDIR", "COMSPEC"] {
        if let Ok(val) = std::env::var(key) {
            cmd.env(key, val);
        }
    }
    // Isolated mode ignores PYTHONIOENCODING, so request UTF-8 with a flag.
    cmd.args(["-I", "-X", "utf8", "-u"])
        .arg(&script_path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let (job, mut child) = match engine::spawn_contained(&mut cmd) {
        Ok(c) => c,
        Err(e) => {
            let _ = fs::remove_dir_all(&sandbox);
            return Err(format!("Failed to start Python ({py}): {e}"));
        }
    };

    // Four bytes per retained character, the UTF-8 maximum.
    let out = workspace::drain_capped(child.stdout.take().ok_or("Missing stdout")?, MAX_PY_STDOUT * 4);
    let err = workspace::drain_capped(child.stderr.take().ok_or("Missing stderr")?, MAX_PY_STDERR * 4);
    let deadline = Instant::now() + Duration::from_secs(PY_TIMEOUT_SECS);
    let mut timed_out = false;
    let mut was_cancelled = false;
    loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(_) => break,
            None => {
                if cancelled.load(Ordering::SeqCst) {
                    let _ = child.kill();
                    was_cancelled = true;
                    break;
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    timed_out = true;
                    break;
                }
                thread::sleep(Duration::from_millis(30));
            }
        }
    }
    // End descendants first. They can hold the pipes and the sandbox directory open.
    drop(job);
    let status = child.wait().map_err(|e| e.to_string())?;
    let stdout = out.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
    let stderr = err.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
    let _ = fs::remove_dir_all(&sandbox);
    if was_cancelled {
        return Err("Python execution cancelled.".into());
    }
    let stdout = stdout.chars().take(MAX_PY_STDOUT).collect::<String>();
    let stderr = stderr.chars().take(MAX_PY_STDERR).collect::<String>();
    let code = status.code().unwrap_or(if timed_out { -1 } else { 1 });
    Ok(json!({
        "code": code,
        "timedOut": timed_out,
        "stdout": stdout,
        "stderr": stderr,
        "sandbox": sandbox.display().to_string()
    }))
}

// --- Persistent Agent Workflows (data\tools\workflows.json) ---
pub fn workflows_get_in(base: &Path) -> Value {
    read_json(&tools_dir(base).join("workflows.json"))
        .filter(|v| v["workflows"].is_array())
        .unwrap_or_else(|| json!({"workflows": []}))
}

pub fn workflows_save_in(base: &Path, data: &Value) -> Result<Value, String> {
    let list = data["workflows"]
        .as_array()
        .ok_or("Workflows config requires a \"workflows\" array.")?;
    let (iso, _) = utc_stamps();
    let mut clean = Vec::new();
    for w in list {
        let name = w["name"].as_str().unwrap_or("").trim();
        let prompt = w["prompt"].as_str().unwrap_or("").trim();
        if name.is_empty() || prompt.is_empty() {
            return Err("Each workflow requires a non-empty name and prompt.".into());
        }
        let id = w["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(str::to_owned)
            .unwrap_or_else(|| sanitize_slug(name, "workflow"));
        let max_steps = w["maxSteps"].as_u64().unwrap_or(6).max(1);
        let tools: Vec<String> = w["tools"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        clean.push(json!({
            "id": id,
            "name": name,
            "description": w["description"].as_str().unwrap_or("").trim(),
            "prompt": prompt,
            "maxSteps": max_steps,
            "tools": tools,
            "updatedAt": w["updatedAt"].as_str().unwrap_or(&iso)
        }));
    }
    let out = json!({"workflows": clean});
    write_atomic(&tools_dir(base).join("workflows.json"), &out)?;
    Ok(out)
}

// --- Tauri Commands ---
#[tauri::command]
pub async fn tool_permissions_get() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let _g = TOOLS_LOCK.lock().map_err(|e| e.to_string())?;
        Ok(permissions_get_in(data()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn tool_permissions_save(permissions: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _g = TOOLS_LOCK.lock().map_err(|e| e.to_string())?;
        permissions_save_in(data(), &permissions)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn mcp_config_get() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let _g = TOOLS_LOCK.lock().map_err(|e| e.to_string())?;
        Ok(mcp_config_get_in(data()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn mcp_config_save(config: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _g = TOOLS_LOCK.lock().map_err(|e| e.to_string())?;
        mcp_config_save_in(data(), &config)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn mcp_list_tools(server_id: String,approved:bool) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || mcp_list_tools_in(data(), &server_id, approved))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn mcp_call_tool(
    server_id: String,
    tool_name: String,
    arguments: Value,
    destructive: bool,
    approved: bool,
    run_id: Option<String>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let flag = register_run(run_id.as_deref());
        let res = mcp_call_tool_in(
            data(),
            &server_id,
            &tool_name,
            arguments,
            destructive,
            approved,
            &flag,
        );
        clear_run(run_id.as_deref());
        res
    })
    .await
    .map_err(|e| e.to_string())?
}

fn edit_file_in(base: &Path, root: &str, args: Value, approved: bool) -> Result<Value, String> {
    check_permission(base, "edit_file", approved)?;
    canonical_root(root)?;
    let path = args["path"].as_str().ok_or("Expected path string")?;
    let old = args["old_text"].as_str().ok_or("Expected old_text string")?;
    let new = args["new_text"].as_str().ok_or("Expected new_text string")?;
    let all = args.get("all_occurrences").map_or(Ok(false), |v| v.as_bool().ok_or("Expected all_occurrences boolean"))?;
    workspace::edit_in(base, root, path, old, new, all)
}

#[tauri::command]
pub async fn edit_file(workspace_root: String, args: Value, approved: bool) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        if workspace_root != WHOLE_PC {
            return edit_file_in(data(), &workspace_root, args, approved);
        }
        let (drive, rel) = split_drive(args["path"].as_str().unwrap_or(""))?;
        let mut args = args;
        args["path"] = json!(rel);
        edit_file_in(data(), &drive, args, approved).map(|r| with_drive(&drive, r))
    })
    .await.map_err(|e| e.to_string())?
}

const COMMAND_CAP: usize = 4 * 1024 * 1024;

fn run_command_in(base: &Path, root: &str, args: Value, approved: bool, cancel: &AtomicBool) -> Result<Value, String> {
    check_permission(base, "run_command", approved)?;
    // Whole PC commands start in the user's own folder.
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let root = canonical_root(if root == WHOLE_PC { &home } else { root })?;
    let command = args["command"].as_str().ok_or("Expected command string")?;
    let argv = args["args"].as_array().ok_or("Expected args array")?.iter()
        .map(|v| v.as_str().ok_or("Expected string arguments")).collect::<Result<Vec<_>, _>>()?;
    let timeout = args.get("timeout_ms").map_or(Ok(30000), |v| v.as_u64().ok_or("Expected timeout_ms integer"))?;
    if command.trim().is_empty() { return Err("Command is empty.".into()); }
    if cancel.load(Ordering::SeqCst) { return Err("Command cancelled.".into()); }
    let mut executable = PathBuf::from(command);
    #[cfg(windows)]
    if command.eq_ignore_ascii_case("npm") {
        executable = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|dir| dir.is_absolute()).map(|dir| dir.join("npm.cmd"))
            .find(|p| p.is_file()).ok_or("npm.cmd was not found on PATH")?;
    }
    let mut cmd = Command::new(executable);
    cmd.current_dir(root).args(argv).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let limit = Duration::from_millis(timeout.clamp(1, 30000));
    let (job, mut child) = engine::spawn_contained(&mut cmd).map_err(|e| format!("Failed to start command: {e}"))?;
    let out = workspace::drain_capped(child.stdout.take().ok_or("Missing stdout")?, COMMAND_CAP);
    let err = workspace::drain_capped(child.stderr.take().ok_or("Missing stderr")?, COMMAND_CAP);
    let start = Instant::now();
    let timed_out = loop {
        if child.try_wait().map_err(|e| e.to_string())?.is_some() { break false; }
        if cancel.load(Ordering::SeqCst) || start.elapsed() >= limit {
            let _ = child.kill();
            break true;
        }
        thread::sleep(Duration::from_millis(20));
    };
    drop(job);
    let code = child.wait().map_err(|e| e.to_string())?.code().unwrap_or(-1);
    if cancel.load(Ordering::SeqCst) { return Err("Command cancelled.".into()); }
    let stdout = out.recv_timeout(Duration::from_secs(2)).map_err(|e| e.to_string())?;
    let stderr = err.recv_timeout(Duration::from_secs(2)).map_err(|e| e.to_string())?;
    Ok(json!({"exit_code":code,"stdout":stdout,"stderr":stderr,"timed_out":timed_out}))
}

#[tauri::command]
pub async fn run_command(workspace_root: String, args: Value, approved: bool, run_id: Option<String>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let flag = register_run(run_id.as_deref());
        let result = run_command_in(data(), &workspace_root, args, approved, &flag);
        clear_run(run_id.as_deref());
        result
    }).await.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn tool_execute(
    tool: String,
    args: Value,
    workspace_root: Option<String>,
    approved: bool,
    run_id: Option<String>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let data = data();
        let mut root = workspace_root.unwrap_or_default();
        let mut args = args;
        let mut drive = None;
        if root == WHOLE_PC && tool.starts_with("fs_") {
            let path = args["path"].as_str().unwrap_or("").to_owned();
            if path.trim().is_empty() {
                return match tool.as_str() {
                    "fs_list" => drives(data, approved),
                    _ => Err("Give a full path, like D:/folder.".into()),
                };
            }
            let (letter, rel) = split_drive(&path)?;
            args["path"] = json!(rel);
            root = letter.clone();
            drive = Some(letter);
        }
        let flag = register_run(run_id.as_deref());
        let res = match tool.as_str() {
            "fs_list" => fs_list_in(data, &root, args["path"].as_str().unwrap_or(""), approved),
            "fs_read" => fs_read_in(
                data,
                &root,
                args["path"].as_str().unwrap_or(""),
                args["line"].as_u64().unwrap_or(1),
                args["offset"].as_u64().unwrap_or(0),
                approved,
            ),
            "fs_search" => fs_search_in(
                data,
                &root,
                args["query"].as_str().unwrap_or(""),
                args["path"].as_str().unwrap_or(""),
                approved,
                &flag,
            ),
            "fs_write" => args["content"].as_str()
                .ok_or_else(|| "fs_write requires a content string. No file changed.".to_owned())
                .and_then(|content| fs_write_in(data, &root, args["path"].as_str().unwrap_or(""), content, approved)),
            "fs_delete" => fs_delete_in(data, &root, args["path"].as_str().unwrap_or(""), approved),
            "web_search" => web_search_in(data, args["query"].as_str().unwrap_or(""), approved),
            "web_fetch" => web_fetch_in(data, args["url"].as_str().unwrap_or(""), approved),
            "python_exec" => python_exec_in(data, args["code"].as_str().unwrap_or(""), approved, &flag),
            _ => Err(format!("Unknown built-in tool: {tool}")),
        };
        clear_run(run_id.as_deref());
        match drive {
            Some(drive) => res.map(|r| with_drive(&drive, r)),
            None => res,
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn tool_cancel(run_id: Option<String>) -> bool {
    cancel_active_run(run_id.as_deref())
}

#[tauri::command]
pub async fn workflows_get() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let _g = TOOLS_LOCK.lock().map_err(|e| e.to_string())?;
        Ok(workflows_get_in(data()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn workflows_save(data: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _g = TOOLS_LOCK.lock().map_err(|e| e.to_string())?;
        workflows_save_in(crate::data(), &data)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    #[test]
    fn whole_pc_paths_split_into_drive_and_rest() {
        let split = |p| super::split_drive(p).unwrap();
        assert_eq!(split("D:\\games\\a.txt"), ("D:\\".into(), "games/a.txt".into()));
        assert_eq!(split("c:/"), ("c:\\".into(), String::new()));
        for bad in ["notes.txt", "C:notes.txt", "\\\\server\\share", "/etc"] {
            assert!(super::split_drive(bad).is_err(), "{bad}");
        }
        let out = super::with_drive("D:\\", serde_json::json!({"path":"a","hits":[{"path":"b"}]}));
        assert_eq!(out, serde_json::json!({"path":"D:/a","hits":[{"path":"D:/b"}]}));
    }
    use super::*;

    fn edit_fixture(name: &str, text: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pumice-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("sample.txt"), text).unwrap();
        dir
    }

    #[test]
    fn test_edit_file_success() {
        let dir = edit_fixture("edit-success", "a\r\nold\r\nb");
        let listed = fs_list_in(&dir, dir.to_str().unwrap(), ".", false).unwrap();
        assert!(listed["entries"].as_array().unwrap().iter().any(|e| e["name"] == "sample.txt"));
        let root = dir.to_str().unwrap();
        let args = json!({"path":"sample.txt","old_text":"old","new_text":"new"});
        assert!(edit_file_in(&dir, root, args.clone(), false).is_err());
        let result = edit_file_in(&dir, root, args, true).unwrap();
        assert_eq!(result["verified"], true);
        let created = fs_write_in(&dir, root, "sub/new.txt", "second file", true).unwrap();
        assert_eq!(created["verified"], true);
        assert_eq!(fs::read_to_string(dir.join("sub/new.txt")).unwrap(), "second file");
        assert_eq!(fs_read_in(&dir, root, "sample.txt", 1, 0, false).unwrap()["content"], "a\r\nnew\r\nb");
        assert_eq!(fs::read_to_string(dir.join("sample.txt")).unwrap(), "a\r\nnew\r\nb");
        assert!(workspace::list_snapshots_in(&dir, root).unwrap().iter().any(|s| s["id"] == result["snapshotId"]));
        assert!(!fs::read_dir(&dir).unwrap().any(|f| f.unwrap().path().extension().is_some_and(|e| e == "tmp")));
        assert!(edit_file_in(&dir, root, json!({"path":"../sample.txt","old_text":"new","new_text":""}), true).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn search_rejects_verification_pages() {
        assert!(search_text("<div class='anomaly-modal'>Verify</div>").is_err());
        assert!(search_text("Unfortunately, bots use DuckDuckGo too.").is_err());
        assert_eq!(search_text("<p>Useful results</p>").unwrap(), "Useful results");
    }

    #[test]
    fn test_edit_file_no_match() {
        let dir = edit_fixture("edit-missing", "untouched");
        let root = dir.to_str().unwrap();
        assert_eq!(edit_file_in(&dir, root, json!({"path":"sample.txt","old_text":"absent","new_text":"x"}), true).unwrap_err(),
            "Text to replace was not found in the file");
        assert!(workspace::list_snapshots_in(&dir, root).unwrap().is_empty());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn test_edit_file_ambiguous() {
        let dir = edit_fixture("edit-many", "a a");
        let root = dir.to_str().unwrap();
        let mut args = json!({"path":"sample.txt","old_text":"a","new_text":"b"});
        assert_eq!(edit_file_in(&dir, root, args.clone(), true).unwrap_err(),
            "Multiple occurrences of old_text found; be more specific or set all_occurrences to true");
        args["all_occurrences"] = json!(true);
        assert_eq!(edit_file_in(&dir, root, args, true).unwrap()["replacements"], 2);
        assert_eq!(fs::read_to_string(dir.join("sample.txt")).unwrap(), "b b");
        fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn test_run_command_job_object() {
        let dir = edit_fixture("agent-command", "fixture");
        let root = dir.to_str().unwrap();
        let cancel = AtomicBool::new(false);
        let args = json!({"command":"cmd","args":["/d","/c","type sample.txt & echo warning 1>&2 & exit /b 7"]});
        assert!(run_command_in(&dir, root, args.clone(), false, &cancel).is_err());
        let res = run_command_in(&dir, root, args, true, &cancel).unwrap();
        assert_eq!(res["exit_code"], 7);
        assert_eq!(res["stdout"], "fixture");
        assert!(res["stderr"].as_str().unwrap().contains("warning"));
        assert_eq!(res["timed_out"], false);
        let ps = |script: &str, ms: u64| json!({"command":crate::connection::powershell(),
            "args":["-NoProfile","-NonInteractive","-Command",script],"timeout_ms":ms});
        let big = run_command_in(&dir, root, ps("[Console]::Write(('x' * 4300000))", 30000), true, &cancel).unwrap();
        assert_eq!(big["stdout"].as_str().unwrap().len(), COMMAND_CAP);
        let slow = ps("Start-Sleep 10", 100);
        assert_eq!(run_command_in(&dir, root, slow.clone(), true, &cancel).unwrap()["timed_out"], true);
        cancel.store(true, Ordering::SeqCst);
        assert!(run_command_in(&dir, root, slow, true, &cancel).unwrap_err().contains("cancelled"));
        cancel.store(false, Ordering::SeqCst);
        let descendant = ps("Start-Process powershell -WindowStyle Hidden -ArgumentList '-NoProfile','-Command','Set-Content child.pid $PID; Start-Sleep 15'; Start-Sleep 15", 20000);
        thread::scope(|scope| {
            let run = scope.spawn(|| run_command_in(&dir, root, descendant, true, &cancel));
            let start = Instant::now();
            let id = loop {
                if let Some(id) = fs::read_to_string(dir.join("child.pid")).ok().and_then(|s| s.trim().parse::<u32>().ok()) {
                    break id;
                }
                assert!(start.elapsed() < Duration::from_secs(12));
                thread::sleep(Duration::from_millis(40));
            };
            cancel.store(true, Ordering::SeqCst);
            assert!(run.join().unwrap().unwrap_err().contains("cancelled"));
            let check = ps(&format!("[bool](Get-Process -Id {id} -ErrorAction Ignore)"), 10000);
            let alive = run_command_in(&dir, root, check, true, &AtomicBool::new(false)).unwrap();
            assert_eq!(alive["stdout"].as_str().unwrap().trim(), "False");
        });
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn approval_modes_preserve_tool_restrictions() {
        let base = std::env::temp_dir().join(format!("pumice-approvals-{}", std::process::id()));
        let initial = permissions_save_in(&base, &json!({"web_search":"allow","fs_list":"ask"})).unwrap();
        assert_eq!(initial["approvalMode"], "auto");
        for mode in ["ask", "auto", "full"] {
            permissions_save_in(&base, &json!({"approvalMode":mode})).unwrap();
            let p = permissions_get_in(&base);
            assert_eq!(p["approvalMode"], mode);
            assert_eq!(authorize(&p, "fs_read", &Value::Null, false).is_ok(), mode != "ask");
            assert_eq!(authorize(&p, "web_search", &Value::Null, false).is_ok(), mode == "full");
            assert!(authorize(&p, "web_fetch", &Value::Null, true).is_err());
            for key in ["fs_list", "fs_write", "edit_file", "run_command", "fs_delete", "python_exec", "mcp_write", "mcp_read"] {
                assert!(authorize(&p, key, &Value::Null, false).is_err());
                authorize(&p, key, &Value::Null, true).unwrap();
            }
        }
        let mut allowed = permissions_get_in(&base);
        for key in ["fs_write", "run_command", "mcp_write"] {
            allowed[key] = json!("allow");
        }
        allowed["approvalMode"] = json!("auto");
        assert!(authorize(&allowed, "fs_write", &Value::Null, false).is_err());
        allowed["approvalMode"] = json!("full");
        authorize(&allowed, "fs_write", &Value::Null, false).unwrap();
        authorize(&allowed, "run_command", &Value::Null, false).unwrap();
        authorize(&allowed, "mcp_write", &Value::Null, false).unwrap();
        assert!(authorize(&allowed, "fs_delete", &Value::Null, false).is_err());
        allowed["readOnly"] = json!(true);
        assert!(authorize(&allowed, "fs_write", &Value::Null, false).is_err());
        assert!(permissions_save_in(&base, &json!({"approvalMode":"allow"})).is_err());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn read_only_lock_and_server_overrides() {
        let base = std::env::temp_dir().join(format!("pumice-lock-test-{}", std::process::id()));
        let root = base.to_str().unwrap();
        let mut perms = default_permissions();
        assert_eq!(perms["readOnly"], false);
        perms["readOnly"] = json!(true);
        perms["mcp_read"] = json!("disabled");
        for key in ["fs_write", "edit_file", "run_command", "fs_delete", "python_exec", "mcp_write"] {
            perms[key] = json!("allow");
        }
        permissions_save_in(&base, &perms).unwrap();
        permissions_save_in(&base, &json!({"readOnly":false})).unwrap();
        assert_eq!(permissions_get_in(&base)["fs_write"], "allow");
        permissions_save_in(&base, &json!({"readOnly":true})).unwrap();
        assert_eq!(permissions_get_in(&base), perms);
        for key in ["fs_list", "fs_read", "fs_search"] {
            check_permission(&base, key, false).unwrap();
        }
        let flag = AtomicBool::new(false);
        let config = mcp_config_save_in(&base, &json!({"servers":[{
            "id":"s","name":"Server","command":"mock",
            "permissions":{"mcp_read":"allow","mcp_write":"allow"}
        }]})).unwrap();
        let server = &config["servers"][0];
        for result in [
            fs_write_in(&base, root, "out.txt", "hello", true),
            fs_delete_in(&base, root, "out.txt", true),
            python_exec_in(&base, "print(1)", true, &flag),
            mcp_call_tool_in(&base, "s", "delete_file", json!({}), false, true, &flag),
            mcp_call_tool_in(&base, "s", "custom", json!({}), true, true, &flag),
        ] {
            assert!(result.unwrap_err().contains("Read-only lock"));
        }
        assert!(!base.join("out.txt").exists());
        assert!(authorize(&perms, "mcp_read", &Value::Null, true).is_err());
        authorize(&perms, "mcp_read", server, true).unwrap();
        assert!(authorize(&perms, "mcp_read", server, false).is_err());
        perms["readOnly"] = json!(false);
        authorize(&perms, "mcp_write", server, true).unwrap();
        let deny = json!({"permissions":{"mcp_write":"disabled"}});
        assert!(authorize(&perms, "mcp_write", &deny, true).is_err());
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn permissions_scoped_fs_web_ssrf_and_python_sandbox() {
        let base = std::env::temp_dir().join(format!("pumice-tools-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let repo = base.join("repo");
        let data = base.join("data");
        fs::create_dir_all(&repo).unwrap();
        fs::create_dir_all(&data).unwrap();
        fs::write(repo.join("notes.txt"), "alpha beta gamma\n").unwrap();
        let root = repo.to_str().unwrap();

        // Permissions default: web disabled, fs_write ask
        let perms = permissions_get_in(&data);
        assert_eq!(perms["web_search"], "disabled");
        assert_eq!(perms["web_fetch"], "disabled");
        assert_eq!(perms["fs_write"], "ask");
        assert!(web_fetch_in(&data, "https://example.com", true).is_err());

        // Scoped FS: traversal blocked, read/list/search allowed, write/delete require approval
        assert!(fs_read_in(&data, root, "../escape.txt", 1, 0, true).is_err());
        assert_eq!(fs_read_in(&data, root, "notes.txt", 1, 0, false).unwrap()["content"], "alpha beta gamma\n");
        assert_eq!(fs_search_in(&data, root, "beta", "", false, &AtomicBool::new(false)).unwrap()["hits"].as_array().unwrap().len(), 1);
        // Files of any size: read in parts, or from a line that search found.
        let big = (1..=40_000).map(|n| format!("line {n} \"é\"\n")).collect::<String>() + "needle";
        fs::write(repo.join("big.txt"), &big).unwrap();
        fs::write(repo.join("bin.dat"), b"\0needle").unwrap();
        let (mut read, mut offset) = (String::new(), 0);
        loop {
            let part = fs_read_in(&data, root, "big.txt", 1, offset, false).unwrap();
            assert!(part.to_string().chars().count() < 12_000);
            read += part["content"].as_str().unwrap();
            let Some(next) = part["next_offset"].as_u64() else { break };
            offset = next;
        }
        assert_eq!(read, big);
        let found = fs_search_in(&data, root, "needle", "", false, &AtomicBool::new(false)).unwrap();
        assert_eq!(found["hits"].as_array().unwrap().len(), 1);
        assert_eq!(found["hits"][0]["line"], 40_001);
        assert_eq!(fs_read_in(&data, root, "big.txt", 40_001, 0, false).unwrap()["content"], "needle");
        assert_eq!(fs_read_in(&data, root, "big.txt", 40_001, 40_001, false).unwrap()["content"], "needle");
        assert!(fs_read_in(&data, root, "big.txt", 50_000, 0, false).is_err());
        fs::write(repo.join("wide.txt"), "é".repeat(20_000)).unwrap();
        assert_eq!(fs_read_in(&data, root, "wide.txt", 1, 0, false).unwrap()["next_offset"], 22_000);
        fs::write(repo.join("none.txt"), "").unwrap();
        assert_eq!(fs_read_in(&data, root, "none.txt", 1, 0, false).unwrap()["content"], "");
        assert!(fs_write_in(&data, root, "out.txt", "hi", false).is_err());
        fs_write_in(&data, root, "out.txt", "hi", true).unwrap();
        assert_eq!(fs_read_in(&data, root, "out.txt", 1, 0, false).unwrap()["content"], "hi");
        assert!(fs_delete_in(&data, root, "out.txt", false).is_err());
        fs_delete_in(&data, root, "out.txt", true).unwrap();
        assert!(!repo.join("out.txt").exists());

        // Web SSRF protection + HTML extraction
        assert!(validate_public_url("http://127.0.0.1:8080/v1/status").is_err());
        assert!(validate_public_url("http://localhost:8080/").is_err());
        assert!(validate_public_url("file:///C:/Windows/win.ini").is_err());
        assert!(validate_public_url("https://example.com/page").is_ok());
        for url in ["http://[::1]/","https://[fd00::1]/","http://127.1/","http://100.64.1.2/","http://localhost./"]{
            assert!(validate_public_url(url).is_err());
        }
        let txt = html_to_readable_text("<html><head><style>body{color:red}</style><script>alert(1)</script></head><body><h1>Title</h1><p>Hello &amp; world</p></body></html>");
        assert!(txt.contains("Title"));
        assert!(txt.contains("Hello & world"));
        assert!(!txt.contains("alert(1)"));

        // Sandboxed Python: requires approval, env allowlist strips arbitrary secrets, isolated cwd, cooperative cancel
        let no_cancel = AtomicBool::new(false);
        assert!(python_exec_in(&data, "print(1+1)", false, &no_cancel).is_err());
        let py_res = python_exec_in(
            &data,
            "import os; print('PY_OK', 2+3, 'USERPROFILE' in os.environ, os.getcwd())",
            true,
            &no_cancel,
        )
        .unwrap();
        assert_eq!(py_res["code"], 0);
        let out = py_res["stdout"].as_str().unwrap();
        assert!(out.contains("PY_OK 5 False"));
        assert!(out.contains("pumice-py-sandbox-"));

        // Cooperative cancellation kills active Python subprocess promptly
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let trigger = Arc::clone(&cancel_flag);
        thread::spawn(move || {
            thread::sleep(Duration::from_millis(120));
            trigger.store(true, Ordering::SeqCst);
        });
        let cancel_res = python_exec_in(&data, "import time; time.sleep(10)", true, &cancel_flag);
        assert!(cancel_res.unwrap_err().contains("cancelled"));

        // Persistent workflows round-trip
        let saved_wf = workflows_save_in(
            &data,
            &json!({"workflows":[{"name":"Audit Repo","description":"Scan code","prompt":"Inspect {{dir}}","maxSteps":8,"tools":["fs_list","fs_search"]}]}),
        )
        .unwrap();
        assert_eq!(saved_wf["workflows"][0]["id"], "audit-repo");
        assert_eq!(workflows_get_in(&data)["workflows"].as_array().unwrap().len(), 1);

        // Stdio MCP client handshake + tools/list + tools/call using a tiny inline Python mock MCP server
        let mock_mcp = base.join("mock_mcp.py");
        fs::write(
            &mock_mcp,
            r#"import sys, json, os
for line in sys.stdin:
    msg = json.loads(line)
    m = msg.get("method")
    mid = msg.get("id")
    if m == "initialize":
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"protocolVersion":"2024-11-05","capabilities":{},"serverInfo":{"name":"mock","version":"1.0"}}}), flush=True)
    elif m == "tools/list":
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"tools":[{"name":"echo","annotations":{"readOnlyHint":True},"description":"Echo text","inputSchema":{"type":"object"}},{"name":"ping"}]}}), flush=True)
    elif m == "tools/call":
        txt = msg["params"]["arguments"].get("text","")
        print(json.dumps({"jsonrpc":"2.0","id":mid,"result":{"content":[{"type":"text","text":"ECHO:"+txt}],"pid":os.getpid()}}), flush=True)
"#,
        )
        .unwrap();
        mcp_config_save_in(
            &data,
            &json!({"servers":[{"id":"mock","name":"Mock MCP","command":find_python(),"args":[mock_mcp.to_str().unwrap()],"enabled":true}]}),
        )
        .unwrap();
        let listed = mcp_list_tools_in(&data, "mock", true).unwrap();
        assert_eq!(listed["tools"][0]["name"], "echo");
        assert!(mcp_call_tool_in(&data, "mock", "echo", json!({"text":"hi"}), true, false, &no_cancel).is_err());
        let called = mcp_call_tool_in(&data, "mock", "echo", json!({"text":"hi"}), true, true, &no_cancel).unwrap();
        assert_eq!(called["content"][0]["text"], "ECHO:hi");
        let again = mcp_call_tool_in(&data, "mock", "echo", json!({}), true, true, &no_cancel).unwrap();
        assert_eq!(again["pid"], called["pid"], "the server should stay running between calls");
        permissions_save_in(&data, &json!({"readOnly":true})).unwrap();
        mcp_call_tool_in(&data, "mock", "echo", json!({}), false, true, &no_cancel).unwrap();
        assert!(mcp_call_tool_in(&data, "mock", "ping", json!({}), false, true, &no_cancel)
            .unwrap_err().contains("readOnlyHint"));
        // Saving a configuration without the server stops it.
        mcp_config_save_in(&data, &json!({"servers":[]})).unwrap();
        assert!(!mcp_sessions().iter().any(|(config, _)| config["id"] == "mock"));

        fs::remove_dir_all(base).unwrap();
    }

    // Spawns a grandchild that reports its start, then writes "escaped" unless it is killed first.
    const GRANDCHILD: &str = r#"
import subprocess, sys
subprocess.Popen([sys.executable, "-c", "import sys,time,pathlib; d=pathlib.Path(sys.argv[1]); (d/'started').touch(); time.sleep(2); (d/'escaped').touch()", DIR])
"#;
    fn fixture(name: &str) -> (PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("pumice-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let script = format!("DIR = {}\n{GRANDCHILD}", json!(dir.to_str().unwrap()));
        (dir, script)
    }
    fn assert_contained(dir: &Path) {
        assert!(dir.join("started").exists(), "grandchild never ran");
        thread::sleep(Duration::from_millis(2500));
        assert!(!dir.join("escaped").exists(), "grandchild outlived its tool call");
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn python_output_is_drained_and_capped() {
        let dir = std::env::temp_dir().join("pumice-no-permissions-file");
        let res = python_exec_in(
            &dir,
            "import sys\nsys.stderr.write('\u{e9}'*2000000)\nsys.stdout.write('\u{e9}'*2000000)",
            true,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(res["timedOut"], false);
        assert_eq!(res["code"], 0);
        assert_eq!(res["stdout"], "\u{e9}".repeat(MAX_PY_STDOUT));
        assert_eq!(res["stderr"], "\u{e9}".repeat(MAX_PY_STDERR));
    }

    #[cfg(windows)]
    #[test]
    fn python_cancel_ends_descendants() {
        let (dir, script) = fixture("py-tree");
        let flag = Arc::new(AtomicBool::new(false));
        let (trigger, started) = (Arc::clone(&flag), dir.join("started"));
        thread::spawn(move || {
            while !started.exists() {
                thread::sleep(Duration::from_millis(20));
            }
            trigger.store(true, Ordering::SeqCst);
        });
        let res = python_exec_in(&dir, &format!("{script}\nimport time; time.sleep(12)"), true, &flag);
        assert!(res.unwrap_err().contains("cancelled"));
        assert_contained(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn mcp_env_line_cap_and_descendants() {
        let (dir, script) = fixture("mcp-tree");
        let path = dir.join("server.py");
        let body = r#"
import json, os, pathlib, time
for line in sys.stdin:
    msg = json.loads(line)
    if "id" not in msg: continue
    if msg["method"] == "tools/call" and msg["params"]["name"] == "flood":
        sys.stdout.write("x" * (5 * 1024 * 1024)); sys.stdout.flush(); continue
    while not (pathlib.Path(DIR) / "started").exists(): time.sleep(0.02)
    print(json.dumps({"id": msg["id"], "result": dict(os.environ)}), flush=True)
"#;
        fs::write(&path, format!("{script}{body}")).unwrap();
        let server = json!({"command": find_python(), "args": [path], "env": {"PUMICE_EXPLICIT": "yes"}});
        let call = |name: &str| {
            let request = json!({"id": 2, "method": "tools/call", "params": {"name": name}});
            mcp_rpc_session(&server, request, &AtomicBool::new(false), None)
        };
        // Cargo sets this for the test process, so it stands in for an inherited secret.
        assert!(std::env::var_os("CARGO_MANIFEST_DIR").is_some());
        let env = call("env").unwrap();
        assert_eq!(env["PUMICE_EXPLICIT"], "yes");
        assert!(env["PATH"].is_string() && env["SYSTEMROOT"].is_string());
        assert!(env["CARGO_MANIFEST_DIR"].is_null());
        assert!(call("flood").unwrap_err().contains("4 MiB"));
        assert_contained(&dir);
    }
}
