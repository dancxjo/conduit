//! Exact lowered identities and caller-funded bytes move together at retirement.
//! A gap may include routes that have already left the live Sign inventory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StdRoutedValues {
    pub identity: conduit_plan_lowering::lowering::KernelIdentityMap,
    pub gap: Option<conduit_kernel::SignRetentionGap>,
    pub history: conduit_kernel::HostedRoutedHistory,
}

#[cfg(test)]
mod routed_capture {
    use crate::host_execution::scalar_tape_fixture::{prepare_with_offers, NoTimer, Outputs};
    use crate::{ExternalForeInput, RunControl};
    use conduit_core::{ConnectionTrack, PortDirection};
    use conduit_kernel::{scheduler::AssignedConnectionTrack, KernelEventKind};

    #[test]
    fn exact_internal_and_fore_routes_survive_drained_retirement() {
        let source = r#"plot twice (
 >> value: U64
 result: U64 >>
) = (. + .)
plot more (
 >> value: U64
 result: U64 >>
) = (. + 1)
plot chain (
 >> value: U64
 result: U64 >>
) {
 first: twice()
 last: more()
 value >> first.value
 first.result >> last.value
 last.result >> result
}
"#;
        let (mut host, plan, _) = prepare_with_offers(source, "chain", |program, temporal| {
            vec![conduit_std_offers::pure_expression_std_offer(program, temporal).unwrap()]
        });
        let fragment = &plan.fragments[0];
        let run = |host: &mut crate::StdHost, control: &RunControl, output: &mut Outputs| {
            host.run_external_plot_controlled_to(
                fragment.clone(),
                &[ExternalForeInput {
                    front_port_id: "value".into(),
                    track: ConnectionTrack::Payload,
                    bytes: 7_u64.to_le_bytes().to_vec(),
                }],
                output,
                &mut std::io::sink(),
                &mut NoTimer,
                control,
            )
        };
        let mut output = Outputs(Vec::with_capacity(1));
        let control =
            RunControl::default().with_routed_value_budget(plan.plan_id.clone(), 8 * 1024 * 1024);
        let kernel = run(&mut host, &control, &mut output)
            .unwrap()
            .kernel
            .unwrap();
        assert_eq!(
            kernel.value_allocation_capacity_before,
            kernel.value_allocation_capacity_after
        );
        assert_eq!(kernel.post_play_start_allocations, 0);
        let capture = kernel.routed_values.unwrap();
        assert_eq!(capture.identity.plan_id, plan.plan_id);
        assert_eq!(capture.identity.fragment_id, fragment.fragment_id);
        assert_eq!(capture.gap, None);
        let mut routes = capture.history.values();
        let inner = routes.next().unwrap();
        let fore = routes.next().unwrap();
        assert!(routes.next().is_none());
        for route in [&inner, &fore] {
            assert_eq!(route.event.kind, KernelEventKind::ValueRouted);
            assert!(kernel.kernel_sign.contains(&route.event));
            assert_eq!(route.track, AssignedConnectionTrack::Payload);
        }
        let connection = &fragment.connections[0];
        assert_eq!(
            capture.identity.connection_for_cord(inner.cord),
            Some(&connection.connection_id)
        );
        assert_eq!(
            capture.identity.placement_for_node(inner.event.node),
            Some(&connection.source_placement_id)
        );
        assert_eq!(
            capture
                .identity
                .port_identity(
                    inner.event.node,
                    PortDirection::Output,
                    inner.event.port.unwrap()
                )
                .unwrap()
                .port_id,
            connection.source_port_id
        );
        assert_eq!(inner.bytes, 14_u64.to_le_bytes());
        let endpoint = kernel
            .fore_endpoints
            .iter()
            .find(|p| p.cord == fore.cord)
            .unwrap();
        assert_eq!(endpoint.direction, PortDirection::Output);
        assert_eq!(endpoint.front_port_id.as_str(), "result");
        assert_eq!(fore.bytes, 15_u64.to_le_bytes());
        assert_eq!(fore.bytes, output.0[0].as_ref());
        let required = capture.history.reserved_bytes();
        for (id, budget) in [
            (plan.plan_id.clone(), required - 1),
            ("foreign".into(), required),
        ] {
            let mut refused = Outputs(Vec::with_capacity(1));
            assert!(run(
                &mut host,
                &RunControl::default().with_routed_value_budget(id, budget),
                &mut refused
            )
            .is_err());
            assert!(refused.0.is_empty());
        }
        let exact = RunControl::default().with_routed_value_budget(plan.plan_id.clone(), required);
        let repeated = run(&mut host, &exact, &mut Outputs(Vec::with_capacity(1)))
            .unwrap()
            .kernel
            .unwrap();
        assert_eq!(repeated.routed_values.unwrap().history, capture.history);
        let next = run(
            &mut host,
            &RunControl::default(),
            &mut Outputs(Vec::with_capacity(1)),
        )
        .unwrap()
        .kernel
        .unwrap();
        assert!(next.routed_values.is_none());
    }
}
