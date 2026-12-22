//! Admit the selected Body context against the original checked IMAGE ledger.
use super::{BodyConversationContextSource, SourceState};
use std::sync::Mutex;

impl BodyConversationContextSource {
    pub(crate) fn prepare_selected(
        image: &conduit_host_make::HostImage,
        body: Option<&conduit_body::BodyId>,
        memory: &crate::kernel_preparation::StagedImageMemory<'_>,
    ) -> Result<Option<Self>, String> {
        let selects_context = image.manifest.implementations.iter().any(|implementation| {
            implementation == conduit_std_offers::BODY_CONVERSATION_CONTEXT_STD_IMPLEMENTATION
        });
        Ok(match (selects_context, body) {
            (true, Some(body)) => Some(Self::prepare_for_image(body, memory)?),
            (false, None) => None,
            _ => return Err("checked IMAGE context requires its exact retained Body".into()),
        })
    }

    pub(crate) fn prepare_for_image(
        body: &conduit_body::BodyId,
        memory: &crate::kernel_preparation::StagedImageMemory<'_>,
    ) -> Result<Self, String> {
        let bytes = 2 * conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES
            + core::mem::size_of::<Mutex<SourceState>>()
            + 2 * core::mem::size_of::<usize>()
            + crate::kernel_preparation::ImageMemoryLease::owned_backing_bytes();
        Ok(Self::allocate(body, Some(memory.reserve(bytes)?)))
    }
}
