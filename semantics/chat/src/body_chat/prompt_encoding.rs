//! Render a bounded prompt from the newest history suffix that fits.
use super::*;
use serde::ser::SerializeSeq;

const ID_PREFIX: &[u8] = b"body-chat-request/";
const HEX: &[u8; 16] = b"0123456789abcdef";

pub(super) struct RequestIdentity([u8; ID_PREFIX.len() + 64]);

impl RequestIdentity {
    pub(super) fn as_str(&self) -> &str {
        core::str::from_utf8(&self.0).expect("request identity is ASCII")
    }

    fn from_digest(digest: [u8; 32]) -> Self {
        let mut bytes = [0; ID_PREFIX.len() + 64];
        bytes[..ID_PREFIX.len()].copy_from_slice(ID_PREFIX);
        for (byte, digits) in digest
            .iter()
            .zip(bytes[ID_PREFIX.len()..].chunks_exact_mut(2))
        {
            digits[0] = HEX[usize::from(byte >> 4)];
            digits[1] = HEX[usize::from(byte & 0xf)];
        }
        Self(bytes)
    }
}

#[derive(Serialize)]
struct Prompt<'a> {
    schema: &'static str,
    request_identity: &'a str,
    instruction: &'static str,
    current_message: &'a str,
    history: HistorySuffix<'a>,
    body: &'a BodyConversationalSummary,
}

struct HistorySuffix<'a> {
    history: &'a VecDeque<BodyChatHistoryItem>,
    skip: usize,
}

impl Serialize for HistorySuffix<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut sequence = serializer.serialize_seq(Some(self.history.len() - self.skip))?;
        for item in self.history.iter().skip(self.skip) {
            sequence.serialize_element(item)?;
        }
        sequence.end()
    }
}

pub(super) fn render(
    message: &str,
    body: &BodyConversationalSummary,
    body_digest: &[u8; 32],
    history: &VecDeque<BodyChatHistoryItem>,
    output: &mut [u8; MAXIMUM_BODY_CHAT_PROMPT_BYTES],
) -> Result<(RequestIdentity, usize), BodyChatRefusal> {
    let mut basis = Sha256::new();
    basis.update(b"conduit-body-chat-request-v1\0");
    basis.update(body_digest);
    basis.update(message.as_bytes());
    for skip in 0..=history.len() {
        let mut digest = basis.clone();
        for item in history.iter().skip(skip) {
            digest.update(crate::BodyChatRoleForm::encode(*item.role()));
            digest.update(item.text().get().as_bytes());
        }
        let identity = RequestIdentity::from_digest(digest.finalize().into());
        let prompt = Prompt {
            schema: "conduit.body/chat-prompt-value@2",
            request_identity: identity.as_str(),
            instruction: "Answer as this body, briefly and only from the supplied current body truth and explicitly labeled conversation history. Never claim an action occurred merely because it was requested.",
            current_message: message,
            history: HistorySuffix { history, skip },
            body,
        };
        if let Ok(length) = serde_json_core::to_slice(&prompt, output) {
            canonicalize_escape_hex(&mut output[..length]);
            return Ok((identity, length));
        }
    }
    Err(BodyChatRefusal::PromptBoundExceeded)
}

// The slice encoder emits uppercase hexadecimal digits in JSON escapes.
// Preserve the existing serde_json prompt bytes, including lowercase escapes.
fn canonicalize_escape_hex(bytes: &mut [u8]) {
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] != b'\\' {
            index += 1;
        } else if bytes.get(index + 1) == Some(&b'u') {
            bytes[index + 2..index + 6].make_ascii_lowercase();
            index += 6;
        } else {
            index += 2;
        }
    }
}
