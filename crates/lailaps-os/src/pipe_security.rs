//! Windows Named-Pipe hardening (PLAN.md §6): the pipe's DACL admits only the current user, and the
//! client refuses a pipe whose server process runs as someone else (pipe squatting).

use std::ffi::c_void;
use std::os::windows::io::RawHandle;
use std::ptr::null_mut;

use anyhow::{bail, Result};
use windows_sys::Win32::Foundation::{CloseHandle, LocalFree, HANDLE};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows_sys::Win32::Security::{
    EqualSid, GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, PSID, SECURITY_ATTRIBUTES,
    TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

/// `TokenUser` info of `process`. The SID inside points into this buffer (`u64` keeps it aligned).
fn token_user(process: HANDLE) -> Result<Vec<u64>> {
    let mut token: HANDLE = null_mut();
    // SAFETY: `process` is a valid process handle; `token` is a local out-pointer.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        bail!("OpenProcessToken failed: {}", std::io::Error::last_os_error());
    }
    let mut len = 0u32;
    // SAFETY: first call only queries the size; second call writes at most `len` bytes into `buf`.
    unsafe { GetTokenInformation(token, TokenUser, null_mut(), 0, &mut len) };
    let mut buf = vec![0u64; (len as usize).div_ceil(8)];
    let ok = unsafe { GetTokenInformation(token, TokenUser, buf.as_mut_ptr().cast(), len, &mut len) };
    let err = std::io::Error::last_os_error();
    // SAFETY: `token` was opened above and is closed exactly once.
    unsafe { CloseHandle(token) };
    if ok == 0 {
        bail!("GetTokenInformation(TokenUser) failed: {err}");
    }
    Ok(buf)
}

fn sid(token_user: &[u64]) -> PSID {
    // SAFETY: the buffer holds a TOKEN_USER written by GetTokenInformation.
    unsafe { (*token_user.as_ptr().cast::<TOKEN_USER>()).User.Sid }
}

fn current_user() -> Result<Vec<u64>> {
    // SAFETY: GetCurrentProcess returns a pseudo handle that needs no closing.
    token_user(unsafe { GetCurrentProcess() })
}

/// Calls `f` with a `SECURITY_ATTRIBUTES*` whose protected DACL grants `GENERIC_ALL` to the current
/// user's SID and nobody else (`D:P(A;;GA;;;<SID>)`). The pointer is valid only during `f`.
pub fn with_current_user_only_security_attributes<T>(f: impl FnOnce(*mut c_void) -> T) -> Result<T> {
    let me = current_user()?;
    let mut sid_wide: *mut u16 = null_mut();
    // SAFETY: valid SID from our own token; the string is LocalFree'd below.
    if unsafe { ConvertSidToStringSidW(sid(&me), &mut sid_wide) } == 0 {
        bail!("ConvertSidToStringSidW failed: {}", std::io::Error::last_os_error());
    }
    // SAFETY: `sid_wide` is a NUL-terminated UTF-16 string allocated by the call above.
    let sid_text = unsafe {
        let mut n = 0;
        while *sid_wide.add(n) != 0 {
            n += 1;
        }
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(sid_wide, n));
        LocalFree(sid_wide.cast());
        s
    };

    let sddl: Vec<u16> = format!("D:P(A;;GA;;;{sid_text})").encode_utf16().chain([0]).collect();
    let mut descriptor: PSECURITY_DESCRIPTOR = null_mut();
    // SAFETY: NUL-terminated SDDL; the descriptor is LocalFree'd after `f`.
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(sddl.as_ptr(), SDDL_REVISION_1, &mut descriptor, null_mut())
    } == 0
    {
        bail!("Building the pipe security descriptor failed: {}", std::io::Error::last_os_error());
    }
    let mut attrs = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor,
        bInheritHandle: 0,
    };
    let out = f((&mut attrs as *mut SECURITY_ATTRIBUTES).cast());
    // SAFETY: allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW, freed once.
    unsafe { LocalFree(descriptor) };
    Ok(out)
}

/// `true` when the process serving the connected pipe `pipe` runs as the current user.
pub fn pipe_server_is_current_user(pipe: RawHandle) -> Result<bool> {
    let mut pid = 0u32;
    // SAFETY: `pipe` is a connected pipe client handle owned by the caller.
    if unsafe { GetNamedPipeServerProcessId(pipe as HANDLE, &mut pid) } == 0 {
        bail!("GetNamedPipeServerProcessId failed: {}", std::io::Error::last_os_error());
    }
    // SAFETY: plain query-rights open; a null result is handled.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if process.is_null() {
        bail!("Cannot inspect pipe server process {pid}: {}", std::io::Error::last_os_error());
    }
    let server = token_user(process);
    // SAFETY: opened above, closed once.
    unsafe { CloseHandle(process) };
    let server = server?;
    let me = current_user()?;
    // SAFETY: both SIDs point into live TOKEN_USER buffers.
    Ok(unsafe { EqualSid(sid(&server), sid(&me)) } != 0)
}
