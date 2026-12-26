//! Conditional private workset preparation. It uses the same checked reviewed
//! inventory and ordinary planner as Wake, but confers no adoption authority,
//! funded compiler workspace, scheduler reservation, or persistence receipt.
//! There is deliberately no public commit entrance in this checkpoint.
use super::{encode, home_planning, selected_start::fingerprint, workset, Refusal};
use conduit_body::{
    AdmissionManager, BodyLifecycleSession, BodyPlan, BodyState, ResidentPlot, Wake,
};
use conduit_core::{BootId, HostAdvertisement, HostId};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::cell::{Cell, RefCell};
use std::io::Write;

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
    source: String,
    edit: workset::WorksetEdit,
}

struct PreparedRevision {
    id: [u8; 32],
    basis: [u8; 32],
    expected_revision: u64,
    source: String,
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
            "source_digest": <[u8; 32]>::from(Sha256::digest(self.source.as_bytes())),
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
    if proposal.source.is_empty() || proposal.source.len() > MAXIMUM_SOURCE_BYTES {
        return Err(
            "reviewed revision Source extent exceeds the existing inventory ceiling".into(),
        );
    }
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
    // This is one checked catalog pass, not a second planner. No audio grant,
    // remote Line, resource observation or effect authority is fabricated.
    let plots = crate::creche::plan_reviewed_workspace_revision(
        (current.evidence(), candidate.evidence()),
        &proposal.source,
        offers,
        &proposal.host_id,
        &proposal.boot_id,
        &[],
        crate::creche::PlanningAuthority {
            browser_audio: crate::creche::BrowserAudioAuthority::None,
        },
    )?;
    let prospective = if plots.is_empty() {
        None // Empty retained Body has no prospective Wake or Plan to start.
    } else {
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
    serde_json::to_writer(
        Extent(0),
        &(
            &proposal.source,
            candidate.evidence(),
            candidate.foreground(),
            candidate.pending_archives(),
            &prospective,
        ),
    )
    .map_err(|why| format!("conditional reviewed revision extent: {why}"))?;
    let next = SEQUENCE.with(|sequence| {
        let next = sequence
            .get()
            .checked_add(1)
            .ok_or("reviewed revision sequence exhausted")?;
        sequence.set(next);
        Ok::<u64, &str>(next)
    })?;
    let source_digest: [u8; 32] = Sha256::digest(proposal.source.as_bytes()).into();
    let id = fingerprint(&(
        next,
        original_basis,
        source_digest,
        candidate.evidence(),
        candidate.foreground(),
        prospective.as_ref().map(|(_, plan)| &plan.plan_id),
    ))?;
    let prepared = PreparedRevision {
        id,
        basis: original_basis,
        expected_revision: proposal.expected_revision,
        source: proposal.source,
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
