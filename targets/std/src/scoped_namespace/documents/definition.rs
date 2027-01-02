//! Project one retained root into the ordinary selected Source Base.
use super::*;
use crate::{NativeSourceDefinition, NATIVE_SOURCE_WORKER_PROFILE};
const CLASS: &str = "conduit.resource/document-membership@1";
const AUTHORITY: &str = "conduit.authority/document-list@1";
const IMPLEMENTATION: &str = "conduit.std/document-list@1";

pub(super) fn selected(
    host: &HostAdvertisement,
    kind: Kind,
    scope: &str,
    revision: &str,
    extent: (usize, usize),
    budget: NativeWorkerBudget,
    worker_bytes: u32,
) -> Result<NativeSourceDefinition, ListError> {
    let input_bytes = u32::try_from(extent.0).map_err(|_| ListError::ByteBound)?;
    let output_bytes = u32::try_from(extent.1).map_err(|_| ListError::ByteBound)?;
    let backing = budget
        .backing_bytes(input_bytes, output_bytes)
        .map_err(|_| ListError::ByteBound)?;
    if backing > worker_bytes {
        return Err(ListError::InvalidLimits);
    }
    let (call, authority, implementation, artifact, base_id) = match kind.kind_id.as_str() {
        KIND => (
            LIST_CALL,
            AUTHORITY,
            IMPLEMENTATION,
            "conduit.std/metadata-snapshot@1",
            "conduit.std/document-list",
        ),
        CREATE_KIND => (
            CREATE_CALL,
            "conduit.authority/document-create@1",
            "conduit.std/document-create@1",
            "conduit.std/anonymous-create-only@1",
            "conduit.std/document-create",
        ),
        OPEN_KIND => (
            OPEN_CALL,
            "conduit.authority/document-open@1",
            "conduit.std/document-open@1",
            "conduit.std/document-text-generation@1",
            "conduit.std/document-open",
        ),
        _ => return Err(ListError::Shape),
    };
    let offer = conduit_core::capability_offer_from_parts! {
        startup_parameters:vec![], shorthand:None,
        capability_id:format!("{}/{revision}",kind.kind_id.as_str()).into(),
        kind_id:kind.kind_id.clone(),kind_contract_revision:kind.kind_contract_revision.clone(),
        inputs:kind.inputs.clone(),outputs:kind.outputs.clone(),semantic_contract:kind.semantic_contract(),
        implementation:ImplementationOffer{
            execution_profile_id:NATIVE_SOURCE_WORKER_PROFILE.into(),
            implementation_id:implementation.into(),artifact_id:artifact.into(),
        },
        host_calls:vec![HostCallRequirement{contract_id:call.into(),target_kind:Some(kind.kind_id.clone()),maximum_in_flight:1,maximum_input_bytes:input_bytes,maximum_output_bytes:output_bytes}],
        resource_requirements:vec![ResourceRequirement{class_id:CLASS.into(),units:1,protected_role:None,compute:None,content:None}],
        authority_requirements:vec![AuthorityRequirement{contract_id:authority.into(),host_call_contract_id:call.into(),subject_kind:kind.kind_id.clone()}],
        limits:kind.limits.clone(),
    };
    let grant = AuthorityGrant {
        grant_id: format!("documents/grant/{}", fresh_id()?).into(),
        contract_id: authority.into(),
        host_call_contract_id: call.into(),
        subject_kind: kind.kind_id.clone(),
        host_id: host.host_id.clone(),
        boot_id: host.boot_id.clone(),
        capability_id: offer.capability_id.clone(),
    };
    let base = BaseProviderEntry {
        base_id: base_id.into(),
        provider_instance_id: format!("documents/provider/{revision}").into(),
        provider_generation: host
            .offer_generation
            .0
            .checked_add(1)
            .ok_or(ListError::Unavailable)?,
        implementation_id: implementation.into(),
        mechanism_family: "conduit.std/descriptor-membership".into(),
        enforcement_class: BaseEnforcementClass::Cooperative,
        lifecycle: BaseLifecycle::Ready,
        capabilities: vec![offer],
        resources: vec![
            ResourceOffer {
                pool_id: format!("documents/root/{scope}").into(),
                class_id: CLASS.into(),
                capacity_units: 1,
                compute: None,
                content: None,
            },
            ResourceOffer {
                pool_id: format!("documents/worker/{revision}").into(),
                class_id: RUNTIME_MEMORY_RESOURCE_CLASS.into(),
                capacity_units: backing,
                compute: None,
                content: None,
            },
        ],
    };
    Ok(NativeSourceDefinition {
        kind,
        grant,
        base,
        resource_generation: ResourceGenerationId(revision.into()),
        configuration: vec![],
        input_bytes,
        output_bytes,
        resource_bytes: u64::from(input_bytes) + u64::from(output_bytes),
    })
}
