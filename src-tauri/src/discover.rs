use crate::{boundary, connection, tools};
use reqwest::{header, redirect::Policy, Client, Response, Url};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, Write},
    net::IpAddr,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};
use tauri::ipc::Channel;
use tokio::sync::oneshot;

type Result<T> = std::result::Result<T, String>;
const HUB: &str = "https://huggingface.co";
const LIMIT: usize = 4 * 1024 * 1024;
pub(crate) const CANCELLED: &str = "Cancelled. Partial downloads can be resumed.";

// Lookups can run beside a download. Dropping a future closes its HTTP body.
struct Activity {
    current: Vec<(String, oneshot::Sender<()>)>,
    early_cancel: Vec<String>,
}
static ACTIVE: Mutex<Activity> = Mutex::new(Activity {
    current: Vec::new(),
    early_cancel: Vec::new(),
});
static LISTING: Mutex<Vec<Variant>> = Mutex::new(Vec::new());

pub(crate) async fn run<T>(id: String, task: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    let (tx, rx) = oneshot::channel();
    {
        let mut slot = ACTIVE.lock().unwrap();
        // A close command can arrive before the async command gets its first poll.
        if let Some(i) = slot.early_cancel.iter().position(|key| *key == id) {
            slot.early_cancel.remove(i);
            return Err(CANCELLED.into());
        }
        slot.current.push((id.clone(), tx));
    }
    let result = tokio::select! {biased; _=rx=>Err(CANCELLED.into()), r=task=>r};
    ACTIVE.lock().unwrap().current.retain(|(key, _)| *key != id);
    result
}
#[tauri::command]
pub fn discover_cancel(id: String) {
    let mut slot = ACTIVE.lock().unwrap();
    if let Some(i) = slot.current.iter().position(|(key, _)| *key == id) {
        let _ = slot.current.remove(i).1.send(());
    } else {
        // Most of these belong to requests that already finished. Keep only the latest few.
        if slot.early_cancel.len() >= 16 {
            slot.early_cancel.remove(0);
        }
        slot.early_cancel.push(id);
    }
}

fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            !v.is_private()
                && !v.is_loopback()
                && !v.is_link_local()
                && !v.is_documentation()
                && !matches!(
                    v.octets(),
                    [0, ..]
                        | [100, 64..=127, ..]
                        | [192, 0, 0, _]
                        | [198, 18..=19, ..]
                        | [224..=255, ..]
                )
        }
        IpAddr::V6(v) => {
            v.segments()[0] & 0xe000 == 0x2000
                && !matches!(
                    v.segments(),
                    [0x2001, 0xdb8, ..] | [0x2002, ..] | [0x2001, 0, ..]
                )
        }
    }
}
// Requests and redirects stay on the hosts of the site they started from.
pub(crate) struct Site {
    name: &'static str,
    hosts: &'static [&'static str],
}
pub(crate) const HUGGING_FACE: Site = Site { name: "Hugging Face", hosts: &["huggingface.co", "hf.co"] };
pub(crate) const GITHUB: Site = Site { name: "GitHub", hosts: &["github.com", "githubusercontent.com"] };
fn check_url(site: &Site, url: &Url) -> Result<()> {
    tools::validate_public_url(url.as_str())?;
    let host = url.host_str().unwrap_or_default();
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !site.hosts.iter().any(|h| host.strip_suffix(h).is_some_and(|rest| rest.is_empty() || rest.ends_with('.')))
    {
        return Err(format!("Blocked unexpected {} destination.", site.name));
    }
    Ok(())
}
async fn client(site: &Site, url: &Url) -> Result<Client> {
    let builder = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(35))
        .user_agent("Pumice");
    #[cfg(test)]
    if url.scheme() == "http" && url.host_str() == Some("127.0.0.1") {
        return builder.build().map_err(err);
    }
    check_url(site, url)?;
    let host = url.host_str().unwrap();
    let addresses: Vec<_> = tokio::net::lookup_host((host, 443))
        .await
        .map_err(err)?
        .filter(|a| public(a.ip()))
        .collect();
    if addresses.is_empty() {
        return Err("No public address found.".into());
    }
    builder
        .resolve_to_addrs(host, &addresses)
        .build()
        .map_err(err)
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
pub(crate) async fn request(site: &Site, mut url: Url, start: u64) -> Result<Response> {
    for _ in 0..6 {
        let mut req = client(site, &url)
            .await?
            .get(url.clone())
            .header(header::ACCEPT_ENCODING, "identity");
        if start > 0 {
            req = req.header(header::RANGE, format!("bytes={start}-"))
        }
        let response = req.send().await.map_err(|e| err(e.without_url()))?;
        if response.status().is_redirection() {
            let next = response
                .headers()
                .get(header::LOCATION)
                .and_then(|s| s.to_str().ok())
                .ok_or("Missing redirect URL")?;
            url = url.join(next).map_err(err)?;
            continue;
        }
        if !response.status().is_success() {
            return Err(format!("{} returned HTTP {}.", site.name, response.status()));
        }
        return Ok(response);
    }
    Err("Too many redirects.".into())
}
async fn metadata(url: Url) -> Result<Value> {
    serde_json::from_slice(&fetch(&HUGGING_FACE, url).await?).map_err(err)
}
pub(crate) async fn fetch(site: &Site, url: Url) -> Result<Vec<u8>> {
    tokio::time::timeout(Duration::from_secs(15), async {
        let mut response = request(site, url, 0).await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| err(e.without_url()))? {
            if bytes.len() + chunk.len() > LIMIT {
                return Err("Metadata exceeds 4 MiB.".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        Ok(bytes)
    })
    .await
    .map_err(|_| format!("{} lookup timed out.", site.name))?
}
fn repo_ok(id: &str) -> bool {
    let mut parts = id.split('/');
    id.len() <= 192
        && parts.clone().count() <= 2
        && parts.all(|p| {
            !p.is_empty()
                && !p.starts_with('.')
                && !p.contains("..")
                && p.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
        })
}
// The first "7B"-style size in a repository name. "8x7B" counts as 56.
fn billions(id: &str) -> Option<f64> {
    id.split('/').next_back()?.split(['-', '_', ' ']).find_map(|part| {
        let part = part.strip_suffix(['B', 'b'])?;
        let (count, size) = part.split_once(['x', 'X']).unwrap_or(("1", part));
        Some(count.parse::<f64>().ok()? * size.parse::<f64>().ok()?)
    })
}
// Mixture-of-experts models read a few experts per word, so they stay usable when some sit in RAM.
fn experts(id: &str, architecture: &str, tags: &[&str]) -> bool {
    let number = |s: &str| s.parse::<f64>().is_ok();
    // "35B-A3B" and "8x7B"
    let named = id.split(['/', '-', '_']).any(|part| {
        part.strip_suffix(['B', 'b']).is_some_and(|p| {
            p.strip_prefix(['A', 'a']).is_some_and(number)
                || p.split_once(['x', 'X']).is_some_and(|(n, size)| number(n) && number(size))
        })
    });
    named
        || architecture.contains("moe")
        || ["deepseek", "glm-dsa", "glm5-next", "gpt-oss", "qwen3next", "qwen4exp", "strata-ple"]
            .iter()
            .any(|a| architecture.starts_with(a))
        || tags.iter().any(|t| matches!(*t, "moe" | "mixture-of-experts"))
}
// Models with a large lookup table of word sequences, which engines can keep outside VRAM.
fn ngram_memory(architecture: &str, tags: &[&str]) -> bool {
    ["qwen4exp", "deepseek41", "strata-ple"].iter().any(|a| architecture.starts_with(a))
        || tags
            .iter()
            .any(|t| matches!(*t, "engram" | "ngram" | "n-gram" | "n-gram-memory" | "conditional-memory"))
}
// Sized at 4 bits per weight. Sharing RAM is fine for experts and small models, but slow for large dense ones.
fn speed(weights: u64, experts: bool, (gpu, ram): (u64, u64)) -> &'static str {
    let size = weights / 2;
    let need = size.saturating_add(overhead(size));
    if weights == 0 {
        "unknown"
    } else if need <= gpu {
        "fast"
    } else if need <= gpu.saturating_add(usable(ram)) && (experts || need <= 6 * GIB) {
        "good"
    } else if gpu == 0 {
        // The card may have memory that Pumice cannot read.
        "unknown"
    } else if need <= gpu.saturating_add(usable(ram)) {
        "slow"
    } else {
        "large"
    }
}
fn capacity() -> (u64, u64) {
    #[cfg(windows)]
    return crate::engine::capacity();
    #[cfg(not(windows))]
    (0, 0)
}
async fn search(hub: &str, query: &str, sort: &str, category: &str, pc: (u64, u64)) -> Result<Value> {
    if query.len() > 200 {
        return Err("Enter a shorter model name (up to 200 bytes).".into());
    }
    if !matches!(sort, "downloads" | "lastModified" | "likes") {
        return Err("Unknown sort.".into());
    }
    let mut words = query.trim().to_owned();
    // The Hub has no filter for these, so ask for more rows and keep the ones that match.
    let checked = matches!(category, "suggested" | "moe" | "memory");
    let mut url = Url::parse(&format!("{hub}/api/models")).map_err(err)?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("filter", "gguf");
        match category {
            "all" | "moe" | "memory" => (),
            // One publisher, so each model appears once. It covers the common model families.
            "suggested" => {
                pairs.append_pair("author", "unsloth");
            }
            "small" => {
                pairs.append_pair("num_parameters", "max:8B");
            }
            "coding" if words.to_ascii_lowercase().contains("code") => (),
            "coding" => words = format!("{words} coder").trim().to_owned(),
            "reasoning" => {
                pairs.append_pair("filter", "reasoning");
            }
            "vision" => {
                pairs.append_pair("pipeline_tag", "image-text-to-text");
            }
            _ => return Err("Unknown category.".into()),
        }
        if !words.is_empty() {
            pairs.append_pair("search", &words);
        }
        pairs.append_pair("sort", sort).append_pair("limit", if checked { "100" } else { "40" });
        // Without these, the Hub reports the update date only when sorting by it.
        for field in ["author", "downloads", "likes", "lastModified", "private", "gguf", "tags", "pipeline_tag"] {
            pairs.append_pair("expand[]", field);
        }
    }
    // Many models lack the tag, and a page of new uploads can hold few matches. Ask both ways.
    let tag = match category {
        "moe" => Some("moe"),
        "memory" => Some("engram"),
        _ => None,
    };
    let data = if let Some(tag) = tag {
        let mut tagged = url.clone();
        tagged.query_pairs_mut().append_pair("filter", tag);
        let (data, more) = tokio::try_join!(metadata(url), metadata(tagged))?;
        merge(data, more, sort)?
    } else {
        metadata(url).await?
    };
    let rows = data.as_array().ok_or("Unexpected Hub search response.")?;
    let results = rows
        .iter()
        .filter_map(|r| {
            let id = r["id"].as_str().or(r["modelId"].as_str())?;
            if !repo_ok(id) || r["private"] == true {
                return None;
            }
            // The Hub can size a repository by a small helper file, so check the name too.
            if category == "small" && billions(id).is_some_and(|n| n > 8.0) {
                return None;
            }
            let architecture = r["gguf"]["architecture"].as_str().unwrap_or_default();
            let tags: Vec<_> = r["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let moe = experts(id, architecture, &tags);
            let memory = ngram_memory(architecture, &tags);
            // Image, video and speech models run in other apps. Some chat models state no task.
            let chat = matches!(
                r["pipeline_tag"].as_str(),
                None | Some("text-generation" | "image-text-to-text" | "any-to-any")
            ) && !tags.contains(&"text-to-image");
            // The Hub can count a small helper file instead, so the name sets a minimum.
            let named = billions(id).map_or(0, |n| (n * 1e9) as u64);
            let counted = r["gguf"]["total"].as_u64().unwrap_or(0);
            let weights = counted.max(named);
            let run = speed(weights, moe, pc);
            let keep = match category {
                "moe" => moe,
                "memory" => memory,
                "suggested" => chat && matches!(run, "fast" | "good"),
                _ => true,
            };
            if !keep {
                return None;
            }
            Some(json!({
                "id":id,
                "downloads":r["downloads"].as_u64().unwrap_or(0),
                "likes":r["likes"].as_u64().unwrap_or(0),
                "updated":r["lastModified"].as_str(),
                "moe":moe,"memory":memory,
                "run":(chat && weights > 0).then_some(run),"weights":(weights > 0).then_some(weights),"size":(counted > named / 2).then_some(counted / 2),
                "author":r["author"].as_str().unwrap_or_else(||id.split('/').next().unwrap())
            }))
        })
        .take(40)
        .collect();
    Ok(Value::Array(results))
}
// Two result pages as one, without repeats, in the order the Hub would use.
fn merge(a: Value, b: Value, sort: &str) -> Result<Value> {
    let (Value::Array(mut rows), Value::Array(more)) = (a, b) else {
        return Err("Unexpected Hub search response.".into());
    };
    rows.extend(more);
    let mut seen = std::collections::HashSet::new();
    rows.retain(|r| seen.insert(r["id"].as_str().unwrap_or_default().to_owned()));
    // Dates are ISO 8601 in UTC, so they sort as text.
    rows.sort_by_cached_key(|r| {
        std::cmp::Reverse((r[sort].as_u64(), r[sort].as_str().map(str::to_owned)))
    });
    Ok(Value::Array(rows))
}
#[tauri::command]
pub async fn discover_search(id: String, query: String, sort: String, category: String) -> Result<Value> {
    run(id, search(HUB, &query, &sort, &category, capacity())).await
}
// Everything the model lists need to estimate speed. The bandwidth is read once and cached.
#[tauri::command]
pub fn speed_inputs() -> Value {
    let (gpu, ram) = capacity();
    #[cfg(windows)]
    let (bandwidth, ram_bandwidth) = (crate::engine::bandwidth(), crate::engine::ram_bandwidth());
    #[cfg(not(windows))]
    let (bandwidth, ram_bandwidth): (Option<f64>, Option<f64>) = (None, None);
    json!({"gpu":gpu,"ram":ram,"bandwidth":bandwidth,"ramBandwidth":ram_bandwidth})
}

#[tauri::command]
pub fn open_repo(repo: String) -> Result<()> {
    if !repo_ok(&repo) {
        return Err("Invalid repository.".into());
    }
    open_url(&format!("{HUB}/{repo}"))
}
// A link in a reply opens in the browser, never inside Pumice.
#[tauri::command]
pub fn open_link(url: String) -> Result<()> {
    open_url(web_address(&url)?.as_str())
}
fn web_address(url: &str) -> Result<Url> {
    match Url::parse(url) {
        Ok(url) if matches!(url.scheme(), "http" | "https") => Ok(url),
        _ => Err("Only web links can be opened.".into()),
    }
}
// Callers pass only web addresses that are checked or built from constants.
pub(crate) fn open_url(url: &str) -> Result<()> {
    #[cfg(windows)]
    let mut command = {
        let mut c = std::process::Command::new(connection::windows_tool("rundll32.exe"));
        c.arg("url.dll,FileProtocolHandler");
        c
    };
    #[cfg(not(windows))]
    let mut command = std::process::Command::new("xdg-open");
    command.arg(url).spawn().map(|_| ()).map_err(err)
}

// "model-00002-of-00008.gguf" is ("model", 2, 8).
pub(crate) fn shard(path: &str) -> Option<(&str, usize, usize)> {
    let end = path.len().checked_sub(5)?;
    if !path.get(end..)?.eq_ignore_ascii_case(".gguf") {
        return None;
    }
    let (rest, of) = path[..end].rsplit_once("-of-")?;
    let (stem, index) = rest.rsplit_once('-')?;
    let number = |s: &str| -> Option<usize> {
        if s.len() != 5 || !s.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        s.parse().ok()
    };
    Some((stem, number(index)?, number(of)?))
}
pub(crate) fn same_model(a: &str, b: &str) -> bool {
    match (shard(a), shard(b)) {
        (Some((a, _, m)), Some((b, _, n))) => m == n && a.eq_ignore_ascii_case(b),
        _ => a.eq_ignore_ascii_case(b),
    }
}
// Vision projectors, draft models and calibration data. None of them can run alone.
pub(crate) fn auxiliary(path: &str) -> bool {
    fn helper(word: &str) -> bool {
        matches!(word, "projector" | "draft" | "drafter" | "dflash" | "adapter" | "adapters")
    }
    let path = path.to_ascii_lowercase();
    let name = path.rsplit('/').next().unwrap_or_default();
    path.contains("mmproj")
        || path.contains("imatrix")
        || name.starts_with("mtp-")
        || name.starts_with("lora-")
        || path.split('/').rev().skip(1).any(|dir| dir == "mtp" || helper(dir))
        || name.split(|c: char| !c.is_ascii_alphanumeric()).any(helper)
}
pub(crate) fn quant(path: &str) -> String {
    let path = shard(path).map_or(path, |(stem, ..)| stem).to_ascii_uppercase();
    // The filename is more specific than its folder.
    path.rsplit('/').find_map(label).unwrap_or_else(|| "Other".into())
}
fn label(text: &str) -> Option<String> {
    let mut dynamic = "";
    for part in text.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        let fields: Vec<_> = part.split('_').collect();
        for (i, s) in fields.iter().enumerate() {
            if matches!(*s, "BF16" | "F16" | "FP16" | "F32" | "FP32" | "MXFP4" | "NVFP4") {
                return Some(s.to_string());
            }
            if s.strip_prefix("IQ")
                .or_else(|| s.strip_prefix("TQ"))
                .or_else(|| s.strip_prefix('Q'))
                .is_some_and(|v| matches!(v, "1" | "2" | "3" | "4" | "5" | "6" | "8"))
            {
                let tail = fields[i + 1..].iter().take_while(|p| {
                    matches!(**p, "K" | "S" | "M" | "L" | "XS" | "XXS" | "XL" | "NL" | "0" | "1")
                });
                let name: Vec<_> = std::iter::once(s).chain(tail).copied().collect();
                return Some(format!("{dynamic}{}", name.join("_")));
            }
        }
        dynamic = if part == "UD" { "UD-" } else { "" };
    }
    None
}
// Bits per weight times ten, plus the size suffix. Higher keeps more of the original quality.
fn quality(label: &str) -> u32 {
    let label = label.trim_start_matches("UD-");
    match label {
        "F32" | "FP32" => return 320,
        "BF16" | "F16" | "FP16" => return 160,
        "MXFP4" | "NVFP4" => return 44,
        _ => (),
    }
    let Some(bits) = label.chars().find_map(|c| c.to_digit(10)) else {
        return 0;
    };
    let size = match label.rsplit('_').next().unwrap_or_default() {
        "XXS" => 1,
        "XS" => 2,
        "S" => 3,
        "M" => 5,
        "L" => 6,
        "XL" => 7,
        _ => 4,
    };
    bits * 10 + size
}
const GIB: u64 = 1024 * 1024 * 1024;
// Room for the runtime and the KV cache, which holds the conversation.
fn overhead(size: u64) -> u64 {
    (GIB * 3 / 2).max(size / 100 * 15)
}
// Leave a quarter of the RAM for Windows and other apps.
fn usable(ram: u64) -> u64 {
    ram / 4 * 3
}
fn fit(size: u64, (gpu, ram): (u64, u64)) -> &'static str {
    let need = size.saturating_add(overhead(size));
    if gpu == 0 {
        "unknown"
    } else if need <= gpu {
        "gpu"
    } else if need <= gpu.saturating_add(usable(ram)) {
        "hybrid"
    } else {
        "large"
    }
}
// The index of the best balance of quality and speed, or nothing when no file fits.
fn recommend(list: &[Variant], capacity: (u64, u64)) -> Option<usize> {
    let rank = |label: &str| {
        let score = quality(label);
        let first = ["Q4_K_M", "Q4_K_XL", "IQ4_XS"]
            .iter()
            .position(|q| *q == label.trim_start_matches("UD-"))
            .unwrap_or(3);
        (first, score.abs_diff(45), std::cmp::Reverse(score))
    };
    // Below 3 bits, answers get noticeably worse, so prefer a better file that shares RAM.
    [("gpu", true), ("hybrid", true), ("gpu", false), ("hybrid", false)]
        .into_iter()
        .find_map(|(tier, good)| {
            (0..list.len())
                .filter(|&i| {
                    let v = &list[i];
                    v.complete()
                        && !v.auxiliary()
                        && fit(v.size(), capacity) == tier
                        && (quality(&v.quant()) >= 30) == good
                })
                .min_by_key(|&i| rank(&list[i].quant()))
        })
}
fn hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}
// One path component that Windows stores under exactly this name. ".." ends with a dot.
pub(crate) fn windows_safe(p: &str) -> bool {
    let stem = p.split('.').next().unwrap().trim().to_ascii_uppercase();
    !(p.is_empty()
        || p.ends_with([' ', '.'])
        || p.len() > 240
        || p.contains(['\\', ':', '*', '?', '<', '>', '"', '|'])
        || p.chars().any(char::is_control)
        || matches!(stem.as_str(), "NUL" | "CON" | "PRN" | "AUX" | "CONIN$" | "CONOUT$")
        || ["COM", "LPT"].iter().any(|s| {
            stem.strip_prefix(s).is_some_and(|n| {
                n.len() == 1 && n.as_bytes()[0].is_ascii_digit() || matches!(n, "¹" | "²" | "³")
            })
        }))
}
pub(crate) fn safe_name(path: &str) -> Result<&str> {
    if path.split('/').any(|p| p.starts_with('.') || !windows_safe(p)) {
        return Err("Unsafe model filename.".into());
    }
    let name = path.rsplit('/').next().unwrap();
    if !name.to_ascii_lowercase().ends_with(".gguf")
        && !name.to_ascii_lowercase().ends_with(".basalt")
    {
        return Err("Unsupported model type.".into());
    }
    Ok(name)
}
pub(crate) fn model_folder(name: &str) -> Option<PathBuf> {
    connection::path(if name.to_ascii_lowercase().ends_with(".gguf") { "gguf" } else { "models" })
}
// Pumice creates its own default folder. A missing custom folder stays an error.
fn download_folder(name: &str) -> Result<PathBuf> {
    let root = model_folder(name).ok_or("Choose a models folder first.")?;
    if root == connection::default_gguf() {
        fs::create_dir_all(&root).map_err(err)?;
    }
    Ok(root)
}

// Only a known Hub URL can identify a hashed partial. Never glob the models folder.
pub(crate) fn known_parts(name: &str, size: u64) -> Vec<String> {
    LISTING
        .lock()
        .unwrap()
        .iter()
        .filter(|v| v.files.iter().any(|f| f.size == size && safe_name(&f.path) == Ok(name)))
        .flat_map(|v| v.files.iter().map(ModelFile::part))
        .collect()
}

#[derive(Clone)]
struct ModelFile {
    path: String,
    size: u64,
    url: Url,
    sha: Option<String>,
}
impl ModelFile {
    fn folder(&self) -> Option<PathBuf> {
        model_folder(&self.path)
    }
    fn key(&self) -> String {
        format!("{:x}", Sha256::digest(self.url.as_str().as_bytes()))
    }
    fn part(&self) -> String {
        format!(".pumice-{}.part", self.key())
    }
    fn local(&self, root: &Path) -> Option<PathBuf> {
        destination(root, safe_name(&self.path).ok()?).ok()
    }
}
// One selectable model: a single file, or every shard of a split one in order.
#[derive(Clone)]
struct Variant {
    files: Vec<ModelFile>,
    expected: usize,
}
impl Variant {
    fn path(&self) -> &str {
        &self.files[0].path
    }
    fn size(&self) -> u64 {
        self.files.iter().map(|f| f.size).sum()
    }
    fn quant(&self) -> String {
        quant(self.path())
    }
    fn auxiliary(&self) -> bool {
        auxiliary(self.path())
    }
    fn complete(&self) -> bool {
        self.files.len() == self.expected
            && self.files.iter().enumerate().all(|(i, f)| shard(&f.path).is_none_or(|(_, n, _)| n == i + 1))
    }
    // Bytes already on disk, and whether every file is finished.
    fn progress(&self, root: &Path) -> (u64, bool) {
        let length = |path: Option<PathBuf>| {
            path.and_then(|p| fs::metadata(p).ok()).filter(|m| m.is_file()).map(|m| m.len())
        };
        let mut done = 0;
        let mut finished = 0;
        for f in &self.files {
            if length(f.local(root)) == Some(f.size) {
                done += f.size;
                finished += 1;
            } else {
                done += length(destination(root, &f.part()).ok()).unwrap_or(0).min(f.size);
            }
        }
        (done, finished == self.expected)
    }
}
fn group(files: Vec<ModelFile>) -> Vec<Variant> {
    let mut sets: std::collections::BTreeMap<(String, usize), Vec<ModelFile>> = Default::default();
    for file in files {
        let key = shard(&file.path)
            .map_or((file.path.clone(), 1), |(stem, _, of)| (format!("{stem}-"), of));
        sets.entry(key).or_default().push(file);
    }
    sets.into_iter()
        .map(|((_, expected), mut files)| {
            files.sort_by_key(|f| shard(&f.path).map(|(_, n, _)| n));
            Variant { files, expected }
        })
        .collect()
}
async fn files(hub: &str, repo: &str) -> Result<Vec<ModelFile>> {
    if !repo_ok(repo) {
        return Err("Invalid repository.".into());
    }
    let data =
        metadata(Url::parse(&format!("{hub}/api/models/{repo}?blobs=true")).map_err(err)?).await?;
    let rev = data["sha"]
        .as_str()
        .filter(|s| hex(s, 40))
        .ok_or("Missing Hub revision.")?;
    let mut out = Vec::new();
    for f in data["siblings"].as_array().ok_or("Missing file list.")? {
        let Some(path) = f["rfilename"].as_str().filter(|p| safe_name(p).is_ok()) else {
            continue;
        };
        let Some(size) = f["size"]
            .as_u64()
            .or(f["lfs"]["size"].as_u64())
            .filter(|n| *n > 0)
        else {
            continue;
        };
        let sha = f["lfs"]["sha256"]
            .as_str()
            .or(f["lfs"]["oid"].as_str())
            .or(f["sha256"].as_str())
            .map(|s| s.trim_start_matches("sha256:").to_ascii_lowercase());
        if sha.as_deref().is_some_and(|s| !hex(s, 64)) {
            continue;
        }
        let mut url = Url::parse(&format!("{hub}/{repo}/resolve/{rev}")).map_err(err)?;
        url.path_segments_mut().unwrap().extend(path.split('/'));
        out.push(ModelFile {
            path: path.to_owned(),
            size,
            url,
            sha,
        });
    }
    Ok(out)
}
fn describe(list: &[Variant], capacity: (u64, u64)) -> Vec<Value> {
    let best = recommend(list, capacity);
    let mut order: Vec<_> = (0..list.len()).collect();
    order.sort_by_key(|&i| {
        let v = &list[i];
        let tier = ["gpu", "hybrid", "unknown", "large"]
            .iter()
            .position(|t| *t == fit(v.size(), capacity));
        (Some(i) != best, !v.complete(), tier, std::cmp::Reverse((quality(&v.quant()), v.size())))
    });
    order
        .into_iter()
        .map(|i| {
            let v = &list[i];
            let folder = v.files[0].folder();
            let (done, installed) = folder.as_deref().map_or((0, false), |root| v.progress(root));
            json!({
                "key":v.files[0].key(),"path":v.path(),"quant":v.quant(),"size":v.size(),
                "shards":v.files.iter().map(|f|safe_name(&f.path).unwrap_or_default()).collect::<Vec<_>>(),
                "urls":v.files.iter().map(|f|f.url.as_str()).collect::<Vec<_>>(),
                "expected":v.expected,"complete":v.complete(),"auxiliary":v.auxiliary(),
                "fit":fit(v.size(),capacity),"recommended":Some(i)==best,
                "done":done,"installed":cfg!(windows)&&installed,"folder":folder
            })
        })
        .collect()
}
#[tauri::command]
pub async fn discover_files(id: String, repo: String) -> Result<Value> {
    run(id, async {
        let available = group(files(HUB, &repo).await?);
        let capacity = capacity();
        let rows = describe(&available, capacity);
        *LISTING.lock().unwrap() = available;
        Ok(json!({"files":rows,"gpu":capacity.0,"ram":capacity.1}))
    })
    .await
}

pub(crate) fn destination(root: &Path, name: &str) -> Result<PathBuf> {
    if !root.is_absolute() || !root.is_dir() || boundary::skip(root) {
        return Err("Choose an existing, non-linked models folder in Settings.".into());
    }
    let root = fs::canonicalize(root).map_err(err)?;
    if name.contains(['/', '\\']) {
        return Err("Expected a single filename.".into());
    }
    boundary::inside(&root, Path::new(name))
}
fn open_part(path: &Path) -> Result<File> {
    let mut options = OpenOptions::new();
    options.create(true).read(true).write(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
        options
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let file = options.open(path).map_err(err)?;
    if !file.metadata().map_err(err)?.is_file() {
        return Err("Invalid partial file.".into());
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT,
        };
        // The handle stays exclusively open through verification and sync.
        let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
            || info.nNumberOfLinks != 1
            || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return Err("Linked partial files are blocked.".into());
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if file.metadata().map_err(err)?.nlink() != 1 {
            return Err("Linked partial files are blocked.".into());
        }
    }
    Ok(file)
}
fn publish(part: &Path, to: &Path) -> Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        // Same-directory atomic move. MoveFileW never replaces an existing destination.
        if unsafe {
            windows_sys::Win32::Storage::FileSystem::MoveFileW(
                wide(part).as_ptr(),
                wide(to).as_ptr(),
            )
        } == 0
        {
            return Err(err(std::io::Error::last_os_error()));
        }
    }
    #[cfg(not(windows))]
    {
        fs::hard_link(part, to).map_err(err)?;
        fs::remove_file(part).map_err(err)?;
    }
    Ok(())
}
async fn download(
    file: &ModelFile,
    root: &Path,
    mut progress: impl FnMut(Value) -> Result<()>,
) -> Result<Value> {
    let name = safe_name(&file.path)?;
    let target = destination(root, name)?;
    if target.try_exists().map_err(err)? {
        return Err("File already exists. No changes made.".into());
    }
    let temp = file.part();
    let part = destination(root, &temp)?;
    let mut output = open_part(&part)?;
    let mut start = output.metadata().map_err(err)?.len();
    if start > file.size {
        return Err("Partial file exceeds expected size.".into());
    }
    let mut hash = Sha256::new();
    if start > 0 && file.sha.is_some() {
        let mut buf = vec![0; 1024 * 1024];
        let mut checked = 0;
        let mut last = Instant::now();
        progress(json!({"done":0,"checking":true}))?;
        while checked < start {
            let n = output.read(&mut buf).map_err(err)?;
            if n == 0 {
                return Err("Partial file changed.".into());
            }
            hash.update(&buf[..n]);
            checked += n as u64;
            if last.elapsed().as_millis() >= 200 {
                progress(json!({"done":checked,"checking":true}))?;
                last = Instant::now();
            }
            tokio::task::yield_now().await;
        }
    }
    if start < file.size {
        progress(json!({"done":start,"speed":0}))?;
        let mut response =
            tokio::time::timeout(Duration::from_secs(45), request(&HUGGING_FACE, file.url.clone(), start))
                .await
                .map_err(|_| "Download connection timed out.")??;
        match response.status().as_u16() {
            206 => {
                let range = format!("bytes {start}-{}/{}", file.size - 1, file.size);
                if response
                    .headers()
                    .get(header::CONTENT_RANGE)
                    .and_then(|s| s.to_str().ok())
                    != Some(range.as_str())
                {
                    return Err("Invalid resume range. Partial file preserved.".into());
                }
            }
            200 => {
                start = 0;
                hash = Sha256::new();
            }
            _ => return Err("Unexpected download response.".into()),
        }
        if response
            .content_length()
            .is_some_and(|n| n != file.size - start)
        {
            return Err("Unexpected download length.".into());
        }
        if response
            .headers()
            .get(header::CONTENT_TYPE)
            .is_some_and(|v| v.as_bytes().starts_with(b"text/"))
        {
            return Err("Expected model data, received text.".into());
        }
        output.set_len(start).map_err(err)?;
        output.seek(std::io::SeekFrom::Start(start)).map_err(err)?;
        let mut done = start;
        let began = Instant::now();
        let mut last = began;
        while let Some(chunk) = response.chunk().await.map_err(|e| err(e.without_url()))? {
            if chunk.len() as u64 > file.size - done {
                return Err("Response exceeds model size.".into());
            }
            output.write_all(&chunk).map_err(err)?;
            if file.sha.is_some() {
                hash.update(&chunk)
            }
            done += chunk.len() as u64;
            if last.elapsed().as_millis() >= 200 || done == file.size {
                let speed = (done - start) as f64 / began.elapsed().as_secs_f64().max(0.001);
                progress(json!({"done":done,"speed":speed}))?;
                last = Instant::now();
            }
        }
        if done != file.size {
            return Err("Incomplete download. Retry to resume.".into());
        }
    }
    if let Some(expected) = &file.sha {
        if format!("{:x}", hash.finalize()) != *expected {
            output.set_len(0).map_err(err)?;
            return Err("SHA-256 mismatch. Partial download reset.".into());
        }
    }
    output.sync_all().map_err(err)?;
    drop(output);
    tokio::task::yield_now().await;
    if destination(root, name)? != target || destination(root, &temp)? != part {
        return Err("Models folder changed.".into());
    }
    publish(&part, &target)?;
    Ok(json!({"name":name,"verified":file.sha.is_some()}))
}
// Finished shards stay on disk, so a retry continues where the last one stopped.
async fn download_all(
    model: &Variant,
    root: &Path,
    mut progress: impl FnMut(Value) -> Result<()>,
) -> Result<Value> {
    if !model.complete() {
        return Err("This repository is missing part of the model. Choose another file.".into());
    }
    if model.progress(root).1 {
        return Err("File already exists. No changes made.".into());
    }
    let mut before = 0;
    for (i, file) in model.files.iter().enumerate() {
        let present = file.local(root).and_then(|p| fs::metadata(p).ok());
        if !present.is_some_and(|m| m.is_file() && m.len() == file.size) {
            download(file, root, |mut event| {
                event["done"] = json!(before + event["done"].as_u64().unwrap_or(0));
                event["shard"] = json!(i + 1);
                progress(event)
            })
            .await
            .map_err(|e| if model.expected > 1 { format!("Shard {}: {e}", i + 1) } else { e })?;
        }
        before += file.size;
    }
    let verified = model.files.iter().all(|f| f.sha.is_some());
    Ok(json!({"name":safe_name(model.path())?,"verified":verified}))
}
#[tauri::command]
pub async fn discover_download(id: String, key: String, channel: Channel<Value>) -> Result<Value> {
    let model = LISTING
        .lock()
        .unwrap()
        .iter()
        .find(|v| v.files[0].key() == key)
        .cloned()
        .ok_or("Refresh the repository first.")?;
    let _guard = crate::uninstall::MUTATION
        .try_lock()
        .map_err(|_| "A model file is being changed.")?;
    let root = download_folder(model.path())?;
    run(id, download_all(&model, &root, |p| channel.send(p).map_err(err))).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_links_open() {
        assert!(web_address("https://chatgpt.com").is_ok());
        for bad in ["file:///C:/Windows/notepad.exe", "javascript:alert(1)", "ms-settings:", "C:\\x.exe", "x"] {
            assert!(web_address(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn default_gguf_folder_is_created_and_scanned() {
        let _shared = connection::SHARED.lock().unwrap();
        let root = connection::default_gguf();
        let _ = fs::remove_dir_all(&root);
        assert!(destination(&root, "new-Q4_0.gguf").is_err());
        assert!(download_folder("new.basalt").is_err());
        assert_eq!(download_folder("dir/new-Q4_0.gguf").unwrap(), root);
        fs::write(destination(&root, "new-Q4_0.gguf").unwrap(), b"hi").unwrap();
        let found = crate::models();
        fs::remove_dir_all(&root).unwrap();
        assert!(found.iter().any(|m| m["file"] == "new-Q4_0.gguf" && m["engine"] == "llama.cpp"));
    }
    use std::{
        io::{BufRead, BufReader},
        net::TcpListener,
        thread,
    };
    fn mock(handler: impl FnOnce(String, std::net::TcpStream) + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let host = format!("http://{}", listener.local_addr().unwrap());
        thread::spawn(move || {
            let (socket, _) = listener.accept().unwrap();
            let request = BufReader::new(&socket)
                .lines()
                .map_while(|l| l.ok())
                .take_while(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n");
            handler(request, socket)
        });
        host
    }
    fn reply(code: &str, body: &str) -> String {
        let msg = format!(
            "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        mock(move |_, mut socket| socket.write_all(msg.as_bytes()).unwrap())
    }
    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let dir = std::env::temp_dir()
                .join(format!("pumice-discover-{:x}", getrandom::u64().unwrap()));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn fixture(url: &str) -> ModelFile {
        ModelFile {
            path: "folder/model.gguf".into(),
            url: Url::parse(url).unwrap(),
            size: 6,
            sha: Some(format!("{:x}", Sha256::digest(b"abcdef"))),
        }
    }
    fn partial(dir: &Temp, file: &ModelFile) -> PathBuf {
        dir.0.join(file.part())
    }
    #[tokio::test]
    async fn hub_metadata() {
        let host = mock(|request, mut socket| {
            assert!(request.starts_with(
                "GET /api/models?filter=gguf&search=test+%26+name&sort=likes&limit=40&"
            ));
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{}",
                json!([{"id":"a/b","downloads":543},{"id":"../outside"}])
            )
            .unwrap();
        });
        let list = search(&host, "test & name", "likes", "all", (0, 0)).await.unwrap();
        assert_eq!(list.as_array().unwrap().len(), 1);
        assert_eq!(list[0]["author"], "a");
        assert_eq!(list[0]["downloads"], 543);
        let data = json!({"sha":"a".repeat(40),"siblings":[
            {"rfilename":"dir/test #1.Q4_K_M.gguf","lfs":{"size":789,"sha256":"b".repeat(64)}},
            {"rfilename":"m.basalt","size":100},{"rfilename":"README.md","size":5},
            {"rfilename":"../escape.gguf","size":3}]});
        let rows = files(&reply("200 OK", &data.to_string()), "a/b")
            .await
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].size, 789);
        assert_eq!(rows[0].sha, Some("b".repeat(64)));
        assert!(rows[0]
            .url
            .as_str()
            .ends_with("/dir/test%20%231.Q4_K_M.gguf"));
        assert!(
            metadata(Url::parse(&reply("200 OK", &" ".repeat(LIMIT + 1))).unwrap())
                .await
                .unwrap_err()
                .contains("4 MiB")
        );
    }
    #[tokio::test]
    #[ignore = "Explicit metadata-only smoke test against the public Hub"]
    async fn live_hub_metadata() {
        for sort in ["downloads", "likes", "lastModified"] {
            let list = search(HUB, "Qwen2.5-0.5B-Instruct-GGUF", sort, "all", (0, 0))
                .await
                .unwrap();
            assert!(!list.as_array().unwrap().is_empty());
        }
        let rows = files(HUB, "Qwen/Qwen2.5-0.5B-Instruct-GGUF").await.unwrap();
        assert!(rows.iter().any(|f| f.size > 0 && f.sha.is_some()));
        for category in ["suggested", "small", "moe", "memory", "coding", "reasoning", "vision"] {
            for sort in ["downloads", "likes", "lastModified"] {
                let list = search(HUB, "", sort, category, (12 * GIB, 32 * GIB)).await.unwrap();
                let names: Vec<_> = list.as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap()).collect();
                println!("{category} by {sort}: {} {names:?}", names.len());
                assert!(!names.is_empty(), "{category} by {sort}");
            }
        }
    }
    #[tokio::test]
    #[ignore = "Downloads a 26 MB split model from the public Hub"]
    async fn live_split_download() {
        let d = Temp::new();
        let list = group(files(HUB, "ggml-org/models").await.unwrap());
        let model = list.iter().find(|v| v.path().contains("stories15M-q8_0-00001")).unwrap();
        assert_eq!((model.files.len(), model.complete()), (3, true));
        let stopped = download_all(model, &d.0, |p| {
            if p["shard"] == 2 { Err("stop".into()) } else { Ok(()) }
        })
        .await;
        assert!(stopped.unwrap_err().starts_with("Shard 2"));
        assert!(!model.progress(&d.0).1);
        let mut shards = Vec::new();
        let result = download_all(model, &d.0, |p| {
            shards.push(p["shard"].as_u64().unwrap());
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(result["verified"], true);
        assert_eq!((shards[0], *shards.last().unwrap()), (2, 3));
        assert_eq!(model.progress(&d.0), (model.size(), true));
    }

    // Names, architectures and weight counts from the public Hub.
    #[test]
    fn model_kinds_and_suggestions() {
        assert!(experts("unsloth/gemma-4-26B-A4B-it-GGUF", "gemma4", &[]));
        assert!(experts("a/Mixtral-8x7B-GGUF", "llama", &[]));
        assert!(experts("unsloth/gpt-oss-20b-GGUF", "gpt-oss", &[]));
        assert!(experts("a/b", "", &["mixture-of-experts"]));
        assert!(!experts("unsloth/Qwen3.8-27B-GGUF", "qwen35", &["gguf"]));
        assert!(!experts("unsloth/gemma-4-E4B-it-GGUF", "gemma4", &[]));
        assert!(ngram_memory("qwen4exp", &[]) && ngram_memory("", &["engram"]));
        assert!(!ngram_memory("qwen35moe", &["moe"]));
        let pc = (12 * GIB, 32 * GIB);
        assert_eq!(speed(8_953_803_264, false, pc), "fast");
        assert_eq!(speed(56_376_690_560, true, pc), "good");
        // Dense models crawl when they share RAM.
        assert_eq!(speed(27_320_697_856, false, pc), "slow");
        assert_eq!(speed(176_943_899_520, true, pc), "large");
        assert_eq!(speed(0, true, pc), "unknown");
        // Without a readable card, only what RAM can hold is certain.
        assert_eq!(speed(4_205_751_296, false, (0, 16 * GIB)), "good");
        assert_eq!(speed(27_320_697_856, false, (0, 16 * GIB)), "unknown");
    }
    #[tokio::test]
    async fn suggested_search_keeps_chat_models_that_fit() {
        let host = mock(|request, mut socket| {
            assert!(request.contains("&author=unsloth&") && request.contains("&limit=100&"));
            let row = |id: &str, task: &str, total: u64| {
                json!({"id":id,"pipeline_tag":task,"gguf":{"architecture":"x","total":total}})
            };
            let rows = json!([
                row("u/fits", "text-generation", 8_000_000_000),
                row("u/picture", "text-to-image", 8_000_000_000),
                row("u/huge", "text-generation", 700_000_000_000),
                // Rewrites prompts for an image model.
                {"id":"u/helper","pipeline_tag":"image-text-to-text","tags":["text-to-image"],
                    "gguf":{"architecture":"x","total":8_000_000_000u64}}
            ]);
            write!(socket, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{rows}").unwrap();
        });
        let list = search(&host, "", "downloads", "suggested", (12 * GIB, 32 * GIB)).await.unwrap();
        assert_eq!(list.as_array().unwrap().len(), 1);
        assert_eq!(list[0]["id"], "u/fits");
        assert_eq!((&list[0]["run"], &list[0]["size"]), (&json!("fast"), &json!(4_000_000_000u64)));
    }
    #[test]
    fn merged_pages_keep_order_without_repeats() {
        let ids = |v: Value| v.as_array().unwrap().iter().map(|r| r["id"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        let a = json!([{"id":"a","downloads":9,"lastModified":"2026-01-01"},{"id":"c","downloads":1,"lastModified":"2026-03-01"}]);
        let b = json!([{"id":"b","downloads":5,"lastModified":"2026-02-01"},{"id":"a","downloads":9,"lastModified":"2026-01-01"}]);
        assert_eq!(ids(merge(a.clone(), b.clone(), "downloads").unwrap()), ["a", "b", "c"]);
        assert_eq!(ids(merge(a, b, "lastModified").unwrap()), ["c", "b", "a"]);
    }

    #[test]
    fn tags_and_fit() {
        for q in ["IQ3_XXS", "IQ4_XS", "Q4_K_M", "Q8_0", "Q5_K_S", "F16"] {
            assert_eq!(
                quant(&format!("model-{}-00001-of-00003.gguf", q.to_lowercase())),
                q
            )
        }
        assert_eq!(quant("UD-Q3_K_XL/Qwen3.8-Flash-Next-UD-Q3_K_XL-00001-of-00004.gguf"), "UD-Q3_K_XL");
        assert_eq!(quant("UD-Q4_K_XL/weights.gguf"), "UD-Q4_K_XL");
        assert_eq!(quant("BF16/Qwen-BF16-00001-of-00008.gguf"), "BF16");
        assert_eq!(quant("plain.gguf"), "Other");
        // 1.5 GiB is the floor. Above 10 GiB the 15% share takes over.
        let pc = (12 * GIB, 32 * GIB);
        assert_eq!(overhead(GIB), GIB * 3 / 2);
        assert_eq!(overhead(100 * GIB), 100 * GIB / 100 * 15);
        assert_eq!(fit(10 * GIB, pc), "gpu");
        assert_eq!(fit(11 * GIB, pc), "hybrid");
        assert_eq!(fit(31 * GIB, pc), "hybrid");
        assert_eq!(fit(32 * GIB, pc), "large");
        assert_eq!(fit(GIB, (0, 32 * GIB)), "unknown");
        assert_eq!(billions("a/Qwen4-35B-A3B-GGUF"), Some(35.0));
        assert_eq!(billions("a/Mixtral-8x7B-GGUF"), Some(56.0));
        assert_eq!(billions("a/Bob-GGUF"), None);
    }
    fn listed(path: &str, size: u64) -> ModelFile {
        ModelFile {
            path: path.into(),
            size,
            url: Url::parse(&format!("http://127.0.0.1/{path}")).unwrap(),
            sha: None,
        }
    }
    fn named<'a>(rows: &'a [Value], quant: &str) -> &'a Value {
        rows.iter().find(|r| r["quant"] == quant && r["auxiliary"] == false).unwrap()
    }
    // File names and sizes from unsloth/Qwen3.8-Flash-Next-GGUF.
    #[test]
    fn flash_next_groups_shards_and_helpers() {
        let mut files = vec![
            listed("MTP/mtp-Qwen3.8-Flash-Next-Q4_K_M.gguf", 2_786_204_800),
            listed("mmproj-F16.gguf", 904_004_000),
            listed("mtp-Qwen3.8-Flash-Next-Q8_0.gguf", 4_137_429_120),
        ];
        let sets: [(&str, &[u64]); 3] = [
            ("BF16", &[
                10_946_368, 10_447_201_664, 102_400_491_712, 48_394_236_672,
                48_367_899_040, 48_615_233_984, 48_367_899_040, 47_426_022_016,
            ]),
            ("UD-Q3_K_XL", &[10_946_618, 49_742_117_248, 10_911_746_208, 28_800_138_432]),
            ("UD-Q4_K_XL", &[10_946_618, 49_720_539_552, 32_803_030_176, 28_800_138_432]),
        ];
        for (quant, sizes) in sets {
            let of = sizes.len();
            // The Hub does not promise an order.
            for (i, size) in sizes.iter().enumerate().rev() {
                let name = format!("{quant}/Qwen3.8-Flash-Next-{quant}-{:05}-of-{of:05}.gguf", i + 1);
                files.push(listed(&name, *size));
            }
        }
        let list = group(files);
        assert_eq!(list.len(), 6);
        let rows = describe(&list, (12 * GIB, 32 * GIB));
        assert_eq!(rows.iter().filter(|r| r["auxiliary"] == true).count(), 3);
        let full = named(&rows, "BF16");
        assert_eq!(full["shards"].as_array().unwrap().len(), 8);
        assert_eq!(full["size"], 354_029_930_496u64);
        // The 10.44 MiB header shard alone would have looked like it fits.
        assert_eq!(full["fit"], "large");
        let q3 = named(&rows, "UD-Q3_K_XL");
        assert_eq!(q3["size"], 89_464_948_506u64);
        assert_eq!(q3["complete"], true);
        assert_eq!(q3["shards"][0], "Qwen3.8-Flash-Next-UD-Q3_K_XL-00001-of-00004.gguf");
        assert_eq!(q3["shards"][3], "Qwen3.8-Flash-Next-UD-Q3_K_XL-00004-of-00004.gguf");
        // Nothing here runs on this PC, so nothing is recommended, small helpers included.
        assert!(rows.iter().all(|r| r["recommended"] == false));
        for (gpu, fit, best) in
            [(128, "gpu", "UD-Q4_K_XL"), (98, "gpu", "UD-Q3_K_XL"), (60, "hybrid", "UD-Q3_K_XL")]
        {
            let rows = describe(&list, (gpu * GIB, 64 * GIB));
            assert_eq!(rows[0]["recommended"], true);
            assert_eq!(rows[0]["quant"], best);
            assert_eq!(rows[0]["fit"], fit);
        }
    }
    #[test]
    fn incomplete_sets_and_recommendation() {
        let list = group(vec![
            listed("m-Q4_K_M-00001-of-00003.gguf", 5),
            listed("m-Q4_K_M-00003-of-00003.gguf", 5),
            listed("m-Q8_0.gguf", 8 * GIB),
            listed("m-IQ4_XS.gguf", 4 * GIB),
            listed("m-IQ1_S.gguf", GIB),
        ]);
        let rows = describe(&list, (12 * GIB, 32 * GIB));
        let broken = named(&rows, "Q4_K_M");
        assert_eq!(broken["complete"], false);
        assert_eq!(broken["expected"], 3);
        assert_eq!(rows.last().unwrap()["quant"], "Q4_K_M");
        assert_eq!(rows[0]["quant"], "IQ4_XS");
        assert_eq!(rows[0]["recommended"], true);
        // Out-of-range numbers never pass as a runnable set.
        assert!(!group(vec![listed("m-00009-of-00008.gguf", 5)])[0].complete());
        assert_eq!(shard("m-1-of-2.gguf"), None);
        assert_eq!(shard("é.gguf"), None);
        assert!(same_model("M-00001-of-00002.gguf", "m-00002-of-00002.GGUF"));
        assert!(!same_model("m-00001-of-00002.gguf", "m-00001-of-00003.gguf"));
    }
    #[test]
    fn auxiliary_files() {
        for p in [
            "mmproj-F16.gguf", "model-mmproj-f16.gguf", "MTP/model-Q8_0.gguf", "mtp-model-Q8_0.gguf",
            "imatrix_unsloth.gguf", "MTP/dflash-Qwen-Q4_K_M.gguf", "model-draft-Q4_0.gguf", "lora-x.gguf",
        ] {
            assert!(auxiliary(p), "{p}");
        }
        for p in ["Qwen3.8-27B-NEO-MAX-MTP-Q4_K_M.gguf", "Overdrafted-Q4_0.gguf", "UD-Q4_K_XL/model.gguf"] {
            assert!(!auxiliary(p), "{p}");
        }
    }
    #[tokio::test]
    async fn downloads_every_shard_and_resumes() {
        let d = Temp::new();
        let shard = |n: usize, body: &'static str, url: &str| ModelFile {
            path: format!("Q4/m-Q4_0-{n:05}-of-00003.gguf"),
            size: body.len() as u64,
            url: Url::parse(url).unwrap(),
            sha: Some(format!("{:x}", Sha256::digest(body.as_bytes()))),
        };
        // The second shard arrives damaged, so the set stops there and keeps the first.
        let mut model = Variant {
            files: vec![
                shard(1, "abc", &reply("200 OK", "abc")),
                shard(2, "defg", &reply("200 OK", "XXXX")),
                shard(3, "hi", &reply("200 OK", "hi")),
            ],
            expected: 3,
        };
        let problem = download_all(&model, &d.0, |_| Ok(())).await.unwrap_err();
        assert!(problem.contains("Shard 2") && problem.contains("SHA-256"), "{problem}");
        assert_eq!(model.progress(&d.0), (3, false));
        // A retry skips the finished shard. Its mock server is gone, so a request would fail.
        model.files[1] = shard(2, "defg", &reply("200 OK", "defg"));
        let mut events = Vec::new();
        let result = download_all(&model, &d.0, |p| {
            events.push(p);
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(result, json!({"name":"m-Q4_0-00001-of-00003.gguf","verified":true}));
        assert_eq!(events[0]["shard"], 2);
        assert_eq!(events[0]["done"], 3);
        assert_eq!(events.last().unwrap()["done"], 9);
        assert_eq!(fs::read(d.0.join("m-Q4_0-00003-of-00003.gguf")).unwrap(), b"hi");
        assert_eq!(model.progress(&d.0), (9, true));
        model.files.pop();
        assert!(download_all(&model, &d.0, |_| Ok(())).await.unwrap_err().contains("missing part"));
    }
    #[test]
    fn boundaries() {
        let d = Temp::new();
        for p in [
            "../x.gguf",
            "dir/../x.basalt",
            "/root.gguf",
            "C:\\x.gguf",
            "nul.gguf",
            "dir/a.gguf:stream",
            "file.exe",
            "aux.basalt",
        ] {
            assert!(safe_name(p).is_err());
        }
        assert!(destination(&d.0, "../bad").is_err());
        let source = d.0.join("existing");
        fs::write(&source, "unchanged").unwrap();
        let alias = d.0.join("alias.part");
        fs::hard_link(&source, &alias).unwrap();
        assert!(open_part(&alias).is_err());
        assert_eq!(fs::read_to_string(source).unwrap(), "unchanged");
        for bad in [
            "https://127.0.0.1",
            "https://huggingface.co.evil.org",
            "http://huggingface.co",
            "https://localhost",
            "https://evil@huggingface.co",
        ] {
            assert!(check_url(&HUGGING_FACE, &Url::parse(bad).unwrap()).is_err());
        }
        for (site, url, allowed) in [
            (&HUGGING_FACE, "https://cdn-lfs.hf.co/a", true),
            (&HUGGING_FACE, "https://github.com/a", false),
            (&GITHUB, "https://api.github.com/repos", true),
            (&GITHUB, "https://release-assets.githubusercontent.com/a", true),
            (&GITHUB, "https://notgithub.com/a", false),
            (&GITHUB, "https://github.com.evil.org/a", false),
            (&GITHUB, "http://github.com/a", false),
            (&GITHUB, "https://huggingface.co/a", false),
        ] {
            assert_eq!(check_url(site, &Url::parse(url).unwrap()).is_ok(), allowed, "{url}");
        }
        for ip in [
            "10.0.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "169.254.169.254",
            "100.64.0.1",
        ] {
            assert!(!public(ip.parse().unwrap()))
        }
    }
    #[tokio::test]
    async fn resume_and_publish() {
        let d = Temp::new();
        let host = mock(|request, mut socket| {
            assert!(request.to_lowercase().contains("range: bytes=3-"));
            write!(socket,"HTTP/1.1 206 Partial Content\r\nContent-Length: 3\r\nContent-Range: bytes 3-5/6\r\n\r\ndef").unwrap();
        });
        let file = fixture(&host);
        fs::write(partial(&d, &file), b"abc").unwrap();
        let mut events = Vec::new();
        download(&file, &d.0, |p| {
            events.push(p);
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(events.last().unwrap()["done"], 6);
        assert_eq!(fs::read(d.0.join("model.gguf")).unwrap(), b"abcdef");
        assert!(!partial(&d, &file).exists());
        assert!(download(&file, &d.0, |_| Ok(())).await.is_err());
    }
    #[tokio::test]
    async fn invalid_resume_and_hash() {
        let d = Temp::new();
        let file = fixture(&reply(
            "206 Partial Content\r\nContent-Range: bytes 0-2/6",
            "def",
        ));
        fs::write(partial(&d, &file), "abc").unwrap();
        assert!(download(&file, &d.0, |_| Ok(()))
            .await
            .unwrap_err()
            .contains("range"));
        assert_eq!(fs::read(partial(&d, &file)).unwrap(), b"abc");
        let bad = fixture(&reply("200 OK", "abcdef".to_uppercase().as_str()));
        assert!(download(&bad, &d.0, |_| Ok(()))
            .await
            .unwrap_err()
            .contains("SHA-256"));
        assert!(!d.0.join("model.gguf").exists());
        let full = fixture(&reply("200 OK", "abcdef"));
        fs::write(partial(&d, &full), "abc").unwrap();
        download(&full, &d.0, |_| Ok(())).await.unwrap();
        assert_eq!(fs::read(d.0.join("model.gguf")).unwrap(), b"abcdef");
    }
    #[tokio::test]
    async fn cancel_stalled_body() {
        discover_cancel("early".into());
        assert_eq!(
            run("early".into(), async { Ok(()) }).await.unwrap_err(),
            CANCELLED
        );
        let d = Temp::new();
        let (tx, rx) = std::sync::mpsc::channel::<()>();
        let host = mock(move |_, mut socket| {
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nabc").unwrap();
            let _ = rx.recv_timeout(Duration::from_secs(4));
        });
        let file = fixture(&host);
        let path = partial(&d, &file);
        let stop = async {
            while fs::metadata(&path).map(|m| m.len()).unwrap_or(0) < 3 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            discover_cancel("fixture".into());
        };
        let (r, _) = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(
                run("fixture".into(), download(&file, &d.0, |_| Ok(()))),
                stop
            )
        })
        .await
        .unwrap();
        drop(tx);
        assert_eq!(r.unwrap_err(), CANCELLED);
        assert!(!d.0.join("model.gguf").exists());
        assert_eq!(fs::read(path).unwrap(), b"abc");
    }
}
