use conduit_host_make::{
    canonical_profile_json, check_host_configuration, parse_host_configuration_conduit,
    MakeCatalog, MakePackageSet,
};

use super::*;

fn configuration() -> String {
    let mut selection = format!(
        r#"  base = {{kind: "{BASE}", implementation: "{DRIVER}", initialization: {{endpoint: "http://127.0.0.1:11434", model: "gemma3:latest", model_digest: "sha256:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", admitted_memory_mib: 4096}}}}
  capability = {{kind: "{LLM_STREAM_GENERATE_KIND}", pinned_implementation: "{LOCAL_MODEL_IMPLEMENTATION}"}}
"#,
    );
    for (index, class) in RESOURCES.into_iter().enumerate() {
        use std::fmt::Write as _;
        let slots = if class == LOCAL_MODEL_MEMORY_RESOURCE {
            4096
        } else {
            1
        };
        writeln!(
            selection,
            r#"  need = {{id: "model/pool-{index}", class: "{class}", slots: {slots}, bytes: 1}}"#,
        )
        .unwrap();
    }
    selection.push_str("  limits =");
    include_str!("../../../profiles/linux-computer.host.conduit").replace("  limits =", &selection)
}

#[test]
fn streaming_model_requires_its_exact_base_and_all_resource_classes() {
    let packages = MakePackageSet::compose(&[&crate::HostedMakePackage]).unwrap();
    let catalog = MakeCatalog::canonical().with_packages(&packages);
    let source = configuration();
    let check = |source| {
        check_host_configuration(
            parse_host_configuration_conduit(source).unwrap(),
            &catalog,
            &packages,
        )
    };
    let checked = check(&source).unwrap();
    let profile = String::from_utf8(canonical_profile_json(checked.profile()).unwrap()).unwrap();
    assert!(profile.contains(LOCAL_MODEL_IMPLEMENTATION));
    assert!(profile.contains(LOCAL_MODEL_OPERATION));
    for (index, class) in RESOURCES.into_iter().enumerate() {
        assert!(profile.contains(class));
        let missing = source
            .lines()
            .filter(|line| !line.contains(&format!("\"model/pool-{index}\"")))
            .collect::<Vec<_>>()
            .join("\n");
        assert!(check(&missing).is_err(), "missing resource {class}");
    }
    let missing = source
        .lines()
        .filter(|line| !line.contains(&format!("kind: \"{BASE}\"")))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(check(&missing).is_err());
}
