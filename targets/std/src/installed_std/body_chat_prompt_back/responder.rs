//! Prepare the selected responder before Play.

use super::*;

pub(super) fn prepare_host(placement: &PlannedGear) -> Result<Option<BodyChatPromptHost>, String> {
    if !selects_prompt(placement) {
        return Ok(None);
    }
    let mut host = BodyChatPromptHost::new();
    if let Some(name) = responder_name(placement)? {
        let name = conduit_text::AddressName::new(name.to_owned())
            .map_err(|error| format!("Body Chat responder name: {error:?}"))?;
        host.state = host.state.with_responder_name(name);
    }
    Ok(Some(host))
}

fn responder_name(placement: &PlannedGear) -> Result<Option<&str>, String> {
    use conduit_core::ConfigurationValue;
    match placement.configuration.as_slice() {
        [] => Ok(None),
        [field]
            if is_finite(placement) && field.key.as_str() == conduit_chat::RESPONDER_NAME_KEY =>
        {
            let ConfigurationValue::Text(name) = &field.value else {
                return Err("Body Chat responder configuration must be Text".into());
            };
            if name.is_empty() {
                return Ok(None);
            }
            Ok(Some(name))
        }
        _ => Err("unexpected Body Chat prompt configuration".into()),
    }
}
