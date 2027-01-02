//! Check Ambient Home selection without changing the ordinary Host inventory.
use super::ambient_home::HOME_PREPARATION_BYTES;
use super::*;
use conduit_core::{FACE_RESOURCE_CLASS, RUNTIME_MEMORY_RESOURCE_CLASS};
use conduit_semantic_catalog as catalog;

pub(crate) fn planned_home() -> conduit_core::Plan {
    let (startup, profile) = catalogs().unwrap();
    let checked = conduit_plot::check_syntax_document(
        &conduit_plot::parse_syntax_document(include_str!(
            "../../../../../plots/ambient-home/main.conduit"
        )),
        &startup,
    )
    .unwrap();
    let expanded =
        conduit_plot::expand_canonical_plot(&checked, "ambient-resident", &profile).unwrap();
    let mut host =
        membership_advertisement("browser/ambient-home".into(), "boot/ambient-home".into());
    assert!(conduit_planner::default_expanded_placements(&expanded, &[host.clone()]).is_err());

    super::membership_offer::select_ambient_home(&mut host, false);
    assert!(host.capabilities.len() < conduit_body::MAX_CANDIDATE_CAPABILITIES);
    let limits =
        crate::plot_runner::finite_connection_limits(&expanded, MAXIMUM_BROWSER_VALUE_BYTES as u32);
    assert_eq!(
        limits.len(),
        1,
        "only the Home observation needs a dedicated Cord extent"
    );
    let extent = limits.values().next().unwrap();
    assert_eq!(extent.item_capacity, 1);
    assert_eq!(
        extent.byte_capacity,
        catalog::AMBIENT_HOME_OBSERVATION_BYTES
    );
    let hosts = [host];
    let placements = conduit_planner::default_expanded_placements(&expanded, &hosts).unwrap();
    conduit_planner::plan_expanded_canonical(&expanded, &hosts, &placements, &local_bases())
        .unwrap()
}

#[test]
fn a_selected_home_profile_can_plan_one_civil_call_and_one_home_presentation() {
    let plan = planned_home();
    let source = plan
        .fragments
        .iter()
        .flat_map(|fragment| &fragment.placements)
        .find(|gear| gear.kind_id.as_str() == catalog::AMBIENT_HOME_OBSERVE_KIND)
        .unwrap();
    let [operation] = source.host_calls.as_slice() else {
        panic!("one civil clock Host Call")
    };
    assert_eq!(
        operation.contract_id.as_str(),
        crate::browser_civil_clock::CIVIL_CLOCK_OPERATION
    );
    assert_eq!(
        operation.maximum_output_bytes,
        crate::browser_civil_clock::CIVIL_CLOCK_REPLY_BYTES as u32
    );
    assert!(source
        .resources
        .iter()
        .any(
            |binding| binding.class_id.as_str() == RUNTIME_MEMORY_RESOURCE_CLASS
                && binding.units == HOME_PREPARATION_BYTES
        ));
    let sink = plan
        .fragments
        .iter()
        .flat_map(|fragment| &fragment.placements)
        .find(|gear| gear.kind_id.as_str() == catalog::AMBIENT_HOME_FACE_KIND)
        .unwrap();
    let [presentation] = sink.host_calls.as_slice() else {
        panic!("one Home presentation Host Call")
    };
    assert_eq!(
        presentation.maximum_input_bytes,
        catalog::AMBIENT_HOME_OBSERVATION_BYTES
    );
    assert_eq!(
        presentation.maximum_output_bytes,
        conduit_core::MAX_FACE_COMPLETION_BYTES
    );
    assert!(sink
        .resources
        .iter()
        .any(|binding| binding.class_id.as_str() == FACE_RESOURCE_CLASS && binding.units == 1));
}

#[test]
fn deck_bindings_must_cover_exact_local_readers_once() {
    use super::ambient_wallpaper::{PreparedWallpaper, RESOURCE};
    let plan = planned_home();
    let mut fragment = plan.fragments[0].clone();
    let reader = fragment
        .placements
        .iter()
        .find(|p| p.resources.iter().any(|r| r.class_id.as_str() == RESOURCE))
        .unwrap()
        .clone();
    let deck = |second: Option<&str>| -> PreparedWallpaper {
        serde_json::from_value(serde_json::json!({
            "placement_id": reader.placement_id,
            "second_placement_id": second,
            "observation": r#"{"reason":"provider-unavailable"}"#
        }))
        .unwrap()
    };
    deck(None).check_readers(&plan.fragments).unwrap();
    assert!(deck(Some(reader.placement_id.as_str()))
        .check_readers(&plan.fragments)
        .is_err());
    assert!(deck(Some("foreign"))
        .check_readers(&plan.fragments)
        .is_err());
    let mut other = reader.clone();
    other.placement_id = "second".into();
    fragment.placements.push(other);
    let local = std::slice::from_ref(&fragment);
    assert!(deck(None).check_readers(local).is_err());
    assert!(deck(Some("foreign")).check_readers(local).is_err());
    deck(Some("second")).check_readers(local).unwrap();
    fragment.placements.push(reader.clone());
    assert!(deck(Some("second")).check_readers(&[fragment]).is_err());
}
