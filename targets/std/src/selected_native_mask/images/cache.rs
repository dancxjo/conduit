//! Load the locally selected, checksummed opaque photo cache during preparation.
//! Media metadata is not interpreted by the Mask and grants no image authority.
use super::{NativeMaskImageData, NativeMaskImagePlane};
use crate::ambient_wallpaper::cache::load_photos;
use serde::de::IgnoredAny;
use std::path::Path;

impl NativeMaskImageData {
    /// This creates prepared data, with no read lease for any Face or Mask Play.
    pub fn load_cache(path: &Path, expected_manifest_sha256: [u8; 32]) -> Result<Self, String> {
        let planes = load_photos::<IgnoredAny>(path, expected_manifest_sha256)?.map(|photo| {
            NativeMaskImagePlane {
                original_sha256: photo.original_sha256,
                version_sha256: photo.version_sha256,
                width: photo.width,
                height: photo.height,
                rgba: photo.rgba,
            }
        });
        Self::from_owned_planes(planes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use sha2::{Digest, Sha256};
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
