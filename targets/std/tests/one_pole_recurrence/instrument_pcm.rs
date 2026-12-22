use super::*;
use conduit_audio::PcmFrameHeader;
use conduit_composite::{
    KernelCompositeSignStorage, KernelCompositeStatus, KernelCompositeTerminal,
};
use conduit_kernel::scheduler::RemoteIngressOutcome;
use conduit_plot::*;

fn prepare() -> common_source_recurrence::Fixture {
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
    fixture
}

#[test]
fn packaged_instrument_renders_pcm_in_one_sealed_play() {
    let fixture = prepare();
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
    let tick = ValuePayload {
        value_kind: input.value_kind.clone(),
        encoded: vec![],
    };
    let mut captured = ValuePayload {
        value_kind: output.value_kind.clone(),
        encoded: Vec::with_capacity(541),
    };
    let mut blocks = [(); 3].map(|()| Vec::with_capacity(541));
    let (_, allocation) = kernel::allocation_probe::observe(|| {
        host.start().unwrap();
        let (mut accepted, mut emitted) = (0, 0);
        let (mut closed, mut complete) = (false, false);
        for _ in 0..16000 {
            if accepted < 34 {
                if let RemoteIngressOutcome::Accepted { sequence } =
                    host.admit_input(&input.port_id, accepted, &tick).unwrap()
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
    });
    assert_eq!((allocation.allocations, allocation.reallocations), (0, 0));
    let mut cursor = 0;
    let mut samples = Vec::new();
    for (bytes, count) in blocks.iter().zip([16, 16, 2]) {
        let (header, pcm) = PcmFrameHeader::decode_frame(bytes).unwrap();
        assert_eq!(header.sample_rate_hz(), 48000);
        assert_eq!(header.frame_count(), count);
        assert_eq!(header.start_frame(), cursor);
        cursor += u64::from(count);
        samples.extend(
            pcm.chunks_exact(2)
                .map(|bytes| i16::from_le_bytes(bytes.try_into().unwrap())),
        );
    }
    assert_eq!(samples.len(), 34);
    // The 440 Hz independent frame reference includes nonzero Q14 feedback.
    assert_eq!(
        samples,
        [
            0, 1, 7, 18, 33, 52, 76, 136, 147, 152, 165, 180, 193, 265, 234, 225, 235, 246, 255,
            339, 288, 269, 276, 284, 287, 374, 312, 287, 288, 291, 290, 288, 368, 302
        ]
    );
}
