//! Preparation-time recovery of a single immutable, non-sensitive exact corpus.
//! The owner supplies the current version and independent storage and query
//! authority. A retained file is never an index handle or a grant.
use super::{ExactVectorSearchAdapter, ExactVectorSearchCandidate, VectorIndexState};
use crate::json_snapshot_file::{JsonSnapshotFileRefusal, SelectedJsonSnapshotResidence};
use conduit_ai::{
    VectorIndexAuthorization, VectorIndexContract, VectorIndexMember, VectorIndexResourceRefusal,
    VectorRefusal,
};
use conduit_core::{
    semantic_digest, BoundedResourceRef, PlannedGear, ResourceSemanticIdentity,
    ResourceVersionIdentity,
};
use serde::{Deserialize, Serialize};

mod pages;
pub use pages::{ExactVectorManifest, ExactVectorPageLookup, MAXIMUM_EXACT_PAGES};
mod revision;
pub use revision::{
    ExactVectorChange, PreparedPagedRevision, PreparedVectorRevision, PublishedVectorRevision,
};

const LIMIT: usize = conduit_std_offers::JSON_SNAPSHOT_MAXIMUM_BYTES as usize;
type Candidate = ExactVectorSearchCandidate<String>;

#[derive(Debug)]
pub enum SnapshotRefusal {
    Storage(JsonSnapshotFileRefusal),
    Resource(VectorIndexResourceRefusal),
    InvalidRecord(VectorRefusal),
    InvalidEncoding,
    WrongGeneration,
    WrongContent,
    SourceMismatch,
    Capacity,
    Adapter(String),
}

impl From<JsonSnapshotFileRefusal> for SnapshotRefusal {
    fn from(error: JsonSnapshotFileRefusal) -> Self {
        Self::Storage(error)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Corpus<T> {
    index: String,
    generation: u64,
    profile: conduit_ai::EmbeddingProfile,
    records: T,
}

/// No operation authority. Supply the reference to the ordinary snapshot
/// selection process before publishing the prepared bytes.
pub struct ExactVectorSnapshot {
    bytes: [u8; LIMIT],
    reference: BoundedResourceRef,
}

fn version(bytes: &[u8]) -> ResourceVersionIdentity {
    ResourceVersionIdentity::from_digest(semantic_digest("vector/exact-corpus@1", bytes))
}

fn encode(value: &impl Serialize, output: &mut [u8]) -> Result<usize, SnapshotRefusal> {
    let mut writer = std::io::Cursor::new(output);
    serde_json::to_writer(&mut writer, value).map_err(|_| SnapshotRefusal::Capacity)?;
    Ok(writer.position() as usize)
}

fn members(
    contract: &VectorIndexContract,
    records: &[Candidate],
) -> Result<Vec<VectorIndexMember>, SnapshotRefusal> {
    contract.validate().map_err(SnapshotRefusal::Resource)?;
    if records.len() > contract.bounds.maximum_items as usize {
        return Err(SnapshotRefusal::Capacity);
    }
    let mut scratch = [0; LIMIT];
    records
        .iter()
        .map(|item| {
            item.record
                .validate()
                .map_err(SnapshotRefusal::InvalidRecord)?;
            if item.record.embedding.profile() != &contract.embedding_profile {
                return Err(SnapshotRefusal::Resource(
                    VectorIndexResourceRefusal::InvalidEmbeddingProfile,
                ));
            }
            Ok(VectorIndexMember {
                source_identity: item.record.source_identity.clone(),
                stored_bytes: encode(item, &mut scratch)? as u64,
            })
        })
        .collect()
}

impl ExactVectorSnapshot {
    pub fn prepare(
        contract: &VectorIndexContract,
        records: &[Candidate],
    ) -> Result<Self, SnapshotRefusal> {
        Self::prepare_with_members(contract, records).map(|(snapshot, _)| snapshot)
    }

    fn prepare_with_members(
        contract: &VectorIndexContract,
        records: &[Candidate],
    ) -> Result<(Self, Vec<VectorIndexMember>), SnapshotRefusal> {
        let mut membership = members(contract, records)?;
        membership.sort_unstable_by(|a, b| a.source_identity.cmp(&b.source_identity));
        if membership
            .windows(2)
            .any(|pair| pair[0].source_identity == pair[1].source_identity)
        {
            return Err(SnapshotRefusal::Resource(
                VectorIndexResourceRefusal::SourceAlreadyPresent,
            ));
        }
        let mut bytes = [0; LIMIT];
        let len = encode(
            &Corpus {
                index: contract.index_identity.clone(),
                generation: contract.generation,
                profile: contract.embedding_profile.clone(),
                records,
            },
            &mut bytes,
        )?;
        Ok((Self::from_encoded(contract, bytes, len)?, membership))
    }

    fn from_encoded(
        contract: &VectorIndexContract,
        bytes: [u8; LIMIT],
        len: usize,
    ) -> Result<Self, SnapshotRefusal> {
        if len as u64 > contract.bounds.maximum_storage_bytes {
            return Err(SnapshotRefusal::Capacity);
        }
        conduit_web::validate_json_text(&bytes[..len])
            .map_err(|_| SnapshotRefusal::InvalidEncoding)?;
        let reference = BoundedResourceRef {
            identity: ResourceSemanticIdentity::from_digest(semantic_digest(
                "vector/exact-index@1",
                contract.index_identity.as_bytes(),
            )),
            content_profile: conduit_core::kind_id("text/json-utf8@1"),
            access_class: conduit_std_offers::JSON_SNAPSHOT_ACCESS_CLASS.into(),
            extent: conduit_core::ResourceExtent {
                bytes: len as u64,
                items: Some(1),
            },
            lifetime: conduit_core::ResourceLifetime {
                version: version(&bytes[..len]),
                expires_at: None,
            },
        };
        Ok(Self { bytes, reference })
    }

    pub fn reference(&self) -> &BoundedResourceRef {
        &self.reference
    }

    /// Exact prepared JsonText input for a selected snapshot publication Gear.
    /// Preparing bytes alone neither publishes a generation nor grants access.
    pub fn json_text(&self) -> &[u8] {
        &self.bytes[..self.reference.extent.bytes as usize]
    }

    pub fn publish(
        &self,
        selected: &SelectedJsonSnapshotResidence,
        placement: &PlannedGear,
    ) -> Result<(), SnapshotRefusal> {
        self.write_selected(selected, placement, false)
    }

    /// Explicitly finish a staged publication or confirm an identical published
    /// generation. The owner must supply current write authority again. Missing
    /// files stay missing and conflicting bytes are never replaced.
    pub fn reconcile_publication(
        &self,
        selected: &SelectedJsonSnapshotResidence,
        placement: &PlannedGear,
    ) -> Result<(), SnapshotRefusal> {
        self.write_selected(selected, placement, true)
    }

    fn write_selected(
        &self,
        selected: &SelectedJsonSnapshotResidence,
        placement: &PlannedGear,
        recover: bool,
    ) -> Result<(), SnapshotRefusal> {
        if selected.reference() != &self.reference {
            return Err(SnapshotRefusal::WrongContent);
        }
        let mut writer = selected.prepare_operation(placement)?;
        let [authority] = placement.authority.as_slice() else {
            return Err(SnapshotRefusal::WrongContent);
        };
        let bytes = &self.bytes[..self.reference.extent.bytes as usize];
        if recover {
            writer.reconcile_selected(authority, bytes, false)?;
        } else {
            writer.publish(authority, bytes)?;
        }
        Ok(())
    }
}

impl ExactVectorSnapshot {
    /// Preparation-time source fetch. The caller retains the exact reference used
    /// for search and independently selects a read of that corpus. A hit only
    /// identifies a record, and cannot grant access or attest to its ranking.
    pub fn fetch_source(
        contract: &VectorIndexContract,
        searched: &BoundedResourceRef,
        hit: &conduit_ai::SimilarityHit<String>,
        selected: &SelectedJsonSnapshotResidence,
        placement: &PlannedGear,
    ) -> Result<conduit_ai::VectorRecord<String>, SnapshotRefusal> {
        if searched != selected.reference() {
            return Err(SnapshotRefusal::WrongContent);
        }
        if hit.index_generation != contract.generation {
            return Err(SnapshotRefusal::WrongGeneration);
        }
        let (records, _) = Self::read_checked(contract, selected, placement)?;
        records
            .into_iter()
            .map(|item| item.record)
            .find(|record| {
                record.source_identity == hit.source_identity
                    && record.resource_identity == hit.resource_identity
                    && record.value == hit.value
                    && record.temporal_provenance == hit.temporal_provenance
            })
            .ok_or(SnapshotRefusal::SourceMismatch)
    }

    fn read_checked(
        contract: &VectorIndexContract,
        selected: &SelectedJsonSnapshotResidence,
        placement: &PlannedGear,
    ) -> Result<(Vec<Candidate>, Vec<VectorIndexMember>), SnapshotRefusal> {
        let reference = selected.reference();
        let mut reader = selected.prepare_operation(placement)?;
        let [authority] = placement.authority.as_slice() else {
            return Err(SnapshotRefusal::WrongContent);
        };
        let encoded = reference
            .encode()
            .map_err(|_| SnapshotRefusal::WrongContent)?;
        let bytes = reader.read(authority, &encoded)?;
        if version(bytes) != reference.lifetime.version {
            return Err(SnapshotRefusal::WrongContent);
        }
        let corpus: Corpus<Vec<Candidate>> =
            serde_json::from_slice(bytes).map_err(|_| SnapshotRefusal::InvalidEncoding)?;
        if corpus.index != contract.index_identity || corpus.generation != contract.generation {
            return Err(SnapshotRefusal::WrongGeneration);
        }
        if corpus.profile != contract.embedding_profile {
            return Err(SnapshotRefusal::Resource(
                VectorIndexResourceRefusal::InvalidEmbeddingProfile,
            ));
        }
        let (canonical, membership) =
            ExactVectorSnapshot::prepare_with_members(contract, &corpus.records)?;
        if canonical.reference() != reference || &canonical.bytes[..bytes.len()] != bytes {
            return Err(SnapshotRefusal::WrongContent);
        }
        Ok((corpus.records, membership))
    }
}

impl ExactVectorSearchAdapter {
    pub fn reopen_snapshot(
        process: &str,
        contract: VectorIndexContract,
        authorization: VectorIndexAuthorization,
        selected: &SelectedJsonSnapshotResidence,
        placement: &PlannedGear,
    ) -> Result<Self, SnapshotRefusal> {
        if !authorization.authority.query {
            return Err(SnapshotRefusal::Resource(
                VectorIndexResourceRefusal::QueryNotAuthorized,
            ));
        }
        let (records, membership) =
            ExactVectorSnapshot::read_checked(&contract, selected, placement)?;
        let name = authorization.authority_identity.clone();
        let state =
            VectorIndexState::from_retained_members(contract, vec![authorization], membership)
                .map_err(SnapshotRefusal::Resource)?;
        let handle = state.handle(&name).map_err(SnapshotRefusal::Resource)?;
        Self::new(process, state, handle, records, false).map_err(SnapshotRefusal::Adapter)
    }
}
