//! The installed bar can start when its user signs in, before delayed Run entries.
use crate::clean_task::{local_path, scheduler, user};
use std::path::Path;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Threading::GetCurrentProcess;
use windows::Win32::System::Variant::VARIANT;

const ARG: &str = "--logon";

fn definition(service: &ITaskService, sid: &str, file: &str) -> Result<ITaskDefinition> {
    if !local_path(file) {
        return Err(E_INVALIDARG.into());
    }
    unsafe {
        let job = service.NewTask(0)?;
        let who = BSTR::from(sid);
        let principal = job.Principal()?;
        principal.SetUserId(&who)?;
        principal.SetLogonType(TASK_LOGON_INTERACTIVE_TOKEN)?;
        principal.SetRunLevel(TASK_RUNLEVEL_LUA)?;
        let trigger: ILogonTrigger = job.Triggers()?.Create(TASK_TRIGGER_LOGON)?.cast()?;
        trigger.SetUserId(&who)?;
        let settings = job.Settings()?;
        // Interactive CPU, I/O and memory priority from the first page fault.
        settings.SetPriority(4)?;
        settings.SetDisallowStartIfOnBatteries(VARIANT_FALSE)?;
        settings.SetStopIfGoingOnBatteries(VARIANT_FALSE)?;
        settings.SetExecutionTimeLimit(&BSTR::from("PT0S"))?;
        settings.SetMultipleInstances(TASK_INSTANCES_IGNORE_NEW)?;
        let action: IExecAction = job.Actions()?.Create(TASK_ACTION_EXEC)?.cast()?;
        action.SetPath(&BSTR::from(file))?;
        action.SetArguments(&BSTR::from(ARG))?;
        Ok(job)
    }
}

// Don't replace or delete a different task that happens to have the same name.
fn ours(job: &ITaskDefinition, file: &str) -> Result<bool> {
    unsafe {
        let principal = job.Principal()?;
        let (mut level, mut logon) = (TASK_RUNLEVEL_HIGHEST, TASK_LOGON_NONE);
        principal.RunLevel(&mut level)?;
        principal.LogonType(&mut logon)?;
        if level != TASK_RUNLEVEL_LUA || logon != TASK_LOGON_INTERACTIVE_TOKEN {
            return Ok(false);
        }
        let actions = job.Actions()?;
        let mut count = 0;
        actions.Count(&mut count)?;
        if count != 1 {
            return Ok(false);
        }
        let action: IExecAction = actions.get_Item(1)?.cast()?;
        let (mut path, mut args) = (BSTR::new(), BSTR::new());
        action.Path(&mut path)?;
        action.Arguments(&mut args)?;
        Ok(path == file && args == ARG)
    }
}

fn access(file: &Path, change: Option<bool>) -> Result<bool> {
    let file = file.to_str().ok_or(E_INVALIDARG)?;
    scheduler(|service, root| unsafe {
        let sid = user(GetCurrentProcess())?;
        let name = BSTR::from(format!("Smooth Logon {sid}"));
        match root.GetTask(&name) {
            Ok(task) => {
                if !ours(&task.Definition()?, file)? {
                    return Err(E_ACCESSDENIED.into());
                }
                match change {
                    None => Ok(task.Enabled()?.as_bool()),
                    Some(false) => root.DeleteTask(&name, 0).map(|_| false),
                    Some(true) => task.SetEnabled(VARIANT_TRUE).map(|_| true),
                }
            }
            Err(e) if e.code() == ERROR_FILE_NOT_FOUND.to_hresult() => {
                if change != Some(true) {
                    return Ok(false);
                }
                let job = definition(&service, &sid, file)?;
                let empty = VARIANT::default();
                root.RegisterTaskDefinition(&name, &job, TASK_CREATE.0, &VARIANT::from(sid.as_str()), &empty, TASK_LOGON_INTERACTIVE_TOKEN, &empty)?;
                Ok(true)
            }
            Err(e) => Err(e),
        }
    })
}

pub fn enabled(file: &Path) -> bool {
    access(file, None).unwrap_or(false)
}

pub fn set(file: &Path, on: bool) -> Result<()> {
    access(file, Some(on)).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_in_is_per_user_without_elevation_delay_or_battery_cutoff() -> Result<()> {
        // Inspect an in-memory definition. Never register a task on a test machine.
        scheduler(|service, _| unsafe {
            let sid = user(GetCurrentProcess())?;
            let path = r"C:\Users\Test User\Programs\Smooth\smooth.exe";
            let job = definition(&service, &sid, path)?;
            assert!(ours(&job, path)?);
            assert!(!ours(&job, r"C:\other.exe")?);
            let mut who = BSTR::new();
            let (mut level, mut logon) = (TASK_RUNLEVEL_HIGHEST, TASK_LOGON_NONE);
            let principal = job.Principal()?;
            principal.UserId(&mut who)?;
            // The scheduler may resolve a SID to its account name when reading it back.
            let account = std::env::var("USERNAME").unwrap_or_default();
            let current = |name: &BSTR| !name.is_empty() && (name == sid.as_str() || name.to_string().rsplit('\\').next().unwrap().eq_ignore_ascii_case(&account));
            assert!(current(&who));
            principal.RunLevel(&mut level)?;
            principal.LogonType(&mut logon)?;
            assert_eq!(level, TASK_RUNLEVEL_LUA);
            assert_eq!(logon, TASK_LOGON_INTERACTIVE_TOKEN);
            let trigger: ILogonTrigger = job.Triggers()?.get_Item(1)?.cast()?;
            let (mut user, mut delay) = (BSTR::new(), BSTR::new());
            trigger.UserId(&mut user)?;
            trigger.Delay(&mut delay)?;
            assert!(current(&user));
            assert!(delay.is_empty() || delay == "PT0S");
            let settings = job.Settings()?;
            let (mut no_start, mut stop, mut limit) = (VARIANT_TRUE, VARIANT_TRUE, BSTR::new());
            let mut priority = 7;
            settings.Priority(&mut priority)?;
            assert_eq!(priority, 4);
            settings.DisallowStartIfOnBatteries(&mut no_start)?;
            settings.StopIfGoingOnBatteries(&mut stop)?;
            settings.ExecutionTimeLimit(&mut limit)?;
            assert!(!no_start.as_bool() && !stop.as_bool());
            assert_eq!(limit, "PT0S");
            Ok(())
        })
    }
}
