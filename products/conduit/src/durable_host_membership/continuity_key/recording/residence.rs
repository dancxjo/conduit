//! One bounded producer generation in the installed member's state.
#![allow(dead_code)] // Installed producer orchestration will own this residence.

use super::*;
use conduit_core::BoundedResourceRef;
use conduit_dht11_observation::{recording::recording_reference_scope, ObservationContract};
use std::io::ErrorKind;

#[path = "residence/selection.rs"]
mod selection;
use selection::RecordingSelection;

const MAX_BYTES: u64 = 12 * 1024;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "kebab-case", deny_unknown_fields)]
enum Generation {
    Pending {
        reference: Vec<u8>,
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selection: Option<RecordingSelection>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        prior_retirement: Option<Retirement>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        attempt: Option<Box<RetainedAttempt>>,
    },
    Retired(Retirement),
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(in crate::durable_host) struct RetainedAttempt {
    pub(super) challenge: CurrentMemberPayloadChallenge,
    pub(super) producer_signature: Vec<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    origin: Option<RecordingOrigin>,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Retirement {
    reference_scope: [u8; 32],
    receipt_transcript: [u8; 32],
    signature_first: [u8; 32],
    signature_last: [u8; 32],
}

impl RetainedAttempt {
    pub(in crate::durable_host) fn signature(&self) -> &[u8] {
        &self.producer_signature
    }

    /// Prove the exact historic bytes and original Owner before any send.
    pub(in crate::durable_host) fn verify_recovery_request(
        &self,
        state: &Path,
        current: &MembershipCredential,
        actual: &HostAdvertisement,
        pending: &PendingRecordingSnapshot,
    ) -> Result<(), String> {
        let installation =
            super::super::super::read_installation(&state.join("installation.json"))?;
        let installed = super::super::super::load_joined_credential(state, &installation)?;
        validate_member_scope(state, &installed)?;
        let owner = super::super::super::owner_pin::selected_owner(state)?;
        let key_record = read(&state.join("body").join(PATH))?;
        let key = SpawnInvitationSecret::from_csprng_bytes(key_record.secret)
            .map_err(|_| "invalid retained continuity key")?;
        let challenge = &self.challenge;
        if &installed != current
            || actual.protocol_version != conduit_core::PROTOCOL_VERSION
            || actual.host_id != current.host_id
            || actual.boot_id != current.boot_id
            || challenge.member.host_id != current.host_id
            || challenge.member.verifying_key != key.verifying_key()
            || challenge.body_id != current.body_id
            || challenge.part_id != current.part_id
            || challenge.receiver.host_id != owner.host_id
            || challenge.receiver.verifying_key != owner.verifying_key
            || challenge.payload_contract != CONTRACT
            || challenge.selected_scope != pending.reference_scope()
            || self.producer_signature.len() != 64
        {
            return Err("recording recovery differs from retained installed custody".into());
        }
        conduit_body::verify_current_member_payload_signature(
            challenge,
            &key.verifying_key(),
            pending.content().as_bytes(),
            &self.producer_signature,
        )
        .map_err(|error| format!("recover producer recording attribution: {error:?}"))
    }

    /// Check the old signed acceptance under the same installed Owner key.
    /// Current custody must retain the producer's Host, Part and continuity
    /// key. Recovery never grants authority to resend samples as a fresh Play.
    pub(in crate::durable_host) fn verify_recovered_acceptance<'a>(
        &self,
        state: &'a Path,
        current: &MembershipCredential,
        actual: &HostAdvertisement,
        pending: &'a PendingRecordingSnapshot,
        play: &conduit_core::ActivePlayId,
        signature: &[u8],
    ) -> Result<VerifiedRecordingAcceptance<'a>, String> {
        self.verify_recovery_request(state, current, actual, pending)?;
        let challenge = &self.challenge;
        let payload = pending.content().as_bytes();
        conduit_body::verify_current_member_payload_acceptance(
            challenge,
            &challenge.receiver,
            payload,
            play,
            signature,
        )
        .map_err(|error| format!("verify recovered recording acceptance: {error:?}"))?;
        let receipt_transcript =
            conduit_body::current_member_payload_acceptance_transcript(challenge, payload, play)
                .map_err(|error| format!("recovered recording acceptance transcript: {error:?}"))?;
        Ok(VerifiedRecordingAcceptance {
            state,
            generation: pending,
            receipt_transcript,
            receipt_signature: signature
                .try_into()
                .map_err(|_| "recovered recording acceptance signature length")?,
        })
    }
}

pub(in crate::durable_host) enum RecordingRecovery {
    Absent,
    Pending(PendingRecordingSnapshot),
    Retired,
}

/// Own the durable slot across comparison, update, and directory sync.
pub(in crate::durable_host) struct RecordingResidence {
    path: PathBuf,
    _lock: fs::File,
}

impl RecordingResidence {
    pub(in crate::durable_host) fn open(state: &Path) -> Result<Self, String> {
        require_directory(state)?;
        let body = state.join("body");
        require_directory(&body)?;
        let lock = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(body.join("recording-generation.lock"))
            .map_err(|e| format!("open recording generation lock: {e}"))?;
        lock.try_lock()
            .map_err(|e| format!("lock recording generation: {e}"))?;
        Ok(Self {
            path: body.join("recording-generation.json"),
            _lock: lock,
        })
    }

    pub(in crate::durable_host) fn retain(
        &self,
        context: RecordingContext<'_>,
        pending: &PendingRecordingSnapshot,
    ) -> Result<(), String> {
        let selection = RecordingSelection::new(context, pending)?;
        match self.read()? {
            Some(Generation::Pending {
                reference,
                content,
                selection: retained,
                prior_retirement,
                attempt,
            }) if reference == pending.expected_reference() && content == pending.content() => {
                if retained.is_none() {
                    return self.write(&Generation::Pending {
                        reference,
                        content,
                        selection: Some(selection),
                        prior_retirement,
                        attempt,
                    });
                }
                if retained.as_ref() != Some(&selection) {
                    return Err(
                        "recording selection differs from retained generation custody".into(),
                    );
                }
                self.sync_directory()
            }
            Some(_) => Err("recording residence already owns another generation or receipt".into()),
            None => self.write(&Generation::Pending {
                reference: pending.expected_reference().to_vec(),
                content: pending.content().into(),
                selection: Some(selection),
                prior_retirement: None,
                attempt: None,
            }),
        }
    }

    /// Reopen an unsigned generation only on its original producer Boot.
    /// A signed attempt has a separate recovery path and cannot be re-signed.
    pub(in crate::durable_host) fn reopen_unsigned_generation(
        &self,
        actual: &HostAdvertisement,
    ) -> Result<PendingRecordingSnapshot, String> {
        let Some(Generation::Pending {
            reference,
            content,
            selection: Some(selection),
            attempt: None,
            ..
        }) = self.read()?
        else {
            return Err("recording publication requires a retained unsigned generation".into());
        };
        selection.reopen(actual, &reference, &content)
    }

    /// Retain the exact signed attempt before the producer writes it to the
    /// carrier. A generation with an uncertain attempt cannot be re-signed.
    pub(in crate::durable_host) fn retain_attempt(
        &self,
        signed: &SignedPendingRecording<'_>,
    ) -> Result<(), String> {
        if signed.state.join("body/recording-generation.json") != self.path {
            return Err("recording attempt belongs to another installed member state".into());
        }
        let Some(mut generation @ Generation::Pending { .. }) = self.read()? else {
            return Err("recording attempt requires a pending generation".into());
        };
        let Generation::Pending {
            reference,
            content,
            selection,
            attempt,
            ..
        } = &mut generation
        else {
            unreachable!("matched pending generation");
        };
        if reference.as_slice() != signed.pending.expected_reference()
            || content.as_str() != signed.pending.content()
        {
            return Err("recording attempt differs from the retained generation".into());
        }
        if let Some(retained) = selection {
            let signed_selection = RecordingSelection::new(
                RecordingContext {
                    host: &signed.challenge.member.host_id,
                    boot: &signed.challenge.member.boot_id,
                    plan: &signed.origin.plan,
                    play: &signed.origin.play,
                },
                signed.pending,
            )?;
            if *retained != signed_selection {
                return Err(
                    "recording attempt differs from the retained producer selection".into(),
                );
            }
        }
        let next = RetainedAttempt {
            challenge: signed.challenge.clone(),
            producer_signature: signed.signature.to_vec(),
            origin: Some(signed.origin.clone()),
        };
        match attempt {
            Some(existing) if existing.as_ref() == &next => self.sync_directory(),
            Some(_) => Err("recording generation already owns another signed attempt".into()),
            None => {
                *attempt = Some(Box::new(next));
                self.write(&generation)
            }
        }
    }

    pub(in crate::durable_host) fn retained_attempt(
        &self,
        pending: &PendingRecordingSnapshot,
    ) -> Result<Option<RetainedAttempt>, String> {
        match self.read()? {
            Some(Generation::Pending {
                reference,
                content,
                attempt,
                ..
            }) if reference == pending.expected_reference() && content == pending.content() => {
                Ok(attempt.map(|attempt| *attempt))
            }
            _ => Err("recording recovery requires the exact pending generation".into()),
        }
    }

    /// Reopen an attempt retained before transmission using the original
    /// selection. No new challenge or signature is issued during recovery.
    pub(in crate::durable_host) fn reopen_signed_generation(
        &self,
    ) -> Result<(PendingRecordingSnapshot, RetainedAttempt), String> {
        let Some(Generation::Pending {
            reference,
            content,
            attempt: Some(attempt),
            ..
        }) = self.read()?
        else {
            return Err("recording recovery requires a retained signed attempt".into());
        };
        let origin = attempt
            .origin
            .as_ref()
            .ok_or("the retained recording attempt predates installed recovery provenance")?;
        let selected = BoundedResourceRef::decode(&reference)
            .map_err(|e| format!("recover recording reference: {e:?}"))?;
        if recording_reference_scope(&selected)
            .map_err(|e| format!("recover recording scope: {e:?}"))?
            != attempt.challenge.selected_scope
        {
            return Err("retained recording reference differs from signed attempt".into());
        }
        let context = RecordingContext {
            host: &attempt.challenge.member.host_id,
            boot: &attempt.challenge.member.boot_id,
            plan: &origin.plan,
            play: &origin.play,
        };
        let contract = ObservationContract::prepare()
            .map_err(|e| format!("prepare recording recovery contract: {e:?}"))?;
        let pending = PendingRecordingSnapshot::recover(
            context,
            &contract,
            origin.samples,
            &selected,
            &reference,
            &content,
        )
        .map_err(|e| format!("reopen retained recording generation: {e:?}"))?;
        Ok((pending, *attempt))
    }

    /// Replace one exact retired generation with a separately selected pending
    /// generation. Comparing the original retirement also makes retry safe
    /// after an uncertain directory sync.
    pub(in crate::durable_host) fn advance(
        &self,
        context: RecordingContext<'_>,
        previous: &BoundedResourceRef,
        next: &PendingRecordingSnapshot,
    ) -> Result<(), String> {
        let selection = RecordingSelection::new(RecordingContext { ..context }, next)?;
        let previous_scope = recording_reference_scope(previous)
            .map_err(|e| format!("previous recording reference: {e:?}"))?;
        let next_reference = BoundedResourceRef::decode(next.expected_reference())
            .map_err(|e| format!("next recording reference: {e:?}"))?;
        if previous.identity == next_reference.identity
            && previous.lifetime.version == next_reference.lifetime.version
        {
            return Err("recording advance requires a new generation".into());
        }
        match self.read()? {
            Some(Generation::Retired(retirement))
                if retirement.reference_scope == previous_scope =>
            {
                self.write(&Generation::Pending {
                    reference: next.expected_reference().to_vec(),
                    content: next.content().into(),
                    selection: Some(selection),
                    prior_retirement: Some(retirement),
                    attempt: None,
                })
            }
            Some(Generation::Pending {
                reference,
                content,
                prior_retirement: Some(retirement),
                ..
            }) if retirement.reference_scope == previous_scope
                && reference == next.expected_reference()
                && content == next.content() =>
            {
                self.retain(context, next)
            }
            _ => Err("recording advance requires the exact prior retirement".into()),
        }
    }

    pub(in crate::durable_host) fn recover(
        &self,
        context: RecordingContext<'_>,
        contract: &ObservationContract,
        samples: usize,
        selected: &BoundedResourceRef,
    ) -> Result<RecordingRecovery, String> {
        let selected_scope = recording_reference_scope(selected)
            .map_err(|e| format!("recover selected recording reference: {e:?}"))?;
        match self.read()? {
            None => Ok(RecordingRecovery::Absent),
            Some(Generation::Pending {
                prior_retirement: Some(retirement),
                ..
            })
            | Some(Generation::Retired(retirement))
                if retirement.reference_scope == selected_scope =>
            {
                Ok(RecordingRecovery::Retired)
            }
            Some(Generation::Pending {
                reference, content, ..
            }) => PendingRecordingSnapshot::recover(
                context, contract, samples, selected, &reference, &content,
            )
            .map(RecordingRecovery::Pending)
            .map_err(|e| format!("recover recording generation: {e:?}")),
            Some(Generation::Retired(_)) => {
                Err("recording retirement belongs to another selected reference".into())
            }
        }
    }

    pub(in crate::durable_host) fn retire(
        &self,
        verified: &VerifiedRecordingAcceptance<'_>,
    ) -> Result<(), String> {
        if verified.state.join("body/recording-generation.json") != self.path {
            return Err("recording acceptance belongs to another installed member state".into());
        }
        let pending = verified.generation;
        let [signature_first, signature_last] = verified.receipt_signature.as_chunks::<32>().0
        else {
            unreachable!("fixed recording signature width");
        };
        let retired = Generation::Retired(Retirement {
            reference_scope: pending.reference_scope(),
            receipt_transcript: verified.receipt_transcript,
            signature_first: *signature_first,
            signature_last: *signature_last,
        });
        match self.read()? {
            Some(Generation::Pending {
                reference, content, ..
            }) if reference == pending.expected_reference() && content == pending.content() => {
                self.write(&retired)
            }
            Some(existing) if existing == retired => self.sync_directory(),
            _ => Err("recording retirement differs from the retained generation".into()),
        }
    }

    fn sync_directory(&self) -> Result<(), String> {
        fs::File::open(
            self.path
                .parent()
                .ok_or("recording residence has no parent")?,
        )
        .and_then(|directory| directory.sync_all())
        .map_err(|e| format!("sync recording generation: {e}"))
    }

    fn read(&self) -> Result<Option<Generation>, String> {
        match fs::symlink_metadata(&self.path) {
            Ok(_) => {
                let bytes = crate::durable_host::bounded_read(&self.path, MAX_BYTES)?;
                serde_json::from_slice(&bytes)
                    .map(Some)
                    .map_err(|e| format!("decode recording generation: {e}"))
            }
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("inspect recording generation: {e}")),
        }
    }

    fn write(&self, generation: &Generation) -> Result<(), String> {
        let bytes = serde_json::to_vec(generation).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err("recording generation exceeds finite residence".into());
        }
        crate::durable_host::write_bytes_atomic(&self.path, &bytes)
    }
}
