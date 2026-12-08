//! Stage one microphone from checked metadata before the IMAGE ledger binds.
use super::*;
use crate::{
    hosted_microphone::{
        AlsaMicrophoneAdapter, AlsaMicrophoneDiscovery, AlsaMicrophoneFormat, MicrophoneLimits,
    },
    kernel_preparation::{ImageMemoryLease, StagedImageMemory},
};
use conduit_host_make::{CheckedHostConfiguration, ConfigurationValue};
use conduit_std_offers::{
    CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION, MICROPHONE_CAPTURE_RESOURCE_CLASS,
    MICROPHONE_CLIP_IMPLEMENTATION,
};
use std::time::Duration;

const BASE_KIND: &str = "audio/microphone";
const METADATA_BACKING_BYTES: usize = 2 * 1024 * 1024;

pub(crate) struct InitialMicrophone {
    pub(super) entry: BaseProviderEntry,
    pub(super) adapter: AlsaMicrophoneAdapter,
}

impl StdHost {
    pub fn from_selected_timer_and_microphone_image(
        config: StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
    ) -> Result<Self, String> {
        bounded_image_preflight(&config, image)?;
        let memory = StagedImageMemory::verified(&config, image, checked, catalog)?;
        let microphone = InitialMicrophone::prepare(&config, image, catalog, checked, &memory)?;
        Self::from_selected_initial_bases(
            config.clone(),
            image,
            catalog,
            InitialBases {
                microphone: Some(microphone),
                memory: Some(memory),
                ..InitialBases::default()
            },
        )
    }
}

impl InitialMicrophone {
    fn prepare(
        config: &StdHostConfig,
        image: &HostImage,
        catalog: &MakeCatalog,
        checked: &CheckedHostConfiguration,
        memory: &StagedImageMemory<'_>,
    ) -> Result<Self, String> {
        let mut bases = image
            .manifest
            .base_selections
            .iter()
            .filter(|base| base.kind == BASE_KIND);
        let base = bases
            .next()
            .filter(|_| bases.next().is_none())
            .ok_or("selected IMAGE requires one microphone Base")?;
        let format = match base.driver.as_str() {
            MICROPHONE_CLIP_IMPLEMENTATION => AlsaMicrophoneFormat::ExactHardware,
            CONVERTED_MICROPHONE_CLIP_IMPLEMENTATION => AlsaMicrophoneFormat::AlsaPlug,
            _ => return Err("selected microphone Base has no ALSA implementation".into()),
        };
        let contract = catalog
            .initialization_contracts
            .get(&base.driver)
            .ok_or("selected microphone initialization contract missing")?;
        let values = checked
            .configuration()
            .bases
            .iter()
            .find(|base| base.kind == BASE_KIND)
            .and_then(|base| base.initialization.as_ref())
            .ok_or("selected microphone initialization missing")?
            .checked_values(contract)?;
        let text = |key| match values.get(key) {
            Some(ConfigurationValue::Text(value)) => Ok(value.as_str()),
            _ => Err(format!("invalid microphone text field {key}")),
        };
        let number = |key| match values.get(key) {
            Some(ConfigurationValue::U64(value)) => Ok(*value),
            _ => Err(format!("invalid microphone count field {key}")),
        };
        let device = u16::try_from(number("device")?).map_err(|_| "invalid microphone device")?;
        let card_id = text("card_id")?;
        let base_identity = text("base_identity")?;
        let duration = u32::try_from(number("capture_milliseconds")?)
            .map_err(|_| "invalid microphone capture duration")?;
        let pcm_bytes = u64::from(duration)
            * u64::from(crate::hosted_microphone::SAMPLE_RATE_HZ)
            * u64::from(crate::hosted_microphone::CHANNELS)
            * u64::from(crate::hosted_microphone::BYTES_PER_SAMPLE)
            / 1000;
        let pool_id =
            format!("std/audio/alsa-input/{base_identity}/card-{card_id}/device-{device}");
        let mut budgets = image.manifest.resource_budgets.iter().filter(|budget| {
            budget.id == pool_id || budget.class == MICROPHONE_CAPTURE_RESOURCE_CLASS
        });
        let pool = budgets
            .next()
            .filter(|_| budgets.next().is_none())
            .ok_or("selected IMAGE requires one microphone resource budget")?;
        if pool.id != pool_id
            || pool.class != MICROPHONE_CAPTURE_RESOURCE_CLASS
            || pool.slots != 1
            || pcm_bytes > pool.bytes
        {
            return Err(
                "selected microphone budget differs from the exact device or finite clip".into(),
            );
        }

        let backing =
            memory.reserve(METADATA_BACKING_BYTES + ImageMemoryLease::owned_backing_bytes())?;
        let discovery = AlsaMicrophoneDiscovery::inspect_reviewed(
            text("executable")?,
            text("executable_sha256")?,
        )
        .map_err(|error| error.to_string())?;
        let mut matches = discovery.observations.iter().filter(|endpoint| {
            endpoint.card_id == card_id
                && endpoint.device == device
                && endpoint.base_identity == base_identity
        });
        let endpoint = matches
            .next()
            .filter(|_| matches.next().is_none())
            .cloned()
            .ok_or("reviewed microphone does not identify one actual ALSA endpoint")?;
        let mut adapter = discovery
            .initialize_with_format(
                &endpoint,
                MicrophoneLimits {
                    capture_milliseconds: duration,
                    timeout: Duration::from_millis(number("timeout_milliseconds")?),
                },
                format,
            )
            .map_err(|error| error.to_string())?;
        adapter.retain_image_backing(backing);
        let selected = |offer: &CapabilityOffer| {
            image.manifest.implementations.iter().any(|implementation| {
                implementation == offer.implementation.implementation_id.as_str()
            })
        };
        let mut capabilities: Vec<_> = [adapter.offer()].into_iter().filter(selected).collect();
        if format == AlsaMicrophoneFormat::AlsaPlug {
            let standing = conduit_std_offers::standing_microphone_pcm_offer();
            if selected(&standing) {
                capabilities.push(standing);
            }
        }
        Ok(Self {
            entry: BaseProviderEntry {
                base_id: base.id.as_str().into(),
                provider_instance_id: format!("{pool_id}/{}", adapter.executable_sha256()).into(),
                provider_generation: config.offer_generation.0,
                implementation_id: base.driver.as_str().into(),
                mechanism_family: BASE_KIND.into(),
                enforcement_class: BaseEnforcementClass::Cooperative,
                lifecycle: BaseLifecycle::Ready,
                capabilities,
                resources: vec![resource_offer(
                    &pool_id,
                    MICROPHONE_CAPTURE_RESOURCE_CLASS,
                    1,
                )],
            },
            adapter,
        })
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
    use std::{fs, os::unix::fs::PermissionsExt};

    #[test]
    fn checked_microphone_boot_lists_reviewed_device_without_starting_capture() {
        let temp = tempfile::tempdir().unwrap();
        let provider = temp.path().join("arecord");
        let listing = temp.path().join("listed");
        let capture = temp.path().join("capture-opened");
        let limits = temp.path().join("provider-limit");
        let pattern = "\\001\\000".repeat(320);
        let script = format!(
            r#"#!/bin/sh
if [ "$1" = "--capture" ] && [ "$2" = "-l" ]; then
    printf 'listed' > '{}'
    printf '%s\n' 'card 65535: PeteFixture [Pete fixture], device 7: Fixture [Fixture]'
else
    printf 'opened' > '{}'
    while IFS= read -r line; do
        case "$line" in "Max address space"*) printf '%s\n' "$line" > '{}';; esac
    done < /proc/$$/limits
    while :; do printf '{}'; done
fi
"#,
            listing.display(),
            capture.display(),
            limits.display(),
            pattern,
        );
        fs::write(&provider, &script).unwrap();
        fs::set_permissions(&provider, fs::Permissions::from_mode(0o700)).unwrap();
        let digest = format!("{:x}", Sha256::digest(script.as_bytes()));
        let declaration = format!(
            r#"  base = {{kind: "audio/microphone", implementation: "std/alsa-plug-microphone-clip@1", initialization: {{executable: {:?}, executable_sha256: "{digest}", card_id: "PeteFixture", base_identity: "alsa-card-65535", device: 7, capture_milliseconds: 1000, timeout_milliseconds: 3000}}}}
  capability = {{kind: "media/capture-microphone-clip", pinned_implementation: "std/alsa-plug-microphone-clip@1"}}
  capability = {{kind: "media/listen-microphone-pcm", pinned_implementation: "{standing}"}}
  need = {{id: "std/audio/alsa-input/alsa-card-65535/card-PeteFixture/device-7", class: "{MICROPHONE_CAPTURE_RESOURCE_CLASS}", slots: 1, bytes: 32000}}
"#,
            provider,
            standing = conduit_std_offers::MICROPHONE_PCM_IMPLEMENTATION
        );
        let source = include_str!("../../profiles/raspberry-pi-3-tick-workset.host.conduit")
            .replace("aarch64", "x86_64")
            .replace(r#"machine: "raspberry-pi-3-model-b-plus-rev-1.3", board: "raspberry-pi-3-model-b-plus-rev-1.3""#, r#"machine: "computer""#)
            .replace("raspberry-pi-os/serial@1", "hosted/serial@1")
            .replace("heap_arena_bytes: 67108864", "heap_arena_bytes: 268435456")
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
                source_identity: "fixture/checked-microphone".into(),
                toolchain_available: true,
            },
        )
        .unwrap()
        .0;
        let config = StdHostConfig {
            host_id: "host/checked-microphone".into(),
            boot_id: "boot/checked-microphone".into(),
            offer_generation: OfferGeneration(1),
        };
        let mut host = StdHost::from_selected_timer_and_microphone_image(
            config.clone(),
            &image,
            &catalog,
            &checked,
        )
        .unwrap();
        assert!(listing.exists());
        assert!(!capture.exists());
        assert_eq!(host.microphone.as_ref().unwrap().observation().device, 7);
        assert_eq!(
            host.microphone_authority_grant("grant/fixture-microphone")
                .unwrap()
                .boot_id,
            config.boot_id
        );
        check_funded_capture(&mut host, &capture, &limits);
        fs::remove_file(&capture).unwrap();
        check_funded_body_pcm(&mut host, &capture);
        fs::remove_file(&capture).unwrap();
        fs::remove_file(listing).unwrap();
        fs::write(provider, format!("{script}\n# changed executable\n")).unwrap();
        assert!(StdHost::from_selected_timer_and_microphone_image(
            config, &image, &catalog, &checked
        )
        .err()
        .unwrap()
        .contains("SelectionDrift"));
        assert!(!temp.path().join("listed").exists());
        assert!(!capture.exists());
    }
    fn check_funded_capture(
        host: &mut StdHost,
        capture: &std::path::Path,
        limits: &std::path::Path,
    ) {
        use crate::hosted_microphone::{MicrophoneFailure, MicrophoneStreamStatus};
        use std::{sync::atomic::Ordering, time::Instant};
        let ledger = &host.kernel_resources;
        let memory = ledger.image_memory_observer();
        let baseline = memory.load(Ordering::Acquire);
        let blocker = ledger.fund_tick_preparation(128 * 1024 * 1024).unwrap();
        let adapter = host.microphone.as_mut().unwrap();
        assert!(matches!(
            adapter.reserve_standing_pcm(320, ledger),
            Err(MicrophoneFailure::InsufficientBacking),
        ));
        assert!(!capture.exists());
        drop(blocker);
        let prepared = adapter.reserve_standing_pcm(320, ledger).unwrap();
        let mut stream = adapter
            .begin_prepared_standing_pcm(1, prepared, || false)
            .unwrap();
        let charged = memory.load(Ordering::Acquire) - baseline;
        assert!(charged > 128 * 1024 * 1024);
        let deadline = Instant::now() + Duration::from_secs(3);
        for start in [0, 320] {
            loop {
                if let MicrophoneStreamStatus::Ready(header) = stream.poll(false).unwrap() {
                    assert_eq!(header.start_frame(), start);
                    assert_eq!(header.clock_id(), 1);
                    assert!(stream.acknowledge(header));
                    break;
                }
                assert!(Instant::now() < deadline);
                std::thread::sleep(Duration::from_millis(2));
            }
        }
        let inherited = fs::read_to_string(limits).unwrap();
        let expected = ["134217728", "134217728"];
        assert_eq!(
            inherited
                .strip_prefix("Max address space")
                .unwrap()
                .split_whitespace()
                .take(2)
                .collect::<Vec<_>>(),
            expected
        );
        assert_eq!(stream.poll(true), Err(MicrophoneFailure::Cancelled));
        assert_eq!(memory.load(Ordering::Acquire), baseline);
        println!("reviewed standing capture returned {charged} bytes after cancellation");
    }
    fn check_funded_body_pcm(host: &mut StdHost, capture: &std::path::Path) {
        use conduit_body::{
            Body, BodyPlan, BodyPlayIdentity, BodyPlotPlan, BodyWorkset, PreparedBodyFragment,
            ResidentPlot,
        };
        use conduit_kernel::{scheduler::RemoteIngressOutcome, SignQuery};
        use conduit_planner::{
            default_expanded_placements, plan_expanded_authoring_with_options,
            ConnectionQueueLimits, ForeBoundaryKey, PlanningOptions,
        };
        use conduit_plot::{
            check_syntax_document, expand_canonical_plot_for_authoring, parse_syntax_document,
            ProfileCatalog, StartupCatalog,
        };
        use std::{collections::BTreeMap, sync::atomic::Ordering, time::Instant};

        let mut startup = StartupCatalog::new();
        let mut profiles = ProfileCatalog::new();
        conduit_semantic_catalog::install_text_pipeline_catalogs(&mut startup, &mut profiles)
            .unwrap();
        conduit_semantic_catalog::install_microphone_clip_catalogs(&mut startup, &mut profiles)
            .unwrap();
        let source = r#"plot microphone-proof (
            >> request: Text
            audio: audio/pcm-frames@1...| >>
        ) {
            capture: media/listen-microphone-pcm
            request >> capture.request
            capture.pcm >> audio
        }"#;
        let checked = check_syntax_document(&parse_syntax_document(source), &startup).unwrap();
        let expanded =
            expand_canonical_plot_for_authoring(&checked, "microphone-proof", &profiles).unwrap();
        let hosts = [host.advertisement().clone()];
        let placements = default_expanded_placements(&expanded.expanded, &hosts).unwrap();
        let track = ConnectionTrack::Payload;
        let boundaries = BTreeMap::from(
            [
                (PortDirection::Input, "request", 16),
                (
                    PortDirection::Output,
                    "audio",
                    conduit_std_offers::MICROPHONE_PCM_BLOCK_BYTES,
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
                authority_grants: &[host
                    .standing_microphone_authority_grant("grant/fixture-standing")
                    .unwrap()],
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
            "capture/born".into(),
        )
        .unwrap();
        let wake = body.wake(1, "capture/wake".into()).unwrap().1;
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
        assert!(memory.load(Ordering::Acquire) - baseline > 128 * 1024 * 1024);
        assert!(!capture.exists());
        assert_eq!(
            admitted
                .runtime_mut()
                .admit_external_fore("request", track, 0, b"capture")
                .unwrap(),
            RemoteIngressOutcome::Accepted { sequence: 0 }
        );
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut frames = 0;
        let mut blocks = 0;
        let initial_capacity = admitted.runtime().kernel_signs().allocation_capacity();
        while blocks < 512 {
            admitted.step().unwrap();
            if let Some(request) = admitted.next_host_request() {
                assert!(host
                    .complete_remote_microphone_host_call(&mut admitted, request, || false)
                    .unwrap());
            }
            admitted.runtime_mut().poll_microphone_pcm(false).unwrap();
            if let Some(audio) = admitted
                .runtime_mut()
                .take_external_fore("audio", track)
                .unwrap()
            {
                let (header, _) =
                    conduit_audio::PcmFrameHeader::decode_frame(&audio.bytes).unwrap();
                assert_eq!(header.sample_rate_hz(), 16_000);
                assert_eq!(header.start_frame(), frames);
                frames += u64::from(header.frame_count());
                blocks += 1;
            }
            assert!(Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(2));
        }
        let signs = admitted.runtime().kernel_signs();
        assert_eq!(signs.allocation_capacity(), initial_capacity);
        let gap = signs
            .retention_gap()
            .expect("long PCM Play reports retired evidence");
        assert!(gap.entries >= 3 * (blocks - 2));
        println!(
            "settled PCM evidence retired with gap of {} Signs",
            gap.entries
        );
        host.release_remote_fragment(admitted).unwrap();
        assert_eq!(memory.load(Ordering::Acquire), baseline);
        assert!(host.kernel_resources.is_idle());
        println!("ordinary checked Body Play published {frames} funded microphone PCM frames");
    }
}
