use reqwest::Url;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex, MutexGuard, OnceLock,
};

// Holds the selected server model. Never hold it across a request.
static ACTIVE: Mutex<Option<Value>> = Mutex::new(None);
static CHANGING: AtomicBool = AtomicBool::new(false);
pub fn settings() -> &'static Value {
    static CONFIG: OnceLock<Value> = OnceLock::new();
    CONFIG.get_or_init(|| {
        crate::read_json(&crate::data().join("connections.json"))
            .unwrap_or_else(|| json!({"kind":"managed"}))
    })
}
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Kind {
    Basalt,
    Strata,
    Llama,
    Studio,
    Ollama,
    Compatible,
}
use Kind::*;
pub trait EngineAdapter {
    fn capabilities(self) -> Value;
    fn catalog(self, reply: &Value) -> Vec<Value>;
    fn prepare(self, body: &mut Value);
    fn lifecycle(self, id: &str, load: bool) -> Option<(&'static str, Value)>;
}
impl EngineAdapter for Kind {
    fn capabilities(self) -> Value {
        json!({"basalt":self==Basalt,"count":matches!(self,Basalt|Llama),
        "reasoning":matches!(self,Basalt|Strata|Llama),"topK":matches!(self,Basalt|Strata|Llama),
        "unload":self.lifecycle("",false).is_some()})
    }
    fn catalog(self, reply: &Value) -> Vec<Value> {
        let (list, key, name) = match self {
            Studio => ("models", "key", "LM Studio"),
            Ollama => ("models", "name", "Ollama"),
            Llama => ("data", "id", "llama.cpp"),
            Basalt => ("data", "id", "Basalt"),
            Strata => ("data", "id", "Strata"),
            Compatible => ("data", "id", "OpenAI compatible"),
        };
        reply[list]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| {
                if row["type"] == "embedding" {
                    return None;
                }
                let id = row[key].as_str().filter(|v| !v.is_empty())?;
                Some(
                    json!({"engine":name,"file":format!("endpoint/{id}"),"name":id,
            "context":row["context_length"].as_u64().or(row["max_model_len"].as_u64()),
            "vision":row["capabilities"]["vision"],"instance":row["loaded_instances"][0]}),
                )
            })
            .collect()
    }
    fn prepare(self, body: &mut Value) {
        if let Some(map) = body.as_object_mut() {
            let model_lc = map
                .get("model")
                .and_then(Value::as_str)
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let thinking_off = map
                .get("reasoning_effort")
                .and_then(Value::as_str)
                .is_some_and(|e| e == "none" || e == "off")
                || map
                    .get("chat_template_kwargs")
                    .is_some_and(|v| v["enable_thinking"] == false);
            let greedy = map
                .get("temperature")
                .and_then(Value::as_f64)
                .is_some_and(|t| t == 0.0);
            if self != Basalt {
                map.remove("session_id");
            }
            if !matches!(self, Basalt | Strata | Llama) {
                for key in [
                    "top_k",
                    "reasoning_effort",
                    "chat_template_kwargs",
                    "cache_prompt",
                    "reasoning_budget_tokens",
                    "thinking_budget_tokens",
                    "reasoning_budget",
                ] {
                    map.remove(key);
                }
            }
            // Only send sampler extensions supported by this chat API.
            let ling = self == Strata
                && (model_lc.contains("ling-3.2") || model_lc.contains("ling32"));
            if ling || !matches!(self, Basalt | Strata | Llama) {
                map.remove("min_p");
            }
            if ling || matches!(self, Ollama | Compatible) {
                map.remove("repeat_penalty");
            }
            if self == Basalt {
                if let Some(value) = map.remove("repeat_penalty") {
                    map.insert("repetition_penalty".into(), value);
                }
            }
            // Qwen thinking models loop heavily without a presence penalty. Apply Qwen's recommended
            // 1.5 default when thinking is on, sampling is non-greedy, and the user left it unset/0.
            if model_lc.contains("qwen") && !thinking_off && !greedy {
                let needs_penalty = match map.get("presence_penalty").and_then(Value::as_f64) {
                    None => true,
                    Some(v) => v == 0.0,
                };
                if needs_penalty {
                    map.insert("presence_penalty".into(), json!(1.5));
                }
            }
            if self == Basalt {
                if thinking_off {
                    map.remove("reasoning_budget_tokens");
                    map.remove("thinking_budget_tokens");
                    map.remove("reasoning_budget");
                } else if !map.contains_key("reasoning_budget_tokens") {
                    match map.get("reasoning_effort").and_then(Value::as_str) {
                        Some("low") => { map.insert("reasoning_budget_tokens".into(), json!(1024)); }
                        Some("medium") => { map.insert("reasoning_budget_tokens".into(), json!(3072)); }
                        Some("high") => { map.insert("reasoning_budget_tokens".into(), json!(4096)); }
                        _ => {}
                    }
                }
            }
            if self == Strata {
                map.remove("reasoning_budget_tokens");
                map.remove("thinking_budget_tokens");
                map.remove("reasoning_budget");
            }
            if self == Llama {
                // Templates such as gpt-oss read reasoning_effort; Qwen-style ones only obey a thinking budget.
                let explicit_budget = map.remove("reasoning_budget_tokens");
                if let Some(budget) = explicit_budget {
                    if !thinking_off {
                        map.insert("thinking_budget_tokens".into(), budget.clone());
                        map.insert("reasoning_budget".into(), budget);
                    }
                } else {
                    match map.get("reasoning_effort").and_then(Value::as_str) {
                        Some("low") => {
                            map.insert("thinking_budget_tokens".into(), json!(1024));
                            map.insert("reasoning_budget".into(), json!(1024));
                        }
                        Some("medium") => {
                            map.insert("thinking_budget_tokens".into(), json!(4096));
                            map.insert("reasoning_budget".into(), json!(4096));
                        }
                        Some("high") => {
                            map.insert("thinking_budget_tokens".into(), json!(8192));
                            map.insert("reasoning_budget".into(), json!(8192));
                        }
                        Some("none") => { map.remove("reasoning_effort"); }
                        _ => {}
                    }
                }
                if map.get("reasoning_effort").and_then(Value::as_str) == Some("none") {
                    map.remove("reasoning_effort");
                }
                if thinking_off {
                    map.remove("thinking_budget_tokens");
                    map.insert("reasoning_budget".into(), json!(0));
                }
            }
        }
    }
    fn lifecycle(self, id: &str, load: bool) -> Option<(&'static str, Value)> {
        Some(match (self, load) {
            (Studio, true) => (
                "/api/v1/models/load",
                json!({"model":id,"echo_load_config":true}),
            ),
            (Studio, false) => ("/api/v1/models/unload", json!({"instance_id":id})),
            (Ollama, _) => (
                "/api/generate",
                json!({"model":id,"stream":false,"keep_alive":if load{-1}else{0}}),
            ),
            (Basalt | Strata, true) => ("/v1/load", json!({"model":id})),
            (Basalt | Strata, false) => ("/v1/unload", json!({"model":id})),
            _ => return None,
        })
    }
}
pub fn native(file: &str) -> Kind {
    let name = file.to_lowercase();
    if name.ends_with(".basalt") {
        Basalt
    } else if name.ends_with(".gguf") {
        Llama
    } else {
        Strata
    }
}
pub fn props() -> Result<Value, String> {
    api("/props", None)
}
pub fn endpoint() -> Option<Kind> {
    match settings()["kind"].as_str() {
        Some("managed") | None => None,
        Some("studio") => Some(Studio),
        Some("ollama") => Some(Ollama),
        Some("llama") => Some(Llama),
        Some("basalt") => Some(Basalt),
        Some("strata") => Some(Strata),
        _ => Some(Compatible),
    }
}
pub fn validate(input: &str) -> Result<String, String> {
    let u = Url::parse(input.trim()).map_err(|_| "Invalid server URL")?;
    let local = matches!(u.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
    if !(u.scheme() == "https" || local && u.scheme() == "http")
        || !u.username().is_empty()
        || u.password().is_some()
        || u.query().is_some()
        || u.fragment().is_some()
    {
        return Err("Use HTTPS or loopback HTTP without credentials, query or fragment.".into());
    }
    Ok(u.as_str()
        .trim_end_matches('/')
        .trim_end_matches("/v1")
        .to_owned())
}
pub fn url(path: &str) -> Result<String, String> {
    let Some(kind) = endpoint() else {
        return Ok(format!("http://127.0.0.1:{}{path}", crate::connection::port()));
    };
    let raw = settings()["url"].as_str().ok_or("No server URL")?;
    let base = validate(raw)?;
    if kind == Compatible
        && !raw.trim_end_matches('/').ends_with("/v1")
        && Url::parse(raw).map_err(|_| "Invalid URL")?.path() != "/"
    {
        return Ok(format!(
            "{base}{}",
            path.strip_prefix("/v1").unwrap_or(path)
        ));
    }
    Ok(format!("{base}{path}"))
}
pub fn api(path: &str, body: Option<Value>) -> Result<Value, String> {
    let c = crate::transport::client(if body.is_some() { 300 } else { 5 })?;
    let url = url(path)?;
    let request = if let Some(body) = body {
        c.post(url).json(&body)
    } else {
        c.get(url)
    };
    request
        .headers(crate::credentials::headers()?)
        .send()
        .and_then(|r| r.error_for_status())
        .and_then(|r| r.json())
        .map_err(|e| e.to_string())
}
pub fn llama_count(prompt: &str) -> Result<u64, String> {
    api(
        "/tokenize",
        Some(json!({"content":prompt,"parse_special":true})),
    )?["tokens"]
        .as_array()
        .map(|a| a.len() as u64)
        .ok_or("Missing tokens".into())
}
fn discover(kind: Kind) -> Result<Vec<Value>, String> {
    let path = match kind {
        Studio => "/api/v1/models",
        Ollama => "/api/tags",
        _ => "/v1/models",
    };
    Ok(kind.catalog(&api(path, None)?))
}
#[tauri::command]
pub async fn models(rescan: Option<bool>) -> Result<Vec<Value>, String> {
    tauri::async_runtime::spawn_blocking(move || match endpoint() {
        Some(k) => {
            let rows=discover(k)?;
            if matches!(k,Basalt|Strata){
                static FIRST:std::sync::Once=std::sync::Once::new();
                FIRST.call_once(||{
                    if let Ok(v)=api("/v1/status",None){
                        if v["loaded"]==true{
                            if let Some(row)=rows.iter().find(|row|row["name"]==v["model"]){
                                let mut status=json!({"file":row["file"],"id":row["name"],"attached":true,
                                    "context":settings()["context"].as_u64().unwrap_or(4096)});
                                status_fields(k,&mut status,&v);
                                if let Ok(mut active)=ACTIVE.lock(){*active=Some(status)}
                            }
                        }
                    }
                });
            }
            Ok(rows)
        },
        None => {
            let mut rows = crate::models();
            // Keep GGUF files in the Basalt folder out of the launch catalog used by the engine.
            #[cfg(windows)]
            if let Some(dir) = crate::connection::old_gguf_folder() {
                for mut row in crate::gguf_models(&dir) {
                    if rows.iter().any(|r| r["file"] == row["file"]) {
                        continue;
                    }
                    row["engine"] = json!("GGUF");
                    row["storageOnly"] = json!(true);
                    rows.push(row);
                }
            }
            #[cfg(windows)]
            crate::scan::extend(&mut rows, rescan.unwrap_or(false))?;
            Ok(rows)
        },
    })
    .await
    .map_err(|e| e.to_string())?
}
fn same_instance(kind: Kind, active: &Value, next: &Value) -> bool {
    kind == Studio && next["instance"]["id"].is_string()
        && active["id"] == next["instance"]["id"] && active["file"] == next["file"]
}
fn active() -> Result<MutexGuard<'static, Option<Value>>, String> {
    ACTIVE.lock().map_err(|_| "Connection unavailable".into())
}
pub fn change(kind: Kind, file: Option<String>) -> Result<(), String> {
    if CHANGING.swap(true, Ordering::SeqCst) {
        return Err("Server busy".into());
    }
    let result = replace(kind, file);
    CHANGING.store(false, Ordering::SeqCst);
    result
}
fn replace(kind: Kind, file: Option<String>) -> Result<(), String> {
    let next = if let Some(f) = file {
        Some(
            discover(kind)?
                .into_iter()
                .find(|v| v["file"] == f)
                .ok_or("Unknown model")?,
        )
    } else {
        None
    };
    let current = active()?.clone();
    if let Some(row) = &current {
        // Re-selecting the active instance must not unload it and reuse a stale ID.
        if next.as_ref().is_some_and(|n| same_instance(kind, row, n)) {
            return Ok(());
        }
        if let Some((path, body)) =
            kind.lifecycle(row["id"].as_str().ok_or("Missing model")?, false)
        {
            let reply = api(path, Some(body))?;
            if reply["loaded"] == true || reply["status"] == "busy" || reply["success"] == false {
                return Err("Server did not release the current model".into());
            }
        }
        *active()? = None;
    }
    let Some(row) = next else { return Ok(()) };
    let name = row["name"].as_str().ok_or("Missing model")?;
    let mut id = name.to_owned();
    let mut context = row["context"].as_u64();
    let mut caps = kind.capabilities();
    caps["vision"] = row["vision"].clone();
    if kind == Studio && row["instance"]["id"].is_string() {
        id = row["instance"]["id"].as_str().unwrap().into();
        context = row["instance"]["config"]["context_length"].as_u64();
    } else if let Some((p, b)) = kind.lifecycle(name, true) {
        let response = api(p, Some(b))?;
        if kind == Studio {
            id = response["instance_id"]
                .as_str()
                .ok_or("Missing LM Studio instance ID")?
                .into();
            context = response["load_config"]["context_length"].as_u64();
        }
    }
    if kind == Llama {
        if let Ok(props) = api("/props", None) {
            context = props["default_generation_settings"]["n_ctx"]
                .as_u64()
                .or(context);
            caps["vision"] = props["modalities"]["vision"].clone();
        }
    } else if kind == Ollama {
        if let Ok(ps) = api("/api/ps", None) {
            context = ps["models"]
                .as_array()
                .and_then(|a| a.iter().find(|v| v["name"] == name))
                .and_then(|v| v["context_length"].as_u64());
        }
        if let Ok(info) = api("/api/show", Some(json!({"model":name}))) {
            if let Some(c) = info["capabilities"].as_array() {
                caps["vision"] = json!(c.iter().any(|v| v == "vision"))
            }
        }
    }
    let missing = context.is_none().then_some("context");
    let mut selected = json!({"file":row["file"],"id":id,"caps":caps,
        "missing":missing.into_iter().collect::<Vec<_>>(),
        "context":context.or(settings()["context"].as_u64()).unwrap_or(4096)});
    if matches!(kind, Basalt | Strata) {
        status_fields(kind, &mut selected, &api("/v1/status", None).unwrap_or_default());
        selected["caps"]["efforts"] = efforts(&api("/v1/models", None).unwrap_or_default(), &id);
    }
    *active()? = Some(selected);
    Ok(())
}
// The effort levels the engine lists for this model, so the menu can leave out the rest.
pub fn efforts(models: &Value, id: &str) -> Value {
    models["data"]
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["id"] == id))
        .map_or(Value::Null, |row| row["reasoning"]["supported_efforts"].clone())
}
pub fn status_fields(kind: Kind, s: &mut Value, v: &Value) {
    let ctx = v["context"]["max_positions"]
        .as_u64()
        .or_else(|| v["context"]["native"].as_u64())
        .or_else(|| {
            [
                "cache_max_tokens",
                "context_length",
                "n_ctx",
                "max_context",
                "ctx_size",
                "context_size",
            ]
            .iter()
            .find_map(|key| v[*key].as_u64())
        });
    let mut missing = Vec::new();
    match ctx.filter(|&n| n > 0) {
        Some(n) => s["context"] = json!(n),
        None => missing.push("context"),
    }
    if !v["vision"]["enabled"].is_boolean() {
        missing.push("vision");
    }
    s["missing"] = json!(missing);
    s["kvCapacity"] = v["context"]["elastic_kv_ceiling"].clone();
    s["caps"] = kind.capabilities();
    s["caps"]["vision"] = v["vision"]["enabled"].clone();
    s["mtp"] = v["ling32"]["mtp"]["acceptance"].clone();
}
// Both engines report GPU memory in GET /v1/status. Their /v1/vram is a POST that resizes the
// reserve, so it must never be used for reading.
pub fn engine_memory(v: &Value) -> Option<(u64, u64)> {
    let gpu = &v["machine"]["gpu"];
    let used = gpu["used_mib"].as_f64().filter(|n| *n >= 0.0)?;
    let total = gpu["total_mib"].as_f64().filter(|n| *n > 0.0)?;
    Some((used as u64, total as u64))
}
#[cfg(windows)]
pub fn poll(kind: Kind) -> Option<Value> {
    matches!(kind, Basalt | Strata).then(|| api("/v1/status", None).ok())?
}
pub fn status() -> Result<Value, String> {
    let mut row = active()?
        .clone()
        .unwrap_or_else(|| json!({"file":null,"id":null}));
    row["busy"] = json!(CHANGING.load(Ordering::SeqCst));
    Ok(row)
}
pub fn running() -> Result<(), String> {
    let row = status()?;
    if row["busy"] == true {
        return Err("Server is switching models. Retry when it finishes.".into());
    }
    row["id"]
        .as_str()
        .map(|_| ())
        .ok_or("Select a server model first".into())
}
#[cfg(test)]
mod tests {
    #[test]
    fn efforts_come_from_the_loaded_models_row() {
        let models = serde_json::json!({"data":[{"id":"a","reasoning":{"supported_efforts":["low"]}}]});
        assert_eq!(super::efforts(&models, "a"), serde_json::json!(["low"]));
        assert!(super::efforts(&models, "b").is_null());
    }
    use super::*;
    #[test]
    fn optional_sampling_by_backend() {
        for kind in [Basalt, Strata, Llama, Studio, Ollama, Compatible] {
            let mut blank = json!({});
            kind.prepare(&mut blank);
            assert_eq!(blank,json!({}));
            let mut body = json!({"min_p":0.1,"repeat_penalty":1.2,"seed":0,"stop":["end"]});
            kind.prepare(&mut body);
            assert_eq!(body["seed"],0);
            assert_eq!(body["stop"],json!(["end"]));
            assert_eq!(body.get("min_p").is_some(), matches!(kind, Basalt | Strata | Llama));
            assert_eq!(body.get("repeat_penalty").is_some(), matches!(kind, Strata | Llama | Studio));
            assert_eq!(body.get("repetition_penalty").is_some(),kind==Basalt);
        }
        let mut ling = json!({"model":"Ling-3.2-Air","min_p":0.1,"repeat_penalty":1.2});
        Strata.prepare(&mut ling);
        assert_eq!(ling,json!({"model":"Ling-3.2-Air"}));
    }
    #[test]
    fn llama_off_is_per_request() {
        let mut off = json!({"reasoning_effort":"none","chat_template_kwargs":{"enable_thinking":false}});
        Llama.prepare(&mut off);
        assert_eq!(off, json!({"chat_template_kwargs":{"enable_thinking":false},"reasoning_budget":0}));
        let mut on = json!({"reasoning_effort":"high"});
        Llama.prepare(&mut on);
        assert_eq!(on, json!({"reasoning_effort":"high","thinking_budget_tokens":8192,"reasoning_budget":8192}));
        let mut mid = json!({"reasoning_effort":"medium"});
        Llama.prepare(&mut mid);
        assert_eq!(mid, json!({"reasoning_effort":"medium","thinking_budget_tokens":4096,"reasoning_budget":4096}));
        let mut step = json!({"reasoning_effort":"high","reasoning_budget_tokens":1536});
        Llama.prepare(&mut step);
        assert_eq!(step, json!({"reasoning_effort":"high","thinking_budget_tokens":1536,"reasoning_budget":1536}));
        let mut most = json!({"reasoning_effort":"xhigh"});
        Llama.prepare(&mut most);
        assert_eq!(most, json!({"reasoning_effort":"xhigh"}));
    }
    #[test]
    fn basalt_budgets_and_qwen_presence_penalty() {
        let mut high = json!({"model":"Qwen4-35B-A3B","reasoning_effort":"high","temperature":1.0});
        Basalt.prepare(&mut high);
        assert_eq!(high["reasoning_budget_tokens"], 4096);
        assert_eq!(high["presence_penalty"], 1.5);

        let mut follow = json!({"model":"Qwen4-35B-A3B","reasoning_effort":"high","reasoning_budget_tokens":1536,"presence_penalty":0.5});
        Basalt.prepare(&mut follow);
        assert_eq!(follow["reasoning_budget_tokens"], 1536);
        assert_eq!(follow["presence_penalty"], 0.5);

        let mut off = json!({"model":"Qwen4-35B-A3B","reasoning_effort":"none","reasoning_budget_tokens":1024,"chat_template_kwargs":{"enable_thinking":false}});
        Basalt.prepare(&mut off);
        assert!(off.get("reasoning_budget_tokens").is_none());
        assert!(off.get("presence_penalty").is_none());

        let mut greedy = json!({"model":"Qwen4-35B-A3B","reasoning_effort":"high","temperature":0.0});
        Basalt.prepare(&mut greedy);
        assert!(greedy.get("presence_penalty").is_none());

        let mut xhigh = json!({"model":"DeepSeek-R1","reasoning_effort":"xhigh"});
        Basalt.prepare(&mut xhigh);
        assert!(xhigh.get("reasoning_budget_tokens").is_none());
        assert!(xhigh.get("presence_penalty").is_none());

        let mut ollama_qwen = json!({"model":"qwen3.5:35b","reasoning_effort":"high","reasoning_budget_tokens":1536,"temperature":1.0});
        Ollama.prepare(&mut ollama_qwen);
        assert!(ollama_qwen.get("reasoning_budget_tokens").is_none());
        assert_eq!(ollama_qwen["presence_penalty"], 1.5);

        let mut strata_qwen = json!({"model":"Qwen4-35B-A3B","reasoning_effort":"high","reasoning_budget_tokens":1536});
        Strata.prepare(&mut strata_qwen);
        assert!(strata_qwen.get("reasoning_budget_tokens").is_none());
        assert_eq!(strata_qwen["presence_penalty"], 1.5);
    }
    #[test]
    fn contracts() {
        let model = json!({"file":"endpoint/m","instance":{"id":"m-1"}});
        assert!(same_instance(Studio, &json!({"file":"endpoint/m","id":"m-1"}), &model));
        assert!(!same_instance(Studio, &json!({"file":"endpoint/m","id":"m-2"}), &model));
        assert_eq!(native("test.GGUF"), Llama);
        assert_eq!(native("test.basalt"), Basalt);
        assert_eq!(native("launch/a.json"), Strata);
        let mut s = json!({});
        status_fields(
            Strata,
            &mut s,
            &json!({"context":{"native":65536},"vision":{"enabled":false},"ling32":{"mtp":{"acceptance":0.6}}}),
        );
        assert_eq!(s["context"], 65536);
        assert_eq!(s["mtp"], 0.6);
        assert_eq!(s["caps"]["vision"], false);
        assert_eq!(s["missing"], json!([]));
        let reply = json!({"context":{"native":0},"machine":{"gpu":{"used_mib":10345.0,"total_mib":12282.0}}});
        status_fields(Basalt, &mut s, &reply);
        assert_eq!(s["missing"], json!(["context", "vision"]));
        assert_eq!(engine_memory(&reply), Some((10345, 12282)));
        for gpu in [json!(null), json!({"used_mib":null,"total_mib":12282.0}), json!({"used_mib":1,"total_mib":0})] {
            assert_eq!(engine_memory(&json!({"machine":{"gpu":gpu}})), None);
        }
        assert_eq!(
            Studio.lifecycle("m", true).unwrap().1["echo_load_config"],
            true
        );
        assert_eq!(
            Studio.catalog(&json!({"models":[{"key":"m"}]}))[0]["file"],
            "endpoint/m"
        );
        assert_eq!(
            Ollama.catalog(&json!({"models":[{"name":"m"}]}))[0]["name"],
            "m"
        );
        assert_eq!(Studio.lifecycle("x", false).unwrap().1["instance_id"], "x");
        assert_eq!(Ollama.lifecycle("x", false).unwrap().1["keep_alive"], 0);
        let mut b = json!({"session_id":"s","reasoning_effort":"none","top_k":20,"messages":[]});
        Basalt.prepare(&mut b);
        assert_eq!(b["session_id"], "s");
        Compatible.prepare(&mut b);
        assert_eq!(b, json!({"messages":[]}));
        assert!(validate("http://example.com").is_err());
        assert!(validate("https://secret@example.com").is_err());
        assert_eq!(
            validate("http://127.0.0.1:8080/v1/").unwrap(),
            "http://127.0.0.1:8080"
        );
    }
}
