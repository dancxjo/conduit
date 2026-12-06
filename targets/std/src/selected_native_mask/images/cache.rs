//! Load the locally selected, checksummed opaque photo cache during preparation.
//! Media metadata is not interpreted by the Mask and grants no image authority.
use super::{NativeMaskImageData, NativeMaskImagePlane};
use serde::{de::IgnoredAny, Deserialize};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    os::{fd::AsRawFd, unix::ffi::OsStrExt},
    path::Path,
};

const MAXIMUM_MANIFEST_BYTES: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    photos: [ManifestPhoto; 4],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestPhoto {
    file: String,
    width: u16,
    height: u16,
    original_sha256: [u8; 32],
    version_sha256: [u8; 32],
    rgba_sha256: [u8; 32],
    #[serde(rename = "provenance")]
    _provenance: Option<IgnoredAny>,
}

impl NativeMaskImageData {
    /// Reads only the bounded, preprepared opaque RGBA selected by Root.
    /// This creates prepared data, not a read lease for any Face or Mask Play.
    pub fn load_cache(path: &Path, expected_manifest_sha256: [u8; 32]) -> Result<Self, String> {
        if path.as_os_str().len() > 2048 {
            return Err("native image manifest path too long".into());
        }
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("native image manifest basename")?;
        let directory = open_directory(path.parent().unwrap_or(Path::new(".")))?;
        let mut file = open_relative(&directory, name)?;
        let length = usize::try_from(file.metadata().map_err(|_| "manifest metadata")?.len())
            .map_err(|_| "manifest length")?;
        if length == 0 || length > MAXIMUM_MANIFEST_BYTES {
            return Err("native image manifest bound".into());
        }
        let mut bytes = vec![0; length];
        exact_read(&mut file, &mut bytes)?;
        if <[u8; 32]>::from(Sha256::digest(&bytes)) != expected_manifest_sha256 {
            return Err("native image manifest checksum differs".into());
        }
        let manifest: Manifest =
            serde_json::from_slice(&bytes).map_err(|_| "native image manifest invalid")?;
        drop(bytes);
        let planes = manifest
            .photos
            .into_iter()
            .map(|photo| load_plane(&directory, photo))
            .collect::<Result<Vec<_>, _>>()?
            .try_into()
            .map_err(|_| "native image cache requires four planes")?;
        Self::from_owned_planes(planes)
    }
}

fn load_plane(directory: &File, photo: ManifestPhoto) -> Result<NativeMaskImagePlane, String> {
    let pixels = usize::from(photo.width) * usize::from(photo.height);
    if pixels == 0 || photo.width > 1024 || photo.height > 600 {
        return Err("native image extent exceeds bound".into());
    }
    if photo.original_sha256 == [0; 32] {
        return Err("native image original identity missing".into());
    }
    let length = pixels * 4;
    let mut file = open_relative(directory, &photo.file)?;
    if file.metadata().map_err(|_| "native image metadata")?.len() != length as u64 {
        return Err("native image length differs".into());
    }
    let mut rgba = vec![0; length].into_boxed_slice();
    exact_read(&mut file, &mut rgba)?;
    if <[u8; 32]>::from(Sha256::digest(&rgba)) != photo.rgba_sha256 {
        return Err("native image checksum differs".into());
    }
    Ok(NativeMaskImagePlane {
        original_sha256: photo.original_sha256,
        version_sha256: photo.version_sha256,
        width: photo.width,
        height: photo.height,
        rgba,
    })
}

fn open_directory(path: &Path) -> Result<File, String> {
    use std::{os::fd::FromRawFd, path::Component};
    let mut directory = File::open(if path.is_absolute() { "/" } else { "." })
        .map_err(|_| "native image directory root unavailable")?;
    for (index, component) in path.components().enumerate() {
        if index >= 256 {
            return Err("native image directory component bound".into());
        }
        let name = match component {
            Component::RootDir | Component::CurDir => continue,
            Component::Normal(name) => name,
            _ => return Err("native image directory traversal refused".into()),
        };
        let name = std::ffi::CString::new(name.as_bytes())
            .map_err(|_| "native image directory component")?;
        // SAFETY: each immutable parent FD anchors one basename open; every
        // component forbids symlinks and owns its returned descriptor exactly once.
        let fd = unsafe {
            libc::openat(
                directory.as_raw_fd(),
                name.as_ptr(),
                libc::O_RDONLY | libc::O_DIRECTORY | libc::O_NOFOLLOW | libc::O_CLOEXEC,
            )
        };
        if fd < 0 {
            return Err("native image directory unavailable".into());
        }
        directory = unsafe { File::from_raw_fd(fd) };
    }
    Ok(directory)
}
fn open_relative(directory: &File, name: &str) -> Result<File, String> {
    if name.is_empty()
        || name.len() > 128
        || matches!(name, "." | "..")
        || name.contains(['/', '\\', '\0'])
    {
        return Err("native image cache path is not a basename".into());
    }
    let name = std::ffi::CString::new(name).map_err(|_| "native image cache basename")?;
    // SAFETY: held directory and valid NUL-terminated basename; returned FD has
    // unique File custody. No symlink is followed and no device/FIFO is read.
    let fd = unsafe {
        libc::openat(
            directory.as_raw_fd(),
            name.as_ptr(),
            libc::O_RDONLY | libc::O_NOFOLLOW | libc::O_CLOEXEC | libc::O_NONBLOCK,
        )
    };
    if fd < 0 {
        return Err("native image cache file unavailable".into());
    }
    use std::os::fd::FromRawFd;
    let file = unsafe { File::from_raw_fd(fd) };
    if !file
        .metadata()
        .map_err(|_| "native image file metadata")?
        .is_file()
    {
        return Err("native image cache requires regular files".into());
    }
    Ok(file)
}
fn exact_read(file: &mut File, bytes: &mut [u8]) -> Result<(), String> {
    file.read_exact(bytes)
        .map_err(|_| "native image cache truncated")?;
    if file
        .read(&mut [0u8; 1])
        .map_err(|_| "native image cache read")?
        != 0
    {
        return Err("native image cache grew".into());
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::{fs, os::unix::fs::symlink};

    fn write_manifest(directory: &Path, photos: [Value; 4]) -> (std::path::PathBuf, [u8; 32]) {
        let path = directory.join("manifest.json");
        let bytes = serde_json::to_vec(&json!({ "photos": photos })).unwrap();
        fs::write(&path, &bytes).unwrap();
        (path, Sha256::digest(bytes).into())
    }

    fn photos(directory: &Path) -> [Value; 4] {
        core::array::from_fn(|index| {
            let key = u8::try_from(index + 1).unwrap();
            let original = [key; 32];
            let rgba = [key, 16, 32, 255];
            let file = format!("photo-{index}.rgba");
            fs::write(directory.join(&file), rgba).unwrap();
            let mut version = Sha256::new();
            version.update(b"conduit-ambient-rgba-v1\0");
            version.update(original);
            version.update(1u32.to_le_bytes());
            version.update(1u32.to_le_bytes());
            version.update(rgba);
            let version: [u8; 32] = version.finalize().into();
            let rgba_sha256: [u8; 32] = Sha256::digest(rgba).into();
            json!({
                "file": file,
                "width": 1,
                "height": 1,
                "original_sha256": original,
                "version_sha256": version,
                "rgba_sha256": rgba_sha256,
                "provenance": null,
            })
        })
    }

    #[test]
    fn selected_manifest_and_all_four_opaque_planes_must_match() {
        let directory = tempfile::tempdir().unwrap();
        let (path, digest) = write_manifest(directory.path(), photos(directory.path()));
        assert!(NativeMaskImageData::load_cache(&path, digest).is_ok());
        assert!(NativeMaskImageData::load_cache(&path, [0; 32]).is_err());

        fs::write(directory.path().join("photo-0.rgba"), [5, 16, 32, 255]).unwrap();
        assert!(NativeMaskImageData::load_cache(&path, digest).is_err());
    }

    #[test]
    fn selected_cache_refuses_symlinks_and_stale_versions() {
        let directory = tempfile::tempdir().unwrap();
        let mut photos = photos(directory.path());
        let mut stale = photos[0].clone();
        stale["version_sha256"] = json!([255u8; 32].as_slice());
        let (path, digest) = write_manifest(
            directory.path(),
            [
                stale,
                photos[1].clone(),
                photos[2].clone(),
                photos[3].clone(),
            ],
        );
        assert!(NativeMaskImageData::load_cache(&path, digest).is_err());

        symlink("photo-0.rgba", directory.path().join("redirect.rgba")).unwrap();
        photos[0]["file"] = json!("redirect.rgba");
        let (path, digest) = write_manifest(directory.path(), photos);
        assert!(NativeMaskImageData::load_cache(&path, digest).is_err());
    }
}
