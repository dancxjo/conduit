//! Validate the bounded checked IMAGE input before constructing providers.
use super::{HostImage, StdHostConfig};
use std::io::Write;

const MAXIMUM_IMAGE_BYTES: usize = 64 * 1024;

pub(super) struct ImageBytes {
    pub(super) bytes: Vec<u8>,
    maximum_bytes: usize,
}
impl Write for ImageBytes {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        if bytes.len() > self.maximum_bytes - self.bytes.len() {
            return Err(std::io::Error::other(
                "selected IMAGE exceeds finite preparation frame",
            ));
        }
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

pub(crate) fn bounded_image_preflight(
    config: &StdHostConfig,
    image: &HostImage,
) -> Result<(), String> {
    image_frame(config, image).map(drop)
}
pub(super) fn image_frame(config: &StdHostConfig, image: &HostImage) -> Result<ImageBytes, String> {
    // Bound caller identities before formatting derived provider identities.
    // Reserve their largest fixed suffix in the same finite input frame.
    const IDENTITY_SUFFIX_BYTES: usize = 1 + "/monotonic".len() + "/timer-ready/".len() + 20;
    let identity_bytes = config
        .host_id
        .as_str()
        .len()
        .checked_add(config.boot_id.as_str().len())
        .and_then(|size| size.checked_add(IDENTITY_SUFFIX_BYTES))
        .ok_or("selected timer identity exceeds finite preparation frame")?;
    let maximum_bytes = MAXIMUM_IMAGE_BYTES
        .checked_sub(identity_bytes)
        .filter(|remaining| *remaining > 0)
        .ok_or("selected timer identity exceeds finite preparation frame")?;
    if config.offer_generation.0 == 0
        || config.host_id.as_str().trim().is_empty()
        || config.boot_id.as_str().trim().is_empty()
    {
        return Err(
            "selected timer requires nonempty Host/Boot and a positive offer generation".into(),
        );
    }
    // Validate the finite serialized input BEFORE cloning any authored pool,
    // Base or provider metadata. This is not a managed-heap receipt.
    let mut bytes = ImageBytes {
        bytes: Vec::with_capacity(maximum_bytes),
        maximum_bytes,
    };
    serde_json::to_writer(&mut bytes, image)
        .map_err(|error| format!("selected IMAGE preparation: {error}"))?;
    let manifest = &image.manifest;
    macro_rules! same {
            ($($field:ident),+ $(,)?) => { $(if manifest.$field != image.payload.$field {
                return Err(format!("selected IMAGE manifest/payload mismatch: {}", stringify!($field)));
            })+ };
        }
    same!(
        declared_name,
        source_configuration_id,
        target,
        make_descriptor,
        profile_fragments,
        implementations,
        host_calls,
        resources,
        resource_budgets,
        bases,
        base_selections,
        drivers,
        driver_selections,
        lines,
        presenters,
        facilities,
        bounds
    );
    Ok(bytes)
}
