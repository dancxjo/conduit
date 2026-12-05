//! Browser realization of the standing clock/weather observation Fore.
use super::{
    factory::{validate_placement, BrowserInstallation},
    BrowserBack,
};
use crate::browser_civil_clock::{
    home_observation::PreparedHomeObservation, observation::PreparedObservation, *,
};
use conduit_core::{
    kind_id, resource_requirement, ArtifactId, Back, BackOfferBuilder, CapabilityId,
    CapabilityOffer, ConfigurationValue, ExecutionProfileId, HostCallContractId,
    HostCallRequirement, ImplementationId, PlannedGear, RUNTIME_MEMORY_RESOURCE_CLASS,
};
use conduit_kernel::{
    scheduler::{StepBack, StepInputBytes, StepIo, StepOutcome},
    BoundedValueRef, Failure, FailureCode, HostCallDisposition, HostCallId, HostedValueStore,
    PortId, RequestId, ValueRef, ValueStorage,
};
use conduit_semantic_catalog as catalog;

const IMPLEMENTATION: &str = "browser/ambient-clock-weather@1";
const PREPARED_BYTES: u32 = 16_384;

pub(super) static INSTALLATION: BrowserInstallation = BrowserInstallation {
    implementation_id: IMPLEMENTATION,
    offer,
    prepare,
    perform: None,
};

fn offer() -> CapabilityOffer {
    BackOfferBuilder::new(
        catalog::ambient_clock_kind().expect("checked ambient clock Kind"),
        Back {
            capability_id: CapabilityId::from(IMPLEMENTATION),
            execution_profile_id: ExecutionProfileId::from(IMPLEMENTATION),
            implementation_id: ImplementationId::from(IMPLEMENTATION),
            artifact_id: ArtifactId::from("conduit-browser-runtime/installed-ambient-clock@1"),
            host_calls: vec![HostCallRequirement {
                contract_id: HostCallContractId::from(CIVIL_CLOCK_OPERATION),
                target_kind: Some(kind_id(catalog::AMBIENT_CLOCK_KIND)),
                maximum_in_flight: 1,
                maximum_input_bytes: 0,
                maximum_output_bytes: CIVIL_CLOCK_REPLY_BYTES as u32,
            }],
            resource_requirements: vec![
                resource_requirement(CIVIL_CLOCK_RESOURCE, 1),
                resource_requirement(RUNTIME_MEMORY_RESOURCE_CLASS, PREPARED_BYTES),
            ],
            authority_requirements: vec![],
        },
    )
    .build()
}

fn prepare(placement: &PlannedGear, values: &mut HostedValueStore) -> Result<BrowserBack, String> {
    validate_placement(placement, &offer())?;
    let observation = PreparedObservation::prepare(planned_timezone(placement)?)?;
    ClockBack::prepare(observation, values, PREPARED_BYTES as usize)
        .map(BrowserBack::installed_step)
}

fn planned_timezone(placement: &PlannedGear) -> Result<String, String> {
    placement
        .configuration
        .iter()
        .find_map(|entry| match (entry.key.as_str(), &entry.value) {
            ("timezone", ConfigurationValue::Text(value)) if !value.is_empty() => {
                Some(value.clone())
            }
            _ => None,
        })
        .ok_or_else(|| "missing planned clock timezone".into())
}

pub(super) fn prepare_home(
    placement: &PlannedGear,
    values: &mut HostedValueStore,
    wallpaper: &[u8],
    admitted_bytes: usize,
) -> Result<BrowserBack, String> {
    let observation =
        crate::browser_civil_clock::home_observation::PreparedHomeObservation::prepare(
            planned_timezone(placement)?,
            wallpaper,
        )?;
    ClockBack::prepare(observation, values, admitted_bytes).map(BrowserBack::installed_step)
}

trait ClockObservation {
    fn prepared_heap_bytes(&self) -> usize;
    fn compose(&mut self, reply: CivilClockReply<'_>) -> Result<&[u8], String>;
    fn encoded(&self) -> &[u8];
}

impl ClockObservation for PreparedObservation {
    fn prepared_heap_bytes(&self) -> usize {
        self.prepared_heap_bytes()
    }
    fn compose(&mut self, reply: CivilClockReply<'_>) -> Result<&[u8], String> {
        self.compose(reply)
    }
    fn encoded(&self) -> &[u8] {
        self.encoded()
    }
}

impl ClockObservation for PreparedHomeObservation {
    fn prepared_heap_bytes(&self) -> usize {
        self.prepared_heap_bytes()
    }
    fn compose(&mut self, reply: CivilClockReply<'_>) -> Result<&[u8], String> {
        self.compose(reply)
    }
    fn encoded(&self) -> &[u8] {
        self.encoded()
    }
}

struct ClockBack<Observation> {
    observation: Observation,
    empty: ValueRef,
    sequence: u32,
    pending: bool,
}

impl<Observation: ClockObservation> ClockBack<Observation> {
    fn prepare(
        observation: Observation,
        values: &mut HostedValueStore,
        admitted_bytes: usize,
    ) -> Result<Self, String> {
        if observation.prepared_heap_bytes() + core::mem::size_of::<Self>() > admitted_bytes {
            return Err("clock observation preparation exceeded admitted storage".into());
        }
        let empty = values
            .store(&[])
            .map_err(|error| format!("prepare clock request: {error:?}"))?;
        Ok(Self {
            observation,
            empty,
            sequence: 0,
            pending: false,
        })
    }
}

impl<Observation: ClockObservation, const PORTS: usize> StepBack<PORTS> for ClockBack<Observation> {
    fn step(&mut self, io: &mut StepIo<PORTS>, bytes: &StepInputBytes<'_, PORTS>) -> StepOutcome {
        let request = RequestId(self.sequence);
        if let Some((completed, outcome)) = io.host_completion() {
            if !self.pending
                || request != completed
                || outcome.disposition != HostCallDisposition::Completed
            {
                return outcome.failure.map_or_else(invalid, StepOutcome::Fail);
            }
            if !io.output_ready(PortId(0)) {
                return StepOutcome::Await;
            }
            let Some(reply) = bytes
                .host_output()
                .and_then(|output| CivilClockReply::decode(output).ok())
            else {
                return invalid();
            };
            let Ok(value) = self.observation.compose(reply) else {
                return invalid();
            };
            let byte_len = value.len() as u32;
            if !io.output_ready_for(PortId(0), byte_len) {
                return StepOutcome::Await;
            }
            io.consume_host_completion()
                .expect("observed clock completion");
            io.send_prepared(PortId(0), byte_len)
                .expect("exact ready clock output");
            self.pending = false;
            return StepOutcome::Progress;
        }
        if self.pending {
            return StepOutcome::Await;
        }
        if let Some(tick) = io.input(PortId(0)) {
            if tick.byte_len != conduit_time::TICK_ENCODED_LEN {
                return invalid();
            }
            let Some(sequence) = self.sequence.checked_add(1) else {
                return StepOutcome::Fail(Failure {
                    code: FailureCode::IdentityCapacityExhausted,
                    detail: 223,
                });
            };
            io.consume(PortId(0)).expect("observed clock tick");
            io.request_host_call(
                RequestId(sequence),
                HostCallId(0),
                BoundedValueRef::new(self.empty, 0).expect("empty clock request"),
            )
            .expect("admitted clock Host Call");
            self.sequence = sequence;
            self.pending = true;
            return StepOutcome::Progress;
        }
        if io.input_closed(PortId(0)) {
            io.consume_closed(PortId(0))
                .expect("observed clock input closure");
            return StepOutcome::Complete;
        }
        StepOutcome::Await
    }

    fn prepared_output(&self, port: PortId) -> Option<&[u8]> {
        (port == PortId(0)).then(|| self.observation.encoded())
    }

    fn cancel(&mut self) {
        self.pending = false;
    }
}

fn invalid() -> StepOutcome {
    StepOutcome::Fail(Failure {
        code: FailureCode::InvalidLifecycle,
        detail: 223,
    })
}

#[cfg(test)]
mod home_preparation_tests {
    use super::*;

    #[test]
    fn composed_home_uses_clock_step_only_with_enough_prepared_backing() {
        let prepare = || {
            PreparedHomeObservation::prepare(
                "America/Los_Angeles".into(),
                br#"{"reason":"provider-unavailable"}"#,
            )
            .unwrap()
        };
        let mut values = HostedValueStore::new(1, 1, 1).unwrap();
        let required = prepare().prepared_heap_bytes()
            + core::mem::size_of::<ClockBack<PreparedHomeObservation>>();
        assert!(ClockBack::prepare(prepare(), &mut values, required - 1).is_err());
        let back = ClockBack::prepare(prepare(), &mut values, required).unwrap();
        assert!(
            <ClockBack<_> as StepBack<1>>::prepared_output(&back, PortId(0))
                .unwrap()
                .is_empty()
        );
    }
}
