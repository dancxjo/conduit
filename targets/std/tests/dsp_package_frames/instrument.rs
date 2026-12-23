//! Checked 48 kHz instrument preparation and periodic frame reference.
use super::*;

// Wide independent arithmetic for the exact 160-frame specimen, including
// its release and the declared silent tail.
fn reference_block(period: i64, samples: &mut [(i16, i32)]) {
    reference_window(period, samples, 160, 8, 16);
}

#[path = "instrument/reference.rs"]
mod reference;
use reference::reference_window;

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
        for block_frames in [32, 64, 128, 240, 256] {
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
                "offline prepared DSP {frequency} Hz: {block_frames} frames ({} active) in {elapsed:?} ({:.0} frames/s)",
                block_frames.min(160), block_frames as f64 / elapsed.as_secs_f64(),
            );
        }
        // The short note ends inside the second partition. Compare the
        // complete carried state as well as both sides of the audible join.
        let mut cycle =
            conduit_semantic_catalog::PreparedDspFrameProgram::prepare_periodic_cycle(&package)
                .unwrap();
        assert_ne!(cycle.expanded_plot_id(), prepared.expanded_plot_id());
        let mut whole = [0_i16; 240];
        let end = cycle
            .render_block(&start_state, &mut whole)
            .unwrap()
            .to_vec();
        for (index, sample) in whole.iter().enumerate() {
            assert_eq!(*sample, reference[index % 160].0);
        }
        let mut split = [0_i16; 240];
        let (prefix, suffix) = split.split_at_mut(157);
        let carried = cycle.render_block(&start_state, prefix).unwrap().to_vec();
        assert_eq!(cycle.render_block(&carried, suffix).unwrap(), end);
        assert_eq!(split, whole);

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

#[test]
#[ignore = "full offline render through cargo xtask check dsp-instrument-timing"]
fn installed_window_matches_every_stereo_frame() {
    use conduit_audio::{AudioRenderDemand, PcmFrameHeader};
    use conduit_semantic_catalog::{
        PreparedDspPcmBlock, AUDIO_RENDER_BLOCK_FRAMES, AUDIO_RENDER_CLOCK_ID,
        AUDIO_RENDER_MAXIMUM_BLOCKS, DSP_DEMAND_MAXIMUM_FRAMES,
    };
    use std::time::{Duration, Instant};

    let package = conduit_semantic_catalog::prepare_dsp_source_package().unwrap();
    let mut renderer = PreparedDspPcmBlock::prepare_installed(&package).unwrap();
    const N: usize = DSP_DEMAND_MAXIMUM_FRAMES as usize;
    assert_eq!(N, 61_440);
    let mut reference = vec![(0, 0); N];
    reference_window(48_000 * 256 / 440, &mut reference, N as i64, 384, 768);
    let mut pcm = vec![0_u8; 4 * N];
    let mut times = [Duration::ZERO; AUDIO_RENDER_MAXIMUM_BLOCKS as usize];
    let frames = AUDIO_RENDER_BLOCK_FRAMES;
    let (elapsed, allocation) = allocation_probe::observe(|| {
        let start = Instant::now();
        for (sequence, (time, output)) in times
            .iter_mut()
            .zip(pcm.chunks_exact_mut(4 * usize::from(frames)))
            .enumerate()
        {
            let now = Instant::now();
            let demand = AudioRenderDemand::new(
                AUDIO_RENDER_CLOCK_ID,
                sequence as u64 * u64::from(frames),
                frames,
                sequence as u32,
            )
            .unwrap();
            let bytes = renderer.stage(demand, &[]).unwrap();
            let (_, payload) = PcmFrameHeader::decode_frame(bytes).unwrap();
            output.copy_from_slice(payload);
            assert!(renderer.commit());
            *time = now.elapsed();
        }
        start.elapsed()
    });
    assert_eq!((allocation.allocations, allocation.reallocations), (0, 0));
    for (frame, (&actual, (expected, _))) in
        pcm.as_chunks::<4>().0.iter().zip(reference).enumerate()
    {
        let [lo, hi] = expected.to_le_bytes();
        assert_eq!(actual, [lo, hi, lo, hi], "frame {frame}");
    }
    times.sort_unstable();
    let misses = times
        .iter()
        .filter(|&&t| t > Duration::from_millis(5))
        .count();
    eprintln!("offline prepared stereo PCM: {N} frames in {elapsed:?}, {:.0} frames/s, median {:?}, max {:?}, {misses}/{} over 5 ms", N as f64 / elapsed.as_secs_f64(), times[times.len()/2], times.last().unwrap(), times.len());
}

#[test]
#[ignore = "minute of offline audio through cargo xtask check dsp-instrument-timing"]
fn continuous_periodic_windows_match_every_frame() {
    use conduit_audio::{AudioRenderDemand, PcmFrameHeader};
    use conduit_semantic_catalog::{
        DspPcmBlockRefusal, PreparedDspPcmBlock, AUDIO_RENDER_BLOCK_FRAMES, AUDIO_RENDER_CLOCK_ID,
        AUDIO_RENDER_MAXIMUM_BLOCKS, DSP_DEMAND_MAXIMUM_FRAMES,
    };
    use std::time::{Duration, Instant};

    const WINDOWS: u16 = 48;
    const N: usize = DSP_DEMAND_MAXIMUM_FRAMES as usize;
    let package = conduit_semantic_catalog::prepare_dsp_source_package().unwrap();
    let mut renderer =
        PreparedDspPcmBlock::prepare_periodic_windows(&package, WINDOWS.try_into().unwrap())
            .unwrap();
    let mut reference = vec![(0, 0); N];
    reference_window(48_000 * 256 / 440, &mut reference, N as i64, 384, 768);
    let frames = AUDIO_RENDER_BLOCK_FRAMES;
    let blocks = AUDIO_RENDER_MAXIMUM_BLOCKS as usize * usize::from(WINDOWS);
    let mut times = vec![Duration::ZERO; blocks];
    let demand = |sequence: usize| {
        AudioRenderDemand::new(
            AUDIO_RENDER_CLOCK_ID,
            sequence as u64 * u64::from(frames),
            frames,
            sequence as u32,
        )
        .unwrap()
    };
    let mut retry = [0u8; 1024];
    let (elapsed, allocation) = allocation_probe::observe(|| {
        let start = Instant::now();
        for (sequence, time) in times.iter_mut().enumerate() {
            let request = demand(sequence);
            let retry_len = if sequence == AUDIO_RENDER_MAXIMUM_BLOCKS as usize {
                let staged = renderer.stage(request, &[]).unwrap();
                let len = staged.len();
                retry[..len].copy_from_slice(staged);
                assert_eq!(
                    renderer.stage(request, &[]),
                    Err(DspPcmBlockRefusal::Pending)
                );
                renderer.discard();
                len
            } else {
                0
            };
            let now = Instant::now();
            let bytes = renderer.stage(request, &[]).unwrap();
            if retry_len > 0 {
                assert_eq!(bytes, &retry[..retry_len]);
            }
            let (_, payload) = PcmFrameHeader::decode_frame(bytes).unwrap();
            assert_eq!(payload.len(), 4 * usize::from(frames));
            for (offset, &actual) in payload.as_chunks::<4>().0.iter().enumerate() {
                let frame = request.start_frame as usize + offset;
                let [lo, hi] = reference[frame % N].0.to_le_bytes();
                assert_eq!(actual, [lo, hi, lo, hi], "frame {frame}");
            }
            assert!(renderer.commit());
            *time = now.elapsed();
        }
        assert_eq!(
            renderer.stage(demand(blocks), &[]),
            Err(DspPcmBlockRefusal::BudgetExhausted)
        );
        start.elapsed()
    });
    assert_eq!((allocation.allocations, allocation.reallocations), (0, 0));
    times.sort_unstable();
    let misses = times
        .iter()
        .filter(|&&t| t > Duration::from_millis(5))
        .count();
    let total = blocks * usize::from(frames);
    assert_eq!(total, 2_949_120);
    eprintln!("offline cycles with comparison: {total} frames in {elapsed:?}, {:.0} frames/s, median {:?}, max {:?}, {misses}/{blocks} over 5 ms", total as f64 / elapsed.as_secs_f64(), times[blocks/2], times.last().unwrap());
}
