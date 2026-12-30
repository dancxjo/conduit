//! Source-specific numerical offers and the initialized std factory binding.
use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::*;
use conduit_kernel::HostedValueStore;
use conduit_semantic_catalog::{NumericalRealizationBack, NUMERICAL_REALIZE_KIND};
const EXACT: &str = "conduit.std/numeric-rational@1";
const INTEGER: &str = "conduit.std/numeric-outward-i64@1";
const FLOAT: &str = "conduit.std/numeric-binary64-nearest@1";
const ENCLOSED: &str = "conduit.std/numeric-enclosed-binary64-nearest@1";
const PROFILE: &str = "conduit.std/prepared-numerical-receipt@1";
const WORK: u64 = 100_000_000;
pub(super) static EXACT_FACTORY: BackFactory = BackFactory {
    implementation_id: EXACT,
    budget,
    prepare,
};
pub(super) static INTEGER_FACTORY: BackFactory = BackFactory {
    implementation_id: INTEGER,
    budget,
    prepare,
};
pub(super) static FLOAT_FACTORY: BackFactory = BackFactory {
    implementation_id: FLOAT,
    budget,
    prepare,
};
pub(super) static ENCLOSED_FACTORY: BackFactory = BackFactory {
    implementation_id: ENCLOSED,
    budget,
    prepare,
};
fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(&mut out, "{byte:02x}").unwrap();
    }
    out
}
fn compiled_artifact() -> String {
    hex(&semantic_digest(
        "numeric/compiled-std-back@1",
        concat!(
            include_str!("numerical_back.rs"),
            include_str!("../../../../semantics/catalog/src/numerical_realization.rs"),
            include_str!("../../../../semantics/catalog/src/numerical_realization/embedded.rs"),
            include_str!("../../../../semantics/catalog/src/numerical_realization_back.rs"),
            include_str!("../../../../semantics/catalog/numerical/types.conduit"),
            include_str!("../../../../semantics/catalog/numerical/demand-types.conduit"),
            include_str!("../../../../architecture/core/src/exact_numeric/realization.rs"),
            include_str!("../../../../architecture/core/src/exact_numeric/realization/demand.rs"),
            include_str!(
                "../../../../architecture/core/src/exact_numeric/realization/demand/codec.rs"
            ),
            include_str!("../../../../architecture/core/src/exact_numeric/enclosed_binary64.rs"),
            include_str!("../../../../architecture/core/src/exact_numeric/realization/enclosed.rs"),
            include_str!(
                "../../../../architecture/core/src/exact_numeric/realization/codec/enclosed.rs"
            ),
            include_str!("../../../../architecture/core/src/exact_numeric/symbolic.rs"),
            include_str!("../../../../architecture/core/src/exact_numeric/symbolic/enclosure.rs"),
            include_str!(
                "../../../../architecture/core/src/exact_numeric/symbolic/enclosure/interval.rs"
            ),
            include_str!(
                "../../../../architecture/core/src/exact_numeric/symbolic/enclosure/pi.rs"
            ),
            include_str!("../../../../architecture/core/src/exact_numeric/realization/codec.rs"),
            include_str!(
                "../../../../architecture/core/src/exact_numeric/realization/codec/float.rs"
            ),
            include_str!("../../../../architecture/core/src/exact_numeric/binary64.rs"),
            include_str!("../../../../architecture/core/src/exact_numeric/binary64/tininess.rs"),
            include_str!("../../../../architecture/core/src/exact_numeric/binary64/algorithm.rs"),
            include_str!("../../../../architecture/core/src/exact_numeric/rational/binary64.rs"),
            include_str!("../../../../architecture/core/src/exact_numeric/enclosure.rs"),
            include_str!("../../../../architecture/core/src/exact_numeric.rs"),
            include_str!("../../../../architecture/core/src/exact_numeric/natural.rs"),
            include_str!("../../../../architecture/core/src/exact_numeric/rational.rs")
        )
        .as_bytes(),
    ))
}

fn offer(prepared: &PreparedNumericalRealization) -> Result<CapabilityOffer, String> {
    let implementation = match prepared.algorithm() {
        NumericalAlgorithm::ExactRational => EXACT,
        NumericalAlgorithm::OutwardI64 => INTEGER,
        NumericalAlgorithm::Binary64 {
            rounding: Binary64Rounding::NearestTiesEven,
        } => FLOAT,
        NumericalAlgorithm::EnclosedBinary64 {
            rounding: Binary64Rounding::NearestTiesEven,
        } => ENCLOSED,
        _ => return Err("std numerical rounding strategy is not installed".into()),
    };
    let property = prepared
        .property()
        .map_err(|why| format!("numeric certificate: {why:?}"))?;
    let source_identity = hex(&semantic_digest(
        "numeric/prepared-std-offer@1",
        property.canonical_value(),
    ));
    // These bytes describe this compiled strategy, independently of every
    // request, caller, admission and current Host generation.
    static ARTIFACT: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let artifact = ARTIFACT.get_or_init(compiled_artifact);
    let mut offer = BackOfferBuilder::new(
        conduit_semantic_catalog::numerical_realize_semantic_contract(),
        Back {
            capability_id: format!("{implementation}/{source_identity}").into(),
            execution_profile_id: PROFILE.into(),
            implementation_id: implementation.into(),
            artifact_id: format!("sha256:{artifact}").into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build();
    offer.realization_properties = vec![property];
    Ok(offer)
}
pub(crate) fn owns_offer(offer: &CapabilityOffer) -> bool {
    offer.implementation.execution_profile_id.as_str() == PROFILE
        && matches!(
            offer.implementation.implementation_id.as_str(),
            EXACT | INTEGER | FLOAT | ENCLOSED
        )
}
/// Prepare the finite supported realizations of one exact source, independently
/// of the consumer's tolerance. The ordinary planner applies that tolerance.
pub(crate) fn offers(
    request: &NumericalRealizationRequest,
    demand: &NumericalDemandPolicy,
) -> Result<Vec<CapabilityOffer>, String> {
    let maximum = demand
        .maximum_error(request, &mut ExactNumericWork::new(WORK))
        .map_err(|why| format!("numeric demand: {why:?}"))?;
    let symbolic = [NumericalAlgorithm::EnclosedBinary64 {
        rounding: Binary64Rounding::NearestTiesEven,
    }];
    let rational = [
        NumericalAlgorithm::ExactRational,
        NumericalAlgorithm::OutwardI64,
        NumericalAlgorithm::Binary64 {
            rounding: Binary64Rounding::NearestTiesEven,
        },
    ];
    let algorithms = if request.source().as_rational().is_none() {
        symbolic.as_slice()
    } else {
        rational.as_slice()
    };
    let mut result = vec![];
    let mut refusals = vec![];
    for &algorithm in algorithms {
        if let Err(why) = demand.allows_algorithm(algorithm) {
            refusals.push(format!("{algorithm:?}: {why:?}"));
            continue;
        }
        if PreparedNumericalRealization::closed_retained_payload_bound(request.source(), algorithm)
            > demand.admitted_backing()
        {
            refusals.push(format!("{algorithm:?}: Backing"));
            continue;
        }
        let limit = if matches!(
            algorithm,
            NumericalAlgorithm::ExactRational | NumericalAlgorithm::OutwardI64
        ) {
            ExactRational::ONE
        } else {
            maximum
        };
        match PreparedNumericalRealization::prepare(
            request.source(),
            algorithm,
            limit,
            &mut ExactNumericWork::new(demand.admitted_work().min(WORK)),
        ) {
            Ok(prepared) => {
                match demand.admits(request, &prepared, &mut ExactNumericWork::new(WORK)) {
                    Ok(()) => result.push(offer(&prepared)?),
                    Err(why) => refusals.push(format!("{algorithm:?}: {why:?}")),
                }
            }
            Err(why) => refusals.push(format!("{algorithm:?}: {why:?}")),
        }
    }
    if result.is_empty() {
        return Err(format!(
            "std numerical demand has no eligible realization: {refusals:?}"
        ));
    }
    Ok(result)
}
#[cfg(test)]
thread_local! { static CERTIFICATION_CALLS: std::cell::Cell<[u64;4]> = const { std::cell::Cell::new([0;4]) }; }
#[cfg(test)]
pub(super) fn count_certification(stage: usize) {
    CERTIFICATION_CALLS.with(|c| {
        let mut counts = c.get();
        counts[stage] += 1;
        c.set(counts);
    });
}
#[cfg(test)]
fn certification_calls() -> [u64; 4] {
    CERTIFICATION_CALLS.with(std::cell::Cell::get)
}
pub(super) fn admitted(gear: &PlannedGear) -> Result<NumericalRealizationBack, String> {
    if gear.kind_id.as_str() != NUMERICAL_REALIZE_KIND {
        return Err("wrong numerical Kind".into());
    }
    let property = gear
        .realization_properties
        .iter()
        .find(|p| *p.profile() == numerical_realization_profile())
        .ok_or("numeric certificate missing")?;
    #[cfg(test)]
    count_certification(0);
    let selected =
        PreparedNumericalRealization::from_property(property, &mut ExactNumericWork::new(WORK))
            .map_err(|why| format!("numeric certificate: {why:?}"))?;
    validate_recorded_closed_numerical_offer(gear, &selected)?;
    #[cfg(test)]
    count_certification(2);
    NumericalRealizationBack::prepare(gear, selected.algorithm())
}
/// Independently reconstruct the reviewed installed closed strategy and its
/// exact recorded offer identity from an already decoded numerical certificate.
/// This is pure evidence revalidation, not live Host advertisement/admission,
/// resource possession, or permission to execute an historical artifact.
pub fn validate_recorded_closed_numerical_offer(
    gear: &PlannedGear,
    selected: &PreparedNumericalRealization,
) -> Result<(), String> {
    if selected.admitted_limb_work() > WORK {
        return Err("numeric selected admitted work exceeds host cap".into());
    }
    let (request, demand) = conduit_semantic_catalog::numerical_realize_configuration(
        gear.kind_contract_revision.as_str(),
        &gear.configuration,
        &mut ExactNumericWork::new(WORK),
    )?;
    demand
        .admits(&request, selected, &mut ExactNumericWork::new(WORK))
        .map_err(|why| format!("numeric selected demand: {why:?}"))?;
    if PreparedNumericalRealization::closed_retained_payload_bound(
        selected.source(),
        selected.algorithm(),
    ) > demand.admitted_backing()
    {
        return Err("numeric selected certificate backing exceeds demand".into());
    }
    #[cfg(test)]
    count_certification(1);
    let expected = PreparedNumericalRealization::prepare(
        selected.source(),
        selected.algorithm(),
        selected.prepared_error_limit(),
        &mut ExactNumericWork::new(selected.admitted_limb_work()),
    )
    .map_err(|why| format!("numeric installed strategy: {why:?}"))?;
    let offer = offer(&expected)?;
    if gear.kind_id != offer.kind_id
        || gear.kind_contract_revision != offer.kind_contract_revision
        || gear.inputs != offer.inputs
        || gear.outputs != offer.outputs
        || gear.semantic_contract != offer.semantic_contract
        || gear.host_calls != offer.host_calls
        || !gear.resources.is_empty()
        || !gear.authority.is_empty()
        || gear.base.is_some()
        || !gear.terminal_transductions.is_empty()
        || gear.capability_id != offer.capability_id
        || gear.execution_profile_id != offer.implementation.execution_profile_id
        || gear.implementation_id != offer.implementation.implementation_id
        || gear.artifact_id != offer.implementation.artifact_id
        || gear.realization_properties != offer.realization_properties
        || gear.limits != offer.limits
    {
        return Err("planned numerical offer differs from initialized std Back".into());
    }
    Ok(())
}
fn budget(gear: &PlannedGear) -> Result<BackBudget, String> {
    let back = admitted(gear)?;
    Ok(receipt_budget(back.result_bytes().len()))
}
pub(super) fn receipt_budget(bytes: usize) -> BackBudget {
    let bytes = bytes as u32;
    BackBudget {
        value_items: 1,
        value_bytes: bytes,
        host_requests: 0,
        sign_items: 8,
        maximum_value_bytes: bytes,
    }
}
fn prepare(gear: &PlannedGear, _: &mut HostedValueStore) -> Result<InstalledBack, String> {
    Ok(InstalledBack::Numerical(admitted(gear)?))
}

#[cfg(test)]
#[path = "numerical_back_tests.rs"]
mod tests;

#[cfg(test)]
mod routed_cost_tests;

#[cfg(all(test, unix))]
mod cost_tests;

#[cfg(test)]
mod pair_tests;
