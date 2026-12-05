//! Borrowed receipts for the explicitly selected one-partition file profile.
use super::super::super::factory::BackBudget;
use super::*;
use crate::body_execution::BodyExecutionResidence;
use conduit_core::PlannedGear;

pub(super) fn supports_back(gear: &PlannedGear) -> bool {
    matches!(
        gear.implementation_id.as_str(),
        conduit_std_offers::STATE_VALUE_DURABLE_STD_IMPLEMENTATION
            | conduit_std_offers::JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION
            | conduit_std_offers::JSON_SNAPSHOT_READ_IMPLEMENTATION
            | conduit_std_offers::PURE_EXPRESSION_LOCAL_IMPLEMENTATION
            | super::super::residence::RECORDING_IMPLEMENTATION
    )
}
/// No decoder, offer reconstruction or owned configuration enters this census.
pub(in crate::installed_std::body_kernel) fn budget(
    gear: &PlannedGear,
) -> Result<BackBudget, String> {
    match gear.implementation_id.as_str() {
        conduit_std_offers::STATE_VALUE_DURABLE_STD_IMPLEMENTATION => {
            super::super::super::preparation::back_budget(gear)
        }
        conduit_std_offers::PURE_EXPRESSION_LOCAL_IMPLEMENTATION => {
            let storage =
                crate::flow_activation::PreparedLocalExpressionBack::qualified_program_storage(
                    gear,
                )?;
            let input = storage.maximum_input_bytes;
            let output = storage.maximum_output_bytes;
            Ok(BackBudget {
                value_items: 2,
                value_bytes: input
                    .checked_add(output)
                    .ok_or("Body expression values overflow")?
                    .max(1),
                maximum_value_bytes: input.max(output).max(1),
                host_requests: 0,
                sign_items: 4,
            })
        }
        conduit_std_offers::JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION
        | conduit_std_offers::JSON_SNAPSHOT_READ_IMPLEMENTATION
        | super::super::residence::RECORDING_IMPLEMENTATION => {
            let [call] = gear.host_calls.as_slice() else {
                return Err("Body JSON requires one exact call".into());
            };
            if call.maximum_input_bytes > conduit_std_offers::JSON_SNAPSHOT_MAXIMUM_BYTES
                || call.maximum_output_bytes > conduit_std_offers::JSON_SNAPSHOT_MAXIMUM_BYTES
            {
                return Err("Body JSON call exceeds the existing semantic profile".into());
            }
            Ok(BackBudget {
                value_items: 3,
                value_bytes: call
                    .maximum_input_bytes
                    .checked_add(call.maximum_output_bytes)
                    .ok_or("Body JSON values overflow")?,
                maximum_value_bytes: call.maximum_input_bytes.max(call.maximum_output_bytes),
                host_requests: 1,
                sign_items: 8,
            })
        }
        _ => Err("Back has no selected Body residence receipt".into()),
    }
}
pub(super) fn backing_bytes(
    request: &BodyRunRequest<'_>,
    gear: &PlannedGear,
    selected: BodyExecutionResidence<'_>,
) -> Result<usize, String> {
    match gear.implementation_id.as_str() {
        conduit_std_offers::STATE_VALUE_DURABLE_STD_IMPLEMENTATION => {
            let fragment = &request.plan.plots[0].plan.fragments[0];
            let state = fragment
                .states
                .iter()
                .find(|state| state.gear_id == gear.gear_id)
                .ok_or("Body durable Back has no exact State boundary")?;
            crate::state_value::body_state_preparation_backing_bound(
                fragment,
                state,
                request.wake.body_id.as_str(),
                selected.state_root.as_os_str().len(),
            )
            .ok_or_else(|| "Body State initialization has no qualified preparation receipt".into())
        }
        conduit_std_offers::JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION
        | conduit_std_offers::JSON_SNAPSHOT_READ_IMPLEMENTATION => {
            // The existing independently instrumented JSON profile includes
            // provider construction and actual Back expected-reference storage.
            (conduit_std_offers::JSON_SNAPSHOT_PREPARATION_BYTES as usize)
                .checked_add(conduit_core::MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES)
                .ok_or_else(|| "Body JSON provider and Back backing overflow".into())
        }
        super::super::residence::RECORDING_IMPLEMENTATION => {
            let mut memory = gear
                .resources
                .iter()
                .filter(|r| r.class_id.as_str() == conduit_core::RUNTIME_MEMORY_RESOURCE_CLASS);
            let selected = memory.next().ok_or("recording memory binding absent")?;
            if memory.next().is_some()
                || selected.protected.is_some()
                || selected.compute.is_some()
                || selected.content.is_some()
            {
                return Err("recording memory binding is not exact".into());
            }
            (selected.units as usize)
                .checked_add(conduit_core::MAXIMUM_RESOURCE_REFERENCE_ENCODED_BYTES)
                .ok_or_else(|| "recording backing overflow".into())
        }
        conduit_std_offers::PURE_EXPRESSION_LOCAL_IMPLEMENTATION => {
            let receipt =
                crate::flow_activation::PreparedLocalExpressionBack::qualified_program_storage(
                    gear,
                )?;
            // Offer reconstruction is deliberately a separate owning receipt;
            // the evaluator/input/output envelope is not a substitute for it.
            crate::flow_activation::PreparedLocalExpressionBack::qualified_preparation_backing_bound(
                gear, &receipt,
            )
        }
        _ => Err("Back has no selected Body residence memory model".into()),
    }
}
pub(super) fn prepare_bound(
    bytes: &mut usize,
    request: &BodyRunRequest<'_>,
    selected: BodyExecutionResidence<'_>,
    inputs: &[ExternalForeInput],
) -> Result<(), String> {
    selected.validate()?;
    if request.plan.plots.len() != 1 || request.plan.plots[0].plan.fragments.len() != 1 {
        return Err("selected Body file profile requires one exact local partition".into());
    }
    let fragment = &request.plan.plots[0].plan.fragments[0];
    if fragment.states.len() != 1
        || !request.plan.plots[0].plan.activations.is_empty()
        || fragment.placements.iter().any(|gear| !supports_back(gear))
    {
        return Err(
            "selected Body file profile requires one State and only qualified local Backs".into(),
        );
    }
    let json = fragment
        .placements
        .iter()
        .filter(|gear| {
            matches!(
                gear.implementation_id.as_str(),
                conduit_std_offers::JSON_SNAPSHOT_READ_IMPLEMENTATION
                    | conduit_std_offers::JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION
                    | super::super::residence::RECORDING_IMPLEMENTATION
            )
        })
        .count();
    let expressions = fragment
        .placements
        .iter()
        .filter(|gear| {
            gear.implementation_id.as_str()
                == conduit_std_offers::PURE_EXPRESSION_LOCAL_IMPLEMENTATION
        })
        .count();
    if json > 1 || expressions > 1 || inputs.len() > 64 || fragment.fore_ports.len() > 64 {
        return Err("selected Body file profile extent exceeded".into());
    }
    #[cfg(target_os = "linux")]
    if selected.json_snapshot.is_some() != (json == 1) {
        return Err("selected Body JSON operation and retained residence differ".into());
    }
    add(
        bytes,
        array::<Option<crate::state_value::InstalledDurableStateHost>>(fragment.placements.len())?,
    )?;
    add(bytes, super::super::super::external_fore_feeder::PreparedForeInputs::finite_preparation_backing_bound(
        inputs.len(), fragment.fore_ports.len()).ok_or("Body finite Fore table overflow")?)?;
    Ok(())
}

// The existing Tick receipt continues to refuse content-bearing bindings.
pub(super) fn reservation_backing(
    ledger: &KernelResourceLedger,
    plans: &[(&conduit_core::Plan, bool)],
    selected: bool,
) -> Result<usize, String> {
    if selected {
        ledger.body_residence_reservation_backing_bytes(plans)
    } else {
        ledger.tick_reservation_backing_bytes(plans)
    }
}
