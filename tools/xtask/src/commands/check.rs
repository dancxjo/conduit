#[path = "../suites/acoustic_control.rs"]
mod acoustic_control;
#[path = "../suites/acoustic_flow.rs"]
mod acoustic_flow;
#[path = "../suites/ambient_observations.rs"]
mod ambient_observations;
#[path = "../suites/angle_reference.rs"]
mod angle_reference;
#[path = "../suites/asr_common_language.rs"]
mod asr_common_language;
#[path = "../suites/canonical_export.rs"]
mod canonical_export;
#[path = "../suites/categorical_runtime.rs"]
mod categorical_runtime;
#[path = "../suites/committed_vocative.rs"]
mod committed_vocative;
#[path = "../suites/creche_preparation.rs"]
mod creche_preparation;
#[path = "../suites/dsp_shared_compositions.rs"]
mod dsp_shared_compositions;
#[path = "../suites/expression_baseline.rs"]
mod expression_baseline;
#[path = "../suites/fixed_numeric_dsp.rs"]
mod fixed_numeric_dsp;
#[path = "../suites/inverse_angle.rs"]
mod inverse_angle;
#[path = "../suites/model_inference.rs"]
mod model_inference;
#[path = "../suites/model_native_backing.rs"]
mod model_native_backing;
#[path = "../suites/model_native_inference.rs"]
mod model_native_inference;
#[path = "../suites/native_law_custody.rs"]
mod native_law_custody;
#[path = "../suites/native_source_laws.rs"]
mod native_source_laws;
#[path = "../suites/parser_scorer.rs"]
mod parser_scorer;
#[path = "../suites/pete_cognition.rs"]
mod pete_cognition;
#[path = "../suites/phone_gestures.rs"]
mod phone_gestures;
#[path = "../suites/physical_values.rs"]
mod physical_values;
#[path = "../suites/print_pool.rs"]
mod print_pool;
#[path = "../suites/privilege_inventory.rs"]
mod privilege_inventory;
#[path = "../suites/prosody_commitment.rs"]
mod prosody_commitment;
#[path = "../suites/record_pronunciation.rs"]
mod record_pronunciation;
#[path = "../suites/resource_reference_equality.rs"]
mod resource_reference_equality;
#[path = "../suites/semantic_effects.rs"]
mod semantic_effects;
#[path = "../suites/speech_ipa.rs"]
mod speech_ipa;
#[path = "../suites/todo.rs"]
mod todo;
#[path = "../suites/todo_speech.rs"]
mod todo_speech;

use crate::{
    cli::GlobalOpts,
    process::{run_suite, Step, StepError},
    suites::check::{
        BROWSER_CHECK_STEPS, INPUT_SEMANTICS_STEPS, KERNEL_TAKEOVER_STEPS,
        OBSERVATORY_READINESS_STEPS, PLANNING_S2_STEPS, PLOT_S3_STEPS,
        SEMANTIC_CATALOG_READINESS_STEPS, SIM_READINESS_STEPS, WORKSPACE_STEPS,
    },
    suites::network_capability::NETWORK_CAPABILITY_STEPS,
    suites::pico_compositions::PICO_COMPOSITION_STEPS,
    suites::workspace_shards::WorkspaceShard,
    workspace::workspace_root,
};

#[path = "check/resource_epochs.rs"]
mod resource_epochs;
pub use resource_epochs::{run as run_resource_epochs, ResourceEpochArgs};

mod cli;
mod workspace;
use workspace::run_workspace_shard;
#[path = "check/owner_face.rs"]
mod owner_face;
pub use cli::{CheckArgs, CheckScope, CheckSuite};

pub fn run(args: CheckArgs, opts: &GlobalOpts) -> Result<(), StepError> {
    let root = workspace_root().map_err(|error| StepError::prereq("workspace-root", error))?;

    match args.suite.unwrap_or(CheckSuite::Workspace) {
        CheckSuite::Workspace => {
            run_suite(WORKSPACE_STEPS, &root, opts)?;
            run_suite(NETWORK_CAPABILITY_STEPS, &root, opts)?;
            run_suite(PICO_COMPOSITION_STEPS, &root, opts)
        }
        CheckSuite::WorkspaceLint => run_workspace_shard(WorkspaceShard::Lint, &root, opts),
        CheckSuite::WorkspaceTestFoundation => {
            run_workspace_shard(WorkspaceShard::TestFoundation, &root, opts)
        }
        CheckSuite::WorkspaceTestHosts => {
            run_workspace_shard(WorkspaceShard::TestHosts, &root, opts)
        }
        CheckSuite::WorkspaceTestHostsStd => {
            run_workspace_shard(WorkspaceShard::TestHostsStd, &root, opts)
        }
        CheckSuite::WorkspaceTestHostsBrowser => {
            run_workspace_shard(WorkspaceShard::TestHostsBrowser, &root, opts)
        }
        CheckSuite::WorkspaceTestHostsConduitos => {
            run_workspace_shard(WorkspaceShard::TestHostsConduitos, &root, opts)
        }
        CheckSuite::WorkspaceTestHostsWorkbench => {
            run_workspace_shard(WorkspaceShard::TestHostsWorkbench, &root, opts)
        }
        CheckSuite::WorkspaceTestProducts => {
            run_workspace_shard(WorkspaceShard::TestProducts, &root, opts)
        }
        CheckSuite::WorkspacePortable => run_workspace_shard(WorkspaceShard::Portable, &root, opts),
        CheckSuite::WorkspacePico => run_workspace_shard(WorkspaceShard::Pico, &root, opts),
        CheckSuite::Browser => run_suite(BROWSER_CHECK_STEPS, &root, opts),
        CheckSuite::Sim => run_suite(SIM_READINESS_STEPS, &root, opts),
        CheckSuite::KernelTakeover => run_suite(KERNEL_TAKEOVER_STEPS, &root, opts),
        CheckSuite::PlanningS2 => run_suite(PLANNING_S2_STEPS, &root, opts),
        CheckSuite::FixedNumericDsp => run_suite(fixed_numeric_dsp::STEPS, &root, opts),
        CheckSuite::CrechePreparation => run_suite(creche_preparation::STEPS, &root, opts),
        CheckSuite::NativeSourceLaws => run_suite(native_source_laws::STEPS, &root, opts),
        CheckSuite::SemanticEffects => run_suite(semantic_effects::STEPS, &root, opts),
        CheckSuite::NativeLawCustody => run_suite(native_law_custody::STEPS, &root, opts),
        CheckSuite::ResourceReferenceEquality => {
            run_suite(resource_reference_equality::STEPS, &root, opts)
        }
        CheckSuite::PlotS3 => run_suite(PLOT_S3_STEPS, &root, opts),
        CheckSuite::ExpressionBaseline => run_suite(expression_baseline::STEPS, &root, opts),
        CheckSuite::Observatory => run_suite(OBSERVATORY_READINESS_STEPS, &root, opts),
        CheckSuite::SemanticCatalog => run_suite(SEMANTIC_CATALOG_READINESS_STEPS, &root, opts),
        CheckSuite::QuantityMapping => run_suite(QUANTITY_MAPPING_STEPS, &root, opts),
        CheckSuite::AmbientObservations => run_suite(ambient_observations::STEPS, &root, opts),
        CheckSuite::AcousticControl => run_suite(acoustic_control::STEPS, &root, opts),
        CheckSuite::TodoDurability => run_suite(todo::TODO_DURABILITY_STEPS, &root, opts),
        CheckSuite::CanonicalExport => run_suite(canonical_export::STEPS, &root, opts),
        CheckSuite::PrivilegeInventory => run_suite(privilege_inventory::STEPS, &root, opts),
        CheckSuite::CategoricalRuntime => run_suite(categorical_runtime::STEPS, &root, opts),
        CheckSuite::ModelInference => run_suite(model_inference::STEPS, &root, opts),
        CheckSuite::ModelNativeBacking => run_suite(model_native_backing::STEPS, &root, opts),
        CheckSuite::ModelNativeInference => run_suite(model_native_inference::STEPS, &root, opts),
        CheckSuite::AcousticFlow => run_suite(acoustic_flow::STEPS, &root, opts),
        CheckSuite::AsrCommonLanguage => run_suite(asr_common_language::STEPS, &root, opts),
        CheckSuite::ParserSelection => run_suite(parser_scorer::SELECTION, &root, opts),
        CheckSuite::CommittedVocative => run_suite(committed_vocative::STEPS, &root, opts),
        CheckSuite::RecordPronunciation => run_suite(record_pronunciation::STEPS, &root, opts),
        CheckSuite::ProsodyCommitment => run_suite(prosody_commitment::STEPS, &root, opts),
        CheckSuite::PhoneGestures => run_suite(phone_gestures::STEPS, &root, opts),
        CheckSuite::ParserScorer => run_suite(parser_scorer::STEPS, &root, opts),
        CheckSuite::ParserScorerReproduce => run_suite(parser_scorer::REPRODUCE, &root, opts),
        CheckSuite::PeteCognition => run_suite(pete_cognition::STEPS, &root, opts),
        CheckSuite::PeteCognitionLive => run_suite(pete_cognition::LIVE, &root, opts),
        CheckSuite::PeteCadenceSoak => run_suite(pete_cognition::CADENCE_SOAK, &root, opts),
        CheckSuite::PrintPool => run_suite(print_pool::STEPS, &root, opts),
        CheckSuite::DspSharedCompositions => run_suite(dsp_shared_compositions::STEPS, &root, opts),
        CheckSuite::SpeechIpa => run_suite(speech_ipa::STEPS, &root, opts),
        CheckSuite::PhysicalValues => run_suite(physical_values::STEPS, &root, opts),
        CheckSuite::AngleReference => run_suite(angle_reference::STEPS, &root, opts),
        CheckSuite::InverseAngle => run_suite(inverse_angle::STEPS, &root, opts),
        CheckSuite::TodoSpeech => run_suite(todo_speech::STEPS, &root, opts),
        CheckSuite::TodoState => run_suite(todo::TODO_STATE_STEPS, &root, opts),
        CheckSuite::OwnerFace => run_suite(owner_face::STEPS, &root, opts),
        CheckSuite::InputSemantics => run_suite(INPUT_SEMANTICS_STEPS, &root, opts),
        CheckSuite::HostedBaseIsolation => run_suite(HOSTED_BASE_ISOLATION_STEPS, &root, opts),
        CheckSuite::IsolatedHttpBase => run_suite(ISOLATED_HTTP_BASE_STEPS, &root, opts),
        CheckSuite::InteropMembrane => run_suite(INTEROP_MEMBRANE_STEPS, &root, opts),
        CheckSuite::FederationSecurity => run_suite(FEDERATION_SECURITY_STEPS, &root, opts),
        CheckSuite::ConfinedGear => run_suite(CONFINED_GEAR_STEPS, &root, opts),
        CheckSuite::ConsequentialEffect => run_suite(CONSEQUENTIAL_EFFECT_STEPS, &root, opts),
        CheckSuite::Ros2Base => run_suite(ROS2_BASE_STEPS, &root, opts),
        CheckSuite::SecurityAcceptance => run_suite(SECURITY_ACCEPTANCE_STEPS, &root, opts),
        CheckSuite::PhysicalEffectHil => run_suite(PHYSICAL_EFFECT_HIL_STEPS, &root, opts),
        CheckSuite::Max1704xHil => {
            if !opts.dry_run {
                if !cfg!(target_os = "linux") {
                    return Err(StepError::prereq("max1704x-hil", "requires a Linux Host"));
                }
                if std::env::var_os("CONDUIT_PROOF_I2C_DEVICE").is_none_or(|path| path.is_empty()) {
                    return Err(StepError::prereq(
                        "max1704x-hil",
                        "set CONDUIT_PROOF_I2C_DEVICE to the assigned controller device path",
                    ));
                }
            }
            run_suite(MAX1704X_HIL_STEPS, &root, opts)
        }
        CheckSuite::All => {
            run_suite(WORKSPACE_STEPS, &root, opts)?;
            run_suite(NETWORK_CAPABILITY_STEPS, &root, opts)?;
            run_suite(PICO_COMPOSITION_STEPS, &root, opts)?;
            run_suite(BROWSER_CHECK_STEPS, &root, opts)
        }
    }
}

const HOSTED_BASE_ISOLATION_STEPS: &[Step] = &[
    Step::new(
        "hosted-base-isolation.linux",
        "Prove capability-scoped file access and mechanical sibling/process/network denial",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-std-host",
            "--features",
            "isolated-base-proof",
            "--test",
            "isolated_base_security",
            "--locked",
        ],
    ),
    Step::new(
        "hosted-base-isolation.file-copy",
        "Prove production file/copy semantics and hostile provider confinement",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-std-host",
            "--features",
            "isolated-base-proof",
            "--test",
            "isolated_file_copy",
            "--locked",
        ],
    ),
    Step::new(
        "hosted-base-isolation.http",
        "Prove exact-endpoint HTTP descriptor authority and mechanical socket denial",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-std-host",
            "--features",
            "isolated-http-base",
            "--test",
            "isolated_http_base",
            "--locked",
        ],
    ),
];

const ISOLATED_HTTP_BASE_STEPS: &[Step] = &[Step::new(
    "isolated-http-base.exact-endpoint",
    "Prove checked HTTP meaning, exact endpoint authority, and OS-confined provider denial",
    "cargo",
    &[
        "test",
        "-p",
        "conduit-std-host",
        "--features",
        "isolated-http-base",
        "--test",
        "isolated_http_base",
        "--locked",
    ],
)];

const INTEROP_MEMBRANE_STEPS: &[Step] = &[Step::new(
    "interop-membrane.core",
    "Prove directional mapping, sibling exclusion, and origin reflection fencing",
    "cargo",
    &["test", "-p", "conduit-core", "interop::tests", "--locked"],
)];

const FEDERATION_SECURITY_STEPS: &[Step] = &[Step::new(
    "federation-security.loopback",
    "Prove mutual peer attribution, receiver authority, replay fencing, and A-B-C containment",
    "cargo",
    &[
        "test",
        "-p",
        "conduit-body",
        "federation::tests",
        "--locked",
    ],
)];

const CONFINED_GEAR_STEPS: &[Step] = &[Step::new(
    "confined-gear.wasmi",
    "Prove no-WASI imports, finite execution, and exact Base capability mediation",
    "cargo",
    &[
        "test",
        "-p",
        "conduit-std-host",
        "--features",
        "confined-gear",
        "--test",
        "confined_gear_security",
        "--locked",
    ],
)];

const CONSEQUENTIAL_EFFECT_STEPS: &[Step] = &[Step::new(
    "consequential-effect.contract",
    "Prove attended possession, last-mile bounds, no retry, and safe loss disposition",
    "cargo",
    &[
        "test",
        "-p",
        "conduit-core",
        "--test",
        "consequential_effect",
        "--locked",
    ],
)];

const ROS2_BASE_STEPS: &[Step] = &[
    Step::new(
        "ros2-base.contract",
        "Prove exact direction, type, QoS, discovery, lifecycle, origin, and capability checks",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-std-host",
            "--test",
            "ros2_base_security",
            "--locked",
        ],
    ),
    Step::new(
        "ros2-base.native-jazzy",
        "Run selected ROS input/output topics and a sibling sentinel on native rclpy",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-std-host",
            "--test",
            "ros2_native_topic_proof",
            "--locked",
        ],
    ),
];

const SECURITY_ACCEPTANCE_STEPS: &[Step] = &[
    Step::new(
        "security-acceptance.matrix",
        "Validate finite complete secret-free blast-radius receipts",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-std-host",
            "--test",
            "security_acceptance_matrix",
            "--locked",
        ],
    ),
    Step::new(
        "security-acceptance.authority",
        "Attack forged, broadened, stale, exhausted, and revoked Base capabilities",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-core",
            "--test",
            "base_capability",
            "--locked",
        ],
    ),
    Step::new(
        "security-acceptance.gear",
        "Attack the confined Gear engine and its sole capability import",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-std-host",
            "--features",
            "confined-gear",
            "--test",
            "confined_gear_security",
            "--locked",
        ],
    ),
    Step::new(
        "security-acceptance.base",
        "Attack the Linux process-isolated file Base and independently observe its sibling",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-std-host",
            "--features",
            "isolated-base-proof",
            "--test",
            "isolated_base_security",
            "--locked",
        ],
    ),
    Step::new(
        "security-acceptance.http-base",
        "Attack exact endpoint, redirect, stale scope, raw socket, and listener boundaries",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-std-host",
            "--features",
            "isolated-http-base",
            "--test",
            "isolated_http_base",
            "--locked",
        ],
    ),
    Step::new(
        "security-acceptance.federation",
        "Attack authenticated A-B-C federation authority and replay fences",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-body",
            "federation::tests",
            "--locked",
        ],
    ),
    Step::new(
        "security-acceptance.ros2",
        "Attack the ROS topic Base and run its native sibling sentinel",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-std-host",
            "--test",
            "ros2_native_topic_proof",
            "--locked",
        ],
    ),
    Step::new(
        "security-acceptance.consequential",
        "Attack attended last-mile physical-effect authority and loss behavior",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-core",
            "--test",
            "consequential_effect",
            "--locked",
        ],
    ),
    Step::new(
        "security-acceptance.conduitos",
        "Attack x86_64 kernel memory, sibling domains, MMIO, I/O, and handles",
        "cargo",
        &["xtask", "make", "conduitos", "isolation-proof"],
    ),
];

const MAX1704X_HIL_STEPS: &[Step] = &[Step::new(
    "max1704x-hil.admitted-read",
    "Read the assigned physical fuel gauge through a sealed I²C Play",
    "cargo",
    &[
        "test",
        "--locked",
        "--release",
        "-p",
        "conduitos",
        "--features",
        "native-compositor-core,linux-i2c-proof",
        "--lib",
        "max1704x_physical_battery_completes_an_admitted_linux_host_call",
        "--",
        "--ignored",
        "--nocapture",
    ],
)];

const PHYSICAL_EFFECT_HIL_STEPS: &[Step] = &[Step::new(
    "physical-effect-hil.wifi",
    "Require fresh attendance and independently observe one bounded physical transmission",
    "cargo",
    &[
        "run",
        "-p",
        "conduit-std-host",
        "--features",
        "physical-effect-proof",
        "--bin",
        "conduit-physical-effect-proof",
        "--locked",
    ],
)];

const QUANTITY_MAPPING_STEPS: &[Step] = &[
    Step::new(
        "quantity-mapping.browser-build",
        "Build the actual browser quantity runtime",
        "cargo",
        &[
            "build",
            "-p",
            "conduit-browser-runtime",
            "--target",
            "wasm32-unknown-unknown",
            "--release",
            "--features",
            "tour-surface",
            "--locked",
        ],
    )
    .with_environment(&crate::process::BROWSER_RELEASE_ENVIRONMENT),
    Step::new(
        "quantity-mapping.contract",
        "Check exact mapping refusals and bounded structured Quantity encoding",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-semantic-catalog",
            "--all-features",
            "--locked",
            "quantity_",
        ],
    ),
    Step::new(
        "quantity-mapping.kernel",
        "Execute authored quantity Plots with output, correlated Signs and connected refusals",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-std-host",
            "--lib",
            "--locked",
            "quantity_",
        ],
    ),
    Step::new(
        "quantity-mapping.browser-runtime",
        "Execute authored quantity Plots through browser kernel and typed output effects",
        "cargo",
        &[
            "test",
            "-p",
            "conduit-browser-runtime",
            "--lib",
            "--locked",
            "quantity",
        ],
    ),
    Step::new(
        "quantity-mapping.chromium",
        "Prove real pointer causality and deterministic alternate input in pinned Chromium",
        "node",
        &[
            "proof/browser/node_modules/@playwright/test/cli.js",
            "test",
            "--config",
            "proof/browser/playwright.config.mjs",
            "--project=chromium",
            "quantity-controller.spec.mjs",
        ],
    ),
];
