//! Prepare and pump independent local Fores without sharing their sequence or credit.

use super::*;
use core::mem::size_of;

pub(super) fn prepare(
    planned: &[&LoweredForePort],
    queues: &[&BodyLiveForeQueue],
) -> Result<Vec<LiveForeFeeder>, String> {
    if let [queue] = queues {
        return LiveForeFeeder::prepare(planned, queue).map(|feeder| vec![feeder]);
    }
    let first = queues.first().ok_or("live Fore set is empty")?;
    if queues.len() > conduit_body::MAX_BODY_PLOTS
        || planned.len() != queues.len()
        || queues
            .iter()
            .any(|queue| queue.initial().is_some() || !queue.shares_wake_source(first))
    {
        return Err("live Fore set differs from its admitted Body input extent or control".into());
    }
    queues
        .iter()
        .try_fold(0_u16, |total, queue| {
            total.checked_add(queue.maximum_items())
        })
        .ok_or("live Fore total item allowance overflow")?;

    let mut feeders = Vec::with_capacity(queues.len());
    for &port in planned {
        let mut matching = queues.iter().filter(|queue| {
            let selected = queue.port();
            selected.front_port_id == port.front_port_id && selected.track == port.track
        });
        let queue = matching
            .next()
            .ok_or("live Fore set omitted a selected input")?;
        if matching.next().is_some()
            || feeders.iter().any(|feeder: &LiveForeFeeder| {
                feeder.queue.port() == queue.port()
                    || feeder.targets.contains(&(port.endpoint, port.cord))
            })
        {
            return Err("live Fore set repeats an input or its numeric target".into());
        }
        feeders.push(LiveForeFeeder::prepare(&[port], queue)?);
    }
    Ok(feeders)
}

pub(super) fn funded_backing_bytes(feeders: &[LiveForeFeeder], capacity: usize) -> Option<usize> {
    feeders.iter().try_fold(
        capacity.checked_mul(size_of::<LiveForeFeeder>())?,
        |bytes, feeder| {
            if feeder.initial_targets.capacity() != 0 {
                return None;
            }
            bytes
                .checked_add(
                    feeder
                        .targets
                        .capacity()
                        .checked_mul(size_of::<(RemoteEndpointId, CordId)>())?,
                )?
                .checked_add(feeder.queue.face_interaction_backing_bytes()?)
        },
    )
}

pub(super) fn feed_next(
    feeders: &mut [LiveForeFeeder],
    ingress: &mut impl ForeIngress,
) -> Result<(), String> {
    feeders
        .iter_mut()
        .try_for_each(|feeder| feeder.feed_next(ingress))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Ingress {
        pressured: bool,
        attempts: Vec<(RemoteEndpointId, u64)>,
        closes: Vec<(RemoteEndpointId, CordId)>,
    }

    impl ForeIngress for Ingress {
        fn has_ready_work(&self) -> bool {
            false
        }

        fn admit(
            &mut self,
            targets: &[(RemoteEndpointId, CordId)],
            sequence: u64,
            _: &[u8],
        ) -> Result<RemoteIngressOutcome, String> {
            let endpoint = targets[0].0;
            self.attempts.push((endpoint, sequence));
            if endpoint == RemoteEndpointId(1) && self.pressured {
                return Ok(RemoteIngressOutcome::Full { sequence });
            }
            Ok(RemoteIngressOutcome::Accepted { sequence })
        }

        fn close(&mut self, endpoint: RemoteEndpointId, cord: CordId) -> Result<(), String> {
            self.closes.push((endpoint, cord));
            Ok(())
        }
    }

    #[test]
    fn one_live_fore_under_pressure_does_not_block_the_other_or_share_its_sequence() {
        let plan = crate::flow_activation::authored_todo_plan();
        let control = crate::RunControl::default();
        let first = BodyLiveForeQueue::for_todo_plan(&plan, control.clone(), 1).unwrap();
        let second = BodyLiveForeQueue::for_todo_plan(&plan, control, 1).unwrap();
        let lowered = conduit_plan_lowering::lowering::lower_plan_fragment_for_profile_from_plan(
            &plan,
            &plan.fragments[0].fragment_id,
            crate::installed_std::state_storage_profile(),
        )
        .unwrap();
        let mut port = lowered
            .fore_ports
            .into_iter()
            .find(|port| port.direction == PortDirection::Input)
            .unwrap();
        port.endpoint = RemoteEndpointId(1);
        port.cord = CordId(4);
        let first_feeder = LiveForeFeeder::prepare(&[&port], &first).unwrap();
        assert!(prepare(&[&port, &port], &[&first, &second]).is_err());

        // Each fixture queue has a separately prepared numeric kernel route.
        // Route-name uniqueness is checked above at grouped preparation.
        port.endpoint = RemoteEndpointId(2);
        port.cord = CordId(5);
        let second_feeder = LiveForeFeeder::prepare(&[&port], &second).unwrap();
        let mut group = PreparedForeInputs::Live(vec![first_feeder, second_feeder]);
        assert_eq!(group.input_items(), 128);
        assert_eq!(group.input_items_for_port(&port, 128), 64);
        let PreparedForeInputs::Live(feeders) = &mut group else {
            unreachable!()
        };
        let command = conduit_todo_plot::TodoCommand::Add {
            text: "Milk".into(),
        }
        .encode_info()
        .unwrap();
        first.submit(&command).unwrap();
        second.submit(&command).unwrap();
        second.close().unwrap();

        let mut ingress = Ingress {
            pressured: true,
            attempts: Vec::new(),
            closes: Vec::new(),
        };
        feed_next(feeders, &mut ingress).unwrap();
        assert_eq!(first.status().kernel_admitted, 0);
        assert_eq!(second.status().kernel_admitted, 1);
        ingress.pressured = false;
        feed_next(feeders, &mut ingress).unwrap();
        assert_eq!(first.status().kernel_admitted, 1);
        assert_eq!(
            ingress.attempts,
            vec![
                (RemoteEndpointId(1), 0),
                (RemoteEndpointId(2), 0),
                (RemoteEndpointId(1), 0)
            ]
        );
        assert_eq!(ingress.closes, vec![(RemoteEndpointId(2), CordId(5))]);
        assert!(!first.status().kernel_closed);
        assert!(second.status().kernel_closed);
    }
}
