//! Offer each checked chunk on the original output Cord, with one transfer in flight.
use super::*;
use conduit_ai::GeneratedTextFlowTerminal;
use conduit_std_host::{
    hosted_local_model::LocalModelStreamStep, pool_member_sessions::PoolMemberSession,
};
use conduit_wire::{SessionIdentity, SessionTerminalDisposition, SessionTransferCheckpoint};

pub(super) fn begin(
    host: &mut StdHost,
    member: &mut AdmittedLocalModelPoolMember,
    identity: SessionIdentity<'_>,
    sequence: u64,
    payload: &[u8],
    responses: &mut Vec<Vec<u8>>,
) -> Result<(), String> {
    let input = member
        .sessions_mut()
        .session_for_binding_mut(&identity)
        .ok_or("pool member stream input session is absent")?;
    responses.push(pool_member_response(
        input,
        SessionMessage::Accepted { sequence },
    )?);
    let step = match host.begin_local_model_pool_stream(member, payload) {
        Ok(step) => step,
        Err(_) => {
            host.cancel_local_model_pool_stream(member);
            return abort(
                member.sessions_mut(),
                SessionMessage::Failed { code: 70 },
                responses,
            );
        }
    };
    let input = member
        .sessions_mut()
        .session_for_binding_mut(&identity)
        .ok_or("pool member stream input session is absent")?;
    responses.push(pool_member_response(
        input,
        SessionMessage::Delivered { sequence },
    )?);
    publish(host, member, step, responses)
}

pub(in crate::durable_host_control) fn poll_admitted_pool_stream(
    host: &mut StdHost,
    member: &mut AdmittedLocalModelPoolMember,
) -> Result<DurableRemoteExchange, String> {
    let mut responses = Vec::new();
    if member.stream_is_active() {
        let output = output_session(member.sessions_mut())?;
        if output.machine().is_active()
            && output.machine().checkpoint().transfer == SessionTransferCheckpoint::None
        {
            if member.undelivered_chunk().is_some() {
                offer_retained(host, member, &mut responses)?;
            } else {
                let step = host.poll_local_model_pool_stream(member)?;
                publish(host, member, step, &mut responses)?;
            }
        }
    }
    let active = if member.stream_is_active() {
        let output = output_session(member.sessions_mut())?;
        output.machine().is_active()
            && output.machine().checkpoint().transfer == SessionTransferCheckpoint::None
    } else {
        false
    };
    Ok(DurableRemoteExchange { responses, active })
}

fn output_session(sessions: &mut PoolMemberSessions) -> Result<&mut PoolMemberSession, String> {
    sessions
        .iter_mut()
        .find(|session| session.direction == PoolMemberSessionDirection::Output)
        .ok_or_else(|| "pool member stream output session is absent".into())
}

fn publish(
    host: &mut StdHost,
    member: &mut AdmittedLocalModelPoolMember,
    step: Option<LocalModelStreamStep>,
    responses: &mut Vec<Vec<u8>>,
) -> Result<(), String> {
    match step {
        None => Ok(()),
        Some(LocalModelStreamStep::Chunk(chunk)) => {
            member.retain_undelivered_chunk(chunk)?;
            offer_retained(host, member, responses)
        }
        Some(LocalModelStreamStep::Terminal(evidence)) => match evidence.terminal() {
            GeneratedTextFlowTerminal::Completed => {
                complete_stream_output(member.sessions_mut(), responses)
            }
            GeneratedTextFlowTerminal::Cancelled => abort(
                member.sessions_mut(),
                SessionMessage::Cancelled { code: 72 },
                responses,
            ),
            terminal => {
                let code = match terminal {
                    GeneratedTextFlowTerminal::ProviderLost => 74,
                    GeneratedTextFlowTerminal::OutputBoundExhausted => 76,
                    _ => 71,
                };
                abort(
                    member.sessions_mut(),
                    SessionMessage::Failed { code },
                    responses,
                )
            }
        },
    }
}

fn offer_retained(
    host: &mut StdHost,
    member: &mut AdmittedLocalModelPoolMember,
    responses: &mut Vec<Vec<u8>>,
) -> Result<(), String> {
    let chunk = member
        .undelivered_chunk()
        .ok_or("pool stream lost its retained chunk")?;
    let sequence = *chunk.sequence();
    let mut storage = [0; conduit_ai::MAXIMUM_GENERATED_TEXT_CHUNK_VALUE_BYTES];
    let bytes = conduit_ai::encode_generated_text_chunk_into(chunk, &mut storage)
        .map_err(|error| format!("encode pool stream chunk: {error:?}"))?;
    let encoded = &storage[..bytes];
    let output = output_session(member.sessions_mut())?;
    if sequence != output.machine().next_sequence()
        || encoded.len() > output.binding().limits.maximum_payload_bytes as usize
    {
        host.cancel_local_model_pool_stream(member);
        return abort(
            member.sessions_mut(),
            SessionMessage::Failed { code: 76 },
            responses,
        );
    }
    responses.push(pool_member_response(
        output,
        SessionMessage::Offered {
            sequence,
            payload: encoded,
        },
    )?);
    Ok(())
}

pub(super) fn complete_stream_output(
    sessions: &mut PoolMemberSessions,
    responses: &mut Vec<Vec<u8>>,
) -> Result<(), String> {
    let output = output_session(sessions)?;
    let final_sequence = output.machine().next_sequence();
    responses.push(pool_member_response(
        output,
        SessionMessage::InputClosed { final_sequence },
    )?);
    complete(output, responses)?;
    complete_closed_input(sessions, responses)
}

pub(super) fn complete_closed_input(
    sessions: &mut PoolMemberSessions,
    responses: &mut Vec<Vec<u8>>,
) -> Result<(), String> {
    let output = output_session(sessions)?;
    if !output.machine().checkpoint().input_closed || !output.machine().local_terminal_sent() {
        return Ok(());
    }
    let input = sessions
        .iter_mut()
        .find(|session| session.direction == PoolMemberSessionDirection::Input)
        .ok_or("pool member stream input session is absent")?;
    if input.machine().is_active() && input.machine().checkpoint().input_closed {
        complete(input, responses)?;
    }
    Ok(())
}

fn complete(session: &mut PoolMemberSession, responses: &mut Vec<Vec<u8>>) -> Result<(), String> {
    let final_sequence = session.machine().next_sequence();
    responses.push(pool_member_response(
        session,
        SessionMessage::Terminal {
            disposition: SessionTerminalDisposition::Completed,
            final_sequence,
        },
    )?);
    Ok(())
}

pub(super) fn abort(
    sessions: &mut PoolMemberSessions,
    failure: SessionMessage<'_>,
    responses: &mut Vec<Vec<u8>>,
) -> Result<(), String> {
    let disposition = if matches!(failure, SessionMessage::Cancelled { .. }) {
        SessionTerminalDisposition::Cancelled
    } else {
        SessionTerminalDisposition::Failed
    };
    for session in sessions.iter_mut() {
        if !session.machine().startup_completed() || session.machine().local_terminal_sent() {
            continue;
        }
        responses.push(pool_member_response(session, failure)?);
        let final_sequence = session.machine().next_sequence();
        responses.push(pool_member_response(
            session,
            SessionMessage::Terminal {
                disposition,
                final_sequence,
            },
        )?);
    }
    Ok(())
}
