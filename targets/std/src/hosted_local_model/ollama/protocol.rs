//! Existing private wire records and bounded loopback process transport.
use super::*;
use serde::Deserialize;
use std::io::{Read, Write};
use std::process::{Command, Stdio};

#[derive(Deserialize)]
pub(super) struct TagsResponse {
    pub(super) models: Vec<TagModel>,
}

#[derive(Deserialize)]
pub(super) struct TagModel {
    pub(super) name: String,
    pub(super) digest: String,
    pub(super) size: u64,
    pub(super) details: ModelDetails,
}

#[derive(Deserialize)]
pub(super) struct ModelDetails {
    pub(super) family: String,
    pub(super) parameter_size: String,
    pub(super) quantization_level: String,
}

#[derive(Deserialize)]
pub(super) struct ShowResponse {
    pub(super) model_info: serde_json::Map<String, serde_json::Value>,
    pub(super) capabilities: Vec<String>,
}

#[derive(Deserialize)]
pub(super) struct GenerateResponse {
    pub(super) response: String,
    #[serde(default)]
    pub(super) done: Option<bool>,
    #[serde(default)]
    pub(super) done_reason: String,
    #[serde(default)]
    pub(super) prompt_eval_count: Option<u64>,
    #[serde(default)]
    pub(super) eval_count: Option<u64>,
}

#[derive(Deserialize)]
struct PreparedGenerateResponse<'a> {
    #[serde(borrow)]
    response: &'a serde_json::value::RawValue,
    #[serde(default)]
    done: Option<bool>,
    #[serde(default, borrow, deserialize_with = "present_raw_reason")]
    done_reason: Option<&'a serde_json::value::RawValue>,
    #[serde(default)]
    prompt_eval_count: Option<u64>,
    #[serde(default)]
    eval_count: Option<u64>,
}

fn present_raw_reason<'de, D: serde::Deserializer<'de>>(
    decoder: D,
) -> Result<Option<&'de serde_json::value::RawValue>, D::Error> {
    <&serde_json::value::RawValue>::deserialize(decoder).map(Some)
}

impl GenerateResponse {
    /// Skip optional provider metadata and bound the JSON string fragments
    /// before the unescaper may request scratch or retain decoded text.
    pub(super) fn decode_prepared(
        bytes: &[u8],
        maximum_output_bytes: usize,
    ) -> Result<Self, LocalModelAdapterTerminal> {
        let wire: PreparedGenerateResponse<'_> = serde_json::from_slice(bytes)
            .map_err(|_| LocalModelAdapterTerminal::InvalidStructuredResult)?;
        if wire.done != Some(true) {
            return Err(LocalModelAdapterTerminal::InvalidStructuredResult);
        }
        // RawValue lets us distinguish absent reason from explicit null.
        let done_reason = wire.done_reason.map_or(Ok(String::new()), |reason| {
            bounded_generated_string(reason, 64)
        })?;
        let response = bounded_generated_string(wire.response, maximum_output_bytes)?;
        Ok(Self {
            response,
            done: wire.done,
            done_reason,
            prompt_eval_count: wire.prompt_eval_count,
            eval_count: wire.eval_count,
        })
    }
}

fn bounded_generated_string(
    raw: &serde_json::value::RawValue,
    maximum_bytes: usize,
) -> Result<String, LocalModelAdapterTerminal> {
    let wire = raw.get();
    // A JSON escape expands a decoded byte by at most six wire bytes.
    // Two extra bytes account for the string's quotation marks.
    if wire.len() > maximum_bytes.saturating_mul(6).saturating_add(2) {
        return Err(LocalModelAdapterTerminal::Failed);
    }
    let decoded: String = serde_json::from_str(wire)
        .map_err(|_| LocalModelAdapterTerminal::InvalidStructuredResult)?;
    if decoded.len() > maximum_bytes {
        return Err(LocalModelAdapterTerminal::Failed);
    }
    Ok(decoded)
}

#[derive(Deserialize)]
pub(super) struct ClassificationWire {
    pub(super) label: String,
}

#[derive(Deserialize)]
pub(super) struct ExtractionWire {
    pub(super) subject: String,
}

#[derive(Deserialize)]
pub(super) struct EmbedResponse {
    pub(super) embeddings: Vec<Vec<f32>>,
    #[serde(default)]
    pub(super) prompt_eval_count: Option<u64>,
}

#[derive(Deserialize)]
pub(super) struct InterpretationWire {
    pub(super) hypothesis: String,
    #[serde(default)]
    pub(super) referenced_evidence: Vec<String>,
    pub(super) confidence_permille: Option<u16>,
    #[serde(default)]
    pub(super) implications: Vec<String>,
    pub(super) disposition: String,
}

#[derive(Deserialize)]
pub(super) struct ChatResponse {
    pub(super) message: ChatMessage,
    #[serde(default)]
    pub(super) done: Option<bool>,
    #[serde(default)]
    pub(super) done_reason: String,
    #[serde(default)]
    pub(super) prompt_eval_count: Option<u64>,
    #[serde(default)]
    pub(super) eval_count: Option<u64>,
}

#[derive(Deserialize)]
pub(super) struct ChatMessage {
    pub(super) content: String,
}

pub(super) fn model_names_match(candidate: &str, requested: &str) -> bool {
    candidate == requested || candidate.strip_suffix(":latest") == Some(requested)
}

pub(in super::super) fn curl_json(
    endpoint: &str,
    path: &str,
    body: Option<&[u8]>,
) -> Result<Vec<u8>, String> {
    let url = format!("{endpoint}{path}");
    let mut command = Command::new("curl");
    command.args([
        "--silent",
        "--show-error",
        "--fail",
        "--max-time",
        REQUEST_TIMEOUT_SECONDS,
        "--header",
        "content-type: application/json",
    ]);
    if body.is_some() {
        command.args(["--data-binary", "@-"]);
    }
    command.arg(url);
    bounded_child(command, body, MAXIMUM_INVENTORY_BYTES)
}

pub(super) fn validate_endpoint(endpoint: &str) -> Result<(), String> {
    let Some(authority) = endpoint.strip_prefix("http://") else {
        return Err("Ollama endpoint must use explicit http:// loopback transport".into());
    };
    let host = authority
        .rsplit_once(':')
        .map_or(authority, |(host, _)| host);
    if !matches!(host, "127.0.0.1" | "localhost" | "[::1]")
        || authority.contains('/')
        || endpoint.ends_with(':')
    {
        return Err("Ollama endpoint must name one exact loopback origin without a path".into());
    }
    Ok(())
}

pub(super) fn bounded_command(
    program: &str,
    args: &[&str],
    maximum: usize,
) -> Result<String, String> {
    let mut command = Command::new(program);
    command.args(args);
    let bytes = bounded_child(command, None, maximum)?;
    String::from_utf8(bytes).map_err(|_| format!("{program} output is not UTF-8"))
}

pub(super) fn bounded_child(
    mut command: Command,
    input: Option<&[u8]>,
    maximum: usize,
) -> Result<Vec<u8>, String> {
    command
        .stdin(if input.is_some() {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|error| error.to_string())?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        stdin.write_all(input).map_err(|error| error.to_string())?;
    }
    let mut output = Vec::new();
    child
        .stdout
        .take()
        .ok_or_else(|| "bounded command has no stdout".to_string())?
        .take((maximum + 1) as u64)
        .read_to_end(&mut output)
        .map_err(|error| error.to_string())?;
    if output.len() > maximum {
        let _ = child.kill();
        let _ = child.wait();
        return Err("bounded command output exceeded its admitted ceiling".to_string());
    }
    let status = child.wait().map_err(|error| error.to_string())?;
    if !status.success() {
        return Err(format!("bounded command exited with {status}"));
    }
    Ok(output)
}

#[cfg(test)]
mod prepared_generation_response_tests {
    use super::*;

    #[test]
    fn prepared_generation_response_bounds_before_unescape_and_skips_metadata() {
        let raw = format!(
            r#"{{"response":"{}","done":true,"context":[0,1,2]}}"#,
            r"\u0041".repeat(1024)
        );
        let probe = crate::allocation_probe::begin();
        let result = GenerateResponse::decode_prepared(raw.as_bytes(), 12);
        let requested = probe.finish_bytes();
        assert!(matches!(result, Err(LocalModelAdapterTerminal::Failed)));
        assert!(requested <= 128, "refusal allocated {requested}");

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
        assert!(matches!(
            GenerateResponse::decode_prepared(
                br#"{"response":"ok","done":true,"done_reason":null}"#,
                4
            ),
            Err(LocalModelAdapterTerminal::InvalidStructuredResult)
        ));
    }
}
