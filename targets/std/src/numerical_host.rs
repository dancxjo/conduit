//! Transactional source-specific offer preparation before the ordinary planner.
use crate::{installed_std, normalize_capability_offers, StdHost};
use conduit_core::{ExactNumericWork, OfferGeneration};
use conduit_plot::ExpandedCanonicalPlot;
pub(crate) mod coordinate_encoding;
pub(crate) mod coordinate_step;
mod each;
mod enclosure_encoding;
pub(crate) mod enclosure_step;
pub(crate) mod expressions;
pub(crate) mod ieee_encoding;
pub(crate) mod ieee_native;
pub(crate) mod ieee_step;
pub(crate) mod near_encoding;
pub(crate) mod near_step;
pub(crate) mod preparation_cache;
pub(crate) mod qualified;
impl StdHost {
    /// Initialize the finite numerical strategies supported by this std Host.
    /// This changes its advertised generation; plans must use the resulting
    /// advertisement. Active resource reservations fence reconfiguration.
    pub fn prepare_numerical_realizations(
        &mut self,
        plot: &ExpandedCanonicalPlot,
    ) -> Result<(), String> {
        self.prepare_numerical_batch(plot, None)
    }
    fn prepare_numerical_batch(
        &mut self,
        plot: &ExpandedCanonicalPlot,
        each: Option<conduit_core::CapabilityOffer>,
    ) -> Result<(), String> {
        let routed_marker = conduit_core::numerical_consumer_demand_profile();
        let has_consumer=plot.gears.iter().any(|gear|gear.semantic_contract.laws.iter().any(|law|matches!(law,conduit_core::KindSemanticLaw::RealizationRequirement{property_profile,..} if *property_profile==routed_marker)));
        let routed = if has_consumer {
            plot.validate_expansion()
                .map_err(|why| format!("numeric consumer Source identity: {why}"))?;
            conduit_planner::resolve_numerical_consumers(&plot.gears, &plot.connections)
                .map_err(|why| why.to_string())?
        } else {
            std::collections::BTreeMap::new()
        };
        let gears = plot
            .gears
            .iter()
            .filter(|gear| {
                gear.kind_id.as_str() == conduit_semantic_catalog::NUMERICAL_REALIZE_KIND
            })
            .take(33)
            .collect::<Vec<_>>();
        let ieee_gears = plot
            .gears
            .iter()
            .filter(|gear| {
                matches!(
                    gear.kind_id.as_str(),
                    conduit_semantic_catalog::IEEE_BINARY64_KIND
                        | conduit_semantic_catalog::IEEE_BINARY64_QUIET_KIND
                )
            })
            .take(33)
            .collect::<Vec<_>>();
        let near_gears = plot
            .gears
            .iter()
            .filter(|gear| {
                matches!(
                    gear.kind_id.as_str(),
                    conduit_semantic_catalog::NUMERICAL_NEAR_KIND
                        | conduit_semantic_catalog::ENCLOSED_NEAR_KIND
                )
            })
            .take(33)
            .collect::<Vec<_>>();
        let coordinate_gears = plot
            .gears
            .iter()
            .filter(|gear| {
                matches!(
                    gear.kind_id.as_str(),
                    conduit_semantic_catalog::QUANTITY_COORDINATES_KIND
                        | conduit_semantic_catalog::MATHEMATICAL_COORDINATES_KIND
                        | conduit_semantic_catalog::MATHEMATICAL_SINE_KIND
                        | conduit_semantic_catalog::CYCLIC_FREQUENCY_KIND
                )
            })
            .take(33)
            .collect::<Vec<_>>();
        let enclosure_gears = plot
            .gears
            .iter()
            .filter(|gear| {
                gear.kind_id.as_str() == conduit_semantic_catalog::MATHEMATICAL_ENCLOSE_KIND
            })
            .take(33)
            .collect::<Vec<_>>();
        let comparison_gears = plot
            .gears
            .iter()
            .filter(|gear| {
                gear.kind_id.as_str() == conduit_semantic_catalog::ENCLOSURE_COMPARE_KIND
            })
            .take(33)
            .collect::<Vec<_>>();
        if comparison_gears.is_empty()
            && enclosure_gears.is_empty()
            && coordinate_gears.is_empty()
            && each.is_none()
            && gears.is_empty()
            && ieee_gears.is_empty()
            && near_gears.is_empty()
            && !self.advertisement.capabilities.iter().any(|offer| {
                installed_std::owns_ieee_offer(offer)
                    || installed_std::owns_near_offer(offer)
                    || installed_std::owns_coordinate_offer(offer)
                    || installed_std::owns_enclosure_offer(offer)
                    || installed_std::owns_enclosure_comparison_offer(offer)
            })
        {
            return Ok(());
        }
        if gears.len()
            + ieee_gears.len()
            + near_gears.len()
            + coordinate_gears.len()
            + enclosure_gears.len()
            + comparison_gears.len()
            > 32
        {
            return Err("std numerical source preparation exceeds 32 instances".into());
        }
        if !has_consumer {
            plot.validate_expansion()
                .map_err(|why| format!("numeric source identity: {why}"))?;
        }
        self.kernel_resources.require_reference_reconfiguration()?;
        if !self.kernel_resources.is_idle() {
            return Err("numeric offers cannot change active reservations".into());
        }
        let mut advertisement = self.advertisement.clone();
        // Replace this Host's previous source batch while preserving other offers.
        advertisement.capabilities.retain(|offer| {
            !installed_std::owns_numerical_offer(offer)
                && !installed_std::owns_ieee_offer(offer)
                && !installed_std::owns_near_offer(offer)
                && !installed_std::owns_coordinate_offer(offer)
                && !installed_std::owns_enclosure_offer(offer)
                && !installed_std::owns_enclosure_comparison_offer(offer)
        });
        advertisement
            .capabilities
            .push(conduit_std_offers::numerical_face_std_offer());
        for gear in gears {
            let (request, demand) = conduit_semantic_catalog::numerical_realize_configuration(
                gear.kind_contract_revision.as_str(),
                &gear.configuration,
                &mut ExactNumericWork::new(100_000_000),
            )?;
            let cumulative = routed
                .get(&gear.gear_id)
                .map(|r| r.policy())
                .unwrap_or(&demand);
            advertisement
                .capabilities
                .extend(installed_std::numerical_offers(&request, cumulative)?);
        }
        for gear in ieee_gears {
            conduit_semantic_catalog::ieee_binary64_configuration(
                &gear.kind_id,
                &gear.configuration,
            )?;
            let offer = installed_std::ieee_offer(gear.kind_id.as_str())?;
            if !gear.accepts_realization(&offer) {
                return Err("ieee/source-kind-fore-differs@1".into());
            }
            advertisement.capabilities.push(offer);
        }
        for gear in near_gears {
            advertisement.capabilities.extend(
                self.numerical_preparation
                    .near(plot, gear, &self.advertisement)?
                    .iter()
                    .cloned(),
            );
        }
        if let Some(offer) = each {
            advertisement
                .capabilities
                .retain(|offer| !crate::flow_activation::owns_near_each_offer(offer));
            advertisement.capabilities.push(offer);
        }
        for gear in enclosure_gears {
            let offer = installed_std::enclosure_offer(&gear.configuration)?;
            if !gear.accepts_realization(&offer) {
                return Err("numeric/enclose-source-kind-fore-differs@1".into());
            }
            advertisement.capabilities.push(offer);
        }
        for gear in comparison_gears {
            let offer = installed_std::enclosure_comparison_offer(&gear.configuration)?;
            if !gear.accepts_realization(&offer) {
                return Err("enclosure comparison Source differs from its checked Fore".into());
            }
            advertisement.capabilities.push(offer);
        }
        for gear in coordinate_gears {
            let offer =
                installed_std::coordinate_offer(gear.kind_id.as_str(), &gear.configuration)?;
            if !gear.accepts_realization(&offer) {
                return Err("coordinates/source-kind-fore-differs@1".into());
            }
            advertisement.capabilities.push(offer);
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
                .ok_or("numeric offer generation exhausted")?,
        );
        let resources = self.kernel_resources.replacement_for(&advertisement)?;
        self.advertisement = advertisement;
        self.kernel_resources = resources;
        self.numerical_preparation.clear_closed();
        Ok(())
    }
}

#[cfg(test)]
#[path = "numerical_host/preparation_cost_tests.rs"]
mod preparation_cost_tests;
