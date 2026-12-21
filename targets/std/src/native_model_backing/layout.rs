//! Closed set of digest-pinned scalar F32 port layouts. No layout comes from the wire.
use super::NativeBackingRefusal;
use sha2::{Digest, Sha256};
use std::ffi::CStr;

pub(crate) const MAX_PORTS: usize = 2;
const PAIR_DIGEST: [u8; 32] = [
    119, 205, 42, 187, 174, 18, 220, 46, 251, 165, 131, 80, 137, 161, 19, 240, 118, 178, 255, 35,
    102, 52, 45, 3, 216, 254, 118, 214, 30, 221, 243, 92,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Layout {
    Scalar,
    Pair,
}
impl Layout {
    pub(crate) fn identify(graph: &[u8]) -> Result<Self, NativeBackingRefusal> {
        let layout = [Self::Scalar, Self::Pair]
            .into_iter()
            .find(|layout| layout.model_bytes() == graph.len())
            .ok_or(NativeBackingRefusal::IdentityMismatch)?;
        let expected = match layout {
            Self::Scalar => super::profile::MODEL_SHA256,
            Self::Pair => PAIR_DIGEST,
        };
        if Sha256::digest(graph).as_slice() != expected {
            return Err(NativeBackingRefusal::IdentityMismatch);
        }
        Ok(layout)
    }
    pub(crate) fn model_bytes(self) -> usize {
        match self {
            Self::Scalar => 77,
            Self::Pair => 115,
        }
    }
    pub(super) fn backing_profile(self) -> &'static str {
        match self {
            Self::Scalar => super::profile::PROFILE,
            Self::Pair => "std/linux-x86_64-glibc/ort-1.23.2-cpu-f32-pair-swap@1",
        }
    }
    pub(crate) fn names(self) -> &'static [&'static str] {
        match self {
            Self::Scalar => &["scalar"],
            Self::Pair => &["left", "right"],
        }
    }
    pub(crate) fn inputs(self) -> &'static [&'static CStr] {
        match self {
            Self::Scalar => &[c"x"],
            Self::Pair => &[c"a", c"b"],
        }
    }
    pub(crate) fn outputs(self) -> &'static [&'static CStr] {
        match self {
            Self::Scalar => &[c"y"],
            Self::Pair => &[c"c", c"d"],
        }
    }
    pub(crate) fn count(self) -> usize {
        self.names().len()
    }
    pub(crate) fn bytes(self) -> usize {
        self.count() * 4
    }
    pub(super) fn source_index(self, output: usize) -> usize {
        match self {
            Self::Scalar => output,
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
