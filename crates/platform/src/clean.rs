//! Memory cleaning follows Mem Reduct by Henry++, GPL-3. The shell only calls light().
use crate::{stats, util, wins};
use smooth_core::memory::{APPS, COMBINE, FILE_CACHE, LOW, MODIFIED, REGISTRY, STANDBY, WRITES};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::ProcessStatus::EmptyWorkingSet;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// While the panel has the keyboard, protect the program it took the keyboard from.
pub fn front() -> Option<String> {
    protected(wins::foreground()).map(|(_, _, path)| path)
}

fn protected(focus: isize) -> Option<(HWND, u32, String)> {
    unsafe {
        let mut h = util::hwnd(focus);
        let mut class = [0; 64];
        if GetClassNameW(h, &mut class) == 0 {
            return None;
        }
        if util::text(&class) == "SmoothShell" {
            h = HWND(GetPropW(h, w!("SmoothMemoryFront")).0);
            if GetClassNameW(h, &mut class) == 0 {
                return None;
            }
        }
        let host = wins::pid(h);
        let class = util::text(&class);
        let app = wins::app_pid(h, &class, host);
        if host == 0 || class == "SmoothShell" || class == "ApplicationFrameWindow" && app == host {
            return None;
        }
        Some((h, host, util::process_path(app)?))
    }
}

/// Even in the helper we cannot use MemoryEmptyWorkingSets, which would trim the foreground app too.
/// `spare`: paths of programs to leave alone as well, in small letters.
pub fn light(only: Option<&str>, spare: &[String]) -> bool {
    let focus = wins::foreground();
    let Some((owner, host, path)) = protected(focus) else { return false };
    let protected = path.to_lowercase();
    let shell = unsafe { FindWindowW(w!("SmoothShellHost"), None) }.map(wins::pid).unwrap_or_default();
    let mut trimmed = false;
    let mut ok = true;
    let result = stats::processes(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, |pid, p, exe| {
        if pid == std::process::id() || pid == shell || pid == host || only.is_some_and(|path| path != exe) {
            return;
        }
        let path = exe.to_lowercase();
        if path == protected || spare.contains(&path) || path.ends_with(r"\smooth.exe") || path.ends_with(r"\smooth-clean.exe") {
            return;
        }
        // Do not act on a stale foreground snapshot if the user switches apps.
        if focus != wins::foreground() || wins::pid(owner) != host || owner != util::hwnd(focus) && unsafe { GetPropW(util::hwnd(focus), w!("SmoothMemoryFront")).0 } != owner.0 {
            ok = false;
            return;
        }
        trimmed = true;
        ok &= unsafe { EmptyWorkingSet(p) }.is_ok();
    });
    result.is_ok() && trimmed && ok
}

fn token(access: TOKEN_ACCESS_MASK) -> Result<Owned<HANDLE>> {
    unsafe {
        let mut t = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), access, &mut t)?;
        Ok(Owned::new(t))
    }
}

pub fn elevated() -> bool {
    let Ok(t) = token(TOKEN_QUERY) else { return false };
    let mut e = TOKEN_ELEVATION::default();
    let mut n = 0;
    unsafe { GetTokenInformation(*t, TokenElevation, Some(&mut e as *mut _ as _), size_of::<TOKEN_ELEVATION>() as u32, &mut n) }.is_ok() && e.TokenIsElevated != 0
}

fn enable(name: PCWSTR) -> bool {
    let Ok(t) = token(TOKEN_ADJUST_PRIVILEGES) else { return false };
    let mut p = TOKEN_PRIVILEGES { PrivilegeCount: 1, ..Default::default() };
    p.Privileges[0].Attributes = SE_PRIVILEGE_ENABLED;
    unsafe { LookupPrivilegeValueW(None, name, &mut p.Privileges[0].Luid).is_ok() && AdjustTokenPrivileges(*t, false, Some(&p), 0, None, None).is_ok() && GetLastError() == ERROR_SUCCESS }
}

/// A volume may have several drive letters or none. Open its GUID without the trailing slash.
fn flush() -> bool {
    const FIXED: u32 = 3;
    unsafe {
        let mut buf = [0; 260];
        let Ok(find) = FindFirstVolumeW(&mut buf) else { return false };
        let mut ok = true;
        loop {
            if GetDriveTypeW(PCWSTR(buf.as_ptr())) == FIXED {
                let path = util::text(&buf);
                let volume = HSTRING::from(path.trim_end_matches('\\'));
                ok &= CreateFileW(&volume, GENERIC_WRITE.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).and_then(|h| FlushFileBuffers(*Owned::new(h))).is_ok();
            }
            if let Err(e) = FindNextVolumeW(find, &mut buf) {
                return FindVolumeClose(find).is_ok() && e.code() == ERROR_NO_MORE_FILES.to_hresult() && ok;
            }
        }
    }
}

// Native layouts and class numbers from System Informer, phnt/include/ntexapi.h.
#[repr(C)]
#[derive(Default)]
struct FileCache {
    current: usize,
    peak: usize,
    faults: u32,
    min: usize,
    max: usize,
    current_pages: usize,
    peak_pages: usize,
    repurposed: u32,
    flags: u32,
}

#[repr(C)]
#[derive(Default)]
struct CombineEx {
    event: HANDLE,
    pages: usize,
    flags: u32,
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSetSystemInformation(class: u32, data: *mut std::ffi::c_void, size: u32) -> NTSTATUS;
}

fn set<T>(class: u32, mut data: T) -> bool {
    let size = size_of::<T>() as u32;
    let ptr = if size == 0 { std::ptr::null_mut() } else { &mut data as *mut T as _ };
    unsafe { NtSetSystemInformation(class, ptr, size) }.is_ok()
}

/// Called only by the short-lived elevated helper. A failed step must not skip subsequent steps.
pub fn deep(mask: u8) -> u8 {
    let mut failed = 0;
    if mask & APPS != 0 && !(enable(SE_DEBUG_NAME) && light(None, &[])) {
        failed |= APPS;
    }
    if mask & FILE_CACHE != 0 && !(enable(SE_INCREASE_QUOTA_NAME) && set(81, FileCache { min: usize::MAX, max: usize::MAX, ..Default::default() })) {
        failed |= FILE_CACHE;
    }
    if mask & WRITES != 0 && !flush() {
        failed |= WRITES;
    }
    let profile = mask & (MODIFIED | STANDBY | LOW | COMBINE) != 0 && enable(SE_PROF_SINGLE_PROCESS_NAME);
    for (bit, command) in [(MODIFIED, 3u32), (STANDBY, 4), (LOW, 5)] {
        if mask & bit != 0 && !(profile && set(80, command)) {
            failed |= bit;
        }
    }
    if mask & REGISTRY != 0 && !set(155, ()) {
        failed |= REGISTRY;
    }
    if mask & COMBINE != 0 && !(profile && set(130, CombineEx::default())) {
        failed |= COMBINE;
    }
    failed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "needs a window in front"]
    fn spared_programs_keep_their_memory() {
        let mut child = std::process::Command::new("ping").args(["-n", "9", "127.0.0.1"]).stdout(std::process::Stdio::null()).spawn().unwrap();
        let path = util::process_path(child.id()).unwrap();
        let (spared, trimmed) = (light(Some(&path), &[path.to_lowercase()]), light(Some(&path), &[]));
        let _ = (child.kill(), child.wait());
        assert_eq!((spared, trimmed), (false, true));
    }

    #[test]
    fn native_layouts() {
        let word = size_of::<usize>();
        assert_eq!(std::mem::offset_of!(FileCache, min), 3 * word);
        assert_eq!(size_of::<FileCache>(), 7 * word + 8);
        assert_eq!(size_of::<CombineEx>(), 3 * word);
    }
}
