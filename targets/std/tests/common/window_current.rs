//! Synthetic owner record. One KEEP selects both the private binding and
//! the exact separately published index. No grant is serialized here.
use conduit_core::*;
#[derive(Clone, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Current {
    pub manifest: Vec<u8>,
    pub consent_revision: u64,
    pub indexed_consent_revision: u64,
    pub consent_current: [bool; 2],
    pub binding_revision: u64,
    pub bindings: [Option<String>; 2],
}
impl Current {
    // A confirmed spelling change replaces the binding alone. No new
    // embedding, grant or search result travels in the durable owner row.
    pub(super) fn corrected_first_binding(&self, proposed: &'static str) -> Self {
        assert!(self.consent_current[0] && self.bindings[0].is_some());
        let name = crate::introduction::correction(0, self.binding_revision, proposed);
        Self {
            manifest: self.manifest.clone(),
            consent_revision: self.consent_revision,
            indexed_consent_revision: self.indexed_consent_revision,
            consent_current: self.consent_current,
            binding_revision: self.binding_revision + 1,
            bindings: [Some(name), self.bindings[1].clone()],
        }
    }

    pub(super) fn withdraw_first(&self) -> Self {
        Self {
            manifest: self.manifest.clone(),
            consent_revision: self.consent_revision + 1,
            indexed_consent_revision: self.indexed_consent_revision,
            consent_current: [false, self.consent_current[1]],
            binding_revision: self.binding_revision + 1,
            bindings: [None, self.bindings[1].clone()],
        }
    }

    pub fn reference(bytes: &[u8]) -> BoundedResourceRef {
        assert!(bytes.len() <= conduit_std_offers::JSON_SNAPSHOT_MAXIMUM_BYTES as usize);
        BoundedResourceRef {
            identity: ResourceSemanticIdentity::from_digest(semantic_digest(
                "proof/gallery-owner@1",
                b"tones",
            )),
            content_profile: conduit_web::JSON_TEXT_INFO_ID.into(),
            access_class: conduit_std_offers::JSON_SNAPSHOT_ACCESS_CLASS.into(),
            extent: ResourceExtent {
                bytes: bytes.len() as u64,
                items: Some(1),
            },
            lifetime: ResourceLifetime {
                version: ResourceVersionIdentity::from_digest(semantic_digest(
                    "proof/gallery-current@1",
                    bytes,
                )),
                expires_at: None,
            },
        }
    }
    pub fn open(reference: &BoundedResourceRef, bytes: &[u8]) -> Option<Self> {
        if bytes.len() > conduit_std_offers::JSON_SNAPSHOT_MAXIMUM_BYTES as usize
            || &Self::reference(bytes) != reference
        {
            return None;
        }
        let state: Self = serde_json::from_slice(bytes).ok()?;
        BoundedResourceRef::decode(&state.manifest).ok()?;
        Some(state)
    }
}

#[path = "../replan_common/expression.rs"]
#[allow(dead_code)]
mod installed;
#[path = "../../../../plots/live-conversation/proof/query.rs"]
mod query;
use conduit_std_host::{ExternalForeInput, StdHostConfig};
pub struct QueryPolicy {
    case: installed::Case,
    program: conduit_plot::PortableExpressionProgram,
}
impl QueryPolicy {
    pub fn prepare() -> Self {
        let (case, program) = installed::case_for_source(
            StdHostConfig {
                host_id: "host/gallery-policy".into(),
                boot_id: "boot/gallery-policy".into(),
                offer_generation: OfferGeneration(1),
            },
            include_str!("../../../../plots/live-conversation/familiarity-query.conduit"),
            "familiarity-query",
            true,
        );
        assert_eq!(
            case.previous.checked_plot_id,
            case.candidate.checked_plot_id
        );
        assert_ne!(
            case.previous.fragments[0].placements[0].implementation_id,
            case.candidate.fragments[0].placements[0].implementation_id
        );
        Self { case, program }
    }
    pub fn with_search<T>(
        &mut self,
        owner: &Current,
        manifest: &super::ExactVectorManifest,
        open: impl FnOnce() -> T,
    ) -> Option<T> {
        let case = &mut self.case;
        let program = &self.program;
        let same = owner.manifest == manifest.root().reference().encode().unwrap();
        let profiles = owner.consent_current.iter().filter(|flag| **flag).count() as u64;
        let samples = manifest.pages().len() as u64;
        let input = [ExternalForeInput {
            front_port_id: "evidence".into(),
            track: ConnectionTrack::Payload,
            bytes: query::input(
                program,
                same,
                owner.consent_revision,
                owner.indexed_consent_revision,
                profiles,
                samples,
            ),
        }];
        let expected = query::evaluate(
            program,
            same,
            owner.consent_revision,
            owner.indexed_consent_revision,
            profiles,
            samples,
        );
        let mut decision = None;
        for plan in [&case.previous, &case.candidate] {
            let mut outputs = installed::Outputs::default();
            let report = case
                .host
                .run_external_plot_to(
                    plan.fragments[0].clone(),
                    &input,
                    &mut outputs,
                    &mut std::io::sink(),
                    &mut installed::NoTimer,
                )
                .unwrap();
            assert!(matches!(
                report.observations.last().map(|item| &item.kind),
                Some(ObservationKind::PlanTerminal {
                    disposition: TerminalDisposition::Completed
                })
            ));
            let [delivery] = outputs.0.as_slice() else {
                panic!("one query decision")
            };
            assert_eq!(delivery.front_port_id.as_str(), "eligible");
            assert_eq!(delivery.track, ConnectionTrack::Payload);
            let eligible = InfoBool::decode(&delivery.bytes).unwrap().get();
            assert_eq!(eligible, expected);
            decision = Some(eligible);
        }
        decision?.then(open)
    }
}
