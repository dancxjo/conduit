//! Existing current-member control dispatch, after local token admission.
use super::*;

pub(super) fn handle(request: Request, runtime: &mut DurableHostRuntime) -> Response {
    match request {
        Request::BodyMemberCarrierReceiver { protocol, .. } if protocol == PROTOCOL => {
            let playing = runtime.host.body_is_running();
            match &mut runtime.host {
                HostSource::Body { owner, root, .. } => {
                    let peer = if playing {
                        // A standing listener can verify its pin during a Play.
                        // Only an idle owner can prepare or install key custody.
                        owner.member_carrier_peer()
                    } else {
                        #[cfg(unix)]
                        {
                            owner.prepare_installed_member_carrier_receiver(root)
                        }
                        #[cfg(not(unix))]
                        {
                            let _ = root;
                            owner.prepare_current_member_carrier_receiver()
                        }
                    };
                    peer.map(|peer| Response::BodyMemberCarrierReceiver {
                        protocol: PROTOCOL,
                        peer,
                    })
                    .unwrap_or_else(|code| refused(&code))
                }
                _ => refused("installed Host does not own original Body identity"),
            }
        }
        Request::BodyMemberCarrierBegin {
            protocol,
            credential,
            advertisement,
            line,
            security,
            expires_at_millis,
            maximum_frames,
            ..
        } if protocol == PROTOCOL => runtime
            .owned_body_member_carrier_begin(
                &credential,
                &advertisement,
                line,
                security,
                expires_at_millis,
                maximum_frames,
            )
            .map(
                |(challenge, signature)| Response::BodyMemberCarrierChallenge {
                    protocol: PROTOCOL,
                    challenge: Box::new(challenge),
                    signature: signature.to_vec(),
                },
            )
            .unwrap_or_else(|code| refused(&code)),
        Request::BodyMemberCarrierComplete {
            protocol,
            challenge,
            signature,
            ..
        } if protocol == PROTOCOL => runtime
            .owned_body_member_carrier_complete(&challenge, signature)
            .map(|inspection| Response::BodyMemberCarrierInspection {
                protocol: PROTOCOL,
                inspection: Box::new(inspection),
            })
            .unwrap_or_else(|code| refused(&code)),
        #[cfg(target_os = "linux")]
        Request::MemberRecordingBegin {
            protocol,
            session,
            producer_nonce,
            ..
        } if protocol == PROTOCOL => match &mut runtime.host {
            HostSource::Body { owner, root, .. } => owner
                .begin_installed_member_recording(root, &session, producer_nonce)
                .map(
                    |(challenge, signature)| Response::MemberRecordingChallenge {
                        protocol: PROTOCOL,
                        challenge: Box::new(challenge),
                        signature: signature.to_vec(),
                    },
                )
                .unwrap_or_else(|code| refused(&code)),
            _ => refused("recording requires the live installed Owner"),
        },
        #[cfg(target_os = "linux")]
        Request::MemberRecordingPublish {
            protocol,
            session,
            payload,
            signature,
            maximum_millis,
            ..
        } if protocol == PROTOCOL => match &mut runtime.host {
            HostSource::Body { owner, root, .. } => owner
                .publish_member_recording(
                    root,
                    &session,
                    payload.as_bytes(),
                    &signature,
                    maximum_millis,
                )
                .map(|(play, signature)| Response::MemberRecordingAccepted {
                    protocol: PROTOCOL,
                    play,
                    signature: signature.to_vec(),
                })
                .unwrap_or_else(|code| refused(&code)),
            _ => refused("recording requires the live installed Owner"),
        },
        #[cfg(target_os = "linux")]
        Request::MemberRecordingRecover {
            protocol,
            session,
            payload,
            signature,
            ..
        } if protocol == PROTOCOL => match &mut runtime.host {
            HostSource::Body { owner, root, .. } => owner
                .recover_member_recording_acceptance(root, &session, payload.as_bytes(), &signature)
                .map(|(play, signature)| Response::MemberRecordingAccepted {
                    protocol: PROTOCOL,
                    play,
                    signature: signature.to_vec(),
                })
                .unwrap_or_else(|code| refused(&code)),
            _ => refused("recording recovery requires the live installed Owner"),
        },
        Request::BodyMemberCarrierRetire {
            protocol, session, ..
        } if protocol == PROTOCOL => runtime
            .owned_body_member_carrier_retire(&session)
            .map(|()| Response::BodyMemberCarrierRetired { protocol: PROTOCOL })
            .unwrap_or_else(|code| refused(&code)),
        _ => refused("protocol"),
    }
}

#[cfg(target_os = "linux")]
use crate::durable_host::member_review::{Projection, Status};

#[cfg(target_os = "linux")]
pub(super) fn review(runtime: &DurableHostRuntime, protocol: u16, status: &Status) -> Response {
    if protocol != PROTOCOL || runtime.startup_member_custody_retained() {
        return refused("member-review-unavailable");
    }
    let HostSource::Body { owner, .. } = &runtime.host else {
        return refused("member-review-requires-original-owner");
    };
    match owner.review_member(status) {
        Ok(review) => Response::BodyMemberReviewed {
            protocol,
            review: Box::new(review),
        },
        Err(code) => refused(&code),
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn review_member(state: &std::path::Path, status: Status) -> Result<Projection, String> {
    match body::call(
        state,
        Request::BodyMemberReview {
            protocol: PROTOCOL,
            token: body::token(state)?,
            status: Box::new(status.clone()),
        },
    )? {
        Response::BodyMemberReviewed {
            protocol: PROTOCOL,
            review,
        } => {
            review.check(&status)?;
            Ok(*review)
        }
        Response::Refused { code, .. } => Err(code),
        _ => Err("unexpected member review response".into()),
    }
}
