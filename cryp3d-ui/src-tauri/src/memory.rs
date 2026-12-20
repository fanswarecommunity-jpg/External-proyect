#[cfg(target_os = "windows")]
mod win32 {
    use std::ffi::c_void;
    use std::mem::{size_of, zeroed, MaybeUninit};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE, STILL_ACTIVE};
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, Process32FirstW, Process32NextW,
        MODULEENTRY32W, PROCESSENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{
        GetExitCodeProcess, OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };

    const MIN_USER_ADDR: usize = 0x10000;
    const MAX_USER_ADDR: usize = 0x7FFF_FFFF_FFFF;

    pub fn is_valid_user_ptr(addr: usize) -> bool {
        addr >= MIN_USER_ADDR && addr <= MAX_USER_ADDR
    }

    pub struct ProcessHandle {
        pub pid: u32,
        pub base_addr: usize,
        pub module_size: u32,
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
        pub fn attach(exe_name: &str) -> Result<Self, String> {
            let pid = find_pid(exe_name)?
                .ok_or_else(|| format!("{exe_name} is not running."))?;
            let (base_addr, module_size) = find_main_module(pid, exe_name)?;
            let handle = unsafe { OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION, 0, pid) };
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                return Err(format!("OpenProcess failed for PID {pid} (check permissions/anti-cheat)."));
            }
            Ok(Self {
                pid,
                base_addr,
                module_size,
                handle,
            })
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
            if ok == 0 || bytes_read != size {
                return None;
            }
            Some(unsafe { buf.assume_init() })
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
            ok != 0 && bytes_read == out.len()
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
}

#[cfg(target_os = "windows")]
pub use win32::{is_valid_user_ptr, ProcessHandle};
