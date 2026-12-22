use crate::directory::{Name, SnapshotDirectory};
use conduit_core::{
    AuthorityBinding, AuthorityGrant, BoundedResourceRef, PlannedGear, ResourceReferenceBinding,
};
use conduit_resource_snapshot::{
    PreparedSnapshotRecord, SnapshotRecordSelection, SnapshotRefusal, MAXIMUM_RECORD_BYTES,
};
use std::{
    fs::{File, Metadata},
    io,
    os::{fd::AsRawFd, unix::fs::MetadataExt},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IoStage {
    CreateCandidate,
    WriteCandidate,
    SyncCandidate,
    SyncStagedDirectory,
    PublishLink,
    RemoveCandidate,
    SyncDirectory,
    OpenRead,
    Read,
}
#[derive(Debug)]
pub enum FileSnapshotRefusal {
    Binding(SnapshotRefusal),
    InvalidKey,
    InvalidFile,
    StagedRecordMismatch,
    AlreadyAttempted,
    CandidateNameExists,
    PublishedNameExists,
    Missing,
    Io {
        stage: IoStage,
        error: io::Error,
        attempt_may_have_published: bool,
    },
}
impl From<SnapshotRefusal> for FileSnapshotRefusal {
    fn from(value: SnapshotRefusal) -> Self {
        Self::Binding(value)
    }
}
fn failure(
    stage: IoStage,
    attempt_may_have_published: bool,
    error: io::Error,
) -> FileSnapshotRefusal {
    FileSnapshotRefusal::Io {
        stage,
        error,
        attempt_may_have_published,
    }
}
/// One prepared exact reference. It reserves a finite read buffer and names,
/// but Root must separately admit disk capacity, live authority and work limits.
/// No request loop, retry, thread, catalogue or Host offer is introduced here.
pub struct PreparedFileSnapshot<'a> {
    directory: &'a SnapshotDirectory,
    record: PreparedSnapshotRecord,
    published: Name,
    candidate: Name,
    buffer: [u8; MAXIMUM_RECORD_BYTES],
    attempted: bool,
    buffer_len: usize,
}
/// Exact candidate created through a selected write binding. Publishing consumes
/// this handle. Dropping it retains the private candidate for Root reconciliation.
#[must_use = "a staged snapshot is private until its publication is completed"]
pub struct StagedFileSnapshot<'a> {
    directory: &'a SnapshotDirectory,
    published: Name,
    candidate: Name,
}

impl StagedFileSnapshot<'_> {
    /// Expose the staged candidate without replacing another published generation.
    pub fn publish(self) -> Result<(), FileSnapshotRefusal> {
        self.directory
            .link(self.candidate.cstr(), self.published.cstr())
            .map_err(|e| {
                if e.raw_os_error() == Some(libc::EEXIST) {
                    FileSnapshotRefusal::PublishedNameExists
                } else {
                    failure(IoStage::PublishLink, true, e)
                }
            })?;
        self.directory
            .unlink(self.candidate.cstr())
            .map_err(|e| failure(IoStage::RemoveCandidate, true, e))?;
        self.directory
            .sync()
            .map_err(|e| failure(IoStage::SyncDirectory, true, e))
    }
}

impl<'a> PreparedFileSnapshot<'a> {
    pub fn prepare(
        directory: &'a SnapshotDirectory,
        placement: &PlannedGear,
        reference: &BoundedResourceRef,
    ) -> Result<Self, FileSnapshotRefusal> {
        Self::from_record(
            directory,
            PreparedSnapshotRecord::prepare(placement, reference)?,
        )
    }
    /// Prepare from independently retained selections during funded initialization.
    /// Descriptors and references do not supply the original read/write authority.
    /// Root still owns actual admission, current possession and directory custody.
    pub fn prepare_selected(
        directory: &'a SnapshotDirectory,
        selected: SnapshotRecordSelection<'_>,
        reference: &BoundedResourceRef,
        original: &AuthorityGrant,
        local_reference: &ResourceReferenceBinding,
    ) -> Result<Self, FileSnapshotRefusal> {
        Self::from_record(
            directory,
            PreparedSnapshotRecord::prepare_selected(
                selected,
                reference,
                original,
                local_reference,
            )?,
        )
    }
    fn from_record(
        directory: &'a SnapshotDirectory,
        record: PreparedSnapshotRecord,
    ) -> Result<Self, FileSnapshotRefusal> {
        let published =
            Name::prepare(record.storage_key(), false).ok_or(FileSnapshotRefusal::InvalidKey)?;
        let candidate =
            Name::prepare(record.storage_key(), true).ok_or(FileSnapshotRefusal::InvalidKey)?;
        Ok(Self {
            directory,
            record,
            published,
            candidate,
            buffer: [0; MAXIMUM_RECORD_BYTES],
            attempted: false,
            buffer_len: 0,
        })
    }
    /// Success follows file sync, non-replacing link, candidate removal and
    /// directory sync. Any attempted write is terminal for this preparation.
    /// An uncertain publication requires explicit Root reconciliation, not retry.
    pub fn publish(
        &mut self,
        authority: &AuthorityBinding,
        content: &[u8],
    ) -> Result<(), FileSnapshotRefusal> {
        self.write_candidate(authority, content)?.publish()
    }

    /// Retain the exact selected bytes and sync their private name. The ordinary
    /// reader continues to resolve only the independently published name.
    pub fn stage(
        &mut self,
        authority: &AuthorityBinding,
        content: &[u8],
    ) -> Result<StagedFileSnapshot<'a>, FileSnapshotRefusal> {
        let staged = self.write_candidate(authority, content)?;
        staged
            .directory
            .sync()
            .map_err(|e| failure(IoStage::SyncStagedDirectory, false, e))?;
        Ok(staged)
    }

    /// Reconcile a transaction whose Owner has authorized final publication.
    /// Current write authority and the exact expected record are required even
    /// if the published name already exists. A second name may be removed only
    /// when it links to the same inode.
    pub fn reconcile_publication(
        &mut self,
        authority: &AuthorityBinding,
        expected_content: &[u8],
    ) -> Result<(), FileSnapshotRefusal> {
        if self.attempted {
            return Err(FileSnapshotRefusal::AlreadyAttempted);
        }

        let expected = self.record.publication(authority, expected_content)?;
        let published =
            Self::match_named_record(self.directory, &self.published, &mut self.buffer, expected)?
                .map(|(metadata, _)| metadata);
        let candidate =
            Self::match_named_record(self.directory, &self.candidate, &mut self.buffer, expected)?;
        match (published, candidate) {
            (None, None) => Err(FileSnapshotRefusal::Missing),
            (None, Some((_, file))) => {
                self.attempted = true;
                // A crash may have left all expected bytes before the original
                // file sync completed. Sync the descriptor we actually checked.
                file.sync_all()
                    .map_err(|e| failure(IoStage::SyncCandidate, false, e))?;
                drop(file);
                StagedFileSnapshot {
                    directory: self.directory,
                    published: self.published.clone(),
                    candidate: self.candidate.clone(),
                }
                .publish()
            }
            (Some(published), candidate) => {
                if let Some((candidate, _)) = candidate {
                    if (published.dev(), published.ino()) != (candidate.dev(), candidate.ino()) {
                        return Err(FileSnapshotRefusal::StagedRecordMismatch);
                    }
                    self.attempted = true;
                    self.directory
                        .unlink(self.candidate.cstr())
                        .map_err(|e| failure(IoStage::RemoveCandidate, true, e))?;
                }
                self.attempted = true;
                self.directory
                    .sync()
                    .map_err(|e| failure(IoStage::SyncDirectory, true, e))
            }
        }
    }

    fn match_named_record(
        directory: &SnapshotDirectory,
        name: &Name,
        buffer: &mut [u8; MAXIMUM_RECORD_BYTES],
        expected: &[u8],
    ) -> Result<Option<(Metadata, File)>, FileSnapshotRefusal> {
        match Self::load_named_record(directory, name, buffer) {
            Ok((length, metadata, file)) if &buffer[..length] == expected => {
                Ok(Some((metadata, file)))
            }
            Ok(_) => Err(FileSnapshotRefusal::StagedRecordMismatch),
            Err(FileSnapshotRefusal::Missing) => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn write_candidate(
        &mut self,
        authority: &AuthorityBinding,
        content: &[u8],
    ) -> Result<StagedFileSnapshot<'a>, FileSnapshotRefusal> {
        if self.attempted {
            return Err(FileSnapshotRefusal::AlreadyAttempted);
        }
        let bytes = self.record.publication(authority, content)?;
        self.attempted = true;
        // A duplicate must not leave a fresh private inode next to an
        // already published generation. Check only the selected name, after
        // authorization. The non-replacing link remains the commit fence.
        match self.directory.open(self.published.cstr(), libc::O_PATH) {
            Ok(_) => return Err(FileSnapshotRefusal::PublishedNameExists),
            Err(e) if e.raw_os_error() == Some(libc::ENOENT) => {}
            Err(e) => return Err(failure(IoStage::CreateCandidate, false, e)),
        }
        let candidate = self
            .directory
            .open(
                self.candidate.cstr(),
                libc::O_WRONLY | libc::O_CREAT | libc::O_EXCL,
            )
            .map_err(|e| {
                if e.raw_os_error() == Some(libc::EEXIST) {
                    FileSnapshotRefusal::CandidateNameExists
                } else {
                    failure(IoStage::CreateCandidate, false, e)
                }
            })?;
        // Each successful syscall consumes at least one byte. EINTR and zero
        // progress refuse rather than introducing an unbounded retry loop.
        let mut written = 0;
        while written < bytes.len() {
            // SAFETY: the immutable admitted suffix is valid for its full size.
            let count = unsafe {
                libc::write(
                    candidate.as_raw_fd(),
                    bytes[written..].as_ptr().cast(),
                    bytes.len() - written,
                )
            };
            if count <= 0 {
                return Err(failure(
                    IoStage::WriteCandidate,
                    false,
                    if count == 0 {
                        io::Error::from(io::ErrorKind::WriteZero)
                    } else {
                        io::Error::last_os_error()
                    },
                ));
            }
            written += count as usize;
        }
        candidate
            .sync_all()
            .map_err(|e| failure(IoStage::SyncCandidate, false, e))?;
        Ok(StagedFileSnapshot {
            directory: self.directory,
            published: self.published.clone(),
            candidate: self.candidate.clone(),
        })
    }
    /// Preflight authority before opening a file. Oversized, nonregular,
    /// corrupt and symlink records never become successful content.
    pub fn read<'b>(
        &'b mut self,
        authority: &AuthorityBinding,
    ) -> Result<&'b [u8], FileSnapshotRefusal> {
        self.load_record(authority)?;
        self.record
            .restore(authority, &self.buffer[..self.buffer_len])
            .map_err(Into::into)
    }
    pub(crate) fn load_record(
        &mut self,
        authority: &AuthorityBinding,
    ) -> Result<(), FileSnapshotRefusal> {
        self.record.check_read_binding(authority)?;
        self.buffer_len =
            Self::load_named_record(self.directory, &self.published, &mut self.buffer)?.0;
        Ok(())
    }

    fn load_named_record(
        directory: &SnapshotDirectory,
        name: &Name,
        buffer: &mut [u8; MAXIMUM_RECORD_BYTES],
    ) -> Result<(usize, Metadata, File), FileSnapshotRefusal> {
        let file = directory.open(name.cstr(), libc::O_RDONLY).map_err(|e| {
            if e.raw_os_error() == Some(libc::ENOENT) {
                FileSnapshotRefusal::Missing
            } else {
                failure(IoStage::OpenRead, false, e)
            }
        })?;
        let metadata = file
            .metadata()
            .map_err(|e| failure(IoStage::Read, false, e))?;
        if !metadata.is_file() || metadata.len() > MAXIMUM_RECORD_BYTES as u64 {
            return Err(FileSnapshotRefusal::InvalidFile);
        }
        let length = metadata.len() as usize;
        let mut read = 0;
        while read < length {
            // SAFETY: the mutable admitted suffix is valid for the supplied size.
            let count = unsafe {
                libc::read(
                    file.as_raw_fd(),
                    buffer[read..length].as_mut_ptr().cast(),
                    length - read,
                )
            };
            if count <= 0 {
                return Err(failure(
                    IoStage::Read,
                    false,
                    if count == 0 {
                        io::Error::from(io::ErrorKind::UnexpectedEof)
                    } else {
                        io::Error::last_os_error()
                    },
                ));
            }
            read += count as usize;
        }
        let mut extra = 0_u8;
        // SAFETY: one writable byte detects growth beyond the stat'ed extent.
        let count = unsafe { libc::read(file.as_raw_fd(), (&mut extra as *mut u8).cast(), 1) };
        if count < 0 {
            return Err(failure(IoStage::Read, false, io::Error::last_os_error()));
        }
        if count != 0 {
            return Err(FileSnapshotRefusal::InvalidFile);
        }
        Ok((length, metadata, file))
    }
}
