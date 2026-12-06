//! One Recorder exchange on the already authenticated current-member carrier.
use super::*;
use conduit_core::{ActivePlayId, LinkBindingId};
use conduit_dht11_observation::recording::RecordingContext;

const SCHEMA: &str = "conduit.body/member-recording@1";
// JSON can expand one payload byte to six characters. The remaining space
// covers keys, schema, and the 64-byte signature represented as JSON numbers.
const MAXIMUM_PUBLISH_FRAME: usize =
    6 * conduit_dht11_observation::recording::MAXIMUM_CHUNK_BYTES + 512;

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum RecordingRequest {
    #[serde(rename = "RecordingBegin")]
    Begin {
        schema: String,
        producer_nonce: [u8; 32],
    },
    #[serde(rename = "RecordingPublish")]
    Publish {
        schema: String,
        payload: String,
        signature: Vec<u8>,
    },
    #[serde(rename = "RecordingRecover")]
    Recover {
        schema: String,
        payload: String,
        signature: Vec<u8>,
    },
}

#[derive(Deserialize, Serialize)]
#[serde(tag = "kind")]
enum RecordingResponse {
    #[serde(rename = "RecordingChallenge")]
    Challenge {
        schema: String,
        challenge: Box<conduit_body::CurrentMemberPayloadChallenge>,
        signature: Vec<u8>,
    },
    #[serde(rename = "RecordingAccepted")]
    Accepted {
        schema: String,
        play: ActivePlayId,
        signature: Vec<u8>,
    },
}

pub(super) fn serve_if_requested(
    line: &mut conduit_std_host::secure_websocket::SecureWebSocketLine,
    state: &Path,
    session: &LinkBindingId,
    expiry: u64,
    bytes: &[u8],
) -> Result<bool, String> {
    if bytes.len() > MAXIMUM_PUBLISH_FRAME {
        return Ok(false);
    }
    let (schema, producer_nonce) = match serde_json::from_slice(bytes) {
        Ok(RecordingRequest::Begin {
            schema,
            producer_nonce,
        }) => (schema, producer_nonce),
        Ok(RecordingRequest::Recover {
            schema,
            payload,
            signature,
        }) => {
            check_payload(&schema, &payload, &signature)?;
            if expiry <= current_time_millis()? {
                return Err("recording recovery carrier expired".into());
            }
            let (play, signature) = crate::durable_host_control::recover_recording(
                state,
                session.clone(),
                payload,
                signature,
            )?;
            send(
                line,
                &RecordingResponse::Accepted {
                    schema: SCHEMA.into(),
                    play,
                    signature: signature.to_vec(),
                },
            )?;
            return Ok(true);
        }
        _ => return Ok(false),
    };
    if schema != SCHEMA {
        return Err("recording request schema differs".into());
    }
    let (challenge, signature) =
        crate::durable_host_control::begin_recording(state, session.clone(), producer_nonce)?;
    send(
        line,
        &RecordingResponse::Challenge {
            schema: SCHEMA.into(),
            challenge: Box::new(challenge),
            signature: signature.to_vec(),
        },
    )?;
    let remaining = expiry.saturating_sub(current_time_millis()?).min(10_000);
    if remaining == 0 {
        return Err("recording carrier expired before publication".into());
    }
    line.set_read_timeout(Some(Duration::from_millis(remaining)))
        .map_err(|error| format!("set recording payload deadline: {error:?}"))?;
    let mut frame = vec![0; MAXIMUM_PUBLISH_FRAME];
    let size = line
        .receive_binary(&mut frame)
        .map_err(|error| format!("receive recording payload: {error:?}"))?;
    let RecordingRequest::Publish {
        schema,
        payload,
        signature,
    } = serde_json::from_slice(&frame[..size])
        .map_err(|error| format!("decode recording payload: {error}"))?
    else {
        return Err("expected exact recording publication".into());
    };
    check_payload(&schema, &payload, &signature)?;
    let remaining = expiry.saturating_sub(current_time_millis()?).min(5_000);
    if remaining == 0 {
        return Err("recording carrier expired before commit".into());
    }
    let (play, signature) = crate::durable_host_control::publish_recording(
        state,
        session.clone(),
        payload,
        signature,
        remaining,
    )?;
    send(
        line,
        &RecordingResponse::Accepted {
            schema: SCHEMA.into(),
            play,
            signature: signature.to_vec(),
        },
    )?;
    Ok(true)
}

fn check_payload(schema: &str, payload: &str, signature: &[u8]) -> Result<(), String> {
    if schema != SCHEMA
        || signature.len() != 64
        || payload.len() > conduit_dht11_observation::recording::MAXIMUM_CHUNK_BYTES
    {
        return Err("recording publication violates the carrier bounds".into());
    }
    Ok(())
}

/// Recover only a previously signed attempt on the explicitly selected route.
pub(super) fn recover_retained(
    state: &Path,
    credential: &conduit_body::MembershipCredential,
    actual: &conduit_core::HostAdvertisement,
    encounter: &super::MemberEncounter,
) -> Result<(), String> {
    use super::super::membership::{selected_owner_pin, RecordingResidence};
    let owner = selected_owner_pin(state)?;
    let timeout = super::return_client::validate_member_encounter(credential, actual, encounter)?;
    let residence = RecordingResidence::open(state)?;
    let (pending, attempt) = residence.reopen_signed_generation()?;
    attempt.verify_recovery_request(state, credential, actual, &pending)?;
    let candidate = &encounter.candidate;
    let mut line = SecureWebSocketClientLine::connect_pinned(
        super::route_address(&candidate.reachability)?,
        &candidate.reachability,
        &candidate.authentication.server_identity,
        candidate.authentication.transport_binding_sha256,
        timeout,
        MAXIMUM_ROUTE_FRAME_BYTES as u32,
    )
    .map_err(|error| format!("recording recovery TLS: {error:?}"))?;
    super::member_return::resume_current_member(
        state, credential, actual, encounter, &owner, &mut line,
    )?;
    send(
        &mut line,
        &RecordingRequest::Recover {
            schema: SCHEMA.into(),
            payload: pending.content().into(),
            signature: attempt.signature().to_vec(),
        },
    )?;
    let (play, signature) = receive_acceptance(&mut line)?;
    let verified = attempt
        .verify_recovered_acceptance(state, credential, actual, &pending, &play, &signature)?;
    residence.retire(&verified)
}

/// Send the exact locally selected producer generation. Loss leaves the
/// original generation resident, and the producer verifies the signed receipt
/// before releasing local custody.
#[allow(dead_code)] // The installed sampler will supply its sealed generation.
pub(in crate::durable_host) fn publish_pending(
    state: &Path,
    actual: &conduit_core::HostAdvertisement,
    encounter: &super::MemberEncounter,
    context: RecordingContext<'_>,
    pending: &conduit_dht11_observation::recording::PendingRecordingSnapshot,
    previous_retirement: Option<&conduit_core::BoundedResourceRef>,
) -> Result<ActivePlayId, String> {
    publish_pending_with_receipt(
        state,
        actual,
        encounter,
        context,
        pending,
        previous_retirement,
        false,
    )?
    .ok_or("recording publication receipt was deliberately interrupted".into())
}

fn publish_pending_with_receipt(
    state: &Path,
    actual: &conduit_core::HostAdvertisement,
    encounter: &super::MemberEncounter,
    context: RecordingContext<'_>,
    pending: &conduit_dht11_observation::recording::PendingRecordingSnapshot,
    previous_retirement: Option<&conduit_core::BoundedResourceRef>,
    interrupt_receipt: bool,
) -> Result<Option<ActivePlayId>, String> {
    use super::super::membership::{
        load_joined_credential, selected_owner_pin, sign_pending_recording,
        PendingProducerChallenge, RecordingResidence,
    };

    let installation = super::super::read_installation(&state.join("installation.json"))?;
    let credential = load_joined_credential(state, &installation)?;
    let owner = selected_owner_pin(state)?;
    let timeout = super::return_client::validate_member_encounter(&credential, actual, encounter)?;
    let candidate = &encounter.candidate;
    if actual.boot_id != credential.boot_id
        || context.host != &actual.host_id
        || !pending.matches_context(RecordingContext { ..context })
    {
        return Err("recording requires the selected current producer and carrier".into());
    }
    let residence = RecordingResidence::open(state)?;
    let retained_attempt = if context.boot == &actual.boot_id {
        if let Some(previous) = previous_retirement {
            residence.advance(RecordingContext { ..context }, previous, pending)?;
        } else {
            residence.retain(RecordingContext { ..context }, pending)?;
        }
        residence.retained_attempt(pending)?
    } else {
        Some(
            residence
                .retained_attempt(pending)?
                .ok_or("an earlier Boot can only recover its exact retained recording attempt")?,
        )
    };
    if let Some(attempt) = &retained_attempt {
        attempt.verify_recovery_request(state, &credential, actual, pending)?;
    }
    let address = super::route_address(&candidate.reachability)?;
    let mut line = SecureWebSocketClientLine::connect_pinned(
        address,
        &candidate.reachability,
        &candidate.authentication.server_identity,
        candidate.authentication.transport_binding_sha256,
        timeout,
        MAXIMUM_ROUTE_FRAME_BYTES as u32,
    )
    .map_err(|error| format!("recording TLS: {error:?}"))?;

    super::member_return::resume_current_member(
        state,
        &credential,
        actual,
        encounter,
        &owner,
        &mut line,
    )?;
    if let Some(attempt) = retained_attempt {
        send(
            &mut line,
            &RecordingRequest::Recover {
                schema: SCHEMA.into(),
                payload: pending.content().into(),
                signature: attempt.signature().to_vec(),
            },
        )?;
        let (play, signature) = receive_acceptance(&mut line)?;
        let verified = attempt.verify_recovered_acceptance(
            state,
            &credential,
            actual,
            pending,
            &play,
            &signature,
        )?;
        residence.retire(&verified)?;
        return Ok(Some(play));
    }
    let reopened = residence.reopen_unsigned_generation(actual)?;
    let pending = &reopened;
    let attempt = PendingProducerChallenge::begin()?;
    send(
        &mut line,
        &RecordingRequest::Begin {
            schema: SCHEMA.into(),
            producer_nonce: attempt.nonce(),
        },
    )?;
    let RecordingResponse::Challenge {
        schema,
        challenge,
        signature,
    } = receive(&mut line)?
    else {
        return Err("Recorder challenge absent".into());
    };
    if schema != SCHEMA {
        return Err("Recorder challenge schema differs".into());
    }
    let signed = sign_pending_recording(
        state,
        &credential,
        actual,
        context,
        pending,
        &challenge,
        &signature,
        attempt,
    )?;
    residence.retain_attempt(&signed)?;
    send(
        &mut line,
        &RecordingRequest::Publish {
            schema: SCHEMA.into(),
            payload: pending.content().into(),
            signature: signed.signature().to_vec(),
        },
    )?;
    if cfg!(test) && interrupt_receipt {
        return Ok(None);
    }
    let (play, signature) = receive_acceptance(&mut line)?;
    let verified = signed.verify_acceptance(actual, &play, &signature)?;
    residence.retire(&verified)?;
    Ok(Some(play))
}

fn receive_acceptance(
    line: &mut SecureWebSocketClientLine,
) -> Result<(ActivePlayId, Vec<u8>), String> {
    let RecordingResponse::Accepted {
        schema,
        play,
        signature,
    } = receive(line)?
    else {
        return Err("Recorder acceptance absent".into());
    };
    if schema != SCHEMA {
        return Err("Recorder acceptance schema differs".into());
    }
    Ok((play, signature))
}

#[cfg(test)]
#[path = "recording/recovery_test.rs"]
mod recovery_test;
#[cfg(test)]
pub(in crate::durable_host) use recovery_test::{
    recover_on_pinned_tls, run_on_pinned_tls, verify_retirement_refusal_on_pinned_tls,
    PublicationFixture,
};
