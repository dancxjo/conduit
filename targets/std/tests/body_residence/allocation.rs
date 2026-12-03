//! Calling-thread requests at actual installed Play markers, separate from
//! preparation, other threads, RSS and hostile-code confinement.
// Marker-based intervals use a subset of this shared test allocator API.
#[allow(dead_code)]
#[path = "../../../../architecture/plot/tests/common/allocation_probe.rs"]
pub(super) mod probe;
use conduit_core::*;
use conduit_std_host::{KernelTimingPhase, StdHost, TimerAdapter};
use std::time::Duration;
#[global_allocator]
static ALLOCATOR: probe::Allocator = probe::Allocator;
pub struct Timer {
    identity: MonotonicClockIdentity,
    interval: Option<probe::ObservationInterval>,
    observation: Option<probe::Observation>,
}
impl Timer {
    pub fn new(host: &StdHost) -> Self {
        Self {
            identity: MonotonicClockIdentity::new(
                host.advertisement().host_id.clone(),
                host.advertisement().boot_id.clone(),
                "fixture/body-residence/clock".into(),
                TemporalScale::Microseconds,
                1,
                1,
            )
            .unwrap(),
            interval: None,
            observation: None,
        }
    }
    pub fn started(&self) -> bool {
        self.interval.is_some() || self.observation.is_some()
    }
    pub fn assert_no_play_allocation(&self) {
        let m = self.observation.expect("both actual Play markers");
        assert_eq!(
            (
                m.allocation_attempts,
                m.allocations,
                m.reallocations,
                m.requested_bytes
            ),
            (0, 0, 0, 0)
        );
    }
}
impl TimerAdapter for Timer {
    fn wait(&mut self, _: Duration) {}
    fn monotonic_identity_backing_bound(&self, _: &HostId, _: &BootId) -> Option<usize> {
        self.identity.retained_backing_bytes()
    }
    fn monotonic_observation(&mut self, _: &HostId, _: &BootId) -> Option<MonotonicInstant> {
        Some(MonotonicInstant::new(0, self.identity.clone()).unwrap())
    }
    fn monotonic_ticks_on(&mut self, basis: &MonotonicClockIdentity) -> Option<u64> {
        (basis == &self.identity).then_some(0)
    }
    fn monotonic_now_ms(&mut self) -> Option<u64> {
        Some(0)
    }
    fn observe_kernel_phase(&mut self, phase: KernelTimingPhase) {
        match phase {
            KernelTimingPhase::PreparationStarted => {}
            KernelTimingPhase::PlayStarted => {
                self.interval = Some(probe::ObservationInterval::begin());
            }
            KernelTimingPhase::PlayFinished => {
                self.observation = Some(self.interval.take().expect("Play started").finish());
            }
        }
    }
}
