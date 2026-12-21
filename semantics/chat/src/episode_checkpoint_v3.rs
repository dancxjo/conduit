//! Recover four-record actual-outcome checkpoints into the larger resident window.
use super::*;
use conduit_core::{StructuredInfoType, StructuredInfoValue, StructuredInfoValueShape};

#[allow(dead_code)]
mod legacy {
    include!(concat!(env!("OUT_DIR"), "/episode_checkpoint_v3.rs"));
}

pub fn episode_checkpoint_v3_type() -> StructuredInfoType {
    legacy::EpisodeMemoryState::semantic_type().expect("previous actual-outcome checkpoint Type")
}

#[allow(dead_code)]
mod previous_window {
    include!(concat!(env!("OUT_DIR"), "/episode_checkpoint_v4.rs"));
}

pub fn episode_checkpoint_v4_type() -> StructuredInfoType {
    previous_window::EpisodeMemoryState::semantic_type()
        .expect("previous eight-record checkpoint Type")
}

pub fn migrate_episode_checkpoint_v3(bytes: &[u8]) -> Result<Vec<u8>, EpisodeRefusal> {
    migrate_actual_outcomes(bytes, episode_checkpoint_v3_type())
}

pub fn migrate_episode_checkpoint_v4(bytes: &[u8]) -> Result<Vec<u8>, EpisodeRefusal> {
    migrate_actual_outcomes(bytes, episode_checkpoint_v4_type())
}

fn migrate_actual_outcomes(
    bytes: &[u8],
    expected_type: StructuredInfoType,
) -> Result<Vec<u8>, EpisodeRefusal> {
    use EpisodeRefusal::MemoryMalformed;
    if bytes.len() > MAXIMUM_EPISODE_CHECKPOINT_BYTES {
        return Err(MemoryMalformed);
    }
    let value = StructuredInfoValue::from_canonical_bytes(bytes).map_err(|_| MemoryMalformed)?;
    if value.value_type() != &expected_type {
        return Err(MemoryMalformed);
    }
    let StructuredInfoValueShape::Record(fields) = value.shape() else {
        return Err(MemoryMalformed);
    };
    let field = |name| {
        fields
            .iter()
            .find(|field| field.name() == name)
            .map(|field| field.value())
            .ok_or(MemoryMalformed)
    };
    let StructuredInfoValueShape::Leaf(completed) = field("completed")?.shape() else {
        return Err(MemoryMalformed);
    };
    let completed = u64::from_le_bytes(completed.try_into().map_err(|_| MemoryMalformed)?);
    let owner = EpisodeMemoryOwner::from_structured(field("owner")?.clone())
        .map_err(|_| MemoryMalformed)?;
    let StructuredInfoValueShape::Collection(items) = field("memories")?.shape() else {
        return Err(MemoryMalformed);
    };
    let mut memories = BoundedSequence::<_, MAXIMUM_STORED_EPISODE_RECALL>::new();
    let mut previous = 0;
    for item in items {
        let memory = EpisodeMemory::from_structured(item.clone()).map_err(|_| MemoryMalformed)?;
        if *memory.episode() <= previous || *memory.episode() > completed {
            return Err(MemoryMalformed);
        }
        previous = *memory.episode();
        memories.push(memory).map_err(|_| MemoryMalformed)?;
    }
    encode_migrated_memory(completed, &owner, memories.as_slice())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_record_schema_migration_preserves_provider_loss_and_owner() {
        let memory = legacy::EpisodeMemory::new(
            5,
            None,
            legacy::EpisodeObservation::new(
                "hallway switch COPPER KITE".into(),
                "sign/episode/5".into(),
                true,
            )
            .unwrap(),
            legacy::EpisodeOutcome::provider_lost("attempt/5".into(), "model/selected".into())
                .unwrap(),
        )
        .unwrap();
        let old = legacy::EpisodeMemoryState::new(
            7,
            legacy::EpisodeRecall::new(BoundedSequence::try_from_iter([memory]).unwrap()).unwrap(),
            legacy::EpisodeMemoryOwner::bound("body/1".into(), "wake/2".into(), 2).unwrap(),
        )
        .unwrap();
        let old_bytes = old.clone().encode().unwrap();
        let migrated = migrate_episode_checkpoint_v3(&old_bytes).unwrap();
        let state = decode_episode_checkpoint(&migrated).unwrap();
        assert_eq!(state.completed(), old.completed());
        assert_eq!(
            state.owner().clone().into_structured().unwrap(),
            old.owner().clone().into_structured().unwrap(),
        );
        assert_eq!(
            state.memories().get()[0].clone().into_structured().unwrap(),
            old.memories().get()[0].clone().into_structured().unwrap(),
        );
        assert!(state.memories().get()[0].response().is_none());
        assert_eq!(state.retention(), &EpisodeRetentionUpdate::Unknown);
        assert_ne!(
            episode_checkpoint_v3_type(),
            crate::episode_memory_state_type()
        );
    }
}
