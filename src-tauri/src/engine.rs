use crate::{data, listener, models, read_json, transport};
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, Write},
    mem,
    net::TcpListener,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::{ChildExt, CommandExt},
    },
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Mutex, MutexGuard, OnceLock},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::{
    JobObjects::*,
    Registry::*,
    SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
    Threading::{ResumeThread, CREATE_NO_WINDOW, CREATE_SUSPENDED},
};

use crate::connection::path;
fn required(key: &str) -> Result<std::path::PathBuf, String> {
    path(key).ok_or_else(|| format!("Choose “{}” in Settings › Engine › Advanced paths first.", crate::connection::label(key)))
}
const MIB: u64 = 1024 * 1024;
pub struct Job {
    handle: OwnedHandle,
    name: String,
}
impl Job {
    // Let remaining descendants outlive the handle.
    pub fn release(self) {
        let _ = self.kill_on_close(false);
    }
    fn kill_on_close(&self, enabled: bool) -> io::Result<()> {
        unsafe {
            let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = mem::zeroed();
            if enabled {
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            }
            if SetInformationJobObject(
                self.handle.as_raw_handle(),
                JobObjectExtendedLimitInformation,
                &limits as *const _ as _,
                mem::size_of_val(&limits) as u32,
            ) == 0
            {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(())
    }
    fn contains(&self, pid: u32) -> bool {
        listener::open(pid, false).is_ok_and(|h| listener::member(&self.handle, &h))
    }
    #[cfg(not(test))]
    fn terminate(&self, _root: u32) -> Result<(), String> {
        use windows_sys::Win32::System::Console::*;
        let pid = listener::listener()
            .filter(|&pid| self.contains(pid))
            .or_else(|| self.contains(_root).then_some(_root))
            .ok_or("No verified managed console. Close the server manually.")?;
        unsafe {
            if AttachConsole(pid) == 0 {
                return Err("Server has no private console. Close it before switching.".into());
            }
            let mut processes = [0u32; 128];
            let n = GetConsoleProcessList(processes.as_mut_ptr(), 128) as usize;
            let safe = n > 0
                && n <= 128
                && processes[..n]
                    .iter()
                    .all(|&p| p == std::process::id() || self.contains(p));
            let ignoring = safe && SetConsoleCtrlHandler(None, 1) != 0;
            let sent = ignoring && GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) != 0;
            thread::sleep(Duration::from_millis(100));
            FreeConsole();
            if ignoring {
                SetConsoleCtrlHandler(None, 0);
            }
            if !sent {
                return Err("Unable to request a safe shutdown. Close the server manually.".into());
            }
        }
        Ok(())
    }
    #[cfg(test)]
    fn terminate(&self, _root: u32) -> Result<(), String> {
        if unsafe { TerminateJobObject(self.handle.as_raw_handle(), 0) } == 0 {
            return Err(io::Error::last_os_error().to_string());
        }
        Ok(())
    }
}
fn wide(name: &str) -> Vec<u16> {
    name.encode_utf16().chain([0]).collect()
}
fn record() -> std::path::PathBuf {
    if cfg!(test) {
        return std::env::temp_dir().join(format!(
            "pumice-retained-{}-{:?}.json",
            std::process::id(),
            thread::current().id()
        ));
    }
    data().join("retained-engine.json")
}
enum Owner {
    Spawned(Job, Child),
    Retained(Job, OwnedHandle),
    External(listener::Identity),
}
impl Owner {
    fn alive(&mut self) -> bool {
        match self {
            Self::Spawned(_, c) => matches!(c.try_wait(), Ok(None)),
            Self::Retained(_, h) => listener::alive(h),
            Self::External(identity) => identity.matches(),
        }
    }
    fn listener_pid(&self) -> Option<u32> {
        match self {
            Self::Spawned(job, _) | Self::Retained(job, _) => {
                listener::listener().filter(|&pid| job.contains(pid))
            }
            Self::External(identity) => identity.matches().then_some(identity.pid),
        }
    }
    fn owns_listener(&self) -> bool {
        self.listener_pid().is_some()
    }
}
struct Process {
    owner: Owner,
    file: String,
    baseline: Option<u64>,
    started: Instant,
    id: Option<String>,
}
impl Process {
    fn keep(&self) -> Result<(), String> {
        if let Owner::Spawned(job, child) = &self.owner {
            let root = listener::open(child.id(), false).map_err(|e| e.to_string())?;
            let created = listener::birth(&root).ok_or("Cannot verify engine creation time")?;
            let data = json!({"job":job.name,"root":child.id(),"created":created.to_string(),"file":self.file,"baseline":self.baseline});
            fs::write(record(), data.to_string()).map_err(|e| e.to_string())?;
            // Windows removes the name when the last job handle closes. Give our
            // own launcher a non-inheritable, zero-access reference for its lifetime.
            unsafe {
                use windows_sys::Win32::{
                    Foundation::DuplicateHandle, System::Threading::GetCurrentProcess,
                };
                let mut reference = std::ptr::null_mut();
                if DuplicateHandle(
                    GetCurrentProcess(),
                    job.handle.as_raw_handle(),
                    child.as_raw_handle(),
                    &mut reference,
                    0,
                    0,
                    0,
                ) == 0
                {
                    let _ = fs::remove_file(record());
                    return Err(io::Error::last_os_error().to_string());
                }
            }
            job.kill_on_close(false).map_err(|e| e.to_string())?;
        }
        Ok(())
    }
    fn retained() -> Option<Self> {
        let data = read_json(&record())?;
        let name = data["job"].as_str()?;
        if !name.starts_with(r"Local\Pumice-8080-") && !name.starts_with(r"Local\BasaltUI-8080-") {
            return None;
        }
        let root = listener::open(data["root"].as_u64()?.try_into().ok()?, false).ok()?;
        if !listener::alive(&root)
            || listener::birth(&root)?.to_string() != data["created"].as_str()?
        {
            return None;
        }
        // QUERY | TERMINATE. Keep-on-quit does not require a permanent UI handle.
        let raw = unsafe { OpenJobObjectW(0x0004 | 0x0008, 0, wide(name).as_ptr()) };
        if raw.is_null() {
            return None;
        }
        let job = Job {
            handle: unsafe { OwnedHandle::from_raw_handle(raw) },
            name: name.into(),
        };
        if !listener::member(&job.handle, &root) {
            return None;
        }
        Some(Self {
            owner: Owner::Retained(job, root),
            file: data["file"].as_str()?.into(),
            baseline: data["baseline"].as_u64(),
            started: Instant::now(),
            id: None,
        })
    }
    fn external() -> Option<Self> {
        let identity = listener::Identity::capture()?;
        let (service, id, loaded) = transport::identify()?;
        if !identity.matches() {
            return None;
        }
        if !loaded {
            return None;
        }
        let basalt = service == "basalt";
        let list = models();
        let entries: Vec<_> = list
            .iter()
            .filter(|m| {
                if basalt {
                    m["engine"].as_str().is_some_and(|e| e.starts_with("Basalt"))
                } else {
                    m["engine"] == "Strata"
                }
            })
            .collect();
        let matched = entries
            .iter()
            .find(|m| m["name"] == id || m["file"] == id || m["modelId"] == id)
            .or_else(|| {
                if entries.len() == 1 {
                    entries.first()
                } else {
                    None
                }
            });
        let file = matched
            .and_then(|m| m["file"].as_str())
            .map(String::from)
            .unwrap_or_else(|| {
                format!(
                    "attached/{service}{}",
                    if basalt { ".basalt" } else { ".json" }
                )
            });
        Some(Self {
            owner: Owner::External(identity),
            file,
            baseline: None,
            started: Instant::now(),
            id: loaded.then_some(id),
        })
    }
    fn shutdown(&mut self) -> Result<(), String> {
        let basalt = self.file.to_lowercase().ends_with(".basalt");
        if !self.owner.alive() {
            return Ok(());
        }
        let external = if let Owner::External(identity) = self.owner {
            Some((identity, identity.verified_handle(basalt)?))
        } else {
            None
        };
        if self.owner.owns_listener() {
            match transport::identify() {
                Some((service, id, loaded)) if (service == "basalt") == basalt => {
                    if !self.owner.owns_listener() {
                        return Err("Engine listener changed.".into());
                    }
                    if loaded {
                        // An engine Pumice started is closed below, so a busy one must not block Free GPU.
                        if let Err(e) = transport::unload(&id) {
                            if external.is_some() {
                                return Err(e);
                            }
                        }
                    }
                }
                _ if external.is_some() => return Err("Cannot revalidate attached engine.".into()),
                _ => (),
            }
        }
        if external.is_some() {
            // Unloading the model is sufficient. The external listener belongs to its launcher.
            return Ok(());
        }
        match &self.owner {
            Owner::Spawned(job, child) => job.terminate(child.id())?,
            Owner::Retained(job, handle) => job.terminate(unsafe {
                windows_sys::Win32::System::Threading::GetProcessId(handle.as_raw_handle())
            })?,
            _ => unreachable!(),
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.owner.alive() {
            if Instant::now() >= deadline {
                return Err("Engine still running. Wait before switching or close it manually.".into());
            }
            thread::sleep(Duration::from_millis(100));
        }
        if matches!(self.owner, Owner::Retained(..)) {
            let _ = fs::remove_file(record());
        }
        Ok(())
    }
}

#[derive(Default)]
struct State {
    running: Option<Process>,
    releasing: Option<Option<u64>>,
    checked: bool,
    changing: bool,
    // Changes whenever `running` does, so a slow reply can be matched to its engine.
    epoch: u64,
}
// `operation` serializes launch, switch, quit, discovery and model removal, and may be held for
// minutes. `state` guards the fields alone. Never hold it across HTTP, a wait or a sleep.
struct Manager {
    operation: Mutex<()>,
    state: Mutex<State>,
}
static MANAGER: Manager = Manager::new();
fn gpu() -> Option<u64> {
    memory().map(|v| v.0)
}
fn total() -> Option<u64> {
    memory().map(|v| v.1)
}
fn memory() -> Option<(u64, u64)> {
    static NVIDIA: OnceLock<Option<nvml_wrapper::Nvml>> = OnceLock::new();
    let driver = NVIDIA
        .get_or_init(|| nvml_wrapper::Nvml::init().ok())
        .as_ref()?;
    let info = driver.device_by_index(0).ok()?.memory_info().ok()?;
    Some((info.used / MIB, info.total / MIB))
}
/// Peak memory bandwidth of the first NVIDIA card in bytes per second, read once.
pub fn bandwidth() -> Option<f64> {
    static BANDWIDTH: OnceLock<Option<f64>> = OnceLock::new();
    *BANDWIDTH.get_or_init(|| {
        let driver = nvml_wrapper::Nvml::init().ok()?;
        let card = driver.device_by_index(0).ok()?;
        let bits = card.memory_bus_width().ok()?;
        let mhz = card.max_clock_info(nvml_wrapper::enum_wrappers::device::Clock::Memory).ok()?;
        // NVML reports half the effective transfer rate, as the RTX 4070 Ti's 192 bits and 10501 MHz give its rated 504 GB/s.
        Some(bits as f64 / 8.0 * mhz as f64 * 1e6 * 2.0).filter(|b| *b > 0.0)
    })
}
/// Rated RAM bandwidth in bytes per second, from the SMBIOS memory devices. Read once.
pub fn ram_bandwidth() -> Option<f64> {
    static RAM: OnceLock<Option<f64>> = OnceLock::new();
    *RAM.get_or_init(|| {
        use windows_sys::Win32::System::SystemInformation::GetSystemFirmwareTable;
        let rsmb = u32::from_be_bytes(*b"RSMB");
        let size = unsafe { GetSystemFirmwareTable(rsmb, 0, std::ptr::null_mut(), 0) };
        let mut table = vec![0u8; size as usize];
        if size == 0 || unsafe { GetSystemFirmwareTable(rsmb, 0, table.as_mut_ptr(), size) } != size {
            return None;
        }
        smbios_ram(table.get(8..)?)
    })
}
// Sums type 17 (memory device) entries: transfer rate × 8 bytes × channels.
// shortcut: counts at most two channels, so 4- and 8-channel workstation boards read low; read the board's channel count if those matter.
fn smbios_ram(mut data: &[u8]) -> Option<f64> {
    let (mut sticks, mut rate) = (0u32, 0u16);
    while data.len() >= 4 {
        let (kind, len) = (data[0], data[1] as usize);
        if len < 4 || data.len() < len {
            break;
        }
        let field = |at: usize| data.get(at..at + 2).filter(|_| at + 2 <= len).map(|b| u16::from_le_bytes([b[0], b[1]]));
        if kind == 17 && field(0x0C).is_some_and(|s| s != 0) {
            sticks += 1;
            let speed = field(0x20).filter(|s| *s != 0).or(field(0x15)).unwrap_or(0);
            rate = if rate == 0 { speed } else { rate.min(speed) };
        }
        if kind == 127 {
            break;
        }
        // Strings follow the formatted area and end with two zero bytes.
        let strings = data[len..].windows(2).position(|w| w == [0, 0])?;
        data = &data[len + strings + 2..];
    }
    (sticks > 0 && rate > 0).then(|| rate as f64 * 1e6 * 8.0 * sticks.min(2) as f64)
}
// The main graphics card. NVIDIA's library knows most, so Windows' own list is the fallback.
pub fn graphics()-> Option<crate::engine_installer::Gpu> {
    use crate::engine_installer::{Gpu, Vendor};
    let nvidia = || {
        let driver = nvml_wrapper::Nvml::init().ok()?;
        let card = driver.device_by_index(0).ok()?;
        Some(Gpu {
            vendor: Vendor::Nvidia,
            name: card.name().ok()?,
            vram: card.memory_info().ok()?.total / MIB,
            compute: card.cuda_compute_capability().ok().map(|c| (c.major, c.minor)),
            cuda: driver.sys_cuda_driver_version().map_or(0, nvml_wrapper::cuda_driver_version_major),
        })
    };
    nvidia().or_else(|| {
        use windows_sys::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW};
        let mut found: Vec<Gpu> = Vec::new();
        for i in 0..32 {
            let mut device = DISPLAY_DEVICEW { cb: mem::size_of::<DISPLAY_DEVICEW>() as u32, ..Default::default() };
            if unsafe { EnumDisplayDevicesW(std::ptr::null(), i, &mut device, 0) } == 0 {
                break;
            }
            let vendor = match narrow(&device.DeviceID).to_ascii_uppercase() {
                id if id.contains("VEN_10DE") => Vendor::Nvidia,
                id if id.contains("VEN_1002") => Vendor::Amd,
                id if id.contains("VEN_8086") => Vendor::Intel,
                _ => continue,
            };
            let key = narrow(&device.DeviceKey);
            let vram = key
                .to_ascii_uppercase()
                .find(r"\MACHINE\")
                .and_then(|at| registry(HKEY_LOCAL_MACHINE, key.get(at + 9..)?, "HardwareInformation.qwMemorySize"))
                .and_then(|raw| Some(u64::from_le_bytes(raw.get(..8)?.try_into().ok()?) / MIB))
                .unwrap_or(0);
            found.push(Gpu { vendor, name: narrow(&device.DeviceString), vram, compute: None, cuda: 0 });
        }
        // Laptops list the built-in graphics beside the real card, which has far more memory.
        found.into_iter().max_by_key(|g| g.vram)
    })
}
fn narrow(text: &[u16]) -> String {
    String::from_utf16_lossy(text.split(|c| *c == 0).next().unwrap_or_default())
}
fn registry(root: HKEY, key: &str, value: &str) -> Option<Vec<u8>> {
    let mut data = vec![0u8; 4096];
    let mut size = data.len() as u32;
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_QWORD | RRF_RT_REG_BINARY;
    let code = unsafe {
        RegGetValueW(root, wide(key).as_ptr(), wide(value).as_ptr(), flags, std::ptr::null_mut(), data.as_mut_ptr().cast(), &mut size)
    };
    data.truncate(size as usize);
    (code == 0).then_some(data)
}
// The folder and version of an app in this user's "Installed apps" list.
pub fn uninstall_entry(app: &str) -> Option<(std::path::PathBuf, Option<String>)> {
    let key = format!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\{app}");
    let text = |value| {
        let raw = registry(HKEY_CURRENT_USER, &key, value)?;
        let units: Vec<u16> = raw.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
        Some(narrow(&units).trim_matches('"').to_owned()).filter(|s| !s.is_empty())
    };
    Some((text("InstallLocation")?.into(), text("DisplayVersion")))
}
pub fn capacity() -> (u64, u64) {
    // NVML covers NVIDIA only. Windows reports the size of other cards.
    let gpu = total().unwrap_or_else(|| crate::engine_installer::gpu().vram) * MIB;
    // GlobalMemoryStatusEx writes a structure of the supplied size.
    let ram = unsafe {
        let mut info: MEMORYSTATUSEX = mem::zeroed();
        info.dwLength = mem::size_of_val(&info) as u32;
        if GlobalMemoryStatusEx(&mut info) != 0 { info.ullTotalPhys } else { 0 }
    };
    (gpu, ram)
}
/// Used and total system RAM in MiB.
fn ram() -> Option<(u64, u64)> {
    // The API requires the complete, initialized structure size.
    unsafe {
        let mut info: MEMORYSTATUSEX = mem::zeroed();
        info.dwLength = mem::size_of_val(&info) as u32;
        (GlobalMemoryStatusEx(&mut info) != 0)
            .then(|| ((info.ullTotalPhys - info.ullAvailPhys) / MIB, info.ullTotalPhys / MIB))
    }
}
fn free() -> bool {
    TcpListener::bind(("127.0.0.1", crate::connection::port())).is_ok()
}

fn spawn(cmd: &mut Command) -> io::Result<(Job, Child)> {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let name = format!(r"Local\Pumice-8080-{}-{nonce}", std::process::id());
    cmd.stdin(Stdio::null());
    // Kill the engine if Pumice dies. keep() turns this off when the user chooses to keep it running.
    spawn_in_job(cmd, name, true)
}

// Closing the job ends the child and its descendants. Unnamed, so nothing else can open it.
pub fn spawn_contained(cmd: &mut Command) -> io::Result<(Job, Child)> {
    spawn_in_job(cmd, String::new(), true)
}

// Start suspended so even the command interpreter cannot create children outside the job.
fn spawn_in_job(cmd: &mut Command, name: String, kill: bool) -> io::Result<(Job, Child)> {
    let encoded = wide(&name);
    let label = if name.is_empty() { std::ptr::null() } else { encoded.as_ptr() };
    unsafe {
        let raw = CreateJobObjectW(std::ptr::null(), label);
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        let job = Job {
            handle: OwnedHandle::from_raw_handle(raw),
            name,
        };
        job.kill_on_close(kill)?;
        let mut child = cmd
            .creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW)
            .spawn()?;
        if AssignProcessToJobObject(raw, child.as_raw_handle()) == 0
            || ResumeThread(child.main_thread_handle().as_raw_handle()) == u32::MAX
        {
            let err = io::Error::last_os_error();
            let _ = child.kill();
            let _ = child.wait();
            return Err(err);
        }
        Ok((job, child))
    }
}

// Basalt reads these four against the config folder and every other path against its own working
// folder. For the rest, only a file that exists beside the config, and not in `cwd`, is rewritten.
fn absolute_paths(options: &mut serde_json::Map<String, Value>, folder: &Path, cwd: &Path) {
    for (key, value) in options {
        let key = key.trim().to_lowercase().replace('_', "-");
        let key = key.trim_start_matches("--");
        if key == "alias" {
            continue;
        }
        let declared = matches!(key, "model" | "image-dir" | "tokenizer" | "ablate");
        let items = match value {
            Value::Array(items) => items.iter_mut().collect(),
            item => vec![item],
        };
        for item in items {
            let Some(text) = item.as_str().filter(|s| !s.trim().is_empty() && !s.starts_with('~')) else {
                continue;
            };
            let full = folder.join(text);
            if Path::new(text).is_relative()
                && (declared || full.is_file() && !cwd.join(text).exists())
            {
                *item = json!(full);
            }
        }
    }
}

fn llama_context(context: &Value) -> u64 {
    context.as_u64().filter(|n| (256..=16_777_216).contains(n)).unwrap_or(16_384)
}

fn check_tuning(args: &[String], help: &str) -> Result<(), String> {
    for arg in args.iter().filter(|s| s.starts_with("--") || *s == "draft-mtp") {
        if !help.split(|c: char| c.is_whitespace() || ",[]|".contains(c)).any(|s| s == arg) {
            return Err(format!("Cannot confirm {arg} in this llama.cpp build. Update llama.cpp or reset this model's settings in Settings > Engine > Model settings."));
        }
    }
    Ok(())
}

// The saved per-model settings for one engine, or none.
fn tuning_for(engine: &str, file: &str) -> Value {
    let config = read_json(&data().join("connections.json")).unwrap_or_default();
    config[engine].get(file).cloned().unwrap_or_else(|| json!({}))
}
fn command(file: &str) -> Result<Command, String> {
    let port = u64::from(crate::connection::port());
    let (model, scanned) = if file.starts_with("scan/") {
        let (row, path) = crate::scan::lookup(file)?;
        (row, Some(path))
    } else {
        let row = models().into_iter().find(|m| m["file"] == file)
            .ok_or("Model no longer available. Refresh the picker.")?;
        (row, None)
    };
    if model["engine"] == "llama.cpp" {
        let exe = crate::engine_installer::llama()?;
        let mut cmd = Command::new(&exe);
        let weights = match scanned { Some(path) => path, None => required("gguf")?.join(file) };
        cmd.args(crate::engine_installer::llama_args(&exe)).arg("-m").arg(weights).args([
            "--host",
            "127.0.0.1",
            "--port",
            &port.to_string(),
            "--parallel",
            "1",
        ]);
        let config = read_json(&data().join("connections.json")).unwrap_or_default();
        let profile = &config["llamaTuning"][file];
        if profile.get("context").is_none() {
            cmd.arg("--ctx-size").arg(llama_context(&crate::adapters::settings()["context"]).to_string());
        }
        if !profile.is_null() {
            let args = crate::connection::tuning_args(profile)?;
            if args.iter().any(|s| s.starts_with("--") && s != "--ctx-size") {
                let help_args = [crate::engine_installer::llama_args(&exe), &["--help"]].concat();
                let (_, help) = crate::engine_installer::run(&exe, &help_args, 10)?;
                check_tuning(&args, &help)?;
            }
            cmd.args(args);
        }
        return Ok(cmd);
    }
    if model["engine"] == "Strata" {
        let mut profile = required("profiles")?.join(file);
        let mut launch = read_json(&profile).ok_or("Unreadable Strata profile")?;
        if launch["port"].as_u64().unwrap_or(port) != port
            || launch["host"]
                .as_str()
                .is_some_and(|h| h != "127.0.0.1" && h != "localhost")
        {
            return Err(format!("Expected a loopback Strata profile on port {port}."));
        }
        if file.contains(['%', '!', '"', '&', '|', '^', '<', '>', '\r', '\n']) {
            return Err("Unsupported profile filename".into());
        }
        // Settings go into a copy, so Strata's own profile stays as Strata wrote it.
        let tuning = crate::connection::engine_tuning(&tuning_for("strataTuning", file), true)?;
        if !tuning.is_empty() {
            let args = launch["args"].as_array_mut().ok_or("This Strata profile has no launch arguments")?;
            for (flag, value) in tuning {
                let (flag, value) = (format!("--{flag}"), json!(value.as_str().map_or_else(|| value.to_string(), String::from)));
                match args.iter().position(|a| a == flag.as_str()) {
                    Some(i) if i + 1 < args.len() => args[i + 1] = value,
                    _ => args.extend([json!(flag), value]),
                }
            }
            profile = data().join("selected-strata.json");
            fs::write(&profile, launch.to_string()).map_err(|e| e.to_string())?;
        }
        let launcher = required("strata")?;
        let dir = required("strataData")?;
        for v in [&launcher, &profile] {
            if v.to_string_lossy()
                .contains(['%', '!', '"', '&', '|', '^', '<', '>', '\r', '\n'])
            {
                return Err("Unsupported launcher path".into());
            }
        }
        let mut cmd = Command::new(crate::connection::windows_tool("cmd.exe"));
        cmd.current_dir(&dir)
            .env("STRATA_DATA_DIR", &dir)
            .args(["/d", "/v:off", "/s", "/c"])
            .raw_arg(format!(
                r#"""{}" serve --profile "{}"""#,
                launcher.display(),
                profile.display()
            ));
        return Ok(cmd);
    }
    // Do not adopt configuration or launch scripts from a scanned folder.
    let folder = if scanned.is_some() { data().to_owned() } else { required("models")? };
    let exe = required("basalt")?;
    let bin = exe.parent().ok_or("Invalid binary path")?;
    let cwd = if bin.ends_with("bin") {
        bin.parent().unwrap_or(bin)
    } else {
        bin
    };
    let weights = scanned.clone().unwrap_or_else(|| folder.join(file));
    let mut path = folder.join("basalt_config.json");
    let mut config = if scanned.is_none() && path.exists() {
        read_json(&path).ok_or("Unreadable Basalt config")?
    } else {
        json!({})
    };
    if config["server"]["host"]
        .as_str()
        .is_some_and(|v| v != "127.0.0.1" && v != "localhost")
        || config["server"]["port"].as_u64().unwrap_or(port) != port
    {
        return Err(format!("Expected Basalt on loopback port {port}."));
    }
    let rows = config["models"].as_array();
    let chosen = rows.and_then(|a| {
        a.iter().find(|r| {
            r["model"]
                .as_str()
                .is_some_and(|s| Path::new(s).file_name() == weights.file_name())
        })
    });
    let tuning = crate::connection::engine_tuning(&tuning_for("basaltTuning", file), false)?;
    if chosen.is_none() || rows.unwrap().len() != 1 || !tuning.is_empty() {
        let mut row = chosen
            .cloned()
            .unwrap_or_else(|| json!({"max-context":131072}));
        row["model"] = json!(weights);
        for (flag, value) in tuning {
            row[flag] = value;
        }
        config["models"] = json!([row]);
        // The copy lives in another folder, so relative paths need their original base.
        for section in ["/server", "/engine", "/models/0"] {
            if let Some(options) = config.pointer_mut(section).and_then(Value::as_object_mut) {
                absolute_paths(options, &folder, cwd);
            }
        }
        if config["server"].is_null() {
            config["server"] = json!({"host":"127.0.0.1","port":port})
        }
        path = data().join("selected-basalt.json");
        fs::write(&path, config.to_string()).map_err(|e| e.to_string())?;
    }
    let mut cmd = Command::new(&exe);
    cmd.current_dir(cwd)
    .env("PYTHONDONTWRITEBYTECODE", "1")
    .env("USERPROFILE", &folder)
    .env("TEMP", &folder)
    .env("TMP", &folder)
    .args(["serve", "--config"])
    .arg(path);
    Ok(cmd)
}
impl State {
    fn set(&mut self, next: Option<Process>) -> Option<Process> {
        self.epoch += 1;
        mem::replace(&mut self.running, next)
    }
    fn report(&self, pid: Option<u32>) -> Value {
        json!({"busy":self.changing,"releasing":self.releasing.is_some(),"pid":pid,
            "attached":self.running.as_ref().is_some_and(|p|!matches!(p.owner,Owner::Spawned(..))),
            "file":self.running.as_ref().map(|p|&p.file),"id":self.running.as_ref().and_then(|p|p.id.as_ref())})
    }
}
impl Manager {
    const fn new() -> Self {
        Self {
            operation: Mutex::new(()),
            state: Mutex::new(State {
                running: None,
                releasing: None,
                checked: false,
                changing: false,
                epoch: 0,
            }),
        }
    }
    fn state(&self) -> Result<MutexGuard<'_, State>, String> {
        self.state.lock().map_err(|_| "Manager unavailable".into())
    }
    fn operation(&self) -> Result<MutexGuard<'_, ()>, String> {
        self.operation.lock().map_err(|_| "Manager unavailable".into())
    }
    // Callers hold `operation`.
    fn discover(&self) -> Result<(), String> {
        {
            let state = self.state()?;
            if state.checked || state.running.is_some() {
                return Ok(());
            }
        }
        let found = Process::retained().or_else(Process::external);
        let mut state = self.state()?;
        state.checked = true;
        if found.is_some() {
            state.set(found);
        }
        Ok(())
    }
    // Callers hold `operation`.
    fn change(&self, next: Option<String>) -> Result<(), String> {
        fs::create_dir_all(data()).map_err(|e| e.to_string())?;
        let prepared = next.as_deref().map(command).transpose()?;
        self.state()?.changing = true;
        let result = self.replace(next.zip(prepared));
        self.state()?.changing = false;
        result
    }
    fn replace(&self, next: Option<(String, Command)>) -> Result<(), String> {
        let taken = self.state()?.set(None);
        if let Some(mut process) = taken {
            let external = matches!(process.owner, Owner::External(_));
            if let Err(reason) = process.shutdown() {
                self.state()?.set(Some(process));
                return Err(reason);
            }
            self.state()?.releasing = Some(process.baseline);
            if next.is_some() && external && !free() {
                return Err(
                    "Model unloaded. Close the external server on port 8080 before switching."
                        .into(),
                );
            }
        }
        // Shutdown already confirmed process exit or external model unload. Only a
        // replacement needs the port and VRAM. Other apps can keep the GPU busy.
        if next.is_none() {
            self.state()?.releasing = None;
            return Ok(());
        }
        let releasing = self.state()?.releasing;
        if let Some(before) = releasing {
            let until = Instant::now() + Duration::from_secs(45);
            let mut last = None;
            let mut stable = 0;
            loop {
                let used = gpu();
                if used
                    .zip(last)
                    .is_some_and(|(now, previous)| now.abs_diff(previous) <= 32)
                {
                    stable += 1
                } else {
                    stable = 0
                }
                last = used;
                let released = match before {
                    Some(baseline) => used.is_some_and(|now| now <= baseline + 384),
                    None => used.is_none() || stable >= 2,
                };
                if free() && released {
                    self.state()?.releasing = None;
                    break;
                }
                if Instant::now() >= until {
                    return Err(
                        "Still waiting for port 8080 or VRAM. Close other GPU workloads and retry."
                            .into(),
                    );
                }
                thread::sleep(Duration::from_millis(600));
            }
        }
        if let Some((file, mut cmd)) = next {
            if !free() {
                return Err("Port 8080 is occupied. Close the external server first.".into());
            }
            let baseline = gpu();
            let log = fs::File::create(data().join("engine.log")).map_err(|e| e.to_string())?;
            cmd.stdout(log.try_clone().map_err(|e| e.to_string())?)
                .stderr(log);
            let (job, child) = spawn(&mut cmd).map_err(|e| e.to_string())?;
            self.state()?.set(Some(Process {
                owner: Owner::Spawned(job, child),
                file,
                baseline,
                started: Instant::now(),
                id: None,
            }));
        }
        Ok(())
    }
    fn status(&self) -> Result<Value, String> {
        let (mut status, epoch) = {
            let mut state = self.state()?;
            let mut pid = None;
            let mut gone = false;
            if let Some(p) = &mut state.running {
                if p.owner.alive() {
                    pid = p.owner.listener_pid();
                    if pid.is_none() && p.id.take().is_some() {
                        return Err("Engine listener disconnected.".into());
                    }
                } else {
                    gone = true
                }
            }
            if gone {
                state.set(None);
                let log = fs::read_to_string(data().join("engine.log")).unwrap_or_default();
                return Err(match failure(&log) {
                    Some(line) => format!(r"Engine exited: {}. See data\engine.log.", line.trim_end_matches('.')),
                    None => r"Engine exited or disconnected. See data\engine.log.".into(),
                });
            }
            (state.report(pid), state.epoch)
        };
        if let Some(file) = status["file"].as_str().map(str::to_owned) {
            if status["id"].is_null() {
                let found = if status["pid"].is_null() {
                    Ok(None)
                } else {
                    transport::ready(file.to_lowercase().ends_with(".basalt"))
                };
                let mut state = self.state()?;
                if state.epoch == epoch {
                    let id = found?;
                    if let Some(p) = &mut state.running {
                        if id.is_none()
                            && p.started.elapsed() > Duration::from_secs(360)
                            && matches!(p.owner, Owner::Spawned(..))
                        {
                            return Err(r"Startup timed out. See data\engine.log.".into());
                        }
                        status["id"] = json!(id);
                        p.id = id;
                    }
                }
            }
            if !status["id"].is_null() {
                details(&file, &mut status);
            }
            // A switch during those requests makes this reply stale.
            let state = self.state()?;
            if state.epoch != epoch {
                status = state.report(None);
            }
        }
        hardware(&mut status);
        Ok(status)
    }
}
// Prefer the engine's own reading: it names the right card and covers AMD under Strata.
fn hardware(status: &mut Value) {
    if status["vramTotal"].is_null() {
        let found = memory()
            .map(|(used, total)| (used, total, "NVIDIA driver"))
            .or_else(|| Some((adapter_used()?, crate::engine_installer::gpu().vram, "Windows GPU counter")))
            .filter(|v| v.1 > 0);
        status["vram"] = json!(found.map(|v| v.0));
        status["vramTotal"] = json!(found.map(|v| v.1));
        status["vramSource"] = json!(found.map(|v| v.2));
    }
    let ram = ram();
    status["ram"] = json!(ram.map(|v| v.0));
    status["ramTotal"] = json!(ram.map(|v| v.1));
}
/// Dedicated GPU memory in use in MiB, from the Windows counter Task Manager shows. Covers AMD and Intel.
/// shortcut: takes the busiest adapter, not the one the engine runs on; match by LUID if a PC has two big cards.
fn adapter_used() -> Option<u64> {
    use windows_sys::Win32::System::Performance::*;
    // The query stays open for the app's life. Handles are kept as usize because raw pointers aren't Send.
    static COUNTER: OnceLock<Option<Mutex<(usize, usize)>>> = OnceLock::new();
    let handles = COUNTER
        .get_or_init(|| unsafe {
            let (mut query, mut counter) = (std::ptr::null_mut(), std::ptr::null_mut());
            let path = wide(r"\GPU Adapter Memory(*)\Dedicated Usage");
            (PdhOpenQueryW(std::ptr::null(), 0, &mut query) == 0
                && PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) == 0)
                .then(|| Mutex::new((query as usize, counter as usize)))
        })
        .as_ref()?
        .lock()
        .ok()?;
    let (query, counter) = (handles.0 as PDH_HQUERY, handles.1 as PDH_HCOUNTER);
    unsafe {
        if PdhCollectQueryData(query) != 0 {
            return None;
        }
        let (mut size, mut count) = (0u32, 0u32);
        let probe = PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut size, &mut count, std::ptr::null_mut());
        if probe != PDH_MORE_DATA {
            return None;
        }
        // The buffer holds the items followed by their names. u64 keeps it aligned.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let items = buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        if PdhGetFormattedCounterArrayW(counter, PDH_FMT_LARGE, &mut size, &mut count, items) != 0 {
            return None;
        }
        std::slice::from_raw_parts(items, count as usize)
            .iter()
            .filter(|item| item.FmtValue.CStatus <= 1)
            .map(|item| item.FmtValue.Anonymous.largeValue.max(0) as u64 / MIB)
            .max()
    }
}
fn engine_hardware(status: &mut Value, reply: &Value) {
    if let Some((used, total)) = crate::adapters::engine_memory(reply) {
        status["vram"] = json!(used);
        status["vramTotal"] = json!(total);
        status["vramSource"] = json!("engine");
    }
}
// Log a change once. Polling repeats the same answer every few seconds.
fn note_missing(status: &Value) {
    static LAST: Mutex<String> = Mutex::new(String::new());
    let found = status["missing"]
        .as_array()
        .filter(|a| !a.is_empty())
        .map(|_| format!("{} did not report {}. Using fallback values.", status["id"], status["missing"]));
    let Ok(mut last) = LAST.lock() else { return };
    let text = found.unwrap_or_default();
    if *last == text {
        return;
    }
    if !text.is_empty() {
        let path = data().join("pumice.log");
        let full = fs::metadata(&path).is_ok_and(|m| m.len() > 256 * 1024);
        let file = fs::OpenOptions::new().create(true).append(!full).write(true).truncate(full).open(path);
        if let Ok(mut file) = file {
            let _ = writeln!(file, "{} warning: {text}", crate::utc_stamps().0);
        }
    }
    *last = text;
}
fn details(file: &str, status: &mut Value) {
    use crate::adapters::{self, EngineAdapter, Kind};
    let kind = adapters::native(file);
    if kind == Kind::Llama {
        status["caps"] = kind.capabilities();
        status["caps"]["unload"] = json!(true);
        if let Ok(props) = adapters::props() {
            status["context"] = props["default_generation_settings"]["n_ctx"].clone();
            status["caps"]["vision"] = props["modalities"]["vision"].clone();
        }
        if status["context"].is_null() {
            status["context"] = json!(4096);
            status["missing"] = json!(["context"]);
        }
    } else {
        let reply = transport::status().unwrap_or_default();
        adapters::status_fields(kind, status, &reply);
        engine_hardware(status, &reply);
        status["caps"]["efforts"] = adapters::efforts(
            &transport::models().unwrap_or_default(),
            status["id"].as_str().unwrap_or(""),
        );
    }
    note_missing(status);
}

// NSIS exits the app directly, bypassing the normal quit command.
pub fn retain_for_update() -> Result<(), String> {
    let state = MANAGER.state()?;
    if state.changing || state.releasing.is_some() {
        return Err("Wait for the engine switch to finish.".into());
    }
    if let Some(process) = &state.running {
        process.keep()?;
    }
    Ok(())
}

// Runs on the main thread when the window closes, so it makes no requests.
pub fn holds_model() -> bool {
    if let Some(k) = crate::adapters::endpoint() {
        use crate::adapters::EngineAdapter;
        return k.capabilities()["unload"] == true
            && crate::adapters::status().map_or(true, |s| s["busy"] == true || s["id"].is_string());
    }
    MANAGER.state().map_or(true, |mut s| {
        s.changing || s.releasing.is_some() || s.running.as_mut().is_some_and(|p| p.owner.alive())
    })
}
#[tauri::command]
pub async fn quit(app: tauri::AppHandle, keep: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::hermes::stop();
        if !keep {
            return change(&app, None).map(|_| app.exit(0));
        }
        let _operation = MANAGER.operation()?;
        if crate::adapters::endpoint().is_none() {
            let mut state = MANAGER.state()?;
            if let Some(engine) = &state.running {
                engine.keep()?
            }
            state.set(None);
        }
        // Tauri removes the tray icon on the way out.
        app.exit(0);
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
// Tray updates wait for the main thread, so they stay outside the engine locks.
fn change(app: &tauri::AppHandle, file: Option<String>) -> Result<(), String> {
    crate::desktop::tray_busy(app, file.is_none());
    let result = MANAGER.operation().and_then(|_operation| match crate::adapters::endpoint() {
        Some(k) => crate::adapters::change(k, file),
        None => MANAGER.change(file),
    });
    if let Ok(status) = snapshot() {
        crate::desktop::tray_status(app, &status);
    }
    result
}

// Serialize the final check and removal with managed launch, switch and reattachment.
pub(crate) fn with_idle_model<T>(
    file: &str,
    action: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let _operation = MANAGER
        .operation
        .try_lock()
        .map_err(|_| "Engine busy. Retry after the current operation.")?;
    if crate::adapters::endpoint().is_some() {
        // An API model ID alone cannot establish which local file is in use.
        if crate::adapters::status()?["file"].is_string() {
            return Err(crate::uninstall::IN_USE.into());
        }
    } else {
        MANAGER.discover()?;
    }
    let active = MANAGER.state()?.running.as_ref().map(|p| p.file.clone());
    if let Some(active) = active {
        crate::uninstall::check_active(file, Some(&active))?;
    } else if listener::listener().is_some() {
        // The listener may have started after initial discovery.
        if !matches!(transport::identify(), Some((_, _, false))) {
            return Err(crate::uninstall::IN_USE.into());
        }
    }
    action()
}

pub fn current_kind() -> Option<crate::adapters::Kind> {
    if let Some(k) = crate::adapters::endpoint() {
        return Some(k);
    }
    let m = MANAGER.state().ok()?;
    Some(crate::adapters::native(&m.running.as_ref()?.file))
}
pub fn require_running() -> Result<(), String> {
    if crate::adapters::endpoint().is_some() {
        return crate::adapters::running();
    }
    let mut m = MANAGER.state()?;
    if m.changing {
        return Err("Engine is switching. Retry when it finishes.".into());
    }
    let p = m.running.as_mut().ok_or("Engine offline")?;
    if p.id.is_none() || !p.owner.alive() || !p.owner.owns_listener() {
        return Err("Engine unavailable".into());
    }
    Ok(())
}
#[tauri::command]
pub async fn control(app: tauri::AppHandle, file: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || change(&app, file))
        .await
        .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn inspect(app: tauri::AppHandle) -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let status = snapshot()?;
        crate::desktop::tray_status(&app, &status);
        Ok(status)
    })
    .await
    .map_err(|e| e.to_string())?
}
pub fn snapshot() -> Result<Value, String> {
    if let Some(kind) = crate::adapters::endpoint() {
        let mut s = crate::adapters::status()?;
        if s["id"].is_string() && s["busy"] != true {
            if let Some(reply) = crate::adapters::poll(kind) {
                engine_hardware(&mut s, &reply);
            }
            note_missing(&s);
        }
        hardware(&mut s);
        return Ok(s);
    }
    // A switch in progress already knows its engine. Do not wait for it.
    if let Ok(_operation) = MANAGER.operation.try_lock() {
        MANAGER.discover()?;
    }
    MANAGER.status()
}

// The engine's first error names the cause, such as a corrupt model; later ones only say it is exiting.
fn failure(log: &str) -> Option<String> {
    // llama.cpp prefixes "0.00.239.855 E " to each line; E marks an error, so those come first.
    let lines = || log.lines().map(|l| l.trim().trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' '))
        .filter(|l| !l.to_lowercase().contains("exiting"));
    let line = lines().find_map(|l| l.strip_prefix("E ")).or_else(|| lines().find(|l| {
        let l = l.to_lowercase();
        l.contains("error") || l.contains("failed") || l.contains("invalid")
    }))?;
    Some(line.chars().take(240).collect())
}

#[cfg(test)]
mod tests {
    #[test]
    fn exit_names_the_engine_error() {
        let log = "0.00.100.000 W ggml_cuda_init: failed to load optional library\n0.00.100.000 I load_tensors: loading\n0.00.239.001 E gguf_init_from_file_impl: invalid magic characters: 'inva', expected 'GGUF'\n0.00.239.855 E srv server_run_i: exiting due to model loading error";
        assert_eq!(super::failure(log).unwrap(), "gguf_init_from_file_impl: invalid magic characters: 'inva', expected 'GGUF'");
        assert_eq!(super::failure("all good"), None);
        assert_eq!(super::failure("load: failed to open model.gguf").unwrap(), "load: failed to open model.gguf");
    }
    use super::*;
    #[test]
    fn smbios_ram_counts_filled_slots() {
        // A type 17 entry 0x28 bytes long: size at 0x0C, speed at 0x15, configured speed at 0x20, no strings.
        let stick = |size: u16, speed: u16, configured: u16| {
            let mut s = vec![0u8; 0x28];
            s[0] = 17;
            s[1] = 0x28;
            s[0x0C..0x0E].copy_from_slice(&size.to_le_bytes());
            s[0x15..0x17].copy_from_slice(&speed.to_le_bytes());
            s[0x20..0x22].copy_from_slice(&configured.to_le_bytes());
            s.extend([0, 0]);
            s
        };
        let table = [stick(16384, 3600, 3200), stick(0, 0, 0), stick(16384, 3600, 3200), vec![127, 4, 0, 0, 0, 0]].concat();
        assert_eq!(smbios_ram(&table), Some(51.2e9));
        assert_eq!(smbios_ram(&[stick(32768, 5600, 0), vec![127, 4, 0, 0, 0, 0]].concat()), Some(44.8e9));
        assert_eq!(smbios_ram(&[]), None);
    }
    #[test]
    #[ignore = "reads this PC's firmware"]
    fn ram_bandwidth_reads_this_pc() {
        let rate = ram_bandwidth().expect("SMBIOS memory devices");
        println!("RAM {:.1} GB/s", rate / 1e9);
        assert!(rate > 10e9);
    }
    #[test]
    fn local_catalog() {
        let _shared = crate::connection::SHARED.lock().unwrap();
        let rows = models();
        println!("{rows:?}");
        for m in rows {
            command(m["file"].as_str().unwrap()).unwrap();
        }
        assert!(command("../bad").is_err());
    }
    #[test]
    fn unsupported_mtp_is_reported_before_switching() {
        let args = crate::connection::tuning_args(&json!({"draft":3})).unwrap();
        assert!(check_tuning(&args, "--spec-type none,draft-simple --spec-draft-n-max N").is_err());
        assert!(check_tuning(&args, "--spec-type none,draft-mtp,draft-simple --spec-draft-n-max N").is_ok());
    }
    #[test]
    fn gguf_models_start_with_the_managed_engine() {
        let _shared = crate::connection::SHARED.lock().unwrap();
        let (home, models) = (data().join("engines").join("llama.cpp"), crate::connection::default_gguf());
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&models).unwrap();
        fs::write(models.join("tiny.gguf"), "").unwrap();
        assert!(crate::connection::path("llamaBinary").is_none());
        if let Err(missing) = command("tiny.gguf") {
            assert_eq!(missing, crate::engine_installer::NO_LLAMA);
        }
        fs::write(home.join("pumice-engine.json"), "{}").unwrap();
        fs::write(home.join("llama.exe"), "").unwrap();
        let newer = command("tiny.gguf").unwrap();
        fs::write(home.join("llama-server.exe"), "").unwrap();
        let usual = command("tiny.gguf").unwrap();
        fs::remove_dir_all(&home).unwrap();
        fs::remove_dir_all(&models).unwrap();
        assert_eq!(newer.get_program(), home.join("llama.exe"));
        assert_eq!(newer.get_args().take(2).collect::<Vec<_>>(), ["serve", "-m"]);
        assert_eq!(usual.get_program(), home.join("llama-server.exe"));
        assert_eq!(usual.get_args().next().unwrap(), "-m");
        for cmd in [usual, newer] {
            let args = cmd.get_args().map(|a| a.to_str().unwrap()).collect::<Vec<_>>();
            assert!(args.ends_with(&["--host", "127.0.0.1", "--port", &crate::connection::port().to_string(), "--parallel", "1", "--ctx-size", "16384"]));
        }
        assert_eq!(llama_context(&json!(0)), 16384);
        assert_eq!(llama_context(&json!(32768)), 32768);
    }
    #[test]
    fn missing_settings_are_named_as_on_screen() {
        for key in ["models", "profiles", "strata", "strataData", "basalt", "llamaBinary"] {
            let label = crate::connection::label(key);
            assert_ne!(label, key);
            if let Err(text) = required(key) {
                assert!(text.contains(label) && !text.contains("strataData") && !text.contains("llamaBinary"), "{text}");
            }
        }
    }
    #[test]
    fn copied_config_paths() {
        let root = std::env::temp_dir().join(format!("pumice-config-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (folder, cwd) = (root.join("models"), root.join("app"));
        fs::create_dir_all(folder.join("side")).unwrap();
        fs::create_dir_all(&cwd).unwrap();
        for name in ["side/mmproj.gguf", "draft.gguf", "steer.gguf", "both.txt", "name"] {
            fs::write(folder.join(name), "").unwrap();
        }
        fs::write(cwd.join("both.txt"), "").unwrap();
        let mut entry = json!({
            "model":"later.basalt", "alias":"name", "tokenizer":"tok", "--ablate":"missing.gguf",
            "image_dir":["shots", r"C:\pictures"], "mmproj":"side/mmproj.gguf", "draft-model":"draft.gguf",
            "control-vector-scaled":["steer.gguf", 0.5], "expert-profile":"both.txt",
            "draft-vocab":"none", "vision":"dynamic", "kv":"int8", "max-context":131072, "home":"~/x"
        });
        let original = entry.clone();
        absolute_paths(entry.as_object_mut().unwrap(), &folder, &cwd);
        let at = |name: &str| json!(folder.join(name));
        assert_eq!(entry["model"], at("later.basalt"));
        assert_eq!(entry["tokenizer"], at("tok"));
        assert_eq!(entry["--ablate"], at("missing.gguf"));
        assert_eq!(entry["image_dir"], json!([folder.join("shots"), r"C:\pictures"]));
        assert_eq!(entry["mmproj"], at("side/mmproj.gguf"));
        assert_eq!(entry["draft-model"], at("draft.gguf"));
        assert_eq!(entry["control-vector-scaled"], json!([folder.join("steer.gguf"), 0.5]));
        for key in ["alias", "expert-profile", "draft-vocab", "vision", "kv", "max-context", "home"] {
            assert_eq!(entry[key], original[key], "{key}");
        }
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn fixture_server() {
        let Ok(delay) = std::env::var("PUMICE_TEST_CHILD") else {
            return;
        };
        let delay = Duration::from_millis(delay.parse().unwrap());
        use std::io::Read;
        let server = TcpListener::bind(("127.0.0.1", crate::connection::port())).unwrap();
        for socket in server.incoming() {
            let mut socket = socket.unwrap();
            let mut request = [0; 4096];
            let count = socket.read(&mut request).unwrap();
            if count == 0 {
                continue;
            }
            thread::sleep(delay);
            let body = r#"{"data":[{"id":"fixture-128k","status":{"value":"loaded"}}]}"#;
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        }
    }
    #[test]
    fn loopback_lifecycle() {
        assert!(free(), "Test port is taken");
        let controller = Manager::new();
        let launch = |file: &str, delay: u64| {
            let mut cmd = Command::new(crate::connection::windows_tool("cmd.exe"));
            cmd.args(["/d", "/c"])
                .arg(std::env::current_exe().unwrap())
                .args(["--exact", "engine::tests::fixture_server"])
                .env("PUMICE_TEST_CHILD", delay.to_string())
                .env("PUMICE_TEST_PORT", crate::connection::port().to_string())
                .stdout(Stdio::null());
            let (job, child) = spawn(&mut cmd).unwrap();
            controller.state().unwrap().set(Some(Process {
                owner: Owner::Spawned(job, child),
                baseline: gpu(),
                file: file.to_owned(),
                started: Instant::now(),
                id: None,
            }));
            for _ in 0..50 {
                if !free() {
                    return;
                }
                thread::sleep(Duration::from_millis(100))
            }
            panic!("Fixture never listened")
        };
        for file in ["launch/fixture.json", "fixture.basalt"] {
            launch(file, 0);
            assert_eq!(controller.status().unwrap()["id"], "fixture-128k");
            controller.state().unwrap().running.as_ref().unwrap().keep().unwrap();
            let mut state = controller.state().unwrap();
            state.set(None);
            state.set(Process::retained());
            assert!(state.running.is_some(), "Retained job not recoverable");
            drop(state);
            assert_eq!(controller.status().unwrap()["id"], "fixture-128k");
            controller.change(None).unwrap();
            assert!(controller.state().unwrap().releasing.is_none());
            assert!(free());
        }

        // Every reply takes 700 ms here. Neither a poll nor a switch may hold the state meanwhile.
        let worst_wait = |work: &(dyn Fn() + Sync)| {
            thread::scope(|scope| {
                let task = scope.spawn(work);
                let (mut worst, mut switching) = (Duration::ZERO, false);
                while !task.is_finished() {
                    let asked = Instant::now();
                    switching |= controller.state().unwrap().changing;
                    worst = worst.max(asked.elapsed());
                    thread::sleep(Duration::from_millis(5));
                }
                task.join().unwrap();
                (worst, switching)
            })
        };
        launch("fixture.basalt", 700);
        let started = Instant::now();
        let (worst, _) = worst_wait(&|| assert_eq!(controller.status().unwrap()["id"], "fixture-128k"));
        assert!(started.elapsed() > Duration::from_millis(700));
        assert!(worst < Duration::from_millis(300), "Poll held the state for {worst:?}");
        let (worst, switching) = worst_wait(&|| controller.change(None).unwrap());
        assert!(switching);
        assert!(worst < Duration::from_millis(300), "Switch held the state for {worst:?}");
        assert!(free() && controller.status().unwrap()["busy"] == false);

        // Retry quit after a failed switch. Another app now owns the port and
        // the GPU need not return to the old launch baseline.
        let _other_server = TcpListener::bind(("127.0.0.1", crate::connection::port())).unwrap();
        controller.state().unwrap().releasing = Some(Some(0));
        controller.change(None).unwrap();
        let state = controller.state().unwrap();
        assert!(state.releasing.is_none() && !state.changing && state.running.is_none());
        assert!(!free());
    }
    #[test]
    fn retained_lifecycle() {
        let mut cmd = Command::new(crate::connection::windows_tool("ping.exe"));
        cmd.args(["-n", "15", "127.0.0.1"]).stdout(Stdio::null());
        let (job, child) = spawn(&mut cmd).unwrap();
        let root = listener::open(child.id(), true).unwrap();
        let process = Process {
            owner: Owner::Spawned(job, child),
            file: "test.basalt".into(),
            baseline: Some(42),
            id: None,
            started: Instant::now(),
        };
        process.keep().unwrap();
        drop(process);
        thread::sleep(Duration::from_millis(200));
        assert!(listener::alive(&root));
        let mut recovered = Process::retained().expect("Lost job after keep");
        assert_eq!(recovered.baseline, Some(42));
        recovered.shutdown().unwrap();
        thread::sleep(Duration::from_millis(250));
        assert!(!listener::alive(&root))
    }
    #[test]
    #[ignore = "Read-only probe of a running local engine. Set PUMICE_TEST_PORT=8080"]
    fn attach_live() {
        let config = std::env::var_os("PUMICE_TEST_CONNECTIONS")
            .expect("Set PUMICE_TEST_CONNECTIONS to the disposable launcher's connections.json");
        fs::create_dir_all(data()).unwrap();
        fs::copy(config, data().join("connections.json")).unwrap();
        let mut process = Process::external().expect("Expected known local engine");
        assert!(process.owner.alive() && process.owner.owns_listener());
        if let Owner::External(identity) = process.owner {
            let _handle = identity
                .verified_handle(process.file.ends_with(".basalt"))
                .unwrap();
        }
        println!("Attached {}: {:?}", process.file, process.id);
        process.keep().unwrap();
        assert!(process.owner.alive())
    }
    #[test]
    fn hardware_and_job() {
        assert!(gpu().is_none_or(|n| total().is_some_and(|t| t >= n)) && ram().is_some_and(|(used, total)| used > 0 && total >= used));
        // Any card with a WDDM driver has this counter. Two reads check the query can be reused.
        let (first, second) = (adapter_used(), adapter_used());
        assert!(first.is_some() && second.is_some_and(|mib| mib <= crate::engine_installer::gpu().vram), "{first:?} {second:?}");
        let mut cmd = Command::new(crate::connection::windows_tool("ping.exe"));
        cmd.args(["-t", "127.0.0.1"]).stdout(Stdio::null());
        let (job, mut child) = spawn(&mut cmd).unwrap();
        thread::sleep(Duration::from_millis(150));
        assert!(child.try_wait().unwrap().is_none());
        drop(job);
        for _ in 0..30 {
            if child.try_wait().unwrap().is_some() {
                return;
            }
            thread::sleep(Duration::from_millis(100))
        }
        let _ = child.kill();
        panic!("Child survived job closure")
    }
}
