//! Back-specific preparation owners layered on the same generic lowering.
use super::*;
pub(super) fn supports(implementation: &str) -> bool {
    matches!(
        implementation,
        conduit_std_offers::COMPLETED_TURN_TEXT_IMPLEMENTATION
            | conduit_std_offers::TICK_IMPLEMENTATION
            | conduit_std_offers::TIME_EVERY_IMPLEMENTATION
            | conduit_std_offers::BODY_WAKE_IMPLEMENTATION
            | conduit_std_offers::STARTUP_CHIME_IMPLEMENTATION
            | conduit_std_offers::SILENT_STARTUP_CHIME_IMPLEMENTATION
            | conduit_std_offers::AMBIENT_CLOCK_FACE_IMPLEMENTATION
            | conduit_std_offers::AMBIENT_WALLPAPER_FACE_IMPLEMENTATION
            | conduit_std_offers::AMBIENT_HOME_FACE_IMPLEMENTATION
            | conduit_std_offers::QUANTITY_OBSERVATION_FACE_IMPLEMENTATION
            | conduit_std_offers::RESIDENT_CHAT_FACE_IMPLEMENTATION
            | conduit_std_offers::COMMITTED_CHAT_TURNS_FACE_IMPLEMENTATION
            | conduit_std_offers::BODY_CONVERSATION_CONTEXT_STD_IMPLEMENTATION
            | conduit_std_offers::REPORTED_GENERATION_FACE_IMPLEMENTATION
            | conduit_std_offers::REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION
            | conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
            | conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION
            | conduit_std_offers::AMBIENT_WALLPAPER_SOURCE_IMPLEMENTATION
            | conduit_std_offers::ENVIRONMENT_RECORDING_HISTORY_IMPLEMENTATION
            | conduit_std_offers::ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION
            | conduit_std_offers::SOURCE_CHECK_IMPLEMENTATION
    )
}
pub(super) fn backing_bytes(
    gear: &conduit_core::PlannedGear,
    budget: &super::super::super::factory::BackBudget,
    selected: Option<&crate::hosted_audio::HostedPlaybackSelection>,
) -> Result<usize, String> {
    match gear.implementation_id.as_str() {
        // The recurring timer retains an inline ValueRef into the funded store.
        conduit_std_offers::TIME_EVERY_IMPLEMENTATION
        | conduit_std_offers::SILENT_STARTUP_CHIME_IMPLEMENTATION => Ok(0),
        conduit_std_offers::TICK_IMPLEMENTATION => array::<ValueRef>(budget.host_requests)?
            .checked_mul(2)
            .ok_or_else(|| "Tick backing overflow".into()),
        conduit_std_offers::BODY_WAKE_IMPLEMENTATION => {
            super::super::super::startup_source_back::StartupGate::backing_bytes()
                .and_then(|n| {
                    n.checked_add(size_of::<
                        super::super::super::startup_source_back::StartupGate,
                    >())
                })
                .ok_or_else(|| "startup gate backing overflow".into())
        }
        conduit_std_offers::STARTUP_CHIME_IMPLEMENTATION => {
            let selected = selected.ok_or("startup chime has no selected speaker")?;
            let mut bytes =
                crate::hosted_audio::startup_chime::layout::preparation_bytes(selected)?;
            add(
                &mut bytes,
                super::super::super::startup_chime_back::PCM_BYTES,
            )?;
            add(
                &mut bytes,
                size_of::<(
                    conduit_kernel::NodeId,
                    crate::hosted_audio::startup_chime::PreparedChimeOutput,
                )>(),
            )?;
            add(
                &mut bytes,
                size_of::<crate::body_execution::StartupChimeCallReceipt>(),
            )?;
            Ok(bytes)
        }
        conduit_std_offers::COMPLETED_TURN_TEXT_IMPLEMENTATION => {
            Ok(conduit_ai::MAXIMUM_GENERATED_TURN_TEXT_BYTES)
        }
        conduit_std_offers::FLOW_MERGE_TEXT_IMPLEMENTATION => {
            Ok(conduit_std_offers::FLOW_MERGE_TEXT_MAXIMUM_BYTES as usize)
        }
        // The sink state is inline in the funded scheduler.
        conduit_std_offers::PATCHBAY_INTERACTION_IMPLEMENTATION => Ok(0),
        conduit_std_offers::COMMITTED_CHAT_TURNS_FACE_IMPLEMENTATION => {
            Ok(super::super::super::committed_chat_face_back::funded_backing_bytes())
        }
        conduit_std_offers::BODY_CONVERSATION_CONTEXT_STD_IMPLEMENTATION => Ok(size_of::<
            super::super::super::body_conversation_context_back::BodyConversationContextHost<'_>,
        >()),
        _ if super::super::generation::supports(gear) => {
            super::super::generation::backing_bytes(gear)
        }
        _ if super::super::speech_commit::supports(gear) => {
            super::super::speech_commit::backing_bytes(gear)
        }
        _ if super::super::chat_prompt::supports(gear) => {
            Ok(super::super::chat_prompt::backing_bytes())
        }
        _ => Err("selected IMAGE receipt has no owned accounting for this Back".into()),
    }
}
