//! Checked Body containment for the two standing speech fixture fragments.
use conduit_body::{
    Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, BodyWorkset, PreparedBodyFragment, ResidentPlot,
};
use conduit_core::{HostAdvertisement, Plan};
use conduit_plan_lowering::lowering::{
    lower_prepared_body_fragment, prepared_body_fragment_lowering_bytes, LoweringError,
};

pub(super) fn verify(plan: &Plan, hosts: &[HostAdvertisement; 2]) {
    let resident = ResidentPlot::new(
        plan.source_document_id.clone(),
        plan.checked_plot_id.clone(),
    );
    let body = Body::born_with_plots(
        BodyWorkset::from_plots([resident.clone()]).unwrap(),
        1,
        "sign/pete-fixture/born".into(),
    )
    .unwrap();
    let (_, wake) = body.wake(1, "sign/pete-fixture/wake".into()).unwrap();
    let enclosure = BodyPlan::seal(
        &wake,
        vec![BodyPlotPlan {
            plot: resident,
            plan: plan.clone(),
        }],
    )
    .unwrap();
    let play = BodyPlayIdentity::bind(&enclosure, 1);
    let (_, other_wake) = body.wake(2, "sign/pete-fixture/other-wake".into()).unwrap();
    let mut fragment_ids = Vec::with_capacity(2);
    for current in hosts {
        assert!(
            PreparedBodyFragment::prepare_for_host(&other_wake, &enclosure, &play, current)
                .is_err()
        );
        let mut stale = current.clone();
        stale.boot_id = "boot/pete-fixture/stale".into();
        assert!(PreparedBodyFragment::prepare_for_host(&wake, &enclosure, &play, &stale).is_err());
        stale.boot_id = current.boot_id.clone();
        stale.offer_generation.0 += 1;
        assert!(PreparedBodyFragment::prepare_for_host(&wake, &enclosure, &play, &stale).is_err());
        let scope =
            PreparedBodyFragment::prepare_for_host(&wake, &enclosure, &play, current).unwrap();
        assert_eq!(scope.body_fragment_count(), 2);
        assert_eq!(scope.local_fragments().count(), 1);
        assert_eq!(scope.play(), &play);
        let fragment = scope.fragment();
        assert_eq!(
            fragment
                .connections
                .iter()
                .filter(|cord| cord.selected_line.is_some())
                .count(),
            2
        );
        fragment_ids.push(fragment.fragment_id.clone());
        let layout = match prepared_body_fragment_lowering_bytes(scope) {
            Ok(bytes) => {
                assert!(matches!(
                    lower_prepared_body_fragment(scope, bytes - 1),
                    Err(LoweringError::CapacityOverflow)
                ));
                let lowered = lower_prepared_body_fragment(scope, bytes).unwrap();
                assert_eq!(lowered.identity.plan_id, plan.plan_id);
                assert_eq!(lowered.identity.fragment_id, fragment.fragment_id);
                assert_eq!(lowered.remote_endpoints.len(), 2);
                format!("{bytes} owned lowering bytes")
            }
            Err(LoweringError::UnsupportedOwnedLayout) => {
                let plot = scope.plot_plan();
                let typed_fore = fragment
                    .fore_ports
                    .iter()
                    .filter(|fore| {
                        fore.value_contract
                            .as_ref()
                            .is_some_and(|contract| !contract.constraints.is_empty())
                    })
                    .count();
                let realized_fore = fragment
                    .fore_ports
                    .iter()
                    .filter(|fore| {
                        fragment.placements.iter().any(|gear| {
                            gear.placement_id == fore.placement_id
                                && !gear.realization_properties.is_empty()
                        })
                    })
                    .count();
                let transductions = fragment
                    .placements
                    .iter()
                    .filter(|gear| !gear.terminal_transductions.is_empty())
                    .count();
                let bound_resources = fragment
                    .placements
                    .iter()
                    .flat_map(|gear| gear.resources.iter().map(move |resource| (gear, resource)))
                    .filter(|(_, resource)| {
                        resource.protected.is_some() || resource.compute.is_some()
                    })
                    .map(|(gear, resource)| {
                        (
                            gear.kind_id.as_str(),
                            resource.class_id.as_str(),
                            resource.protected.is_some(),
                            resource.compute.is_some(),
                        )
                    })
                    .collect::<Vec<_>>();
                println!("Owned layout resource bindings (Gear, class, protected, compute): {bound_resources:?}");
                let bound_resources = bound_resources.len();
                format!(
                    "UnsupportedOwnedLayout (activations {}, activation preparations {}, retained states {}, shared pools {}, fusions {}, regions {}, terminal-transducing placements {transductions}, protected or compute resource bindings {bound_resources}, resource Cords {}, constrained Fores {typed_fore}, Fores on placements with realization properties {realized_fore})",
                    plot.activations.len(), plot.activation_preparations.len(), fragment.states.iter().filter(|state| state.retained.is_some()).count(),
                    fragment.shared_pools.len(), fragment.execution_fusions.len(), fragment.execution_regions.len(),
                    fragment.connections.iter().filter(|cord| cord.resource.is_some()).count(),
                )
            }
            Err(error) => panic!("unexpected Body lowering refusal: {error:?}"),
        };
        println!(
            "Body fixture Host {} Boot {} offer generation {} contains fragment {}: {layout}",
            current.host_id.as_str(),
            current.boot_id.as_str(),
            current.offer_generation.0,
            fragment.fragment_id.as_str(),
        );
    }
    assert_ne!(fragment_ids[0], fragment_ids[1]);
    println!(
        "Fixture containment Body {} Wake {} Body Plan {} Body Play {} covers both speech fragments; stale Boot, offer generation and Wake refused",
        play.body_id.as_str(), play.wake_id.as_str(), play.plan_id.as_str(), play.active_play_id.as_str(),
    );
}
