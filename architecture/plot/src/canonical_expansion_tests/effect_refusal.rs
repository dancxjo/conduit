use super::*;
use conduit_core::{
    ExternalEffectBehavior, ReplayBehavior, SemanticDependence, SuspensionBehavior,
    TemporalStateBehavior, VariabilityBehavior,
};

#[test]
fn expression_refusal_identifies_the_called_kind_and_independent_law() {
    let port = |name, direction| PortDescriptor {
        port_id: port_id(name),
        value_kind: kind_id(conduit_core::SCALAR_INFO_ID),
        direction,
        temporal: conduit_core::PortTemporal::Value,
        abnormal_kind: None,
    };
    for (kind_name, law_index, ineligible_law, reason) in [
        (
            "test/effect",
            0,
            KindSemanticLaw::ExternalEffects(ExternalEffectBehavior::Observable),
            "external effect",
        ),
        (
            "test/state",
            1,
            KindSemanticLaw::TemporalState(TemporalStateBehavior::Retained),
            "temporal state",
        ),
        (
            "test/suspend",
            5,
            KindSemanticLaw::Suspension(SuspensionBehavior::MaySuspend),
            "may suspend",
        ),
        (
            "test/time",
            2,
            KindSemanticLaw::TimeDependence(SemanticDependence::Ambient),
            "ambient time",
        ),
        (
            "test/random",
            3,
            KindSemanticLaw::RandomDependence(SemanticDependence::Ambient),
            "ambient randomness",
        ),
        (
            "test/resource",
            4,
            KindSemanticLaw::ResourceDependence(SemanticDependence::Ambient),
            "ambient resource",
        ),
        (
            "test/variable",
            6,
            KindSemanticLaw::Variability(VariabilityBehavior::AdmittedVariability),
            "deterministic result",
        ),
        (
            "test/replay",
            7,
            KindSemanticLaw::Replay(ReplayBehavior::Ineligible),
            "exact replay",
        ),
    ] {
        let mut laws = crate::pure_expression_semantic_laws();
        laws[law_index] = ineligible_law;
        let mut profile = ProfileCatalog::new();
        profile
            .insert_kind(Kind {
                kind_id: kind_id(kind_name),
                kind_contract_revision: KindIdentity::from(format!("{kind_name}@1")),
                startup_parameters: vec![],
                shorthand: Some((port_id("value"), port_id("result"))),
                inputs: vec![port("value", PortDirection::Input)],
                outputs: vec![port("result", PortDirection::Output)],
                configuration: vec![],
                semantic_laws: laws,
                limits: CapabilityLimits {
                    max_active_instances: 1,
                    max_queue_items: 1,
                    max_queue_bytes: 8,
                },
            })
            .unwrap();
        let source = format!(
            "plot dangerous (\n    >> value: Scalar\n    result: Scalar >>\n) = ({kind_name}(.))\n"
        );
        let checked = check_syntax_document(
            &parse_syntax_document(&source),
            &profile.startup_catalog().unwrap(),
        )
        .unwrap();
        let refusal =
            expand_canonical_plot_for_authoring(&checked, "dangerous", &profile).unwrap_err();
        assert!(refusal.message.contains(kind_name), "{}", refusal.message);
        assert!(refusal.message.contains(reason), "{}", refusal.message);
        assert_eq!(refusal.code, "CND-FRM-046");
        assert!(refusal
            .message
            .contains("ineligible for pure expression use"));
    }
}
