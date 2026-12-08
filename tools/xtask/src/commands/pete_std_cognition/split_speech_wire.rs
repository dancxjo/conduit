//! Framed test transport on the local loopback interface.
use conduit_kernel::RemoteEndpointId;
use conduit_std_host::AdmittedRemoteFragment;
use conduit_wire::{decode_session_frame, SessionMessage};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    time::Duration,
};

const FRAME_BYTES: usize = 8_192;

pub(super) struct FixtureLink {
    source: TcpStream,
    sink: TcpStream,
    outbound: [u8; FRAME_BYTES],
    inbound: [u8; FRAME_BYTES],
}

impl FixtureLink {
    pub(super) fn connect_loopback() -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let source = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (sink, _) = listener.accept().unwrap();
        for stream in [&source, &sink] {
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            stream.set_write_timeout(Some(Duration::from_secs(2))).unwrap();
            stream.set_nodelay(true).unwrap();
        }
        Self { source, sink, outbound: [0; FRAME_BYTES], inbound: [0; FRAME_BYTES] }
    }

    pub(super) fn forward(
        &mut self,
        sender: &mut AdmittedRemoteFragment,
        source: RemoteEndpointId,
        receiver: &mut AdmittedRemoteFragment,
        sink: RemoteEndpointId,
        message: Option<SessionMessage<'_>>,
    ) -> SessionMessage<'_> {
        Self::exchange(
            (&mut self.source, &mut self.sink),
            (&mut self.outbound, &mut self.inbound),
            (sender, source),
            (receiver, sink),
            message,
        )
    }

    pub(super) fn reverse(
        &mut self,
        sender: &mut AdmittedRemoteFragment,
        sink: RemoteEndpointId,
        receiver: &mut AdmittedRemoteFragment,
        source: RemoteEndpointId,
        message: Option<SessionMessage<'_>>,
    ) -> SessionMessage<'_> {
        Self::exchange(
            (&mut self.sink, &mut self.source),
            (&mut self.outbound, &mut self.inbound),
            (sender, sink),
            (receiver, source),
            message,
        )
    }

    fn exchange<'a>(
        (send, recv): (&mut TcpStream, &mut TcpStream),
        (outbound, inbound): (&mut [u8], &'a mut [u8]),
        (sender, send_endpoint): (&mut AdmittedRemoteFragment, RemoteEndpointId),
        (receiver, recv_endpoint): (&mut AdmittedRemoteFragment, RemoteEndpointId),
        message: Option<SessionMessage<'_>>,
    ) -> SessionMessage<'a> {
        let sender = sender.sessions_mut().get_mut(send_endpoint).unwrap();
        let length = match message {
            Some(message) => sender.encode_outbound(message, outbound).unwrap(),
            None => sender.encode_outbound_hello(outbound).unwrap(),
        };
        send.write_all(&(length as u32).to_be_bytes()).unwrap();
        send.write_all(&outbound[..length]).unwrap();

        let mut prefix = [0; 4];
        recv.read_exact(&mut prefix).unwrap();
        let length = u32::from_be_bytes(prefix) as usize;
        assert!((1..=inbound.len()).contains(&length));
        recv.read_exact(&mut inbound[..length]).unwrap();
        let receiver = receiver.sessions_mut().get_mut(recv_endpoint).unwrap();
        let decoded = decode_session_frame(
            &inbound[..length],
            receiver.binding().limits.maximum_payload_bytes,
            receiver.binding().attachment.limits.maximum_frame_bytes,
        )
        .unwrap();
        let message = decoded.message;
        receiver.machine_mut().admit_inbound(decoded).unwrap();
        message
    }
}
