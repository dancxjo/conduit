//! Source-specific offers bind existing installed evaluators before planning.
use crate::{normalize_capability_offers, StdHost};
use conduit_core::{CapabilityOffer, ConfigurationValue, OfferGeneration};
use conduit_plot::{ExpandedCanonicalPlot, PortableExpressionProgram};

pub(crate) const OWNED: &str = "std/source-expression/";
pub(crate) const CHECKED_PROFILE: &str = "std/pure-expression-checked-integer@1";
const CHECKED_ARTIFACT: &str = "conduit-plot/checked-integer-evaluator@1";
const MAXIMUM_OFFERS: usize = 32;

impl StdHost {
    /// Prepare at most 32 additional expression realizations from checked Source.
    /// The checked tape is offered where eligible; other supported programs use
    /// the reference Back with checked integers for unattested proof hints.
    /// Selection never changes during Play.
    /// Custom offers survive replacement of this Host's previous source batch.
    /// Refusal leaves the advertisement, generation and resource ledger intact.
    pub fn prepare_expression_realizations(
        &mut self,
        plot: &ExpandedCanonicalPlot,
    ) -> Result<(), String> {
        self.prepare_expressions(plot, None, None)
    }

    /// Product Source preparation may recover a missing Native declaration
    /// from the exact checked document or its admitted startup catalogue.
    pub fn prepare_source_expression_realizations(
        &mut self,
        plot: &ExpandedCanonicalPlot,
        checked: &conduit_plot::CheckedSyntaxDocument,
        startup: &conduit_plot::StartupCatalog,
    ) -> Result<(), String> {
        if plot.source_document_id != checked.source_document_id {
            return Err("expression Source witness identity mismatch".into());
        }
        self.prepare_expressions(plot, None, Some((checked, startup)))
    }
    /// Select checked arithmetic with independently replayed Native input and output declarations.
    pub fn prepare_native_expression_realizations(
        &mut self,
        plot: &ExpandedCanonicalPlot,
        witnesses: &[&conduit_plot::NativeLawWitness],
    ) -> Result<(), String> {
        if witnesses.len() > 64 {
            return Err("native expression root capacity".into());
        }
        self.prepare_expressions(plot, Some(witnesses), None)
    }
    fn prepare_expressions(
        &mut self,
        plot: &ExpandedCanonicalPlot,
        witnesses: Option<&[&conduit_plot::NativeLawWitness]>,
        source: Option<(
            &conduit_plot::CheckedSyntaxDocument,
            &conduit_plot::StartupCatalog,
        )>,
    ) -> Result<(), String> {
        plot.validate_expansion()
            .map_err(|why| format!("expression source identity: {why}"))?;
        if !plot
            .gears
            .iter()
            .any(|gear| expression_filter(gear).is_some())
            && !self.advertisement.capabilities.iter().any(owns)
        {
            return Ok(());
        }
        self.kernel_resources.require_reference_reconfiguration()?;
        if !self.kernel_resources.is_idle() {
            return Err("expression offers cannot change active reservations".into());
        }
        let mut advertisement = self.advertisement.clone();
        advertisement.capabilities.retain(|offer| !owns(offer));
        let mut additional = 0;
        for gear in &plot.gears {
            let Some(filter) = expression_filter(gear) else {
                continue;
            };
            let [entry] = gear.configuration.as_slice() else {
                return Err("expression source requires one exact program".into());
            };
            let ("program", ConfigurationValue::Text(encoded)) = (entry.key.as_str(), &entry.value)
            else {
                return Err("expression source requires its canonical program".into());
            };
            let program = PortableExpressionProgram::from_canonical_hex(encoded)
                .map_err(|why| format!("expression source program: {why:?}"))?;
            let temporal = gear
                .inputs
                .first()
                .ok_or("expression input missing")?
                .temporal;
            let qualified = !filter
                && matches!(
                    program.root.operation,
                    conduit_plot::PortableExpressionOperation::QualifiedQuantity { .. }
                );
            let qualified_consumer =
                !filter && super::qualified::consumer_contract(&program).is_some();
            let baseline = if qualified {
                super::qualified::offer(&program, temporal)?
            } else if qualified_consumer {
                super::qualified::consumer_offer(&program, temporal)?
            } else {
                if filter {
                    conduit_std_offers::pure_filter_std_offer(&program, temporal)
                } else {
                    conduit_std_offers::pure_expression_std_offer(&program, temporal)
                }
                .map_err(|why| format!("expression source contract: {why:?}"))?
            };
            if !gear.accepts_realization(&baseline) {
                return Err("expression program differs from its checked Kind/Fore".into());
            }
            if advertisement
                .capabilities
                .iter()
                .any(|offer| gear.accepts_realization(offer))
            {
                if witnesses.is_some()
                    && advertisement
                        .capabilities
                        .iter()
                        .any(|o| gear.accepts_realization(o) && !owns(o))
                {
                    return Err(
                        "custom expression offer shadows requested Native validation".into(),
                    );
                }
                continue;
            }
            if additional == MAXIMUM_OFFERS {
                return Err("std expression source preparation exceeds 32 offers".into());
            }
            let offer = if qualified || qualified_consumer {
                if witnesses.is_some() {
                    return Err(
                        "qualified expression does not admit Native witness selection".into(),
                    );
                }
                baseline
            } else {
                match witnesses {
                    Some(roots) => native::offer(&program, baseline, roots)?,
                    None => match automatic_offer(&program, baseline.clone()) {
                        Ok(offer) => offer,
                        Err(why)
                            if !filter
                                && why
                                    == "std/source-expression/native-law-witness-unavailable@1" =>
                        {
                            let Some((checked, startup)) = source else {
                                return Err(why);
                            };
                            native::source_offer(&program, baseline, checked, startup)?
                        }
                        Err(why) => return Err(why),
                    },
                }
            };
            advertisement.capabilities.push(offer);
            additional += 1;
        }
        if advertisement.capabilities == self.advertisement.capabilities {
            return Ok(());
        }
        normalize_capability_offers(&mut advertisement.capabilities)?;
        if advertisement.capabilities == self.advertisement.capabilities {
            return Ok(());
        }
        advertisement.offer_generation = OfferGeneration(
            advertisement
                .offer_generation
                .0
                .checked_add(1)
                .ok_or("expression offer generation exhausted")?,
        );
        let ledger = self.kernel_resources.replacement_for(&advertisement)?;
        self.advertisement = advertisement;
        self.kernel_resources = ledger;
        Ok(())
    }
}

fn expression_filter(gear: &conduit_plot::CheckedGear) -> Option<bool> {
    let kind = gear.kind_id.as_str();
    if kind.starts_with("conduitese/pure-filter/") {
        Some(true)
    } else if kind.starts_with("conduitese/pure-expression/") {
        Some(false)
    } else {
        None
    }
}

fn owns(offer: &CapabilityOffer) -> bool {
    use conduit_std_offers::*;
    if !offer.capability_id.as_str().starts_with(OWNED) {
        return false;
    }
    let qualified_artifact = match offer.implementation.execution_profile_id.as_str() {
        super::qualified::PROFILE => Some(super::qualified::artifact()),
        super::qualified::CONSUMER_PROFILE => Some(super::qualified::consumer_artifact()),
        _ => None,
    };
    if let Some(artifact) = qualified_artifact {
        return offer.implementation.implementation_id.as_str()
            == PURE_EXPRESSION_STD_IMPLEMENTATION
            && offer.implementation.artifact_id == artifact;
    }
    matches!(
        (
            offer.implementation.implementation_id.as_str(),
            offer.implementation.execution_profile_id.as_str(),
            offer.implementation.artifact_id.as_str()
        ),
        (
            PURE_EXPRESSION_STD_IMPLEMENTATION,
            PURE_EXPRESSION_STD_PROFILE,
            PURE_EXPRESSION_STD_ARTIFACT
        ) | (
            PURE_EXPRESSION_STD_IMPLEMENTATION,
            native::PROFILE,
            native::ARTIFACT
        ) | (
            PURE_EXPRESSION_STD_IMPLEMENTATION,
            CHECKED_PROFILE,
            CHECKED_ARTIFACT
        ) | (
            PURE_FILTER_STD_IMPLEMENTATION,
            CHECKED_PROFILE,
            CHECKED_ARTIFACT
        ) | (
            PURE_EXPRESSION_STD_IMPLEMENTATION,
            PURE_EXACT_QUANTITY_STD_PROFILE,
            PURE_EXACT_QUANTITY_STD_ARTIFACT
        ) | (
            PURE_FILTER_STD_IMPLEMENTATION,
            PURE_FILTER_STD_PROFILE,
            PURE_FILTER_STD_ARTIFACT
        ) | (
            PURE_SCALAR_TAPE_STD_IMPLEMENTATION,
            PURE_SCALAR_TAPE_STD_PROFILE,
            PURE_SCALAR_TAPE_STD_ARTIFACT
        )
    )
}

pub(crate) fn automatic_offer(
    program: &PortableExpressionProgram,
    baseline: CapabilityOffer,
) -> Result<CapabilityOffer, String> {
    let filter = baseline.kind_contract_revision.as_str() == conduit_plot::PURE_FILTER_REVISION;
    if !filter && native::numerical_source_projection(program) {
        return native::numerical_source_offer(program, baseline);
    }
    let temporal = baseline
        .inputs
        .first()
        .ok_or("expression input missing")?
        .temporal;
    let mut offer = if !filter {
        match conduit_std_offers::pure_scalar_tape_std_offer(program, temporal) {
            Ok(tape) => {
                reference_validation::check(program)?;
                tape
            }
            Err(why) => prepared_reference(program, baseline, &why)?,
        }
    } else {
        prepared_reference(program, baseline, "scalar-tape/filter-contract@1")?
    };
    offer.capability_id = format!("{OWNED}{}", offer.kind_id.as_str()).into();
    Ok(offer)
}

fn prepared_reference(
    program: &PortableExpressionProgram,
    mut offer: CapabilityOffer,
    tape_refusal: &str,
) -> Result<CapabilityOffer, String> {
    if reference_validation::check(program)? {
        conduit_plot::PreparedPortableExpressionEvaluator::new_checked_arithmetic(program)
            .map_err(|why| format!("checked integer evaluator refused: {why:?}"))?;
        offer.implementation.execution_profile_id = CHECKED_PROFILE.into();
        offer.implementation.artifact_id = CHECKED_ARTIFACT.into();
    } else if let Some(exact) = (offer.kind_contract_revision.as_str()
        != conduit_plot::PURE_FILTER_REVISION)
        .then(|| {
            conduit_std_offers::pure_exact_quantity_std_offer(program, offer.inputs[0].temporal)
                .ok()
        })
        .flatten()
    {
        offer = exact;
    } else {
        conduit_plot::PreparedPortableExpressionEvaluator::new(program)
            .map_err(|why| format!("std source expression profile refused: {why:?}"))?;
    }
    offer
        .realization_properties
        .push(selection_evidence::property(tape_refusal)?);
    offer
        .realization_properties
        .sort_by(|a, b| a.profile().cmp(b.profile()));
    Ok(offer)
}

pub(crate) mod native;
#[cfg(test)]
mod plan_evidence_tests;
mod reference_validation;
mod selection_evidence;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod atan2_role_tests;
