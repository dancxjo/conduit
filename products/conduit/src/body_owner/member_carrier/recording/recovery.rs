//! Terminal receipt replay and fresh-Boot Recorder reconciliation.
use super::*;

impl Owner {
    /// Replay a terminal receipt, or admit one exact recovery Play for an
    /// authenticated attempt interrupted before that receipt was retained.
    #[cfg(target_os = "linux")]
    pub(crate) fn recover_member_recording_acceptance(
        &mut self,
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
        self.ensure_execution_retained(root)?;
        let history = super::super::super::state::execution_history(root)?;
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
            let legacy = root.join("body/recording-acceptance.json");
            if matches!(std::fs::symlink_metadata(&legacy), Err(error) if error.kind() == std::io::ErrorKind::NotFound) {
                let resident = self.resident.as_ref().ok_or("recording recovery Source absent")?;
                let owner = self.member_carrier_peer()?;
                let unfinished = match attempt::RecordingAttempt::load(root)? {
                    Some(attempt) => attempt,
                    None => {
                        let challenge = issued::recover(root, resident, &owner)?;
                        attempt::RecordingAttempt::for_payload(
                            &resident.source_document_id, &resident.checked_plot_id, &challenge,
                            payload, producer_signature,
                        )?
                    }
                };
                let selection = self.residence.as_ref()
                    .filter(|selection| selection.matches_host(self.host.advertisement()))
                    .ok_or("recording recovery residence is not selected for this Boot")?;
                let original = &unfinished.challenge().member;
                let producer = selection.recording_producer()
                    .ok_or("member recording recovery requires a selected Recorder")?;
                if !producer.matches_producer(&original.host_id, &original.boot_id) {
                    return Err("retained member differs from selected recording producer".into());
                }
                let reference = selection.json().ok_or("recording recovery has no selected reference")?
                    .reference();
                let scope = conduit_dht11_observation::recording::recording_reference_scope(reference)
                    .map_err(|error| format!("recording recovery scope: {error:?}"))?;
                unfinished.verify_return(
                    resident,
                    &scope,
                    &witness,
                    &owner,
                    payload,
                    producer_signature,
                )?;
                producer.validate_generation(payload)?;
                unfinished.retain(root)?;
                issued::clear_matching(root, unfinished.challenge())?;
                return self.finish_retained_recording(
                    root, session, payload, producer_signature, &unfinished,
                );
            }
            let bytes = crate::durable_host::bounded_read(&legacy, MAXIMUM_ACCEPTANCE_BYTES)?;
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
        if let Some(attempt) = attempt::RecordingAttempt::load(root)? {
            if attempt.challenge() == challenge {
                attempt.clear(root)?;
            }
        }
        Ok((
            retained.accepting_play,
            retained
                .acceptance_signature
                .try_into()
                .map_err(|_| "retained recording acceptance signature length")?,
        ))
    }

    fn finish_retained_recording(
        &mut self,
        root: &std::path::Path,
        session: &conduit_core::LinkBindingId,
        payload: &[u8],
        producer_signature: &[u8],
        attempt: &attempt::RecordingAttempt,
    ) -> Result<(conduit_core::ActivePlayId, [u8; 64]), String> {
        use sha2::{Digest, Sha256};
        let source = super::super::super::super::retained_source::checked(root)?
            .ok_or("retained recording Source is absent")?;
        self.plan_selected_residence(&source)?;
        let mut reply = None;
        self.run_selected_residence_with_receipt(
            root,
            Some(payload.to_vec()),
            5000,
            Some(Sha256::digest(payload).into()),
            |owner, outcome| {
                let super::super::super::residence::ResidenceCompletion::Published(reference) =
                    &outcome.completion
                else {
                    return Err("recording recovery did not commit in the fresh Play".into());
                };
                owner.inspect_current_member_carrier(session)?;
                let active = owner
                    .member_carrier
                    .as_ref()
                    .and_then(|custody| custody.active.as_ref())
                    .ok_or("recording recovery carrier absent after publication")?;
                owner.require_current_native_member(&active.member)?;
                let witness = owner
                    .admissions
                    .as_ref()
                    .ok_or("member admission custody absent")?
                    .current_member_continuity(
                        &owner.session.evidence().membership,
                        &active.member.credential.part_id,
                        &active.member.host_advertisement,
                    )
                    .map_err(|error| {
                        format!("recording recovery member after publication: {error:?}")
                    })?;
                let challenge = attempt.challenge();
                let signature = owner
                    .member_carrier_identity
                    .as_ref()
                    .ok_or("original owner signing custody absent")?
                    .sign_recovered_recording_acceptance(
                        &witness,
                        &outcome.report,
                        reference,
                        challenge,
                        payload,
                        producer_signature,
                    )?;
                let play = &outcome.report.report().play.active_play_id;
                let transcript = conduit_body::current_member_payload_acceptance_transcript(
                    challenge, payload, play,
                )
                .map_err(|error| format!("recovered recording acceptance transcript: {error:?}"))?;
                let retained = RetainedRecordingAcceptance {
                    schema: ACCEPTANCE_SCHEMA.into(),
                    challenge: challenge.clone(),
                    accepting_play: play.clone(),
                    transcript,
                    producer_signature: producer_signature.to_vec(),
                    acceptance_signature: signature.to_vec(),
                };
                reply = Some((play.clone(), signature));
                serde_json::to_value(retained)
                    .map(Some)
                    .map_err(|error| error.to_string())
            },
        )?;
        let reply =
            reply.ok_or("recording recovery acceptance missing after retained execution")?;
        attempt.clear(root)?;
        Ok(reply)
    }
}
