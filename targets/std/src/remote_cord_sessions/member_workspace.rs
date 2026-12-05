//! Original-Host backing for one protected frame and its plaintext.
use super::member::{MemberCordRefusal, PreparedMemberCord, ProtectedMemberCord};
use crate::{kernel_preparation::ImageMemoryLease, AdmittedRemoteFragment, StdHost};
use conduit_kernel::scheduler::RemoteIngressOutcome;
use conduit_protected_line::{
    CarrierFailure, ProtectedFrameCarrier, ProtectedLineError, Role, SessionBinding,
    SessionDisposition, SessionLimits,
};
use conduit_wire::{
    SessionFrame, SessionMessage, SessionTerminalDisposition, SessionTransferCheckpoint,
};
use sha2::{Digest, Sha256};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MemberCordWorkspaceLayout {
    pub(super) plaintext_bytes: usize,
    pub(super) frame_bytes: usize,
}

impl MemberCordWorkspaceLayout {
    pub fn backing_bytes(self) -> usize {
        self.plaintext_bytes + self.frame_bytes
    }
}

pub struct MemberCordWorkspace {
    binding: [u8; 32],
    role: Role,
    limits: SessionLimits,
    plaintext: Vec<u8>,
    frame: Vec<u8>,
    // Keep the original IMAGE counter charged until both buffers are dropped.
    _lease: Option<ImageMemoryLease>,
}

impl StdHost {
    pub fn prepare_member_cord_workspace(
        &self,
        cord: &PreparedMemberCord,
        limits: SessionLimits,
    ) -> Result<MemberCordWorkspace, MemberCordRefusal> {
        let current = self.advertisement();
        let role = cord.current_role(current)?;
        let layout = cord.workspace_layout(limits)?;
        let lease = if self.kernel_resources.has_image_bounds() {
            let bytes = layout.backing_bytes() + ImageMemoryLease::owned_backing_bytes();
            Some(
                self.kernel_resources
                    .fund_tick_preparation(bytes)
                    .map_err(|_| MemberCordRefusal::Workspace)?,
            )
        } else {
            None
        };
        MemberCordWorkspace::prepare(cord.protected_binding(), role, limits, layout, lease)
    }
}

impl MemberCordWorkspace {
    pub(super) fn prepare(
        binding: &SessionBinding,
        role: Role,
        limits: SessionLimits,
        layout: MemberCordWorkspaceLayout,
        lease: Option<ImageMemoryLease>,
    ) -> Result<Self, MemberCordRefusal> {
        let frame_buffer = |length| {
            let mut bytes = Vec::new();
            bytes
                .try_reserve_exact(length)
                .map_err(|_| MemberCordRefusal::Workspace)?;
            bytes.resize(length, 0);
            Ok(bytes)
        };
        Ok(Self {
            binding: binding_digest(binding),
            role,
            limits,
            plaintext: frame_buffer(layout.plaintext_bytes)?,
            frame: frame_buffer(layout.frame_bytes)?,
            _lease: lease,
        })
    }

    pub(super) fn verify(&self, cord: &ProtectedMemberCord) -> Result<(), MemberCordRefusal> {
        let evidence = cord.channel_evidence();
        if self.role != evidence.role
            || self.limits != evidence.limits
            || self.binding != binding_digest(evidence.binding)
            || evidence.disposition != SessionDisposition::Open
        {
            return Err(MemberCordRefusal::Workspace);
        }
        Ok(())
    }
}

/// One authenticated inbound frame after applying its exact kernel effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberCordEvent {
    Hello,
    Ready,
    Ingress(RemoteIngressOutcome),
    Pressure {
        sequence: u64,
    },
    Accepted {
        sequence: u64,
    },
    Delivered {
        sequence: u64,
    },
    InputClosed {
        final_sequence: u64,
    },
    InputAbnormal {
        final_sequence: u64,
    },
    Cancelled {
        code: u16,
    },
    Failed {
        code: u16,
    },
    Terminal {
        disposition: SessionTerminalDisposition,
        final_sequence: u64,
    },
}

impl ProtectedMemberCord {
    /// `None` sends the exact Hello. No implicit retry follows carrier failure.
    pub fn send_via(
        &mut self,
        local: &mut AdmittedRemoteFragment,
        workspace: &mut MemberCordWorkspace,
        carrier: &mut impl ProtectedFrameCarrier,
        message: Option<SessionMessage<'_>>,
    ) -> Result<(), MemberCordRefusal> {
        workspace.verify(self)?;
        let length = match message {
            Some(message) => self.send(
                local,
                message,
                &mut workspace.plaintext,
                &mut workspace.frame,
            )?,
            None => self.send_hello(local, &mut workspace.plaintext, &mut workspace.frame)?,
        };
        carrier
            .send_frame(&workspace.frame[..length])
            .map_err(|error| {
                self.close_channel();
                MemberCordRefusal::Carrier(error)
            })
    }

    /// Offer one retained kernel value without allocating or copying it into
    /// a second owner. The wire machine admits the exact offer before sending.
    pub fn send_next_via(
        &mut self,
        local: &mut AdmittedRemoteFragment,
        workspace: &mut MemberCordWorkspace,
        carrier: &mut impl ProtectedFrameCarrier,
    ) -> Result<bool, MemberCordRefusal> {
        workspace.verify(self)?;
        self.require_local_play(local)?;
        let session = local
            .sessions()
            .get(self.endpoint())
            .ok_or(MemberCordRefusal::Preparation)?;
        if !session.machine().is_active() {
            return Err(MemberCordRefusal::Preparation);
        }
        let checkpoint = session.machine().checkpoint();
        if checkpoint.input_closed || checkpoint.transfer != SessionTransferCheckpoint::None {
            return Ok(false);
        }
        let Some(offer) = local
            .runtime_mut()
            .borrow_egress_frame(self.endpoint())
            .map_err(MemberCordRefusal::Kernel)?
        else {
            return Ok(false);
        };
        let length = self.send_on(
            offer.session,
            Some(SessionMessage::Offered {
                sequence: offer.sequence,
                payload: offer.payload,
            }),
            &mut workspace.plaintext,
            &mut workspace.frame,
        )?;
        carrier
            .send_frame(&workspace.frame[..length])
            .map_err(|error| {
                self.close_channel();
                MemberCordRefusal::Carrier(error)
            })?;
        Ok(true)
    }

    /// Advance the installed kernel only after the original wire machine
    /// authenticates and admits this frame. Ingress acceptance remains
    /// distinct from delivery and no response is sent implicitly.
    pub fn receive_and_apply_via(
        &mut self,
        local: &mut AdmittedRemoteFragment,
        workspace: &mut MemberCordWorkspace,
        carrier: &mut impl ProtectedFrameCarrier,
        timeout_millis: u32,
    ) -> Result<MemberCordEvent, MemberCordRefusal> {
        let frame = self.receive_via(local, workspace, carrier, timeout_millis)?;
        local
            .runtime_mut()
            .apply_member_cord_frame(self.endpoint(), frame.message)
            .map_err(|error| {
                self.close_channel();
                MemberCordRefusal::Kernel(error)
            })
    }

    /// Receive into the originally admitted buffers. The carrier and
    /// installed Cord each preserve their distinct failure outcomes.
    pub fn receive_via<'a>(
        &mut self,
        local: &mut AdmittedRemoteFragment,
        workspace: &'a mut MemberCordWorkspace,
        carrier: &mut impl ProtectedFrameCarrier,
        timeout_millis: u32,
    ) -> Result<SessionFrame<'a>, MemberCordRefusal> {
        workspace.verify(self)?;
        self.require_local_play(local)?;
        let length = carrier
            .receive_frame(&mut workspace.frame, timeout_millis)
            .map_err(|error: CarrierFailure| {
                self.close_channel();
                MemberCordRefusal::Carrier(error)
            })?;
        let Some(bytes) = workspace.frame.get(..length) else {
            self.close_channel();
            return Err(MemberCordRefusal::Transport(
                ProtectedLineError::FrameTooLarge,
            ));
        };
        self.receive(local, bytes, &mut workspace.plaintext)
    }
}

fn binding_digest(binding: &SessionBinding) -> [u8; 32] {
    let mut hash = Sha256::new();
    hash.update(b"conduit.member-cord.workspace/v1");
    for value in [
        &binding.initiator.host_id,
        &binding.initiator.boot_id,
        &binding.responder.host_id,
        &binding.responder.boot_id,
        &binding.negotiation_id,
        &binding.line_session_id,
        &binding.candidate_binding,
        &binding.transport_binding,
    ] {
        hash.update((value.len() as u64).to_le_bytes());
        hash.update(value.as_bytes());
    }
    hash.finalize().into()
}
