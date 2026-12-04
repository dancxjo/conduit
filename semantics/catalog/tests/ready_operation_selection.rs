#![cfg(feature = "kernel-step")]
//! Canonical Plan selection evidence still requires actual initialized custody.
use conduit_core as c;
use conduit_semantic_catalog::{
    prepare_selected_operations, ReadyBacks, ReadyOperation, SoftwareRefusal,
};
fn compact(gear: &c::PlannedGear) -> c::PlannedGear {
    let mut frame = gear.clone();
    frame.semantic_contract = c::KindSemanticContract {
        configuration: vec![],
        laws: vec![],
    };
    frame
}
fn fixture() -> (c::PlanFragment, ReadyBacks<u8>) {
    fixture_with_changed_offer(false)
}
fn fixture_with_changed_offer(changed: bool) -> (c::PlanFragment, ReadyBacks<u8>) {
    fixture_with_changes(changed, false)
}
fn fixture_with_changes(
    changed: bool,
    changed_configuration: bool,
) -> (c::PlanFragment, ReadyBacks<u8>) {
    let kind = c::Kind {
        kind_id: "fixture/receipt".into(),
        kind_contract_revision: "fixture/receipt@1".into(),
        startup_parameters: vec![],
        shorthand: None,
        inputs: vec![],
        outputs: vec![],
        configuration: vec![],
        semantic_laws: vec![],
        limits: c::CapabilityLimits {
            max_active_instances: 1,
            max_queue_items: 1,
            max_queue_bytes: 1,
        },
    };
    let mut startup = conduit_plot::StartupCatalog::new();
    startup
        .insert(conduit_plot::KindSignature {
            kind: "fixture/receipt".into(),
            startup_parameters: vec![],
        })
        .unwrap();
    let mut catalog = conduit_plot::ProfileCatalog::new();
    catalog
        .insert(conduit_plot::KindProjection::from(&kind))
        .unwrap();
    let checked = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document("plot job {\n operation: fixture/receipt\n}\n"),
        &startup,
    )
    .unwrap();
    let source = conduit_plot::expand_canonical_plot_for_authoring(&checked, "job", &catalog)
        .unwrap()
        .expanded;
    let mut offer = c::BackOfferBuilder::new(
        kind,
        c::Back {
            capability_id: "fixture/receipt-back".into(),
            execution_profile_id: "fixture/profile@1".into(),
            implementation_id: "fixture/receipt@1".into(),
            artifact_id: "fixture/receipt-code@1".into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build();
    let host = c::HostAdvertisement {
        declared_name: None,
        protocol_version: c::PROTOCOL_VERSION,
        host_id: "host/receipt".into(),
        boot_id: "boot/receipt".into(),
        offer_generation: c::OfferGeneration(1),
        profile: "fixture/profile@1".into(),
        bases: vec![],
        resources: vec![],
        planner_capabilities: vec![],
        capabilities: vec![offer.clone()],
    };
    let placements =
        conduit_planner::default_expanded_placements(&source, std::slice::from_ref(&host)).unwrap();
    let plan = conduit_planner::plan_expanded_canonical(
        &source,
        std::slice::from_ref(&host),
        &placements,
        &[],
    )
    .unwrap();
    if changed {
        offer
            .semantic_contract
            .laws
            .push(c::KindSemanticLaw::Terminal(
                c::KindTerminalBehavior::CompletesWhenInputsClose,
            ));
    }
    let mut owner = ReadyBacks::new(
        c::PlotIdentity {
            source_document_id: source.source_document_id,
            checked_plot_id: source.checked_plot_id,
            expanded_plot_id: source.expanded_plot_id,
        },
        host.host_id.clone(),
        host.boot_id.clone(),
        vec![ReadyOperation {
            gear: source.gears[0].gear_id.clone(),
            configuration: if changed_configuration {
                vec![c::ConfigurationEntry {
                    key: "foreign".into(),
                    value: c::ConfigurationValue::U64(1),
                }]
            } else {
                vec![]
            },
            offer,
            prepared: Some(17),
        }],
    );
    owner
        .current_offers(&host.host_id, &host.boot_id, host.offer_generation)
        .unwrap();
    (plan.fragments.into_iter().next().unwrap(), owner)
}
#[test]
fn prepared_receipts_preserve_scope_and_transfer_actual_owner_only_once() {
    let (fragment, mut owner) = fixture();
    let gear = &fragment.placements[0];
    let ids = [gear.placement_id.clone()];
    let mut first = prepare_selected_operations(&fragment, &ids, 1).unwrap();
    let mut replay = prepare_selected_operations(&fragment, &ids, 1).unwrap();
    let token = first.pop().unwrap();
    assert_eq!(token.placement_id(), &gear.placement_id);
    assert_eq!(token.plan_id(), &fragment.plan_id);
    assert_eq!(token.fragment_id(), &fragment.fragment_id);
    assert_eq!(token.host_id(), &fragment.host_id);
    assert_eq!(token.boot_id(), &fragment.boot_id);
    assert_eq!(
        owner.take_prepared_facts(token.prepare_compact_gear(compact(gear)).unwrap()),
        Ok(17)
    );
    assert_eq!(
        owner.take_prepared_facts(
            replay
                .pop()
                .unwrap()
                .prepare_compact_gear(compact(gear))
                .unwrap()
        ),
        Err(SoftwareRefusal::AlreadySelected)
    );
}
#[test]
fn prepared_receipts_refuse_unsealed_duplicate_foreign_and_changed_pins() {
    let (fragment, mut owner) = fixture();
    let gear = &fragment.placements[0];
    let ids = [gear.placement_id.clone()];
    assert!(prepare_selected_operations(&fragment, &ids, 0).is_err());
    assert!(prepare_selected_operations(&fragment, &[ids[0].clone(), ids[0].clone()], 2).is_err());
    assert!(prepare_selected_operations(&fragment, &["foreign".into()], 1).is_err());
    let mut invalid = fragment.clone();
    invalid.boot_id = "foreign".into();
    assert!(prepare_selected_operations(&invalid, &ids, 1).is_err());
    for change in 0..5 {
        let token = prepare_selected_operations(&fragment, &ids, 1)
            .unwrap()
            .pop()
            .unwrap();
        let mut changed = compact(gear);
        match change {
            0 => changed.configuration.push(c::ConfigurationEntry {
                key: "foreign".into(),
                value: c::ConfigurationValue::U64(1),
            }),
            1 => changed.artifact_id = "foreign".into(),
            2 => changed.host_id = "foreign".into(),
            3 => changed.boot_id = "foreign".into(),
            _ => changed.offer_generation = c::OfferGeneration(2),
        }
        assert_ne!(
            c::planned_gear_digest(&changed),
            c::planned_gear_digest(gear)
        );
        assert!(matches!(
            token.prepare_compact_gear(changed),
            Err(SoftwareRefusal::Selection)
        ));
        owner.check_selected(&fragment, &ids[0]).unwrap();
    }
    let token = prepare_selected_operations(&fragment, &ids, 1)
        .unwrap()
        .pop()
        .unwrap();
    owner
        .current_offers(&fragment.host_id, &fragment.boot_id, c::OfferGeneration(2))
        .unwrap();
    assert_eq!(
        owner.take_prepared_facts(token.prepare_compact_gear(compact(gear)).unwrap()),
        Err(SoftwareRefusal::Selection)
    );
}

#[test]
fn compact_receipt_restores_canonical_contract_and_transfers_only_once() {
    let (fragment, mut owner) = fixture();
    let gear = &fragment.placements[0];
    assert_eq!(
        c::planned_gear_digest(gear),
        c::planned_gear_digest_with_contract(gear, &gear.semantic_contract)
    );
    let mut partial = gear.clone();
    partial.semantic_contract = c::KindSemanticContract {
        configuration: vec![],
        laws: vec![],
    };
    assert_eq!(
        c::planned_gear_digest(gear),
        c::planned_gear_digest_with_contract(&partial, &gear.semantic_contract)
    );
    let ids = [gear.placement_id.clone()];
    let token = || {
        prepare_selected_operations(&fragment, &ids, 1)
            .unwrap()
            .pop()
            .unwrap()
    };
    let prepared = token().prepare_compact_gear(compact(gear)).unwrap();
    assert_eq!(prepared.facts().gear, &gear.gear_id);
    assert_eq!(prepared.facts().configuration, gear.configuration);
    assert_eq!(owner.take_prepared_facts(prepared), Ok(17));
    assert_eq!(
        owner.take_prepared_facts(token().prepare_compact_gear(compact(gear)).unwrap()),
        Err(SoftwareRefusal::AlreadySelected)
    );
}
#[test]
fn compact_receipt_rejects_changed_factory_contract_and_preserves_owner() {
    let (fragment, mut owner) = fixture_with_changed_offer(true);
    let gear = &fragment.placements[0];
    let ids = [gear.placement_id.clone()];
    let prepared = prepare_selected_operations(&fragment, &ids, 1)
        .unwrap()
        .pop()
        .unwrap()
        .prepare_compact_gear(compact(gear))
        .unwrap();
    assert_eq!(
        owner.take_prepared_facts(prepared),
        Err(SoftwareRefusal::Selection)
    );
    // The produced contract was different, but failed selection did not consume
    // its initialized payload or withdraw the actual available offer.
    assert_eq!(
        owner
            .current_offers(
                &fragment.host_id,
                &fragment.boot_id,
                fragment.offer_generation
            )
            .unwrap()
            .iter()
            .count(),
        1
    );
}
#[test]
fn compact_receipt_rejects_nonempty_contract_and_fences_owner_epoch() {
    let (fragment, mut owner) = fixture();
    let gear = &fragment.placements[0];
    let ids = [gear.placement_id.clone()];
    let token = || {
        prepare_selected_operations(&fragment, &ids, 1)
            .unwrap()
            .pop()
            .unwrap()
    };
    let mut changed = gear.clone();
    changed
        .semantic_contract
        .laws
        .push(c::KindSemanticLaw::Terminal(
            c::KindTerminalBehavior::CompletesWhenInputsClose,
        ));
    assert!(matches!(
        token().prepare_compact_gear(changed),
        Err(SoftwareRefusal::Selection)
    ));
    let prepared = token().prepare_compact_gear(compact(gear)).unwrap();
    owner
        .current_offers(&fragment.host_id, &fragment.boot_id, c::OfferGeneration(2))
        .unwrap();
    assert_eq!(
        owner.take_prepared_facts(prepared),
        Err(SoftwareRefusal::Selection)
    );
}

#[test]
fn compact_make_frame_pins_all_remaining_fields_and_actual_factory_contract() {
    for changed_factory in [false, true] {
        let (fragment, mut owner) = fixture_with_changed_offer(changed_factory);
        let gear = &fragment.placements[0];
        let ids = [gear.placement_id.clone()];
        let token = || {
            prepare_selected_operations(&fragment, &ids, 1)
                .unwrap()
                .pop()
                .unwrap()
        };
        // Full receipt remains the source of both pins; the Make frame itself
        // cannot choose the expected semantic contract or change a selected fact.
        let mut compact = gear.clone();
        compact.semantic_contract = c::KindSemanticContract {
            configuration: vec![],
            laws: vec![],
        };
        for field in 0..5 {
            let mut changed = compact.clone();
            match field {
                0 => changed.configuration.push(c::ConfigurationEntry {
                    key: "foreign".into(),
                    value: c::ConfigurationValue::U64(1),
                }),
                1 => changed.artifact_id = "foreign".into(),
                2 => changed.boot_id = "foreign".into(),
                3 => changed.offer_generation = c::OfferGeneration(9),
                _ => changed
                    .semantic_contract
                    .laws
                    .push(c::KindSemanticLaw::Terminal(
                        c::KindTerminalBehavior::CompletesWhenInputsClose,
                    )),
            }
            assert!(matches!(
                token().prepare_compact_gear(changed),
                Err(SoftwareRefusal::Selection)
            ));
        }
        let prepared = token().prepare_compact_gear(compact).unwrap();
        assert_eq!(prepared.facts().gear, &gear.gear_id);
        if changed_factory {
            assert_eq!(
                owner.take_prepared_facts(prepared),
                Err(SoftwareRefusal::Selection)
            );
            assert_eq!(
                owner
                    .current_offers(
                        &fragment.host_id,
                        &fragment.boot_id,
                        fragment.offer_generation
                    )
                    .unwrap()
                    .iter()
                    .count(),
                1
            );
        } else {
            assert_eq!(owner.take_prepared_facts(prepared), Ok(17));
        }
    }
}

#[test]
fn detached_configuration_transfers_once_and_actual_changed_configuration_refuses() {
    for changed in [false, true] {
        let (fragment, mut owner) = fixture_with_changes(false, changed);
        let gear = &fragment.placements[0];
        let token =
            prepare_selected_operations(&fragment, core::slice::from_ref(&gear.placement_id), 1)
                .unwrap()
                .pop()
                .unwrap();
        let mut prepared = token.prepare_compact_gear(compact(gear)).unwrap();
        let configuration = prepared.take_configuration().unwrap();
        assert_eq!(configuration, gear.configuration);
        assert!(prepared.facts().configuration.is_empty());
        assert_eq!(
            prepared.take_configuration(),
            Err(SoftwareRefusal::AlreadySelected)
        );
        let outcome = owner.take_prepared_facts(prepared);
        if changed {
            assert_eq!(outcome, Err(SoftwareRefusal::Selection));
            assert_eq!(
                owner
                    .current_offers(
                        &fragment.host_id,
                        &fragment.boot_id,
                        fragment.offer_generation
                    )
                    .unwrap()
                    .iter()
                    .count(),
                1
            );
        } else {
            assert_eq!(outcome, Ok(17));
        }
    }
}
#[test]
fn operation_override_uses_identical_canonical_configuration_encoding() {
    let (fragment, _) = fixture();
    let mut gear = fragment.placements[0].clone();
    gear.configuration.push(c::ConfigurationEntry {
        key: "large-program".into(),
        value: c::ConfigurationValue::Text("a".repeat(29798)),
    });
    let original = c::planned_gear_digest(&gear);
    let configuration = core::mem::take(&mut gear.configuration);
    assert_eq!(
        original,
        c::planned_gear_digest_with_operation(&gear, &configuration, &gear.semantic_contract)
    );
    assert_ne!(
        original,
        c::planned_gear_digest_with_operation(&gear, &[], &gear.semantic_contract)
    );
}
