//! The whole-Plot cost selector must consider a later consumer before it
//! asks for prices. Use actual installed offers. There is deliberately no
//! calibration or timing estimate in this refusal test.
use super::*;
use crate::{ThreadTimer, TimerAdapter};
use conduit_planner::{
    resource_cost::*, HardRealizationRequirements, PerformanceIntent, PlanningOptions,
    RealizationDecisionDisposition, RealizationPolicy, RealizationRejection,
};
use conduit_semantic_catalog as catalog;
use std::collections::BTreeMap;

fn validate_result(bytes: &[u8]) -> Result<(), CostEvidenceRefusal> {
    let value = StructuredInfoValue::from_canonical_bytes(bytes)
        .map_err(|_| CostEvidenceRefusal::InvalidWorkInput)?;
    if value.value_type() != &catalog::numerical_result_type() {
        return Err(CostEvidenceRefusal::InvalidWorkInput);
    }
    Ok(())
}

#[test]
fn late_consumer_filters_cost_candidates_before_any_forecast() {
    let mut startup = conduit_plot::StartupCatalog::new();
    let mut profiles = conduit_plot::ProfileCatalog::new();
    catalog::install_numerical_catalogs(&mut startup, &mut profiles).unwrap();
    let source = |policy: &str| {
        format!("plot main {{\n a: math/realize(request={{value:0.3,maximum-error:1}})\n b: face/numerical-result(label=\"inherited\")\n c: face/numerical-result(label=\"peer\"{policy})\n a.result >> b.input\n a.result >> c.input\n}}.\n")
    };
    let doc = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(&source("")),
        &startup,
    )
    .unwrap();
    let expanded = conduit_plot::expand_canonical_plot(&doc, "main", &profiles).unwrap();
    let mut owner = crate::StdHost::new();
    owner.prepare_numerical_realizations(&expanded).unwrap();
    let host = owner.advertisement();
    let exact = host
        .capabilities
        .iter()
        .find(|o| o.implementation.implementation_id.as_str() == EXACT)
        .unwrap();
    let certificate = PreparedNumericalRealization::from_property(
        &exact.realization_properties[0],
        &mut ExactNumericWork::new(WORK),
    )
    .unwrap();
    let value = ValuePayload {
        value_kind: exact.outputs[0].value_kind.clone(),
        encoded: catalog::numerical_result_value(&certificate)
            .unwrap()
            .canonical_bytes()
            .unwrap(),
    };
    // A concrete exact payload is valid at both Faces in every case. No
    // downstream forecast is inferred for a differently encoded alternative.
    let codecs = [CostInputCodec::admit(
        &value.value_kind,
        &exact.implementation.artifact_id,
        catalog::NUMERICAL_RESULT_MAX_BYTES as usize,
        validate_result,
    )
    .unwrap()];
    let policy = RealizationPolicy::default();
    let requirements = HardRealizationRequirements::default();
    for (constraint, eligible) in [
        ("", 3),
        (
            ",numerical-demand=precision-only(absolute(0.000000000000000012))",
            2,
        ),
        (
            ",numerical-demand=precision-only(absolute(0.000000000000000011))",
            1,
        ),
        (",numerical-demand=precision-only(exact(empty))", 1),
    ] {
        let plot =
            conduit_plot::parse_with_startup(&source(constraint), &startup, &profiles).unwrap();
        assert_eq!(plot.gears[0].kind_id.as_str(), NUMERICAL_REALIZE_KIND);
        let inputs = [CostInput {
            port: &plot.gears[1].inputs[0].port_id,
            value: &value,
        }];
        let operations = plot
            .gears
            .iter()
            .map(|gear| CostPlanningOperation {
                demand: if gear.inputs.is_empty() {
                    CostDemand::admit(gear, &[])
                } else {
                    CostDemand::admit_with_catalog(gear, &inputs, &[], &codecs)
                }
                .unwrap(),
                forecasts: &[],
                requirements: &requirements,
                tie_policy: &policy,
                intent: PerformanceIntent::Interactive,
                unavailable: UnavailableCostPolicy::RequireKnown,
            })
            .collect::<Vec<_>>();
        let now = ThreadTimer
            .monotonic_observation(&host.host_id, &host.boot_id)
            .unwrap();
        let contexts = [CostEvaluationContext {
            host,
            calibrations: &[],
            now: &now,
            execution_observations: &[],
        }];
        let error = plan_selected_realizations_with_costs(
            &plot,
            CostPlanningInputs {
                hosts: std::slice::from_ref(host),
                contexts: &contexts,
                operations: &operations,
                advertisements: &[],
                observations: &[],
                bases: &["conduit.base/local@1".into()],
                options: PlanningOptions {
                    connection_bases: &BTreeMap::new(),
                    line_candidates: &BTreeMap::new(),
                    connection_item_capacity: 1,
                    connection_byte_capacity: catalog::NUMERICAL_RESULT_MAX_BYTES,
                    authority_grants: &[],
                    protected_resource_grants: &[],
                    line_offers: &[],
                },
            },
            &mut ExactNumericWork::new(WORK),
        )
        .unwrap_err();
        let CostPlanningError::Selection {
            gear_id,
            error,
            preceding,
        } = error
        else {
            panic!("{error:?}")
        };
        assert_eq!(gear_id, plot.gears[0].gear_id);
        assert!(preceding.is_empty());
        let CostSelectionError::NoUsableForecast { realization, costs } = *error else {
            panic!("{error:?}")
        };
        assert_eq!(costs.len(), eligible, "{constraint}");
        assert!(costs
            .iter()
            .all(|c| c.submitted.is_none() && c.reason.is_none()));
        assert_eq!(realization.signs.len(), 3);
        for sign in realization.signs {
            let admitted = match sign.implementation_id.as_str() {
                EXACT => true,
                FLOAT => eligible >= 2,
                INTEGER => eligible == 3,
                _ => panic!("foreign candidate"),
            };
            assert_eq!(
                costs.iter().any(|c| c.capability_id == sign.capability_id),
                admitted
            );
            if !admitted {
                assert_eq!(
                    sign.disposition,
                    RealizationDecisionDisposition::Rejected(RealizationRejection::Numerical {
                        reason: NumericalRealizationRefusal::ToleranceExceeded
                    })
                );
            }
        }
    }
}
