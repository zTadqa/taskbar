//! Explorer's public window membership API and the order the shell keeps for this session.
use crate::{
    keys,
    util::{hwnd, reg_bytes, reg_text},
    wins::{Lister, Win},
};
use smooth_core::desktops::{id, order};
use std::time::{Duration, Instant};
use windows::{
    core::GUID,
    Win32::{
        System::{
            Com::{CoCreateInstance, CLSCTX_ALL},
            Registry::HKEY_CURRENT_USER,
            RemoteDesktop::ProcessIdToSessionId,
        },
        UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager},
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

/// One shortcut at a time. Wait for a different *current* ID before taking another step.
pub fn arrive(target: Option<u128>, activation: bool, cancelled: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_millis(2200);
    let (before, mut here) = read();
    let mut sent = None;
    loop {
        if cancelled() || Instant::now() >= end {
            return false;
        }
        let (ids, now) = read();
        if let Some(now) = now {
            if target.map_or_else(|| !before.contains(&now), |id| id == now) {
                return true;
            }
            if !activation && sent != Some(now) {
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
