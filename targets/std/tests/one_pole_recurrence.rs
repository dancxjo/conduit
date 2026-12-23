//! Feed sample commands into an initialized scan around the exact Q14 equation.
use conduit_core::*;
mod common_source_recurrence;
#[path = "common_acoustic_timed/partition_kernel.rs"]
mod kernel;

const OWNER: &str = include_str!("../../../semantics/audio/dsp/one-pole.conduit");
const RECURRENCE: &str = include_str!("../../../semantics/audio/dsp/one-pole-stream.conduit");

fn command(ty: &StructuredInfoType, sample: i32, reset: bool, cancelled: bool) -> Vec<u8> {
    let StructuredInfoTypeShape::Variant { cases, .. } = ty.shape() else {
        panic!("filter message");
    };
    let frame = cases
        .iter()
        .find(|case| case.tag() == "frame")
        .unwrap()
        .payload_type();
    let frame = command_record(frame, sample, 8192, reset, cancelled);
    StructuredInfoValue::variant(ty.clone(), "frame", frame)
        .unwrap()
        .canonical_bytes()
        .unwrap()
}

fn command_record(
    frame: &StructuredInfoType,
    sample: i32,
    retention_q14: i32,
    reset: bool,
    cancelled: bool,
) -> StructuredInfoValue {
    let StructuredInfoTypeShape::Record { fields, .. } = frame.shape() else {
        panic!("filter command");
    };
    let fields = fields
        .iter()
        .map(|field| {
            let bytes = match field.name() {
                "sample" => sample.to_le_bytes().to_vec(),
                "retention_q14" => retention_q14.to_le_bytes().to_vec(),
                "reset" => vec![u8::from(reset)],
                "cancelled" => vec![u8::from(cancelled)],
                _ => panic!("filter field"),
            };
            StructuredFieldValue::new(
                field.name(),
                StructuredInfoValue::leaf(field.value_type().clone(), bytes).unwrap(),
            )
            .unwrap()
        })
        .collect();
    StructuredInfoValue::record(frame.clone(), fields).unwrap()
}

fn decode(bytes: &[u8]) -> (String, Vec<i32>) {
    let message = StructuredInfoValue::from_canonical_bytes(bytes).unwrap();
    let StructuredInfoValueShape::Variant {
        tag: "state",
        payload,
    } = message.shape()
    else {
        panic!("filter state");
    };
    let StructuredInfoValueShape::Variant { tag, payload } = payload.shape() else {
        panic!("filter outcome");
    };
    let fields = if let StructuredInfoValueShape::Record(fields) = payload.shape() {
        ["low", "high", "history", "remaining"]
            .into_iter()
            .map(|name| {
                let field = fields.iter().find(|field| field.name() == name).unwrap();
                let StructuredInfoValueShape::Leaf(bytes) = field.value().shape() else {
                    panic!("filter sample");
                };
                i32::from_le_bytes(bytes.try_into().unwrap())
            })
            .collect()
    } else {
        Vec::new()
    };
    (tag.into(), fields)
}

fn filter_source() -> String {
    let (types, equation) = OWNER.split_once("plot dsp/one-pole (").unwrap();
    let equation = equation.replace("...|", "");
    format!(
        "with data/pair/paired as PolePair\n{types}\n{RECURRENCE}\nplot pole/equation ({equation}"
    )
}

#[test]
fn one_pole_scan_retains_history_across_commands_and_held_outputs() {
    let host = conduit_std_host::StdHost::new();
    let source = filter_source();
    let mut baseline = None;
    for (initial, blocks, gap, hold) in [
        (0, &[5][..], 0, 1),
        (0, &[1, 2, 2][..], 3, 4),
        (4000, &[1, 2, 2][..], 3, 4),
    ] {
        let fixture = common_source_recurrence::prepare(
            host.advertisement(),
            &source,
            "PoleMessage",
            "pole/scan",
            "pole/combine",
            &format!(
                "state(samples({{low: {initial}, high: 0, history: {initial}, remaining: 8}}))"
            ),
        );
        let [fragment] = fixture.plan.fragments.as_slice() else {
            panic!("one hosted filter fragment");
        };
        if let Some((source, plan, host, boot)) = &baseline {
            assert_eq!(&fragment.host_id, host);
            assert_eq!(&fragment.boot_id, boot);
            if initial == 0 {
                assert_eq!(&fixture.plan.source_document_id, source);
                assert_eq!(&fixture.plan.plan_id, plan);
            } else {
                assert_ne!(&fixture.plan.source_document_id, source);
                assert_ne!(&fixture.plan.plan_id, plan);
            }
        } else {
            baseline = Some((
                fixture.plan.source_document_id.clone(),
                fixture.plan.plan_id.clone(),
                fragment.host_id.clone(),
                fragment.boot_id.clone(),
            ));
        }
        let commands = [
            (12000, false, false),
            (-12000, false, false),
            (12000, true, false),
            (9000, false, true),
            (9000, false, false),
        ];
        let items = commands.map(|(value, reset, stop)| command(&fixture.ty, value, reset, stop));
        let actual = kernel::run(
            fixture.plan,
            &fixture.front,
            &fixture.registry,
            &items,
            blocks,
            kernel::Delivery {
                gap,
                hold,
                signs: conduit_composite::KernelCompositeSignStorage {
                    additional_local_items: 256,
                    additional_remote_items: 128,
                },
            },
        );
        let mut history = initial;
        for (index, bytes) in actual.iter().enumerate() {
            if index >= 3 {
                assert_eq!(decode(bytes), ("cancelled".into(), Vec::new()));
                continue;
            }
            let (sample, reset, _) = commands[index];
            let previous = if reset { 0 } else { history };
            let low = (sample + previous) / 2;
            let high = (sample - low).clamp(-32767, 32767);
            assert_eq!(
                decode(bytes),
                ("samples".into(), vec![low, high, low, 7 - index as i32])
            );
            history = low;
        }
    }
}

#[test]
fn cancelling_scan_play_invalidates_held_output() {
    use conduit_composite::{
        KernelCompositeError, KernelCompositeSignStorage, KernelCompositeStatus,
    };
    use conduit_kernel::{scheduler::RemoteIngressOutcome, KernelEventKind};

    let host = conduit_std_host::StdHost::new();
    let fixture = common_source_recurrence::prepare(
        host.advertisement(),
        &filter_source(),
        "PoleMessage",
        "pole/scan",
        "pole/combine",
        "state(samples({low: 0, high: 0, history: 0, remaining: 8}))",
    );
    let input = &fixture.front.inputs()[0];
    let output = &fixture.front.outputs()[0];
    let item = ValuePayload {
        value_kind: input.value_kind.clone(),
        encoded: command(&fixture.ty, 12000, false, false),
    };
    let mut captured = ValuePayload {
        value_kind: output.value_kind.clone(),
        encoded: Vec::with_capacity(32768),
    };
    let fragment = &fixture.plan.fragments[0];
    let expected = bind_active_play(&fragment.plan_id, &fragment.host_id, &fragment.boot_id, 0);
    let mut play = kernel::boundary::prepare(
        fixture.plan,
        &fixture.front,
        &fixture.registry,
        KernelCompositeSignStorage {
            additional_local_items: 256,
            additional_remote_items: 128,
        },
    );

    let (_, allocation) = kernel::allocation_probe::observe(|| {
        let active = play.start().unwrap();
        assert_eq!(
            active.get(&expected.host_id),
            Some(&expected.active_play_id)
        );
        for _ in 0..4 {
            assert_eq!(play.step().unwrap(), KernelCompositeStatus::Active);
            assert_eq!(
                play.output_into(&output.port_id, &mut captured).unwrap(),
                None
            );
            assert_eq!(
                play.output_terminal_into(&output.port_id, &mut captured)
                    .unwrap(),
                None
            );
        }
        assert_eq!(
            play.admit_input(&input.port_id, 0, &item).unwrap(),
            RemoteIngressOutcome::Accepted { sequence: 0 }
        );
        let held = (0..5000).find_map(|_| {
            play.step().unwrap();
            play.output_into(&output.port_id, &mut captured).unwrap()
        });
        assert_eq!(held, Some(0));
        play.cancel().unwrap();
        assert_eq!(play.step().unwrap(), KernelCompositeStatus::Cancelled);
        assert!(play.cancellation_failures().is_empty());
        assert!(matches!(
            play.admit_input(&input.port_id, 1, &item),
            Err(KernelCompositeError::InvalidLifecycle)
        ));
        assert!(matches!(
            play.complete_output(&output.port_id, 0),
            Err(KernelCompositeError::InvalidLifecycle)
        ));
        assert!(play.output_into(&output.port_id, &mut captured).is_err());
    });
    assert_eq!((allocation.allocations, allocation.reallocations), (0, 0));
    let signs = play.signs();
    assert_eq!(
        signs
            .values()
            .flatten()
            .filter(|sign| sign.kind == KernelEventKind::RunCancelled)
            .count(),
        1
    );
}

#[test]
fn instrument_filter_stream_preserves_signal_and_frame_controls_through_play() {
    let host = conduit_std_host::StdHost::new();
    let controls = [
        (12000_i32, 8192_i32, false, false),
        (-12000, 4096, false, false),
        (12000, 8192, true, false),
        (9000, 8192, false, true),
        (9000, 8192, false, false),
    ];
    for (partitions, gap, hold) in [(&[5][..], 0, 1), (&[1, 2, 2][..], 3, 4)] {
        let fixture = common_source_recurrence::prepare_plot(
            host.advertisement(),
            &filter_source(),
            "PoleMessage",
            "dsp/one-pole-stream",
            "pole/combine",
        );
        let StructuredInfoTypeShape::Variant { cases, .. } = fixture.ty.shape() else {
            panic!("filter message");
        };
        let frame = cases
            .iter()
            .find(|case| case.tag() == "frame")
            .unwrap()
            .payload_type();
        let items = controls.map(|(sample, retention, reset, stop)| {
            command_record(frame, sample, retention, reset, stop)
                .canonical_bytes()
                .unwrap()
        });
        let actual = kernel::run(
            fixture.plan,
            &fixture.front,
            &fixture.registry,
            &items,
            partitions,
            kernel::Delivery {
                gap,
                hold,
                signs: conduit_composite::KernelCompositeSignStorage {
                    additional_local_items: 512,
                    additional_remote_items: 128,
                },
            },
        );
        let mut history = 0;
        for (bytes, (sample, retention, reset, _)) in actual.iter().zip(controls).take(3) {
            let value = StructuredInfoValue::from_canonical_bytes(bytes).unwrap();
            let StructuredInfoValueShape::Variant {
                tag: "samples",
                payload,
            } = value.shape()
            else {
                panic!("filter signal");
            };
            let StructuredInfoValueShape::Record(fields) = payload.shape() else {
                panic!("low and high signal");
            };
            let previous = if reset { 0 } else { history };
            let low = ((i64::from(sample) * i64::from(16384 - retention)
                + i64::from(previous) * i64::from(retention))
                / 16384) as i32;
            let high = (sample - low).clamp(-32767, 32767);
            assert_eq!(fields.len(), 2);
            for (name, expected) in [("low", low), ("high", high)] {
                let field = fields.iter().find(|field| field.name() == name).unwrap();
                assert_eq!(
                    field.value().shape(),
                    StructuredInfoValueShape::Leaf(&expected.to_le_bytes())
                );
            }
            history = low;
        }
        for bytes in &actual[3..] {
            let value = StructuredInfoValue::from_canonical_bytes(bytes).unwrap();
            assert!(matches!(
                value.shape(),
                StructuredInfoValueShape::Variant {
                    tag: "cancelled",
                    ..
                }
            ));
        }
    }
}

#[path = "one_pole_recurrence/instrument_pcm.rs"]
mod instrument_pcm;
