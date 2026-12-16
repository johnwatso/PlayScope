//! The protected machine-wide directory used by the elevated application.
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, LocalFree, ERROR_ALREADY_EXISTS, ERROR_INSUFFICIENT_BUFFER,
    ERROR_SUCCESS, HANDLE,
};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
    SetSecurityInfo, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    GetSecurityDescriptorDacl, GetSecurityDescriptorOwner, GetTokenInformation,
    DACL_SECURITY_INFORMATION, OWNER_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
    SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::Storage::FileSystem::{
    READ_CONTROL, WRITE_DAC, WRITE_OWNER, GetFileInformationByHandle,
    CreateDirectoryW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
    FILE_SHARE_WRITE,
};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows_sys::Win32::UI::Shell::{SHGetKnownFolderPath, FOLDERID_ProgramData};

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

fn current_user_sid() -> Result<String, String> {
    let mut token = std::ptr::null_mut();
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(format!(
            "Could not inspect the PlayScope account: {}",
            std::io::Error::last_os_error()
        ));
    }
    let token = Handle(token);
    let mut length = 0;
    unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            std::ptr::null_mut(),
            0,
            &mut length,
        )
    };
    if unsafe { GetLastError() } != ERROR_INSUFFICIENT_BUFFER || length == 0 {
        return Err(format!(
            "Could not size the PlayScope account identity: {}",
            std::io::Error::last_os_error()
        ));
    }
    let words = (length as usize + std::mem::size_of::<usize>() - 1)
        / std::mem::size_of::<usize>();
    let mut buffer = vec![0usize; words];
    if unsafe {
        GetTokenInformation(
            token.0,
            TokenUser,
            buffer.as_mut_ptr().cast(),
            length,
            &mut length,
        )
    } == 0
    {
        return Err(format!(
            "Could not read the PlayScope account identity: {}",
            std::io::Error::last_os_error()
        ));
    }
    let user = unsafe { &*(buffer.as_ptr().cast::<TOKEN_USER>()) };
    let mut raw = std::ptr::null_mut();
    if unsafe { ConvertSidToStringSidW(user.User.Sid, &mut raw) } == 0 || raw.is_null() {
        return Err(format!(
            "Could not format the PlayScope account identity: {}",
            std::io::Error::last_os_error()
        ));
    }
    let len = unsafe { (0..).find(|&i| *raw.add(i) == 0).unwrap() };
    let sid = String::from_utf16(unsafe { std::slice::from_raw_parts(raw, len) })
        .map_err(|_| "Windows returned an invalid PlayScope account identity.".to_string());
    unsafe { LocalFree(raw.cast()) };
    sid
}

struct Descriptor(*mut std::ffi::c_void);

impl Descriptor {
    fn new() -> Result<Self, String> {
        let user = current_user_sid()?;
        // Protect and inherit the DACL. SYSTEM, administrators, and the administrator who
        // runs PlayScope retain full access; other local accounts receive no access.
        let sddl = format!(
            "O:{user}G:SYD:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;{user})"
        );
        let text: Vec<u16> = sddl.encode_utf16().chain(Some(0)).collect();
        let mut descriptor = std::ptr::null_mut();
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                text.as_ptr(),
                1,
                &mut descriptor,
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(format!(
                "Could not create the PlayScope data security descriptor: {}",
                std::io::Error::last_os_error()
            ));
        }
        Ok(Self(descriptor))
    }

    fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0,
            bInheritHandle: 0,
        }
    }

    fn apply(&self, file: &File) -> Result<(), String> {
        let mut owner = std::ptr::null_mut();
        let mut owner_defaulted = 0;
        let mut dacl = std::ptr::null_mut();
        let mut dacl_present = 0;
        let mut dacl_defaulted = 0;
        let owner_ok = unsafe {
            GetSecurityDescriptorOwner(self.0, &mut owner, &mut owner_defaulted)
        };
        let dacl_ok = unsafe {
            GetSecurityDescriptorDacl(
                self.0,
                &mut dacl_present,
                &mut dacl,
                &mut dacl_defaulted,
            )
        };
        if owner_ok == 0 || dacl_ok == 0 || dacl_present == 0 || owner.is_null() || dacl.is_null() {
            return Err("The PlayScope data security descriptor is incomplete.".into());
        }
        let result = unsafe {
            SetSecurityInfo(
                file.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_SECURITY_INFORMATION
                    | DACL_SECURITY_INFORMATION
                    | PROTECTED_DACL_SECURITY_INFORMATION,
                owner,
                std::ptr::null_mut(),
                dacl,
                std::ptr::null_mut(),
            )
        };
        if result != ERROR_SUCCESS {
            return Err(format!(
                "Could not restrict the PlayScope data ACL: {}",
                std::io::Error::from_raw_os_error(result as i32)
            ));
        }
        Ok(())
    }
}

impl Drop for Descriptor {
    fn drop(&mut self) {
        unsafe { LocalFree(self.0) };
    }
}

fn program_data() -> Result<PathBuf, String> {
    let mut raw = std::ptr::null_mut();
    let result = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_ProgramData,
            0,
            std::ptr::null_mut(),
            &mut raw,
        )
    };
    if result < 0 || raw.is_null() {
        return Err(format!(
            "Windows could not locate ProgramData (0x{:08X}).",
            result as u32
        ));
    }
    let len = unsafe { (0..).find(|&i| *raw.add(i) == 0).unwrap() };
    let path = PathBuf::from(OsString::from_wide(unsafe {
        std::slice::from_raw_parts(raw, len)
    }));
    unsafe { CoTaskMemFree(raw.cast()) };
    Ok(path)
}

fn open_for_acl(path: &Path) -> Result<File, String> {
    OpenOptions::new()
        .access_mode(READ_CONTROL | WRITE_DAC | WRITE_OWNER | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|e| format!("Could not secure {}: {e}", path.display()))
}

/// Restricts one object and every existing child without following junctions or symbolic links.
fn secure_tree(path: &Path, descriptor: &Descriptor) -> Result<(), String> {
    let file = open_for_acl(path)?;
    let metadata = file
        .metadata()
        .map_err(|e| format!("Could not inspect {}: {e}", path.display()))?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(format!(
            "PlayScope refused the reparse point at {}.",
            path.display()
        ));
    }
    if metadata.is_file() {
        // An ACL change on a hard link also changes the file outside our tree.
        let mut info = unsafe { std::mem::zeroed() };
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
            || info.nNumberOfLinks != 1 {
            return Err(format!("Cannot verify a single link for {}.", path.display()));
        }
    }
    descriptor.apply(&file)?;
    if !metadata.is_dir() {
        return Ok(());
    }
    let entries = std::fs::read_dir(path)
        .map_err(|e| format!("Could not inspect {}: {e}", path.display()))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("Could not inspect {}: {e}", path.display()))?;
        secure_tree(&entry.path(), descriptor)?;
    }
    Ok(())
}

/// Resolves ProgramData through Windows, creates Hopwatch with a protected ACL, and repairs existing state.
pub fn prepare() -> Result<PathBuf, String> {
    let path = program_data()?.join("Hopwatch");
    let descriptor = Descriptor::new()?;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    let attributes = descriptor.attributes();
    let created = unsafe { CreateDirectoryW(wide.as_ptr(), &attributes) };
    if created == 0 && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
        return Err(format!(
            "Could not create {}: {}",
            path.display(),
            std::io::Error::last_os_error()
        ));
    }
    secure_tree(&path, &descriptor)?;
    Ok(path)
}
