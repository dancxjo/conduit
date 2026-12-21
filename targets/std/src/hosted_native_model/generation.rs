//! Finite output custody for the pinned scalar expansion profile.
use super::*;
use conduit_data::{
    DataGenerationNamespace, PreparedTensorGenerationOutput, PreparedTensorGenerationStore,
    TensorAxis, TensorAxisRole, TensorElement,
};

pub(super) struct Generation {
    pub(super) residence: crate::hosted_model_work::OutputResidence,
    writer: PreparedTensorGenerationOutput,
}

impl Generation {
    pub(super) fn prepare(
        layout: Layout,
        capacity: usize,
        namespace: &[u8; 32],
    ) -> Result<Self, NativeBackingRefusal> {
        let bytes = layout.output_bytes();
        let name = namespace
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let scope = DataGenerationNamespace::new(&name)
            .map_err(|_| NativeBackingRefusal::BackingPreparation)?;
        let store = PreparedTensorGenerationStore::new(
            scope,
            TensorElement::F32,
            capacity,
            bytes,
            capacity
                .checked_mul(bytes)
                .ok_or(NativeBackingRefusal::Capacity)?,
        )
        .map_err(|_| NativeBackingRefusal::BackingPreparation)?;
        let writer = PreparedTensorGenerationOutput::prepare(
            layout.names()[0],
            TensorElement::F32,
            &[Layout::EXPANDED as u64],
            &[TensorAxis {
                role: TensorAxisRole::Feature,
                identity: None,
                unit: None,
            }],
        )
        .map_err(|_| NativeBackingRefusal::BackingPreparation)?;
        Ok(Self {
            residence: crate::hosted_model_work::OutputResidence::new(layout.names()[0], store),
            writer,
        })
    }

    pub(super) fn complete<'a>(
        &'a mut self,
        native: &mut PreparedNativeModel,
        session: &'a mut ModelComputeSession,
        pending: PendingNative,
        artifact: [u8; 32],
        state: &mut Option<PendingNative>,
    ) -> ModelComputeAdapterTerminal<'a> {
        let candidate =
            match native.take_values(pending.token, |bytes| self.residence.store.stage(bytes)) {
                Ok(None) => return ModelComputeAdapterTerminal::Pending,
                Ok(Some(candidate)) => candidate,
                Err(_) => {
                    *state = None;
                    session.provider_lost();
                    return ModelComputeAdapterTerminal::ProviderLost;
                }
            };
        *state = None;
        if session.finish().is_err() {
            return ModelComputeAdapterTerminal::Failed;
        }
        let Ok(candidate) = candidate else {
            return ModelComputeAdapterTerminal::Failed;
        };
        let Ok(view) = self.writer.write(&candidate, &[Layout::EXPANDED as u64]) else {
            return ModelComputeAdapterTerminal::Failed;
        };
        ModelComputeAdapterTerminal::Staged {
            execution: ModelComputeExecution {
                request_identity: pending.request,
                artifact_identity: artifact,
                checkpoint_identity: None,
                inputs_identity: pending.inputs,
                outputs: view.encoded_ref(),
                consumed_work_units: Layout::EXPANDED as _,
                runtime: session.runtime(),
            },
            port: Layout::Expand.names()[0],
            candidate,
        }
    }
}
