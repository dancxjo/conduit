//! Ephemeral Host request, never a durable grant. The page Host checks the
//! trusted gesture, acquisition and lifetime. Here we restrict planning to
//! this exact selection on the current local membership incarnation.
use super::{BrowserAudioAuthority, PlanningAuthority};
use conduit_core::{BootId, HostId};
use std::borrow::Cow;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    host_id: HostId,
    boot_id: BootId,
    scope: Scope,
    selection: String,
}

#[derive(serde::Deserialize)]
enum Scope {
    #[serde(rename = "buffered-output")]
    BufferedOutput,
}

pub(super) fn decode<'a>(
    input: &'a str,
    host: &HostId,
    boot: &BootId,
) -> Result<(Cow<'a, str>, PlanningAuthority), String> {
    if !input.trim_start().starts_with('{') {
        return Ok((Cow::Borrowed(input), PlanningAuthority::default()));
    }
    let request: Request =
        serde_json::from_str(input).map_err(|_| "invalid scoped browser output selection")?;
    if &request.host_id != host
        || &request.boot_id != boot
        || !crate::membership_abi::current_incarnation(host, boot)
    {
        return Err("audio output consent belongs to a different Host or Boot".into());
    }
    let Scope::BufferedOutput = request.scope;
    Ok((
        Cow::Owned(request.selection),
        PlanningAuthority {
            browser_audio: BrowserAudioAuthority::BufferedOutput,
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wrong_host_boot_or_wider_scope_never_authorizes_selection() {
        let host = HostId::from("host/local");
        let boot = BootId::from("boot/current");
        for (candidate, incarnation, scope) in [
            ("host/other", "boot/current", "buffered-output"),
            ("host/local", "boot/stale", "buffered-output"),
            ("host/local", "boot/current", "duplex"),
            ("host/local", "boot/current", "output-only"),
        ] {
            let input = serde_json::json!({
                "host_id": candidate, "boot_id": incarnation, "scope": scope, "selection": "[]"
            })
            .to_string();
            assert!(decode(&input, &host, &boot).is_err());
        }
        let (_, absent) = decode("[]", &host, &boot).unwrap();
        assert!(matches!(absent.browser_audio, BrowserAudioAuthority::None));
    }
}
