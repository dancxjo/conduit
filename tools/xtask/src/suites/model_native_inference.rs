//! Explicit installed-runtime Source/Plan/Play proof; never fetches artifacts.
use crate::process::Step;
pub const STEPS: &[Step] = &[
    Step::new(
        "model.native-inference-unit",
        "Verify native model profile eligibility without a runtime download",
        "cargo",
        &[
            "test",
            "--locked",
            "-p",
            "conduit-std-host",
            "--features",
            "native-model-backing",
            "--lib",
            "hosted_native_model::",
            "--",
            "hosted_model_work::output::",
            "--nocapture",
            "--test-threads=1",
        ],
    ),
    Step::new(
        "model.native-transport",
        "Verify graph layouts, worker signatures, backing, bounded framing and preparation cleanup",
        "cargo",
        &[
            "test",
            "--locked",
            "-p",
            "conduit-std-host",
            "--features",
            "native-model-backing",
            "--lib",
            "native_model_backing::",
            "--",
            "--nocapture",
            "--test-threads=1",
        ],
    ),
    Step::new(
        "model.native-owner",
        "Verify exact pending Host Call cancellation custody",
        "cargo",
        &[
            "test",
            "--locked",
            "-p",
            "conduit-std-host",
            "--features",
            "native-model-backing",
            "--lib",
            "installed_std::model_work_pending::",
            "--",
            "remote_member_preparation::kernel_turn::model_inference_tests::",
            "--nocapture",
            "--test-threads=1",
        ],
    ),
    Step::new(
        "model.native-pending",
        "Verify retained input and terminal output custody",
        "cargo",
        &[
            "test",
            "--locked",
            "-p",
            "conduit-std-host",
            "--features",
            "native-model-backing",
            "--test",
            "model_infer_pending",
            "--",
            "--nocapture",
            "--test-threads=1",
        ],
    ),
    Step::new(
        "model.native-pending-play",
        "Verify ordinary Value Play cancellation and warm reuse",
        "cargo",
        &[
            "test",
            "--locked",
            "-p",
            "conduit-std-host",
            "--features",
            "native-model-backing",
            "--test",
            "model_infer_pending_play",
            "--",
            "--nocapture",
            "--test-threads=1",
        ],
    ),
    Step::new(
        "model.native-inference",
        "Run actual admitted native CPU inference through Source Plan Play with parent allocation controls",
        "cargo",
        &[
            "test",
            "--locked",
            "-p",
            "conduit-std-host",
            "--features",
            "native-model-backing",
            "--test",
            "model_infer_native",
            "--",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ],
    ),
    Step::new(
        "model.native-lifecycle",
        "Run actual native warm reuse pending cancellation and provider loss",
        "cargo",
        &[
            "test",
            "--locked",
            "-p",
            "conduit-std-host",
            "--features",
            "native-model-backing",
            "--test",
            "model_infer_native_lifecycle",
            "--",
            "--ignored",
            "--nocapture",
            "--test-threads=1",
        ],
    ),
];

// Keep external checkpoint custody separate from the bundled fixture suite.
pub const WINDOW: &[Step] = &[
    // The integration target makes Cargo build the matching package binary
    // before the private planned-capture check uses it in the same profile.
    Step::new(
        "model.native-window",
        "Run the selected CPU encoder through ordinary Play with synthetic windows",
        "cargo",
        &[
            "test",
            "--locked",
            "-p",
            "conduit-std-host",
            "--features",
            "native-model-backing",
            "--test",
            "model_infer_window",
            "--",
            "--show-output",
            "--include-ignored",
            "--test-threads=1",
        ],
    ),
    Step::new(
        "model.native-planned-capture",
        "Encode the selected synthetic microphone Cord in the sealed worker",
        "cargo",
        &[
            "test",
            "--locked",
            "-p",
            "conduit-std-host",
            "--features",
            "native-model-backing",
            "--lib",
            "--",
            "selected_window_runs_in_the_sealed_worker",
            "--ignored",
            "--test-threads=1",
        ],
    ),
];

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_builds_the_worker_before_the_private_capture_check() {
        let [play, capture] = WINDOW else {
            panic!("expected both window checks")
        };
        assert!(play
            .args
            .windows(2)
            .any(|v| v == ["--test", "model_infer_window"]));
        assert!(play.args.contains(&"--include-ignored"));
        assert!(play.args.contains(&"--show-output"));
        assert!(capture
            .args
            .contains(&"selected_window_runs_in_the_sealed_worker"));
        for step in WINDOW {
            assert!(step
                .args
                .windows(2)
                .any(|v| v == ["--features", "native-model-backing"]));
        }
    }

    #[test]
    fn native_suite_includes_worker_and_layout_checks_alongside_transport() {
        let args = STEPS
            .iter()
            .find(|step| step.id == "model.native-transport")
            .unwrap()
            .args;
        assert!(args
            .windows(3)
            .any(|v| v == ["--lib", "native_model_backing::", "--"]));
    }

    #[test]
    fn supported_native_proof_executes_platform_tests_instead_of_silently_ignoring_them() {
        let args = STEPS
            .iter()
            .find(|step| step.id == "model.native-inference")
            .unwrap()
            .args;
        assert!(
            args.contains(&"--ignored"),
            "actual-runtime tests require explicit selection"
        );
        assert!(
            args.contains(&"--test-threads=1"),
            "parent allocation proof has one owner"
        );
        assert!(args
            .windows(2)
            .any(|v| v == ["--test", "model_infer_native"]));
    }
}
