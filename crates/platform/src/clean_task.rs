//! The only elevated action is a fixed executable and a decimal byte. The desktop
//! user may read and run the task, but cannot edit it or replace its program.
use crate::{util, wins};
use std::fs::{self, File};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::FromRawHandle;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::*;
use windows::Win32::Security::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::WindowsAndMessaging::GetShellWindow;

const NAME: &str = "Smooth Memory Clean";
const FILE: &str = "smooth-clean.exe";
const ARGS: &str = "--clean $(Arg0)";

fn directory() -> Result<PathBuf> {
    // Use the machine's literal path. Neither setup nor the scheduler should expand
    // anything from the interactive user's environment.
    let mut buf = [0u16; 32768];
    let mut bytes = size_of_val(&buf) as u32;
    unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, w!(r"SOFTWARE\Microsoft\Windows\CurrentVersion"), w!("ProgramFilesDir"), RRF_RT_REG_SZ | RRF_NOEXPAND, None, Some(buf.as_mut_ptr().cast()), Some(&mut bytes))
            .ok()?;
    }
    let base = String::from_utf16(&buf[..(bytes as usize / 2).saturating_sub(1)]).map_err(|_| E_INVALIDARG)?;
    if !local_path(&base) || fs::symlink_metadata(&base)?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(E_ACCESSDENIED.into());
    }
    Ok(PathBuf::from(base).join("Smooth"))
}

pub(crate) fn local_path(base: &str) -> bool {
    matches!(base.as_bytes(), [b'a'..=b'z' | b'A'..=b'Z', b':', b'\\', ..]) && !base.contains(['%', '\0']) && !base.contains("$(")
}

pub(crate) fn scheduler<T>(f: impl FnOnce(ITaskService, ITaskFolder) -> Result<T>) -> Result<T> {
    unsafe {
        let init = CoInitializeEx(None, COINIT_MULTITHREADED);
        if init != RPC_E_CHANGED_MODE {
            init.ok()?;
        }
        let result = (|| {
            let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
            let empty = VARIANT::default();
            service.Connect(&empty, &empty, &empty, &empty)?;
            let root = service.GetFolder(&BSTR::from(r"\"))?;
            f(service, root)
        })();
        if init.is_ok() {
            CoUninitialize();
        }
        result
    }
}

fn task(root: &ITaskFolder) -> Result<IRegisteredTask> {
    unsafe {
        let task = root.GetTask(&BSTR::from(NAME))?;
        let definition = task.Definition()?;
        let principal = definition.Principal()?;
        let (mut level, mut logon) = (TASK_RUNLEVEL_LUA, TASK_LOGON_NONE);
        principal.RunLevel(&mut level)?;
        principal.LogonType(&mut logon)?;
        let actions = definition.Actions()?;
        let mut count = 0;
        actions.Count(&mut count)?;
        let action: IExecAction = actions.get_Item(1)?.cast()?;
        let (mut file, mut args, mut work) = (BSTR::new(), BSTR::new(), BSTR::new());
        action.Path(&mut file)?;
        action.Arguments(&mut args)?;
        action.WorkingDirectory(&mut work)?;
        let dir = directory()?;
        // Older installs used the scheduler's default working directory.
        if level != TASK_RUNLEVEL_HIGHEST
            || logon != TASK_LOGON_INTERACTIVE_TOKEN
            || count != 1
            || file != dir.join(FILE).to_string_lossy()
            || args != ARGS
            || !work.is_empty() && work != dir.to_string_lossy()
        {
            return Err(E_ACCESSDENIED.into());
        }
        Ok(task)
    }
}

pub fn installed() -> bool {
    scheduler(|_, root| task(&root).map(drop)).is_ok()
}

/// Run on a worker thread. Refuse to report the previous instance's result.
pub fn run(mask: u8) -> Result<u8> {
    scheduler(|_, root| unsafe {
        let task = task(&root)?;
        if task.State()? != TASK_STATE_READY {
            return Err(ERROR_BUSY.into());
        }
        let previous = task.LastRunTime()?;
        let _instance = task.Run(&VARIANT::from(mask.to_string().as_str()))?;
        let start = Instant::now();
        let mut started = false;
        while start.elapsed() < Duration::from_secs(65) {
            let state = task.State()?;
            // A fast invocation may finish before our first poll. A queued one
            // may still report the previous invocation's result.
            started |= state == TASK_STATE_RUNNING || task.LastRunTime()? != previous;
            if started && state == TASK_STATE_READY && task.GetInstances(0)?.Count()? == 0 {
                let code = task.LastTaskResult()?;
                if code != SCHED_S_TASK_RUNNING.0 && code != SCHED_S_TASK_QUEUED.0 {
                    return u8::try_from(code).ok().filter(|b| b & !mask == 0).ok_or_else(|| E_FAIL.into());
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Err(ERROR_TIMEOUT.into())
    })
}

pub fn request(install: bool) -> Result<()> {
    let exe = std::env::current_exe()?;
    // Keep the image in place through the consent dialog and the elevated copy.
    let _image = File::options().read(true).share_mode(FILE_SHARE_READ.0).open(&exe)?;
    util::execute(exe.to_str().ok_or(E_INVALIDARG)?, if install { "--clean-setup" } else { "--clean-remove" }, true, true)
}

pub(crate) fn user(process: HANDLE) -> Result<String> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        #[repr(C)]
        struct User(TOKEN_USER, [u8; SECURITY_MAX_SID_SIZE as usize]);
        let mut info = User(TOKEN_USER::default(), [0; SECURITY_MAX_SID_SIZE as usize]);
        let result = GetTokenInformation(token, TokenUser, Some(&mut info as *mut _ as _), size_of::<User>() as u32, &mut 0);
        let _ = CloseHandle(token);
        result?;
        let mut sid = PWSTR::null();
        ConvertSidToStringSidW(info.0.User.Sid, &mut sid)?;
        let text = sid.to_string();
        LocalFree(Some(HLOCAL(sid.0.cast())));
        Ok(text?)
    }
}

/// A different account's password in UAC cannot elevate the interactive user's token.
fn interactive_user() -> Result<String> {
    unsafe {
        let me = user(GetCurrentProcess())?;
        let shell = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, wins::pid(GetShellWindow()))?;
        let desktop = user(shell);
        let _ = CloseHandle(shell);
        if desktop? != me {
            return Err(E_ACCESSDENIED.into());
        }
        Ok(me)
    }
}

fn register(file: &Path, sid: &str) -> Result<()> {
    scheduler(|service, root| unsafe {
        let definition = service.NewTask(0)?;
        let principal = definition.Principal()?;
        principal.SetUserId(&BSTR::from(sid))?;
        principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
        principal.SetRunLevel(TASK_RUNLEVEL_HIGHEST)?;
        let settings = definition.Settings()?;
        settings.SetAllowDemandStart(VARIANT_TRUE)?;
        settings.SetDisallowStartIfOnBatteries(VARIANT_FALSE)?;
        settings.SetStopIfGoingOnBatteries(VARIANT_FALSE)?;
        settings.SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)?;
        settings.SetExecutionTimeLimit(&BSTR::from("PT1M"))?;
        let action: IExecAction = definition.Actions()?.Create(TASK_ACTION_EXEC)?.cast()?;
        action.SetPath(&BSTR::from(file.to_str().ok_or(E_INVALIDARG)?))?;
        action.SetWorkingDirectory(&BSTR::from(file.parent().and_then(Path::to_str).ok_or(E_INVALIDARG)?))?;
        action.SetArguments(&BSTR::from(ARGS))?;
        let acl = format!("O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;GRGX;;;{sid})");
        let flags = TASK_CREATE.0 | TASK_DONT_ADD_PRINCIPAL_ACE.0;
        root.RegisterTaskDefinition(&BSTR::from(NAME), &definition, flags, &VARIANT::from(sid), &VARIANT::default(), TASK_LOGON_INTERACTIVE_TOKEN, &VARIANT::from(acl.as_str()))?;
        Ok(())
    })
}

pub fn setup() -> Result<()> {
    let sid = interactive_user()?;
    let dir = directory()?;
    let file = dir.join(FILE);
    let mut source = File::options().read(true).share_mode(FILE_SHARE_READ.0).open(std::env::current_exe()?)?;
    unsafe {
        // A filesystem without persistent ACLs may silently ignore SECURITY_ATTRIBUTES.
        let mut flags = 0;
        let root = HSTRING::from(&dir.to_str().ok_or(E_INVALIDARG)?[..3]);
        GetVolumeInformationW(&root, None, None, None, Some(&mut flags), None)?;
        if flags & windows::Win32::System::SystemServices::FILE_PERSISTENT_ACLS == 0 {
            return Err(E_ACCESSDENIED.into());
        }
        // Never adopt an existing directory (it could be writable or a junction).
        // Copy bytes only. CopyFile would bring along the original file's security.
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        ConvertStringSecurityDescriptorToSecurityDescriptorW(w!("O:BAD:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FRFX;;;BU)"), SDDL_REVISION_1, &mut descriptor, None)?;
        let attr = SECURITY_ATTRIBUTES { nLength: size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: descriptor.0, ..Default::default() };
        let created = CreateDirectoryW(&HSTRING::from(dir.as_os_str()), Some(&attr));
        let ours = created.is_ok();
        let result = created.and_then(|_| {
            let handle = CreateFileW(&HSTRING::from(file.as_os_str()), GENERIC_WRITE.0, FILE_SHARE_NONE, Some(&attr), CREATE_NEW, FILE_ATTRIBUTE_NORMAL, None)?;
            let mut to = File::from_raw_handle(handle.0);
            std::io::copy(&mut source, &mut to)?;
            to.sync_all()?;
            drop(to);
            register(&file, &sid)
        });
        if ours && result.is_err() {
            // Only this invocation's newly created, protected directory.
            let _ = fs::remove_file(&file);
            let _ = fs::remove_dir(&dir);
        }
        LocalFree(Some(HLOCAL(descriptor.0)));
        result
    }
}

pub fn remove() -> Result<()> {
    let dir = directory()?;
    // Keep the directory in place and never follow a junction while elevated.
    let folder = File::options().read(true).share_mode(FILE_SHARE_READ.0).custom_flags((FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).0).open(&dir)?;
    if folder.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return Err(E_ACCESSDENIED.into());
    }
    scheduler(|_, root| unsafe {
        let task = task(&root)?;
        if matches!(task.State()?, TASK_STATE_RUNNING | TASK_STATE_QUEUED) {
            return Err(ERROR_BUSY.into());
        }
        root.DeleteTask(&BSTR::from(NAME), 0)
    })?;
    fs::remove_file(dir.join(FILE))?;
    drop(folder);
    fs::remove_dir(dir)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_paths_are_literal_and_local() {
        assert!(local_path(r"C:\Program Files"));
        for path in [r"C:relative", r"\\server\share", r"C:\%tmp%", r"C:\$(Arg0)", "C:\\x\0y"] {
            assert!(!local_path(path));
        }
    }
}
