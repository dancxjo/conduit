//! Selected-Body directory custody; same State filenames and publication format.
//! This prevents ordinary child/final symlink escape. It does not isolate a
//! concurrently malicious directory owner or establish a filesystem grant.
use super::*;
use std::os::fd::{AsRawFd, FromRawFd};

pub(super) struct SelectedDirectory(File);
impl SelectedDirectory {
    pub(super) fn prepare(
        root: &Path,
        binding: &DurableStateBinding,
    ) -> Result<Self, DurableStateRefusal> {
        use std::os::unix::fs::OpenOptionsExt;
        // `root` is the initialized owner's prepared /proc/self/fd path, not
        // another caller-selected pathname. Retain our own descriptor custody.
        let root = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_DIRECTORY | libc::O_CLOEXEC)
            .open(root)
            .map_err(|_| DurableStateRefusal::Lost)?;
        let hash = binding_key(binding);
        let mut name = [0u8; 65];
        for (i, byte) in hash.iter().enumerate() {
            name[2 * i] = b"0123456789abcdef"[(byte >> 4) as usize];
            name[2 * i + 1] = b"0123456789abcdef"[(byte & 15) as usize];
        }
        let path = name.as_ptr().cast();
        // SAFETY: fixed NUL-terminated component and live retained root fd.
        if unsafe { libc::mkdirat(root.as_raw_fd(), path, 0o777) } != 0
            && std::io::Error::last_os_error().raw_os_error() != Some(libc::EEXIST)
        {
            return Err(DurableStateRefusal::Lost);
        }
        let fd = unsafe {
            libc::openat(
                root.as_raw_fd(),
                path,
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err(DurableStateRefusal::Lost);
        }
        let selected = Self(unsafe { File::from_raw_fd(fd) });
        // Synchronize the parent's new child-directory entry before any
        // committed State publication.
        root.sync_all().map_err(|_| DurableStateRefusal::Lost)?;
        selected.regular_or_absent(c"current")?;
        selected.regular_or_absent(c"candidate")?;
        Ok(selected)
    }
    pub(super) fn path(&self) -> PathBuf {
        PathBuf::from(format!("/proc/self/fd/{}", self.0.as_raw_fd()))
    }
    fn regular_or_absent(&self, name: &std::ffi::CStr) -> Result<bool, DurableStateRefusal> {
        let mut stat = core::mem::MaybeUninit::<libc::stat>::uninit();
        let found = unsafe {
            libc::fstatat(
                self.0.as_raw_fd(),
                name.as_ptr(),
                stat.as_mut_ptr(),
                libc::AT_SYMLINK_NOFOLLOW,
            )
        };
        if found != 0 {
            return if std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOENT) {
                Ok(false)
            } else {
                Err(DurableStateRefusal::Lost)
            };
        }
        let stat = unsafe { stat.assume_init() };
        if stat.st_mode & libc::S_IFMT != libc::S_IFREG {
            return Err(DurableStateRefusal::Lost);
        }
        Ok(true)
    }
    pub(super) fn current(&self) -> Result<Option<File>, DurableStateRefusal> {
        self.open(c"current", libc::O_RDONLY | libc::O_NOFOLLOW)
    }
    fn open(
        &self,
        name: &std::ffi::CStr,
        flags: libc::c_int,
    ) -> Result<Option<File>, DurableStateRefusal> {
        let fd = unsafe {
            libc::openat(
                self.0.as_raw_fd(),
                name.as_ptr(),
                flags | libc::O_CLOEXEC,
                0o666,
            )
        };
        if fd >= 0 {
            return Ok(Some(unsafe { File::from_raw_fd(fd) }));
        }
        if flags & libc::O_CREAT == 0
            && std::io::Error::last_os_error().raw_os_error() == Some(libc::ENOENT)
        {
            Ok(None)
        } else {
            Err(DurableStateRefusal::Lost)
        }
    }
    pub(super) fn candidate(&self) -> Result<File, DurableStateRefusal> {
        // Do not truncate a preexisting candidate inode: it may be a hardlink.
        // Refuse symlinks; unlink a stale regular candidate, then exclusively
        // create its replacement. There is deliberately no collision retry.
        if self.regular_or_absent(c"candidate")?
            && unsafe { libc::unlinkat(self.0.as_raw_fd(), c"candidate".as_ptr(), 0) } != 0
        {
            return Err(DurableStateRefusal::Lost);
        }
        self.open(
            c"candidate",
            libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL | libc::O_NOFOLLOW,
        )?
        .ok_or(DurableStateRefusal::Lost)
    }
    pub(super) fn publish(&self) -> Result<(), DurableStateRefusal> {
        if unsafe {
            libc::renameat(
                self.0.as_raw_fd(),
                c"candidate".as_ptr(),
                self.0.as_raw_fd(),
                c"current".as_ptr(),
            )
        } != 0
        {
            return Err(DurableStateRefusal::Lost);
        }
        self.0.sync_all().map_err(|_| DurableStateRefusal::Lost)
    }
}
