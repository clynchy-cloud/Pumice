//! Point other agent apps at the model Pumice has loaded.
//! Each app is one "recipe": the built-in ones are in agents.json, and `agents.json` in the data folder adds or replaces them.
use serde_json::{json, Map, Value};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

const BUILT_IN: &str = include_str!("agents.json");

/// Built-in recipes, then the user's own; the same id replaces the built-in one.
fn recipes(base: &Path) -> Result<Vec<Value>, String> {
    let mut all: Vec<Value> = serde_json::from_str(BUILT_IN).map_err(|e| e.to_string())?;
    if let Ok(text) = fs::read_to_string(base.join("agents.json")) {
        let own: Vec<Value> = serde_json::from_str(&text)
            .map_err(|e| format!("Your agents.json could not be read: {e}"))?;
        for recipe in own {
            all.retain(|r| r["id"] != recipe["id"]);
            all.push(recipe);
        }
    }
    // The id names the backup file.
    all.retain(|r| {
        r["id"].as_str().is_some_and(|id| {
            !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
    });
    Ok(all)
}

/// `%NAME%` from the environment; None if it is not set.
fn expand(text: &str) -> Option<PathBuf> {
    let mut out = String::new();
    for (i, part) in text.split('%').enumerate() {
        if i % 2 == 1 {
            out.push_str(&env::var(part).ok()?);
        } else {
            out.push_str(part);
        }
    }
    Some(PathBuf::from(out))
}

fn strings(value: &Value) -> impl Iterator<Item = &str> {
    value.as_array().into_iter().flatten().filter_map(Value::as_str)
}

/// The program: a full path, or a name looked up on PATH.
fn program(recipe: &Value) -> Option<PathBuf> {
    strings(&recipe["find"]).find_map(|entry| {
        let path = expand(entry)?;
        if path.is_absolute() {
            return path.is_file().then_some(path);
        }
        env::split_paths(&env::var_os("PATH")?).find_map(|dir| {
            ["exe", "cmd", "bat"]
                .iter()
                .map(|ext| dir.join(&path).with_extension(ext))
                .find(|p| p.is_file())
        })
    })
}

/// Where one app's program is, if this PC has it.
pub fn find(id: &str) -> Option<PathBuf> {
    program(recipes(crate::data()).ok()?.iter().find(|r| r["id"] == id)?)
}

/// The first config file that exists, otherwise the last one listed.
fn config(recipe: &Value) -> Option<PathBuf> {
    let paths: Vec<PathBuf> = strings(&recipe["config"]).filter_map(expand).collect();
    paths.iter().find(|p| p.is_file()).or(paths.last()).cloned()
}

fn fill(template: &str, values: &[(&str, String)]) -> String {
    values
        .iter()
        .fold(template.to_owned(), |text, (key, value)| text.replace(key, value))
}

/// Writes `patch` into `target`, keeping everything else the file holds.
fn merge(target: &mut Value, patch: &Value, values: &[(&str, String)]) {
    match patch {
        Value::Object(fields) => {
            if !target.is_object() {
                *target = Value::Object(Map::new());
            }
            for (key, value) in fields {
                merge(&mut target[fill(key, values).as_str()], value, values);
            }
        }
        Value::String(text) if text == "{context}" => {
            *target = fill(text, values).parse::<u64>().map_or(Value::Null, |n| json!(n));
        }
        Value::String(text) => *target = json!(fill(text, values)),
        Value::Array(items) => {
            *target = Value::Array(
                items
                    .iter()
                    .map(|item| {
                        let mut slot = Value::Null;
                        merge(&mut slot, item, values);
                        slot
                    })
                    .collect(),
            )
        }
        other => *target = other.clone(),
    }
}

/// What connecting will do, in words, so it can be read before agreeing.
fn steps(recipe: &Value, exe: Option<&Path>) -> String {
    let file = config(recipe).map(|p| p.display().to_string()).unwrap_or_default();
    let mut lines = vec![format!("Changes {file}")];
    for args in recipe["run"].as_array().into_iter().flatten() {
        let program = exe.map(|p| p.display().to_string()).unwrap_or_default();
        lines.push(format!("Runs {program} {}", strings(args).collect::<Vec<_>>().join(" ")));
    }
    if recipe["json"].is_object() {
        lines.push(format!("Adds {}", recipe["json"]));
    }
    lines.join("\n")
}

fn backups(base: &Path, id: &str) -> (PathBuf, PathBuf) {
    let dir = base.join("agent-backups");
    (dir.join(format!("{id}.bak")), dir.join(format!("{id}.none")))
}

pub fn list_in(base: &Path) -> Result<Value, String> {
    Ok(recipes(base)?
        .iter()
        .map(|r| {
            let id = r["id"].as_str().unwrap_or_default();
            let exe = program(r);
            let (bak, none) = backups(base, id);
            json!({"id":id,"name":r["name"].as_str().unwrap_or(id),"found":exe.is_some(),
                "connected":bak.is_file()||none.is_file(),"chat":id=="hermes"||r["chat"].is_array(),"steps":steps(r, exe.as_deref())})
        })
        .collect())
}

pub fn connect_in(base: &Path, id: &str, agreed: &str, values: &[(&str, String)]) -> Result<(), String> {
    let recipe = recipes(base)?
        .into_iter()
        .find(|r| r["id"] == id)
        .ok_or("Unknown agent.")?;
    let exe = program(&recipe);
    if steps(&recipe, exe.as_deref()) != agreed {
        return Err("This agent's entry changed. Check the steps again.".into());
    }
    let file = config(&recipe).ok_or("This agent's entry has no config file.")?;
    let old = match fs::read_to_string(&file) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("Could not read {}: {e}", file.display())),
    };
    // Parse before touching anything: a file with comments or a typo is left as it is.
    let mut merged = None;
    if recipe["json"].is_object() {
        let mut current: Value = match &old {
            Some(text) => serde_json::from_str(text).map_err(|e| {
                format!("{} is not plain JSON, so it was not changed: {e}", file.display())
            })?,
            None => json!({}),
        };
        merge(&mut current, &recipe["json"], values);
        merged = Some(serde_json::to_string_pretty(&current).map_err(|e| e.to_string())?);
    }
    // Only the first connect saves a backup, so Disconnect returns to what was there before Pumice.
    let (bak, none) = backups(base, id);
    if !bak.is_file() && !none.is_file() {
        fs::create_dir_all(base.join("agent-backups")).map_err(|e| e.to_string())?;
        match &old {
            Some(text) => fs::write(&bak, text),
            None => fs::write(&none, ""),
        }
        .map_err(|e| e.to_string())?;
    }
    for args in recipe["run"].as_array().into_iter().flatten() {
        let exe = exe.as_ref().ok_or("That agent was not found on this PC.")?;
        let mut command = Command::new(exe);
        command.args(strings(args).map(|a| fill(a, values))).env("PYTHONUTF8", "1");
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        let done = command.output().map_err(|e| e.to_string())?;
        if !done.status.success() {
            let why = String::from_utf8_lossy(&done.stderr);
            return Err(format!("The agent refused a setting: {}", why.trim()));
        }
    }
    if let Some(text) = merged {
        if let Some(dir) = file.parent() {
            fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        fs::write(&file, text).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn disconnect_in(base: &Path, id: &str) -> Result<(), String> {
    let recipe = recipes(base)?
        .into_iter()
        .find(|r| r["id"] == id)
        .ok_or("Unknown agent.")?;
    let file = config(&recipe).ok_or("This agent's entry has no config file.")?;
    let (bak, none) = backups(base, id);
    if bak.is_file() {
        fs::copy(&bak, &file).map_err(|e| e.to_string())?;
        fs::remove_file(&bak).map_err(|e| e.to_string())
    } else if none.is_file() {
        // There was no file before. Keep ours aside instead of deleting it.
        if file.is_file() {
            fs::rename(&file, base.join("agent-backups").join(format!("{id}.removed")))
                .map_err(|e| e.to_string())?;
        }
        fs::remove_file(&none).map_err(|e| e.to_string())
    } else {
        Err("Pumice has not connected this agent.".into())
    }
}

/// The loaded model's id and context, as the engine reports them.
fn served() -> Result<[(&'static str, String); 3], String> {
    let list = crate::adapters::api("/v1/models", None)
        .map_err(|_| "Load a model first.".to_string())?;
    let rows = list["data"].as_array().ok_or("Load a model first.")?;
    let row = rows
        .iter()
        .find(|m| m["status"]["value"] == "loaded")
        .or_else(|| (rows.len() == 1).then(|| &rows[0]))
        .ok_or("Load a model first.")?;
    let model = row["id"].as_str().ok_or("Load a model first.")?;
    let context = row["context_length"]
        .as_u64()
        .or(row["meta"]["n_ctx"].as_u64())
        .or(row["max_model_len"].as_u64())
        .ok_or("The engine did not say how large the context is.")?;
    let url = crate::adapters::url("/v1/models")?;
    let url = url.strip_suffix("/models").unwrap_or(&url).to_owned();
    Ok([("{baseUrl}", url), ("{model}", model.to_owned()), ("{context}", context.to_string())])
}

/// The conversation as one prompt, for a program that only takes one.
fn prompt(messages: &Value) -> String {
    let said: Vec<(&str, String)> = messages
        .as_array()
        .into_iter()
        .flatten()
        .map(|m| {
            let text = m["content"].as_str().map(str::to_owned).unwrap_or_else(|| {
                let parts = m["content"].as_array().into_iter().flatten();
                parts.filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n")
            });
            (if m["role"] == "user" { "User" } else { "Assistant" }, text)
        })
        .collect();
    match said.as_slice() {
        [(_, only)] => only.clone(),
        many => format!(
            "Our conversation so far:\n\n{}\n\nReply to the last User message.",
            many.iter().map(|(who, text)| format!("{who}: {text}")).collect::<Vec<_>>().join("\n\n")
        ),
    }
}

/// One line of the program's output as a chat event. OpenCode's JSON is understood; other text is the reply.
fn event(line: &str) -> Option<String> {
    let delta = |key: &str, text: String| Some(json!({"choices":[{"delta":{key:text}}]}).to_string());
    let Ok(data) = serde_json::from_str::<Value>(line) else {
        return delta("content", format!("{line}\n"));
    };
    let part = &data["part"];
    match data["type"].as_str()? {
        "text" => delta("content", format!("{}\n\n", part["text"].as_str()?)),
        "reasoning" => delta("reasoning_content", format!("{}\n", part["text"].as_str()?)),
        "tool_use" => {
            let input = part["state"]["input"].as_object();
            let what = input.and_then(|i| i.values().find_map(Value::as_str)).unwrap_or_default();
            delta("reasoning_content", format!("→ {} {what}\n", part["tool"].as_str()?))
        }
        "error" => Some(json!({"error":{"message":data["error"].to_string()}}).to_string()),
        _ => None,
    }
}

/// The running program; dropping it (Stop, or the reply ending) closes it and whatever it started.
struct Running(std::process::Child);

impl Drop for Running {
    fn drop(&mut self) {
        #[cfg(windows)]
        if matches!(self.0.try_wait(), Ok(None)) {
            let mut kill = Command::new("taskkill");
            kill.args(["/T", "/F", "/PID", &self.0.id().to_string()]);
            std::os::windows::process::CommandExt::creation_flags(&mut kill, 0x0800_0000);
            let _ = kill.output();
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Runs a connected agent's program with the conversation and passes its reply on.
pub async fn chat(body: Value, mut send: impl FnMut(String) -> Result<(), String>) -> Result<(), String> {
    use std::io::{BufRead, Write};
    let id = body["agent"].as_str().unwrap_or_default().to_owned();
    let (mut running, mut lines) = tauri::async_runtime::spawn_blocking(move || {
        let base = crate::data();
        let recipe = recipes(base)?.into_iter().find(|r| r["id"] == id.as_str()).ok_or("Unknown agent.")?;
        let exe = program(&recipe).ok_or("That agent was not found on this PC.")?;
        let (bak, none) = backups(base, &id);
        if !bak.is_file() && !none.is_file() {
            return Err("Connect this agent first, under Settings > Engine > Agents.".to_string());
        }
        let values = served()?;
        let folder = match body["cwd"].as_str().map(Path::new).filter(|p| p.is_dir()) {
            Some(folder) => folder.to_owned(),
            None => base.join("agent-work"),
        };
        fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
        let log = fs::File::create(base.join("agent.log")).map_err(|e| e.to_string())?;
        let mut command = Command::new(exe);
        command
            .args(strings(&recipe["chat"]).map(|a| fill(a, &values)))
            .current_dir(folder)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(log);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::creation_flags(&mut command, 0x0800_0000);
        let mut child = command.spawn().map_err(|e| e.to_string())?;
        let mut input = child.stdin.take().ok_or("Could not talk to the agent.")?;
        let output = child.stdout.take().ok_or("Could not read the agent.")?;
        let text = prompt(&body["messages"]);
        std::thread::spawn(move || input.write_all(text.as_bytes()));
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        std::thread::spawn(move || {
            for line in std::io::BufReader::new(output).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        Ok((Running(child), rx))
    })
    .await
    .map_err(|e| e.to_string())??;
    while let Some(line) = lines.recv().await {
        if let Some(payload) = event(&line) {
            send(payload)?;
        }
    }
    if !running.0.wait().map_err(|e| e.to_string())?.success() {
        return Err("The agent stopped with an error. See agent.log in Pumice's data folder.".into());
    }
    send("[DONE]".into())
}

#[tauri::command]
pub async fn agent_list() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| list_in(crate::data()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn agent_connect(id: String, agreed: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let values = served()?;
        connect_in(crate::data(), &id, &agreed, &values)?;
        Ok(values[1].1.clone())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn agent_disconnect(id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || disconnect_in(crate::data(), &id))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_conversation_becomes_a_prompt_and_output_becomes_events() {
        assert_eq!(prompt(&json!([{"role":"user","content":"hi"}])), "hi");
        let two = prompt(&json!([{"role":"user","content":"a"},{"role":"assistant","content":"b"}]));
        assert!(two.contains("User: a") && two.contains("Assistant: b"));
        assert!(event(r#"{"type":"text","part":{"text":"ready"}}"#).unwrap().contains("ready"));
        let tool = event(r#"{"type":"tool_use","part":{"tool":"read","state":{"input":{"path":"n.txt"}}}}"#).unwrap();
        assert!(tool.contains("reasoning_content") && tool.contains("read n.txt"));
        assert!(event(r#"{"type":"step_start"}"#).is_none());
        assert!(event("plain words").unwrap().contains("plain words"));
    }

    #[test]
    fn built_in_entries_load_and_connect_then_disconnect_restores_the_file() {
        assert_eq!(recipes(Path::new("nowhere")).unwrap().len(), 2);
        let base = env::temp_dir().join(format!("pumice-agents-{}", std::process::id()));
        fs::create_dir_all(&base).unwrap();
        let file = base.join("app.json");
        fs::write(&file, r#"{"mine":1}"#).unwrap();
        let own = json!([{"id":"demo","name":"Demo","config":[file.to_str().unwrap()],
            "json":{"models":{"{model}":{"context":"{context}","url":"{baseUrl}"}}}}]);
        fs::write(base.join("agents.json"), own.to_string()).unwrap();
        let values = [("{baseUrl}", "http://x/v1".into()), ("{model}", "m1".into()), ("{context}", "4096".into())];
        let agreed = list_in(&base).unwrap()[2]["steps"].as_str().unwrap().to_owned();
        assert!(connect_in(&base, "demo", "something else", &values).is_err());
        connect_in(&base, "demo", &agreed, &values).unwrap();
        connect_in(&base, "demo", &agreed, &values).unwrap();
        let now: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(now, json!({"mine":1,"models":{"m1":{"context":4096,"url":"http://x/v1"}}}));
        disconnect_in(&base, "demo").unwrap();
        assert_eq!(fs::read_to_string(&file).unwrap(), r#"{"mine":1}"#);
        assert!(disconnect_in(&base, "demo").is_err());
        fs::remove_dir_all(&base).unwrap();
    }
}
