//! Strict import boundary for one live multi-host model-pool receipt.

use conduit_core::PoolRealizationEnvelope;
use serde::Deserialize;
use std::{collections::BTreeSet, io::Read, path::Path};

const SCHEMA: &str = "conduit.proof/live-local-model-pool@1";
const MAXIMUM_REALIZATIONS: usize = 16;
const MAXIMUM_OPERATIONS: usize = 16;
const MAXIMUM_SIGNS_PER_OPERATION: usize = 128;
const MAXIMUM_IDENTITY_BYTES: usize = 192;
const MAXIMUM_RECEIPT_BYTES: usize = 512 * 1024;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct LiveLocalModelPoolReceipt {
    schema: String,
    body_id: String,
    wake_id: String,
    source_document_id: String,
    checked_plot_id: String,
    expanded_plot_id: String,
    plan_id: String,
    play_id: String,
    pool_id: String,
    member_kind_id: String,
    member_kind_contract_revision: String,
    realization_envelope: Vec<PoolRealizationEnvelope>,
    operations: Vec<LivePoolOperation>,
    prompt_content_retained: bool,
    physical_evidence: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct LivePoolOperation {
    operation_id: String,
    realization: u16,
    host_id: String,
    boot_id: String,
    capability_id: String,
    member_key: Vec<u8>,
    member_slot: u16,
    member_epoch: u32,
    member_node: u16,
    member_play: u16,
    population_at_admission: u16,
    selection_sign_id: String,
    observation_sign_ids: Vec<String>,
    result_bytes: usize,
    disposition: String,
}

impl LiveLocalModelPoolReceipt {
    pub(super) fn plan_id(&self) -> &str {
        &self.plan_id
    }

    pub(super) fn play_id(&self) -> &str {
        &self.play_id
    }

    pub(super) fn operation_count(&self) -> usize {
        self.operations.len()
    }

    fn validate(&self) -> Result<(), String> {
        if self.schema != SCHEMA {
            return Err("live local-model receipt uses an unknown schema".into());
        }
        for (label, identity) in [
            ("Body", &self.body_id),
            ("Wake", &self.wake_id),
            ("source Plot", &self.source_document_id),
            ("checked plot", &self.checked_plot_id),
            ("expanded Plot", &self.expanded_plot_id),
            ("Plan", &self.plan_id),
            ("Play", &self.play_id),
            ("pool", &self.pool_id),
        ] {
            validate_identity(label, identity)?;
        }
        if self.prompt_content_retained {
            return Err("live local-model receipt retained prompt content".into());
        }
        if self.member_kind_id != "llm/generate"
            || self.member_kind_contract_revision != "conduit.llm/generate@1"
        {
            return Err("live receipt does not name the canonical llm/generate front".into());
        }
        if self.physical_evidence {
            return Err("Workspace receipt cannot self-assert attended physical evidence".into());
        }
        if !(2..=MAXIMUM_REALIZATIONS).contains(&self.realization_envelope.len()) {
            return Err("live local-model receipt requires two to sixteen realizations".into());
        }
        let first = &self.realization_envelope[0];
        let mut host_boots = BTreeSet::new();
        for realization in &self.realization_envelope {
            if realization.member_capacity == 0 || realization.resources.is_empty() {
                return Err("live realization lacks finite member/resource capacity".into());
            }
            if realization.implementation_id != first.implementation_id
                || realization.artifact_id != first.artifact_id
            {
                return Err("live realizations do not expose the same exact model back".into());
            }
            validate_identity("Host", realization.host_id.as_str())?;
            validate_identity("Boot", realization.boot_id.as_str())?;
            if !host_boots.insert((&realization.host_id, &realization.boot_id)) {
                return Err("live realization envelope repeats a host/Boot".into());
            }
        }
        if !(2..=MAXIMUM_OPERATIONS).contains(&self.operations.len()) {
            return Err("live receipt requires two to sixteen completed operations".into());
        }
        let mut operation_ids = BTreeSet::new();
        let mut selected_hosts = BTreeSet::new();
        for operation in &self.operations {
            validate_identity("operation", &operation.operation_id)?;
            validate_identity("selection Sign", &operation.selection_sign_id)?;
            if !operation_ids.insert(operation.operation_id.clone()) {
                return Err("live receipt repeats an operation identity".into());
            }
            let realization = self
                .realization_envelope
                .get(usize::from(operation.realization))
                .ok_or_else(|| "live operation selected outside the plan envelope".to_string())?;
            if operation.host_id != realization.host_id.as_str()
                || operation.boot_id != realization.boot_id.as_str()
                || operation.capability_id != realization.capability_id.as_str()
            {
                return Err("live operation identity differs from its selected realization".into());
            }
            if operation.member_key.len() != 32
                || operation.member_epoch == 0
                || operation.population_at_admission == 0
                || usize::from(operation.population_at_admission) > self.realization_envelope.len()
            {
                return Err("live operation has invalid finite member admission truth".into());
            }
            let _member_identity = (
                operation.member_slot,
                operation.member_node,
                operation.member_play,
            );
            if operation.observation_sign_ids.is_empty()
                || operation.observation_sign_ids.len() > MAXIMUM_SIGNS_PER_OPERATION
                || operation
                    .observation_sign_ids
                    .iter()
                    .any(|identity| validate_identity("observation Sign", identity).is_err())
            {
                return Err("live operation has invalid bounded observation Signs".into());
            }
            if operation.result_bytes == 0 || operation.disposition != "Completed" {
                return Err("live operation did not retain an exact successful terminal".into());
            }
            // A second Boot or an unused alternate cannot establish a second Host.
            selected_hosts.insert(&realization.host_id);
        }
        if selected_hosts.len() < 2 {
            return Err("live operations do not prove work on two selected Hosts".into());
        }
        if !self
            .operations
            .iter()
            .any(|operation| operation.population_at_admission >= 2)
        {
            return Err("live operations do not prove overlapping admitted members".into());
        }
        Ok(())
    }
}

fn validate_identity(label: &str, value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > MAXIMUM_IDENTITY_BYTES
        || value.chars().any(char::is_whitespace)
    {
        return Err(format!("live receipt {label} identity is invalid"));
    }
    Ok(())
}

pub(super) fn read(path: &Path) -> Result<(LiveLocalModelPoolReceipt, Vec<u8>), String> {
    let file = std::fs::File::open(path)
        .map_err(|error| format!("cannot read live receipt {}: {error}", path.display()))?;
    let bytes = bounded_bytes(file)?;
    let receipt: LiveLocalModelPoolReceipt = serde_json::from_slice(&bytes)
        .map_err(|error| format!("invalid live local-model receipt JSON: {error}"))?;
    receipt.validate()?;
    Ok((receipt, bytes))
}

fn bounded_bytes(reader: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take((MAXIMUM_RECEIPT_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|error| format!("cannot read live receipt: {error}"))?;
    if bytes.is_empty() || bytes.len() > MAXIMUM_RECEIPT_BYTES {
        return Err("live local-model receipt exceeds its finite file bound".into());
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn input_extent_is_bounded_even_when_the_reader_never_ends() {
        assert!(bounded_bytes(std::io::repeat(0))
            .unwrap_err()
            .contains("finite file bound"));
        assert!(bounded_bytes(std::io::empty()).is_err());
        let exact = std::io::repeat(0).take(MAXIMUM_RECEIPT_BYTES as u64);
        assert_eq!(bounded_bytes(exact).unwrap().len(), MAXIMUM_RECEIPT_BYTES);
    }

    fn receipt() -> serde_json::Value {
        let realization = |index: u8| {
            serde_json::json!({
                "host_id": format!("host/{index}"),
                "boot_id": format!("boot/{index}"),
                "offer_generation": 1,
                "capability_id": format!("capability/{index}"),
                "implementation_id": "std/local-open-weight-model@1",
                "artifact_id": "model/shared-sha256",
                "member_capacity": 1,
                "resources": [{
                    "pool_id": format!("resource/{index}"),
                    "class_id": "resource/inference-slot",
                    "units": 1,
                    "protected": null,
                    "compute": null,
                    "content": null
                }]
            })
        };
        let operation = |index: u8| {
            serde_json::json!({
                "operation_id": format!("operation/{index}"),
                "realization": index,
                "host_id": format!("host/{index}"),
                "boot_id": format!("boot/{index}"),
                "capability_id": format!("capability/{index}"),
                "member_key": vec![index.saturating_add(1); 32],
                "member_slot": index,
                "member_epoch": 1,
                "member_node": 256 + u16::from(index),
                "member_play": 1,
                "population_at_admission": index + 1,
                "selection_sign_id": format!("sign/selection/{index}"),
                "observation_sign_ids": [format!("sign/observation/{index}")],
                "result_bytes": 12,
                "disposition": "Completed"
            })
        };
        serde_json::json!({
            "schema": SCHEMA,
            "body_id": "body/1", "wake_id": "wake/1",
            "source_document_id": "source/1", "checked_plot_id": "checked/1",
            "expanded_plot_id": "expanded/1", "plan_id": "plan/1", "play_id": "play/1",
            "pool_id": "pool/1",
            "member_kind_id": "llm/generate",
            "member_kind_contract_revision": "conduit.llm/generate@1",
            "realization_envelope": [realization(0), realization(1)],
            "operations": [operation(0), operation(1)],
            "prompt_content_retained": false, "physical_evidence": false
        })
    }

    #[test]
    fn two_boots_of_one_selected_host_do_not_prove_two_host_dispatch() {
        let mut value = receipt();
        // Leave a second eligible Host in the envelope, but send it no work.
        let mut unused = value["realization_envelope"][1].clone();
        unused["boot_id"] = serde_json::json!("boot/unused");
        unused["capability_id"] = serde_json::json!("capability/unused");
        value["realization_envelope"]
            .as_array_mut()
            .unwrap()
            .push(unused);
        value["realization_envelope"][1]["host_id"] = serde_json::json!("host/0");
        value["operations"][1]["host_id"] = serde_json::json!("host/0");
        let one: LiveLocalModelPoolReceipt = serde_json::from_value(value).unwrap();
        assert!(one.validate().unwrap_err().contains("two selected"));
    }

    #[test]
    fn accepts_two_exact_hosts_and_rejects_legacy_kind_single_host_or_plaintext_claim() {
        let valid: LiveLocalModelPoolReceipt = serde_json::from_value(receipt()).unwrap();
        valid.validate().unwrap();

        let mut legacy = receipt();
        legacy["member_kind_id"] = serde_json::json!("ai/generate-text");
        legacy["member_kind_contract_revision"] = serde_json::json!("conduit.ai/generate-text@1");
        let legacy: LiveLocalModelPoolReceipt = serde_json::from_value(legacy).unwrap();
        assert!(legacy.validate().unwrap_err().contains("llm/generate"));

        let mut one = receipt();
        one["operations"][1]["realization"] = serde_json::json!(0);
        one["operations"][1]["host_id"] = serde_json::json!("host/0");
        one["operations"][1]["boot_id"] = serde_json::json!("boot/0");
        one["operations"][1]["capability_id"] = serde_json::json!("capability/0");
        let one: LiveLocalModelPoolReceipt = serde_json::from_value(one).unwrap();
        assert!(one.validate().unwrap_err().contains("two selected"));

        let mut retained = receipt();
        retained["prompt_content_retained"] = serde_json::json!(true);
        let retained: LiveLocalModelPoolReceipt = serde_json::from_value(retained).unwrap();
        assert!(retained.validate().unwrap_err().contains("prompt content"));
    }
}
