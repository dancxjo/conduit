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
        let retention = RemoteSignRetention::default();
        let runtime_bytes =
            InstalledRemoteFragment::runtime_preparation_bytes(fragment, &lowered, retention)?;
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
            let mut runtime = InstalledRemoteFragment::prepare_lowered(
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
