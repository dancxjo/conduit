//! One Owner-authenticated recording attempt across the snapshot effect.
use conduit_body::{
    AttributedCurrentMemberPayload, CurrentMemberContinuity, CurrentMemberPayloadChallenge,
    FederationPeer, ResidentPlot,
};
use conduit_core::{CheckedPlotId, SourceDocumentId};
use std::{fs, io::ErrorKind, path::Path};

const SCHEMA: &str = "conduit.body/retained-recording-attempt@1";
const MAXIMUM_BYTES: u64 = 8 * 1024;
const PATH: &str = "body/recording-attempt.json";

/// The producer retains the chunk. The Owner retains the authenticated
/// transcript and Source pin before allowing the selected Recorder to run.
/// These facts carry no terminal result or authority to retire a generation.
#[derive(Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RecordingAttempt {
    schema: String,
    source: SourceDocumentId,
    checked: CheckedPlotId,
    challenge: CurrentMemberPayloadChallenge,
    transcript: [u8; 32],
    producer_signature: Vec<u8>,
}

impl RecordingAttempt {
    pub(super) fn challenge(&self) -> &CurrentMemberPayloadChallenge {
        &self.challenge
    }

    pub(super) fn load(root: &Path) -> Result<Option<Self>, String> {
        let path = root.join(PATH);
        match fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() => {}
            Ok(_) => return Err("recording attempt is not a regular file".into()),
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(format!("inspect recording attempt: {error}")),
        }
        let bytes = crate::durable_host::bounded_read(&path, MAXIMUM_BYTES)?;
        serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|error| format!("decode retained recording attempt: {error}"))
    }

    pub(super) fn verify_return(
        &self,
        resident: &ResidentPlot,
        selected_scope: &[u8; 32],
        member: &CurrentMemberContinuity,
        owner: &FederationPeer,
        payload: &[u8],
        signature: &[u8],
    ) -> Result<(), String> {
        let challenge = &self.challenge;
        if self.schema != SCHEMA
            || self.source != resident.source_document_id
            || self.checked != resident.checked_plot_id
            || &challenge.selected_scope != selected_scope
            || challenge.payload_contract != "environment/recording-chunk@1"
            || &challenge.body_id != member.body_id()
            || &challenge.part_id != member.part_id()
            || challenge.member.host_id != member.peer().host_id
            || challenge.member.verifying_key != member.peer().verifying_key
            || challenge.receiver.host_id != owner.host_id
            || challenge.receiver.verifying_key != owner.verifying_key
            || self.producer_signature != signature
        {
            return Err("recording recovery differs from the retained attempt".into());
        }
        conduit_body::verify_current_member_payload_signature(
            challenge,
            &member.peer().verifying_key,
            payload,
            signature,
        )
        .map_err(|error| format!("verify retained recording payload: {error:?}"))?;
        let transcript = conduit_body::current_member_payload_transcript(challenge, payload)
            .map_err(|error| format!("recording recovery transcript: {error:?}"))?;
        if transcript != self.transcript {
            return Err("recording recovery differs from the retained transcript".into());
        }
        Ok(())
    }

    pub(super) fn new(
        source: &SourceDocumentId,
        checked: &CheckedPlotId,
        attributed: &AttributedCurrentMemberPayload<'_>,
        signature: &[u8],
    ) -> Result<Self, String> {
        Self::for_payload(
            source,
            checked,
            attributed.challenge(),
            attributed.payload(),
            signature,
        )
    }

    pub(super) fn for_payload(
        source: &SourceDocumentId,
        checked: &CheckedPlotId,
        challenge: &CurrentMemberPayloadChallenge,
        payload: &[u8],
        signature: &[u8],
    ) -> Result<Self, String> {
        let transcript = conduit_body::current_member_payload_transcript(challenge, payload)
            .map_err(|error| format!("recording attempt transcript: {error:?}"))?;
        Ok(Self {
            schema: SCHEMA.into(),
            source: source.clone(),
            checked: checked.clone(),
            challenge: challenge.clone(),
            transcript,
            producer_signature: signature.to_vec(),
        })
    }

    pub(super) fn retain(&self, root: &Path) -> Result<(), String> {
        let path = root.join(PATH);
        match fs::symlink_metadata(&path) {
            Ok(_) => return self.require_retained(root),
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(format!("inspect recording attempt: {error}")),
        }
        let bytes = serde_json::to_vec(self).map_err(|error| error.to_string())?;
        if bytes.len() as u64 > MAXIMUM_BYTES {
            return Err("recording attempt exceeds finite custody".into());
        }
        crate::durable_host::write_bytes_atomic(&path, &bytes)
    }

    fn require_retained(&self, root: &Path) -> Result<(), String> {
        if Self::load(root)?.as_ref() != Some(self) {
            return Err("another recording attempt occupies selected Owner custody".into());
        }
        Ok(())
    }

    /// Call only after the Owner terminal journal has retained the acceptance.
    pub(super) fn clear(&self, root: &Path) -> Result<(), String> {
        self.require_retained(root)?;
        let path = root.join(PATH);
        fs::remove_file(&path).map_err(|error| format!("clear recording attempt: {error}"))?;
        fs::File::open(root.join("body"))
            .and_then(|directory| directory.sync_all())
            .map_err(|error| format!("sync cleared recording attempt: {error}"))
    }
}
