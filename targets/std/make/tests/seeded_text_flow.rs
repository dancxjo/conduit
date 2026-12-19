use conduit_host_hosted::HostedMakePackage;
use conduit_host_make::{
    check_host_configuration, parse_host_configuration_conduit, MakeCatalog, MakePackageSet,
};

#[test]
fn checked_host_selects_the_exact_seeded_text_flow() {
    let packages = MakePackageSet::compose(&[&HostedMakePackage]).unwrap();
    let catalog = MakeCatalog::canonical().with_packages(&packages);
    let source = r#"
host chat-feedback {
  schema = 1
  target = {architecture: "x86_64", machine: "computer", os: "linux"}
  capability = {kind: "state/seeded/text-flow", pinned_implementation: "std/kernel-seeded-text-flow@1"}
  limits = {static_memory_bytes: 16777216, heap_arena_bytes: 16777216, queue_items: 32, buffered_bytes: 8192, active_instances: 8, operation_slots: 32, timer_slots: 4, line_sessions: 4, evidence_items: 128}
}
"#;
    let checked = check_host_configuration(
        parse_host_configuration_conduit(source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let [selection] = checked.profile().capabilities.as_slice() else {
        panic!("one exact seeded Text Flow selection");
    };
    assert_eq!(selection.kind, "state/seeded/text-flow");
    assert_eq!(
        selection.contract_revision,
        "conduit.state/seeded-text-flow@1"
    );
    assert_eq!(selection.implementation, "std/kernel-seeded-text-flow@1");

    let foreign = source.replace("std/kernel-seeded-text-flow@1", "std/foreign-feedback@1");
    assert!(check_host_configuration(
        parse_host_configuration_conduit(&foreign).unwrap(),
        &catalog,
        &packages,
    )
    .is_err());
}
