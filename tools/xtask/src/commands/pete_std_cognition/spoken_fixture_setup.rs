//! Prepare the exact dependencies of the local recorded speech proof.
use super::*;

pub(super) fn exercise(execute: bool, recognize: bool, stream_pcm: bool, split: bool) {
    #[cfg(not(feature = "pete-playback-fixture"))]
    assert!(!execute);

    use conduit_std_host::hosted_audio::{AlsaPlaybackObservation, HostedPlaybackSelection};
    use conduit_std_host::hosted_local_model::OllamaDiscovery;
    use conduit_std_host::native_model_backing::ryan_provider::RyanBodyProvider;
    use serde::Deserialize;

    #[derive(Deserialize)]
    struct Assets {
        checkpoint: PathBuf,
        config: PathBuf,
        pronunciation_library: PathBuf,
        runtime_library: String,
    }

    let assets: Assets = serde_json::from_slice(
        &std::fs::read(std::env::var_os("CONDUIT_RYAN_PROOF_ASSETS").unwrap()).unwrap(),
    )
    .unwrap();
    let seed =
        conduit_chat::episode_history_checkpoint::upgrade(&conduit_chat::initial_episode_memory())
            .unwrap();
    let standing = split && std::env::var_os("PETE_STANDING_CAPTURE_DISCOVERY").is_some();
    let plot = if recognize {
        checked_whisper_fixture(&seed, stream_pcm, standing)
    } else {
        checked_spoken_plot(&seed, execute)
    }
    .unwrap();
    let model = OllamaDiscovery::discover_at("http://127.0.0.1:11434", "gemma3:latest").unwrap();
    assert_eq!(
        model.model_content_identity,
        "a2af6cc3eb7fa8be8504abaf9b04e88f17a119ec3f04a3addf55f92841195f5a"
    );
    let model = model
        .initialize(6144, vec![conduit_ai::LocalModelKindProfile::GenerateFlow])
        .unwrap();
    let config = StdHostConfig {
        host_id: "host/pete-spoken-plan-fixture".into(),
        boot_id: "boot/pete-spoken-plan-fixture".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    };
    let frame = if recognize {
        whisper_reply_fixture::frame_back()
    } else {
        HostedFrameBack::new(
            conduit_pete::pete_cognition_inputs_offer(),
            conduit_pete::MAXIMUM_PETE_COGNITION_FRAME_BYTES as u32,
            conduit_chat::MAXIMUM_EPISODE_EXPERIENCE_BYTES as u32,
            conduit_pete::prepare_pete_experience_input_bytes,
        )
        .unwrap()
    };
    let mut host = StdHost::new_with_local_model_frame_and_episode_history(
        config,
        if recognize {
            StdHostComposition::minimal().with_text()
        } else {
            StdHostComposition::minimal()
        },
        Box::new(model),
        frame,
        &seed,
    )
    .unwrap();
    if recognize {
        whisper_reply_fixture::attach_recognizer(&mut host);
    }
    let speaker = HostedPlaybackSelection::from_observation(
        AlsaPlaybackObservation {
            card_index: 0,
            card_id: "FIXTURE".into(),
            card_name: "Planning fixture".into(),
            device: 0,
            device_name: "No device opened".into(),
            base_identity: "fixture-base".into(),
        },
        host.advertisement().boot_id.clone(),
        host.advertisement().offer_generation,
    );
    #[cfg(feature = "pete-playback-fixture")]
    let speaker = if execute {
        HostedPlaybackSelection::deterministic_fixture(
            host.advertisement().boot_id.clone(),
            host.advertisement().offer_generation,
        )
    } else {
        speaker
    };
    if !split {
        host.attach_selected_playback(speaker.clone()).unwrap();
    }
    let prepare_ryan = RyanBodyProvider::prepare_local;
    #[cfg(feature = "pete-playback-fixture")]
    let prepare_ryan = if execute {
        RyanBodyProvider::prepare_local_reply_events_fixture
    } else {
        prepare_ryan
    };
    let ryan = prepare_ryan(
        host.advertisement(),
        std::env::var_os("CONDUIT_RYAN_PROOF_WORKER")
            .unwrap()
            .into(),
        assets.pronunciation_library,
        std::fs::read(assets.config).unwrap(),
        &assets.checkpoint,
        assets.runtime_library,
        "grant/pete-fixture/ryan",
        None,
        8,
    )
    .unwrap();
    host.attach_ryan_body_voice(ryan).unwrap();
    if execute {
        prepare_expressions(&mut host, &plot).unwrap();
    } else {
        prepare_cadenced(&mut host, &plot).unwrap();
    }
    let advertisement = host.advertisement();
    let voice = host.selected_ryan_body_grant().unwrap();
    if split {
        #[cfg(feature = "pete-playback-fixture")]
        split_speech_fixture::verify(&plot, &mut host, voice);
        return;
    }
    let reply_playback = recognize || execute;
    let playback = if reply_playback {
        host.reply_playback_authority_grant("grant/pete-fixture/speaker")
    } else {
        host.continuous_playback_authority_grant("grant/pete-fixture/speaker")
    }
    .unwrap();
    assert!(plan_with_mode(advertisement, &plot, true, !execute, &[], Some(&speaker)).is_err());
    let plan = plan_with_mode(
        advertisement,
        &plot,
        true,
        !execute,
        &[voice, playback],
        Some(&speaker),
    )
    .unwrap();
    for implementation in [
        if execute {
            conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION
        } else {
            conduit_std_offers::RYAN_STREAM_IMPLEMENTATION
        },
        if reply_playback {
            conduit_std_offers::AUDIO_PLAY_PCM_REPLY_IMPLEMENTATION
        } else {
            conduit_std_offers::AUDIO_CONTINUOUS_PLAY_ALSA_IMPLEMENTATION
        },
    ] {
        let gear = plan
            .placements
            .iter()
            .find(|gear| gear.implementation_id.as_str() == implementation)
            .unwrap();
        assert!(!gear.resources.is_empty());
        assert!(!gear.authority.is_empty());
    }
    #[cfg(feature = "pete-playback-fixture")]
    if execute {
        if stream_pcm {
            spoken_execution_fixture::execute_pcm_stream(&mut host, &plot, &plan);
        } else if recognize {
            spoken_execution_fixture::execute_whisper_clips(&mut host, &plot, &plan);
        } else {
            spoken_execution_fixture::execute(&mut host, &plot, &plan);
        }
        return;
    }
    println!(
        "fixture Plan {} contains {} placements; no Play started",
        plan.plan_id.as_str(),
        plan.placements.len()
    );
}
