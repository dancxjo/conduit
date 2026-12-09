//! Checked Ryan custody staged before the final IMAGE ledger binds.
use super::*;
use crate::{
    kernel_preparation::{ImageMemoryLease, StagedImageMemory},
    native_model_backing::ryan_provider::RyanBodyProvider,
};
use conduit_host_hosted::ryan_initialization::{
    CheckedRyanInitialization, RYAN_BASE_KIND, RYAN_PROVIDER_IMPLEMENTATION,
};

pub(crate) struct InitialRyan {
    pub(super) entry: BaseProviderEntry,
    pub(super) provider: RyanBodyProvider,
}

// The 63 MB checkpoint can occupy both a read buffer and a retained Arc
// during adoption. Keep conservative space for metadata and artifacts too.
const RYAN_PREPARATION_BACKING: usize = 256 * 1024 * 1024;

impl StdHost {
    pub fn from_selected_timer_and_ryan_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &conduit_host_make::CheckedHostConfiguration,
    ) -> Result<Self, String> {
        Self::from_selected_model_image(config, image, catalog, checked)
    }

    pub fn from_selected_model_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &conduit_host_make::CheckedHostConfiguration,
    ) -> Result<Self, String> {
        Self::from_selected_speech_input_image(config, image, catalog, checked, None, None)
    }
}
impl InitialRyan {
    pub(super) fn stage_if_selected(
        config: &StdHostConfig,
        image: &HostImage,
        checked: &conduit_host_make::CheckedHostConfiguration,
        memory: &StagedImageMemory<'_>,
    ) -> Result<Option<Self>, String> {
        let Some(selection) = CheckedRyanInitialization::from_configuration(checked)? else {
            return Ok(None);
        };
        let base = image
            .manifest
            .base_selections
            .iter()
            .find(|base| base.kind == RYAN_BASE_KIND && base.driver == RYAN_PROVIDER_IMPLEMENTATION)
            .ok_or("selected IMAGE has no exact Ryan Base")?;
        let selected_voice = |implementation: &str| {
            image
                .manifest
                .implementations
                .iter()
                .any(|id| id == implementation)
        };
        let raw = selected_voice(conduit_std_offers::RYAN_STREAM_IMPLEMENTATION);
        let reply_events = selected_voice(conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION);
        if raw == reply_events {
            return Err("selected IMAGE must choose exactly one Ryan synthesis Back".into());
        }
        let lease =
            memory.reserve(RYAN_PREPARATION_BACKING + ImageMemoryLease::owned_backing_bytes())?;
        let mut provider = RyanBodyProvider::from_checked_image(config, selection, reply_events)?;
        let mut capabilities = provider
            .selected_offers()
            .into_iter()
            .filter(|offer| {
                image
                    .manifest
                    .implementations
                    .iter()
                    .any(|id| id == offer.implementation.implementation_id.as_str())
            })
            .collect::<Vec<_>>();
        if selected_voice(conduit_std_offers::GENERATED_STREAMING_REPLIES_COMMIT_IMPLEMENTATION) {
            capabilities.push(conduit_std_offers::generated_streaming_replies_commit_offer());
        }
        let instance_id = provider.authority_grant().grant_id.as_str().into();
        let pool = provider.bind_image_base(&base.id, lease);
        let entry = BaseProviderEntry {
            base_id: base.id.as_str().into(),
            provider_instance_id: instance_id,
            provider_generation: config.offer_generation.0,
            implementation_id: RYAN_PROVIDER_IMPLEMENTATION.into(),
            mechanism_family: RYAN_BASE_KIND.into(),
            enforcement_class: BaseEnforcementClass::Cooperative,
            lifecycle: BaseLifecycle::Ready,
            capabilities,
            resources: vec![pool],
        };
        Ok(Some(InitialRyan { entry, provider }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use conduit_host_make::{
        build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
        BuildInputs,
    };
    use sha2::{Digest, Sha256};
    use std::{fs, path::PathBuf};

    #[test]
    #[ignore = "requires reviewed Ryan assets and the native worker"]
    fn checked_image_initializes_exact_ryan_provider_on_original_ledger() {
        exercise_selected_voice(false);
    }

    #[test]
    #[ignore = "requires reviewed Ryan assets and native worker"]
    fn checked_image_funds_two_ordered_ryan_replies() {
        exercise_selected_voice(true);
    }

    fn exercise_selected_voice(ordered: bool) {
        #[derive(serde::Deserialize)]
        struct Assets {
            checkpoint: PathBuf,
            config: PathBuf,
            pronunciation_library: PathBuf,
            runtime_library: String,
        }
        let manifest = std::env::var_os("CONDUIT_RYAN_PROOF_ASSETS").unwrap();
        let worker = PathBuf::from(std::env::var_os("CONDUIT_RYAN_PROOF_WORKER").unwrap());
        let assets: Assets = serde_json::from_slice(&fs::read(manifest).unwrap()).unwrap();
        let mut identity = Sha256::new();
        for path in [
            &worker,
            &assets.pronunciation_library,
            &PathBuf::from(&assets.runtime_library),
            &assets.checkpoint,
            &assets.config,
        ] {
            identity.update(Sha256::digest(fs::read(path).unwrap()));
        }
        identity.update(8u16.to_le_bytes());
        let digest = format!("{:x}", identity.finalize());
        let (kind, implementation) = if ordered {
            (
                conduit_std_offers::ryan_reply_streaming_kind(),
                conduit_std_offers::RYAN_REPLY_STREAM_IMPLEMENTATION,
            )
        } else {
            (
                conduit_std_offers::ryan_streaming_kind(),
                conduit_std_offers::RYAN_STREAM_IMPLEMENTATION,
            )
        };
        let mut declaration = format!(
            r#"  base = {{kind: "speech/synthesizer", implementation: "std/ryan-native-provider@1", initialization: {{worker: {:?}, pronunciation_library: {:?}, config: {:?}, checkpoint: {:?}, runtime_library: {:?}, content_sha256: "{digest}", maximum_calls: 8}}}}
  capability = {{kind: "{}", pinned_implementation: "{}"}}
  need = {{id: "pool/ryan-native-voice", class: "conduit.resource/ryan-onnx-provider@1", slots: 1, bytes: 134217728}}
"#,
            worker,
            assets.pronunciation_library,
            assets.config,
            assets.checkpoint,
            assets.runtime_library,
            kind.kind_id.as_str(),
            implementation
        );
        if ordered {
            declaration.push_str(
                r#"  capability = {kind: "speech/commit-reply-events", pinned_implementation: "std/generated-reply-events-commit@1"}
"#,
            );
        }
        let source = include_str!("../../profiles/raspberry-pi-3-tick-workset.host.conduit")
            .replace("aarch64", "x86_64")
            .replace(r#"machine: "raspberry-pi-3-model-b-plus-rev-1.3", board: "raspberry-pi-3-model-b-plus-rev-1.3""#, r#"machine: "computer""#)
            .replace("raspberry-pi-os/serial@1", "hosted/serial@1")
            .replace("67108864", "1610612736")
            .replace("evidence_items: 4096", "evidence_items: 32768")
            .replace("  limits =", &format!("{declaration}  limits ="));
        let packages = conduit_workspace_make::package_set();
        let catalog = conduit_workspace_make::catalog();
        let checked = check_host_configuration(
            parse_host_configuration_conduit(&source).unwrap(),
            &catalog,
            &packages,
        )
        .unwrap();
        let image = build_default_host_image(
            checked.profile().clone(),
            &catalog,
            &packages,
            &BuildInputs {
                source_identity: "fixture/checked-ryan-boot".into(),
                toolchain_available: true,
            },
        )
        .unwrap()
        .0;
        let config = StdHostConfig {
            host_id: "host/checked-ryan".into(),
            boot_id: "boot/checked-ryan".into(),
            offer_generation: OfferGeneration(1),
        };
        let mut host =
            StdHost::from_selected_timer_and_ryan_image(config, &image, &catalog, &checked)
                .unwrap();
        assert!(host
            .ryan_body_voice
            .as_ref()
            .unwrap()
            .uses_image_backing(&host.kernel_resources));
        assert_eq!(
            host.selected_ryan_body_grant().unwrap().boot_id.as_str(),
            "boot/checked-ryan"
        );
        assert!(host.advertisement().capabilities.iter().any(|offer| offer
            .implementation
            .implementation_id
            .as_str()
            == implementation));
        assert!(host.kernel_resources.is_idle());
        println!(
            "checked IMAGE {} initialized Ryan with an original ledger lease",
            image.manifest.image_id
        );
        render_checked_body_voice(&mut host, ordered);
    }

    fn render_checked_body_voice(host: &mut StdHost, ordered: bool) {
        use conduit_body::{
            Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, BodyWorkset, PreparedBodyFragment,
            ResidentPlot,
        };
        use conduit_kernel::scheduler::{RemoteIngressOutcome, SchedulerStatus};
        use conduit_planner::{
            default_expanded_placements, plan_expanded_authoring_with_options,
            ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions,
        };
        use conduit_plot::{
            check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
            ProfileCatalog, StartupCatalog,
        };
        use std::{
            collections::BTreeMap,
            sync::atomic::Ordering,
            time::{Duration, Instant},
        };

        let mut startup = StartupCatalog::new();
        let mut profiles = ProfileCatalog::new();
        conduit_tongues::install_speech_catalogs(&mut startup, &mut profiles).unwrap();
        let source = if ordered {
            r#"plot voice-test (
                >> utterance: value/text...| <= 1024B
                audio: audio/pcm-reply-event@1...| >>
            ) {
                commit: speech/commit-reply-events
                voice: speech/synthesize-reply-events(language-request = {language: "language/english", variety: none(empty), variety_policy: language_sufficient(empty)}, maximum-output-bytes=88200, maximum-audio-millis=2000, maximum-segments=1, maximum-replies=2)
                utterance >> commit.generated
                commit.segments >> voice.text
                voice.audio >> audio
            }"#
        } else {
            r#"plot voice-test (
            >> utterance: speech/speakable-text@1...|
            audio: audio/pcm-frames@1...| >>
        ) {
            voice: speech/synthesize-stream(language-request = {language: "language/english", variety: none(empty), variety_policy: language_sufficient(empty)}, maximum-output-bytes=352800, maximum-audio-millis=8000, maximum-segments=1)
            utterance >> voice.text
            voice.audio >> audio
        }"#
        };
        let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
        let expanded =
            expand_canonical_plot_for_authoring(&checked, "voice-test", &profiles).unwrap();
        let hosts = [host.advertisement().clone()];
        let placements = default_expanded_placements(&expanded.expanded, &hosts).unwrap();
        let track = ConnectionTrack::Payload;
        let boundaries = BTreeMap::from(
            [
                (
                    PortDirection::Input,
                    "utterance",
                    if ordered {
                        conduit_tongues::MAXIMUM_PENDING_SPEECH_BYTES as u32
                    } else {
                        conduit_tongues::MAXIMUM_ENCODED_SPEAKABLE_SEGMENT_BYTES as u32
                    },
                ),
                (
                    PortDirection::Output,
                    "audio",
                    if ordered {
                        conduit_std_offers::AUDIO_CONVERT_PCM_REPLY_INPUT_BYTES
                    } else {
                        conduit_std_offers::RYAN_PCM_BLOCK_BYTES
                    },
                ),
            ]
            .map(|(direction, port, byte_capacity)| {
                (
                    ForeBoundaryKey {
                        direction,
                        front_port_id: port_id(port),
                        track,
                    },
                    ConnectionQueueLimits {
                        item_capacity: 1,
                        byte_capacity,
                    },
                )
            }),
        );
        let plan = plan_expanded_authoring_with_options(
            &expanded,
            &hosts,
            &placements,
            &["conduit.base/local@1".into()],
            PlanningOptions {
                connection_bases: &BTreeMap::new(),
                line_candidates: &BTreeMap::new(),
                connection_item_capacity: 1,
                connection_byte_capacity: 4096,
                authority_grants: &[host.selected_ryan_body_grant().unwrap()],
                protected_resource_grants: &[],
                line_offers: &[],
            },
            &boundaries,
        )
        .unwrap();
        let plot = ResidentPlot::new(
            plan.source_document_id.clone(),
            plan.checked_plot_id.clone(),
        );
        let body = Body::born_with_plots(
            BodyWorkset::from_plots([plot.clone()]).unwrap(),
            1,
            "voice/born".into(),
        )
        .unwrap();
        let wake = body.wake(1, "voice/wake".into()).unwrap().1;
        let body_plan = BodyPlan::seal(&wake, vec![BodyPlotPlan { plot, plan }]).unwrap();
        let body_play = BodyPlayIdentity::bind(&body_plan, 1);
        let scope = PreparedBodyFragment::prepare_for_host(
            &wake,
            &body_plan,
            &body_play,
            host.advertisement(),
        )
        .unwrap();
        let memory = host.kernel_resources.image_memory_observer();
        let baseline = memory.load(Ordering::Acquire);
        let mut admitted = host.prepare_funded_remote_fragment(scope).unwrap();
        let text = if ordered {
            b"Pete is here.".to_vec()
        } else {
            conduit_tongues::encode_speakable_segment(&conduit_tongues::SpeakableSegment {
                stream_identity: "stream/selected-image-voice".into(),
                sequence: 0,
                text: "Pete is speaking.".into(),
                reason: conduit_tongues::SpeechCommitReason::FinalFlush,
            })
            .unwrap()
        };
        assert_eq!(
            admitted
                .runtime_mut()
                .admit_external_fore("utterance", track, 0, &text)
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence: 0 }
        );
        if !ordered {
            admitted
                .runtime_mut()
                .close_external_fore("utterance", track)
                .unwrap();
        }
        let deadline = Instant::now() + Duration::from_secs(30);
        let mut frames = 0;
        let mut nonzero = false;
        let mut completed = 0;
        let mut frames_at_boundary = 0;
        loop {
            let status = admitted.step().unwrap();
            if let Some(request) = admitted.next_host_request() {
                if admitted
                    .runtime_mut()
                    .complete_portable_host_call(request)
                    .unwrap()
                {
                    continue;
                }
                assert!(host
                    .complete_remote_voice_host_call(&mut admitted, request, || false)
                    .unwrap());
            }
            while let Some(audio) = admitted
                .runtime_mut()
                .take_external_fore("audio", track)
                .unwrap()
            {
                let encoded = if ordered {
                    match conduit_audio::PcmReplyEvent::decode(&audio.bytes).unwrap() {
                        conduit_audio::PcmReplyEvent::Frame { reply, encoded } => {
                            assert_eq!(reply, completed);
                            encoded
                        }
                        conduit_audio::PcmReplyEvent::Completed { reply } => {
                            assert_eq!(reply, completed);
                            assert!(frames > frames_at_boundary);
                            frames_at_boundary = frames;
                            completed += 1;
                            if completed == 1 {
                                assert_eq!(
                                    admitted
                                        .runtime_mut()
                                        .admit_external_fore(
                                            "utterance",
                                            track,
                                            1,
                                            b"Conduit is speaking."
                                        )
                                        .unwrap(),
                                    RemoteIngressOutcome::Accepted { sequence: 1 }
                                );
                                admitted
                                    .runtime_mut()
                                    .close_external_fore("utterance", track)
                                    .unwrap();
                            }
                            continue;
                        }
                    }
                } else {
                    &audio.bytes
                };
                let (head, pcm) = conduit_audio::PcmFrameHeader::decode_frame(encoded).unwrap();
                assert_eq!(head.start_frame(), frames);
                assert_eq!(head.sample_rate_hz(), 22_050);
                assert!(!head.discontinuity());
                frames += u64::from(head.frame_count());
                nonzero |= pcm.iter().any(|&byte| byte != 0);
            }
            if status == SchedulerStatus::Drained {
                break;
            }
            assert!(Instant::now() < deadline);
        }
        assert!(frames > 0 && nonzero);
        assert_eq!(completed, if ordered { 2 } else { 0 });
        host.release_remote_fragment(admitted).unwrap();
        assert_eq!(memory.load(Ordering::Acquire), baseline);
        assert!(host.kernel_resources.is_idle());
        println!("ordinary funded fragment rendered {frames} contiguous Ryan frames");
    }
}
