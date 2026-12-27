//! The live publication, including its handle, remains a dependency after admission.
use super::*;
use conduit_core::{BoundedResourceRef, ResourceBinding, ResourceHandleId};
use std::cell::Cell;

#[derive(Clone, Copy)]
enum Change {
    None,
    Lost,
    Handle,
    Extent,
    Binding,
    Reference,
}

struct Observed<'a> {
    original: &'a dyn CostResourceResidence,
    other: &'a dyn CostResourceResidence,
    alternate: ResourceHandleId,
    changed: BoundedResourceRef,
    change: Cell<Change>,
}
impl CostResourceResidence for Observed<'_> {
    fn cost_binding(&self) -> &ResourceBinding {
        if matches!(self.change.get(), Change::Binding) {
            self.other.cost_binding()
        } else {
            self.original.cost_binding()
        }
    }
    fn cost_handle(&self) -> &ResourceHandleId {
        if matches!(self.change.get(), Change::Handle) {
            &self.alternate
        } else {
            self.original.cost_handle()
        }
    }
    fn cost_published_reference(&self) -> Result<&BoundedResourceRef, CostResidenceRefusal> {
        match self.change.get() {
            Change::Lost => Err(CostResidenceRefusal::Lost),
            Change::Reference => Ok(&self.changed),
            _ => self.original.cost_published_reference(),
        }
    }
    fn cost_resident_bytes(&self) -> u64 {
        self.original.cost_resident_bytes() - u64::from(matches!(self.change.get(), Change::Extent))
    }
}

#[test]
fn a_live_dependency_can_fail_after_recommendation_even_during_cooldown() {
    with_facts(|case, initial| {
        let old = initial.residences()[0];
        let new = initial.residences()[1];
        let mut changed = new.provider().cost_published_reference().unwrap().clone();
        changed.extent.items = Some(1);
        assert_ne!(&changed, new.provider().cost_published_reference().unwrap());
        let provider = Observed {
            changed,
            original: new.provider(),
            other: old.provider(),
            alternate: "alternate-handle".into(),
            change: Cell::new(Change::None),
        };
        let held = CostResidentResource::bind(
            new.source(),
            new.plan(),
            new.placement(),
            new.owner(),
            &provider,
        )
        .unwrap();
        let residents = [old, &held];
        let calibrations = [new.source().calibration()];
        let rebuild = |tick| {
            ReplacementCostFacts::admit(
                old.plan(),
                old.placement(),
                new.plan(),
                new.placement(),
                initial.components().map(Some),
                &residents,
                &[CostEvaluationContext {
                    host: &case.host,
                    calibrations: &calibrations,
                    now: &instant(case, tick),
                    execution_observations: &[],
                }],
                &mut work(),
            )
        };
        let admitted = rebuild(1_200).unwrap();
        let mut gate = ReluctantReplanGate::default();
        let attempt = |gate: &mut ReluctantReplanGate, now| {
            evaluate(
                gate,
                case,
                &admitted,
                &[1_000, 1_100, 1_200],
                &[100; 3],
                now,
            )
        };
        assert!(attempt(&mut gate, 1_201).unwrap().recommends_replacement());
        for change in [
            Change::Lost,
            Change::Handle,
            Change::Binding,
            Change::Extent,
            Change::Reference,
        ] {
            provider.change.set(change);
            let reason = if matches!(change, Change::Lost) {
                CostResidenceRefusal::Lost
            } else {
                CostResidenceRefusal::ResourceChanged
            };
            let expected = ReplacementCostRefusal::Residence(reason);
            assert_eq!(rebuild(1_202).err().as_ref(), Some(&expected));
            assert_eq!(
                attempt(&mut gate, 1_202).unwrap_err(),
                ReluctantReplanRefusal::Replacement(expected)
            );
        }
        provider.change.set(Change::None);
        assert_eq!(
            attempt(&mut gate, 1_202).unwrap().keep_current,
            Some(KeepCurrentPlanReason::AlreadyRecommended)
        );
    });
}
