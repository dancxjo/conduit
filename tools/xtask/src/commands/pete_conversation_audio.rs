//! Select the local USB audio providers and drive their two saved Plan fragments.
use crate::cli::GlobalOpts;
use clap::Args;
use conduit_core::{OfferGeneration, Plan, PlanFragment};
use conduit_std_host::{
    hosted_audio::{discover_alsa_playback, HostedPlaybackSelection},
    hosted_microphone::{
        AlsaMicrophoneAdapter, AlsaMicrophoneDiscovery, AlsaMicrophoneFormat, MicrophoneLimits,
        MicrophoneStreamStatus,
    },
    pete_conversation::PeteConversation,
    PetePlaybackEvent, RemoteSignRetention, StdHost, StdHostComposition, StdHostConfig,
};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    net::SocketAddr,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

pub(super) static INTERRUPTED: AtomicBool = AtomicBool::new(false);

#[derive(Args, Debug)]
pub(super) struct AudioSelection {
    #[arg(long)]
    capture_host: String,
    #[arg(long)]
    playback_host: String,
    #[arg(long)]
    capture_card: String,
    #[arg(long)]
    capture_device: u16,
    #[arg(long)]
    playback_card: String,
    #[arg(long)]
    playback_device: u16,
}

#[derive(Args, Debug)]
pub(super) struct AudioOffersArgs {
    #[command(flatten)]
    selection: AudioSelection,
    /// New JSON destination for the two local Host offers.
    #[arg(long)]
    output: PathBuf,
}

#[derive(Args, Debug)]
pub(super) struct ConversationAudioArgs {
    #[command(flatten)]
    selection: AudioSelection,
    /// Verified saved Plan containing the two local audio fragments.
    #[arg(long)]
    plan: PathBuf,
    /// Explicit locator of the selected cognition peer.
    #[arg(long)]
    peer: SocketAddr,
    /// Confirm that the microphone and speaker session is attended.
    #[arg(long)]
    attended: bool,
}

#[derive(Args, Debug)]
pub(super) struct MicrophoneCheckArgs {
    #[arg(long)]
    capture_card: String,
    #[arg(long)]
    capture_device: u16,
    /// Authorize a short capture that reports only counts.
    #[arg(long)]
    attended: bool,
}

pub(super) fn microphone_check(
    args: MicrophoneCheckArgs,
    opts: &GlobalOpts,
) -> Result<(), Box<dyn std::error::Error>> {
    use conduit_std_offers::{MICROPHONE_PCM_BLOCK_FRAMES, MICROPHONE_PCM_BLOCK_MILLIS};
    const BLOCKS: u32 = 8;
    const CAPTURE_MILLIS: u32 = BLOCKS * MICROPHONE_PCM_BLOCK_MILLIS;
    const TIMEOUT: Duration = Duration::from_secs(3);
    if !opts.dry_run && !args.attended {
        return Err("Pete live microphone check requires --attended".into());
    }
    let mut adapter = selected_microphone(
        &args.capture_card,
        args.capture_device,
        MicrophoneLimits {
            capture_milliseconds: CAPTURE_MILLIS,
            timeout: TIMEOUT,
        },
    )?;
    let mut blocks = 0;
    let mut frames = 0;
    if !opts.dry_run {
        #[cfg(unix)]
        let _interrupt = InterruptHandler::install()?;
        let started = Instant::now();
        let cancelled = || started.elapsed() >= TIMEOUT || INTERRUPTED.load(Ordering::Relaxed);
        let mut stream = adapter.begin_pcm_stream(1, MICROPHONE_PCM_BLOCK_FRAMES, cancelled)?;
        loop {
            match stream.poll(cancelled())? {
                MicrophoneStreamStatus::Waiting => std::thread::sleep(Duration::from_millis(1)),
                MicrophoneStreamStatus::Ready(header) => {
                    if header.start_frame() != frames || !stream.acknowledge(header) {
                        return Err(
                            "Pete microphone check received an invalid block sequence".into()
                        );
                    }
                    blocks += 1;
                    frames += u64::from(header.frame_count());
                }
                MicrophoneStreamStatus::Complete => break,
            }
        }
        if blocks != BLOCKS || frames != u64::from(BLOCKS) * u64::from(MICROPHONE_PCM_BLOCK_FRAMES)
        {
            return Err("Pete microphone check did not receive its admitted frame count".into());
        }
    }
    if opts.json {
        println!(
            "{}",
            serde_json::json!({
                "schema": "conduit.pete/microphone-check@1",
                "capture_card": args.capture_card,
                "capture_device": args.capture_device,
                "effects_performed": !opts.dry_run,
                "blocks": blocks,
                "frames": frames,
            })
        );
    } else if !opts.quiet {
        println!("Pete microphone check received {frames} frames in {blocks} blocks.");
    }
    Ok(())
}

struct AudioHosts {
    capture: StdHost,
    playback: StdHost,
    playback_selection: HostedPlaybackSelection,
}

pub(super) fn offers(
    args: AudioOffersArgs,
    opts: &GlobalOpts,
) -> Result<(), Box<dyn std::error::Error>> {
    if opts.dry_run {
        return Ok(());
    }
    let hosts = select(&args.selection)?;
    let playback_id = hosts.playback.advertisement().host_id.clone();
    let offers = serde_json::json!({
        "schema": "conduit.pete/conversation-audio-offers@1",
        "hosts": [hosts.capture.advertisement(), hosts.playback.advertisement()],
        "authority_grants": [
            hosts.capture.standing_microphone_pcm_authority_grant("grant/pete-selected-capture")?,
            hosts.playback.playback_authority_grant("grant/pete-selected-playback")?,
        ],
        "realizations": [hosts.playback_selection.realization_advertisement(playback_id.clone())],
        "resource_observations": [hosts.playback_selection.resource_observation(
            playback_id, "sign/pete-playback-metadata-selected".into()
        )],
    });
    let bytes = serde_json::to_vec_pretty(&offers)?;
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&args.output)?
        .write_all(&bytes)?;
    Ok(())
}

pub(super) fn run(
    args: ConversationAudioArgs,
    opts: &GlobalOpts,
) -> Result<(), Box<dyn std::error::Error>> {
    if !opts.dry_run && !args.attended {
        return Err("Pete live audio requires --attended".into());
    }
    let plan: Plan =
        super::pete_conversation_plan::read_bounded_json(&args.plan, 2 * 1_024 * 1_024)?;
    let conversation = PeteConversation::check()?;
    if !conduit_core::verify_plan(&plan)
        || plan.checked_plot_id != conversation.expanded().checked_plot_id
        || plan.source_document_id != conversation.expanded().source_document_id
    {
        return Err("Pete audio requires a valid saved conversation Plan".into());
    }
    let mut hosts = select(&args.selection)?;
    let capture = local_fragment(&plan, &hosts.capture)?;
    let playback = local_fragment(&plan, &hosts.playback)?;
    hosts.capture.preflight_remote_fragment(capture)?;
    hosts.playback.preflight_remote_fragment(playback)?;
    if opts.dry_run {
        if opts.json {
            println!(
                "{}",
                serde_json::json!({"plan_id": plan.plan_id, "effects_performed": false})
            );
        }
        return Ok(());
    }
    #[cfg(unix)]
    let _interrupt = InterruptHandler::install()?;
    let stop = AtomicBool::new(false);
    let cancelled = || stop.load(Ordering::Relaxed) || INTERRUPTED.load(Ordering::Relaxed);
    let (ready, wait_ready) = mpsc::sync_channel(1);
    let timeout = Duration::from_secs(120);
    let retention = RemoteSignRetention {
        event_items: 32_768,
        remote_items: 12_000,
    };
    let (capture, playback) = std::thread::scope(|scope| {
        let capture_host = &mut hosts.capture;
        let stop = &stop;
        let cancelled = &cancelled;
        let capture = scope.spawn(move || {
            let result = (|| {
                wait_ready
                    .recv_timeout(Duration::from_secs(30))
                    .map_err(|error| format!("wait for Pete speaker Line: {error}"))?;
                capture_host.run_pete_capture_with_receipt(
                    capture, args.peer, timeout, retention, cancelled,
                )
            })();
            if result.is_err() {
                stop.store(true, Ordering::Relaxed);
            }
            result
        });
        let playback = hosts.playback.run_pete_playback_with_receipt(
            playback,
            args.peer,
            timeout,
            retention,
            cancelled,
            |event| {
                if event == PetePlaybackEvent::Ready {
                    ready.try_send(()).map_err(|error| error.to_string())?;
                }
                Ok(())
            },
        );
        drop(ready);
        if playback.is_err() {
            stop.store(true, Ordering::Relaxed);
        }
        (
            capture
                .join()
                .map_err(|_| "Pete capture thread panicked".to_string())
                .and_then(|result| result),
            playback,
        )
    });
    let (playback, playback_cancellation) = playback?.into_parts();
    let (captured, capture_cancellation) = capture?.into_parts();
    if opts.json {
        println!(
            "{}",
            serde_json::json!({
                "plan_id": plan.plan_id,
                "capture_blocks": captured,
                "playback_frames": playback.report.metrics.frames_committed,
                "playback_pcm_sha256": playback.report.committed_pcm_sha256,
                "playback_drained_bursts": playback.drained_bursts,
                "cancelled": capture_cancellation.is_some() || playback_cancellation.is_some(),
            })
        );
    }
    Ok(())
}

fn selected_microphone(
    card: &str,
    device_number: u16,
    limits: MicrophoneLimits,
) -> Result<AlsaMicrophoneAdapter, Box<dyn std::error::Error>> {
    let discovery = AlsaMicrophoneDiscovery::inspect("/usr/bin/arecord")?;
    let microphones: Vec<_> = discovery
        .observations
        .iter()
        .filter(|device| device.card_id == card && device.device == device_number)
        .cloned()
        .collect();
    let [microphone] = microphones.as_slice() else {
        return Err("capture selection must match exactly one current ALSA endpoint".into());
    };
    Ok(discovery.initialize_with_format(microphone, limits, AlsaMicrophoneFormat::AlsaPlug)?)
}

fn select(args: &AudioSelection) -> Result<AudioHosts, Box<dyn std::error::Error>> {
    if args.capture_host == args.playback_host {
        return Err("Pete capture and playback need distinct logical Host identities".into());
    }
    let raw_boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    let boot = raw_boot.trim();
    if boot.is_empty() || boot.len() > 64 {
        return Err("invalid local Linux boot identity".into());
    }
    let config = |host: &str| StdHostConfig {
        host_id: host.into(),
        boot_id: format!("boot/{boot}").into(),
        offer_generation: OfferGeneration(1),
    };
    let capture = StdHost::new_with_microphone(
        config(&args.capture_host),
        StdHostComposition::reference(),
        selected_microphone(
            &args.capture_card,
            args.capture_device,
            MicrophoneLimits {
                capture_milliseconds: 1,
                timeout: Duration::from_secs(45),
            },
        )?,
    )?;

    let speakers: Vec<_> = discover_alsa_playback()?
        .into_iter()
        .filter(|device| {
            device.card_id == args.playback_card && device.device == args.playback_device
        })
        .collect();
    let [speaker] = speakers.as_slice() else {
        return Err("playback selection must match exactly one current ALSA endpoint".into());
    };
    let mut playback =
        StdHost::new_with_composition(config(&args.playback_host), StdHostComposition::reference());
    let ad = playback.advertisement();
    let mut provider = Vec::new();
    File::open("/usr/bin/aplay")?
        .take(8 * 1024 * 1024 + 1)
        .read_to_end(&mut provider)?;
    if provider.len() > 8 * 1024 * 1024 {
        return Err("aplay exceeds the hosted provider size bound".into());
    }
    let selection = HostedPlaybackSelection::from_observation(
        speaker.clone(),
        ad.boot_id.clone(),
        ad.offer_generation,
    )
    .with_executable_sha256(format!("{:x}", Sha256::digest(provider)))?
    .with_bounded_playback_bursts();
    playback.attach_selected_playback(selection.clone())?;
    Ok(AudioHosts {
        capture,
        playback,
        playback_selection: selection,
    })
}

pub(super) fn local_fragment<'a>(
    plan: &'a Plan,
    host: &StdHost,
) -> Result<&'a PlanFragment, String> {
    let ad = host.advertisement();
    let mut fragments = plan
        .fragments
        .iter()
        .filter(|fragment| fragment.host_id == ad.host_id);
    let fragment = fragments
        .next()
        .ok_or("saved Pete Plan is missing a selected local audio Host")?;
    if fragments.next().is_some()
        || fragment.boot_id != ad.boot_id
        || fragment.offer_generation != ad.offer_generation
    {
        return Err(
            "saved Pete audio fragment has a different Host, Boot, or offer generation".into(),
        );
    }
    Ok(fragment)
}

#[cfg(unix)]
pub(super) struct InterruptHandler(libc::sighandler_t);

#[cfg(unix)]
impl InterruptHandler {
    pub(super) fn install() -> std::io::Result<Self> {
        extern "C" fn stop(_: libc::c_int) {
            INTERRUPTED.store(true, Ordering::Relaxed);
        }
        INTERRUPTED.store(false, Ordering::Relaxed);
        // SAFETY: the C callback only writes a lock-free atomic flag.
        let previous =
            unsafe { libc::signal(libc::SIGINT, stop as *const () as libc::sighandler_t) };
        if previous == libc::SIG_ERR {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self(previous))
    }
}

#[cfg(unix)]
impl Drop for InterruptHandler {
    fn drop(&mut self) {
        // SAFETY: restore the handler returned by signal for this signal number.
        unsafe { libc::signal(libc::SIGINT, self.0) };
    }
}
