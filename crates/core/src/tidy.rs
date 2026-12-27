//! Decisions shared by the Settings page, game worker and crash guard.
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Startup {
    pub folder: bool,
    pub name: String,
    /// Fingerprint of the command or shortcut, never its arguments.
    pub source: String,
    pub bytes: Option<Vec<u8>>,
}

impl Startup {
    pub fn enabled(&self) -> Option<bool> {
        match self.bytes.as_deref() {
            None => Some(true),
            Some([first @ (2 | 3), ..]) => Some(*first == 2),
            _ => None,
        }
    }

    pub fn switched(&self, now: u64) -> Option<Vec<u8>> {
        let off = self.enabled()?;
        let mut b = self.bytes.clone().unwrap_or_default();
        b.resize(b.len().max(12), 0);
        b[0] = if off { 3 } else { 2 };
        b[4..12].copy_from_slice(&if off { now } else { 0 }.to_le_bytes());
        Some(b)
    }
}

#[derive(Serialize, Deserialize)]
pub struct Switch {
    pub after: Startup,
    pub before: Option<Vec<u8>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Id {
    pub pid: u32,
    pub born: u64,
}

pub fn security(path: &str) -> bool {
    let path = path.to_lowercase();
    [
        "security",
        "defender",
        "msmpeng",
        "antivirus",
        "malware",
        "mbam",
        "avast",
        "avgui",
        "avira",
        "eset",
        "kaspersky",
        "norton",
        "mcafee",
        "bitdefender",
        "sophos",
        "sentinel",
        "crowdstrike",
        "falcon",
        "symantec",
        "trend micro",
        "webroot",
        "f-secure",
        "fortinet",
        "anti-cheat",
        "anticheat",
        "battleye",
        "vanguard",
        "vgtray",
    ]
    .iter()
    .any(|s| path.contains(s))
}

/// Unknown executables may be security, sound, capture or overlay components.
/// Only offer ordinary desktop applications we recognise, never generic hosts.
pub fn ordinary(exe: &str, windows: &str, front: &str) -> bool {
    let path = exe.to_lowercase();
    if windows.is_empty()
        || front.is_empty()
        || path.as_bytes().get(1..3) != Some(b":\\")
        || path == front.to_lowercase()
        || path.starts_with(&windows.to_lowercase())
        || security(&path)
        || [
            r"\windows\",
            r"\windowsapps\",
            r"\system32\",
            r"\smooth\",
            "discord",
            "teamspeak",
            "obs-studio",
            "steam",
            "nvidia",
            "overlay",
            "capture",
            "launcher",
            "gamebar",
            "overwolf",
            "audio",
            "voice",
            "xbox",
            "riot games",
            "ubisoft",
            "battle.net",
            "epic games",
        ]
        .iter()
        .any(|s| path.contains(s))
    {
        return false;
    }
    matches!(
        path.rsplit('\\').next(),
        Some(
            "chrome.exe"
                | "msedge.exe"
                | "firefox.exe"
                | "brave.exe"
                | "opera.exe"
                | "vivaldi.exe"
                | "waterfox.exe"
                | "thorium.exe"
                | "dropbox.exe"
                | "onedrive.exe"
                | "googledrivefs.exe"
                | "syncthing.exe"
                | "nextcloud.exe"
                | "megasync.exe"
                | "code.exe"
                | "code - insiders.exe"
                | "cursor.exe"
                | "devenv.exe"
                | "idea64.exe"
                | "pycharm64.exe"
                | "rider64.exe"
                | "sublime_text.exe"
                | "notepad++.exe"
                | "notion.exe"
                | "obsidian.exe"
                | "evernote.exe"
                | "figma.exe"
                | "thunderbird.exe"
                | "outlook.exe"
                | "winword.exe"
                | "excel.exe"
                | "powerpnt.exe"
                | "acrobat.exe"
                | "acrord32.exe"
                | "photoshop.exe"
                | "illustrator.exe"
                | "blender.exe"
                | "qbittorrent.exe"
                | "transmission-qt.exe"
                | "utorrent.exe"
        )
    )
}

/// Include descendants through inaccessible intermediate processes, and ancestors,
/// without protecting every other child of Explorer.
pub fn family(game: u32, parents: &HashMap<u32, u32>) -> HashSet<u32> {
    let mut skip = HashSet::from([game]);
    loop {
        let n = skip.len();
        for (&pid, parent) in parents {
            if skip.contains(parent) {
                skip.insert(pid);
            }
        }
        if skip.len() == n {
            break;
        }
    }
    let mut pid = game;
    while let Some(&parent) = parents.get(&pid) {
        if !skip.insert(parent) {
            break;
        }
        pid = parent;
    }
    skip
}

pub fn old(now: SystemTime, times: [SystemTime; 3]) -> bool {
    times.iter().all(|t| now.duration_since(*t).is_ok_and(|age| age >= Duration::from_secs(3 * 86400)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_full_days_since_creation_write_and_access() {
        let then = SystemTime::UNIX_EPOCH;
        let now = then + Duration::from_secs(3 * 86400);
        assert!(old(now, [then; 3]));
        for i in 0..3 {
            let mut times = [then; 3];
            times[i] += Duration::from_millis(1);
            assert!(!old(now, times));
        }
        assert!(!old(then, [now; 3]));
    }

    #[test]
    fn approval_keeps_extensions_and_leaves_unrecognised_states_alone() {
        let mut a = Startup { name: "Notes".into(), source: "a".into(), folder: false, bytes: None };
        assert_eq!(a.switched(123).unwrap(), [3, 0, 0, 0, 123, 0, 0, 0, 0, 0, 0, 0]);
        a.bytes = Some(vec![3, 1, 2, 4, 123, 0, 0, 0, 0, 0, 0, 0, 91]);
        assert_eq!(a.switched(123).unwrap(), [2, 1, 2, 4, 0, 0, 0, 0, 0, 0, 0, 0, 91]);
        for b in [vec![], vec![6, 1, 2], vec![7], vec![255]] {
            a.bytes = Some(b);
            assert_eq!(a.switched(123), None);
        }
    }

    #[test]
    fn protecting_the_game_does_not_exempt_all_of_explorer() {
        let tree = HashMap::from([(1, 0), (2, 1), (3, 2), (4, 3), (5, 4), (6, 1)]);
        assert_eq!(family(3, &tree), HashSet::from([0, 1, 2, 3, 4, 5]));
        let ok = |path| ordinary(path, r"D:\WinNT", r"c:\app\Chrome.exe");
        assert!(ok(r"C:\Apps\Firefox.exe"));
        for name in [
            r"C:\app\chrome.EXE",
            r"D:\WinNT\firefox.exe",
            r"C:\Windows\System32\chrome.exe",
            r"C:\Discord\chrome.exe",
            r"C:\games\AntiCheat\code.exe",
            r"C:\Program Files\NVIDIA\chrome.exe",
            r"C:\OBS-Studio\chrome.exe",
            r"C:\Steam\msedge.exe",
            r"C:\Security\firefox.exe",
            r"C:\app\unknown.exe",
            r"C:\app\smooth.exe",
        ] {
            assert!(!ok(name), "{name}");
        }
    }
}
