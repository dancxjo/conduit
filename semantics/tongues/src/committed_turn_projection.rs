//! Project a committed user message with bounded scratch and output.
use crate::{
    StreamingRecognitionRefusal as Refusal, MAXIMUM_COMMITTED_USER_MESSAGE_BYTES,
    MAXIMUM_RECOGNIZED_TEXT_BYTES,
};
use serde::de::{Deserializer, Error, Visitor};
use serde::Deserialize;
use std::fmt;

pub const ADDRESSED_TURN_TO_TEXT_KIND: &str = "speech/addressed-turn-to-text";
pub const TURN_ADDRESS_KEY: &str = "address";

pub fn addressed_turn_to_text_semantic_contract() -> conduit_core::Kind {
    use conduit_core::{
        kind_id, ConfigurationValue, FrontStartupParameter, KindConfigurationField,
        KindConfigurationRule, KindIdentity,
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
