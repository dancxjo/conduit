//! Linux cooperative profile. No visible staging name, replacement, or unlink.
use super::*;
use std::{
    ffi::CStr,
    io::Write,
    os::fd::{AsRawFd, FromRawFd},
};
use CreateRefusal::*;

pub(super) fn publish(
    parent: &File,
    name: &CStr,
    bytes: &[u8],
    check: impl Fn() -> Result<(), CreateRefusal>,
    write: impl FnOnce(&mut File, &[u8]) -> std::io::Result<usize>,
    linked: &AtomicBool,
) -> Result<(File, directory::FileStamp), CreateRefusal> {
    let dir = parent.as_raw_fd();
    check()?;
    // SAFETY: parent is retained. Only the fixed dot component is opened.
    let fd = unsafe {
        libc::openat(
            dir,
            c".".as_ptr(),
            libc::O_TMPFILE | libc::O_WRONLY | libc::O_CLOEXEC,
            0o600,
        )
    };
    if fd < 0 {
        return Err(Stage(std::io::Error::last_os_error().kind()));
    }
    // SAFETY: successful openat returned a fresh descriptor transferred once.
    let mut candidate = unsafe { File::from_raw_fd(fd) };
    let n = write(&mut candidate, bytes).map_err(|e| WriteFailed(e.kind()))?;
    if n != bytes.len() || candidate.metadata().map_err(|_| Sync)?.len() != bytes.len() as u64 {
        return Err(ShortWrite);
    }
    candidate.sync_all().map_err(|_| Sync)?;
    check()?;
    // SAFETY: both descriptors remain owned, both strings are terminated.
    // The destination is a single validated component. EEXIST is decisive,
    // including a raced directory or symlink. No source pathname can race.
    if unsafe { libc::linkat(fd, c"".as_ptr(), dir, name.as_ptr(), libc::AT_EMPTY_PATH) } != 0 {
        let e = std::io::Error::last_os_error();
        return Err(if e.kind() == std::io::ErrorKind::AlreadyExists {
            Exists
        } else {
            Link(e.kind())
        });
    }
    linked.store(true, Ordering::Release);
    candidate
        .sync_all()
        .and_then(|_| parent.sync_all())
        .map_err(|_| PublishedUnconfirmed)?;
    // Close the writable descriptor on return. Keep only a no-follow
    // metadata pin to disambiguate a replacement or later inode reuse.
    // SAFETY: same retained parent and checked C string as for linkat.
    let pin = unsafe {
        libc::openat(
            dir,
            name.as_ptr(),
            libc::O_PATH | libc::O_NOFOLLOW | libc::O_CLOEXEC,
        )
    };
    if pin < 0 {
        return Err(PublishedUnconfirmed);
    }
    // SAFETY: transfer the fresh descriptor exactly once.
    let pin = unsafe { File::from_raw_fd(pin) };
    let meta = candidate.metadata().map_err(|_| PublishedUnconfirmed)?;
    let saved = directory::stamp(&meta);
    if meta.nlink() != 1
        || meta.len() != bytes.len() as u64
        || pin.metadata().ok().as_ref().map(directory::stamp) != Some(saved)
    {
        return Err(PublishedUnconfirmed);
    }
    Ok((pin, saved))
}

pub(super) fn write_once(file: &mut File, data: &[u8]) -> std::io::Result<usize> {
    file.write(data)
}

#[cfg(test)]
#[path = "publication_tests.rs"]
mod tests;
