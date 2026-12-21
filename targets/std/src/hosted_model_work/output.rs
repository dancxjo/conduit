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
        self.resolve(output, encoded_reference)
    }

    fn resolve<'a>(
        &self,
        output: &'a OutputResidence,
        encoded_reference: &[u8],
    ) -> Result<&'a [u8], ModelOutputReadRefusal> {
        if !Arc::ptr_eq(&self.0, &output.port) {
            return Err(ModelOutputReadRefusal::WrongResidence);
        }
        output
            .store
            .load_encoded(encoded_reference)
            .map_err(ModelOutputReadRefusal::Generation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_data::{DataGenerationNamespace, TensorElement};

    #[test]
    fn matching_bytes_and_port_do_not_transfer_read_authority() {
        let prepare = || {
            let store = PreparedTensorGenerationStore::new(
                DataGenerationNamespace::new("test/output-reader").unwrap(),
                TensorElement::F32,
                2,
                4,
                8,
            )
            .unwrap();
            OutputResidence::new("value", store)
        };
        let mut owner = prepare();
        let mut other = prepare();
        let value = 1_f32.to_le_bytes();
        let reader = owner.reader("value").unwrap();
        assert!(owner.reader("other").is_none());
        let abandoned = owner
            .store
            .stage(&value)
            .unwrap()
            .encoded_reference()
            .to_vec();
        assert!(matches!(
            reader.resolve(&owner, &abandoned),
            Err(ModelOutputReadRefusal::Generation(
                DataGenerationRefusal::GenerationNotRetained
            ))
        ));
        let committed = owner.store.stage(&value).unwrap().publish().to_vec();
        assert_ne!(abandoned, committed);
        let _ = other.store.stage(&value).unwrap();
        let duplicate = other.store.stage(&value).unwrap().publish().to_vec();
        assert_eq!(duplicate, committed);
        assert_eq!(
            reader.resolve(&other, &duplicate),
            Err(ModelOutputReadRefusal::WrongResidence)
        );
        assert_eq!(reader.resolve(&owner, &committed).unwrap(), value);
    }
}
