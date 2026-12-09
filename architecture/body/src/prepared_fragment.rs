//! Preparation-only containment evidence, never an execution or resource grant.
use crate::{BodyPlan, BodyPlayIdentity, BodyPlotPlan, Wake};
use conduit_core::{HostAdvertisement, PlanFragment};

/// Borrows immutable checked context. Constructing this witness may allocate
/// while validating the rich Body Plan; using it neither clones nor replans it.
/// A constrained receiver uses the separately validated compact projection; it
/// need not invoke this rich preparation path.
#[derive(Clone, Copy)]
pub struct PreparedBodyFragment<'a> {
    plan: &'a BodyPlan,
    play: &'a BodyPlayIdentity,
    fragment: &'a PlanFragment,
    plot_plan: &'a conduit_core::Plan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BodyFragmentScopeRefusal;

impl<'a> PreparedBodyFragment<'a> {
    pub fn prepare(
        wake: &Wake,
        plan: &'a BodyPlan,
        play: &'a BodyPlayIdentity,
        fragment: &'a PlanFragment,
    ) -> Result<Self, BodyFragmentScopeRefusal> {
        if plan.validate_for(wake).is_err() || !play.validate_for(plan) {
            return Err(BodyFragmentScopeRefusal);
        }
        let plans = Self::plans(plan);
        let mut found = None;
        for candidate in plans {
            for f in &candidate.fragments {
                if f == fragment && found.replace(candidate).is_some() {
                    return Err(BodyFragmentScopeRefusal);
                }
            }
        }
        let plot_plan = found.ok_or(BodyFragmentScopeRefusal)?;
        Ok(Self {
            plan,
            play,
            fragment,
            plot_plan,
        })
    }

    /// Check the complete assignment to a current Host incarnation before any
    /// fragment is prepared. An absent Host or a single stale or ambiguous
    /// assignment refuses the set. The caller establishes offer authenticity.
    pub fn prepare_for_host(
        wake: &Wake,
        plan: &'a BodyPlan,
        play: &'a BodyPlayIdentity,
        current: &HostAdvertisement,
    ) -> Result<Self, BodyFragmentScopeRefusal> {
        if plan.validate_for_borrowed(wake).is_err() || !play.validate_for_borrowed(plan) {
            return Err(BodyFragmentScopeRefusal);
        }
        let (plot_plan, fragment) = Self::plans(plan)
            .find_map(|plot_plan| {
                plot_plan
                    .fragments
                    .iter()
                    .find(|fragment| fragment.host_id == current.host_id)
                    .map(|fragment| (plot_plan, fragment))
            })
            .ok_or(BodyFragmentScopeRefusal)?;
        let scope = Self {
            plan,
            play,
            fragment,
            plot_plan,
        };
        for local in scope.local_fragments() {
            let fragment = local?.fragment();
            if fragment.boot_id != current.boot_id
                || fragment.offer_generation != current.offer_generation
            {
                return Err(BodyFragmentScopeRefusal);
            }
        }
        Ok(scope)
    }

    /// Counts the entire Plan, including selected Mask fragments on any Host.
    pub fn body_fragment_count(&self) -> usize {
        Self::plans(self.plan)
            .map(|plan| plan.fragments.len())
            .sum()
    }

    pub fn plan(&self) -> &'a BodyPlan {
        self.plan
    }
    pub fn play(&self) -> &'a BodyPlayIdentity {
        self.play
    }
    pub fn plot_plan(&self) -> &'a conduit_core::Plan {
        self.plot_plan
    }
    pub fn fragment(&self) -> &'a PlanFragment {
        self.fragment
    }

    /// All fragments assigned to this Host by the same validated Body Plan,
    /// including selected Mask chains. This borrows the original containment
    /// evidence; it neither creates another Play nor checks current offers.
    pub fn local_fragments(
        self,
    ) -> impl Iterator<Item = Result<Self, BodyFragmentScopeRefusal>> + 'a {
        Self::plans(self.plan).flat_map(move |plot_plan| {
            plot_plan.fragments.iter().filter_map(move |fragment| {
                if fragment.host_id != self.fragment.host_id {
                    return None;
                }
                // Preserve prepare()'s unambiguous containment law for every
                // sibling, not just the original anchor fragment.
                let count = Self::plans(self.plan)
                    .flat_map(|plan| &plan.fragments)
                    .filter(|candidate| *candidate == fragment)
                    .count();
                Some(if count == 1 {
                    Ok(Self {
                        plan: self.plan,
                        play: self.play,
                        fragment,
                        plot_plan,
                    })
                } else {
                    Err(BodyFragmentScopeRefusal)
                })
            })
        })
    }
    /// Whole resident Plots eligible for a single-fragment kernel on this
    /// incarnation. Split Plots and Mask chains remain in the fragment
    /// inventory. Use a scope checked by `prepare_for_host` for admission.
    pub fn single_fragment_residents(self) -> impl Iterator<Item = &'a BodyPlotPlan> + Clone + 'a {
        self.plan.plots.iter().filter(move |part| {
            matches!(
                part.plan.fragments.as_slice(),
                [fragment] if fragment.host_id == self.fragment.host_id
                    && fragment.boot_id == self.fragment.boot_id
                    && fragment.offer_generation == self.fragment.offer_generation
            )
        })
    }

    fn plans(plan: &'a BodyPlan) -> impl Iterator<Item = &'a conduit_core::Plan> + 'a {
        plan.plots.iter().map(|plot| &plot.plan).chain(
            plan.mask_topologies
                .iter()
                .flat_map(|topology| topology.chains.iter().map(|chain| &chain.plan)),
        )
    }
}
