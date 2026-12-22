//! Derive model facts from the selected Gear only. No checkpoint or tensor reads.
use super::{identity, text, ContentBuilder};
use conduit_ai::{
    imported_model_descriptor::{ImportedInspectionRefusal, ImportedModelInspection},
    model_infer_catalog::{configured_model_signature, MODEL_INFER_KIND},
    ModelDimensionConstraint, ModelPortConstraint, ModelValueConstraint,
};
use conduit_core::PlannedGear;

pub(super) fn append(content: &mut ContentBuilder, subject: &str, gear: &PlannedGear) {
    if gear.kind_id.as_str() != MODEL_INFER_KIND {
        return;
    }
    let Ok(signature) = configured_model_signature(&gear.configuration) else {
        text(content, subject, "inference-status", "invalid signature");
        return;
    };
    text(
        content,
        subject,
        "inference-signature",
        &format!(
            "{} v{}",
            signature.identity, signature.compatibility_version
        ),
    );
    let imported = match ImportedModelInspection::from_planned_gear(gear) {
        Ok(value) => Some(value),
        Err(ImportedInspectionRefusal::MissingProperty) => None,
        Err(_) => {
            text(
                content,
                subject,
                "inference-status",
                "invalid checkpoint correspondence",
            );
            return;
        }
    };
    if let Some(model) = &imported {
        text(content, subject, "inference-graph", &model.graph_name);
        text(
            content,
            subject,
            "inference-back-profile",
            &model.back_profile_identity,
        );
        for (name, digest) in [
            ("inference-graph-id", model.checkpoint.graph),
            ("inference-sidecar-id", model.checkpoint.sidecar),
            ("inference-signature-id", model.checkpoint.signature),
            ("inference-descriptor-id", model.checkpoint.descriptor),
            ("inference-admission-id", model.admission_identity),
        ] {
            use std::fmt::Write;
            let mut hex = String::with_capacity(64);
            for byte in digest {
                write!(hex, "{byte:02x}").expect("writing to String");
            }
            identity(content, subject, name, &hex);
        }
    }
    for (name, ports, bindings) in [
        (
            "inference-input",
            signature.inputs.get().as_slice(),
            imported.as_ref().map(|m| &m.inputs),
        ),
        (
            "inference-output",
            signature.outputs.get().as_slice(),
            imported.as_ref().map(|m| &m.outputs),
        ),
    ] {
        for (index, port) in ports.iter().enumerate() {
            // from_planned_gear verified both length and ordered port identity.
            let graph = bindings.map(|map| map[index].graph_name.as_str());
            let row = describe(index, port, graph);
            // Escaping arbitrary checkpoint labels can exceed the Face text bound.
            // Never truncate a name into a different apparent correspondence.
            if row.len() > conduit_face::MAX_FACE_TEXT_BYTES {
                text(
                    content,
                    subject,
                    "inference-status",
                    "port description exceeds Face bound",
                );
                continue;
            }
            text(content, subject, name, &row);
        }
    }
}

fn describe(index: usize, port: &ModelPortConstraint, graph: Option<&str>) -> String {
    let tensor = match &port.value {
        ModelValueConstraint::Tensor(v) => v.constraint(),
        ModelValueConstraint::SampledSignal(v) => v.constraint(),
        ModelValueConstraint::ProbabilisticTensor(v) => v.constraint(),
        ModelValueConstraint::ProbabilisticSignal(v) => v.constraint(),
    };
    let elements = tensor
        .elements
        .get()
        .iter()
        .map(|e| e.semantic_id())
        .collect::<Vec<_>>()
        .join("|");
    let dimensions = tensor
        .axes
        .get()
        .iter()
        .map(|axis| match &axis.dimension {
            ModelDimensionConstraint::Fixed(v) => v.value().to_string(),
            ModelDimensionConstraint::Bounded(v) => format!("{}..{}", v.minimum(), v.maximum()),
        })
        .collect::<Vec<_>>()
        .join(", ");
    let binding = graph
        .map(|name| format!(" graph={name:?}"))
        .unwrap_or_default();
    format!(
        "#{} port={:?}{binding} {:?} {elements} shape=[{dimensions}] max={} bytes {:?}",
        index + 1,
        port.identity.get(),
        port.presence,
        tensor.maximum_bytes,
        tensor.numeric_policy
    )
}

#[cfg(test)]
#[path = "model_tests.rs"]
mod tests;
