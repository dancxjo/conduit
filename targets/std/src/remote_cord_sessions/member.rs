//! Bind one selected member Cord to its two prepared executions before IO.
use conduit_body::PreparedBodyFragment;
use conduit_core::{bind_active_play, ActivePlayIdentity, ConnectionId, LineSecurity};
use conduit_kernel::RemoteEndpointId;
use conduit_plan_lowering::lowering::RemoteCordDirection;
use conduit_protected_line::{
    EndpointBinding, ProtectedLineError, ProtectedSession, Role,
    SessionBinding as ProtectedBinding, SessionDisposition,
};
use conduit_wire::{decode_session_frame, SessionBinding, SessionFrame, SessionMessage, WireError};

use super::RemoteCordSession;
use crate::AdmittedRemoteFragment;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

#[derive(Debug, PartialEq, Eq)]
pub enum MemberCordRefusal {
    Preparation,
    Channel,
    Wire(WireError),
    Transport(ProtectedLineError),
}

/// Exact channel preparation. The caller supplies current authenticated
/// preparation evidence and the actual selected transport's binding.
pub struct PreparedMemberCord {
    wire: SessionBinding,
    protected: ProtectedBinding,
    source_play: ActivePlayIdentity,
    sink_play: ActivePlayIdentity,
}

impl PreparedMemberCord {
    pub fn prepare(
        source: (PreparedBodyFragment<'_>, &ActivePlayIdentity),
        sink: (PreparedBodyFragment<'_>, &ActivePlayIdentity),
        connection: &ConnectionId,
        transport_binding: String,
    ) -> Result<Self, MemberCordRefusal> {
        let (source_scope, source_play) = source;
        let (sink_scope, sink_play) = sink;
        if source_scope.play() != sink_scope.play()
            || source_scope.plot_plan().plan_id != sink_scope.plot_plan().plan_id
            || !matches_fragment_play(source_scope, source_play)
            || !matches_fragment_play(sink_scope, sink_play)
            || transport_binding.is_empty()
        {
            return Err(MemberCordRefusal::Preparation);
        }
        let source_fragment = source_scope.fragment();
        let sink_fragment = sink_scope.fragment();
        let connection = source_fragment
            .connections
            .iter()
            .find(|planned| &planned.connection_id == connection)
            .filter(|planned| sink_fragment.connections.contains(planned))
            .ok_or(MemberCordRefusal::Preparation)?;
        let line = connection
            .selected_line
            .as_ref()
            .filter(|line| line.contract.security == LineSecurity::AuthenticatedEncrypted)
            .ok_or(MemberCordRefusal::Preparation)?;
        if line.binding.source.host_id != source_fragment.host_id
            || line.binding.source.boot_id != source_fragment.boot_id
            || line.binding.sink.host_id != sink_fragment.host_id
            || line.binding.sink.boot_id != sink_fragment.boot_id
        {
            return Err(MemberCordRefusal::Preparation);
        }
        let wire = SessionBinding::from_planned_connection(
            source_fragment.plan_id.clone(),
            source_fragment.fragment_id.clone(),
            sink_fragment.fragment_id.clone(),
            connection,
        )
        .map_err(MemberCordRefusal::Wire)?;
        let mut hash = Sha256::new();
        hash.update(b"conduit.member-cord/v1");
        for value in [
            source_scope.play().active_play_id.as_str(),
            wire.source_fragment_id.as_str(),
            wire.sink_fragment_id.as_str(),
            source_play.active_play_id.as_str(),
            sink_play.active_play_id.as_str(),
            wire.connection_id.as_str(),
            wire.attachment.link_binding_id.as_str(),
        ] {
            hash.update((value.len() as u64).to_le_bytes());
            hash.update(value.as_bytes());
        }
        let mut candidate_binding = String::with_capacity(64);
        for byte in hash.finalize() {
            write!(&mut candidate_binding, "{byte:02x}").expect("formatting into String");
        }
        let protected = ProtectedBinding {
            initiator: EndpointBinding {
                host_id: wire.source.host_id.as_str().to_owned(),
                boot_id: wire.source.boot_id.as_str().to_owned(),
            },
            responder: EndpointBinding {
                host_id: wire.sink.host_id.as_str().to_owned(),
                boot_id: wire.sink.boot_id.as_str().to_owned(),
            },
            negotiation_id: source_scope.play().active_play_id.as_str().to_owned(),
            line_session_id: wire.attachment.line_id.as_str().to_owned(),
            candidate_binding,
            transport_binding,
        };
        Ok(Self {
            wire,
            protected,
            source_play: source_play.clone(),
            sink_play: sink_play.clone(),
        })
    }

    pub fn protected_binding(&self) -> &ProtectedBinding {
        &self.protected
    }

    pub fn admit(
        self,
        channel: ProtectedSession,
        local: &AdmittedRemoteFragment,
        endpoint: RemoteEndpointId,
    ) -> Result<ProtectedMemberCord, MemberCordRefusal> {
        let session = local
            .sessions()
            .get(endpoint)
            .ok_or(MemberCordRefusal::Preparation)?;
        self.admit_endpoint(channel, local.identity(), session)
    }

    fn admit_endpoint(
        self,
        channel: ProtectedSession,
        local_play: &ActivePlayIdentity,
        session: &RemoteCordSession,
    ) -> Result<ProtectedMemberCord, MemberCordRefusal> {
        let (expected_role, expected_play) = match session.direction {
            RemoteCordDirection::Egress => (Role::Initiator, &self.source_play),
            RemoteCordDirection::Ingress => (Role::Responder, &self.sink_play),
        };
        if local_play != expected_play || session.binding() != &self.wire {
            return Err(MemberCordRefusal::Preparation);
        }
        let evidence = channel.evidence();
        let required = self
            .wire
            .required_frame_capacity()
            .map_err(MemberCordRefusal::Wire)?;
        if evidence.binding != &self.protected
            || evidence.role != expected_role
            || evidence.disposition != SessionDisposition::Open
            || evidence.sent_frames != 0
            || evidence.received_frames != 0
            || (evidence.limits.maximum_payload_bytes as usize) < required
            || channel.maximum_frame_bytes()
                > self.wire.attachment.limits.maximum_frame_bytes as usize
        {
            return Err(MemberCordRefusal::Channel);
        }
        Ok(ProtectedMemberCord {
            local_play: local_play.clone(),
            endpoint: session.endpoint,
            binding: self.wire,
            channel,
        })
    }
}

fn matches_fragment_play(scope: PreparedBodyFragment<'_>, play: &ActivePlayIdentity) -> bool {
    let fragment = scope.fragment();
    &bind_active_play(
        &fragment.plan_id,
        &fragment.host_id,
        &fragment.boot_id,
        play.play_sequence,
    ) == play
}

/// Owns the channel for one endpoint already prepared by the fragment kernel.
/// The original fragment remains responsible for every Cord state transition.
pub struct ProtectedMemberCord {
    local_play: ActivePlayIdentity,
    endpoint: RemoteEndpointId,
    binding: SessionBinding,
    channel: ProtectedSession,
}

impl ProtectedMemberCord {
    pub fn seal(
        &mut self,
        local: &AdmittedRemoteFragment,
        bytes: &[u8],
        output: &mut [u8],
    ) -> Result<usize, MemberCordRefusal> {
        self.check_play(local.identity())?;
        self.check_frame(bytes)?;
        self.channel
            .seal(bytes, output)
            .map_err(MemberCordRefusal::Transport)
    }

    pub fn open<'a>(
        &mut self,
        local: &AdmittedRemoteFragment,
        bytes: &[u8],
        scratch: &'a mut [u8],
    ) -> Result<SessionFrame<'a>, MemberCordRefusal> {
        self.check_play(local.identity())?;
        self.open_frame(bytes, scratch)
    }

    pub fn endpoint(&self) -> RemoteEndpointId {
        self.endpoint
    }

    fn check_play(&self, local_play: &ActivePlayIdentity) -> Result<(), MemberCordRefusal> {
        if local_play != &self.local_play {
            return Err(MemberCordRefusal::Preparation);
        }
        Ok(())
    }

    fn open_frame<'a>(
        &mut self,
        bytes: &[u8],
        scratch: &'a mut [u8],
    ) -> Result<SessionFrame<'a>, MemberCordRefusal> {
        let length = self
            .channel
            .open(bytes, scratch)
            .map_err(MemberCordRefusal::Transport)?;
        self.check_frame(&scratch[..length])
            .inspect_err(|_| self.channel.close())
    }

    fn check_frame<'a>(&self, bytes: &'a [u8]) -> Result<SessionFrame<'a>, MemberCordRefusal> {
        let frame = decode_session_frame(
            bytes,
            self.binding.limits.maximum_payload_bytes,
            self.binding.attachment.limits.maximum_frame_bytes,
        )
        .map_err(MemberCordRefusal::Wire)?;
        if frame.identity != self.binding.identity()
            || matches!(frame.message, SessionMessage::Hello(_))
                && frame.message != self.binding.hello_frame().message
        {
            return Err(MemberCordRefusal::Wire(WireError::InvalidSession));
        }
        Ok(frame)
    }
}

#[cfg(test)]
#[path = "member_tests.rs"]
mod tests;
