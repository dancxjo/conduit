//! Private installation for one sealed invocation. A result slot cannot escape
//! preparation or publish before its consuming Step commits.
use super::super::structured_values_back::StructuredLiteralBack;
use super::*;
use conduit_ai::operation_owners::fixed_numeric::FixedNumericOperationFactory;
use conduit_composite::{
    KernelOperationBudget, KernelOperationFactory, KernelOperationRegistry, PreparedWorkerBack,
};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    HostedValueStore, PortId, ValueStorage,
};
use conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PORTS_PER_NODE as PORTS;
use std::sync::{Arc, OnceLock};

type Slot = Arc<OnceLock<[f32; 322]>>;
pub(super) type Slots = BTreeMap<PlacementId, Slot>;
struct Endpoint {
    implementation: ImplementationId,
    outputs: Slots,
}
pub(super) fn install(plan: &Plan, slots: &mut Slots) -> Result<KernelOperationRegistry, String> {
    let mut registry = KernelOperationRegistry::new();
    for owner in FixedNumericOperationFactory::for_plan(plan, &Default::default())? {
        registry.install(owner)?;
    }
    for gear in &plan.fragments[0].placements {
        if gear.implementation_id.as_str() == catalog::RESULT
            && slots
                .insert(gear.placement_id.clone(), Slot::default())
                .is_some()
        {
            return Err("duplicate retained Value placement".into());
        }
    }
    if slots.is_empty() || slots.len() > 4 {
        return Err("expected one to four retained Values".into());
    }
    if plan.fragments[0]
        .placements
        .iter()
        .any(PlannedGear::is_local_presentation_sink)
    {
        registry.install(Endpoint {
            implementation: conduit_std_offers::STRUCTURED_FACE_STD_IMPLEMENTATION.into(),
            outputs: Slots::new(),
        })?;
    }
    registry.install(Endpoint {
        implementation: catalog::LITERAL.into(),
        outputs: Slots::new(),
    })?;
    registry.install(Endpoint {
        implementation: catalog::RESULT.into(),
        outputs: slots.clone(),
    })?;
    Ok(registry)
}
impl KernelOperationFactory for Endpoint {
    fn implementation_id(&self) -> &ImplementationId {
        &self.implementation
    }
    fn budget(&self, p: &PlannedGear) -> Result<KernelOperationBudget, String> {
        if self.implementation.as_str() == conduit_std_offers::STRUCTURED_FACE_STD_IMPLEMENTATION {
            let b = super::super::structured_values_back::face_budget(p)?;
            if !p.is_local_presentation_sink() {
                return Err("not a pinned unary presenter".into());
            }
            return Ok(KernelOperationBudget {
                value_items: b.value_items,
                value_bytes: b.value_bytes,
                maximum_value_bytes: b.maximum_value_bytes,
                host_requests: u16::try_from(b.host_requests).map_err(|_| "Face request bound")?,
                sign_items: b.sign_items,
            });
        }
        if p.implementation_id != self.implementation
            || p.capability_id.as_str() != self.implementation.as_str()
            || !p.resources.is_empty()
            || !p.authority.is_empty()
            || !p.host_calls.is_empty()
            || p.base.is_some()
        {
            return Err("wrong installed Value endpoint".into());
        }
        Ok(KernelOperationBudget {
            value_items: 1,
            value_bytes: CORD_BYTES,
            maximum_value_bytes: CORD_BYTES,
            host_requests: 0,
            sign_items: 32,
        })
    }
    fn prepare(
        &self,
        _: &PlannedGear,
        _: &mut HostedValueStore,
    ) -> Result<Box<dyn StepBack<PORTS> + Send>, String> {
        Err("requires admitted worker storage".into())
    }
    fn prepare_worker(
        &self,
        p: &PlannedGear,
        values: &mut HostedValueStore,
    ) -> Result<PreparedWorkerBack, String> {
        self.budget(p)?;
        if p.is_local_presentation_sink() {
            return PreparedWorkerBack::new(
                Box::new(super::super::structured_values_back::StructuredFaceBack::prepared(p)?),
                0,
            );
        }
        if self.implementation.as_str() == catalog::LITERAL {
            let [entry] = p.configuration.as_slice() else {
                return Err("expected one literal".into());
            };
            let ("value", ConfigurationValue::Structured(value)) =
                (entry.key.as_str(), &entry.value)
            else {
                return Err("expected a checked structured literal".into());
            };
            let ty = fixed_numeric_type(catalog::INPUT_TYPE)?;
            let profile = ty.profile().map_err(|e| format!("{e:?}"))?;
            if profile.value_kind() != value.profile() {
                return Err("foreign Value input profile".into());
            }
            let codec = FixedF32VectorCodec::<320>::prepare(&ty).map_err(|e| format!("{e:?}"))?;
            codec
                .decode(value.canonical_value(), &mut [0.; 320])
                .map_err(|e| format!("invalid input: {e:?}"))?;
            let stored = values
                .store(value.canonical_value())
                .map_err(|e| format!("{e:?}"))?;
            return PreparedWorkerBack::new(Box::new(StructuredLiteralBack::prepared(stored)), 0);
        }
        let slot = self
            .outputs
            .get(&p.placement_id)
            .ok_or("unknown retained output")?
            .clone();
        let codec = FixedF32VectorCodec::<322>::prepare(&fixed_numeric_type(catalog::OUTPUT_TYPE)?)
            .map_err(|e| format!("{e:?}"))?;
        // One private pointee per sink, charged once. Arc counters and allocator
        // overhead follow the same Host bookkeeping boundary as worker controls.
        let bytes = codec.allocation_capacity() + std::mem::size_of_val(slot.as_ref());
        PreparedWorkerBack::new(
            Box::new(Retain {
                slot,
                codec,
                pending: None,
            }),
            bytes,
        )
    }
}
struct Retain {
    slot: Slot,
    codec: FixedF32VectorCodec<322>,
    pending: Option<[f32; 322]>,
}
impl StepBack<PORTS> for Retain {
    fn step(&mut self, io: &mut StepIo<PORTS>, input: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        let Some(bytes) = input.input(PortId(0)) else {
            return StepOutcome::Await;
        };
        let mut result = [0.; 322];
        if self.slot.get().is_some()
            || self.pending.is_some()
            || self.codec.decode(bytes, &mut result).is_err()
            || io.consume(PortId(0)).is_err()
        {
            return StepOutcome::Fail(conduit_kernel::Failure {
                code: conduit_kernel::FailureCode::InvalidLifecycle,
                detail: 1,
            });
        }
        self.pending = Some(result);
        StepOutcome::Complete
    }
    fn step_committed(&mut self) {
        if let Some(value) = self.pending.take() {
            assert!(self.slot.set(value).is_ok(), "duplicate result commit")
        }
    }
    fn cancel(&mut self) {
        self.pending = None;
    }
}
