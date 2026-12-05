//! Current-member recording attribution against selected Owner custody.
use super::*;

const ACCEPTANCE_SCHEMA: &str = "conduit.body/retained-recording-acceptance@1";
const MAXIMUM_ACCEPTANCE_BYTES: u64 = 12 * 1024;

/// The Owner keeps the signed receipt before transport can lose its reply.
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RetainedRecordingAcceptance {
    schema: String,
    challenge: conduit_body::CurrentMemberPayloadChallenge,
    accepting_play: conduit_core::ActivePlayId,
    transcript: [u8; 32],
    producer_signature: Vec<u8>,
    acceptance_signature: Vec<u8>,
}

impl Owner {
    /// Issue one challenge for the exact current member and selected JSON
    /// residence. A signed payload remains attribution, not publication approval.
    #[cfg(target_os = "linux")]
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

    /// Publish authenticated bytes through the selected Recorder and sign its
    /// exact retained commit for the producer that supplied those bytes.
    #[cfg(target_os = "linux")]
    pub(crate) fn publish_member_recording(
        &mut self,
        root: &std::path::Path,
        session: &conduit_core::LinkBindingId,
        payload: &[u8],
        signature: &[u8],
        maximum_millis: u64,
    ) -> Result<(conduit_core::ActivePlayId, [u8; 64]), String> {
        if !(1..=60_000).contains(&maximum_millis) {
            return Err("recording publication requires a finite residence deadline".into());
        }
        let attributed = self.authenticate_member_recording(session, payload, signature)?;
        let source = super::super::super::retained_source::checked(root)?
            .ok_or("retained recording Source is absent")?;
        self.plan_selected_residence(&source)?;
        let mut reply = None;
        self.run_selected_residence_with_receipt(
            root,
            Some(attributed.payload().to_vec()),
            maximum_millis,
            |owner, outcome| {
                let retained =
                    owner.recording_acceptance(session, signature, &attributed, outcome)?;
                let acceptance = retained
                    .acceptance_signature
                    .as_slice()
                    .try_into()
                    .map_err(|_| "recording acceptance signature length")?;
                reply = Some((retained.accepting_play.clone(), acceptance));
                let encoded = serde_json::to_vec(&retained)
                    .map_err(|error| format!("encode recording acceptance: {error}"))?;
                if encoded.len() as u64 > MAXIMUM_ACCEPTANCE_BYTES {
                    return Err("recording acceptance exceeds finite residence".into());
                }
                serde_json::to_value(retained)
                    .map(Some)
                    .map_err(|error| error.to_string())
            },
        )?;
        reply.ok_or_else(|| "recording acceptance missing after retained execution".into())
    }

    #[cfg(target_os = "linux")]
    fn recording_acceptance(
        &self,
        session: &conduit_core::LinkBindingId,
        signature: &[u8],
        attributed: &conduit_body::AttributedCurrentMemberPayload<'_>,
        outcome: &super::super::residence::ResidenceOutcome,
    ) -> Result<RetainedRecordingAcceptance, String> {
        let super::super::residence::ResidenceCompletion::Published(reference) =
            &outcome.completion
        else {
            return Err("selected recording publication did not commit".into());
        };
        self.inspect_current_member_carrier(session)?;
        let active = self
            .member_carrier
            .as_ref()
            .and_then(|custody| custody.active.as_ref())
            .ok_or("recording carrier custody absent after publication")?;
        self.require_current_native_member(&active.member)?;
        let witness = self
            .admissions
            .as_ref()
            .ok_or("member admission custody absent")?
            .current_member_continuity(
                &self.session.evidence().membership,
                &active.member.credential.part_id,
                &active.member.host_advertisement,
            )
            .map_err(|error| format!("recording member after publication: {error:?}"))?;
        let identity = self
            .member_carrier_identity
            .as_ref()
            .ok_or("original owner signing custody absent")?;
        let acceptance =
            identity.sign_recording_acceptance(&witness, &outcome.report, reference, attributed)?;
        let play = &outcome.report.report().play.active_play_id;
        let transcript = conduit_body::current_member_payload_acceptance_transcript(
            attributed.challenge(),
            attributed.payload(),
            play,
        )
        .map_err(|error| format!("recording acceptance transcript: {error:?}"))?;
        Ok(RetainedRecordingAcceptance {
            schema: ACCEPTANCE_SCHEMA.into(),
            challenge: attributed.challenge().clone(),
            accepting_play: play.clone(),
            transcript,
            producer_signature: signature.to_vec(),
            acceptance_signature: acceptance.to_vec(),
        })
    }

    /// Recover the original signed reply for a currently authenticated
    /// member. This does not re-publish, refresh the original attempt, or
    /// sign another acceptance.
    #[cfg(target_os = "linux")]
    pub(crate) fn recover_member_recording_acceptance(
        &self,
        root: &std::path::Path,
        session: &conduit_core::LinkBindingId,
        payload: &[u8],
        producer_signature: &[u8],
    ) -> Result<(conduit_core::ActivePlayId, [u8; 64]), String> {
        self.inspect_current_member_carrier(session)?;
        let active = self
            .member_carrier
            .as_ref()
            .and_then(|custody| custody.active.as_ref())
            .ok_or("recording recovery carrier absent")?;
        self.require_current_native_member(&active.member)?;
        let witness = self
            .admissions
            .as_ref()
            .ok_or("member admission custody absent")?
            .current_member_continuity(
                &self.session.evidence().membership,
                &active.member.credential.part_id,
                &active.member.host_advertisement,
            )
            .map_err(|error| format!("recording recovery member: {error:?}"))?;
        if producer_signature.len() != 64 {
            return Err("invalid recording recovery signature length".into());
        }
        let history = super::super::state::execution_history(root)?;
        let receipts = history["receipts"]
            .as_array()
            .ok_or("execution history receipts absent")?;
        let signed_attempt = serde_json::json!(producer_signature);
        let mut matching = receipts
            .iter()
            .rev()
            .filter_map(|receipt| receipt.get("recording_acceptance"))
            .filter(|value| value["producer_signature"] == signed_attempt);
        let retained: RetainedRecordingAcceptance = if let Some(value) = matching.next() {
            if matching.next().is_some() {
                return Err("multiple retained acceptances for the original signed attempt".into());
            }
            serde_json::from_value(value.clone())
        } else {
            // Read the earlier dedicated receipt format for existing roots.
            let bytes = crate::durable_host::bounded_read(
                &root.join("body/recording-acceptance.json"),
                MAXIMUM_ACCEPTANCE_BYTES,
            )?;
            serde_json::from_slice(&bytes)
        }
        .map_err(|error| format!("decode recording acceptance: {error}"))?;
        let challenge = &retained.challenge;
        let current_owner = self.member_carrier_peer()?;
        if retained.schema != ACCEPTANCE_SCHEMA
            || &challenge.body_id != witness.body_id()
            || &challenge.part_id != witness.part_id()
            || challenge.member.host_id != witness.peer().host_id
            || challenge.member.verifying_key != witness.peer().verifying_key
            || challenge.receiver.host_id != current_owner.host_id
            || challenge.receiver.verifying_key != current_owner.verifying_key
            || challenge.payload_contract != "environment/recording-chunk@1"
            || producer_signature.len() != 64
            || retained.producer_signature != producer_signature
        {
            return Err("recording recovery differs from the original signed attempt".into());
        }
        let transcript = conduit_body::current_member_payload_acceptance_transcript(
            challenge,
            payload,
            &retained.accepting_play,
        )
        .map_err(|error| format!("recover recording acceptance transcript: {error:?}"))?;
        if transcript != retained.transcript {
            return Err("recording recovery payload differs from the committed receipt".into());
        }
        conduit_body::verify_current_member_payload_acceptance(
            challenge,
            &challenge.receiver,
            payload,
            &retained.accepting_play,
            &retained.acceptance_signature,
        )
        .map_err(|error| format!("recover signed recording acceptance: {error:?}"))?;
        Ok((
            retained.accepting_play,
            retained
                .acceptance_signature
                .try_into()
                .map_err(|_| "retained recording acceptance signature length")?,
        ))
    }

    /// Consume a matching attempt before decoding or effects. Current member,
    /// carrier and selected reference are independently checked again.
    #[cfg(target_os = "linux")]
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
}

/// Owner-local clock only. Its epoch is never compared with a producer clock.
#[cfg(target_os = "linux")]
fn recording_clock_millis() -> Result<u64, String> {
    static EPOCH: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    u64::try_from(EPOCH.get_or_init(Instant::now).elapsed().as_millis())
        .map_err(|_| "recording clock exhausted".into())
}
