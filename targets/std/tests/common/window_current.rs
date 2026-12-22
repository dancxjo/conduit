//! Synthetic owner record. One KEEP selects both the private binding and
//! the exact separately published index. No grant is serialized here.
use conduit_core::*;
#[derive(serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Current {
    pub manifest: Vec<u8>,
    pub consent_revision: u64,
    pub indexed_consent_revision: u64,
    pub consent_current: bool,
    pub binding_revision: u64,
    pub binding: Option<(u64, String)>,
}
impl Current {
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

#[path = "gallery_expression.rs"]
mod checked;
impl Current {
    pub fn permits_search(&self, selected: &BoundedResourceRef) -> bool {
        let program = checked::expression(
            include_str!("../../../../plots/live-conversation/familiarity-query.conduit"),
            "familiarity-query",
        );
        let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
            panic!()
        };
        let selected = selected.encode().unwrap();
        let values = fields
            .iter()
            .map(|field| {
                let bytes = match field.name() {
                    "current_manifest" => vec![u8::from(self.manifest == selected)],
                    "consent_revision" => encode_count(self.consent_revision).to_vec(),
                    "indexed_consent_revision" => {
                        encode_count(self.indexed_consent_revision).to_vec()
                    }
                    _ => panic!(),
                };
                let value = StructuredInfoValue::leaf(field.value_type().clone(), bytes).unwrap();
                StructuredFieldValue::new(field.name(), value).unwrap()
            })
            .collect();
        let bytes = StructuredInfoValue::record(program.input_type.clone(), values)
            .unwrap()
            .canonical_bytes()
            .unwrap();
        let mut prepared =
            conduit_plot::PreparedPortableExpressionEvaluator::new(&program).unwrap();
        let result = prepared.evaluate(&bytes).unwrap();
        assert_eq!(result, program.evaluate(&bytes).unwrap());
        result == [1]
    }
}
