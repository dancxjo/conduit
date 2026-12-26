//! Exercise the same checked forecast inputs through the bounded waiting owner.
//! The baseline uses the untrusted Plan entrance and validates its own receipt.
use super::*;

pub(super) struct Dispatch<'a> {
    pub plan: &'a Plan,
    pub queued: QueuedPoolOperation,
    pub now: &'a MonotonicInstant,
    pub observations: &'a [PoolRealizationObservation],
    pub evaluations: &'a [PoolCostEvaluation<'a>],
    pub baseline: &'a PoolCostSelectionAccount,
}

impl Dispatch<'_> {
    pub(super) fn check_expiry(&self, costs: &[PreparedPoolCost<'_>], hosts: &[HostAdvertisement]) {
        // Independent counterfactual before dispatch. Only the wide worker's
        // execution observation expires (19), not its forecast (30).
        let late = MonotonicInstant::new(20, self.evaluations[1].now.clock().clone()).unwrap();
        let delayed = [
            PoolCostEvaluation {
                ..self.evaluations[0]
            },
            PoolCostEvaluation {
                now: &late,
                ..self.evaluations[1]
            },
        ];
        let mut control = HostedSharedPool::<2, 256, 32>::new(
            self.plan,
            0,
            self.queued.pool.clone(),
            NodeId(10),
            1,
        )
        .unwrap();
        let result = control
            .admit_new_operation_with_costs(
                self.queued.operation.clone(),
                MemberKey([1; 32]),
                self.observations,
                "selection/delayed".into(),
                [9; 32],
                costs,
                &delayed,
            )
            .unwrap();
        result.account.validate(self.plan).unwrap();
        let wide = result
            .account
            .sources
            .iter()
            .find(|s| s.host == hosts[2].host_id)
            .unwrap();
        assert_eq!(
            wide.availability,
            PoolCostSourceAvailability::Unavailable(PoolCostUnavailable::Prepared(
                PoolCostPreparationRefusal::Stale
            ))
        );
        let SharedPoolAdmissionOutcome::Selected { member, .. } = result.admission else {
            panic!("fresh compact forecast still available")
        };
        assert_eq!(
            self.plan.fragments[0].shared_pools[0].realization_envelope
                [usize::from(member.placement.realization)]
            .host_id,
            hosts[1].host_id
        );
        assert_eq!(control.population(), 1);
        control.trigger(member).unwrap();
        control.release(member).unwrap();
        assert_eq!(control.population(), 0);
    }

    pub(super) fn exercise<'cost>(
        &self,
        prepare: impl Fn(&WaitingForecastHead<'_>, usize) -> PreparedPoolCost<'cost>,
    ) {
        #[cfg(all(target_os = "linux", feature = "dispatch-verification-proof"))]
        let before = plan_verification_count();
        let mut pool = HostedSharedPool::<2, 256, 32>::new(
            self.plan,
            0,
            self.queued.pool.clone(),
            NodeId(10),
            1,
        )
        .unwrap();
        pool.enable_waiting(
            PoolWaitingLimits {
                operations: 2,
                per_requester: 1,
                admitted_bytes: self.queued.admitted_bytes,
            },
            self.now.clone(),
        )
        .unwrap();
        #[cfg(all(target_os = "linux", feature = "dispatch-verification-proof"))]
        assert_eq!(plan_verification_count() - before, 1);

        let mut previous = None;
        for generation in 1..=4 {
            let mut request = self.queued.clone();
            request.key = MemberKey([generation; 32]);
            request.operation = format!("operation/prepared-{generation}").as_str().into();
            let (old, _) = pool.queue_with_sequence(request.clone(), self.now).unwrap();
            assert_eq!(
                pool.cancel_waiting_operation(&request.operation).unwrap(),
                request
            );
            let (current, _) = pool.queue_with_sequence(request.clone(), self.now).unwrap();
            assert!(current > old);
            let head = pool.next_waiting_forecast(self.now).unwrap().unwrap();
            assert_eq!(head.sequence, current);
            assert_eq!(head.operation, &request);
            assert!(!head.owner.matches(self.plan, 0, &request.pool));
            let costs = [prepare(&head, 0), prepare(&head, 1)];
            assert!(matches!(
                pool.admit_waiting_forecast(
                    old,
                    self.now,
                    self.observations,
                    "selection/cancelled".into(),
                    &costs,
                    self.evaluations
                ),
                Err(PoolWaitingError::Correlation)
            ));
            assert_eq!(pool.population(), 0);
            assert_eq!(
                pool.next_waiting_forecast(self.now)
                    .unwrap()
                    .unwrap()
                    .sequence,
                current
            );
            let result = pool
                .admit_waiting_forecast(
                    current,
                    self.now,
                    self.observations,
                    format!("selection/prepared-{generation}").into(),
                    &costs,
                    self.evaluations,
                )
                .unwrap();
            assert_eq!(result.retired.as_ref(), Some(&request));
            let account = &result.outcome.account;
            assert_eq!(account.candidates, self.baseline.candidates);
            assert_eq!(account.choice, self.baseline.choice);
            assert_eq!(
                account.evidence.selected_realization,
                self.baseline.evidence.selected_realization
            );
            assert_eq!(account.evidence.operation_id, request.operation);
            assert_eq!(account.demand, request.demand);
            let SharedPoolAdmissionOutcome::Selected { member, .. } = result.outcome.admission
            else {
                panic!("queued request refused")
            };
            assert_eq!(pool.population(), 1);
            pool.trigger(member).unwrap();
            if let Some(stale) = previous {
                assert!(pool.release(stale).is_err());
                assert_eq!(pool.population(), 1);
            }
            pool.release(member).unwrap();
            assert_eq!(pool.population(), 0);
            previous = Some(member);
            #[cfg(all(target_os = "linux", feature = "dispatch-verification-proof"))]
            assert_eq!(
                plan_verification_count() - before,
                1,
                "owner reverified the Plan"
            );
        }
    }
}
