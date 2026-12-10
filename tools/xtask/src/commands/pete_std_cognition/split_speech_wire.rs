//! Framed test transport on the local loopback interface.
use conduit_kernel::{scheduler::RemoteIngressOutcome, RemoteEndpointId};
use conduit_plan_lowering::lowering::RemoteCordDirection;
use conduit_std_host::AdmittedRemoteFragment;
use conduit_wire::{decode_session_frame, SessionMessage};
use std::{
    io::{Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    time::Duration,
};

const IO_CHUNK_BYTES: usize = 8_192;

pub(super) struct FixtureLink {
    source: TcpStream,
    sink: TcpStream,
    outbound: Box<[u8]>,
    inbound: Box<[u8]>,
}

impl FixtureLink {
    pub(super) fn connect_loopback(frame_bytes: usize) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let source = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (sink, _) = listener.accept().unwrap();
        for stream in [&source, &sink] {
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            stream.set_nodelay(true).unwrap();
        }
        Self {
            source,
            sink,
            outbound: vec![0; frame_bytes].into_boxed_slice(),
            inbound: vec![0; frame_bytes].into_boxed_slice(),
        }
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

        let mut prefix = [0; 4];
        recv.read_exact(&mut prefix).unwrap();
        let length = u32::from_be_bytes(prefix) as usize;
        assert!((1..=inbound.len()).contains(&length));
        for (send_chunk, recv_chunk) in outbound[..length]
            .chunks(IO_CHUNK_BYTES)
            .zip(inbound[..length].chunks_mut(IO_CHUNK_BYTES))
        {
            send.write_all(send_chunk).unwrap();
            recv.read_exact(recv_chunk).unwrap();
        }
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

pub(super) fn endpoint(
    play: &AdmittedRemoteFragment,
    direction: RemoteCordDirection,
) -> RemoteEndpointId {
    play.sessions()
        .iter()
        .find(|session| session.direction == direction)
        .unwrap()
        .endpoint
}

pub(super) fn connect(
    sender: &mut AdmittedRemoteFragment,
    egress: RemoteEndpointId,
    receiver: &mut AdmittedRemoteFragment,
    ingress: RemoteEndpointId,
) -> FixtureLink {
    let frame_bytes = sender
        .sessions()
        .get(egress)
        .unwrap()
        .binding()
        .attachment
        .limits
        .maximum_frame_bytes as usize;
    let mut wire = FixtureLink::connect_loopback(frame_bytes);
    wire.forward(sender, egress, receiver, ingress, None);
    wire.reverse(receiver, ingress, sender, egress, None);
    wire.forward(
        sender,
        egress,
        receiver,
        ingress,
        Some(SessionMessage::Ready),
    );
    wire.reverse(
        receiver,
        ingress,
        sender,
        egress,
        Some(SessionMessage::Ready),
    );
    wire
}

pub(super) fn close_cord(
    wire: &mut FixtureLink,
    sender: &mut AdmittedRemoteFragment,
    egress: RemoteEndpointId,
    receiver: &mut AdmittedRemoteFragment,
    ingress: RemoteEndpointId,
    final_sequence: u64,
) {
    let terminal = SessionMessage::InputClosed { final_sequence };
    assert_eq!(
        wire.forward(sender, egress, receiver, ingress, Some(terminal)),
        terminal
    );
    receiver.close_ingress(ingress).unwrap();
}

pub(super) fn transfer_pcm(
    wire: &mut FixtureLink,
    source: &mut AdmittedRemoteFragment,
    sink: &mut AdmittedRemoteFragment,
    egress: RemoteEndpointId,
    ingress: RemoteEndpointId,
    expected_sequence: u64,
    bound: u32,
    advance: impl FnMut(&mut AdmittedRemoteFragment) -> bool,
) -> bool {
    let Some(value) = source.next_egress(egress).unwrap() else {
        return false;
    };
    assert_eq!(value.sequence, expected_sequence);
    assert!(value.bytes.len() <= bound as usize);
    let offered = SessionMessage::Offered {
        sequence: value.sequence,
        payload: &value.bytes,
    };
    let SessionMessage::Offered { sequence, payload } =
        wire.forward(source, egress, sink, ingress, Some(offered))
    else {
        panic!("expected encoded PCM offer");
    };
    match sink.admit_ingress(ingress, sequence, payload).unwrap() {
        RemoteIngressOutcome::Accepted { sequence } if sequence == value.sequence => {
            let accepted = SessionMessage::Accepted { sequence };
            assert_eq!(
                wire.reverse(sink, ingress, source, egress, Some(accepted)),
                accepted
            );
            source.accept_egress(&value).unwrap();
            assert!(
                sink.drive_fixture_ingress_delivery(ingress, sequence, advance)
                    .unwrap(),
                "receiver must consume this PCM block before delivery acknowledgement"
            );
            let delivered = SessionMessage::Delivered { sequence };
            assert_eq!(
                wire.reverse(sink, ingress, source, egress, Some(delivered)),
                delivered
            );
            source.deliver_egress(&value).unwrap();
            true
        }
        RemoteIngressOutcome::Full { sequence } if sequence == value.sequence => {
            let pressure = SessionMessage::Pressure { sequence };
            assert_eq!(
                wire.reverse(sink, ingress, source, egress, Some(pressure)),
                pressure
            );
            false
        }
        other => panic!("unexpected PCM admission {other:?}"),
    }
}
