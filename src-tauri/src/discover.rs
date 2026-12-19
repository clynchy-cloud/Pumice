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
const CANCELLED: &str = "Cancelled. Partial downloads can be resumed.";

// One interactive operation at a time. Dropping its future closes the HTTP body.
struct Activity {
    current: Option<(String, oneshot::Sender<()>)>,
    early_cancel: Option<String>,
}
static ACTIVE: Mutex<Activity> = Mutex::new(Activity {
    current: None,
    early_cancel: None,
});
static FILES: Mutex<Vec<ModelFile>> = Mutex::new(Vec::new());

async fn run<T>(id: String, task: impl std::future::Future<Output = Result<T>>) -> Result<T> {
    let (tx, rx) = oneshot::channel();
    {
        let mut slot = ACTIVE.lock().unwrap();
        // A close command can arrive before the async command gets its first poll.
        if slot.early_cancel.as_ref() == Some(&id) {
            slot.early_cancel.take();
            return Err(CANCELLED.into());
        }
        if slot.current.is_some() {
            return Err("Discover is busy.".into());
        }
        slot.current = Some((id.clone(), tx));
    }
    let result = tokio::select! {biased; _=rx=>Err(CANCELLED.into()), r=task=>r};
    let mut slot = ACTIVE.lock().unwrap();
    if slot.current.as_ref().is_some_and(|(key, _)| *key == id) {
        slot.current.take();
    }
    result
}
#[tauri::command]
pub fn discover_cancel(id: String) {
    let mut slot = ACTIVE.lock().unwrap();
    if slot.current.as_ref().is_some_and(|(key, _)| *key == id) {
        let (_, tx) = slot.current.take().unwrap();
        let _ = tx.send(());
    } else {
        slot.early_cancel = Some(id);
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
fn check_url(url: &Url) -> Result<()> {
    tools::validate_public_url(url.as_str())?;
    let host = url.host_str().unwrap_or_default();
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !(host == "huggingface.co"
            || host.ends_with(".huggingface.co")
            || host.ends_with(".hf.co"))
    {
        return Err("Blocked unexpected Hugging Face destination.".into());
    }
    Ok(())
}
async fn client(url: &Url) -> Result<Client> {
    let builder = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(35))
        .user_agent("Pumice/Discover");
    #[cfg(test)]
    if url.scheme() == "http" && url.host_str() == Some("127.0.0.1") {
        return builder.build().map_err(err);
    }
    check_url(url)?;
    let host = url.host_str().unwrap();
    let addresses: Vec<_> = tokio::net::lookup_host((host, 443))
        .await
        .map_err(err)?
        .filter(|a| public(a.ip()))
        .collect();
    if addresses.is_empty() {
        return Err("No public Hub address found.".into());
    }
    builder
        .resolve_to_addrs(host, &addresses)
        .build()
        .map_err(err)
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}
async fn request(mut url: Url, start: u64) -> Result<Response> {
    for _ in 0..6 {
        let mut req = client(&url)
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
            return Err(format!("Hugging Face returned HTTP {}.", response.status()));
        }
        return Ok(response);
    }
    Err("Too many Hub redirects.".into())
}
async fn metadata(url: Url) -> Result<Value> {
    tokio::time::timeout(Duration::from_secs(15), async {
        let mut response = request(url, 0).await?;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|e| err(e.without_url()))? {
            if bytes.len() + chunk.len() > LIMIT {
                return Err("Hub metadata exceeds 4 MiB.".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&bytes).map_err(err)
    })
    .await
    .map_err(|_| "Hub lookup timed out.")?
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
async fn search(hub: &str, query: &str, sort: &str) -> Result<Value> {
    if query.trim().is_empty() || query.len() > 200 {
        return Err("Enter a model name (up to 200 bytes).".into());
    }
    if !matches!(sort, "downloads" | "lastModified" | "likes") {
        return Err("Unknown sort.".into());
    }
    let mut url = Url::parse(&format!("{hub}/api/models")).map_err(err)?;
    url.query_pairs_mut()
        .append_pair("search", query.trim())
        .append_pair("filter", "gguf")
        .append_pair("sort", sort)
        .append_pair("limit", "20");
    let data = metadata(url).await?;
    let rows = data.as_array().ok_or("Unexpected Hub search response.")?;
    let results = rows
        .iter()
        .filter_map(|r| {
            let id = r["id"].as_str().or(r["modelId"].as_str())?;
            if !repo_ok(id) || r["private"] == true {
                return None;
            }
            Some(json!({
                "id":id,
                "downloads":r["downloads"].as_u64().unwrap_or(0),
                "likes":r["likes"].as_u64().unwrap_or(0),
                "updated":r["lastModified"].as_str(),
                "author":r["author"].as_str().unwrap_or_else(||id.split('/').next().unwrap())
            }))
        })
        .take(20)
        .collect();
    Ok(Value::Array(results))
}
#[tauri::command]
pub async fn discover_search(id: String, query: String, sort: String) -> Result<Value> {
    run(id, search(HUB, &query, &sort)).await
}

fn quant(path: &str) -> String {
    let upper = path.to_ascii_uppercase();
    for part in upper.split(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        let fields: Vec<_> = part.split('_').collect();
        for (i, s) in fields.iter().enumerate() {
            if matches!(*s, "BF16" | "F16" | "FP16" | "F32" | "FP32" | "MXFP4") {
                return s.to_string();
            }
            if s.strip_prefix("IQ")
                .or_else(|| s.strip_prefix("TQ"))
                .or_else(|| s.strip_prefix('Q'))
                .is_some_and(|v| matches!(v, "1" | "2" | "3" | "4" | "5" | "6" | "8"))
            {
                return fields[i..]
                    .iter()
                    .take_while(|p| {
                        **p == *s
                            || matches!(
                                **p,
                                "K" | "S" | "M" | "L" | "XS" | "XXS" | "XL" | "NL" | "0" | "1"
                            )
                    })
                    .copied()
                    .collect::<Vec<_>>()
                    .join("_");
            }
        }
    }
    "Other".into()
}
fn fit(size: u64, (gpu, ram): (u64, u64)) -> &'static str {
    if size <= gpu {
        "Fits VRAM"
    } else if ram == 0 {
        "Unknown"
    } else if size <= gpu.saturating_add(ram) {
        "Hybrid VRAM + RAM"
    } else {
        "Too large"
    }
}
fn hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub(crate) fn safe_name(path: &str) -> Result<&str> {
    for p in path.split('/') {
        let stem = p.split('.').next().unwrap().trim().to_ascii_uppercase();
        if p.is_empty()
            || p.starts_with('.')
            || p.ends_with([' ', '.'])
            || p.len() > 240
            || p.contains(['\\', ':', '*', '?', '<', '>', '"', '|'])
            || p.chars().any(char::is_control)
            || matches!(
                stem.as_str(),
                "NUL" | "CON" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
            )
            || ["COM", "LPT"].iter().any(|s| {
                stem.strip_prefix(s).is_some_and(|n| {
                    n.len() == 1 && n.as_bytes()[0].is_ascii_digit() || matches!(n, "¹" | "²" | "³")
                })
            })
        {
            return Err("Unsafe model filename.".into());
        }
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
    if name.to_ascii_lowercase().ends_with(".gguf") {
        if let Some(root) = connection::path("gguf") {
            return Some(root);
        }
    }
    connection::path("models")
}

// Only a known Hub URL can identify a hashed partial. Never glob the models folder.
pub(crate) fn known_parts(name: &str, size: u64) -> Vec<String> {
    FILES
        .lock()
        .unwrap()
        .iter()
        .filter(|f| f.size == size && safe_name(&f.path) == Ok(name))
        .map(|f| format!(".pumice-{}.part", f.key()))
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
    out.sort_by_key(|f| f.size);
    Ok(out)
}
#[tauri::command]
pub async fn discover_files(id: String, repo: String) -> Result<Value> {
    run(id, async {
        let available = files(HUB, &repo).await?;
        #[cfg(windows)]
        let capacity = crate::engine::capacity();
        #[cfg(not(windows))]
        let capacity = (0, 0);
        let gguf_configured=connection::path("gguf").is_some();
        let rows: Vec<_> = available
            .iter()
            .map(|f| {
                let installed = cfg!(windows) && f.folder().is_some_and(|root| {
                    safe_name(&f.path).ok().and_then(|name|destination(&root,name).ok())
                        .and_then(|p|fs::metadata(p).ok()).is_some_and(|m|m.is_file()&&m.len()==f.size)
                });
                json!({"installed":installed,"key":f.key(),"path":f.path,"size":f.size,"quant":quant(&f.path),
            "url":f.url.as_str(),"sha":f.sha,"fit":fit(f.size,capacity),"folder":f.folder(),"fallback":!gguf_configured&&f.path.to_ascii_lowercase().ends_with(".gguf")})
            })
            .collect();
        *FILES.lock().unwrap() = available;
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
    let temp = format!(".pumice-{}.part", file.key());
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
            tokio::time::timeout(Duration::from_secs(45), request(file.url.clone(), start))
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
#[tauri::command]
pub async fn discover_download(id: String, key: String, channel: Channel<Value>) -> Result<Value> {
    let file = FILES
        .lock()
        .unwrap()
        .iter()
        .find(|f| f.key() == key)
        .cloned()
        .ok_or("Refresh the repository first.")?;
    let root = file
        .folder()
        .ok_or("Set the matching models folder under Settings > Engine > Advanced paths.")?;
    let _guard = crate::uninstall::MUTATION
        .try_lock()
        .map_err(|_| "A model file is being changed.")?;
    run(id, download(&file, &root, |p| channel.send(p).map_err(err))).await
}

#[cfg(test)]
mod tests {
    use super::*;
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
        dir.0.join(format!(".pumice-{}.part", file.key()))
    }
    #[tokio::test]
    async fn hub_metadata() {
        let host = mock(|request, mut socket| {
            assert!(request.starts_with(
                "GET /api/models?search=test+%26+name&filter=gguf&sort=downloads&limit=20 "
            ));
            write!(
                socket,
                "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{}",
                json!([{"id":"a/b","downloads":543},{"id":"../outside"}])
            )
            .unwrap();
        });
        let list = search(&host, "test & name", "downloads").await.unwrap();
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
        assert_eq!(rows[1].size, 789);
        assert_eq!(rows[1].sha, Some("b".repeat(64)));
        assert!(rows[1]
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
            let list = search(HUB, "Qwen2.5-0.5B-Instruct-GGUF", sort)
                .await
                .unwrap();
            assert!(!list.as_array().unwrap().is_empty());
        }
        let rows = files(HUB, "Qwen/Qwen2.5-0.5B-Instruct-GGUF").await.unwrap();
        assert!(rows.iter().any(|f| f.size > 0 && f.sha.is_some()));
    }

    #[test]
    fn tags_and_fit() {
        for q in ["IQ3_XXS", "IQ4_XS", "Q4_K_M", "Q8_0", "Q5_K_S", "F16"] {
            assert_eq!(
                quant(&format!("model-{}-00001-of-00003.gguf", q.to_lowercase())),
                q
            )
        }
        assert_eq!(fit(12, (12, 32)), "Fits VRAM");
        assert_eq!(fit(44, (12, 32)), "Hybrid VRAM + RAM");
        assert_eq!(fit(45, (12, 32)), "Too large");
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
            assert!(check_url(&Url::parse(bad).unwrap()).is_err());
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
