//! Closed set of digest-pinned port layouts. No layout comes from the wire.
use super::NativeBackingRefusal;
use conduit_data::TensorElement;
use sha2::{Digest, Sha256};
use std::ffi::CStr;

pub(crate) const MAX_PAYLOAD: usize = 16;
pub(super) const MAX_WIRE: usize = MAX_PAYLOAD + 1;
const SEQUENCE_DIGEST: [u8; 32] = [
    28, 124, 97, 154, 237, 101, 232, 189, 13, 82, 144, 139, 162, 221, 120, 232, 134, 0, 143, 56,
    224, 91, 2, 14, 247, 228, 193, 0, 85, 75, 22, 97,
];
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
    Window,
    Scalar,
    Expand,
    Pair,
    Duplicate,
    Mixed,
    Sequence,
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
        Self::for_digest(digest)
            .filter(|layout| layout.model_bytes() == graph.len())
            .ok_or(NativeBackingRefusal::IdentityMismatch)
    }
    pub(super) fn for_digest(digest: [u8; 32]) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|layout| layout.graph_digest() == digest)
    }
    pub(super) fn graph_digest(self) -> [u8; 32] {
        match self {
            Self::Window => [
                64, 38, 194, 95, 50, 137, 70, 87, 129, 18, 54, 89, 232, 1, 60, 83, 225, 222, 29,
                106, 151, 186, 65, 199, 18, 230, 136, 72, 118, 140, 113, 14,
            ],
            Self::Scalar => super::profile::MODEL_SHA256,
            Self::Expand => [
                235, 54, 139, 79, 35, 96, 125, 166, 76, 181, 194, 170, 83, 193, 0, 115, 168, 134,
                67, 135, 127, 220, 193, 165, 110, 122, 194, 105, 99, 41, 71, 193,
            ],
            Self::Duplicate => [
                212, 34, 41, 123, 211, 212, 238, 77, 30, 131, 191, 30, 207, 236, 170, 58, 255, 116,
                192, 40, 83, 170, 174, 58, 228, 12, 193, 132, 216, 40, 109, 8,
            ],
            Self::Pair => PAIR_DIGEST,
            Self::Mixed => MIXED_DIGEST,
            Self::Sequence => SEQUENCE_DIGEST,
        }
    }
    pub(crate) fn model_bytes(self) -> usize {
        match self {
            Self::Window => 3_273_561,
            Self::Scalar => 77,
            Self::Expand => 101,
            Self::Duplicate => 102,
            Self::Pair => 115,
            Self::Mixed => 116,
            Self::Sequence => 94,
        }
    }
    pub(super) fn backing_profile(self) -> &'static str {
        match self {
            Self::Window => "std/linux-x86_64-glibc/ort-1.23.2-cpu-window-f32@1",
            Self::Scalar => super::profile::PROFILE,
            Self::Expand => "std/linux-x86_64-glibc/ort-1.23.2-cpu-expand-f32@1",
            Self::Sequence => "std/linux-x86_64-glibc/ort-1.23.2-cpu-bounded-i64@1",
            Self::Mixed => "std/linux-x86_64-glibc/ort-1.23.2-cpu-mixed-pair@1",
            Self::Duplicate => "std/linux-x86_64-glibc/ort-1.23.2-cpu-f32-duplicate@1",
            Self::Pair => "std/linux-x86_64-glibc/ort-1.23.2-cpu-f32-pair-swap@1",
        }
    }
    pub(crate) fn names(self) -> &'static [&'static str] {
        match self {
            Self::Window => &["window"],
            Self::Duplicate | Self::Scalar | Self::Expand => &["scalar"],
            Self::Sequence => &["input"],
            Self::Pair | Self::Mixed => &["left", "right"],
        }
    }
    pub(crate) fn inputs(self) -> &'static [&'static CStr] {
        match self {
            Self::Window => &[c"audio"],
            Self::Scalar | Self::Expand | Self::Sequence => &[c"x"],
            Self::Duplicate => &[c"a"],
            Self::Pair | Self::Mixed => &[c"a", c"b"],
        }
    }
    pub(crate) fn outputs(self) -> &'static [&'static CStr] {
        match self {
            Self::Window => &[c"se"],
            Self::Scalar | Self::Expand | Self::Sequence => &[c"y"],
            Self::Duplicate | Self::Pair | Self::Mixed => &[c"c", c"d"],
        }
    }
    pub(crate) fn count(self) -> usize {
        self.names().len()
    }
    pub(super) const ALL: [Self; 7] = [
        Self::Window,
        Self::Duplicate,
        Self::Expand,
        Self::Scalar,
        Self::Pair,
        Self::Mixed,
        Self::Sequence,
    ];
    pub(crate) fn elements(self) -> &'static [TensorElement] {
        use TensorElement::*;
        match self {
            Self::Window => &[F32],
            Self::Duplicate | Self::Scalar | Self::Expand => &[F32],
            Self::Pair => &[F32, F32],
            Self::Mixed => &[I64, F32],
            Self::Sequence => &[I64],
        }
    }
    pub(crate) fn widths(self) -> &'static [usize] {
        match self {
            Self::Window => &[16_000],
            Self::Sequence => &[1, 2],
            _ => &[1],
        }
    }
    pub(crate) const EXPANDED: usize = 29_696;
    pub(crate) fn output_width(self, width: usize) -> usize {
        if self == Self::Window {
            256
        } else if self == Self::Expand {
            Self::EXPANDED
        } else {
            width
        }
    }
    pub(crate) fn output_bytes(self) -> usize {
        self.output_payload_bytes(self.output_width(*self.widths().last().unwrap()))
    }
    pub(super) fn reply_bytes(self) -> usize {
        self.output_bytes() + if self == Self::Sequence { 4 } else { 0 }
    }
    pub(crate) fn output_rank(self) -> usize {
        if self == Self::Window {
            2
        } else {
            usize::from(matches!(self, Self::Expand | Self::Sequence))
        }
    }
    pub(crate) fn rank(self) -> usize {
        if self == Self::Window {
            2
        } else {
            usize::from(self == Self::Sequence)
        }
    }
    pub(crate) fn range(self, index: usize) -> std::ops::Range<usize> {
        self.active_range(index, *self.widths().last().unwrap())
    }
    pub(crate) fn active_range(self, index: usize, width: usize) -> std::ops::Range<usize> {
        Self::port_range(self.elements(), index, width)
    }
    pub(crate) fn output_names(self) -> &'static [&'static str] {
        match self {
            Self::Window => &["features"],
            Self::Duplicate => &["left", "right"],
            _ => self.names(),
        }
    }
    pub(crate) fn output_elements(self) -> &'static [TensorElement] {
        match self {
            Self::Duplicate => &[TensorElement::F32; 2],
            _ => self.elements(),
        }
    }
    pub(crate) fn output_range(self, index: usize, width: usize) -> std::ops::Range<usize> {
        Self::port_range(self.output_elements(), index, width)
    }
    pub(crate) fn output_payload_bytes(self, width: usize) -> usize {
        self.output_range(self.outputs().len() - 1, width).end
    }
    fn port_range(
        elements: &[TensorElement],
        index: usize,
        width: usize,
    ) -> std::ops::Range<usize> {
        let start: usize = elements[..index]
            .iter()
            .map(|e| width * e.byte_width() as usize)
            .sum();
        start..start + width * elements[index].byte_width() as usize
    }
    pub(crate) fn bytes(self) -> usize {
        self.range(self.count() - 1).end
    }
    pub(super) fn wire_bytes(self) -> usize {
        self.bytes() + usize::from(self == Self::Sequence)
    }
    pub(crate) fn payload_bytes(self, width: usize) -> usize {
        self.active_range(self.count() - 1, width).end
    }
    pub(super) fn width_for(self, bytes: usize) -> Result<usize, NativeBackingRefusal> {
        self.widths()
            .iter()
            .copied()
            .find(|&width| self.payload_bytes(width) == bytes)
            .ok_or(NativeBackingRefusal::InvalidInput)
    }
    // Fixed-size envelopes keep allocation and read bounds independent of the peer.
    // Only a prepared width may select a shorter prefix. Padding must be zero.
    #[cfg(test)]
    pub(super) fn pack(self, payload: &[u8], frame: &mut [u8]) -> Result<(), NativeBackingRefusal> {
        self.pack_parts(&[payload], frame)
    }

    /// The adapter has checked every named port. Copy its borrowed bytes
    /// directly into the prepared envelope without a payload-sized temporary.
    pub(super) fn pack_parts(
        self,
        parts: &[&[u8]],
        frame: &mut [u8],
    ) -> Result<(), NativeBackingRefusal> {
        if frame.len() != self.wire_bytes() {
            return Err(NativeBackingRefusal::Protocol);
        }
        if parts.len() != self.inputs().len() {
            return Err(NativeBackingRefusal::InvalidInput);
        }
        // Aggregate bytes do not establish the boundary between typed ports.
        // Select one specialization for the whole request before any writes.
        let width = self
            .widths()
            .iter()
            .copied()
            .find(|&width| {
                parts
                    .iter()
                    .enumerate()
                    .all(|(index, part)| part.len() == self.active_range(index, width).len())
            })
            .ok_or(NativeBackingRefusal::InvalidInput)?;
        for (index, part) in parts.iter().enumerate() {
            frame[self.active_range(index, width)].copy_from_slice(part);
        }
        let trailer = &mut frame[self.payload_bytes(width)..];
        trailer.fill(0);
        if self == Self::Sequence {
            *trailer.last_mut().ok_or(NativeBackingRefusal::Protocol)? = width as u8;
        }
        Ok(())
    }
    pub(super) fn unpack(self, frame: &[u8]) -> Result<&[u8], NativeBackingRefusal> {
        if frame.len() != self.wire_bytes() {
            return Err(NativeBackingRefusal::Protocol);
        }
        let width = if self == Self::Sequence {
            usize::from(frame[self.bytes()])
        } else {
            self.widths()[0]
        };
        if !self.widths().contains(&width) {
            return Err(NativeBackingRefusal::InvalidInput);
        }
        let n = self.payload_bytes(width);
        if frame[n..self.bytes()].iter().any(|&b| b != 0) {
            return Err(NativeBackingRefusal::Protocol);
        }
        if self == Self::Window && !finite_f32(&frame[..n]) {
            return Err(NativeBackingRefusal::InvalidInput);
        }
        Ok(&frame[..n])
    }
    pub(super) fn valid_output(self, bytes: &[u8]) -> bool {
        bytes.len() == self.output_bytes() && finite_f32(bytes)
    }
    pub(super) fn source_index(self, output: usize) -> usize {
        match self {
            Self::Window => output,
            Self::Scalar | Self::Expand | Self::Mixed | Self::Sequence => output,
            Self::Duplicate => 0,
            Self::Pair => 1 - output,
        }
    }
}

fn finite_f32(bytes: &[u8]) -> bool {
    let (values, tail) = bytes.as_chunks::<4>();
    tail.is_empty() && values.iter().all(|v| f32::from_le_bytes(*v).is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn window_frame_uses_full_selected_width_and_refuses_nonfinite_tail() {
        let layout = Layout::Window;
        let mut frame = vec![0; layout.wire_bytes()];
        assert_eq!(layout.unpack(&frame).unwrap().len(), 64000);
        frame[63996..].copy_from_slice(&f32::NAN.to_le_bytes());
        assert_eq!(
            layout.unpack(&frame),
            Err(NativeBackingRefusal::InvalidInput)
        );
        assert!(!layout.valid_output(&frame[64000 - 1024..]));
        assert!(!layout.valid_output(&frame[..1020]));
        assert!(layout.valid_output(&frame[..1024]));
    }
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
