//! Explicit native carrier IO fence below TLS and WebSocket parsing.
//! Logical protocol limits are reported precisely; opaque third-party allocator
//! metadata is not relabeled as a proven whole-IMAGE allocation receipt.
//!
//! Pinned-source inventory (tungstenite 0.30.0 / rustls 0.23.45):
//! - WebSocket owns FrameCodec BytesMut input, Vec output, one incomplete
//!   binary/text collector and one additional control Frame. A send owns a
//!   copied Message; receive can coexist with frame/collector and caller output.
//! - HTTP ReadBuffer owns its Vec plus a 4096-byte chunk; AttackCheck runs after
//!   extending it. HeaderMap separately owns up to 124 names/values and tables.
//! - TLS owns a deframer Vec, two outbound ChunkVecBuffer queues, inbound
//!   plaintext ChunkVecBuffer, current parsed handshake/state/configuration and
//!   certificate-chain/DER/OCSP owners. Chunk queues own VecDeque<Vec<u8>>;
//!   byte gates alone do not account for their per-chunk vector metadata.
//! - Inbound plaintext's 16-KiB gate is checked before another TLS read; a
//!   processed record/flight can overshoot it. Vec/BytesMut capacities may exceed
//!   logical lengths. Certificate pin verification follows parser allocations.
//! - This crate enables ring/std/tls12, without rustls certificate decompression
//!   features. Native policy disables session resumption, removing the default
//!   per-server eight-ticket cache, and selects no client certificate.
//!
//! The TCP fence bounds admitted input bytes and calls before these parsers,
//! preventing endless peer fragments from silently replenishing work. It does
//! not inspect private third-party allocation capacities. Consequently the
//! receipt below explicitly refuses a closed total; allocator observation or a
//! successful exchange cannot turn this partial inventory into such proof.
use super::*;
use std::cell::Cell;
const MESSAGE_BYTES: usize = 64 * 1024;
const WRITE_BYTES: usize = MESSAGE_BYTES + 32;
const TLS_OUTBOUND_BYTES: usize = 64 * 1024;

/// One independently admitted operation, including its TLS/HTTP handshake when
/// supplied at connection. Peer progress never extends or replenishes it.
pub struct NativeClientIoBudget {
    pub deadline: Instant,
    pub read_calls: u32,
    pub read_bytes: usize,
    pub write_calls: u32,
    pub write_bytes: usize,
}
impl NativeClientIoBudget {
    fn validate(&self) -> Result<(), SecureWebSocketError> {
        if self.deadline <= Instant::now()
            || self.read_calls == 0
            || self.read_bytes == 0
            || self.write_calls == 0
            || self.write_bytes == 0
        {
            return Err(SecureWebSocketError::InvalidConfiguration);
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NativeClientIoRefusal {
    Deadline,
    ReadCalls,
    ReadBytes,
    WriteCalls,
    WriteBytes,
}

/// Protocol and directly owned inline facts only. `whole_managed_backing_bytes`
/// is intentionally None: TLS certificate/chunk/parser metadata and allocator
/// capacity are not proved by byte limits or by an observed successful run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeClientLimitsReceipt {
    pub client_inline_bytes: usize,
    pub websocket_message_bytes: usize,
    pub websocket_frame_bytes: usize,
    pub websocket_read_chunk_bytes: usize,
    pub websocket_write_bytes: usize,
    pub tls_outbound_bytes_each: usize,
    pub tls_handshake_deframer_logical_bytes: usize,
    pub http_handshake_logical_bytes_with_failed_read: usize,
    pub http_header_lines: usize,
    pub session_resumption_disabled: bool,
    pub whole_managed_backing_bytes: Option<usize>,
}
pub fn native_client_limits() -> NativeClientLimitsReceipt {
    NativeClientLimitsReceipt {
        client_inline_bytes: core::mem::size_of::<SecureWebSocketClientLine>(),
        websocket_message_bytes: MESSAGE_BYTES,
        websocket_frame_bytes: MESSAGE_BYTES,
        websocket_read_chunk_bytes: MESSAGE_BYTES,
        websocket_write_bytes: WRITE_BYTES,
        tls_outbound_bytes_each: TLS_OUTBOUND_BYTES,
        tls_handshake_deframer_logical_bytes: 65_535,
        http_handshake_logical_bytes_with_failed_read: 65_536 + 4096,
        http_header_lines: 124,
        session_resumption_disabled: true,
        whole_managed_backing_bytes: None,
    }
}
struct Fence {
    budget: NativeClientIoBudget,
    failed: Option<NativeClientIoRefusal>,
}
pub(super) struct ClientTcpStream {
    stream: TcpStream,
    fence: Option<Fence>,
    read_timeout: Cell<Option<Duration>>,
    write_timeout: Option<Duration>,
    io_deadline: Option<Instant>,
}
impl ClientTcpStream {
    fn new(stream: TcpStream, timeout: Duration, budget: Option<NativeClientIoBudget>) -> Self {
        Self {
            stream,
            fence: budget.map(|budget| Fence {
                budget,
                failed: None,
            }),
            read_timeout: Cell::new(Some(timeout)),
            write_timeout: Some(timeout),
            io_deadline: None,
        }
    }
    pub(super) fn set_read_timeout(&self, timeout: Option<Duration>) -> std::io::Result<()> {
        self.stream.set_read_timeout(timeout)?;
        self.read_timeout.set(timeout);
        Ok(())
    }
    fn tighten_io_deadline(&mut self, deadline: Instant) {
        self.io_deadline = Some(
            self.io_deadline
                .map_or(deadline, |prior| prior.min(deadline)),
        );
    }
    fn refuse(&mut self, why: NativeClientIoRefusal) -> std::io::Error {
        if let Some(fence) = self.fence.as_mut() {
            fence.failed = Some(why);
        }
        let _ = self.stream.shutdown(Shutdown::Both);
        std::io::Error::new(
            if why == NativeClientIoRefusal::Deadline {
                ErrorKind::TimedOut
            } else {
                ErrorKind::Other
            },
            "native TLS/WebSocket operation fence exhausted",
        )
    }
    fn allowance(&mut self, read: bool) -> std::io::Result<(usize, Option<Duration>)> {
        let configured = if read {
            self.read_timeout.get()
        } else {
            self.write_timeout
        };
        let now = Instant::now();
        let timeout = match self.io_deadline {
            Some(deadline) if deadline <= now => {
                return Err(self.refuse(NativeClientIoRefusal::Deadline))
            }
            Some(deadline) => {
                let remaining = deadline.duration_since(now);
                Some(configured.map_or(remaining, |prior| prior.min(remaining)))
            }
            None => None,
        };
        let Some(fence) = self.fence.as_ref() else {
            return Ok((usize::MAX, timeout));
        };
        let reason = if let Some(failed) = fence.failed {
            Some(failed)
        } else if Instant::now() >= fence.budget.deadline {
            Some(NativeClientIoRefusal::Deadline)
        } else if read && fence.budget.read_calls == 0 {
            Some(NativeClientIoRefusal::ReadCalls)
        } else if read && fence.budget.read_bytes == 0 {
            Some(NativeClientIoRefusal::ReadBytes)
        } else if !read && fence.budget.write_calls == 0 {
            Some(NativeClientIoRefusal::WriteCalls)
        } else if !read && fence.budget.write_bytes == 0 {
            Some(NativeClientIoRefusal::WriteBytes)
        } else {
            None
        };
        if let Some(reason) = reason {
            return Err(self.refuse(reason));
        }
        let fence = self.fence.as_mut().expect("validated native fence");
        let bytes = if read {
            fence.budget.read_calls -= 1;
            fence.budget.read_bytes
        } else {
            fence.budget.write_calls -= 1;
            fence.budget.write_bytes
        };
        let remaining = fence
            .budget
            .deadline
            .saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(self.refuse(NativeClientIoRefusal::Deadline));
        }
        let limit = timeout.or(configured);
        Ok((
            bytes,
            Some(limit.map_or(remaining, |prior| prior.min(remaining))),
        ))
    }
    fn after_io(&mut self, read: bool, bytes: usize) -> std::io::Result<()> {
        if self.io_deadline.is_some_and(|end| Instant::now() >= end) {
            return Err(self.refuse(NativeClientIoRefusal::Deadline));
        }
        if let Some(fence) = self.fence.as_mut() {
            if read {
                fence.budget.read_bytes -= bytes;
            } else {
                fence.budget.write_bytes -= bytes;
            }
            if Instant::now() >= fence.budget.deadline {
                return Err(self.refuse(NativeClientIoRefusal::Deadline));
            }
        }
        Ok(())
    }
}
impl Read for ClientTcpStream {
    fn read(&mut self, output: &mut [u8]) -> std::io::Result<usize> {
        if output.is_empty() {
            return Ok(0);
        }
        let (bytes, timeout) = self.allowance(true)?;
        if let Some(timeout) = timeout {
            self.stream.set_read_timeout(Some(timeout))?;
        }
        let length = output.len().min(bytes);
        let result = self.stream.read(&mut output[..length]);
        self.after_io(true, result.as_ref().copied().unwrap_or(0))?;
        result
    }
}
impl Write for ClientTcpStream {
    fn write(&mut self, input: &[u8]) -> std::io::Result<usize> {
        if input.is_empty() {
            return Ok(0);
        }
        let (bytes, timeout) = self.allowance(false)?;
        if let Some(timeout) = timeout {
            self.stream.set_write_timeout(Some(timeout))?;
        }
        let result = self.stream.write(&input[..input.len().min(bytes)]);
        self.after_io(false, result.as_ref().copied().unwrap_or(0))?;
        result
    }
    fn flush(&mut self) -> std::io::Result<()> {
        // TCP flush has no wire work; it must still observe terminal/deadline
        // state, without spending a nonexistent write or replenishing budgets.
        if self.io_deadline.is_some_and(|end| Instant::now() >= end) {
            return Err(self.refuse(NativeClientIoRefusal::Deadline));
        }
        if let Some(fence) = self.fence.as_ref() {
            if let Some(reason) = fence.failed {
                return Err(self.refuse(reason));
            }
            if Instant::now() >= fence.budget.deadline {
                return Err(self.refuse(NativeClientIoRefusal::Deadline));
            }
        }
        self.stream.flush()
    }
}

impl SecureWebSocketClientLine {
    pub fn connect_pinned(
        address: SocketAddr,
        url: &str,
        server_identity: &str,
        binding: [u8; 32],
        timeout: Duration,
        maximum_message_bytes: u32,
    ) -> Result<Self, SecureWebSocketError> {
        Self::connect_client(
            address,
            url,
            server_identity,
            binding,
            timeout,
            usize::try_from(maximum_message_bytes)
                .map_err(|_| SecureWebSocketError::InvalidConfiguration)?,
            None,
        )
    }
    /// Native preparation only. IO limits are supplied by independent Root
    /// policy before constructing any socket, TLS or WebSocket state.
    pub fn connect_native_pinned(
        address: SocketAddr,
        url: &str,
        server_identity: &str,
        binding: [u8; 32],
        timeout: Duration,
        budget: NativeClientIoBudget,
    ) -> Result<Self, SecureWebSocketError> {
        budget.validate()?;
        Self::connect_client(
            address,
            url,
            server_identity,
            binding,
            timeout,
            MESSAGE_BYTES,
            Some(budget),
        )
    }
    fn connect_client(
        address: SocketAddr,
        url: &str,
        server_identity: &str,
        binding: [u8; 32],
        timeout: Duration,
        maximum_message_bytes: usize,
        budget: Option<NativeClientIoBudget>,
    ) -> Result<Self, SecureWebSocketError> {
        if maximum_message_bytes == 0
            || timeout.is_zero()
            || address.ip().is_unspecified()
            || binding == [0; 32]
            || !url.starts_with("wss://")
        {
            return Err(SecureWebSocketError::InvalidConfiguration);
        }
        let request = url
            .into_client_request()
            .map_err(|_| SecureWebSocketError::InvalidConfiguration)?;
        if request.uri().host() != Some(server_identity) {
            return Err(SecureWebSocketError::InvalidConfiguration);
        }
        let server_name = ServerName::try_from(server_identity.to_owned())
            .map_err(|_| SecureWebSocketError::InvalidConfiguration)?;
        let provider = rustls::crypto::ring::default_provider();
        let verifier = PinnedServerCertificate {
            binding_sha256: binding,
            supported: provider.signature_verification_algorithms,
        };
        let mut config = ClientConfig::builder_with_provider(provider.into())
            .with_safe_default_protocol_versions()
            .map_err(|_| SecureWebSocketError::Tls)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_no_client_auth();
        let native = budget.is_some();
        if native {
            config.resumption = rustls::client::Resumption::disabled();
        }
        let connect_timeout = if let Some(budget) = budget.as_ref() {
            let remaining = budget.deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Err(SecureWebSocketError::Transport(ErrorKind::TimedOut));
            }
            timeout.min(remaining)
        } else {
            timeout
        };
        let stream = TcpStream::connect_timeout(&address, connect_timeout)
            .map_err(|e| SecureWebSocketError::Transport(e.kind()))?;
        stream
            .set_nodelay(true)
            .map_err(|e| SecureWebSocketError::Transport(e.kind()))?;
        stream
            .set_read_timeout(Some(timeout))
            .map_err(|e| SecureWebSocketError::Transport(e.kind()))?;
        stream
            .set_write_timeout(Some(timeout))
            .map_err(|e| SecureWebSocketError::Transport(e.kind()))?;
        let mut connection = ClientConnection::new(Arc::new(config), server_name)
            .map_err(|_| SecureWebSocketError::Tls)?;
        if native {
            connection.set_buffer_limit(Some(TLS_OUTBOUND_BYTES));
        }
        let tls = StreamOwned::new(connection, ClientTcpStream::new(stream, timeout, budget));
        let (socket, _) = tungstenite::client::client_with_config(
            url,
            tls,
            Some(bounded_config(maximum_message_bytes)?),
        )
        .map_err(|_| SecureWebSocketError::Handshake)?;
        Ok(Self {
            socket,
            maximum_message_bytes,
        })
    }
    pub fn send_binary(&mut self, bytes: &[u8]) -> Result<(), SecureWebSocketError> {
        if bytes.len() > self.maximum_message_bytes {
            return Err(SecureWebSocketError::OversizedMessage);
        }
        self.socket
            .send(Message::Binary(bytes.to_vec().into()))
            .map_err(map_socket_error)
    }
    pub fn receive_binary(&mut self, output: &mut [u8]) -> Result<usize, SecureWebSocketError> {
        receive_binary(&mut self.socket, self.maximum_message_bytes, output)
    }
    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> Result<(), SecureWebSocketError> {
        self.socket
            .get_ref()
            .sock
            .set_read_timeout(timeout)
            .map_err(|e| SecureWebSocketError::Transport(e.kind()))
    }
    /// Narrow the remaining socket I/O window for the original connection.
    pub fn tighten_io_deadline(&mut self, deadline: Instant) {
        self.socket.get_mut().sock.tighten_io_deadline(deadline);
    }
    pub fn close(&mut self) -> Result<(), SecureWebSocketError> {
        close(&mut self.socket)
    }
    pub fn native_limits_receipt(&self) -> Option<NativeClientLimitsReceipt> {
        self.socket
            .get_ref()
            .sock
            .fence
            .as_ref()
            .map(|_| native_client_limits())
    }
    pub fn native_io_refusal(&self) -> Option<NativeClientIoRefusal> {
        self.socket
            .get_ref()
            .sock
            .fence
            .as_ref()
            .and_then(|fence| fence.failed)
    }
    /// # Safety
    /// Root must have ended the previous admitted operation and independently
    /// admitted this next operation's IO/work/backing. Never renew from bytes,
    /// protocol fragments, read retries, or a foreground polling loop. A failed
    /// fence cannot be revived, and ordinary clients cannot acquire one here.
    pub unsafe fn renew_native_operation_for_preparation(
        &mut self,
        budget: NativeClientIoBudget,
    ) -> Result<(), SecureWebSocketError> {
        budget.validate()?;
        let fence = self
            .socket
            .get_mut()
            .sock
            .fence
            .as_mut()
            .ok_or(SecureWebSocketError::InvalidConfiguration)?;
        if fence.failed.is_some() {
            return Err(SecureWebSocketError::InvalidConfiguration);
        }
        fence.budget = budget;
        Ok(())
    }
}
#[cfg(test)]
mod tests;
