//! Exact selected paired IMAGE through the ordinary local Body kernel.
use super::*;

#[test]
fn paired_image_commits_both_histories_through_the_exact_selected_backs() {
    use super::super::tests::{publish_original, recording_for};
    use conduit_dht11_observation::{recording::RecordingDisposition, ObservationContract};

    let contract = ObservationContract::prepare().unwrap();
    let root = Directory::new();
    let directory = root.open();
    let first_producer = [
        "host/reported",
        "boot/reported",
        "plan/reported",
        "play/reported",
    ];
    let second_producer = ["host/second", "boot/second", "plan/second", "play/second"];
    let first = publish_original(&directory, 1, &full_json(&contract));
    let second_json = recording_for(
        &contract,
        second_producer,
        &[
            (1, 8000, RecordingDisposition::Available),
            (4, 9000, RecordingDisposition::Checksum),
        ],
    );
    let second = publish_original(&directory, 2, &second_json);
    let selector = |prefix: &str, producer: [&str; 4], reference: &BoundedResourceRef| {
        let reference = reference
            .encode()
            .unwrap()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let channels = serde_json::json!([
            [
                format!("{prefix}/source/t"),
                "Temperature",
                format!("{prefix}/channel/t"),
                "Temperature"
            ],
            [
                format!("{prefix}/source/h"),
                "Humidity",
                format!("{prefix}/channel/h"),
                "Humidity"
            ]
        ]);
        format!(
            "{prefix}_directory: {}, {prefix}_reference: {reference:?}, {prefix}_producer: {}, {prefix}_channels: {}",
            serde_json::to_string(&root.0).unwrap(),
            serde_json::to_string(&serde_json::json!(producer).to_string()).unwrap(),
            serde_json::to_string(&channels.to_string()).unwrap(),
        )
    };
    let first_config = selector("first", first_producer, &first.reference);
    let second_config = selector("second", second_producer, &second.reference);
    let maximum =
        conduit_dht11_observation::reported_generation::pair::maximum_canonical_bytes().unwrap();
    let workspace =
        conduit_semantic_catalog::reported_generation_pair_face_workspace_bytes().unwrap();
    let source = format!(
        r#"host paired-recording-source {{
 schema = 1
 target = {{architecture: "x86_64", machine: "computer", os: "linux"}}
 base = {{kind: "timer/monotonic", implementation: "hosted/monotonic-clock@1"}}
 base = {{kind: "{ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE}", implementation: "{ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION}", initialization: {{source_pool: "history/source", memory_pool: "history/memory", capture_access: "operator-admitted", {first_config}, {second_config}}}}}
 base = {{kind: "{REPORTED_GENERATION_PAIR_FACE_BASE}", implementation: "{REPORTED_GENERATION_PAIR_FACE_DRIVER}", initialization: {{face_pool: "history/face", memory_pool: "history/face-memory"}}}}
 capability = {{kind: "{REPORTED_GENERATION_PAIR_FACE_BASE}", pinned_implementation: "{REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION}"}}
 capability = {{kind: "time/every", pinned_implementation: "{TIME_EVERY_IMPLEMENTATION}"}}
 capability = {{kind: "{ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE}", pinned_implementation: "{ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION}"}}
 need = {{id: "timer/main", class: "conduit.resource/timer-slot@1", slots: 8, bytes: 512}}
 need = {{id: "history/source", class: "{ENVIRONMENT_RECORDING_HISTORY_RESOURCE}", slots: 1, bytes: {maximum}}}
 need = {{id: "history/memory", class: "conduit.resource/runtime-memory@1", slots: 67108864, bytes: 67108864}}
 need = {{id: "history/face", class: "conduit.resource/face-slot@1", slots: 1, bytes: 1}}
 need = {{id: "history/face-memory", class: "conduit.resource/runtime-memory@1", slots: {workspace}, bytes: {workspace}}}
 limits = {{static_memory_bytes: 16777216, heap_arena_bytes: 268435456, queue_items: 4096, buffered_bytes: 16777216, active_instances: 512, operation_slots: 256, timer_slots: 128, line_sessions: 64, evidence_items: 4096}}
}}"#
    );
    let (checked, image, catalog) = equipment_from(&source).unwrap();
    let config = config();
    let source_use = AuthorityGrant {
        host_call_contract_id: ENVIRONMENT_RECORDING_PAIR_HISTORY_CALL.into(),
        subject_kind: ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE.into(),
        capability_id: ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION.into(),
        ..source_grant(&config)
    };
    let open = |grant, selections| {
        // Test Root holds the actual immutable file descriptors and selected grants.
        unsafe {
            StdHost::from_selected_environment_recording_pair_history_image(
                config.clone(),
                &image,
                &catalog,
                &checked,
                grant,
                selections,
            )
        }
    };
    assert!(open(
        source_use.clone(),
        [second.capture(&directory), first.capture(&directory)]
    )
    .is_err());
    assert!(open(
        source_grant(&config),
        [first.capture(&directory), second.capture(&directory)]
    )
    .is_err());
    let mut wrong_boot = second.capture(&directory);
    let other_boot = BootId::from("boot/other");
    wrong_boot.selected.boot = &other_boot;
    assert!(open(source_use.clone(), [first.capture(&directory), wrong_boot]).is_err());
    let mut host = open(
        source_use.clone(),
        [first.capture(&directory), second.capture(&directory)],
    )
    .unwrap();
    assert_eq!(host.native_source_planning_grant(), Some(&source_use));
    assert!(
        host.native_source_worker_inspection()
            .unwrap()
            .idle_backing_is_reserved
    );
    assert!(host.advertisement().capabilities.iter().any(|offer| {
        offer.implementation.implementation_id.as_str()
            == ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION
            && offer.host_calls[0].maximum_output_bytes == maximum
    }));
    drop(directory);
    fs::remove_dir_all(&root.0).unwrap();
    let (wake, plan) = body_plan_for(
        &host,
        include_str!("../../../../../plots/environment-recording-pair-history/main.conduit"),
        "environment-recording-pair-history",
    );
    let (report, observer) = run_until_two_contributions(&mut host, &wake, &plan);
    let contribution = observer.current.unwrap();
    assert_eq!(contribution.scope().body_play(), &report.report().play);
    let fragment = contribution.fragment().clone();
    let face = conduit_face::Face::new_with_semantics(
        1,
        conduit_face::FaceBasis {
            body_id: Some(report.report().play.body_id.clone()),
            wake_id: Some(wake.wake_id.clone()),
            source_document_id: Some(plan.plots[0].plan.source_document_id.clone()),
            checked_plot_id: Some(fragment.basis.checked_plot_id),
            expanded_plot_id: Some(plan.plots[0].plan.expanded_plot_id.clone()),
            plan_id: Some(fragment.basis.plan_id),
            active_play_id: Some(fragment.basis.active_play_id),
            sign_ids: vec![],
        },
        fragment.subjects,
        fragment.relationships,
        fragment.properties,
        fragment.text,
        fragment.actions,
        fragment.disclosures,
    )
    .unwrap();
    for channel in ["first/channel/t", "first/channel/h"] {
        let series = conduit_face::PreparedQuantitySeries::prepare(&face, channel, 64).unwrap();
        assert_eq!(series.producer(), first_producer);
        assert_eq!(series.samples().len(), 64);
    }
    for channel in ["second/channel/t", "second/channel/h"] {
        let series = conduit_face::PreparedQuantitySeries::prepare(&face, channel, 64).unwrap();
        assert_eq!(series.producer(), second_producer);
        assert_eq!(series.samples()[0].boot_ms, 8000);
        assert_eq!(series.samples()[1].unavailable_reason, Some("checksum"));
    }
}
