//! Poll one selected model operation on the retained Host Line.
use super::*;

pub(super) fn handle_poll(runtime: &mut DurableHostRuntime, active_play_id: &str) -> Response {
    let current_play = runtime
        .remote_fragment
        .as_ref()
        .map(|fragment| fragment.identity().active_play_id.as_str());
    if current_play != Some(active_play_id) {
        return refused("pool-stream-play-mismatch");
    }
    let Some(member) = runtime.pool_member.as_mut() else {
        return refused("pool-member-sessions-absent");
    };
    super::pool_member_frames::poll_admitted_pool_stream(&mut runtime.host, member)
        .map(|exchange| Response::RemoteExchanged {
            protocol: PROTOCOL,
            responses: exchange.responses,
            active: exchange.active,
        })
        .unwrap_or_else(|code| refused(&code))
}

#[cfg(unix)]
pub(crate) fn poll_pool_stream(
    state_dir: &Path,
    active_play_id: &str,
) -> Result<DurableRemoteExchange, String> {
    use std::os::unix::net::UnixStream;
    let mut token = read_secret(&state_dir.join("control.token"))?;
    let mut stream = UnixStream::connect(state_dir.join("control.sock"))
        .map_err(|error| format!("connect to durable pool member: {error}"))?;
    let mut request = Request::PollPoolStream {
        protocol: PROTOCOL,
        token: token.to_vec(),
        active_play_id: active_play_id.to_owned(),
    };
    let sent = write_sensitive_frame(&mut stream, &request);
    token.fill(0);
    request.token_mut().fill(0);
    sent?;
    stream
        .shutdown(std::net::Shutdown::Write)
        .map_err(|error| format!("finish durable pool member poll: {error}"))?;
    match read_frame::<_, Response>(&mut stream)? {
        Response::RemoteExchanged {
            protocol: PROTOCOL,
            responses,
            active,
        } => Ok(DurableRemoteExchange { responses, active }),
        Response::Refused { code, .. } => {
            Err(format!("durable host refused pool stream poll: {code}"))
        }
        _ => Err("durable host returned the wrong pool stream response".into()),
    }
}

#[cfg(not(unix))]
pub(crate) fn poll_pool_stream(
    _state_dir: &Path,
    _active_play_id: &str,
) -> Result<DurableRemoteExchange, String> {
    Err("no reviewed local durable host control carrier exists on this platform".into())
}
