//! Compare preparation-local reuse with forced full Backs across exact selections.
use crate::creche::{catalog_preparation::CatalogPreparation, initial_plots, PlanningAuthority};
use conduit_core::HostAdvertisement;

#[test]
fn prepared_review_preserves_requirements_and_refusals() {
    let source = concat!(
        include_str!("../../../../../../plots/morse-network/main.conduit"),
        "\n",
        include_str!("../../../../../../plots/memory-lantern/keyboard-only.conduit"),
        "\n",
        include_str!("../../../../../../plots/desk-telegraph/main.conduit"),
    );
    let checked = initial_plots::check_inventory(source).unwrap();
    let mut selection: Vec<_> = initial_plots::reviewed_inventory(source)
        .unwrap()
        .plots
        .into_iter()
        .filter(|plot| {
            matches!(
                plot.name.as_str(),
                "morse_network" | "memory_lantern" | "desk_telegraph"
            )
        })
        .map(|plot| initial_plots::InitialPlotSelection {
            name: plot.name,
            source_document_id: plot.source_document_id,
            checked_plot_id: plot.checked_plot_id,
        })
        .collect();
    let host =
        crate::installed_browser::advertisement("browser/review".into(), "boot/review".into());
    let compare = |host: &HostAdvertisement, plots: &[initial_plots::InitialPlotSelection]| {
        let json = serde_json::to_string(plots).unwrap();
        let run = |mut catalogs: CatalogPreparation| {
            super::review_from_inventory(
                &checked,
                &json,
                std::slice::from_ref(host),
                &crate::installed_browser::local_bases(),
                &mut catalogs,
                PlanningAuthority::default(),
            )
            .map(|r| (r.review, r.required_resources, r.required_capabilities))
        };
        let actual = run(CatalogPreparation::default());
        assert_eq!(actual, run(CatalogPreparation::with_full_backs_for_test()));
        actual
    };
    assert_eq!(compare(&host, &selection).unwrap().0.selected_plot_count, 3);
    let mut missing = host.clone();
    missing.capabilities.clear();
    assert!(compare(&missing, &selection)
        .unwrap_err()
        .contains("unrealizable"));
    selection[1].checked_plot_id = "foreign".into();
    assert!(compare(&host, &selection)
        .unwrap_err()
        .contains("stale or substituted"));
}
