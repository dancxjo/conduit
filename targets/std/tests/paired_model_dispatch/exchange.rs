//! Bounded test traffic only. Both endpoint machines admit each wire frame.
use super::*;
use conduit_std_host::{
    pool_member_sessions::{PoolMemberSession, PoolMemberSessions},
    AdmittedLocalModelPoolMember,
};
use conduit_wire::{
    decode_session_frame, encode_session_frame_into, SessionMessage as Message,
    SessionTerminalDisposition,
};
use PoolMemberSessionDirection::{Input, Output};

pub(super) const REQUESTS: [&[u8]; 2] = [b"Name one planet.", b"Name one metal."];
type Bytes = Vec<u8>;
const ACCEPT: Message<'static> = Message::Accepted { sequence: 0 };
const DELIVER: Message<'static> = Message::Delivered { sequence: 0 };
const CLOSE: Message<'static> = Message::InputClosed { final_sequence: 1 };
const END: Message<'static> = Message::Terminal {
    disposition: SessionTerminalDisposition::Completed,
    final_sequence: 1,
};

fn port(
    sessions: &mut PoolMemberSessions,
    direction: PoolMemberSessionDirection,
) -> &mut PoolMemberSession {
    sessions
        .iter_mut()
        .find(|s| s.direction == direction)
        .unwrap()
}
fn send(port: &mut PoolMemberSession, message: Message<'_>) -> Bytes {
    let binding = port.binding().clone();
    let frame = binding.frame(message);
    let max = binding.attachment.limits.maximum_frame_bytes;
    let mut bytes = vec![0; max as usize];
    let n = encode_session_frame_into(frame, &mut bytes, binding.limits.maximum_payload_bytes, max)
        .unwrap();
    port.machine_mut().admit_outbound(frame).unwrap();
    bytes.truncate(n);
    bytes
}
fn read<'a>(port: &mut PoolMemberSession, bytes: &'a [u8]) -> Message<'a> {
    let b = port.binding();
    let frame = decode_session_frame(
        bytes,
        b.limits.maximum_payload_bytes,
        b.attachment.limits.maximum_frame_bytes,
    )
    .unwrap();
    port.machine_mut().admit_inbound(frame).unwrap();
    frame.message
}
fn value<'a>(port: &mut PoolMemberSession, bytes: &'a [u8]) -> &'a [u8] {
    let Message::Offered {
        sequence: 0,
        payload,
    } = read(port, bytes)
    else {
        panic!("missing first value")
    };
    payload
}

fn execute(
    host: &mut StdHost,
    member: &mut AdmittedLocalModelPoolMember,
    request: &Bytes,
) -> (u64, [Bytes; 3]) {
    let input = port(member.sessions_mut(), Input);
    let payload = value(input, request);
    assert!(REQUESTS.contains(&payload));
    let accepted = send(input, ACCEPT);
    let mut output = Vec::with_capacity(4096);
    let terminal = host.execute_local_model_pool_member(member, payload, &mut output);
    assert_eq!(terminal, LocalModelAdapterTerminal::Produced);
    assert!(member.operation_started());
    let work = member.prepare_completed_work().unwrap();
    assert_eq!(work.input_digest(), pool_operation_input_digest(payload));
    assert_eq!(work.output_bytes() as usize, output.len());
    assert_eq!(work.elapsed().scale(), TemporalScale::Microseconds);
    (
        work.elapsed().ticks(),
        [
            accepted,
            send(port(member.sessions_mut(), Input), DELIVER),
            send(
                port(member.sessions_mut(), Output),
                Message::Offered {
                    sequence: 0,
                    payload: &output,
                },
            ),
        ],
    )
}

fn deliver(sessions: &mut PoolMemberSessions, response: &[Bytes; 3], request: &[u8]) -> [Bytes; 4] {
    let input = port(sessions, Input);
    assert_eq!(read(input, &response[0]), ACCEPT);
    assert_eq!(read(input, &response[1]), DELIVER);
    let close = send(input, CLOSE);
    let end = send(input, END);
    let output = port(sessions, Output);
    let result: conduit_ai::ModelDerivedResult =
        serde_json::from_slice(value(output, &response[2])).unwrap();
    result
        .validate(&conduit_ai::llm_contract(conduit_ai::LLM_GENERATE_KIND).unwrap())
        .unwrap();
    assert_eq!(
        result.disposition,
        conduit_ai::ModelResultDisposition::Produced
    );
    assert_eq!(result.accounting.input_bytes, request.len() as u64);
    assert!(!result.payload.is_empty());
    println!(
        "delivered input_bytes={} result_bytes={}",
        request.len(),
        result.payload.len()
    );
    [close, end, send(output, ACCEPT), send(output, DELIVER)]
}
fn finish(sessions: &mut PoolMemberSessions, acks: &[Bytes; 4]) -> [Bytes; 3] {
    let input = port(sessions, Input);
    assert_eq!(read(input, &acks[0]), CLOSE);
    assert_eq!(read(input, &acks[1]), END);
    let end = send(input, END);
    let output = port(sessions, Output);
    assert_eq!(read(output, &acks[2]), ACCEPT);
    assert_eq!(read(output, &acks[3]), DELIVER);
    [end, send(output, CLOSE), send(output, END)]
}
fn close(sessions: &mut PoolMemberSessions, terminal: &[Bytes; 3]) -> Bytes {
    assert_eq!(read(port(sessions, Input), &terminal[0]), END);
    let output = port(sessions, Output);
    assert_eq!(read(output, &terminal[1]), CLOSE);
    assert_eq!(read(output, &terminal[2]), END);
    let end = send(output, END);
    assert!(sessions.iter().all(|s| s.machine().completed_terminal()));
    end
}
fn retire(sessions: &mut PoolMemberSessions, end: &Bytes) {
    assert_eq!(read(port(sessions, Output), end), END);
    assert!(sessions.iter().all(|s| s.machine().completed_terminal()));
}

pub(super) fn worker(host: &mut StdHost, member: &mut AdmittedLocalModelPoolMember) {
    emit(&execute(host, member, &receive()));
    emit(&finish(member.sessions_mut(), &receive()));
    retire(member.sessions_mut(), &receive());
}

pub(super) fn run(
    consumers: &mut [PoolMemberSessions],
    members: &mut [AdmittedLocalModelPoolMember],
    mut workers: Option<&mut [StdHost; 2]>,
) {
    let requests = [0, 1].map(|i| {
        send(
            port(&mut consumers[i], Input),
            Message::Offered {
                sequence: 0,
                payload: REQUESTS[i],
            },
        )
    });
    let start = std::time::Instant::now();
    if workers.is_none() {
        for request in &requests {
            emit(request);
        }
    }
    let mut durations = [0u64; 2];
    let acks = [0, 1].map(|i| {
        let (elapsed, result) = if let Some(pair) = workers.as_mut() {
            execute(&mut pair[i], &mut members[i], &requests[i])
        } else {
            receive()
        };
        durations[i] = elapsed;
        deliver(&mut consumers[i], &result, REQUESTS[i])
    });
    let enclosing = start.elapsed().as_micros();
    if workers.is_none() {
        // Both adapter calls are contained in this coordinator interval.
        // Compare durations only. Host absolute clock origins differ.
        let sum = durations.iter().copied().map(u128::from).sum::<u128>();
        println!(
            "adapter_us={durations:?} enclosing_us={enclosing} overlap_lower_bound_us={}",
            sum.saturating_sub(enclosing)
        );
        for ack in &acks {
            emit(ack);
        }
    }
    let ends = [0, 1].map(|i| {
        let terminal = if workers.is_some() {
            finish(members[i].sessions_mut(), &acks[i])
        } else {
            receive()
        };
        close(&mut consumers[i], &terminal)
    });
    if workers.is_none() {
        for end in &ends {
            emit(end);
        }
    } else {
        for (member, end) in members.iter_mut().zip(&ends) {
            retire(member.sessions_mut(), end);
        }
    }
}
