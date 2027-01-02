use crate::process::Step;

#[cfg(test)]
#[path = "workspace_shard_features_tests.rs"]
mod feature_coverage;

macro_rules! package_test_shard {
    ($packages:ident, $step:ident, $id:literal, $description:literal, [$($package:literal),+ $(,)?], [$($trailing:literal),* $(,)?]) => {
        #[cfg(test)]
        const $packages: &[&str] = &[$($package),+];
        const $step: Step = Step::new(
            $id,
            $description,
            "cargo",
            &["test", "--no-fail-fast", $("-p", $package,)+ $($trailing,)*],
        );
    };
}

package_test_shard!(
    FOUNDATION_TEST_PACKAGES,
    FOUNDATION_TEST_STEP,
    "check.test.foundation",
    "Foundation crate unit and integration tests",
    [
        "conduit-host-avr-make",
        "conduit-host-browser-make",
        "conduit-host-conduitos-make",
        "conduit-host-esp32-make",
        "conduit-host-hosted",
        "conduit-host-orange-pi",
        "conduit-host-raspberry-pi",
        "conduit-host-rp2040",
        "conduit-mcu-host-runtime",
        "conduit-rp2040-flash-layout",
        "conduit-emergency-keyword-spotter",
        "conduit-linear-framebuffer-make",
        "conduit-tm1637-output-make",
        "conduit-typed-retention",
        "conduit-linux-display",
        "conduit-rp2040-pio-audio-extension",
        "conduit-workspace-make",
        "conduit-bluetooth",
        "conduit-assigned-plan",
        "conduit-alife",
        "conduit-audio",
        "conduit-data",
        "conduit-education",
        "conduit-finance",
        "conduit-human",
        "conduit-core",
        "conduit-create-oi",
        "conduit-dht11-observation",
        "conduit-tm1637-protocol",
        "conduit-i2c-transaction",
        "conduit-mpu6050",
        "conduit-ssd1306",
        "conduit-embedded-build",
        "conduit-kernel",
        "conduit-runtime-performance",
        "conduit-language",
        "conduit-plan-lowering",
        "conduit-plot",
        "conduit-host-make",
        "conduit-planner",
        "conduit-signal",
        "conduit-speech",
        "conduit-signal-conformance",
        "conduit-alife-distributed-conformance",
        "conduit-r1-network-conformance",
        "conduit-patchbay-workbench-conformance",
        "conduit-semantic-catalog",
        "conduit-midi",
        "conduit-face",
        "conduit-environment-face",
        "conduit-protected-line",
        "conduit-resource-snapshot",
        "conduit-process",
        "conduit-purpose",
        "conduit-robotics",
        "conduit-body",
        "conduit-birth-plot",
        "conduit-body-make",
        "conduit-net",
        "conduit-rp2040-network-realization",
        "conduit-wire",
        "conduit-web",
        "conduit-text",
        "conduit-time",
        "conduit-system-continuity",
        "conduit-observatory",
        "patchbay-control",
        "patchbay-graph",
        "patchbay-application",
        "patchbay-svg-mask",
    ],
    [
        "--features",
        "conduit-speech/semantic-bindings,conduit-speech/hosted-catalog-cache,conduit-runtime-performance/hosted-pipeline,conduit-language/parser-model,conduit-semantic-catalog/prepared-expression-session,conduit-dht11-observation/kernel-step,conduit-dht11-observation/quantity-history,conduit-dht11-observation/recording,conduit-dht11-observation/recording-publication,conduit-dht11-observation/source-capture,conduit-resource-snapshot/kernel-step,conduit-tm1637-protocol/packets"
    ]
);

// Host tests launch real local providers and device-discovery subprocesses.
// Keep cases within each test binary isolated; Cargo compilation and target
// jobs remain parallel.
package_test_shard!(
    HOST_TEST_PACKAGES,
    HOST_TEST_STEP,
    "check.test.hosts",
    "Host and fixture unit and integration tests",
    [
        "conduit-browser-host",
        "conduit-std-host",
        "conduit-std-offers",
        "conduit-linux-snapshot-store",
        "conduit-browser-runtime",
        "conduit-browser-mask-offer",
        "conduit-conduitos-mask-offer",
        "conduit-little-seismograph-fixture",
        "conduitos",
        "conduitos-application-core",
        "conduitos-compositor-core",
        "conduitos-creche-core",
        "conduitos-mask-core",
        "conduitos-network-core",
        "conduitos-runtime-core",
        "conduitos-tls-core",
        "patchbay-hosted",
        "conduit-patchbay-workbench",
        "patchbay-workbench-host-contract",
        "conduit-browser-patchbay-workbench",
    ],
    ["--", "--test-threads=1"]
);

// Separate runners isolate these host proof surfaces while each binary remains serial.
package_test_shard!(
    HOST_STD_TEST_PACKAGES,
    HOST_STD_TEST_STEP,
    "check.test.hosts-std",
    "Std host unit and integration tests",
    ["conduit-std-host", "conduit-std-offers", "conduit-linux-snapshot-store",],
    [
        "--features",
        "conduit-std-host/burn-model,conduit-std-host/local-model-proof,conduit-std-host/pete-create,conduit-std-host/native-model-backing",
        "--",
        "--test-threads=1"
    ]
);

package_test_shard!(
    HOST_BROWSER_TEST_PACKAGES,
    HOST_BROWSER_TEST_STEP,
    "check.test.hosts-browser",
    "Browser host unit and integration tests",
    [
        "conduit-browser-host",
        "conduit-browser-runtime",
        "conduit-browser-mask-offer",
    ],
    ["--", "--test-threads=1"]
);

package_test_shard!(
    HOST_CONDUITOS_TEST_PACKAGES,
    HOST_CONDUITOS_TEST_STEP,
    "check.test.hosts-conduitos",
    "Conduitos host unit and integration tests",
    [
        "conduit-conduitos-mask-offer",
        "conduitos-application-core",
        "conduitos-compositor-core",
        "conduitos-creche-core",
        "conduitos-mask-core",
        "conduitos-network-core",
        "conduitos-runtime-core",
        "conduitos-tls-core",
    ],
    ["--", "--test-threads=1"]
);

package_test_shard!(
    HOST_WORKBENCH_TEST_PACKAGES,
    HOST_WORKBENCH_TEST_STEP,
    "check.test.hosts-workbench",
    "Workbench host unit and integration tests",
    [
        "conduit-little-seismograph-fixture",
        "patchbay-hosted",
        "conduit-patchbay-workbench",
        "patchbay-workbench-host-contract",
        "conduit-browser-patchbay-workbench",
    ],
    ["--", "--test-threads=1"]
);

package_test_shard!(
    PRODUCT_TEST_PACKAGES,
    PRODUCT_TEST_STEP,
    "check.test.products",
    "Product and integration unit and integration tests",
    [
        "conduit-ai",
        "conduit-burn-model",
        "conduit-chat",
        "conduit-synth",
        "conduit-composite",
        "conduit-pete",
        "conduit-pete-workload-conformance",
        "conduit-tongues",
        "conduit-ambient-display",
        "conduit-home-model",
        "conduit-commons-plot",
        "conduit-body-invitation-plot",
        "conduit-body-lifecycle-conformance",
        "conduit-notebook-conformance",
        "conduit-tour-model",
        "conduit-tutorial-plot",
        "conduit-todo-plot",
        "conduit-todo-face",
        "conduit-thermostat-plot",
        "conduit-thermostat-face",
        "conduit-thermostat-runtime",
        "conduit-plot-library",
        "conduit",
        "conduit-xtask-dispatch",
        "xtask",
    ],
    [
        "--features",
        "conduit-tongues/speech,conduit-todo-plot/kernel-step,conduit-ai/kernel-operation-owners"
    ]
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkspaceShard {
    Lint,
    TestFoundation,
    TestHosts,
    TestHostsStd,
    TestHostsBrowser,
    TestHostsConduitos,
    TestHostsWorkbench,
    TestProducts,
    Portable,
    Pico,
}

impl WorkspaceShard {
    #[cfg(test)]
    pub const ALL: [Self; 9] = [
        Self::Lint,
        Self::TestFoundation,
        Self::TestHostsStd,
        Self::TestHostsBrowser,
        Self::TestHostsConduitos,
        Self::TestHostsWorkbench,
        Self::TestProducts,
        Self::Portable,
        Self::Pico,
    ];

    pub fn package_test_step(self) -> Option<&'static Step> {
        match self {
            Self::TestFoundation => Some(&FOUNDATION_TEST_STEP),
            Self::TestHosts => Some(&HOST_TEST_STEP),
            Self::TestHostsStd => Some(&HOST_STD_TEST_STEP),
            Self::TestHostsBrowser => Some(&HOST_BROWSER_TEST_STEP),
            Self::TestHostsConduitos => Some(&HOST_CONDUITOS_TEST_STEP),
            Self::TestHostsWorkbench => Some(&HOST_WORKBENCH_TEST_STEP),
            Self::TestProducts => Some(&PRODUCT_TEST_STEP),
            _ => None,
        }
    }

    /// Keep the cross-Mask proof in the canonical product feature context.
    pub fn product_mask_arguments(self, step: &Step) -> Option<Vec<String>> {
        if self != Self::TestProducts || step.id != "check.committed-todo-mask-exchange" {
            return None;
        }
        let context = serde_json::json!({
            "schema": "conduit.ci/product-cargo-context@1",
            "args": PRODUCT_TEST_STEP.args,
        });
        Some(
            step.args
                .iter()
                .map(|arg| (*arg).to_owned())
                .chain(["--products-context-json".to_owned(), context.to_string()])
                .collect(),
        )
    }

    pub fn owns(self, step: &Step) -> bool {
        match self {
            Self::Lint => matches!(step.id, "check.fmt" | "check.clippy"),
            Self::TestFoundation => {
                matches!(step.id, "check.kernel-alloc" | "check.system-continuity")
            }
            Self::TestHosts
            | Self::TestHostsStd
            | Self::TestHostsBrowser
            | Self::TestHostsConduitos
            | Self::TestHostsWorkbench => false,
            Self::TestProducts => step.id == "check.committed-todo-mask-exchange",
            Self::Portable => {
                step.id.starts_with("check.no-std.")
                    || (step.id.starts_with("check.thumb.")
                        && !step.id.starts_with("check.thumb.firmware"))
                    || step.id.starts_with("check.wasm.")
            }
            Self::Pico => {
                step.id.starts_with("check.thumb.firmware") || step.id.ends_with(".dry-run")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::BTreeSet, process::Command};

    use super::*;
    use crate::suites::{
        check::WORKSPACE_STEPS, network_capability::NETWORK_CAPABILITY_STEPS,
        pico_compositions::PICO_COMPOSITION_STEPS,
    };

    #[test]
    fn product_mask_context_retains_the_complete_canonical_cargo_arguments() {
        let step = WORKSPACE_STEPS
            .iter()
            .find(|s| s.id == "check.committed-todo-mask-exchange")
            .unwrap();
        let args = WorkspaceShard::TestProducts
            .product_mask_arguments(step)
            .unwrap();
        assert_eq!(&args[..step.args.len()], step.args);
        assert_eq!(args[step.args.len()], "--products-context-json");
        let payload: serde_json::Value = serde_json::from_str(args.last().unwrap()).unwrap();
        assert_eq!(payload["args"], serde_json::json!(PRODUCT_TEST_STEP.args));
        assert_eq!(payload["schema"], "conduit.ci/product-cargo-context@1");
        for shard in WorkspaceShard::ALL {
            if shard != WorkspaceShard::TestProducts {
                assert!(shard.product_mask_arguments(step).is_none());
            }
        }
        assert!(WorkspaceShard::TestProducts
            .product_mask_arguments(&PRODUCT_TEST_STEP)
            .is_none());
    }

    #[test]
    fn every_workspace_gate_step_belongs_to_exactly_one_shard() {
        for step in WORKSPACE_STEPS
            .iter()
            .chain(NETWORK_CAPABILITY_STEPS)
            .chain(PICO_COMPOSITION_STEPS)
        {
            if step.id == "check.test" {
                continue;
            }
            let owners = WorkspaceShard::ALL
                .into_iter()
                .filter(|shard| shard.owns(step))
                .count();
            assert_eq!(owners, 1, "{} must have exactly one shard", step.id);
        }
    }

    #[test]
    fn package_test_shards_cover_the_exact_workspace_once() {
        let output = Command::new("cargo")
            .args(["metadata", "--no-deps", "--format-version", "1"])
            .output()
            .expect("cargo metadata must launch");
        assert!(output.status.success(), "cargo metadata must succeed");
        let metadata: serde_json::Value =
            serde_json::from_slice(&output.stdout).expect("cargo metadata must be JSON");
        let member_ids: BTreeSet<_> = metadata["workspace_members"]
            .as_array()
            .expect("workspace_members must be an array")
            .iter()
            .map(|member| member.as_str().expect("workspace member must be a string"))
            .collect();
        let members: BTreeSet<_> = metadata["packages"]
            .as_array()
            .expect("packages must be an array")
            .iter()
            .filter(|package| {
                member_ids.contains(package["id"].as_str().expect("package id must be a string"))
            })
            .map(|package| {
                package["name"]
                    .as_str()
                    .expect("package name must be a string")
            })
            .collect();
        let assigned: Vec<_> = FOUNDATION_TEST_PACKAGES
            .iter()
            .chain(HOST_STD_TEST_PACKAGES)
            .chain(HOST_BROWSER_TEST_PACKAGES)
            .chain(HOST_CONDUITOS_TEST_PACKAGES)
            .chain(HOST_WORKBENCH_TEST_PACKAGES)
            .chain([&crate::suites::host_protocol_shards::PACKAGE])
            .chain(PRODUCT_TEST_PACKAGES)
            .copied()
            .collect();
        let unique: BTreeSet<_> = assigned.iter().copied().collect();

        assert_eq!(assigned.len(), unique.len(), "test package assigned twice");
        assert_eq!(
            unique, members,
            "test shards must cover the exact workspace"
        );
    }

    #[test]
    fn foundation_exercises_the_optional_admitted_language_scorer() {
        let features = FOUNDATION_TEST_STEP
            .args
            .windows(2)
            .find_map(|pair| (pair[0] == "--features").then_some(pair[1]))
            .expect("foundation feature context");
        assert!(features
            .split(',')
            .any(|feature| feature == "conduit-language/parser-model"));
    }

    #[test]
    fn host_groups_preserve_the_legacy_host_suite() {
        let grouped: BTreeSet<_> = HOST_STD_TEST_PACKAGES
            .iter()
            .chain(HOST_BROWSER_TEST_PACKAGES)
            .chain(HOST_CONDUITOS_TEST_PACKAGES)
            .chain(HOST_WORKBENCH_TEST_PACKAGES)
            .chain([&crate::suites::host_protocol_shards::PACKAGE])
            .copied()
            .collect();
        assert_eq!(grouped, HOST_TEST_PACKAGES.iter().copied().collect());
    }

    #[test]
    fn every_test_shard_names_packages_with_an_explicit_package_flag() {
        for step in WorkspaceShard::ALL
            .into_iter()
            .filter_map(WorkspaceShard::package_test_step)
        {
            assert_eq!(step.args.first(), Some(&"test"), "{} command", step.id);
            assert_eq!(
                step.args[1], "--no-fail-fast",
                "{} failure coverage",
                step.id
            );
            let options = &step.args[2..];
            let package_end = options
                .iter()
                .position(|argument| matches!(*argument, "--features" | "--"))
                .unwrap_or(options.len());
            let packages = &options[..package_end];
            assert_eq!(packages.len() % 2, 0, "{} package pairs", step.id);
            for pair in packages.as_chunks::<2>().0 {
                assert_eq!(pair[0], "-p", "{} package flag for {}", step.id, pair[1]);
            }
            let mut trailing = &options[package_end..];
            if let ["--features", features, rest @ ..] = trailing {
                for feature in features.split(',') {
                    let (package, feature) = feature
                        .split_once('/')
                        .expect("feature names its owning package");
                    assert!(!feature.is_empty());
                    assert!(
                        packages
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .any(|pair| pair[1] == package),
                        "{} enables a feature outside its package shard",
                        step.id
                    );
                }
                trailing = rest;
            }
            if step.id.starts_with("check.test.hosts") {
                assert_eq!(
                    trailing,
                    ["--", "--test-threads=1"],
                    "{} serial process fixtures",
                    step.id
                );
            } else {
                assert!(
                    trailing.is_empty(),
                    "{} unsupported trailing options",
                    step.id
                );
            }
        }
    }
}
