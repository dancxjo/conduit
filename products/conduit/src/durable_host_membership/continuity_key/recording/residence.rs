//! One bounded producer generation in the installed member's state.
#![allow(dead_code)] // Installed producer orchestration will own this residence.

use super::*;
use conduit_core::BoundedResourceRef;
use conduit_dht11_observation::{recording::recording_reference_scope, ObservationContract};
use std::io::ErrorKind;

const MAX_BYTES: u64 = 12 * 1024;

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "state", rename_all = "kebab-case", deny_unknown_fields)]
enum Generation {
    Pending {
        reference: Vec<u8>,
        content: String,
    },
    Retired {
        reference_scope: [u8; 32],
        receipt_transcript: [u8; 32],
        signature_first: [u8; 32],
        signature_last: [u8; 32],
    },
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
        pending: &PendingRecordingSnapshot,
    ) -> Result<(), String> {
        match self.read()? {
            Some(Generation::Pending { reference, content })
                if reference == pending.expected_reference() && content == pending.content() =>
            {
                self.sync_directory()
            }
            Some(_) => Err("recording residence already owns another generation or receipt".into()),
            None => self.write(&Generation::Pending {
                reference: pending.expected_reference().to_vec(),
                content: pending.content().into(),
            }),
        }
    }

    pub(in crate::durable_host) fn recover(
        &self,
        context: RecordingContext<'_>,
        contract: &ObservationContract,
        samples: usize,
        selected: &BoundedResourceRef,
    ) -> Result<RecordingRecovery, String> {
        match self.read()? {
            None => Ok(RecordingRecovery::Absent),
            Some(Generation::Pending { reference, content }) => PendingRecordingSnapshot::recover(
                context, contract, samples, selected, &reference, &content,
            )
            .map(RecordingRecovery::Pending)
            .map_err(|e| format!("recover recording generation: {e:?}")),
            Some(Generation::Retired {
                reference_scope, ..
            }) => {
                let selected_scope = recording_reference_scope(selected)
                    .map_err(|e| format!("recover selected recording reference: {e:?}"))?;
                if reference_scope != selected_scope {
                    return Err("recording retirement belongs to another selected reference".into());
                }
                Ok(RecordingRecovery::Retired)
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
        let retired = Generation::Retired {
            reference_scope: pending.reference_scope(),
            receipt_transcript: verified.receipt_transcript,
            signature_first: *signature_first,
            signature_last: *signature_last,
        };
        match self.read()? {
            Some(Generation::Pending { reference, content })
                if reference == pending.expected_reference() && content == pending.content() =>
            {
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
