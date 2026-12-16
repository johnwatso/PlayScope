//! Trusted Windows directories for executables and libraries used by the elevated process.
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Component, Path, PathBuf};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::SystemInformation::{GetSystemDirectoryW, GetWindowsDirectoryW};
use windows_sys::Win32::UI::Shell::{FOLDERID_ProgramFiles, SHGetKnownFolderPath};

const MAX_WINDOWS_PATH: usize = 32_768;

fn directory(get: impl FnOnce(*mut u16, u32) -> u32) -> Option<PathBuf> {
    let mut wide = vec![0u16; MAX_WINDOWS_PATH];
    let len = get(wide.as_mut_ptr(), wide.len() as u32) as usize;
    if len == 0 || len >= wide.len() { return None }
    wide.truncate(len);
    let path = PathBuf::from(OsString::from_wide(&wide));
    path.is_absolute().then_some(path)
}

/// The directory Windows itself uses for protected system executables.
pub fn system32() -> Option<PathBuf> {
    directory(|buffer, len| unsafe { GetSystemDirectoryW(buffer, len) })
}

/// The Windows directory, which contains Explorer rather than placing it in System32.
fn windows() -> Option<PathBuf> {
    directory(|buffer, len| unsafe { GetWindowsDirectoryW(buffer, len) })
}

fn below(directory: Option<PathBuf>, relative: &str) -> Option<PathBuf> {
    let relative = Path::new(relative);
    if relative.is_absolute() || !relative.components().all(|part| matches!(part, Component::Normal(_))) {
        return None;
    }
    Some(directory?.join(relative))
}

pub fn system32_file(relative: &str) -> Option<PathBuf> { below(system32(), relative) }
pub fn windows_file(relative: &str) -> Option<PathBuf> { below(windows(), relative) }

/// Program Files from the Known Folder API, independent of the inherited environment.
pub fn program_files() -> Option<PathBuf> {
    let mut raw: *mut u16 = std::ptr::null_mut();
    let result = unsafe { SHGetKnownFolderPath(&FOLDERID_ProgramFiles, 0, std::ptr::null_mut(), &mut raw) };
    if result < 0 || raw.is_null() {
        if !raw.is_null() { unsafe { CoTaskMemFree(raw.cast()) } }
        return None;
    }
    let mut len = 0;
    while len < MAX_WINDOWS_PATH && unsafe { *raw.add(len) } != 0 { len += 1 }
    let path = if len == 0 || len == MAX_WINDOWS_PATH {
        None
    } else {
        let wide = unsafe { std::slice::from_raw_parts(raw, len) };
        Some(PathBuf::from(OsString::from_wide(wide))).filter(|path| path.is_absolute())
    };
    unsafe { CoTaskMemFree(raw.cast()) }
    path
}
