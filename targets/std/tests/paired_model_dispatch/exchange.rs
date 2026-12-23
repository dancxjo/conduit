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

pub(super) const REQUESTS: [&[u8]; 2] = [b"Explain in two sentences how a telescope focuses light. Compare a lens with a curved mirror and describe the role of each optical surface.", b"Name one metal."];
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
    let planned = work.realization();
    let digest = planned
        .artifact_id
        .as_str()
        .strip_prefix(format!("{}/", conduit_ai::LOCAL_MODEL_ARTIFACT).as_str())
        .unwrap();
    let result: conduit_ai::ModelDerivedResult = serde_json::from_slice(&output).unwrap();
    assert_eq!(
        result.implementation_identity,
        format!("{}/{digest}", planned.implementation_id.as_str())
    );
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
    let id = host.advertisement().host_id.clone();
    let (elapsed, frames) = execute(host, member, &receive());
    emit(&(&id, Reply::Result(elapsed, frames)));
    emit(&(
        &id,
        Reply::Terminal(finish(member.sessions_mut(), &receive())),
    ));
    retire(member.sessions_mut(), &receive());
}

pub(super) fn run(
    consumers: &mut [PoolMemberSessions],
    mut members: Vec<AdmittedLocalModelPoolMember>,
    workers: Option<&mut [StdHost; 2]>,
    hosts: &[HostAdvertisement; 3],
    by_host: [&[u8]; 2],
    mut release: impl FnMut(usize),
) -> [u64; 2] {
    let mut durations = [0; 2];
    let requests = [0, 1].map(|i| {
        send(
            port(&mut consumers[i], Input),
            Message::Offered {
                sequence: 0,
                payload: by_host[i],
            },
        )
    });
    if let Some(pair) = workers {
        // Complete the second assignment first, including both terminal frames.
        let mut order = CompletionOrder::default();
        for worker in [2, 1] {
            let i = order.accept(hosts, &hosts[worker].host_id).unwrap();
            let (elapsed, result) = execute(&mut pair[i], &mut members[i], &requests[i]);
            durations[i] = elapsed;
            let ack = deliver(&mut consumers[i], &result, by_host[i]);
            let terminal = finish(members[i].sessions_mut(), &ack);
            let end = close(&mut consumers[i], &terminal);
            retire(members[i].sessions_mut(), &end);
            // Reverse order keeps the remaining member at its original index.
            pair[i]
                .release_local_model_pool_member(members.pop().unwrap())
                .unwrap();
            release(i);
            assert!(order.accept(hosts, &hosts[worker].host_id).is_none());
        }
        assert!(order.accept(hosts, &hosts[0].host_id).is_none());
        return durations;
    }
    let start = std::time::Instant::now();
    for request in &requests {
        emit(request);
    }

    let mut results = CompletionOrder::default();
    let mut terminals = CompletionOrder::default();
    let mut enclosing = 0;
    let mut releases = CompletionOrder::default();
    for _ in 0..6 {
        let (id, reply): (HostId, Reply) = receive();
        match reply {
            Reply::Result(elapsed, result) => {
                let i = results
                    .accept(hosts, &id)
                    .expect("unexpected or repeated result");
                durations[i] = elapsed;
                let ack = deliver(&mut consumers[i], &result, by_host[i]);
                enclosing = start.elapsed().as_micros();
                println!("worker={} delivered_us={enclosing}", id.as_str());
                emit(&ack);
            }
            Reply::Released => {
                let i = releases
                    .accept(hosts, &id)
                    .expect("unexpected or repeated release");
                assert!(terminals.seen[i], "release before terminal");
                release(i);
                println!(
                    "worker={} released_us={}",
                    id.as_str(),
                    start.elapsed().as_micros()
                );
            }
            Reply::Terminal(terminal) => {
                let i = terminals
                    .accept(hosts, &id)
                    .expect("unexpected or repeated terminal");
                assert!(results.seen[i], "terminal before its result");
                emit(&close(&mut consumers[i], &terminal));
                println!(
                    "worker={} closed_us={}",
                    id.as_str(),
                    start.elapsed().as_micros()
                );
            }
        }
    }
    assert_eq!(releases.seen, [true; 2]);
    // Adapter calls are contained in this interval. Compare durations only.
    let sum = durations.iter().copied().map(u128::from).sum::<u128>();
    println!(
        "adapter_us={durations:?} enclosing_us={enclosing} overlap_lower_bound_us={}",
        sum.saturating_sub(enclosing)
    );
    durations
}

#[derive(Serialize, Deserialize)]
pub(super) enum Reply {
    Released,
    Result(u64, [Bytes; 3]),
    Terminal([Bytes; 3]),
}

#[derive(Default)]
struct CompletionOrder {
    seen: [bool; 2],
}
impl CompletionOrder {
    fn accept(&mut self, hosts: &[HostAdvertisement; 3], id: &HostId) -> Option<usize> {
        let i = hosts[1..].iter().position(|host| host.host_id == *id)?;
        (!std::mem::replace(&mut self.seen[i], true)).then_some(i)
    }
}
