//! Supervisor-owned, bounded current body-context feed.
mod started;

use conduit_body::BodyConversationContext;
use conduit_core::OfferGeneration;
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct BodyConversationContextSource {
    shared: Arc<Mutex<SourceState>>,
}

struct SourceState {
    body_sha256: [u8; 32],
    basis: Option<SourceBasis>,
    encoded: Box<[u8]>,
    encoded_len: usize,
    staging: Box<[u8]>,
    fingerprint: [u8; 32],
    lost: bool,
    _image_memory: Option<crate::kernel_preparation::ImageMemoryLease>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct SourceBasis {
    body_sha256: [u8; 32],
    wake_sha256: [u8; 32],
    wake_sequence: u64,
    revision: u64,
}

impl SourceBasis {
    fn from_context(context: &BodyConversationContext) -> Self {
        Self {
            body_sha256: Sha256::digest(context.basis.body_id.as_str().as_bytes()).into(),
            wake_sha256: Sha256::digest(context.basis.wake_id.as_str().as_bytes()).into(),
            wake_sequence: context.basis.wake_sequence,
            revision: context.basis.revision,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BodyConversationContextReplacement {
    Published,
    Coalesced,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum BodyConversationContextUpdateRefusal {
    DifferentBody,
    StaleBasis,
    ConflictingBasis,
    SourceLost,
    InvalidContext,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum BodyConversationContextPoll<T> {
    Pending,
    Current { fingerprint: [u8; 32], value: T },
    Lost,
}

impl BodyConversationContextSource {
    pub(crate) fn new(context: &BodyConversationContext) -> Result<Self, String> {
        let source = Self::prepare_for_body(&context.body_id);
        source
            .replace(context)
            .map_err(|error| format!("Body conversation context: {error:?}"))?;
        Ok(source)
    }

    pub(crate) fn prepare_for_body(body: &conduit_body::BodyId) -> Self {
        Self::allocate(body, None)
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

    fn allocate(
        body: &conduit_body::BodyId,
        image_memory: Option<crate::kernel_preparation::ImageMemoryLease>,
    ) -> Self {
        Self {
            shared: Arc::new(Mutex::new(SourceState {
                body_sha256: Sha256::digest(body.as_str().as_bytes()).into(),
                basis: None,
                encoded: vec![0; conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES].into_boxed_slice(),
                encoded_len: 0,
                staging: vec![0; conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES].into_boxed_slice(),
                fingerprint: [0; 32],
                lost: false,
                _image_memory: image_memory,
            })),
        }
    }

    pub(crate) fn belongs_to(&self, body: &conduit_body::BodyId) -> bool {
        let state = self
            .shared
            .lock()
            .expect("Body context source lock poisoned");
        let digest: [u8; 32] = Sha256::digest(body.as_str().as_bytes()).into();
        state.body_sha256 == digest
    }

    pub fn replace(
        &self,
        context: &BodyConversationContext,
    ) -> Result<BodyConversationContextReplacement, BodyConversationContextUpdateRefusal> {
        let mut state = self
            .shared
            .lock()
            .expect("Body context source lock poisoned");
        if state.lost {
            return Err(BodyConversationContextUpdateRefusal::SourceLost);
        }
        let current = state.basis;
        let candidate = SourceBasis::from_context(context);
        if candidate.body_sha256 != state.body_sha256 {
            return Err(BodyConversationContextUpdateRefusal::DifferentBody);
        }
        if current.is_some_and(|current| {
            candidate.wake_sequence < current.wake_sequence
                || (candidate.wake_sequence == current.wake_sequence
                    && candidate.revision < current.revision)
        }) {
            return Err(BodyConversationContextUpdateRefusal::StaleBasis);
        }
        let staging_len =
            conduit_chat::encode_body_conversation_context_slice(context, &mut state.staging)
                .map_err(|_| BodyConversationContextUpdateRefusal::InvalidContext)?;
        if Some(candidate) == current {
            return if state.staging[..staging_len] == state.encoded[..state.encoded_len] {
                Ok(BodyConversationContextReplacement::Coalesced)
            } else {
                Err(BodyConversationContextUpdateRefusal::ConflictingBasis)
            };
        }
        if current.is_some_and(|current| {
            candidate.wake_sequence == current.wake_sequence
                && candidate.wake_sha256 != current.wake_sha256
        }) {
            return Err(BodyConversationContextUpdateRefusal::ConflictingBasis);
        }
        state.basis = Some(candidate);
        let SourceState {
            encoded, staging, ..
        } = &mut *state;
        core::mem::swap(encoded, staging);
        state.encoded_len = staging_len;
        state.fingerprint = Sha256::digest(&state.encoded[..state.encoded_len]).into();
        Ok(BodyConversationContextReplacement::Published)
    }

    pub fn mark_lost(&self) {
        self.shared
            .lock()
            .expect("Body context source lock poisoned")
            .lost = true;
    }

    pub(crate) fn poll_after<T>(
        &self,
        delivered: Option<[u8; 32]>,
        publish: impl FnOnce(&[u8]) -> T,
    ) -> BodyConversationContextPoll<T> {
        let state = self
            .shared
            .lock()
            .expect("Body context source lock poisoned");
        if state.lost {
            return BodyConversationContextPoll::Lost;
        }
        if state.basis.is_none() || delivered == Some(state.fingerprint) {
            return BodyConversationContextPoll::Pending;
        }
        BodyConversationContextPoll::Current {
            fingerprint: state.fingerprint,
            value: publish(&state.encoded[..state.encoded_len]),
        }
    }

    #[cfg(test)]
    fn allocation_capacity(&self) -> usize {
        let state = self
            .shared
            .lock()
            .expect("Body context source lock poisoned");
        state.encoded.len() + state.staging.len()
    }
}

impl crate::StdHost {
    pub fn install_body_conversation_context(
        &mut self,
        context: &conduit_body::BodyConversationContext,
    ) -> Result<(), String> {
        if let Some(source) = &self.body_conversation_context {
            source
                .replace(context)
                .map_err(|error| format!("replace Body conversation context: {error:?}"))?;
            return Ok(());
        }
        self.select_body_conversation_context(BodyConversationContextSource::new(context)?)
    }

    /// Reserve a context mailbox for this Body before sealing its next Wake.
    /// Reads wait until the owner supplies the exact current context.
    pub fn prepare_body_conversation_context(
        &mut self,
        body: &conduit_body::BodyId,
    ) -> Result<(), String> {
        if let Some(source) = &self.body_conversation_context {
            return if source.belongs_to(body) {
                Ok(())
            } else {
                Err("installed Body context belongs to a different Body".into())
            };
        }
        self.select_body_conversation_context(BodyConversationContextSource::prepare_for_body(body))
    }

    fn select_body_conversation_context(
        &mut self,
        source: BodyConversationContextSource,
    ) -> Result<(), String> {
        if self.image_identity().is_some() {
            return Err("checked IMAGE did not initialize this Body conversation context".into());
        }
        let offer = conduit_std_offers::body_conversation_context_std_offer();
        let newly_offered = !self
            .advertisement
            .capabilities
            .iter()
            .any(|installed| installed.capability_id == offer.capability_id);
        let refresh = if newly_offered {
            let mut next = self.advertisement.clone();
            next.capabilities.push(offer);
            next.capabilities
                .sort_by(|left, right| left.capability_id.cmp(&right.capability_id));
            next.offer_generation = OfferGeneration(
                next.offer_generation
                    .0
                    .checked_add(1)
                    .ok_or_else(|| "Body context offer generation exhausted".to_string())?,
            );
            let backing = self
                .native_source
                .as_ref()
                .and_then(|source| source.backing.as_ref());
            let ledger = self.kernel_resources.prepare_capability_refresh(
                &self.advertisement,
                &next,
                backing,
            )?;
            Some((next, ledger))
        } else {
            None
        };
        self.body_conversation_context = Some(source);
        if let Some((advertisement, ledger)) = refresh {
            if let Some(backing) = self
                .native_source
                .as_mut()
                .and_then(|source| source.backing.as_mut())
            {
                backing.adopt_refreshed_ledger(&ledger);
            }
            self.kernel_resources = ledger;
            self.advertisement = advertisement;
        }
        Ok(())
    }

    pub fn body_conversation_context_source(&self) -> Option<BodyConversationContextSource> {
        self.body_conversation_context.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_body::{
        Body, BodyConversationContextBasis, BodyConversationHost, BodyConversationLine, WakeId,
    };
    use conduit_core::{
        ActivePlayId, CheckedPlotId, HostId, LineAvailability, PlanId, SignId, SourceDocumentId,
    };

    fn context(revision: u64, present: bool) -> BodyConversationContext {
        let body = Body::born(
            SourceDocumentId::from("source/current-context"),
            CheckedPlotId::from("checked/current-context"),
            1,
            SignId::from("sign/current-context/born"),
        )
        .unwrap();
        let (_, wake) = body
            .wake(7, SignId::from("sign/current-context/wake"))
            .unwrap();
        let body_id = wake.body_id.clone();
        let wake_id = wake.wake_id.clone();
        BodyConversationContext {
            schema: "conduit.body/conversation-context-value@2".into(),
            display_name: "Roseau".into(),
            body_id: body_id.clone(),
            wake_id: wake_id.clone(),
            wake_sequence: 7,
            basis: BodyConversationContextBasis {
                body_id,
                wake_id,
                wake_sequence: 7,
                revision,
            },
            hosts: vec![BodyConversationHost {
                host_id: HostId::from("host/latimer"),
                present,
            }],
            active_plots: vec!["plot/home".into()],
            current_plan_id: None,
            active_play_id: None,
            lines: vec![],
            recent_sign_ids: vec![],
        }
    }

    #[test]
    fn prepared_context_waits_for_current_body_publication() {
        let initial = context(4, true);
        let source = BodyConversationContextSource::prepare_for_body(&initial.body_id);
        assert_eq!(
            source.poll_after(None, |_| panic!("unpublished context")),
            BodyConversationContextPoll::<()>::Pending
        );
        let mut foreign = initial.clone();
        let other = conduit_body::Body::born(
            conduit_core::SourceDocumentId::from("source/foreign"),
            conduit_core::CheckedPlotId::from("checked/foreign"),
            1,
            conduit_core::SignId::from("sign/foreign/born"),
        )
        .unwrap();
        let (_, other_wake) = other
            .wake(
                initial.wake_sequence,
                conduit_core::SignId::from("sign/foreign/wake"),
            )
            .unwrap();
        foreign.body_id = other_wake.body_id.clone();
        foreign.basis.body_id = other_wake.body_id;
        foreign.wake_id = other_wake.wake_id.clone();
        foreign.basis.wake_id = other_wake.wake_id;
        assert!(BodyConversationContextSource::new(&foreign).is_ok());
        assert_eq!(
            source.replace(&foreign),
            Err(BodyConversationContextUpdateRefusal::DifferentBody)
        );
        assert_eq!(
            source.replace(&initial),
            Ok(BodyConversationContextReplacement::Published)
        );
        assert!(matches!(
            source.poll_after(None, |_| ()),
            BodyConversationContextPoll::Current { .. }
        ));
    }

    #[test]
    fn replacement_is_basis_checked_coalesced_and_loss_is_distinct() {
        let source = BodyConversationContextSource::new(&context(4, true)).unwrap();
        let capacity = source.allocation_capacity();
        let first = match source.poll_after(None, |_| ()) {
            BodyConversationContextPoll::Current { fingerprint, .. } => fingerprint,
            other => panic!("initial current context not published: {other:?}"),
        };
        assert_eq!(
            source.poll_after(Some(first), |_| ()),
            BodyConversationContextPoll::Pending
        );
        assert_eq!(
            source.replace(&context(4, true)),
            Ok(BodyConversationContextReplacement::Coalesced)
        );
        assert_eq!(
            source.replace(&context(3, false)),
            Err(BodyConversationContextUpdateRefusal::StaleBasis)
        );
        assert_eq!(
            source.replace(&context(4, false)),
            Err(BodyConversationContextUpdateRefusal::ConflictingBasis)
        );
        assert_eq!(
            source.replace(&context(5, false)),
            Ok(BodyConversationContextReplacement::Published)
        );
        assert_eq!(source.allocation_capacity(), capacity);
        match source.poll_after(Some(first), <[u8]>::to_vec) {
            BodyConversationContextPoll::Current { value: encoded, .. } => {
                let replacement = conduit_chat::decode_body_conversation_context(&encoded).unwrap();
                assert_eq!(replacement.basis.revision, 5);
                assert!(!replacement.hosts[0].present);
            }
            other => panic!("replacement current context not published: {other:?}"),
        }
        source.mark_lost();
        assert_eq!(
            source.poll_after(None, |_| ()),
            BodyConversationContextPoll::Lost
        );
    }

    #[test]
    fn retained_chat_uses_replacement_host_and_plan_truth_on_the_next_turn() {
        let initial = context(4, true);
        let source = BodyConversationContextSource::new(&initial).unwrap();
        let (first_fingerprint, first_encoded) = match source.poll_after(None, <[u8]>::to_vec) {
            BodyConversationContextPoll::Current { fingerprint, value } => (fingerprint, value),
            other => panic!("initial current context not published: {other:?}"),
        };
        let mut chat = conduit_chat::BodyChatPromptState::new(&first_encoded, 4).unwrap();
        chat.record_response(b"retained history").unwrap();
        let first_request = chat.request(b"first turn").unwrap();

        let mut replacement = context(5, false);
        replacement.current_plan_id = Some(PlanId::from("plan/replacement"));
        replacement.active_play_id = Some(ActivePlayId::from("play/replacement"));
        assert_eq!(
            source.replace(&replacement),
            Ok(BodyConversationContextReplacement::Published)
        );
        let replacement_encoded = match source.poll_after(Some(first_fingerprint), <[u8]>::to_vec) {
            BodyConversationContextPoll::Current { value, .. } => value,
            other => panic!("replacement current context not published: {other:?}"),
        };
        chat.replace_context(&replacement_encoded).unwrap();
        let next_request = chat.request(b"next turn").unwrap();

        assert_eq!(first_request.context_basis.revision, 4);
        assert_eq!(next_request.context_basis.revision, 5);
        let prompt: serde_json::Value =
            serde_json::from_slice(&next_request.encoded_request).unwrap();
        assert_eq!(prompt["body"]["offline_hosts"], 1);
        assert_eq!(prompt["body"]["execution"], "playing");
        assert!(prompt.get("context").is_none());
        assert!(chat
            .history()
            .iter()
            .any(|item| item.text().get() == "retained history"));
    }

    #[test]
    fn line_workload_and_new_wake_replace_current_truth_while_prior_wake_is_stale() {
        let initial = context(4, true);
        let source = BodyConversationContextSource::new(&initial).unwrap();
        let first = match source.poll_after(None, |_| ()) {
            BodyConversationContextPoll::Current { fingerprint, .. } => fingerprint,
            other => panic!("initial current context not published: {other:?}"),
        };

        let mut changed = initial.clone();
        changed.basis.revision = 5;
        changed.active_plots.push("plot/voice".into());
        changed.lines.push(BodyConversationLine {
            line_id: "line/latimer-to-kitchen".into(),
            source_host_id: HostId::from("host/latimer"),
            target_host_id: HostId::from("host/kitchen"),
            availability: Some(LineAvailability::Unavailable),
            availability_sign_id: Some(SignId::from("sign/line/unavailable")),
        });
        assert_eq!(
            source.replace(&changed),
            Ok(BodyConversationContextReplacement::Published)
        );
        let changed_fingerprint = match source.poll_after(Some(first), <[u8]>::to_vec) {
            BodyConversationContextPoll::Current { fingerprint, value } => {
                let observed = conduit_chat::decode_body_conversation_context(&value).unwrap();
                assert_eq!(observed.active_plots, ["plot/home", "plot/voice"]);
                assert_eq!(
                    observed.lines[0].availability,
                    Some(LineAvailability::Unavailable)
                );
                fingerprint
            }
            other => panic!("line/workload replacement not published: {other:?}"),
        };

        let mut rewoken = changed.clone();
        rewoken.wake_sequence = 8;
        rewoken.wake_id = serde_json::from_str::<WakeId>("\"wake/current-context/8\"").unwrap();
        rewoken.basis.wake_sequence = 8;
        rewoken.basis.wake_id = rewoken.wake_id.clone();
        rewoken.basis.revision = 0;
        assert_eq!(
            source.replace(&rewoken),
            Ok(BodyConversationContextReplacement::Published)
        );
        assert!(matches!(
            source.poll_after(Some(changed_fingerprint), <[u8]>::to_vec),
            BodyConversationContextPoll::Current { value, .. }
                if conduit_chat::decode_body_conversation_context(&value)
                    .is_ok_and(|context| context.basis.wake_sequence == 8 && context.basis.revision == 0)
        ));

        let mut late_prior_wake = changed;
        late_prior_wake.basis.revision = u64::MAX;
        assert_eq!(
            source.replace(&late_prior_wake),
            Err(BodyConversationContextUpdateRefusal::StaleBasis)
        );
    }
}
