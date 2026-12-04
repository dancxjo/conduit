//! One finite current-member carrier, distinct from attachment and effect grants.
//! The caller must supply actual locally authorized transport facts. Authentication
//! here does not initialize a Line, start presence or authorize a Mask/Host Call.
use super::super::MemberPresentationBasis;
use super::Owner;
use conduit_body::{
    CurrentMemberChallengeSlot, CurrentMemberReceivingSession, FederationChallenge,
    FederationInspection, FederationPeer, MembershipCredential,
};
use conduit_core::{HostAdvertisement, LineId, LineSecurity};
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct MemberCarrierCustody {
    pending: Option<Pending>,
    active: Option<Active>,
    #[cfg(target_os = "linux")]
    recording: Option<PendingRecording>,
}
struct Pending {
    slot: CurrentMemberChallengeSlot,
    challenge: FederationChallenge,
    signature: [u8; 64],
    member: MemberPresentationBasis,
    deadline: Instant,
    session_deadline: Instant,
}
#[cfg(target_os = "linux")]
struct PendingRecording {
    slot: conduit_body::IssuedCurrentMemberPayload,
    session: conduit_core::LinkBindingId,
    member: MemberPresentationBasis,
    deadline: Instant,
}
struct Active {
    session: CurrentMemberReceivingSession,
    expires_at_millis: u64,
    deadline: Instant,
    receiver: FederationPeer,
    member: MemberPresentationBasis,
}
impl Owner {
    /// A single occupied active slot refuses replacement; no implicit supersession.
    /// Challenge issuance and completion make no durable membership changes.
    pub(crate) fn begin_current_member_carrier(
        &mut self,
        credential: &MembershipCredential,
        advertisement: &HostAdvertisement,
        line: LineId,
        security: LineSecurity,
        expires_at_millis: u64,
        maximum_frames: u32,
    ) -> Result<(FederationChallenge, [u8; 64]), String> {
        let started = Instant::now();
        let now = crate::durable_host::current_time_millis()?;
        let maximum_millis = expires_at_millis.saturating_sub(now);
        if !(1..=60_000).contains(&maximum_millis)
            || !(1..=128).contains(&maximum_frames)
            || line.as_str().is_empty()
            || line.as_str().len() > 256
            || security != LineSecurity::AuthenticatedEncrypted
        {
            return Err("member carrier requires finite authorized transport facts".into());
        }
        let member = MemberPresentationBasis::new(credential.clone(), advertisement.clone())?;
        self.require_current_native_member(&member)?;
        let manager = self
            .admissions
            .as_ref()
            .ok_or("member admission custody absent")?;
        let witness = manager
            .current_member_continuity(
                &self.session.evidence().membership,
                &credential.part_id,
                advertisement,
            )
            .map_err(|e| format!("current member: {e:?}"))?;
        let active_current = self
            .member_carrier
            .as_ref()
            .and_then(|c| c.active.as_ref())
            .is_some_and(|active| {
                self.inspect_current_member_carrier(
                    &active
                        .session
                        .inspection(&self.session.evidence().membership)
                        .session_id,
                )
                .is_ok()
            });
        let custody = self
            .member_carrier
            .get_or_insert_with(|| Box::new(MemberCarrierCustody::default()));
        if custody
            .pending
            .as_ref()
            .is_some_and(|p| Instant::now() < p.deadline)
        {
            return Err("member carrier challenge slot occupied".into());
        }
        if active_current {
            return Err("member carrier session slot occupied".into());
        }
        custody.pending = None;
        custody.active = None;
        #[cfg(target_os = "linux")]
        {
            custody.recording = None;
        }
        let receiver = self.member_carrier_peer()?;
        let mut nonce = [0; 32];
        getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
        if nonce == [0; 32] {
            return Err("member carrier nonce unavailable".into());
        }
        let challenge = FederationChallenge {
            session_id: format!("member-carrier/{}", crate::durable_host::digest(&nonce)).into(),
            line_id: line,
            line_security: security,
            initiator: witness.peer().clone(),
            responder: receiver.clone(),
            nonce,
            expires_at_millis,
            maximum_frames,
        };
        let signature = self
            .member_carrier_identity
            .as_ref()
            .ok_or("original owner signing custody is absent")?
            .sign_current_member_carrier(&witness, &challenge, now)?;
        let mut slot = CurrentMemberChallengeSlot::default();
        slot.issue(witness, &receiver, challenge.clone(), now)
            .map_err(|e| format!("carrier issuance: {e:?}"))?;
        let custody = self
            .member_carrier
            .as_mut()
            .ok_or("carrier custody absent")?;
        let session_deadline = started + Duration::from_millis(maximum_millis);
        custody.pending = Some(Pending {
            slot,
            challenge: challenge.clone(),
            signature,
            member,
            deadline: (started + Duration::from_secs(10)).min(session_deadline),
            session_deadline,
        });
        Ok((challenge, signature))
    }

    pub(crate) fn complete_current_member_carrier(
        &mut self,
        challenge: &FederationChallenge,
        signature: [u8; 64],
    ) -> Result<FederationInspection, String> {
        let receiver = self.member_carrier_peer()?;
        let custody = self
            .member_carrier
            .as_mut()
            .ok_or("carrier custody absent")?;
        if custody
            .pending
            .as_ref()
            .is_none_or(|p| p.challenge != *challenge)
        {
            return Err("member carrier differs from pending issuance".into());
        }
        // An exact matching attempt consumes issuance even if scope/signature fails.
        let mut pending = custody.pending.take().ok_or("carrier challenge absent")?;
        if Instant::now() >= pending.deadline || Instant::now() >= pending.session_deadline {
            return Err("member carrier proof deadline expired".into());
        }
        self.require_current_native_member(&pending.member)?;
        let now = crate::durable_host::current_time_millis()?;
        if now >= challenge.expires_at_millis {
            return Err("member carrier session expired".into());
        }
        let session = pending
            .slot
            .complete(
                &self.session.evidence().membership,
                &receiver,
                challenge,
                signature,
                pending.signature,
                now,
            )
            .map_err(|e| format!("carrier proof: {e:?}"))?;
        let inspection = session.inspection(&self.session.evidence().membership);
        self.member_carrier
            .as_mut()
            .ok_or("carrier custody absent")?
            .active = Some(Active {
            session,
            expires_at_millis: challenge.expires_at_millis,
            deadline: pending.session_deadline,
            receiver,
            member: pending.member,
        });
        Ok(inspection)
    }

    /// Current authentication facts only; never an effect or Line grant.
    pub(crate) fn inspect_current_member_carrier(
        &self,
        session_id: &conduit_core::LinkBindingId,
    ) -> Result<FederationInspection, String> {
        let receiver = self.member_carrier_peer()?;
        let active = self
            .member_carrier
            .as_ref()
            .and_then(|c| c.active.as_ref())
            .ok_or("carrier session absent")?;
        self.require_current_native_member(&active.member)?;
        if active.receiver != receiver
            || Instant::now() >= active.deadline
            || crate::durable_host::current_time_millis()? >= active.expires_at_millis
        {
            return Err("carrier session is no longer current".into());
        }
        let inspection = active
            .session
            .inspection(&self.session.evidence().membership);
        if inspection.session_id != *session_id
            || !inspection.membership_current
            || !inspection.credential_current
        {
            return Err("carrier session scope differs".into());
        }
        Ok(inspection)
    }

    /// Issue one challenge for the exact current member and selected JSON
    /// residence. A signed payload remains attribution, not publication approval.
    #[cfg(target_os = "linux")]
    #[allow(dead_code)] // The installed recording carrier is not wired yet.
    pub(crate) fn begin_member_recording(
        &mut self,
        session: &conduit_core::LinkBindingId,
        producer_nonce: [u8; 32],
    ) -> Result<(conduit_body::CurrentMemberPayloadChallenge, [u8; 64]), String> {
        self.inspect_current_member_carrier(session)?;
        let now = recording_clock_millis()?;
        let selection = self.residence.as_ref().ok_or("selected residence absent")?;
        if !selection.matches_host(self.host.advertisement()) {
            return Err("recording residence belongs to another Host Boot".into());
        }
        let reference = selection
            .json()
            .ok_or("recording publication not selected")?
            .reference();
        let maximum =
            u32::try_from(reference.extent.bytes).map_err(|_| "recording extent invalid")?;
        if maximum == 0
            || maximum > conduit_dht11_observation::recording::MAXIMUM_CHUNK_BYTES as u32
        {
            return Err("recording extent exceeds selected finite profile".into());
        }
        let scope = conduit_dht11_observation::recording::recording_reference_scope(reference)
            .map_err(|e| format!("recording reference scope: {e:?}"))?;
        let custody = self
            .member_carrier
            .as_ref()
            .ok_or("carrier custody absent")?;
        if custody
            .recording
            .as_ref()
            .is_some_and(|p| Instant::now() < p.deadline)
        {
            return Err("recording challenge slot occupied".into());
        }
        let member = custody
            .active
            .as_ref()
            .ok_or("carrier session absent")?
            .member
            .clone();
        self.require_current_native_member(&member)?;
        let witness = self
            .admissions
            .as_ref()
            .ok_or("member admission custody absent")?
            .current_member_continuity(
                &self.session.evidence().membership,
                &member.credential.part_id,
                &member.host_advertisement,
            )
            .map_err(|e| format!("current recording member: {e:?}"))?;
        let receiver = self.member_carrier_peer()?;
        let mut nonce = [0; 32];
        getrandom::fill(&mut nonce).map_err(|e| e.to_string())?;
        let slot = conduit_body::IssuedCurrentMemberPayload::issue(
            &witness,
            &receiver,
            "environment/recording-chunk@1",
            maximum,
            scope,
            nonce,
            producer_nonce,
            now,
            10_000,
        )
        .map_err(|e| format!("recording challenge: {e:?}"))?;
        let signature = self
            .member_carrier_identity
            .as_ref()
            .ok_or("original owner signing custody absent")?
            .sign_current_member_payload_challenge(&witness, &slot, now)?;
        let challenge = slot.challenge().clone();
        let custody = self
            .member_carrier
            .as_mut()
            .ok_or("carrier custody absent")?;
        custody.recording = Some(PendingRecording {
            slot,
            session: session.clone(),
            member,
            deadline: Instant::now() + Duration::from_secs(10),
        });
        Ok((challenge, signature))
    }

    /// Consume a matching attempt before decoding or effects. Current member,
    /// carrier and selected reference are independently checked again.
    #[cfg(target_os = "linux")]
    #[allow(dead_code)] // The installed recording carrier is not wired yet.
    pub(crate) fn authenticate_member_recording<'a>(
        &mut self,
        session: &conduit_core::LinkBindingId,
        payload: &'a [u8],
        signature: &[u8],
    ) -> Result<conduit_body::AttributedCurrentMemberPayload<'a>, String> {
        let custody = self
            .member_carrier
            .as_mut()
            .ok_or("carrier custody absent")?;
        if custody
            .recording
            .as_ref()
            .is_none_or(|p| &p.session != session)
        {
            return Err("recording challenge does not belong to this carrier".into());
        }
        let pending = custody
            .recording
            .take()
            .ok_or("recording challenge absent")?;
        if Instant::now() >= pending.deadline {
            return Err("recording challenge expired".into());
        }
        self.inspect_current_member_carrier(session)?;
        self.require_current_native_member(&pending.member)?;
        let selection = self.residence.as_ref().ok_or("selected residence absent")?;
        if !selection.matches_host(self.host.advertisement()) {
            return Err("recording residence changed".into());
        }
        let reference = selection
            .json()
            .ok_or("recording publication not selected")?
            .reference();
        if u64::try_from(payload.len()).ok() != Some(reference.extent.bytes) {
            return Err("recording payload differs from selected extent".into());
        }
        let scope = conduit_dht11_observation::recording::recording_reference_scope(reference)
            .map_err(|e| format!("recording reference scope: {e:?}"))?;
        let witness = self
            .admissions
            .as_ref()
            .ok_or("member admission custody absent")?
            .current_member_continuity(
                &self.session.evidence().membership,
                &pending.member.credential.part_id,
                &pending.member.host_advertisement,
            )
            .map_err(|e| format!("current recording member: {e:?}"))?;
        let receiver = self.member_carrier_peer()?;
        let now = recording_clock_millis()?;
        pending
            .slot
            .authenticate(&witness, &receiver, &scope, payload, signature, now)
            .map_err(|e| format!("recording attribution: {e:?}"))
    }

    /// Drop only this exact pending or authenticated session, never its member attachment.
    pub(crate) fn retire_current_member_carrier(
        &mut self,
        session_id: &conduit_core::LinkBindingId,
    ) -> Result<(), String> {
        let custody = self
            .member_carrier
            .as_mut()
            .ok_or("carrier custody absent")?;
        if custody
            .pending
            .as_ref()
            .is_some_and(|pending| pending.challenge.session_id == *session_id)
        {
            custody.pending = None;
            return Ok(());
        }
        let active = custody.active.as_mut().ok_or("carrier session absent")?;
        if active
            .session
            .inspection(&self.session.evidence().membership)
            .session_id
            != *session_id
        {
            return Err("carrier retirement differs from active session".into());
        }
        active.session.revoke_credential();
        custody.active = None;
        #[cfg(target_os = "linux")]
        {
            custody.recording = None;
        }
        Ok(())
    }
}

/// Owner-local clock only. Its epoch is never compared with a producer clock.
#[cfg(target_os = "linux")]
fn recording_clock_millis() -> Result<u64, String> {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    u64::try_from(EPOCH.get_or_init(Instant::now).elapsed().as_millis())
        .map_err(|_| "recording clock exhausted".into())
}
