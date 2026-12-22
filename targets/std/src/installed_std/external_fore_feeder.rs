//! Bounded external Fore ingress for an ordinary installed Play.
//! Finite sequences retain caller-owned inputs and one counter per sealed Flow;
//! admission fans out over exact numeric targets before the next value or close.

use std::collections::BTreeSet;

use crate::{installed_std::InstalledScheduler, BodyLiveForeQueue, ExternalForeInput};
use conduit_core::{PortDirection, PortTemporal};
use conduit_kernel::scheduler::RemoteIngressOutcome;
use conduit_kernel::{CordId, RemoteEndpointId};
use conduit_plan_lowering::lowering::LoweredForePort;

pub(super) const MAX_SEQUENCE_ITEMS: u16 = 64;

pub(super) enum PreparedForeInputs<'a> {
    Single(Vec<SingleInput<'a>>),
    Sequential(SequentialForeFeeder<'a>),
    Live(Box<LiveForeFeeder>),
}

pub(super) struct SingleInput<'a> {
    bytes: &'a [u8],
    targets: Vec<(RemoteEndpointId, CordId)>,
}

impl<'a> PreparedForeInputs<'a> {
    pub(super) fn funded_backing_bytes(&self) -> Option<usize> {
        match self {
            Self::Single(entries) => entries.iter().try_fold(
                entries
                    .capacity()
                    .checked_mul(core::mem::size_of::<SingleInput<'_>>())?,
                |bytes, entry| {
                    bytes.checked_add(
                        entry
                            .targets
                            .capacity()
                            .checked_mul(core::mem::size_of::<(RemoteEndpointId, CordId)>())?,
                    )
                },
            ),
            Self::Live(feeder) => {
                use core::mem::size_of;
                let target_bytes = feeder
                    .targets
                    .capacity()
                    .checked_mul(size_of::<(RemoteEndpointId, CordId)>())?;
                if feeder.initial_targets.capacity() != 0 || feeder.peer.is_some() {
                    return None;
                }
                size_of::<LiveForeFeeder>()
                    .checked_add(target_bytes)?
                    .checked_add(feeder.queue.face_interaction_backing_bytes()?)
            }
            _ => None,
        }
    }

    /// Exact finite local inputs for the funded Body residence profile. No
    /// ordered-set allocation is needed; each sealed Fore is admitted once.
    pub(super) fn prepare_funded_single(
        planned: &[&LoweredForePort],
        supplied: &'a [ExternalForeInput],
    ) -> Result<Self, String> {
        if planned.len() > 64
            || supplied.len() > 64
            || supplied.iter().enumerate().any(|(i, input)| {
                supplied[..i].iter().any(|other| {
                    other.front_port_id == input.front_port_id && other.track == input.track
                })
            })
        {
            return Err("funded Body Fore input extent or duplicate".into());
        }
        if planned.iter().any(|port| {
            port.selected_line.is_some()
                || !supplied.iter().any(|input| {
                    input.front_port_id == port.front_port_id && input.track == port.track
                })
        }) || supplied.iter().any(|input| {
            !planned
                .iter()
                .any(|port| input.front_port_id == port.front_port_id && input.track == port.track)
        }) {
            return Err("funded Body Fore input set differs from the sealed Plan".into());
        }
        let mut entries = Vec::with_capacity(supplied.len());
        for input in supplied {
            let count = planned
                .iter()
                .filter(|port| {
                    input.front_port_id == port.front_port_id && input.track == port.track
                })
                .count();
            let mut targets = Vec::with_capacity(count);
            for port in planned.iter().filter(|port| {
                input.front_port_id == port.front_port_id && input.track == port.track
            }) {
                port.validate_value(&input.bytes)
                    .map_err(|_| "funded Body Fore value differs from its contract")?;
                targets.push((port.endpoint, port.cord));
            }
            entries.push(SingleInput {
                bytes: &input.bytes,
                targets,
            });
        }
        Ok(Self::Single(entries))
    }

    pub(super) fn finite_preparation_backing_bound(inputs: usize, ports: usize) -> Option<usize> {
        inputs
            .checked_mul(core::mem::size_of::<SingleInput<'_>>())?
            .checked_add(ports.checked_mul(core::mem::size_of::<(RemoteEndpointId, CordId)>())?)
    }

    pub(super) fn prepare_stream(
        planned: &[&LoweredForePort],
        supplied: &'a [ExternalForeInput],
        config: crate::ExternalForeStreamConfig,
    ) -> Result<Self, String> {
        SequentialForeFeeder::prepare_stream(planned, supplied, config).map(Self::Sequential)
    }
    pub(super) fn stream_stats(&self) -> Option<crate::ExternalForeStreamStats> {
        match self {
            Self::Sequential(feeder) => feeder.stream,
            _ => None,
        }
    }
    pub(super) fn prepare_live(
        planned: &[&LoweredForePort],
        queue: &BodyLiveForeQueue,
    ) -> Result<Self, String> {
        LiveForeFeeder::prepare(planned, queue).map(|feeder| Self::Live(Box::new(feeder)))
    }
    pub(super) fn prepare(
        planned: &[&LoweredForePort],
        supplied: &'a [ExternalForeInput],
        sequential: bool,
    ) -> Result<Self, String> {
        if sequential {
            return SequentialForeFeeder::prepare(planned, supplied).map(Self::Sequential);
        }
        let planned_keys = planned
            .iter()
            .map(|port| (&port.front_port_id, port.track))
            .collect::<BTreeSet<_>>();
        let supplied_keys = supplied
            .iter()
            .map(|input| (&input.front_port_id, input.track))
            .collect::<BTreeSet<_>>();
        if supplied.len() != planned_keys.len() || supplied_keys != planned_keys {
            return Err("external Fore input set does not match the sealed Plan".into());
        }
        let mut entries = Vec::with_capacity(planned_keys.len());
        for (front_port_id, track) in planned_keys {
            let input = supplied
                .iter()
                .find(|input| input.front_port_id == *front_port_id && input.track == track)
                .ok_or_else(|| {
                    format!(
                        "external Fore input '{}' is missing",
                        front_port_id.as_str()
                    )
                })?;
            let branches = planned
                .iter()
                .copied()
                .filter(|port| port.front_port_id == *front_port_id && port.track == track)
                .collect::<Vec<_>>();
            if branches
                .iter()
                .any(|port| port.validate_value(&input.bytes).is_err())
            {
                return Err(format!(
                    "external Fore input '{}' violates its sealed value contract",
                    front_port_id.as_str()
                ));
            }
            entries.push(SingleInput {
                bytes: &input.bytes,
                targets: branches
                    .iter()
                    .map(|port| (port.endpoint, port.cord))
                    .collect(),
            });
        }
        Ok(Self::Single(entries))
    }

    pub(super) fn input_items(&self) -> u16 {
        match self {
            Self::Single(_) => 1,
            Self::Sequential(feeder) => feeder.input_items(),
            Self::Live(feeder) => feeder.input_items(),
        }
    }

    pub(super) fn start(&mut self, scheduler: &mut InstalledScheduler) -> Result<(), String> {
        if let Self::Live(feeder) = self {
            feeder.start(scheduler)?;
            if let Some(peer) = &mut feeder.peer {
                peer.start(scheduler)?;
            }
            return Ok(());
        }
        let Self::Single(entries) = self else {
            return Ok(());
        };
        for entry in entries {
            match scheduler
                .admit_remote_input_fanout(&entry.targets, 0, entry.bytes)
                .map_err(|error| format!("admit external Fore input: {error:?}"))?
            {
                RemoteIngressOutcome::Accepted { sequence: 0 } => {}
                outcome => {
                    return Err(format!(
                        "external Fore input was not admitted exactly: {outcome:?}"
                    ))
                }
            }
            for &(endpoint, cord) in &entry.targets {
                scheduler
                    .close_remote_input(endpoint, cord)
                    .map_err(|error| format!("close external Fore input: {error:?}"))?;
            }
        }
        Ok(())
    }

    pub(super) fn feed_next(&mut self, scheduler: &mut InstalledScheduler) -> Result<(), String> {
        match self {
            Self::Sequential(feeder) => feeder.feed_next(scheduler)?,
            Self::Live(feeder) => {
                feeder.feed_next(scheduler)?;
                if let Some(peer) = &mut feeder.peer {
                    peer.feed_next(scheduler)?;
                }
            }
            Self::Single(_) => {}
        }
        Ok(())
    }

    pub(super) fn activity_generation(&self) -> Option<u64> {
        match self {
            Self::Live(feeder) if !feeder.all_closed() => Some(feeder.queue.observed_generation()),
            _ => None,
        }
    }

    pub(super) fn wait_for_activity(&self, observed: u64) -> Result<bool, String> {
        let Self::Live(feeder) = self else {
            return Ok(false);
        };
        if feeder.all_closed() {
            return Ok(false);
        }
        feeder.waiting_queue()?.wait_if_empty(observed)?;
        Ok(true)
    }
}

pub(super) struct LiveForeFeeder {
    queue: BodyLiveForeQueue,
    peer: Option<Box<LiveForeFeeder>>,
    targets: Vec<(RemoteEndpointId, CordId)>,
    initial_targets: Vec<(RemoteEndpointId, CordId)>,
    initial_started: bool,
    closed: bool,
    full: bool,
}

impl LiveForeFeeder {
    fn prepare(planned: &[&LoweredForePort], queue: &BodyLiveForeQueue) -> Result<Self, String> {
        let Some(peer) = queue.peer() else {
            return Self::prepare_single(planned, queue);
        };
        let [a, b] = planned else {
            return Err("paired live Fore requires exactly two lowered inputs".into());
        };
        if a.front_port_id == b.front_port_id {
            return Err("paired live Fore requires distinct inputs".into());
        }
        let (first, second) = if a.front_port_id == queue.port().front_port_id {
            (*a, *b)
        } else {
            (*b, *a)
        };
        let mut feeder = Self::prepare_single(&[first], queue)?;
        feeder.peer = Some(Box::new(Self::prepare_single(&[second], peer)?));
        Ok(feeder)
    }

    fn prepare_single(
        planned: &[&LoweredForePort],
        queue: &BodyLiveForeQueue,
    ) -> Result<Self, String> {
        let expected = queue.port();
        let initial = queue.initial().map(|(port, _)| port);
        if planned.len() != 1 + usize::from(initial.is_some())
            || planned
                .iter()
                .filter(|port| port.front_port_id == expected.front_port_id)
                .count()
                != 1
            || planned.iter().any(|port| {
                let expected = initial
                    .filter(|initial| initial.front_port_id == port.front_port_id)
                    .unwrap_or(expected);
                port.direction != PortDirection::Input
                    || port.front_port_id != expected.front_port_id
                    || port.track != expected.track
                    || port.value_kind != expected.value_kind
                    || port.value_contract != expected.value_contract
                    || port.temporal != expected.temporal
                    || port.byte_capacity != expected.byte_capacity
                    || port.item_capacity != expected.item_capacity
                    || port.selected_line.is_some()
            })
        {
            return Err("live Fore queue differs from the sealed local input Flow".into());
        }
        Ok(Self {
            queue: queue.clone(),
            peer: None,
            targets: planned
                .iter()
                .filter(|port| port.front_port_id == expected.front_port_id)
                .map(|port| (port.endpoint, port.cord))
                .collect(),
            initial_targets: planned
                .iter()
                .filter(|port| {
                    initial.is_some_and(|initial| initial.front_port_id == port.front_port_id)
                })
                .map(|port| (port.endpoint, port.cord))
                .collect(),
            initial_started: false,
            closed: false,
            full: false,
        })
    }

    fn input_items(&self) -> u16 {
        self.peer
            .as_ref()
            .map_or(self.queue.maximum_items(), |peer| {
                self.queue.maximum_items().max(peer.queue.maximum_items())
            })
    }

    fn all_closed(&self) -> bool {
        self.closed && self.peer.as_ref().is_none_or(|peer| peer.closed)
    }

    fn waiting_queue(&self) -> Result<&BodyLiveForeQueue, String> {
        std::iter::once(self)
            .chain(self.peer.as_deref())
            .find(|feeder| !feeder.closed && !feeder.full)
            .map(|feeder| &feeder.queue)
            .ok_or_else(|| "live Fore input remained pressured without kernel progress".into())
    }

    fn start(&mut self, ingress: &mut impl ForeIngress) -> Result<(), String> {
        if self.initial_started {
            return Ok(());
        }
        if let Some((_, bytes)) = self.queue.initial() {
            match ingress.admit(&self.initial_targets, 0, bytes)? {
                RemoteIngressOutcome::Accepted { sequence: 0 } => {}
                outcome => {
                    return Err(format!(
                        "checkpoint initial Fore was not admitted exactly: {outcome:?}"
                    ))
                }
            }
            for &(endpoint, cord) in &self.initial_targets {
                ingress.close(endpoint, cord)?;
            }
        }
        self.initial_started = true;
        Ok(())
    }

    fn feed_next(&mut self, ingress: &mut impl ForeIngress) -> Result<(), String> {
        if self.closed {
            return Ok(());
        }
        let (outcome, should_close) = self.queue.with_front(|front, should_close| {
            let outcome = front
                .map(|(sequence, bytes)| ingress.admit(&self.targets, sequence, bytes))
                .transpose()?;
            Ok::<_, String>((outcome, should_close))
        })?;
        self.full = false;
        match outcome {
            Some(RemoteIngressOutcome::Accepted { sequence }) => {
                self.queue.acknowledge(sequence)?;
                if self.queue.initial().is_some()
                    && self.queue.port().temporal == PortTemporal::Value
                {
                    for &(endpoint, cord) in &self.targets {
                        ingress.close(endpoint, cord)?;
                    }
                    self.queue.mark_checkpoint_kernel_closed()?;
                    self.closed = true;
                }
            }
            Some(RemoteIngressOutcome::Full { sequence }) => {
                if self.queue.initial().is_some()
                    && self.queue.port().temporal == PortTemporal::Value
                {
                    return Err(format!(
                        "waiting checkpoint command ingress pressured at sequence {sequence}"
                    ));
                }
                let expected = self
                    .queue
                    .with_front(|front, _| front.map(|(next, _)| next));
                if expected != Some(sequence) {
                    return Err("live Fore pressure changed the pending sequence".into());
                }
                self.full = true;
            }
            None if should_close => {
                for &(endpoint, cord) in &self.targets {
                    ingress.close(endpoint, cord)?;
                }
                self.queue.mark_kernel_closed()?;
                self.closed = true;
            }
            None => {}
        }
        Ok(())
    }
}

#[cfg(test)]
pub(super) fn remote_sign_items(
    ports: &[LoweredForePort],
    input_items: u16,
) -> Result<u16, String> {
    remote_sign_items_with_current_capacity(ports, input_items, None)
}

/// Current output custody has a separately selected lifetime, not a queue size.
pub(super) fn remote_sign_items_with_current_capacity(
    ports: &[LoweredForePort],
    input_items: u16,
    current_output_capacity: Option<u16>,
) -> Result<u16, String> {
    ports.iter().try_fold(0_u16, |total, port| {
        let events = match port.direction {
            PortDirection::Input => port.item_capacity.max(input_items).checked_add(1),
            PortDirection::Output => {
                let lifetime = if port.temporal == conduit_core::PortTemporal::Current {
                    current_output_capacity.unwrap_or(input_items)
                } else {
                    input_items
                };
                port.item_capacity
                    .max(lifetime)
                    .checked_mul(3)
                    .and_then(|count| count.checked_add(1))
            }
        }
        .ok_or_else(|| "external Fore lifecycle Sign capacity overflow".to_string())?;
        total
            .checked_add(events)
            .ok_or_else(|| "external Fore lifecycle Sign capacity overflow".to_string())
    })
}

mod sequential;
pub(super) use sequential::SequentialForeFeeder;
mod ingress;
pub(super) use ingress::ForeIngress;
