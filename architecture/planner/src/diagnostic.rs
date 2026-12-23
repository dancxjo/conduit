use crate::PlannerError;
use alloc::collections::BTreeMap;
use conduit_plot::{
    CheckedPlot, DiagnosticSeverity, RelatedDiagnosticSubject, StructuredDiagnosticV1,
};

pub fn structured_planner_diagnostic(
    plot: &CheckedPlot,
    error: &PlannerError,
) -> Option<StructuredDiagnosticV1> {
    let (code, summary, correction) = classification(error)?;
    Some(
        StructuredDiagnosticV1::new(
            code,
            DiagnosticSeverity::Error,
            summary,
            plot.source_document_id.as_str(),
            None,
            None,
            vec![RelatedDiagnosticSubject {
                relationship: "checked-plot".into(),
                subject: plot.checked_plot_id.as_str().into(),
                span: None,
            }],
            BTreeMap::new(),
            vec!["planner-detail".into()],
            vec![
                correction.into(),
                "host-local planner detail is redacted from the public diagnostic".into(),
            ],
        )
        .expect("one planning diagnostic is within the fixed schema bounds"),
    )
}

fn classification(error: &PlannerError) -> Option<(&'static str, &'static str, &'static str)> {
    match error {
        PlannerError::UnknownCapability(_) => Some((
            "CND-PLN-006",
            "no semantically eligible front-compatible realization is available",
            "Check that an available Host offers a Back for the checked Kind, Fore and semantic contract.",
        )),
        PlannerError::WrongKindContractRevision(_) => Some((
            "CND-PLN-015",
            "selected realization has a different semantic contract",
            "Select a Back that implements the checked Kind revision, semantic laws and configuration contract.",
        )),
        PlannerError::IncompatibleCheckedFront(_) => Some((
            "CND-PLN-012",
            "selected realization has a different canonical checked front",
            "Compare the checked and offered Fore roles, Types, timing and value contracts.",
        )),
        PlannerError::HardRealizationRequirementUnsatisfied(_) => Some((
            "CND-PLN-013",
            "selected realization does not satisfy a hard planning requirement",
            "Select a Back that satisfies every hard planning requirement.",
        )),
        PlannerError::CurrentResourceObservationUnavailable(_) => Some((
            "CND-PLN-014",
            "no realization is admissible under current resource observations",
            "Provide a current observation that satisfies the resource requirement or select another resource.",
        )),
        PlannerError::IncompatiblePortContract(_) => Some((
            "CND-PLN-011",
            "selected realization has an incompatible port contract",
            "Compare the connected ports' Types, timing and capacity requirements.",
        )),
        PlannerError::InvalidPlotIdentity(_) => Some((
            "CND-PLN-001",
            "checked plot identity is invalid",
            "Check and expand the current Source before planning.",
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use crate::prelude::*;

    use super::*;
    use conduit_core::{CheckedPlotId, ExpandedPlotId, SourceDocumentId};

    fn checked_plot() -> CheckedPlot {
        CheckedPlot {
            source_document_id: SourceDocumentId::from("source-1"),
            checked_plot_id: CheckedPlotId::from("checked-1"),
            expanded_plot_id: ExpandedPlotId::from("expanded-1"),
            name: "demo".into(),
            completion: conduit_plot::PlotCompletionPolicy::Live,
            gears: Vec::new(),
            connections: Vec::new(),
            exports: Vec::new(),
            nested_plots: Vec::new(),
        }
    }

    #[test]
    fn front_mismatch_is_structured_without_nominal_or_private_detail() {
        let diagnostic = structured_planner_diagnostic(
            &checked_plot(),
            &PlannerError::IncompatibleCheckedFront(
                "gear secret front differs from host-local secret".into(),
            ),
        )
        .unwrap();
        let json = serde_json::to_string(&diagnostic).unwrap();
        assert_eq!(diagnostic.code, "CND-PLN-012");
        assert!(diagnostic.summary.contains("canonical checked front"));
        assert!(diagnostic.notes[0].contains("Fore roles"));
        assert!(!json.contains("host-local secret"));
        assert!(!json.contains("gear secret"));
        assert_eq!(diagnostic.source_document_id, "source-1");
        assert_eq!(diagnostic.related[0].subject, "checked-1");
    }

    #[test]
    fn missing_front_compatible_offer_has_a_stable_functional_code() {
        let diagnostic = structured_planner_diagnostic(
            &checked_plot(),
            &PlannerError::UnknownCapability("nominal-name-is-not-the-gate".into()),
        )
        .unwrap();
        assert_eq!(diagnostic.code, "CND-PLN-006");
        assert_eq!(
            diagnostic.summary,
            "no semantically eligible front-compatible realization is available"
        );
    }

    #[test]
    fn semantic_contract_mismatch_is_distinct_from_front_mismatch() {
        let diagnostic = structured_planner_diagnostic(
            &checked_plot(),
            &PlannerError::WrongKindContractRevision("private semantic identity".into()),
        )
        .unwrap();
        assert_eq!(diagnostic.code, "CND-PLN-015");
        assert_eq!(
            diagnostic.summary,
            "selected realization has a different semantic contract"
        );
        assert!(diagnostic.notes[0].contains("semantic laws"));
    }

    #[test]
    fn hard_requirement_refusal_has_a_stable_non_policy_code() {
        let diagnostic = structured_planner_diagnostic(
            &checked_plot(),
            &PlannerError::HardRealizationRequirementUnsatisfied("private candidate facts".into()),
        )
        .unwrap();
        let json = serde_json::to_string(&diagnostic).unwrap();
        assert_eq!(diagnostic.code, "CND-PLN-013");
        assert!(diagnostic.summary.contains("hard planning requirement"));
        assert!(!json.contains("private candidate facts"));
    }

    #[test]
    fn current_observation_refusal_is_distinct_and_redacted() {
        let diagnostic = structured_planner_diagnostic(
            &checked_plot(),
            &PlannerError::CurrentResourceObservationUnavailable("private pool state".into()),
        )
        .unwrap();
        let json = serde_json::to_string(&diagnostic).unwrap();
        assert_eq!(diagnostic.code, "CND-PLN-014");
        assert!(diagnostic.summary.contains("current resource observations"));
        assert!(!json.contains("private pool state"));
    }

    #[test]
    fn unreviewed_failures_do_not_collapse_into_a_generic_public_code() {
        let diagnostic = structured_planner_diagnostic(
            &checked_plot(),
            &PlannerError::UnknownHost("private-host".into()),
        );
        assert!(diagnostic.is_none());
    }
}
