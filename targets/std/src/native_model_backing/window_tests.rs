//! Explicit synthetic test only. No microphone or enrollment data.
use super::*;
use conduit_ai::*;
#[path = "../../tests/common/window_resource.rs"]
mod window_resource;
use conduit_data::{TensorAxisRole as A, TensorElement};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use window_resource::{imported, synthetic_window};
#[test]
#[ignore = "requires the model-native-window suite, pinned graph and runtime"]
fn selected_window_runs_in_the_sealed_worker() -> Result<(), NativeBackingRefusal> {
    let port = |name: &str, axes: Vec<(u64, A)>, bytes| {
        ModelPortConstraint::from_parts(
            name.into(),
            "data/tensor@1".into(),
            ModelPortPresence::Required,
            ModelValueConstraint::tensor(
                ModelTensorConstraint::from_parts(
                    vec![TensorElement::F32],
                    axes.into_iter()
                        .map(|(n, a)| {
                            ModelAxisConstraint::new(ModelDimensionConstraint::fixed(n).unwrap(), a)
                                .unwrap()
                        })
                        .collect(),
                    bytes,
                    ModelTensorNumericPolicy::FiniteOnly,
                )
                .unwrap(),
            )
            .unwrap(),
        )
        .unwrap()
    };
    let signature = |role| {
        ModelSignature::from_parts(
            "test/audio-vector@1".into(),
            1,
            vec![ModelOperation::Infer],
            vec![port("window", vec![(16000, role), (1, A::Channel)], 64000)],
            vec![port(
                "features",
                vec![(1, A::Batch), (256, A::Feature)],
                1024,
            )],
        )
        .unwrap()
    };
    let library = std::env::var("CONDUIT_ORT_LIBRARY")
        .map_err(|_| NativeBackingRefusal::UnsupportedProfile)?;
    let profile = NativeCpuProfile {
        runtime_library: library,
        runtime_sha256: super::profile::RUNTIME_SHA256,
        maximum_calls: 1024,
    };
    let grant = NativeBackingGrant {
        maximum_private_bytes: 64 * 1024 * 1024,
        maximum_fixed_mapping_bytes: 256 * 1024 * 1024,
    };

    // Cargo sets CARGO_BIN_EXE only in the integration test. Its preceding
    // build puts the binary beside this unit test's deps directory, even
    // with a custom target directory. Never search PATH for another build.
    let executable = std::env::current_exe().map_err(|_| NativeBackingRefusal::Io)?;
    let worker = executable
        .parent()
        .filter(|p| p.file_name().is_some_and(|name| name == "deps"))
        .and_then(std::path::Path::parent)
        .ok_or(NativeBackingRefusal::Io)?
        .join("conduit-native-model-worker");
    assert!(matches!(
        crate::hosted_native_model::prepare_native_model(
            imported(signature(A::Feature)),
            &worker,
            profile.clone(),
            grant
        ),
        Err(
            crate::hosted_native_model::NativeModelPrepareRefusal::Compute(
                ModelComputeRefusal::UnsupportedShape
            )
        )
    ));
    let model = imported(signature(A::Time));
    let mut native = PreparedNativeModel::prepare(&worker, profile, grant, Arc::new(model))?;
    let mut prior = None;
    let planned = crate::hosted_microphone::tests::finite_remote::planned_window();
    for (bytes, repeats_first) in [
        (synthetic_window(1), false),
        (synthetic_window(2), false),
        (synthetic_window(1), true),
        (planned, false),
    ] {
        let start = Instant::now();
        let id = native.begin_values(&[&bytes])?;
        let output = loop {
            assert!(start.elapsed() < Duration::from_secs(10));
            if native.poll_f32(id)? {
                if let Some(output) = native.take_values(id, |v| v.to_vec())? {
                    break output;
                }
            }
            std::thread::yield_now();
        };
        eprintln!(
            "sealed window bytes={} elapsed={:?}",
            output.len(),
            start.elapsed()
        );
        assert!(Layout::Window.valid_output(&output));
        if let Some(ref first) = prior {
            assert_eq!(first == &output, repeats_first);
        } else {
            prior = Some(output);
        }
        native.verify_backing()?;
    }
    native.unload()
}
