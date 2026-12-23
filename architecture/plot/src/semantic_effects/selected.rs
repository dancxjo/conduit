//! Checked work reachable through exact activation and pool selections.
use super::*;
use crate::{ActivationSyntax, CheckedSyntaxDocument, ProfileCatalog};
use conduit_core::{
    HostAdvertisement, Plan, PlannedActivationEntry, PlannedGear, PlannedSharedPool,
    PoolRealizationEnvelope,
};
use EffectInferenceRefusal as Refusal;

#[derive(Debug)]
pub enum SelectedOrigin<'a> {
    Gear(&'a PlannedGear, Span),
    Pool(&'a PlannedSharedPool, &'a PoolRealizationEnvelope),
}

/// One possible contributor, not a promise that a member will run. The
/// enclosing Plan retains Source, checked, expanded and realization identities.
#[derive(Debug)]
pub struct SelectedWork<'a> {
    pub plan: &'a Plan,
    pub origin: SelectedOrigin<'a>,
    pub knowledge: SemanticWorkKnowledge,
    source_retained: bool,
}

#[derive(Debug)]
pub struct SelectedEffects<'a>(Vec<SelectedWork<'a>>);

impl SelectedEffects<'_> {
    pub fn work(&self) -> &[SelectedWork<'_>] {
        &self.0
    }

    pub fn require_pure_expression(&self) -> Result<(), Refusal> {
        self.0
            .iter()
            .try_for_each(SelectedWork::require_pure_expression)
    }
}
impl SelectedWork<'_> {
    /// Inspect a contributor even if another has already refused composition.
    pub fn require_pure_expression(&self) -> Result<(), Refusal> {
        if self.source_retained {
            Err(PureExpressionRefusal::TemporalState)
        } else {
            self.knowledge
                .complete()
                .and_then(|facts| facts.require_pure_expression())
        }
        .map_err(|refusal| match self.origin {
            SelectedOrigin::Gear(gear, span) => Refusal::SemanticFact {
                gear: gear.gear_id.as_str().into(),
                span,
                refusal,
            },
            SelectedOrigin::Pool(pool, member) => Refusal::PoolFact {
                pool: pool.pool_id.as_str().into(),
                capability: member.capability_id.as_str().into(),
                refusal,
            },
        })
    }
}

impl ExpandedCanonicalPlot {
    /// Inspect checked work, without granting eligibility or effect authority.
    /// The caller supplies the trusted catalog and exact planning advertisements.
    pub fn infer_planned_effects<'a>(
        &self,
        document: &CheckedSyntaxDocument,
        catalog: &ProfileCatalog,
        plan: &'a Plan,
        hosts: &[HostAdvertisement],
        maximum_items: usize,
    ) -> Result<SelectedEffects<'a>, Refusal> {
        if !conduit_core::verify_plan(plan) {
            return Err(Refusal::InvalidProvenance(plan.plan_id.as_str().into()));
        }
        let mut walk = Walk {
            document,
            catalog,
            hosts,
            remaining: maximum_items,
            rows: Vec::new(),
        };
        walk.visit(self, plan)?;
        Ok(SelectedEffects(walk.rows))
    }
}

struct Walk<'a, 'b> {
    document: &'b CheckedSyntaxDocument,
    catalog: &'b ProfileCatalog,
    hosts: &'b [HostAdvertisement],
    remaining: usize,
    rows: Vec<SelectedWork<'a>>,
}

fn unique<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let item = items.next()?;
    items.next().is_none().then_some(item)
}

impl<'a> Walk<'a, '_> {
    fn visit(&mut self, plot: &ExpandedCanonicalPlot, plan: &'a Plan) -> Result<(), Refusal> {
        let invalid = || Refusal::InvalidProvenance(plan.plan_id.as_str().into());
        let placements = || plan.fragments.iter().flat_map(|f| &f.placements);
        if plot.source_document_id != plan.source_document_id
            || plot.checked_plot_id != plan.checked_plot_id
            || plot.expanded_plot_id != plan.expanded_plot_id
            || plot.activations.len() != plan.activations.len()
            || plot.gears.len() != placements().count()
        {
            return Err(invalid());
        }
        let checked = plot.infer_semantic_effects(self.document, self.catalog, self.remaining)?;
        self.remaining -= plot.effect_item_count().ok_or(Refusal::Capacity)?;
        for leaf in checked.leaves() {
            let gear = leaf.gear();
            let placed =
                unique(placements().filter(|p| p.gear_id == gear.gear_id)).ok_or_else(invalid)?;
            if placed.kind_id != gear.kind_id
                || placed.kind_contract_revision != gear.kind_contract_revision
                || placed.semantic_contract != gear.semantic_contract
                || placed.configuration != gear.configuration
                || placed.inputs != gear.inputs
                || placed.outputs != gear.outputs
                || placed.pool_references != gear.pool_references
            {
                return Err(invalid());
            }
            let mut knowledge = leaf.knowledge().clone();
            // A bounded accumulator carries state between items, even when
            // its transition is pure. This makes no durable KEEP claim.
            let source_retained = leaf.retained_declaration().is_some()
                || plot.activations.iter().any(|a| {
                    a.owner_gear_id == gear.gear_id && a.initial_accumulator_bytes.is_some()
                });
            if source_retained {
                knowledge.temporal_state = Ok(TemporalStateBehavior::Retained);
            }
            self.rows.push(SelectedWork {
                plan,
                source_retained,
                origin: SelectedOrigin::Gear(placed, leaf.origin().source_span),
                knowledge,
            });
        }
        for activation in &plot.activations {
            let refuse = || Refusal::UnresolvedActivation {
                identity: activation.activation_id.clone(),
                span: activation.source_span,
            };
            let owner = placements()
                .find(|p| p.gear_id == activation.owner_gear_id)
                .ok_or_else(refuse)?;
            use ActivationSyntax as Mode;
            use PlannedActivationEntry::*;
            let child = unique(plan.activations.iter().filter_map(|entry| {
                let (id, placement, limit, seed, child) = match (&activation.mode, entry) {
                    (Mode::Each { .. } | Mode::Select { .. }, Unary(a)) => (
                        &a.activation_id,
                        &a.owner_placement_id,
                        a.limits.maximum_items,
                        None,
                        &a.selected_plan,
                    ),
                    (Mode::Scan { .. }, Scan(a)) => (
                        &a.activation_id,
                        &a.owner_placement_id,
                        a.limits.maximum_items,
                        Some(&a.initial_accumulator),
                        &a.selected_plan,
                    ),
                    (Mode::Fold { .. }, Fold(a)) => (
                        &a.activation_id,
                        &a.owner_placement_id,
                        a.limits.maximum_items,
                        Some(&a.initial_accumulator),
                        &a.selected_plan,
                    ),
                    _ => return None,
                };
                (id == &activation.activation_id
                    && placement == &owner.placement_id
                    && Some(limit) == activation.mode.maximum_items()
                    && seed == activation.initial_accumulator_bytes.as_ref())
                .then_some(child)
            }))
            .ok_or_else(refuse)?;
            if child.checked_plot_id != activation.selected_checked_plot_id {
                return Err(refuse());
            }
            let body = crate::expand_canonical_plot_for_authoring(
                self.document,
                &activation.selected_plot,
                self.catalog,
            )
            .map_err(Refusal::InvalidExpansion)?;
            self.visit(&body.expanded, child)?;
        }
        let pools = plan
            .fragments
            .first()
            .map_or(&[][..], |f| f.shared_pools.as_slice());
        if pools.len() != plot.shared_pools.len() {
            return Err(invalid());
        }
        for source in &plot.shared_pools {
            let refuse = || Refusal::UnresolvedPool(source.pool_id.as_str().into());
            let pool =
                unique(pools.iter().filter(|p| p.pool_id == source.pool_id)).ok_or_else(refuse)?;
            if pool.declaration_id != source.declaration_id
                || pool.member_front != source.member_front
                || pool.maximum_members != source.maximum_members
                || pool.realization_envelope.is_empty()
                || pool.consumers.len() != source.consumers.len()
                || !source.consumers.iter().all(|id| {
                    placements()
                        .any(|p| &p.gear_id == id && pool.consumers.contains(&p.placement_id))
                })
            {
                return Err(refuse());
            }
            for member in &pool.realization_envelope {
                self.remaining = self.remaining.checked_sub(1).ok_or(Refusal::Capacity)?;
                let host = unique(self.hosts.iter().filter(|h| {
                    h.host_id == member.host_id
                        && h.boot_id == member.boot_id
                        && h.offer_generation == member.offer_generation
                }))
                .ok_or_else(refuse)?;
                let offer = unique(
                    host.capabilities
                        .iter()
                        .filter(|o| o.capability_id == member.capability_id),
                )
                .ok_or_else(refuse)?;
                let kind = self
                    .catalog
                    .canonical_kind(&offer.kind_id)
                    .ok_or_else(refuse)?;
                if offer.implementation.implementation_id != member.implementation_id
                    || offer.implementation.artifact_id != member.artifact_id
                    || offer.checked_front() != pool.member_front
                    || kind.checked_front() != pool.member_front
                    || kind.kind_contract_revision != offer.kind_contract_revision
                    || kind.semantic_contract() != offer.semantic_contract
                {
                    return Err(refuse());
                }
                self.rows.push(SelectedWork {
                    plan,
                    source_retained: false,
                    origin: SelectedOrigin::Pool(pool, member),
                    knowledge: offer.semantic_contract.work_knowledge(),
                });
            }
        }
        Ok(())
    }
}
