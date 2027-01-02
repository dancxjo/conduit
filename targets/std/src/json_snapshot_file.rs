//! One explicitly selected immutable JSON generation; no inventory or ACK policy.
use conduit_core::{
    AuthorityBinding, AuthorityGrant, BoundedResourceRef, CapabilityOffer, HostBaseId, PlannedGear,
    ResourceReferenceBinding, RUNTIME_MEMORY_RESOURCE_CLASS,
};
use conduit_linux_snapshot_store::{
    FileSnapshotRefusal, PreparedFileSnapshot, SnapshotDirectory, SnapshotPreparationRefusal,
    SnapshotRecordSelection, SnapshotValueRefusal, TypedSnapshotOperation,
};
use conduit_std_offers::*;

mod recording;

#[derive(Debug)]
pub enum JsonSnapshotFileRefusal {
    InvalidBinding,
    WrongReference,
    InvalidJson(conduit_web::JsonRefusal),
    Unavailable,
    File(FileSnapshotRefusal),
}
impl From<FileSnapshotRefusal> for JsonSnapshotFileRefusal {
    fn from(value: FileSnapshotRefusal) -> Self {
        Self::File(value)
    }
}
pub(crate) fn validate_reference(
    reference: &BoundedResourceRef,
) -> Result<(), JsonSnapshotFileRefusal> {
    reference
        .validate()
        .map_err(|_| JsonSnapshotFileRefusal::WrongReference)?;
    if reference.content_profile.as_str() != "text/json-utf8@1"
        || reference.access_class.as_str() != JSON_SNAPSHOT_ACCESS_CLASS
        || !(1..=u64::from(JSON_SNAPSHOT_MAXIMUM_BYTES)).contains(&reference.extent.bytes)
        || reference.extent.items != Some(1)
        || reference.lifetime.expires_at.is_some()
    {
        return Err(JsonSnapshotFileRefusal::WrongReference);
    }
    Ok(())
}
/// Root-owned directory FD and descriptive exact reference. Construction grants
/// no write/read authority, disk reservation, Host offer or operation admission.
pub struct SelectedJsonSnapshotResidence {
    pub(crate) directory: SnapshotDirectory,
    pub(crate) base_id: HostBaseId,
    pub(crate) reference: BoundedResourceRef,
    pub(crate) original: AuthorityGrant,
    pub(crate) local_reference: ResourceReferenceBinding,
}
impl SelectedJsonSnapshotResidence {
    pub fn prepare(
        directory: std::fs::File,
        reference: BoundedResourceRef,
        original: AuthorityGrant,
        local_reference: ResourceReferenceBinding,
    ) -> Result<Self, JsonSnapshotFileRefusal> {
        Self::prepare_for_base(
            directory,
            reference,
            original,
            local_reference,
            HostBaseId::new(JSON_SNAPSHOT_BASE),
        )
    }
    /// Retains the caller-selected manifest Base identity. This descriptive
    /// identity grants no authority and is never substituted by initialization.
    pub fn prepare_for_base(
        directory: std::fs::File,
        reference: BoundedResourceRef,
        original: AuthorityGrant,
        local_reference: ResourceReferenceBinding,
        base_id: HostBaseId,
    ) -> Result<Self, JsonSnapshotFileRefusal> {
        if !crate::json_snapshot_base::valid_base_id(base_id.as_str()) {
            return Err(JsonSnapshotFileRefusal::InvalidBinding);
        }
        validate_reference(&reference)?;
        let directory = SnapshotDirectory::prepare(directory)
            .map_err(|_| JsonSnapshotFileRefusal::InvalidBinding)?;
        Ok(Self {
            directory,
            base_id,
            reference,
            original,
            local_reference,
        })
    }
    pub fn base_id(&self) -> &HostBaseId {
        &self.base_id
    }
    pub fn directory(&self) -> &SnapshotDirectory {
        &self.directory
    }
    pub fn reference(&self) -> &BoundedResourceRef {
        &self.reference
    }
    pub fn authority(&self) -> &AuthorityGrant {
        &self.original
    }
    pub fn local_reference(&self) -> &ResourceReferenceBinding {
        &self.local_reference
    }
    pub fn prepare_operation(
        &self,
        placement: &PlannedGear,
    ) -> Result<PreparedJsonSnapshot<'_>, JsonSnapshotFileRefusal> {
        PreparedJsonSnapshot::prepare(self, placement)
    }
}
/// One selected operation. Preparation owns finite file/record buffers; Root
/// separately admits all backing, current operation authority and effect work.
pub struct PreparedJsonSnapshot<'a> {
    file: PreparedFileSnapshot<'a>,
    operation: TypedSnapshotOperation,
    retired: bool,
}
impl<'a> PreparedJsonSnapshot<'a> {
    pub fn prepare(
        selection: &'a SelectedJsonSnapshotResidence,
        placement: &PlannedGear,
    ) -> Result<Self, JsonSnapshotFileRefusal> {
        Self::prepare_for_base(selection, placement, JSON_SNAPSHOT_BASE)
    }
    pub(crate) fn prepare_for_base(
        selection: &'a SelectedJsonSnapshotResidence,
        placement: &PlannedGear,
        expected_base: &str,
    ) -> Result<Self, JsonSnapshotFileRefusal> {
        Self::prepare_with_offer(selection, placement, expected_base, None)
    }

    fn prepare_with_offer(
        selection: &'a SelectedJsonSnapshotResidence,
        placement: &PlannedGear,
        expected_base: &str,
        selected_offer: Option<&CapabilityOffer>,
    ) -> Result<Self, JsonSnapshotFileRefusal> {
        use JsonSnapshotFileRefusal as E;
        if !crate::json_snapshot_base::valid_base_id(expected_base)
            || selection.base_id.as_str() != expected_base
        {
            return Err(E::InvalidBinding);
        }
        let reference = &selection.reference;
        validate_reference(reference)?;
        let [first, second] = placement.resources.as_slice() else {
            return Err(E::InvalidBinding);
        };
        let (resource, memory) = if first.class_id.as_str() == JSON_SNAPSHOT_ACCESS_CLASS
            && second.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS
        {
            (first, second)
        } else if second.class_id.as_str() == JSON_SNAPSHOT_ACCESS_CLASS
            && first.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS
        {
            (second, first)
        } else {
            return Err(E::InvalidBinding);
        };
        let content = resource.content.as_ref().ok_or(E::InvalidBinding)?;
        if memory.pool_id == resource.pool_id
            || memory.class_id.as_str() != RUNTIME_MEMORY_RESOURCE_CLASS
            || memory.protected.is_some()
            || memory.content.is_some()
            || memory.compute.is_some()
        {
            return Err(E::InvalidBinding);
        }
        let original = &selection.original;
        let local = &selection.local_reference;
        let authority = match placement.authority.as_slice() {
            [authority] => authority,
            _ => return Err(E::InvalidBinding),
        };
        if [
            selection.base_id.as_str(),
            placement.host_id.as_str(),
            placement.boot_id.as_str(),
            placement.kind_id.as_str(),
            placement.capability_id.as_str(),
            resource.class_id.as_str(),
            content.base_id.as_str(),
            content.residence_profile.as_str(),
            content.owner_host.as_str(),
            content.owner_boot.as_str(),
            reference.content_profile.as_str(),
            reference.access_class.as_str(),
            authority.grant_id.as_str(),
            authority.contract_id.as_str(),
            authority.host_call_contract_id.as_str(),
            authority.subject_kind.as_str(),
            authority.host_id.as_str(),
            authority.boot_id.as_str(),
            authority.capability_id.as_str(),
            original.grant_id.as_str(),
            original.contract_id.as_str(),
            original.host_call_contract_id.as_str(),
            original.subject_kind.as_str(),
            original.host_id.as_str(),
            original.boot_id.as_str(),
            original.capability_id.as_str(),
            local.content_profile.as_str(),
            local.access_class.as_str(),
            local.handle.as_str(),
            local.authority_contract.as_str(),
            local.authority_grant.as_str(),
        ]
        .iter()
        .any(|text| text.is_empty() || text.len() > JSON_SNAPSHOT_MAXIMUM_ID_BYTES)
        {
            return Err(E::InvalidBinding);
        }

        if resource.units != 1
            || resource.protected.is_some()
            || resource.compute.is_some()
            || content.base_id.as_str() != expected_base
            || content.residence_profile.as_str() != JSON_SNAPSHOT_RESIDENCE
        {
            return Err(E::InvalidBinding);
        }
        let generic;
        let offer = if let Some(offer) = selected_offer {
            offer
        } else {
            generic =
                json_snapshot_offer(content.contract.clone()).map_err(|_| E::InvalidBinding)?;
            &generic
        };
        let mut memory_requirements = offer
            .resource_requirements
            .iter()
            .filter(|r| r.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS);
        let required = memory_requirements.next().ok_or(E::InvalidBinding)?;
        if memory_requirements.next().is_some() || memory.units != required.units {
            return Err(E::InvalidBinding);
        }
        if placement.semantic_contract != offer.semantic_contract
            || placement.kind_id != offer.kind_id
            || placement.kind_contract_revision != offer.kind_contract_revision
            || placement.implementation_id != offer.implementation.implementation_id
            || placement.execution_profile_id != offer.implementation.execution_profile_id
            || placement.artifact_id != offer.implementation.artifact_id
            || placement.capability_id != offer.capability_id
            || placement.host_calls != offer.host_calls
            || placement.inputs != offer.inputs
            || placement.outputs != offer.outputs
            || placement.limits != offer.limits
        {
            return Err(E::InvalidBinding);
        }
        let (operation, decoded) =
            TypedSnapshotOperation::prepare(placement, conduit_web::JSON_TEXT_INFO_ID).map_err(
                |error| match error {
                    SnapshotPreparationRefusal::InvalidBinding => E::InvalidBinding,
                    SnapshotPreparationRefusal::WrongReference => E::WrongReference,
                },
            )?;
        if &decoded != reference {
            return Err(E::WrongReference);
        }
        Ok(Self {
            file: PreparedFileSnapshot::prepare_selected(
                &selection.directory,
                SnapshotRecordSelection {
                    host: &placement.host_id,
                    boot: &placement.boot_id,
                    kind: &placement.kind_id,
                    capability: &placement.capability_id,
                    binding: resource,
                    host_call: placement.host_calls.first().ok_or(E::InvalidBinding)?,
                    authority: match placement.authority.as_slice() {
                        [authority] => authority,
                        _ => return Err(E::InvalidBinding),
                    },
                },
                reference,
                &selection.original,
                &selection.local_reference,
            )?,
            operation,
            retired: false,
        })
    }
    /// Returns the exact canonical reference only after actual file/directory
    /// publication succeeds. This is not kernel output commit or producer ACK.
    pub fn publish(
        &mut self,
        authority: &AuthorityBinding,
        json: &[u8],
    ) -> Result<&[u8], JsonSnapshotFileRefusal> {
        if self.retired {
            return Err(JsonSnapshotFileRefusal::Unavailable);
        }
        if !self.operation.is_publish() {
            return Err(JsonSnapshotFileRefusal::InvalidBinding);
        }
        self.operation
            .validate_input(json, conduit_web::validate_json_text)
            .map_err(typed_refusal)?;
        self.file.publish(authority, json)?;
        self.operation
            .complete(None, conduit_web::validate_json_text)
            .map_err(typed_refusal)
    }
    pub fn read(
        &mut self,
        authority: &AuthorityBinding,
        reference: &[u8],
    ) -> Result<&[u8], JsonSnapshotFileRefusal> {
        if self.retired {
            return Err(JsonSnapshotFileRefusal::Unavailable);
        }
        if self.operation.is_publish() {
            return Err(JsonSnapshotFileRefusal::InvalidBinding);
        }
        self.operation
            .validate_input(reference, conduit_web::validate_json_text)
            .map_err(typed_refusal)?;
        let json = self.file.read(authority)?;
        self.operation
            .complete(Some(json), conduit_web::validate_json_text)
            .map_err(typed_refusal)
    }
    pub(crate) fn reconcile_recording(
        &mut self,
        authority: &AuthorityBinding,
        json: &[u8],
    ) -> Result<&[u8], JsonSnapshotFileRefusal> {
        self.reconcile_selected(authority, json, true)
    }

    /// Explicit owner recovery. A missing generation may be created only for
    /// a recording whose separately retained recovery digest was checked.
    pub(crate) fn reconcile_selected(
        &mut self,
        authority: &AuthorityBinding,
        json: &[u8],
        publish_if_missing: bool,
    ) -> Result<&[u8], JsonSnapshotFileRefusal> {
        if self.retired {
            return Err(JsonSnapshotFileRefusal::Unavailable);
        }
        if !self.operation.is_publish() {
            return Err(JsonSnapshotFileRefusal::InvalidBinding);
        }
        self.operation
            .validate_input(json, conduit_web::validate_json_text)
            .map_err(typed_refusal)?;
        match self.file.reconcile_publication(authority, json) {
            Ok(()) => {}
            Err(FileSnapshotRefusal::Missing) if publish_if_missing => {
                self.file.publish(authority, json)?
            }
            Err(error) => return Err(error.into()),
        }
        self.operation
            .complete(None, conduit_web::validate_json_text)
            .map_err(typed_refusal)
    }
    pub fn retire(&mut self) {
        self.retired = true;
    }
}

fn typed_refusal(error: SnapshotValueRefusal<conduit_web::JsonRefusal>) -> JsonSnapshotFileRefusal {
    match error {
        SnapshotValueRefusal::WrongReference => JsonSnapshotFileRefusal::WrongReference,
        SnapshotValueRefusal::InvalidContent(error) => JsonSnapshotFileRefusal::InvalidJson(error),
        SnapshotValueRefusal::WrongCompletion => JsonSnapshotFileRefusal::InvalidBinding,
    }
}

impl JsonSnapshotFileRefusal {
    /// Stable finite effect diagnostics; uncertain publication stays distinct.
    pub(crate) fn detail(&self) -> u16 {
        use conduit_linux_snapshot_store::{FileSnapshotRefusal as F, IoStage};
        match self {
            Self::InvalidBinding => 10,
            Self::WrongReference => 11,
            Self::InvalidJson(reason) => 1_000 + reason.detail(),
            Self::Unavailable => 13,
            Self::File(F::Binding(_)) => 14,
            Self::File(F::InvalidKey | F::InvalidFile) => 15,
            Self::File(F::AlreadyAttempted) => 16,
            Self::File(F::CandidateNameExists) => 17,
            Self::File(F::PublishedNameExists) => 18,
            Self::File(F::Missing) => 19,
            Self::File(F::StagedRecordMismatch) => 30,
            Self::File(F::Io {
                attempt_may_have_published: true,
                ..
            }) => 29,
            Self::File(F::Io { stage, .. }) => {
                20 + match stage {
                    IoStage::CreateCandidate => 0,
                    IoStage::WriteCandidate => 1,
                    IoStage::SyncCandidate => 2,
                    IoStage::PublishLink => 3,
                    IoStage::RemoveCandidate => 4,
                    IoStage::SyncDirectory => 5,
                    IoStage::OpenRead => 6,
                    IoStage::Read => 7,
                    IoStage::SyncStagedDirectory => 8,
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "../tests/common/snapshot_selection.rs"]
pub(crate) mod snapshot_selection;

#[cfg(test)]
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
