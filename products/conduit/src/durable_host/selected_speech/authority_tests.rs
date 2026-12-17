use super::{fixture_retained_selection, EspeakDiscovery};
use conduit_language::{
    LanguageCoverage, LanguageExternalIdentity, LanguageId, LanguageMappingDeclaration,
};
use conduit_plot::rust_binding::{BoundedSequence, NativeRustBinding};
use conduit_std_host::{StdHost, StdHostConfig};
use std::{
    fs,
    os::unix::fs::{symlink, PermissionsExt},
};

#[test]
fn installed_synthesis_grants_are_distinct_across_host_boots() {
    let root =
        std::env::temp_dir().join(crate::durable_host::fresh_identity("speech-test", "grant"));
    fs::create_dir(&root).unwrap();
    let executable = root.join("espeak-ng");
    fs::write(&executable, b"fixture executable").unwrap();
    fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
    let data = root.join("espeak-ng-data");
    fs::create_dir(&data).unwrap();
    fs::write(data.join("voices"), b"fixture voices").unwrap();
    let engine = root.join("libespeak-ng.so.1.1.51");
    fs::write(&engine, b"fixture library").unwrap();
    symlink(&engine, root.join("libespeak-ng.so.1")).unwrap();
    let dependencies = vec![engine];
    let digest = EspeakDiscovery::inspect(&executable, &data, "en-us", &dependencies)
        .unwrap()
        .provider_sha256;

    let mut selection = fixture_retained_selection();
    selection.artifact_only = true;
    selection.card_id.clear();
    selection.speaker_base_identity.clear();
    selection.executable = executable;
    selection.data_root = data;
    selection.engine_dependencies = dependencies;
    selection.provider_sha256 = digest.clone();
    let provider = format!("espeak/provider/{digest}");
    let english = LanguageId::new("language/english".into()).unwrap();
    let mapping = LanguageMappingDeclaration::new(
        LanguageExternalIdentity::new(provider.clone(), "en-us".into()).unwrap(),
        english.clone(),
        None,
    )
    .unwrap();
    selection.language_coverage = Some(
        LanguageCoverage::new(
            provider,
            BoundedSequence::try_from_iter([english]).unwrap(),
            BoundedSequence::try_from_iter([mapping]).unwrap(),
            "speech-authority-test@1".into(),
            BoundedSequence::try_from_iter([]).unwrap(),
            false,
        )
        .unwrap()
        .encode()
        .unwrap(),
    );

    let [first, second] = ["first", "second"].map(|name| {
        let config = StdHostConfig {
            host_id: format!("host/{name}").into(),
            boot_id: format!("boot/{name}").into(),
            offer_generation: conduit_core::OfferGeneration(1),
        };
        let mut host = StdHost::new_with_config(config.clone());
        let output = root.join(name);
        fs::create_dir(&output).unwrap();
        fs::set_permissions(&output, fs::Permissions::from_mode(0o700)).unwrap();
        selection
            .attach_to_fresh_host_with_artifact(&mut host, &output)
            .unwrap();
        let grant = host.streaming_speech_authority_grant().unwrap();
        assert_eq!(grant.host_id, config.host_id);
        assert_eq!(grant.boot_id, config.boot_id);
        grant
    });
    assert_eq!(first.capability_id, second.capability_id);
    assert_ne!(first.grant_id, second.grant_id);
    fs::remove_dir_all(root).unwrap();
}
