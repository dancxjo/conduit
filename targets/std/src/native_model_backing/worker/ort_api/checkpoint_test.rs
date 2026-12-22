//! Installed checkpoint proofs. No production graph admission.
use super::*;
use crate::native_model_backing::{profile::RUNTIME_SHA256, NativeCpuProfile};
use sha2::{Digest, Sha256};
use std::io::Read;

#[derive(Clone, Copy)]
enum Checkpoint {
    Exact,
    WrongLengthType,
    WrongScaleWidth,
    SwappedSymbols,
    UnresolvedTime,
}

impl Signature for Checkpoint {
    fn inputs(self) -> &'static [&'static CStr] {
        &[c"input", c"input_lengths", c"scales"]
    }
    fn outputs(self) -> &'static [&'static CStr] {
        &[c"output"]
    }
    fn port(self, output: bool, index: usize) -> (ONNXTensorElementDataType, &'static [Axis]) {
        use Axis::*;
        const INT64: ONNXTensorElementDataType =
            ONNXTensorElementDataType::ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64;
        const BATCH: Axis = Named(c"batch_size");
        const TIME: Axis = Named(c"time");
        const LAST: Axis = Named(c"Unsqueezeoutput_dim_3");
        match (output, index, self) {
            (false, 0, _) => (INT64, &[BATCH, Named(c"phonemes")]),
            (false, 1, Self::WrongLengthType) => (ELEMENT, &[BATCH]),
            (false, 1, _) => (INT64, &[BATCH]),
            (false, 2, Self::WrongScaleWidth) => (ELEMENT, &[Fixed(2)]),
            (false, 2, _) => (ELEMENT, &[Fixed(3)]),
            (true, 0, Self::UnresolvedTime) => (ELEMENT, &[BATCH, TIME, Fixed(1), LAST]),
            (true, 0, Self::SwappedSymbols) => (ELEMENT, &[BATCH, LAST, Fixed(1), TIME]),
            (true, 0, _) => (ELEMENT, &[BATCH, Fixed(1), Fixed(1), LAST]),
            _ => unreachable!(),
        }
    }
}

const SIZE: usize = 63_201_294;
const GRAPH: [u8; 32] = [
    171, 244, 194, 116, 134, 37, 100, 237, 100, 123, 160, 210, 196, 127, 142, 231, 201, 183, 23,
    210, 123, 218, 217, 33, 145, 0, 235, 49, 13, 180, 4, 122,
];
fn checkpoint(maximum_calls: u16) -> (NativeCpuProfile, Vec<u8>) {
    let mut graph = Vec::with_capacity(SIZE + 1);
    std::fs::File::open(std::env::var_os("CONDUIT_TEST_RYAN_GRAPH").unwrap())
        .unwrap()
        .take((SIZE + 1) as u64)
        .read_to_end(&mut graph)
        .unwrap();
    assert_eq!(graph.len(), SIZE);
    assert_eq!(<[u8; 32]>::from(Sha256::digest(&graph)), GRAPH);
    assert_eq!(
        Layout::identify(&graph),
        Err(NativeBackingRefusal::IdentityMismatch)
    );
    let profile = NativeCpuProfile {
        runtime_library: std::env::var("CONDUIT_ORT_LIBRARY").unwrap(),
        runtime_sha256: RUNTIME_SHA256,
        maximum_calls,
    };
    profile.validate().unwrap();
    (profile, graph)
}

#[test]
#[ignore = "requires explicit installed Ryan checkpoint and CPU ORT library"]
fn installed_checkpoint_checks_each_port_before_binding() {
    let (profile, graph) = checkpoint(1);
    // SAFETY: this isolated test retains the pinned graph and live runtime
    // for every inspection and never publishes or executes the session.
    unsafe {
        let (api, session) = super::super::open_cpu_session(&profile, &graph).unwrap();
        assert_eq!(verify_ports(api, session, Checkpoint::Exact), Ok(()));
        for wrong in [
            Checkpoint::WrongLengthType,
            Checkpoint::WrongScaleWidth,
            Checkpoint::SwappedSymbols,
            Checkpoint::UnresolvedTime,
        ] {
            assert_eq!(
                verify_ports(api, session, wrong),
                Err(NativeBackingRefusal::IdentityMismatch)
            );
        }
        (api.ReleaseSession)(session);
    }
}

#[path = "bounded_run_test.rs"]
mod bounded_run_test;
