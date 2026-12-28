//! Installed Host lifecycle commands.
use super::{InstalledModelOptions, InstalledSpeechOptions, InstalledTodoCheckpointOptions};
use clap::Subcommand;
use std::path::PathBuf;

#[derive(Debug, Default, clap::Args)]
pub(crate) struct DisplayInstallOptions {
    /// Install and enable a full-screen Linux console session on this dedicated VT.
    #[arg(long, conflicts_with = "no_start", value_parser = clap::value_parser!(u8).range(1..=63))]
    pub(crate) direct_display_tty: Option<u8>,
    /// Checked display Host configuration for a new installation.
    #[arg(long, requires_all = ["direct_display_tty", "display_image"])]
    pub(crate) display_configuration: Option<PathBuf>,
    /// Matching Make IMAGE for the display Host configuration.
    #[arg(long, requires = "display_configuration")]
    pub(crate) display_image: Option<PathBuf>,
}

#[derive(Debug, clap::Args)]
pub(crate) struct ConfigureOptions {
    #[arg(required_unless_present = "clear", conflicts_with = "clear")]
    pub(crate) configuration: Option<PathBuf>,
    /// Existing canonical Make IMAGE matching this exact checked configuration.
    #[arg(long, requires = "configuration", conflicts_with = "clear")]
    pub(crate) image: Option<PathBuf>,
    /// Explicit one-Plot State/JSON Source; prepare its IMAGE for the next Linux Boot.
    #[arg(long, requires = "configuration", conflicts_with = "clear")]
    pub(crate) residence_source: Option<PathBuf>,
    /// Exact producer generation selection for an environmental Recorder residence.
    /// Supply JSON with schema `conduit.environment/recording-producer@1`,
    /// host_id, boot_id, plan_id, active_play_id, and samples.
    #[arg(long, requires = "residence_source", conflicts_with = "clear")]
    pub(crate) recording_producer: Option<PathBuf>,
    /// Explicitly remove retained checked initialization.
    #[arg(long)]
    pub(crate) clear: bool,
    #[arg(long)]
    pub(crate) state_dir: PathBuf,
}

/// Local review only. No service activation or membership transition.
#[cfg(target_os = "linux")]
#[derive(Debug, clap::Args)]
pub(crate) struct MemberMigration {
    /// Exact new reviewed board manifest.
    pub(crate) manifest: PathBuf,
    #[arg(long)]
    pub(crate) state_dir: PathBuf,
    /// Original single-product ARM64 manifest from independent release custody.
    #[arg(long)]
    pub(crate) legacy_manifest: PathBuf,
    /// Reviewed release, selector, unit, member and public continuity-key identities.
    #[arg(long)]
    pub(crate) review: PathBuf,
    /// Independently approved sha256: digest of the exact review document.
    #[arg(long)]
    pub(crate) review_sha256: String,
    /// Confirm legacy service, stale activation and restart paths are stopped and fenced.
    #[arg(long)]
    pub(crate) authorize_stopped_migration: bool,
    /// Resolve an interruption at the selector commit point. This cannot downgrade.
    #[arg(long)]
    pub(crate) recover_interrupted: bool,
}

#[derive(Debug, Subcommand)]
// This one-shot command keeps its reviewed speech and model selections explicit
// for Clap's flattened arguments; the enum is not retained in a running Play.
#[allow(clippy::large_enum_variant)]
pub(crate) enum HostServiceCommand {
    /// Retain checked Host initialization for the next Boot; requires a stopped service.
    Configure(ConfigureOptions),
    /// Print checked Source for a local streaming model without installing it.
    ReviewModel {
        configuration: PathBuf,
        #[command(flatten)]
        model: InstalledModelOptions,
        /// Include resident Chat processing, context, Face capabilities and shared Face slot budget.
        #[arg(long)]
        resident_chat: bool,
    },
    /// Select an immutable photo cache for the stopped joined display Host.
    ConfigureMaskCache {
        /// Local cache policy bound to the installed Host, Body, release and IMAGE.
        #[arg(required_unless_present = "clear", conflicts_with = "clear")]
        policy: Option<PathBuf>,
        /// Remove retained photo cache selection.
        #[arg(long)]
        clear: bool,
        #[arg(long)]
        state_dir: PathBuf,
    },
    /// Compare public installed member status to the original owner's current admission.
    #[cfg(target_os = "linux")]
    ReviewMember {
        #[arg(long)]
        state_dir: PathBuf,
        /// JSON from the member's body status command. Never supply a key.
        #[arg(long)]
        member_status: PathBuf,
    },
    /// Permanently revoke and release a cleanly stopped member under joint local administration.
    #[cfg(target_os = "linux")]
    ReleaseMember {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        owner_state_dir: PathBuf,
        #[arg(long)]
        owner_review: PathBuf,
        /// Only this different Body may request the next Join.
        #[arg(long)]
        next_body: String,
        /// Independently verify the intended local destination before withdrawing.
        #[arg(long)]
        next_owner_state_dir: PathBuf,
        #[arg(long)]
        confirm_restarts_fenced: bool,
        #[arg(long)]
        authorize_revoke: bool,
        #[arg(long)]
        authorize_release: bool,
        /// Continue this exact committed intent after interruption.
        #[arg(long)]
        resume: bool,
    },
    /// Ask an idle joined service to retire its own exact Boot. Verify exit separately.
    #[cfg(target_os = "linux")]
    StopMember {
        #[arg(long)]
        state_dir: PathBuf,
        /// Public JSON confirmation from the original owner's review-member.
        #[arg(long)]
        owner_review: PathBuf,
        /// Exact supervised process matching the current Boot.
        #[arg(long)]
        process_id: u32,
        /// Confirm the supervisor and other activation paths cannot restart this service.
        #[arg(long)]
        confirm_restarts_fenced: bool,
        #[arg(long)]
        authorize_stop: bool,
    },
    /// Move a stopped legacy ARM64 member to a reviewed release without joining or starting.
    #[cfg(target_os = "linux")]
    MigrateArm64Member(MemberMigration),
    /// Verify and install one reviewed release bundle without replacing durable identity.
    Install {
        manifest: PathBuf,
        #[arg(long)]
        state_dir: PathBuf,
        /// Install without activating the service, for foreground Body ownership.
        #[arg(long)]
        no_start: bool,
        #[command(flatten)]
        display: Box<DisplayInstallOptions>,
        #[command(flatten)]
        speech: InstalledSpeechOptions,
        #[command(flatten)]
        model: InstalledModelOptions,
        #[command(flatten)]
        todo_checkpoint: InstalledTodoCheckpointOptions,
    },
    /// Prepare optional Linux boot-to-display review artifacts; does not activate services.
    PrepareDirectDisplay {
        /// Exact installed release manifest, used to reverify executable custody.
        manifest: PathBuf,
        #[arg(long)]
        state_dir: PathBuf,
        /// New directory for the private unit and human-reviewed activation/restore recipe.
        #[arg(long)]
        output: PathBuf,
        /// Existing unprivileged Linux account that owns the installed Host state.
        #[arg(long)]
        user: String,
        /// Dedicated local virtual terminal (1 through 63).
        #[arg(long, value_parser = clap::value_parser!(u8).range(1..=63))]
        tty: u8,
    },
    /// Run the durable host in the foreground for a platform service manager.
    Run {
        #[arg(long)]
        state_dir: PathBuf,
    },
    /// Print the retained host identity and current runtime status.
    Status {
        #[arg(long)]
        state_dir: PathBuf,
        /// Emit bounded machine-readable Host, Boot, and release identity truth.
        #[arg(long)]
        json: bool,
    },
    /// Make this durable host retain one exact validated Body biography.
    #[command(hide = true)]
    OwnBody {
        /// Exported `conduit.body/biography-evidence@2` document.
        evidence: PathBuf,
        #[arg(long)]
        state_dir: PathBuf,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::{Cli, Command, HostCommand};
    use clap::Parser;
    #[test]
    fn direct_display_install_requires_a_tty_and_a_complete_equipment_pair() {
        let args = [
            "conduit",
            "host",
            "service",
            "install",
            "release.json",
            "--state-dir",
            "state",
        ];
        let parse =
            |opts: &[&str]| Cli::try_parse_from(args.into_iter().chain(opts.iter().copied()));
        assert!(parse(&["--direct-display-tty", "1"]).is_ok());
        assert!(parse(&[
            "--direct-display-tty",
            "1",
            "--display-configuration",
            "panel.host.conduit",
            "--display-image",
            "image.json"
        ])
        .is_ok());
        for opts in [
            &["--direct-display-tty", "0"][..],
            &["--direct-display-tty", "1", "--no-start"],
            &["--display-image", "image.json"],
            &[
                "--direct-display-tty",
                "1",
                "--display-configuration",
                "panel.host.conduit",
            ],
        ] {
            assert!(parse(opts).is_err());
        }
    }
    #[test]
    fn direct_display_is_explicit_and_requires_dedicated_session() {
        let base = [
            "conduit",
            "host",
            "service",
            "prepare-direct-display",
            "release.json",
            "--state-dir",
            "state",
            "--output",
            "review",
            "--user",
            "conduit",
        ];
        assert!(Cli::try_parse_from(base).is_err());
        assert!(Cli::try_parse_from(base.into_iter().chain(["--tty", "0"])).is_err());
        assert!(Cli::try_parse_from(base.into_iter().chain(["--tty", "64"])).is_err());
        assert!(matches!(
            Cli::try_parse_from(base.into_iter().chain(["--tty", "7"]))
                .unwrap()
                .command,
            Some(Command::Host {
                command: Some(HostCommand::Service {
                    command: HostServiceCommand::PrepareDirectDisplay { tty: 7, .. }
                })
            })
        ));
    }
    #[test]
    fn mask_cache_requires_one_selection_or_clear() {
        let base = [
            "conduit",
            "host",
            "service",
            "configure-mask-cache",
            "--state-dir",
            "state",
        ];
        assert!(Cli::try_parse_from(base).is_err());
        assert!(Cli::try_parse_from(base.into_iter().chain(["policy.json", "--clear"])).is_err());
        assert!(Cli::try_parse_from(base.into_iter().chain(["policy.json"])).is_ok());
        assert!(Cli::try_parse_from(base.into_iter().chain(["--clear"])).is_ok());
    }

    #[test]
    fn configuration_requires_explicit_source_or_removal() {
        let base = [
            "conduit",
            "host",
            "service",
            "configure",
            "--state-dir",
            "state",
        ];
        assert!(Cli::try_parse_from(base).is_err());
        assert!(
            Cli::try_parse_from(base.into_iter().chain(["source.host.conduit", "--clear"]))
                .is_err()
        );
        assert!(matches!(
            Cli::try_parse_from(base.into_iter().chain(["source.host.conduit"]))
                .unwrap()
                .command,
            Some(Command::Host {
                command: Some(HostCommand::Service {
                    command: HostServiceCommand::Configure(ConfigureOptions {
                        configuration: Some(_),
                        clear: false,
                        ..
                    })
                })
            })
        ));
        assert!(matches!(
            Cli::try_parse_from(base.into_iter().chain(["--clear"]))
                .unwrap()
                .command,
            Some(Command::Host {
                command: Some(HostCommand::Service {
                    command: HostServiceCommand::Configure(ConfigureOptions {
                        configuration: None,
                        clear: true,
                        ..
                    })
                })
            })
        ));
    }
}
