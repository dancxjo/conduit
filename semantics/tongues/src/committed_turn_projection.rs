//! Project a committed user message with bounded scratch and output.
use crate::{
    MAXIMUM_COMMITTED_USER_MESSAGE_BYTES, MAXIMUM_RECOGNIZED_TEXT_BYTES,
    StreamingRecognitionRefusal as Refusal,
};
use serde::Deserialize;
use serde::de::{Deserializer, Error, Visitor};
use std::fmt;

pub const ADDRESSED_TURN_TO_TEXT_KIND: &str = "speech/addressed-turn-to-text";
pub const TURN_ADDRESS_KEY: &str = "address";

pub fn addressed_turn_to_text_semantic_contract() -> conduit_core::Kind {
    use conduit_core::{
        ConfigurationValue, FrontStartupParameter, KindConfigurationField, KindConfigurationRule,
        KindIdentity, kind_id,
    };
    let mut kind = crate::committed_turn_to_text_contract().into_semantic_capability_contract();
    kind.kind_id = kind_id(ADDRESSED_TURN_TO_TEXT_KIND);
    kind.kind_contract_revision = KindIdentity::from("conduit.speech/addressed-turn-to-text@1");
    kind.startup_parameters.push(FrontStartupParameter {
        name: TURN_ADDRESS_KEY.into(),
        value_type: kind_id(conduit_text::TEXT_VALUE_KIND),
        has_default: false,
    });
    kind.configuration.push(KindConfigurationField {
        key: TURN_ADDRESS_KEY.into(),
        default_value: ConfigurationValue::Text("".into()),
        rule: KindConfigurationRule::TextBytes {
            maximum: conduit_text::MAX_ADDRESS_NAME_BYTES as u32,
        },
    });
    kind
}

pub const ADDRESSED_CLIP_TO_TEXT_KIND: &str = "speech/addressed-clip-to-text";

pub fn addressed_clip_to_text_semantic_contract() -> conduit_core::Kind {
    let mut kind = addressed_turn_to_text_semantic_contract();
    let committed = crate::speech_recognize_committed_clips_contract();
    kind.kind_id = ADDRESSED_CLIP_TO_TEXT_KIND.into();
    kind.kind_contract_revision = "conduit.speech/addressed-clip-to-text@1".into();
    kind.inputs[0].value_kind = committed.outputs[0].value_kind.clone();
    kind.limits.max_queue_bytes = crate::MAXIMUM_COMMITTED_CLIP_TURN_BYTES;
    kind
}

/// Validate an exact committed clip and borrow its transcript without decoding an owned value.
pub fn committed_clip_transcript(encoded: &[u8]) -> Result<&str, Refusal> {
    use conduit_core::{ValidatedCanonicalStructuredValue, validate_canonical_structured_value};
    let invalid = |_| Refusal::InvalidEvent;
    if encoded.len() > crate::MAXIMUM_COMMITTED_CLIP_TURN_BYTES as usize {
        return Err(Refusal::BoundExceeded);
    }
    let turn = validate_canonical_structured_value(encoded).map_err(invalid)?;
    if turn.type_bytes() != crate::generated::COMMITTEDCLIPTURN_SEMANTIC_TYPE {
        return Err(Refusal::InvalidEvent);
    }
    fn field<'a>(
        record: ValidatedCanonicalStructuredValue<'a>,
        name: &str,
        kind: &str,
    ) -> Result<&'a [u8], Refusal> {
        record
            .record_field(name)
            .map_err(|_| Refusal::InvalidEvent)?
            .ok_or(Refusal::InvalidEvent)?
            .primitive_bytes(kind)
            .map_err(|_| Refusal::InvalidEvent)
    }
    let clock = field(turn, "sample_clock", "value/u64")?;
    let frames = field(turn, "frame_count", "value/u32")?;
    let rate = field(turn, "sample_rate_hz", "value/u32")?;
    if u64::from_le_bytes(clock.try_into().map_err(|_| Refusal::InvalidEvent)?) == 0
        || !(1..=conduit_audio::MAXIMUM_PCM_CLIP_FRAMES).contains(&u32::from_le_bytes(
            frames.try_into().map_err(|_| Refusal::InvalidEvent)?,
        ))
        || !(8_000..=192_000).contains(&u32::from_le_bytes(
            rate.try_into().map_err(|_| Refusal::InvalidEvent)?,
        ))
    {
        return Err(Refusal::InvalidEvent);
    }
    let message = turn
        .record_field("message")
        .map_err(invalid)?
        .ok_or(Refusal::InvalidEvent)?;
    let identity = field(message, "turn_identity", "value/text")?;
    let text = field(message, "text", "value/text")?;
    if field(message, "role", "value/text")? != b"user"
        || field(message, "source", "value/text")? != b"committed-external-speech"
        || !(1..=256).contains(&identity.len())
        || !(1..=MAXIMUM_RECOGNIZED_TEXT_BYTES).contains(&text.len())
    {
        return Err(Refusal::InvalidEvent);
    }
    std::str::from_utf8(text).map_err(|_| Refusal::InvalidEvent)
}

struct FixedText<const N: usize> {
    bytes: [u8; N],
    len: usize,
}

impl<const N: usize> FixedText<N> {
    fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

impl<const N: usize> serde::Serialize for FixedText<N> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(std::str::from_utf8(self.as_bytes()).expect("validated UTF-8"))
    }
}

impl<'de, const N: usize> Deserialize<'de> for FixedText<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct TextVisitor<const N: usize>;
        impl<const N: usize> Visitor<'_> for TextVisitor<N> {
            type Value = FixedText<N>;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("bounded UTF-8 text")
            }
            fn visit_str<E: Error>(self, text: &str) -> Result<Self::Value, E> {
                if text.is_empty() || text.len() > N {
                    return Err(E::custom("committed message text outside its bound"));
                }
                let mut bytes = [0; N];
                bytes[..text.len()].copy_from_slice(text.as_bytes());
                Ok(FixedText {
                    bytes,
                    len: text.len(),
                })
            }
        }
        deserializer.deserialize_str(TextVisitor::<N>)
    }
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Message {
    // Generated CommittedUserMessage serializes fields in name order.
    role: FixedText<32>,
    source: FixedText<64>,
    text: FixedText<MAXIMUM_RECOGNIZED_TEXT_BYTES>,
    #[serde(rename = "turn_identity")]
    _turn_identity: FixedText<256>,
}

/// Project the admitted Tongues message bytes into caller-owned text storage.
pub fn project_committed_turn_into(
    encoded: &[u8],
    output: &mut [u8; MAXIMUM_RECOGNIZED_TEXT_BYTES],
) -> Result<usize, Refusal> {
    if encoded.len() > MAXIMUM_COMMITTED_USER_MESSAGE_BYTES {
        return Err(Refusal::BoundExceeded);
    }
    let mut scratch = [0; MAXIMUM_RECOGNIZED_TEXT_BYTES];
    let (message, _): (Message, _) = serde_json_core::from_slice_escaped(encoded, &mut scratch)
        .map_err(|_| Refusal::InvalidEvent)?;
    if !crate::streaming_recognition::matches_canonical_json(&message, encoded)
        || message.role.as_bytes() != b"user"
        || message.source.as_bytes() != b"committed-external-speech"
    {
        return Err(Refusal::InvalidEvent);
    }
    output[..message.text.len].copy_from_slice(message.text.as_bytes());
    Ok(message.text.len)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addressed_projection_preserves_escaped_text_and_refuses_noncanonical_input() {
        let message = crate::CommittedUserMessage {
            role: "user".into(),
            source: "committed-external-speech".into(),
            text: "Pete, say \"hello\" in Québec.".into(),
            turn_identity: "tongues/fixture/turn".into(),
        };
        let mut encoded = crate::encode_committed_user_message(&message).unwrap();
        let mut output = [0; MAXIMUM_RECOGNIZED_TEXT_BYTES];
        let count = project_committed_turn_into(&encoded, &mut output).unwrap();
        let text = std::str::from_utf8(&output[..count]).unwrap();
        let addresses = conduit_text::AddressSet::new(&["Pete"]).unwrap();
        assert_eq!(
            addresses.explicit_utterance(text),
            Some("say \"hello\" in Québec.")
        );
        encoded.push(b' ');
        assert_eq!(
            project_committed_turn_into(&encoded, &mut output),
            Err(Refusal::InvalidEvent)
        );
    }
}
