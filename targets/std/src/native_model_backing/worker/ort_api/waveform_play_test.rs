//! Opt-in downstream Play with synthetic retained generations. Synthesis
//! occurred in the sealed proof worker, outside this conversion Plan.
use crate::{
    hosted_wav_artifact::WavArtifactSelection, ExternalForeDelivery, ExternalForeInput,
    ExternalForeOutputAdapter, ExternalForeStreamConfig, RunControl, StdHost, StdHostComposition,
    StdHostConfig, TimerAdapter,
};
use conduit_audio::{PcmChannelLayout, PcmFrameHeader, PcmSampleRepresentation};
use conduit_core::{
    kind_id, port_id, BaseImplementationId, ConnectionTrack, ObservationKind, PortDirection,
    TerminalDisposition,
};
use conduit_plot::{
    check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
    ProfileCatalog, StartupCatalog,
};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::Path, time::Duration};

const SOURCE: &str = r#"plot waveform_artifact (
    >> pcm: PcmFrames...|
) {
    convert: audio/convert-pcm-profile(output-sample-rate-hz = 48000, output-channel-layout = "stereo-left-right", maximum-blocks = 4096, maximum-audio-millis = 30000)
    artifact: audio/play(maximum-blocks = 4096, maximum-audio-millis = 30000)
    pcm >> convert.audio
    convert.converted >> artifact.audio
}.
"#;

struct NoPorts;
impl ExternalForeOutputAdapter for NoPorts {
    fn deliver(&mut self, _: ExternalForeDelivery) -> Result<(), String> {
        Err("unexpected external output".into())
    }
}
impl TimerAdapter for NoPorts {
    fn wait(&mut self, _: Duration) {}
}

#[derive(Default)]
pub(super) struct Waveforms {
    blocks: Vec<ExternalForeInput>,
    frames: u64,
}

impl Waveforms {
    // Prepare outside Play. The conversion follows the Tongues worker's
    // finite mono S16 projection. Never insert silence between generations.
    pub(super) fn append(&mut self, bytes: &[u8]) {
        const BLOCK: usize = conduit_std_offers::SPEECH_FRAMES_PER_BLOCK as usize;
        assert!(!bytes.is_empty() && bytes.len().is_multiple_of(4));
        assert!(
            self.blocks.len() + bytes.len().div_ceil(BLOCK * 4)
                <= usize::from(ExternalForeStreamConfig::MAX_INPUTS)
        );
        let clock = u64::from_le_bytes(
            Sha256::digest(b"proof/committed-turn")[..8]
                .try_into()
                .unwrap(),
        );
        for chunk in bytes.chunks(BLOCK * 4) {
            let mut pcm = [0_u8; BLOCK * 2];
            for (src, dst) in chunk
                .as_chunks::<4>()
                .0
                .iter()
                .zip(pcm.as_chunks_mut::<2>().0)
            {
                let sample = f32::from_le_bytes(*src);
                assert!(sample.is_finite());
                let value = (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)).round() as i16;
                dst.copy_from_slice(&value.to_le_bytes());
            }
            let frames = (chunk.len() / 4) as u16;
            let header = PcmFrameHeader::new(
                PcmSampleRepresentation::Signed16LittleEndian,
                22_050,
                PcmChannelLayout::Mono,
                frames,
                clock,
                self.frames,
                false,
            )
            .unwrap();
            self.blocks.push(ExternalForeInput {
                front_port_id: port_id("pcm"),
                track: ConnectionTrack::Payload,
                bytes: header.encode_frame(&pcm[..chunk.len() / 2]).unwrap(),
            });
            self.frames += u64::from(frames);
        }
    }

    pub(super) fn play(self, path: &Path) {
        assert!(!path.exists());
        let fresh = StdHost::new();
        let ad = fresh.advertisement();
        let config = StdHostConfig {
            host_id: ad.host_id.clone(),
            boot_id: ad.boot_id.clone(),
            offer_generation: ad.offer_generation,
        };
        let selection =
            WavArtifactSelection::new(path, config.boot_id.clone(), config.offer_generation)
                .unwrap();
        let mut host =
            StdHost::new_with_composition(config, StdHostComposition::minimal().with_text());
        host.attach_deterministic_speech_and_wav_artifact(selection)
            .unwrap();
        let mut startup = StartupCatalog::new();
        startup
            .insert_value_kind_alias("PcmFrames", kind_id(conduit_audio::AUDIO_PCM_INFO_ID))
            .unwrap();
        let mut profiles = ProfileCatalog::new();
        conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profiles).unwrap();
        let checked = check_syntax_document(&parse_syntax_document(SOURCE), &startup).unwrap();
        let plot =
            expand_canonical_plot_for_authoring(&checked, "waveform_artifact", &profiles).unwrap();
        let hosts = [host.advertisement().clone()];
        let placements =
            conduit_planner::default_expanded_placements(&plot.expanded, &hosts).unwrap();
        let grants = [host
            .wav_artifact_authority_grant("grant/committed-waveform")
            .unwrap()];
        let boundary = BTreeMap::from([(
            conduit_planner::ForeBoundaryKey {
                direction: PortDirection::Input,
                front_port_id: port_id("pcm"),
                track: ConnectionTrack::Payload,
            },
            conduit_planner::ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: 2048,
            },
        )]);
        let plan = conduit_planner::plan_expanded_authoring_with_options(
            &plot,
            &hosts,
            &placements,
            &[BaseImplementationId::from("conduit.base/local@1")],
            conduit_planner::PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: 2048,
                authority_grants: &grants,
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &boundary,
        )
        .unwrap();
        let [fragment] = plan.fragments.as_slice() else {
            panic!("expected one local fragment")
        };
        assert_eq!(fragment.placements.len(), 2);
        let report = host
            .run_external_plot_stream_controlled_to(
                fragment.clone(),
                &self.blocks,
                &mut NoPorts,
                &mut Vec::new(),
                &mut NoPorts,
                &RunControl::default(),
                ExternalForeStreamConfig { admission_batch: 4 },
            )
            .unwrap();
        assert!(matches!(
            report.observations.last().map(|v| &v.kind),
            Some(ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            })
        ));
        let kernel = report.kernel.unwrap();
        let stream = kernel.external_fore_stream.unwrap();
        assert_eq!(usize::from(stream.accepted), self.blocks.len());
        let [wav] = kernel.wav_artifacts.as_slice() else {
            panic!("expected one WAV")
        };
        assert!(wav.completed);
        let file = std::fs::read(path).unwrap();
        assert_eq!(file.len(), 44 + wav.pcm_bytes as usize);
        assert_eq!(
            wav.pcm_sha256.as_deref(),
            Some(format!("{:x}", Sha256::digest(&file[44..])).as_str())
        );
        assert_eq!(wav.pcm_bytes, wav.frames * 4);
        assert_eq!(
            u64::from(wav.frames),
            (self.frames * 48_000).div_ceil(22_050)
        );
        assert_eq!(wav.blocks, stream.accepted);
        assert!(stream.full > 0);
        eprintln!(
            "waveform plan={} accepted={} full={} input_frames={} wav_frames={} blocks={}",
            plan.plan_id.as_str(),
            stream.accepted,
            stream.full,
            self.frames,
            wav.frames,
            wav.blocks
        );
    }
}

#[test]
fn partial_clause_blocks_share_one_clock_under_pressure() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("waveform.wav");
    let mut wave = Waveforms::default();
    for n in [503, 1013, 467] {
        let samples: Vec<_> = (0..n)
            .flat_map(|i| {
                let sample = if i % 2 == 0 { 0.25f32 } else { -0.25 };
                sample.to_le_bytes()
            })
            .collect();
        wave.append(&samples);
    }
    wave.play(&path);
    let file = std::fs::read(path).unwrap();
    assert!(file[44..].as_chunks::<4>().0.iter().all(|pair| {
        pair[..2] == pair[2..] && i16::from_le_bytes([pair[0], pair[1]]).abs() == 8192
    }));
}
