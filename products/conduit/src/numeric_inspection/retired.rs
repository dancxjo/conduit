//! Scope for the one-shot installed command only. It creates a fresh Boot,
//! runs one Play, then withdraws the lane offers. The report contains that
//! retired advertisement, never a current worker inventory.
use super::*;
use conduit_core::{bind_active_play, bind_sign, resource_binding_satisfies, PlanCompletionPolicy};
use conduit_observatory::{
    CapabilityAvailability, CapabilitySupport, OfferFreshness, OperationalState, PlanLifecycle,
};

pub(super) fn check(
    snapshot: &ObservatorySnapshot,
    rows: &[PresentedSpectrum<'_>],
) -> Result<(), String> {
    let ([host], [play], [plan]) = (
        snapshot.hosts.as_slice(),
        snapshot.plays.as_slice(),
        snapshot.plans.as_slice(),
    ) else {
        return Err("expected one retired numeric Host and Play".into());
    };
    let [part] = plan.fragments.as_slice() else {
        return Err("expected local fragment".into());
    };
    let ad = &host.advertisement;
    if !(1..=2).contains(&rows.len())
        || !snapshot.historical_observations.is_empty()
        || snapshot.retention.dropped_items != 0
        || !snapshot.lines.is_empty()
        || !snapshot.bases.is_empty()
        || !snapshot.sealed_boot_provenance.is_empty()
        || !host.devices.is_empty()
        || host.capabilities.len() != ad.capabilities.len()
        || plan.completion_policy != PlanCompletionPolicy::SemanticCompletion
        || play.lifecycle != PlanLifecycle::Completed
        || play.failure_message.is_some()
        || play.active_play_id
            != bind_active_play(&plan.plan_id, &part.host_id, &part.boot_id, 0).active_play_id
        || ad.host_id != part.host_id
        || ad.boot_id != part.boot_id
        || ad.boot_id.as_str().chars().any(char::is_control)
        || host.state != OperationalState::Stale
        || host.capabilities.iter().any(|c| {
            c.freshness != OfferFreshness::Stale
                || c.availability != CapabilityAvailability::Unavailable
                || c.support != CapabilitySupport::Supported
        })
    {
        return Err("incomplete or foreign retired numeric Host, generation or Play".into());
    }
    InstalledNumericValues::validate_local_retirement(ad, part.offer_generation)?;
    if play.placements.len() != part.placements.len()
        || play.connections.len() != part.connections.len()
        || part.connections.iter().any(|c| {
            !play.connections.iter().any(|done| {
                done.connection_id == c.connection_id
                    && done.lifecycle == PlanLifecycle::Completed
                    && done.failure_message.is_none()
            })
        })
    {
        return Err("incomplete numeric placement or Cord retirement".into());
    }
    for p in &part.placements {
        let cap = ad
            .capabilities
            .iter()
            .find(|a| a.capability_id == p.capability_id)
            .ok_or("missing installed capability")?;
        if !play.placements.iter().any(|done| {
            done.placement_id == p.placement_id
                && done.lifecycle == PlanLifecycle::Completed
                && done.terminal_disposition == Some(TerminalDisposition::Completed)
                && done.failure_message.is_none()
        }) || p.kind_id != cap.kind_id
            || p.kind_contract_revision != cap.kind_contract_revision
            || p.inputs != cap.inputs
            || p.outputs != cap.outputs
            || p.semantic_contract != cap.semantic_contract
            || p.implementation_id != cap.implementation.implementation_id
            || p.execution_profile_id != cap.implementation.execution_profile_id
            || p.artifact_id != cap.implementation.artifact_id
            || p.limits != cap.limits
            || p.host_calls != cap.host_calls
            || p.realization_properties != cap.realization_properties
            || !p.authority.is_empty()
            || !cap.authority_requirements.is_empty()
            || p.resources.len() != cap.resource_requirements.len()
            || cap.resource_requirements.iter().any(|r| {
                !p.resources.iter().any(|b| {
                    ad.resources
                        .iter()
                        .any(|a| a.pool_id == b.pool_id && resource_binding_satisfies(b, r, a))
                })
            })
        {
            return Err("foreign capability or incomplete placement in spectrum report".into());
        }
    }
    let results = part
        .placements
        .iter()
        .filter(|p| p.kind_id.as_str() == "structured-info/result")
        .count();
    if snapshot.observations.len() != rows.len() + results + 1
        || part
            .placements
            .iter()
            .filter(|p| p.is_local_presentation_sink())
            .count()
            != rows.len()
    {
        return Err("missing result or presentation".into());
    }
    for (seq, s) in snapshot.observations.iter().enumerate() {
        let sign = bind_sign(
            &ad.host_id,
            &ad.boot_id,
            Some(&play.active_play_id),
            seq as u64,
        );
        if s.host_id != ad.host_id
            || s.boot_id != ad.boot_id
            || s.active_play_id.as_ref() != Some(&play.active_play_id)
            || s.plan_id.as_ref() != Some(&plan.plan_id)
            || s.sign_id != sign.sign_id
            || (seq >= rows.len() && s.face_id.is_some())
            || (seq == rows.len() + results
                && (s.placement_id.is_some() || s.connection_id.is_some()))
        {
            return Err("foreign or misordered spectrum Sign".into());
        }
        if seq >= rows.len()
            && seq < rows.len() + results
            && (InstalledNumericValues::decode_result(plan, s)?.is_none()
                || snapshot.observations[..seq]
                    .iter()
                    .any(|earlier| earlier.placement_id == s.placement_id))
        {
            return Err("missing or duplicate typed result".into());
        }
    }
    Ok(())
}
