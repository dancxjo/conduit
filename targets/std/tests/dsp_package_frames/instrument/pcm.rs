//! Send the exact hosted instrument samples through the ordinary packing Gear.
use super::*;
use conduit_audio::{AudioPcm16PackingInput, PcmFrameHeader};
use conduit_composite::{KernelCompositeSignStorage, KernelOperationRegistry};
use conduit_plot::rust_binding::{BoundedSequence, NativeRustBinding};
use conduit_std_host::flow_activation::Pcm16PackingFactory;

const PACKING: &str = "plot instrument-pcm (
    >> frames: AudioPcm16PackingInput...| <= 32768B
    pcm: PcmFrames...| <= 2077B >>
) {
    packing: audio/pack-pcm16(maximum-blocks = 3)
    frames >> packing.frames
    packing.pcm >> pcm
}
";

pub(super) fn verify_instrument_blocks(samples: &[i32]) {
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_semantic_catalog::install_pcm16_packing_catalog(&mut startup, &mut profiles).unwrap();
    let checked = check_syntax_document(&parse_syntax_document(PACKING), &startup).unwrap();
    let authored =
        expand_canonical_plot_for_authoring(&checked, "instrument-pcm", &profiles).unwrap();
    let mut host = conduit_std_host::StdHost::new().advertisement().clone();
    host.capabilities = vec![conduit_std_offers::pcm16_packing_offer()];
    let hosts = [host];
    let placements =
        conduit_planner::default_expanded_placements(&authored.expanded, &hosts).unwrap();
    let boundaries = [
        (PortDirection::Input, "frames", 32768),
        (PortDirection::Output, "pcm", 2077),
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
            connection_byte_capacity: 32768,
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
    registry.install(Pcm16PackingFactory).unwrap();

    let mut start = 0;
    let blocks: Vec<_> = [5, 5, 2]
        .into_iter()
        .map(|count| {
            let data = &samples[start..start + count];
            let input = AudioPcm16PackingInput::block(
                17,
                false,
                48000,
                BoundedSequence::try_from_iter(data.iter().copied().map(i128::from)).unwrap(),
                start as u64,
            )
            .unwrap()
            .encode()
            .unwrap();
            start += count;
            input
        })
        .collect();
    assert_eq!(start, samples.len());
    let actual = producer::run(
        plan,
        &authored.front,
        &registry,
        &blocks,
        &[1, 2],
        producer::Delivery {
            gap: 2,
            hold: 3,
            signs: KernelCompositeSignStorage {
                additional_local_items: 256,
                additional_remote_items: 64,
            },
        },
    );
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
