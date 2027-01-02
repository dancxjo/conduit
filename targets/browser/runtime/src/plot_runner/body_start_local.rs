//! Bind local execution and immutable deck readers before acquiring resources.
use super::*;

pub(super) fn local_fragments(
    request: &BodyStartRequest,
    external: &std::collections::BTreeSet<conduit_core::PlanId>,
) -> Result<Vec<conduit_core::PlanFragment>, BodyStartRefusal> {
    let mut matched_external = std::collections::BTreeSet::new();
    let mut fragments = Vec::with_capacity(request.plan.plots.len());
    for part in &request.plan.plots {
        if external.contains(&part.plan.plan_id) {
            if part
                .plan
                .fragments
                .iter()
                .flat_map(|f| &f.placements)
                .any(crate::installed_browser::audio_io::is_buffered_placement)
            {
                return Err("buffered render requires the locally owned checked Body start".into());
            }
            let local = part
                .plan
                .fragments
                .iter()
                .filter(|fragment| {
                    fragment.host_id == request.local_host_id
                        && fragment.boot_id == request.local_boot_id
                })
                .count();
            if part.plan.fragments.len() < 2 || local != 1 {
                return Err("external Body Plot does not name one exact local fragment".into());
            }
            matched_external.insert(part.plan.plan_id.clone());
            continue;
        }
        if part.plan.fragments.len() != 1 {
            return Err("unowned distributed Body Plot requires an external manager".into());
        }
        let fragment = &part.plan.fragments[0];
        if fragment.host_id != request.local_host_id || fragment.boot_id != request.local_boot_id {
            return Err("local body Plot differs from this browser Host and Boot".into());
        }
        fragments.push(fragment.clone());
    }
    if &matched_external != external {
        return Err("external Body Plot Plan is absent from the immutable Body Plan".into());
    }
    if fragments.is_empty() {
        return Err("Body Play requires at least one locally managed Plot".into());
    }
    if let Some(deck) = &request.wallpaper {
        deck.check_readers(&fragments)?;
    }
    Ok(fragments)
}
