use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
use conduit_semantic_catalog::{prepare_dsp_source_package, LowPassRefusal::*, PreparedPcmLowPass};

#[path = "../../../../architecture/plot/tests/common/allocation_probe.rs"]
mod allocation_probe;
#[global_allocator]
static ALLOCATOR: allocation_probe::Allocator = allocation_probe::Allocator;

fn block(clock: u64, start: u64, reset: bool, samples: &[i16]) -> Vec<u8> {
    let mut bytes = PcmFrameHeader::new(
        PcmSampleRepresentation::Signed16LittleEndian,
        48_000,
        PcmChannelLayout::Mono,
        samples.len().try_into().unwrap(),
        clock,
        start,
        reset,
    )
    .unwrap()
    .encode()
    .to_vec();
    bytes.extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
    bytes
}

#[test]
fn checked_low_pass_commits_only_accepted_intervals() {
    let package = prepare_dsp_source_package().unwrap();
    assert!(PreparedPcmLowPass::prepare(&package, 16_384).is_err());
    let mut filter = PreparedPcmLowPass::prepare(&package, 8192).unwrap();
    let first = block(7, 100, false, &[1000, 0, -1001]);
    let expected = block(7, 100, false, &[500, 250, -375]);
    let second = block(7, 103, false, &[1, 0]);
    let tail = block(7, 103, false, &[-187, -93]);
    let bad = block(7, 103, false, &[88, i16::MIN]);
    let gap = block(7, 200, false, &[1000]);
    let reset = block(7, 200, true, &[1000]);
    let reset_expected = block(7, 200, true, &[500]);
    let wrong_clock = block(9, 103, true, &[0]);
    let (_, cost) = allocation_probe::observe(|| {
        assert_eq!(filter.stage(&first).unwrap(), expected);
        assert_eq!(filter.stage(&second), Err(Pending));
        assert_eq!(filter.pending_pcm(), Some(expected.as_slice()));
        filter.discard();
        assert_eq!(filter.stage(&first).unwrap(), expected);
        assert!(filter.commit());
        assert!(!filter.commit());
        assert_eq!(filter.stage(&gap), Err(WrongInterval));
        assert_eq!(filter.stage(&wrong_clock), Err(WrongInterval));
        assert_eq!(filter.stage(&bad), Err(InvalidSample));
        assert!(filter.pending_pcm().is_none());
        assert_eq!(filter.stage(&second).unwrap(), tail);
        assert!(filter.commit());
        assert_eq!(filter.stage(&reset).unwrap(), reset_expected);
        filter.cancel();
        assert!(!filter.commit());
        assert_eq!(filter.stage(&reset), Err(Cancelled));
    });
    assert_eq!((cost.allocations, cost.reallocations), (0, 0));
}

#[test]
fn full_mono_block_matches_wide_reference_across_a_non_aligned_split() {
    let package = prepare_dsp_source_package().unwrap();
    let samples: Vec<i16> = (0..2000)
        .map(|i| ((i * 7919) % 65535 - 32767) as i16)
        .collect();
    let mut history = 0_i64;
    let expected: Vec<i16> = samples
        .iter()
        .map(|sample| {
            history = (i64::from(*sample) * (16384 - 12345) + history * 12345) / 16384;
            history as i16
        })
        .collect();
    for cuts in [&[0, 2000][..], &[0, 137, 2000][..]] {
        let mut filter = PreparedPcmLowPass::prepare(&package, 12345).unwrap();
        for pair in cuts.windows(2) {
            let range = pair[0]..pair[1];
            let input = block(1, pair[0] as u64, false, &samples[range.clone()]);
            let output = block(1, pair[0] as u64, false, &expected[range]);
            assert_eq!(filter.stage(&input).unwrap(), output);
            assert!(filter.commit());
        }
    }
}

#[test]
fn low_pass_enforces_pcm_profile_before_advancing_history() {
    let package = prepare_dsp_source_package().unwrap();
    let mut filter = PreparedPcmLowPass::prepare(&package, 0).unwrap();
    let input = block(7, 0, false, &[16384, -32767]);
    let (mut header, payload) = PcmFrameHeader::decode_frame(&input).unwrap();
    header.sample_rate_hz = 44_100;
    let wrong_rate = [header.encode().as_slice(), payload].concat();
    for bad in [
        &wrong_rate[..],
        &input[..input.len() - 1],
        &block(7, 0, false, &[0; 2001]),
    ] {
        assert_eq!(filter.stage(bad), Err(InvalidProfile));
    }
    assert_eq!(filter.stage(&input).unwrap(), input);
    let mut slow = PreparedPcmLowPass::prepare(&package, 16_383).unwrap();
    assert_eq!(
        slow.stage(&block(7, 0, false, &[16384])).unwrap(),
        block(7, 0, false, &[1])
    );
}

#[test]
fn qualified_block_matches_the_portable_filter() {
    for weight in [0, 1, 8192, 12345, 16383] {
        let mut fast = PreparedPcmLowPass::prepare_q14_block(weight).unwrap();
        let mut portable = PreparedPcmLowPass::prepare_member(weight).unwrap();
        let samples: Vec<i16> = (0..2000)
            .map(|i| ((i * 7919) % 65535 - 32767) as i16)
            .collect();
        for input in [
            block(1, 0, false, &samples[..137]),
            block(1, 137, false, &samples[137..]),
            block(1, 9000, true, &[-32767, 32767, -1, 0, 1]),
        ] {
            let expected = portable.stage(&input).unwrap();
            let (_, cost) = allocation_probe::observe(|| {
                assert_eq!(fast.stage(&input).unwrap(), expected);
                assert_eq!(fast.stage(&input), Err(Pending));
                fast.discard();
                assert_eq!(fast.stage(&input).unwrap(), expected);
                assert!(fast.commit());
            });
            assert_eq!(cost.allocations, 0);
            assert_eq!(cost.reallocations, 0);
            assert!(portable.commit());
        }
        assert_eq!(
            fast.stage(&block(1, 9005, false, &[7, i16::MIN])),
            Err(InvalidSample)
        );
        let tail = block(1, 9005, false, &[1, 0]);
        assert_eq!(fast.stage(&tail), portable.stage(&tail));
        fast.cancel();
        assert_eq!(fast.stage(&tail), Err(Cancelled));
    }
}
