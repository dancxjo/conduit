//! Conditional private workset preparation. It uses the same checked reviewed
//! inventory and ordinary planner as Wake, but confers no adoption authority,
//! funded compiler workspace, scheduler reservation, or persistence receipt.
//! There is deliberately no public commit entrance in this checkpoint.
use super::{encode, home_planning, selected_start::fingerprint, workset, Refusal};
#[cfg(all(test, not(target_arch = "wasm32")))]
use crate::owner_face_mask::full_profile_pool::allocation_probe::{workset_phase, WorksetPhase};
use conduit_body::{
    AdmissionManager, BodyLifecycleSession, BodyPlan, BodyState, ResidentPlot, Wake,
};
use conduit_core::{BootId, HostAdvertisement, HostId};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use std::io::Write;
#[path = "reviewed_workset/source_custody.rs"]
mod source_custody;
use source_custody::RetainedWorksetSource;

// Exact existing reviewed Workspace inventory resource ceiling, not a funded
// compiler allocation. A later admitted preparation must account for backing.
const MAXIMUM_SOURCE_BYTES: usize = 24_576;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Proposal {
    host_id: HostId,
    boot_id: BootId,
    expected_revision: u64,
    plot: ResidentPlot,
    current_source: String,
    candidate_source: String,
    edit: workset::WorksetEdit,
}

struct PreparedRevision {
    id: [u8; 32],
    basis: [u8; 32],
    expected_revision: u64,
    current_source_digest: [u8; 32],
    source: RetainedWorksetSource,
    candidate: BodyLifecycleSession,
    prospective: Option<(Wake, BodyPlan)>,
}

thread_local! {
    static PENDING: RefCell<Option<PreparedRevision>> = const { RefCell::new(None) };
    static SEQUENCE: Cell<u64> = const { Cell::new(0) };
}

fn basis(
    current: &BodyLifecycleSession,
    admissions: &AdmissionManager,
    offers: &[HostAdvertisement],
) -> Result<[u8; 32], Refusal> {
    fingerprint(&(
        current.evidence(),
        current.foreground(),
        current.realization(),
        current.pending_archives(),
        admissions,
        offers,
    ))
    .map_err(Into::into)
}

impl PreparedRevision {
    fn summary(&self) -> Result<Vec<u8>, Refusal> {
        let plan = self.prospective.as_ref().map(|(_, plan)| plan);
        encode(&serde_json::json!({
            "schema": "conduit.workspace/prepared-reviewed-workset@1",
            "disposition": "conditional-plan-only",
            "stage_id": self.id,
            "old_basis_digest": self.basis,
            "body_id": self.candidate.evidence().body_id,
            "expected_revision": self.expected_revision,
            "candidate_revision": self.candidate.evidence().body.workload_revision,
            "candidate_workset": self.candidate.evidence().body.workset.plots(),
            "candidate_foreground": self.candidate.foreground(),
            "current_source_digest": self.current_source_digest,
            "source_digest": self.source.digest(),
            "prospective_wake_id": self.prospective.as_ref().map(|(wake, _)| &wake.wake_id),
            "prospective_body_plan_id": plan.map(|plan| &plan.plan_id),
            "prospective_plot_plans": plan.map(|plan| plan.plots.iter().map(|part| &part.plan.plan_id).collect::<Vec<_>>()).unwrap_or_default(),
            "pending_archive_count": self.candidate.pending_archives().len(),
            "funded_preparation": false,
            "published": false,
        }))
    }
}

pub(super) fn prepare(
    current: &BodyLifecycleSession,
    admissions: &AdmissionManager,
    offers: &[HostAdvertisement],
    proposal: Proposal,
) -> Result<Vec<u8>, Refusal> {
    if PENDING.with(|slot| slot.borrow().is_some()) {
        return Err("discard the current conditional workset preparation first".into());
    }
    crate::plot_runner::workspace::require_empty()?;
    if current.evidence().body.state != BodyState::Lulled || current.realization().is_some() {
        return Err("reviewed revision requires the exact Lulled workset".into());
    }
    if proposal
        .current_source
        .len()
        .checked_add(proposal.candidate_source.len())
        .is_none_or(|bytes| bytes > MAXIMUM_SOURCE_BYTES)
    {
        return Err(
            "reviewed revision Source extent exceeds the existing inventory ceiling".into(),
        );
    }
    #[cfg(all(test, not(target_arch = "wasm32")))]
    let basis_phase = workset_phase(WorksetPhase::BasisEdit);
    let original_basis = basis(current, admissions, offers)?;
    let selected_host = offers
        .iter()
        .find(|offer| offer.host_id == proposal.host_id && offer.boot_id == proposal.boot_id)
        .ok_or("reviewed revision requires the current Host/Boot offer")?;
    let candidate = workset::apply_edit(
        current,
        &proposal.host_id,
        &proposal.boot_id,
        proposal.expected_revision,
        proposal.plot,
        proposal.edit,
    )?;
    let current_source_digest: [u8; 32] = Sha256::digest(proposal.current_source.as_bytes()).into();
    let source = RetainedWorksetSource::new(candidate.evidence(), proposal.candidate_source)?;
    // Independently check old/candidate selected inventories using one
    // preparation-local catalog owner, then ordinary candidate planning.
    // Neither supplied old bytes nor this record confers adoption authority.
    #[cfg(all(test, not(target_arch = "wasm32")))]
    drop(basis_phase);
    let plots = source.plan(
        candidate.evidence(),
        Some((current.evidence(), &proposal.current_source)),
        offers,
        &proposal.host_id,
        &proposal.boot_id,
    )?;
    drop(proposal.current_source);
    let prospective = if plots.is_empty() {
        None // Empty retained Body has no prospective Wake or Plan to start.
    } else {
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let mask_phase = workset_phase(WorksetPhase::MaskPlanning);
        let masks = home_planning::masks_for_wake(
            &plots,
            offers,
            &proposal.host_id,
            &proposal.boot_id,
            candidate.foreground(),
        )
        .map_err(|why| Refusal::new("WorkspaceMaskPlan", why))?;
        // Narrow actual local reviewed profile. No fabricated remote offer or
        // fresh resource authority. Admission of actual adapters remains later.
        if plots
            .iter()
            .map(|part| &part.plan)
            .chain(
                masks
                    .iter()
                    .flat_map(|topology| topology.chains.iter().map(|chain| &chain.plan)),
            )
            .flat_map(|plan| &plan.fragments)
            .any(|fragment| {
                fragment.host_id != proposal.host_id
                    || fragment.boot_id != proposal.boot_id
                    || fragment.offer_generation != selected_host.offer_generation
            })
        {
            return Err(
                "conditional reviewed revision requires current local Host/Boot/generation Plans"
                    .into(),
            );
        }
        // Seal the same ordinary Body-wide plan on a disposable clone. The
        // retained candidate itself stays Lulled and has no proposed Wake.
        #[cfg(all(test, not(target_arch = "wasm32")))]
        drop(mask_phase);
        #[cfg(all(test, not(target_arch = "wasm32")))]
        let _phase = workset_phase(WorksetPhase::BodySeal);
        let mut preview = candidate.clone();
        let realization = preview
            .propose_with_masks(plots, masks, &proposal.host_id, &proposal.boot_id)
            .map_err(super::debug)?;
        realization
            .plan
            .verify_seal()
            .map_err(|why| format!("conditional reviewed Body Plan seal: {why:?}"))?;
        Some((realization.wake.clone(), realization.plan.clone()))
    };
    // Bound the retained proposal's serialized extent by the same Body start
    // transfer ceiling without allocating another full encoded Plan. This is
    // artifact accounting only; it does not reserve compiler/Host memory.
    struct Extent(usize);
    impl Write for Extent {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_add(bytes.len())
                .filter(|n| *n <= crate::plot_runner::abi::conduit_browser_body_input_capacity())
                .ok_or_else(|| {
                    std::io::Error::other("conditional reviewed revision transfer extent")
                })?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    #[cfg(all(test, not(target_arch = "wasm32")))]
    let extent_phase = workset_phase(WorksetPhase::RetainedExtent);
    serde_json::to_writer(
        Extent(0),
        &(
            source_custody::candidate_generation(&candidate, admissions, &source),
            &current_source_digest,
            &prospective,
        ),
    )
    .map_err(|why| format!("conditional reviewed revision extent: {why}"))?;
    #[cfg(all(test, not(target_arch = "wasm32")))]
    drop(extent_phase);
    #[cfg(all(test, not(target_arch = "wasm32")))]
    let _phase = workset_phase(WorksetPhase::Summary);
    let next = SEQUENCE.with(|sequence| {
        let next = sequence
            .get()
            .checked_add(1)
            .ok_or("reviewed revision sequence exhausted")?;
        sequence.set(next);
        Ok::<u64, &str>(next)
    })?;
    let source_digest = source.digest();
    let id = fingerprint(&(
        next,
        original_basis,
        current_source_digest,
        source_digest,
        candidate.evidence(),
        candidate.foreground(),
        prospective.as_ref().map(|(_, plan)| &plan.plan_id),
    ))?;
    let prepared = PreparedRevision {
        id,
        basis: original_basis,
        expected_revision: proposal.expected_revision,
        current_source_digest,
        source,
        candidate,
        prospective,
    };
    let response = prepared.summary()?;
    PENDING.with(|slot| *slot.borrow_mut() = Some(prepared));
    Ok(response)
}

pub(super) fn inspect(
    current: &BodyLifecycleSession,
    admissions: &AdmissionManager,
    offers: &[HostAdvertisement],
    id: [u8; 32],
) -> Result<Vec<u8>, Refusal> {
    let current_basis = basis(current, admissions, offers)?;
    PENDING.with(|slot| {
        let mut slot = slot.borrow_mut();
        let prepared = slot
            .as_ref()
            .ok_or("conditional reviewed revision is absent or retired")?;
        if prepared.id != id {
            return Err("conditional reviewed revision has a different stage identity".into());
        }
        if current_basis != prepared.basis
            || crate::plot_runner::workspace::require_empty().is_err()
        {
            *slot = None;
            return Err(
                "conditional reviewed revision no longer matches the exact current basis".into(),
            );
        }
        prepared.summary()
    })
}

pub(super) fn discard(
    current: &BodyLifecycleSession,
    admissions: &AdmissionManager,
    offers: &[HostAdvertisement],
    id: [u8; 32],
) -> Result<Vec<u8>, Refusal> {
    inspect(current, admissions, offers, id)?;
    retire();
    encode(
        &serde_json::json!({ "schema": "conduit.workspace/discarded-reviewed-workset@1", "stage_id": id, "published": false }),
    )
}

// Any ordinary lifecycle/effect request retires the inert proposal. A future
// authenticated persistence continuation must consume it instead, after its
// exact correlated receipt and fully funded preparation have been verified.
pub(super) fn retire() {
    PENDING.with(|slot| *slot.borrow_mut() = None);
}

#[cfg(test)]
pub(crate) fn prepared_generation_for_test(id: [u8; 32]) -> Result<Vec<u8>, String> {
    use super::{ADMISSIONS, BODY, HOST_OFFERS};
    BODY.with(|body| {
        ADMISSIONS.with(|admissions| {
            HOST_OFFERS.with(|offers| {
                let body = body.borrow();
                let admissions = admissions.borrow();
                let body = body.as_ref().ok_or("Workspace missing")?;
                let admissions = admissions.as_ref().ok_or("Workspace admissions missing")?;
                let basis = basis(body, admissions, offers.borrow().hosts())
                    .map_err(|_| "Workspace basis invalid")?;
                PENDING.with(|slot| {
                    let slot = slot.borrow();
                    let prepared = slot.as_ref().ok_or("Candidate stage missing")?;
                    if prepared.id != id || prepared.basis != basis {
                        return Err("Candidate stage differs from exact current basis".into());
                    }
                    serde_json::to_vec(&source_custody::candidate_generation(
                        &prepared.candidate,
                        admissions,
                        &prepared.source,
                    ))
                    .map_err(|error| error.to_string())
                })
            })
        })
    })
}

#[cfg(test)]
pub(crate) fn plan_decoded_candidate_for_test(
    bytes: &[u8],
    host: &HostId,
    boot: &BootId,
    offers: &[HostAdvertisement],
    cold: bool,
) -> Result<
    (
        BodyLifecycleSession,
        Vec<conduit_body::BodyPlotPlan>,
        BodyPlan,
    ),
    String,
> {
    // Test-only driver: the public Restore path does not accept this
    // candidate schema or any caller-provided approval. Decode exact bytes,
    // independently recheck Source, and use the ordinary Body session.
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Record {
        schema: String,
        evidence: conduit_body::BodyBiographyEvidence,
        admission: AdmissionManager,
        foreground: Option<ResidentPlot>,
        pending_archives: Vec<conduit_body::BodyBiographyArchiveSegment>,
        retained_source: RetainedWorksetSource,
    }
    let record: Record = serde_json::from_slice(bytes).map_err(|error| error.to_string())?;
    if record.schema != "conduit.workspace/authored-body-candidate@1"
        || record.admission.body_id != record.evidence.body_id
        || !record.pending_archives.is_empty()
    {
        return Err("unsupported disposable candidate recovery record".into());
    }
    let mut body = if cold {
        BodyLifecycleSession::resume_here(record.evidence, host, boot)
    } else {
        BodyLifecycleSession::open(record.evidence)
    }
    .map_err(|error| format!("{error:?}"))?;
    if let Some(foreground) = record.foreground {
        body.select_plot(&foreground)
            .map_err(|error| format!("{error:?}"))?;
    }
    let plans = record
        .retained_source
        .plan(body.evidence(), None, offers, host, boot)?;
    let masks = home_planning::masks_for_wake(&plans, offers, host, boot, body.foreground())?;
    let mut preview = body.clone();
    let sealed = preview
        .propose_with_masks(plans.clone(), masks, host, boot)
        .map_err(|error| format!("{error:?}"))?;
    Ok((body, plans, sealed.plan.clone()))
}
