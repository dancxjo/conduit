//! Real synthesis through the ordinary kernel while later text is withheld.
use super::*;
use crate::{
    BodyLiveForeAdmission, BodyLiveForeQueue, ExternalForeDelivery, ExternalForeOutputAdapter,
    RunControl, RunControlRequestId,
};
use conduit_core::{ConnectionTrack, PortDirection};
use conduit_planner::{ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions};
use std::{path::PathBuf, sync::mpsc, time::Instant};

#[test]
#[ignore = "requires explicitly selected eSpeak installation and writes a WAV only"]
fn real_pcm_leaves_the_plot_before_generated_text_closes() {
    let asset = |name| PathBuf::from(std::env::var_os(name).unwrap());
    let root = asset("CONDUIT_EARLY_SPEECH_OUTPUT");
    let config = StdHostConfig {
        host_id: "host/early-speech-proof".into(),
        boot_id: "boot/early-speech-proof".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    };
    let discovery = crate::hosted_speech_synthesis::EspeakDiscovery::inspect(
        &asset("CONDUIT_EARLY_SPEECH_ESPEAK"),
        &asset("CONDUIT_EARLY_SPEECH_DATA"),
        "en-us",
        &[asset("CONDUIT_EARLY_SPEECH_ENGINE")],
    )
    .unwrap();
    let coverage = crate::hosted_language::tests::fixture_coverage(
        &discovery.provider_identity(),
        "en-us",
        "language/english",
    );
    let adapter = discovery
        .declare_language_coverage(coverage)
        .unwrap()
        .initialize(
            config.host_id.clone(),
            config.boot_id.clone(),
            config.offer_generation,
            "grant/early-voice".into(),
            Duration::from_secs(30),
        )
        .unwrap();
    let path = root.join("early-pcm.wav");
    let artifact = crate::hosted_wav_artifact::WavArtifactSelection::new(
        path.clone(),
        config.boot_id.clone(),
        config.offer_generation,
    )
    .unwrap();
    let mut host = StdHost::new_with_composition(config, StdHostComposition::minimal().with_text());
    host.attach_espeak_speech_and_wav_artifact(adapter, artifact)
        .unwrap();
    let fragment = prepare(&host);
    let control = RunControl::default();
    let queue = BodyLiveForeQueue::for_local_unseeded_flow_fragment(
        &fragment,
        "text",
        control.clone(),
        1,
        2,
    )
    .unwrap();
    assert_eq!(
        queue.submit(b"First sentence. Here is the").unwrap(),
        BodyLiveForeAdmission::Accepted { sequence: 0 }
    );
    let mut output = FirstPcm {
        queue: &queue,
        blocks: 0,
        started: Instant::now(),
    };
    let report = std::thread::scope(|scope| {
        let (done, wait) = mpsc::channel::<()>();
        let control_ref = &control;
        scope.spawn(move || {
            if wait.recv_timeout(Duration::from_secs(60)).is_err() {
                let _ = control_ref
                    .request_stop(RunControlRequestId::new("proof/early-pcm-timeout").unwrap());
            }
        });
        let result = host.run_external_plot_live_with_output_to(
            fragment,
            &queue,
            &mut output,
            &mut std::io::sink(),
            &mut NoTimer,
            &control,
            4096,
        );
        let _ = done.send(());
        result.unwrap()
    });
    let terminal = report.observations.last().map(|event| &event.kind);
    assert!(
        matches!(
            terminal,
            Some(ObservationKind::PlanTerminal {
                disposition: TerminalDisposition::Completed
            })
        ),
        "terminal={terminal:?}, observed PCM blocks={}, input={:?}",
        output.blocks,
        queue.status(),
    );
    let kernel = report.kernel.unwrap();
    let [artifact] = kernel.wav_artifacts.as_slice() else {
        panic!("one same-Play WAV")
    };
    assert!(artifact.completed);
    assert!(artifact.blocks > 0);
    assert!(output.blocks > 1);
    let wav = fs::read(path).unwrap();
    assert_eq!(wav.len(), artifact.pcm_bytes as usize + 44);
    assert!(wav[44..].iter().any(|byte| *byte != 0));
}

fn prepare(host: &StdHost) -> conduit_core::PlanFragment {
    let source = r#"plot early (
 >> text: Text...| <= 1024B
 pcm: PcmFrames...| >>
) {
 commit: speech/commit-generated-text
 voice: speech/synthesize-stream(language-request = { language: "language/english", variety: none(empty), variety_policy: language_sufficient(empty) }, maximum-output-bytes = 1323000, maximum-audio-millis = 30000, maximum-segments = 32)
 convert: audio/convert-pcm-profile(output-sample-rate-hz = 48000, output-channel-layout = "stereo-left-right", maximum-blocks = 32768, maximum-audio-millis = 30000)
 artifact: audio/play(maximum-blocks = 32768, maximum-audio-millis = 30000)
 text >> commit.generated
 commit.segments >> voice.text
 voice.audio >> convert.audio
 convert.converted >> artifact.audio
 voice.audio >> pcm
}."#;
    let mut startup = StartupCatalog::new();
    let mut profiles = ProfileCatalog::new();
    conduit_text::install_text_catalogs(&mut startup, &mut profiles).unwrap();
    conduit_tongues::install_speech_synthesis_catalog(&mut startup, &mut profiles).unwrap();
    conduit_tongues::install_speech_commit_catalog(&mut startup, &mut profiles).unwrap();
    conduit_semantic_catalog::install_sound_catalogs(&mut startup, &mut profiles).unwrap();
    let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
    let plot = expand_canonical_plot_for_authoring(&checked, "early", &profiles).unwrap();
    let hosts = [host.advertisement().clone()];
    let placements = conduit_planner::default_expanded_placements(&plot.expanded, &hosts).unwrap();
    let grants = [
        host.streaming_speech_authority_grant().unwrap(),
        host.wav_artifact_authority_grant("grant/wav").unwrap(),
    ];
    let limits = BTreeMap::from([
        (
            boundary("text", PortDirection::Input),
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: 1024,
            },
        ),
        (
            boundary("pcm", PortDirection::Output),
            ConnectionQueueLimits {
                item_capacity: 1,
                byte_capacity: 2048,
            },
        ),
    ]);
    let plan = conduit_planner::plan_expanded_authoring_with_options(
        &plot,
        &hosts,
        &placements,
        &[BaseImplementationId::from("conduit.base/local@1")],
        PlanningOptions {
            connection_bases: &BTreeMap::new(),
            line_candidates: &BTreeMap::new(),
            connection_item_capacity: 1,
            connection_byte_capacity: 2048,
            authority_grants: &grants,
            protected_resource_grants: &[],
            line_offers: &[],
        },
        &limits,
    )
    .unwrap();
    assert!(plan.fragments[0].placements.iter().any(|placement| {
        placement.implementation_id.as_str() == conduit_std_offers::ESPEAK_STREAM_IMPLEMENTATION
    }));
    plan.fragments.into_iter().next().unwrap()
}

fn boundary(port: &str, direction: PortDirection) -> ForeBoundaryKey {
    ForeBoundaryKey {
        direction,
        front_port_id: port.into(),
        track: ConnectionTrack::Payload,
    }
}

struct FirstPcm<'a> {
    queue: &'a BodyLiveForeQueue,
    blocks: usize,
    started: Instant,
}

impl ExternalForeOutputAdapter for FirstPcm<'_> {
    fn deliver(&mut self, output: ExternalForeDelivery) -> Result<(), String> {
        if output.track != ConnectionTrack::Payload {
            return Ok(());
        }
        if self.blocks == 0 {
            assert!(!self.queue.status().close_requested);
            eprintln!(
                "first PCM block before generated text closed at {:?}",
                self.started.elapsed()
            );
            assert!(!output.bytes.is_empty());
            assert_eq!(
                self.queue.submit(b" rest of the second sentence.")?,
                BodyLiveForeAdmission::Accepted { sequence: 1 }
            );
            self.queue.close()?;
        }
        assert_eq!(output.sequence, self.blocks as u64);
        self.blocks += 1;
        Ok(())
    }
}
