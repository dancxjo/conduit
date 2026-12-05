//! Retain the selected socket and original frame workspace across Started.
use super::{
    member::{MemberCordRefusal, PreparedMemberCord, ProtectedMemberCord},
    MemberCordEvent, MemberCordWorkspace,
};
use crate::{
    body_clock_line::ProtectedTcpFrameCarrier, AdmittedRemoteFragment, CommittedMemberFragments,
    StdHost,
};
use conduit_kernel::{
    scheduler::RemoteIngressOutcome, RemoteEndpointId, RemoteTerminalDisposition,
};
use conduit_plan_lowering::lowering::RemoteCordDirection;
use conduit_protected_line::ProtectedSessionPolicy;
use conduit_wire::{SessionMessage, SessionStartupMessage, SessionTransferCheckpoint};
use std::net::TcpStream;

pub struct PreparedTcpMemberCord {
    transport: TcpMemberCord,
}

pub struct CommittedTcpMemberCord {
    transport: TcpMemberCord,
}

struct TcpMemberCord {
    cord: ProtectedMemberCord,
    workspace: MemberCordWorkspace,
    carrier: ProtectedTcpFrameCarrier<TcpStream>,
    delivery: Option<crate::installed_std::RemoteIngressDeliveryEvidence>,
}

impl PreparedMemberCord {
    /// Establish on the native socket already selected by the caller's
    /// transport admission. The original IMAGE funds the message workspace.
    pub fn prepare_on_tcp(
        self,
        host: &StdHost,
        local: &AdmittedRemoteFragment,
        endpoint: RemoteEndpointId,
        mut carrier: ProtectedTcpFrameCarrier<TcpStream>,
        policy: ProtectedSessionPolicy,
        keys: ([u8; 32], [u8; 32]),
    ) -> Result<PreparedTcpMemberCord, MemberCordRefusal> {
        let actual = host.advertisement();
        if actual.host_id != local.identity().host_id || actual.boot_id != local.identity().boot_id
        {
            return Err(MemberCordRefusal::Preparation);
        }
        let (preshared_key, ephemeral_private_key) = keys;
        let workspace = host.prepare_member_cord_workspace(&self, policy.traffic)?;
        let cord = self.establish_on_carrier(
            local,
            endpoint,
            &mut carrier,
            policy,
            preshared_key,
            ephemeral_private_key,
        )?;
        Ok(PreparedTcpMemberCord {
            transport: TcpMemberCord {
                cord,
                workspace,
                carrier,
                delivery: None,
            },
        })
    }
}

impl PreparedTcpMemberCord {
    pub(crate) fn matches_endpoint(
        &self,
        fragment: &AdmittedRemoteFragment,
        endpoint: RemoteEndpointId,
    ) -> bool {
        self.transport.cord.endpoint() == endpoint
            && self.transport.cord.require_local_play(fragment).is_ok()
    }

    #[cfg(unix)]
    pub(crate) fn advance_retained_startup(
        &mut self,
        fragment: &mut AdmittedRemoteFragment,
        timeout_millis: u32,
    ) -> Result<bool, MemberCordRefusal> {
        self.transport.cord.require_local_play(fragment)?;
        if self.transport.session_is_active(fragment)? {
            return Ok(true);
        }
        self.transport.advance_startup(fragment)?;
        if !self.transport.session_is_active(fragment)? {
            self.transport.poll_receive(fragment, timeout_millis)?;
        }
        self.transport.session_is_active(fragment)
    }

    /// Promote only after the original Host returns the committed runtimes.
    /// A refused activation leaves the caller's socket and buffers intact.
    pub fn activate(
        this: &mut Option<Self>,
        committed: &CommittedMemberFragments,
    ) -> Result<CommittedTcpMemberCord, MemberCordRefusal> {
        let prepared = this.as_ref().ok_or(MemberCordRefusal::Preparation)?;
        if !committed
            .iter()
            .any(|fragment| prepared.transport.cord.require_local_play(fragment).is_ok())
        {
            return Err(MemberCordRefusal::Preparation);
        }
        Ok(CommittedTcpMemberCord {
            transport: this.take().expect("verified TCP member Cord").transport,
        })
    }
}

impl CommittedTcpMemberCord {
    /// Send at most one startup frame from the original wire state machine.
    /// Once Hello is sent, waiting for its peer performs no additional send.
    pub fn advance_startup(
        &mut self,
        committed: &mut CommittedMemberFragments,
    ) -> Result<bool, MemberCordRefusal> {
        let local = self.transport.committed_endpoint(committed)?;
        self.transport.advance_startup(local)
    }

    fn send(
        &mut self,
        committed: &mut CommittedMemberFragments,
        message: Option<SessionMessage<'_>>,
    ) -> Result<(), MemberCordRefusal> {
        let local = self.transport.committed_endpoint(committed)?;
        self.transport.cord.send_via(
            local,
            &mut self.transport.workspace,
            &mut self.transport.carrier,
            message,
        )
    }

    pub fn send_next(
        &mut self,
        committed: &mut CommittedMemberFragments,
    ) -> Result<bool, MemberCordRefusal> {
        let local = self.transport.committed_endpoint(committed)?;
        self.transport.cord.send_next_via(
            local,
            &mut self.transport.workspace,
            &mut self.transport.carrier,
        )
    }

    /// An idle socket leaves the protected channel and kernel state intact.
    /// Once a frame starts, the original finite read deadline still applies.
    #[cfg(unix)]
    pub fn poll_receive(
        &mut self,
        committed: &mut CommittedMemberFragments,
        timeout_millis: u32,
    ) -> Result<Option<MemberCordEvent>, MemberCordRefusal> {
        let local = self.transport.committed_endpoint(committed)?;
        self.transport.poll_receive(local, timeout_millis)
    }

    /// Submit one protected frame to the committed endpoint and answer an
    /// Offered frame from its exact ingress outcome. Delivery is a later,
    /// independent transition. A failed reply leaves the channel failed.
    pub fn receive_and_report_ingress(
        &mut self,
        committed: &mut CommittedMemberFragments,
        timeout_millis: u32,
    ) -> Result<MemberCordEvent, MemberCordRefusal> {
        let event = self.receive(committed, timeout_millis)?;
        let reply = match event {
            MemberCordEvent::Ingress(RemoteIngressOutcome::Accepted { sequence }) => {
                let local = self.transport.committed_endpoint(committed)?;
                let evidence = local
                    .runtime()
                    .retain_ingress_delivery_evidence(self.transport.cord.endpoint(), sequence)?;
                self.transport.delivery = Some(evidence);
                SessionMessage::Accepted { sequence }
            }
            MemberCordEvent::Ingress(RemoteIngressOutcome::Full { sequence }) => {
                SessionMessage::Pressure { sequence }
            }
            _ => return Ok(event),
        };
        self.send(committed, Some(reply))?;
        Ok(event)
    }

    /// Release the sender's offer only after this committed kernel consumed it.
    pub fn advance_delivery(
        &mut self,
        committed: &mut CommittedMemberFragments,
    ) -> Result<bool, MemberCordRefusal> {
        let local = self.transport.committed_endpoint(committed)?;
        let Some(evidence) = &self.transport.delivery else {
            return Ok(false);
        };
        if !local.runtime().ingress_delivery_observed(evidence)? {
            return Ok(false);
        }
        let sequence = evidence.sequence;
        self.send(committed, Some(SessionMessage::Delivered { sequence }))?;
        self.transport.delivery = None;
        Ok(true)
    }

    /// Carry the exact source-kernel close once its final offered value has
    /// been delivered. Abnormal terminal bytes come from the original Cord.
    pub fn advance_input_terminal(
        &mut self,
        committed: &mut CommittedMemberFragments,
    ) -> Result<bool, MemberCordRefusal> {
        let endpoint = self.transport.cord.endpoint();
        let local = self.transport.committed_endpoint(committed)?;
        let session = local
            .sessions()
            .get(endpoint)
            .ok_or(MemberCordRefusal::Preparation)?;
        let checkpoint = session.machine().checkpoint();
        if session.direction != RemoteCordDirection::Egress
            || !session.machine().is_active()
            || checkpoint.input_closed
            || checkpoint.transfer != SessionTransferCheckpoint::None
        {
            return Ok(false);
        }
        let terminal;
        let final_sequence = checkpoint.next_sequence;
        let message = match local
            .runtime_mut()
            .egress_terminal_disposition(endpoint)
            .map_err(MemberCordRefusal::Kernel)?
        {
            Some(RemoteTerminalDisposition::NormalClose) => {
                SessionMessage::InputClosed { final_sequence }
            }
            Some(RemoteTerminalDisposition::Abnormal) => {
                terminal = local
                    .runtime()
                    .egress_abnormal_value(endpoint)
                    .map_err(MemberCordRefusal::Kernel)?
                    .ok_or(MemberCordRefusal::Preparation)?;
                SessionMessage::InputAbnormal {
                    final_sequence,
                    terminal: terminal.as_slice(),
                }
            }
            None => return Ok(false),
        };
        self.send(committed, Some(message))?;
        Ok(true)
    }

    pub fn receive(
        &mut self,
        committed: &mut CommittedMemberFragments,
        timeout_millis: u32,
    ) -> Result<MemberCordEvent, MemberCordRefusal> {
        let local = self.transport.committed_endpoint(committed)?;
        self.transport.cord.receive_and_apply_via(
            local,
            &mut self.transport.workspace,
            &mut self.transport.carrier,
            timeout_millis,
        )
    }
}

impl TcpMemberCord {
    #[cfg(unix)]
    fn session_is_active(&self, local: &AdmittedRemoteFragment) -> Result<bool, MemberCordRefusal> {
        Ok(local
            .sessions()
            .get(self.cord.endpoint())
            .ok_or(MemberCordRefusal::Preparation)?
            .machine()
            .is_active())
    }

    fn advance_startup(
        &mut self,
        local: &mut AdmittedRemoteFragment,
    ) -> Result<bool, MemberCordRefusal> {
        let startup = local
            .sessions()
            .get(self.cord.endpoint())
            .ok_or(MemberCordRefusal::Preparation)?
            .machine()
            .outbound_startup();
        let message = match startup {
            Some(SessionStartupMessage::Hello) => None,
            Some(SessionStartupMessage::Ready) => Some(SessionMessage::Ready),
            None => return Ok(false),
        };
        self.cord
            .send_via(local, &mut self.workspace, &mut self.carrier, message)?;
        Ok(true)
    }

    #[cfg(unix)]
    fn poll_receive(
        &mut self,
        local: &mut AdmittedRemoteFragment,
        timeout_millis: u32,
    ) -> Result<Option<MemberCordEvent>, MemberCordRefusal> {
        match self.carrier.read_ready() {
            Ok(false) => Ok(None),
            Ok(true) => self
                .cord
                .receive_and_apply_via(
                    local,
                    &mut self.workspace,
                    &mut self.carrier,
                    timeout_millis,
                )
                .map(Some),
            Err(error) => {
                self.cord.close_channel();
                Err(MemberCordRefusal::Carrier(error))
            }
        }
    }

    fn committed_endpoint<'a>(
        &self,
        committed: &'a mut CommittedMemberFragments,
    ) -> Result<&'a mut AdmittedRemoteFragment, MemberCordRefusal> {
        committed
            .iter_mut()
            .find(|fragment| self.cord.require_local_play(fragment).is_ok())
            .ok_or(MemberCordRefusal::Preparation)
    }
}
