//! Private raw Source custody for a prospective retained workset generation.
//! This record is not authority, a durable receipt, or an accepted generation.
//! Ordinary recovery must independently plan from its exact source bytes
//! AFTER the trusted owner/persistence continuation has admitted that record.
use super::MAXIMUM_SOURCE_BYTES;
use conduit_body::{
    AdmissionManager, BodyBiographyEvidence, BodyId, BodyLifecycleSession, BodyPlotPlan,
    ResidentPlot,
};
use conduit_core::{BootId, HostAdvertisement, HostId};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

#[derive(Serialize, Deserialize)]
enum SourceSchema {
    #[serde(rename = "conduit.workspace/retained-authored-source@1")]
    V1,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RetainedWorksetSource {
    schema: SourceSchema,
    body_id: BodyId,
    workload_revision: u64,
    source_digest: [u8; 32],
    exact_source: String,
}

impl RetainedWorksetSource {
    pub(super) fn new(
        evidence: &BodyBiographyEvidence,
        exact_source: String,
    ) -> Result<Self, String> {
        let source_digest = Sha256::digest(exact_source.as_bytes()).into();
        let record = Self {
            schema: SourceSchema::V1,
            body_id: evidence.body_id.clone(),
            workload_revision: evidence.body.workload_revision,
            source_digest,
            exact_source,
        };
        record.require_source(evidence)?;
        Ok(record)
    }

    pub(super) fn digest(&self) -> [u8; 32] {
        self.source_digest
    }

    fn require_source(&self, evidence: &BodyBiographyEvidence) -> Result<&str, String> {
        if self.body_id != evidence.body_id
            || self.workload_revision != evidence.body.workload_revision
        {
            return Err(
                "retained authored Source belongs to another Body/workload revision".into(),
            );
        }
        if self.exact_source.len() > MAXIMUM_SOURCE_BYTES
            || self.exact_source.is_empty() != evidence.body.workset.plots().is_empty()
            || self.source_digest != <[u8; 32]>::from(Sha256::digest(self.exact_source.as_bytes()))
        {
            return Err("retained authored Source extent or digest mismatch".into());
        }
        Ok(&self.exact_source)
    }

    /// The private preparation and a future admitted recovery use the SAME
    /// ordinary checked Plan entrance. Even a well-formed record needs
    /// independent exact selected Source correspondence before any Plan.
    pub(super) fn plan(
        &self,
        evidence: &BodyBiographyEvidence,
        original: Option<(&BodyBiographyEvidence, &str)>,
        offers: &[HostAdvertisement],
        host: &HostId,
        boot: &BootId,
    ) -> Result<Vec<BodyPlotPlan>, String> {
        let source = self.require_source(evidence)?;
        crate::creche::plan_reviewed_workspace_revision(
            original,
            (evidence, source),
            offers,
            host,
            boot,
            &[],
            crate::creche::PlanningAuthority {
                browser_audio: crate::creche::BrowserAudioAuthority::None,
            },
        )
    }
}

/// Borrowed candidate generation wire shape, never published by this module.
/// The eventual trusted CAS must atomically retain this exact Source, Body
/// biography, admission, foreground and archives. It is deliberately not the
/// existing public body@1 Restore record.
#[derive(Serialize)]
pub(super) struct CandidateGeneration<'a> {
    schema: &'static str,
    evidence: &'a BodyBiographyEvidence,
    admission: &'a AdmissionManager,
    foreground: Option<&'a ResidentPlot>,
    pending_archives: &'a [conduit_body::BodyBiographyArchiveSegment],
    retained_source: &'a RetainedWorksetSource,
}
pub(super) fn candidate_generation<'a>(
    candidate: &'a BodyLifecycleSession,
    admission: &'a AdmissionManager,
    source: &'a RetainedWorksetSource,
) -> CandidateGeneration<'a> {
    CandidateGeneration {
        schema: "conduit.workspace/authored-body-candidate@1",
        evidence: candidate.evidence(),
        admission,
        foreground: candidate.foreground(),
        pending_archives: candidate.pending_archives(),
        retained_source: source,
    }
}
