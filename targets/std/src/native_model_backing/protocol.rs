//! Bounded preparation frames; execution uses fixed request/reply arrays.
use super::{BackingLedger, NativeBackingGrant, NativeBackingRefusal, NativeCpuProfile};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
pub const MAX_FRAME: usize = 8192;
const BOOTSTRAP_REVISION: u8 = 2;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct BootstrapHeader {
    revision: u8,
    profile: NativeCpuProfile,
    grant: NativeBackingGrant,
    graph_bytes: u32,
    graph_sha256: [u8; 32],
}

#[cfg(any(test, feature = "native-model-backing"))]
pub(super) struct Bootstrap {
    pub profile: NativeCpuProfile,
    pub grant: NativeBackingGrant,
    pub graph: Vec<u8>,
}

#[derive(Clone, Copy)]
pub(super) struct ModelImage {
    pub bytes: u32,
    pub sha256: [u8; 32],
}

impl ModelImage {
    fn validate(self) -> Result<(), NativeBackingRefusal> {
        if self.bytes == 0
            || self.bytes as usize > conduit_ai::onnx_metadata::MAXIMUM_INLINE_ONNX_BYTES
        {
            return Err(NativeBackingRefusal::Capacity);
        }
        Ok(())
    }

    pub(super) fn verify(self, graph: &[u8]) -> Result<(), NativeBackingRefusal> {
        self.validate()?;
        if graph.len() != self.bytes as usize || Sha256::digest(graph).as_slice() != self.sha256 {
            return Err(NativeBackingRefusal::IdentityMismatch);
        }
        Ok(())
    }
}

// Only the bounded control header is JSON. The supervisor borrows the admitted
// graph for transport and the worker allocates exactly the accepted extent.
pub(super) fn send_bootstrap(
    writer: &mut impl Write,
    profile: NativeCpuProfile,
    grant: NativeBackingGrant,
    image: ModelImage,
    graph: &[u8],
) -> Result<(), NativeBackingRefusal> {
    image.verify(graph)?;
    send(
        writer,
        &BootstrapHeader {
            revision: BOOTSTRAP_REVISION,
            profile,
            grant,
            graph_bytes: image.bytes,
            graph_sha256: image.sha256,
        },
    )?;
    writer
        .write_all(graph)
        .and_then(|()| writer.flush())
        .map_err(|_| NativeBackingRefusal::Io)
}

#[cfg(any(test, feature = "native-model-backing"))]
pub(super) fn receive_bootstrap(
    reader: &mut impl Read,
    expected: ModelImage,
) -> Result<Bootstrap, NativeBackingRefusal> {
    expected.validate()?;
    let header: BootstrapHeader = receive(reader)?;
    if header.revision != BOOTSTRAP_REVISION {
        return Err(NativeBackingRefusal::Protocol);
    }
    if header.graph_bytes != expected.bytes || header.graph_sha256 != expected.sha256 {
        return Err(NativeBackingRefusal::IdentityMismatch);
    }
    header.profile.validate()?;
    header.grant.validate()?;
    let length = expected.bytes as usize;
    let mut graph = Vec::new();
    graph
        .try_reserve_exact(length)
        .map_err(|_| NativeBackingRefusal::Capacity)?;
    graph.resize(length, 0);
    reader
        .read_exact(&mut graph)
        .map_err(|_| NativeBackingRefusal::Io)?;
    expected.verify(&graph)?;
    Ok(Bootstrap {
        profile: header.profile,
        grant: header.grant,
        graph,
    })
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub enum Prepared {
    Ready(Box<BackingLedger>),
    Refused(NativeBackingRefusal),
}
pub fn send<T: Serialize>(writer: &mut impl Write, value: &T) -> Result<(), NativeBackingRefusal> {
    let bytes = serde_json::to_vec(value).map_err(|_| NativeBackingRefusal::Protocol)?;
    if bytes.len() > MAX_FRAME {
        return Err(NativeBackingRefusal::Protocol);
    }
    writer
        .write_all(&(bytes.len() as u32).to_le_bytes())
        .and_then(|()| writer.write_all(&bytes))
        .and_then(|()| writer.flush())
        .map_err(|_| NativeBackingRefusal::Io)
}
pub fn receive<T: serde::de::DeserializeOwned>(
    reader: &mut impl Read,
) -> Result<T, NativeBackingRefusal> {
    let mut size = [0; 4];
    reader
        .read_exact(&mut size)
        .map_err(|_| NativeBackingRefusal::Io)?;
    let size = u32::from_le_bytes(size) as usize;
    if size > MAX_FRAME {
        return Err(NativeBackingRefusal::Protocol);
    }
    let mut bytes = vec![0; size];
    reader
        .read_exact(&mut bytes)
        .map_err(|_| NativeBackingRefusal::Io)?;
    serde_json::from_slice(&bytes).map_err(|_| NativeBackingRefusal::Protocol)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile() -> NativeCpuProfile {
        NativeCpuProfile {
            runtime_library: "/fixture/libonnxruntime.so".into(),
            runtime_sha256: super::super::profile::RUNTIME_SHA256,
            maximum_calls: 1,
        }
    }

    fn grant() -> NativeBackingGrant {
        NativeBackingGrant {
            maximum_private_bytes: 64 * 1024 * 1024,
            maximum_fixed_mapping_bytes: 128 * 1024 * 1024,
        }
    }

    #[test]
    fn model_body_is_independent_of_the_small_control_frame() {
        let graph = vec![42; MAX_FRAME * 2];
        let image = ModelImage {
            bytes: graph.len() as u32,
            sha256: Sha256::digest(&graph).into(),
        };
        let mut wire = Vec::new();
        send_bootstrap(&mut wire, profile(), grant(), image, &graph).unwrap();
        let header_bytes = u32::from_le_bytes(wire[..4].try_into().unwrap()) as usize;
        assert!(header_bytes <= MAX_FRAME);
        assert_eq!(&wire[4 + header_bytes..], graph);
        wire.push(0x69);
        let mut input = wire.as_slice();
        let received = receive_bootstrap(&mut input, image).unwrap();
        assert_eq!(received.graph, graph);
        assert_eq!(received.profile, profile());
        assert_eq!(received.grant, grant());
        assert_eq!(input, &[0x69]);
    }

    #[test]
    fn model_body_refuses_identity_mismatch_and_partial_transfer() {
        let graph = [42, 43];
        let image = ModelImage {
            bytes: 2,
            sha256: Sha256::digest(graph).into(),
        };
        let mut encoded = Vec::new();
        assert_eq!(
            send_bootstrap(&mut encoded, profile(), grant(), image, &[42, 44]),
            Err(NativeBackingRefusal::IdentityMismatch)
        );
        assert!(encoded.is_empty());
        send_bootstrap(&mut encoded, profile(), grant(), image, &graph).unwrap();
        let mut input = encoded.as_slice();
        assert_eq!(
            receive_bootstrap(&mut input, ModelImage { bytes: 1, ..image }).err(),
            Some(NativeBackingRefusal::IdentityMismatch)
        );
        assert_eq!(input, &graph);
        encoded.pop();
        assert_eq!(
            receive_bootstrap(&mut encoded.as_slice(), image).err(),
            Some(NativeBackingRefusal::Io)
        );
        encoded.push(44);
        assert_eq!(
            receive_bootstrap(&mut encoded.as_slice(), image).err(),
            Some(NativeBackingRefusal::IdentityMismatch)
        );
        let oversized = ModelImage {
            bytes: conduit_ai::onnx_metadata::MAXIMUM_INLINE_ONNX_BYTES as u32 + 1,
            ..image
        };
        assert_eq!(
            receive_bootstrap(&mut encoded.as_slice(), oversized).err(),
            Some(NativeBackingRefusal::Capacity)
        );
    }
}
