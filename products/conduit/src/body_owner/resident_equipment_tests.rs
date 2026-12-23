//! Prepare and reopen selected resident equipment from a temporary installation.
use super::*;
pub(super) fn prepare(
    config: StdHostConfig,
    root: &std::path::Path,
    weather: &std::net::TcpListener,
) -> StdHost {
    use crate::{
        cli::{Cli, Command, HostCommand, HostServiceCommand},
        durable_host::{
            read_installation, selected_host_configuration, selected_model, write_json_atomic,
        },
    };
    use clap::Parser;
    let cli = Cli::try_parse_from([
        "conduit",
        "host",
        "service",
        "install",
        "release.json",
        "--state-dir",
        "fixture",
        "--selected-model",
        &std::env::var("CONDUIT_PROOF_OLLAMA_MODEL").unwrap(),
        "--model-endpoint",
        &std::env::var("CONDUIT_PROOF_OLLAMA").unwrap(),
        "--model-memory-mib",
        "4096",
        "--model-profile",
        "stream-generate-turns",
    ])
    .unwrap();
    let Some(Command::Host {
        command:
            Some(HostCommand::Service {
                command: HostServiceCommand::Install { model, .. },
            }),
    }) = cli.command
    else {
        panic!("installed model options")
    };
    let selected_model::Change::Replace(selection) = selected_model::change(model).unwrap() else {
        panic!("explicit model selection")
    };
    let source = include_str!("../../../../targets/std/profiles/linux-ambient.host.conduit")
        .replace(
            "127.0.0.1:18309",
            &weather.local_addr().unwrap().to_string(),
        );
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
    let template = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let source = crate::durable_host::selected_host_configuration::construction::source_for_offer(
        &template,
        selection.reviewed_offer(),
        true,
    )
    .unwrap();
    let checked = check_host_configuration(
        parse_host_configuration_conduit(&source).unwrap(),
        &catalog,
        &packages,
    )
    .unwrap();
    let (image, _) = build_default_host_image(
        checked.profile().clone(),
        &catalog,
        &packages,
        &BuildInputs {
            source_identity: "fixture/resident-conversation".into(),
            toolchain_available: true,
        },
    )
    .unwrap();

    let path = root.join("installation.json");
    let mut installation = read_installation(&path).unwrap();
    installation.selected_model = Some(*selection);
    write_json_atomic(&path, &installation).unwrap();
    let host_source = root.join("resident.host.conduit");
    let host_image = root.join("resident.image.json");
    fs::write(&host_source, source).unwrap();
    fs::write(&host_image, serde_json::to_vec(&image).unwrap()).unwrap();
    selected_host_configuration::configure_with_image(
        root,
        Some(&host_source),
        false,
        Some(&host_image),
    )
    .unwrap();
    reopen(config, root)
}

pub(super) fn reopen(config: StdHostConfig, root: &std::path::Path) -> StdHost {
    let installed =
        crate::durable_host::read_installation(&root.join("installation.json")).unwrap();
    installed
        .selected_host_configuration
        .as_ref()
        .unwrap()
        .initialize_image(
            config,
            Some((root, &installed)),
            #[cfg(feature = "native-display")]
            None,
            #[cfg(feature = "native-display")]
            None,
        )
        .unwrap()
}
