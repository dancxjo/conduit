//! Real selected-provider preflight on a disposable installation. No Play.
use super::*;
use crate::durable_host as installed;
use conduit_body::{Body, BodyBiographyEvidence, BodyMembership};
use std::fs;

const TEMPLATE: &str =
    include_str!("../../../../../targets/std/profiles/linux-ambient.host.conduit");
const CHAT: &str = include_str!("../../../../../plots/live-conversation/main.conduit");

fn with_owner(change: selected_model::Change, check_owner: impl FnOnce(&Path, &Body)) {
    let (manifest, root) = installed::tests::fixture();
    let mut installation = installed::install_configured(
        &manifest,
        &root,
        installed::selected_speech::Change::Preserve,
        change,
    )
    .unwrap();
    let body = Body::born(
        "source/fixture".into(),
        "checked/fixture".into(),
        1,
        "sign/born".into(),
    )
    .unwrap();
    let evidence = BodyBiographyEvidence::born(
        body.clone(),
        BodyMembership::new(body.body_id.clone()).unwrap(),
        "Fixture".into(),
    )
    .unwrap();
    let biography = root.join("body/biography.json");
    fs::create_dir_all(biography.parent().unwrap()).unwrap();
    let bytes = serde_json::to_vec(&evidence).unwrap();
    fs::write(&biography, &bytes).unwrap();
    installation.body_state = Some(installed::BodyBinding {
        body_id: body.body_id.as_str().into(),
        biography_path: biography.display().to_string(),
        biography_sha256: installed::digest(&bytes),
    });
    installed::write_json_atomic(&root.join("installation.json"), &installation).unwrap();
    check_owner(&root, &body);
    assert_eq!(fs::read(biography).unwrap(), bytes);
    fs::remove_dir_all(root.parent().unwrap()).unwrap();
}

fn configure_image(root: &Path, source: &str) {
    let checked = check(source).unwrap();
    let (_, bytes) = conduit_host_make::build_default_host_image(
        checked.profile().clone(),
        &conduit_workspace_make::catalog(),
        &conduit_workspace_make::package_set(),
        &conduit_host_make::BuildInputs {
            source_identity: "fixture/owner-preparation".into(),
            toolchain_available: true,
        },
    )
    .unwrap();
    let config = root.join("fixture.host.conduit");
    let image = root.join("image.json");
    fs::write(&config, source).unwrap();
    fs::write(&image, bytes).unwrap();
    configure_with_image(root, Some(&config), false, Some(&image)).unwrap();
}

fn run(root: &Path, body: &Body, prepare: bool) -> Result<(), String> {
    installed::ambient_owner_upgrade::migrate(
        root,
        body.body_id.as_str(),
        body.workload_revision,
        prepare,
        false,
    )
}

#[test]
fn resident_preparation_refuses_unpaired_model_and_preserves_migration_guard() {
    with_owner(
        selected_model::Change::Replace(Box::new(selected_model::fixture_retained_selection())),
        |root, body| {
            configure_image(root, TEMPLATE);
            let installation = root.join("installation.json");
            let before = fs::read(&installation).unwrap();
            let refusal = installed::workset_review::WorksetCommand::InstallResidentChat {
                state_dir: root.to_owned(),
                expected_body: body.body_id.as_str().into(),
                expected_workload_revision: body.workload_revision,
            }
            .run()
            .unwrap_err();
            assert!(refusal.contains("stream-generate-turns"), "{refusal}");
            let refusal = run(root, body, true).unwrap_err();
            assert!(refusal.contains("must both select the model"), "{refusal}");
            assert!(run(root, body, false)
                .unwrap_err()
                .contains("exact retained owner"));
            assert_eq!(fs::read(installation).unwrap(), before);
        },
    );
}

#[test]
#[ignore = "requires an explicitly selected live Ollama provider"]
fn resident_preparation_reopens_streaming_image_and_places_chat() {
    let change = selected_model::change(InstalledModelOptions {
        selected_model: Some(std::env::var("CONDUIT_PROOF_OLLAMA_MODEL").unwrap()),
        model_endpoint: Some(std::env::var("CONDUIT_PROOF_OLLAMA").unwrap()),
        model_memory_mib: Some(4608),
        model_profiles: vec![LocalModelKindProfile::StreamGenerateTurns],
        ..Default::default()
    })
    .unwrap();
    let selected_model::Change::Replace(selection) = &change else {
        panic!()
    };
    let source =
        source_for_offer(&check(TEMPLATE).unwrap(), selection.reviewed_offer(), true).unwrap();
    with_owner(change, |root, body| {
        configure_image(root, &source);
        let installation = root.join("installation.json");
        let before = fs::read(&installation).unwrap();
        run(root, body, true).unwrap();
        assert!(run(root, body, false)
            .unwrap_err()
            .contains("exact retained owner"));
        let (_, runtime) = installed::runtime_preparation::prepare_runtime(root).unwrap();
        let chat = crate::plot_source::parse(CHAT)
            .unwrap()
            .expand_named_for_authoring("resident-chat-turns")
            .unwrap();
        conduit_planner::default_expanded_placements(
            &chat.expanded,
            &[runtime.truth().advertisement],
        )
        .unwrap();
        assert_eq!(fs::read(installation).unwrap(), before);
    });
}
