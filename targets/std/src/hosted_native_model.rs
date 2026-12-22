//! One admitted native CPU Back behind the existing named-inference boundary.
//! One pending operation retains its exact transport generation until take or retirement.
mod generation;
pub(crate) mod port;
mod profile;
use crate::{
    hosted_model_compute::{
        ModelComputeAdapter, ModelComputeAdapterTerminal, ModelComputeExecution,
        ModelComputeInvocation,
    },
    hosted_model_infer::{ImportedModelPrepareRefusal, PreparedModelInfer},
    native_model_backing::{
        Layout, NativeBackingGrant, NativeBackingRefusal, NativeCpuProfile, NativeRequestId,
        PreparedNativeModel, MAX_PORTS,
    },
};
use conduit_ai::{imported_onnx::ImportedOnnxResource, *};
use conduit_data::PreparedNamedTensorBundleOutput;
use std::{path::Path, sync::Arc};

#[derive(Debug)]
pub enum NativeModelPrepareRefusal {
    Native(NativeBackingRefusal),
    Compute(ModelComputeRefusal),
    Imported(ImportedModelPrepareRefusal),
}

/// The existing session owns lifecycle truth. Native storage and pipe framing
/// remain in the already prepared, single-in-flight backing resource.
pub struct NativeCpuModelAdapter {
    native: Option<PreparedNativeModel>,
    offer: ModelComputeOffer,
    session: ModelComputeSession,
    shapes: Box<[PreparedShape]>,
    generation: Option<Box<generation::Generation>>,
    artifact: [u8; 32],
    layout: Layout,
    active: usize,
    pending: Option<PendingNative>,
    retired: bool,
    cancelled: bool,
}

struct PreparedShape {
    width: usize,
    requirement: ModelComputeRequirement,
    output: Option<PreparedNamedTensorBundleOutput>,
}
impl PreparedShape {
    fn reset(&mut self) {
        if let Some(value) = &mut self.output {
            value.reset();
        }
    }
}
#[derive(Clone, Copy)]
struct PendingNative {
    token: NativeRequestId,
    request: [u8; 32],
    inputs: [u8; 32],
}

/// Host preparation only: executable/runtime paths never enter authored Source.
/// The selected capability and provider retain the same immutable model owner.
pub fn prepare_native_model(
    model: ImportedOnnxResource,
    executable: &Path,
    native_profile: NativeCpuProfile,
    grant: NativeBackingGrant,
) -> Result<PreparedModelInfer<NativeCpuModelAdapter>, NativeModelPrepareRefusal> {
    prepare_native_model_for_provider(
        model,
        executable,
        native_profile,
        grant,
        profile::CPU_PROVIDER,
    )
}

/// Require the exact execution provider during Host preparation. The pinned
/// CPU worker cannot satisfy another provider by falling back to CPU. This
/// constraint is Host equipment policy and never enters the portable Plot.
pub fn prepare_native_model_for_provider(
    model: ImportedOnnxResource,
    executable: &Path,
    native_profile: NativeCpuProfile,
    grant: NativeBackingGrant,
    required_provider: &str,
) -> Result<PreparedModelInfer<NativeCpuModelAdapter>, NativeModelPrepareRefusal> {
    prepare_selected(
        model,
        executable,
        native_profile,
        grant,
        required_provider,
        false,
    )
}

/// Select a separately identified resource-output Back. One local residence
/// covers every admitted result shape. Obtain its reader before installation.
/// The default sequence Back continues to emit inline values.
pub fn prepare_retained_native_model(
    model: ImportedOnnxResource,
    executable: &Path,
    native_profile: NativeCpuProfile,
    grant: NativeBackingGrant,
) -> Result<PreparedModelInfer<NativeCpuModelAdapter>, NativeModelPrepareRefusal> {
    prepare_selected(
        model,
        executable,
        native_profile,
        grant,
        profile::CPU_PROVIDER,
        true,
    )
}

fn prepare_selected(
    model: ImportedOnnxResource,
    executable: &Path,
    native_profile: NativeCpuProfile,
    grant: NativeBackingGrant,
    required_provider: &str,
    require_retention: bool,
) -> Result<PreparedModelInfer<NativeCpuModelAdapter>, NativeModelPrepareRefusal> {
    let layout =
        Layout::identify(model.resource().bytes()).map_err(NativeModelPrepareRefusal::Native)?;
    profile::validate_model(&model, layout).map_err(NativeModelPrepareRefusal::Compute)?;
    if require_retention && !matches!(layout, Layout::Expand | Layout::Sequence) {
        return Err(NativeModelPrepareRefusal::Native(
            NativeBackingRefusal::UnsupportedProfile,
        ));
    }
    let retain = require_retention || layout == Layout::Expand;
    let runtime = profile::runtime(layout, native_profile.runtime_sha256, retain);
    if runtime.provider_name != required_provider {
        return Err(NativeModelPrepareRefusal::Compute(
            ModelComputeRefusal::ProviderUnavailable,
        ));
    }
    let model = Arc::new(model);
    let calls = usize::from(native_profile.maximum_calls);
    let native = PreparedNativeModel::prepare(executable, native_profile, grant, model.clone())
        .map_err(NativeModelPrepareRefusal::Native)?;
    let ledger = native.ledger();
    let retained = if retain {
        layout
            .output_bytes()
            .checked_mul(calls)
            .ok_or(NativeModelPrepareRefusal::Native(
                NativeBackingRefusal::Capacity,
            ))? as u64
    } else {
        0
    };
    let private_required = ledger
        .private_bytes
        .checked_add(retained)
        .and_then(|n| n.checked_add(native.frame_capacity()))
        .ok_or(NativeModelPrepareRefusal::Native(
            NativeBackingRefusal::Capacity,
        ))?;
    if private_required > grant.maximum_private_bytes {
        return Err(NativeModelPrepareRefusal::Native(
            NativeBackingRefusal::InsufficientBacking {
                private_required,
                fixed_mapping_required: ledger.image_mapping_bytes + ledger.other_mapping_bytes,
            },
        ));
    }
    let bytes = ledger
        .private_bytes
        .checked_add(ledger.image_mapping_bytes)
        .and_then(|v| v.checked_add(ledger.other_mapping_bytes))
        .and_then(|v| v.checked_add(native.frame_capacity()))
        .and_then(|v| v.checked_add(retained))
        .ok_or(NativeModelPrepareRefusal::Compute(
            ModelComputeRefusal::ResourceBoundExceeded,
        ))?;
    let offer = profile::offer(layout, bytes, retain);
    let exact = profile::exact(layout, &model, &runtime, &offer);
    let session = ModelComputeSession::discovered(offer.clone(), runtime)
        .map_err(NativeModelPrepareRefusal::Compute)?;
    let requirement = profile::requirement(layout, bytes);
    let generation = if retain {
        Some(Box::new(
            generation::Generation::prepare(layout, calls, &ledger.shared_pool.pool_identity)
                .map_err(NativeModelPrepareRefusal::Native)?,
        ))
    } else {
        None
    };
    let shapes = layout
        .widths()
        .iter()
        .map(|&width| {
            let mut exact = requirement.clone();
            exact.input_bytes = layout.payload_bytes(width) as _;
            let output = if retain {
                None
            } else {
                let template = profile::output_template(layout, width);
                let output = PreparedNamedTensorBundleOutput::prepare(&template).map_err(|_| {
                    NativeModelPrepareRefusal::Compute(ModelComputeRefusal::UnsupportedShape)
                })?;
                Some(output)
            };
            Ok(PreparedShape {
                width,
                requirement: exact,
                output,
            })
        })
        .collect::<Result<Box<[_]>, NativeModelPrepareRefusal>>()?;
    let adapter = NativeCpuModelAdapter {
        layout,
        artifact: model.resource().artifact().content_identity(),
        native: Some(native),
        offer,
        session,
        shapes,
        generation,
        active: 0,
        pending: None,
        retired: false,
        cancelled: false,
    };
    PreparedModelInfer::prepare_imported_shared(
        model,
        adapter,
        requirement,
        exact.adapter_artifact_identity.as_str().into(),
        &exact,
    )
    .map_err(NativeModelPrepareRefusal::Imported)
}

impl ModelComputeAdapter for NativeCpuModelAdapter {
    fn output_residence(&self, port: &str) -> Option<&crate::hosted_model_work::OutputResidence> {
        if self.retired || self.layout.output_names() != [port] {
            return None;
        }
        self.generation
            .as_ref()
            .map(|generation| &generation.residence)
    }

    fn offer(&self) -> &ModelComputeOffer {
        &self.offer
    }
    fn runtime_identity(&self) -> &ModelComputeRuntimeIdentity {
        self.session.runtime()
    }
    fn load(&mut self, artifact: [u8; 32], bytes: u64) -> Result<(), ModelComputeRefusal> {
        if artifact != self.artifact || bytes != self.layout.model_bytes() as u64 {
            return Err(ModelComputeRefusal::ProviderUnavailable);
        }
        self.session.begin_load(artifact, bytes)?;
        self.session.begin_warming()?;
        self.session.ready()
    }
    fn output_template(
        &self,
    ) -> Result<Option<conduit_data::NamedTensorBundle>, ModelComputeRefusal> {
        // The outer single template is valid only for fixed geometry.
        // Each variable output already has its own admitted canonical writer.
        Ok(
            (self.layout.output_rank() == 0 || self.layout == Layout::Window)
                .then(|| profile::output_template(self.layout, 1)),
        )
    }
    fn execute(
        &mut self,
        invocation: ModelComputeInvocation<'_>,
    ) -> ModelComputeAdapterTerminal<'_> {
        if self.cancelled {
            return ModelComputeAdapterTerminal::Cancelled;
        }
        if self.retired {
            return ModelComputeAdapterTerminal::ProviderLost;
        }
        if self.pending.is_some() {
            return ModelComputeAdapterTerminal::Refused(ModelComputeRefusal::QueueFull);
        }
        if invocation.request_identity == [0; 32]
            || invocation.artifact_identity != self.artifact
            || invocation.checkpoint_identity.is_some()
        {
            return ModelComputeAdapterTerminal::Refused(ModelComputeRefusal::ProviderUnavailable);
        }
        let Some(active) = self
            .shapes
            .iter()
            .position(|shape| invocation.requirement == &shape.requirement)
        else {
            return ModelComputeAdapterTerminal::Refused(ModelComputeRefusal::UnsupportedShape);
        };
        let width = self.shapes[active].width;
        let mut inputs = invocation.inputs.values();
        let mut values: [&[u8]; MAX_PORTS] = [&[]; MAX_PORTS];
        for (index, expected) in self.layout.names().iter().enumerate() {
            let Some(input) = inputs.next() else {
                return ModelComputeAdapterTerminal::Refused(ModelComputeRefusal::UnsupportedShape);
            };
            // A reference alone grants no tensor-read authority.
            let Some(payload) = invocation.input_bytes(input) else {
                return ModelComputeAdapterTerminal::Refused(
                    ModelComputeRefusal::UnsupportedFormat,
                );
            };
            if input.name != *expected
                || input.element != self.layout.elements()[index]
                || input.dimensions().len() != self.layout.rank()
                || (self.layout == Layout::Window && input.dimensions() != [width as u64, 1])
                || input
                    .dimensions()
                    .first()
                    .is_some_and(|n| *n != width as u64)
                || payload.len() != self.layout.active_range(index, width).len()
            {
                return ModelComputeAdapterTerminal::Refused(ModelComputeRefusal::UnsupportedShape);
            }
            values[index] = payload;
        }
        if inputs.next().is_some() {
            return ModelComputeAdapterTerminal::Refused(ModelComputeRefusal::UnsupportedShape);
        }
        if let Err(error) = self.session.begin(invocation.requirement, 0) {
            return ModelComputeAdapterTerminal::Refused(error);
        }
        self.active = active;
        self.shapes[self.active].reset();
        let Some(native) = self.native.as_mut() else {
            self.session.provider_lost();
            return ModelComputeAdapterTerminal::ProviderLost;
        };
        let result = native.begin_values(&values[..self.layout.count()]);
        match result {
            Ok(token) => {
                self.pending = Some(PendingNative {
                    token,
                    request: invocation.request_identity,
                    inputs: invocation.inputs.semantic_digest(),
                });
                ModelComputeAdapterTerminal::Pending
            }
            Err(NativeBackingRefusal::Capacity) => {
                let _ = self.session.finish();
                ModelComputeAdapterTerminal::Refused(ModelComputeRefusal::ResourceBoundExceeded)
            }
            Err(error) => self.fail(error),
        }
    }
    fn poll(&mut self) -> ModelComputeAdapterTerminal<'_> {
        if self.cancelled {
            return ModelComputeAdapterTerminal::Cancelled;
        }
        if self.retired {
            return ModelComputeAdapterTerminal::ProviderLost;
        }
        let Some(pending) = self.pending else {
            return ModelComputeAdapterTerminal::Failed;
        };
        let Some(native) = self.native.as_mut() else {
            return self.fail(NativeBackingRefusal::Protocol);
        };
        match native.poll_f32(pending.token) {
            Ok(false) => return ModelComputeAdapterTerminal::Pending,
            Ok(true) => {}
            Err(error) => return self.fail(error),
        }
        let layout = self.layout;
        if self.shapes[self.active].output.is_none() {
            let Some(generation) = &mut self.generation else {
                unreachable!()
            };
            return generation.complete(
                native,
                &mut self.session,
                pending,
                self.artifact,
                &mut self.pending,
            );
        }
        let shape = &mut self.shapes[self.active];
        let Some(output) = &mut shape.output else {
            unreachable!()
        };
        let written = match native.take_values(pending.token, |value| {
            value.len() == layout.output_payload_bytes(layout.output_width(shape.width))
                && layout
                    .output_names()
                    .iter()
                    .enumerate()
                    .all(|(index, name)| {
                        output
                            .write(
                                name,
                                &value
                                    [layout.output_range(index, layout.output_width(shape.width))],
                            )
                            .is_ok()
                    })
        }) {
            Ok(Some(written)) => written,
            Ok(None) => return ModelComputeAdapterTerminal::Pending,
            Err(error) => return self.fail(error),
        };
        self.pending = None;
        if self.session.finish().is_err() || !written {
            return self.fail(NativeBackingRefusal::InvalidOutput);
        }
        let Some(output) = &self.shapes[self.active].output else {
            unreachable!()
        };
        let Ok(outputs) = output.view() else {
            return ModelComputeAdapterTerminal::Failed;
        };
        ModelComputeAdapterTerminal::Produced(ModelComputeExecution {
            request_identity: pending.request,
            artifact_identity: self.artifact,
            checkpoint_identity: None,
            inputs_identity: pending.inputs,
            outputs: outputs.encoded_ref(),
            consumed_work_units: self.layout.count() as _,
            runtime: self.session.runtime(),
        })
    }
    fn cancel(&mut self) -> Result<ModelComputeAdapterTerminal<'_>, ModelComputeRefusal> {
        // Revoke the publication token before backend cancellation/pipe disposal.
        self.cancelled = true;
        self.retired = true;
        let pending = self.pending.take();
        if let Some(mut native) = self.native.take() {
            if let Some(pending) = pending {
                let _ = native.cancel(pending.token);
            }
            let _ = native.unload();
        }
        self.shapes[self.active].reset();
        self.session.provider_lost();
        Ok(ModelComputeAdapterTerminal::Cancelled)
    }
    fn unload(&mut self) -> Result<(), ModelComputeRefusal> {
        if self.retired && self.native.is_none() {
            return Ok(());
        }
        self.retired = true;
        self.pending = None;
        // The generic machine permits clean Ready -> Unloading -> Shutdown.
        // Active/lost retirement remains Lost; never pretend the worker is reusable.
        let clean = self.session.begin_unload().is_ok();
        if let Some(mut native) = self.native.take() {
            let _ = native.unload();
        }
        self.shapes[self.active].reset();
        if clean {
            self.session.shutdown()
        } else {
            self.session.provider_lost();
            Ok(())
        }
    }
}

impl NativeCpuModelAdapter {
    fn fail(&mut self, error: NativeBackingRefusal) -> ModelComputeAdapterTerminal<'_> {
        self.pending = None;
        self.retired = true;
        self.session.provider_lost();
        if let Some(mut native) = self.native.take() {
            let _ = native.unload();
        }
        self.shapes[self.active].reset();
        if error == NativeBackingRefusal::InvalidOutput {
            ModelComputeAdapterTerminal::Failed
        } else {
            ModelComputeAdapterTerminal::ProviderLost
        }
    }
}
impl Drop for NativeCpuModelAdapter {
    fn drop(&mut self) {
        let _ = self.unload();
    }
}
