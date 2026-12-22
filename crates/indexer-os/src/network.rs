//! Is a folder on a network share? File events are unreliable there, so such folders are re-read on
//! a timer instead (FEL-227).

use std::path::Path;

#[cfg(target_os = "macos")]
pub fn is_network_path(path: &Path) -> bool {
    use std::os::unix::ffi::OsStrExt;
    let Ok(c_path) = std::ffi::CString::new(path.as_os_str().as_bytes()) else { return false };
    let mut fs = std::mem::MaybeUninit::<libc::statfs>::uninit();
    // SAFETY: NUL-terminated path and a properly sized out-struct, read only after success.
    unsafe {
        libc::statfs(c_path.as_ptr(), fs.as_mut_ptr()) == 0 && fs.assume_init().f_flags & libc::MNT_LOCAL as u32 == 0
    }
}

/// UNC paths (`\\\\server\\share`, also as `\\\\?\\UNC\\…`) and mapped network drives.
#[cfg(windows)]
pub fn is_network_path(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    use windows_sys::Win32::Storage::FileSystem::GetDriveTypeW;
    const DRIVE_REMOTE: u32 = 4;
    match path.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
            Prefix::Disk(d) | Prefix::VerbatimDisk(d) => {
                let root = [u16::from(d), u16::from(b':'), u16::from(b'\\'), 0];
                // SAFETY: `root` is a NUL-terminated UTF-16 string.
                unsafe { GetDriveTypeW(root.as_ptr()) == DRIVE_REMOTE }
            }
            _ => false,
        },
        _ => false,
    }
}

#[cfg(not(any(target_os = "macos", windows)))]
pub fn is_network_path(_path: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_folders_are_not_network_folders() {
        assert!(!is_network_path(&std::env::temp_dir()));
        assert!(!is_network_path(Path::new("/gibt/es/nicht")));
        #[cfg(windows)]
        for unc in [r"\\server\Familie\Fotos", r"\\?\UNC\server\Familie\Fotos"] {
            assert!(is_network_path(Path::new(unc)), "{unc}");
        }
    }
}
