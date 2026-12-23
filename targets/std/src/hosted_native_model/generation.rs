//! Finite output custody for single-port, rank-one model results.
use super::*;
use conduit_data::{
    DataGenerationNamespace, PreparedTensorGenerationOutput, PreparedTensorGenerationStore,
    TensorAxis, TensorAxisRole,
};

pub(super) struct Generation {
    pub(super) residence: crate::hosted_model_work::OutputResidence,
    writer: PreparedTensorGenerationOutput,
    layout: Layout,
}

impl Generation {
    pub(super) fn prepare(
        layout: Layout,
        capacity: usize,
        namespace: &[u8; 32],
    ) -> Result<Self, NativeBackingRefusal> {
        let bytes = layout.output_bytes();
        let element = layout.output_elements()[0];
        let maximum_items = bytes as u64 / element.byte_width();
        let name = namespace
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect::<String>();
        let scope = DataGenerationNamespace::new(&name)
            .map_err(|_| NativeBackingRefusal::BackingPreparation)?;
        let store = PreparedTensorGenerationStore::new(
            scope,
            element,
            capacity,
            bytes,
            capacity
                .checked_mul(bytes)
                .ok_or(NativeBackingRefusal::Capacity)?,
        )
        .map_err(|_| NativeBackingRefusal::BackingPreparation)?;
        let writer = PreparedTensorGenerationOutput::prepare(
            layout.output_names()[0],
            element,
            &[maximum_items],
            &[TensorAxis {
                role: TensorAxisRole::Feature,
                identity: None,
                unit: None,
            }],
        )
        .map_err(|_| NativeBackingRefusal::BackingPreparation)?;
        Ok(Self {
            residence: crate::hosted_model_work::OutputResidence::new(
                layout.output_names()[0],
                store,
            ),
            writer,
            layout,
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
        let layout = self.layout;
        let candidate = match native.take_values(pending.token, |bytes| {
            let items = bytes.len() as u64 / layout.output_elements()[0].byte_width();
            let mut fill = self
                .residence
                .store
                .begin_bounded_fill(layout.output_bytes())?;
            fill.fill_next::<conduit_data::DataGenerationRefusal>(bytes.len(), |slot| {
                slot.copy_from_slice(bytes);
                Ok(bytes.len())
            })?;
            fill.finish(items).map(|candidate| (candidate, items))
        }) {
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
        let Ok((candidate, items)) = candidate else {
            return ModelComputeAdapterTerminal::Failed;
        };
        let Ok(view) = self.writer.write_extent(&candidate) else {
            return ModelComputeAdapterTerminal::Failed;
        };
        ModelComputeAdapterTerminal::Staged {
            execution: ModelComputeExecution {
                request_identity: pending.request,
                artifact_identity: artifact,
                checkpoint_identity: None,
                inputs_identity: pending.inputs,
                outputs: view.encoded_ref(),
                consumed_work_units: items as _,
                runtime: session.runtime(),
            },
            port: layout.output_names()[0],
            candidate,
        }
    }
}
