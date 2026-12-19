pub mod dense;
use crate::{data, read_json, sanitize_slug, utc_stamps};
use flate2::read::ZlibDecoder;
use serde_json::{json, Value};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{BufRead, BufReader, BufWriter, Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Instant, UNIX_EPOCH},
};

const DIM: usize = 256;
const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;
const MAX_TEXT_BYTES: usize = 512 * 1024;
// Applies to each decoded PDF stream and to the text kept from the whole document.
const MAX_DECOMPRESSED_BYTES: usize = 16 * 1024 * 1024;
const MAX_WALK_FILES: usize = 200;
const CHUNK_CHARS: usize = 950;
const CHUNK_OVERLAP: usize = 140;
const MIN_RELEVANCE: f32 = 0.24;

static MEMORY_LOCK: Mutex<()> = Mutex::new(());
static KB_LOCK: Mutex<()> = Mutex::new(());

fn kb_root(base: &Path) -> PathBuf {
    base.join("knowledge")
}

fn index_path(base: &Path, kb_id: &str) -> PathBuf {
    kb_root(base).join(format!("index-{kb_id}.jsonl"))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 72
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn write_atomic(path: &Path, val: &Value) -> Result<(), String> {
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("tmp");
    let file = fs::File::create(&tmp).map_err(|e| e.to_string())?;
    serde_json::to_writer(&file, val).map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

// --- 100% CPU 256-dim semantic embeddings (0 VRAM) with concept clusters ---
const SYNONYM_GROUPS: &[(&str, &[&str])] = &[
    ("c_auth", &["auth", "login", "signin", "token", "jwt", "session", "credential", "oauth", "password"]),
    ("c_cache", &["cache", "kv", "prefix", "memo", "buffer", "reuse", "trim"]),
    ("c_gpu", &["gpu", "vram", "cuda", "nvidia", "rtx", "device", "offload"]),
    ("c_mem", &["ram", "memory", "heap", "footprint", "oom", "rss", "allocation"]),
    ("c_err", &["error", "bug", "fail", "crash", "exception", "panic", "timeout", "broken", "fix"]),
    ("c_net", &["http", "sse", "stream", "proxy", "socket", "port", "endpoint", "api", "cors", "fetch"]),
    ("c_store", &["save", "persist", "backup", "export", "snapshot", "archive", "database", "disk", "file"]),
    ("c_ctx", &["context", "window", "compact", "summarize", "truncate", "budget", "limit"]),
    ("c_ui", &["ui", "panel", "drawer", "sidebar", "button", "modal", "layout", "css", "theme"]),
    ("c_sec", &["sandbox", "csp", "security", "isolate", "exploit", "permission", "approve"]),
];

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

fn tokenize(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            if ch.is_uppercase() && prev_lower && cur.len() >= 2 {
                out.push(cur.to_ascii_lowercase());
                cur.clear();
            }
            prev_lower = ch.is_lowercase();
            cur.push(ch);
        } else if !cur.is_empty() {
            let low = cur.to_ascii_lowercase();
            if low.len() >= 2 {
                out.push(low);
            }
            cur.clear();
            prev_lower = false;
        }
    }
    if cur.len() >= 2 {
        out.push(cur.to_ascii_lowercase());
    }
    out
}

fn stem(word: &str) -> &str {
    for suf in ["ingly", "ation", "ments", "ings", "ment", "tion", "ness", "able", "ing", "ies", "ied", "ers", "ed", "es", "ly", "er", "s"] {
        if word.len() > suf.len() + 2 && word.ends_with(suf) {
            return &word[..word.len() - suf.len()];
        }
    }
    word
}

fn add_feature(vec: &mut [f32; DIM], key: &[u8], weight: f32) {
    let h = fnv1a(key);
    let i1 = (h as usize) % DIM;
    let s1 = if (h >> 8) & 1 == 0 { 1.0 } else { -1.0 };
    let i2 = ((h >> 16) as usize) % DIM;
    let s2 = if (h >> 24) & 1 == 0 { 1.0 } else { -1.0 };
    vec[i1] += s1 * weight;
    vec[i2] += s2 * (weight * 0.5);
}

pub fn embed_cpu(text: &str) -> Vec<f32> {
    let mut vec = [0f32; DIM];
    let tokens = tokenize(text);
    if tokens.is_empty() {
        return vec.to_vec();
    }
    let mut tf: HashMap<&str, u32> = HashMap::new();
    for t in &tokens {
        *tf.entry(t.as_str()).or_insert(0) += 1;
    }
    for (tok, count) in tf {
        let w = 1.0 + (count as f32).ln();
        add_feature(&mut vec, tok.as_bytes(), w * 1.4);
        let root = stem(tok);
        if root != tok {
            add_feature(&mut vec, root.as_bytes(), w * 1.0);
        }
        // Concept cluster projection for synonym/meaning recall.
        for &(concept, words) in SYNONYM_GROUPS {
            if words.iter().any(|&kw| tok == kw || root == kw || tok.starts_with(kw)) {
                add_feature(&mut vec, concept.as_bytes(), w * 0.85);
            }
        }
        let bytes = tok.as_bytes();
        if bytes.len() >= 3 {
            for win in bytes.windows(3) {
                add_feature(&mut vec, win, w * 0.4);
            }
        }
        if bytes.len() >= 4 {
            for win in bytes.windows(4) {
                add_feature(&mut vec, win, w * 0.3);
            }
        }
    }
    for pair in tokens.windows(2).take(128) {
        let bigram = format!("{}_{}", stem(&pair[0]), stem(&pair[1]));
        add_feature(&mut vec, bigram.as_bytes(), 0.9);
    }
    let norm = vec.iter().map(|v| v * v).sum::<f32>().sqrt();
    if norm > 1e-8 {
        for v in &mut vec {
            *v = (*v / norm * 10_000.0).round() / 10_000.0;
        }
    }
    vec.to_vec()
}

fn cosine(a: &[f32], b: &[f32]) -> f32 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

// --- Pure-Rust PDF extractor (compressed FlateDecode, multi-column Td/TD/T*, scanned detection) ---
fn extract_pdf_strings(stream: &[u8]) -> String {
    let mut out = String::new();
    let mut i = 0;
    let n = stream.len();
    while i < n {
        if stream[i] == b'(' {
            i += 1;
            let mut depth = 1usize;
            let mut buf = Vec::new();
            while i < n && depth > 0 {
                let b = stream[i];
                if b == b'\\' && i + 1 < n {
                    i += 1;
                    let esc = match stream[i] {
                        b'n' => b'\n',
                        b'r' => b'\r',
                        b't' => b'\t',
                        other => other,
                    };
                    buf.push(esc);
                } else if b == b'(' {
                    depth += 1;
                    buf.push(b);
                } else if b == b')' {
                    depth -= 1;
                    if depth > 0 {
                        buf.push(b);
                    }
                } else {
                    buf.push(b);
                }
                i += 1;
            }
            let s = String::from_utf8_lossy(&buf);
            let clean: String = s
                .chars()
                .filter(|c| !c.is_control() || matches!(c, '\n' | '\t' | ' '))
                .collect();
            if !clean.trim().is_empty() {
                if !out.is_empty() && !out.ends_with([' ', '\n']) {
                    out.push(' ');
                }
                out.push_str(&clean);
            }
        } else if stream[i..].starts_with(b"Td")
            || stream[i..].starts_with(b"TD")
            || stream[i..].starts_with(b"T*")
            || stream[i..].starts_with(b"ET")
        {
            // Break lines cleanly across text moves and multi-column positioning.
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}

pub fn extract_pdf_text(bytes: &[u8]) -> Result<Vec<(String, String)>, String> {
    let mut pages = Vec::new();
    let mut pos = 0usize;
    let mut page_num = 1usize;
    let mut kept = 0usize;
    let mut oversized = false;
    let has_image_xobj = bytes.windows(14).any(|w| w == b"/Subtype/Image")
        || bytes.windows(15).any(|w| w == b"/Subtype /Image");
    while let Some(rel) = bytes[pos..].windows(6).position(|w| w == b"stream") {
        let mut start = pos + rel + 6;
        if bytes.get(start) == Some(&b'\r') {
            start += 1;
        }
        if bytes.get(start) == Some(&b'\n') {
            start += 1;
        }
        let Some(end_rel) = bytes[start..].windows(9).position(|w| w == b"endstream") else {
            break;
        };
        let raw = &bytes[start..start + end_rel];
        pos = start + end_rel + 9;
        let mut decoded = Vec::new();
        let inflated = ZlibDecoder::new(raw)
            .take(MAX_DECOMPRESSED_BYTES as u64)
            .read_to_end(&mut decoded)
            .is_ok();
        if decoded.len() >= MAX_DECOMPRESSED_BYTES {
            oversized = true;
            continue;
        }
        let data: &[u8] = if inflated && !decoded.is_empty() {
            &decoded
        } else {
            raw
        };
        if data.windows(2).any(|w| w == b"Tj" || w == b"TJ") {
            let text = extract_pdf_strings(data);
            let trimmed = text.trim();
            if trimmed.len() >= 10 {
                kept += trimmed.len();
                if kept > MAX_DECOMPRESSED_BYTES {
                    return Err("PDF text exceeds 16 MiB limit.".into());
                }
                pages.push((format!("p.{page_num}"), trimmed.to_owned()));
                page_num += 1;
            }
        }
    }
    if pages.is_empty() {
        if oversized {
            return Err("PDF stream exceeds 16 MiB decompressed limit.".into());
        }
        let fallback = extract_pdf_strings(bytes);
        if fallback.trim().len() >= 10 {
            pages.push(("p.1".into(), fallback.trim().to_owned()));
        } else if has_image_xobj {
            return Err("Scanned/image-only PDF detected (no text layer; OCR required).".into());
        } else {
            return Err("No extractable text layer found in PDF.".into());
        }
    }
    Ok(pages)
}

fn chunk_lines(text: &str, markdown: bool) -> Vec<(String, String)> {
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return Vec::new();
    }
    let mut chunks = Vec::new();
    let mut start = 0usize;
    let mut heading = String::new();
    while start < lines.len() {
        let mut cur = String::new();
        let mut end = start;
        let chunk_heading = heading.clone();
        while end < lines.len() {
            let line = lines[end];
            if markdown && line.starts_with('#') {
                if !cur.is_empty() && cur.len() >= 200 {
                    break;
                }
                heading = line.trim_start_matches('#').trim().chars().take(60).collect();
            }
            if !cur.is_empty() && cur.len() + line.len() + 1 > CHUNK_CHARS {
                break;
            }
            if !cur.is_empty() {
                cur.push('\n');
            }
            cur.push_str(line);
            end += 1;
        }
        if end == start {
            cur = lines[start].chars().take(CHUNK_CHARS).collect();
            end = start + 1;
        }
        let loc = if markdown && !chunk_heading.is_empty() {
            format!("§{} · L{}-L{}", chunk_heading, start + 1, end)
        } else {
            format!("L{}-L{}", start + 1, end)
        };
        let trimmed = cur.trim();
        if !trimmed.is_empty() {
            chunks.push((loc, trimmed.to_owned()));
        }
        if end >= lines.len() {
            break;
        }
        let mut back_chars = 0usize;
        let mut next_start = end;
        while next_start > start + 1 && back_chars < CHUNK_OVERLAP {
            next_start -= 1;
            back_chars += lines[next_start].len() + 1;
        }
        start = next_start;
    }
    chunks
}

fn supported_text_ext(ext: &str) -> bool {
    matches!(
        ext,
        "md" | "markdown" | "txt" | "rs" | "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs"
            | "py" | "json" | "toml" | "yaml" | "yml" | "html" | "htm" | "css" | "sql"
            | "sh" | "ps1" | "cmd" | "bat" | "c" | "h" | "cpp" | "hpp" | "cs" | "go"
            | "java" | "lua" | "luau" | "xml" | "csv" | "ini" | "cfg" | "log"
    )
}

fn should_skip_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".git" | "node_modules" | "target" | "dist" | "build" | ".venv" | "venv" | "__pycache__" | ".next" | ".sdk" | ".cache"
    )
}

fn collect_files(root: &Path, out: &mut Vec<PathBuf>) {
    if out.len() >= MAX_WALK_FILES {
        return;
    }
    if root.is_file() {
        out.push(root.to_path_buf());
        return;
    }
    let Ok(entries) = fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        if crate::boundary::skip(&entry.path()){continue}
        if out.len() >= MAX_WALK_FILES {
            break;
        }
        let path = entry.path();
        if path.is_dir() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if !should_skip_dir(&name) {
                collect_files(&path, out);
            }
        } else if path.is_file() {
            let ext = file_ext(&path);
            if ext == "pdf" || supported_text_ext(&ext) {
                out.push(path);
            }
        }
    }
}

fn check_size(ext: &str, len: u64) -> Result<(), String> {
    if ext == "pdf" {
        if len > MAX_FILE_BYTES as u64 {
            return Err("PDF exceeds 10 MiB limit.".into());
        }
    } else if len > MAX_TEXT_BYTES as u64 {
        return Err("Document exceeds 512 KiB text limit.".into());
    }
    Ok(())
}

fn file_ext(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn parse_bytes_to_chunks(name: &str, bytes: &[u8]) -> Result<(String, Vec<(String, String)>), String> {
    let ext = file_ext(Path::new(name));
    check_size(&ext, bytes.len() as u64)?;
    if ext == "pdf" {
        let pages = extract_pdf_text(bytes)?;
        let mut chunks = Vec::new();
        for (page, text) in pages {
            for (sub, body) in chunk_lines(&text, false) {
                chunks.push((format!("{page} · {sub}"), body));
            }
        }
        return Ok(("pdf".into(), chunks));
    }
    let text = String::from_utf8(bytes.to_vec())
        .map_err(|_| "Only UTF-8 text, Markdown, code, and PDF files are supported.")?;
    if text.contains('\0') {
        return Err("Binary file skipped.".into());
    }
    let is_md = matches!(ext.as_str(), "md" | "markdown");
    let kind = if is_md {
        "markdown"
    } else if ext == "txt" {
        "text"
    } else {
        "code"
    };
    Ok((kind.into(), chunk_lines(&text, is_md)))
}

// --- Streaming JSONL index (avoids monolithic JSON parse RAM spikes) ---
fn index_stats(base: &Path, kb_id: &str) -> (usize, u64) {
    let p = index_path(base, kb_id);
    let bytes = fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
    let count = fs::File::open(&p)
        .map(|f| BufReader::new(f).lines().count())
        .unwrap_or(0);
    (count, bytes)
}

fn rewrite_index_filtered(
    base: &Path,
    kb_id: &str,
    drop_doc_ids: &HashSet<String>,
    append_chunks: &[Value],
) -> Result<(usize, u64, Value), String> {
    let path = index_path(base, kb_id);
    if let Some(p) = path.parent() {
        fs::create_dir_all(p).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("jsonl.tmp");
    let out_file = fs::File::create(&tmp).map_err(|e| e.to_string())?;
    let mut writer = BufWriter::new(out_file);
    let mut total = 0usize;
    let mut common: Option<Value> = None;
    let mut observe = |row: &Value| {
        let tag = &row["dense"]["tag"];
        if common.as_ref().is_some_and(|previous| previous != tag) {
            common = Some(Value::Null);
        } else if common.is_none() {
            common = Some(tag.clone());
        }
    };
    if path.try_exists().map_err(|e| e.to_string())? {
        let existing = fs::File::open(&path).map_err(|e| e.to_string())?;
        for line in BufReader::new(existing).lines() {
            let line = line.map_err(|e| e.to_string())?;
            if line.trim().is_empty() {
                continue;
            }
            let row: Value = serde_json::from_str(&line)
                .map_err(|_| "Invalid chunk in knowledge index.")?;
            if drop_doc_ids.contains(row["docId"].as_str().unwrap_or("")) {
                continue;
            }
            observe(&row);
            writer.write_all(line.as_bytes()).map_err(|e| e.to_string())?;
            writer.write_all(b"\n").map_err(|e| e.to_string())?;
            total += 1;
        }
    }
    for chunk in append_chunks {
        observe(chunk);
        serde_json::to_writer(&mut writer, chunk).map_err(|e| e.to_string())?;
        writer.write_all(b"\n").map_err(|e| e.to_string())?;
        total += 1;
    }
    writer.flush().map_err(|e| e.to_string())?;
    let inner = writer.into_inner().map_err(|e| e.to_string())?;
    inner.sync_all().map_err(|e| e.to_string())?;
    drop(inner);
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    let bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    Ok((total, bytes, common.unwrap_or_default()))
}

// --- Memory & Knowledge Base Persistence ---
pub fn memory_list_in(base: &Path) -> Vec<Value> {
    read_json(&kb_root(base).join("memory.json"))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default()
}

pub fn memory_save_in(base: &Path, items: &Value) -> Result<(), String> {
    if !items.is_array() {
        return Err("Expected memory array.".into());
    }
    write_atomic(&kb_root(base).join("memory.json"), items)
}

pub fn kb_list_in(base: &Path) -> Vec<Value> {
    let mut list = read_json(&kb_root(base).join("projects.json"))
        .and_then(|v| v.as_array().cloned())
        .unwrap_or_default();
    for p in &mut list {
        if let Some(id) = p["id"].as_str().map(str::to_owned) {
            if !valid_id(&id) {
                continue;
            }
            // A complete embedding index can be much larger than the project catalog.
            let size = fs::metadata(index_path(base, &id)).ok().map(|m| m.len());
            if size.is_some() && p["totalChunks"].is_u64() && p["indexBytes"].as_u64() == size {
                continue;
            }
            let (chunks, bytes) = index_stats(base, &id);
            p["totalChunks"] = json!(chunks);
            p["indexBytes"] = json!(bytes);
        }
    }
    list
}

fn save_projects(base: &Path, list: &[Value]) -> Result<(), String> {
    write_atomic(&kb_root(base).join("projects.json"), &Value::Array(list.to_vec()))
}

pub fn kb_create_in(base: &Path, name: &str, instructions: &str) -> Result<Value, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Project name required.".into());
    }
    let mut projects = kb_list_in(base);
    let (iso, compact) = utc_stamps();
    let slug = sanitize_slug(trimmed, "project");
    let id = format!("{slug}-{}", &compact[compact.len().saturating_sub(6)..]);
    let proj = json!({
        "id": id,
        "name": trimmed,
        "instructions": instructions.trim(),
        "docs": [],
        "totalChunks": 0,
        "indexBytes": 0,
        "updatedAt": iso
    });
    projects.insert(0, proj.clone());
    save_projects(base, &projects)?;
    Ok(proj)
}

pub fn kb_update_in(base: &Path, id: &str, name: &str, instructions: &str) -> Result<Value, String> {
    if !valid_id(id) {
        return Err("Invalid project id.".into());
    }
    let mut projects = kb_list_in(base);
    let (iso, _) = utc_stamps();
    let item = projects
        .iter_mut()
        .find(|p| p["id"] == id)
        .ok_or("Project not found.")?;
    if !name.trim().is_empty() {
        item["name"] = json!(name.trim());
    }
    item["instructions"] = json!(instructions.trim());
    item["updatedAt"] = json!(iso);
    let out = item.clone();
    save_projects(base, &projects)?;
    Ok(out)
}

pub fn kb_delete_in(base: &Path, id: &str) -> Result<(), String> {
    if !valid_id(id) {
        return Err("Invalid project id.".into());
    }
    let mut projects = kb_list_in(base);
    projects.retain(|p| p["id"] != id);
    save_projects(base, &projects)?;
    let _ = fs::remove_file(index_path(base, id));
    Ok(())
}

type IngestItem = (String, String, Option<u64>, Result<Vec<u8>, String>);

fn ingest_doc_records(
    base: &Path,
    kb_id: &str,
    items: Vec<IngestItem>,
) -> Result<Value, String> {
    if !valid_id(kb_id) {
        return Err("Invalid project id.".into());
    }
    let started = Instant::now();
    let mut projects = kb_list_in(base);
    let proj = projects
        .iter_mut()
        .find(|p| p["id"] == kb_id)
        .ok_or("Project not found.")?;
    let (iso, compact) = utc_stamps();
    let mut indexed_docs = 0usize;
    let mut unchanged = 0usize;
    let mut added_chunks = 0usize;
    let mut skipped = 0usize;
    let mut last_err: Option<String> = None;
    let mut drop_ids = HashSet::new();
    let mut new_chunks = Vec::new();

    for (idx, (display_name, source_path, mtime, bytes)) in items.into_iter().enumerate() {
        let bytes = match bytes {
            Ok(v) => v,
            Err(e) => {
                last_err = Some(e);
                skipped += 1;
                continue;
            }
        };
        let size = bytes.len() as u64;
        // Incremental check: skip unchanged files with matching mtime + size.
        if let Some(mt) = mtime {
            let same_existing = proj["docs"].as_array().is_some_and(|docs| {
                docs.iter().any(|d| {
                    d["source"].as_str() == Some(source_path.as_str())
                        && d["mtime"].as_u64() == Some(mt)
                        && d["size"].as_u64() == Some(size)
                })
            });
            if same_existing {
                unchanged += 1;
                continue;
            }
        }
        let (kind, raw_chunks) = match parse_bytes_to_chunks(&display_name, &bytes) {
            Ok(v) => v,
            Err(e) => {
                last_err = Some(e);
                skipped += 1;
                continue;
            }
        };
        if raw_chunks.is_empty() {
            skipped += 1;
            continue;
        }
        let doc_id = format!(
            "{}-{}-{idx}",
            sanitize_slug(&display_name, "doc"),
            &compact[compact.len().saturating_sub(6)..]
        );
        if let Some(docs) = proj["docs"].as_array_mut() {
            docs.retain(|d| {
                let same = d["source"].as_str() == Some(source_path.as_str());
                if same {
                    if let Some(oid) = d["id"].as_str() {
                        drop_ids.insert(oid.to_owned());
                    }
                }
                !same
            });
            docs.push(json!({
                "id": doc_id,
                "name": display_name,
                "source": source_path,
                "kind": kind,
                "chunks": raw_chunks.len(),
                "mtime": mtime,
                "size": size,
                "indexedAt": iso
            }));
        }
        for (ci, (loc, text)) in raw_chunks.into_iter().enumerate() {
            let vec = embed_cpu(&format!("{display_name} {loc}\n{text}"));
            new_chunks.push(json!({
                "id": format!("{doc_id}:{ci}"),
                "docId": doc_id,
                "docName": display_name,
                "source": source_path,
                "location": loc,
                "text": text,
                "vec": vec
            }));
            added_chunks += 1;
        }
        indexed_docs += 1;
    }

    if indexed_docs == 0 && unchanged == 0 {
        return Err(last_err.unwrap_or_else(|| {
            "No readable text, Markdown, code, or PDF files found to index.".into()
        }));
    }
    let warning = dense::ingest(base, &mut new_chunks);
    let (total_chunks, index_bytes, tag) = if indexed_docs > 0 || !drop_ids.is_empty() {
        rewrite_index_filtered(base, kb_id, &drop_ids, &new_chunks)?
    } else {
        let (count, size) = index_stats(base, kb_id);
        (count, size, proj["dense"].clone())
    };
    proj["dense"] = tag;
    proj["totalChunks"] = json!(total_chunks);
    proj["indexBytes"] = json!(index_bytes);
    proj["updatedAt"] = json!(iso);
    let updated = proj.clone();
    save_projects(base, &projects)?;
    Ok(json!({
        "project": updated,
        "warning": warning,
        "indexedDocs": indexed_docs,
        "unchangedDocs": unchanged,
        "addedChunks": added_chunks,
        "totalChunks": total_chunks,
        "indexBytes": index_bytes,
        "elapsedMs": started.elapsed().as_millis(),
        "skipped": skipped
    }))
}

pub fn kb_ingest_path_in(base: &Path, kb_id: &str, raw_path: &str) -> Result<Value, String> {
    let target = Path::new(raw_path.trim().trim_matches('"'));
    if !target.exists() {
        return Err(format!("Path not found: {}", target.display()));
    }
    let mut files = Vec::new();
    if crate::boundary::skip(target){return Err("Select a regular file or folder".into())}
    collect_files(target, &mut files);
    if files.is_empty() {
        return Err("No supported files (PDF, Markdown, text, code) found at that path.".into());
    }
    let root_dir = if target.is_dir() { Some(target) } else { target.parent() };
    let mut payloads = Vec::new();
    for file in files {
        let Ok(meta) = fs::metadata(&file) else {
            continue;
        };
        let mtime = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map(|d| d.as_secs());
        let content = match check_size(&file_ext(&file), meta.len()) {
            Ok(()) => fs::read(&file).map(Ok),
            Err(e) => Ok(Err(e)),
        };
        if let Ok(bytes) = content {
            let display = root_dir
                .and_then(|r| file.strip_prefix(r).ok())
                .map(|p| p.display().to_string())
                .unwrap_or_else(|| file.file_name().unwrap_or_default().to_string_lossy().into_owned());
            payloads.push((display, file.display().to_string(), mtime, bytes));
        }
    }
    ingest_doc_records(base, kb_id, payloads)
}

pub fn kb_ingest_upload_in(
    base: &Path,
    kb_id: &str,
    name: &str,
    bytes: Vec<u8>,
) -> Result<Value, String> {
    ingest_doc_records(base, kb_id, vec![(name.to_owned(), name.to_owned(), None, Ok(bytes))])
}

pub fn kb_remove_doc_in(base: &Path, kb_id: &str, doc_id: &str) -> Result<Value, String> {
    if !valid_id(kb_id) {
        return Err("Invalid project id.".into());
    }
    let mut projects = kb_list_in(base);
    let proj = projects
        .iter_mut()
        .find(|p| p["id"] == kb_id)
        .ok_or("Project not found.")?;
    if let Some(docs) = proj["docs"].as_array_mut() {
        docs.retain(|d| d["id"] != doc_id);
    }
    let mut drop_ids = HashSet::new();
    drop_ids.insert(doc_id.to_owned());
    let (total_chunks, index_bytes, tag) = rewrite_index_filtered(base, kb_id, &drop_ids, &[])?;
    proj["dense"] = tag;
    proj["totalChunks"] = json!(total_chunks);
    proj["indexBytes"] = json!(index_bytes);
    let out = proj.clone();
    save_projects(base, &projects)?;
    Ok(out)
}

pub fn kb_search_in(
    base: &Path,
    kb_id: &str,
    query: &str,
    top_k: usize,
    min_score: f32,
) -> Result<Value, String> {
    if !valid_id(kb_id) {
        return Err("Invalid project id.".into());
    }
    let started = Instant::now();
    let q = query.trim();
    let path = index_path(base, kb_id);
    let index_bytes = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    if q.is_empty() || !path.is_file() {
        return Ok(json!({"hits": [], "latencyMs": 0, "chunkCount": 0, "indexBytes": index_bytes}));
    }
    let q_vec = embed_cpu(q);
    let q_tokens: HashSet<String> = tokenize(q).into_iter().map(|t| stem(&t).to_owned()).collect();
    let threshold = min_score.clamp(0.05, 0.95);

    // Stream line-by-line from JSONL to keep peak RAM tiny even on large codebases.
    let file = fs::File::open(&path).map_err(|e| e.to_string())?;
    let mut chunk_count = 0usize;
    let mut scored = Vec::new();
    let mut neural = Vec::new();
    let mut warning = None;
    let mut query_vector = match dense::Service::active(base).and_then(|service| {
        service
            .map(|mut s| {
                let v = s.request(&[q])?.remove(0);
                Ok((s.tag, v))
            })
            .transpose()
    }) {
        Ok(v) => v,
        Err(e) => {
            warning = Some(format!("{e} Using CPU search."));
            None
        }
    };
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        if line.trim().is_empty() {
            continue;
        }
        chunk_count += 1;
        let Ok(chunk) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let vec: Vec<f32> = chunk["vec"]
            .as_array()
            .map(|a| a.iter().filter_map(|n| n.as_f64().map(|f| f as f32)).collect())
            .unwrap_or_default();
        if vec.len() != DIM {
            continue;
        }
        let sem = cosine(&q_vec, &vec);
        let text_low = chunk["text"].as_str().unwrap_or("").to_ascii_lowercase();
        let name_low = chunk["docName"].as_str().unwrap_or("").to_ascii_lowercase();
        let hits = q_tokens
            .iter()
            .filter(|t| text_low.contains(t.as_str()) || name_low.contains(t.as_str()))
            .count();
        let lex = if q_tokens.is_empty() {
            0.0
        } else {
            hits as f32 / q_tokens.len() as f32
        };
        let score = sem * 0.72 + lex * 0.28;
        if score >= threshold {
            dense::rank(&mut scored, score, chunk_count, &chunk);
        }
        if let Some((tag, vector)) = &query_vector {
            match dense::similarity(&chunk, tag, vector) {
                Some(score) if score >= threshold => dense::rank(&mut neural, score, chunk_count, &chunk),
                Some(_) => (),
                None => {
                    // Never rank a partially embedded project as though coverage were complete.
                    neural.clear();
                    query_vector = None;
                    warning = Some("Using CPU search. Re-index project for the current embedding model and dimension.".into());
                }
            }
        }
    }
    let hybrid = query_vector.is_some();
    let scored = dense::fuse(scored, neural);
    let limit = top_k.clamp(1, 12);
    let hits: Vec<Value> = scored
        .into_iter()
        .take(limit)
        .enumerate()
        .map(|(i, (_, _, mut c))| {
            c["index"] = json!(i + 1);
            c
        })
        .collect();
    Ok(json!({
        "hits": hits,
        "hybrid": hybrid,
        "warning": warning,
        "latencyMs": started.elapsed().as_millis(),
        "chunkCount": chunk_count,
        "indexBytes": index_bytes
    }))
}

#[tauri::command]
pub async fn memory_list() -> Result<Vec<Value>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let _g = MEMORY_LOCK.lock().map_err(|e| e.to_string())?;
        Ok(memory_list_in(data()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn memory_save(items: Value) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _g = MEMORY_LOCK.lock().map_err(|e| e.to_string())?;
        memory_save_in(data(), &items)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn kb_list() -> Result<Vec<Value>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let _g = KB_LOCK.lock().map_err(|e| e.to_string())?;
        Ok(kb_list_in(data()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn kb_create(name: String, instructions: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _g = KB_LOCK.lock().map_err(|e| e.to_string())?;
        kb_create_in(data(), &name, &instructions)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn kb_update(id: String, name: String, instructions: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _g = KB_LOCK.lock().map_err(|e| e.to_string())?;
        kb_update_in(data(), &id, &name, &instructions)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn kb_delete(id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _g = KB_LOCK.lock().map_err(|e| e.to_string())?;
        kb_delete_in(data(), &id)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn kb_ingest_path(kb_id: String, path: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _g = KB_LOCK.lock().map_err(|e| e.to_string())?;
        kb_ingest_path_in(data(), &kb_id, &path)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn kb_ingest_upload(kb_id: String, name: String, bytes: Vec<u8>) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _g = KB_LOCK.lock().map_err(|e| e.to_string())?;
        kb_ingest_upload_in(data(), &kb_id, &name, bytes)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn kb_remove_doc(kb_id: String, doc_id: String) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let _g = KB_LOCK.lock().map_err(|e| e.to_string())?;
        kb_remove_doc_in(data(), &kb_id, &doc_id)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn kb_search(
    kb_id: String,
    query: String,
    top_k: Option<usize>,
    min_score: Option<f32>,
) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        // Open a stable snapshot. Writers replace the file atomically.
        kb_search_in(
            data(),
            &kb_id,
            &query,
            top_k.unwrap_or(5),
            min_score.unwrap_or(MIN_RELEVANCE),
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{write::ZlibEncoder, Compression};

    fn pdf(content: &[u8], copies: usize) -> Vec<u8> {
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::best());
        enc.write_all(content).unwrap();
        let stream = enc.finish().unwrap();
        let mut out = b"%PDF-1.4\n".to_vec();
        for _ in 0..copies {
            out.extend_from_slice(b"1 0 obj\n<< /Filter /FlateDecode >>\nstream\n");
            out.extend_from_slice(&stream);
            out.extend_from_slice(b"\nendstream\nendobj\n");
        }
        out
    }

    #[test]
    fn pdf_decompression_is_capped() {
        let page = |len: usize| [b"(".as_slice(), &vec![b'a'; len], b") Tj"].concat();
        let bomb = pdf(&page(MAX_DECOMPRESSED_BYTES), 1);
        assert!(bomb.len() < 64 * 1024);
        assert!(extract_pdf_text(&bomb).unwrap_err().contains("decompressed limit"));
        // An oversized stream is skipped without losing readable pages.
        let mixed = [bomb, pdf(b"(Readable page text) Tj", 1)].concat();
        let pages = extract_pdf_text(&mixed).unwrap();
        assert_eq!(pages, [("p.1".to_owned(), "Readable page text".to_owned())]);
        // Many streams below the limit cannot add up past it.
        let many = pdf(&page(6 * 1024 * 1024), 3);
        assert!(extract_pdf_text(&many).unwrap_err().contains("text exceeds"));
    }

    #[test]
    fn oversized_files_are_skipped_before_reading() {
        let dir = std::env::temp_dir().join(format!("pumice-kb-size-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("repo")).unwrap();
        let id = kb_create_in(&dir, "Sizes", "").unwrap()["id"].as_str().unwrap().to_owned();
        for (name, len) in [("big.pdf", MAX_FILE_BYTES), ("big.txt", MAX_TEXT_BYTES)] {
            let file = fs::File::create(dir.join("repo").join(name)).unwrap();
            file.set_len(len as u64 + 1).unwrap();
        }
        let ingest = |path: PathBuf| kb_ingest_path_in(&dir, &id, path.to_str().unwrap());
        assert!(ingest(dir.join("repo/big.pdf")).unwrap_err().contains("10 MiB"));
        assert!(ingest(dir.join("repo/big.txt")).unwrap_err().contains("512 KiB"));
        fs::write(dir.join("repo/ok.txt"), "Small readable note").unwrap();
        let res = ingest(dir.join("repo")).unwrap();
        assert_eq!(res["indexedDocs"], 1);
        assert_eq!(res["skipped"], 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn cpu_embeddings_incremental_jsonl_and_pdf_variants() {
        let dir = std::env::temp_dir().join(format!("pumice-kb-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("repo")).unwrap();

        memory_save_in(&dir, &json!([{"id":"m1","title":"GPU","content":"Test device","enabled":true}])).unwrap();
        assert_eq!(memory_list_in(&dir).len(), 1);

        let proj = kb_create_in(&dir, "Basalt Core", "Keep VRAM low.").unwrap();
        let pid = proj["id"].as_str().unwrap();

        fs::write(
            dir.join("repo/architecture.md"),
            "# Caching\nBasalt uses session_id for KV cache reuse across turns.\n# Compaction\nPOST /v1/trim releases parked memory.\n",
        )
        .unwrap();
        fs::write(
            dir.join("repo/engine.rs"),
            "fn unload_vram() {\n  // Release GPU memory cleanly on port 8080\n}\n",
        )
        .unwrap();

        // 1. Compressed FlateDecode PDF
        let mut enc = ZlibEncoder::new(Vec::new(), Compression::default());
        enc.write_all(b"BT /F1 12 Tf (Strata launch profile runs on port 8080) Tj ET").unwrap();
        let compressed = enc.finish().unwrap();
        let mut pdf = b"%PDF-1.4\n1 0 obj\n<< /Filter /FlateDecode >>\nstream\n".to_vec();
        pdf.extend_from_slice(&compressed);
        pdf.extend_from_slice(b"\nendstream\nendobj\n%%EOF");
        fs::write(dir.join("repo/guide.pdf"), &pdf).unwrap();

        // 2. Multi-column PDF with Td positioning operators
        let multicol = b"%PDF-1.4\n1 0 obj\nstream\nBT /F1 10 Tf 50 700 Td (Column one alpha notes) Tj 300 0 Td (Column two beta notes) Tj ET\nendstream\nendobj\n%%EOF";
        let mc_pages = extract_pdf_text(multicol).unwrap();
        assert!(mc_pages[0].1.contains("Column one alpha notes"));
        assert!(mc_pages[0].1.contains("Column two beta notes"));

        // 3. Scanned image-only PDF returns explicit OCR error
        let scanned = b"%PDF-1.4\n1 0 obj\n<< /Type /XObject /Subtype /Image /Width 100 /Height 100 >>\nstream\n\x00\xFF\x00\nendstream\nendobj\n%%EOF";
        let scan_err = extract_pdf_text(scanned).unwrap_err();
        assert!(scan_err.contains("Scanned/image-only PDF"));

        // First ingest indexes all 3 docs
        let first = kb_ingest_path_in(&dir, pid, dir.join("repo").to_str().unwrap()).unwrap();
        assert_eq!(first["indexedDocs"], 3);
        assert_eq!(first["unchangedDocs"], 0);
        assert!(first["indexBytes"].as_u64().unwrap() > 0);

        // Incremental re-ingest skips unchanged files via mtime + size
        let second = kb_ingest_path_in(&dir, pid, dir.join("repo").to_str().unwrap()).unwrap();
        assert_eq!(second["indexedDocs"], 0);
        assert_eq!(second["unchangedDocs"], 3);

        // Semantic search returns hits + latency + stats, filters irrelevant noise
        let res = kb_search_in(&dir, pid, "KV cache session_id reuse", 3, MIN_RELEVANCE).unwrap();
        assert_eq!(res["hits"][0]["docName"], "architecture.md");
        assert!(res["chunkCount"].as_u64().unwrap() >= 3);
        let noise = kb_search_in(&dir, pid, "banana smoothie recipe", 3, MIN_RELEVANCE).unwrap();
        assert_eq!(noise["hits"].as_array().unwrap().len(), 0);

        let pdf_res = kb_search_in(&dir, pid, "Strata launch profile", 3, MIN_RELEVANCE).unwrap();
        assert_eq!(pdf_res["hits"][0]["docName"], "guide.pdf");

        let doc_id = first["project"]["docs"][0]["id"].as_str().unwrap().to_owned();
        let after = kb_remove_doc_in(&dir, pid, &doc_id).unwrap();
        assert_eq!(after["docs"].as_array().unwrap().len(), 2);
        kb_delete_in(&dir, pid).unwrap();
        assert!(kb_list_in(&dir).is_empty());

        fs::remove_dir_all(dir).unwrap();
    }
}
