use super::*;
pub fn owner(source: &str, generation: u64) -> (SourceCheckProjection, SourceCheckRequest) {
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profiles).unwrap();
    let context = SourceCheckContext::new(
        CheckContextRevision {
            grammar_edition: "conduitese-v1".into(),
            catalog: "fixture/source-check@1".into(),
            kinds_fores: "reviewed/text-pipeline@1".into(),
            types_laws: "reviewed/text-types@1".into(),
            backs: "empty@1".into(),
        },
        startup,
        profiles,
        CanonicalBackCatalog::new(),
    )
    .unwrap();
    let owner =
        SourceCheckProjection::new("fixture/authorized-source", generation, source, context)
            .unwrap();
    let request = SourceCheckRequest {
        snapshot: owner.snapshot().clone(),
        context: owner.context().clone(),
        entry: "hello".into(),
        limits: SourceCheckLimits::default(),
    };
    (owner, request)
}
#[path = "support/runtime.rs"]
mod runtime;
pub use runtime::{definition, plan};

pub fn bounds() -> SourceCheckPreparationBounds {
    SourceCheckPreparationBounds {
        request_bytes: 16 * 1024,
        report_bytes: 64 * 1024,
        retained_bytes: 128 * 1024,
    }
}
pub struct Capture {
    pub bytes: Vec<u8>,
    pub calls: usize,
}
impl ExternalForeOutputAdapter for Capture {
    fn deliver(&mut self, _: ExternalForeDelivery) -> Result<(), String> {
        panic!("requires kernel commit")
    }
    fn deliver_committed(
        &mut self,
        witness: CommittedForeValue<'_>,
        delivery: ExternalForeDelivery,
    ) -> Result<(), String> {
        assert_eq!(delivery.front_port_id.as_str(), "reply");
        assert_eq!(witness.sequence(), 0);
        self.bytes.extend_from_slice(witness.bytes());
        self.calls += 1;
        Ok(())
    }
}
