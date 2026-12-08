//! Bounded JSON decoding for the prepared Ollama completion worker.
use super::{protocol::GenerateResponse, LocalModelAdapterTerminal};
use serde::Deserialize;
use serde_json::value::RawValue;

const MAXIMUM_NESTING: usize = 128;
const MAXIMUM_FIELD_NAME_BYTES: usize = 128;
const MAXIMUM_REASON_BYTES: usize = 64;
// Serde's bounded field names and scalar fragments leave only small diagnostics.
const DIAGNOSTIC_ALLOWANCE: usize = 2048;

#[cfg(target_os = "linux")]
pub(super) fn decoding_backing_bytes(output_bytes: usize) -> Option<usize> {
    // The slice decoder reuses a Vec for field keys and skipped container
    // frames. Four times the used length covers all doubling requests.
    let envelope = MAXIMUM_NESTING
        .max(MAXIMUM_FIELD_NAME_BYTES)
        .checked_mul(4)?;
    // Each string may have its own unescape Vec and then an owned String.
    let strings = output_bytes
        .checked_add(MAXIMUM_REASON_BYTES)?
        .checked_mul(6)?
        .checked_add(4)?
        .checked_mul(5)?;
    envelope
        .checked_add(strings)?
        .checked_add(DIAGNOSTIC_ALLOWANCE)
}

fn bounded_envelope(bytes: &[u8]) -> bool {
    if bytes
        .iter()
        .copied()
        .find(|byte| !byte.is_ascii_whitespace())
        != Some(b'{')
    {
        return false;
    }
    let mut depth = 0usize;
    let mut quoted_at = None;
    let mut escaped = false;
    let mut expect_field = true;
    for (index, &byte) in bytes.iter().enumerate() {
        if let Some((start, is_field)) = quoted_at {
            if is_field && index - start >= MAXIMUM_FIELD_NAME_BYTES && (escaped || byte != b'"') {
                return false;
            }
            if escaped {
                escaped = false;
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                quoted_at = None;
            }
        } else {
            match byte {
                b'"' => {
                    let is_field = depth == 1 && expect_field;
                    quoted_at = Some((index + 1, is_field));
                    if is_field {
                        expect_field = false;
                    }
                }
                b',' if depth == 1 => expect_field = true,
                b'{' | b'[' if depth == MAXIMUM_NESTING => return false,
                b'{' | b'[' => depth += 1,
                b'}' | b']' if depth == 0 => return false,
                b'}' | b']' => depth -= 1,
                _ => {}
            }
        }
    }
    depth == 0 && quoted_at.is_none()
}

#[derive(Deserialize)]
struct PreparedGenerateResponse<'a> {
    #[serde(borrow)]
    response: &'a RawValue,
    #[serde(default, borrow)]
    done: Option<&'a RawValue>,
    #[serde(default, borrow, deserialize_with = "present_raw_reason")]
    done_reason: Option<&'a RawValue>,
    #[serde(default, borrow)]
    prompt_eval_count: Option<&'a RawValue>,
    #[serde(default, borrow)]
    eval_count: Option<&'a RawValue>,
}

fn present_raw_reason<'de, D: serde::Deserializer<'de>>(
    decoder: D,
) -> Result<Option<&'de RawValue>, D::Error> {
    <&RawValue>::deserialize(decoder).map(Some)
}

impl GenerateResponse {
    pub(super) fn decode_prepared(
        bytes: &[u8],
        maximum_output_bytes: usize,
    ) -> Result<Self, LocalModelAdapterTerminal> {
        if !bounded_envelope(bytes) {
            return Err(LocalModelAdapterTerminal::InvalidStructuredResult);
        }
        let wire: PreparedGenerateResponse<'_> = serde_json::from_slice(bytes)
            .map_err(|_| LocalModelAdapterTerminal::InvalidStructuredResult)?;
        if wire.done.map(RawValue::get) != Some("true") {
            return Err(LocalModelAdapterTerminal::InvalidStructuredResult);
        }
        let prompt_eval_count = parse_count(wire.prompt_eval_count)?;
        let eval_count = parse_count(wire.eval_count)?;
        let done_reason = wire.done_reason.map_or(Ok(String::new()), |reason| {
            bounded_generated_string(reason, MAXIMUM_REASON_BYTES)
        })?;
        let response = bounded_generated_string(wire.response, maximum_output_bytes)?;
        Ok(Self {
            response,
            done: Some(true),
            done_reason,
            prompt_eval_count,
            eval_count,
        })
    }
}

fn parse_count(raw: Option<&RawValue>) -> Result<Option<u64>, LocalModelAdapterTerminal> {
    let Some(raw) = raw else { return Ok(None) };
    let digits = raw.get();
    if digits.len() > 20 || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(LocalModelAdapterTerminal::InvalidStructuredResult);
    }
    digits
        .parse()
        .map(Some)
        .map_err(|_| LocalModelAdapterTerminal::InvalidStructuredResult)
}

fn bounded_generated_string(
    raw: &RawValue,
    maximum_bytes: usize,
) -> Result<String, LocalModelAdapterTerminal> {
    let wire = raw.get();
    if wire.len() > maximum_bytes.saturating_mul(6).saturating_add(2) {
        return Err(LocalModelAdapterTerminal::Failed);
    }
    if !wire.starts_with('"') {
        return Err(LocalModelAdapterTerminal::InvalidStructuredResult);
    }
    let decoded: String = serde_json::from_str(wire)
        .map_err(|_| LocalModelAdapterTerminal::InvalidStructuredResult)?;
    if decoded.len() > maximum_bytes {
        return Err(LocalModelAdapterTerminal::Failed);
    }
    Ok(decoded)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decoded_strings_enforce_output_and_preserve_reason_and_accounting() {
        let raw = br#"{"response":"A\u263a\n","done":true,"done_reason":"length","prompt_eval_count":7,"eval_count":3,"context":[0,1,2]}"#;
        let decoded = GenerateResponse::decode_prepared(raw, 5).unwrap();
        assert_eq!(decoded.response, "A☺\n");
        assert_eq!(decoded.done_reason, "length");
        assert_eq!(decoded.prompt_eval_count, Some(7));
        assert_eq!(decoded.eval_count, Some(3));
        assert!(matches!(
            GenerateResponse::decode_prepared(raw, 4),
            Err(LocalModelAdapterTerminal::Failed)
        ));
        let malformed = br#"{"response":"ok","done":true,"done_reason":null}"#;
        assert!(matches!(
            GenerateResponse::decode_prepared(malformed, 4),
            Err(LocalModelAdapterTerminal::InvalidStructuredResult)
        ));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn escaped_and_malformed_envelopes_fit_the_decoding_charge() {
        let output_bytes = 4096;
        let charge = decoding_backing_bytes(output_bytes).unwrap();
        let response = r"\u0041".repeat(output_bytes);
        let reason = r"\u0061".repeat(MAXIMUM_REASON_BYTES);
        let key = format!(r"\u0061{}", "a".repeat(MAXIMUM_FIELD_NAME_BYTES - 6));
        let nesting = MAXIMUM_NESTING - 1;
        let metadata = format!("{}0{}", "[".repeat(nesting), "]".repeat(nesting));
        let exact = format!(
            r#"{{"{key}":{metadata},"response":"{response}","done":true,"done_reason":"{reason}","eval_count":1}}"#,
        );
        let huge = r"\u0041".repeat(100_000);
        let oversized_key = format!(r#"{{"{huge}":"ignored","response":"yes","done":true}}"#);
        let scalar_instead_of_count =
            format!(r#"{{"response":"yes","done":true,"eval_count":"{huge}"}}"#,);
        let malformed_key = format!(r#"{{"{huge}"}}"#);
        let oversized_nesting = format!(
            r#"{{"extra":{}0{},"response":"yes","done":true}}"#,
            "[".repeat(4096),
            "]".repeat(4096),
        );
        for (wire, accepted) in [
            (exact.as_bytes(), true),
            (oversized_key.as_bytes(), false),
            (malformed_key.as_bytes(), false),
            (oversized_nesting.as_bytes(), false),
            (scalar_instead_of_count.as_bytes(), false),
            (br#"{"response":"\uD800","done":true}"#.as_slice(), false),
            (
                br#"{"response":"yes","done":true,"eval_count":18446744073709551616}"#,
                false,
            ),
        ] {
            let probe = crate::allocation_probe::begin();
            let result = GenerateResponse::decode_prepared(wire, output_bytes);
            let measured = probe.finish_bytes();
            assert!(
                measured <= charge,
                "decoding used {measured} bytes against {charge}"
            );
            assert_eq!(result.is_ok(), accepted);
            if let Ok(result) = result {
                assert_eq!(result.response.len(), output_bytes);
                assert_eq!(result.done_reason.len(), MAXIMUM_REASON_BYTES);
                assert_eq!(result.eval_count, Some(1));
            }
        }
    }
}
