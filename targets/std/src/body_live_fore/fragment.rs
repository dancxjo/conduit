//! Bounded ingress for a selected local closing Flow and an optional admitted seed.
use super::*;
use conduit_core::{verify_plan_fragment, PlanFragment};

impl BodyLiveForeQueue {
    pub fn for_local_flow_fragment(
        fragment: &PlanFragment,
        flow: &str,
        seed: crate::ExternalForeInput,
        control: RunControl,
        queue_slots: usize,
        maximum_items: u16,
    ) -> Result<Self, String> {
        Self::prepare_local_flow_fragment(
            fragment,
            flow,
            Some(seed),
            control,
            queue_slots,
            maximum_items,
            false,
        )
    }

    /// Admit one live Flow on a fragment whose only input is that Flow.
    pub fn for_local_unseeded_flow_fragment(
        fragment: &PlanFragment,
        flow: &str,
        control: RunControl,
        queue_slots: usize,
        maximum_items: u16,
    ) -> Result<Self, String> {
        Self::prepare_local_flow_fragment(
            fragment,
            flow,
            None,
            control,
            queue_slots,
            maximum_items,
            false,
        )
    }

    /// Bind only this local Fore. The cohort admits its other inputs separately.
    pub(crate) fn for_cohort_local_flow(
        fragment: &PlanFragment,
        flow: &str,
        control: RunControl,
        queue_slots: usize,
        maximum_items: u16,
    ) -> Result<Self, String> {
        Self::prepare_local_flow_fragment(
            fragment,
            flow,
            None,
            control,
            queue_slots,
            maximum_items,
            true,
        )
    }

    fn prepare_local_flow_fragment(
        fragment: &PlanFragment,
        flow: &str,
        seed: Option<crate::ExternalForeInput>,
        control: RunControl,
        queue_slots: usize,
        maximum_items: u16,
        has_separate_ingress: bool,
    ) -> Result<Self, String> {
        if !verify_plan_fragment(fragment)
            || queue_slots == 0
            || queue_slots > MAX_LIVE_FORE_SLOTS
            || queue_slots > usize::from(maximum_items)
            || maximum_items > 64
        {
            return Err("live Fore requires a sealed fragment and bounded queue".into());
        }
        let inputs: Vec<_> = fragment
            .fore_ports
            .iter()
            .filter(|port| port.direction == PortDirection::Input)
            .collect();
        let port = inputs
            .iter()
            .find(|port| port.front_port_id.as_str() == flow)
            .ok_or("live Flow input is missing")?;
        let is_bounded_local = |port: &PlannedForePort| {
            port.track == ConnectionTrack::Payload
                && port.selected_line.is_none()
                && port.abnormal_kind.is_none()
                && (1..=131_072).contains(&port.byte_capacity)
        };
        if port.temporal != (PortTemporal::Flow { closes: true }) || !is_bounded_local(port) {
            return Err("live fragment requires a bounded local closing Flow".into());
        }
        if !has_separate_ingress
            && (inputs.len() != 1 + usize::from(seed.is_some())
                || inputs.iter().any(|port| !is_bounded_local(port)))
        {
            return Err(
                "live fragment requires one local closing Flow and an optional seed input".into(),
            );
        }
        let initial = seed
            .map(|seed| {
                let seed_port = inputs
                    .iter()
                    .find(|candidate| {
                        candidate.front_port_id == seed.front_port_id
                            && candidate.front_port_id != port.front_port_id
                    })
                    .ok_or("seed Fore input is missing")?;
                if !matches!(
                    seed_port.temporal,
                    PortTemporal::Value | PortTemporal::Flow { closes: true }
                ) || seed.track != ConnectionTrack::Payload
                    || seed.bytes.len() > seed_port.byte_capacity as usize
                    || seed_port.value_contract.as_ref().map_or_else(
                        || {
                            conduit_core::validate_primitive_info(
                                seed_port.value_kind.as_str(),
                                &seed.bytes,
                            )
                            .is_err()
                        },
                        |contract| contract.validate(&seed.bytes).is_err(),
                    )
                {
                    return Err("live fragment seed violates its sealed contract");
                }
                Ok(((**seed_port).clone(), seed.bytes))
            })
            .transpose()?;
        Ok(Self {
            plan_id: fragment.plan_id.clone(),
            fragment_id: Some(fragment.fragment_id.clone()),
            port: (**port).clone(),
            maximum_items,
            control,
            initial,
            wait_timeout: None,
            state: Arc::new(Mutex::new(QueueState {
                slots: (0..queue_slots)
                    .map(|_| Vec::with_capacity(port.byte_capacity as usize))
                    .collect(),
                free: (0..queue_slots).collect(),
                queued: VecDeque::with_capacity(queue_slots),
                submitted: 0,
                kernel_admitted: 0,
                close_requested: false,
                kernel_closed: false,
                play_terminal: false,
                play_started: false,
                started_at: None,
                idle_stop: None,
            })),
        })
    }

    /// Transfer the current head into the selected fragment. Full leaves its
    /// bytes and sequence in Host custody until the same input can be accepted.
    pub(crate) fn feed_protected_fragment(
        &self,
        runtime: &mut crate::InstalledRemoteFragment,
    ) -> Result<bool, String> {
        use conduit_kernel::scheduler::RemoteIngressOutcome;
        let result = self.with_front(|front, _| {
            front
                .map(|(sequence, bytes)| {
                    runtime
                        .admit_local_fore_input(&self.port().front_port_id, sequence, bytes)
                        .map(|outcome| (sequence, outcome))
                })
                .transpose()
        })?;
        match result {
            Some((sequence, RemoteIngressOutcome::Accepted { sequence: accepted }))
                if sequence == accepted =>
            {
                self.acknowledge(sequence)?;
                Ok(true)
            }
            Some((sequence, RemoteIngressOutcome::Full { sequence: pending }))
                if sequence == pending =>
            {
                Ok(false)
            }
            None => Ok(false),
            Some(_) => {
                Err("protected Fore admission outcome differs from its expected sequence".into())
            }
        }
    }

    pub(crate) fn matches_local_flow_fragment(
        &self,
        fragment: &PlanFragment,
        control: &RunControl,
    ) -> bool {
        self.plan_id == fragment.plan_id
            && self.fragment_id.as_ref() == Some(&fragment.fragment_id)
            && self.control.same_source(control)
            && self.port.temporal == (PortTemporal::Flow { closes: true })
            && self
                .initial()
                .is_none_or(|(seed, _)| fragment.fore_ports.contains(seed))
            && fragment.fore_ports.contains(&self.port)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ExternalForeDelivery, ExternalForeOutputAdapter, StdHost, ThreadTimer};
    use conduit_core::{kind_id, port_id, CheckedValueContract};
    use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
    use conduit_plot::{ProfileCatalog, StartupCatalog};

    #[test]
    fn unseeded_fragment_accepts_one_live_flow_and_drains_it() {
        let value = CheckedValueContract::new(kind_id("value/bytes"), 64, vec![]).unwrap();
        let trigger = CheckedValueContract::new(kind_id("value/u64"), 8, vec![]).unwrap();
        let mut startup = StartupCatalog::new();
        let mut profiles = ProfileCatalog::new();
        startup
            .insert_value_kind_alias("Payload", value.value_kind.clone())
            .unwrap();
        conduit_semantic_catalog::install_flow_coalesce_finite_kind(
            &value,
            &mut startup,
            &mut profiles,
        )
        .unwrap();
        let source = conduit_plot::parse_syntax_document(
            "plot one-flow (\n >> input: Payload...| <= 64B\n current: $Payload <= 64B >>\n) {\n latest: flow/coalesce-latest-finite\n input >> latest.in\n latest.out >> current\n}\n",
        );
        let checked = conduit_plot::check_syntax_document(&source, &startup).unwrap();
        let authored =
            conduit_plot::expand_canonical_plot_for_authoring(&checked, "one-flow", &profiles)
                .unwrap();
        let mut host = StdHost::new();
        host.install_finite_current_sampling(&value, &trigger)
            .unwrap();
        let hosts = [host.advertisement().clone()];
        let placements =
            conduit_planner::default_expanded_placements(&authored.expanded, &hosts).unwrap();
        let limits = [
            (PortDirection::Input, "input"),
            (PortDirection::Output, "current"),
        ]
        .into_iter()
        .map(|(direction, name)| {
            (
                ForeBoundaryKey {
                    direction,
                    front_port_id: port_id(name),
                    track: ConnectionTrack::Payload,
                },
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: 64,
                },
            )
        })
        .collect();
        let mut plan = conduit_planner::plan_expanded_authoring_with_options(
            &authored,
            &hosts,
            &placements,
            &["conduit.base/local@1".into()],
            PlanningOptions {
                connection_bases: &Default::default(),
                line_candidates: &Default::default(),
                connection_item_capacity: 1,
                connection_byte_capacity: 64,
                authority_grants: &[],
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &limits,
        )
        .unwrap();

        #[derive(Default)]
        struct CurrentValues(Vec<Vec<u8>>);
        impl ExternalForeOutputAdapter for CurrentValues {
            fn deliver(&mut self, output: ExternalForeDelivery) -> Result<(), String> {
                if output.track == ConnectionTrack::Payload {
                    self.0.push(output.bytes.to_vec());
                }
                Ok(())
            }
        }

        let fragment = plan.fragments.pop().unwrap();
        let control = RunControl::default();
        let queue = BodyLiveForeQueue::for_local_unseeded_flow_fragment(
            &fragment,
            "input",
            control.clone(),
            1,
            2,
        )
        .unwrap();
        assert!(!queue.matches_local_flow_fragment(&fragment, &RunControl::default()));
        assert_eq!(
            queue.submit(b"first").unwrap(),
            BodyLiveForeAdmission::Accepted { sequence: 0 }
        );
        assert_eq!(
            queue.submit(b"second").unwrap(),
            BodyLiveForeAdmission::Full
        );
        queue.close().unwrap();

        let mut output = CurrentValues::default();
        host.run_external_plot_live_to(
            fragment,
            &queue,
            &mut output,
            &mut std::io::sink(),
            &mut ThreadTimer,
            &control,
        )
        .unwrap();
        assert_eq!(output.0, [b"first".to_vec()]);
        assert_eq!(queue.status().kernel_admitted, 1);
        assert!(queue.status().play_terminal);
    }
}
