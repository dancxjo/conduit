//! Body-lived document Back. Recovery and publication both precede Current.
use super::{
    factory::{validate_placement, BrowserInstallation},
    BrowserBack,
};
use conduit_core::{resource_requirement, ConfigurationValue, HostCallRequirement, PlannedGear};
use conduit_kernel::HostedValueStore;
use conduit_semantic_catalog::{
    apply_document_edit, TextDocument, MAXIMUM_TEXT_DOCUMENT_BYTES, MAXIMUM_TEXT_EDIT_BYTES,
};

pub(crate) const HOST_CALL: &str = "conduit.host/browser-body-document@1";
pub(crate) const RESOURCE_CLASS: &str = "conduit.resource/body-document-slot@1";
const IMPLEMENTATION: &str = "browser/indexeddb-body-document@1";

pub(super) static INSTALLATION: BrowserInstallation = BrowserInstallation {
    implementation_id: IMPLEMENTATION,
    offer,
    prepare,
    perform: None,
};

fn offer() -> conduit_core::CapabilityOffer {
    let contract = conduit_semantic_catalog::keep_body_document_semantic_contract();
    let target_kind = Some(contract.kind_id.clone());
    conduit_core::BackOfferBuilder::new(
        contract,
        conduit_core::Back {
            capability_id: IMPLEMENTATION.into(),
            execution_profile_id: IMPLEMENTATION.into(),
            implementation_id: IMPLEMENTATION.into(),
            artifact_id: "conduit-browser-runtime/body-document@1".into(),
            host_calls: vec![HostCallRequirement {
                contract_id: HOST_CALL.into(),
                target_kind,
                maximum_in_flight: 1,
                maximum_input_bytes: MAXIMUM_TEXT_EDIT_BYTES,
                maximum_output_bytes: MAXIMUM_TEXT_DOCUMENT_BYTES,
            }],
            resource_requirements: vec![resource_requirement(RESOURCE_CLASS, 1)],
            authority_requirements: vec![],
        },
    )
    .build()
}

fn prepare(placement: &PlannedGear, values: &mut HostedValueStore) -> Result<BrowserBack, String> {
    validate_placement(placement, &offer())?;
    BrowserBack::application_state(values, MAXIMUM_TEXT_EDIT_BYTES)
}

const SIZE: usize = MAXIMUM_TEXT_DOCUMENT_BYTES as usize;
pub(crate) struct Document {
    pub(crate) maximum: usize,
    current: [u8; SIZE],
    length: usize,
    candidate: [u8; SIZE],
    proposed: usize,
}

impl Document {
    pub(crate) fn for_placement(placement: &PlannedGear) -> Result<Option<Box<Self>>, String> {
        if placement.implementation_id.as_str() != IMPLEMENTATION {
            return Ok(None);
        }
        validate_placement(placement, &offer())?;
        let maximum = placement
            .configuration
            .iter()
            .find_map(|entry| match (entry.key.as_str(), &entry.value) {
                ("maximum-bytes", ConfigurationValue::U64(n)) => usize::try_from(*n).ok(),
                _ => None,
            })
            .filter(|n| (1..=SIZE - 8).contains(n))
            .ok_or("invalid Body document bound")?;
        Ok(Some(Box::new(Self {
            maximum,
            current: [0; SIZE],
            length: 0,
            candidate: [0; SIZE],
            proposed: 0,
        })))
    }

    pub(crate) fn begin(&mut self, input: &[u8]) -> Result<(), String> {
        if self.length == 0 {
            return if input == [0] {
                Ok(())
            } else {
                Err("expected document recovery".into())
            };
        }
        if self.proposed != 0 {
            return Err("document publication already pending".into());
        }
        let size = apply_document_edit(&self.current[..self.length], input, &mut self.candidate)
            .map_err(|error| format!("document edit refused: {error:?}"))?;
        if size > self.maximum + 8 {
            return Err("document exceeds authored bound".into());
        }
        self.proposed = size;
        Ok(())
    }

    pub(crate) fn proposal(&self) -> Option<&[u8]> {
        (self.proposed != 0).then_some(&self.candidate[..self.proposed])
    }

    pub(crate) fn acknowledge(&mut self, bytes: &[u8]) -> Result<(), String> {
        let document = TextDocument::decode(bytes)
            .map_err(|error| format!("invalid recovered document: {error:?}"))?;
        if document.text.len() > self.maximum
            || (document.revision == 0 && !document.text.is_empty())
        {
            return Err("invalid retained document generation".into());
        }
        if self.length != 0 && self.proposal() != Some(bytes) {
            return Err("publication differs from proposed document".into());
        }
        self.current[..bytes.len()].copy_from_slice(bytes);
        self.length = bytes.len();
        self.proposed = 0;
        Ok(())
    }
}
