//! Typed element storage shares the append-only data residence. Tensor
//! references require item counts and a tensor content digest, unlike &Text.
use super::*;
use crate::{
    tensor_content_digest, DataReferenceRefusal, TensorElement, DATA_GENERATION_ACCESS_CLASS,
};

/// Local storage only. The owner admits the namespace, memory and access
/// separately. A caller never opens external resources through a reference.
pub struct PreparedTensorGenerationStore {
    store: PreparedDataGenerationStore,
    element: TensorElement,
    reference: Vec<u8>,
    sequence: u64,
}

/// Unpublished bytes with a concrete version. Dropping this borrow abandons
/// the candidate without spending a retained slot or reissuing its version.
#[must_use]
pub struct TensorGenerationCandidate<'a> {
    owner: &'a mut PreparedTensorGenerationStore,
    new_total: usize,
}

impl PreparedTensorGenerationStore {
    pub fn new(
        namespace: DataGenerationNamespace,
        element: TensorElement,
        maximum_generations: usize,
        maximum_value_bytes: usize,
        maximum_total_bytes: usize,
    ) -> Result<Self, DataGenerationRefusal> {
        if maximum_value_bytes < element.byte_width() as usize
            || maximum_value_bytes as u64 > crate::MAXIMUM_TENSOR_BYTES
            || maximum_generations
                .checked_mul(maximum_value_bytes)
                .is_none_or(|bytes| bytes > isize::MAX as usize)
        {
            return Err(DataGenerationRefusal::InvalidBounds);
        }
        let store = PreparedDataGenerationStore::new(
            namespace,
            element.resource_profile().into(),
            maximum_generations,
            maximum_value_bytes,
            maximum_total_bytes,
        )?;
        Ok(Self {
            store,
            element,
            reference: Vec::with_capacity(conduit_core::MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES),
            sequence: 0,
        })
    }

    pub fn stage(
        &mut self,
        bytes: &[u8],
    ) -> Result<TensorGenerationCandidate<'_>, DataGenerationRefusal> {
        self.stage_slot(bytes.len(), |slot| {
            slot.extend_from_slice(bytes);
            Ok(())
        })
    }

    /// Receive an exact byte extent directly into unpublished storage. The
    /// producer reports bytes written and retains its own failure type.
    /// The slice is initialized even after a failed or abandoned attempt.
    /// It carries no alignment guarantee beyond that of bytes.
    pub fn stage_with<E: From<DataGenerationRefusal>>(
        &mut self,
        length: usize,
        fill: impl FnOnce(&mut [u8]) -> Result<usize, E>,
    ) -> Result<TensorGenerationCandidate<'_>, E> {
        self.stage_slot(length, |slot| {
            slot.resize(length, 0);
            if fill(slot)? != length {
                return Err(DataGenerationRefusal::ExtentMismatch.into());
            }
            Ok(())
        })
    }

    fn stage_slot<E: From<DataGenerationRefusal>>(
        &mut self,
        length: usize,
        fill: impl FnOnce(&mut Vec<u8>) -> Result<(), E>,
    ) -> Result<TensorGenerationCandidate<'_>, E> {
        let new_total = self.store.check_capacity(length)?;
        let width = self.element.byte_width();
        if length == 0 || !(length as u64).is_multiple_of(width) {
            return Err(DataGenerationRefusal::ExtentMismatch.into());
        }
        let sequence = self
            .sequence
            .checked_add(1)
            .ok_or(DataGenerationRefusal::GenerationCapacityExhausted)?;
        let slot = &mut self.store.generations[self.store.generation_count].encoded;
        slot.clear();
        fill(slot)?;
        let digest = tensor_content_digest(slot);
        self.store.seal_slot(
            digest,
            sequence,
            Some(length as u64 / width),
            &mut self.reference,
        )?;
        self.sequence = sequence;
        Ok(TensorGenerationCandidate {
            owner: self,
            new_total,
        })
    }

    pub fn load_encoded(&self, encoded: &[u8]) -> Result<&[u8], DataGenerationRefusal> {
        use DataGenerationRefusal::Reference;
        use DataReferenceRefusal as R;
        let reference =
            BoundedResourceRef::validate_encoded(encoded).map_err(|_| Reference(R::Malformed))?;
        if reference.content_profile != self.store.content_kind.as_str() {
            return Err(Reference(R::WrongContentKind));
        }
        if reference.access_class != DATA_GENERATION_ACCESS_CLASS {
            return Err(Reference(R::WrongAccessClass));
        }
        if reference.has_expiry {
            return Err(Reference(R::ExpiringGeneration));
        }
        if reference.extent.items.is_none() {
            return Err(Reference(R::ItemExtent));
        }
        self.store.retained(reference)
    }

    pub fn retained_bytes(&self) -> usize {
        self.store.retained_bytes()
    }
    pub fn generation_count(&self) -> usize {
        self.store.generation_count()
    }
}

impl<'a> TensorGenerationCandidate<'a> {
    pub fn encoded_reference(&self) -> &[u8] {
        &self.owner.reference
    }
    pub fn bytes(&self) -> &[u8] {
        let store = &self.owner.store;
        &store.generations[store.generation_count].encoded
    }
    pub fn publish(self) -> &'a [u8] {
        self.owner.store.commit(self.new_total);
        &self.owner.reference
    }
}
