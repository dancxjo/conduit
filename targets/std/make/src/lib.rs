use conduit_host_make::{
    HostBounds, HostMakePackage, ImplementationMetadata, ImplementationOffer, MakeAnchor,
    MakeContribution, PackageCatalogContribution, PostBuildAction, PrerequisiteNode,
    SporeOutputKind, TargetDescriptor,
};
use std::collections::BTreeMap;

mod ambient_initialization;
mod builder;
mod cpu_initialization;
mod creche_initialization;
mod source_check_initialization;
pub use cpu_initialization::{CheckedCpuInitialization, CPU_BASE_KIND, CPU_IMPLEMENTATION};
pub use creche_initialization::CRECHE_ENCOUNTER_BASE_KIND;
pub use source_check_initialization::CheckedSourceCheckInitialization;
mod directory_initialization;
mod environment_recording_history_initialization;
#[cfg(target_os = "linux")]
mod linux_builder;
mod microphone_initialization;
pub mod ollama_initialization;
mod playback_initialization;
mod quantity_initialization;
mod recognition_initialization;
mod regional_initialization;
mod reported_generation_initialization;
pub mod ryan_initialization;
pub use builder::*;
#[cfg(target_os = "linux")]
pub use linux_builder::*;
pub use microphone_initialization::{
    alsa_microphone_initialization_contract, ALSA_MICROPHONE_BASE_KIND,
};

pub struct HostedMakePackage;
pub const HOSTED_TARGET_ID: &str = "std/x86_64/computer";
pub const HOSTED_WINDOWS_X86_64_TARGET_ID: &str = "std/x86_64/windows-computer";
pub const HOSTED_MACOS_AARCH64_TARGET_ID: &str = "std/aarch64/macos-computer";
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostedPlatformSupport {
    Supported,
    Planned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HostedPlatformVariant {
    pub os: &'static str,
    pub architecture: &'static str,
    pub support: HostedPlatformSupport,
    pub reason: &'static str,
}

pub const HOSTED_PLATFORM_VARIANTS: [HostedPlatformVariant; 4] = [
    HostedPlatformVariant {
        os: "linux",
        architecture: "x86_64",
        support: HostedPlatformSupport::Supported,
        reason: "reviewed native build and launch adapters are available",
    },
    HostedPlatformVariant {
        os: "linux",
        architecture: "aarch64",
        support: HostedPlatformSupport::Planned,
        reason:
            "cross-built artifacts exist, but the hosted package has no reviewed launch adapter",
    },
    HostedPlatformVariant {
        os: "windows",
        architecture: "x86_64",
        support: HostedPlatformSupport::Supported,
        reason: "reviewed native Windows build and launch adapters are available",
    },
    HostedPlatformVariant {
        os: "macos",
        architecture: "aarch64",
        support: HostedPlatformSupport::Supported,
        reason: "reviewed native macOS build and launch adapters are available",
    },
];

fn package_catalog() -> PackageCatalogContribution {
    let mut implementations: BTreeMap<_, _> = conduit_std_offers::supported_nucleus_offers()
        .into_iter()
        .chain([
            conduit_std_offers::environment_recording_history_offer()
                .expect("shipped original recording Source descriptor"),
            conduit_std_offers::environment_recording_pair_history_offer()
                .expect("shipped paired recording Source descriptor"),
            conduit_std_offers::quantity_observation_face_offer()
                .expect("shipped reported quantity Face descriptor"),
            conduit_std_offers::reported_generation_face_offer()
                .expect("shipped reported generation Face descriptor"),
            conduit_std_offers::reported_generation_pair_face_offer()
                .expect("shipped paired reported generation Face descriptor"),
            conduit_std_offers::body_wake_offer(),
            conduit_std_offers::patchbay_interaction_offer(),
            conduit_std_offers::startup_chime_offer(),
            conduit_std_offers::silent_startup_chime_offer(),
            conduit_std_offers::measurement_plot_std_offer(),
            conduit_std_offers::whisper_clip_speech_offer(),
            conduit_std_offers::speech_endpoint_offer(),
            conduit_std_offers::model_result_flow_to_text_std_offer(),
            conduit_std_offers::body_chat_prompt_std_offer(),
            conduit_std_offers::finite_body_chat_prompt_offer(),
            conduit_std_offers::empty_flow_drain_offer(),
            conduit_std_offers::playback_completion_drain_offer(),
            conduit_std_offers::flow_admission_text_offer(),
            conduit_std_offers::body_conversation_context_std_offer(),
            conduit_std_offers::body_conversation_context_snapshot_offer(),
            conduit_std_offers::audio_convert_pcm_flow_offer(),
            conduit_std_offers::audio_continuous_play_alsa_offer(),
            conduit_std_offers::audio_play_pcm_reply_alsa_offer(),
            conduit_std_offers::audio_observed_reply_play_alsa_offer(),
            conduit_std_offers::audio_convert_pcm_reply_offer_ref().clone(),
            conduit_std_offers::whisper_committed_clips_offer(),
            conduit_std_offers::addressed_turn_to_text_std_offer(),
            conduit_std_offers::addressed_clip_to_text_std_offer_ref().clone(),
            conduit_std_offers::ambient_home_source_offer()
                .expect("shipped Ambient Home observation descriptor"),
            conduit_std_offers::resident_ambient_home_face_offer()
                .expect("shipped Ambient Home Face descriptor"),
            conduit_std_offers::AmbientFaceProjection::Clock
                .offer()
                .expect("shipped ambient clock Face descriptor"),
            conduit_std_offers::AmbientFaceProjection::Wallpaper
                .offer()
                .expect("shipped ambient wallpaper Face descriptor"),
            conduit_std_offers::ambient_clock_source_offer()
                .expect("shipped standalone ambient clock observation descriptor"),
            conduit_std_offers::ambient_wallpaper_source_offer()
                .expect("shipped standalone ambient wallpaper observation descriptor"),
        ])
        .map(|offer| {
            let implementation = offer.implementation.implementation_id.as_str().to_owned();
            let mut prerequisites = offer
                .host_calls
                .iter()
                .map(|requirement| {
                    PrerequisiteNode::HostCall(requirement.contract_id.as_str().to_owned())
                })
                .chain(offer.resource_requirements.iter().map(|requirement| {
                    PrerequisiteNode::Resource(requirement.class_id.as_str().to_owned())
                }))
                .collect::<Vec<_>>();
            if conduit_std_offers::AmbientFaceProjection::for_implementation(&implementation)
                .is_some()
            {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::AMBIENT_HOME_FACE_BASE.into(),
                ));
            }
            if implementation == conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_BASE.into(),
                ));
            }
            if implementation
                == conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION
            {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE.into(),
                ));
            }
            if implementation == conduit_std_offers::QUANTITY_OBSERVATION_FACE_IMPLEMENTATION {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::QUANTITY_OBSERVATION_FACE_BASE.into(),
                ));
            }
            if implementation == conduit_std_offers::REPORTED_GENERATION_FACE_IMPLEMENTATION {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::REPORTED_GENERATION_FACE_BASE.into(),
                ));
            }
            if implementation == conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_BASE.into(),
                ));
            }
            if matches!(
                implementation.as_str(),
                conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION
            ) {
                prerequisites.push(PrerequisiteNode::Base(
                    conduit_std_offers::AMBIENT_HOME_SOURCE_BASE.into(),
                ));
            }
            if implementation == conduit_std_offers::WHISPER_COMMITTED_CLIPS_IMPLEMENTATION {
                prerequisites.push(PrerequisiteNode::Base("speech/recognizer".into()));
            }
            if matches!(
                implementation.as_str(),
                conduit_std_offers::AUDIO_CONTINUOUS_PLAY_ALSA_IMPLEMENTATION
                    | conduit_std_offers::AUDIO_PLAY_PCM_REPLY_IMPLEMENTATION
                    | conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION
            ) {
                prerequisites.push(PrerequisiteNode::Base("audio/speaker".into()));
            }
            prerequisites.sort();
            prerequisites.dedup();
            let mut targets = if matches!(
                implementation.as_str(),
                conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION
                    | conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION
                    | conduit_std_offers::QUANTITY_OBSERVATION_FACE_IMPLEMENTATION
                    | conduit_std_offers::REPORTED_GENERATION_FACE_IMPLEMENTATION
                    | conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_CLOCK_FACE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_WALLPAPER_FACE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_HOME_FACE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION
            ) {
                vec![
                    HOSTED_TARGET_ID.into(),
                    "std/aarch64/raspberry-pi-3-model-b-plus-rev-1.3".into(),
                ]
            } else {
                vec!["std/*/*".into()]
            };
            if matches!(
                implementation.as_str(),
                conduit_std_offers::AUDIO_CONTINUOUS_PLAY_ALSA_IMPLEMENTATION
                    | conduit_std_offers::AUDIO_PLAY_PCM_REPLY_IMPLEMENTATION
                    | conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION
            ) {
                targets = playback_initialization::offer().target_patterns;
            }
            if implementation == conduit_std_offers::WHISPER_COMMITTED_CLIPS_IMPLEMENTATION {
                targets = recognition_initialization::offer().target_patterns;
            }
            if matches!(
                implementation.as_str(),
                conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
                    | conduit_std_offers::AMBIENT_HOME_FACE_IMPLEMENTATION
            ) {
                targets.extend([
                    HOSTED_MACOS_AARCH64_TARGET_ID.into(),
                    HOSTED_WINDOWS_X86_64_TARGET_ID.into(),
                ]);
            }
            (
                implementation,
                ImplementationMetadata {
                    kind: offer.kind_id.as_str().to_owned(),
                    contract_revision: offer.kind_contract_revision.as_str().to_owned(),
                    targets,
                    prerequisites,
                },
            )
        })
        .collect();
    implementations.extend([
        (
            conduit_body_make::deployment_runtime_catalog::CRECHE_IMPLEMENTATION.into(),
            creche_initialization::metadata(),
        ),
        (
            conduit_std_offers::SOURCE_CHECK_IMPLEMENTATION.into(),
            source_check_initialization::metadata(),
        ),
    ]);
    implementations.extend(ryan_initialization::operation_metadata());
    implementations.extend(microphone_initialization::operation_metadata());
    implementations.extend(ollama_initialization::operation_metadata());
    PackageCatalogContribution {
        initialization_contracts: BTreeMap::from([
            ollama_initialization::catalog_entry(),
            (
                CPU_IMPLEMENTATION.into(),
                cpu_initialization::cpu_initialization_contract(),
            ),
            (
                conduit_body_make::deployment_runtime_catalog::CRECHE_IMPLEMENTATION.into(),
                creche_initialization::creche_encounter_initialization_contract(),
            ),
            (
                conduit_std_offers::SOURCE_CHECK_IMPLEMENTATION.into(),
                source_check_initialization::source_check_initialization_contract(),
            ),
            (
                conduit_std_offers::BODY_STATE_DIRECTORY_DRIVER.into(),
                directory_initialization::state_contract(),
            ),
            (
                conduit_std_offers::JSON_SNAPSHOT_DIRECTORY_DRIVER.into(),
                directory_initialization::json_contract(),
            ),
            (
                conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION.into(),
                environment_recording_history_initialization::contract(),
            ),
            (
                conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION.into(),
                environment_recording_history_initialization::pair_contract(),
            ),
            (
                conduit_std_offers::QUANTITY_OBSERVATION_FACE_DRIVER.into(),
                quantity_initialization::contract(),
            ),
            (
                conduit_std_offers::REPORTED_GENERATION_FACE_DRIVER.into(),
                reported_generation_initialization::contract(),
            ),
            (
                conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_DRIVER.into(),
                reported_generation_initialization::contract(),
            ),
            (
                conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION.into(),
                ambient_initialization::contract(),
            ),
            (
                conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION.into(),
                ambient_initialization::contract(),
            ),
            (
                conduit_std_offers::AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION.into(),
                ambient_initialization::wallpaper_contract(),
            ),
            (
                regional_initialization::IMPLEMENTATION.into(),
                regional_initialization::contract(),
            ),
            ryan_initialization::catalog_entry(),
            ryan_initialization::funded_catalog_entry(),
            (
                conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION.into(),
                recognition_initialization::whisper_initialization_contract(),
            ),
            (
                conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION.into(),
                playback_initialization::contract(),
            ),
            (
                conduit_std_offers::MICROPHONE_CLIP_IMPLEMENTATION.into(),
                alsa_microphone_initialization_contract(),
            ),
            (
                conduit_std_offers::CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION.into(),
                alsa_microphone_initialization_contract(),
            ),
        ]),
        implementations,
        dependencies: BTreeMap::from([
            creche_initialization::resource_dependency(),
            source_check_initialization::resource_dependency(),
            (
                PrerequisiteNode::Resource("conduit.resource/timer-slot@1".into()),
                vec![PrerequisiteNode::Base("timer/monotonic".into())],
            ),
            (
                PrerequisiteNode::Base("timer/monotonic".into()),
                vec![PrerequisiteNode::Driver("hosted/monotonic-clock@1".into())],
            ),
        ]),
        ..Default::default()
    }
}

fn maxima() -> HostBounds {
    HostBounds {
        static_memory_bytes: 2 * 1024 * 1024 * 1024,
        heap_arena_bytes: 2 * 1024 * 1024 * 1024,
        queue_items: 1_048_576,
        buffered_bytes: 2 * 1024 * 1024 * 1024,
        active_instances: 1_048_576,
        operation_slots: 1_048_576,
        timer_slots: 1_048_576,
        line_sessions: 1_048_576,
        evidence_items: 1_048_576,
    }
}

fn target(label: &str, architecture: &str, machine: &str, os: &str) -> TargetDescriptor {
    TargetDescriptor {
        label: label.into(),
        family: "std".into(),
        architecture: architecture.into(),
        machine: machine.into(),
        board: None,
        os: Some(os.into()),
        host_core: "host-core/std@1".into(),
        presenter: None,
        host_calls: Vec::new(),
        toolchain_identity: "rustc:1.98.1".into(),
        builder_adapter: "conduit-host-hosted/build-native@1".into(),
        strategy: conduit_host_make::MakeStrategy::DeterministicSpecializedBuild,
        deployment_adapter: Some("conduit-host-hosted/launch@1".into()),
        outputs: vec![SporeOutputKind::NativeBundle],
        default_output: SporeOutputKind::NativeBundle,
        post_build_actions: vec![PostBuildAction::Launch],
        make_descriptors: Vec::new(),
        maxima: maxima(),
    }
}

fn offer(kind: &str, implementation: &str, feature: &str) -> ImplementationOffer {
    ImplementationOffer {
        base_kind: kind.into(),
        implementation_id: implementation.into(),
        implementation_revision: 1,
        target_patterns: vec!["std/*/*".into()],
        prerequisites: Vec::new(),
        build_feature: Some(feature.into()),
    }
}

impl HostMakePackage for HostedMakePackage {
    fn contribution(&self) -> MakeContribution {
        MakeContribution::Anchor(MakeAnchor {
            package_id: "hosted-native@1".into(),
            package_revision: 3,
            catalog: package_catalog(),
            targets: vec![
                target(
                    "Hosted computer · Linux · x86_64",
                    "x86_64",
                    "computer",
                    "linux",
                ),
                target(
                    "Hosted computer · Windows · x86_64",
                    "x86_64",
                    "windows-computer",
                    "windows",
                ),
                target(
                    "Hosted computer · macOS · arm64",
                    "aarch64",
                    "macos-computer",
                    "macos",
                ),
            ],
            offers: vec![
                cpu_initialization::offer(),
                creche_initialization::offer(),
                source_check_initialization::offer(),
                directory_initialization::state_offer(),
                directory_initialization::json_offer(),
                environment_recording_history_initialization::offer(),
                environment_recording_history_initialization::pair_offer(),
                quantity_initialization::offer(),
                reported_generation_initialization::offer(),
                reported_generation_initialization::pair_offer(),
                regional_initialization::offer(),
                playback_initialization::offer(),
                recognition_initialization::offer(),
                ryan_initialization::offer(),
                ryan_initialization::funded_offer(),
                microphone_initialization::offer(),
                ollama_initialization::offer(),
                microphone_initialization::converted_offer(),
                offer("clock/monotonic", "hosted/monotonic-clock@1", "base-clock"),
                offer("serial/text", "hosted/serial@1", "base-serial"),
                offer(
                    "storage/protected-file",
                    "hosted/protected-file@1",
                    "base-protected-file",
                ),
                offer("timer/monotonic", "hosted/monotonic-clock@1", "base-timer"),
                offer(
                    conduit_std_offers::AMBIENT_HOME_FACE_BASE,
                    conduit_std_offers::AMBIENT_HOME_FACE_DRIVER,
                    "base-ambient-home-face",
                ),
                offer(
                    conduit_std_offers::AMBIENT_HOME_SOURCE_BASE,
                    conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION,
                    "base-ambient-home-source",
                ),
                offer(
                    conduit_std_offers::AMBIENT_HOME_SOURCE_BASE,
                    conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION,
                    "base-ambient-clock-source",
                ),
                offer(
                    conduit_std_offers::AMBIENT_HOME_SOURCE_BASE,
                    conduit_std_offers::AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION,
                    "base-ambient-wallpaper-source",
                ),
            ],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_canonical_target_separates_platform_from_role() {
        let MakeContribution::Anchor(anchor) = HostedMakePackage.contribution() else {
            panic!("hosted package must remain an anchor");
        };
        assert_eq!(anchor.targets.len(), 3);
        let expected = [
            (HOSTED_TARGET_ID, "linux", "x86_64"),
            (HOSTED_WINDOWS_X86_64_TARGET_ID, "windows", "x86_64"),
            (HOSTED_MACOS_AARCH64_TARGET_ID, "macos", "aarch64"),
        ];
        for (target_id, os, architecture) in expected {
            let target = anchor
                .targets
                .iter()
                .find(|target| target.key() == target_id)
                .expect("each supported hosted platform must own one exact target");
            assert_eq!(target.os.as_deref(), Some(os));
            assert_eq!(target.architecture, architecture);
            assert!(!target.label.to_lowercase().contains("workstation"));
            assert!(!target.label.to_lowercase().contains("server"));
        }
    }

    #[test]
    fn checked_desktop_profiles_select_bounded_ambient_home() {
        use conduit_host_make::{
            check_host_configuration, parse_host_configuration_conduit, MakeCatalog, MakePackageSet,
        };

        let packages = MakePackageSet::compose(&[&HostedMakePackage]).unwrap();
        let catalog = MakeCatalog::canonical().with_packages(&packages);
        for (source, target) in [
            (
                include_str!("../../profiles/macos-ambient.host.conduit"),
                HOSTED_MACOS_AARCH64_TARGET_ID,
            ),
            (
                include_str!("../../profiles/windows-ambient.host.conduit"),
                HOSTED_WINDOWS_X86_64_TARGET_ID,
            ),
        ] {
            let checked = check_host_configuration(
                parse_host_configuration_conduit(source).unwrap(),
                &catalog,
                &packages,
            )
            .unwrap();
            assert_eq!(checked.profile().target.key(), target);
            assert!(checked.resolved_bases().iter().any(|(_, implementation)| {
                implementation == conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
            }));
        }
    }

    #[test]
    fn package_owns_explicit_platform_support_truth() {
        assert_eq!(HOSTED_PLATFORM_VARIANTS.len(), 4);
        assert!(HOSTED_PLATFORM_VARIANTS.iter().any(|variant| {
            variant.os == "linux"
                && variant.architecture == "x86_64"
                && variant.support == HostedPlatformSupport::Supported
        }));
        for os in ["windows", "macos"] {
            let variant = HOSTED_PLATFORM_VARIANTS
                .iter()
                .find(|variant| variant.os == os)
                .expect("each conceptual desktop platform must be explicit");
            assert_eq!(variant.support, HostedPlatformSupport::Supported);
            assert!(!variant.reason.is_empty());
        }
    }
}
