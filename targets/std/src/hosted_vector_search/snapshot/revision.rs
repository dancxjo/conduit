//! Preparation-time, one-step changes to a selected immutable corpus.
//! The owner serializes changes and selects the current reference. Publishing
//! a successor neither moves a catalogue pointer nor erases the predecessor.
use super::*;
use conduit_ai::{VectorIndexHandle, VectorIndexMutation, VectorIndexMutationReceipt};

pub enum ExactVectorChange<'a> {
    Insert(&'a Candidate),
    Upsert(&'a Candidate),
    Delete(&'a str),
}

pub struct PreparedVectorRevision {
    next: ExactVectorSnapshot,
    receipt: PublishedVectorRevision,
}

/// A receipt for publication of one immutable file. Member byte accounting
/// excludes the corpus envelope, whose full size is in the resource reference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublishedVectorRevision {
    pub predecessor: BoundedResourceRef,
    pub successor: BoundedResourceRef,
    pub mutation: VectorIndexMutationReceipt,
}

impl PreparedVectorRevision {
    /// Require both the owner's current content reference and the caller's
    /// generation-bound operation handle. A read grant cannot mint either.
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        contract: &VectorIndexContract,
        current: &BoundedResourceRef,
        selected: &SelectedJsonSnapshotResidence,
        read: &PlannedGear,
        authorization: VectorIndexAuthorization,
        handle: &VectorIndexHandle,
        mutation_identity: String,
        change: ExactVectorChange<'_>,
    ) -> Result<Self, SnapshotRefusal> {
        if current != selected.reference() {
            return Err(SnapshotRefusal::WrongContent);
        }
        let (mut records, membership) =
            ExactVectorSnapshot::read_checked(contract, selected, read)?;
        let mut state = VectorIndexState::from_retained_members(
            contract.clone(),
            vec![authorization],
            membership,
        )
        .map_err(SnapshotRefusal::Resource)?;
        let operation = match change {
            ExactVectorChange::Insert(item) | ExactVectorChange::Upsert(item) => {
                let stored_bytes = encode(item, &mut [0; LIMIT])? as u64;
                let source_identity = item.record.source_identity.clone();
                if matches!(change, ExactVectorChange::Insert(_)) {
                    VectorIndexMutation::Insert {
                        mutation_identity,
                        source_identity,
                        stored_bytes,
                    }
                } else {
                    VectorIndexMutation::Upsert {
                        mutation_identity,
                        source_identity,
                        stored_bytes,
                    }
                }
            }
            ExactVectorChange::Delete(source) => {
                if source.len() > conduit_ai::MAXIMUM_VECTOR_IDENTITY_BYTES {
                    return Err(SnapshotRefusal::Resource(
                        VectorIndexResourceRefusal::InvalidIdentity,
                    ));
                }
                VectorIndexMutation::Delete {
                    mutation_identity,
                    source_identity: source.into(),
                }
            }
        };
        let mutation = state
            .mutate(handle, operation)
            .map_err(SnapshotRefusal::Resource)?;
        match change {
            ExactVectorChange::Insert(item) => records.push(item.clone()),
            ExactVectorChange::Upsert(item) => {
                let prior = records
                    .iter_mut()
                    .find(|v| v.record.source_identity == mutation.source_identity)
                    .ok_or(SnapshotRefusal::SourceMismatch)?;
                *prior = item.clone();
            }
            ExactVectorChange::Delete(_) => {
                records.retain(|v| v.record.source_identity != mutation.source_identity)
            }
        }
        let (next, members) = ExactVectorSnapshot::prepare_with_members(&state.contract, &records)?;
        if state.members() != members {
            return Err(SnapshotRefusal::SourceMismatch);
        }
        let receipt = PublishedVectorRevision {
            predecessor: current.clone(),
            successor: next.reference().clone(),
            mutation,
        };
        Ok(Self { next, receipt })
    }

    pub fn reference(&self) -> &BoundedResourceRef {
        self.next.reference()
    }

    pub fn publish(
        &self,
        selected: &SelectedJsonSnapshotResidence,
        write: &PlannedGear,
    ) -> Result<PublishedVectorRevision, SnapshotRefusal> {
        self.next.publish(selected, write)?;
        Ok(self.receipt.clone())
    }

    /// Reconcile the exact prepared bytes under a newly selected write.
    pub fn reconcile_publication(
        &self,
        selected: &SelectedJsonSnapshotResidence,
        write: &PlannedGear,
    ) -> Result<PublishedVectorRevision, SnapshotRefusal> {
        self.next.reconcile_publication(selected, write)?;
        Ok(self.receipt.clone())
    }
}
