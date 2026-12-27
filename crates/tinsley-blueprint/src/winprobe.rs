//! Native Windows process, port and host telemetry.
//!
//! Everything here uses Win32 APIs directly so background monitoring never
//! spawns `powershell.exe`, `netstat.exe` or `taskkill.exe` (which used to
//! create recurring visible console windows on the desktop).

#[derive(Clone, Debug, Default)]
pub struct ProcessMetrics {
    pub pid: u32,
    pub name: String,
    pub executable_path: Option<String>,
    pub creation_time_ms: Option<i64>,
    pub cpu_percent: Option<f64>,
    pub memory_mb: Option<f64>,
    pub uptime_s: Option<f64>,
    pub threads: Option<u32>,
}

#[derive(Clone, Debug, Default)]
pub struct HostMetrics {
    pub cpu_percent: Option<f64>,
    pub memory_used_mb: Option<f64>,
    pub memory_total_mb: Option<f64>,
    pub memory_percent: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct ProcessEntry {
    pub pid: u32,
    pub parent_pid: u32,
    pub name: String,
    pub executable_path: Option<String>,
    pub creation_time_ms: Option<i64>,
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::sync::{Mutex, OnceLock};
    use windows_sys::Win32::Foundation::{
        CloseHandle, FILETIME, HANDLE, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS,
    };
    use windows_sys::Win32::NetworkManagement::IpHelper::{
        GetExtendedTcpTable, MIB_TCPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
    };
    use windows_sys::Win32::Networking::WinSock::AF_INET;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
        TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::ProcessStatus::{
        K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
    };
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, GetProcessTimes, GetSystemTimes, OpenProcess, QueryFullProcessImageNameW,
        TerminateProcess, WaitForSingleObject, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ,
        PROCESS_TERMINATE,
    };

    /// Wait-for-single-object access right (WinNT.h `SYNCHRONIZE`).
    const SYNCHRONIZE: u32 = 0x0010_0000;

    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CloseHandle(self.0) };
            }
        }
    }

    fn filetime_to_u64(ft: &FILETIME) -> u64 {
        ((ft.dwHighDateTime as u64) << 32) | ft.dwLowDateTime as u64
    }

    /// Convert a Windows FILETIME (100ns ticks since 1601-01-01) to Unix ms.
    fn filetime_to_unix_ms(ft: &FILETIME) -> i64 {
        const EPOCH_DIFF_100NS: u64 = 116_444_736_000_000_000;
        let ticks = filetime_to_u64(ft);
        if ticks <= EPOCH_DIFF_100NS {
            return 0;
        }
        ((ticks - EPOCH_DIFF_100NS) / 10_000) as i64
    }

    fn wide_to_string(buf: &[u16]) -> String {
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        String::from_utf16_lossy(&buf[..end])
    }

    fn process_image(pid: u32, access: u32) -> Option<(Handle, Option<String>)> {
        let handle = unsafe { OpenProcess(access, 0, pid) };
        if handle.is_null() {
            return None;
        }
        let h = Handle(handle);
        let mut buf = vec![0u16; 32_768];
        let mut len = buf.len() as u32;
        let ok = unsafe {
            QueryFullProcessImageNameW(h.0, 0, buf.as_mut_ptr(), &mut len)
        };
        let path = if ok != 0 {
            Some(wide_to_string(&buf[..len as usize]))
        } else {
            None
        };
        Some((h, path))
    }

    pub fn process_metrics(pid: u32) -> Option<ProcessMetrics> {
        let (h, path) = process_image(
            pid,
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ,
        )?;
        let name = path
            .as_deref()
            .and_then(|p| p.rsplit(['\\', '/']).next())
            .unwrap_or("")
            .to_string();
        let mut creation = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut exit = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut kernel = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut user = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let got_times = unsafe {
            GetProcessTimes(h.0, &mut creation, &mut exit, &mut kernel, &mut user)
        };
        let creation_time_ms = if got_times != 0 {
            Some(filetime_to_unix_ms(&creation))
        } else {
            None
        };
        let now = crate::util::now_ms();
        let uptime_s = creation_time_ms.and_then(|c| {
            if c > 0 && now > c {
                Some(((now - c) as f64 / 1000.0).max(0.001))
            } else {
                None
            }
        });
        let cpu_percent = if got_times != 0 {
            let cpu_100ns = filetime_to_u64(&kernel).saturating_add(filetime_to_u64(&user));
            let cpu_s = cpu_100ns as f64 / 10_000_000.0;
            let cores = std::thread::available_parallelism()
                .map(|n| n.get() as f64)
                .unwrap_or(1.0)
                .max(1.0);
            uptime_s.map(|up| (cpu_s / up * 100.0 / cores).clamp(0.0, 100.0))
        } else {
            None
        };
        let mut counters = PROCESS_MEMORY_COUNTERS {
            cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
            ..Default::default()
        };
        let got_mem = unsafe {
            K32GetProcessMemoryInfo(h.0, &mut counters, counters.cb)
        };
        let memory_mb = if got_mem != 0 {
            Some(counters.WorkingSetSize as f64 / (1024.0 * 1024.0))
        } else {
            None
        };
        Some(ProcessMetrics {
            pid,
            name,
            executable_path: path,
            creation_time_ms,
            cpu_percent,
            memory_mb,
            uptime_s,
            threads: None,
        })
    }

    fn snapshot_processes() -> Vec<(u32, u32, String)> {
        let mut out = Vec::new();
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
        if snap.is_null() || snap == (-1i32 as HANDLE) {
            return out;
        }
        let _guard = Handle(snap);
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..unsafe { std::mem::zeroed() }
        };
        let mut ok = unsafe { Process32FirstW(snap, &mut entry) };
        while ok != 0 {
            let name = wide_to_string(&entry.szExeFile);
            out.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
            ok = unsafe { Process32NextW(snap, &mut entry) };
        }
        out
    }

    pub fn list_processes() -> Vec<ProcessEntry> {
        let mut out = Vec::new();
        for (pid, parent_pid, name) in snapshot_processes() {
            if pid == 0 {
                continue;
            }
            let (executable_path, creation_time_ms) = match process_metrics(pid) {
                Some(m) => (m.executable_path, m.creation_time_ms),
                None => (None, None),
            };
            out.push(ProcessEntry {
                pid,
                parent_pid,
                name,
                executable_path,
                creation_time_ms,
            });
        }
        out
    }

    pub fn pids_by_name(name: &str) -> Vec<u32> {
        let target = name.to_ascii_lowercase();
        let mut pids: Vec<u32> = snapshot_processes()
            .into_iter()
            .filter(|(pid, _, n)| *pid > 4 && n.to_ascii_lowercase() == target)
            .map(|(pid, _, _)| pid)
            .collect();
        pids.sort_unstable();
        pids
    }

    pub fn process_name(pid: u32) -> Option<String> {
        snapshot_processes()
            .into_iter()
            .find(|(p, _, _)| *p == pid)
            .map(|(_, _, n)| n)
    }

    pub fn process_info(pid: u32) -> Option<(String, Option<String>, Option<i64>)> {
        let m = process_metrics(pid)?;
        Some((m.name, m.executable_path, m.creation_time_ms))
    }

    fn process_is_alive(pid: u32) -> bool {
        let Some((h, _)) = process_image(pid, PROCESS_QUERY_LIMITED_INFORMATION) else {
            return false;
        };
        let mut code = 0u32;
        let ok = unsafe { GetExitCodeProcess(h.0, &mut code) };
        const STILL_ACTIVE: u32 = 259;
        ok != 0 && code == STILL_ACTIVE
    }

    pub fn alive(pid: u32, expected_creation_ms: Option<i64>) -> bool {
        if !process_is_alive(pid) {
            return false;
        }
        if let Some(expected) = expected_creation_ms {
            return process_metrics(pid)
                .and_then(|m| m.creation_time_ms)
                .map(|actual| (actual - expected).abs() <= 2000)
                .unwrap_or(false);
        }
        true
    }

    /// Terminate only a process we have already verified by image path and,
    /// where available, creation time. Returns a human-readable error.
    pub fn terminate(pid: u32, expected_creation_ms: Option<i64>) -> Result<(), String> {
        // SYNCHRONIZE is required for WaitForSingleObject on the process handle;
        // without it the wait returns WAIT_FAILED even though TerminateProcess
        // succeeds, which used to make every restart report a false timeout.
        let handle = unsafe {
            OpenProcess(
                PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE,
                0,
                pid,
            )
        };
        if handle.is_null() {
            return Err(format!("unable to open PID {pid} for termination"));
        }
        let h = Handle(handle);
        if let Some(expected) = expected_creation_ms {
            let current = process_metrics(pid).and_then(|m| m.creation_time_ms);
            if let Some(actual) = current {
                if (actual - expected).abs() > 2000 {
                    return Err(format!(
                        "refusing to terminate PID {pid}: process creation time changed"
                    ));
                }
            }
        }
        let ok = unsafe { TerminateProcess(h.0, 1) };
        if ok == 0 {
            return Err(format!(
                "TerminateProcess failed for PID {pid}: {}",
                std::io::Error::last_os_error()
            ));
        }
        // The game server can take a few seconds to tear down its threads and
        // release handles. Wait a bounded 10 s for termination to complete.
        let waited = unsafe { WaitForSingleObject(h.0, 10_000) };
        if waited != 0 {
            return Err(format!("PID {pid} did not exit within 10s"));
        }
        Ok(())
    }

    pub fn ports_pids() -> HashMap<u16, u32> {
        let mut out = HashMap::new();
        let mut size: u32 = 0;
        let ret = unsafe {
            GetExtendedTcpTable(
                std::ptr::null_mut(),
                &mut size,
                0,
                AF_INET as u32,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if ret != ERROR_SUCCESS && ret != ERROR_INSUFFICIENT_BUFFER {
            return out;
        }
        if size == 0 {
            return out;
        }
        // Allocate 4-byte aligned storage for the variable-length table.
        let words = (size as usize + 3) / 4;
        let mut buf = vec![0u32; words];
        let mut actual = (buf.len() * 4) as u32;
        let ret = unsafe {
            GetExtendedTcpTable(
                buf.as_mut_ptr() as *mut c_void,
                &mut actual,
                0,
                AF_INET as u32,
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        if ret != ERROR_SUCCESS || actual < std::mem::size_of::<u32>() as u32 {
            return out;
        }
        let table = unsafe { &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID) };
        let count = table.dwNumEntries as usize;
        let max_rows = (buf.len() * 4 - std::mem::size_of::<u32>())
            / std::mem::size_of::<windows_sys::Win32::NetworkManagement::IpHelper::MIB_TCPROW_OWNER_PID>();
        let count = count.min(max_rows);
        let rows = table.table.as_ptr();
        for i in 0..count {
            let row = unsafe { &*rows.add(i) };
            let port = u16::from_be(row.dwLocalPort as u16);
            if port != 0 {
                out.entry(port).or_insert(row.dwOwningPid);
            }
        }
        out
    }

    pub fn host_metrics() -> HostMetrics {
        static CPU_STATE: OnceLock<Mutex<Option<(u64, u64, u64)>>> = OnceLock::new();
        let state = CPU_STATE.get_or_init(|| Mutex::new(None));
        let mut out = HostMetrics::default();
        let mut idle = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut kernel = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let mut user = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
        if ok != 0 {
            let idle_t = filetime_to_u64(&idle);
            let kernel_t = filetime_to_u64(&kernel);
            let user_t = filetime_to_u64(&user);
            let mut guard = state.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((pi, pk, pu)) = *guard {
                let d_idle = idle_t.saturating_sub(pi);
                let d_kernel = kernel_t.saturating_sub(pk);
                let d_user = user_t.saturating_sub(pu);
                // Kernel time includes idle time.
                let total = d_kernel.saturating_add(d_user);
                if total > 0 {
                    let busy = total.saturating_sub(d_idle);
                    out.cpu_percent = Some((busy as f64 / total as f64 * 100.0).clamp(0.0, 100.0));
                }
            }
            *guard = Some((idle_t, kernel_t, user_t));
        }
        let mut mem = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..unsafe { std::mem::zeroed() }
        };
        let ok = unsafe { GlobalMemoryStatusEx(&mut mem) };
        if ok != 0 && mem.ullTotalPhys > 0 {
            let mb = 1024.0 * 1024.0;
            out.memory_used_mb = Some((mem.ullTotalPhys - mem.ullAvailPhys) as f64 / mb);
            out.memory_total_mb = Some(mem.ullTotalPhys as f64 / mb);
            out.memory_percent = Some(((mem.ullTotalPhys - mem.ullAvailPhys) as f64 / mem.ullTotalPhys as f64 * 100.0).clamp(0.0, 100.0));
        }
        out
    }
}

#[cfg(not(windows))]
mod imp {
    use super::*;
    use std::collections::HashMap;
    pub fn process_metrics(_pid: u32) -> Option<ProcessMetrics> { None }
    pub fn list_processes() -> Vec<ProcessEntry> { Vec::new() }
    pub fn pids_by_name(_name: &str) -> Vec<u32> { Vec::new() }
    pub fn process_name(_pid: u32) -> Option<String> { None }
    pub fn process_info(_pid: u32) -> Option<(String, Option<String>, Option<i64>)> { None }
    pub fn alive(_pid: u32, _expected_creation_ms: Option<i64>) -> bool { false }
    pub fn terminate(_pid: u32, _expected_creation_ms: Option<i64>) -> Result<(), String> {
        Err("service control is only supported on Windows".into())
    }
    pub fn ports_pids() -> HashMap<u16, u32> { HashMap::new() }
    pub fn host_metrics() -> HostMetrics { HostMetrics::default() }
}

pub use imp::*;
