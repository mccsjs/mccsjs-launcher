use serde::Serialize;

use crate::error::{Error, Result};

#[derive(Debug, Clone, Serialize)]
pub struct MemoryOptimizationResult {
    pub before_available_bytes: u64,
    pub after_available_bytes: u64,
    pub reclaimed_bytes: u64,
    pub supported: bool,
}

pub fn optimization_supported() -> bool {
    cfg!(target_os = "windows")
}

fn available_bytes() -> u64 {
    let Ok(mut system) = sysinfo::System::new() else {
        return 0;
    };
    system.refresh_memory();
    system.available_memory()
}

pub async fn optimize() -> Result<MemoryOptimizationResult> {
    tokio::task::spawn_blocking(optimize_blocking)
        .await
        .map_err(|error| Error::other(format!("memory optimization task failed: {error}")))?
}

#[cfg(not(target_os = "windows"))]
fn optimize_blocking() -> Result<MemoryOptimizationResult> {
    Ok(MemoryOptimizationResult {
        before_available_bytes: 0,
        after_available_bytes: 0,
        reclaimed_bytes: 0,
        supported: false,
    })
}

#[cfg(target_os = "windows")]
fn optimize_blocking() -> Result<MemoryOptimizationResult> {
    let before = available_bytes();
    if optimize_windows_memory().is_err() {
        run_elevated_helper()?;
    }
    let after = available_bytes();
    Ok(MemoryOptimizationResult {
        before_available_bytes: before,
        after_available_bytes: after,
        reclaimed_bytes: after.saturating_sub(before),
        supported: true,
    })
}

/// 提权子进程入口
#[cfg(target_os = "windows")]
pub fn optimize_current_process_context() -> i32 {
    match optimize_windows_memory() {
        Ok(()) => 0,
        Err(error) => {
            tracing::error!(%error, "elevated memory optimization failed");
            1
        }
    }
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Luid {
    low_part: u32,
    high_part: i32,
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct LuidAndAttributes {
    luid: Luid,
    attributes: u32,
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct TokenPrivileges {
    privilege_count: u32,
    privileges: [LuidAndAttributes; 1],
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[derive(Default)]
struct SystemFileCacheInformation {
    current_size: usize,
    peak_size: usize,
    page_fault_count: u32,
    minimum_working_set: usize,
    maximum_working_set: usize,
    current_size_including_transition_in_pages: usize,
    peak_size_including_transition_in_pages: usize,
    transition_repurpose_count: u32,
    flags: u32,
}

#[cfg(target_os = "windows")]
#[repr(C)]
#[derive(Default)]
struct MemoryCombineInformationEx {
    handle: isize,
    pages_combined: usize,
    flags: u32,
}

#[cfg(target_os = "windows")]
fn optimize_windows_memory() -> std::result::Result<(), String> {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr::null_mut;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn CloseHandle(object: *mut c_void) -> i32;
    }

    #[link(name = "advapi32")]
    unsafe extern "system" {
        fn OpenProcessToken(
            process_handle: *mut c_void,
            desired_access: u32,
            token_handle: *mut *mut c_void,
        ) -> i32;
        fn LookupPrivilegeValueW(system_name: *const u16, name: *const u16, luid: *mut Luid)
            -> i32;
        fn AdjustTokenPrivileges(
            token_handle: *mut c_void,
            disable_all_privileges: i32,
            new_state: *const TokenPrivileges,
            buffer_length: u32,
            previous_state: *mut TokenPrivileges,
            return_length: *mut u32,
        ) -> i32;
    }

    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn NtSetSystemInformation(
            system_information_class: u32,
            system_information: *mut c_void,
            system_information_length: u32,
        ) -> i32;
    }

    const TOKEN_ADJUST_PRIVILEGES: u32 = 0x20;
    const TOKEN_QUERY: u32 = 0x8;
    const SE_PRIVILEGE_ENABLED: u32 = 0x2;

    let process = unsafe { GetCurrentProcess() };
    let mut token = null_mut();
    if unsafe {
        OpenProcessToken(
            process,
            TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
            &raw mut token,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().to_string());
    }

    let result = (|| {
        for privilege in [
            "SeProfileSingleProcessPrivilege",
            "SeIncreaseQuotaPrivilege",
        ] {
            let mut wide = privilege.encode_utf16().collect::<Vec<_>>();
            wide.push(0);
            let mut luid = Luid::default();
            if unsafe { LookupPrivilegeValueW(null_mut(), wide.as_ptr(), &raw mut luid) } == 0 {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let privileges = TokenPrivileges {
                privilege_count: 1,
                privileges: [LuidAndAttributes {
                    luid,
                    attributes: SE_PRIVILEGE_ENABLED,
                }],
            };
            if unsafe {
                AdjustTokenPrivileges(token, 0, &raw const privileges, 0, null_mut(), null_mut())
            } == 0
            {
                return Err(std::io::Error::last_os_error().to_string());
            }
        }

        let mut statuses = Vec::with_capacity(7);
        let mut info = 2_i32;
        statuses.push(unsafe {
            NtSetSystemInformation(80, (&raw mut info).cast(), size_of::<i32>() as u32)
        });
        let mut cache = SystemFileCacheInformation {
            minimum_working_set: usize::MAX,
            maximum_working_set: usize::MAX,
            ..Default::default()
        };
        statuses.push(unsafe {
            NtSetSystemInformation(
                81,
                (&raw mut cache).cast(),
                size_of::<SystemFileCacheInformation>() as u32,
            )
        });
        for value in [3_i32, 4, 5] {
            info = value;
            statuses.push(unsafe {
                NtSetSystemInformation(80, (&raw mut info).cast(), size_of::<i32>() as u32)
            });
        }
        statuses.push(unsafe { NtSetSystemInformation(155, null_mut(), 0) });
        let mut combine = MemoryCombineInformationEx::default();
        statuses.push(unsafe {
            NtSetSystemInformation(
                130,
                (&raw mut combine).cast(),
                size_of::<MemoryCombineInformationEx>() as u32,
            )
        });

        if statuses[0] < 0 && statuses[1] < 0 {
            return Err("Administrator privileges are required".to_string());
        }
        Ok(())
    })();

    unsafe { CloseHandle(token) };
    result
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct ShellExecuteInfoW {
    cb_size: u32,
    f_mask: u32,
    hwnd: *mut std::ffi::c_void,
    lp_verb: *const u16,
    lp_file: *const u16,
    lp_parameters: *const u16,
    lp_directory: *const u16,
    n_show: i32,
    h_inst_app: isize,
    lp_id_list: *mut std::ffi::c_void,
    lp_class: *const u16,
    h_key_class: isize,
    dw_hot_key: u32,
    h_icon: isize,
    h_process: *mut std::ffi::c_void,
}

#[cfg(target_os = "windows")]
fn run_elevated_helper() -> Result<()> {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};

    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteExW(info: *mut ShellExecuteInfoW) -> i32;
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
        fn GetExitCodeProcess(handle: *mut c_void, exit_code: *mut u32) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    let mut executable = std::env::current_exe()
        .map_err(|error| Error::other(format!("could not locate launcher: {error}")))?
        .into_os_string()
        .encode_wide()
        .collect::<Vec<_>>();
    executable.push(0);
    let mut arguments = "--memory-optimize".encode_utf16().collect::<Vec<_>>();
    arguments.push(0);
    let verb: Vec<u16> = "runas".encode_utf16().chain(Some(0)).collect();

    let mut info = ShellExecuteInfoW {
        cb_size: size_of::<ShellExecuteInfoW>() as u32,
        f_mask: 0x40,
        hwnd: null_mut(),
        lp_verb: verb.as_ptr(),
        lp_file: executable.as_ptr(),
        lp_parameters: arguments.as_ptr(),
        lp_directory: null(),
        n_show: 0,
        h_inst_app: 0,
        lp_id_list: null_mut(),
        lp_class: null(),
        h_key_class: 0,
        dw_hot_key: 0,
        h_icon: 0,
        h_process: null_mut(),
    };

    if unsafe { ShellExecuteExW(&raw mut info) } == 0 {
        return Err(Error::other("could not request administrator permission"));
    }
    let process = info.h_process;
    let result = (|| {
        if unsafe { WaitForSingleObject(process, 0xFFFFFFFF) } != 0 {
            return Err(Error::other("elevated optimization did not finish"));
        }
        let mut code = 0u32;
        if unsafe { GetExitCodeProcess(process, &raw mut code) } == 0 {
            return Err(Error::other("could not read optimization status"));
        }
        if code == 0 {
            Ok(())
        } else {
            Err(Error::other("administrator permission was denied"))
        }
    })();
    unsafe { CloseHandle(process) };
    result
}
