//! Create and reopen an owner-private Windows installation root.
use std::ffi::c_void;
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::null_mut;

use windows_sys::Win32::Foundation::{LocalFree, ERROR_ALREADY_EXISTS};
use windows_sys::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo,
    SDDL_REVISION_1, SE_FILE_OBJECT,
};
use windows_sys::Win32::Security::{
    EqualSid, GetAce, GetSecurityDescriptorControl, GetTokenInformation, TokenUser,
    ACCESS_ALLOWED_ACE, CONTAINER_INHERIT_ACE, DACL_SECURITY_INFORMATION, OBJECT_INHERIT_ACE,
    OWNER_SECURITY_INFORMATION, PSID, SECURITY_ATTRIBUTES, SE_DACL_PROTECTED, TOKEN_QUERY,
    TOKEN_USER,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateDirectoryW, FILE_ALL_ACCESS, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE,
    READ_CONTROL,
};
use windows_sys::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};

struct LocalMemory(*mut c_void);

impl Drop for LocalMemory {
    fn drop(&mut self) {
        // Win32 allocated this block through LocalAlloc.
        unsafe { LocalFree(self.0) };
    }
}

/// The parent must be a trusted per-user directory. Keep the returned handle
/// open for the transaction so the verified installation root cannot be moved.
pub(super) fn open_or_create(path: &Path) -> io::Result<std::fs::File> {
    check_parent(path)?;
    with_current_sid(|sid| {
        create_directory(path, sid)?;
        open_verified_directory(path, sid)
    })
}

/// Validate a retained root before starting a service or reading owner state.
pub(super) fn open_existing(path: &Path) -> io::Result<std::fs::File> {
    check_parent(path)?;
    with_current_sid(|sid| open_verified_directory(path, sid))
}

fn check_parent(path: &Path) -> io::Result<()> {
    let local = std::env::var_os("LOCALAPPDATA").ok_or_else(unsafe_directory)?;
    let local = std::fs::canonicalize(local)?;
    let parent = path.parent().ok_or_else(unsafe_directory)?;
    if !std::fs::canonicalize(parent)?.starts_with(local) || path.file_name().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "Windows durable state must have an existing parent under LocalAppData",
        ));
    }
    Ok(())
}

fn with_current_sid<T>(operation: impl FnOnce(PSID) -> io::Result<T>) -> io::Result<T> {
    let mut raw_token = null_mut();
    // Open the process token for a read-only identity query.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw_token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let token = unsafe { OwnedHandle::from_raw_handle(raw_token) };
    // TOKEN_USER and a Windows SID fit in this pointer-aligned buffer.
    let mut identity = [0usize; 32];
    let mut returned = 0;
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            identity.as_mut_ptr().cast(),
            size_of_val(&identity) as u32,
            &mut returned,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let sid = unsafe { (*identity.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    operation(sid)
}

fn create_directory(path: &Path, sid: PSID) -> io::Result<()> {
    let mut sid_text = null_mut();
    if unsafe { ConvertSidToStringSidW(sid, &mut sid_text) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let _sid_text = LocalMemory(sid_text.cast());
    // ConvertSidToStringSidW supplies a NUL-terminated UTF-16 SID.
    let mut sid_len = 0;
    while unsafe { *sid_text.add(sid_len) } != 0 {
        sid_len += 1;
    }
    let sid_text =
        String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(sid_text, sid_len) });
    let sddl: Vec<_> = format!("O:{sid_text}D:P(A;OICI;FA;;;{sid_text})")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut descriptor = null_mut();
    if unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut descriptor,
            null_mut(),
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    let descriptor = LocalMemory(descriptor);
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0,
        bInheritHandle: 0,
    };
    let path_utf16: Vec<_> = path.as_os_str().encode_wide().collect();
    if path_utf16.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "state path contains NUL",
        ));
    }
    let mut path_utf16 = path_utf16;
    path_utf16.push(0);
    if unsafe { CreateDirectoryW(path_utf16.as_ptr(), &attributes) } == 0 {
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_ALREADY_EXISTS as i32) {
            return Err(error);
        }
    }
    Ok(())
}

fn open_verified_directory(path: &Path, sid: PSID) -> io::Result<std::fs::File> {
    let directory = std::fs::OpenOptions::new()
        .access_mode(READ_CONTROL | FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = directory.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(unsafe_directory());
    }

    let mut owner = null_mut();
    let mut acl = null_mut();
    let mut descriptor = null_mut();
    let error = unsafe {
        GetSecurityInfo(
            directory.as_raw_handle(),
            SE_FILE_OBJECT,
            OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION,
            &mut owner,
            null_mut(),
            &mut acl,
            null_mut(),
            &mut descriptor,
        )
    };
    if error != 0 {
        return Err(io::Error::from_raw_os_error(error as i32));
    }
    let descriptor = LocalMemory(descriptor);
    let mut control = 0;
    let mut revision = 0;
    // The security descriptor owns the ACL and owner SID until this scope ends.
    unsafe {
        if GetSecurityDescriptorControl(descriptor.0, &mut control, &mut revision) == 0 {
            return Err(io::Error::last_os_error());
        }
        if owner.is_null()
            || EqualSid(owner, sid) == 0
            || acl.is_null()
            || control & SE_DACL_PROTECTED == 0
            || (*acl).AceCount != 1
        {
            return Err(unsafe_directory());
        }
        let mut ace = null_mut();
        if GetAce(acl, 0, &mut ace) == 0 {
            return Err(io::Error::last_os_error());
        }
        let header = &*ace.cast::<windows_sys::Win32::Security::ACE_HEADER>();
        if header.AceType != 0
            || header.AceFlags != (OBJECT_INHERIT_ACE | CONTAINER_INHERIT_ACE) as u8
        {
            return Err(unsafe_directory());
        }
        let ace = ace.cast::<ACCESS_ALLOWED_ACE>();
        if (*ace).Mask != FILE_ALL_ACCESS || EqualSid((&raw mut (*ace).SidStart).cast(), sid) == 0 {
            return Err(unsafe_directory());
        }
    }
    Ok(directory)
}

fn unsafe_directory() -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        "installation root is not an owner-private directory",
    )
}
