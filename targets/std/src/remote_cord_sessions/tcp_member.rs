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
use conduit_wire::{
    SessionMessage, SessionStartupMessage, SessionTerminalDisposition, SessionTransferCheckpoint,
};
use std::net::TcpStream;

/// Finite Noise-protected frames on an explicitly selected TCP stream.
pub const MEMBER_PROTECTED_TCP_BASE: &str = "conduit.base/protected-tcp@1";

pub struct PreparedTcpMemberCord {
    transport: TcpMemberCord,
}

/// One bounded operation on the original protected member Cord.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemberTcpDataTurn {
    Idle,
    Received(MemberCordEvent),
    Pressured { sequence: u64 },
    Offered,
    Delivered,
    InputTerminal,
    CompletedTerminal,
}

pub struct CommittedTcpMemberCord {
    transport: TcpMemberCord,
}

#[cfg(target_os = "linux")]
struct ReceiveTiming {
    previous: std::time::Instant,
    last_empty: Option<std::time::Instant>,
}

struct TcpMemberCord {
    #[cfg(target_os = "linux")]
    receive_timing: Option<ReceiveTiming>,
    cord: ProtectedMemberCord,
    workspace: MemberCordWorkspace,
    carrier: ProtectedTcpFrameCarrier<TcpStream>,
    delivery: Option<u64>,
    #[cfg(unix)]
    pressured: Option<u64>,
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
        if self.attachment().base.as_str() != MEMBER_PROTECTED_TCP_BASE {
            return Err(MemberCordRefusal::Preparation);
        }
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
                #[cfg(target_os = "linux")]
                receive_timing: local
                    .sessions()
                    .get(endpoint)
                    .filter(|session| {
                        session.direction == RemoteCordDirection::Ingress
                            && session.binding().value_kind.as_str()
                                == conduit_audio::PCM_REPLY_EVENT_VALUE_KIND
                    })
                    .map(|_| ReceiveTiming {
                        previous: std::time::Instant::now(),
                        last_empty: None,
                    }),
                #[cfg(unix)]
                pressured: None,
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

    #[cfg(unix)]
    pub(crate) fn advance_retained_data(
        &mut self,
        local: &mut AdmittedRemoteFragment,
        timeout_millis: u32,
    ) -> Result<MemberTcpDataTurn, MemberCordRefusal> {
        use MemberTcpDataTurn as Turn;
        self.transport.cord.require_local_play(local)?;
        let session = local
            .sessions()
            .get(self.transport.cord.endpoint())
            .ok_or(MemberCordRefusal::Preparation)?;
        let machine = session.machine();
        if !machine.startup_completed() {
            return Err(MemberCordRefusal::Preparation);
        }
        if machine.is_terminal() {
            return Ok(Turn::Idle);
        }
        let active = machine.is_active();
        let direction = session.direction;
        #[cfg(target_os = "linux")]
        let times = self
            .transport
            .receive_timing
            .as_mut()
            .filter(|_| machine.checkpoint().next_sequence < 256)
            .map(|probe| {
                let now = std::time::Instant::now();
                (
                    now,
                    std::mem::replace(&mut probe.previous, now),
                    probe.last_empty,
                )
            });
        if let Some(event) = self.transport.poll_receive(local, timeout_millis)? {
            if let MemberCordEvent::Pressure { sequence } = event {
                self.transport.pressured = Some(sequence);
            }
            #[cfg(target_os = "linux")]
            let read_end = times.map(|_| std::time::Instant::now());
            self.transport.report_ingress(local, event)?;
            #[cfg(target_os = "linux")]
            if let (
                Some((start, previous, empty)),
                Some(end),
                MemberCordEvent::Ingress(RemoteIngressOutcome::Accepted { sequence }),
            ) = (times, read_end, event)
            {
                let sent = std::time::Instant::now();
                let wall = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_micros();
                let age = self
                    .transport
                    .carrier
                    .last_tcp_data_age_ms()
                    .map(i64::from)
                    .unwrap_or(-1);
                let empty_us = empty
                    .map(|t| start.duration_since(t).as_micros() as i64)
                    .unwrap_or(-1);
                eprintln!("pete-pcm-ingress seq={sequence} accept_sent_wall_us={wall} sweep_gap_us={} since_empty_us={empty_us} receive_apply_us={} report_us={} last_tcp_data_age_ms={age}",
                    start.duration_since(previous).as_micros(), end.duration_since(start).as_micros(), sent.duration_since(end).as_micros());
            }
            return Ok(Turn::Received(event));
        }
        #[cfg(target_os = "linux")]
        if times.is_some() {
            if let Some(probe) = &mut self.transport.receive_timing {
                probe.last_empty = Some(std::time::Instant::now());
            }
        }
        if let Some(sequence) = self.transport.pressured {
            return Ok(Turn::Pressured { sequence });
        }
        if active && direction == RemoteCordDirection::Egress {
            if self.transport.send_next(local)? {
                return Ok(Turn::Offered);
            }
            if self.transport.advance_input_terminal(local)? {
                return Ok(Turn::InputTerminal);
            }
        } else if active && self.transport.advance_delivery(local)? {
            return Ok(Turn::Delivered);
        }
        if self.transport.advance_completed_terminal(local)? {
            return Ok(Turn::CompletedTerminal);
        }
        Ok(Turn::Idle)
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

    pub fn send_next(
        &mut self,
        committed: &mut CommittedMemberFragments,
    ) -> Result<bool, MemberCordRefusal> {
        let local = self.transport.committed_endpoint(committed)?;
        self.transport.send_next(local)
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
        let local = self.transport.committed_endpoint(committed)?;
        let event = self.transport.receive(local, timeout_millis)?;
        self.transport.report_ingress(local, event)?;
        Ok(event)
    }

    /// Release the sender's offer after the committed kernel consumed it.
    pub fn advance_delivery(
        &mut self,
        committed: &mut CommittedMemberFragments,
    ) -> Result<bool, MemberCordRefusal> {
        let local = self.transport.committed_endpoint(committed)?;
        self.transport.advance_delivery(local)
    }

    /// Carry the original source terminal after the final delivery.
    pub fn advance_input_terminal(
        &mut self,
        committed: &mut CommittedMemberFragments,
    ) -> Result<bool, MemberCordRefusal> {
        let local = self.transport.committed_endpoint(committed)?;
        self.transport.advance_input_terminal(local)
    }

    pub fn advance_completed_terminal(
        &mut self,
        committed: &mut CommittedMemberFragments,
    ) -> Result<bool, MemberCordRefusal> {
        let local = self.transport.committed_endpoint(committed)?;
        self.transport.advance_completed_terminal(local)
    }

    pub fn receive(
        &mut self,
        committed: &mut CommittedMemberFragments,
        timeout_millis: u32,
    ) -> Result<MemberCordEvent, MemberCordRefusal> {
        let local = self.transport.committed_endpoint(committed)?;
        self.transport.receive(local, timeout_millis)
    }
}

impl TcpMemberCord {
    fn send(
        &mut self,
        local: &mut AdmittedRemoteFragment,
        message: SessionMessage<'_>,
    ) -> Result<(), MemberCordRefusal> {
        self.cord
            .send_via(local, &mut self.workspace, &mut self.carrier, Some(message))
    }

    fn send_next(&mut self, local: &mut AdmittedRemoteFragment) -> Result<bool, MemberCordRefusal> {
        self.cord
            .send_next_via(local, &mut self.workspace, &mut self.carrier)
    }

    fn receive(
        &mut self,
        local: &mut AdmittedRemoteFragment,
        timeout_millis: u32,
    ) -> Result<MemberCordEvent, MemberCordRefusal> {
        self.cord.receive_and_apply_via(
            local,
            &mut self.workspace,
            &mut self.carrier,
            timeout_millis,
        )
    }

    fn report_ingress(
        &mut self,
        local: &mut AdmittedRemoteFragment,
        event: MemberCordEvent,
    ) -> Result<(), MemberCordRefusal> {
        let reply = match event {
            MemberCordEvent::Ingress(RemoteIngressOutcome::Accepted { sequence }) => {
                self.delivery = Some(sequence);
                SessionMessage::Accepted { sequence }
            }
            MemberCordEvent::Ingress(RemoteIngressOutcome::Full { sequence }) => {
                SessionMessage::Pressure { sequence }
            }
            MemberCordEvent::Delivered { sequence } => {
                return local.runtime_mut().retire_confirmed_cord_delivery(
                    self.cord.endpoint(),
                    RemoteCordDirection::Egress,
                    sequence,
                );
            }
            _ => return Ok(()),
        };
        self.send(local, reply)
    }

    fn advance_delivery(
        &mut self,
        local: &mut AdmittedRemoteFragment,
    ) -> Result<bool, MemberCordRefusal> {
        let Some(sequence) = self.delivery else {
            return Ok(false);
        };
        let endpoint = self.cord.endpoint();
        if !local
            .runtime()
            .ordered_ingress_delivered(endpoint, sequence)?
        {
            return Ok(false);
        }
        self.send(local, SessionMessage::Delivered { sequence })?;
        self.delivery = None;
        local.runtime_mut().retire_confirmed_cord_delivery(
            endpoint,
            RemoteCordDirection::Ingress,
            sequence,
        )?;
        Ok(true)
    }

    fn advance_input_terminal(
        &mut self,
        local: &mut AdmittedRemoteFragment,
    ) -> Result<bool, MemberCordRefusal> {
        let endpoint = self.cord.endpoint();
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
        self.send(local, message)?;
        Ok(true)
    }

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
            Ok(true) => self.receive(local, timeout_millis).map(Some),
            Err(error) => {
                self.cord.close_channel();
                Err(MemberCordRefusal::Carrier(error))
            }
        }
    }

    fn advance_completed_terminal(
        &mut self,
        local: &mut AdmittedRemoteFragment,
    ) -> Result<bool, MemberCordRefusal> {
        let session = local
            .sessions()
            .get(self.cord.endpoint())
            .ok_or(MemberCordRefusal::Preparation)?;
        let machine = session.machine();
        let checkpoint = machine.checkpoint();
        if !machine.startup_completed()
            || machine.local_terminal_sent()
            || !checkpoint.input_closed
            || checkpoint.transfer != SessionTransferCheckpoint::None
            || !local
                .runtime()
                .drained_for_member_terminal()
                .map_err(MemberCordRefusal::Kernel)?
        {
            return Ok(false);
        }
        self.send(
            local,
            SessionMessage::Terminal {
                disposition: SessionTerminalDisposition::Completed,
                final_sequence: checkpoint.next_sequence,
            },
        )?;
        Ok(true)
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
