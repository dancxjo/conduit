use super::*;
use conduit_language::{
    LanguageCoverage, LanguageExternalIdentity, LanguageId, LanguageMappingDeclaration,
};
use conduit_plot::rust_binding::BoundedSequence;
use std::{fs, os::unix::fs::PermissionsExt};

fn fixture() -> (PathBuf, BaseInitialization) {
    let root = std::env::temp_dir().join(format!(
        "conduit-checked-whisper-{}",
        super::super::super::fresh_identity("fixture", "recognition").replace('/', "-")
    ));
    fs::create_dir(&root).unwrap();
    let exe = root.join("whisper-cli");
    // Any attempted recognition would leave this marker; initialization must not spawn.
    fs::write(
        &exe,
        format!(
            "#!/bin/sh\ntouch '{}'\nexit 99\n",
            root.join("spawned").display()
        ),
    )
    .unwrap();
    fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
    let model = root.join("model.bin");
    fs::write(&model, b"bounded recognition fixture").unwrap();
    let d = WhisperDiscovery::inspect(&exe, &model).unwrap();
    let language = LanguageId::new("language/english".into()).unwrap();
    let mapping = LanguageMappingDeclaration::new(
        LanguageExternalIdentity::new(d.provider_identity(), "en".into()).unwrap(),
        language.clone(),
        None,
    )
    .unwrap();
    let coverage = LanguageCoverage::new(
        d.provider_identity(),
        BoundedSequence::try_from_iter([language]).unwrap(),
        BoundedSequence::try_from_iter([mapping]).unwrap(),
        "fixture@1".into(),
        BoundedSequence::try_from_iter([]).unwrap(),
        false,
    )
    .unwrap();
    let coverage = coverage.encode().unwrap();
    let coverage_file = root.join("coverage.native");
    fs::write(&coverage_file, &coverage).unwrap();
    let init = serde_json::from_value(serde_json::json!({
        "executable":exe,"executable_sha256":d.executable_sha256,
        "model":model,"model_sha256":d.model_sha256,"model_bytes":d.model_bytes,
        "language_coverage":coverage_file,"language_coverage_sha256":super::super::super::digest(&coverage).trim_start_matches("sha256:"),
        "threads":1,"timeout_milliseconds":2000
    })).unwrap();
    (root, init)
}
fn source(init: BaseInitialization) -> String {
    let mut configuration = conduit_host_make::parse_host_configuration_conduit(include_str!(
        "../../../../../../targets/std/profiles/linux-computer.host.conduit"
    ))
    .unwrap();
    configuration
        .bases
        .push(conduit_host_make::ConfigurationBase {
            kind: "speech/recognizer".into(),
            implementation: Some(conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION.into()),
            implementations: vec![],
            initialization: Some(init),
        });
    conduit_host_make::canonical_host_configuration_conduit(&configuration).unwrap()
}
#[test]
fn checked_recognizer_is_exact_and_initializes_without_spawning_or_capture() {
    let (root, init) = fixture();
    let first =
        super::super::Selection::from_source(&source(init.clone()), "std/x86_64/computer").unwrap();
    let mut host = conduit_std_host::StdHost::new_with_config(conduit_std_host::StdHostConfig {
        host_id: "host/checked-recognition".into(),
        boot_id: "boot/checked-recognition".into(),
        offer_generation: conduit_core::OfferGeneration(1),
    });
    first.attach_to_fresh_host(&mut host).unwrap();
    let ad = host.advertisement();
    // Checked name and recognizer initialization each advance the offer.
    assert_eq!(ad.offer_generation, conduit_core::OfferGeneration(3));
    assert_eq!(ad.bases.len(), 1);
    assert_eq!(ad.bases[0].lifecycle, conduit_core::BaseLifecycle::Ready);
    assert_eq!(ad.bases[0].capability_ids.len(), 1);
    assert!(ad.bases[0]
        .provider_instance_id
        .as_str()
        .starts_with("whisper/provider/"));
    assert_eq!(
        ad.resources
            .iter()
            .find(|p| p.pool_id.as_str() == "std/whisper-process")
            .unwrap()
            .capacity_units,
        1
    );
    assert!(!root.join("spawned").exists());
    let mut changed = init;
    changed
        .values
        .insert("threads".into(), serde_json::json!(2));
    let next =
        super::super::Selection::from_source(&source(changed), "std/x86_64/computer").unwrap();
    assert_ne!(first.configuration_id, next.configuration_id);
    drop(host);
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn checked_recognizer_refuses_unknown_unbounded_and_nonexact_declarations() {
    let (root, init) = fixture();
    for (key, value) in [
        ("threads", serde_json::json!(0)),
        ("timeout_milliseconds", serde_json::json!(120001)),
        ("model_bytes", serde_json::json!(0)),
        ("unexpected", serde_json::json!(1)),
        ("executable", serde_json::json!("whisper-cli")),
        ("model_sha256", serde_json::json!("unknown")),
    ] {
        let mut changed = init.clone();
        changed.values.insert(key.into(), value);
        assert!(
            super::super::Selection::from_source(&source(changed), "std/x86_64/computer").is_err(),
            "accepted {key}"
        );
    }
    let mut windows =
        conduit_host_make::parse_host_configuration_conduit(&source(init.clone())).unwrap();
    windows.target.machine = "windows-computer".into();
    windows.target.os = Some("windows".into());
    assert!(super::super::Selection::from_source(
        &conduit_host_make::canonical_host_configuration_conduit(&windows).unwrap(),
        "std/x86_64/windows-computer"
    )
    .is_err());
    let mut conflicting =
        conduit_host_make::parse_host_configuration_conduit(&source(init.clone())).unwrap();
    let mut duplicate = conflicting
        .bases
        .iter()
        .find(|b| b.kind == "speech/recognizer")
        .unwrap()
        .clone();
    duplicate
        .initialization
        .as_mut()
        .unwrap()
        .values
        .insert("threads".into(), serde_json::json!(2));
    conflicting.bases.push(duplicate);
    assert!(super::super::Selection::from_source(
        &conduit_host_make::canonical_host_configuration_conduit(&conflicting).unwrap(),
        "std/x86_64/computer"
    )
    .is_err());
    let mut declaration_only = init.clone();
    declaration_only.values.insert(
        "executable".into(),
        serde_json::json!(root.join("missing-executable")),
    );
    assert!(super::super::Selection::from_source(
        &source(declaration_only.clone()),
        "std/x86_64/computer"
    )
    .is_ok());
    assert!(initialize(&declaration_only).is_err());
    let mut changed = init;
    changed.values.remove("language_coverage_sha256");
    assert!(validate(&changed).is_err());
    assert!(!root.join("spawned").exists());
    fs::remove_dir_all(root).unwrap();
}
#[test]
fn changed_missing_or_foreign_recognition_equipment_never_spawns() {
    let (root, init) = fixture();
    let mut changed = init.clone();
    changed
        .values
        .insert("model_sha256".into(), serde_json::json!("a".repeat(64)));
    assert!(initialize(&changed).is_err());
    let mut changed = init.clone();
    changed.values.insert(
        "language_coverage_sha256".into(),
        serde_json::json!("b".repeat(64)),
    );
    assert!(initialize(&changed).is_err());
    fs::write(root.join("model.bin"), b"different model").unwrap();
    assert!(initialize(&init).is_err());
    let mut foreign = init.clone();
    let observed =
        WhisperDiscovery::inspect(root.join("whisper-cli"), root.join("model.bin")).unwrap();
    foreign.values.insert(
        "model_sha256".into(),
        serde_json::json!(observed.model_sha256),
    );
    foreign.values.insert(
        "model_bytes".into(),
        serde_json::json!(observed.model_bytes),
    );
    assert!(initialize(&foreign).err().unwrap().contains("Artifact"));

    fs::remove_file(root.join("whisper-cli")).unwrap();
    assert!(initialize(&init).is_err());
    assert!(!root.join("spawned").exists());
    fs::remove_dir_all(root).unwrap();
}

fn worker_image(context: bool) -> (PathBuf, super::super::Selection) {
    use conduit_host_make::{
        build_default_host_image, canonical_host_configuration_conduit,
        parse_host_configuration_conduit, BuildInputs, CapabilityIntent, ResourceBudget,
    };
    let (root, init) = fixture();
    let mut config = parse_host_configuration_conduit(
        &source(init).replace("clock/monotonic", "timer/monotonic"),
    )
    .unwrap();
    for (kind, implementation) in [
        ("time/tick", conduit_std_offers::TICK_IMPLEMENTATION),
        (
            "speech/recognize-clip",
            conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION,
        ),
    ] {
        config.capabilities.push(CapabilityIntent {
            kind: kind.into(),
            pinned_implementation: Some(implementation.into()),
        });
    }
    for (id, class, bytes) in [
        ("timer/main", "conduit.resource/timer-slot@1", 512),
        (
            "speech/whisper",
            conduit_std_offers::WHISPER_PROCESS_RESOURCE_CLASS,
            1,
        ),
    ] {
        config.resources.push(ResourceBudget {
            id: id.into(),
            class: class.into(),
            slots: 1,
            bytes,
        });
    }
    if context {
        let offer = conduit_std_offers::body_conversation_context_std_offer();
        config.capabilities.push(CapabilityIntent {
            kind: offer.kind_id.as_str().into(),
            pinned_implementation: Some(offer.implementation.implementation_id.as_str().into()),
        });
    }
    let mut selected = super::super::Selection::from_source(
        &canonical_host_configuration_conduit(&config).unwrap(),
        "std/x86_64/computer",
    )
    .unwrap();
    let checked = selected.checked().unwrap();
    assert!(worker_selection(&checked, true).is_err());
    selected.host_image = Some(
        build_default_host_image(
            checked.profile().clone(),
            &conduit_workspace_make::catalog(),
            &conduit_workspace_make::package_set(),
            &BuildInputs {
                source_identity: "fixture/recognition-worker".into(),
                toolchain_available: true,
            },
        )
        .unwrap()
        .0,
    );
    (root, selected)
}

#[test]
fn checked_headless_image_retains_the_original_recognizer_offer_without_spawning() {
    let (root, selected) = worker_image(false);
    let boot = || {
        selected.initialize_image(
            conduit_std_host::StdHostConfig {
                host_id: "host/recognition".into(),
                boot_id: "boot/recognition".into(),
                offer_generation: conduit_core::OfferGeneration(3),
            },
            None,
            #[cfg(all(target_os = "linux", feature = "native-display"))]
            None,
            #[cfg(all(target_os = "linux", feature = "native-display"))]
            None,
        )
    };
    let host = boot().unwrap();
    assert_eq!(
        host.advertisement().offer_generation,
        conduit_core::OfferGeneration(3)
    );
    assert!(host.advertisement().capabilities.iter().any(|cap| cap
        .implementation
        .implementation_id
        .as_str()
        == conduit_std_offers::WHISPER_CLIP_SPEECH_IMPLEMENTATION));
    drop(host);
    fs::write(root.join("model.bin"), b"changed").unwrap();
    assert!(boot().is_err());
    assert!(!root.join("spawned").exists());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn joined_worker_boot_binds_only_the_checked_member_credential() {
    use crate::durable_host;
    let (root, selected) = worker_image(true);
    let member = durable_host::startup_joined_fixture();
    durable_host::complete_startup_joined_fixture(&member).unwrap();
    let installed =
        durable_host::read_installation(&member.root.join("installation.json")).unwrap();
    assert!(installed.body_state.is_none());
    let credential = &member.receipt.credential;
    let boot = |host_id| {
        selected.initialize_image(
            conduit_std_host::StdHostConfig {
                host_id,
                boot_id: "boot/joined".into(),
                offer_generation: conduit_core::OfferGeneration(4),
            },
            Some((&member.root, &installed)),
            #[cfg(all(target_os = "linux", feature = "native-display"))]
            None,
            #[cfg(all(target_os = "linux", feature = "native-display"))]
            None,
        )
    };
    assert!(boot("host/foreign".into()).is_err());
    let mut host = boot(credential.host_id.clone()).unwrap();
    let ad = host.advertisement().clone();
    assert!(ad
        .capabilities
        .contains(&conduit_std_offers::body_conversation_context_std_offer()));
    host.prepare_body_conversation_context(&credential.body_id)
        .unwrap();
    assert_eq!(host.advertisement(), &ad);
    drop(host);
    fs::write(
        &installed
            .joined_body_state
            .as_ref()
            .unwrap()
            .credential_path,
        b"stale",
    )
    .unwrap();
    assert!(boot(credential.host_id.clone()).is_err());
    assert!(!root.join("spawned").exists());
    fs::remove_dir_all(root).unwrap();
}
