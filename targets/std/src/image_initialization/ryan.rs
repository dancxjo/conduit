//! Checked Ryan custody staged before the final IMAGE ledger binds.
use super::*;
use crate::{
    kernel_preparation::{ImageMemoryLease, StagedImageMemory},
    native_model_backing::ryan_provider::RyanBodyProvider,
};
use conduit_host_hosted::ryan_initialization::{
    CheckedRyanInitialization, RYAN_BASE_KIND, RYAN_PROVIDER_IMPLEMENTATION,
};

pub(crate) struct InitialRyan {
    pub(super) entry: BaseProviderEntry,
    pub(super) provider: RyanBodyProvider,
}

// The 63 MB checkpoint can occupy both a read buffer and a retained Arc
// during adoption. Keep conservative space for metadata and artifacts too.
const RYAN_PREPARATION_BACKING: usize = 256 * 1024 * 1024;

impl StdHost {
    pub fn from_selected_timer_and_ryan_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &conduit_host_make::CheckedHostConfiguration,
    ) -> Result<Self, String> {
        bounded_image_preflight(&config, image)?;
        let memory = StagedImageMemory::verified(&config, image, checked, catalog)?;
        let selection = CheckedRyanInitialization::from_configuration(checked)?
            .ok_or("selected IMAGE has no checked Ryan Base")?;
        let base = image
            .manifest
            .base_selections
            .iter()
            .find(|base| base.kind == RYAN_BASE_KIND && base.driver == RYAN_PROVIDER_IMPLEMENTATION)
            .ok_or("selected IMAGE has no exact Ryan Base")?;
        let lease =
            memory.reserve(RYAN_PREPARATION_BACKING + ImageMemoryLease::owned_backing_bytes())?;
        let mut provider = RyanBodyProvider::from_checked_image(&config, selection)?;
        let capabilities = provider
            .selected_offers()
            .into_iter()
            .filter(|offer| {
                image
                    .manifest
                    .implementations
                    .iter()
                    .any(|id| id == offer.implementation.implementation_id.as_str())
            })
            .collect::<Vec<_>>();
        if !capabilities.iter().any(|offer| {
            offer.implementation.implementation_id.as_str()
                == conduit_std_offers::RYAN_STREAM_IMPLEMENTATION
        }) {
            return Err("selected IMAGE has no Ryan synthesis Back".into());
        }
        let instance_id = provider.authority_grant().grant_id.as_str().into();
        let pool = provider.bind_image_base(&base.id, lease);
        let entry = BaseProviderEntry {
            base_id: base.id.as_str().into(),
            provider_instance_id: instance_id,
            provider_generation: config.offer_generation.0,
            implementation_id: RYAN_PROVIDER_IMPLEMENTATION.into(),
            mechanism_family: RYAN_BASE_KIND.into(),
            enforcement_class: BaseEnforcementClass::Cooperative,
            lifecycle: BaseLifecycle::Ready,
            capabilities,
            resources: vec![pool],
        };
        Self::from_selected_initial_bases(
            config.clone(),
            image,
            catalog,
            InitialBases {
                ryan: Some(InitialRyan { entry, provider }),
                memory: Some(memory),
                ..InitialBases::default()
            },
        )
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
    use std::{fs, path::PathBuf};

    #[test]
    #[ignore = "requires reviewed Ryan assets and the native worker"]
    fn checked_image_initializes_exact_ryan_provider_on_original_ledger() {
        #[derive(serde::Deserialize)]
        struct Assets {
            checkpoint: PathBuf,
            config: PathBuf,
            pronunciation_library: PathBuf,
            runtime_library: String,
        }
        let manifest = std::env::var_os("CONDUIT_RYAN_PROOF_ASSETS").unwrap();
        let worker = PathBuf::from(std::env::var_os("CONDUIT_RYAN_PROOF_WORKER").unwrap());
        let assets: Assets = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
        let mut identity = Sha256::new();
        for path in [
            &worker,
            &assets.pronunciation_library,
            &PathBuf::from(&assets.runtime_library),
            &assets.checkpoint,
            &assets.config,
        ] {
            identity.update(Sha256::digest(fs::read(path).unwrap()));
        }
        identity.update(8u16.to_le_bytes());
        let digest = format!("{:x}", identity.finalize());
        let kind = conduit_std_offers::ryan_streaming_kind();
        let declaration = format!(
            r#"  base = {{kind: "speech/synthesizer", implementation: "std/ryan-native-provider@1", initialization: {{worker: {:?}, pronunciation_library: {:?}, config: {:?}, checkpoint: {:?}, runtime_library: {:?}, content_sha256: "{digest}", maximum_calls: 8}}}}
  capability = {{kind: "{}", pinned_implementation: "{}"}}
  need = {{id: "pool/ryan-native-voice", class: "conduit.resource/ryan-onnx-provider@1", slots: 1, bytes: 134217728}}
"#,
            worker,
            assets.pronunciation_library,
            assets.config,
            assets.checkpoint,
            assets.runtime_library,
            kind.kind_id.as_str(),
            conduit_std_offers::RYAN_STREAM_IMPLEMENTATION
        );
        let source = include_str!("../../profiles/raspberry-pi-3-tick-workset.host.conduit")
            .replace("aarch64", "x86_64")
            .replace(r#"machine: "raspberry-pi-3-model-b-plus-rev-1.3", board: "raspberry-pi-3-model-b-plus-rev-1.3""#, r#"machine: "computer""#)
            .replace("raspberry-pi-os/serial@1", "hosted/serial@1")
            .replace("67108864", "1610612736")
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
                source_identity: "fixture/checked-ryan-boot".into(),
                toolchain_available: true,
            },
        )
        .unwrap()
        .0;
        let config = StdHostConfig {
            host_id: "host/checked-ryan".into(),
            boot_id: "boot/checked-ryan".into(),
            offer_generation: OfferGeneration(1),
        };
        let host = StdHost::from_selected_timer_and_ryan_image(config, &image, &catalog, &checked)
            .unwrap();
        assert!(host
            .ryan_body_voice
            .as_ref()
            .unwrap()
            .uses_image_backing(&host.kernel_resources));
        assert_eq!(
            host.selected_ryan_body_grant().unwrap().boot_id.as_str(),
            "boot/checked-ryan"
        );
        assert!(host.advertisement().capabilities.iter().any(|offer| offer
            .implementation
            .implementation_id
            .as_str()
            == conduit_std_offers::RYAN_STREAM_IMPLEMENTATION));
        assert!(host.kernel_resources.is_idle());
        println!(
            "checked IMAGE {} initialized Ryan with an original ledger lease",
            image.manifest.image_id
        );
    }
}
