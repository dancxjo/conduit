//! Closed set of digest-pinned scalar port layouts. No layout comes from the wire.
use super::NativeBackingRefusal;
use conduit_data::TensorElement;
use sha2::{Digest, Sha256};
use std::ffi::CStr;

pub(crate) const MAX_PAYLOAD: usize = 16;
const MIXED_DIGEST: [u8; 32] = [
    75, 224, 165, 56, 208, 218, 67, 93, 119, 217, 96, 70, 95, 123, 146, 243, 112, 16, 13, 2, 80,
    109, 206, 135, 245, 94, 202, 148, 132, 124, 120, 139,
];
pub(crate) const MAX_PORTS: usize = 2;
const PAIR_DIGEST: [u8; 32] = [
    119, 205, 42, 187, 174, 18, 220, 46, 251, 165, 131, 80, 137, 161, 19, 240, 118, 178, 255, 35,
    102, 52, 45, 3, 216, 254, 118, 214, 30, 221, 243, 92,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    Scalar,
    Pair,
    Mixed,
}
impl Layout {
    pub(crate) fn identify(graph: &[u8]) -> Result<Self, NativeBackingRefusal> {
        if !Self::ALL
            .iter()
            .any(|layout| layout.model_bytes() == graph.len())
        {
            return Err(NativeBackingRefusal::IdentityMismatch);
        }
        let digest: [u8; 32] = Sha256::digest(graph).into();
        Self::ALL
            .into_iter()
            .find(|layout| {
                layout.model_bytes() == graph.len()
                    && digest
                        == match layout {
                            Self::Scalar => super::profile::MODEL_SHA256,
                            Self::Pair => PAIR_DIGEST,
                            Self::Mixed => MIXED_DIGEST,
                        }
            })
            .ok_or(NativeBackingRefusal::IdentityMismatch)
    }
    pub(crate) fn model_bytes(self) -> usize {
        match self {
            Self::Scalar => 77,
            Self::Pair => 115,
            Self::Mixed => 116,
        }
    }
    pub(super) fn backing_profile(self) -> &'static str {
        match self {
            Self::Scalar => super::profile::PROFILE,
            Self::Mixed => "std/linux-x86_64-glibc/ort-1.23.2-cpu-mixed-pair@1",
            Self::Pair => "std/linux-x86_64-glibc/ort-1.23.2-cpu-f32-pair-swap@1",
        }
    }
    pub(crate) fn names(self) -> &'static [&'static str] {
        match self {
            Self::Scalar => &["scalar"],
            Self::Pair | Self::Mixed => &["left", "right"],
        }
    }
    pub(crate) fn inputs(self) -> &'static [&'static CStr] {
        match self {
            Self::Scalar => &[c"x"],
            Self::Pair | Self::Mixed => &[c"a", c"b"],
        }
    }
    pub(crate) fn outputs(self) -> &'static [&'static CStr] {
        match self {
            Self::Scalar => &[c"y"],
            Self::Pair | Self::Mixed => &[c"c", c"d"],
        }
    }
    pub(crate) fn count(self) -> usize {
        self.names().len()
    }
    pub(super) const ALL: [Self; 3] = [Self::Scalar, Self::Pair, Self::Mixed];
    pub(crate) fn elements(self) -> &'static [TensorElement] {
        use TensorElement::*;
        match self {
            Self::Scalar => &[F32],
            Self::Pair => &[F32, F32],
            Self::Mixed => &[I64, F32],
        }
    }
    pub(crate) fn range(self, index: usize) -> std::ops::Range<usize> {
        let start: usize = self.elements()[..index]
            .iter()
            .map(|e| e.byte_width() as usize)
            .sum();
        start..start + self.elements()[index].byte_width() as usize
    }
    pub(crate) fn bytes(self) -> usize {
        self.range(self.count() - 1).end
    }
    pub(super) fn source_index(self, output: usize) -> usize {
        match self {
            Self::Scalar | Self::Mixed => output,
            Self::Pair => 1 - output,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_graph_selects_layout_without_trusting_the_extent() {
        let mut graph = *include_bytes!("../../tests/fixtures/model-pair-f32.onnx");
        assert_eq!(Layout::identify(&graph), Ok(Layout::Pair));
        graph[0] ^= 1;
        assert_eq!(
            Layout::identify(&graph),
            Err(NativeBackingRefusal::IdentityMismatch)
        );
        assert_eq!(
            Layout::identify(&graph[..77]),
            Err(NativeBackingRefusal::IdentityMismatch)
        );
    }
}
