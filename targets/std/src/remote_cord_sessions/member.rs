//! Bind one selected member Cord to its two prepared executions before IO.
use conduit_body::PreparedBodyFragment;
use conduit_core::{
    ActivePlayIdentity, ConnectionId, HostAdvertisement, LineSecurity, OfferGeneration,
};
use conduit_kernel::RemoteEndpointId;
use conduit_plan_lowering::lowering::RemoteCordDirection;
use conduit_protected_line::{
    establish_protected_session, CarrierFailure, EndpointBinding, ProtectedFrameCarrier,
    ProtectedLineError, ProtectedSession, ProtectedSessionPolicy, RelayCandidateDescriptor,
    RelayCandidateError, RelayEndpointRole, Role, SessionBinding as ProtectedBinding,
    SessionDisposition, SessionEvidence, SessionLimits,
};
use conduit_wire::{
    decode_session_frame, encode_session_frame_into, SessionBinding, SessionFrame, SessionMessage,
    WireError,
};

use super::MemberCordWorkspaceLayout;
use super::RemoteCordSession;
use crate::AdmittedRemoteFragment;
use sha2::{Digest, Sha256};
use std::fmt::Write as _;

#[path = "member_receipts.rs"]
mod receipts;

#[derive(Debug, PartialEq, Eq)]
pub enum MemberCordRefusal {
    Preparation,
    DeliveryEvidence,
    Channel,
    Workspace,
    Carrier(CarrierFailure),
    Relay(RelayCandidateError),
    Wire(WireError),
    Kernel(String),
    Transport(ProtectedLineError),
}

/// Exact channel preparation. The caller supplies current authenticated
/// preparation evidence and the actual selected transport's binding.
pub struct PreparedMemberCord {
    wire: SessionBinding,
    protected: ProtectedBinding,
    source_play: ActivePlayIdentity,
    sink_play: ActivePlayIdentity,
    source_offer: OfferGeneration,
    sink_offer: OfferGeneration,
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
            source_offer: source_fragment.offer_generation,
            sink_offer: sink_fragment.offer_generation,
        })
    }

    pub(crate) fn attachment(&self) -> &conduit_wire::LineAttachment {
        &self.wire.attachment
    }

    pub fn protected_binding(&self) -> &ProtectedBinding {
        &self.protected
    }

    /// Check the selected relay attachment before allocating its
    /// workspace or attempting a connection. The descriptor's protected
    /// transcript must name the exact prepared Body/Cord and both Plays.
    pub fn validate_relay_candidate(
        &self,
        current: &HostAdvertisement,
        candidate: &RelayCandidateDescriptor,
        now_millis: u64,
    ) -> Result<Role, MemberCordRefusal> {
        candidate
            .validate(now_millis)
            .map_err(MemberCordRefusal::Relay)?;
        let role = self.current_role(current)?;
        let relay_role = match role {
            Role::Initiator => RelayEndpointRole::First,
            Role::Responder => RelayEndpointRole::Second,
        };
        if candidate.identity.session_binding != self.protected
            || candidate.identity.role != relay_role
            || candidate.bounds.maximum_attempts != 1
        {
            return Err(MemberCordRefusal::Relay(
                RelayCandidateError::BindingMismatch,
            ));
        }
        self.workspace_layout(candidate.bounds.protected_session.traffic)?;
        if candidate.bounds.maximum_protected_frame_bytes
            > self.wire.attachment.limits.maximum_frame_bytes
        {
            return Err(MemberCordRefusal::Relay(RelayCandidateError::InvalidBounds));
        }
        Ok(role)
    }

    pub fn workspace_layout(
        &self,
        limits: SessionLimits,
    ) -> Result<MemberCordWorkspaceLayout, MemberCordRefusal> {
        let frame_bytes = limits
            .maximum_frame_bytes()
            .map_err(MemberCordRefusal::Transport)?;
        let plaintext_bytes = limits.maximum_payload_bytes as usize;
        let required = self
            .wire
            .required_frame_capacity()
            .map_err(MemberCordRefusal::Wire)?;
        if plaintext_bytes < required
            || frame_bytes > self.wire.attachment.limits.maximum_frame_bytes as usize
        {
            return Err(MemberCordRefusal::Channel);
        }
        Ok(MemberCordWorkspaceLayout {
            plaintext_bytes,
            frame_bytes,
        })
    }

    pub(super) fn current_role(
        &self,
        current: &HostAdvertisement,
    ) -> Result<Role, MemberCordRefusal> {
        [
            (Role::Initiator, &self.source_play, self.source_offer),
            (Role::Responder, &self.sink_play, self.sink_offer),
        ]
        .into_iter()
        .find_map(|(role, play, offer)| {
            (play.host_id == current.host_id
                && play.boot_id == current.boot_id
                && offer == current.offer_generation)
                .then_some(role)
        })
        .ok_or(MemberCordRefusal::Preparation)
    }

    /// Establish the protected channel on the already selected carrier before
    /// Started. The original runtime and its endpoint must exist before any
    /// handshake frame can use the carrier.
    pub fn establish_on_carrier(
        self,
        local: &AdmittedRemoteFragment,
        endpoint: RemoteEndpointId,
        carrier: &mut impl ProtectedFrameCarrier,
        policy: ProtectedSessionPolicy,
        preshared_key: [u8; 32],
        ephemeral_private_key: [u8; 32],
    ) -> Result<ProtectedMemberCord, MemberCordRefusal> {
        let session = local
            .sessions()
            .get(endpoint)
            .ok_or(MemberCordRefusal::Preparation)?;
        let role = self.endpoint_role(local.identity(), session)?;
        self.workspace_layout(policy.traffic)?;
        let channel = establish_protected_session(
            carrier,
            role,
            &self.protected,
            policy,
            preshared_key,
            ephemeral_private_key,
        )
        .map_err(MemberCordRefusal::Transport)?;
        self.admit_endpoint(channel, local.identity(), session)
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
        let expected_role = self.endpoint_role(local_play, session)?;
        let evidence = channel.evidence();
        self.workspace_layout(evidence.limits)?;
        if evidence.binding != &self.protected
            || evidence.role != expected_role
            || evidence.disposition != SessionDisposition::Open
            || evidence.sent_frames != 0
            || evidence.received_frames != 0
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

    fn endpoint_role(
        &self,
        local_play: &ActivePlayIdentity,
        session: &RemoteCordSession,
    ) -> Result<Role, MemberCordRefusal> {
        let (role, expected_play) = match session.direction {
            RemoteCordDirection::Egress => (Role::Initiator, &self.source_play),
            RemoteCordDirection::Ingress => (Role::Responder, &self.sink_play),
        };
        if local_play != expected_play || session.binding() != &self.wire {
            return Err(MemberCordRefusal::Preparation);
        }
        Ok(role)
    }
}

fn matches_fragment_play(scope: PreparedBodyFragment<'_>, play: &ActivePlayIdentity) -> bool {
    let fragment = scope.fragment();
    play.plan_id == fragment.plan_id
        && play.host_id == fragment.host_id
        && play.boot_id == fragment.boot_id
        && play.has_canonical_id()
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
    pub(super) fn channel_evidence(&self) -> SessionEvidence<'_> {
        self.channel.evidence()
    }

    pub(super) fn close_channel(&mut self) {
        self.channel.close();
    }

    pub(super) fn require_local_play(
        &self,
        local: &AdmittedRemoteFragment,
    ) -> Result<(), MemberCordRefusal> {
        self.check_play(local.identity())
    }
    /// Encode and admit using the original installed Cord state machine.
    /// The caller provides admitted plaintext and carrier buffers up front.
    pub fn send(
        &mut self,
        local: &mut AdmittedRemoteFragment,
        message: SessionMessage<'_>,
        plaintext: &mut [u8],
        output: &mut [u8],
    ) -> Result<usize, MemberCordRefusal> {
        self.check_play(local.identity())?;
        let session = local
            .sessions_mut()
            .get_mut(self.endpoint)
            .ok_or(MemberCordRefusal::Preparation)?;
        self.send_on(session, Some(message), plaintext, output)
    }

    pub fn send_hello(
        &mut self,
        local: &mut AdmittedRemoteFragment,
        plaintext: &mut [u8],
        output: &mut [u8],
    ) -> Result<usize, MemberCordRefusal> {
        self.check_play(local.identity())?;
        let session = local
            .sessions_mut()
            .get_mut(self.endpoint)
            .ok_or(MemberCordRefusal::Preparation)?;
        self.send_on(session, None, plaintext, output)
    }

    pub(super) fn send_on(
        &mut self,
        session: &mut RemoteCordSession,
        message: Option<SessionMessage<'_>>,
        plaintext: &mut [u8],
        output: &mut [u8],
    ) -> Result<usize, MemberCordRefusal> {
        self.check_endpoint(session)?;
        if output.len() < self.channel.maximum_frame_bytes() {
            return Err(MemberCordRefusal::Transport(
                ProtectedLineError::OutputTooSmall,
            ));
        }
        let frame = match message {
            Some(message) => session.binding.frame(message),
            None => session.binding.hello_frame(),
        };
        let length = encode_session_frame_into(
            frame,
            plaintext,
            session.binding.limits.maximum_payload_bytes,
            self.channel.limits().maximum_payload_bytes,
        )
        .map_err(MemberCordRefusal::Wire)?;
        session
            .machine
            .admit_outbound(frame)
            .map_err(MemberCordRefusal::Wire)?;
        self.channel
            .seal(&plaintext[..length], output)
            .map_err(|error| {
                self.channel.close();
                MemberCordRefusal::Transport(error)
            })
    }

    /// Authenticate and admit one frame to the installed Cord. The caller
    /// must still apply the resulting message to its kernel or control path.
    pub fn receive<'a>(
        &mut self,
        local: &mut AdmittedRemoteFragment,
        bytes: &[u8],
        scratch: &'a mut [u8],
    ) -> Result<SessionFrame<'a>, MemberCordRefusal> {
        self.check_play(local.identity())?;
        let session = local
            .sessions_mut()
            .get_mut(self.endpoint)
            .ok_or(MemberCordRefusal::Preparation)?;
        self.receive_on(session, bytes, scratch)
    }

    fn receive_on<'a>(
        &mut self,
        session: &mut RemoteCordSession,
        bytes: &[u8],
        scratch: &'a mut [u8],
    ) -> Result<SessionFrame<'a>, MemberCordRefusal> {
        self.check_endpoint(session)?;
        let length = self
            .channel
            .open(bytes, scratch)
            .map_err(MemberCordRefusal::Transport)?;
        let result = decode_session_frame(
            &scratch[..length],
            session.binding.limits.maximum_payload_bytes,
            self.channel.limits().maximum_payload_bytes,
        )
        .and_then(|frame| {
            session.machine.admit_inbound(frame)?;
            Ok(frame)
        });
        result.map_err(|error| {
            self.channel.close();
            MemberCordRefusal::Wire(error)
        })
    }

    fn check_endpoint(&self, session: &RemoteCordSession) -> Result<(), MemberCordRefusal> {
        if session.endpoint != self.endpoint || session.binding() != &self.binding {
            return Err(MemberCordRefusal::Preparation);
        }
        Ok(())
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
}

#[cfg(test)]
#[path = "member_tests.rs"]
mod tests;
