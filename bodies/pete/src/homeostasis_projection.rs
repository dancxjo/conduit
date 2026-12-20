//! Bind a policy request to the same power observation sent to assembly.

use conduit_composite::{KernelOperationBudget, KernelOperationFactory};
use conduit_core::{ConfigurationValue, ImplementationId, PlannedGear};
use conduit_human::SourceAvailability;
use conduit_kernel::scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome};
use conduit_kernel::{
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostedValueStore, PortId, RequestId,
};
use conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PORTS_PER_NODE as PORTS;

use crate::{
    decode_power_observation, HomeostasisRefusal, HOMEOSTASIS_HOST_CALL,
    HOMEOSTASIS_POWER_PROJECTION_KIND,
};

pub const HOMEOSTASIS_POWER_PROJECTION_IMPLEMENTATION: &str =
    "conduit.pete/homeostasis-power-projection@1";
pub const HOMEOSTASIS_POWER_PROJECTION_CALL: &str = "conduit.pete/homeostasis-project-power-host@1";

#[derive(Default)]
pub struct HomeostasisPowerProjectionFactory;

impl KernelOperationFactory for HomeostasisPowerProjectionFactory {
    fn implementation_id(&self) -> &ImplementationId {
        static ID: std::sync::OnceLock<ImplementationId> = std::sync::OnceLock::new();
        ID.get_or_init(|| HOMEOSTASIS_POWER_PROJECTION_IMPLEMENTATION.into())
    }

    fn budget(&self, placement: &PlannedGear) -> Result<KernelOperationBudget, String> {
        HomeostasisPowerProjection::from_placement(placement)?;
        Ok(KernelOperationBudget {
            value_items: 1,
            value_bytes: 8_192,
            maximum_value_bytes: 8_192,
            host_requests: 1,
            sign_items: 16,
        })
    }

    fn prepare(
        &self,
        placement: &PlannedGear,
        _: &mut HostedValueStore,
    ) -> Result<Box<dyn StepBack<PORTS> + Send>, String> {
        HomeostasisPowerProjection::from_placement(placement)?;
        Ok(Box::new(ForwardProjectionBack::default()))
    }
}

#[derive(Default)]
pub(crate) struct ForwardProjectionBack {
    pending: bool,
}

impl StepBack<PORTS> for ForwardProjectionBack {
    fn step(&mut self, io: &mut StepIo<PORTS>, _: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        let power = PortId(0);
        let observation = PortId(0);
        let request_output = PortId(1);
        let request_id = RequestId(1);
        let fail = || {
            StepOutcome::Fail(Failure {
                code: FailureCode::InvalidLifecycle,
                detail: 1,
            })
        };

        if let Some((request, outcome)) = io.host_completion() {
            if !self.pending
                || request != request_id
                || outcome.disposition != HostCallDisposition::Completed
                || outcome.failure.is_some()
            {
                return fail();
            }
            let Some(projected) = outcome.output else {
                return fail();
            };
            if !io.output_ready(request_output) {
                return StepOutcome::Await;
            }
            if io.consume_host_completion().is_err()
                || io.send(request_output, projected.value).is_err()
            {
                return fail();
            }
            return StepOutcome::Complete;
        }
        if self.pending {
            return StepOutcome::Await;
        }
        let Some(original) = io.input(power) else {
            return StepOutcome::Await;
        };
        if !io.output_ready(observation) {
            return StepOutcome::Await;
        }
        let Ok(value) = BoundedValueRef::new(original, original.byte_len) else {
            return fail();
        };
        if io.take_input(power).is_err()
            || io.send(observation, original).is_err()
            || io
                .request_host_call(request_id, HOMEOSTASIS_HOST_CALL, value)
                .is_err()
        {
            return fail();
        }
        self.pending = true;
        StepOutcome::Progress
    }
}

pub struct HomeostasisPowerProjection {
    critical: u16,
    low: u16,
}

impl HomeostasisPowerProjection {
    pub fn from_placement(placement: &PlannedGear) -> Result<Self, String> {
        if placement.kind_id.as_str() != HOMEOSTASIS_POWER_PROJECTION_KIND
            || placement.implementation_id.as_str() != HOMEOSTASIS_POWER_PROJECTION_IMPLEMENTATION
        {
            return Err("power projection does not match the planned Kind and Back".into());
        }
        let threshold = |key: &str| {
            placement
                .configuration
                .iter()
                .find_map(|field| match field.value {
                    ConfigurationValue::U64(value) if field.key == key => u16::try_from(value).ok(),
                    _ => None,
                })
                .ok_or_else(|| format!("missing or invalid {key}"))
        };
        let critical = threshold("energy-critical-permille")?;
        let low = threshold("energy-low-permille")?;
        if critical > low || low > 1_000 {
            return Err("invalid energy threshold order or range".into());
        }
        Ok(Self { critical, low })
    }

    pub fn project(&self, bytes: &[u8]) -> Result<Vec<u8>, HomeostasisRefusal> {
        let observation = decode_power_observation(bytes)?;
        let reserve = match observation.availability {
            SourceAvailability::Present => Some(
                observation
                    .value
                    .ok_or(HomeostasisRefusal::InvalidObservation)?
                    .reserve_permille,
            ),
            _ => None,
        };
        crate::homeostasis_energy_port::encode_energy_request(reserve, self.critical, self.low)
    }
}
