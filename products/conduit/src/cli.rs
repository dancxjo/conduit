mod host_service;
#[cfg(target_os = "linux")]
pub(crate) use host_service::MemberMigration;
pub(crate) use host_service::{ConfigureOptions, HostServiceCommand};
#[cfg(target_os = "linux")]
mod notebook;
#[cfg(target_os = "linux")]
pub(crate) use notebook::NotebookCommand;
mod model;
pub(crate) use model::InstalledModelOptions;
mod spoken_mask;
pub(crate) use spoken_mask::SpokenMaskCommand;
mod speech;
pub(crate) use speech::{BirthSpeechOptions, InstalledSpeechOptions};

use clap::{Args, Parser, Subcommand, ValueEnum};
use std::path::PathBuf;

/// Product command-line entrance for installed Conduit workflows.
#[derive(Debug, Parser)]
#[command(
    name = "conduit",
    about = "Enter Conduit, run Plots, and inspect exact truth",
    long_about = "Enter Conduit, run Plots, and inspect exact truth.\n\nWith no command, Conduit enters the current Body named by CONDUIT_STATE_DIR. If that Host does not yet belong to a Body, Conduit enters the birth encounter instead."
)]
pub(crate) struct Cli {
    #[command(subcommand)]
    pub(crate) command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub(crate) enum Command {
    /// Dedicated bounded compiler preparation child; not a Host admission command.
    #[command(hide = true)]
    SourceCheckWorker {
        #[arg(long)]
        address_space_bytes: u64,
        #[arg(long)]
        cpu_seconds: u64,
    },
    /// Check, plan, admit, and execute a plot on available local hosts.
    Run {
        /// Authored plot to execute.
        plot: PathBuf,
        /// Optional exact placement constraints.
        #[arg(long)]
        placements: Option<PathBuf>,
        /// Write a neutral runtime report after execution.
        #[arg(long)]
        report: Option<PathBuf>,
        /// Retain separately validated Plan, Play, and Sign artifacts in a new directory.
        #[arg(long)]
        artifacts: Option<PathBuf>,
        /// Retain private Source and routed bytes for a finite local Std Play.
        /// Supply the additional pre-Play storage ceiling in bytes.
        #[arg(long, requires = "artifacts")]
        routed_bytes: Option<usize>,
        /// Exact canonical Body construction source used for Host and Line truth.
        #[arg(long)]
        body: Option<PathBuf>,
        /// Do not attach standard-input cancellation; wait for the play's own terminal outcome.
        #[arg(long)]
        await_terminal: bool,
    },
    /// Inspect this Host or perform one installed Host action.
    Host {
        #[command(subcommand)]
        command: Option<HostCommand>,
    },
    /// Inspect this Body or perform one durable Body lifecycle operation.
    Body {
        #[command(subcommand)]
        command: Option<BodyCommand>,
    },
    /// Check a plot and render owned diagnostics without executing it.
    Check {
        plot: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Format Source indentation while preserving literal spelling.
    Fmt {
        source: PathBuf,
        /// Refuse when formatting would change the Source; emit no rewrite.
        #[arg(long)]
        check: bool,
    },
    /// Explain concise source as the ordinary checked semantics it names.
    Expand {
        plot: PathBuf,
        /// Emit the structured source-correlation model for editor tooling.
        #[arg(long)]
        json: bool,
    },
    /// Render a checked plot's gears, ports, and exact cords.
    Diagram {
        /// Authored plot to visualize. The last public plot is rendered.
        plot: PathBuf,
        /// Diagram representation to emit.
        #[arg(long, value_enum, default_value_t = DiagramFormat::Svg)]
        format: DiagramFormat,
        /// Write the diagram to this path instead of standard output.
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Inspect retained Conduit artifacts without executing work.
    Inspect {
        /// Artifact whose schema identifies the truth to render.
        thing: PathBuf,
        /// Verify a reconstructed Near CPE against this accepted input inventory.
        #[arg(long, requires = "invocation")]
        inputs: Option<PathBuf>,
        /// Zero-based accepted invocation for numerical reconstruction.
        #[arg(long, requires = "inputs")]
        invocation: Option<u16>,
        /// Cap numerical limb work for the complete inventory and one reconstruction.
        /// Defaults to the exact sum of the required allowances.
        #[arg(long, requires_all = ["inputs", "invocation"])]
        replay_work: Option<u64>,
        /// Require the selected receipt to satisfy this physical error limit too.
        #[arg(long, requires_all = ["inputs", "invocation"])]
        consumer_limit: Option<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum DiagramFormat {
    /// Standalone SVG requiring no external renderer.
    Svg,
    /// Mermaid flowchart source for embedding in supporting tools.
    Mermaid,
}

#[derive(Debug, Subcommand)]
pub(crate) enum HostCommand {
    /// Install one exact reviewed target, or inspect its plan with --dry-run.
    Install {
        target: String,
        #[arg(long)]
        catalog: PathBuf,
        #[arg(long)]
        catalog_id: String,
        #[arg(long)]
        mirror: PathBuf,
        #[arg(long)]
        cache: PathBuf,
        #[arg(long = "carrier-descriptor", required = true, num_args = 1..)]
        carrier_descriptors: Vec<PathBuf>,
        #[arg(long)]
        carrier: Option<String>,
        #[arg(long, default_value_t = 0)]
        minimum_generation: u64,
        /// Bounded carrier-specific installation request. Required unless --dry-run.
        #[arg(long, required_unless_present = "dry_run")]
        request: Option<PathBuf>,
        /// Inspect exact stages and authority without performing carrier effects.
        #[arg(long, action = clap::ArgAction::SetTrue)]
        dry_run: bool,
    },
    /// Install, run, or inspect the durable local host owner.
    Service {
        #[command(subcommand)]
        command: HostServiceCommand,
    },
    /// Obtain one target's reviewed release manifest from HTTPS or an offline mirror.
    #[command(hide = true)]
    Obtain {
        /// Reviewed target identity to obtain.
        target: String,
        /// Bounded catalog path or HTTPS URL.
        #[arg(long)]
        catalog: PathBuf,
        /// Exact expected catalog identity from the installed release channel.
        #[arg(long)]
        catalog_id: String,
        /// Local/air-gapped mirror root or HTTPS base URL.
        #[arg(long)]
        mirror: PathBuf,
        /// Immutable content-addressed cache directory.
        #[arg(long)]
        cache: PathBuf,
        /// Refuse catalogs at or below this generation.
        #[arg(long, default_value_t = 0)]
        minimum_generation: u64,
    },
    /// Carry an exact body-bound artifact without rebuilding it.
    #[command(hide = true)]
    Carry {
        #[command(subcommand)]
        command: CarrierCommand,
    },
    /// Offer this already-running Host to an attended Body invitation.
    Rendezvous {
        /// Installed durable host state owned by the running service.
        #[arg(long)]
        state_dir: PathBuf,
        /// Line carrier used to reach this running host.
        #[arg(long, value_enum, default_value_t = RendezvousCarrier::Websocket)]
        carrier: RendezvousCarrier,
        /// Stop a WebSocket carrier if the code is unused for this many seconds.
        #[arg(long, default_value_t = 600, value_parser = clap::value_parser!(u64).range(1..=3600))]
        timeout_seconds: u64,
        /// Exact non-loopback socket to expose for the secure WebSocket carrier.
        #[arg(long, required_if_eq("carrier", "secure-websocket"))]
        bind: Option<String>,
        /// Browser-reachable wss URL whose host is covered by the TLS certificate.
        #[arg(long, required_if_eq("carrier", "secure-websocket"))]
        public_url: Option<String>,
        /// PEM certificate chain for the explicitly exposed TLS identity.
        #[arg(long, required_if_eq("carrier", "secure-websocket"))]
        tls_cert: Option<PathBuf>,
        /// PEM private key for the explicitly exposed TLS identity.
        #[arg(long, required_if_eq("carrier", "secure-websocket"))]
        tls_key: Option<PathBuf>,
        /// Private endpoint descriptor for one outbound user-operated relay candidate.
        #[arg(long, required_if_eq("carrier", "relay"))]
        relay_descriptor: Option<PathBuf>,
        /// Explicitly authorize listening beyond loopback.
        #[arg(long, required_if_eq("carrier", "secure-websocket"), action = clap::ArgAction::SetTrue)]
        authorize_network: bool,
    },
}

#[derive(Debug, Subcommand)]
pub(crate) enum CarrierCommand {
    /// Report the exact reviewed carriers available for one selected target.
    Availability {
        /// One or more reviewed carrier descriptor documents for the selected target.
        #[arg(required = true, num_args = 1..)]
        descriptors: Vec<PathBuf>,
    },
    /// Copy the exact artifact without starting or writing a host.
    Download {
        descriptor: PathBuf,
        artifact: PathBuf,
        source: PathBuf,
        destination: PathBuf,
    },
    /// Install and start an exact body-bound native Host package locally.
    InstallNative {
        descriptor: PathBuf,
        artifact: PathBuf,
        source: PathBuf,
        /// Durable local host state retained across service restarts.
        #[arg(long)]
        state_dir: PathBuf,
        /// Explicitly authorize installation and service start on this machine.
        #[arg(long, required = true, action = clap::ArgAction::SetTrue)]
        authorize_install: bool,
    },
    /// Flash an exact body-bound RP2040 UF2 to one confirmed BOOTSEL volume.
    FlashUf2 {
        descriptor: PathBuf,
        artifact: PathBuf,
        source: PathBuf,
        /// Mounted RP2040 BOOTSEL volume containing INFO_UF2.TXT.
        volume: PathBuf,
        /// Repeat the exact mounted volume path to prevent ambiguous device selection.
        #[arg(long)]
        confirm_volume: String,
        /// Explicitly authorize writing firmware to the confirmed microcontroller.
        #[arg(long, required = true, action = clap::ArgAction::SetTrue)]
        authorize_flash: bool,
    },
    /// Launch the exact artifact through the reviewed local VM profile.
    LaunchVm {
        descriptor: PathBuf,
        artifact: PathBuf,
        source: PathBuf,
        #[arg(long, required = true, action = clap::ArgAction::SetTrue)]
        authorize_launch: bool,
    },
    /// Serve an exact body-bound boot image over finite HTTP Boot.
    ServeHttpBoot {
        descriptor: PathBuf,
        artifact: PathBuf,
        source: PathBuf,
        /// Explicit network address to bind, such as 0.0.0.0:8080.
        #[arg(long)]
        bind: String,
        #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u16).range(1..=64))]
        maximum_requests: u16,
        #[arg(long, default_value_t = 600, value_parser = clap::value_parser!(u64).range(1..=3600))]
        timeout_seconds: u64,
        /// Explicitly authorize exposing this exact boot artifact on the selected network address.
        #[arg(long, required = true, action = clap::ArgAction::SetTrue)]
        authorize_serve: bool,
    },
    /// Destructively write and verify one explicitly confirmed removable device.
    WriteRemovable {
        descriptor: PathBuf,
        artifact: PathBuf,
        source: PathBuf,
        destination: PathBuf,
        #[arg(long)]
        confirm_destination: String,
        #[arg(long, required = true, action = clap::ArgAction::SetTrue)]
        authorize_write: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub(crate) enum RendezvousCarrier {
    /// Local browser WebSocket Line.
    Websocket,
    /// Explicit TLS-authenticated WebSocket Line on a selected network endpoint.
    SecureWebsocket,
    /// Newline-framed serial stream on standard input and output.
    Serial,
    /// Outbound end-to-end protected Line through a user-operated relay.
    Relay,
}

/// One explicitly selected durable Todo checkpoint residence for this Host.
#[derive(Debug, Default, Args)]
pub(crate) struct InstalledTodoCheckpointOptions {
    /// Existing directory selected as the Todo checkpoint residence.
    #[arg(long, conflicts_with = "without_selected_todo_checkpoint")]
    pub(crate) selected_todo_checkpoint_root: Option<PathBuf>,
    /// Exact existing generation for an explicit second-Host or rejoin selection.
    #[arg(long, requires = "selected_todo_checkpoint_root")]
    pub(crate) selected_todo_checkpoint_version: Option<String>,
    /// Remove the retained Todo checkpoint selection on reinstall.
    #[arg(long, conflicts_with = "selected_todo_checkpoint_root")]
    pub(crate) without_selected_todo_checkpoint: bool,
}

#[derive(Debug, Subcommand)]
pub(crate) enum BodyCommand {
    #[cfg(target_os = "linux")]
    #[command(flatten)]
    Workset(crate::durable_host::workset_review::WorksetCommand),
    /// Archive the oldest execution receipts of a stopped installed Host.
    #[cfg(target_os = "linux")]
    ArchiveExecution {
        #[arg(long)]
        state_dir: PathBuf,
        /// Number of oldest live receipts to transfer to durable archive custody.
        #[arg(long)]
        receipts: usize,
        /// Commit only the index shown by the archive preview. Omit to preview.
        #[arg(long)]
        expected_index: Option<String>,
    },
    /// Rename an existing environmental Body through its signed Root transaction.
    Rename(crate::body_rename::Args),
    /// Write, save and reopen the installed owner's bounded text notebook.
    #[cfg(target_os = "linux")]
    Notebook {
        #[arg(long)]
        state_dir: PathBuf,
        #[command(subcommand)]
        command: NotebookCommand,
    },
    /// List current selectable local speakers and verified speech providers.
    SpeechOptions {
        /// Emit a bounded machine-readable observation; opens no speaker.
        #[arg(long)]
        json: bool,
    },
    /// Produce an exact spoken Mask Show from the installed owner's current Face.
    SpokenMask {
        #[arg(long)]
        state_dir: PathBuf,
        #[command(subcommand)]
        command: SpokenMaskCommand,
    },
    /// Serve one explicitly selected read-only local MCP Todo resource over stdio.
    Mcp {
        #[arg(long)]
        state_dir: PathBuf,
    },
    /// Wait for the installed owner's explicit single-action MCP selection.
    McpAction {
        #[arg(long)]
        state_dir: PathBuf,
    },
    /// Enter the birth encounter for a Host that does not yet belong to a Body.
    Birth {
        /// Use a terminal and nonvisual command input for the zero-Body Crèche.
        #[arg(long)]
        screen_free: bool,
        /// The installed Host whose current Boot owns the Birth encounter.
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[command(flatten)]
        speech: BirthSpeechOptions,
    },
    /// Reenter the installed owner's retained Body through nonvisual input.
    ScreenFree {
        /// Installed Host whose current Boot owns the retained Body.
        #[arg(long)]
        state_dir: Option<PathBuf>,
        #[command(flatten)]
        speech: BirthSpeechOptions,
    },
    /// Read the installed owner's exact current Body Face and Host advertisement.
    Face {
        #[arg(long)]
        state_dir: PathBuf,
        /// Emit the bounded machine-readable Face snapshot envelope.
        #[arg(long)]
        json: bool,
    },
    /// Own a retained Body on an installed Linux Host in the foreground.
    ///
    /// Run the installed product executable with its service stopped. Standard
    /// input/output carry bounded internal JSON control, not a terminal Mask.
    Own {
        /// Checked canonical Plot source; must match retained source on recovery.
        source: PathBuf,
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long, default_value = "My Body")]
        name: String,
    },
    /// Inspect the body retained by this installed host.
    #[command(hide = true)]
    Status {
        /// Installed durable host state that owns or has joined the body.
        #[arg(long)]
        state_dir: PathBuf,
        /// Emit bounded machine-readable Body, Host, Boot, and biography identity truth.
        #[arg(long)]
        json: bool,
    },
    /// Export a public contact once; closes its TLS listener and does not serve contacts.
    MemberContactExport {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        member_credential: PathBuf,
        #[arg(long)]
        route_bind: std::net::SocketAddr,
        #[arg(long)]
        route_url: String,
        #[arg(long)]
        route_tls_cert: PathBuf,
        #[arg(long)]
        route_tls_key: PathBuf,
        #[arg(long)]
        authorize_route: bool,
    },
    /// Explicitly install a selected original owner pin on a stopped joined member.
    MemberContact {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        descriptor: PathBuf,
        #[arg(long)]
        authorize_route: bool,
    },
    /// Explicitly prepare and export the original owner identity for member authentication.
    MemberCarrierReceiver {
        #[arg(long)]
        state_dir: PathBuf,
    },
    /// Start the retained Plot on the installed owner's current Host Boot.
    Start {
        #[arg(long)]
        state_dir: PathBuf,
        /// Finite execution deadline; the Play can be lulled earlier.
        #[arg(long, default_value_t = 300_000, value_parser = clap::value_parser!(u64).range(1..=900_000))]
        maximum_millis: u64,
        /// Explicitly admit one new Todo list under this Body before its first action.
        #[arg(long)]
        todo_new_list: Option<String>,
        /// Select one admitted member or an explicit protected TCP cohort for the retained workset.
        #[arg(long)]
        startup_member: Option<PathBuf>,
        /// Authorize the selected speaker to play the retained Startup Chime on this Wake.
        #[arg(long, conflicts_with_all = ["todo_new_list", "startup_member", "renewals"])]
        authorize_startup_chime: bool,
        /// Authorize the selected finite microphone on this local Wake.
        #[arg(long, conflicts_with_all = ["todo_new_list", "startup_member", "renewals"])]
        authorize_microphone_capture: bool,
        /// Additional finite Plays after confirmed deadline release on this Boot.
        #[arg(long, default_value_t = 0, value_parser = clap::value_parser!(u16).range(0..=96), conflicts_with = "todo_new_list")]
        renewals: u16,
    },
    /// Request that the current service-owned Body Play stop and lull.
    Lull {
        #[arg(long)]
        state_dir: PathBuf,
        /// Require custody room for the current outcome and one subsequent Play.
        #[arg(long)]
        reserve_next_play: bool,
    },
    /// Read the installed owner's live Face through the terminal Mask.
    Terminal {
        #[arg(long)]
        state_dir: PathBuf,
        /// Attach this terminal to the owner Host for an acknowledged Show and typed action.
        #[arg(long)]
        owner_show: bool,
        /// Join this fresh installed presentation Host through a pinned owner invitation.
        #[arg(long, conflicts_with = "owner_show")]
        invitation: Option<PathBuf>,
        #[arg(long, requires = "invitation")]
        authorize_join: bool,
    },
    /// Issue one bounded invitation from the body owned by this installed host.
    Invite {
        /// Installed durable host state that owns the body.
        #[arg(long)]
        state_dir: PathBuf,
        /// Invitation lifetime; never exceeds the architectural maximum.
        #[arg(long, default_value_t = 600, value_parser = clap::value_parser!(u64).range(1..=600))]
        ttl_seconds: u64,
        /// Exact network socket for one finite authenticated owner route.
        #[arg(long)]
        route_bind: Option<std::net::SocketAddr>,
        /// Public `wss://` URL carried by the routed invitation.
        #[arg(long)]
        route_url: Option<String>,
        /// TLS certificate whose exact leaf digest authenticates the owner endpoint.
        #[arg(long)]
        route_tls_cert: Option<PathBuf>,
        /// TLS private key for the finite owner route.
        #[arg(long)]
        route_tls_key: Option<PathBuf>,
        /// Explicitly authorize exposing this one-invitation admission route.
        #[arg(long, action = clap::ArgAction::SetTrue)]
        authorize_route: bool,
        /// Prepare the route for the owner's next invitation, including a Crèche Seed.
        /// This binds transport now without issuing a separate invitation.
        #[arg(long, requires_all = ["route_bind", "route_url", "route_tls_cert", "route_tls_key", "authorize_route"])]
        prepare: bool,
    },
    /// Explicitly withdraw one member's attachment, preserving its Part and keys.
    MemberLeave {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        member_credential: PathBuf,
        #[arg(long)]
        authorize_leave: bool,
    },
    /// Return an existing member using its private continuity key and actual running Boot.
    Return {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        descriptor: PathBuf,
        #[arg(long)]
        authorize_return: bool,
        /// Recover and retire an exact recording attempt previously sent to the Owner.
        #[arg(long, requires = "authorize_return")]
        recover_recording: bool,
    },
    /// Expose a pinned TLS return entrance for one retained member.
    MemberRoute {
        #[arg(long)]
        state_dir: PathBuf,
        #[arg(long)]
        member_credential: PathBuf,
        /// Finite route lifetime, or each resolved encounter's lifetime in standing mode.
        #[arg(long, default_value_t = 600, value_parser = clap::value_parser!(u64).range(1..=600))]
        ttl_seconds: u64,
        /// Keep serving contact resolution and finite authenticated member sessions.
        /// Emits a member-contact descriptor; requires explicit route authorization.
        #[arg(long, requires = "authorize_route")]
        standing_contact: bool,
        #[arg(long)]
        route_bind: std::net::SocketAddr,
        #[arg(long)]
        route_url: String,
        #[arg(long)]
        route_tls_cert: PathBuf,
        #[arg(long)]
        route_tls_key: PathBuf,
        #[arg(long)]
        authorize_route: bool,
    },
    /// Open one short-lived local window for this browser Host to join the installed owner.
    BrowserWindow {
        /// Installed Host state whose running service owns the Body.
        #[arg(long)]
        state_dir: PathBuf,
        /// Exact Host ID shown by the browser's "Join an owned Body" view.
        #[arg(long)]
        expected_host_id: String,
        /// JSON byte array copied from the browser for first admission; omit on return.
        #[arg(long)]
        new_host_verifying_key: Option<String>,
        /// Finite admission and presence window, at most one minute.
        #[arg(long, default_value_t = 60_000, value_parser = clap::value_parser!(u64).range(1000..=60_000))]
        maximum_millis: u64,
        /// Explicitly authorize the local loopback browser admission window.
        #[arg(long, required = true, action = clap::ArgAction::SetTrue)]
        authorize_window: bool,
    },
    /// Join the Body named by one routed portable invitation.
    Join {
        /// Routed invitation JSON path, or `-` to read it from standard input.
        invitation: PathBuf,
        /// Installed durable host state that will join the invited Body.
        #[arg(long)]
        state_dir: PathBuf,
        /// Explicitly authorize this Host to request and retain Body membership.
        #[arg(long, required = true, action = clap::ArgAction::SetTrue)]
        authorize_join: bool,
    },
    /// Accept one bounded invitation on this installed host and emit an admission request.
    #[command(hide = true)]
    Accept {
        /// Invitation JSON path, or `-` to read the exact document from standard input.
        invitation: PathBuf,
        /// Installed durable host state that will join the invited Body.
        #[arg(long)]
        state_dir: PathBuf,
        /// Explicitly authorize this host to request membership in the invited Body.
        #[arg(long, required = true, action = clap::ArgAction::SetTrue)]
        authorize_join: bool,
    },
    /// Admit one signed request into the body owned by this installed host.
    #[command(hide = true)]
    Admit {
        /// Admission-request JSON path, or `-` to read the exact document from standard input.
        request: PathBuf,
        /// Installed durable host state that owns the body.
        #[arg(long)]
        state_dir: PathBuf,
        /// Explicitly authorize adding the requested Host as a body Part.
        #[arg(long, required = true, action = clap::ArgAction::SetTrue)]
        authorize_admission: bool,
    },
    /// Retain the owner's exact admission receipt as this host's durable membership.
    #[command(hide = true)]
    CompleteJoin {
        /// Owner-issued `conduit.body/spawn-admission-receipt@1` document.
        receipt: PathBuf,
        #[arg(long)]
        state_dir: PathBuf,
        /// Explicitly authorize retaining membership in the admitted body.
        #[arg(long, required = true, action = clap::ArgAction::SetTrue)]
        authorize_membership: bool,
    },
}

#[cfg(test)]
mod public_surface_tests {
    use super::*;
    use clap::{CommandFactory, Parser};

    #[test]
    fn no_arguments_enters_conduit() {
        assert!(Cli::try_parse_from(["conduit"])
            .expect("bare product entrance parses")
            .command
            .is_none());
    }

    #[test]
    fn screen_free_birth_is_an_explicit_product_entrance() {
        assert!(matches!(
            Cli::try_parse_from(["conduit", "body", "birth", "--screen-free"])
                .expect("screen-free Birth parses")
                .command,
            Some(Command::Body {
                command: Some(BodyCommand::Birth {
                    screen_free: true,
                    ..
                })
            })
        ));
        assert!(matches!(
            Cli::try_parse_from(["conduit", "body", "birth"])
                .expect("browser Birth remains default")
                .command,
            Some(Command::Body {
                command: Some(BodyCommand::Birth {
                    screen_free: false,
                    ..
                })
            })
        ));
    }

    #[test]
    fn speaker_output_requires_one_explicit_device_and_provider() {
        assert!(matches!(
            Cli::try_parse_from(["conduit", "body", "speech-options", "--json"])
                .unwrap()
                .command,
            Some(Command::Body {
                command: Some(BodyCommand::SpeechOptions { json: true })
            })
        ));
        assert!(
            Cli::try_parse_from(["conduit", "body", "birth", "--screen-free", "--speak"]).is_err()
        );
        assert!(Cli::try_parse_from([
            "conduit",
            "body",
            "birth",
            "--screen-free",
            "--speaker-card",
            "sofhdadsp",
        ])
        .is_err());
        let selected = Cli::try_parse_from([
            "conduit",
            "body",
            "birth",
            "--screen-free",
            "--speak",
            "--speaker-card",
            "sofhdadsp",
            "--speaker-device",
            "0",
            "--speech-executable",
            "/usr/bin/espeak-ng",
            "--speech-data",
            "/usr/lib/espeak-ng-data",
            "--speech-engine",
            "/usr/lib/libespeak-ng.so.1",
            "--speech-language-coverage",
            "coverage.native",
        ])
        .unwrap();
        assert!(matches!(
            selected.command,
            Some(Command::Body {
                command: Some(BodyCommand::Birth {
                    speech: BirthSpeechOptions { speak: true, .. },
                    ..
                })
            })
        ));
        let retained = Cli::try_parse_from([
            "conduit",
            "body",
            "screen-free",
            "--speak",
            "--speaker-card",
            "sofhdadsp",
            "--speaker-device",
            "0",
            "--speech-executable",
            "/usr/bin/espeak-ng",
            "--speech-data",
            "/usr/lib/espeak-ng-data",
            "--speech-engine",
            "/usr/lib/libespeak-ng.so.1",
            "--speech-language-coverage",
            "coverage.native",
        ])
        .unwrap();
        assert!(matches!(
            retained.command,
            Some(Command::Body {
                command: Some(BodyCommand::ScreenFree {
                    speech: BirthSpeechOptions { speak: true, .. },
                    ..
                })
            })
        ));
    }

    #[test]
    fn public_help_names_intent_not_retired_shells_or_protocol_phases() {
        let help = Cli::command().render_long_help().to_string();
        for entrance in [
            "run", "check", "fmt", "expand", "diagram", "inspect", "body", "host",
        ] {
            assert!(help.contains(entrance), "missing {entrance} in:\n{help}");
        }
        for retired in ["creche", "patchbay", "copy", "rendezvous-relay"] {
            assert!(
                !help.contains(retired),
                "retired {retired} remains in:\n{help}"
            );
        }
    }

    #[test]
    fn body_host_and_schema_driven_inspection_parse_without_status_ceremony() {
        assert!(matches!(
            Cli::try_parse_from(["conduit", "body"])
                .expect("bare body inspection parses")
                .command,
            Some(Command::Body { command: None })
        ));
        assert!(matches!(
            Cli::try_parse_from(["conduit", "host"])
                .expect("bare host inspection parses")
                .command,
            Some(Command::Host { command: None })
        ));
        assert!(matches!(
            Cli::try_parse_from(["conduit", "inspect", "run.json"])
                .expect("artifact inspection parses")
                .command,
            Some(Command::Inspect { thing, .. }) if thing == std::path::Path::new("run.json")
        ));
    }

    #[test]
    fn body_help_exposes_joining_intent_without_protocol_phases() {
        let mut body = Cli::command()
            .find_subcommand("body")
            .expect("body command")
            .clone();
        let help = body.render_long_help().to_string();
        for entrance in ["birth", "invite", "join"] {
            assert!(help.contains(entrance), "missing {entrance} in:\n{help}");
        }
        for phase in ["accept", "admit", "complete-join", "status"] {
            assert!(
                !help.contains(&format!("\n  {phase}")),
                "hidden phase {phase} leaked in:\n{help}"
            );
        }
    }

    #[test]
    fn source_expansion_is_a_public_human_and_machine_entrance() {
        assert!(matches!(
            Cli::try_parse_from(["conduit", "expand", "example.conduit"])
                .expect("human source expansion parses")
                .command,
            Some(Command::Expand { plot, json: false }) if plot == std::path::Path::new("example.conduit")
        ));
        assert!(matches!(
            Cli::try_parse_from(["conduit", "expand", "example.conduit", "--json"])
                .expect("machine source expansion parses")
                .command,
            Some(Command::Expand { json: true, .. })
        ));
    }

    #[test]
    fn plot_diagram_defaults_to_svg_and_accepts_mermaid() {
        assert!(matches!(
            Cli::try_parse_from(["conduit", "diagram", "example.conduit"])
                .expect("diagram parses")
                .command,
            Some(Command::Diagram {
                format: DiagramFormat::Svg,
                output: None,
                ..
            })
        ));
        assert!(matches!(
            Cli::try_parse_from([
                "conduit",
                "diagram",
                "example.conduit",
                "--format",
                "mermaid",
                "--output",
                "example.mmd",
            ])
            .expect("Mermaid diagram parses")
            .command,
            Some(Command::Diagram {
                format: DiagramFormat::Mermaid,
                output: Some(_),
                ..
            })
        ));
    }

    #[test]
    fn host_install_and_service_are_public_while_protocol_stages_stay_hidden() {
        let host_help = HostCommand::augment_subcommands(clap::Command::new("host"))
            .render_long_help()
            .to_string();
        assert!(host_help.contains("install"));
        assert!(host_help.contains("service"));
        for hidden in ["obtain", "carry"] {
            assert!(
                !host_help.contains(hidden),
                "hidden {hidden} leaked in:\n{host_help}"
            );
        }
        let service_help = HostServiceCommand::augment_subcommands(clap::Command::new("service"))
            .render_long_help()
            .to_string();
        assert!(service_help.contains("install"));
        assert!(!service_help.contains("own-body"));
        assert!(matches!(
            Cli::try_parse_from([
                "conduit",
                "host",
                "install",
                "hosted/linux",
                "--catalog",
                "catalog.json",
                "--catalog-id",
                "stable",
                "--mirror",
                "mirror",
                "--cache",
                "cache",
                "--carrier-descriptor",
                "native.json",
                "--dry-run",
            ])
            .expect("host install dry-run parses")
            .command,
            Some(Command::Host {
                command: Some(HostCommand::Install { dry_run: true, .. })
            })
        ));
    }
    #[test]
    fn service_install_only_skips_start_when_explicitly_requested() {
        for (extra, expected) in [(None, false), (Some("--no-start"), true)] {
            let mut args = vec![
                "conduit",
                "host",
                "service",
                "install",
                "release.json",
                "--state-dir",
                "state",
            ];
            args.extend(extra);
            assert!(matches!(Cli::try_parse_from(args).unwrap().command,
                Some(Command::Host { command: Some(HostCommand::Service {
                    command: HostServiceCommand::Install { no_start, .. }
                }) }) if no_start == expected));
        }
    }

    #[test]
    fn service_install_selection_requires_complete_explicit_equipment() {
        let base = [
            "conduit",
            "host",
            "service",
            "install",
            "release.json",
            "--state-dir",
            "state",
        ];
        assert!(Cli::try_parse_from(base.iter().copied().chain(["--selected-speech"])).is_err());
        assert!(
            Cli::try_parse_from(base.iter().copied().chain(["--speaker-card", "card"])).is_err()
        );
        let selected = base.iter().copied().chain([
            "--selected-speech",
            "--speaker-card",
            "card",
            "--speaker-device",
            "0",
            "--speech-executable",
            "/bin/espeak-ng",
            "--speech-data",
            "/data/espeak-ng-data",
            "--speech-engine",
            "/lib/libespeak-ng.so.1",
            "--speech-language-coverage",
            "coverage.native",
        ]);
        assert!(matches!(
            Cli::try_parse_from(selected).unwrap().command,
            Some(Command::Host {
                command: Some(HostCommand::Service {
                    command: HostServiceCommand::Install {
                        speech: InstalledSpeechOptions {
                            selected_speech: true,
                            ..
                        },
                        ..
                    }
                })
            })
        ));
        assert!(Cli::try_parse_from(
            base.iter()
                .copied()
                .chain(["--without-selected-speech", "--selected-speech"])
        )
        .is_err());
    }

    #[test]
    fn service_install_model_requires_exact_endpoint_and_memory() {
        let base = [
            "conduit",
            "host",
            "service",
            "install",
            "release.json",
            "--state-dir",
            "state",
        ];
        assert!(
            Cli::try_parse_from(base.iter().copied().chain(["--selected-model", "local"])).is_err()
        );
        assert!(Cli::try_parse_from(
            base.iter()
                .copied()
                .chain(["--model-endpoint", "http://127.0.0.1:11434"])
        )
        .is_err());
        let selected = base.iter().copied().chain([
            "--selected-model",
            "local",
            "--model-endpoint",
            "http://127.0.0.1:11434",
            "--model-memory-mib",
            "2048",
        ]);
        assert!(matches!(
            Cli::try_parse_from(selected).unwrap().command,
            Some(Command::Host {
                command: Some(HostCommand::Service {
                    command: HostServiceCommand::Install {
                        model: InstalledModelOptions {
                            selected_model: Some(_),
                            model_memory_mib: Some(2048),
                            ..
                        },
                        ..
                    }
                })
            })
        ));
        assert!(Cli::try_parse_from(base.iter().copied().chain([
            "--without-selected-model",
            "--selected-model",
            "local",
            "--model-endpoint",
            "http://127.0.0.1:11434",
            "--model-memory-mib",
            "2048",
        ]))
        .is_err());
    }

    #[test]
    fn service_install_todo_checkpoint_requires_explicit_root_for_existing_version() {
        let base = [
            "conduit",
            "host",
            "service",
            "install",
            "release.json",
            "--state-dir",
            "state",
        ];
        assert!(Cli::try_parse_from(
            base.iter()
                .copied()
                .chain(["--selected-todo-checkpoint-version", &"11".repeat(32),])
        )
        .is_err());
        let parsed = Cli::try_parse_from(base.iter().copied().chain([
            "--selected-todo-checkpoint-root",
            "/existing/checkpoint",
            "--selected-todo-checkpoint-version",
            &"11".repeat(32),
        ]))
        .unwrap();
        assert!(matches!(
            parsed.command,
            Some(Command::Host {
                command: Some(HostCommand::Service {
                    command: HostServiceCommand::Install {
                        todo_checkpoint: InstalledTodoCheckpointOptions {
                            selected_todo_checkpoint_root: Some(_),
                            ..
                        },
                        ..
                    }
                })
            })
        ));
        assert!(Cli::try_parse_from(base.iter().copied().chain([
            "--selected-todo-checkpoint-root",
            "/existing/checkpoint",
            "--without-selected-todo-checkpoint",
        ]))
        .is_err());
    }
}

#[cfg(test)]
#[path = "cli/member_route.rs"]
mod member_route_tests;
