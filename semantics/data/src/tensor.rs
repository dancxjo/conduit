//! Provider-neutral, exact, bounded n-dimensional numeric information.

use conduit_core::semantic_digest;

use crate::{
    TensorBacking, TensorElement, TensorRefusal, TensorResourceIdentity, TensorSummary, TensorValue,
};

pub const TENSOR_INFO_ID: &str = "data/tensor@1";
pub const TENSOR_ENCODING_VERSION: u8 = 1;
pub const MAXIMUM_TENSOR_RANK: usize = 8;
pub const MAXIMUM_TENSOR_AXIS_IDENTITY_BYTES: usize = 64;
pub const MAXIMUM_INLINE_TENSOR_BYTES: usize = 64 * 1024;
pub const MAXIMUM_TENSOR_BYTES: u64 = 1_u64 << 50;

impl TensorElement {
    pub const fn byte_width(self) -> u64 {
        match self {
            Self::I8 | Self::U8 => 1,
            Self::I16 | Self::U16 => 2,
            Self::I24 => 3,
            Self::I32 | Self::U32 | Self::F32 => 4,
            Self::I64 | Self::U64 | Self::F64 => 8,
        }
    }

    pub const fn semantic_id(self) -> &'static str {
        match self {
            Self::I8 => "number/i8",
            Self::U8 => "number/u8",
            Self::I16 => "number/i16-le",
            Self::I24 => "number/i24-le",
            Self::U16 => "number/u16-le",
            Self::I32 => "number/i32-le",
            Self::U32 => "number/u32-le",
            Self::I64 => "number/i64-le",
            Self::U64 => "number/u64-le",
            Self::F32 => "number/ieee754-f32-le",
            Self::F64 => "number/ieee754-f64-le",
        }
    }
}

impl TensorValue {
    pub fn validate(&self) -> Result<(), TensorRefusal> {
        let bytes = self.byte_count()?;
        if self.axes.len() != self.dimensions.len() {
            return Err(TensorRefusal::AxisCountMismatch);
        }
        for axis in &self.axes {
            validate_axis_identity(axis.identity.as_deref())?;
        }
        match &self.backing {
            TensorBacking::Inline(payload) => {
                if payload.as_slice().len() > MAXIMUM_INLINE_TENSOR_BYTES {
                    return Err(TensorRefusal::InlinePayloadTooLarge);
                }
                if u64::try_from(payload.as_slice().len()).ok() != Some(bytes) {
                    return Err(TensorRefusal::PayloadLengthMismatch);
                }
                if tensor_content_digest(payload.as_slice()) != self.content_digest {
                    return Err(TensorRefusal::ContentIdentityMismatch);
                }
            }
            TensorBacking::Resource(reference) => {
                reference
                    .validate()
                    .map_err(|_| TensorRefusal::InvalidResource)?;
                if reference.content_profile.as_str() != self.resource_profile() {
                    return Err(TensorRefusal::ResourceProfileMismatch);
                }
                if reference.extent.bytes != bytes
                    || reference.extent.items != Some(self.element_count()?)
                {
                    return Err(TensorRefusal::ResourceExtentMismatch);
                }
                if reference.identity.digest() != self.content_digest {
                    return Err(TensorRefusal::ContentIdentityMismatch);
                }
            }
        }
        Ok(())
    }

    pub fn element_count(&self) -> Result<u64, TensorRefusal> {
        if self.dimensions.len() > MAXIMUM_TENSOR_RANK {
            return Err(TensorRefusal::RankOutOfBounds);
        }
        // The empty product is one element: an exact scalar has no axes.
        self.dimensions.iter().try_fold(1_u64, |count, dimension| {
            if *dimension == 0 {
                return Err(TensorRefusal::ZeroDimension);
            }
            count
                .checked_mul(*dimension)
                .ok_or(TensorRefusal::ShapeOverflow)
        })
    }

    pub fn byte_count(&self) -> Result<u64, TensorRefusal> {
        let bytes = self
            .element_count()?
            .checked_mul(self.element.byte_width())
            .ok_or(TensorRefusal::ShapeOverflow)?;
        if bytes > MAXIMUM_TENSOR_BYTES {
            Err(TensorRefusal::ByteBoundExceeded)
        } else {
            Ok(bytes)
        }
    }

    pub fn resource_profile(&self) -> &'static str {
        self.element.resource_profile()
    }

    pub fn summary(&self) -> Result<TensorSummary, TensorRefusal> {
        self.validate()?;
        Ok(TensorSummary {
            element: self.element,
            dimensions: self.dimensions.clone(),
            axes: self.axes.clone(),
            elements: self.element_count()?,
            bytes: self.byte_count()?,
            resource_identity: match &self.backing {
                TensorBacking::Inline(_) => None,
                TensorBacking::Resource(reference) => Some(
                    TensorResourceIdentity::new(reference.identity.digest())
                        .expect("a resource identity is exactly 32 bytes"),
                ),
            },
        })
    }
}

pub(crate) const TENSOR_CONTENT_DOMAIN: &str = "data/tensor-content@1";

pub fn tensor_content_digest(payload: &[u8]) -> [u8; 32] {
    semantic_digest(TENSOR_CONTENT_DOMAIN, payload)
}

pub(crate) fn validate_axis_identity(identity: Option<&str>) -> Result<(), TensorRefusal> {
    if identity
        .is_some_and(|value| value.is_empty() || value.len() > MAXIMUM_TENSOR_AXIS_IDENTITY_BYTES)
    {
        Err(TensorRefusal::AxisIdentityInvalid)
    } else {
        Ok(())
    }
}

impl TensorElement {
    pub fn resource_profile(self) -> &'static str {
        match self {
            TensorElement::I8 => "tensor/elements-i8@1",
            TensorElement::U8 => "tensor/elements-u8@1",
            TensorElement::I16 => "tensor/elements-i16-le@1",
            TensorElement::I24 => "tensor/elements-i24-le@1",
            TensorElement::U16 => "tensor/elements-u16-le@1",
            TensorElement::I32 => "tensor/elements-i32-le@1",
            TensorElement::U32 => "tensor/elements-u32-le@1",
            TensorElement::I64 => "tensor/elements-i64-le@1",
            TensorElement::U64 => "tensor/elements-u64-le@1",
            TensorElement::F32 => "tensor/elements-ieee754-f32-le@1",
            TensorElement::F64 => "tensor/elements-ieee754-f64-le@1",
        }
    }
}
