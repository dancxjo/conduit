//! Route the installed browser proof without compiling firmware tooling.
use clap::Parser;

#[path = "../../xtask/src/commands/body/installed_patchbay.rs"]
mod installed_patchbay;

#[derive(Parser)]
#[command(name = "cargo xtask make body prove-installed-patchbay")]
struct Arguments {
    #[command(flatten)]
    proof: installed_patchbay::ProofArgs,
    #[arg(long)]
    dry_run: bool,
    #[arg(long)]
    quiet: bool,
    #[arg(long)]
    json: bool,
    #[arg(long)]
    locked: bool,
}

pub(super) fn run(arguments: &[String]) -> Option<Result<(), Box<dyn std::error::Error>>> {
    let command_start = arguments.iter().position(|arg| {
        !matches!(
            arg.as_str(),
            "--dry-run" | "--quiet" | "--json" | "--locked"
        )
    })?;
    let [make, body, proof, options @ ..] = &arguments[command_start..] else {
        return None;
    };
    if make != "make" || body != "body" || proof != "prove-installed-patchbay" {
        return None;
    }
    let command = std::iter::once(proof)
        .chain(&arguments[..command_start])
        .chain(options);
    let args = Arguments::parse_from(command);
    Some(installed_patchbay::run(args.proof, args.dry_run))
}
