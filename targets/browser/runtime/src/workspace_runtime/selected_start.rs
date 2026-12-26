//! Private custody of the actual checked Workspace proposal until local start.
//! This is not owner authorization to edit the workset. Detached browser
//! launches without a Workspace retain their existing, separate entrance.
use super::{BODY, HOST_OFFERS};
use conduit_body::{BodyBiographyEvidence, BodyPlan, Wake, WakeId};
use conduit_core::{BootId, HostId, PlanId};
use sha2::{Digest, Sha256};
use std::{cell::RefCell, io::Write};

#[derive(Clone, PartialEq, Eq)]
struct SelectedProposal {
    wake: WakeId,
    plan: PlanId,
    host: HostId,
    boot: BootId,
    source: [u8; 32],
    offers: [u8; 32],
}

thread_local! {
    static SELECTED: RefCell<Option<SelectedProposal>> = const { RefCell::new(None) };
}

/// Stream existing bounded observations/history into a digest. No retained
/// second copy of the catalog, Source, biography, or complete Plan is made.
pub(super) fn fingerprint(value: &impl serde::Serialize) -> Result<[u8; 32], String> {
    struct HashWriter(Sha256);
    impl Write for HashWriter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0.update(bytes);
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut writer = HashWriter(Sha256::new());
    serde_json::to_writer(&mut writer, value)
        .map_err(|error| format!("Workspace start selection: {error}"))?;
    Ok(writer.0.finalize().into())
}

fn offer_fingerprint() -> Result<[u8; 32], String> {
    HOST_OFFERS.with(|offers| fingerprint(&offers.borrow().hosts()))
}

/// Only successful ordinary checked Propose is allowed to record this basis.
/// Never accept a caller-provided ID, digest, or approval flag in its place.
pub(super) fn record(
    wake: &Wake,
    plan: &BodyPlan,
    host: HostId,
    boot: BootId,
    source: &str,
) -> Result<(), String> {
    let selected = SelectedProposal {
        wake: wake.wake_id.clone(),
        plan: plan.plan_id.clone(),
        host,
        boot,
        source: Sha256::digest(source.as_bytes()).into(),
        offers: offer_fingerprint()?,
    };
    SELECTED.with(|slot| *slot.borrow_mut() = Some(selected));
    Ok(())
}

pub(super) fn clear() {
    SELECTED.with(|slot| *slot.borrow_mut() = None);
}

/// Affine observation of the exact privately selected proposal. This value
/// does not itself prepare resources or start execution and is not serializable.
pub(crate) struct PreparedSelection {
    selection: Option<(SelectedProposal, [u8; 32])>,
}

pub(crate) fn validate(
    wake: &Wake,
    plan: &BodyPlan,
    host: &HostId,
    boot: &BootId,
    source: &str,
    evidence: Option<&BodyBiographyEvidence>,
) -> Result<PreparedSelection, String> {
    BODY.with(|slot| {
        let slot = slot.borrow();
        let Some(body) = slot.as_ref() else {
            return Ok(PreparedSelection { selection: None });
        };
        let selected = SELECTED
            .with(|slot| slot.borrow().clone())
            .ok_or("Workspace Body has no current selected start proposal")?;
        let source_digest: [u8; 32] = Sha256::digest(source.as_bytes()).into();
        let current = body
            .realization()
            .ok_or("Workspace Body no longer retains its selected proposal")?;
        // The ordinary planner retained actual full checked Plan and Wake. A
        // valid reseal with substituted bytes is not that selected proposal.
        if current.play.is_some()
            || &current.wake != wake
            || &current.plan != plan
            || evidence != Some(body.evidence())
            || &selected.host != host
            || &selected.boot != boot
            || selected.wake != wake.wake_id
            || selected.plan != plan.plan_id
            || selected.source != source_digest
            || selected.offers != offer_fingerprint()?
        {
            return Err("Workspace start differs from the exact selected proposal".into());
        }
        Ok(PreparedSelection {
            selection: Some((selected, fingerprint(body.evidence())?)),
        })
    })
}

impl PreparedSelection {
    /// Future private preparation may outlive an observation interval. Check
    /// exact retained basis again before polling an effect, never per step.
    pub(crate) fn require_current(&self) -> Result<(), String> {
        BODY.with(|slot| {
            let slot = slot.borrow();
            let Some((selected, evidence)) = &self.selection else {
                return if slot.is_none() {
                    Ok(())
                } else {
                    Err("Workspace appeared during detached Body preparation".into())
                };
            };
            let body = slot
                .as_ref()
                .ok_or("Workspace disappeared during Body preparation")?;
            let realization = body
                .realization()
                .ok_or("Workspace retired the selected proposal during preparation")?;
            if !SELECTED.with(|slot| slot.borrow().as_ref() == Some(selected))
                || realization.play.is_some()
                || realization.wake.wake_id != selected.wake
                || realization.plan.plan_id != selected.plan
                || *evidence != fingerprint(body.evidence())?
                || selected.offers != offer_fingerprint()?
            {
                return Err("Workspace selected start changed during preparation".into());
            }
            Ok(())
        })
    }

    /// Consume after actual start publication, including synchronous terminal
    /// receipt. Preparation refusal leaves the original selection untouched.
    pub(crate) fn consume(self) {
        if self.selection.is_some() {
            clear();
        }
    }
}
