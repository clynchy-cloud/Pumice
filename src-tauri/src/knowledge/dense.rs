use super::*;
use crate::{adapters, credentials, transport};
use base64::{engine::general_purpose::STANDARD, Engine};
use reqwest::{blocking::Client, header::HeaderMap};

const BATCH: usize = 16;
const MAX_DIM: usize = 8192;
const MAX_RESPONSE: u64 = 4 * 1024 * 1024;
static SETTINGS: Mutex<()> = Mutex::new(());

fn config(base: &Path) -> Value {
    read_json(&kb_root(base).join("embeddings.json")).unwrap_or_else(|| json!({
        "enabled":false,"url":"http://127.0.0.1:11434/v1","model":"nomic-embed-text","auth":false
    }))
}

fn validated(input: &Value, previous: &Value, key: &str, clear: bool) -> Result<Value, String> {
    let raw = input["url"].as_str().unwrap_or("").trim();
    adapters::validate(raw)?;
    let parsed = reqwest::Url::parse(raw).map_err(|_| "Invalid embedding URL")?;
    let mut url = parsed.as_str().trim_end_matches('/').to_string();
    if parsed.path() == "/" {
        url.push_str("/v1");
    }
    if url.ends_with("/embeddings") {
        return Err("Enter the base URL without /embeddings.".into());
    }
    let model = input["model"].as_str().unwrap_or("").trim();
    if model.is_empty() || model.len() > 256 || model.chars().any(char::is_control) {
        return Err("Enter an embedding model name.".into());
    }
    if clear && !key.is_empty() {
        return Err("Either enter a key or remove the saved key.".into());
    }
    let auth = !clear && (!key.is_empty() || (previous["url"] == url && previous["auth"] == true));
    Ok(json!({"enabled":input["enabled"]==true,"url":url,"model":model,"auth":auth}))
}

fn scope(cfg: &Value) -> String {
    format!("embeddings:{}", cfg["url"].as_str().unwrap_or(""))
}

#[tauri::command]
pub async fn kb_embedding_settings(
    settings: Option<Value>,
    secret: Option<String>,
    clear: Option<bool>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = SETTINGS
            .lock()
            .map_err(|_| "Embedding settings unavailable")?;
        let old = config(data());
        let Some(input) = settings else {
            return Ok(old);
        };
        let key = secret.as_deref().unwrap_or("").trim();
        let remove = clear.unwrap_or(false);
        let cfg = validated(&input, &old, key, remove)?;
        credentials::save(&scope(&cfg), key, remove)?;
        write_atomic(&kb_root(data()).join("embeddings.json"), &cfg)?;
        Ok(cfg)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn kb_embedding_test(
    settings: Value,
    secret: String,
    clear: bool,
) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let key = secret.trim();
        let cfg = validated(&settings, &config(data()), key, clear)?;
        let mut service = Service::new(cfg, key)?;
        Ok(service.request(&["Embedding endpoint test"])?[0].len())
    })
    .await
    .map_err(|e| e.to_string())?
}

pub(super) struct Service {
    cfg: Value,
    client: Client,
    headers: HeaderMap,
    pub(super) tag: Value,
}

impl Service {
    pub(super) fn active(base: &Path) -> Result<Option<Self>, String> {
        let cfg = config(base);
        if cfg["enabled"] != true {
            return Ok(None);
        }
        Self::new(validated(&cfg, &cfg, "", false)?, "").map(Some)
    }

    fn new(cfg: Value, key: &str) -> Result<Self, String> {
        let headers = if cfg["auth"] == true {
            credentials::bearer(&scope(&cfg), key)?
        } else {
            HeaderMap::new()
        };
        Ok(Self {
            cfg,
            client: transport::client(10)?,
            headers,
            tag: Value::Null,
        })
    }

    pub(super) fn request(&mut self, input: &[&str]) -> Result<Vec<Vec<f32>>, String> {
        let url = format!(
            "{}/embeddings",
            self.cfg["url"].as_str().ok_or("Missing embedding URL")?
        );
        let response = self
            .client
            .post(url)
            .headers(self.headers.clone())
            .json(&json!({"input":input,"model":self.cfg["model"],"encoding_format":"float"}))
            .send()
            .map_err(|e| {
                if e.is_timeout() {
                    "Embedding request timed out."
                } else {
                    "Embedding endpoint unavailable."
                }
            })?;
        if !response.status().is_success() {
            return Err(format!(
                "Embedding endpoint returned HTTP {}.",
                response.status().as_u16()
            ));
        }
        let mut raw = Vec::new();
        response
            .take(MAX_RESPONSE + 1)
            .read_to_end(&mut raw)
            .map_err(|_| "Incomplete embedding response.")?;
        if raw.len() as u64 > MAX_RESPONSE {
            return Err("Embedding response too large.".into());
        }
        let body: Value =
            serde_json::from_slice(&raw).map_err(|_| "Invalid embedding response.")?;
        let rows = body["data"].as_array().ok_or("Missing embedding data.")?;
        if rows.len() != input.len() {
            return Err("Incomplete embedding batch.".into());
        }
        let served = body["model"].as_str().unwrap_or("");
        if served.len() > 256 {
            return Err("Invalid embedding model identifier.".into());
        }
        let mut vectors = vec![Vec::new(); input.len()];
        for row in rows {
            let i = row["index"].as_u64().ok_or("Missing vector index.")? as usize;
            if i >= vectors.len() || !vectors[i].is_empty() {
                return Err("Invalid vector index.".into());
            }
            let values = row["embedding"]
                .as_array()
                .ok_or("Missing embedding vector.")?;
            if values.is_empty() || values.len() > MAX_DIM {
                return Err("Unsupported embedding dimension.".into());
            }
            let v = &mut vectors[i];
            for x in values {
                v.push(x.as_f64().ok_or("Invalid embedding value.")? as f32)
            }
            let norm = cosine(v, v).sqrt();
            if !norm.is_finite() || norm <= 0.0 {
                return Err("Invalid embedding norm.".into());
            }
            for x in v.iter_mut() {
                *x /= norm
            }
            let tag = json!({"url":self.cfg["url"],"model":self.cfg["model"],"served":served,"dim":v.len()});
            if !self.tag.is_null() && self.tag != tag {
                return Err("Embedding model or dimension changed during indexing.".into());
            }
            self.tag = tag;
        }
        Ok(vectors)
    }

    fn embed(&mut self, base: &Path, rows: &mut [Value]) -> Result<(), String> {
        for batch in rows.chunks_mut(BATCH) {
            let current = config(base);
            if validated(&current, &current, "", false)? != self.cfg {
                return Err("Embedding settings changed. Indexing stopped.".into());
            }
            let input = batch
                .iter()
                .map(|r| r["text"].as_str().ok_or("Missing chunk text."))
                .collect::<Result<Vec<_>, _>>()?;
            let vectors = self.request(&input)?;
            for (row, v) in batch.iter_mut().zip(vectors) {
                // Store normalized little-endian floats without a JSON number object per coordinate.
                let bytes: Vec<u8> = v.iter().flat_map(|x| x.to_le_bytes()).collect();
                row["dense"] = json!({"tag":self.tag,"data":STANDARD.encode(bytes)});
            }
        }
        Ok(())
    }
}

pub(super) fn similarity(row: &Value, tag: &Value, q: &[f32]) -> Option<f32> {
    if row["dense"]["tag"] != *tag {
        return None;
    }
    let bytes = STANDARD.decode(row["dense"]["data"].as_str()?).ok()?;
    if bytes.len() != q.len() * 4 {
        return None;
    }
    let dot: f32 = bytes
        .chunks_exact(4)
        .zip(q)
        .map(|(b, x)| f32::from_le_bytes(b.try_into().unwrap()) * x)
        .sum();
    dot.is_finite().then(|| dot.clamp(-1.0, 1.0))
}

pub(super) fn ingest(base: &Path, rows: &mut [Value]) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    let result = Service::active(base).and_then(|s| match s {
        Some(mut service) => service.embed(base, rows),
        None => Ok(()),
    });
    if let Err(e) = result {
        for row in rows {
            if let Some(r) = row.as_object_mut() {
                r.remove("dense");
            }
        }
        return Some(format!(
            "{e} Indexed with CPU hashing. Re-index when available."
        ));
    }
    None
}

#[tauri::command]
pub async fn kb_reindex(kb_id: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _guard = KB_LOCK.lock().map_err(|_| "Knowledge index unavailable")?;
        reindex(data(), &kb_id)
    })
    .await
    .map_err(|e| e.to_string())?
}

fn reindex(base: &Path, id: &str) -> Result<Value, String> {
    if !valid_id(id) {
        return Err("Invalid project id.".into());
    }
    let mut projects = kb_list_in(base);
    let project = projects
        .iter_mut()
        .find(|p| p["id"] == id)
        .ok_or("Project not found.")?;
    let mut service = Service::active(base)?.ok_or("Enable embeddings and save settings first.")?;
    let path = index_path(base, id);
    let tmp = path.with_extension("reindex.tmp");
    let result = (|| {
        let file = fs::File::open(&path).map_err(|_| "No index to rebuild.")?;
        let mut writer = BufWriter::new(fs::File::create(&tmp).map_err(|e| e.to_string())?);
        let mut rows = BufReader::new(file).lines();
        let mut count = 0;
        loop {
            let mut batch = rows
                .by_ref()
                .take(BATCH)
                .map(|line| {
                    serde_json::from_str::<Value>(&line.map_err(|e| e.to_string())?)
                        .map_err(|_| "Invalid chunk in index.".to_string())
                })
                .collect::<Result<Vec<_>, String>>()?;
            if batch.is_empty() {
                break;
            }
            service.embed(base, &mut batch)?;
            for row in batch {
                serde_json::to_writer(&mut writer, &row).map_err(|e| e.to_string())?;
                writer.write_all(b"\n").map_err(|e| e.to_string())?;
                count += 1;
            }
        }
        if count == 0 {
            return Err("Nothing to re-index.".to_string());
        }
        let file = writer.into_inner().map_err(|e| e.to_string())?;
        file.sync_all().map_err(|e| e.to_string())?;
        let size = file.metadata().map_err(|e| e.to_string())?.len();
        drop(file);
        drop(rows);
        fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
        project["dense"] = service.tag;
        project["indexBytes"] = json!(size);
        project["totalChunks"] = json!(count);
        Ok(project.clone())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    let updated = result?;
    save_projects(base, &projects)?;
    Ok(updated)
}

type Ranked = Vec<(f32, usize, Value)>;

pub(super) fn rank(list: &mut Ranked, score: f32, index: usize, chunk: &Value) {
    // Bound both retrieval windows independently of the number of indexed documents.
    let pos = list.partition_point(|a| a.0 >= score);
    if pos >= 60 {
        return;
    }
    let hit = json!({"id":chunk["id"],"docName":chunk["docName"],"source":chunk["source"],
        "location":chunk["location"],"snippet":chunk["text"],"score":(score*100.).round()/100.});
    list.insert(pos, (score, index, hit));
    list.truncate(60);
}

pub(super) fn fuse(cpu: Ranked, dense: Ranked) -> Ranked {
    if dense.is_empty() {
        return cpu;
    }
    let mut combined = HashMap::new();
    for list in [cpu, dense] {
        for (i, (_, id, hit)) in list.into_iter().enumerate() {
            let entry = combined.entry(id).or_insert((0.0_f32, id, hit.clone()));
            entry.0 += 1.0 / (61 + i) as f32;
            // Keep a similarity score for the citation UI. RRF is only an ordering score.
            if hit["score"].as_f64() > entry.2["score"].as_f64() {
                entry.2 = hit
            }
        }
    }
    let mut ranked: Ranked = combined.into_values().collect();
    ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    ranked
}

#[cfg(test)]
mod tests;
