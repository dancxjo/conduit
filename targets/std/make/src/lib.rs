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
mod local_model_initialization;
mod microphone_initialization;
mod package_catalog;
mod playback_initialization;
mod quantity_initialization;
mod recognition_initialization;
mod ryan_initialization;
use package_catalog::package_catalog;
mod regional_initialization;
mod reported_generation_initialization;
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
                local_model_initialization::offer(),
                microphone_initialization::offer(),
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
