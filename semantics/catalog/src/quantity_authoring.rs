//! Discovery descriptions over the existing quantity and measurement contracts.
use crate::{PaletteCategory, PaletteIconKey, PaletteMetadata, StandardKindContract};
use alloc::vec::Vec;
use conduit_core::{Kind, KindId, KindTerminalBehavior};

pub(super) fn contracts() -> Vec<(StandardKindContract, Kind)> {
    [
        (
            crate::quantity_face_semantic_contract(),
            "Quantity display",
            "Display a named exact quantity with its unit.",
            "quantity: face/quantity(\"Simulated temperature\")",
        ),
        (
            conduit_data::measurement_observation_semantic_contract(),
            "Observe quantity",
            "Record a quantity occurrence with an explicit clock basis.",
            "observe: data/measurement-observation",
        ),
        (
            conduit_data::measurement_window_semantic_contract(),
            "Measurement history",
            "Retain a finite measurement window using a required typed retention profile.",
            "history: data/measurement-count-window",
        ),
        (
            conduit_data::measurement_plot_semantic_contract(),
            "Measurement series",
            "Project a bounded series from recorded measurements, preserving units and gaps.",
            "series: data/measurement-plot",
        ),
        (
            conduit_data::measurement_plot_face_semantic_contract(),
            "Measurement chart",
            "Display a named recorded measurement series.",
            "chart: face/measurement-plot(\"Simulated humidity history\")",
        ),
    ]
    .into_iter()
    .map(|(kind, name, summary, example)| {
        let description = StandardKindContract {
            kind_id: kind.kind_id.clone(),
            plain_name: name.into(),
            summary: summary.into(),
            inputs: kind.inputs.clone(),
            outputs: kind.outputs.clone(),
            configuration: kind.configuration.clone(),
            limits: kind.limits.clone(),
            terminal_behavior: KindTerminalBehavior::CompletesWhenInputsClose,
            hosted_implementation_required: true,
            browser_manifestation_honest: false,
            pico_manifestation_honest: false,
            example: example.into(),
        };
        // Discovery must retain the owner's exact Fore and semantic laws. A
        // description is never converted back into an executable Kind here.
        (description, kind)
    })
    .collect()
}

pub(crate) fn metadata(id: &KindId) -> Option<PaletteMetadata> {
    use conduit_data::*;
    let (category, tags): (_, &'static [&'static str]) = match id.as_str() {
        crate::QUANTITY_FACE_KIND => (
            PaletteCategory::Face,
            &["quantity", "gauge", "unit", "temperature", "humidity"],
        ),
        MEASUREMENT_OBSERVATION_KIND => (
            PaletteCategory::Transform,
            &["quantity", "measurement", "observation", "clock"],
        ),
        MEASUREMENT_COUNT_WINDOW_KIND => (
            PaletteCategory::State,
            &["measurement", "history", "window", "retention"],
        ),
        MEASUREMENT_PLOT_KIND => (
            PaletteCategory::Transform,
            &["measurement", "history", "series"],
        ),
        MEASUREMENT_PLOT_FACE_KIND => (
            PaletteCategory::Face,
            &["measurement", "history", "chart", "unit"],
        ),
        _ => return None,
    };
    Some(PaletteMetadata {
        category,
        tags,
        icon: PaletteIconKey::ChartColumnsIncreasing,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantity_discovery_preserves_each_owners_exact_contract() {
        let palette = crate::GearPalette::standard().unwrap();
        for (_, kind) in contracts() {
            let entry = palette.find(&kind.kind_id).unwrap();
            assert_eq!(entry.kind_contract_revision, kind.kind_contract_revision);
            assert_eq!(entry.front, kind.checked_front());
            assert_eq!(entry.semantic_laws, kind.semantic_laws);
            assert_eq!(entry.inputs, kind.inputs);
            assert_eq!(entry.outputs, kind.outputs);
            assert_eq!(entry.limits, kind.limits);
            assert_eq!(entry.configuration.len(), kind.configuration.len());
            for (projected, field) in entry.configuration.iter().zip(&kind.configuration) {
                assert_eq!(projected.key, field.key);
                assert_eq!(projected.default_value, field.default_value);
                assert_eq!(projected.rule, field.rule);
            }
        }
        assert!(palette
            .search("gauge")
            .unwrap()
            .iter()
            .any(|entry| entry.kind_id.as_str() == crate::QUANTITY_FACE_KIND));
        assert!(palette
            .search("history")
            .unwrap()
            .iter()
            .any(|entry| entry.kind_id.as_str() == conduit_data::MEASUREMENT_COUNT_WINDOW_KIND));
    }
}
