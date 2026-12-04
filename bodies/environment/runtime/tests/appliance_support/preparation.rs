//! Preparation refuses before consuming the retained software operations.
use super::*;
use conduit_environment_runtime::appliance::preparation::{prepare, PreparationRefusal};

fn assert_available(
    software: &conduit_environment_runtime::appliance::software::ReadySoftwareBacks,
    plan: &c::Plan,
) {
    let fragment = &plan.fragments[0];
    for placement in &fragment.placements {
        if ![
            conduit_time::TICK_KIND,
            conduit_pulse_capture::PULSE_READ_KIND,
        ]
        .contains(&placement.kind_id.as_str())
        {
            software
                .check_selected(fragment, &placement.placement_id)
                .unwrap();
        }
    }
}

#[test]
fn preparation_rejects_changed_source_and_unsealed_plan_without_transfer() {
    let mut source = compile(1, 0).unwrap();
    let (ready, effects) = pulse::ready(0);
    let mut software = software(&source);
    let host = appliance_support::advertisement(&source, &mut software, &ready);
    let plan = source
        .plan_local(&host, &["conduit.base/local@1".into()], &[pulse::grant()])
        .unwrap();
    source.count = 2;
    assert!(matches!(
        prepare(&source, &plan, &mut software),
        Err(PreparationRefusal::Source)
    ));
    source.count = 1;
    let original = source.expanded.connections[0].sink_port_id.clone();
    source.expanded.connections[0].sink_port_id = "foreign-port".into();
    assert!(matches!(
        prepare(&source, &plan, &mut software),
        Err(PreparationRefusal::Source)
    ));
    source.expanded.connections[0].sink_port_id = original;
    let mut forged = plan.clone();
    forged.fragments[0].boot_id = "foreign-boot".into();
    assert!(matches!(
        prepare(&source, &forged, &mut software),
        Err(PreparationRefusal::Plan)
    ));
    assert_available(&software, &plan);
    assert_eq!(effects.get(), 0);
}

#[test]
fn preparation_rejects_a_different_valid_source_plan_without_transfer() {
    let source = compile(1, 0).unwrap();
    let different = compile(2, 0).unwrap();
    let (ready, effects) = pulse::ready(0);
    let mut retained = software(&source);
    let host = appliance_support::advertisement(&source, &mut retained, &ready);
    let original = source
        .plan_local(&host, &["conduit.base/local@1".into()], &[pulse::grant()])
        .unwrap();
    let mut other_software = software(&different);
    let other_host = appliance_support::advertisement(&different, &mut other_software, &ready);
    let other = different
        .plan_local(
            &other_host,
            &["conduit.base/local@1".into()],
            &[pulse::grant()],
        )
        .unwrap();
    assert!(c::verify_plan(&other));
    assert!(matches!(
        prepare(&source, &other, &mut retained),
        Err(PreparationRefusal::Plan)
    ));
    assert_available(&retained, &original);
    assert_eq!(effects.get(), 0);
}

#[test]
fn successful_preparation_transfers_software_once_without_native_effects() {
    let source = compile(1, 0).unwrap();
    let (ready, effects) = pulse::ready(0);
    let mut software = software(&source);
    let host = appliance_support::advertisement(&source, &mut software, &ready);
    let plan = source
        .plan_local(&host, &["conduit.base/local@1".into()], &[pulse::grant()])
        .unwrap();
    let mut prepared = prepare(&source, &plan, &mut software).unwrap();
    let storage_before = (
        prepared.kernel.values().reserved_storage_bytes(),
        prepared.kernel.values().used_items(),
        prepared.kernel.values().used_bytes(),
    );
    let placements_before = prepared.lowered.nodes.len();
    for placement in &plan.fragments[0].placements {
        if ![
            conduit_time::TICK_KIND,
            conduit_pulse_capture::PULSE_READ_KIND,
        ]
        .contains(&placement.kind_id.as_str())
        {
            assert!(software
                .check_selected(&plan.fragments[0], &placement.placement_id)
                .is_err());
        }
    }
    assert!(matches!(
        prepare(&source, &plan, &mut software),
        Err(PreparationRefusal::Selection)
    ));
    assert_eq!(
        storage_before,
        (
            prepared.kernel.values().reserved_storage_bytes(),
            prepared.kernel.values().used_items(),
            prepared.kernel.values().used_bytes(),
        )
    );
    assert_eq!(prepared.lowered.nodes.len(), placements_before);
    assert_eq!(prepared.kernel.drivers().len(), N);
    assert!(prepared.kernel.step().is_ok());
    assert_eq!(effects.get(), 0);
}
