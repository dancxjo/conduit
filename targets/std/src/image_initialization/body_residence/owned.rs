//! Borrowed clone census for the reviewed State/Some(Ref)/JSON recipes only.
//! This is requested owned storage, not allocator overhead or process RSS.
use conduit_core::*;
use core::mem::size_of;
fn table<T>(values: &[T]) -> Option<usize> {
    values.len().checked_mul(size_of::<T>())
}
fn text(bytes: &str) -> Option<usize> {
    (!bytes.is_empty()).then_some(bytes.len())
}
fn value(value: &ConfigurationValue) -> Option<usize> {
    match value {
        ConfigurationValue::Text(s) => Some(s.len()),
        ConfigurationValue::Structured(s) => {
            s.profile().0.len().checked_add(s.canonical_value().len())
        }
        ConfigurationValue::Bool(_) | ConfigurationValue::U64(_) | ConfigurationValue::I64(_) => {
            Some(0)
        }
        _ => None,
    }
}
pub(super) fn configuration(entries: &[ConfigurationEntry]) -> Option<usize> {
    let mut bytes = table(entries)?;
    for entry in entries {
        bytes = bytes
            .checked_add(entry.key.len())?
            .checked_add(value(&entry.value)?)?;
    }
    Some(bytes)
}
pub(super) fn offer(offer: &CapabilityOffer) -> Option<usize> {
    let mut n = size_of::<CapabilityOffer>();
    for s in [
        offer.capability_id.as_str(),
        offer.kind_id.as_str(),
        offer.kind_contract_revision.as_str(),
        offer.implementation.execution_profile_id.as_str(),
        offer.implementation.implementation_id.as_str(),
        offer.implementation.artifact_id.as_str(),
    ] {
        n = n.checked_add(text(s)?)?;
    }
    n = n.checked_add(table(&offer.startup_parameters)?)?;
    for p in &offer.startup_parameters {
        n = n
            .checked_add(p.name.len())?
            .checked_add(p.value_type.0.len())?;
    }
    if let Some((a, b)) = &offer.shorthand {
        n = n.checked_add(a.0.len())?.checked_add(b.0.len())?;
    }
    for ports in [&offer.inputs, &offer.outputs] {
        n = n.checked_add(table(ports)?)?;
        for p in ports {
            n = n
                .checked_add(p.port_id.0.len())?
                .checked_add(p.value_kind.0.len())?
                .checked_add(p.abnormal_kind.as_ref().map_or(0, |k| k.0.len()))?;
        }
    }
    n = n.checked_add(table(&offer.semantic_contract.configuration)?)?;
    for field in &offer.semantic_contract.configuration {
        n = n
            .checked_add(field.key.len())?
            .checked_add(value(&field.default_value)?)?;
        n = n.checked_add(match &field.rule {
            KindConfigurationRule::Structured { profile } => profile.0.len(),
            KindConfigurationRule::TextBytes { .. } | KindConfigurationRule::U64Range { .. } => 0,
            _ => return None,
        })?;
    }
    n = n.checked_add(table(&offer.semantic_contract.laws)?)?;
    for law in &offer.semantic_contract.laws {
        match law {
            KindSemanticLaw::Terminal(_)
            | KindSemanticLaw::ExternalEffects(_)
            | KindSemanticLaw::TemporalState(_)
            | KindSemanticLaw::TimeDependence(_)
            | KindSemanticLaw::RandomDependence(_)
            | KindSemanticLaw::ResourceDependence(_)
            | KindSemanticLaw::Suspension(_)
            | KindSemanticLaw::Variability(_)
            | KindSemanticLaw::Replay(_) => {}
            KindSemanticLaw::ValueContracts(values) => {
                n = n.checked_add(table(values)?)?;
                for v in values {
                    if !v.contract.constraints.is_empty() {
                        return None;
                    }
                    let name = match &v.location {
                        FrontValueLocation::Startup(s) => s.as_str(),
                        FrontValueLocation::Input(s)
                        | FrontValueLocation::Output(s)
                        | FrontValueLocation::InputAbnormal(s)
                        | FrontValueLocation::OutputAbnormal(s) => s.as_str(),
                    };
                    n = n
                        .checked_add(name.len())?
                        .checked_add(v.contract.value_kind.0.len())?;
                }
            }
            _ => return None,
        }
    }
    n = n.checked_add(table(&offer.realization_properties)?)?;
    for property in &offer.realization_properties {
        n = n
            .checked_add(property.profile().0.len())?
            .checked_add(property.canonical_value().len())?;
    }
    n = n.checked_add(table(&offer.host_calls)?)?;
    for call in &offer.host_calls {
        n = n
            .checked_add(call.contract_id.0.len())?
            .checked_add(call.target_kind.as_ref().map_or(0, |k| k.0.len()))?;
    }
    n = n.checked_add(table(&offer.resource_requirements)?)?;
    for r in &offer.resource_requirements {
        if r.protected_role.is_some() || r.compute.is_some() {
            return None;
        }
        n = n.checked_add(r.class_id.0.len())?;
        if let Some(c) = &r.content {
            n = n.checked_add(c.content_profile.0.len())?;
        }
    }
    n = n.checked_add(table(&offer.authority_requirements)?)?;
    for a in &offer.authority_requirements {
        n = n
            .checked_add(a.contract_id.0.len())?
            .checked_add(a.host_call_contract_id.0.len())?
            .checked_add(a.subject_kind.0.len())?;
    }
    Some(n)
}

pub(super) fn base_envelopes(
    config: &super::StdHostConfig,
    image: &super::HostImage,
    selected: Option<&super::SelectedJsonSnapshotResidence>,
) -> Result<usize, String> {
    let count = 1 + usize::from(selected.is_some());
    // Actual entries and their exact-capacity capability/resource slot tables.
    let mut bytes = core::mem::size_of::<CapabilityOffer>()
        + count * core::mem::size_of::<BaseProviderEntry>()
        + count * 3 * core::mem::size_of::<CapabilityOffer>()
        + count * image.manifest.resource_budgets.len() * core::mem::size_of::<ResourceOffer>();
    for base in image.manifest.base_selections.iter().filter(|base| {
        base.kind == super::BODY_STATE_DIRECTORY_BASE || base.kind == super::JSON_SNAPSHOT_BASE
    }) {
        // ID/kind/driver plus the formatted provider instance host/boot/base.
        bytes += 2 * base.id.len()
            + base.kind.len()
            + base.driver.len()
            + config.host_id.0.len()
            + config.boot_id.0.len()
            + 2;
    }
    for pool in &image.manifest.resource_budgets {
        if pool.class == TIMER_RESOURCE_CLASS {
            continue;
        }
        bytes += pool.id.len() + pool.class.len();
        if pool.class == super::JSON_SNAPSHOT_ACCESS_CLASS {
            let selection = selected.ok_or("unselected content budget")?;
            bytes += selection.reference().content_profile.0.len()
                + config.host_id.0.len()
                + config.boot_id.0.len()
                + selection.base_id().0.len()
                + super::JSON_SNAPSHOT_RESIDENCE.len();
        }
    }
    // Linux canonicalization may resolve an explicit short path through parent
    // symlinks. Bound its pre-validation scratch by the platform PATH_MAX and
    // both old/new growth buffers; reject retained paths beyond1024 separately.
    bytes += 2 * libc::PATH_MAX as usize;
    if let Some(s) = selected {
        bytes += core::mem::size_of::<super::SelectedJsonSnapshotResidence>()
            + 2 * core::mem::size_of::<usize>();
        for capacity in [
            s.reference().content_profile.0.capacity(),
            s.reference().access_class.0.capacity(),
            s.base_id().0.capacity(),
            s.authority().grant_id.0.capacity(),
            s.authority().contract_id.0.capacity(),
            s.authority().host_call_contract_id.0.capacity(),
            s.authority().subject_kind.0.capacity(),
            s.authority().host_id.0.capacity(),
            s.authority().boot_id.0.capacity(),
            s.authority().capability_id.0.capacity(),
            s.local_reference().content_profile.0.capacity(),
            s.local_reference().access_class.0.capacity(),
            s.local_reference().handle.0.capacity(),
            s.local_reference().authority_contract.0.capacity(),
            s.local_reference().authority_grant.0.capacity(),
        ] {
            bytes = bytes
                .checked_add(capacity)
                .ok_or("selected custody backing overflow")?;
        }
    }
    Ok(bytes)
}

/// Additional owners created after `prepare` returns. The original owner census
/// counts the witness and owner entry; these are distinct registry/candidate/
/// validation/advertisement owners, even when some temporary lifetimes do not
/// overlap. Shared Make IMAGE verification is a separate existing baseline.
pub(super) fn projection_owners(
    config: &super::StdHostConfig,
    image: &super::HostImage,
    software: &[CapabilityOffer],
    selected: Option<&super::SelectedJsonSnapshotResidence>,
) -> Result<usize, String> {
    let mut bytes = 0usize;
    let mut add = |n: usize| -> Result<(), String> {
        bytes = bytes
            .checked_add(n)
            .ok_or("Body projection backing overflow")?;
        Ok(())
    };
    let bases = 2 + usize::from(selected.is_some()); // timer + State + optional JSON
                                                     // Persistent registry plus the short-lived empty registry constructed by
                                                     // from_image_binding; candidates, validation registry, ready registry and
                                                     // advertisement Base vector have separate tables.
    add(2 * 16 * size_of::<BaseProviderEntry>())?;
    add(3 * bases * size_of::<BaseProviderEntry>())?;
    add(growing_table::<BaseProviderAdvertisement>(bases)?)?;
    for offered in software {
        let copies = if offered.implementation.implementation_id.as_str()
            == super::PURE_EXPRESSION_LOCAL_IMPLEMENTATION
        {
            1 // owner standalone -> candidate, then moved into advertisement
        } else {
            4 // persistent registry, candidate, validation registry, advertisement
        };
        add(offer(offered)
            .ok_or("unsupported projected Body offer")?
            .checked_mul(copies)
            .ok_or("Body offer copies overflow")?)?;
        // BaseAdvertisement capability-ID and final ledger instance-ID owners.
        add(2 * offered.capability_id.0.len())?;
        add(size_of::<CapabilityId>() + size_of::<(CapabilityId, u16)>())?;
    }
    // Advertisement extends may grow geometrically; copied offer inline tables
    // above describe initialized items, while this counts spare output slots.
    add(growing_table::<CapabilityOffer>(software.len())?)?;
    for base in image.manifest.base_selections.iter().filter(|b| {
        b.kind == super::BODY_STATE_DIRECTORY_BASE || b.kind == super::JSON_SNAPSHOT_BASE
    }) {
        let identities = 2 * base.id.len()
            + base.kind.len()
            + base.driver.len()
            + config.host_id.0.len()
            + config.boot_id.0.len()
            + 2;
        // Registry, candidate and validation clone the complete entry identity;
        // the final Base advertisement owns another identity projection.
        add(4 * identities)?;
    }
    let pools = image.manifest.resource_budgets.len();
    // Resource vectors for registry/candidate/validation, ready_resources and
    // final advertisement, plus each BaseAdvertisement's pool-ID projection.
    add(3 * pools * size_of::<ResourceOffer>())?;
    add(2 * growing_table::<ResourceOffer>(pools)?)?;
    add(pools * size_of::<ResourcePoolId>())?;
    for pool in &image.manifest.resource_budgets {
        if pool.class == TIMER_RESOURCE_CLASS {
            continue;
        }
        let mut heap = pool.id.len() + pool.class.len();
        if pool.class == super::JSON_SNAPSHOT_ACCESS_CLASS {
            let selected = selected.ok_or("unselected projected JSON pool")?;
            heap += selected.reference().content_profile.0.len()
                + config.host_id.0.len()
                + config.boot_id.0.len()
                + selected.base_id().0.len()
                + super::JSON_SNAPSHOT_RESIDENCE.len();
        }
        add(5 * heap)?; // registry/candidate/validation/ready_resources/ad
        add(pool.id.len())?; // BaseAdvertisement pool identity
        add(pool.id.len() + pool.class.len())?; // final ledger PoolUsage strings
    }
    // PoolUsage has two IDs, two counters, optional compute contract and empty
    // groups Vec. The public ResourceOffer envelope additionally contains the
    // protected/content alternatives, so covers this fixed inline record.
    add(pools * size_of::<ResourceOffer>())?;
    add(3 * (config.host_id.0.len() + config.boot_id.0.len()))?; // config/ad/ledger
                                                                 // ImageBootIdentity retains these exact manifest strings and dependency
                                                                 // paths; none is authority or a second reconstructed Source.
    for s in [
        &image.manifest.profile_id,
        &image.manifest.build_id,
        &image.manifest.image_id,
    ] {
        add(s.len())?;
    }
    // New ready-class/kind/driver set entries and the final borrowed
    // implementation-equality sets. Count one complete B-tree node pair per
    // insertion rather than assuming that a node's eleven slots are all used.
    for pool in &image.manifest.resource_budgets {
        add(map_entry::<String, ()>() + pool.class.len())?;
    }
    for base in image.manifest.base_selections.iter().filter(|b| {
        b.kind == super::BODY_STATE_DIRECTORY_BASE || b.kind == super::JSON_SNAPSHOT_BASE
    }) {
        add(2 * map_entry::<String, ()>() + base.kind.len() + base.driver.len())?;
    }
    add(2 * software.len() * map_entry::<&str, ()>())?;
    // The preflight fences every selected software prerequisite to a terminal
    // leaf. runtime_node_ready therefore owns at most one cloned leaf node per
    // predicate; sum the separately named predicates conservatively.
    for offered in software {
        for text in offered
            .host_calls
            .iter()
            .map(|p| p.contract_id.as_str())
            .chain(
                offered
                    .resource_requirements
                    .iter()
                    .map(|p| p.class_id.as_str()),
            )
        {
            add(map_entry::<conduit_host_make::PrerequisiteNode, ()>() + text.len())?;
        }
    }
    for (key, path) in &image.manifest.inclusion_paths {
        add(map_entry::<String, Vec<String>>())?;
        add(key.len())?;
        add(path.len() * size_of::<String>())?;
        for node in path {
            add(node.len())?;
        }
    }
    Ok(bytes)
}
fn growing_table<T>(items: usize) -> Result<usize, String> {
    if items == 0 {
        return Ok(0);
    }
    items
        .max(4)
        .checked_next_power_of_two()
        .and_then(|n| n.checked_mul(size_of::<T>()))
        .ok_or_else(|| "Body projected vector overflow".into())
}
fn map_entry<K, V>() -> usize {
    // Pinned std BTree B=6: at most one leaf and one internal allocation per
    // insertion. Count both complete 11-key nodes, 12 edges and alignment slack.
    2 * (11 * (size_of::<K>() + size_of::<V>())
        + 13 * size_of::<usize>()
        + 2 * size_of::<u16>()
        + core::mem::align_of::<(K, V)>())
}
