//! Short authenticated owner operations used by the loopback browser worker.
//! Network waits remain on that worker; this control carrier never decides
//! admission, membership, authority, or elapsed authorization time.
#[cfg(unix)]
use super::speech_route::{call as speech_call, SpeechReply, SpeechRequest};
#[cfg(unix)]
use super::{read_frame, read_secret, write_frame};
use super::{Request, Response, PROTOCOL};
use crate::durable_host::owner::{BrowserAdmittedSnapshot, BrowserWindowAuthorization};
use conduit_body::{
    BodyBiographyEvidence, HostOfferProjection, MembershipCredential, OfferDisclosureRequest,
};
use conduit_core::LinkBindingId;
use conduit_face::{
    MaskShow, MaskWardrobeAction, OwnerFaceSnapshotRequest, RemoteOwnerMaskRouteSeal,
};
use conduit_std_host::browser_admission::{BrowserAdmissionEgress, BrowserAdmissionIngress};
use std::path::Path;

#[cfg(unix)]
pub(crate) fn selected_speech_start(
    state_dir: &Path,
    window_id: &str,
    binding: LinkBindingId,
    request: OwnerFaceSnapshotRequest,
    show: conduit_face::MaskShow,
) -> Result<String, String> {
    match speech_call(state_dir, |token| SpeechRequest::Start {
        protocol: PROTOCOL,
        token,
        window_id: window_id.into(),
        binding,
        request: Box::new(request),
        show: Box::new(show),
    })? {
        SpeechReply::Started {
            protocol: PROTOCOL,
            operation_id,
        } => Ok(operation_id),
        SpeechReply::Refused { code, .. } => Err(code),
        _ => Err("owner returned the wrong selected speech start response".into()),
    }
}

#[cfg(unix)]
pub(crate) fn selected_speech_status(
    state_dir: &Path,
    operation_id: &str,
) -> Result<serde_json::Value, String> {
    match speech_call(state_dir, |token| SpeechRequest::Status {
        protocol: PROTOCOL,
        token,
        operation_id: operation_id.into(),
    })? {
        SpeechReply::Status {
            protocol: PROTOCOL,
            status,
        } => Ok(*status),
        SpeechReply::Refused { code, .. } => Err(code),
        _ => Err("owner returned the wrong selected speech status response".into()),
    }
}

#[cfg(unix)]
pub(crate) fn selected_speech_stop(state_dir: &Path, operation_id: &str) -> Result<(), String> {
    match speech_call(state_dir, |token| SpeechRequest::Stop {
        protocol: PROTOCOL,
        token,
        operation_id: operation_id.into(),
    })? {
        SpeechReply::StopRequested {
            protocol: PROTOCOL,
            operation_id: returned,
        } if returned == operation_id => Ok(()),
        SpeechReply::Refused { code, .. } => Err(code),
        _ => Err("owner returned the wrong selected speech stop response".into()),
    }
}

pub(crate) fn spawn_window(
    state_dir: &Path,
    authorization: BrowserWindowAuthorization,
) -> Result<String, String> {
    crate::durable_host::owner::run_service_window(state_dir, authorization)
}

#[cfg(unix)]
fn call(state_dir: &Path, request: impl FnOnce(Vec<u8>) -> Request) -> Result<Response, String> {
    use std::os::unix::net::UnixStream;
    let mut secret = read_secret(&state_dir.join("control.token"))?;
    let mut request = request(secret.to_vec());
    secret.fill(0);
    let mut stream = UnixStream::connect(state_dir.join("control.sock"))
        .map_err(|error| format!("connect to current Body owner service: {error}"))?;
    let sent = write_frame(&mut stream, &request);
    match &mut request {
        Request::BodyBrowserBegin { token, .. }
        | Request::BodyBrowserComplete { token, .. }
        | Request::BodyBrowserOffer { token, .. }
        | Request::BodyBrowserMaskRoute { token, .. }
        | Request::BodyBrowserShow { token, .. }
        | Request::BodyBrowserComponentMask { token, .. }
        | Request::BodyBrowserWardrobe { token, .. }
        | Request::BodyBrowserAbort { token, .. }
        | Request::BodyBrowserLeave { token, .. }
        | Request::BodyBrowserCancel { token, .. } => token.fill(0),
        _ => unreachable!("browser worker only sends browser owner operations"),
    }
    sent?;
    stream
        .shutdown(std::net::Shutdown::Write)
        .map_err(|error| format!("finish browser owner control request: {error}"))?;
    read_frame(&mut stream)
}

#[cfg(windows)]
fn call(state_dir: &Path, request: impl FnOnce(Vec<u8>) -> Request) -> Result<Response, String> {
    super::body::call(state_dir, request(super::body::token(state_dir)?))
}

pub(crate) fn begin(
    state_dir: &Path,
    window_id: &str,
    binding: LinkBindingId,
    frame: BrowserAdmissionIngress,
    encoded_bytes: u32,
) -> Result<BrowserAdmissionEgress, String> {
    match call(state_dir, |token| Request::BodyBrowserBegin {
        protocol: PROTOCOL,
        token,
        window_id: window_id.into(),
        binding,
        frame: Box::new(frame),
        encoded_bytes,
    })? {
        Response::BodyBrowserChallenge {
            protocol: PROTOCOL,
            frame,
        } => Ok(*frame),
        Response::Refused { code, .. } => {
            Err(format!("Body owner refused browser challenge: {code}"))
        }
        _ => Err("Body owner returned the wrong browser challenge response".into()),
    }
}

/// A semantic owner refusal is an outcome, distinct from a failed control Line.
pub(crate) enum BrowserProofOutcome {
    Admitted(Box<BrowserAdmittedSnapshot>),
    Refused(String),
}

pub(crate) fn complete(
    state_dir: &Path,
    window_id: &str,
    frame: BrowserAdmissionIngress,
) -> Result<BrowserProofOutcome, String> {
    match call(state_dir, |token| Request::BodyBrowserComplete {
        protocol: PROTOCOL,
        token,
        window_id: window_id.into(),
        frame: Box::new(frame),
    })? {
        Response::BodyBrowserSnapshot {
            protocol: PROTOCOL,
            snapshot,
        } => Ok(BrowserProofOutcome::Admitted(snapshot)),
        Response::Refused { code, .. } => Ok(BrowserProofOutcome::Refused(code)),
        _ => Err("Body owner returned the wrong browser proof response".into()),
    }
}

pub(crate) fn planning_offer(
    state_dir: &Path,
    window_id: &str,
    credential: MembershipCredential,
    disclosure: OfferDisclosureRequest,
) -> Result<HostOfferProjection, String> {
    match call(state_dir, |token| Request::BodyBrowserOffer {
        protocol: PROTOCOL,
        token,
        window_id: window_id.into(),
        credential,
        disclosure,
    })? {
        Response::BodyBrowserOffer {
            protocol: PROTOCOL,
            offer,
        } => Ok(*offer),
        Response::Refused { code, .. } => Err(code),
        _ => Err("Body owner returned the wrong planning offer response".into()),
    }
}

pub(crate) fn mask_route(
    state_dir: &Path,
    window_id: &str,
    credential: MembershipCredential,
    binding: LinkBindingId,
    evidence: crate::durable_host::owner::BrowserCarrierLineEvidence,
) -> Result<RemoteOwnerMaskRouteSeal, String> {
    match call(state_dir, |token| Request::BodyBrowserMaskRoute {
        protocol: PROTOCOL,
        token,
        window_id: window_id.into(),
        credential,
        binding,
        evidence: Some(Box::new(evidence)),
    })? {
        Response::BodyBrowserMaskRoute {
            protocol: PROTOCOL,
            route,
        } => Ok(*route),
        Response::Refused { code, .. } => Err(code),
        _ => Err("Body owner returned the wrong browser Mask route response".into()),
    }
}

pub(crate) fn acknowledge_show(
    state_dir: &Path,
    window_id: &str,
    binding: LinkBindingId,
    request: OwnerFaceSnapshotRequest,
    show: conduit_face::MaskShow,
) -> Result<(), String> {
    match call(state_dir, |token| Request::BodyBrowserShow {
        protocol: PROTOCOL,
        token,
        window_id: window_id.into(),
        binding,
        request,
        show: Box::new(show),
    })? {
        Response::BodyBrowserShowAccepted { protocol: PROTOCOL } => Ok(()),
        Response::Refused { code, .. } => Err(code),
        _ => Err("Body owner returned the wrong browser Show response".into()),
    }
}

pub(crate) fn component_mask(
    state_dir: &Path,
    window_id: &str,
    binding: LinkBindingId,
    request: OwnerFaceSnapshotRequest,
    show: Box<MaskShow>,
    look: conduit_std_host::browser_admission::BrowserComponentLook,
    recipe: conduit_std_host::browser_admission::BrowserComponentRecipe,
) -> Result<(), String> {
    match call(state_dir, |token| Request::BodyBrowserComponentMask {
        protocol: PROTOCOL,
        token,
        window_id: window_id.into(),
        binding,
        request,
        show,
        look,
        recipe,
    })? {
        Response::BodyBrowserComponentMaskAccepted { protocol: PROTOCOL } => Ok(()),
        Response::Refused { code, .. } => Err(code),
        _ => Err("Body owner returned the wrong component selection response".into()),
    }
}

pub(crate) fn wardrobe(
    state_dir: &Path,
    window_id: &str,
    binding: LinkBindingId,
    request: OwnerFaceSnapshotRequest,
    owner_plan_id: Option<conduit_core::PlanId>,
    basis_revision: u64,
    action: Option<MaskWardrobeAction>,
) -> Result<serde_json::Value, String> {
    match call(state_dir, |token| Request::BodyBrowserWardrobe {
        protocol: PROTOCOL,
        token,
        window_id: window_id.into(),
        binding,
        request,
        owner_plan_id,
        basis_revision,
        action,
    })? {
        Response::BodyBrowserWardrobeReport {
            protocol: PROTOCOL,
            report,
        } => Ok(*report),
        Response::Refused { code, .. } => Err(code),
        _ => Err("Body owner returned the wrong wardrobe response".into()),
    }
}

pub(crate) fn abort(state_dir: &Path, window_id: &str) -> Result<(), String> {
    match call(state_dir, |token| Request::BodyBrowserAbort {
        protocol: PROTOCOL,
        token,
        window_id: window_id.into(),
    })? {
        Response::BodyBrowserAborted { protocol: PROTOCOL } => Ok(()),
        Response::Refused { code, .. } => Err(format!("Body owner refused browser abort: {code}")),
        _ => Err("Body owner returned the wrong browser abort response".into()),
    }
}

pub(crate) fn leave(
    state_dir: &Path,
    window_id: &str,
    credential: MembershipCredential,
) -> Result<BodyBiographyEvidence, String> {
    match call(state_dir, |token| Request::BodyBrowserLeave {
        protocol: PROTOCOL,
        token,
        window_id: window_id.into(),
        credential,
    })? {
        Response::BodyBrowserLeft {
            protocol: PROTOCOL,
            biography,
        } => Ok(*biography),
        Response::Refused { code, .. } => Err(format!("Body owner refused browser leave: {code}")),
        _ => Err("Body owner returned the wrong browser leave response".into()),
    }
}

pub(crate) fn cancel(state_dir: &Path, window_id: &str) -> Result<(), String> {
    match call(state_dir, |token| Request::BodyBrowserCancel {
        protocol: PROTOCOL,
        token,
        window_id: window_id.into(),
    })? {
        Response::BodyBrowserCancelled { protocol: PROTOCOL } => Ok(()),
        Response::Refused { code, .. } => {
            Err(format!("Body owner refused browser window cleanup: {code}"))
        }
        _ => Err("Body owner returned the wrong browser window cleanup response".into()),
    }
}
