//! Preparing the ordinary comparator from selected enclosure offers.
use super::back::InstalledBack;
use super::enclosure_comparison_cords::enclosure_producers;
use super::factory::{BackBudget, BackFactory};
use crate::numerical_host::enclosure_step::{ENCLOSURE_TOTAL_WORK, ENCLOSURE_WORK};
use conduit_core::*;
use conduit_semantic_catalog::*;

#[path = "../numerical_host/enclosure_comparison_step.rs"]
mod step;
pub(super) use step::EnclosureComparisonBack;

const PROFILE: &str = "std/verified-enclosure-comparison@1";
pub(super) const IMPLEMENTATION: &str = "conduit.std/enclosure-comparison@1";
const WORK: u64 = 2 * ENCLOSURE_TOTAL_WORK + 8 * MATHEMATICAL_VALUE_VALIDATION_WORK;
const VERIFIER_BYTES: u32 = 131_072;
const RETAINED_BYTES: usize = 2 * VERIFIER_BYTES as usize + 16_384;

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: IMPLEMENTATION,
    budget,
    prepare: require_fragment,
};

fn budget(gear: &PlannedGear) -> Result<BackBudget, String> {
    verify_placement(gear)?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: ENCLOSURE_COMPARE_OUTPUT_MAX_BYTES,
        host_requests: 0,
        sign_items: 12,
        maximum_value_bytes: ENCLOSURE_COMPARE_OUTPUT_MAX_BYTES,
    })
}

fn require_fragment(
    _: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    Err("enclosure comparison preparation requires both sealed producer Cords".into())
}

pub(crate) fn validate_result_routes(fragment: &PlanFragment) -> Result<(), String> {
    // Reject permanent route shortage across the entire fragment before
    // preparing either verifier or reconstituting the selected offers.
    for gear in fragment
        .placements
        .iter()
        .filter(|gear| gear.implementation_id.as_str() == IMPLEMENTATION)
    {
        validate_output_extent(fragment, gear)?;
    }
    Ok(())
}

pub(crate) fn validate_fragment(fragment: &PlanFragment) -> Result<(), String> {
    validate_result_routes(fragment)?;
    let mut retained = 0usize;
    for gear in fragment
        .placements
        .iter()
        .filter(|gear| gear.implementation_id.as_str() == IMPLEMENTATION)
    {
        retained = retained
            .checked_add(RETAINED_BYTES)
            .filter(|&bytes| bytes <= RETAINED_BYTES * super::MAXIMUM_INSTALLED_NODES)
            .ok_or("enclosure comparison exceeds fragment backing ceiling")?;
        verify_placement(gear)?;
        for producer in enclosure_producers(fragment, gear)? {
            super::enclosure_back::admitted_requirements(producer)?;
        }
    }
    Ok(())
}

fn validate_output_extent(fragment: &PlanFragment, gear: &PlannedGear) -> Result<(), String> {
    let [output] = gear.outputs.as_slice() else {
        return Err("enclosure comparison requires exactly one result outlet".into());
    };
    let underfunded = |items, bytes| items == 0 || bytes < ENCLOSURE_COMPARE_OUTPUT_MAX_BYTES;
    let short_cord = fragment.connections.iter().any(|cord| {
        cord.source_placement_id == gear.placement_id
            && cord.source_port_id == output.port_id
            && cord.track == ConnectionTrack::Payload
            && cord.temporal == PortTemporal::Value
            && underfunded(cord.item_capacity, cord.byte_capacity)
    });
    if short_cord {
        return Err("enclosure comparison result Cord lacks its reserved extent".into());
    }
    let short_fore = fragment.fore_ports.iter().any(|fore| {
        fore.direction == PortDirection::Output
            && fore.placement_id == gear.placement_id
            && fore.gear_port_id == output.port_id
            && fore.track == ConnectionTrack::Payload
            && fore.temporal == PortTemporal::Value
            && underfunded(fore.item_capacity, fore.byte_capacity)
    });
    if short_fore {
        return Err("enclosure comparison result Fore lacks its reserved extent".into());
    }
    Ok(())
}

pub(crate) fn offer(configuration: &[ConfigurationEntry]) -> Result<CapabilityOffer, String> {
    enclosure_comparison_request(configuration)?;
    let ConfigurationValue::Structured(request) = &configuration[0].value else {
        unreachable!("validated comparison request")
    };
    let mut offer = BackOfferBuilder::new(
        enclosure_comparison_contract(),
        Back {
            capability_id: format!(
                "std/source-enclosure-compare/{}",
                hex(semantic_digest(ENCLOSURE_COMPARE_KIND, request.canonical_value()))
            ).into(),
            execution_profile_id: PROFILE.into(),
            implementation_id: IMPLEMENTATION.into(),
            artifact_id: format!(
                "sha256:{}",
                hex(semantic_digest(PROFILE, concat!(
                    include_str!("enclosure_comparison_back.rs"),
                    include_str!("enclosure_comparison_cords.rs"),
                    include_str!("../numerical_host/enclosure_comparison_step.rs"),
                    include_str!("../../../../semantics/catalog/src/numerical_realization/enclosure_comparison.rs"),
                    include_str!("../../../../architecture/core/src/exact_numeric/symbolic/enclosure/comparison.rs"),
                    include_str!("../../../../architecture/core/src/exact_numeric/symbolic/enclosure/evidence.rs"),
                ).as_bytes()))
            ).into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    ).build();
    offer.realization_properties = vec![request.clone(), bounds()?];
    offer
        .realization_properties
        .sort_by(|a, b| a.profile().cmp(b.profile()));
    Ok(offer)
}

pub(crate) fn owns_offer(offer: &CapabilityOffer) -> bool {
    offer.implementation.implementation_id.as_str() == IMPLEMENTATION
        && offer.implementation.execution_profile_id.as_str() == PROFILE
        && offer
            .capability_id
            .as_str()
            .starts_with("std/source-enclosure-compare/")
}

pub(super) fn verify_placement(gear: &PlannedGear) -> Result<(), String> {
    let expected = offer(&gear.configuration)?;
    if gear.kind_id != expected.kind_id
        || gear.kind_contract_revision != expected.kind_contract_revision
        || gear.capability_id != expected.capability_id
        || gear.execution_profile_id != expected.implementation.execution_profile_id
        || gear.implementation_id != expected.implementation.implementation_id
        || gear.artifact_id != expected.implementation.artifact_id
        || gear.inputs != expected.inputs
        || gear.outputs != expected.outputs
        || gear.limits != expected.limits
        || gear.semantic_contract != expected.semantic_contract
        || gear.realization_properties != expected.realization_properties
        || !gear.host_calls.is_empty()
        || !gear.resources.is_empty()
        || !gear.authority.is_empty()
        || gear.base.is_some()
        || !gear.realization_characteristics.is_empty()
        || !gear.pool_references.is_empty()
        || !gear.terminal_transductions.is_empty()
    {
        return Err("enclosure comparison placement differs from the bounded offer".into());
    }
    Ok(())
}

/// Called before Play with the ordinary fragment and with the existing
/// encloser admission check, which proves each exact selected offer.
pub(super) fn prepare(
    fragment: &PlanFragment,
    gear: &PlannedGear,
    checked_encloser: impl Fn(&PlannedGear) -> Result<MathematicalEnclosureRequirements, String>,
) -> Result<EnclosureComparisonBack, String> {
    validate_output_extent(fragment, gear)?;
    verify_placement(gear)?;
    let [left, right] = enclosure_producers(fragment, gear)?;
    let schema = mathematical_enclosure_type();
    let verifier = |producer| {
        PreparedMathematicalEnclosureVerifier::new(
            &schema,
            checked_encloser(producer)?,
            ENCLOSURE_TOTAL_WORK,
            VERIFIER_BYTES,
        )
        .map_err(|why| format!("enclosure comparison verifier: {why:?}"))
    };
    let request = enclosure_comparison_request(&gear.configuration)?;
    let comparison = PreparedEnclosureComparison::new(
        verifier(left)?,
        verifier(right)?,
        request.maximum_widths,
        WORK,
        request.comparison,
    )
    .map_err(|why| format!("enclosure comparison policy: {why:?}"))?;
    let ty = enclosure_comparison_result_type();
    let empty =
        StructuredInfoType::leaf(kind_id(EMPTY_INFO_ID)).map_err(|why| format!("{why:?}"))?;
    let mut outputs = [const { Vec::new() }; 7];
    for (tag, output) in ENCLOSURE_COMPARE_RESULTS.into_iter().zip(&mut outputs) {
        let payload =
            StructuredInfoValue::leaf(empty.clone(), vec![]).map_err(|why| format!("{why:?}"))?;
        *output = StructuredInfoValue::variant(ty.clone(), tag, payload)
            .and_then(|value| value.canonical_bytes())
            .map_err(|why| format!("{why:?}"))?;
    }
    EnclosureComparisonBack::new(
        comparison,
        outputs,
        WORK,
        ENCLOSURE_COMPARE_OUTPUT_MAX_BYTES,
        RETAINED_BYTES,
    )
    .map_err(str::to_owned)
}

fn bounds() -> Result<StructuredConfigurationValue, String> {
    let encode = || -> Result<_, StructuredInfoRefusal> {
        let integer = StructuredInfoType::leaf(kind_id("value/u64"))?;
        let fields = [
            ("maximum-enclosure-work-per-operand", ENCLOSURE_WORK),
            ("maximum-numerical-limb-work", WORK),
            ("maximum-retained-payload-bytes", RETAINED_BYTES as u64),
        ];
        let schema = StructuredInfoType::record(
            kind_id("std/enclosure-comparison-bounds@1"),
            fields
                .iter()
                .map(|(name, _)| StructuredFieldType::new(*name, integer.clone()))
                .collect::<Result<_, _>>()?,
        )?;
        let value = StructuredInfoValue::record(
            schema,
            fields
                .into_iter()
                .map(|(name, count)| {
                    StructuredFieldValue::new(
                        name,
                        StructuredInfoValue::leaf(integer.clone(), count.to_le_bytes().to_vec())?,
                    )
                })
                .collect::<Result<_, _>>()?,
        )?;
        Ok((
            value.value_type().profile()?.value_kind().clone(),
            value.canonical_bytes()?,
        ))
    };
    let (kind, bytes) = encode().map_err(|why| format!("comparison bounds: {why:?}"))?;
    StructuredConfigurationValue::new(kind, bytes).ok_or("invalid comparison bounds".into())
}

fn hex(bytes: [u8; 32]) -> String {
    use std::fmt::Write;
    let mut result = String::with_capacity(64);
    for byte in bytes {
        write!(result, "{byte:02x}").unwrap();
    }
    result
}

#[cfg(test)]
#[path = "enclosure_comparison_back_tests.rs"]
mod tests;
