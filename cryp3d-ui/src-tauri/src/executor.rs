use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutorStatus {
    pub connected: bool,
    pub supported: bool,
    pub version: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutorExecResult {
    pub ok: bool,
    pub output: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExecutorInjectResult {
    pub ok: bool,
    pub pid: u32,
    pub dll_path: String,
    pub connected: bool,
    pub message: String,
}

#[cfg(target_os = "windows")]
mod win32_pipe {
    use super::*;
    use std::ffi::c_void;
    use std::fs::OpenOptions;
    use std::io::{BufRead, BufReader, Write};
    use std::mem::{size_of, transmute, zeroed};
    use std::os::windows::fs::OpenOptionsExt;
    use std::path::Path;
    use std::thread;
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{
        CloseHandle, FreeLibrary, GetLastError, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Diagnostics::Debug::WriteProcessMemory;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW,
        Thread32First, Thread32Next, MODULEENTRY32W, PROCESSENTRY32W, TH32CS_SNAPMODULE,
        TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS, TH32CS_SNAPTHREAD, THREADENTRY32,
    };
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleHandleW, GetProcAddress, LoadLibraryExW, DONT_RESOLVE_DLL_REFERENCES,
    };
    use windows_sys::Win32::System::Memory::{
        VirtualAllocEx, VirtualFreeEx, MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeThread, OpenProcess, OpenThread, WaitForSingleObject, LPTHREAD_START_ROUTINE,
        PROCESS_CREATE_THREAD, PROCESS_QUERY_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ,
        PROCESS_VM_WRITE, THREAD_SET_CONTEXT,
    };

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateRemoteThread(
            h_process: HANDLE,
            lp_thread_attributes: *const c_void,
            dw_stack_size: usize,
            lp_start_address: LPTHREAD_START_ROUTINE,
            lp_parameter: *mut c_void,
            dw_creation_flags: u32,
            lp_thread_id: *mut u32,
        ) -> HANDLE;
        fn QueueUserAPC(
            pfn_apc: Option<unsafe extern "system" fn(usize)>,
            h_thread: HANDLE,
            dw_data: usize,
        ) -> u32;
    }

    const PIPE_NAME: &str = r"\\.\pipe\Cryp3dExecutor";
    const TARGET_EXE: &str = "RobloxPlayerBeta.exe";
    const DLL_NAME: &str = "cryp3d_internal.dll";

    struct OwnedHandle(HANDLE);
    impl Drop for OwnedHandle {
        fn drop(&mut self) {
            if !self.0.is_null() && self.0 != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.0);
                }
            }
        }
    }

    struct RemoteAlloc {
        process: HANDLE,
        addr: *mut c_void,
    }
    impl Drop for RemoteAlloc {
        fn drop(&mut self) {
            if !self.addr.is_null() {
                unsafe {
                    VirtualFreeEx(self.process, self.addr, 0, MEM_RELEASE);
                }
            }
        }
    }

    fn send_pipe_command(payload: &serde_json::Value) -> Result<serde_json::Value, String> {
        let mut file = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(0)
            .open(PIPE_NAME)
            .map_err(|e| {
                let code = e.raw_os_error().unwrap_or(0);
                format!("Pipe open failed (Win32 error {code}: {e}).")
            })?;

        let mut line = serde_json::to_string(payload).map_err(|e| e.to_string())?;
        line.push('\n');
        file.write_all(line.as_bytes())
            .map_err(|e| format!("Failed writing to executor pipe: {e}"))?;
        file.flush()
            .map_err(|e| format!("Failed flushing executor pipe: {e}"))?;

        let mut reader = BufReader::new(file);
        let mut resp = String::new();
        reader
            .read_line(&mut resp)
            .map_err(|e| format!("Failed reading from executor pipe: {e}"))?;

        serde_json::from_str(&resp)
            .map_err(|e| format!("Invalid response from internal executor: {e}"))
    }

    fn find_roblox_pid() -> Result<Option<u32>, String> {
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return Err("CreateToolhelp32Snapshot(PROCESS) failed.".into());
            }
            let _guard = OwnedHandle(snap);
            let mut entry: PROCESSENTRY32W = zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let end = entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                    if name.eq_ignore_ascii_case(TARGET_EXE) {
                        return Ok(Some(entry.th32ProcessID));
                    }
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            Ok(None)
        }
    }

    fn find_module_base(pid: u32, module_name: &str) -> Option<usize> {
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
            if snap == INVALID_HANDLE_VALUE {
                return None;
            }
            let _guard = OwnedHandle(snap);
            let mut entry: MODULEENTRY32W = zeroed();
            entry.dwSize = size_of::<MODULEENTRY32W>() as u32;
            if Module32FirstW(snap, &mut entry) != 0 {
                loop {
                    let end = entry
                        .szModule
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szModule.len());
                    let name = String::from_utf16_lossy(&entry.szModule[..end]);
                    if name.eq_ignore_ascii_case(module_name) {
                        return Some(entry.modBaseAddr as usize);
                    }
                    if Module32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            None
        }
    }

    fn resolve_export_rva(dll_path: &str, export_name: &[u8]) -> Option<usize> {
        let wide: Vec<u16> = dll_path.encode_utf16().chain(Some(0)).collect();
        unsafe {
            let hmod = LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), DONT_RESOLVE_DLL_REFERENCES);
            if hmod.is_null() {
                return None;
            }
            let proc = GetProcAddress(hmod, export_name.as_ptr());
            let rva = proc.map(|p| (p as usize).saturating_sub(hmod as usize));
            FreeLibrary(hmod);
            rva
        }
    }

    fn try_ensure_pipe_server(pid: u32, remote_base: usize, dll_path: &str) -> Result<(), String> {
        let rva = resolve_export_rva(dll_path, b"Cryp3dEnsureServer\0")
            .ok_or_else(|| "Cryp3dEnsureServer export not found in DLL".to_string())?;
        let remote_fn = (remote_base + rva) as *const c_void;
        let proc_handle = unsafe {
            OpenProcess(
                PROCESS_CREATE_THREAD | PROCESS_QUERY_INFORMATION,
                0,
                pid,
            )
        };
        if proc_handle.is_null() || proc_handle == INVALID_HANDLE_VALUE {
            let err = unsafe { GetLastError() };
            return Err(format!("OpenProcess for Cryp3dEnsureServer failed (Win32 error {err})"));
        }
        let _guard = OwnedHandle(proc_handle);
        let start_routine: LPTHREAD_START_ROUTINE = Some(unsafe { transmute(remote_fn) });
        let th = unsafe {
            CreateRemoteThread(
                proc_handle,
                std::ptr::null(),
                0,
                start_routine,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
            )
        };
        if th.is_null() {
            let err = unsafe { GetLastError() };
            return Err(format!("CreateRemoteThread(Cryp3dEnsureServer) failed (Win32 error {err})"));
        }
        let _tguard = OwnedHandle(th);
        unsafe { WaitForSingleObject(th, 5_000) };
        Ok(())
    }

    fn resolve_dll_path(custom: Option<String>, resource_dir: Option<PathBuf>) -> Result<PathBuf, String> {
        if let Some(p) = custom {
            let trimmed = p.trim();
            if !trimmed.is_empty() {
                let pb = PathBuf::from(trimmed);
                if pb.is_file() {
                    return pb.canonicalize().map_err(|e| format!("Invalid DLL path: {e}"));
                }
                return Err(format!("Specified DLL does not exist: {}", pb.display()));
            }
        }

        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                candidates.push(dir.join(DLL_NAME));
                candidates.push(dir.join("resources").join(DLL_NAME));
            }
        }
        if let Some(res) = resource_dir {
            candidates.push(res.join(DLL_NAME));
        }
        if let Ok(cwd) = std::env::current_dir() {
            candidates.push(cwd.join(DLL_NAME));
            candidates.push(cwd.join("cryp3d-internal").join("build").join("Release").join(DLL_NAME));
            candidates.push(cwd.join("cryp3d-internal").join("build").join("Debug").join(DLL_NAME));
            candidates.push(cwd.join("..").join("cryp3d-internal").join("build").join("Release").join(DLL_NAME));
            candidates.push(cwd.join("..").join("..").join("cryp3d-internal").join("build").join("Release").join(DLL_NAME));
        }

        for c in &candidates {
            if Path::new(c).is_file() {
                return c.canonicalize().map_err(|e| format!("Cannot resolve {}: {e}", c.display()));
            }
        }

        let searched = candidates
            .iter()
            .take(4)
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join(", ");
        Err(format!(
            "{DLL_NAME} not found. Build cryp3d-internal and place {DLL_NAME} next to Cryp3d.exe (searched: {searched})."
        ))
    }

    fn poll_pipe_connected(attempts: usize, delay_ms: u64) -> Result<String, String> {
        let ping = serde_json::json!({ "op": "ping" });
        let mut last_err = String::from("No response from named pipe.");
        for _ in 0..attempts {
            match send_pipe_command(&ping) {
                Ok(v) => {
                    if v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false) {
                        return Ok(v
                            .get("message")
                            .and_then(|x| x.as_str())
                            .unwrap_or("Injected and connected.")
                            .to_string());
                    }
                    last_err = v
                        .get("message")
                        .and_then(|x| x.as_str())
                        .unwrap_or("Executor ping returned ok=false")
                        .to_string();
                }
                Err(e) => {
                    last_err = e;
                }
            }
            if delay_ms > 0 {
                thread::sleep(Duration::from_millis(delay_ms));
            }
        }
        Err(last_err)
    }

    fn try_create_remote_thread(
        proc_handle: HANDLE,
        load_lib: *const c_void,
        remote_mem: *mut c_void,
    ) -> Result<(), String> {
        let start_routine: LPTHREAD_START_ROUTINE = Some(unsafe { transmute(load_lib) });
        let remote_thread = unsafe {
            CreateRemoteThread(
                proc_handle,
                std::ptr::null(),
                0,
                start_routine,
                remote_mem,
                0,
                std::ptr::null_mut(),
            )
        };
        if remote_thread.is_null() {
            let err = unsafe { GetLastError() };
            return Err(format!("CreateRemoteThread failed (Win32 error {err})"));
        }
        let _thread_guard = OwnedHandle(remote_thread);

        let wait_rc = unsafe { WaitForSingleObject(remote_thread, 10_000) };
        if wait_rc != WAIT_OBJECT_0 {
            return Err(format!("WaitForSingleObject returned {wait_rc}"));
        }

        let mut exit_code: u32 = 0;
        if unsafe { GetExitCodeThread(remote_thread, &mut exit_code) } == 0 || exit_code == 0 {
            return Err("LoadLibraryW returned NULL inside target process".into());
        }
        Ok(())
    }

    fn try_queue_user_apc(
        pid: u32,
        load_lib: *const c_void,
        remote_mem: *mut c_void,
    ) -> Result<usize, String> {
        let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) };
        if snap == INVALID_HANDLE_VALUE {
            return Err("CreateToolhelp32Snapshot(THREAD) failed".into());
        }
        let _snap_guard = OwnedHandle(snap);

        let mut te: THREADENTRY32 = unsafe { zeroed() };
        te.dwSize = size_of::<THREADENTRY32>() as u32;
        let apc_fn: Option<unsafe extern "system" fn(usize)> = Some(unsafe { transmute(load_lib) });
        let mut queued = 0usize;

        if unsafe { Thread32First(snap, &mut te) } != 0 {
            loop {
                if te.th32OwnerProcessID == pid {
                    let h_thread = unsafe { OpenThread(THREAD_SET_CONTEXT, 0, te.th32ThreadID) };
                    if !h_thread.is_null() && h_thread != INVALID_HANDLE_VALUE {
                        let _tguard = OwnedHandle(h_thread);
                        if unsafe { QueueUserAPC(apc_fn, h_thread, remote_mem as usize) } != 0 {
                            queued += 1;
                            if queued >= 12 {
                                break;
                            }
                        }
                    }
                }
                if unsafe { Thread32Next(snap, &mut te) } == 0 {
                    break;
                }
            }
        }

        if queued == 0 {
            Err("QueueUserAPC could not queue onto any thread".into())
        } else {
            Ok(queued)
        }
    }

    pub fn inject(
        dll_path: Option<String>,
        resource_dir: Option<PathBuf>,
    ) -> Result<ExecutorInjectResult, String> {
        let pid = find_roblox_pid()?
            .ok_or_else(|| format!("{TARGET_EXE} is not running. Launch Roblox first."))?;

        // If the pipe is already responding, no injection is needed.
        if let Ok(msg) = poll_pipe_connected(1, 0) {
            return Ok(ExecutorInjectResult {
                ok: true,
                pid,
                dll_path: String::new(),
                connected: true,
                message: msg,
            });
        }

        let resolved = resolve_dll_path(dll_path, resource_dir)?;
        // Strip Windows \\?\ extended prefix if present so LoadLibraryW gets a clean path.
        let raw_str = resolved.to_string_lossy().to_string();
        let clean_str = raw_str.strip_prefix(r"\\?\").unwrap_or(&raw_str).to_string();

        let mut remote_base = find_module_base(pid, DLL_NAME);
        let already_loaded = remote_base.is_some();
        if !already_loaded {
            let access = PROCESS_CREATE_THREAD
                | PROCESS_QUERY_INFORMATION
                | PROCESS_VM_OPERATION
                | PROCESS_VM_WRITE
                | PROCESS_VM_READ;
            let mut proc_handle = unsafe { OpenProcess(access, 0, pid) };
            let mut can_create_thread = true;
            if proc_handle.is_null() || proc_handle == INVALID_HANDLE_VALUE {
                // Retry without PROCESS_CREATE_THREAD so QueueUserAPC fallback can still run.
                can_create_thread = false;
                let apc_access = PROCESS_QUERY_INFORMATION
                    | PROCESS_VM_OPERATION
                    | PROCESS_VM_WRITE
                    | PROCESS_VM_READ;
                proc_handle = unsafe { OpenProcess(apc_access, 0, pid) };
            }
            if proc_handle.is_null() || proc_handle == INVALID_HANDLE_VALUE {
                let err = unsafe { GetLastError() };
                if err == 5 {
                    return Err(format!(
                        "OpenProcess(PID {pid}) denied (Win32 error 5). Hyperion or insufficient privileges blocked VM write access; use an external/kernel injector and click Check."
                    ));
                }
                return Err(format!("OpenProcess(PID {pid}) failed (Win32 error {err})."));
            }
            let _proc_guard = OwnedHandle(proc_handle);

            let wide_path: Vec<u16> = clean_str.encode_utf16().chain(Some(0)).collect();
            let byte_len = wide_path.len() * size_of::<u16>();

            let remote_mem = unsafe {
                VirtualAllocEx(
                    proc_handle,
                    std::ptr::null(),
                    byte_len,
                    MEM_COMMIT | MEM_RESERVE,
                    PAGE_READWRITE,
                )
            };
            if remote_mem.is_null() {
                let err = unsafe { GetLastError() };
                return Err(format!("VirtualAllocEx failed (Win32 error {err})."));
            }
            let _alloc_guard = RemoteAlloc {
                process: proc_handle,
                addr: remote_mem,
            };

            let mut written: usize = 0;
            let write_ok = unsafe {
                WriteProcessMemory(
                    proc_handle,
                    remote_mem,
                    wide_path.as_ptr() as *const c_void,
                    byte_len,
                    &mut written,
                )
            };
            if write_ok == 0 || written != byte_len {
                let err = unsafe { GetLastError() };
                return Err(format!("WriteProcessMemory failed (Win32 error {err})."));
            }

            let k32_name: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
            let k32 = unsafe { GetModuleHandleW(k32_name.as_ptr()) };
            if k32.is_null() {
                return Err("GetModuleHandleW(kernel32.dll) failed.".into());
            }
            let load_lib = unsafe { GetProcAddress(k32, b"LoadLibraryW\0".as_ptr()) }
                .ok_or_else(|| "GetProcAddress(LoadLibraryW) failed.".to_string())?;
            let load_lib_ptr = load_lib as *const c_void;

            let mut crt_err: Option<String> = None;
            let mut loaded = false;

            if can_create_thread {
                match try_create_remote_thread(proc_handle, load_lib_ptr, remote_mem) {
                    Ok(()) => loaded = true,
                    Err(e) => crt_err = Some(e),
                }
            } else {
                crt_err = Some("PROCESS_CREATE_THREAD denied".into());
            }

            if !loaded {
                match try_queue_user_apc(pid, load_lib_ptr, remote_mem) {
                    Ok(queued) => match poll_pipe_connected(30, 100) {
                        Ok(msg) => {
                            return Ok(ExecutorInjectResult {
                                ok: true,
                                pid,
                                dll_path: clean_str,
                                connected: true,
                                message: format!("{msg} (via QueueUserAPC on {queued} threads)"),
                            });
                        }
                        Err(pipe_err) => {
                            return Err(format!(
                                "Injection failed. CreateRemoteThread: {}. QueueUserAPC: queued {queued} threads, but pipe did not connect ({pipe_err}).",
                                crt_err.unwrap_or_else(|| "skipped".into())
                            ));
                        }
                    },
                    Err(apc_err) => {
                        return Err(format!(
                            "Injection failed. CreateRemoteThread: {}. QueueUserAPC: {apc_err}.",
                            crt_err.unwrap_or_else(|| "skipped".into())
                        ));
                    }
                }
            }

            remote_base = find_module_base(pid, DLL_NAME);
        }

        let Some(base) = remote_base else {
            return Err(format!(
                "LoadLibraryW returned, but {DLL_NAME} is not present in {TARGET_EXE} module list (blocked by target process / Hyperion)."
            ));
        };

        // Poll briefly for the DLL's pipe server thread to bind \\.\pipe\Cryp3dExecutor.
        if let Ok(msg) = poll_pipe_connected(10, 100) {
            return Ok(ExecutorInjectResult {
                ok: true,
                pid,
                dll_path: clean_str,
                connected: true,
                message: msg,
            });
        }

        // Fallback: explicitly invoke Cryp3dEnsureServer in case DllMain thread creation was deferred/blocked.
        let ensure_note = match try_ensure_pipe_server(pid, base, &clean_str) {
            Ok(()) => "Cryp3dEnsureServer invoked".to_string(),
            Err(e) => e,
        };

        match poll_pipe_connected(20, 100) {
            Ok(msg) => Ok(ExecutorInjectResult {
                ok: true,
                pid,
                dll_path: clean_str,
                connected: true,
                message: msg,
            }),
            Err(pipe_err) => {
                let diag_path = std::env::temp_dir().join("cryp3d_internal.log");
                let diag_tail = std::fs::read_to_string(&diag_path)
                    .ok()
                    .map(|s| {
                        s.lines()
                            .rev()
                            .take(3)
                            .collect::<Vec<_>>()
                            .into_iter()
                            .rev()
                            .collect::<Vec<_>>()
                            .join(" | ")
                    })
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| "no cryp3d_internal.log (DllMain/pipe_loop never ran)".into());
                let state = if already_loaded {
                    "DLL was already loaded in RobloxPlayerBeta.exe (restart Roblox to reload)"
                } else {
                    "DLL loaded into RobloxPlayerBeta.exe"
                };
                Ok(ExecutorInjectResult {
                    ok: false,
                    pid,
                    dll_path: clean_str,
                    connected: false,
                    message: format!(
                        "{state}, but named pipe did not respond within 3s ({pipe_err}). [{ensure_note}] DLL diag: [{diag_tail}]"
                    ),
                })
            }
        }
    }

    pub fn get_status() -> ExecutorStatus {
        let ping = serde_json::json!({ "op": "ping" });
        match send_pipe_command(&ping) {
            Ok(v) => ExecutorStatus {
                connected: v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false),
                supported: true,
                version: v
                    .get("version")
                    .and_then(|x| x.as_str())
                    .unwrap_or("0.751.0.7511602")
                    .to_string(),
                message: v
                    .get("message")
                    .and_then(|x| x.as_str())
                    .unwrap_or("Connected to cryp3d_internal.dll")
                    .to_string(),
            },
            Err(err) => ExecutorStatus {
                connected: false,
                supported: true,
                version: "0.751.0.7511602".into(),
                message: err,
            },
        }
    }

    pub fn execute(code: String, chunk_name: String, identity: u8) -> Result<ExecutorExecResult, String> {
        let trimmed = code.trim();
        if trimmed.is_empty() {
            return Err("Script editor is empty.".into());
        }
        let req = serde_json::json!({
            "op": "exec",
            "chunk": chunk_name,
            "identity": identity,
            "code": code,
        });
        let v = send_pipe_command(&req)?;
        Ok(ExecutorExecResult {
            ok: v.get("ok").and_then(|x| x.as_bool()).unwrap_or(false),
            output: v
                .get("message")
                .and_then(|x| x.as_str())
                .unwrap_or("Executed.")
                .to_string(),
        })
    }

    pub fn set_config(identity: u8, auto_exec: bool) -> Result<(), String> {
        let req = serde_json::json!({
            "op": "config",
            "identity": identity,
            "auto_exec": auto_exec,
        });
        let _ = send_pipe_command(&req)?;
        Ok(())
    }
}

pub fn inject(
    dll_path: Option<String>,
    resource_dir: Option<PathBuf>,
) -> Result<ExecutorInjectResult, String> {
    #[cfg(target_os = "windows")]
    {
        win32_pipe::inject(dll_path, resource_dir)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (dll_path, resource_dir);
        Err("DLL injection is supported on Windows only.".into())
    }
}

pub fn get_status() -> ExecutorStatus {
    #[cfg(target_os = "windows")]
    {
        win32_pipe::get_status()
    }
    #[cfg(not(target_os = "windows"))]
    {
        ExecutorStatus {
            connected: false,
            supported: false,
            version: "0.751.0.7511602".into(),
            message: "Internal executor bridge is supported on Windows only.".into(),
        }
    }
}

pub fn execute(code: String, chunk_name: String, identity: u8) -> Result<ExecutorExecResult, String> {
    #[cfg(target_os = "windows")]
    {
        win32_pipe::execute(code, chunk_name, identity)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (code, chunk_name, identity);
        Err("Internal executor bridge is supported on Windows only.".into())
    }
}

pub fn set_config(identity: u8, auto_exec: bool) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        win32_pipe::set_config(identity, auto_exec)
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (identity, auto_exec);
        Err("Internal executor bridge is supported on Windows only.".into())
    }
}
