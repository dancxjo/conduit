//! Bind a controlled ASR result to PCM and submit through the current Chat Show.
use super::*;
use conduit_std_host as host;
#[path = "controlled_action.rs"]
mod controlled;

pub(super) fn submit_question(
    committed: &conduit_std_host::CommittedForeValue<'_>,
    face: &Face,
    ingress: &BodyLiveForeQueue,
    text: &str,
    sequence: u64,
) -> Result<String, String> {
    let show = face_fixture::available_mask_show(face);
    let action = controlled::controlled_turn(text, sequence).action(face, &show, sequence)?;
    let unstarted = BodyLiveForeQueue::for_local_unseeded_flow_fragment(
        committed.scope().fragment,
        "human",
        RunControl::default(),
        1,
        1,
    )
    .unwrap();
    assert!(action
        .submit_to_chat_input(committed, &show, &unstarted)
        .is_err());
    assert_eq!(unstarted.status().queue_accepted, 0);
    assert_eq!(
        action.submit_to_chat_input(committed, &show, ingress)?,
        BodyLiveForeAdmission::Accepted { sequence }
    );
    Ok(action.message().turn_identity.clone())
}
