//! Checked one-Play fixture with a bounded recorded-capture clock.
use conduit_core::{kind_id, port_id, Kind};
use conduit_plot::rust_binding::NativeRustBinding;
use conduit_plot::{KindSignature, ProfileCatalog, StartupCatalog};

const SITUATE_CLIP_KIND: &str = "fixture/pete-situate-committed-clip";

pub(super) fn install(startup: &mut StartupCatalog, profile: &mut ProfileCatalog) -> Result<(), String> {
    conduit_tongues::install_speech_recognition_catalog(startup, profile)?;
    startup.insert_value_kind_alias("PcmClip", kind_id(conduit_audio::AUDIO_PCM_CLIP_INFO_ID))?;
    startup.insert(KindSignature {
        kind: SITUATE_CLIP_KIND.into(),
        startup_parameters: Vec::new(),
    })?;
    profile.insert_kind(contract()).map_err(|error| error.to_string())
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
    let seed = conduit_chat::episode_history_checkpoint::upgrade(
        &conduit_chat::initial_episode_memory(),
    )
    .unwrap();
    let plot = super::checked_whisper_reply_fixture(&seed).unwrap().expanded;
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
            let mut matching = plot.gears.iter().filter(|gear| gear.kind_id.as_str() == kind);
            let gear = matching.next().unwrap_or_else(|| panic!("missing {kind}"));
            assert!(matching.next().is_none(), "duplicate {kind}");
            &gear.gear_id
        })
        .collect();
    for (from, to) in [(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 6)] {
        assert!(plot.connections.iter().any(|cord| {
            &cord.source_gear_id == gear_ids[from] && &cord.sink_gear_id == gear_ids[to]
        }), "missing Cord from {} to {}", kinds[from], kinds[to]);
    }
    for kind in ["speech/commit-reply-events", "speech/synthesize-reply-events", "audio/continuous-play"] {
        assert!(plot.gears.iter().any(|gear| gear.kind_id.as_str() == kind), "missing {kind}");
    }
}
