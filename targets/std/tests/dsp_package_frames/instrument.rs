//! Checked 48 kHz instrument preparation and periodic frame reference.
use super::*;

#[test]
fn periodic_instrument_uses_checked_pitch_and_nonzero_resonator_feedback() {
    let package = conduit_semantic_catalog::prepare_dsp_source_package().unwrap();
    let request = &package
        .checked
        .native_types
        .iter()
        .find(|entry| entry.name == "PeriodicInstrumentStart")
        .unwrap()
        .value_type;
    let StructuredInfoTypeShape::Record { fields, .. } = request.shape() else {
        panic!("instrument startup Info");
    };
    let make_request = |frequency_hz: i32| {
        StructuredInfoValue::record(
            request.clone(),
            fields
                .iter()
                .map(|field| {
                    let number = match field.name() {
                        "word" => 31_i32,
                        "frequency_hz" => frequency_hz,
                        "feedback1_q14" => 4096,
                        "feedback2_q14" => -2048,
                        name => panic!("unexpected instrument field {name}"),
                    };
                    StructuredFieldValue::new(
                        field.name(),
                        StructuredInfoValue::leaf(
                            field.value_type().clone(),
                            number.to_le_bytes().to_vec(),
                        )?,
                    )
                })
                .collect::<Result<Vec<_>, _>>()?,
        )
    };

    let (start_plan, start_front, _) = prepare("periodic-instrument-start");
    let (frame_plan, frame_front, _) = prepare("dsp/experimental-q14-frame");
    let stage = &package
        .checked
        .native_types
        .iter()
        .find(|entry| entry.name == "SharedExcitationStage")
        .unwrap()
        .value_type;
    let contract =
        CheckedValueContract::new(stage.profile().unwrap().value_kind().clone(), 32768, vec![])
            .unwrap();
    let pair = || PreparedValuePairFactory::new(&contract, stage, &contract, stage).unwrap();
    let mut renders = Vec::new();
    for frequency in [440, 880] {
        let input = make_request(frequency).unwrap().canonical_bytes().unwrap();
        let mut state = kernel::run(
            start_plan.clone(),
            &start_front,
            pair(),
            vec![],
            input,
            false,
        )
        .unwrap();
        let period = 48000_i64 * 256 / i64::from(frequency);
        let open = (period * 3 / 4 / 256) * 256;
        let cubic = |x: i64| {
            if x > 0 && x < 256 {
                x * x * (256 - x) / 256
            } else {
                0
            }
        };
        let mut history = [0, 0];
        let mut samples = Vec::new();
        for frame in 0..12 {
            state = kernel::run(
                frame_plan.clone(),
                &frame_front,
                pair(),
                vec![],
                state,
                false,
            )
            .unwrap();
            let output = StructuredInfoValue::from_canonical_bytes(&state).unwrap();
            let cursor = field(&payload(&output, "context"), "cursor");
            let phase = frame * 256 % period;
            let excitation = cubic(phase * 256 / open)
                - cubic(if phase < 256 {
                    0
                } else {
                    (phase - 256) * 256 / open
                });
            let filtered = ((excitation * 16384 + history[0] * 4096 - history[1] * 2048) / 16384)
                .clamp(-32767, 32767);
            let sample = (filtered * (frame * 32).min(256) / 256) as i32;
            assert_eq!(integer(&field(&cursor, "sample")), sample);
            assert_eq!(integer(&field(&cursor, "period_q8")), period as i32);
            assert_eq!(integer(&field(&cursor, "y1")), filtered as i32);
            history = [filtered, history[0]];
            samples.push(sample);
        }
        renders.push(samples);
    }
    assert_ne!(renders[0], renders[1]);
    for samples in renders {
        pcm::verify_instrument_blocks(&samples);
    }
}

#[path = "instrument/pcm.rs"]
mod pcm;
