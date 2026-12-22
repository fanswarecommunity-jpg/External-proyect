#[cfg(target_os = "windows")]
mod win32 {
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed, MaybeUninit};
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE,
    };
    use windows_sys::Win32::System::Diagnostics::Debug::{ReadProcessMemory, WriteProcessMemory};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW,
        MODULEENTRY32W, PROCESSENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_INFORMATION,
        PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_OPERATION, PROCESS_VM_READ,
        PROCESS_VM_WRITE,
    };

    const MIN_USER_ADDR: usize = 0x10000;
    const MAX_USER_ADDR: usize = 0x7FFF_FFFF_FFFF;

    #[repr(C)]
    struct ModuleInfo {
        lp_base_of_dll: *mut c_void,
        size_of_image: u32,
        entry_point: *mut c_void,
    }

    #[link(name = "ntdll")]
    extern "system" {
        fn NtReadVirtualMemory(
            process_handle: HANDLE,
            base_address: *const c_void,
            buffer: *mut c_void,
            number_of_bytes_to_read: usize,
            number_of_bytes_read: *mut usize,
        ) -> i32;
        fn NtWriteVirtualMemory(
            process_handle: HANDLE,
            base_address: *mut c_void,
            buffer: *const c_void,
            number_of_bytes_to_write: usize,
            number_of_bytes_written: *mut usize,
        ) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn K32EnumProcessModulesEx(
            h_process: HANDLE,
            lph_module: *mut *mut c_void,
            cb: u32,
            lpcb_needed: *mut u32,
            dw_filter_flag: u32,
        ) -> i32;
        fn K32GetModuleBaseNameW(
            h_process: HANDLE,
            h_module: *mut c_void,
            lp_base_name: *mut u16,
            n_size: u32,
        ) -> u32;
        fn K32GetModuleInformation(
            h_process: HANDLE,
            h_module: *mut c_void,
            lpmodinfo: *mut ModuleInfo,
            cb: u32,
        ) -> i32;
    }

    pub fn is_valid_user_ptr(addr: usize) -> bool {
        addr >= MIN_USER_ADDR && addr <= MAX_USER_ADDR
    }

    pub struct ProcessHandle {
        pub pid: u32,
        pub base_addr: usize,
        pub module_size: u32,
        pub can_write: bool,
        handle: HANDLE,
    }

    unsafe impl Send for ProcessHandle {}
    unsafe impl Sync for ProcessHandle {}

    impl Drop for ProcessHandle {
        fn drop(&mut self) {
            if !self.handle.is_null() && self.handle != INVALID_HANDLE_VALUE {
                unsafe {
                    CloseHandle(self.handle);
                }
            }
        }
    }

    impl ProcessHandle {
        #[allow(dead_code)]
        pub fn attach(exe_name: &str) -> Result<Self, String> {
            Self::attach_with_mode(exe_name, false)
        }

        pub fn attach_with_mode(exe_name: &str, win11_mode: bool) -> Result<Self, String> {
            let pid = find_pid(exe_name)?
                .ok_or_else(|| format!("{exe_name} is not running."))?;

            let rw_mask = PROCESS_VM_READ | PROCESS_VM_WRITE | PROCESS_VM_OPERATION | PROCESS_QUERY_INFORMATION;
            let ro_mask = PROCESS_VM_READ | PROCESS_QUERY_INFORMATION;
            let mut can_write = true;
            let handle = unsafe {
                let h_rw = OpenProcess(rw_mask, 0, pid);
                if !h_rw.is_null() && h_rw != INVALID_HANDLE_VALUE {
                    h_rw
                } else {
                    can_write = false;
                    let h = OpenProcess(ro_mask, 0, pid);
                    if (!h.is_null() && h != INVALID_HANDLE_VALUE) || !win11_mode {
                        h
                    } else {
                        OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid)
                    }
                }
            };
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                let err = unsafe { GetLastError() };
                return Err(format!("OpenProcess failed for PID {pid} (Win32 error {err})."));
            }

            let (base_addr, module_size) = match find_main_module(pid, exe_name) {
                Ok(v) => v,
                Err(toolhelp_err) if win11_mode => {
                    find_main_module_psapi(handle, exe_name).map_err(|psapi_err| {
                        format!("{toolhelp_err} (Win11 fallback also failed: {psapi_err})")
                    })?
                }
                Err(e) => {
                    unsafe { CloseHandle(handle) };
                    return Err(e);
                }
            };

            let proc = Self {
                pid,
                base_addr,
                module_size,
                can_write,
                handle,
            };
            proc.verify_pe_header()?;
            Ok(proc)
        }

        pub fn verify_pe_header(&self) -> Result<(), String> {
            let mut magic = [0u8; 2];
            if self.read_bytes(self.base_addr, &mut magic) && magic == *b"MZ" {
                return Ok(());
            }
            let rpm_err = unsafe { GetLastError() };
            let mut bytes_read: usize = 0;
            let status = unsafe {
                NtReadVirtualMemory(
                    self.handle,
                    self.base_addr as *const c_void,
                    magic.as_mut_ptr() as *mut c_void,
                    2,
                    &mut bytes_read,
                )
            };
            if status >= 0 && bytes_read == 2 && magic == *b"MZ" {
                return Ok(());
            }
            Err(format!(
                "Cannot read process memory at 0x{:X} (ReadProcessMemory err={rpm_err}, NtReadVirtualMemory=0x{:08X}). Process memory is likely protected.",
                self.base_addr, status as u32
            ))
        }

        pub fn is_alive(&self) -> bool {
            let mut code: u32 = 0;
            let ok = unsafe { GetExitCodeProcess(self.handle, &mut code) };
            ok != 0 && code == STILL_ACTIVE as u32
        }

        pub fn read<T: Copy>(&self, addr: usize) -> Option<T> {
            if !is_valid_user_ptr(addr) {
                return None;
            }
            let size = size_of::<T>();
            if addr.checked_add(size)? > MAX_USER_ADDR {
                return None;
            }
            let mut buf = MaybeUninit::<T>::uninit();
            let mut bytes_read: usize = 0;
            let ok = unsafe {
                ReadProcessMemory(
                    self.handle,
                    addr as *const c_void,
                    buf.as_mut_ptr() as *mut c_void,
                    size,
                    &mut bytes_read,
                )
            };
            if ok != 0 && bytes_read == size {
                return Some(unsafe { buf.assume_init() });
            }
            let mut nt_read: usize = 0;
            let status = unsafe {
                NtReadVirtualMemory(
                    self.handle,
                    addr as *const c_void,
                    buf.as_mut_ptr() as *mut c_void,
                    size,
                    &mut nt_read,
                )
            };
            if status >= 0 && nt_read == size {
                return Some(unsafe { buf.assume_init() });
            }
            None
        }

        pub fn read_bytes(&self, addr: usize, out: &mut [u8]) -> bool {
            if !is_valid_user_ptr(addr) || out.is_empty() {
                return false;
            }
            if addr.checked_add(out.len()).map_or(true, |end| end > MAX_USER_ADDR) {
                return false;
            }
            let mut bytes_read: usize = 0;
            let ok = unsafe {
                ReadProcessMemory(
                    self.handle,
                    addr as *const c_void,
                    out.as_mut_ptr() as *mut c_void,
                    out.len(),
                    &mut bytes_read,
                )
            };
            if ok != 0 && bytes_read == out.len() {
                return true;
            }
            let mut nt_read: usize = 0;
            let status = unsafe {
                NtReadVirtualMemory(
                    self.handle,
                    addr as *const c_void,
                    out.as_mut_ptr() as *mut c_void,
                    out.len(),
                    &mut nt_read,
                )
            };
            status >= 0 && nt_read == out.len()
        }

        pub fn write<T: Copy>(&self, addr: usize, val: &T) -> bool {
            if !self.can_write || !is_valid_user_ptr(addr) {
                return false;
            }
            let size = size_of::<T>();
            if addr.checked_add(size).map_or(true, |end| end > MAX_USER_ADDR) {
                return false;
            }
            let mut written: usize = 0;
            let ok = unsafe {
                WriteProcessMemory(
                    self.handle,
                    addr as *mut c_void,
                    val as *const T as *const c_void,
                    size,
                    &mut written,
                )
            };
            if ok != 0 && written == size {
                return true;
            }
            let mut nt_written: usize = 0;
            let status = unsafe {
                NtWriteVirtualMemory(
                    self.handle,
                    addr as *mut c_void,
                    val as *const T as *const c_void,
                    size,
                    &mut nt_written,
                )
            };
            status >= 0 && nt_written == size
        }

        /// Reads an MSVC `std::string` (x64, 32 bytes: 16-byte SSO buffer, size at +0x10, capacity at +0x18).
        pub fn read_msvc_string(&self, addr: usize) -> Option<String> {
            let raw: [u8; 32] = self.read(addr)?;
            let size = u64::from_le_bytes(raw[16..24].try_into().ok()?) as usize;
            let cap = u64::from_le_bytes(raw[24..32].try_into().ok()?) as usize;

            if size == 0 || size > 256 || cap < size || cap > 65536 {
                return None;
            }

            if cap >= 16 {
                let heap_ptr = u64::from_le_bytes(raw[0..8].try_into().ok()?) as usize;
                let mut buf = vec![0u8; size];
                if !self.read_bytes(heap_ptr, &mut buf) {
                    return None;
                }
                String::from_utf8(buf).ok()
            } else {
                String::from_utf8(raw[0..size].to_vec()).ok()
            }
        }

        /// Reads a null-terminated ASCII/UTF-8 C-string up to `max_len` bytes.
        pub fn read_c_string(&self, addr: usize, max_len: usize) -> Option<String> {
            let len = max_len.clamp(1, 256);
            let mut buf = vec![0u8; len];
            if !self.read_bytes(addr, &mut buf) {
                // Retry with smaller 32-byte read in case end of page is near.
                buf.truncate(32.min(len));
                if !self.read_bytes(addr, &mut buf) {
                    return None;
                }
            }
            let nul = buf.iter().position(|&b| b == 0)?;
            if nul == 0 {
                return None;
            }
            let s = String::from_utf8(buf[..nul].to_vec()).ok()?;
            if s.bytes().all(|b| b.is_ascii_graphic() || b == b' ') {
                Some(s)
            } else {
                None
            }
        }
    }

    fn find_pid(exe_name: &str) -> Result<Option<u32>, String> {
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == INVALID_HANDLE_VALUE {
                return Err("CreateToolhelp32Snapshot(PROCESS) failed.".into());
            }
            let mut entry: PROCESSENTRY32W = zeroed();
            entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
            let mut found = None;
            if Process32FirstW(snap, &mut entry) != 0 {
                loop {
                    let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                    if name.eq_ignore_ascii_case(exe_name) {
                        found = Some(entry.th32ProcessID);
                        break;
                    }
                    if Process32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
            Ok(found)
        }
    }

    fn find_main_module(pid: u32, module_name: &str) -> Result<(usize, u32), String> {
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, pid);
            if snap == INVALID_HANDLE_VALUE {
                return Err(format!("CreateToolhelp32Snapshot(MODULE) failed for PID {pid}."));
            }
            let mut entry: MODULEENTRY32W = zeroed();
            entry.dwSize = size_of::<MODULEENTRY32W>() as u32;
            let mut found = None;
            if Module32FirstW(snap, &mut entry) != 0 {
                loop {
                    let end = entry.szModule.iter().position(|&c| c == 0).unwrap_or(entry.szModule.len());
                    let name = String::from_utf16_lossy(&entry.szModule[..end]);
                    if name.eq_ignore_ascii_case(module_name) {
                        found = Some((entry.modBaseAddr as usize, entry.modBaseSize));
                        break;
                    }
                    if Module32NextW(snap, &mut entry) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
            found.ok_or_else(|| format!("Module {module_name} not found in PID {pid}."))
        }
    }

    fn find_main_module_psapi(handle: HANDLE, module_name: &str) -> Result<(usize, u32), String> {
        unsafe {
            let mut mods: [*mut c_void; 512] = [std::ptr::null_mut(); 512];
            let mut needed: u32 = 0;
            // LIST_MODULES_ALL = 0x03
            if K32EnumProcessModulesEx(
                handle,
                mods.as_mut_ptr(),
                (mods.len() * size_of::<*mut c_void>()) as u32,
                &mut needed,
                0x03,
            ) == 0
            {
                let err = GetLastError();
                return Err(format!("K32EnumProcessModulesEx failed (Win32 error {err})."));
            }
            let count = ((needed as usize) / size_of::<*mut c_void>()).min(mods.len());
            let mut name_buf = [0u16; 260];
            for &m in &mods[..count] {
                if m.is_null() {
                    continue;
                }
                let len = K32GetModuleBaseNameW(handle, m, name_buf.as_mut_ptr(), name_buf.len() as u32);
                if len > 0 {
                    let name = String::from_utf16_lossy(&name_buf[..len as usize]);
                    if name.eq_ignore_ascii_case(module_name) {
                        let mut info: ModuleInfo = zeroed();
                        if K32GetModuleInformation(handle, m, &mut info, size_of::<ModuleInfo>() as u32) != 0 {
                            return Ok((info.lp_base_of_dll as usize, info.size_of_image));
                        }
                    }
                }
            }
            Err(format!("Module {module_name} not found via PSAPI."))
        }
    }
}

#[cfg(target_os = "windows")]
pub use win32::{is_valid_user_ptr, ProcessHandle};
