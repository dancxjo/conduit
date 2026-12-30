//! Exercise the product capture and replay owners with fresh, private receipts.
use super::super::{inspect, Artifact};
use std::{fs, path::Path};

fn capture(root: &Path, name: &str, demand: &str) -> Vec<u8> {
    let source = root.join(format!("{name}.conduit"));
    let artifacts = root.join(name);
    fs::write(
        &source,
        format!(
            r#"plot main {{
 value: math/realize(request={{value:0.3,maximum-error:1}})
 first: face/numerical-result(label="First"{demand})
 value.result >> first.input
}}.
"#
        ),
    )
    .unwrap();
    crate::run_source::run_with_placements(
        source.to_str().unwrap(),
        None,
        None,
        Some(&artifacts),
        Some(67_108_864),
        None,
        true,
    )
    .unwrap();
    fs::read(artifacts.join("routes.json")).unwrap()
}

#[test]
fn single_direct_receipt_checks_the_selected_back_and_cord_without_enabling_split() {
    let root = std::env::temp_dir().join(format!("conduit-one-cord-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let inherited = capture(&root, "inherited", "");
    let exact = capture(
        &root,
        "exact",
        ",numerical-demand=precision-only(exact(empty))",
    );
    fs::remove_dir_all(&root).unwrap();

    for (bytes, algorithm) in [(&inherited, "Binary64"), (&exact, "ExactRational")] {
        let receipt = inspect(bytes).unwrap();
        assert_eq!(receipt.matches("numerical alternative verified").count(), 1);
        assert!(receipt.contains(&format!("consumer main/first selected {algorithm}")));
    }

    let mut current: Artifact<'_> = serde_json::from_slice(&exact).unwrap();
    let other: Artifact<'_> = serde_json::from_slice(&inherited).unwrap();
    let inventory = &mut current.inventory;
    let authored = crate::plot_source::parse(&inventory.source)
        .unwrap()
        .expand_entry_for_authoring()
        .unwrap();
    assert!(
        conduit_planner::closed_numerical_alternatives(&authored.expanded)
            .unwrap()
            .is_none()
    );

    // Exercise the semantic check directly, independent of envelope integrity.
    let replay = |inv: &super::Inventory<'_>| {
        super::render(
            inv,
            &inv.play.plan.fragments[0],
            &authored,
            &mut String::new(),
        )
    };
    let original = inventory.routes[0].bytes.clone();
    inventory.routes[0].bytes = other.inventory.routes[0].bytes.clone();
    assert!(replay(inventory)
        .unwrap_err()
        .contains("differs from selected certified receipt"));
    inventory.routes[0].bytes = original;
    replay(inventory).unwrap();
    let mut foreign = inventory.play.plan.fragments[0].clone();
    let producer = foreign
        .placements
        .iter_mut()
        .find(|p| p.placement_id == inventory.routes[0].producer)
        .unwrap();
    producer.artifact_id = "foreign/artifact".into();
    assert!(
        super::render(inventory, &foreign, &authored, &mut String::new())
            .unwrap_err()
            .contains("differs from initialized std Back")
    );

    inventory.routes.clear();
    assert!(replay(inventory)
        .unwrap_err()
        .contains("exactly one retained Value"));
}
