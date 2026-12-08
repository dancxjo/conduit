//! Bounded recovery for the eight-record checkpoint candidate.
use super::*;
pub use crate::generated::{EpisodeHistoryCheckpointV1, EpisodeHistoryRecordsV1};

pub const MAXIMUM_HISTORY_BYTES: usize = 16_384;

pub fn upgrade(bytes: &[u8]) -> Result<Vec<u8>, EpisodeRefusal> {
    let prior = decode_episode_checkpoint(bytes)?;
    let history = BoundedSequence::try_from_iter(prior.memories().get().iter().cloned())
        .map_err(|_| EpisodeRefusal::Encoding)?;
    let bytes = EpisodeHistoryCheckpointV1::new(
        *prior.completed(),
        EpisodeHistoryRecordsV1::new(history).map_err(|_| EpisodeRefusal::Encoding)?,
        prior.owner().clone(),
    )
    .and_then(|checkpoint| checkpoint.encode())
    .map_err(|_| EpisodeRefusal::Encoding)?;
    recover(&bytes)?;
    Ok(bytes)
}

pub fn recover(bytes: &[u8]) -> Result<EpisodeHistoryCheckpointV1, EpisodeRefusal> {
    if bytes.len() > MAXIMUM_HISTORY_BYTES {
        return Err(EpisodeRefusal::MemoryMalformed);
    }
    let history =
        EpisodeHistoryCheckpointV1::decode(bytes).map_err(|_| EpisodeRefusal::MemoryMalformed)?;
    let mut previous = 0;
    for record in history.memories().get() {
        let episode = *record.episode();
        if episode <= previous || episode > *history.completed() {
            return Err(EpisodeRefusal::MemoryOutOfOrder);
        }
        previous = episode;
    }
    Ok(history)
}

impl EpisodeComposer {
    /// Compose from a recovered history using ordinary lexical selection and the
    /// existing bounded pending value and model prompt.
    pub fn compose_from_history(
        &mut self,
        observation: EpisodeObservation,
        encoded: &[u8],
    ) -> Result<(), EpisodeRefusal> {
        self.staged = None;
        let history = recover(encoded)?;
        self.check_memory_identity(*history.completed(), history.owner())?;
        self.compose_from_records(
            observation,
            *history.completed(),
            history.memories().get().as_slice(),
            None,
            true,
        )
    }
}

pub fn checkpoint_type() -> conduit_core::StructuredInfoType {
    EpisodeHistoryCheckpointV1::semantic_type().expect("history checkpoint Type")
}

/// Advance an existing history from the next committed resident Current.
pub fn advance(history: &[u8], resident: &[u8]) -> Result<Vec<u8>, EpisodeRefusal> {
    let history = recover(history)?;
    let resident = decode_episode_checkpoint(resident)?;
    let newest = resident
        .memories()
        .get()
        .as_slice()
        .last()
        .filter(|record| record.episode() == resident.completed());
    next(&history, *resident.completed(), resident.owner(), newest)
}

/// Play-scoped history Current with a separately staged kernel emission.
pub struct EpisodeHistoryCell {
    committed: Vec<u8>,
    staged: Option<Vec<u8>>,
}

impl EpisodeHistoryCell {
    pub fn from_checkpoint(bytes: &[u8]) -> Result<Self, EpisodeRefusal> {
        recover(bytes)?;
        Ok(Self {
            committed: bytes.to_vec(),
            staged: None,
        })
    }

    pub fn current(&self) -> &[u8] {
        self.staged.as_deref().unwrap_or(&self.committed)
    }

    pub fn apply(&mut self, bytes: &[u8]) -> Result<&[u8], EpisodeRefusal> {
        self.staged = None;
        if bytes.len() > MAXIMUM_EPISODE_RECORD_BYTES {
            return Err(EpisodeRefusal::MemoryMalformed);
        }
        let record = EpisodeRecord::decode(bytes).map_err(|_| EpisodeRefusal::MemoryMalformed)?;
        let history = recover(&self.committed)?;
        let owner = EpisodeMemoryOwner::bound(
            record.body_id().clone(),
            record.wake_id().clone(),
            *record.wake_sequence(),
        )
        .map_err(|_| EpisodeRefusal::MemoryMalformed)?;
        let memory = record
            .retained()
            .then(|| retained_memory(&record))
            .transpose()?;
        self.staged = Some(next(&history, *record.episode(), &owner, memory.as_ref())?);
        Ok(self.current())
    }

    pub fn commit(&mut self) {
        if let Some(next) = self.staged.take() {
            self.committed = next;
        }
    }

    pub fn cancel(&mut self) {
        self.staged = None;
    }
}

fn next(
    history: &EpisodeHistoryCheckpointV1,
    completed: u64,
    owner: &EpisodeMemoryOwner,
    newest: Option<&EpisodeMemory>,
) -> Result<Vec<u8>, EpisodeRefusal> {
    if history.completed().checked_add(1) != Some(completed) {
        return Err(EpisodeRefusal::MemoryOutOfOrder);
    }
    if *history.completed() != 0 && history.owner() != owner {
        return Err(EpisodeRefusal::ContextChangedIdentity);
    }
    let previous = history.memories().get().as_slice();
    let first = usize::from(newest.is_some() && previous.len() == 8);
    for skip in first..=previous.len() {
        let records =
            BoundedSequence::try_from_iter(previous[skip..].iter().chain(newest).cloned())
                .map_err(|_| EpisodeRefusal::Encoding)?;
        let encoded = EpisodeHistoryCheckpointV1::new(
            completed,
            EpisodeHistoryRecordsV1::new(records).map_err(|_| EpisodeRefusal::Encoding)?,
            owner.clone(),
        )
        .and_then(|value| value.encode())
        .map_err(|_| EpisodeRefusal::Encoding)?;
        if encoded.len() <= MAXIMUM_HISTORY_BYTES {
            return Ok(encoded);
        }
    }
    Err(EpisodeRefusal::Encoding)
}
