//! While Smooth shows notifications, Windows keeps its own banners to itself. They still arrive in its
//! list, which is where `notify` reads them. What was there before is written down first and given back.
use crate::util;
use smooth_core::store;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Mutex, Once};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;

const SENDERS: &str = r"Software\Microsoft\Windows\CurrentVersion\Notifications\Settings";
const VALUE: &str = "ShowBanner";
/// These are for their buttons, and a card of ours has none: an alarm to stop, headphones to connect.
const KEEP: [&str; 2] = ["Microsoft.WindowsAlarms_", "Windows.SystemToast.BthQuickPair"];

/// What each sender had before us.
type Log = BTreeMap<String, Option<u32>>;

/// Whom to silence now, noted in `log`. Somebody in there whose banner is back was switched on by the person.
fn silence(senders: &[(String, Option<u32>)], log: &mut Log) -> Vec<String> {
    let mut out = vec![];
    for (id, now) in senders {
        if *now != Some(0) && !log.contains_key(id) && !KEEP.iter().any(|k| id.starts_with(k)) {
            log.insert(id.clone(), *now);
            out.push(id.clone());
        }
    }
    out
}

static ON: AtomicBool = AtomicBool::new(false);
static ONE: Mutex<()> = Mutex::new(());

fn file() -> std::path::PathBuf {
    util::data_dir().join("banners.json")
}
fn of(id: &str) -> String {
    if id.is_empty() {
        SENDERS.into()
    } else {
        format!(r"{SENDERS}\{id}")
    }
}

/// A sender that goes by the path of its program lies several keys deep.
fn senders(under: &str, out: &mut Vec<String>) {
    for k in util::reg_keys(HKEY_CURRENT_USER, &of(under)) {
        let id = if under.is_empty() { k } else { format!(r"{under}\{k}") };
        let before = out.len();
        senders(&id, out);
        if out.len() == before {
            out.push(id);
        }
    }
}

/// Write only a value. Recreating a deleted sender would wake our own name watch.
fn set(id: &str, value: u32) {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(of(id)), None, KEY_SET_VALUE, &mut key).is_ok() {
            let _ = RegSetKeyValueW(key, None, &HSTRING::from(VALUE), REG_DWORD.0, Some(&value as *const _ as _), 4);
            let _ = RegCloseKey(key);
        }
    }
}

fn apply() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    if !ON.load(SeqCst) {
        return;
    }
    // Without the record nothing could be given back.
    let Ok(mut log) = store::journal::<Log>(&file()) else { return };
    let mut ids = vec![];
    senders("", &mut ids);
    let all: Vec<_> = ids
        .into_iter()
        .filter(|id| !log.contains_key(id))
        .map(|id| {
            let value = util::reg_u32(HKEY_CURRENT_USER, &of(&id), VALUE);
            (id, value)
        })
        .collect();
    let new = silence(&all, &mut log);
    if new.is_empty() || store::save(&file(), &log).is_err() {
        return;
    }
    for id in new {
        set(&id, 0);
    }
}

/// Give the banners back. Safe to call at any time, from any process.
pub fn restore() {
    ON.store(false, SeqCst);
    give_back();
}
fn give_back() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // Asked for again before this thread had its turn.
    if ON.load(SeqCst) {
        return;
    }
    let Ok(log) = store::journal::<Log>(&file()) else { return };
    for (id, before) in &log {
        // Anything else was set by the person meanwhile.
        if util::reg_u32(HKEY_CURRENT_USER, &of(id), VALUE) == Some(0) {
            match before {
                Some(v) => set(id, *v),
                None => util::reg_delete(HKEY_CURRENT_USER, &of(id), VALUE),
            }
        }
    }
    let _ = std::fs::remove_file(file());
}

/// Only ours from now on, or both again. Somebody who notifies for the first time is caught as Windows lists them.
pub fn only_ours(on: bool) {
    static WATCH: Once = Once::new();
    ON.store(on, SeqCst);
    if !on {
        // Also what a run that was cut short has left.
        return util::thread("banners back", give_back);
    }
    let mut first = false;
    WATCH.call_once(|| {
        first = true;
        util::thread("banner watch", || unsafe {
            let mut k = HKEY::default();
            if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(SENDERS), None, KEY_NOTIFY, &mut k).is_err() {
                return apply();
            }
            let Ok(e) = CreateEventW(None, false, false, None) else {
                let _ = RegCloseKey(k);
                return apply();
            };
            loop {
                // Arm before scanning so a sender arriving during the scan is not missed.
                let armed = RegNotifyChangeKeyValue(k, true, REG_NOTIFY_CHANGE_NAME, Some(e), true).is_ok();
                apply();
                if !armed || WaitForSingleObject(e, INFINITE) != WAIT_OBJECT_0 {
                    break;
                }
            }
            let _ = RegCloseKey(k);
            let _ = CloseHandle(e);
        });
    });
    if !first {
        util::thread("banners", apply);
    }
}

#[test]
fn only_what_was_on_is_silenced_and_remembered() {
    let s = |id: &str, v| (id.to_string(), v);
    let mut log = Log::new();
    let all = [s("a", None), s("b", Some(1)), s("off", Some(0)), s("Microsoft.WindowsAlarms_8wekyb3d8bbwe!App", None)];
    assert_eq!(silence(&all, &mut log), ["a", "b"]);
    assert_eq!(log, Log::from([s("a", None), s("b", Some(1))]));
    assert!(silence(&all, &mut log).is_empty());
    // Later: the person switched "b" on again, and somebody new arrived.
    assert_eq!(silence(&[s("a", Some(0)), s("b", Some(1)), s("new", None)], &mut log), ["new"]);
    let f = std::env::temp_dir().join(format!("smooth-banners-{}.json", std::process::id()));
    store::save(&f, &log).unwrap();
    let back: Log = store::journal(&f).unwrap();
    let _ = std::fs::remove_file(f);
    assert_eq!(back, log);
}
