//! Shared checked x86 Linux IMAGE for recognizer initialization proofs.
use crate::hosted_speech_recognition::{WhisperDiscovery, WhisperLimits};
use conduit_host_make::*;
use sha2::{Digest, Sha256};
use std::{fs, path::Path};

pub(crate) fn build(
    executable: &Path,
    model: &Path,
    coverage: &Path,
    discovery: &WhisperDiscovery,
    limits: WhisperLimits,
    address_space_bytes: u64,
) -> (CheckedHostConfiguration, HostImage) {
    let coverage_sha = format!("{:x}", Sha256::digest(fs::read(coverage).unwrap()));
    let mut configuration = parse_host_configuration_conduit(
        &include_str!("../../../profiles/linux-computer.host.conduit")
            .replace("clock/monotonic", "timer/monotonic"),
    )
    .unwrap();
    configuration.bases.push(ConfigurationBase {
        kind: "speech/recognizer".into(),
        implementation: Some(conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION.into()),
        implementations: vec![],
        initialization: Some(
            serde_json::from_value(serde_json::json!({
                "executable": executable,
                "executable_sha256": discovery.executable_sha256,
                "model": model,
                "model_sha256": discovery.model_sha256,
                "model_bytes": discovery.model_bytes,
                "language_coverage": coverage,
                "language_coverage_sha256": coverage_sha,
                "threads": limits.threads,
                "timeout_milliseconds": u64::try_from(limits.timeout.as_millis()).unwrap(),
            }))
            .unwrap(),
        ),
    });
    for (kind, implementation) in [
        ("time/tick", conduit_std_offers::TICK_IMPLEMENTATION),
        (
            conduit_tongues::ADDRESSED_CLIP_TO_TEXT_KIND,
            conduit_std_offers::ADDRESSED_CLIP_TO_TEXT_IMPLEMENTATION,
        ),
        (
            "speech/recognize-clip",
            conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION,
        ),
        (
            conduit_tongues::SPEECH_RECOGNIZE_COMMITTED_CLIPS_KIND,
            conduit_std_offers::WHISPER_COMMITTED_CLIPS_IMPLEMENTATION,
        ),
    ] {
        configuration.capabilities.push(CapabilityIntent {
            kind: kind.into(),
            pinned_implementation: Some(implementation.into()),
        });
    }
    configuration.resources.extend([
        ResourceBudget {
            id: "timer/main".into(),
            class: conduit_core::TIMER_RESOURCE_CLASS.into(),
            slots: 1,
            bytes: 512,
        },
        ResourceBudget {
            id: "speech/whisper".into(),
            class: conduit_std_offers::WHISPER_PROCESS_RESOURCE_CLASS.into(),
            slots: 1,
            bytes: address_space_bytes,
        },
    ]);
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let checked = check_host_configuration(configuration, &catalog, &packages).unwrap();
    let (image, _) = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/initial-recognizer".into(),
            toolchain_available: true,
        },
    )
    .unwrap();
    (checked, image)
}
