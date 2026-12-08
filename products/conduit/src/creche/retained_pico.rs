//! Verify the exact retained Pico W release reviewed for the Victus Crèche.
//!
//! The private catalogue and construction checks come from RP2040 Make at
//! 6a54321c853a76ecca6b211b4bcdd3b3e129bf7b. Replay their checked Source-to-IMAGE
//! correspondence only for the three pinned inputs. This catalogue has no
//! builder, deployment adapter or runtime registry entrance.

use conduit_host_make::{
    CheckedHostConfiguration, HostConfiguration, HostImage, MakeCatalog, MakePackageSet,
};

#[path = "retained_pico/catalogue.rs"]
mod catalogue;
#[path = "retained_pico/hardware_initialization.rs"]
mod hardware_initialization;

const TARGET_ID: &str = "conduitos/thumbv6m/pico-w";
const SOURCE_ID: &str = "6a54321c853a76ecca6b211b4bcdd3b3e129bf7b";
const SOURCE_SHA256: &str = "22344decdbb8f8a0cfd8c76202c78b04686a4bedebc0f3789f8301282930ae72";
const IMAGE_SHA256: &str = "e28b6f9b7dc8412c6b27f2780eaf9846548d4834a81f293287e66e800c85a3c6";
const RELEASE_SHA256: &str = "3043990d2e40246d2f2f3d55cffc0fdafdf79aac7d9250ea418ea10bfc47442b";

pub(super) fn matches(source: &str, image: &str, release: &str, binding: &HostImage) -> bool {
    binding.manifest.target == TARGET_ID
        && binding.manifest.source_identity == SOURCE_ID
        && matches_pins(source, image, release)
}

fn matches_pins(source: &str, image: &str, release: &str) -> bool {
    (source, image, release) == (SOURCE_SHA256, IMAGE_SHA256, RELEASE_SHA256)
}

pub(super) fn verify(
    source: HostConfiguration,
    image: &HostImage,
) -> Result<CheckedHostConfiguration, String> {
    let (catalog, packages) = replay_catalogues()?;
    let checked = conduit_host_make::check_host_configuration(source, &catalog, &packages)
        .map_err(|error| format!("retained Crèche destination configuration: {error:?}"))?;
    hardware_initialization::CheckedBoschHt16k33Construction::from_configuration(&checked)?;
    hardware_initialization::check_retained_wifi_construction(&checked)?;
    conduit_host_make::verify_configuration_image(&checked, image, &catalog)?;
    Ok(checked)
}

pub(super) fn replay_catalogues() -> Result<(MakeCatalog, MakePackageSet), String> {
    let packages = MakePackageSet::compose(&[&catalogue::HistoricalRp2040Catalogue])
        .map_err(|error| format!("retained Crèche catalogue: {error:?}"))?;
    let catalog = MakeCatalog::canonical().with_packages(&packages);
    Ok((catalog, packages))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historical_replay_requires_every_reviewed_pin() {
        assert!(matches_pins(SOURCE_SHA256, IMAGE_SHA256, RELEASE_SHA256));
        assert!(!matches_pins(IMAGE_SHA256, IMAGE_SHA256, RELEASE_SHA256));
        assert!(!matches_pins(SOURCE_SHA256, SOURCE_SHA256, RELEASE_SHA256));
        assert!(!matches_pins(SOURCE_SHA256, IMAGE_SHA256, SOURCE_SHA256));
    }
}
