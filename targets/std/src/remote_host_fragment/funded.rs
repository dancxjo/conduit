//! Selected IMAGE funding for one checked remote fragment.
use super::*;
use crate::{kernel_preparation::ImageMemoryLease, RemoteSignRetention};
use conduit_body::PreparedBodyFragment;
use conduit_plan_lowering::lowering::{
    lower_prepared_body_fragment, prepared_body_fragment_lowering_bytes,
};

impl StdHost {
    /// Check the local driver's measured layout before publishing an owner
    /// workset. This reserves nothing and certifies no member Host or Line.
    pub fn preflight_local_cohort_driver_layout(
        &self,
        plots: &[conduit_body::BodyPlotPlan],
    ) -> Result<(), String> {
        if !self.kernel_resources.has_image_bounds() {
            return Ok(());
        }
        let local_fragments = plots
            .iter()
            .flat_map(|plot| &plot.plan.fragments)
            .filter(|fragment| fragment.host_id == self.advertisement.host_id);
        self.kernel_resources
            .preflight_image_shape(local_fragments.clone())?;
        let mut driver_bytes = 0usize;
        for fragment in local_fragments {
            let bytes = crate::installed_std::preparation::ordinary_driver_preparation_bytes(fragment)
                .map_err(|error| {
                    format!("cohort owner fragment {}: {error}", fragment.fragment_id.as_str())
                })?;
            driver_bytes = driver_bytes
                .checked_add(bytes)
                .ok_or("cohort owner driver backing overflow")?;
        }
        self.kernel_resources.preflight_image_heap(driver_bytes)
    }

    fn has_image_ryan_provider(&self) -> bool {
        #[cfg(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        ))]
        {
            self.ryan_body_voice
                .as_ref()
                .is_some_and(|voice| voice.uses_image_backing(&self.kernel_resources))
        }
        #[cfg(not(all(
            feature = "native-model-backing",
            target_os = "linux",
            target_arch = "x86_64",
            target_env = "gnu"
        )))]
        {
            false
        }
    }

    fn funded_standing_playback_bytes(&self, fragment: &PlanFragment) -> Result<usize, String> {
        let mut placements = fragment.placements.iter().filter(|placement| {
            matches!(
                placement.implementation_id.as_str(),
                conduit_std_offers::AUDIO_CONTINUOUS_PLAY_ALSA_IMPLEMENTATION
                    | conduit_std_offers::AUDIO_PLAY_PCM_REPLY_IMPLEMENTATION
                    | conduit_std_offers::AUDIO_OBSERVED_REPLY_PLAY_IMPLEMENTATION
            )
        });
        let Some(placement) = placements.next() else {
            return Ok(0);
        };
        if placements.next().is_some() {
            return Err(
                "selected IMAGE requires one standing playback placement per speaker".into(),
            );
        }
        self.kernel_resources.require_input_memory_owner(
            self._playback_memory
                .as_ref()
                .ok_or("standing playback has no selected IMAGE speaker lease")?,
        )?;
        let selected = self
            .playback
            .as_ref()
            .ok_or("standing playback has no selected speaker")?;
        let binding = selected
            .checked_provider_binding()
            .ok_or("standing playback requires a checked speaker identity")?;
        if placement.base.as_ref() != Some(&binding) {
            return Err("standing playback differs from the selected speaker Base".into());
        }
        InstalledRemoteFragment::standing_playback_preparation_bytes(selected)
    }

    /// Reserve both allocation phases against the original IMAGE before
    /// creating an owned runtime. Member collection and transport leases are
    /// separate and must remain in scope before publishing any Prepared receipt.
    pub(crate) fn prepare_funded_remote_fragment(
        &mut self,
        scope: PreparedBodyFragment<'_>,
    ) -> Result<AdmittedRemoteFragment, String> {
        self.prepare_funded_remote_fragment_inner(scope, RemoteSignRetention::default(), false)
    }

    #[cfg(all(
        test,
        feature = "native-model-backing",
        target_os = "linux",
        target_arch = "x86_64",
        target_env = "gnu"
    ))]
    pub(crate) fn prepare_funded_ryan_fixture(
        &mut self,
        scope: PreparedBodyFragment<'_>,
        retention: RemoteSignRetention,
    ) -> Result<AdmittedRemoteFragment, String> {
        self.prepare_funded_remote_fragment_inner(scope, retention, true)
    }

    fn prepare_funded_remote_fragment_inner(
        &mut self,
        scope: PreparedBodyFragment<'_>,
        retention: RemoteSignRetention,
        allow_ryan_fixture: bool,
    ) -> Result<AdmittedRemoteFragment, String> {
        let fragment = scope.fragment();
        let has_ryan = fragment.placements.iter().any(|placement| {
            matches!(
                placement.implementation_id.as_str(),
                conduit_std_offers::RYAN_STREAM_IMPLEMENTATION
                    | conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION
            )
        });
        if has_ryan && !allow_ryan_fixture && !self.has_image_ryan_provider() {
            return Err("selected IMAGE does not fund the Ryan provider session".into());
        }
        if fragment.placements.iter().any(|placement| {
            placement.implementation_id.as_str()
                == conduit_std_offers::AUDIO_PLAY_ALSA_HW_IMPLEMENTATION
        }) {
            return Err("selected IMAGE does not fund the remote audio playback session".into());
        }
        let playback_bytes = self.funded_standing_playback_bytes(fragment)?;
        let mut microphones = fragment.placements.iter().filter(|placement| {
            conduit_std_offers::is_microphone_pcm_implementation(
                placement.implementation_id.as_str(),
            )
        });
        let microphone = microphones.next();
        if microphones.next().is_some() {
            return Err("selected IMAGE requires one standing PCM placement per microphone".into());
        }
        if fragment.placements.iter().any(|placement| {
            placement.implementation_id.as_str()
                == conduit_std_offers::WHISPER_WINDOWS_IMPLEMENTATION
        }) {
            return Err("selected IMAGE does not fund the remote Whisper window provider".into());
        }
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
        if has_ryan {
            self.kernel_resources.preflight_remote_sign_retention(
                InstalledRemoteFragment::prepared_remote_sign_items(fragment, &lowered, retention)?,
            )?;
        }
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
        let runtime_lease = self.kernel_resources.fund_tick_preparation(
            runtime_bytes
                .checked_add(playback_bytes)
                .and_then(|bytes| bytes.checked_add(reservation_bytes))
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
            )?;
            if let Some(placement) = microphone {
                let adapter = self
                    .microphone
                    .as_ref()
                    .ok_or("selected IMAGE has no microphone provider")?;
                if adapter.implementation_id()
                    != conduit_std_offers::CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION
                    || placement
                        .resources
                        .as_slice()
                        .first()
                        .map(|resource| &resource.pool_id)
                        != Some(&adapter.resource_pool_id())
                {
                    return Err(
                        "standing PCM placement differs from the selected microphone".into(),
                    );
                }
                let prepared = adapter
                    .reserve_standing_pcm(
                        conduit_std_offers::MICROPHONE_PCM_BLOCK_FRAMES,
                        &self.kernel_resources,
                    )
                    .map_err(|error| error.to_string())?;
                runtime.retain_prepared_microphone(prepared);
            }
            if playback_bytes != 0 {
                runtime.prepare_playback_sessions(fragment, self.playback.as_ref())?;
            }
            runtime.prepare_pcm_conversion(fragment);
            runtime.prepare_whisper_window_worker(
                fragment,
                self.speech_recognition.as_ref(),
                Some(&self.kernel_resources),
            )?;
            #[cfg(all(
                feature = "native-model-backing",
                target_os = "linux",
                target_arch = "x86_64",
                target_env = "gnu"
            ))]
            if has_ryan {
                runtime.prepare_ryan_sessions_with(
                    fragment,
                    self.ryan_body_voice.as_ref(),
                    Some(&self.kernel_resources),
                )?;
            }
            runtime.prepare_funded_background_generation(
                self.local_model.as_deref_mut(),
                &self.kernel_resources,
                &runtime_lease,
            )?;
            Ok((play.identity, runtime))
        })();
        match prepared {
            Ok((identity, runtime)) => Ok(AdmittedRemoteFragment {
                runtime,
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
