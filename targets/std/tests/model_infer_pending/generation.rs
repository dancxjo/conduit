//! A synthetic provider exercises actual Host Call completion with more
//! bytes than an inline tensor can hold. No external resource is opened.
use super::*;
use conduit_core::ConnectionTrack;
use conduit_data::{
    DataGenerationNamespace, PreparedTensorGenerationOutput, PreparedTensorGenerationStore,
    TensorAxis, TensorAxisRole, TensorBacking, TensorElement,
};
use conduit_std_host::ExternalForeInput;

const SAMPLES: usize = 29_696;
const BYTES: usize = SAMPLES * 4;

#[derive(Clone, Copy)]
enum Mode {
    Good,
    Stale,
    WrongPort,
    NonFinite,
}

struct Provider {
    offer: ModelComputeOffer,
    runtime: ModelComputeRuntimeIdentity,
    store: PreparedTensorGenerationStore,
    writer: PreparedTensorGenerationOutput,
    retained: Arc<AtomicUsize>,
    mode: Mode,
}

impl ModelComputeAdapter for Provider {
    fn offer(&self) -> &ModelComputeOffer {
        &self.offer
    }
    fn runtime_identity(&self) -> &ModelComputeRuntimeIdentity {
        &self.runtime
    }
    fn load(&mut self, _: [u8; 32], _: u64) -> Result<(), ModelComputeRefusal> {
        Ok(())
    }

    fn execute(
        &mut self,
        invocation: ModelComputeInvocation<'_>,
    ) -> ModelComputeAdapterTerminal<'_> {
        let last = if matches!(self.mode, Mode::NonFinite) {
            f32::NAN
        } else {
            0.25
        };
        let candidate = self
            .store
            .stage_with::<conduit_data::DataGenerationRefusal>(BYTES, |slot| {
                slot.last_chunk_mut::<4>()
                    .unwrap()
                    .copy_from_slice(&last.to_le_bytes());
                Ok(slot.len())
            })
            .unwrap();
        let view = self.writer.write(&candidate, &[SAMPLES as u64]).unwrap();
        let mut request_identity = invocation.request_identity;
        if matches!(self.mode, Mode::Stale) {
            request_identity[0] ^= 1;
        }
        ModelComputeAdapterTerminal::Staged {
            execution: ModelComputeExecution {
                request_identity,
                artifact_identity: invocation.artifact_identity,
                checkpoint_identity: None,
                inputs_identity: invocation.inputs.semantic_digest(),
                outputs: view.encoded_ref(),
                consumed_work_units: 1,
                runtime: &self.runtime,
            },
            port: if matches!(self.mode, Mode::WrongPort) {
                "other"
            } else {
                "output"
            },
            candidate,
        }
    }

    fn cancel(&mut self) -> Result<ModelComputeAdapterTerminal<'_>, ModelComputeRefusal> {
        Ok(ModelComputeAdapterTerminal::Cancelled)
    }
    fn unload(&mut self) -> Result<(), ModelComputeRefusal> {
        self.retained
            .store(self.store.retained_bytes(), Ordering::SeqCst);
        Ok(())
    }
}

fn source() -> String {
    let (before, output) = include_str!("../fixtures/model-linear.conduit")
        .split_once("outputs: [{")
        .unwrap();
    format!(
        "{before}outputs: [{{{}",
        output
            .replace("value: 2 ", "value: 29696 ")
            .replace("maximum_bytes: 8,", "maximum_bytes: 118784,")
            .replace("ieee(empty)", "finite_only(empty)")
    )
}

fn prepare(
    signature: conduit_ai::ModelSignature,
    mode: Mode,
    retained: Arc<AtomicUsize>,
) -> PreparedModelInfer<Provider> {
    let mut demand = requirement();
    demand.output_bytes = BYTES as u64;
    demand.working_memory_bytes = (BYTES + 1024) as u64;
    let mut capacity = offer();
    capacity.limits.maximum_output_bytes = demand.output_bytes;
    capacity.limits.maximum_working_memory_bytes = demand.working_memory_bytes;
    let provider = Provider {
        offer: capacity,
        runtime: runtime("staged"),
        store: PreparedTensorGenerationStore::new(
            DataGenerationNamespace::new("test/large-output").unwrap(),
            TensorElement::F32,
            1,
            BYTES,
            BYTES,
        )
        .unwrap(),
        writer: PreparedTensorGenerationOutput::prepare(
            "output",
            TensorElement::F32,
            &[SAMPLES as u64],
            &[TensorAxis {
                role: TensorAxisRole::Feature,
                identity: None,
                unit: None,
            }],
        )
        .unwrap(),
        retained,
        mode,
    };
    PreparedModelInfer::prepare(model(signature), provider, demand, "test/staged@1".into()).unwrap()
}

#[test]
fn large_checked_play_delivers_only_the_committed_descriptor() {
    let retained = Arc::new(AtomicUsize::new(usize::MAX));
    let (mut host, plan) = host_plan(&source(), |signature| {
        Box::new(prepare(signature, Mode::Good, retained.clone()))
    });
    let inputs = [ExternalForeInput {
        front_port_id: "inputs".into(),
        track: ConnectionTrack::Payload,
        bytes: bundle(input([1., 2.])).encode().unwrap(),
    }];
    let mut outputs = Outputs::default();
    host.run_external_plot_to(
        plan.fragments[0].clone(),
        &inputs,
        &mut outputs,
        &mut Vec::new(),
        &mut NoTimer,
    )
    .unwrap();
    assert_eq!(outputs.0.len(), 1);
    let value = &outputs.0[0].get()[0].value;
    let TensorBacking::Resource(reference) = &value.backing else {
        panic!("expected a generation")
    };
    assert_eq!(reference.extent.bytes, BYTES as u64);
    assert_eq!(reference.extent.items, Some(SAMPLES as u64));
    let mut expected = vec![0; BYTES];
    expected
        .last_chunk_mut::<4>()
        .unwrap()
        .copy_from_slice(&0.25f32.to_le_bytes());
    assert_eq!(
        value.content_digest,
        conduit_data::tensor_content_digest(&expected)
    );
    drop(host);
    assert_eq!(retained.load(Ordering::SeqCst), BYTES);
}

#[test]
fn refused_completion_drops_candidate_before_publication() {
    let (_, plan) = host_plan(&source(), |signature| {
        Box::new(prepare(signature, Mode::Good, Arc::default()))
    });
    let placement = &plan.fragments[0].placements[0];
    let signature =
        conduit_ai::model_infer_catalog::configured_model_signature(&placement.configuration)
            .unwrap();
    let input = bundle(input([1., 2.])).encode().unwrap();
    for mode in [Mode::Stale, Mode::WrongPort, Mode::NonFinite, Mode::Good] {
        let retained = Arc::new(AtomicUsize::new(usize::MAX));
        let mut provider = prepare(signature.clone(), mode, retained.clone());
        let mut output = if matches!(mode, Mode::Good) {
            Vec::new()
        } else {
            Vec::with_capacity(MAXIMUM_STRUCTURED_CANONICAL_BYTES)
        };
        assert_eq!(
            provider.execute(placement, &input, &mut output),
            ModelWorkTerminal::Failed
        );
        assert!(output.is_empty());
        drop(provider);
        assert_eq!(retained.load(Ordering::SeqCst), 0);
    }
}
