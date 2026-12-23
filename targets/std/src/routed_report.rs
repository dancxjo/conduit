//! Exact lowered identities and caller-funded bytes move together at retirement.
//! A gap may include routes that have already left the live Sign inventory.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StdRoutedValues {
    pub(crate) play: conduit_core::ActivePlayId,
    pub(crate) identity: conduit_plan_lowering::lowering::KernelIdentityMap,
    pub(crate) gap: Option<conduit_kernel::SignRetentionGap>,
    pub(crate) history: conduit_kernel::HostedRoutedHistory,
}

use conduit_core::{
    ConnectionTrack, PlanFragment, PlannedConnection, PlannedForePort, PortDirection,
};
use conduit_kernel::{
    routed_sign::RoutedValue, scheduler::AssignedConnectionTrack, KernelEventKind,
};

impl StdRoutedValues {
    pub fn retention_gap(&self) -> Option<&conduit_kernel::SignRetentionGap> {
        self.gap.as_ref()
    }
}

/// The exact sealed declaration carrying these bytes. A Fore has no Core Cord ID.
pub enum StdRouteTarget<'a> {
    Cord(&'a PlannedConnection),
    Output(&'a PlannedForePort),
}
pub struct StdRoute<'a> {
    pub value: RoutedValue<'a>,
    pub target: StdRouteTarget<'a>,
}

impl crate::StdKernelExecutionReport {
    /// Correlate the complete surviving inventory after retirement. The fragment
    /// seal covers Source and the carried track kinds. This does not authenticate
    /// the caller or establish that the history preceding a retention gap survives.
    pub fn correlated_routes<'a>(
        &'a self,
        fragment: &'a PlanFragment,
    ) -> Result<Vec<StdRoute<'a>>, &'static str> {
        let capture = self.routed_values.as_ref().ok_or("routed capture absent")?;
        let map = &capture.identity;
        if !self.active_play.has_canonical_id()
            || self.active_play.active_play_id != self.active_play_id
            || capture.play != self.active_play_id
            || self.identity.active_play_id != capture.play
            || self.identity.plan_id != fragment.plan_id
            || self.active_play.plan_id != fragment.plan_id
            || self.active_play.host_id != fragment.host_id
            || self.active_play.boot_id != fragment.boot_id
            || map.plan_id != fragment.plan_id
            || map.fragment_id != fragment.fragment_id
            || !conduit_core::verify_plan_fragment(fragment)
        {
            return Err("routed capture differs from sealed fragment or Play");
        }
        let mut signs = self
            .kernel_sign
            .iter()
            .filter(|s| s.kind == KernelEventKind::ValueRouted);
        let values = capture.history.values();
        let mut result = Vec::new();
        result
            .try_reserve_exact(values.len())
            .map_err(|_| "route inventory reservation failed")?;
        for value in values {
            if signs.next() != Some(&value.event) {
                return Err("routed Sign missing or out of order");
            }
            let placement = map
                .placement_for_node(value.event.node)
                .ok_or("missing route producer")?;
            let port = &map
                .port_identity(
                    value.event.node,
                    PortDirection::Output,
                    value.event.port.ok_or("missing route port")?,
                )
                .ok_or("unknown route port")?
                .port_id;
            let track = match value.track {
                AssignedConnectionTrack::Payload => ConnectionTrack::Payload,
                AssignedConnectionTrack::NormalClose => ConnectionTrack::NormalClose,
                AssignedConnectionTrack::AbnormalTerminal => ConnectionTrack::AbnormalTerminal,
                AssignedConnectionTrack::Quiescence => ConnectionTrack::Quiescence,
            };
            let (target, capacity) =
                if let Some(endpoint) = map.fore_endpoints.iter().find(|e| e.cord == value.cord) {
                    let fore = fragment
                        .fore_ports
                        .iter()
                        .find(|f| {
                            f.direction == PortDirection::Output
                                && endpoint.direction == f.direction
                                && endpoint.track == track
                                && f.track == track
                                && f.front_port_id == endpoint.front_port_id
                                && f.value_kind == endpoint.value_kind
                                && &f.placement_id == placement
                                && &f.gear_port_id == port
                        })
                        .ok_or("route differs from output Fore")?;
                    (StdRouteTarget::Output(fore), fore.byte_capacity)
                } else {
                    let id = map
                        .connection_for_cord(value.cord)
                        .ok_or("unknown routed Cord")?;
                    let cord = fragment
                        .connections
                        .iter()
                        .find(|c| {
                            &c.connection_id == id
                                && c.track == track
                                && &c.source_placement_id == placement
                                && &c.source_port_id == port
                        })
                        .ok_or("route differs from sealed Cord")?;
                    (StdRouteTarget::Cord(cord), cord.byte_capacity)
                };
            if value.bytes.len() > capacity as usize
                || (matches!(
                    track,
                    ConnectionTrack::NormalClose | ConnectionTrack::Quiescence
                ) && !value.bytes.is_empty())
            {
                return Err("invalid routed track extent");
            }
            result.push(StdRoute { value, target });
        }
        if signs.next().is_some() {
            return Err("routed Sign lacks content");
        }
        Ok(result)
    }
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
        let checked = kernel.correlated_routes(fragment).unwrap();
        assert!(
            matches!(checked[0].target, super::StdRouteTarget::Cord(c) if c == &fragment.connections[0])
        );
        assert!(
            matches!(checked[1].target, super::StdRouteTarget::Output(f) if f.front_port_id.as_str() == "result")
        );
        let mut changed = fragment.clone();
        changed.source_document_id = "different".into();
        assert!(kernel.correlated_routes(&changed).is_err());
        let mut wrong = kernel.clone();
        let map = &mut wrong.routed_values.as_mut().unwrap().identity;
        map.fore_endpoints
            .iter_mut()
            .find(|e| e.direction == PortDirection::Output)
            .unwrap()
            .value_kind = "foreign".into();
        assert!(wrong.correlated_routes(fragment).is_err());
        let mut reordered = kernel.clone();
        reordered.kernel_sign.reverse();
        assert!(reordered.correlated_routes(fragment).is_err());
        let mut missing = kernel.clone();
        missing
            .kernel_sign
            .retain(|s| s.kind != KernelEventKind::ValueRouted);
        assert!(missing.correlated_routes(fragment).is_err());
        let capture = kernel.routed_values.as_ref().unwrap();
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
        let mut repeated = run(&mut host, &exact, &mut Outputs(Vec::with_capacity(1)))
            .unwrap()
            .kernel
            .unwrap();
        assert_eq!(
            repeated.routed_values.as_ref().unwrap().history,
            capture.history
        );
        repeated.routed_values = Some(capture.clone());
        assert!(repeated.correlated_routes(fragment).is_err());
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
