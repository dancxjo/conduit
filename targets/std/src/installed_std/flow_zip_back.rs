//! Hosted identity validation for the shared prepared `flow/zip` Back.
use super::back::{BackBudget, BackFactory, InstalledBack};
pub(super) use conduit_composite::{FlowZipBack, FlowZipExactBack};
use conduit_core::{
    CheckedValueContract, ConfigurationValue, FrontValueLocation, PlannedGear, StructuredInfoType,
};
use core::num::NonZeroU16;

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::FLOW_ZIP_IMPLEMENTATION,
    budget,
    prepare,
};

fn exact_contracts(
    placement: &PlannedGear,
) -> Result<
    (
        &CheckedValueContract,
        &CheckedValueContract,
        &CheckedValueContract,
    ),
    String,
> {
    let contracts = placement.semantic_contract.value_contracts();
    let at = |location| {
        contracts
            .iter()
            .find(|entry| entry.location == location)
            .map(|entry| &entry.contract)
    };
    Ok((
        at(FrontValueLocation::Input(conduit_core::port_id("left")))
            .ok_or("flow/zip placement has no exact left value contract")?,
        at(FrontValueLocation::Input(conduit_core::port_id("right")))
            .ok_or("flow/zip placement has no exact right value contract")?,
        at(FrontValueLocation::Output(conduit_core::port_id("paired")))
            .ok_or("flow/zip placement has no exact paired value contract")?,
    ))
}

type PreparedZipSchemas = (
    Option<(StructuredInfoType, StructuredInfoType)>,
    Option<NonZeroU16>,
);

fn planned_schemas(placement: &PlannedGear) -> Result<PreparedZipSchemas, String> {
    let configuration = &placement.configuration;
    let (schemas, count) =
        if placement.kind_id.as_str() == conduit_semantic_catalog::FLOW_ZIP_EXACT_KIND {
            let [_, _, pairs] = configuration.as_slice() else {
                return Err("exact zip needs two schemas and a finite pair limit".into());
            };
            let ConfigurationValue::U64(bound) = pairs.value else {
                return Err("exact zip pair limit is not numeric".into());
            };
            let bound = u16::try_from(bound)
                .ok()
                .and_then(NonZeroU16::new)
                .filter(|_| pairs.key == "maximum-pairs")
                .ok_or("invalid exact zip pair limit")?;
            (2, Some(bound))
        } else {
            (configuration.len(), None)
        };
    let schemas = conduit_semantic_catalog::flow_zip_prepared_schemas(&configuration[..schemas])?;
    Ok((schemas, count))
}

fn validate(
    placement: &PlannedGear,
) -> Result<
    (
        &CheckedValueContract,
        &CheckedValueContract,
        &CheckedValueContract,
    ),
    String,
> {
    let (left, right, paired) = exact_contracts(placement)?;
    let (schemas, count) = planned_schemas(placement)?;
    let (expected, profile) = match (schemas, count) {
        (Some((left_type, right_type)), Some(count)) => (
            conduit_semantic_catalog::flow_zip_bounded_exact_semantic_contract(
                left,
                &left_type,
                right,
                &right_type,
                count.get(),
            ),
            conduit_std_offers::FLOW_ZIP_EXACT_EXECUTION_PROFILE,
        ),
        (Some((left_type, right_type)), None) => (
            conduit_semantic_catalog::flow_zip_schema_semantic_contract(
                left,
                &left_type,
                right,
                &right_type,
            ),
            conduit_std_offers::FLOW_ZIP_EXECUTION_PROFILE,
        ),
        (None, None) => (
            conduit_semantic_catalog::flow_zip_semantic_contract(left, right),
            conduit_std_offers::FLOW_ZIP_EXECUTION_PROFILE,
        ),
        (None, Some(_)) => return Err("missing exact zip schemas".into()),
    };
    let expected = expected.map_err(str::to_string)?;
    if left.maximum_bytes > conduit_std_offers::FLOW_ZIP_MAXIMUM_INPUT_BYTES
        || right.maximum_bytes > conduit_std_offers::FLOW_ZIP_MAXIMUM_INPUT_BYTES
        || placement.kind_id != expected.kind_id
        || placement.kind_contract_revision != expected.kind_contract_revision
        || placement.execution_profile_id.as_str() != profile
        || placement.implementation_id.as_str() != conduit_std_offers::FLOW_ZIP_IMPLEMENTATION
        || placement.artifact_id.as_str() != conduit_std_offers::FLOW_ZIP_ARTIFACT
        || placement.inputs != expected.inputs
        || placement.outputs != expected.outputs
        || placement.semantic_contract != expected.semantic_contract()
        || !placement.host_calls.is_empty()
        || (count.is_some()
            && (!placement.authority.is_empty()
                || !placement.resources.is_empty()
                || !placement.pool_references.is_empty()
                || !expected
                    .configuration
                    .iter()
                    .zip(&placement.configuration)
                    .all(|(field, value)| {
                        field.key == value.key && field.default_value == value.value
                    })))
    {
        return Err("planned flow/zip identity differs from its exact specialization".into());
    }
    Ok((left, right, paired))
}

fn budget(placement: &PlannedGear) -> Result<BackBudget, String> {
    let (left, right, paired) = validate(placement)?;
    let (_, count) = planned_schemas(placement)?;
    let sign_items = count
        .map_or(0, NonZeroU16::get)
        .checked_mul(8)
        .and_then(|items| items.checked_add(32))
        .ok_or("exact zip Sign capacity exceeds installed bounds")?;
    Ok(BackBudget {
        value_items: 3,
        value_bytes: left
            .maximum_bytes
            .checked_add(right.maximum_bytes)
            .and_then(|bytes| bytes.checked_add(paired.maximum_bytes))
            .ok_or("flow/zip prepared value budget overflows")?,
        host_requests: 0,
        sign_items,
        maximum_value_bytes: paired.maximum_bytes,
    })
}

fn prepare(
    placement: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    let (left, right, _) = validate(placement)?;
    let (schemas, count) = planned_schemas(placement)?;
    let back = match (schemas, count) {
        (Some((left_type, right_type)), Some(count)) => {
            let back = FlowZipExactBack::prepare_bounded(left, left_type, right, right_type, count)
                .map_err(|error| {
                    format!("cannot prepare exact flow/zip pair encoder: {error:?}")
                })?;
            return Ok(InstalledBack::FlowZipExact(back));
        }
        (Some((left_type, right_type)), None) => {
            FlowZipBack::prepare_typed_finite(left, left_type, right, right_type)
        }
        (None, None) => FlowZipBack::prepare(left, right),
        (None, Some(_)) => return Err("missing exact zip schemas".into()),
    }
    .map_err(|error| format!("cannot prepare flow/zip pair encoder: {error:?}"))?;
    Ok(InstalledBack::FlowZip(back))
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_core::{kind_id, TEXT_INFO_ID};
    use conduit_kernel::{scheduler::StepBack, PortId};

    #[test]
    fn closed_installed_inventory_preserves_both_terminal_contracts() {
        let left = CheckedValueContract {
            value_kind: kind_id(TEXT_INFO_ID),
            maximum_bytes: 16,
            constraints: vec![],
        };
        let right = CheckedValueContract {
            value_kind: kind_id("value/count"),
            maximum_bytes: 8,
            constraints: vec![],
        };
        let installed = InstalledBack::FlowZip(FlowZipBack::prepare(&left, &right).unwrap());
        let contracts = <InstalledBack as StepBack<2>>::terminal_transductions(&installed);
        assert_eq!(contracts[0].unwrap().input, PortId(0));
        assert_eq!(contracts[1].unwrap().input, PortId(1));
    }
}
