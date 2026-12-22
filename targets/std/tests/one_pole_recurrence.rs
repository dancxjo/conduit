//! Feed sample commands into an initialized scan around the exact Q14 equation.
use conduit_core::*;
mod common_source_recurrence;
#[path = "common_acoustic_timed/partition_kernel.rs"]
mod kernel;

const OWNER: &str = include_str!("../../../semantics/audio/dsp/one-pole.conduit");
const RECURRENCE: &str = include_str!("fixtures/one-pole-recurrence.conduit");

fn command(ty: &StructuredInfoType, sample: i32, reset: bool, cancelled: bool) -> Vec<u8> {
    let StructuredInfoTypeShape::Variant { cases, .. } = ty.shape() else {
        panic!("filter message");
    };
    let frame = cases
        .iter()
        .find(|case| case.tag() == "frame")
        .unwrap()
        .payload_type();
    let StructuredInfoTypeShape::Record { fields, .. } = frame.shape() else {
        panic!("filter command");
    };
    let fields = fields
        .iter()
        .map(|field| {
            let bytes = match field.name() {
                "sample" => sample.to_le_bytes().to_vec(),
                "retention_q14" => 8192_i32.to_le_bytes().to_vec(),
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
    let frame = StructuredInfoValue::record(frame.clone(), fields).unwrap();
    StructuredInfoValue::variant(ty.clone(), "frame", frame)
        .unwrap()
        .canonical_bytes()
        .unwrap()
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

#[test]
fn one_pole_scan_retains_history_across_commands_and_held_outputs() {
    let (types, equation) = OWNER.split_once("plot dsp/one-pole (").unwrap();
    let equation = equation.replace("...|", "");
    let source = format!(
        "with data/pair/paired as PolePair\n{types}\n{RECURRENCE}\nplot pole/equation ({equation}"
    );
    for (initial, blocks, gap, hold) in [
        (0, &[5][..], 0, 1),
        (0, &[1, 2, 2][..], 3, 4),
        (4000, &[1, 2, 2][..], 3, 4),
    ] {
        let fixture = common_source_recurrence::prepare(
            &source,
            "PoleMessage",
            "pole/scan",
            "pole/combine",
            &format!(
                "state(samples({{low: {initial}, high: 0, history: {initial}, remaining: 8}}))"
            ),
        );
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
