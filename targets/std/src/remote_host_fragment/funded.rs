//! Selected IMAGE funding for one checked remote fragment.
use super::*;
use crate::{kernel_preparation::ImageMemoryLease, RemoteSignRetention};
use conduit_body::PreparedBodyFragment;
use conduit_plan_lowering::lowering::{
    lower_prepared_body_fragment, prepared_body_fragment_lowering_bytes,
};

impl StdHost {
    /// Reserve both allocation phases against the original IMAGE before
    /// creating an owned runtime. Member collection and transport leases are
    /// separate and must remain in scope before publishing any Prepared receipt.
    pub(crate) fn prepare_funded_remote_fragment(
        &mut self,
        scope: PreparedBodyFragment<'_>,
    ) -> Result<AdmittedRemoteFragment, String> {
        let fragment = scope.fragment();
        if fragment.connections.iter().any(|cord| {
            cord.admitted_lines.iter().any(|line| {
                line.contract.security != conduit_core::LineSecurity::AuthenticatedEncrypted
            })
        }) {
            return Err("selected IMAGE member fragment requires authenticated Lines".into());
        }
        self.kernel_resources.preflight_image_shape([fragment])?;
        let lowering_bytes = prepared_body_fragment_lowering_bytes(scope)
            .map_err(|e| format!("funded remote lowering layout: {e:?}"))?;
        let lowering_lease = self.kernel_resources.fund_tick_preparation(
            lowering_bytes
                .checked_add(ImageMemoryLease::owned_backing_bytes())
                .ok_or("funded remote lowering backing overflow")?,
        )?;
        let lowered = lower_prepared_body_fragment(scope, lowering_bytes)
            .map_err(|e| format!("funded remote lowering: {e:?}"))?;
        // Rehearse the compound speaker fragment with a larger, fully funded
        // observation window while keeping the delivery checks strict.
        let retention = if fragment.placements.iter().any(|gear| {
            gear.implementation_id.as_str()
                == conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION
        }) {
            RemoteSignRetention {
                event_items: 2_048,
                remote_items: 0,
            }
        } else {
            RemoteSignRetention::default()
        };
        let runtime_bytes =
            InstalledRemoteFragment::runtime_preparation_bytes(fragment, &lowered, retention)?;
        let (native_clock_bytes, native_clock) =
            if let Some(placement) = InstalledRemoteFragment::selected_native_clock(fragment)? {
                let owner = self
                    .native_source
                    .as_ref()
                    .filter(|owner| owner.matches(placement))
                    .ok_or("selected IMAGE has no matching native clock provider")?;
                let bytes = owner
                    .body_preparation_backing_bound(scope.plan(), placement)?
                    .checked_add(core::mem::size_of::<
                        crate::selected_native_source::InitializedNativeSource,
                    >())
                    .ok_or("member clock provider backing overflow")?;
                let node = lowered
                    .identity
                    .node_for_placement(&placement.placement_id)
                    .ok_or("member clock has no lowered Source node")?;
                let [call] = placement.host_calls.as_slice() else {
                    return Err("member clock Source lacks its exact Host Call".into());
                };
                (bytes, Some((node, call.maximum_input_bytes)))
            } else {
                (0, None)
            };
        let reservation_bytes = self
            .kernel_resources
            .remote_reservation_backing_bytes(fragment)?;
        // Only one issued identity survives: move it into the admitted fragment.
        let identity_bytes = 64usize
            .checked_add(fragment.plan_id.as_str().len())
            .and_then(|bytes| bytes.checked_add(fragment.host_id.as_str().len()))
            .and_then(|bytes| bytes.checked_add(fragment.boot_id.as_str().len()))
            .ok_or("funded remote identity backing overflow")?;
        let microphone_bytes = self.finite_microphone_backing_bytes(fragment)?;
        let playback_bytes =
            InstalledRemoteFragment::playback_backing_bytes(fragment, self.playback.as_ref())?;
        let speech_bytes = InstalledRemoteFragment::speech_stream_backing_bytes(
            fragment,
            self.speech_synthesis.as_ref(),
        )?;
        let artifact_bytes = InstalledRemoteFragment::spoken_artifact_backing_bytes(
            fragment,
            self.wav_artifact.as_ref(),
        )?;
        let runtime_lease = self.kernel_resources.fund_tick_preparation(
            runtime_bytes
                .checked_add(reservation_bytes)
                .and_then(|bytes| bytes.checked_add(native_clock_bytes))
                .and_then(|bytes| bytes.checked_add(microphone_bytes))
                .and_then(|bytes| bytes.checked_add(playback_bytes))
                .and_then(|bytes| bytes.checked_add(speech_bytes))
                .and_then(|bytes| bytes.checked_add(artifact_bytes))
                .and_then(|bytes| bytes.checked_add(identity_bytes))
                .and_then(|bytes| bytes.checked_add(ImageMemoryLease::owned_backing_bytes()))
                .ok_or("funded remote runtime backing overflow")?,
        )?;
        let reservation = self.kernel_resources.reserve_funded_remote_fragment(
            &self.advertisement,
            fragment,
            &lowered,
            &runtime_lease,
        )?;
        let prepared = (|| {
            let play = self.issue_kernel_play(fragment)?;
            let mut runtime = InstalledRemoteFragment::prepare_lowered_with_native_clock(
                fragment,
                lowered,
                play.identity().play_sequence,
                retention,
                match self.speech_recognition.as_ref() {
                    Some(recognizer) => Some(recognizer.discovery()),
                    None if fragment.placements.iter().any(|placement| {
                        matches!(
                            placement.implementation_id.as_str(),
                            conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION
                                | conduit_std_offers::WHISPER_CLIPS_IMPLEMENTATION
                        )
                    }) =>
                    {
                        return Err("selected IMAGE recognition provider missing".into());
                    }
                    None => None,
                },
                native_clock,
            )?;
            runtime.attach_member_playback(fragment, self.playback.as_ref())?;
            runtime.prepare_speech_streams(fragment, self.speech_synthesis.as_ref())?;
            runtime.prepare_spoken_artifacts(
                fragment,
                play.identity(),
                self.wav_artifact.as_ref(),
            )?;
            let finite_microphone =
                self.prepare_remote_finite_microphone(fragment, play.identity())?;
            Ok((play.identity, runtime, finite_microphone))
        })();
        match prepared {
            Ok((identity, runtime, finite_microphone)) => Ok(AdmittedRemoteFragment {
                runtime,
                finite_microphone,
                reservation: Some(reservation),
                identity,
                offer_generation: self.advertisement.offer_generation,
                body_time: None,
                clock_quality: None,
                last_clock_sample: None,
                funded_clock: None,
                _image_memory: Some([lowering_lease, runtime_lease]),
            }),
            Err(error) => {
                self.kernel_resources.release(reservation)?;
                Err(error)
            }
        }
    }
}
