use crate::{
    adapters::{self, EngineAdapter, Kind},
    engine,
};
use reqwest::{
    blocking::{Client, Response},
    redirect::Policy,
};
use serde_json::Value;
use std::{io::BufRead, sync::Mutex, time::Duration};
use tauri::ipc::Channel;

fn base() -> String {
    format!("http://127.0.0.1:{}", crate::connection::port())
}
pub(crate) fn client(seconds: u64) -> Result<Client, String> {
    Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_millis(600))
        .timeout(Duration::from_secs(seconds))
        .build()
        .map_err(|e| e.to_string())
}
fn check(data: Value, basalt: bool) -> Result<Option<String>, String> {
    let Some(row) = data["data"].as_array().and_then(|a| a.first()) else {
        return Ok(None);
    };
    if basalt {
        match row["status"]["value"].as_str() {
            Some("failed") => {
                return Err(row["status"]["error"]
                    .as_str()
                    .unwrap_or("Model load failed")
                    .into())
            }
            Some("loaded") => (),
            _ => return Ok(None),
        }
    }
    Ok(row["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .map(String::from))
}
pub fn ready(basalt: bool) -> Result<Option<String>, String> {
    let result = client(2)?
        .get(format!("{}/v1/models", base()))
        .send()
        .and_then(Response::error_for_status)
        .and_then(Response::json);
    match result {
        Ok(data) => check(data, basalt),
        Err(_) => Ok(None),
    }
}
pub fn status() -> Option<Value> {
    let v = client(1)
        .ok()?
        .get(format!("{}/v1/status", base()))
        .send()
        .ok()?
        .json::<Value>()
        .ok()?;
    Some(v)
}
pub fn models() -> Option<Value> {
    client(1).ok()?.get(format!("{}/v1/models", base())).send().ok()?.json().ok()
}
pub fn identify() -> Option<(String, String, bool)> {
    let c = client(3).ok()?;
    let fetch = |path: &str| {
        c.get(format!("{}{path}", base()))
            .send()
            .ok()?
            .error_for_status()
            .ok()?
            .json::<Value>()
            .ok()
    };
    let status = fetch("/v1/status")?;
    let service = status["service"].as_str()?;
    if !matches!(service, "basalt" | "strata") {
        return None;
    }
    let models = fetch("/v1/models")?;
    let row = models["data"]
        .as_array()?
        .iter()
        .find(|r| r["owned_by"] == service && r["id"] == status["model"])?;
    let id = row["id"].as_str()?.to_owned();
    if id.is_empty() {
        return None;
    }
    Some((service.to_owned(), id, status["loaded"].as_bool()?))
}

pub fn unload(id: &str) -> Result<(), String> {
    let response = client(35)?
        .post(format!("{}/v1/unload", base()))
        .json(&serde_json::json!({"model":id}))
        .send()
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        return Err(format!(
            "Engine refused unload ({}). Finish any active requests and retry.",
            response.status()
        ));
    }
    let result = response.json::<Value>().map_err(|e| e.to_string())?;
    if result["loaded"] == true || result["status"] == "busy" {
        return Err("Engine is still active. Retry Free GPU.".into());
    }
    Ok(())
}

fn request(path: &str, body: Value) -> Result<Response, String> {
    let get = match path {
        "/health" | "/v1/status" | "/v1/models" => true,
        "/v1/load"
        | "/v1/unload"
        | "/v1/trim"
        | "/v1/answer_now"
        | "/apply-template"
        | "/api/extra/tokencount"
        | "/v1/chat/completions" => false,
        _ => return Err("Unsupported local endpoint".into()),
    };
    engine::require_running()?;
    let c = client(if path == "/v1/chat/completions" {
        7200
    } else {
        120
    })?;
    let url = adapters::url(path)?;
    let mut body = body;
    if let Some(kind) = engine::current_kind() {
        if path == "/v1/chat/completions" {
            kind.prepare(&mut body)
        } else if kind != Kind::Basalt && !(kind == Kind::Llama && path == "/apply-template") {
            return Err("Unsupported engine operation".into());
        }
    }
    let response = if get {
        c.get(url)
    } else {
        c.post(url).json(&body)
    }
    .headers(crate::credentials::headers()?)
    .send()
    .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        let status = response.status();
        let reason = response.json::<Value>().unwrap_or_default();
        return Err(format!(
            "Engine HTTP {status}: {}",
            reason["error"]["message"]
                .as_str()
                .unwrap_or("Request rejected")
        ));
    }
    Ok(response)
}
#[tauri::command]
pub async fn proxy(path: String, body: Value) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let text = request(&path, body)?.text().map_err(|e| e.to_string())?;
        Ok(serde_json::from_str(&text).unwrap_or(Value::String(text)))
    })
    .await
    .map_err(|e| e.to_string())?
}
fn events(
    reader: impl BufRead,
    mut send: impl FnMut(String) -> Result<(), String>,
) -> Result<(), String> {
    let mut data = Vec::new();
    for line in reader.lines() {
        let line = line.map_err(|e| e.to_string())?;
        if let Some(raw) = line.strip_prefix("data:") {
            data.push(raw.strip_prefix(' ').unwrap_or(raw).to_owned())
        }
        if line.is_empty() && !data.is_empty() {
            let payload = data.join("\n");
            data.clear();
            let done = payload == "[DONE]";
            send(payload)?;
            if done {
                break;
            }
        }
    }
    if !data.is_empty() {
        send(data.join("\n"))?
    }
    Ok(())
}
#[tauri::command]
pub async fn count(body: Value) -> Result<u64, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let rendered = request("/apply-template", body)?
            .json::<Value>()
            .map_err(|e| e.to_string())?;
        let prompt = rendered["prompt"]
            .as_str()
            .ok_or("Missing rendered prompt")?;
        if engine::current_kind() == Some(Kind::Llama) {
            return adapters::llama_count(prompt);
        }
        let result = request(
            "/api/extra/tokencount",
            serde_json::json!({"prompt":prompt}),
        )?
        .json::<Value>()
        .map_err(|e| e.to_string())?;
        result["results"][0]["value"]
            .as_u64()
            .ok_or("Missing token count".to_owned())
    })
    .await
    .map_err(|e| e.to_string())?
}

type Cancel = (String, tokio::sync::oneshot::Sender<()>);
static CURRENT: Mutex<Option<Cancel>> = Mutex::new(None);

#[tauri::command]
pub fn stop(id: String) -> Result<(), String> {
    let mut slot = CURRENT.lock().map_err(|_| "Stream unavailable")?;
    if slot.as_ref().is_some_and(|(key, _)| key == &id) {
        if let Some((_, cancel)) = slot.take() {
            let _ = cancel.send(());
        }
    }
    Ok(())
}

const MAX_PENDING_EVENT: usize = 16 * 1024 * 1024;

// Keep partial UTF-8 and partial SSE records until a complete event arrives.
fn drain(
    buffer: &mut Vec<u8>,
    mut send: impl FnMut(String) -> Result<(), String>,
) -> Result<bool, String> {
    let mut start = 0;
    for (i, byte) in buffer.iter().enumerate() {
        if *byte == b'\n' && (buffer[..=i].ends_with(b"\n\n") || buffer[..=i].ends_with(b"\n\r\n"))
        {
            let mut done = false;
            events(&buffer[start..=i], |payload| {
                done = payload == "[DONE]";
                send(payload)
            })?;
            start = i + 1;
            if done {
                return Ok(true);
            }
        }
    }
    buffer.drain(..start);
    if buffer.len() > MAX_PENDING_EVENT {
        return Err("Engine sent a stream event larger than 16 MiB. Generation stopped.".into());
    }
    Ok(false)
}

async fn generate(body: Value, channel: &Channel<String>) -> Result<(), String> {
    let client = reqwest::Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(3))
        .timeout(Duration::from_secs(7200))
        .build()
        .map_err(|e| e.to_string())?;
    // Another agent app answers through its own program instead of a server.
    if body["agent"].is_string() {
        return crate::agents::chat(body, |event| channel.send(event).map_err(|e| e.to_string())).await;
    }
    let mut body = body;
    let hermes = body["hermes"] == true;
    let request = if hermes {
        // Hermes runs its own model, tools and settings: it only gets the conversation.
        let body = serde_json::json!({"model":"hermes-agent","stream":true,"messages":body["messages"]});
        client
            .post(crate::hermes::URL)
            .bearer_auth(crate::hermes::key()?)
            .json(&body)
    } else {
        if let Some(kind) = engine::current_kind() {
            kind.prepare(&mut body)
        }
        client
            .post(adapters::url("/v1/chat/completions")?)
            .headers(crate::credentials::headers()?)
            .json(&body)
    };
    let shape = |event: String| if hermes { crate::hermes::translate(event) } else { event };
    let mut response = request
        .send()
        .await
        .map_err(|e| e.to_string())?;
    if !response.status().is_success() {
        let status = response.status();
        let reason = response.json::<Value>().await.unwrap_or_default();
        return Err(format!(
            "Engine HTTP {status}: {}",
            reason["error"]["message"]
                .as_str()
                .unwrap_or("Request rejected")
        ));
    }
    let mut buf = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        buf.extend_from_slice(&chunk);
        if drain(&mut buf, |event| {
            channel.send(shape(event)).map_err(|e| e.to_string())
        })? {
            return Ok(());
        }
    }
    if !buf.is_empty() {
        events(buf.as_slice(), |event| {
            channel.send(shape(event)).map_err(|e| e.to_string())
        })?
    }
    Ok(())
}

#[tauri::command]
pub async fn stream(id: String, mut body: Value, channel: Channel<String>) -> Result<(), String> {
    engine::require_running()?;
    if !body.is_object() {
        return Err("Expected chat object".into());
    }
    body["stream"] = Value::Bool(true);
    let (tx, rx) = tokio::sync::oneshot::channel();
    {
        let mut slot = CURRENT.lock().map_err(|_| "Stream unavailable")?;
        if slot.is_some() {
            return Err("Already generating".into());
        }
        *slot = Some((id.clone(), tx));
    }
    let result = tokio::select! {
        _=rx => Ok(()),
        result=generate(body,&channel)=>result,
    };
    let mut slot = CURRENT.lock().map_err(|_| "Stream unavailable")?;
    if slot.as_ref().is_some_and(|(key, _)| key == &id) {
        *slot = None;
    }
    result?;
    channel.send(String::new()).map_err(|e| e.to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    #[ignore = "Requires an idle local Basalt engine, PUMICE_TEST_PNG and PUMICE_TEST_PORT=8080"]
    fn live_attachment_budget() {
        let client = client(45).unwrap();
        let status = client
            .get(format!("{}/v1/status", base()))
            .send()
            .unwrap()
            .json::<Value>()
            .unwrap();
        assert_eq!(status["service"], "basalt");
        assert_eq!(status["loaded"], true);
        assert_ne!(status["busy"], true);
        let image = std::env::var("PUMICE_TEST_PNG").unwrap();
        let body = json!({
            "model":status["model"],"stream":false,"max_tokens":16384,
            "reasoning_effort":"none","chat_template_kwargs":{"enable_thinking":false},
            "messages":[{"role":"user","content":[
                {"type":"image_url","image_url":{"url":format!("data:image/png;base64,{image}")}},
                {"type":"text","text":"Reply with only the word from the text file.\n\nFile: check.txt\nPASS"}
            ]}]
        });
        let response = client
            .post(format!("{}/v1/chat/completions", base()))
            .json(&body)
            .send()
            .unwrap();
        let code = response.status();
        let result = response.json::<Value>().unwrap();
        assert!(code.is_success(), "{code}: {}", result["error"]);
        assert!(result["choices"][0]["message"]["content"]
            .as_str()
            .is_some_and(|s| !s.is_empty()));
        println!("Live response {code}, usage {}", result["usage"]);
    }
    #[test]
    fn readiness() {
        let mut models = json!({"data":[{"id":"runtime-id","status":{"value":"loading"}}]});
        assert_eq!(check(models.clone(), false).unwrap().unwrap(), "runtime-id");
        assert!(check(models.clone(), true).unwrap().is_none());
        models["data"][0]["status"]["value"] = json!("loaded");
        assert_eq!(check(models, true).unwrap().unwrap(), "runtime-id");
        assert!(request("https://example.org", Value::Null).is_err());
    }
    #[test]
    fn fragmented() {
        let mut buf = Vec::new();
        let mut received = Vec::new();
        for &b in "data: α\r\n\r\ndata: β\n\ndata: [DONE]\n\n".as_bytes() {
            buf.push(b);
            drain(&mut buf, |event| {
                received.push(event);
                Ok(())
            })
            .unwrap();
        }
        assert_eq!(received, ["α", "β", "[DONE]"]);
    }
    #[test]
    fn pending_event_is_capped() {
        let mut received = Vec::new();
        let mut buf = b"data: ok\n\ndata: ".to_vec();
        buf.resize(buf.len() + MAX_PENDING_EVENT - 6, b'x');
        let mut send = |event| {
            received.push(event);
            Ok(())
        };
        assert_eq!(drain(&mut buf, &mut send), Ok(false));
        assert_eq!(buf.len(), MAX_PENDING_EVENT);
        buf.push(b'x');
        assert!(drain(&mut buf, &mut send).unwrap_err().contains("16 MiB"));
        assert_eq!(received, ["ok"]);
    }
    #[test]
    fn sse() {
        let mut received = Vec::new();
        events(
            ":keepalive\r\ndata: α\r\ndata: β\r\n\r\ndata: [DONE]\n\n".as_bytes(),
            |v| {
                received.push(v);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(received, ["α\nβ", "[DONE]"]);
    }
}
