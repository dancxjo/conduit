//! Stage one microphone from checked metadata before the IMAGE ledger binds.
use super::*;
use crate::{
    hosted_microphone::{
        AlsaMicrophoneAdapter, AlsaMicrophoneDiscovery, AlsaMicrophoneFormat, MicrophoneLimits,
    },
    kernel_preparation::{ImageMemoryLease, StagedImageMemory},
};
use conduit_host_make::{CheckedHostConfiguration, ConfigurationValue};
use conduit_std_offers::{
    CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION, MICROPHONE_CAPTURE_RESOURCE_CLASS,
    MICROPHONE_CLIP_IMPLEMENTATION,
};
use std::time::Duration;

const BASE_KIND: &str = "audio/microphone";
const METADATA_BACKING_BYTES: usize = 2 * 1024 * 1024;

pub(crate) struct InitialMicrophone {
    pub(super) entry: BaseProviderEntry,
    pub(super) adapter: AlsaMicrophoneAdapter,
}

impl StdHost {
    pub fn from_selected_timer_and_microphone_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
    ) -> Result<Self, String> {
        bounded_image_preflight(&config, image)?;
        let memory = StagedImageMemory::verified(&config, image, checked, catalog)?;
        let microphone = InitialMicrophone::prepare(&config, image, catalog, checked, &memory)?;
        Self::from_selected_initial_bases(
            config.clone(),
            image,
            catalog,
            InitialBases {
                microphone: Some(microphone),
                memory: Some(memory),
                ..InitialBases::default()
            },
        )
    }
}

impl InitialMicrophone {
    fn prepare(
        config: &StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
        memory: &StagedImageMemory<'_>,
    ) -> Result<Self, String> {
        let mut bases = image
            .manifest
            .base_selections
            .iter()
            .filter(|base| base.kind == BASE_KIND);
        let base = bases
            .next()
            .filter(|_| bases.next().is_none())
            .ok_or("selected IMAGE requires one microphone Base")?;
        let format = match base.driver.as_str() {
            MICROPHONE_CLIP_IMPLEMENTATION => AlsaMicrophoneFormat::ExactHardware,
            CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION => AlsaMicrophoneFormat::AlsaPlug,
            _ => return Err("selected microphone Base has no ALSA implementation".into()),
        };
        let contract = catalog
            .initialization_contracts
            .get(&base.driver)
            .ok_or("selected microphone initialization contract missing")?;
        let values = checked
            .configuration()
            .bases
            .iter()
            .find(|base| base.kind == BASE_KIND)
            .and_then(|base| base.initialization.as_ref())
            .ok_or("selected microphone initialization missing")?
            .checked_values(contract)?;
        let text = |key| match values.get(key) {
            Some(ConfigurationValue::Text(value)) => Ok(value.as_str()),
            _ => Err(format!("invalid microphone text field {key}")),
        };
        let number = |key| match values.get(key) {
            Some(ConfigurationValue::U64(value)) => Ok(*value),
            _ => Err(format!("invalid microphone count field {key}")),
        };
        let device = u16::try_from(number("device")?).map_err(|_| "invalid microphone device")?;
        let card_id = text("card_id")?;
        let base_identity = text("base_identity")?;
        let duration = u32::try_from(number("capture_milliseconds")?)
            .map_err(|_| "invalid microphone capture duration")?;
        let pcm_bytes = u64::from(duration)
            * u64::from(crate::hosted_microphone::SAMPLE_RATE_HZ)
            * u64::from(crate::hosted_microphone::CHANNELS)
            * u64::from(crate::hosted_microphone::BYTES_PER_SAMPLE)
            / 1000;
        let pool_id =
            format!("std/audio/alsa-input/{base_identity}/card-{card_id}/device-{device}");
        let mut budgets = image.manifest.resource_budgets.iter().filter(|budget| {
            budget.id == pool_id || budget.class == MICROPHONE_CAPTURE_RESOURCE_CLASS
        });
        let pool = budgets
            .next()
            .filter(|_| budgets.next().is_none())
            .ok_or("selected IMAGE requires one microphone resource budget")?;
        if pool.id != pool_id
            || pool.class != MICROPHONE_CAPTURE_RESOURCE_CLASS
            || pool.slots != 1
            || pcm_bytes > pool.bytes
        {
            return Err(
                "selected microphone budget differs from the exact device or finite clip".into(),
            );
        }

        let backing =
            memory.reserve(METADATA_BACKING_BYTES + ImageMemoryLease::owned_backing_bytes())?;
        let discovery = AlsaMicrophoneDiscovery::inspect_reviewed(
            text("executable")?,
            text("executable_sha256")?,
        )
        .map_err(|error| error.to_string())?;
        let mut matches = discovery.observations.iter().filter(|endpoint| {
            endpoint.card_id == card_id
                && endpoint.device == device
                && endpoint.base_identity == base_identity
        });
        let endpoint = matches
            .next()
            .filter(|_| matches.next().is_none())
            .cloned()
            .ok_or("reviewed microphone does not identify one actual ALSA endpoint")?;
        let mut adapter = discovery
            .initialize_with_format(
                &endpoint,
                MicrophoneLimits {
                    capture_milliseconds: duration,
                    timeout: Duration::from_millis(number("timeout_milliseconds")?),
                },
                format,
            )
            .map_err(|error| error.to_string())?;
        adapter.retain_image_backing(backing);
        let selected = |offer: &CapabilityOffer| {
            image.manifest.implementations.iter().any(|implementation| {
                implementation == offer.implementation.implementation_id.as_str()
            })
        };
        let capabilities = [adapter.offer()].into_iter().filter(selected).collect();
        Ok(Self {
            entry: BaseProviderEntry {
                base_id: base.id.as_str().into(),
                provider_instance_id: format!("{pool_id}/{}", adapter.executable_sha256()).into(),
                provider_generation: config.offer_generation.0,
                implementation_id: base.driver.as_str().into(),
                mechanism_family: BASE_KIND.into(),
                enforcement_class: BaseEnforcementClass::Cooperative,
                lifecycle: BaseLifecycle::Ready,
                capabilities,
                resources: vec![resource_offer(
                    &pool_id,
                    MICROPHONE_CAPTURE_RESOURCE_CLASS,
                    1,
                )],
            },
            adapter,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_host_make::{
        build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
        BuildInputs,
    };
    use sha2::{Digest, Sha256};
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn checked_microphone_boot_lists_reviewed_device_without_starting_capture() {
        let temp = tempfile::tempdir().unwrap();
        let provider = temp.path().join("arecord");
        let listing = temp.path().join("listed");
        let capture = temp.path().join("capture-opened");
        let script = format!(
            r#"#!/bin/sh
if [ "$1" = "--capture" ] && [ "$2" = "-l" ]; then
    touch '{}'
    printf '%s\n' 'card 65535: PeteFixture [Pete fixture], device 7: Fixture [Fixture]'
else
    touch '{}'
    exit 2
fi
"#,
            listing.display(),
            capture.display()
        );
        fs::write(&provider, &script).unwrap();
        fs::set_permissions(&provider, fs::Permissions::from_mode(0o700)).unwrap();
        let digest = format!("{:x}", Sha256::digest(script.as_bytes()));
        let declaration = format!(
            r#"  base = {{kind: "audio/microphone", implementation: "std/alsa-microphone-clip@1", initialization: {{executable: {:?}, executable_sha256: "{digest}", card_id: "PeteFixture", base_identity: "alsa-card-65535", device: 7, capture_milliseconds: 1000, timeout_milliseconds: 3000}}}}
  capability = {{kind: "media/capture-microphone-clip", pinned_implementation: "std/alsa-microphone-clip@1"}}
  need = {{id: "std/audio/alsa-input/alsa-card-65535/card-PeteFixture/device-7", class: "{MICROPHONE_CAPTURE_RESOURCE_CLASS}", slots: 1, bytes: 32000}}
"#,
            provider
        );
        let source = include_str!("../../profiles/raspberry-pi-3-tick-workset.host.conduit")
            .replace("aarch64", "x86_64")
            .replace(r#"machine: "raspberry-pi-3-model-b-plus-rev-1.3", board: "raspberry-pi-3-model-b-plus-rev-1.3""#, r#"machine: "computer""#)
            .replace("raspberry-pi-os/serial@1", "hosted/serial@1")
            .replace("  limits =", &format!("{declaration}  limits ="));
        let packages = conduit_workspace_make::package_set();
        let catalog = conduit_workspace_make::catalog();
        let checked = check_host_configuration(
            parse_host_configuration_conduit(&source).unwrap(),
            &catalog,
            &packages,
        )
        .unwrap();
        let image = build_default_host_image(
            checked.profile().clone(),
            &catalog,
            &packages,
            &BuildInputs {
                source_identity: "fixture/checked-microphone".into(),
                toolchain_available: true,
            },
        )
        .unwrap()
        .0;
        let config = StdHostConfig {
            host_id: "host/checked-microphone".into(),
            boot_id: "boot/checked-microphone".into(),
            offer_generation: OfferGeneration(1),
        };
        let host = StdHost::from_selected_timer_and_microphone_image(
            config.clone(),
            &image,
            &catalog,
            &checked,
        )
        .unwrap();
        assert!(listing.exists());
        assert!(!capture.exists());
        assert_eq!(host.microphone.as_ref().unwrap().observation().device, 7);
        assert_eq!(
            host.microphone_authority_grant("grant/fixture-microphone")
                .unwrap()
                .boot_id,
            config.boot_id
        );
        fs::remove_file(listing).unwrap();
        fs::write(provider, format!("{script}\n# changed executable\n")).unwrap();
        assert!(StdHost::from_selected_timer_and_microphone_image(
            config, &image, &catalog, &checked
        )
        .err()
        .unwrap()
        .contains("SelectionDrift"));
        assert!(!temp.path().join("listed").exists());
        assert!(!capture.exists());
    }
}
