//! Decode the bounded model envelope and verify canonical bytes without a second buffer.
use conduit_ai::{ModelDerivedResult, ModelTextRefusal, MAXIMUM_MODEL_RESULT_ENVELOPE_BYTES};
use std::io::{self, Write};

const MAXIMUM_NESTING: usize = 16;

// The input limit bounds every producer in the qualified serde_json slice
// decoder: one shared doubling scratch Vec, a doubling payload Vec, and the
// decoded owned strings. Diagnostic formatting can escape and copy the input
// fragment; reserve the worst case alongside the successful decoder storage.
pub(super) const fn backing_bytes() -> usize {
    const ENVELOPE: usize = MAXIMUM_MODEL_RESULT_ENVELOPE_BYTES as usize;
    const SCRATCH_GROWTH: usize = 4 * ENVELOPE;
    const PAYLOAD_GROWTH: usize = 4 * ENVELOPE;
    const OWNED_STRINGS: usize = ENVELOPE;
    // A diagnostic's printable escaping uses at most six bytes per
    // source byte. Account for every request of its doubling buffer.
    const DIAGNOSTIC: usize = 24 * ENVELOPE + 4096;
    SCRATCH_GROWTH + PAYLOAD_GROWTH + OWNED_STRINGS + DIAGNOSTIC
}

pub(super) fn project(input: &[u8]) -> Result<Option<Vec<u8>>, ModelTextRefusal> {
    if input.len() > MAXIMUM_MODEL_RESULT_ENVELOPE_BYTES as usize {
        return Err(ModelTextRefusal::EnvelopeBoundExceeded);
    }
    if !bounded_nesting(input) {
        return Err(ModelTextRefusal::MalformedEnvelope);
    }
    let decoded: ModelDerivedResult =
        serde_json::from_slice(input).map_err(|_| ModelTextRefusal::MalformedEnvelope)?;
    let mut compare = CanonicalComparison {
        remaining: input,
        matches: true,
    };
    serde_json::to_writer(&mut compare, &decoded)
        .map_err(|_| ModelTextRefusal::MalformedEnvelope)?;
    if !compare.matches || !compare.remaining.is_empty() {
        return Err(ModelTextRefusal::NonCanonicalEnvelope);
    }
    conduit_ai::project_decoded_generation_flow(decoded)
}

fn bounded_nesting(input: &[u8]) -> bool {
    let mut depth = 0;
    let mut quoted = false;
    let mut escaped = false;
    for &byte in input {
        if quoted {
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted = false;
            }
        } else {
            match byte {
                b'"' => quoted = true,
                b'[' | b'{' if depth == MAXIMUM_NESTING => return false,
                b'[' | b'{' => depth += 1,
                b']' | b'}' if depth == 0 => return false,
                b']' | b'}' => depth -= 1,
                _ => {}
            }
        }
    }
    depth == 0 && !quoted
}

struct CanonicalComparison<'a> {
    remaining: &'a [u8],
    matches: bool,
}

impl Write for CanonicalComparison<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if self.matches {
            if let Some(rest) = self.remaining.strip_prefix(bytes) {
                self.remaining = rest;
            } else {
                self.matches = false;
            }
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_ai::{
        LlmDeterminismProfile, ModelResultDisposition, ModelResultProvenance, ModelWorkAccounting,
        GENERATED_RESULT_VALUE_KIND,
    };

    fn envelope(
        payload: Vec<u8>,
        disposition: ModelResultDisposition,
        identity: String,
    ) -> Vec<u8> {
        serde_json::to_vec(&ModelDerivedResult {
            provenance: ModelResultProvenance::ModelDerived,
            payload_kind: GENERATED_RESULT_VALUE_KIND.into(),
            implementation_identity: identity,
            request_identity: "test/request".into(),
            run_identity: "test/run".into(),
            confidence: None,
            disposition,
            determinism: LlmDeterminismProfile::ProviderNondeterministic,
            accounting: ModelWorkAccounting {
                input_bytes: 8,
                context_items: 1,
                output_bytes: payload.len() as u64,
                work_units: 19,
                history_items: 0,
            },
            payload,
        })
        .unwrap()
    }

    #[test]
    fn reply_projection_preserves_canonical_semantics_and_fits_its_charge() {
        let near_max = MAXIMUM_MODEL_RESULT_ENVELOPE_BYTES as usize - 1024;
        let canonical = envelope(
            b"ready".to_vec(),
            ModelResultDisposition::Produced,
            "x".repeat(near_max),
        );
        let escaped = envelope(
            b"steady".to_vec(),
            ModelResultDisposition::Produced,
            "x\\\"".repeat(near_max / 5),
        );
        let lost = envelope(
            Vec::new(),
            ModelResultDisposition::ProviderLost,
            "test/model".into(),
        );
        let malformed = format!(r#"{{"provenance":"{}"}}"#, "\u{80}".repeat(near_max / 2));
        let mut noncanonical = canonical.clone();
        noncanonical.push(b' ');
        let nested = format!("{}0{}", "[".repeat(1000), "]".repeat(1000));
        for wire in [
            canonical.as_slice(),
            escaped.as_slice(),
            lost.as_slice(),
            noncanonical.as_slice(),
            malformed.as_bytes(),
            nested.as_bytes(),
        ] {
            let expected = conduit_ai::project_generated_flow_text(wire);
            let probe = crate::allocation_probe::begin();
            let actual = project(wire);
            let requested = probe.finish_bytes();
            assert_eq!(actual, expected);
            assert!(requested <= backing_bytes(), "{requested} bytes");
        }
    }
}
