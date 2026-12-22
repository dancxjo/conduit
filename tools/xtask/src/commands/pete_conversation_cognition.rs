//! Select the native cognition providers and launch their saved fragment.
use crate::cli::GlobalOpts;
use clap::Args;
use std::{
    net::{IpAddr, SocketAddr},
    path::PathBuf,
};

#[derive(Args, Debug)]
struct ProviderSelection {
    #[arg(long)]
    host: String,
    #[arg(long, default_value = "gemma3:latest")]
    model: String,
    /// Exact installed Ollama model content identity.
    #[arg(long)]
    model_identity: String,
    #[arg(long)]
    whisper_executable: PathBuf,
    #[arg(long)]
    whisper_model: PathBuf,
    #[arg(long)]
    language_coverage: PathBuf,
    #[arg(long)]
    ryan_model: PathBuf,
    #[arg(long)]
    ryan_config: PathBuf,
    #[arg(long)]
    worker: PathBuf,
    #[arg(long)]
    pronunciation_library: PathBuf,
    #[arg(long)]
    ort_library: String,
}

#[derive(Args, Debug)]
pub(super) struct CognitionOffersArgs {
    #[command(flatten)]
    selection: ProviderSelection,
    /// New destination for the selected cognition Host offers.
    #[arg(long)]
    output: PathBuf,
}

#[derive(Args, Debug)]
pub(super) struct ConversationCognitionArgs {
    #[command(flatten)]
    selection: ProviderSelection,
    #[arg(long)]
    plan: PathBuf,
    /// Address on the selected local interface.
    #[arg(long)]
    listen: SocketAddr,
    /// Address of the selected audio Host.
    #[arg(long)]
    peer: IpAddr,
    /// Preallocate this many exact remote lifecycle records for the proof.
    #[arg(long, default_value_t = 12_000, value_parser = clap::value_parser!(u16).range(1..=32_768))]
    remote_sign_items: u16,
    /// Cancel the attended session after this many seconds, including peer startup.
    #[arg(long, requires = "attended", value_parser = clap::value_parser!(u64).range(1..=120))]
    session_seconds: Option<u64>,
    #[arg(long)]
    attended: bool,
}

pub(super) fn offers(
    args: CognitionOffersArgs,
    opts: &GlobalOpts,
) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
    return hosted::offers(args, opts);
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu")))]
    {
        let _ = (args, opts);
        Err("Pete native cognition requires x86-64 Linux GNU".into())
    }
}

pub(super) fn run(
    args: ConversationCognitionArgs,
    opts: &GlobalOpts,
) -> Result<(), Box<dyn std::error::Error>> {
    #[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
    return hosted::run(args, opts);
    #[cfg(not(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu")))]
    {
        let _ = (args, opts);
        Err("Pete native cognition requires x86-64 Linux GNU".into())
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64", target_env = "gnu"))]
mod hosted {
    use super::*;
    use crate::commands::{
        pete_conversation_audio::{local_fragment, InterruptHandler, INTERRUPTED},
        pete_conversation_plan::read_bounded_json,
    };
    use conduit_body::{Body, BodyConversationContext, BodyConversationContextBasis};
    use conduit_core::{AuthorityGrant, OfferGeneration, Plan};
    use conduit_std_host::{
        hosted_local_model::{OllamaDiscovery, DEFAULT_OLLAMA_ENDPOINT},
        hosted_speech_recognition::{read_language_coverage, WhisperDiscovery, WhisperLimits},
        native_model_backing::ryan_provider::RyanBodyProvider,
        pete_conversation::PeteConversation,
        websocket::NativeWebSocketListener,
        RemoteSignRetention, StdHost, StdHostComposition, StdHostConfig,
    };
    use std::{
        cell::Cell,
        fs::{self, File, OpenOptions},
        io::{Read, Write},
        sync::atomic::Ordering,
        time::{Duration, Instant},
    };

    pub(super) fn offers(
        args: CognitionOffersArgs,
        opts: &GlobalOpts,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if opts.dry_run {
            return Ok(());
        }
        let (host, grant) = select(args.selection)?;
        let bytes = serde_json::to_vec_pretty(&serde_json::json!({
            "schema": "conduit.pete/conversation-cognition-offers@1",
            "hosts": [host.advertisement()],
            "authority_grants": [grant],
        }))?;
        OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(args.output)?
            .write_all(&bytes)?;
        Ok(())
    }

    pub(super) fn run(
        args: ConversationCognitionArgs,
        opts: &GlobalOpts,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if !opts.dry_run && !args.attended {
            return Err("Pete live cognition requires --attended".into());
        }
        let plan: Plan = read_bounded_json(&args.plan, 2 * 1_024 * 1_024)?;
        let conversation = PeteConversation::check()?;
        if !conduit_core::verify_plan(&plan)
            || plan.source_document_id != conversation.expanded().source_document_id
            || plan.checked_plot_id != conversation.expanded().checked_plot_id
        {
            return Err("Pete cognition requires a valid saved conversation Plan".into());
        }
        let (mut host, _) = select(args.selection)?;
        let fragment = local_fragment(&plan, &host)?;
        host.preflight_remote_fragment(fragment)?;
        if opts.dry_run {
            if opts.json {
                println!(
                    "{}",
                    serde_json::json!({"plan_id": plan.plan_id, "effects_performed": false})
                );
            }
            return Ok(());
        }
        let _interrupt = InterruptHandler::install()?;
        let started = Cell::new(None::<Instant>);
        let session_limit = args.session_seconds.map(Duration::from_secs);
        let expired = || {
            started
                .get()
                .zip(session_limit)
                .is_some_and(|(started, limit)| started.elapsed() >= limit)
        };
        let report = host.run_pete_cognition_fragment(
            fragment,
            || {
                let listener = NativeWebSocketListener::bind_planned(args.listen, args.peer, 8_192)
                    .map_err(|error| format!("bind selected Pete cognition Line: {error:?}"))?;
                started.set(Some(Instant::now()));
                Ok(listener)
            },
            Duration::from_secs(120),
            RemoteSignRetention {
                event_items: 32_768,
                remote_items: args.remote_sign_items,
            },
            || INTERRUPTED.load(Ordering::Relaxed) || expired(),
            || {
                if !opts.quiet && !opts.json {
                    println!("Pete cognition ready on {}", args.listen);
                }
                Ok(())
            },
        )?;
        if opts.json {
            println!(
                "{}",
                serde_json::json!({
                    "plan_id": plan.plan_id,
                    "capture_blocks": report.capture_blocks,
                    "capture_blocks_during_generation": report.capture_blocks_during_generation,
                    "reply_blocks": report.reply_blocks,
                    "reply_blocks_before_capture_close": report.reply_blocks_before_capture_close,
                    "completed_replies": report.completed_replies,
                    "remote_sign_items": args.remote_sign_items,
                    "cancelled": report.cancelled,
                })
            );
        }
        Ok(())
    }

    fn select(
        args: ProviderSelection,
    ) -> Result<(StdHost, AuthorityGrant), Box<dyn std::error::Error>> {
        let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
        let boot = boot.trim();
        if boot.is_empty() || boot.len() > 64 {
            return Err("invalid local Linux boot identity".into());
        }
        let model = OllamaDiscovery::discover_at(DEFAULT_OLLAMA_ENDPOINT, &args.model)?;
        if model.model_content_identity != args.model_identity {
            return Err("selected Ollama model identity differs from the requested content".into());
        }
        let model = model.initialize(
            6_144,
            vec![conduit_ai::LocalModelKindProfile::StreamReplies],
        )?;
        let mut host = StdHost::new_with_local_model(
            StdHostConfig {
                host_id: args.host.into(),
                boot_id: format!("boot/{boot}").into(),
                offer_generation: OfferGeneration(1),
            },
            StdHostComposition::reference(),
            Box::new(model),
        )?;
        let recognizer = WhisperDiscovery::inspect(args.whisper_executable, args.whisper_model)?
            .declare_language_coverage(read_language_coverage(&args.language_coverage)?)?
            .initialize(WhisperLimits::clip_recognition(2, Duration::from_secs(20)))?;
        host.attach_whisper_clip_recognizer(recognizer)?;
        let conversation = PeteConversation::check()?;
        let body = Body::born(
            conversation.expanded().source_document_id.clone(),
            conversation.expanded().checked_plot_id.clone(),
            1,
            "sign/pete-conversation-born".into(),
        )
        .map_err(|e| format!("initialize Pete conversation Body: {e:?}"))?;
        let (_, wake) = body
            .wake(2, "sign/pete-conversation-woke".into())
            .map_err(|e| format!("wake Pete conversation Body: {e:?}"))?;
        host.install_body_conversation_context(&BodyConversationContext {
            schema: "conduit.body/conversation-context-value@2".into(),
            display_name: "Pete".into(),
            body_id: wake.body_id.clone(),
            wake_id: wake.wake_id.clone(),
            wake_sequence: wake.wake_sequence,
            basis: BodyConversationContextBasis {
                body_id: wake.body_id,
                wake_id: wake.wake_id,
                wake_sequence: wake.wake_sequence,
                revision: 0,
            },
            hosts: vec![],
            active_plots: vec![],
            current_plan_id: None,
            active_play_id: None,
            lines: vec![],
            recent_sign_ids: vec![],
        })?;
        let mut config = Vec::new();
        File::open(args.ryan_config)?
            .take(65_537)
            .read_to_end(&mut config)?;
        if config.len() > 65_536 {
            return Err("Ryan config exceeds its input budget".into());
        }
        let provider = RyanBodyProvider::prepare_local(
            host.advertisement(),
            args.worker,
            args.pronunciation_library,
            config,
            &args.ryan_model,
            args.ort_library,
            "grant/pete-ryan",
        )?;
        let grant = provider.authority_grant().clone();
        host.attach_ryan_body_voice(provider)?;
        Ok((host, grant))
    }
}
