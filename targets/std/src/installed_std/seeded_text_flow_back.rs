//! Bind the existing seeded-state Back to the exact hosted Text realization.
use super::back::{BackBudget, BackFactory, InstalledBack};
use conduit_core::{kind_id, CheckedValueContract, PlannedGear, StructuredInfoType, TEXT_INFO_ID};
use conduit_semantic_catalog::SEEDED_TEXT_FLOW_MAXIMUM_BYTES;

pub(super) static FACTORY: BackFactory = BackFactory {
    implementation_id: conduit_std_offers::SEEDED_TEXT_FLOW_IMPLEMENTATION,
    budget,
    prepare,
};

fn validate(gear: &PlannedGear) -> Result<(), String> {
    let expected = conduit_std_offers::seeded_text_flow_offer();
    if gear.kind_id != expected.kind_id
        || gear.kind_contract_revision != expected.kind_contract_revision
        || gear.capability_id != expected.capability_id
        || gear.execution_profile_id != expected.implementation.execution_profile_id
        || gear.implementation_id != expected.implementation.implementation_id
        || gear.artifact_id != expected.implementation.artifact_id
        || gear.inputs != expected.inputs
        || gear.outputs != expected.outputs
        || gear.semantic_contract != expected.semantic_contract
        || gear.limits != expected.limits
        || !gear.configuration.is_empty()
        || !gear.host_calls.is_empty()
        || gear.base.is_some()
        || !gear.resources.is_empty()
        || !gear.authority.is_empty()
        || !gear.pool_references.is_empty()
        || !gear.realization_properties.is_empty()
        || !gear.realization_characteristics.is_empty()
    {
        return Err("seeded Text Flow differs from its exact selected realization".into());
    }
    Ok(())
}

fn budget(gear: &PlannedGear) -> Result<BackBudget, String> {
    validate(gear)?;
    Ok(BackBudget {
        value_items: 1,
        value_bytes: SEEDED_TEXT_FLOW_MAXIMUM_BYTES,
        maximum_value_bytes: SEEDED_TEXT_FLOW_MAXIMUM_BYTES,
        host_requests: 0,
        sign_items: 32,
    })
}

fn prepare(
    gear: &PlannedGear,
    _: &mut conduit_kernel::HostedValueStore,
) -> Result<InstalledBack, String> {
    validate(gear)?;
    let text = kind_id(TEXT_INFO_ID);
    let contract = CheckedValueContract::new(text.clone(), SEEDED_TEXT_FLOW_MAXIMUM_BYTES, vec![])
        .map_err(|error| format!("seeded Text value contract: {error:?}"))?;
    let schema =
        StructuredInfoType::leaf(text).map_err(|error| format!("seeded Text schema: {error:?}"))?;
    conduit_composite::SeededStateBack::prepare_flow(&contract, &schema)
        .map(InstalledBack::SeededTextFlow)
        .map_err(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_core::{ConnectionTrack, PortDirection};
    use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Replies(Vec<Vec<u8>>);

    impl crate::ExternalForeOutputAdapter for Replies {
        fn deliver(&mut self, output: crate::ExternalForeDelivery) -> Result<(), String> {
            if output.track == ConnectionTrack::Payload {
                self.0.push(output.bytes.to_vec());
            }
            Ok(())
        }
    }

    #[test]
    fn selected_literal_seeds_text_flow_then_two_replies_drain_and_close() {
        let mut startup = conduit_plot::StartupCatalog::new();
        let mut profile = conduit_plot::ProfileCatalog::new();
        startup
            .insert_value_kind_alias("Text", kind_id(TEXT_INFO_ID))
            .unwrap();
        conduit_text::install_text_catalogs(&mut startup, &mut profile).unwrap();
        conduit_semantic_catalog::install_seeded_text_flow_kind(&mut startup, &mut profile)
            .unwrap();
        let checked = conduit_plot::check_syntax_document(
            &conduit_plot::parse_syntax_document(
                "plot feedback (
                    >> reply: Text...| <= 256B
                    output: Text...| <= 256B >>
                ) {
                    state: state/seeded/text-flow
                    initial: text/literal-flow(\"\")
                    initial.text >> state.seed
                    reply >> state.next
                    state.current >> output
                }
",
            ),
            &startup,
        )
        .unwrap();
        let expanded =
            conduit_plot::expand_canonical_plot_for_authoring(&checked, "feedback", &profile)
                .unwrap();
        let mut host = crate::StdHost::new();
        let hosts = [host.advertisement().clone()];
        let placements =
            conduit_planner::default_expanded_placements(&expanded.expanded, &hosts).unwrap();
        let boundaries = [
            ("reply", PortDirection::Input),
            ("output", PortDirection::Output),
        ]
        .into_iter()
        .map(|(name, direction)| {
            (
                ForeBoundaryKey {
                    direction,
                    front_port_id: name.into(),
                    track: ConnectionTrack::Payload,
                },
                ConnectionQueueLimits {
                    item_capacity: 1,
                    byte_capacity: SEEDED_TEXT_FLOW_MAXIMUM_BYTES,
                },
            )
        })
        .collect();
        let mut plan = conduit_planner::plan_expanded_authoring_with_options(
            &expanded,
            &hosts,
            &placements,
            &["conduit.base/local@1".into()],
            PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: SEEDED_TEXT_FLOW_MAXIMUM_BYTES,
                authority_grants: &[],
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &boundaries,
        )
        .unwrap();
        let fragment = plan.fragments.pop().unwrap();
        assert!(fragment.placements.iter().any(|gear| {
            gear.implementation_id.as_str() == conduit_std_offers::TEXT_LITERAL_FLOW_IMPLEMENTATION
        }));
        let gear = fragment
            .placements
            .iter()
            .find(|gear| {
                gear.implementation_id.as_str()
                    == conduit_std_offers::SEEDED_TEXT_FLOW_IMPLEMENTATION
            })
            .unwrap();
        let mut foreign = gear.clone();
        foreign.capability_id = "foreign/feedback".into();
        assert!(budget(&foreign).is_err());
        let inputs = [
            ("reply", &b"First reply."[..]),
            ("reply", &b"Second reply."[..]),
        ]
        .map(|(port, bytes)| crate::ExternalForeInput {
            front_port_id: port.into(),
            track: ConnectionTrack::Payload,
            bytes: bytes.to_vec(),
        });
        let mut replies = Replies::default();
        let report = host
            .run_external_plot_sequence_to(
                fragment,
                &inputs,
                &mut replies,
                &mut Vec::new(),
                &mut crate::ThreadTimer,
            )
            .unwrap();
        assert_eq!(
            replies.0,
            vec![
                Vec::new(),
                b"First reply.".to_vec(),
                b"Second reply.".to_vec()
            ]
        );
        assert!(matches!(
            report.observations.last().unwrap().kind,
            conduit_core::ObservationKind::PlanTerminal {
                disposition: conduit_core::TerminalDisposition::Completed
            }
        ));
    }
}
