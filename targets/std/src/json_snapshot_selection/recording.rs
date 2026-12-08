//! Prospective exact recording offer for a separately selected file residence.
//! This is not installed or advertised until the Host owns its Back and observer.
use conduit_core::{
    resource_requirement, ActivePlayId, Back, BackOfferBuilder, BootId, BoundedResourceRef,
    CapabilityOffer, HostId, PlanId, ResourceAccessMode, ResourceContentRequirement,
    RUNTIME_MEMORY_RESOURCE_CLASS,
};
use conduit_dht11_observation::{
    recording::{
        PreparedRecordingChunk, PreparedRecordingReader, PreparedRecordingSnapshot,
        RecordingContext,
    },
    recording_publication::RecordingSnapshotBack,
    ObservationContract,
};
use conduit_std_offers::{
    json_snapshot_offer, JSON_SNAPSHOT_ACCESS_CLASS, JSON_SNAPSHOT_PREPARATION_BYTES,
    JSON_SNAPSHOT_PUBLISH_CALL,
};

pub(crate) const IMPLEMENTATION: &str = "std/file-environment-recording-publish@1";
const ARTIFACT: &str = "conduit-std-host/file-environment-recording@1";

/// Independently retained producer facts and checked schema for one finite
/// recording shape. This value grants no membership, Line, storage or ACK.
/// Its owner must fund its retained bytes separately from the selected Back.
pub struct RecordingSelection {
    host: HostId,
    boot: BootId,
    plan: PlanId,
    play: ActivePlayId,
    contract: ObservationContract,
    samples: usize,
}
impl RecordingSelection {
    /// Compare the original acquisition Boot, including when a later member
    /// Boot submits the exact retained generation for recovery.
    pub fn matches_producer(&self, host: &HostId, boot: &BootId) -> bool {
        &self.host == host && &self.boot == boot
    }

    /// Validate the selected generation before Owner custody is occupied. The
    /// Recorder Back still independently validates its input at execution.
    pub fn validate_generation(&self, payload: &[u8]) -> Result<(), String> {
        let content = core::str::from_utf8(payload)
            .map_err(|error| format!("recording generation is not UTF-8: {error}"))?;
        let mut reader = PreparedRecordingReader::prepare(self.context(), &self.contract)
            .map_err(|error| format!("prepare selected recording generation: {error:?}"))?;
        reader
            .read(content)
            .map_err(|error| format!("validate selected recording generation: {error:?}"))?;
        if reader.len() != self.samples {
            return Err("recording generation differs from selected sample count".into());
        }
        Ok(())
    }

    pub fn new(
        host: HostId,
        boot: BootId,
        plan: PlanId,
        play: ActivePlayId,
        contract: ObservationContract,
        samples: usize,
    ) -> Result<Self, String> {
        let selected = Self {
            host,
            boot,
            plan,
            play,
            contract,
            samples,
        };
        PreparedRecordingSnapshot::content_bytes(selected.context(), &selected.contract, samples)
            .map_err(|error| format!("recording producer selection: {error:?}"))?;
        selected
            .retained_backing_bytes()
            .ok_or("recording producer backing overflow")?;
        Ok(selected)
    }
    pub(crate) fn context(&self) -> RecordingContext<'_> {
        RecordingContext {
            host: &self.host,
            boot: &self.boot,
            plan: &self.plan,
            play: &self.play,
        }
    }
    pub(crate) fn contract(&self) -> &ObservationContract {
        &self.contract
    }
    pub(crate) fn samples(&self) -> usize {
        self.samples
    }
    /// Describe the exact selected offer; this neither grants nor starts it.
    pub fn offer_for(
        &self,
        content: ResourceContentRequirement,
        reference: &BoundedResourceRef,
    ) -> Result<CapabilityOffer, String> {
        offer(
            content,
            reference,
            self.context(),
            &self.contract,
            self.samples,
        )
    }
    /// Includes inline selection and reachable owned allocations, but excludes
    /// independently owned reference, Back, observer and construction scratch.
    pub fn retained_backing_bytes(&self) -> Option<usize> {
        core::mem::size_of::<Self>()
            .checked_add(self.host.0.capacity())?
            .checked_add(self.boot.0.capacity())?
            .checked_add(self.plan.0.capacity())?
            .checked_add(self.play.0.capacity())?
            .checked_add(self.contract.retained_backing_bytes()?)
    }
}

/// Construct only descriptive facts for the exact content and finite backing.
/// The actual Host, authority, directory and producer context remain separately
/// retained; this function neither installs an offer nor issues a grant.
pub(crate) fn offer(
    content: ResourceContentRequirement,
    reference: &BoundedResourceRef,
    producer: RecordingContext<'_>,
    contract: &ObservationContract,
    samples: usize,
) -> Result<CapabilityOffer, String> {
    if content.access != ResourceAccessMode::WriteCandidatePublish
        || reference.lifetime.expires_at.is_some()
        || reference.access_class.as_str() != JSON_SNAPSHOT_ACCESS_CLASS
        || content.accepts_reference(reference).is_err()
    {
        return Err("recording requires the exact immutable write generation".into());
    }
    let bytes = PreparedRecordingSnapshot::content_bytes(producer, contract, samples)
        .map_err(|error| format!("recording content extent: {error:?}"))?;
    if reference.extent.bytes != bytes as u64 || reference.extent.items != Some(1) {
        return Err("recording content differs from its selected extent".into());
    }
    let backing = RecordingSnapshotBack::preparation_backing_bound(contract, reference)
        .and_then(|n| n.checked_add(core::mem::size_of::<PreparedRecordingSnapshot>()))
        .and_then(|n| n.checked_add(core::mem::size_of::<PreparedRecordingChunk>()))
        .and_then(|n| n.checked_add(core::mem::size_of::<PreparedRecordingReader>()))
        .and_then(|n| n.checked_add(core::mem::size_of::<RecordingSnapshotBack>()))
        .and_then(|n| n.checked_add(JSON_SNAPSHOT_PREPARATION_BYTES as usize))
        .and_then(|n| u32::try_from(n).ok())
        .ok_or("recording preparation backing exceeds its finite profile")?;
    let generic = json_snapshot_offer(content).map_err(str::to_string)?;
    let kind = conduit_semantic_catalog::environment_recording_publish_kind()?;
    let mut host_calls = generic.host_calls;
    let [call] = host_calls.as_mut_slice() else {
        return Err("recording requires one selected snapshot Host Call".into());
    };
    if call.contract_id.as_str() != JSON_SNAPSHOT_PUBLISH_CALL {
        return Err("recording requires snapshot publication".into());
    }
    call.target_kind = Some(kind.kind_id.clone());
    let mut authority = generic.authority_requirements;
    let [grant] = authority.as_mut_slice() else {
        return Err("recording requires one independent authority".into());
    };
    grant.subject_kind = kind.kind_id.clone();
    let mut resources = generic.resource_requirements;
    let memory = resources
        .iter_mut()
        .find(|r| r.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS)
        .ok_or("recording has no preparation-memory requirement")?;
    *memory = resource_requirement(RUNTIME_MEMORY_RESOURCE_CLASS, backing);
    resources.sort();
    Ok(BackOfferBuilder::new(
        kind,
        Back {
            capability_id: IMPLEMENTATION.into(),
            implementation_id: IMPLEMENTATION.into(),
            execution_profile_id: generic.implementation.execution_profile_id,
            artifact_id: ARTIFACT.into(),
            host_calls,
            resource_requirements: resources,
            authority_requirements: authority,
        },
    )
    .build())
}

#[cfg(test)]
mod tests;
