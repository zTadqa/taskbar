use crate::util;
use smooth_core::{
    store,
    tidy::{security, Startup, Switch},
    APP,
};
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::UI::Shell::FOLDERID_Startup;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const WOW: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub icon: String,
    pub switch: Option<Startup>,
}

fn key(folder: bool) -> HSTRING {
    HSTRING::from(if folder { r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder" } else { r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run" })
}

fn approval(folder: bool, name: &str) -> Result<Option<Vec<u8>>> {
    let mut b = vec![0u8; 4096];
    let mut size = b.len() as u32;
    let status = unsafe { RegGetValueW(HKEY_CURRENT_USER, &key(folder), &HSTRING::from(name), RRF_RT_REG_BINARY, None, Some(b.as_mut_ptr().cast()), Some(&mut size)) };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    status.ok()?;
    b.truncate(size as usize);
    Ok(Some(b))
}

fn write(entry: &Startup, value: Option<&[u8]>) -> Result<()> {
    let (key, name) = (key(entry.folder), HSTRING::from(&entry.name));
    if approval(entry.folder, &entry.name)? != entry.bytes {
        return Err(E_FAIL.into());
    }
    unsafe {
        match value {
            Some(b) => RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, REG_BINARY.0, Some(b.as_ptr().cast()), b.len() as u32).ok(),
            // Only remove an approval we created, never the Run entry or shortcut.
            None => RegDeleteKeyValueW(HKEY_CURRENT_USER, &key, &name).ok(),
        }
    }
}

fn names(root: HKEY, path: &str) -> Vec<String> {
    let mut out = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(root, &HSTRING::from(path), None, KEY_QUERY_VALUE, &mut k).is_ok() {
            let mut b = vec![0; 16384];
            for i in 0.. {
                let mut n = b.len() as u32;
                if RegEnumValueW(k, i, Some(PWSTR(b.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
                    break;
                }
                if let Ok(name) = String::from_utf16(&b[..n as usize]) {
                    if !name.is_empty() && !name.contains('\0') {
                        out.push(name);
                    }
                }
            }
            let _ = RegCloseKey(k);
        }
    }
    out
}

pub fn list() -> Vec<Entry> {
    let mut rows = vec![];
    let mut add = |name: String, folder: bool, mine: bool, command: String| {
        let icon = if folder { "" } else { command.trim_start().trim_start_matches('"').split('"').next().unwrap_or("") };
        let icon = icon.split(" /").next().unwrap_or("").split(" -").next().unwrap_or("");
        let icon = if icon.to_ascii_lowercase().ends_with(".exe") && icon.as_bytes().get(1..3) == Some(b":\\") { icon } else { "" };
        let label = if folder { Path::new(&name).file_stem().and_then(|s| s.to_str()).unwrap_or(&name) } else { &name };
        if label.eq_ignore_ascii_case(APP) || icon.to_ascii_lowercase().ends_with(r"\smooth.exe") {
            return;
        }
        let switch = (mine && !command.is_empty() && !security(label) && !security(&command))
            .then(|| {
                let source = util::sha256(command.as_bytes());
                if source.is_empty() {
                    return None;
                }
                let s = Startup { name: name.clone(), folder, source, bytes: approval(folder, &name).ok()? };
                s.enabled().map(|_| s)
            })
            .flatten();
        rows.push(Entry { name: label.into(), icon: icon.into(), switch });
    };
    for (root, path) in [(HKEY_CURRENT_USER, RUN), (HKEY_LOCAL_MACHINE, RUN), (HKEY_LOCAL_MACHINE, WOW)] {
        for name in names(root, path) {
            let command = util::reg_text(root, path, &name).unwrap_or_default();
            add(name, false, root == HKEY_CURRENT_USER, command);
        }
    }
    if let Some(dir) = super::local_folder(&FOLDERID_Startup).and_then(|p| p.read_dir().ok()) {
        for f in dir.flatten() {
            let Ok(name) = f.file_name().into_string() else { continue };
            if name.eq_ignore_ascii_case("desktop.ini") || !f.file_type().is_ok_and(|t| t.is_file()) {
                continue;
            }
            let id = f.metadata().ok().map(|m| format!("{:?} {:?} {}", m.created(), m.modified(), m.len())).unwrap_or_default();
            add(name, true, true, id);
        }
    }
    rows.sort_by_key(|e| (e.switch.is_none(), e.name.to_lowercase()));
    rows
}

fn current(rows: &[Entry], expected: &Startup) -> bool {
    rows.iter().any(|r| r.switch.as_ref() == Some(expected))
}

pub fn toggle(entry: Startup) -> Result<()> {
    if !current(&list(), &entry) {
        return Err(E_FAIL.into());
    }
    let file = util::data_dir().join("startup.json");
    let mut log: Vec<Switch> = store::journal(&file)?;
    let now = unsafe { GetSystemTimeAsFileTime() };
    let new = entry.switched(crate::stats::ft(now)).ok_or(E_FAIL)?;
    let found = log.iter().position(|s| s.after == entry);
    let before = found.map_or_else(|| entry.bytes.clone(), |i| log[i].before.clone());
    let mut after = entry.clone();
    after.bytes = Some(new);
    // Keep both records across the write. After a crash only the matching one applies.
    log.push(Switch { after: after.clone(), before });
    store::save(&file, &log)?;
    write(&entry, after.bytes.as_deref())?;
    let last = log.pop().unwrap();
    log.retain(|s| s.after.name != entry.name || s.after.folder != entry.folder);
    if last.after.bytes != last.before {
        log.push(last);
    }
    store::save(&file, &log)?;
    Ok(())
}

pub fn restore() -> Result<()> {
    let file = util::data_dir().join("startup.json");
    let mut log: Vec<Switch> = store::journal(&file)?;
    if log.is_empty() {
        return Ok(());
    }
    let rows = list();
    log.retain(|s| current(&rows, &s.after) && write(&s.after, s.before.as_deref()).is_err());
    store::save(&file, &log)?;
    if log.is_empty() {
        Ok(())
    } else {
        Err(E_FAIL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_the_record_still_matching_after_a_crash_applies() {
        let mut a = Startup { name: "One".into(), folder: true, source: "shortcut".into(), bytes: Some(vec![3; 12]) };
        let rows = [Entry { name: "One".into(), icon: String::new(), switch: Some(a.clone()) }];
        assert!(current(&rows, &a));
        a.bytes = None;
        assert!(!current(&rows, &a));
        a.bytes = Some(vec![3; 12]);
        a.source = "replacement".into();
        assert!(!current(&rows, &a));
    }
}
