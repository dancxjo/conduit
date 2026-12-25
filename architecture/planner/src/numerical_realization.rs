//! Numerical certificates gate the existing realization selector before ranking.
use crate::prelude::*;
use crate::{PlannerError, MAXIMUM_REALIZATION_DECISION_RECORDS};
use conduit_core::{
    CapabilityOffer, ExactNumericWork, HostAdvertisement, KindSemanticLaw, NumericalDemandPolicy,
    NumericalRealizationRefusal, NumericalRealizationRequest, PreparedNumericalRealization,
    NUMERICAL_DEMAND_KEY,
};
use conduit_plot::CheckedGear;
pub(crate) mod routed;

pub(crate) const VERIFICATION_WORK: u64 = 100_000_000;
pub(crate) fn is_profile(profile: &conduit_core::KindId) -> bool {
    *profile == conduit_core::numerical_realization_profile()
}
struct Requests {
    legacy: Vec<NumericalRealizationRequest>,
    demand: Option<NumericalDemandPolicy>,
}
#[inline(never)]
fn requests(gear: &CheckedGear) -> Result<Requests, PlannerError> {
    parse_requests(&gear.gear_id, &gear.semantic_contract, &gear.configuration)
}
#[inline(never)]
fn parse_requests(
    id: &conduit_core::GearId,
    contract: &conduit_core::KindSemanticContract,
    configuration: &[conduit_core::ConfigurationEntry],
) -> Result<Requests, PlannerError> {
    let mut result = Requests {
        legacy: Vec::new(),
        demand: None,
    };
    for law in &contract.laws {
        let KindSemanticLaw::RealizationRequirement {
            property_profile,
            configuration_key,
        } = law
        else {
            continue;
        };
        if !is_profile(property_profile) {
            continue;
        }
        let request = configuration
            .iter()
            .find(|entry| entry.key == *configuration_key)
            .and_then(|entry| match &entry.value {
                conduit_core::ConfigurationValue::Structured(v) => Some(v),
                _ => None,
            })
            .ok_or_else(|| {
                PlannerError::InvalidHardRealizationRequirement(format!(
                    "gear '{}' lacks its typed numerical request",
                    id.as_str()
                ))
            })?;
        if configuration_key == NUMERICAL_DEMAND_KEY {
            if result.demand.is_some() {
                return Err(PlannerError::InvalidHardRealizationRequirement(format!(
                    "gear '{}' has duplicate numerical demand",
                    id.as_str()
                )));
            }
            result.demand = Some(
                NumericalDemandPolicy::from_configuration(
                    request,
                    &mut ExactNumericWork::new(VERIFICATION_WORK),
                )
                .map_err(|why| {
                    PlannerError::InvalidHardRealizationRequirement(format!(
                        "gear '{}' has invalid numerical demand: {why:?}",
                        id.as_str()
                    ))
                })?,
            );
            continue;
        }
        let request = NumericalRealizationRequest::from_configuration(
            request,
            &mut ExactNumericWork::new(VERIFICATION_WORK),
        )
        .map_err(|why| {
            PlannerError::InvalidHardRealizationRequirement(format!(
                "gear '{}' has invalid numerical requirements: {why:?}",
                id.as_str()
            ))
        })?;
        result.legacy.push(request);
    }
    if let Some(demand) = &result.demand {
        let [request] = result.legacy.as_slice() else {
            return Err(PlannerError::InvalidHardRealizationRequirement(format!(
                "gear '{}' requires one exact source request for numerical demand",
                id.as_str()
            )));
        };
        demand
            .maximum_error(request, &mut ExactNumericWork::new(VERIFICATION_WORK))
            .map_err(|why| {
                PlannerError::InvalidHardRealizationRequirement(format!(
                    "gear '{}' has invalid numerical demand: {why:?}",
                    id.as_str()
                ))
            })?;
    }
    Ok(result)
}
pub(crate) fn candidate_check(
    gear: &CheckedGear,
    offer: &CapabilityOffer,
) -> Result<Result<(), NumericalRealizationRefusal>, PlannerError> {
    if !has_requests(gear) {
        return if conduit_core::valid_realization_properties(&offer.realization_properties) {
            Ok(Ok(()))
        } else {
            Err(PlannerError::InvalidRealizationProperties(
                offer.capability_id.clone(),
            ))
        };
    }
    numerical_candidate_check(gear, offer)
}
fn has_requests(gear: &CheckedGear) -> bool {
    gear.semantic_contract.laws.iter().any(|law| {
        matches!(law, KindSemanticLaw::RealizationRequirement { property_profile, .. }
            if is_profile(property_profile))
    })
}
// Exact numerical certificates carry substantial bounded scratch. Keep that
// frame out of ordinary candidates without a numerical realization requirement.
#[inline(never)]
fn numerical_candidate_check(
    gear: &CheckedGear,
    offer: &CapabilityOffer,
) -> Result<Result<(), NumericalRealizationRefusal>, PlannerError> {
    let requests = requests(gear)?;
    if !conduit_core::valid_realization_properties(&offer.realization_properties) {
        return Err(PlannerError::InvalidRealizationProperties(
            offer.capability_id.clone(),
        ));
    }
    if requests.legacy.is_empty() {
        return Ok(Ok(()));
    }
    let Some(property) = offer
        .realization_properties
        .iter()
        .find(|property| is_profile(property.profile()))
    else {
        return Ok(Err(NumericalRealizationRefusal::InvalidCertificate));
    };
    let mut work = ExactNumericWork::new(VERIFICATION_WORK);
    let prepared = match PreparedNumericalRealization::from_property(property, &mut work) {
        Ok(prepared) => prepared,
        Err(why) => return Ok(Err(why)),
    };
    for request in &requests.legacy {
        let admission = if let Some(demand) = &requests.demand {
            demand
                .admits(request, &prepared, &mut work)
                .map_err(NumericalRealizationRefusal::from)
        } else {
            prepared.admits(request, &mut work)
        };
        if let Err(why) = admission {
            return Ok(Err(why));
        }
    }
    Ok(Ok(()))
}
pub(crate) fn filter_candidates<T, F>(
    gear: &CheckedGear,
    candidates: Vec<T>,
    fields: F,
) -> Result<Vec<T>, PlannerError>
where
    F: for<'a> Fn(&'a T) -> (&'a HostAdvertisement, &'a CapabilityOffer),
{
    if !has_requests(gear) {
        return Ok(candidates);
    }
    // Preserve request-validation errors before the candidate-count refusal.
    requests(gear)?;
    if candidates.len() > MAXIMUM_REALIZATION_DECISION_RECORDS {
        return Err(PlannerError::PlannerLimitExceeded(
            "numeric candidate evidence bound".into(),
        ));
    }
    let mut admitted = Vec::new();
    let mut reasons = Vec::new();
    for candidate in candidates {
        let (_, offer) = fields(&candidate);
        match candidate_check(gear, offer)? {
            Ok(()) => admitted.push(candidate),
            Err(why) => reasons.push((offer.capability_id.clone(), why)),
        }
    }
    if admitted.is_empty() {
        return Err(PlannerError::HardRealizationRequirementUnsatisfied(
            format!(
                "gear '{}' has no precision-safe numerical realization: {reasons:?}",
                gear.gear_id.as_str()
            ),
        ));
    }
    Ok(admitted)
}

#[cfg(test)]
#[path = "numerical_realization_tests.rs"]
mod tests;
