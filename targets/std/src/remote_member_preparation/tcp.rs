//! Charge and transfer the exact native Cord storage with its member ticket.
use super::*;
use crate::{
    body_clock_line::ProtectedTcpFrameCarrier,
    remote_cord_sessions::{
        member::PreparedMemberCord, CommittedTcpMemberCord, PreparedTcpMemberCord,
        MEMBER_PROTECTED_TCP_BASE,
    },
};
use conduit_kernel::RemoteEndpointId;
use conduit_protected_line::ProtectedSessionPolicy;
use std::net::TcpStream;

pub(super) struct MemberTcpCords {
    slots: Vec<Option<PreparedTcpMemberCord>>,
    _memory: ImageMemoryLease,
}

pub struct SelectedMemberTcpConnection {
    pub endpoint: RemoteEndpointId,
    pub binding_id: conduit_core::LinkBindingId,
    pub base_instance_id: conduit_core::BaseInstanceId,
    pub carrier: ProtectedTcpFrameCarrier<TcpStream>,
    pub policy: ProtectedSessionPolicy,
    pub preshared_key: [u8; 32],
    pub ephemeral_private_key: [u8; 32],
}

impl PreparedMemberFragments {
    pub fn tcp_endpoint_is_retained(
        &self,
        fragment: &FragmentId,
        endpoint: RemoteEndpointId,
    ) -> bool {
        self.fragment(fragment).is_some_and(|local| {
            self.tcp_cords.as_ref().is_some_and(|cords| {
                cords
                    .slots
                    .iter()
                    .flatten()
                    .any(|slot| slot.matches_endpoint(local, endpoint))
            })
        })
    }

    /// Every external endpoint must have its exact original carrier before
    /// the installed member can accept the Owner's Started command.
    pub fn require_planned_cord_coverage(&self) -> Result<(), String> {
        for fragment in &self.fragments {
            for endpoint in fragment.sessions().iter() {
                if !self.tcp_cords.as_ref().is_some_and(|cords| {
                    cords
                        .slots
                        .iter()
                        .flatten()
                        .any(|slot| slot.matches_endpoint(fragment, endpoint.endpoint))
                }) {
                    return Err("member fragment is missing an exact prepared Cord".into());
                }
            }
        }
        Ok(())
    }
}

impl StdHost {
    /// Keep an established Cord in the original preparation. The carrier is
    /// already selected by the native transport admission.
    pub fn retain_member_tcp_cord(
        &self,
        ticket: &mut PreparedMemberFragments,
        fragment_id: &FragmentId,
        cord: PreparedMemberCord,
        mut connection: SelectedMemberTcpConnection,
    ) -> Result<(), String> {
        self.require_member_fragment_owner(ticket)?;
        let attachment = cord.attachment();
        if attachment.base.as_str() != MEMBER_PROTECTED_TCP_BASE
            || attachment.link_binding_id != connection.binding_id
            || attachment.base_instance_id != connection.base_instance_id
        {
            return Err("selected TCP stream differs from the planned Cord attachment".into());
        }

        let index = ticket
            .receipt
            .fragments
            .iter()
            .position(|part| &part.fragment_id == fragment_id)
            .ok_or("TCP Cord fragment is absent from the current preparation")?;
        let local = ticket
            .fragments
            .get(index)
            .ok_or("TCP Cord runtime is absent")?;
        let count = ticket
            .fragments
            .iter()
            .map(|fragment| fragment.sessions().len())
            .sum::<usize>();
        if ticket.tcp_cords.is_none() {
            let bytes = count
                .checked_mul(core::mem::size_of::<Option<PreparedTcpMemberCord>>())
                .and_then(|bytes| bytes.checked_add(ImageMemoryLease::owned_backing_bytes()))
                .ok_or("TCP Cord collection backing overflow")?;
            let memory = self.kernel_resources.fund_tick_preparation(bytes)?;
            let mut slots = Vec::new();
            slots
                .try_reserve_exact(count)
                .map_err(|_| "allocate TCP Cord collection")?;
            ticket.tcp_cords = Some(MemberTcpCords {
                slots,
                _memory: memory,
            });
        }
        let slots = &mut ticket
            .tcp_cords
            .as_mut()
            .expect("original TCP Cord collection")
            .slots;
        if slots.len() == count
            || slots
                .iter()
                .flatten()
                .any(|slot| slot.matches_endpoint(local, connection.endpoint))
        {
            return Err("TCP Cord endpoint is already retained or out of capacity".into());
        }
        let result = cord.prepare_on_tcp(
            self,
            local,
            connection.endpoint,
            connection.carrier,
            connection.policy,
            (connection.preshared_key, connection.ephemeral_private_key),
        );
        connection.preshared_key.fill(0);
        connection.ephemeral_private_key.fill(0);
        slots.push(Some(
            result.map_err(|error| format!("prepare member TCP Cord: {error:?}"))?,
        ));
        Ok(())
    }
}

impl CommittedMemberFragments {
    /// Advance at most one outbound and one inbound startup frame per
    /// retained Cord. An active Cord leaves subsequent data on its socket.
    #[cfg(unix)]
    pub fn advance_retained_tcp_startup(&mut self, timeout_millis: u32) -> Result<bool, String> {
        let expected: usize = self
            .fragments
            .iter()
            .map(|fragment| fragment.sessions().len())
            .sum();
        if expected == 0 {
            return Ok(true);
        }
        let cords = self
            .tcp_cords
            .as_mut()
            .ok_or("committed TCP Cord custody absent")?;
        if cords.slots.len() != expected || cords.slots.iter().any(Option::is_none) {
            return Err("retained startup requires all original TCP Cords".into());
        }
        let mut ready = true;
        for cord in cords.slots.iter_mut().flatten() {
            let fragment = self
                .fragments
                .iter_mut()
                .find(|fragment| {
                    fragment
                        .sessions()
                        .iter()
                        .any(|endpoint| cord.matches_endpoint(fragment, endpoint.endpoint))
                })
                .ok_or("retained TCP Cord lost its committed fragment")?;
            ready &= cord
                .advance_retained_startup(fragment, timeout_millis)
                .map_err(|error| format!("advance retained TCP Cord startup: {error:?}"))?;
        }
        Ok(ready)
    }

    /// Advance one exact committed Cord with the socket and buffers held here.
    #[cfg(unix)]
    pub fn advance_retained_tcp_data(
        &mut self,
        play: &ActivePlayIdentity,
        endpoint: RemoteEndpointId,
        timeout_millis: u32,
    ) -> Result<crate::remote_cord_sessions::MemberTcpDataTurn, String> {
        let local = self
            .fragments
            .iter_mut()
            .find(|part| part.identity() == play)
            .ok_or("committed TCP Cord fragment is absent")?;
        let cord = self
            .tcp_cords
            .as_mut()
            .and_then(|cords| {
                cords
                    .slots
                    .iter_mut()
                    .flatten()
                    .find(|slot| slot.matches_endpoint(local, endpoint))
            })
            .ok_or("committed TCP Cord endpoint is absent")?;
        cord.advance_retained_data(local, timeout_millis)
            .map_err(|error| format!("advance retained TCP Cord data: {error:?}"))
    }

    pub(super) fn require_completed_retained_cords(&self) -> Result<(), String> {
        for fragment in &self.fragments {
            for endpoint in fragment.sessions().iter() {
                if !endpoint.machine().completed_terminal()
                    || !self.tcp_cords.as_ref().is_some_and(|cords| {
                        cords
                            .slots
                            .iter()
                            .flatten()
                            .any(|cord| cord.matches_endpoint(fragment, endpoint.endpoint))
                    })
                {
                    return Err(
                        "completed release requires every original retained TCP Cord terminal"
                            .into(),
                    );
                }
            }
        }
        Ok(())
    }

    /// Take the exact prepared Cord only after the original runtimes have
    /// crossed the retained Started boundary.
    pub fn activate_tcp_cord(
        &mut self,
        play: &ActivePlayIdentity,
        endpoint: RemoteEndpointId,
    ) -> Result<CommittedTcpMemberCord, String> {
        let local = self
            .fragments
            .iter()
            .find(|fragment| fragment.identity() == play)
            .ok_or("committed TCP Cord fragment is absent")?;
        let slots = &mut self
            .tcp_cords
            .as_mut()
            .ok_or("committed TCP Cord custody absent")?
            .slots;
        let index = slots
            .iter()
            .position(|slot| {
                slot.as_ref()
                    .is_some_and(|slot| slot.matches_endpoint(local, endpoint))
            })
            .ok_or("committed TCP Cord endpoint is absent")?;
        let mut prepared = slots[index].take();
        match PreparedTcpMemberCord::activate(&mut prepared, self) {
            Ok(cord) => Ok(cord),
            Err(error) => {
                self.tcp_cords
                    .as_mut()
                    .expect("committed TCP Cord custody")
                    .slots[index] = prepared;
                Err(format!("activate committed TCP Cord: {error:?}"))
            }
        }
    }
}
