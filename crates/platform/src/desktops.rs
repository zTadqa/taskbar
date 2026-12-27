//! Explorer's public window membership API and the order the shell keeps for this session.
use crate::{
    keys,
    util::{hwnd, reg_bytes, reg_delete, reg_set_text, reg_text},
    wins::{Lister, Win},
};
use smooth_core::desktops::{id, order};
use std::{
    ffi::c_void,
    ptr::null_mut,
    time::{Duration, Instant},
};
use windows::{
    core::{interface, IUnknown, IUnknown_Vtbl, Interface, BOOL, GUID, HRESULT, PCWSTR},
    Win32::{
        Foundation::{E_FAIL, HWND},
        System::{
            Com::{CoCreateInstance, IServiceProvider, CLSCTX_ALL, CLSCTX_LOCAL_SERVER},
            Registry::HKEY_CURRENT_USER,
            RemoteDesktop::ProcessIdToSessionId,
        },
        UI::Shell::{Common::IObjectArray, IVirtualDesktopManager, VirtualDesktopManager},
    },
};

const EXPLORER: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer";
const ROOT: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops";

fn session() -> String {
    let mut n = 0;
    let _ = unsafe { ProcessIdToSessionId(std::process::id(), &mut n) };
    format!(r"{EXPLORER}\SessionInfo\{n}\VirtualDesktops")
}

fn read() -> (Vec<u128>, Option<u128>) {
    let session = session();
    let paths = [ROOT, session.as_str()];
    let ids = paths
        .iter()
        .find_map(|p| {
            let list = order(&reg_bytes(HKEY_CURRENT_USER, p, "VirtualDesktopIDs")?);
            (!list.is_empty()).then_some(list)
        })
        .unwrap_or_default();
    let current = paths.iter().find_map(|p| id(&reg_bytes(HKEY_CURRENT_USER, p, "CurrentVirtualDesktop")?).filter(|v| ids.contains(v))).or_else(|| (ids.len() == 1).then(|| ids[0]));
    (ids, current)
}

#[derive(Default, PartialEq)]
pub struct Desktop {
    pub id: u128,
    pub name: String,
    pub wallpaper: String,
    pub windows: Vec<Win>,
}

pub fn list(lister: &Lister) -> (Vec<Desktop>, usize) {
    let (ids, current) = read();
    let at = ids.iter().position(|v| Some(*v) == current).unwrap_or(0);
    let other = session();
    let mut desktops: Vec<_> = ids
        .into_iter()
        .map(|id| {
            let guid = GUID::from_u128(id);
            let text = |name| [ROOT, &other].iter().find_map(|p| reg_text(HKEY_CURRENT_USER, &format!(r"{p}\Desktops\{{{guid:?}}}"), name).filter(|s| !s.trim().is_empty())).unwrap_or_default();
            Desktop { id, name: text("Name"), wallpaper: text("Wallpaper"), windows: vec![] }
        })
        .collect();
    if desktops.len() > 1 {
        let manager: windows::core::Result<IVirtualDesktopManager> = unsafe { CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL) };
        if let Ok(manager) = manager {
            for window in lister.enumerate(true) {
                let Ok(guid) = (unsafe { manager.GetWindowDesktopId(hwnd(window.hwnd)) }) else { continue };
                if let Some(d) = desktops.iter_mut().find(|d| d.id == guid.to_u128() && Some(d.id) != current) {
                    d.windows.push(window);
                }
            }
        }
    }
    if desktops.is_empty() {
        desktops.push(Desktop::default());
    }
    (desktops, at)
}

/// Where Windows keeps the name itself; its own task view reads it from there.
pub fn rename(id: u128, name: &str) {
    let path = format!(r"{ROOT}\Desktops\{{{:?}}}", GUID::from_u128(id));
    if name.is_empty() {
        reg_delete(HKEY_CURRENT_USER, &path, "Name");
    } else {
        let _ = reg_set_text(HKEY_CURRENT_USER, &path, "Name", name);
    }
}

/// Only its owner may move a window through the public interface. This is the one the task view uses, as it is since
/// Windows 11 24H2. A Windows that has changed it answers to another name, so an older or newer one refuses, it never guesses.
#[interface("53f5ca0b-158f-4124-900c-057158060b27")]
unsafe trait IManager: IUnknown {
    fn count(&self, n: *mut u32) -> HRESULT;
    fn move_view(&self, view: *mut c_void, to: *mut c_void) -> HRESULT;
    fn can_move(&self, view: *mut c_void, can: *mut BOOL) -> HRESULT;
    fn current(&self, desktop: *mut *mut c_void) -> HRESULT;
    fn all(&self, list: *mut *mut c_void) -> HRESULT;
}
#[interface("3f07f4be-b107-441a-af0f-39d82529072c")]
unsafe trait IDesktop: IUnknown {
    fn visible(&self, view: *mut c_void, yes: *mut BOOL) -> HRESULT;
    fn id(&self, id: *mut GUID) -> HRESULT;
}
#[interface("1841c6d7-4f9d-42c0-af41-8747538f10e5")]
unsafe trait IViews: IUnknown {
    fn all(&self, list: *mut *mut c_void) -> HRESULT;
    fn by_order(&self, list: *mut *mut c_void) -> HRESULT;
    fn by_app(&self, app: PCWSTR, list: *mut *mut c_void) -> HRESULT;
    fn of(&self, window: HWND, view: *mut *mut c_void) -> HRESULT;
}

/// Take a window of any program to another desktop. Not on the thread of the interface: the Explorer may be busy.
pub fn send(window: isize, to: u128) -> windows::core::Result<()> {
    const SHELL: GUID = GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239);
    const MANAGER: GUID = GUID::from_u128(0xc5e0cdca_7b6e_41b2_9fc4_d93975cc467b);
    unsafe {
        let shell: IServiceProvider = CoCreateInstance(&SHELL, None, CLSCTX_LOCAL_SERVER)?;
        let manager: IManager = shell.QueryService(&MANAGER)?;
        let views: IViews = shell.QueryService(&IViews::IID)?;
        let (mut view, mut list) = (null_mut(), null_mut());
        views.of(hwnd(window), &mut view).ok()?;
        let view = IUnknown::from_raw(view);
        manager.all(&mut list).ok()?;
        let list = IObjectArray::from_raw(list);
        for i in 0..list.GetCount()? {
            let desktop: IDesktop = list.GetAt(i)?;
            let mut id = GUID::zeroed();
            desktop.id(&mut id).ok()?;
            if id.to_u128() == to {
                return manager.move_view(view.as_raw(), desktop.as_raw()).ok();
            }
        }
        Err(E_FAIL.into())
    }
}

/// One shortcut at a time. Wait for a different *current* ID before taking another step.
pub fn arrive(target: Option<u128>, activation: bool, cancelled: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(2200);
    let (before, mut here) = read();
    let (mut sent, mut asked) = (None, Instant::now());
    loop {
        if cancelled() || Instant::now() >= end {
            return false;
        }
        let (ids, now) = read();
        if let Some(now) = now {
            if target.map_or_else(|| !before.contains(&now), |id| id == now) {
                return true;
            }
            // Windows drops the shortcut now and then, most often right after another switch.
            let lost = target.is_some() && asked.elapsed() > Duration::from_millis(350);
            if (!activation && sent != Some(now)) || lost {
                let direction = if let Some(id) = target {
                    let Some(to) = ids.iter().position(|d| *d == id) else { return false };
                    let Some(from) = ids.iter().position(|d| *d == now) else { return false };
                    (to as i32 - from as i32).signum()
                } else if sent.is_none() {
                    0
                } else {
                    return false;
                };
                if !keys::desktop(direction) {
                    return false;
                }
                sent = Some(now);
                asked = Instant::now();
            }
            here = Some(now);
        } else if !activation && target.is_none() && here.is_none() && sent.is_none() {
            if !keys::desktop(0) {
                return false;
            }
            sent = Some(0);
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// `cargo test -p smooth-platform another_program -- --ignored` with two desktops. Shows the Character Map for a moment.
    #[test]
    #[ignore = "moves a real window"]
    fn a_window_of_another_program_goes_and_comes_back() {
        unsafe { windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED).ok().unwrap() };
        let (ids, here) = read();
        let other = *ids.iter().find(|i| Some(**i) != here).expect("a second desktop");
        let mut app = std::process::Command::new("charmap").spawn().unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        let window = Lister::default().list().into_iter().find(|w| w.pid == app.id()).map(|w| w.hwnd);
        let manager: IVirtualDesktopManager = unsafe { CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL) }.unwrap();
        let at = |h| unsafe { manager.GetWindowDesktopId(hwnd(h)) }.map(|g| g.to_u128()).ok();
        let trip = window.map(|h| (send(h, other), at(h), send(h, here.unwrap()), at(h)));
        let _ = app.kill().and_then(|_| app.wait());
        let (go, there, back, home) = trip.expect("its window");
        go.unwrap();
        assert_eq!(there, Some(other));
        back.unwrap();
        assert_eq!(home, here);
    }
}
