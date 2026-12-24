//! A finite standard MCP stdio exchange with the already authenticated local
//! owner service. Private attachment frames and the final owner Show receipt
//! never appear on stdout. This is not a general MCP server or action route.
use super::*;
use conduit_face::{Face, ManifestationLifecycle};
use serde_json::Value;
use socket2::{Domain, SockAddr, Socket, Type};
use std::{
    fs::File,
    io,
    os::fd::{AsFd, AsRawFd, OwnedFd},
};

const MAX_MCP_LINE: usize = 8 * 1024;

pub(crate) fn run(state_dir: &Path) -> Result<(), String> {
    let (face, before) = super::super::body::local_face_snapshot(state_dir)?;
    let body_id = face
        .basis
        .body_id
        .clone()
        .ok_or("MCP has no selected owner Body")?;
    let socket = Socket::new(Domain::UNIX, Type::STREAM, None)
        .map_err(|_| "MCP local socket unavailable")?;
    let address = SockAddr::unix(state_dir.join("control.sock"))
        .map_err(|_| "MCP local socket address invalid")?;
    socket
        .connect_timeout(&address, DEADLINE)
        .map_err(|_| "MCP local owner unavailable")?;
    let mut stream = UnixStream::from(OwnedFd::from(socket));
    let mut request = AttachRequest {
        protocol: PROTOCOL,
        token: super::super::body::token(state_dir)?,
        body_id,
        host_id: before.host_id.clone(),
        boot_id: before.boot_id.clone(),
        offer_generation: before.offer_generation,
        face_id: face.identity.clone(),
        face_revision: face.revision,
    };
    let submission = stream
        .write_all(MAGIC)
        .map_err(|_| "MCP attachment I/O".to_string())
        .and_then(|()| write_frame(&mut stream, &request, MAX_REQUEST));
    request.token.fill(0);
    submission?;
    let reply: AttachReply = read_frame(
        &mut stream,
        super::super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
        Instant::now() + DEADLINE,
    )?;
    if !matches!(reply, AttachReply::Attached { protocol: PROTOCOL }) {
        return Err("MCP owner refused selected resource attachment".into());
    }
    // A duplicate unbuffered stdin descriptor allows a bounded wait for each
    // line and reliable EOF detection, without an immortal reader thread.
    let mut input = File::from(
        io::stdin()
            .as_fd()
            .try_clone_to_owned()
            .map_err(|_| "MCP stdin unavailable")?,
    );
    let mut output = BoundedOutput::new(File::from(
        io::stdout()
            .as_fd()
            .try_clone_to_owned()
            .map_err(|_| "MCP stdout unavailable")?,
    ))?;
    bridge(&mut stream, &mut input, &mut output, &face, &before)
}

fn read_input_line(input: &mut (impl Read + AsRawFd)) -> Result<Vec<u8>, String> {
    let deadline = Instant::now() + DEADLINE;
    let mut bytes = Vec::with_capacity(MAX_MCP_LINE);
    loop {
        let timeout = remaining(deadline)?.as_millis().clamp(1, i32::MAX as u128) as i32;
        let mut poll = libc::pollfd {
            fd: input.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: one initialized pollfd, valid owned stdin descriptor, bounded timeout.
        let ready = unsafe { libc::poll(&mut poll, 1, timeout) };
        if ready == 0 {
            return Err("MCP stdin deadline".into());
        }
        if ready < 0 {
            if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err("MCP stdin poll failed".into());
        }
        let mut byte = [0];
        let count = input.read(&mut byte).map_err(|_| "MCP stdin read failed")?;
        if count == 0 {
            return Err("MCP stdin closed".into());
        }
        if bytes.len() == MAX_MCP_LINE {
            return Err("MCP stdin frame pressure".into());
        }
        bytes.push(byte[0]);
        if byte[0] == b'\n' {
            return Ok(bytes);
        }
    }
}

fn read_protocol_line(stream: &mut UnixStream) -> Result<Vec<u8>, String> {
    let deadline = Instant::now() + DEADLINE;
    let mut bytes = Vec::with_capacity(MAX_MCP_LINE);
    loop {
        let mut byte = [0];
        read_exact(stream, &mut byte, deadline)?;
        if bytes.len() == MAX_MCP_LINE {
            return Err("MCP owner response pressure".into());
        }
        bytes.push(byte[0]);
        if byte[0] == b'\n' {
            return Ok(bytes);
        }
    }
}
/// Unbuffered, finite output on pipes/sockets/terminals. The duplicate
/// shares descriptor status flags, so restore them when the bridge retires.
struct BoundedOutput {
    file: File,
    flags: libc::c_int,
}
impl BoundedOutput {
    fn new(file: File) -> Result<Self, String> {
        // SAFETY: the File owns a live descriptor.
        let flags = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETFL) };
        if flags < 0
            || unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) } < 0
        {
            return Err("MCP stdout nonblocking mode unavailable".into());
        }
        Ok(Self { file, flags })
    }

    fn send(&mut self, mut bytes: &[u8]) -> Result<(), String> {
        let deadline = Instant::now() + DEADLINE;
        while !bytes.is_empty() {
            let timeout = remaining(deadline)?.as_millis().clamp(1, i32::MAX as u128) as i32;
            let mut poll = libc::pollfd {
                fd: self.file.as_raw_fd(),
                events: libc::POLLOUT,
                revents: 0,
            };
            // SAFETY: one initialized pollfd with the owned descriptor.
            let ready = unsafe { libc::poll(&mut poll, 1, timeout) };
            if ready == 0 {
                return Err("MCP stdout deadline".into());
            }
            if ready < 0 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                return Err("MCP stdout poll failed".into());
            }
            match self.file.write(bytes) {
                Ok(0) => return Err("MCP stdout closed".into()),
                Ok(n) => bytes = &bytes[n..],
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock
                    ) =>
                {
                    continue
                }
                Err(_) => return Err("MCP stdout write failed".into()),
            }
        }
        // File writes are not userspace-buffered.
        Ok(())
    }
}
impl Drop for BoundedOutput {
    fn drop(&mut self) {
        // SAFETY: restore status flags on our still-owned descriptor.
        unsafe {
            libc::fcntl(self.file.as_raw_fd(), libc::F_SETFL, self.flags);
        }
    }
}
fn invalid_request(output: &mut BoundedOutput) -> Result<(), String> {
    output.send(b"{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32600,\"message\":\"Invalid Request\"}}\n")?;
    Err("MCP malformed stdio request".into())
}

/// Exactly one initialization, one notification, one list and one read.
/// Nothing after the selected resource read can mint another request or Show.
fn bridge(
    stream: &mut UnixStream,
    input: &mut (impl Read + AsRawFd),
    output: &mut BoundedOutput,
    face: &Face,
    before: &conduit_core::HostAdvertisement,
) -> Result<(), String> {
    for turn in 0..4 {
        let line = read_input_line(input)?;
        let request: Value = match serde_json::from_slice(&line) {
            Ok(value) => value,
            Err(_) => {
                output.send(b"{\"jsonrpc\":\"2.0\",\"id\":null,\"error\":{\"code\":-32700,\"message\":\"Parse error\"}}\n")?;
                return Err("MCP malformed stdio JSON".into());
            }
        };
        if !request.is_object()
            || request["jsonrpc"] != "2.0"
            || request["method"].as_str().is_none()
        {
            return invalid_request(output);
        }
        let id = request.get("id");
        if turn == 1 {
            if id.is_some() || request["method"] != "notifications/initialized" {
                return invalid_request(output);
            }
        } else if !id.is_some_and(|id| {
            id.as_i64().is_some() || id.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 64)
        }) {
            return invalid_request(output);
        }
        stream
            .set_write_timeout(Some(DEADLINE))
            .map_err(|_| "MCP owner request I/O")?;
        stream
            .write_all(&line)
            .map_err(|_| "MCP owner request I/O")?;
        if turn == 1 {
            continue;
        }
        let response = read_protocol_line(stream)?;
        let value: Value = serde_json::from_slice(&response)
            .map_err(|_| "MCP owner returned invalid protocol response")?;
        if !value.is_object()
            || value["jsonrpc"] != "2.0"
            || value.get("id") != id
            || (value.get("result").is_some() == value.get("error").is_some())
        {
            return Err("MCP owner response correlation failed".into());
        }
        if value.get("error").is_some() {
            output.send(&response)?;
            return Err("MCP owner refused request".into());
        }
        if turn == 3 {
            // The provider wrote a real selected fact on the private stream;
            // do not expose success until the installed owner acknowledged
            // its exact Show. Never forward this binary control receipt.
            let reply: AttachReply = read_frame(
                stream,
                super::super::MAXIMUM_LOCAL_CONTROL_FRAME_BYTES,
                Instant::now() + DEADLINE,
            )?;
            let AttachReply::Show {
                protocol: PROTOCOL,
                route_plan_id,
                show,
            } = reply
            else {
                return Err("MCP owner did not acknowledge the resource Show".into());
            };
            show.validate(face).map_err(|_| "MCP owner Show invalid")?;
            if route_plan_id.as_str().is_empty()
                || show.show.lifecycle != ManifestationLifecycle::Available
                || show.show.host_id != before.host_id
                || show.show.boot_id != before.boot_id
                || show.show.offer_generation.0
                    != before
                        .offer_generation
                        .0
                        .checked_add(1)
                        .ok_or("MCP generation exhausted")?
                || show.show.target_subject != "mcp/resource"
                || show.show.presenter_implementation_id.as_str() != "face/renderer-mcp-resource@1"
            {
                return Err("MCP owner Show differs from selected carrier".into());
            }
            // Retire the private peer before writing to arbitrary inherited
            // stdout, even if its reader never drains the pipe.
            stream
                .shutdown(std::net::Shutdown::Both)
                .map_err(|_| "MCP owner disconnect failed")?;
        }
        output.send(&response)?;
    }
    // Closing the affine owner connection retires the provider in its service
    // loop. There is no retry or second resource read through this Show.
    Ok(())
}

/// Separate action client. The generic local control token can register a
/// waiting connection, but only the authenticated selected owner terminal
/// may grant its exact session. Nothing private appears on MCP stdout.
pub(crate) fn run_action(state_dir: &Path) -> Result<(), String> {
    use super::pending::{PendingReply, MAGIC as ACTION_MAGIC, PENDING_LIFETIME};

    let (face, before) = super::super::body::local_face_snapshot(state_dir)?;
    let socket = Socket::new(Domain::UNIX, Type::STREAM, None)
        .map_err(|_| "MCP action local socket unavailable")?;
    let address = SockAddr::unix(state_dir.join("control.sock"))
        .map_err(|_| "MCP action local socket address invalid")?;
    socket
        .connect_timeout(&address, DEADLINE)
        .map_err(|_| "MCP action owner unavailable")?;
    let mut stream = UnixStream::from(OwnedFd::from(socket));
    let mut request = AttachRequest {
        protocol: PROTOCOL,
        token: super::super::body::token(state_dir)?,
        body_id: face
            .basis
            .body_id
            .ok_or("MCP action has no selected Body")?,
        host_id: before.host_id,
        boot_id: before.boot_id,
        offer_generation: before.offer_generation,
        face_id: face.identity,
        face_revision: face.revision,
    };
    let submission = stream
        .write_all(ACTION_MAGIC)
        .map_err(|_| "MCP action attachment I/O".to_string())
        .and_then(|()| write_frame(&mut stream, &request, MAX_REQUEST));
    request.token.fill(0);
    submission?;
    let pending: PendingReply = read_frame(&mut stream, MAX_REQUEST, Instant::now() + DEADLINE)?;
    let PendingReply::Pending {
        protocol: PROTOCOL,
        session_id,
        action_id,
    } = pending
    else {
        return Err("MCP action owner refused pending connection".into());
    };
    if session_id.is_empty() || session_id.len() > 128 || action_id != "todo.add" {
        return Err("MCP pending owner response invalid".into());
    }
    // This is a local operator affordance, not a credential or tool grant.
    eprintln!("Waiting for explicit owner terminal selection: mcp grant {session_id} todo.add");
    let granted: PendingReply = read_frame(
        &mut stream,
        MAX_REQUEST,
        Instant::now() + PENDING_LIFETIME + DEADLINE,
    )?;
    if !matches!(granted, PendingReply::Granted { protocol: PROTOCOL, session_id: selected } if selected == session_id)
    {
        return Err("MCP action owner did not grant this selected session".into());
    }
    let mut input = File::from(
        io::stdin()
            .as_fd()
            .try_clone_to_owned()
            .map_err(|_| "MCP stdin unavailable")?,
    );
    let mut output = BoundedOutput::new(File::from(
        io::stdout()
            .as_fd()
            .try_clone_to_owned()
            .map_err(|_| "MCP stdout unavailable")?,
    ))?;
    bridge_action(&mut stream, &mut input, &mut output)
}

fn bridge_action(
    stream: &mut UnixStream,
    input: &mut (impl Read + AsRawFd),
    output: &mut BoundedOutput,
) -> Result<(), String> {
    use super::super::CONTROL_OUTCOME_UNKNOWN;
    for (turn, expected_method) in [
        "initialize",
        "notifications/initialized",
        "tools/list",
        "tools/call",
    ]
    .iter()
    .enumerate()
    {
        let line = read_input_line(input)?;
        let request: Value = match serde_json::from_slice(&line) {
            Ok(value) => value,
            Err(_) => return invalid_request(output),
        };
        let id = request.get("id");
        if !request.is_object()
            || request["jsonrpc"] != "2.0"
            || request["method"] != *expected_method
            || (turn == 1 && id.is_some())
            || (turn != 1
                && !id.is_some_and(|id| {
                    id.as_i64().is_some()
                        || id.as_str().is_some_and(|s| !s.is_empty() && s.len() <= 64)
                }))
        {
            return invalid_request(output);
        }
        let owner_error = if turn == 3 {
            CONTROL_OUTCOME_UNKNOWN
        } else {
            "MCP action owner protocol unavailable"
        };
        stream
            .set_write_timeout(Some(DEADLINE))
            .map_err(|_| owner_error)?;
        stream.write_all(&line).map_err(|_| owner_error)?;
        if turn == 1 {
            continue;
        }
        // The final ordinary installed action may run through the bounded
        // workload and readback; do not apply the short transport turn
        // deadline to its verified result or ever retry on an unknown result.
        let deadline = Instant::now()
            + if turn == 3 {
                Duration::from_secs(30)
            } else {
                DEADLINE
            };
        let response = read_action_protocol_line(stream, deadline).map_err(|_| owner_error)?;
        let value: Value = serde_json::from_slice(&response).map_err(|_| owner_error)?;
        let rpc_error = value.get("error").is_some();
        if !value.is_object()
            || value["jsonrpc"] != "2.0"
            || (value.get("id") != id && !(rpc_error && value["id"].is_null()))
            || (value.get("result").is_some() == rpc_error)
        {
            return Err(owner_error.into());
        }
        if turn == 3 {
            // Retire the selected peer before attempting arbitrary stdout;
            // a lost committed response remains unknown and never retried.
            stream
                .shutdown(std::net::Shutdown::Both)
                .map_err(|_| owner_error)?;
        }
        output.send(&response).map_err(|_| owner_error)?;
        if rpc_error {
            return Err("MCP selected action request refused".into());
        }
    }
    Ok(())
}

fn read_action_protocol_line(
    stream: &mut UnixStream,
    deadline: Instant,
) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::with_capacity(MAX_MCP_LINE);
    loop {
        let mut byte = [0];
        read_exact(stream, &mut byte, deadline)?;
        if bytes.len() == MAX_MCP_LINE {
            return Err("MCP action response pressure".into());
        }
        bytes.push(byte[0]);
        if byte[0] == b'\n' {
            return Ok(bytes);
        }
    }
}
