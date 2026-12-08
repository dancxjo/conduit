//! Checked one-Play fixture with a bounded recorded-capture clock.
use conduit_core::{kind_id, port_id, Kind};
use conduit_plot::{KindSignature, ProfileCatalog, StartupCatalog};

const SITUATE_CLIP_KIND: &str = "fixture/pete-situate-committed-clip";

pub(super) fn install(
    startup: &mut StartupCatalog,
    profile: &mut ProfileCatalog,
) -> Result<(), String> {
    conduit_tongues::install_speech_recognition_catalog(startup, profile)?;
    startup.insert_value_kind_alias("PcmClip", kind_id(conduit_audio::AUDIO_PCM_CLIP_INFO_ID))?;
    startup.insert(KindSignature {
        kind: SITUATE_CLIP_KIND.into(),
        startup_parameters: Vec::new(),
    })?;
    profile
        .insert_kind(contract())
        .map_err(|error| error.to_string())
}

fn contract() -> Kind {
    let mut kind = conduit_pete::pete_cognition_inputs_contract();
    kind.kind_id = kind_id(SITUATE_CLIP_KIND);
    kind.kind_contract_revision = "conduit.fixture/pete-situate-committed-clip@1".into();
    kind.inputs[0].port_id = port_id("turn");
    kind.inputs[0].value_kind = conduit_tongues::CommittedClipTurn::semantic_type()
        .unwrap()
        .profile()
        .unwrap()
        .value_kind()
        .clone();
    kind
}

#[test]
fn one_play_checked_plot_connects_whisper_turn_to_ryan() {
    let seed =
        conduit_chat::episode_history_checkpoint::upgrade(&conduit_chat::initial_episode_memory())
            .unwrap();
    let plot = super::checked_whisper_reply_fixture(&seed)
        .unwrap()
        .expanded;
    let kinds = [
        conduit_tongues::SPEECH_RECOGNIZE_COMMITTED_CLIPS_KIND,
        SITUATE_CLIP_KIND,
        "experience/integrate-episode",
        "body/episode-history-retrieval-window",
        "body/episode-history-retrieval-context",
        "llm/generate-flow",
        "body/episode-retain-closing",
    ];
    let gear_ids: Vec<_> = kinds
        .into_iter()
        .map(|kind| {
            let mut matching = plot
                .gears
                .iter()
                .filter(|gear| gear.kind_id.as_str() == kind);
            let gear = matching.next().unwrap_or_else(|| panic!("missing {kind}"));
            assert!(matching.next().is_none(), "duplicate {kind}");
            &gear.gear_id
        })
        .collect();
    for (from, to) in [(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 6)] {
        assert!(
            plot.connections.iter().any(|cord| {
                &cord.source_gear_id == gear_ids[from] && &cord.sink_gear_id == gear_ids[to]
            }),
            "missing Cord from {} to {}",
            kinds[from],
            kinds[to]
        );
    }
    for kind in [
        "speech/commit-reply-events",
        "speech/synthesize-reply-events",
        "audio/play-pcm-replies",
    ] {
        assert!(
            plot.gears.iter().any(|gear| gear.kind_id.as_str() == kind),
            "missing {kind}"
        );
    }
}

pub(super) fn frame_back() -> conduit_std_host::HostedFrameBack {
    let offer = conduit_core::BackOfferBuilder::new(
        contract(),
        conduit_core::Back {
            capability_id: "fixture/pete-situate-committed-clip".into(),
            execution_profile_id: "fixture/pete-situate-committed-clip@1".into(),
            implementation_id: "fixture/pete-situate-committed-clip@1".into(),
            artifact_id: "fixture/pete-situate-committed-clip@1".into(),
            host_calls: vec![],
            resource_requirements: vec![],
            authority_requirements: vec![],
        },
    )
    .build();
    conduit_std_host::HostedFrameBack::new(
        offer,
        conduit_tongues::MAXIMUM_COMMITTED_CLIP_TURN_BYTES,
        conduit_chat::MAXIMUM_EPISODE_EXPERIENCE_BYTES as u32,
        situate_clip,
    )
    .unwrap()
}

static STANDING_CLOCK: std::sync::OnceLock<u64> = std::sync::OnceLock::new();

#[cfg(feature = "pete-playback-fixture")]
pub(super) fn set_standing_clock(clock: u64) {
    STANDING_CLOCK.set(clock).unwrap();
}

fn situate_clip(bytes: &[u8]) -> Result<Vec<u8>, u16> {
    use conduit_plot::rust_binding::NativeRustBinding;
    use conduit_time::{NativeTemporalInstant, NativeTemporalScale};
    let turn = conduit_tongues::CommittedClipTurn::decode(bytes).map_err(|_| 1u16)?;
    let at = NativeTemporalInstant::new(
        "clock/recorded-whisper-fixture".into(),
        1,
        NativeTemporalScale::Milliseconds,
        10_000,
        0,
    )
    .map_err(|_| 2u16)?;
    // The recorded fixture includes three minutes of quiet plus at most
    // thirty seconds of voiced input and endpoint padding on this clock.
    const FIXTURE_CAPTURE_RATE: u32 = 16_000;
    const FIXTURE_CAPTURE_SECONDS: u64 = 210;
    const FIXTURE_CAPTURE_FRAMES: u64 = FIXTURE_CAPTURE_RATE as u64 * FIXTURE_CAPTURE_SECONDS;
    let anchor = conduit_pete::CaptureClockAnchor::new(
        STANDING_CLOCK.get().copied().unwrap_or(7),
        FIXTURE_CAPTURE_RATE,
        0,
        FIXTURE_CAPTURE_FRAMES,
        at,
        0,
    )
    .map_err(|_| 2u16)?;
    let frame = conduit_pete::pete_frame_from_committed_clip(
        &turn,
        &anchor,
        turn.first_frame().checked_add(1).ok_or(3u16)?,
        conduit_human::ExperienceTemporalPolicy::new(5_000, 10_000).unwrap(),
        true,
    )
    .map_err(|_| 3u16)?
    .ok_or(3u16)?;
    let encoded = frame.encode().map_err(|_| 4u16)?;
    conduit_pete::prepare_pete_experience_input_bytes(&encoded)
}

pub(super) fn attach_recognizer(host: &mut conduit_std_host::StdHost) {
    use conduit_std_host::hosted_speech_recognition::{
        read_language_coverage, WhisperDiscovery, WhisperLimits,
    };
    let path = |key| std::path::PathBuf::from(std::env::var_os(key).unwrap());
    let executable = path("PETE_REAL_WHISPER_EXECUTABLE");
    let model = path("PETE_REAL_WHISPER_MODEL");
    let coverage = read_language_coverage(&path("PETE_REAL_WHISPER_COVERAGE")).unwrap();
    let adapter = WhisperDiscovery::inspect(&executable, &model)
        .unwrap()
        .declare_language_coverage(coverage)
        .unwrap()
        .initialize(WhisperLimits::clip_recognition(
            1,
            std::time::Duration::from_secs(20),
        ))
        .unwrap();
    host.attach_whisper_clip_recognizer(adapter).unwrap();
}
