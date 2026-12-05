//! Exact current Host/Boot, authority and local snapshot-reference validation.
use super::*;

pub(super) fn validate_current(
    selected: &SelectedJsonSnapshotResidence,
    host: &HostId,
    boot: &BootId,
    recording: bool,
) -> Result<(), String> {
    let r = selected.reference();
    r.validate()
        .map_err(|_| "Body JSON original reference is invalid")?;
    let grant = selected.authority();
    let local = selected.local_reference();
    let write = match grant.host_call_contract_id.as_str() {
        JSON_SNAPSHOT_PUBLISH_CALL => true,
        JSON_SNAPSHOT_READ_CALL => false,
        _ => return Err("Body JSON operation is unsupported".into()),
    };
    if recording && !write {
        return Err("Body recording requires publication authority".into());
    }
    let implementation = if recording {
        crate::json_snapshot_selection::recording::IMPLEMENTATION
    } else if write {
        JSON_SNAPSHOT_PUBLISH_IMPLEMENTATION
    } else {
        JSON_SNAPSHOT_READ_IMPLEMENTATION
    };
    let kind = if recording {
        conduit_semantic_catalog::ENVIRONMENT_RECORDING_PUBLISH_KIND
    } else if write {
        conduit_semantic_catalog::SNAPSHOT_PUBLISH_KIND
    } else {
        conduit_semantic_catalog::SNAPSHOT_READ_KIND
    };
    if grant.host_id != *host
        || grant.boot_id != *boot
        || grant.contract_id.as_str() != JSON_SNAPSHOT_AUTHORITY
        || grant.capability_id.as_str() != implementation
        || grant.subject_kind.as_str() != kind
        || local.identity != r.identity
        || local.version != r.lifetime.version
        || local.content_profile != r.content_profile
        || local.access_class != r.access_class
        || local.authority_contract != grant.contract_id
        || local.authority_grant != grant.grant_id
        || local.maximum_bytes != 4096
        || local.maximum_items != Some(1)
        || local.availability != ResourceReferenceAvailability::Available
    {
        return Err("Body JSON current original authority/local binding differs".into());
    }
    if r.content_profile.as_str() != conduit_web::JSON_TEXT_INFO_ID
        || r.access_class.as_str() != JSON_SNAPSHOT_ACCESS_CLASS
        || !(1..=4096).contains(&r.extent.bytes)
        || r.extent.items != Some(1)
        || r.lifetime.expires_at.is_some()
    {
        return Err("Body JSON exact original generation profile differs".into());
    }
    for text in [
        grant.grant_id.as_str(),
        grant.contract_id.as_str(),
        grant.host_call_contract_id.as_str(),
        grant.subject_kind.as_str(),
        grant.host_id.as_str(),
        grant.boot_id.as_str(),
        grant.capability_id.as_str(),
        local.handle.as_str(),
        local.content_profile.as_str(),
        local.access_class.as_str(),
        local.authority_contract.as_str(),
        local.authority_grant.as_str(),
    ] {
        if text.is_empty() || text.len() > JSON_SNAPSHOT_MAXIMUM_ID_BYTES {
            return Err("Body JSON selected metadata exceeds finite profile".into());
        }
    }
    Ok(())
}
