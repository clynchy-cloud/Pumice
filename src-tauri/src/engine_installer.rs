// Downloads inference engines from their own GitHub Releases. Nothing is bundled or mirrored.
use crate::{adapters::Kind, boundary, connection, discover, engine, workspace};
use discover::GITHUB;
use reqwest::Url;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::ipc::Channel;

type Result<T> = std::result::Result<T, String>;

pub struct Spec {
    id: &'static str,
    repo: &'static str,
    // The connection setting that holds the program's path, and where an archive keeps that program.
    key: &'static str,
    exe: &'static str,
    kind: Kind,
    variants: &'static [&'static str],
}
static ENGINES: [Spec; 5] = [
    Spec {
        id: "llama.cpp",
        repo: "ggml-org/llama.cpp",
        key: "llamaBinary",
        exe: "llama-server.exe",
        kind: Kind::Llama,
        variants: &["cuda", "vulkan", "rocm", "cpu"],
    },
    Spec {
        id: "basalt",
        repo: "jesdga95/basalt",
        key: "basalt",
        exe: "bin/basalt.exe",
        kind: Kind::Basalt,
        variants: &["cuda"],
    },
    Spec {
        id: "basalt-ada",
        repo: "KurrynDev13/Basalt-Ada",
        key: "basalt",
        exe: "bin/basalt.exe",
        kind: Kind::Basalt,
        variants: &["cuda"],
    },
    Spec {
        id: "basalt-ampere",
        repo: "dunkman/Basalt-Ampere",
        key: "basalt",
        exe: "bin/basalt.exe",
        kind: Kind::Basalt,
        variants: &["cuda"],
    },
    // Strata's Windows archives hold engine parts for single models. Only its installer is complete.
    Spec {
        id: "strata",
        repo: "Niko1221/Strata",
        key: "strata",
        exe: "control/bin/strata.cmd",
        kind: Kind::Strata,
        variants: &["setup"],
    },
];
impl Spec {
    // Built piece by piece, so cmd.exe and the settings page see backslashes.
    fn program(&self, dir: &Path) -> PathBuf {
        self.exe.split('/').fold(dir.to_path_buf(), |path, part| path.join(part))
    }
    // Newer llama.cpp builds may ship only llama.exe, which does the same job as "llama.exe serve".
    fn names(&self) -> impl Iterator<Item = &'static str> {
        let name = self.exe.rsplit('/').next().unwrap_or(self.exe);
        std::iter::once(name).chain((self.kind == Kind::Llama).then_some("llama.exe"))
    }
    fn installed(&self, dir: &Path) -> PathBuf {
        let usual = self.program(dir);
        let found = self.names().map(|name| usual.with_file_name(name)).find(|p| p.is_file());
        found.unwrap_or(usual)
    }
}
fn spec(id: &str) -> Result<&'static Spec> {
    ENGINES.iter().find(|s| s.id == id).ok_or_else(|| "Unknown engine.".into())
}
fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

// The page looks for the first words, and offers to install llama.cpp instead of showing an error.
pub const NO_LLAMA: &str = "llama.cpp is needed to run GGUF models. Install it in Settings › Engine.";
pub fn llama() -> Result<PathBuf> {
    resolve_llama(connection::path("llamaBinary"), &engines(), std::env::var_os("PATH"))
}
// The user's own copy, then the one Pumice installed, then one on PATH.
fn resolve_llama(custom: Option<PathBuf>, root: &Path, search: Option<std::ffi::OsString>) -> Result<PathBuf> {
    let spec = spec("llama.cpp")?;
    if let Some(path) = custom {
        if path.is_file() {
            return Ok(path);
        }
        // A missing copy of the user's own is never swapped for another without asking.
        if !path.starts_with(root.join(spec.id)) {
            return Err(format!("Pumice cannot find llama.cpp at {}. Reconnect that drive, or choose another copy in Settings › Engine.", path.display()));
        }
    }
    managed(root, spec).map(|(exe, _)| exe).or_else(|| on_path(spec, search)).ok_or_else(|| NO_LLAMA.into())
}
pub fn llama_args(exe: &Path) -> &'static [&'static str] {
    if exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("llama.exe")) { &["serve"] } else { &[] }
}

// --- Hardware
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Vendor {
    Nvidia,
    Amd,
    Intel,
    Unknown,
}
#[derive(Clone, Debug)]
pub struct Gpu {
    pub vendor: Vendor,
    pub name: String,
    pub vram: u64,
    // NVIDIA only: the chip's compute capability, and the newest CUDA major version the driver runs.
    pub compute: Option<(i32, i32)>,
    pub cuda: i32,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Generation {
    Blackwell,
    Ada,
    // RTX 30 series and RTX A-series workstation cards.
    Ampere,
    // RTX 20 series and GTX 16.
    Rtx,
    Older,
}
fn generation(gpu: &Gpu) -> Generation {
    if let Some(compute) = gpu.compute {
        return match compute {
            (12, _) => Generation::Blackwell,
            (8, 9) => Generation::Ada,
            (8, 6) => Generation::Ampere,
            c if c >= (7, 5) => Generation::Rtx,
            _ => Generation::Older,
        };
    }
    let name = gpu.name.to_ascii_uppercase();
    let series = name.split_once("RTX ").and_then(|(_, rest)| {
        // "RTX A4000" is Ampere. "RTX 4000 Ada" has no letter in front.
        if rest.strip_prefix('A').is_some_and(|r| r.starts_with(|c: char| c.is_ascii_digit())) {
            return Some("30".to_owned());
        }
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        (digits.len() == 4).then(|| digits[..2].to_owned())
    });
    match series.as_deref() {
        Some("50") => Generation::Blackwell,
        Some("40") => Generation::Ada,
        // The Quadro RTX 3000 is a generation older than its number suggests.
        Some("30") if !name.contains("QUADRO") => Generation::Ampere,
        Some("20" | "30") => Generation::Rtx,
        _ => Generation::Older,
    }
}
// The newest CUDA build this card and driver can run. CUDA 13 dropped chips before compute 7.5.
fn cuda_limit(gpu: &Gpu) -> i32 {
    if generation(gpu) == Generation::Older { gpu.cuda.min(12) } else { gpu.cuda }
}
// The llama.cpp build to install, and the other engines worth a look on this card.
fn recommend(gpu: &Gpu) -> (&'static str, &'static [&'static str]) {
    use Generation::*;
    match gpu.vendor {
        Vendor::Nvidia => {
            let age = generation(gpu);
            // RTX 50 cards need CUDA 12.8 or newer, and the 12.x build is older than that.
            let needs = if age == Blackwell { 13 } else { 12 };
            let build = if age != Older && gpu.cuda >= needs { "cuda" } else { "vulkan" };
            let others: &[_] = match age {
                Blackwell => &["basalt"],
                Ada => &["basalt-ada"],
                Ampere => &["basalt-ampere"],
                Rtx => &["strata"],
                Older => &[],
            };
            (build, others)
        }
        Vendor::Amd => ("vulkan", &["strata"]),
        // Integrated Intel graphics gain little and their drivers vary.
        Vendor::Intel if gpu.name.to_ascii_lowercase().contains("arc") => ("vulkan", &["strata"]),
        _ => ("cpu", &[]),
    }
}
// Whether an engine suits this card: "yes", "maybe" or "no".
fn suits(id: &str, gpu: &Gpu) -> &'static str {
    let nvidia = gpu.vendor == Vendor::Nvidia;
    let good = match id {
        "basalt" => nvidia && generation(gpu) == Generation::Blackwell,
        "basalt-ada" => nvidia && generation(gpu) == Generation::Ada,
        "basalt-ampere" => nvidia && generation(gpu) == Generation::Ampere,
        "strata" if nvidia => generation(gpu) != Generation::Older,
        "strata" => return if gpu.vendor == Vendor::Unknown { "no" } else { "maybe" },
        _ => true,
    };
    if good { "yes" } else { "no" }
}
pub fn gpu() -> &'static Gpu {
    static FOUND: OnceLock<Gpu> = OnceLock::new();
    FOUND.get_or_init(|| {
        engine::graphics().unwrap_or(Gpu {
            vendor: Vendor::Unknown,
            name: String::new(),
            vram: 0,
            compute: None,
            cuda: 0,
        })
    })
}

// --- Releases
#[derive(Clone, Debug)]
pub(crate) struct Asset {
    pub(crate) name: String,
    pub(crate) size: u64,
    pub(crate) url: String,
    pub(crate) sha: Option<String>,
}
#[derive(Clone)]
struct Release {
    version: String,
    assets: Vec<Asset>,
}
fn sha(text: &str) -> Option<String> {
    let text = text.strip_prefix("sha256:").unwrap_or(text).to_ascii_lowercase();
    (text.len() == 64 && text.bytes().all(|b| b.is_ascii_hexdigit())).then_some(text)
}
fn parse_release(repo: &str, data: &Value) -> Result<Release> {
    let home = format!("https://github.com/{repo}/releases/download/");
    let plain = |s: &str| {
        !s.is_empty() && !s.starts_with('.') && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    let version = data["tag_name"].as_str().filter(|t| plain(t)).ok_or("GitHub sent no release.")?;
    let assets = data["assets"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| {
            let (name, url) = (a["name"].as_str()?, a["browser_download_url"].as_str()?);
            // Only files served from the pinned repository are ever downloaded.
            (plain(name) && url.starts_with(&home)).then(|| Asset {
                name: name.into(),
                size: a["size"].as_u64().unwrap_or(0),
                url: url.into(),
                sha: a["digest"].as_str().and_then(sha),
            })
        })
        .filter(|a| a.size > 0)
        .collect();
    Ok(Release { version: version.into(), assets })
}
// "llama-b1-bin-win-cuda-13.5-x64.zip" is ("13.5", (13, 5)).
fn cuda_version(name: &str) -> Option<(&str, (i32, i32))> {
    let text = name.strip_prefix("llama-")?.split_once("-bin-win-cuda-")?.1.strip_suffix("-x64.zip")?;
    let (major, minor) = text.split_once('.')?;
    Some((text, (major.parse().ok()?, minor.parse().ok()?)))
}
// The files one build needs. CUDA builds of llama.cpp also need NVIDIA's runtime of the same version.
fn pick<'a>(id: &str, variant: &str, assets: &'a [Asset], cuda: i32) -> Option<Vec<&'a Asset>> {
    let find = |start: &str, end: &str| {
        assets.iter().find(|a| a.name.starts_with(start) && a.name.ends_with(end))
    };
    match (id, variant) {
        ("llama.cpp", "cuda") => assets
            .iter()
            .filter_map(|a| {
                let (text, version) = cuda_version(&a.name)?;
                let runtime = find("cudart-llama-", &format!("bin-win-cuda-{text}-x64.zip"))?;
                (version.0 <= cuda).then_some((version, vec![a, runtime]))
            })
            .max_by_key(|(version, _)| *version)
            .map(|(_, files)| files),
        ("llama.cpp", "vulkan" | "cpu") => {
            find("llama-", &format!("-bin-win-{variant}-x64.zip")).map(|a| vec![a])
        }
        // "llama-b1-bin-win-rocm-10.0-x64.zip": the ROCm version is part of the name.
        ("llama.cpp", "rocm") => assets
            .iter()
            .find(|a| a.name.starts_with("llama-") && a.name.contains("-bin-win-rocm-") && a.name.ends_with("-x64.zip"))
            .map(|a| vec![a]),
        ("basalt" | "basalt-ada" | "basalt-ampere", _) => find("basalt-v", "-windows-x64.zip").map(|a| vec![a]),
        ("strata", _) => find("Strata-", "-windows-x64-setup.exe").map(|a| vec![a]),
        _ => None,
    }
}
fn nightly(text: &str) -> Option<&str> {
    let tag = text.trim();
    let digits = tag.strip_prefix('b')?;
    (digits.len() < 10 && !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit())).then_some(tag)
}
// Plain words for the failures a new user is likely to meet.
fn explain(e: String) -> String {
    if e.contains("HTTP 403") || e.contains("HTTP 429") {
        "GitHub is limiting requests from your connection. Try again in about an hour, or download it from the GitHub page.".into()
    } else if ["error sending request", "timed out", "os error 11001", "os error 11002", "os error 11004"].iter().any(|s| e.contains(s)) {
        "Could not reach GitHub. Check your internet connection and try again.".into()
    } else {
        e
    }
}
async fn text(url: &str) -> Result<Vec<u8>> {
    discover::fetch(&GITHUB, Url::parse(url).map_err(err)?).await.map_err(explain)
}
async fn release(spec: &Spec) -> Result<Release> {
    static SEEN: Mutex<Option<HashMap<&str, (Instant, Release)>>> = Mutex::new(None);
    // GitHub allows 60 requests an hour without an account, so answers are kept for a while.
    if let Some((at, found)) = SEEN.lock().unwrap().get_or_insert_default().get(spec.id) {
        if at.elapsed() < Duration::from_secs(600) {
            return Ok(found.clone());
        }
    }
    let api = format!("https://api.github.com/repos/{}/releases", spec.repo);
    let load = async |path: &str| {
        let bytes = text(&format!("{api}/{path}")).await?;
        parse_release(spec.repo, &serde_json::from_slice(&bytes).map_err(err)?)
    };
    let mut found = load("latest").await?;
    // llama.cpp's stable release names the build that has the Windows files.
    if let Some(pointer) = found.assets.iter().find(|a| a.name == "nightly-tag.txt") {
        let bytes = text(&pointer.url).await?;
        let tag = std::str::from_utf8(&bytes).ok().and_then(nightly).ok_or("Unexpected llama.cpp release.")?;
        found.assets = load(&format!("tags/{tag}")).await?.assets;
    }
    SEEN.lock().unwrap().get_or_insert_default().insert(spec.id, (Instant::now(), found.clone()));
    Ok(found)
}
const NO_BUILD: &str = "This release has no Windows build that Pumice recognizes. Open the GitHub page to install it by hand.";
#[tauri::command]
pub async fn engine_release(engine: String) -> Result<Value> {
    let spec = spec(&engine)?;
    let found = release(spec).await?;
    let (limit, vendor) = tauri::async_runtime::spawn_blocking(|| (cuda_limit(gpu()), gpu().vendor)).await.map_err(err)?;
    let variants: Vec<_> = spec
        .variants
        .iter()
        // ROCm is AMD's own platform, so only AMD cards are offered it.
        .filter(|v| **v != "rocm" || vendor == Vendor::Amd)
        .filter_map(|v| {
            let files = pick(spec.id, v, &found.assets, limit)?;
            Some(json!({"id":v,"size":files.iter().map(|f|f.size).sum::<u64>(),
                "files":files.iter().map(|f|&f.name).collect::<Vec<_>>()}))
        })
        .collect();
    if variants.is_empty() {
        return Err(NO_BUILD.into());
    }
    Ok(json!({"version":found.version,"variants":variants}))
}

// --- What is on this PC
fn engines() -> PathBuf {
    crate::data().join("engines")
}
const MANIFEST: &str = "pumice-engine.json";
fn managed(root: &Path, spec: &Spec) -> Option<(PathBuf, Value)> {
    let dir = root.join(spec.id);
    let exe = spec.installed(&dir);
    let manifest = crate::read_json(&dir.join(MANIFEST))?;
    exe.is_file().then_some((exe, manifest))
}
// Every Basalt edition is called basalt.exe, so the folder name tells them apart. The last match wins.
fn edition(path: &Path) -> &'static str {
    let path = path.to_string_lossy().to_ascii_lowercase();
    match (path.rfind("-ada"), path.rfind("-ampere")) {
        (None, None) => "basalt",
        (ada, ampere) if ada > ampere => "basalt-ada",
        _ => "basalt-ampere",
    }
}
// The name shown beside .basalt models: the edition that will load them.
pub fn basalt_label() -> &'static str {
    match connection::path("basalt").as_deref().map(edition) {
        Some("basalt-ada") => "Basalt-Ada",
        Some("basalt-ampere") => "Basalt-Ampere",
        _ => "Basalt",
    }
}
fn configured(spec: &Spec) -> Option<PathBuf> {
    let path = connection::path(spec.key)?;
    (spec.kind != Kind::Basalt || edition(&path) == spec.id).then_some(path)
}
// A copy the user installed: the configured one, one on PATH, or Strata's own install.
fn detected(spec: &Spec) -> Option<(PathBuf, Option<String>)> {
    let own = configured(spec).filter(|p| p.is_file() && !p.starts_with(engines()));
    if spec.kind == Kind::Strata {
        let app = engine::uninstall_entry("Strata")
            .map(|(folder, version)| (spec.program(&folder), version))
            .filter(|(exe, _)| exe.is_file());
        return match own {
            // The app and its terminal update together only when they share a folder.
            Some(path) => Some((path.clone(), app.filter(|(exe, _)| *exe == path).and_then(|(_, v)| v))),
            None => app,
        };
    }
    own.or_else(|| on_path(spec, std::env::var_os("PATH"))).map(|path| (path, None))
}
fn on_path(spec: &Spec, search: Option<std::ffi::OsString>) -> Option<PathBuf> {
    let search = search?;
    spec.names().find_map(|name| {
        std::env::split_paths(&search)
            .map(|dir| dir.join(name))
            .find(|p| p.is_absolute() && p.is_file() && (spec.kind != Kind::Basalt || edition(p) == spec.id))
    })
}
fn describe(spec: &Spec) -> Value {
    let current = configured(spec);
    let copy = managed(&engines(), spec);
    let other = detected(spec);
    let state = if copy.is_some() { "managed" } else if other.is_some() { "detected" } else { "none" };
    let (exe, version, variant) = match (&copy, &other) {
        (Some((exe, m)), _) => (Some(exe.clone()), m["version"].as_str().map(String::from), m["variant"].as_str()),
        (None, Some((exe, v))) => (Some(exe.clone()), v.clone(), None),
        _ => (None, None, None),
    };
    // With no path set, GGUF models load with the copy found here.
    let found = spec.kind == Kind::Llama && current.is_none() && crate::adapters::endpoint().is_none();
    json!({"id":spec.id,"repo":spec.repo,"state":state,"version":version,"variant":variant,"path":exe,
        "active":exe.is_some()&&(found||exe==current),"configured":current,"suits":suits(spec.id,gpu())})
}
#[tauri::command]
pub async fn engine_catalog() -> Result<Value> {
    tauri::async_runtime::spawn_blocking(|| {
        let list: Vec<_> = ENGINES.iter().map(describe).collect();
        let gpu = gpu();
        let (variant, others) = recommend(gpu);
        // A path that no longer exists still means the user has set an engine up.
        let ready = list.iter().any(|e| e["state"] != "none" || !e["configured"].is_null());
        // An NVIDIA card that could run CUDA, if its driver were newer.
        let old_driver = gpu.vendor == Vendor::Nvidia && generation(gpu) != Generation::Older && variant != "cuda";
        json!({"gpu":{"vendor":format!("{:?}",gpu.vendor),"name":gpu.name,"vram":gpu.vram},
            "variant":variant,"others":others,"oldDriver":old_driver,"ready":ready,"engines":list})
    })
    .await
    .map_err(err)
}

// --- Installing
static BUSY: AtomicBool = AtomicBool::new(false);
struct Busy;
impl Busy {
    fn take() -> Result<Self> {
        if BUSY.swap(true, Ordering::SeqCst) {
            return Err("Another engine is still being installed or removed.".into());
        }
        Ok(Self)
    }
}
impl Drop for Busy {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}
// Everything before the final swap happens in here, and goes away however the install ends.
struct Staging {
    dir: PathBuf,
    _busy: Option<Busy>,
}
impl Staging {
    fn new(root: &Path, id: &str, busy: Option<Busy>) -> Result<Self> {
        fs::create_dir_all(root).map_err(err)?;
        if boundary::skip(root) {
            return Err("The engines folder is a link. Replace it with a regular folder.".into());
        }
        let dir = root.join(format!("{id}.tmp"));
        remove(&dir)?;
        fs::create_dir(&dir).map_err(err)?;
        Ok(Self { dir, _busy: busy })
    }
}
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = remove(&self.dir);
    }
}
// Windows and antivirus tools can hold a program for a moment after it ends.
fn patient(mut action: impl FnMut() -> std::io::Result<()>) -> Result<()> {
    for _ in 0..20 {
        if action().is_ok() {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(150));
    }
    action().map_err(err)
}
fn remove(dir: &Path) -> Result<()> {
    if fs::symlink_metadata(dir).is_err() {
        return Ok(());
    }
    if boundary::skip(dir) {
        return Err("An engine folder is a link, so it was left alone.".into());
    }
    patient(|| fs::remove_dir_all(dir))
}
struct CancelOnDrop(Arc<AtomicBool>);
impl Drop for CancelOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}
const STOPPED: &str = "Cancelled. Nothing was changed.";

fn matches(hash: Sha256, expected: &str) -> Result<()> {
    if format!("{:x}", hash.finalize()) != expected {
        return Err("The download does not match its published SHA-256, so it was deleted. Try again.".into());
    }
    Ok(())
}
// "hash  name" or "hash *name" lines, as written by sha256sum.
fn listed_sha(sums: &str, name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let (hash, file) = line.split_once(char::is_whitespace)?;
        (file.trim_start().trim_start_matches('*') == name).then(|| sha(hash))?
    })
}
pub(crate) async fn download(site: &discover::Site, asset: &Asset, expected: &str, to: &Path, mut progress: impl FnMut(u64)) -> Result<()> {
    let url = Url::parse(&asset.url).map_err(err)?;
    let mut response = tokio::time::timeout(Duration::from_secs(45), discover::request(site, url, 0))
        .await
        .map_err(|_| "timed out")??;
    let mut file = File::create_new(to).map_err(err)?;
    let mut hash = Sha256::new();
    let mut done = 0;
    while let Some(chunk) = response.chunk().await.map_err(|e| err(e.without_url()))? {
        done += chunk.len() as u64;
        if done > asset.size {
            return Err("The server sent more data than it listed.".into());
        }
        file.write_all(&chunk).map_err(err)?;
        hash.update(&chunk);
        progress(chunk.len() as u64);
    }
    if done != asset.size {
        return Err("The download stopped early. Try again.".into());
    }
    matches(hash, expected)
}

// Turns an archive path into a relative one, or refuses it.
fn safe_entry(name: &str) -> Result<PathBuf> {
    let name = name.replace('\\', "/");
    let name = name.strip_suffix('/').unwrap_or(&name);
    if name.split('/').all(discover::windows_safe) {
        Ok(name.split('/').collect())
    } else {
        Err(format!("The archive contains an unsafe path ({name}), so nothing was installed."))
    }
}
// Far above any real engine. Stops an archive that unpacks to fill the disk.
const MOST: u64 = 16 * 1024 * 1024 * 1024;
pub(crate) fn extract(archive: &Path, to: &Path, stop: &AtomicBool, mut progress: impl FnMut(u64, u64)) -> Result<()> {
    let mut zip = zip::ZipArchive::new(File::open(archive).map_err(err)?).map_err(err)?;
    // Check every name before writing the first file.
    let mut total = 0u64;
    for i in 0..zip.len() {
        let entry = zip.by_index(i).map_err(err)?;
        safe_entry(&entry.name().map_err(err)?)?;
        if entry.is_symlink() {
            return Err("The archive contains a link, so nothing was installed.".into());
        }
        total = total.saturating_add(entry.size());
    }
    if total > MOST {
        return Err("The archive is larger than any known engine, so nothing was installed.".into());
    }
    let mut done = 0;
    let mut buf = vec![0; 256 * 1024];
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i).map_err(err)?;
        let name = entry.name().map_err(err)?.into_owned();
        let path = to.join(safe_entry(&name)?);
        if entry.is_dir() {
            fs::create_dir_all(path).map_err(err)?;
            continue;
        }
        fs::create_dir_all(path.parent().ok_or("Missing folder")?).map_err(err)?;
        // Never replaces a file, so two archives cannot overwrite each other.
        let mut file = File::create_new(&path).map_err(|e| format!("{name}: {e}"))?;
        loop {
            if stop.load(Ordering::SeqCst) {
                return Err(STOPPED.into());
            }
            let n = entry.read(&mut buf).map_err(err)?;
            if n == 0 {
                break;
            }
            done += n as u64;
            if done > total {
                return Err("The archive is larger than it claims, so nothing was installed.".into());
            }
            file.write_all(&buf[..n]).map_err(err)?;
            progress(done, total);
        }
    }
    Ok(())
}
// Some archives wrap everything in one folder named after the version.
fn unwrapped(files: PathBuf) -> Result<PathBuf> {
    let list: Vec<_> = fs::read_dir(&files).map_err(err)?.flatten().map(|e| e.path()).collect();
    Ok(match list.as_slice() {
        [only] if only.is_dir() => only.clone(),
        _ => files,
    })
}
// Users sometimes keep models beside the engine. Those must survive an update or removal.
fn holds_models(dir: &Path) -> bool {
    fs::read_dir(dir).into_iter().flatten().flatten().any(|e| {
        let path = e.path();
        if path.is_dir() && !boundary::skip(&path) {
            return holds_models(&path);
        }
        path.extension().is_some_and(|x| x.eq_ignore_ascii_case("gguf") || x.eq_ignore_ascii_case("basalt"))
    })
}
fn check_free(spec: &Spec, dir: &Path) -> Result<()> {
    if holds_models(dir) {
        return Err(format!("Model files are stored in {}. Move them out first, so they are not deleted.", dir.display()));
    }
    let used = configured(spec).map_or(spec.kind == Kind::Llama && dir.is_dir(), |p| p.starts_with(dir));
    if used && engine::current_kind() == Some(spec.kind) && engine::holds_model() {
        return Err("This engine is running. Click Free GPU first.".into());
    }
    Ok(())
}
// Puts a checked folder in place. If that fails, the previous version comes back.
fn swap(from: &Path, to: &Path) -> Result<()> {
    let old = to.with_file_name(format!("{}.old", to.file_name().unwrap_or_default().to_string_lossy()));
    remove(&old)?;
    let replacing = to.exists();
    let stuck = |e| format!("Windows is still using the engine folder. Click Free GPU and try again. ({e})");
    if replacing {
        patient(|| fs::rename(to, &old)).map_err(stuck)?;
    }
    if let Err(e) = patient(|| fs::rename(from, to)) {
        if replacing {
            patient(|| fs::rename(&old, to))?;
        }
        return Err(stuck(e));
    }
    let _ = remove(&old);
    Ok(())
}

// Runs an engine program briefly and returns its exit code and output.
pub(crate) fn run(exe: &Path, args: &[&str], seconds: u64) -> Result<(Option<i32>, String)> {
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .current_dir(exe.parent().ok_or("Invalid program path")?)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let (job, mut child) = engine::spawn_contained(&mut cmd).map_err(|e| format!("The engine could not start: {e}"))?;
    let out = workspace::drain_capped(child.stdout.take().ok_or("Missing output")?, 256 * 1024);
    let log = workspace::drain_capped(child.stderr.take().ok_or("Missing output")?, 256 * 1024);
    let until = Instant::now() + Duration::from_secs(seconds);
    let status = loop {
        if let Some(status) = child.try_wait().map_err(err)? {
            break status;
        }
        if Instant::now() > until {
            let _ = child.kill();
            return Err("The engine did not answer in time.".into());
        }
        thread::sleep(Duration::from_millis(50));
    };
    // Ends any helper that still holds the pipes.
    drop(job);
    let read = |pipe: std::sync::mpsc::Receiver<String>| pipe.recv_timeout(Duration::from_secs(3)).unwrap_or_default();
    Ok((status.code(), read(out) + &read(log)))
}
fn starts(exe: &Path) -> Result<()> {
    let (code, output) = run(exe, &[llama_args(exe), &["--version"]].concat(), 60)?;
    match code {
        Some(0) => Ok(()),
        // Windows could not find a DLL.
        Some(-1073741515) => Err("Windows is missing the Microsoft Visual C++ runtime that this engine needs. Install it, then try again.".into()),
        _ => Err(format!("The engine did not pass its start check. {}", output.lines().next_back().unwrap_or_default())),
    }
}
// Basalt-Ampere's releases have no "doctor" so far, and link cuBLAS so that Windows cannot start them without it.
fn has_doctor(dir: &Path) -> bool {
    dir.join("serve/doctor.py").is_file()
}
fn finds_cublas(exe: &Path, search: Option<std::ffi::OsString>) -> bool {
    let mut dirs: Vec<PathBuf> = exe.parent().into_iter().map(Path::to_path_buf).collect();
    dirs.extend(search.iter().flat_map(std::env::split_paths));
    ["cublas64_13.dll", "cublasLt64_13.dll"].iter().all(|dll| dirs.iter().any(|dir| dir.join(dll).is_file()))
}
fn basalt_dir(exe: &Path) -> &Path {
    exe.parent().and_then(Path::parent).unwrap_or(exe)
}
fn check_start(spec: &Spec, exe: &Path) -> Result<()> {
    // The checklist asks for cuBLAS instead, as it does for the other Basalt editions.
    if spec.kind == Kind::Basalt && !has_doctor(basalt_dir(exe)) && !finds_cublas(exe, std::env::var_os("PATH")) {
        return Ok(());
    }
    starts(exe)
}
// What Basalt's doctor would report, for a build without one.
fn own_report(suits: bool, gpu: &Gpu, cublas: bool, python: bool) -> Value {
    let check = |id, ok: bool, message| json!({"id":id,"status":if ok { "ok" } else { "fail" },"message":message});
    json!({"checks":[
        check("gpu", suits, "The graphics card is not from the generation this build was made for."),
        check("driver", gpu.vendor != Vendor::Nvidia || gpu.cuda >= 13, "The NVIDIA driver does not support CUDA 13."),
        check("cublas", cublas, "cublas64_13.dll or cublasLt64_13.dll is not in any PATH folder."),
        check("python", python, "The .venv folder is missing, or lacks packages from requirements.txt."),
    ]})
}
fn has_packages(dir: &Path) -> bool {
    let python = dir.join(".venv").join("Scripts").join("python.exe");
    let modules = "import numpy, jinja2, markupsafe, regex, yaml, tqdm, PIL, pypdf, psutil";
    python.is_file() && matches!(run(&python, &["-c", modules], 60), Ok((Some(0), _)))
}
fn issue(title: &str, detail: &str, link: &str) -> Value {
    json!({"title":title,"detail":detail,"link":link,"raw":null})
}
// Basalt's own report, reduced to what the user has to do.
fn prerequisites(report: &Value, dir: &Path, id: &str) -> Vec<Value> {
    let card = match id {
        "basalt-ada" => "Needs an RTX 40-series card",
        "basalt-ampere" => "Needs an RTX 30-series card",
        _ => "Needs an RTX 50-series card",
    };
    // "uv sync" needs a lock file, which Basalt-Ampere's releases do not have so far.
    let packages = if dir.join("requirements.txt").is_file() && !dir.join("uv.lock").is_file() {
        "uv venv --python 3.12 and then: uv pip install -r requirements.txt"
    } else {
        "uv sync"
    };
    report["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|c| c["status"] == "fail")
        .map(|c| {
            let mut item = match c["id"].as_str().unwrap_or_default() {
            "driver" => issue("Update your NVIDIA driver", "Basalt needs driver 580 or newer.", "driver"),
            "gpu" => issue(
                card,
                "This engine is built for one generation of NVIDIA cards. llama.cpp works on yours.",
                "",
            ),
            "cublas" => issue(
                "Add NVIDIA’s CUDA 13 math library",
                "Install the CUDA 13 toolkit from NVIDIA, then restart Pumice.",
                "cuda",
            ),
            "python" => issue(
                "Set up Basalt’s Python packages",
                &format!("Install uv, open a terminal in {} and run: {packages}", dir.display()),
                "uv",
            ),
            _ => issue(
                "One more thing needs attention",
                "Basalt’s own check found a problem. Open the technical details to see it.",
                "",
            ),
            };
            item["raw"] = c["message"].clone();
            item
        })
        .collect()
}
fn health(spec: &Spec, exe: &Path, variant: &str) -> Vec<Value> {
    match spec.kind {
        Kind::Basalt if !has_doctor(basalt_dir(exe)) => {
            let dir = basalt_dir(exe);
            let cublas = finds_cublas(exe, std::env::var_os("PATH"));
            prerequisites(&own_report(suits(spec.id, gpu()) == "yes", gpu(), cublas, has_packages(dir)), dir, spec.id)
        }
        Kind::Basalt => {
            let report = run(exe, &["doctor", "--json"], 60)
                .ok()
                .and_then(|(_, text)| serde_json::from_str::<Value>(text.get(text.find('{')?..=text.rfind('}')?)?).ok());
            report.map_or(Vec::new(), |r| prerequisites(&r, basalt_dir(exe), spec.id))
        }
        Kind::Llama if matches!(variant, "cuda" | "vulkan" | "rocm") => {
            let wanted = match variant {
                "cuda" => "CUDA0",
                "rocm" => "ROCm0",
                _ => "Vulkan0",
            };
            match run(exe, &[llama_args(exe), &["--list-devices"]].concat(), 60) {
                Ok((Some(0), text)) if !text.contains(wanted) => vec![issue(
                    "Your graphics card was not found",
                    "Models will run on the processor, which is slower. Updating the graphics driver usually fixes this.",
                    if variant == "cuda" { "driver" } else { "" },
                )],
                _ => Vec::new(),
            }
        }
        _ => Vec::new(),
    }
}

// Points Pumice at an engine. Returns the settings that changed, for the open form.
fn adopt(spec: &Spec, exe: &Path, switch: bool) -> Result<Value> {
    let mut paths = vec![(spec.key, Some(exe.to_path_buf()))];
    if spec.kind == Kind::Strata {
        let data = std::env::var_os("STRATA_DATA_DIR")
            .map(PathBuf::from)
            .or_else(|| Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Strata")));
        for key in ["strataData", "profiles"] {
            if connection::path(key).is_none() {
                paths.push((key, data.clone()));
            }
        }
    }
    connection::adopt(&paths, switch)?;
    Ok(paths.into_iter().map(|(key, path)| (key.to_owned(), json!(path))).collect())
}
fn finish(
    spec: &'static Spec,
    release: Release,
    variant: &str,
    archives: Vec<PathBuf>,
    staging: Staging,
    root: &Path,
    stop: &AtomicBool,
    send: &dyn Fn(Value),
) -> Result<Value> {
    let files = staging.dir.join("files");
    let mut last = Instant::now();
    let count = archives.len();
    for (i, archive) in archives.iter().enumerate() {
        extract(archive, &files, stop, |done, total| {
            if last.elapsed().as_millis() >= 150 {
                send(json!({"stage":"extract","done":i as u64*total+done,"total":count as u64*total}));
                last = Instant::now();
            }
        })?;
    }
    let found = unwrapped(files)?;
    let exe = spec.installed(&found);
    if !exe.is_file() {
        return Err(format!("{} is missing from the download.", spec.exe));
    }
    send(json!({"stage":"check"}));
    check_start(spec, &exe)?;
    let manifest = json!({"engine":spec.id,"version":release.version,"variant":variant,"source":format!("https://github.com/{}", spec.repo)});
    crate::tools::write_atomic(&found.join(MANIFEST), &manifest)?;
    let dir = root.join(spec.id);
    check_free(spec, &dir)?;
    if stop.load(Ordering::SeqCst) {
        return Err(STOPPED.into());
    }
    swap(&found, &dir)?;
    let exe = spec.installed(&dir);
    Ok(json!({"version":release.version,"issues":health(spec, &exe, variant)}))
}
async fn install(spec: &'static Spec, variant: String, channel: Channel<Value>) -> Result<Value> {
    let root = engines();
    check_free(spec, &root.join(spec.id))?;
    let staging = Staging::new(&root, spec.id, Some(Busy::take()?))?;
    let found = release(spec).await?;
    let limit = tauri::async_runtime::spawn_blocking(|| cuda_limit(gpu())).await.map_err(err)?;
    let files: Vec<Asset> =
        pick(spec.id, &variant, &found.assets, limit).ok_or(NO_BUILD)?.into_iter().cloned().collect();
    let sums = match found.assets.iter().find(|a| a.name == "SHA256SUMS.txt") {
        Some(a) => String::from_utf8_lossy(&text(&a.url).await?).into_owned(),
        None => String::new(),
    };
    let total: u64 = files.iter().map(|f| f.size).sum();
    let (mut done, mut last, mut sent, mut speed) = (0, Instant::now(), 0, 0.0);
    let mut archives = Vec::new();
    for (index, file) in files.iter().enumerate() {
        let listed = listed_sha(&sums, &file.name);
        if file.sha.is_some() && listed.is_some() && file.sha != listed {
            return Err("GitHub and the release list different checksums, so nothing was downloaded.".into());
        }
        // Never run a program that nobody vouched for.
        let expected = file.sha.clone().or(listed).ok_or("This release has no SHA-256 to check against, so nothing was downloaded.")?;
        let to = staging.dir.join(&file.name);
        download(&GITHUB, file, &expected, &to, |n| {
            done += n;
            if last.elapsed().as_millis() >= 200 {
                // Recent speed, smoothed, so a stall shows at once instead of dragging an average down.
                let now = (done - sent) as f64 / last.elapsed().as_secs_f64();
                speed = if sent == 0 { now } else { speed * 0.7 + now * 0.3 };
                let _ = channel.send(json!({"stage":"download","done":done,"total":total,"speed":speed,"file":index + 1,"files":files.len()}));
                (last, sent) = (Instant::now(), done);
            }
        })
        .await
        .map_err(explain)?;
        archives.push(to);
    }
    let _ = channel.send(json!({"stage":"verify"}));
    let stop = Arc::new(AtomicBool::new(false));
    let _guard = CancelOnDrop(stop.clone());
    // The blocking task owns the staging folder, so it is cleaned up even if this future is dropped.
    tauri::async_runtime::spawn_blocking(move || {
        let send = |event| {
            let _ = channel.send(event);
        };
        if spec.kind == Kind::Strata {
            send(json!({"stage":"setup"}));
            let before = detected(spec);
            let status = Command::new(&archives[0]).spawn().and_then(|mut c| c.wait()).map_err(err)?;
            drop(staging);
            let (exe, version) = detected(spec).ok_or("Strata was not installed. Run its installer again when you are ready.")?;
            if !status.success() && before.is_some_and(|b| b.1 == version) {
                return Err("The Strata installer was closed before it finished.".into());
            }
            return wire(spec, &exe, json!({"version":version,"issues":[]}));
        }
        let result = finish(spec, found, &variant, archives, staging, &root, &stop, &send)?;
        wire(spec, &spec.installed(&root.join(spec.id)), result)
    })
    .await
    .map_err(err)?
}
// A path the user set by hand stays in use until they switch.
fn wire(spec: &Spec, exe: &Path, mut result: Value) -> Result<Value> {
    let taken = connection::path(spec.key).is_some_and(|p| p != exe) || crate::adapters::endpoint().is_some();
    result["active"] = json!(!taken);
    result["paths"] = if taken { json!({}) } else { adopt(spec, exe, false)? };
    Ok(result)
}
#[tauri::command]
pub async fn engine_install(id: String, engine: String, variant: String, channel: Channel<Value>) -> Result<Value> {
    let spec = spec(&engine)?;
    discover::run(id, install(spec, variant, channel))
        .await
        .map_err(|e| if e == discover::CANCELLED { STOPPED.into() } else { e })
}
#[tauri::command]
pub async fn engine_use(engine: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let spec = spec(&engine)?;
        let exe = managed(&engines(), spec)
            .map(|(exe, _)| exe)
            .or_else(|| detected(spec).map(|(exe, _)| exe))
            .ok_or("Install this engine first.")?;
        let paths = adopt(spec, &exe, true)?;
        // Switching away from a server changes how the whole session talks to its engine.
        Ok(json!({"paths":paths,"restart":crate::adapters::endpoint().is_some()}))
    })
    .await
    .map_err(err)?
}
fn uninstall(spec: &Spec, root: &Path) -> Result<()> {
    let dir = root.join(spec.id);
    if managed(root, spec).is_none() {
        return Err("Pumice did not install this engine, so it was left alone.".into());
    }
    check_free(spec, &dir)?;
    let old = root.join(format!("{}.old", spec.id));
    remove(&old)?;
    // A rename either moves the whole folder or nothing, so a running engine is never half deleted.
    patient(|| fs::rename(&dir, &old))
        .map_err(|e| format!("Windows is still using this engine. Click Free GPU and try again. ({e})"))?;
    remove(&old)
}
#[tauri::command]
pub async fn engine_remove(engine: String) -> Result<Value> {
    tauri::async_runtime::spawn_blocking(move || {
        let _busy = Busy::take()?;
        let spec = spec(&engine)?;
        let active = configured(spec).is_some_and(|p| p.starts_with(engines().join(spec.id)));
        uninstall(spec, &engines())?;
        if active {
            connection::adopt(&[(spec.key, None)], false)?;
        }
        Ok(json!({"paths":if active { json!({spec.key:null}) } else { json!({}) }}))
    })
    .await
    .map_err(err)?
}
#[tauri::command]
pub async fn engine_check(engine: String) -> Result<Vec<Value>> {
    tauri::async_runtime::spawn_blocking(move || {
        let spec = spec(&engine)?;
        let (exe, manifest) = managed(&engines(), spec).ok_or("Install this engine first.")?;
        check_start(spec, &exe)?;
        Ok(health(spec, &exe, manifest["variant"].as_str().unwrap_or_default()))
    })
    .await
    .map_err(err)?
}

// The page names a destination. It can never pass an address.
fn address(target: &str) -> Option<String> {
    Some(match target {
        "driver" => "https://www.nvidia.com/drivers".into(),
        "cuda" => "https://developer.nvidia.com/cuda-downloads".into(),
        "uv" => "https://docs.astral.sh/uv/getting-started/installation/".into(),
        "runtime" => "https://aka.ms/vs/17/release/vc_redist.x64.exe".into(),
        _ => {
            let (id, page) = target.split_once(':')?;
            let repo = spec(id).ok()?.repo;
            match page {
                "repo" => format!("https://github.com/{repo}"),
                "releases" => format!("https://github.com/{repo}/releases/latest"),
                "license" => format!("https://github.com/{repo}/blob/HEAD/LICENSE"),
                _ => return None,
            }
        }
    })
}
#[tauri::command]
pub fn engine_link(target: String) -> Result<()> {
    discover::open_url(&address(&target).ok_or("Unknown link.")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(vendor: Vendor, name: &str, compute: Option<(i32, i32)>, cuda: i32) -> Gpu {
        Gpu { vendor, name: name.into(), vram: 12282, compute, cuda }
    }
    #[test]
    fn recommendations_follow_the_card() {
        use Vendor::*;
        for (gpu, build, others) in [
            (card(Nvidia, "NVIDIA GeForce RTX 5080", Some((12, 0)), 13), "cuda", &["basalt"][..]),
            (card(Nvidia, "NVIDIA GeForce RTX 4070 Ti", Some((8, 9)), 13), "cuda", &["basalt-ada"]),
            (card(Nvidia, "NVIDIA GeForce RTX 3060", Some((8, 6)), 12), "cuda", &["basalt-ampere"]),
            (card(Nvidia, "NVIDIA GeForce RTX 3090", Some((8, 6)), 13), "cuda", &["basalt-ampere"]),
            (card(Nvidia, "NVIDIA GeForce RTX 3070", Some((8, 6)), 13), "cuda", &["basalt-ampere"]),
            (card(Nvidia, "NVIDIA RTX A6000", Some((8, 6)), 13), "cuda", &["basalt-ampere"]),
            (card(Nvidia, "NVIDIA GeForce RTX 2070", Some((7, 5)), 13), "cuda", &["strata"]),
            (card(Nvidia, "NVIDIA GeForce GTX 1080", Some((6, 1)), 12), "vulkan", &[]),
            // An old driver cannot run the CUDA build.
            (card(Nvidia, "NVIDIA GeForce RTX 5080", Some((12, 0)), 12), "vulkan", &["basalt"]),
            (card(Nvidia, "NVIDIA GeForce RTX 3060", Some((8, 6)), 11), "vulkan", &["basalt-ampere"]),
            // Without the driver library, the name still gives the generation.
            (card(Nvidia, "NVIDIA GeForce RTX 4060 Laptop GPU", None, 0), "vulkan", &["basalt-ada"]),
            (card(Nvidia, "NVIDIA GeForce RTX 3080 Ti", None, 0), "vulkan", &["basalt-ampere"]),
            (card(Nvidia, "NVIDIA RTX A2000 12GB", None, 0), "vulkan", &["basalt-ampere"]),
            (card(Nvidia, "NVIDIA RTX 4000 Ada Generation", None, 0), "vulkan", &["basalt-ada"]),
            (card(Nvidia, "Quadro RTX 3000", None, 0), "vulkan", &["strata"]),
            (card(Amd, "AMD Radeon RX 7800 XT", None, 0), "vulkan", &["strata"]),
            (card(Intel, "Intel(R) Arc(TM) B580 Graphics", None, 0), "vulkan", &["strata"]),
            (card(Intel, "Intel(R) UHD Graphics 770", None, 0), "cpu", &[]),
            (card(Unknown, "", None, 0), "cpu", &[]),
        ] {
            assert_eq!(recommend(&gpu), (build, others), "{gpu:?}");
        }
        let ids = ["llama.cpp", "basalt", "basalt-ada", "basalt-ampere", "strata"];
        for (gpu, expected) in [
            (card(Nvidia, "NVIDIA GeForce RTX 5080", Some((12, 0)), 13), ["yes", "yes", "no", "no", "yes"]),
            (card(Nvidia, "NVIDIA GeForce RTX 4070", Some((8, 9)), 13), ["yes", "no", "yes", "no", "yes"]),
            (card(Nvidia, "NVIDIA GeForce RTX 3090", Some((8, 6)), 13), ["yes", "no", "no", "yes", "yes"]),
            (card(Amd, "AMD Radeon RX 7800 XT", None, 0), ["yes", "no", "no", "no", "maybe"]),
            (card(Intel, "Intel(R) UHD Graphics 770", None, 0), ["yes", "no", "no", "no", "maybe"]),
            (card(Unknown, "", None, 0), ["yes", "no", "no", "no", "no"]),
        ] {
            assert_eq!(ids.map(|id| suits(id, &gpu)), expected, "{gpu:?}");
        }
        assert_eq!(cuda_limit(&card(Nvidia, "GTX 1080", Some((6, 1)), 13)), 12);
    }

    fn listed(repo: &str, tag: &str, names: &[&str]) -> Release {
        let assets: Vec<_> = names
            .iter()
            .map(|n| json!({"name":n,"size":5,"digest":format!("sha256:{}","a".repeat(64)),
                "browser_download_url":format!("https://github.com/{repo}/releases/download/{tag}/{n}")}))
            .collect();
        parse_release(repo, &json!({"tag_name":tag,"assets":assets})).unwrap()
    }
    // File names from the releases that were current in December 2026.
    #[test]
    fn assets_match_for_every_engine() {
        let llama = listed("ggml-org/llama.cpp", "b13368", &[
            "cudart-llama-b13368-bin-ubuntu-cuda-13.5-x64.tar.gz",
            "cudart-llama-bin-win-cuda-12.4-x64.zip",
            "cudart-llama-bin-win-cuda-13.5-arm64.zip",
            "cudart-llama-bin-win-cuda-13.5-x64.zip",
            "llama-b13368-bin-win-cpu-arm64.zip",
            "llama-b13368-bin-win-cpu-x64.zip",
            "llama-b13368-bin-win-cuda-12.4-x64.zip",
            "llama-b13368-bin-win-cuda-13.5-arm64.zip",
            "llama-b13368-bin-win-cuda-13.5-x64.zip",
            // No runtime of this version, so it cannot be installed.
            "llama-b13368-bin-win-cuda-13.10-x64.zip",
            "llama-b13368-bin-win-vulkan-arm64.zip",
            "llama-b13368-bin-win-vulkan-x64.zip",
            "llama-b13368-bin-win-rocm-10.0-x64.zip",
            "llama-b13368-bin-ubuntu-vulkan-x64.tar.gz",
        ]);
        let names = |id, variant, release: &Release, cuda| {
            pick(id, variant, &release.assets, cuda)
                .map(|files| files.iter().map(|f| f.name.clone()).collect::<Vec<_>>())
        };
        assert_eq!(names("llama.cpp", "cuda", &llama, 13).unwrap(), ["llama-b13368-bin-win-cuda-13.5-x64.zip", "cudart-llama-bin-win-cuda-13.5-x64.zip"]);
        assert_eq!(names("llama.cpp", "cuda", &llama, 12).unwrap(), ["llama-b13368-bin-win-cuda-12.4-x64.zip", "cudart-llama-bin-win-cuda-12.4-x64.zip"]);
        assert_eq!(names("llama.cpp", "cuda", &llama, 0), None);
        assert_eq!(names("llama.cpp", "vulkan", &llama, 0).unwrap(), ["llama-b13368-bin-win-vulkan-x64.zip"]);
        assert_eq!(names("llama.cpp", "cpu", &llama, 0).unwrap(), ["llama-b13368-bin-win-cpu-x64.zip"]);
        assert_eq!(names("llama.cpp", "rocm", &llama, 0).unwrap(), ["llama-b13368-bin-win-rocm-10.0-x64.zip"]);
        assert_eq!(nightly("b13368\n"), Some("b13368"));
        assert_eq!(nightly("../main"), None);
        let basalt = listed("jesdga95/basalt", "v0.10.0", &["basalt-v0.10.0-linux-x64.tar.gz", "basalt-v0.10.0-windows-arm64.zip", "basalt-v0.10.0-windows-x64.zip", "release.json"]);
        assert_eq!(names("basalt", "cuda", &basalt, 13).unwrap(), ["basalt-v0.10.0-windows-x64.zip"]);
        let ada = listed("KurrynDev13/Basalt-Ada", "v0.9.0-ada.1", &["basalt-v0.9.0-ada.1-linux-x64.tar.gz", "basalt-v0.9.0-ada.1-windows-x64.zip"]);
        assert_eq!(names("basalt-ada", "cuda", &ada, 13).unwrap(), ["basalt-v0.9.0-ada.1-windows-x64.zip"]);
        let file = "basalt-v0.7.2-ampere.1-windows-x64.zip";
        let ampere = listed("dunkman/Basalt-Ampere", "v0.7.2-ampere.1", &["basalt-v0.7.2-ampere.1-linux-x64.tar.gz", file, "SHA256SUMS.txt"]);
        assert_eq!(names("basalt-ampere", "cuda", &ampere, 13).unwrap(), [file]);
        // GitHub's digest and the project's own list agree on this release.
        let hash = "7b952d7e88fda81b3a2cc8fd3b6a21adf3052f5d067d8b1f0d11f66cadf914c6";
        let published = parse_release("dunkman/Basalt-Ampere", &json!({"tag_name":"v0.7.2-ampere.1","assets":[{"name":file,"size":68524261,
            "digest":format!("sha256:{hash}"),"browser_download_url":format!("https://github.com/dunkman/Basalt-Ampere/releases/download/v0.7.2-ampere.1/{file}")}]})).unwrap();
        let sums = format!("c989145adca815ef335e10d0fd4f8f4d51c1ccdbe79199ac00032d23e052a88d  basalt-v0.7.2-ampere.1-linux-x64.tar.gz\n{hash}  {file}\n");
        assert_eq!(pick("basalt-ampere", "cuda", &published.assets, 13).unwrap()[0].sha.as_deref(), Some(hash));
        assert_eq!(listed_sha(&sums, file).as_deref(), Some(hash));
        let strata = listed("Niko1221/Strata", "v0.2.35", &["Strata-0.2.35-windows-x64-setup.exe.sig", "Strata-0.2.35-windows-x64-setup.exe", "strata-control-0.1.85-windows-x86_64.zip"]);
        assert_eq!(names("strata", "setup", &strata, 0).unwrap(), ["Strata-0.2.35-windows-x64-setup.exe"]);
        // Files from anywhere but the pinned repository are ignored.
        assert!(parse_release("jesdga95/basalt", &json!({"tag_name":"v1","assets":[
            {"name":"basalt-v1-windows-x64.zip","size":5,"browser_download_url":"https://github.com/other/basalt/releases/download/v1/basalt-v1-windows-x64.zip"}]})).unwrap().assets.is_empty());
        assert!(parse_release("a/b", &json!({"message":"Not Found"})).is_err());
    }
    #[test]
    fn checksums_pass_or_stop_the_install() {
        let right = format!("{:x}", Sha256::digest(b"engine"));
        assert!(matches(Sha256::new_with_prefix(b"engine"), &right).is_ok());
        assert!(matches(Sha256::new_with_prefix(b"tampered"), &right).unwrap_err().contains("SHA-256"));
        assert_eq!(sha(&format!("sha256:{}", right.to_uppercase())), Some(right.clone()));
        assert_eq!(sha("sha256:abc"), None);
        let sums = format!("{}  other.exe\n{right} *setup.exe\n", "b".repeat(64));
        assert_eq!(listed_sha(&sums, "setup.exe"), Some(right));
        assert_eq!(listed_sha(&sums, "missing.exe"), None);
    }

    struct Temp(PathBuf);
    impl Temp {
        fn new() -> Self {
            let dir = std::env::temp_dir().join(format!("pumice-engine-{:x}", getrandom::u64().unwrap()));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
        fn zip(&self, name: &str, entries: &[(&str, &str)]) -> PathBuf {
            let path = self.0.join(name);
            let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
            for (name, body) in entries {
                zip.start_file(*name, zip::write::SimpleFileOptions::default()).unwrap();
                zip.write_all(body.as_bytes()).unwrap();
            }
            zip.finish().unwrap();
            path
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    #[test]
    fn archives_cannot_escape_their_folder() {
        let t = Temp::new();
        let go = AtomicBool::new(false);
        for (i, bad) in ["../out.exe", "a/../../out.exe", r"..\out.exe", "/out.exe", r"\\host\share\out.exe", "C:/out.exe", "C:out.exe", "a/nul.txt", "a/file.", "a//b"].iter().enumerate() {
            assert!(safe_entry(bad).is_err(), "{bad}");
            let zip = t.zip(&format!("{i}.zip"), &[("good.txt", "x"), (bad, "x")]);
            let to = t.0.join(format!("to{i}"));
            assert!(extract(&zip, &to, &go, |_, _| ()).is_err(), "{bad}");
            // Every name is checked first, so not even the good file was written.
            assert!(!to.exists(), "{bad}");
        }
        assert!(!t.0.join("out.exe").exists());
        let path = t.0.join("link.zip");
        let mut zip = zip::ZipWriter::new(File::create(&path).unwrap());
        zip.add_symlink("link", "C:/Windows", zip::write::SimpleFileOptions::default()).unwrap();
        zip.finish().unwrap();
        assert!(extract(&path, &t.0.join("linked"), &go, |_, _| ()).unwrap_err().contains("link"));

        let zip = t.zip("fine.zip", &[("engine-v1/bin/engine.exe", "binary"), ("engine-v1/LICENSE", "MIT")]);
        let to = t.0.join("fine");
        extract(&zip, &to, &go, |_, _| ()).unwrap();
        let root = unwrapped(to).unwrap();
        assert_eq!(fs::read_to_string(root.join("LICENSE")).unwrap(), "MIT");
        assert_eq!(fs::read_to_string(root.join("bin/engine.exe")).unwrap(), "binary");
        assert_eq!(extract(&zip, &t.0.join("stopped"), &AtomicBool::new(true), |_, _| ()).unwrap_err(), STOPPED);
    }
    #[test]
    fn swap_replaces_whole_folders_and_staging_cleans_up() {
        let t = Temp::new();
        let dir = t.0.join("engine");
        for version in ["one", "two"] {
            let staging = Staging::new(&t.0, "engine", None).unwrap();
            let from = staging.dir.join("files");
            fs::create_dir(&from).unwrap();
            fs::write(from.join(version), "").unwrap();
            swap(&from, &dir).unwrap();
            assert!(staging.dir.exists());
            drop(staging);
            assert!(dir.join(version).exists() && !t.0.join("engine.tmp").exists() && !t.0.join("engine.old").exists());
        }
        assert!(!dir.join("one").exists());
        // A missing source leaves the installed version alone.
        assert!(swap(&t.0.join("absent"), &dir).is_err());
        assert!(dir.join("two").exists());
        assert!(!holds_models(&dir));
        fs::create_dir(dir.join("models")).unwrap();
        fs::write(dir.join("models/mine.GGUF"), "").unwrap();
        assert!(holds_models(&dir));
        assert!(uninstall(spec("llama.cpp").unwrap(), &t.0).unwrap_err().contains("did not install"));
    }
    #[test]
    fn doctor_report_becomes_a_checklist() {
        let report = json!({"ok":false,"checks":[
            {"id":"driver","status":"ok","message":"fine"},
            {"id":"cublas","status":"fail","message":"cuBLAS 13 did not load (cublasLt64_13.dll ...)"},
            {"id":"ram","status":"warn","message":"low"},
            {"id":"python","status":"fail","message":"lacks pypdf"},
            {"id":"new","status":"fail","message":"Something else"}]});
        let list = prerequisites(&report, Path::new("C:/e"), "basalt-ada");
        assert_eq!(list.iter().map(|c| c["link"].as_str().unwrap()).collect::<Vec<_>>(), ["cuda", "uv", ""]);
        assert!(!list[0]["detail"].as_str().unwrap().contains(".dll"));
        assert!(list[0]["raw"].as_str().unwrap().contains(".dll"));
        assert!(list[1]["detail"].as_str().unwrap().contains("uv sync"));
        assert_eq!(list[2]["raw"], "Something else");
        for check in &list[..2] {
            assert!(address(check["link"].as_str().unwrap()).is_some());
        }
    }
    #[test]
    fn editions_are_told_apart_by_folder() {
        for (path, id) in [
            (r"C:\basalt\bin\basalt.exe", "basalt"),
            (r"D:\data\engines\basalt-ada\bin\basalt.exe", "basalt-ada"),
            (r"D:\data\engines\basalt-ampere\bin\basalt.exe", "basalt-ampere"),
            (r"D:\basalt-v0.7.2-ampere.1-windows-x64\bin\basalt.exe", "basalt-ampere"),
            (r"D:\Basalt-Ada\Basalt-Ampere\bin\basalt.exe", "basalt-ampere"),
        ] {
            assert_eq!(edition(Path::new(path)), id, "{path}");
        }
    }
    #[test]
    fn a_build_without_doctor_still_gets_a_checklist() {
        let t = Temp::new();
        let exe = spec("basalt-ampere").unwrap().program(&t.0);
        fs::create_dir(t.0.join("bin")).unwrap();
        fs::write(t.0.join("requirements.txt"), "").unwrap();
        assert!(!has_doctor(&t.0) && !has_packages(&t.0) && !finds_cublas(&exe, None));
        let old = card(Vendor::Nvidia, "NVIDIA GeForce RTX 3090", Some((8, 6)), 12);
        let list = prerequisites(&own_report(true, &old, false, false), &t.0, "basalt-ampere");
        assert_eq!(list.iter().map(|c| c["link"].as_str().unwrap()).collect::<Vec<_>>(), ["driver", "cuda", "uv"]);
        let python = list[2]["detail"].as_str().unwrap();
        assert!(python.contains("uv pip install -r requirements.txt") && !python.contains("uv sync"));
        let other = card(Vendor::Nvidia, "NVIDIA GeForce RTX 4070", Some((8, 9)), 13);
        let list = prerequisites(&own_report(false, &other, true, true), &t.0, "basalt-ampere");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0]["title"], "Needs an RTX 30-series card");
        // Both files count, wherever Windows would find them.
        let cuda = t.0.join("cuda");
        fs::create_dir(&cuda).unwrap();
        fs::write(cuda.join("cublas64_13.dll"), "").unwrap();
        assert!(!finds_cublas(&exe, Some(cuda.clone().into())));
        fs::write(cuda.join("cublasLt64_13.dll"), "").unwrap();
        assert!(finds_cublas(&exe, Some(cuda.into())));
        // A later release with a doctor and a lock file takes the usual path.
        fs::create_dir(t.0.join("serve")).unwrap();
        fs::write(t.0.join("serve/doctor.py"), "").unwrap();
        fs::write(t.0.join("uv.lock"), "").unwrap();
        assert!(has_doctor(&t.0));
        let report = json!({"checks":[{"id":"python","status":"fail","message":"x"}]});
        assert!(prerequisites(&report, &t.0, "basalt-ampere")[0]["detail"].as_str().unwrap().contains("uv sync"));
    }
    #[test]
    fn llama_is_found_in_order() {
        let t = Temp::new();
        let (root, bin, own) = (t.0.join("engines"), t.0.join("bin"), t.0.join("mine.exe"));
        let home = root.join("llama.cpp");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir(&bin).unwrap();
        let find = |custom: Option<&PathBuf>| resolve_llama(custom.cloned(), &root, Some(bin.clone().into()));
        let missing = find(None).unwrap_err();
        assert_eq!(missing, NO_LLAMA);
        assert!(!missing.contains("llamaBinary"));
        for name in ["llama.exe", "llama-server.exe"] {
            fs::write(bin.join(name), "").unwrap();
            assert_eq!(find(None).unwrap(), bin.join(name));
        }
        fs::write(home.join(MANIFEST), "{}").unwrap();
        for name in ["llama.exe", "llama-server.exe"] {
            fs::write(home.join(name), "").unwrap();
            assert_eq!(find(None).unwrap(), home.join(name));
        }
        // A missing copy of the user's own stops here, although two others would work.
        let lost = find(Some(&own)).unwrap_err();
        assert!(lost.contains("mine.exe") && lost.contains("Settings") && !lost.contains("llamaBinary"));
        fs::write(&own, "").unwrap();
        assert_eq!(find(Some(&own)).unwrap(), own);
        // An update may rename the program in Pumice's own folder.
        fs::remove_file(home.join("llama-server.exe")).unwrap();
        assert_eq!(find(Some(&home.join("llama-server.exe"))).unwrap(), home.join("llama.exe"));
        assert_eq!(llama_args(&home.join("llama.exe")), ["serve"]);
        assert!(llama_args(&home.join("llama-server.exe")).is_empty());
    }
    #[test]
    fn installing_sets_the_path_only_when_it_is_empty() {
        let _shared = connection::SHARED.lock().unwrap();
        let llama = spec("llama.cpp").unwrap();
        let (exe, own) = (engines().join("llama.cpp").join("llama-server.exe"), std::env::temp_dir().join("mine.exe"));
        connection::adopt(&[("llamaBinary", None)], false).unwrap();
        let result = wire(llama, &exe, json!({})).unwrap();
        assert_eq!((&result["active"], &result["paths"]), (&json!(true), &json!({"llamaBinary":exe})));
        assert_eq!(connection::path("llamaBinary"), Some(exe.clone()));
        connection::adopt(&[("llamaBinary", Some(own.clone()))], false).unwrap();
        let result = wire(llama, &exe, json!({})).unwrap();
        assert_eq!((&result["active"], &result["paths"]), (&json!(false), &json!({})));
        assert_eq!(connection::path("llamaBinary"), Some(own));
        connection::adopt(&[("llamaBinary", None)], false).unwrap();
        fs::remove_file(crate::data().join("connections.json")).unwrap();
    }
    #[test]
    fn links_and_errors_stay_plain() {
        assert_eq!(address("basalt-ampere:license").unwrap(), "https://github.com/dunkman/Basalt-Ampere/blob/HEAD/LICENSE");
        assert_eq!(address("llama.cpp:releases").unwrap(), "https://github.com/ggml-org/llama.cpp/releases/latest");
        assert_eq!(address("basalt-ada:license").unwrap(), "https://github.com/KurrynDev13/Basalt-Ada/blob/HEAD/LICENSE");
        for bad in ["https://evil.example", "llama.cpp:https://evil.example", "other:repo", ""] {
            assert!(address(bad).is_none(), "{bad}");
        }
        assert!(explain("GitHub returned HTTP 403 Forbidden.".into()).contains("limiting"));
        assert!(explain("GitHub returned HTTP 429 Too Many Requests.".into()).contains("limiting"));
        assert!(explain("error sending request".into()).contains("internet"));
    }
    async fn live(id: &str, variant: &str) -> Value {
        let t = Temp::new();
        let spec = spec(id).unwrap();
        let found = release(spec).await.unwrap();
        println!("{id} {} on {:?}", found.version, gpu());
        let staging = Staging::new(&t.0, spec.id, None).unwrap();
        let mut archives = Vec::new();
        for file in pick(id, variant, &found.assets, cuda_limit(gpu())).unwrap() {
            println!("{} {}", file.name, file.size);
            let to = staging.dir.join(&file.name);
            download(&GITHUB, file, file.sha.as_ref().unwrap(), &to, |_| ()).await.unwrap();
            archives.push(to);
        }
        let result = finish(spec, found, variant, archives, staging, &t.0, &AtomicBool::new(false), &|_| ()).unwrap();
        println!("{result:#}");
        assert!(managed(&t.0, spec).is_some());
        uninstall(spec, &t.0).unwrap();
        assert_eq!(fs::read_dir(&t.0).unwrap().count(), 0);
        result
    }
    #[tokio::test]
    #[ignore = "Downloads 30 MB from GitHub and runs the official llama.cpp build"]
    async fn live_llama_vulkan() {
        live("llama.cpp", "vulkan").await;
    }
    #[tokio::test]
    #[ignore = "Downloads about 660 MB from GitHub. Requires an NVIDIA card"]
    async fn live_llama_cuda() {
        assert_eq!(live("llama.cpp", "cuda").await["issues"], json!([]));
    }
    #[tokio::test]
    #[ignore = "Downloads about 85 MB from GitHub and runs Basalt-Ada's doctor"]
    async fn live_basalt_ada() {
        live("basalt-ada", "cuda").await;
    }
    #[tokio::test]
    #[ignore = "Downloads about 70 MB from GitHub and lists what Basalt-Ampere still needs"]
    async fn live_basalt_ampere() {
        live("basalt-ampere", "cuda").await;
    }
    #[tokio::test]
    #[ignore = "Downloads about 100 MB from GitHub and runs Basalt's doctor"]
    async fn live_basalt() {
        live("basalt", "cuda").await;
    }
    #[tokio::test]
    #[ignore = "Metadata and a checksum list from GitHub. Runs nothing"]
    async fn live_strata_release() {
        let found = release(spec("strata").unwrap()).await.unwrap();
        let setup = pick("strata", "setup", &found.assets, 0).unwrap()[0];
        let sums = found.assets.iter().find(|a| a.name == "SHA256SUMS.txt").unwrap();
        let sums = String::from_utf8(text(&sums.url).await.unwrap()).unwrap();
        assert_eq!(listed_sha(&sums, &setup.name), setup.sha);
    }
}
