//! Allocation-free stepping against the exact IMAGE-funded Body clock.
use super::*;
use crate::kernel_preparation::ImageMemoryLease;
use conduit_body::PreparedBodyFragment;
use conduit_core::{BodyClockCorrelation, MonotonicDuration};

pub(super) struct FundedRemoteClock {
    requirement: BodyTimeRequirement,
    correlation: BodyClockCorrelation,
    transport: MonotonicDuration,
    scheduler: MonotonicDuration,
    last_ticks: u64,
    refusal: Option<BodyTimeRefusal>,
    _memory: ImageMemoryLease,
}

impl FundedRemoteClock {
    fn verify(
        requirement: &BodyTimeRequirement,
        correlation: &BodyClockCorrelation,
        timer: &mut impl TimerAdapter,
        transport: MonotonicDuration,
        scheduler: MonotonicDuration,
        previous_ticks: Option<u64>,
    ) -> Result<u64, BodyTimeRefusal> {
        let clock = correlation.local_clock();
        let ticks = timer
            .monotonic_ticks_on(clock)
            .ok_or(BodyTimeRefusal::Unavailable)?;
        if previous_ticks.is_some_and(|previous| ticks < previous) {
            return Err(BodyTimeRefusal::Regressed);
        }
        requirement.require_ready_at_ticks(correlation, clock, ticks, transport, scheduler)?;
        Ok(ticks)
    }

    pub(super) fn advance(&mut self, timer: &mut impl TimerAdapter) -> Result<(), BodyTimeRefusal> {
        if let Some(reason) = self.refusal {
            return Err(reason);
        }
        match Self::verify(
            &self.requirement,
            &self.correlation,
            timer,
            self.transport,
            self.scheduler,
            Some(self.last_ticks),
        ) {
            Ok(ticks) => self.last_ticks = ticks,
            Err(reason) => {
                self.refusal = Some(reason);
                return Err(reason);
            }
        }
        Ok(())
    }
}

impl StdHost {
    pub(crate) fn prepare_funded_remote_body_time(
        &mut self,
        scope: PreparedBodyFragment<'_>,
        admission: &BodyPlanTimeAdmission,
        timer: &mut impl TimerAdapter,
    ) -> Result<AdmittedRemoteFragment, String> {
        let plan = scope.plan();
        if admission.plan_id() != &plan.plan_id {
            return Err("BodyTime admission belongs to a different Body Plan".into());
        }
        let local = admission
            .for_host(&self.advertisement.host_id, &self.advertisement.boot_id)
            .ok_or("BodyTime admission does not include this Host/Boot")?;
        self.prepare_funded_remote_clock(scope, local, timer)
    }

    pub(crate) fn prepare_funded_remote_clock(
        &mut self,
        scope: PreparedBodyFragment<'_>,
        local: &BodyHostTimeAdmission,
        timer: &mut impl TimerAdapter,
    ) -> Result<AdmittedRemoteFragment, String> {
        let requirement = scope
            .plan()
            .body_time_requirement
            .as_ref()
            .ok_or("BodyTime requirement absent")?;
        let correlation = local.correlation();
        let (transport, scheduler) = local.execution_bounds();
        let last_ticks =
            FundedRemoteClock::verify(requirement, correlation, timer, transport, scheduler, None)
                .map_err(|reason| format!("remote BodyTime readiness: {reason:?}"))?;
        let bytes = correlation
            .clone_backing_bytes()
            .and_then(|bytes| bytes.checked_add(requirement.body_basis().len()))
            .and_then(|bytes| bytes.checked_add(ImageMemoryLease::owned_backing_bytes()))
            .ok_or("remote BodyTime backing overflow")?;
        let memory = self.kernel_resources.fund_tick_preparation(bytes)?;
        let mut admitted = self.prepare_funded_remote_fragment(scope)?;
        admitted.funded_clock = Some(FundedRemoteClock {
            requirement: requirement.clone(),
            correlation: correlation.clone(),
            transport,
            scheduler,
            last_ticks,
            refusal: None,
            _memory: memory,
        });
        admitted.runtime.require_body_time();
        Ok(admitted)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_core::{
        BodyTimeTolerance, ClockProvenance, MonotonicClockIdentity, MonotonicInstant, TemporalScale,
    };

    struct Timer<'a> {
        basis: &'a MonotonicClockIdentity,
        ticks: u64,
    }

    impl TimerAdapter for Timer<'_> {
        fn wait(&mut self, _: std::time::Duration) {}

        fn monotonic_ticks_on(&mut self, basis: &MonotonicClockIdentity) -> Option<u64> {
            (basis == self.basis).then_some(self.ticks)
        }
    }

    #[test]
    fn funded_remote_clock_checks_exact_ticks_without_allocating_and_latches_regression() {
        let mut host = StdHost::new();
        let ad = host.advertisement();
        let scale = TemporalScale::Milliseconds;
        let basis = MonotonicClockIdentity::new(
            ad.host_id.clone(),
            ad.boot_id.clone(),
            "provider/test".into(),
            scale,
            1,
            1,
        )
        .unwrap();
        let correlation = BodyClockCorrelation::new(
            "body/clock".into(),
            scale,
            1,
            MonotonicInstant::new(1000, basis.clone()).unwrap(),
            10_000,
            0,
            0,
            1,
            10_000,
            ClockProvenance::External {
                provider_id: "clock/test".into(),
                admission_reference: "admission/test".into(),
                policy_id: "policy/test".into(),
            },
        )
        .unwrap();
        host.kernel_resources
            .bind_image_bounds(&conduit_host_make::HostBounds {
                static_memory_bytes: 1,
                heap_arena_bytes: 4096,
                queue_items: 1,
                buffered_bytes: 1,
                active_instances: 1,
                operation_slots: 1,
                timer_slots: 1,
                line_sessions: 1,
                evidence_items: 1,
            })
            .unwrap();
        let expected = correlation.clone_backing_bytes().unwrap();
        let probe = crate::allocation_probe::begin();
        let owned = correlation.clone();
        assert_eq!(probe.finish_bytes(), expected);
        let mut clock = FundedRemoteClock {
            requirement: BodyTimeRequirement::new(
                "body/clock".into(),
                BodyTimeTolerance::new(10, scale),
                MonotonicDuration::new(100, scale),
            )
            .unwrap(),
            correlation: owned,
            transport: MonotonicDuration::new(0, scale),
            scheduler: MonotonicDuration::new(0, scale),
            last_ticks: 1000,
            refusal: None,
            _memory: host.kernel_resources.fund_tick_preparation(1024).unwrap(),
        };
        let mut timer = Timer {
            basis: &basis,
            ticks: 1001,
        };
        let probe = crate::allocation_probe::begin();
        assert_eq!(clock.advance(&mut timer), Ok(()));
        timer.ticks = 1000;
        assert_eq!(clock.advance(&mut timer), Err(BodyTimeRefusal::Regressed));
        timer.ticks = 1002;
        assert_eq!(clock.advance(&mut timer), Err(BodyTimeRefusal::Regressed));
        assert_eq!(probe.finish_bytes(), 0);
    }
}
