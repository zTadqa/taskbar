//! The name is only used to open a file. Inspect and delete through the same
//! exclusive handle, with the chain of directories held against renames.
use smooth_core::tidy::old;
use std::fs::{self, File};
use std::os::windows::{
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::UI::Shell::FOLDERID_LocalAppData;

fn root() -> Option<PathBuf> {
    let temp = PathBuf::from(std::env::var_os("TEMP")?);
    // Never trust an environment variable pointing at a drive, a profile or a shared folder.
    let own = super::local_folder(&FOLDERID_LocalAppData)?.join("Temp");
    if !temp.to_str()?.eq_ignore_ascii_case(own.to_str()?) {
        return None;
    }
    Some(own)
}

pub fn run(clear: bool) -> Option<u64> {
    scan(&root()?, SystemTime::now(), clear)
}

const SKIP: u32 = FILE_ATTRIBUTE_REPARSE_POINT.0 | FILE_ATTRIBUTE_OFFLINE.0 | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0;

fn directory(path: &Path) -> Option<File> {
    let f = File::options()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .ok()?;
    let meta = f.metadata().ok()?;
    (meta.is_dir() && meta.file_attributes() & SKIP == 0).then_some(f)
}

fn scan(root: &Path, now: SystemTime, clear: bool) -> Option<u64> {
    let chain: Vec<_> = root.ancestors().collect();
    let _held: Vec<_> = chain.into_iter().rev().map(directory).collect::<Option<_>>()?;
    visit(root, now, clear, 0)
}

fn visit(path: &Path, now: SystemTime, clear: bool, depth: usize) -> Option<u64> {
    let mut bytes = 0u64;
    for entry in fs::read_dir(path).ok()?.flatten() {
        let Ok(m) = entry.metadata() else { continue };
        if m.file_attributes() & SKIP != 0 {
            continue;
        }
        let file = entry.path();
        if m.is_dir() && depth < 64 {
            let Some(_held) = directory(&file) else { continue };
            bytes = bytes.saturating_add(visit(&file, now, clear, depth + 1).unwrap_or(0));
        } else if m.is_file() {
            bytes = bytes.saturating_add(candidate(&file, now, clear).unwrap_or(0));
        }
    }
    Some(bytes)
}

fn candidate(path: &Path, now: SystemTime, clear: bool) -> Option<u64> {
    let f = File::options().access_mode(FILE_READ_ATTRIBUTES.0 | DELETE.0).share_mode(0).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0).open(path).ok()?;
    let m = f.metadata().ok()?;
    if !m.is_file() || m.permissions().readonly() || m.file_attributes() & SKIP != 0 || !old(now, [m.created().ok()?, m.modified().ok()?, m.accessed().ok()?]) {
        return None;
    }
    let handle = HANDLE(f.as_raw_handle());
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(handle, &mut info) }.ok()?;
    if info.nNumberOfLinks != 1 {
        return None;
    }
    // A substituted directory or special Win32 spelling must not lead outside the tree.
    let mut buf = vec![0; path.as_os_str().len() + 5];
    let n = unsafe { GetFinalPathNameByHandleW(handle, &mut buf, FILE_NAME_NORMALIZED) } as usize;
    let final_path = String::from_utf16(buf.get(..n)?).ok()?;
    if !final_path.strip_prefix(r"\\?\")?.eq_ignore_ascii_case(path.to_str()?) {
        return None;
    }
    if clear {
        let delete = FILE_DISPOSITION_INFO { DeleteFile: true };
        unsafe { SetFileInformationByHandle(handle, FileDispositionInfo, (&delete as *const FILE_DISPOSITION_INFO).cast(), size_of_val(&delete) as u32) }.ok()?;
        drop(f);
        if !fs::symlink_metadata(path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound) {
            return None;
        }
    }
    Some(m.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn only_old_unlinked_idle_files_in_the_tree() {
        let base = std::env::current_exe().unwrap().parent().unwrap().join(format!("tidy-{}", std::process::id()));
        fs::create_dir(&base).unwrap();
        let root = base.join("sample");
        fs::create_dir(&root).unwrap();
        let outside = base.join("keep");
        fs::write(&outside, b"outside").unwrap();
        fs::hard_link(&outside, root.join("alias")).unwrap();
        let _ = std::os::windows::fs::symlink_file(&outside, root.join("link"));
        let _ = std::os::windows::fs::symlink_dir(&base, root.join("loop"));
        fs::create_dir(root.join("nested")).unwrap();
        let old = root.join("nested").join("old");
        fs::write(&old, b"12345").unwrap();
        let busy = root.join("open");
        fs::write(&busy, b"busy").unwrap();
        let _held = File::open(&busy).unwrap();
        let fresh = root.join("fresh");
        let later = SystemTime::now() + Duration::from_secs(4 * 86400);
        File::create(&fresh).unwrap().set_times(fs::FileTimes::new().set_accessed(later)).unwrap();
        assert_eq!(scan(&root, SystemTime::now(), false), Some(0));
        assert_eq!(scan(&root, later, false), Some(5));
        assert_eq!(scan(&root, later, true), Some(5));
        assert!(!old.exists() && busy.exists() && fresh.exists() && outside.exists() && root.join("alias").exists());
        drop(_held);
        fs::remove_dir_all(base).unwrap();
    }
}
