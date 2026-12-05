//! One Recorder exchange on the already authenticated current-member carrier.
use super::*;
use conduit_core::{ActivePlayId, LinkBindingId};

const SCHEMA: &str = "conduit.body/member-recording@1";
// JSON can expand one payload byte to six characters. The remaining space
// covers keys, schema, and the 64-byte signature represented as JSON numbers.
const MAXIMUM_PUBLISH_FRAME: usize =
    6 * conduit_dht11_observation::recording::MAXIMUM_CHUNK_BYTES + 512;

#[derive(Deserialize)]
#[serde(tag = "kind", deny_unknown_fields)]
enum RecordingRequest {
    RecordingBegin {
        schema: String,
        producer_nonce: [u8; 32],
    },
    RecordingPublish {
        schema: String,
        payload: String,
        signature: Vec<u8>,
    },
}

#[derive(Serialize)]
#[serde(tag = "kind")]
enum RecordingResponse {
    RecordingChallenge {
        schema: &'static str,
        challenge: Box<conduit_body::CurrentMemberPayloadChallenge>,
        signature: Vec<u8>,
    },
    RecordingAccepted {
        schema: &'static str,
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
    let Ok(RecordingRequest::RecordingBegin {
        schema,
        producer_nonce,
    }) = serde_json::from_slice(bytes)
    else {
        return Ok(false);
    };
    if schema != SCHEMA {
        return Err("recording request schema differs".into());
    }
    let (challenge, signature) =
        crate::durable_host_control::begin_recording(state, session.clone(), producer_nonce)?;
    send(
        line,
        &RecordingResponse::RecordingChallenge {
            schema: SCHEMA,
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
    let RecordingRequest::RecordingPublish {
        schema,
        payload,
        signature,
    } = serde_json::from_slice(&frame[..size])
        .map_err(|error| format!("decode recording payload: {error}"))?
    else {
        return Err("expected exact recording publication".into());
    };
    if schema != SCHEMA
        || signature.len() != 64
        || payload.len() > conduit_dht11_observation::recording::MAXIMUM_CHUNK_BYTES
    {
        return Err("recording publication violates the carrier bounds".into());
    }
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
        &RecordingResponse::RecordingAccepted {
            schema: SCHEMA,
            play,
            signature: signature.to_vec(),
        },
    )?;
    Ok(true)
}
