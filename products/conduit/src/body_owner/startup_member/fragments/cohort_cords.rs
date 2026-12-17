//! Resolve and attach the exact selected Cord endpoints.
use super::*;
use conduit_plan_lowering::lowering::RemoteCordDirection;

impl Owner {
    /// Prepare one planned inter-member Cord. Arm the selected sink before
    /// submitting both handshakes, then wait for the two exact acknowledgments.
    pub(in crate::durable_host::owner::controller::startup_member) fn prepare_next_fragment_cohort_cord(
        &self,
        root: &Path,
        cohort: &mut FragmentMemberCohort,
        index: usize,
    ) -> Result<bool, String> {
        use crate::durable_host_control::startup_member::FragmentCordRequest;
        if cohort.abort_started {
            return Err("fragment Cord cannot prepare after cohort Abort begins".into());
        }
        if let Some((_, refusal)) = &cohort.unacknowledged {
            return Err(format!(
                "member fragment preparation was not acknowledged: {refusal}"
            ));
        }
        let proposal = self
            .session
            .realization()
            .filter(|proposal| proposal.play.is_none())
            .ok_or("fragment Cord requires the original unstarted proposal")?;
        let selected = proposal
            .plan
            .plots
            .iter()
            .map(|plot| &plot.plan)
            .chain(
                proposal
                    .plan
                    .mask_topologies
                    .iter()
                    .flat_map(|topology| &topology.chains)
                    .map(|chain| &chain.plan),
            )
            .flat_map(|plan| &plan.fragments)
            .flat_map(|fragment| {
                fragment.connections.iter().filter_map(|cord| {
                    let line = cord.selected_line.as_ref()?;
                    (line.binding.source.host_id == fragment.host_id
                        && line.binding.source.boot_id == fragment.boot_id)
                        .then_some((&fragment.plan_id, &cord.connection_id))
                })
            })
            .nth(index);
        let Some((plot_plan, connection)) = selected else {
            return Ok(false);
        };
        let local = |direction| {
            let mut exact = None;
            let relatives = cohort.prepared.iter().map(|member| -> Result<_, String> {
                self.require_current_native_member(&member.selection.member)?;
                Ok((&member.selection.member.host_advertisement, &member.receipt))
            });
            let owner = cohort
                .local
                .iter()
                .map(|local| Ok((self.host.advertisement(), local.receipt())));
            for (member_index, participant) in relatives.chain(owner).enumerate() {
                let (advertisement, receipt) = participant?;
                let scope = PreparedBodyFragment::prepare_for_host(
                    &proposal.wake,
                    &proposal.plan,
                    &cohort.play,
                    advertisement,
                )
                .map_err(|_| "fragment Cord host no longer matches the proposal")?;
                for slot in scope.local_fragments().flatten() {
                    let fragment = slot.fragment();
                    if &fragment.plan_id != plot_plan {
                        continue;
                    }
                    let selected = fragment.connections.iter().any(|cord| {
                        &cord.connection_id == connection
                            && cord.selected_line.as_ref().is_some_and(|line| {
                                let endpoint = match direction {
                                    RemoteCordDirection::Egress => &line.binding.source,
                                    RemoteCordDirection::Ingress => &line.binding.sink,
                                };
                                endpoint.host_id == fragment.host_id
                                    && endpoint.boot_id == fragment.boot_id
                            })
                    });
                    if !selected {
                        continue;
                    }
                    let receipt = receipt
                        .fragments
                        .iter()
                        .find(|receipt| {
                            receipt.fragment_id == fragment.fragment_id
                                && receipt.play.plan_id == fragment.plan_id
                        })
                        .ok_or("member receipt omitted the exact Cord endpoint")?;
                    if exact.replace((member_index, receipt.clone())).is_some() {
                        return Err("member Cord endpoint appears more than once".into());
                    }
                }
            }
            exact.ok_or_else(|| "member Cord endpoint is absent".to_string())
        };
        let (source_index, source) = local(RemoteCordDirection::Egress)?;
        let (sink_index, sink) = local(RemoteCordDirection::Ingress)?;
        if source_index == sink_index {
            return Err("protected Cord requires two independently prepared members".into());
        }
        let cord = FragmentCordRequest {
            connection: connection.clone(),
            source,
            sink,
        };
        let remote_count = cohort.prepared.len();
        if source_index == remote_count || sink_index == remote_count {
            let remote_index = source_index.min(sink_index);
            let owner_is_sink = sink_index == remote_count;
            let local = cohort
                .local
                .as_mut()
                .ok_or("missing original owner Cord endpoint")?;
            let remote = &mut cohort.prepared[remote_index].carrier;
            if owner_is_sink {
                local.prepare_cord(
                    &self.host,
                    root,
                    &proposal.wake,
                    &proposal.plan,
                    &cord,
                    true,
                )?;
            } else {
                remote.arm_fragment_cord(&cord)?;
            }
            remote.send_prepare_fragment_cord(&cord)?;
            let local_result = local.prepare_cord(
                &self.host,
                root,
                &proposal.wake,
                &proposal.plan,
                &cord,
                false,
            );
            // Settle the exact in-flight reply even if the local handshake
            // failed, so a later Abort does not read a Cord reply as its ACK.
            let remote_result = remote.receive_prepared_fragment_cord(&cord);
            remote_result.and(local_result).map_err(|error| {
                format!("prepare protected Cord {:?}: {error}", cord.connection)
            })?;
        } else {
            cohort.prepared[sink_index]
                .carrier
                .arm_fragment_cord(&cord)?;
            cohort.prepared[sink_index]
                .carrier
                .send_prepare_fragment_cord(&cord)?;
            let source_sent = cohort.prepared[source_index]
                .carrier
                .send_prepare_fragment_cord(&cord);
            let sink_result = cohort.prepared[sink_index]
                .carrier
                .receive_prepared_fragment_cord(&cord);
            let source_result = source_sent.and_then(|()| {
                cohort.prepared[source_index]
                    .carrier
                    .receive_prepared_fragment_cord(&cord)
            });
            source_result.and(sink_result).map_err(|error| {
                format!("prepare protected Cord {:?}: {error}", cord.connection)
            })?;
        }
        Ok(true)
    }
}
