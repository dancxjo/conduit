//! Supervisor-owned, bounded current body-context feed.

use crate::kernel_preparation::{ImageMemoryLease, StagedImageMemory};
use conduit_body::BodyConversationContext;
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct BodyConversationContextSource {
    shared: Arc<Mutex<SourceState>>,
}

struct SourceState {
    _image_backing: Option<ImageMemoryLease>,
    basis: Option<SourceBasis>,
    encoded: Box<[u8]>,
    encoded_len: usize,
    staging: Box<[u8]>,
    fingerprint: [u8; 32],
    lost: bool,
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
        let source = Self::prepare_empty(None);
        source
            .replace(context)
            .map_err(|error| format!("Body conversation context: {error:?}"))?;
        Ok(source)
    }

    pub(crate) fn prepare_image(memory: &StagedImageMemory<'_>) -> Result<Self, String> {
        let bytes = 2 * conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES
            + core::mem::size_of::<Mutex<SourceState>>()
            + 2 * core::mem::size_of::<usize>()
            + ImageMemoryLease::owned_backing_bytes();
        let lease = memory.reserve(bytes)?;
        Ok(Self::prepare_empty(Some(lease)))
    }

    fn prepare_empty(image_backing: Option<ImageMemoryLease>) -> Self {
        Self {
            shared: Arc::new(Mutex::new(SourceState {
                _image_backing: image_backing,
                basis: None,
                encoded: vec![0; conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES].into_boxed_slice(),
                encoded_len: 0,
                staging: vec![0; conduit_chat::MAXIMUM_BODY_CHAT_CONTEXT_BYTES].into_boxed_slice(),
                fingerprint: [0; 32],
                lost: false,
            })),
        }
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
        let candidate = SourceBasis::from_context(context);
        if let Some(current) = state.basis {
            if candidate.body_sha256 != current.body_sha256 {
                return Err(BodyConversationContextUpdateRefusal::DifferentBody);
            }
            if candidate.wake_sequence < current.wake_sequence
                || (candidate.wake_sequence == current.wake_sequence
                    && candidate.revision < current.revision)
            {
                return Err(BodyConversationContextUpdateRefusal::StaleBasis);
            }
        }
        let staging_len =
            conduit_chat::encode_body_conversation_context_slice(context, &mut state.staging)
                .map_err(|_| BodyConversationContextUpdateRefusal::InvalidContext)?;
        if state.basis == Some(candidate) {
            return if state.staging[..staging_len] == state.encoded[..state.encoded_len] {
                Ok(BodyConversationContextReplacement::Coalesced)
            } else {
                Err(BodyConversationContextUpdateRefusal::ConflictingBasis)
            };
        }
        if let Some(current) = state.basis {
            if candidate.wake_sequence == current.wake_sequence
                && candidate.wake_sha256 != current.wake_sha256
            {
                return Err(BodyConversationContextUpdateRefusal::ConflictingBasis);
            }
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
    fn prepared_source_waits_for_a_valid_first_snapshot() {
        let source = BodyConversationContextSource::prepare_empty(None);
        let capacity = source.allocation_capacity();
        let mut invalid = context(4, true);
        invalid.basis.wake_sequence += 1;
        assert_eq!(
            source.replace(&invalid),
            Err(BodyConversationContextUpdateRefusal::InvalidContext)
        );
        assert_eq!(
            source.poll_after(None, |_| panic!("empty source published a value")),
            BodyConversationContextPoll::<()>::Pending
        );

        let first = context(3, true);
        assert_eq!(
            source.replace(&first),
            Ok(BodyConversationContextReplacement::Published)
        );
        let expected = conduit_chat::encode_body_conversation_context(&first).unwrap();
        assert!(matches!(
            source.poll_after(None, <[u8]>::to_vec),
            BodyConversationContextPoll::Current { value, .. } if value == expected
        ));
        assert_eq!(source.allocation_capacity(), capacity);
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
