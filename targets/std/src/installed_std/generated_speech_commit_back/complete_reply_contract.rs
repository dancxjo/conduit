//! Borrowed validation of the complete reply Fore and its selected Host Calls.
use super::is_generated_commit;
use conduit_core::{
    CapabilityLimits, FrontValueLocation, KindSemanticLaw, PlannedGear, PortDescriptor,
    PortDirection, PortTemporal,
};

pub(super) fn validate_complete_reply(placement: &PlannedGear) -> Result<(), String> {
    let is_port = |port: &PortDescriptor, name, kind, direction| {
        port.port_id.as_str() == name
            && port.value_kind.as_str() == kind
            && port.direction == direction
            && port.temporal == (PortTemporal::Flow { closes: true })
            && port.abnormal_kind.is_none()
    };
    let input_bound = conduit_tongues::MAXIMUM_PENDING_SPEECH_BYTES as u32;
    let queue_bytes = conduit_tongues::SPEECH_COMMIT_QUEUE_BYTES;
    let text_kind = conduit_text::TEXT_VALUE_KIND;
    let segment_kind = conduit_tongues::SPEAKABLE_TEXT_VALUE_KIND;
    let laws = placement.semantic_contract.laws.as_slice();
    let exact_input_law = matches!(laws, [KindSemanticLaw::ValueContracts(values)]
        if matches!(values.as_slice(), [value]
            if matches!(&value.location, FrontValueLocation::Input(port) if port.as_str() == "generated")
            && value.contract.value_kind.as_str() == text_kind
            && value.contract.maximum_bytes == input_bound
            && value.contract.constraints.is_empty()));
    let operations = [
        conduit_std_offers::GENERATED_SPEECH_PUSH_OPERATION,
        conduit_std_offers::GENERATED_SPEECH_DRAIN_OPERATION,
        conduit_std_offers::GENERATED_SPEECH_CLOSE_OPERATION,
    ];
    let exact_operations = placement.host_calls.len() == operations.len()
        && operations.into_iter().all(|operation| {
            placement.host_calls.iter().any(|call| {
                call.contract_id.as_str() == operation
                    && call
                        .target_kind
                        .as_ref()
                        .is_some_and(|kind| kind.as_str() == segment_kind)
                    && call.maximum_in_flight == 1
                    && call.maximum_input_bytes == input_bound
                    && call.maximum_output_bytes == queue_bytes
            })
        });
    if placement.kind_contract_revision.as_str() != "conduit.speech/commit-generated-replies@1"
        || placement.execution_profile_id.as_str()
            != conduit_std_offers::GENERATED_SPEECH_COMMIT_PROFILE
        || !is_generated_commit(placement)
        || placement.artifact_id.as_str() != conduit_std_offers::GENERATED_SPEECH_COMMIT_ARTIFACT
        || !placement.configuration.is_empty()
        || !placement.semantic_contract.configuration.is_empty()
        || !exact_input_law
        || !exact_operations
        || !matches!(placement.inputs.as_slice(), [port] if is_port(port, "generated", text_kind, PortDirection::Input))
        || !matches!(placement.outputs.as_slice(), [port] if is_port(port, "segments", segment_kind, PortDirection::Output))
        || placement.limits
            != (CapabilityLimits {
                max_active_instances: 1,
                max_queue_items: conduit_tongues::MAXIMUM_COMMITTED_SEGMENTS as u16,
                max_queue_bytes: queue_bytes,
            })
    {
        return Err("planned generated reply does not match its exact Fore and Host Calls".into());
    }
    Ok(())
}
