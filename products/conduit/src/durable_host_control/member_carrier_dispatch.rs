//! Existing current-member control dispatch, after local token admission.
use super::*;

pub(super) fn handle(request: Request, runtime: &mut DurableHostRuntime) -> Response {
    match request {
        Request::BodyMemberCarrierReceiver { protocol, .. } if protocol == PROTOCOL => {
            match &mut runtime.host {
                HostSource::Body { owner, .. } => owner
                    .prepare_current_member_carrier_receiver()
                    .map(|peer| Response::BodyMemberCarrierReceiver {
                        protocol: PROTOCOL,
                        peer,
                    })
                    .unwrap_or_else(|code| refused(&code)),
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
        Request::BodyMemberCarrierRetire {
            protocol, session, ..
        } if protocol == PROTOCOL => runtime
            .owned_body_member_carrier_retire(&session)
            .map(|()| Response::BodyMemberCarrierRetired { protocol: PROTOCOL })
            .unwrap_or_else(|code| refused(&code)),
        _ => refused("protocol"),
    }
}
