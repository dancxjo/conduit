//! DOM editor realization: document in, one committed edit out through Host Call.
use super::factory::{validate_placement, BrowserInstallation};
use super::BrowserBack;
use conduit_core::{
    kind_id, ArtifactId, Back, BackOfferBuilder, CapabilityId, CapabilityOffer, ExecutionProfileId,
    HostCallRequirement, ImplementationId, PlannedGear, FACE_RESOURCE_CLASS,
};
use conduit_kernel::HostedValueStore;
pub(crate) const HOST_CALL: &str = "conduit.host/browser-text-editor@1";
const IMPLEMENTATION: &str = "browser/dom-text-editor@1";
pub(super) static INSTALLATION: BrowserInstallation = BrowserInstallation {
    implementation_id: IMPLEMENTATION,
    offer,
    prepare,
    perform: None,
};
const RECORD_ID: &str = "browser/dom-edit-document@1";
pub(super) static RECORD: BrowserInstallation = BrowserInstallation {
    implementation_id: RECORD_ID,
    offer: record_offer,
    prepare,
    perform: None,
};
fn record_offer() -> CapabilityOffer {
    build_offer(
        RECORD_ID,
        conduit_semantic_catalog::face_edit_document_semantic_contract(),
        512,
        512,
    )
}
fn offer() -> CapabilityOffer {
    build_offer(
        IMPLEMENTATION,
        conduit_semantic_catalog::face_editor_semantic_contract(),
        conduit_semantic_catalog::MAXIMUM_TEXT_DOCUMENT_BYTES,
        conduit_semantic_catalog::MAXIMUM_TEXT_EDIT_BYTES,
    )
}
fn build_offer(
    id: &'static str,
    contract: conduit_core::Kind,
    input: u32,
    output: u32,
) -> CapabilityOffer {
    BackOfferBuilder::new(
        contract,
        Back {
            capability_id: CapabilityId::from(id),
            execution_profile_id: ExecutionProfileId::from(id),
            implementation_id: ImplementationId::from(id),
            artifact_id: ArtifactId::from("conduit-browser-runtime/text-editor@1"),
            host_calls: vec![HostCallRequirement {
                contract_id: HOST_CALL.into(),
                target_kind: Some(kind_id("face/dom-editor@1")),
                maximum_in_flight: 1,
                maximum_input_bytes: input,
                maximum_output_bytes: output,
            }],
            resource_requirements: vec![conduit_core::resource_requirement(FACE_RESOURCE_CLASS, 1)],
            authority_requirements: Vec::new(),
        },
    )
    .build()
}
fn prepare(placement: &PlannedGear, _: &mut HostedValueStore) -> Result<BrowserBack, String> {
    if placement.implementation_id.as_str() == RECORD_ID {
        validate_placement(placement, &record_offer())?;
        return Ok(BrowserBack::unary(512, 1));
    }
    validate_placement(placement, &offer())?;
    Ok(BrowserBack::unary(
        conduit_semantic_catalog::MAXIMUM_TEXT_DOCUMENT_BYTES,
        1,
    ))
}
#[derive(Clone, Debug, serde::Serialize)]
pub(crate) struct EditorDocument {
    #[serde(skip)]
    pub record: bool,
    pub revision: String,
    pub text: String,
    pub label: Option<String>,
}
pub(crate) fn document(placement: &PlannedGear, input: &[u8]) -> Result<EditorDocument, String> {
    if placement.implementation_id.as_str() == RECORD_ID {
        use conduit_core::{StructuredInfoValue, StructuredInfoValueShape as Shape};
        let value = StructuredInfoValue::from_canonical_bytes(input)
            .map_err(|e| format!("document record: {e:?}"))?;
        if value.value_type() != &conduit_semantic_catalog::document_type() {
            return Err("wrong document Type".into());
        }
        let Shape::Record(fields) = value.shape() else {
            return Err("expected document record".into());
        };
        let (Shape::Leaf(revision), Shape::Leaf(text)) =
            (fields[0].value().shape(), fields[1].value().shape())
        else {
            return Err("invalid document fields".into());
        };
        if text.len() > 256 {
            return Err("document exceeds editor capacity".into());
        }
        return Ok(EditorDocument {
            record: true,
            revision: conduit_core::decode_count(revision)
                .map_err(|e| format!("{e:?}"))?
                .to_string(),
            text: core::str::from_utf8(text)
                .map_err(|_| "document UTF-8")?
                .into(),
            label: super::factory::manifestation_label(placement)?,
        });
    }
    let document = conduit_semantic_catalog::TextDocument::decode(input)
        .map_err(|e| format!("editor document: {e:?}"))?;
    Ok(EditorDocument {
        record: false,
        revision: document.revision.to_string(),
        text: core::str::from_utf8(document.text)
            .map_err(|_| "editor UTF-8")?
            .into(),
        label: super::factory::manifestation_label(placement)?,
    })
}

impl EditorDocument {
    pub(crate) fn apply(&self, edit: &[u8]) -> Result<Vec<u8>, String> {
        use conduit_core::{
            StructuredFieldValue as Field, StructuredInfoType as Type, StructuredInfoValue as Value,
        };
        use conduit_semantic_catalog::{apply_document_edit, TextDocument};
        let mut input = [0; 264];
        let mut output = [0; 264];
        let size = TextDocument {
            revision: self.revision.parse().map_err(|_| "invalid revision")?,
            text: self.text.as_bytes(),
        }
        .encode_into(&mut input)
        .map_err(|e| format!("{e:?}"))?;
        let size = apply_document_edit(&input[..size], edit, &mut output)
            .map_err(|e| format!("document edit: {e:?}"))?;
        let field = |name: &str, id: &str, bytes: &[u8]| {
            Field::new(name, Value::leaf(Type::leaf(kind_id(id))?, bytes.to_vec())?)
        };
        let fields = vec![
            field("revision", conduit_core::COUNT_INFO_ID, &output[..8])
                .map_err(|e| format!("{e:?}"))?,
            field("text", conduit_core::TEXT_INFO_ID, &output[8..size])
                .map_err(|e| format!("{e:?}"))?,
        ];
        Value::record(conduit_semantic_catalog::document_type(), fields)
            .and_then(|v| v.canonical_bytes())
            .map_err(|e| format!("document encoding: {e:?}"))
    }
}
