//! Shared exact PCM WebSocket mechanics for Pete's selected audio fragments.
use crate::{
    websocket::{NativeWebSocketError, NativeWebSocketLine},
    AdmittedRemoteFragment,
};
use conduit_kernel::RemoteEndpointId;
use conduit_plan_lowering::lowering::RemoteCordDirection;
use conduit_wire::SessionMessage;
use std::{
    net::SocketAddr,
    time::{Duration, Instant},
};

pub(super) const MAXIMUM_FRAME_BYTES: u32 = 8_192;
const REMOTE_IO_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
pub(super) struct PeteRunTiming {
    pub(super) startup: Duration,
    started: Instant,
    live: bool,
}

impl PeteRunTiming {
    pub(super) fn new(timeout: Duration, policy: conduit_core::PlanCompletionPolicy) -> Self {
        Self {
            startup: timeout,
            started: Instant::now(),
            live: policy == conduit_core::PlanCompletionPolicy::Live,
        }
    }

    pub(super) fn startup_remaining(self) -> Duration {
        self.startup.saturating_sub(self.started.elapsed())
    }

    pub(super) fn expired(self) -> bool {
        !self.live && self.startup_remaining().is_zero()
    }
}

pub(super) fn connect(
    fragment: &AdmittedRemoteFragment,
    peer: SocketAddr,
    timeout: Duration,
    direction: RemoteCordDirection,
) -> Result<(RemoteEndpointId, NativeWebSocketLine), String> {
    let (endpoint, frame_bytes) = {
        let mut sessions = fragment.sessions().iter();
        let session = sessions.next().ok_or("Pete audio has no selected Line")?;
        if sessions.next().is_some()
            || session.direction != direction
            || session.binding().value_kind.as_str() != conduit_audio::AUDIO_PCM_INFO_ID
            || session.binding().attachment.base.as_str() != "conduit.base/websocket-rfc6455@1"
        {
            return Err("Pete audio requires one selected WebSocket PCM Line".into());
        }
        (
            session.endpoint,
            session.binding().attachment.limits.maximum_frame_bytes,
        )
    };
    if frame_bytes > MAXIMUM_FRAME_BYTES {
        return Err("Pete audio Line frame bound exceeds the hosted limit".into());
    }
    let line = NativeWebSocketLine::connect(peer, &format!("ws://{peer}/conduit"), frame_bytes)
        .map_err(|error| format!("connect selected Pete audio Line: {error:?}"))?;
    line.set_read_timeout(Some(timeout.min(REMOTE_IO_TIMEOUT)))
        .map_err(|error| format!("bound Pete audio Line read: {error:?}"))?;

    Ok((endpoint, line))
}

pub(super) fn send(
    fragment: &mut AdmittedRemoteFragment,
    endpoint: RemoteEndpointId,
    line: &mut NativeWebSocketLine,
    message: Option<SessionMessage<'_>>,
    wire: &mut [u8],
) -> Result<(), String> {
    let session = fragment
        .sessions_mut()
        .get_mut(endpoint)
        .ok_or("Pete audio Line lost its session")?;
    let size = match message {
        Some(message) => session.encode_outbound(message, wire),
        None => session.encode_outbound_hello(wire),
    }
    .map_err(|error| format!("encode Pete audio Line message: {error:?}"))?;
    line.send_binary(&wire[..size])
        .map_err(|error| format!("send Pete audio Line message: {error:?}"))
}

pub(super) fn receive<'a>(
    fragment: &mut AdmittedRemoteFragment,
    endpoint: RemoteEndpointId,
    line: &mut NativeWebSocketLine,
    wire: &'a mut [u8],
) -> Result<SessionMessage<'a>, String> {
    try_receive(fragment, endpoint, line, wire)?
        .ok_or_else(|| "Pete audio Line read timed out".into())
}

pub(super) fn try_receive<'a>(
    fragment: &mut AdmittedRemoteFragment,
    endpoint: RemoteEndpointId,
    line: &mut NativeWebSocketLine,
    wire: &'a mut [u8],
) -> Result<Option<SessionMessage<'a>>, String> {
    let result = line.receive_binary(wire);
    admit_received(fragment, endpoint, result, wire)
}

pub(super) fn poll_receive<'a>(
    fragment: &mut AdmittedRemoteFragment,
    endpoint: RemoteEndpointId,
    line: &mut NativeWebSocketLine,
    wire: &'a mut [u8],
) -> Result<Option<SessionMessage<'a>>, String> {
    let result = line.poll_binary(wire);
    admit_received(fragment, endpoint, result, wire)
}

fn admit_received<'a>(
    fragment: &mut AdmittedRemoteFragment,
    endpoint: RemoteEndpointId,
    result: Result<usize, NativeWebSocketError>,
    wire: &'a [u8],
) -> Result<Option<SessionMessage<'a>>, String> {
    let size = match result {
        Ok(size) => size,
        Err(NativeWebSocketError::Transport(
            std::io::ErrorKind::TimedOut | std::io::ErrorKind::WouldBlock,
        )) => return Ok(None),
        Err(error) => return Err(format!("receive Pete audio Line message: {error:?}")),
    };
    fragment
        .sessions_mut()
        .get_mut(endpoint)
        .ok_or("Pete audio Line lost its session")?
        .admit_inbound_encoded(&wire[..size])
        .map(Some)
        .map_err(|error| format!("admit Pete audio Line message: {error:?}"))
}
