//! Everything written outside the data folder: starting with Windows, the installed copy, and
//! the connection to Claude Code. All of it belongs to the current user and can be undone.
use crate::win::{self, call, Call};
use smooth_core::i18n::tr;
use smooth_core::release::Version;
use smooth_core::store::write_atomic;
use smooth_core::APP;
use smooth_platform::{apps, clean_task, logon, taskbar, util};
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use windows::core::{w, Error, HSTRING};
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::HKEY_CURRENT_USER;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;
use windows::Win32::UI::WindowsAndMessaging::*;

type Done = windows::core::Result<()>;

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Task Manager's switch for it.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const REMOVE: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Smooth";

fn exe() -> PathBuf {
    std::env::current_exe().unwrap_or_default()
}
fn wrong(m: impl std::fmt::Display) -> Error {
    Error::new(E_FAIL, m.to_string())
}

const LOGON: &str = "LogonTask";

fn scheduled() -> bool {
    util::reg_u32(HKEY_CURRENT_USER, REMOVE, LOGON) == Some(1)
}

fn run_command() -> Option<String> {
    let approval = util::reg_bytes(HKEY_CURRENT_USER, APPROVED, APP);
    approved(util::reg_text(HKEY_CURRENT_USER, RUN, APP), approval.as_deref())
}

fn approved(command: Option<String>, approval: Option<&[u8]>) -> Option<String> {
    command.filter(|_| !approval.and_then(|b| b.first()).is_some_and(|b| b & 1 != 0))
}

pub fn autostart() -> bool {
    run_command().is_some() || scheduled() && logon::enabled(&home().join("smooth.exe"))
}

// Keep the existing Run entry until Windows has accepted the new, per-user trigger.
// A policy or a disabled scheduler must never leave the user without a bar.
fn upgrade_start(file: &Path) {
    let old = format!("\"{}\"", file.display());
    if run_command().as_deref() != Some(&old) || logon::set(file, true).is_err() {
        return;
    }
    if run_command().as_deref() == Some(&old) && util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, LOGON, 1).is_ok() {
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
        if util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_none() {
            return;
        }
    }
    if logon::set(file, false).is_ok() {
        util::reg_delete(HKEY_CURRENT_USER, REMOVE, LOGON);
    }
}

pub fn set_autostart(on: bool) -> Done {
    let installed = home().join("smooth.exe");
    if scheduled() {
        logon::set(&installed, on)?;
        if !on {
            util::reg_delete(HKEY_CURRENT_USER, REMOVE, LOGON);
        }
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
    } else if on {
        let file = exe();
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{}\"", file.display()))?;
        util::reg_delete(HKEY_CURRENT_USER, APPROVED, APP);
        if file == installed {
            upgrade_start(&file);
        }
    } else {
        util::reg_delete(HKEY_CURRENT_USER, RUN, APP);
    }
    Ok(())
}

fn folder(var: &str, rest: &str) -> PathBuf {
    PathBuf::from(std::env::var_os(var).unwrap_or_default()).join(rest)
}
fn home() -> PathBuf {
    folder("LOCALAPPDATA", r"Programs\Smooth")
}
fn shortcut() -> PathBuf {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\Smooth.lnk")
}

/// Ask the running copy to leave, and wait until its file is free.
fn stop(file: &Path) -> Done {
    call(Call::Quit);
    for _ in 0..60 {
        if !file.exists() || std::fs::OpenOptions::new().write(true).open(file).is_ok() {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    Err(wrong(tr("Smooth is still running")))
}

/// Left in the registry once the settings that come along have been given to this computer.
const GIVEN: &str = "SettingsGiven";

/// A download by the name of `Smooth-Setup.exe` installs itself when it is opened.
pub fn is_setup(exe: &Path) -> bool {
    exe.file_stem().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("setup"))
}
pub fn opened_as_setup() -> bool {
    is_setup(&exe())
}

/// Everything in one go: the program, the settings that come along, and a start with Windows. The second time it
/// only brings the program up to date, and whatever was changed since stays.
pub fn setup() -> Done {
    if let Some(p) = win::elsewhere() {
        // Two bars would fight over the same edge.
        return Err(wrong(format!("{} {p}", tr("Smooth already runs from another folder. Quit it first:"))));
    }
    // It writes its settings when it leaves.
    if let Some(pid) = call(Call::Quit) {
        if !crate::guard::ended(pid, Duration::from_secs(10)) {
            return Err(wrong(tr("Smooth is still running")));
        }
    }
    let to = home().join("smooth.exe");
    let there = util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").and_then(|v| Version::parse(&v));
    if to.is_file() && there > Some(Version::own()) {
        // An old download must not undo the updates since.
        return Command::new(&to).spawn().map(drop).map_err(wrong);
    }
    let first = util::reg_text(HKEY_CURRENT_USER, REMOVE, GIVEN).is_none();
    if first {
        put_aside(&util::data_dir().join("config.toml"), util::now()).map_err(wrong)?;
        util::reg_delete(HKEY_CURRENT_USER, APPROVED, APP);
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{}\"", to.display()))?;
    }
    install()?;
    util::reg_set_text(HKEY_CURRENT_USER, REMOVE, GIVEN, env!("CARGO_PKG_VERSION"))
}
/// Settings from before make room, but are not lost.
fn put_aside(config: &Path, now: i64) -> std::io::Result<()> {
    match std::fs::rename(config, config.with_extension(format!("before-{now}.toml"))) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        r => r,
    }
}

/// Copy this program to the user's programs, with a shortcut and an entry in Installed apps.
pub fn install() -> Done {
    // Shortcuts are written by a COM object.
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    let (from, to) = (exe(), home().join("smooth.exe"));
    if from != to {
        stop(&to)?;
        std::fs::create_dir_all(home()).map_err(wrong)?;
        std::fs::copy(&from, &to).map_err(wrong)?;
    }
    let path = to.to_string_lossy();
    apps::write_link(&shortcut(), &path, "", tr("A shell for Windows 11"))?;
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    for (k, v) in [
        ("DisplayName", APP),
        ("DisplayVersion", env!("CARGO_PKG_VERSION")),
        ("Publisher", env!("CARGO_PKG_AUTHORS")),
        ("DisplayIcon", &path),
        ("InstallLocation", &home().to_string_lossy()),
        ("UninstallString", &format!("\"{path}\" --uninstall")),
    ] {
        util::reg_set_text(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    for (k, v) in [("EstimatedSize", size), ("NoModify", 1), ("NoRepair", 1)] {
        util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, k, v)?;
    }
    if from != to && util::reg_text(HKEY_CURRENT_USER, RUN, APP).is_some() {
        util::reg_set_text(HKEY_CURRENT_USER, RUN, APP, &format!("\"{path}\""))?;
    }
    upgrade_start(&to);
    if from != to {
        Command::new(&to).spawn().map_err(wrong)?;
    }
    Ok(())
}

/// After an update: *Installed apps* in Windows should show the version that is there now.
pub fn refresh() {
    let to = home().join("smooth.exe");
    if exe() != to || util::reg_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion").is_none() {
        return;
    }
    let size = to.metadata().map(|m| m.len() / 1024).unwrap_or(0) as u32;
    let _ = util::reg_set_text(HKEY_CURRENT_USER, REMOVE, "DisplayVersion", env!("CARGO_PKG_VERSION"));
    let _ = util::reg_set_u32(HKEY_CURRENT_USER, REMOVE, "EstimatedSize", size);
    upgrade_start(&to);
}

/// Undo all of it. Settings and lists are deleted only when the user says so.
pub fn uninstall() -> Done {
    let ask = |text: &str, kind| unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from(APP), kind | MB_SETFOREGROUND) };
    if ask(tr("Remove Smooth and everything it keeps on this computer? Your settings, notes and lists are deleted too. This cannot be undone."), MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) != IDYES {
        return Ok(());
    }
    if clean_task::installed() {
        clean_task::request(false)?;
    }
    // It writes its settings when it leaves, so nothing may be deleted before.
    if let Some(pid) = call(Call::Quit) {
        if !crate::guard::ended(pid, Duration::from_secs(10)) {
            return Err(wrong(tr("Smooth is still running")));
        }
    }
    taskbar::restore();
    smooth_platform::banners::restore();
    let _ = claude_undo();
    set_autostart(false)?;
    let _ = std::fs::remove_file(shortcut());
    let (me, to, data) = (exe(), home().join("smooth.exe"), util::data_dir());
    let own = is_own(&me, &to, &data);
    if own {
        crate::update::clean();
    }
    util::reg_delete_tree(HKEY_CURRENT_USER, REMOVE);
    // A folder chosen by a variable may hold more than our files.
    let kept = std::env::var_os("SMOOTH_HOME").is_none() && data.exists() && std::fs::remove_dir_all(&data).is_err();
    if me != to {
        let _ = std::fs::remove_file(&to);
        let _ = std::fs::remove_dir(home());
    }
    if own {
        vanish(&me).map_err(wrong)?;
    }
    if kept {
        return Err(wrong(format!("{} {}", tr("Some files could not be deleted:"), data.display())));
    }
    ask(tr("Smooth has been removed."), MB_OK | MB_ICONINFORMATION);
    Ok(())
}
/// The installed copy, or one with its data beside it. A download or a build is only borrowed to do the work.
fn is_own(me: &Path, installed: &Path, data: &Path) -> bool {
    me == installed || me.parent().is_some_and(|d| d.join("data") == data)
}
/// A running program cannot delete itself, so a command does it: this one file, and its folder if nothing else is in it.
/// It tries for two minutes, as the last message may stay open for a while.
fn vanish(me: &Path) -> std::io::Result<()> {
    let (file, dir) = (me.display(), me.parent().unwrap_or(me).display());
    let line = format!("/C for /L %i in (1,1,60) do @if exist \"{file}\" (ping -n 3 127.0.0.1 >nul & del /q \"{file}\") else (rmdir \"{dir}\" & exit)");
    Command::new("cmd.exe").raw_arg(line).current_dir(std::env::temp_dir()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW.0).spawn().map(drop)
}

pub fn failed(e: &Error) {
    if std::env::var_os("SMOOTH_TEST").is_some() {
        return eprintln!("{e}");
    }
    unsafe {
        MessageBoxW(None, &HSTRING::from(e.message()), w!("Smooth"), MB_OK | MB_ICONERROR);
    }
}

// Claude Code tells its status line command how much of the limits is used. Being that command
// is the documented way to know, and needs no access to the user's account.

const FLAG: &str = "--claude-statusline";

fn claude_settings() -> PathBuf {
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| folder("USERPROFILE", ".claude")).join("settings.json")
}
/// The status line the user had before, which keeps working.
fn earlier_line() -> PathBuf {
    util::data_dir().join("claude-line.txt")
}
fn read_settings() -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let p = claude_settings();
    match std::fs::read_to_string(&p) {
        Ok(t) if t.trim().is_empty() => Ok(Default::default()),
        Ok(t) => match serde_json::from_str(t.trim_start_matches('\u{feff}')) {
            Ok(serde_json::Value::Object(m)) => Ok(m),
            // Better not to touch a file we do not understand.
            _ => Err(format!("{}: {}", tr("This file cannot be read"), p.display())),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Default::default()),
        Err(e) => Err(e.to_string()),
    }
}
fn write_settings(m: serde_json::Map<String, serde_json::Value>) -> Result<(), String> {
    let text = serde_json::to_string_pretty(&serde_json::Value::Object(m)).map_err(|e| e.to_string())?;
    write_atomic(&claude_settings(), (text + "\n").as_bytes()).map_err(|e| e.to_string())
}
fn line_of(m: &serde_json::Map<String, serde_json::Value>) -> Option<&str> {
    m.get("statusLine")?.get("command")?.as_str()
}
pub fn claude_ready() -> bool {
    read_settings().is_ok_and(|m| line_of(&m).is_some_and(|c| c.contains(FLAG)))
}
/// Called only when the user asks for it.
pub fn claude_setup() -> Result<(), String> {
    let mut m = read_settings()?;
    let p = claude_settings();
    if !p.parent().is_some_and(|d| d.is_dir()) {
        return Err(tr("Claude Code was not found on this computer").into());
    }
    match line_of(&m) {
        Some(c) if c.contains(FLAG) => {}
        Some(c) => write_atomic(&earlier_line(), c.as_bytes()).map_err(|e| e.to_string())?,
        None => {
            let _ = std::fs::remove_file(earlier_line());
        }
    }
    let copy = p.with_extension("json.before-smooth");
    if p.exists() && !copy.exists() {
        std::fs::copy(&p, &copy).map_err(|e| e.to_string())?;
    }
    // Runs in whatever shell Claude Code uses: forward slashes work in all of them.
    let path = util::short_path(&exe()).replace('\\', "/");
    let path = if path.contains(' ') { format!("\"{path}\"") } else { path };
    let mut line = m.get("statusLine").and_then(|l| l.as_object()).cloned().unwrap_or_default();
    line.insert("type".into(), "command".into());
    line.insert("command".into(), format!("{path} {FLAG}").into());
    m.insert("statusLine".into(), line.into());
    write_settings(m)
}
fn claude_undo() -> Result<(), String> {
    let mut m = read_settings()?;
    if !line_of(&m).is_some_and(|c| c.contains(FLAG)) {
        return Ok(());
    }
    match std::fs::read_to_string(earlier_line()) {
        Ok(c) => m["statusLine"]["command"] = c.into(),
        Err(_) => {
            m.shift_remove("statusLine");
        }
    }
    write_settings(m)
}

/// Windows would look in its own folder first and find the `bash` of its Linux subsystem there.
fn git_bash() -> Option<PathBuf> {
    let windows = std::env::var("SystemRoot").unwrap_or("C:\\Windows".into()).to_lowercase();
    let path = std::env::var_os("PATH")?;
    let told = std::env::var_os("CLAUDE_CODE_GIT_BASH_PATH").map(PathBuf::from);
    let found = std::env::split_paths(&path).filter(|d| {
        let d = d.to_string_lossy().to_lowercase();
        !d.starts_with(&windows) && !d.contains("windowsapps")
    });
    told.into_iter().chain(found.map(|d| d.join("bash.exe"))).find(|p| p.is_file())
}

/// The status line itself: remember the limits, then print what the user's own line prints.
pub fn claude_line() {
    let mut json = String::new();
    let _ = std::io::stdin().read_to_string(&mut json);
    let plan = smooth_core::usage::claude(&json, util::now());
    if plan.is_some() {
        let _ = write_atomic(&crate::jobs::claude_file(), json.as_bytes());
    }
    if let Ok(line) = std::fs::read_to_string(earlier_line()) {
        let bash = (std::env::var_os("MSYSTEM").is_some() || std::env::var_os("SHELL").is_some()).then(git_bash).flatten();
        let args = if bash.is_some() { &["-c"][..] } else { &["-NoProfile", "-Command"][..] };
        let mut c = Command::new(bash.unwrap_or("powershell.exe".into()));
        c.args(args).arg(line).stdin(Stdio::piped()).creation_flags(CREATE_NO_WINDOW.0);
        if let Ok(mut p) = c.spawn() {
            if let Some(mut i) = p.stdin.take() {
                let _ = i.write_all(json.as_bytes());
            }
            let _ = p.wait();
            return;
        }
    }
    let v: serde_json::Value = serde_json::from_str(&json).unwrap_or_default();
    let ai = smooth_core::config::Config::load(&crate::app::file("config.toml")).ai;
    let mut out = v.pointer("/model/display_name").and_then(|m| m.as_str()).unwrap_or("Claude").to_string();
    for w in plan.iter().flat_map(|p| &p.windows) {
        out += &format!(" · {} {:.0}%", if w.length < 86400 { "5h" } else { "7d" }, ai.shown("Claude", w.used / 100.0) * 100.0);
    }
    println!("{out}");
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn upgrading_never_enables_a_missing_or_disabled_startup_entry() {
        let cmd = Some(String::from("smooth.exe"));
        assert_eq!(approved(None, None), None);
        assert_eq!(approved(cmd.clone(), Some(&[3; 12])), None);
        assert_eq!(approved(cmd.clone(), Some(&[7; 12])), None);
        assert_eq!(approved(cmd.clone(), Some(&[2; 12])), cmd);
        assert_eq!(approved(cmd.clone(), None), cmd);
    }

    #[test]
    fn only_the_setup_installs_itself() {
        for yes in ["Smooth-Setup.exe", "smooth-setup (1).exe"] {
            assert!(is_setup(Path::new(yes)), "{yes}");
        }
        for no in ["smooth.exe", r"C:\Setup\smooth.exe", "smooth.old.exe", ""] {
            assert!(!is_setup(Path::new(no)), "{no}");
        }
    }

    #[test]
    fn only_its_own_file_goes() {
        let (to, data) = (Path::new(r"C:\P\Smooth\smooth.exe"), Path::new(r"C:\L\Smooth"));
        assert!(is_own(to, to, data));
        assert!(is_own(Path::new(r"D:\Mine\smooth.exe"), to, Path::new(r"D:\Mine\data")));
        assert!(!is_own(Path::new(r"D:\Downloads\Smooth-Setup.exe"), to, data));
    }

    #[test]
    fn a_file_vanishes_and_what_is_beside_it_stays() {
        let base = std::env::temp_dir().join(format!("smooth vanish-{}", std::process::id()));
        let (alone, shared) = (base.join("một mình"), base.join("shared"));
        for d in [&alone, &shared] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("smooth.exe"), "x").unwrap();
        }
        std::fs::write(shared.join("other.txt"), "x").unwrap();
        // Still in use at first, as after a real uninstall.
        let held = {
            use std::os::windows::fs::OpenOptionsExt;
            std::fs::OpenOptions::new().read(true).share_mode(1).open(alone.join("smooth.exe")).unwrap()
        };
        vanish(&alone.join("smooth.exe")).unwrap();
        vanish(&shared.join("smooth.exe")).unwrap();
        std::thread::sleep(Duration::from_secs(3));
        assert!(alone.join("smooth.exe").exists());
        drop(held);
        for _ in 0..100 {
            if !alone.exists() && !shared.join("smooth.exe").exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(!alone.exists() && !shared.join("smooth.exe").exists() && shared.join("other.txt").exists());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn settings_from_before_are_kept_aside() {
        let dir = std::env::temp_dir().join(format!("smooth-setup-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("config.toml");
        put_aside(&file, 7).unwrap();
        std::fs::write(&file, "mine").unwrap();
        put_aside(&file, 7).unwrap();
        assert!(!file.exists());
        assert_eq!(std::fs::read_to_string(dir.join("config.before-7.toml")).unwrap(), "mine");
        std::fs::remove_dir_all(dir).unwrap();
    }
}
