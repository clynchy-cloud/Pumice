use std::{
    io, mem,
    os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle},
    os::windows::process::CommandExt,
    process::Command,
};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, FILETIME, WAIT_TIMEOUT},
    NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
    },
    Networking::WinSock::AF_INET,
    System::{JobObjects::*, Threading::*},
};

pub fn listener() -> Option<u32> {
    let port = crate::connection::port();
    // Use aligned storage for the row count followed by MIB_TCPROW_OWNER_PID records.
    let mut data = vec![0u32; 256];
    loop {
        let mut bytes = (data.len() * 4) as u32;
        let code = unsafe {
            GetExtendedTcpTable(
                data.as_mut_ptr().cast(),
                &mut bytes,
                0,
                AF_INET as u32,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if code == ERROR_INSUFFICIENT_BUFFER {
            data.resize((bytes as usize).div_ceil(4) + 128, 0);
            continue;
        }
        if code != 0 {
            return None;
        }
        let count = data[0] as usize;
        if count > (data.len() - 1) * 4 / mem::size_of::<MIB_TCPROW_OWNER_PID>() {
            return None;
        }
        let rows = unsafe {
            std::slice::from_raw_parts(data[1..].as_ptr().cast::<MIB_TCPROW_OWNER_PID>(), count)
        };
        let mut owners = rows
            .iter()
            .filter(|r| {
                u16::from_be(r.dwLocalPort as u16) == port
                    && matches!(r.dwLocalAddr.to_ne_bytes(), [127, 0, 0, 1] | [0, 0, 0, 0])
            })
            .map(|r| r.dwOwningPid);
        let first = owners.next()?;
        return owners.all(|p| p == first).then_some(first);
    }
}

pub fn open(pid: u32, terminate: bool) -> io::Result<OwnedHandle> {
    let access = PROCESS_QUERY_LIMITED_INFORMATION
        | PROCESS_SYNCHRONIZE
        | if terminate { PROCESS_TERMINATE } else { 0 };
    let raw = unsafe { OpenProcess(access, 0, pid) };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(unsafe { OwnedHandle::from_raw_handle(raw) })
}
pub fn birth(handle: &OwnedHandle) -> Option<u64> {
    let mut times = [FILETIME::default(); 4];
    if unsafe {
        GetProcessTimes(
            handle.as_raw_handle(),
            &mut times[0],
            &mut times[1],
            &mut times[2],
            &mut times[3],
        )
    } == 0
    {
        return None;
    }
    Some((times[0].dwHighDateTime as u64) << 32 | times[0].dwLowDateTime as u64)
}
pub fn alive(handle: &OwnedHandle) -> bool {
    unsafe { WaitForSingleObject(handle.as_raw_handle(), 0) == WAIT_TIMEOUT }
}
pub fn member(job: &OwnedHandle, process: &OwnedHandle) -> bool {
    let mut inside = 0;
    unsafe {
        IsProcessInJob(process.as_raw_handle(), job.as_raw_handle(), &mut inside) != 0
            && inside != 0
    }
}

#[derive(Clone, Copy)]
pub struct Identity {
    pub pid: u32,
    pub created: u64,
}
impl Identity {
    pub fn capture() -> Option<Self> {
        let pid = listener()?;
        let created = birth(&open(pid, false).ok()?)?;
        Some(Self { pid, created })
    }
    pub fn matches(&self) -> bool {
        listener() == Some(self.pid)
            && open(self.pid, false).ok().and_then(|h| birth(&h)) == Some(self.created)
    }
    pub fn verified_handle(&self, basalt: bool) -> Result<OwnedHandle, String> {
        let handle =
            open(self.pid, false).map_err(|e| format!("Cannot control attached engine: {e}"))?;
        if birth(&handle) != Some(self.created) || !self.matches() {
            return Err("The listener changed. Refresh before retrying.".into());
        }
        // Only inspect the one listener, only for explicit shutdown. Never accept a PID from the UI.
        let output = Command::new(crate::connection::powershell())
            .creation_flags(CREATE_NO_WINDOW)
            .args(["-NoProfile", "-NonInteractive", "-Command"])
            .arg(format!(
                "(Get-CimInstance Win32_Process -Filter 'ProcessId={}').CommandLine",
                self.pid
            ))
            .output()
            .map_err(|e| e.to_string())?;
        let cmd = String::from_utf8_lossy(&output.stdout)
            .to_lowercase()
            .replace('/', "\\");
        let valid = if basalt {
            cmd.contains("serve.server")
                && crate::connection::path("basalt").is_some_and(|v|cmd.contains(&v.to_string_lossy().to_lowercase()))
                && cmd.contains("basalt.exe")
        } else {
            crate::connection::path("strataData").is_some_and(|v|cmd.contains(&v.to_string_lossy().to_lowercase()))
                && (cmd.contains("strata.py") || cmd.contains("serve.server"))
        };
        if !valid || !self.matches() {
            return Err("Cannot verify the local engine launcher. Listener left running.".into());
        }
        Ok(handle)
    }
}
