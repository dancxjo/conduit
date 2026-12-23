//! Checked 48 kHz instrument preparation and periodic frame reference.
use super::*;

// Wide independent arithmetic for the exact 160-frame specimen, including
// its release and the declared silent tail.
fn reference_block(period: i64, samples: &mut [(i16, i32)]) {
    let open = (period * 3 / 4 / 256) * 256;
    let cubic = |x: i64| {
        if x > 0 && x < 256 {
            x * x * (256 - x) / 256
        } else {
            0
        }
    };
    let mut history = [0, 0];
    for (frame, (sample, filtered_output)) in samples.iter_mut().take(160).enumerate() {
        let frame = frame as i64;
        let phase = frame * 256 % period;
        let excitation = cubic(phase * 256 / open)
            - cubic(if phase < 256 {
                0
            } else {
                (phase - 256) * 256 / open
            });
        let filtered = ((excitation * 16384 + history[0] * 4096 - history[1] * 2048) / 16384)
            .clamp(-32767, 32767);
        let level = match frame {
            0..8 => frame * 32,
            145..160 => (160 - frame) * 16,
            _ => 256,
        };
        *sample = (filtered * level / 256) as i16;
        *filtered_output = filtered as i32;
        history = [filtered, history[0]];
    }
}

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
    let mut prepared =
        conduit_semantic_catalog::PreparedDspFrameProgram::prepare(&package).unwrap();
    assert_eq!(prepared.expanded_plot_id(), &frame_plan.expanded_plot_id);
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
        let start_state = state.clone();
        let period = 48000_i64 * 256 / i64::from(frequency);
        let mut reference = [(0_i16, 0_i32); conduit_semantic_catalog::MAXIMUM_DSP_BLOCK_FRAMES];
        reference_block(period, &mut reference);
        let mut samples = Vec::new();
        for &(sample, filtered) in &reference[..12] {
            let (result, allocation) = allocation_probe::observe(|| prepared.evaluate(&state));
            let prepared_state = result.unwrap();
            assert_eq!((allocation.allocations, allocation.reallocations), (0, 0));
            state = kernel::run(
                frame_plan.clone(),
                &frame_front,
                pair(),
                vec![],
                state,
                false,
            )
            .unwrap();
            assert_eq!(prepared_state, state);
            let output = StructuredInfoValue::from_canonical_bytes(&state).unwrap();
            let cursor = field(&payload(&output, "context"), "cursor");
            assert_eq!(integer(&field(&cursor, "sample")), i32::from(sample));
            assert_eq!(integer(&field(&cursor, "period_q8")), period as i32);
            assert_eq!(integer(&field(&cursor, "y1")), filtered);
            samples.push(i32::from(sample));
        }
        let mut block = [0_i16; 12];
        let (result, allocation) =
            allocation_probe::observe(|| prepared.render_block(&start_state, &mut block));
        assert_eq!(result.unwrap(), state);
        assert_eq!((allocation.allocations, allocation.reallocations), (0, 0));
        assert_eq!(block.map(i32::from).as_slice(), samples.as_slice());

        let mut partitioned = [0_i16; 12];
        let (first, second) = partitioned.split_at_mut(5);
        let carried = prepared.render_block(&start_state, first).unwrap().to_vec();
        assert_eq!(prepared.render_block(&carried, second).unwrap(), state);
        assert_eq!(partitioned, block);

        let mut staging = [0_i16; conduit_semantic_catalog::MAXIMUM_DSP_BLOCK_FRAMES];
        for block_frames in [128, 240, 256] {
            let demand_block = &mut staging[..block_frames];
            let start = std::time::Instant::now();
            let (result, allocation) =
                allocation_probe::observe(|| prepared.render_block(&start_state, demand_block));
            let elapsed = start.elapsed();
            result.unwrap();
            assert_eq!((allocation.allocations, allocation.reallocations), (0, 0));
            assert!(demand_block
                .iter()
                .zip(&reference)
                .all(|(actual, (expected, _))| actual == expected));
            eprintln!(
                "offline prepared DSP {frequency} Hz: {block_frames} frames in {elapsed:?} ({:.0} frames/s)",
                block_frames as f64 / elapsed.as_secs_f64(),
            );
        }
        let native_start = std::time::Instant::now();
        for _ in 0..1024 {
            reference_block(
                std::hint::black_box(period),
                std::hint::black_box(&mut reference),
            );
        }
        let native_elapsed = native_start.elapsed();
        eprintln!(
            "offline native DSP arithmetic {frequency} Hz: {:.0} active frames/s",
            (1024.0 * 160.0) / native_elapsed.as_secs_f64()
        );
        renders.push(samples);
    }
    assert_ne!(renders[0], renders[1]);
    for samples in renders {
        pcm::verify_instrument_blocks(&samples);
    }
}

#[path = "instrument/pcm.rs"]
mod pcm;
