//! Bounded fabrication metadata, never initialized Back or admission custody.
//! Provenance: 0cbdcc5426 offer_image.rs; serialization now fences expanded
//! bytes while writing, before compression or retaining a complete document.
use conduit_core::CapabilityOffer;
use std::io::{self, Write};
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilityOfferImageBounds {
    pub maximum_expanded_bytes: usize,
    pub maximum_image_bytes: usize,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityOfferImageError {
    Contract,
    Encoding,
    Bounds,
}
struct BoundedJson {
    bytes: Vec<u8>,
    maximum: usize,
    exceeded: bool,
}
impl Write for BoundedJson {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.maximum.saturating_sub(self.bytes.len()) {
            self.exceeded = true;
            return Err(io::ErrorKind::InvalidData.into());
        }
        self.bytes
            .try_reserve_exact(bytes.len())
            .map_err(|_| io::Error::from(io::ErrorKind::OutOfMemory))?;
        self.bytes.extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}
/// Encode the current complete descriptor once. Both bounds are artifact
/// ceilings, not parser/compressor workspace, allocator confinement or grants.
pub fn generate_capability_offer_image(
    offer: &CapabilityOffer,
    bounds: CapabilityOfferImageBounds,
) -> Result<Vec<u8>, CapabilityOfferImageError> {
    use CapabilityOfferImageError as E;
    if bounds.maximum_expanded_bytes == 0
        || bounds.maximum_image_bytes <= conduit_wire::DEFLATED_DOCUMENT_HEADER_BYTES
    {
        return Err(E::Bounds);
    }
    offer
        .validate_constructed_semantic_contract()
        .map_err(|_| E::Contract)?;
    offer.validate_state_retention().map_err(|_| E::Contract)?;
    let mut json = BoundedJson {
        bytes: Vec::new(),
        maximum: bounds.maximum_expanded_bytes.min(u32::MAX as usize),
        exceeded: false,
    };
    if serde_json::to_writer(&mut json, offer).is_err() {
        return Err(if json.exceeded {
            E::Bounds
        } else {
            E::Encoding
        });
    }
    let compressed = miniz_oxide::deflate::compress_to_vec_zlib(&json.bytes, 6);
    let document = conduit_wire::DeflatedDocument::from_parts(&compressed, json.bytes.len())
        .map_err(|_| E::Encoding)?;
    let length = conduit_wire::DEFLATED_DOCUMENT_HEADER_BYTES
        .checked_add(compressed.len())
        .ok_or(E::Bounds)?;
    if length > bounds.maximum_image_bytes {
        return Err(E::Bounds);
    }
    let mut image = vec![0; conduit_wire::DEFLATED_DOCUMENT_HEADER_BYTES];
    document.write_header(&mut image).map_err(|_| E::Encoding)?;
    image.extend_from_slice(&compressed);
    Ok(image)
}
#[cfg(test)]
#[path = "offer_image_tests.rs"]
mod tests;
