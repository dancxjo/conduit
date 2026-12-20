//! Recover four-record actual-outcome checkpoints into the larger resident window.
use super::*;
use conduit_core::StructuredInfoType;

#[allow(dead_code)]
mod legacy {
    include!(concat!(env!("OUT_DIR"), "/episode_checkpoint_v3.rs"));
}

pub fn episode_checkpoint_v3_type() -> StructuredInfoType {
    legacy::EpisodeMemoryState::semantic_type().expect("previous actual-outcome checkpoint Type")
}

pub fn migrate_episode_checkpoint_v3(bytes: &[u8]) -> Result<Vec<u8>, EpisodeRefusal> {
    let malformed = |_| EpisodeRefusal::MemoryMalformed;
    if bytes.len() > MAXIMUM_EPISODE_CHECKPOINT_BYTES {
        return Err(EpisodeRefusal::MemoryMalformed);
    }
    let old = legacy::EpisodeMemoryState::decode(bytes).map_err(malformed)?;
    let owner = EpisodeMemoryOwner::from_structured(
        old.owner().clone().into_structured().map_err(malformed)?,
    )
    .map_err(malformed)?;
    let mut memories = BoundedSequence::new();
    let mut previous = 0;
    for item in old.memories().get() {
        if *item.episode() <= previous || item.episode() > old.completed() {
            return Err(EpisodeRefusal::MemoryMalformed);
        }
        previous = *item.episode();
        let memory =
            EpisodeMemory::from_structured(item.clone().into_structured().map_err(malformed)?)
                .map_err(malformed)?;
        memories
            .push(memory)
            .map_err(|_| EpisodeRefusal::MemoryMalformed)?;
    }
    let retained = EpisodeStoredRecall::new(memories).map_err(malformed)?;
    let migrated = EpisodeMemoryState::new(*old.completed(), retained, owner)
        .and_then(NativeRustBinding::encode)
        .map_err(malformed)?;
    if migrated.len() > MAXIMUM_EPISODE_CHECKPOINT_BYTES {
        return Err(EpisodeRefusal::MemoryMalformed);
    }
    Ok(migrated)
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
        assert_ne!(
            episode_checkpoint_v3_type(),
            crate::episode_memory_state_type()
        );
    }
}
