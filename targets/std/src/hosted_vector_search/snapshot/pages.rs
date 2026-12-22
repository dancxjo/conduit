//! Small, non-sensitive exact corpora above the single snapshot bound.
//! An immutable manifest contains only version and length per page. Root
//! selects every file independently and retains the current manifest reference.
use super::*;

pub const MAXIMUM_EXACT_PAGES: usize = 24;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    index: String,
    generation: u64,
    profile: conduit_ai::EmbeddingProfile,
    pages: Vec<(ResourceVersionIdentity, u64)>,
}

pub struct ExactVectorManifest {
    root: ExactVectorSnapshot,
    pages: Vec<BoundedResourceRef>,
}

/// Derived from the complete checked pages. A location is not a read grant.
/// The caller must keep this lookup paired with its original query adapter.
pub struct ExactVectorPageLookup {
    generation: u64,
    entries: Vec<(String, BoundedResourceRef)>,
}

impl ExactVectorPageLookup {
    pub fn locate(
        &self,
        hit: &conduit_ai::SimilarityHit<String>,
    ) -> Result<&BoundedResourceRef, SnapshotRefusal> {
        if hit.index_generation != self.generation {
            return Err(SnapshotRefusal::WrongGeneration);
        }
        let index = self
            .entries
            .binary_search_by(|(source, _)| source.cmp(&hit.source_identity))
            .map_err(|_| SnapshotRefusal::SourceMismatch)?;
        Ok(&self.entries[index].1)
    }
}

impl ExactVectorManifest {
    /// Preparation only. Pages must be published before selecting this root.
    /// Page order is canonical by source identity, independent of input order.
    pub fn prepare(
        contract: &VectorIndexContract,
        records: &[Candidate],
    ) -> Result<Self, SnapshotRefusal> {
        contract.validate().map_err(SnapshotRefusal::Resource)?;
        if records.len() > MAXIMUM_EXACT_PAGES
            || records.len() > contract.bounds.maximum_items as usize
        {
            return Err(SnapshotRefusal::Capacity);
        }
        let mut sorted: Vec<_> = records.iter().collect();
        sorted.sort_unstable_by_key(|item| &item.record.source_identity);
        if sorted
            .windows(2)
            .any(|pair| pair[0].record.source_identity == pair[1].record.source_identity)
        {
            return Err(SnapshotRefusal::Resource(
                VectorIndexResourceRefusal::SourceAlreadyPresent,
            ));
        }
        let mut pages = Vec::with_capacity(records.len());
        for record in sorted {
            let page = ExactVectorSnapshot::prepare(contract, std::slice::from_ref(record))?;
            pages.push((page.reference.lifetime.version, page.reference.extent.bytes));
        }
        Self::assemble(contract, pages)
    }

    pub(super) fn assemble(
        contract: &VectorIndexContract,
        pages: Vec<(ResourceVersionIdentity, u64)>,
    ) -> Result<Self, SnapshotRefusal> {
        contract.validate().map_err(SnapshotRefusal::Resource)?;
        if pages.len() > MAXIMUM_EXACT_PAGES || pages.len() > contract.bounds.maximum_items as usize
        {
            return Err(SnapshotRefusal::Capacity);
        }
        let manifest = Manifest {
            index: contract.index_identity.clone(),
            generation: contract.generation,
            profile: contract.embedding_profile.clone(),
            pages,
        };
        let mut bytes = [0; LIMIT];
        let length = encode(&manifest, &mut bytes)?;
        let root = ExactVectorSnapshot::from_encoded(contract, bytes, length)?;
        let mut total = length as u64;
        let mut pages = Vec::with_capacity(manifest.pages.len());
        for (version, extent) in manifest.pages {
            if !(1..=LIMIT as u64).contains(&extent) {
                return Err(SnapshotRefusal::Capacity);
            }
            total += extent;
            if total > contract.bounds.maximum_storage_bytes {
                return Err(SnapshotRefusal::Capacity);
            }
            let mut reference = root.reference.clone();
            reference.lifetime.version = version;
            reference.extent.bytes = extent;
            reference
                .validate()
                .map_err(|_| SnapshotRefusal::WrongContent)?;
            pages.push(reference);
        }
        Ok(Self { root, pages })
    }

    pub fn root(&self) -> &ExactVectorSnapshot {
        &self.root
    }
    pub fn pages(&self) -> &[BoundedResourceRef] {
        &self.pages
    }

    /// Reading the manifest confers no right to read its pages.
    pub fn read(
        contract: &VectorIndexContract,
        selected: &SelectedJsonSnapshotResidence,
        placement: &PlannedGear,
    ) -> Result<Self, SnapshotRefusal> {
        let reference = selected.reference();
        let mut reader = selected.prepare_operation(placement)?;
        let [authority] = placement.authority.as_slice() else {
            return Err(SnapshotRefusal::WrongContent);
        };
        let encoded = reference
            .encode()
            .map_err(|_| SnapshotRefusal::WrongContent)?;
        let bytes = reader.read(authority, &encoded)?;
        Self::from_json_text(contract, reference, bytes)
    }

    /// Validate the bounded output of an independently selected read Play.
    /// The owner supplies its current reference. No page authority is implied.
    pub fn from_json_text(
        contract: &VectorIndexContract,
        reference: &BoundedResourceRef,
        bytes: &[u8],
    ) -> Result<Self, SnapshotRefusal> {
        if bytes.len() > LIMIT
            || bytes.len() as u64 != reference.extent.bytes
            || version(bytes) != reference.lifetime.version
        {
            return Err(SnapshotRefusal::WrongContent);
        }
        let manifest: Manifest =
            serde_json::from_slice(bytes).map_err(|_| SnapshotRefusal::InvalidEncoding)?;
        if manifest.index != contract.index_identity || manifest.generation != contract.generation {
            return Err(SnapshotRefusal::WrongGeneration);
        }
        if manifest.profile != contract.embedding_profile {
            return Err(SnapshotRefusal::Resource(
                VectorIndexResourceRefusal::InvalidEmbeddingProfile,
            ));
        }
        let checked = Self::assemble(contract, manifest.pages)?;
        if checked.root.reference() != reference || &checked.root.bytes[..bytes.len()] != bytes {
            return Err(SnapshotRefusal::WrongContent);
        }
        Ok(checked)
    }

    /// Preparation-time inventory for an owner maintaining a selected snapshot.
    /// Validate every page before returning any source IDs. A missing page is
    /// not proof of absence. This performs no similarity query and conveys
    /// neither write nor deletion authority.
    pub fn sources_for_value(
        &self,
        contract: &VectorIndexContract,
        current: &BoundedResourceRef,
        selections: &[(SelectedJsonSnapshotResidence, PlannedGear)],
        value: &str,
    ) -> Result<Vec<String>, SnapshotRefusal> {
        if current != self.root.reference() {
            return Err(SnapshotRefusal::WrongContent);
        }
        let (records, _) = self.read_members(contract, selections)?;
        Ok(records
            .into_iter()
            .filter(|item| item.record.value == value)
            .map(|item| item.record.source_identity)
            .collect())
    }

    /// No partial adapter escapes on a missing, reordered or substituted page.
    pub fn reopen(
        &self,
        process: &str,
        contract: VectorIndexContract,
        authorization: VectorIndexAuthorization,
        selections: &[(SelectedJsonSnapshotResidence, PlannedGear)],
    ) -> Result<(ExactVectorSearchAdapter, ExactVectorPageLookup), SnapshotRefusal> {
        if !authorization.authority.query {
            return Err(SnapshotRefusal::Resource(
                VectorIndexResourceRefusal::QueryNotAuthorized,
            ));
        }
        let (records, membership) = self.read_members(&contract, selections)?;
        let lookup = ExactVectorPageLookup {
            generation: contract.generation,
            entries: records
                .iter()
                .zip(&self.pages)
                .map(|(r, page)| (r.record.source_identity.clone(), page.clone()))
                .collect(),
        };
        let name = authorization.authority_identity.clone();
        let state =
            VectorIndexState::from_retained_members(contract, vec![authorization], membership)
                .map_err(SnapshotRefusal::Resource)?;
        let handle = state.handle(&name).map_err(SnapshotRefusal::Resource)?;
        let adapter = ExactVectorSearchAdapter::new(process, state, handle, records, false)
            .map_err(SnapshotRefusal::Adapter)?;
        Ok((adapter, lookup))
    }

    pub(super) fn read_members(
        &self,
        contract: &VectorIndexContract,
        selections: &[(SelectedJsonSnapshotResidence, PlannedGear)],
    ) -> Result<(Vec<Candidate>, Vec<VectorIndexMember>), SnapshotRefusal> {
        if selections.len() != self.pages.len() {
            return Err(SnapshotRefusal::WrongContent);
        }
        // Check the current contract and aggregate budget before opening any
        // page, even for an empty manifest.
        let descriptors = self
            .pages
            .iter()
            .map(|r| (r.lifetime.version, r.extent.bytes))
            .collect();
        if Self::assemble(contract, descriptors)?.root.reference != self.root.reference {
            return Err(SnapshotRefusal::WrongContent);
        }
        let mut records = Vec::with_capacity(self.pages.len());
        let mut membership = Vec::with_capacity(self.pages.len());
        for (expected, (selected, placement)) in self.pages.iter().zip(selections) {
            if expected != selected.reference() {
                return Err(SnapshotRefusal::WrongContent);
            }
            let (mut page, mut members) =
                ExactVectorSnapshot::read_checked(contract, selected, placement)?;
            if page.len() != 1 || members.len() != 1 {
                return Err(SnapshotRefusal::SourceMismatch);
            }
            records.append(&mut page);
            membership.append(&mut members);
        }
        if records
            .windows(2)
            .any(|p| p[0].record.source_identity >= p[1].record.source_identity)
        {
            return Err(SnapshotRefusal::WrongContent);
        }
        Ok((records, membership))
    }
}
