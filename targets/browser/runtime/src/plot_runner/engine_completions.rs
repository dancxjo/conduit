//! Correlated platform outcomes crossing the ordinary admitted kernel boundary.
use super::*;

pub(in crate::plot_runner) fn complete_host_effect(
    scheduler: &mut TourScheduler,
    pending: &PendingHostEffect,
) -> Result<(), String> {
    if matches!(pending.effect, BrowserHostEffect::BodyState) {
        return Err("Body State requires a committed generation".into());
    }
    if matches!(pending.effect, BrowserHostEffect::StemPrepare) {
        return Err("Stem requires its exact retained typed completion".into());
    }
    if matches!(
        pending.effect,
        BrowserHostEffect::ClockObservation | BrowserHostEffect::CivilClockObservation
    ) {
        return Err("clock observation requires an exact timestamp".into());
    }
    if matches!(pending.effect, BrowserHostEffect::Snapshot { .. }) {
        return resource_effect::complete(scheduler, pending, Ok(None)).map(|_| ());
    }
    scheduler
        .complete_host_call(
            pending.request.node,
            pending.request.request,
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: None,
                failure: None,
            },
        )
        .map_err(debug_error)
}

pub(in crate::plot_runner) fn complete_host_effect_with_output(
    scheduler: &mut TourScheduler,
    pending: &PendingHostEffect,
    output: &[u8],
) -> Result<(), String> {
    if matches!(pending.effect, BrowserHostEffect::Snapshot { .. }) {
        return resource_effect::complete(scheduler, pending, Ok(Some(output))).map(|_| ());
    }
    let encoded;
    let output = match &pending.effect {
        BrowserHostEffect::TextEditor(document) if document.record => {
            encoded = document.apply(output)?;
            encoded.as_slice()
        }
        _ => output,
    };
    let maximum_output_bytes = match &pending.effect {
        BrowserHostEffect::StemPrepare => {
            super::stem::validate_completion(scheduler, pending, output)?
        }
        BrowserHostEffect::ClockObservation => {
            return attempt::complete_clock(scheduler, pending, output)
        }
        BrowserHostEffect::WallpaperClock => {
            if output.len() != 8 {
                return Err("wallpaper clock reply must contain exactly eight bytes".into());
            }
            8
        }
        BrowserHostEffect::CivilClockObservation => {
            crate::browser_civil_clock::CivilClockReply::decode(output)
                .map_err(|error| format!("decode civil clock reply: {error:?}"))?;
            crate::browser_civil_clock::CIVIL_CLOCK_REPLY_BYTES as u32
        }
        BrowserHostEffect::PointerEvent => {
            let value = conduit_core::StructuredInfoValue::from_canonical_bytes(output)
                .map_err(|error| format!("decode pointer input: {error:?}"))?;
            if value.value_type() != &conduit_semantic_catalog::pointer_event_type() {
                return Err("pointer input has the wrong exact type".into());
            }
            crate::installed_browser::NORMALIZED_POINTER_VALUE_BYTES as u32
        }
        BrowserHostEffect::KeyEvent => {
            conduit_human::KeyEvent::decode(output)
                .map(|_| ())
                .map_err(|error| format!("decode browser key event: {error:?}"))?;
            conduit_human::KEY_EVENT_ENCODED_LEN as u32
        }
        BrowserHostEffect::ButtonTransition => {
            conduit_semantic_catalog::map_button_transition_to_indicator(output)
                .map_err(|error| format!("decode browser button transition: {error:?}"))?;
            conduit_semantic_catalog::BUTTON_TRANSITION_MAXIMUM_BYTES
        }
        BrowserHostEffect::AudioCapture => {
            let (header, payload) = conduit_audio::PcmFrameHeader::decode_frame(output)
                .map_err(|error| format!("decode browser microphone PCM: {error:?}"))?;
            header
                .validate_payload(payload)
                .map_err(|error| format!("validate browser microphone PCM: {error:?}"))?;
            conduit_audio::MAXIMUM_PCM_FRAME_BYTES
                + conduit_audio::PCM_FRAME_HEADER_ENCODED_LEN as u32
        }
        BrowserHostEffect::BodyState => {
            scheduler.body_states[usize::from(pending.request.node.0)]
                .as_mut()
                .ok_or("Body State was not prepared")?
                .acknowledge(output)?;
            crate::installed_browser::body_state::MAXIMUM as u32
        }
        BrowserHostEffect::TextEditor(document) if document.record => 512,
        BrowserHostEffect::TextEditor(_) => {
            // The authoritative editor validates encoding, revision, range and capacity
            // and publishes a distinct terminal failure through its ordinary Back.
            conduit_semantic_catalog::MAXIMUM_TEXT_EDIT_BYTES
        }
        BrowserHostEffect::ApplicationEvent => {
            if let Some(choice) =
                scheduler.saved_choices[usize::from(pending.request.node.0)].as_ref()
            {
                choice.validate_selection(output)?;
                conduit_semantic_catalog::SAVED_CHOICE_MAXIMUM_ID_BYTES
            } else {
                if output.is_empty()
                    || output.len() > crate::installed_browser::application::EVENT_BYTES as usize
                {
                    return Err("application event exceeds its planned bound".into());
                }
                crate::installed_browser::application::EVENT_BYTES
            }
        }
        BrowserHostEffect::TutorialPresenterRequest => {
            let request =
                serde_json::from_slice::<conduit_face::GenerativePresenterRequest>(output)
                    .map_err(|error| format!("decode tutorial Presenter request: {error}"))?;
            request
                .validate()
                .map_err(|error| format!("validate tutorial Presenter request: {error:?}"))?;
            conduit_ai::MAXIMUM_LLM_INPUT_BYTES as u32
        }
        _ => return Err("browser Host effect does not accept completion output".into()),
    };
    // Refuse before acquiring a prepared storage slot. A mixed Plot may have
    // slots larger than this effect's output bound.
    if output.len() > maximum_output_bytes as usize {
        return Err("browser input exceeded its planned bound".into());
    }
    let value = scheduler.store_host_value(output).map_err(debug_error)?;
    let result = scheduler
        .complete_host_call(
            pending.request.node,
            pending.request.request,
            HostCallOutcome {
                disposition: HostCallDisposition::Completed,
                output: Some(
                    BoundedValueRef::new(value, maximum_output_bytes)
                        .map_err(|_| "browser input exceeded its planned bound")?,
                ),
                failure: None,
            },
        )
        .map_err(debug_error);
    if result.is_err() {
        scheduler.discard_host_value(value).map_err(debug_error)?;
    }
    result
}
