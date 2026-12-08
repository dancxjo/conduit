//! Bounded immutable RGBA cache reads shared by the local Source and Mask.
use super::{acquisition::PreparedDeck, decode_apod_candidate};
use serde::{de::DeserializeOwned, Deserialize};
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
struct Manifest<M> {
    photos: [ManifestPhoto<M>; 4],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestPhoto<M> {
    file: String,
    width: u16,
    height: u16,
    original_sha256: [u8; 32],
    version_sha256: [u8; 32],
    rgba_sha256: [u8; 32],
    provenance: Option<M>,
}

pub(crate) struct CachedPhoto<M> {
    pub original_sha256: [u8; 32],
    pub version_sha256: [u8; 32],
    pub width: u16,
    pub height: u16,
    pub rgba: Box<[u8]>,
    pub provenance: Option<M>,
}

pub(crate) fn load_photos<M: DeserializeOwned>(
    path: &Path,
    expected_manifest_sha256: [u8; 32],
) -> Result<[CachedPhoto<M>; 4], String> {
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
    let manifest: Manifest<M> =
        serde_json::from_slice(&bytes).map_err(|_| "native image manifest invalid")?;
    drop(bytes);
    manifest
        .photos
        .into_iter()
        .map(|photo| load_plane(&directory, photo))
        .collect::<Result<Vec<_>, _>>()?
        .try_into()
        .map_err(|_| "native image cache requires four planes".into())
}

fn load_plane<M>(directory: &File, photo: ManifestPhoto<M>) -> Result<CachedPhoto<M>, String> {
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
    Ok(CachedPhoto {
        original_sha256: photo.original_sha256,
        version_sha256: photo.version_sha256,
        width: photo.width,
        height: photo.height,
        rgba,
        provenance: photo.provenance,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestProvenance {
    date: String,
    title: String,
    asset_url: String,
    credit: Option<String>,
}

/// Reconstruct a previously checked Source deck without network or image decode.
/// Root separately admits the selected manifest and twelve MiB of preparation backing.
pub fn load_deck(path: &Path, expected_manifest_sha256: [u8; 32]) -> Result<PreparedDeck, String> {
    use super::acquisition::{version_sha256, PreparedPhoto};

    let mut photos = Vec::<PreparedPhoto>::with_capacity(4);
    for photo in load_photos::<ManifestProvenance>(path, expected_manifest_sha256)? {
        let provenance = photo
            .provenance
            .ok_or("source cache requires actual APOD provenance")?;
        let candidate_json = serde_json::to_vec(&serde_json::json!({
            "date": provenance.date, "title": provenance.title, "hdurl": provenance.asset_url,
            "copyright": provenance.credit, "media_type": "image",
        }))
        .map_err(|_| "source cache provenance encoding")?;
        let candidate = decode_apod_candidate(&candidate_json)
            .map_err(|_| "source cache provenance invalid")?;
        if candidate
            .credit
            .as_ref()
            .is_some_and(|credit| credit.len() > 256)
        {
            return Err("source cache provenance credit bound".into());
        }
        let width = u32::from(photo.width);
        let height = u32::from(photo.height);
        if photo
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .any(|pixel| pixel[3] != 255)
            || photo.version_sha256
                != version_sha256(&photo.original_sha256, width, height, &photo.rgba)
            || photos
                .iter()
                .any(|prior| prior.original_sha256() == &photo.original_sha256)
        {
            return Err("source cache exact opaque pixels or identity differ".into());
        }
        photos.push(PreparedPhoto {
            candidate,
            width,
            height,
            rgba: photo.rgba,
            original_sha256: photo.original_sha256,
            version_sha256: photo.version_sha256,
        });
    }
    Ok(PreparedDeck {
        photos: photos
            .try_into()
            .map_err(|_| "source cache requires four photographs")?,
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
    use crate::ambient_wallpaper::acquisition::version_sha256;
    use serde_json::{json, Value};
    use std::fs;

    fn fixture(directory: &Path) -> [Value; 4] {
        core::array::from_fn(|index| {
            let key = (index + 1) as u8;
            let file = format!("photo-{index}.rgba");
            let rgba = [key, 1, 2, 255];
            let original = [key; 32];
            fs::write(directory.join(&file), rgba).unwrap();
            json!({
                "file": file,
                "width": 1,
                "height": 1,
                "original_sha256": original,
                "version_sha256": version_sha256(&original, 1, 1, &rgba),
                "rgba_sha256": <[u8; 32]>::from(Sha256::digest(rgba)),
                "provenance": {
                    "date": "2026-01-01",
                    "title": "Retained photo",
                    "asset_url": "https://assets.science.nasa.gov/example.png",
                    "credit": "Retained credit",
                },
            })
        })
    }

    fn write_manifest(path: &Path, photos: &[Value; 4]) -> [u8; 32] {
        let bytes = serde_json::to_vec(&json!({"photos": photos})).unwrap();
        fs::write(path, &bytes).unwrap();
        Sha256::digest(bytes).into()
    }

    #[test]
    fn retained_source_deck_preserves_exact_pixels_versions_and_provenance() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("manifest.json");
        let mut photos = fixture(directory.path());
        let digest = write_manifest(&path, &photos);
        let deck = load_deck(&path, digest).unwrap();
        for (index, photo) in deck.photos().iter().enumerate() {
            let key = (index + 1) as u8;
            let rgba = [key, 1, 2, 255];
            assert_eq!(photo.rgba(), rgba);
            assert_eq!(photo.original_sha256(), &[key; 32]);
            assert_eq!(
                photo.version_sha256(),
                &version_sha256(&[key; 32], 1, 1, &rgba)
            );
            assert_eq!(photo.candidate().credit.as_deref(), Some("Retained credit"));
            assert_eq!(photo.license(), None);
        }

        let valid_version = photos[0]["version_sha256"].clone();
        photos[0]["version_sha256"] = photos[1]["version_sha256"].clone();
        assert!(load_deck(&path, write_manifest(&path, &photos)).is_err());
        photos[0]["version_sha256"] = valid_version;
        photos[0]["provenance"] = Value::Null;
        assert!(load_deck(&path, write_manifest(&path, &photos)).is_err());
    }
}
