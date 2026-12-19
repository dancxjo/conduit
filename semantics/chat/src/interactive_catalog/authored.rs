//! The checked authored Chat realization shares the ordinary Face contract.
use super::*;

/// Contract for a realization with independently admitted Human and Body inputs.
pub fn chat_authored_state_offer() -> CapabilityOffer {
    chat_state_realization(
        chat_authored_state_contract(),
        vec![
            chat_message_host_call(CHAT_STATE_HUMAN_HOST_CALL),
            chat_message_host_call(CHAT_STATE_BODY_HOST_CALL),
            host_call(
                CHAT_STATE_REPLY_HOST_CALL,
                crate::MAXIMUM_CHAT_REPLY_ENVELOPE_BYTES,
                MAX_FACE_TOTAL_BYTES as u32,
            ),
        ],
    )
}

pub(super) fn chat_authored_state_contract() -> Kind {
    let mut contract = chat_state_contract();
    contract.kind_id = kind_id(CHAT_AUTHORED_STATE_KIND);
    contract.kind_contract_revision = CHAT_AUTHORED_STATE_REVISION.into();
    contract.inputs[0].port_id = port_id("human-message");
    contract.inputs.push(port(
        "body-message",
        conduit_text::TEXT_VALUE_KIND,
        PortDirection::Input,
        PortTemporal::Flow { closes: true },
    ));
    contract.inputs.push(port(
        "body-reply",
        crate::CHAT_REPLY_SEGMENT_VALUE_KIND,
        PortDirection::Input,
        PortTemporal::Flow { closes: true },
    ));
    contract
}
