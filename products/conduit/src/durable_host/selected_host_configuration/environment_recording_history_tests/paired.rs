use super::*;

#[test]
fn paired_selection_reopens_exactly_two_originals_without_mutating_either_directory() {
    let first = Directory::new();
    let second = Directory::new();
    let first_context = [
        "host/reported",
        "boot/reported",
        "plan/reported",
        "play/reported",
    ];
    let second_context = ["host/second", "boot/second", "plan/second", "play/second"];
    let publish = |directory: &Directory, context, seed| {
        let json = original_json_for(context);
        let snapshot = directory.open();
        let writer = WriteFacts::for_host_seed(json.len(), config(), seed);
        PreparedFileSnapshot::prepare_selected(
            &snapshot,
            writer.selected(),
            &writer.reference,
            &writer.original,
            &writer.local,
        )
        .unwrap()
        .publish(&writer.authority, json.as_bytes())
        .unwrap();
        writer.reference
    };
    let a = publish(&first, first_context, 1);
    let before_first = records(&first.0);
    let b_json = original_json_for(second_context);
    let b = WriteFacts::for_host_seed(b_json.len(), config(), 9).reference;
    let source = paired_source([
        (&first.0, &a, first_context),
        (&second.0, &b, second_context),
    ]);
    let (checked, image) = checked_image(&source);
    let selected = selection(&checked, &image);
    assert!(initialize(&selected).is_err());
    assert!(records(&second.0).is_empty());
    assert_eq!(records(&first.0), before_first);
    assert_eq!(publish(&second, second_context, 9), b);
    let before_second = records(&second.0);
    let host = initialize(&selected).unwrap();
    assert!(
        host.native_source_worker_inspection()
            .unwrap()
            .idle_backing_is_reserved
    );
    assert_eq!(
        host.native_source_planning_grant()
            .unwrap()
            .host_call_contract_id
            .as_str(),
        ENVIRONMENT_RECORDING_PAIR_HISTORY_CALL
    );
    assert!(host.advertisement().capabilities.iter().any(|offer| {
        offer.implementation.implementation_id.as_str()
            == REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION
    }));
    let foreign = source.replace("boot/second", "boot/foreign");
    let (checked, image) = checked_image(&foreign);
    assert!(initialize(&selection(&checked, &image)).is_err());
    assert_eq!(records(&first.0), before_first);
    assert_eq!(records(&second.0), before_second);
}

type Original<'a> = (&'a Path, &'a BoundedResourceRef, [&'a str; 4]);

fn paired_source([first, second]: [Original<'_>; 2]) -> String {
    let selector = |slot: &str,
                    directory: &Path,
                    producer: [&str; 4],
                    reference: &BoundedResourceRef| {
        let directory = serde_json::to_string(directory).unwrap();
        let reference: String = reference
            .encode()
            .unwrap()
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        let producer = serde_json::to_string(&serde_json::json!(producer).to_string()).unwrap();
        let channels = serde_json::to_string(
            &serde_json::json!([
                [
                    format!("{slot}/source/t"),
                    "Temperature",
                    format!("{slot}/channel/t"),
                    "Temperature"
                ],
                [
                    format!("{slot}/source/h"),
                    "Humidity",
                    format!("{slot}/channel/h"),
                    "Humidity"
                ],
            ])
            .to_string(),
        )
        .unwrap();
        format!("{slot}_directory: {directory}, {slot}_reference: {reference:?}, {slot}_producer: {producer}, {slot}_channels: {channels}")
    };
    let first_select = selector("first", first.0, first.2, first.1);
    let second_select = selector("second", second.0, second.2, second.1);
    let maximum =
        conduit_dht11_observation::reported_generation::pair::maximum_canonical_bytes().unwrap();
    let workspace =
        conduit_semantic_catalog::reported_generation_pair_face_workspace_bytes().unwrap();
    format!(
        r#"host product-paired-recording-history {{
 schema = 1
 target = {{architecture: "x86_64", machine: "computer", os: "linux"}}
 base = {{kind: "timer/monotonic", implementation: "hosted/monotonic-clock@1"}}
 base = {{kind: "{ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE}", implementation: "{ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION}", initialization: {{source_pool: "history/source", memory_pool: "history/source-memory", capture_access: "operator-admitted", {first_select}, {second_select}}}}}
 base = {{kind: "{REPORTED_GENERATION_PAIR_FACE_BASE}", implementation: "{REPORTED_GENERATION_PAIR_FACE_DRIVER}", initialization: {{face_pool: "history/face", memory_pool: "history/face-memory"}}}}
 capability = {{kind: "time/every", pinned_implementation: "{TIME_EVERY_IMPLEMENTATION}"}}
 capability = {{kind: "{ENVIRONMENT_RECORDING_PAIR_HISTORY_BASE}", pinned_implementation: "{ENVIRONMENT_RECORDING_PAIR_HISTORY_IMPLEMENTATION}"}}
 capability = {{kind: "{REPORTED_GENERATION_PAIR_FACE_BASE}", pinned_implementation: "{REPORTED_GENERATION_PAIR_FACE_IMPLEMENTATION}"}}
 need = {{id: "timer/main", class: "conduit.resource/timer-slot@1", slots: 8, bytes: 512}}
 need = {{id: "history/source", class: "{ENVIRONMENT_RECORDING_HISTORY_RESOURCE}", slots: 1, bytes: {maximum}}}
 need = {{id: "history/source-memory", class: "conduit.resource/runtime-memory@1", slots: 67108864, bytes: 67108864}}
 need = {{id: "history/face", class: "conduit.resource/face-slot@1", slots: 1, bytes: 1}}
 need = {{id: "history/face-memory", class: "conduit.resource/runtime-memory@1", slots: {workspace}, bytes: {workspace}}}
 limits = {{static_memory_bytes: 16777216, heap_arena_bytes: 268435456, queue_items: 4096, buffered_bytes: 16777216, active_instances: 512, operation_slots: 256, timer_slots: 128, line_sessions: 64, evidence_items: 4096}}
}}"#
    )
}

pub(crate) fn reopen_committed_recording_pair(
    directory: &Path,
    originals: [(&BoundedResourceRef, RecordingContext<'_>); 2],
    current: StdHostConfig,
) -> (StdHost, [Vec<u8>; 2]) {
    let equipment = originals.each_ref().map(|(reference, context)| {
        (
            directory,
            *reference,
            [
                context.host.as_str(),
                context.boot.as_str(),
                context.plan.as_str(),
                context.play.as_str(),
            ],
        )
    });
    let (checked, image) = checked_image(&paired_source(equipment));
    let captured = originals.map(|(reference, _)| capture_original(directory, reference, &current));
    let host = selection(&checked, &image)
        .initialize_image(
            current,
            None,
            #[cfg(all(target_os = "linux", feature = "native-display"))]
            None,
            #[cfg(all(target_os = "linux", feature = "native-display"))]
            None,
        )
        .unwrap();
    (host, captured)
}
