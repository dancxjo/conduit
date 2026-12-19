//! Exact Host Call completion shared by local and cohort spoken Masks.
use super::InstalledScheduler;
use crate::{
    direct_spoken_mask_runtime::DirectSpokenMaskSession,
    spoken_mask_runtime::SpokenMaskSemanticSession,
};
use conduit_kernel::{
    scheduler::HostCallRequest, BoundedValueRef, HostCallDisposition, HostCallOutcome,
};

pub(super) fn handles(contract: &str) -> bool {
    matches!(
        contract,
        conduit_std_offers::FACE_REQUEST_OPERATION
            | conduit_std_offers::REGISTER_VALIDATION_REQUEST_OPERATION
            | conduit_std_offers::BUILD_VALIDATION_ENVELOPE_OPERATION
            | conduit_std_offers::ASSESS_GENERATED_ENVELOPE_OPERATION
            | conduit_std_offers::REGISTER_GENERATED_CANDIDATE_OPERATION
            | conduit_std_offers::RETAIN_GENERATED_ASSESSMENT_OPERATION
            | conduit_std_offers::GENERATED_SPEECH_OPERATION
            | conduit_std_offers::REGISTER_MANIFESTATION_OPERATION
            | conduit_std_offers::ARTIFACT_SHOW_OPERATION
            | conduit_std_offers::DIRECT_FACE_WORDING_OPERATION
            | conduit_std_offers::REGISTER_DIRECT_FACE_OPERATION
            | conduit_std_offers::DIRECT_ARTIFACT_SHOW_OPERATION
    )
}

pub(super) fn complete(
    scheduler: &mut InstalledScheduler,
    request: HostCallRequest,
    contract: &str,
    maximum: u32,
    direct: Option<&mut DirectSpokenMaskSession>,
    generated: Option<&mut SpokenMaskSemanticSession>,
) -> Result<(), String> {
    let input = scheduler
        .host_value(request.input.value)
        .map_err(|error| format!("read spoken Mask semantic input: {error:?}"))?;
    let result = if matches!(
        contract,
        conduit_std_offers::DIRECT_FACE_WORDING_OPERATION
            | conduit_std_offers::REGISTER_DIRECT_FACE_OPERATION
            | conduit_std_offers::DIRECT_ARTIFACT_SHOW_OPERATION
    ) {
        let session = direct.ok_or_else(|| {
            "direct spoken Mask Host Call has no exact prepared session".to_string()
        })?;
        match contract {
            conduit_std_offers::DIRECT_FACE_WORDING_OPERATION => session.next_wording(input),
            conduit_std_offers::REGISTER_DIRECT_FACE_OPERATION => {
                session.register_face(input).map(|()| None)
            }
            conduit_std_offers::DIRECT_ARTIFACT_SHOW_OPERATION => {
                session.acknowledge_artifact_and_build_show(input).map(Some)
            }
            _ => unreachable!(),
        }
    } else {
        let session = generated.ok_or_else(|| {
            "spoken Mask semantic Host Call has no exact prepared session".to_string()
        })?;
        match contract {
            conduit_std_offers::FACE_REQUEST_OPERATION => session.adapt_face(input).map(Some),
            conduit_std_offers::REGISTER_VALIDATION_REQUEST_OPERATION => {
                session.register_validation_request(input).map(|()| None)
            }
            conduit_std_offers::BUILD_VALIDATION_ENVELOPE_OPERATION => {
                session.finish_validation_envelope(input).map(Some)
            }
            conduit_std_offers::ASSESS_GENERATED_ENVELOPE_OPERATION => {
                session.assess_generated_envelope(input).map(Some)
            }
            conduit_std_offers::REGISTER_GENERATED_CANDIDATE_OPERATION => {
                session.register_generated_candidate(input).map(|()| None)
            }
            conduit_std_offers::RETAIN_GENERATED_ASSESSMENT_OPERATION => {
                session.retain_generated_assessment(input).map(Some)
            }
            conduit_std_offers::GENERATED_SPEECH_OPERATION => session
                .validate_and_extract_speech_bounded(input, maximum)
                .map(Some),
            conduit_std_offers::REGISTER_MANIFESTATION_OPERATION => session
                .register_generated_manifestation(input)
                .map(|()| None),
            conduit_std_offers::ARTIFACT_SHOW_OPERATION => {
                session.acknowledge_artifact_and_build_show(input).map(Some)
            }
            _ => unreachable!(),
        }
    };
    let (output_value, failure) = match result {
        Ok(Some(bytes)) => {
            let value = scheduler
                .store_host_value(&bytes)
                .map_err(|error| format!("store spoken Mask semantic output: {error:?}"))?;
            (
                Some(
                    BoundedValueRef::new(value, maximum)
                        .map_err(|error| format!("bound spoken Mask output: {error:?}"))?,
                ),
                None,
            )
        }
        Ok(None) => (None, None),
        Err(_) => (
            None,
            Some(conduit_kernel::Failure {
                code: conduit_kernel::FailureCode::InvalidInput,
                detail: 4115,
            }),
        ),
    };
    scheduler
        .complete_host_call(
            request.node,
            request.request,
            HostCallOutcome {
                disposition: if failure.is_some() {
                    HostCallDisposition::Failed
                } else {
                    HostCallDisposition::Completed
                },
                output: output_value,
                failure,
            },
        )
        .map_err(|error| format!("complete spoken Mask semantic call: {error:?}"))
}
