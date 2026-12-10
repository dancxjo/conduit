//! Real retained startup cue through the public selected IMAGE Body entrance.
use super::*;
use crate::body_execution::{BodyRunRequest, CommittedBodyStartup};
use crate::hosted_audio::{AlsaPlaybackObservation, FakePlaybackBehavior, HostedPlaybackSelection};
use conduit_body::*;
use conduit_kernel::HostCallDisposition;
mod admission;
mod execution;
mod fixture;

#[cfg(feature = "linux-display")]
mod native;

fn standing_speaker() -> (StdHost, HostedPlaybackSelection) {
    selected_speaker(conduit_std_offers::audio_continuous_play_alsa_offer())
}

fn selected_speaker(playback: conduit_core::CapabilityOffer) -> (StdHost, HostedPlaybackSelection) {
    let (config, selected, _, _) = fixture::equipment(FakePlaybackBehavior::Success, 67108864);
    let converter = conduit_std_offers::audio_convert_pcm_flow_offer();
    let declarations = [&converter, &playback]
        .map(|offer| {
            format!(
                "  capability = {{kind: {:?}, pinned_implementation: {:?}}}\n",
                offer.kind_id.as_str(),
                offer.implementation.implementation_id.as_str(),
            )
        })
        .concat();
    let source =
        fixture::source(67108864).replace("  limits =", &format!("{declarations}  limits ="));
    let catalog = conduit_workspace_make::catalog();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &conduit_workspace_make::package_set(),
    )
    .unwrap();
    let image = super::image(&source);
    let host = StdHost::from_selected_timer_and_playback_image(
        config, &image, &catalog, &checked, &selected,
    )
    .unwrap();
    (host, selected)
}

#[test]
fn selected_speaker_image_advertises_standing_playback_and_pcm_conversion() {
    let (host, selected) = standing_speaker();
    let converter = conduit_std_offers::audio_convert_pcm_flow_offer();
    let playback = conduit_std_offers::audio_continuous_play_alsa_offer();
    for offer in [converter, playback] {
        assert!(host.advertisement().capabilities.contains(&offer));
    }
    assert!(host
        .advertisement()
        .resources
        .iter()
        .any(|pool| pool.pool_id == selected.pool_id()));
}

mod observed_reply_playback;
mod standing_playback;
