//! Generic exact session preparation for remote Cords in an admitted std fragment.

pub mod member;
mod member_workspace;
mod tcp_member;
pub use member_workspace::{MemberCordEvent, MemberCordWorkspace, MemberCordWorkspaceLayout};
pub use tcp_member::{
    CommittedTcpMemberCord, MemberTcpDataTurn, PreparedTcpMemberCord, MEMBER_PROTECTED_TCP_BASE,
};
mod owned_layout;
pub use owned_layout::RemoteCordSessionLayout;

use conduit_core::{PlanFragment, PlannedConnection};
use conduit_kernel::{CordId, RemoteEndpointId};
use conduit_plan_lowering::lowering::{
    LoweredPlanFragment, LoweredRemoteEndpoint, RemoteCordDirection,
};
use conduit_wire::{
    encode_session_frame_into, SessionBinding, SessionMachine, SessionMessage, SessionRole,
    WireError,
};

const MAXIMUM_REMOTE_ENDPOINTS: usize = 16;

pub struct RemoteCordSession {
    pub endpoint: RemoteEndpointId,
    pub cord: CordId,
    pub direction: RemoteCordDirection,
    binding: SessionBinding,
    machine: SessionMachine,
}

impl RemoteCordSession {
    pub fn binding(&self) -> &SessionBinding {
        &self.binding
    }

    pub fn machine(&self) -> &SessionMachine {
        &self.machine
    }

    pub fn machine_mut(&mut self) -> &mut SessionMachine {
        &mut self.machine
    }

    /// Admit and encode with borrowed exact binding metadata and caller storage.
    /// Admission precedes encoding, as on the existing transport path. An
    /// encoding failure does not roll back the admitted session transition.
    pub fn encode_outbound(
        &mut self,
        message: SessionMessage<'_>,
        output: &mut [u8],
    ) -> Result<usize, WireError> {
        let frame = self.binding.frame(message);
        self.machine.admit_outbound(frame)?;
        encode_session_frame_into(
            frame,
            output,
            self.binding.limits.maximum_payload_bytes,
            self.binding.attachment.limits.maximum_frame_bytes,
        )
    }

    /// Encode this exact session's Hello without cloning its borrowed identities.
    pub fn encode_outbound_hello(&mut self, output: &mut [u8]) -> Result<usize, WireError> {
        let frame = self.binding.hello_frame();
        self.machine.admit_outbound(frame)?;
        encode_session_frame_into(
            frame,
            output,
            self.binding.limits.maximum_payload_bytes,
            self.binding.attachment.limits.maximum_frame_bytes,
        )
    }
}

pub struct RemoteCordSessions {
    sessions: Vec<RemoteCordSession>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RemoteCordActivationFailure {
    DirectionMismatch,
    BindingMismatch,
    Wire(WireError),
    DidNotActivate,
}

pub fn activate_in_process(
    source: &mut RemoteCordSession,
    sink: &mut RemoteCordSession,
) -> Result<(), RemoteCordActivationFailure> {
    if source.direction != RemoteCordDirection::Egress
        || sink.direction != RemoteCordDirection::Ingress
    {
        return Err(RemoteCordActivationFailure::DirectionMismatch);
    }
    if source.binding != sink.binding {
        return Err(RemoteCordActivationFailure::BindingMismatch);
    }
    let hello = source.binding.hello_frame();
    source
        .machine
        .admit_outbound(hello)
        .map_err(RemoteCordActivationFailure::Wire)?;
    sink.machine
        .admit_inbound(hello)
        .map_err(RemoteCordActivationFailure::Wire)?;
    sink.machine
        .admit_outbound(hello)
        .map_err(RemoteCordActivationFailure::Wire)?;
    source
        .machine
        .admit_inbound(hello)
        .map_err(RemoteCordActivationFailure::Wire)?;
    let ready = source.binding.frame(SessionMessage::Ready);
    source
        .machine
        .admit_outbound(ready)
        .map_err(RemoteCordActivationFailure::Wire)?;
    sink.machine
        .admit_inbound(ready)
        .map_err(RemoteCordActivationFailure::Wire)?;
    sink.machine
        .admit_outbound(ready)
        .map_err(RemoteCordActivationFailure::Wire)?;
    source
        .machine
        .admit_inbound(ready)
        .map_err(RemoteCordActivationFailure::Wire)?;
    if !source.machine.is_active() || !sink.machine.is_active() {
        return Err(RemoteCordActivationFailure::DidNotActivate);
    }
    Ok(())
}

impl RemoteCordSessions {
    pub fn prepare(fragment: &PlanFragment, lowered: &LoweredPlanFragment) -> Result<Self, String> {
        let layout = Self::owned_layout(fragment, lowered)?;
        let mut sessions = Vec::with_capacity(layout.endpoints);
        for remote in &lowered.remote_endpoints {
            sessions.push(prepare_session(fragment, remote)?);
        }
        Ok(Self { sessions })
    }

    pub fn len(&self) -> usize {
        self.sessions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sessions.is_empty()
    }

    pub fn get(&self, endpoint: RemoteEndpointId) -> Option<&RemoteCordSession> {
        self.sessions
            .iter()
            .find(|session| session.endpoint == endpoint)
    }

    pub fn get_mut(&mut self, endpoint: RemoteEndpointId) -> Option<&mut RemoteCordSession> {
        self.sessions
            .iter_mut()
            .find(|session| session.endpoint == endpoint)
    }

    pub fn iter(&self) -> impl Iterator<Item = &RemoteCordSession> {
        self.sessions.iter()
    }
}

fn prepare_session(
    fragment: &PlanFragment,
    remote: &LoweredRemoteEndpoint,
) -> Result<RemoteCordSession, String> {
    let (connection, role) = session_connection(fragment, remote)?;
    let binding = SessionBinding::from_planned_connection_with_line(
        fragment.plan_id.clone(),
        remote.source_fragment_id.clone(),
        remote.sink_fragment_id.clone(),
        connection,
        &remote.line,
    )
    .map_err(|error| format!("prepare remote Cord binding: {error:?}"))?;
    let machine = SessionMachine::new(binding.clone(), role)
        .map_err(|error| format!("prepare remote Cord session: {error:?}"))?;
    Ok(RemoteCordSession {
        endpoint: remote.endpoint,
        cord: remote.cord,
        direction: remote.direction,
        binding,
        machine,
    })
}

fn session_connection<'a>(
    fragment: &'a PlanFragment,
    remote: &LoweredRemoteEndpoint,
) -> Result<(&'a PlannedConnection, SessionRole), &'static str> {
    let (local_fragment, local_endpoint, role) = match remote.direction {
        RemoteCordDirection::Egress => (
            &remote.source_fragment_id,
            &remote.line.binding.source,
            SessionRole::Source,
        ),
        RemoteCordDirection::Ingress => (
            &remote.sink_fragment_id,
            &remote.line.binding.sink,
            SessionRole::Sink,
        ),
    };
    if local_fragment != &fragment.fragment_id
        || local_endpoint.host_id != fragment.host_id
        || local_endpoint.boot_id != fragment.boot_id
    {
        return Err("planned remote Cord does not belong to this fragment Host/Boot");
    }
    let connection = exact_connection(fragment, remote)?;
    if !connection.permits_line(&remote.line) {
        return Err("lowered remote endpoint Line is outside the sealed Cord");
    }
    Ok((connection, role))
}

fn exact_connection<'a>(
    fragment: &'a PlanFragment,
    remote: &LoweredRemoteEndpoint,
) -> Result<&'a PlannedConnection, &'static str> {
    let mut matches = fragment
        .connections
        .iter()
        .filter(|connection| connection.connection_id == remote.connection_id);
    let Some(connection) = matches.next() else {
        return Err("lowered remote endpoint names no fragment connection");
    };
    if matches.next().is_some() {
        return Err("lowered remote endpoint connection identity is ambiguous");
    }
    Ok(connection)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opposite_fragments_prepare_the_same_exact_session_binding() {
        let exact = conduit_signal_conformance::exact_distributed_signal_plan().unwrap();
        let source_fragment = exact
            .plan
            .fragments
            .iter()
            .find(|fragment| fragment.host_id == exact.source_advertisement.host_id)
            .unwrap();
        let sink_fragment = exact
            .plan
            .fragments
            .iter()
            .find(|fragment| fragment.host_id == exact.sink_advertisement.host_id)
            .unwrap();
        let source_lowered =
            conduit_plan_lowering::lowering::lower_plan_fragment(source_fragment).unwrap();
        let sink_lowered =
            conduit_plan_lowering::lowering::lower_plan_fragment(sink_fragment).unwrap();
        let mut stale_source = source_fragment.clone();
        stale_source.boot_id = conduit_core::BootId::from("stale-source-boot");
        assert!(RemoteCordSessions::prepare(&stale_source, &source_lowered).is_err());
        assert!(RemoteCordSessions::prepare(source_fragment, &sink_lowered).is_err());

        let mut source = RemoteCordSessions::prepare(source_fragment, &source_lowered).unwrap();
        let mut sink = RemoteCordSessions::prepare(sink_fragment, &sink_lowered).unwrap();
        assert_eq!(source.len(), 1);
        assert_eq!(sink.len(), 1);
        assert_eq!(
            source.iter().next().unwrap().binding(),
            sink.iter().next().unwrap().binding()
        );
        assert_eq!(
            source.iter().next().unwrap().direction,
            RemoteCordDirection::Egress
        );
        assert_eq!(
            sink.iter().next().unwrap().direction,
            RemoteCordDirection::Ingress
        );
        activate_in_process(
            source.get_mut(RemoteEndpointId(0)).unwrap(),
            sink.get_mut(RemoteEndpointId(0)).unwrap(),
        )
        .unwrap();
        assert!(source.iter().next().unwrap().machine().is_active());
        assert!(sink.iter().next().unwrap().machine().is_active());
        let mut malformed = source
            .iter()
            .next()
            .unwrap()
            .binding()
            .frame(SessionMessage::Ready);
        malformed.identity.protocol_version = malformed.identity.protocol_version.saturating_add(1);
        assert_eq!(
            sink.get_mut(RemoteEndpointId(0))
                .unwrap()
                .machine_mut()
                .admit_inbound(malformed),
            Err(WireError::WrongProtocolVersion)
        );
    }
}

#[cfg(test)]
#[path = "remote_cord_sessions/codec_tests.rs"]
mod codec_tests;
