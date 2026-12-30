use std::path::Path;

use anyhow::{Context, Result};

/// Applies strict background CPU/IO throttling to the **calling thread only**
/// (AGENTS.md Rule 6: `QOS_CLASS_BACKGROUND` + `PRIO_DARWIN_BG` on macOS,
/// `THREAD_MODE_BACKGROUND_BEGIN` on Windows). Call it from indexing worker threads.
pub fn enter_background_indexing_mode() -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        const QOS_CLASS_BACKGROUND: libc::c_uint = 0x09;
        const PRIO_DARWIN_THREAD: libc::c_int = 3;
        const PRIO_DARWIN_BG: libc::c_int = 0x1000;

        unsafe extern "C" {
            fn pthread_set_qos_class_self_np(
                qos_class: libc::c_uint,
                relative_priority: libc::c_int,
            ) -> libc::c_int;
        }

        // Thread-scoped on purpose: a process-wide PRIO_DARWIN_BG would also throttle the live
        // search path (daemon) to E-cores forever once any indexing worker started.
        // SAFETY: Valid QoS / priority values applied solely to the calling thread.
        unsafe {
            let _ = pthread_set_qos_class_self_np(QOS_CLASS_BACKGROUND, 0);
            let _ = libc::setpriority(PRIO_DARWIN_THREAD, 0, PRIO_DARWIN_BG);
        }
        return Ok(());
    }

    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
        };
        // Thread-scoped (background CPU + I/O priority) so the search path stays at normal priority.
        // SAFETY: Pseudo-handle of the calling thread; no ownership transfer.
        unsafe {
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN);
        }
        return Ok(());
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        Ok(())
    }
}

/// Returns the private physical memory footprint of the current process in bytes:
/// - macOS: `rusage_info_v4.ri_phys_footprint` via `proc_pid_rusage` (matches Activity Monitor)
/// - Windows: `PROCESS_MEMORY_COUNTERS_EX.PrivateUsage` via `K32GetProcessMemoryInfo`
///
/// Excludes clean file-backed pages, i.e. mmap'd GGUF weights; see [`current_resident_bytes`].
pub fn current_memory_footprint_bytes() -> Option<u64> {
    memory_counters().map(|(footprint, _)| footprint)
}

/// Resident set incl. memory-mapped model weights (macOS `ri_resident_size`, Windows
/// `WorkingSetSize`): the RAM the process actually occupies while its models are warm.
pub fn current_resident_bytes() -> Option<u64> {
    memory_counters().map(|(_, resident)| resident)
}

/// (private footprint, resident size) in bytes.
fn memory_counters() -> Option<(u64, u64)> {
    #[cfg(target_os = "macos")]
    {
        const RUSAGE_INFO_V4: libc::c_int = 4;
        const RUSAGE_V4_SIZE: usize = 296;
        const RI_RESIDENT_SIZE_OFFSET: usize = 64;
        const RI_PHYS_FOOTPRINT_OFFSET: usize = 72;

        unsafe extern "C" {
            fn proc_pid_rusage(
                pid: libc::c_int,
                flavor: libc::c_int,
                buffer: *mut libc::c_void,
            ) -> libc::c_int;
        }

        #[repr(C, align(8))]
        struct AlignedRusageBuf([u8; RUSAGE_V4_SIZE]);

        let mut buf = AlignedRusageBuf([0u8; RUSAGE_V4_SIZE]);
        // SAFETY: `buf` is 8-byte aligned and matches `sizeof(struct rusage_info_v4) == 296`.
        let rc = unsafe {
            proc_pid_rusage(
                libc::getpid(),
                RUSAGE_INFO_V4,
                buf.0.as_mut_ptr().cast::<libc::c_void>(),
            )
        };
        if rc != 0 {
            return None;
        }
        let field = |off: usize| {
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(&buf.0[off..off + 8]);
            u64::from_ne_bytes(bytes)
        };
        return Some((field(RI_PHYS_FOOTPRINT_OFFSET), field(RI_RESIDENT_SIZE_OFFSET)));
    }

    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::System::ProcessStatus::{
            K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS_EX,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;

        // SAFETY: Zero-initialized struct passed with its exact byte size.
        unsafe {
            let mut pmc: PROCESS_MEMORY_COUNTERS_EX = std::mem::zeroed();
            let cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
            pmc.cb = cb;
            if K32GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&mut pmc as *mut PROCESS_MEMORY_COUNTERS_EX).cast(),
                cb,
            ) != 0
            {
                return Some((pmc.PrivateUsage as u64, pmc.WorkingSetSize as u64));
            }
        }
        return None;
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        None
    }
}

/// Detects whether the machine is currently running on battery power so background indexing
/// can automatically throttle worker thread concurrency (PLAN.md §5).
pub fn is_on_battery_power() -> bool {
    #[cfg(target_os = "macos")]
    {
        use core_foundation::base::{CFRelease, CFTypeRef, TCFType};
        use core_foundation::string::{CFString, CFStringRef};

        #[link(name = "IOKit", kind = "framework")]
        unsafe extern "C" {
            fn IOPSCopyPowerSourcesInfo() -> CFTypeRef;
            fn IOPSGetProvidingPowerSourceType(blob: CFTypeRef) -> CFStringRef;
        }

        // SAFETY: IOKit power-source query returns an owned CFTypeRef and a borrowed CFStringRef.
        unsafe {
            let blob = IOPSCopyPowerSourcesInfo();
            if blob.is_null() {
                return false;
            }
            let ps_type = IOPSGetProvidingPowerSourceType(blob);
            let on_battery = if !ps_type.is_null() {
                let s = CFString::wrap_under_get_rule(ps_type).to_string();
                s.contains("Battery")
            } else {
                false
            };
            CFRelease(blob);
            return on_battery;
        }
    }

    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
        // SAFETY: Zero-initialized SYSTEM_POWER_STATUS struct filled by Win32 GetSystemPowerStatus.
        unsafe {
            let mut sps: SYSTEM_POWER_STATUS = std::mem::zeroed();
            if GetSystemPowerStatus(&mut sps) != 0 {
                // ACLineStatus == 0 means Offline (Battery)
                return sps.ACLineStatus == 0;
            }
        }
        return false;
    }

    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    {
        false
    }
}

/// Creates a private index/runtime directory with `0700` permissions (Unix) and marks it
/// excluded from unencrypted Time Machine backups on macOS (PLAN.md Section 6).
pub fn secure_private_dir(path: &Path) -> Result<()> {
    std::fs::create_dir_all(path)
        .with_context(|| format!("Failed to create private directory {}", path.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
            .with_context(|| format!("Failed to chmod 0700 on {}", path.display()))?;
    }

    #[cfg(target_os = "macos")]
    {
        let _ = mark_macos_backup_excluded(path);
    }

    Ok(())
}

#[cfg(target_os = "macos")]
fn mark_macos_backup_excluded(path: &Path) -> Option<()> {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;

    let c_path = CString::new(path.as_os_str().as_bytes()).ok()?;
    let attr = CString::new("com.apple.metadata:com_apple_backup_excludeItem").ok()?;
    let val = b"com.apple.backupd";
    // SAFETY: Valid C strings and byte buffer passed to setxattr.
    let rc = unsafe {
        libc::setxattr(
            c_path.as_ptr(),
            attr.as_ptr(),
            val.as_ptr().cast(),
            val.len(),
            0,
            libc::XATTR_NOFOLLOW,
        )
    };
    (rc == 0).then_some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_footprint_and_secure_dir_work() {
        let dir = tempfile::tempdir().unwrap();
        let priv_dir = dir.path().join("index_store");
        secure_private_dir(&priv_dir).unwrap();

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&priv_dir).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }

        #[cfg(target_os = "macos")]
        {
            let footprint = current_memory_footprint_bytes().expect("phys_footprint available");
            assert!(footprint > 256 * 1024, "footprint={footprint}");
        }
    }
}
