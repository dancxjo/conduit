//! Typed element storage shares the append-only data residence. Tensor
//! references require item counts and a tensor content digest, unlike &Text.
use super::*;
use crate::{
    tensor::TENSOR_CONTENT_DOMAIN, DataReferenceRefusal, TensorElement,
    DATA_GENERATION_ACCESS_CLASS,
};
use conduit_core::SemanticDigestBuilder;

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
        let mut fill = self.begin_fill(bytes.len())?;
        fill.slot().extend_from_slice(bytes);
        fill.accept(bytes.len());
        fill.finish()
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
        let mut pending = self.begin_fill(length)?;
        pending.fill_next(length, fill)?;
        Ok(pending.finish()?)
    }

    /// Reserve the full admitted ceiling before a producer with a dynamic
    /// output shape starts. Only an explicit terminal item count can seal it.
    pub fn begin_bounded_fill(
        &mut self,
        maximum_bytes: usize,
    ) -> Result<BoundedTensorGenerationFill<'_>, DataGenerationRefusal> {
        self.begin_fill(maximum_bytes)
            .map(BoundedTensorGenerationFill)
    }

    /// Reserve one unpublished slot. Dropping the fill cancels it without
    /// retaining bytes, issuing a reference or consuming a generation.
    pub fn begin_fill(
        &mut self,
        length: usize,
    ) -> Result<TensorGenerationFill<'_>, DataGenerationRefusal> {
        let new_total = self.store.check_capacity(length)?;
        let width = self.element.byte_width();
        if length == 0 || !(length as u64).is_multiple_of(width) {
            return Err(DataGenerationRefusal::ExtentMismatch);
        }
        let sequence = self
            .sequence
            .checked_add(1)
            .ok_or(DataGenerationRefusal::GenerationCapacityExhausted)?;
        self.store.generations[self.store.generation_count]
            .encoded
            .clear();
        Ok(TensorGenerationFill {
            owner: self,
            length,
            received: 0,
            digest: SemanticDigestBuilder::new(TENSOR_CONTENT_DOMAIN),
            sequence,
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

/// Exclusive progress on one tensor. The producer owns scheduling, request
/// correlation and transport errors. No partial tensor can be read back.
#[must_use]
pub struct TensorGenerationFill<'a> {
    owner: &'a mut PreparedTensorGenerationStore,
    length: usize,
    received: usize,
    digest: SemanticDigestBuilder,
    sequence: u64,
    new_total: usize,
}

impl<'a> TensorGenerationFill<'a> {
    fn slot(&mut self) -> &mut Vec<u8> {
        let store = &mut self.owner.store;
        &mut store.generations[store.generation_count].encoded
    }

    fn accept(&mut self, count: usize) {
        let store = &self.owner.store;
        let bytes = &store.generations[store.generation_count].encoded;
        self.digest
            .update(&bytes[self.received..self.received + count]);
        self.received += count;
    }

    pub fn remaining(&self) -> usize {
        self.length - self.received
    }

    /// Invoke the producer once with at most the offered byte budget. Short
    /// writes may split elements. An error leaves the cursor unchanged, so
    /// a caller can yield on pressure or drop the fill on terminal failure.
    /// Zero progress and counts beyond the offered region are invalid.
    pub fn fill_next<E: From<DataGenerationRefusal>>(
        &mut self,
        budget: usize,
        produce: impl FnOnce(&mut [u8]) -> Result<usize, E>,
    ) -> Result<usize, E> {
        let offered = budget.min(self.remaining());
        if offered == 0 {
            return Err(DataGenerationRefusal::ExtentMismatch.into());
        }
        let start = self.received;
        let slot = self.slot();
        slot.truncate(start);
        slot.resize(start + offered, 0);
        let written = produce(&mut slot[start..])?;
        if written == 0 || written > offered {
            return Err(DataGenerationRefusal::ExtentMismatch.into());
        }
        self.accept(written);
        Ok(written)
    }

    /// Seal the complete extent once. Publication still requires the owner
    /// to validate the resulting candidate against its model contract.
    pub fn finish(self) -> Result<TensorGenerationCandidate<'a>, DataGenerationRefusal> {
        if self.remaining() != 0 {
            return Err(DataGenerationRefusal::ExtentMismatch);
        }
        let digest = self.digest.finish();
        let owner = self.owner;
        owner.store.seal_slot(
            digest,
            self.sequence,
            Some(self.length as u64 / owner.element.byte_width()),
            &mut owner.reference,
        )?;
        owner.sequence = self.sequence;
        Ok(TensorGenerationCandidate {
            owner,
            new_total: self.new_total,
        })
    }
}

/// A variable-size result in an exclusive, pre-admitted slot. The owner
/// must correlate the producer's successful terminal and validate its shape
/// and numeric policy before publication. Drop on failure or cancellation.
#[must_use]
pub struct BoundedTensorGenerationFill<'a>(TensorGenerationFill<'a>);

impl<'a> BoundedTensorGenerationFill<'a> {
    pub fn remaining(&self) -> usize {
        self.0.remaining()
    }

    /// The offered slice may extend beyond the producer's final result.
    /// Only the reported prefix contributes to the digest.
    pub fn fill_next<E: From<DataGenerationRefusal>>(
        &mut self,
        budget: usize,
        produce: impl FnOnce(&mut [u8]) -> Result<usize, E>,
    ) -> Result<usize, E> {
        self.0.fill_next(budget, produce)
    }

    /// A short write or EOF alone cannot establish success. The item count
    /// from the terminal shape must match all accepted bytes exactly.
    pub fn finish(
        self,
        items: u64,
    ) -> Result<TensorGenerationCandidate<'a>, DataGenerationRefusal> {
        let mut fill = self.0;
        if items == 0
            || items.checked_mul(fill.owner.element.byte_width()) != Some(fill.received as u64)
        {
            return Err(DataGenerationRefusal::ExtentMismatch);
        }
        let length = fill.received;
        fill.slot().truncate(length);
        fill.new_total = fill.owner.store.check_capacity(length)?;
        fill.length = length;
        fill.finish()
    }
}
