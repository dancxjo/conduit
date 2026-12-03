//! Existing finite native return framing, before any owning Face/Plan decode.
use conduit_std_host::secure_websocket::SecureWebSocketClientLine;
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::value::RawValue;
use sha2::{Digest, Sha256};

// These are the existing terminal/native return carrier profile, not enlarged
// semantic capacities. Root funds both fixed workspaces before construction.
pub(super) const MESSAGE: usize = 64 * 1024;
pub(super) const DOCUMENT: usize = 128 * 1024;
const CHUNKS: usize = 32;

pub(super) struct RawDocument {
    frame: Vec<u8>,
    document: Vec<u8>,
    length: usize,
}
impl RawDocument {
    pub(super) fn new() -> Self {
        Self {
            frame: vec![0; MESSAGE],
            document: vec![0; DOCUMENT],
            length: 0,
        }
    }
    pub(super) fn retain_span(&mut self, offset: usize, length: usize) -> Result<(), String> {
        let end = offset
            .checked_add(length)
            .filter(|end| *end <= self.length)
            .ok_or("native raw span differs")?;
        self.document.copy_within(offset..end, 0);
        self.length = length;
        Ok(())
    }
    pub(super) fn bytes(&self) -> &[u8] {
        &self.document[..self.length]
    }
    pub(super) fn receive(&mut self, line: &mut SecureWebSocketClientLine) -> Result<(), String> {
        self.receive_with(|frame| {
            line.receive_binary(frame)
                .map_err(|error| format!("native document:{error:?}"))
        })
    }
    fn receive_with(
        &mut self,
        mut receive: impl FnMut(&mut [u8]) -> Result<usize, String>,
    ) -> Result<(), String> {
        self.length = 0;
        let mut assembly =
            conduit_wire::BorrowedBoundedDocumentAssembly::new(&mut self.document, CHUNKS);
        for index in 0..CHUNKS {
            let length = receive(&mut self.frame)?;
            if length > self.frame.len() {
                return Err("native document frame pressure".into());
            }
            let frame = &self.frame[..length];
            if index == 0 && serde_json::from_slice::<&RawValue>(frame).is_ok() {
                drop(assembly);
                self.document[..length].copy_from_slice(frame);
                self.length = length;
                return Ok(());
            }
            if assembly
                .push(frame)
                .map_err(|error| format!("native document chunks:{error:?}"))?
            {
                let (bytes, digest) = assembly.completed().ok_or("native document incomplete")?;
                let actual: [u8; 32] = Sha256::digest(bytes).into();
                if &actual != digest {
                    return Err("native document digest differs".into());
                }
                self.length = bytes.len();
                return Ok(());
            }
        }
        Err("native document chunk pressure".into())
    }
    pub(super) fn control_bytes(
        &mut self,
        line: &mut SecureWebSocketClientLine,
    ) -> Result<&[u8], String> {
        let length = line
            .receive_binary(&mut self.frame)
            .map_err(|error| format!("native control:{error:?}"))?;
        Ok(&self.frame[..length])
    }
    pub(super) fn control<T: DeserializeOwned>(
        &mut self,
        line: &mut SecureWebSocketClientLine,
    ) -> Result<T, String> {
        let length = line
            .receive_binary(&mut self.frame)
            .map_err(|error| format!("native control:{error:?}"))?;
        serde_json::from_slice(&self.frame[..length])
            .map_err(|error| format!("native control:{error}"))
    }
}

pub(super) fn send(
    line: &mut SecureWebSocketClientLine,
    value: &impl Serialize,
) -> Result<(), String> {
    let bytes = bounded_json(value)?;
    if bytes.is_empty() || bytes.len() > MESSAGE {
        return Err("native control pressure".into());
    }
    line.send_binary(&bytes)
        .map_err(|error| format!("native send:{error:?}"))
}
pub(super) fn send_return(
    line: &mut SecureWebSocketClientLine,
    value: &impl Serialize,
) -> Result<(), String> {
    let bytes = bounded_json(value)?;
    if bytes.is_empty() || bytes.len() > MESSAGE {
        return Err("native return pressure".into());
    }
    let digest: [u8; 32] = Sha256::digest(&bytes).into();
    const PAYLOAD: usize = 8192 - 14 - 40;
    for (index, chunk) in bytes.chunks(PAYLOAD).enumerate() {
        let mut frame = Vec::with_capacity(40 + chunk.len());
        frame.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
        frame.extend_from_slice(&((index * PAYLOAD) as u32).to_le_bytes());
        frame.extend_from_slice(&digest);
        frame.extend_from_slice(chunk);
        line.send_binary(&frame)
            .map_err(|error| format!("native return:{error:?}"))?;
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawSnapshot<'a> {
    pub outcome: &'a str,
    pub schema: &'a str,
    #[serde(borrow)]
    pub face: &'a RawValue,
    pub interactions_admitted: bool,
    #[serde(borrow)]
    pub route: Option<&'a RawValue>,
}
#[derive(Deserialize)]
pub(super) struct RawRoute<'a> {
    #[serde(borrow)]
    pub planned_mask: &'a RawValue,
}
#[derive(Deserialize)]
pub(super) struct RawMask<'a> {
    #[serde(borrow)]
    pub plan: RawPlan<'a>,
}
#[derive(Deserialize)]
pub(super) struct RawPlan<'a> {
    pub encoding: &'a str,
    pub expanded_bytes: usize,
    pub zlib_hex: &'a str,
}

fn bounded_json(value: &impl Serialize) -> Result<Vec<u8>, String> {
    struct Bound(Vec<u8>);
    impl std::io::Write for Bound {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            if bytes.len() > MESSAGE.saturating_sub(self.0.len()) {
                return Err(std::io::Error::other("native control pressure"));
            }
            self.0.extend_from_slice(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = Bound(Vec::with_capacity(MESSAGE));
    serde_json::to_writer(&mut writer, value).map_err(|error| error.to_string())?;
    Ok(writer.0)
}

/// Compare the canonical sender spelling without constructing a returned Host ad.
pub(super) fn equals_serialized(bytes: &[u8], value: &impl Serialize) -> Result<bool, String> {
    struct Compare<'a> {
        bytes: &'a [u8],
        offset: usize,
        equal: bool,
    }
    impl std::io::Write for Compare<'_> {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            let end = self
                .offset
                .checked_add(bytes.len())
                .ok_or_else(|| std::io::Error::other("comparison pressure"))?;
            self.equal &= self.bytes.get(self.offset..end) == Some(bytes);
            self.offset = end;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut compare = Compare {
        bytes,
        offset: 0,
        equal: true,
    };
    serde_json::to_writer(&mut compare, value).map_err(|error| error.to_string())?;
    Ok(compare.equal && compare.offset == bytes.len())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chunk_integrity_and_raw_workspace_pressure_fail_without_partial_document() {
        let payload = br#"{"payload":true}"#;
        for valid in [false, true] {
            let digest = if valid {
                Sha256::digest(payload).into()
            } else {
                [0; 32]
            };
            let mut raw = RawDocument::new();
            let result = raw.receive_with(|frame| {
                conduit_wire::encode_bounded_document_chunk(frame, payload, 0, &digest)
                    .map(|(n, _)| n)
                    .map_err(|_| "encode".into())
            });
            assert_eq!(result.is_ok(), valid);
            if valid {
                assert_eq!(raw.bytes(), payload)
            } else {
                assert!(raw.bytes().is_empty())
            }
        }
        let mut raw = RawDocument::new();
        assert!(raw.receive_with(|_| Ok(MESSAGE + 1)).is_err());
        assert!(raw.bytes().is_empty());
    }
    #[test]
    fn chunk_turn_stops_at_exact_bound_without_publishing_partial_bytes() {
        let payload = [b'x'; CHUNKS + 1];
        let digest = Sha256::digest(payload).into();
        let mut raw = RawDocument::new();
        let mut offset = 0;
        let result = raw.receive_with(|frame| {
            let (length, next) = conduit_wire::encode_bounded_document_chunk(
                &mut frame[..45],
                &payload,
                offset,
                &digest,
            )
            .map_err(|_| "chunk".to_string())?;
            offset = next;
            Ok(length)
        });
        assert_eq!(
            result.err().as_deref(),
            Some("native document chunk pressure")
        );
        assert_eq!(offset, CHUNKS);
        assert!(raw.bytes().is_empty());
    }
    #[test]
    fn managed_serializer_refuses_before_growth_and_comparison_is_exact() {
        assert!(bounded_json(&"x".repeat(MESSAGE)).is_err());
        let bytes = bounded_json(&[1u8, 2, 3]).unwrap();
        assert_eq!(bytes, b"[1,2,3]");
        assert!(equals_serialized(&bytes, &[1u8, 2, 3]).unwrap());
        assert!(!equals_serialized(b"[1,2,3] ", &[1u8, 2, 3]).unwrap());
    }
    #[test]
    fn raw_envelope_borrows_rich_payload_without_decoding_it() {
        let bytes=br#"{"outcome":"snapshot","schema":"s","face":{"arbitrary":[1,2,3]},"interactions_admitted":false,"route":null}"#;
        let snapshot: RawSnapshot<'_> = serde_json::from_slice(bytes).unwrap();
        let face = snapshot.face;
        assert_eq!(face.get(), r#"{"arbitrary":[1,2,3]}"#);
        assert!(
            (bytes.as_ptr() as usize..bytes.as_ptr() as usize + bytes.len())
                .contains(&(face.get().as_ptr() as usize))
        );
    }
}
