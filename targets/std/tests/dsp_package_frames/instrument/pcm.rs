//! Send the exact hosted instrument sample Flow through bounded PCM assembly.
use super::*;
use conduit_audio::PcmFrameHeader;
use conduit_composite::{
    KernelCompositeSignStorage, KernelCompositeStatus, KernelCompositeTerminal,
    KernelOperationRegistry,
};
use conduit_kernel::scheduler::RemoteIngressOutcome;
use conduit_std_host::flow_activation::Pcm16BlockFactory;
use conduit_std_host::{
    ExternalForeDelivery, ExternalForeInput, ExternalForeOutputAdapter, StdHost, TimerAdapter,
};

#[path = "../../common_acoustic_timed/boundary.rs"]
mod boundary;

const PACKING: &str = "plot instrument-pcm (
    >> frames: I32...| <= 4B
    pcm: PcmFrames...| <= 541B >>
) {
    packing: audio/block-pcm16(block-frames = 5, maximum-frames = 12, clock-id = 17)
    frames >> packing.samples
    packing.pcm >> pcm
}
";

#[derive(Default)]
struct InstalledPcm(Vec<Vec<u8>>);

impl ExternalForeOutputAdapter for InstalledPcm {
    fn deliver(&mut self, delivery: ExternalForeDelivery) -> Result<(), String> {
        if delivery.track == ConnectionTrack::Payload {
            self.0.push(delivery.bytes.to_vec());
        }
        Ok(())
    }
}

struct NoTimer;
impl TimerAdapter for NoTimer {
    fn wait(&mut self, _: std::time::Duration) {
        panic!("sample block assembly has no clock effect");
    }
}

pub(super) fn verify_instrument_blocks(samples: &[i32]) {
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_semantic_catalog::install_pcm16_packing_catalog(&mut startup, &mut profiles).unwrap();
    conduit_semantic_catalog::install_pcm16_block_catalog(&mut startup, &mut profiles).unwrap();
    let checked = check_syntax_document(&parse_syntax_document(PACKING), &startup).unwrap();
    let authored =
        expand_canonical_plot_for_authoring(&checked, "instrument-pcm", &profiles).unwrap();
    let mut host = conduit_std_host::StdHost::new().advertisement().clone();
    assert!(host
        .capabilities
        .iter()
        .any(|offer| offer == &conduit_std_offers::pcm16_block_offer()));
    host.capabilities = vec![conduit_std_offers::pcm16_block_offer()];
    let hosts = [host];
    let placements =
        conduit_planner::default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let boundaries = [
        (PortDirection::Input, "frames", 4),
        (PortDirection::Output, "pcm", 541),
    ]
    .into_iter()
    .map(|(direction, port, bytes)| {
        (
            conduit_planner::ForeBoundaryKey {
                direction,
                front_port_id: port.into(),
                track: ConnectionTrack::Payload,
            },
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: bytes,
            },
        )
    })
    .collect();
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &authored,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        conduit_planner::PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 541,
            authority_grants: &[],
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &boundaries,
    )
    .unwrap();
    assert!(verify_plan(&plan));
    assert_eq!(
        plan.source_document_id,
        authored.expanded.source_document_id
    );
    let mut registry = KernelOperationRegistry::new();
    registry.install(Pcm16BlockFactory).unwrap();

    let mut installed = StdHost::from_advertisement(hosts[0].clone()).unwrap();
    let input = samples
        .iter()
        .map(|sample| ExternalForeInput {
            front_port_id: "frames".into(),
            track: ConnectionTrack::Payload,
            bytes: sample.to_le_bytes().to_vec(),
        })
        .collect::<Vec<_>>();
    let mut installed_pcm = InstalledPcm::default();
    let report = installed
        .run_external_plot_sequence_to(
            plan.fragments[0].clone(),
            &input,
            &mut installed_pcm,
            &mut vec![],
            &mut NoTimer,
        )
        .unwrap();
    assert!(report.kernel.is_some());

    let mut play = boundary::prepare(
        plan,
        &authored.front,
        &registry,
        KernelCompositeSignStorage {
            additional_local_items: 256,
            additional_remote_items: 64,
        },
    );
    let input = &authored.front.inputs()[0];
    let output = &authored.front.outputs()[0];
    let samples_to_admit: Vec<_> = samples
        .iter()
        .map(|sample| ValuePayload {
            value_kind: input.value_kind.clone(),
            encoded: sample.to_le_bytes().to_vec(),
        })
        .collect();
    let mut captured = ValuePayload {
        value_kind: output.value_kind.clone(),
        encoded: Vec::with_capacity(541),
    };
    let mut actual = [(); 3].map(|()| Vec::with_capacity(541));
    let (_, observed) = allocation_probe::observe(|| {
        play.start().unwrap();
        let (mut accepted, mut emitted, mut held) = (0, 0, 0);
        let mut pressured = false;
        let mut closed = false;
        let mut complete = false;
        for _ in 0..256 {
            while let Some(sample) = samples_to_admit.get(accepted) {
                match play
                    .admit_input(&input.port_id, accepted as u64, sample)
                    .unwrap()
                {
                    RemoteIngressOutcome::Accepted { sequence } => {
                        assert_eq!(sequence, accepted as u64);
                        accepted += 1;
                    }
                    RemoteIngressOutcome::Full { .. } => {
                        pressured = true;
                        break;
                    }
                }
            }
            if !closed && accepted == samples.len() {
                play.close_input(&input.port_id).unwrap();
                closed = true;
            }
            let status = play.step().unwrap();
            if let Some(sequence) = play.output_into(&output.port_id, &mut captured).unwrap() {
                assert_eq!(sequence, emitted as u64);
                if held == 0 {
                    actual[emitted].extend_from_slice(&captured.encoded);
                } else {
                    assert_eq!(actual[emitted], captured.encoded);
                }
                held += 1;
                if held == 3 {
                    play.complete_output(&output.port_id, sequence).unwrap();
                    emitted += 1;
                    held = 0;
                }
            }
            if status == KernelCompositeStatus::Complete {
                complete = true;
                break;
            }
        }
        assert!(pressured && closed && complete);
        assert_eq!(emitted, actual.len());
        assert_eq!(
            play.output_terminal_into(&output.port_id, &mut captured)
                .unwrap(),
            Some(KernelCompositeTerminal::Normal)
        );
    });
    assert_eq!((observed.allocations, observed.reallocations), (0, 0));
    assert_eq!(installed_pcm.0, actual);
    let mut start = 0;
    for (encoded, count) in actual.iter().zip([5, 5, 2]) {
        let (header, payload) = PcmFrameHeader::decode_frame(encoded).unwrap();
        assert_eq!(header.sample_rate_hz(), 48000);
        assert_eq!(header.clock_id(), 17);
        assert_eq!(header.start_frame(), start as u64);
        assert_eq!(header.frame_count() as usize, count);
        assert!(!header.discontinuity());
        let expected: Vec<_> = samples[start..start + count]
            .iter()
            .flat_map(|&sample| i16::try_from(sample).unwrap().to_le_bytes())
            .collect();
        assert_eq!(payload, expected);
        start += count;
    }
    assert_eq!(start, samples.len());
}
