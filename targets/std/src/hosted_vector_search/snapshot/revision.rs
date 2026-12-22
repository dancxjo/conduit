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
        let (records, membership) = ExactVectorSnapshot::read_checked(contract, selected, read)?;
        let (state, records, mutation) = revise(
            contract,
            records,
            membership,
            authorization,
            handle,
            mutation_identity,
            change,
        )?;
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

fn revise(
    contract: &VectorIndexContract,
    mut records: Vec<Candidate>,
    membership: Vec<VectorIndexMember>,
    authorization: VectorIndexAuthorization,
    handle: &VectorIndexHandle,
    mutation_identity: String,
    change: ExactVectorChange<'_>,
) -> Result<(VectorIndexState, Vec<Candidate>, VectorIndexMutationReceipt), SnapshotRefusal> {
    let mut state =
        VectorIndexState::from_retained_members(contract.clone(), vec![authorization], membership)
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
    Ok((state, records, mutation))
}

/// An authorized candidate, never evidence of publication or a Current change.
/// Pages carry their generation, so every retained record is encoded anew.
/// The owner must select individual writes before publishing the manifest.
pub struct PreparedPagedRevision {
    predecessor: BoundedResourceRef,
    manifest: ExactVectorManifest,
    pages: Vec<ExactVectorSnapshot>,
    mutation: VectorIndexMutationReceipt,
}

impl PreparedPagedRevision {
    #[allow(clippy::too_many_arguments)]
    pub fn prepare(
        contract: &VectorIndexContract,
        current: &BoundedResourceRef,
        manifest: &ExactVectorManifest,
        selections: &[(SelectedJsonSnapshotResidence, PlannedGear)],
        authorization: VectorIndexAuthorization,
        handle: &VectorIndexHandle,
        mutation_identity: String,
        change: ExactVectorChange<'_>,
    ) -> Result<Self, SnapshotRefusal> {
        if current != manifest.root().reference() {
            return Err(SnapshotRefusal::WrongContent);
        }
        let (records, membership) = manifest.read_members(contract, selections)?;
        let (state, mut records, mutation) = revise(
            contract,
            records,
            membership,
            authorization,
            handle,
            mutation_identity,
            change,
        )?;
        records.sort_unstable_by(|a, b| a.record.source_identity.cmp(&b.record.source_identity));
        if records.len() > MAXIMUM_EXACT_PAGES {
            return Err(SnapshotRefusal::Capacity);
        }
        let mut pages = Vec::with_capacity(records.len());
        let mut descriptors = Vec::with_capacity(records.len());
        for (record, expected) in records.iter().zip(state.members()) {
            let (page, actual) = ExactVectorSnapshot::prepare_with_members(
                &state.contract,
                std::slice::from_ref(record),
            )?;
            if actual.as_slice() != std::slice::from_ref(expected) {
                return Err(SnapshotRefusal::SourceMismatch);
            }
            descriptors.push((page.reference.lifetime.version, page.reference.extent.bytes));
            pages.push(page);
        }
        if pages.len() != records.len() || pages.len() != state.members().len() {
            return Err(SnapshotRefusal::SourceMismatch);
        }
        let manifest = ExactVectorManifest::assemble(&state.contract, descriptors)?;
        Ok(Self {
            predecessor: current.clone(),
            manifest,
            pages,
            mutation,
        })
    }
    pub fn predecessor(&self) -> &BoundedResourceRef {
        &self.predecessor
    }
    pub fn manifest(&self) -> &ExactVectorManifest {
        &self.manifest
    }
    pub fn pages(&self) -> &[ExactVectorSnapshot] {
        &self.pages
    }
    pub fn proposed_mutation(&self) -> &VectorIndexMutationReceipt {
        &self.mutation
    }
}
