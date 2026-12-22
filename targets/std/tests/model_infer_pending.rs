//! Pending-provider custody tests; these are not native execution evidence.
#[path = "common_model_infer/mod.rs"]
mod fixture;
use conduit_ai::{ModelComputeOffer, ModelComputeRefusal, ModelComputeRuntimeIdentity};
use conduit_core::{PlannedGear, MAXIMUM_STRUCTURED_CANONICAL_BYTES};
use conduit_data::{NamedTensorBundle, PreparedNamedTensorBundleOutput};
use conduit_plot::rust_binding::NativeRustBinding;
use conduit_std_host::{
    hosted_model_compute::*,
    hosted_model_infer::PreparedModelInfer,
    hosted_model_work::{HostedModelWorkAdapter, ModelWorkTerminal},
};
use fixture::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[derive(Clone, Copy)]
enum Outcome {
    Valid,
    StaleRequest,
    WrongRuntime,
    UnboundResource,
    Lost,
    LostImmediately,
}
#[derive(Default)]
struct Counts {
    calls: AtomicUsize,
    polls: AtomicUsize,
    cancels: AtomicUsize,
    unloads: AtomicUsize,
}
struct Deferred {
    offer: ModelComputeOffer,
    runtime: ModelComputeRuntimeIdentity,
    wrong_runtime: ModelComputeRuntimeIdentity,
    output: PreparedNamedTensorBundleOutput,
    descriptor: Option<(conduit_data::PreparedNamedTensorBundleView, Vec<u8>)>,
    request: [u8; 32],
    artifact: [u8; 32],
    inputs: [u8; 32],
    outcome: Outcome,
    counts: Arc<Counts>,
}
impl Deferred {
    fn new(outcome: Outcome, counts: Arc<Counts>) -> Self {
        let mut template = bundle(input([5., 1.]));
        // Semantic output port differs from the input port.
        let mut values = template.get().as_slice().to_vec();
        values[0].name = "output".into();
        template = NamedTensorBundle::from_values(values).unwrap();
        Self {
            descriptor: matches!(outcome, Outcome::UnboundResource).then(|| {
                (
                    conduit_data::PreparedNamedTensorBundleView::prepare().unwrap(),
                    unbound_descriptor(&template),
                )
            }),
            offer: offer(),
            runtime: runtime("pending"),
            wrong_runtime: runtime("foreign"),
            output: PreparedNamedTensorBundleOutput::prepare(&template).unwrap(),
            request: [0; 32],
            artifact: [0; 32],
            inputs: [0; 32],
            outcome,
            counts,
        }
    }
}
impl ModelComputeAdapter for Deferred {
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
        let first = self.counts.calls.fetch_add(1, Ordering::SeqCst) == 0;
        if first && matches!(self.outcome, Outcome::LostImmediately) {
            return ModelComputeAdapterTerminal::ProviderLost;
        }
        self.request = invocation.request_identity;
        self.artifact = invocation.artifact_identity;
        self.inputs = invocation.inputs.semantic_digest();
        ModelComputeAdapterTerminal::Pending
    }
    fn poll(&mut self) -> ModelComputeAdapterTerminal<'_> {
        if self.counts.polls.fetch_add(1, Ordering::SeqCst) == 0 {
            return ModelComputeAdapterTerminal::Pending;
        }
        if matches!(self.outcome, Outcome::Lost) {
            return ModelComputeAdapterTerminal::ProviderLost;
        }
        self.output.reset();
        self.output.write("output", &[0; 8]).unwrap();
        let mut request = self.request;
        if matches!(self.outcome, Outcome::StaleRequest) {
            request[0] ^= 1;
        }
        ModelComputeAdapterTerminal::Produced(ModelComputeExecution {
            request_identity: request,
            artifact_identity: self.artifact,
            checkpoint_identity: None,
            inputs_identity: self.inputs,
            outputs: match &self.descriptor {
                Some((reader, bytes)) => reader.read(bytes).unwrap().encoded_ref(),
                None => self.output.view().unwrap().encoded_ref(),
            },
            consumed_work_units: 1,
            runtime: if matches!(self.outcome, Outcome::WrongRuntime) {
                &self.wrong_runtime
            } else {
                &self.runtime
            },
        })
    }
    fn cancel(&mut self) -> Result<ModelComputeAdapterTerminal<'_>, ModelComputeRefusal> {
        // Deliberately leave a producible result: wrapper revocation must fence it.
        self.counts.cancels.fetch_add(1, Ordering::SeqCst);
        Ok(ModelComputeAdapterTerminal::Cancelled)
    }
    fn unload(&mut self) -> Result<(), ModelComputeRefusal> {
        self.counts.unloads.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}
fn prepared(outcome: Outcome) -> (PreparedModelInfer<Deferred>, PlannedGear, Arc<Counts>) {
    let (_, plan) = host_plan(include_str!("fixtures/model-linear.conduit"), |signature| {
        Box::new(
            PreparedModelInfer::prepare(
                model(signature),
                ReferenceModelComputeAdapter::new(offer(), runtime("pending")).unwrap(),
                requirement(),
                "test/pending@1".into(),
            )
            .unwrap(),
        )
    });
    let placement = plan.fragments[0].placements[0].clone();
    let signature =
        conduit_ai::model_infer_catalog::configured_model_signature(&placement.configuration)
            .unwrap();
    let counts = Arc::new(Counts::default());
    let value = PreparedModelInfer::prepare(
        model(signature),
        Deferred::new(outcome, counts.clone()),
        requirement(),
        "test/pending@1".into(),
    )
    .unwrap();
    (value, placement, counts)
}
#[test]
fn pending_retains_owned_input_and_publishes_only_after_matching_completion() {
    let (mut value, placement, _) = prepared(Outcome::Valid);
    let mut input = bundle(input([2., 3.])).encode().unwrap();
    let mut output = Vec::with_capacity(MAXIMUM_STRUCTURED_CANONICAL_BYTES);
    assert_eq!(
        value.execute(&placement, &input, &mut output),
        ModelWorkTerminal::Pending
    );
    input.fill(0); // no input borrow survives execute
    assert_eq!(value.poll(&mut output), ModelWorkTerminal::Pending);
    assert!(output.is_empty());
    assert_eq!(value.poll(&mut output), ModelWorkTerminal::Produced);
    assert!(NamedTensorBundle::decode(&output).is_ok());
    assert_eq!(value.poll(&mut output), ModelWorkTerminal::Failed);
    assert!(output.is_empty());
}
#[test]
fn invalid_completion_or_provider_loss_cannot_publish() {
    for (outcome, expected) in [
        (Outcome::StaleRequest, ModelWorkTerminal::Failed),
        (Outcome::WrongRuntime, ModelWorkTerminal::Failed),
        (Outcome::UnboundResource, ModelWorkTerminal::Failed),
        (Outcome::Lost, ModelWorkTerminal::ProviderLost),
    ] {
        let (mut value, placement, _) = prepared(outcome);
        let input = bundle(input([2., 3.])).encode().unwrap();
        let mut output = Vec::with_capacity(MAXIMUM_STRUCTURED_CANONICAL_BYTES);
        assert_eq!(
            value.execute(&placement, &input, &mut output),
            ModelWorkTerminal::Pending
        );
        assert_eq!(
            value.execute(&placement, &input, &mut output),
            ModelWorkTerminal::Refused
        );
        assert_eq!(value.poll(&mut output), ModelWorkTerminal::Pending);
        assert_eq!(value.poll(&mut output), expected);
        assert!(output.is_empty());
    }
}
#[test]
fn cancellation_revokes_before_provider_and_never_polls_late_success() {
    let (mut value, placement, counts) = prepared(Outcome::Valid);
    let input = bundle(input([2., 3.])).encode().unwrap();
    let mut output = Vec::with_capacity(MAXIMUM_STRUCTURED_CANONICAL_BYTES);
    assert_eq!(
        value.execute(&placement, &input, &mut output),
        ModelWorkTerminal::Pending
    );
    value.cancel();
    value.cancel();
    assert_eq!(value.poll(&mut output), ModelWorkTerminal::Cancelled);
    assert_eq!(
        value.execute(&placement, &input, &mut output),
        ModelWorkTerminal::Cancelled
    );
    assert!(output.is_empty());
    assert_eq!(counts.polls.load(Ordering::SeqCst), 0);
    assert_eq!(counts.cancels.load(Ordering::SeqCst), 1);
}
#[test]
fn explicit_retirement_and_drop_unload_once_and_fence_pending_results() {
    let (mut value, placement, counts) = prepared(Outcome::Valid);
    let input = bundle(input([2., 3.])).encode().unwrap();
    let mut output = Vec::with_capacity(MAXIMUM_STRUCTURED_CANONICAL_BYTES);
    assert_eq!(
        value.execute(&placement, &input, &mut output),
        ModelWorkTerminal::Pending
    );
    value.unload();
    value.unload();
    assert_eq!(value.poll(&mut output), ModelWorkTerminal::ProviderLost);
    drop(value);
    assert_eq!(counts.unloads.load(Ordering::SeqCst), 1);
    let (value, _, counts) = prepared(Outcome::Valid);
    drop(value);
    assert_eq!(counts.unloads.load(Ordering::SeqCst), 1);
}

#[test]
fn provider_loss_fences_new_requests_and_late_polls_until_reprepared() {
    for outcome in [Outcome::LostImmediately, Outcome::Lost] {
        let (mut value, placement, counts) = prepared(outcome);
        let input = bundle(input([2., 3.])).encode().unwrap();
        let mut output = Vec::with_capacity(MAXIMUM_STRUCTURED_CANONICAL_BYTES);
        let mut result = value.execute(&placement, &input, &mut output);
        if matches!(outcome, Outcome::Lost) {
            assert_eq!(result, ModelWorkTerminal::Pending);
            assert_eq!(value.poll(&mut output), ModelWorkTerminal::Pending);
            result = value.poll(&mut output);
        }
        assert_eq!(result, ModelWorkTerminal::ProviderLost);
        let polls = counts.polls.load(Ordering::SeqCst);
        output.push(1);
        assert_eq!(
            value.execute(&placement, &input, &mut output),
            ModelWorkTerminal::ProviderLost
        );
        assert!(output.is_empty());
        value.cancel();
        assert_eq!(value.poll(&mut output), ModelWorkTerminal::ProviderLost);
        assert_eq!(counts.calls.load(Ordering::SeqCst), 1);
        assert_eq!(counts.polls.load(Ordering::SeqCst), polls);
        assert_eq!(counts.cancels.load(Ordering::SeqCst), 0);
        assert_eq!(counts.unloads.load(Ordering::SeqCst), 0);
        value.unload();
        drop(value);
        assert_eq!(counts.unloads.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn completed_request_keeps_the_same_preparation_available() {
    let (mut value, placement, counts) = prepared(Outcome::Valid);
    let mut output = Vec::with_capacity(MAXIMUM_STRUCTURED_CANONICAL_BYTES);
    for samples in [[2., 3.], [3., 4.]] {
        let bytes = bundle(input(samples)).encode().unwrap();
        assert_eq!(
            value.execute(&placement, &bytes, &mut output),
            ModelWorkTerminal::Pending
        );
        assert!(output.is_empty());
        let mut result = value.poll(&mut output);
        if result == ModelWorkTerminal::Pending {
            result = value.poll(&mut output);
        }
        assert_eq!(result, ModelWorkTerminal::Produced);
        assert!(NamedTensorBundle::decode(&output).is_ok());
    }
    assert_eq!(counts.calls.load(Ordering::SeqCst), 2);
    assert_eq!(counts.unloads.load(Ordering::SeqCst), 0);
}

// A well-formed IEEE tensor descriptor with no bytes in Host custody.
fn unbound_descriptor(template: &NamedTensorBundle) -> Vec<u8> {
    use conduit_core::{
        BoundedResourceRef, ResourceExtent, ResourceLifetime, ResourceSemanticIdentity,
        ResourceVersionIdentity,
    };
    let mut tensor = template.get()[0].clone();
    tensor.value.backing = conduit_data::TensorBacking::Resource(BoundedResourceRef {
        identity: ResourceSemanticIdentity::from_digest(tensor.value.content_digest),
        content_profile: tensor.value.resource_profile().into(),
        access_class: "test/unbound".into(),
        extent: ResourceExtent {
            bytes: 8,
            items: Some(2),
        },
        lifetime: ResourceLifetime {
            version: ResourceVersionIdentity::from_digest([9; 32]),
            expires_at: None,
        },
    });
    NamedTensorBundle::from_values(vec![tensor])
        .unwrap()
        .encode()
        .unwrap()
}

#[path = "model_infer_pending/generation.rs"]
mod generation;
