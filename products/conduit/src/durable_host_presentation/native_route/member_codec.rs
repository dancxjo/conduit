//! Expected concrete control DTOs avoid internally tagged enum content trees.
use super::{wire::RawDocument, *};
use routed_join::MemberReturnFrame as Frame;
use serde::Deserialize;
impl RawDocument {
    pub(super) fn member_control(
        &mut self,
        line: &mut SecureWebSocketClientLine,
        expected: &[&str],
    ) -> Result<Frame, String> {
        let bytes = self.control_bytes(line)?;
        decode_member(bytes, expected)
    }
}
fn decode_member(bytes: &[u8], expected: &[&str]) -> Result<Frame, String> {
    #[derive(Deserialize)]
    struct Kind<'a> {
        kind: &'a str,
    }
    let kind: Kind<'_> = serde_json::from_slice(bytes).map_err(|_| "native member kind")?;
    if kind.kind != "Refused" && !expected.contains(&kind.kind) {
        return Err("native member response kind differs".into());
    }
    macro_rules! decode {
            ($name:ident { $($field:ident:$ty:ty),* }, $variant:ident) => {{
                #[derive(Deserialize)]
                #[serde(deny_unknown_fields)]
                struct $name { kind:String, schema:String, $($field:$ty),* }
                let value:$name=serde_json::from_slice(bytes).map_err(|_| "native member concrete frame")?;
                let _ = value.kind;
                Frame::$variant { schema:value.schema, $($field:value.$field),* }
            }};
        }
    Ok(match kind.kind {
        "ContactResolved" => {
            decode!(Contact { encounter:Box<routed_join::MemberEncounter> }, ContactResolved)
        }
        "Challenge" => {
            decode!(Challenge { challenge:Box<conduit_body::PartReturnChallenge> }, Challenge)
        }
        "CarrierChallenge" => {
            decode!(Carrier { challenge:Box<conduit_body::FederationChallenge>, signature:Vec<u8> }, CarrierChallenge)
        }
        "CarrierAuthenticated" => {
            decode!(Authenticated { inspection:Box<conduit_body::FederationInspection> }, CarrierAuthenticated)
        }
        "Refused" => return Err("native member request refused".into()),
        _ => return Err("native member unsupported response".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rich_wrong_variant_is_rejected_before_any_owning_advertisement_decode() {
        let bytes=br#"{"kind":"Admitted","schema":"wrong","advertisement":{"rich":[1,2,3]},"credential":{}}"#;
        assert_eq!(
            decode_member(bytes, &["ContactResolved"]).err().as_deref(),
            Some("native member response kind differs")
        );
        assert!(decode_member(
            br#"{"kind":"Refused","schema":"s","code":"no"}"#,
            &["Challenge"]
        )
        .is_err());
    }
}
