//! A temporary owner journal and a real explicitly selected model. No live installation writes.
use super::*;
use conduit_host_make::{
    build_default_host_image, check_host_configuration, parse_host_configuration_conduit,
    BuildInputs,
};
use conduit_std_host::{
    hosted_local_model::{resource_offers, HostedLocalModelAdapter},
    StdHost, StdHostConfig,
};
use conduit_std_offers::installed_model as model;
use std::time::{Duration, Instant};

fn prepare(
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
    let adapter = selection.initialize().unwrap();
    let offer = adapter.offer();
    let mut equipment = format!(
        "  base = {{kind: {:?}, implementation: {:?}, initialization: {{model_content_identity: {:?}}}}}\n  capability = {{kind: {:?}, pinned_implementation: {:?}}}\n",
        model::BASE, model::LOCAL_MODEL_IMPLEMENTATION, offer.identity.model_content_identity,
        model::LLM_STREAM_GENERATE_TURNS_KIND, model::LOCAL_MODEL_IMPLEMENTATION,
    );
    for resource in resource_offers(&offer.limits) {
        let scale = match resource.class_id.as_str() {
            model::LOCAL_MODEL_MEMORY_RESOURCE => 1024 * 1024,
            model::LOCAL_MODEL_QUEUE_KIB_RESOURCE => 1024,
            _ => 1,
        };
        equipment.push_str(&format!(
            "  need = {{id: {:?}, class: {:?}, slots: {}, bytes: {}}}\n",
            resource.pool_id.as_str(),
            resource.class_id.as_str(),
            resource.capacity_units,
            u64::from(resource.capacity_units) * scale
        ));
    }
    for capability in conduit_std_offers::resident_chat_processing_offers()
        .into_iter()
        .chain([
            conduit_std_offers::resident_chat_face_offer(),
            conduit_std_offers::body_conversation_context_std_offer(),
        ])
    {
        equipment.push_str(&format!(
            "  capability = {{kind: {:?}, pinned_implementation: {:?}}}\n",
            capability.kind_id.as_str(),
            capability.implementation.implementation_id.as_str()
        ));
    }
    let source = include_str!("../../../../targets/std/profiles/linux-ambient.host.conduit")
        .replace(
            "127.0.0.1:18309",
            &weather.local_addr().unwrap().to_string(),
        )
        .replace("slots: 1, bytes: 1}", "slots: 2, bytes: 2}")
        .replace("  limits =", &format!("{equipment}  limits ="));
    let catalog = conduit_workspace_make::catalog();
    let packages = conduit_workspace_make::package_set();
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
    drop(adapter);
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
    let installed = read_installation(&path).unwrap();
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

#[test]
#[ignore = "requires explicitly selected Ollama equipment"]
fn three_residents_share_one_owner_wake() {
    let (root, prior) = fixture();
    let retained = prior.session.evidence().clone();
    let config = StdHostConfig {
        host_id: prior.host.advertisement().host_id.clone(),
        boot_id: "boot/three-residents".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    };
    drop(prior);
    let weather = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    weather.set_nonblocking(true).unwrap();
    let host = prepare(config, &root, &weather);
    let mut owner = Owner::resume(host, retained.clone()).unwrap();
    owner.restore_execution(&root).unwrap();
    let plots = [
        (
            include_str!("../../../../plots/ambient-home/main.conduit"),
            "ambient-resident",
        ),
        (
            include_str!("../../../../plots/patchbay/main.conduit"),
            "patchbay",
        ),
        (
            include_str!("../../../../plots/live-conversation/main.conduit"),
            "resident-chat-turns",
        ),
    ]
    .map(|(text, entry)| {
        let source = crate::plot_source::parse(text).unwrap();
        let expanded = source.expand_named_for_authoring(entry).unwrap();
        (source, expanded)
    });
    let sources = plots.each_ref().map(|(source, plot)| (source, plot));
    owner
        .commit_ready_workset_revision(&root, &retained, &sources)
        .unwrap();
    let current = state::load(&root).unwrap().unwrap();
    assert_eq!(current.body_id, retained.body_id);
    assert_eq!(current.body.workset.len(), 3);
    let mut worker = owner.start_service_run(&root, 30_000, false, 0).unwrap();
    let until = Instant::now() + Duration::from_secs(40);
    let mut started = false;
    while !worker.progress(&mut owner, &root).unwrap() {
        if let Ok((stream, _)) = weather.accept() {
            drop(stream);
        }
        if !started
            && owner.runtime_chat.is_some()
            && owner.runtime_patchbay.is_some()
            && owner.current_home_fragment().is_some()
            && owner.current_chat_contribution().unwrap().is_some()
        {
            let face = owner.local_face_snapshot().unwrap();
            assert!(face
                .actions
                .iter()
                .any(|action| action.identity == conduit_chat::CHAT_SEND_ACTION
                    && action.availability.is_available()));
            assert!(face
                .properties
                .iter()
                .any(|property| property.name == "local-time"));
            let active = owner.session.realization().unwrap();
            assert_eq!(active.plan.plots.len(), 3);
            assert!(active.play.is_some());
            started = true;
            worker.request_lull().unwrap();
        }
        assert!(Instant::now() < until);
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(started, "{:?}", owner.last_execution);
    assert!(owner.session.realization().is_none());
    assert!(owner.runtime_chat.is_none() && owner.runtime_patchbay.is_none());
    assert_eq!(
        state::load(&root).unwrap().unwrap().body.state,
        BodyState::Lulled
    );
    fs::remove_dir_all(root).unwrap();
}
