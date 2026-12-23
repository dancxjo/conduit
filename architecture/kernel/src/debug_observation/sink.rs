use crate::{
    KernelEvent, KernelEventKind, NodeId, PortId, RemoteLifecycleIdentity, RequestId, SignError,
    SignSink,
};

use super::{
    DebugBreakpoint, DebugControlRefusal, DebugEventKind, DebugExecutionIdentity, DebugNodeBinding,
    DebugObservationBuffer, DebugObservationInput, DebugObservationRefusal, DebugRuntimeControl,
    DebugRuntimeEvent, DebugSubject, DEBUG_CONTROL_SCHEMA_VERSION,
};

/// Narrow lifecycle control for an optional debugger projection.
///
/// Implementations must not expose or mutate the mandatory Sign path.
pub trait DebugObserverControl {
    type History;

    fn attach_debug_observer(
        &mut self,
        history: Self::History,
    ) -> Result<(), DebugObservationRefusal>;

    fn detach_debug_observer(&mut self) -> Result<Self::History, DebugObservationRefusal>;
}

pub struct ObservedSignSink<E, const NODES: usize, const PORTS: usize, const RECORDS: usize>
where
    E: SignSink,
{
    inner: E,
    execution: DebugExecutionIdentity,
    node_bindings: [DebugNodeBinding; NODES],
    port_type_identities: [[Option<u16>; PORTS]; NODES],
    observations: Option<DebugObservationBuffer<RECORDS>>,
    started: [bool; NODES],
    next_host_sequences: [Option<(u16, u64)>; NODES],
    invocation_sequences: [Option<u64>; NODES],
    latest_node_sequences: [Option<u64>; NODES],
    inputs_since_output: [[Option<u64>; PORTS]; NODES],
    output_started: [bool; NODES],
    latest_sent_sequences: [Option<(crate::CordId, u64)>; RECORDS],
}

impl<E, const NODES: usize, const PORTS: usize, const RECORDS: usize>
    ObservedSignSink<E, NODES, PORTS, RECORDS>
where
    E: SignSink,
{
    pub const fn detached(
        inner: E,
        execution: DebugExecutionIdentity,
        node_bindings: [DebugNodeBinding; NODES],
        port_type_identities: [[Option<u16>; PORTS]; NODES],
    ) -> Self {
        Self {
            inner,
            execution,
            node_bindings,
            port_type_identities,
            observations: None,
            started: [false; NODES],
            next_host_sequences: [None; NODES],
            invocation_sequences: [None; NODES],
            latest_node_sequences: [None; NODES],
            inputs_since_output: [[None; PORTS]; NODES],
            output_started: [false; NODES],
            latest_sent_sequences: [None; RECORDS],
        }
    }

    pub fn attach(
        &mut self,
        observations: DebugObservationBuffer<RECORDS>,
    ) -> Result<(), DebugObservationRefusal> {
        if self.observations.is_some() {
            return Err(DebugObservationRefusal::ObserverAlreadyAttached);
        }
        if observations.execution() != self.execution {
            return Err(DebugObservationRefusal::StaleExecution);
        }
        self.observations = Some(observations);
        Ok(())
    }

    pub fn detach(&mut self) -> Result<DebugObservationBuffer<RECORDS>, DebugObservationRefusal> {
        self.observations
            .take()
            .ok_or(DebugObservationRefusal::ObserverDetached)
    }

    pub fn observations(&self) -> Option<&DebugObservationBuffer<RECORDS>> {
        self.observations.as_ref()
    }

    pub const fn inner(&self) -> &E {
        &self.inner
    }

    fn project(&mut self, event: DebugRuntimeEvent<'_>) {
        let node = usize::from(event.node.0);
        let Some(binding) = self.node_bindings.get(node).copied() else {
            return;
        };
        if event.kind == DebugEventKind::GearStarted {
            if self.started[node] {
                return;
            }
            self.started[node] = true;
        }
        let host_sequence = if let Some((_, next)) = self
            .next_host_sequences
            .iter_mut()
            .flatten()
            .find(|(host, _)| *host == binding.host)
        {
            let sequence = *next;
            *next = next.saturating_add(1);
            sequence
        } else {
            let Some(slot) = self
                .next_host_sequences
                .iter_mut()
                .find(|slot| slot.is_none())
            else {
                return;
            };
            *slot = Some((binding.host, 1));
            0
        };
        let related_subject = event.port.map(|port| match event.kind {
            DebugEventKind::ValueSent => DebugSubject::OutputPort {
                gear: event.node,
                port,
            },
            _ => DebugSubject::Port {
                gear: event.node,
                port,
            },
        });
        let subject = event.cord.map_or_else(
            || related_subject.unwrap_or(DebugSubject::Gear(event.node)),
            DebugSubject::Cord,
        );
        let type_identity = event.type_identity.or_else(|| {
            event.port.and_then(|port| {
                self.port_type_identities
                    .get(node)
                    .and_then(|types| types.get(usize::from(port.0)))
                    .copied()
                    .flatten()
            })
        });
        let causal_parent_sequence = match event.kind {
            DebugEventKind::ValueReceived => event.cord.and_then(|cord| {
                self.latest_sent_sequences
                    .iter()
                    .flatten()
                    .find(|(known, _)| *known == cord)
                    .map(|(_, sequence)| *sequence)
            }),
            DebugEventKind::ValueSent => self.inputs_since_output[node]
                .iter()
                .flatten()
                .copied()
                .max()
                .or(self.latest_node_sequences[node]),
            DebugEventKind::GearCompleted | DebugEventKind::Fault => {
                self.latest_node_sequences[node]
            }
            DebugEventKind::GearStarted
            | DebugEventKind::ValueCoalesced
            | DebugEventKind::Unsupported(_) => None,
        };
        let mut additional_parent_sequences = [None; super::MAX_DEBUG_ADDITIONAL_PARENTS];
        if event.kind == DebugEventKind::ValueSent {
            for (slot, sequence) in additional_parent_sequences.iter_mut().zip(
                self.inputs_since_output[node]
                    .iter()
                    .flatten()
                    .copied()
                    .filter(|sequence| Some(*sequence) != causal_parent_sequence),
            ) {
                *slot = Some(sequence);
            }
        }
        let invocation_sequence = self.invocation_sequences[node];
        if let Some(observations) = &mut self.observations {
            if let Ok(record) = observations.admit(DebugObservationInput {
                execution: self.execution,
                host_sequence,
                host: binding.host,
                plot: binding.plot,
                subject,
                related_subject,
                kind: event.kind,
                type_identity,
                value: event.value,
                fault_code: event.fault_code,
                causal_parent_sequence,
                additional_parent_sequences,
                invocation_sequence,
            }) {
                if event.kind == DebugEventKind::GearStarted {
                    self.invocation_sequences[node] = Some(record.sequence);
                }
                if event.kind == DebugEventKind::ValueReceived {
                    if self.output_started[node] {
                        self.inputs_since_output[node].fill(None);
                        self.output_started[node] = false;
                    }
                    if let Some(slot) = event.port.and_then(|port| {
                        self.inputs_since_output[node].get_mut(usize::from(port.0))
                    }) {
                        *slot = Some(record.sequence);
                    }
                }
                if event.kind != DebugEventKind::ValueCoalesced {
                    self.latest_node_sequences[node] = Some(record.sequence);
                }
                if event.kind == DebugEventKind::ValueSent {
                    self.output_started[node] = true;
                    if let Some(cord) = event.cord {
                        if let Some((_, sequence)) = self
                            .latest_sent_sequences
                            .iter_mut()
                            .flatten()
                            .find(|(known, _)| *known == cord)
                        {
                            *sequence = record.sequence;
                        } else if let Some(slot) = self
                            .latest_sent_sequences
                            .iter_mut()
                            .find(|slot| slot.is_none())
                        {
                            *slot = Some((cord, record.sequence));
                        }
                    }
                }
            }
        }
    }
}

impl<E, const NODES: usize, const PORTS: usize, const RECORDS: usize> DebugRuntimeControl
    for ObservedSignSink<E, NODES, PORTS, RECORDS>
where
    E: SignSink,
{
    fn validate_breakpoint(
        &self,
        breakpoint: DebugBreakpoint,
    ) -> Result<NodeId, DebugControlRefusal> {
        if breakpoint.schema_version != DEBUG_CONTROL_SCHEMA_VERSION {
            return Err(DebugControlRefusal::UnsupportedSchemaVersion);
        }
        if breakpoint.execution != self.execution {
            return Err(DebugControlRefusal::StaleExecution);
        }
        let DebugSubject::Gear(node) = breakpoint.subject else {
            return Err(DebugControlRefusal::UnsupportedBreakpoint);
        };
        if usize::from(node.0) >= NODES {
            return Err(DebugControlRefusal::UnknownSubject);
        }
        let first_host = self.node_bindings.first().map(|binding| binding.host);
        if self
            .node_bindings
            .iter()
            .any(|binding| Some(binding.host) != first_host)
        {
            return Err(DebugControlRefusal::DistributedSuspensionUnsupported);
        }
        Ok(node)
    }
}

impl<E, const NODES: usize, const PORTS: usize, const RECORDS: usize> SignSink
    for ObservedSignSink<E, NODES, PORTS, RECORDS>
where
    E: SignSink,
{
    fn item_capacity(&self) -> u16 {
        self.inner.item_capacity()
    }

    fn byte_capacity(&self) -> u32 {
        self.inner.byte_capacity()
    }

    fn len(&self) -> u16 {
        self.inner.len()
    }

    fn used_bytes(&self) -> u32 {
        self.inner.used_bytes()
    }

    fn record(
        &mut self,
        node: NodeId,
        port: Option<PortId>,
        request: Option<RequestId>,
        kind: KernelEventKind,
    ) -> Result<KernelEvent, SignError> {
        self.inner.record(node, port, request, kind)
    }

    fn routed_value_limit(&self) -> Option<u32> {
        self.inner.routed_value_limit()
    }
    fn record_routed(
        &mut self,
        node: NodeId,
        port: PortId,
        cord: crate::CordId,
        track: crate::scheduler::AssignedConnectionTrack,
        bytes: Option<&[u8]>,
    ) -> Result<KernelEvent, SignError> {
        self.inner.record_routed(node, port, cord, track, bytes)
    }

    fn record_remote(
        &mut self,
        node: NodeId,
        port: PortId,
        kind: KernelEventKind,
        remote: RemoteLifecycleIdentity,
    ) -> Result<KernelEvent, SignError> {
        self.inner.record_remote(node, port, kind, remote)
    }

    fn ensure_remote_capacity(&self, additional: u16) -> Result<(), SignError> {
        self.inner.ensure_remote_capacity(additional)
    }

    fn requires_canonical_debug_values(&self) -> bool {
        self.observations.is_some() || self.inner.requires_canonical_debug_values()
    }
    fn observe_debug(&mut self, event: DebugRuntimeEvent<'_>) {
        self.project(event)
    }
}

impl<E, const NODES: usize, const PORTS: usize, const RECORDS: usize> DebugObserverControl
    for ObservedSignSink<E, NODES, PORTS, RECORDS>
where
    E: SignSink,
{
    type History = DebugObservationBuffer<RECORDS>;

    fn attach_debug_observer(
        &mut self,
        history: Self::History,
    ) -> Result<(), DebugObservationRefusal> {
        self.attach(history)
    }

    fn detach_debug_observer(&mut self) -> Result<Self::History, DebugObservationRefusal> {
        self.detach()
    }
}
