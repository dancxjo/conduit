//! Exercise the authored policy through a selected installed Gear before assembling self-state.
use std::collections::BTreeMap;
use std::time::Duration;

use conduit_core::{
    ConfigurationValue, ConnectionTrack, OfferGeneration, PortDirection, StructuredInfoValue,
    ValuePayload,
};
use conduit_pete::{
    install_homeostasis_catalogs, reviewed_pete_workload, EnergyState, HomeostasisPolicy,
    PeteWorkloadRole, ValidatedHomeostaticInputs,
};
use conduit_planner::{
    default_expanded_placements, plan_expanded_authoring_with_options, plan_expanded_canonical,
    plan_expanded_canonical_with_options, ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    PortableExpressionProgram, ProfileCatalog, StartupCatalog,
};
use conduit_std_host::{
    ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter, StdHost,
    StdHostComposition, StdHostConfig, TimerAdapter,
};

const SOURCE: &str = include_str!("../../../../bodies/pete/plots/energy-classification.conduit");

#[test]
fn installed_policy_changes_self_state_with_unchanged_host_and_exact_source_facts() {
    let changed = SOURCE.replace(
        ".reserve.measured <= .critical_permille",
        ".reserve.measured < .critical_permille",
    );
    let mut host = StdHost::new_with_composition(
        StdHostConfig {
            host_id: "proof/pete-energy".into(),
            boot_id: "proof/pete-energy-boot".into(),
            offer_generation: OfferGeneration(1),
        },
        StdHostComposition::minimal(),
    );

    let (assembly, assembly_plan) = assembly_plan();
    let observation = super::tests::inputs(100, 100, true, 400, false, true);
    let reference = super::tests::at(100);
    let policy = HomeostasisPolicy::default();
    for (source, expected) in [
        (SOURCE, EnergyState::Critical),
        (&changed, EnergyState::Low),
    ] {
        let checked =
            check_syntax_document(&parse_syntax_document(source), &StartupCatalog::new()).unwrap();
        let authored = expand_canonical_plot_for_authoring(
            &checked,
            "pete/classify-energy",
            &ProfileCatalog::new(),
        )
        .unwrap();
        let [gear] = authored.expanded.gears.as_slice() else {
            panic!("expected one planned classification");
        };
        let ConfigurationValue::Text(encoded) = &gear.configuration[0].value else {
            panic!("expected exact authored program");
        };
        let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
        host.prepare_expression_realizations(&authored.expanded)
            .unwrap();
        let hosts = [host.advertisement().clone()];
        let placements = default_expanded_placements(&authored.expanded, &hosts).unwrap();
        let boundaries = [
            (PortDirection::Input, "observation"),
            (PortDirection::Output, "state"),
        ]
        .into_iter()
        .map(|(direction, name)| {
            (
                ForeBoundaryKey {
                    direction,
                    front_port_id: name.into(),
                    track: ConnectionTrack::Payload,
                },
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: 4096,
                },
            )
        })
        .collect();
        let plan = plan_expanded_authoring_with_options(
            &authored,
            &hosts,
            &placements,
            &["conduit.base/local@1".into()],
            PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: 4096,
                authority_grants: &[],
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &boundaries,
        )
        .unwrap();

        let snapshot = ValidatedHomeostaticInputs::new(&reference, &policy, &observation).unwrap();
        let inputs = [ExternalForeInput {
            front_port_id: "observation".into(),
            track: ConnectionTrack::Payload,
            bytes: snapshot.energy_policy_input(&program.input_type).unwrap(),
        }];
        let mut delivery = ClassificationDelivery::default();
        host.run_external_plot_to(
            plan.fragments[0].clone(),
            &inputs,
            &mut delivery,
            &mut std::io::sink(),
            &mut NoTimer,
        )
        .unwrap();
        let value = delivery.0.unwrap();
        assert_eq!(value.front_port_id.as_str(), "state");
        let state = snapshot
            .finish_energy_policy(&program.output_type, &value.bytes)
            .unwrap();
        assert_eq!(state.energy, expected);
        assert_eq!(state.source_inputs, observation);
        assert_eq!(state.charging, Some(true));
        let committed = super::tests::execute_homeostasis(
            &assembly,
            &assembly_plan,
            &observation,
            &reference,
            Some(ValuePayload {
                value_kind: value.value_kind.clone(),
                encoded: value.bytes.to_vec(),
            }),
        );
        assert_eq!(
            StructuredInfoValue::from_canonical_bytes(&committed).unwrap(),
            state.canonical_value().unwrap(),
        );
    }
}

fn assembly_plan() -> (conduit_plot::ExpandedAuthoringPlot, conduit_core::Plan) {
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    install_homeostasis_catalogs(&mut startup, &mut profile).unwrap();
    let source = include_str!("../../../../bodies/pete/plots/homeostasis-from-energy.conduit");
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let authored =
        expand_canonical_plot_for_authoring(&checked, "pete-homeostasis-from-energy", &profile)
            .unwrap();

    let mut workload = reviewed_pete_workload().unwrap();
    let resident = workload
        .resident_plots
        .iter_mut()
        .find(|item| item.role == PeteWorkloadRole::Homeostasis)
        .unwrap();
    resident.expanded = authored.expanded.clone();
    let hosts = [super::tests::proof_host(
        &workload,
        "proof/pete-assembly",
        "proof/pete-assembly-boot",
        &[PeteWorkloadRole::Homeostasis],
    )];
    let placements = default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let plan = plan_expanded_canonical(
        &authored.expanded,
        &hosts,
        &placements,
        &["conduit.base/local@1".into()],
    )
    .unwrap();
    (authored, plan)
}

#[test]
fn projection_policy_and_assembly_run_in_one_plan() {
    let tail = include_str!("../../../../bodies/pete/plots/homeostasis-authored.conduit");
    let changed = SOURCE.replace(
        ".reserve.measured <= .critical_permille",
        ".reserve.measured < .critical_permille",
    );
    let observed = super::tests::inputs(100, 100, true, 400, false, true);
    let reference = super::tests::at(100);
    let mut startup = StartupCatalog::new();
    let mut profile = ProfileCatalog::new();
    install_homeostasis_catalogs(&mut startup, &mut profile).unwrap();
    for (source, expected) in [(SOURCE, "critical"), (&changed, "low")] {
        let source = format!("{source}\n{tail}");
        let checked = check_syntax_document(&parse_syntax_document(&source), &startup).unwrap();
        let authored =
            expand_canonical_plot_for_authoring(&checked, "pete-homeostasis-authored", &profile)
                .unwrap();
        let policy = authored
            .expanded
            .gears
            .iter()
            .find(|gear| {
                gear.kind_id
                    .as_str()
                    .starts_with("conduitese/pure-expression/")
            })
            .unwrap();
        let ConfigurationValue::Text(encoded) = &policy.configuration[0].value else {
            panic!("expected the checked energy expression");
        };
        let program = PortableExpressionProgram::from_canonical_hex(encoded).unwrap();
        let mut workload = reviewed_pete_workload().unwrap();
        workload
            .resident_plots
            .iter_mut()
            .find(|item| item.role == PeteWorkloadRole::Homeostasis)
            .unwrap()
            .expanded = authored.expanded.clone();
        let mut host = super::tests::proof_host(
            &workload,
            "proof/energy-composite",
            "proof/energy-composite-boot",
            &[PeteWorkloadRole::Homeostasis],
        );
        host.capabilities
            .retain(|offer| offer.kind_id != policy.kind_id);
        host.capabilities.push(
            conduit_std_host::flow_activation::pure_expression_local_offer(&program).unwrap(),
        );
        host.capabilities
            .sort_by(|left, right| left.capability_id.cmp(&right.capability_id));
        let hosts = [host];
        let placements = default_expanded_placements(&authored.expanded, &hosts).unwrap();
        let plan = plan_expanded_canonical_with_options(
            &authored.expanded,
            &hosts,
            &placements,
            &["conduit.base/local@1".into()],
            PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: 8_192,
                authority_grants: &[],
                protected_resource_grants: &[],
                line_offers: &[],
            },
        )
        .unwrap();
        assert_eq!(plan.fragments[0].placements.len(), 3);

        let committed =
            super::tests::execute_homeostasis(&authored, &plan, &observed, &reference, None);
        let value = StructuredInfoValue::from_canonical_bytes(&committed).unwrap();
        let conduit_core::StructuredInfoValueShape::Record(fields) = value.shape() else {
            panic!("expected committed state");
        };
        let energy = fields
            .iter()
            .find(|field| field.name() == "energy")
            .unwrap()
            .value();
        let conduit_core::StructuredInfoValueShape::Variant { tag, .. } = energy.shape() else {
            panic!("expected committed energy outcome");
        };
        assert_eq!(tag, expected);
    }
}

#[derive(Default)]
struct ClassificationDelivery(Option<ExternalForeDelivery>);

impl ExternalForeOutputAdapter for ClassificationDelivery {
    fn deliver(&mut self, value: ExternalForeDelivery) -> Result<(), String> {
        if self.0.is_some() {
            return Err("the classification Fore emitted twice".into());
        }
        self.0 = Some(value);
        Ok(())
    }
}

struct NoTimer;

impl TimerAdapter for NoTimer {
    fn wait(&mut self, _: Duration) {
        panic!("the energy policy requested a timer");
    }
}
