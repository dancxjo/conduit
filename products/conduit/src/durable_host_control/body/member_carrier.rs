//! Protected local control for current-member authentication. Descriptive replies
//! are not Line evidence or effect authority. The transport owner supplies the
//! locally authorized receiver/session context; remote packets cannot call this
//! entrance without the existing local control authentication.
use super::*;
use conduit_body::{FederationChallenge, FederationInspection};
use conduit_core::{HostAdvertisement, LineId, LineSecurity, LinkBindingId};
impl DurableHostRuntime {
    pub(in crate::durable_host_control) fn owned_body_member_carrier_begin(
        &mut self,
        credential: &MembershipCredential,
        advertisement: &HostAdvertisement,
        line: LineId,
        security: LineSecurity,
        expires_at_millis: u64,
        maximum_frames: u32,
    ) -> Result<(FederationChallenge, [u8; 64]), String> {
        let HostSource::Body { owner, .. } = &mut self.host else {
            return Err("current-member carrier requires the live installed owner".into());
        };
        owner.begin_current_member_carrier(
            credential,
            advertisement,
            line,
            security,
            expires_at_millis,
            maximum_frames,
        )
    }
    pub(in crate::durable_host_control) fn owned_body_member_carrier_complete(
        &mut self,
        challenge: &FederationChallenge,
        signature: Vec<u8>,
    ) -> Result<FederationInspection, String> {
        let HostSource::Body { owner, .. } = &mut self.host else {
            return Err("current-member carrier requires the live installed owner".into());
        };
        owner.complete_current_member_carrier(
            challenge,
            signature
                .try_into()
                .map_err(|_| "member carrier signature must be exactly 64 bytes")?,
        )
    }
    pub(in crate::durable_host_control) fn owned_body_member_carrier_retire(
        &mut self,
        session: &LinkBindingId,
    ) -> Result<(), String> {
        let HostSource::Body { owner, .. } = &mut self.host else {
            return Err("current-member carrier requires the live installed owner".into());
        };
        owner.retire_current_member_carrier(session)
    }
}

#[cfg(unix)]
pub(crate) fn begin_carrier(
    state: &Path,
    credential: MembershipCredential,
    advertisement: HostAdvertisement,
    line: LineId,
    expires_at_millis: u64,
    maximum_frames: u32,
) -> Result<(FederationChallenge, [u8; 64]), String> {
    match call(
        state,
        Request::BodyMemberCarrierBegin {
            protocol: PROTOCOL,
            token: token(state)?,
            credential,
            advertisement: Box::new(advertisement),
            line,
            security: LineSecurity::AuthenticatedEncrypted,
            expires_at_millis,
            maximum_frames,
        },
    )? {
        Response::BodyMemberCarrierChallenge {
            protocol: PROTOCOL,
            challenge,
            signature,
        } => Ok((
            *challenge,
            signature
                .try_into()
                .map_err(|_| "invalid owner carrier signature size")?,
        )),
        Response::Refused { code, .. } => Err(code),
        _ => Err("wrong member carrier challenge response".into()),
    }
}

#[cfg(unix)]
pub(crate) fn complete_carrier(
    state: &Path,
    challenge: FederationChallenge,
    signature: [u8; 64],
) -> Result<FederationInspection, String> {
    match call(
        state,
        Request::BodyMemberCarrierComplete {
            protocol: PROTOCOL,
            token: token(state)?,
            challenge: Box::new(challenge),
            signature: signature.to_vec(),
        },
    )? {
        Response::BodyMemberCarrierInspection {
            protocol: PROTOCOL,
            inspection,
        } => Ok(*inspection),
        Response::Refused { code, .. } => Err(code),
        _ => Err("wrong member carrier completion response".into()),
    }
}

#[cfg(unix)]
pub(crate) fn retire_carrier(state: &Path, session: LinkBindingId) -> Result<(), String> {
    match call(
        state,
        Request::BodyMemberCarrierRetire {
            protocol: PROTOCOL,
            token: token(state)?,
            session,
        },
    )? {
        Response::BodyMemberCarrierRetired { protocol: PROTOCOL } => Ok(()),
        Response::Refused { code, .. } => Err(code),
        _ => Err("wrong member carrier retirement response".into()),
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn begin_recording(
    state: &Path,
    session: LinkBindingId,
    producer_nonce: [u8; 32],
) -> Result<(conduit_body::CurrentMemberPayloadChallenge, [u8; 64]), String> {
    match call(
        state,
        Request::MemberRecordingBegin {
            protocol: PROTOCOL,
            token: token(state)?,
            session,
            producer_nonce,
        },
    )? {
        Response::MemberRecordingChallenge {
            protocol: PROTOCOL,
            challenge,
            signature,
        } => Ok((
            *challenge,
            signature
                .try_into()
                .map_err(|_| "recording challenge signature size")?,
        )),
        Response::Refused { code, .. } => Err(code),
        _ => Err("wrong recording challenge response".into()),
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn publish_recording(
    state: &Path,
    session: LinkBindingId,
    payload: String,
    signature: Vec<u8>,
    maximum_millis: u64,
) -> Result<(conduit_core::ActivePlayId, [u8; 64]), String> {
    match call(
        state,
        Request::MemberRecordingPublish {
            protocol: PROTOCOL,
            token: token(state)?,
            session,
            payload,
            signature,
            maximum_millis,
        },
    )? {
        Response::MemberRecordingAccepted {
            protocol: PROTOCOL,
            play,
            signature,
        } => Ok((
            play,
            signature
                .try_into()
                .map_err(|_| "recording acceptance signature size")?,
        )),
        Response::Refused { code, .. } => Err(code),
        _ => Err("wrong recording acceptance response".into()),
    }
}

#[cfg(target_os = "linux")]
pub(crate) fn recover_recording(
    state: &Path,
    session: LinkBindingId,
    payload: String,
    signature: Vec<u8>,
) -> Result<(conduit_core::ActivePlayId, [u8; 64]), String> {
    match call(
        state,
        Request::MemberRecordingRecover {
            protocol: PROTOCOL,
            token: token(state)?,
            session,
            payload,
            signature,
        },
    )? {
        Response::MemberRecordingAccepted {
            protocol: PROTOCOL,
            play,
            signature,
        } => Ok((
            play,
            signature
                .try_into()
                .map_err(|_| "recording acceptance signature size")?,
        )),
        Response::Refused { code, .. } => Err(code),
        _ => Err("wrong recording recovery response".into()),
    }
}
