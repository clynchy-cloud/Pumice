use crate::{data, listener, models, read_json, transport};
use serde_json::{json, Value};
use std::{
    fs, io, mem,
    net::TcpListener,
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::{ChildExt, CommandExt},
    },
    path::Path,
    process::{Child, Command, Stdio},
    sync::{Mutex, OnceLock},
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::{
    JobObjects::*,
    SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX},
    Threading::{ResumeThread, CREATE_NO_WINDOW, CREATE_SUSPENDED},
};

use crate::connection::path;
fn required(key: &str) -> Result<std::path::PathBuf, String> {
    path(key).ok_or_else(|| format!("Configure {key} in Settings > Engine > Advanced paths."))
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
            let sent = safe
                && SetConsoleCtrlHandler(None, 1) != 0
                && GenerateConsoleCtrlEvent(CTRL_C_EVENT, 0) != 0;
            thread::sleep(Duration::from_millis(100));
            FreeConsole();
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
                    m["engine"] == "Basalt-Ada"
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
                        transport::unload(&id)?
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
struct Manager {
    running: Option<Process>,
    releasing: Option<Option<u64>>,
    checked: bool,
}
static MANAGER: Mutex<Manager> = Mutex::new(Manager {
    running: None,
    releasing: None,
    checked: false,
});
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
pub fn capacity() -> (u64, u64) {
    let gpu = total().unwrap_or(0) * MIB;
    // GlobalMemoryStatusEx writes a structure of the supplied size.
    let ram = unsafe {
        let mut info: MEMORYSTATUSEX = mem::zeroed();
        info.dwLength = mem::size_of_val(&info) as u32;
        if GlobalMemoryStatusEx(&mut info) != 0 { info.ullTotalPhys } else { 0 }
    };
    (gpu, ram)
}
fn ram() -> Option<u64> {
    // The API requires the complete, initialized structure size.
    unsafe {
        let mut info: MEMORYSTATUSEX = mem::zeroed();
        info.dwLength = mem::size_of_val(&info) as u32;
        (GlobalMemoryStatusEx(&mut info) != 0)
            .then(|| (info.ullTotalPhys - info.ullAvailPhys) / MIB)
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
    spawn_in_job(cmd, name, cfg!(test))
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

fn command(file: &str) -> Result<Command, String> {
    let model = models()
        .into_iter()
        .find(|m| m["file"] == file)
        .ok_or("Model no longer available. Refresh the picker.")?;
    if model["engine"] == "llama.cpp" {
        let mut cmd = Command::new(required("llamaBinary")?);
        cmd.arg("-m").arg(required("gguf")?.join(file)).args([
            "--host",
            "127.0.0.1",
            "--port",
            "8080",
        ]);
        return Ok(cmd);
    }
    if model["engine"] == "Strata" {
        let profile = required("profiles")?.join(file);
        let data = read_json(&profile).ok_or("Unreadable Strata profile")?;
        if data["port"].as_u64().unwrap_or(8080) != 8080
            || data["host"]
                .as_str()
                .is_some_and(|h| h != "127.0.0.1" && h != "localhost")
        {
            return Err("Expected a loopback Strata profile on port 8080.".into());
        }
        if file.contains(['%', '!', '"', '&', '|', '^', '<', '>', '\r', '\n']) {
            return Err("Unsupported profile filename".into());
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
    let folder = required("models")?;
    let weights = folder.join(file);
    let mut path = folder.join("basalt_config.json");
    let mut config = if path.exists() {
        read_json(&path).ok_or("Unreadable Basalt config")?
    } else {
        json!({})
    };
    if config["server"]["host"]
        .as_str()
        .is_some_and(|v| v != "127.0.0.1" && v != "localhost")
        || config["server"]["port"].as_u64().unwrap_or(8080) != 8080
    {
        return Err("Expected Basalt on loopback port 8080.".into());
    }
    let rows = config["models"].as_array();
    let chosen = rows.and_then(|a| {
        a.iter().find(|r| {
            r["model"]
                .as_str()
                .is_some_and(|s| Path::new(s).file_name() == weights.file_name())
        })
    });
    if chosen.is_none() || rows.unwrap().len() != 1 {
        let mut row = chosen
            .cloned()
            .unwrap_or_else(|| json!({"max-context":131072}));
        row["model"] = json!(weights);
        config["models"] = json!([row]);
        if config["server"].is_null() {
            config["server"] = json!({"host":"127.0.0.1","port":8080})
        }
        path = data().join("selected-basalt.json");
        fs::write(&path, config.to_string()).map_err(|e| e.to_string())?;
    }
    let exe = required("basalt")?;
    let bin = exe.parent().ok_or("Invalid binary path")?;
    let mut cmd = Command::new(&exe);
    cmd.current_dir(if bin.ends_with("bin") {
        bin.parent().unwrap_or(bin)
    } else {
        bin
    })
    .env("PYTHONDONTWRITEBYTECODE", "1")
    .env("USERPROFILE", &folder)
    .env("TEMP", &folder)
    .env("TMP", &folder)
    .args(["serve", "--config"])
    .arg(path);
    Ok(cmd)
}
impl Manager {
    fn discover(&mut self) {
        if self.checked {
            return;
        }
        self.checked = true;
        if self.running.is_none() {
            self.running = Process::retained().or_else(Process::external);
        }
    }
    fn stop(&mut self) -> Result<(), String> {
        if let Some(p) = self.running.as_mut() {
            p.shutdown()?;
            self.releasing = Some(p.baseline);
            self.running = None;
        }
        Ok(())
    }
    fn change(&mut self, next: Option<String>) -> Result<(), String> {
        fs::create_dir_all(data()).map_err(|e| e.to_string())?;
        let prepared = next.as_deref().map(command).transpose()?;
        let external = self
            .running
            .as_ref()
            .is_some_and(|p| matches!(p.owner, Owner::External(_)));
        self.stop()?;
        if external && !free() {
            if next.is_none() {
                self.releasing = None;
                return Ok(());
            }
            return Err(
                "Model unloaded. Close the external server on port 8080 before switching.".into(),
            );
        }
        if let Some(before) = self.releasing {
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
                    self.releasing = None;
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
        if let (Some(file), Some(mut cmd)) = (next, prepared) {
            if !free() {
                return Err("Port 8080 is occupied. Close the external server first.".into());
            }
            let baseline = gpu();
            let log = fs::File::create(data().join("engine.log")).map_err(|e| e.to_string())?;
            cmd.stdout(log.try_clone().map_err(|e| e.to_string())?)
                .stderr(log);
            let (job, child) = spawn(&mut cmd).map_err(|e| e.to_string())?;
            self.running = Some(Process {
                owner: Owner::Spawned(job, child),
                file,
                baseline,
                started: Instant::now(),
                id: None,
            });
        }
        Ok(())
    }
    fn status(&mut self) -> Result<Value, String> {
        let mut pid = None;
        if let Some(p) = &mut self.running {
            if !p.owner.alive() {
                self.running = None;
                return Err(r"Engine exited or disconnected. See data\engine.log.".into());
            }
            pid = p.owner.listener_pid();
            let owns = pid.is_some();
            if !owns && p.id.take().is_some() {
                return Err("Engine listener disconnected.".into());
            }
            if p.id.is_none() && owns {
                match transport::ready(p.file.to_lowercase().ends_with(".basalt")) {
                    Ok(Some(id)) => p.id = Some(id),
                    Err(e) => return Err(e),
                    _ => (),
                }
            }
            if p.id.is_none()
                && p.started.elapsed() > Duration::from_secs(360)
                && matches!(p.owner, Owner::Spawned(..))
            {
                return Err(r"Startup timed out. See data\engine.log.".into());
            }
        }
        let mut status = json!({"pid":pid,"attached":self.running.as_ref().is_some_and(|p|!matches!(p.owner,Owner::Spawned(..))),
            "file":self.running.as_ref().map(|p|&p.file),"id":self.running.as_ref().and_then(|p|p.id.as_ref()),"vramTotal":total(),"vram":gpu(),"ram":ram()});
        if let Some(p) = self.running.as_ref().filter(|p| p.id.is_some()) {
            use crate::adapters::{self, Kind};
            let kind = adapters::native(&p.file);
            if kind == Kind::Llama {
                use adapters::EngineAdapter;
                status["caps"] = kind.capabilities();
                status["caps"]["unload"] = json!(true);
                if let Ok(props) = adapters::props() {
                    status["context"] = props["default_generation_settings"]["n_ctx"].clone();
                    status["caps"]["vision"] = props["modalities"]["vision"].clone();
                }
                if status["context"].is_null() {
                    status["context"] = json!(4096)
                }
            } else {
                adapters::status_fields(
                    kind,
                    &mut status,
                    &transport::status().unwrap_or_default(),
                );
            }
        }
        Ok(status)
    }
}

// NSIS exits the app directly, bypassing the normal quit command.
pub fn retain_for_update() -> Result<(), String> {
    let manager = MANAGER.lock().map_err(|_| "Engine manager unavailable.")?;
    if manager.releasing.is_some() {
        return Err("Wait for the engine switch to finish.".into());
    }
    if let Some(process) = &manager.running {
        process.keep()?;
    }
    Ok(())
}

pub fn needs_prompt() -> bool {
    if let Some(k) = crate::adapters::endpoint() {
        use crate::adapters::EngineAdapter;
        return k.capabilities()["unload"] == true && crate::adapters::running().is_ok();
    }
    MANAGER
        .try_lock()
        .map_or(true, |m| m.running.is_some() || m.releasing.is_some())
}
#[tauri::command]
pub async fn quit(app: tauri::AppHandle, keep: bool) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(k) = crate::adapters::endpoint() {
            return if keep {
                Ok(())
            } else {
                crate::adapters::change(k, None)
            };
        }
        let mut manager = MANAGER.lock().map_err(|_| "Manager unavailable")?;
        if keep {
            if let Some(engine) = &manager.running {
                engine.keep()?
            }
            manager.running = None;
            Ok(())
        } else {
            manager.change(None)
        }
    })
    .await
    .map_err(|e| e.to_string())??;
    app.exit(0);
    Ok(())
}

// Serialize the final check and removal with managed launch, switch and reattachment.
pub(crate) fn with_idle_model<T>(
    file: &str,
    action: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    let mut manager = MANAGER.try_lock()
        .map_err(|_| "Engine busy. Retry after the current operation.")?;
    if crate::adapters::endpoint().is_some() {
        // An API model ID alone cannot establish which local file is in use.
        if crate::adapters::status()?["file"].is_string() {
            return Err(crate::uninstall::IN_USE.into());
        }
    } else {
        manager.discover();
    }
    if let Some(p) = manager.running.as_ref() {
        crate::uninstall::check_active(file, Some(&p.file))?;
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
    let m = MANAGER.lock().ok()?;
    Some(crate::adapters::native(&m.running.as_ref()?.file))
}
pub fn require_running() -> Result<(), String> {
    if crate::adapters::endpoint().is_some() {
        return crate::adapters::running();
    }
    let mut m = MANAGER.lock().map_err(|_| "Engine busy")?;
    let p = m.running.as_mut().ok_or("Engine offline")?;
    if p.id.is_none() || !p.owner.alive() || !p.owner.owns_listener() {
        return Err("Engine unavailable".into());
    }
    Ok(())
}
#[tauri::command]
pub async fn control(file: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        if let Some(k) = crate::adapters::endpoint() {
            let _guard = MANAGER.lock().map_err(|_| "Manager unavailable")?;
            return crate::adapters::change(k, file);
        }
        MANAGER
            .lock()
            .map_err(|_| "Manager unavailable")?
            .change(file)
    })
    .await
    .map_err(|e| e.to_string())?
}
#[tauri::command]
pub async fn inspect() -> Result<Value, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut manager = MANAGER.lock().map_err(|_| "Manager unavailable")?;
        if crate::adapters::endpoint().is_some() {
            let mut s = crate::adapters::status()?;
            s["vramTotal"] = json!(total());
            s["vram"] = json!(gpu());
            s["ram"] = json!(ram());
            return Ok(s);
        }
        manager.discover();
        manager.status()
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_catalog() {
        let rows = models();
        println!("{rows:?}");
        for m in rows {
            command(m["file"].as_str().unwrap()).unwrap();
        }
        assert!(command("../bad").is_err());
    }
    #[test]
    fn fixture_server() {
        if std::env::var_os("PUMICE_TEST_CHILD").is_none() {
            return;
        }
        use std::io::{Read, Write};
        let server = TcpListener::bind(("127.0.0.1", crate::connection::port())).unwrap();
        for socket in server.incoming() {
            let mut socket = socket.unwrap();
            let mut request = [0; 4096];
            let count = socket.read(&mut request).unwrap();
            if count == 0 {
                continue;
            }
            let body = r#"{"data":[{"id":"fixture-128k","status":{"value":"loaded"}}]}"#;
            write!(socket,"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        }
    }
    #[test]
    fn loopback_lifecycle() {
        assert!(free(), "Test port is taken");
        let mut controller = Manager::default();
        for file in ["launch/fixture.json", "fixture.basalt"] {
            let mut cmd = Command::new(crate::connection::windows_tool("cmd.exe"));
            cmd.args(["/d", "/c"])
                .arg(std::env::current_exe().unwrap())
                .args(["--exact", "engine::tests::fixture_server"])
                .env("PUMICE_TEST_CHILD", "1")
                .env("PUMICE_TEST_PORT", crate::connection::port().to_string())
                .stdout(Stdio::null());
            let (job, child) = spawn(&mut cmd).unwrap();
            controller.running = Some(Process {
                owner: Owner::Spawned(job, child),
                baseline: gpu(),
                file: file.to_owned(),
                started: Instant::now(),
                id: None,
            });
            for _ in 0..20 {
                if controller.status().unwrap()["id"] == "fixture-128k" {
                    break;
                }
                thread::sleep(Duration::from_millis(100))
            }
            assert_eq!(controller.status().unwrap()["id"], "fixture-128k");
            assert!(!free());
            controller.running.as_ref().unwrap().keep().unwrap();
            controller.running = None;
            controller.running = Process::retained();
            assert!(controller.running.is_some(), "Retained job not recoverable");
            assert_eq!(controller.status().unwrap()["id"], "fixture-128k");
            controller.change(None).unwrap();
            assert!(free());
        }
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
        assert!(gpu().is_none_or(|n| total().is_some_and(|t| t >= n)) && ram().unwrap() > 0);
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
