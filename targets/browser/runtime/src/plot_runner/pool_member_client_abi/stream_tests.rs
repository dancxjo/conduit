use super::*;
use conduit_core::{
    bind_active_play, BaseImplementationId, BaseInstanceId, BootId, ConnectionId, FragmentId,
    HostId, LinkBindingId, LinkEndpointId, LinkLimits, PlanId, PROTOCOL_VERSION,
};
use conduit_wire::{
    LineAttachment, SessionEndpointIdentity, SessionLimits, SessionTerminalDisposition,
};

fn session(
    direction: PoolMemberSessionDirection,
    source: &str,
    sink: &str,
    kind: &str,
) -> ClientSession {
    let plan_id = PlanId::from("test/pool-plan");
    let source_host = HostId::from(source);
    let source_boot = BootId::from(format!("{source}/boot"));
    let sink_host = HostId::from(sink);
    let sink_boot = BootId::from(format!("{sink}/boot"));
    let binding = SessionBinding {
        protocol_version: PROTOCOL_VERSION,
        source_active_play_id: bind_active_play(&plan_id, &source_host, &source_boot, 0)
            .active_play_id,
        sink_active_play_id: bind_active_play(&plan_id, &sink_host, &sink_boot, 0).active_play_id,
        plan_id,
        source_fragment_id: FragmentId::from(format!("{source}/fragment")),
        sink_fragment_id: FragmentId::from(format!("{sink}/fragment")),
        connection_id: ConnectionId::from(format!("{source}/{sink}/cord")),
        source: SessionEndpointIdentity {
            host_id: source_host.clone(),
            boot_id: source_boot.clone(),
        },
        sink: SessionEndpointIdentity {
            host_id: sink_host.clone(),
            boot_id: sink_boot.clone(),
        },
        value_kind: kind.into(),
        abnormal_kind: None,
        limits: SessionLimits {
            maximum_in_flight_items: 1,
            maximum_payload_bytes: 64,
            maximum_buffered_bytes: 64,
        },
        attachment: LineAttachment {
            line_id: format!("line/{source}/{sink}").into(),
            link_binding_id: LinkBindingId::from(format!("{source}/{sink}/binding")),
            base: BaseImplementationId::from("conduit.base/websocket-rfc6455@1"),
            base_instance_id: BaseInstanceId::from("fixture/websocket"),
            contract: conduit_core::LineContract {
                scope: conduit_core::LineScope::LocalNetwork,
                traffic_shape: conduit_core::LineTrafficShape::Message,
                duplex: conduit_core::LineDuplex::FullDuplex,
                ordering: conduit_core::LineOrdering::Ordered,
                reliability: conduit_core::LineReliability::Reliable,
                continuation: conduit_core::LineContinuation::None,
                security: conduit_core::LineSecurity::PlaintextNetwork,
            },
            source_host_id: source_host,
            source_boot_id: source_boot,
            source_endpoint_id: LinkEndpointId::from(format!("{source}/endpoint")),
            sink_host_id: sink_host,
            sink_boot_id: sink_boot,
            sink_endpoint_id: LinkEndpointId::from(format!("{sink}/endpoint")),
            limits: LinkLimits {
                maximum_in_flight_items: 1,
                maximum_payload_bytes: 64,
                maximum_buffered_bytes: 64,
                maximum_frame_bytes: 4096,
            },
        },
    };
    let role = match direction {
        PoolMemberSessionDirection::Input => SessionRole::Source,
        PoolMemberSessionDirection::Output => SessionRole::Sink,
    };
    let mut machine = SessionMachine::new(binding.clone(), role).unwrap();
    machine.admit_inbound(binding.hello_frame()).unwrap();
    machine.admit_outbound(binding.hello_frame()).unwrap();
    machine
        .admit_outbound(binding.frame(SessionMessage::Ready))
        .unwrap();
    machine
        .admit_inbound(binding.frame(SessionMessage::Ready))
        .unwrap();
    ClientSession {
        direction,
        binding,
        machine,
    }
}

fn receive(
    client: &mut PoolMemberClient,
    index: usize,
    message: SessionMessage<'_>,
) -> serde_json::Value {
    let binding = &client.sessions[index].binding;
    let encoded = encode(binding, binding.frame(message)).unwrap();
    exchange_frame(client, &encoded).unwrap();
    OUTPUT.with(|output| serde_json::from_slice(&output.borrow()).unwrap())
}

fn responses(value: &serde_json::Value) -> Vec<Vec<u8>> {
    serde_json::from_value(value["responses"].clone()).unwrap()
}

#[test]
fn selected_stream_delivers_ordered_chunks_and_completes_both_cords() {
    let input = session(
        PoolMemberSessionDirection::Input,
        "consumer",
        "worker",
        "fixture/request",
    );
    let output = session(
        PoolMemberSessionDirection::Output,
        "worker",
        "consumer",
        conduit_ai::GENERATED_TEXT_CHUNK_VALUE_KIND,
    );
    let mut client = PoolMemberClient {
        sessions: vec![input, output],
        streamed: true,
        prompt_offered: true,
        result_received: false,
    };
    let input = &mut client.sessions[0];
    input
        .machine
        .admit_outbound(input.binding.frame(SessionMessage::Offered {
            sequence: 0,
            payload: b"request",
        }))
        .unwrap();
    receive(&mut client, 0, SessionMessage::Accepted { sequence: 0 });
    let delivery = receive(&mut client, 0, SessionMessage::Delivered { sequence: 0 });
    let response = responses(&delivery);
    assert_eq!(response.len(), 1);
    assert!(matches!(
        decode_session_frame(&response[0], 64, 4096)
            .unwrap()
            .message,
        SessionMessage::InputClosed { final_sequence: 1 }
    ));
    for (sequence, text) in [(0, "first"), (1, " second")] {
        let chunk = conduit_ai::GeneratedTextChunk::new(sequence, text.to_owned()).unwrap();
        let bytes = conduit_ai::encode_generated_text_chunk(&chunk).unwrap();
        let result = receive(
            &mut client,
            1,
            SessionMessage::Offered {
                sequence,
                payload: &bytes,
            },
        );
        assert_eq!(
            serde_json::from_value::<Vec<u8>>(result["result"].clone()).unwrap(),
            bytes
        );
        let frames = responses(&result);
        assert_eq!(frames.len(), 2);
        assert!(
            matches!(decode_session_frame(&frames[0], 64, 4096).unwrap().message,
                         SessionMessage::Accepted { sequence: admitted } if admitted == sequence)
        );
        assert!(
            matches!(decode_session_frame(&frames[1], 64, 4096).unwrap().message,
                         SessionMessage::Delivered { sequence: delivered } if delivered == sequence)
        );
        assert_eq!(result["active"], true);
    }
    receive(
        &mut client,
        1,
        SessionMessage::InputClosed { final_sequence: 2 },
    );
    let terminal = |final_sequence| SessionMessage::Terminal {
        disposition: SessionTerminalDisposition::Completed,
        final_sequence,
    };
    assert_eq!(receive(&mut client, 1, terminal(2))["active"], true);
    assert_eq!(receive(&mut client, 0, terminal(1))["active"], false);
    assert!(client
        .sessions
        .iter()
        .all(|session| session.machine.completed_terminal()));
}
