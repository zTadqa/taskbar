//! User applications only. Never make a decision on a PID and act on a new handle without checking its birth time.
pub mod startup;
pub mod temp;

use crate::{audio, clean, clean_task, stats, util, wins};
use smooth_core::{
    store,
    tidy::{family, ordinary, Id},
};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::*;
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{SHGetKnownFolderPath, KF_FLAG_DONT_VERIFY};

fn local_folder(id: &GUID) -> Option<std::path::PathBuf> {
    use std::path::{Component, PathBuf, Prefix};
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    let path = PathBuf::from(util::take(unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None) }.ok()?));
    let root = path.ancestors().last()?;
    if !path.is_absolute() || !matches!(root.components().next()?, Component::Prefix(p) if matches!(p.kind(), Prefix::Disk(_))) {
        return None;
    }
    // A redirected Startup folder can be on a network drive.
    (unsafe { GetDriveTypeW(&HSTRING::from(root)) } == 3).then_some(path)
}

pub(crate) struct User {
    sid: String,
    session: u32,
    windows: String,
    front: String,
}

fn session(pid: u32) -> Option<u32> {
    let mut n = 0;
    unsafe { ProcessIdToSessionId(pid, &mut n) }.ok()?;
    (n != 0).then_some(n)
}

impl User {
    pub fn current() -> Option<Self> {
        let mut buf = [0; 1024];
        let n = unsafe { GetSystemWindowsDirectoryW(Some(&mut buf)) } as usize;
        if n == 0 || n >= buf.len() {
            return None;
        }
        Some(Self { sid: clean_task::user(unsafe { GetCurrentProcess() }).ok()?, session: session(std::process::id())?, windows: util::text(&buf), front: clean::front()? })
    }

    pub fn allows(&self, pid: u32, p: HANDLE, exe: &str) -> bool {
        if pid == std::process::id() || !ordinary(exe, &self.windows, &self.front) || wins::is_shell(pid) || session(pid) != Some(self.session) || clean_task::user(p).ok().as_ref() != Some(&self.sid)
        {
            return false;
        }
        unsafe {
            let mut protection = PROCESS_PROTECTION_LEVEL_INFORMATION::default();
            let mut critical = BOOL::default();
            let mut t = HANDLE::default();
            if GetProcessInformation(p, ProcessProtectionLevelInfo, (&mut protection as *mut PROCESS_PROTECTION_LEVEL_INFORMATION).cast(), size_of_val(&protection) as u32).is_err()
                || protection.ProtectionLevel != PROTECTION_LEVEL_NONE
                || IsProcessCritical(p, &mut critical).is_err()
                || critical.as_bool()
                || OpenProcessToken(p, TOKEN_QUERY, &mut t).is_err()
            {
                return false;
            }
            let t = Owned::new(t);
            let mut e = TOKEN_ELEVATION::default();
            GetTokenInformation(*t, TokenElevation, Some((&mut e as *mut TOKEN_ELEVATION).cast()), size_of_val(&e) as u32, &mut 0).is_ok() && e.TokenIsElevated == 0
        }
    }
}

fn born(p: HANDLE) -> Option<u64> {
    let (mut a, mut b, mut k, mut u) = Default::default();
    unsafe { GetProcessTimes(p, &mut a, &mut b, &mut k, &mut u) }.ok()?;
    Some(stats::ft(a)).filter(|t| *t != 0)
}

pub fn end(exe: &str, targets: &[Id]) -> bool {
    let Some(user) = User::current() else { return false };
    let mut ended = false;
    for &Id { pid, born: time } in targets {
        unsafe {
            let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE, false, pid) else { continue };
            let p = Owned::new(p);
            if born(*p) == Some(time) && util::process_path(pid).as_deref() == Some(exe) && user.allows(pid, *p, exe) && clean::front().as_deref() == Some(&user.front) {
                ended |= TerminateProcess(*p, 1).is_ok();
            }
        }
    }
    ended
}

const SPEED: u32 = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;
const DEFAULT: PROCESS_POWER_THROTTLING_STATE = PROCESS_POWER_THROTTLING_STATE { Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION, ControlMask: 0, StateMask: 0 };
const ECO: PROCESS_POWER_THROTTLING_STATE = PROCESS_POWER_THROTTLING_STATE { ControlMask: SPEED, StateMask: SPEED, ..DEFAULT };

fn policy(p: HANDLE) -> Option<PROCESS_POWER_THROTTLING_STATE> {
    let mut state = DEFAULT;
    unsafe { GetProcessInformation(p, ProcessPowerThrottling, (&mut state as *mut PROCESS_POWER_THROTTLING_STATE).cast(), size_of_val(&state) as u32) }.ok()?;
    Some(state)
}

fn set(p: HANDLE, state: PROCESS_POWER_THROTTLING_STATE) -> bool {
    unsafe { SetProcessInformation(p, ProcessPowerThrottling, (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(), size_of_val(&state) as u32) }.is_ok()
}

fn journal() -> std::path::PathBuf {
    util::data_dir().join("game.json")
}

fn restored(id: Id, created: u64, mut state: PROCESS_POWER_THROTTLING_STATE) -> Option<PROCESS_POWER_THROTTLING_STATE> {
    if id.born != created || state.ControlMask & state.StateMask & SPEED == 0 {
        return None;
    }
    // Keep an independent timer-resolution policy the app set during the game.
    state.ControlMask &= !SPEED;
    state.StateMask &= !SPEED;
    Some(state)
}

fn undo(id: Id) -> bool {
    unsafe {
        let p = match OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION, false, id.pid) {
            Ok(p) => Owned::new(p),
            Err(e) => return e.code() == ERROR_INVALID_PARAMETER.to_hresult(),
        };
        let Some(created) = born(*p) else { return false };
        if created != id.born {
            return true;
        }
        let Some(state) = policy(*p) else { return false };
        restored(id, created, state).is_none_or(|previous| set(*p, previous))
    }
}

/// Also used by the existing guard and on first start after an interrupted session.
pub fn recover() -> bool {
    let file = journal();
    let Ok(mut log) = store::journal::<Vec<Id>>(&file) else { return false };
    if log.is_empty() {
        return true;
    }
    log.retain(|id| !undo(*id));
    if log.is_empty() {
        std::fs::remove_file(file).is_ok()
    } else {
        let _ = store::save(&file, &log);
        false
    }
}

fn play(game: u32) -> Result<()> {
    let user = User::current().ok_or(E_FAIL)?;
    let foreground = || wins::pid(util::hwnd(wins::foreground())) == game;
    if !foreground() || util::process_path(game).as_deref() != Some(&user.front) {
        return Ok(());
    }
    let folder = user.front.rsplit_once('\\').ok_or(E_FAIL)?.0.to_lowercase() + "\\";
    let sound = audio::sound_apps()?;
    let mut parents = HashMap::new();
    let mut candidates = vec![];
    stats::tree(
        PROCESS_QUERY_LIMITED_INFORMATION,
        |pid, parent| {
            parents.insert(pid, parent);
        },
        |pid, p, exe| {
            let path = exe.to_lowercase();
            if pid == game || path.starts_with(&folder) || sound.contains(&path) || !user.allows(pid, p, &exe) {
                return;
            }
            if let Some(born) = born(p) {
                candidates.push(Id { pid, born });
            }
        },
    )?;
    if !parents.contains_key(&game) {
        return Ok(());
    }
    let skip = family(game, &parents);
    let mut handles = vec![];
    for id in candidates {
        if skip.contains(&id.pid) {
            continue;
        }
        let Ok(p) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_INFORMATION, false, id.pid) }) else { continue };
        let p = unsafe { Owned::new(p) };
        // Leave all explicit policies, including a program's own EcoQoS, alone.
        if born(*p) == Some(id.born) && policy(*p) == Some(DEFAULT) {
            handles.push((id, p));
        }
    }
    if handles.is_empty() {
        return Ok(());
    }
    let file = journal();
    let mut log: Vec<_> = handles.iter().map(|(id, _)| *id).collect();
    store::save(&file, &log)?;
    log.clear();
    for (id, p) in handles {
        if !foreground() {
            break;
        }
        if policy(*p) == Some(DEFAULT) && set(*p, ECO) {
            log.push(id);
        }
    }
    store::save(&file, &log)?;
    Ok(())
}

/// Only transitions wake this worker. Serialising them keeps a quick Alt+Tab
/// or quit from restoring a policy before the preceding start has applied it.
#[derive(Default)]
pub struct Games {
    game: Option<u32>,
    tx: Option<Sender<Option<u32>>>,
    done: Option<std::sync::mpsc::Receiver<()>>,
}

impl Games {
    pub fn start() -> Self {
        let (tx, rx) = channel();
        let (finished, done) = channel();
        util::thread("game", move || {
            recover();
            while let Ok(next) = rx.recv() {
                if recover() {
                    if let Some(pid) = next {
                        let _ = play(pid);
                    }
                }
            }
            recover();
            let _ = finished.send(());
        });
        Self { game: None, tx: Some(tx), done: Some(done) }
    }

    pub fn change(&mut self, pid: Option<u32>) {
        if pid != self.game {
            self.game = pid;
            if let Some(tx) = &self.tx {
                let _ = tx.send(pid);
            }
        }
    }
}

impl Drop for Games {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(done) = self.done.take() {
            let _ = done.recv();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn restore_only_the_child_this_test_started() {
        use std::os::windows::{io::AsRawHandle, process::CommandExt};
        use std::process::{Command, Stdio};
        // EOF on the pipe ends the child, including if an assertion unwinds.
        let mut child = Command::new("cmd.exe").args(["/d", "/q", "/c", "set /p reply="]).creation_flags(CREATE_NO_WINDOW.0).stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let p = HANDLE(child.as_raw_handle());
        let id = Id { pid: child.id(), born: born(p).unwrap() };
        let original = policy(p).unwrap();
        assert!(set(p, ECO));
        assert_eq!(policy(p), Some(ECO));
        assert!(undo(Id { born: id.born + 1, ..id }));
        assert_eq!(policy(p), Some(ECO));
        assert!(undo(id));
        assert_eq!(policy(p), Some(DEFAULT));
        assert!(set(p, original));
        child.wait().unwrap();
    }

    #[test]
    fn undo_after_a_crash_checks_identity_and_ownership() {
        let file = std::env::current_exe().unwrap().with_extension("game.json");
        let id = Id { pid: 100, born: 20 };
        store::save(&file, &vec![id]).unwrap();
        let saved = store::journal::<Vec<Id>>(&file).unwrap()[0];
        std::fs::remove_file(file).unwrap();
        assert_eq!(restored(saved, 20, ECO), Some(DEFAULT));
        assert_eq!(restored(saved, 21, ECO), None);
        assert_eq!(restored(saved, 20, DEFAULT), None);
        assert_eq!(restored(saved, 20, PROCESS_POWER_THROTTLING_STATE { StateMask: 0, ..ECO }), None);
        let timer = PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION;
        let both = PROCESS_POWER_THROTTLING_STATE { ControlMask: timer | SPEED, StateMask: timer | SPEED, ..DEFAULT };
        assert_eq!(restored(saved, 20, both), Some(PROCESS_POWER_THROTTLING_STATE { ControlMask: timer, StateMask: timer, ..DEFAULT }));
    }
}
