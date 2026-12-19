//! Project selected portable presentation Backs into the runtime offer.
use conduit_core::CapabilityOffer;

pub(super) fn project_selected(implementations: &[String], candidates: &mut Vec<CapabilityOffer>) {
    for offer in [
        conduit_std_offers::audio_convert_pcm_reply_offer(),
        conduit_std_offers::standing_spoken_show_offer(),
        conduit_std_offers::closing_no_interaction_offer(),
        conduit_std_offers::body_chat_prompt_std_offer(),
        conduit_std_offers::body_conversation_context_std_offer(),
        conduit_std_offers::committed_turn_to_text_std_offer(),
        conduit_std_offers::flow_merge_text_offer(),
        conduit_std_offers::spoken_segment_forward_offer(),
        conduit_std_offers::playback_receipt_forward_offer(),
    ] {
        if implementations
            .iter()
            .any(|id| id == offer.implementation.implementation_id.as_str())
        {
            candidates.push(offer);
        }
    }
}
