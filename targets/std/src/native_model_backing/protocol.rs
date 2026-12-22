//! Bounded bootstrap frames and single-request inference replies.
pub(super) mod reply;
pub(super) mod request;
use super::{BackingLedger, NativeBackingGrant, NativeBackingRefusal, NativeCpuProfile};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
/// Both peers must explicitly support unpadded bounded replies.
#[derive(Serialize, Deserialize)]
pub enum ReplyFormat {
    BoundedV1,
}
pub const MAX_FRAME: usize = 8192;
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Bootstrap {
    pub reply_format: ReplyFormat,
    pub profile: NativeCpuProfile,
    pub grant: NativeBackingGrant,
    pub graph_sha256: [u8; 32],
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

/// One bounded JSON control message followed by the borrowed raw model.
/// The caller holds one preparation deadline across both writes and the reply.
pub(super) fn send_bootstrap(
    writer: &mut impl Write,
    bootstrap: &Bootstrap,
    graph: &[u8],
) -> Result<(), NativeBackingRefusal> {
    send(writer, bootstrap)?;
    writer
        .write_all(graph)
        .and_then(|()| writer.flush())
        .map_err(|_| NativeBackingRefusal::Io)
}

/// Resolve the extent locally before reserving storage. Only the verified
/// contents, never the peer's digest claim alone, may reach the native loader.
pub(super) fn receive_graph(
    reader: &mut impl Read,
    digest: [u8; 32],
) -> Result<(super::Layout, Vec<u8>), NativeBackingRefusal> {
    let layout = super::Layout::for_digest(digest).ok_or(NativeBackingRefusal::IdentityMismatch)?;
    let graph = read_exact_graph(reader, layout.model_bytes(), digest)?;
    Ok((layout, graph))
}

pub(super) fn read_exact_graph(
    reader: &mut impl Read,
    extent: usize,
    digest: [u8; 32],
) -> Result<Vec<u8>, NativeBackingRefusal> {
    use sha2::{Digest, Sha256};
    let mut graph = Vec::new();
    graph
        .try_reserve_exact(extent)
        .map_err(|_| NativeBackingRefusal::Capacity)?;
    graph.resize(extent, 0);
    reader
        .read_exact(&mut graph)
        .map_err(|_| NativeBackingRefusal::Io)?;
    if <[u8; 32]>::from(Sha256::digest(&graph)) != digest {
        return Err(NativeBackingRefusal::IdentityMismatch);
    }
    Ok(graph)
}

#[cfg(test)]
mod bootstrap_tests;
