use super::*;
use conduit_audio::{AudioRenderDemand, PcmChannelLayout, PcmFrameHeader};
use conduit_composite::{
    KernelCompositeSignStorage, KernelCompositeStatus, KernelCompositeTerminal,
};
use conduit_kernel::{
    scheduler::{RemoteIngressOutcome, StepBack, StepInputBytes, StepIo, StepOutcome},
    PortId, ValueRef,
};
use conduit_plot::*;
use conduit_semantic_catalog::{
    DspBlockControl, DspPcmBlockRefusal, PreparedDspFrameProgram, PreparedDspPcmBlock,
};
use std::time::{Duration, Instant};

fn prepare() -> (
    common_source_recurrence::Fixture,
    StructuredInfoType,
    PreparedDspFrameProgram,
    Vec<u8>,
) {
    let package = conduit_semantic_catalog::prepare_dsp_source_package().unwrap();
    let stage = package
        .checked
        .native_types
        .iter()
        .find(|ty| ty.name == "SharedExcitationStage")
        .unwrap();
    let seed = expand_canonical_plot_for_authoring(
        &package.checked,
        "periodic-instrument-start",
        &package.profiles,
    )
    .unwrap();
    let ConfigurationValue::Text(program) = &seed.expanded.gears[0].configuration[0].value else {
        panic!("checked instrument initializer");
    };
    let program = PortableExpressionProgram::from_canonical_hex(program).unwrap();
    let StructuredInfoTypeShape::Record { fields, .. } = program.input_type.shape() else {
        panic!("typed instrument request");
    };
    let request = StructuredInfoValue::record(
        program.input_type.clone(),
        fields
            .iter()
            .map(|field| {
                let sample = match field.name() {
                    "frequency_hz" => 440_i32,
                    "feedback1_q14" => 4096,
                    "feedback2_q14" => -2048,
                    "word" => 31,
                    name => panic!("instrument startup field {name}"),
                };
                StructuredFieldValue::new(
                    field.name(),
                    StructuredInfoValue::leaf(
                        field.value_type().clone(),
                        sample.to_le_bytes().to_vec(),
                    )
                    .unwrap(),
                )
                .unwrap()
            })
            .collect(),
    )
    .unwrap();
    let encoded = program
        .evaluate(&request.canonical_bytes().unwrap())
        .unwrap();
    let parent = expand_canonical_plot_for_authoring(
        &package.checked,
        "periodic-instrument-pcm",
        &package.profiles,
    )
    .unwrap();
    assert_eq!(
        parent.expanded.activations[0]
            .initial_accumulator_bytes
            .as_deref(),
        Some(encoded.as_slice())
    );
    let fixture = common_source_recurrence::prepare_expanded(
        conduit_std_host::StdHost::new().advertisement(),
        &package.checked,
        &package.profiles,
        parent,
        "instrument-frame-step",
        stage.value_type.clone(),
    );
    assert_eq!(
        fixture.plan.source_document_id,
        package.checked.source_document_id
    );
    let command = &package
        .checked
        .native_types
        .iter()
        .find(|ty| ty.name == "PeriodicInstrumentFrameControl")
        .unwrap()
        .value_type;
    (
        fixture,
        command.clone(),
        PreparedDspFrameProgram::prepare(&package).unwrap(),
        encoded,
    )
}

fn control(ty: &StructuredInfoType, feedback: Option<[i32; 2]>) -> Vec<u8> {
    let StructuredInfoTypeShape::Variant { cases, .. } = ty.shape() else {
        panic!("typed instrument control");
    };
    let tag = if feedback.is_some() {
        "feedback"
    } else {
        "keep"
    };
    let payload_type = cases
        .iter()
        .find(|case| case.tag() == tag)
        .unwrap()
        .payload_type();
    let payload = if let Some([first, second]) = feedback {
        let StructuredInfoTypeShape::Record { fields, .. } = payload_type.shape() else {
            panic!("checked filter coefficient record");
        };
        StructuredInfoValue::record(
            payload_type.clone(),
            fields
                .iter()
                .map(|field| {
                    let number = match field.name() {
                        "feedback1_q14" => first,
                        "feedback2_q14" => second,
                        name => panic!("unexpected filter coefficient {name}"),
                    };
                    StructuredFieldValue::new(
                        field.name(),
                        StructuredInfoValue::leaf(
                            field.value_type().clone(),
                            number.to_le_bytes().to_vec(),
                        )
                        .unwrap(),
                    )
                    .unwrap()
                })
                .collect(),
        )
        .unwrap()
    } else {
        StructuredInfoValue::leaf(payload_type.clone(), vec![]).unwrap()
    };
    StructuredInfoValue::variant(ty.clone(), tag, payload)
        .unwrap()
        .canonical_bytes()
        .unwrap()
}

#[test]
fn packaged_instrument_renders_pcm_in_one_sealed_play() {
    let (fixture, command, mut renderer, initial) = prepare();
    let mut host = kernel::boundary::prepare(
        fixture.plan,
        &fixture.front,
        &fixture.registry,
        KernelCompositeSignStorage {
            additional_local_items: 2048,
            additional_remote_items: 256,
        },
    );
    let input = &fixture.front.inputs()[0];
    let output = &fixture.front.outputs()[0];
    let controls = [None, Some([-4096, 1024]), Some([8192, 4096])].map(|update| ValuePayload {
        value_kind: input.value_kind.clone(),
        encoded: control(&command, update),
    });
    let mut captured = ValuePayload {
        value_kind: output.value_kind.clone(),
        encoded: Vec::with_capacity(541),
    };
    let mut blocks = [(); 3].map(|()| Vec::with_capacity(541));
    let start = Instant::now();
    let ((steps, first_output), allocation) = kernel::allocation_probe::observe(|| {
        host.start().unwrap();
        let mut first_output = Duration::ZERO;
        let mut steps = 0;
        let (mut accepted, mut emitted) = (0, 0);
        let (mut closed, mut complete) = (false, false);
        for _ in 0..16000 {
            steps += 1;
            if accepted < 34 {
                if let RemoteIngressOutcome::Accepted { sequence } = host
                    .admit_input(
                        &input.port_id,
                        accepted,
                        &controls[match accepted {
                            12 => 1,
                            30 => 2,
                            _ => 0,
                        }],
                    )
                    .unwrap()
                {
                    assert_eq!(sequence, accepted);
                    accepted += 1;
                }
            } else if !closed {
                host.close_input(&input.port_id).unwrap();
                closed = true;
            }
            let status = host.step().unwrap();
            if let Some(sequence) = host.output_into(&output.port_id, &mut captured).unwrap() {
                if emitted == 0 {
                    first_output = start.elapsed();
                }
                assert_eq!(sequence, emitted as u64);
                blocks[emitted].extend_from_slice(&captured.encoded);
                host.complete_output(&output.port_id, sequence).unwrap();
                emitted += 1;
            }
            if status == KernelCompositeStatus::Complete {
                complete = true;
                break;
            }
        }
        assert!(complete && closed);
        assert_eq!(emitted, 3);
        assert_eq!(
            host.output_terminal_into(&output.port_id, &mut captured)
                .unwrap(),
            Some(KernelCompositeTerminal::Normal)
        );
        (steps, first_output)
    });
    let play_elapsed = start.elapsed();
    eprintln!(
        "offline instrument: 34 frames, 3 blocks, {steps} outer steps, first output in \
         {first_output:?}, complete in {play_elapsed:?} ({:.0} frames/s)",
        34.0 / play_elapsed.as_secs_f64()
    );
    assert_eq!((allocation.allocations, allocation.reallocations), (0, 0));
    let mut cursor = 0;
    let mut samples = Vec::new();
    for (bytes, count) in blocks.iter().zip([16, 16, 2]) {
        let (header, pcm) = PcmFrameHeader::decode_frame(bytes).unwrap();
        assert_eq!(header.sample_rate_hz(), 48000);
        assert_eq!(header.frame_count(), count);
        assert_eq!(header.start_frame(), cursor);
        cursor += u64::from(count);
        let (frames, remainder) = pcm.as_chunks::<2>();
        assert!(remainder.is_empty());
        samples.extend(frames.iter().copied().map(i16::from_le_bytes));
    }
    assert_eq!(samples.len(), 34);
    // Independent wide arithmetic keeps filter history at frames 12 and 30.
    assert_eq!(
        samples,
        [
            0, 1, 7, 18, 33, 52, 76, 136, 147, 152, 165, 180, 134, 217, 146, 177, 172, 184, 187,
            270, 180, 211, 203, 211, 210, 298, 193, 226, 211, 216, 414, 513, 693, 720
        ]
    );

    let updates = [
        DspBlockControl {
            offset: 12,
            encoded: &controls[1].encoded,
        },
        DspBlockControl {
            offset: 30,
            encoded: &controls[2].encoded,
        },
    ];
    let mut rendered = [0_i16; 34];
    let (result, allocation) = kernel::allocation_probe::observe(|| {
        renderer.render_controlled_block(&initial, &updates, &mut rendered)
    });
    let final_state = result.unwrap().to_vec();
    assert_eq!((allocation.allocations, allocation.reallocations), (0, 0));
    assert_eq!(rendered.as_slice(), samples.as_slice());

    let mut partitioned = [0_i16; 34];
    let (first, second) = partitioned.split_at_mut(16);
    let carried = renderer
        .render_controlled_block(&initial, &updates[..1], first)
        .unwrap()
        .to_vec();
    let second_update = DspBlockControl {
        offset: 14,
        ..updates[1]
    };
    assert_eq!(
        renderer
            .render_controlled_block(&carried, &[second_update], second)
            .unwrap(),
        final_state
    );
    assert_eq!(partitioned, rendered);
    for invalid in [[updates[0], updates[0]], [updates[1], updates[0]]] {
        assert_eq!(
            renderer.render_controlled_block(&initial, &invalid, &mut partitioned),
            Err(PortableExpressionEvaluationRefusal::InvalidInput)
        );
    }
    assert_eq!(
        renderer.render_controlled_block(
            &initial,
            &[DspBlockControl {
                offset: 34,
                ..updates[1]
            }],
            &mut partitioned
        ),
        Err(PortableExpressionEvaluationRefusal::InvalidInput)
    );
    assert_eq!(partitioned, rendered);
    let stereo_blocks = blocks.map(|mono| {
        let (mut header, samples) = PcmFrameHeader::decode_frame(&mono).unwrap();
        header.layout = PcmChannelLayout::StereoLeftRight;
        header.payload_bytes *= 2;
        let mut stereo = header.encode().to_vec();
        for sample in samples.as_chunks::<2>().0 {
            stereo.extend_from_slice(sample);
            stereo.extend_from_slice(sample);
        }
        stereo
    });
    let mut transaction = PreparedDspPcmBlock::prepare(
        renderer,
        &initial,
        1,
        0,
        34,
        PcmChannelLayout::StereoLeftRight,
    )
    .unwrap();
    let (_, allocation) = kernel::allocation_probe::observe(|| {
        for invalid in [
            AudioRenderDemand::new(2, 0, 16, 0).unwrap(),
            AudioRenderDemand::new(1, 0, 16, 1).unwrap(),
            AudioRenderDemand::new(1, 0, 257, 0).unwrap(),
        ] {
            assert_eq!(
                transaction.stage(invalid, &updates[..1]),
                Err(DspPcmBlockRefusal::WrongInterval)
            );
        }
        assert!(!transaction.commit());

        let first = AudioRenderDemand::new(1, 0, 16, 0).unwrap();
        assert_eq!(
            transaction.stage(first, &updates[..1]).unwrap(),
            stereo_blocks[0]
        );
        assert_eq!(
            transaction.stage(first, &[]),
            Err(DspPcmBlockRefusal::Pending)
        );
        assert_eq!(transaction.pending_pcm(), Some(stereo_blocks[0].as_slice()));
        transaction.discard();
        assert!(transaction.pending_pcm().is_none());
        assert_eq!(
            transaction.stage(first, &updates[..1]).unwrap(),
            stereo_blocks[0]
        );
        assert!(transaction.commit());
        assert_eq!(
            transaction.stage(first, &[]),
            Err(DspPcmBlockRefusal::WrongInterval)
        );

        let second = AudioRenderDemand::new(1, 16, 16, 1).unwrap();
        assert_eq!(
            transaction.stage(second, &[second_update]).unwrap(),
            stereo_blocks[1]
        );
        assert!(transaction.commit());
        let excessive = AudioRenderDemand::new(1, 32, 3, 2).unwrap();
        assert_eq!(
            transaction.stage(excessive, &[]),
            Err(DspPcmBlockRefusal::BudgetExhausted)
        );

        let tail = AudioRenderDemand::new(1, 32, 2, 2).unwrap().encode();
        let mut back =
            conduit_std_host::flow_activation::PreparedDspDemandBack::new(transaction, 2).unwrap();
        let frame = |capacity| {
            let reference = ValueRef {
                slot: 0,
                generation: 1,
                byte_len: tail.len() as u32,
            };
            (
                StepIo::test_frame([Some(reference)], [false], [capacity], None, 8),
                StepInputBytes::test_frame([Some(tail.as_slice())], None),
            )
        };
        for capacity in [None, Some(1)] {
            let (mut io, inputs) = frame(capacity);
            assert_eq!(back.step(&mut io, &inputs), StepOutcome::Await);
            assert!(!io.test_consumed(PortId(0)));
            assert!(<_ as StepBack<1>>::prepared_output(&back, PortId(0)).is_none());
        }
        for _ in 0..2 {
            let (mut io, inputs) = frame(Some(stereo_blocks[2].len() as u32));
            assert_eq!(back.step(&mut io, &inputs), StepOutcome::Progress);
            assert!(io.test_consumed(PortId(0)));
            assert_eq!(
                <_ as StepBack<1>>::prepared_output(&back, PortId(0)),
                Some(stereo_blocks[2].as_slice())
            );
        }
        <_ as StepBack<1>>::cancel(&mut back);
        assert!(<_ as StepBack<1>>::prepared_output(&back, PortId(0)).is_none());
        let (mut io, inputs) = frame(Some(stereo_blocks[2].len() as u32));
        assert_eq!(back.step(&mut io, &inputs), StepOutcome::Complete);
    });
    assert_eq!((allocation.allocations, allocation.reallocations), (0, 0));
}
