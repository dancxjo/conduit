use super::*;

impl ChatStateHost {
    pub(in crate::installed_std) fn retained_heap_bytes(&self) -> Option<usize> {
        self.state
            .retained_heap_bytes()?
            .checked_add(self.projection.retained_heap_bytes()?)?
            .checked_add(self.bytes.len())
    }
}

pub(in crate::installed_std) fn budget(
    placement: &conduit_core::PlannedGear,
) -> Result<(BackBudget, usize), String> {
    let (layout, input) = ChatFaceConfiguration::planned_preparation(&placement.configuration)
        .map_err(|error| format!("Chat workspace preflight: {error:?}"))?;
    let output = u32::try_from(layout.wire_bound).map_err(|_| "Chat wire bound overflow")?;
    let value_bytes = output
        .checked_add(super::input_extent(placement, input))
        .ok_or("Chat value bound overflow")?;
    // Reserve the initial connection and one request for each message Fore.
    let host_requests = if placement.implementation_id.as_str() == AUTHORED_IMPLEMENTATION {
        4
    } else {
        2
    };
    Ok((
        BackBudget {
            value_items: 2,
            value_bytes,
            host_requests,
            sign_items: 32,
            maximum_value_bytes: output,
        },
        layout.preparation_peak_bound,
    ))
}

pub(in crate::installed_std) fn prepare_body_hosts(
    fragments: &[&conduit_core::PlanFragment],
    nodes: usize,
    funded: bool,
) -> Result<Vec<Option<ChatStateHost>>, String> {
    let placements = || fragments.iter().flat_map(|part| &part.placements);
    if !placements().any(selected) {
        return Ok(Vec::new());
    }
    let mut hosts = Vec::with_capacity(nodes);
    for placement in placements() {
        if !selected(placement) {
            hosts.push(None);
            continue;
        }
        let layout = if funded {
            Some(
                ChatFaceConfiguration::planned_preparation(&placement.configuration)
                    .map_err(|error| format!("Chat workspace preflight: {error:?}"))?
                    .0,
            )
        } else {
            None
        };
        let host = ChatStateHost::new(configuration(placement)?)
            .map_err(|error| format!("prepare Body Chat state: {error:?}"))?;
        if layout.is_some_and(|layout| {
            host.bytes.len() > layout.wire_bound
                || host
                    .retained_heap_bytes()
                    .is_none_or(|bytes| bytes > layout.retained_heap_bound)
        }) {
            return Err("prepared Chat workspace exceeds its funded bound".into());
        }
        hosts.push(Some(host));
    }
    Ok(hosts)
}

pub(in crate::installed_std) fn prepare_body_chat<const N: usize>(
    fragments: &[&conduit_core::PlanFragment],
    lowered: &conduit_plan_lowering::fragment_set::LoweredFragmentSet,
    funded: bool,
) -> Result<(Vec<Option<ChatStateHost>>, [u16; N]), String> {
    let mut submit_limits = [0; N];
    for (fragment, partition) in fragments.iter().zip(&lowered.partitions) {
        for placement in &fragment.placements {
            if placement.implementation_id.as_str()
                == conduit_std_offers::NATIVE_CHAT_SUBMIT_IMPLEMENTATION
            {
                let node = partition
                    .identity
                    .node_for_placement(&placement.placement_id)
                    .ok_or("native Chat submit has no selected kernel node")?;
                let limit = submit_limits
                    .get_mut(usize::from(node.0))
                    .ok_or("native Chat submit exceeds the admitted node table")?;
                *limit = super::submit::maximum_message_bytes(placement)?;
            }
        }
    }
    let hosts = prepare_body_hosts(fragments, usize::from(lowered.nodes), funded)?;
    Ok((hosts, submit_limits))
}
