//! Local, explicitly delegated reads of committed tensor generations.
//! A reader keeps its port identity alive, never the provider or its payloads.
use conduit_data::{DataGenerationRefusal, PreparedTensorGenerationStore};
use std::sync::Arc;

/// Opaque to Host clients. Only the provider can stage bytes into the store.
pub struct OutputResidence {
    port: Arc<str>,
    pub(crate) store: PreparedTensorGenerationStore,
}

impl OutputResidence {
    pub fn new(port: &str, store: PreparedTensorGenerationStore) -> Self {
        Self {
            port: Arc::from(port),
            store,
        }
    }

    pub(crate) fn reader(&self, port: &str) -> Option<ModelOutputReader> {
        (self.port.as_ref() == port).then(|| ModelOutputReader(self.port.clone()))
    }
}

/// Grants local reads on one exact prepared provider output, including
/// previously published versions. Cannot be constructed from a descriptor.
pub struct ModelOutputReader(Arc<str>);

#[derive(Debug, PartialEq, Eq)]
pub enum ModelOutputReadRefusal {
    Unavailable,
    WrongResidence,
    Generation(DataGenerationRefusal),
}

impl ModelOutputReader {
    /// The immutable Host borrow prevents a concurrent call, unload or transfer
    /// of the selected provider while its committed bytes are in use.
    pub fn read<'a>(
        &self,
        host: &'a crate::StdHost,
        encoded_reference: &[u8],
    ) -> Result<&'a [u8], ModelOutputReadRefusal> {
        let output = host
            .model_work
            .as_ref()
            .and_then(|adapter| adapter.output_residence(&self.0))
            .ok_or(ModelOutputReadRefusal::Unavailable)?;
        if !Arc::ptr_eq(&self.0, &output.port) {
            return Err(ModelOutputReadRefusal::WrongResidence);
        }
        output
            .store
            .load_encoded(encoded_reference)
            .map_err(ModelOutputReadRefusal::Generation)
    }
}
