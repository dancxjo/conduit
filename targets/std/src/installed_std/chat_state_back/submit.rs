//! Exact bounded native Back for the ordinary Chat submission contract.
use crate::installed_std::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::{ConfigurationValue, PlannedGear};
use conduit_kernel::scheduler::HostCallBack;
use conduit_std_offers::NATIVE_CHAT_SUBMIT_IMPLEMENTATION;

pub(in crate::installed_std) static FACTORY: BackFactory = BackFactory {
    implementation_id: NATIVE_CHAT_SUBMIT_IMPLEMENTATION,
    budget,
    prepare,
};

pub(in crate::installed_std) fn maximum_message_bytes(
    placement: &PlannedGear,
) -> Result<u16, String> {
    let expected = conduit_std_offers::native_chat_submit_offer();
    if placement.semantic_contract != expected.semantic_contract
        || placement.kind_id != expected.kind_id
        || placement.kind_contract_revision != expected.kind_contract_revision
        || placement.capability_id != expected.capability_id
        || placement.execution_profile_id != expected.implementation.execution_profile_id
        || placement.implementation_id != expected.implementation.implementation_id
        || placement.artifact_id != expected.implementation.artifact_id
        || placement.inputs != expected.inputs
        || placement.outputs != expected.outputs
        || placement.host_calls != expected.host_calls
        || placement.limits != expected.limits
        || !placement.resources.is_empty()
        || !placement.authority.is_empty()
    {
        return Err("planned Chat submit differs from the selected native Back".into());
    }
    let mut maximum = None;
    let mut has_action = false;
    for entry in &placement.configuration {
        match (entry.key.as_str(), &entry.value) {
            ("action", ConfigurationValue::Text(action))
                if action == conduit_chat::CHAT_SEND_ACTION && !has_action =>
            {
                has_action = true;
            }
            ("maximum-message-bytes", ConfigurationValue::U64(bytes)) if maximum.is_none() => {
                maximum = Some(*bytes);
            }
            _ => return Err("invalid native Chat submit configuration".into()),
        }
    }
    let maximum = maximum.ok_or("native Chat submit is missing maximum-message-bytes")?;
    if !has_action || !(1..=u64::from(conduit_chat::MAXIMUM_CHAT_MESSAGE_BYTES)).contains(&maximum)
    {
        return Err("native Chat submit action or message bound is unsupported".into());
    }

    Ok(maximum as u16)
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let maximum = maximum_message_bytes(placement)?;
    // Host input is borrowed from the admitted Fore. Hold one result until
    // the shared Back can publish it with full downstream byte credit.
    Ok(BackBudget {
        value_items: 1,
        value_bytes: u32::from(maximum),
        host_requests: 1,
        sign_items: 0,
        maximum_value_bytes: conduit_face::MAX_FACE_INTERACTION_BYTES as u32,
    })
}

fn prepare(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    let budget = budget(placement)?;
    Ok(InstalledBack::ChatSubmit(HostCallBack::new(
        budget.maximum_value_bytes,
    )))
}
