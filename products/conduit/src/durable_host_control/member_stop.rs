//! Authenticated stop, serialized with ordinary requests in the installed service.
use super::*;
use crate::durable_host::member_review::stop::{Command, Retirement};

pub(super) enum Phase {
    Unavailable,
    Listening,
    OwnerUncertain,
    Accepted(Box<Retirement>),
}

pub(super) fn lifecycle(runtime: &mut DurableHostRuntime, request: &Request) -> Option<Response> {
    match request {
        Request::RevokeMember {
            protocol, command, ..
        } => Some(withdrawal(runtime, *protocol, command).unwrap_or_else(|code| refused(&code))),
        Request::BodyMemberReview {
            protocol, status, ..
        } => Some(member_carrier_dispatch::review(runtime, *protocol, status)),
        Request::StopMember {
            protocol, command, ..
        } => Some(if *protocol == PROTOCOL {
            match accept(runtime, command) {
                Ok(reply) => reply,
                Err(code) => refused(code),
            }
        } else {
            refused("protocol")
        }),
        _ => None,
    }
}

fn accept(runtime: &mut DurableHostRuntime, command: &Command) -> Result<Response, &'static str> {
    let HostSource::Bare(host) = &runtime.host else {
        return Err("member-stop-requires-nonowner");
    };
    // A Boot may still hold the inert Crèche draft prepared before Join.
    // Its use is fenced by the committed membership. Check the binding and
    // pending Birth publication separately before accepting retirement.
    if !matches!(runtime.stop, Phase::Listening)
        || !host.member_resources_idle()
        || runtime.startup_member.is_some()
        || runtime.remote_fragment.is_some()
        || runtime.pending_worker_text.is_some()
        || runtime.pool_member.is_some()
        || runtime.residence.is_some()
        || runtime.body_renewal.is_some()
        || runtime.terminal_route.is_some()
        || runtime.mcp_route.is_some()
        || runtime.mcp_action_selection.is_some()
        || runtime.mcp_action_service_fatal.is_some()
        || runtime.selected_speech_equipment.is_some()
        || runtime.speech_worker.is_some()
        || runtime.speech_terminal.is_some()
        || runtime.owner_spoken_worker.is_some()
        || runtime.owner_spoken_terminal.is_some()
        || runtime.spoken_template_session.is_some()
    {
        return Err("member-stop-custody-retained");
    }
    let root = runtime
        .birth_root
        .as_deref()
        .ok_or("member-stop-missing-root")?;
    let actual = runtime.host.advertisement();
    let retirement = command.prepare(root, actual, &runtime.image_content_digest)?;
    let reply = Response::MemberStopAccepted {
        protocol: PROTOCOL,
        boot_id: actual.boot_id.clone(),
        process_id: std::process::id(),
    };
    runtime.stop = Phase::Accepted(Box::new(retirement));
    Ok(reply)
}

pub(crate) fn request(state: &Path, command: Command) -> Result<(), String> {
    let expected = command.identity();
    match body::call(
        state,
        Request::StopMember {
            protocol: PROTOCOL,
            token: body::token(state)?,
            command: Box::new(command),
        },
    )? {
        Response::MemberStopAccepted {
            protocol: PROTOCOL,
            boot_id,
            process_id,
        } if boot_id == expected.0 && process_id == expected.1 => Ok(()),
        Response::Refused { code, .. } => Err(code),
        _ => Err(CONTROL_OUTCOME_UNKNOWN.into()),
    }
}

use crate::durable_host::member_review::release::Withdrawal;
fn withdrawal(
    runtime: &mut DurableHostRuntime,
    protocol: u16,
    command: &Withdrawal,
) -> Result<Response, String> {
    if protocol != PROTOCOL
        || !matches!(runtime.stop, Phase::Listening)
        || runtime.startup_member_custody_retained()
        || runtime.remote_fragment.is_some()
        || runtime.pool_member.is_some()
        || runtime.body_renewal.is_some()
        || runtime.residence.is_some()
        || runtime.pending_worker_text.is_some()
        || runtime.terminal_route.is_some()
        || runtime.mcp_route.is_some()
        || runtime.speech_worker.is_some()
        || runtime.owner_spoken_worker.is_some()
    {
        return Err("member-revoke-owner-busy".into());
    }
    let HostSource::Body {
        owner,
        root,
        running: None,
        ..
    } = &mut runtime.host
    else {
        return Err("member-revoke-requires-idle-owner".into());
    };
    let request_sha256 = command.digest()?;
    let mut uncertain = false;
    let result = owner.withdraw_member(root, command, &mut uncertain);
    if uncertain {
        runtime.stop = Phase::OwnerUncertain;
    }
    let (revoked, revision) = result?;
    Ok(Response::MemberWithdrawal {
        protocol,
        request_sha256,
        revoked,
        revision,
    })
}
pub(crate) fn withdraw(state: &Path, command: Withdrawal) -> Result<(bool, u64), String> {
    let expected = command.digest()?;
    match body::call(
        state,
        Request::RevokeMember {
            protocol: PROTOCOL,
            token: body::token(state)?,
            command: Box::new(command),
        },
    )? {
        Response::MemberWithdrawal {
            protocol: PROTOCOL,
            request_sha256,
            revoked,
            revision,
        } if request_sha256 == expected => Ok((revoked, revision)),
        Response::Refused { code, .. } => Err(code),
        _ => Err(CONTROL_OUTCOME_UNKNOWN.into()),
    }
}
