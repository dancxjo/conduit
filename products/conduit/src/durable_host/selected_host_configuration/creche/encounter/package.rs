//! Retained prior Make bundle production adapted from the UF2 branch of
//! product Crèche at 250c06d33b. Opened descriptors and an anonymous package
//! keep the reviewed inputs and private invitation in owner custody.

use super::{clock, BodyBinding, PreparedCreche};
use conduit_body_make::{BuiltSpore, JoiningReleaseSelection};
use conduit_host_make::SporeOutputKind;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    os::{
        fd::{AsRawFd, FromRawFd},
        unix::fs::FileExt,
    },
    sync::atomic::{AtomicBool, Ordering},
};

pub(in crate::durable_host) struct CrechePackage {
    spore: BuiltSpore,
    artifact: File,
}

impl CrechePackage {
    pub(in crate::durable_host) fn spore(&self) -> &BuiltSpore {
        &self.spore
    }

    pub(in crate::durable_host) fn artifact_reader(&mut self) -> impl Read + Seek + '_ {
        PackageReader(&mut self.artifact)
    }
}

struct PackageReader<'a>(&'a mut File);

impl Read for PackageReader<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.0.read(bytes)
    }
}

impl Seek for PackageReader<'_> {
    fn seek(&mut self, position: io::SeekFrom) -> io::Result<u64> {
        self.0.seek(position)
    }
}

pub(super) struct Package {
    pub(super) product: CrechePackage,
    pub(super) receipt: Vec<u8>,
}

pub(super) fn produce(
    inputs: &PreparedCreche,
    binding: &BodyBinding,
    cancelled: &AtomicBool,
) -> Result<Package, String> {
    let cancelled = || cancelled.load(Ordering::Acquire);
    if cancelled() {
        return Err("Crèche cancelled before package production".into());
    }
    let (catalog, packages) = if inputs.historical_pico {
        super::super::retained_pico::replay_catalogues()?
    } else {
        (
            conduit_workspace_make::catalog(),
            conduit_workspace_make::package_set(),
        )
    };
    let spore = conduit_body_make::seal_joining_host_release(
        JoiningReleaseSelection {
            body: &binding.biography,
            invitation: &binding.invitation.claim,
            configuration: &inputs.configuration,
            output: SporeOutputKind::Uf2,
            image: &inputs.image,
            image_manifest: &inputs.image_manifest,
            release: &inputs.release,
        },
        &catalog,
        &packages,
        clock()?,
    )?;
    let mut artifact = anonymous_package(&inputs.package_directory)?;
    let receipt = conduit_body_make::write_joining_host_package(
        &inputs.release,
        &spore,
        &inputs.configuration,
        &binding.invitation,
        clock()?,
        |name| {
            if name != inputs.release.manifest().files[0].path {
                return Err("Crèche requested an unretained payload".into());
            }
            Ok(PayloadReader {
                file: &inputs.payload,
                offset: 0,
            })
        },
        &mut BoundedWriter::new(&mut artifact, inputs.maximum_artifact_bytes),
        cancelled,
    )?;
    artifact.sync_all().map_err(|e| e.to_string())?;
    artifact.rewind().map_err(|e| e.to_string())?;
    let mut receipt_bytes = Vec::new();
    serde_json::to_writer(
        BoundedWriter::new(&mut receipt_bytes, inputs.limits.maximum_evidence_bytes),
        &receipt,
    )
    .map_err(|e| format!("Crèche package receipt: {e}"))?;
    binding
        .invitation
        .validate(clock()?)
        .map_err(|e| e.to_string())?;
    if cancelled() {
        return Err("Crèche package production cancelled".into());
    }
    Ok(Package {
        product: CrechePackage { spore, artifact },
        receipt: receipt_bytes,
    })
}

// A cloned descriptor has the same open-file cursor as the original. An
// encounter reads at its own offset while keeping the selected inode in custody.
struct PayloadReader<'a> {
    file: &'a File,
    offset: u64,
}

impl Read for PayloadReader<'_> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = self.file.read_at(bytes, self.offset)?;
        self.offset = self
            .offset
            .checked_add(count as u64)
            .ok_or_else(|| io::Error::other("Crèche payload offset overflow"))?;
        Ok(count)
    }
}

impl Seek for PayloadReader<'_> {
    fn seek(&mut self, position: SeekFrom) -> io::Result<u64> {
        self.offset = match position {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::Current(delta) => self.offset.checked_add_signed(delta),
            SeekFrom::End(delta) => self.file.metadata()?.len().checked_add_signed(delta),
        }
        .ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "invalid Crèche payload offset")
        })?;
        Ok(self.offset)
    }
}

fn anonymous_package(directory: &File) -> Result<File, String> {
    // SAFETY: directory and the NUL-terminated relative path are valid.
    // O_TMPFILE creates an unnamed private file in the retained directory.
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            c".".as_ptr(),
            libc::O_TMPFILE | libc::O_EXCL | libc::O_RDWR | libc::O_CLOEXEC,
            0o600,
        )
    };
    if fd < 0 {
        return Err(format!(
            "Crèche private package staging: {}",
            io::Error::last_os_error()
        ));
    }
    // SAFETY: successful openat returns a new owned descriptor.
    Ok(unsafe { File::from_raw_fd(fd) })
}

struct BoundedWriter<W> {
    output: W,
    remaining: u64,
}

impl<W> BoundedWriter<W> {
    fn new(output: W, remaining: u64) -> Self {
        Self { output, remaining }
    }
}

impl<W: Write> Write for BoundedWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > self.remaining {
            return Err(io::Error::other(
                "Crèche package exceeded its admitted byte bound",
            ));
        }
        let written = self.output.write(bytes)?;
        self.remaining -= written as u64;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}
