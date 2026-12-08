//! JSON serialization into already reserved Ollama worker storage.
use std::io::{self, Write};

pub(super) fn serialize_into(
    output: &mut Vec<u8>,
    maximum_bytes: usize,
    value: &impl serde::Serialize,
) -> Result<(), serde_json::Error> {
    output.clear();
    let limit = output.capacity().min(maximum_bytes);
    let result = serde_json::to_writer(Writer { output, limit }, value);
    if result.is_err() {
        output.clear();
    }
    result
}

/// The reference path accepts an unprepared caller buffer. The background
/// worker has a finite output slot and must serialize within it.
pub(super) fn serialize_result(
    output: &mut Vec<u8>,
    maximum_bytes: usize,
    value: &conduit_ai::ModelDerivedResult,
    prepared: bool,
) -> bool {
    if prepared {
        return serialize_into(output, maximum_bytes, value).is_ok();
    }
    match serde_json::to_vec(value) {
        Ok(encoded) if encoded.len() <= maximum_bytes => {
            output.extend_from_slice(&encoded);
            true
        }
        _ => false,
    }
}

struct Writer<'a> {
    output: &'a mut Vec<u8>,
    limit: usize,
}

impl Write for Writer<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() > self.limit - self.output.len() {
            return Err(io::ErrorKind::WriteZero.into());
        }
        self.output.extend_from_slice(bytes);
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
        LlmDeterminismProfile, ModelDerivedResult, ModelResultDisposition, ModelResultProvenance,
        ModelWorkAccounting,
    };

    #[test]
    fn bounded_model_result_keeps_exact_wire_bytes_and_clears_partial_output() {
        let payload = "Escaped \"quote\" in Québec.".as_bytes().to_vec();
        let result = ModelDerivedResult {
            provenance: ModelResultProvenance::ModelDerived,
            payload_kind: "value/text".into(),
            accounting: ModelWorkAccounting {
                input_bytes: 8,
                context_items: 1,
                output_bytes: payload.len() as u64,
                work_units: 19,
                history_items: 0,
            },
            payload,
            implementation_identity: "fixture/model".into(),
            request_identity: "fixture/request".into(),
            run_identity: "fixture/run".into(),
            confidence: None,
            disposition: ModelResultDisposition::Produced,
            determinism: LlmDeterminismProfile::ProviderNondeterministic,
        };
        let expected = serde_json::to_vec(&result).unwrap();
        let mut output = Vec::with_capacity(expected.len() + 16);
        let address = output.as_ptr();
        let probe = crate::allocation_probe::begin();
        serialize_into(&mut output, expected.len(), &result).unwrap();
        assert_eq!(probe.finish_bytes(), 0);
        assert_eq!(output, expected);
        assert_eq!(output.as_ptr(), address);
        assert!(serialize_into(&mut output, expected.len() - 1, &result).is_err());
        assert!(output.is_empty());
        serialize_into(&mut output, expected.len(), &result).unwrap();
        assert_eq!(output, expected);
        assert_eq!(output.as_ptr(), address);
    }
}
