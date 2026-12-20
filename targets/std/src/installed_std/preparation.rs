//! Construct the finite operation driver set before Play start.
use super::{back::InstalledBack, catalog::factory, MAX_NODES};
use conduit_core::PlanFragment;
use conduit_kernel::HostedValueStore;
use conduit_plan_lowering::lowering::LoweredPlanFragment;

/// Optional prepared native implementations for this exact fragment.
#[derive(Default)]
pub(super) struct NativePreparation<'a> {
    pub native_source: Option<(conduit_kernel::NodeId, u32)>,
    pub hosted_frame: Option<&'a crate::HostedFrameBack>,
}

pub(super) fn prepare_operations(
    fragment: &PlanFragment,
    lowered: &LoweredPlanFragment,
    values: &mut HostedValueStore,
    play: &conduit_core::ActivePlayIdentity,
    retained: Option<&mut Vec<crate::state_value::RetainedTypedState>>,
    durable_body: Option<&conduit_body::BodyId>,
) -> Result<[InstalledBack; MAX_NODES], String> {
    prepare_operations_with_native(
        fragment,
        lowered,
        values,
        play,
        retained,
        durable_body,
        NativePreparation::default(),
    )
}

pub(super) fn prepare_operations_with_native(
    fragment: &PlanFragment,
    lowered: &LoweredPlanFragment,
    values: &mut HostedValueStore,
    play: &conduit_core::ActivePlayIdentity,
    mut retained: Option<&mut Vec<crate::state_value::RetainedTypedState>>,
    durable_body: Option<&conduit_body::BodyId>,
    native: NativePreparation<'_>,
) -> Result<[InstalledBack; MAX_NODES], String> {
    let NativePreparation {
        native_source,
        hosted_frame,
    } = native;
    if lowered.identity.plan_id != fragment.plan_id
        || lowered.identity.fragment_id != fragment.fragment_id
        || play.plan_id != fragment.plan_id
        || play.host_id != fragment.host_id
        || play.boot_id != fragment.boot_id
        || !play.has_canonical_id()
    {
        return Err("operation preparation requires the exact partition Plan and Play".into());
    }
    let mut occupied = [false; MAX_NODES];
    for node in &lowered.nodes {
        let slot = occupied
            .get_mut(usize::from(node.node.0))
            .ok_or_else(|| "lowered node exceeds installed driver capacity".to_string())?;
        if *slot {
            return Err("duplicate lowered operation node".into());
        }
        *slot = true;
    }
    validate_retained_inputs(
        fragment,
        lowered,
        play,
        retained.as_deref().map(Vec::as_slice).unwrap_or(&[]),
    )?;
    // Kernel IDs may be offset within a combined workload. Resolve authored
    // placement identity inside this exact partition, never by the global ID.
    let mut operations = Vec::with_capacity(MAX_NODES);
    operations.resize_with(MAX_NODES, InstalledBack::inactive);
    for node in &lowered.nodes {
        if let Some((_, input_bytes)) = native_source.filter(|(id, _)| *id == node.node) {
            operations[usize::from(node.node.0)] = InstalledBack::SelectedNativeSource(
                conduit_kernel::scheduler::HostCallBack::new(input_bytes),
            );
        } else if let Some(state) = lowered.states.iter().find(|state| state.node == node.node) {
            if state.contract.retained.is_some() {
                continue;
            }
            operations[usize::from(node.node.0)] = if node.placement_id.as_str().is_empty() {
                return Err("State placement identity is empty".into());
            } else if fragment
                .placements
                .iter()
                .find(|placement| placement.placement_id == node.placement_id)
                .is_some_and(|placement| {
                    placement.implementation_id.as_str()
                        == conduit_std_offers::STATE_VALUE_DURABLE_STD_IMPLEMENTATION
                })
            {
                InstalledBack::DurableState(Box::new(crate::state_value::prepare_durable_state(
                    fragment,
                    state,
                    play,
                    durable_body
                        .map(conduit_body::BodyId::as_str)
                        .ok_or("Body-durable State requires an exact Body execution binding")?,
                    values,
                )?))
            } else {
                InstalledBack::TypedState(Box::new(
                    crate::state_value::TypedStateBack::prepare_for_play(fragment, state, play)?,
                ))
            };
        } else if let Some(frame) = hosted_frame.filter(|frame| {
            fragment
                .placements
                .iter()
                .any(|gear| gear.placement_id == node.placement_id && frame.matches(gear))
        }) {
            operations[usize::from(node.node.0)] = InstalledBack::HostedFrame(frame.prepare());
        } else {
            operations[usize::from(node.node.0)] =
                prepare_ordinary_operation(fragment, &node.placement_id, values)?;
        }
    }
    // Ordinary/fresh preparation finishes before any incoming cell is consumed.
    for state in lowered
        .states
        .iter()
        .filter(|state| state.contract.retained.is_some())
    {
        let sources = retained
            .as_deref_mut()
            .expect("retained inputs were validated");
        let index = sources
            .iter()
            .position(|source| source.provenance().source_state == state.contract.state_id)
            .expect("every retained obligation has one owned source");
        let source = sources.remove(index);
        let operation = match crate::state_value::TypedStateBack::prepare_continued(
            fragment, state, play, source,
        ) {
            Ok(operation) => operation,
            Err(failure) => {
                sources.insert(index, failure.source);
                return Err(failure.reason);
            }
        };
        operations[usize::from(state.node.0)] = InstalledBack::TypedState(Box::new(operation));
    }
    let drivers: [InstalledBack; MAX_NODES] = operations
        .try_into()
        .map_err(|_| "installed driver capacity changed".to_string())?;
    Ok(drivers)
}

/// Requested ordinary driver allocations, excluding the independently
/// funded value store. Only Back families with measured layouts are accepted.
#[allow(dead_code)] // Used by the selected remote IMAGE funding path in preparation.
pub(super) fn ordinary_driver_preparation_bytes(fragment: &PlanFragment) -> Result<usize, String> {
    if !fragment.states.is_empty() || !fragment.execution_fusions.is_empty() {
        return Err("ordinary driver backing requires unfused stateless operations".into());
    }
    let mut bytes = MAX_NODES * core::mem::size_of::<InstalledBack>();
    for placement in &fragment.placements {
        let budget = funded_remote_back_budget(placement)?;
        let slots = match placement.implementation_id.as_str() {
            conduit_std_offers::TICK_IMPLEMENTATION => budget
                .host_requests
                .checked_mul(2)
                .ok_or("finite Tick driver backing overflow")?,
            conduit_std_offers::TIME_EVERY_IMPLEMENTATION => 1,
            conduit_std_offers::REPLY_SEGMENT_STD_IMPLEMENTATION => {
                bytes = bytes
                    .checked_add(conduit_tongues::MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES)
                    .ok_or("finite reply segment projection backing overflow")?;
                0
            }
            conduit_std_offers::COMPLETED_REPLY_TO_TEXT_STD_IMPLEMENTATION => {
                bytes = bytes
                    .checked_add(conduit_ai::MAXIMUM_MODEL_TEXT_BYTES as usize)
                    .ok_or("finite completed reply text backing overflow")?;
                0
            }
            conduit_ai::LOCAL_MODEL_REPLY_EVENTS_IMPLEMENTATION => {
                bytes = bytes
                    .checked_add(super::local_model_back::REPLY_EVENTS_BACKING_BYTES)
                    .ok_or("finite model reply driver backing overflow")?;
                0
            }
            conduit_ai::LOCAL_MODEL_IMPLEMENTATION => 0,
            conduit_std_offers::FLOW_MERGE_TEXT_IMPLEMENTATION => {
                bytes = bytes
                    .checked_add(conduit_std_offers::FLOW_MERGE_TEXT_MAXIMUM_BYTES as usize)
                    .ok_or("finite Text merge driver backing overflow")?;
                0
            }
            conduit_std_offers::TICK_FACE_IMPLEMENTATION
            | conduit_std_offers::TEXT_LITERAL_IMPLEMENTATION
            | conduit_std_offers::TEXT_LITERAL_FLOW_IMPLEMENTATION
            | conduit_std_offers::FINITE_MICROPHONE_PCM_IMPLEMENTATION
            | conduit_std_offers::CONVERTED_FINITE_MICROPHONE_PCM_IMPLEMENTATION
            | conduit_std_offers::SPEECH_WINDOW_TO_CLIP_STD_IMPLEMENTATION
            | conduit_std_offers::SPEECH_RESULTS_TO_EVENTS_STD_IMPLEMENTATION
            | conduit_std_offers::SPEECH_ENDPOINT_STD_IMPLEMENTATION
            | conduit_std_offers::SPEECH_RESULT_TO_EVENT_STREAM_STD_IMPLEMENTATION
            | conduit_std_offers::RECOGNIZED_TURN_COMMIT_IMPLEMENTATION
            | conduit_std_offers::NATIVE_CHAT_LITERAL_IMPLEMENTATION
            | conduit_std_offers::NATIVE_CHAT_CONNECTION_IMPLEMENTATION
            | conduit_std_offers::NATIVE_CHAT_STATE_IMPLEMENTATION
            | conduit_std_offers::NATIVE_CHAT_AUTHORED_STATE_IMPLEMENTATION
            | conduit_std_offers::NATIVE_CHAT_SUBMIT_IMPLEMENTATION
            | conduit_std_offers::PATCHBAY_INTERACTION_IMPLEMENTATION
            | conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
            | conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION
            | conduit_std_offers::ESPEAK_STREAM_IMPLEMENTATION
            | conduit_std_offers::RYAN_STREAM_IMPLEMENTATION
            | conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION
            | conduit_std_offers::AUDIO_CONVERT_PCM_IMPLEMENTATION
            | conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_IMPLEMENTATION
            | conduit_std_offers::GENERATED_SPEECH_COMMIT_IMPLEMENTATION
            | conduit_std_offers::GENERATED_REPLY_SPEECH_COMMIT_IMPLEMENTATION
            | conduit_std_offers::BODY_CHAT_PROMPT_STD_IMPLEMENTATION
            | conduit_std_offers::SEEDED_BODY_CHAT_PROMPT_IMPLEMENTATION
            | conduit_std_offers::SEEDED_TEXT_FLOW_IMPLEMENTATION
            | conduit_std_offers::BODY_CONVERSATION_CONTEXT_STD_IMPLEMENTATION
            | conduit_std_offers::AMBIENT_CLOCK_SOURCE_IMPLEMENTATION
            | conduit_std_offers::AMBIENT_CLOCK_FACE_IMPLEMENTATION
            | conduit_std_offers::AMBIENT_HOME_SOURCE_IMPLEMENTATION
            | conduit_std_offers::AMBIENT_HOME_FACE_IMPLEMENTATION
            | conduit_std_offers::RECOGNITION_TO_TEXT_STD_IMPLEMENTATION
            | conduit_std_offers::DIRECT_FACE_WORDING_IMPLEMENTATION
            | conduit_std_offers::DIRECT_ARTIFACT_SHOW_IMPLEMENTATION
            | conduit_std_offers::SPOKEN_ARTIFACT_IMPLEMENTATION
            | conduit_std_offers::FACE_TEE_IMPLEMENTATION
            | conduit_std_offers::NO_INTERACTION_IMPLEMENTATION
            | conduit_std_offers::SPOKEN_SEGMENT_FORWARD_IMPLEMENTATION
            | conduit_std_offers::PLAYBACK_RECEIPT_FORWARD_IMPLEMENTATION
            | conduit_std_offers::STANDING_SPOKEN_SHOW_IMPLEMENTATION
            | conduit_std_offers::STOPPABLE_MICROPHONE_PCM_IMPLEMENTATION
            | conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION
            | conduit_std_offers::WHISPER_CLIPS_IMPLEMENTATION => 0,
            #[cfg(test)]
            super::tick_backs::TEST_OBSERVER_IMPLEMENTATION => 0,
            _ => {
                return Err(format!(
                    "ordinary driver has no selected remote backing layout: {}",
                    placement.implementation_id.as_str()
                ));
            }
        };
        bytes = slots
            .checked_mul(core::mem::size_of::<conduit_kernel::ValueRef>())
            .and_then(|backing| backing.checked_add(bytes))
            .ok_or("ordinary driver backing overflow")?;
    }
    Ok(bytes)
}

/// Initialize an ordinary installed operation before any Play starts. This is
/// not admission or execution authority. State initialization stays on the
/// separately validated play-bound path above, with its exact continuity owner.
pub(super) fn prepare_ordinary_operation(
    fragment: &PlanFragment,
    placement_id: &conduit_core::PlacementId,
    values: &mut HostedValueStore,
) -> Result<InstalledBack, String> {
    let placement = fragment
        .placements
        .iter()
        .find(|placement| &placement.placement_id == placement_id)
        .ok_or_else(|| "lowered node has no planned placement".to_string())?;
    if conduit_semantic_catalog::face_data_label_required(placement.kind_id.as_str()) {
        conduit_semantic_catalog::face_data_label(&placement.configuration)?;
    }
    if fragment.execution_fusions.iter().any(|fusion| {
        fusion.execution_profile_id.as_str() == crate::pure_chain_fusion::NATIVE_U64_CHAIN_PROFILE
            && fusion.implementation_id.as_str()
                == crate::pure_chain_fusion::NATIVE_U64_CHAIN_IMPLEMENTATION
            && fusion.artifact_id.as_str() == crate::pure_chain_fusion::NATIVE_U64_CHAIN_ARTIFACT
            && fusion.preserved_placements.contains(placement_id)
    }) {
        let back =
            crate::flow_activation::PreparedNativeU64ExpressionBack::from_placement(placement)?;
        values.prepare_native_u64();
        return Ok(InstalledBack::NativeU64Expression(back));
    }
    let factory = factory(&placement.implementation_id).ok_or_else(|| {
        "planned implementation is not installed or lacks sealed State".to_string()
    })?;
    (factory.prepare)(placement, values)
}

#[cfg(test)]
#[path = "preparation_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "body_workload_tests.rs"]
mod body_workload_tests;

pub(crate) fn lower_fragment_with_continuity(
    fragment: &PlanFragment,
    continuity: bool,
) -> Result<LoweredPlanFragment, String> {
    super::microphone_pcm_back::validate_fragment(fragment)?;
    super::finite_microphone_back::validate_fragment(fragment)?;
    let mut profile = state_storage_profile();
    if continuity {
        profile = profile.with_owned_state_continuity();
    }
    conduit_plan_lowering::lowering::lower_plan_fragment_for_profile(fragment, profile)
        .map_err(|error| format!("lowering: {error:?}"))
}

pub(crate) fn state_storage_profile() -> conduit_plan_lowering::lowering::KernelStorageProfile {
    conduit_plan_lowering::lowering::FIXED_KERNEL_STORAGE_PROFILE
        .with_state_storage(
            MAX_NODES as u16,
            conduit_std_offers::STATE_VALUE_DURABLE_STD_MAXIMUM_BYTES,
        )
        .expect("the installed State storage profile has fixed positive capacities")
}

pub(super) fn back_budget(
    placement: &conduit_core::PlannedGear,
) -> Result<super::factory::BackBudget, String> {
    if conduit_semantic_catalog::face_data_label_required(placement.kind_id.as_str()) {
        conduit_semantic_catalog::face_data_label(&placement.configuration)?;
    }
    if placement.implementation_id.as_str() == conduit_std_offers::STATE_VALUE_STD_IMPLEMENTATION {
        // Reserve the selected implementation's fixed envelope. Exact authored
        // initialization and the sealed per-cell capacity are checked on prepare.
        Ok(super::factory::BackBudget {
            value_items: 2,
            value_bytes: 128,
            host_requests: 0,
            sign_items: 16,
            maximum_value_bytes: 64,
        })
    } else if placement.implementation_id.as_str()
        == conduit_std_offers::STATE_VALUE_DURABLE_STD_IMPLEMENTATION
    {
        Ok(super::factory::BackBudget {
            value_items: 5,
            value_bytes: conduit_std_offers::STATE_VALUE_DURABLE_STD_MAXIMUM_BYTES * 2
                + conduit_std_offers::STATE_VALUE_DURABLE_RECOVERY_METADATA_BYTES
                + conduit_std_offers::STATE_VALUE_DURABLE_RECEIPT_BYTES
                + 1,
            host_requests: 2,
            sign_items: 24,
            maximum_value_bytes: conduit_std_offers::STATE_VALUE_DURABLE_STD_MAXIMUM_BYTES,
        })
    } else {
        let factory = factory(&placement.implementation_id)
            .ok_or_else(|| "planned implementation is not installed".to_string())?;
        (factory.budget)(placement)
    }
}

pub(crate) fn validate_retained_inputs(
    fragment: &PlanFragment,
    lowered: &LoweredPlanFragment,
    play: &conduit_core::ActivePlayIdentity,
    sources: &[crate::state_value::RetainedTypedState],
) -> Result<(), String> {
    let obligations = lowered
        .states
        .iter()
        .filter(|state| state.contract.retained.is_some())
        .count();
    if sources.len() != obligations || sources.len() > MAX_NODES {
        return Err("owned State count differs from sealed continuity obligations".into());
    }
    for state in lowered
        .states
        .iter()
        .filter(|state| state.contract.retained.is_some())
    {
        let mut matches = sources
            .iter()
            .filter(|source| source.provenance().source_state == state.contract.state_id);
        let source = matches
            .next()
            .ok_or_else(|| "retained State owner is missing".to_string())?;
        if matches.next().is_some() {
            return Err("duplicate retained State owner".into());
        }
        crate::state_value::TypedStateBack::validate_continuation(fragment, state, play, source)?;
    }
    Ok(())
}

pub(super) fn funded_remote_back_budget(
    placement: &conduit_core::PlannedGear,
) -> Result<super::factory::BackBudget, String> {
    if super::chat_state_back::selected(placement) {
        return super::chat_state_back::funding::budget(placement).map(|(budget, _)| budget);
    }
    if super::remote_fragment_kernel::native_clock::selected(placement) {
        let [call] = placement.host_calls.as_slice() else {
            return Err("selected clock Source has no exact native Host Call".into());
        };
        let value_bytes = call
            .maximum_input_bytes
            .checked_add(call.maximum_output_bytes)
            .ok_or("selected clock Source value bound overflow")?;
        return Ok(super::factory::BackBudget {
            value_items: 2,
            value_bytes,
            maximum_value_bytes: call.maximum_input_bytes.max(call.maximum_output_bytes),
            host_requests: 1,
            sign_items: 16,
        });
    }
    back_budget(placement)
}
