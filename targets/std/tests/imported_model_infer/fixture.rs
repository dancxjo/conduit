//! Existing Add/Sub fixture without an initializer.
use super::common;
use conduit_ai::{imported_onnx::ImportedOnnxResource, ModelSignature};
use sha2::{Digest, Sha256};
#[path = "add_sub.rs"]
mod add_sub;
pub use add_sub::prepare;
#[allow(unused_imports)]
pub(crate) use add_sub::profile;

pub fn imported(
    signature: ModelSignature,
    swapped: bool,
    reverse_binding: bool,
) -> ImportedOnnxResource {
    let bytes = add_sub::graph(swapped, &[]);
    let digest = Sha256::digest(&bytes).into();
    add_sub::bind(signature, bytes, digest, reverse_binding)
}
