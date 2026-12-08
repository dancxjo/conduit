//! A single owner-reviewed UF2 Seed production operation. The delivery service
//! drives packaging after review. The kernel route only moves bounded receipts.

use super::PreparedCreche;
use conduit_body::{BodyBiographyEvidence, PortableInvitation};
use conduit_body_make::{
    deployment_runtime::{CrecheDisposition, CrecheOutcome, CrecheRequest},
    deployment_runtime_catalog::CRECHE_RESOURCE,
};
use conduit_core::{resource_offer, ResourceOffer};
use conduit_std_host::hosted_creche::{
    CrecheExecutionContext, CrecheLimits, CrechePoll, HostedCrecheAdapter, PreparedCrecheRequest,
};
use sha2::{Digest, Sha256};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex, TryLockError,
    },
    time::{SystemTime, UNIX_EPOCH},
};

#[path = "encounter/package.rs"]
mod package;
pub(in crate::durable_host) use package::CrechePackage;
use package::Package;

pub(in crate::durable_host) struct CrecheEncounterAdapter {
    shared: Arc<Encounter>,
    evidence: Vec<u8>,
    outcome: Option<CrecheOutcome>,
    retired: bool,
}

pub(in crate::durable_host) struct CrecheEncounterController {
    shared: Arc<Encounter>,
}

struct Encounter {
    resource: ResourceOffer,
    inputs: Arc<PreparedCreche>,
    binding: BodyBinding,
    cancelled: AtomicBool,
    state: Mutex<State>,
    // Release the slot after the invitation, state and any unclaimed Seed.
    _slot: EncounterSlot,
}

struct EncounterSlot(Arc<PreparedCreche>);

impl EncounterSlot {
    fn claim(inputs: &Arc<PreparedCreche>) -> Result<Self, String> {
        inputs
            .encounter_occupied
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| "Crèche encounter slot is already occupied")?;
        Ok(Self(Arc::clone(inputs)))
    }
}

impl Drop for EncounterSlot {
    fn drop(&mut self) {
        self.0.encounter_occupied.store(false, Ordering::Release);
    }
}

struct BodyBinding {
    biography: BodyBiographyEvidence,
    invitation: PortableInvitation,
}

impl Drop for BodyBinding {
    fn drop(&mut self) {
        self.invitation.secret.fill(0);
    }
}

#[derive(Default)]
enum State {
    #[default]
    Unbound,
    ReviewedPlay(CrecheRequest),
    Active(CrecheRequest),
    Produced(CrecheRequest, Result<Package, String>),
    Published(Option<CrechePackage>),
    Retired,
}

impl PreparedCreche {
    pub(in crate::durable_host) fn resource_offer(&self) -> ResourceOffer {
        resource_offer(&self.slot_identity, CRECHE_RESOURCE, 1)
    }

    /// Claim the installed slot with one privately issued invitation.
    /// The Body owner must qualify the encounter, service effect and handoff
    /// storage against the selected IMAGE before installing/activating it.
    pub(in crate::durable_host) fn bind(
        self: &Arc<Self>,
        biography: BodyBiographyEvidence,
        invitation: PortableInvitation,
    ) -> Result<(CrecheEncounterAdapter, CrecheEncounterController), String> {
        let binding = BodyBinding {
            biography,
            invitation,
        };
        if binding.invitation.claim.body_id != binding.biography.body_id {
            return Err("Crèche invitation belongs to another Body".into());
        }
        binding
            .invitation
            .validate(clock()?)
            .map_err(|e| e.to_string())?;
        let slot = EncounterSlot::claim(self)?;
        let mut evidence = Vec::new();
        evidence
            .try_reserve_exact(self.limits.maximum_evidence_bytes as usize)
            .map_err(|e| format!("Crèche evidence frame: {e}"))?;
        let shared = Arc::new(Encounter {
            resource: self.resource_offer(),
            inputs: Arc::clone(self),
            binding,
            cancelled: AtomicBool::new(false),
            state: Mutex::default(),
            _slot: slot,
        });
        Ok((
            CrecheEncounterAdapter {
                shared: shared.clone(),
                evidence,
                outcome: None,
                retired: false,
            },
            CrecheEncounterController { shared },
        ))
    }
}

impl CrecheEncounterController {
    /// Service entry after the actual selected Mask/owner has reviewed this
    /// exact destination. The service owns that interaction and must supply
    /// the checked configuration identity returned for it.
    pub(in crate::durable_host) fn produce_reviewed(
        &self,
        configuration_id: &str,
    ) -> Result<(), String> {
        let shared = &self.shared;
        if configuration_id != shared.inputs.configuration.configuration_id() {
            return Err("Crèche review differs from the retained destination".into());
        }
        let mut state = shared
            .state
            .lock()
            .map_err(|_| "Crèche encounter poisoned")?;
        let State::Active(request) = *state else {
            return Err("Crèche production requires one active request".into());
        };
        let result = package::produce(&shared.inputs, &shared.binding, &shared.cancelled);
        *state = State::Produced(request, result);
        Ok(())
    }

    pub(in crate::durable_host) fn take_products(&self) -> Result<Option<CrechePackage>, String> {
        let mut state = self
            .shared
            .state
            .lock()
            .map_err(|_| "Crèche encounter poisoned")?;
        match &mut *state {
            State::Published(package) => Ok(package.take()),
            _ => Ok(None),
        }
    }
}

impl HostedCrecheAdapter for CrecheEncounterAdapter {
    fn resource_offer(&self) -> ResourceOffer {
        self.shared.resource.clone()
    }

    fn limits(&self) -> CrecheLimits {
        self.shared.inputs.limits
    }

    fn prepare(
        &mut self,
        context: &CrecheExecutionContext,
    ) -> Result<PreparedCrecheRequest, String> {
        let shared = &self.shared;
        if context.resource_offer() != &shared.resource
            || context.limits() != shared.inputs.limits
            || context.plan().body_id != shared.binding.biography.body_id
        {
            return Err("Crèche preparation differs from selected Body, resource or limits".into());
        }
        shared
            .binding
            .invitation
            .validate(clock()?)
            .map_err(|e| e.to_string())?;
        let admitted_state_digest = Sha256::digest(
            serde_json::to_vec(&(
                "conduit.creche/retained-uf2-admission@1",
                &shared.resource,
                shared.inputs.limits,
                shared.inputs.configuration.configuration_id(),
                &shared.inputs.image.manifest.image_id,
                shared.inputs.release.image_content_digest(),
                &shared.binding.invitation.claim,
            ))
            .map_err(|e| e.to_string())?,
        )
        .into();
        let request = context.bind_request(admitted_state_digest)?;
        let mut state = shared
            .state
            .try_lock()
            .map_err(|_| "Crèche encounter occupied")?;
        if !matches!(*state, State::Unbound) {
            return Err("Crèche preparation repeated".into());
        }
        *state = State::ReviewedPlay(request);
        Ok(PreparedCrecheRequest {
            admitted_state_digest,
        })
    }

    fn begin(&mut self, request: CrecheRequest) -> Result<CrechePoll, String> {
        let mut state = self
            .shared
            .state
            .try_lock()
            .map_err(|_| "Crèche encounter occupied")?;
        if !matches!(*state, State::ReviewedPlay(expected) if expected == request)
            || self.shared.cancelled.load(Ordering::Acquire)
        {
            return Err("Crèche begin has stale or repeated request".into());
        }
        *state = State::Active(request);
        Ok(CrechePoll::Pending)
    }

    fn poll(&mut self) -> Result<CrechePoll, String> {
        if self.retired {
            return Err("Crèche encounter retired".into());
        }
        if let Some(outcome) = self.outcome {
            return Ok(CrechePoll::Outcome(outcome));
        }
        let shared = self.shared.clone();
        let mut state = match shared.state.try_lock() {
            Ok(state) => state,
            Err(TryLockError::WouldBlock) => return Ok(CrechePoll::Pending),
            Err(TryLockError::Poisoned(_)) => return Err("Crèche encounter poisoned".into()),
        };
        if matches!(*state, State::Active(_)) {
            return Ok(CrechePoll::Pending);
        }
        let State::Produced(request, result) = std::mem::take(&mut *state) else {
            *state = State::Retired;
            return Err("Crèche encounter has no active request".into());
        };
        match result {
            Ok(package) => {
                let poll = self.record(request, CrecheDisposition::Prepared, &package.receipt)?;
                *state = State::Published(Some(package.product));
                Ok(poll)
            }
            Err(reason) => {
                *state = State::Retired;
                self.record_refusal(request, CrecheDisposition::Refused, &reason)
            }
        }
    }

    fn retained_evidence(&self, outcome: &CrecheOutcome) -> Result<&[u8], String> {
        if self.outcome.as_ref() != Some(outcome) {
            return Err("Crèche outcome lacks its exact retained evidence".into());
        }
        Ok(&self.evidence)
    }

    fn cancel_and_drain(&mut self) -> Result<(), String> {
        if self.retired {
            return Ok(());
        }
        let shared = self.shared.clone();
        shared.cancelled.store(true, Ordering::Release);
        // Production holds only this service-side mailbox. Taking it after
        // cancellation drains the producer before withdrawing the route.
        let state = shared.state.lock();
        let poisoned = state.is_err();
        let mut state = state.unwrap_or_else(|e| e.into_inner());
        let previous = if matches!(*state, State::Published(_)) {
            State::Retired
        } else {
            std::mem::replace(&mut *state, State::Retired)
        };
        if poisoned {
            return Err("Crèche encounter poisoned during drain".into());
        }
        if let State::ReviewedPlay(request) | State::Active(request) | State::Produced(request, _) =
            previous
        {
            self.record_refusal(request, CrecheDisposition::Cancelled, "cancelled")?;
        }
        self.retired = true;
        Ok(())
    }
}

impl CrecheEncounterAdapter {
    fn record(
        &mut self,
        request: CrecheRequest,
        disposition: CrecheDisposition,
        evidence: &[u8],
    ) -> Result<CrechePoll, String> {
        if evidence.len() > self.limits().maximum_evidence_bytes as usize {
            return Err("Crèche evidence exceeds its admitted frame".into());
        }
        self.evidence.clear();
        self.evidence.extend_from_slice(evidence);
        Ok(self.record_outcome(request, disposition))
    }

    fn record_outcome(
        &mut self,
        request: CrecheRequest,
        disposition: CrecheDisposition,
    ) -> CrechePoll {
        let outcome = CrecheOutcome {
            request,
            disposition,
            evidence_digest: Sha256::digest(&self.evidence).into(),
        };
        self.outcome = Some(outcome);
        CrechePoll::Outcome(outcome)
    }

    fn record_refusal(
        &mut self,
        request: CrecheRequest,
        disposition: CrecheDisposition,
        reason: &str,
    ) -> Result<CrechePoll, String> {
        let mut end = reason.len().min(256);
        while !reason.is_char_boundary(end) {
            end -= 1;
        }
        self.evidence.clear();
        serde_json::to_writer(
            &mut self.evidence,
            &("conduit.creche/terminal@1", request.0, &reason[..end]),
        )
        .map_err(|error| error.to_string())?;
        Ok(self.record_outcome(request, disposition))
    }
}

impl Drop for CrecheEncounterAdapter {
    fn drop(&mut self) {
        let _ = self.cancel_and_drain();
    }
}

fn clock() -> Result<u64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis()
        .try_into()
        .map_err(|_| "Crèche wall clock exceeds its time representation".into())
}

#[cfg(test)]
pub(super) fn verify_package_production(inputs: &Arc<PreparedCreche>) {
    use conduit_body::{
        AdmissionManager, Body, BodyMembership, SpawnInvitationSecret, INVITATION_SCHEMA,
    };
    use std::io::Read;

    let body = Body::born(
        "source/creche-test".into(),
        "checked/creche-test".into(),
        1,
        "sign/creche-test".into(),
    )
    .unwrap();
    let biography = BodyBiographyEvidence::born(
        body.clone(),
        BodyMembership::new(body.body_id.clone()).unwrap(),
        "Crèche fixture Body".into(),
    )
    .unwrap();
    let now = clock().unwrap();
    let issued = AdmissionManager::new(body.body_id)
        .unwrap()
        .issue_spawn_invitation(
            SpawnInvitationSecret::from_csprng_bytes([7; 32]).unwrap(),
            [3; 32],
            now,
            now + 60_000,
        )
        .unwrap();
    let binding = BodyBinding {
        biography,
        invitation: PortableInvitation {
            schema: INVITATION_SCHEMA.into(),
            claim: issued.claim(),
            secret: issued.secret.copy_for_target_provisioning(),
            rendezvous: None,
        },
    };
    let (adapter, controller) = inputs
        .bind(binding.biography.clone(), binding.invitation.clone())
        .unwrap();
    assert!(inputs
        .bind(binding.biography.clone(), binding.invitation.clone())
        .is_err());
    drop(adapter);
    assert!(inputs
        .bind(binding.biography.clone(), binding.invitation.clone())
        .is_err());
    drop(controller);
    let next = inputs
        .bind(binding.biography.clone(), binding.invitation.clone())
        .unwrap();
    drop(next);

    let cancelled = AtomicBool::new(false);
    let mut result = package::produce(inputs, &binding, &cancelled).unwrap();
    assert_eq!(
        result.product.spore().manifest.image_content_digest,
        inputs.release.image_content_digest()
    );
    let mut magic = [0; 4];
    result
        .product
        .artifact_reader()
        .read_exact(&mut magic)
        .unwrap();
    assert_eq!(&magic, b"PK\x03\x04");
    assert!(!result.receipt.is_empty());
    cancelled.store(true, Ordering::Release);
    assert!(package::produce(inputs, &binding, &cancelled).is_err());
}
