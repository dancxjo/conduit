//! Retention decisions travel through the reviewed resident Plot into bounded storage.
use std::collections::BTreeMap;

use conduit_composite::{KernelCompositeHost, KernelOperationRegistry};
use conduit_core::{kind_id, port_id, ValuePayload};
use conduit_kernel::{HostCallDisposition, HostCallOutcome};
use conduit_pete::{
    encode_memory_candidate, install_pete_memory_catalog, project_memory_candidate,
    reviewed_pete_workload, BoundedAutobiography, ExperienceCandidate, ExperienceKind,
    ExperienceProvenance, MemoryKernelFactory, MemoryRefusal, MemoryStorageAdapter,
    PeteWorkloadRole, Sensitivity, MAXIMUM_MEMORY_RESULT_WIRE_BYTES,
    PETE_EXPERIENCE_CANDIDATE_KIND, PETE_MEMORY_PLOT_SOURCE, PETE_MEMORY_PROJECT_CALL,
    PETE_MEMORY_STORE_CALL, PETE_RETAINED_EXPERIENCE_KIND,
};
use conduit_planner::{
    default_expanded_placements, plan_expanded_canonical_with_options, PlanningOptions,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use conduit_std_host::flow_activation::LocalExpressionFactory;

#[test]
fn resident_memory_selects_with_conduitese_before_committing_exact_experience() {
    let revised = PETE_MEMORY_PLOT_SOURCE.replace(
        ".kind is body_biography ?",
        ".kind is body_biography || .kind is model_derived ?",
    );
    let candidate = ExperienceCandidate {
        identity: "experience/model-summary".into(),
        kind: ExperienceKind::ModelDerived,
        content: b"Bounded model-derived observation".to_vec(),
        provenance: vec![ExperienceProvenance {
            source_identity: "sign/episode/model".into(),
            event_at_millis: 100,
            recorded_at_millis: 103,
            body_identity: "body/pete".into(),
            host_identity: Some("host/provider".into()),
            boot_identity: Some("boot/provider".into()),
            plan_identity: Some("plan/conversation".into()),
            play_identity: Some("play/conversation".into()),
        }],
        sensitivity: Sensitivity::LocalPrivate,
        supersedes: None,
        explicit_remember: false,
    };
    for (source, selected) in [(PETE_MEMORY_PLOT_SOURCE, false), (&revised, true)] {
        let mut startup = StartupCatalog::new();
        let mut profile = ProfileCatalog::new();
        install_pete_memory_catalog(&mut startup, &mut profile).unwrap();
        let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
        let authored =
            expand_canonical_plot_for_authoring(&checked, "pete-memory", &profile).unwrap();
        let mut workload = reviewed_pete_workload().unwrap();
        workload
            .resident_plots
            .iter_mut()
            .find(|item| item.role == PeteWorkloadRole::AutobiographicalMemory)
            .unwrap()
            .expanded = authored.expanded.clone();
        let hosts = [super::tests::proof_host(
            &workload,
            "proof/pete-memory",
            "proof/pete-memory-boot",
            &[PeteWorkloadRole::AutobiographicalMemory],
        )];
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
                connection_byte_capacity: MAXIMUM_MEMORY_RESULT_WIRE_BYTES as u32,
                authority_grants: &[],
                protected_resource_grants: &[],
                line_offers: &[],
            },
        )
        .unwrap();
        let mut registry = KernelOperationRegistry::new();
        registry.install(MemoryKernelFactory::projection()).unwrap();
        registry.install(MemoryKernelFactory::storage()).unwrap();
        registry.install(LocalExpressionFactory).unwrap();
        let definition = super::tests::resident_composite(&authored, &plan);
        let mut execution = KernelCompositeHost::prepare(definition, &registry).unwrap();
        execution.start().unwrap();
        execution
            .admit_input(
                &port_id("candidate"),
                0,
                &ValuePayload {
                    value_kind: kind_id(PETE_EXPERIENCE_CANDIDATE_KIND),
                    encoded: encode_memory_candidate(&candidate).unwrap(),
                },
            )
            .unwrap();
        let mut memory = BoundedAutobiography::new(4).unwrap();
        let committed = run_memory(
            &mut execution,
            &mut MemoryStorageAdapter::new(&mut memory, true),
        );
        if selected {
            let published = committed.unwrap();
            assert_eq!(published.value_kind, kind_id(PETE_RETAINED_EXPERIENCE_KIND));
            let [retained] = memory.records(true).unwrap() else {
                panic!("one bounded write")
            };
            assert_eq!(retained.candidate, candidate);
        } else {
            assert_eq!(committed, Err(MemoryRefusal::NotSelected));
            assert!(memory.records(true).unwrap().is_empty());
        }
    }
}

fn run_memory(
    execution: &mut KernelCompositeHost,
    storage: &mut MemoryStorageAdapter<'_>,
) -> Result<ValuePayload, MemoryRefusal> {
    for _ in 0..64 {
        execution.step().unwrap();
        while let Some(request) = execution.next_host_request() {
            let call = execution
                .host_request_view(&request)
                .unwrap()
                .request
                .request;
            let obligation = execution.host_request_obligation(&request).unwrap().clone();
            let admitted = execution
                .admit_host_request(
                    &request,
                    &obligation.host,
                    &obligation.resources,
                    &obligation.authorities,
                )
                .unwrap();
            let bytes = execution.host_request_input(&admitted).unwrap();
            let result = match obligation.requirement.contract_id.as_str() {
                PETE_MEMORY_PROJECT_CALL => project_memory_candidate(bytes).map(Some),
                PETE_MEMORY_STORE_CALL => storage.handle(call, bytes),
                other => panic!("unexpected memory Host Call {other}"),
            };
            match result {
                Ok(Some(output)) => execution
                    .complete_host_call_bytes(&admitted, &output)
                    .unwrap(),
                Ok(None) => execution
                    .complete_host_call(
                        &admitted,
                        HostCallOutcome {
                            disposition: HostCallDisposition::Completed,
                            output: None,
                            failure: None,
                        },
                    )
                    .unwrap(),
                Err(reason) => {
                    execution.cancel().unwrap();
                    return Err(reason);
                }
            }
        }
        if let Some((_, output)) = execution.output(&port_id("retained")).unwrap() {
            return Ok(output);
        }
    }
    panic!("bounded retention execution did not settle")
}
