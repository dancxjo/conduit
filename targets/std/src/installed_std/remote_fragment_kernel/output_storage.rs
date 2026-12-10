//! Output scratch and retained provider metadata for lowered remote Host Calls.
use super::LoweredPlanFragment;
use conduit_core::{PRESENT_HOST_CALL_CONTRACT, PlanFragment, PlannedGear};

pub(super) fn output_buffer_sizes(lowered: &LoweredPlanFragment) -> (usize, usize) {
    let mut text_bytes = 0;
    let mut model_bytes = 0;
    for call in &lowered.host_calls {
        match call.contract_id.as_str() {
            conduit_std_offers::TEXT_UPPER_HOST_CALL_CONTRACT
            | conduit_std_offers::COMMITTED_TURN_TO_TEXT_OPERATION
            | conduit_std_offers::MODEL_RESULT_TO_TEXT_OPERATION
            | conduit_std_offers::GENERATED_CHUNK_TO_TEXT_OPERATION => {
                text_bytes = super::super::contract::MAX_TEXT_BYTES as usize;
            }
            conduit_ai::LOCAL_MODEL_OPERATION => {
                model_bytes = conduit_ai::MAXIMUM_MODEL_RESULT_ENVELOPE_BYTES as usize;
            }
            _ => {}
        }
    }
    (text_bytes, model_bytes)
}

pub(super) fn prepare_output_buffers(text_bytes: usize, model_bytes: usize) -> (Vec<u8>, Vec<u8>) {
    (Vec::with_capacity(text_bytes), Vec::with_capacity(model_bytes))
}

pub(super) fn requires_worker_text(lowered: &LoweredPlanFragment) -> bool {
    lowered.host_calls.iter().any(|call| {
        call.contract_id.as_str() == PRESENT_HOST_CALL_CONTRACT
            && call.target_kind.as_ref().map(|kind| kind.as_str())
                == Some(conduit_std_offers::TEXT_FACE_TARGET)
    })
}

pub(super) fn retain_provider_placements(
    fragment: &PlanFragment,
    lowered: &LoweredPlanFragment,
    worker_text: bool,
) -> Option<std::sync::Arc<Vec<PlannedGear>>> {
    requires_provider_placements(lowered, worker_text)
        .then(|| std::sync::Arc::new(fragment.placements.clone()))
}

pub(super) fn provider_placement_backing_bytes(
    fragment: &PlanFragment,
    lowered: &LoweredPlanFragment,
) -> Result<usize, &'static str> {
    if requires_provider_placements(lowered, requires_worker_text(lowered)) {
        super::placement_backing::table_clone_bytes(&fragment.placements)
            .ok_or("remote provider placement backing is outside the measured profile")
    } else {
        Ok(0)
    }
}

fn requires_provider_placements(lowered: &LoweredPlanFragment, worker_text: bool) -> bool {
    worker_text
        || lowered.host_calls.iter().any(|call| {
            matches!(
                call.contract_id.as_str(),
                conduit_std_offers::MICROPHONE_CLIP_OPERATION
                    | conduit_std_offers::MICROPHONE_PCM_OPERATION
                    | conduit_ai::LOCAL_MODEL_OPERATION
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::installed_std::{
        body_chat_prompt_back, generated_speech_commit_back, recognized_turn_commit_back,
        speech_recognition_adapter_back, whisper_language::WhisperLanguages,
    };

    #[test]
    fn remote_signal_fragments_do_not_allocate_unselected_output_adapters() {
        let exact = conduit_signal_conformance::exact_distributed_signal_plan().unwrap();
        for fragment in &exact.plan.fragments {
            let lowered = conduit_plan_lowering::lowering::lower_plan_fragment(fragment).unwrap();
            let play = conduit_core::bind_active_play(
                &fragment.plan_id,
                &fragment.host_id,
                &fragment.boot_id,
                1,
            );
            let probe = crate::allocation_probe::begin();
            let vision_identity = super::super::vision::VisionCallIdentity::prepare(
                &lowered,
                &play.active_play_id,
                &fragment.boot_id,
            );
            let scratch = output_buffer_sizes(&lowered);
            let worker_text = requires_worker_text(&lowered);
            let placements = retain_provider_placements(fragment, &lowered, worker_text);
            let chat = body_chat_prompt_back::prepare_hosts(fragment).unwrap();
            let generated = generated_speech_commit_back::prepare_hosts(fragment).unwrap();
            let recognized = recognized_turn_commit_back::prepare_hosts(fragment);
            let windows = speech_recognition_adapter_back::prepare_window_hosts(fragment);
            let results = speech_recognition_adapter_back::prepare_result_hosts(fragment);
            let languages = WhisperLanguages::prepare(fragment, &lowered.identity).unwrap();
            assert_eq!(probe.finish_bytes(), 0);
            assert_eq!(scratch, (0, 0));
            assert!(vision_identity.is_none());
            assert!(!worker_text);
            assert!(placements.is_none());
            assert!(chat.is_empty());
            assert!(generated.is_empty());
            assert!(recognized.is_empty());
            assert!(windows.is_empty());
            assert!(results.is_empty());
            assert!(languages.get(conduit_kernel::NodeId(0)).is_err());
        }
    }
}
