//! Prepared single-port descriptor with a bounded trailing dimension.
use super::*;
use crate::{data_access_class, NamedTensor, TensorGenerationCandidate};
use conduit_core::{
    BoundedResourceRef, ResourceExtent, ResourceLifetime, ResourceSemanticIdentity,
    ResourceVersionIdentity,
};
use conduit_plot::rust_binding::BoundedSequence;
use NamedTensorOutputRefusal as R;

/// Only the final dimension, digest and immutable generation reference vary.
/// Emitting the descriptor does not publish the staged generation.
pub struct PreparedTensorGenerationOutput {
    encoded: Box<[u8]>,
    reader: PreparedNamedTensorBundleView,
    dimensions: Box<[u64]>,
    last: Range<usize>,
    digest: [usize; 32],
    resource: Range<usize>,
    element: TensorElement,
}
impl PreparedTensorGenerationOutput {
    pub fn prepare(
        name: &str,
        element: TensorElement,
        maximum_shape: &[u64],
        axes: &[TensorAxis],
    ) -> Result<Self, R> {
        if maximum_shape.is_empty()
            || maximum_shape.len() > crate::MAXIMUM_TENSOR_RANK
            || maximum_shape.contains(&0)
            || axes.len() != maximum_shape.len()
        {
            return Err(R::Template);
        }
        let items = maximum_shape
            .iter()
            .try_fold(1u64, |n, d| n.checked_mul(*d))
            .ok_or(R::Template)?;
        let reference = BoundedResourceRef {
            identity: ResourceSemanticIdentity::from_digest([1; 32]),
            content_profile: element.resource_profile().into(),
            access_class: data_access_class(),
            extent: ResourceExtent {
                bytes: items.checked_mul(element.byte_width()).ok_or(R::Template)?,
                items: Some(items),
            },
            lifetime: ResourceLifetime {
                version: ResourceVersionIdentity::from_digest([1; 32]),
                expires_at: None,
            },
        };
        let template = NamedTensorBundle::from_values(alloc::vec![NamedTensor {
            name: name.into(),
            value: TensorValue {
                element,
                dimensions: BoundedSequence::try_from_iter(maximum_shape.iter().copied())
                    .map_err(|_| R::Template)?,
                axes: BoundedSequence::try_from_iter(axes.iter().cloned())
                    .map_err(|_| R::Template)?,
                content_digest: reference.identity.digest(),
                backing: TensorBacking::Resource(reference),
            }
        }])
        .map_err(|_| R::Template)?;
        let encoded = template.encode().map_err(|_| R::Template)?;
        let reader = PreparedNamedTensorBundleView::prepare().map_err(|_| R::Template)?;
        let bundle = reader.read(&encoded).map_err(|_| R::Template)?;
        let TensorBackingView::Resource { encoded: bytes, .. } =
            &bundle.values().next().ok_or(R::Template)?.backing
        else {
            return Err(R::Template);
        };
        let start = offset(&encoded, bytes)?;
        let resource = start..start + bytes.len();
        let node = tensor_node(
            validate_canonical_structured_value(&encoded).map_err(|_| R::Template)?,
            0,
        )?;
        let digest = digest_offsets(&encoded, node)?;
        let width = node
            .record_field("dimensions")
            .map_err(|_| R::Template)?
            .ok_or(R::Template)?
            .collection_index((maximum_shape.len() - 1) as u16)
            .map_err(|_| R::Template)?
            .ok_or(R::Template)?
            .primitive_representation_bytes("value/u64")
            .map_err(|_| R::Template)?;
        if width.len() != 8 {
            return Err(R::Template);
        }
        let start = offset(&encoded, width)?;
        Ok(Self {
            encoded: encoded.into_boxed_slice(),
            reader,
            dimensions: maximum_shape.into(),
            last: start..start + 8,
            digest,
            resource,
            element,
        })
    }

    /// Derive only the bounded trailing dimension from sealed item custody.
    /// A partial row cannot be rounded down or padded into a valid tensor.
    pub fn write_extent(
        &mut self,
        candidate: &TensorGenerationCandidate<'_>,
    ) -> Result<NamedTensorBundleView<'_>, R> {
        let items = BoundedResourceRef::validate_encoded(candidate.encoded_reference())
            .map_err(|_| R::Encoding)?
            .extent
            .items
            .ok_or(R::MetadataMismatch)?;
        let last = self.dimensions.len() - 1;
        // Preparation checked every positive extent and the full product.
        let prefix = self.dimensions[..last].iter().product::<u64>();
        if !items.is_multiple_of(prefix) {
            return Err(R::MetadataMismatch);
        }
        let mut shape = [0; crate::MAXIMUM_TENSOR_RANK];
        shape[..last].copy_from_slice(&self.dimensions[..last]);
        shape[last] = items / prefix;
        self.write(candidate, &shape[..=last])
    }

    pub fn write(
        &mut self,
        candidate: &TensorGenerationCandidate<'_>,
        shape: &[u64],
    ) -> Result<NamedTensorBundleView<'_>, R> {
        let i = self.dimensions.len() - 1;
        if shape.len() != self.dimensions.len()
            || shape[..i] != self.dimensions[..i]
            || shape[i] == 0
            || shape[i] > self.dimensions[i]
        {
            return Err(R::MetadataMismatch);
        }
        let bytes = candidate.encoded_reference();
        let reference = BoundedResourceRef::validate_encoded(bytes).map_err(|_| R::Encoding)?;
        if bytes.len() != self.resource.len()
            || reference.content_profile != self.element.resource_profile()
        {
            return Err(R::MetadataMismatch);
        }
        self.encoded[self.last.clone()].copy_from_slice(&shape[i].to_le_bytes());
        self.encoded[self.resource.clone()].copy_from_slice(bytes);
        for (&position, byte) in self.digest.iter().zip(reference.identity.digest()) {
            self.encoded[position] = byte;
        }
        // Recheck item and byte extents against the complete runtime shape.
        self.reader
            .read(&self.encoded)
            .map_err(|_| R::InvalidTensor)
    }
}
